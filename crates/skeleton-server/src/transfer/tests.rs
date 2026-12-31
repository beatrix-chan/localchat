use super::download::{content_disposition, DeliveryStream};
use super::TransferStore;
use crate::config::{keys, ValidatedConfig};
use crate::registry::{Committed, ConnectionUpdate};
use crate::{build_server, ServerOptions, ServiceState, SessionSubscription, Supervisor};
use rocket::http::{Header, Status};
use rocket::local::asynchronous::Client;
use skeleton_core::protocol::identity::RequestedDisplayName;
use skeleton_core::protocol::session::{
    JoinDecision, SessionCommand, SessionCreate, SessionEvent, SessionJoin, SessionLeave,
};
use skeleton_core::protocol::transfer::{
    FileAuthorized, FileRequest, TransferCommand, TransferEvent, TransferReference,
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
use tokio::io::AsyncReadExt;

type TestResult = Result<(), Box<dyn Error>>;

const SIZE: u64 = 8;

/// A per-test directory that is removed when dropped.
struct TempDir(PathBuf);

impl TempDir {
    fn new(test: &str) -> Self {
        let name = format!("localchat-transfer-{}-{test}", std::process::id());
        Self(std::env::temp_dir().join(name))
    }

    fn files(&self) -> usize {
        fs::read_dir(&self.0).map_or(0, Iterator::count)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

async fn client(dir: &Path) -> Result<Client, Box<dyn Error>> {
    let dir = dir.to_str().ok_or("temporary path")?.to_owned();
    let config = ValidatedConfig::from_lookup(Realm::LocalNetwork, &|key| match key {
        keys::FILE_TRANSFER_ENABLED => Some("true".to_owned()),
        keys::TRANSFER_DIR => Some(dir.clone()),
        _ => None,
    })?;
    Ok(Client::tracked(build_server(ServerOptions::new(config))).await?)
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
        size_bytes: SIZE,
        sha256: None,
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
    let names: Vec<_> = fs::read_dir(&dir.0)?.collect::<Result<_, _>>()?;
    assert_eq!(names.len(), 1);
    assert!(!names[0].file_name().to_string_lossy().contains("notes"));
    assert_eq!(fs::read(names[0].path())?, b"12345678");

    Supervisor::new(state).shut_down().await;
    assert_eq!(dir.files(), 0);
    Ok(())
}

#[tokio::test]
async fn wrong_sizes_and_bad_tokens_fail_the_transfer_and_leave_no_file() -> TestResult {
    for (test, body, status) in [
        ("long", &b"123456789"[..], Status::PayloadTooLarge),
        ("short", &b"1234"[..], Status::BadRequest),
        ("token", &b"12345678"[..], Status::Forbidden),
    ] {
        let dir = TempDir::new(test);
        let client = client(&dir.0).await?;
        let state = state(&client)?;
        let (session_id, authorized) = authorized(&state)?;
        let token = authorized.upload_token.expose_secret();
        let presented = if test == "token" { "wrong" } else { token };
        let path = authorized.upload_url.as_str();

        assert_eq!(post(&client, path, presented, body).await, status, "{test}");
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

/// Claims the stored upload as the download route would. The route itself
/// cannot reach this: Core has no way yet to mark an upload verified.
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

    // The receiver is refused too, because the upload is not verified.
    for presented in [
        parties.receiver.expose_secret(),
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
async fn an_ended_delivery_deletes_the_transfer_and_file() -> TestResult {
    for (test, revoke) in [("abandoned", false), ("revoked", true)] {
        let dir = TempDir::new(test);
        let client = client(&dir.0).await?;
        let state = state(&client)?;
        let (session_id, authorized) = authorized(&state)?;
        let token = authorized.upload_token.expose_secret();
        let path = authorized.upload_url.as_str();
        post(&client, path, token, b"12345678").await;
        let id = &authorized.transfer_id;

        let mut body = stream(&state, &session_id, id).await?;
        let mut first = [0_u8; 4];
        body.read_exact(&mut first).await?;
        assert_eq!(&first, b"1234");
        if revoke {
            state.transfer_store().ok_or("store")?.revoke(id);
            assert!(body.read_exact(&mut first).await.is_err());
        }
        drop(body);

        assert!(!transfer_remains(&state, &session_id, id)?, "{test}");
        assert_eq!(dir.files(), 0, "{test}");
    }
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
