+++
title = "Deployment"
+++

Nothing is deployed. `render.yaml` does not exist yet *(planned)*.

Plan (from `.kiro/steering/deployment.md`):

- Deploy only `apps/localchat-web` to Render, native Rust runtime, no Docker.
- Service `rootDir` is the repository root, so shared crates build.
- Read the port from `PORT`; bind `0.0.0.0`; provide `/healthz`; support WebSocket over HTTPS.
- LAN discovery off. Strict limits. All state in memory.
- Never deploy `apps/localchat-tui`.

Planned variables: `PORT`, `LOCALCHAT_ENV`, `LOCALCHAT_BIND_ADDR`, `LOCALCHAT_PUBLIC_URL`, `LOCALCHAT_DISCOVERY_ENABLED`, `LOCALCHAT_PUBLIC_SESSIONS_ENABLED`, `LOCALCHAT_MAX_PARTICIPANTS`, `LOCALCHAT_MAX_MESSAGE_BYTES`, `LOCALCHAT_MAX_UPLOAD_BYTES`, `LOCALCHAT_MAX_NAME_CHANGES`, `RUST_LOG`. No code reads them yet.
