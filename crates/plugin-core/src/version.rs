//! ABI + semantic-version constants and helpers.
//!
//! The ABI version is a single integer that the plugin manifest +
//! the compiled plugin both stamp into their handshake. The semver
//! comparator below is tiny — we deliberately avoid the `semver`
//! crate dep because Aperio + its plugins only ever emit
//! `CARGO_PKG_VERSION`-shaped strings, and the comparison is a
//! straight tuple-compare on the first three numeric components.
//! Same reasoning as `sync_core::version` already in the codebase.
//!
//! Build metadata, pre-release tags, and other RFC corners aren't
//! relevant here: if a future Aperio wants them it'll switch to the
//! `semver` crate at that point. Until then this is a 30-line
//! standalone parser.

use crate::error::{PluginError, PluginResult};

/// ABI version Aperio currently speaks. Mirrors
/// `APERIO_PLUGIN_ABI_VERSION` in `aperio_plugin.h`. A plugin whose
/// `abi_version` is outside [`ABI_VERSION_MIN`]`..=`[`ABI_VERSION`] is refused
/// at load time (see [`crate::PluginError::AbiMismatch`]); older revisions
/// inside that range load, anything newer does not.
///
/// Bump rules: any breaking change to the C-ABI surface (struct
/// layout, vtable contracts) increments this by 1 and ships with
/// release notes.
///
/// ## History
///
/// - **v1** — initial. One process-singleton instance per loaded
///   library; lifecycle was `init(config_json) -> int` +
///   `destroy()` on the descriptor.
/// - **v2** — instance handles. The descriptor's `init`/`destroy`
///   were dropped in favour of `open_instance(config_json) ->
///   OpenInstanceResult` + `close_instance(handle)`; every
///   vtable method takes the opaque handle as its first argument.
///   The change unblocks DESIGN.md §6.4 (multiple accounts per
///   adapter type) — a single loaded library can now back N
///   independent adapter instances.
/// - **v3** — one outer vtable and videoconference reach.
///   [`crate::vtables::AdapterVtable`] carries one pointer per feature
///   family (calendar, tasks, contacts, sync, videoconference) and null
///   for the rest, replacing the cast that depended on `plugin_type`. The
///   four per-surface `plugin_type` tags collapsed into `"adapter"`; what
///   a plugin does is its `capabilities` list, cross-checked against the
///   non-null pointers at load time
///   ([`crate::vtables::check_declared_surfaces`]). `VcVtable` gained
///   `resolve_meeting` and `list_meetings`, and `delete_meeting` now takes
///   `{id, notify_attendees}`. `vtable_version` is READ before the rest of a
///   vtable is trusted ([`crate::vtables::vtable_layout_ok`]).
/// - **v4** — every vtable gained `struct_size`, in the four bytes of
///   padding that already followed `vtable_version` on every 64-bit target.
///   With a length the host copies the plugin's own bytes into a zeroed
///   struct of its own and finds `None` in whatever the plugin did not
///   have, so appending a slot stops being an ABI break. ONE direction
///   only: a newer host reads an older plugin, never the reverse, because
///   a version number cannot tell "appended a method" from "changed what
///   an existing slot means". [`check_min_app_version`] is the lever for a
///   plugin that needs a newer Aperio.
/// - **v5** — slots nobody called are gone. `authenticate` and
///   `capabilities` left the calendar, tasks and contacts vtables,
///   `calendar_color` left the calendar vtable, and `test_connection` left
///   `VcVtable`. The host never called any of them: a plugin signs in when
///   its instance opens, and its capabilities are the manifest's. Removing
///   a slot moves every slot after it, so this one could not be an append,
///   and [`ABI_VERSION_MIN`] rose with it.
/// - **v6** — a failed call answers with one error object. Its payload, and
///   the error buffer of a failed `open_instance`, is the JSON object
///   `{"class": "not_found", "detail": "…"}` (`cal_core::WriteError`) instead
///   of bare text: the class is what the host reads, and the status names the
///   same kind ([`crate::ffi::status_of`]). Members a host does not know are
///   ignored, so a later revision can add one without moving this number as
///   long as an older host loses nothing by skipping it; one that changes
///   what a failure means moves it. Before 6 shipped, the object gained the
///   members a failure says beyond its kind (`refusal`, `busy`, `wait_ms`
///   and the rest), and the host stopped reading a busy answer or a refusal
///   from `detail`; then a save that stands in part (`step`, `cause`) and
///   the class `unreached` (status `NETWORK`), and the host stopped reading a
///   save that stands in part from `detail` too. A plugin built from 6
///   before them still loads, but those read as plain failures, a save that
///   stands in part as a lost answer (to the surfaces too, which read the
///   object since stage 2-3d; a recurring task checked off in part gets no
///   completion record or next turn), and a busy sign-in as a failed one.
///   One success changed with it: `move_event`'s `read_error`
///   (`cal_core::MovedEvent`) is that object too, where it was a
///   `code: text` string. No slot moved, and a 5's failures still read, as
///   the text of the kind their status names; but a 5's `read_error`
///   string would fail the whole answer of a move that landed, so
///   [`ABI_VERSION_MIN`] rose with it. Within 6, a task's
///   `left_out[].cause` (`cal_core::LeftOut`) became that object too
///   (stage 2-3d), where it was `{code, message}`: a plugin built from 6
///   before it still loads, but a cause in the older shape reads as none,
///   as if the provider had filed the part elsewhere. Within 6 too, the
///   object gained `loss` and `zone` beside the refusals they belong to
///   (stage 2-3f), where `detail` held them (`slot:2:1`, `UTC
///   not-on-server`): a plugin built from 6 before them still loads, but
///   such a refusal reads without them — no question before a rewrite that
///   would lose occurrences, a zone said without its name. Within 6 too, a
///   step run's outcome that names a wait gained `wait_busy`, the busy
///   answer behind it (stage 1b-1b-3b): a plugin built before it still
///   loads, and its wait holds only the kind of data of the call.
/// - **v7** — a call that changes or deletes one event or contact without
///   sending the whole of it names its calendar or address book too. Where
///   `delete_event`, `add_event_exdate`, `respond_to_event` and
///   `respond_to_occurrence` took an `event_id` or `series_id`, and
///   `set_contact_photo` a `contact_id`, they take `event`, `series` or
///   `contact`: the object `{"id": "…", "container_id": "…"}`
///   (`cal_core::ItemRef`), which `delete_contact` and `delete_contact_photo`
///   take in place of a bare id. A plugin looks for it there and nowhere else.
///   `delete_event` and `delete_contact` may name the `version` the user saw as
///   well: a plugin that holds another by now deletes nothing and answers
///   `Conflict`, as for the `etag` of what `update_event` and `update_contact`
///   get.
///   No slot moved, but a 6 finds none of its arguments, so
///   [`ABI_VERSION_MIN`] rose with it.
///
///   Within 7, `create_event`'s event gained `key`, the name of that one
///   creation, and the calendar vtable the slot `created_event_id`, which
///   finds an event by it (stage 7-4). A plugin built from 7 before them
///   still loads: it creates as before, and an event whose answer got lost
///   is not looked for by its key. The event gained `resumes` with it (stage
///   9-1): the event an earlier try under that key made and did not finish.
///   The contacts vtable gained the slot `whole_contact` (stage 8-19): of a
///   plugin without it a contact is moved as its book was last read.
///   `create_task`'s task and `create_contact`'s contact gained `key` as well,
///   and the vtables of both the slot that finds one by it, `created_task_id`
///   and `created_contact_id` (stage 10-7): of a plugin without them, one whose
///   answer got lost is looked for among what its list or book shows.
///
///   Named exports (`aperio_plugin_set_host_channel`,
///   `aperio_plugin_strings`) never move this number: the host looks them
///   up by symbol and asks a plugin that lacks one to do less.
///
/// `web/src/content/docs/plugins/abi-versions.md` is the plugin-facing page
/// for the current revision. THIS list is the authoritative copy; if the two
/// disagree, the page is the bug.
pub const ABI_VERSION: u32 = 7;

/// The oldest revision this host will load.
///
/// Not a promise to support every past revision forever: it is the range over
/// which the host knows each layout well enough to read it safely. A later
/// revision that only APPENDS keeps it where it is; one that removes,
/// reorders or resizes a slot, or changes what a payload means, raises it to
/// itself, as revisions 5, 6 and 7 did.
pub const ABI_VERSION_MIN: u32 = 7;

/// Three-component semantic version. Only the (major, minor, patch)
/// tuple is preserved — pre-release / build metadata gets dropped
/// at parse time because Aperio never produces them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
}

impl Version {
    /// Parse `"1.2.3"` (extra `-pre+meta` suffixes are tolerated +
    /// stripped). Returns [`PluginError::Semver`] on anything that
    /// doesn't have at least one numeric component.
    pub fn parse(input: &str) -> PluginResult<Self> {
        let core = input.split(['-', '+']).next().unwrap_or(input);
        let mut parts = core.split('.');
        // .next().unwrap_or — empty string yields "" which then
        // fails the u64 parse below with a clear error.
        let major = parts
            .next()
            .unwrap_or_default()
            .parse::<u64>()
            .map_err(|e| PluginError::Semver {
                value: input.to_string(),
                reason: format!("major: {e}"),
            })?;
        let minor =
            parts
                .next()
                .unwrap_or("0")
                .parse::<u64>()
                .map_err(|e| PluginError::Semver {
                    value: input.to_string(),
                    reason: format!("minor: {e}"),
                })?;
        let patch =
            parts
                .next()
                .unwrap_or("0")
                .parse::<u64>()
                .map_err(|e| PluginError::Semver {
                    value: input.to_string(),
                    reason: format!("patch: {e}"),
                })?;
        Ok(Self {
            major,
            minor,
            patch,
        })
    }

    /// Render back to `"major.minor.patch"`. Round-trips with
    /// [`Version::parse`] for any input that didn't carry a
    /// pre-release / build-metadata suffix.
    pub fn to_string_basic(&self) -> String {
        format!("{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// Check whether `app_version` (the running Aperio) satisfies the
/// plugin manifest's `min_app_version`. The host calls this at load
/// time and refuses the plugin with [`PluginError::AppTooOld`] when
/// the running build is older — same UX shape as the sync engine's
/// schema-too-old gate (the user updates the app, the plugin file
/// stays on disk untouched).
pub fn check_min_app_version(min_app_version: &str, app_version: &str) -> PluginResult<()> {
    let required = Version::parse(min_app_version)?;
    let running = Version::parse(app_version)?;
    if running >= required {
        Ok(())
    } else {
        Err(PluginError::AppTooOld {
            required: required.to_string_basic(),
            running: running.to_string_basic(),
        })
    }
}

/// Check that the manifest's ABI version is one this host can read:
/// `ABI_VERSION_MIN..=ABI_VERSION`, currently just 6.
///
/// A RANGE, not equality, so that a later revision which only appends a slot
/// can keep loading the plugins built before it.
///
/// The range is a statement about safety, not politeness. Its floor is the
/// oldest revision whose layout matches this host's slot for slot; dropping it
/// lower would admit revision 4, whose slots after a removed one sit one to
/// three places further on, and older ones whose vtable shape this host no
/// longer describes at all. Its ceiling is this host's own revision, and it
/// does not move: a host cannot tell a later revision that
/// merely appended a slot from one that changed what an existing slot means, so
/// it must refuse both. [`check_min_app_version`] is the lever for a plugin
/// that needs a newer Aperio — the user is told to update the app rather than
/// shown an ABI number.
pub fn check_abi_version(manifest_abi: u32) -> PluginResult<()> {
    if (ABI_VERSION_MIN..=ABI_VERSION).contains(&manifest_abi) {
        Ok(())
    } else {
        Err(PluginError::AbiMismatch {
            host: ABI_VERSION,
            plugin: manifest_abi,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_basic_triple() {
        let v = Version::parse("1.2.3").expect("parses");
        assert_eq!(v.major, 1);
        assert_eq!(v.minor, 2);
        assert_eq!(v.patch, 3);
    }

    #[test]
    fn parse_strips_prerelease_and_metadata() {
        let v = Version::parse("0.1.0-alpha+build").expect("parses");
        assert_eq!(
            v,
            Version {
                major: 0,
                minor: 1,
                patch: 0
            }
        );
    }

    #[test]
    fn parse_fills_missing_components_with_zero() {
        let v = Version::parse("2").expect("parses");
        assert_eq!(
            v,
            Version {
                major: 2,
                minor: 0,
                patch: 0
            }
        );
    }

    #[test]
    fn parse_rejects_garbage() {
        let err = Version::parse("not-a-version").unwrap_err();
        match err {
            PluginError::Semver { .. } => {}
            other => panic!("expected Semver, got {other:?}"),
        }
    }

    #[test]
    fn version_ordering_is_tuple_compare() {
        assert!(Version::parse("1.2.3").unwrap() < Version::parse("1.2.4").unwrap());
        assert!(Version::parse("1.10.0").unwrap() > Version::parse("1.9.99").unwrap());
        assert!(Version::parse("2.0.0").unwrap() > Version::parse("1.99.99").unwrap());
    }

    #[test]
    fn min_app_version_ok_when_running_equal() {
        check_min_app_version("0.1.0", "0.1.0").expect("equal is ok");
    }

    #[test]
    fn min_app_version_ok_when_running_newer() {
        check_min_app_version("0.1.0", "1.2.3").expect("newer is ok");
    }

    #[test]
    fn min_app_version_rejects_older_running() {
        let err = check_min_app_version("1.0.0", "0.9.9").unwrap_err();
        match err {
            PluginError::AppTooOld { required, running } => {
                assert_eq!(required, "1.0.0");
                assert_eq!(running, "0.9.9");
            }
            other => panic!("expected AppTooOld, got {other:?}"),
        }
    }

    #[test]
    fn abi_check_accepts_current_version() {
        check_abi_version(ABI_VERSION).expect("matches");
    }

    #[test]
    fn abi_check_refuses_the_revisions_before_the_error_object() {
        // Literals, not `ABI_VERSION_MIN - 1`: revision 4 still carried the
        // slots revision 5 removed, so reading one as a 5 calls the wrong
        // method through every slot after the first removed one; revision 5
        // answers a moved event's failed read back as a `code: text` string,
        // which would fail the whole answer of a move that landed (its
        // failures alone a 6 would still read, as the text of their status).
        for older in [1, 2, 3, 4, 5] {
            assert!(
                check_abi_version(older).is_err(),
                "revision {older} must be refused"
            );
        }
    }

    #[test]
    fn abi_check_rejects_mismatched_version() {
        let err = check_abi_version(ABI_VERSION + 1).unwrap_err();
        match err {
            PluginError::AbiMismatch { host, plugin } => {
                assert_eq!(host, ABI_VERSION);
                assert_eq!(plugin, ABI_VERSION + 1);
            }
            other => panic!("expected AbiMismatch, got {other:?}"),
        }
    }
}
