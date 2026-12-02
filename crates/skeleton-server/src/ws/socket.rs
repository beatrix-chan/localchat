//! The async driver that connects a [`Connection`] to its WebSocket.
//!
//! One task serves each connection. Its reader side waits for client frames
//! and its writer side for session updates, and both stop when the server's
//! shutdown token is cancelled. Frames are handled synchronously by
//! [`Connection`], and every resulting envelope is written before the next
//! frame or update is read, so responses keep their order. Writes are
//! abandoned as soon as shutdown begins.
//!
//! On shutdown the writer sends `server.shutdown` and a close frame within
//! the configured shutdown timeout. From the moment the loop sees the
//! cancelled token it never reads the session subscription again, so the
//! shutdown notices that session close plans queue afterwards are never
//! written and each connection sends `server.shutdown` once. However the
//! connection ends, its disconnection is then reported to the registry so
//! reconnect grace periods start.

use super::connection::{shutdown_notice, Connection, RouteScope};
use crate::diagnostics::{self, ConnectionEnd};
use crate::state::{Admission, ServiceState};
use rocket::futures::{SinkExt, StreamExt};
use rocket_ws::frame::{CloseCode, CloseFrame};
use rocket_ws::result::Error as WsError;
use rocket_ws::stream::DuplexStream;
use rocket_ws::{Message, Utf8Bytes};
use skeleton_core::{
    DomainError, ErrorCode, JsonCodec, ProtocolCodec, ProtocolError, Realm, ServerEnvelope,
};
use std::time::Duration;
use tokio_util::sync::CancellationToken;

/// What one read from the socket means for the connection.
#[derive(Debug)]
pub(super) enum Inbound {
    /// A text frame to decode.
    Text(Utf8Bytes),
    /// A binary frame, which the protocol does not use.
    Binary,
    /// A ping, pong, or raw frame. The WebSocket layer answers pings.
    Control,
    /// A message over the configured size limit.
    TooLarge,
    /// The peer closed the connection.
    Closed,
    /// The transport failed.
    Failed,
}

/// Why a connection loop ended.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Exit {
    Shutdown,
    TooLarge,
    Closed,
    Failed,
}

impl Exit {
    /// Returns how the connection ended, for diagnostics.
    const fn end(self) -> ConnectionEnd {
        match self {
            Self::Shutdown => ConnectionEnd::Shutdown,
            Self::TooLarge => ConnectionEnd::MessageTooLarge,
            Self::Closed => ConnectionEnd::PeerClosed,
            Self::Failed => ConnectionEnd::TransportFailed,
        }
    }
}

/// One event the connection loop reacts to.
enum Step {
    Shutdown,
    Inbound(Inbound),
    Update(Result<crate::registry::ConnectionUpdate, crate::registry::SubscriptionError>),
}

/// Classifies one read from the socket.
pub(super) fn inbound(message: Option<Result<Message, WsError>>) -> Inbound {
    match message {
        Some(Ok(Message::Text(text))) => Inbound::Text(text),
        Some(Ok(Message::Binary(_))) => Inbound::Binary,
        Some(Ok(Message::Ping(_) | Message::Pong(_) | Message::Frame(_))) => Inbound::Control,
        Some(Err(WsError::Capacity(_))) => Inbound::TooLarge,
        None
        | Some(Ok(Message::Close(_)))
        | Some(Err(WsError::ConnectionClosed | WsError::AlreadyClosed)) => Inbound::Closed,
        Some(Err(_)) => Inbound::Failed,
    }
}

/// Encodes one envelope as a text message. Returns `None`, and drops the
/// envelope, only if Core produced an envelope it cannot encode.
pub(super) fn encode(
    codec: &JsonCodec,
    realm: Realm,
    envelope: &ServerEnvelope,
) -> Option<Message> {
    let text = codec
        .encode_server(envelope)
        .ok()
        .and_then(|bytes| String::from_utf8(bytes).ok());
    if text.is_none() {
        diagnostics::encode_failed(realm, envelope.event_type());
    }
    text.map(Message::text)
}

/// Returns the close code for refusing a connection with `error`.
pub(super) fn refusal_close_code(error: &DomainError) -> CloseCode {
    match error.code() {
        ErrorCode::RateLimited | ErrorCode::CapacityExceeded => CloseCode::Again,
        _ => CloseCode::Error,
    }
}

/// Serves one admitted connection until it ends.
pub(super) async fn serve(
    service: ServiceState,
    admission: Admission,
    route: RouteScope,
    mut stream: DuplexStream,
) {
    let shutdown = service.shutdown_token().clone();
    let bound = service.config().limits().shutdown_timeout();
    let (codec, realm) = (service.codec(), service.realm());
    let mut connection = Connection::new(service.clone(), admission, route);
    let exit = drive(&mut connection, &mut stream, codec, realm, &shutdown).await;
    let closed_in_time = match exit {
        Exit::Shutdown => {
            let notice = connection.shutdown_notice();
            let message = notice.and_then(|notice| encode(codec, realm, &notice));
            close(&mut stream, message, CloseCode::Away, bound).await
        }
        Exit::TooLarge => {
            let error = DomainError::from(ProtocolError::MessageTooLarge);
            let notice = connection.error(error.to_payload(None));
            let message = encode(codec, realm, &notice);
            close(&mut stream, message, CloseCode::Size, bound).await
        }
        Exit::Closed => {
            // Reading a close frame queued the reply; deliver it.
            tokio::time::timeout(bound, stream.flush()).await.is_ok()
        }
        Exit::Failed => true,
    };
    connection.close(exit.end(), !closed_in_time);
}

/// Turns away a connection that arrived after graceful shutdown began:
/// sends `server.shutdown` and closes with "going away" within the shutdown
/// timeout. The connection was never admitted, so it has no identifier and
/// spent no budget.
pub(super) async fn decline(service: &ServiceState, mut stream: DuplexStream) {
    let realm = service.realm();
    let message = shutdown_notice(None).and_then(|notice| encode(service.codec(), realm, &notice));
    let bound = service.config().limits().shutdown_timeout();
    let closed_in_time = close(&mut stream, message, CloseCode::Away, bound).await;
    diagnostics::connection_declined(realm, !closed_in_time);
}

/// Refuses a connection that was not admitted: sends one typed error and
/// closes within the shutdown timeout.
pub(super) async fn refuse(service: &ServiceState, error: &DomainError, mut stream: DuplexStream) {
    let realm = service.realm();
    let notice = ServerEnvelope::error(None, error.to_payload(None));
    let message = encode(service.codec(), realm, &notice);
    let bound = service.config().limits().shutdown_timeout();
    let closed_in_time = close(&mut stream, message, refusal_close_code(error), bound).await;
    diagnostics::connection_refused(realm, error, !closed_in_time);
}

/// Runs the reader and writer sides until the connection ends.
async fn drive(
    connection: &mut Connection,
    stream: &mut DuplexStream,
    codec: &JsonCodec,
    realm: Realm,
    shutdown: &CancellationToken,
) -> Exit {
    loop {
        let step = tokio::select! {
            biased;
            () = shutdown.cancelled() => Step::Shutdown,
            message = stream.next() => Step::Inbound(inbound(message)),
            update = connection.next_update(), if connection.is_subscribed() => Step::Update(update),
        };
        let outbound = match step {
            Step::Shutdown => return Exit::Shutdown,
            Step::Inbound(Inbound::Text(text)) => connection.handle_frame(text.as_bytes()),
            Step::Inbound(Inbound::Binary) => connection.handle_binary_frame(),
            Step::Inbound(Inbound::Control) => continue,
            Step::Inbound(Inbound::TooLarge) => return Exit::TooLarge,
            Step::Inbound(Inbound::Closed) => return Exit::Closed,
            Step::Inbound(Inbound::Failed) => return Exit::Failed,
            Step::Update(update) => connection.handle_update(update),
        };
        if let Err(exit) = send_all(stream, codec, realm, outbound, shutdown).await {
            return exit;
        }
    }
}

/// Writes `outbound` in order, giving up as soon as shutdown begins.
async fn send_all(
    stream: &mut DuplexStream,
    codec: &JsonCodec,
    realm: Realm,
    outbound: Vec<ServerEnvelope>,
    shutdown: &CancellationToken,
) -> Result<(), Exit> {
    for envelope in outbound {
        let Some(message) = encode(codec, realm, &envelope) else {
            continue;
        };
        tokio::select! {
            biased;
            () = shutdown.cancelled() => return Err(Exit::Shutdown),
            sent = stream.send(message) => {
                if sent.is_err() {
                    return Err(Exit::Failed);
                }
            }
        }
    }
    Ok(())
}

/// Sends `notice` if there is one, then a close frame with `code`, giving up
/// after `bound`. Returns whether it finished within `bound`.
async fn close(
    stream: &mut DuplexStream,
    notice: Option<Message>,
    code: CloseCode,
    bound: Duration,
) -> bool {
    let closing = async {
        if let Some(message) = notice {
            if stream.send(message).await.is_err() {
                return;
            }
        }
        let frame = CloseFrame {
            code,
            reason: Utf8Bytes::default(),
        };
        let _ = stream.close(Some(frame)).await;
    };
    tokio::time::timeout(bound, closing).await.is_ok()
}
