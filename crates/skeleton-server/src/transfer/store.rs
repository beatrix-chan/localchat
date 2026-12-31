//! Temporary upload files.
//!
//! Each file has a server-generated name inside the configured transfer
//! directory. Client metadata never reaches the filesystem. A slot is
//! reserved while the session is locked, so every later revoke or delete step
//! finds it. A file that is still being written is deleted by its writer, and
//! a failed deletion is retried by the supervisor's sweep.

use crate::diagnostics;
use skeleton_core::{SessionId, TransferId};
use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use tokio_util::sync::CancellationToken;

#[derive(Debug)]
struct Slot {
    session_id: SessionId,
    path: PathBuf,
    /// Cancelled when the upload authorization is revoked.
    revoked: CancellationToken,
    writing: bool,
    /// A download has started. Each file is delivered at most once.
    claimed: bool,
}

/// The temporary files of one server.
#[derive(Debug)]
pub(crate) struct TransferStore {
    dir: PathBuf,
    slots: Mutex<BTreeMap<TransferId, Slot>>,
}

impl TransferStore {
    pub(crate) fn new(dir: &Path) -> Self {
        Self {
            dir: dir.to_path_buf(),
            slots: Mutex::default(),
        }
    }

    /// Records an upload that is about to write `name`. Returns the token
    /// that is cancelled if the upload is revoked. Does no I/O.
    pub(crate) fn reserve(
        &self,
        session_id: &SessionId,
        transfer_id: &TransferId,
        name: &str,
    ) -> CancellationToken {
        let revoked = CancellationToken::new();
        let slot = Slot {
            session_id: session_id.clone(),
            path: self.dir.join(name),
            revoked: revoked.clone(),
            writing: true,
            claimed: false,
        };
        self.lock().insert(transfer_id.clone(), slot);
        revoked
    }

    /// Creates the reserved file, which must not exist. Fails once the upload
    /// is revoked. Blocking: call from `spawn_blocking`.
    pub(crate) fn create(&self, transfer_id: &TransferId) -> io::Result<File> {
        // Holding the lock means a concurrent delete cannot miss the file.
        let slots = self.lock();
        let slot = slots
            .get(transfer_id)
            .filter(|slot| !slot.revoked.is_cancelled())
            .ok_or(io::ErrorKind::NotFound)?;
        fs::create_dir_all(&self.dir)?;
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        options.open(&slot.path)
    }

    /// Ends the writer's use of its file. The file stays only when `keep` is
    /// set and the upload was not revoked.
    pub(crate) fn finish(&self, transfer_id: &TransferId, keep: bool) {
        let mut slots = self.lock();
        if let Some(slot) = slots.get_mut(transfer_id) {
            slot.writing = false;
            if !keep || slot.revoked.is_cancelled() {
                slot.revoked.cancel();
                remove(&mut slots, transfer_id);
            }
        }
    }

    /// Claims a completely stored file for its one download. Returns its path
    /// and the token that is cancelled if the transfer ends. Does no I/O.
    pub(crate) fn claim(&self, transfer_id: &TransferId) -> Option<(PathBuf, CancellationToken)> {
        let mut slots = self.lock();
        let slot = slots
            .get_mut(transfer_id)
            .filter(|slot| !slot.writing && !slot.claimed && !slot.revoked.is_cancelled())?;
        slot.claimed = true;
        Some((slot.path.clone(), slot.revoked.clone()))
    }

    /// Stops any upload or download stream of the transfer.
    pub(crate) fn revoke(&self, transfer_id: &TransferId) {
        if let Some(slot) = self.lock().get(transfer_id) {
            slot.revoked.cancel();
        }
    }

    /// Revokes the transfer and deletes its file. Nothing to delete is fine.
    pub(crate) fn delete(&self, transfer_id: &TransferId) {
        self.delete_where(|id, _| id == transfer_id);
    }

    /// Deletes every file of one session.
    pub(crate) fn delete_session(&self, session_id: &SessionId) {
        self.delete_where(|_, slot| slot.session_id == *session_id);
    }

    /// Retries deletions that failed earlier.
    pub(crate) fn retry_deletions(&self) {
        self.delete_where(|_, slot| slot.revoked.is_cancelled());
    }

    fn delete_where(&self, matches: impl Fn(&TransferId, &Slot) -> bool) {
        let mut slots = self.lock();
        let ids: Vec<TransferId> = slots
            .iter()
            .filter(|(id, slot)| matches(id, slot))
            .map(|(id, _)| id.clone())
            .collect();
        for id in ids {
            if let Some(slot) = slots.get(&id) {
                slot.revoked.cancel();
                if !slot.writing {
                    remove(&mut slots, &id);
                }
            }
        }
    }

    fn lock(&self) -> MutexGuard<'_, BTreeMap<TransferId, Slot>> {
        self.slots.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Removes the file and forgets the slot; keeps the slot for a retry when
/// removal fails.
fn remove(slots: &mut BTreeMap<TransferId, Slot>, transfer_id: &TransferId) {
    let Some(slot) = slots.get(transfer_id) else {
        return;
    };
    match fs::remove_file(&slot.path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            diagnostics::temporary_file_not_deleted(error.kind());
        }
        _ => {
            slots.remove(transfer_id);
        }
    }
}
