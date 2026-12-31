//! Example tests for the authoritative command dispatcher.

use super::memory_store::MemoryStore;
use super::{
    CommandContext, CommandDispatcher, CommandPolicies, ConnectionBinding, SessionStore, Transition,
};
use crate::identity::{validate_display_name, NamePolicy};
use crate::protocol::catalog::{EventFamily, SessionScope};
use crate::protocol::chat::{ChatCommand, ChatEvent, ChatSend, MessageContent};
use crate::protocol::fixtures::client_events;
use crate::protocol::game::{
    GameCommand, GameEvent, GameInvite, GameKind, GameLeave, GameMove, GameSnapshot, GameStatus,
    InvitationReference, Mark, TicTacToeMove,
};
use crate::protocol::identity::{
    IdentityCommand, IdentityCurrent, IdentityEvent, IdentityGet, IdentitySet, IdentityUpdated,
    RequestedDisplayName,
};
use crate::protocol::presence::ParticipantRole;
use crate::protocol::session::{
    JoinDecision, SessionClose, SessionCommand, SessionCreate, SessionEvent, SessionJoin,
    SessionLeave, SessionReconnect,
};
use crate::protocol::system::SystemEvent;
use crate::protocol::transfer::{
    FileRequest, Sha256Digest, TransferCommand, TransferEvent, TransferReference,
};
use crate::protocol::{
    ClientEnvelope, ClientEvent, DecodeOutcome, Envelope, ErrorCode, JsonCodec, ProtocolCodec,
    ServerEvent,
};
use crate::rate_limit::{RateLimiters, RatePolicies, RatePolicy, RateScope};
use crate::session::{
    ChatLimits, ChatPolicy, CleanupAction, Delivery, GameLimits, GamePolicy, Recipient,
    ReconnectLimits, ReconnectPolicy, Session, SessionLimits, SessionPolicy,
};
use crate::transfer::{TransferLimits, TransferOutcome, TransferPolicy};
use crate::{
    CapabilitySet, ConnectionId, DomainError, GameId, IdentifierError, JoinRequestId,
    ParticipantId, Pin, RandomError, RandomSource, Realm, ReconnectCredential, RequestId,
    SessionId, Timestamp, TransferId, UploadToken,
};
use std::collections::BTreeMap;
use std::error::Error;
use std::num::NonZeroUsize;
use std::time::{Duration, Instant};

type TestResult = Result<(), Box<dyn Error>>;

const MINUTE: Duration = Duration::from_secs(60);
const NOW: Timestamp = Timestamp::from_unix_millis(1_700_000_000_000);
const HOST_NAME: &str = "calm-otter-07";
const GUEST_NAME: &str = "brave-heron-11";
const NEW_NAME: &str = "quiet-lynx-99";
const GENEROUS: u32 = 100;
const HOST: u8 = 1;
const GUEST: u8 = 2;
const REQUESTER: u8 = 3;
const SPARE: u8 = 4;
const PUBLIC_CREATION: CapabilitySet = CapabilitySet {
    public_session_creation: true,
    ..CapabilitySet::DISABLED
};

/// An endless xorshift byte stream that counts the bytes it hands out.
struct TestRandom {
    state: u64,
    drawn: usize,
}

impl TestRandom {
    const fn new(seed: u64) -> Self {
        Self {
            state: seed,
            drawn: 0,
        }
    }
}

impl RandomSource for TestRandom {
    fn fill_bytes(&mut self, output: &mut [u8]) -> Result<(), RandomError> {
        for byte in output.iter_mut() {
            self.state ^= self.state << 13;
            self.state ^= self.state >> 7;
            self.state ^= self.state << 17;
            let [first, ..] = self.state.to_be_bytes();
            *byte = first;
        }
        self.drawn += output.len();
        Ok(())
    }
}

/// Hands out `remaining` bytes, then fails every larger request.
struct LimitedRandom {
    inner: TestRandom,
    remaining: usize,
}

impl RandomSource for LimitedRandom {
    fn fill_bytes(&mut self, output: &mut [u8]) -> Result<(), RandomError> {
        self.remaining = self
            .remaining
            .checked_sub(output.len())
            .ok_or(RandomError::Unavailable)?;
        self.inner.fill_bytes(output)
    }
}

/// Per-scope budgets for the operations these tests exhaust.
#[derive(Clone, Copy)]
struct Budgets {
    pin_attempts: u32,
    messages: u32,
    name_changes: u32,
    session_creates: u32,
}

impl Budgets {
    const GENEROUS: Self = Self {
        pin_attempts: GENEROUS,
        messages: GENEROUS,
        name_changes: GENEROUS,
        session_creates: GENEROUS,
    };
}

fn rate_limiters(budgets: Budgets) -> Result<RateLimiters, Box<dyn Error>> {
    let per_minute = |capacity| RatePolicy::new(capacity, MINUTE);
    let policies = RatePolicies {
        pin_attempts: per_minute(budgets.pin_attempts)?,
        joins: per_minute(GENEROUS)?,
        messages: per_minute(budgets.messages)?,
        websocket_connections: per_minute(GENEROUS)?,
        uploads: per_minute(GENEROUS)?,
        name_changes: per_minute(budgets.name_changes)?,
        session_creates: per_minute(budgets.session_creates)?,
    };
    let scopes = NonZeroUsize::new(64).ok_or("scope bound must be positive")?;
    Ok(RateLimiters::new(policies, scopes))
}

fn policies() -> Result<CommandPolicies, Box<dyn Error>> {
    Ok(CommandPolicies {
        names: NamePolicy::DEFAULT,
        sessions: SessionPolicy::new(SessionLimits {
            participant_capacity: 4,
            pending_join_capacity: 2,
            session_lifetime: 60 * MINUTE,
            inactivity_timeout: 10 * MINUTE,
            join_request_timeout: 2 * MINUTE,
        })?,
        chat: ChatPolicy::new(ChatLimits {
            max_message_bytes: 64,
            history_capacity: 8,
        })?,
        reconnect: ReconnectPolicy::new(ReconnectLimits {
            grace_period: MINUTE,
            lapsed_identity_lifetime: MINUTE,
            restore_role_and_name: true,
        })?,
        games: GamePolicy::new(GameLimits {
            invitation_timeout: 2 * MINUTE,
            game_timeout: 5 * MINUTE,
        })?,
    })
}

fn connection(n: u8) -> Result<ConnectionId, IdentifierError> {
    ConnectionId::parse(format!("con_{n:032x}"))
}

fn code<T>(result: Result<T, DomainError>) -> Option<ErrorCode> {
    result.err().map(|error| error.code())
}

fn chat(text: &str) -> ClientEvent {
    ChatCommand::Send(ChatSend {
        content: MessageContent::new(text),
    })
    .into()
}

fn rename(name: &str) -> ClientEvent {
    IdentityCommand::Set(IdentitySet {
        display_name: RequestedDisplayName::new(name),
    })
    .into()
}

fn approve(join_request_id: &JoinRequestId) -> ClientEvent {
    SessionCommand::ApproveJoin(JoinDecision {
        join_request_id: join_request_id.clone(),
    })
    .into()
}

fn close() -> ClientEvent {
    SessionCommand::Close(SessionClose {}).into()
}

/// A PIN that differs from `pin`.
fn other_pin(pin: &Pin) -> Result<Pin, Box<dyn Error>> {
    let zeroes = Pin::new("000000")?;
    Ok(if pin.ct_eq(&zeroes) {
        Pin::new("000001")?
    } else {
        zeroes
    })
}

/// The join request identifier from a `session.join` transition.
fn join_request_id(transition: &Transition) -> Result<JoinRequestId, Box<dyn Error>> {
    transition
        .deliveries
        .iter()
        .find_map(|delivery| match &delivery.event {
            ServerEvent::Session(SessionEvent::JoinPending(pending)) => {
                Some(pending.join_request_id.clone())
            }
            _ => None,
        })
        .ok_or_else(|| "expected session.join_pending".into())
}

/// Checks that every delivery and notice in `transition` forms a valid
/// envelope for its recipients.
fn assert_valid_envelopes(transition: &Transition) -> TestResult {
    let bystander = connection(0xee)?;
    let notices = transition.cleanup.iter().filter_map(|step| match step {
        CleanupAction::Notify(delivery) => Some(delivery.as_ref()),
        _ => None,
    });
    for delivery in transition.deliveries.iter().chain(notices) {
        let targets = match &delivery.recipient {
            Recipient::Connection(connection_id) => vec![connection_id.clone()],
            _ => vec![transition.origin.clone(), bystander.clone()],
        };
        for target in targets {
            transition.envelope_for(delivery, &target)?;
        }
    }
    Ok(())
}

/// Everything a rejected command must leave unchanged.
#[derive(Debug, PartialEq)]
struct Observed {
    sessions: BTreeMap<SessionId, Session>,
    limiters: RateLimiters,
    bindings: BTreeMap<ConnectionId, ConnectionBinding>,
    drawn: usize,
}

/// A created session as its host sees it.
struct Hosted {
    session_id: SessionId,
    host_id: ParticipantId,
    pin: Pin,
}

/// A dispatcher, an in-memory store, and the transport's binding table.
struct Harness {
    dispatcher: CommandDispatcher,
    store: MemoryStore,
    limiters: RateLimiters,
    random: TestRandom,
    request_ids: TestRandom,
    bindings: BTreeMap<ConnectionId, ConnectionBinding>,
    origin: Instant,
    now: Timestamp,
}

impl Harness {
    fn new(realm: Realm, budgets: Budgets) -> Result<Self, Box<dyn Error>> {
        Self::with_capabilities(realm, budgets, CapabilitySet::DISABLED)
    }

    /// A hosted web authority that accepts public session creation.
    fn hosted() -> Result<Self, Box<dyn Error>> {
        Self::with_capabilities(Realm::HostedWeb, Budgets::GENEROUS, PUBLIC_CREATION)
    }

    fn with_capabilities(
        realm: Realm,
        budgets: Budgets,
        capabilities: CapabilitySet,
    ) -> Result<Self, Box<dyn Error>> {
        Ok(Self {
            dispatcher: CommandDispatcher::new(realm, policies()?, capabilities),
            store: MemoryStore::default(),
            limiters: rate_limiters(budgets)?,
            random: TestRandom::new(0x9e37_79b9_7f4a_7c15),
            request_ids: TestRandom::new(0x2545_f491_4f6c_dd1d),
            bindings: BTreeMap::new(),
            origin: Instant::now(),
            now: NOW,
        })
    }

    fn binding(&self, connection_id: &ConnectionId) -> ConnectionBinding {
        self.bindings
            .get(connection_id)
            .cloned()
            .unwrap_or(ConnectionBinding::Unbound)
    }

    /// The trusted context the transport builds for `connection_id`.
    fn context(&self, connection_id: &ConnectionId) -> CommandContext {
        CommandContext {
            realm: self.dispatcher.realm(),
            connection_id: connection_id.clone(),
            binding: self.binding(connection_id),
            peer_scope: RateScope::Connection(connection_id.clone()),
            received_at: self.origin,
            now: self.now,
        }
    }

    fn envelope(
        &mut self,
        session: Option<&SessionId>,
        event: impl Into<ClientEvent>,
    ) -> Result<ClientEnvelope, DomainError> {
        let request_id = RequestId::generate(&mut self.request_ids)?;
        Ok(Envelope::new(
            session.cloned(),
            Some(request_id),
            event.into(),
        )?)
    }

    /// Dispatches and, on success, applies the transition's bindings and
    /// cleanup the way the server would.
    fn dispatch_with(
        &mut self,
        context: &CommandContext,
        envelope: ClientEnvelope,
    ) -> Result<Transition, DomainError> {
        let transition = self.dispatcher.handle(
            &self.store,
            &mut self.limiters,
            &mut self.random,
            context,
            envelope,
        )?;
        for update in &transition.bindings {
            self.bindings
                .insert(update.connection_id.clone(), update.binding.clone());
        }
        for step in &transition.cleanup {
            match step {
                CleanupAction::DetachConnection { connection_id } => {
                    self.bindings.remove(connection_id);
                }
                CleanupAction::RemoveSession { session_id } => self.store.remove(session_id),
                _ => {}
            }
        }
        Ok(transition)
    }

    fn dispatch(
        &mut self,
        connection_id: &ConnectionId,
        envelope: ClientEnvelope,
    ) -> Result<Transition, DomainError> {
        let context = self.context(connection_id);
        self.dispatch_with(&context, envelope)
    }

    /// Sends `event` from `connection_id`, addressing the connection's own
    /// session where the catalog requires one.
    fn send(
        &mut self,
        connection_id: &ConnectionId,
        event: impl Into<ClientEvent>,
    ) -> Result<Transition, DomainError> {
        let event = event.into();
        let session = match event.event_type().session_scope() {
            SessionScope::Absent => None,
            SessionScope::Required | SessionScope::Optional => {
                self.binding(connection_id).session_id().cloned()
            }
        };
        let envelope = self.envelope(session.as_ref(), event)?;
        self.dispatch(connection_id, envelope)
    }

    fn observe(&self) -> Observed {
        Observed {
            sessions: self.store.snapshot(),
            limiters: self.limiters.clone(),
            bindings: self.bindings.clone(),
            drawn: self.random.drawn,
        }
    }

    /// Dispatches a command that must fail with `expected` and change
    /// nothing.
    fn assert_rejected(
        &mut self,
        context: &CommandContext,
        envelope: ClientEnvelope,
        expected: ErrorCode,
    ) -> TestResult {
        let event_type = envelope.event_type();
        let before = self.observe();
        let outcome = code(self.dispatch_with(context, envelope));
        assert_eq!(outcome, Some(expected), "{event_type}");
        assert_eq!(self.observe(), before, "{event_type} changed state");
        Ok(())
    }

    fn create(&mut self, connection_id: &ConnectionId) -> Result<Hosted, Box<dyn Error>> {
        let create = SessionCommand::Create(SessionCreate {
            realm: self.dispatcher.realm(),
            display_name: RequestedDisplayName::new(HOST_NAME),
        });
        let transition = self.send(connection_id, create)?;
        assert_valid_envelopes(&transition)?;
        let [delivery] = transition.deliveries.as_slice() else {
            return Err("expected one response".into());
        };
        let ServerEvent::Session(SessionEvent::Created(created)) = &delivery.event else {
            return Err("expected session.created".into());
        };
        Ok(Hosted {
            session_id: transition.session_id.clone(),
            host_id: created.participant_id.clone(),
            pin: created.pin.clone(),
        })
    }

    fn join(
        &mut self,
        connection_id: &ConnectionId,
        pin: &Pin,
        name: &str,
    ) -> Result<Transition, DomainError> {
        let join = SessionCommand::Join(SessionJoin {
            realm: self.dispatcher.realm(),
            pin: pin.clone(),
            display_name: RequestedDisplayName::new(name),
        });
        self.send(connection_id, join)
    }

    /// Admits a member on `guest` through `host`'s approval and returns the
    /// member's identifier and reconnect credential.
    fn admit(
        &mut self,
        host: &ConnectionId,
        guest: &ConnectionId,
        pin: &Pin,
    ) -> Result<(ParticipantId, ReconnectCredential), Box<dyn Error>> {
        let requested = self.join(guest, pin, GUEST_NAME)?;
        let approved = self.send(host, approve(&join_request_id(&requested)?))?;
        assert_valid_envelopes(&approved)?;
        let credential = approved
            .deliveries
            .iter()
            .find_map(|delivery| match &delivery.event {
                ServerEvent::Session(SessionEvent::Joined(joined)) => {
                    Some(joined.reconnect_credential.clone())
                }
                _ => None,
            })
            .ok_or("expected session.joined")?;
        match self.binding(guest) {
            ConnectionBinding::Participant { participant_id, .. } => {
                Ok((participant_id, credential))
            }
            other => Err(format!("guest is not admitted: {other:?}").into()),
        }
    }
}

#[test]
fn accepted_commands_bind_connections_and_answer_from_canonical_state() -> TestResult {
    let mut harness = Harness::new(Realm::LocalNetwork, Budgets::GENEROUS)?;
    let (host, guest) = (connection(HOST)?, connection(GUEST)?);

    let hosted = harness.create(&host)?;
    assert_eq!(
        harness.binding(&host),
        ConnectionBinding::Participant {
            session_id: hosted.session_id.clone(),
            participant_id: hosted.host_id.clone(),
        }
    );

    // A pending requester is bound to the session but learns no session
    // identifier, and its answer is correlated with its own request.
    let join = harness.envelope(
        None,
        SessionCommand::Join(SessionJoin {
            realm: Realm::LocalNetwork,
            pin: hosted.pin.clone(),
            display_name: RequestedDisplayName::new(GUEST_NAME),
        }),
    )?;
    let join_request = join.request_id().cloned();
    let requested = harness.dispatch(&guest, join)?;
    assert_valid_envelopes(&requested)?;
    assert_eq!(
        harness.binding(&guest),
        ConnectionBinding::PendingJoin {
            session_id: hosted.session_id.clone(),
        }
    );
    let pending = requested.deliveries.first().ok_or("missing response")?;
    let pending = requested.envelope_for(pending, &guest)?;
    assert_eq!(pending.session(), None);
    assert_eq!(pending.request_id(), join_request.as_ref());

    // Approval binds the requester's connection to a new participant and
    // answers the requester's original `session.join`.
    let approved = harness.send(&host, approve(&join_request_id(&requested)?))?;
    assert_valid_envelopes(&approved)?;
    let ConnectionBinding::Participant { participant_id, .. } = harness.binding(&guest) else {
        return Err("guest is not admitted".into());
    };
    let joined = approved
        .deliveries
        .first()
        .ok_or("missing session.joined")?;
    assert_eq!(joined.recipient, Recipient::Connection(guest.clone()));
    let joined = approved.envelope_for(joined, &guest)?;
    assert_eq!(joined.request_id(), join_request.as_ref());
    assert_eq!(joined.session(), Some(&hosted.session_id));

    // Chat carries the canonical sender. Only the sender's copy is
    // correlated with its command.
    let send = harness.envelope(Some(&hosted.session_id), chat("hello"))?;
    let chat_request = send.request_id().cloned();
    let sent = harness.dispatch(&guest, send)?;
    let [delivery] = sent.deliveries.as_slice() else {
        return Err("expected chat.sent".into());
    };
    let ServerEvent::Chat(ChatEvent::Sent(message)) = &delivery.event else {
        return Err("expected chat.sent".into());
    };
    assert_eq!(message.sender_id, participant_id);
    assert_eq!(message.sender_name.as_str(), GUEST_NAME);
    assert_eq!(
        sent.envelope_for(delivery, &guest)?.request_id(),
        chat_request.as_ref()
    );
    assert_eq!(sent.envelope_for(delivery, &host)?.request_id(), None);

    let current = harness.send(&guest, IdentityCommand::Get(IdentityGet {}))?;
    assert_eq!(
        current.deliveries,
        vec![Delivery {
            recipient: Recipient::Connection(guest.clone()),
            request_id: Some(current.request_id.clone()),
            event: ServerEvent::Identity(IdentityEvent::Current(IdentityCurrent {
                participant_id,
                display_name: validate_display_name(GUEST_NAME, &NamePolicy::DEFAULT)?,
            })),
        }]
    );
    Ok(())
}

#[test]
fn cross_realm_requests_fail_with_an_isolation_error() -> TestResult {
    let mut harness = Harness::new(Realm::LocalNetwork, Budgets::GENEROUS)?;
    let (host, spare) = (connection(HOST)?, connection(SPARE)?);
    let hosted = harness.create(&host)?;

    // A command that reached this authority through another realm's route.
    let mut routed = harness.context(&host);
    routed.realm = Realm::HostedWeb;
    let send = harness.envelope(Some(&hosted.session_id), chat("hi"))?;
    harness.assert_rejected(&routed, send, ErrorCode::RealmMismatch)?;

    // Commands that name the other realm.
    let web_session = Harness::hosted()?.create(&spare)?;
    let credential = ReconnectCredential::new("a".repeat(64))?;
    let unbound = harness.context(&spare);
    let foreign = [
        (
            None,
            ClientEvent::from(SessionCommand::Create(SessionCreate {
                realm: Realm::HostedWeb,
                display_name: RequestedDisplayName::new(GUEST_NAME),
            })),
        ),
        (
            None,
            SessionCommand::Join(SessionJoin {
                realm: Realm::HostedWeb,
                pin: hosted.pin.clone(),
                display_name: RequestedDisplayName::new(GUEST_NAME),
            })
            .into(),
        ),
        (
            Some(&web_session.session_id),
            SessionCommand::Reconnect(SessionReconnect {
                realm: Realm::HostedWeb,
                reconnect_credential: credential,
            })
            .into(),
        ),
    ];
    for (session, event) in foreign {
        let envelope = harness.envelope(session, event)?;
        harness.assert_rejected(&unbound, envelope, ErrorCode::RealmMismatch)?;
    }

    // A hosted web session that reached this store is never acted on, even
    // through a binding that names it.
    let mut web = Harness::hosted()?;
    let leaked = web.create(&spare)?;
    let session = web
        .store
        .session(&leaked.session_id)
        .ok_or("missing hosted web session")?;
    harness.store.insert(session);
    let mut bound = harness.context(&spare);
    bound.binding = ConnectionBinding::Participant {
        session_id: leaked.session_id.clone(),
        participant_id: leaked.host_id,
    };
    let send = harness.envelope(Some(&leaked.session_id), chat("hi"))?;
    harness.assert_rejected(&bound, send, ErrorCode::RealmMismatch)?;
    Ok(())
}

#[test]
fn hosted_session_creation_requires_public_session_creation() -> TestResult {
    let host = connection(HOST)?;
    let create = |realm| {
        ClientEvent::from(SessionCommand::Create(SessionCreate {
            realm,
            display_name: RequestedDisplayName::new(HOST_NAME),
        }))
    };

    // Disabled: refused before the realm, binding, budget, or random source
    // is examined, so nothing changes and nothing is spent.
    let mut closed = Harness::new(Realm::HostedWeb, Budgets::GENEROUS)?;
    let unbound = closed.context(&host);
    for realm in Realm::ALL {
        let envelope = closed.envelope(None, create(realm))?;
        closed.assert_rejected(&unbound, envelope, ErrorCode::FeatureUnavailable)?;
    }
    assert!(closed.store.snapshot().is_empty());

    // Enabled: hosted creation proceeds through the usual checks.
    let mut open = Harness::hosted()?;
    let hosted = open.create(&host)?;
    assert!(open.store.session(&hosted.session_id).is_some());

    // Local network authorities never need the capability.
    let mut local = Harness::new(Realm::LocalNetwork, Budgets::GENEROUS)?;
    let created = local.create(&host)?;
    assert!(local.store.session(&created.session_id).is_some());
    Ok(())
}

#[test]
fn participants_interact_only_within_their_own_session() -> TestResult {
    let mut harness = Harness::new(Realm::LocalNetwork, Budgets::GENEROUS)?;
    let (host_a, host_b, requester) = (
        connection(HOST)?,
        connection(GUEST)?,
        connection(REQUESTER)?,
    );
    let a = harness.create(&host_a)?;
    let b = harness.create(&host_b)?;
    let pending_on_b = join_request_id(&harness.join(&requester, &b.pin, GUEST_NAME)?)?;
    let context = harness.context(&host_a);

    // Addressing another session is refused without looking it up.
    let send = harness.envelope(Some(&b.session_id), chat("hi"))?;
    harness.assert_rejected(&context, send, ErrorCode::InvalidReconnectState)?;
    let decide = harness.envelope(Some(&b.session_id), approve(&pending_on_b))?;
    harness.assert_rejected(&context, decide, ErrorCode::InvalidReconnectState)?;

    // Another session's join request is unknown in this session.
    let decide = harness.envelope(Some(&a.session_id), approve(&pending_on_b))?;
    harness.assert_rejected(&context, decide, ErrorCode::SessionUnavailable)?;

    // A connection belongs to at most one session at a time.
    let create = harness.envelope(
        None,
        SessionCommand::Create(SessionCreate {
            realm: Realm::LocalNetwork,
            display_name: RequestedDisplayName::new(HOST_NAME),
        }),
    )?;
    harness.assert_rejected(&context, create, ErrorCode::InvalidReconnectState)?;
    let join = harness.envelope(
        None,
        SessionCommand::Join(SessionJoin {
            realm: Realm::LocalNetwork,
            pin: b.pin.clone(),
            display_name: RequestedDisplayName::new(HOST_NAME),
        }),
    )?;
    harness.assert_rejected(&context, join, ErrorCode::InvalidReconnectState)?;

    // A pending requester is not a participant.
    let pending = harness.context(&requester);
    let send = harness.envelope(Some(&b.session_id), chat("hi"))?;
    harness.assert_rejected(&pending, send, ErrorCode::InvalidReconnectState)?;
    Ok(())
}

#[test]
fn forged_identity_role_and_ownership_claims_do_not_change_authorization() -> TestResult {
    let mut harness = Harness::new(Realm::LocalNetwork, Budgets::GENEROUS)?;
    let (host, guest, requester) = (
        connection(HOST)?,
        connection(GUEST)?,
        connection(REQUESTER)?,
    );
    let hosted = harness.create(&host)?;
    let (guest_id, _) = harness.admit(&host, &guest, &hosted.pin)?;
    let pending = join_request_id(&harness.join(&requester, &hosted.pin, GUEST_NAME)?)?;
    let codec = JsonCodec::default();
    let session = hosted.session_id.as_str();
    let forged_host = hosted.host_id.as_str();
    let mut frame = |event: &str, payload: &str| -> Result<ClientEnvelope, Box<dyn Error>> {
        let request_id = RequestId::generate(&mut harness.request_ids)?;
        let json = format!(
            r#"{{"v":1,"type":"{event}","session":"{session}","request_id":"{request_id}","payload":{payload}}}"#
        );
        match codec.decode_client(json.as_bytes())? {
            DecodeOutcome::Known(envelope) => Ok(envelope),
            DecodeOutcome::Unknown(_) => Err("expected a known command".into()),
        }
    };
    let forged_chat = frame(
        "chat.send",
        &format!(
            r#"{{"content":"hi","sender_id":"{forged_host}","participant_id":"{forged_host}","sender_name":"{HOST_NAME}","role":"host"}}"#
        ),
    )?;
    let forged_close = frame(
        "session.close",
        &format!(r#"{{"participant_id":"{forged_host}","role":"host"}}"#),
    )?;
    let forged_approval = frame(
        "session.join_approve",
        &format!(
            r#"{{"join_request_id":"{}","participant_id":"{forged_host}","role":"host"}}"#,
            pending.as_str()
        ),
    )?;
    let plain_close = frame("session.close", "{}")?;

    // Claimed sender fields are ignored; the message belongs to the
    // participant bound to the sending connection.
    let sent = harness.dispatch(&guest, forged_chat)?;
    let [Delivery {
        event: ServerEvent::Chat(ChatEvent::Sent(message)),
        ..
    }] = sent.deliveries.as_slice()
    else {
        return Err("expected chat.sent".into());
    };
    assert_eq!(message.sender_id, guest_id);
    assert_eq!(message.sender_name.as_str(), GUEST_NAME);

    // Sharing the host's display name grants nothing.
    harness.send(&guest, rename(HOST_NAME))?;
    let context = harness.context(&guest);
    harness.assert_rejected(&context, forged_close, ErrorCode::HostRequired)?;
    harness.assert_rejected(&context, forged_approval, ErrorCode::HostRequired)?;

    // A participant identifier is accepted only on the connection that
    // canonical state binds it to.
    let mut claimed = harness.context(&guest);
    claimed.binding = ConnectionBinding::Participant {
        session_id: hosted.session_id.clone(),
        participant_id: hosted.host_id.clone(),
    };
    harness.assert_rejected(&claimed, plain_close, ErrorCode::InvalidReconnectState)?;

    // An unbound connection has no identity in any session.
    let unbound = harness.context(&connection(SPARE)?);
    let send = harness.envelope(Some(&hosted.session_id), chat("hi"))?;
    harness.assert_rejected(&unbound, send, ErrorCode::InvalidReconnectState)?;
    Ok(())
}

#[test]
fn validation_stages_run_in_order() -> TestResult {
    let budgets = Budgets {
        messages: 1,
        name_changes: 1,
        ..Budgets::GENEROUS
    };
    let mut harness = Harness::new(Realm::LocalNetwork, budgets)?;
    let host = connection(HOST)?;
    let hosted = harness.create(&host)?;
    // Spend the host's only message and only name change.
    harness.send(&host, chat("hi"))?;
    harness.send(&host, rename(NEW_NAME))?;
    let transfer_id = TransferId::parse(format!("trn_{:032x}", 7))?;
    let transfer = || {
        ClientEvent::from(TransferCommand::Accept(TransferReference {
            transfer_id: transfer_id.clone(),
        }))
    };

    let unbound = harness.context(&connection(SPARE)?);
    let mut routed = unbound.clone();
    routed.realm = Realm::HostedWeb;
    let bound = harness.context(&host);
    let session = Some(&hosted.session_id);
    let cases = [
        // The route realm is checked before anything else.
        (
            &routed,
            harness.envelope(session, transfer())?,
            ErrorCode::RealmMismatch,
        ),
        // Unavailable families are refused before identity checks.
        (
            &unbound,
            harness.envelope(session, transfer())?,
            ErrorCode::FeatureUnavailable,
        ),
        // A command's realm is checked before the connection binding.
        (
            &bound,
            harness.envelope(
                None,
                SessionCommand::Create(SessionCreate {
                    realm: Realm::HostedWeb,
                    display_name: RequestedDisplayName::new("bad name"),
                }),
            )?,
            ErrorCode::RealmMismatch,
        ),
        // Identity is checked before limits and fields.
        (
            &unbound,
            harness.envelope(session, chat(""))?,
            ErrorCode::InvalidReconnectState,
        ),
        // Limits are checked before fields.
        (
            &bound,
            harness.envelope(session, chat(""))?,
            ErrorCode::RateLimited,
        ),
        (
            &bound,
            harness.envelope(session, rename("Bad Name"))?,
            ErrorCode::NameChangeLimited,
        ),
    ];
    for (context, envelope, expected) in cases {
        harness.assert_rejected(context, envelope, expected)?;
    }

    // With budget left, the same invalid name fails the field check.
    let mut fresh = Harness::new(Realm::LocalNetwork, Budgets::GENEROUS)?;
    let fresh_host = fresh.create(&host)?;
    let context = fresh.context(&host);
    let invalid = fresh.envelope(Some(&fresh_host.session_id), rename("Bad Name"))?;
    fresh.assert_rejected(&context, invalid, ErrorCode::InvalidDisplayName)?;
    Ok(())
}

#[test]
fn joins_spend_pin_attempts_before_revealing_anything() -> TestResult {
    let budgets = Budgets {
        pin_attempts: 1,
        ..Budgets::GENEROUS
    };
    let mut harness = Harness::new(Realm::LocalNetwork, budgets)?;
    let (host, requester, spare) = (
        connection(HOST)?,
        connection(REQUESTER)?,
        connection(SPARE)?,
    );
    let hosted = harness.create(&host)?;
    let wrong = other_pin(&hosted.pin)?;
    let sessions = harness.store.snapshot();

    // A wrong PIN spends the requester's only attempt.
    assert_eq!(
        code(harness.join(&requester, &wrong, GUEST_NAME)),
        Some(ErrorCode::SessionUnavailable)
    );
    // Limits come before the name check and the PIN lookup, so even the
    // correct PIN reveals nothing.
    assert_eq!(
        code(harness.join(&requester, &hosted.pin, "Bad Name")),
        Some(ErrorCode::RateLimited)
    );
    // The name check comes before the PIN lookup.
    assert_eq!(
        code(harness.join(&spare, &wrong, "Bad Name")),
        Some(ErrorCode::InvalidDisplayName)
    );
    assert_eq!(harness.store.snapshot(), sessions);
    assert_eq!(harness.binding(&requester), ConnectionBinding::Unbound);
    assert_eq!(harness.binding(&spare), ConnectionBinding::Unbound);
    Ok(())
}

#[test]
fn approval_is_undone_when_the_new_credential_cannot_be_issued() -> TestResult {
    let mut harness = Harness::new(Realm::LocalNetwork, Budgets::GENEROUS)?;
    let (host, requester) = (connection(HOST)?, connection(REQUESTER)?);
    let hosted = harness.create(&host)?;
    let pending = join_request_id(&harness.join(&requester, &hosted.pin, GUEST_NAME)?)?;
    let before = harness.observe();

    // Enough random bytes for the participant identifier but not for its
    // reconnect credential.
    let mut random = LimitedRandom {
        inner: TestRandom::new(7),
        remaining: 16,
    };
    let context = harness.context(&host);
    let envelope = harness.envelope(Some(&hosted.session_id), approve(&pending))?;
    let result = harness.dispatcher.handle(
        &harness.store,
        &mut harness.limiters,
        &mut random,
        &context,
        envelope,
    );
    assert_eq!(code(result), Some(ErrorCode::Internal));
    assert_eq!(harness.observe(), before);

    // The request is still pending and can be approved.
    harness.send(&host, approve(&pending))?;
    assert!(matches!(
        harness.binding(&requester),
        ConnectionBinding::Participant { .. }
    ));
    Ok(())
}

#[test]
fn display_name_changes_keep_the_participant_identifier() -> TestResult {
    let budgets = Budgets {
        name_changes: 1,
        ..Budgets::GENEROUS
    };
    let mut harness = Harness::new(Realm::LocalNetwork, budgets)?;
    let (host, guest) = (connection(HOST)?, connection(GUEST)?);
    let hosted = harness.create(&host)?;
    let (guest_id, _) = harness.admit(&host, &guest, &hosted.pin)?;
    let new_name = validate_display_name(NEW_NAME, &NamePolicy::DEFAULT)?;

    let changed = harness.send(&guest, rename(NEW_NAME))?;
    assert_valid_envelopes(&changed)?;
    assert_eq!(
        changed.deliveries,
        vec![Delivery {
            recipient: Recipient::Participants,
            request_id: None,
            event: ServerEvent::Identity(IdentityEvent::Updated(IdentityUpdated {
                participant_id: guest_id.clone(),
                display_name: new_name.clone(),
            })),
        }]
    );
    let session = harness
        .store
        .session(&hosted.session_id)
        .ok_or("missing session")?;
    let participant = session.participant(&guest_id).ok_or("missing guest")?;
    assert_eq!(participant.display_name(), &new_name);
    assert_eq!(participant.role(), ParticipantRole::Member);

    let current = harness.send(&guest, IdentityCommand::Get(IdentityGet {}))?;
    assert!(matches!(
        current.deliveries.as_slice(),
        [Delivery {
            event: ServerEvent::Identity(IdentityEvent::Current(IdentityCurrent {
                participant_id,
                display_name,
            })),
            ..
        }] if *participant_id == guest_id && *display_name == new_name
    ));

    // Rejected changes leave the session and budgets unchanged.
    let host_context = harness.context(&host);
    let invalid = harness.envelope(Some(&hosted.session_id), rename("calm otter"))?;
    harness.assert_rejected(&host_context, invalid, ErrorCode::InvalidDisplayName)?;
    let guest_context = harness.context(&guest);
    let again = harness.envelope(Some(&hosted.session_id), rename(GUEST_NAME))?;
    harness.assert_rejected(&guest_context, again, ErrorCode::NameChangeLimited)?;
    Ok(())
}

#[test]
fn transfer_commands_are_unavailable_and_create_no_state() -> TestResult {
    let mut harness = Harness::new(Realm::LocalNetwork, Budgets::GENEROUS)?;
    let host = connection(HOST)?;
    let hosted = harness.create(&host)?;
    let context = harness.context(&host);

    let mut checked = 0;
    for event in client_events()? {
        if event.event_type().family() != EventFamily::Transfer {
            continue;
        }
        let envelope = harness.envelope(Some(&hosted.session_id), event)?;
        harness.assert_rejected(&context, envelope, ErrorCode::FeatureUnavailable)?;
        checked += 1;
    }
    // `file.request`, `file.accept`, `file.reject`, and `file.cancel`.
    assert_eq!(checked, 4);
    Ok(())
}

#[test]
fn file_transfer_capability_gates_transfer_commands_and_snapshots() -> TestResult {
    for file_transfer in [false, true] {
        let capabilities = CapabilitySet {
            file_transfer,
            ..CapabilitySet::DISABLED
        };
        let mut harness =
            Harness::with_capabilities(Realm::LocalNetwork, Budgets::GENEROUS, capabilities)?;
        let host = connection(HOST)?;
        let created = harness.send(
            &host,
            SessionCommand::Create(SessionCreate {
                realm: Realm::LocalNetwork,
                display_name: RequestedDisplayName::new(HOST_NAME),
            }),
        )?;
        let advertised = created
            .deliveries
            .iter()
            .find_map(|delivery| match &delivery.event {
                ServerEvent::Session(SessionEvent::Created(created)) => {
                    Some(created.session.capabilities)
                }
                _ => None,
            })
            .ok_or("expected session.created")?;
        assert_eq!(advertised, capabilities.session_capabilities());

        // Disabled: refused before identity. Enabled: identity is checked,
        // then, with no transfer policy, no transfer can be created.
        let (admitted, outsider) = if file_transfer {
            (
                ErrorCode::TransferUnavailable,
                ErrorCode::InvalidReconnectState,
            )
        } else {
            (ErrorCode::FeatureUnavailable, ErrorCode::FeatureUnavailable)
        };
        let session_id = created.session_id.clone();
        let host_context = harness.context(&host);
        let outsider_context = harness.context(&connection(SPARE)?);
        for event in client_events()? {
            if event.event_type().family() != EventFamily::Transfer {
                continue;
            }
            let envelope = harness.envelope(Some(&session_id), event.clone())?;
            harness.assert_rejected(&host_context, envelope, admitted)?;
            let envelope = harness.envelope(Some(&session_id), event)?;
            harness.assert_rejected(&outsider_context, envelope, outsider)?;
        }
    }
    Ok(())
}

/// The `game.invited` snapshot in a transition.
fn invited(
    transition: &Transition,
) -> Result<(InvitationReference, ParticipantId), Box<dyn Error>> {
    transition
        .deliveries
        .iter()
        .find_map(|delivery| match &delivery.event {
            ServerEvent::Game(GameEvent::Invited(invitation)) => Some((
                InvitationReference {
                    invitation_id: invitation.invitation_id.clone(),
                },
                invitation.inviter_id.clone(),
            )),
            _ => None,
        })
        .ok_or_else(|| "expected game.invited".into())
}

#[test]
fn game_invitations_use_the_sender_bound_to_the_connection() -> TestResult {
    let mut harness = Harness::new(Realm::LocalNetwork, Budgets::GENEROUS)?;
    let (host, guest, spare) = (connection(HOST)?, connection(GUEST)?, connection(SPARE)?);
    let hosted = harness.create(&host)?;
    let (guest_id, _) = harness.admit(&host, &guest, &hosted.pin)?;
    let (spare_id, _) = harness.admit(&host, &spare, &hosted.pin)?;
    let invite = |invitee: &ParticipantId| {
        ClientEvent::from(GameCommand::Invite(GameInvite {
            game: GameKind::TicTacToe,
            invitee_id: invitee.clone(),
        }))
    };

    // The invitation names the sender's canonical identity and reaches the
    // invited participant uncorrelated and the inviter correlated.
    let envelope = harness.envelope(Some(&hosted.session_id), invite(&guest_id))?;
    let request = envelope.request_id().cloned();
    let sent = harness.dispatch(&host, envelope)?;
    assert_valid_envelopes(&sent)?;
    let (reference, inviter) = invited(&sent)?;
    assert_eq!(inviter, hosted.host_id);
    let recipients: Vec<&Recipient> = sent.deliveries.iter().map(|d| &d.recipient).collect();
    assert_eq!(
        recipients,
        vec![
            &Recipient::Participant(guest_id.clone()),
            &Recipient::Participant(hosted.host_id.clone()),
        ]
    );
    let [to_guest, to_host] = sent.deliveries.as_slice() else {
        return Err("expected two deliveries".into());
    };
    assert_eq!(sent.envelope_for(to_guest, &guest)?.request_id(), None);
    assert_eq!(
        sent.envelope_for(to_host, &host)?.request_id(),
        request.as_ref()
    );

    // Self-invitations are refused; only the invited participant answers.
    let context = harness.context(&host);
    let to_self = harness.envelope(Some(&hosted.session_id), invite(&hosted.host_id))?;
    harness.assert_rejected(&context, to_self, ErrorCode::InviteeUnavailable)?;
    for (connection_id, command) in [
        (&host, GameCommand::Accept(reference.clone())),
        (&spare, GameCommand::Accept(reference.clone())),
        (&spare, GameCommand::Decline(reference.clone())),
    ] {
        let context = harness.context(connection_id);
        let envelope = harness.envelope(Some(&hosted.session_id), command)?;
        harness.assert_rejected(&context, envelope, ErrorCode::InactiveGame)?;
    }

    // Acceptance starts one game for exactly the two players.
    let accepted = harness.send(&guest, GameCommand::Accept(reference))?;
    assert_valid_envelopes(&accepted)?;
    let mut players = Vec::new();
    for delivery in &accepted.deliveries {
        let ServerEvent::Game(GameEvent::State(GameSnapshot::TicTacToe(state))) = &delivery.event
        else {
            return Err("expected game.state".into());
        };
        let [first, second] = &state.players;
        assert_eq!(first.participant_id, hosted.host_id);
        assert_eq!(second.participant_id, guest_id);
        assert_ne!(first.mark, second.mark);
        players.push(delivery.recipient.clone());
    }
    assert_eq!(
        players,
        vec![
            Recipient::Participant(hosted.host_id.clone()),
            Recipient::Participant(guest_id.clone()),
        ]
    );
    let games = harness
        .store
        .session(&hosted.session_id)
        .ok_or("missing session")?
        .games()
        .count();
    assert_eq!(games, 1);

    // A decline reaches the inviter.
    let sent = harness.send(&spare, invite(&hosted.host_id))?;
    let (reference, inviter) = invited(&sent)?;
    assert_eq!(inviter, spare_id);
    let declined = harness.send(&host, GameCommand::Decline(reference.clone()))?;
    assert_eq!(
        declined.deliveries.first(),
        Some(&Delivery {
            recipient: Recipient::Participant(spare_id),
            request_id: None,
            event: ServerEvent::Game(GameEvent::Declined(reference)),
        })
    );
    Ok(())
}

/// The game a `game.accept` transition started.
fn started_game(transition: &Transition) -> Result<GameId, Box<dyn Error>> {
    transition
        .deliveries
        .iter()
        .find_map(|delivery| match &delivery.event {
            ServerEvent::Game(GameEvent::State(GameSnapshot::TicTacToe(state))) => {
                Some(state.game_id.clone())
            }
            _ => None,
        })
        .ok_or_else(|| "expected game.state".into())
}

fn tic_tac_toe_move(game_id: &GameId, cell: i64) -> ClientEvent {
    GameCommand::Move(GameMove::TicTacToe(TicTacToeMove {
        game_id: game_id.clone(),
        cell,
    }))
    .into()
}

#[test]
fn game_moves_and_leaves_act_for_the_sender_bound_to_the_connection() -> TestResult {
    let mut harness = Harness::new(Realm::LocalNetwork, Budgets::GENEROUS)?;
    let (host, guest, spare) = (connection(HOST)?, connection(GUEST)?, connection(SPARE)?);
    let hosted = harness.create(&host)?;
    let (guest_id, _) = harness.admit(&host, &guest, &hosted.pin)?;
    harness.admit(&host, &spare, &hosted.pin)?;
    let sent = harness.send(
        &host,
        GameCommand::Invite(GameInvite {
            game: GameKind::TicTacToe,
            invitee_id: guest_id.clone(),
        }),
    )?;
    let (reference, _) = invited(&sent)?;
    let game_id = started_game(&harness.send(&guest, GameCommand::Accept(reference))?)?;
    let leave = || {
        ClientEvent::from(GameCommand::Leave(GameLeave {
            game_id: game_id.clone(),
        }))
    };

    // A bystander and the player without the turn are refused.
    for (connection_id, expected) in [
        (&spare, ErrorCode::NotAPlayer),
        (&guest, ErrorCode::NotYourTurn),
    ] {
        let context = harness.context(connection_id);
        let envelope = harness.envelope(Some(&hosted.session_id), tic_tac_toe_move(&game_id, 4))?;
        harness.assert_rejected(&context, envelope, expected)?;
    }

    // The move belongs to the sender, and both players receive the new
    // state. Only the sender's copy is correlated with its command.
    let envelope = harness.envelope(Some(&hosted.session_id), tic_tac_toe_move(&game_id, 4))?;
    let request = envelope.request_id().cloned();
    let moved = harness.dispatch(&host, envelope)?;
    assert_valid_envelopes(&moved)?;
    let [to_host, to_guest] = moved.deliveries.as_slice() else {
        return Err("expected two deliveries".into());
    };
    assert_eq!(
        to_host.recipient,
        Recipient::Participant(hosted.host_id.clone())
    );
    assert_eq!(to_guest.recipient, Recipient::Participant(guest_id.clone()));
    let ServerEvent::Game(GameEvent::State(GameSnapshot::TicTacToe(state))) = &to_guest.event
    else {
        return Err("expected game.state".into());
    };
    assert_eq!(state.board[4], Some(Mark::X));
    assert_eq!(state.turn, guest_id);
    assert_eq!(
        moved.envelope_for(to_host, &host)?.request_id(),
        request.as_ref()
    );
    assert_eq!(moved.envelope_for(to_guest, &guest)?.request_id(), None);

    // A bystander cannot abandon the game; a player can.
    let context = harness.context(&spare);
    let envelope = harness.envelope(Some(&hosted.session_id), leave())?;
    harness.assert_rejected(&context, envelope, ErrorCode::NotAPlayer)?;
    let left = harness.send(&guest, leave())?;
    assert_valid_envelopes(&left)?;
    let mut recipients = Vec::new();
    for delivery in &left.deliveries {
        let ServerEvent::Game(GameEvent::Finished(GameSnapshot::TicTacToe(state))) =
            &delivery.event
        else {
            return Err("expected game.finished".into());
        };
        assert_eq!(
            state.status,
            GameStatus::Abandoned {
                participant_id: guest_id.clone(),
            }
        );
        recipients.push(delivery.recipient.clone());
    }
    assert_eq!(
        recipients,
        vec![
            Recipient::Participant(hosted.host_id.clone()),
            Recipient::Participant(guest_id),
        ]
    );

    // A concluded game accepts no more moves.
    let context = harness.context(&host);
    let envelope = harness.envelope(Some(&hosted.session_id), tic_tac_toe_move(&game_id, 0))?;
    harness.assert_rejected(&context, envelope, ErrorCode::InactiveGame)?;
    Ok(())
}

#[test]
fn reconnection_rebinds_only_through_the_server_issued_credential() -> TestResult {
    let mut harness = Harness::new(Realm::LocalNetwork, Budgets::GENEROUS)?;
    let (host, guest, spare) = (connection(HOST)?, connection(GUEST)?, connection(SPARE)?);
    let hosted = harness.create(&host)?;
    let (guest_id, credential) = harness.admit(&host, &guest, &hosted.pin)?;

    // The guest's transport drops; the server records the grace period.
    let reconnect_policy = harness.dispatcher.policies().reconnect;
    harness
        .store
        .update(&hosted.session_id, |session| {
            session.disconnect(&guest, &reconnect_policy, NOW)
        })
        .flatten()
        .ok_or("guest should enter its grace period")?;
    harness.bindings.remove(&guest);

    let reconnect = |credential: &ReconnectCredential| SessionReconnect {
        realm: Realm::LocalNetwork,
        reconnect_credential: credential.clone(),
    };
    let unknown_session = SessionId::parse(format!("ses_{:032x}", 0xbeef))?;
    let forged = ReconnectCredential::new("f".repeat(64))?;
    let unbound = harness.context(&spare);
    let bound = harness.context(&host);
    let cases = [
        (&unbound, Some(&hosted.session_id), reconnect(&forged)),
        (&unbound, Some(&unknown_session), reconnect(&credential)),
        (&bound, Some(&hosted.session_id), reconnect(&credential)),
    ];
    for (context, session, command) in cases {
        let envelope = harness.envelope(session, SessionCommand::Reconnect(command))?;
        harness.assert_rejected(context, envelope, ErrorCode::InvalidReconnectState)?;
    }

    let envelope = harness.envelope(
        Some(&hosted.session_id),
        SessionCommand::Reconnect(reconnect(&credential)),
    )?;
    let restored = harness.dispatch(&spare, envelope)?;
    assert_valid_envelopes(&restored)?;
    assert_eq!(
        harness.binding(&spare),
        ConnectionBinding::Participant {
            session_id: hosted.session_id.clone(),
            participant_id: guest_id.clone(),
        }
    );
    assert!(matches!(
        restored.deliveries.first().map(|delivery| &delivery.event),
        Some(ServerEvent::Session(SessionEvent::Joined(joined)))
            if joined.restored && joined.participant_id == guest_id
    ));
    Ok(())
}

#[test]
fn rejection_departure_and_close_return_connections_to_unbound() -> TestResult {
    let mut harness = Harness::new(Realm::LocalNetwork, Budgets::GENEROUS)?;
    let (host, guest, requester) = (
        connection(HOST)?,
        connection(GUEST)?,
        connection(REQUESTER)?,
    );
    let hosted = harness.create(&host)?;
    harness.admit(&host, &guest, &hosted.pin)?;
    let join = harness.envelope(
        None,
        SessionCommand::Join(SessionJoin {
            realm: Realm::LocalNetwork,
            pin: hosted.pin.clone(),
            display_name: RequestedDisplayName::new(GUEST_NAME),
        }),
    )?;
    let join_request = join.request_id().cloned();
    let pending = join_request_id(&harness.dispatch(&requester, join)?)?;

    // The rejected requester hears back on its own request and is unbound.
    let rejected = harness.send(
        &host,
        SessionCommand::RejectJoin(JoinDecision {
            join_request_id: pending,
        }),
    )?;
    assert_valid_envelopes(&rejected)?;
    let notice = rejected.deliveries.first().ok_or("missing rejection")?;
    assert!(matches!(
        &notice.event,
        ServerEvent::System(SystemEvent::Error(payload)) if payload.code() == ErrorCode::JoinRejected
    ));
    assert_eq!(
        rejected.envelope_for(notice, &requester)?.request_id(),
        join_request.as_ref()
    );
    assert_eq!(harness.binding(&requester), ConnectionBinding::Unbound);

    let left = harness.send(&guest, SessionCommand::Leave(SessionLeave {}))?;
    assert_valid_envelopes(&left)?;
    assert_eq!(harness.binding(&guest), ConnectionBinding::Unbound);

    let stale = harness.context(&host);
    let closed = harness.send(&host, close())?;
    assert_valid_envelopes(&closed)?;
    assert_eq!(harness.binding(&host), ConnectionBinding::Unbound);
    assert!(harness.store.snapshot().is_empty());

    // A context issued before the close is refused once the session is gone.
    let send = harness.envelope(Some(&hosted.session_id), chat("hi"))?;
    harness.assert_rejected(&stale, send, ErrorCode::SessionClosed)?;
    Ok(())
}

#[test]
fn expired_sessions_reject_commands_before_the_sweep_runs() -> TestResult {
    let mut harness = Harness::new(Realm::LocalNetwork, Budgets::GENEROUS)?;
    let (host, guest) = (connection(HOST)?, connection(GUEST)?);
    let hosted = harness.create(&host)?;
    harness.admit(&host, &guest, &hosted.pin)?;
    harness.now = harness
        .store
        .session(&hosted.session_id)
        .ok_or("missing session")?
        .expires_at();

    let context = harness.context(&host);
    for event in [
        chat("late"),
        rename(NEW_NAME),
        IdentityCommand::Get(IdentityGet {}).into(),
        SessionCommand::Leave(SessionLeave {}).into(),
        close(),
    ] {
        let envelope = harness.envelope(Some(&hosted.session_id), event)?;
        harness.assert_rejected(&context, envelope, ErrorCode::SessionClosed)?;
    }
    Ok(())
}

/// A `session.create` for the harness realm.
fn create_with(name: &str) -> ClientEvent {
    SessionCommand::Create(SessionCreate {
        realm: Realm::LocalNetwork,
        display_name: RequestedDisplayName::new(name),
    })
    .into()
}

/// The context of an unbound connection whose trusted peer is `peer`.
fn context_from_peer(harness: &Harness, connection_id: &ConnectionId, peer: u8) -> CommandContext {
    let mut context = harness.context(connection_id);
    context.peer_scope = RateScope::Address(std::net::IpAddr::from([192, 168, 1, peer]));
    context
}

#[test]
fn session_creation_is_limited_per_peer_scope() -> TestResult {
    use crate::{LimitError, LimitedOperation};

    const CREATES: u8 = 3;
    let budgets = Budgets {
        session_creates: u32::from(CREATES),
        ..Budgets::GENEROUS
    };
    let mut harness = Harness::new(Realm::LocalNetwork, budgets)?;
    let (pin_before, join_before) = (
        harness
            .limiters
            .limiter(LimitedOperation::PinAttempt)
            .clone(),
        harness.limiters.limiter(LimitedOperation::Join).clone(),
    );

    // Under the limit, each create from the same peer on its own unbound
    // connection succeeds and leaves a session in the store.
    for n in 0..CREATES {
        let connection_id = connection(10 + n)?;
        let context = context_from_peer(&harness, &connection_id, 1);
        let envelope = harness.envelope(None, create_with(HOST_NAME))?;
        let transition = harness.dispatch_with(&context, envelope)?;
        assert!(harness
            .store
            .snapshot()
            .contains_key(&transition.session_id));
        assert_eq!(harness.store.snapshot().len(), usize::from(n) + 1);
        assert!(matches!(
            harness.binding(&connection_id),
            ConnectionBinding::Participant { .. }
        ));
    }

    // Over the limit, the next create is refused and nothing changes: no
    // session, no binding, no limiter change, and no random bytes drawn.
    let refused_connection = connection(20)?;
    let refused = context_from_peer(&harness, &refused_connection, 1);
    let envelope = harness.envelope(None, create_with(HOST_NAME))?;
    let before = harness.observe();
    let outcome = harness.dispatch_with(&refused, envelope);
    assert!(matches!(
        outcome,
        Err(DomainError::Limit(LimitError::RateLimited {
            operation: LimitedOperation::SessionCreate,
            ..
        }))
    ));
    assert_eq!(code(outcome), Some(ErrorCode::RateLimited));
    assert_eq!(harness.observe(), before);
    assert_eq!(harness.store.snapshot().len(), usize::from(CREATES));
    assert_eq!(
        harness.binding(&refused_connection),
        ConnectionBinding::Unbound
    );

    // Another peer still creates, and the PIN-attempt and join budgets were
    // never spent.
    let other_connection = connection(21)?;
    let other = context_from_peer(&harness, &other_connection, 2);
    let envelope = harness.envelope(None, create_with(HOST_NAME))?;
    harness.dispatch_with(&other, envelope)?;
    assert_eq!(harness.store.snapshot().len(), usize::from(CREATES) + 1);
    assert_eq!(
        harness.limiters.limiter(LimitedOperation::PinAttempt),
        &pin_before
    );
    assert_eq!(
        harness.limiters.limiter(LimitedOperation::Join),
        &join_before
    );
    Ok(())
}

#[test]
fn failed_session_creations_still_spend_the_creation_budget() -> TestResult {
    let budgets = Budgets {
        session_creates: 1,
        ..Budgets::GENEROUS
    };
    let mut harness = Harness::new(Realm::LocalNetwork, budgets)?;

    // The field check runs after the rate check, so an invalid name pays.
    let first = context_from_peer(&harness, &connection(10)?, 1);
    let invalid = harness.envelope(None, create_with("Bad Name"))?;
    assert_eq!(
        code(harness.dispatch_with(&first, invalid)),
        Some(ErrorCode::InvalidDisplayName)
    );
    assert!(harness.store.snapshot().is_empty());

    let second = context_from_peer(&harness, &connection(11)?, 1);
    let valid = harness.envelope(None, create_with(HOST_NAME))?;
    harness.assert_rejected(&second, valid, ErrorCode::RateLimited)?;
    assert!(harness.store.snapshot().is_empty());
    Ok(())
}

type TransferSession = (Harness, Hosted, [ConnectionId; 3], [ParticipantId; 2]);

/// A local network session with file transfer enabled, its host, and two
/// admitted members.
fn transfer_session() -> Result<TransferSession, Box<dyn Error>> {
    let capabilities = CapabilitySet {
        file_transfer: true,
        ..CapabilitySet::DISABLED
    };
    let mut harness =
        Harness::with_capabilities(Realm::LocalNetwork, Budgets::GENEROUS, capabilities)?;
    harness.dispatcher =
        harness
            .dispatcher
            .with_transfer_policy(TransferPolicy::new(TransferLimits {
                max_file_bytes: 1_024,
                max_file_name_bytes: 64,
                max_active_per_participant: 2,
                max_active_per_session: 4,
                transfer_lifetime: Duration::from_secs(60),
            })?);
    let connections = [connection(HOST)?, connection(GUEST)?, connection(SPARE)?];
    let hosted = harness.create(&connections[0])?;
    let (receiver, _) = harness.admit(&connections[0], &connections[1], &hosted.pin)?;
    let (bystander, _) = harness.admit(&connections[0], &connections[2], &hosted.pin)?;
    Ok((harness, hosted, connections, [receiver, bystander]))
}

fn offer(receiver_id: &ParticipantId) -> ClientEvent {
    TransferCommand::Request(FileRequest {
        receiver_id: receiver_id.clone(),
        file_name: "../photo.jpg".to_owned(),
        content_type: "image/jpeg".to_owned(),
        size_bytes: 3,
        sha256: None,
    })
    .into()
}

fn requested_id(transition: &Transition) -> Result<TransferId, Box<dyn Error>> {
    transition
        .deliveries
        .iter()
        .find_map(|delivery| match &delivery.event {
            ServerEvent::Transfer(TransferEvent::Requested(requested)) => {
                Some(requested.transfer_id.clone())
            }
            _ => None,
        })
        .ok_or_else(|| "expected file.requested".into())
}

fn accept(transfer_id: &TransferId) -> ClientEvent {
    TransferCommand::Accept(TransferReference {
        transfer_id: transfer_id.clone(),
    })
    .into()
}

fn revokes(steps: &[CleanupAction], id: &TransferId) -> bool {
    steps.contains(&CleanupAction::RevokeUploadAuthorization {
        transfer_id: id.clone(),
    })
}

#[test]
fn receiver_consent_issues_a_single_use_token_to_the_sender() -> TestResult {
    let (mut harness, hosted, [host, guest, spare], [receiver, _]) = transfer_session()?;
    let requested = harness.send(&host, offer(&receiver))?;
    assert_valid_envelopes(&requested)?;
    let id = requested_id(&requested)?;
    let asked: Vec<&Recipient> = requested
        .deliveries
        .iter()
        .filter(|delivery| {
            matches!(
                delivery.event,
                ServerEvent::Transfer(TransferEvent::RequestReceived(_))
            )
        })
        .map(|delivery| &delivery.recipient)
        .collect();
    assert_eq!(asked, [&Recipient::Participant(receiver)]);

    // Only the receiver can consent.
    for other in [&host, &spare] {
        assert_eq!(
            code(harness.send(other, accept(&id))),
            Some(ErrorCode::TransferNotAuthorized)
        );
    }
    let accepted = harness.send(&guest, accept(&id))?;
    assert_valid_envelopes(&accepted)?;
    let [delivery] = accepted.deliveries.as_slice() else {
        return Err("expected one authorization".into());
    };
    assert_eq!(
        delivery.recipient,
        Recipient::Participant(hosted.host_id.clone())
    );
    let ServerEvent::Transfer(TransferEvent::Authorized(authorized)) = &delivery.event else {
        return Err("expected file.authorized".into());
    };

    let token = authorized.upload_token.clone();
    let now = harness.now;
    let redeem = |harness: &mut Harness| {
        harness
            .store
            .update(&hosted.session_id, |session| {
                session.redeem_upload(&id, Some(&token), now)
            })
            .ok_or("session is missing")
    };
    assert!(redeem(&mut harness)?.is_ok());
    // A replay is refused again and again; the upload is untouched.
    for _ in 0..2 {
        let replay = redeem(&mut harness)?.err().ok_or("replay must fail")?;
        assert_eq!(replay.code(), ErrorCode::TokenUsed);
    }
    Ok(())
}

/// Requests and accepts a transfer, returning its identifier and token.
fn accepted_transfer(
    harness: &mut Harness,
    host: &ConnectionId,
    guest: &ConnectionId,
    receiver: &ParticipantId,
    sha256: Option<Sha256Digest>,
) -> Result<(TransferId, UploadToken), Box<dyn Error>> {
    let request = TransferCommand::Request(FileRequest {
        receiver_id: receiver.clone(),
        file_name: "photo.jpg".to_owned(),
        content_type: "image/jpeg".to_owned(),
        size_bytes: 3,
        sha256,
    });
    let id = requested_id(&harness.send(host, ClientEvent::from(request))?)?;
    let accepted = harness.send(guest, accept(&id))?;
    let token = accepted
        .deliveries
        .iter()
        .find_map(|delivery| match &delivery.event {
            ServerEvent::Transfer(TransferEvent::Authorized(authorized)) => {
                Some(authorized.upload_token.clone())
            }
            _ => None,
        })
        .ok_or("expected file.authorized")?;
    Ok((id, token))
}

#[test]
fn a_bad_token_leaves_the_transfer_until_it_expires() -> TestResult {
    let (mut harness, hosted, [host, guest, _], [receiver, _]) = transfer_session()?;
    let (id, token) = accepted_transfer(&mut harness, &host, &guest, &receiver, None)?;
    let wrong = UploadToken::new("wrong")?;
    let late = NOW.checked_add(Duration::from_secs(60)).ok_or("deadline")?;
    harness
        .store
        .update(&hosted.session_id, |session| -> TestResult {
            let before = session.transfer(&id).cloned();
            for (presented, now) in [(None, NOW), (Some(&wrong), NOW), (Some(&token), late)] {
                assert!(session.redeem_upload(&id, presented, now).is_err());
                assert_eq!(session.transfer(&id).cloned(), before);
            }
            assert!(revokes(&session.expire_transfers(late), &id));
            Ok(())
        })
        .ok_or("session is missing")?
}

#[test]
fn a_verified_upload_is_downloadable_until_completed_or_expired() -> TestResult {
    let (mut harness, hosted, [host, guest, _], [receiver, _]) = transfer_session()?;
    let digest = Sha256Digest::from_bytes([7; 32]);
    let (id, token) = accepted_transfer(&mut harness, &host, &guest, &receiver, Some(digest))?;
    let late = NOW.checked_add(Duration::from_secs(60)).ok_or("deadline")?;
    harness
        .store
        .update(&hosted.session_id, |session| -> TestResult {
            // Not uploading yet.
            assert!(session
                .mark_upload_verified(&id, Some(digest), NOW)
                .is_err());
            session.redeem_upload(&id, Some(&token), NOW)?;

            let before = session.transfer(&id).cloned();
            for (computed, now) in [
                (None, NOW),
                (Some(Sha256Digest::from_bytes([8; 32])), NOW),
                (Some(digest), late),
            ] {
                assert!(session.mark_upload_verified(&id, computed, now).is_err());
                assert_eq!(session.transfer(&id).cloned(), before);
            }

            let ready = session.mark_upload_verified(&id, Some(digest), NOW)?;
            let [delivery] = ready.as_slice() else {
                return Err("expected one file.ready".into());
            };
            assert_eq!(delivery.recipient, Recipient::Participant(receiver.clone()));
            assert!(matches!(
                delivery.event,
                ServerEvent::Transfer(TransferEvent::Ready(_))
            ));
            assert!(session
                .mark_upload_verified(&id, Some(digest), NOW)
                .is_err());

            // An interrupted download can be authorized again.
            for _ in 0..2 {
                assert!(session.authorize_download(&receiver, &id, NOW).is_ok());
            }
            assert!(session.authorize_download(&receiver, &id, late).is_err());
            session.end_transfer(&id, TransferOutcome::Completed)?;
            assert!(session.transfer(&id).is_none());
            Ok(())
        })
        .ok_or("session is missing")?
}

#[test]
fn the_receiver_can_cancel_after_accepting() -> TestResult {
    let (mut harness, hosted, [host, guest, spare], [receiver, _]) = transfer_session()?;
    for stage in ["authorized", "uploading", "ready"] {
        let (id, token) = accepted_transfer(&mut harness, &host, &guest, &receiver, None)?;
        harness
            .store
            .update(&hosted.session_id, |session| -> TestResult {
                if stage != "authorized" {
                    session.redeem_upload(&id, Some(&token), NOW)?;
                }
                if stage == "ready" {
                    session.mark_upload_verified(&id, None, NOW)?;
                }
                Ok(())
            })
            .ok_or("session is missing")??;
        let reject = || {
            ClientEvent::from(TransferCommand::Reject(TransferReference {
                transfer_id: id.clone(),
            }))
        };
        assert_eq!(
            code(harness.send(&spare, reject())),
            Some(ErrorCode::TransferNotAuthorized),
            "{stage}"
        );
        let cancelled = harness.send(&guest, reject())?;
        assert!(revokes(&cancelled.cleanup, &id), "{stage}");
        assert!(
            cancelled
                .cleanup
                .contains(&CleanupAction::DeleteTemporaryFile {
                    transfer_id: id.clone()
                }),
            "{stage}"
        );
    }
    Ok(())
}

#[test]
fn rejection_expiry_departure_and_close_clean_up_transfers() -> TestResult {
    let (mut harness, _, [host, guest, _], [receiver, _]) = transfer_session()?;
    let id = requested_id(&harness.send(&host, offer(&receiver))?)?;
    let rejected = harness.send(
        &guest,
        ClientEvent::from(TransferCommand::Reject(TransferReference {
            transfer_id: id.clone(),
        })),
    )?;
    assert!(revokes(&rejected.cleanup, &id));
    assert_eq!(
        code(harness.send(&guest, accept(&id))),
        Some(ErrorCode::TransferUnavailable)
    );

    let id = requested_id(&harness.send(&host, offer(&receiver))?)?;
    harness.now = NOW.checked_add(Duration::from_secs(60)).ok_or("deadline")?;
    assert_eq!(
        code(harness.send(&guest, accept(&id))),
        Some(ErrorCode::TransferExpired)
    );

    let id = requested_id(&harness.send(&host, offer(&receiver))?)?;
    let left = harness.send(&guest, SessionCommand::Leave(SessionLeave {}))?;
    assert!(revokes(&left.cleanup, &id));

    let (mut harness, _, [host, _, _], [receiver, _]) = transfer_session()?;
    let id = requested_id(&harness.send(&host, offer(&receiver))?)?;
    let closed = harness.send(&host, close())?;
    assert!(revokes(&closed.cleanup, &id));
    Ok(())
}
