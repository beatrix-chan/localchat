<h1 align="center">LocalChat</h1>
<p align="center"><i><a href="https://localsend.org/">LocalSend</a>, but for chatting</i></p>
<div align="center">
  <a href="https://kiroween.devpost.com/"><img src="https://img.shields.io/badge/Kiroween_2026-9046ff?style=for-the-badge" alt="Kiroween 2026"></a>
  <a href="https://rust-lang.org/"><img src="https://img.shields.io/badge/Built_with_Rust-000?style=for-the-badge&logo=rust" alt="Built with Rust"></a>
  <a href="https://ratatui.rs/"><img src="https://img.shields.io/badge/Powered_by_Ratatui-000?style=for-the-badge&logo=ratatui" alt="Powered by Ratatui"></a>
  <a href="https://rocket.rs/"><img src="https://img.shields.io/badge/Powered_by_Rocket-D33847?style=for-the-badge&logo=rocket&logoColor=white" alt="Powered by Rocket"></a>
</div>

> **Status: early development.** The shared foundation is built and tested: `skeleton-core`, `skeleton-server`, `skeleton-tui` and `skeleton-web`, plus both apps (foundation tasks 1-14; the optional property and integration tests are not written). Chat, PIN sessions with host approval, and tic-tac-toe work in both apps. Nearby sessions (TUI) work when you turn on discovery. The documentation site builds with Zola and is served at `/docs/` by LocalChat Web, and `render.yaml` is the Render Blueprint, but nothing is deployed yet. File transfer works in both apps and is off by default. Anything not built is marked *(planned)*. The plan lives in [AGENTS.md](AGENTS.md), [.kiro/steering](.kiro/steering) and [.kiro/specs/localchat-foundation](.kiro/specs/localchat-foundation).

## What it is

LocalChat lets people create or join temporary chat sessions with a six-digit PIN. Sessions live in memory only and end when the session ends. Product features, and how far each one is:

- Real-time chat with bounded recent history: built in both apps
- Random display names like `brave-otter-42`, which you can edit: built in both apps
- Six-digit PIN sessions with host approval of joins: built in both apps
- Tic-tac-toe: built in both apps
- File sharing, only if the receiver accepts: built in both apps, off by default. Set `LOCALCHAT_FILE_TRANSFER_ENABLED=true` and an absolute `LOCALCHAT_TRANSFER_DIR` on the server. Known limits: events missed during a reconnect are not replayed, LocalChat Web sends no SHA-256, and local network transfers are unencrypted HTTP. See [File sharing](docs/content/user-manual/file-sharing.md)
- Nearby sessions, in the TUI only, off by default: built. Set `LOCALCHAT_DISCOVERY_ENABLED=true` and the TUI finds sessions on your current network over mDNS. It needs a non-loopback IPv4 interface; otherwise the screen says it is not available

## Two products, two realms

| Product | Where it runs | Session type | State |
| --- | --- | --- | --- |
| LocalChat TUI (`apps/localchat-tui`) | Your own device, as a local binary | Local network session | Built: runs the terminal app and an embedded local server |
| LocalChat Web (`apps/localchat-web`) | Your device for development; the Render public demo is *(planned)*, with `render.yaml` ready | Hosted web session (public demo) | Built: Rocket server serving the browser app and the documentation at `/docs/` |

> Hosted web sessions are separate from local network sessions. This service does not discover, connect to, or relay messages to sessions running on your local network.

## How it works

One [Rust] workspace with a shared foundation and two apps ([Ratatui] and [Rocket]):

![LocalChat Architecture](https://github.com/user-attachments/assets/ae95ab73-807d-48c6-bf48-940810c550d0)

*The picture may show older names. The names below are the real ones.*

**Crates** (`crates/`):

- `skeleton-core`: protocol (version 1 events and JSON codec), display names, sessions, PIN generation, chat, tic-tac-toe, rate limits, transfer rules, and the product parity checks.
- `skeleton-server`: shared server parts: validated `LOCALCHAT_*` configuration, in-memory session registry, [Rocket] app with `/healthz` and WebSocket routes, Origin and Host checks, session expiry and shutdown, a discovery abstraction with an mDNS adapter for Nearby sessions, and redacted `tracing` logs.
- `skeleton-tui`: shared [Ratatui] parts: app model and reducer, key map, layout, widgets, help overlay, and the Nearby sessions screen.
- `skeleton-web`: shared browser parts: the HTML shell, plain ES modules (no framework or bundler), endpoint helpers and the responsive layout rule.

**Apps** (`apps/`):

- `localchat-tui`: terminal app. It hosts a local network session with an embedded server, or joins one over WebSocket.
- `localchat-web`: browser app, served by [Rocket] for hosted web sessions only.

## Usage

### LocalChat TUI

```sh
cargo run -p localchat-tui -- [OPTIONS] [COMMAND]
```

The app first asks you to confirm your display name. With no command you choose Create session or Join session in the app. The PIN is never a command-line argument: you type it in the app.

Commands:

- `create`: create a local network session right after you confirm your name
- `join <HOST>`: open Join session for `HOST`, such as `192.168.1.20:8787` (port defaults to 8787)

Options (work with or without a command):

- `--bind <IP>`: address the local server listens on (default `127.0.0.1`, reachable from this device only; use `0.0.0.0` or your LAN address to let others join)
- `--port <PORT>`: port the local server listens on (default `8787`, range 1-65535)
- `--utc-offset <OFFSET>`: show chat times at this offset from UTC, such as `+02:00` or `-05:30` (default UTC)
- `-h`, `--help`: print help
- `-V`, `--version`: print the version

`--bind` and `--port` override `LOCALCHAT_BIND_ADDR` and `PORT`. Other limits come from `LOCALCHAT_*` environment variables, which the server validates at start.

### LocalChat Web

```sh
cargo run -p localchat-web
```

It has no command-line flags. It reads the same `LOCALCHAT_*` environment variables and `PORT` (default address `127.0.0.1:8787`), then serves the browser app at `/`.

Endpoints built:

- `/`: the browser app
- `/docs/`: the documentation site, once built into `apps/localchat-web/public/docs` (see [Development](#development))
- `/healthz`: health check
- `/api/events`: WebSocket event stream for creating or joining a session
- `/api/sessions/<session>/events`: WebSocket event stream

With file transfer enabled (off by default), the server also serves `POST /api/sessions/<session>/files/<transfer>/upload` and `.../download`.
## Development

Prerequisite: [Rust]. [Zola] is needed only to build the documentation.

These work:

```sh
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --workspace
```

Run the apps as shown in [Usage](#usage). To try the TUI on one machine, run `cargo run -p localchat-tui -- create` in one terminal and `cargo run -p localchat-tui -- join 127.0.0.1:8787` in another.

Documentation source is in [docs/](docs/); TUI internals are in [docs/content/developer-guide/tui.md](docs/content/developer-guide/tui.md). The theme is a git submodule (`git submodule update --init`). Build it with [Zola]:

```sh
cd docs
zola build --output-dir ../apps/localchat-web/public/docs --force
```

LocalChat Web serves the build output at `/docs/`. `render.yaml` runs the same build for the Public Demo.

## Legal

### Declaration

LocalChat is an independent implementation inspired by [LocalSend], an open-source cross-platform local file-sharing application. LocalChat is not a reproduction, fork, nor extension of the original application of LocalSend and doesn't affiliate with LocalSend and its maintainers.

Any LocalSend material is recorded in [DECLARATION.md](DECLARATION.md) and [docs/content/legal/DECLARATION.md](docs/content/legal/DECLARATION.md). The rules are in [.kiro/steering/localsend-attribution.md](.kiro/steering/localsend-attribution.md).

Third-party licenses and asset credits: [docs/content/legal/THIRD_PARTY_LICENSES.md](docs/content/legal/THIRD_PARTY_LICENSES.md), [docs/content/legal/ASSET_ATTRIBUTION.md](docs/content/legal/ASSET_ATTRIBUTION.md).

We deeply respect the original developers and maintainers of [LocalSend] who created such an amazing product. If LocalChat is ever requested to be taken down by the original developer (Tien Nam Do) of [LocalSend], the source code and any deployed material will be taken down immediately **without any further questions asked**.

LocalChat is also [licensed](#license) under Apache License, Version 2.0 in respect to LocalSend.
### License

Copyright 2026 Beatrix Chan

Licensed under the Apache License, Version 2.0 (the "License");
you may not use this file except in compliance with the License.
You may obtain a copy of the License at

> https://www.apache.org/licenses/LICENSE-2.0

Unless required by applicable law or agreed to in writing, software
distributed under the License is distributed on an "AS IS" BASIS,
WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
See the License for the specific language governing permissions and
limitations under the License.
  
[Rust]: https://rust-lang.org/
[Ratatui]: https://ratatui.rs/
[Rocket]: https://rocket.rs/
[LocalSend]: https://localsend.org/
[Clap]: https://docs.rs/clap/
[Zola]: https://www.getzola.org/
