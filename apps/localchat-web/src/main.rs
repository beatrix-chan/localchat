//! LocalChat Web: temporary browser chat for hosted web sessions.
//!
//! The binary composes `skeleton-core`, `skeleton-server`, and
//! `skeleton-web` for [`Realm::HostedWeb`](skeleton_core::Realm::HostedWeb)
//! only. Configuration comes from the `LOCALCHAT_*` environment variables
//! and is validated before the listener starts. Every session lives in this
//! process's memory and ends when the process stops.

mod assets;
mod branding;
mod web;

#[cfg(test)]
mod parity;
#[cfg(test)]
mod tests;

use crate::branding::REALM;
use skeleton_server::ValidatedConfig;
use std::process::ExitCode;

fn main() -> ExitCode {
    let config = match ValidatedConfig::from_env(REALM) {
        Ok(config) => config,
        Err(error) => {
            eprintln!("localchat-web: {error}");
            return ExitCode::FAILURE;
        }
    };
    let rocket = match web::build(config) {
        Ok(rocket) => rocket,
        Err(error) => {
            eprintln!("localchat-web: {error}");
            return ExitCode::FAILURE;
        }
    };
    match rocket::execute(rocket.launch()) {
        Ok(_) => ExitCode::SUCCESS,
        Err(error) => {
            // Reading the kind marks the error as handled, so Rocket does
            // not panic when it is dropped.
            eprintln!("localchat-web: {}", error.kind());
            ExitCode::FAILURE
        }
    }
}
