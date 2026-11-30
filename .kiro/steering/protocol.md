---
inclusion: auto
name: localchat-protocol
description: Canonical LocalChat protocol rules for envelopes, event types, compatibility, chat, presence, sessions, identity commands, and turn-based game events.
---

# Shared protocol

Load this guidance before creating or changing protocol events, JSON fields, serialization, compatibility behavior, chat commands, presence events, session commands, or game events. File-transfer details are in `file-transfer.md`.

## Shared protocol logic

The protocol is the compatibility contract for both applications. Do not implement separate, incompatible versions of it.

### Event-direction convention

Client-to-server events are commands. Server-to-client events are responses or
broadcasts. Event names do not imply direction; the event specification defines it.

For example, `chat.send` is a client-to-server command, while `chat.sent` is a
server-to-client broadcast. `file.request` is a client-to-server command, while
`file.request_received` is a server-to-client event sent to the intended receiver.

### Protocol ownership

All shared protocol types, serialization, validation helpers, and constants belong in `skeleton-core`

```text
crates/skeleton-core/src/
├── protocol/
│   ├── mod.rs
│   ├── envelope.rs
│   ├── identity.rs
│   ├── chat.rs
│   ├── presence.rs
│   ├── game.rs
│   ├── transfer.rs
│   └── error.rs
├── identity/
├── session.rs
├── chat.rs
├── game/
└── transfer.rs
```

Rules:

- Define one canonical Rust enum or sealed type hierarchy for protocol events
- Use serde tags so JSON remains stable and readable
- Keep event names, field names, and error codes stable once released
- Add new fields only in backward-compatible ways
- Add a protocol version field to every envelope
- The current protocol version is `1`. Applications must accept protocol version `1` and reject unsupported major versions with a clear error.
- Treat unknown event types as non-fatal: log them and continue the connection
- Do not place Rocket request/response types, Ratatui widgets, or browser JavaScript types in `skeleton-core`

### Message envelope

Every WebSocket message uses this envelope:

```json
{
  "v": 1,
  "type": "chat.send",
  "session": "a1b2c3",
  "request_id": "req_18",
  "payload": {}
}
```

Required fields:

- `v`: protocol version
- `type`: event or command name
- `session`: session identifier
- `request_id`: client-generated ID for commands that need a response
- `payload`: event-specific object

Server-to-client events may omit `request_id` when they are broadcasts rather than responses.

### Core events

Implement these event families:

| Family | Events | Purpose |
|---|---|---|
| Identity | `identity.get`, `identity.set` | Manage the local display name |
| Session | `session.create`, `session.join`, `session.join_request`, `session.leave`, `session.close` | Create, join, approve, leave, and end sessions |
| Presence | `presence.update`, `participant.joined`, `participant.left` | Maintain who is present and available |
| Chat | `chat.send`, `chat.sent`, `chat.history`, `chat.deleted` | Exchange and replay bounded chat history |
| Game | `game.invite`, `game.accept`, `game.decline`, `game.move`, `game.state`, `game.finished` | Start and play turn-based games |
| Transfer | `file.request`, `file.accept`, `file.reject`, `file.progress`, `file.complete`, `file.failed`, `file.expired` | Consent-based file transfer |
| System | `error`, `server.shutdown`, `session.expired` | Communicate failures and lifecycle changes |

### Chat rules

- Assign every message a server-generated unique ID
- Maintain a bounded in-memory history buffer per session
- Send recent history to a newly joined participant
- Broadcast new messages to all connected participants
- Use server timestamps for ordering; do not trust client clocks
- Limit message length, message rate, and history size
- Do not persist messages after the session closes

### Game rules

Games are protocol-level features, not UI features.

- A participant sends `game.invite`
- The invited participant accepts or declines
- The server creates a game ID and assigns players
- The server validates every `game.move`
- The server broadcasts a canonical `game.state` after each accepted move
- The server detects win, draw, abandonment, and timeout conditions
- Both clients must render the same canonical game state

Tic-tac-toe is the first implementation. Design the game module so future games can be added without changing the chat protocol.

Example move:

```json
{
  "v": 1,
  "type": "game.move",
  "session": "a1b2c3",
  "game": "tic_tac_toe",
  "game_id": "g_1",
  "player": "p_7",
  "cell": 4
}
```

Example canonical state:

```json
{
  "v": 1,
  "type": "game.state",
  "game": "tic_tac_toe",
  "game_id": "g_1",
  "board": ["X", null, "O", null, "X", null, null, null, null],
  "turn": "p_8",
  "status": "active"
}
```
