+++
title = "Getting started"
weight = 1
+++

## What LocalChat is

LocalChat is for temporary chat. Ephemeral means a session exists only in memory and everything is gone when it ends: chat, participants, and the PIN. The only thing LocalChat TUI or LocalChat Web keeps on your device is your display name.

## Status

LocalChat TUI works for local network sessions, and LocalChat Web works for hosted web sessions in a browser: display names, creating and joining with a PIN and host approval, participants, and chat. The Render public demo, Tic-tac-toe, Nearby sessions, and file sharing are not available yet *(planned)*.

## Requirements

- Rust, to build from source. The code builds with `cargo build --workspace`.
- A terminal at least 40 columns by 12 rows. LocalChat TUI uses crossterm, which supports terminals on Windows, macOS, and Linux.
- For others to join you: devices on the same trusted local network.

## First session with LocalChat TUI

1. Start the app: `cargo run -p localchat-tui`.
2. Press **Enter** to use the suggested display name, **R** for another, or **E** to edit it.
3. To host, press **C**. To let other devices join, start the app with `--bind 0.0.0.0` instead; the default only lets this device join.
4. Share your address, port, and the six-digit PIN from the header with the people you invite.
5. To join someone else, press **J**, type their address, press **Tab**, type the PIN, and press **Enter**. The host approves you.
6. Type a message and press **Enter**. Press **F1** for help and **Ctrl+C** to quit.

The PIN is a convenience code, not strong security. Messages on the local network are not encrypted, so use LocalChat TUI only on networks you trust.

See [LocalChat TUI](@/user-manual/localchat-tui.md) for every screen and shortcut, and [LocalChat Web](@/user-manual/localchat-web.md) for the browser app.
