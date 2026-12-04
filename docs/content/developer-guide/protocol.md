+++
title = "Protocol"
weight = 3
+++

Protocol version `1` is defined in `crates/skeleton-core/src/protocol`. It is JSON over WebSocket. `skeleton-server` serves it at `/api/events` and `/api/sessions/<session>/events`, and LocalChat TUI speaks it as a client. Both routes check the upgrade's `Host` header (local mode only) and `Origin` header first, and answer a refused upgrade with `403 Forbidden`, before any protocol message; see [Security](@/developer-guide/security.md). LocalChat TUI sends no `Origin` header, which local mode accepts, and sends the typed address as `Host`, which must be an IP address, `localhost`, or a name in `LOCALCHAT_ALLOWED_HOSTS`.

## How LocalChat TUI uses it

1. The client connects to `ws://HOST:PORT/api/events`. Every command carries a fresh `request_id`.
2. Create session sends `session.create` with `"session": null`. The host receives `session.created` with its participant ID, the PIN, a reconnect credential, and the session snapshot; the envelope names the session.
3. Join session sends `session.join` with `"session": null` and the PIN. The joiner receives `session.join_pending`; the host receives `session.join_request` and answers with `session.join_approve` or `session.join_reject`. On approval the joiner receives `session.joined` and `chat.history`.
4. Later commands, such as `chat.send`, `session.leave`, and `session.close`, name the session from `session.created` or `session.joined`.
5. After a dropped connection the client sends `session.reconnect` with that session and the reconnect credential. A restored participant receives `session.joined` with `"restored": true`.

## Envelope

```json
{
  "v": 1,
  "type": "chat.send",
  "session": "a1b2c3",
  "request_id": "req_18",
  "payload": {}
}
```

`session` is always present; its value may be `null` for events that have no session yet. Server broadcasts may omit `request_id`. Unknown event types are not fatal. Unsupported versions are rejected.

## Event names in code

- Identity: `identity.get`, `identity.set`, `identity.current`, `identity.updated`
- Session: `session.create`, `session.created`, `session.join`, `session.joined`, `session.join_request`, `session.join_pending`, `session.join_approve`, `session.join_reject`, `session.reconnect`, `session.snapshot`, `session.leave`, `session.close`, `session.closed`, `session.expired`
- Presence: `presence.update`, `participant.joined`, `participant.left`
- Chat: `chat.send`, `chat.sent`, `chat.history`, `chat.deleted`
- Game: `game.invite`, `game.invited`, `game.accept`, `game.decline`, `game.declined`, `game.invite_expired`, `game.move`, `game.state`, `game.leave`, `game.finished`
- Transfer: `file.request`, `file.request_received`, `file.requested`, `file.accept`, `file.reject`, `file.cancel`, `file.authorized`, `file.ready`, `file.progress`, `file.complete`, `file.failed`, `file.expired`
- System: `system.error`, `server.shutdown`

Which direction each event travels, and its exact payload fields, are defined in `protocol/catalog.rs` and the per-family files. The [Event catalog](@/developer-guide/event-catalog.md) is generated from those types and lists each event's direction, example fields, error codes, and a serialized JSON example. A `skeleton-core` test fails when the page is stale. To regenerate it and rebuild the documentation site from the repository root:

```sh
LOCALCHAT_BLESS_DOCS=1 cargo test -p skeleton-core event_catalog
zola --root docs build --output-dir "$PWD/apps/localchat-web/public/docs" --force
```

Use an absolute `--output-dir`; with a relative path the theme's stylesheet lookup fails. On PowerShell, set `$env:LOCALCHAT_BLESS_DOCS='1'` before the test and use `"$PWD\apps\localchat-web\public\docs"`.

## Error codes

`MALFORMED_MESSAGE`, `UNSUPPORTED_VERSION`, `WRONG_DIRECTION`, `MESSAGE_TOO_LARGE`, `REALM_MISMATCH`, `CROSS_SERVER_FORBIDDEN`, `INVALID_DISPLAY_NAME`, `NAME_CHANGE_LIMITED`, `INVALID_RECONNECT_STATE`, `SESSION_UNAVAILABLE`, `JOIN_REJECTED`, `SESSION_FULL`, `HOST_REQUIRED`, `SESSION_CLOSED`, `RATE_LIMITED`, `CAPACITY_EXCEEDED`, `UPLOAD_LIMIT_EXCEEDED`, `EMPTY_MESSAGE`, `MESSAGE_TOO_LONG`, `INACTIVE_GAME`, `CELL_OCCUPIED`, `CELL_OUT_OF_RANGE`, `NOT_A_PLAYER`, `NOT_YOUR_TURN`, `INVITEE_UNAVAILABLE`, `FEATURE_UNAVAILABLE`, `TRANSFER_UNAVAILABLE`, `TRANSFER_NOT_AUTHORIZED`, `TOKEN_INVALID`, `TOKEN_EXPIRED`, `TOKEN_USED`, `SIZE_MISMATCH`, `HASH_MISMATCH`, `TRANSFER_EXPIRED`, `INVALID_CONFIG`, `MISSING_SECURITY_LIMIT`, `TEMPORARY_STORAGE_FAILURE`, `BROADCAST_LAGGED`, `SHUTDOWN_TIMEOUT`, `INTERNAL_ERROR`.

## Example

```json
{ "v": 1, "type": "game.move", "session": "a1b2c3", "request_id": "req_20",
  "payload": { "game_id": "g_1", "cell": 4 } }
```

This example follows the steering sketch; the exact `game.move` payload is in `protocol/game.rs`.
