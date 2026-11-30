# LocalChat &mdash; Agent Instructions

LocalChat is a local-network ephemeral chat application written in Rust. It lets people create or join temporary chat sessions using a six-digit PIN or nearby-session discovery. It supports real-time chat, optional file sharing, and small turn-based games such as tic-tac-toe.

This is a monorepo containing a reusable foundation and two separate applications:

1. **LocalChat TUI** &mdash; a local-network, ephemeral terminal chat application.
2. **LocalChat Web** &mdash; a hosted, ephemeral browser chat application deployed to Render.

Both applications are built from the same foundation, but they are separate products with separate session realms. A TUI user cannot join a hosted web session, and a browser user cannot join a local TUI session.

## Product intent

LocalChat lets people create or join temporary chat sessions using a six-digit PIN. It supports real-time chat, optional file sharing, and small turn-based games such as tic-tac-toe.

- Sessions are temporary and in-memory
- Do not persist chat history, files, participant data, or game state beyond the lifetime of a session unless explicitly requested
- The TUI application is intended for people on the same trusted local network
- The web application is intended for browser users connecting to the same hosted Render service
- A six-digit PIN is a convenience code for joining a private session, not a substitute for strong authentication.
- Nearby-session discovery is available only in the TUI application and must be explicit and host-approved
- File sharing is inspired by LocalSend: local-network transfer with explicit receiver consent
- Tic-tac-toe is the first game because it is small, turn-based, and easy to model as protocol events

## Non-goals

Do not build these in the current version:

- Cloud accounts, cloud message storage, or internet relay servers
- End-to-end encryption across the internet
- Persistent message history, contacts, profiles, or cross-device sync
- A general-purpose social network
- Cross-server session routing, cloud discovery, NAT traversal, or public relay infrastructure
- A complex JavaScript frontend framework (such as React, Vue, Svelte, etc.) or build pipeline
- Docker deployment unless a specific need makes it necessary

## Repository layout

```
📦 localchat/
├─ apps/
│  ├─ localchat-tui/                            # Application 1: Local-network terminal chat
│  │  └─ assets/
│  └─ localchat-web/                            # Application 2: Hosted browser chat
│     └─ assets/
├─ crates/
│  ├─ skeleton-core/                            # Shared protocol, identity, sessions, validation
│  ├─ skeleton-server/                          # Shared Rocket/WebSocket server components
│  ├─ skeleton-tui/                             # Shared Ratatui components
│  └─ skeleton-web/                             # Shared web components
├─ docs/                                        # Zola documentation site
│  ├─ user-manual/                              # Shared Ratatui components
│  └─ developer-guide/                          # Shared web components
├─ AGENTS.md
├─ render.yaml
├─ Cargo.toml
├─ LICENSE
└─ README.md
```

### Assets

The following assets already exist and must be used where appropriate. Do not create duplicate logo, favicon, or icon assets unless a new assets is explicitly required.

#### LocalChat TUI assets

```
apps/localchat-tui/assets/
├── logo_ascii_codepage473.txt
└── logo_ascii_minimalist.txt
```

| Asset | Purpose |
| --- | --- |
| `logo_ascii_codepage473.txt` | ASCII logo intended for terminals that support Code Page 437/473-style characters |
| `logo_ascii_minimalist.txt` | Minimalist ASCII logo for broader terminal compatibility |

Rules:

- use these assets for the LocalChat TUI welcome screen, help overlay, or branding where appropriate
- Do not modify the asset files unless explicitly asked
- Do not assume a particular ASCII logo renders correctly in every terminal; prefer the minialist version when broad compatibility matters
- Do not embed binary images in the TUI

#### Local Chat Web Assets

Location:

```text
apps/localchat-web/assets/
├── apple-touch-icon.png
├── favicon-16.svg
├── favicon-32.svg
├── favicon-64.svg
├── favicon-96.svg
├── favicon-128.svg
└── favicon.ico
```

| Asset | Purpose |
|---|---|
| `apple-touch-icon.png` | Apple device home-screen icon |
| `favicon-16.svg` | Small scalable favicon |
| `favicon-32.svg` | Standard scalable favicon |
| `favicon-64.svg` | Larger scalable favicon |
| `favicon-96.svg` | Larger scalable favicon |
| `favicon-128.svg` | Larger scalable favicon |
| `favicon.ico` | Legacy browser favicon |

Rules:

- Serve these assets from the LocalChat Web application
- Reference favicons in the browser client’s HTML head
- Do not copy these assets into `docs/` unless the documentation site explicitly needs its own favicon or branding assets
- Do not modify the asset files unless explicitly asked
- Do not generate replacement favicons or logos without asking first

#### Asset placement

Keep application-specific assets inside the application that uses them:

```text
apps/localchat-tui/assets/       # TUI-only assets
apps/localchat-web/assets/       # Web-only assets
docs/static/                     # Documentation-site-only assets
```

Do not place shared branding assets in `crates/`. If an asset is genuinely needed by both applications, ask before moving it to a shared location.

### Application boundaries

| Application | Interface | Session realm | Deployment |
| ---- | ---- | ---- | ---- |
| `apps/localchat-tui` | Ratatui terminal | Local network session | Local binary |
| `apps/localchat-web` | Browser | Hosted web session | Render public demo |

The TUI and web applications do not interoperate directly.

```text
LocalChat TUI session realm ≠ LocalChat Web session realm
```

A TUI user cannot join a hosted web session. A browser user cannot join a local network session hosted by another user. A hosted web service must not discover, connect to, relay messages to, or share state with a local TUI server.

Do not implement cross-server session routing, cloud discovery, NAT traversal, or public relay infrastructure.

## User-facing terminology

Use these labels consistently in both application, protocol documentation, and the Zola documentation site.

| Term | Meaning | Use when |
| --- | --- | --- |
| **Local network session** | A temporary session hosted by a user’s LocalChat TUI server on their device or LAN | Referring to a TUI-hosted session |
| **Hosted web session** | A temporary session hosted by the LocalChat Web service on Render | Referring to a web-hosted session |
| **Public demo** | The initial, limited hosted web deployment of LocalChat Web | Referring specifically to the Render deployment |
| **Nearby sessions** | Sessions advertised on the user’s current local network | Referring to TUI LAN discovery |
| **Same-server participants** | Users connected to the same LocalChat server instance | Describing who can interact in a session |

Do not use "local session", "cloud session", or "remote session" as standalone labels. They are ambiguous.

Use this exact isolation explanation in user-facing interfaces and documentation:

> Hosted web sessions are separate from local network sessions. This service does not discover, connect to, or relay messages to sessions running on your local network.

## Technology roles

Use each technology for a clearly bounded purpose. Do not duplicate responsibilities between crates or applications.

| Technology | Role | Use it for | Do not use it for |
| --- | --- | --- | --- |
| Rust | Primary implementation language | All server, protocol, client, game, and documentation tooling logic | Introducing a second application language |
| Tokio | Async runtime | WebSocket connections, timers, concurrent I/O, background tasks | Blocking file I/O without `spawn_blocking` where appropriate |
| Serde | Serialization | Protocol JSON types, configuration, and API payloads | Business rules or UI rendering |
| Rocket | Web server and web-client host | HTTP routes, static web assets, WebSocket upgrade endpoints, file upload/download | Terminal rendering or protocol/domain rules |
| `rocket_ws` | WebSocket support | Live bidirectional events between server and clients | Replacing HTTP for file upload/download |
| Ratatui | Terminal UI framework | TUI layout, widgets, keyboard interaction, terminal rendering | Networking, session logic, or protocol parsing |
| crossterm | Terminal input/events | Keyboard input, terminal events, raw mode, alternate screen | Drawing UI widgets directly |
| Clap | CLI interface | `create`, `join`, `discover`, `--web`, configuration flags | Implementing chat or game behavior |
| Zola | Documentation site generator | User manual and developer guide | Serving the live application UI |
| tracing | Observability | Structured logs, spans, connection/session diagnostics | Logging message contents, PINs, or file data by default |

## Shared Foundation

The `crates/` directory contains the reusable foundation. It must not depend on either application.

```
crates/
├─ skeleton-core/
├─ skeleton-server/
├─ skeleton-tui/
└─ skeleton-web/
```

### `skeleton-core`

This crate owns shared, application-agnostic domain logic.

Include:

- Protocol envelope and versioning
- JSON serialization helpers
- Session lifecycle: create, join, leave, expire, close
- Participant identity, presence, roles, permissions, and host controls
- Display-name generation, validation, and sanitization
- Chat message IDs, ordering, and bounded in-memory history
- A game trait or interface for turn-based games
- Error codes and typed errors
- Rate-limit and validation primitives
- File-transfer metadata, consent state, hashes, and limits

The server must be the authority for session state and game state. Clients render state; they do not independently decide whether an action is valid.

### `skeleton-server`

This crate provides reusable Rocket and WebSocket server components.

Include:

- Rocket application builder
- WebSocket route and connection lifecycle
- In-memory session registry
- Event broadcast channels
- Health endpoint
- Environment-driven configuration
- Graceful shutdown
- Optional LAN-discovery abstraction

Do not include LocalChat-specific product features in this crate.

### `skeleton-tui`

This crate provides reusable Ratatui components.

Include:

- Ratatui application skeleton
- Chat pane, participant pane, input pane, and status bar components
- Keyboard event handling
- Help overlay
- Connection-state handling
- A reusable tic-tac-toe board widget, if games are part of the foundation

Do not include LocalChat-specific UI, branding, or product flows.

### `skeleton-web`

This crate provides reusable web components.

Include:

- Rocket static-asset serving
- Minimal HTML, CSS, and JavaScript chat components
- Origin-based WebSocket URL helper
- Participant list, message list, composer, and status components
- Reusable game-board rendering patterns

Do not include LocalChat-specific UI, branding, or product flows.

## LocalChat TUI

`apps/localchat-tui` is the first application. It is a local-network, ephemeral terminal chat application.

The TUI application includes both a client interface and a local server. When a user creates a local network session, their LocalChat TUI process hosts that session and other TUI users may connect to it over the LAN.

A LocalChat TUI user may either host a local network session or join a session hosted by another TUI user. The hosting TUI process runs the local server; joining TUI users connect to that server as clients.

### Purpose

- Users run a LocalChat TUI server on their own device
- Other TUI users on the same LAN can join using a PIN or nearby-session discovery
- TUI users connected to the same local server can chat and play together
- The application does not connect to LocalChat Web sessions

### Nearby-session discovery scope

Nearby-session discovery lists only LocalChat TUI sessions advertised on the user’s
current local network. It does not discover LocalChat Web sessions, Render-hosted
sessions, or devices outside the local network.

Nearby-session discovery is available only in LocalChat TUI. It must be explicitly
enabled by the user and is unavailable in LocalChat Web and hosted web sessions.

### Required features

- Display-name selection before the first session
- Create a local network session
- Join using a six-digit PIN
- Discover nearby sessions, where supported
- View participants, presence, and connection state
- Send and receive chat
- View recent chat history after joining
- Play tic-tac-toe
- Leave or close a session
- Optional: request, accept, upload, and download files with explicit consent

### TUI technology

Use Ratatui for rendering and crossterm for terminal input and events.

The TUI must include:

- A first-run display-name screen
- A chat message pane with autoscroll
- A message input box
- A participant list
- Session status, hosting context, host identity, and connection state
- A tic-tac-toe board view
- Clear keyboard shortcuts and accessible error messages

## LocalChat Web

`apps/localchat-web` is the second application. It is a hosted, ephemeral browser chat application deployed to Render.

### Purpose

- The Rocket server hosts independent in-memory sessions
- Browser users create or join hosted web sessions using a PIN
- Browser users connected to the same hosted server can chat and play together
- The application does not connect to LocalChat TUI sessions or a user’s local network

### Required features

- Display-name selection before the first session
- Create a hosted web session
- Join using a six-digit PIN
- View participants, presence, and connection state
- Send and receive chat
- View recent chat history after joining
- Play tic-tac-toe
- Leave or close a session
- Optional: request, accept, upload, and download files with explicit consent

### Web technology

Use Rocket for the server and browser-client host. Use `rocket_ws` for WebSocket communication.

The initial browser UI should use plain HTML, CSS, and a small amount of JavaScript. Avoid React, Vue, Svelte, bundlers, or a Node-based frontend toolchain unless there is a clear need.

## User identity and display names

Before a user starts or joins their first session, LocalChat assigns them a human-friendly display name.

The default display-name format is:

```text
<adjective>-<animal>-<two-digit-number>
```

Examples:

- `brave-otter-42`
- `calm-fox-07`
- `swift-penguin-83`
- `curious-tiger-19`

### Name rules

- Generate the name locally on the client before the first session is created or joined
- Use a cryptographically secure random source for the two-digit number
- Use curated, inclusive, non-offensive adjective and animal word lists
- Use lowercase ASCII letters, hyphens, and digits only
- The number must be exactly two digits, including a leading zero when needed: `00` through `99`
- Do not use personally identifiable information, email addresses, device names, or hardware identifiers as the default display name.
- Do not treat the display name as an authentication credential or unique identity
- Allow the user to edit the name before joining or creating a session
- Allow the user to change the display name later, subject to server-side rate limits
- Preserve the user’s chosen name locally for future sessions, unless the user clears local data or explicitly chooses a new random name.
- If a name collides within the same session, permit duplicates but visually distinguish participants using a short server-generated participant ID or color

### Name generation

Implement name generation in `skeleton-core`, not separately in the TUI or web client.

```
crates/skeleton-core/src
└─ identity/
   ├─ mod.rs
   ├─ name.rs
   ├─ adjectives.rs
   └─ animals.rs
```

Suggested API:

```rust
pub fn generate_display_name() -> String;

pub fn validate_display_name(name: &str) -> Result<(), NameError>;
```

Validation rules:

- Must be non-empty
- Must contain only lowercase ASCII letters, hyphens, and digits
- Must match the default format when generated by LocalChat
- Must have a configurable maximum length
- Must not contain whitespace, control characters, emojis, or ambiguous URL delimiters
- Must be sanitized and length-limited before being sent to the server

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

### File-transfer rules

File transfer is available only between participants connected to the same LocalChat server instance. In LocalChat TUI, transfer may use direct local-network transfer where supported. In LocalChat Web, transfer uses the hosted LocalChat Web service and is subject to hosted upload limits.

File sharing must be explicit, consent-based, ephemeral, and tightly limited. A file transfer is a temporary exchange; it is not persistent shared storage.

#### Transfer states

Maintain a short-lived in-memory transfer state for each proposed transfer.

A transfer state contains only coordination metadata:

- `transfer_id`: server-generated unique transfer identifier
- `session_id`: the session in which the transfer was requested
- `sender_participant_id`: stable participant ID of the sender
- `receiver_participant_id`: stable participant ID of the intended receiver
- `proposed_file_name`: sanitized original filename
- `declared_content_type`: client-declared MIME type; treat as untrusted metadata
- `declared_size_bytes`: client-declared file size
- `sha256_hash`: optional expected SHA-256 digest
- `status`: `requested`, `accepted`, `rejected`, `uploading`, `completed`, `failed`, or `expired`
- `created_at`: server timestamp
- `expires_at`: server-defined expiration time
- `upload_token`: short-lived, single-use authorization token for the upload request

Do not store user profiles, message history, permanent file records, or analytics data in the transfer state.

#### Transfer lifecycle

1. The sender sends `file.request` with sanitized metadata
2. The receiver receives a transfer request and explicitly accepts or rejects it
3. If accepted, the server creates a short-lived upload authorization and returns a one-time upload token
4. The sender uploads the file bytes over HTTP using that token
5. The server validates the upload against the authorized transfer state
6. After successful validation, the receiver downloads or receives the file
7. The server marks the transfer complete, notifies both participants, and deletes the transfer state and any temporary file
8. If the receiver rejects, the sender cancels, the transfer expires, validation fails, or the session ends, the server deletes the transfer state and any temporary file

#### Temporary file storage

Temporary file bytes may be stored only while a transfer is actively in progress.

Rules:

- Store temporary files outside the web-served application directory
- Use a server-generated random storage name; never use the client-supplied filename as a filesystem path
- Do not place temporary files in a publicly readable or directly downloadable directory
- Enforce a maximum file size before and during upload
- Enforce an upload timeout and an overall transfer expiration time
- Limit the number of concurrent transfers per participant and per session
- Verify the SHA-256 hash when the sender provides one
- Treat the filename, MIME type, extension, and declared size as untrusted metadata
- Do not execute, open, preview, convert, or automatically trust received files
- Serve downloads with conservative headers and do not allow direct path-based access to stored files
- Delete temporary files immediately after successful delivery, rejection, cancellation, validation failure, expiration, or session close

OWASP recommends storing uploads outside the web root, using application-mapped identifiers rather than user-controlled filenames, and validating filename and content type as untrusted metadata.

#### Session-end cleanup

When a session ends, the server must immediately:

- Mark every active transfer as `failed` or `expired`.
- Notify affected participants where practical.
- Revoke all outstanding upload tokens.
- Delete every temporary file associated with that session.
- Remove every transfer-state record associated with that session.

“Delete temporary transfer state” means deleting both:

1. The in-memory transfer metadata record
2. Any temporary file bytes stored during an active transfer

It does **not** mean retaining files “for later” or moving them into persistent storage.

#### Protocol events

Use these events:

| Event | Direction | Purpose |
|---|---|---|
| `file.request` | Sender &rarr; server | Request permission to send a file |
| `file.request_received` | Server &rarr; receiver | Ask the receiver to accept or reject |
| `file.accept` | Receiver &rarr; server | Accept the transfer |
| `file.reject` | Receiver &rarr; server | Reject the transfer |
| `file.authorized` | Server &rarr; sender | Provide a short-lived upload token and upload URL |
| `file.progress` | Server &rarr; participants | Report optional upload or download progress |
| `file.complete` | Server &rarr; participants | Confirm successful transfer and integrity verification |
| `file.failed` | Server &rarr; participants | Report rejection, cancellation, timeout, size violation, or hash mismatch |
| `file.expired` | Server &rarr; participants | Report that the transfer request or authorization expired |

#### Example request

```json
{
  "v": 1,
  "type": "file.request",
  "session": "a1b2c3",
  "request_id": "req_31",
  "payload": {
    "file_name": "holiday-photo.jpg",
    "content_type": "image/jpeg",
    "size_bytes": 2457600,
    "sha256": "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
  }
}
```

#### Example authorization

```json
{
  "v": 1,
  "type": "file.authorized",
  "session": "a1b2c3",
  "request_id": "req_31",
  "payload": {
    "transfer_id": "t_9",
    "upload_url": "/api/sessions/a1b2c3/files/t_9/upload",
    "upload_token": "short-lived-one-time-token",
    "expires_at": 1764420000
  }
}
```

#### Example completion

```json
{
  "v": 1,
  "type": "file.complete",
  "session": "a1b2c3",
  "payload": {
    "transfer_id": "t_9",
    "file_name": "holiday-photo.jpg",
    "size_bytes": 2457600,
    "sha256": "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
  }
}
```

#### Security rules

- Require explicit receiver consent before any file bytes are transferred
- Use a one-time, short-lived upload token bound to the transfer ID, session ID, sender participant ID, and receiver participant ID
- Reject upload requests with missing, expired, reused, or mismatched tokens
- Reject uploads that exceed the declared or configured maximum size
- Reject uploads after the transfer expires
- Reject uploads from a participant other than the authorized sender
- Reject hash mismatches with a clear `file.failed` event
- Do not trust client-supplied MIME types, extensions, or filenames for security decisions
- Do not allow one participant to access another participant’s transfer state, upload token, or temporary file
- Do not allow a transfer to continue after either participant leaves the session
- Do not retain file bytes or transfer metadata after the transfer completes, fails, expires, or the session ends

LocalSend’s protocol similarly separates transfer preparation from binary upload and uses a file-specific token; it also verifies an optional SHA-256 digest and returns an error on mismatch. Use this as design context, not as a reason to copy its protocol text or implementation.

## User interface parity

Both applications must present the same core capabilities and use consistent terminology.

Both applications must support:

- Assigning or editing a display name before creating or joining the first session
- Creating a session
- Joining with a PIN
- Viewing participants, display names, and connection status
- Sending and receiving chat
- Viewing recent chat history after joining
- Inviting, accepting, playing, and viewing tic-tac-toe
- Seeing protocol, connection, and validation errors
- Leaving or closing a session

Use the same labels across both applications:

- `Create session`
- `Join session`
- `Participants`
- `Chat`
- `Tic-tac-toe`
- `Send`
- `Leave session`
- `End session`

Use application-specific labels only where necessary:

- TUI: `Nearby sessions`
- Web: `Hosted web session`
- Web: `Public demo`

## TUI layout draft

### First-run name screen

```text
┌──────────────────────────────────────────────────────────────────────────────┐
│ Welcome to LocalChat                                                         │
├──────────────────────────────────────────────────────────────────────────────┤
│                                                                              │
│                         Your suggested name:                                 │
│                                                                              │
│                             brave-otter-42                                   │
│                                                                              │
│         [Enter] Use this name    [R] Generate a new name    [E] Edit name    │
│                                                                              │
└──────────────────────────────────────────────────────────────────────────────┘
```

### Main chat layout

```text
┌──────────────────────────────────────────────────────────────────────────────────┐
│ LocalChat TUI                                                                    │
│ Local network session · PIN: 482913 · Connected ●                                │
├───────────────────────────────────────────────────────────┬──────────────────────┤
│ Chat                                                      │ Participants         │
│                                                           │                      │
│ [10:02] brave-otter-42: Hello!                            │ ● brave-otter-42     │
│ [10:02] calm-fox-07: Hi!                                  │   host               │
│ [10:03] brave-otter-42: Want to play tic-tac-toe?         │ ● calm-fox-07        │
│                                                           │ ○ swift-penguin-83   │
│                                                           │                      │
│                                                           │ Server               │
│                                                           │ Local network        │
│                                                           │ Nearby sessions: on  │
├───────────────────────────────────────────────────────────┴──────────────────────┤
│ Message: type a message…                                                         │
├──────────────────────────────────────────────────────────────────────────────────┤
│ [Enter] Send  [Ctrl+G] Games  [Ctrl+F] Files  [Ctrl+L] Leave  [Ctrl+C] Quit      │
└──────────────────────────────────────────────────────────────────────────────────┘
```

### Tic-tac-toe overlay

When a game is active, show it as a centered modal or right-side panel. Do not hide the chat history entirely.

```text
┌──────────────────────────────────────────────────────────────────────────────┐
│ Tic-tac-toe — brave-otter-42 vs calm-fox-07   Turn: calm-fox-07  Active      │
├──────────────────────────────────────────────────────────────────────────────┤
│                                                                              │
│                                 ┌───┬───┬───┐                                │
│                                 │ X │   │ O │                                │
│                                 ├───┼───┼───┤                                │
│                                 │   │ X │   │                                │
│                                 ├───┼───┼───┤                                │
│                                 │   │   │   │                                │
│                                 └───┴───┴───┘                                │
│                                                                              │
│                     [Arrow keys] Move     [Enter] Place mark                 │
│                                  [Esc] Close board                           │
│                                                                              │
└──────────────────────────────────────────────────────────────────────────────┘
```

### TUI behavior

- The chat pane must autoscroll unless the user has scrolled upward
- The input box must support normal text editing and a visible cursor
- The participant pane must distinguish the host, connected users, and pending join requests
- The status bar must show connection state, hosting context, session type, and relevant shortcuts
- Use keyboard-first interaction; every important action must be reachable without a mouse
- Show validation errors inline near the input or in a dismissible status area
- Preserve a responsive layout at common terminal sizes; collapse the participant pane gracefully on narrow terminals.

## Web layout draft

### First-run name screen

```text
┌──────────────────────────────────────────────────────────────────────────────┐
│ Welcome to LocalChat Web                                                     │
├──────────────────────────────────────────────────────────────────────────────┤
│                                                                              │
│                         Your suggested name:                                 │
│                                                                              │
│                             brave-otter-42                                   │
│                                                                              │
│         [Use this name]   [Generate a new name]   [Edit name]                │
│                                                                              │
└──────────────────────────────────────────────────────────────────────────────┘
```

### Main chat layout

```text
┌──────────────────────────────────────────────────────────────────────────────┐
│ LocalChat Web                                                                │
│ Hosted web session · Public demo · Connected ●                               │
├───────────────────────────────────────────────────────┬──────────────────────┤
│ Chat                                                  │ Participants         │
│                                                       │                      │
│ 10:02  brave-otter-42: Hello!                         │ brave-otter-42 (host)│
│ 10:02  calm-fox-07: Hi!                               │                      │
│ 10:03  brave-otter-42: Want to play tic-tac-toe?      │ calm-fox-07          │
│                                                       │ swift-penguin-83     │
│                                                       │                      │
│                                                       │ Server               │
│                                                       │ LocalChat Web        │
│                                                       │ LAN discovery: off   │
├───────────────────────────────────────────────────────┴──────────────────────┤
│ [ Type a message…                                                   ] [Send] │
├──────────────────────────────────────────────────────────────────────────────┤
│ Games · Files · Leave session · End session                                  │
└──────────────────────────────────────────────────────────────────────────────┘
```

### Web behavior

- Use the same top-level regions: header, chat, participants/server sidebar, composer, and action bar
- Keep the chat pane scrollable and automatically scroll to the newest message unless the user has scrolled upward
- Use the same event stream and canonical state as the TUI
- Render tic-tac-toe as a modal or side panel; do not replace the chat view
- Use accessible form controls, visible focus states, and keyboard-submit support
- Show connection status, hosting context, and errors prominently
- Use responsive CSS so the participant sidebar collapses on small screens
- Avoid animations or UI complexity that obscure connection, consent, or game state

## Documentation

LocalChat has two documentation surfaces:

1. **In-app TUI documentation** — rendered directly by Ratatui.
2. **Zola documentation site** — served by LocalChat Web at `/docs/`.

They serve different purposes and must not be treated as the same implementation.

### In-app TUI documentation

The TUI must include offline, in-terminal documentation rendered by Ratatui.

Provide:

- A help overlay opened with `?` or <kbd>F1</kbd>
- A shortcuts reference
- An explanation of display names, local network sessions, discovery, chat, games, and file transfer
- Contextual error explanations.
- A visible command/action bar for the most common actions

The help overlay must be readable without leaving the terminal and must not require an internet connection.

Do not embed the Zola-generated HTML site inside the TUI. The TUI documentation is a
native Ratatui interface, not a web page.

### Zola documentation site

Use Zola for the web documentation. Zola is a fast, single-binary static-site generator
with a built-in template engine and CLI.

Place the documentation source under:

```text
docs/
├── config.toml
├── content/
│   ├── _index.md
│   ├── user-manual/
│   │   ├── _index.md
│   │   ├── getting-started.md
│   │   ├── display-names.md
│   │   ├── localchat-tui.md
│   │   ├── localchat-web.md
│   │   ├── creating-and-joining.md
│   │   ├── chatting.md
│   │   ├── tic-tac-toe.md
│   │   ├── file-sharing.md
│   │   └── troubleshooting.md
│   └── developer-guide/
│       ├── _index.md
│       ├── architecture.md
│       ├── development-setup.md
│       ├── protocol.md
│       ├── debugging.md
│       ├── testing.md
│       ├── deployment.md
│       └── security.md
├── static/
└── templates/
```

Build the site into the LocalChat Web static-assets directory:

```bash
zola build --root docs --output-dir apps/localchat-web/public/docs
```

Serve the generated output through Rocket:

```rust
use rocket::fs::FileServer;

rocket::build()
    .mount("/", routes![...])
    .mount("/docs", FileServer::from("public/docs"))
```

The documentation must be available at:

```text
[https://localchat-web.onrender.com/docs/](https://localchat-web.onrender.com/docs/)
```

*`https://localchat-web.onrender.com` is a placeholder for the actual Render service URL at the moment.*

Set Zola’s `base_url` to match the deployed documentation path:

```toml
# docs/config.toml
base_url = "https://localchat-web.onrender.com/docs/"
```

For local development, use:

```bash
zola serve --root docs --base-url http://127.0.0.1:8787/docs/
```

### User manual

The user manual is for people using LocalChat, not people modifying it.

It must include:

- What LocalChat is and what “ephemeral chat” means
- System requirements and supported platforms
- Getting started: install, launch, choose or edit a display name, create a session, share a PIN, and join a session.
- Display names, regeneration, editing, duplicates, and privacy expectations
- LocalChat TUI and LocalChat Web
- Local network sessions and hosted web sessions
- Nearby-session discovery and host approval
- Chatting, presence, and leaving a session
- Playing tic-tac-toe
- Sending and receiving files, including consent and safety guidance
- Keyboard shortcuts for the TUI
- Browser interface instructions for LocalChat Web
- Troubleshooting: firewall, discovery failures, connection loss, and permission issues
- Privacy and security expectations

### Developer guide

The developer guide is for contributors and maintainers.

It must include:

- Repository layout and crate responsibilities
- Development environment setup for Rust and Zola
- How to build and run the TUI and web applications
- How to build and serve the documentation site
- How to run tests, formatting, and linting
- Protocol reference: message envelope, event catalog, error codes, and examples
- Architecture decisions and data-flow diagrams
- Debugging guidance: logs, tracing, WebSocket inspection, common failures, and test sessions.
- Deployment and packaging guidance for local binaries and documentation hosting
- Security model, threat model, limits, and known limitations
- Contribution workflow and release process

### Documentation rules

- Write documentation in Markdown
- Keep user documentation practical and task-oriented
- Keep developer documentation accurate to the current implementation
- Update documentation whenever protocol events, commands, UI behavior, or setup steps change
- Do not document unimplemented features as available
- Include runnable command examples
- Include a protocol example for every new event type
- Build the documentation site with Zola
- Serve the generated Zola output through LocalChat Web at `/docs/`
- Do not mix Zola output into the LocalChat Web application UI
- Do not embed the Zola-generated HTML site inside the TUI

## MCP servers

You will have access to MCP servers. Always consult the relevant documentation, specification, or source through MCP before implementing or changing an integration.

Priority order:

1. Project documentation and source code
2. Official documentation for the technology in question
3. Protocol specifications and examples
4. Established, reputable third-party references

When using MCP:

- Prefer official documentation over blog posts or generated summaries
- Verify crate/API names, function signatures, configuration options, and version compatibility before writing code
- Do not invent command-line flags, crate APIs, configuration keys, or protocol fields
- If documentation is unavailable or ambiguous, state the uncertainty and ask before making an architectural decision
- Cite or reference the documentation source in code comments only when it prevents a future misunderstanding; do not paste large documentation excerpts into source files

## Security requirements

Treat this as local-network and hosted software with real security boundaries.

Always:

- Generate PINs using a cryptographically secure random source
- Generate display names using a cryptographically secure random source
- Rate-limit PIN attempts, joins, messages, WebSocket connections, uploads, and name changes
- Validate all user input, message sizes, participant counts, display names, and file sizes
- Require explicit consent before receiving a file
- Verify uploaded files with a hash
- Give the host the ability to reject participants and close the session
- Remove all session state when a session ends
- Clearly indicate when a session is public/discoverable versus PIN-protected
- Clearly indicate whether a session is a local network session or hosted web session

Never:

- Automatically open, execute, or trust received files
- Store files or chat content beyond the active session without explicit user action
- Expose administrative endpoints without authorization
- Trust client-supplied user IDs, display names, roles, game turns, or file metadata
- Use display names as authentication credentials, authorization decisions, or stable participant identities
- Log secrets, PINs, file contents, or full message bodies by default

## Code style

- Use Rust 2021 edition or newer
- Use `rustfmt` and `clippy`; both must pass before considering work complete
- Prefer explicit types at public API boundaries
- Use `thiserror` for library errors and `anyhow` only at binary/application edges where context is useful
- Use `serde` with explicit `#[serde(rename_all = "snake_case")]` where appropriate
- Keep functions small and focused; extract protocol, validation, identity, and game rules into testable pure functions
- Avoid `unwrap()` and `expect()` in server request paths and client event loops; return typed errors or recover gracefully
- Use async Rust with Tokio for networking and background tasks
- Do not add heavyweight dependencies without justification

## Commands

Use these commands once the project is initialized. Replace placeholders only if the actual workspace layout differs.

```bash
# Format
cargo fmt --all

# Lint
cargo clippy --workspace --all-targets -- -D warnings

# Run all tests
cargo test --workspace

# Run the TUI application in development
cargo run -p localchat-tui

# Start the web application in development
cargo run -p localchat-web

# Build release binaries
cargo build --release --workspace

# Serve documentation locally
zola serve --root docs

# Build documentation site
zola build --root docs
```

If commands are not yet configured, create them rather than inventing incompatible alternatives.

## Testing

Write tests for behavior that must remain correct across applications:

- Display-name generation format, randomness, validation, and sanitization
- Display-name changes and consistent propagation across connected clients
- Duplicate display-name handling and participant-ID disambiguation
- Session creation, joining, PIN validation, and expiry
- Participant join/leave and presence updates
- Chat ordering, message limits, and disconnect handling
- Tic-tac-toe move validation, turn enforcement, wins, and draws
- Protocol serialization round trips
- Rate limits and rejection of malformed or unauthorized actions
- File-transfer consent, size limits, and hash verification
- TUI layout behavior at narrow and wide terminal sizes
- Web client rendering and interaction against the same protocol events
- Correct distinction between local network sessions and hosted web sessions
- File-transfer request, acceptance, rejection, cancellation, expiration, and completion
- Upload-token binding, expiration, single-use enforcement, and participant authorization
- File-size limits, upload timeouts, and hash mismatch rejection
- Temporary-file cleanup after completion, failure, rejection, expiration, and session close
- Prevention of access to another participant’s transfer state, upload token, or temporary file

Use unit tests for `skeleton-core` and integration tests for both applications. Prefer deterministic tests over tests dependent on real LAN discovery or timing.

## Implementation order

Build in this order:

1. Initialize the Rust monorepo and shared foundation crates
2. Define protocol types, errors, identity/display names, session state, and tic-tac-toe rules
3. Implement display-name generation, validation, and sanitization with tests
4. Implement an in-memory session manager with tests
5. Build the shared Rocket/WebSocket server components
6. Build `apps/localchat-tui`
7. Build `apps/localchat-web`
8. Add PIN-based private sessions
9. Add LAN discovery to the TUI application
10. Add tic-tac-toe
11. Add file transfer with consent and verification
12. Build the Zola documentation site and keep it synchronized with the implementation
13. Add Render deployment for `apps/localchat-web` only after the local-first MVP is stable

Do not begin file transfer or discovery until chat, sessions, identity, and both applications work reliably.

## Render deployment

Deploy only `apps/localchat-web` to Render as a public demo.

Do not deploy `apps/localchat-tui` to Render. The TUI application remains a locally run terminal application.

Use Render’s native Rust runtime. Do not use Docker unless a specific deployment requirement makes it necessary.

### Render service configuration

Set the web service’s root directory to the repository root:

```yaml
services:
  - type: web
    name: localchat-web
    runtime: rust
    rootDir: .
    buildCommand: cargo build --release -p localchat-web && zola build --root docs --output-dir apps/localchat-web/public/docs
    startCommand: cargo run --release -p localchat-web
    buildFilter:
      paths:
        - apps/localchat-web/**
        - crates/**
        - docs/**
        - Cargo.toml
        - Cargo.lock
        - render.yaml
    envVars:
      - key: LOCALCHAT_ENV
        value: demo
      - key: LOCALCHAT_BIND_ADDR
        value: 0.0.0.0
      - key: RUST_LOG
        value: info
```

Do not set `rootDir` to `apps/localchat-web` while that application depends on shared crates in `crates/`. The web service must be able to build its workspace dependencies.

### Render requirements

- Read the HTTP port from `PORT`
- Bind to `0.0.0.0` in hosted mode
- Support WebSocket connections over the public HTTPS URL
- Provide a `/healthz` endpoint
- Use in-memory hosted web sessions only
- Disable LAN discovery in hosted mode
- Apply strict rate limits, participant limits, message limits, upload limits, and display-name change limits.
- Remove all session state when the process restarts or a session ends

### Render public demo limitations

The Render public demo must not:

- Connect to a LocalChat TUI session
- Discover devices on a user’s LAN
- Relay messages between a hosted web session and a local network session
- Store chat messages, participant data, game state, or uploaded files persistently
- Allow unrestricted public session creation or file uploads
- Present itself as a private, end-to-end encrypted, or peer-to-peer service

## Configuration model

Use the same application code for both environments, with deployment-specific
configuration.

| Variable | Purpose | TUI default | Web default | Render public demo expectation |
|---|---|---|---|---|
| `PORT` | HTTP listener port | `8787` | `8787` | Provided by Render |
| `LOCALCHAT_ENV` | Deployment environment | `local` | `local` | `demo` |
| `LOCALCHAT_BIND_ADDR` | HTTP listener address | LAN address or `127.0.0.1` | LAN address or `127.0.0.1` | `0.0.0.0` |
| `LOCALCHAT_PUBLIC_URL` | Public externally reachable base URL | Unset | Unset | Render URL or custom domain |
| `LOCALCHAT_DISCOVERY_ENABLED` | LAN discovery availability | `true` where supported | `false` | `false` |
| `LOCALCHAT_PUBLIC_SESSIONS_ENABLED` | Whether anyone may create hosted web sessions | Not applicable | `false` | Explicitly configured |
| `LOCALCHAT_MAX_PARTICIPANTS` | Participant cap per session | Small local limit | Small local limit | Small hosted limit |
| `LOCALCHAT_MAX_MESSAGE_BYTES` | Chat message size cap | Small local limit | Small local limit | Small hosted limit |
| `LOCALCHAT_MAX_UPLOAD_BYTES` | File upload size cap | Small local limit | Small local limit | Small hosted limit or disabled |
| `LOCALCHAT_MAX_NAME_CHANGES` | Display-name change rate limit | Small local limit | Small local limit | Small hosted limit |
| `RUST_LOG` | Logging filter | `info` | `info` | `info` or `warn` |

In hosted mode, disable LAN discovery by default. Public session creation should be opt-in, rate-limited, and explicitly configured.

## Browser URL handling

The LocalChat Web browser client must derive API and WebSocket URLs from the page origin by default.

LocalChat Web can be run locally for development, but its production deployment is the Render-hosted public demo. A locally running LocalChat Web server is still a separate session realm from a LocalChat TUI server.

```javascript
const httpBase = window.location.origin;
const wsBase = httpBase.replace(/^http/, "ws");
const websocketUrl = `${wsBase}/api/sessions/${sessionId}/events`;
```

This makes the same frontend work at:

- `http://127.0.0.1:8787` for local development.
- `http://192.168.1.42:8787` when another device on the same LAN opens the local web client.
- `https://localchat-web.onrender.com` for the Render-hosted public demo.

*`https://localchat-web.onrender.com` is a placeholder for the actual Render service URL at the moment.*

Do not hard-code `localhost`, `127.0.0.1`, a fixed port, or a fixed Render URL.

A custom domain is optional and should not be part of the initial deployment. If added later, it must be configured through Render’s custom-domain settings and DNS provider.

## LocalSend attribution and declaration

LocalChat is inspired by LocalSend, an open-source cross-platform file-sharing application. LocalChat is not a reproduction, fork, or complete reimplementation of LocalSend. However, any use of LocalSend source code, protocol specifications, documentation, examples, diagrams, naming, or other copyrighted material must be clearly declared and properly attributed.

LocalSend is licensed under the Apache License, Version 2.0. Respect its license, copyright notices, attribution notices, and the work of its original developer and contributors.

### `DECLARATION.md` requirement

Maintain two declaration files:

```text
/DECLARATION.md
/docs/DECLARATION.md
```

Both files must be kept synchronized in substance. The root file is the authoritative project-level declaration; the documentation copy must present the same information in a user- and contributor-facing form.

Each `DECLARATION.md` must state:

1. That LocalChat is inspired by LocalSend.
2. That LocalChat is an independent project and is not affiliated with, endorsed by, or an official product of the LocalSend project or its maintainers.
3. Which LocalSend materials, if any, were referenced, adapted, or copied.
4. The exact source repository, commit, tag, release, or documentation version used.
5. The license under which each referenced LocalSend asset was obtained.
6. The nature and scope of any adaptation or modification.
7. Any retained copyright, license, attribution, or trademark notices.
8. Any LocalSend code that was copied directly, including its original file path and license header.
9. Any LocalSend protocol concepts, message formats, documentation wording, diagrams, or examples that were adapted.
10. A clear statement when no LocalSend code or copyrighted material was copied.

### Required declaration format

Use this structure in both declaration files:

```markdown
# LocalSend Declaration

LocalChat is inspired by LocalSend, an open-source cross-platform file-sharing application.

LocalChat is an independent project. It is not affiliated with, endorsed by, or an official product of LocalSend or its maintainers.

## Inspiration

Describe the ideas or user experience inspired by LocalSend. Do not imply that LocalSend endorses, contributes to, or is responsible for LocalChat.

Example:

- LocalChat’s local-network file-sharing concept is inspired by LocalSend.
- LocalChat uses its own protocol, server, clients, user interface, and implementation.

## Referenced LocalSend materials

| Material | Source | Version / commit | License | How it is used | Changes or adaptations |
|---|---|---|---|---|---|
| Example: LocalSend protocol documentation | [https://github.com/localsend/protocol](https://github.com/localsend/protocol) | Commit SHA or release | Apache-2.0 | Reviewed for discovery and transfer design context | No text copied; concepts independently implemented |
| Example: LocalSend source file | [https://github.com/localsend/localsend/blob/main/path/to/file](https://github.com/localsend/localsend/blob/main/path/to/file) | Commit SHA | Apache-2.0 | Copied/adapted function or module | Describe exact changes |

If no LocalSend material has been copied, adapted, or directly referenced, state:

> No LocalSend source code, documentation text, protocol text, diagrams, or other copyrighted material has been copied, adapted, or directly referenced in this project. LocalChat is inspired by LocalSend’s general concept only.

## Copied or adapted code

For every copied or adapted LocalSend file, record:

- Original repository URL
- Original file path
- Original license and copyright notice
- Exact commit, tag, or release used
- Destination path in LocalChat
- Whether the code was copied verbatim, minimally adapted, or substantially rewritten
- A description of every modification
- The reason for reuse
- The license compatibility decision

Do not copy LocalSend code without recording it here.

## Protocol and documentation references

Record any LocalSend protocol concepts, REST endpoint designs, message schemas, documentation wording, diagrams, examples, or technical approaches that influenced LocalChat.

Distinguish clearly between:

- **Inspiration:** a general idea or user experience, with no copied expression.
- **Reference:** a specification or document was consulted.
- **Adaptation:** an idea, structure, wording, diagram, or example was modified.
- **Copy:** copyrighted material was reproduced, with or without changes.

## License compliance

LocalChat must comply with the Apache License, Version 2.0 for any LocalSend material it distributes, adapts, or builds upon.

Requirements:

- Retain copyright, patent, trademark, and attribution notices from LocalSend source material
- Include a readable copy of applicable LocalSend attribution notices in a `NOTICE` file, source distribution, or another location permitted by Apache-2.0
- State significant changes made to LocalSend files
- Do not use LocalSend trademarks, logos, names, or branding in a way that implies endorsement or affiliation
- Do not present LocalChat as LocalSend, a LocalSend fork, or an official LocalSend client unless it legally and factually is one
- Review this declaration whenever new LocalSend material is referenced or incorporated

The Apache License, Version 2.0 defines derivative works and requires retention of copyright, patent, trademark, and attribution notices; if the original work includes a `NOTICE` file, its applicable attribution notices must remain readable in a permitted distribution location.

## Review procedure

Before merging a change that uses LocalSend material:

1. Identify the exact LocalSend source and license
2. Record the source, version, destination, and modifications in both declaration files
3. Add or preserve required license headers and attribution notices
4. Update `NOTICE` if applicable
5. Run documentation and license-compliance review
6. Confirm that the declaration accurately describes the change

If an agent cannot determine whether material is copied, adapted, or merely inspired, it must ask the maintainer before proceeding.
```

## Definition of done

Consider a task complete only when:

- The implementation follows the repository and crate boundaries
- Shared logic remains in `crates/`
- LocalChat TUI and LocalChat Web remain separate session realms
- Protocol, validation, identity, and game behavior have appropriate tests
- `cargo fmt --all` passes
- `cargo clippy --workspace --all-targets -- -D warnings` passes
- `cargo test --workspace` passes
- Documentation is updated for any user-facing, protocol, setup, or deployment change
- No unimplemented feature is documented as available
- No LocalSend material is copied or adapted without updating both `DECLARATION.md` files

## Agent boundaries

### Always

- Preserve the separation between LocalChat TUI and LocalChat Web
- Put shared logic in `crates/`
- Make the server authoritative for session and game state
- Generate and validate display names in `skeleton-core`
- Treat display names as public, non-authenticating labels
- Use stable participant IDs for identity, authorization, game turns, and message ownership
- Add or update tests for protocol, validation, identity, and game behavior
- Keep the TUI and web UI consistent in terminology, features, and information hierarchy
- Use “local network session” and “hosted web session” consistently
- Clearly state that hosted web sessions are isolated from local network sessions
- Keep documentation synchronized with implemented behavior
- Consult MCP-accessible documentation before implementing unfamiliar APIs
- Run formatting, clippy, and tests before declaring work complete
- Maintain `/DECLARATION.md` and `/docs/DECLARATION.md`
- Update both declaration files whenever LocalSend material is referenced, adapted, or copied
- Preserve LocalSend copyright, license, and attribution notices where required
- Use precise language: distinguish inspiration, reference, adaptation, and copying
- Ask before incorporating LocalSend source code, protocol text, documentation, or assets

### Ask first

- Adding a new external crate or major dependency
- Changing the WebSocket protocol or JSON event schema
- Adding persistence, encryption, authentication, or cloud functionality
- Adding a new game
- Changing the default network bind address or port
- Introducing a frontend framework or build tooling
- Changing the documentation structure or adding a new documentation generator
- Changing the application isolation model or adding cross-server session routing
- Creating or changing `render.yaml`
- Adding Docker, a custom domain, or another Render service (state why it's necessary)
- Enabling public session creation, public discovery, or public file uploads
- Deploying to a live Render service
- Copying or adapting any LocalSend source file
- Reproducing LocalSend protocol documentation, diagrams, examples, or wording
- Using LocalSend branding, logos, names, or trademarks
- Changing the project license or adding third-party code

### Never

- Persist private chat content or files by default
- Send telemetry, crash reports, or analytics
- Make LAN discovery enabled without clear user consent
- Implement security-sensitive behavior only in one application
- Duplicate session, game, protocol, or identity logic across applications
- Add internet-facing server exposure by default
- Use a crate, API, or configuration option without checking its documentation
- Use ambiguous labels such as “local session,” “cloud session,” or “remote session” without defining the hosting context
- Imply that a hosted web session can discover, access, or relay to a local network session
- Use display names as authentication credentials, authorization decisions, or stable participant identities
- Trust client-supplied display names without validation, sanitization, and length limits
- Use device names, email addresses, or hardware identifiers as default display names
- Deploy `apps/localchat-tui` to Render
- Set the Render web service `rootDir` to `apps/localchat-web` while it depends on shared workspace crates
- Bridge a hosted web session to a local TUI session
- Add Docker unless there is a specific, documented need
- Copy LocalSend code without recording it in both declaration files
- Remove or obscure LocalSend copyright, license, or attribution notices
- Claim affiliation with, endorsement by, or official status within LocalSend
- Present LocalChat as a LocalSend fork or official LocalSend client unless it factually is one.
- Assume that inspiration alone creates a legal obligation to copy license text; do not copy copyrighted expression without proper attribution and license compliance.