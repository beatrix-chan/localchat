//! The WebSocket client connection to a LocalChat TUI server.
//!
//! [`Connection::open`] starts one Tokio task per connection. The task
//! connects, writes the text messages it is given in order, decodes every
//! text message it receives with the Core codec, and reports each step as a
//! [`NetMessage`]. Each connection carries a generation number, so the
//! application can ignore reports from a connection it already replaced.
//!
//! Nothing here logs. Frames can contain PINs, reconnect credentials, and
//! message bodies.

use futures_util::{SinkExt, StreamExt};
use skeleton_core::{DecodeError, JsonCodec, ProtocolCodec, ServerDecodeOutcome};
use std::num::NonZeroUsize;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::{Error as WsError, Message};

/// The largest server message the client accepts, in bytes.
///
/// A joining participant receives the whole chat history in one
/// `chat.history` message. With the local defaults of 200 messages of up to
/// 4096 bytes each, worst-case JSON escaping stays below 5 MiB, so 8 MiB
/// leaves headroom while still bounding memory.
pub const MAX_INBOUND_MESSAGE_BYTES: usize = 8 * 1024 * 1024;

/// How long opening a connection may take.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// How long closing a connection may take before its task is stopped.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(2);

const INBOUND_LIMIT: NonZeroUsize = match NonZeroUsize::new(MAX_INBOUND_MESSAGE_BYTES) {
    Some(limit) => limit,
    None => NonZeroUsize::MIN,
};

/// Returns the codec the client decodes server messages with.
#[must_use]
pub const fn client_codec() -> JsonCodec {
    JsonCodec::new(INBOUND_LIMIT)
}

/// Why a connection could not be opened.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum ConnectFailure {
    /// The host did not answer within [`CONNECT_TIMEOUT`].
    TimedOut,
    /// The host refused the connection or could not be reached.
    Unreachable,
    /// The host answered, but not as a LocalChat WebSocket server.
    NotLocalChat,
}

/// One step of a connection's life.
#[derive(Debug)]
pub enum NetEvent {
    /// The connection is open.
    Opened,
    /// One decoded server message.
    Frame(Box<Result<ServerDecodeOutcome, DecodeError>>),
    /// The connection could not be opened.
    Failed(ConnectFailure),
    /// The open connection dropped.
    Lost,
    /// The connection closed because the application asked it to.
    Closed,
}

/// A [`NetEvent`] from the connection with `generation`.
#[derive(Debug)]
pub struct NetMessage {
    /// The connection the event belongs to.
    pub generation: u64,
    /// What happened.
    pub event: NetEvent,
}

enum Outgoing {
    Text(String),
    Close,
}

/// A running client connection.
#[derive(Debug)]
pub struct Connection {
    generation: u64,
    outgoing: mpsc::UnboundedSender<Outgoing>,
    task: JoinHandle<()>,
}

impl Connection {
    /// Starts connecting to `url` and reports to `events`.
    #[must_use]
    pub fn open(generation: u64, url: String, events: mpsc::UnboundedSender<NetMessage>) -> Self {
        let (outgoing, commands) = mpsc::unbounded_channel();
        let task = tokio::spawn(run(generation, url, commands, events));
        Self {
            generation,
            outgoing,
            task,
        }
    }

    /// Returns the connection's generation.
    #[must_use]
    pub const fn generation(&self) -> u64 {
        self.generation
    }

    /// Queues one text message. Returns `false` once the connection ended.
    /// Messages queued before the connection opens are sent when it opens.
    #[must_use]
    pub fn send(&self, text: String) -> bool {
        self.outgoing.send(Outgoing::Text(text)).is_ok()
    }

    /// Sends every queued message, closes the connection, and waits a short
    /// time for that to finish.
    pub async fn close(mut self) {
        let _ = self.outgoing.send(Outgoing::Close);
        // Dropping `self` afterwards stops the task if it is still running.
        let _ = tokio::time::timeout(CLOSE_TIMEOUT, &mut self.task).await;
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        // A connection dropped without `close` must not keep running.
        // Aborting a finished task has no effect.
        self.task.abort();
    }
}

async fn run(
    generation: u64,
    url: String,
    mut commands: mpsc::UnboundedReceiver<Outgoing>,
    events: mpsc::UnboundedSender<NetMessage>,
) {
    let report = |event| {
        let _ = events.send(NetMessage { generation, event });
    };
    let config = WebSocketConfig::default()
        .max_message_size(Some(MAX_INBOUND_MESSAGE_BYTES))
        .max_frame_size(Some(MAX_INBOUND_MESSAGE_BYTES));
    let connect = tokio_tungstenite::connect_async_with_config(url.as_str(), Some(config), true);
    let mut socket = match tokio::time::timeout(CONNECT_TIMEOUT, connect).await {
        Err(_) => return report(NetEvent::Failed(ConnectFailure::TimedOut)),
        Ok(Err(error)) => return report(NetEvent::Failed(classify(&error))),
        Ok(Ok((socket, _response))) => socket,
    };
    report(NetEvent::Opened);
    let codec = client_codec();
    loop {
        tokio::select! {
            command = commands.recv() => match command {
                Some(Outgoing::Text(text)) => {
                    if socket.send(Message::text(text)).await.is_err() {
                        return report(NetEvent::Lost);
                    }
                }
                Some(Outgoing::Close) | None => {
                    let _ = tokio::time::timeout(CLOSE_TIMEOUT, socket.close(None)).await;
                    return report(NetEvent::Closed);
                }
            },
            message = socket.next() => match message {
                Some(Ok(Message::Text(text))) => {
                    let decoded = codec.decode_server(text.as_bytes());
                    report(NetEvent::Frame(Box::new(decoded)));
                }
                // The protocol uses text messages only; the WebSocket layer
                // answers pings itself.
                Some(Ok(Message::Binary(_) | Message::Ping(_) | Message::Pong(_) | Message::Frame(_))) => {}
                Some(Ok(Message::Close(_)) | Err(_)) | None => return report(NetEvent::Lost),
            },
        }
    }
}

/// Maps a handshake failure to what the user can act on.
fn classify(error: &WsError) -> ConnectFailure {
    match error {
        WsError::Io(_) | WsError::ConnectionClosed | WsError::AlreadyClosed => {
            ConnectFailure::Unreachable
        }
        _ => ConnectFailure::NotLocalChat,
    }
}

#[cfg(test)]
mod tests {
    use super::{client_codec, MAX_INBOUND_MESSAGE_BYTES};
    use skeleton_core::Realm;
    use skeleton_server::config::{ENVELOPE_OVERHEAD_BYTES, JSON_ESCAPE_EXPANSION};
    use skeleton_server::ValidatedConfig;
    use std::error::Error;

    #[test]
    fn a_full_default_history_fits_in_one_inbound_message() -> Result<(), Box<dyn Error>> {
        let config = ValidatedConfig::from_lookup(Realm::LocalNetwork, &|_| None)?;
        let chat = config.limits().command_policies().chat;
        let per_message =
            chat.max_message_bytes().get() * JSON_ESCAPE_EXPANSION + ENVELOPE_OVERHEAD_BYTES;
        let history = chat.history_capacity().get() * per_message + ENVELOPE_OVERHEAD_BYTES;
        assert!(history <= MAX_INBOUND_MESSAGE_BYTES, "{history}");
        assert_eq!(
            client_codec().max_frame_bytes().get(),
            MAX_INBOUND_MESSAGE_BYTES
        );
        Ok(())
    }
}
