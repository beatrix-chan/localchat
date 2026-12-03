+++
title = "Deployment"
weight = 6
+++

Nothing is deployed. `render.yaml` does not exist yet *(planned)*.

Plan (from `.kiro/steering/deployment.md`):

- Deploy only `apps/localchat-web` to Render, native Rust runtime, no Docker.
- Service `rootDir` is the repository root, so shared crates build.
- Read the port from `PORT`; bind `0.0.0.0`; provide `/healthz`; support WebSocket over HTTPS.
- LAN discovery off. Strict limits. All state in memory.
- Never deploy `apps/localchat-tui`.

Variables: `PORT`, `LOCALCHAT_ENV`, `LOCALCHAT_BIND_ADDR`, `LOCALCHAT_PUBLIC_URL`, `LOCALCHAT_ALLOWED_HOSTS` (local mode only), `LOCALCHAT_DISCOVERY_ENABLED`, `LOCALCHAT_PUBLIC_SESSIONS_ENABLED`, and the `LOCALCHAT_MAX_*` limits. `skeleton-server` validates them; the full list is in `crates/skeleton-server/src/config/keys.rs`. LocalChat TUI reads them for its embedded server, and LocalChat Web for its service. `RUST_LOG` is not read *(planned)*.

LocalChat Web already supports hosted mode: with `LOCALCHAT_ENV=demo` it requires `PORT` and an `https` `LOCALCHAT_PUBLIC_URL`, binds `0.0.0.0`, keeps LAN discovery off, and applies the hosted limits. Create session works only with `LOCALCHAT_PUBLIC_SESSIONS_ENABLED=true`. It does not serve `/docs/` yet *(planned)*.

`LOCALCHAT_PUBLIC_URL` must be the service's public HTTPS URL, such as `https://localchat-web.onrender.com` (a placeholder until the service exists). Without it, startup fails with `invalid configuration value for LOCALCHAT_PUBLIC_URL: expected an https URL; required in hosted mode`. The server derives the Public_Origin from it (scheme, host, and port; the path is ignored), and in hosted mode accepts WebSocket upgrades only from that origin; every other upgrade gets `403 Forbidden`. See [Security](@/developer-guide/security.md). The future `render.yaml` must set this variable *(planned)*.

`LOCALCHAT_ALLOWED_HOSTS` must stay unset in hosted mode. Hosted upgrades are authorized by the Public_Origin alone, so any non-blank value stops startup with `invalid configuration value for LOCALCHAT_ALLOWED_HOSTS: expected unset or blank in hosted mode`. The future `render.yaml` must not set it *(planned)*.

## LocalChat TUI as a local binary

LocalChat TUI is distributed as a local binary only:

```sh
cargo build --release -p localchat-tui
```

Copy `target/release/localchat-tui` (`localchat-tui.exe` on Windows) to the device. It embeds its logo and needs no other files. It reads the same `LOCALCHAT_*` variables in local mode; `--bind` and `--port` override `LOCALCHAT_BIND_ADDR` and `PORT`. Set `LOCALCHAT_ALLOWED_HOSTS` on the hosting device to let others join by its host name instead of its IP address.
