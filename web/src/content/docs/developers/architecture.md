---
title: "Architecture"
---

## The three layers

```text
┌──────────────────────────────────────────────────────────────┐
│  Frontend  (React + TypeScript, src/)                        │
│  Accessible views, dialogs, the keyboard model. No provider  │
│  logic, no persistence — it only calls Tauri commands and    │
│  listens for events.                                         │
└───────────────▲───────────────────────────┬──────────────────┘
                │  invoke<T>(cmd, args)      │  emit(event)
                │  (request/response)        │  (host → UI push)
┌───────────────┴───────────────────────────▼──────────────────┐
│  Host  (Rust, src-tauri/, crate `aperio`)                    │
│  • Tauri command handlers (src-tauri/src/commands)           │
│  • SQLite database + migrations (crates/aperio-db)           │
│  • Snapshot cache for external data (crates/host-core)       │
│  • Sync engine (crates/sync-engine, host-core/src/event_log) │
│  • Plugin host: loads adapters over a C ABI                  │
└───────────────▲───────────────────────────┬──────────────────┘
                │  cal_core traits           │  C ABI vtables
                │  (in-process, local store) │  (FFI, plugins)
┌───────────────┴────────────┐  ┌────────────▼──────────────────┐
│  cal-core (crates/cal-core) │  │  Adapters (crates/adapter-│
│  Domain types + feature     │  │  *) — Google, CalDAV, Graph,  │
│  traits (CalendarFeature,   │  │  EWS, Vikunja, Todoist, local │
│  TasksFeature, …)           │  │  …, each behind a plugin.     │
└─────────────────────────────┘  └───────────────────────────────┘
```

## The Cargo workspace

The repository is one Cargo workspace. Key members:

- **`crates/cal-core`** — the shared vocabulary: `Event`, `Task`,
  `Calendar`, `TaskList`, `Contact`, colour types, and the feature traits
  (`CalendarFeature`, `TasksFeature`, `ContactsFeature`). Every
  adapter implements a subset of these; the host speaks only `cal-core`.
- **`crates/adapter-*`** — one crate per provider (`-local`,
  `-google`, `-caldav`, `-microsoft-graph`, `-ews`, `-vikunja`,
  `-todoist`, `-ical`). Each is a normal Rust library implementing the
  relevant `cal-core` traits. The sync targets (`-webdav`, `-ftp`, `-sftp`,
  `-dropbox`) implement `sync-core`'s trait, `-webex` implements `vc-core`'s.
  `-device-calendar` reads the calendars the phone itself holds.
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
- **`crates/adapter-*-plugin`** — a thin wrapper that exposes an
  adapter over the C ABI as a plugin (see below); `adapter-*-cdylib` builds the
  same wrapper as a library that can be loaded at run time.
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
- **`crates/aperio-db`** — the SQLite schema and its migrations.
- **`crates/host-plugins`** — links the bundled plugins into a host.
- **`crates/builtin-oauth`** — Aperio's own OAuth clients, put in at build time.
- **`crates/cal-zone`** and **`crates/rrule`** — time zones and the expansion of
  repeat rules.
- **`crates/cal-core-wasm`** and **`crates/cal-ffi`** — the doors to the two user
  interfaces: the core's rules as WebAssembly for the desktop's webview, and the
  whole host as a UniFFI library for the phone.
- **`src-tauri`** (crate `aperio`) — the Tauri application/host.

Beside the crates: `src/` is the desktop's React interface, `mobile/` the React
Native app, `shared/` the TypeScript both use, `locales/` the texts, and `web/`
this documentation and the landing page.

## Frontend ↔ host communication

Two directions, both standard Tauri:

1. **Commands (request/response).** The UI calls
   `invoke<T>('command_name', { args })`; the host runs a
   `#[tauri::command]` handler and returns a serde-serialisable value.
   Wrappers live in `src/api/client.ts`; handlers in
   `src-tauri/src/commands/`.
2. **Events (host → UI push).** The host `emit`s named events (e.g.
   `cache-updated`, `sync-conflicts-changed`); the UI subscribes and
   reacts (refetch, show a dialog). This drives the
   stale-while-revalidate cache refresh and sync status updates.

### The domain types are generated, not mirrored

The shapes both frontends parse are **generated from the Rust types**, not
written twice. `cal-core`, `plugin-core` and `host-core` carry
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
synchronous Expo `Function`, and a future native frontend links it directly.

`cal-core-wasm` is **pure marshalling**: strings in, values out, every body a
`match`. No rule may live there — it exists so rules can live in the core.

The app's Content Security Policy (`src-tauri/tauri.conf.json`) carries
`'wasm-unsafe-eval'` in `script-src`: a webview compiles WebAssembly only with
it, and it allows nothing broader (unlike `'unsafe-eval'`). `tauri dev` and the
tests run without that policy, so `src/wasm/csp.test.ts` guards it.

Some of the rules that cross today:

- `isImportantPriority`, `normalPriority`, and on the desktop `priorityRank`;
- **text ordering**, `cal_core::collation` — `compare_names` for names of
  things (case- and accent-insensitive) and `compare_titles` for text the user
  wrote (digit runs by value: "Kapitel 2" before "Kapitel 10");
- **the series clock**, `cal_core::series_clock`:
  - `seriesClockZone` answers which stored zone names a series repeats on;
  - `canonicalZone` resolves a tzdata name to its zone;
  - `expansionClock` answers which clock a series is read on at all —
    `device-days` for an all-day series (it repeats on the days its reader
    sees, whatever zone it carries), `zone` for the zone it stores, `utc`
    otherwise. WHICH zone the device is in stays with the caller: the core
    reads no clock, so the views hand it `Intl`'s answer and host-core hands it
    the device's IANA name.

  All three are plain strings, with `''` for none, because every expansion of a
  series asks. The names are generated by `cargo xtask tz-list` from the
  tzdata jiff-tzdb bundles and the `backward` and `etcetera` files pinned in
  `crates/cal-core/tzdata`.
  The Windows zone ids Exchange and Microsoft 365 use are generated on top
  of them, from a pinned CLDR file, by `cargo xtask windows-zones`; the rules
  on top of that table are in `crates/microsoft-zones`.
  `seriesClockChange` (`cal_core::series_clock_change`, behind `zones`)
  answers what choosing another zone for a series writes: whether the
  editors ask which days to keep, and the two answers, "as they fall now"
  and "as the rule says", each written or refused with a reason. It is a
  JSON door of its own, pinned by `seriesClockChange.json`.

- **the zone part of an event's form**, `cal_core::event_zone_form`:
  `eventZoneForm` is one JSON question with nine ops. It answers how an
  editor's two edges open, what each shows (a picker, a line to read and
  why, or nothing, the clock the fields stand on, the zone in effect, the
  verdicts and whether its list marks the zones this device refuses), what
  a save writes, why it is refused and which change of the series' clock it
  still asks or waits for, the device's default (spelled the way this
  device writes the zone), what a pick and a switch do (a switch of the scope away from the
  whole series drops its answer and names the picks that no longer apply),
  and how "keep the series' zone" puts the start back. Outside the editors
  it judges which zones a row keeps in a calendar it is copied, moved,
  duplicated or imported into, and why it is refused (`intoCalendar`), and
  which zones a copy in an event group takes when a change is carried to it
  (`ontoCopy`). It reads no tzdata, so it is in every build. Pinned by
  `eventZoneForm.json`; the editors ask it from stage 2f of
  `DESIGN-event-time-zone.md`, the other paths from stage 3.

- **the world zone list**, `cal_core::zone_list`: `zoneLabels`, `zoneSearch`
  and `zoneChoice` give the names, the search and where a stored zone stands;
  `zoneOffsets` the offsets and the order of the cities; `zoneGroups` the list
  as groups of zones with the same rules from today on (decision 118a), the
  rows above it and every zone's marks for the series' calendar. The offsets
  and groups need the zones (`cal-zone`), which the module carries since
  stage 8, so both surfaces answer them synchronously.

`src/wasm/coreRules.ts` holds every WebAssembly door.

**Do not reach for `localeCompare`.** Use `compareNames` / `compareTitles`
from `@aperio/shared` for text a person reads — each surface installs its own
door into the core at startup (`installTextCollation`), bound to the language
the *user* chose rather than the one the operating system reports. For machine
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
stays without rrule and chrono-tz, that chrono-tz stays out of the build,
and that only cal-zone depends on jiff.

Both event editors hold their date and time fields through one shared form
model: `shared/clockFields.ts` (a pair of fields, each edge on its own clock,
holding the stored instants while untouched) and `shared/zoneFormText.ts`
(the labels that name a clock, the times on this device and the gap
message). Each edge has a zone of its own (stage 2 of
DESIGN-event-time-zone.md): `shared/eventZoneForm.ts` is the shell around
`cal_core::event_zone_form` (installed at startup on both platforms and in
vitest, like every door), building its questions from what an editor holds
and sequencing the answers (a pick asks at once, a save settles the series'
clock), and `shared/zoneEdgeText.ts` has the words for each edge.
`shared/seriesZoneForm.ts` keeps what stays beside the core (the zones a
calendar stores, what a save writes and moved, what an answer of the core
does to the fields of the forms it answers). Which clock the fields stand
on and which zones a save writes, every form asks the core: the desktop
since stage 2g-2d, the phone since 2g-3e.
`shared/ruleSetAt.ts` notes the start the user set a repeat rule at and reads
it in the frame of the scope a save writes (the desktop since stage 2g-2d, the
phone since 2g-3d), so a new date moves the rule from there.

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
    container→account routes and emits `cache-updated`; `CacheSyncListener`
    then re-runs the affected catalog *and* invalidates the item hooks so
    rows that couldn't be routed on the cold paint fill in.
  - One read only looks: `get_series_rows` (on the phone, `get_events_json`
    with a `series_id`) returns the cached rows of one series besides its
    master — its changed and cancelled occurrences, whatever their dates — by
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
