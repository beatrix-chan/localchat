# LocalChat &mdash; Agent Instructions

LocalChat is a local-network ephemeral chat application written in Rust. It lets people create or join temporary chat sessions using a six-digit PIN or nearby-session discovery. It supports real-time chat, optional file sharing, and small turn-based games such as tic-tac-toe.

This is a monorepo containing a reusable foundation and two separate applications:

1. **LocalChat TUI** &mdash; a local-network, ephemeral terminal chat application.
2. **LocalChat Web** &mdash; a hosted, ephemeral browser chat application deployed to Render.

Both applications are built from the same foundation, but they are separate products with separate session realms. A TUI user cannot join a hosted web session, and a browser user cannot join a local TUI session.

## Product intent

LocalChat lets people create or join temporary chat sessions using a six-digit PIN. It supports real-time chat, optional file sharing, and small turn-based games such as tic-tac-toe.

- Sessions are temporary and in-memory
- Do not persist chat history, files, participant data, or game state beyond the lifetime of a session unless explicitly requested
- The TUI application is intended for people on the same trusted local network
- The web application is intended for browser users connecting to the same hosted Render service
- A six-digit PIN is a convenience code for joining a private session, not a substitute for strong authentication.
- Nearby-session discovery is available only in the TUI application and must be explicit and host-approved
- File sharing is inspired by LocalSend: local-network transfer with explicit receiver consent
- Tic-tac-toe is the first game because it is small, turn-based, and easy to model as protocol events

## Non-goals

Do not build these in the current version:

- Cloud accounts, cloud message storage, or internet relay servers
- End-to-end encryption across the internet
- Persistent message history, contacts, profiles, or cross-device sync
- A general-purpose social network
- Cross-server session routing, cloud discovery, NAT traversal, or public relay infrastructure
- A complex JavaScript frontend framework (such as React, Vue, Svelte, etc.) or build pipeline
- Docker deployment unless a specific need makes it necessary

## Repository layout

```
📦 localchat/
├─ apps/
│  ├─ localchat-tui/                            # Application 1: Local-network terminal chat
│  │  └─ assets/
│  └─ localchat-web/                            # Application 2: Hosted browser chat
│     └─ assets/
├─ crates/
│  ├─ skeleton-core/                            # Shared protocol, identity, sessions, validation
│  ├─ skeleton-server/                          # Shared Rocket/WebSocket server components
│  ├─ skeleton-tui/                             # Shared Ratatui components
│  └─ skeleton-web/                             # Shared web components
├─ docs/                                        # Zola documentation site
│  ├─ user-manual/                              # Shared Ratatui components
│  └─ developer-guide/                          # Shared web components
├─ AGENTS.md
├─ render.yaml
├─ Cargo.toml
├─ LICENSE
└─ README.md
```

### Asset rules

The following assets already exist and must be used where appropriate. Do not create duplicate logo, favicon, or icon assets unless a new assets is explicitly required.

### Asset placement

Keep application-specific assets inside the application that uses them:

```text
apps/localchat-tui/assets/       # TUI-only assets
apps/localchat-web/assets/       # Web-only assets
docs/static/                     # Documentation-site-only assets
```

Do not place shared branding assets in `crates/`. If an asset is genuinely needed by both applications, ask before moving it to a shared location.

### Application boundaries

| Application | Interface | Session realm | Deployment |
| ---- | ---- | ---- | ---- |
| `apps/localchat-tui` | Ratatui terminal | Local network session | Local binary |
| `apps/localchat-web` | Browser | Hosted web session | Render public demo |

The TUI and web applications do not interoperate directly.

```text
LocalChat TUI session realm ≠ LocalChat Web session realm
```

A TUI user cannot join a hosted web session. A browser user cannot join a local network session hosted by another user. A hosted web service must not discover, connect to, relay messages to, or share state with a local TUI server.

Do not implement cross-server session routing, cloud discovery, NAT traversal, or public relay infrastructure.

## User-facing terminology

Use these labels consistently in both application, protocol documentation, and the Zola documentation site.

| Term | Meaning | Use when |
| --- | --- | --- |
| **Local network session** | A temporary session hosted by a user’s LocalChat TUI server on their device or LAN | Referring to a TUI-hosted session |
| **Hosted web session** | A temporary session hosted by the LocalChat Web service on Render | Referring to a web-hosted session |
| **Public demo** | The initial, limited hosted web deployment of LocalChat Web | Referring specifically to the Render deployment |
| **Nearby sessions** | Sessions advertised on the user’s current local network | Referring to TUI LAN discovery |
| **Same-server participants** | Users connected to the same LocalChat server instance | Describing who can interact in a session |

Do not use "local session", "cloud session", or "remote session" as standalone labels. They are ambiguous.

Use this exact isolation explanation in user-facing interfaces and documentation:

> Hosted web sessions are separate from local network sessions. This service does not discover, connect to, or relay messages to sessions running on your local network.

## Technology roles

Use each technology for a clearly bounded purpose. Do not duplicate responsibilities between crates or applications.

| Technology | Role | Use it for | Do not use it for |
| --- | --- | --- | --- |
| Rust | Primary implementation language | All server, protocol, client, game, and documentation tooling logic | Introducing a second application language |
| Tokio | Async runtime | WebSocket connections, timers, concurrent I/O, background tasks | Blocking file I/O without `spawn_blocking` where appropriate |
| Serde | Serialization | Protocol JSON types, configuration, and API payloads | Business rules or UI rendering |
| Rocket | Web server and web-client host | HTTP routes, static web assets, WebSocket upgrade endpoints, file upload/download | Terminal rendering or protocol/domain rules |
| `rocket_ws` | WebSocket support | Live bidirectional events between server and clients | Replacing HTTP for file upload/download |
| Ratatui | Terminal UI framework | TUI layout, widgets, keyboard interaction, terminal rendering | Networking, session logic, or protocol parsing |
| crossterm | Terminal input/events | Keyboard input, terminal events, raw mode, alternate screen | Drawing UI widgets directly |
| Clap | CLI interface | `create`, `join`, `discover`, `--web`, configuration flags | Implementing chat or game behavior |
| Zola | Documentation site generator | User manual and developer guide | Serving the live application UI |
| tracing | Observability | Structured logs, spans, connection/session diagnostics | Logging message contents, PINs, or file data by default |

## Conditional Kiro steering

Detailed domain rules live in `.kiro/steering/` so Kiro can load them only when relevant. Do not duplicate those rules in this file.

| Steering file | Scope | Inclusion |
| --- | --- | --- |
| `foundation.md` | Shared crate ownership and boundaries | Matching shared-crate and Cargo files |
| `identity.md` | Display names, validation, persistence, and participant identity | Automatic when identity work is relevant |
| `tui.md` | LocalChat TUI, Ratatui components, terminal assets, layout, and in-app help | Matching TUI files |
| `web.md` | LocalChat Web, browser components, web assets, layout, and URL handling | Matching web files |
| `protocol.md` | Protocol envelopes, events, chat, presence, sessions, and games | Automatic when protocol work is relevant |
| `file-transfer.md` | Consent, upload authorization, temporary storage, validation, and cleanup | Automatic when file-transfer work is relevant |
| `documentation.md` | Zola, user manual, developer guide, and documentation accuracy | Automatic when documentation work is relevant |
| `testing.md` | Required unit and integration test coverage | Automatic when test work is relevant |
| `deployment.md` | Render deployment and runtime configuration | Automatic when deployment work is relevant |
| `localsend-attribution.md` | LocalSend declaration and license compliance | Automatic when LocalSend material may be involved |

Kiro steering is repository guidance, not product documentation. Keep behavior and architecture sources under `docs/` synchronized with the implementation.

## User interface parity

Both applications must present the same core capabilities and use consistent terminology.

Both applications must support:

- Assigning or editing a display name before creating or joining the first session
- Creating a session
- Joining with a PIN
- Viewing participants, display names, and connection status
- Sending and receiving chat
- Viewing recent chat history after joining
- Inviting, accepting, playing, and viewing tic-tac-toe
- Seeing protocol, connection, and validation errors
- Leaving or closing a session

Use the same labels across both applications:

- `Create session`
- `Join session`
- `Participants`
- `Chat`
- `Tic-tac-toe`
- `Send`
- `Leave session`
- `End session`

Use application-specific labels only where necessary:

- TUI: `Nearby sessions`
- Web: `Hosted web session`
- Web: `Public demo`

## MCP servers

You will have access to MCP servers. Always consult the relevant documentation, specification, or source through MCP before implementing or changing an integration.

Priority order:

1. Project documentation and source code
2. Official documentation for the technology in question
3. Protocol specifications and examples
4. Established, reputable third-party references

When using MCP:

- Prefer official documentation over blog posts or generated summaries
- Verify crate/API names, function signatures, configuration options, and version compatibility before writing code
- Do not invent command-line flags, crate APIs, configuration keys, or protocol fields
- If documentation is unavailable or ambiguous, state the uncertainty and ask before making an architectural decision
- Cite or reference the documentation source in code comments only when it prevents a future misunderstanding; do not paste large documentation excerpts into source files

## Security requirements

Treat this as local-network and hosted software with real security boundaries.

Always:

- Generate PINs using a cryptographically secure random source
- Generate display names using a cryptographically secure random source
- Rate-limit session creations, PIN attempts, joins, messages, WebSocket connections, uploads, and name changes
- Validate all user input, message sizes, participant counts, display names, and file sizes
- Require explicit consent before receiving a file
- Verify uploaded files with a hash
- Give the host the ability to reject participants and close the session
- Remove all session state when a session ends
- Clearly indicate when a session is public/discoverable versus PIN-protected
- Clearly indicate whether a session is a local network session or hosted web session

Never:

- Automatically open, execute, or trust received files
- Store files or chat content beyond the active session without explicit user action
- Expose administrative endpoints without authorization
- Trust client-supplied user IDs, display names, roles, game turns, or file metadata
- Use display names as authentication credentials, authorization decisions, or stable participant identities
- Log secrets, PINs, file contents, or full message bodies by default

## Code style

- Use Rust 2021 edition or newer
- Use `rustfmt` and `clippy`; both must pass before considering work complete
- Prefer explicit types at public API boundaries
- Use `thiserror` for library errors and `anyhow` only at binary/application edges where context is useful
- Use `serde` with explicit `#[serde(rename_all = "snake_case")]` where appropriate
- Keep functions small and focused; extract protocol, validation, identity, and game rules into testable pure functions
- Avoid `unwrap()` and `expect()` in server request paths and client event loops; return typed errors or recover gracefully
- Use async Rust with Tokio for networking and background tasks
- Do not add heavyweight dependencies without justification

## Commands

Use these commands once the project is initialized. Replace placeholders only if the actual workspace layout differs.

```bash
# Format
cargo fmt --all

# Lint
cargo clippy --workspace --all-targets -- -D warnings

# Run all tests
cargo test --workspace

# Run the TUI application in development
cargo run -p localchat-tui

# Start the web application in development
cargo run -p localchat-web

# Build release binaries
cargo build --release --workspace

# Serve documentation locally
cd docs && zola serve

# Build documentation site (run from docs/, where zola.toml lives)
cd docs && zola build --output-dir ../apps/localchat-web/public/docs --force
```

If commands are not yet configured, create them rather than inventing incompatible alternatives.

## Implementation order

Build in this order:

1. Initialize the Rust monorepo and shared foundation crates
2. Define protocol types, errors, identity/display names, session state, and tic-tac-toe rules
3. Implement display-name generation, validation, and sanitization with tests
4. Implement an in-memory session manager with tests
5. Build the shared Rocket/WebSocket server components
6. Build `apps/localchat-tui`
7. Build `apps/localchat-web`
8. Add PIN-based private sessions
9. Add LAN discovery to the TUI application
10. Add tic-tac-toe
11. Add file transfer with consent and verification
12. Build the Zola documentation site and keep it synchronized with the implementation
13. Add Render deployment for `apps/localchat-web` only after the local-first MVP is stable

Do not begin file transfer or discovery until chat, sessions, identity, and both applications work reliably.

## Definition of done

Consider a task complete only when:

- The implementation follows the repository and crate boundaries
- Shared logic remains in `crates/`
- LocalChat TUI and LocalChat Web remain separate session realms
- Protocol, validation, identity, and game behavior have appropriate tests
- `cargo fmt --all` passes
- `cargo clippy --workspace --all-targets -- -D warnings` passes
- `cargo test --workspace` passes
- Documentation is updated for any user-facing, protocol, setup, or deployment change
- No unimplemented feature is documented as available
- No LocalSend material is copied or adapted without updating both `DECLARATION.md` files

## Agent boundaries

### Always

- Preserve the separation between LocalChat TUI and LocalChat Web
- Put shared logic in `crates/`
- Make the server authoritative for session and game state
- Generate and validate display names in `skeleton-core`
- Treat display names as public, non-authenticating labels
- Use stable participant IDs for identity, authorization, game turns, and message ownership
- Add or update tests for protocol, validation, identity, and game behavior
- Keep the TUI and web UI consistent in terminology, features, and information hierarchy
- Use “local network session” and “hosted web session” consistently
- Clearly state that hosted web sessions are isolated from local network sessions
- Keep documentation synchronized with implemented behavior
- Consult MCP-accessible documentation before implementing unfamiliar APIs
- Run formatting, clippy, and tests before declaring work complete
- Maintain `/DECLARATION.md` and `/docs/content/legal/DECLARATION.md`
- Update both declaration files whenever LocalSend material is referenced, adapted, or copied
- Preserve LocalSend copyright, license, and attribution notices where required
- Use precise language: distinguish inspiration, reference, adaptation, and copying
- Ask before incorporating LocalSend source code, protocol text, documentation, or assets

### Ask first

- Adding a new external crate or major dependency
- Changing the WebSocket protocol or JSON event schema
- Adding persistence, encryption, authentication, or cloud functionality
- Adding a new game
- Changing the default network bind address or port
- Introducing a frontend framework or build tooling
- Changing the documentation structure or adding a new documentation generator
- Changing the application isolation model or adding cross-server session routing
- Creating or changing `render.yaml`
- Adding Docker, a custom domain, or another Render service (state why it's necessary)
- Enabling public session creation, public discovery, or public file uploads
- Deploying to a live Render service
- Copying or adapting any LocalSend source file
- Reproducing LocalSend protocol documentation, diagrams, examples, or wording
- Using LocalSend branding, logos, names, or trademarks
- Changing the project license or adding third-party code

### Never

- Persist private chat content or files by default
- Send telemetry, crash reports, or analytics
- Make LAN discovery enabled without clear user consent
- Implement security-sensitive behavior only in one application
- Duplicate session, game, protocol, or identity logic across applications
- Add internet-facing server exposure by default
- Use a crate, API, or configuration option without checking its documentation
- Use ambiguous labels such as “local session,” “cloud session,” or “remote session” without defining the hosting context
- Imply that a hosted web session can discover, access, or relay to a local network session
- Use display names as authentication credentials, authorization decisions, or stable participant identities
- Trust client-supplied display names without validation, sanitization, and length limits
- Use device names, email addresses, or hardware identifiers as default display names
- Deploy `apps/localchat-tui` to Render
- Set the Render web service `rootDir` to `apps/localchat-web` while it depends on shared workspace crates
- Bridge a hosted web session to a local TUI session
- Add Docker unless there is a specific, documented need
- Copy LocalSend code without recording it in both declaration files
- Remove or obscure LocalSend copyright, license, or attribution notices
- Claim affiliation with, endorsement by, or official status within LocalSend
- Present LocalChat as a LocalSend fork or official LocalSend client unless it factually is one.
- Assume that inspiration alone creates a legal obligation to copy license text; do not copy copyrighted expression without proper attribution and license compliance.
