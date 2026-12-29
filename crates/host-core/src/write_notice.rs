//! What a host does after a write besides the store, the sync log and the
//! cache. The desktop's reminder scheduler reads a written external container
//! again and scans at once; the phone's JavaScript schedules its own pass
//! after every write, so its notice does nothing.

/// Who hears of the writes of [`crate::task_write`], [`crate::event_save`],
/// [`crate::contact_save`] and [`crate::containers`].
pub trait WriteNotice: Send + Sync {
    /// An external task list was written, or may have been: its reminders
    /// are read again at the next scan, not when their cache runs out.
    fn external_list_written(&self, list_id: &str);
    /// [`Self::external_list_written`] for an external calendar.
    fn external_calendar_written(&self, calendar_id: &str);
    /// An external task list was deleted: its reminders go at the next scan, without
    /// a read of a list that is gone.
    fn external_list_removed(&self, list_id: &str);
    /// [`Self::external_list_removed`] for an external calendar.
    fn external_calendar_removed(&self, calendar_id: &str);
    /// A contact of the local store was written: a birthday, or the name it is
    /// announced with, may have changed. The next reminder scan runs now.
    fn contacts_changed(&self);
    /// The write of a task or an event reached the local store or the provider
    /// and is over, succeeded or not: the next reminder scan runs now. A write
    /// the local store refused, or one to a container no adapter serves,
    /// returns without it, as the desktop always did.
    fn changed(&self);
    /// Accounts came, went or were changed: what is known of their containers is
    /// read again, and a reminder of an account that is gone does not ring.
    fn accounts_changed(&self);
    /// What decides when something rings is another: settings came from another
    /// device, or an event got private reminders. What was planned is planned anew.
    fn reminders_changed(&self);
}

/// The notice of a host whose own scheduling follows every write by itself.
pub struct NoNotice;

impl WriteNotice for NoNotice {
    fn external_list_written(&self, _list_id: &str) {}
    fn external_calendar_written(&self, _calendar_id: &str) {}
    fn external_list_removed(&self, _list_id: &str) {}
    fn external_calendar_removed(&self, _calendar_id: &str) {}
    fn contacts_changed(&self) {}
    fn changed(&self) {}
    fn accounts_changed(&self) {}
    fn reminders_changed(&self) {}
}
