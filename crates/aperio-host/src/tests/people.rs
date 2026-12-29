use host_core::account_gate::AccountGates;

use super::*;

/// Where nobody is noted and the provider's named wait holds the account's
/// tasks, a view that asks who you are hears of the wait, and nothing is sent;
/// where you opened something, the provider is asked anyway. Who is noted is
/// the answer to both.
#[test]
fn who_you_are_at_a_held_account_is_asked_only_where_you_want_it() {
    let (_dir, host) = open_host();
    let account_id = with_tasks(&host, "Tasks");
    host.registry.note_task_list_route("list-x", &account_id);
    let wait = cal_core::Error::provider_busy_waiting(
        cal_core::BusyDetail::TooManyRequests,
        cal_core::BusyReach::Family,
        Some(std::time::Duration::from_secs(600)),
    );
    AccountGates::new(host.db.clone())
        .note(
            &account_id,
            Some(cal_core::account_gate::Family::Tasks),
            &wait,
        )
        .unwrap();
    let you = |opened: bool| {
        host.ask(
            "task_current_user",
            json!({ "list_id": "list-x", "opened": opened }),
        )
    };
    assert_eq!(you(false).unwrap_err().code, wait.code());
    assert_eq!(you(true).unwrap_err().code, "network");

    let me = cal_core::TaskUser {
        id: "7".into(),
        name: "Toni".into(),
        email: None,
    };
    host.cache.note_person(&account_id, Some(&me)).unwrap();
    for opened in [false, true] {
        assert_eq!(you(opened), Ok(json!(me)));
    }
}
