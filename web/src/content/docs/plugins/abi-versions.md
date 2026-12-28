---
title: "ABI versions"
description: "Which plugin-ABI revision Aperio loads, and the rules that decide when the number moves at all."
---

A plugin declares an `abi_version` in its `plugin.json`, and the host loads it if
that number is in the range the host supports.

**Current: ABI 7, and only ABI 7 loads.** The authoritative numbers are
`ABI_VERSION` and `ABI_VERSION_MIN` in `crates/plugin-core/src/version.rs`; if
your host refuses your plugin with an ABI mismatch, those are what it compared
against. Anything ABOVE the host's own is refused — a host cannot tell a revision
it has never seen from one that changed what an existing field means. Use
`min_app_version` when your plugin needs a newer Aperio, so the user is told to
update Aperio instead of shown an ABI error.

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
  revision has shipped — the shape of a failure included. Where one side could
  no longer read the other's older shape, `ABI_VERSION_MIN` rises with it.
- Any change to a struct's C layout other than appending — reordering, resizing
  or removing a field. `ABI_VERSION_MIN` rises with it, because the older
  layout can no longer be read slot for slot.

**No bump:**

- **Appending a slot to an existing vtable**, including a family pointer on
  `AdapterVtable`: an older plugin's missing slots read as absent, thanks to
  `struct_size`, and it keeps loading.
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
`crates/plugin-core/src/version.rs` lists every revision from v1 on. If the two ever disagree, the Rust source is right and
this page is a bug worth reporting.
