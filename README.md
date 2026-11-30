<h1 align="center">LocalChat</h1>
<p align="center"><i><a href="https://localsend.org/">LocalSend</a>, but for chatting</i></p>
<div align="center">
  <a href="https://kiroween.devpost.com/"><img src="https://img.shields.io/badge/Kiroween_2026-9046ff?style=for-the-badge" alt="Kiroween 2026"></a>
  <a href="https://rust-lang.org/"><img src="https://img.shields.io/badge/Built_with_Rust-000?style=for-the-badge&logo=rust" alt="Built with Rust"></a>
  <a href="https://ratatui.rs/"><img src="https://img.shields.io/badge/Powered_by_Ratatui-000?style=for-the-badge&logo=ratatui" alt="Powered by Ratatui"></a>
  <a href="https://rocket.rs/"><img src="https://img.shields.io/badge/Powered_by_Rocket-D33847?style=for-the-badge&logo=rocket&logoColor=white" alt="Powered by Rocket"></a>
</div>

## How it works

One [Rust] workspace with a shared protocol and server, plus two clients ([Ratatui] and [Rocket]):

![LocalChat Architecture](https://github.com/user-attachments/assets/ae95ab73-807d-48c6-bf48-940810c550d0)

**Components**:

- `localchat-core`: Protocol types, session, game, validation
- `localchat-server`: HTTP routes, WebSocket event stream, LAN discovery, file transfer
- `localchat-tui`: Interactive terminal client (powered by [Ratatui])
- `localchat-web`: Browser chat and game interface (powered by [Rocket])
- `localchat`: CLI entry point (`--create`, `--join`, `--web`)

## Usage

### CLI

- Launch server and TUI client
  ```sh
  localchat
  ```
- Start a private session
  ```sh
  localchat --create "Alice's room"
  ```
  Output: *6-digit pin*
- Join a known session
  ```sh
  localchat --join 123456
  ```
  Output: *Chat interface/Error message*
- Discovery nearby session
  ```sh
  localchat discover
  ```
  Output: *a grid of nearby online LocalChat users*
- Browser-accessible server and client
  ```sh
  localchat --web
  ```
  Output:
  ```sh
  LocalChat is running:
    Local: http://127.0.0.1:8787
    Network: http://192.168.1.42:8787
  ```

### Browser

Browser layout is similar to the TUI's, but everything is more accessible and visually-friendly.

### API

[Rocket] handles both the server API and web UI. It supports the following API endpoints:

`GET /`
: web client

`POST /api/sessions`
: Create session

`POST /api/sessions/:id/join`
: Join using PIN or discovery

`GET /api/sessions/:id/events`
: WebSocket event stream

`POST /api/sessions/:id/messages`
: Optional fallback for sending chat

`POST /api/sessions/:id/game/move`
: Submit a game move

`POST /api/sessions/:id/files`
: Request or upload a file

`GET /api/sessions/nearby`
: List discoverable sessions

## Legal

### Declaration

LocalChat is an independent implementation inspired by [LocalSend], an open-source cross-platform local file-sharing application. LocalChat is not a reproduction, fork, nor extension of the original application of LocalSend and doesn't affiliate with LocalSend and its maintainers. Any LocalSend source code and copyrighted material are properly declared and attributed by a `DECLARATION.md` file at both the [root](/DECLARATION.md) and the [documentation](/docs/DECLARATION.md). You may learn more how this was handled by Kiro [here](/AGENTS.md#localsend-attribution-and-declaration).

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
