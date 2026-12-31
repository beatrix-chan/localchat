# Design Document

## Overview

LocalChat is a Rust workspace with one shared domain model and two isolated products:

- LocalChat TUI hosts or joins a **local network session**.
- LocalChat Web hosts a **hosted web session** on one Rocket service instance.

Both products use the same protocol types, validation rules, session transitions, chat ordering, and tic-tac-toe rules. They do not share registries, discover each other, relay events, or accept cross-realm identifiers. The server is authoritative for participant identity, session membership, host permissions, chat acceptance, game moves, and file-transfer authorization. Clients submit commands and render canonical events.

All session state is ephemeral. Session records, chat history, presence, games, transfer metadata, upload tokens, and temporary files are removed when their owning session ends. The only durable client data is the user-selected display name. The only temporary disk use is an authorized file upload while a transfer is active.

The implementation follows the capability gates in Requirement 20 without imposing an order between the two product applications. After an application's required shared crates and shared capability tests exist, that application can be developed, built, and tested independently of the other application. File transfer and LAN discovery remain project-level capability gates until identity, protocol, sessions, presence, chat, and both clients pass the required integration gates. Render configuration remains gated until the local-first workspace passes validation. Cross-product terminology and behavior parity are reviewed only after both independently developed applications are available.

### Goals

- Keep protocol and domain decisions in `skeleton-core`.
- Reuse one Rocket/WebSocket service layer from `skeleton-server`.
- Keep LocalChat TUI and LocalChat Web in different session realms.
- Let either application proceed independently once its required shared components under `crates/` exist.
- Prevent either application from depending on the other application's code, assets, tests, or build output.
- Make state transitions deterministic and testable with injected clocks and random sources.
- Bound every user-controlled resource.
- Preserve chat, participant, terminology, and game parity through a post-development review of both applications.
- Support optional, consent-based file transfer without creating persistent storage.
- Keep LAN discovery opt-in and available only to LocalChat TUI.
- Serve practical documentation without coupling Zola output to either live client UI.

### Non-goals

This design does not add accounts, persistent chat, cross-server routing, NAT traversal, internet relays, end-to-end encryption, telemetry, a JavaScript application framework, a Node frontend pipeline, Docker, a custom domain, or interoperability between local network sessions and hosted web sessions. Tailwind CSS and daisyUI loaded directly from the preferred CDN are optional styling dependencies, not a Node toolchain or application framework; LocalChat Web may fall back to a simpler CDN combination or plain application CSS when compatibility requires it.

### Research findings

The design uses the following current official guidance:

- Rocket managed state requires managed values to be `Send + Sync + 'static`; this supports one shared `Arc`-backed service state registered with `Rocket::manage`. Rocket's asynchronous test client must be explicitly terminated when shutdown fairings must run. [Rocket managed state](https://docs.rs/rocket/latest/rocket/struct.Rocket.html#method.manage), [Rocket asynchronous client](https://docs.rs/rocket/latest/rocket/local/asynchronous/struct.Client.html)
- `rocket_ws` exposes WebSocket upgrades through a request guard and supports channel/stream handlers plus message-size configuration. The connection adapter will configure protocol frame limits before domain decoding. [`rocket_ws` documentation](https://docs.rs/rocket_ws/latest/rocket_ws/)
- Tokio graceful shutdown is best modeled as cancellation plus tracked tasks. Started `spawn_blocking` work cannot be aborted, so temporary-file operations must be small, bounded, explicitly timed, and followed by cleanup rather than treated as cancellable async work. [Tokio graceful-shutdown example](https://github.com/tokio-rs/tokio/blob/master/examples/graceful-shutdown.rs), [`spawn_blocking` cancellation notes](https://docs.rs/tokio/latest/tokio/task/fn.spawn_blocking.html)
- Ratatui redraws from the actual frame area and supports deterministic rendering with `TestBackend`. Responsive layout decisions will be pure functions of `Frame::area()`, and narrow/wide layouts will be tested without a real terminal. [Ratatui `Terminal`](https://docs.rs/ratatui/latest/ratatui/struct.Terminal.html), [Ratatui initialization and resize handling](https://docs.rs/ratatui/latest/ratatui/init/index.html)
- Zola supports out-of-tree builds with `--root` and a separate `--output-dir`; generated documentation can therefore target `apps/localchat-web/public/docs` without mixing source content with the live UI. [Zola CLI usage](https://www.getzola.org/documentation/getting-started/cli-usage/)
- Render requires a public web service to bind to `0.0.0.0` and recommends reading its port from `PORT`. The hosted adapter will apply those values only in hosted mode. [Render web-service port binding](https://render.com/docs/web-services#port-binding)
- daisyUI 5 documents a no-install CDN setup that loads its stylesheet together with the Tailwind CSS 4 browser runtime from jsDelivr. This is the preferred frontend styling integration for the Public Demo, with simpler CDN and plain-CSS fallbacks retained for compatibility. [daisyUI CDN installation](https://daisyui.com/docs/cdn/)
- Tailwind CSS documents `@tailwindcss/browser@4` for browser-side use without a build step and supports Tailwind-aware custom CSS. Tailwind describes this browser CDN as development-oriented; LocalChat explicitly accepts that tradeoff for the limited Public Demo to avoid a Node frontend pipeline. A production expansion beyond the Public Demo must revisit this decision. [Tailwind CSS Play CDN](https://tailwindcss.com/docs/installation/play-cdn)
- The WebSocket protocol relies on the browser-supplied `Origin` header to let a server reject cross-origin connections from browser pages; non-browser clients may omit it. An opaque origin serializes as the literal `null`. [RFC 6455 §10.2](https://www.rfc-editor.org/rfc/rfc6455#section-10.2), [RFC 6454 §6.2](https://www.rfc-editor.org/rfc/rfc6454#section-6.2)
- HTTP/1.1 clients must send exactly one `Host` header that matches the target URI authority. RFC 9112 directs servers to answer a missing, repeated, or invalid `Host` with `400 Bad Request`; LocalChat's approved local-mode Host allowlist answers these upgrade requests with `403 Forbidden` instead, to match Origin rejections. [RFC 9112 §3.2](https://www.rfc-editor.org/rfc/rfc9112#section-3.2)
- daisyUI documents custom CDN themes through theme CSS variables selected with `data-theme`. LocalChat keeps its application-specific light and dark theme definitions in `apps/localchat-web/style.css`. [daisyUI themes](https://daisyui.com/docs/themes/)

No Cargo manifests exist yet, so exact crate versions will be selected during workspace initialization after compatibility checks. The design names APIs and ownership boundaries without adding dependencies or application code.

## Architecture

### Workspace boundaries

```text
localchat/
├── crates/
│   ├── skeleton-core/      # Pure domain model, protocol, validation, limits
│   ├── skeleton-server/    # Rocket, WebSocket, registry, tasks, files, config
│   ├── skeleton-tui/       # Reusable Ratatui state, widgets, input mapping
│   └── skeleton-web/       # Reusable HTML/CSS/JS and static-serving helpers
├── apps/
│   ├── localchat-tui/      # Branding, CLI, local server/client composition
│   └── localchat-web/      # Branding, hosted Rocket composition
└── docs/                   # Zola documentation; generated output goes under web public
```

Allowed dependency direction:

```mermaid
graph TD
    Core[skeleton-core]
    Server[skeleton-server]
    TuiShared[skeleton-tui]
    WebShared[skeleton-web]
    TuiApp[localchat-tui]
    WebApp[localchat-web]

    Server --> Core
    TuiShared --> Core
    WebShared --> Core
    TuiApp --> Core
    TuiApp --> Server
    TuiApp --> TuiShared
    WebApp --> Core
    WebApp --> Server
    WebApp --> WebShared
```

The shared crates never depend on an application. `skeleton-core` does not depend on Rocket, Ratatui, crossterm, browser types, or product branding. `skeleton-server` does not own LocalChat-specific views or product flows. Each application composes capabilities and supplies realm-specific policy only through its relevant shared crates:

- `localchat-tui` may depend on `skeleton-core`, `skeleton-server`, and `skeleton-tui`; it must not depend on `localchat-web` or `skeleton-web`.
- `localchat-web` may depend on `skeleton-core`, `skeleton-server`, and `skeleton-web`; it must not depend on `localchat-tui` or `skeleton-tui`.
- Neither application may import the other application's modules, assets, fixtures, generated files, or build artifacts.
- Shared behavior needed by both products must move into an appropriate crate under `crates/`, not into either application.

### Independent product development and parity review

The shared-crate APIs and versioned protocol are the only implementation contract between the product tracks. Once the shared components required by one application are present and their contract tests pass, work on that application can continue without waiting for the other application. Either product may be built, run, and tested when the other application is absent, incomplete, or temporarily failing. Changes to one application do not require source changes in the other unless a separately approved shared contract changes.

Cross-product consistency is a verification activity after both product implementations exist, not an implementation dependency. A terminology and parity review checks both applications against the approved requirements, shared protocol event catalog, required labels, canonical fixture scenarios, and session-realm terminology. Review findings are fixed in the nonconforming application or, when they expose a shared-contract defect, in the relevant shared crate. The review must not introduce an application-to-application dependency or require one product's runtime, assets, or test helpers to build the other.

Requirement 20 remains a set of project capability and release-readiness gates. It does not serialize the TUI and Web product tracks: both start only after their required foundation is ready, but they may then proceed in parallel or in either order. Gates that require evidence from both products are evaluated after both tracks reach the named capability; they do not make one application's implementation a prerequisite for developing the other.

### Runtime topology and realm isolation

```mermaid
flowchart LR
    subgraph LAN[Local network session realm]
        HostTUI[Host LocalChat TUI]
        LocalServer[Embedded Rocket/WebSocket server]
        JoinTUI[Joining LocalChat TUI]
        Discovery[Opt-in LAN discovery adapter]
        HostTUI <--> LocalServer
        JoinTUI <--> LocalServer
        Discovery <--> LocalServer
    end

    subgraph Hosted[Hosted web session realm]
        BrowserA[Browser client]
        BrowserB[Browser client]
        WebService[LocalChat Web Rocket service]
        BrowserA <--> WebService
        BrowserB <--> WebService
    end

    LocalServer -. rejected: realm mismatch .- WebService
```

Every server instance is constructed with an immutable `Realm`:

```rust
pub enum Realm {
    LocalNetwork,
    HostedWeb,
}
```

`SessionRegistry`, `Session`, connection credentials, discovery records, and route composition all carry or derive this realm. The server compares command realm, route realm, and session realm before lookup or mutation. LocalChat Web does not mount discovery routes. The TUI discovery adapter emits only `LocalNetwork` records. A session identifier from another realm is indistinguishable from an unavailable session except where an authenticated internal path can safely return a typed isolation error.

There is no shared process-global registry between applications. Even if both products run on one machine, each owns a distinct `SessionRegistry` and realm configuration.

### Authoritative command flow

```mermaid
sequenceDiagram
    participant C as Client
    participant T as Transport adapter
    participant A as Server authority
    participant R as Session registry
    participant B as Session broadcast

    C->>T: versioned command envelope
    T->>T: frame/JSON size checks
    T->>A: decoded command + connection context
    A->>A: version, realm, identity, rate, input checks
    A->>R: atomic session transition
    alt accepted
        R-->>A: canonical events/state
        A->>B: publish canonical events
        B-->>C: response and/or broadcast
    else rejected
        R-->>A: typed domain error
        A-->>C: correlated error response
    end
```

Transport adapters never mutate session state directly. They build a trusted `CommandContext` from server-issued connection state and pass it with a decoded command to `ServerAuthority::handle`. The authority validates in a defined order and performs one registry transition. Broadcasts are created from the resulting canonical state, not echoed from client payloads.

### Concurrency model

- `SessionRegistry` is an `Arc`-managed map whose entries are independently synchronized. Registry locking is limited to lookup, insertion, and removal.
- A session transition takes one session-scoped write guard, validates and mutates synchronously, appends resulting events in deterministic sequence order, then releases the guard before awaiting network sends.
- Each session owns a bounded Tokio broadcast channel for live events. Broadcast lag is treated as a resynchronization condition; a lagging client requests or receives a canonical snapshot rather than silently applying an incomplete stream.
- WebSocket tasks contain a reader and writer coordinated by connection cancellation. The reader submits commands. The writer sends correlated responses, broadcasts, and shutdown notices.
- Expiration, reconnect grace, game timeout, transfer expiration, and rate-limit decisions use an injected `Clock`. A supervisor drives cleanup using monotonic deadlines.
- Random identifiers, PINs, upload tokens, and generated-name numbers use an injected cryptographically secure `RandomSource` in production and deterministic fakes in tests.
- No lock is held across a socket send, HTTP body read, hash computation, file operation, or broadcast await.

### Session and connection lifecycle

```mermaid
stateDiagram-v2
    [*] --> PendingJoin: valid PIN + name
    PendingJoin --> Connected: host approves and capacity remains
    PendingJoin --> Rejected: host rejects / expires / capacity reached
    Connected --> GracePeriod: transport disconnects
    GracePeriod --> Connected: valid reconnect state before deadline
    GracePeriod --> Left: deadline expires
    Connected --> Left: participant leaves
    Connected --> Closed: host closes / session expires / shutdown
    GracePeriod --> Closed: host closes / session expires / shutdown
    Closed --> [*]: cleanup completed
    Rejected --> [*]
    Left --> [*]
```

A server-issued reconnect credential is opaque, random, realm-bound, session-bound, participant-bound, and expiring. A client-supplied `Participant_ID` has no authority without the matching credential. Reconnection during the grace period restores the participant record. After expiry, the old identity is invalid; policy may copy the prior role and display name into a newly issued participant record, but authorization always uses the new `Participant_ID`.

Session closure is a coordinated transition:

1. Mark the session closing so new commands and joins fail.
2. Conclude active games and transfers.
3. Revoke reconnect credentials and upload tokens.
4. Delete temporary files.
5. Emit lifecycle notifications where connections remain writable.
6. Remove the session from the registry.
7. Drop broadcast senders and connection tasks.

### Protocol architecture

The version 1 wire format uses an envelope plus an event-specific payload:

```rust
pub struct Envelope<T> {
    pub v: u16,
    pub event_type: EventType,
    pub session: SessionId,
    pub request_id: Option<RequestId>,
    pub payload: T,
}
```

On the wire, `event_type` is renamed to `type`. The codec first parses a small raw envelope, checks `v`, then dispatches payload decoding by event name. This two-stage decode permits three outcomes:

- `Known(EventEnvelope)`: a supported version and known event.
- `Unknown(UnknownEventEnvelope)`: a supported version and unknown event, logged without disconnecting.
- `Err(ProtocolError)`: malformed JSON, oversized input, invalid required fields, or unsupported major version.

Client-to-server and server-to-client events are separate enums so direction is checked by type rather than naming convention alone. Stable wire names are explicit serde renames. New optional fields receive defaults; incompatible changes require a new major version.

The initial families include identity, session, presence, chat, game, transfer, and system events. Transfer types exist in Core even when the runtime capability is disabled, allowing a typed `FEATURE_UNAVAILABLE` response rather than divergent codecs.

### Security architecture

Trust boundaries exist at CLI input, browser forms, WebSocket frames, HTTP requests, environment variables, discovery datagrams, and uploaded bytes.

Validation proceeds from cheapest to most expensive:

1. Route, WebSocket upgrade `Host` and `Origin` policy, and body/frame size limits.
2. JSON shape and protocol version.
3. Realm and session lookup.
4. Server-issued connection identity.
5. Per-operation rate and capacity limits.
6. Field validation and sanitization.
7. Authorization against canonical state.
8. Domain transition.
9. File byte count and hash verification where applicable.

Security-sensitive values use redacted wrappers for `Debug`/`Display`. Structured tracing records event family, typed error code, realm, opaque correlation IDs, and lifecycle status. It excludes PINs, reconnect credentials, upload tokens, complete message bodies, and file bytes. User-provided display names, filenames, MIME types, and message fragments are not attached to default spans.

PINs are convenience access codes. They are generated with a secure random source, compared without logging, protected by attempt limits, and followed by host approval. Display names are public labels and never participate in authorization.

### Optional capabilities and sequencing

`CapabilitySet` is immutable server configuration containing at least `file_transfer`, `lan_discovery`, and `public_session_creation`. Domain handlers are always present but return typed unavailable errors when disabled.

- LocalChat TUI may enable LAN discovery only after explicit user action and only for `Realm::LocalNetwork`. Its concrete network adapter is the approved mDNS adapter (`mdns-sd` and `if-addrs`), described under "mDNS adapter".
- LocalChat Web always disables LAN discovery and does not depend on the mDNS adapter.
- File transfer is off unless limits, temporary directory, and cleanup supervision validate successfully.
- Public hosted session creation is off unless explicitly enabled.
- Deployment configuration is not introduced until local-first validation passes. When it is (task 20), `render.yaml` must set `LOCALCHAT_PUBLIC_URL` to the Public Demo's HTTPS URL, because hosted mode requires it to start and to authorize WebSocket upgrades. It must not set `LOCALCHAT_ALLOWED_HOSTS`, because hosted mode refuses to start with that key set.

## Components and Interfaces

### `skeleton-core`

#### Identity service

```rust
pub trait RandomSource {
    fn fill_bytes(&mut self, output: &mut [u8]) -> Result<(), RandomError>;
}

pub struct NamePolicy {
    pub max_bytes: usize,
}

pub fn generate_display_name(
    random: &mut dyn RandomSource,
) -> Result<DisplayName, NameError>;

pub fn validate_display_name(
    raw: &str,
    policy: &NamePolicy,
) -> Result<DisplayName, NameError>;
```

Core owns curated adjective and animal lists, generation format, validation, and sanitization. The TUI calls Core directly. For LocalChat Web, the same pure Core generator is exposed through a minimal browser-targeted Rust artifact so generation runs in the browser with browser cryptographic randomness; the artifact does not add a frontend framework or Node runtime. Any required browser/Wasm packaging dependency must be approved before implementation. The accepted or edited value is stored only in browser-local storage, and the server validates it again on submission. A server-generated name is not used as the Web fallback because that would violate client-local generation.

Validation is byte-bounded before allocation. Accepted custom names use lowercase ASCII letters, digits, and hyphens only. Generated names additionally satisfy the curated-word/two-digit grammar. Duplicate names remain valid; presentation adds a short participant-ID suffix or server-assigned color.

#### Protocol codec

```rust
pub trait ProtocolCodec {
    fn decode_client(&self, bytes: &[u8]) -> Result<DecodeOutcome<ClientEvent>, ProtocolError>;
    fn encode_server(&self, envelope: &ServerEnvelope) -> Result<Vec<u8>, ProtocolError>;
}
```

The codec owns version checks, event dispatch, stable JSON names, and unknown-event preservation. It does not make authorization decisions.

#### Session authority

```rust
pub struct CommandContext {
    pub realm: Realm,
    pub connection_id: ConnectionId,
    pub session_id: Option<SessionId>,
    pub participant_id: Option<ParticipantId>,
    pub now: Instant,
}

pub trait ServerAuthority {
    fn handle(
        &self,
        context: &CommandContext,
        command: ClientEvent,
    ) -> Result<Transition, DomainError>;
}
```

`Transition` contains canonical state changes, direct responses, broadcast events, and cleanup actions. Cleanup actions are declarative so Core remains independent of files and sockets.

#### Session registry domain API

```rust
pub trait SessionStore {
    fn create(&self, request: CreateSession) -> Result<SessionCreated, SessionError>;
    fn transition<R>(
        &self,
        session_id: &SessionId,
        f: impl FnOnce(&mut Session) -> Result<R, DomainError>,
    ) -> Result<R, DomainError>;
    fn close(&self, session_id: &SessionId, reason: CloseReason) -> Result<ClosePlan, DomainError>;
}
```

The concrete concurrent registry belongs to `skeleton-server`; Core defines session state and pure transitions.

#### Chat service

The chat transition validates membership, content byte length, and rate state; allocates a server message ID, timestamp, and monotonic sequence; appends to a bounded `VecDeque`; and emits `chat.sent`. Ordering comparisons use `(server_timestamp, sequence)` so equal timestamps remain deterministic.

#### Game interface and tic-tac-toe

```rust
pub trait TurnBasedGame {
    type Move;
    type State;
    type Error;

    fn apply_move(
        &self,
        state: &Self::State,
        actor: ParticipantId,
        game_move: Self::Move,
    ) -> Result<Self::State, Self::Error>;

    fn conclude_for_departure(
        &self,
        state: &Self::State,
        actor: ParticipantId,
    ) -> Self::State;
}
```

`TicTacToe` uses a fixed nine-cell board and two player IDs with distinct marks. Move validation order is fixed: player membership, concluded status (including a passed deadline), cell range, cell occupancy, then turn ownership. Player membership is checked first so a sender who is not one of the game's two players always receives the same `NOT_A_PLAYER` error and learns nothing about the game's status or board; an unknown game ID gets the same error, and `game.leave` uses the same membership-first order. Because range is checked before occupancy, an out-of-range cell is never indexed. Accepted moves evaluate a win before a draw and only advance the turn while status remains active.

#### Transfer state machine

Core owns metadata and state transitions but no file I/O:

```text
Requested -> Accepted -> UploadAuthorized -> Uploading -> ReadyForDownload
    |            |              |                |              |
    +------------+--------------+----------------+--------------+
                              Failed / Expired / Cancelled

ReadyForDownload -> Completed
```

Rejection terminates from `Requested`; after accepting, the receiver's `file.reject` cancels any nonterminal state. A refused upload token changes no state, while a failed upload (size, timeout, digest, or storage) ends the transfer. `ReadyForDownload` persists across interrupted downloads until completion or expiry. Participant departure or session closure terminates every nonterminal state. Tokens store a digest of the presented secret rather than a reusable plaintext value where practical; plaintext is returned once to the sender and redacted from diagnostics.

#### Rate limits

Core defines operation classes, limit policies, decisions, and deterministic state. `skeleton-server` chooses scope keys from trusted connection/IP/session/participant context. Session creations and PIN attempts are limited per requester scope without requiring membership, and hosted mode configures a strict session-creation limit. Joined-participant operations prefer participant and session scopes. Limits use injected monotonic time and bounded maps with expiry.

### `skeleton-server`

#### Application builder

```rust
pub struct ServerOptions {
    pub realm: Realm,
    pub configuration: ValidatedConfig,
    pub capabilities: CapabilitySet,
}

pub fn build_server(options: ServerOptions) -> rocket::Rocket<rocket::Build>;
```

The builder registers managed service state, HTTP routes, WebSocket routes, health checks, static assets, shutdown fairings, and capability-specific adapters. Applications supply branding/static roots and cannot change Core transition behavior.

#### Managed service state

```rust
pub struct ServiceState {
    pub realm: Realm,
    pub sessions: Arc<SessionRegistry>,
    pub authority: Arc<AuthorityService>,
    pub clock: Arc<dyn Clock>,
    pub random: Arc<Mutex<dyn RandomSource + Send>>,
    pub shutdown: CancellationToken,
    pub tasks: TaskTracker,
    pub temporary_files: Option<TemporaryFileStore>,
}
```

The exact synchronization wrapper may change during implementation, but public boundaries remain thread-safe and test-injectable.

#### WebSocket adapter

The WebSocket route configures maximum frame/message sizes at upgrade time. It associates a connection with server-issued identity state, decodes only client event types, submits commands to the authority, and serializes server events. Malformed commands receive correlated typed errors where a safe request ID is available. Unknown events are traced at a bounded metadata level and the connection remains open.

Connection shutdown sends `server.shutdown` with a bounded write timeout. The task tracker waits for connection tasks; cleanup does not rely on dropping futures alone.

#### WebSocket Origin and Host policy

Both upgrade routes, `/api/events` and `/api/sessions/<session>/events`, check the `Host` and `Origin` headers before any other upgrade work. The check lives in `skeleton-server`, so LocalChat TUI and LocalChat Web share one implementation. The rule depends on `DeploymentMode`, not on the product realm, so LocalChat Web running in Local_Mode for development follows the same rule as the TUI server.

- **Local_Mode Host allowlist** applies to every upgrade, with or without an `Origin` header. The request must carry exactly one `Host` header that parses as `host[:port]`, where a port, when present, is 1 to 5 decimal digits no greater than `65535`. Any port is accepted; only the host part is checked. The host must be an Allowed_Host:
  - an IPv4 address literal in dotted-decimal form;
  - a bracketed IPv6 address literal, such as `[::1]` or `[fe80::1]` (an unbracketed IPv6 value is malformed);
  - `localhost`, matched exactly and case-insensitively, so `foo.localhost` and `localhost.` are not allowed;
  - a host name in the validated `LOCALCHAT_ALLOWED_HOSTS` list, compared after lowercasing the received host.

  A missing, repeated, or malformed `Host` header, or a host outside this set, is rejected.
- **Local_Mode Origin rule** applies after the Host allowlist passes. An upgrade with no `Origin` header, which is how terminal clients connect, is accepted. An upgrade with a same-origin `Origin` is accepted. Same-origin means the `Origin` host and port equal the `Host` header host and port. Hosts compare case-insensitively. An absent port takes the default for the `Origin` scheme (`80` for `http`, `443` for `https`), and an absent `Host` port takes the same default. Schemes are not compared, because the server cannot tell whether a proxy terminated TLS.
- **Hosted_Mode** accepts only an `Origin` equal to the Public_Origin and does not apply the Host allowlist; hosted behavior is unchanged by it. The configuration loader derives Public_Origin once from `LOCALCHAT_PUBLIC_URL`: scheme, lowercase host, and port with the scheme default applied, with any path discarded. The received `Origin` is normalized the same way before comparison. A missing `Origin` is rejected in this mode.
- In both modes, the literal `null`, a value that does not parse as a `scheme://host[:port]` origin, and any non-matching origin are rejected.

The Host allowlist defends local mode against DNS rebinding. An attacker who controls a name such as `evil.example` can serve a page from it and then re-point the name at a LAN host's address. The page is then same-origin with itself: the browser sends `Origin: http://evil.example:8787` together with `Host: evil.example:8787`, which passes the same-origin comparison alone. Requiring the `Host` to be an IP literal, `localhost`, or an operator-listed name rejects that request, because the attacker's name is none of those. A TUI that joins a local network session by host name, rather than by IP address, therefore needs that name in `LOCALCHAT_ALLOWED_HOSTS` on the host's server.

Check order in Local_Mode is: Host header count and syntax, Host allowlist membership, then the Origin rule. Hosted_Mode runs only the Origin rule. A rejection is a plain `403 Forbidden` HTTP response returned before the upgrade completes, following the existing `Result<Channel, Status>` route pattern. No WebSocket is opened and no protocol `system.error` is sent. The check runs before `ServiceState::admit`, so a rejected upgrade spends no WebSocket-connection or other rate-limit budget, and it runs before a task-tracker token is taken, so it is not tracked as a connection task. Diagnostics record only the rejection reason (Host or Origin), route, and mode; they never record the `Host` or `Origin` value.

RFC 9112 §3.2 asks servers to answer a missing, repeated, or invalid `Host` with `400`. The approved policy uses `403` for every rejected upgrade so clients see one refusal status. If the underlying HTTP stack rejects such a request with `400` before the route runs, the upgrade still never completes and no budget is spent; tests that construct these requests through Rocket's client assert the route-level `403`.

The policy is a pure function of mode, Public_Origin, the validated allowed host names, the `Host` header values, and the `Origin` header, so it is unit-tested directly and covered end to end with Rocket's asynchronous client.

#### HTTP routes

The shared server supports:

- `GET /healthz` for process readiness/liveness without session details.
- Product bootstrap/static routes supplied by the application.
- WebSocket upgrade route under `/api/sessions/<session>/events`.
- Capability-gated file upload and download routes.
- Documentation static mount at `/docs` in LocalChat Web.

HTTP routes that mutate session state call the same authority as WebSocket commands. File upload/download remains HTTP because bytes are not embedded in protocol events.

#### Configuration loader

Configuration is parsed into a raw structure, then validated into `ValidatedConfig`. No listener starts until all required security limits are present, positive, internally consistent, and safe for the selected mode. Errors identify the field but do not include secrets.

Hosted mode derives the listener port from `PORT`, binds `0.0.0.0`, disables discovery, requires explicit public-session enablement, requires `LOCALCHAT_PUBLIC_URL`, and applies hosted limits. If `LOCALCHAT_PUBLIC_URL` is absent in hosted mode, loading fails before network startup with a field-specific error naming `LOCALCHAT_PUBLIC_URL`. Local mode defaults to port `8787` and treats `LOCALCHAT_PUBLIC_URL` as optional. When the URL is present, the loader derives the normalized Public_Origin from it, and the server uses Public_Origin to authorize hosted WebSocket upgrades (see "WebSocket Origin and Host policy").

`LOCALCHAT_ALLOWED_HOSTS` is optional in local mode. A value that is absent, empty, or only whitespace yields an empty name list; IP literals and `localhost` remain allowed regardless. Otherwise the loader splits the value at commas, trims surrounding whitespace from each entry, lowercases it, and validates it as a DNS host name: one or more dot-separated labels of ASCII letters, digits, and hyphens, no label starting or ending with a hyphen, each label at most 63 bytes, and the whole name at most 253 bytes. Entries that are empty, contain a port, scheme, path, or wildcard, end with a dot, or parse as an IP address literal are malformed. More than 32 entries is an error. Duplicates after lowercasing are harmless and may be collapsed. Every failure is a field-specific error naming `LOCALCHAT_ALLOWED_HOSTS` that does not echo the value or the offending entry. In hosted mode a value with any non-whitespace character fails with a field-specific error naming `LOCALCHAT_ALLOWED_HOSTS`, because hosted upgrades are authorized only by Public_Origin. `LOCALCHAT_PUBLIC_URL` is never a browser request base: browser URLs are derived from `window.location.origin` in every mode. The future `render.yaml` created by task 20 must set `LOCALCHAT_PUBLIC_URL`, because hosted mode does not start without it.

`LOCALCHAT_TRUSTED_PROXY_HOPS` selects the client IP used to key requester-scoped rate limits (WebSocket connections, session creation, PIN attempts, and joins). Unset or `0` is off: the server uses the socket peer address and ignores `X-Forwarded-For` and other forwarding headers. In hosted mode a value N from 1 through 4, the number of proxies Render adds, makes the server join all `X-Forwarded-For` values into one comma-separated list in request order and use the Nth entry counted from the right; entries to its left are client-supplied and never read. If there are fewer than N entries, or the Nth entry is not a valid IP address, the socket peer address is used. A non-integer or a value above 4, and any value above 0 in local mode, fails loading with an error naming the key. `render.yaml` leaves the key unset until N has been confirmed by logging `X-Forwarded-For` on a non-production Render service.

#### Expiration and shutdown supervisor

One supervisor owns session expiry, grace-period expiry, game timeout, transfer expiry, stale rate-limit cleanup, and graceful shutdown orchestration. Tests drive it with a fake clock rather than wall-clock sleeps.

#### Temporary file store

```rust
pub trait TemporaryFiles {
    fn begin(&self, transfer: &TransferState) -> Result<UploadSink, TransferIoError>;
    fn authorize_download(&self, transfer: &TransferState) -> Result<DownloadHandle, TransferIoError>;
    fn delete(&self, transfer_id: &TransferId) -> Result<(), TransferIoError>;
    fn delete_session(&self, session_id: &SessionId) -> Result<(), TransferIoError>;
}
```

Storage names are random server identifiers and never client filenames. The root is outside all static mounts. Upload reads are streaming and count bytes as they arrive. Hashing occurs in the same bounded stream. Download requires an application-mapped identifier and authorized receiver context, and uses `Content-Disposition: attachment`, a sanitized display filename, conservative content type, and anti-sniffing headers.

Cleanup is idempotent. A failure to delete is retried by the supervisor and reported without retaining live authorization. Started blocking cleanup is bounded because Tokio cannot abort it safely.

#### LAN discovery abstraction

```rust
pub trait LanDiscovery: Send + Sync {
    fn start(&self) -> Result<(), DiscoveryError>;
    fn stop(&self) -> Result<(), DiscoveryError>;
    fn status(&self) -> DiscoveryStatus;
    fn advertise(&self, record: DiscoveryRecord) -> Result<Advertisement, DiscoveryError>;
    fn browse(&self) -> Result<DiscoveryStream, DiscoveryError>;
}
```

The no-op implementation is the default, and the in-memory adapter simulates a network for deterministic tests. Every adapter starts off. The concrete network adapter is the mDNS adapter below. Discovery records contain no PIN, message, participant list, or hosted endpoint. Records are short-lived, realm-tagged, and filtered to the current LAN with `DiscoveryFilter` before display. Selecting one still enters the normal host-approved join flow.

##### mDNS adapter

`MdnsLanDiscovery` implements `LanDiscovery` with mDNS / DNS-SD in `crates/skeleton-server/src/discovery/mdns.rs`. Only LocalChat TUI constructs it. LocalChat Web never depends on it or mounts it, and hosted mode keeps discovery disabled, so `lan_discovery_for` hands hosted contexts the no-op adapter.

- **Service naming.** The service type is `_localchat._tcp.local.`. The instance name and the mDNS host name derive from the random `DiscoveryId` of the advertised record. They never derive from the device hostname, the user account, or hardware identifiers such as MAC addresses.
- **TXT properties.** An advertisement carries only the protocol version, `realm=local_network`, the sanitized session label, and the host-approval flag. It never carries a PIN, participant list, messages, files, or hosted endpoint. The SRV port and the interface address form the endpoint.
- **Interface selection.** The adapter selects the current-LAN IPv4 interface with `if-addrs`: a non-loopback interface whose IPv4 address and netmask define the current `LocalSubnet`. It does not advertise on loopback, and it restricts the mDNS daemon to the selected interface so advertisements and queries leave only through it. When no such interface exists, the adapter is not constructed and Nearby sessions stays unavailable.
- **Browsing.** Every resolved service is untrusted discovery datagram input. Translation from a resolved service to a `DiscoveryRecord` is a pure function with no daemon, socket, or clock access, so it is unit-testable. It bounds TXT key and value sizes, rejects an unknown or missing protocol version, rejects any realm other than `local_network`, sanitizes the label with `skeleton-core` display-name validation through `SanitizedLabel::parse`, requires the address to be inside the current LAN, and assigns a short expiry no longer than `MAX_RECORD_LIFETIME`. The adapter caps the result set at `MAX_BROWSE_RESULTS` and then passes every record through the existing `DiscoveryFilter`.
- **Lifecycle.** Constructing the adapter opens no socket. Nothing advertises or browses until explicit user activation calls `start`. `stop` unregisters every advertisement, stops browsing, and shuts down the daemon. No background thread outlives discovery being off or the application quitting. The daemon's blocking event channel is drained off the Tokio worker threads, on a dedicated thread or through `spawn_blocking`, never inside an async task.
- **Dependencies.** `mdns-sd` (0.22.1, MIT OR Apache-2.0, no async runtime dependency) and `if-addrs` (0.15.0, MIT OR BSD-3-Clause) are workspace dependencies used only by `skeleton-server`'s discovery module. They enable only the features the adapter needs, preferring `default-features = false`. The implementer verifies feature names and APIs against docs.rs before coding. Adapter logging goes through `tracing` and never includes PINs or message content.
- **Testing.** Deterministic suites keep using `InMemoryLanDiscovery`. The interface-selection and translation/validation functions get unit tests. Any test that uses real multicast is `#[ignore]` and not part of `cargo test --workspace`.

### `skeleton-tui`

#### Application model

`TuiModel` contains display-name onboarding, connection status, canonical session snapshot, chat viewport state, input editor state, selected participant, modal state, game cursor, discovery state, and typed status messages. Reducers consume local input actions or server events; widgets only render the model.

#### Event loop

The application loop multiplexes crossterm input, network events, resize/redraw ticks, and cancellation. Key mapping produces semantic `TuiAction` values. Rendering reads `Frame::area()` and a pure layout policy selects:

- wide: chat and participant panes side by side;
- narrow: chat primary, participants available through a keyboard-accessible overlay/tab;
- game open: chat remains visible underneath or alongside the game panel.

The existing minimalist ASCII asset is loaded for broad compatibility. Assets remain application-owned and are not copied into shared crates.

#### Reusable widgets

Shared widgets include first-run name input, chat list, input editor, participant list, status bar, action bar, help overlay, error notice, and tic-tac-toe board. Product branding and exact welcome copy remain in `apps/localchat-tui`.

### `skeleton-web`

#### Browser shell

Shared Web components provide semantic HTML, responsive styling, and small JavaScript modules for bootstrap, WebSocket connection, event reduction, rendering, form submission, focus management, announcements, and origin-based URL construction. Tailwind CSS utilities and daisyUI components may style the semantic browser shell, but there is no JavaScript application framework, Node runtime, package-manager step, bundler, or frontend build pipeline.

The preferred browser HTML head integration is:

```html
<link href="https://cdn.jsdelivr.net/npm/daisyui@5" rel="stylesheet" type="text/css" />
<script src="https://cdn.jsdelivr.net/npm/@tailwindcss/browser@4"></script>
```

The application uses the existing `apps/localchat-web/style.css` as its single application-specific styling source. Shared components may use Tailwind CSS and daisyUI classes without moving application branding or theme values into `skeleton-web`. The CDN is an intentional Public Demo exception to Tailwind's development-oriented Play CDN guidance; the limited demo accepts this external runtime dependency in exchange for avoiding a Node toolchain.

CDN loading is an implementation choice rather than a dependency of browser behavior. If the preferred Tailwind CSS and daisyUI combination cannot reliably load or process the custom theme, implementation follows this order:

1. Fix the loading or compatibility issue while keeping the preferred CDN combination.
2. Simplify the CDN integration, including removing daisyUI and adapting `style.css` for Tailwind-only use when that resolves the issue.
3. If no CDN framework approach is reliable, remove the framework CDN tags and adapt `style.css` into plain CSS for LocalChat Web.

Every path keeps `style.css` focused on rules used by LocalChat Web. Do not copy complete framework distributions, generated utility catalogs, or large unused component sets into the repository. Prefer small reusable selectors and existing CSS custom properties over duplicated declarations. No fallback may introduce Node or a frontend build step.

The page contains named header, chat, participants/server, composer, action, game, and status regions. Focus remains visible. Errors and connection changes use an appropriate live status region. On narrow screens, participants and chat remain keyboard-accessible controls; opening a game never destroys the chat DOM or its scroll state. Semantic structure, accessible names, keyboard behavior, and live statuses do not depend on Tailwind or daisyUI classes.

#### State reduction

The browser reducer applies canonical server events to a client view model. It does not accept a move, role, participant identity, or message merely because the local user requested it. A rejected command changes only pending/error UI state.

The web client derives HTTP URLs from `window.location.origin` and WebSocket URLs by replacing the origin scheme with `ws`/`wss`. No localhost, fixed port, or Render host appears in browser request code.

### Product applications

#### LocalChat TUI

The TUI binary composes `Realm::LocalNetwork`, `skeleton-core`, `skeleton-server`, `skeleton-tui`, CLI commands, product copy, and TUI assets. It contains no dependency, import, feature flag, generated source, or build step from `localchat-web` or `skeleton-web`. Hosting starts one local server registry. Joining connects as a client and does not share memory with the remote host. Discovery remains off until a user explicitly enables it. The TUI can be developed and verified as soon as these TUI-relevant shared components are available, regardless of LocalChat Web status.

#### LocalChat Web

The Web binary composes `Realm::HostedWeb`, `skeleton-core`, `skeleton-server`, `skeleton-web`, the browser shell, the existing `apps/localchat-web/style.css`, existing favicon assets, and the `/docs` static mount. Its preferred HTML head loads daisyUI 5 and the Tailwind CSS 4 browser runtime through jsDelivr; a Tailwind-only or plain-CSS fallback may replace those tags when required for reliable compatibility. It contains no dependency, import, feature flag, generated source, or build step from `localchat-tui` or `skeleton-tui`, and every styling path adds no Node or frontend package-manager build step. It displays “Hosted web session”, “Public demo”, and the exact Isolation Notice. It never mounts LAN discovery and never connects to a TUI server. The Web application can be developed and verified as soon as these Web-relevant shared components are available, regardless of LocalChat TUI status.

### Documentation system

TUI help is native Ratatui content embedded as structured application help data and available offline. Zola source remains under `docs/`; running `zola build --output-dir ../apps/localchat-web/public/docs --force` from `docs/` produces static output in `apps/localchat-web/public/docs`. Rocket mounts generated files at `/docs` without embedding them in the live application UI.

Protocol documentation is generated or checked against a Core-maintained event catalog so every event records direction, fields, errors, and an example. Documentation changes accompany implemented behavior. Planned capabilities are labeled planned or omitted from available-feature instructions.

The root and documentation `DECLARATION.md` files remain synchronized. No LocalSend code, text, diagrams, schemas, or examples are incorporated by this design.

## Data Models

### Strong identifiers and secrets

Identifiers use distinct newtypes to prevent accidental substitution:

```rust
pub struct SessionId(String);
pub struct ParticipantId(String);
pub struct ConnectionId(String);
pub struct MessageId(String);
pub struct RequestId(String);
pub struct GameId(String);
pub struct TransferId(String);
pub struct DiscoveryId(String);

pub struct Pin(SecretString);
pub struct ReconnectCredential(SecretString);
pub struct UploadToken(SecretString);
```

Secret wrappers redact `Debug` and `Display`. IDs are server-generated, URL-safe, bounded, and validated before registry use. PIN display is restricted to authorized host views.

### Configuration

```rust
pub struct ValidatedConfig {
    pub mode: DeploymentMode,
    pub bind: SocketAddr,
    pub public_url: Option<Url>,          // always Some in hosted mode
    pub public_origin: Option<PublicOrigin>, // derived from public_url
    pub allowed_hosts: AllowedHostNames,  // from LOCALCHAT_ALLOWED_HOSTS; lowercase, <= 32; always empty in hosted mode
    pub trusted_proxy_hops: u8,           // from LOCALCHAT_TRUSTED_PROXY_HOPS; 0 (off) through 4; always 0 in local mode
    pub capabilities: CapabilitySet,
    pub limits: SecurityLimits,
    pub durations: DurationLimits,
    pub paths: PathConfig,
}

pub struct SecurityLimits {
    pub participants_per_session: NonZeroUsize,
    pub message_bytes: NonZeroUsize,
    pub chat_history_entries: NonZeroUsize,
    pub websocket_message_bytes: NonZeroUsize,
    pub session_creates: RatePolicy,
    pub pin_attempts: RatePolicy,
    pub joins: RatePolicy,
    pub messages: RatePolicy,
    pub websocket_connections: RatePolicy,
    pub name_changes: RatePolicy,
    pub uploads: RatePolicy,
    pub concurrent_transfers_per_participant: NonZeroUsize,
    pub concurrent_transfers_per_session: NonZeroUsize,
    pub upload_bytes: NonZeroU64,
}

pub struct DurationLimits {
    pub session_lifetime: Duration,
    pub inactive_session_timeout: Duration,
    pub reconnect_grace: Duration,
    pub game_timeout: Duration,
    pub upload_timeout: Duration,
    pub transfer_lifetime: Duration,
    pub shutdown_timeout: Duration,
}
```

Cross-field validation ensures, for example, that transfer lifetime is not shorter than upload timeout and that frame limits can contain the largest valid protocol command but remain bounded.

### Session

```rust
pub struct Session {
    pub id: SessionId,
    pub realm: Realm,
    pub pin_verifier: PinVerifier,
    pub host_id: ParticipantId,
    pub lifecycle: SessionLifecycle,
    pub participants: BTreeMap<ParticipantId, Participant>,
    pub pending_joins: BTreeMap<JoinRequestId, PendingJoin>,
    pub chat: ChatHistory,
    pub games: BTreeMap<GameId, GameInstance>,
    pub transfers: BTreeMap<TransferId, TransferState>,
    pub sequence: u64,
    pub created_at: Timestamp,
    pub last_activity_at: Timestamp,
    pub expires_at: Timestamp,
}

pub enum SessionLifecycle {
    Active,
    Closing(CloseReason),
}
```

`sequence` increases for each accepted canonical event in the session and provides stable ordering when timestamps tie.

### Participant and presence

```rust
pub struct Participant {
    pub id: ParticipantId,
    pub display_name: DisplayName,
    pub role: ParticipantRole,
    pub connection: PresenceConnection,
    pub joined_at: Timestamp,
    pub name_change_limit: RateState,
}

pub enum ParticipantRole {
    Host,
    Member,
}

pub enum PresenceConnection {
    Connected { connection_id: ConnectionId },
    GracePeriod { reconnect_hash: SecretDigest, deadline: Timestamp },
}
```

Pending joins are separate from participants and cannot receive session history or broadcasts other than their own join outcome.

### Chat

```rust
pub struct ChatMessage {
    pub id: MessageId,
    pub sender_id: ParticipantId,
    pub sender_name: DisplayName,
    pub content: MessageContent,
    pub server_timestamp: Timestamp,
    pub sequence: u64,
}

pub struct ChatHistory {
    pub capacity: NonZeroUsize,
    pub messages: VecDeque<ChatMessage>,
}
```

The sender name is captured for historical rendering within the active session; current participant state still carries the latest name. Message content is validated by UTF-8 byte length and never persisted after session removal.

### Protocol events

```rust
pub enum ClientEvent {
    Identity(IdentityCommand),
    Session(SessionCommand),
    Chat(ChatCommand),
    Game(GameCommand),
    Transfer(TransferCommand),
}

pub enum ServerEvent {
    Identity(IdentityEvent),
    Session(SessionEvent),
    Presence(PresenceEvent),
    Chat(ChatEvent),
    Game(GameEvent),
    Transfer(TransferEvent),
    System(SystemEvent),
}
```

Each variant maps to one explicit dotted wire name. Error responses include stable code, safe message, optional field, and optional retry metadata. They do not expose session membership, secrets, internal paths, or implementation errors.

### Tic-tac-toe

```rust
pub struct TicTacToeState {
    pub game_id: GameId,
    pub players: [GamePlayer; 2],
    pub board: [Option<Mark>; 9],
    pub turn: ParticipantId,
    pub status: GameStatus,
    pub updated_at: Timestamp,
    pub timeout_at: Timestamp,
}

pub enum Mark { X, O }

pub enum GameStatus {
    Active,
    Won { winner: ParticipantId, line: [u8; 3] },
    Drawn,
    Abandoned { participant: ParticipantId },
    TimedOut,
}
```

Invitations have their own expiring state and become games only after acceptance. A concluded game is immutable except for idempotent cleanup.

### File transfer

```rust
pub struct TransferState {
    pub id: TransferId,
    pub session_id: SessionId,
    pub sender_id: ParticipantId,
    pub receiver_id: ParticipantId,
    pub file_name: SanitizedFileName,
    pub declared_content_type: UntrustedContentType,
    pub declared_size: u64,
    pub expected_sha256: Option<Sha256Digest>,
    pub status: TransferStatus,
    pub upload_authorization: Option<UploadAuthorization>,
    pub storage_id: Option<StorageId>,
    pub created_at: Timestamp,
    pub expires_at: Timestamp,
}

pub enum TransferStatus {
    Requested,
    Accepted,
    UploadAuthorized,
    Uploading { received_bytes: u64 },
    ReadyForDownload { actual_sha256: Sha256Digest },
    Completed,
    Rejected,
    Failed(TransferFailure),
    Expired,
    Cancelled,
}

pub struct UploadAuthorization {
    pub token_hash: SecretDigest,
    pub sender_id: ParticipantId,
    pub receiver_id: ParticipantId,
    pub session_id: SessionId,
    pub transfer_id: TransferId,
    pub expires_at: Timestamp,
    pub used: bool,
}
```

Terminal states trigger deletion of authorization and temporary bytes. Completed metadata is emitted in an event and then removed rather than retained as a permanent transfer record.

### Discovery

```rust
pub struct DiscoveryRecord {
    pub discovery_id: DiscoveryId,
    pub realm: Realm,
    pub endpoint: SocketAddr,
    pub session_label: SanitizedLabel,
    pub requires_host_approval: bool,
    pub expires_at: Timestamp,
}
```

The record intentionally excludes PINs, participant details, messages, files, and stable device identity such as the device hostname, user account, or hardware identifiers. Browser and hosted-web records are discarded. The mDNS adapter maps a record to the service instance name (from `discovery_id`), TXT properties (`realm`, `session_label`, `requires_host_approval`, protocol version), and SRV port plus interface address (`endpoint`). `expires_at` is never transmitted; the browsing side assigns it.

### Client view models

Each client independently reduces the shared `ServerEvent` contract into its own logical view state. The common DTO contract comes from `skeleton-core`; neither client imports or reuses the other application's reducer or view model implementation:

```rust
pub struct ClientViewState {
    pub connection: ConnectionView,
    pub session: Option<SessionSnapshot>,
    pub chat_scroll: ChatScrollState,
    pub active_game: Option<GameSnapshot>,
    pub pending_request: Option<RequestId>,
    pub status: Option<UserFacingStatus>,
}
```

UI-specific fields such as terminal cursor position or DOM element state remain outside Core. Canonical participant, chat, and game data uses shared protocol DTOs. After both clients exist, the parity review applies the same approved canonical fixture scenarios to each client separately and compares normalized outcomes; it does not link one client implementation into the other.

## Correctness Properties

*A property is a characteristic or behavior that should hold true across all valid executions of a system-essentially, a formal statement about what the system should do. Properties serve as the bridge between human-readable specifications and machine-verifiable correctness guarantees.*

### Property 1: Session realm isolation

For all session operations, participant pairs, and registries, LocalChat TUI accepts only local-network targets, LocalChat Web accepts only hosted-web targets, an accepted interaction belongs to one server and one session, and a realm mismatch leaves every registry unchanged while returning a typed isolation error.

**Validates: Requirements 1.1, 1.2, 1.3, 1.5, 1.6, 18.8**

### Property 2: Server authority controls canonical state

For all client commands and client-supplied identity, role, ownership, or turn fields, canonical state changes if and only if the server authority validates the command against trusted connection context and current session state; varying display names or forged canonical fields cannot change authorization outcomes.

**Validates: Requirements 2.6, 3.11, 14.5**

### Property 3: Generated display names satisfy the private-label grammar

For all successful generated display names, the adjective and animal belong to their curated lists, the suffix is a cryptographically selected value from `00` through `99`, the result contains lowercase ASCII letters with exactly two hyphens and two trailing digits, and generation is independent of personal or device metadata.

**Validates: Requirements 3.2, 3.3, 15.7**

### Property 4: Display-name validation matches policy

For all input strings and configured positive maximum lengths, validation accepts exactly the non-empty strings within the byte limit that contain only lowercase ASCII letters, digits, and hyphens, and returns a typed validation error for whitespace, controls, emoji, ambiguous URL delimiters, or overlong values.

**Validates: Requirements 3.6, 3.7**

### Property 5: Name changes preserve participant identity and disambiguate duplicates

For all in-limit valid display-name changes, the accepted broadcast contains the unchanged participant ID and new name; for all sessions containing duplicate display names, each duplicate is presented with participant-ID-based disambiguation.

**Validates: Requirements 3.9, 3.10**

### Property 6: Protocol serialization fidelity

For all supported protocol events, serialization produces a JSON envelope with stable readable names and all required fields, includes `request_id` exactly when correlation requires it, permits its omission for uncorrelated broadcasts, and deserialization returns an equivalent envelope.

**Validates: Requirements 4.2, 4.3, 4.4, 4.8, 4.9, 17.5**

### Property 7: Protocol version and unknown-event handling

For all structurally valid envelopes, version `1` known events dispatch according to version 1, unsupported major versions return a typed unsupported-version error, and unknown event names under version `1` produce a non-fatal unknown-event outcome rather than a connection-termination instruction. The same applies to `system.error` codes: a known code with its exact canonical message decodes as a typed error, a known code with mismatched text is malformed without surfacing that text, and an unknown code under version `1` produces a non-fatal local-fallback outcome that keeps only validated correlation metadata and bounded diagnostics.

**Validates: Requirements 4.5, 4.6, 4.7**

### Property 8: Session creation establishes secure host state

For all successful session creations, the server produces a fresh session ID, a six-digit cryptographically generated PIN including leading zeroes when needed, a fresh host participant ID, and an active session whose host field and participant role refer to that participant ID.

**Validates: Requirements 5.1**

### Property 9: Join lifecycle follows approval, capacity, and privacy rules

For all join attempts, a valid PIN and display name create only a pending request; approval adds the requester only while capacity remains; host rejection returns a typed result; and incorrect, expired, rate-limited, or over-capacity attempts do not change membership or disclose whether a session exists.

**Validates: Requirements 5.2, 5.3, 5.4, 5.5, 5.6**

### Property 10: Session termination closes all owned state

For all active sessions and contained participants, messages, games, transfers, tokens, and temporary files, participant departure removes presence and emits `participant.left`, while host closure or expiry emits the appropriate lifecycle event and makes every item owned by the session unreachable after cleanup.

**Validates: Requirements 5.7, 5.8, 5.9, 7.7, 13.10, 15.2**

### Property 11: Presence events equal canonical presence

For all participant joins and connection-state transitions, `participant.joined` carries the canonical participant ID, name, and role, and each `presence.update` projection equals the canonical presence state after the transition.

**Validates: Requirements 6.1, 6.2**

### Property 12: Reconnection credentials determine identity continuity

For all reconnection attempts, a valid realm/session/participant-bound credential before the grace deadline restores the existing participant ID; after the deadline a new ID is issued, optionally preserving role and name when policy enables it; and an uncredentialed claimed ID is rejected.

**Validates: Requirements 6.5, 6.6, 6.7, 6.8**

### Property 13: Accepted chat messages are unique, canonical, and ordered

For all accepted chat commands, the server assigns a nonduplicate message ID, server timestamp, and increasing sequence, broadcasts the resulting `chat.sent` to every connected participant in the session, and orders messages by `(server_timestamp, sequence)` regardless of client clocks.

**Validates: Requirements 7.1, 7.2, 7.3**

### Property 14: Chat history is the bounded canonical suffix

For all accepted message sequences and positive history limits, retained history never exceeds the limit, equals the newest ordered suffix of accepted messages, and the history delivered to a newly joined participant equals the current canonical buffer.

**Validates: Requirements 7.4, 7.5**

### Property 15: Invalid chat leaves history unchanged

For all empty, over-byte-limit, or rate-exceeding message submissions, the authority returns the corresponding typed error and does not allocate a message, append history, or broadcast `chat.sent`.

**Validates: Requirements 7.6**

### Property 16: Chat viewport preserves user intent

For all client view states and incoming accepted messages, a viewport scrolled above the newest message preserves its selected anchor, while a viewport already following the newest message advances to keep the new message visible.

**Validates: Requirements 7.8, 7.9**

### Property 17: TUI layout and editor remain operable at supported sizes

For all supported terminal dimensions, layout selection keeps chat operable and exposes participants through either the side pane or a keyboard-accessible narrow view; for all supported text-editing action sequences, the input text and cursor match the reference editor model.

**Validates: Requirements 8.4, 8.5, 17.9**

### Property 18: Browser endpoint and responsive-state derivation is origin-safe

For all valid HTTP or HTTPS page origins and supported viewport widths, LocalChat Web derives HTTP endpoints from the same origin, derives WebSocket endpoints by mapping `http` to `ws` and `https` to `wss`, contains no fixed authority or port, and exposes participants through an accessible narrow control when side-by-side layout is unavailable.

**Validates: Requirements 9.3, 9.4, 18.3, 19.7**

### Property 19: Discovery filtering and joining preserve boundaries

For all discovery records, only unexpired local-network records on the current LAN can be presented by LocalChat TUI, and selecting any presented record creates a host-approved pending join rather than direct admission.

**Validates: Requirements 10.3, 10.7**

### Property 20: Game invitations are scoped and create distinct players

For all active same-session participant pairs, an invitation is delivered only to the intended participant; accepting an active invitation creates a fresh game ID with distinct marks, while declining does not create a game and notifies the inviter.

**Validates: Requirements 11.1, 11.2, 11.3**

### Property 21: Legal tic-tac-toe moves preserve board invariants

For all reachable active tic-tac-toe states and legal moves, exactly one previously empty cell receives the current player's mark, existing cells remain unchanged, marks remain assigned to distinct players, and the turn advances only if the resulting game remains active.

**Validates: Requirements 11.4**

### Property 22: Tic-tac-toe move errors follow fixed precedence

For all move requests with one or more faults, validation returns the first applicable error in this order: non-player actor, concluded game, out-of-range cell, occupied cell, wrong-turn actor; a sender who is not one of the game's two players receives an identical error for every game status and cell; every rejected move leaves the game state unchanged.

**Validates: Requirements 11.5, 11.6, 11.7, 11.8, 11.9, 11.10**

### Property 23: Tic-tac-toe terminal-state detection is complete

For all reachable boards after an accepted move, any winning row, column, or diagonal produces `Won` with the participant owning that mark; otherwise a full board produces `Drawn`; otherwise the game remains active.

**Validates: Requirements 11.12, 11.13**

### Property 24: Game state broadcasts and lifecycle conclusions are canonical

For all accepted game moves, both players receive the complete resulting canonical state; for all active games, either player's departure or declined continuation produces `Abandoned`, and advancing the injected clock beyond the deadline produces `TimedOut`.

**Validates: Requirements 11.11, 11.14, 11.15, 11.16**

### Property 25: File-transfer consent is receiver-specific

For all transfer requests, acceptance is possible only when sender and receiver are different authorized participants in the same server and session and metadata satisfies policy; an accepted request is delivered only to the intended receiver, acceptance authorizes only the sender, and rejection notifies the sender and removes transfer state.

**Validates: Requirements 12.1, 12.2, 12.3, 12.4, 12.5**

### Property 26: Upload tokens are bound, expiring, and single-use

For all issued upload tokens and upload attempts, authorization succeeds at most once and only before expiry when transfer ID, session ID, sender ID, and receiver ID all match; missing, expired, reused, or mismatched tokens reject that request's bytes and leave the transfer, authorization, and temporary file unchanged.

**Validates: Requirements 12.6, 12.7**

### Property 27: Transfer access follows participant ownership

For all transfer state, tokens, temporary files, and participants, only the bound sender and receiver can perform their designated operation, and departure of either participant terminates the transfer and revokes authorization.

**Validates: Requirements 12.8, 12.9**

### Property 28: Streaming uploads enforce every byte and time bound

For all upload chunk sequences and clock advances, accepted bytes never exceed the declared size or configured maximum and never continue beyond upload timeout or transfer expiry; crossing any bound stops the upload and emits `file.failed`.

**Validates: Requirements 13.2, 13.3**

### Property 29: File digest validation gates delivery

For all uploaded byte sequences with a supplied SHA-256 digest, the server-computed digest equals the reference digest before delivery is authorized; a mismatch deletes temporary bytes, emits `file.failed`, and never produces a download authorization.

**Validates: Requirements 13.4, 13.5**

### Property 30: Transfer terminal states clean all temporary artifacts

For all valid transfers and all terminal outcomes including completion, rejection, cancellation, failure, expiry, participant departure, and session closure, the final externally visible event matches the outcome and transfer state, upload authorization, and temporary bytes are absent after cleanup.

**Validates: Requirements 13.8, 13.9, 13.10**

### Property 31: Client file metadata never grants trust

For all declared filenames, extensions, content types, sizes, and byte streams, varying metadata alone cannot change participant authorization, storage paths, enforced byte limits, digest results, or whether received bytes are automatically executed or opened.

**Validates: Requirements 13.11, 14.5**

### Property 32: Configuration validation is total and mode-safe

For all environment maps, parsing either produces a validated configuration with every required positive and internally consistent limit plus safe mode defaults, or returns a field-specific error before listener construction; hosted configurations always bind as required, disable discovery, require explicit public-session enablement, and require `LOCALCHAT_PUBLIC_URL`, failing with an error naming `LOCALCHAT_PUBLIC_URL` when it is absent; local configurations validate with or without `LOCALCHAT_PUBLIC_URL`; every validated configuration that has a public URL carries the normalized Public_Origin derived from it; local configurations accept `LOCALCHAT_ALLOWED_HOSTS` exactly when it is absent or blank, or is a comma-separated list of at most 32 valid DNS host names, and then carry the trimmed, lowercased names; any malformed or over-cap value, and any non-blank value in hosted mode, fails with an error naming `LOCALCHAT_ALLOWED_HOSTS` that does not contain the configured value.

**Validates: Requirements 14.1, 14.2, 18.1, 18.5, 18.6, 18.7, 19.1, 19.2, 19.3, 19.4, 19.5, 19.6, 19.8, 19.9, 19.10, 19.11, 19.12, 19.13, 19.14, 19.15**

### Property 33: Rate limits are independent and state-preserving on rejection

For all interleaved operation streams across session creations, PIN attempts, joins, messages, WebSocket connections, uploads, and name changes, each operation class is limited by its own configured scope and budget, and an over-limit rejection returns a typed limit error without applying the requested domain transition.

**Validates: Requirements 14.3, 14.4**

### Property 34: Diagnostic output redacts session content and secrets

For all structured diagnostic records containing PINs, reconnect credentials, upload tokens, file bytes, message content, or fields marked secret/content, the formatted output omits or redacts those values while retaining safe event family, lifecycle, and error metadata.

**Validates: Requirements 15.4, 15.5**

### Property 35: Ephemeral repositories retain no unintended durable state

For all domain transition sequences, the only non-memory session artifact permitted is an active authorized temporary file; after session removal or service restart, no session, participant, history, game, transfer, token, or uploaded-file state is restored.

**Validates: Requirements 5.11, 15.1, 15.2, 15.6, 18.4, 18.11**

### Property 36: Malformed and unauthorized commands fail closed

For all event families and generated malformed or unauthorized commands, decoding or authority handling returns a typed safe error, leaves canonical state unchanged, and does not expose secrets or membership details.

**Validates: Requirements 5.5, 6.8, 12.7, 12.8, 14.4, 17.6**

### Property 37: Independently implemented clients project canonical events equivalently

For all valid canonical server-event sequences, independently reducing the sequence in the TUI and Web client models and normalizing interface-specific presentation state produces equivalent participant, connection, chat, game, transfer, and error information without either application depending on the other.

**Validates: Requirements 2.7, 2.8, 17.10**

## Error Handling

### Error model

Core defines a closed `DomainError` hierarchy with stable protocol codes and safe user messages. Library errors use `thiserror`; application binaries may add `anyhow` context only at process boundaries. Internal causes are traced separately and are never copied into client responses.

```rust
pub struct ErrorPayload {
    pub code: ErrorCode,
    pub message: &'static str, // always the canonical safe message for `code`
    pub request_id: Option<RequestId>,
    pub field: Option<String>,
    pub retry_after_ms: Option<u64>,
}
```

Server-side construction always derives `message` from `ErrorCode::safe_message()`; callers cannot supply text. On receive, a known code's message must equal its canonical message exactly, compared as UTF-8 bytes. This exact-match check is in addition to the existing length bound (256 bytes), not a replacement for it. A mismatch makes the payload malformed: the received text is discarded and is never displayed or logged.

The transport preserves `request_id` only after it passes size and syntax checks. Error messages identify corrective action without revealing whether a protected session, participant, or transfer exists.

### Error categories

| Category | Representative codes | State effect | Connection effect |
|---|---|---|---|
| Protocol | `MALFORMED_MESSAGE`, `UNSUPPORTED_VERSION`, `WRONG_DIRECTION`, `MESSAGE_TOO_LARGE` | None | Unknown event is non-fatal; repeated or unsafe frame violations may close with a protocol reason |
| Isolation | `REALM_MISMATCH`, `CROSS_SERVER_FORBIDDEN` | None | Keep open unless request indicates repeated abuse |
| Identity | `INVALID_DISPLAY_NAME`, `NAME_CHANGE_LIMITED`, `INVALID_RECONNECT_STATE` | None | Keep open |
| Session | `SESSION_UNAVAILABLE`, `JOIN_REJECTED`, `SESSION_FULL`, `HOST_REQUIRED`, `SESSION_CLOSED` | None except explicit close transition | Keep open or close if session ended |
| Limit | `RATE_LIMITED`, `CAPACITY_EXCEEDED`, `UPLOAD_LIMIT_EXCEEDED` | Rejected operation has no domain effect | Include bounded retry metadata when safe |
| Chat | `EMPTY_MESSAGE`, `MESSAGE_TOO_LONG` | No message allocation or broadcast | Keep open |
| Game | `INACTIVE_GAME`, `CELL_OCCUPIED`, `CELL_OUT_OF_RANGE`, `NOT_A_PLAYER`, `NOT_YOUR_TURN` | Game unchanged | Keep open |
| Transfer | `FEATURE_UNAVAILABLE`, `TRANSFER_UNAVAILABLE`, `TRANSFER_NOT_AUTHORIZED`, `TOKEN_INVALID`, `TOKEN_EXPIRED`, `TOKEN_USED`, `SIZE_MISMATCH`, `HASH_MISMATCH`, `TRANSFER_EXPIRED` | Transfer fails or remains unchanged according to state machine | Keep WebSocket open; stop affected HTTP stream |
| Configuration | `INVALID_CONFIG`, `MISSING_SECURITY_LIMIT` | Server does not start | No listener exists |
| Internal I/O | `TEMPORARY_STORAGE_FAILURE`, `BROADCAST_LAGGED`, `SHUTDOWN_TIMEOUT` | Fail closed and schedule cleanup/resync | Close only affected operation/connection where possible |

### Recovery rules

- Unknown version-1 event names are recorded as bounded metadata and ignored without disconnecting.
- Error-code compatibility is handled by the enclosing two-stage codec for `system.error`, before conversion to the closed `ErrorPayload`. The current `ErrorPayload` decoder rejects unknown codes and is not changed by this rule. Stage one reads a bounded code token together with the already-validated envelope correlation metadata. Stage two maps the token to the local `ErrorCode` set and validates the canonical message:
  - Known code with its exact canonical message: a normal typed error.
  - Known code with a mismatched message: a malformed error payload. The peer text is discarded and not displayed or logged. An isolated violation keeps the connection open; the existing repeated or unsafe protocol-violation policy may close it.
  - Unknown code under a supported major version: a non-fatal compatibility outcome, distinct from `UnknownEventEnvelope`. Only validated correlation metadata needed to resolve the request is kept. The peer message and any other untrusted display text are discarded. The UI shows a fixed local fallback, for example `This server returned an error this client does not recognize.` The raw code may be kept only as bounded, escaped diagnostic metadata and is never shown as user-facing text. The connection stays open.
- Error codes are closed and stable for senders within a protocol major version, and adding a new code is a backward-compatible extension. The wire code and its canonical safe message form one versioned compatibility contract. Changing the canonical message of an existing code is wire-incompatible, because exact-match decoding rejects it, so it must not happen in protocol v1 and requires a new major version. Local UI wording changes map the unchanged code to local UI copy outside the wire payload instead of changing `safe_message()`. Version 1 stays the current version, and there is no minor-version negotiation.
- A WebSocket upgrade refused by the Origin rule or, in local mode, by the Host allowlist receives a plain HTTP `403 Forbidden` before the upgrade completes. It has no protocol error payload, spends no rate-limit budget, takes no task-tracker token, and its `Host` and `Origin` values are not logged; diagnostics record only whether Host or Origin caused the refusal, with route and mode.
- Broadcast lag triggers a canonical snapshot/resynchronization path. The client does not guess missing state.
- Disconnect moves an admitted participant into grace state. It does not immediately transfer host authority or delete identity.
- Temporary-file errors revoke authorization and initiate idempotent cleanup. A failed deletion is retried without restoring download access.
- Hash, size, or timeout errors stop upload processing immediately and emit one terminal transfer event where practical. Token errors reject only the offending request and emit no transfer event.
- Shutdown stops admission first, broadcasts `server.shutdown`, closes tracked tasks within a configured deadline, and runs session cleanup even when a client cannot receive the notice.
- Configuration errors include the environment field name and expected form but not its sensitive value.
- A resolved mDNS service that fails translation or `DiscoveryFilter` is dropped silently and does not affect other results or the connection. A daemon start failure leaves discovery off and shows the typed unavailable status; a daemon failure while on stops discovery and shows discovery as off.
- UI clients map typed codes to actionable status text and retain technical codes for troubleshooting. They do not expose Rust debug strings.

## Testing Strategy

### Test layers

The workspace uses complementary unit, property, integration, rendering, documentation, and deployment checks.

#### Unit and example tests

- Core examples cover known generated names, each name-validation error, PIN formatting with leading zeroes, host rejection, full sessions, and exact error-code precedence.
- Tic-tac-toe examples cover each winning line, representative draws, occupied cells, out-of-range cells, non-player moves, wrong turns, abandonment, and timeout.
- TUI reducer and keymap tests cover onboarding actions, help keys, errors, required actions, game overlay behavior, and broad-compatible logo use.
- Web DOM tests cover semantic regions, exact labels, focus behavior, status announcements, icon links, hosted/public-demo copy, the Isolation Notice, and narrow game/chat accessibility.
- Configuration examples cover absent environment variables and representative malformed values, including hosted mode without `LOCALCHAT_PUBLIC_URL` failing with an error naming it and local mode loading without it.
- `LOCALCHAT_ALLOWED_HOSTS` examples cover absent, empty, and whitespace-only values; trimming and lowercasing; and field-specific errors that name the key without echoing the value for an empty entry, a port, a scheme, a path, a wildcard, an IP literal, a trailing dot, a leading or trailing hyphen, a 64-byte label, a name over 253 bytes, 33 entries, and any non-blank value in hosted mode.
- Origin-policy examples cover, in local mode, an accepted missing `Origin`, an accepted same-origin `Origin` (including default-port and host-case normalization), and `403` for a cross-site `Origin`, `null`, and a malformed value; and, in hosted mode, an accepted Public_Origin and `403` for a missing `Origin`, `null`, a malformed value, and a different origin.
- Host-allowlist examples cover, in local mode, `403` when `Origin` and `Host` are both `evil.example:8787`, `403` for a missing `Origin` with a non-allowed `Host`, accepted IPv4, bracketed IPv6, and `localhost` hosts with and without a port, `localhost` in mixed case, a configured name accepted case-insensitively, and `403` for `foo.localhost`, `localhost.`, an unbracketed IPv6 value, a missing `Host`, a repeated `Host`, and a malformed port; and, in hosted mode, that a non-allowed `Host` with the Public_Origin is still accepted and Origin outcomes are unchanged.
- Download examples verify attachment disposition, sanitized filename, conservative content type, and anti-sniffing headers.

#### Property-based tests

Rust property tests use the maintained `proptest` crate rather than a custom generator framework. Each correctness property has exactly one corresponding property test, configured for at least 100 cases; the default target is 256 cases for pure Core logic and 100 cases for in-memory adapter properties. Stateful tests use generated command sequences and a small reference model. Shrinking must remain enabled.

Each test includes a comment with this exact form:

```rust
// Feature: localchat-foundation, Property 14: Chat history is the bounded canonical suffix
```

Generators enforce valid preconditions for legal-state properties and deliberately generate invalid combinations for rejection properties. Specialized strategies cover:

- supported and unknown protocol envelopes, including every known error code/canonical-message pair, known codes paired with bounded ASCII and non-ASCII mismatched text, and unknown error codes;
- a compatibility guard that fails when the canonical message of an existing v1 error code changes, so such a change is gated by a new major version;
- valid/invalid display-name strings and boundary byte lengths;
- session lifecycle command sequences;
- timestamp ties and history capacities;
- reachable tic-tac-toe boards rather than arbitrary impossible boards for terminal-state properties;
- transfer chunk boundaries, token bindings, and cleanup outcomes;
- environment maps and operation streams;
- terminal dimensions, browser origins, and canonical event streams.

Property tests run against pure Core logic or in-memory fakes. They do not perform hundreds of real sockets, filesystem operations, Zola builds, or Render calls.

#### Integration tests

- Each application has its own integration suite and can run that suite using only the application and its relevant shared crates; neither suite imports the other application or waits for the other suite.
- Rocket asynchronous clients exercise HTTP routes, WebSocket upgrades and their Origin and Host policy on both routes (allowed requests upgrade; rejected Origin or Host values get `403`, spend no connection budget, and leave no tracked task), managed state, health checks, static assets, `/docs`, upload/download authorization, and graceful shutdown. Tests that depend on shutdown fairings explicitly terminate the test client.
- Two independently built server fixtures, one per realm, verify that identifiers and traffic cannot cross registries without requiring either application to link to the other.
- The TUI adapter and Web adapter each run the shared canonical protocol fixture catalog in their own suite and emit or expose normalized logical outcomes for later review.
- Transfer tests use a per-test temporary directory outside configured static roots and verify deletion after every terminal outcome.
- LAN discovery uses an in-memory network abstraction. No deterministic suite depends on multicast availability or a real LAN. The mDNS adapter's interface selection and resolved-service translation are pure functions covered by unit tests, including an encode-then-translate round trip of TXT properties. A real-multicast smoke test, if present, is `#[ignore]` and excluded from `cargo test --workspace`.
- Restart tests create a new service state rather than reusing a registry and verify that no session data returns.
- Manifest architecture checks reject any application dependency on the other application or on the other product's interface crate.

#### Post-development terminology and parity review

After both applications have independently completed the core capabilities named in Requirement 20, a workspace-level review performs the cross-product checks. The review is outside both application dependency graphs and does not gate development of either product track.

- Compare user-facing labels and hosting-context terminology against the approved label list and exact Isolation Notice.
- Apply the same canonical protocol fixture catalog separately to each application's completed adapter and compare normalized participant, connection, chat, game, transfer, and error outcomes.
- Review session-realm wording, presence states, validation errors, host controls, and game lifecycle behavior for requirement-level parity while allowing interface-specific presentation.
- Record mismatches against the requirement or shared protocol contract they violate. Fix the product that diverges; change a shared crate only when the shared contract itself is defective.
- Do not satisfy parity by importing code, reducers, assets, test helpers, or generated output from one application into the other.

Property 37 is executed in this post-development review harness with generated canonical event sequences. The harness runs each application adapter independently and compares only normalized outputs, so the property test verifies parity without creating an application-to-application code dependency.

#### Rendering and accessibility tests

- Ratatui uses `TestBackend` at configured wide, narrow, and minimum supported dimensions. Buffer snapshots assert region presence and layout invariants without coupling every cell to styling.
- Browser tests use DOM-level fixtures to verify labels, roles, live regions, keyboard submission, focus restoration, responsive controls, and scroll reducer behavior.
- Browser-shell tests verify the tags required by the selected styling path, the `apps/localchat-web/style.css` reference, and the absence of a Node/package-manager build requirement.
- If implementation selects a simpler CDN or plain-CSS fallback, tests verify that selected result without requiring dormant implementations of the rejected styling options.
- Static checks reject vendored framework distributions, generated utility catalogs, duplicate theme files, and unused bulk component CSS in `apps/localchat-web/style.css`; no arbitrary byte threshold replaces review of whether each rule supports the application.
- Accessibility tests verify that semantic regions, names, keyboard operation, focus behavior, and live status announcements remain defined independently of Tailwind utility and daisyUI component classes.
- CSS breakpoint checks assert state/region availability; visual appearance may use lightweight snapshots, but semantic interaction tests remain authoritative.

#### Documentation and declaration checks

- `zola check`, run from `docs/`, validates content and links where the environment permits network checks.
- `zola build --output-dir ../apps/localchat-web/public/docs --force`, run from `docs/`, verifies the required output path in build/CI, not during unit tests.
- An event-catalog parity test checks that each implemented protocol event has direction, fields, errors, and a JSON example in developer documentation.
- A feature-inventory check prevents planned functionality from being described as available.
- Declaration checks compare the substantive LocalSend reference table and status between root and documentation copies.

#### Security tests

- Redaction tests use sentinel secrets and content and scan structured output for exact and encoded forms. Origin- and Host-rejection diagnostics are checked the same way with sentinel `Origin` and `Host` values, and `LOCALCHAT_ALLOWED_HOSTS` configuration errors are checked with a sentinel entry.
- Authorization tests vary participant, session, realm, connection, transfer, and token components independently.
- Limits test exact boundaries, one-beyond boundaries, replenishment, and independent operation classes using fake time.
- File tests cover traversal-like names, Unicode/confusable names, MIME/extension disagreement, oversized chunks, slow uploads, hash mismatch, token replay, and cross-participant access.
- Fuzzing may supplement property tests for protocol decoding and filename sanitization, but fuzz targets do not replace the specified properties.

### Determinism

All time-sensitive Core and server tests inject a fake monotonic clock. All randomness-sensitive tests inject deterministic byte streams. Network tests use loopback or in-memory transports. File tests use isolated temporary roots. No test relies on sleeps to cross expiration boundaries.

### Workspace validation

Once implementation exists, completion requires these non-interactive checks:

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cd docs
zola check
zola build --output-dir ../apps/localchat-web/public/docs --force
```

This design phase does not run those commands because no Rust workspace or application code has been initialized and the requested scope is `design.md` only.

### Requirement coverage outside property tests

UI appearance, static asset references, source ownership, dependency direction, documentation structure, deployment commands, and delivery gates are checked with example, snapshot, integration, or smoke tests. Property-based testing is reserved for input-varying Core logic, reducers, policy functions, and in-memory state machines where repeated generated cases add fault-finding value.
