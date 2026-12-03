+++
title = "LocalChat TUI"
weight = 3
+++

LocalChat TUI is a terminal app for local network sessions. The person who creates a session hosts it on their own device; others on the same network join it from their own LocalChat TUI. It does not connect to hosted web sessions.

## Start the app

From the repository root:

```sh
cargo run -p localchat-tui
```

A release build is at `target/release/localchat-tui` after `cargo build --release -p localchat-tui`.

| Command | What it does |
| --- | --- |
| `localchat-tui` | Opens the display-name screen, then the start screen. |
| `localchat-tui create` | Creates a local network session as soon as you confirm your display name. |
| `localchat-tui join HOST` | Opens Join session with the host address filled in, such as `join 192.168.1.20:8787`. You type the PIN in the app. |

| Option | Meaning |
| --- | --- |
| `--bind IP` | The address your local server listens on when you create a session. Default `127.0.0.1`, which only this device can reach. Use `0.0.0.0` or your LAN address so others can join. |
| `--port PORT` | The port your local server listens on. Default `8787`. |
| `--utc-offset OFFSET` | Show chat times at this offset from UTC, such as `+02:00` or `-05:30`. Times are in UTC by default. |
| `--help`, `--version` | Show help or the version. |

The PIN is never a command-line option, because command lines can show up in process lists and shell history.

## Display name

The first screen offers a random name such as `brave-otter-42`. Press **Enter** to use it, **R** for a new one, or **E** to edit it (**Enter** saves, **Esc** cancels). See [Display names](@/user-manual/display-names.md).

When the terminal is at least 48 columns wide and 57 rows tall, this screen also shows the LocalChat logo. Smaller terminals show the same screen without it.

## Start screen

| Key | Action |
| --- | --- |
| **C** | Create session |
| **J** | Join session |
| **N** | Nearby sessions (not available in this version) |
| **E** | Edit name |

See [Creating and joining](@/user-manual/creating-and-joining.md) for both flows.

## Session view

- The header shows `LocalChat TUI · Local network session`, the connection state, the host (`Host: you` when you host), the PIN (only the host sees it), and `Nearby sessions: off`.
- **Chat** shows messages in the order the server accepted them. See [Chatting](@/user-manual/chatting.md).
- **Participants** lists everyone in the session. The host is marked `host`, you are marked `(you)`, and someone whose connection dropped is marked `reconnecting` until they return or their grace period ends. The host also sees **Join requests**, each marked `waiting for approval`.
- Below are the message field, a status line for results and errors, and an action bar with the most common shortcuts.

When the terminal is narrower than 66 columns, Participants folds away. Press **Tab**, **F2**, or **Ctrl+P** to open it, and **Esc** to close it.

## Keyboard shortcuts

| Keys | Where | Action |
| --- | --- | --- |
| **F1**, or **?** when not typing | Everywhere | Help |
| **Ctrl+C** | Everywhere | Quit |
| **Enter** | Session | Send |
| **Up/Down**, **PgUp/PgDn** | Session | Scroll chat |
| **Ctrl+Home/Ctrl+End** | Session | Oldest or newest messages |
| **Tab** | Session | Participants |
| **Ctrl+L** | Session | Leave session |
| **Ctrl+E** | Session, host only | End session |
| **Up/Down** | Participants | Select |
| **A** / **R** | Participants, host only | Approve or reject the selected join request |
| **Esc** | Session | Dismiss the status, or go back |
| **Y** or **Enter** / **N** or **Esc** | Confirmation | Confirm or cancel |

**Ctrl+G** (Tic-tac-toe) and **Ctrl+F** (Files) are in the action bar but show "not available in this version" when pressed.

## Help

Press **F1**, or **?** when you are not typing, for help inside the terminal. It covers shortcuts, display names, local network sessions, chat, and what each error category means. Help works without a network connection.

## Connection state

| State | Meaning |
| --- | --- |
| Connecting | The app is opening a connection. |
| Connected | Commands reach the server. |
| Reconnecting | The connection dropped and the app is restoring it. |
| Disconnected | The connection could not be restored. |
| Offline | You are not in a session. |

If the connection drops during a session, the app reconnects for about 30 seconds using the connection state the server issued. If it succeeds within the host's grace period (60 seconds by default), you keep the same identity and the chat stays on screen. If it fails, the status line says "The connection to the host was lost." Press **Ctrl+L** to leave.

## Leaving and ending

- **Ctrl+L**, then **Y**: Leave session. When the host leaves, the session ends for everyone.
- **Ctrl+E**, then **Y**: End session for everyone. Only the host is offered this.
- **Ctrl+C** quits. In a session it leaves first. When you host, quitting ends the session and stops your local server.

When a session ends, its chat, participants, and PIN are removed from memory.

## Not available in this version

Tic-tac-toe, Nearby sessions, and file transfer are planned. Their shortcuts stay visible, help lists them, and pressing them shows a notice.
