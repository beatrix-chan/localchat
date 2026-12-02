+++
title = "Testing"
+++

```sh
cargo test --workspace
```

Tests are unit tests inside `skeleton-core` (`authority/tests.rs`, `game/tests.rs`, `protocol/codec/tests.rs`, `session/*_tests.rs`, `transfer/tests.rs`). They use the injected clock and random source, not real time or the network.

Covered areas: display names, protocol codec, sessions and PINs, presence, chat, tic-tac-toe, rate limits, transfer rules.

Not built yet *(planned)*: property tests (listed in the task plan but unchecked), workspace dependency tests, TUI layout tests, web tests, upload tests. Before finishing a change run `cargo fmt --all` and `cargo clippy --workspace --all-targets -- -D warnings`.
