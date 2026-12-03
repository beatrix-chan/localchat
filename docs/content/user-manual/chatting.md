+++
title = "Chatting"
weight = 6
+++

These steps are for LocalChat TUI. For chat in a browser, see [LocalChat Web](@/user-manual/localchat-web.md).

- Type in the message field and press <kbd>Enter</kbd> to send. An empty message is not sent.
- Messages appear in the order the host's server accepted them, with the sender's name and the time (UTC unless you start with `--utc-offset`).
- When you join, you see the recent messages the session still holds (up to 200 by default).
- When you scroll up with <kbd>&uarr;</kbd>, **PgUp**, or <kbd>^ Ctrl</kbd> <kbd>Home</kbd>, new messages do not move your view. <kbd>^ Ctrl</kbd> <kbd>End</kbd> returns to the newest message.
- Participants shows who is connected, who is the host, and who is `reconnecting` after their connection dropped.
- Messages are limited to 4096 bytes and a send rate set by the host's server. Going over shows `MESSAGE_TOO_LONG` or `RATE_LIMITED`.

Leave with <kbd>^ Ctrl</kbd> <kbd>L</kbd>. The host can end the session for everyone with <kbd>^ Ctrl</kbd> <kbd>E</kbd>. Messages are kept only in the host's memory and are gone when the session ends.
