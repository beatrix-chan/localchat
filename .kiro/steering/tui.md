---
inclusion: fileMatch
fileMatchPattern:
  - "apps/localchat-tui/**/*"
  - "crates/skeleton-tui/**/*"
---

# LocalChat TUI

Apply these requirements to the terminal application and reusable Ratatui components. Repository-wide session isolation, terminology, and security rules remain in `AGENTS.md`.

## Assets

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

## Product requirements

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

## In-app documentation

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
