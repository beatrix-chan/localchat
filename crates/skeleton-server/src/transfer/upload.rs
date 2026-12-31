//! The streaming upload route.
//!
//! `POST /api/sessions/<session>/files/<transfer>/upload` takes the file
//! bytes as the raw request body and the one-time upload token as
//! `Authorization: Bearer <token>`. The `Host` and `Origin` policy of the
//! WebSocket routes applies, and each peer address spends the upload rate
//! limit. Tokens, file names, and file bytes are never logged.
//!
//! | Status | Meaning |
//! | --- | --- |
//! | `202` | The upload passed size and digest checks; the receiver got `file.ready` |
//! | `403` | Refused `Host`, `Origin`, session, transfer, or token |
//! | `404` | File transfer is disabled, or a malformed identifier |
//! | `408` | The upload timeout or transfer deadline passed |
//! | `409` | The transfer ended while uploading |
//! | `413` / `400` | More / fewer bytes than declared |
//! | `422` | The bytes do not match the declared SHA-256 digest |
//! | `429` / `503` | Rate limited / shutting down |
//! | `500` | Temporary storage failed |

use super::store::TransferStore;
use crate::diagnostics::Route;
use crate::registry::Effects;
use crate::state::ServiceState;
use crate::ws::{allow_upgrade, PeerAddress, UpgradeHeaders};
use rocket::data::{Data, ToByteUnit};
use rocket::http::Status;
use rocket::request::{FromRequest, Outcome, Request};
use rocket::State;
use sha2::{Digest, Sha256};
use skeleton_core::protocol::transfer::Sha256Digest;
use skeleton_core::{SessionId, TransferFailure, TransferId, TransferOutcome, UploadToken};
use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};

const CHUNK_BYTES: usize = 64 * 1024;

/// The presented upload token, if the request carries a well-formed one.
pub(crate) struct BearerToken(Option<UploadToken>);

#[rocket::async_trait]
impl<'r> FromRequest<'r> for BearerToken {
    type Error = Infallible;

    async fn from_request(request: &'r Request<'_>) -> Outcome<Self, Self::Error> {
        let token = request
            .headers()
            .get_one("Authorization")
            .and_then(|value| value.strip_prefix("Bearer "))
            .and_then(|value| UploadToken::new(value).ok());
        Outcome::Success(Self(token))
    }
}

/// One redeemed upload. Unless the upload succeeds, dropping it (also when
/// the request is abandoned) fails the transfer and deletes the file.
struct Upload {
    state: ServiceState,
    store: Arc<TransferStore>,
    session_id: SessionId,
    transfer_id: TransferId,
    failure: Option<TransferFailure>,
}

impl Upload {
    /// Marks the stored file verified and sends `file.ready` to the receiver.
    fn deliver(mut self, sha256: Sha256Digest) -> Result<Status, Status> {
        // Close the writer first, so the file is claimable once announced.
        self.store.finish(&self.transfer_id, true);
        let now = self.state.now().map_err(|_| Status::InternalServerError)?;
        let mut verified = false;
        let applied =
            self.state
                .registry()
                .apply(self.state.realm(), &self.session_id, |session| {
                    let ready = session.mark_upload_verified(&self.transfer_id, Some(sha256), now);
                    verified = ready.is_ok();
                    ready.map(Effects::from).unwrap_or_default()
                });
        if let Ok(committed) = applied {
            self.state.finish_transition(committed);
        }
        if !verified {
            // The transfer ended or reached its deadline in the meantime.
            self.failure = Some(TransferFailure::TimedOut);
            return Err(Status::Conflict);
        }
        self.failure = None;
        Ok(Status::Accepted)
    }
}

impl Drop for Upload {
    fn drop(&mut self) {
        self.store.finish(&self.transfer_id, self.failure.is_none());
        let Some(failure) = self.failure else {
            return;
        };
        let realm = self.state.realm();
        let applied = self
            .state
            .registry()
            .apply(realm, &self.session_id, |session| Effects {
                // An already ended transfer needs nothing more.
                cleanup: session
                    .end_transfer(&self.transfer_id, TransferOutcome::Failed(failure))
                    .unwrap_or_default(),
                ..Effects::default()
            });
        if let Ok(committed) = applied {
            self.state.finish_transition(committed);
        }
    }
}

#[rocket::post("/api/sessions/<session>/files/<transfer>/upload", data = "<data>")]
pub(crate) async fn upload(
    session: &str,
    transfer: &str,
    headers: UpgradeHeaders<'_>,
    peer: PeerAddress,
    token: BearerToken,
    data: Data<'_>,
    state: &State<ServiceState>,
) -> Result<Status, Status> {
    let state = state.inner();
    allow_upgrade(state, &headers, Route::Upload)?;
    let store = Arc::clone(state.transfer_store().ok_or(Status::NotFound)?);
    let session_id = SessionId::parse(session).map_err(|_| Status::NotFound)?;
    let transfer_id = TransferId::parse(transfer).map_err(|_| Status::NotFound)?;
    // Graceful shutdown waits for tracked uploads to clean up.
    let _tracked = state.tasks().token();
    if state.is_shutting_down() {
        return Err(Status::ServiceUnavailable);
    }
    state
        .admit_upload(peer.0)
        .map_err(|_| Status::TooManyRequests)?;
    let name = state
        .temporary_file_name()
        .map_err(|_| Status::InternalServerError)?;
    let now = state.now().map_err(|_| Status::InternalServerError)?;

    // Redeem and reserve under one session lock, so no cleanup can run
    // between them.
    let mut redeemed = None;
    // A refused token changes nothing, so it has no effects to run.
    let applied = state
        .registry()
        .apply(state.realm(), &session_id, |session| {
            if session
                .redeem_upload(&transfer_id, token.0.as_ref(), now)
                .is_ok()
            {
                redeemed = session.transfer(&transfer_id).map(|transfer| {
                    let revoked = store.reserve(&session_id, &transfer_id, &name);
                    let size = transfer.file().size_bytes();
                    let declared = transfer.file().sha256().copied();
                    let left = transfer
                        .expires_at()
                        .as_unix_millis()
                        .saturating_sub(now.as_unix_millis());
                    (revoked, size, declared, Duration::from_millis(left))
                });
            }
            Effects::default()
        })
        .map_err(|_| Status::Forbidden)?;
    state.finish_transition(applied);
    let (revoked, size, declared, left) = redeemed.ok_or(Status::Forbidden)?;

    let mut upload = Upload {
        state: state.clone(),
        store: Arc::clone(&store),
        session_id,
        transfer_id: transfer_id.clone(),
        failure: Some(TransferFailure::SizeMismatch),
    };
    let deadline = state.config().limits().upload_timeout().min(left);
    // One byte past the declared size is enough to detect an excess.
    let body = data.open(size.saturating_add(1).bytes());
    let received = async {
        let created = tokio::task::spawn_blocking(move || store.create(&transfer_id)).await;
        let file = match created {
            Ok(Ok(file)) => tokio::fs::File::from_std(file),
            _ => return Err(TransferFailure::StorageFailure),
        };
        receive(body, file, size).await
    };
    let result = tokio::select! {
        biased;
        () = revoked.cancelled() => return Err(Status::Conflict),
        () = state.shutdown_token().cancelled() => Err(TransferFailure::SessionEnded),
        received = tokio::time::timeout(deadline, received) =>
            received.unwrap_or(Err(TransferFailure::TimedOut)),
    };
    let result = result.and_then(|computed| match declared {
        Some(declared) if declared != computed => Err(TransferFailure::HashMismatch),
        _ => Ok(computed),
    });
    upload.failure = match result {
        Ok(computed) => return upload.deliver(computed),
        Err(failure) => Some(failure),
    };
    match upload.failure {
        None => Err(Status::InternalServerError),
        Some(TransferFailure::SizeLimitExceeded) => Err(Status::PayloadTooLarge),
        Some(TransferFailure::SizeMismatch) => Err(Status::BadRequest),
        Some(TransferFailure::TimedOut) => Err(Status::RequestTimeout),
        Some(TransferFailure::SessionEnded) => Err(Status::ServiceUnavailable),
        Some(TransferFailure::HashMismatch) => Err(Status::UnprocessableEntity),
        Some(_) => Err(Status::InternalServerError),
    }
}

/// Copies `body` into `file` in bounded chunks, requiring exactly `size`
/// bytes. `size` was validated against the configured maximum at request
/// time. Returns the SHA-256 digest of the stored bytes.
async fn receive(
    mut body: impl AsyncRead + Unpin,
    mut file: tokio::fs::File,
    size: u64,
) -> Result<Sha256Digest, TransferFailure> {
    let mut hasher = Sha256::new();
    let storage = |_| TransferFailure::StorageFailure;
    let mut chunk = vec![0_u8; CHUNK_BYTES];
    let mut received = 0_u64;
    loop {
        let read = body
            .read(&mut chunk)
            .await
            .map_err(|_| TransferFailure::SizeMismatch)?;
        if read == 0 {
            break;
        }
        received = received.saturating_add(read as u64);
        if received > size {
            return Err(TransferFailure::SizeLimitExceeded);
        }
        hasher.update(&chunk[..read]);
        file.write_all(&chunk[..read]).await.map_err(storage)?;
    }
    file.flush().await.map_err(storage)?;
    if received == size {
        Ok(Sha256Digest::from_bytes(hasher.finalize().into()))
    } else {
        Err(TransferFailure::SizeMismatch)
    }
}
