---
title: "Architecture"
---

## The three layers

```text
┌──────────────────────────────────────────────────────────────┐
│  Frontend  (React + TypeScript, a repository for each app)   │
│  Accessible views, dialogs, the keyboard model. No provider  │
│  logic, no persistence — it only asks the host and hears     │
│  what the host tells by itself.                              │
└───────────────▲───────────────────────────┬──────────────────┘
                │  hostCall(name, args)      │  hostTold(event)
                │  (request/response)        │  (host → UI push)
┌───────────────┴───────────────────────────▼──────────────────┐
│  Host  (Rust, crates/aperio-host; opened by each app)        │
│  • Every call by its name, for desktop and phone alike       │
│  • SQLite database + migrations (crates/aperio-db)           │
│  • Snapshot cache for external data (crates/host-core)       │
│  • Sync engine (crates/sync-engine, host-core/src/event_log) │
│  • Plugin host: loads adapters over a C ABI                  │
└───────────────▲───────────────────────────┬──────────────────┘
                │  cal_core traits           │  C ABI vtables
                │  (in-process, local store) │  (FFI, plugins)
┌───────────────┴────────────┐  ┌────────────▼──────────────────┐
│  cal-core (crates/cal-core) │  │  Adapters (aperio-cal/<name>) │
│  Domain types + feature     │  │  Google, CalDAV, Graph, EWS,  │
│  traits (CalendarFeature,   │  │  Vikunja, Todoist, …,         │
│  TasksFeature, …)           │  │  each behind a plugin.        │
└─────────────────────────────┘  └───────────────────────────────┘
```

## The Cargo workspace

The repository is one Cargo workspace. Key members:

- **`crates/cal-core`** — the shared vocabulary: `Event`, `Task`,
  `Calendar`, `TaskList`, `Contact`, colour types, and the feature traits
  (`CalendarFeature`, `TasksFeature`, `ContactsFeature`). Every
  adapter implements a subset of these; the host speaks only `cal-core`.
- **`crates/adapter-local`**, **`crates/adapter-device-calendar`** — the
  calendars Aperio keeps itself and those the phone holds. They are part of the
  host and no plugins.
- **`crates/ical-mapping`** — iCalendar text to `cal-core` events and back,
  shared by the CalDAV and iCal adapters and by Exchange's invitations, so
  no adapter depends on another.
- **`crates/microsoft-zones`** — Microsoft's time-zone names (Windows ids
  such as `W. Europe Standard Time`) and tzdata's: the rules on top of the
  core's CLDR table, which the Exchange and Microsoft 365 adapters share.
- **`crates/microsoft-patterns`** — which repeat rules those two can store:
  the reading of an RRULE as one of their six patterns, or which part of it
  has none.
- **`crates/series-steps`** — a new series that keeps its deleted and
  changed occurrences, written in steps: their order, the waits, the proof and
  the take-back, on top of `cal-core`'s step rules. An adapter brings its
  requests and the reading of its answers (`series_steps::Provider`), as
  Google's and Microsoft 365's do.
- **`crates/oauth-loopback`** — the browser sign-in of an OAuth provider as far
  as it is the same for all: PKCE, the state, and on a desktop the listener on
  this computer that the browser is sent back to. Google, Microsoft 365,
  Dropbox and Webex use it; their addresses, scopes and the exchange of the
  code stay in each adapter.
- **`crates/plugin-core`** — the ABI contract: the `#[repr(C)]` vtable
  layouts, the call/marshalling shim, and the C header.
- **`crates/plugin-sdk`** — helper macros so a plugin author writes safe
  Rust, not raw FFI.
- **`crates/sync-core`** — the sync event log types (`SyncEvent`,
  `EventEnvelope`) shared between host and the sync machinery.
- **`crates/sync-engine`** — the machinery itself: writing, applying and
  compacting the event log, and the sync round.
- **`crates/vc-core`** — the types and the trait of a meeting provider.
- **`crates/host-core`** — everything a host does that desktop and phone share:
  accounts, reads and their cache, writes and the list of pending changes,
  reminders, the sync target. Neither Tauri nor UniFFI appears in it.
- **`crates/aperio-host`** — the host as a user interface asks it: every call by
  its name, with JSON in and out, over `host-core` and the plugins it is handed.
  Desktop and phone both ask it.
- **`crates/aperio-db`** — the SQLite schema and its migrations.
- **`crates/adapter-checks`** — what Aperio asks of every adapter, as tests each
  adapter runs itself.
- **`crates/sample-plugins`** — adapters of nobody, which the core is tested against.
- **`crates/builtin-oauth`** — Aperio's own OAuth clients, put in at build time.
- **`crates/cal-zone`** and **`crates/rrule`** — time zones and the expansion of
  repeat rules.
- **`crates/cal-core-wasm`** — the core's rules as WebAssembly: for the desktop's
  webview, and for the tests of everything written in TypeScript.

**Each adapter** is a repository of its own under
[aperio-cal](https://github.com/aperio-cal) (`google`, `caldav`,
`microsoft-graph`, `ews`, `vikunja`, `todoist`, `ical`, and the sync targets
`webdav`, `ftp`, `sftp`, `dropbox`, and `webex`), with two crates:
`adapter-<name>` is a normal Rust library implementing the relevant traits of
`cal-core`, `sync-core` or `vc-core`, and `-plugin` a thin wrapper that exposes
it over the C ABI as a plugin (see below). It takes the core's crates from this
repository by git. An app names each adapter it brings, with a tag, and points
those crates at its own copy of the core (`[patch]`), so there is exactly one.

Beside the crates: `shared/` is the TypeScript both apps use, `locales/` holds the
texts, and `web/` this documentation and the landing page.

Each app is a repository of its own and has this one in it as the submodule
`core/`, which points at one commit.

**The desktop's app** is
[aperio-cal/desktop](https://github.com/aperio-cal/desktop): a Cargo
workspace, npm packages and build tasks of its own, which reach the core by paths
(`core/crates/…`, `core/shared`, `core/locales`). `src-tauri/` (crate `aperio`) is
the app around the host — the window, the tray, notifications, sounds, files,
plugins and the browser sign-in — and `src/` its React interface. Each adapter it
brings is a loadable library from `plugins/<name>/`, staged beside its binary.

**The phone's app** is
[aperio-cal/mobile](https://github.com/aperio-cal/mobile) and reaches
the core the same way. Its Rust is `rust/` (crate `cal-ffi`): the core's rules
and `aperio-host` as a UniFFI library, with every adapter linked in, as iOS loads
none at run time.

## Frontend ↔ host communication

Desktop and phone ask the same host, `crates/aperio-host`. There is **one call
for everything**: a name and a JSON object of named arguments in, the answer or
an error with a code and a message out. The tables in `aperio_host::calls` name
every call with its arguments, its answer and the lane it runs on;
`cargo xtask ts-types` turns them into `shared/generated/HostCalls.ts`, so
TypeScript asks with

```ts
await hostCall('get_tasks', { list_id: listId })
```

and a wrong name or a wrong argument is a type error. A new call is a method of
the host and one entry in a table; the ways to it stay as they are.

The other way there is **one stream**: `aperio_host::HostEvent` names what can
change by itself and what each kind carries. The app hands every event over once
(`hostTold`), and whoever shows something of it listens for its kind:

```ts
useEffect(() => onHostEvent('sync_log', reload), [reload])
```

How a call reaches Rust is the frontend's own:

- **The desktop** has one Tauri command, `host_call`, and one Tauri event,
  `host-event` (`src/api/host.ts` and `src-tauri/src/host.rs` in its repository). The
  wrappers the UI calls live in `src/api/client.ts`.
- **The phone** has one function in each native module and one event
  (`modules/cal-ffi` in its repository). Its wrappers live in `src/api/client.ts`
  there.

What only one system can do stays with its app. On the desktop that is a
`#[tauri::command]` in its `src-tauri/src/commands/`: windows, the tray, sounds,
files, plugins, the browser sign-in.

### The domain types are generated, not mirrored

The shapes both frontends parse are **generated from the Rust types**, not
written twice. The crates that have such types carry
`#[derive(ts_rs::TS)]` behind an off-by-default `ts-export` feature;
`cargo xtask ts-types` writes `shared/generated/`, and `shared/types.ts`
re-exports from there. Run it after changing any of those types — CI runs
`cargo xtask ts-types --check` and fails, naming the files, when the committed
declarations no longer match the Rust.

The feature is off by default on purpose: cargo unifies features across the
whole graph, so turning it on would pull `ts-rs` into every adapter crate.

### Rules the UI needs during render come from the core, synchronously

Some rules are needed *while React renders*, and `invoke` cannot serve them:
IPC is asynchronous, a render function must return finished UI in one turn,
and an `Array.prototype.sort` comparator cannot await at all. So the desktop
reaches those rules through **WebAssembly** — `crates/cal-core-wasm`, compiled
into the webview and instantiated once at startup (`main.tsx` awaits
`initCoreRules()` before rendering). Mobile reaches the same Rust through a
synchronous Expo `Function`, and a frontend in Rust calls it directly.

There is **one call for all of them**: a rule's name and its arguments as a
JSON array in, its answer as JSON out. The table in `cal_core::rule_call` names
every rule with its arguments and its answer; `cargo xtask ts-types` turns it
into `shared/generated/CoreRules.ts`, so TypeScript asks with

```ts
coreRule('day_offers', today, weekStartsOn)
```

and a wrong name or a wrong argument is a type error. A new rule is a function
in `cal-core` and one entry in that table; neither binding changes. Each
frontend installs its one door at startup (`installCore`, `shared/core.ts`).
The bindings only translate: no rule may live in them.

What a frontend tells the reader comes from the core as well, but never as finished
text: a `cal_core::Message` names keys of `locales/<language>/translation.json` and
what fills their slots. `say(message, t)` (`shared/say.ts`) puts it in words. Which
sentence a failure gets is decided in `cal_core::failure_words`, whose tests read the
real locale files. Texts only one app says, for its own buttons and windows, are its own
(`locales/` in its repository); i18next looks there after the core's.

The desktop's Content Security Policy (its `src-tauri/tauri.conf.json`) carries
`'wasm-unsafe-eval'` in `script-src`: a webview compiles WebAssembly only with
it, and it allows nothing broader (unlike `'unsafe-eval'`). `tauri dev` and the
tests run without that policy, so its `src/wasm/csp.test.ts` guards it.

Two comparisons stand beside the call, because a sort asks them many times:
`compareNames` for names of things (case- and accent-insensitive) and
`compareTitles` for text the user wrote (digit runs by value: "Kapitel 2"
before "Kapitel 10"), both from `cal_core::collation`.

The rules about time zones answer from data built into the core:

- **The zone names** (`cal_core::series_clock`) are generated by
  `cargo xtask tz-list` from the tzdata jiff-tzdb bundles and the `backward` and
  `etcetera` files pinned in `crates/cal-core/tzdata`. The Windows zone ids
  Exchange and Microsoft 365 use are generated on top of them, from a pinned
  CLDR file, by `cargo xtask windows-zones`; the rules on top of that table are
  in `crates/microsoft-zones`.
- **Which zone the device is in** stays with the caller: the core reads no
  clock, so the views hand it `Intl`'s answer and `host-core` the device's IANA
  name.

**Do not reach for `localeCompare`.** Use `compareNames` / `compareTitles`
from `@aperio/shared` for text a person reads: they order in the language the
*user* chose rather than the one the operating system reports. For machine
strings (ISO day keys, RFC-3339 instants, ids) use `compareMachineStrings`,
which is a plain codepoint compare and needs no collation at all.

The collation data is a megabyte of baked CLDR, so `cal-core`'s `collation`
feature is off by default for the same reason `ts-export` is: only the two
frontend bindings switch it on.

The `zones` feature (`cal-zone`: jiff reading the tzdata jiff-tzdb bundles,
for offsets and every zone an adapter or the reminders read) is off by
default too. The phone's binding, the desktop host, the adapters that read
zones and, since stage 8 of DESIGN-series-time-zone.md, the WebAssembly door
switch it on: a series' dates and times are read on its own clock while the
form renders (`cal_core::wall_clock`). That is one pinned source built into
two desktop runtimes, so the desktop compares the host's tzdata release
(`tzdata_version`) with the module's (`tzdataVersion`) at startup and
refuses to start on a difference. No crate but `cal-zone` reads zone data,
and jiff is built without any database feature, so it never asks the
operating system. CI checks that the WebAssembly door carries cal-zone and
rrule, that chrono-tz stays out of the build, and that only cal-zone depends
on jiff.

Both event editors hold one form of the core (`cal_core::event_form`, wrapped
by `shared/eventForm.ts`). The host opens it (`open_event`), every change goes
through one rule that answers the next form and what to say of it
(`event_form_with`), another says what the form shows (`event_form_shown`),
and a save hands the form back (`save_event`). Inside it,
`cal_core::typed_times` holds the date and time fields as they were typed,
each edge on its own clock, and keeps the stored instants while nobody types;
`cal_core::event_zone_form` knows the zone of each edge, which ones a calendar
takes and what a pick asks (DESIGN-event-time-zone.md).

**A module behind an optional feature needs `#[cfg(feature = "…")]` on both
the `pub mod` and its `pub use`.** `cargo build --workspace` will not tell you
otherwise: cargo unifies features across everything in one build, so a
frontend binding that switches a feature on switches it on for the whole
workspace — while an adapter repository compiling the crate alone fails on the
missing dependency. CI therefore also runs `cargo check -p cal-core`,
`-p plugin-core` and `-p plugin-sdk` on their own.

## The plugin host & the C ABI

Adapters are loaded as **plugins** over a stable C ABI rather than linked
in directly. The host talks to a plugin through a `#[repr(C)]` *vtable* of
function pointers (`Option<VtableMethodFn>`), one table per capability
(calendar, tasks, contacts). Domain data crosses the boundary as serde
JSON, so adding an optional `#[serde(default)]` field is ABI-transparent;
adding a *method* means appending a new slot to the end of the vtable
(never reordering — that preserves binary compatibility).

On the host side, `plugin_core::shim` adapts a loaded vtable back into an
ordinary `cal-core` trait object (`FfiCalendarAdapter`, `FfiTasksAdapter`,
…), so the rest of the host is plugin-agnostic. The full contract lives in
the [Plugin Developer docs](/plugins/abi-reference/).

## Data path: local vs. external

- **Local data** (the built-in `local` adapter) lives in the host's own
  SQLite tables and is the source of truth for user-created calendars,
  events, tasks, contacts and colour labels. It also participates in sync.
- **External data** (Google, iCloud, …) is *cached*, not owned. The host
  keeps a snapshot in `cache_*` tables (see `crates/host-core/src/cache`) so the
  app paints instantly on launch, then revalidates in the background
  (stale-while-revalidate). Provider mutations go out through the adapter;
  the provider remains the source of truth.
  - Both the **item** reads (`get_events`/`get_tasks`/`get_contacts`) **and
    the catalog** reads (`list_calendars`/`list_task_lists`/
    `list_contact_lists`) are non-blocking: a cold snapshot is served as the
    (possibly empty) cached rows plus one deduplicated background refresh —
    never an inline `await` on the network. A slow provider therefore can't
    gate first paint. When the refresh lands it registers the
    container→account routes and tells `cache_updated`; `CacheSyncListener`
    then re-runs the affected catalog *and* invalidates the item hooks so
    rows that couldn't be routed on the cold paint fill in.
  - One read only looks: `get_series_rows` returns the cached rows of one
    series besides its master — its changed and cancelled occurrences, whatever their dates — by
    id, with how far the cache reaches (`SeriesReach`: `complete`, a
    `window`, or `unknown` after a write). Splitting a series needs every
    such row, so this read never refreshes, never repairs bindings and never
    hides cancelled rows.
  - On the frontend, `CalendarStore` exposes a **per-source** loading flag
    (`calendarsLoading`/`taskListsLoading`/`contactListsLoading`), and each
    data hook gates on the one catalog it needs (events → calendars, tasks →
    task lists, contacts → contact lists). A slow calendar enumeration no
    longer holds the task or contacts view's first paint.

All persisted files go through `paths::resolve_data_dir()` so the app
stays portable (a `data/` next to the executable when present, otherwise
the OS data dir) — never hard-code an OS path.

## The sync engine (event log)

Cross-device sync is **multi-writer, peer-to-peer** — there is no
coordinating "primary device". Local mutations are appended to an **event
log** (`sync-core`'s `SyncEvent` variants like `calendar.created`,
`event.updated`, `color_label.deleted`). The log is exchanged through a
sync backend (WebDAV, Dropbox, …, themselves plugins) and an **applier**
(`crates/sync-engine/src/applier.rs`) merges incoming events into the
local store with field-level, last-writer-wins conflict resolution;
genuine conflicts surface to the user. `DESIGN.md` § 19 is the full spec.
