//! The optional file-transfer adapter: temporary files and the upload and
//! download routes. Core owns consent, authorization, and terminal outcomes.

pub(crate) mod download;
mod store;
pub(crate) mod upload;

#[cfg(test)]
mod tests;

pub(crate) use store::TransferStore;
