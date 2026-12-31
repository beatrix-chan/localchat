//! Transfer family: the complete consent-based file-transfer contract.
//!
//! These types exist even when the file-transfer capability is disabled, so
//! every product decodes transfer commands the same way and the server can
//! answer them with `FEATURE_UNAVAILABLE`. File names, content types, and
//! sizes are untrusted metadata; file bytes never travel in protocol events.

use super::catalog::EventType;
use super::wire;
use crate::{ParticipantId, Timestamp, TransferId, UploadToken};
use serde::{de, Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;
use std::fmt;
use thiserror::Error;

const SHA256_BYTES: usize = 32;
const HEX: &[u8; 16] = b"0123456789abcdef";

/// Largest byte length of a server-issued upload or download path.
pub const MAX_RELATIVE_URL_PATH_BYTES: usize = 512;

/// A SHA-256 digest, written on the wire as 64 lowercase hexadecimal digits.
#[derive(Clone, Copy, Eq, Hash, PartialEq)]
pub struct Sha256Digest([u8; SHA256_BYTES]);

impl Sha256Digest {
    /// Wraps raw digest bytes.
    #[must_use]
    pub const fn from_bytes(bytes: [u8; SHA256_BYTES]) -> Self {
        Self(bytes)
    }

    /// Returns the raw digest bytes.
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; SHA256_BYTES] {
        &self.0
    }

    /// Parses exactly 64 lowercase hexadecimal digits.
    pub fn parse_hex(value: &str) -> Result<Self, InvalidSha256Digest> {
        fn nibble(byte: u8) -> Option<u8> {
            match byte {
                b'0'..=b'9' => Some(byte - b'0'),
                b'a'..=b'f' => Some(byte - b'a' + 10),
                _ => None,
            }
        }

        let encoded = value.as_bytes();
        if encoded.len() != SHA256_BYTES * 2 {
            return Err(InvalidSha256Digest);
        }
        let mut bytes = [0_u8; SHA256_BYTES];
        let (pairs, _) = encoded.as_chunks::<2>();
        for (byte, [high, low]) in bytes.iter_mut().zip(pairs) {
            let high = nibble(*high).ok_or(InvalidSha256Digest)?;
            let low = nibble(*low).ok_or(InvalidSha256Digest)?;
            *byte = (high << 4) | low;
        }
        Ok(Self(bytes))
    }

    /// Returns the 64-digit lowercase hexadecimal form.
    #[must_use]
    pub fn to_hex(&self) -> String {
        let mut encoded = String::with_capacity(SHA256_BYTES * 2);
        for byte in self.0 {
            encoded.push(char::from(HEX[usize::from(byte >> 4)]));
            encoded.push(char::from(HEX[usize::from(byte & 0x0f)]));
        }
        encoded
    }
}

impl fmt::Display for Sha256Digest {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.to_hex())
    }
}

impl fmt::Debug for Sha256Digest {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_tuple("Sha256Digest")
            .field(&self.to_hex())
            .finish()
    }
}

impl Serialize for Sha256Digest {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_hex())
    }
}

impl<'de> Deserialize<'de> for Sha256Digest {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = String::deserialize(deserializer)?;
        Self::parse_hex(&value).map_err(de::Error::custom)
    }
}

/// A value that is not 64 lowercase hexadecimal digits.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
#[error("SHA-256 digest must be 64 lowercase hexadecimal digits")]
pub struct InvalidSha256Digest;

/// A server-issued, origin-relative URL path for an upload or download.
///
/// Paths start with a single `/`, contain at most
/// [`MAX_RELATIVE_URL_PATH_BYTES`] bytes, and use only ASCII letters, digits,
/// `-`, `.`, `_`, `~`, and `/`. Clients resolve them against the page or
/// server origin, never against another host.
#[derive(Clone, Eq, Hash, PartialEq)]
pub struct RelativeUrlPath(String);

impl RelativeUrlPath {
    /// Validates an origin-relative path.
    pub fn parse(value: impl Into<String>) -> Result<Self, InvalidRelativeUrlPath> {
        let value = value.into();
        let bytes = value.as_bytes();
        let valid = bytes.len() <= MAX_RELATIVE_URL_PATH_BYTES
            && bytes.first() == Some(&b'/')
            && bytes.get(1) != Some(&b'/')
            && bytes.iter().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~' | b'/')
            });
        if valid {
            Ok(Self(value))
        } else {
            Err(InvalidRelativeUrlPath)
        }
    }

    /// Returns the path.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for RelativeUrlPath {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl fmt::Debug for RelativeUrlPath {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_tuple("RelativeUrlPath")
            .field(&self.as_str())
            .finish()
    }
}

impl Serialize for RelativeUrlPath {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for RelativeUrlPath {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = String::deserialize(deserializer)?;
        Self::parse(value).map_err(de::Error::custom)
    }
}

/// A value that is not a valid origin-relative URL path.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
#[error(
    "URL path must start with a single `/` and contain at most {max} bytes of ASCII letters, digits, `-`, `.`, `_`, `~`, or `/`",
    max = MAX_RELATIVE_URL_PATH_BYTES
)]
pub struct InvalidRelativeUrlPath;

/// Why a file transfer ended without delivery.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TransferFailureReason {
    /// The receiver rejected the request.
    Rejected,
    /// The sender, or a receiver who had accepted, cancelled the transfer.
    Cancelled,
    /// The upload did not finish within the upload timeout.
    TimedOut,
    /// The upload exceeded the declared or configured maximum size.
    SizeLimitExceeded,
    /// The uploaded byte count differs from the declared size.
    SizeMismatch,
    /// The computed SHA-256 digest differs from the declared digest.
    HashMismatch,
    /// The upload token was missing, expired, reused, or mismatched.
    AuthorizationFailed,
    /// The sender or receiver left the session.
    ParticipantLeft,
    /// The session closed or expired.
    SessionEnded,
    /// Temporary storage failed on the server.
    StorageFailure,
}

/// `file.request`: asks the receiver for consent to send one file.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct FileRequest {
    /// The intended receiver.
    pub receiver_id: ParticipantId,
    /// The sender-declared file name. Untrusted; the server sanitizes it.
    pub file_name: String,
    /// The sender-declared content type. Untrusted.
    pub content_type: String,
    /// The sender-declared size in bytes. Untrusted until upload completes.
    pub size_bytes: u64,
    /// The sender-declared SHA-256 digest, verified after upload.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<Sha256Digest>,
}

/// A reference to one transfer. Used by `file.accept`, `file.reject`,
/// `file.cancel`, and `file.expired`.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct TransferReference {
    /// The referenced transfer.
    pub transfer_id: TransferId,
}

/// `file.requested`: the sender's request was accepted for consent.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct FileRequested {
    /// The server-generated transfer identifier.
    pub transfer_id: TransferId,
    /// The intended receiver.
    pub receiver_id: ParticipantId,
    /// When the request expires without an answer.
    pub expires_at: Timestamp,
}

/// `file.request_received`: asks the receiver to accept or reject a file.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct FileRequestReceived {
    /// The server-generated transfer identifier.
    pub transfer_id: TransferId,
    /// The sending participant.
    pub sender_id: ParticipantId,
    /// The server-sanitized file name.
    pub file_name: String,
    /// The sender-declared content type. Untrusted.
    pub content_type: String,
    /// The sender-declared size in bytes.
    pub size_bytes: u64,
    /// The sender-declared SHA-256 digest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<Sha256Digest>,
    /// When the request expires without an answer.
    pub expires_at: Timestamp,
}

/// `file.authorized`: gives the sender a one-time upload authorization.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct FileAuthorized {
    /// The authorized transfer.
    pub transfer_id: TransferId,
    /// The origin-relative HTTP upload path.
    pub upload_url: RelativeUrlPath,
    /// The one-time upload token.
    #[serde(with = "wire::upload_token")]
    pub upload_token: UploadToken,
    /// When the authorization expires.
    pub expires_at: Timestamp,
}

/// `file.progress`: upload or download progress.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct FileProgress {
    /// The transfer in progress.
    pub transfer_id: TransferId,
    /// Bytes transferred so far.
    pub transferred_bytes: u64,
    /// The declared total size in bytes.
    pub total_bytes: u64,
}

/// `file.ready`: tells the receiver the verified file can be downloaded.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct FileReady {
    /// The verified transfer.
    pub transfer_id: TransferId,
    /// The origin-relative HTTP download path.
    pub download_url: RelativeUrlPath,
    /// The server-sanitized file name.
    pub file_name: String,
    /// The sender-declared content type. Untrusted.
    pub content_type: String,
    /// The received size in bytes.
    pub size_bytes: u64,
    /// The computed SHA-256 digest, when the server computed one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<Sha256Digest>,
}

/// `file.complete`: the receiver downloaded the verified file.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct FileComplete {
    /// The completed transfer.
    pub transfer_id: TransferId,
    /// The server-sanitized file name.
    pub file_name: String,
    /// The delivered size in bytes.
    pub size_bytes: u64,
    /// The verified SHA-256 digest, when the server computed one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<Sha256Digest>,
}

/// `file.failed`: the transfer ended without delivery.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct FileFailed {
    /// The failed transfer.
    pub transfer_id: TransferId,
    /// Why the transfer ended.
    pub reason: TransferFailureReason,
}

/// Transfer commands. Serializes as the payload object only.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(untagged)]
pub enum TransferCommand {
    /// `file.request`
    Request(FileRequest),
    /// `file.accept`
    Accept(TransferReference),
    /// `file.reject`
    Reject(TransferReference),
    /// `file.cancel`
    Cancel(TransferReference),
}

impl TransferCommand {
    /// Returns the event type.
    #[must_use]
    pub const fn event_type(&self) -> EventType {
        match self {
            Self::Request(_) => EventType::FileRequest,
            Self::Accept(_) => EventType::FileAccept,
            Self::Reject(_) => EventType::FileReject,
            Self::Cancel(_) => EventType::FileCancel,
        }
    }

    pub(crate) fn decode(
        event_type: EventType,
        payload: Value,
    ) -> Option<Result<Self, serde_json::Error>> {
        Some(match event_type {
            EventType::FileRequest => serde_json::from_value(payload).map(Self::Request),
            EventType::FileAccept => serde_json::from_value(payload).map(Self::Accept),
            EventType::FileReject => serde_json::from_value(payload).map(Self::Reject),
            EventType::FileCancel => serde_json::from_value(payload).map(Self::Cancel),
            _ => return None,
        })
    }
}

/// Transfer responses and broadcasts. Serializes as the payload object only.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(untagged)]
pub enum TransferEvent {
    /// `file.requested`
    Requested(FileRequested),
    /// `file.request_received`
    RequestReceived(FileRequestReceived),
    /// `file.authorized`
    Authorized(FileAuthorized),
    /// `file.progress`
    Progress(FileProgress),
    /// `file.ready`
    Ready(FileReady),
    /// `file.complete`
    Complete(FileComplete),
    /// `file.failed`
    Failed(FileFailed),
    /// `file.expired`
    Expired(TransferReference),
}

impl TransferEvent {
    /// Returns the event type.
    #[must_use]
    pub const fn event_type(&self) -> EventType {
        match self {
            Self::Requested(_) => EventType::FileRequested,
            Self::RequestReceived(_) => EventType::FileRequestReceived,
            Self::Authorized(_) => EventType::FileAuthorized,
            Self::Progress(_) => EventType::FileProgress,
            Self::Ready(_) => EventType::FileReady,
            Self::Complete(_) => EventType::FileComplete,
            Self::Failed(_) => EventType::FileFailed,
            Self::Expired(_) => EventType::FileExpired,
        }
    }

    pub(crate) fn decode(
        event_type: EventType,
        payload: Value,
    ) -> Option<Result<Self, serde_json::Error>> {
        Some(match event_type {
            EventType::FileRequested => serde_json::from_value(payload).map(Self::Requested),
            EventType::FileRequestReceived => {
                serde_json::from_value(payload).map(Self::RequestReceived)
            }
            EventType::FileAuthorized => serde_json::from_value(payload).map(Self::Authorized),
            EventType::FileProgress => serde_json::from_value(payload).map(Self::Progress),
            EventType::FileReady => serde_json::from_value(payload).map(Self::Ready),
            EventType::FileComplete => serde_json::from_value(payload).map(Self::Complete),
            EventType::FileFailed => serde_json::from_value(payload).map(Self::Failed),
            EventType::FileExpired => serde_json::from_value(payload).map(Self::Expired),
            _ => return None,
        })
    }
}

impl PartialEq for FileAuthorized {
    fn eq(&self, other: &Self) -> bool {
        let Self {
            transfer_id,
            upload_url,
            upload_token,
            expires_at,
        } = self;
        let Self {
            transfer_id: other_transfer_id,
            upload_url: other_upload_url,
            upload_token: other_upload_token,
            expires_at: other_expires_at,
        } = other;
        let token_equal = upload_token.ct_eq(other_upload_token);
        transfer_id == other_transfer_id
            && upload_url == other_upload_url
            && expires_at == other_expires_at
            && token_equal
    }
}

impl Eq for FileAuthorized {}

#[cfg(test)]
mod tests {
    use super::{RelativeUrlPath, Sha256Digest, MAX_RELATIVE_URL_PATH_BYTES};

    const EMPTY_SHA256: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

    #[test]
    fn sha256_digests_use_canonical_lowercase_hex() -> Result<(), Box<dyn std::error::Error>> {
        let digest = Sha256Digest::parse_hex(EMPTY_SHA256)?;
        assert_eq!(digest.to_hex(), EMPTY_SHA256);
        assert_eq!(digest.as_bytes()[0], 0xe3);
        assert_eq!(
            serde_json::to_string(&digest)?,
            format!("\"{EMPTY_SHA256}\"")
        );
        for invalid in [
            EMPTY_SHA256.to_uppercase(),
            EMPTY_SHA256[..62].to_owned(),
            format!("{EMPTY_SHA256}00"),
            EMPTY_SHA256.replacen('e', "g", 1),
        ] {
            assert!(Sha256Digest::parse_hex(&invalid).is_err());
        }
        Ok(())
    }

    #[test]
    fn relative_url_paths_stay_on_the_serving_origin() {
        assert!(RelativeUrlPath::parse("/api/transfers/trn_00/upload").is_ok());
        let too_long = format!("/{}", "a".repeat(MAX_RELATIVE_URL_PATH_BYTES));
        for invalid in [
            "",
            "api/upload",
            "//evil.example/upload",
            "https://evil.example/upload",
            "/upload?token=x",
            "/up load",
            "/up\\load",
            too_long.as_str(),
        ] {
            assert!(RelativeUrlPath::parse(invalid).is_err(), "{invalid}");
        }
    }
}
