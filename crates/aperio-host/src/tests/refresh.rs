use super::*;

/// A change its provider turned away, of which nobody was told yet.
fn turned_away(host: &Opened, id: &str, account: &str) {
    let refused = "INSERT INTO write_operations
        (id, account_id, kind, state, list_id, item_id, title, version, base_json,
         fields_json, queued, announced, created_at_ms, changed_at_ms)
        VALUES (?1, ?2, 'edit_task', 'refused', 'l', 't', 'T', 1, '{}', '[]', 1, 0, 0, 0)";
    let kept = host.db.with_conn(|c| c.execute(refused, [id, account]));
    assert_eq!(kept.unwrap(), 1);
}

/// With nothing to send, an app that was just left does not wait.
#[test]
fn what_is_left_of_the_pending_changes_is_said_at_once() {
    let (_dir, host) = open_host();
    let nothing = json!({
        "waiting": [], "questions": [], "failed": [], "signIn": [], "goesNow": false
    });
    let began = Instant::now();
    let sent = host.ask("send_pending_within", json!({ "within_ms": 60_000 }));
    assert_eq!(sent, Ok(nothing));
    assert!(began.elapsed() < Duration::from_secs(30));
    turned_away(&host, "op", "acc");
    let left = host.ask("pending_left", json!({})).unwrap();
    assert_eq!(left["failed"], json!(["op"]));
}

/// What had not arrived at an account that goes is given up, so the list of
/// the pending changes is another one then: here and through sync.
#[test]
fn the_pending_changes_are_told_when_an_account_goes() {
    let (_dir, host) = open_host();
    let told = || host.told("pending_changes").len();
    for here in [true, false] {
        let account_id = with_tasks(&host, "Tasks");
        // Its first read has what waits there go along.
        assert!(read_through(&host, &[&account_id]));
        assert_eq!(told(), 0);
        turned_away(&host, &account_id, &account_id);
        // Told of before.
        host.ask("pending_news", json!({})).unwrap();
        told();
        if here {
            host.ask("delete_account", json!({ "id": account_id }))
                .unwrap();
        } else {
            AccountsRepo::new(&host.db.shared())
                .delete(&account_id)
                .unwrap();
            host.register_synced_accounts();
        }
        assert_eq!(told(), 1);
        host.ask("pending_news", json!({})).unwrap();
        host.register_synced_accounts();
        assert_eq!(told(), 0, "nothing else went");
    }
}

/// The accounts named are refreshed as one you asked for, the others as in any
/// round: a provider out of reach is said after that one round only where its
/// account was named (decision 271).
#[test]
fn refreshing_several_accounts_says_at_once_what_failed_there() {
    let (_dir, host) = open_host();
    host.ask("refresh_accounts_cache", json!({ "account_ids": [] }))
        .unwrap();
    let named = [with_tasks(&host, "First"), with_tasks(&host, "Second")];
    let other = with_tasks(&host, "Other");
    let all = [&named[0], &named[1], &other];
    // Each was read when it was added, as one asked for. From here on, a
    // failure is the first one again.
    assert!(read_through(&host, &all), "every account was read");
    host.db
        .with_conn(|c| c.execute("DELETE FROM cache_sync_state", []))
        .unwrap();
    host.ask("refresh_accounts_cache", json!({ "account_ids": named }))
        .unwrap();
    assert!(read_through(&host, &all), "the pass read every account");
    let errors = host.ask("get_refresh_errors", json!({})).unwrap();
    let errors = errors.to_string();
    for account in &named {
        assert!(errors.contains(account.as_str()), "{errors}");
    }
    assert!(!errors.contains(&other), "{errors}");
}
