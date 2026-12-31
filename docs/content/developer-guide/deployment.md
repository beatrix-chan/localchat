+++
title = "Deployment"
weight = 6
+++

The Public Demo is the limited, hosted web session deployment of LocalChat Web on Render. Only `apps/localchat-web` is deployed. LocalChat TUI is never deployed. The repository holds its configuration, `render.yaml`, and LocalChat Web supports hosted mode. Whether a Render service exists, and that the Blueprint builds there, is not verified *(planned)*. Hosted web sessions are separate from local network sessions. This service does not discover, connect to, or relay messages to sessions running on your local network.

## Service, build and start

`render.yaml` at the repository root defines one web service:

| Setting | Value |
| --- | --- |
| Name, runtime, plan | `localchat-web`, native Rust (no Docker), `free` |
| Root directory | Repository root (the default), so the shared crates in `crates/` build |
| Auto deploy | Off (`autoDeployTrigger: "off"`) |
| Build | Pulls git submodules (the docs theme), downloads Zola `v0.23.6` into `.render/zola`, checks its SHA-256, builds the docs into `apps/localchat-web/public/docs`, then runs `cargo build --release -p localchat-web`. If the docs step fails, the build prints `WARNING: docs build skipped` and still builds the binary. |
| Start | `./target/release/localchat-web` |
| Health check | `/healthz` |
| Build filter | `apps/localchat-web/**`, `crates/**`, `docs/**`, `Cargo.toml`, `Cargo.lock`, `render.yaml` |

`GET /healthz` answers `200 ok` while serving and `503 shutting down` during graceful shutdown. The server reads the port from `PORT`, which Render provides.

## Environment variables

`render.yaml` sets these:

| Variable | Value in `render.yaml` |
| --- | --- |
| `LOCALCHAT_ENV` | `demo` (hosted mode) |
| `LOCALCHAT_BIND_ADDR` | `0.0.0.0` |
| `LOCALCHAT_PUBLIC_URL` | `https://localchat-demo.onrender.com` |
| `LOCALCHAT_TRUSTED_PROXY_HOPS` | `1` |
| `LOCALCHAT_DISCOVERY_ENABLED` | `false` |
| `LOCALCHAT_PUBLIC_SESSIONS_ENABLED` | `true` |
| `LOCALCHAT_FILE_TRANSFER_ENABLED` | `false` |

In hosted mode (`LOCALCHAT_ENV=demo`) the code requires `PORT` and an `https` `LOCALCHAT_PUBLIC_URL`, accepts only `0.0.0.0` as the bind address, accepts only `false` for `LOCALCHAT_DISCOVERY_ENABLED`, and rejects a non-blank `LOCALCHAT_ALLOWED_HOSTS`. `LOCALCHAT_PUBLIC_SESSIONS_ENABLED`, `LOCALCHAT_FILE_TRANSFER_ENABLED` and `LOCALCHAT_TRUSTED_PROXY_HOPS` default to `false`, `false` and `0` (off) when unset. With public sessions off, Create session does not work.

The limits (`LOCALCHAT_MAX_*` and `*_SECS`) and all other names are in `crates/skeleton-server/src/config/keys.rs`, and the defaults are in `crates/skeleton-server/src/config/defaults.rs`. LocalChat TUI reads the same names for its embedded server, and LocalChat Web for its service. The application does not read `RUST_LOG`.

File transfer is not available to users yet: the server has upload and download routes, but neither application offers file transfer. When `LOCALCHAT_FILE_TRANSFER_ENABLED` is `true`, `LOCALCHAT_TRANSFER_DIR` must be an absolute directory outside any served directory. The server creates it at startup, keeps a lock file (`.localchat-transfer.lock`) in it, and removes temporary files (`upload-<hex>.part`) left by a crash unless another running server holds the lock. A download whose client stops reading keeps its connection open until the client disconnects or the server shuts down, even after the transfer expires and its file is deleted.

## Documentation at `/docs/`

LocalChat Web serves the Zola output from `apps/localchat-web/public/docs` at `/docs/`. The mount exists in `apps/localchat-web/src/web.rs`. If that directory has not been built, `/docs/` answers 404. Build it from the `docs/` directory:

```sh
zola build --output-dir ../apps/localchat-web/public/docs --force
```

`docs/zola.toml` sets `base_url = "https://localchat-demo.onrender.com/docs/"`. It matches the host of `LOCALCHAT_PUBLIC_URL` in `render.yaml`.

## Hosted mode limits

LAN discovery is off. State is in memory only and is removed when the process restarts or a session ends. The Public Demo does not connect to LocalChat TUI sessions and does not store chat, participant, game or file data. It is not private, end-to-end encrypted, or peer-to-peer. The steering says nothing about free-plan sleep behaviour, so this page does not either.

## Deploy checklist *(planned)*

Nothing below has been done. Each step needs your approval.

1. Creating or changing `render.yaml` needs separate approval. It already exists.
2. Deploying to a live Render service needs approval. Create the service from the Blueprint.
3. Confirm the real service URL. Set `LOCALCHAT_PUBLIC_URL` to it, and update `base_url` in `docs/zola.toml`.
4. Confirm how many `X-Forwarded-For` entries Render appends (see below), or change `LOCALCHAT_TRUSTED_PROXY_HOPS`.
5. Confirm that public session creation should be on (`LOCALCHAT_PUBLIC_SESSIONS_ENABLED=true` in `render.yaml`).
6. After deploy, open `/healthz` and `/docs/`, and start a session over HTTPS.

The server derives the Public_Origin from `LOCALCHAT_PUBLIC_URL` (scheme, host, and port; the path is ignored). In hosted mode it accepts WebSocket upgrades only from that origin, and every other upgrade gets `403 Forbidden`. Without the variable, startup fails with `invalid configuration value for LOCALCHAT_PUBLIC_URL: expected an https URL; required in hosted mode`. See [Security](@/developer-guide/security.md).
## Client IP behind Render's proxy

Requester-scoped rate limits (WebSocket connections, session creation, PIN attempts, and joins) are keyed by the client IP. By default that is the TCP socket address, and `X-Forwarded-For` and other forwarding headers are ignored. Behind Render's proxy, every client then shares the proxy's budget.

`LOCALCHAT_TRUSTED_PROXY_HOPS=N` changes this in hosted mode only. N is the number of proxies Render places in front of the service, from 1 through 4. The server joins all `X-Forwarded-For` header values into one comma-separated list in request order and uses the Nth entry counted from the right. Entries to its left are client-supplied and never read. If the list has fewer than N entries, or the Nth entry is not a valid IP address, the socket address is used.

Unset or `0` means off. A non-integer or a value above 4 stops startup with `invalid configuration value for LOCALCHAT_TRUSTED_PROXY_HOPS: expected an integer from 0 through 4`, and any value above 0 in local mode stops startup with `invalid configuration value for LOCALCHAT_TRUSTED_PROXY_HOPS: expected 0 or unset in local mode`.

`render.yaml` sets it to `1`. A comment there records a test on a non-production Render service (2026-12-04) in which a spoofed `X-Forwarded-For` value arrived with one entry appended. Render's documentation does not state this; re-test if Render's proxy setup changes.

`LOCALCHAT_ALLOWED_HOSTS` must stay unset in hosted mode. Hosted upgrades are authorized by the Public_Origin alone, so any non-blank value stops startup with `invalid configuration value for LOCALCHAT_ALLOWED_HOSTS: expected unset or blank in hosted mode`. `render.yaml` does not set it.

## LocalChat TUI as a local binary

LocalChat TUI is distributed as a local binary only:

```sh
cargo build --release -p localchat-tui
```

Copy `target/release/localchat-tui` (`localchat-tui.exe` on Windows) to the device. It embeds its logo and needs no other files. It reads the same `LOCALCHAT_*` variables in local mode; `--bind` and `--port` override `LOCALCHAT_BIND_ADDR` and `PORT`. Set `LOCALCHAT_ALLOWED_HOSTS` on the hosting device to let others join by its host name instead of its IP address.
