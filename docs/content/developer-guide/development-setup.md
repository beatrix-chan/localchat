+++
title = "Development setup"
+++

Install [Rust](https://rust-lang.org/). Install [Zola](https://www.getzola.org/) only to build these docs.

```sh
cargo build --workspace
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## Run LocalChat TUI

```sh
cargo run -p localchat-tui
cargo run -p localchat-tui -- --help
```

To try a session on one machine, use two terminals:

```sh
# Terminal 1: host on loopback, port 8787
cargo run -p localchat-tui -- create

# Terminal 2: join the first one, then type the PIN shown in terminal 1
cargo run -p localchat-tui -- join 127.0.0.1:8787
```

To host for other devices on your network, add `--bind 0.0.0.0` (or your LAN address). `--port` changes the port. Server limits come from the `LOCALCHAT_*` environment variables read by `skeleton-server`; `LOCALCHAT_ENV=demo` is rejected because hosted mode serves hosted web sessions only.

Both instances on one machine share the same saved display name file; duplicate names are allowed and shown with a short participant ID.

`cargo run -p localchat-web` builds and exits at once: its `main` is still empty.

## Release binary

```sh
cargo build --release -p localchat-tui
```

The binary is `target/release/localchat-tui` (`localchat-tui.exe` on Windows). It embeds its logo, so it needs no other files.

## Docs

```sh
zola serve --root docs
zola build --root docs --output-dir <some-folder>
```

The planned build output is `apps/localchat-web/public/docs`. That folder does not exist and the web app does not serve it yet *(planned)*.
