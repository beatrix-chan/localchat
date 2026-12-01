---
inclusion: fileMatch
fileMatchPattern:
  - "apps/localchat-web/**/*"
  - "crates/skeleton-web/**/*"
---

# LocalChat Web

Apply these requirements to the hosted browser application and reusable web components. Deployment-specific rules are in `deployment.md`.

## Assets

Location:

```text
apps/localchat-web/assets/
├── apple-touch-icon.png
├── favicon-16.svg
├── favicon-32.svg
├── favicon-64.svg
├── favicon-96.svg
├── favicon-128.svg
└── favicon.ico
```

| Asset | Purpose |
|---|---|
| `apple-touch-icon.png` | Apple device home-screen icon |
| `favicon-16.svg` | Small scalable favicon |
| `favicon-32.svg` | Standard scalable favicon |
| `favicon-64.svg` | Larger scalable favicon |
| `favicon-96.svg` | Larger scalable favicon |
| `favicon-128.svg` | Larger scalable favicon |
| `favicon.ico` | Legacy browser favicon |

Rules:

- Serve these assets from the LocalChat Web application
- Reference favicons in the browser client’s HTML head
- Do not copy these assets into `docs/` unless the documentation site explicitly needs its own favicon or branding assets
- Do not modify the asset files unless explicitly asked
- Do not generate replacement favicons or logos without asking first

## Product requirements

`apps/localchat-web` is the second application. It is a hosted, ephemeral browser chat application deployed to Render.

### Purpose

- The Rocket server hosts independent in-memory sessions
- Browser users create or join hosted web sessions using a PIN
- Browser users connected to the same hosted server can chat and play together
- The application does not connect to LocalChat TUI sessions or a user’s local network

### Required features

- Display-name selection before the first session
- Create a hosted web session
- Join using a six-digit PIN
- View participants, presence, and connection state
- Send and receive chat
- View recent chat history after joining
- Play tic-tac-toe
- Leave or close a session
- Optional: request, accept, upload, and download files with explicit consent

### Web technology

Use Rocket for the server and browser-client host. Use `rocket_ws` for WebSocket communication.

The browser UI uses semantic HTML, a small amount of JavaScript, and the simplest reliable styling path. The preferred path is Tailwind CSS 4 plus daisyUI 5 loaded from a CDN. No path permits React, Vue, Svelte, another JavaScript application framework, Node, npm, a bundler, or a frontend build pipeline.

Prefer these tags in the browser HTML `<head>`:

```html
<link href="https://cdn.jsdelivr.net/npm/daisyui@5" rel="stylesheet" type="text/css" />
<script src="https://cdn.jsdelivr.net/npm/@tailwindcss/browser@4"></script>
```

Use the existing `apps/localchat-web/style.css` as the single application-specific stylesheet and theme source. Do not create another LocalChat Web theme file or move its theme values into `skeleton-web`. Shared Web components may own reusable semantic markup and styling class patterns; application branding and theme values remain under `apps/localchat-web`.

If the preferred CDN combination does not load reliably or is incompatible with the theme, follow this fallback order:

1. Diagnose and fix the preferred Tailwind CSS and daisyUI integration without introducing a build tool.
2. Simplify the CDN integration. Removing daisyUI, retaining Tailwind CSS, and adapting `style.css` for non-daisyUI use is an acceptable next option.
3. If a reliable CDN framework integration is still not possible, remove all framework CDN tags and adapt `style.css` into plain CSS for LocalChat Web.

Do not skip directly to a larger or more complicated toolchain. Each fallback must preserve the browser shell's behavior and accessibility.

Keep `style.css` focused and small. Include only selectors, custom properties, and declarations used by LocalChat Web. Reuse variables and shared selectors where that improves clarity. Do not paste or generate complete Tailwind, daisyUI, reset, utility, or component libraries into the file. Do not replace a CDN dependency with a vendored framework stylesheet. No fixed byte budget is required unless one is established later, but stylesheet growth must be justified by used interface behavior.

The Tailwind browser CDN requires no local build step. Tailwind documents it as development-oriented, but its use here is an explicit tradeoff for the limited Public Demo. Reassess the delivery method before treating LocalChat Web as a production service beyond the Public Demo.

Keep semantic structure, accessible names, keyboard behavior, focus indicators, and live status announcements independent of Tailwind utility or daisyUI component classes. A CDN or styling failure must not change session authorization, protocol behavior, or server-side validation.

## Web layout draft

### First-run name screen

```text
┌──────────────────────────────────────────────────────────────────────────────┐
│ Welcome to LocalChat Web                                                     │
├──────────────────────────────────────────────────────────────────────────────┤
│                                                                              │
│                         Your suggested name:                                 │
│                                                                              │
│                             brave-otter-42                                   │
│                                                                              │
│         [Use this name]   [Generate a new name]   [Edit name]                │
│                                                                              │
└──────────────────────────────────────────────────────────────────────────────┘
```

### Main chat layout

```text
┌──────────────────────────────────────────────────────────────────────────────┐
│ LocalChat Web                                                                │
│ Hosted web session · Public demo · Connected ●                               │
├───────────────────────────────────────────────────────┬──────────────────────┤
│ Chat                                                  │ Participants         │
│                                                       │                      │
│ 10:02  brave-otter-42: Hello!                         │ brave-otter-42 (host)│
│ 10:02  calm-fox-07: Hi!                               │                      │
│ 10:03  brave-otter-42: Want to play tic-tac-toe?      │ calm-fox-07          │
│                                                       │ swift-penguin-83     │
│                                                       │                      │
│                                                       │ Server               │
│                                                       │ LocalChat Web        │
│                                                       │ LAN discovery: off   │
├───────────────────────────────────────────────────────┴──────────────────────┤
│ [ Type a message…                                                   ] [Send] │
├──────────────────────────────────────────────────────────────────────────────┤
│ Games · Files · Leave session · End session                                  │
└──────────────────────────────────────────────────────────────────────────────┘
```

### Web behavior

- Use the same top-level regions: header, chat, participants/server sidebar, composer, and action bar
- Keep the chat pane scrollable and automatically scroll to the newest message unless the user has scrolled upward
- Use the same event stream and canonical state as the TUI
- Render tic-tac-toe as a modal or side panel; do not replace the chat view
- Use accessible form controls, visible focus states, and keyboard-submit support
- Show connection status, hosting context, and errors prominently
- Use responsive CSS so the participant sidebar collapses on small screens
- Avoid animations or UI complexity that obscure connection, consent, or game state

## Browser URL handling

The LocalChat Web browser client must derive API and WebSocket URLs from the page origin by default.

LocalChat Web can be run locally for development, but its production deployment is the Render-hosted public demo. A locally running LocalChat Web server is still a separate session realm from a LocalChat TUI server.

```javascript
const httpBase = window.location.origin;
const wsBase = httpBase.replace(/^http/, "ws");
const websocketUrl = `${wsBase}/api/sessions/${sessionId}/events`;
```

This makes the same frontend work at:

- `http://127.0.0.1:8787` for local development.
- `http://192.168.1.42:8787` when another device on the same LAN opens the local web client.
- `https://localchat-web.onrender.com` for the Render-hosted public demo.

*`https://localchat-web.onrender.com` is a placeholder for the actual Render service URL at the moment.*

Do not hard-code `localhost`, `127.0.0.1`, a fixed port, or a fixed Render URL.

A custom domain is optional and should not be part of the initial deployment. If added later, it must be configured through Render’s custom-domain settings and DNS provider.
