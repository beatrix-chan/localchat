//! Display-name changes within an active session.
//!
//! A display name is a public label. Changing it never changes the
//! participant identifier, role, or any authorization decision, all of which
//! use [`ParticipantId`]. Chat messages keep the sender name they were
//! accepted with.

use super::plan::{Delivery, Recipient};
use super::state::Session;
use crate::identity::{DisplayName, NamePolicy};
use crate::protocol::identity::{IdentityEvent, IdentitySet, IdentityUpdated};
use crate::protocol::ServerEvent;
use crate::rate_limit::{RateLimiters, RateScope};
use crate::{DomainError, IdentityError, LimitedOperation, ParticipantId, SessionError, Timestamp};
use std::time::Instant;

/// The trusted context of one `identity.set`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NameChangeRequest {
    /// The participant whose name changes, already verified against its
    /// server-issued connection with [`Session::verify_identity`].
    pub participant_id: ParticipantId,
    /// The trusted scope that pays for the change, normally
    /// [`RateScope::Participant`] for the requester.
    pub rate_scope: RateScope,
    /// The monotonic instant at which the server received the command. The
    /// name-change rate limit is evaluated at this instant.
    pub received_at: Instant,
}

/// An accepted `identity.set`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NameChanged {
    /// The accepted display name.
    pub display_name: DisplayName,
    /// `identity.updated` with the participant identifier and the accepted
    /// name, to every connected participant including the requester.
    pub deliveries: Vec<Delivery>,
}

impl Session {
    /// Accepts an `identity.set` from `request.participant_id`.
    ///
    /// Checks run in this order, and the first failure is returned:
    ///
    /// 1. The session must be active and unexpired at `now`
    ///    (`SESSION_CLOSED`).
    /// 2. The requester must be admitted (`INVALID_RECONNECT_STATE`).
    /// 3. The requester's scope must have a name-change budget at
    ///    [`NameChangeRequest::received_at`] (`NAME_CHANGE_LIMITED`).
    /// 4. The requested name must pass `policy` (`INVALID_DISPLAY_NAME`).
    ///
    /// On acceptance the participant's display name changes, the budget is
    /// spent, and the change counts as participant activity. Duplicate names
    /// are allowed; clients tell duplicates apart by participant identifier.
    ///
    /// Every failure leaves the session and `limiters` unchanged.
    pub fn change_display_name(
        &mut self,
        request: &NameChangeRequest,
        command: &IdentitySet,
        policy: &NamePolicy,
        limiters: &mut RateLimiters,
        now: Timestamp,
    ) -> Result<NameChanged, DomainError> {
        self.ensure_active()?;
        if now >= self.expires_at() {
            return Err(SessionError::Closed.into());
        }
        let participant = self
            .participants
            .get_mut(&request.participant_id)
            .ok_or(IdentityError::InvalidReconnectState)?;
        limiters.check(
            LimitedOperation::NameChange,
            &request.rate_scope,
            request.received_at,
        )?;
        let display_name = command.display_name.validate(policy)?;
        // The check above admitted this scope at this instant, so spending
        // cannot fail; it runs last so that no earlier failure spends budget.
        limiters.acquire(
            LimitedOperation::NameChange,
            &request.rate_scope,
            request.received_at,
        )?;
        participant.display_name = display_name.clone();
        self.record_activity(now);

        let updated = ServerEvent::Identity(IdentityEvent::Updated(IdentityUpdated {
            participant_id: request.participant_id.clone(),
            display_name: display_name.clone(),
        }));
        Ok(NameChanged {
            display_name,
            deliveries: vec![Delivery::broadcast(Recipient::Participants, updated)],
        })
    }
}
