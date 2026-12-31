---
title: "Getting Started"
---

This chapter gets a new contributor from a fresh clone to a running
development build.

## Prerequisites

| Tool | Why | Notes |
|---|---|---|
| **Rust** (stable) | Backend, all workspace crates | Install via [rustup](https://rustup.rs). The pinned toolchain is set in the workspace `Cargo.toml` (`rust-version`). |
| **Node.js** (LTS) + npm | Frontend (Vite, React, TypeScript) | Any current LTS works. |
| **wasm-pack** | The core as WebAssembly, which the interface asks while it draws | `cargo install wasm-pack` |
| **Tauri CLI** | Build/run the desktop app | `cargo install tauri-cli` (or use `npm run tauri`). |
| **System WebView** | Tauri's renderer | WebView2 on Windows, WebKitGTK on Linux, WKWebView on macOS. See the [Tauri prerequisites](https://tauri.app/start/prerequisites/). |

## Clone and set up

```sh
# The desktop's app, with the core in it (the submodule `core/`)
git clone --recurse-submodules https://github.com/aperio-cal/desktop
cd desktop
npm ci

# Rust dependencies are fetched on first build.
```

The phone's app is [aperio-cal/mobile](https://github.com/aperio-cal/mobile); its readme
says how to build it. Whoever works on the core alone (the engine, the plugin SDK,
this documentation) clones <https://github.com/Timtam/aperio> and needs no app. An
adapter is a repository of its own as well, `aperio-cal/<name>`; its readme says how
to build it, and how to try it with a changed core. The commands below are the
desktop's, in its main folder.

## Run a development build

```sh
# Starts Vite + the Tauri shell with hot-reload.
npm run tauri dev
# (equivalent to `cargo tauri dev`)
```

The first build compiles the core, every plugin and the app and can take a while;
subsequent builds are incremental.

## The feedback form in a local build

Settings, Feedback sends through Static Forms with a key the build carries
(`APERIO_STATICFORMS_API_KEY`, DESIGN.md §17.6). A local build has none, so
the form shows a note instead. To try it, put the key into
`oauth-clients.local.env` in the folder `core/`, the file the built-in OAuth
clients come from; `core/crates/builtin-oauth/README.md` describes it. CI
reads the key from the repository secret of the same name.

## Notifications on Windows in a development build

Windows shows a notification only when a Start menu shortcut carries the
notification's app id; the portable app offers that shortcut under
**Settings, General, Windows notifications** (DESIGN.md §14.3, §17.5).

A development build needs none. When the exe lies in a cargo `target\debug`
or `target\release` folder, tauri-plugin-notification sends its
notifications under PowerShell's app id, so they appear as **Windows
PowerShell** without any shortcut. Aperio follows the same rule
(`platform::toasts_use_powershell_id`, a port of the plugin's, case-sensitive
like it): the settings section says it is a development build and offers no
buttons, the hint never opens, and the repair at start changes nothing.

A build in any other `CARGO_TARGET_DIR`, or a cross-compiled
`target\<triple>\release`, counts as a real copy to the plugin. Its
notifications go out as `com.aperio.app` and need the shortcut, and at start
it points your real Start menu entry at itself, because the entry then points
at another copy. Start your everyday copy again, or set the entry up from it,
to point it back.

## Build a complete release locally

One command builds the desktop artifact the way CI does and assembles the
portable folder:

```bash
npm ci
cargo xtask dist --zip
```

It runs `npm run tauri -- build` (every bundled plugin built and staged, the
frontend embedded), proves every plugin is staged and the binary
carries its user interface, and leaves
`dist-stage/Aperio-<commit>-<platform>/`
with the binary and `plugins/` side by side, plus a zip beside it. Before
building it lists which built-in OAuth clients and keys the build can bake,
from the environment or `core/oauth-clients.local.env` (names only), and it names
each step as it starts, with cargo listing every crate it compiles. `--version`
sets the version in the folder name, `--label` the platform; `cargo xtask`
without arguments describes all options. CI's artifact jobs call the same task.

## Commands you'll use daily

The desktop's interface (`package.json` scripts):

```sh
npm run dev          # Vite dev server only (no Tauri shell)
npx tsc --noEmit     # TypeScript type-check
npm run lint         # ESLint (.ts/.tsx)
npm run test         # Vitest (unit tests)
npm run build        # tsc --noEmit && vite build (what CI runs)
```

What both apps share (`shared/`) has its tests, its type check and its lint in the
core's main folder: `npm ci` there, then `npm run types`, `npm run lint` and `npm test`.

Rust, in `core/` for the core and in the main folder for the desktop's app; what is
generated is the core's:

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings   # exactly what CI runs
cargo fmt --all -- --check                              # CI's first gate

# After changing a type in cal-core / plugin-core / host-core: regenerate the
# TypeScript declarations the frontends parse. CI checks they are current.
cargo xtask ts-types
cargo xtask ts-types --check                            # what CI runs

# After a jiff-tzdb bump (with backward, etcetera and version from the same
# tzdata release in crates/cal-core/tzdata/), or a new CLDR windowsZones file
# in crates/cal-core/cldr/: regenerate the zone tables, in this order.
# CI checks both are current. A new windowsZones table changes its TABLE_ID,
# so Exchange and Microsoft 365 read their calendars again once after it ships.
cargo xtask tz-list
cargo xtask windows-zones
cargo xtask tz-list --check && cargo xtask windows-zones --check   # what CI runs
```

> **Match CI locally.** CI runs `clippy --workspace --all-targets -D
> warnings`, which lints *test* code too and fails on any warning. A plain
> `cargo clippy` skips test targets and can pass while CI fails. Always run
> the full command above (and `cargo fmt --all -- --check`) before pushing.

## Where do I start?

Pick the layer that matches your interest:

| You want to work on… | Start in… |
|---|---|
| Domain types & traits shared by everything | `crates/cal-core` |
| What the UI asks for, desktop and phone alike | `crates/aperio-host`, over `crates/host-core` |
| The desktop app around it: window, tray, notifications, plugins | [aperio-cal/desktop](https://github.com/aperio-cal/desktop), `src-tauri/src` |
| The UI | [aperio-cal/desktop](https://github.com/aperio-cal/desktop) (React), [aperio-cal/mobile](https://github.com/aperio-cal/mobile) (React Native), and `shared/` here |
| A specific provider (Google, iCloud, …) | [its own repository](/developers/#the-repositories), `aperio-cal/<name>` — see [Adapters](/developers/adapters/overview/) |
| iCalendar text ↔ events (CalDAV, feeds, file import, Exchange's imported invitations) | `crates/ical-mapping` |
| Windows zone ids ↔ tzdata (Exchange, Microsoft 365) | `crates/microsoft-zones` |
| The sync engine (event log, CRDT-ish merge) | `crates/sync-core`, `crates/sync-engine`, `crates/host-core/src/event_log` |
| Writing a *new* provider as a plugin | the [Plugin Developer docs](/plugins/) |

The [Architecture](/developers/architecture/) chapter explains how these pieces talk
to each other.
