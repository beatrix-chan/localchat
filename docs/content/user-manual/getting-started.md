+++
title = "Getting started"
weight = 1
+++

## What LocalChat is

LocalChat is for temporary chat. Ephemeral means a session exists only in memory and everything is gone when it ends: chat, participants, and the PIN. The only thing LocalChat TUI or LocalChat Web keeps on your device by itself is your display name; a received file stays only if you save it.

## Status

LocalChat TUI works for local network sessions, and LocalChat Web works for hosted web sessions in a browser: display names, creating and joining with a PIN and host approval, participants, and chat. Both apps also have Tic-tac-toe. LocalChat TUI also has Nearby sessions when started with `LOCALCHAT_DISCOVERY_ENABLED=true` on a device with a current-LAN interface; see [Creating and joining](@/user-manual/creating-and-joining.md#nearby-sessions). Both apps have optional [file sharing](@/user-manual/file-sharing.md), off by default. The Render public demo is not available yet *(planned)*.

## Requirements

- Rust, to build from source. The code builds with `cargo build --workspace`.
- A terminal at least 40 columns by 12 rows. LocalChat TUI uses crossterm, which supports terminals on Windows, macOS, and Linux.
- For others to join you: devices on the same trusted local network.

## First session with LocalChat TUI

{% <devlab.steps> %}
1. Start the app: `cargo run -p localchat-tui`.
2. Press <kbd>Enter</kbd> to use the suggested display name, <kbd>R</kbd> for another, or <kbd>E</kbd> to edit it.
3. To host, press <kbd>C</kbd>. To let other devices join, start the app with `--bind 0.0.0.0` instead; the default only lets this device join.
4. Share your address, port, and the six-digit PIN from the header with the people you invite.
5. To join someone else, press <kbd>J</kbd>, type their address, press <kbd>Tab</kbd>, type the PIN, and press <kbd>Enter</kbd>. The host approves you.
6. Type a message and press <kbd>Enter</kbd>. Press <kbd>F1</kbd> for help and <kbd>Ctrl</kbd> <kbd>C</kbd> to quit.
{% </devlab.steps> %}

The PIN is a convenience code, not strong security. Messages on the local network are not encrypted, so use LocalChat TUI only on networks you trust.

See [LocalChat TUI](@/user-manual/localchat-tui.md) for every screen and shortcut, and [LocalChat Web](@/user-manual/localchat-web.md) for the browser app.
