//! Version 1 protocol contract shared by every LocalChat product.

pub mod error;

pub use error::{
    bounded_retry_after_ms, ErrorCode, ErrorField, ErrorPayload, InvalidErrorField,
    InvalidErrorPayload, MAX_ERROR_FIELD_BYTES, MAX_ERROR_MESSAGE_BYTES, MAX_RETRY_AFTER_MS,
};
