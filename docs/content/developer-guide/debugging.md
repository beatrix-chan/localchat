+++
title = "Debugging"
weight = 4
+++

## LocalChat TUI

LocalChat TUI writes nothing to the terminal except its interface. It installs no `tracing` subscriber, so the shared server's diagnostics are dropped, and it turns off Rocket's own console log for the embedded server. Startup errors, such as an invalid `LOCALCHAT_*` value or a terminal that cannot enter raw mode, print to standard error before the interface starts.

Useful checks while a TUI host is running:

```sh
# The embedded server answers 200 "ok" while it serves
curl http://127.0.0.1:8787/healthz
```

Run a host and a joiner in two terminals on one machine to reproduce a session; see [Development setup](@/developer-guide/development-setup.md). The status line shows each typed error code, and <kbd>F1</kbd> explains the categories.

## LocalChat Web

LocalChat Web keeps Rocket's console log and installs no `tracing` subscriber. Debug builds log each request's method and path; release builds log only critical errors (Rocket's defaults). Startup errors, such as an invalid `LOCALCHAT_*` value or a port in use, print to standard error.

```sh
curl http://127.0.0.1:8787/healthz
```

In the browser's developer tools, the Network panel shows the WebSocket to `/api/events` and its JSON frames, and the Console shows Content Security Policy violations. `FEATURE_UNAVAILABLE` after Create session means `LOCALCHAT_PUBLIC_SESSIONS_ENABLED` is not `true`.

## WebSocket upgrades refused with 403

If a WebSocket request ends with `403 Forbidden`, the server refused its `Host` or `Origin` header before the upgrade. Both products share this check; see [Security](@/developer-guide/security.md).

- **Local mode, page or joiner uses a host name.** The `Host` must be an IP address, `localhost`, or a name in `LOCALCHAT_ALLOWED_HOSTS`. Open the page, or type the TUI join address, as an IP address, or add the name to `LOCALCHAT_ALLOWED_HOSTS` on the server and restart it. A LocalChat TUI join by name that fails this way reports `<address> did not answer as a LocalChat TUI server.`
- **Local mode, page served from elsewhere.** The `Origin` must match the `Host`. Open the page at the same host and port the server listens on.
- **Hosted mode.** Open the page at `LOCALCHAT_PUBLIC_URL`.

To check from the command line (curl sends `Host` from the URL):

```sh
# Prints 403: another site's Origin
curl -i -H "Connection: Upgrade" -H "Upgrade: websocket" -H "Sec-WebSocket-Version: 13" \
  -H "Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==" -H "Origin: https://example.org" \
  http://127.0.0.1:8787/api/events

# Prints 403 in local mode: laptop.local is not in LOCALCHAT_ALLOWED_HOSTS
curl -i -H "Connection: Upgrade" -H "Upgrade: websocket" -H "Sec-WebSocket-Version: 13" \
  -H "Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==" -H "Host: laptop.local:8787" \
  http://127.0.0.1:8787/api/events

# Prints 101: an IP address Host and no Origin, like LocalChat TUI
curl -i -H "Connection: Upgrade" -H "Upgrade: websocket" -H "Sec-WebSocket-Version: 13" \
  -H "Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==" --max-time 2 \
  http://127.0.0.1:8787/api/events
```

The shared server emits `connection.host_rejected` or `connection.origin_rejected` for each refusal, with a reason and without the header value. Neither application installs a `tracing` subscriber yet, so it is not printed.

## Tests

Run one test with `cargo test -p localchat-tui <name>` or `cargo test -p skeleton-core <name>`, and see output with `-- --nocapture`.

## Rules

Diagnostics never contain PINs, reconnect credentials, file data, or message bodies. Planned: an opt-in diagnostics file for LocalChat TUI, and WebSocket inspection guidance.
