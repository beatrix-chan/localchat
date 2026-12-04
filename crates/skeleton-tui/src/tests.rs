//! Model, key mapping, and rendering tests.

use crate::action::TuiEffect;
use crate::connection::{ConnectionEvent, ConnectionState};
use crate::features::{Availability, DiscoveryState, Feature, FeatureStatus, TuiFeatures};
use crate::model::{Branding, Confirmation, Focus, Modal, Screen, TuiConfig, TuiModel, Waiting};
use crate::render;
use crate::roster::RosterKey;
use crate::status::StatusLevel;
use crate::test_support::{join_request, name, participant, sent_by, snapshot, TestResult};
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::Terminal;
use skeleton_core::identity::InitialDisplayName;
use skeleton_core::protocol::chat::{ChatCommand, ChatEvent, ChatHistory};
use skeleton_core::protocol::game::{GameCommand, GameKind};
use skeleton_core::protocol::presence::{
    ConnectionStatus, ParticipantRole, PendingJoinSnapshot, PresenceEvent, PresenceSnapshot,
};
use skeleton_core::protocol::session::{
    SessionCapabilities, SessionCommand, SessionCreated, SessionEvent, SessionJoinPending,
    SessionJoined, SessionSnapshot,
};
use skeleton_core::protocol::system::{ServerShutdown, SystemEvent};
use skeleton_core::protocol::{
    ErrorCode, JsonCodec, ProtocolCodec, ServerDecodeOutcome, ServerEnvelope,
};
use skeleton_core::{
    ClientEvent, DomainError, Pin, Realm, ReconnectCredential, ServerEvent, SessionError,
};

const PIN: &str = "123456";

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn ctrl(character: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(character), KeyModifiers::CONTROL)
}

fn type_text(model: &mut TuiModel, text: &str) {
    for character in text.chars() {
        model.handle_key(key(KeyCode::Char(character)));
    }
}

fn branding() -> Branding {
    Branding {
        title: "Test App".to_owned(),
        welcome_title: "Welcome".to_owned(),
        logo: vec!["[logo]".to_owned()],
    }
}

fn model_with(features: TuiFeatures) -> Result<TuiModel, Box<dyn std::error::Error>> {
    let mut config = TuiConfig::new(Realm::LocalNetwork, branding());
    config.features = features;
    Ok(TuiModel::new(
        config,
        InitialDisplayName::Generated(name("brave-otter-42")?),
    ))
}

fn presence(pending: bool) -> Result<PresenceSnapshot, Box<dyn std::error::Error>> {
    Ok(PresenceSnapshot {
        participants: vec![
            snapshot(
                1,
                "brave-otter-42",
                ParticipantRole::Host,
                ConnectionStatus::Connected,
            )?,
            snapshot(
                2,
                "calm-fox-07",
                ParticipantRole::Member,
                ConnectionStatus::GracePeriod,
            )?,
        ],
        pending_joins: if pending {
            vec![PendingJoinSnapshot {
                join_request_id: join_request(1)?,
                display_name: name("swift-penguin-83")?,
            }]
        } else {
            Vec::new()
        },
    })
}

fn session_snapshot(realm: Realm) -> Result<SessionSnapshot, Box<dyn std::error::Error>> {
    Ok(SessionSnapshot {
        realm,
        capabilities: SessionCapabilities::default(),
        presence: presence(false)?,
    })
}

fn created(realm: Realm) -> Result<ServerEvent, Box<dyn std::error::Error>> {
    Ok(ServerEvent::Session(SessionEvent::Created(
        SessionCreated {
            participant_id: participant(1)?,
            pin: Pin::new(PIN)?,
            reconnect_credential: ReconnectCredential::new("credential")?,
            session: session_snapshot(realm)?,
        },
    )))
}

/// A model hosting a session with one member, as participant 1.
fn hosting(features: TuiFeatures) -> Result<TuiModel, Box<dyn std::error::Error>> {
    let mut model = model_with(features)?;
    model.handle_key(key(KeyCode::Enter));
    model.handle_key(key(KeyCode::Char('c')));
    model.apply_connection(ConnectionEvent::Connected);
    model.apply_server_event(created(Realm::LocalNetwork)?);
    Ok(model)
}

fn error_event(code: ErrorCode) -> ServerEvent {
    let error = match code {
        ErrorCode::JoinRejected => DomainError::from(SessionError::JoinRejected),
        _ => DomainError::from(SessionError::Closed),
    };
    ServerEvent::System(SystemEvent::Error(error.to_payload(None)))
}

fn chat_sent(number: u64, sequence: u64) -> Result<ServerEvent, Box<dyn std::error::Error>> {
    Ok(ServerEvent::Chat(ChatEvent::Sent(sent_by(
        number,
        1_000 + sequence,
        sequence,
        2,
        "calm-fox-07",
        "hello there",
    )?)))
}

fn screen_text(buffer: &Buffer) -> String {
    let area = buffer.area;
    let mut text = String::new();
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            text.push_str(buffer[(x, y)].symbol());
        }
        text.push('\n');
    }
    text
}

fn draw(
    model: &mut TuiModel,
    width: u16,
    height: u16,
) -> Result<String, Box<dyn std::error::Error>> {
    model.set_terminal_size(width, height);
    let mut terminal = Terminal::new(TestBackend::new(width, height))?;
    terminal.draw(|frame| render(frame, model))?;
    Ok(screen_text(terminal.backend().buffer()))
}

fn all_available() -> TuiFeatures {
    TuiFeatures {
        tic_tac_toe: Availability::Available,
        nearby_sessions: Availability::Available,
        file_transfer: Availability::Available,
    }
}

#[test]
fn onboarding_accepts_regenerates_and_edits_names() -> TestResult {
    let mut model = model_with(TuiFeatures::PLANNED)?;
    assert!(matches!(model.screen(), Screen::Onboarding(_)));

    let effects = model.handle_key(key(KeyCode::Char('r')));
    assert!(matches!(
        effects.as_slice(),
        [TuiEffect::GenerateDisplayName]
    ));
    model.offer_display_name(name("calm-fox-07")?);

    model.handle_key(key(KeyCode::Char('e')));
    model.handle_key(key(KeyCode::Char(' ')));
    let effects = model.handle_key(key(KeyCode::Enter));
    assert!(effects.is_empty());
    assert_eq!(
        model.status().and_then(|status| status.code()),
        Some(ErrorCode::InvalidDisplayName)
    );
    model.handle_key(key(KeyCode::Esc));

    let effects = model.handle_key(key(KeyCode::Enter));
    assert!(matches!(
        effects.as_slice(),
        [TuiEffect::PreserveDisplayName(saved)] if saved.as_str() == "calm-fox-07"
    ));
    assert_eq!(model.screen(), &Screen::Home);
    assert_eq!(model.display_name().as_str(), "calm-fox-07");
    Ok(())
}

#[test]
fn creating_a_session_enters_the_session_view_as_host() -> TestResult {
    let mut model = model_with(TuiFeatures::PLANNED)?;
    model.handle_key(key(KeyCode::Enter));
    let effects = model.handle_key(key(KeyCode::Char('c')));
    assert!(matches!(
        effects.as_slice(),
        [TuiEffect::CreateSession { display_name }] if display_name.as_str() == "brave-otter-42"
    ));
    assert_eq!(model.screen(), &Screen::Waiting(Waiting::Creating));

    model.apply_server_event(created(Realm::LocalNetwork)?);
    assert_eq!(model.screen(), &Screen::Session);
    assert!(model.is_host());
    assert_eq!(
        model
            .session()
            .and_then(|session| session.pin())
            .map(Pin::expose_secret),
        Some(PIN)
    );
    assert_eq!(
        model.status().map(|status| status.level()),
        Some(StatusLevel::Success)
    );
    Ok(())
}

#[test]
fn snapshots_from_another_realm_are_rejected() -> TestResult {
    let mut model = model_with(TuiFeatures::PLANNED)?;
    model.handle_key(key(KeyCode::Enter));
    model.handle_key(key(KeyCode::Char('c')));
    let effects = model.apply_server_event(created(Realm::HostedWeb)?);
    assert!(matches!(effects.as_slice(), [TuiEffect::CancelConnection]));
    assert!(model.session().is_none());
    assert_eq!(model.screen(), &Screen::Home);
    assert_eq!(
        model.status().and_then(|status| status.code()),
        Some(ErrorCode::RealmMismatch)
    );
    Ok(())
}

#[test]
fn joining_waits_for_approval_and_handles_rejection() -> TestResult {
    let mut model = model_with(TuiFeatures::PLANNED)?;
    model.handle_key(key(KeyCode::Enter));
    model.handle_key(key(KeyCode::Char('j')));
    type_text(&mut model, "192.168.1.20:8787");
    model.handle_key(key(KeyCode::Tab));
    type_text(&mut model, PIN);
    let effects = model.handle_key(key(KeyCode::Enter));
    let [TuiEffect::JoinSession { host, pin, .. }] = effects.as_slice() else {
        return Err("expected a join effect".into());
    };
    assert_eq!(host.as_str(), "192.168.1.20:8787");
    assert_eq!(pin.expose_secret(), PIN);
    assert!(format!("{effects:?}").contains("[REDACTED]"));
    assert!(!format!("{effects:?}").contains(PIN));

    model.apply_server_event(ServerEvent::Session(SessionEvent::JoinPending(
        SessionJoinPending {
            join_request_id: join_request(1)?,
        },
    )));
    assert!(matches!(
        model.screen(),
        Screen::Waiting(Waiting::Approval(_))
    ));

    let effects = model.apply_server_event(error_event(ErrorCode::JoinRejected));
    assert!(matches!(effects.as_slice(), [TuiEffect::CancelConnection]));
    let Screen::Join(form) = model.screen() else {
        return Err("expected the join form".into());
    };
    assert_eq!(form.host().text(), "192.168.1.20:8787");
    assert!(form.pin().is_empty());
    assert_eq!(
        model.status().and_then(|status| status.code()),
        Some(ErrorCode::JoinRejected)
    );
    Ok(())
}

#[test]
fn joined_members_receive_history_without_a_pin() -> TestResult {
    let mut model = model_with(TuiFeatures::PLANNED)?;
    model.handle_key(key(KeyCode::Enter));
    model.apply_server_event(ServerEvent::Session(SessionEvent::Joined(SessionJoined {
        participant_id: participant(2)?,
        reconnect_credential: ReconnectCredential::new("credential")?,
        restored: false,
        session: session_snapshot(Realm::LocalNetwork)?,
    })));
    model.apply_server_event(ServerEvent::Chat(ChatEvent::History(ChatHistory {
        messages: vec![
            sent_by(2, 1_002, 2, 1, "brave-otter-42", "second")?,
            sent_by(1, 1_001, 1, 1, "brave-otter-42", "first")?,
        ],
    })));
    assert_eq!(model.screen(), &Screen::Session);
    assert!(!model.is_host());
    assert!(model.session().and_then(|session| session.pin()).is_none());
    let order: Vec<u64> = model
        .chat()
        .messages()
        .iter()
        .map(|message| message.sequence)
        .collect();
    assert_eq!(order, [1, 2]);
    Ok(())
}

#[test]
fn sending_chat_emits_a_command_and_clears_the_field() -> TestResult {
    let mut model = hosting(TuiFeatures::PLANNED)?;
    let effects = model.handle_key(key(KeyCode::Enter));
    assert!(effects.is_empty());
    assert_eq!(
        model.status().and_then(|status| status.code()),
        Some(ErrorCode::EmptyMessage)
    );

    type_text(&mut model, "hi there?");
    let effects = model.handle_key(key(KeyCode::Enter));
    assert!(matches!(
        effects.as_slice(),
        [TuiEffect::Send(ClientEvent::Chat(ChatCommand::Send(send)))]
            if send.content.as_str() == "hi there?"
    ));
    assert!(model.input().is_empty());
    assert!(model.help().is_none());
    // Chat history changes only when the server broadcasts the message.
    assert!(model.chat().is_empty());
    Ok(())
}

#[test]
fn scrolled_chat_keeps_its_position_while_messages_arrive() -> TestResult {
    let mut model = hosting(TuiFeatures::PLANNED)?;
    for number in 1..=5 {
        model.apply_server_event(chat_sent(number, number)?);
    }
    assert!(model.viewport().is_following());

    model.handle_key(key(KeyCode::Up));
    model.handle_key(key(KeyCode::Up));
    let anchored = model.viewport().bottom_index(model.chat());
    assert_eq!(anchored, Some(2));

    model.apply_server_event(chat_sent(6, 6)?);
    assert_eq!(model.viewport().bottom_index(model.chat()), anchored);
    assert_eq!(model.viewport().newer_count(model.chat()), 3);

    model.handle_key(KeyEvent::new(KeyCode::End, KeyModifiers::CONTROL));
    assert!(model.viewport().is_following());
    model.apply_server_event(chat_sent(7, 7)?);
    assert_eq!(
        model.viewport().bottom_index(model.chat()),
        Some(model.chat().len() - 1)
    );
    Ok(())
}

#[test]
fn hosts_approve_pending_joins_from_the_participant_list() -> TestResult {
    let mut model = hosting(TuiFeatures::PLANNED)?;
    model.set_terminal_size(100, 30);
    model.apply_server_event(ServerEvent::Presence(PresenceEvent::Update(presence(
        true,
    )?)));
    let roster = model.session().map(|session| session.roster().len());
    assert_eq!(roster, Some(3));

    model.handle_key(key(KeyCode::Tab));
    assert_eq!(model.focus(), Focus::Participants);
    model.handle_key(key(KeyCode::Down));
    model.handle_key(key(KeyCode::Down));
    assert_eq!(
        model.selected(),
        Some(&RosterKey::Pending(join_request(1)?))
    );
    let effects = model.handle_key(key(KeyCode::Char('a')));
    assert!(matches!(
        effects.as_slice(),
        [TuiEffect::Send(ClientEvent::Session(
            SessionCommand::ApproveJoin(_)
        ))]
    ));
    // The roster changes only when the server sends new presence.
    assert_eq!(
        model
            .session()
            .map(|session| session.roster().pending_count()),
        Some(1)
    );
    Ok(())
}

#[test]
fn leaving_requires_confirmation_and_server_confirmation_clears_state() -> TestResult {
    let mut model = hosting(TuiFeatures::PLANNED)?;
    model.apply_server_event(chat_sent(1, 1)?);
    model.handle_key(ctrl('l'));
    assert_eq!(model.modal(), Some(Modal::Confirm(Confirmation::Leave)));
    let effects = model.handle_key(key(KeyCode::Char('y')));
    assert!(matches!(
        effects.as_slice(),
        [TuiEffect::Send(ClientEvent::Session(
            SessionCommand::Leave(_)
        ))]
    ));

    let effects = model.apply_server_event(ServerEvent::Session(SessionEvent::Closed(
        skeleton_core::protocol::session::SessionClosed {},
    )));
    assert!(matches!(effects.as_slice(), [TuiEffect::Disconnect]));
    assert!(model.session().is_none());
    assert!(model.chat().is_empty());
    assert_eq!(model.screen(), &Screen::Home);
    Ok(())
}

#[test]
fn only_the_host_is_offered_end_session() -> TestResult {
    let mut model = hosting(TuiFeatures::PLANNED)?;
    assert!(model
        .action_hints()
        .iter()
        .any(|hint| hint.label == "End session"));
    model.handle_key(ctrl('e'));
    assert_eq!(model.modal(), Some(Modal::Confirm(Confirmation::End)));
    model.handle_key(key(KeyCode::Esc));
    assert_eq!(model.modal(), None);

    let mut member = model_with(TuiFeatures::PLANNED)?;
    member.handle_key(key(KeyCode::Enter));
    member.apply_server_event(ServerEvent::Session(SessionEvent::Joined(SessionJoined {
        participant_id: participant(2)?,
        reconnect_credential: ReconnectCredential::new("credential")?,
        restored: false,
        session: session_snapshot(Realm::LocalNetwork)?,
    })));
    assert!(!member
        .action_hints()
        .iter()
        .any(|hint| hint.label == "End session"));
    // The shortcut still reaches the server, which decides and answers a
    // member with HOST_REQUIRED.
    member.apply_connection(ConnectionEvent::Connected);
    member.handle_key(ctrl('e'));
    let effects = member.handle_key(key(KeyCode::Enter));
    assert!(matches!(
        effects.as_slice(),
        [TuiEffect::Send(ClientEvent::Session(
            SessionCommand::Close(_)
        ))]
    ));
    Ok(())
}

#[test]
fn gated_features_keep_shortcuts_and_report_unavailability() -> TestResult {
    let mut model = hosting(TuiFeatures::PLANNED)?;
    for (shortcut, feature) in [
        (ctrl('g'), Feature::TicTacToe),
        (ctrl('f'), Feature::FileTransfer),
        (ctrl('n'), Feature::NearbySessions),
    ] {
        let effects = model.handle_key(shortcut);
        assert!(effects.is_empty(), "{feature:?}");
        assert_eq!(
            model.status().map(|status| status.text().to_owned()),
            Some(format!(
                "{} is not available in this version.",
                feature.label()
            ))
        );
    }
    let tic_tac_toe = model
        .action_hints()
        .into_iter()
        .find(|hint| hint.label == "Tic-tac-toe")
        .ok_or("missing Tic-tac-toe hint")?;
    assert!(!tic_tac_toe.enabled);
    assert!(!model.game_open());
    assert_eq!(model.discovery(), DiscoveryState::Off);
    Ok(())
}

#[test]
fn available_features_issue_commands_and_respect_server_capabilities() -> TestResult {
    let mut model = hosting(all_available())?;
    model.set_terminal_size(100, 30);
    let effects = model.handle_key(ctrl('g'));
    assert!(effects.is_empty());
    model.handle_key(key(KeyCode::Tab));
    model.handle_key(key(KeyCode::Down));
    let effects = model.handle_key(ctrl('g'));
    assert!(matches!(
        effects.as_slice(),
        [TuiEffect::Send(ClientEvent::Game(GameCommand::Invite(invite)))]
            if invite.game == GameKind::TicTacToe && invite.invitee_id == participant(2)?
    ));

    let effects = model.handle_key(ctrl('n'));
    assert!(matches!(
        effects.as_slice(),
        [TuiEffect::SetNearbySessions(true)]
    ));
    model.set_discovery(DiscoveryState::On);
    assert_eq!(model.discovery(), DiscoveryState::On);

    // The server snapshot does not advertise file transfer.
    assert_eq!(
        model.feature_status(Feature::FileTransfer),
        FeatureStatus::DisabledByServer
    );
    let effects = model.handle_key(ctrl('f'));
    assert!(effects.is_empty());
    assert_eq!(
        model.status().map(|status| status.text()),
        Some(ErrorCode::FeatureUnavailable.safe_message())
    );
    Ok(())
}

#[test]
fn help_opens_offline_without_stealing_typed_question_marks() -> TestResult {
    let mut model = hosting(TuiFeatures::PLANNED)?;
    model.handle_key(key(KeyCode::Char('?')));
    assert!(model.help().is_some());
    model.handle_key(key(KeyCode::Esc));
    assert!(model.help().is_none());

    type_text(&mut model, "why?");
    assert_eq!(model.input().text(), "why?");
    assert!(model.help().is_none());

    model.handle_key(key(KeyCode::F(1)));
    assert!(model.help().is_some());
    model.handle_key(key(KeyCode::PageDown));
    assert!(model.help().is_some_and(|help| help.scroll > 0));
    model.handle_key(key(KeyCode::F(1)));
    assert!(model.help().is_none());
    Ok(())
}

#[test]
fn key_releases_are_ignored() -> TestResult {
    let mut model = hosting(TuiFeatures::PLANNED)?;
    let release = KeyEvent::new_with_kind(
        KeyCode::Char('x'),
        KeyModifiers::NONE,
        KeyEventKind::Release,
    );
    model.handle_key(release);
    assert!(model.input().is_empty());
    Ok(())
}

#[test]
fn shutdown_and_lost_connections_are_reported() -> TestResult {
    let mut model = hosting(TuiFeatures::PLANNED)?;
    model.apply_connection(ConnectionEvent::Lost);
    assert_eq!(model.connection(), ConnectionState::Disconnected);
    assert_eq!(
        model.status().map(|status| status.level()),
        Some(StatusLevel::Warning)
    );
    assert_eq!(model.screen(), &Screen::Session);

    let effects = model.apply_server_event(ServerEvent::System(SystemEvent::ServerShutdown(
        ServerShutdown {},
    )));
    assert!(matches!(effects.as_slice(), [TuiEffect::Disconnect]));
    assert!(model.session().is_none());
    Ok(())
}

#[test]
fn unknown_events_and_error_codes_are_non_fatal() -> TestResult {
    let mut model = hosting(TuiFeatures::PLANNED)?;
    let codec = JsonCodec::default();
    let unknown =
        codec.decode_server(br#"{"v":1,"type":"future.event","session":null,"payload":{}}"#)?;
    assert!(matches!(unknown, ServerDecodeOutcome::Unknown(_)));
    assert!(model.apply_decode_outcome(unknown).is_empty());
    assert_eq!(model.screen(), &Screen::Session);

    let unrecognized = codec.decode_server(
        br#"{"v":1,"type":"system.error","session":null,"payload":{"code":"FUTURE_CODE","message":"peer text"}}"#,
    )?;
    assert!(model.apply_decode_outcome(unrecognized).is_empty());
    let status = model.status().ok_or("missing status")?;
    assert_eq!(status.level(), StatusLevel::Error);
    assert!(!status.text().contains("peer text"));
    assert!(!status.to_string().contains("FUTURE_CODE"));
    assert_eq!(model.screen(), &Screen::Session);
    Ok(())
}

#[test]
fn known_error_envelopes_close_the_session_only_when_it_ended() -> TestResult {
    let mut model = hosting(TuiFeatures::PLANNED)?;
    let codec = JsonCodec::default();
    let frame = codec.encode_server(&ServerEnvelope::error(
        None,
        DomainError::from(SessionError::JoinRejected).to_payload(None),
    ))?;
    model.apply_decode_outcome(codec.decode_server(&frame)?);
    assert_eq!(model.screen(), &Screen::Session);

    let effects = model.apply_server_event(error_event(ErrorCode::SessionClosed));
    assert!(matches!(effects.as_slice(), [TuiEffect::Disconnect]));
    assert_eq!(model.screen(), &Screen::Home);
    Ok(())
}

#[test]
fn wide_layout_shows_participants_beside_chat() -> TestResult {
    let mut model = hosting(TuiFeatures::PLANNED)?;
    model.apply_server_event(chat_sent(1, 1)?);
    let screen = draw(&mut model, 100, 30)?;
    for expected in [
        "Test App · Local network session",
        "Host: you",
        "PIN: 123456",
        "Nearby sessions: off",
        "Connected",
        "Chat",
        "Participants (2)",
        "brave-otter-42 (you)",
        "host",
        "reconnecting",
        "calm-fox-07: hello there",
        "Message",
        "[Enter] Send",
        "[Ctrl+L] Leave session",
        "[Ctrl+E] End session",
    ] {
        assert!(
            screen.contains(expected),
            "missing {expected:?} in\n{screen}"
        );
    }
    Ok(())
}

#[test]
fn narrow_layout_collapses_participants_into_a_view() -> TestResult {
    let mut model = hosting(TuiFeatures::PLANNED)?;
    let screen = draw(&mut model, 50, 20)?;
    assert!(!screen.contains("Participants (2)"), "{screen}");
    assert!(model.participants_collapsed());

    model.handle_key(key(KeyCode::Tab));
    assert_eq!(model.modal(), Some(Modal::Participants));
    let screen = draw(&mut model, 50, 20)?;
    assert!(screen.contains("Participants (2)"), "{screen}");
    model.handle_key(key(KeyCode::Esc));
    assert_eq!(model.modal(), None);
    assert_eq!(model.focus(), Focus::Input);
    Ok(())
}

#[test]
fn onboarding_home_help_and_small_terminals_render() -> TestResult {
    let mut model = model_with(TuiFeatures::PLANNED)?;
    let screen = draw(&mut model, 80, 24)?;
    for expected in [
        "Welcome",
        "[logo]",
        "Your suggested name:",
        "brave-otter-42",
        "Use this name",
    ] {
        assert!(
            screen.contains(expected),
            "missing {expected:?} in\n{screen}"
        );
    }

    model.handle_key(key(KeyCode::Enter));
    let screen = draw(&mut model, 80, 24)?;
    for expected in [
        "Create session",
        "Join session",
        "Nearby sessions",
        "Not available in this version.",
    ] {
        assert!(
            screen.contains(expected),
            "missing {expected:?} in\n{screen}"
        );
    }

    model.handle_key(key(KeyCode::F(1)));
    let screen = draw(&mut model, 80, 24)?;
    assert!(screen.contains("Keyboard shortcuts"), "{screen}");
    assert!(screen.contains("Help"), "{screen}");

    let screen = draw(&mut model, 30, 10)?;
    assert!(screen.contains("too small"), "{screen}");
    Ok(())
}

#[test]
fn a_logo_wider_than_the_screen_is_left_out() -> TestResult {
    let mut config = TuiConfig::new(Realm::LocalNetwork, branding());
    config.branding.logo = vec![format!("[{}]", "=".repeat(60))];
    let mut model = TuiModel::new(
        config,
        InitialDisplayName::Generated(name("brave-otter-42")?),
    );
    let wide = draw(&mut model, 100, 24)?;
    assert!(wide.contains(&"=".repeat(60)), "{wide}");
    let narrow = draw(&mut model, 50, 24)?;
    assert!(!narrow.contains("[="), "{narrow}");
    assert!(narrow.contains("brave-otter-42"), "{narrow}");
    Ok(())
}

#[test]
fn the_open_board_keeps_chat_visible() -> TestResult {
    let mut model = hosting(all_available())?;
    model.apply_server_event(chat_sent(1, 1)?);
    let own = participant(1)?;
    let other = participant(2)?;
    model.apply_server_event(ServerEvent::Game(
        skeleton_core::protocol::game::GameEvent::State(
            skeleton_core::protocol::game::GameSnapshot::TicTacToe(
                crate::test_support::tic_tac_toe(1, &own, &other)?,
            ),
        ),
    ));
    assert!(model.game_open());
    assert_eq!(model.focus(), Focus::Game);
    for (width, height) in [(110, 30), (80, 24), (50, 24)] {
        let screen = draw(&mut model, width, height)?;
        assert!(screen.contains("Tic-tac-toe"), "{width}x{height}\n{screen}");
        assert!(screen.contains("Chat"), "{width}x{height}\n{screen}");
        assert!(screen.contains("hello"), "{width}x{height}\n{screen}");
    }

    model.handle_key(key(KeyCode::Right));
    let effects = model.handle_key(key(KeyCode::Enter));
    assert!(matches!(
        effects.as_slice(),
        [TuiEffect::Send(ClientEvent::Game(GameCommand::Move(_)))]
    ));
    model.handle_key(key(KeyCode::Esc));
    assert!(!model.game_open());
    assert_eq!(model.focus(), Focus::Input);
    Ok(())
}

/// A model that sent `session.join` to a host and waits for an answer.
fn joining() -> Result<TuiModel, Box<dyn std::error::Error>> {
    let mut model = model_with(all_available())?;
    model.handle_key(key(KeyCode::Enter));
    model.handle_key(key(KeyCode::Char('j')));
    type_text(&mut model, "192.168.1.20:8787");
    model.handle_key(key(KeyCode::Tab));
    type_text(&mut model, PIN);
    model.handle_key(key(KeyCode::Enter));
    Ok(model)
}

#[test]
fn requesters_see_private_capacity_and_rate_limit_outcomes() -> TestResult {
    use skeleton_core::{LimitError, LimitedOperation, UnavailableReason};
    use std::time::Duration;

    for (error, retry_hint) in [
        (
            DomainError::from(SessionError::Unavailable {
                reason: UnavailableReason::IncorrectPin,
            }),
            false,
        ),
        (DomainError::from(SessionError::Full), false),
        (
            DomainError::from(LimitError::RateLimited {
                operation: LimitedOperation::PinAttempt,
                retry_after: Some(Duration::from_millis(2_500)),
            }),
            true,
        ),
    ] {
        let mut model = joining()?;
        let payload = error.to_payload(None);
        let code = payload.code();
        let effects = model.apply_server_event(ServerEvent::System(SystemEvent::Error(payload)));
        assert!(
            matches!(effects.as_slice(), [TuiEffect::CancelConnection]),
            "{code:?}"
        );
        let Screen::Join(form) = model.screen() else {
            return Err(format!("{code:?}: expected the join form").into());
        };
        assert!(form.pin().is_empty(), "{code:?}");
        let status = model.status().ok_or("missing status")?;
        assert_eq!(status.code(), Some(code));
        assert_eq!(status.level(), StatusLevel::Error);
        // Only the fixed safe message is shown, so nothing reveals whether
        // the session exists or who is in it.
        assert!(status.text().starts_with(code.safe_message()), "{code:?}");
        assert_eq!(status.text().contains("Try again in 3 s."), retry_hint);
    }
    Ok(())
}

#[test]
fn invited_participants_open_the_board_and_answer() -> TestResult {
    use crate::test_support::invitation;
    use skeleton_core::protocol::game::GameEvent;

    let mut model = hosting(all_available())?;
    let (own, other) = (participant(1)?, participant(2)?);
    model.apply_server_event(ServerEvent::Game(GameEvent::Invited(invitation(
        1, &other, &own,
    )?)));
    assert!(model
        .status()
        .is_some_and(|status| status.text().contains("invited you to Tic-tac-toe")));
    assert!(!model.game_open());

    model.handle_key(ctrl('g'));
    assert!(model.game_open());
    assert_eq!(model.focus(), Focus::Game);
    let screen = draw(&mut model, 110, 30)?;
    assert!(screen.contains("invited you"), "{screen}");
    assert!(screen.contains("[Y] Accept"), "{screen}");

    // Digits do nothing until a game is being played.
    assert!(model.handle_key(key(KeyCode::Char('4'))).is_empty());
    let effects = model.handle_key(key(KeyCode::Char('y')));
    assert!(matches!(
        effects.as_slice(),
        [TuiEffect::Send(ClientEvent::Game(GameCommand::Accept(reference)))]
            if reference.invitation_id == crate::test_support::invitation_id(1)?
    ));

    model.apply_server_event(ServerEvent::Game(GameEvent::Invited(invitation(
        2, &other, &own,
    )?)));
    let effects = model.handle_key(key(KeyCode::Char('n')));
    assert!(matches!(
        effects.as_slice(),
        [TuiEffect::Send(ClientEvent::Game(GameCommand::Decline(_)))]
    ));
    Ok(())
}

#[test]
fn cell_numbers_send_moves_and_concluded_games_allow_a_new_invitation() -> TestResult {
    use crate::test_support::tic_tac_toe;
    use skeleton_core::protocol::game::{GameEvent, GameMove, GameSnapshot, GameStatus};

    let mut model = hosting(all_available())?;
    model.set_terminal_size(120, 30);
    let (own, other) = (participant(1)?, participant(2)?);
    let game = tic_tac_toe(1, &own, &other)?;
    model.apply_server_event(ServerEvent::Game(GameEvent::State(
        GameSnapshot::TicTacToe(game.clone()),
    )));
    assert_eq!(model.focus(), Focus::Game);

    let effects = model.handle_key(key(KeyCode::Char('7')));
    assert!(matches!(
        effects.as_slice(),
        [TuiEffect::Send(ClientEvent::Game(GameCommand::Move(GameMove::TicTacToe(chosen))))]
            if chosen.cell == 7 && chosen.game_id == game.game_id
    ));
    assert_eq!(model.game().cursor(), 7);
    // The board changes only when the server sends canonical state.
    assert_eq!(
        model.game().active().map(|game| game.board),
        Some([None; 9])
    );

    let mut finished = game;
    finished.status = GameStatus::Drawn;
    model.apply_server_event(ServerEvent::Game(GameEvent::Finished(
        GameSnapshot::TicTacToe(finished),
    )));
    assert_eq!(
        model.status().map(|status| status.text()),
        Some("Tic-tac-toe: draw.")
    );
    let screen = draw(&mut model, 120, 30)?;
    assert!(screen.contains("Draw"), "{screen}");
    assert!(model.handle_key(key(KeyCode::Char('3'))).is_empty());

    // Tab cycles Game, message field, Participants; Ctrl+G there invites
    // again even though the concluded game is still shown.
    model.handle_key(key(KeyCode::Tab));
    model.handle_key(key(KeyCode::Tab));
    assert_eq!(model.focus(), Focus::Participants);
    model.handle_key(key(KeyCode::Down));
    assert_eq!(
        model.selected(),
        Some(&RosterKey::Participant(other.clone()))
    );
    let effects = model.handle_key(ctrl('g'));
    assert!(matches!(
        effects.as_slice(),
        [TuiEffect::Send(ClientEvent::Game(GameCommand::Invite(invite)))]
            if invite.invitee_id == other
    ));
    Ok(())
}

fn nearby(host: &str, realm: Realm) -> Result<crate::NearbySession, Box<dyn std::error::Error>> {
    Ok(crate::NearbySession::new(
        name("calm-fox-07")?,
        crate::HostAddress::parse(host)?,
        realm,
    ))
}

#[test]
fn nearby_sessions_needs_explicit_activation_and_shows_its_status() -> TestResult {
    let mut model = model_with(all_available())?;
    model.handle_key(key(KeyCode::Enter));
    assert_eq!(model.discovery(), DiscoveryState::Off);

    // Opening the screen does not turn discovery on or browse.
    let effects = model.handle_key(key(KeyCode::Char('n')));
    assert!(effects.is_empty());
    assert_eq!(model.screen(), &Screen::Nearby);
    assert_eq!(model.discovery(), DiscoveryState::Off);
    assert!(model.handle_key(key(KeyCode::Char('r'))).is_empty());
    let screen = draw(&mut model, 100, 30)?;
    assert!(screen.contains("Nearby sessions: off"), "{screen}");

    // Results that arrive while off are ignored.
    model.set_nearby_sessions(vec![nearby("192.168.1.20:8787", Realm::LocalNetwork)?]);
    assert!(model.nearby().is_empty());

    let effects = model.handle_key(key(KeyCode::Char('o')));
    assert!(matches!(
        effects.as_slice(),
        [TuiEffect::SetNearbySessions(true)]
    ));
    model.set_discovery(DiscoveryState::On);
    let screen = draw(&mut model, 100, 30)?;
    assert!(screen.contains("Nearby sessions: on"), "{screen}");
    assert!(matches!(
        model.handle_key(key(KeyCode::Char('r'))).as_slice(),
        [TuiEffect::RefreshNearbySessions]
    ));

    // Turning it off clears the list.
    model.set_nearby_sessions(vec![nearby("192.168.1.20:8787", Realm::LocalNetwork)?]);
    assert_eq!(model.nearby().len(), 1);
    assert!(matches!(
        model.handle_key(key(KeyCode::Char('o'))).as_slice(),
        [TuiEffect::SetNearbySessions(false)]
    ));
    model.set_discovery(DiscoveryState::Off);
    assert!(model.nearby().is_empty());
    model.handle_key(key(KeyCode::Esc));
    assert_eq!(model.screen(), &Screen::Home);
    Ok(())
}

#[test]
fn selecting_a_nearby_session_opens_the_pin_form_without_joining() -> TestResult {
    let mut model = model_with(all_available())?;
    model.handle_key(key(KeyCode::Enter));
    model.handle_key(key(KeyCode::Char('n')));
    model.set_discovery(DiscoveryState::On);
    model.set_nearby_sessions(vec![
        nearby("192.168.1.20:8787", Realm::LocalNetwork)?,
        nearby("192.168.1.30:8787", Realm::HostedWeb)?,
        nearby("192.168.1.40:8787", Realm::LocalNetwork)?,
    ]);
    // The hosted web result is discarded.
    assert_eq!(model.nearby().len(), 2);
    let screen = draw(&mut model, 100, 30)?;
    assert!(screen.contains("192.168.1.40:8787"), "{screen}");
    assert!(!screen.contains("192.168.1.30:8787"), "{screen}");

    model.handle_key(key(KeyCode::Down));
    let effects = model.handle_key(key(KeyCode::Enter));
    assert!(effects.is_empty(), "selection alone never joins");
    match model.screen() {
        Screen::Join(form) => {
            assert_eq!(form.host().text(), "192.168.1.40:8787");
            assert_eq!(form.focus(), crate::join::JoinField::Pin);
        }
        other => return Err(format!("unexpected screen {other:?}").into()),
    }

    // The join goes through the normal PIN and host-approval flow.
    type_text(&mut model, PIN);
    let effects = model.handle_key(key(KeyCode::Enter));
    assert!(matches!(
        effects.as_slice(),
        [TuiEffect::JoinSession { host, .. }] if host.as_str() == "192.168.1.40:8787"
    ));
    assert!(matches!(
        model.screen(),
        Screen::Waiting(Waiting::Joining(_))
    ));
    Ok(())
}

#[test]
fn nearby_sessions_stays_closed_while_planned() -> TestResult {
    let mut model = model_with(TuiFeatures::PLANNED)?;
    model.handle_key(key(KeyCode::Enter));
    assert!(model.handle_key(key(KeyCode::Char('n'))).is_empty());
    assert_eq!(model.screen(), &Screen::Home);
    assert_eq!(
        model.status().map(|status| status.text()),
        Some("Nearby sessions is not available in this version.")
    );
    Ok(())
}
