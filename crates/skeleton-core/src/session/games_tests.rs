//! Example tests for game invitations, game creation, moves, and
//! conclusions.

use super::{
    prepare_create, prepare_join, CleanupAction, Delivery, Departure, GameLeft, GameLimits,
    GamePolicy, InvitationAccepted, InvitationDeclined, InvitationSent, JoinRequester,
    MoveAccepted, Recipient, ReconnectLimits, ReconnectPolicy, Session, SessionDirectory,
    SessionLimits, SessionPolicy, SessionPolicyError,
};
use crate::identity::NamePolicy;
use crate::protocol::game::{
    GameEvent, GameInvitationSnapshot, GameInvite, GameKind, GameLeave, GameMove, GamePlayer,
    GameSnapshot, GameStatus, InvitationReference, Mark, TicTacToeMove, TicTacToeSnapshot,
    WinningLine,
};
use crate::protocol::identity::RequestedDisplayName;
use crate::protocol::session::{SessionCapabilities, SessionCreate, SessionJoin};
use crate::protocol::{ErrorCode, ServerEvent};
use crate::rate_limit::{RateLimiters, RatePolicies, RatePolicy, RateScope};
use crate::GameError;
use crate::{
    ConnectionId, DomainError, GameId, IdentifierError, InvitationId, ParticipantId, Pin,
    RandomError, RandomSource, Realm, RequestId, SessionId, Timestamp,
};
use std::collections::BTreeSet;
use std::error::Error;
use std::num::NonZeroUsize;
use std::time::{Duration, Instant};

type TestResult = Result<(), Box<dyn Error>>;

const SECOND: Duration = Duration::from_secs(1);
const MINUTE: Duration = Duration::from_secs(60);
const NOW: Timestamp = Timestamp::from_unix_millis(1_700_000_000_000);
const INVITATION_TIMEOUT: Duration = Duration::from_secs(120);
const GAME_TIMEOUT: Duration = Duration::from_secs(300);
const HOST_NAME: &str = "calm-otter-07";
const GUEST_NAME: &str = "brave-heron-11";
const HOST: u8 = 1;
const GUEST: u8 = 2;
const SPARE: u8 = 3;
const GENEROUS: u32 = 100;

/// An endless xorshift byte stream that counts the bytes it hands out.
struct TestRandom {
    state: u64,
    drawn: usize,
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

struct EmptyDirectory;

impl SessionDirectory for EmptyDirectory {
    fn is_session_id_in_use(&self, _session_id: &SessionId) -> bool {
        false
    }

    fn is_pin_in_use(&self, _pin: &Pin) -> bool {
        false
    }
}

fn at(offset: Duration) -> Timestamp {
    NOW.checked_add(offset).unwrap_or(NOW)
}

fn connection(n: u8) -> Result<ConnectionId, IdentifierError> {
    ConnectionId::parse(format!("con_{n:032x}"))
}

fn request(n: u8) -> Result<RequestId, IdentifierError> {
    RequestId::parse(format!("req_{n:032x}"))
}

fn stranger() -> Result<ParticipantId, IdentifierError> {
    ParticipantId::parse(format!("par_{:032x}", 0xdead_u32))
}

fn unknown_invitation() -> Result<InvitationId, IdentifierError> {
    InvitationId::parse(format!("inv_{:032x}", 0xbeef_u32))
}

fn game_policy() -> Result<GamePolicy, SessionPolicyError> {
    GamePolicy::new(GameLimits {
        invitation_timeout: INVITATION_TIMEOUT,
        game_timeout: GAME_TIMEOUT,
    })
}

fn reconnect_policy() -> Result<ReconnectPolicy, SessionPolicyError> {
    ReconnectPolicy::new(ReconnectLimits {
        grace_period: MINUTE,
        lapsed_identity_lifetime: MINUTE,
        restore_role_and_name: true,
    })
}

fn rate_limiters() -> Result<RateLimiters, Box<dyn Error>> {
    let generous = RatePolicy::new(GENEROUS, MINUTE)?;
    let policies = RatePolicies {
        pin_attempts: generous,
        joins: generous,
        messages: generous,
        websocket_connections: generous,
        uploads: generous,
        name_changes: generous,
        session_creates: generous,
    };
    let scopes = NonZeroUsize::new(64).ok_or("scope bound must be positive")?;
    Ok(RateLimiters::new(policies, scopes))
}

fn tic_tac_toe(invitee: &ParticipantId) -> GameInvite {
    GameInvite {
        game: GameKind::TicTacToe,
        invitee_id: invitee.clone(),
    }
}

fn code<T>(result: Result<T, DomainError>) -> Option<ErrorCode> {
    result.err().map(|error| error.code())
}

fn to(participant_id: &ParticipantId, event: GameEvent) -> Delivery {
    Delivery {
        recipient: Recipient::Participant(participant_id.clone()),
        request_id: None,
        event: ServerEvent::Game(event),
    }
}

fn reference(invitation_id: &InvitationId) -> InvitationReference {
    InvitationReference {
        invitation_id: invitation_id.clone(),
    }
}

/// Whether `error` is the typed non-player rejection.
fn is_not_a_player(error: &DomainError) -> bool {
    matches!(error, DomainError::Game(GameError::NotAPlayer))
}

fn unknown_game() -> Result<GameId, IdentifierError> {
    GameId::parse(format!("gam_{:032x}", 0xf00d_u32))
}

fn cell_move(game_id: &GameId, cell: i64) -> GameMove {
    GameMove::TicTacToe(TicTacToeMove {
        game_id: game_id.clone(),
        cell,
    })
}

/// `game.finished` with `state` to each player, in seat order.
fn finished_to_players(state: TicTacToeSnapshot) -> Vec<Delivery> {
    let players = state.players.clone();
    let snapshot = GameSnapshot::TicTacToe(state);
    players
        .iter()
        .map(|player| {
            to(
                &player.participant_id,
                GameEvent::Finished(snapshot.clone()),
            )
        })
        .collect()
}

/// The `game.finished` notices in a list of cleanup steps.
fn finished_notices(steps: &[CleanupAction]) -> Vec<Delivery> {
    steps
        .iter()
        .filter_map(|step| match step {
            CleanupAction::Notify(delivery)
                if matches!(delivery.event, ServerEvent::Game(GameEvent::Finished(_))) =>
            {
                Some(delivery.as_ref().clone())
            }
            _ => None,
        })
        .collect()
}

/// The `game.invite_expired` notices in a list of cleanup steps.
fn expiry_notices(steps: &[CleanupAction]) -> Vec<Delivery> {
    steps
        .iter()
        .filter_map(|step| match step {
            CleanupAction::Notify(delivery)
                if matches!(
                    delivery.event,
                    ServerEvent::Game(GameEvent::InviteExpired(_))
                ) =>
            {
                Some(delivery.as_ref().clone())
            }
            _ => None,
        })
        .collect()
}

struct Fixture {
    session: Session,
    pin: Pin,
    policy: GamePolicy,
    limiters: RateLimiters,
    random: TestRandom,
    origin: Instant,
}

impl Fixture {
    fn new() -> Result<Self, Box<dyn Error>> {
        let mut random = TestRandom {
            state: 0x9e37_79b9_7f4a_7c15,
            drawn: 0,
        };
        let request = prepare_create(
            Realm::LocalNetwork,
            SessionCapabilities::default(),
            &SessionCreate {
                realm: Realm::LocalNetwork,
                display_name: RequestedDisplayName::new(HOST_NAME),
            },
            connection(HOST)?,
            &NamePolicy::DEFAULT,
        )?;
        let created = Session::create(
            request,
            SessionPolicy::new(SessionLimits {
                participant_capacity: 4,
                pending_join_capacity: 2,
                session_lifetime: 60 * MINUTE,
                inactivity_timeout: 10 * MINUTE,
                join_request_timeout: 2 * MINUTE,
            })?,
            &EmptyDirectory,
            &mut random,
            NOW,
        )?;
        Ok(Self {
            pin: created.pin().clone(),
            session: created.into_session(),
            policy: game_policy()?,
            limiters: rate_limiters()?,
            random,
            origin: Instant::now(),
        })
    }

    fn host(&self) -> ParticipantId {
        self.session.host_id().clone()
    }

    /// Admits a member on connection `n` through host approval.
    fn admit(&mut self, n: u8) -> Result<ParticipantId, Box<dyn Error>> {
        let requester = JoinRequester {
            connection_id: connection(n)?,
            request_id: request(n)?,
            rate_scope: RateScope::Connection(connection(n)?),
        };
        let join = SessionJoin {
            realm: Realm::LocalNetwork,
            pin: self.pin.clone(),
            display_name: RequestedDisplayName::new(GUEST_NAME),
        };
        let attempt = prepare_join(
            Realm::LocalNetwork,
            requester,
            &join,
            &NamePolicy::DEFAULT,
            &mut self.limiters,
            self.origin,
        )?;
        let requested = self.session.request_join(attempt, &mut self.random, NOW)?;
        let host = self.host();
        Ok(self
            .session
            .approve_join(&host, &requested.join_request_id, &mut self.random, NOW)?
            .participant_id)
    }

    fn invite(
        &mut self,
        actor: &ParticipantId,
        invitee: &ParticipantId,
        now: Timestamp,
    ) -> Result<InvitationSent, DomainError> {
        self.session.invite_to_game(
            actor,
            &tic_tac_toe(invitee),
            &self.policy,
            &mut self.random,
            now,
        )
    }

    fn accept(
        &mut self,
        actor: &ParticipantId,
        invitation_id: &InvitationId,
        now: Timestamp,
    ) -> Result<InvitationAccepted, DomainError> {
        self.session.accept_game_invitation(
            actor,
            invitation_id,
            &self.policy,
            &mut self.random,
            now,
        )
    }

    fn decline(
        &mut self,
        actor: &ParticipantId,
        invitation_id: &InvitationId,
        now: Timestamp,
    ) -> Result<InvitationDeclined, DomainError> {
        self.session
            .decline_game_invitation(actor, invitation_id, now)
    }

    /// Starts a game at `now` with `inviter` playing X and `invitee` O.
    fn start_game(
        &mut self,
        inviter: &ParticipantId,
        invitee: &ParticipantId,
        now: Timestamp,
    ) -> Result<GameId, Box<dyn Error>> {
        let invitation = self.invite(inviter, invitee, now)?.invitation_id;
        Ok(self.accept(invitee, &invitation, now)?.game_id)
    }

    fn play(
        &mut self,
        actor: &ParticipantId,
        game_id: &GameId,
        cell: i64,
        now: Timestamp,
    ) -> Result<MoveAccepted, DomainError> {
        self.session
            .play_game_move(actor, &cell_move(game_id, cell), &self.policy, now)
    }

    fn leave_game(
        &mut self,
        actor: &ParticipantId,
        game_id: &GameId,
        now: Timestamp,
    ) -> Result<GameLeft, DomainError> {
        let command = GameLeave {
            game_id: game_id.clone(),
        };
        self.session.leave_game(actor, &command, now)
    }

    /// The canonical state of one tic-tac-toe game.
    fn state(&self, game_id: &GameId) -> Result<TicTacToeSnapshot, Box<dyn Error>> {
        let GameSnapshot::TicTacToe(state) =
            self.session.game(game_id).ok_or("missing game")?.snapshot();
        Ok(state)
    }

    /// Runs `command`, which must fail with `expected` without changing the
    /// session or drawing random bytes.
    fn assert_rejected<T>(
        &mut self,
        expected: ErrorCode,
        command: impl FnOnce(&mut Self) -> Result<T, DomainError>,
    ) {
        let before = self.session.clone();
        let drawn = self.random.drawn;
        assert_eq!(code(command(self)), Some(expected));
        assert_eq!(self.session, before);
        assert_eq!(self.random.drawn, drawn);
    }
}

#[test]
fn game_policy_requires_positive_deadlines() -> TestResult {
    let policy = game_policy()?;
    assert_eq!(policy.invitation_timeout(), INVITATION_TIMEOUT);
    assert_eq!(policy.game_timeout(), GAME_TIMEOUT);

    assert_eq!(
        GamePolicy::new(GameLimits {
            invitation_timeout: Duration::ZERO,
            game_timeout: GAME_TIMEOUT,
        }),
        Err(SessionPolicyError::NotPositive {
            field: "invitation_timeout",
        })
    );
    assert_eq!(
        GamePolicy::new(GameLimits {
            invitation_timeout: INVITATION_TIMEOUT,
            game_timeout: Duration::from_micros(999),
        }),
        Err(SessionPolicyError::NotPositive {
            field: "game_timeout",
        })
    );
    assert_eq!(
        GamePolicy::new(GameLimits {
            invitation_timeout: INVITATION_TIMEOUT,
            game_timeout: Duration::MAX,
        }),
        Err(SessionPolicyError::OutOfRange {
            field: "game_timeout",
        })
    );
    Ok(())
}

#[test]
fn an_invitation_reaches_only_the_invited_participant_and_the_inviter() -> TestResult {
    let mut fixture = Fixture::new()?;
    let host = fixture.host();
    let guest = fixture.admit(GUEST)?;
    fixture.admit(SPARE)?;

    let later = at(SECOND);
    let sent = fixture.invite(&host, &guest, later)?;
    assert!(sent.invitation_id.as_str().starts_with("inv_"));

    let snapshot = GameInvitationSnapshot {
        invitation_id: sent.invitation_id.clone(),
        game: GameKind::TicTacToe,
        inviter_id: host.clone(),
        invitee_id: guest.clone(),
        expires_at: at(SECOND + INVITATION_TIMEOUT),
    };
    // The invited participant receives the invitation; the inviter's copy
    // answers its own command. Nobody else is told.
    assert_eq!(
        sent.deliveries,
        vec![
            to(&guest, GameEvent::Invited(snapshot.clone())),
            to(&host, GameEvent::Invited(snapshot.clone())),
        ]
    );

    let stored = fixture
        .session
        .game_invitation(&sent.invitation_id)
        .ok_or("missing invitation")?;
    assert_eq!(stored.snapshot(), snapshot);
    assert_eq!(stored.invited_at(), later);
    assert!(stored.involves(&host) && stored.involves(&guest));
    assert_eq!(fixture.session.game_invitations(), vec![stored]);
    assert_eq!(fixture.session.games().count(), 0);
    // An invitation is participant activity.
    assert_eq!(fixture.session.last_activity_at(), later);
    Ok(())
}

#[test]
fn invitations_are_scoped_to_another_connected_participant_of_the_session() -> TestResult {
    let mut fixture = Fixture::new()?;
    let host = fixture.host();
    let guest = fixture.admit(GUEST)?;
    let spare = fixture.admit(SPARE)?;
    let outsider = stranger()?;

    // Not oneself, not someone outside the session.
    fixture.assert_rejected(ErrorCode::InviteeUnavailable, |fixture| {
        fixture.invite(&host, &host, NOW)
    });
    fixture.assert_rejected(ErrorCode::InviteeUnavailable, |fixture| {
        fixture.invite(&host, &outsider, NOW)
    });
    // An inviter outside the session has no identity here.
    fixture.assert_rejected(ErrorCode::InvalidReconnectState, |fixture| {
        fixture.invite(&outsider, &host, NOW)
    });

    // Not someone whose connection is in its grace period.
    fixture
        .session
        .disconnect(&connection(SPARE)?, &reconnect_policy()?, NOW)
        .ok_or("spare should enter its grace period")?;
    fixture.assert_rejected(ErrorCode::InviteeUnavailable, |fixture| {
        fixture.invite(&host, &spare, NOW)
    });

    // Two participants share at most one pending invitation, either way.
    fixture.invite(&host, &guest, NOW)?;
    fixture.assert_rejected(ErrorCode::InviteeUnavailable, |fixture| {
        fixture.invite(&host, &guest, NOW)
    });
    fixture.assert_rejected(ErrorCode::InviteeUnavailable, |fixture| {
        fixture.invite(&guest, &host, NOW)
    });

    // A closing or expired session accepts no invitations.
    let expired = fixture.session.expires_at();
    fixture.assert_rejected(ErrorCode::SessionClosed, |fixture| {
        fixture.invite(&guest, &host, expired)
    });
    fixture.session.close(&host)?;
    fixture.assert_rejected(ErrorCode::SessionClosed, |fixture| {
        fixture.invite(&host, &guest, NOW)
    });
    Ok(())
}

#[test]
fn accepting_starts_a_game_with_a_fresh_identifier_and_distinct_marks() -> TestResult {
    let mut fixture = Fixture::new()?;
    let host = fixture.host();
    let guest = fixture.admit(GUEST)?;
    let spare = fixture.admit(SPARE)?;
    let invitation = fixture.invite(&host, &guest, NOW)?.invitation_id;

    let later = at(SECOND);
    let accepted = fixture.accept(&guest, &invitation, later)?;
    assert_eq!(accepted.invitation_id, invitation);
    assert!(accepted.game_id.as_str().starts_with("gam_"));

    // The inviter plays X and moves first; the invitee plays O.
    let state = GameSnapshot::TicTacToe(TicTacToeSnapshot {
        game_id: accepted.game_id.clone(),
        players: [
            GamePlayer {
                participant_id: host.clone(),
                mark: Mark::X,
            },
            GamePlayer {
                participant_id: guest.clone(),
                mark: Mark::O,
            },
        ],
        board: [None; 9],
        turn: host.clone(),
        status: GameStatus::Active,
        updated_at: later,
        timeout_at: at(SECOND + GAME_TIMEOUT),
    });
    assert_eq!(
        accepted.deliveries,
        vec![
            to(&host, GameEvent::State(state.clone())),
            to(&guest, GameEvent::State(state.clone())),
        ]
    );

    let game = fixture
        .session
        .game(&accepted.game_id)
        .ok_or("missing game")?;
    assert_eq!(game.snapshot(), state);
    assert_eq!(game.kind(), GameKind::TicTacToe);
    assert!(fixture.session.game_invitation(&invitation).is_none());
    assert_eq!(fixture.session.last_activity_at(), later);

    // An active game keeps the pair from starting another one.
    fixture.assert_rejected(ErrorCode::InviteeUnavailable, |fixture| {
        fixture.invite(&guest, &host, later)
    });

    // Every game receives its own identifier.
    let second = fixture.invite(&spare, &host, later)?.invitation_id;
    let other_game = fixture.accept(&host, &second, later)?.game_id;
    let ids: BTreeSet<&GameId> = [&accepted.game_id, &other_game].into_iter().collect();
    assert_eq!(ids.len(), 2);
    assert_eq!(fixture.session.games().count(), 2);
    Ok(())
}

#[test]
fn only_the_invited_participant_can_answer_an_active_invitation() -> TestResult {
    let mut fixture = Fixture::new()?;
    let host = fixture.host();
    let guest = fixture.admit(GUEST)?;
    let spare = fixture.admit(SPARE)?;
    let invitation = fixture.invite(&host, &guest, NOW)?.invitation_id;
    let unknown = unknown_invitation()?;

    // The inviter, a bystander, and an unknown invitation are all refused
    // the same way, for accepting and declining alike.
    for actor in [&host, &spare] {
        fixture.assert_rejected(ErrorCode::InactiveGame, |fixture| {
            fixture.accept(actor, &invitation, NOW)
        });
        fixture.assert_rejected(ErrorCode::InactiveGame, |fixture| {
            fixture.decline(actor, &invitation, NOW)
        });
    }
    fixture.assert_rejected(ErrorCode::InactiveGame, |fixture| {
        fixture.accept(&guest, &unknown, NOW)
    });

    // An invitation stops accepting answers at its deadline, even before
    // the expiry sweep runs.
    let deadline = at(INVITATION_TIMEOUT);
    fixture.assert_rejected(ErrorCode::InactiveGame, |fixture| {
        fixture.accept(&guest, &invitation, deadline)
    });
    fixture.assert_rejected(ErrorCode::InactiveGame, |fixture| {
        fixture.decline(&guest, &invitation, deadline)
    });

    // An answered invitation cannot be answered again.
    let just_before = at(INVITATION_TIMEOUT - SECOND);
    fixture.decline(&guest, &invitation, just_before)?;
    fixture.assert_rejected(ErrorCode::InactiveGame, |fixture| {
        fixture.accept(&guest, &invitation, just_before)
    });
    Ok(())
}

#[test]
fn declining_tells_the_inviter_and_starts_no_game() -> TestResult {
    let mut fixture = Fixture::new()?;
    let host = fixture.host();
    let guest = fixture.admit(GUEST)?;
    let invitation = fixture.invite(&host, &guest, NOW)?.invitation_id;

    let later = at(SECOND);
    let drawn = fixture.random.drawn;
    let declined = fixture.decline(&guest, &invitation, later)?;
    assert_eq!(declined.invitation_id, invitation);
    assert_eq!(
        declined.deliveries,
        vec![
            to(&host, GameEvent::Declined(reference(&invitation))),
            to(&guest, GameEvent::Declined(reference(&invitation))),
        ]
    );
    assert_eq!(fixture.random.drawn, drawn);
    assert!(fixture.session.game_invitations().is_empty());
    assert_eq!(fixture.session.games().count(), 0);
    assert_eq!(fixture.session.last_activity_at(), later);

    // The pair may try again.
    fixture.invite(&guest, &host, later)?;
    Ok(())
}

#[test]
fn unanswered_invitations_expire_with_a_notice_to_both_parties() -> TestResult {
    let mut fixture = Fixture::new()?;
    let host = fixture.host();
    let guest = fixture.admit(GUEST)?;
    let spare = fixture.admit(SPARE)?;
    let first = fixture.invite(&host, &guest, NOW)?.invitation_id;
    let second = fixture.invite(&spare, &host, at(MINUTE))?.invitation_id;

    assert!(fixture
        .session
        .expire_game_invitations(at(INVITATION_TIMEOUT - SECOND))
        .is_empty());
    assert_eq!(fixture.session.game_invitations().len(), 2);

    let expired = fixture
        .session
        .expire_game_invitations(at(INVITATION_TIMEOUT));
    assert_eq!(
        expired,
        vec![
            to(&host, GameEvent::InviteExpired(reference(&first))),
            to(&guest, GameEvent::InviteExpired(reference(&first))),
        ]
    );
    let remaining: Vec<&InvitationId> = fixture
        .session
        .game_invitations()
        .into_iter()
        .map(|invitation| invitation.id())
        .collect();
    assert_eq!(remaining, vec![&second]);
    Ok(())
}

#[test]
fn departures_withdraw_invitations_and_ending_deletes_games() -> TestResult {
    let mut fixture = Fixture::new()?;
    let host = fixture.host();
    let guest = fixture.admit(GUEST)?;
    let spare = fixture.admit(SPARE)?;
    let from_guest = fixture.invite(&guest, &host, NOW)?.invitation_id;
    let to_spare = fixture.invite(&host, &spare, NOW)?.invitation_id;

    // A member who leaves takes its invitations along; the other party is
    // told the invitation can no longer be answered.
    let Departure::Left(departure) = fixture.session.leave(&guest, NOW)? else {
        return Err("a member's departure should not end the session".into());
    };
    assert_eq!(
        expiry_notices(&departure.steps),
        vec![to(&host, GameEvent::InviteExpired(reference(&from_guest)))]
    );
    assert!(fixture.session.game_invitation(&from_guest).is_none());

    // A member whose grace period ends is withdrawn the same way.
    let policy = reconnect_policy()?;
    fixture
        .session
        .disconnect(&connection(SPARE)?, &policy, NOW)
        .ok_or("spare should enter its grace period")?;
    let departures = fixture.session.expire_grace_periods(&policy, at(MINUTE));
    let [Departure::Left(lapsed)] = departures.as_slice() else {
        return Err("expected one lapsed member".into());
    };
    assert_eq!(
        expiry_notices(&lapsed.steps),
        vec![to(&host, GameEvent::InviteExpired(reference(&to_spare)))]
    );
    assert!(fixture.session.game_invitations().is_empty());

    // Ending the session deletes every remaining invitation and game.
    let later = at(MINUTE);
    let member = fixture.admit(GUEST)?;
    let invitation = fixture.invite(&host, &member, later)?.invitation_id;
    fixture.accept(&member, &invitation, later)?;
    let spare_again = fixture.admit(SPARE)?;
    fixture.invite(&spare_again, &host, later)?;
    assert_eq!(fixture.session.games().count(), 1);
    assert_eq!(fixture.session.game_invitations().len(), 1);

    fixture.session.close(&host)?;
    assert_eq!(fixture.session.games().count(), 0);
    assert!(fixture.session.game_invitations().is_empty());
    Ok(())
}

#[test]
fn accepted_moves_send_the_complete_state_to_both_players_and_pass_the_turn() -> TestResult {
    let mut fixture = Fixture::new()?;
    let host = fixture.host();
    let guest = fixture.admit(GUEST)?;
    let game_id = fixture.start_game(&host, &guest, NOW)?;
    let before = fixture.state(&game_id)?;

    let later = at(SECOND);
    let drawn = fixture.random.drawn;
    let accepted = fixture.play(&host, &game_id, 4, later)?;
    let mut expected = before;
    expected.board[4] = Some(Mark::X);
    expected.turn = guest.clone();
    expected.updated_at = later;
    expected.timeout_at = at(SECOND + GAME_TIMEOUT);
    let state = GameSnapshot::TicTacToe(expected.clone());
    assert_eq!(accepted.game_id, game_id);
    assert_eq!(
        accepted.deliveries,
        vec![
            to(&host, GameEvent::State(state.clone())),
            to(&guest, GameEvent::State(state)),
        ]
    );
    assert_eq!(fixture.state(&game_id)?, expected);
    // A move is participant activity and draws no random bytes.
    assert_eq!(fixture.session.last_activity_at(), later);
    assert_eq!(fixture.random.drawn, drawn);

    // The invitee answers and the turn returns to the inviter.
    fixture.play(&guest, &game_id, 0, at(2 * SECOND))?;
    let state = fixture.state(&game_id)?;
    assert_eq!(state.board[0], Some(Mark::O));
    assert_eq!(state.turn, host);
    Ok(())
}

#[test]
fn rejected_moves_follow_the_rule_precedence_and_change_nothing() -> TestResult {
    let mut fixture = Fixture::new()?;
    let host = fixture.host();
    let guest = fixture.admit(GUEST)?;
    let spare = fixture.admit(SPARE)?;
    let outsider = stranger()?;
    let unknown = unknown_game()?;
    let game_id = fixture.start_game(&host, &guest, NOW)?;
    // X on 4, with the invitee to move.
    fixture.play(&host, &game_id, 4, NOW)?;

    let cases = [
        // A participant outside the session has no identity here.
        (&outsider, &game_id, 0, ErrorCode::InvalidReconnectState),
        // A non-player gets the same error for an unknown game, an
        // occupied cell, an out-of-range cell, and an empty cell.
        (&guest, &unknown, 0, ErrorCode::NotAPlayer),
        (&spare, &unknown, 0, ErrorCode::NotAPlayer),
        (&spare, &game_id, 4, ErrorCode::NotAPlayer),
        (&spare, &game_id, 9, ErrorCode::NotAPlayer),
        (&spare, &game_id, i64::MIN, ErrorCode::NotAPlayer),
        (&spare, &game_id, 0, ErrorCode::NotAPlayer),
        // Players: range, then occupancy, then turn.
        (&guest, &game_id, -1, ErrorCode::CellOutOfRange),
        (&guest, &game_id, 9, ErrorCode::CellOutOfRange),
        (&host, &game_id, i64::MAX, ErrorCode::CellOutOfRange),
        (&host, &game_id, i64::MIN, ErrorCode::CellOutOfRange),
        (&guest, &game_id, 4, ErrorCode::CellOccupied),
        (&host, &game_id, 4, ErrorCode::CellOccupied),
        (&host, &game_id, 0, ErrorCode::NotYourTurn),
    ];
    for (actor, game, cell, expected) in cases {
        fixture.assert_rejected(expected, |fixture| fixture.play(actor, game, cell, NOW));
    }

    // The game stops accepting moves at its deadline, even before the
    // timeout sweep runs.
    let deadline = at(GAME_TIMEOUT);
    fixture.assert_rejected(ErrorCode::InactiveGame, |fixture| {
        fixture.play(&guest, &game_id, 0, deadline)
    });
    fixture.assert_rejected(ErrorCode::InactiveGame, |fixture| {
        fixture.leave_game(&guest, &game_id, deadline)
    });

    // A closing or expired session accepts no moves.
    let expired = fixture.session.expires_at();
    fixture.assert_rejected(ErrorCode::SessionClosed, |fixture| {
        fixture.play(&guest, &game_id, 0, expired)
    });
    fixture.session.close(&host)?;
    fixture.assert_rejected(ErrorCode::SessionClosed, |fixture| {
        fixture.play(&guest, &game_id, 0, NOW)
    });
    Ok(())
}

#[test]
fn a_non_player_gets_one_identical_error_whatever_the_game_state() -> TestResult {
    let mut fixture = Fixture::new()?;
    let host = fixture.host();
    let guest = fixture.admit(GUEST)?;
    let spare = fixture.admit(SPARE)?;
    let unknown = unknown_game()?;
    let game_id = fixture.start_game(&host, &guest, NOW)?;
    // X on 4, with the invitee to move.
    fixture.play(&host, &game_id, 4, NOW)?;
    let deadline = at(GAME_TIMEOUT);

    let expected_payload = DomainError::from(GameError::NotAPlayer).to_payload(None);

    // Every move rejection for the non-player, and the session never
    // changes: an empty cell, an occupied cell, an out-of-range cell, an
    // unknown game, and a game past its deadline before the sweep.
    let moves = [
        (&game_id, 0, NOW),
        (&game_id, 4, NOW),
        (&game_id, 9, NOW),
        (&game_id, i64::MIN, NOW),
        (&unknown, 0, NOW),
        (&game_id, 0, deadline),
    ];
    for (game, cell, now) in moves {
        let before = fixture.session.clone();
        let error = fixture
            .play(&spare, game, cell, now)
            .err()
            .ok_or("a non-player move must be rejected")?;
        assert!(is_not_a_player(&error), "cell {cell}");
        assert_eq!(error.to_payload(None), expected_payload, "cell {cell}");
        assert_eq!(fixture.session, before);
    }

    // Leaving: an active game, an unknown game, and a game past its deadline.
    for (game, now) in [(&game_id, NOW), (&unknown, NOW), (&game_id, deadline)] {
        let before = fixture.session.clone();
        let error = fixture
            .leave_game(&spare, game, now)
            .err()
            .ok_or("a non-player leave must be rejected")?;
        assert!(is_not_a_player(&error));
        assert_eq!(error.to_payload(None), expected_payload);
        assert_eq!(fixture.session, before);
    }

    // A concluded game answers a non-player the same way.
    fixture.leave_game(&guest, &game_id, NOW)?;
    for cell in [0, 4, 9] {
        let before = fixture.session.clone();
        let error = fixture
            .play(&spare, &game_id, cell, NOW)
            .err()
            .ok_or("a non-player move must be rejected")?;
        assert!(is_not_a_player(&error), "cell {cell}");
        assert_eq!(error.to_payload(None), expected_payload, "cell {cell}");
        assert_eq!(fixture.session, before);
    }
    let before = fixture.session.clone();
    let error = fixture
        .leave_game(&spare, &game_id, NOW)
        .err()
        .ok_or("a non-player leave must be rejected")?;
    assert!(is_not_a_player(&error));
    assert_eq!(error.to_payload(None), expected_payload);
    assert_eq!(fixture.session, before);

    // A player is still told that the concluded game is over.
    fixture.assert_rejected(ErrorCode::InactiveGame, |fixture| {
        fixture.play(&host, &game_id, 0, NOW)
    });
    Ok(())
}

#[test]
fn a_winning_move_finishes_the_game_and_freezes_it() -> TestResult {
    let mut fixture = Fixture::new()?;
    let host = fixture.host();
    let guest = fixture.admit(GUEST)?;
    let game_id = fixture.start_game(&host, &guest, NOW)?;
    for (actor, cell) in [(&host, 0), (&guest, 3), (&host, 1), (&guest, 4)] {
        fixture.play(actor, &game_id, cell, NOW)?;
    }

    let later = at(SECOND);
    let won = fixture.play(&host, &game_id, 2, later)?;
    let state = fixture.state(&game_id)?;
    assert_eq!(
        state.status,
        GameStatus::Won {
            winner_id: host.clone(),
            line: WinningLine::new([0, 1, 2]).ok_or("not a winning line")?,
        }
    );
    assert_eq!(won.deliveries, finished_to_players(state));

    // Nothing changes a concluded game.
    for (actor, cell) in [(&guest, 5), (&host, 8), (&guest, 0), (&host, 9)] {
        fixture.assert_rejected(ErrorCode::InactiveGame, |fixture| {
            fixture.play(actor, &game_id, cell, later)
        });
    }
    for actor in [&host, &guest] {
        fixture.assert_rejected(ErrorCode::InactiveGame, |fixture| {
            fixture.leave_game(actor, &game_id, later)
        });
    }
    let before = fixture.session.clone();
    assert!(fixture
        .session
        .expire_games(at(GAME_TIMEOUT + MINUTE))
        .is_empty());
    assert_eq!(fixture.session, before);

    // The pair may play again, and the new game replaces the concluded one.
    let rematch = fixture.start_game(&guest, &host, later)?;
    assert!(fixture.session.game(&game_id).is_none());
    assert!(fixture.session.game(&rematch).is_some());
    assert_eq!(fixture.session.games().count(), 1);
    Ok(())
}

#[test]
fn declining_to_continue_abandons_the_game_for_both_players() -> TestResult {
    let mut fixture = Fixture::new()?;
    let host = fixture.host();
    let guest = fixture.admit(GUEST)?;
    let spare = fixture.admit(SPARE)?;
    let unknown = unknown_game()?;
    let game_id = fixture.start_game(&host, &guest, NOW)?;

    fixture.assert_rejected(ErrorCode::NotAPlayer, |fixture| {
        fixture.leave_game(&guest, &unknown, NOW)
    });
    fixture.assert_rejected(ErrorCode::NotAPlayer, |fixture| {
        fixture.leave_game(&spare, &game_id, NOW)
    });

    // A player may leave even when it does not own the turn.
    let later = at(SECOND);
    let left = fixture.leave_game(&guest, &game_id, later)?;
    let state = fixture.state(&game_id)?;
    assert_eq!(
        state.status,
        GameStatus::Abandoned {
            participant_id: guest.clone(),
        }
    );
    assert_eq!(state.updated_at, later);
    assert_eq!(left.game_id, game_id);
    assert_eq!(left.deliveries, finished_to_players(state));
    assert_eq!(fixture.session.last_activity_at(), later);

    // Both players stay in the session, and the game is over.
    assert_eq!(fixture.session.participants().len(), 3);
    fixture.assert_rejected(ErrorCode::InactiveGame, |fixture| {
        fixture.leave_game(&host, &game_id, later)
    });
    fixture.assert_rejected(ErrorCode::InactiveGame, |fixture| {
        fixture.play(&host, &game_id, 0, later)
    });
    Ok(())
}

#[test]
fn departing_players_abandon_their_active_games() -> TestResult {
    let mut fixture = Fixture::new()?;
    let host = fixture.host();
    let guest = fixture.admit(GUEST)?;
    let spare = fixture.admit(SPARE)?;
    let with_guest = fixture.start_game(&host, &guest, NOW)?;
    let with_spare = fixture.start_game(&spare, &host, NOW)?;

    // A member who leaves the session abandons its game, the remaining
    // player is told, and the game is deleted with the member.
    let later = at(SECOND);
    let mut abandoned = fixture.state(&with_guest)?;
    abandoned.status = GameStatus::Abandoned {
        participant_id: guest.clone(),
    };
    abandoned.updated_at = later;
    let Departure::Left(departure) = fixture.session.leave(&guest, later)? else {
        return Err("a member's departure should not end the session".into());
    };
    assert_eq!(
        finished_notices(&departure.steps),
        vec![to(
            &host,
            GameEvent::Finished(GameSnapshot::TicTacToe(abandoned))
        )]
    );
    assert!(fixture.session.game(&with_guest).is_none());
    assert!(fixture.session.game(&with_spare).is_some());

    // A member whose grace period ends abandons its game the same way.
    let policy = reconnect_policy()?;
    fixture
        .session
        .disconnect(&connection(SPARE)?, &policy, later)
        .ok_or("spare should enter its grace period")?;
    // A disconnected player's game stays active during the grace period.
    assert!(fixture
        .session
        .game(&with_spare)
        .is_some_and(|game| game.is_active()));
    let sweep = at(SECOND + MINUTE);
    let mut abandoned = fixture.state(&with_spare)?;
    abandoned.status = GameStatus::Abandoned {
        participant_id: spare.clone(),
    };
    abandoned.updated_at = sweep;
    let departures = fixture.session.expire_grace_periods(&policy, sweep);
    let [Departure::Left(lapsed)] = departures.as_slice() else {
        return Err("expected one lapsed member".into());
    };
    assert_eq!(
        finished_notices(&lapsed.steps),
        vec![to(
            &host,
            GameEvent::Finished(GameSnapshot::TicTacToe(abandoned))
        )]
    );
    assert_eq!(fixture.session.games().count(), 0);
    Ok(())
}

#[test]
fn active_games_time_out_on_the_injected_clock() -> TestResult {
    let mut fixture = Fixture::new()?;
    let host = fixture.host();
    let guest = fixture.admit(GUEST)?;
    let game_id = fixture.start_game(&host, &guest, NOW)?;

    // Each accepted move restarts the deadline.
    assert!(fixture
        .session
        .expire_games(at(GAME_TIMEOUT - SECOND))
        .is_empty());
    fixture.play(&host, &game_id, 4, at(MINUTE))?;
    let before = fixture.session.clone();
    assert!(fixture.session.expire_games(at(GAME_TIMEOUT)).is_empty());
    assert_eq!(fixture.session, before);

    let deadline = at(MINUTE + GAME_TIMEOUT);
    let timed_out = fixture.session.expire_games(deadline);
    let state = fixture.state(&game_id)?;
    assert_eq!(state.status, GameStatus::TimedOut);
    assert_eq!(state.updated_at, deadline);
    assert_eq!(timed_out, finished_to_players(state));
    // The sweep is idempotent, and a timeout is not participant activity.
    assert!(fixture.session.expire_games(deadline).is_empty());
    assert_eq!(fixture.session.last_activity_at(), at(MINUTE));

    // A player who departs after the deadline but before the sweep times
    // the game out rather than abandoning it.
    let spare = fixture.admit(SPARE)?;
    let late_game = fixture.start_game(&spare, &host, deadline)?;
    let mut expected = fixture.state(&late_game)?;
    let past = at(MINUTE + 2 * GAME_TIMEOUT);
    expected.status = GameStatus::TimedOut;
    expected.updated_at = past;
    let Departure::Left(departure) = fixture.session.leave(&spare, past)? else {
        return Err("a member's departure should not end the session".into());
    };
    assert_eq!(
        finished_notices(&departure.steps),
        vec![to(
            &host,
            GameEvent::Finished(GameSnapshot::TicTacToe(expected))
        )]
    );
    Ok(())
}
