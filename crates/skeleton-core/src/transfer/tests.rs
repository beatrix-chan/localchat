//! Example tests for transfer metadata, validation, and coordination state.

use super::{
    validate_file_request, FileRequestError, RequestConditions, SanitizedFileName, TransferFailure,
    TransferLimits, TransferOutcome, TransferPolicy, TransferState, TransferStatus,
    UntrustedContentType, UploadAuthorization, UploadBinding, FALLBACK_CONTENT_TYPE,
    MAX_CONTENT_TYPE_BYTES,
};
use crate::protocol::transfer::{
    FileComplete, FileFailed, FileRequest, Sha256Digest, TransferEvent, TransferFailureReason,
    TransferReference,
};
use crate::protocol::{ErrorCode, ServerEvent};
use crate::session::{CleanupAction, Delivery, Recipient, SessionPolicyError};
use crate::{
    DomainError, IdentifierError, ParticipantId, SessionId, Timestamp, TransferError, TransferId,
    UploadToken,
};
use std::error::Error;
use std::num::NonZeroUsize;
use std::time::Duration;

type TestResult = Result<(), Box<dyn Error>>;

const NOW: Timestamp = Timestamp::from_unix_millis(1_700_000_000_000);
const LIFETIME: Duration = Duration::from_secs(600);
const MAX_FILE_BYTES: u64 = 1_024;
const MAX_NAME_BYTES: usize = 32;
const PER_PARTICIPANT: usize = 2;
const PER_SESSION: usize = 3;
const SENDER: u8 = 1;
const RECEIVER: u8 = 2;
const OTHER: u8 = 3;
const EMPTY_SHA256: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

/// Conditions under which every request with valid fields is accepted.
const READY: RequestConditions = RequestConditions {
    receiver_connected: true,
    sender_active: 0,
    receiver_active: 0,
    session_active: 0,
};

fn participant(n: u8) -> Result<ParticipantId, IdentifierError> {
    ParticipantId::parse(format!("par_{n:032x}"))
}

fn session(n: u8) -> Result<SessionId, IdentifierError> {
    SessionId::parse(format!("ses_{n:032x}"))
}

fn transfer_id(n: u8) -> Result<TransferId, IdentifierError> {
    TransferId::parse(format!("trn_{n:032x}"))
}

fn limits() -> TransferLimits {
    TransferLimits {
        max_file_bytes: MAX_FILE_BYTES,
        max_file_name_bytes: MAX_NAME_BYTES,
        max_active_per_participant: PER_PARTICIPANT,
        max_active_per_session: PER_SESSION,
        transfer_lifetime: LIFETIME,
    }
}

fn policy() -> Result<TransferPolicy, SessionPolicyError> {
    TransferPolicy::new(limits())
}

fn name_limit() -> Result<NonZeroUsize, Box<dyn Error>> {
    NonZeroUsize::new(MAX_NAME_BYTES).ok_or_else(|| "limit must be positive".into())
}

fn sanitize(raw: &str) -> Result<String, Box<dyn Error>> {
    Ok(SanitizedFileName::sanitize(raw, name_limit()?)?
        .as_str()
        .to_owned())
}

fn sanitize_error(raw: &str) -> Result<Option<FileRequestError>, Box<dyn Error>> {
    Ok(SanitizedFileName::sanitize(raw, name_limit()?).err())
}

fn request(
    receiver: u8,
    file_name: &str,
    content_type: &str,
    size_bytes: u64,
) -> Result<FileRequest, IdentifierError> {
    Ok(FileRequest {
        receiver_id: participant(receiver)?,
        file_name: file_name.to_owned(),
        content_type: content_type.to_owned(),
        size_bytes,
        sha256: None,
    })
}

fn validate(
    request: &FileRequest,
    conditions: &RequestConditions,
) -> Result<Result<super::ValidatedFileRequest, FileRequestError>, Box<dyn Error>> {
    Ok(validate_file_request(
        &participant(SENDER)?,
        request,
        conditions,
        &policy()?,
    ))
}

/// A freshly requested transfer of `photo.jpg` from `SENDER` to `RECEIVER`.
fn requested_transfer() -> Result<TransferState, Box<dyn Error>> {
    let validated = validate(&request(RECEIVER, "photo.jpg", "image/jpeg", 512)?, &READY)??;
    Ok(TransferState::new(
        transfer_id(7)?,
        session(9)?,
        validated,
        &policy()?,
        NOW,
    ))
}

fn token(value: &str) -> Result<UploadToken, Box<dyn Error>> {
    Ok(UploadToken::new(value)?)
}

#[test]
fn file_names_keep_only_a_safe_final_component() -> TestResult {
    for (raw, expected) in [
        ("holiday-photo.jpg", "holiday-photo.jpg"),
        ("résumé 2024.pdf", "résumé 2024.pdf"),
        ("../../etc/passwd", "passwd"),
        ("C:\\Users\\me\\report.pdf", "report.pdf"),
        ("a\u{0}b:c*?.txt", "a_b_c__.txt"),
        ("tab\there.txt", "tab_here.txt"),
        // A right-to-left override would display this as `photoexe.jpg`.
        ("photo\u{202E}gpj.exe", "photo_gpj.exe"),
        ("zero\u{200B}width.txt", "zero_width.txt"),
        (" .hidden. ", "hidden"),
        ("con.txt", "_con.txt"),
        ("LPT1", "_LPT1"),
        ("aux .tar.gz", "_aux .tar.gz"),
        ("COM10.txt", "COM10.txt"),
        ("console.log", "console.log"),
    ] {
        assert_eq!(sanitize(raw)?, expected, "{raw:?}");
    }
    Ok(())
}

#[test]
fn file_names_must_be_non_empty_and_within_the_byte_limit() -> TestResult {
    for raw in ["", "..", "dir/", " . ", "a/.."] {
        assert_eq!(
            sanitize_error(raw)?,
            Some(FileRequestError::EmptyFileName),
            "{raw:?}"
        );
    }
    let longest = "a".repeat(MAX_NAME_BYTES);
    assert_eq!(sanitize(&longest)?, longest);
    assert_eq!(
        sanitize_error(&"a".repeat(MAX_NAME_BYTES + 1))?,
        Some(FileRequestError::FileNameTooLong)
    );
    // Prefixing a device name must not push the name past the limit.
    let device = format!("con.{}", "a".repeat(MAX_NAME_BYTES - 4));
    assert_eq!(
        sanitize_error(&device)?,
        Some(FileRequestError::FileNameTooLong)
    );
    Ok(())
}

#[test]
fn content_types_are_bounded_lowercase_media_types() -> TestResult {
    let longest_subtype = format!("a/{}", "b".repeat(127));
    for (raw, expected) in [
        ("image/JPEG", "image/jpeg"),
        ("text/plain; charset=utf-8", "text/plain"),
        (" application/vnd.ms-excel ", "application/vnd.ms-excel"),
        ("", FALLBACK_CONTENT_TYPE),
        ("   ", FALLBACK_CONTENT_TYPE),
        (longest_subtype.as_str(), longest_subtype.as_str()),
    ] {
        assert_eq!(
            UntrustedContentType::parse(raw)?.as_str(),
            expected,
            "{raw:?}"
        );
    }
    let overlong_subtype = format!("a/{}", "b".repeat(128));
    let overlong = format!("a/{}", "b".repeat(MAX_CONTENT_TYPE_BYTES - 1));
    for raw in [
        "image",
        "/png",
        "image/",
        "image/png/x",
        "image /png",
        ";charset=utf-8",
        "text/plain\u{0}",
        "-x/y",
        overlong_subtype.as_str(),
        overlong.as_str(),
    ] {
        assert_eq!(
            UntrustedContentType::parse(raw),
            Err(FileRequestError::InvalidContentType),
            "{raw:?}"
        );
    }
    Ok(())
}

#[test]
fn valid_requests_keep_sanitized_untrusted_metadata() -> TestResult {
    let digest = Sha256Digest::parse_hex(EMPTY_SHA256)?;
    let mut file_request = request(RECEIVER, "../photo.jpg", "IMAGE/png", MAX_FILE_BYTES)?;
    file_request.sha256 = Some(digest);

    let validated = validate(&file_request, &READY)??;
    assert_eq!(validated.sender_id(), &participant(SENDER)?);
    assert_eq!(validated.receiver_id(), &participant(RECEIVER)?);
    let file = validated.file();
    assert_eq!(file.file_name().as_str(), "photo.jpg");
    assert_eq!(file.content_type().as_str(), "image/png");
    assert_eq!(file.size_bytes(), MAX_FILE_BYTES);
    assert_eq!(file.sha256(), Some(&digest));

    // An empty file is a valid transfer.
    assert!(validate(&request(RECEIVER, "empty.txt", "", 0)?, &READY)?.is_ok());
    Ok(())
}

#[test]
fn request_checks_follow_their_documented_order() -> TestResult {
    let busy_sender = RequestConditions {
        sender_active: PER_PARTICIPANT,
        ..READY
    };
    let busy_session = RequestConditions {
        session_active: PER_SESSION,
        ..READY
    };
    let busy_receiver = RequestConditions {
        receiver_active: PER_PARTICIPANT,
        ..READY
    };
    let absent_receiver = RequestConditions {
        receiver_connected: false,
        ..READY
    };
    let too_large = MAX_FILE_BYTES + 1;
    let cases = [
        // Sender and session load come before every field.
        (
            request(SENDER, "..", "x", too_large)?,
            busy_sender,
            FileRequestError::TooManyTransfers,
        ),
        (
            request(SENDER, "..", "x", too_large)?,
            busy_session,
            FileRequestError::TooManyTransfers,
        ),
        // Fields in order: name, content type, size.
        (
            request(SENDER, "..", "x", too_large)?,
            READY,
            FileRequestError::EmptyFileName,
        ),
        (
            request(SENDER, "a.txt", "x", too_large)?,
            READY,
            FileRequestError::InvalidContentType,
        ),
        (
            request(SENDER, "a.txt", "text/plain", too_large)?,
            READY,
            FileRequestError::FileTooLarge,
        ),
        // Then the receiver, and only then the receiver's load.
        (
            request(SENDER, "a.txt", "text/plain", 1)?,
            READY,
            FileRequestError::ReceiverUnavailable,
        ),
        (
            request(OTHER, "a.txt", "text/plain", 1)?,
            absent_receiver,
            FileRequestError::ReceiverUnavailable,
        ),
        (
            request(OTHER, "a.txt", "text/plain", 1)?,
            RequestConditions {
                receiver_connected: false,
                ..busy_receiver
            },
            FileRequestError::ReceiverUnavailable,
        ),
        (
            request(OTHER, "a.txt", "text/plain", 1)?,
            busy_receiver,
            FileRequestError::TooManyTransfers,
        ),
    ];
    for (file_request, conditions, expected) in cases {
        assert_eq!(
            validate(&file_request, &conditions)?.err(),
            Some(expected),
            "{conditions:?}"
        );
    }
    Ok(())
}

#[test]
fn request_errors_map_to_existing_codes_and_fields() {
    for (error, code, field) in [
        (
            FileRequestError::TooManyTransfers,
            ErrorCode::UploadLimitExceeded,
            None,
        ),
        (
            FileRequestError::FileTooLarge,
            ErrorCode::UploadLimitExceeded,
            None,
        ),
        (
            FileRequestError::EmptyFileName,
            ErrorCode::MalformedMessage,
            Some("file_name"),
        ),
        (
            FileRequestError::FileNameTooLong,
            ErrorCode::MalformedMessage,
            Some("file_name"),
        ),
        (
            FileRequestError::InvalidContentType,
            ErrorCode::MalformedMessage,
            Some("content_type"),
        ),
        (
            FileRequestError::ReceiverUnavailable,
            ErrorCode::TransferUnavailable,
            Some("receiver_id"),
        ),
    ] {
        let error = DomainError::from(error);
        let payload = error.to_payload(None);
        assert_eq!(payload.code(), code, "{error:?}");
        assert_eq!(
            payload.field().map(|field| field.as_str()),
            field,
            "{error:?}"
        );
        assert_eq!(payload.retry_after_ms(), None);
    }
}

#[test]
fn transfer_policies_reject_zero_and_unrepresentable_limits() {
    let cases = [
        (
            TransferLimits {
                max_file_bytes: 0,
                ..limits()
            },
            SessionPolicyError::NotPositive {
                field: "max_file_bytes",
            },
        ),
        (
            TransferLimits {
                max_file_name_bytes: 0,
                ..limits()
            },
            SessionPolicyError::NotPositive {
                field: "max_file_name_bytes",
            },
        ),
        (
            TransferLimits {
                max_active_per_participant: 0,
                ..limits()
            },
            SessionPolicyError::NotPositive {
                field: "max_active_per_participant",
            },
        ),
        (
            TransferLimits {
                max_active_per_session: 0,
                ..limits()
            },
            SessionPolicyError::NotPositive {
                field: "max_active_per_session",
            },
        ),
        (
            TransferLimits {
                transfer_lifetime: Duration::from_micros(999),
                ..limits()
            },
            SessionPolicyError::NotPositive {
                field: "transfer_lifetime",
            },
        ),
        (
            TransferLimits {
                transfer_lifetime: Duration::MAX,
                ..limits()
            },
            SessionPolicyError::OutOfRange {
                field: "transfer_lifetime",
            },
        ),
    ];
    for (invalid, expected) in cases {
        assert_eq!(TransferPolicy::new(invalid), Err(expected));
    }
}

#[test]
fn new_transfers_start_requested_between_the_validated_parties() -> TestResult {
    let transfer = requested_transfer()?;
    assert_eq!(transfer.status(), TransferStatus::Requested);
    assert!(!transfer.is_terminal());
    assert_eq!(transfer.upload_authorization(), None);
    assert_eq!(transfer.created_at(), NOW);
    assert_eq!(
        Some(transfer.expires_at()),
        NOW.checked_add(LIFETIME),
        "expires one lifetime after the request"
    );
    assert!(transfer.is_party(&participant(SENDER)?));
    assert!(transfer.is_party(&participant(RECEIVER)?));
    assert!(!transfer.is_party(&participant(OTHER)?));
    assert_eq!(
        transfer.upload_binding(),
        UploadBinding {
            transfer_id: transfer_id(7)?,
            session_id: session(9)?,
            sender_id: participant(SENDER)?,
            receiver_id: participant(RECEIVER)?,
        }
    );
    Ok(())
}

#[test]
fn terminal_outcomes_follow_the_state_machine() -> TestResult {
    let statuses = [
        TransferStatus::Requested,
        TransferStatus::Accepted,
        TransferStatus::UploadAuthorized,
        TransferStatus::Uploading { received_bytes: 3 },
        TransferStatus::ReadyForDownload { sha256: None },
    ];
    let failures = [
        TransferFailure::TimedOut,
        TransferFailure::SizeLimitExceeded,
        TransferFailure::SizeMismatch,
        TransferFailure::HashMismatch,
        TransferFailure::AuthorizationFailed,
        TransferFailure::ParticipantLeft,
        TransferFailure::SessionEnded,
        TransferFailure::StorageFailure,
    ];
    let outcomes: Vec<TransferOutcome> = [
        TransferOutcome::Completed,
        TransferOutcome::Rejected,
        TransferOutcome::Cancelled,
        TransferOutcome::Expired,
    ]
    .into_iter()
    .chain(failures.map(TransferOutcome::Failed))
    .collect();

    for status in statuses {
        for &outcome in &outcomes {
            let allowed = match outcome {
                TransferOutcome::Rejected => status == TransferStatus::Requested,
                TransferOutcome::Completed => {
                    matches!(status, TransferStatus::ReadyForDownload { .. })
                }
                _ => true,
            };
            let mut transfer = requested_transfer()?;
            transfer.status = status;
            let before = transfer.clone();
            let result = transfer.terminate(outcome);
            if allowed {
                assert_eq!(result.map(|ended| ended.outcome), Ok(outcome));
                assert_eq!(transfer.status(), TransferStatus::Ended(outcome));
                assert!(transfer.is_terminal());
                // An ended transfer cannot end again.
                let ended = transfer.clone();
                for &again in &outcomes {
                    assert_eq!(
                        transfer.terminate(again).err(),
                        Some(TransferError::Unavailable)
                    );
                    assert_eq!(transfer, ended);
                }
            } else {
                assert_eq!(result.err(), Some(TransferError::Unavailable));
                assert_eq!(transfer, before, "{status:?} -> {outcome:?}");
            }
        }
    }
    Ok(())
}

#[test]
fn termination_revokes_deletes_then_notifies_both_parties() -> TestResult {
    let mut transfer = requested_transfer()?;
    transfer.status = TransferStatus::UploadAuthorized;
    let deadline = NOW.checked_add(Duration::from_secs(60)).ok_or("deadline")?;
    transfer.upload_authorization = Some(UploadAuthorization::new(
        token("token-one")?,
        transfer.upload_binding(),
        deadline,
    ));

    let ended = transfer.terminate(TransferOutcome::Failed(TransferFailure::ParticipantLeft))?;
    assert_eq!(transfer.upload_authorization(), None);
    let event = ServerEvent::Transfer(TransferEvent::Failed(FileFailed {
        transfer_id: transfer_id(7)?,
        reason: TransferFailureReason::ParticipantLeft,
    }));
    let notice = |n| -> Result<CleanupAction, IdentifierError> {
        Ok(CleanupAction::Notify(Box::new(Delivery {
            recipient: Recipient::Participant(participant(n)?),
            request_id: None,
            event: event.clone(),
        })))
    };
    assert_eq!(ended.transfer_id, transfer_id(7)?);
    assert_eq!(
        ended.steps,
        vec![
            CleanupAction::RevokeUploadAuthorization {
                transfer_id: transfer_id(7)?,
            },
            CleanupAction::DeleteTemporaryFile {
                transfer_id: transfer_id(7)?,
            },
            notice(SENDER)?,
            notice(RECEIVER)?,
        ]
    );
    Ok(())
}

#[test]
fn each_outcome_reports_its_own_event() -> TestResult {
    let digest = Sha256Digest::parse_hex(EMPTY_SHA256)?;
    let id = transfer_id(7)?;
    let failed = |reason| {
        TransferEvent::Failed(FileFailed {
            transfer_id: id.clone(),
            reason,
        })
    };
    let cases = [
        (
            TransferStatus::ReadyForDownload {
                sha256: Some(digest),
            },
            TransferOutcome::Completed,
            TransferEvent::Complete(FileComplete {
                transfer_id: id.clone(),
                file_name: "photo.jpg".to_owned(),
                size_bytes: 512,
                sha256: Some(digest),
            }),
        ),
        (
            TransferStatus::Accepted,
            TransferOutcome::Expired,
            TransferEvent::Expired(TransferReference {
                transfer_id: id.clone(),
            }),
        ),
        (
            TransferStatus::Requested,
            TransferOutcome::Rejected,
            failed(TransferFailureReason::Rejected),
        ),
        (
            TransferStatus::Uploading { received_bytes: 9 },
            TransferOutcome::Cancelled,
            failed(TransferFailureReason::Cancelled),
        ),
        (
            TransferStatus::Uploading { received_bytes: 9 },
            TransferOutcome::Failed(TransferFailure::HashMismatch),
            failed(TransferFailureReason::HashMismatch),
        ),
    ];
    for (status, outcome, expected) in cases {
        let mut transfer = requested_transfer()?;
        transfer.status = status;
        let ended = transfer.terminate(outcome)?;
        let events: Vec<&ServerEvent> = ended
            .steps
            .iter()
            .filter_map(|step| match step {
                CleanupAction::Notify(delivery) => Some(&delivery.event),
                _ => None,
            })
            .collect();
        let expected = ServerEvent::Transfer(expected);
        assert_eq!(events, vec![&expected, &expected], "{outcome:?}");
    }
    Ok(())
}

#[test]
fn upload_authorizations_are_bound_single_use_and_expiring() -> TestResult {
    let binding = requested_transfer()?.upload_binding();
    let presented = token("token-one")?;
    let expires_at = NOW.checked_add(Duration::from_secs(60)).ok_or("deadline")?;
    let just_before = Timestamp::from_unix_millis(expires_at.as_unix_millis() - 1);
    let mut authorization =
        UploadAuthorization::new(presented.clone(), binding.clone(), expires_at);

    assert_eq!(
        authorization.verify(Some(&presented), &binding, NOW),
        Ok(())
    );
    assert_eq!(
        authorization.verify(Some(&presented), &binding, just_before),
        Ok(())
    );
    assert_eq!(
        authorization.verify(Some(&presented), &binding, expires_at),
        Err(TransferError::TokenExpired)
    );

    // A missing or different token, or any differing binding component, is
    // invalid.
    let wrong = token("token-two")?;
    let mismatched = [
        UploadBinding {
            transfer_id: transfer_id(8)?,
            ..binding.clone()
        },
        UploadBinding {
            session_id: session(10)?,
            ..binding.clone()
        },
        UploadBinding {
            sender_id: participant(OTHER)?,
            ..binding.clone()
        },
        UploadBinding {
            receiver_id: participant(OTHER)?,
            ..binding.clone()
        },
        UploadBinding {
            sender_id: binding.receiver_id.clone(),
            receiver_id: binding.sender_id.clone(),
            ..binding.clone()
        },
    ];
    assert_eq!(
        authorization.verify(None, &binding, NOW),
        Err(TransferError::TokenInvalid)
    );
    assert_eq!(
        authorization.verify(Some(&wrong), &binding, NOW),
        Err(TransferError::TokenInvalid)
    );
    for other in &mismatched {
        assert_eq!(
            authorization.verify(Some(&presented), other, NOW),
            Err(TransferError::TokenInvalid)
        );
    }

    // A failed redemption changes nothing; a successful one is final.
    let unused = authorization.clone();
    assert_eq!(
        authorization.redeem(Some(&wrong), &binding, NOW),
        Err(TransferError::TokenInvalid)
    );
    assert_eq!(authorization, unused);
    assert_eq!(
        authorization.redeem(Some(&presented), &binding, NOW),
        Ok(())
    );
    assert!(authorization.is_used());
    assert_eq!(
        authorization.redeem(Some(&presented), &binding, NOW),
        Err(TransferError::TokenUsed)
    );
    // A wrong token still learns nothing about a used authorization.
    assert_eq!(
        authorization.verify(Some(&wrong), &binding, expires_at),
        Err(TransferError::TokenInvalid)
    );
    Ok(())
}

#[test]
fn diagnostics_omit_tokens_file_names_and_content_types() -> TestResult {
    let sentinel_token = "sentinel-upload-token";
    let validated = validate(
        &request(RECEIVER, "sentinel-plans.pdf", "application/x-sentinel", 1)?,
        &READY,
    )??;
    let mut transfer = TransferState::new(transfer_id(7)?, session(9)?, validated, &policy()?, NOW);
    transfer.status = TransferStatus::UploadAuthorized;
    transfer.upload_authorization = Some(UploadAuthorization::new(
        token(sentinel_token)?,
        transfer.upload_binding(),
        NOW,
    ));
    let formatted = format!("{transfer:?}");
    for secret in [sentinel_token, "sentinel-plans", "x-sentinel"] {
        assert!(!formatted.contains(secret), "{secret} leaked");
    }
    Ok(())
}
