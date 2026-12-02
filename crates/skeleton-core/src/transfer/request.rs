//! Validation of `file.request` before any transfer state exists.

use super::metadata::{DeclaredFile, SanitizedFileName, UntrustedContentType};
use super::policy::TransferPolicy;
use crate::protocol::transfer::FileRequest;
use crate::ParticipantId;
use thiserror::Error;

/// Why a `file.request` was refused. No transfer state exists afterwards.
///
/// Converting to [`DomainError`](crate::DomainError) maps these reasons to
/// existing protocol codes:
///
/// | Reason | Code | Field |
/// |---|---|---|
/// | [`TooManyTransfers`](Self::TooManyTransfers), [`FileTooLarge`](Self::FileTooLarge) | `UPLOAD_LIMIT_EXCEEDED` | none |
/// | [`EmptyFileName`](Self::EmptyFileName), [`FileNameTooLong`](Self::FileNameTooLong) | `MALFORMED_MESSAGE` | `file_name` |
/// | [`InvalidContentType`](Self::InvalidContentType) | `MALFORMED_MESSAGE` | `content_type` |
/// | [`ReceiverUnavailable`](Self::ReceiverUnavailable) | `TRANSFER_UNAVAILABLE` | `receiver_id` |
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum FileRequestError {
    /// The sender, the receiver, or the session already takes part in the
    /// most unfinished transfers the policy allows.
    #[error("transfer concurrency limit reached")]
    TooManyTransfers,
    /// Nothing is left of the file name after sanitization.
    #[error("file name is empty after sanitization")]
    EmptyFileName,
    /// The file name exceeds the configured byte limit.
    #[error("file name exceeds the byte limit")]
    FileNameTooLong,
    /// The content type is not a valid `type/subtype` media type.
    #[error("content type is not a valid media type")]
    InvalidContentType,
    /// The declared size exceeds the configured maximum.
    #[error("declared file size exceeds the transfer limit")]
    FileTooLarge,
    /// The receiver is the sender, or is not a connected participant of the
    /// sender's session.
    #[error("receiver is unavailable")]
    ReceiverUnavailable,
}

/// Facts about a proposed transfer that the server authority reads from
/// canonical session state. Nothing here comes from the request.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub struct RequestConditions {
    /// Whether the named receiver is an admitted participant of the sender's
    /// session with a live connection.
    pub receiver_connected: bool,
    /// Unfinished transfers the sender takes part in, as sender or receiver.
    pub sender_active: usize,
    /// Unfinished transfers the receiver takes part in, as sender or
    /// receiver.
    pub receiver_active: usize,
    /// Unfinished transfers in the session.
    pub session_active: usize,
}

/// A `file.request` that passed every check, ready to become transfer
/// state.
///
/// The two parties are distinct. The sender comes from trusted connection
/// state and the receiver is a connected participant of the same session.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct ValidatedFileRequest {
    pub(crate) sender_id: ParticipantId,
    pub(crate) receiver_id: ParticipantId,
    pub(crate) file: DeclaredFile,
}

impl ValidatedFileRequest {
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
}

/// Validates a `file.request` from `sender_id`, the participant bound to
/// the sending connection.
///
/// Checks run in this order and the first failure is returned:
///
/// 1. The sender's and the session's unfinished transfers are below their
///    limits.
/// 2. The file name sanitizes to a non-empty name within the byte limit.
/// 3. The content type is a valid media type.
/// 4. The declared size is at most the configured maximum. A size of zero
///    is allowed.
/// 5. The receiver is not the sender and is a connected participant of the
///    sender's session.
/// 6. The receiver's unfinished transfers are below the limit.
///
/// The optional SHA-256 digest was already checked for format when the
/// request was decoded. Validation creates no state.
pub fn validate_file_request(
    sender_id: &ParticipantId,
    request: &FileRequest,
    conditions: &RequestConditions,
    policy: &TransferPolicy,
) -> Result<ValidatedFileRequest, FileRequestError> {
    let per_participant = policy.max_active_per_participant().get();
    if conditions.sender_active >= per_participant
        || conditions.session_active >= policy.max_active_per_session().get()
    {
        return Err(FileRequestError::TooManyTransfers);
    }
    let file_name = SanitizedFileName::sanitize(&request.file_name, policy.max_file_name_bytes())?;
    let content_type = UntrustedContentType::parse(&request.content_type)?;
    if request.size_bytes > policy.max_file_bytes().get() {
        return Err(FileRequestError::FileTooLarge);
    }
    if request.receiver_id == *sender_id || !conditions.receiver_connected {
        return Err(FileRequestError::ReceiverUnavailable);
    }
    if conditions.receiver_active >= per_participant {
        return Err(FileRequestError::TooManyTransfers);
    }
    Ok(ValidatedFileRequest {
        sender_id: sender_id.clone(),
        receiver_id: request.receiver_id.clone(),
        file: DeclaredFile {
            file_name,
            content_type,
            size_bytes: request.size_bytes,
            sha256: request.sha256,
        },
    })
}
