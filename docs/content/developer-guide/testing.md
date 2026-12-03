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
| `skeleton-core` | `authority/tests.rs`, `game/tests.rs`, `protocol/codec/tests.rs`, `session/*_tests.rs`, `transfer/tests.rs` | Display names, protocol codec, sessions and PINs, presence, chat, tic-tac-toe, rate limits, transfer rules |
| `skeleton-server` | `tests.rs`, `config/tests.rs`, `config/hosts.rs`, `registry/tests.rs`, `supervisor/tests.rs`, `ws/tests.rs`, `ws/origin.rs`, `ws/host.rs`, `ws/policy.rs`, `config/origin.rs`, `diagnostics/tests.rs` | Configuration, Public_Origin, and `LOCALCHAT_ALLOWED_HOSTS`; registry; WebSocket routes and their Host and Origin checks, including refusals over a real socket that spend no budget; expiry and shutdown; redaction |
| `skeleton-tui` | `tests.rs` and module tests | Model reducers, key map, layout, rendering with Ratatui's `TestBackend` |
| `localchat-tui` | `app/tests.rs` and module tests | Command line, configuration overrides, name storage, host addresses, envelopes, logo loading, and effect handling |
| `localchat-web` | `tests.rs` | The rendered page, labels, isolation notice, icons, stylesheet and module routes, Content Security Policy, the word-list module, hosted-only realm, absent discovery routes, and no dependency on the terminal product |

The `localchat-tui` effect tests start a real embedded server on a free loopback port (`127.0.0.1:0`) and drive the app with key events: create, chat, End session, Quit, reconnecting after a dropped connection, and an unreachable host.

The `localchat-web` tests use Rocket's local client and do not run JavaScript. No browser test suite exists yet.

Not built yet *(planned)*: property tests (listed in the task plan but unchecked), workspace dependency tests, LocalChat TUI and LocalChat Web integration suites, browser tests, upload tests. Before finishing a change run `cargo fmt --all` and `cargo clippy --workspace --all-targets -- -D warnings`.
