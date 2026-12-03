+++
title = "Security"
+++

## Built in `skeleton-core` and `skeleton-server`

- PINs come from a secure random source and are six digits.
- `Pin`, reconnect credentials and upload tokens print as redacted.
- Rate limits for session creation, PIN attempts, joins, messages, WebSocket connections, name changes and uploads.
- The server validates display names, game moves and transfer requests; client values are untrusted.
- Error payloads leave out internal causes and secrets.
- Transfer is disabled by default.

## LocalChat TUI

- Local network sessions run on the shared server inside the host's LocalChat TUI, so the rules above apply to them.
- The embedded server listens on `127.0.0.1` unless the host passes `--bind`, so a new session is reachable only from the same device by default.
- The PIN is typed in the interface and never accepted as a command-line argument.
- The only file written is the confirmed display name. Chat, participants, PINs and credentials stay in memory.
- The client accepts server messages up to 8 MiB and connects only with `ws://` to the shared events route. Typed host addresses cannot carry a scheme, path, query, or user information.
- The app writes no logs to the terminal and installs no `tracing` subscriber.

## Rules for later code

- Hosted web and local network realms never bridge.
- Receiver consent before any file bytes; one-time upload tokens; hash check; delete temporary files at once.
- Do not log PINs, file data or full message bodies.
- Discovery needs explicit consent and host approval.

## Known limits

- A PIN is a join code, not strong authentication.
- Local network sessions use plain WebSocket (`ws://`) without encryption. Anyone who can watch the network can read messages and the PIN, so use LocalChat TUI only on trusted networks.
- No encryption beyond what HTTPS gives the hosted demo *(planned)*.
