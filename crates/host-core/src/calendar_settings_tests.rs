use super::*;
use crate::birthdays::birthday_calendar_id;
use cal_core::{Reminder, ReminderKind};

fn stored(texts: &[(&str, &str)]) -> Stored {
    let own = |(key, text): &(&str, &str)| (key.to_string(), text.to_string());
    texts.iter().map(own).collect()
}

fn before(minutes_before: i64, attach: bool) -> PlacedReminder {
    PlacedReminder {
        reminder: Reminder {
            kind: ReminderKind::Relative { minutes_before },
            sound: None,
        },
        attach,
    }
}

/// `stored` after each of `changes`.
fn after(mut stored: Stored, calendar: &str, changes: &[CalendarSetting]) -> Stored {
    for change in changes {
        stored.extend(calendar_write(&stored, calendar, change));
    }
    stored
}

#[test]
fn what_is_set_for_a_calendar_is_read_back() {
    let changes = [
        CalendarSetting::Signature(Some("s1".into())),
        CalendarSetting::ReplyTo(Some(" me@example.com ".into())),
        CalendarSetting::InvitationWay(InvitationWay::File),
    ];
    let hour = [before(60, true)];
    let mut set = after(Stored::new(), "work", &changes);
    set.extend(default_reminders_write(&set, "work", &hour));
    assert_eq!(
        CalendarSettings::read(&set, "work"),
        CalendarSettings {
            default_reminders: hour.to_vec(),
            signature: Some("s1".into()),
            reply_to: Some("me@example.com".into()),
            invitation_way: Some(InvitationWay::File),
        }
    );
    // The keys the synced data has.
    assert_eq!(
        set.keys().collect::<Vec<_>>(),
        [
            "calendar.work.defaultReminders",
            "calendar.work.invitationWay",
            "calendar.work.replyTo",
            "calendar.work.signature",
        ]
    );
    let other = CalendarSettings::read(&set, "home");
    assert_eq!(other, CalendarSettings::read(&Stored::new(), "home"));

    assert_eq!(default_reminders_write(&set, "work", &hour), None);
    for change in &changes {
        assert_eq!(calendar_write(&set, "work", change), None, "{change:?}");
    }
}

#[test]
fn none_is_stored_as_an_answer() {
    let set = stored(&[
        ("calendar.work.defaultReminders", "[]"),
        ("calendar.work.signature", "s1"),
        ("calendar.work.replyTo", "me@example.com"),
    ]);
    let changes = [
        CalendarSetting::Signature(None),
        CalendarSetting::ReplyTo(Some("  ".into())),
    ];
    let then = after(set, "work", &changes);
    assert_eq!(then["calendar.work.signature"], "");
    assert_eq!(then["calendar.work.replyTo"], "");
    let read = CalendarSettings::read(&then, "work");
    assert_eq!((read.signature, read.reply_to), (None, None));
}

/// It reminds you by itself until you say otherwise: what is shown is what rings.
#[test]
fn a_birthday_calendar_shows_what_it_does_by_itself() {
    let calendar = birthday_calendar_id("friends");
    let of = |stored: &Stored| CalendarSettings::read(stored, &calendar).default_reminders;
    assert_eq!(of(&Stored::new()), birthday_default_reminders());

    let none = default_reminders_write(&Stored::new(), &calendar, &[]);
    let none: Stored = none.into_iter().collect();
    assert_eq!(none.values().collect::<Vec<_>>(), [""]);
    assert_eq!(of(&none), []);
}

#[test]
fn what_cannot_be_read_counts_as_not_set() {
    let set = stored(&[
        ("calendar.work.defaultReminders", "{"),
        ("calendar.work.invitationWay", "pigeon"),
        (
            SIGNATURES,
            r#"[{"id":"a","name":"A","body":"x"},{"id":"b"},7]"#,
        ),
        (
            USED_ADDRESSES,
            r#"["me@example.com",7,"nobody","ME@example.com"]"#,
        ),
    ]);
    let read = CalendarSettings::read(&set, "work");
    assert_eq!(read, CalendarSettings::read(&Stored::new(), "work"));
    let names: Vec<_> = signatures(&set).into_iter().map(|one| one.name).collect();
    assert_eq!(names, ["A"]);
    assert_eq!(used_addresses(&set), ["me@example.com"]);
    assert_eq!(signatures(&stored(&[(SIGNATURES, "{")])), []);
}

#[test]
fn a_signature_is_changed_in_its_place() {
    let [a, b] = ["A", "B"].map(|name| Signature::new(name.into(), String::new()));
    assert_ne!(a.id, b.id);
    let changed = Signature {
        body: "x".into(),
        ..a.clone()
    };
    let listed = with_signature(vec![a, b.clone()], changed.clone());
    assert_eq!(listed, [changed.clone(), b.clone()]);
    // Deleted on another device while you typed.
    assert_eq!(
        with_signature(vec![b.clone()], changed.clone()),
        [b, changed]
    );
    let (key, text) = signatures_write(&listed);
    assert_eq!(signatures(&stored(&[(&key, &text)])), listed);
}

#[test]
fn the_address_used_last_is_offered_first() {
    let use_it = |stored: Stored, address: &str| {
        let mut then = stored.clone();
        then.extend(used_address_write(&stored, address));
        then
    };
    let mut used = Stored::new();
    for n in 0..12 {
        used = use_it(used, &format!("a{n}@example.com"));
    }
    let listed = used_addresses(&used);
    assert_eq!(listed.len(), MOST_USED_ADDRESSES);
    assert_eq!(listed[0], "a11@example.com");

    let again = use_it(used, " A5@example.com");
    let listed = used_addresses(&again);
    assert_eq!(listed[..2], ["A5@example.com", "a11@example.com"]);
    assert_eq!(listed.len(), MOST_USED_ADDRESSES);
    assert_eq!(used_address_write(&again, "A5@example.com"), None);
    assert_eq!(used_address_write(&again, "nobody"), None);
}
