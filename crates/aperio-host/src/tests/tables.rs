//! The tables themselves, and the door every call goes through.

use std::collections::HashSet;

use super::*;
use crate::calls::TABLES;
use crate::{lane_of, CallLane};

/// A name in two tables would answer from the first, and TypeScript would call
/// it by the types of the second.
#[test]
fn every_name_stands_in_one_table_once() {
    let mut seen = HashSet::new();
    for call in TABLES.iter().flat_map(|table| table.iter()) {
        assert!(seen.insert(call.name), "{} is there twice", call.name);
    }
}

#[test]
fn a_call_goes_in_its_lane() {
    assert_eq!(lane_of("get_events"), CallLane::Read);
    assert_eq!(lane_of("create_event"), CallLane::Send);
    assert_eq!(lane_of("sync_now"), CallLane::Slow);
    // One nobody knows is refused at once, wherever it goes.
    assert_eq!(lane_of("no_such_call"), CallLane::Short);
}

#[test]
fn a_call_out_of_step_is_named() {
    let (_dir, host) = open_host();
    let refused = |name: &str, arguments| host.ask(name, arguments).unwrap_err();

    let unknown = refused("no_such_call", json!({}));
    assert_eq!(unknown.code, "unsupported");
    assert!(unknown.message.contains("no_such_call"), "{unknown:?}");

    for arguments in [
        json!({}),
        json!({ "list_id": 7 }),
        json!({ "list_id": "a", "listId": "a" }),
    ] {
        let unread = refused("get_tasks", arguments);
        assert_eq!(unread.code, "invalid_input");
        assert!(unread.message.contains("get_tasks"), "{unread:?}");
    }
}

/// What may be left out may also be `null`.
#[test]
fn an_optional_argument_may_be_left_out() {
    let (_dir, host) = open_host();
    let left_out = host.ask("list_accounts", json!({})).unwrap();
    let null = host.ask("list_accounts", json!({ "lang": null })).unwrap();
    assert_eq!(left_out, null);
}
