//! Connection state reported by the application's network layer.

/// The client's connection to a LocalChat server, as shown in the status
/// area.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum ConnectionState {
    /// No server connection exists, such as before the first session.
    #[default]
    Offline,
    /// A connection is being opened.
    Connecting,
    /// The connection is open.
    Connected,
    /// The connection dropped and the client is restoring it.
    Reconnecting,
    /// The connection dropped and is not being restored.
    Disconnected,
}

impl ConnectionState {
    /// Returns the visible label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Offline => "Offline",
            Self::Connecting => "Connecting",
            Self::Connected => "Connected",
            Self::Reconnecting => "Reconnecting",
            Self::Disconnected => "Disconnected",
        }
    }

    /// Returns whether commands can be sent.
    #[must_use]
    pub const fn is_connected(self) -> bool {
        matches!(self, Self::Connected)
    }
}

/// A connection change reported by the application.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum ConnectionEvent {
    /// The application started opening a connection.
    Connecting,
    /// The connection opened.
    Connected,
    /// The connection dropped and the application is reconnecting.
    Reconnecting,
    /// The connection dropped and will not be restored.
    Lost,
    /// The application closed the connection on purpose.
    Closed,
}

impl ConnectionEvent {
    /// Returns the state after this event.
    #[must_use]
    pub const fn state(self) -> ConnectionState {
        match self {
            Self::Connecting => ConnectionState::Connecting,
            Self::Connected => ConnectionState::Connected,
            Self::Reconnecting => ConnectionState::Reconnecting,
            Self::Lost => ConnectionState::Disconnected,
            Self::Closed => ConnectionState::Offline,
        }
    }
}
