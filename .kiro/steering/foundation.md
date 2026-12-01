---
inclusion: fileMatch
fileMatchPattern:
  - "crates/**/*"
  - "Cargo.toml"
  - "Cargo.lock"
---

# Shared foundation

Apply these requirements when changing shared crates or workspace dependencies.

## Shared Foundation

The `crates/` directory contains the reusable foundation. It must not depend on either application.

```
crates/
├─ skeleton-core/
├─ skeleton-server/
├─ skeleton-tui/
└─ skeleton-web/
```

### `skeleton-core`

This crate owns shared, application-agnostic domain logic.

Include:

- Protocol envelope and versioning
- JSON serialization helpers
- Session lifecycle: create, join, leave, expire, close
- Participant identity, presence, roles, permissions, and host controls
- Display-name generation, validation, and sanitization
- Chat message IDs, ordering, and bounded in-memory history
- A game trait or interface for turn-based games
- Error codes and typed errors
- Rate-limit and validation primitives
- File-transfer metadata, consent state, hashes, and limits

The server must be the authority for session state and game state. Clients render state; they do not independently decide whether an action is valid.

### `skeleton-server`

This crate provides reusable Rocket and WebSocket server components.

Include:

- Rocket application builder
- WebSocket route and connection lifecycle
- In-memory session registry
- Event broadcast channels
- Health endpoint
- Environment-driven configuration
- Graceful shutdown
- Optional LAN-discovery abstraction

Do not include LocalChat-specific product features in this crate.

### `skeleton-tui`

This crate provides reusable Ratatui components.

Include:

- Ratatui application skeleton
- Chat pane, participant pane, input pane, and status bar components
- Keyboard event handling
- Help overlay
- Connection-state handling
- A reusable tic-tac-toe board widget, if games are part of the foundation

Do not include LocalChat-specific UI, branding, or product flows.

### `skeleton-web`

This crate provides reusable web components.

Include:

- Rocket static-asset serving
- Semantic HTML and small JavaScript chat components
- Reusable styling class patterns for the preferred Tailwind CSS 4 and daisyUI 5 CDN shell and its simpler fallbacks
- Origin-based WebSocket URL helper
- Participant list, message list, composer, and status components
- Reusable game-board rendering patterns

LocalChat Web prefers Tailwind CSS and daisyUI through CDN tags, but `skeleton-web` must also permit Tailwind-only or plain-CSS presentation when compatibility requires it. No styling path may add Node, npm, a bundler, or frontend-generated artifacts. Keep the application-specific theme and fallback CSS in `apps/localchat-web/style.css`; do not move branding or theme values into this shared crate. Do not vendor framework distributions or generated utility catalogs into either location.

Do not include LocalChat-specific UI, branding, or product flows.
