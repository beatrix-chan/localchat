//! Direction-specific event hierarchies.
//!
//! [`ClientEvent`] holds only client-to-server commands and [`ServerEvent`]
//! holds only server-to-client responses and broadcasts, so direction is
//! enforced by type. Both serialize as the payload object only; use the
//! [`ProtocolCodec`](super::ProtocolCodec) to produce complete envelopes.

use super::catalog::{Direction, EventType};
use super::chat::{ChatCommand, ChatEvent};
use super::envelope::REQUEST_ID_FIELD;
use super::game::{GameCommand, GameEvent};
use super::identity::{IdentityCommand, IdentityEvent};
use super::presence::PresenceEvent;
use super::session::{SessionCommand, SessionEvent};
use super::system::SystemEvent;
use super::transfer::{TransferCommand, TransferEvent};
use crate::{ProtocolError, RequestId};
use serde::Serialize;
use serde_json::Value;

pub(crate) mod sealed {
    use crate::{ProtocolError, RequestId};

    /// Restricts [`ProtocolEvent`](super::ProtocolEvent) to the two
    /// direction-specific hierarchies.
    pub trait Sealed {
        /// Checks event-specific envelope rules beyond the catalog rules.
        fn check_envelope(&self, request_id: Option<&RequestId>) -> Result<(), ProtocolError>;
    }
}

/// A direction-specific event hierarchy.
pub trait ProtocolEvent: sealed::Sealed + Serialize {
    /// The direction every event of this type travels.
    const DIRECTION: Direction;

    /// Returns the catalog entry for this event.
    fn event_type(&self) -> EventType;
}

/// A client-to-server command.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(untagged)]
pub enum ClientEvent {
    /// Identity family commands.
    Identity(IdentityCommand),
    /// Session family commands.
    Session(SessionCommand),
    /// Chat family commands.
    Chat(ChatCommand),
    /// Game family commands.
    Game(GameCommand),
    /// Transfer family commands.
    Transfer(TransferCommand),
}

impl ClientEvent {
    /// Returns the catalog entry for this command.
    #[must_use]
    pub const fn event_type(&self) -> EventType {
        match self {
            Self::Identity(command) => command.event_type(),
            Self::Session(command) => command.event_type(),
            Self::Chat(command) => command.event_type(),
            Self::Game(command) => command.event_type(),
            Self::Transfer(command) => command.event_type(),
        }
    }

    /// Decodes a payload for a client-to-server event type. Returns `None`
    /// for server-to-client types.
    pub(crate) fn decode(
        event_type: EventType,
        payload: Value,
    ) -> Option<Result<Self, serde_json::Error>> {
        use super::catalog::EventFamily;

        if event_type.direction() != Direction::ClientToServer {
            return None;
        }
        match event_type.family() {
            EventFamily::Identity => {
                IdentityCommand::decode(event_type, payload).map(|r| r.map(Self::Identity))
            }
            EventFamily::Session => {
                SessionCommand::decode(event_type, payload).map(|r| r.map(Self::Session))
            }
            EventFamily::Chat => {
                ChatCommand::decode(event_type, payload).map(|r| r.map(Self::Chat))
            }
            EventFamily::Game => {
                GameCommand::decode(event_type, payload).map(|r| r.map(Self::Game))
            }
            EventFamily::Transfer => {
                TransferCommand::decode(event_type, payload).map(|r| r.map(Self::Transfer))
            }
            EventFamily::Presence | EventFamily::System => None,
        }
    }
}

impl sealed::Sealed for ClientEvent {
    fn check_envelope(&self, _request_id: Option<&RequestId>) -> Result<(), ProtocolError> {
        Ok(())
    }
}

impl ProtocolEvent for ClientEvent {
    const DIRECTION: Direction = Direction::ClientToServer;

    fn event_type(&self) -> EventType {
        Self::event_type(self)
    }
}

/// A server-to-client response or broadcast.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(untagged)]
pub enum ServerEvent {
    /// Identity family events.
    Identity(IdentityEvent),
    /// Session family events.
    Session(SessionEvent),
    /// Presence family events.
    Presence(PresenceEvent),
    /// Chat family events.
    Chat(ChatEvent),
    /// Game family events.
    Game(GameEvent),
    /// Transfer family events.
    Transfer(TransferEvent),
    /// System family events.
    System(SystemEvent),
}

impl ServerEvent {
    /// Returns the catalog entry for this event.
    #[must_use]
    pub const fn event_type(&self) -> EventType {
        match self {
            Self::Identity(event) => event.event_type(),
            Self::Session(event) => event.event_type(),
            Self::Presence(event) => event.event_type(),
            Self::Chat(event) => event.event_type(),
            Self::Game(event) => event.event_type(),
            Self::Transfer(event) => event.event_type(),
            Self::System(event) => event.event_type(),
        }
    }

    /// Decodes a payload for a server-to-client event type other than
    /// `system.error`, which the codec decodes in two stages. Returns `None`
    /// for client-to-server types and for `system.error`.
    pub(crate) fn decode(
        event_type: EventType,
        payload: Value,
    ) -> Option<Result<Self, serde_json::Error>> {
        use super::catalog::EventFamily;
        use super::system::{ServerShutdown, SessionExpired};

        if event_type.direction() != Direction::ServerToClient {
            return None;
        }
        match event_type.family() {
            EventFamily::Identity => {
                IdentityEvent::decode(event_type, payload).map(|r| r.map(Self::Identity))
            }
            EventFamily::Session => {
                SessionEvent::decode(event_type, payload).map(|r| r.map(Self::Session))
            }
            EventFamily::Presence => {
                PresenceEvent::decode(event_type, payload).map(|r| r.map(Self::Presence))
            }
            EventFamily::Chat => ChatEvent::decode(event_type, payload).map(|r| r.map(Self::Chat)),
            EventFamily::Game => GameEvent::decode(event_type, payload).map(|r| r.map(Self::Game)),
            EventFamily::Transfer => {
                TransferEvent::decode(event_type, payload).map(|r| r.map(Self::Transfer))
            }
            EventFamily::System => match event_type {
                EventType::ServerShutdown => Some(
                    serde_json::from_value::<ServerShutdown>(payload)
                        .map(|event| Self::System(SystemEvent::ServerShutdown(event))),
                ),
                EventType::SessionExpired => Some(
                    serde_json::from_value::<SessionExpired>(payload)
                        .map(|event| Self::System(SystemEvent::SessionExpired(event))),
                ),
                _ => None,
            },
        }
    }
}

impl sealed::Sealed for ServerEvent {
    /// A `system.error` envelope's `request_id` must equal its payload's
    /// `request_id`, so correlation has one source of truth.
    fn check_envelope(&self, request_id: Option<&RequestId>) -> Result<(), ProtocolError> {
        match self {
            Self::System(SystemEvent::Error(payload)) if payload.request_id() != request_id => {
                Err(ProtocolError::MalformedMessage {
                    field: Some(REQUEST_ID_FIELD),
                })
            }
            _ => Ok(()),
        }
    }
}

impl ProtocolEvent for ServerEvent {
    const DIRECTION: Direction = Direction::ServerToClient;

    fn event_type(&self) -> EventType {
        Self::event_type(self)
    }
}

macro_rules! impl_from_family {
    ($target:ident { $($variant:ident($family:ty)),+ $(,)? }) => {
        $(
            impl From<$family> for $target {
                fn from(event: $family) -> Self {
                    Self::$variant(event)
                }
            }
        )+
    };
}

impl_from_family!(ClientEvent {
    Identity(IdentityCommand),
    Session(SessionCommand),
    Chat(ChatCommand),
    Game(GameCommand),
    Transfer(TransferCommand),
});

impl_from_family!(ServerEvent {
    Identity(IdentityEvent),
    Session(SessionEvent),
    Presence(PresenceEvent),
    Chat(ChatEvent),
    Game(GameEvent),
    Transfer(TransferEvent),
    System(SystemEvent),
});
