//! A move to another calendar or list, as both hosts make it: the copy is
//! created at the target, then the original deleted at the source.

use cal_core::{OriginalDeletion, OriginalLeft};

/// The original of a move that `container` still holds, as deleting it failed with `err`
/// and nothing tries again. The move stands either way, and is never an error, which would
/// invite moving again and a second copy; the surfaces say what to do about the original
/// (decision 277; Toni, 2026-10-23).
pub fn original_left(container: &str, err: &cal_core::Error) -> OriginalLeft {
    OriginalLeft {
        container: container.to_string(),
        deletion: match err.is_provider_busy() {
            true => OriginalDeletion::Busy,
            false => OriginalDeletion::Failed,
        },
    }
}

/// The copy a task's move creates at the target list, when at least one side
/// is a provider (a local-to-local move is one `UPDATE` instead). It carries
/// everything the row the editor saved holds, the people it names included:
/// the editor empties them when the list changes and offers the new list's
/// members, so the ones that reach here were picked for the target. The same
/// holds for its section: every caller sends a section of the target, which
/// the editor, a drag onto a section heading or the move dialog chose, or
/// none.
///
/// It asks for the copy back once it stands ([`cal_core::NewTask::keep_what_landed`]):
/// a later request of the create that fails — the people, the section — no
/// longer stops the move. The original goes as on any move, and the row names
/// what the copy is without (Toni, 2026-12-16).
pub fn moved_task(task: &cal_core::Task) -> cal_core::NewTask {
    cal_core::NewTask::copy_of(task)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_original_that_stays_says_whether_its_provider_was_busy() {
        let busy = cal_core::Error::provider_busy(
            cal_core::BusyDetail::TooManyRequests,
            cal_core::BusyReach::Account,
        );
        let down = cal_core::Error::Network("down".into());
        for (err, deletion) in [
            (busy, OriginalDeletion::Busy),
            (down, OriginalDeletion::Failed),
        ] {
            let left = original_left("L1", &err);
            assert_eq!((left.container.as_str(), left.deletion), ("L1", deletion));
        }
    }

    /// Toni, 2026-12-16: a task moved from the local list to a Vikunja list,
    /// with people picked from the Vikunja list in the same save, arrived
    /// there without them. The copy the move creates names whom the saved
    /// row names, files it where the row says in the target, and asks for
    /// itself back once it stands.
    #[test]
    fn the_copy_a_move_creates_keeps_the_people_and_section_picked_for_it() {
        let ana = cal_core::TaskUser {
            id: "7".into(),
            name: "Ana".into(),
            email: Some("ana@example.org".into()),
        };
        let now = chrono::Utc::now();
        let task = cal_core::Task {
            left_out: Vec::new(),
            pending: None,
            was: None,
            original_left_in: None,
            assignees: vec![ana.clone()],
            id: "t-1".into(),
            list_id: "vikunja-list".into(),
            title: "Plan the trip".into(),
            description: Some("Book the train".into()),
            status: cal_core::TaskStatus::InProgress,
            priority: cal_core::TaskPriority::High,
            effort: cal_core::TaskEffort::Medium,
            scheduled_date: None,
            scheduled_time: None,
            scheduled_end_time: None,
            deadline_date: None,
            deadline_time: None,
            deadline_reminder_days: None,
            recurrence: None,
            resurface_date: None,
            moved_from: Default::default(),
            series_id: None,
            parent_id: Some("t-0".into()),
            section_id: Some("doing".into()),
            color_label: None,
            reminders: Vec::new(),
            sound: None,
            created_at: now,
            updated_at: now,
            completed_at: None,
            etag: None,
        };

        let copy = moved_task(&task);

        assert_eq!(copy.assignees, vec![ana]);
        assert_eq!(copy.title, "Plan the trip");
        assert_eq!(copy.status, cal_core::TaskStatus::InProgress);
        assert_eq!(copy.parent_id.as_deref(), Some("t-0"));
        assert_eq!(copy.section_id.as_deref(), Some("doing"));
        assert!(copy.keep_what_landed);
    }
}
