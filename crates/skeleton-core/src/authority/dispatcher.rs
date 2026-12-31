//! The authoritative command dispatcher.

use super::context::{CommandContext, ConnectionBinding};
use super::store::SessionStore;
use super::transition::{BindingUpdate, Transition};
use crate::identity::NamePolicy;
use crate::protocol::chat::{ChatCommand, ChatSend};
use crate::protocol::game::{GameCommand, GameInvite, GameLeave, GameMove, InvitationReference};
use crate::protocol::identity::{IdentityCommand, IdentityCurrent, IdentityEvent, IdentitySet};
use crate::protocol::session::{
    JoinDecision, SessionCommand, SessionCreate, SessionJoin, SessionReconnect,
};
use crate::protocol::transfer::{TransferCommand, TransferEvent};
use crate::protocol::{ClientEnvelope, ClientEvent, ErrorField, ServerEvent};
use crate::rate_limit::{RateLimiters, RateScope};
use crate::session::{
    prepare_create, prepare_join, ChatPolicy, ChatSender, CleanupAction, Delivery, Departure,
    GamePolicy, JoinRequester, NameChangeRequest, Recipient, ReconnectPolicy, Session,
    SessionPolicy,
};
use crate::transfer::TransferPolicy;
use crate::{
    CapabilitySet, DomainError, IdentityError, IsolationError, LimitedOperation, ParticipantId,
    ProtocolError, RandomSource, Realm, RequestId, SessionError, SessionId, Timestamp,
    TransferError, UnavailableReason,
};

const REQUEST_ID_FIELD: ErrorField = ErrorField::from_static("request_id");

/// The validated policies the dispatcher enforces.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CommandPolicies {
    /// Display-name validation for `session.create`, `session.join`, and
    /// `identity.set`.
    pub names: NamePolicy,
    /// Capacities and deadlines for new sessions.
    pub sessions: SessionPolicy,
    /// Chat message and history limits.
    pub chat: ChatPolicy,
    /// Connection grace periods and reconnection.
    pub reconnect: ReconnectPolicy,
    /// Game invitation and move deadlines.
    pub games: GamePolicy,
}

/// The server authority for one realm.
///
/// [`CommandDispatcher::handle`] validates one decoded command against its
/// trusted [`CommandContext`] and canonical session state, then applies at
/// most one atomic session transition. See the [module
/// documentation](super) for the validation order.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CommandDispatcher {
    realm: Realm,
    policies: CommandPolicies,
    capabilities: CapabilitySet,
    transfers: Option<TransferPolicy>,
}

/// The inputs every command handler shares.
struct Command<'a> {
    context: &'a CommandContext,
    request_id: RequestId,
    /// The envelope's client-supplied `session`. Untrusted.
    addressed: Option<SessionId>,
}

impl Command<'_> {
    fn transition(&self, session_id: SessionId) -> Transition {
        Transition::new(
            session_id,
            self.context.connection_id.clone(),
            self.request_id.clone(),
        )
    }

    /// A direct response to the sending connection.
    fn reply(&self, event: ServerEvent) -> Delivery {
        Delivery {
            recipient: Recipient::Connection(self.context.connection_id.clone()),
            request_id: Some(self.request_id.clone()),
            event,
        }
    }

    const fn now(&self) -> Timestamp {
        self.context.now
    }

    /// The trusted rate scope of an admitted participant's own operations.
    fn participant_scope(participant_id: &ParticipantId) -> RateScope {
        RateScope::Participant(participant_id.clone())
    }
}

impl CommandDispatcher {
    /// Creates the authority for `realm` with the server's fixed optional
    /// `capabilities`.
    #[must_use]
    pub const fn new(realm: Realm, policies: CommandPolicies, capabilities: CapabilitySet) -> Self {
        Self {
            realm,
            policies,
            capabilities,
            transfers: None,
        }
    }

    /// Sets the file-transfer limits. Without them, or with the capability
    /// disabled, no transfer can be created.
    #[must_use]
    pub const fn with_transfer_policy(mut self, policy: TransferPolicy) -> Self {
        self.transfers = Some(policy);
        self
    }

    /// Returns the realm this authority serves.
    #[must_use]
    pub const fn realm(&self) -> Realm {
        self.realm
    }

    /// Returns the policies this authority enforces.
    #[must_use]
    pub const fn policies(&self) -> &CommandPolicies {
        &self.policies
    }

    /// Returns the optional capabilities this authority serves. New sessions
    /// advertise them in their snapshots.
    #[must_use]
    pub const fn capabilities(&self) -> CapabilitySet {
        self.capabilities
    }

    /// Validates and applies one decoded command.
    ///
    /// `context` must come from server-issued connection state. The
    /// envelope's `session` field and every payload field are untrusted:
    /// identity, role, ownership, and turn always come from `context` and
    /// canonical session state. `limiters` and `random` are the server's
    /// shared rate limiters and cryptographically secure random source.
    ///
    /// On success the canonical state change is already applied and the
    /// returned [`Transition`] lists what to deliver and clean up. On
    /// failure no session changed. Rate budgets change only where a failed
    /// attempt must still count, which is the PIN-attempt and join budget of
    /// a `session.join` that passed its rate check and the session-creation
    /// budget of a `session.create` that reached its rate check.
    pub fn handle<S: SessionStore>(
        &self,
        store: &S,
        limiters: &mut RateLimiters,
        random: &mut dyn RandomSource,
        context: &CommandContext,
        envelope: ClientEnvelope,
    ) -> Result<Transition, DomainError> {
        self.ensure_realm(context.realm)?;
        let (addressed, request_id, event) = envelope.into_parts();
        let request_id = request_id.ok_or(ProtocolError::MalformedMessage {
            field: Some(REQUEST_ID_FIELD),
        })?;
        let command = Command {
            context,
            request_id,
            addressed,
        };
        match event {
            ClientEvent::Identity(IdentityCommand::Get(_)) => self.identity_get(store, &command),
            ClientEvent::Identity(IdentityCommand::Set(set)) => {
                self.identity_set(store, limiters, &command, &set)
            }
            ClientEvent::Session(SessionCommand::Create(create)) => {
                self.create(store, limiters, random, &command, &create)
            }
            ClientEvent::Session(SessionCommand::Join(join)) => {
                self.join(store, limiters, random, &command, &join)
            }
            ClientEvent::Session(SessionCommand::Reconnect(reconnect)) => {
                self.reconnect(store, random, &command, &reconnect)
            }
            ClientEvent::Session(SessionCommand::ApproveJoin(decision)) => {
                self.approve_join(store, random, &command, &decision)
            }
            ClientEvent::Session(SessionCommand::RejectJoin(decision)) => {
                self.reject_join(store, &command, &decision)
            }
            ClientEvent::Session(SessionCommand::Leave(_)) => self.leave(store, &command),
            ClientEvent::Session(SessionCommand::Close(_)) => self.close(store, &command),
            ClientEvent::Chat(ChatCommand::Send(send)) => {
                self.send_chat(store, limiters, random, &command, &send)
            }
            ClientEvent::Game(GameCommand::Invite(invite)) => {
                self.invite_to_game(store, random, &command, &invite)
            }
            ClientEvent::Game(GameCommand::Accept(reference)) => {
                self.accept_game_invitation(store, random, &command, &reference)
            }
            ClientEvent::Game(GameCommand::Decline(reference)) => {
                self.decline_game_invitation(store, &command, &reference)
            }
            ClientEvent::Game(GameCommand::Move(game_move)) => {
                self.play_game_move(store, &command, &game_move)
            }
            ClientEvent::Game(GameCommand::Leave(leave)) => {
                self.leave_game(store, &command, &leave)
            }
            ClientEvent::Transfer(transfer) => {
                self.transfer(store, limiters, random, &command, &transfer)
            }
        }
    }

    /// Transfer commands: `file.request`, `file.accept`, `file.reject`, and
    /// `file.cancel`.
    ///
    /// With file transfer disabled, every transfer command fails with
    /// `FEATURE_UNAVAILABLE` before the connection binding or session is
    /// examined. Enabled without a [`TransferPolicy`], an admitted
    /// participant's command fails with `TRANSFER_UNAVAILABLE`.
    /// `file.request` spends the sender's upload rate budget.
    fn transfer<S: SessionStore>(
        &self,
        store: &S,
        limiters: &mut RateLimiters,
        random: &mut dyn RandomSource,
        command: &Command<'_>,
        transfer: &TransferCommand,
    ) -> Result<Transition, DomainError> {
        self.capabilities.require_file_transfer()?;
        let (session_id, (deliveries, cleanup)) =
            self.as_participant(store, command, |session, actor| {
                let policy = self.transfers.as_ref().ok_or(TransferError::Unavailable)?;
                let now = command.now();
                Ok(match transfer {
                    TransferCommand::Request(request) => {
                        let scope = Command::participant_scope(actor);
                        let received_at = command.context.received_at;
                        limiters.check(LimitedOperation::Upload, &scope, received_at)?;
                        let deliveries =
                            session.request_file(actor, request, policy, random, now)?;
                        // Admitted by the check above, so this cannot fail.
                        limiters.acquire(LimitedOperation::Upload, &scope, received_at)?;
                        (deliveries, Vec::new())
                    }
                    TransferCommand::Accept(reference) => (
                        session.accept_file(actor, &reference.transfer_id, random, now)?,
                        Vec::new(),
                    ),
                    TransferCommand::Reject(reference) => (
                        Vec::new(),
                        session.reject_file(actor, &reference.transfer_id, now)?,
                    ),
                    TransferCommand::Cancel(reference) => (
                        Vec::new(),
                        session.cancel_file(actor, &reference.transfer_id, now)?,
                    ),
                })
            })?;
        let mut transition = command.transition(session_id);
        transition.deliveries = deliveries
            .into_iter()
            .map(|delivery| match delivery.event {
                // `file.requested` answers the command, so it is correlated.
                ServerEvent::Transfer(TransferEvent::Requested(_)) => command.reply(delivery.event),
                _ => delivery,
            })
            .collect();
        transition.cleanup = cleanup;
        Ok(transition)
    }

    /// `identity.get`: answers with the sender's canonical identity.
    fn identity_get<S: SessionStore>(
        &self,
        store: &S,
        command: &Command<'_>,
    ) -> Result<Transition, DomainError> {
        let (session_id, current) = self.as_participant(store, command, |session, actor| {
            let participant = session
                .participant(actor)
                .ok_or(IdentityError::InvalidReconnectState)?;
            Ok(IdentityCurrent {
                participant_id: actor.clone(),
                display_name: participant.display_name().clone(),
            })
        })?;
        let mut transition = command.transition(session_id);
        transition
            .deliveries
            .push(command.reply(ServerEvent::Identity(IdentityEvent::Current(current))));
        Ok(transition)
    }

    /// `identity.set`: changes the sender's own display name.
    fn identity_set<S: SessionStore>(
        &self,
        store: &S,
        limiters: &mut RateLimiters,
        command: &Command<'_>,
        set: &IdentitySet,
    ) -> Result<Transition, DomainError> {
        let (session_id, changed) = self.as_participant(store, command, |session, actor| {
            let request = NameChangeRequest {
                participant_id: actor.clone(),
                rate_scope: Command::participant_scope(actor),
                received_at: command.context.received_at,
            };
            session.change_display_name(
                &request,
                set,
                &self.policies.names,
                limiters,
                command.now(),
            )
        })?;
        let mut transition = command.transition(session_id);
        transition.deliveries = changed.deliveries;
        Ok(transition)
    }

    /// `session.create`: creates a session with the sender as host.
    ///
    /// A hosted web authority creates sessions only when its capabilities
    /// enable public session creation, because anyone who reaches a hosted
    /// service could otherwise create sessions on it. Otherwise the command
    /// fails with `FEATURE_UNAVAILABLE` before anything else is examined or
    /// spent. A local network authority always accepts creation from the
    /// TUI host.
    ///
    /// Spends one session-creation token from the peer scope before any
    /// field validation or random draw, so a failed attempt still counts and
    /// an over-limit request changes nothing.
    fn create<S: SessionStore>(
        &self,
        store: &S,
        limiters: &mut RateLimiters,
        random: &mut dyn RandomSource,
        command: &Command<'_>,
        create: &SessionCreate,
    ) -> Result<Transition, DomainError> {
        if self.realm == Realm::HostedWeb {
            self.capabilities.require_public_session_creation()?;
        }
        self.ensure_realm(create.realm)?;
        ensure_unbound(command.context)?;
        limiters.acquire(
            LimitedOperation::SessionCreate,
            &command.context.peer_scope,
            command.context.received_at,
        )?;
        let request = prepare_create(
            self.realm,
            self.capabilities.session_capabilities(),
            create,
            command.context.connection_id.clone(),
            &self.policies.names,
        )?;
        let (session_id, host_id, created) = store.insert_with(|directory| {
            let mut created = Session::create(
                request,
                self.policies.sessions,
                directory,
                random,
                command.now(),
            )?;
            let credential = created.issue_host_credential(random)?;
            let event = created.created_event(credential);
            let session_id = created.session().id().clone();
            let host_id = created.session().host_id().clone();
            Ok((created.into_session(), (session_id, host_id, event)))
        })?;

        let mut transition = command.transition(session_id.clone());
        transition.bindings.push(BindingUpdate {
            connection_id: command.context.connection_id.clone(),
            binding: ConnectionBinding::Participant {
                session_id,
                participant_id: host_id,
            },
        });
        transition.deliveries.push(command.reply(created));
        Ok(transition)
    }

    /// `session.join`: asks the host of the session selected by PIN for
    /// admission.
    ///
    /// The realm, rate, and display-name checks run before the PIN lookup,
    /// so their outcome never reveals whether a session matched.
    fn join<S: SessionStore>(
        &self,
        store: &S,
        limiters: &mut RateLimiters,
        random: &mut dyn RandomSource,
        command: &Command<'_>,
        join: &SessionJoin,
    ) -> Result<Transition, DomainError> {
        self.ensure_realm(join.realm)?;
        ensure_unbound(command.context)?;
        let requester = JoinRequester {
            connection_id: command.context.connection_id.clone(),
            request_id: command.request_id.clone(),
            rate_scope: command.context.peer_scope.clone(),
        };
        let attempt = prepare_join(
            self.realm,
            requester,
            join,
            &self.policies.names,
            limiters,
            command.context.received_at,
        )?;
        let pin = attempt.pin().clone();
        let (session_id, requested) = store
            .update_by_pin(&pin, |session| -> Result<_, DomainError> {
                let requested = session.request_join(attempt, random, command.now())?;
                Ok((session.id().clone(), requested))
            })
            .unwrap_or_else(|| {
                Err(SessionError::Unavailable {
                    reason: UnavailableReason::NotFound,
                }
                .into())
            })?;

        let mut transition = command.transition(session_id.clone());
        transition.bindings.push(BindingUpdate {
            connection_id: command.context.connection_id.clone(),
            binding: ConnectionBinding::PendingJoin { session_id },
        });
        transition.deliveries = requested.deliveries;
        Ok(transition)
    }

    /// `session.reconnect`: binds the sender to the identity its
    /// server-issued credential proves in the addressed session.
    fn reconnect<S: SessionStore>(
        &self,
        store: &S,
        random: &mut dyn RandomSource,
        command: &Command<'_>,
        reconnect: &SessionReconnect,
    ) -> Result<Transition, DomainError> {
        self.ensure_realm(reconnect.realm)?;
        ensure_unbound(command.context)?;
        // The addressed session is untrusted; the credential must prove a
        // binding to it. An unknown session fails like an unknown credential.
        let session_id = command
            .addressed
            .clone()
            .ok_or(IdentityError::InvalidReconnectState)?;
        let reconnection = store
            .update(&session_id, |session| {
                self.ensure_open(session, command.now())?;
                session.reconnect(
                    reconnect,
                    command.context.connection_id.clone(),
                    &self.policies.reconnect,
                    random,
                    command.now(),
                )
            })
            .unwrap_or_else(|| Err(IdentityError::InvalidReconnectState.into()))?;

        let mut transition = command.transition(session_id.clone());
        transition.bindings.push(BindingUpdate {
            connection_id: command.context.connection_id.clone(),
            binding: ConnectionBinding::Participant {
                session_id,
                participant_id: reconnection.participant_id,
            },
        });
        transition.deliveries = vec![
            command.reply(reconnection.joined),
            command.reply(reconnection.history),
        ];
        transition.cleanup = reconnection.steps;
        Ok(transition)
    }

    /// `session.join_approve`: the host admits a pending requester.
    ///
    /// Admission and the new participant's credential form one transition:
    /// if issuing the credential fails, the admission is undone.
    fn approve_join<S: SessionStore>(
        &self,
        store: &S,
        random: &mut dyn RandomSource,
        command: &Command<'_>,
        decision: &JoinDecision,
    ) -> Result<Transition, DomainError> {
        let (session_id, (approved, joined)) =
            self.as_participant(store, command, |session, actor| {
                atomically(session, |session| {
                    let approved = session.approve_join(
                        actor,
                        &decision.join_request_id,
                        random,
                        command.now(),
                    )?;
                    let credential =
                        session.issue_reconnect_credential(&approved.participant_id, random)?;
                    let joined =
                        session.joined_event(&approved.participant_id, credential, false)?;
                    Ok((approved, joined))
                })
            })?;

        let mut transition = command.transition(session_id.clone());
        transition.bindings.push(BindingUpdate {
            connection_id: approved.connection_id.clone(),
            binding: ConnectionBinding::Participant {
                session_id,
                participant_id: approved.participant_id,
            },
        });
        let to_requester = |event| Delivery {
            recipient: Recipient::Connection(approved.connection_id.clone()),
            request_id: Some(approved.request_id.clone()),
            event,
        };
        transition.deliveries = vec![to_requester(joined), to_requester(approved.history)];
        transition.deliveries.extend(approved.deliveries);
        Ok(transition)
    }

    /// `session.join_reject`: the host turns a pending requester away. The
    /// requester's connection returns to unbound.
    fn reject_join<S: SessionStore>(
        &self,
        store: &S,
        command: &Command<'_>,
        decision: &JoinDecision,
    ) -> Result<Transition, DomainError> {
        let (session_id, (rejection, requester)) =
            self.as_participant(store, command, |session, actor| {
                let requester = session
                    .pending_join(&decision.join_request_id)
                    .map(|pending| pending.connection_id().clone());
                let rejection =
                    session.reject_join(actor, &decision.join_request_id, command.now())?;
                Ok((rejection, requester))
            })?;

        let mut transition = command.transition(session_id);
        transition.deliveries = rejection.deliveries;
        transition.cleanup = requester
            .map(|connection_id| CleanupAction::DetachConnection { connection_id })
            .into_iter()
            .collect();
        Ok(transition)
    }

    /// `session.leave`: the sender leaves; a host's departure ends the
    /// session.
    fn leave<S: SessionStore>(
        &self,
        store: &S,
        command: &Command<'_>,
    ) -> Result<Transition, DomainError> {
        let (session_id, departure) = self.as_participant(store, command, |session, actor| {
            session.leave(actor, command.now())
        })?;
        let mut transition = command.transition(session_id);
        transition.cleanup = match departure {
            Departure::Left(departure) => departure.steps,
            Departure::SessionClosed(plan) => plan.steps,
        };
        Ok(transition)
    }

    /// `session.close`: the host ends the session for everyone.
    fn close<S: SessionStore>(
        &self,
        store: &S,
        command: &Command<'_>,
    ) -> Result<Transition, DomainError> {
        let (session_id, plan) =
            self.as_participant(store, command, |session, actor| session.close(actor))?;
        let mut transition = command.transition(session_id);
        transition.cleanup = plan.steps;
        Ok(transition)
    }

    /// `chat.send`: accepts a message from the sender.
    fn send_chat<S: SessionStore>(
        &self,
        store: &S,
        limiters: &mut RateLimiters,
        random: &mut dyn RandomSource,
        command: &Command<'_>,
        send: &ChatSend,
    ) -> Result<Transition, DomainError> {
        let (session_id, accepted) = self.as_participant(store, command, |session, actor| {
            let sender = ChatSender {
                participant_id: actor.clone(),
                rate_scope: Command::participant_scope(actor),
                received_at: command.context.received_at,
            };
            // Limits are checked before fields, as for every command.
            limiters.check(
                LimitedOperation::Message,
                &sender.rate_scope,
                sender.received_at,
            )?;
            session.send_chat(
                &sender,
                send,
                &self.policies.chat,
                limiters,
                random,
                command.now(),
            )
        })?;
        let mut transition = command.transition(session_id);
        transition.deliveries = accepted.deliveries;
        Ok(transition)
    }

    /// `game.invite`: the sender invites another participant of its own
    /// session.
    fn invite_to_game<S: SessionStore>(
        &self,
        store: &S,
        random: &mut dyn RandomSource,
        command: &Command<'_>,
        invite: &GameInvite,
    ) -> Result<Transition, DomainError> {
        let (session_id, sent) = self.as_participant(store, command, |session, actor| {
            session.invite_to_game(actor, invite, &self.policies.games, random, command.now())
        })?;
        let mut transition = command.transition(session_id);
        transition.deliveries = sent.deliveries;
        Ok(transition)
    }

    /// `game.accept`: the invited sender accepts and the game starts.
    fn accept_game_invitation<S: SessionStore>(
        &self,
        store: &S,
        random: &mut dyn RandomSource,
        command: &Command<'_>,
        reference: &InvitationReference,
    ) -> Result<Transition, DomainError> {
        let (session_id, accepted) = self.as_participant(store, command, |session, actor| {
            session.accept_game_invitation(
                actor,
                &reference.invitation_id,
                &self.policies.games,
                random,
                command.now(),
            )
        })?;
        let mut transition = command.transition(session_id);
        transition.deliveries = accepted.deliveries;
        Ok(transition)
    }

    /// `game.decline`: the invited sender declines and the inviter is told.
    fn decline_game_invitation<S: SessionStore>(
        &self,
        store: &S,
        command: &Command<'_>,
        reference: &InvitationReference,
    ) -> Result<Transition, DomainError> {
        let (session_id, declined) = self.as_participant(store, command, |session, actor| {
            session.decline_game_invitation(actor, &reference.invitation_id, command.now())
        })?;
        let mut transition = command.transition(session_id);
        transition.deliveries = declined.deliveries;
        Ok(transition)
    }

    /// `game.move`: the sender moves in one of its games. The mover and its
    /// turn come from canonical state, never from the payload.
    fn play_game_move<S: SessionStore>(
        &self,
        store: &S,
        command: &Command<'_>,
        game_move: &GameMove,
    ) -> Result<Transition, DomainError> {
        let (session_id, accepted) = self.as_participant(store, command, |session, actor| {
            session.play_game_move(actor, game_move, &self.policies.games, command.now())
        })?;
        let mut transition = command.transition(session_id);
        transition.deliveries = accepted.deliveries;
        Ok(transition)
    }

    /// `game.leave`: the sender declines to continue and the game is
    /// abandoned.
    fn leave_game<S: SessionStore>(
        &self,
        store: &S,
        command: &Command<'_>,
        leave: &GameLeave,
    ) -> Result<Transition, DomainError> {
        let (session_id, left) = self.as_participant(store, command, |session, actor| {
            session.leave_game(actor, leave, command.now())
        })?;
        let mut transition = command.transition(session_id);
        transition.deliveries = left.deliveries;
        Ok(transition)
    }

    /// Runs `transition` for the admitted participant the sending
    /// connection carries.
    ///
    /// The connection must be bound to a participant, the envelope must
    /// address that participant's session, the session must belong to this
    /// realm and be open, and the participant must still be bound to this
    /// connection in canonical state. `transition` receives the verified
    /// participant identifier, never a client-supplied one.
    fn as_participant<S: SessionStore, R>(
        &self,
        store: &S,
        command: &Command<'_>,
        transition: impl FnOnce(&mut Session, &ParticipantId) -> Result<R, DomainError>,
    ) -> Result<(SessionId, R), DomainError> {
        let ConnectionBinding::Participant {
            session_id,
            participant_id,
        } = &command.context.binding
        else {
            return Err(IdentityError::InvalidReconnectState.into());
        };
        // The client may address only its own session. Another session is
        // never looked up, so the answer reveals nothing about it.
        if command.addressed.as_ref() != Some(session_id) {
            return Err(IdentityError::InvalidReconnectState.into());
        }
        let output = store
            .update(session_id, |session| {
                self.ensure_open(session, command.now())?;
                session.verify_identity(&command.context.connection_id, participant_id)?;
                transition(session, participant_id)
            })
            // The connection's own session is gone, so it has ended.
            .unwrap_or_else(|| Err(SessionError::Closed.into()))?;
        Ok((session_id.clone(), output))
    }

    /// Fails with `REALM_MISMATCH` unless `realm` is this authority's realm.
    fn ensure_realm(&self, realm: Realm) -> Result<(), DomainError> {
        if realm == self.realm {
            Ok(())
        } else {
            Err(IsolationError::RealmMismatch.into())
        }
    }

    /// Fails with `REALM_MISMATCH` for a session of another realm and with
    /// `SESSION_CLOSED` once the session is closing or past its expiration,
    /// even before the expiry sweep has run.
    fn ensure_open(&self, session: &Session, now: Timestamp) -> Result<(), DomainError> {
        self.ensure_realm(session.realm())?;
        if session.is_active() && now < session.expires_at() {
            Ok(())
        } else {
            Err(SessionError::Closed.into())
        }
    }
}

/// Fails with `INVALID_RECONNECT_STATE` unless the connection is unbound. A
/// connection belongs to at most one session at a time.
fn ensure_unbound(context: &CommandContext) -> Result<(), DomainError> {
    if context.binding == ConnectionBinding::Unbound {
        Ok(())
    } else {
        Err(IdentityError::InvalidReconnectState.into())
    }
}

/// Runs a compound transition and restores the session if any step fails.
fn atomically<R>(
    session: &mut Session,
    transition: impl FnOnce(&mut Session) -> Result<R, DomainError>,
) -> Result<R, DomainError> {
    let before = session.clone();
    let result = transition(session);
    if result.is_err() {
        *session = before;
    }
    result
}
