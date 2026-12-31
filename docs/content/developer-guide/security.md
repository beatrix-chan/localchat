+++
title = "Security"
weight = 7
+++

## Built in `skeleton-core` and `skeleton-server`

- PINs come from a secure random source and are six digits.
- `Pin`, reconnect credentials and upload tokens print as redacted.
- Rate limits for session creation, PIN attempts, joins, messages, WebSocket connections, name changes and uploads.
- The server validates display names, game moves and transfer requests; client values are untrusted.
- Error payloads leave out internal causes and secrets.
- Transfer is disabled by default.

### WebSocket Host and Origin checks

Both upgrade routes, `/api/events` and `/api/sessions/<session>/events`, check the `Host` and `Origin` headers before anything else, so a page on another site cannot open a WebSocket to a LocalChat server in a visitor's browser. The rule follows the deployment mode (`LOCALCHAT_ENV`), not the product, so LocalChat Web in local development follows the same rule as the TUI server. Local mode checks the `Host` header first, then the `Origin` header. Hosted mode checks only `Origin`.

#### Local-mode Host allowlist

The same-origin rule alone does not stop DNS rebinding. An attacker who controls a name such as `evil.example` serves a page from it, then points the name at a LAN host's address. The page is then same-origin with itself: the browser sends `Origin: http://evil.example:8787` with `Host: evil.example:8787`. To refuse that, every local-mode upgrade, with or without an `Origin`, must have exactly one `Host` header of the form `host[:port]` whose host is one of:

- an IPv4 address, such as `192.168.1.42`;
- a bracketed IPv6 address, such as `[::1]` or `[fe80::1]`;
- `localhost`, in any letter case (`foo.localhost` and `localhost.` are refused);
- a name listed in `LOCALCHAT_ALLOWED_HOSTS`, in any letter case.

Any port from 1 through 65535, written with at most five digits, is accepted. A missing, repeated, or malformed `Host` header, an unbracketed IPv6 address, or any other name gets `403`. The attacker's name is never in that set, so the rebound request fails.

`LOCALCHAT_ALLOWED_HOSTS` is a comma-separated list of DNS host names, such as `laptop.local,desk-01.lan`. Entries are trimmed and lowercased. Each must be letter, digit, and hyphen labels with no leading or trailing hyphen, at most 63 bytes per label and 253 in all, with no port, scheme, path, wildcard, IP address, or trailing dot. A name whose last label is a number, such as `127.1`, counts as an IP address. At most 32 entries are allowed. An unset or blank value lists no names. A bad value stops startup with an error that names `LOCALCHAT_ALLOWED_HOSTS` but not the value. Hosted mode refuses to start when it is set to anything but blank.

#### Origin rule

| Request | Local mode (after the Host check) | Hosted mode (`demo`) |
| --- | --- | --- |
| No `Origin` (terminal clients) | Accepted | `403` |
| `Origin` host and port equal the `Host` header's host and port | Accepted | `403` unless it is the Public_Origin |
| `Origin` equal to the Public_Origin | Same-origin rule applies | Accepted |
| `Origin: null`, a malformed or repeated `Origin`, or any other site | `403` | `403` |

- Hosts compare case-insensitively, and an absent port means `80` for `http` and `443` for `https`. When `Host` has no port, the default port of the `Origin` scheme is used. Schemes are not compared in local mode, because a proxy may have ended TLS.
- The Public_Origin is the scheme, lowercase host, and port of `LOCALCHAT_PUBLIC_URL`, without its path. Hosted mode does not start without that variable.
- Hosted mode does not apply the Host allowlist; the Public_Origin alone decides.

#### Refusals

- A refusal is a plain HTTP `403 Forbidden` before the upgrade: no WebSocket opens, no `system.error` is sent, no rate-limit or connection budget is spent, and no task is tracked. This includes requests with no `Host` header or a repeated one: the HTTP layer passes them to the route, which answers `403` rather than the `400` RFC 9112 suggests, so every refused upgrade gets the same status.
- The `connection.host_rejected` diagnostic records the route, mode, and a reason (`missing`, `repeated`, `malformed`, or `not_allowed`). The `connection.origin_rejected` diagnostic records the route, mode, and a reason (`missing`, `null`, `malformed`, or `mismatch`). Neither records the `Host` or `Origin` value.

## LocalChat TUI

- Local network sessions run on the shared server inside the host's LocalChat TUI, so the rules above apply to them.
- The embedded server listens on `127.0.0.1` unless the host passes `--bind`, so a new session is reachable only from the same device by default.
- A joiner's client sends the typed address as its `Host` header. Joining by IP address always works. Joining by host name, such as `laptop.local`, works only when that name is in `LOCALCHAT_ALLOWED_HOSTS` on the host's server.
- The PIN is typed in the interface and never accepted as a command-line argument.
- The only files written are the confirmed display name and received files the user saves. Chat, participants, PINs and credentials stay in memory.
- The client accepts server messages up to 8 MiB and connects only with `ws://` to the shared events route. Typed host addresses cannot carry a scheme, path, query, or user information.
- The app writes no logs to the terminal and installs no `tracing` subscriber.

## LocalChat Web

- Hosted web sessions run on the shared server in the LocalChat Web process, so the shared rules apply. New sessions need `LOCALCHAT_PUBLIC_SESSIONS_ENABLED=true`.
- The browser derives every URL from the page origin. It never authorizes an action; only server events change sessions, presence, or chat. `LOCALCHAT_PUBLIC_URL` is never used as a request base.
- The only stored data is the confirmed display name in the browser's `localStorage`. Reconnect credentials stay in page memory.
- The page sends a Content Security Policy: scripts and styles only from the origin and the exact pinned jsDelivr file URLs, which the page loads with `sha384` Subresource Integrity hashes, connections only to the origin, no framing, no `<base>` or form targets. Inline styles are allowed for the Tailwind browser runtime.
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
- File transfer in local network sessions uses plain HTTP without encryption. LocalChat Web sends no SHA-256 digest, so its uploads are checked for size only.
- No encryption beyond what HTTPS gives the hosted demo *(planned)*.
