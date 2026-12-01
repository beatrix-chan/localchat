//! Chat family: message submission, accepted messages, and bounded history.

use super::catalog::EventType;
use crate::identity::DisplayName;
use crate::{MessageId, ParticipantId, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fmt;

/// Chat message text.
///
/// The codec accepts any JSON string so the server authority can answer
/// empty or oversized content with `EMPTY_MESSAGE` or `MESSAGE_TOO_LONG`.
/// `Debug` prints only the byte length, so message bodies stay out of
/// diagnostic output. The type has no `Display` implementation.
#[derive(Clone, Deserialize, Eq, PartialEq, Serialize)]
#[serde(transparent)]
pub struct MessageContent(String);

impl MessageContent {
    /// Wraps message text.
    #[must_use]
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// Returns the message text for rendering.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Returns the UTF-8 byte length.
    #[must_use]
    pub fn byte_len(&self) -> usize {
        self.0.len()
    }

    /// Returns whether the text is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl fmt::Debug for MessageContent {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "MessageContent({} bytes)", self.0.len())
    }
}

/// `chat.send`: submits a chat message.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct ChatSend {
    /// The message text.
    pub content: MessageContent,
}

/// One server-accepted chat message.
///
/// Also the payload of `chat.sent`. Order messages by
/// `(server_timestamp, sequence)`.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct ChatMessageSnapshot {
    /// The server-generated message identifier.
    pub message_id: MessageId,
    /// The sender's participant identifier.
    pub sender_id: ParticipantId,
    /// The sender's display name when the message was accepted.
    pub sender_name: DisplayName,
    /// The message text.
    pub content: MessageContent,
    /// The server acceptance time.
    pub server_timestamp: Timestamp,
    /// The session sequence number that orders equal timestamps.
    pub sequence: u64,
}

/// `chat.history`: the session's retained history, oldest first.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct ChatHistory {
    /// Retained messages in canonical order.
    pub messages: Vec<ChatMessageSnapshot>,
}

/// `chat.deleted`: messages removed from the session's canonical history.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct ChatDeleted {
    /// The removed messages.
    pub message_ids: Vec<MessageId>,
}

/// Chat commands. Serializes as the payload object only.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(untagged)]
pub enum ChatCommand {
    /// `chat.send`
    Send(ChatSend),
}

impl ChatCommand {
    /// Returns the event type.
    #[must_use]
    pub const fn event_type(&self) -> EventType {
        match self {
            Self::Send(_) => EventType::ChatSend,
        }
    }

    pub(crate) fn decode(
        event_type: EventType,
        payload: Value,
    ) -> Option<Result<Self, serde_json::Error>> {
        Some(match event_type {
            EventType::ChatSend => serde_json::from_value(payload).map(Self::Send),
            _ => return None,
        })
    }
}

/// Chat broadcasts. Serializes as the payload object only.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(untagged)]
pub enum ChatEvent {
    /// `chat.sent`
    Sent(ChatMessageSnapshot),
    /// `chat.history`
    History(ChatHistory),
    /// `chat.deleted`
    Deleted(ChatDeleted),
}

impl ChatEvent {
    /// Returns the event type.
    #[must_use]
    pub const fn event_type(&self) -> EventType {
        match self {
            Self::Sent(_) => EventType::ChatSent,
            Self::History(_) => EventType::ChatHistory,
            Self::Deleted(_) => EventType::ChatDeleted,
        }
    }

    pub(crate) fn decode(
        event_type: EventType,
        payload: Value,
    ) -> Option<Result<Self, serde_json::Error>> {
        Some(match event_type {
            EventType::ChatSent => serde_json::from_value(payload).map(Self::Sent),
            EventType::ChatHistory => serde_json::from_value(payload).map(Self::History),
            EventType::ChatDeleted => serde_json::from_value(payload).map(Self::Deleted),
            _ => return None,
        })
    }
}
