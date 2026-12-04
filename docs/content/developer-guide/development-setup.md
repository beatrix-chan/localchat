+++
title = "Development setup"
weight = 2
+++

{% <devlab.steps> %}
1. Install [Rust](https://rust-lang.org/tools/install/) and [Git](https://git-scm.com/) &nbsp; {{<devlab.badge text="Required" tone="warning" />}}
2. Install [Zola](https://www.getzola.org/documentation/getting-started/installation/) &nbsp; {{<devlab.badge text="Optional" tone="info" />}}
3. Clone the soure code
    ```sh
    git clone https://github.com/beatrix-chan/localchat.git
    ```
4. `cd` into project directory
    ```sh
    cd localchat
    ```
5. Build the project
    ```sh
    cargo build --workspace
    cargo fmt --all
    cargo clippy --workspace --all-targets -- -D warnings
    cargo test --workspace
    ```
{% </devlab.steps> %}

<br>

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

To host for other devices on your network, add `--bind 0.0.0.0` (or your LAN address). `--port` changes the port. Joiners on other devices should type the host's IP address, such as `192.168.1.42:8787`. To let them join by host name instead, list that name on the host's side:

{% <devlab.tabs sync="local-shell" label="Join by host name"> %}
{% <devlab.tab name="macOS" value="macos" selected={true}> %}
```zsh
LOCALCHAT_ALLOWED_HOSTS=laptop.local cargo run -p localchat-tui -- --bind 0.0.0.0 create
```
{% </devlab.tab> %}
{% <devlab.tab name="Linux" value="linux" selected={true}> %}
```bash
LOCALCHAT_ALLOWED_HOSTS=laptop.local cargo run -p localchat-tui -- --bind 0.0.0.0 create
```
{% </devlab.tab> %}
{% <devlab.tab name="Windows" value="windows"> %}
```powershell
$env:LOCALCHAT_ALLOWED_HOSTS = "laptop.local"; cargo run -p localchat-tui -- --bind 0.0.0.0 create
```
{% </devlab.tab> %}
{% </devlab.tabs> %}

Without it, a join to `laptop.local:8787` fails because the server answers the WebSocket upgrade with `403 Forbidden`.

Server limits come from the `LOCALCHAT_*` environment variables read by `skeleton-server`; `LOCALCHAT_ENV=demo` is rejected because hosted mode serves hosted web sessions only.

Both instances on one machine share the same saved display name file; duplicate names are allowed and shown with a short participant ID.

## Run LocalChat Web

New hosted web sessions are off unless `LOCALCHAT_PUBLIC_SESSIONS_ENABLED=true`, so turn it on to try Create session:

{% <devlab.tabs sync="local-shell" label="Run LocalChat web"> %}
{% <devlab.tab name="macOS" value="macos" selected={true}> %}
```zsh
LOCALCHAT_PUBLIC_SESSIONS_ENABLED=true cargo run -p localchat-web
```
{% </devlab.tab> %}
{% <devlab.tab name="Linux" value="linux" selected={true}> %}
```bash
LOCALCHAT_PUBLIC_SESSIONS_ENABLED=true cargo run -p localchat-web
```
{% </devlab.tab> %}
{% <devlab.tab name="Windows" value="windows"> %}
```powershell
$env:LOCALCHAT_PUBLIC_SESSIONS_ENABLED = "true"; cargo run -p localchat-web
```
{% </devlab.tab> %}
{% </devlab.tabs> %}

Open `http://127.0.0.1:8787/`. To try a session alone, use a second browser profile or a private window for the joiner, because both tabs of one profile share the saved display name. The server reads the same `LOCALCHAT_*` variables as LocalChat TUI; `LOCALCHAT_BIND_ADDR` and `PORT` change the listener, and `LOCALCHAT_ENV=demo` selects hosted mode, which requires `PORT` and an `https` `LOCALCHAT_PUBLIC_URL`, and binds `0.0.0.0`.

Open the page at the server's own address. In local mode the server accepts a WebSocket upgrade only when its `Host` is an IP address, `localhost`, or a name in `LOCALCHAT_ALLOWED_HOSTS`, and its `Origin` is absent or has the same host and port as `Host`. So `http://127.0.0.1:8787/`, `http://localhost:8787/`, and `http://192.168.1.42:8787/` all work, `http://laptop.local:8787/` works only with `LOCALCHAT_ALLOWED_HOSTS=laptop.local`, and a page served from another origin gets `403 Forbidden`. In hosted mode only the origin of `LOCALCHAT_PUBLIC_URL` is accepted, so a hosted-mode server cannot be tried through `http://127.0.0.1` unless a proxy serves it at that public URL. See [Security](@/developer-guide/security.md).

The page loads daisyUI 5 and the Tailwind CSS 4 browser runtime from jsDelivr, so full styling needs internet access. Layout, focus outlines, and behavior come from `apps/localchat-web/style.css` and the embedded modules, which the server serves itself.

## Release binaries

```sh
cargo build --release -p localchat-tui
cargo build --release -p localchat-web
```

The binaries are `target/release/localchat-tui` and `target/release/localchat-web` (`.exe` on Windows). Each embeds its own assets, so it needs no other files.

## Docs

Run Zola from `docs/`, where `zola.toml` lives:

```sh
cd docs
zola serve
zola check
zola build --output-dir ../apps/localchat-web/public/docs --force
```

The build writes into `apps/localchat-web/public/docs`, which LocalChat Web serves at `/docs/`.
