//! Who a task belongs to.
//!
//! One rule, used in three places that would otherwise each decide it: the
//! reminder scheduler (does this task ring for me?), the day-start ownership
//! filter (is it offered to me?), and the "Done — N by me, M by others" split.
//!
//! It lived twice — here in spirit and privately inside
//! `host_core::reminders`, plus a TypeScript copy in
//! `shared/taskAssignment.ts`. Private meant Rust could not even reuse its own
//! copy, so a second Rust caller would have written a third. The TypeScript
//! copy went when the day start moved into the core (`crate::day_start`, which
//! asks `mine_or_unassigned` over ids); `shared/contracts/taskOwnership.json`
//! still pins the rule, read by the reminder scheduler's test in
//! `host_core::reminders`.
//!
//! # Who holds it after a status change
//!
//! [`self_assign_on_status_change`]: take it when starting or finishing a task
//! nobody owns, step back when reopening one I hold. The request that changes
//! the status asks it (`host_core::task_status`, `host_core::task_edit`). A user
//! is its id, and the answer is positions (which of the given assignees stay) or
//! a state ("take me"), never a user row (DESIGN §4.5 a). Pinned by
//! `tests/fixtures/taskAssignment.json`, measured from the TypeScript this
//! replaced. How many people a list keeps on one task is the editor's question
//! (`crate::task_form`).

use crate::{TaskStatus, TaskUser};

/// Is this task mine to act on?
///
/// True when the account has no identity at all (`me` is `None` — the local
/// store and other personal-style adapters), when nobody is assigned, or when
/// I am one of the assignees. False ONLY when it is assigned to concrete OTHER
/// people and not to me.
///
/// The false case is the one that matters: in a shared Vikunja or Todoist list
/// a colleague's task must not ring on my phone, must not be offered in my
/// day-start review, and must not be counted among the things I finished. It is
/// still visible — this decides ownership, not visibility.
pub fn is_mine_or_unassigned(assignees: &[TaskUser], me: Option<&TaskUser>) -> bool {
    mine_or_unassigned(
        assignees.iter().map(|a| a.id.as_str()),
        me.map(|m| m.id.as_str()),
    )
}

/// [`is_mine_or_unassigned`] over ids — the form a door carries a user in.
pub(crate) fn mine_or_unassigned<'a>(
    assignees: impl IntoIterator<Item = &'a str>,
    me: Option<&str>,
) -> bool {
    let Some(me) = me else {
        return true;
    };
    let mut nobody = true;
    for assignee in assignees {
        if assignee == me {
            return true;
        }
        nobody = false;
    }
    nobody
}

/// Who holds the task afterwards: nothing changes, I take it, or these of
/// the given assignees stay (positions into the input, in order).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SelfAssignOutcome {
    Unchanged,
    AssignMe,
    Keep { positions: Vec<usize> },
}

/// The new holders of a task after it changes to `status`, in shared lists
/// where the adapter knows "me":
/// - into `in_progress` or `completed` on an UNASSIGNED task → I take it;
/// - into `open` while I am an assignee → the others stay, I step back;
/// - otherwise nothing changes.
///
/// Only with `enabled` and an identity. The step-back removes ONLY me — every
/// copy of me, should a provider list the same person twice — and keeps the
/// colleagues in their order; symmetric to the auto-assign, which acts only
/// on a task nobody owns. `cancelled` is neither taking nor stepping back.
pub fn self_assign_on_status_change(
    status: TaskStatus,
    assignee_ids: &[String],
    me: Option<&str>,
    enabled: bool,
) -> SelfAssignOutcome {
    if !enabled {
        return SelfAssignOutcome::Unchanged;
    }
    let Some(me) = me else {
        return SelfAssignOutcome::Unchanged;
    };
    let became_active = matches!(status, TaskStatus::InProgress | TaskStatus::Completed);
    if became_active && assignee_ids.is_empty() {
        return SelfAssignOutcome::AssignMe;
    }
    if status == TaskStatus::Open && assignee_ids.iter().any(|a| a == me) {
        return SelfAssignOutcome::Keep {
            positions: assignee_ids
                .iter()
                .enumerate()
                .filter(|(_, a)| a.as_str() != me)
                .map(|(i, _)| i)
                .collect(),
        };
    }
    SelfAssignOutcome::Unchanged
}

/// The contract with the TypeScript this replaced.
///
/// The fixture was written by running the TypeScript BEFORE the port, so the port is
/// measured against what was.
#[cfg(test)]
mod contract {
    use super::*;
    use serde_json::{json, Value};

    const CONTRACT: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/taskAssignment.json"
    ));

    fn doc() -> Value {
        serde_json::from_str(CONTRACT).expect("the contract parses")
    }

    fn ids(v: &Value) -> Vec<String> {
        v.as_array()
            .expect("an id list")
            .iter()
            .map(|s| s.as_str().expect("an id").to_string())
            .collect()
    }

    fn has_row(cases: &[Value], name: &str) {
        assert!(
            cases.iter().any(|c| c["name"] == name),
            "the contract lost `{name}`"
        );
    }

    #[test]
    fn every_self_assign_row_holds() {
        let doc = doc();
        let cases = doc["selfAssign"]
            .as_array()
            .expect("selfAssign is an array");
        for needed in [
            "an-unassigned-task-going-in-progress-becomes-mine",
            "a-task-a-colleague-holds-is-not-taken",
            "reopening-removes-only-me",
            "reopening-keeps-the-order-when-i-am-in-the-middle",
            "reopening-removes-every-copy-of-me",
            "cancelling-changes-nothing",
            "no-identity-changes-nothing",
        ] {
            has_row(cases, needed);
        }
        for case in cases {
            let i = &case["input"];
            let assignees = ids(&i["assignees"]);
            let me = i["me"].as_str();
            let status: TaskStatus =
                serde_json::from_value(i["nextStatus"].clone()).expect("a status");
            let got = match self_assign_on_status_change(
                status,
                &assignees,
                me,
                i["enabled"].as_bool().expect("a bool"),
            ) {
                SelfAssignOutcome::Unchanged => Value::Null,
                SelfAssignOutcome::AssignMe => json!([me.expect("assign-me needs an identity")]),
                SelfAssignOutcome::Keep { positions } => {
                    json!(positions.iter().map(|&p| &assignees[p]).collect::<Vec<_>>())
                }
            };
            assert_eq!(got, case["expect"], "{}: {}", case["name"], case["note"]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user(id: &str) -> TaskUser {
        TaskUser {
            id: id.to_string(),
            name: id.to_string(),
            email: None,
        }
    }

    #[test]
    fn a_personal_list_has_no_identity_so_everything_is_mine() {
        // The local store never reports a "me". Filtering there would silence
        // every reminder the user has.
        assert!(is_mine_or_unassigned(&[], None));
        assert!(is_mine_or_unassigned(&[user("someone")], None));
    }

    #[test]
    fn an_unassigned_task_in_a_shared_list_is_mine() {
        assert!(is_mine_or_unassigned(&[], Some(&user("me"))));
    }

    #[test]
    fn a_task_assigned_to_me_is_mine_even_alongside_others() {
        let me = user("me");
        assert!(is_mine_or_unassigned(
            &[user("colleague"), me.clone()],
            Some(&me)
        ));
    }

    #[test]
    fn a_colleagues_task_is_not_mine() {
        // The only false case, and the reason the rule exists.
        assert!(!is_mine_or_unassigned(
            &[user("colleague")],
            Some(&user("me"))
        ));
    }

    #[test]
    fn ownership_is_decided_by_id_not_by_name_or_mail() {
        // Providers hand back the same person with different display names per
        // endpoint; matching on anything but the id would drop a real
        // assignment.
        let me = TaskUser {
            id: "u1".into(),
            name: "Toni".into(),
            email: Some("a@example.org".into()),
        };
        let same_person_other_label = TaskUser {
            id: "u1".into(),
            name: "T. B.".into(),
            email: None,
        };
        assert!(is_mine_or_unassigned(&[same_person_other_label], Some(&me)));
    }
}
