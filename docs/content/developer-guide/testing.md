+++
title = "Testing"
+++

```sh
cargo test --workspace
cargo test -p localchat-tui
```

All tests are unit tests next to the code. Time, randomness, and the network are injected or local, so no test needs a LAN.

| Crate | Where | Covers |
| --- | --- | --- |
| `skeleton-core` | `authority/tests.rs`, `game/tests.rs`, `protocol/codec/tests.rs`, `session/*_tests.rs`, `transfer/tests.rs` | Display names, protocol codec, sessions and PINs, presence, chat, tic-tac-toe, rate limits, transfer rules |
| `skeleton-server` | `tests.rs`, `config/tests.rs`, `registry/tests.rs`, `supervisor/tests.rs`, `ws/tests.rs`, `diagnostics/tests.rs` | Configuration, registry, WebSocket routes, expiry and shutdown, redaction |
| `skeleton-tui` | `tests.rs` and module tests | Model reducers, key map, layout, rendering with Ratatui's `TestBackend` |
| `localchat-tui` | `app/tests.rs` and module tests | Command line, configuration overrides, name storage, host addresses, envelopes, logo loading, and effect handling |

The `localchat-tui` effect tests start a real embedded server on a free loopback port (`127.0.0.1:0`) and drive the app with key events: create, chat, End session, Quit, reconnecting after a dropped connection, and an unreachable host.

Not built yet *(planned)*: property tests (listed in the task plan but unchecked), workspace dependency tests, LocalChat TUI integration suites, web tests, upload tests. Before finishing a change run `cargo fmt --all` and `cargo clippy --workspace --all-targets -- -D warnings`.
