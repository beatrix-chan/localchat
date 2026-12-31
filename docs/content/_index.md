+++
title = "LocalChat"
description = "Temporary chat sessions with a six-digit PIN. Sessions live in memory only. Built in Rust."
sort_by = "weight"

[extra.devlab.home]
layout = "wide"

[[extra.devlab.home.blocks]]
type = "hero"
eyebrow = "Rust | Ratatui | Rocket"
actions = [
    { label = "Start using LocalChat", path = "@/user-manual/getting-started.md" },
    { label = "Learn how LocalChat was built", path = "@/developer-guide/_index.md" },
]

[[extra.devlab.home.blocks]]
type = "features"
items = [
    { title = "LocalChat TUI", description = "A terminal app for local network sessions. You host from your own device, and others on your network join with a PIN.", path = "@/user-manual/localchat-tui.md" },
    { title = "LocalChat Web", description = "A browser app for hosted web sessions, kept separate from local network sessions.", path = "@/user-manual/localchat-web.md" },
    { title = "Chat and games", description = "Real-time chat, host approval of every join, and Tic-tac-toe, in both apps.", path = "@/user-manual/chatting.md" },
]

[[extra.devlab.home.blocks]]
type = "workflow"
title = "Quick start: LocalChat TUI"
description = "Chat with someone on the same network in a few minutes."
items = [
    { title = "Install Rust and get the code", description = "Install Rust, then clone the repository.", path = "@/developer-guide/development-setup.md" },
    { title = "Host a session", description = "Run the create command below. The PIN appears in the header, and only the host sees it." },
    { title = "Share the PIN", description = "Others run the join command with your address and type the PIN. You approve each join request.", path = "@/user-manual/creating-and-joining.md" },
    { title = "Chat", description = "Type a message and press Enter. Press F1 for help and Ctrl+C to quit.", path = "@/user-manual/localchat-tui.md" },
]

[[extra.devlab.home.blocks]]
type = "content"

[[extra.devlab.home.blocks]]
type = "cta"
title = "Build on LocalChat"
description = "Read how the shared crates, the terminal app and the web app fit together."
actions = [
    { label = "Developer guide", path = "@/developer-guide/_index.md" },
    { label = "Architecture", path = "@/developer-guide/architecture.md", style = "secondary" },
]
+++

**Status: early development.** The shared crates are built. LocalChat TUI can create and join local network sessions and chat, and LocalChat Web can create and join hosted web sessions and chat in a browser. Both apps have Tic-tac-toe. Both apps have optional file sharing, off by default. The Render public demo is not available yet *(planned)*. Pages say plainly what is built and what is planned.

## Quick start commands

You need [Rust](https://rust-lang.org/tools/install/) and Git. On the host's device:

```sh
git clone https://github.com/beatrix-chan/localchat.git
cd localchat
cargo run -p localchat-tui -- --bind 0.0.0.0 create
```

`--bind 0.0.0.0` lets other devices on your network reach you. Without it the server listens on `127.0.0.1`, which only your own device can reach. On each other device, use the host's address and type the PIN in the app:

```sh
cargo run -p localchat-tui -- join 192.168.1.42:8787
```

Run `cargo run -p localchat-tui -- --help` for every option. See [LocalChat TUI](@/user-manual/localchat-tui.md) for screens and shortcuts, and [Troubleshooting](@/user-manual/troubleshooting.md) if a join fails.

{% <devlab.cards> %}
{% <devlab.card title="User manual" href="@/user-manual/_index.md"> %}
For people who want to use LocalChat.
{% </devlab.card> %}
{% <devlab.card title="Developer guide" href="@/developer-guide/_index.md"> %}
For contributors or developers who want to build a similar project.
{% </devlab.card> %}
{% </devlab.cards> %}

{% <devlab.callout type="info" title="Note"> %}
Hosted web sessions are separate from local network sessions. This service does not discover, connect to, or relay messages to sessions running on your local network.
{% </devlab.callout> %}
