//! The client's copy of canonical chat history and its scroll viewport.
//!
//! [`ChatLog`] holds server-accepted messages in canonical
//! `(server_timestamp, sequence)` order and never more than its capacity.
//! [`ChatViewport`] either follows the newest message or stays anchored to the
//! message the participant scrolled to, so new messages do not move a view
//! the participant chose.

use skeleton_core::protocol::chat::ChatMessageSnapshot;
use skeleton_core::{MessageId, Timestamp};
use std::collections::VecDeque;
use std::num::NonZeroUsize;

/// The default number of messages a client keeps.
pub const DEFAULT_CHAT_CAPACITY: NonZeroUsize = match NonZeroUsize::new(200) {
    Some(capacity) => capacity,
    None => NonZeroUsize::MIN,
};

/// The canonical ordering key of one accepted message.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct ChatOrder {
    /// The server acceptance time.
    pub server_timestamp: Timestamp,
    /// The session sequence that orders equal timestamps.
    pub sequence: u64,
}

impl ChatOrder {
    /// Returns the ordering key of `message`.
    #[must_use]
    pub const fn of(message: &ChatMessageSnapshot) -> Self {
        Self {
            server_timestamp: message.server_timestamp,
            sequence: message.sequence,
        }
    }
}

/// What [`ChatLog::insert`] did with a message.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ChatInsert {
    /// The message is the newest and was appended.
    Appended,
    /// The message was placed before newer messages.
    Inserted,
    /// A message with the same identifier is already present.
    Duplicate,
}

/// Bounded, canonically ordered chat history.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ChatLog {
    capacity: NonZeroUsize,
    messages: VecDeque<ChatMessageSnapshot>,
}

impl ChatLog {
    /// Creates an empty log that keeps at most `capacity` messages.
    #[must_use]
    pub const fn new(capacity: NonZeroUsize) -> Self {
        Self {
            capacity,
            messages: VecDeque::new(),
        }
    }

    /// Returns the maximum number of retained messages.
    #[must_use]
    pub const fn capacity(&self) -> NonZeroUsize {
        self.capacity
    }

    /// Returns the retained messages, oldest first.
    #[must_use]
    pub const fn messages(&self) -> &VecDeque<ChatMessageSnapshot> {
        &self.messages
    }

    /// Returns the message at `index`, oldest first.
    #[must_use]
    pub fn get(&self, index: usize) -> Option<&ChatMessageSnapshot> {
        self.messages.get(index)
    }

    /// Returns the number of retained messages.
    #[must_use]
    pub fn len(&self) -> usize {
        self.messages.len()
    }

    /// Returns whether no messages are retained.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.messages.is_empty()
    }

    /// Replaces the log with canonical history, such as `chat.history`.
    ///
    /// Messages are sorted canonically, duplicates are dropped, and only the
    /// newest `capacity` messages are kept.
    pub fn replace(&mut self, mut messages: Vec<ChatMessageSnapshot>) {
        messages.sort_by_key(ChatOrder::of);
        self.messages.clear();
        for message in messages {
            if !self.contains(&message.message_id) {
                self.messages.push_back(message);
            }
        }
        self.trim();
    }

    /// Inserts one accepted message, such as `chat.sent`, in canonical order.
    pub fn insert(&mut self, message: ChatMessageSnapshot) -> ChatInsert {
        if self.contains(&message.message_id) {
            return ChatInsert::Duplicate;
        }
        let order = ChatOrder::of(&message);
        let position = self
            .messages
            .partition_point(|existing| ChatOrder::of(existing) <= order);
        let outcome = if position == self.messages.len() {
            ChatInsert::Appended
        } else {
            ChatInsert::Inserted
        };
        self.messages.insert(position, message);
        self.trim();
        outcome
    }

    /// Removes the listed messages, such as on `chat.deleted`. Returns the
    /// number removed.
    pub fn remove(&mut self, message_ids: &[MessageId]) -> usize {
        let before = self.messages.len();
        self.messages
            .retain(|message| !message_ids.contains(&message.message_id));
        before - self.messages.len()
    }

    /// Removes every message.
    pub fn clear(&mut self) {
        self.messages.clear();
    }

    fn contains(&self, message_id: &MessageId) -> bool {
        self.messages
            .iter()
            .any(|message| &message.message_id == message_id)
    }

    fn trim(&mut self) {
        while self.messages.len() > self.capacity.get() {
            self.messages.pop_front();
        }
    }
}

/// A scroll request for the chat viewport, in messages.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ChatScroll {
    /// Moves toward older messages by this many messages, at least one.
    Older(usize),
    /// Moves toward newer messages by this many messages, at least one.
    Newer(usize),
    /// Shows the oldest retained message at the bottom of the view.
    Oldest,
    /// Follows the newest message.
    Newest,
}

/// Which message the chat view keeps at its bottom edge.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ChatViewport {
    /// The view shows the newest message and follows new arrivals.
    #[default]
    Following,
    /// The view stays on the newest retained message at or before this key.
    Anchored(ChatOrder),
}

impl ChatViewport {
    /// Returns whether the view follows the newest message.
    #[must_use]
    pub const fn is_following(&self) -> bool {
        matches!(self, Self::Following)
    }

    /// Returns the index of the message shown at the bottom edge, or `None`
    /// when the log is empty.
    #[must_use]
    pub fn bottom_index(&self, log: &ChatLog) -> Option<usize> {
        let last = log.len().checked_sub(1)?;
        Some(match self {
            Self::Following => last,
            Self::Anchored(anchor) => log
                .messages
                .partition_point(|message| ChatOrder::of(message) <= *anchor)
                .saturating_sub(1),
        })
    }

    /// Returns how many retained messages are newer than the bottom of the
    /// view.
    #[must_use]
    pub fn newer_count(&self, log: &ChatLog) -> usize {
        self.bottom_index(log)
            .map_or(0, |bottom| log.len().saturating_sub(bottom + 1))
    }

    /// Applies a scroll request. Reaching the newest message resumes
    /// following.
    pub fn scroll(&mut self, log: &ChatLog, scroll: ChatScroll) {
        let Some(last) = log.len().checked_sub(1) else {
            *self = Self::Following;
            return;
        };
        let current = self.bottom_index(log).unwrap_or(last);
        let target = match scroll {
            ChatScroll::Older(count) => current.saturating_sub(count.max(1)),
            ChatScroll::Newer(count) => current.saturating_add(count.max(1)).min(last),
            ChatScroll::Oldest => 0,
            ChatScroll::Newest => last,
        };
        *self = match log.get(target) {
            Some(message) if target < last => Self::Anchored(ChatOrder::of(message)),
            _ => Self::Following,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::{ChatInsert, ChatLog, ChatScroll, ChatViewport};
    use crate::test_support::{message, TestResult};
    use std::num::NonZeroUsize;

    fn capacity(value: usize) -> NonZeroUsize {
        NonZeroUsize::new(value).unwrap_or(NonZeroUsize::MIN)
    }

    fn sequences(log: &ChatLog) -> Vec<u64> {
        log.messages()
            .iter()
            .map(|message| message.sequence)
            .collect()
    }

    #[test]
    fn insertion_keeps_canonical_order_and_rejects_duplicates() -> TestResult {
        let mut log = ChatLog::new(capacity(10));
        assert_eq!(log.insert(message(1, 100, 1)?), ChatInsert::Appended);
        assert_eq!(log.insert(message(3, 100, 3)?), ChatInsert::Appended);
        assert_eq!(log.insert(message(2, 100, 2)?), ChatInsert::Inserted);
        assert_eq!(log.insert(message(2, 100, 2)?), ChatInsert::Duplicate);
        // An earlier timestamp sorts first even with a larger sequence.
        assert_eq!(log.insert(message(4, 50, 9)?), ChatInsert::Inserted);
        assert_eq!(sequences(&log), [9, 1, 2, 3]);
        Ok(())
    }

    #[test]
    fn the_log_keeps_only_the_newest_messages() -> TestResult {
        let mut log = ChatLog::new(capacity(3));
        for number in 1..=5 {
            log.insert(message(number, 100, number)?);
        }
        assert_eq!(sequences(&log), [3, 4, 5]);

        log.replace(vec![
            message(9, 100, 9)?,
            message(7, 100, 7)?,
            message(8, 100, 8)?,
            message(6, 100, 6)?,
            message(7, 100, 7)?,
        ]);
        assert_eq!(sequences(&log), [7, 8, 9]);
        Ok(())
    }

    #[test]
    fn removal_drops_only_listed_messages() -> TestResult {
        let mut log = ChatLog::new(capacity(5));
        let first = message(1, 100, 1)?;
        let first_id = first.message_id.clone();
        log.insert(first);
        log.insert(message(2, 100, 2)?);
        assert_eq!(log.remove(&[first_id]), 1);
        assert_eq!(sequences(&log), [2]);
        Ok(())
    }

    #[test]
    fn following_view_shows_each_new_message() -> TestResult {
        let mut log = ChatLog::new(capacity(10));
        let viewport = ChatViewport::Following;
        assert_eq!(viewport.bottom_index(&log), None);
        for number in 1..=3 {
            log.insert(message(number, 100, number)?);
            assert_eq!(viewport.bottom_index(&log), Some(log.len() - 1));
            assert_eq!(viewport.newer_count(&log), 0);
        }
        Ok(())
    }

    #[test]
    fn anchored_view_stays_put_as_messages_arrive() -> TestResult {
        let mut log = ChatLog::new(capacity(10));
        for number in 1..=5 {
            log.insert(message(number, 100, number)?);
        }
        let mut viewport = ChatViewport::Following;
        viewport.scroll(&log, ChatScroll::Older(2));
        assert!(!viewport.is_following());
        assert_eq!(viewport.bottom_index(&log), Some(2));

        log.insert(message(6, 100, 6)?);
        log.insert(message(7, 100, 7)?);
        assert_eq!(viewport.bottom_index(&log), Some(2));
        assert_eq!(viewport.newer_count(&log), 4);

        viewport.scroll(&log, ChatScroll::Newer(10));
        assert!(viewport.is_following());
        Ok(())
    }

    #[test]
    fn anchors_fall_back_when_messages_are_evicted() -> TestResult {
        let mut log = ChatLog::new(capacity(3));
        for number in 1..=3 {
            log.insert(message(number, 100, number)?);
        }
        let mut viewport = ChatViewport::Following;
        viewport.scroll(&log, ChatScroll::Oldest);
        assert_eq!(viewport.bottom_index(&log), Some(0));
        log.insert(message(4, 100, 4)?);
        log.insert(message(5, 100, 5)?);
        // The anchored message was evicted; the view shows the oldest one.
        assert_eq!(viewport.bottom_index(&log), Some(0));

        let empty = ChatLog::new(capacity(3));
        viewport.scroll(&empty, ChatScroll::Older(1));
        assert!(viewport.is_following());
        Ok(())
    }
}
