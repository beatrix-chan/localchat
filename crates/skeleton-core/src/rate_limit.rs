//! Independent, deterministic rate-limit primitives.
//!
//! Core owns the algorithm, policies, scope keys, and decisions. The server
//! chooses each operation's [`RateScope`] from trusted context and passes the
//! current monotonic [`Instant`] into every call, so identical inputs always
//! produce identical decisions and tests advance time without sleeping.
//!
//! # Algorithm
//!
//! Each tracked scope owns an integer token bucket. An untracked scope has a
//! full bucket of [`RatePolicy::capacity`] tokens. Every admitted operation
//! spends one token, and one token returns per elapsed
//! [`RatePolicy::refill_interval`] until the bucket is full again. Refill keeps
//! the unspent part of a partial interval, so decisions do not depend on how
//! often the limiter is queried.
//!
//! A bucket that has refilled to capacity behaves exactly like an untracked
//! scope. [`RateLimiter::prune`] removes such buckets, so pruning frees memory
//! without changing any later decision.
//!
//! # Independence
//!
//! Each [`LimitedOperation`] has its own [`RateLimiter`], policy, and scope
//! table inside [`RateLimiters`]. Spending one class's budget never changes
//! another class's decisions. Buckets for different scopes of one class
//! interact only through that class's tracked-scope bound.
//!
//! # Rejections
//!
//! A rejected operation leaves the limiter unchanged.
//!
//! Rate rejections return [`LimitError::RateLimited`] with the delay until the
//! scope's next token. That delay depends only on the scope's own history.
//!
//! The tracked-scope bound fails closed. When it is reached and no tracked
//! bucket has refilled, operations from new scopes return
//! [`LimitError::CapacityExceeded`] without a delay, because the delay would
//! depend on other scopes' activity. Tracked scopes keep their normal
//! decisions. The limiter never evicts a bucket that still records spending,
//! because eviction would hand that scope a fresh budget.

use crate::{ConnectionId, LimitError, LimitedOperation, ParticipantId, SessionId};
use std::collections::BTreeMap;
use std::net::IpAddr;
use std::num::{NonZeroU32, NonZeroUsize};
use std::time::{Duration, Instant};
use thiserror::Error;

/// A validated token-bucket policy for one operation class.
///
/// A scope may perform up to `capacity` operations in a burst and regains one
/// operation every `refill_interval`, up to `capacity`.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct RatePolicy {
    capacity: NonZeroU32,
    refill_interval: Duration,
}

impl RatePolicy {
    /// Creates a policy, rejecting a zero capacity or zero refill interval.
    pub const fn new(capacity: u32, refill_interval: Duration) -> Result<Self, RatePolicyError> {
        let Some(capacity) = NonZeroU32::new(capacity) else {
            return Err(RatePolicyError::ZeroCapacity);
        };
        if refill_interval.is_zero() {
            return Err(RatePolicyError::ZeroRefillInterval);
        }
        Ok(Self {
            capacity,
            refill_interval,
        })
    }

    /// Returns the maximum number of operations a scope can perform at once.
    #[must_use]
    pub const fn capacity(self) -> NonZeroU32 {
        self.capacity
    }

    /// Returns the time a scope waits to regain one operation.
    #[must_use]
    pub const fn refill_interval(self) -> Duration {
        self.refill_interval
    }
}

/// Reasons a [`RatePolicy`] is invalid.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum RatePolicyError {
    /// The policy would never admit an operation.
    #[error("rate policy capacity must be positive")]
    ZeroCapacity,
    /// The policy would refill instantly and never limit anything.
    #[error("rate policy refill interval must be positive")]
    ZeroRefillInterval,
}

/// One validated policy per independently limited operation class.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RatePolicies {
    /// The policy for PIN submissions.
    pub pin_attempts: RatePolicy,
    /// The policy for join requests.
    pub joins: RatePolicy,
    /// The policy for chat messages.
    pub messages: RatePolicy,
    /// The policy for WebSocket connection attempts.
    pub websocket_connections: RatePolicy,
    /// The policy for file uploads.
    pub uploads: RatePolicy,
    /// The policy for display-name changes.
    pub name_changes: RatePolicy,
    /// The policy for session creations.
    pub session_creates: RatePolicy,
}

/// The trusted key whose budget an operation spends.
///
/// The server builds scopes from trusted transport and session context, never
/// from client-supplied fields. Scopes hold identifiers and addresses only;
/// they never contain PINs, credentials, tokens, or message content.
///
/// Recommended scopes:
///
/// - PIN attempts, joins, and session creations: [`Address`](Self::Address) or
///   [`Connection`](Self::Connection), because the requester is not yet a
///   member. Never key these by the target session: the decision and retry
///   delay would then reveal whether that session exists.
/// - WebSocket connections: [`Address`](Self::Address).
/// - Messages, uploads, and display-name changes:
///   [`Participant`](Self::Participant).
/// - Budgets shared by every participant of one session:
///   [`Session`](Self::Session).
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum RateScope {
    /// One WebSocket connection.
    Connection(ConnectionId),
    /// One network peer chosen by the server, such as an IPv4 address or an
    /// IPv6 prefix with its host bits cleared.
    Address(IpAddr),
    /// One session.
    Session(SessionId),
    /// One participant.
    Participant(ParticipantId),
}

/// An admitted operation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RateAdmission {
    remaining: u32,
}

impl RateAdmission {
    /// Returns the operations the scope can still perform immediately.
    #[must_use]
    pub const fn remaining(self) -> u32 {
        self.remaining
    }
}

/// One scope's token count, measured from `anchor`.
///
/// `anchor` is the instant from which the next refill interval runs. A stored
/// bucket always has fewer than `capacity` tokens at its anchor.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct TokenBucket {
    tokens: u32,
    anchor: Instant,
}

impl TokenBucket {
    const fn full(policy: RatePolicy, now: Instant) -> Self {
        Self {
            tokens: policy.capacity.get(),
            anchor: now,
        }
    }

    /// Returns this bucket as it stands at `now`.
    ///
    /// An instant earlier than the anchor counts as no elapsed time, so a
    /// clock that goes backward never refills a bucket.
    fn refilled(self, policy: RatePolicy, now: Instant) -> Self {
        let missing = policy.capacity.get().saturating_sub(self.tokens);
        let elapsed = now.saturating_duration_since(self.anchor);
        // The policy guarantees a non-zero interval.
        let gained = elapsed.as_nanos() / policy.refill_interval.as_nanos();
        if gained >= u128::from(missing) {
            return Self::full(policy, now);
        }
        // `gained < missing <= u32::MAX`, and `gained` whole intervals fit in
        // `elapsed`, so the fallbacks below are unreachable. Each one grants
        // no more budget than the exact computation would.
        let Ok(gained) = u32::try_from(gained) else {
            return self;
        };
        let anchor = policy
            .refill_interval
            .checked_mul(gained)
            .and_then(|advance| self.anchor.checked_add(advance))
            .unwrap_or(now);
        Self {
            tokens: self.tokens.saturating_add(gained),
            anchor,
        }
    }

    /// Spends one token, or returns `None` when the bucket is empty.
    fn spend(self) -> Option<Self> {
        Some(Self {
            tokens: self.tokens.checked_sub(1)?,
            anchor: self.anchor,
        })
    }

    /// Returns the delay until this refilled bucket regains a token.
    fn next_token_delay(self, policy: RatePolicy, now: Instant) -> Duration {
        policy
            .refill_interval
            .saturating_sub(now.saturating_duration_since(self.anchor))
    }

    fn is_replenished(self, policy: RatePolicy, now: Instant) -> bool {
        self.refilled(policy, now).tokens >= policy.capacity.get()
    }
}

/// The bucket an admission would store and whether room must be made first.
struct Plan {
    bucket: TokenBucket,
    prune_first: bool,
}

/// A bounded token-bucket limiter for one operation class.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RateLimiter {
    operation: LimitedOperation,
    policy: RatePolicy,
    max_tracked_scopes: NonZeroUsize,
    buckets: BTreeMap<RateScope, TokenBucket>,
}

impl RateLimiter {
    /// Creates an empty limiter that tracks at most `max_tracked_scopes`
    /// scopes at a time.
    #[must_use]
    pub const fn new(
        operation: LimitedOperation,
        policy: RatePolicy,
        max_tracked_scopes: NonZeroUsize,
    ) -> Self {
        Self {
            operation,
            policy,
            max_tracked_scopes,
            buckets: BTreeMap::new(),
        }
    }

    /// Returns the operation class this limiter governs.
    #[must_use]
    pub const fn operation(&self) -> LimitedOperation {
        self.operation
    }

    /// Returns the policy this limiter enforces.
    #[must_use]
    pub const fn policy(&self) -> RatePolicy {
        self.policy
    }

    /// Returns the maximum number of scopes tracked at a time.
    #[must_use]
    pub const fn max_tracked_scopes(&self) -> NonZeroUsize {
        self.max_tracked_scopes
    }

    /// Returns the number of scopes currently tracked.
    #[must_use]
    pub fn tracked_scopes(&self) -> usize {
        self.buckets.len()
    }

    /// Returns the operations `scope` could perform immediately at `now`.
    #[must_use]
    pub fn available(&self, scope: &RateScope, now: Instant) -> u32 {
        self.buckets
            .get(scope)
            .map_or(self.policy.capacity.get(), |bucket| {
                bucket.refilled(self.policy, now).tokens
            })
    }

    /// Returns the decision [`acquire`](Self::acquire) would make at `now`
    /// without spending anything.
    pub fn check(&self, scope: &RateScope, now: Instant) -> Result<RateAdmission, LimitError> {
        self.plan(scope, now).map(|plan| RateAdmission {
            remaining: plan.bucket.tokens,
        })
    }

    /// Spends one operation from `scope` at `now`.
    ///
    /// On rejection the limiter is unchanged.
    pub fn acquire(
        &mut self,
        scope: &RateScope,
        now: Instant,
    ) -> Result<RateAdmission, LimitError> {
        let Plan {
            bucket,
            prune_first,
        } = self.plan(scope, now)?;
        if prune_first {
            self.prune(now);
        }
        match self.buckets.get_mut(scope) {
            Some(stored) => *stored = bucket,
            None => {
                self.buckets.insert(scope.clone(), bucket);
            }
        }
        Ok(RateAdmission {
            remaining: bucket.tokens,
        })
    }

    /// Stops tracking every scope whose bucket has refilled by `now` and
    /// returns how many were removed. Later decisions are unaffected.
    pub fn prune(&mut self, now: Instant) -> usize {
        let policy = self.policy;
        let before = self.buckets.len();
        self.buckets
            .retain(|_, bucket| !bucket.is_replenished(policy, now));
        before - self.buckets.len()
    }

    fn plan(&self, scope: &RateScope, now: Instant) -> Result<Plan, LimitError> {
        let (current, prune_first) = match self.buckets.get(scope) {
            Some(bucket) => (bucket.refilled(self.policy, now), false),
            None => (
                TokenBucket::full(self.policy, now),
                self.needs_prune_for_new_scope(now)?,
            ),
        };
        let bucket = current.spend().ok_or_else(|| LimitError::RateLimited {
            operation: self.operation,
            retry_after: Some(current.next_token_delay(self.policy, now)),
        })?;
        Ok(Plan {
            bucket,
            prune_first,
        })
    }

    /// Decides whether a new scope fits, possibly after pruning, or fails
    /// closed when every tracked bucket still records spending.
    fn needs_prune_for_new_scope(&self, now: Instant) -> Result<bool, LimitError> {
        if self.buckets.len() < self.max_tracked_scopes.get() {
            return Ok(false);
        }
        if self
            .buckets
            .values()
            .any(|bucket| bucket.is_replenished(self.policy, now))
        {
            return Ok(true);
        }
        Err(LimitError::CapacityExceeded { retry_after: None })
    }
}

/// One independent [`RateLimiter`] for every [`LimitedOperation`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RateLimiters {
    pin_attempts: RateLimiter,
    joins: RateLimiter,
    messages: RateLimiter,
    websocket_connections: RateLimiter,
    uploads: RateLimiter,
    name_changes: RateLimiter,
    session_creates: RateLimiter,
}

impl RateLimiters {
    /// Creates empty limiters. Each operation class tracks at most
    /// `max_tracked_scopes` scopes of its own.
    #[must_use]
    pub const fn new(policies: RatePolicies, max_tracked_scopes: NonZeroUsize) -> Self {
        Self {
            pin_attempts: RateLimiter::new(
                LimitedOperation::PinAttempt,
                policies.pin_attempts,
                max_tracked_scopes,
            ),
            joins: RateLimiter::new(LimitedOperation::Join, policies.joins, max_tracked_scopes),
            messages: RateLimiter::new(
                LimitedOperation::Message,
                policies.messages,
                max_tracked_scopes,
            ),
            websocket_connections: RateLimiter::new(
                LimitedOperation::WebSocketConnection,
                policies.websocket_connections,
                max_tracked_scopes,
            ),
            uploads: RateLimiter::new(
                LimitedOperation::Upload,
                policies.uploads,
                max_tracked_scopes,
            ),
            name_changes: RateLimiter::new(
                LimitedOperation::NameChange,
                policies.name_changes,
                max_tracked_scopes,
            ),
            session_creates: RateLimiter::new(
                LimitedOperation::SessionCreate,
                policies.session_creates,
                max_tracked_scopes,
            ),
        }
    }

    /// Returns the limiter for one operation class.
    #[must_use]
    pub const fn limiter(&self, operation: LimitedOperation) -> &RateLimiter {
        match operation {
            LimitedOperation::PinAttempt => &self.pin_attempts,
            LimitedOperation::Join => &self.joins,
            LimitedOperation::Message => &self.messages,
            LimitedOperation::WebSocketConnection => &self.websocket_connections,
            LimitedOperation::Upload => &self.uploads,
            LimitedOperation::NameChange => &self.name_changes,
            LimitedOperation::SessionCreate => &self.session_creates,
        }
    }

    /// Returns the decision [`acquire`](Self::acquire) would make at `now`
    /// without spending anything.
    pub fn check(
        &self,
        operation: LimitedOperation,
        scope: &RateScope,
        now: Instant,
    ) -> Result<RateAdmission, LimitError> {
        self.limiter(operation).check(scope, now)
    }

    /// Spends one `operation` from `scope` at `now`.
    ///
    /// Only that operation class's limiter can change, and it is unchanged on
    /// rejection.
    pub fn acquire(
        &mut self,
        operation: LimitedOperation,
        scope: &RateScope,
        now: Instant,
    ) -> Result<RateAdmission, LimitError> {
        self.limiter_mut(operation).acquire(scope, now)
    }

    /// Prunes every operation class and returns the total scopes removed.
    pub fn prune(&mut self, now: Instant) -> usize {
        LimitedOperation::ALL
            .into_iter()
            .map(|operation| self.limiter_mut(operation).prune(now))
            .sum()
    }

    fn limiter_mut(&mut self, operation: LimitedOperation) -> &mut RateLimiter {
        match operation {
            LimitedOperation::PinAttempt => &mut self.pin_attempts,
            LimitedOperation::Join => &mut self.joins,
            LimitedOperation::Message => &mut self.messages,
            LimitedOperation::WebSocketConnection => &mut self.websocket_connections,
            LimitedOperation::Upload => &mut self.uploads,
            LimitedOperation::NameChange => &mut self.name_changes,
            LimitedOperation::SessionCreate => &mut self.session_creates,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        RateAdmission, RateLimiter, RateLimiters, RatePolicies, RatePolicy, RatePolicyError,
        RateScope,
    };
    use crate::{
        ConnectionId, ErrorCode, IdentifierError, LimitError, LimitedOperation, ParticipantId,
        SessionId,
    };
    use std::error::Error;
    use std::net::{IpAddr, Ipv4Addr};
    use std::num::NonZeroUsize;
    use std::time::{Duration, Instant};

    type TestResult = Result<(), Box<dyn Error>>;

    const SECOND: Duration = Duration::from_secs(1);
    const PARTICIPANT_A: &str = "par_000102030405060708090a0b0c0d0e0a";
    const PARTICIPANT_B: &str = "par_000102030405060708090a0b0c0d0e0b";
    const PARTICIPANT_C: &str = "par_000102030405060708090a0b0c0d0e0c";
    const SESSION: &str = "ses_000102030405060708090a0b0c0d0e0f";
    const CONNECTION: &str = "con_000102030405060708090a0b0c0d0e0f";

    /// A fixed origin plus millisecond offsets. Decisions depend only on the
    /// offsets, so tests are deterministic without sleeping.
    struct Timeline(Instant);

    impl Timeline {
        fn new() -> Self {
            Self(Instant::now())
        }

        fn at(&self, millis: u64) -> Instant {
            self.0 + Duration::from_millis(millis)
        }
    }

    fn bound(scopes: usize) -> Result<NonZeroUsize, &'static str> {
        NonZeroUsize::new(scopes).ok_or("scope bound must be positive")
    }

    fn participant(id: &str) -> Result<RateScope, IdentifierError> {
        ParticipantId::parse(id).map(RateScope::Participant)
    }

    fn address() -> RateScope {
        RateScope::Address(IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1)))
    }

    fn limited(operation: LimitedOperation, retry_after: Duration) -> LimitError {
        LimitError::RateLimited {
            operation,
            retry_after: Some(retry_after),
        }
    }

    fn remaining(decision: Result<RateAdmission, LimitError>) -> Result<u32, LimitError> {
        decision.map(RateAdmission::remaining)
    }

    #[test]
    fn policies_require_positive_capacity_and_refill_interval() -> TestResult {
        assert_eq!(
            RatePolicy::new(0, SECOND),
            Err(RatePolicyError::ZeroCapacity)
        );
        assert_eq!(
            RatePolicy::new(3, Duration::ZERO),
            Err(RatePolicyError::ZeroRefillInterval)
        );
        assert_eq!(
            RatePolicy::new(0, Duration::ZERO),
            Err(RatePolicyError::ZeroCapacity)
        );

        let policy = RatePolicy::new(3, Duration::from_nanos(1))?;
        assert_eq!(policy.capacity().get(), 3);
        assert_eq!(policy.refill_interval(), Duration::from_nanos(1));
        Ok(())
    }

    #[test]
    fn admits_exactly_the_capacity_then_rejects_the_next_operation() -> TestResult {
        let time = Timeline::new();
        let scope = participant(PARTICIPANT_A)?;
        let mut limiter = RateLimiter::new(
            LimitedOperation::Message,
            RatePolicy::new(3, SECOND)?,
            bound(8)?,
        );

        for expected in [2, 1, 0] {
            assert_eq!(remaining(limiter.check(&scope, time.at(0))), Ok(expected));
            assert_eq!(remaining(limiter.acquire(&scope, time.at(0))), Ok(expected));
        }

        let rejection = limited(LimitedOperation::Message, SECOND);
        assert_eq!(limiter.check(&scope, time.at(0)), Err(rejection));
        assert_eq!(limiter.acquire(&scope, time.at(0)), Err(rejection));
        assert_eq!(rejection.code(), ErrorCode::RateLimited);
        Ok(())
    }

    #[test]
    fn rejections_leave_the_limiter_unchanged() -> TestResult {
        let time = Timeline::new();
        let first = participant(PARTICIPANT_A)?;
        let second = participant(PARTICIPANT_B)?;
        let mut limiter = RateLimiter::new(
            LimitedOperation::Upload,
            RatePolicy::new(1, SECOND)?,
            bound(1)?,
        );
        limiter.acquire(&first, time.at(0))?;
        let before = limiter.clone();

        assert_eq!(
            limiter.acquire(&first, time.at(400)),
            Err(limited(
                LimitedOperation::Upload,
                Duration::from_millis(600)
            ))
        );
        assert_eq!(limiter, before);

        assert_eq!(
            limiter.acquire(&second, time.at(400)),
            Err(LimitError::CapacityExceeded { retry_after: None })
        );
        assert_eq!(limiter, before);
        Ok(())
    }

    #[test]
    fn tokens_return_one_per_interval_up_to_capacity() -> TestResult {
        let time = Timeline::new();
        let scope = address();
        let operation = LimitedOperation::PinAttempt;
        let mut limiter = RateLimiter::new(operation, RatePolicy::new(2, SECOND)?, bound(8)?);
        limiter.acquire(&scope, time.at(0))?;
        limiter.acquire(&scope, time.at(0))?;

        assert_eq!(
            limiter.acquire(&scope, time.at(999)),
            Err(limited(operation, Duration::from_millis(1)))
        );
        assert_eq!(limiter.available(&scope, time.at(1_000)), 1);
        assert_eq!(remaining(limiter.acquire(&scope, time.at(1_500))), Ok(0));

        // The 500 ms already elapsed toward the next token is kept.
        assert_eq!(
            limiter.acquire(&scope, time.at(1_600)),
            Err(limited(operation, Duration::from_millis(400)))
        );
        assert_eq!(remaining(limiter.acquire(&scope, time.at(2_000))), Ok(0));

        // A long idle period refills only to capacity.
        assert_eq!(limiter.available(&scope, time.at(60_000)), 2);
        limiter.acquire(&scope, time.at(60_000))?;
        limiter.acquire(&scope, time.at(60_000))?;
        assert_eq!(
            limiter.acquire(&scope, time.at(60_000)),
            Err(limited(operation, SECOND))
        );
        Ok(())
    }

    #[test]
    fn earlier_instants_never_refill_a_bucket() -> TestResult {
        let time = Timeline::new();
        let scope = address();
        let operation = LimitedOperation::WebSocketConnection;
        let mut limiter = RateLimiter::new(operation, RatePolicy::new(1, SECOND)?, bound(8)?);
        limiter.acquire(&scope, time.at(5_000))?;

        assert_eq!(limiter.available(&scope, time.at(0)), 0);
        assert_eq!(
            limiter.acquire(&scope, time.at(0)),
            Err(limited(operation, SECOND))
        );
        assert_eq!(remaining(limiter.acquire(&scope, time.at(6_000))), Ok(0));
        Ok(())
    }

    #[test]
    fn each_operation_class_spends_only_its_own_budget() -> TestResult {
        let time = Timeline::new();
        let scope = address();
        let policy_with = |capacity| RatePolicy::new(capacity, SECOND);
        let policies = RatePolicies {
            pin_attempts: policy_with(1)?,
            joins: policy_with(2)?,
            messages: policy_with(3)?,
            websocket_connections: policy_with(4)?,
            uploads: policy_with(5)?,
            name_changes: policy_with(6)?,
            session_creates: policy_with(7)?,
        };
        let mut limiters = RateLimiters::new(policies, bound(8)?);
        for (operation, expected) in LimitedOperation::ALL.into_iter().zip(1..) {
            let limiter = limiters.limiter(operation);
            assert_eq!(limiter.operation(), operation);
            assert_eq!(limiter.policy().capacity().get(), expected);
        }

        // Exhaust each class in turn on the same scope; the others stay put.
        for operation in LimitedOperation::ALL {
            let before = limiters.clone();
            let capacity = limiters.limiter(operation).policy().capacity().get();
            for _ in 0..capacity {
                limiters.acquire(operation, &scope, time.at(0))?;
            }
            assert_eq!(
                limiters.acquire(operation, &scope, time.at(0)),
                Err(limited(operation, SECOND))
            );
            for other in LimitedOperation::ALL {
                if other != operation {
                    assert_eq!(limiters.limiter(other), before.limiter(other));
                }
            }
        }

        assert_eq!(
            limiters
                .check(LimitedOperation::NameChange, &scope, time.at(0))
                .map_err(|error| error.code()),
            Err(ErrorCode::NameChangeLimited)
        );
        Ok(())
    }

    #[test]
    fn scopes_spend_independent_budgets() -> TestResult {
        let time = Timeline::new();
        let operation = LimitedOperation::Message;
        let mut limiter = RateLimiter::new(operation, RatePolicy::new(1, SECOND)?, bound(8)?);
        let exhausted = participant(PARTICIPANT_A)?;
        let others = [
            participant(PARTICIPANT_B)?,
            RateScope::Session(SessionId::parse(SESSION)?),
            RateScope::Connection(ConnectionId::parse(CONNECTION)?),
            address(),
        ];
        limiter.acquire(&exhausted, time.at(0))?;

        for scope in &others {
            assert_eq!(remaining(limiter.acquire(scope, time.at(0))), Ok(0));
        }
        assert_eq!(
            limiter.acquire(&exhausted, time.at(0)),
            Err(limited(operation, SECOND))
        );
        Ok(())
    }

    #[test]
    fn prune_removes_only_refilled_scopes_without_changing_decisions() -> TestResult {
        let time = Timeline::new();
        let first = participant(PARTICIPANT_A)?;
        let second = participant(PARTICIPANT_B)?;
        let mut limiter = RateLimiter::new(
            LimitedOperation::NameChange,
            RatePolicy::new(2, SECOND)?,
            bound(8)?,
        );
        limiter.acquire(&first, time.at(0))?;
        limiter.acquire(&second, time.at(500))?;
        limiter.acquire(&second, time.at(500))?;
        let mut unpruned = limiter.clone();

        assert_eq!(limiter.prune(time.at(999)), 0);
        assert_eq!(limiter.prune(time.at(1_000)), 1);
        assert_eq!(limiter.tracked_scopes(), 1);

        for (scope, millis) in [
            (&first, 1_000),
            (&first, 1_000),
            (&first, 1_000),
            (&second, 1_500),
            (&second, 1_500),
        ] {
            assert_eq!(
                limiter.acquire(scope, time.at(millis)),
                unpruned.acquire(scope, time.at(millis))
            );
        }
        assert_eq!(limiter, unpruned);

        assert_eq!(limiter.prune(time.at(10_000)), 2);
        assert_eq!(limiter.tracked_scopes(), 0);
        Ok(())
    }

    #[test]
    fn full_scope_table_fails_closed_for_new_scopes_until_a_bucket_refills() -> TestResult {
        let time = Timeline::new();
        let first = participant(PARTICIPANT_A)?;
        let second = participant(PARTICIPANT_B)?;
        let third = participant(PARTICIPANT_C)?;
        let mut limiter = RateLimiter::new(
            LimitedOperation::Join,
            RatePolicy::new(2, SECOND)?,
            bound(2)?,
        );
        limiter.acquire(&first, time.at(0))?;
        limiter.acquire(&second, time.at(500))?;

        let rejection = LimitError::CapacityExceeded { retry_after: None };
        assert_eq!(limiter.check(&third, time.at(999)), Err(rejection));
        assert_eq!(limiter.acquire(&third, time.at(999)), Err(rejection));
        assert_eq!(rejection.code(), ErrorCode::CapacityExceeded);

        // Tracked scopes keep their normal decisions while the table is full.
        assert_eq!(remaining(limiter.acquire(&first, time.at(999))), Ok(0));

        // Once `second` has refilled, its bucket makes room for `third`.
        assert_eq!(remaining(limiter.acquire(&third, time.at(1_500))), Ok(1));
        assert_eq!(limiter.tracked_scopes(), 2);
        assert_eq!(limiter.available(&first, time.at(1_500)), 1);
        Ok(())
    }
}
