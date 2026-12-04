---
inclusion: auto
name: localchat-documentation
description: LocalChat user manual, developer guide, Zola site structure, documentation build, and documentation accuracy requirements.
---

# Documentation

Load this guidance when creating or changing documentation, setup instructions, protocol references, user-facing help, or the Zola site. TUI-native help requirements are in `tui.md`.

## Documentation

LocalChat has two documentation surfaces:

1. **In-app TUI documentation** — rendered directly by Ratatui.
2. **Zola documentation site** — served by LocalChat Web at `/docs/`.

They serve different purposes and must not be treated as the same implementation.

## Zola documentation site

Use Zola for the web documentation. Zola is a fast, single-binary static-site generator
with a built-in template engine and CLI.

Place the documentation source under:

```text
docs/
├── config.toml
├── content/
│   ├── _index.md
│   ├── user-manual/
│   │   ├── _index.md
│   │   ├── getting-started.md
│   │   ├── display-names.md
│   │   ├── localchat-tui.md
│   │   ├── localchat-web.md
│   │   ├── creating-and-joining.md
│   │   ├── chatting.md
│   │   ├── tic-tac-toe.md
│   │   ├── file-sharing.md
│   │   └── troubleshooting.md
│   └── developer-guide/
│       ├── _index.md
│       ├── architecture.md
│       ├── development-setup.md
│       ├── protocol.md
│       ├── debugging.md
│       ├── testing.md
│       ├── deployment.md
│       └── security.md
├── static/
└── templates/
```

Build the site into the LocalChat Web static-assets directory:

```bash
cd docs && zola build --output-dir ../apps/localchat-web/public/docs --force
```

Serve the generated output through Rocket:

```rust
use rocket::fs::FileServer;

rocket::build()
    .mount("/", routes![...])
    .mount("/docs", FileServer::from("public/docs"))
```

The documentation must be available at:

```text
[https://localchat-web.onrender.com/docs/](https://localchat-web.onrender.com/docs/)
```

*`https://localchat-web.onrender.com` is a placeholder for the actual Render service URL at the moment.*

Set Zola’s `base_url` to match the deployed documentation path:

```toml
# docs/config.toml
base_url = "https://localchat-web.onrender.com/docs/"
```

For local development, use:

```bash
cd docs && zola serve --base-url http://127.0.0.1:8787/docs/
```

### User manual

The user manual is for people using LocalChat, not people modifying it.

It must include:

- What LocalChat is and what “ephemeral chat” means
- System requirements and supported platforms
- Getting started: install, launch, choose or edit a display name, create a session, share a PIN, and join a session.
- Display names, regeneration, editing, duplicates, and privacy expectations
- LocalChat TUI and LocalChat Web
- Local network sessions and hosted web sessions
- Nearby-session discovery and host approval
- Chatting, presence, and leaving a session
- Playing tic-tac-toe
- Sending and receiving files, including consent and safety guidance
- Keyboard shortcuts for the TUI
- Browser interface instructions for LocalChat Web
- Troubleshooting: firewall, discovery failures, connection loss, and permission issues
- Privacy and security expectations

### Developer guide

The developer guide is for contributors and maintainers.

It must include:

- Repository layout and crate responsibilities
- Development environment setup for Rust and Zola
- How to build and run the TUI and web applications
- How to build and serve the documentation site
- How to run tests, formatting, and linting
- Protocol reference: message envelope, event catalog, error codes, and examples
- Architecture decisions and data-flow diagrams
- Debugging guidance: logs, tracing, WebSocket inspection, common failures, and test sessions.
- Deployment and packaging guidance for local binaries and documentation hosting
- Security model, threat model, limits, and known limitations
- Contribution workflow and release process

### Documentation rules

- Write documentation in Markdown
- Keep user documentation practical and task-oriented
- Keep developer documentation accurate to the current implementation
- Update documentation whenever protocol events, commands, UI behavior, or setup steps change
- Do not document unimplemented features as available. On user-manual pages and the front page, every line that names a planned feature must mark it planned on that same line, preferably with `*(planned)*` (`not available`, `not yet`, `not set up`, and `not deployed` also pass). `FEATURE_INVENTORY` in `crates/skeleton-core/src/parity/documentation.rs` enforces this
- Include runnable command examples
- Include a protocol example for every new event type
- Build the documentation site with Zola
- Serve the generated Zola output through LocalChat Web at `/docs/`
- Do not mix Zola output into the LocalChat Web application UI
- Do not embed the Zola-generated HTML site inside the TUI
