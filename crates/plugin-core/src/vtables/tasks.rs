//! `TasksVtable` — mirrors `cal_core::TasksFeature`.
//!
//! Same FFI shape as [`super::calendar::CalendarVtable`]: every
//! slot is an `Option<CalendarMethodFn>`-style fn pointer that
//! takes JSON-encoded args + returns a [`PluginCallResult`](crate::PluginCallResult). The
//! method-fn type itself is reused under a more generic alias
//! ([`super::VtableMethodFn`]) so future vtables don't have to
//! re-declare the same signature.
//!
//! See `crates/cal-core/src/adapter.rs::TasksFeature` for the
//! source-of-truth trait the JSON payloads mirror.

use super::VtableMethodFn;

/// Vtable for plugins that declare `Capability::Tasks` in their
/// manifest. Multi-capability plugins ship one of these alongside
/// a [`super::calendar::CalendarVtable`] / [`super::contacts::ContactsVtable`].
///
/// Layout MUST stay binary-compatible across plugin-core 0.x
/// patch versions.
#[repr(C)]
#[derive(Debug)]
pub struct TasksVtable {
    pub vtable_version: u32,
    /// Size of this struct as the plugin built it, in bytes.
    ///
    /// The field that makes appending a slot survivable. A host reads it,
    /// copies that many bytes into a zeroed struct of its own, and finds
    /// `None` in every slot the plugin did not have — instead of reading
    /// past the end of the plugin's struct and calling whatever followed.
    ///
    /// Only meaningful when [`Self::vtable_version`] is at least
    /// [`crate::ABI_VERSION_STRUCT_SIZE`]. Before that revision these four
    /// bytes were padding, and padding is indeterminate: a garbage value
    /// there that happened to exceed the host's size would reintroduce the
    /// exact hazard this closes.
    ///
    /// It occupies padding that was already there on every 64-bit target,
    /// so no slot moved and no vtable grew when it was added.
    pub struct_size: u32,

    // ── Base Adapter methods ────────────────────────────────────
    /// `authenticate(Credentials) -> AuthToken`. Same semantics
    /// as the CalendarVtable slot — MAY be `None`.
    pub authenticate: Option<VtableMethodFn>,
    /// `capabilities() -> Vec<Capability>`. MAY be `None`;
    /// manifest is the fallback source.
    pub capabilities: Option<VtableMethodFn>,

    // ── Tasks trait methods ────────────────────────────────────
    pub list_task_lists: Option<VtableMethodFn>,
    pub get_tasks: Option<VtableMethodFn>,
    pub create_task: Option<VtableMethodFn>,
    pub update_task: Option<VtableMethodFn>,
    pub delete_task: Option<VtableMethodFn>,
    /// `rename_task_list(list_id, new_name)`. Default-`Unsupported`
    /// on read-only adapters; leave `None` to inherit that
    /// behaviour at the shim level.
    pub rename_task_list: Option<VtableMethodFn>,
    /// `list_sections(list_id) -> Vec<Section>`. `None` ⇒ the shim
    /// inherits the trait default (no sections). Backends with
    /// buckets/sections (Vikunja, Todoist) fill it.
    ///
    /// NOTE: these three slots were appended after the initial 0.x
    /// shape. Appending `Option<fn>` slots at the end keeps every
    /// *bundled* plugin binary-compatible (host + plugins are built
    /// together against the same struct). A future third-party plugin
    /// ABI freeze should bump `ABI_VERSION` to make the load-time
    /// check reject mismatched layouts.
    pub list_sections: Option<VtableMethodFn>,
    /// `create_task_list(name, parent_id) -> TaskList`.
    pub create_task_list: Option<VtableMethodFn>,
    /// `delete_task_list(list_id)`.
    pub delete_task_list: Option<VtableMethodFn>,
    /// `get_tasks_delta(list_id, since_token) -> ChangeSet<Task>`
    /// (CACHE-4). `None` ⇒ the shim inherits the trait default
    /// (`Unsupported`) and the host falls back to a full `get_tasks`.
    pub get_tasks_delta: Option<VtableMethodFn>,
    /// `list_task_list_members(list_id) -> Vec<TaskUser>` — the
    /// assignee pool of a list (DESIGN §9.7). `None` ⇒ the shim
    /// inherits the trait default (empty: no one to assign to).
    /// Appended at the end to keep bundled plugins binary-compatible.
    pub list_task_list_members: Option<VtableMethodFn>,
    /// `current_user() -> Option<TaskUser>` — the connected account's
    /// own identity ("me"). `None` ⇒ the shim inherits the default
    /// (`None`).
    pub current_user: Option<VtableMethodFn>,
    /// `list_task_list_shares(list_id) -> Vec<TaskListShare>` — the
    /// editable membership of a list (DESIGN §9.7). `None` ⇒ empty.
    pub list_task_list_shares: Option<VtableMethodFn>,
    /// `search_users(query) -> Vec<TaskUser>` — directory search for
    /// members to add. `None` ⇒ empty.
    pub search_users: Option<VtableMethodFn>,
    /// `add_task_list_member(list_id, member_ref, right)`. `None` ⇒
    /// Unsupported.
    pub add_task_list_member: Option<VtableMethodFn>,
    /// `remove_task_list_member(list_id, member_ref)`. `None` ⇒
    /// Unsupported.
    pub remove_task_list_member: Option<VtableMethodFn>,
    /// `set_task_list_member_right(list_id, member_ref, right)`. `None`
    /// ⇒ Unsupported.
    pub set_task_list_member_right: Option<VtableMethodFn>,
    /// `create_section(list_id, name) -> Section`. `None` ⇒ Unsupported.
    /// Appended at the end to keep bundled plugins binary-compatible (see
    /// the `list_sections` note above).
    pub create_section: Option<VtableMethodFn>,
    /// `update_section(list_id, section_id, new_name) -> Section`. `None`
    /// ⇒ Unsupported.
    pub update_section: Option<VtableMethodFn>,
    /// `delete_section(list_id, section_id)`. `None` ⇒ Unsupported.
    pub delete_section: Option<VtableMethodFn>,
}

// SAFETY: `#[repr(C)]`, opens with `vtable_version` then `struct_size`, and
// holds nothing after them but `Option<VtableMethodFn>` slots — so an all-zero
// tail reads as `None`, which is what "the plugin does not implement this"
// already means everywhere else. The revision-3 size is the one below.
unsafe impl crate::vtables::ForeignVtable for TasksVtable {
    // Revision 3 shipped 22 slots behind the leading `u32`, and the four
    // bytes that are now `struct_size` were padding it already had: 184
    // bytes. A literal, not `size_of::<Self>()` — see `read_vtable`. It stays
    // 184 when a slot is appended, because appending does not change a
    // struct that already shipped.
    const REVISION_3_SIZE: usize = 184;
}

// The invariant `read_vtable` relies on to stay in bounds. Appending a slot
// keeps it true; shrinking the struct, or mistyping the size above, does not.
const _: () = assert!(
    <TasksVtable as crate::vtables::ForeignVtable>::REVISION_3_SIZE
        <= std::mem::size_of::<TasksVtable>()
);

impl TasksVtable {
    pub const fn empty() -> Self {
        Self {
            vtable_version: crate::ABI_VERSION,
            struct_size: std::mem::size_of::<Self>() as u32,
            authenticate: None,
            capabilities: None,
            list_task_lists: None,
            get_tasks: None,
            create_task: None,
            update_task: None,
            delete_task: None,
            rename_task_list: None,
            list_sections: None,
            create_task_list: None,
            delete_task_list: None,
            get_tasks_delta: None,
            list_task_list_members: None,
            current_user: None,
            list_task_list_shares: None,
            search_users: None,
            add_task_list_member: None,
            remove_task_list_member: None,
            set_task_list_member_right: None,
            create_section: None,
            update_section: None,
            delete_section: None,
        }
    }

    /// Same load-time sanity check as CalendarVtable: a plugin
    /// that doesn't fill `list_task_lists` can't service the
    /// `Capability::Tasks` it declared.
    pub fn has_minimum_surface(&self) -> bool {
        self.list_task_lists.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_vtable_has_no_methods() {
        let v = TasksVtable::empty();
        assert!(v.authenticate.is_none());
        assert!(v.list_task_lists.is_none());
        assert!(v.get_tasks.is_none());
        assert!(v.get_tasks_delta.is_none());
        assert!(v.create_section.is_none());
        assert!(v.update_section.is_none());
        assert!(v.delete_section.is_none());
        assert!(!v.has_minimum_surface());
        assert_eq!(v.vtable_version, crate::ABI_VERSION);
    }
}
