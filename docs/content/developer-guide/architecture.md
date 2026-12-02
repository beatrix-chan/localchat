+++
title = "Architecture"
+++

## Layout

| Path | Role | State |
| --- | --- | --- |
| `crates/skeleton-core` | Protocol, identity, sessions, chat, games, rate limits, transfer rules. No Rocket, Ratatui or browser types. | Built |
| `crates/skeleton-server` | Shared server parts | Empty |
| `crates/skeleton-tui` | Shared Ratatui parts | Empty |
| `crates/skeleton-web` | Shared web parts | Empty |
| `apps/localchat-tui` | Terminal app (depends on core, server, tui) | Empty `main` |
| `apps/localchat-web` | Browser app (depends on core, server, web) | Empty `main` |

The two apps do not depend on each other. Their session realms stay separate.

## Inside `skeleton-core`

Modules: `authority` (command dispatcher, session store trait, in-memory store), `capability`, `clock`, `error`, `game` (tic-tac-toe), `identifier`, `identity`, `protocol`, `random`, `rate_limit`, `realm`, `secret` (PIN, reconnect credential and upload token wrappers that hide their value), `session`, `transfer`.

Clock and random source are injected, so tests are deterministic.

## Rules

The server is the authority for sessions and games. Shared logic stays in `crates/`. Third-party crates used so far: `serde`, `serde_json`, `subtle`, `thiserror`.
