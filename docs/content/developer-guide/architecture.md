+++
title = "Architecture"
+++

## Layout

| Path | Role | State |
| --- | --- | --- |
| `crates/skeleton-core` | Protocol, identity, sessions, chat, games, rate limits, transfer rules. No Rocket, Ratatui or browser types. | Built |
| `crates/skeleton-server` | Rocket application builder, `/healthz`, WebSocket routes, in-memory session registry, validated environment configuration, expiry and shutdown supervisor, redacted diagnostics. | Built |
| `crates/skeleton-tui` | Shared Ratatui model, key map, reducers, layout, and widgets. No networking or product branding. | Built |
| `crates/skeleton-web` | Shared web parts | Empty |
| `apps/localchat-tui` | Terminal app for local network sessions (depends on core, server, tui) | Built: display names, create, join, presence, chat, leave and end |
| `apps/localchat-web` | Browser app (depends on core, server, web) | Empty `main` |

The two apps do not depend on each other. Their session realms stay separate.

## Inside `skeleton-core`

Modules: `authority` (command dispatcher, session store trait, in-memory store), `capability`, `clock`, `error`, `game` (tic-tac-toe), `identifier`, `identity`, `protocol`, `random`, `rate_limit`, `realm`, `secret` (PIN, reconnect credential and upload token wrappers that hide their value), `session`, `transfer`.

Clock and random source are injected, so tests are deterministic.

## Inside `skeleton-tui`

`TuiModel` holds all terminal state: the display-name screen, Join session form, connection state, the session's canonical presence, bounded chat history with a scroll anchor, the message field, Tic-tac-toe view state, and the status line. `keymap::map_key` turns crossterm key events into `TuiAction` values. The model reduces actions, server events, and connection reports, and returns `TuiEffect` values. The application performs those effects: networking, the local server, secure random names, and saving the display name. `render` draws the model; the layout depends only on the frame size.

The model never authorizes anything. Commands go to the server, and only server events change presence, chat, or game state. Tic-tac-toe, Nearby sessions, and file transfer keep their shortcuts but show a "not available in this version" notice until the application turns them on.

## Inside `localchat-tui`

The app composes the three shared crates for `Realm::LocalNetwork` only. It has no dependency on `localchat-web` or `skeleton-web` and uses only its own assets.

| Module | Role |
| --- | --- |
| `main` | Parses the command line, validates the server configuration, picks the first display name, and starts the Tokio runtime. Errors print before the terminal changes. |
| `cli` | Clap commands `create` and `join HOST`, and `--bind`, `--port`, `--utc-offset`. `--bind` and `--port` override `LOCALCHAT_BIND_ADDR` and `PORT`. The PIN is never an argument. |
| `branding` | Title, welcome copy, and the minimalist ASCII logo from `apps/localchat-tui/assets/`, trimmed to its drawing. |
| `storage` | Saves and loads the confirmed display name, the only data kept between runs. |
| `terminal` | Raw mode and the alternate screen through `ratatui::try_init`, restored on drop and on panic; a thread that reads crossterm input. |
| `app` | The event loop and the handler for every `TuiEffect`. |
| `host` | Starts and stops the embedded `skeleton-server` for Create session. |
| `net` | One Tokio task per WebSocket connection (`tokio-tungstenite`), decoding server messages with the Core codec. |
| `link` | Wraps model commands in envelopes with a fresh `request_id` and the session the server issued; keeps the reconnect credential. |
| `endpoint` | Turns a typed host address into `ws://HOST:PORT/api/events`; rejects schemes, paths, and user information. |

Data flow:

```text
crossterm input ──> TuiModel ──> TuiEffect ──> App ──> link ──> net ──> WebSocket ──> host's server
                       ^                                                                  |
                       └──────────── decoded ServerEvent <──── net <──────────────────────┘
```

Create session starts the embedded server, then the app connects to it like any participant and sends `session.create`. The host's own client uses loopback when the server listens on `0.0.0.0` or `::`. Join session connects to the typed address and sends `session.join`. For the embedded server the app turns off Rocket's console log and its Ctrl+C and signal handling, because the terminal belongs to the interface; listener, limits, and shutdown still come from the shared configuration.

A connection that drops inside a session is retried after 1, 2, 4, 8, and 15 seconds with `session.reconnect` and the credential from `session.created` or `session.joined`. `INVALID_RECONNECT_STATE` during these attempts is retried too, because the server may not yet have noticed the old connection close. After the last attempt the model shows the connection as lost.

## Rules

The server is the authority for sessions and games. Shared logic stays in `crates/`. Third-party crates used so far: `serde`, `serde_json`, `subtle`, `thiserror` (core); `getrandom`, `rocket`, `rocket_ws`, `tokio`, `tokio-util`, `tracing` (server); `ratatui`, with its re-exported `crossterm` backend (TUI); `clap`, `tokio-tungstenite`, and `futures-util`, plus the workspace's `ratatui`, `rocket`, `tokio`, and `thiserror` (LocalChat TUI). `tokio-tungstenite` and `futures-util` are the versions `rocket_ws` already builds.
