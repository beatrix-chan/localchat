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

## LocalChat Web

- Hosted web sessions run on the shared server in the LocalChat Web process, so the shared rules apply. New sessions need `LOCALCHAT_PUBLIC_SESSIONS_ENABLED=true`.
- The browser derives every URL from the page origin. It never authorizes an action; only server events change sessions, presence, or chat.
- The only stored data is the confirmed display name in the browser's `localStorage`. Reconnect credentials stay in page memory.
- The page sends a Content Security Policy: scripts and styles only from the origin and `https://cdn.jsdelivr.net`, connections only to the origin, no framing, no `<base>` or form targets. Inline styles are allowed for the Tailwind browser runtime.
- Every response sets `X-Content-Type-Options: nosniff` and `Referrer-Policy: no-referrer`. The DOM is updated with `textContent` only.
- The CDN files are loaded without subresource integrity, because the tags follow the moving `daisyui@5` and `@tailwindcss/browser@4` versions. This is accepted for the public demo only.
- No discovery route is mounted, and LAN discovery cannot be enabled for hosted web sessions.

## Rules for later code

- Hosted web and local network realms never bridge.
- Receiver consent before any file bytes; one-time upload tokens; hash check; delete temporary files at once.
- Do not log PINs, file data or full message bodies.
- Discovery needs explicit consent and host approval.

## Known limits

- A PIN is a join code, not strong authentication.
- Local network sessions use plain WebSocket (`ws://`) without encryption. Anyone who can watch the network can read messages and the PIN, so use LocalChat TUI only on trusted networks.
- No encryption beyond what HTTPS gives the hosted demo *(planned)*.
