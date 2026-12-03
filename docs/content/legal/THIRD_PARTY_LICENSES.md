+++
title = "Third-Party Licenses Inventory"
weight = 3
+++

*Last Updated: 3rd December 2026*

This inventory records the dependency graph at the repository revision that supplied
`Cargo.lock`. It covers the six workspace applications and libraries, plus every
registry package locked for them.

## Method and scope

- Exact versions and dependency edges come from `Cargo.lock`.
- Direct dependencies come from every `Cargo.toml` in the workspace, including
  `[workspace.dependencies]` and path dependencies.
- License expressions and upstream repository links come from the public crates.io
  package metadata for each locked registry package.
- `Source URL` links to the versioned crates.io page and, where available, the
  upstream repository.
- `Cargo.lock` currently contains no target-specific duplicate package versions.
  A later lockfile, feature set, target, or build script can change this list.
- SPDX expressions are metadata, not a legal opinion. The package license files
  and notices must be checked before redistribution.
- This record does not cover generated files, untracked files, or dependencies
  outside the locked Cargo graph.

The project license remains Apache-2.0 in the root `LICENSE` file. No source code
or license file was changed to create this record.

## Locked packages

| Package | Exact version | Status | License expression | Source URL | Notice or redistribution action |
|---|---:|---|---|---|---|
| `itoa` | `1.0.19` | Transitive registry dependency | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/itoa/1.0.19) · [repository](https://github.com/dtolnay/itoa) | Retain the applicable MIT and/or Apache-2.0 notice when redistributing. |
| `localchat-tui` | `0.1.0` | First-party workspace member; direct path package | Apache-2.0 | [LocalChat repository](https://github.com/beatrix-chan/localchat) | Keep the project `LICENSE` with distributions. |
| `localchat-web` | `0.1.0` | First-party workspace member; direct path package | Apache-2.0 | [LocalChat repository](https://github.com/beatrix-chan/localchat) | Keep the project `LICENSE` with distributions. |
| `memchr` | `2.8.3` | Transitive registry dependency | Unlicense OR MIT | [crates.io](https://crates.io/crates/memchr/2.8.3) · [repository](https://github.com/BurntSushi/memchr) | Preserve the MIT notice when using that option. Keep the package license terms available with redistributions. |
| `proc-macro2` | `1.0.107` | Transitive registry dependency | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/proc-macro2/1.0.107) · [repository](https://github.com/dtolnay/proc-macro2) | Retain the applicable MIT and/or Apache-2.0 notice when redistributing. |
| `quote` | `1.0.47` | Transitive registry dependency | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/quote/1.0.47) · [repository](https://github.com/dtolnay/quote) | Retain the applicable MIT and/or Apache-2.0 notice when redistributing. |
| `serde` | `1.0.229` | Direct registry dependency; workspace dependency used by `skeleton-core` | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/serde/1.0.229) · [repository](https://github.com/serde-rs/serde) | Retain the applicable MIT and/or Apache-2.0 notice when redistributing. |
| `serde_core` | `1.0.229` | Transitive registry dependency | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/serde_core/1.0.229) · [repository](https://github.com/serde-rs/serde) | Retain the applicable MIT and/or Apache-2.0 notice when redistributing. |
| `serde_derive` | `1.0.229` | Transitive registry dependency from `serde` derive support | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/serde_derive/1.0.229) · [repository](https://github.com/serde-rs/serde) | Retain the applicable MIT and/or Apache-2.0 notice when redistributing. |
| `serde_json` | `1.0.154` | Direct registry dependency; workspace dependency used by `skeleton-core` | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/serde_json/1.0.154) · [repository](https://github.com/serde-rs/json) | Retain the applicable MIT and/or Apache-2.0 notice when redistributing. |
| `skeleton-core` | `0.1.0` | First-party workspace member; direct path dependency | Apache-2.0 | [LocalChat repository](https://github.com/beatrix-chan/localchat) | Keep the project `LICENSE` with distributions. |
| `skeleton-server` | `0.1.0` | First-party workspace member; direct path dependency | Apache-2.0 | [LocalChat repository](https://github.com/beatrix-chan/localchat) | Keep the project `LICENSE` with distributions. |
| `skeleton-tui` | `0.1.0` | First-party workspace member; direct path dependency | Apache-2.0 | [LocalChat repository](https://github.com/beatrix-chan/localchat) | Keep the project `LICENSE` with distributions. |
| `skeleton-web` | `0.1.0` | First-party workspace member; direct path dependency | Apache-2.0 | [LocalChat repository](https://github.com/beatrix-chan/localchat) | Keep the project `LICENSE` with distributions. |
| `subtle` | `2.6.1` | Direct registry dependency; workspace dependency used by `skeleton-core` | BSD-3-Clause | [crates.io](https://crates.io/crates/subtle/2.6.1) · [repository](https://github.com/dalek-cryptography/subtle) | **BSD-3-Clause:** retain the copyright notice, conditions, and disclaimer in source and binary redistribution materials. Do not use contributor names for endorsement. |
| `syn` | `3.0.10` | Transitive registry dependency | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/syn/3.0.10) · [repository](https://github.com/dtolnay/syn) | Retain the applicable MIT and/or Apache-2.0 notice when redistributing. |
| `thiserror` | `2.0.21` | Direct registry dependency; workspace dependency used by `skeleton-core` and `skeleton-web` | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/thiserror/2.0.21) · [repository](https://github.com/dtolnay/thiserror) | Retain the applicable MIT and/or Apache-2.0 notice when redistributing. |
| `thiserror-impl` | `2.0.21` | Transitive registry dependency from `thiserror` | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/thiserror-impl/2.0.21) · [repository](https://github.com/dtolnay/thiserror) | Retain the applicable MIT and/or Apache-2.0 notice when redistributing. |
| `unicode-ident` | `1.0.27` | Transitive registry dependency | (MIT OR Apache-2.0) AND Unicode-3.0 | [crates.io](https://crates.io/crates/unicode-ident/1.0.27) · [repository](https://github.com/dtolnay/unicode-ident) | **Unicode-3.0:** retain the Unicode copyright, permission, and disclaimer notice with the related data/software or associated documentation. Also retain the applicable MIT and/or Apache-2.0 notice. |
| `zmij` | `1.0.23` | Transitive registry dependency from `serde_json` | MIT | [crates.io](https://crates.io/crates/zmij/1.0.23) · [repository](https://github.com/dtolnay/zmij) | Retain the MIT notice when redistributing. |

## Required notices

The legal scan found these notices beyond the common MIT and Apache-2.0 choices:

- `subtle 2.6.1` uses BSD-3-Clause. Its BSD notice, conditions, and disclaimer
  must remain with source and binary redistributions.
- `unicode-ident 1.0.27` uses `(MIT OR Apache-2.0) AND Unicode-3.0`. Its
  Unicode notice must remain with the related data or software, or in associated
  documentation. The notice identifies Unicode, Inc.; it does not grant use of
  Unicode names for endorsement.

The project should ship a generated or maintained third-party notices file when
it distributes binaries. This inventory records the action but does not copy the
full upstream license texts.

## Branch scan record

Reviewed `origin/main..task-7/checkpoint` at commit
`028366dcd41f471e315f104ec9944d061134855a` on 2026-12-02. The range changes
README and documentation files only. It adds no `Cargo.toml` or `Cargo.lock`
entries, registry packages, source files, or bundled third-party assets. The
locked-package inventory above therefore remains complete and unchanged.

The changed files contain public links to Rust, Zola, Render, GitHub-hosted
images, and LocalSend. These links do not redistribute source code or assets.
No copied or adapted public source was found. The existing LocalSend wording
records general inspiration and project independence; no LocalSend code,
protocol text, documentation text, diagrams, assets, or branding was added in
this range. Any future LocalSend reuse still requires the project declaration
files and license review before merging.
