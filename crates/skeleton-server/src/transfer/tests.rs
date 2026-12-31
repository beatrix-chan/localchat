use super::download::{content_disposition, DeliveryStream};
use super::TransferStore;
use crate::config::{keys, ValidatedConfig};
use crate::registry::{Committed, ConnectionUpdate};
use crate::{build_server, ServerOptions, ServiceState, SessionSubscription, Supervisor};
use rocket::fairing::AdHoc;
use rocket::http::{Header, Status};
use rocket::local::asynchronous::{Client, LocalResponse};
use skeleton_core::protocol::identity::RequestedDisplayName;
use skeleton_core::protocol::session::{
    JoinDecision, SessionCommand, SessionCreate, SessionEvent, SessionJoin, SessionLeave,
};
use skeleton_core::protocol::transfer::{
    FileAuthorized, FileRequest, Sha256Digest, TransferCommand, TransferEvent,
    TransferFailureReason, TransferReference,
};
use skeleton_core::{
    ClientEnvelope, ClientEvent, CommandContext, ConnectionBinding, ConnectionId, ParticipantId,
    RateScope, Realm, ReconnectCredential, RequestId, ServerEvent, SessionId, TransferId,
};
use std::error::Error;
use std::fs;
use std::net::{IpAddr, Ipv4Addr};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

type TestResult = Result<(), Box<dyn Error>>;

const SIZE: u64 = 8;
/// SHA-256 of `12345678`.
const DIGEST: &str = "ef797c8118f02dfb649607dd5d3f8c7623048c9c063d532cc95c5ed7a898a64f";

/// A per-test directory that is removed when dropped.
struct TempDir(PathBuf);

impl TempDir {
    fn new(test: &str) -> Self {
        let name = format!("localchat-transfer-{}-{test}", std::process::id());
        Self(std::env::temp_dir().join(name))
    }

    /// Stored uploads; the directory lock file is not one.
    fn files(&self) -> usize {
        fs::read_dir(&self.0).map_or(0, |entries| {
            entries
                .flatten()
                .filter(|e| e.file_name().to_string_lossy().ends_with(".part"))
                .count()
        })
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

async fn client(dir: &Path) -> Result<Client, Box<dyn Error>> {
    Ok(Client::tracked(build_server(options(dir, None)?)).await?)
}

fn options(dir: &Path, upload_secs: Option<&str>) -> Result<ServerOptions, Box<dyn Error>> {
    let dir = dir.to_str().ok_or("temporary path")?.to_owned();
    let config = ValidatedConfig::from_lookup(Realm::LocalNetwork, &|key| match key {
        keys::FILE_TRANSFER_ENABLED => Some("true".to_owned()),
        keys::TRANSFER_DIR => Some(dir.clone()),
        keys::UPLOAD_TIMEOUT_SECS => upload_secs.map(str::to_owned),
        _ => None,
    })?;
    Ok(ServerOptions::new(config))
}

fn connection(n: u8) -> Result<ConnectionId, Box<dyn Error>> {
    Ok(ConnectionId::parse(format!("con_{n:032x}"))?)
}

fn execute(
    state: &ServiceState,
    n: u8,
    binding: ConnectionBinding,
    session: Option<&SessionId>,
    event: impl Into<ClientEvent>,
) -> Result<Committed, Box<dyn Error>> {
    let context = CommandContext {
        realm: state.realm(),
        connection_id: connection(n)?,
        binding,
        peer_scope: RateScope::Address(IpAddr::V4(Ipv4Addr::LOCALHOST)),
        received_at: state.instant(),
        now: state.now()?,
    };
    let request_id = RequestId::parse(format!("req_{n:032x}"))?;
    let envelope = ClientEnvelope::new(session.cloned(), Some(request_id), event.into())?;
    Ok(state.execute(&context, envelope)?)
}

fn events(subscription: &mut SessionSubscription) -> Result<Vec<ServerEvent>, Box<dyn Error>> {
    let mut events = Vec::new();
    while let Some(update) = subscription.try_recv()? {
        if let ConnectionUpdate::Event { envelope, .. } = update {
            events.push(envelope.event().clone());
        }
    }
    Ok(events)
}

/// Creates a session with two participants and an accepted transfer from the
/// host to the guest, and returns the sender's upload authorization.
fn authorized(state: &ServiceState) -> Result<(SessionId, FileAuthorized), Box<dyn Error>> {
    let (session_id, authorized, _) = parties(state)?;
    Ok((session_id, authorized))
}

/// The credentials and receiver of an [uthorized] transfer.
struct Parties {
    sender: ReconnectCredential,
    receiver: ReconnectCredential,
    receiver_id: ParticipantId,
    sender_updates: SessionSubscription,
    receiver_updates: SessionSubscription,
}

fn credential(events: &[ServerEvent]) -> Result<ReconnectCredential, Box<dyn Error>> {
    let found = events.iter().find_map(|event| match event {
        ServerEvent::Session(SessionEvent::Created(e)) => Some(e.reconnect_credential.clone()),
        ServerEvent::Session(SessionEvent::Joined(e)) => Some(e.reconnect_credential.clone()),
        _ => None,
    });
    Ok(found.ok_or("credential")?)
}

fn parties(state: &ServiceState) -> Result<(SessionId, FileAuthorized, Parties), Box<dyn Error>> {
    parties_declaring(state, SIZE, None)
}

fn parties_declaring(
    state: &ServiceState,
    size_bytes: u64,
    sha256: Option<Sha256Digest>,
) -> Result<(SessionId, FileAuthorized, Parties), Box<dyn Error>> {
    let create = SessionCommand::Create(SessionCreate {
        realm: state.realm(),
        display_name: RequestedDisplayName::new("calm-otter-07"),
    });
    let created = execute(state, 1, ConnectionBinding::Unbound, None, create)?;
    let session_id = created.session_id;
    let mut host_updates = created.subscription.ok_or("host subscription")?;
    let (pin, host_id) = state
        .registry()
        .inspect(state.realm(), &session_id, |session| {
            let host = session.participants().first().map(|p| p.id().clone());
            (session.pin().clone(), host)
        })?;
    let host_id = host_id.ok_or("host")?;
    let join = SessionCommand::Join(SessionJoin {
        realm: state.realm(),
        pin,
        display_name: RequestedDisplayName::new("brave-fox-12"),
    });
    let joined = execute(state, 2, ConnectionBinding::Unbound, None, join)?;
    let mut guest_updates = joined.subscription.ok_or("guest subscription")?;
    let join_request_id = state
        .registry()
        .inspect(state.realm(), &session_id, |session| {
            session.pending_joins().first().map(|p| p.id().clone())
        })?
        .ok_or("pending join")?;
    let host = ConnectionBinding::Participant {
        session_id: session_id.clone(),
        participant_id: host_id.clone(),
    };
    let approve = SessionCommand::ApproveJoin(JoinDecision { join_request_id });
    execute(state, 1, host.clone(), Some(&session_id), approve)?;
    let guest_id = state
        .registry()
        .inspect(state.realm(), &session_id, |session| {
            let mut others = session.participants().into_iter();
            others.find(|p| *p.id() != host_id).map(|p| p.id().clone())
        })?
        .ok_or("guest")?;
    let sender = credential(&events(&mut host_updates)?)?;
    let receiver = credential(&events(&mut guest_updates)?)?;
    let request = TransferCommand::Request(FileRequest {
        receiver_id: guest_id.clone(),
        file_name: "../../notes.txt".to_owned(),
        content_type: "text/plain".to_owned(),
        size_bytes,
        sha256,
    });
    execute(state, 1, host, Some(&session_id), request)?;
    let transfer_id = events(&mut host_updates)?
        .into_iter()
        .find_map(|event| match event {
            ServerEvent::Transfer(TransferEvent::Requested(event)) => Some(event.transfer_id),
            _ => None,
        })
        .ok_or("file.requested")?;
    let guest = ConnectionBinding::Participant {
        session_id: session_id.clone(),
        participant_id: guest_id.clone(),
    };
    let accept = TransferCommand::Accept(TransferReference { transfer_id });
    execute(state, 2, guest, Some(&session_id), accept)?;
    let authorized = events(&mut host_updates)?
        .into_iter()
        .find_map(|event| match event {
            ServerEvent::Transfer(TransferEvent::Authorized(event)) => Some(event),
            _ => None,
        })
        .ok_or("file.authorized")?;
    let parties = Parties {
        sender,
        receiver,
        receiver_id: guest_id,
        sender_updates: host_updates,
        receiver_updates: guest_updates,
    };
    Ok((session_id, authorized, parties))
}

async fn post(client: &Client, path: &str, token: &str, body: &[u8]) -> Status {
    client
        .post(path.to_owned())
        .header(Header::new("Host", "127.0.0.1:8787"))
        .header(Header::new("Authorization", format!("Bearer {token}")))
        .body(body)
        .dispatch()
        .await
        .status()
}

fn state(client: &Client) -> Result<ServiceState, Box<dyn Error>> {
    let state = client.rocket().state::<ServiceState>();
    Ok(state.cloned().ok_or("state")?)
}

#[tokio::test]
async fn an_exact_upload_is_stored_until_the_session_ends() -> TestResult {
    let dir = TempDir::new("exact");
    let client = client(&dir.0).await?;
    let state = state(&client)?;
    let (_, authorized) = authorized(&state)?;
    let token = authorized.upload_token.expose_secret();
    let path = authorized.upload_url.as_str();

    assert_eq!(
        post(&client, path, token, b"12345678").await,
        Status::Accepted
    );
    let mut names: Vec<_> = fs::read_dir(&dir.0)?.collect::<Result<_, _>>()?;
    names.retain(|e| e.file_name().to_string_lossy().ends_with(".part"));
    assert_eq!(names.len(), 1);
    assert!(!names[0].file_name().to_string_lossy().contains("notes"));
    assert_eq!(fs::read(names[0].path())?, b"12345678");

    Supervisor::new(state).shut_down().await;
    assert_eq!(dir.files(), 0);
    Ok(())
}

#[tokio::test]
async fn wrong_sizes_fail_the_transfer_and_leave_no_file() -> TestResult {
    for (test, body, status) in [
        ("long", &b"123456789"[..], Status::PayloadTooLarge),
        ("short", &b"1234"[..], Status::BadRequest),
    ] {
        let dir = TempDir::new(test);
        let client = client(&dir.0).await?;
        let state = state(&client)?;
        let (session_id, authorized) = authorized(&state)?;
        let token = authorized.upload_token.expose_secret();
        let path = authorized.upload_url.as_str();

        assert_eq!(post(&client, path, token, body).await, status, "{test}");
        assert_eq!(dir.files(), 0, "{test}");
        let remains = state
            .registry()
            .inspect(state.realm(), &session_id, |session| {
                session.transfer(&authorized.transfer_id).is_some()
            })?;
        assert!(!remains, "{test}");
        assert_eq!(
            post(&client, path, token, b"12345678").await,
            Status::Forbidden
        );
    }
    Ok(())
}

#[tokio::test]
async fn bad_tokens_reject_only_the_request() -> TestResult {
    let dir = TempDir::new("token");
    let client = client(&dir.0).await?;
    let state = state(&client)?;
    let (session_id, authorized) = authorized(&state)?;
    let token = authorized.upload_token.expose_secret();
    let path = authorized.upload_url.as_str();
    let id = &authorized.transfer_id;

    // Before the upload: the authorization stays usable.
    for presented in ["wrong", ""] {
        let status = post(&client, path, presented, b"12345678").await;
        assert_eq!(status, Status::Forbidden);
    }
    assert!(transfer_remains(&state, &session_id, id)?);
    assert_eq!(
        post(&client, path, token, b"12345678").await,
        Status::Accepted
    );

    // Afterwards: neither a wrong nor a reused token removes the upload.
    for presented in ["wrong", token] {
        let status = post(&client, path, presented, b"12345678").await;
        assert_eq!(status, Status::Forbidden);
    }
    assert!(transfer_remains(&state, &session_id, id)?);
    assert_eq!(dir.files(), 1);
    Ok(())
}

#[test]
fn revoking_during_a_write_deletes_the_file_and_blocks_new_ones() -> TestResult {
    let dir = TempDir::new("revoke");
    let store = TransferStore::new(&dir.0);
    let session_id = SessionId::parse(format!("ses_{:032x}", 1))?;
    let transfer_id = TransferId::parse(format!("trn_{:032x}", 1))?;

    let revoked = store.reserve(&session_id, &transfer_id, "part");
    let file = store.create(&transfer_id)?;
    store.delete_session(&session_id);
    assert!(revoked.is_cancelled());
    drop(file);
    store.finish(&transfer_id, true);
    assert_eq!(dir.files(), 0);
    assert!(store.create(&transfer_id).is_err());
    Ok(())
}

/// Claims the stored upload as the download route would, so a test can stop
/// reading part way.
async fn stream(
    state: &ServiceState,
    session_id: &SessionId,
    transfer_id: &TransferId,
) -> Result<DeliveryStream, Box<dyn Error>> {
    let store = Arc::clone(state.transfer_store().ok_or("store")?);
    let (path, revoked) = store.claim(transfer_id).ok_or("claim")?;
    assert!(store.claim(transfer_id).is_none(), "one delivery only");
    let mut body = DeliveryStream::new(
        state.clone(),
        store,
        session_id.clone(),
        transfer_id.clone(),
        revoked,
        SIZE,
    );
    body.open(path).await?;
    Ok(body)
}

fn transfer_remains(
    state: &ServiceState,
    session_id: &SessionId,
    transfer_id: &TransferId,
) -> Result<bool, Box<dyn Error>> {
    let remains = state
        .registry()
        .inspect(state.realm(), session_id, |session| {
            session.transfer(transfer_id).is_some()
        })?;
    Ok(remains)
}

#[tokio::test]
async fn refused_downloads_change_nothing() -> TestResult {
    let dir = TempDir::new("refused");
    let client = client(&dir.0).await?;
    let state = state(&client)?;
    let (session_id, authorized, parties) = parties(&state)?;
    let upload_token = authorized.upload_token.expose_secret();
    let upload_path = authorized.upload_url.as_str();
    let stored = post(&client, upload_path, upload_token, b"12345678").await;
    assert_eq!(stored, Status::Accepted);
    let path = upload_path.replace("/upload", "/download");

    for presented in [
        parties.sender.expose_secret(),
        parties.receiver_id.as_str(),
        upload_token,
        "",
    ] {
        let status = post(&client, &path, presented, b"").await;
        assert_eq!(status, Status::Forbidden);
    }
    assert!(transfer_remains(
        &state,
        &session_id,
        &authorized.transfer_id
    )?);
    assert_eq!(dir.files(), 1);
    Ok(())
}

#[tokio::test]
async fn an_interrupted_download_can_be_retried() -> TestResult {
    let dir = TempDir::new("retried");
    let client = client(&dir.0).await?;
    let state = state(&client)?;
    let (session_id, authorized, parties) = parties(&state)?;
    let token = authorized.upload_token.expose_secret();
    let path = authorized.upload_url.as_str();
    post(&client, path, token, b"12345678").await;
    let id = &authorized.transfer_id;

    // Stopped part way, then after the last byte but before the end.
    for read in [4, 8] {
        let mut body = stream(&state, &session_id, id).await?;
        body.read_exact(&mut vec![0_u8; read]).await?;
        drop(body);
        assert!(transfer_remains(&state, &session_id, id)?, "{read}");
        assert_eq!(dir.files(), 1, "{read}");
    }

    let path = path.replace("/upload", "/download");
    let response = download(&client, &path, parties.receiver.expose_secret()).await;
    assert_eq!(response.into_bytes().await, Some(b"12345678".to_vec()));
    assert!(!transfer_remains(&state, &session_id, id)?);
    assert_eq!(dir.files(), 0);
    Ok(())
}

#[tokio::test]
async fn a_revoked_delivery_fails_the_stream() -> TestResult {
    let dir = TempDir::new("revoked");
    let client = client(&dir.0).await?;
    let state = state(&client)?;
    let (session_id, authorized) = authorized(&state)?;
    let token = authorized.upload_token.expose_secret();
    post(&client, authorized.upload_url.as_str(), token, b"12345678").await;
    let id = &authorized.transfer_id;

    let mut body = stream(&state, &session_id, id).await?;
    let mut first = [0_u8; 4];
    body.read_exact(&mut first).await?;
    state.transfer_store().ok_or("store")?.delete(id);
    assert!(body.read_exact(&mut first).await.is_err());
    assert_eq!(dir.files(), 0);
    Ok(())
}

async fn download<'c>(client: &'c Client, path: &str, credential: &str) -> LocalResponse<'c> {
    client
        .post(path.to_owned())
        .header(Header::new("Host", "127.0.0.1:8787"))
        .header(Header::new("Authorization", format!("Bearer {credential}")))
        .dispatch()
        .await
}

#[tokio::test]
async fn a_transfer_runs_from_request_to_deleted_file() -> TestResult {
    let dir = TempDir::new("end-to-end");
    let client = client(&dir.0).await?;
    let state = state(&client)?;
    let digest = Sha256Digest::parse_hex(DIGEST)?;
    let (session_id, authorized, mut parties) = parties_declaring(&state, SIZE, Some(digest))?;
    events(&mut parties.receiver_updates)?;
    let token = authorized.upload_token.expose_secret();
    let path = authorized.upload_url.as_str();
    assert_eq!(
        post(&client, path, token, b"12345678").await,
        Status::Accepted
    );
    let ready = events(&mut parties.receiver_updates)?
        .into_iter()
        .find_map(|event| match event {
            ServerEvent::Transfer(TransferEvent::Ready(ready)) => Some(ready),
            _ => None,
        })
        .ok_or("file.ready")?;
    assert_eq!(ready.sha256, Some(digest));

    let credential = parties.receiver.expose_secret();
    let response = download(&client, ready.download_url.as_str(), credential).await;
    assert_eq!(response.status(), Status::Ok);
    for (name, value) in [
        ("Content-Type", "application/octet-stream"),
        ("X-Content-Type-Options", "nosniff"),
        ("Cache-Control", "no-store"),
    ] {
        assert_eq!(response.headers().get_one(name), Some(value), "{name}");
    }
    let disposition = response.headers().get_one("Content-Disposition");
    assert!(disposition.is_some_and(|v| v.starts_with("attachment; filename=")));
    assert_eq!(response.into_bytes().await, Some(b"12345678".to_vec()));

    for updates in [&mut parties.sender_updates, &mut parties.receiver_updates] {
        assert!(events(updates)?
            .iter()
            .any(|e| matches!(e, ServerEvent::Transfer(TransferEvent::Complete(_)))));
    }
    assert!(!transfer_remains(
        &state,
        &session_id,
        &authorized.transfer_id
    )?);
    assert_eq!(dir.files(), 0);
    Ok(())
}

#[tokio::test]
async fn a_digest_mismatch_fails_the_transfer_and_deletes_the_file() -> TestResult {
    let dir = TempDir::new("mismatch");
    let client = client(&dir.0).await?;
    let state = state(&client)?;
    let digest = Sha256Digest::parse_hex(DIGEST)?;
    let (session_id, authorized, mut parties) = parties_declaring(&state, SIZE, Some(digest))?;
    let token = authorized.upload_token.expose_secret();
    let path = authorized.upload_url.as_str();

    let status = post(&client, path, token, b"87654321").await;
    assert_eq!(status, Status::UnprocessableEntity);
    assert!(events(&mut parties.receiver_updates)?.iter().any(|event| {
        matches!(
            event,
            ServerEvent::Transfer(TransferEvent::Failed(failed))
                if failed.reason == TransferFailureReason::HashMismatch
        )
    }));
    assert!(!transfer_remains(
        &state,
        &session_id,
        &authorized.transfer_id
    )?);
    assert_eq!(dir.files(), 0);
    Ok(())
}

#[tokio::test]
async fn a_stalled_upload_times_out() -> TestResult {
    let dir = TempDir::new("timeout");
    let listener = rocket::Config {
        port: 0,
        log_level: rocket::config::LogLevel::Off,
        ..rocket::Config::debug_default()
    };
    let (launched, liftoff) = tokio::sync::oneshot::channel();
    let rocket = build_server(options(&dir.0, Some("1"))?)
        .configure(listener)
        .attach(AdHoc::on_liftoff("test listener", move |rocket| {
            Box::pin(async move {
                let state = rocket.state::<ServiceState>().cloned();
                let _ = launched.send((rocket.config().port, rocket.shutdown(), state));
            })
        }));
    let server = tokio::spawn(rocket.launch());
    let (port, shutdown, state) = tokio::time::timeout(Duration::from_secs(20), liftoff).await??;
    let state = state.ok_or("state")?;
    // Rocket reads the first bytes of a body before routing the request, so
    // the body must stall after them.
    let (session_id, authorized, _) = parties_declaring(&state, 32, None)?;

    let mut socket = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await?;
    let head = format!(
        "POST {} HTTP/1.1\r\nHost: 127.0.0.1:8787\r\nAuthorization: Bearer {}\r\n\
         Content-Length: 32\r\nConnection: close\r\n\r\n0123456789abcdef",
        authorized.upload_url.as_str(),
        authorized.upload_token.expose_secret()
    );
    socket.write_all(head.as_bytes()).await?;
    let mut status = [0_u8; 12];
    tokio::time::timeout(Duration::from_secs(20), socket.read_exact(&mut status)).await??;
    assert_eq!(&status, b"HTTP/1.1 408");
    assert!(!transfer_remains(
        &state,
        &session_id,
        &authorized.transfer_id
    )?);
    assert_eq!(dir.files(), 0);

    drop(socket);
    shutdown.notify();
    server.await??;
    Ok(())
}

#[test]
fn startup_removes_only_leftover_storage_files() -> TestResult {
    let dir = TempDir::new("leftovers");
    let leftover = dir.0.join(format!("upload-{:032x}.part", 1));
    let others = [
        dir.0.join("notes.part"),
        dir.0.join("upload-1.part"),
        dir.0.join("nested").join(format!("upload-{:032x}.part", 2)),
    ];
    fs::create_dir_all(dir.0.join("nested"))?;
    for path in others.iter().chain([&leftover]) {
        fs::write(path, b"x")?;
    }

    let first = TransferStore::new(&dir.0);
    assert!(!leftover.exists());
    assert!(others.iter().all(|path| path.exists()));

    // While a store is running, another one removes nothing.
    fs::write(&leftover, b"x")?;
    let second = TransferStore::new(&dir.0);
    assert!(leftover.exists());
    drop((first, second));
    let _third = TransferStore::new(&dir.0);
    assert!(!leftover.exists());
    Ok(())
}

#[tokio::test]
async fn a_departed_receiver_leaves_no_file() -> TestResult {
    let dir = TempDir::new("departed");
    let client = client(&dir.0).await?;
    let state = state(&client)?;
    let (session_id, authorized, parties) = parties(&state)?;
    let token = authorized.upload_token.expose_secret();
    let path = authorized.upload_url.as_str();
    post(&client, path, token, b"12345678").await;
    assert_eq!(dir.files(), 1);

    let receiver = ConnectionBinding::Participant {
        session_id: session_id.clone(),
        participant_id: parties.receiver_id,
    };
    let left = execute(
        &state,
        2,
        receiver,
        Some(&session_id),
        SessionCommand::Leave(SessionLeave {}),
    )?;
    state.finish_transition(left);
    assert_eq!(dir.files(), 0);
    assert!(!transfer_remains(
        &state,
        &session_id,
        &authorized.transfer_id
    )?);
    Ok(())
}

#[test]
fn a_file_name_cannot_extend_the_disposition_header() {
    assert_eq!(
        content_disposition("a\"; é.txt"),
        "attachment; filename=\"a__ _.txt\"; filename*=UTF-8''a%22%3B%20%C3%A9.txt"
    );
}
