+++
title = "Deployment"
weight = 6
+++

Nothing is deployed; deploying the Render public demo is planned. `render.yaml` at the repository root is its Render Blueprint: one `localchat-web` web service on the native Rust runtime with automatic deploys off. Its build downloads a pinned Zola release, checks its SHA-256, builds the documentation site into `apps/localchat-web/public/docs`, and then runs `cargo build --release -p localchat-web`. It sets `LOCALCHAT_ENV=demo`, `LOCALCHAT_BIND_ADDR=0.0.0.0`, and `false` for `LOCALCHAT_DISCOVERY_ENABLED`, `LOCALCHAT_PUBLIC_SESSIONS_ENABLED`, and `LOCALCHAT_FILE_TRANSFER_ENABLED`, and checks health at `/healthz`.

Plan (from `.kiro/steering/deployment.md`):

- Deploy only `apps/localchat-web` to Render, native Rust runtime, no Docker.
- Service `rootDir` is the repository root, so shared crates build.
- Read the port from `PORT`; bind `0.0.0.0`; provide `/healthz`; support WebSocket over HTTPS.
- LAN discovery off. Strict limits. All state in memory.
- Never deploy `apps/localchat-tui`.

Variables: `PORT`, `LOCALCHAT_ENV`, `LOCALCHAT_BIND_ADDR`, `LOCALCHAT_PUBLIC_URL`, `LOCALCHAT_ALLOWED_HOSTS` (local mode only), `LOCALCHAT_TRUSTED_PROXY_HOPS` (hosted mode only), `LOCALCHAT_DISCOVERY_ENABLED`, `LOCALCHAT_PUBLIC_SESSIONS_ENABLED`, and the `LOCALCHAT_MAX_*` limits. `skeleton-server` validates them; the full list is in `crates/skeleton-server/src/config/keys.rs`. LocalChat TUI reads them for its embedded server, and LocalChat Web for its service. `RUST_LOG` is not read *(planned)*.

LocalChat Web already supports hosted mode: with `LOCALCHAT_ENV=demo` it requires `PORT` and an `https` `LOCALCHAT_PUBLIC_URL`, binds `0.0.0.0`, keeps LAN discovery off, and applies the hosted limits. Create session works only with `LOCALCHAT_PUBLIC_SESSIONS_ENABLED=true`. It serves the documentation site at `/docs/` from `apps/localchat-web/public/docs`; if that directory has not been built, `/docs/` answers 404.

`LOCALCHAT_PUBLIC_URL` must be the service's public HTTPS URL, such as `https://localchat-web.onrender.com` (a placeholder until the service exists). Without it, startup fails with `invalid configuration value for LOCALCHAT_PUBLIC_URL: expected an https URL; required in hosted mode`. The server derives the Public_Origin from it (scheme, host, and port; the path is ignored), and in hosted mode accepts WebSocket upgrades only from that origin; every other upgrade gets `403 Forbidden`. See [Security](@/developer-guide/security.md). `render.yaml` sets it to the placeholder `https://localchat.onrender.com`; confirm it matches the real service address before deploying.

## Client IP behind Render's proxy

Requester-scoped rate limits (WebSocket connections, session creation, PIN attempts, and joins) are keyed by the client IP. By default that is the TCP socket address, and `X-Forwarded-For` and other forwarding headers are ignored. Behind Render's proxy, every client then shares the proxy's budget.

`LOCALCHAT_TRUSTED_PROXY_HOPS=N` changes this in hosted mode only. N is the number of proxies Render places in front of the service, from 1 through 4. The server joins all `X-Forwarded-For` header values into one comma-separated list in request order and uses the Nth entry counted from the right. Entries to its left are client-supplied and never read. If the list has fewer than N entries, or the Nth entry is not a valid IP address, the socket address is used.

Unset or `0` means off. A non-integer or a value above 4 stops startup with `invalid configuration value for LOCALCHAT_TRUSTED_PROXY_HOPS: expected an integer from 0 through 4`, and any value above 0 in local mode stops startup with `invalid configuration value for LOCALCHAT_TRUSTED_PROXY_HOPS: expected 0 or unset in local mode`. `render.yaml` leaves it unset.

Set N only after logging `X-Forwarded-For` on a non-production Render service to see how many entries Render's proxy appends. Render's documentation does not state this.

`LOCALCHAT_ALLOWED_HOSTS` must stay unset in hosted mode. Hosted upgrades are authorized by the Public_Origin alone, so any non-blank value stops startup with `invalid configuration value for LOCALCHAT_ALLOWED_HOSTS: expected unset or blank in hosted mode`. `render.yaml` does not set it.

## LocalChat TUI as a local binary

LocalChat TUI is distributed as a local binary only:

```sh
cargo build --release -p localchat-tui
```

Copy `target/release/localchat-tui` (`localchat-tui.exe` on Windows) to the device. It embeds its logo and needs no other files. It reads the same `LOCALCHAT_*` variables in local mode; `--bind` and `--port` override `LOCALCHAT_BIND_ADDR` and `PORT`. Set `LOCALCHAT_ALLOWED_HOSTS` on the hosting device to let others join by its host name instead of its IP address.
