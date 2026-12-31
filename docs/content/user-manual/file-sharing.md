+++
title = "File sharing"
weight = 8
+++

File transfer is optional and off by default. Both apps support it, and the receiver must accept a file before any of it is sent.

## Turn it on

The person who runs the server sets both variables before starting it. That is the person who creates the session in LocalChat TUI, or who runs LocalChat Web.

| Variable | Value |
| --- | --- |
| `LOCALCHAT_FILE_TRANSFER_ENABLED` | `true` |
| `LOCALCHAT_TRANSFER_DIR` | An absolute folder, outside any web files, where the server keeps a file only while it is being delivered. |

The Render public demo is not deployed, and its configuration turns file transfer off.

## Send and receive

- In LocalChat TUI, open Files with <kbd>^ Ctrl</kbd> <kbd>F</kbd>. See [Sending files](@/user-manual/localchat-tui.md#sending-files).
- In LocalChat Web, choose **Send file** next to a participant. See [Files](@/user-manual/localchat-web.md#files).

Files are not checked for safety, so save only files you trust.

## Known limits

- Events missed while you reconnect are not replayed, so a transfer can show an outdated state. Cancel it and send the file again.
- LocalChat Web sends no SHA-256 digest, so a file sent from a browser is checked for size only.
- Local network sessions transfer files over unencrypted HTTP, so anyone who can watch the network can read them. Use them only on trusted networks.
