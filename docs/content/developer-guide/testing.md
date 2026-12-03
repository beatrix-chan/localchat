+++
title = "Testing"
weight = 5
+++

```sh
cargo test --workspace
cargo test -p localchat-tui
cargo test -p localchat-web
```

All tests are unit tests next to the code. Time, randomness, and the network are injected or local, so no test needs a LAN.

| Crate | Where | Covers |
| --- | --- | --- |
| `skeleton-core` | `authority/tests.rs`, `game/tests.rs`, `parity/tests.rs`, `protocol/codec/tests.rs`, `session/*_tests.rs`, `transfer/tests.rs` | Display names, protocol codec, sessions and PINs, presence, chat, tic-tac-toe, rate limits, transfer rules, the parity catalog and boundary scan |
| `skeleton-server` | `tests.rs`, `config/tests.rs`, `config/hosts.rs`, `registry/tests.rs`, `supervisor/tests.rs`, `ws/tests.rs`, `ws/origin.rs`, `ws/host.rs`, `ws/policy.rs`, `config/origin.rs`, `diagnostics/tests.rs` | Configuration, Public_Origin, and `LOCALCHAT_ALLOWED_HOSTS`; registry; WebSocket routes and their Host and Origin checks, including refusals over a real socket that spend no budget; expiry and shutdown; redaction |
| `skeleton-tui` | `tests.rs` and module tests | Model reducers, key map, layout, rendering with Ratatui's `TestBackend` |
| `localchat-tui` | `app/tests.rs`, `app/parity.rs`, and module tests | Command line, configuration overrides, name storage, host addresses, envelopes, logo loading, effect handling, the parity catalog, and no dependency on the browser product |
| `localchat-web` | `tests.rs`, `parity.rs` | The rendered page, labels, isolation notice, icons, stylesheet and module routes, Content Security Policy, the word-list module, hosted-only realm, absent discovery routes, the parity catalog, and no dependency on the terminal product |

The `localchat-tui` effect tests start a real embedded server on a free loopback port (`127.0.0.1:0`) and drive the app with key events: create, chat, End session, Quit, reconnecting after a dropped connection, and an unreachable host.

The `localchat-web` tests use Rocket's local client and do not run JavaScript. No browser test suite exists yet.

## Parity harness

`skeleton-core` has a `parity` feature. Each product turns it on in its own `[dev-dependencies]` only, so release builds do not contain the harness. The feature provides:

- `canonical_catalog(realm)`: cases of server frames, as one client receives them from a server of that realm, each with an approved `NormalizedOutcome`. Together the cases send every server-to-client event in the catalog. They cover session creation and admission, presence and grace periods, renames, chat history, duplicates and deletion, game invitations and play, transfer events and the transfer capability, typed errors, session endings, snapshots from the other realm, and events addressed to another session.
- `NormalizedOutcome`: what every product must show, with participant identifiers replaced by `Alias::Host` and `Alias::Guest`. It holds the connection state; the session's realm, local participant, host status, and PIN visibility; participants and pending joins; chat; invitations and the game; the file-transfer capability; and the typed error code of the current status. Wording, layout, cursor, and scroll state are left out.
- `ParityReport`: compares a product's outcomes with the approved ones and names each mismatch by case and area (`session`, `participants`, `connection`, `chat`, `game`, `transfer_capability`, `error`).
- `scan_product_tree` and `manifest_dependencies`: boundary checks for one product directory.

Each product runs the catalog in its own suite, so no result or helper passes from one product to the other:

- **LocalChat TUI** (`apps/localchat-tui/src/app/parity.rs`) encodes and decodes each frame and hands it to `App` as a frame from the server, then normalizes the `TuiModel` and records it in a report. The test fails on any mismatch.
- **LocalChat Web** (`apps/localchat-web/src/parity.rs`) cannot run `reducer.js`, because the workspace has no JavaScript runtime. It sends every frame through the service's own codec and frame limit and checks that it arrives unchanged. It then checks `reducer.js` by inspection: there is a handler for every event the catalog sends, every event the catalog sends before a session is accepted before one, every payload field the outcomes depend on is read, and the realm, other-session, and duplicate-message checks are present. It also checks that the page passes this product's realm to the reducer. The browser's normalized state is therefore not compared with the approved outcomes yet.

Both suites also scan their product directory. The scan fails when a manifest, source, script, fixture, or asset names the other product, its interface crate, or its assets, or when `include_str!`, `include_bytes!`, or `#[path]` reaches outside the product. Each manifest may name only its own shared crates: `skeleton-core`, `skeleton-server`, and `skeleton-tui` or `skeleton-web`.

To add a case, add it to `crates/skeleton-core/src/parity/catalog.rs` with its approved outcome. If a product does not match it, fix that product. Change the catalog only when the approved outcome itself is wrong.

Not built yet *(planned)*: property tests (listed in the task plan but unchecked), LocalChat TUI and LocalChat Web integration suites, browser tests, upload tests. Before finishing a change run `cargo fmt --all` and `cargo clippy --workspace --all-targets -- -D warnings`.
