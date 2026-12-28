---
title: "The C ABI"
---

The host loads a plugin as a shared library and calls into it through a
stable, versioned C ABI defined in the `plugin-core` crate, mirrored by the
hand-maintained C headers `aperio_plugin.h` (lifecycle + exported symbols) and
`aperio_plugin_vtables.h` (the capability vtables). You normally interact with
it through the [Rust SDK](/plugins/rust-sdk/); this chapter documents the
contract itself.

## Lifecycle

A plugin exports a small set of `extern "C"` symbols the host calls:

- **Discovery** — the host reads `plugin.json` for the id, type,
  capabilities and ABI version.
- **`plugin_open_instance(config_json) -> OpenInstanceResult`** — create an
  instance from a JSON config string (e.g. `{ "token": "…" }`). The host
  threads per-account configuration/secrets in here. Returns an opaque
  handle (a pointer) on success, or an error.
- **`plugin_close_instance(handle)`** — destroy the instance and free its
  resources.
- **`aperio_plugin_set_log(log_fn)`** *(optional)* — the host calls this once,
  right after creation, to hand the plugin a host-side log sink so the
  plugin's diagnostics reach the host log. See [Logging](#logging).

The SDK's `declare_lifecycle!` and `declare_cdylib_exports!` macros generate
these for you (including the metadata and log exports).

## Vtables: one table per capability

The host talks to an instance through `#[repr(C)]` **vtables** — structs of
nullable function pointers (`Option<VtableMethodFn>`). Every plugin points its
single vtable slot at the same outer struct, `AdapterVtable`, with one pointer
per feature family:

```text
AdapterVtable {
    vtable_version: u32,          // = ABI_VERSION
    struct_size:    u32,          // = sizeof(AdapterVtable)
    calendar:        *const CalendarVtable,   // null if unsupported
    tasks:           *const TasksVtable,      // null if unsupported
    contacts:        *const ContactsVtable,   // null if unsupported
    sync:            *const SyncVtable,       // null if unsupported
    videoconference: *const VcVtable,         // null if unsupported
}
```

Fill in the families you serve; leave the rest null. The manifest's
`capabilities` array must name exactly the non-null ones — the host checks at
load time and refuses a plugin that promises a surface it does not ship.

A capability you don't support is a **null pointer**. Within a vtable, a
method you don't implement is a **`None` slot** — the host treats it as
"unsupported" and falls back to a sensible default (e.g. an empty list, or
an `Unsupported` error for an action).

## Method signature

Every method slot has the same shape:

```text
unsafe extern "C" fn(handle: *mut c_void,
                     args:   *const u8,
                     len:    usize) -> PluginCallResult
```

- **`handle`** is the instance pointer from `plugin_open_instance`.
- **`args`** / **`len`** are a serde-JSON byte buffer of the method's
  arguments (multiple args are wrapped in a small struct).
- The return `PluginCallResult` carries either a serde-JSON-encoded success
  value or an error object (see below).

So **all domain data crosses as serde JSON**. The SDK decodes args and
encodes results for you.

## When a call fails

A failed call returns a non-zero status and, as its payload, one JSON error
object:

```json
{ "class": "forbidden", "busy": { "detail": "http-429" }, "wait_ms": 600000 }
```

- **`class`** is required and names the kind of failure. The host reads it,
  not the status. Each class has one status, and you send that status:

  | class | status | | class | status |
  |---|---|---|---|---|
  | `unsupported` | 1 | | `protocol` | 6 |
  | `invalid_input` | 2 | | `io` | 7 |
  | `auth` | 3 | | `conflict` | 8 |
  | `network` | 4 | | `forbidden` | 9 |
  | `not_found` | 5 | | `internal` | 10 |
  | `unreached` | 4 | | | |

  Where the two disagree, the class wins and the host says so in its log.
  `unreached` is a request that never left: no connection could be made.
  It shares `network`'s status, but the host knows from it that nothing was
  changed, and a change that can wait is sent again later. A request that
  could not be built is no unreached one: it would fail again, so send
  `network`.
  `io` is a sync backend's local storage failing; a calendar, tasks or
  contacts plugin that sends it is read as an internal error.
- **`detail`** is the text that goes with it, UTF-8, the words a user may
  see. Leave it out when it is empty.
- **What a failure says beyond its kind** has members of its own. Leave out
  each one that does not apply; the host never reads them from `detail`, so a
  text that only spells `provider-busy:` is no busy answer. A sync backend's
  failure keeps only its kind and the text its members read as.
  - **`refusal`**: why a write certainly changed nothing, one of the
    `WriteRefusal` words (`server-refused`, `uid-taken`, `provider-busy`, …).
  - **`loss`**: with the refusal `exceptions-would-be-lost`, what writing a
    series again would make the provider drop: `{ "rewrite": <rewrite>,
    "changed": <count>, "deleted": <count> }`. The rewrite is `slot` (start
    and end), `zone` or `pattern`; `changed` counts the occurrences changed
    on their own, `deleted` the deleted ones that would come back. The host
    asks the user with it and sends the same write again with their consent.
  - **`zone`**: with the refusal `series-zone-not-storable`, the canonical
    tzdata name of the zone the calendar cannot store for a series
    (`America/Vancouver`), which the host reads out as its city; `detail` is
    then a word for the log.
  - **`read_refusal`**: why a read was turned away (`token-refused`).
  - **`busy`**: a provider asking to wait, `{ "detail": <word>, "reach":
    <reach> }`. The word is one of `http-429`, `http-503`, `rate-limit`,
    `user-rate-limit`, `server-busy`, `quota-used-up`. `reach` is `account`
    (the default: the whole account waits) or `family` (only calendars, tasks
    or contacts, the kind the call was about). It implies the `provider-busy`
    refusal. `quota-used-up` is for a quota whose provider names when it is
    filled again: give that as `wait_ms`. A quota without a time is a refusal
    (`server-refused`).
  - **`wait_ms`**: how long the provider asked to wait, in milliseconds; the
    host keeps whole seconds, rounded up, at most what milliseconds hold in
    64 bits. Only with a busy answer and with a series written step by step
    (below). While it runs, at most an hour (with `quota-used-up` at most 31
    days), the host asks nothing of what the answer reached of its own accord
    (its reminders ring from what it read last, and a task list's own person
    is the one it noted); what the user starts still asks.
  - **`wait_busy`**: with a series written step by step that names a wait,
    the busy answer that named it, shaped like `busy`: `{ "detail": <word>,
    "reach": <reach> }`. The host holds the account as far as it reached
    while the wait runs. It never makes the failure a busy answer, and the
    host drops it without `wait_ms`. Left out, the wait holds only the kind
    of data of the call.
  - **`leftover`**: what a failed write left behind (`created-may-stand`,
    `partly-saved`). A third word, `meeting-may-stand`, is the host's own: a
    failed `create_meeting` whose answer was lost becomes it, so a
    videoconferencing plugin only has to tell the kinds apart. A request that
    never left is `unreached`, one the provider turned down `forbidden` or
    `invalid_input`; `network`, `protocol` and `internal` read as "the meeting
    may stand".
  - **`why`** and **`invited`**: the reason of a series written step by step
    that was taken back (`refusal` `deletions-not-kept`) or may stand
    (`leftover` `created-may-stand`), and whether its invitees may have heard
    of it.

  In Rust, build these through `cal_core::Error`'s constructors
  (`provider_busy_waiting`, `refused`, `exceptions_would_be_lost`,
  `series_zone_not_storable`, `read_refused`, `deletions_not_kept`,
  `created_may_stand`, and `with_wait_busy` for the answer behind a step
  run's wait); the SDK writes them for you.
- **A save that stands in part**: `leftover` `partly-saved`, class
  `network`, with **`step`**, the request that did not land (one word), and
  **`cause`**, why, as an error object of its own:
  `{"class": "network", "leftover": "partly-saved", "step": "assignees",
  "cause": {"class": "auth", "detail": "token refused"}}`. Its `detail` is
  left out: the host writes the text from the step and the cause. A busy
  cause carries no wait, since nothing waits once part of a change stands.
  The host reads a `cause` like any error object, a class it does not know
  as `internal`. It leaves out a `cause` that is no error object or that
  says something stands itself, and a `step` that is no string; the save
  then still reads as standing in part, without them.
  In Rust, `cal_core::Error::after_landed` builds it.
- **Members the host does not know are ignored**, so later revisions can add
  some without breaking you. A class the host does not know keeps its
  `detail`, and the call's status names the kind.

A payload that is not such an object (a JSON object with a `class` member) is
still read: as the text of an error of the kind its status names, and a status
the host does not know as an internal error that names it. That keeps a plugin
that cannot build JSON in an error path working, but the user sees the bare
text, so send the object.

The `error` of a failed `open_instance` is the same object, its class
`invalid_input` for `APERIO_PLUGIN_ERR_INVALID_CONFIG` and `internal`
otherwise; the host shows its `detail`. The named exports
(`interactive_auth`, `discover`, `probe_host_key`, `import_file`) answer a
failure the same way. In Rust the SDK writes the object for you:
`plugin_sdk::write_error_response` for a call, and the same object in the
`error` of a failed `open_instance`.

One success carries the object too: when `move_event` moved an event but
could not read it back at its new place, its answer's `read_error` is the
object of that read's failure. There a class the host does not know reads as
`internal`, with its `detail`, and the move stands. The bare-text fallback
does not hold there: a `read_error` that is not an error object (a string, an
object without `class`) fails the whole answer, and the host reports a move
that landed as failed.

### An item and where it lies

A call that changes or deletes one event, task or contact without sending the
whole of it names where that lies. The item is an object, `cal_core::ItemRef`
(`&ItemRef` in Rust):

```json
{ "id": "ev-1", "container_id": "work" }
```

`container_id` is the calendar, task list or address book the user saw it in.
Look for the item there and nowhere else: at Google a guest's copy of a meeting
has the same id, and a search through every calendar could delete the wrong one.
Where the item is not in its container, answer `not_found`.

| Call | The object is |
|---|---|
| `delete_event`, `respond_to_event` | `event` |
| `add_event_exdate`, `respond_to_occurrence` | `series` |
| `set_contact_photo` | `contact` |
| `delete_task`, `delete_contact`, `delete_contact_photo` | the whole argument |

Where your provider can tell versions apart, change and delete an event or a
contact only over the one the user saw: the `etag` of what `update_event` and
`update_contact` get, the `version` in the object of what `delete_event` and
`delete_contact` get. Where the provider holds another by now, write nothing and
answer `conflict`. Aperio then reads the event again with `get_series_rows`, or the
contact's book with `get_contacts`, lays the change over what it finds and calls
you once more, or tells the user that somebody else changed the same thing.
Without a version, go ahead.

### The key of a creation

`create_event`'s `event`, `create_task`'s `task` and `create_contact`'s `contact`
can carry a `key`. It is a UUID and names that one creation: Aperio draws it once
and hands in the same one with every further try, so that something whose answer
got lost does not come to stand twice. It is absent where nobody will ask later.
Give it to your provider wherever that can keep it: as the event's id, its `UID`,
a transaction id or a property of your own.

`created_event_id` takes the arguments of `create_event` and answers with the id
of the event made under that key, or `null` where there is none.
`created_task_id` and `created_contact_id` do the same for `list_id` and `key`.
Find it by the key alone, never by title or time, and answer with an error where
you could not look. Leave the slot empty if your provider keeps no key: Aperio
then does not send an event whose answer got lost again by itself, looks for a
task or contact among what your listing shows, by its contents, and asks the user
where it cannot tell.

### A contact as a whole

`whole_contact` takes the contact as Aperio last read it and answers with the
contact as your provider has it now, including what your listings leave out, such
as postal addresses that are only told contact by contact. Aperio asks for it
before it moves the contact to another address book, where it creates a copy and
deletes the original. Answer `null` where a listing tells everything, `not_found`
where the contact is gone, and an error where you could not look: the contact then
stays where it is. Leave the slot empty if your listings leave nothing out.

### A creation that stops halfway

Some providers take a new event only in several requests: the series first,
then each deleted occurrence. If your `create_event` works like that, what to do
when it cannot finish depends on whether the host will come back:

- **Without `key` in the event,** nobody comes back. Delete what you made and
  answer `deletions-not-kept`, or `created-may-stand` where the deletion
  failed.
- **With `key`,** and something that may pass (the provider is busy, a server
  error, a lost answer, no time left, a refused sign-in): leave the event as it
  is and answer `created-may-stand`, with `wait_ms` where the provider named a
  wait. That does not go where the create itself told the invitees: they would
  see the deleted occurrences until the next try, so delete it as above. Delete
  it too where the provider turns a step down for good. After
  `deletions-not-kept` the key is used up: the next try comes with a new one.
- **With `key`, and the create brought no clear answer,** but you find the event
  there: an earlier try may have made it. Go on as with `resumes`.
- **With `resumes`,** an earlier try made the event under that id. Create
  nothing. Read it, make what is missing, and invite whoever is not invited yet.
  Something already done is not an error. Never delete this event. If you are
  stopped again, answer as before; if the provider turns a step down for good,
  answer `partly-saved` with the step `occurrences` and the cause. Answer
  `not_found` where the event no longer exists.

A plugin that answers `created_event_id` and creates in steps has to do all of
this: the host uses what `created_event_id` finds as `resumes`.

## Memory ownership

- The host owns the `args` buffer it passes in; the plugin must not retain
  it past the call.
- Result buffers the plugin returns are handed back through the
  `PluginCallResult` contract and freed via the agreed mechanism (the SDK
  handles this) — the plugin allocates, the host signals when done.
- The instance handle is owned by the plugin and freed only in
  `plugin_close_instance`.

## Logging

A plugin shared library links its own logging stack, so by default its
diagnostics never reach the host's log (`data/logs/aperio.log`). One optional
export bridges that gap:

```text
void aperio_plugin_set_log(void (*log)(uint8_t level,
                                       const char *target,
                                       const char *message));
```

The host calls `aperio_plugin_set_log` once, right after
`aperio_plugin_create`, handing the plugin a log sink. To forward a log line
the plugin calls `log` with:

- **`level`** — a severity byte: `1` ERROR, `2` WARN, `3` INFO, `4` DEBUG,
  `5` TRACE (the `APERIO_PLUGIN_LOG_LEVEL_*` constants; they mirror
  `tracing::Level`).
- **`target`** — the event's target/module (e.g. `my_adapter::sync`).
- **`message`** — the rendered message.

`target` and `message` are NUL-terminated UTF-8 valid only for the duration of
the call, and the callback must not unwind across the boundary. The host
re-emits each forwarded event into its own log at the same level, under the
target `aperio::plugin`, keeping your original target in a `source` field — so
look for `aperio::plugin` lines (with `source=my_adapter::…`) in `aperio.log`.
The host's own log-level filter then decides what is actually written.

The export is **optional** — like an absent vtable slot. A plugin built before
this ABI addition simply doesn't forward, and the host treats a missing symbol
as "no logging", never a load error. (On the static-linked mobile build the
plugin already shares the host's logging, so the host never calls it.)

**Rust plugins get this for free.** `declare_cdylib_exports!` emits
`aperio_plugin_set_log` and installs a forwarding subscriber, so your ordinary
`tracing` / `log` macros (`warn!`, `info!`, …) reach the host log with no extra
code. **C / other-language plugins** implement the export themselves and call
the supplied function pointer for each line they want forwarded.

## Nothing may unwind across the boundary

In either direction, and it is not a style rule. An exception or panic escaping
a function on this boundary **terminates Aperio** — not your adapter, the whole
app, with every other account the user had open, at a moment your code chose.
A single `unwrap` on a field a server stopped sending is enough.

Report a failure as a status code instead: a non-zero `APERIO_PLUGIN_CALL_ERR_*`
with an error object ([When a call fails](#when-a-call-fails)). The host is built for that — the account shows an error and
everything else keeps working.

**Rust plugins get this for free.** Every entry point `plugin-sdk` emits or
wraps catches: the async vtable slots through its dispatch helpers, a slot
that marshals its own result (such as a sync backend's `fetch_sound_asset`)
through `plugin_sdk::guarded`, `open_instance` /
`close_instance` / `discover` / `interactive_auth` / `probe_host_key` /
`strings` inside the SDK, and `aperio_plugin_create` / `destroy` / `set_log` /
`set_host_channel` in the macro that emits them. A panic comes back as
`APERIO_PLUGIN_CALL_ERR_INTERNAL` carrying its own message as the detail, and the instance
stays usable for the next call. If you hand-write a vtable slot that does not
go through a dispatch helper, wrap its body in `plugin_sdk::guarded` — a test
in the Aperio tree fails on one that does not.

You still want to avoid panicking: the message is a clue, not a diagnosis, and
the adapter's own state after a caught panic is whatever the panic left behind.
But a bug in one method costs that method.

**C and C++ plugins catch at the boundary themselves.** Every entry point the
host calls: `aperio_plugin_create`, the lifecycle hooks, every vtable slot,
every named export.

**One caveat, and it is the opposite of what it looks like.** Aperio's own
bundled plugins build with `panic = "abort"`, so in a shipped Aperio build
there is no unwinding for the catch to catch — the abort happens first, and the
protection above is *not* in force. It is in force in a debug build, and in any
plugin built outside Aperio's workspace, because a cargo profile belongs to the
workspace that declares it and **does not travel**. So: this protects YOUR
plugin, built YOUR way. It does not make Aperio's own bundled adapters
crash-proof, and it is not a reason to relax about panicking.

## Versioning & compatibility

Every vtable starts with the same two `u32`s: `vtable_version` (= `ABI_VERSION`)
and `struct_size` (= `sizeof` that struct). They are the only two fields the host
reads before it knows the layout, and **you must set both** — the size is what
lets a newer host read your vtable without assuming it is as long as its own.
The rules:

- **Never reorder or remove** a vtable slot, and never change the size of an
  existing field, without a new ABI revision: the host reads slots by
  position, so a revision that moves one stops loading the plugins built before
  it. New
  methods are **appended** to the end, so existing offsets stay stable.
- **Appending a slot to an existing vtable needs no ABI bump.**
  The host copies `struct_size` bytes of your vtable into a zeroed one of its
  own, so a slot appended after you built arrives as `None` and is reported as
  unsupported — the same as a slot you deliberately left `NULL`. Your plugin
  keeps loading.
- Adding a whole **new** vtable for a **new** plugin type needs no bump:
  nothing reads it unless that type exists.
- Because data is serde JSON, adding a `#[serde(default)]` field to a
  domain type is **ABI-transparent** — it doesn't touch the vtable at all.
  Only a brand-new *method* needs a vtable slot.
- A new optional **named export** needs no bump either. It is looked up by
  symbol at load time and its absence simply means the host asks you to do
  less.

`plugin-core` has a compile-time assertion that the vtable struct sizes
match the C header, so the Rust and C views can't drift.

See [ABI versions](/plugins/abi-versions/) for what decides whether the number
moves; the doc comment on `ABI_VERSION` in `crates/plugin-core/src/version.rs` lists every revision.

## Other surfaces

Sync backends and videoconference providers use the same lifecycle, the same
JSON-over-FFI mechanics and the same outer vtable — they fill `sync` or
`videoconference` instead of `calendar`. The patterns above generalise, and
one plugin may fill several.

Three points of the videoconference table are easy to miss. `delete_meeting`
takes an object, `{id, notify_attendees}`, not a bare meeting id: taking a
meeting down is also a question about the people who were invited. It may come
long after the event is gone; "not found" and "unsupported" both let the
meeting go.
`update_meeting` gives a meeting the title and time its event has now, once
the event is saved: `{id, title?, window?, occurrences?, notify_attendees}`,
with `window` as `{start_time, end_time, repeat?}`. A key that is absent means
"leave that as it is", so do not fill it with a value of your own. `repeat` is
the exception, as it belongs to the window: absent for a meeting that takes
place once and did before, `"no-longer"` where it was a series until now, and
`{"by": {rrule, timezone}}` for a series. `create_meeting` gets the same
`{rrule, timezone}` as its own `repeat`, absent for a single meeting. The rule
has no `DTSTART`: the first date is the start, on the clock of `timezone`.
Refuse a rule your service cannot plan with the refusal
`meeting-rule-not-storable`, before anything is sent. `occurrences` names dates of
the series that differ from its rule, as `{slot, held}`: `slot` is when the rule
has the date begin, and `held` is `{title, start, end}`, or `null` where the date
is left out. They apply after `title` and `window`. A meeting without a title and
time of its own, such as a permanent room, has nothing to change: answer OK. The
slot may be `NULL`; the meeting then keeps the title and time it was made with,
and the host tells the user so whenever the event gets others.
`resolve_meeting` (by join link) and `list_meetings` (by time range) may be
`NULL`; the host then leaves out what needs them instead of failing. The slot
shapes are spelled out in `aperio_plugin_vtables.h` and in the `vc-core`
rustdoc.
