+++
title = "Debugging"
+++

## LocalChat TUI

LocalChat TUI writes nothing to the terminal except its interface. It installs no `tracing` subscriber, so the shared server's diagnostics are dropped, and it turns off Rocket's own console log for the embedded server. Startup errors, such as an invalid `LOCALCHAT_*` value or a terminal that cannot enter raw mode, print to standard error before the interface starts.

Useful checks while a TUI host is running:

```sh
# The embedded server answers 200 "ok" while it serves
curl http://127.0.0.1:8787/healthz
```

Run a host and a joiner in two terminals on one machine to reproduce a session; see [Development setup](@/developer-guide/development-setup.md). The status line shows each typed error code, and **F1** explains the categories.

## Tests

Run one test with `cargo test -p localchat-tui <name>` or `cargo test -p skeleton-core <name>`, and see output with `-- --nocapture`.

## Rules

Diagnostics never contain PINs, reconnect credentials, file data, or message bodies. Planned: an opt-in diagnostics file for LocalChat TUI, and WebSocket inspection guidance.
