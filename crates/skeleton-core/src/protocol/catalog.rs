//! The version 1 event catalog.
//!
//! Every protocol event has exactly one stable dotted wire name, one
//! direction, one family, one correlation rule, and one session scope. Event
//! names are unique across both directions, so a name received in the wrong
//! direction is reported as such rather than as an unknown event.

use std::fmt;

/// Largest byte length of any event name the codec reads, known or unknown.
pub const MAX_EVENT_NAME_BYTES: usize = 64;

/// The direction in which an event travels.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum Direction {
    /// A command sent by a client to the server.
    ClientToServer,
    /// A response or broadcast sent by the server to a client.
    ServerToClient,
}

/// The event family that owns an event.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum EventFamily {
    /// Display-name identity events.
    Identity,
    /// Session creation, admission, and lifecycle events.
    Session,
    /// Participant presence events.
    Presence,
    /// Chat events.
    Chat,
    /// Turn-based game events.
    Game,
    /// Consent-based file-transfer events.
    Transfer,
    /// Error and server lifecycle events.
    System,
}

impl EventFamily {
    /// Every family in declaration order.
    pub const ALL: [Self; 7] = [
        Self::Identity,
        Self::Session,
        Self::Presence,
        Self::Chat,
        Self::Game,
        Self::Transfer,
        Self::System,
    ];

    /// Returns a stable diagnostic label.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Identity => "identity",
            Self::Session => "session",
            Self::Presence => "presence",
            Self::Chat => "chat",
            Self::Game => "game",
            Self::Transfer => "transfer",
            Self::System => "system",
        }
    }
}

impl fmt::Display for EventFamily {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// Whether an envelope must carry a `request_id`.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum Correlation {
    /// The envelope must carry a `request_id`. Every command and every direct
    /// response uses this rule.
    Required,
    /// The envelope may omit `request_id`. Broadcasts carry one only when
    /// they answer the receiving client's own command.
    Optional,
}

/// Whether an envelope's `session` field must hold a session identifier.
///
/// The `session` key is always present on the wire; this rule decides
/// whether its value must be an identifier, must be `null`, or may be either.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum SessionScope {
    /// `session` must identify the session the event belongs to.
    Required,
    /// `session` must be `null`, because the sender is not yet a participant.
    Absent,
    /// `session` may be an identifier or `null`.
    Optional,
}

macro_rules! define_event_types {
    ($(
        $variant:ident => $wire:literal, $direction:ident, $family:ident,
            $correlation:ident, $scope:ident;
    )+) => {
        /// Every version 1 protocol event.
        #[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
        pub enum EventType {
            $(
                #[doc = concat!("Wire name `", $wire, "`.")]
                $variant,
            )+
        }

        impl EventType {
            /// Every event in catalog order.
            pub const ALL: &'static [Self] = &[$(Self::$variant,)+];

            /// Returns the stable dotted wire name.
            #[must_use]
            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $wire,)+
                }
            }

            /// Looks up an exact wire name in either direction.
            #[must_use]
            pub fn from_wire(name: &str) -> Option<Self> {
                match name {
                    $($wire => Some(Self::$variant),)+
                    _ => None,
                }
            }

            /// Returns the direction in which the event travels.
            #[must_use]
            pub const fn direction(self) -> Direction {
                match self {
                    $(Self::$variant => Direction::$direction,)+
                }
            }

            /// Returns the family that owns the event.
            #[must_use]
            pub const fn family(self) -> EventFamily {
                match self {
                    $(Self::$variant => EventFamily::$family,)+
                }
            }

            /// Returns whether the envelope must carry a `request_id`.
            #[must_use]
            pub const fn correlation(self) -> Correlation {
                match self {
                    $(Self::$variant => Correlation::$correlation,)+
                }
            }

            /// Returns the rule for the envelope's `session` value.
            #[must_use]
            pub const fn session_scope(self) -> SessionScope {
                match self {
                    $(Self::$variant => SessionScope::$scope,)+
                }
            }
        }
    };
}

define_event_types! {
    // Client-to-server commands. Every command requires a request_id.
    IdentityGet => "identity.get", ClientToServer, Identity, Required, Required;
    IdentitySet => "identity.set", ClientToServer, Identity, Required, Required;
    SessionCreate => "session.create", ClientToServer, Session, Required, Absent;
    SessionJoin => "session.join", ClientToServer, Session, Required, Absent;
    SessionReconnect => "session.reconnect", ClientToServer, Session, Required, Required;
    SessionJoinApprove => "session.join_approve", ClientToServer, Session, Required, Required;
    SessionJoinReject => "session.join_reject", ClientToServer, Session, Required, Required;
    SessionLeave => "session.leave", ClientToServer, Session, Required, Required;
    SessionClose => "session.close", ClientToServer, Session, Required, Required;
    ChatSend => "chat.send", ClientToServer, Chat, Required, Required;
    GameInvite => "game.invite", ClientToServer, Game, Required, Required;
    GameAccept => "game.accept", ClientToServer, Game, Required, Required;
    GameDecline => "game.decline", ClientToServer, Game, Required, Required;
    GameMove => "game.move", ClientToServer, Game, Required, Required;
    GameLeave => "game.leave", ClientToServer, Game, Required, Required;
    FileRequest => "file.request", ClientToServer, Transfer, Required, Required;
    FileAccept => "file.accept", ClientToServer, Transfer, Required, Required;
    FileReject => "file.reject", ClientToServer, Transfer, Required, Required;
    FileCancel => "file.cancel", ClientToServer, Transfer, Required, Required;

    // Server-to-client responses and broadcasts.
    IdentityCurrent => "identity.current", ServerToClient, Identity, Required, Required;
    IdentityUpdated => "identity.updated", ServerToClient, Identity, Optional, Required;
    SessionCreated => "session.created", ServerToClient, Session, Required, Required;
    SessionJoinPending => "session.join_pending", ServerToClient, Session, Required, Absent;
    SessionJoinRequest => "session.join_request", ServerToClient, Session, Optional, Required;
    SessionJoined => "session.joined", ServerToClient, Session, Required, Required;
    SessionSnapshot => "session.snapshot", ServerToClient, Session, Optional, Required;
    SessionClosed => "session.closed", ServerToClient, Session, Optional, Required;
    PresenceUpdate => "presence.update", ServerToClient, Presence, Optional, Required;
    ParticipantJoined => "participant.joined", ServerToClient, Presence, Optional, Required;
    ParticipantLeft => "participant.left", ServerToClient, Presence, Optional, Required;
    ChatSent => "chat.sent", ServerToClient, Chat, Optional, Required;
    ChatHistory => "chat.history", ServerToClient, Chat, Optional, Required;
    ChatDeleted => "chat.deleted", ServerToClient, Chat, Optional, Required;
    GameInvited => "game.invited", ServerToClient, Game, Optional, Required;
    GameDeclined => "game.declined", ServerToClient, Game, Optional, Required;
    GameInviteExpired => "game.invite_expired", ServerToClient, Game, Optional, Required;
    GameState => "game.state", ServerToClient, Game, Optional, Required;
    GameFinished => "game.finished", ServerToClient, Game, Optional, Required;
    FileRequested => "file.requested", ServerToClient, Transfer, Required, Required;
    FileRequestReceived => "file.request_received", ServerToClient, Transfer, Optional, Required;
    FileAuthorized => "file.authorized", ServerToClient, Transfer, Optional, Required;
    FileProgress => "file.progress", ServerToClient, Transfer, Optional, Required;
    FileReady => "file.ready", ServerToClient, Transfer, Optional, Required;
    FileComplete => "file.complete", ServerToClient, Transfer, Optional, Required;
    FileFailed => "file.failed", ServerToClient, Transfer, Optional, Required;
    FileExpired => "file.expired", ServerToClient, Transfer, Optional, Required;
    SystemError => "system.error", ServerToClient, System, Optional, Optional;
    ServerShutdown => "server.shutdown", ServerToClient, System, Optional, Optional;
    SessionExpired => "session.expired", ServerToClient, System, Optional, Required;
}

impl fmt::Display for EventType {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// Returns whether `name` satisfies the event-name grammar.
///
/// Names contain 1 to [`MAX_EVENT_NAME_BYTES`] bytes of dot-separated
/// segments. Each segment starts with a lowercase ASCII letter and continues
/// with lowercase ASCII letters, digits, or `_`.
#[must_use]
pub fn is_valid_event_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_EVENT_NAME_BYTES
        && name.split('.').all(|segment| {
            let mut bytes = segment.bytes();
            bytes.next().is_some_and(|first| first.is_ascii_lowercase())
                && bytes
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
        })
}

#[cfg(test)]
mod tests {
    use super::{
        is_valid_event_name, Correlation, Direction, EventFamily, EventType, MAX_EVENT_NAME_BYTES,
    };
    use std::collections::BTreeSet;

    #[test]
    fn event_names_are_unique_well_formed_and_parse_back() {
        let names: BTreeSet<&str> = EventType::ALL.iter().map(|event| event.as_str()).collect();
        assert_eq!(names.len(), EventType::ALL.len());
        for event in EventType::ALL {
            assert!(is_valid_event_name(event.as_str()), "{event}");
            assert!(event.as_str().contains('.'));
            assert_eq!(EventType::from_wire(event.as_str()), Some(*event));
        }
        assert_eq!(EventType::from_wire("CHAT.SEND"), None);
        assert_eq!(EventType::from_wire("error"), None);
    }

    #[test]
    fn every_family_is_defined_and_direction_matches_the_family() {
        for family in EventFamily::ALL {
            assert!(EventType::ALL.iter().any(|event| event.family() == family));
        }
        for event in EventType::ALL {
            match event.family() {
                EventFamily::Presence | EventFamily::System => {
                    assert_eq!(event.direction(), Direction::ServerToClient, "{event}");
                }
                _ => {}
            }
            if event.direction() == Direction::ClientToServer {
                assert_eq!(event.correlation(), Correlation::Required, "{event}");
            }
        }
    }

    #[test]
    fn event_name_grammar_is_bounded() {
        for valid in ["chat.send", "file.request_received", "a", "x1.y_2"] {
            assert!(is_valid_event_name(valid), "{valid}");
        }
        let too_long = "a".repeat(MAX_EVENT_NAME_BYTES + 1);
        for invalid in [
            "",
            ".chat",
            "chat.",
            "chat..send",
            "Chat.send",
            "chat.Send",
            "chat send",
            "chat.1send",
            "chat-send",
            "chat.send\n",
            "chat.sénd",
            too_long.as_str(),
        ] {
            assert!(!is_valid_event_name(invalid), "{invalid:?}");
        }
        assert!(is_valid_event_name(&"a".repeat(MAX_EVENT_NAME_BYTES)));
    }
}
