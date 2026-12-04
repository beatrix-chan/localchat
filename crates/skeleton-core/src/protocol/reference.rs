//! Reference data and rendering for the generated protocol event catalog.
//!
//! The developer guide's event catalog page is rendered from [`EventType::ALL`],
//! the per-event error lists below, and JSON examples serialized from real
//! protocol values, so the page cannot list an event that the code lacks.

use super::catalog::{Correlation, Direction, EventType, SessionScope};
use super::error::ErrorCode;
use serde_json::Value;
use std::fmt::Write as _;

/// Error codes any client command can receive before or regardless of its
/// event-specific handling.
pub const COMMAND_ENVELOPE_ERRORS: &[ErrorCode] = &[
    ErrorCode::MalformedMessage,
    ErrorCode::UnsupportedVersion,
    ErrorCode::WrongDirection,
    ErrorCode::MessageTooLarge,
    ErrorCode::RateLimited,
    ErrorCode::Internal,
];

/// Returns the event-specific error codes a command can receive in a
/// `system.error` response. Server-to-client events return an empty list.
#[must_use]
pub const fn command_errors(event: EventType) -> &'static [ErrorCode] {
    use ErrorCode as E;
    match event {
        EventType::IdentityGet => &[E::SessionUnavailable],
        EventType::IdentitySet => &[
            E::InvalidDisplayName,
            E::NameChangeLimited,
            E::SessionUnavailable,
        ],
        EventType::SessionCreate => &[E::InvalidDisplayName, E::CapacityExceeded],
        EventType::SessionJoin => &[
            E::InvalidDisplayName,
            E::SessionUnavailable,
            E::SessionFull,
            E::JoinRejected,
        ],
        EventType::SessionReconnect => &[E::InvalidReconnectState, E::SessionUnavailable],
        EventType::SessionJoinApprove => &[E::HostRequired, E::SessionUnavailable, E::SessionFull],
        EventType::SessionJoinReject | EventType::SessionClose => {
            &[E::HostRequired, E::SessionUnavailable]
        }
        EventType::SessionLeave => &[E::SessionUnavailable],
        EventType::ChatSend => &[E::EmptyMessage, E::MessageTooLong, E::SessionClosed],
        EventType::GameInvite => &[E::InviteeUnavailable, E::FeatureUnavailable],
        EventType::GameAccept | EventType::GameDecline => &[E::InactiveGame],
        EventType::GameMove => &[
            E::InactiveGame,
            E::NotAPlayer,
            E::NotYourTurn,
            E::CellOccupied,
            E::CellOutOfRange,
        ],
        EventType::GameLeave => &[E::InactiveGame, E::NotAPlayer],
        EventType::FileRequest => &[
            E::FeatureUnavailable,
            E::UploadLimitExceeded,
            E::TransferUnavailable,
        ],
        EventType::FileAccept | EventType::FileReject => &[
            E::TransferUnavailable,
            E::TransferNotAuthorized,
            E::TransferExpired,
        ],
        EventType::FileCancel => &[E::TransferUnavailable, E::TransferNotAuthorized],
        _ => &[],
    }
}

const fn direction_label(direction: Direction) -> &'static str {
    match direction {
        Direction::ClientToServer => "client → server",
        Direction::ServerToClient => "server → client",
    }
}

const fn correlation_label(correlation: Correlation) -> &'static str {
    match correlation {
        Correlation::Required => "required",
        Correlation::Optional => "optional",
    }
}

const fn scope_label(scope: SessionScope) -> &'static str {
    match scope {
        SessionScope::Required => "session identifier",
        SessionScope::Absent => "`null`",
        SessionScope::Optional => "session identifier or `null`",
    }
}

fn json_type(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

fn codes(list: &[ErrorCode]) -> String {
    list.iter()
        .map(|code| format!("`{}`", code.as_str()))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Renders the event catalog as a Zola Markdown page.
///
/// `examples` pairs each event with a full JSON envelope serialized from a
/// real protocol value. Events are rendered in the order given.
#[must_use]
pub fn render_event_catalog(examples: &[(EventType, Value)]) -> String {
    let mut out = String::from(
        "+++\ntitle = \"Event catalog\"\nweight = 8\n+++\n\n\
         <!-- Generated from crates/skeleton-core. Do not edit by hand. \
         Regenerate with: LOCALCHAT_BLESS_DOCS=1 cargo test -p skeleton-core event_catalog -->\n\n\
         This page is generated from the protocol types in `skeleton-core`. \
         Every JSON example is serialized from a real protocol value. \
         See [Protocol](@/developer-guide/protocol.md) for the envelope rules.\n\n\
         Any client command can also receive these error codes: ",
    );
    out.push_str(&codes(COMMAND_ENVELOPE_ERRORS));
    out.push_str(
        ".\n\nThe fields table lists the payload fields present in the example. \
         Fields that are omitted when empty may not appear. \
         Check the payload type in `crates/skeleton-core/src/protocol` for exact constraints.\n",
    );
    for (event, example) in examples {
        let _ = write!(
            out,
            "\n## `{name}`\n\n\
             - Direction: {direction}\n\
             - Family: {family}\n\
             - `request_id`: {correlation}\n\
             - `session`: {scope}\n",
            name = event.as_str(),
            direction = direction_label(event.direction()),
            family = event.family(),
            correlation = correlation_label(event.correlation()),
            scope = scope_label(event.session_scope()),
        );
        let errors = command_errors(*event);
        let error_line = match (event.direction(), *event) {
            (_, EventType::SystemError) => "carries any error code".to_owned(),
            (Direction::ServerToClient, _) => "none (server events receive no response)".to_owned(),
            (Direction::ClientToServer, _) if errors.is_empty() => {
                "envelope errors only".to_owned()
            }
            (Direction::ClientToServer, _) => codes(errors),
        };
        let _ = writeln!(out, "- Errors: {error_line}");
        match example.get("payload").and_then(Value::as_object) {
            Some(fields) if !fields.is_empty() => {
                out.push_str("\n| Field | JSON type |\n| --- | --- |\n");
                for (field, value) in fields {
                    let _ = writeln!(out, "| `{field}` | {} |", json_type(value));
                }
            }
            _ => out.push_str("\nThe payload is an empty object.\n"),
        }
        let pretty = serde_json::to_string_pretty(example).unwrap_or_default();
        let _ = write!(out, "\n```json\n{pretty}\n```\n");
    }
    out
}

#[cfg(test)]
mod tests;
