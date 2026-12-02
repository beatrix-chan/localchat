//! Game invitations, game creation, moves, and conclusions.
//!
//! A participant invites one other participant of the same session with
//! `game.invite`. The invitation is scoped to those two participant
//! identifiers, expires after [`GamePolicy::invitation_timeout`], and only
//! the invited participant can answer it. Accepting creates a game with a
//! fresh server-generated [`GameId`] and the two players in seat order: the
//! inviter first, the invitee second. Each [`GameKind`] assigns its own
//! per-player attributes; tic-tac-toe gives the inviter `X` and the first
//! turn, and the invitee `O`. Declining tells the inviter.
//!
//! # Play
//!
//! The acting player of `game.move` and `game.leave` is always the
//! server-verified sender. Each accepted move sends the complete resulting
//! state to both players: `game.state` while the game stays active and
//! `game.finished` once the move won or drew it. Every active game must see
//! its next move within [`GamePolicy::game_timeout`]; the deadline restarts
//! with each accepted move. A game concludes as:
//!
//! - won or drawn by a move ([`Session::play_game_move`]);
//! - abandoned when a player sends `game.leave` ([`Session::leave_game`]),
//!   leaves the session, or its grace period ends;
//! - timed out when its deadline passes ([`Session::expire_games`]). A game
//!   past its deadline rejects moves even before the sweep runs, and a
//!   departure after the deadline times the game out instead of abandoning
//!   it.
//!
//! Every conclusion other than a departure sends `game.finished` to both
//! players. A departure sends it to the remaining player. A concluded game
//! never changes again.
//!
//! # Bounds
//!
//! Two participants share at most one pending invitation, in either
//! direction, and at most one game, active or concluded: a new game replaces
//! the pair's concluded one, and a departing participant's games are
//! deleted with its invitations. The number of invitations and games a
//! session holds is therefore bounded by the number of pairs its participant
//! capacity allows.
//!
//! # Scope
//!
//! Invitations and games name participants by [`ParticipantId`], never by
//! display name. When either party leaves the session or its grace period
//! ends, the invitation is withdrawn and the remaining party receives
//! `game.invite_expired`. Ending a session deletes every invitation and game.
//!
//! # Rejections
//!
//! A rejected command draws no random bytes, allocates no identifier, and
//! leaves the session unchanged.

use super::admission::fresh_identifier;
use super::plan::{Delivery, Recipient};
use super::policy::{checked_duration, SessionPolicyError};
use super::state::{deadline, Session};
use crate::game::{GameInstance, GameStart, MoveTiming};
use crate::protocol::game::{
    GameEvent, GameInvitationSnapshot, GameInvite, GameKind, GameLeave, GameMove,
    InvitationReference,
};
use crate::protocol::ServerEvent;
use crate::{
    DomainError, GameError, GameId, InvitationId, ParticipantId, RandomSource, SessionError,
    Timestamp,
};
use std::collections::{btree_map, BTreeMap};
use std::time::Duration;

/// Raw deadlines for a [`GamePolicy`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GameLimits {
    /// The longest an invitation waits for the invitee's answer.
    pub invitation_timeout: Duration,
    /// The longest an active game waits for the next move.
    pub game_timeout: Duration,
}

/// Validated game deadlines.
///
/// Every duration is at least one millisecond and fits in a `u64` count of
/// milliseconds.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct GamePolicy {
    invitation_timeout: Duration,
    game_timeout: Duration,
}

impl GamePolicy {
    /// Validates `limits`, naming the first field that is out of range.
    pub fn new(limits: GameLimits) -> Result<Self, SessionPolicyError> {
        Ok(Self {
            invitation_timeout: checked_duration(limits.invitation_timeout, "invitation_timeout")?,
            game_timeout: checked_duration(limits.game_timeout, "game_timeout")?,
        })
    }

    /// Returns the longest an invitation waits for the invitee's answer.
    #[must_use]
    pub const fn invitation_timeout(&self) -> Duration {
        self.invitation_timeout
    }

    /// Returns the longest an active game waits for the next move.
    #[must_use]
    pub const fn game_timeout(&self) -> Duration {
        self.game_timeout
    }
}

/// One game invitation awaiting the invited participant's answer.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GameInvitation {
    pub(crate) id: InvitationId,
    pub(crate) game: GameKind,
    pub(crate) inviter_id: ParticipantId,
    pub(crate) invitee_id: ParticipantId,
    pub(crate) invited_at: Timestamp,
    pub(crate) expires_at: Timestamp,
}

impl GameInvitation {
    /// Returns the server-generated invitation identifier.
    #[must_use]
    pub const fn id(&self) -> &InvitationId {
        &self.id
    }

    /// Returns the game being offered.
    #[must_use]
    pub const fn game(&self) -> GameKind {
        self.game
    }

    /// Returns the inviting participant.
    #[must_use]
    pub const fn inviter_id(&self) -> &ParticipantId {
        &self.inviter_id
    }

    /// Returns the invited participant, the only one who can answer.
    #[must_use]
    pub const fn invitee_id(&self) -> &ParticipantId {
        &self.invitee_id
    }

    /// Returns when the invitation was made.
    #[must_use]
    pub const fn invited_at(&self) -> Timestamp {
        self.invited_at
    }

    /// Returns when the invitation stops accepting answers.
    #[must_use]
    pub const fn expires_at(&self) -> Timestamp {
        self.expires_at
    }

    /// Returns whether `participant_id` is the inviter or the invitee.
    #[must_use]
    pub fn involves(&self, participant_id: &ParticipantId) -> bool {
        self.inviter_id == *participant_id || self.invitee_id == *participant_id
    }

    /// Returns the `game.invited` projection of this invitation.
    #[must_use]
    pub fn snapshot(&self) -> GameInvitationSnapshot {
        GameInvitationSnapshot {
            invitation_id: self.id.clone(),
            game: self.game,
            inviter_id: self.inviter_id.clone(),
            invitee_id: self.invitee_id.clone(),
            expires_at: self.expires_at,
        }
    }

    fn is_between(&self, first: &ParticipantId, second: &ParticipantId) -> bool {
        (self.inviter_id == *first && self.invitee_id == *second)
            || (self.inviter_id == *second && self.invitee_id == *first)
    }

    /// Returns the party other than `participant_id`.
    fn other_party(&self, participant_id: &ParticipantId) -> &ParticipantId {
        if self.inviter_id == *participant_id {
            &self.invitee_id
        } else {
            &self.inviter_id
        }
    }
}

/// An accepted `game.invite`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InvitationSent {
    /// The new invitation.
    pub invitation_id: InvitationId,
    /// `game.invited` to the invited participant, then to the inviter.
    pub deliveries: Vec<Delivery>,
}

/// An invitation the invited participant accepted.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InvitationAccepted {
    /// The answered invitation, which no longer exists.
    pub invitation_id: InvitationId,
    /// The new game.
    pub game_id: GameId,
    /// `game.state` with the complete initial state to each player, in seat
    /// order.
    pub deliveries: Vec<Delivery>,
}

/// An invitation the invited participant declined.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InvitationDeclined {
    /// The answered invitation, which no longer exists.
    pub invitation_id: InvitationId,
    /// `game.declined` to the inviter, then to the invited participant.
    pub deliveries: Vec<Delivery>,
}

/// An accepted `game.move`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MoveAccepted {
    /// The game the move changed.
    pub game_id: GameId,
    /// The complete resulting state to each player, in seat order:
    /// `game.state` while the game stays active, `game.finished` once the
    /// move won or drew it.
    pub deliveries: Vec<Delivery>,
}

/// A game the sender abandoned with `game.leave`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GameLeft {
    /// The abandoned game.
    pub game_id: GameId,
    /// `game.finished` with the complete concluded state to each player, in
    /// seat order.
    pub deliveries: Vec<Delivery>,
}

impl Session {
    /// Accepts a `game.invite` from `actor`.
    ///
    /// Checks run in this order, and the first failure is returned:
    ///
    /// 1. The session must be active and unexpired at `now`
    ///    (`SESSION_CLOSED`).
    /// 2. The inviter must be admitted (`INVALID_RECONNECT_STATE`).
    /// 3. The invitee must be another admitted participant with a live
    ///    connection, and the two must share no pending invitation and no
    ///    active game (`INVITEE_UNAVAILABLE`).
    ///
    /// On acceptance the invitation receives a fresh identifier from
    /// `random`, which must be cryptographically secure in production, and
    /// expires [`GamePolicy::invitation_timeout`] after `now`. The invitation
    /// counts as participant activity. Every failure leaves the session
    /// unchanged.
    pub fn invite_to_game(
        &mut self,
        actor: &ParticipantId,
        command: &GameInvite,
        policy: &GamePolicy,
        random: &mut dyn RandomSource,
        now: Timestamp,
    ) -> Result<InvitationSent, DomainError> {
        self.ensure_open_for_games(now)?;
        self.ensure_participant(actor)?;
        let invitee = &command.invitee_id;
        let reachable = invitee != actor
            && self
                .participants
                .get(invitee)
                .is_some_and(|participant| participant.connection.connection_id().is_some());
        if !reachable || self.is_pair_busy(actor, invitee) {
            return Err(GameError::InviteeUnavailable.into());
        }
        let invitation_id = fresh_identifier(random, InvitationId::generate, |id| {
            self.invitations.contains_key(id)
        })?;

        let invitation = GameInvitation {
            id: invitation_id.clone(),
            game: command.game,
            inviter_id: actor.clone(),
            invitee_id: invitee.clone(),
            invited_at: now,
            expires_at: deadline(now, policy.invitation_timeout()),
        };
        let invited = ServerEvent::Game(GameEvent::Invited(invitation.snapshot()));
        let deliveries = vec![
            Delivery::broadcast(Recipient::Participant(invitee.clone()), invited.clone()),
            Delivery::broadcast(Recipient::Participant(actor.clone()), invited),
        ];
        self.invitations.insert(invitation_id.clone(), invitation);
        self.record_activity(now);
        Ok(InvitationSent {
            invitation_id,
            deliveries,
        })
    }

    /// Accepts the invitation `invitation_id` on behalf of `actor` and starts
    /// the offered game.
    ///
    /// Fails with `SESSION_CLOSED` once the session is closing or expired,
    /// with `INVALID_RECONNECT_STATE` unless `actor` is admitted, and with
    /// `INACTIVE_GAME` unless the invitation exists, is addressed to `actor`,
    /// and is unexpired at `now`.
    ///
    /// The game receives a fresh identifier from `random`, the inviter in the
    /// first seat and `actor` in the second, and a first-move deadline
    /// [`GamePolicy::game_timeout`] after `now`. It replaces any concluded
    /// game between the same two participants. The invitation is removed and
    /// the acceptance counts as participant activity. Every failure leaves
    /// the session unchanged.
    pub fn accept_game_invitation(
        &mut self,
        actor: &ParticipantId,
        invitation_id: &InvitationId,
        policy: &GamePolicy,
        random: &mut dyn RandomSource,
        now: Timestamp,
    ) -> Result<InvitationAccepted, DomainError> {
        self.ensure_open_for_games(now)?;
        self.ensure_participant(actor)?;
        let invitation = self.answerable_invitation(actor, invitation_id, now)?;
        let kind = invitation.game;
        let players = [invitation.inviter_id.clone(), invitation.invitee_id.clone()];
        let game_id = fresh_identifier(random, GameId::generate, |id| self.games.contains_key(id))?;
        let start = GameStart::new(
            game_id.clone(),
            players,
            now,
            deadline(now, policy.game_timeout()),
        )
        // Unreachable: an invitation never names the same participant twice.
        .ok_or(GameError::InviteeUnavailable)?;

        let game = GameInstance::start(kind, start);
        let deliveries = state_to_players(&game);
        let [first, second] = game.players();
        // No active game can exist for the pair: it would have blocked the
        // invitation.
        self.games
            .retain(|_, existing| existing.is_active() || !existing.is_between(first, second));
        self.invitations.remove(invitation_id);
        self.games.insert(game_id.clone(), game);
        self.record_activity(now);
        Ok(InvitationAccepted {
            invitation_id: invitation_id.clone(),
            game_id,
            deliveries,
        })
    }

    /// Declines the invitation `invitation_id` on behalf of `actor` and tells
    /// the inviter.
    ///
    /// Fails like [`Session::accept_game_invitation`]. On success the
    /// invitation is removed, no game is created, and the answer counts as
    /// participant activity.
    pub fn decline_game_invitation(
        &mut self,
        actor: &ParticipantId,
        invitation_id: &InvitationId,
        now: Timestamp,
    ) -> Result<InvitationDeclined, DomainError> {
        self.ensure_open_for_games(now)?;
        self.ensure_participant(actor)?;
        let invitation = self.answerable_invitation(actor, invitation_id, now)?;
        let declined = ServerEvent::Game(GameEvent::Declined(InvitationReference {
            invitation_id: invitation_id.clone(),
        }));
        let deliveries = vec![
            Delivery::broadcast(
                Recipient::Participant(invitation.inviter_id.clone()),
                declined.clone(),
            ),
            Delivery::broadcast(Recipient::Participant(actor.clone()), declined),
        ];
        self.invitations.remove(invitation_id);
        self.record_activity(now);
        Ok(InvitationDeclined {
            invitation_id: invitation_id.clone(),
            deliveries,
        })
    }

    /// Applies a `game.move` from `actor`.
    ///
    /// Checks run in this order, and the first failure is returned:
    ///
    /// 1. The session must be active and unexpired at `now`
    ///    (`SESSION_CLOSED`).
    /// 2. The mover must be admitted (`INVALID_RECONNECT_STATE`).
    /// 3. The mover must be one of the game's players (`NOT_A_PLAYER`). An
    ///    unknown game fails the same way, so a non-player learns neither
    ///    whether a game exists nor anything about its state.
    /// 4. The game must not have concluded and must not be past its
    ///    deadline at `now` (`INACTIVE_GAME`).
    /// 5. The game's own rules. For tic-tac-toe: `CELL_OUT_OF_RANGE`,
    ///    `CELL_OCCUPIED`, then `NOT_YOUR_TURN`.
    ///
    /// An accepted move that leaves the game active sets the next deadline
    /// [`GamePolicy::game_timeout`] after `now`. The move counts as
    /// participant activity. Every failure leaves the session unchanged.
    pub fn play_game_move(
        &mut self,
        actor: &ParticipantId,
        game_move: &GameMove,
        policy: &GamePolicy,
        now: Timestamp,
    ) -> Result<MoveAccepted, DomainError> {
        self.ensure_open_for_games(now)?;
        self.ensure_participant(actor)?;
        let game_id = game_move.game_id();
        let game = self.games.get(game_id).ok_or(GameError::NotAPlayer)?;
        let timing = MoveTiming {
            moved_at: now,
            timeout_at: deadline(now, policy.game_timeout()),
        };
        let next = game.apply_move(actor, game_move, timing)?;

        let deliveries = state_to_players(&next);
        self.games.insert(game_id.clone(), next);
        self.record_activity(now);
        Ok(MoveAccepted {
            game_id: game_id.clone(),
            deliveries,
        })
    }

    /// Abandons the game named by `command` because `actor` declines to
    /// continue.
    ///
    /// Fails with `SESSION_CLOSED` once the session is closing or expired,
    /// with `INVALID_RECONNECT_STATE` unless `actor` is admitted, with
    /// `NOT_A_PLAYER` unless the game exists and `actor` plays it, and with
    /// `INACTIVE_GAME` once the game has concluded or is past its deadline
    /// at `now`. Membership is checked first and an unknown game fails like
    /// a foreign one, so a non-player learns nothing about the game. On
    /// success the game is abandoned by `actor` and the answer counts as
    /// participant activity. Every failure leaves the session unchanged.
    pub fn leave_game(
        &mut self,
        actor: &ParticipantId,
        command: &GameLeave,
        now: Timestamp,
    ) -> Result<GameLeft, DomainError> {
        self.ensure_open_for_games(now)?;
        self.ensure_participant(actor)?;
        let game = self
            .games
            .get(&command.game_id)
            .filter(|game| game.is_player(actor))
            .ok_or(GameError::NotAPlayer)?;
        if !game.is_active_at(now) {
            return Err(GameError::InactiveGame.into());
        }
        let abandoned = game.conclude_for_departure(actor, now);

        let deliveries = state_to_players(&abandoned);
        self.games.insert(command.game_id.clone(), abandoned);
        self.record_activity(now);
        Ok(GameLeft {
            game_id: command.game_id.clone(),
            deliveries,
        })
    }

    /// Times out every active game whose deadline has passed at `now`.
    ///
    /// Each timed-out game sends `game.finished` to its players in seat
    /// order, and games are visited in identifier order. A timeout is not
    /// participant activity. A closing session holds no games and returns
    /// nothing.
    pub fn expire_games(&mut self, now: Timestamp) -> Vec<Delivery> {
        let mut deliveries = Vec::new();
        for game in self.games.values_mut() {
            if game.is_active() && !game.is_active_at(now) {
                *game = game.conclude_for_timeout(now);
                deliveries.extend(state_to_players(game));
            }
        }
        deliveries
    }

    /// Removes every invitation whose deadline has passed at `now`.
    ///
    /// Each removed invitation sends `game.invite_expired` to the inviter and
    /// then to the invitee. A closing session holds no invitations and
    /// returns nothing.
    pub fn expire_game_invitations(&mut self, now: Timestamp) -> Vec<Delivery> {
        let (expired, kept): (BTreeMap<_, _>, BTreeMap<_, _>) =
            std::mem::take(&mut self.invitations)
                .into_iter()
                .partition(|(_, invitation)| invitation.expires_at <= now);
        self.invitations = kept;
        expired
            .values()
            .flat_map(|invitation| {
                [&invitation.inviter_id, &invitation.invitee_id].map(|party| {
                    Delivery::broadcast(
                        Recipient::Participant(party.clone()),
                        invite_expired(&invitation.id),
                    )
                })
            })
            .collect()
    }

    /// Returns one pending invitation.
    #[must_use]
    pub fn game_invitation(&self, invitation_id: &InvitationId) -> Option<&GameInvitation> {
        self.invitations.get(invitation_id)
    }

    /// Returns the pending invitations ordered by invitation time, then by
    /// identifier.
    #[must_use]
    pub fn game_invitations(&self) -> Vec<&GameInvitation> {
        let mut invitations: Vec<&GameInvitation> = self.invitations.values().collect();
        invitations
            .sort_by(|left, right| (left.invited_at, &left.id).cmp(&(right.invited_at, &right.id)));
        invitations
    }

    /// Returns one game.
    #[must_use]
    pub fn game(&self, game_id: &GameId) -> Option<&GameInstance> {
        self.games.get(game_id)
    }

    /// Returns every game ordered by identifier.
    pub fn games(&self) -> btree_map::Values<'_, GameId, GameInstance> {
        self.games.values()
    }

    /// Ends every invitation and game of `departed`, who is no longer a
    /// participant, at `now`.
    ///
    /// Returns `game.invite_expired` to the other party of each withdrawn
    /// invitation, then `game.finished` to the remaining player of each
    /// active game, which is abandoned by `departed` or, past its deadline,
    /// timed out. Every game `departed` played is then deleted, because no
    /// participant can join it again.
    pub(super) fn release_games(
        &mut self,
        departed: &ParticipantId,
        now: Timestamp,
    ) -> Vec<Delivery> {
        let mut deliveries = self.withdraw_game_invitations(departed);
        let (played, kept): (BTreeMap<_, _>, BTreeMap<_, _>) = std::mem::take(&mut self.games)
            .into_iter()
            .partition(|(_, game)| game.is_player(departed));
        self.games = kept;
        for game in played.values().filter(|game| game.is_active()) {
            let concluded = game.conclude_for_departure(departed, now);
            let finished = ServerEvent::Game(GameEvent::Finished(concluded.snapshot()));
            deliveries.extend(
                concluded
                    .players()
                    .into_iter()
                    .filter(|player| *player != departed)
                    .map(|player| {
                        Delivery::broadcast(
                            Recipient::Participant(player.clone()),
                            finished.clone(),
                        )
                    }),
            );
        }
        deliveries
    }

    /// Withdraws every invitation that involves `departed` and returns
    /// `game.invite_expired` for the other party of each.
    fn withdraw_game_invitations(&mut self, departed: &ParticipantId) -> Vec<Delivery> {
        let (withdrawn, kept): (BTreeMap<_, _>, BTreeMap<_, _>) =
            std::mem::take(&mut self.invitations)
                .into_iter()
                .partition(|(_, invitation)| invitation.involves(departed));
        self.invitations = kept;
        withdrawn
            .values()
            .map(|invitation| {
                Delivery::broadcast(
                    Recipient::Participant(invitation.other_party(departed).clone()),
                    invite_expired(&invitation.id),
                )
            })
            .collect()
    }

    /// Fails with `SESSION_CLOSED` once the session is closing or past its
    /// expiration at `now`.
    fn ensure_open_for_games(&self, now: Timestamp) -> Result<(), DomainError> {
        self.ensure_active()?;
        if now >= self.expires_at() {
            return Err(SessionError::Closed.into());
        }
        Ok(())
    }

    /// Returns the invitation `actor` may answer at `now`, or
    /// `INACTIVE_GAME`.
    ///
    /// Unknown, expired, and foreign invitations fail alike, so an answer
    /// reveals nothing about invitations addressed to someone else.
    fn answerable_invitation(
        &self,
        actor: &ParticipantId,
        invitation_id: &InvitationId,
        now: Timestamp,
    ) -> Result<&GameInvitation, DomainError> {
        self.invitations
            .get(invitation_id)
            .filter(|invitation| {
                invitation.invitee_id == *actor
                    && now < invitation.expires_at
                    && self.participants.contains_key(&invitation.inviter_id)
            })
            .ok_or_else(|| GameError::InvitationUnavailable.into())
    }

    /// Returns whether `first` and `second` already share a pending
    /// invitation or an active game.
    fn is_pair_busy(&self, first: &ParticipantId, second: &ParticipantId) -> bool {
        self.invitations
            .values()
            .any(|invitation| invitation.is_between(first, second))
            || self
                .games
                .values()
                .any(|game| game.is_active() && game.is_between(first, second))
    }
}

/// Sends the complete state of `game` to each player, in seat order:
/// `game.state` while it is active and `game.finished` once it concluded.
fn state_to_players(game: &GameInstance) -> Vec<Delivery> {
    let snapshot = game.snapshot();
    let event = ServerEvent::Game(if game.is_active() {
        GameEvent::State(snapshot)
    } else {
        GameEvent::Finished(snapshot)
    });
    game.players()
        .into_iter()
        .map(|player| Delivery::broadcast(Recipient::Participant(player.clone()), event.clone()))
        .collect()
}

/// Builds `game.invite_expired` for one invitation.
fn invite_expired(invitation_id: &InvitationId) -> ServerEvent {
    ServerEvent::Game(GameEvent::InviteExpired(InvitationReference {
        invitation_id: invitation_id.clone(),
    }))
}
