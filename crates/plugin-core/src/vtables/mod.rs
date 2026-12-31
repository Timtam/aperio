//! Per-feature vtable structs (DESIGN.md §20.3).
//!
//! Each vtable is a `#[repr(C)]` struct of `Option<VtableMethodFn>`
//! pointers — one per method on the corresponding cal-core /
//! sync-core trait. The pointer is wrapped in [`Option`] for the
//! same reason the lifecycle `init` / `destroy` are: a plugin
//! that doesn't implement a method can leave the slot `None` and
//! the host's shim wrapper returns `cal_core::Error::Unsupported`
//! (or the sync equivalent) verbatim — exactly the same UX as the
//! existing default-Unsupported trait methods.
//!
//! Every method takes JSON-encoded arguments (a const-pointer + len
//! pair) and returns a [`super::PluginCallResult`]. See
//! [`super::ffi`] for the full ownership + threading rules.
//!
//! ## One outer vtable
//!
//! The single `AperioPlugin.vtable: *mut c_void` slot always points at an
//! [`AdapterVtable`] — one struct, one per-family pointer each, `null` for
//! every family the plugin does not serve. There is nothing to cast on:
//! whatever the plugin is for, the host reads the same shape.
//!
//! It used to depend on `plugin_type`: a calendar adapter pointed at a
//! three-pointer wrapper, a sync adapter at a bare `SyncVtable`, a
//! videoconference adapter at a bare `VcVtable`. That made the tag load-bearing
//! for memory safety — read the pointer as the wrong struct and the host calls
//! whatever `.rodata` follows — and it made "this provider does calendars AND
//! sync" unrepresentable, because a plugin only gets one vtable slot. Both
//! problems have the same fix, and it is this one.

use crate::ffi::PluginCallResult;

/// Method-pointer type used by every vtable slot. Takes the
/// opaque per-instance handle the host got from
/// [`crate::abi::AperioPlugin::open_instance`], followed by JSON
/// args (pointer + length; may be `(NULL, 0)` for void-arg
/// methods), and returns a [`PluginCallResult`].
///
/// `instance` is the handle the descriptor's `open_instance`
/// returned for this account. May be NULL for instance-less
/// plugins whose descriptor left `open_instance` itself at None.
///
/// The shim wrappers wrap each call in `tokio::task::spawn_blocking`
/// so a slow plugin can't stall the async runtime.
pub type VtableMethodFn = unsafe extern "C" fn(
    instance: *mut std::os::raw::c_void,
    args_ptr: *const u8,
    args_len: usize,
) -> PluginCallResult;

pub mod calendar;
pub mod contacts;
pub mod sync;
pub mod tasks;
pub mod vc;

/// The vtables as they are written, for `adapter-checks`: it reads the names of the slots and
/// compares them with what an adapter does.
#[doc(hidden)]
pub mod sources {
    pub const CALENDAR: &str = include_str!("calendar.rs");
    pub const TASKS: &str = include_str!("tasks.rs");
    pub const CONTACTS: &str = include_str!("contacts.rs");
    pub const SYNC: &str = include_str!("sync.rs");
    pub const VIDEOCONFERENCE: &str = include_str!("vc.rs");
}

pub use calendar::CalendarVtable;
pub use contacts::ContactsVtable;
pub use sync::SyncVtable;
pub use tasks::TasksVtable;
pub use vc::VcVtable;

/// The outer vtable every plugin points at — one provider, however many
/// surfaces.
///
/// One pointer per feature family, `null` for each family this plugin does not
/// serve. A calendar-only adapter fills `calendar` and leaves the other four
/// null; a sync backend fills `sync`; a provider that does both fills both, out
/// of ONE library, which is the whole point — a Google account is a calendar,
/// an address book, a task list, a file store to sync into and a meeting
/// service, and splitting that across four plugins means four OAuth
/// registrations and four sign-ins for one credential.
///
/// The manifest's `capabilities` array MUST match the non-null pointers here.
/// The host cross-checks at load time, so a mismatch surfaces as a plugin-author
/// error rather than a surface that silently answers `Unsupported`.
///
/// Several surfaces does NOT mean one instance serving them all: the host still
/// calls `open_instance` per role, because a calendar account and a sync target
/// are configured differently and neither is the other's business.
///
/// A family pointer may be APPENDED without an ABI bump. [`Self::struct_size`]
/// tells the host how far a plugin's own struct goes, so one built before the
/// append reads as null there — not offered, rather than locked out. Anything
/// else about the layout is frozen for a revision: reordering, resizing or
/// removing a field is a bump, because a length cannot describe those.
#[repr(C)]
pub struct AdapterVtable {
    /// Same value as [`crate::ABI_VERSION`], read before the rest of the layout
    /// is trusted. Detects a plugin built against a different revision of this
    /// struct before any pointer in it is followed.
    pub vtable_version: u32,
    /// Size of this struct as the plugin built it, in bytes.
    ///
    /// The field that makes appending a slot survivable. A host reads it,
    /// copies that many bytes into a zeroed struct of its own, and finds
    /// `None` in every slot the plugin did not have — instead of reading
    /// past the end of the plugin's struct and calling whatever followed.
    ///
    /// It sits where a lone `u32` would leave padding on every 64-bit
    /// target, so the slots start at offset 8 either way.
    pub struct_size: u32,
    /// Calendar surface. Null unless `capabilities` names `calendar`.
    pub calendar: *const CalendarVtable,
    /// Tasks surface. Null unless `capabilities` names `tasks`.
    pub tasks: *const TasksVtable,
    /// Contacts surface. Null unless `capabilities` names `contacts`.
    pub contacts: *const ContactsVtable,
    /// Sync backend. Null unless `capabilities` names `sync`.
    pub sync: *const SyncVtable,
    /// Videoconference surface. Null unless `capabilities` names
    /// `videoconference`.
    pub videoconference: *const VcVtable,
}

// SAFETY: every family pointer points at a `static` in the plugin's library data
// segment. They live for the lifetime of the loaded library and contain only
// fn-pointer fields (themselves into the library's code segment). Concurrent
// reads across threads are safe; we never write through these pointers.
unsafe impl Send for AdapterVtable {}
unsafe impl Sync for AdapterVtable {}

// SAFETY: `#[repr(C)]`, opens with `vtable_version` then `struct_size`, and
// holds nothing after them but family pointers — so an all-zero tail reads as
// null, which is what "this plugin does not serve that family" already means.
unsafe impl ForeignVtable for AdapterVtable {}

impl AdapterVtable {
    /// All-null. Plugin authors write one of these as a `static` and fill in
    /// only the families they serve:
    ///
    /// ```ignore
    /// pub static ADAPTER_VTABLE: AdapterVtable = AdapterVtable {
    ///     calendar: &CALENDAR_VTABLE,
    ///     ..AdapterVtable::empty()
    /// };
    /// ```
    pub const fn empty() -> Self {
        Self {
            vtable_version: crate::ABI_VERSION,
            struct_size: std::mem::size_of::<Self>() as u32,
            calendar: std::ptr::null(),
            tasks: std::ptr::null(),
            contacts: std::ptr::null(),
            sync: std::ptr::null(),
            videoconference: std::ptr::null(),
        }
    }
}

impl std::fmt::Debug for AdapterVtable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AdapterVtable")
            .field("vtable_version", &self.vtable_version)
            .field("calendar_present", &!self.calendar.is_null())
            .field("tasks_present", &!self.tasks.is_null())
            .field("contacts_present", &!self.contacts.is_null())
            .field("sync_present", &!self.sync.is_null())
            .field("videoconference_present", &!self.videoconference.is_null())
            .finish()
    }
}

/// Is this a vtable layout the host knows how to read?
///
/// `vtable_version` sits at offset 0 of every vtable in every revision, which
/// makes it the one field readable before the layout is known. Everything else
/// — including the `struct_size` beside it — is only trusted once this has said
/// yes, because a revision the host does not know is a revision whose second
/// field it cannot name either.
///
/// The accepted set is a range, `ABI_VERSION_MIN..=ABI_VERSION`, so that a
/// later revision which only appends can keep reading the one before it.
/// Today both ends are the same. Everything older stays out, and no length would
/// let it in: a removed slot moves every slot after it, and a payload that means
/// something else fails the call.
///
/// # Appending a slot
///
/// Append it. [`AdapterVtable::struct_size`] and its siblings make that free:
/// the host copies the bytes the plugin says it has into a zeroed struct of
/// its own, so a slot the plugin never had reads as `None` and is reported as
/// unsupported. See [`read_vtable`]. Removing, reordering or resizing a slot
/// is a new revision, and raises [`crate::ABI_VERSION_MIN`] with it.
pub fn vtable_layout_ok(vtable_version: u32) -> bool {
    (crate::ABI_VERSION_MIN..=crate::ABI_VERSION).contains(&vtable_version)
}

/// The two `u32`s every vtable starts with, in every revision: `vtable_version`
/// at offset 0, `struct_size` at offset 4. A plugin claiming to be smaller than
/// this is not describing a vtable at all.
pub(crate) const VTABLE_HEADER_SIZE: usize = 2 * std::mem::size_of::<u32>();

/// A `#[repr(C)]` vtable the host reads out of a plugin's library with
/// [`read_vtable`].
///
/// # Safety
///
/// An implementor must be `#[repr(C)]`, must begin with `u32 vtable_version`
/// then `u32 struct_size`, and must hold nothing after them but nullable
/// pointer-sized slots, so that an all-zero tail is a valid value meaning
/// "absent".
pub unsafe trait ForeignVtable: Sized {}

/// Why the host would not read a plugin's vtable.
///
/// Two causes, kept apart because they call for opposite fixes and the wrong
/// message sends an author to the wrong field. Zero is by far the likelier of
/// the two in practice: a C designated initializer that names its methods and
/// never mentions `struct_size` silently leaves it zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VtableReadError {
    /// `vtable_version` is outside `ABI_VERSION_MIN..=ABI_VERSION`.
    UnknownRevision(u32),
    /// `struct_size` is below the two-`u32` header every revision shares.
    SizeBelowHeader(u32),
}

impl std::fmt::Display for VtableReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownRevision(version) if crate::ABI_VERSION_MIN == crate::ABI_VERSION => write!(
                f,
                "vtable_version is {version}; this host reads only {}",
                crate::ABI_VERSION
            ),
            Self::UnknownRevision(version) => write!(
                f,
                "vtable_version is {version}; this host reads {} to {}",
                crate::ABI_VERSION_MIN,
                crate::ABI_VERSION
            ),
            Self::SizeBelowHeader(claimed) => write!(
                f,
                "vtable struct_size is {claimed}, below the {VTABLE_HEADER_SIZE}-byte header every vtable has; set it to sizeof the struct"
            ),
        }
    }
}

/// Copy a plugin's vtable into one of this host's, reading only the bytes the
/// plugin says it wrote.
///
/// # Why a copy
///
/// The obvious `&*(raw as *const T)` is undefined behaviour the moment the
/// plugin's struct is shorter than the host's — which is precisely the case
/// this exists to handle. A reference asserts the whole `T` is there. So the
/// host never makes one: it zeroes a `T` of its own, copies the prefix the
/// plugin actually provided, and reads that.
///
/// Zero is the right filler because it is what "absent" already looks like in
/// every field: `Option<VtableMethodFn>` is a null-niche option, so all-zero
/// bytes are `None`, and a family pointer on [`AdapterVtable`] is null. A slot
/// the plugin predates therefore arrives as "not implemented", which is a state
/// every caller already handles.
///
/// # How the length is decided
///
/// From the plugin's own `struct_size`, clamped to the host's own size. The
/// clamp bounds the WRITE: `struct_size` is a number a foreign library chose,
/// and a plugin that claims more than the host's struct holds — a lie, a
/// mismatched build, a half-written static — must not be able to run this off
/// the end of the host's own local. It is not a forward-compatibility path: a
/// plugin from a LATER revision never reaches here, because
/// [`vtable_layout_ok`] and the manifest gate both refuse anything above
/// [`crate::ABI_VERSION`]. That refusal is deliberate — see below.
///
/// # Only one direction, and only one is possible
///
/// This buys a NEW host reading an OLD plugin. The reverse — an old host
/// reading a plugin from a later revision — stays refused, and no length can
/// change that: a version number alone cannot tell "revision 6 appended a
/// method" (which a prefix read would survive) from "revision 6 changed what an
/// existing slot's argument means" (which it would not). A host that has never
/// heard of revision 6 cannot know which it is looking at. `min_app_version` in
/// the manifest is the lever for a plugin that needs a newer Aperio: it makes
/// the refusal say "update Aperio" instead of "wrong ABI".
///
/// # Safety
///
/// `raw` must be non-null, aligned for `T`, and point at a vtable a plugin
/// produced. The plugin vouches for its first 8 bytes (the two `u32` header
/// fields) by being loaded at all, and for the rest by its `struct_size`.
pub unsafe fn read_vtable<T: ForeignVtable>(raw: *const T) -> Result<T, VtableReadError> {
    let head = raw as *const u32;
    let version = unsafe { head.read() };
    if !vtable_layout_ok(version) {
        return Err(VtableReadError::UnknownRevision(version));
    }

    let host_size = std::mem::size_of::<T>();
    let claimed = unsafe { head.add(1).read() };
    // A plugin claiming less than the shared header is describing something
    // that is not a vtable. Refusing beats reading two fields out of it and
    // hoping.
    if (claimed as usize) < VTABLE_HEADER_SIZE {
        return Err(VtableReadError::SizeBelowHeader(claimed));
    }
    let readable = (claimed as usize).min(host_size);

    let mut local = std::mem::MaybeUninit::<T>::zeroed();
    // SAFETY: `readable` is at most `size_of::<T>()`, so the write stays inside
    // `local`; and it is at most what the plugin has, so the read stays inside
    // the plugin's struct. The two regions are distinct allocations, so they
    // cannot overlap.
    unsafe {
        std::ptr::copy_nonoverlapping(raw as *const u8, local.as_mut_ptr() as *mut u8, readable);
        Ok(local.assume_init())
    }
}

/// Every capability the manifest declares must have a non-null pointer behind
/// it in the vtable the plugin actually ships.
///
/// Run at load time so a plugin that promises more than it implements is
/// refused with its own name on the message. Without it the mismatch surfaces
/// much later and much worse: the account registers, the surface silently
/// isn't there, and the user sees an account with no task lists and nothing
/// anywhere saying why. That failure got easier to hit the moment one plugin
/// could declare five families instead of one.
///
/// The reverse — a pointer with no capability declared — is left alone. It
/// means the plugin implements something it does not offer, which costs the
/// user nothing and may be a surface being staged before its manifest entry.
///
/// Unknown (forward-compat) capabilities are skipped: this host has no slot to
/// look for, and a plugin built for a later Aperio is allowed to name one.
pub fn check_declared_surfaces(
    manifest: &crate::PluginManifest,
    vtable: *const std::os::raw::c_void,
) -> crate::PluginResult<()> {
    let declared: Vec<&crate::Capability> = manifest
        .capabilities
        .iter()
        .filter(|c| c.is_known())
        .collect();
    if declared.is_empty() {
        return Ok(());
    }
    if vtable.is_null() {
        return Err(crate::PluginError::Manifest(format!(
            "{} declares capabilities {:?} but ships no vtable",
            manifest.id,
            declared.iter().map(|c| c.as_str()).collect::<Vec<_>>()
        )));
    }
    // SAFETY: the ABI contract makes every plugin's vtable an `AdapterVtable`,
    // and `read_vtable` reads only as far as the plugin says it wrote.
    //
    // A reference would be wrong here for the same reason it is wrong in the
    // shims, and less obviously: while every accepted revision has the same
    // size, `&*ptr` happens to be sound. The first revision that appends a
    // family pointer makes it undefined behaviour for every plugin built before
    // it — which is the exact moment nobody would be looking at this function.
    let table = match unsafe { read_vtable(vtable as *const AdapterVtable) } {
        Ok(table) => table,
        // The error says which of the two refusals this was. Reporting only the
        // revision would name the one field that is right, and send an author
        // who forgot `struct_size` looking at a version this host accepts.
        Err(why) => {
            return Err(crate::PluginError::Manifest(format!(
                "{}'s vtable cannot be read: {why}",
                manifest.id
            )))
        }
    };
    let table = &table;
    for cap in declared {
        let present = match cap {
            crate::Capability::Calendar => !table.calendar.is_null(),
            crate::Capability::Tasks => !table.tasks.is_null(),
            crate::Capability::Contacts => !table.contacts.is_null(),
            crate::Capability::Sync => !table.sync.is_null(),
            crate::Capability::Videoconference => !table.videoconference.is_null(),
            crate::Capability::Unknown(_) => true,
        };
        if !present {
            return Err(crate::PluginError::Manifest(format!(
                "{} declares capability `{}` but its vtable slot is null",
                manifest.id,
                cap.as_str()
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_outer_vtable_is_all_null() {
        let v = AdapterVtable::empty();
        assert!(v.calendar.is_null());
        assert!(v.tasks.is_null());
        assert!(v.contacts.is_null());
        assert!(v.sync.is_null());
        assert!(v.videoconference.is_null());
        assert_eq!(v.vtable_version, crate::ABI_VERSION);
    }

    /// One library behind two families — the shape that was unrepresentable
    /// while each plugin type had its own outer struct.
    #[test]
    fn one_vtable_can_carry_a_data_family_and_a_sync_backend() {
        static CAL: CalendarVtable = CalendarVtable::empty();
        static SYNC: SyncVtable = SyncVtable::empty();
        let v = AdapterVtable {
            calendar: &CAL,
            sync: &SYNC,
            ..AdapterVtable::empty()
        };
        assert!(!v.calendar.is_null());
        assert!(!v.sync.is_null());
        assert!(v.tasks.is_null());
    }

    fn manifest_with(caps: Vec<crate::Capability>) -> crate::PluginManifest {
        crate::PluginManifest {
            id: "com.example.two-families".to_string(),
            name: "Two Families".to_string(),
            version: "0.1.0".to_string(),
            plugin_type: crate::PluginType::Adapter,
            capabilities: caps,
            abi_version: crate::ABI_VERSION,
            min_app_version: "0.1.0".to_string(),
            author: None,
            description: None,
            recurrence: Default::default(),
            reminders: Default::default(),
            tasks: Default::default(),
            account: None,
            adapter_kind: None,
            single_instance: false,
            min_call_gap_ms: 0,
            adopts_adapter_kinds: Vec::new(),
            kind_names: Default::default(),
            file_imports: Vec::new(),
            strings: Default::default(),
        }
    }

    #[test]
    fn a_promise_without_a_pointer_is_refused_by_name() {
        static CAL: CalendarVtable = CalendarVtable::empty();
        let table = AdapterVtable {
            calendar: &CAL,
            ..AdapterVtable::empty()
        };
        let ptr = &table as *const AdapterVtable as *const std::os::raw::c_void;

        // What it ships is what it declared.
        check_declared_surfaces(&manifest_with(vec![crate::Capability::Calendar]), ptr)
            .expect("calendar is there");

        // …and one it did not: the message has to carry both the plugin and
        // the missing family, because the user-visible symptom is an absence.
        let err = check_declared_surfaces(
            &manifest_with(vec![crate::Capability::Calendar, crate::Capability::Tasks]),
            ptr,
        )
        .expect_err("tasks is null");
        let msg = err.to_string();
        assert!(msg.contains("com.example.two-families"), "{msg}");
        assert!(msg.contains("tasks"), "{msg}");
    }

    #[test]
    fn a_pointer_without_a_promise_is_left_alone() {
        // The reverse mismatch costs the user nothing — the surface is simply
        // never asked for — so it is not an error.
        static CAL: CalendarVtable = CalendarVtable::empty();
        static SYNC: SyncVtable = SyncVtable::empty();
        let table = AdapterVtable {
            calendar: &CAL,
            sync: &SYNC,
            ..AdapterVtable::empty()
        };
        check_declared_surfaces(
            &manifest_with(vec![crate::Capability::Calendar]),
            &table as *const AdapterVtable as *const std::os::raw::c_void,
        )
        .expect("undeclared sync slot is not an error");
    }

    #[test]
    fn a_capability_from_a_future_aperio_is_skipped_not_refused() {
        static CAL: CalendarVtable = CalendarVtable::empty();
        let table = AdapterVtable {
            calendar: &CAL,
            ..AdapterVtable::empty()
        };
        check_declared_surfaces(
            &manifest_with(vec![
                crate::Capability::Calendar,
                crate::Capability::Unknown("holograms".into()),
            ]),
            &table as *const AdapterVtable as *const std::os::raw::c_void,
        )
        .expect("this host has no slot to look for, so it cannot judge");
    }

    #[test]
    fn the_layout_gate_accepts_the_revisions_this_host_can_read() {
        assert!(vtable_layout_ok(crate::ABI_VERSION));
        assert!(vtable_layout_ok(crate::ABI_VERSION_MIN));
        // Above the range is a layout that did not exist when this host was
        // built: the host cannot say where its slots are, or whether an
        // existing one changed meaning.
        assert!(!vtable_layout_ok(crate::ABI_VERSION + 1));

        // The floor is asserted as LITERALS, not as `ABI_VERSION_MIN - 1`.
        // Written relatively, both ends hold for any floor — including 1 — so
        // lowering the constant would let older vtables in while these
        // assertions stayed green. Revisions 1 and 2 predate `AdapterVtable`
        // entirely: what a v2 plugin puts behind its vtable pointer depends on a
        // `plugin_type` tag this host no longer reads. Revision 3 wrote no
        // `struct_size`, and revision 4 still carried the slots revision 5
        // removed, so every slot after them sits one to three places further
        // on. Revision 5 has this layout, but answers a moved event's failed
        // read back as a `code: text` string, which would fail the whole
        // answer of a move that landed.
        assert!(!vtable_layout_ok(0));
        assert!(!vtable_layout_ok(1));
        assert!(!vtable_layout_ok(2));
        assert!(!vtable_layout_ok(3));
        assert!(!vtable_layout_ok(4));
        assert!(!vtable_layout_ok(5));
    }

    /// A buffer shaped like a vtable a plugin wrote, 8-aligned, with a header
    /// this host may or may not know and `slots` fn-pointer-sized words after
    /// it — each byte non-zero, so anything read past what the header claims
    /// shows up as a bogus non-null pointer rather than as a tidy `None`.
    fn foreign_vtable(version: u32, struct_size: u32, slots: usize) -> Vec<u64> {
        let mut words = vec![0xAAAA_AAAA_AAAA_AAAAu64; 1 + slots];
        words[0] = (version as u64) | ((struct_size as u64) << 32);
        words
    }

    #[test]
    fn a_shorter_vtable_reads_as_absent_beyond_what_it_wrote() {
        // The case the whole arrangement is for: a plugin built before a slot
        // was appended. It says how far it goes, and everything past that is
        // the host's own zeroed memory — `None`, reported as unsupported.
        const HEADER: u32 = 8;
        let one_slot = HEADER + 8;
        let raw = foreign_vtable(crate::ABI_VERSION, one_slot, 8);
        let read = unsafe { read_vtable(raw.as_ptr() as *const VcVtable) }
            .expect("a current-revision plugin is readable");
        assert_eq!(read.struct_size, one_slot);
        assert!(
            read.create_meeting.is_some(),
            "the one slot it did write should survive",
        );
        assert!(
            read.get_meeting.is_none(),
            "a slot past the plugin's own length must read as absent, not as \
             whatever followed its struct",
        );
    }

    #[test]
    fn a_longer_vtable_is_read_only_as_far_as_this_host_understands() {
        // The other direction: an older host meeting a newer plugin. It takes
        // the prefix it has a description for and leaves the rest alone —
        // writing all of it would overrun the host's own struct.
        let host_size = std::mem::size_of::<VcVtable>() as u32;
        let raw = foreign_vtable(crate::ABI_VERSION, host_size + 4096, 64);
        let read = unsafe { read_vtable(raw.as_ptr() as *const VcVtable) }
            .expect("a longer plugin is still readable");
        assert!(read.create_meeting.is_some());
        assert_eq!(
            read.struct_size,
            host_size + 4096,
            "the plugin's own claim is carried through untouched; the clamp is \
             on how much was COPIED, not on what it said",
        );
    }

    #[test]
    fn a_vtable_claiming_less_than_the_shared_header_is_refused_by_size_not_by_revision() {
        // Two u32s is the one thing every revision has. Something claiming to
        // be smaller is not a vtable, and reading its header anyway would be
        // taking its word for the very thing in doubt.
        //
        // Zero is the case that will actually happen: a C designated
        // initializer that names its methods and never mentions `struct_size`.
        // The refusal has to say SIZE, because naming the revision would point
        // at the one field the author got right.
        for claimed in [0, 4, 7] {
            let raw = foreign_vtable(crate::ABI_VERSION, claimed, 8);
            let err = unsafe { read_vtable(raw.as_ptr() as *const VcVtable) }
                .expect_err("a sub-header size is refused");
            assert_eq!(err, VtableReadError::SizeBelowHeader(claimed));
            assert!(
                err.to_string().contains("struct_size"),
                "the message must name the field that is wrong, got: {err}",
            );
        }
    }

    #[test]
    fn a_revision_this_host_has_no_description_of_is_refused_by_revision() {
        // Literals at the bottom, so lowering `ABI_VERSION_MIN` cannot leave
        // this green; `ABI_VERSION + 1` at the top, because there is no literal
        // for a revision that does not exist yet.
        for version in [0, 1, 2, 3, 4, crate::ABI_VERSION + 1] {
            let raw = foreign_vtable(version, std::mem::size_of::<VcVtable>() as u32, 8);
            let err = match unsafe { read_vtable(raw.as_ptr() as *const VcVtable) } {
                Err(err) => err,
                Ok(_) => panic!("revision {version} should be refused"),
            };
            assert_eq!(err, VtableReadError::UnknownRevision(version));
        }
    }

    #[test]
    fn every_vtable_constructor_stamps_the_current_revision() {
        // The gate is only as good as the constructors: one that forgot to
        // stamp the field would lock its own plugin out.
        assert!(vtable_layout_ok(CalendarVtable::empty().vtable_version));
        assert!(vtable_layout_ok(TasksVtable::empty().vtable_version));
        assert!(vtable_layout_ok(ContactsVtable::empty().vtable_version));
        assert!(vtable_layout_ok(SyncVtable::empty().vtable_version));
        assert!(vtable_layout_ok(VcVtable::empty().vtable_version));
        assert!(vtable_layout_ok(AdapterVtable::empty().vtable_version));
    }

    /// ABI sync tripwire (64-bit).
    ///
    /// Each `#[repr(C)]` vtable is the two `u32`s `vtable_version` and
    /// `struct_size` plus N pointer-sized slots, so its size pins the slot
    /// count: `8 + N*8`. The C mirror `include/aperio_plugin_vtables.h` MUST
    /// list the same slots in the same order. If one of these assertions
    /// fails you added or removed an FFI slot — update the header to match
    /// (and the expected size here). This keeps the hand-maintained header
    /// from silently drifting from the Rust source of truth.
    #[cfg(target_pointer_width = "64")]
    #[test]
    fn vtable_sizes_match_c_header() {
        use std::mem::size_of;
        // 16 slots: list_calendars, get/create/update/delete_event,
        // get_free_busy, add_event_exdate, rename_calendar, get_events_delta,
        // RSVP (current_user_email, respond_to_event), get_series_rows,
        // move_event, record_guest_answer, respond_to_occurrence,
        // created_event_id.
        assert_eq!(size_of::<CalendarVtable>(), 8 + 16 * 8);
        // 21 slots: 10 task methods + assignee support (2:
        // list_task_list_members, current_user) + membership management
        // (5: list_task_list_shares, search_users, add/remove member,
        // set_member_right) — DESIGN §9.7 — + section CRUD (3:
        // create/update/delete_section) + created_task_id.
        assert_eq!(size_of::<TasksVtable>(), 8 + 21 * 8);
        // 14 slots.
        assert_eq!(size_of::<ContactsVtable>(), 8 + 14 * 8);
        // 10 slots.
        assert_eq!(size_of::<SyncVtable>(), 8 + 10 * 8);
        // 6 slots: create/get/delete_meeting, resolve_meeting, list_meetings,
        // update_meeting.
        assert_eq!(size_of::<VcVtable>(), 8 + 6 * 8);
        // One pointer per feature family: calendar, tasks, contacts, sync,
        // videoconference.
        assert_eq!(size_of::<AdapterVtable>(), 8 + 5 * 8);
    }
}
