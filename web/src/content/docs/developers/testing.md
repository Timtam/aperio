---
title: "Testing"
---

## Unit tests (Rust)

Every workspace crate carries its own unit tests:

```sh
cargo test --workspace            # everything of the core
cargo test -p adapter-todoist     # one crate
cargo test -p host-core cache::   # one module of the host
cd desktop && cargo test          # the desktop's app
```

Pure logic — date math, recurrence handling, priority/colour mapping,
wire-shape mapping — is covered by ordinary `#[test]`s next to the code.

## Adapter integration tests (mock servers)

Provider adapters are tested against an **HTTP mock server** rather than a
live account, so the suite is deterministic and offline. The pattern (used
by the Google, Microsoft Graph, CalDAV, Vikunja, Todoist… adapters):

- [`mockito`](https://docs.rs/mockito) stands in for the provider's API.
- A test-only constructor points the adapter's HTTP client at the mock's
  URL (e.g. `with_base_url_for_tests`).
- Each test registers the exact request it expects and the canned JSON/XML
  response, then asserts the mapped `cal-core` value.

This keeps the *mapping* honest (wire shape → domain type and back) without
network flakiness. The assertions encode our understanding of the wire
contract — when a real provider surprises us, the fix is a new mock case.

## The host & sync tests

The tests of `host-core` and `aperio-host` cover the database migrations, the snapshot
cache range/overlap logic, the override layer, and the **event-log
applier** — including conflict detection and convergence (applying the same
envelopes in any order reaches the same state). The local adapter's tests
build an in-memory SQLite database via `adapter_local::test_support`,
which replays the migration SQL so the schema matches a real run.

## Frontend tests

```sh
npm run build:wasm    # the core as WebAssembly, once and after a change of a rule
npm test              # what both apps share
cd desktop && npm test
cd mobile && npm test
```

A test stands beside the module it is about, and runs where that module lives. All of them
ask the real core, built as WebAssembly. What they need (events and tasks to start from, a
host that answers) is in `shared/testing/`. Nothing native runs in the phone's tests: `mobile/src/testing/stubs/`
stands in for React Native, and a screen is still checked by ear on a device.

These cover pure helpers (date keys, recurrence, colour resolution) and accessibility-sensitive components (the live-region
announcer, keyboard grid navigation).

## Accessibility testing

Automated checks can't prove screen-reader usability, so accessibility is
**also verified manually** against the screen readers the project targets:

| Platform | Screen reader(s) |
|---|---|
| Windows | NVDA, JAWS, Narrator |
| macOS | VoiceOver |

When you change an interactive surface, verify with at least one screen
reader that focus order, roles/states, and live announcements behave, and
note what you tested in the PR. See the user guide's
[accessibility page](/guides/accessibility/) for the intended
behaviour per reader.

## CI

CI runs on every push/PR and is the authority. It mirrors the local gate:

- `cargo fmt --all -- --check` (fails fast on formatting),
- `cargo clippy --workspace --all-targets -- -D warnings`,
- `cargo test --workspace`,
- `tsc`, ESLint and Vitest on Linux, for what is shared, for the desktop and for the
  phone, Vitest three times: in UTC, the runner's zone, then in New York and in Auckland
  (`scripts/vitest-in-zones.mjs`),
- the production builds on the supported desktop platforms.

The desktop has a workflow of its own (`desktop.yml`), the core, what is shared and the
phone another (`ci.yml`).

A test that reads the device's clock must hold in every zone: write
all-day boundaries as local midnights, and read expected days on the
device's clock rather than as fixed UTC instants. To run the suite in
the other zones locally, call `node scripts/vitest-in-zones.mjs`, from `desktop/` and
`mobile/` with `../` in front. Make the local gate green before pushing and CI will follow.
