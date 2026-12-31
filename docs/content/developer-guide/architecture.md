+++
title = "Architecture"
weight = 1
+++

## Layout

| Path | Role | State |
| --- | --- | --- |
| `crates/skeleton-core` | Protocol, identity, sessions, chat, games, rate limits, transfer rules. No Rocket, Ratatui or browser types. | Built |
| `crates/skeleton-server` | Rocket application builder, `/healthz`, WebSocket routes, in-memory session registry, validated environment configuration, expiry and shutdown supervisor, redacted diagnostics, and the LAN discovery abstraction (see below). | Built |
| `crates/skeleton-tui` | Shared Ratatui model, key map, reducers, layout, and widgets. No networking or product branding. | Built |
| `crates/skeleton-web` | Shared browser shell: semantic HTML renderer, hand-written ES modules, origin-derived endpoints, responsive layout rule. No Rocket, theme values, or product branding. | Built |
| `apps/localchat-tui` | Terminal app for local network sessions (depends on core, server, tui) | Built: display names, create, join, presence, chat, leave and end |
| `apps/localchat-web` | Browser app for hosted web sessions (depends on core, server, web) | Built: display names, create, join, presence, chat, leave and end |

The two apps do not depend on each other. Their session realms stay separate. For a guide to the terminal version, see [LocalChat TUI internals](@/developer-guide/tui.md).

## Inside `skeleton-core`

Modules: `authority` (command dispatcher, session store trait, in-memory store), `capability`, `clock`, `error`, `game` (tic-tac-toe), `identifier`, `identity`, `protocol`, `random`, `rate_limit`, `realm`, `secret` (PIN, reconnect credential and upload token wrappers that hide their value), `session`, `transfer`.

Clock and random source are injected, so tests are deterministic.

## LAN discovery abstraction in `skeleton-server`

The `discovery` module defines the `LanDiscovery` trait (`start`, `stop`, `status`, `advertise`, `browse`) and three adapters. `NoopLanDiscovery` is the default: it is always off and answers `start`, `advertise`, and `browse` with `FEATURE_UNAVAILABLE`. `InMemoryLanDiscovery` runs on a shared `InMemoryNetwork` for tests, with no sockets or multicast. Every adapter starts off, refuses work until `start`, and withdraws its advertisements on `stop`. `MdnsLanDiscovery` (`discovery/mdns.rs`) is the network adapter, described below.

### mDNS adapter

`MdnsLanDiscovery` uses the `mdns-sd` and `if-addrs` crates, which only `skeleton-server` depends on; LocalChat Web does not depend on them, and a test checks its manifest.

- **Interface.** `select_lan_interface` is a pure function over the interface list. It picks the first IPv4 interface that is not loopback or link-local and whose address and netmask form a valid `LocalSubnet`. `current_lan_interface` applies it to the interfaces that are up. With no such interface, the adapter is not built.
- **Lifecycle.** `new` opens no socket. `start` creates the daemon, disables every interface and then enables only the selected one, so loopback is never used, and starts browsing `_localchat._tcp.local.`. A dedicated thread, not a Tokio worker, drains the daemon's blocking event channel. `stop` unregisters every advertisement, stops browsing, shuts the daemon down, and joins that thread. Dropping the adapter does the same.
- **Advertising.** `service_info` names the instance after the record's `dis_` identifier and the mDNS host name `dis-<hex>.local.` after the same identifier, never the device hostname, user account, or hardware identifiers. TXT properties are only `version`, `realm=local_network`, `session_label`, and `requires_host_approval`. Record TTLs are 30 seconds, so a host that disappears without a goodbye drops out quickly. A refresh with unchanged content does not re-register.
- **Browsing.** `translate` turns a resolved service into a `DiscoveryRecord` with no daemon, socket, or clock access. It rejects TXT data with more than 8 properties, keys over 32 bytes, or values over 64 bytes; a missing or unknown `version`; any realm other than `local_network`; a label that fails `SanitizedLabel::parse`; a malformed approval flag; and an address outside the current `LocalSubnet`. Accepted records expire `MAX_RECORD_LIFETIME` after translation. The adapter keeps at most `MAX_BROWSE_RESULTS` services, removes services the daemon reports as gone, gives each listed record a fresh 30-second expiry at browse time, and passes the list through `DiscoveryFilter`.
- **Logging.** The adapter reports only `discovery.started`, `discovery.stopped`, `discovery.failed`, and `discovery.discarded` through the diagnostics module, with no addresses, labels, names, or daemon error text.
- **Errors.** A daemon or thread failure returns `DiscoveryError::Unavailable`, which the app shows as `FEATURE_UNAVAILABLE`.
- **Tests.** Interface selection, the TXT encode-then-translate round trip, and each translation rejection are unit tests. No test uses real multicast.

A `DiscoveryRecord` holds a `dis_` identifier, a realm, the host's endpoint, a label that passes display-name validation, a host-approval flag, and an expiry time. It has no PIN, participant list, messages, or hosted endpoint. `DiscoveryFilter` keeps a record only if it is a local network session record, requires host approval, names a usable endpoint inside the current `LocalSubnet`, has not expired by the injected clock, and expires within 30 seconds. A browse returns at most 64 records.

`require_lan_discovery(realm, capabilities)` returns `FEATURE_UNAVAILABLE` for hosted web sessions and whenever `LOCALCHAT_DISCOVERY_ENABLED` is off, and `lan_discovery_for` hands those contexts the no-op adapter.

## Nearby sessions in LocalChat TUI

`apps/localchat-tui/src/nearby.rs` wraps a `LanDiscovery` adapter in `Nearby`. `AppSettings::nearby` takes a `NearbySettings` with the adapter, this device's address on the current LAN, the `LocalSubnet`, and a clock. The app offers Nearby sessions only when an adapter is supplied, `LOCALCHAT_DISCOVERY_ENABLED=true`, and the address is inside the subnet; otherwise the feature stays "not available in this version". `main.rs` supplies `MdnsLanDiscovery` with the interface address, its `LocalSubnet`, and the system clock when `LOCALCHAT_DISCOVERY_ENABLED=true` and `current_lan_interface` finds an interface; otherwise it passes `nearby: None`. The app tests use `InMemoryLanDiscovery`.

When the feature is available:

- <kbd>N</kbd> on the start screen opens the Nearby sessions screen (`Screen::Nearby`). Opening it does not start discovery. <kbd>O</kbd> there, or <kbd>Ctrl</kbd>+<kbd>N</kbd> in a session, emits `TuiEffect::SetNearbySessions`; the app calls `start` or `stop` and reports the result with `TuiModel::set_discovery`. The screen and the Participants pane show `Nearby sessions: on` or `off`.
- While on, a session this device hosts is advertised with the host's display name as the label, refreshed every 5 seconds with a 15-second lifetime, and withdrawn when the server stops or discovery is turned off. A server bound to loopback is not advertised, because only this device could join it; the status line says so.
- <kbd>R</kbd> and the 5-second refresh browse the adapter. The app checks every record again with `DiscoveryFilter`, drops its own advertisement, and passes `NearbySession` entries to `TuiModel::set_nearby_sessions`. `NearbyList` in `skeleton-tui` also drops entries that are not local network sessions, keeps one entry per host address, holds at most 64, and is cleared when discovery turns off.
- <kbd>Enter</kbd> on an entry opens the Join session form with the host address filled in and the PIN focused. The join then follows the normal flow: `session.join` with the PIN, and the host approves or rejects the request.

## Inside `skeleton-tui`

`TuiModel` holds all terminal state: the display-name screen, Join session form, connection state, the session's canonical presence, bounded chat history with a scroll anchor, the message field, Tic-tac-toe view state, and the status line. `keymap::map_key` turns crossterm key events into `TuiAction` values. The model reduces actions, server events, and connection reports, and returns `TuiEffect` values. The application performs those effects: networking, the local server, secure random names, and saving the display name. `render` draws the model; the layout depends only on the frame size.

The model never authorizes anything. Commands go to the server, and only server events change presence, chat, or game state. Nearby sessions and file transfer keep their shortcuts but show a "not available in this version" notice until the application turns them on; LocalChat TUI turns Tic-tac-toe and file transfer on, and turns Nearby sessions on only when it has a discovery adapter (see above). File transfer also needs the server to advertise it in the session snapshot.

## Inside `skeleton-web`

`render_shell(&ShellOptions)` returns one HTML page. It has the display-name screen, the Create session and Join session screen, a waiting screen, and the session screen: header, Chat (`role="log"`), Participants and Server, a Tic-tac-toe panel, the composer, and the Session actions bar. It also has a `role="status"` region and a `role="alert"` region. The application supplies the product name, context labels, an optional notice, server details, icons, the stylesheet path, and the WebSocket route paths. Every application URL must be root-relative. Configuration reaches the browser as `data-*` attributes on `#localchat`, including Core's safe error messages, so the browser repeats no Core copy.

`SHELL_MODULES` embeds the browser modules from `crates/skeleton-web/static/`. They are plain ES modules with no package manager, bundler, or build step. The application serves all of them under one base path.

| Module | Role |
| --- | --- |
| `shell.js` | `mountShell(root, hooks)`: wires controls, owns the WebSocket, performs reducer effects, moves focus on screen changes, reconnects after 1, 2, 4, 8, and 16 seconds with `session.reconnect`. Hooks: `generateName`, `validateName`, `loadName`, `saveName`. |
| `transfers.js` | Authorized same-origin `POST` for file upload and download, with progress. The token or credential travels only in the `Authorization` header. |
| `start.js` | Default entry that mounts the shell with no hooks. |
| `reducer.js` | Pure `reduce(state, input)` returning `{ state, effects }`. Handles every server event in the catalog, including file transfer events. A payload that does not match the protocol leaves state unchanged and shows the malformed-message error. |
| `render.js` | Updates the DOM by key with `textContent` only, so focus and scroll position survive updates. |
| `viewport.js` | Keeps following new messages at the bottom, or keeps the first visible message in place after the user scrolls up. |
| `protocol.js` | Command envelopes with a `req_` request ID from `crypto.getRandomValues`. |
| `connection.js` | One WebSocket carrying JSON text frames. |
| `endpoints.js` | HTTP base is `window.location.origin`; WebSocket base maps `http` to `ws` and `https` to `wss`. |

A chat draft is cleared only when the server answers its `request_id` with `chat.sent`; a typed error keeps the text. A `system.error` shows the safe message, the retry delay when `retry_after_ms` is present, and the code, for example `It is not your turn. (NOT_YOUR_TURN)`; an unrecognized code shows only the fixed fallback text. Tic-tac-toe and Files stay in the action bar with `aria-disabled="true"` and announce why while the application has not set them `Available` in `WebFeatures`. Below 768 CSS pixels (`WIDE_LAYOUT_MIN_WIDTH_PX`) Participants collapse behind a `Participants` disclosure button.

Tic-tac-toe in the shell: each other participant gets an **Invite** button (`game.invite`), hidden while the local participant plays an active game or waits on an invitation it sent. The reducer keeps only invitations and games that involve the local participant, and a `game.state` or `game.finished` for its two players drops their invitations, as the TUI view does. The Tic-tac-toe panel lists invitations with **Accept** (`game.accept`) and **Decline** (`game.decline`), and the shell opens the panel for a new incoming invitation or a new game. Board cells are buttons named by row, column, mark, and winning line. They are `aria-disabled` only when the game is concluded or the local participant is not a player; turn and occupancy are left to the server, which answers with a typed error. While the panel is open, the session element carries `data-game-open`, and below 768 pixels the application stylesheet shortens the Chat log so Chat history stays in its own region above the board.

`StylingPath` picks the framework tags placed before the application stylesheet: daisyUI 5 and the Tailwind CSS 4 browser runtime from jsDelivr (default), Tailwind only, or none. Layout, `[hidden]`, focus outlines, and the visually hidden label class live in the application stylesheet, so they do not depend on the CDN.

## Inside `localchat-tui`

The app composes the three shared crates for `Realm::LocalNetwork` only. It has no dependency on `localchat-web` or `skeleton-web` and uses only its own assets.

| Module | Role |
| --- | --- |
| `main` | Parses the command line, validates the server configuration, picks the first display name, and starts the Tokio runtime. Errors print before the terminal changes. |
| `cli` | Clap commands `create` and `join HOST`, and `--bind`, `--port`, `--utc-offset`. `--bind` and `--port` override `LOCALCHAT_BIND_ADDR` and `PORT`. The PIN is never an argument. |
| `branding` | Title, welcome copy, and the minimalist ASCII logo from `apps/localchat-tui/assets/`, trimmed to its drawing. |
| `storage` | Saves and loads the confirmed display name, the only data the app keeps between runs by itself. |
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

## Inside `localchat-web`

The app composes the three shared crates for `Realm::HostedWeb` only. It has no dependency on `localchat-tui` or `skeleton-tui` and uses only its own assets. `web::build` refuses a configuration for another realm.

| Module | Role |
| --- | --- |
| `main` | Validates the `LOCALCHAT_*` configuration, builds the app, and launches Rocket. Errors print to standard error. |
| `branding` | Product copy: `LocalChat Web`, `Hosted web session`, `Public demo`, the isolation notice, and the Server details. Builds `ShellOptions`, taking the name and chat limits from the server's Core policies. |
| `assets` | Embedded files and the `StaticFile` responder with `X-Content-Type-Options: nosniff`, `Referrer-Policy: no-referrer`, and, for the page, a Content Security Policy. |
| `web` | Builds the shared `skeleton-server` app and mounts the routes below. |

| Route | Serves |
| --- | --- |
| `GET /` | The shell, rendered once at startup |
| `GET /style.css` | `apps/localchat-web/style.css` |
| `GET /assets/shell/<module>` | The `skeleton-web` modules |
| `GET /assets/app/app.js` | `apps/localchat-web/static/app.js`, the entry module |
| `GET /assets/app/names.js` | Core's curated adjective and animal lists, rendered once at startup |
| `GET /favicon.ico`, `/favicon-{16,32,64,96,128}.svg`, `/apple-touch-icon.png` | The existing icons in `apps/localchat-web/assets/` |

`/healthz` and the WebSocket routes come from `skeleton-server`. No discovery route is mounted, and the configuration rejects `LOCALCHAT_DISCOVERY_ENABLED=true` for hosted web sessions. A discovery event sent over the WebSocket is not a supported event, so the server answers `FEATURE_UNAVAILABLE`.

`app.js` mounts the shell with four hooks. `generateName` draws `<adjective>-<animal>-<NN>` in the browser with `crypto.getRandomValues`, using the words from `names.js` and the same per-byte rejection sampling as Core's `generate_display_name`. `validateName` checks the length and the `a-z`, `0-9`, `-` rule for an early hint; the server validates every name again with Core. `loadName` and `saveName` keep the confirmed name in `localStorage` under `localchat-web.display-name`.

The generation step is a JavaScript port, not Core's Rust code, because running Core in the browser would need a WebAssembly build, which needs approval. Only the sampling is ported; the word lists come from Core at run time.

The Content Security Policy allows scripts and styles from the page origin and only the exact pinned jsDelivr files the shell links (daisyUI 5.8.3 and the Tailwind CSS 4.3.5 browser runtime), each loaded with a `sha384` Subresource Integrity hash and `crossorigin="anonymous"`, inline styles (the Tailwind browser runtime writes `<style>` elements), images from the origin and `data:` URLs (daisyUI's noise texture), and connections only to the page origin.

## Rules

The server is the authority for sessions and games. Shared logic stays in `crates/`. Third-party crates used so far: `serde`, `serde_json`, `subtle`, `thiserror` (core); `getrandom`, `rocket`, `rocket_ws`, `tokio`, `tokio-util`, `tracing`, `mdns-sd`, `if-addrs` (server); `ratatui`, with its re-exported `crossterm` backend (TUI); `thiserror` (web); `clap`, `tokio-tungstenite`, and `futures-util`, plus the workspace's `ratatui`, `rocket`, `tokio`, and `thiserror` (LocalChat TUI); the workspace's `rocket` and `thiserror` (LocalChat Web). `tokio-tungstenite` and `futures-util` are the versions `rocket_ws` already builds.
