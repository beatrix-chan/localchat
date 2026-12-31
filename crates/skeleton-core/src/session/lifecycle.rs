//! Leaving, closing, expiring, and shutting down sessions.

use super::admission::requester_error;
use super::plan::{participant_left, CleanupAction, ClosePlan, CloseReason, Delivery, Recipient};
use super::state::{Session, SessionLifecycle};
use crate::transfer::{TransferFailure, TransferOutcome};
use crate::{DomainError, IdentityError, ParticipantId, SessionError, Timestamp};

/// The cleanup for one participant who left an active session.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ParticipantDeparture {
    /// The participant who left.
    pub participant_id: ParticipantId,
    /// Revocation, `participant.left` to the remaining participants,
    /// `game.invite_expired` for each withdrawn game invitation,
    /// `game.finished` to the remaining player of each abandoned game, the
    /// cleanup of each transfer the participant sent or received, then,
    /// while the departing participant is still connected,
    /// `participant.left` to its connection and detachment of that
    /// connection.
    pub steps: Vec<CleanupAction>,
}

/// The result of `session.leave`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Departure {
    /// A member left and the session continues.
    Left(ParticipantDeparture),
    /// The host left, which ends the session for everyone.
    SessionClosed(ClosePlan),
}

impl Session {
    /// Removes `actor` from the session.
    ///
    /// A member's departure revokes its reconnect credential, broadcasts
    /// `participant.left`, withdraws its game invitations with
    /// `game.invite_expired` to each other party, and abandons its active
    /// games with `game.finished` to the other player. The host's
    /// departure ends the session with [`CloseReason::HostLeft`]. Fails with
    /// `SESSION_CLOSED` once closing and with `INVALID_RECONNECT_STATE` when
    /// `actor` is not admitted.
    pub fn leave(
        &mut self,
        actor: &ParticipantId,
        now: Timestamp,
    ) -> Result<Departure, DomainError> {
        self.ensure_active()?;
        self.ensure_participant(actor)?;
        if *actor == self.host_id {
            return Ok(Departure::SessionClosed(self.end(CloseReason::HostLeft)));
        }
        let participant = self
            .participants
            .remove(actor)
            .ok_or(IdentityError::InvalidReconnectState)?;
        self.reconnect.revoke(actor);
        let released = self.release_games(actor, now);
        let transfers = self.release_transfers(actor, now);
        self.record_activity(now);

        let left = participant_left(actor);
        let mut steps = vec![
            CleanupAction::RevokeParticipant {
                participant_id: actor.clone(),
            },
            CleanupAction::notify(Delivery::broadcast(Recipient::Participants, left.clone())),
        ];
        steps.extend(released.into_iter().map(CleanupAction::notify));
        steps.extend(transfers);
        if let Some(connection_id) = participant.connection.connection_id() {
            steps.push(CleanupAction::notify(Delivery::broadcast(
                Recipient::Connection(connection_id.clone()),
                left,
            )));
            steps.push(CleanupAction::DetachConnection {
                connection_id: connection_id.clone(),
            });
        }
        Ok(Departure::Left(ParticipantDeparture {
            participant_id: participant.id,
            steps,
        }))
    }

    /// Ends the session on the host's `session.close`.
    ///
    /// Fails with `SESSION_CLOSED` once closing, with
    /// `INVALID_RECONNECT_STATE` when `actor` is not admitted, and with
    /// `HOST_REQUIRED` when `actor` is not the host.
    pub fn close(&mut self, actor: &ParticipantId) -> Result<ClosePlan, DomainError> {
        self.ensure_active()?;
        self.ensure_host(actor)?;
        Ok(self.end(CloseReason::HostClosed))
    }

    /// Ends the session when its expiration has passed at `now`.
    ///
    /// Returns `None` while the session is unexpired or already closing.
    pub fn expire(&mut self, now: Timestamp) -> Option<ClosePlan> {
        (self.is_active() && now >= self.expires_at()).then(|| self.end(CloseReason::Expired))
    }

    /// Ends the session for server shutdown.
    ///
    /// Returns `None` when the session is already closing.
    pub fn shut_down(&mut self) -> Option<ClosePlan> {
        self.is_active().then(|| self.end(CloseReason::Shutdown))
    }

    /// Marks the session closing, removes every participant and join
    /// request, revokes every reconnect credential, deletes the chat history,
    /// game invitations, and games, and returns the ordered cleanup.
    pub(super) fn end(&mut self, reason: CloseReason) -> ClosePlan {
        self.lifecycle = SessionLifecycle::Closing(reason);
        // Participants are still present, so notices can be routed to their
        // connections.
        let mut transfer_steps =
            self.end_transfers(|_| Some(TransferOutcome::Failed(TransferFailure::SessionEnded)));
        transfer_steps.retain_mut(|step| {
            let CleanupAction::Notify(delivery) = step else {
                return true;
            };
            let Recipient::Participant(id) = &delivery.recipient else {
                return true;
            };
            let connection = self
                .participants
                .get(id)
                .and_then(|participant| participant.connection.connection_id());
            connection.is_some_and(|connection_id| {
                delivery.recipient = Recipient::Connection(connection_id.clone());
                true
            })
        });
        let participants = std::mem::take(&mut self.participants);
        let pending_joins = std::mem::take(&mut self.pending_joins);
        self.reconnect.clear();
        self.chat.clear();
        self.invitations.clear();
        self.games.clear();
        let notice = reason.notice();

        let mut steps: Vec<CleanupAction> = participants
            .keys()
            .map(|participant_id| CleanupAction::RevokeParticipant {
                participant_id: participant_id.clone(),
            })
            .collect();
        steps.extend(transfer_steps);
        steps.push(CleanupAction::DeleteTemporaryFiles {
            session_id: self.id.clone(),
        });

        let participant_connections: Vec<_> = participants
            .values()
            .filter_map(|participant| participant.connection.connection_id())
            .collect();
        steps.extend(participant_connections.iter().map(|connection_id| {
            CleanupAction::notify(Delivery::broadcast(
                Recipient::Connection((*connection_id).clone()),
                notice.clone(),
            ))
        }));
        steps.extend(
            pending_joins.values().map(|pending| {
                CleanupAction::notify(requester_error(pending, SessionError::Closed))
            }),
        );

        steps.extend(participant_connections.into_iter().map(|connection_id| {
            CleanupAction::DetachConnection {
                connection_id: connection_id.clone(),
            }
        }));
        steps.extend(
            pending_joins
                .values()
                .map(|pending| CleanupAction::DetachConnection {
                    connection_id: pending.connection_id.clone(),
                }),
        );
        steps.push(CleanupAction::RemoveSession {
            session_id: self.id.clone(),
        });

        ClosePlan {
            session_id: self.id.clone(),
            realm: self.realm,
            reason,
            steps,
        }
    }
}
