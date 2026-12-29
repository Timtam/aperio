use super::*;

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
    never_read(&host);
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
