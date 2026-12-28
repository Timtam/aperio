---
title: "ABI versions and how to migrate"
description: "What the current Aperio plugin-ABI revision changed, what a plugin author has to do about it, and the rules that decide when the number moves at all."
---

A plugin declares an `abi_version` in its `plugin.json`, and the host loads it if
that number is in the range the host supports. This page says what the current
revision changed and what moving to it costs you; every earlier revision is in
the history the last section points to.

**Current: ABI 7, and only ABI 7 loads.** The authoritative numbers are
`ABI_VERSION` and `ABI_VERSION_MIN` in `crates/plugin-core/src/version.rs`; if
your host refuses your plugin with an ABI mismatch, those are what it compared
against. Anything ABOVE the host's own is refused — a host cannot tell a revision
it has never seen from one that changed what an existing field means. Use
`min_app_version` when your plugin needs a newer Aperio, so the user is told to
update Aperio instead of shown an ABI error.

## v6 → v7

A call that changes or deletes one event, task or contact, without sending the
whole of it, names where that lies. No slot moved; what changed is the arguments
of eight calls. Where a bare id was, there is now an object, `cal_core::ItemRef`:

```json
{ "id": "ev-1", "container_id": "work" }
```

`container_id` is the calendar, task list or address book the user saw it in. The
deletion of an event or contact may carry a third field, `version`: its `etag` as
the user saw it.

| Call | Before | Now |
|---|---|---|
| `delete_event`, `respond_to_event` | `event_id` | `event` |
| `add_event_exdate` | `event_id` | `series` |
| `respond_to_occurrence` | `series_id` | `series` |
| `set_contact_photo` | `contact_id` | `contact` |
| `delete_task`, `delete_contact`, `delete_contact_photo` | the id itself | the object itself |

So:

1. `"abi_version": 7` in your `plugin.json`.
2. In Rust, take `&ItemRef` in those methods and in the argument structs of
   their `ffi_*` wrappers.
3. Look for the item in that container and nowhere else. If you searched every
   calendar or list for the id, take the search out: at Google a guest's copy of a
   meeting has the same id, and a search could delete the wrong one. Where the
   item is not in its container, answer `not_found`.
4. Where your provider can tell versions apart, change and delete an event or
   a contact only over the one the user saw: the `etag` of what `update_event`
   and `update_contact` get, the `version` of what `delete_event` and
   `delete_contact` get. Where it holds another by now, write nothing and
   answer `conflict`. Aperio then reads the event again with `get_series_rows`,
   or the contact's book with `get_contacts`, lays the change over what it
   finds and calls you once more, or tells the user that somebody else changed
   the same thing. Without a version, go ahead.

A 6 finds none of its arguments in such a call, so it no longer loads.

Within revision 7, `create_event`'s `event` gained `key`, and the calendar
vtable the slot `created_event_id` at its end. The key is a UUID and names that
one creation: Aperio draws it once and hands in the same one with every further
try, so that an event whose answer got lost does not come to stand twice. It is
absent where nobody will ask for the event later. Give it to your provider
wherever that can keep it (as the event's id, its `UID`, a transaction id or a
property of your own). `created_event_id` takes the arguments of `create_event`
and answers with the id of the event made under that key, or `null` where there
is none; find it by the key alone, never by title or time, and answer with an
error where you could not look. A plugin built from revision 7 before them still
loads: it creates as before, and Aperio does not send a create whose answer got
lost again by itself.

The contacts vtable gained the slot `whole_contact` at its end. It takes the
contact as Aperio last read it and answers with the contact as your provider has
it now, including what your listings leave out, such as postal addresses that
are only told contact by contact. Aperio asks for it before it moves the contact
to another address book, where it creates a copy and deletes the original.
Answer `null` where a listing tells everything, `not_found` where the contact is
gone, and an error where you could not look: the contact then stays where it is.
Leave the slot empty if your listings leave nothing out.

`create_task`'s `task` and `create_contact`'s `contact` gained a `key` too, which
means what the key of an event means. The tasks vtable gained the slot
`created_task_id` at its end and the contacts vtable `created_contact_id`. Both
take `list_id` and `key` and answer with the id of what was made under that key,
or `null` where there is none; answer with an error where you could not look.
Leave the slot empty if your provider keeps no key: Aperio then looks for a task
or a contact whose answer got lost among what your listing shows, by its
contents, and asks the user where it cannot tell.

The same `event` can also carry `resumes`: the id of the event an earlier try
under the same key made and did not finish. It matters only to a plugin that
writes an event in more than one request, such as a series whose deleted
occurrences it removes afterwards. [What a create with a key may leave
behind](/plugins/abi-reference/#a-creation-that-stops-halfway) says what to do
with it.

## v5 → v6

A failure is one JSON object instead of bare text. No slot moved; what changed
is the payload a failed call answers with, the `error` of a failed
`open_instance`, and the `read_error` of `move_event`'s answer, which was a
`code: text` string:

```json
{ "class": "not_found", "detail": "event e-1 is gone" }
```

`class` names the kind and is what the host reads; `detail` is the text the
user may see. The [ABI reference](/plugins/abi-reference/#when-a-call-fails)
lists the classes and their statuses.

So:

1. `"abi_version": 6` in your `plugin.json` (now 7, see above).
2. In Rust, rebuild against the current SDK: every error it writes for you is
   already the object. If you build an error response yourself,
   `plugin_sdk::error_response(status, text)` still works and writes the
   object of the kind the status names; `plugin_sdk::write_error_response`
   takes the object itself; a status no class has becomes `internal`, its
   number kept in the text. An `interactive_auth` handler now returns
   `Result<Vec<u8>, plugin_sdk::AuthFailure>`: a text converts into a refused
   sign-in, so `?` on your text errors keeps working, and
   `plugin_sdk::auth_error` names a phase's failure.
3. In C, write the object where you wrote the message, and send the status of
   the class you name. A `move_event` whose read back failed sends that
   failure's object as `read_error`.

A host would still read a 5's failures, as the text of the kind its status
names. Its `read_error` string, though, would fail the whole answer of a move
that landed, so 5 no longer loads.

Within revision 6 the object gained the members a failure says beyond its
kind (`refusal`, `busy`, `wait_ms` and the rest, see the
[ABI reference](/plugins/abi-reference/#when-a-call-fails)), and the host
stopped reading a busy answer or a refusal from `detail`; then a save that
stands in part (`step` and `cause` beside `leftover` `partly-saved`) and
the class `unreached`, and the host stopped reading a save that stands in
part from `detail` too. That changes what a
failure means, which needs a new revision once one has shipped (below);
revision 6 had not shipped yet, so it came within it. A plugin built from
revision 6 before the members still loads, but its busy answers and refusals
read as plain failures, a save that stands in part as a lost answer (a
recurring task checked off in part gets no completion record or next turn),
and a busy token endpoint during sign-in as a failed sign-in: rebuild
against the current SDK.

A task's `left_out[].cause`, the reason a created task stands without one of
its parts, became that object within revision 6 too, where it was
`{code, message}`. A plugin built before that still loads, but a cause in the
older shape reads as none, as if the provider had filed the part elsewhere.

Within revision 6 too, the object gained `loss` and `zone` beside the
refusals they belong to, where `detail` held them (`slot:2:1`,
`UTC not-on-server`). A plugin built before that still loads, but such a
refusal reads without them: no question before a save that would make the
provider drop occurrences of a series, and a zone the calendar cannot store
said without its name.

Within revision 6 too, a series written step by step that names a wait
gained `wait_busy`, the busy answer behind it. A plugin built before that
still loads; its wait holds only the kind of data of the call, as before.

## v4 → v5

Deletions and a rebuild. Revision 5 removed vtable slots the host never called:

- `authenticate` and `capabilities` from the calendar, tasks and contacts
  vtables. Your plugin signs in when the host opens an instance, and what it
  serves is the `capabilities` list in its `plugin.json`.
- `calendar_color` from the calendar vtable.
- `test_connection` from the videoconference vtable. The sync vtable keeps its
  own `test_connection`; the host calls that one before it makes a target
  active.

So:

1. `"abi_version": 5` in your `plugin.json` (now 7, see above).
2. Delete those slots from the vtables you fill in.
3. In Rust, delete your `impl Adapter for …` block — `CalendarFeature`,
   `TasksFeature` and `ContactsFeature` no longer build on an `Adapter` trait,
   and it is gone — and drop `calendar_color` and `VcAdapter::test_connection`
   from your impls. `AuthToken`, `Credentials` and `Capability` went with the
   trait, so remove them from your `cal_core` imports too.

Every slot after a removed one moved up, by one to three places, so a plugin
built for 4 would call the wrong method through most of its table. That is why
4 no longer loads, rather than loading with the old slots ignored.

From ABI 3 or older, build against the current header or SDK from scratch:
`"plugin_type": "adapter"`, a `capabilities` list naming every family you serve,
one `AdapterVtable` with a pointer per family, and `struct_size` on every
vtable. The [ABI reference](/plugins/abi-reference/) describes all of it.

## `struct_size`, and why appending is free

Every vtable carries a `struct_size` right after `vtable_version`, in the
alignment padding that is there on 64-bit targets anyway. Set it to `sizeof` the
struct you are filling in. In Rust the SDK does it for you; in C:

```c
static const AperioCalendarVtable CALENDAR_VTABLE = {
    .vtable_version = APERIO_PLUGIN_ABI_VERSION,
    .struct_size    = sizeof(AperioCalendarVtable),
    .list_calendars = my_list_calendars,
    /* … */
};
```

It is the field that stops the next revision from breaking you. Without it the
host cannot tell how long your vtable is: a struct built against a shorter
layout is indistinguishable from a longer one, and guessing means calling
whatever happened to follow it in memory. With it, the host copies your bytes
into a zeroed struct of its own. A slot you predate arrives as NULL and is
reported as unsupported, exactly like a slot you deliberately left out, and
your plugin keeps working against Aperio versions released after it.

The other direction is not on offer and cannot be: an Aperio older than your
`abi_version` still refuses your plugin outright, before it looks at a single
vtable. It has to — a version number alone cannot tell a revision it never
heard of apart from one that changed what an existing slot means. If your plugin
needs a newer Aperio, say so in `min_app_version`; the user then gets "update
Aperio" instead of an ABI error.

## The rules that decide whether the number moves

These are what the codebase actually follows. If you are extending Aperio rather
than writing a plugin, this is the checklist.

**Bump required:**

- Changing an existing slot's argument or return shape, once the current
  revision has shipped — the shape of a failure included, as v6 did. Where
  one side could no longer read the other's older shape, `ABI_VERSION_MIN`
  rises with it, as it did for v6 (a 5's `read_error` string would fail the
  answer of a move that landed) and for v7 (a 6 finds none of its arguments).
- Any change to a struct's C layout other than appending — reordering, resizing
  or removing a field. `ABI_VERSION_MIN` rises with it, because the older
  layout can no longer be read slot for slot.

**No bump:**

- **Appending a slot to an existing vtable**, including a family pointer on
  `AdapterVtable`. This used to be the headline reason for a bump: the host had
  no per-vtable length, so an older plugin would have been read past its end.
  `struct_size` ended that in v4 — an older plugin's missing slots read as
  absent, and it keeps loading.
- A new optional **named export**, looked up by symbol at load time and absent
  without consequence: `aperio_plugin_interactive_auth`,
  `aperio_plugin_discover`, `aperio_plugin_probe_host_key`,
  `aperio_plugin_strings`, `aperio_plugin_set_log`,
  `aperio_plugin_set_host_channel`. These are free functions with no instance
  handle; a host that predates one never looks it up, and a plugin that lacks one
  is simply asked to do less.
- Adding a `#[serde(default)]` field to a JSON payload, the error object
  included: a host ignores members it does not know. A field whose values
  come from a closed set must be decoded leniently: a host newer than the
  plugin will send values the plugin's build has never seen, and one unknown
  value must not fail the whole payload. `Event::keep_fields` is the model — a
  field name the plugin does not know is dropped, so that field is written as
  it always was.
- Adding an optional manifest block.

## Where the authoritative list lives

The `## History` doc comment on `ABI_VERSION` in
`crates/plugin-core/src/version.rs` lists every revision from v1 on; this page
covers the current one. If the two ever disagree, the Rust source is right and
this page is a bug worth reporting.
