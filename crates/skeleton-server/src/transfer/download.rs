//! The authorized download route.
//!
//! `POST /api/sessions/<session>/files/<transfer>/download` takes the
//! receiver's current reconnect credential as
//! `Authorization: Bearer <credential>`. It is a `POST` because browsers omit
//! `Origin` on same-origin `GET` requests, which hosted mode refuses. The
//! `Host` and `Origin` policy applies, and each peer address spends a
//! download budget sized like the upload one. Credentials,
//! file names, and file bytes are never logged.
//!
//! Core's `authorize_download` decides whether the file may be served. A
//! refused request changes nothing. Once a download starts, the transfer ends
//! however the response does: completed when every byte was handed to the
//! transport, failed otherwise.
//!
//! | Status | Meaning |
//! | --- | --- |
//! | `200` | The file, as an attachment |
//! | `403` | Refused `Host`, `Origin`, session, transfer, or credential |
//! | `404` | File transfer is disabled, or a malformed identifier |
//! | `409` | The file is already being downloaded or is gone |
//! | `429` / `503` | Rate limited / shutting down |
//! | `500` | Temporary storage failed |

use super::store::TransferStore;
use crate::diagnostics::Route;
use crate::registry::Effects;
use crate::state::ServiceState;
use crate::ws::{allow_upgrade, PeerAddress, UpgradeHeaders};
use rocket::http::{ContentType, Status};
use rocket::request::{FromRequest, Outcome, Request};
use rocket::response::{self, Responder, Response};
use rocket::State;
use skeleton_core::{ReconnectCredential, SessionId, TransferFailure, TransferId, TransferOutcome};
use std::convert::Infallible;
use std::io;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use tokio::io::{AsyncRead, ReadBuf};
use tokio_util::sync::CancellationToken;

/// The presented reconnect credential, if the request carries a well-formed
/// one.
pub(crate) struct BearerCredential(Option<ReconnectCredential>);

#[rocket::async_trait]
impl<'r> FromRequest<'r> for BearerCredential {
    type Error = Infallible;

    async fn from_request(request: &'r Request<'_>) -> Outcome<Self, Self::Error> {
        let credential = request
            .headers()
            .get_one("Authorization")
            .and_then(|value| value.strip_prefix("Bearer "))
            .and_then(|value| ReconnectCredential::new(value).ok());
        Outcome::Success(Self(credential))
    }
}

/// The body of one claimed download. Dropping it, at the end of the response
/// or when the request is abandoned, ends the transfer and deletes the file.
pub(crate) struct DeliveryStream {
    state: ServiceState,
    store: Arc<TransferStore>,
    session_id: SessionId,
    transfer_id: TransferId,
    /// Cancelled when the transfer ends, which stops the stream.
    revoked: CancellationToken,
    file: Option<tokio::fs::File>,
    size: u64,
    sent: u64,
    complete: bool,
    storage_failed: bool,
}

impl DeliveryStream {
    /// A stream for a claimed file of `size` bytes, not yet opened.
    pub(crate) fn new(
        state: ServiceState,
        store: Arc<TransferStore>,
        session_id: SessionId,
        transfer_id: TransferId,
        revoked: CancellationToken,
        size: u64,
    ) -> Self {
        Self {
            state,
            store,
            session_id,
            transfer_id,
            revoked,
            file: None,
            size,
            sent: 0,
            complete: false,
            storage_failed: false,
        }
    }

    /// Opens the claimed file, which must have exactly the declared size.
    pub(crate) async fn open(&mut self, path: std::path::PathBuf) -> io::Result<()> {
        let opened: io::Result<tokio::fs::File> = async {
            let file = tokio::fs::File::open(path).await?;
            if file.metadata().await?.len() == self.size {
                Ok(file)
            } else {
                Err(io::ErrorKind::InvalidData.into())
            }
        }
        .await;
        self.storage_failed = opened.is_err();
        self.file = Some(opened?);
        Ok(())
    }
}

impl AsyncRead for DeliveryStream {
    fn poll_read(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = &mut *self;
        // An error, unlike an early end, tells the client it is truncated.
        if this.revoked.is_cancelled() {
            return Poll::Ready(Err(io::ErrorKind::ConnectionAborted.into()));
        }
        if this.sent >= this.size {
            this.complete = true;
            return Poll::Ready(Ok(()));
        }
        let Some(file) = this.file.as_mut() else {
            return Poll::Ready(Err(io::ErrorKind::NotFound.into()));
        };
        let before = buffer.filled().len();
        let read = std::task::ready!(Pin::new(file).poll_read(context, buffer));
        let count = buffer.filled().len() - before;
        let read = read.and_then(|()| match count {
            0 if buffer.remaining() > 0 => Err(io::ErrorKind::UnexpectedEof.into()),
            _ => Ok(()),
        });
        this.storage_failed = read.is_err();
        this.sent = this.sent.saturating_add(count as u64);
        this.complete = this.sent >= this.size;
        Poll::Ready(read)
    }
}

impl Drop for DeliveryStream {
    fn drop(&mut self) {
        // Close the file before deleting it.
        self.file = None;
        let outcome = if self.complete {
            TransferOutcome::Completed
        } else if self.storage_failed {
            TransferOutcome::Failed(TransferFailure::StorageFailure)
        } else {
            TransferOutcome::Failed(TransferFailure::SizeMismatch)
        };
        let applied =
            self.state
                .registry()
                .apply(self.state.realm(), &self.session_id, |session| Effects {
                    // An already ended transfer needs nothing more.
                    cleanup: session
                        .end_transfer(&self.transfer_id, outcome)
                        .unwrap_or_default(),
                    ..Effects::default()
                });
        if let Ok(committed) = applied {
            self.state.finish_transition(committed);
        }
        self.store.delete(&self.transfer_id);
    }
}

/// An attachment response under a sanitized display name.
pub(crate) struct FileDownload {
    pub(crate) name: String,
    pub(crate) body: DeliveryStream,
}

impl<'r> Responder<'r, 'static> for FileDownload {
    fn respond_to(self, _: &'r Request<'_>) -> response::Result<'static> {
        Response::build()
            .header(ContentType::Binary)
            .raw_header("Content-Disposition", content_disposition(&self.name))
            .raw_header("X-Content-Type-Options", "nosniff")
            .raw_header("Cache-Control", "no-store")
            .streamed_body(self.body)
            .ok()
    }
}

/// `attachment` with an ASCII fallback name and the exact name in RFC 8187
/// `filename*` form, so no name can add a parameter or header.
pub(crate) fn content_disposition(name: &str) -> String {
    let fallback: String = name
        .chars()
        .map(|c| match c {
            c if c.is_ascii_alphanumeric() || " .-_".contains(c) => c,
            _ => '_',
        })
        .collect();
    let encoded: String = name
        .bytes()
        .map(|byte| {
            if byte.is_ascii_alphanumeric() || b".-_".contains(&byte) {
                char::from(byte).to_string()
            } else {
                format!("%{byte:02X}")
            }
        })
        .collect();
    format!("attachment; filename=\"{fallback}\"; filename*=UTF-8''{encoded}")
}

#[rocket::post("/api/sessions/<session>/files/<transfer>/download")]
pub(crate) async fn download(
    session: &str,
    transfer: &str,
    headers: UpgradeHeaders<'_>,
    peer: PeerAddress,
    credential: BearerCredential,
    state: &State<ServiceState>,
) -> Result<FileDownload, Status> {
    let state = state.inner();
    allow_upgrade(state, &headers, Route::Download)?;
    let store = Arc::clone(state.transfer_store().ok_or(Status::NotFound)?);
    let session_id = SessionId::parse(session).map_err(|_| Status::NotFound)?;
    let transfer_id = TransferId::parse(transfer).map_err(|_| Status::NotFound)?;
    if state.is_shutting_down() {
        return Err(Status::ServiceUnavailable);
    }
    state
        .admit_download(peer.0)
        .map_err(|_| Status::TooManyRequests)?;
    let credential = credential.0.ok_or(Status::Forbidden)?;
    let now = state.now().map_err(|_| Status::InternalServerError)?;

    // Authorize and claim under one session lock, so no cleanup can run
    // between them.
    let (name, size, claimed) = state
        .registry()
        .inspect(state.realm(), &session_id, |session| {
            let receiver = session.participant_for_credential(&credential)?;
            let file = session
                .authorize_download(&receiver, &transfer_id, now)
                .ok()?
                .file();
            // A declared digest cannot be verified yet, so never deliver it.
            if file.sha256().is_some() {
                return None;
            }
            let name = file.file_name().as_str().to_owned();
            Some((name, file.size_bytes(), store.claim(&transfer_id)))
        })
        .ok()
        .flatten()
        .ok_or(Status::Forbidden)?;
    let (path, revoked) = claimed.ok_or(Status::Conflict)?;

    let mut body =
        DeliveryStream::new(state.clone(), store, session_id, transfer_id, revoked, size);
    body.open(path)
        .await
        .map_err(|_| Status::InternalServerError)?;
    Ok(FileDownload { name, body })
}
