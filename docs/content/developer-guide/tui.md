+++
title = "LocalChat TUI internals"
description = "How the terminal version is built with Ratatui: crates, modules, event loop, and how to build, run and extend it."
weight = 9
+++

LocalChat TUI is the terminal version of LocalChat. It draws with [Ratatui](https://ratatui.rs/) and reads keys with crossterm, and it hosts local network sessions from an embedded server. This page is for contributors. For using the app, see the [LocalChat TUI user manual](@/user-manual/localchat-tui.md). For how the TUI fits with the rest of the workspace, see [Architecture](@/developer-guide/architecture.md).

## Crate and app layout

The TUI is split into one reusable crate and one binary, on top of two shared crates.

| Path | Role |
| --- | --- |
| `crates/skeleton-tui` | The interface: one pure model, reducers, key map, layout, widgets, and offline help. Depends on `skeleton-core` and `ratatui`. No networking, no terminal setup, no product copy. |
| `apps/localchat-tui` | The binary `localchat-tui`. Starts the terminal, runs the event loop, hosts the embedded server, and talks to a server over WebSocket. |
| `crates/skeleton-core` | Protocol events and codec, display names, session rules. The TUI sends commands and renders the events that come back. |
| `crates/skeleton-server` | The Rocket server that `localchat-tui` embeds when you create a session, plus configuration and the Nearby sessions (mDNS) adapter. |

`skeleton-tui` never opens a socket or touches the terminal, so almost all of it is tested without a terminal. `localchat-tui` has no dependency on `localchat-web` or `skeleton-web`.

Ratatui is pinned in the workspace `Cargo.toml` with the `crossterm_0_29` feature. Ratatui re-exports crossterm, and `skeleton-tui` re-exports it again as `skeleton_tui::crossterm`, so input types always match the backend.

## Build and run

From the repository root:

```sh
cargo run -p localchat-tui                 # debug build, start the app
cargo run -p localchat-tui -- --help       # every command and option
cargo build --release -p localchat-tui     # target/release/localchat-tui
cargo test -p skeleton-tui -p localchat-tui
```

Run it in a real terminal, because the app switches to the alternate screen and raw mode. The smallest supported terminal is 40 columns by 12 rows; below that the app shows a "too small" screen. The command line is `localchat-tui [--bind IP] [--port PORT] [--utc-offset OFFSET] [create | join HOST]`, defined with Clap in `apps/localchat-tui/src/cli.rs`. See [Development setup](@/developer-guide/development-setup.md#run-localchat-tui) for a two-terminal session on one machine.

Apart from received files that the user saves, the only data written to disk is the confirmed display name, in the user's settings folder: `%APPDATA%\localchat\tui\display-name` on Windows, otherwise `$XDG_CONFIG_HOME/localchat/tui/display-name` or `~/.config/localchat/tui/display-name`.

## How it runs

`main` reads the command line, validates the `LOCALCHAT_*` configuration and picks the first display name. Only then does it start a Tokio runtime and call `app::run`, so startup errors print before the terminal changes.

`app::run` is a single loop:

1. Draw one frame with `skeleton_tui::render(frame, app.model())`.
2. Wait in `tokio::select!` for terminal input, a network message, a reconnect timer, or a Nearby sessions refresh.
3. Hand the event to the `App`. It updates `TuiModel`, which returns `TuiEffect` values, and the `App` performs each one (connect, send a command, start or stop the server, save the name, quit).

```text
terminal thread --> InputEvent --+
net task -------->  NetMessage --+--> App --> TuiModel (pure) --> TuiEffect --> App does the I/O
timers ----------------------------+          |
                                              +--> render(frame, &model)
```

The model is the only place interface state lives, and it never authorizes anything. Commands go to the server, and only server events change presence, chat, or game state. See [Inside `skeleton-tui`](@/developer-guide/architecture.md#inside-skeleton-tui) and [Inside `localchat-tui`](@/developer-guide/architecture.md#inside-localchat-tui) for the full rules and data flow.

## Key modules in `skeleton-tui`

| Module | Role |
| --- | --- |
| `model` | `TuiModel`, `TuiConfig`, `Screen`, `Focus` and `Modal`: all interface state. |
| `action` | `TuiAction` (what the user did) and `TuiEffect` (what the app must do). |
| `keymap` | `map_key`: crossterm key event to `TuiAction`, as a pure function of the model and the key. |
| `shortcuts` | One catalog of shortcuts that the action bar, help, and key map all follow. |
| `reducer`, `events` | Reduce user actions, and server events and connection reports. |
| `layout` | `LayoutPolicy`: pure functions of the frame area. Participants sit beside Chat on wide terminals and fold away on narrow ones. |
| `render`, `widgets/` | Draw the model. Widgets only read it: header, chat, participants, input, status line, action bar, dialogs, help overlay, Tic-tac-toe board, and the screens before a session. |
| `chat`, `roster`, `session`, `game`, `nearby` | The client's copy of canonical chat, participants, session, Tic-tac-toe, and Nearby sessions state. |
| `onboarding`, `join`, `editor` | The display-name screen, the Join session form, and single-line text editing on UTF-8 boundaries. |
| `help`, `features` | Offline help, and the gates that mark Tic-tac-toe, Nearby sessions and file transfer as available or not. |
| `text`, `theme` | Sanitizing and wrapping peer text, and styles. Every color or symbol also has a text label, so the UI reads in monochrome terminals. |

## Key modules in `localchat-tui`

| Module | Role |
| --- | --- |
| `main`, `cli` | Startup, Clap commands and options, configuration overrides. |
| `app` | `App`, the event loop, and the handler for every `TuiEffect`. |
| `terminal` | Raw mode and the alternate screen, restored on drop and on panic. `InputThread` reads crossterm events on its own thread because crossterm's reader blocks. |
| `host` | `EmbeddedServer`: starts and stops the `skeleton-server` instance for Create session. |
| `net`, `link`, `endpoint` | The WebSocket client, protocol envelopes with request IDs and the reconnect credential, and host address parsing. |
| `nearby` | Wraps the LAN discovery adapter for Nearby sessions. |
| `app/files`, `app/files_view`, `http`, `save` | File transfer: the Files view (<kbd>Ctrl</kbd>+<kbd>F</kbd>), the upload and download client, and saving without overwriting. Off unless the server enables it; see [Sending files](@/user-manual/localchat-tui.md#sending-files). |
| `storage`, `branding` | The saved display name, and the product title, welcome copy and logo in `apps/localchat-tui/assets/`. |

## Change the TUI

A new interface feature usually touches these places, in this order:

1. Add a `TuiAction` (and a `TuiEffect` if it needs I/O) in `action.rs`.
2. Bind a key in `keymap.rs` and add the shortcut to `shortcuts.rs`, so the action bar and help list it.
3. Handle the action in `reducer.rs`, and any new server event in `events.rs`.
4. Draw it in a widget under `widgets/`, and keep the layout a pure function of the frame area.
5. If it needs I/O, perform the effect in `app.rs`.
6. Gate it in `features.rs` if it should stay off until the application turns it on.

Peer text such as chat messages and display names is untrusted. Pass it through `text::terminal_safe` before drawing it.

## Tests

Model, reducer, key map, and layout tests run in `skeleton-tui` with no terminal. Rendering tests draw into Ratatui's `TestBackend` and read the buffer. `localchat-tui` tests cover the command line, configuration overrides, name storage, host addresses, envelopes, effect handling, and Nearby sessions, and the app tests use an in-memory discovery adapter, so no test needs a LAN. See [Testing](@/developer-guide/testing.md).
