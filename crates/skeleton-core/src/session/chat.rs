//! Bounded canonical chat.
//!
//! The server authority accepts a `chat.send` only from an admitted
//! participant of an active, unexpired session, only when the content is
//! non-empty and within [`ChatPolicy::max_message_bytes`], and only when the
//! sender's message budget allows it. An accepted message receives a fresh
//! server-generated [`MessageId`], a server timestamp, and the next session
//! sequence number. Client clocks never contribute.
//!
//! # Ordering
//!
//! Messages are ordered by `(server_timestamp, sequence)`. Server timestamps
//! never decrease within a session: when the wall clock steps backward, the
//! next message reuses the newest accepted timestamp. Acceptance order and
//! canonical order are therefore the same, and equal timestamps are ordered by
//! sequence.
//!
//! # Bounded history
//!
//! A session retains only the newest [`ChatPolicy::history_capacity`]
//! messages, in memory. Messages evicted to stay within that bound are
//! announced with `chat.deleted`. Admitted participants receive the retained
//! history in `chat.history` when they join or reconnect. Ending a session
//! deletes its history.
//!
//! # Rejections
//!
//! A rejected `chat.send` draws no random bytes, allocates no identifier or
//! sequence number, leaves the history and the rate limiter unchanged, and
//! produces no broadcast.

use super::admission::fresh_identifier;
use super::plan::{Delivery, Recipient};
use super::policy::SessionPolicyError;
use super::state::Session;
use crate::protocol::chat::{
    ChatDeleted, ChatEvent, ChatHistory, ChatMessageSnapshot, ChatSend, MessageContent,
};
use crate::protocol::ServerEvent;
use crate::rate_limit::{RateLimiters, RateScope};
use crate::{
    ChatError, DomainError, LimitError, LimitedOperation, MessageId, ParticipantId, RandomSource,
    SessionError, Timestamp,
};
use std::collections::{vec_deque, VecDeque};
use std::num::NonZeroUsize;
use std::time::Instant;

/// Raw limits for a [`ChatPolicy`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ChatLimits {
    /// The most UTF-8 bytes one message may contain.
    pub max_message_bytes: usize,
    /// The most messages a session retains.
    pub history_capacity: usize,
}

/// Validated chat limits. Both limits are positive.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct ChatPolicy {
    max_message_bytes: NonZeroUsize,
    history_capacity: NonZeroUsize,
}

impl ChatPolicy {
    /// Validates `limits`, naming the first field that is out of range.
    pub fn new(limits: ChatLimits) -> Result<Self, SessionPolicyError> {
        let max_message_bytes =
            NonZeroUsize::new(limits.max_message_bytes).ok_or(SessionPolicyError::NotPositive {
                field: "max_message_bytes",
            })?;
        let history_capacity =
            NonZeroUsize::new(limits.history_capacity).ok_or(SessionPolicyError::NotPositive {
                field: "history_capacity",
            })?;
        Ok(Self {
            max_message_bytes,
            history_capacity,
        })
    }

    /// Returns the most UTF-8 bytes one message may contain.
    #[must_use]
    pub const fn max_message_bytes(&self) -> NonZeroUsize {
        self.max_message_bytes
    }

    /// Returns the most messages a session retains.
    #[must_use]
    pub const fn history_capacity(&self) -> NonZeroUsize {
        self.history_capacity
    }

    /// Checks message content: `EMPTY_MESSAGE` when it has no bytes and
    /// `MESSAGE_TOO_LONG` when it exceeds
    /// [`max_message_bytes`](Self::max_message_bytes).
    ///
    /// The check reads only the byte length and copies nothing.
    pub fn validate_content(&self, content: &MessageContent) -> Result<(), ChatError> {
        if content.is_empty() {
            return Err(ChatError::EmptyMessage);
        }
        if content.byte_len() > self.max_message_bytes.get() {
            return Err(ChatError::MessageTooLong);
        }
        Ok(())
    }
}

/// The trusted context of one `chat.send`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ChatSender {
    /// The sender's participant identifier, already verified against its
    /// server-issued connection with [`Session::verify_identity`].
    pub participant_id: ParticipantId,
    /// The trusted scope that pays for the message, normally
    /// [`RateScope::Participant`] for the sender.
    pub rate_scope: RateScope,
    /// The monotonic instant at which the server received the command. The
    /// message rate limit is evaluated at this instant.
    pub received_at: Instant,
}

/// An accepted `chat.send`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ChatAccepted {
    /// The server-generated identifier of the accepted message.
    pub message_id: MessageId,
    /// `chat.sent` to every connected participant, including the sender,
    /// then `chat.deleted` when older messages were evicted from the history.
    pub deliveries: Vec<Delivery>,
}

/// The retained chat history of one session, oldest first.
///
/// Formatting with `Debug` prints message lengths, never message text.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct ChatLog {
    messages: VecDeque<ChatMessageSnapshot>,
    /// The sequence number of the newest accepted message, or zero before the
    /// first one.
    last_sequence: u64,
    /// The server timestamp of the newest accepted message.
    last_timestamp: Timestamp,
}

impl ChatLog {
    /// Deletes every retained message.
    pub(crate) fn clear(&mut self) {
        self.messages.clear();
    }

    fn contains(&self, message_id: &MessageId) -> bool {
        self.messages
            .iter()
            .any(|message| message.message_id == *message_id)
    }

    /// Appends an accepted message, then evicts the oldest messages beyond
    /// `capacity` and returns their identifiers, oldest first.
    fn append(&mut self, message: ChatMessageSnapshot, capacity: NonZeroUsize) -> Vec<MessageId> {
        self.last_sequence = message.sequence;
        self.last_timestamp = message.server_timestamp;
        self.messages.push_back(message);
        let excess = self.messages.len().saturating_sub(capacity.get());
        self.messages
            .drain(..excess)
            .map(|evicted| evicted.message_id)
            .collect()
    }

    fn snapshot(&self) -> ChatHistory {
        ChatHistory {
            messages: self.messages.iter().cloned().collect(),
        }
    }
}

impl Session {
    /// Accepts a `chat.send` from `sender`.
    ///
    /// Checks run in this order, and the first failure is returned:
    ///
    /// 1. The session must be active and unexpired at `now`
    ///    (`SESSION_CLOSED`).
    /// 2. The sender must be admitted (`INVALID_RECONNECT_STATE`).
    /// 3. The content must be non-empty (`EMPTY_MESSAGE`) and within
    ///    [`ChatPolicy::max_message_bytes`] (`MESSAGE_TOO_LONG`).
    /// 4. The sender's scope must have a message budget at
    ///    [`ChatSender::received_at`] (`RATE_LIMITED`).
    ///
    /// On acceptance, the message receives a fresh identifier from `random`,
    /// which must be cryptographically secure in production, the server
    /// timestamp `now` (or the newest accepted timestamp if the clock stepped
    /// backward), and the next sequence number. The message budget is spent,
    /// the history keeps only the newest [`ChatPolicy::history_capacity`]
    /// messages, and the message counts as participant activity.
    ///
    /// Every failure leaves the session and `limiters` unchanged.
    pub fn send_chat(
        &mut self,
        sender: &ChatSender,
        command: &ChatSend,
        policy: &ChatPolicy,
        limiters: &mut RateLimiters,
        random: &mut dyn RandomSource,
        now: Timestamp,
    ) -> Result<ChatAccepted, DomainError> {
        self.ensure_active()?;
        if now >= self.expires_at() {
            return Err(SessionError::Closed.into());
        }
        let participant = self.ensure_participant(&sender.participant_id)?;
        policy.validate_content(&command.content)?;
        limiters.check(
            LimitedOperation::Message,
            &sender.rate_scope,
            sender.received_at,
        )?;
        let sequence = self
            .chat
            .last_sequence
            .checked_add(1)
            .ok_or(LimitError::CapacityExceeded { retry_after: None })?;
        let message_id =
            fresh_identifier(random, MessageId::generate, |id| self.chat.contains(id))?;
        let message = ChatMessageSnapshot {
            message_id: message_id.clone(),
            sender_id: participant.id.clone(),
            sender_name: participant.display_name.clone(),
            content: command.content.clone(),
            server_timestamp: now.max(self.chat.last_timestamp),
            sequence,
        };
        // The check above admitted this scope at this instant, so spending
        // cannot fail; it runs last so that no earlier failure spends budget.
        limiters.acquire(
            LimitedOperation::Message,
            &sender.rate_scope,
            sender.received_at,
        )?;

        let sent = ServerEvent::Chat(ChatEvent::Sent(message.clone()));
        let evicted = self.chat.append(message, policy.history_capacity());
        self.record_activity(now);

        let mut deliveries = vec![Delivery::broadcast(Recipient::Participants, sent)];
        if !evicted.is_empty() {
            deliveries.push(Delivery::broadcast(
                Recipient::Participants,
                ServerEvent::Chat(ChatEvent::Deleted(ChatDeleted {
                    message_ids: evicted,
                })),
            ));
        }
        Ok(ChatAccepted {
            message_id,
            deliveries,
        })
    }

    /// Returns the retained messages in canonical order, oldest first.
    #[must_use]
    pub fn chat_messages(&self) -> vec_deque::Iter<'_, ChatMessageSnapshot> {
        self.chat.messages.iter()
    }

    /// Builds `chat.history` with the retained messages for `viewer`, such as
    /// after a broadcast lag forces a resynchronization.
    ///
    /// Joins and reconnections already include this event. Fails with
    /// `SESSION_CLOSED` once closing and with `INVALID_RECONNECT_STATE` unless
    /// `viewer` is admitted.
    pub fn chat_history_event(&self, viewer: &ParticipantId) -> Result<ServerEvent, DomainError> {
        self.ensure_active()?;
        self.ensure_participant(viewer)?;
        Ok(self.chat_history_response())
    }

    /// Builds `chat.history` with the retained messages.
    pub(crate) fn chat_history_response(&self) -> ServerEvent {
        ServerEvent::Chat(ChatEvent::History(self.chat.snapshot()))
    }
}
