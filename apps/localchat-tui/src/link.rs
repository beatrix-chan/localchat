//! Protocol state of the client's session connection.
//!
//! [`SessionLink`] wraps commands from the model in version 1 envelopes. It
//! adds a fresh request identifier to every command and the session
//! identifier the server issued, and it keeps the reconnect credential from
//! `session.created` or `session.joined`. Every value it keeps comes from a
//! server envelope; the client never invents a session or identity.

use skeleton_core::identity::DisplayName;
use skeleton_core::protocol::identity::RequestedDisplayName;
use skeleton_core::protocol::session::{
    SessionCommand, SessionCreate, SessionEvent, SessionJoin, SessionReconnect,
};
use skeleton_core::{
    ClientEnvelope, ClientEvent, Envelope, JsonCodec, Pin, ProtocolCodec, ProtocolError,
    RandomError, RandomSource, Realm, ReconnectCredential, RequestId, ServerEnvelope, ServerEvent,
    SessionId,
};
use thiserror::Error;

/// The only realm LocalChat TUI creates or joins.
pub const REALM: Realm = Realm::LocalNetwork;

/// Why a command could not be prepared.
#[derive(Debug, Error)]
pub enum LinkError {
    /// The command needs a session, and there is none.
    #[error("not in a session")]
    NoSession,
    /// Reconnection needs server-issued connection state, and there is none.
    #[error("no server-issued connection state to reconnect with")]
    NoCredential,
    /// The secure random source failed while drawing a request identifier.
    #[error(transparent)]
    Random(#[from] RandomError),
    /// The envelope broke a protocol rule or could not be encoded.
    #[error(transparent)]
    Protocol(#[from] ProtocolError),
}

/// The session the connection addresses and how to restore it.
#[derive(Debug, Default)]
pub struct SessionLink {
    session: Option<SessionId>,
    credential: Option<ReconnectCredential>,
}

impl SessionLink {
    /// A link with no session.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Builds `session.create` for `display_name`.
    pub fn create(
        display_name: &DisplayName,
        random: &mut dyn RandomSource,
    ) -> Result<ClientEnvelope, LinkError> {
        let command = SessionCommand::Create(SessionCreate {
            realm: REALM,
            display_name: RequestedDisplayName::new(display_name.as_str()),
        });
        envelope(None, ClientEvent::Session(command), random)
    }

    /// Builds `session.join` with the host's PIN and `display_name`.
    pub fn join(
        pin: Pin,
        display_name: &DisplayName,
        random: &mut dyn RandomSource,
    ) -> Result<ClientEnvelope, LinkError> {
        let command = SessionCommand::Join(SessionJoin {
            realm: REALM,
            pin,
            display_name: RequestedDisplayName::new(display_name.as_str()),
        });
        envelope(None, ClientEvent::Session(command), random)
    }

    /// Builds `session.reconnect` with the stored credential.
    pub fn reconnect(&self, random: &mut dyn RandomSource) -> Result<ClientEnvelope, LinkError> {
        let session = self.session.clone().ok_or(LinkError::NoSession)?;
        let credential = self.credential.clone().ok_or(LinkError::NoCredential)?;
        let command = SessionCommand::Reconnect(SessionReconnect {
            realm: REALM,
            reconnect_credential: credential,
        });
        envelope(Some(session), ClientEvent::Session(command), random)
    }

    /// Wraps a command from the model for the current session.
    pub fn command(
        &self,
        event: ClientEvent,
        random: &mut dyn RandomSource,
    ) -> Result<ClientEnvelope, LinkError> {
        let session = self.session.clone().ok_or(LinkError::NoSession)?;
        envelope(Some(session), event, random)
    }

    /// Records the session and credential from `session.created` or
    /// `session.joined`. Other envelopes change nothing.
    pub fn observe(&mut self, envelope: &ServerEnvelope) {
        let credential = match envelope.event() {
            ServerEvent::Session(SessionEvent::Created(created)) => &created.reconnect_credential,
            ServerEvent::Session(SessionEvent::Joined(joined)) => &joined.reconnect_credential,
            _ => return,
        };
        if let Some(session) = envelope.session() {
            self.session = Some(session.clone());
            self.credential = Some(credential.clone());
        }
    }

    /// Returns the current reconnect credential, which also authorizes this
    /// participant's file downloads.
    #[must_use]
    pub const fn credential(&self) -> Option<&ReconnectCredential> {
        self.credential.as_ref()
    }

    /// Returns the session the server admitted this client to.
    #[cfg(test)]
    #[must_use]
    pub const fn session(&self) -> Option<&SessionId> {
        self.session.as_ref()
    }

    /// Returns whether `envelope` belongs to a session other than the one
    /// this link is in. Such events are ignored, as the browser client does.
    /// `session.created` and `session.joined` are never ignored, because
    /// they start a session.
    #[must_use]
    pub fn addressed_elsewhere(&self, envelope: &ServerEnvelope) -> bool {
        let starts_session = matches!(
            envelope.event(),
            ServerEvent::Session(SessionEvent::Created(_) | SessionEvent::Joined(_))
        );
        match (&self.session, envelope.session()) {
            (Some(current), Some(addressed)) => !starts_session && current != addressed,
            _ => false,
        }
    }

    /// Returns whether the link holds what `session.reconnect` needs.
    #[must_use]
    pub const fn can_reconnect(&self) -> bool {
        self.session.is_some() && self.credential.is_some()
    }

    /// Forgets the session and credential.
    pub fn clear(&mut self) {
        self.session = None;
        self.credential = None;
    }
}

/// Encodes `envelope` as the text of one WebSocket message.
pub fn encode(codec: &JsonCodec, envelope: &ClientEnvelope) -> Result<String, LinkError> {
    let bytes = codec.encode_client(envelope)?;
    String::from_utf8(bytes).map_err(|_| ProtocolError::MalformedMessage { field: None }.into())
}

fn envelope(
    session: Option<SessionId>,
    event: ClientEvent,
    random: &mut dyn RandomSource,
) -> Result<ClientEnvelope, LinkError> {
    let request_id = RequestId::generate(random)?;
    Ok(Envelope::new(session, Some(request_id), event)?)
}

#[cfg(test)]
mod tests {
    use super::{encode, LinkError, SessionLink, REALM};
    use skeleton_core::identity::{validate_display_name, NamePolicy};
    use skeleton_core::protocol::chat::{ChatCommand, ChatSend, MessageContent};
    use skeleton_core::protocol::presence::PresenceSnapshot;
    use skeleton_core::protocol::session::SessionClosed;
    use skeleton_core::protocol::session::{
        SessionCapabilities, SessionCommand, SessionCreated, SessionEvent, SessionSnapshot,
    };
    use skeleton_core::{
        ClientEvent, DecodeOutcome, Envelope, EventType, JsonCodec, ParticipantId, Pin,
        ProtocolCodec, ReconnectCredential, RequestId, ServerEnvelope, ServerEvent, SessionId,
    };
    use skeleton_server::OsRandomSource;
    use std::error::Error;

    type TestResult = Result<(), Box<dyn Error>>;

    fn created(session: &SessionId) -> Result<ServerEnvelope, Box<dyn Error>> {
        let mut random = OsRandomSource;
        let event = ServerEvent::Session(SessionEvent::Created(SessionCreated {
            participant_id: ParticipantId::generate(&mut random)?,
            pin: Pin::new("012345")?,
            reconnect_credential: ReconnectCredential::new("credential-value")?,
            session: SessionSnapshot {
                realm: REALM,
                capabilities: SessionCapabilities::default(),
                presence: PresenceSnapshot {
                    participants: Vec::new(),
                    pending_joins: Vec::new(),
                },
            },
        }));
        Ok(Envelope::new(
            Some(session.clone()),
            Some(RequestId::generate(&mut random)?),
            event,
        )?)
    }

    fn chat() -> ClientEvent {
        ClientEvent::Chat(ChatCommand::Send(ChatSend {
            content: MessageContent::new("hello"),
        }))
    }

    #[test]
    fn create_and_join_have_no_session_and_a_fresh_request_id() -> TestResult {
        let mut random = OsRandomSource;
        let name = validate_display_name("brave-otter-42", &NamePolicy::DEFAULT)?;
        let create = SessionLink::create(&name, &mut random)?;
        let join = SessionLink::join(Pin::new("000042")?, &name, &mut random)?;
        assert_eq!(create.event_type(), EventType::SessionCreate);
        assert_eq!(join.event_type(), EventType::SessionJoin);
        for envelope in [&create, &join] {
            assert_eq!(envelope.session(), None);
            assert!(envelope.request_id().is_some());
        }
        assert_ne!(create.request_id(), join.request_id());
        match create.event() {
            ClientEvent::Session(SessionCommand::Create(command)) => {
                assert_eq!(command.realm, REALM);
            }
            other => return Err(format!("unexpected {other:?}").into()),
        }

        let codec = JsonCodec::default();
        let text = encode(&codec, &join)?;
        assert!(text.contains("\"type\":\"session.join\""), "{text}");
        let decoded = codec.decode_client(text.as_bytes())?;
        assert_eq!(decoded, DecodeOutcome::Known(join));
        Ok(())
    }

    #[test]
    fn commands_need_a_session_issued_by_the_server() -> TestResult {
        let mut random = OsRandomSource;
        let mut link = SessionLink::new();
        assert!(matches!(
            link.command(chat(), &mut random),
            Err(LinkError::NoSession)
        ));
        assert!(!link.can_reconnect());

        let session = SessionId::generate(&mut random)?;
        link.observe(&created(&session)?);
        assert_eq!(link.session(), Some(&session));
        assert!(link.can_reconnect());

        let command = link.command(chat(), &mut random)?;
        assert_eq!(command.session(), Some(&session));
        assert_eq!(command.event_type(), EventType::ChatSend);

        let reconnect = link.reconnect(&mut random)?;
        assert_eq!(reconnect.session(), Some(&session));
        match reconnect.event() {
            ClientEvent::Session(SessionCommand::Reconnect(command)) => {
                assert_eq!(
                    command.reconnect_credential.expose_secret(),
                    "credential-value"
                );
            }
            other => return Err(format!("unexpected {other:?}").into()),
        }

        link.clear();
        assert_eq!(link.session(), None);
        assert!(matches!(
            link.reconnect(&mut random),
            Err(LinkError::NoSession)
        ));
        Ok(())
    }

    #[test]
    fn other_server_events_do_not_bind_a_session() -> TestResult {
        let mut random = OsRandomSource;
        let mut link = SessionLink::new();
        let session = SessionId::generate(&mut random)?;
        let closed = Envelope::new(
            Some(session),
            None,
            ServerEvent::Session(SessionEvent::Closed(SessionClosed {})),
        )?;
        link.observe(&closed);
        assert_eq!(link.session(), None);
        Ok(())
    }
}
