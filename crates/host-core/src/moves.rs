//! A move to another calendar or list, as both hosts make it: the copy is
//! created at the target, then the original deleted at the source.

/// Whether a move's source delete, after the copy at the target landed, left
/// the original standing for a reason the user must hear: the provider was
/// busy and turned the delete away (decision 277; Toni, 2026-10-23). The move
/// stands either way, and is never an error, which would invite moving again
/// and a second copy; the returned row names the container the original
/// stayed in (`original_left_in`), and the surfaces say to delete it. Any other
/// failure stays silent, as before: the caller logs it.
pub fn original_kept(delete: &cal_core::Result<()>) -> bool {
    matches!(delete, Err(err) if err.is_provider_busy())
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
    cal_core::NewTask {
        keep_what_landed: true,
        assignees: task.assignees.clone(),
        title: task.title.clone(),
        description: task.description.clone(),
        status: task.status,
        priority: task.priority,
        effort: task.effort,
        scheduled_date: task.scheduled_date,
        scheduled_time: task.scheduled_time,
        scheduled_end_time: task.scheduled_end_time,
        deadline_date: task.deadline_date,
        deadline_time: task.deadline_time,
        deadline_reminder_days: task.deadline_reminder_days,
        recurrence: task.recurrence.clone(),
        resurface_date: task.resurface_date,
        series_id: task.series_id.clone(),
        parent_id: task.parent_id.clone(),
        section_id: task.section_id.clone(),
        color_label: task.color_label.clone(),
        reminders: task.reminders.clone(),
        sound: task.sound.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_busy_provider_keeps_the_original_said() {
        let busy = cal_core::Error::provider_busy(
            cal_core::BusyDetail::TooManyRequests,
            cal_core::BusyReach::Account,
        );
        assert!(original_kept(&Err(busy)));
        assert!(!original_kept(&Ok(())));
        assert!(!original_kept(&Err(cal_core::Error::Network(
            "down".into()
        ))));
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
