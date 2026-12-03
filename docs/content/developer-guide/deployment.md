+++
title = "Deployment"
+++

Nothing is deployed. `render.yaml` does not exist yet *(planned)*.

Plan (from `.kiro/steering/deployment.md`):

- Deploy only `apps/localchat-web` to Render, native Rust runtime, no Docker.
- Service `rootDir` is the repository root, so shared crates build.
- Read the port from `PORT`; bind `0.0.0.0`; provide `/healthz`; support WebSocket over HTTPS.
- LAN discovery off. Strict limits. All state in memory.
- Never deploy `apps/localchat-tui`.

Variables: `PORT`, `LOCALCHAT_ENV`, `LOCALCHAT_BIND_ADDR`, `LOCALCHAT_PUBLIC_URL`, `LOCALCHAT_DISCOVERY_ENABLED`, `LOCALCHAT_PUBLIC_SESSIONS_ENABLED`, and the `LOCALCHAT_MAX_*` limits. `skeleton-server` validates them; the full list is in `crates/skeleton-server/src/config/keys.rs`. Only LocalChat TUI uses them today, for its embedded server. `RUST_LOG` is not read *(planned)*.

## LocalChat TUI as a local binary

LocalChat TUI is distributed as a local binary only:

```sh
cargo build --release -p localchat-tui
```

Copy `target/release/localchat-tui` (`localchat-tui.exe` on Windows) to the device. It embeds its logo and needs no other files. It reads the same `LOCALCHAT_*` variables in local mode; `--bind` and `--port` override `LOCALCHAT_BIND_ADDR` and `PORT`.
