+++
title = "Debugging"
+++

There is no server, logging or tracing code yet, so there is nothing to inspect at run time.

What works today: run one test with `cargo test -p skeleton-core <name>` and see output with `-- --nocapture`.

Planned: `tracing` logs that never contain PINs, file data or message bodies; WebSocket inspection; test sessions.
