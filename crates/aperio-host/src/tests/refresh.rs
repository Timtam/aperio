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
    let failing = failing(&host);
    for account in &named {
        assert!(failing.contains(account), "{failing:?}");
    }
    assert!(!failing.contains(&other), "{failing:?}");
}

/// No pass runs, and none begins right after the last one. While one does, nothing is told.
fn rests(host: &Opened) {
    let mut quiet = 0;
    let is_quiet = within(Duration::from_secs(30), || {
        let status = host.ask("get_cache_refresh_status", json!({})).unwrap();
        quiet = if status["refreshing"] == false {
            quiet + 1
        } else {
            0
        };
        quiet > 5
    });
    assert!(is_quiet, "a pass runs still");
}

/// What the host tells within `seconds` of what fails.
fn told_within(host: &Opened, seconds: u64) -> Vec<Value> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .start_paused(true)
        .build()
        .unwrap();
    rests(host);
    host.told("");
    runtime.block_on(async {
        let telling = host.keep_telling_failures();
        let over = tokio::time::timeout(Duration::from_secs(seconds), telling).await;
        assert!(over.is_err(), "it does not end by itself");
    });
    host.told("refresh_failures")
}

fn failures_of(host: &Opened) -> Value {
    host.ask("refresh_failures", json!({})).unwrap()
}

#[test]
fn what_fails_is_told_once_it_lasts() {
    let (_dir, host) = open_host();
    let id = with_tasks(&host, "Tasks");
    assert!(read_through(&host, &[&id]));
    let nothing = [] as [Value; 0];
    assert_eq!(told_within(&host, 200), nothing, "nobody shows it");

    assert_eq!(failures_of(&host)["accounts"], json!([]));
    assert_eq!(told_within(&host, 4), nothing, "the next pass may heal it");
    failures_of(&host);
    let warning = json!([{ "key": "refreshErrors.announce", "slots": {} }]);
    assert_eq!(told_within(&host, 200), [warning], "once");
    let shown = failures_of(&host);
    assert_eq!(shown["accounts"][0]["account_id"], id, "{shown}");
    assert_eq!(shown["banner"][0]["key"], "refreshErrors.banner", "{shown}");

    // It can be read again: that is shown and not said.
    never_read(&host);
    assert_eq!(told_within(&host, 200), [json!([])]);
    assert_eq!(failures_of(&host)["accounts"], json!([]));
}

/// Whoever says that a pass ended says what is to be warned of in the same breath.
#[test]
fn the_end_of_a_pass_takes_the_warning_along() {
    let (_dir, host) = open_host();
    let end = || {
        host.ask("refresh_end", json!({ "language": "de" }))
            .unwrap()
    };
    let ended = |end: &Value| end["ended"][0]["key"].clone();
    assert_eq!(ended(&end()), "cacheRefresh.ended", "none ended yet");
    let id = with_tasks(&host, "Tasks");
    // A frontend asks once it was told of the end, a moment after the pass is over.
    let is_over = |status: &Value| status["refreshing"] == false;
    let is_told = || host.told("cache_refresh").iter().any(is_over);
    assert!(within(Duration::from_secs(30), is_told));
    assert!(read_through(&host, &[&id]));
    host.told("");
    let first = end();
    assert_eq!(ended(&first), "cacheRefresh.failed");
    assert_eq!(first["warning"][0]["key"], "refreshErrors.announce");
    assert_eq!(failures_of(&host)["accounts"][0]["account_id"], id);
    assert_eq!(host.told("refresh_failures"), [json!([])], "shown at once");
    assert_eq!(end()["warning"], json!([]), "said once");
    assert!(host.told("refresh_failures").is_empty());
}
