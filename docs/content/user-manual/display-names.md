+++
title = "Display names"
weight = 2
+++

Generated display names look like `brave-otter-42`: an adjective, an animal, and two digits from `00` through `99`. The name comes from a secure random source, never from your account, device name, or hardware.

## Choose a name (LocalChat TUI)

Before your first session, LocalChat TUI offers a name:

- <kbd>Enter</kbd> uses it.
- <kbd>R</kbd> generates a new one.
- <kbd>E</kbd> edits it. <kbd>Enter</kbd> saves the edit and <kbd>Esc</kbd> cancels it.

You can change it later from the start screen with <kbd>E</kbd>. A rejected edit shows why and, when possible, a valid suggestion.

## Rules

- Only lowercase letters, digits, and hyphens. At most 32 bytes by default.
- Names are labels, not logins. Two people may share a name; the participant list then adds a short participant ID to tell them apart.
- Names are public to the session. Do not put personal details in them.

## Saved name

LocalChat TUI saves your confirmed name on this device and offers it as "Your saved name:" next time. Apart from received files you choose to save, it is the only thing the app saves.

| Platform | File |
| --- | --- |
| Windows | `%APPDATA%\localchat\tui\display-name` |
| Linux, macOS, other | `$XDG_CONFIG_HOME/localchat/tui/display-name`, or `~/.config/localchat/tui/display-name` |

Delete the file to start with a new random name. A saved name that is no longer valid is replaced by a new random one.

LocalChat Web offers the same choices as buttons and saves the confirmed name in your browser; see [LocalChat Web](@/user-manual/localchat-web.md).

Changing your name inside a session is planned.
