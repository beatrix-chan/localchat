use super::defaults;
use super::limits::min_frame_bytes;
use super::{
    keys, DeploymentMode, SecurityLimits, ValidatedConfig, DEFAULT_LOCAL_BIND_ADDR,
    DEFAULT_LOCAL_PORT, HOSTED_BIND_ADDR, HOSTED_MAX_SESSION_CREATES,
    HOSTED_MIN_SESSION_CREATE_REFILL, MAX_DURATION_SECS, MAX_FRAME_BYTES_LIMIT,
};
use skeleton_core::{CapabilitySet, ConfigurationError, Realm};
use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::net::SocketAddr;
use std::sync::Mutex;

type TestResult = Result<(), Box<dyn Error>>;

const HOSTED: (&str, &str) = (keys::ENV, "demo");
const RENDER_PORT: (&str, &str) = (keys::PORT, "10000");
const RENDER_URL: (&str, &str) = (keys::PUBLIC_URL, "https://localchat-web.onrender.com");

fn load(realm: Realm, pairs: &[(&str, &str)]) -> Result<ValidatedConfig, ConfigurationError> {
    let values: BTreeMap<String, String> = pairs
        .iter()
        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
        .collect();
    ValidatedConfig::from_lookup(realm, &|key| values.get(key).cloned())
}

/// Loads a hosted configuration with the required port and public URL.
/// Later pairs replace earlier ones, so `pairs` can override either.
fn hosted(pairs: &[(&str, &str)]) -> Result<ValidatedConfig, ConfigurationError> {
    let mut all = vec![HOSTED, RENDER_PORT, RENDER_URL];
    all.extend_from_slice(pairs);
    load(Realm::HostedWeb, &all)
}

const fn field(error: &ConfigurationError) -> &'static str {
    match error {
        ConfigurationError::Invalid { field, .. }
        | ConfigurationError::MissingSecurityLimit { field } => field,
    }
}

/// Asserts that loading fails with an error naming `key`.
fn assert_rejects(outcome: Result<ValidatedConfig, ConfigurationError>, key: &str) {
    match outcome {
        Ok(_) => panic!("{key} was accepted"),
        Err(error) => assert_eq!(field(&error), key, "{error}"),
    }
}

/// Reads the validated value behind one numeric setting.
fn observed(limits: &SecurityLimits, key: &str) -> Option<u64> {
    let commands = limits.command_policies();
    let rates = limits.rate_policies();
    let transfers = limits.transfer_policy();
    let count = |value: usize| u64::try_from(value).ok();
    let burst = |value: std::num::NonZeroU32| Some(u64::from(value.get()));
    let seconds = |value: std::time::Duration| Some(value.as_secs());
    match key {
        keys::MAX_PARTICIPANTS => count(commands.sessions.participant_capacity().get()),
        keys::MAX_SESSIONS => count(limits.max_sessions().get()),
        keys::MAX_PENDING_JOINS => count(commands.sessions.pending_join_capacity().get()),
        keys::MAX_DISPLAY_NAME_BYTES => count(commands.names.max_bytes()),
        keys::MAX_MESSAGE_BYTES => count(commands.chat.max_message_bytes().get()),
        keys::MAX_CHAT_HISTORY => count(commands.chat.history_capacity().get()),
        keys::MAX_FRAME_BYTES => count(limits.max_frame_bytes().get()),
        keys::SESSION_LIFETIME_SECS => seconds(commands.sessions.session_lifetime()),
        keys::SESSION_IDLE_TIMEOUT_SECS => seconds(commands.sessions.inactivity_timeout()),
        keys::JOIN_REQUEST_TIMEOUT_SECS => seconds(commands.sessions.join_request_timeout()),
        keys::RECONNECT_GRACE_SECS => seconds(commands.reconnect.grace_period()),
        keys::LAPSED_IDENTITY_SECS => seconds(commands.reconnect.lapsed_identity_lifetime()),
        keys::GAME_INVITE_TIMEOUT_SECS => seconds(commands.games.invitation_timeout()),
        keys::GAME_TIMEOUT_SECS => seconds(commands.games.game_timeout()),
        keys::MAX_SESSION_CREATES => burst(rates.session_creates.capacity()),
        keys::SESSION_CREATE_REFILL_SECS => seconds(rates.session_creates.refill_interval()),
        keys::MAX_PIN_ATTEMPTS => burst(rates.pin_attempts.capacity()),
        keys::PIN_ATTEMPT_REFILL_SECS => seconds(rates.pin_attempts.refill_interval()),
        keys::MAX_JOINS => burst(rates.joins.capacity()),
        keys::JOIN_REFILL_SECS => seconds(rates.joins.refill_interval()),
        keys::MAX_MESSAGES => burst(rates.messages.capacity()),
        keys::MESSAGE_REFILL_SECS => seconds(rates.messages.refill_interval()),
        keys::MAX_WEBSOCKET_CONNECTIONS => burst(rates.websocket_connections.capacity()),
        keys::WEBSOCKET_CONNECTION_REFILL_SECS => {
            seconds(rates.websocket_connections.refill_interval())
        }
        keys::MAX_NAME_CHANGES => burst(rates.name_changes.capacity()),
        keys::NAME_CHANGE_REFILL_SECS => seconds(rates.name_changes.refill_interval()),
        keys::MAX_UPLOADS => burst(rates.uploads.capacity()),
        keys::UPLOAD_REFILL_SECS => seconds(rates.uploads.refill_interval()),
        keys::RATE_LIMIT_SCOPES => count(limits.rate_limit_scopes().get()),
        keys::MAX_UPLOAD_BYTES => Some(transfers.max_file_bytes().get()),
        keys::MAX_TRANSFERS_PER_PARTICIPANT => count(transfers.max_active_per_participant().get()),
        keys::MAX_TRANSFERS_PER_SESSION => count(transfers.max_active_per_session().get()),
        keys::UPLOAD_TIMEOUT_SECS => seconds(limits.upload_timeout()),
        keys::TRANSFER_LIFETIME_SECS => seconds(transfers.transfer_lifetime()),
        keys::SHUTDOWN_TIMEOUT_SECS => seconds(limits.shutdown_timeout()),
        _ => None,
    }
}

fn assert_defaults(config: &ValidatedConfig, mode: DeploymentMode) {
    for setting in defaults::ALL {
        assert_eq!(
            observed(config.limits(), setting.key),
            Some(setting.default_for(mode)),
            "{}",
            setting.key
        );
    }
}

fn transfer_dir() -> Result<String, Box<dyn Error>> {
    let dir = std::env::temp_dir().join("localchat-transfers");
    Ok(dir
        .to_str()
        .ok_or("temporary directory is not UTF-8")?
        .to_owned())
}

#[test]
fn local_mode_defaults_apply_when_every_key_is_absent() -> TestResult {
    for realm in Realm::ALL {
        let config = load(realm, &[])?;
        assert_eq!(config.mode(), DeploymentMode::Local);
        assert_eq!(config.realm(), realm);
        assert_eq!(
            config.bind(),
            SocketAddr::new(DEFAULT_LOCAL_BIND_ADDR, DEFAULT_LOCAL_PORT)
        );
        assert_eq!(config.bind().to_string(), "127.0.0.1:8787");
        assert_eq!(config.public_url(), None);
        assert_eq!(config.capabilities(), CapabilitySet::DISABLED);
        assert_eq!(config.paths().transfer_dir(), None);
        assert!(!config
            .limits()
            .command_policies()
            .reconnect
            .restores_role_and_name());
        assert_defaults(&config, DeploymentMode::Local);
    }
    assert_eq!(
        load(Realm::LocalNetwork, &[(keys::ENV, "local")])?.mode(),
        DeploymentMode::Local
    );
    Ok(())
}

#[test]
fn hosted_mode_binds_all_interfaces_on_port_and_applies_hosted_limits() -> TestResult {
    let config = hosted(&[])?;
    assert_eq!(config.mode(), DeploymentMode::Hosted);
    assert_eq!(config.mode().env_value(), "demo");
    assert_eq!(config.realm(), Realm::HostedWeb);
    assert_eq!(config.bind(), SocketAddr::new(HOSTED_BIND_ADDR, 10000));
    assert_eq!(config.bind().to_string(), "0.0.0.0:10000");
    assert_eq!(config.capabilities(), CapabilitySet::DISABLED);
    assert_defaults(&config, DeploymentMode::Hosted);

    let explicit = hosted(&[(keys::BIND_ADDR, "0.0.0.0")])?;
    assert_eq!(explicit.bind(), config.bind());
    Ok(())
}

#[test]
fn hosted_mode_requires_port_all_interfaces_and_the_hosted_web_realm() {
    assert_rejects(load(Realm::HostedWeb, &[HOSTED, RENDER_URL]), keys::PORT);
    for address in ["127.0.0.1", "192.168.1.10", "::", "::1"] {
        assert_rejects(hosted(&[(keys::BIND_ADDR, address)]), keys::BIND_ADDR);
    }
    assert_rejects(
        load(Realm::LocalNetwork, &[HOSTED, RENDER_PORT, RENDER_URL]),
        keys::ENV,
    );
}

#[test]
fn hosted_mode_requires_a_public_url_and_derives_its_public_origin() -> TestResult {
    let missing = load(Realm::HostedWeb, &[HOSTED, RENDER_PORT]);
    assert_rejects(missing.clone(), keys::PUBLIC_URL);
    let message = missing.err().map(|error| error.to_string());
    assert!(
        message
            .as_deref()
            .is_some_and(|message| message.contains("LOCALCHAT_PUBLIC_URL")
                && message.contains("required in hosted mode")),
        "{message:?}"
    );
    assert_rejects(hosted(&[(keys::PUBLIC_URL, "")]), keys::PUBLIC_URL);

    let config = hosted(&[(
        keys::PUBLIC_URL,
        "https://LocalChat-Web.onrender.com:443/demo/",
    )])?;
    let origin = config.public_origin().ok_or("expected a Public_Origin")?;
    assert_eq!(origin.to_string(), "https://localchat-web.onrender.com");
    assert_eq!(origin.port(), 443);
    assert_eq!(
        config.public_url().map(super::PublicUrl::origin),
        Some(origin)
    );
    Ok(())
}

#[test]
fn local_mode_validates_with_or_without_a_public_url() -> TestResult {
    for realm in Realm::ALL {
        let without = load(realm, &[])?;
        assert_eq!(without.public_url(), None);
        assert_eq!(without.public_origin(), None);
        let with = load(realm, &[(keys::PUBLIC_URL, "http://192.168.1.42:8787/")])?;
        assert_eq!(
            with.public_origin().map(ToString::to_string).as_deref(),
            Some("http://192.168.1.42:8787")
        );
    }
    Ok(())
}

#[test]
fn local_mode_reads_optional_allowed_host_names() -> TestResult {
    for realm in Realm::ALL {
        assert!(load(realm, &[])?.allowed_hosts().is_empty());
        for blank in ["", "  ", "\t"] {
            let config = load(realm, &[(keys::ALLOWED_HOSTS, blank)])?;
            assert!(config.allowed_hosts().is_empty(), "{blank:?}");
        }
        let config = load(
            realm,
            &[(keys::ALLOWED_HOSTS, " Laptop.Local ,desk-01.lan")],
        )?;
        let names: Vec<&str> = config.allowed_hosts().iter().collect();
        assert_eq!(names, ["desk-01.lan", "laptop.local"]);
    }
    Ok(())
}

#[test]
fn malformed_allowed_hosts_fail_without_echoing_the_value() {
    let too_many = (0..=super::MAX_ALLOWED_HOSTS)
        .map(|n| format!("s3cr3t{n}.lan"))
        .collect::<Vec<_>>()
        .join(",");
    let long_label = format!("{}.lan", "s3cr3t".repeat(11));
    for value in [
        "s3cr3t.lan:8787",
        "http://s3cr3t.lan",
        "s3cr3t.lan/path",
        "*.s3cr3t.lan",
        "192.168.1.42",
        "[::1]",
        "s3cr3t.lan.",
        "-s3cr3t.lan",
        "s3cr3t-.lan",
        "s3cr3t.lan,,other.lan",
        long_label.as_str(),
        too_many.as_str(),
    ] {
        let outcome = load(Realm::LocalNetwork, &[(keys::ALLOWED_HOSTS, value)]);
        assert_rejects(outcome.clone(), keys::ALLOWED_HOSTS);
        let message = outcome.err().map(|error| error.to_string());
        assert!(
            message.as_deref().is_some_and(|message| {
                message.contains("LOCALCHAT_ALLOWED_HOSTS")
                    && !message.contains("s3cr3t")
                    && !message.contains("192.168")
            }),
            "{message:?}"
        );
    }
}

#[test]
fn hosted_mode_refuses_allowed_host_names() -> TestResult {
    for blank in ["", "   "] {
        assert!(hosted(&[(keys::ALLOWED_HOSTS, blank)])?
            .allowed_hosts()
            .is_empty());
    }
    for value in ["s3cr3t.lan", "localchat-web.onrender.com", " , "] {
        let outcome = hosted(&[(keys::ALLOWED_HOSTS, value)]);
        assert_rejects(outcome.clone(), keys::ALLOWED_HOSTS);
        let message = outcome.err().map(|error| error.to_string());
        assert!(
            message.as_deref().is_some_and(|message| {
                message.contains("LOCALCHAT_ALLOWED_HOSTS")
                    && message.contains("hosted mode")
                    && !message.contains("s3cr3t")
                    && !message.contains("onrender")
            }),
            "{message:?}"
        );
    }
    Ok(())
}

#[test]
fn hosted_mode_disables_lan_discovery() -> TestResult {
    assert!(
        !hosted(&[(keys::DISCOVERY_ENABLED, "false")])?
            .capabilities()
            .lan_discovery
    );
    assert_rejects(
        hosted(&[(keys::DISCOVERY_ENABLED, "true")]),
        keys::DISCOVERY_ENABLED,
    );
    Ok(())
}

#[test]
fn public_session_creation_requires_explicit_enablement_for_hosted_web_sessions() -> TestResult {
    assert!(!hosted(&[])?.capabilities().public_session_creation);
    assert!(
        !hosted(&[(keys::PUBLIC_SESSIONS_ENABLED, "false")])?
            .capabilities()
            .public_session_creation
    );
    let enabled = hosted(&[(keys::PUBLIC_SESSIONS_ENABLED, "true")])?;
    assert_eq!(
        enabled.capabilities(),
        CapabilitySet {
            public_session_creation: true,
            ..CapabilitySet::DISABLED
        }
    );
    let local_web = load(Realm::HostedWeb, &[(keys::PUBLIC_SESSIONS_ENABLED, "true")])?;
    assert!(local_web.capabilities().public_session_creation);
    assert_rejects(
        load(
            Realm::LocalNetwork,
            &[(keys::PUBLIC_SESSIONS_ENABLED, "true")],
        ),
        keys::PUBLIC_SESSIONS_ENABLED,
    );
    Ok(())
}

#[test]
fn lan_discovery_can_be_made_available_only_to_local_network_sessions() -> TestResult {
    let local = load(Realm::LocalNetwork, &[(keys::DISCOVERY_ENABLED, "true")])?;
    assert_eq!(
        local.capabilities(),
        CapabilitySet {
            lan_discovery: true,
            ..CapabilitySet::DISABLED
        }
    );
    assert_rejects(
        load(Realm::HostedWeb, &[(keys::DISCOVERY_ENABLED, "true")]),
        keys::DISCOVERY_ENABLED,
    );
    Ok(())
}

#[test]
fn hosted_mode_keeps_a_strict_session_creation_limit() -> TestResult {
    let local = load(Realm::HostedWeb, &[])?.limits().rate_policies();
    let strict = hosted(&[])?.limits().rate_policies();
    assert!(strict.session_creates.capacity() < local.session_creates.capacity());
    assert!(strict.session_creates.refill_interval() > local.session_creates.refill_interval());
    assert!(u64::from(strict.session_creates.capacity().get()) <= HOSTED_MAX_SESSION_CREATES);
    assert!(strict.session_creates.refill_interval() >= HOSTED_MIN_SESSION_CREATE_REFILL);

    let ceiling = HOSTED_MAX_SESSION_CREATES.to_string();
    let over_ceiling = (HOSTED_MAX_SESSION_CREATES + 1).to_string();
    let floor = HOSTED_MIN_SESSION_CREATE_REFILL.as_secs().to_string();
    let under_floor = (HOSTED_MIN_SESSION_CREATE_REFILL.as_secs() - 1).to_string();
    let loosest = hosted(&[
        (keys::MAX_SESSION_CREATES, &ceiling),
        (keys::SESSION_CREATE_REFILL_SECS, &floor),
    ])?;
    assert_eq!(
        loosest
            .limits()
            .rate_policies()
            .session_creates
            .capacity()
            .get(),
        5
    );

    let too_many = hosted(&[(keys::MAX_SESSION_CREATES, &over_ceiling)]);
    assert_rejects(too_many.clone(), keys::MAX_SESSION_CREATES);
    assert!(too_many
        .err()
        .is_some_and(|error| error.to_string().contains("at most 5 in hosted mode")));
    let too_fast = hosted(&[(keys::SESSION_CREATE_REFILL_SECS, &under_floor)]);
    assert_rejects(too_fast.clone(), keys::SESSION_CREATE_REFILL_SECS);
    assert!(too_fast
        .err()
        .is_some_and(|error| error.to_string().contains("from 60 through")));

    // Local mode allows looser session-creation limits.
    let local_override = load(
        Realm::HostedWeb,
        &[
            (keys::MAX_SESSION_CREATES, &over_ceiling),
            (keys::SESSION_CREATE_REFILL_SECS, &under_floor),
        ],
    )?;
    assert_eq!(
        local_override
            .limits()
            .rate_policies()
            .session_creates
            .capacity()
            .get(),
        6
    );
    Ok(())
}

#[test]
fn local_listener_settings_can_be_overridden() -> TestResult {
    let config = load(
        Realm::LocalNetwork,
        &[(keys::BIND_ADDR, "0.0.0.0"), (keys::PORT, "9000")],
    )?;
    assert_eq!(config.bind().to_string(), "0.0.0.0:9000");
    let ipv6 = load(Realm::HostedWeb, &[(keys::BIND_ADDR, "::1")])?;
    assert_eq!(ipv6.bind().to_string(), "[::1]:8787");
    Ok(())
}

#[test]
fn every_limit_override_is_applied_in_both_modes() -> TestResult {
    for mode in [DeploymentMode::Local, DeploymentMode::Hosted] {
        for setting in defaults::ALL {
            let value = (setting.default_for(mode) + 1).to_string();
            let config = match mode {
                DeploymentMode::Local => load(Realm::HostedWeb, &[(setting.key, &value)])?,
                DeploymentMode::Hosted => hosted(&[(setting.key, &value)])?,
            };
            assert_eq!(
                observed(config.limits(), setting.key),
                Some(setting.default_for(mode) + 1),
                "{}",
                setting.key
            );
        }
    }
    let restoring = load(
        Realm::LocalNetwork,
        &[(keys::RESTORE_ROLE_AND_NAME, "true")],
    )?;
    assert!(restoring
        .limits()
        .command_policies()
        .reconnect
        .restores_role_and_name());
    Ok(())
}

#[test]
fn the_session_cap_has_a_default_per_mode_and_rejects_bad_values() -> TestResult {
    assert_eq!(
        load(Realm::LocalNetwork, &[])?
            .limits()
            .max_sessions()
            .get(),
        8
    );
    assert_eq!(hosted(&[])?.limits().max_sessions().get(), 16);
    assert_eq!(
        hosted(&[(keys::MAX_SESSIONS, "3")])?
            .limits()
            .max_sessions()
            .get(),
        3
    );
    for bad in ["0", "-1", "two", "1.5", " 4"] {
        let error = hosted(&[(keys::MAX_SESSIONS, bad)]).err();
        assert_eq!(error.as_ref().map(field), Some(keys::MAX_SESSIONS), "{bad}");
        assert!(!error.is_some_and(|error| error.to_string().contains(bad.trim())));
    }
    let empty = hosted(&[(keys::MAX_SESSIONS, "")]);
    assert!(matches!(
        empty,
        Err(ConfigurationError::MissingSecurityLimit {
            field: keys::MAX_SESSIONS
        })
    ));
    Ok(())
}
#[test]
fn empty_limits_are_missing_and_zero_or_malformed_limits_are_invalid() {
    for setting in defaults::ALL {
        let key = setting.key;
        assert_eq!(
            load(Realm::LocalNetwork, &[(key, "")]).err(),
            Some(ConfigurationError::MissingSecurityLimit { field: key }),
            "{key}"
        );
        for malformed in ["0", "-1", "+1", "1.5", " 1", "ten", "18446744073709551616"] {
            let outcome = load(Realm::LocalNetwork, &[(key, malformed)]);
            assert!(
                matches!(outcome, Err(ConfigurationError::Invalid { field, .. }) if field == key),
                "{key}={malformed:?}"
            );
        }
    }
}

#[test]
fn durations_are_bounded_to_thirty_days() -> TestResult {
    let longest = MAX_DURATION_SECS.to_string();
    let too_long = (MAX_DURATION_SECS + 1).to_string();
    let config = load(
        Realm::LocalNetwork,
        &[
            (keys::SESSION_LIFETIME_SECS, &longest),
            (keys::SHUTDOWN_TIMEOUT_SECS, &longest),
        ],
    )?;
    assert_eq!(
        config.limits().shutdown_timeout().as_secs(),
        MAX_DURATION_SECS
    );
    assert_rejects(
        load(
            Realm::LocalNetwork,
            &[(keys::SHUTDOWN_TIMEOUT_SECS, &too_long)],
        ),
        keys::SHUTDOWN_TIMEOUT_SECS,
    );
    assert!(super::fields::SECONDS.contains(&MAX_DURATION_SECS.to_string()));
    Ok(())
}

#[test]
fn malformed_mode_listener_url_and_flags_are_rejected_by_field() {
    let cases: &[(&str, &[&str])] = &[
        (keys::ENV, &["", "hosted", "production", "Local", "DEMO"]),
        (keys::PORT, &["", "0", "65536", "-1", "+80", "port", "80 "]),
        (
            keys::BIND_ADDR,
            &["", "localhost", "0.0.0.0:8787", "256.0.0.1", " 127.0.0.1"],
        ),
        (
            keys::PUBLIC_URL,
            &[
                "",
                "example.org",
                "ftp://example.org",
                "https://a@b.example",
            ],
        ),
        (keys::DISCOVERY_ENABLED, &["", "1", "yes", "TRUE", "on"]),
        (keys::PUBLIC_SESSIONS_ENABLED, &["", "1", "True"]),
        (keys::FILE_TRANSFER_ENABLED, &["", "0", "False"]),
        (keys::RESTORE_ROLE_AND_NAME, &["", "no"]),
    ];
    for (key, values) in cases {
        for value in *values {
            assert_rejects(load(Realm::HostedWeb, &[(key, value)]), key);
        }
    }
}

#[test]
fn public_url_is_optional_in_local_mode_and_hosted_mode_requires_https() -> TestResult {
    let local = load(
        Realm::HostedWeb,
        &[(keys::PUBLIC_URL, "http://192.168.1.42:8787")],
    )?;
    assert_eq!(
        local.public_url().map(super::PublicUrl::as_str),
        Some("http://192.168.1.42:8787")
    );
    let render = hosted(&[(keys::PUBLIC_URL, "https://localchat-web.onrender.com")])?;
    assert_eq!(
        render.public_url().map(super::PublicUrl::as_str),
        Some("https://localchat-web.onrender.com")
    );
    assert_rejects(
        hosted(&[(keys::PUBLIC_URL, "http://localchat-web.onrender.com")]),
        keys::PUBLIC_URL,
    );
    Ok(())
}

#[test]
fn cross_field_constraints_name_the_conflicting_field() {
    let cases: &[(&[(&str, &str)], &str)] = &[
        (
            &[
                (keys::SESSION_LIFETIME_SECS, "600"),
                (keys::SESSION_IDLE_TIMEOUT_SECS, "601"),
            ],
            keys::SESSION_IDLE_TIMEOUT_SECS,
        ),
        (&[(keys::MAX_MESSAGE_BYTES, "16384")], keys::MAX_FRAME_BYTES),
        (&[(keys::MAX_FRAME_BYTES, "7155")], keys::MAX_FRAME_BYTES),
        (&[(keys::MAX_FRAME_BYTES, "1048577")], keys::MAX_FRAME_BYTES),
        (
            &[(keys::MAX_MESSAGE_BYTES, "18446744073709551615")],
            keys::MAX_MESSAGE_BYTES,
        ),
        (
            &[
                (keys::MAX_TRANSFERS_PER_PARTICIPANT, "5"),
                (keys::MAX_TRANSFERS_PER_SESSION, "4"),
            ],
            keys::MAX_TRANSFERS_PER_PARTICIPANT,
        ),
        (
            &[
                (keys::UPLOAD_TIMEOUT_SECS, "601"),
                (keys::TRANSFER_LIFETIME_SECS, "600"),
            ],
            keys::UPLOAD_TIMEOUT_SECS,
        ),
        (
            &[(keys::MAX_DISPLAY_NAME_BYTES, "8")],
            keys::MAX_DISPLAY_NAME_BYTES,
        ),
        (
            &[(keys::MAX_DISPLAY_NAME_BYTES, "65")],
            keys::MAX_DISPLAY_NAME_BYTES,
        ),
    ];
    for (pairs, key) in cases {
        assert_rejects(load(Realm::LocalNetwork, pairs), key);
    }
}

#[test]
fn frame_limit_holds_the_largest_escaped_command() -> TestResult {
    // A small message limit still leaves room for a file request.
    assert_eq!(min_frame_bytes(1), Some(4096 + 6 * 510));
    assert_eq!(min_frame_bytes(4096), Some(4096 + 6 * 4096));
    assert_eq!(min_frame_bytes(usize::MAX), None);
    let exact = load(
        Realm::LocalNetwork,
        &[
            (keys::MAX_MESSAGE_BYTES, "100"),
            (keys::MAX_FRAME_BYTES, "7156"),
        ],
    )?;
    assert_eq!(exact.limits().max_frame_bytes().get(), 7156);
    for mode in [DeploymentMode::Local, DeploymentMode::Hosted] {
        let message = usize::try_from(defaults::MAX_MESSAGE_BYTES.default_for(mode))?;
        let frame = usize::try_from(defaults::MAX_FRAME_BYTES.default_for(mode))?;
        assert!(min_frame_bytes(message).is_some_and(|required| required <= frame));
        assert!(frame <= MAX_FRAME_BYTES_LIMIT);
    }
    Ok(())
}

#[test]
fn file_transfer_requires_an_absolute_temporary_directory() -> TestResult {
    let dir = transfer_dir()?;
    let enabled = load(
        Realm::LocalNetwork,
        &[
            (keys::FILE_TRANSFER_ENABLED, "true"),
            (keys::TRANSFER_DIR, &dir),
        ],
    )?;
    assert_eq!(
        enabled.capabilities(),
        CapabilitySet {
            file_transfer: true,
            ..CapabilitySet::DISABLED
        }
    );
    assert_eq!(
        enabled.paths().transfer_dir(),
        Some(std::path::Path::new(&dir))
    );

    assert_rejects(
        load(
            Realm::LocalNetwork,
            &[(keys::FILE_TRANSFER_ENABLED, "true")],
        ),
        keys::TRANSFER_DIR,
    );
    let parent = std::env::temp_dir().join("..").join("transfers");
    let parent = parent.to_str().ok_or("temporary directory is not UTF-8")?;
    for rejected in ["", "transfers", "./transfers", parent] {
        assert_rejects(
            load(
                Realm::LocalNetwork,
                &[
                    (keys::FILE_TRANSFER_ENABLED, "true"),
                    (keys::TRANSFER_DIR, rejected),
                ],
            ),
            keys::TRANSFER_DIR,
        );
    }

    // Without file transfer the directory is validated but not retained.
    let disabled = load(Realm::LocalNetwork, &[(keys::TRANSFER_DIR, &dir)])?;
    assert_eq!(disabled.capabilities(), CapabilitySet::DISABLED);
    assert_eq!(disabled.paths().transfer_dir(), None);
    assert_rejects(
        load(Realm::LocalNetwork, &[(keys::TRANSFER_DIR, "transfers")]),
        keys::TRANSFER_DIR,
    );
    Ok(())
}

#[test]
fn errors_never_contain_supplied_values() {
    for (index, key) in keys::ALL.iter().enumerate() {
        // The underscore keeps the sentinel from being a valid host name for
        // LOCALCHAT_ALLOWED_HOSTS, so every key rejects it.
        let secret = format!("s3cr3t_sentinel-{index}");
        let url_secret = format!("https://user:{secret}@example.org/?token={secret}");
        for value in [secret.as_str(), url_secret.as_str()] {
            match load(Realm::LocalNetwork, &[(key, value)]) {
                Ok(_) => panic!("{key} accepted a sentinel value"),
                Err(error) => {
                    assert_eq!(field(&error), *key, "{error}");
                    assert!(!error.to_string().contains("s3cr3t"), "{error}");
                    assert!(!format!("{error:?}").contains("s3cr3t"), "{error:?}");
                }
            }
        }
    }
}

#[test]
fn lookup_requests_only_documented_keys() -> TestResult {
    let requested = Mutex::new(Vec::new());
    let config = ValidatedConfig::from_lookup(Realm::LocalNetwork, &|key| {
        if let Ok(mut requested) = requested.lock() {
            requested.push(key.to_owned());
        }
        None
    })?;
    assert_eq!(config.mode(), DeploymentMode::Local);
    let requested = requested.into_inner().map_err(|_| "lookup log poisoned")?;
    let documented: BTreeSet<&str> = keys::ALL.iter().copied().collect();
    assert_eq!(documented.len(), keys::ALL.len(), "duplicate key names");
    assert_eq!(requested.len(), keys::ALL.len());
    assert!(requested
        .iter()
        .all(|key| documented.contains(key.as_str())));
    Ok(())
}

#[test]
fn built_in_limits_cover_every_numeric_key_and_hosted_values_are_stricter() {
    let numeric: BTreeSet<&str> = defaults::ALL.iter().map(|setting| setting.key).collect();
    let flags_and_listener = [
        keys::PORT,
        keys::ENV,
        keys::BIND_ADDR,
        keys::PUBLIC_URL,
        keys::ALLOWED_HOSTS,
        keys::TRUSTED_PROXY_HOPS,
        keys::DISCOVERY_ENABLED,
        keys::PUBLIC_SESSIONS_ENABLED,
        keys::FILE_TRANSFER_ENABLED,
        keys::TRANSFER_DIR,
        keys::RESTORE_ROLE_AND_NAME,
    ];
    assert_eq!(numeric.len(), defaults::ALL.len(), "duplicate settings");
    assert_eq!(numeric.len() + flags_and_listener.len(), keys::ALL.len());
    assert!(flags_and_listener.iter().all(|key| !numeric.contains(key)));

    for setting in defaults::ALL {
        let key = setting.key;
        let local = setting.default_for(DeploymentMode::Local);
        let hosted = setting.default_for(DeploymentMode::Hosted);
        assert!(local > 0 && hosted > 0, "{key}");
        // The scope table and the total session cap are the two settings that
        // size the whole server, so hosted mode raises them.
        if key == keys::RATE_LIMIT_SCOPES || key == keys::MAX_SESSIONS {
            continue;
        }
        if key.ends_with("_REFILL_SECS") {
            assert!(hosted >= local, "{key}");
        } else {
            assert!(hosted <= local, "{key}");
        }
    }
}

#[test]
fn trusted_proxy_hops_default_off_and_accept_one_through_four() -> TestResult {
    let key = keys::TRUSTED_PROXY_HOPS;
    assert_eq!(hosted(&[])?.trusted_proxy_hops(), 0);
    assert_eq!(hosted(&[(key, "0")])?.trusted_proxy_hops(), 0);
    for hops in 1..=4u8 {
        let value = hops.to_string();
        assert_eq!(hosted(&[(key, &value)])?.trusted_proxy_hops(), hops);
    }
    for value in ["5", "255", "256", "-1", "1.5", "true", "", " 1"] {
        assert_rejects(hosted(&[(key, value)]), key);
    }
    Ok(())
}

#[test]
fn trusted_proxy_hops_are_rejected_in_local_mode() -> TestResult {
    let key = keys::TRUSTED_PROXY_HOPS;
    for realm in [Realm::LocalNetwork, Realm::HostedWeb] {
        assert_eq!(load(realm, &[])?.trusted_proxy_hops(), 0);
        assert_eq!(load(realm, &[(key, "0")])?.trusted_proxy_hops(), 0);
        for value in ["1", "4"] {
            assert_rejects(load(realm, &[(key, value)]), key);
        }
    }
    Ok(())
}
