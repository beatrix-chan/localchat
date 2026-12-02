//! File-transfer metadata, validation, and coordination state.
//!
//! File transfer is optional and disabled by default; see
//! [`CapabilitySet`](crate::CapabilitySet). While it is disabled, the server
//! authority answers every transfer command with `FEATURE_UNAVAILABLE` and
//! creates no transfer state.
//!
//! This module owns the rules that do not depend on files or sockets:
//!
//! - [`validate_file_request`] checks a `file.request` against a
//!   [`TransferPolicy`] and the [`RequestConditions`] read from canonical
//!   session state, before any [`TransferState`] exists.
//! - [`SanitizedFileName`] and [`UntrustedContentType`] bound and sanitize
//!   the sender's claims. [`DeclaredFile`] keeps them, with the declared size
//!   and digest, as untrusted metadata.
//! - [`TransferState`] and [`TransferStatus`] model one transfer from
//!   request to its terminal [`TransferOutcome`].
//!   [`TransferState::terminate`] returns ordered, declarative
//!   [`CleanupAction`](crate::CleanupAction) steps instead of touching
//!   files.
//! - [`UploadAuthorization`] binds a one-time upload token to the transfer,
//!   session, sender, receiver, and expiration described by an
//!   [`UploadBinding`].
//!
//! Nothing here reads, writes, hashes, or deletes file bytes. The shared
//! server owns temporary storage and runs the cleanup steps.

mod metadata;
mod policy;
mod request;
mod state;

#[cfg(test)]
mod tests;

pub use metadata::{
    DeclaredFile, SanitizedFileName, UntrustedContentType, FALLBACK_CONTENT_TYPE,
    MAX_CONTENT_TYPE_BYTES,
};
pub use policy::{TransferLimits, TransferPolicy};
pub use request::{
    validate_file_request, FileRequestError, RequestConditions, ValidatedFileRequest,
};
pub use state::{
    TransferFailure, TransferOutcome, TransferState, TransferStatus, TransferTermination,
    UploadAuthorization, UploadBinding,
};
