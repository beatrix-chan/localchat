//! Consent-based file transfer: the Files view's state and actions.
//!
//! The server decides every transfer. This module sends `file.*` commands,
//! follows the server's events, and moves bytes over the server's upload and
//! download routes. A file is uploaded only after the receiver accepted, and
//! is downloaded only when the receiver chooses a folder and saves it. Saved
//! files are never opened or run.
//!
//! Nothing here logs file names, paths, tokens, or credentials.

use super::App;
use crate::endpoint::Endpoint;
use crate::{http, save};
use sha2::{Digest, Sha256};
use skeleton_core::protocol::system::SystemEvent;
use skeleton_core::protocol::transfer::{
    FileAuthorized, FileReady, FileRequest, Sha256Digest, TransferCommand, TransferEvent,
    TransferFailureReason, TransferReference,
};
use skeleton_core::{
    ClientEvent, ParticipantId, ReconnectCredential, RequestId, ServerEnvelope, ServerEvent,
    TransferId,
};
use skeleton_tui::crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use skeleton_tui::roster::{RosterEntry, RosterKey};
use skeleton_tui::{CharacterFilter, EditAction, Screen, StatusMessage, TextEditor};
use std::io::Read;
use std::path::{Path, PathBuf};
use tokio::io::AsyncWriteExt;
use tokio::sync::mpsc;
use tokio::task::AbortHandle;

/// The most transfers listed. Finished ones are dropped first.
const MAX_ENTRIES: usize = 32;

/// The longest typed path, in bytes.
const MAX_PATH_BYTES: usize = 4096;

/// The content type declared for every file. Nothing relies on it.
const CONTENT_TYPE: &str = "application/octet-stream";

/// A report from a background file task.
#[derive(Debug)]
pub struct FileEvent {
    key: u64,
    report: Report,
}

#[derive(Debug)]
enum Report {
    Prepared(Result<(u64, Sha256Digest), String>),
    Progress(u8),
    Uploaded(Result<(), String>),
    Saved(Result<PathBuf, String>),
}

/// Where one transfer stands.
#[derive(Debug)]
pub(super) enum State {
    Preparing,
    AwaitingAnswer,
    Accepted,
    Sending(u8),
    UploadFailed(String),
    Sent,
    Ready,
    Saving(u8),
    Saved(PathBuf),
    Delivered,
    Ended(&'static str),
    Failed(String),
}

impl State {
    const fn finished(&self) -> bool {
        matches!(
            self,
            Self::Saved(_) | Self::Delivered | Self::Ended(_) | Self::Failed(_)
        )
    }
}

#[derive(Debug)]
pub(super) enum Side {
    Send {
        source: PathBuf,
        /// Matches a `system.error` to the refused `file.request`.
        request: Option<RequestId>,
    },
    Receive {
        ready: Option<FileReady>,
    },
}

#[derive(Debug)]
pub(super) struct Entry {
    key: u64,
    id: Option<TransferId>,
    peer: ParticipantId,
    pub(super) peer_label: String,
    pub(super) name: String,
    pub(super) size: u64,
    pub(super) side: Side,
    pub(super) state: State,
    task: Option<AbortHandle>,
}

impl Entry {
    fn abort(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}

#[derive(Debug)]
pub(super) enum PromptKind {
    Send(ParticipantId),
    Save(u64),
}

#[derive(Debug)]
pub(super) struct Prompt {
    pub(super) kind: PromptKind,
    pub(super) editor: TextEditor,
}

/// The Files view and every transfer of the current session.
pub(super) struct Files {
    pub(super) open: bool,
    pub(super) entries: Vec<Entry>,
    pub(super) selected: usize,
    pub(super) prompt: Option<Prompt>,
    next_key: u64,
    events: mpsc::UnboundedSender<FileEvent>,
    receiver: Option<mpsc::UnboundedReceiver<FileEvent>>,
}

impl Files {
    pub(super) fn new() -> Self {
        let (events, receiver) = mpsc::unbounded_channel();
        Self {
            open: false,
            entries: Vec::new(),
            selected: 0,
            prompt: None,
            next_key: 0,
            events,
            receiver: Some(receiver),
        }
    }

    /// Stops every task and forgets every transfer. Unfinished saves remove
    /// their partial file.
    pub(super) fn reset(&mut self) {
        self.entries.iter_mut().for_each(Entry::abort);
        self.entries.clear();
        self.selected = 0;
        self.prompt = None;
        self.open = false;
    }

    fn push(&mut self, mut entry: Entry) -> u64 {
        if self.entries.len() >= MAX_ENTRIES {
            let oldest = self.entries.iter().position(|e| e.state.finished());
            let mut removed = self.entries.remove(oldest.unwrap_or(0));
            removed.abort();
            self.selected = self.selected.saturating_sub(1);
        }
        self.next_key += 1;
        entry.key = self.next_key;
        self.entries.push(entry);
        self.next_key
    }

    fn by_key(&mut self, key: u64) -> Option<&mut Entry> {
        self.entries.iter_mut().find(|entry| entry.key == key)
    }

    fn by_id(&mut self, id: &TransferId) -> Option<&mut Entry> {
        self.entries
            .iter_mut()
            .find(|entry| entry.id.as_ref() == Some(id))
    }
}

impl App {
    /// Returns the receiver of background file reports, once.
    pub fn take_file_events(&mut self) -> Option<mpsc::UnboundedReceiver<FileEvent>> {
        self.files.receiver.take()
    }

    /// Opens the Files view, selecting a transfer that waits for the user.
    pub(super) fn open_files(&mut self) {
        let files = &mut self.files;
        files.open = true;
        files.prompt = None;
        let waiting = files.entries.iter().position(|entry| {
            matches!(entry.side, Side::Receive { .. })
                && matches!(entry.state, State::AwaitingAnswer | State::Ready)
        });
        files.selected = waiting.unwrap_or_else(|| files.entries.len().saturating_sub(1));
    }

    /// Returns whether the Files view is what the user currently sees.
    pub(super) fn files_shown(&self) -> bool {
        self.files.open && self.model.help().is_none() && self.model.screen() == &Screen::Session
    }

    /// Handles input while the Files view is shown. Returns `false` for
    /// events the rest of the application should handle.
    pub(super) fn files_input(&mut self, event: &Event) -> bool {
        if !self.files_shown() {
            return false;
        }
        match event {
            Event::Paste(text) => {
                if let Some(prompt) = &mut self.files.prompt {
                    let _ = prompt
                        .editor
                        .insert_str(text.trim_end_matches(['\r', '\n']));
                }
                true
            }
            Event::Key(key) => self.files_key(*key),
            _ => false,
        }
    }

    fn files_key(&mut self, key: KeyEvent) -> bool {
        if key.kind == KeyEventKind::Release {
            return true;
        }
        // AltGr arrives as Control+Alt on Windows and types characters.
        let control = key.modifiers.contains(KeyModifiers::CONTROL)
            && !key.modifiers.contains(KeyModifiers::ALT);
        // Help and Quit work everywhere.
        if key.code == KeyCode::F(1) || (control && matches!(key.code, KeyCode::Char('c' | 'C'))) {
            return false;
        }
        if let Some(prompt) = &mut self.files.prompt {
            let edit = match key.code {
                KeyCode::Esc => {
                    self.files.prompt = None;
                    return true;
                }
                KeyCode::Enter => {
                    self.submit_prompt();
                    return true;
                }
                KeyCode::Char(character) if !control => EditAction::Insert(character),
                KeyCode::Backspace => EditAction::Backspace,
                KeyCode::Delete => EditAction::Delete,
                KeyCode::Left => EditAction::Left,
                KeyCode::Right => EditAction::Right,
                KeyCode::Home => EditAction::Home,
                KeyCode::End => EditAction::End,
                _ => return true,
            };
            let _ = prompt.editor.apply(edit);
            return true;
        }
        match key.code {
            KeyCode::Esc => self.files.open = false,
            KeyCode::Char('f' | 'F') if control => self.files.open = false,
            KeyCode::Up => self.files.selected = self.files.selected.saturating_sub(1),
            KeyCode::Down => {
                let last = self.files.entries.len().saturating_sub(1);
                self.files.selected = (self.files.selected + 1).min(last);
            }
            KeyCode::Char('n' | 'N') if !control => self.prompt_send(),
            KeyCode::Char('a' | 'A') if !control => self.accept_selected(),
            KeyCode::Char('r' | 'R') if !control => self.reject_selected(),
            KeyCode::Char('s' | 'S') if !control => self.prompt_save(),
            KeyCode::Char('c' | 'C') if !control => self.cancel_selected(),
            _ => {}
        }
        true
    }

    fn prompt_send(&mut self) {
        let own = self.model.session().map(|session| session.participant_id());
        match self.model.selected() {
            Some(RosterKey::Participant(id)) if Some(id) != own => {
                self.files.prompt = Some(Prompt {
                    kind: PromptKind::Send(id.clone()),
                    editor: TextEditor::new(MAX_PATH_BYTES, CharacterFilter::Text),
                });
            }
            _ => self.model.report(StatusMessage::info(
                "Choose who to send to first: press Esc, then Tab, select another participant with Up or Down, and press Ctrl+F.",
            )),
        }
    }

    fn prompt_save(&mut self) {
        let Some(entry) = self.files.entries.get(self.files.selected) else {
            return;
        };
        if matches!(entry.state, State::Ready) {
            let folder = save::default_folder();
            self.files.prompt = Some(Prompt {
                kind: PromptKind::Save(entry.key),
                editor: TextEditor::with_text(
                    &folder.to_string_lossy(),
                    MAX_PATH_BYTES,
                    CharacterFilter::Text,
                ),
            });
        }
    }

    fn submit_prompt(&mut self) {
        let Some(prompt) = &self.files.prompt else {
            return;
        };
        // Dragging a file into a terminal often pastes it quoted.
        let text = prompt.editor.text().trim().trim_matches(['"', '\'']);
        if text.is_empty() {
            return;
        }
        let path = PathBuf::from(text);
        match &prompt.kind {
            PromptKind::Send(peer) => {
                let peer = peer.clone();
                self.files.prompt = None;
                self.prepare_send(peer, path);
            }
            PromptKind::Save(key) => {
                let key = *key;
                if !path.is_dir() {
                    self.model.report(StatusMessage::warning(
                        "That folder does not exist. Enter an existing folder.",
                    ));
                    return;
                }
                self.files.prompt = None;
                self.save_file(key, path);
            }
        }
    }

    /// Reads and hashes the file in the background, then requests consent.
    fn prepare_send(&mut self, peer: ParticipantId, source: PathBuf) {
        let name = source
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let entry = Entry {
            key: 0,
            id: None,
            peer_label: self.peer_label(&peer),
            peer,
            name,
            size: 0,
            side: Side::Send {
                source: source.clone(),
                request: None,
            },
            state: State::Preparing,
            task: None,
        };
        let key = self.files.push(entry);
        self.files.selected = self.files.entries.len() - 1;
        let events = self.files.events.clone();
        let task = tokio::spawn(async move {
            let inspected = tokio::task::spawn_blocking(move || inspect(&source)).await;
            let result = match inspected {
                Ok(Ok(found)) => Ok(found),
                _ => Err("the file could not be read".to_owned()),
            };
            let _ = events.send(FileEvent {
                key,
                report: Report::Prepared(result),
            });
        });
        if let Some(entry) = self.files.by_key(key) {
            entry.task = Some(task.abort_handle());
        }
    }

    fn accept_selected(&mut self) {
        let connected = self.connection.is_some();
        let Some(entry) = self.files.entries.get_mut(self.files.selected) else {
            return;
        };
        if !matches!(entry.side, Side::Receive { .. })
            || !matches!(entry.state, State::AwaitingAnswer)
        {
            return;
        }
        let Some(transfer_id) = entry.id.clone() else {
            return;
        };
        if connected {
            entry.state = State::Accepted;
        }
        self.send_transfer(TransferCommand::Accept(TransferReference { transfer_id }));
    }

    /// Rejects an incoming file, before or after accepting it.
    fn reject_selected(&mut self) {
        let Some(entry) = self.files.entries.get(self.files.selected) else {
            return;
        };
        if matches!(entry.side, Side::Receive { .. }) && !entry.state.finished() {
            if let Some(transfer_id) = entry.id.clone() {
                self.send_transfer(TransferCommand::Reject(TransferReference { transfer_id }));
            }
        }
    }

    fn cancel_selected(&mut self) {
        let Some(entry) = self.files.entries.get_mut(self.files.selected) else {
            return;
        };
        if !matches!(entry.side, Side::Send { .. }) || entry.state.finished() {
            return;
        }
        if matches!(entry.state, State::Preparing) {
            entry.abort();
            entry.state = State::Ended("cancelled");
        } else if let Some(transfer_id) = entry.id.clone() {
            self.send_transfer(TransferCommand::Cancel(TransferReference { transfer_id }));
        }
    }

    fn send_transfer(&mut self, command: TransferCommand) {
        self.send(ClientEvent::Transfer(command));
    }

    /// Follows the transfer events and refused requests in `envelope`.
    pub(super) fn files_frame(&mut self, envelope: &ServerEnvelope) {
        match envelope.event() {
            ServerEvent::Transfer(event) => self.files_event(event),
            ServerEvent::System(SystemEvent::Error(_)) => {
                let Some(refused) = envelope.request_id() else {
                    return;
                };
                let entry = self.files.entries.iter_mut().find(|entry| {
                    matches!(&entry.side, Side::Send { request: Some(id), .. } if id == refused)
                });
                if let Some(entry) = entry.filter(|entry| entry.id.is_none()) {
                    entry.state = State::Ended("the host refused the request");
                }
            }
            _ => {}
        }
    }

    fn files_event(&mut self, event: &TransferEvent) {
        match event {
            TransferEvent::Requested(requested) => {
                // Requests are answered in the order they were sent.
                let entry = self.files.entries.iter_mut().find(|entry| {
                    entry.id.is_none()
                        && entry.peer == requested.receiver_id
                        && matches!(entry.side, Side::Send { .. })
                        && matches!(entry.state, State::AwaitingAnswer)
                });
                if let Some(entry) = entry {
                    entry.id = Some(requested.transfer_id.clone());
                }
            }
            TransferEvent::RequestReceived(request) => {
                let peer_label = self.peer_label(&request.sender_id);
                self.model.report(StatusMessage::info(format!(
                    "{peer_label} wants to send you a file. Press Ctrl+F to answer."
                )));
                self.files.push(Entry {
                    key: 0,
                    id: Some(request.transfer_id.clone()),
                    peer: request.sender_id.clone(),
                    peer_label,
                    name: request.file_name.clone(),
                    size: request.size_bytes,
                    side: Side::Receive { ready: None },
                    state: State::AwaitingAnswer,
                    task: None,
                });
            }
            TransferEvent::Authorized(authorized) => self.upload_file(authorized),
            TransferEvent::Ready(ready) => {
                let Some(entry) = self.files.by_id(&ready.transfer_id) else {
                    return;
                };
                entry.side = Side::Receive {
                    ready: Some(ready.clone()),
                };
                entry.state = State::Ready;
                let peer = entry.peer_label.clone();
                self.model.report(StatusMessage::info(format!(
                    "A file from {peer} is ready. Press Ctrl+F, then S to save it."
                )));
            }
            TransferEvent::Complete(complete) => {
                let Some(entry) = self.files.by_id(&complete.transfer_id) else {
                    return;
                };
                // The receiver's own save task reports where the file went.
                if matches!(entry.side, Side::Send { .. }) {
                    entry.state = State::Delivered;
                    let peer = entry.peer_label.clone();
                    self.model
                        .report(StatusMessage::success(format!("{peer} saved your file.")));
                }
            }
            TransferEvent::Failed(failed) => {
                self.end_entry(&failed.transfer_id, failure_text(failed.reason));
            }
            TransferEvent::Expired(expired) => {
                self.end_entry(&expired.transfer_id, "the transfer expired");
            }
            TransferEvent::Progress(_) => {}
        }
    }

    fn end_entry(&mut self, transfer_id: &TransferId, reason: &'static str) {
        let Some(entry) = self.files.by_id(transfer_id) else {
            return;
        };
        if matches!(entry.state, State::Saved(_) | State::Delivered) {
            return;
        }
        entry.abort();
        entry.state = State::Ended(reason);
        self.model.report(StatusMessage::warning(format!(
            "File transfer ended: {reason}."
        )));
    }

    /// Uploads an accepted file with the one-time token.
    fn upload_file(&mut self, authorized: &FileAuthorized) {
        let endpoint = self.target.clone();
        let events = self.files.events.clone();
        let Some(entry) = self.files.by_id(&authorized.transfer_id) else {
            return;
        };
        let Side::Send { source, .. } = &entry.side else {
            return;
        };
        let Some(endpoint) = endpoint else {
            return;
        };
        let (source, size, key) = (source.clone(), entry.size, entry.key);
        let authorized = authorized.clone();
        entry.state = State::Sending(0);
        let task = tokio::spawn(async move {
            let progress = progress_to(events.clone(), key, size);
            let result = upload(&endpoint, &authorized, &source, size, progress).await;
            let _ = events.send(FileEvent {
                key,
                report: Report::Uploaded(result),
            });
        });
        entry.task = Some(task.abort_handle());
    }

    /// Downloads a ready file into `folder` at the receiver's request.
    fn save_file(&mut self, key: u64, folder: PathBuf) {
        let endpoint = self.target.clone();
        let credential = self.link.credential().cloned();
        let events = self.files.events.clone();
        let Some(entry) = self.files.by_key(key) else {
            return;
        };
        let (State::Ready, Side::Receive { ready: Some(ready) }) = (&entry.state, &entry.side)
        else {
            return;
        };
        let (Some(endpoint), Some(credential)) = (endpoint, credential) else {
            return;
        };
        let ready = ready.clone();
        entry.state = State::Saving(0);
        let task = tokio::spawn(async move {
            let progress = progress_to(events.clone(), key, ready.size_bytes);
            let result = download(&endpoint, &credential, &ready, &folder, progress).await;
            let _ = events.send(FileEvent {
                key,
                report: Report::Saved(result),
            });
        });
        entry.task = Some(task.abort_handle());
    }

    /// Handles one report from a background file task.
    pub fn handle_file_event(&mut self, event: FileEvent) {
        let FileEvent { key, report } = event;
        let Some(entry) = self.files.by_key(key) else {
            return;
        };
        match report {
            Report::Progress(percent) => match &mut entry.state {
                State::Sending(done) | State::Saving(done) => *done = percent,
                _ => {}
            },
            Report::Prepared(Ok((size, sha256))) => self.request_file(key, size, sha256),
            Report::Prepared(Err(reason)) => {
                self.model.report(StatusMessage::warning(format!(
                    "The file was not sent: {reason}."
                )));
                entry.state = State::Failed(reason);
            }
            Report::Uploaded(Ok(())) => {
                if matches!(entry.state, State::Sending(_)) {
                    entry.state = State::Sent;
                }
            }
            Report::Uploaded(Err(reason)) => {
                if matches!(entry.state, State::Sending(_)) {
                    self.model
                        .report(StatusMessage::warning(format!("Upload failed: {reason}.")));
                    entry.state = State::UploadFailed(reason);
                }
            }
            Report::Saved(Ok(path)) => {
                self.model.report(StatusMessage::success(format!(
                    "Saved to {}. It was not opened.",
                    path.display()
                )));
                entry.state = State::Saved(path);
            }
            Report::Saved(Err(reason)) => {
                if matches!(entry.state, State::Saving(_)) {
                    entry.state = State::Ready;
                    self.model.report(StatusMessage::warning(format!(
                        "Could not save: {reason}. Press S to try again."
                    )));
                }
            }
        }
    }

    fn request_file(&mut self, key: u64, size: u64, sha256: Sha256Digest) {
        let connected = self.connection.is_some();
        let Some(entry) = self.files.by_key(key) else {
            return;
        };
        if !matches!(entry.state, State::Preparing) {
            return;
        }
        let command = TransferCommand::Request(FileRequest {
            receiver_id: entry.peer.clone(),
            file_name: entry.name.clone(),
            content_type: CONTENT_TYPE.to_owned(),
            size_bytes: size,
            sha256: Some(sha256),
        });
        let envelope = self
            .link
            .command(ClientEvent::Transfer(command), &mut self.random);
        entry.size = size;
        entry.state = if connected {
            State::AwaitingAnswer
        } else {
            State::Ended("not connected to the host")
        };
        if let (Ok(envelope), Side::Send { request, .. }) = (&envelope, &mut entry.side) {
            *request = envelope.request_id().cloned();
        }
        self.transmit(envelope);
    }

    /// The display name of a participant, with the duplicate suffix.
    fn peer_label(&self, id: &ParticipantId) -> String {
        let key = RosterKey::Participant(id.clone());
        match self
            .model
            .session()
            .and_then(|session| session.roster().get(&key))
        {
            Some(RosterEntry::Participant(participant)) => participant.label.to_string(),
            _ => "A participant".to_owned(),
        }
    }
}

/// Returns the size and digest of a regular file.
fn inspect(path: &Path) -> std::io::Result<(u64, Sha256Digest)> {
    let file = std::fs::File::open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    let mut hasher = Sha256::new();
    let mut chunk = vec![0_u8; 64 * 1024];
    let mut reader = file.take(metadata.len());
    let mut size = 0_u64;
    loop {
        let read = reader.read(&mut chunk)?;
        if read == 0 {
            break;
        }
        hasher.update(&chunk[..read]);
        size += read as u64;
    }
    Ok((size, Sha256Digest::from_bytes(hasher.finalize().into())))
}

/// Reports whole-percent progress for the transfer `key`.
fn progress_to(events: mpsc::UnboundedSender<FileEvent>, key: u64, size: u64) -> impl FnMut(u64) {
    let mut last = 0;
    move |done| {
        let percent = u8::try_from(done.saturating_mul(100) / size.max(1)).unwrap_or(100);
        if percent != last {
            last = percent;
            let _ = events.send(FileEvent {
                key,
                report: Report::Progress(percent),
            });
        }
    }
}

async fn upload(
    endpoint: &Endpoint,
    authorized: &FileAuthorized,
    source: &Path,
    size: u64,
    progress: impl FnMut(u64),
) -> Result<(), String> {
    let mut file = tokio::fs::File::open(source)
        .await
        .map_err(|_| "the file could not be read".to_owned())?;
    http::upload(
        endpoint,
        &authorized.upload_url,
        authorized.upload_token.expose_secret(),
        &mut file,
        size,
        progress,
    )
    .await
    .map_err(|error| error.to_string())
}

/// Saves the file under a new name in `folder`, verifying its digest. An
/// unfinished or unverified file is removed.
async fn download(
    endpoint: &Endpoint,
    credential: &ReconnectCredential,
    ready: &FileReady,
    folder: &Path,
    progress: impl FnMut(u64),
) -> Result<PathBuf, String> {
    // `partial` outlives `file`, so the file is closed before it is removed.
    let (partial, file) = save::create_new(folder, &ready.file_name)
        .map_err(|error| format!("the file could not be created ({})", error.kind()))?;
    let mut file = tokio::fs::File::from_std(file);
    let digest = http::download(
        endpoint,
        &ready.download_url,
        credential.expose_secret(),
        ready.size_bytes,
        &mut file,
        progress,
    )
    .await
    .map_err(|error| error.to_string())?;
    if ready.sha256.is_some_and(|expected| expected != digest) {
        return Err("the file failed verification and was removed".to_owned());
    }
    file.flush()
        .await
        .map_err(|_| "the file could not be written".to_owned())?;
    Ok(partial.keep())
}

fn failure_text(reason: TransferFailureReason) -> &'static str {
    match reason {
        TransferFailureReason::Rejected => "the receiver rejected it",
        TransferFailureReason::Cancelled => "it was cancelled",
        TransferFailureReason::TimedOut => "the upload timed out",
        TransferFailureReason::SizeLimitExceeded => "the file is too large",
        TransferFailureReason::SizeMismatch => "the file size did not match",
        TransferFailureReason::HashMismatch => "the file failed verification",
        TransferFailureReason::AuthorizationFailed => "the upload was not authorized",
        TransferFailureReason::ParticipantLeft => "a participant left",
        TransferFailureReason::SessionEnded => "the session ended",
        TransferFailureReason::StorageFailure => "the host could not store the file",
    }
}
