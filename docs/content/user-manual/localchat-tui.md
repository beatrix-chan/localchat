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

The first screen offers a random name such as `brave-otter-42`. Press <kbd>Enter</kbd> to use it, <kbd>R</kbd> for a new one, or <kbd>E</kbd> to edit it (<kbd>Enter</kbd> saves, <kbd>Esc</kbd> cancels). See [Display names](@/user-manual/display-names.md).

When the terminal is at least 48 columns wide and 57 rows tall, this screen also shows the LocalChat logo. Smaller terminals show the same screen without it.

## Start screen

| Key | Action |
| --- | --- |
| <kbd>C</kbd> | Create session |
| <kbd>J</kbd> | Join session |
| <kbd>N</kbd> | Nearby sessions (needs `LOCALCHAT_DISCOVERY_ENABLED=true`; see [Nearby sessions](#nearby-sessions)) |
| <kbd>E</kbd> | Edit name |

See [Creating and joining](@/user-manual/creating-and-joining.md) for both flows.

## Session view

- The header shows `LocalChat TUI · Local network session`, the connection state, the host (`Host: you` when you host), the PIN (only the host sees it), and `Nearby sessions: off`.
- **Chat** shows messages in the order the server accepted them. See [Chatting](@/user-manual/chatting.md).
- **Participants** lists everyone in the session. The host is marked `host`, you are marked `(you)`, and someone whose connection dropped is marked `reconnecting` until they return or their grace period ends. The host also sees **Join requests**, each marked `waiting for approval`.
- Below are the message field, a status line for results and errors, and an action bar with the most common shortcuts.

When the terminal is narrower than 66 columns, Participants folds away. Press <kbd>&#11134;</kbd>, <kbd>F2</kbd>, or **Ctrl+P** to open it, and <kbd>Esc</kbd> to close it.

## Keyboard shortcuts

| Keys | Where | Action |
| --- | --- | --- |
| <kbd>F1</kbd>, or **?** when not typing | Everywhere | Help |
| <kbd>^ Ctrl</kbd> <kbd>C</kbd> | Everywhere | Quit |
| <kbd>Enter</kbd> | Session | Send |
| <kbd>&uarr;</kbd>/<kbd>&darr;</kbd>, <kbd>PageUp &#x21DE;</kbd>/<kbd>PageDn &#x21DF;</kbd> | Session | Scroll chat |
| <kbd>^ Ctrl</kbd> <kbd>Home</kbd>/<kbd>^ Ctrl</kbd> <kbd>End</kbd> | Session | Oldest or newest messages |
| <kbd>&#11134;</kbd> | Session | Participants |
| <kbd>^ Ctrl</kbd> <kbd>L</kbd> | Session | Leave session |
| <kbd>^ Ctrl</kbd> <kbd>E</kbd> | Session, host only | End session |
| <kbd>&uarr;</kbd>/<kbd>&darr;</kbd> | Participants | Select |
| <kbd>A</kbd> / <kbd>R</kbd> | Participants, host only | Approve or reject the selected join request |
| <kbd>^ Ctrl</kbd> <kbd>G</kbd> | Session | Open or close the Tic-tac-toe board |
| <kbd>^ Ctrl</kbd> <kbd>G</kbd> | Participants | Invite the selected participant to Tic-tac-toe |
| Arrow keys, <kbd>Enter</kbd> | Tic-tac-toe | Move and place your mark |
| <kbd>0</kbd> to <kbd>8</kbd> | Tic-tac-toe | Place your mark in that cell |
| <kbd>Y</kbd> / <kbd>N</kbd> | Tic-tac-toe | Accept or decline an invitation |
| <kbd>Esc</kbd> | Tic-tac-toe | Close the board |
| <kbd>^ Ctrl</kbd> <kbd>F</kbd> | Session | Open or close Files, when the host allows it (see [Sending files](#sending-files)) |
| <kbd>Esc</kbd> | Session | Dismiss the status, or go back |
| <kbd>Y</kbd> or <kbd>Enter</kbd> / <kbd>N</kbd> or <kbd>Esc</kbd> | Confirmation | Confirm or cancel |

## Tic-tac-toe

The board opens beside Chat on wide terminals and below Chat on narrow ones, so chat stays visible. See [Tic-tac-toe](@/user-manual/tic-tac-toe.md).

## Help

Press <kbd>F1</kbd>, or **?** when you are not typing, for help inside the terminal. It covers shortcuts, display names, local network sessions, chat, Tic-tac-toe, and what each error category means. Help works without a network connection.

## Connection state

| State | Meaning |
| --- | --- |
| Connecting | The app is opening a connection. |
| Connected | Commands reach the server. |
| Reconnecting | The connection dropped and the app is restoring it. |
| Disconnected | The connection could not be restored. |
| Offline | You are not in a session. |

If the connection drops during a session, the app reconnects for about 30 seconds using the connection state the server issued. If it succeeds within the host's grace period (60 seconds by default), you keep the same identity and the chat stays on screen. If it fails, the status line says "The connection to the host was lost." Press <kbd>^ Ctrl</kbd> <kbd>L</kbd> to leave.

## Leaving and ending

- <kbd>^ Ctrl</kbd> <kbd>L</kbd>, then <kbd>Y</kbd>: Leave session. When the host leaves, the session ends for everyone.
- <kbd>^ Ctrl</kbd> <kbd>E</kbd>, then <kbd>Y</kbd>: End session for everyone. Only the host is offered this.
- <kbd>^ Ctrl</kbd> <kbd>C</kbd> quits. In a session it leaves first. When you host, quitting ends the session and stops your local server.

When a session ends, its chat, participants, and PIN are removed from memory.

## Nearby sessions

Nearby sessions is available when LocalChat TUI starts with `LOCALCHAT_DISCOVERY_ENABLED=true` and the device has a current-LAN interface (a non-loopback interface with an IPv4 address and netmask). It stays off until you turn it on. Otherwise <kbd>N</kbd> and <kbd>^ Ctrl</kbd> <kbd>N</kbd> show "Nearby sessions is not available in this version." See [Creating and joining](@/user-manual/creating-and-joining.md#nearby-sessions).

## Sending files

File transfer is off by default and is not available unless the host turns it on. The person who creates the session sets these before starting LocalChat TUI:

| Variable | Value |
| --- | --- |
| `LOCALCHAT_FILE_TRANSFER_ENABLED` | `true` |
| `LOCALCHAT_TRANSFER_DIR` | An absolute folder where the host keeps a file only while it is being delivered. |

People who join need no setting. When the host has it off, <kbd>^ Ctrl</kbd> <kbd>F</kbd> shows that the feature is not available.

To send a file:

1. Press <kbd>&#11134;</kbd>, then choose the receiver with <kbd>&uarr;</kbd>/<kbd>&darr;</kbd>.
2. Press <kbd>^ Ctrl</kbd> <kbd>F</kbd> to open Files, then <kbd>N</kbd>.
3. Type or paste the file's path and press <kbd>Enter</kbd>. Nothing is uploaded until the receiver accepts.

To receive a file:

1. Press <kbd>^ Ctrl</kbd> <kbd>F</kbd>. Check the sender, file name, and size, then press <kbd>A</kbd> to accept or <kbd>R</kbd> to reject.
2. When the file shows `ready`, press <kbd>S</kbd>. The folder field starts with your Downloads folder, or the current folder if there is none. Change it if you like and press <kbd>Enter</kbd>.

Nothing is saved until you press <kbd>Enter</kbd> on the folder. An existing file is never overwritten; the new one is saved as `name (1)`, `name (2)`, and so on. Characters that are unsafe in file names are replaced. An unfinished or unverified save is removed. LocalChat never opens or runs a received file, so open only files you trust.

In Files, the sender can press <kbd>C</kbd> to cancel, and the receiver can press <kbd>R</kbd> to reject, at any point before delivery. If a save is interrupted, press <kbd>S</kbd> again. A transfer expires 10 minutes after the request by default, and ends when either person leaves. By default a file can be at most 25 MiB.
