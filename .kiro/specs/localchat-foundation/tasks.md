# Implementation Plan: LocalChat Foundation

## Overview

Implement LocalChat as a Rust workspace with one authoritative shared domain model and two isolated products. Build the shared foundation first, then run the LocalChat TUI and LocalChat Web work streams independently against the same protocol contract. Gate PIN hardening, game integration, LAN discovery, optional file transfer, and Render configuration on the prerequisite checkpoints defined in Requirement 20. Every property test uses `proptest`, a deterministic clock/random source or in-memory adapter as appropriate, and its own test module so independently scheduled tasks do not edit the same file.

## Tasks

- [x] 1. Initialize the Rust workspace and dependency boundaries
  - [x] 1.1 Create the workspace and six crate manifests
    - Create the root Rust 2021 workspace and manifests for the four shared crates and two application crates.
    - Declare only the dependency directions approved in the design; keep each application independent of the other application and its interface crate.
    - Add baseline library or binary entry points so every workspace member can compile independently.
    - _Requirements: 2.1, 2.2, 2.3, 2.4, 2.5, 20.1_

  - [x] 1.2 Add deterministic foundation primitives
    - Implement injected clock and random-source traits, deterministic test implementations, canonical timestamps, and strongly typed identifiers.
    - Add redacted secret wrappers for PINs, reconnect credentials, and upload tokens without exposing secret values through formatting.
    - _Requirements: 3.2, 5.1, 15.4, 17.15_

  - [ ]* 1.3 Add workspace architecture tests
    - Verify manifests reject shared-crate dependencies on applications and reject either application depending on the other application or its interface crate.
    - Verify each application and its relevant shared crates can be selected and compiled without selecting the other application.
    - _Requirements: 2.5, 17.11, 20.1_

- [x] 2. Implement Core errors, identity, and protocol
  - [x] 2.1 Implement typed errors and safe protocol error payloads
    - Define the closed domain error hierarchy, stable error codes, safe messages, field metadata, and bounded retry metadata using `thiserror`.
    - Keep internal causes and secrets out of client-visible payloads.
    - _Requirements: 1.5, 4.6, 5.4, 5.5, 7.6, 11.5, 14.4_

  - [x] 2.2 Implement display-name generation, validation, and disambiguation
    - Add curated adjective and animal modules, cryptographically sourced generation, configurable byte-length validation, sanitization, and participant-ID-based duplicate presentation data.
    - Expose pure Core APIs usable by both product clients and server-side revalidation.
    - _Requirements: 3.1, 3.2, 3.3, 3.6, 3.7, 3.10, 15.7_

  - [x] 2.3 Implement the version 1 protocol type hierarchy and codec
    - Define direction-specific event enums and envelope types for identity, session, presence, chat, game, transfer, and system families.
    - Implement stable dotted event names, readable JSON encoding, two-stage decoding, correlation rules, version checks, and non-fatal unknown-event outcomes.
    - Include the complete transfer event contract even when the runtime capability is disabled.
    - _Requirements: 4.1, 4.2, 4.3, 4.4, 4.5, 4.6, 4.7, 4.8, 4.9, 4.10_

  - [ ]* 2.4 Write property test for generated display-name grammar
    - **Property 3: Generated display names satisfy the private-label grammar**
    - Create `skeleton-core` property tests with deterministic secure-source bytes and curated-list membership checks.
    - **Validates: Requirements 3.2, 3.3, 15.7**

  - [ ]* 2.5 Write property test for display-name validation policy
    - **Property 4: Display-name validation matches policy**
    - Generate ASCII, Unicode, control, delimiter, empty, and boundary-length inputs.
    - **Validates: Requirements 3.6, 3.7**

  - [ ]* 2.6 Write property test for protocol serialization fidelity
    - **Property 6: Protocol serialization fidelity**
    - Generate every supported event variant and correlated or uncorrelated envelope form.
    - **Validates: Requirements 4.2, 4.3, 4.4, 4.8, 4.9, 17.5**

  - [ ]* 2.7 Write property test for protocol version and unknown-event handling
    - **Property 7: Protocol version and unknown-event handling**
    - Generate known, unknown, malformed, version 1, and unsupported-version envelopes without socket I/O.
    - **Validates: Requirements 4.5, 4.6, 4.7**

  - [ ]* 2.8 Add identity and protocol example tests
    - Cover exact validation errors, generated leading zeroes, all event wire names, direction rejection, and safe error serialization.
    - _Requirements: 3.1, 3.7, 4.8, 17.1, 17.5_

- [x] 3. Implement Core session, presence, chat, authority, and limits
  - [x] 3.1 Implement independent rate-limit primitives and policies
    - Define operation classes, scope keys, token or window policies, deterministic state transitions, expiry, and typed limit decisions.
    - Keep budgets independent for PIN attempts, joins, messages, WebSocket connections, uploads, and display-name changes.
    - _Requirements: 2.1, 14.1, 14.3, 14.4_

  - [x] 3.2 Implement session creation, pending joins, host controls, and lifecycle
    - Implement secure session ID, PIN, and host participant creation; host-approved pending joins; capacity enforcement; leave, close, expiry, and declarative cleanup plans.
    - Keep all session-owned state in memory and make closing sessions reject new operations.
    - _Requirements: 5.1, 5.2, 5.3, 5.4, 5.5, 5.6, 5.7, 5.8, 5.9, 5.11_

  - [x] 3.3 Implement canonical presence and reconnect transitions
    - Model connected, grace-period, and removed participants plus pending requests.
    - Issue opaque realm/session/participant-bound reconnect credentials and enforce before-deadline restoration, after-deadline new identity, and optional role/name restoration policy.
    - _Requirements: 6.1, 6.2, 6.5, 6.6, 6.7, 6.8_

  - [x] 3.4 Implement bounded canonical chat
    - Validate membership, byte length, and message rate; assign server IDs, timestamps, and monotonic sequence values; retain the configured suffix; emit history and broadcasts.
    - Ensure invalid submissions have no allocation, history, or broadcast effect.
    - _Requirements: 7.1, 7.2, 7.3, 7.4, 7.5, 7.6, 7.7_

  - [x] 3.5 Implement the authoritative command dispatcher
    - Build trusted command context handling and validate realm, credentialed identity, limits, fields, and authorization before atomic domain transitions.
    - Ignore client-supplied canonical role, ownership, identity, and turn claims in favor of session state.
    - _Requirements: 1.5, 1.6, 2.6, 3.9, 3.11, 14.5_

  - [ ]* 3.6 Write property test for server authority
    - **Property 2: Server authority controls canonical state**
    - Generate valid and forged identity, role, ownership, and turn inputs against trusted contexts.
    - **Validates: Requirements 2.6, 3.11, 14.5**

  - [ ]* 3.7 Write property test for name changes and duplicate disambiguation
    - **Property 5: Name changes preserve participant identity and disambiguate duplicates**
    - Generate valid changes and sessions with colliding display names.
    - **Validates: Requirements 3.9, 3.10**

  - [ ]* 3.8 Write property test for secure session creation
    - **Property 8: Session creation establishes secure host state**
    - Generate deterministic random streams, including PIN values with leading zeroes.
    - **Validates: Requirements 5.1**

  - [ ]* 3.9 Write property test for the join lifecycle
    - **Property 9: Join lifecycle follows approval, capacity, and privacy rules**
    - Generate valid, invalid, expired, limited, rejected, approved, and over-capacity attempts.
    - **Validates: Requirements 5.2, 5.3, 5.4, 5.5, 5.6**

  - [ ]* 3.10 Write property test for canonical presence events
    - **Property 11: Presence events equal canonical presence**
    - Compare join and connection event projections with post-transition state.
    - **Validates: Requirements 6.1, 6.2**

  - [ ]* 3.11 Write property test for reconnect identity continuity
    - **Property 12: Reconnection credentials determine identity continuity**
    - Generate credential bindings and fake-clock advances around the grace deadline.
    - **Validates: Requirements 6.5, 6.6, 6.7, 6.8**

  - [ ]* 3.12 Write property test for accepted chat ordering
    - **Property 13: Accepted chat messages are unique, canonical, and ordered**
    - Generate timestamp ties, multiple senders, and arbitrary client-clock values.
    - **Validates: Requirements 7.1, 7.2, 7.3**

  - [ ]* 3.13 Write property test for bounded chat history
    - **Property 14: Chat history is the bounded canonical suffix**
    - Generate positive capacities and accepted message sequences.
    - **Validates: Requirements 7.4, 7.5**

  - [ ]* 3.14 Write property test for invalid chat rejection
    - **Property 15: Invalid chat leaves history unchanged**
    - Generate empty, over-limit, and rate-exceeding submissions and compare complete pre/post state.
    - **Validates: Requirements 7.6**

  - [ ]* 3.15 Write property test for independent rate limits
    - **Property 33: Rate limits are independent and state-preserving on rejection**
    - Generate interleaved operation streams and fake-clock replenishment.
    - **Validates: Requirements 14.3, 14.4**

  - [ ]* 3.16 Write property test for fail-closed commands
    - **Property 36: Malformed and unauthorized commands fail closed**
    - Generate malformed or unauthorized commands across all currently implemented event families and compare canonical state before and after.
    - **Validates: Requirements 5.5, 6.8, 12.7, 12.8, 14.4, 17.6**

- [x] 4. Implement Core turn-based games and tic-tac-toe
  - [x] 4.1 Define the extensible turn-based game interface and invitation lifecycle
    - Implement scoped, expiring invitations, accept/decline transitions, unique game IDs, distinct mark assignment, and canonical events.
    - Keep game events independent of chat events.
    - _Requirements: 11.1, 11.2, 11.3, 11.17_

  - [x] 4.2 Implement tic-tac-toe moves and conclusions
    - Implement the fixed validation precedence, immutable rejection, legal moves, win-before-draw evaluation, abandonment, declined continuation, and injected-clock timeout.
    - Emit complete canonical game state after accepted moves.
    - _Requirements: 11.4, 11.5, 11.6, 11.7, 11.8, 11.9, 11.10, 11.11, 11.12, 11.13, 11.14, 11.15, 11.16_

  - [ ]* 4.3 Write property test for game invitations
    - **Property 20: Game invitations are scoped and create distinct players**
    - Generate same-session participant pairs, invitation outcomes, and stale invitations.
    - **Validates: Requirements 11.1, 11.2, 11.3**

  - [ ]* 4.4 Write property test for legal tic-tac-toe moves
    - **Property 21: Legal tic-tac-toe moves preserve board invariants**
    - Generate reachable active boards and legal moves only.
    - **Validates: Requirements 11.4**

  - [ ]* 4.5 Write property test for tic-tac-toe error precedence
    - **Property 22: Tic-tac-toe move errors follow fixed precedence**
    - Generate requests with overlapping faults and assert the first error follows the order non-player actor, concluded game, out-of-range cell, occupied cell, wrong-turn actor, with unchanged state after every rejection.
    - Assert that a sender who is not one of the game's two players receives an identical error for every game status and cell.
    - **Validates: Requirements 11.5, 11.6, 11.7, 11.8, 11.9, 11.10**

  - [ ]* 4.6 Write property test for terminal-state detection
    - **Property 23: Tic-tac-toe terminal-state detection is complete**
    - Generate reachable boards covering every winning line, full draws, and active states.
    - **Validates: Requirements 11.12, 11.13**

  - [ ]* 4.7 Write property test for game broadcasts and conclusions
    - **Property 24: Game state broadcasts and lifecycle conclusions are canonical**
    - Generate accepted moves, participant departures, declined continuation, and fake-clock timeout transitions.
    - **Validates: Requirements 11.11, 11.14, 11.15, 11.16**

- [x] 5. Define the disabled-by-default transfer contract in Core
  - [x] 5.1 Implement transfer metadata, states, validation, and capability gating
    - Define sanitized metadata, untrusted content metadata, transfer states, upload authorization bindings, terminal outcomes, and declarative cleanup actions without file I/O.
    - Return `FEATURE_UNAVAILABLE` when file transfer is disabled; do not yet implement enabled upload or download behavior.
    - _Requirements: 2.1, 12.2, 12.6, 12.10, 13.11_

  - [ ]* 5.2 Add disabled-capability transfer tests
    - Verify every transfer command decodes consistently and returns the typed unavailable result without creating transfer state when the capability is off.
    - _Requirements: 4.10, 12.10, 17.8_

- [x] 6. Implement essential shared server infrastructure
  - [x] 6.1 Implement validated environment configuration and capability sets
    - Parse local and hosted modes, safe defaults, listener settings, positive limits, durations, temporary paths, discovery state, and public-session enablement into validated types before startup.
    - Enforce cross-field constraints and field-specific errors.
    - Include the session-creation rate limit with the other limits; hosted mode sets a strict session-creation limit.
    - Include the total session cap (`LOCALCHAT_MAX_SESSIONS`, nonzero) with the other limits; hosted mode sets a strict cap, and the registry refuses `session.create` with `CAPACITY_EXCEEDED` at the cap before any session or PIN is made.
    - _Requirements: 10.6, 14.1, 14.2, 14.4, 18.1, 18.5, 18.6, 18.7, 19.1, 19.2, 19.3, 19.4, 19.6, 19.8_

  - [x] 6.2 Implement the concurrent in-memory session registry
    - Store realm-bound sessions with session-scoped synchronization, atomic transitions, deterministic event sequencing, and bounded broadcast channels.
    - Release locks before all network, broadcast, hash, and file awaits.
    - _Requirements: 1.3, 1.6, 5.11, 18.4_

  - [x] 6.3 Implement Rocket application state, health, and WebSocket adapters
    - Register thread-safe managed state, `/healthz`, frame limits, connection identities, direction-aware codec handling, correlated errors, broadcasts, lag resynchronization, and origin-compatible upgrade routes.
    - Keep transport adapters from mutating sessions directly.
    - _Requirements: 2.2, 4.5, 4.6, 4.7, 5.10, 14.3, 18.2, 18.3_

  - [x] 6.4 Implement expiration and graceful-shutdown supervision
    - Track session, reconnect, game, transfer, and rate-limit deadlines with an injected clock.
    - Stop admission, broadcast `server.shutdown`, bound task completion, and execute idempotent session cleanup.
    - _Requirements: 5.9, 5.10, 15.2, 15.6_

  - [x] 6.5 Implement structured diagnostics and redaction
    - Emit bounded lifecycle, connection, event-family, realm, and error metadata while excluding PINs, reconnect credentials, upload tokens, file bytes, and complete chat bodies.
    - _Requirements: 15.3, 15.4, 15.5_

  - [ ]* 6.6 Write property test for session realm isolation
    - **Property 1: Session realm isolation**
    - Generate realm, registry, session, and participant combinations and assert mismatches leave all registries unchanged.
    - **Validates: Requirements 1.1, 1.2, 1.3, 1.5, 1.6, 18.8**

  - [ ]* 6.7 Write property test for total mode-safe configuration
    - **Property 32: Configuration validation is total and mode-safe**
    - Generate environment maps with missing, valid, malformed, zero, and inconsistent values.
    - **Validates: Requirements 14.1, 14.2, 18.1, 18.5, 18.6, 18.7, 19.1, 19.2, 19.3, 19.4, 19.5, 19.6, 19.8, 19.9**

  - [ ]* 6.8 Write property test for diagnostic redaction
    - **Property 34: Diagnostic output redacts session content and secrets**
    - Generate sentinel secrets and content in structured fields and scan formatted output for raw and encoded forms.
    - **Validates: Requirements 15.4, 15.5**

  - [ ]* 6.9 Write property test for ephemeral repositories
    - **Property 35: Ephemeral repositories retain no unintended durable state**
    - Generate lifecycle sequences, remove or restart service state, and assert no session-owned data is restored.
    - **Validates: Requirements 5.11, 15.1, 15.2, 15.6, 18.4, 18.11**

  - [ ]* 6.10 Add shared server integration tests
    - Exercise managed state, health, WebSocket decoding, unknown events, broadcast resynchronization, expiration, shutdown-client termination, and independent realm registries with Rocket's asynchronous test client.
    - _Requirements: 4.7, 5.9, 5.10, 17.11, 18.2_

  - [x] 6.11 Enforce the WebSocket upgrade Origin policy
    - Make `LOCALCHAT_PUBLIC_URL` required in hosted mode with a field-specific error, derive the normalized Public_Origin, and keep it optional in local mode; update existing hosted-mode test helpers and fixtures that omit it.
    - Check `Origin` on both WebSocket upgrade routes (`/api/events` and `/api/sessions/<session>/events`) before upgrading: local mode accepts no Origin or a same-origin Origin (host and port match `Host`); hosted mode accepts only Public_Origin; everything else gets a plain 403, spends no rate-limit budget, and is not logged with its value.
    - Add tests for allowed and rejected origins, including at minimum: a same-origin Origin is accepted in local mode; a cross-site Origin gets 403 in local mode; Origin `null` gets 403; a missing Origin is accepted in local mode but rejected (403) in hosted mode; the configured Public_Origin is accepted in hosted mode and a different origin gets 403; hosted configuration without `LOCALCHAT_PUBLIC_URL` fails with an error naming it.
    - Update the developer guide and user manual pages that describe `LOCALCHAT_PUBLIC_URL`, WebSocket connections, or security to match; do not create or change `render.yaml`.
    - _Requirements: 14.9, 14.10, 14.11, 14.12, 14.13, 14.14, 14.15, 18.3, 19.5, 19.9_

  - [x] 6.12 Enforce the local-mode Host allowlist on WebSocket upgrades
    - Add optional `LOCALCHAT_ALLOWED_HOSTS` parsing and validation (comma-separated DNS names, surrounding whitespace trimmed, lowercase-normalized, at most 32 entries, field-specific error naming the key without echoing the value) and reject a non-blank value in hosted mode.
    - In local mode, require every upgrade on both routes (`/api/events` and `/api/sessions/<session>/events`) to carry exactly one `Host` whose host is an IPv4 literal, a bracketed IPv6 literal, `localhost` (exact, case-insensitive), or a configured name, in addition to the existing Origin rule; reject others with a plain 403 before upgrading, spending no budget, taking no task-tracker token, and never logging the Host value. Leave hosted-mode upgrade behavior unchanged.
    - Add tests including at minimum: `Origin` and `Host` both `evil.example:8787` gets 403 in local mode; a missing Origin with a non-allowed Host gets 403 in local mode; IPv4, bracketed IPv6, and `localhost` Hosts are accepted; a configured name is accepted (case-insensitively) and `foo.localhost` is rejected; malformed `LOCALCHAT_ALLOWED_HOSTS` entries and setting it in hosted mode fail with an error naming the key; hosted-mode behavior is unchanged.
    - Update the developer guide and user manual pages describing configuration, WebSocket connections, debugging 403s, and security; note that a TUI joining a local network session by host name needs that name in `LOCALCHAT_ALLOWED_HOSTS` on the host's server. Do not create or change `render.yaml`.
    - _Requirements: 14.9, 14.10, 14.14, 14.15, 14.16, 14.17, 19.10, 19.11, 19.12, 19.13, 19.14, 19.15_

- [x] 7. Checkpoint - Verify the shared foundation gate
  - Ensure all shared Core and server tests pass, ask the user if questions arise.

- [x] 8. Build the independent LocalChat TUI core-capability work stream
  - [x] 8.1 Implement reusable TUI state, reducers, layout, editor, and widgets
    - Implement onboarding, connection state, canonical event reduction, chat scroll anchoring, participant states, input editing, typed statuses, action bar, help overlay, and responsive layout in `skeleton-tui`.
    - Keep game, discovery, and file controls capability-gated while retaining keyboard access points.
    - _Requirements: 2.3, 2.7, 6.3, 7.8, 7.9, 8.2, 8.4, 8.5, 8.6, 8.7, 8.8, 16.1, 16.2_

  - [x] 8.2 Implement the LocalChat TUI application shell and core flows
    - Compose only `skeleton-core`, `skeleton-server`, and `skeleton-tui` for `Realm::LocalNetwork`.
    - Implement display-name accept/regenerate/edit/preserve, host or join flows, presence, chat, leave/end actions, connection status, and broad-compatibility loading of the existing minimalist ASCII logo.
    - Do not import Web code, assets, fixtures, or generated output.
    - _Requirements: 1.1, 3.4, 3.8, 5.7, 6.3, 8.1, 8.2, 8.3, 8.6, 8.8_

  - [ ]* 8.3 Write property test for TUI layout and editing
    - **Property 17: TUI layout and editor remain operable at supported sizes**
    - Generate terminal dimensions and editing action sequences against a reference editor model using Ratatui `TestBackend`.
    - **Validates: Requirements 8.4, 8.5, 17.9**

  - [ ]* 8.4 Add LocalChat TUI core integration tests
    - Test local-network hosting and joining, onboarding, presence, chat history, scrolling, required key actions, typed errors, narrow/wide layouts, offline help, and independence from Web workspace members.
    - _Requirements: 1.1, 2.7, 3.4, 6.3, 7.5, 7.8, 7.9, 8.1, 8.2, 8.4, 8.7, 17.9_

- [x] 9. Build the independent LocalChat Web core-capability work stream
  - [x] 9.1 Implement reusable Web shell, reducer, endpoint helpers, and responsive controls
    - Build semantic HTML, responsive styling, and small JavaScript modules for onboarding, canonical event reduction, chat scrolling, participants, composer, actions, live statuses, focus, and origin-derived HTTP/WebSocket URLs.
    - First integrate the preferred daisyUI 5 and Tailwind CSS 4 jsDelivr tags with the existing `apps/localchat-web/style.css` theme.
    - If compatibility or loading issues remain after attempting a fix, simplify to a compatible CDN method such as Tailwind-only and adapt `style.css`; if no CDN framework method is reliable, remove the framework CDN tags and adapt `style.css` to plain CSS.
    - Keep `style.css` application-specific and small: include only used rules, do not vendor framework distributions or generated utility catalogs, and do not create duplicate theme stylesheets.
    - Keep game and file controls capability-gated. Use no JavaScript application framework, Node runtime, package manager, bundler, or frontend build pipeline, and keep semantic accessibility behavior independent of styling classes.
    - _Requirements: 2.4, 2.8, 6.4, 7.8, 7.9, 9.1, 9.2, 9.3, 9.4, 9.6, 9.9, 9.10, 9.11, 9.12, 9.13, 9.14, 9.15, 19.7_

  - [x] 9.2 Implement the LocalChat Web application shell and core flows
    - Compose only `skeleton-core`, `skeleton-server`, and `skeleton-web` for `Realm::HostedWeb`.
    - Implement browser-local name generation/preservation, hosted session flows, presence, chat, leave/end actions, required labels, Public demo identity, exact Isolation Notice, and existing favicon/touch-icon serving.
    - Do not import TUI code, assets, fixtures, or generated output and do not mount discovery behavior.
    - _Requirements: 1.2, 1.4, 1.7, 3.5, 3.8, 5.7, 9.1, 9.5, 9.6, 9.7, 10.5_

  - [ ]* 9.3 Write property test for browser endpoints and responsive state
    - **Property 18: Browser endpoint and responsive-state derivation is origin-safe**
    - Generate HTTP/HTTPS origins, authorities, paths, and viewport widths.
    - **Validates: Requirements 9.3, 9.4, 18.3, 19.7**

  - [ ]* 9.4 Add LocalChat Web core integration tests
    - Test hosted-web creation/join, onboarding, presence, chat history, scroll behavior, semantic controls, focus, status announcements, icons, hosted/public-demo copy, exact isolation text, the selected styling path and stylesheet loading, focused stylesheet contents, styling-independent accessibility, and independence from TUI workspace members and Node frontend tooling.
    - Do not retain or test unused fallback implementations once a reliable styling path is selected.
    - _Requirements: 1.2, 1.4, 1.7, 2.8, 3.5, 6.4, 7.5, 7.8, 7.9, 9.1, 9.2, 9.5, 9.10, 9.11, 9.12, 9.13, 9.14, 9.15, 17.10, 17.16_

- [x] 10. Checkpoint - Verify both independent core-capability work streams
  - Ensure each product independently passes identity, session, presence, and chat integration tests with only its relevant shared crates, ask the user if questions arise.

- [x] 11. Add PIN hardening and tic-tac-toe to each product independently
  - [x] 11.1 Integrate PIN privacy, host approval, and tic-tac-toe into LocalChat TUI
    - Wire pending join approval/rejection, capacity and rate outcomes, invitations, game controls, canonical game rendering, and chat-preserving game overlays into the TUI only.
    - _Requirements: 5.2, 5.3, 5.4, 5.5, 8.9, 11.1, 11.2, 11.3, 11.11_

  - [x] 11.2 Integrate PIN privacy, host approval, and tic-tac-toe into LocalChat Web
    - Wire pending join approval/rejection, capacity and rate outcomes, invitations, accessible game controls, canonical game rendering, and narrow-screen chat access into the Web application only.
    - _Requirements: 5.2, 5.3, 5.4, 5.5, 9.8, 11.1, 11.2, 11.3, 11.11_

  - [ ]* 11.3 Add TUI PIN and game integration tests
    - Exercise host approval, private failure responses, invite outcomes, legal and rejected moves, game conclusions, and chat visibility while the game view is open.
    - _Requirements: 5.2, 5.3, 5.4, 5.5, 8.9, 17.2, 17.4_

  - [ ]* 11.4 Add Web PIN and game integration tests
    - Exercise host approval, private failure responses, invite outcomes, legal and rejected moves, game conclusions, accessible controls, and narrow-screen chat access.
    - _Requirements: 5.2, 5.3, 5.4, 5.5, 9.8, 17.4, 17.10_

- [x] 12. Checkpoint - Verify the core capability gate for both products
  - Ensure both products pass identity, session, presence, chat, PIN, and tic-tac-toe integration tests independently, ask the user if questions arise.

- [x] 13. Implement the post-development terminology and capability-parity harness
  - [x] 13.1 Add independent canonical fixture runners and normalized result comparison
    - Run the shared event catalog separately through each completed product adapter and compare normalized participant, connection, chat, game, transfer-capability, and error outcomes.
    - Add source/manifest checks that prevent parity from introducing cross-application imports, fixtures, assets, or build dependencies.
    - _Requirements: 1.1, 1.2, 2.7, 2.8, 17.10, 17.11_

  - [x] 13.2 Add automated terminology and required-label checks
    - Scan rendered product fixtures for the approved labels, hosting contexts, Public demo wording, and exact Isolation Notice while rejecting ambiguous standalone realm labels.
    - _Requirements: 1.4, 1.7, 8.3, 8.8, 9.6, 9.7, 16.5, 18.12_

  - [ ]* 13.3 Write property test for chat viewport intent
    - **Property 16: Chat viewport preserves user intent**
    - Generate canonical accepted-message sequences and following or anchored viewport states for each client reducer independently.
    - **Validates: Requirements 7.8, 7.9**

  - [ ]* 13.4 Write property test for independent client parity
    - **Property 37: Independently implemented clients project canonical events equivalently**
    - Generate canonical event sequences, run each adapter independently, normalize interface-specific state, and compare logical outcomes.
    - **Validates: Requirements 2.7, 2.8, 17.10**

- [x] 14. Implement the gated TUI-only LAN discovery capability
  - [x] 14.1 Implement the shared discovery abstraction and safe record filtering
    - Add no-op and in-memory adapters, short-lived realm-tagged records, current-LAN filtering, lifecycle control, and typed unavailable outcomes for unsupported or hosted contexts.
    - Add no concrete external discovery crate in this task. The mDNS crates (`mdns-sd`, `if-addrs`) are now approved and are added and implemented by Task 14.5.
    - _Requirements: 2.2, 10.2, 10.5, 10.6, 10.7_

  - [x] 14.2 Integrate explicit opt-in Nearby sessions into LocalChat TUI
    - Add keyboard activation, on/off status, advertisement/listing controls, result filtering, and selection through the existing host-approved pending join flow.
    - Keep discovery absent from LocalChat Web.
    - _Requirements: 10.1, 10.2, 10.3, 10.4, 10.7_

  - [ ]* 14.3 Write property test for discovery boundaries
    - **Property 19: Discovery filtering and joining preserve boundaries**
    - Generate realm, subnet, expiry, and approval combinations using the in-memory network adapter.
    - **Validates: Requirements 10.3, 10.7**

  - [ ]* 14.4 Add deterministic discovery integration tests
    - Test explicit activation, status display, record expiry, hosted/off-LAN rejection, host approval, and Web unavailability without real multicast or LAN timing.
    - _Requirements: 10.1, 10.2, 10.3, 10.4, 10.5, 10.6, 10.7, 17.15_

  - [x] 14.5 Implement the concrete mDNS LAN discovery adapter
    - Add `mdns-sd` 0.22.1 and `if-addrs` 0.15.0 as workspace dependencies in the root `Cargo.toml`, referenced only from `crates/skeleton-server/Cargo.toml`, with only the needed features (prefer `default-features = false`). Verify feature names and APIs against docs.rs before coding. Do not add either crate to LocalChat Web or any other crate.
    - Implement `MdnsLanDiscovery` for `LanDiscovery` in `crates/skeleton-server/src/discovery/mdns.rs` and export it from `discovery/mod.rs`. Use service type `_localchat._tcp.local.`; derive the instance name and mDNS host name from the record's random `DiscoveryId`, never from the device hostname, user account, or hardware identifiers. Publish TXT properties for protocol version, `realm=local_network`, the sanitized session label, and the host-approval flag only. Update the `discovery/mod.rs` module docs that say no concrete protocol is approved.
    - Implement current-LAN interface selection with `if-addrs` as a pure function over the interface list: pick a non-loopback IPv4 interface whose address and netmask build a valid `LocalSubnet`; return none when no such interface exists. Restrict the daemon to the selected interface and never advertise on loopback.
    - Implement pure, unit-testable translation from a resolved service to `DiscoveryRecord`: bound TXT key and value sizes, reject an unknown or missing protocol version, reject any realm other than `local_network`, sanitize the label with `SanitizedLabel::parse`, require the address inside the current `LocalSubnet`, and assign an expiry no longer than `MAX_RECORD_LIFETIME`. Cap browse results at `MAX_BROWSE_RESULTS` and pass them through the existing `DiscoveryFilter`.
    - Implement the lifecycle: construction opens no socket; `start` runs only after explicit user activation; `stop` unregisters every advertisement, stops browsing, and shuts down the daemon; no background thread outlives discovery being off or the application quitting. Drain the daemon's blocking channel off the Tokio worker threads. Log through `tracing` only, never including PINs or message content.
    - Wire the adapter in `apps/localchat-tui/src/main.rs`: when `LOCALCHAT_DISCOVERY_ENABLED=true` and a current-LAN interface exists, pass `NearbySettings` with `MdnsLanDiscovery`, the interface address, its `LocalSubnet`, and the system clock; otherwise keep `nearby: None` so the existing "Nearby sessions is not available in this version." message stays. Replace the comment saying no protocol is approved.
    - Add unit tests for interface selection (loopback-only, no IPv4, valid LAN), TXT encoding then translation as a round trip, and translation rejections (oversized TXT data, missing or unknown version, wrong realm, invalid label, off-LAN address, lifetime bound), plus a check that LocalChat Web's manifest does not depend on `mdns-sd` or `if-addrs`.
    - Update `docs/content/user-manual/creating-and-joining.md`, `docs/content/user-manual/localchat-tui.md`, `docs/content/developer-guide/architecture.md`, and the Nearby sessions mentions in `docs/content/user-manual/getting-started.md` and `docs/content/user-manual/troubleshooting.md`: remove the "(planned)" and "not available in this version" markers only for behavior this task implements, document the `LOCALCHAT_DISCOVERY_ENABLED=true` requirement and the current-LAN interface requirement, and keep the markers for anything not implemented.
    - _Requirements: 10.1, 10.2, 10.3, 10.4, 10.5, 10.6, 10.7, 10.8, 10.9, 10.10_

  - [ ]* 14.6 Add an ignored real-network mDNS smoke test
    - Add an `#[ignore]` test that starts two `MdnsLanDiscovery` instances on the selected current-LAN interface, advertises one record, browses it from the other, and verifies that `stop` withdraws it.
    - Keep it out of `cargo test --workspace`; document how to run it with `cargo test -p skeleton-server -- --ignored`.
    - _Requirements: 10.2, 10.9, 10.10_

- [ ] 15. Implement optional file-transfer domain authorization
  - [ ] 15.1 Implement the enabled transfer consent and token state machine
    - This is an optional capability; start it only after the core capability gate and only when file transfer is selected for the release.
    - Implement same-session participant validation, sanitized metadata, receiver-only requests, accept/reject, one-time bound token issuance, ownership checks, departure handling, expiration, and terminal cleanup plans.
    - _Requirements: 12.1, 12.2, 12.3, 12.4, 12.5, 12.6, 12.7, 12.8, 12.9_

  - [ ]* 15.2 Write property test for receiver-specific consent
    - **Property 25: File-transfer consent is receiver-specific**
    - Generate participant, session, server, metadata, accept, and reject combinations.
    - **Validates: Requirements 12.1, 12.2, 12.3, 12.4, 12.5**

  - [ ]* 15.3 Write property test for upload-token binding
    - **Property 26: Upload tokens are bound, expiring, and single-use**
    - Generate every binding component, replay attempts, and fake-clock expiry boundaries.
    - **Validates: Requirements 12.6, 12.7**

  - [ ]* 15.4 Write property test for transfer ownership
    - **Property 27: Transfer access follows participant ownership**
    - Generate participants, designated operations, departures, and cross-transfer access attempts.
    - **Validates: Requirements 12.8, 12.9**

- [ ] 16. Implement optional HTTP upload, download, and cleanup adapters
  - [ ] 16.1 Implement the temporary-file store and streaming upload path
    - Store random server-named files outside every static root; stream with byte counting, upload/transfer deadlines, optional SHA-256 computation, and immediate authorization revocation on failure.
    - Keep blocking file work small, bounded, and cleanup-supervised.
    - _Requirements: 13.1, 13.2, 13.3, 13.4, 13.5, 13.11_

  - [ ] 16.2 Implement authorized download and idempotent cleanup
    - Require the bound receiver and application-mapped identifier; return attachment, sanitized filename, conservative content type, and anti-sniffing headers.
    - Delete transfer state, token, and temporary bytes after completion or every failure, rejection, cancellation, expiry, departure, and session-close outcome.
    - _Requirements: 13.6, 13.7, 13.8, 13.9, 13.10, 13.12_

  - [ ]* 16.3 Write property test for streaming bounds
    - **Property 28: Streaming uploads enforce every byte and time bound**
    - Generate chunk sequences and fake-clock advances against an in-memory upload sink.
    - **Validates: Requirements 13.2, 13.3**

  - [ ]* 16.4 Write property test for digest-gated delivery
    - **Property 29: File digest validation gates delivery**
    - Generate byte sequences, matching and mismatching reference digests, and cleanup failures.
    - **Validates: Requirements 13.4, 13.5**

  - [ ]* 16.5 Write property test for terminal cleanup
    - **Property 30: Transfer terminal states clean all temporary artifacts**
    - Generate every terminal outcome and compare event, authorization, metadata, and file-store state.
    - **Validates: Requirements 13.8, 13.9, 13.10**

  - [ ]* 16.6 Write property test for untrusted file metadata
    - **Property 31: Client file metadata never grants trust**
    - Generate filenames, extensions, MIME types, declared sizes, participants, paths, and byte streams.
    - **Validates: Requirements 13.11, 14.5**

  - [ ]* 16.7 Extend the session-termination property test for transfer artifacts
    - **Property 10: Session termination closes all owned state**
    - Generate sessions containing participants, chat, games, transfers, tokens, and temporary files and verify participant leave versus full session cleanup outcomes.
    - **Validates: Requirements 5.7, 5.8, 5.9, 7.7, 13.10, 15.2**

  - [ ]* 16.8 Add optional transfer server integration tests
    - When enabled, test consent, upload/download authorization, token replay, cross-participant access, size/time/hash failures, headers, and cleanup with isolated temporary directories.
    - When disabled, skip enabled-outcome tests while retaining unavailable-feature tests.
    - _Requirements: 12.1, 12.7, 12.8, 13.1, 13.3, 13.5, 13.7, 13.8, 13.9, 17.7, 17.8_

- [ ] 17. Integrate optional file transfer into each product independently
  - [ ] 17.1 Integrate consent-based file transfer into LocalChat TUI
    - Add request, receiver consent, progress/failure/completion status, and explicit save behavior without automatic open, preview, conversion, or execution.
    - Keep the application independent of LocalChat Web.
    - _Requirements: 12.3, 12.4, 12.5, 13.12_

  - [ ] 17.2 Integrate consent-based file transfer into LocalChat Web
    - Add accessible request/consent controls, authorized HTTP upload/download flow, progress/failure/completion status, and explicit browser save behavior without automatic content trust.
    - Keep the application independent of LocalChat TUI.
    - _Requirements: 12.3, 12.4, 12.5, 13.6, 13.7, 13.12_

  - [ ]* 17.3 Add TUI file-transfer integration tests
    - Test consent, cancellation, expiration, participant departure, explicit save, typed errors, and absence of automatic file handling.
    - _Requirements: 12.4, 12.5, 12.9, 13.9, 13.12_

  - [ ]* 17.4 Add Web file-transfer integration tests
    - Test consent, token-bound upload/download, headers, explicit save, participant isolation, terminal cleanup, and absence of automatic file handling.
    - _Requirements: 12.4, 12.7, 12.8, 13.7, 13.8, 13.9, 13.12_

- [x] 18. Implement documentation and declaration automation
  - [x] 18.1 Implement the Zola build, static mount, and generated protocol catalog pipeline
    - Add Zola configuration/templates and build integration that targets `apps/localchat-web/public/docs`, mounts `/docs`, and renders the Core event catalog with direction, fields, errors, and JSON examples.
    - Keep generated documentation out of the live application UI and TUI help.
    - _Requirements: 4.11, 16.8, 16.9, 16.10_

  - [x] 18.2 Implement documentation feature-inventory and declaration consistency checks
    - Add code that compares implemented capabilities with documented availability and compares the substantive LocalSend declaration data used to generate or validate both declaration surfaces.
    - Configure the current declaration state as general conceptual inspiration only unless separately approved material is introduced.
    - _Requirements: 16.6, 16.7, 16.11, 16.12_

  - [ ]* 18.3 Add documentation build and catalog parity tests
    - Verify Zola output path, `/docs` serving, event-catalog coverage, runnable command inventory, feature availability status, and declaration consistency.
    - _Requirements: 4.11, 16.6, 16.7, 16.8, 16.9, 16.10, 16.11, 16.12_

- [x] 19. Checkpoint - Verify local-first release readiness
  - Ensure formatting, clippy, workspace tests, deterministic product suites, documentation checks, and the selected capability suites pass before Render configuration work, ask the user if questions arise.

- [x] 20. Add gated Render Public Demo configuration
  - [x] 20.1 Implement hosted-mode startup and deployment configuration
    - After separate approval to create or change `render.yaml`, configure repository-root builds for LocalChat Web and Zola, start only LocalChat Web, bind to `0.0.0.0`, read `PORT`, disable discovery, and require explicit public-session enablement.
    - Set `LOCALCHAT_PUBLIC_URL` in `render.yaml` to the Public Demo's HTTPS URL, because hosted mode does not start without it and uses its Public_Origin to authorize WebSocket upgrades.
    - Do not deploy the TUI, add Docker, or perform a live deployment.
    - In hosted mode with `LOCALCHAT_TRUSTED_PROXY_HOPS=N` (N from 1 through 4, the number of proxies Render adds), read the client IP from the Nth `X-Forwarded-For` entry counted from the right, treating multiple header values as one comma-joined list in request order. Fall back to the socket address when there are fewer than N entries or the Nth entry is not a valid IP. With the setting unset or `0`, and always in local mode, use the socket address and ignore forwarding headers. Reject a non-integer or a value above 4, and any value above 0 in local mode, with a field-specific configuration error naming the key.
    - Key the WebSocket-connection, session-creation, PIN-attempt, and join rate-limit scopes by that client IP.
    - Leave `LOCALCHAT_TRUSTED_PROXY_HOPS` unset in `render.yaml`; set N only after logging `X-Forwarded-For` on a non-production Render service.
    - _Requirements: 14.3, 18.1, 18.5, 18.6, 18.7, 18.9, 18.10, 18.14, 18.15, 18.16, 18.17, 19.8, 20.7_

  - [ ]* 20.2 Add hosted-mode configuration and restart tests
    - Verify required binding and port behavior, health, origin-safe WebSockets (upgrades accepted only from the configured Public_Origin, others refused with `403`, per Requirements 14.12 and 14.13), strict hosted limits, disabled discovery, explicit public-session enablement, cross-realm rejection, and empty state after service-state reconstruction.
    - Verify that hosted mode refuses to start when `LOCALCHAT_ALLOWED_HOSTS` is set, with an error naming the key, and that hosted upgrades do not apply the local-mode Host allowlist.
    - Verify that hosted mode applies a strict session-creation limit and that an over-limit `session.create` returns a typed limit error and creates no session.
    - Verify that hosted mode applies a strict total session cap (`LOCALCHAT_MAX_SESSIONS`) and that `session.create` at the cap returns `CAPACITY_EXCEEDED` and creates no session.
    - Verify that spoofed `X-Forwarded-For` headers are ignored, and rate-limit scopes use the socket address, when `LOCALCHAT_TRUSTED_PROXY_HOPS` is unset or `0` and always in local mode.
    - Verify that with N = 1 and N = 2, the Nth entry from the right is chosen even when spoofed entries precede it, and that too few entries or a malformed Nth entry falls back to the socket address.
    - Verify that the hop count defaults to off, accepts `0` through `4`, and rejects `5`, non-integers, and any value above 0 in local mode with an error naming the key.
    - _Requirements: 14.1, 14.3, 14.4, 14.12, 14.13, 14.17, 18.1, 18.2, 18.3, 18.4, 18.5, 18.6, 18.7, 18.8, 18.11, 18.12, 18.14, 18.15, 18.16, 18.17, 19.14_

- [ ] 21. Final checkpoint - Ensure all selected implementation and verification tasks pass
  - Ensure all tests pass, ask the user if questions arise.

## Notes

- Tasks marked with `*` are optional test tasks and may be skipped for a faster implementation pass. Required implementation tasks are never marked with `*`.
- Tasks 15 through 17 form the optional file-transfer capability. Skip that entire capability when file transfer is not selected; Task 5 still keeps the shared protocol compatible and returns a typed unavailable result.
- Task 14 is gated until both products pass the core capability checkpoint. The mDNS / DNS-SD crates `mdns-sd` 0.22.1 and `if-addrs` 0.15.0 are approved for the concrete LAN-discovery adapter, which Task 14.5 adds and implements; Tasks 14.1 and 14.2 built the abstraction, filtering, and opt-in UI without assuming a crate. Task 14.5 also updates the Nearby sessions availability statements in the documentation, as an exception to the documentation-prose note below, so no page calls an implemented feature planned.
- Tasks 8 and 9 are independent work streams after Task 7. Tasks 11.1 and 11.2 are likewise independent after Task 10. Neither application imports, builds, tests, or waits on the other.
- Task 13 is a post-development review implemented as automated fixture, parity, terminology, and dependency checks after both application streams complete.
- Task 20 creates configuration only after the local-first gate and required approval. It does not deploy to a live service.
- Human-authored documentation prose is outside this code-only implementation plan; Task 18 covers documentation build code, generated protocol reference support, serving, and automated consistency checks.
- Each property task corresponds to exactly one numbered correctness property from `design.md`; Property 10 is placed with enabled transfer cleanup because it requires temporary-file artifacts.

## Task Dependency Graph

```json
{
  "waves": [
    { "id": 0, "tasks": ["1.1"] },
    { "id": 1, "tasks": ["1.2", "1.3"] },
    { "id": 2, "tasks": ["2.1"] },
    { "id": 3, "tasks": ["2.2", "2.3"] },
    { "id": 4, "tasks": ["2.4", "2.5", "2.6", "2.7", "2.8", "3.1"] },
    { "id": 5, "tasks": ["3.2", "3.3", "3.4"] },
    { "id": 6, "tasks": ["3.5", "4.1", "5.1"] },
    { "id": 7, "tasks": ["3.6", "3.7", "3.8", "3.9", "3.10", "3.11", "3.12", "3.13", "3.14", "3.15", "3.16", "4.2", "5.2"] },
    { "id": 8, "tasks": ["4.3", "4.4", "4.5", "4.6", "4.7", "6.1", "6.2"] },
    { "id": 9, "tasks": ["6.3", "6.4", "6.5"] },
    { "id": 10, "tasks": ["6.6", "6.7", "6.8", "6.9", "6.10"] },
    { "id": 11, "tasks": ["6.11"] },
    { "id": 12, "tasks": ["6.12"] },
    { "id": 13, "tasks": ["7"] },
    { "id": 14, "tasks": ["8.1", "9.1"] },
    { "id": 15, "tasks": ["8.2", "8.3", "9.2", "9.3"] },
    { "id": 16, "tasks": ["8.4", "9.4"] },
    { "id": 17, "tasks": ["10"] },
    { "id": 18, "tasks": ["11.1", "11.2"] },
    { "id": 19, "tasks": ["11.3", "11.4"] },
    { "id": 20, "tasks": ["12"] },
    { "id": 21, "tasks": ["13.1", "13.2", "14.1", "15.1"] },
    { "id": 22, "tasks": ["13.3", "13.4", "14.2", "15.2", "15.3", "15.4", "16.1"] },
    { "id": 23, "tasks": ["14.3", "14.4", "16.2", "16.3", "16.4"] },
    { "id": 24, "tasks": ["14.5"] },
    { "id": 25, "tasks": ["14.6"] },
    { "id": 26, "tasks": ["16.5", "16.6", "16.7", "16.8", "17.1", "17.2"] },
    { "id": 27, "tasks": ["17.3", "17.4", "18.1", "18.2"] },
    { "id": 28, "tasks": ["18.3"] },
    { "id": 29, "tasks": ["19"] },
    { "id": 30, "tasks": ["20.1"] },
    { "id": 31, "tasks": ["20.2"] },
    { "id": 32, "tasks": ["21"] }
  ]
}
```
