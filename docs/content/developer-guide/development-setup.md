+++
title = "Development setup"
+++

Install [Rust](https://rust-lang.org/). Install [Zola](https://www.getzola.org/) only to build these docs.

```sh
cargo build --workspace
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

`cargo run -p localchat-tui` and `cargo run -p localchat-web` build and exit at once: both `main` functions are empty.

## Docs

```sh
zola serve --root docs
zola build --root docs --output-dir <some-folder>
```

The planned build output is `apps/localchat-web/public/docs`. That folder does not exist and the web app does not serve it yet *(planned)*.
