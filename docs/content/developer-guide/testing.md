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
| `skeleton-core` | `authority/tests.rs`, `game/tests.rs`, `parity/tests.rs`, `parity/documentation/tests.rs`, `protocol/codec/tests.rs`, `session/*_tests.rs`, `transfer/tests.rs` | Display names, protocol codec, sessions and PINs, presence, chat, tic-tac-toe, rate limits, transfer rules, the parity catalog, boundary scan, terminology checker, documentation terminology, the feature inventory, and the LocalSend declarations |
| `skeleton-server` | `tests.rs`, `config/tests.rs`, `config/hosts.rs`, `registry/tests.rs`, `supervisor/tests.rs`, `ws/tests.rs`, `ws/origin.rs`, `ws/host.rs`, `ws/policy.rs`, `config/origin.rs`, `diagnostics/tests.rs`, `discovery/tests.rs` | Configuration, Public_Origin, and `LOCALCHAT_ALLOWED_HOSTS`; registry; WebSocket routes and their Host and Origin checks, including refusals over a real socket that spend no budget; expiry and shutdown; redaction; discovery record filtering, expiry, adapter lifecycle, and hosted unavailability with the in-memory adapter |
| `skeleton-tui` | `tests.rs` and module tests | Model reducers, key map, layout, rendering with Ratatui's `TestBackend`, and the Nearby sessions list and screen |
| `localchat-tui` | `app/tests.rs`, `app/nearby_tests.rs`, `app/parity.rs`, and module tests | Command line, configuration overrides, name storage, host addresses, envelopes, logo loading, effect handling, Nearby sessions activation, advertising, and filtering, the parity catalog, rendered terminology, and no dependency on the browser product |
| `localchat-web` | `tests.rs`, `parity.rs` | The rendered page, labels, isolation notice, icons, stylesheet and module routes, Content Security Policy, the word-list module, hosted-only realm, absent discovery routes, the parity catalog, served terminology, and no dependency on the terminal product |

The `localchat-tui` effect tests start a real embedded server on a free loopback port (`127.0.0.1:0`) and drive the app with key events: create, chat, End session, Quit, reconnecting after a dropped connection, and an unreachable host. The Nearby sessions tests use `InMemoryLanDiscovery` with the loopback network as the current LAN: discovery stays off until <kbd>O</kbd>, hosted web and off-LAN records are not listed, and selecting a listed session leads to the PIN form and then to waiting for host approval.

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

### Terminology checks

`check_terminology` in `crates/skeleton-core/src/parity/terminology.rs` checks text surfaces (one per screen, page, module, or document) against a `TerminologyProfile`:

- Required labels must appear on at least one surface with their approved capitalization, as whole words (`Chat` inside `LocalChat` does not count).
- Required sentences, such as the isolation notice, must appear verbatim. Runs of whitespace count as one space, so wrapped text still matches.
- No surface may use an ambiguous realm label from `AMBIGUOUS_REALM_LABELS` (the word local, cloud, or remote directly followed by the word session) in any capitalization, singular or plural. This page names the rule this way because the documentation is checked too.
- No surface may show the other product's label.
- Every copy of the isolation notice's last clause must sit inside the verbatim notice, so a reworded notice fails even when a correct copy exists elsewhere.

`TerminologyProfile::for_realm` gives each product its approved list:

| Profile | Required | Rejected |
| --- | --- | --- |
| Local network sessions (LocalChat TUI) | `Create session`, `Join session`, `Participants`, `Chat`, `Tic-tac-toe`, `Send`, `Leave session`, `End session`, `Nearby sessions`, `Local network session` | `Public demo` |
| Hosted web sessions (LocalChat Web) | The same shared labels, `Hosted web session`, `Public demo`, and the isolation notice | `Nearby sessions` |
| Documentation site (`TerminologyProfile::documentation`) | `local network session`, `hosted web session`, and the isolation notice | Only the ambiguous labels and reworded notices |

Each product collects its own surfaces:

- **LocalChat TUI** draws the name screen, start screen, Join session form, a host's session, the End session and Leave session confirmations, the help overlay, and an open Tic-tac-toe game into Ratatui's `TestBackend` at 160 × 45, and adds the complete help text, which scrolls past one screen. Box-drawing characters count as spaces. The test also checks where labels appear: Create session, Join session, and Nearby sessions on the start screen; the hosting context and the session labels on the session screen.
- **LocalChat Web** fetches `/`, `/assets/app/app.js`, `/assets/app/names.js`, `/style.css`, and every shared shell module through Rocket's local client and checks the served text. It also checks that the page itself shows `Hosted web session`, `Public demo`, the isolation notice, and every shared label as element text. Labels that scripts only build at run time are checked as source text, because no JavaScript runs in the tests.
- **Documentation**: `skeleton-core`'s own parity tests read every Markdown file under `docs/content`.

When a check fails, fix the product text or document that diverges. Change the approved list in `terminology.rs` only when the approved terminology itself changes.

### Feature-inventory and declaration checks

`crates/skeleton-core/src/parity/documentation.rs` holds two lists that the documentation must agree with. Run the checks with:

```sh
cargo test -p skeleton-core parity::documentation
```

`FEATURE_INVENTORY` names each capability, whether it is `Available` or `Planned`, and the lowercase phrases that identify it. `check_feature_inventory` reads every page under `docs/content` except the generated event catalog, ignoring front matter and code blocks, and matches phrases in any capitalization:

- On user-manual pages and the front page, every paragraph (source line) that names a planned capability must also contain `planned`, `not available`, `not yet`, `not set up`, or `not deployed`. This is the convention: mark a planned capability as planned on the same line that names it, preferably with `*(planned)*`. A marker on a neighboring line or in a heading does not count. Developer-guide pages are exempt from this rule.
- On every page, no sentence that names an available capability may contain `planned`. A sentence ends at `. ` or at the end of its line, so put a `*(planned)*` marker inside the sentence it applies to.

When a capability becomes available, change its entry in the same change and remove its planned markers.

`LOCALSEND_DECLARATION` is the substantive LocalSend declaration: its state (today `ConceptualInspirationOnly`) and the rows of the referenced-materials table. `check_declaration` requires `DECLARATION.md` and `docs/content/legal/DECLARATION.md` to each contain every statement the state requires, ignoring whitespace and apostrophe style, and a table whose rows equal the declared references. Headings and front matter may differ. Change the data and both files together, and only after the maintainer approves new LocalSend material.

Not built yet *(planned)*: property tests (listed in the task plan but unchecked), LocalChat TUI and LocalChat Web integration suites, browser tests, upload tests. Before finishing a change run `cargo fmt --all` and `cargo clippy --workspace --all-targets -- -D warnings`.
