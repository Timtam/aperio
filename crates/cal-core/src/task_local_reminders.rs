//! Reminders of one task that its list does not store, and Aperio keeps instead.
//!
//! What a list stores rides on the task ([`crate::ReminderCapabilities`]). The rest lives in
//! Aperio, travels between the user's own devices, and reaches nobody else on a shared list.
//! See migration `0079_task_local_reminders.sql`.

use serde::{Deserialize, Serialize};

use crate::Reminder;

/// The reminders of one task that only Aperio knows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskLocalReminders {
    pub list_id: String,
    /// The series of a task Aperio repeats by itself, so that the next turn rings as this one
    /// does. Else the id its provider gave the task, without a version.
    pub task_id: String,
    /// An empty list is a decision and no absence: the other devices lose against it.
    pub reminders: Vec<Reminder>,
    pub updated_at: String,
}

impl TaskLocalReminders {
    /// What names the row among the devices: the task, for it has no id of its own.
    pub fn sync_id(&self) -> String {
        format!("{} {}", self.list_id, self.task_id)
    }
}
