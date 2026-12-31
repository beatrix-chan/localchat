//! Transfer coordination state, upload authorization bindings, and terminal
//! outcomes.

use super::metadata::DeclaredFile;
use super::policy::TransferPolicy;
use super::request::ValidatedFileRequest;
use crate::protocol::transfer::{
    FileComplete, FileFailed, Sha256Digest, TransferEvent, TransferFailureReason, TransferReference,
};
use crate::protocol::ServerEvent;
use crate::session::{deadline, CleanupAction, Delivery, Recipient};
use crate::{ParticipantId, SessionId, Timestamp, TransferError, TransferId, UploadToken};

/// Why a transfer failed after it was requested.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum TransferFailure {
    /// The upload did not finish within the upload timeout.
    TimedOut,
    /// The upload exceeded the declared or configured maximum size.
    SizeLimitExceeded,
    /// The uploaded byte count differs from the declared size.
    SizeMismatch,
    /// The computed SHA-256 digest differs from the declared digest.
    HashMismatch,
    /// An upload presented a missing, expired, reused, or mismatched token.
    AuthorizationFailed,
    /// The sender or receiver left the session.
    ParticipantLeft,
    /// The session closed, expired, or shut down.
    SessionEnded,
    /// Temporary storage failed on the server.
    StorageFailure,
}

impl TransferFailure {
    /// Returns the reason reported in `file.failed`.
    #[must_use]
    pub const fn reason(self) -> TransferFailureReason {
        match self {
            Self::TimedOut => TransferFailureReason::TimedOut,
            Self::SizeLimitExceeded => TransferFailureReason::SizeLimitExceeded,
            Self::SizeMismatch => TransferFailureReason::SizeMismatch,
            Self::HashMismatch => TransferFailureReason::HashMismatch,
            Self::AuthorizationFailed => TransferFailureReason::AuthorizationFailed,
            Self::ParticipantLeft => TransferFailureReason::ParticipantLeft,
            Self::SessionEnded => TransferFailureReason::SessionEnded,
            Self::StorageFailure => TransferFailureReason::StorageFailure,
        }
    }
}

/// How a transfer ended. Every outcome is terminal.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum TransferOutcome {
    /// The receiver downloaded the verified file. Reached only from
    /// [`TransferStatus::ReadyForDownload`].
    Completed,
    /// The receiver declined the request. Reached only from
    /// [`TransferStatus::Requested`].
    Rejected,
    /// The sender, or a receiver who had accepted, cancelled the transfer.
    Cancelled,
    /// The transfer reached its deadline before completing.
    Expired,
    /// The transfer failed.
    Failed(TransferFailure),
}

/// Where a transfer is in its lifecycle.
///
/// ```text
/// Requested -> Accepted -> UploadAuthorized -> Uploading -> ReadyForDownload -> Ended(Completed)
/// ```
///
/// Every status before `Ended` can end as cancelled, expired, or failed,
/// including on participant departure or session end. Only `Requested` can
/// end as rejected.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum TransferStatus {
    /// The receiver has not answered yet.
    Requested,
    /// The receiver accepted; no upload authorization exists yet.
    Accepted,
    /// The sender holds a one-time upload authorization.
    UploadAuthorized,
    /// The authorized upload is streaming.
    Uploading {
        /// Bytes received so far.
        received_bytes: u64,
    },
    /// The upload passed size and digest checks and awaits download.
    ReadyForDownload {
        /// The digest the server computed, when it computed one.
        sha256: Option<Sha256Digest>,
    },
    /// The transfer ended.
    Ended(TransferOutcome),
}

impl TransferStatus {
    /// Returns whether the transfer has ended.
    #[must_use]
    pub const fn is_terminal(&self) -> bool {
        matches!(self, Self::Ended(_))
    }

    /// Returns whether a transfer in this status can end with `outcome`.
    #[must_use]
    pub const fn permits(&self, outcome: TransferOutcome) -> bool {
        match (self, outcome) {
            (Self::Ended(_), _) => false,
            (Self::Requested, TransferOutcome::Rejected)
            | (Self::ReadyForDownload { .. }, TransferOutcome::Completed)
            | (
                _,
                TransferOutcome::Cancelled | TransferOutcome::Expired | TransferOutcome::Failed(_),
            ) => true,
            (_, TransferOutcome::Rejected | TransferOutcome::Completed) => false,
        }
    }
}

/// The transfer, session, and parties one upload authorization is bound
/// to.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct UploadBinding {
    /// The authorized transfer.
    pub transfer_id: TransferId,
    /// The session the transfer belongs to.
    pub session_id: SessionId,
    /// The only participant allowed to upload.
    pub sender_id: ParticipantId,
    /// The only participant allowed to download.
    pub receiver_id: ParticipantId,
}

/// A one-time, expiring upload authorization.
///
/// The token is held in memory, redacted from formatting, and compared in
/// constant time. Storing a one-way digest instead would need a hash
/// dependency that the core crate does not have.
#[derive(Clone, Debug)]
pub struct UploadAuthorization {
    token: UploadToken,
    binding: UploadBinding,
    expires_at: Timestamp,
    used: bool,
}

impl UploadAuthorization {
    /// Creates an unused authorization for `binding` that expires at
    /// `expires_at`.
    #[must_use]
    pub const fn new(token: UploadToken, binding: UploadBinding, expires_at: Timestamp) -> Self {
        Self {
            token,
            binding,
            expires_at,
            used: false,
        }
    }

    /// Returns what the authorization is bound to.
    #[must_use]
    pub const fn binding(&self) -> &UploadBinding {
        &self.binding
    }

    /// Returns when the authorization expires.
    #[must_use]
    pub const fn expires_at(&self) -> Timestamp {
        self.expires_at
    }

    /// Returns whether an upload already redeemed the authorization.
    #[must_use]
    pub const fn is_used(&self) -> bool {
        self.used
    }

    /// Checks an upload attempt without redeeming the authorization.
    ///
    /// The attempt must present this token and the same binding. A missing
    /// token, a different token, or any differing binding component fails
    /// with [`TransferError::TokenInvalid`] before anything else is
    /// checked, so a wrong token learns nothing about the authorization.
    /// A matching attempt then fails with [`TransferError::TokenUsed`] once
    /// redeemed and with [`TransferError::TokenExpired`] at or after
    /// [`expires_at`](Self::expires_at).
    pub fn verify(
        &self,
        presented: Option<&UploadToken>,
        binding: &UploadBinding,
        now: Timestamp,
    ) -> Result<(), TransferError> {
        let token_matches = presented.is_some_and(|token| self.token.ct_eq(token));
        if !token_matches || self.binding != *binding {
            return Err(TransferError::TokenInvalid);
        }
        if self.used {
            return Err(TransferError::TokenUsed);
        }
        if now >= self.expires_at {
            return Err(TransferError::TokenExpired);
        }
        Ok(())
    }

    /// Verifies an upload attempt and marks the authorization used, so it
    /// authorizes at most one upload. A failed attempt changes nothing.
    pub fn redeem(
        &mut self,
        presented: Option<&UploadToken>,
        binding: &UploadBinding,
        now: Timestamp,
    ) -> Result<(), TransferError> {
        self.verify(presented, binding, now)?;
        self.used = true;
        Ok(())
    }
}

impl PartialEq for UploadAuthorization {
    fn eq(&self, other: &Self) -> bool {
        // Evaluate the token comparison unconditionally.
        let token_equal = self.token.ct_eq(&other.token);
        token_equal
            && self.binding == other.binding
            && self.expires_at == other.expires_at
            && self.used == other.used
    }
}

impl Eq for UploadAuthorization {}

/// Short-lived, in-memory coordination metadata for one proposed transfer.
///
/// The state holds no file bytes and performs no I/O. Terminal transitions
/// return declarative cleanup steps for the server to run.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TransferState {
    pub(crate) id: TransferId,
    pub(crate) session_id: SessionId,
    pub(crate) sender_id: ParticipantId,
    pub(crate) receiver_id: ParticipantId,
    pub(crate) file: DeclaredFile,
    pub(crate) status: TransferStatus,
    pub(crate) upload_authorization: Option<UploadAuthorization>,
    pub(crate) created_at: Timestamp,
    pub(crate) expires_at: Timestamp,
}

impl TransferState {
    /// Records a validated request as a [`TransferStatus::Requested`]
    /// transfer that expires one transfer lifetime after `now`.
    #[must_use]
    pub fn new(
        id: TransferId,
        session_id: SessionId,
        request: ValidatedFileRequest,
        policy: &TransferPolicy,
        now: Timestamp,
    ) -> Self {
        let ValidatedFileRequest {
            sender_id,
            receiver_id,
            file,
        } = request;
        Self {
            id,
            session_id,
            sender_id,
            receiver_id,
            file,
            status: TransferStatus::Requested,
            upload_authorization: None,
            created_at: now,
            expires_at: deadline(now, policy.transfer_lifetime()),
        }
    }

    /// Returns the server-generated transfer identifier.
    #[must_use]
    pub const fn id(&self) -> &TransferId {
        &self.id
    }

    /// Returns the session the transfer belongs to.
    #[must_use]
    pub const fn session_id(&self) -> &SessionId {
        &self.session_id
    }

    /// Returns the sending participant.
    #[must_use]
    pub const fn sender_id(&self) -> &ParticipantId {
        &self.sender_id
    }

    /// Returns the receiving participant.
    #[must_use]
    pub const fn receiver_id(&self) -> &ParticipantId {
        &self.receiver_id
    }

    /// Returns the validated, still untrusted file metadata.
    #[must_use]
    pub const fn file(&self) -> &DeclaredFile {
        &self.file
    }

    /// Returns the lifecycle status.
    #[must_use]
    pub const fn status(&self) -> TransferStatus {
        self.status
    }

    /// Returns the upload authorization, while one exists.
    #[must_use]
    pub const fn upload_authorization(&self) -> Option<&UploadAuthorization> {
        self.upload_authorization.as_ref()
    }

    /// Returns when the transfer was requested.
    #[must_use]
    pub const fn created_at(&self) -> Timestamp {
        self.created_at
    }

    /// Returns when the transfer expires if it has not completed.
    #[must_use]
    pub const fn expires_at(&self) -> Timestamp {
        self.expires_at
    }

    /// Returns whether the transfer has ended.
    #[must_use]
    pub const fn is_terminal(&self) -> bool {
        self.status.is_terminal()
    }

    /// Returns whether `participant_id` is the sender or the receiver.
    #[must_use]
    pub fn is_party(&self, participant_id: &ParticipantId) -> bool {
        self.sender_id == *participant_id || self.receiver_id == *participant_id
    }

    /// Returns the binding an upload authorization for this transfer must
    /// carry.
    #[must_use]
    pub fn upload_binding(&self) -> UploadBinding {
        UploadBinding {
            transfer_id: self.id.clone(),
            session_id: self.session_id.clone(),
            sender_id: self.sender_id.clone(),
            receiver_id: self.receiver_id.clone(),
        }
    }

    /// Ends the transfer with `outcome`.
    ///
    /// Fails with [`TransferError::Unavailable`], changing nothing, when the
    /// current status does not permit `outcome`; see
    /// [`TransferStatus::permits`]. On success the status is
    /// [`TransferStatus::Ended`] and the upload authorization is gone. The
    /// caller removes the state from its session after running the
    /// returned steps.
    pub fn terminate(
        &mut self,
        outcome: TransferOutcome,
    ) -> Result<TransferTermination, TransferError> {
        if !self.status.permits(outcome) {
            return Err(TransferError::Unavailable);
        }
        let event = self.outcome_event(outcome);
        self.status = TransferStatus::Ended(outcome);
        self.upload_authorization = None;
        let notify = |participant_id: &ParticipantId| {
            CleanupAction::notify(Delivery::broadcast(
                Recipient::Participant(participant_id.clone()),
                event.clone(),
            ))
        };
        let steps = vec![
            CleanupAction::RevokeUploadAuthorization {
                transfer_id: self.id.clone(),
            },
            CleanupAction::DeleteTemporaryFile {
                transfer_id: self.id.clone(),
            },
            notify(&self.sender_id),
            notify(&self.receiver_id),
        ];
        Ok(TransferTermination {
            transfer_id: self.id.clone(),
            outcome,
            steps,
        })
    }

    /// Builds the event that reports `outcome` to both parties.
    fn outcome_event(&self, outcome: TransferOutcome) -> ServerEvent {
        let failed = |reason| {
            TransferEvent::Failed(FileFailed {
                transfer_id: self.id.clone(),
                reason,
            })
        };
        let event = match outcome {
            TransferOutcome::Completed => {
                let sha256 = match self.status {
                    TransferStatus::ReadyForDownload { sha256 } => sha256,
                    _ => None,
                };
                TransferEvent::Complete(FileComplete {
                    transfer_id: self.id.clone(),
                    file_name: self.file.file_name.as_str().to_owned(),
                    size_bytes: self.file.size_bytes,
                    sha256,
                })
            }
            TransferOutcome::Expired => TransferEvent::Expired(TransferReference {
                transfer_id: self.id.clone(),
            }),
            TransferOutcome::Rejected => failed(TransferFailureReason::Rejected),
            TransferOutcome::Cancelled => failed(TransferFailureReason::Cancelled),
            TransferOutcome::Failed(failure) => failed(failure.reason()),
        };
        ServerEvent::Transfer(event)
    }
}

/// The result of ending one transfer.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TransferTermination {
    /// The transfer that ended.
    pub transfer_id: TransferId,
    /// How it ended.
    pub outcome: TransferOutcome,
    /// Ordered, idempotent cleanup: revoke the upload authorization, delete
    /// the temporary file, then notify the sender and the receiver with the
    /// outcome event. Run them after releasing the session.
    pub steps: Vec<CleanupAction>,
}
