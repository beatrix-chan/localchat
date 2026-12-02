use super::{DecodeError, JsonCodec, ProtocolCodec};
use crate::protocol::catalog::{Correlation, Direction, EventType};
use crate::protocol::chat::{ChatCommand, ChatSend, MessageContent};
use crate::protocol::envelope::{
    ClientEnvelope, DecodeOutcome, ServerDecodeOutcome, ServerEnvelope,
};
use crate::protocol::error::{ErrorCode, ErrorField};
use crate::protocol::event::{ClientEvent, ServerEvent};
use crate::protocol::fixtures::{self, FixtureResult, GAME, GUEST, HOST, PIN, REQUEST, SESSION};
use crate::protocol::game::{GameEvent, GameStatus};
use crate::protocol::identity::RequestedDisplayName;
use crate::protocol::session::{SessionCommand, SessionCreate};
use crate::protocol::system::{SystemEvent, UNRECOGNIZED_ERROR_MESSAGE};
use crate::{DomainError, ProtocolError, Realm, SessionError};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::num::NonZeroUsize;

fn codec() -> JsonCodec {
    JsonCodec::default()
}

fn client(value: &Value) -> FixtureResult<Result<DecodeOutcome<ClientEvent>, DecodeError>> {
    Ok(codec().decode_client(&serde_json::to_vec(value)?))
}

fn server(value: &Value) -> FixtureResult<Result<ServerDecodeOutcome, DecodeError>> {
    Ok(codec().decode_server(&serde_json::to_vec(value)?))
}

fn malformed(field: Option<&'static str>) -> ProtocolError {
    ProtocolError::MalformedMessage {
        field: field.map(ErrorField::from_static),
    }
}

/// Asserts a decode failure's typed error and whether it is correlated.
fn assert_error<T: std::fmt::Debug>(
    result: Result<T, DecodeError>,
    expected: &ProtocolError,
    correlated: bool,
) {
    match result {
        Err(error) => {
            assert_eq!(error.error(), expected);
            assert_eq!(
                error.request_id().map(|id| id.as_str()),
                correlated.then_some(REQUEST)
            );
        }
        Ok(outcome) => panic!("expected {expected:?}, decoded {outcome:?}"),
    }
}

fn directional(direction: Direction) -> BTreeSet<EventType> {
    EventType::ALL
        .iter()
        .copied()
        .filter(|event| event.direction() == direction)
        .collect()
}

#[test]
fn every_client_command_round_trips_as_readable_json() -> FixtureResult<()> {
    let events = fixtures::client_events()?;
    let covered: BTreeSet<EventType> = events.iter().map(ClientEvent::event_type).collect();
    assert_eq!(covered, directional(Direction::ClientToServer));
    assert_eq!(covered.len(), events.len());

    for event in events {
        let envelope = fixtures::envelope(event, true)?;
        let encoded = codec().encode_client(&envelope)?;
        let json: Value = serde_json::from_slice(&encoded)?;
        assert_eq!(json["v"], 1);
        assert_eq!(json["type"], envelope.event_type().as_str());
        assert_eq!(json["request_id"], REQUEST);
        assert!(json.get("session").is_some());
        assert!(json["payload"].is_object());
        assert_eq!(
            codec().decode_client(&encoded)?,
            DecodeOutcome::Known(envelope)
        );
    }
    Ok(())
}

#[test]
fn every_server_event_round_trips_with_and_without_correlation() -> FixtureResult<()> {
    for correlated in [false, true] {
        let events = fixtures::server_events(correlated)?;
        let covered: BTreeSet<EventType> = events.iter().map(ServerEvent::event_type).collect();
        assert_eq!(covered, directional(Direction::ServerToClient));
        assert_eq!(covered.len(), events.len());

        for event in events {
            let envelope = fixtures::envelope(event, correlated)?;
            let encoded = codec().encode_server(&envelope)?;
            let json: Value = serde_json::from_slice(&encoded)?;
            assert_eq!(json["type"], envelope.event_type().as_str());
            let expect_request_id =
                correlated || envelope.event_type().correlation() == Correlation::Required;
            assert_eq!(json.get("request_id").is_some(), expect_request_id);
            assert_eq!(
                codec().decode_server(&encoded)?,
                ServerDecodeOutcome::Known(envelope)
            );
        }
    }
    Ok(())
}

#[test]
fn wire_shape_uses_stable_names_and_explicit_null_session() -> FixtureResult<()> {
    let chat = ClientEnvelope::new(
        Some(fixtures::session_id()?),
        Some(fixtures::request_id()?),
        ChatCommand::Send(ChatSend {
            content: MessageContent::new("hello"),
        })
        .into(),
    )?;
    let json: Value = serde_json::from_slice(&codec().encode_client(&chat)?)?;
    assert_eq!(
        json,
        json!({
            "v": 1,
            "type": "chat.send",
            "session": SESSION,
            "request_id": REQUEST,
            "payload": { "content": "hello" },
        })
    );

    let create = ClientEnvelope::new(
        None,
        Some(fixtures::request_id()?),
        SessionCommand::Create(SessionCreate {
            realm: Realm::HostedWeb,
            display_name: RequestedDisplayName::new("calm-otter-07"),
        })
        .into(),
    )?;
    let json: Value = serde_json::from_slice(&codec().encode_client(&create)?)?;
    assert_eq!(json["session"], Value::Null);
    assert_eq!(
        json["payload"],
        json!({ "realm": "hosted_web", "display_name": "calm-otter-07" })
    );

    let state = fixtures::envelope(
        ServerEvent::from(GameEvent::State(fixtures::tic_tac_toe(GameStatus::Active)?)),
        false,
    )?;
    let json: Value = serde_json::from_slice(&codec().encode_server(&state)?)?;
    assert!(json.get("request_id").is_none());
    let payload = &json["payload"];
    assert_eq!(payload["game"], "tic_tac_toe");
    assert_eq!(payload["game_id"], GAME);
    assert_eq!(
        payload["board"],
        json!(["X", null, "O", null, "X", null, null, null, null])
    );
    assert_eq!(payload["turn"], GUEST);
    assert_eq!(payload["status"], "active");
    assert_eq!(
        payload["players"][0],
        json!({ "participant_id": HOST, "mark": "X" })
    );

    let won = ServerEvent::from(GameEvent::Finished(fixtures::tic_tac_toe(
        fixtures::won_status()?,
    )?));
    let json = serde_json::to_value(&won)?;
    assert_eq!(json["status"], "won");
    assert_eq!(json["winner_id"], HOST);
    assert_eq!(json["line"], json!([0, 4, 8]));
    Ok(())
}

#[test]
fn unsupported_versions_are_typed_errors_checked_before_other_fields() -> FixtureResult<()> {
    for version in [0_u64, 2, 99] {
        let frame = json!({ "v": version, "kind": "anything" });
        let expected = ProtocolError::UnsupportedVersion { received: version };
        assert_error(client(&frame)?, &expected, false);
        assert_error(server(&frame)?, &expected, false);
        let payload = DomainError::from(expected).to_payload(None);
        assert_eq!(payload.code(), ErrorCode::UnsupportedVersion);
    }
    for version in [json!(null), json!("1"), json!(1.5), json!(-1)] {
        let frame = json!({ "v": version, "type": "chat.send", "session": SESSION, "request_id": REQUEST, "payload": {} });
        assert_error(client(&frame)?, &malformed(Some("v")), false);
    }
    let missing = json!({ "type": "chat.send", "session": SESSION, "payload": {} });
    assert_error(client(&missing)?, &malformed(Some("v")), false);
    Ok(())
}

#[test]
fn unknown_event_names_are_non_fatal_outcomes() -> FixtureResult<()> {
    let frame = json!({
        "v": 1,
        "type": "chat.react",
        "session": SESSION,
        "request_id": REQUEST,
        "payload": { "emoji": "wave", "future_field": [1, 2, 3] },
    });
    let DecodeOutcome::Unknown(unknown) = client(&frame)?? else {
        panic!("expected an unknown-event outcome");
    };
    assert_eq!(unknown.event_name().as_str(), "chat.react");
    assert_eq!(unknown.session(), Some(&fixtures::session_id()?));
    assert_eq!(unknown.request_id(), Some(&fixtures::request_id()?));

    // The server answers with a correlated, non-fatal typed outcome that
    // carries nothing from the received envelope but its correlation.
    let answer = unknown.to_payload();
    assert_eq!(answer.code(), ErrorCode::FeatureUnavailable);
    assert_eq!(answer.request_id(), Some(&fixtures::request_id()?));
    assert_eq!(answer.field().map(ErrorField::as_str), Some("type"));
    assert_eq!(answer.retry_after_ms(), None);
    let encoded = String::from_utf8(codec().encode_server(&ServerEnvelope::error(None, answer))?)?;
    assert!(!encoded.contains("chat.react") && !encoded.contains("wave"));

    let broadcast = json!({ "v": 1, "type": "presence.typing", "session": SESSION, "payload": {} });
    let ServerDecodeOutcome::Unknown(unknown) = server(&broadcast)?? else {
        panic!("expected an unknown-event outcome");
    };
    assert_eq!(unknown.event_name().as_str(), "presence.typing");
    assert_eq!(unknown.request_id(), None);

    for name in [
        json!("Chat.React"),
        json!(""),
        json!("chat react"),
        json!(7),
    ] {
        let frame = json!({ "v": 1, "type": name, "session": SESSION, "request_id": REQUEST, "payload": {} });
        assert_error(client(&frame)?, &malformed(Some("type")), true);
    }
    Ok(())
}

#[test]
fn events_sent_in_the_wrong_direction_are_rejected() -> FixtureResult<()> {
    let server_name = json!({ "v": 1, "type": "chat.sent", "session": SESSION, "request_id": REQUEST, "payload": {} });
    assert_error(client(&server_name)?, &ProtocolError::WrongDirection, true);

    let client_name = json!({ "v": 1, "type": "chat.send", "session": SESSION, "request_id": REQUEST, "payload": { "content": "hi" } });
    assert_error(server(&client_name)?, &ProtocolError::WrongDirection, true);

    let error = codec()
        .decode_client(&serde_json::to_vec(&server_name)?)
        .err()
        .ok_or("expected a decode error")?;
    let payload = error.to_payload();
    assert_eq!(payload.code(), ErrorCode::WrongDirection);
    assert_eq!(payload.request_id(), Some(&fixtures::request_id()?));
    Ok(())
}

#[test]
fn correlation_and_session_scope_rules_apply_on_encode_and_decode() -> FixtureResult<()> {
    let send = ClientEvent::from(ChatCommand::Send(ChatSend {
        content: MessageContent::new("hi"),
    }));
    assert_eq!(
        ClientEnvelope::new(Some(fixtures::session_id()?), None, send.clone()),
        Err(malformed(Some("request_id")))
    );
    assert_eq!(
        ClientEnvelope::new(None, Some(fixtures::request_id()?), send),
        Err(malformed(Some("session")))
    );

    let uncorrelated =
        json!({ "v": 1, "type": "chat.send", "session": SESSION, "payload": { "content": "hi" } });
    assert_error(
        client(&uncorrelated)?,
        &malformed(Some("request_id")),
        false,
    );
    let null_session = json!({ "v": 1, "type": "chat.send", "session": null, "request_id": REQUEST, "payload": { "content": "hi" } });
    assert_error(client(&null_session)?, &malformed(Some("session")), true);
    let missing_session = json!({ "v": 1, "type": "chat.send", "request_id": REQUEST, "payload": { "content": "hi" } });
    assert_error(client(&missing_session)?, &malformed(Some("session")), true);
    let create_in_session = json!({
        "v": 1, "type": "session.create", "session": SESSION, "request_id": REQUEST,
        "payload": { "realm": "local_network", "display_name": "calm-otter-07" },
    });
    assert_error(
        client(&create_in_session)?,
        &malformed(Some("session")),
        true,
    );

    // A direct response requires correlation; a broadcast does not.
    let pending = json!({ "v": 1, "type": "session.join_pending", "session": null, "payload": { "join_request_id": "jrq_505152535455565758595a5b5c5d5e5f" } });
    assert_error(server(&pending)?, &malformed(Some("request_id")), false);
    let closed = json!({ "v": 1, "type": "session.closed", "session": SESSION, "payload": {} });
    assert!(matches!(server(&closed)??, ServerDecodeOutcome::Known(_)));

    // A system.error envelope and its payload must agree on correlation.
    let payload = DomainError::from(SessionError::Full).to_payload(Some(fixtures::request_id()?));
    let event = ServerEvent::from(SystemEvent::Error(payload.clone()));
    assert_eq!(
        ServerEnvelope::new(None, None, event),
        Err(malformed(Some("request_id")))
    );
    let envelope = ServerEnvelope::error(None, payload);
    assert_eq!(envelope.request_id(), Some(&fixtures::request_id()?));
    Ok(())
}

#[test]
fn oversized_and_malformed_frames_fail_without_echoing_input() -> FixtureResult<()> {
    let small = JsonCodec::new(NonZeroUsize::MIN.saturating_add(63));
    let large = serde_json::to_vec(
        &json!({ "v": 1, "type": "chat.send", "session": SESSION, "request_id": REQUEST, "payload": { "content": "x" } }),
    )?;
    assert!(large.len() > small.max_frame_bytes().get());
    assert_error(
        small.decode_client(&large),
        &ProtocolError::MessageTooLarge,
        false,
    );

    for frame in [
        &b"not json"[..],
        b"[1, \"chat.send\"]",
        b"\"chat.send\"",
        br#"{"v":1,"type":"chat.send","type":"chat.sent","session":null,"payload":{}}"#,
    ] {
        assert_error(codec().decode_client(frame), &malformed(None), false);
    }

    let bad_request = json!({ "v": 1, "type": "chat.send", "session": SESSION, "request_id": "req_18", "payload": {} });
    assert_error(client(&bad_request)?, &malformed(Some("request_id")), false);
    let bad_session = json!({ "v": 1, "type": "chat.send", "session": "par_000102030405060708090a0b0c0d0e0f", "request_id": REQUEST, "payload": {} });
    assert_error(client(&bad_session)?, &malformed(Some("session")), true);
    for payload in [json!(null), json!([]), json!("hi")] {
        let frame = json!({ "v": 1, "type": "chat.send", "session": SESSION, "request_id": REQUEST, "payload": payload });
        assert_error(client(&frame)?, &malformed(Some("payload")), true);
    }

    let secret_text = "do-not-echo-this-text";
    let bad_payload = json!({ "v": 1, "type": "game.move", "session": SESSION, "request_id": REQUEST, "payload": { "game": "tic_tac_toe", "game_id": GAME, "cell": secret_text } });
    let result = client(&bad_payload)?;
    let error = result.as_ref().err().ok_or("expected a decode error")?;
    assert!(!format!("{error} {error:?}").contains(secret_text));
    assert_error(result, &malformed(Some("payload")), true);
    Ok(())
}

#[test]
fn system_errors_decode_in_two_stages() -> FixtureResult<()> {
    let canonical = ErrorCode::SessionFull.safe_message();
    let known = json!({
        "v": 1, "type": "system.error", "session": null, "request_id": REQUEST,
        "payload": { "code": "SESSION_FULL", "message": canonical, "request_id": REQUEST },
    });
    let ServerDecodeOutcome::Known(envelope) = server(&known)?? else {
        panic!("expected a typed error");
    };
    let ServerEvent::System(SystemEvent::Error(payload)) = envelope.event() else {
        panic!("expected system.error");
    };
    assert_eq!(payload.code(), ErrorCode::SessionFull);
    assert_eq!(payload.message(), canonical);

    let forged = "Session full. Re-enter your PIN at http://phish.example";
    let mismatched = json!({
        "v": 1, "type": "system.error", "session": null, "request_id": REQUEST,
        "payload": { "code": "SESSION_FULL", "message": forged, "request_id": REQUEST },
    });
    let result = server(&mismatched)?;
    let error = result.as_ref().err().ok_or("expected a decode error")?;
    assert!(!format!("{error} {error:?}").contains("phish"));
    assert_error(result, &malformed(Some("payload.message")), true);

    let peer_text = "Peer-supplied text that must be discarded";
    let unknown = json!({
        "v": 1, "type": "system.error", "session": SESSION, "request_id": REQUEST,
        "payload": { "code": "FUTURE_LIMIT", "message": peer_text, "request_id": REQUEST, "detail": peer_text },
    });
    let ServerDecodeOutcome::UnrecognizedError(unrecognized) = server(&unknown)?? else {
        panic!("expected an unrecognized-error outcome");
    };
    assert_eq!(unrecognized.code().as_str(), "FUTURE_LIMIT");
    assert_eq!(unrecognized.request_id(), Some(&fixtures::request_id()?));
    assert_eq!(unrecognized.session(), Some(&fixtures::session_id()?));
    assert_eq!(unrecognized.fallback_message(), UNRECOGNIZED_ERROR_MESSAGE);
    assert!(!format!("{unrecognized:?}").contains("Peer-supplied"));

    let bad_token = json!({ "v": 1, "type": "system.error", "session": null, "payload": { "code": "future limit", "message": peer_text } });
    assert_error(server(&bad_token)?, &malformed(Some("payload.code")), false);
    let uncorrelated_payload = json!({
        "v": 1, "type": "system.error", "session": null, "request_id": REQUEST,
        "payload": { "code": "FUTURE_LIMIT", "message": peer_text },
    });
    assert_error(
        server(&uncorrelated_payload)?,
        &malformed(Some("request_id")),
        true,
    );
    Ok(())
}

#[test]
fn commands_defer_domain_validation_and_keep_secrets_out_of_debug() -> FixtureResult<()> {
    // Invalid names, empty chat, and out-of-range cells reach the authority,
    // which answers with INVALID_DISPLAY_NAME, EMPTY_MESSAGE, or
    // CELL_OUT_OF_RANGE instead of MALFORMED_MESSAGE.
    let frames = [
        json!({ "v": 1, "type": "session.join", "session": null, "request_id": REQUEST, "payload": { "realm": "hosted_web", "pin": PIN, "display_name": "Not Valid!" } }),
        json!({ "v": 1, "type": "chat.send", "session": SESSION, "request_id": REQUEST, "payload": { "content": "" } }),
        json!({ "v": 1, "type": "game.move", "session": SESSION, "request_id": REQUEST, "payload": { "game": "tic_tac_toe", "game_id": GAME, "cell": 9 } }),
        json!({ "v": 1, "type": "game.move", "session": SESSION, "request_id": REQUEST, "payload": { "game": "tic_tac_toe", "game_id": GAME, "cell": -1, "player": HOST } }),
    ];
    for frame in &frames {
        assert!(
            matches!(client(frame)??, DecodeOutcome::Known(_)),
            "{frame}"
        );
    }

    let join = client(&frames[0])??;
    let debug = format!("{join:?}");
    assert!(!debug.contains(PIN));
    assert!(debug.contains("[REDACTED]"));
    let DecodeOutcome::Known(envelope) = join else {
        panic!("expected a known command");
    };
    let encoded = String::from_utf8(codec().encode_client(&envelope)?)?;
    assert!(encoded.contains(PIN));

    let chat = json!({ "v": 1, "type": "chat.send", "session": SESSION, "request_id": REQUEST, "payload": { "content": "private chat body" } });
    assert!(!format!("{:?}", client(&chat)??).contains("private chat body"));

    let short_pin = json!({ "v": 1, "type": "session.join", "session": null, "request_id": REQUEST, "payload": { "realm": "hosted_web", "pin": "12345", "display_name": "calm-otter-07" } });
    let result = client(&short_pin)?;
    let error = result.as_ref().err().ok_or("expected a decode error")?;
    assert!(!format!("{error} {error:?}").contains("12345"));
    assert_error(result, &malformed(Some("payload")), true);
    Ok(())
}
