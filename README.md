<h1 align="center">LocalChat</h1>
<p align="center"><i><a href="https://localsend.org/">LocalSend</a>, but for chatting</i></p>
<div align="center">
  <a href="https://kiroween.devpost.com/"><img src="https://img.shields.io/badge/Kiroween_2026-9046ff?style=for-the-badge" alt="Kiroween 2026"></a>
  <a href="https://rust-lang.org/"><img src="https://img.shields.io/badge/Built_with_Rust-000?style=for-the-badge&logo=rust" alt="Built with Rust"></a>
  <a href="https://ratatui.rs/"><img src="https://img.shields.io/badge/Powered_by_Ratatui-000?style=for-the-badge&logo=ratatui" alt="Powered by Ratatui"></a>
  <a href="https://rocket.rs/"><img src="https://img.shields.io/badge/Powered_by_Rocket-D33847?style=for-the-badge&logo=rocket&logoColor=white" alt="Powered by Rocket"></a>
</div>

> **Status: early development.** The shared foundation crate `skeleton-core` is built and tested (foundation tasks 1-5). The server, terminal and web crates and both apps are empty shells: neither app can create or join a session yet. Anything not built is marked *(planned)*. The plan lives in [AGENTS.md](AGENTS.md), [.kiro/steering](.kiro/steering) and [.kiro/specs/localchat-foundation](.kiro/specs/localchat-foundation).

## What it is

LocalChat lets people create or join temporary chat sessions with a six-digit PIN. Sessions live in memory only and end when the session ends. Product features, and how far each one is:

- Real-time chat with bounded recent history: rules built in `skeleton-core`; no app uses them yet
- Random display names like `brave-otter-42`, which you can edit: built in `skeleton-core`; no app uses them yet
- Tic-tac-toe: rules built in `skeleton-core`; playable in LocalChat TUI; LocalChat Web *(planned)*
- File sharing, only if the receiver accepts: transfer rules and events defined in `skeleton-core`, disabled by default; no upload or download code *(planned)*
- Nearby sessions, in the TUI only, and only if you turn it on *(planned)*

## Two products, two realms

| Product | Where it runs | Session type | State |
| --- | --- | --- | --- |
| LocalChat TUI (`apps/localchat-tui`) | Your own device, as a local binary | Local network session | Empty `main` *(planned)* |
| LocalChat Web (`apps/localchat-web`) | Render | Hosted web session (public demo) | Empty `main` *(planned)* |

> Hosted web sessions are separate from local network sessions. This service does not discover, connect to, or relay messages to sessions running on your local network.

## How it works

One [Rust] workspace with a shared foundation and two apps ([Ratatui] and [Rocket]):

![LocalChat Architecture](https://github.com/user-attachments/assets/ae95ab73-807d-48c6-bf48-940810c550d0)

*The picture may show older names. The names below are the real ones.*

**Crates** (`crates/`):

- `skeleton-core`: protocol (version 1 events and JSON codec), display names, sessions, PIN generation, chat, tic-tac-toe, rate limits, transfer rules. Built.
- `skeleton-server`: shared server parts. Empty crate *(planned)*.
- `skeleton-tui`: shared [Ratatui] parts. Empty crate *(planned)*.
- `skeleton-web`: shared web parts. Empty crate *(planned)*.

**Apps** (`apps/`), each with an empty `main` today:

- `localchat-tui`: terminal app, will host or join local network sessions *(planned)*
- `localchat-web`: browser app, will be served by [Rocket] *(planned)*

Dependencies, [Rocket], [Ratatui] and [Clap] are not added to any manifest yet. Only `serde`, `serde_json`, `subtle` and `thiserror` are used.

## Usage *(planned)*

Neither binary does anything yet: both `main` functions are empty. Nothing uses [Clap] yet. The plan is `create`, `join` and `discover` commands for the TUI and a `--web` switch; exact flags are not decided.

Web endpoints named in the plan, none built:

- `/healthz`: health check
- `/api/events`: WebSocket event stream for creating or joining a session
- `/api/sessions/<session>/events`: WebSocket event stream
- `/api/sessions/<session>/files/<transfer>/upload`: file upload, with a one-time token
- `/docs/`: documentation site

## Development

Prerequisite: [Rust]. [Zola] is needed only to build the documentation.

These work today:

```sh
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --workspace
```

`cargo run -p localchat-tui` and `cargo run -p localchat-web` compile and exit at once, because `main` is empty.

Documentation source is in [docs/](docs/). Build it with [Zola]:

```sh
zola build --root docs --output-dir <some-folder>
```

`render.yaml` does not exist yet *(planned)*. The planned build command writes into `apps/localchat-web/public/docs`.

## Legal

### Declaration

LocalChat is an independent implementation inspired by [LocalSend], an open-source cross-platform local file-sharing application. LocalChat is not a reproduction, fork, nor extension of the original application of LocalSend and doesn't affiliate with LocalSend and its maintainers.

The plan is to record any LocalSend material in a `DECLARATION.md` at the repository root and in `docs/` *(planned, these files do not exist yet)*. The rules are in [.kiro/steering/localsend-attribution.md](.kiro/steering/localsend-attribution.md).

Third-party licenses and asset credits: [docs/THIRD_PARTY_LICENSES.md](docs/THIRD_PARTY_LICENSES.md), [docs/ASSET_ATTRIBUTION.md](docs/ASSET_ATTRIBUTION.md).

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
