+++
title = "LocalChat"
sort_by = "weight"
+++

LocalChat is a Rust project for temporary chat sessions with a six-digit PIN. Sessions live in memory only.

**Status: early development.** The shared crates `skeleton-core`, `skeleton-server`, and `skeleton-tui` are built, and LocalChat TUI can create and join local network sessions and chat. LocalChat Web is not built yet. Pages say plainly what is built and what is planned.

- [User manual](@/user-manual/_index.md)
- [Developer guide](@/developer-guide/_index.md)

> Hosted web sessions are separate from local network sessions. This service does not discover, connect to, or relay messages to sessions running on your local network.
