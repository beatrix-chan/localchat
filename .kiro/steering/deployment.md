---
inclusion: auto
name: localchat-deployment
description: Render public-demo deployment, hosted-mode limits, environment variables, runtime configuration, health checks, and release restrictions for LocalChat Web.
---

# Deployment and runtime configuration

Load this guidance before changing `render.yaml`, hosted-mode configuration, environment variables, public exposure, health checks, deployment commands, or Render settings.

## Render deployment

Deploy only `apps/localchat-web` to Render as a public demo.

Do not deploy `apps/localchat-tui` to Render. The TUI application remains a locally run terminal application.

Use Render’s native Rust runtime. Do not use Docker unless a specific deployment requirement makes it necessary.

### Render service configuration

Set the web service’s root directory to the repository root:

```yaml
services:
  - type: web
    name: localchat-web
    runtime: rust
    rootDir: .
    buildCommand: (cd docs && zola build --output-dir ../apps/localchat-web/public/docs --force) && cargo build --release -p localchat-web
    startCommand: ./target/release/localchat-web
    buildFilter:
      paths:
        - apps/localchat-web/**
        - crates/**
        - docs/**
        - Cargo.toml
        - Cargo.lock
        - render.yaml
    envVars:
      - key: LOCALCHAT_ENV
        value: demo
      - key: LOCALCHAT_BIND_ADDR
        value: 0.0.0.0
      - key: RUST_LOG
        value: info
```

This example is abbreviated. The committed `render.yaml` is authoritative: Render has no Zola on `PATH`, so its build command first downloads a pinned, checksum-verified Zola release into `.render/zola`.

Do not set `rootDir` to `apps/localchat-web` while that application depends on shared crates in `crates/`. The web service must be able to build its workspace dependencies.

### Render requirements

- Read the HTTP port from `PORT`
- Bind to `0.0.0.0` in hosted mode
- Support WebSocket connections over the public HTTPS URL
- Provide a `/healthz` endpoint
- Use in-memory hosted web sessions only
- Disable LAN discovery in hosted mode
- Apply strict rate limits, participant limits, message limits, upload limits, and display-name change limits.
- Remove all session state when the process restarts or a session ends

### Public Demo frontend styling

The preferred Public Demo styling path loads daisyUI 5 and the Tailwind CSS 4 browser runtime from jsDelivr. This is an approved exception to the otherwise local Rust and Zola build and must not add Node, npm, a bundler, or a frontend build command.

Prefer these HTML head tags:

```html
<link href="https://cdn.jsdelivr.net/npm/daisyui@5" rel="stylesheet" type="text/css" />
<script src="https://cdn.jsdelivr.net/npm/@tailwindcss/browser@4"></script>
```

Serve `apps/localchat-web/style.css` as the single application-specific styling source. If the preferred combination cannot load reliably, first attempt to correct its integration. Then simplify to a compatible CDN method such as Tailwind-only and adapt `style.css`. If no CDN framework method is reliable, remove the framework CDN tags and adapt `style.css` to plain CSS.

None of these choices changes the Render `buildCommand` or `startCommand`. Do not replace failed CDN loading with Node tooling or vendored framework CSS. Keep `style.css` limited to rules used by LocalChat Web rather than copying complete framework, utility, reset, or component stylesheets into the repository.

The service health endpoint, server behavior, semantic HTML, and accessible interaction must not depend on successful CDN loading.

If a Content Security Policy is added, allow only the application origin and the CDN resources selected by the final styling path. Do not allow arbitrary third-party stylesheet or script sources.

### Render public demo limitations

The Render public demo must not:

- Connect to a LocalChat TUI session
- Discover devices on a user’s LAN
- Relay messages between a hosted web session and a local network session
- Store chat messages, participant data, game state, or uploaded files persistently
- Allow unrestricted public session creation or file uploads
- Present itself as a private, end-to-end encrypted, or peer-to-peer service

## Configuration model

Use the same application code for both environments, with deployment-specific
configuration.

| Variable | Purpose | TUI default | Web default | Render public demo expectation |
|---|---|---|---|---|
| `PORT` | HTTP listener port | `8787` | `8787` | Provided by Render |
| `LOCALCHAT_ENV` | Deployment environment | `local` | `local` | `demo` |
| `LOCALCHAT_BIND_ADDR` | HTTP listener address | LAN address or `127.0.0.1` | LAN address or `127.0.0.1` | `0.0.0.0` |
| `LOCALCHAT_PUBLIC_URL` | Public externally reachable base URL | Unset | Unset | Render URL or custom domain |
| `LOCALCHAT_DISCOVERY_ENABLED` | LAN discovery availability | `true` where supported | `false` | `false` |
| `LOCALCHAT_PUBLIC_SESSIONS_ENABLED` | Whether anyone may create hosted web sessions | Not applicable | `false` | Explicitly configured |
| `LOCALCHAT_MAX_PARTICIPANTS` | Participant cap per session | Small local limit | Small local limit | Small hosted limit |
| `LOCALCHAT_MAX_MESSAGE_BYTES` | Chat message size cap | Small local limit | Small local limit | Small hosted limit |
| `LOCALCHAT_MAX_UPLOAD_BYTES` | File upload size cap | Small local limit | Small local limit | Small hosted limit or disabled |
| `LOCALCHAT_MAX_NAME_CHANGES` | Display-name change rate limit | Small local limit | Small local limit | Small hosted limit |
| `RUST_LOG` | Logging filter | `info` | `info` | `info` or `warn` |

In hosted mode, disable LAN discovery by default. Public session creation should be opt-in, rate-limited, and explicitly configured.
