//! What the row of an event or a task offers: the entries of its menu, in their order.
//!
//! A frontend names them and does them. One that has fewer places for them may put two
//! into one, but none offers what is not here: it would be refused, or lose something.

use serde::{Deserialize, Serialize};

use crate::attendee_notice::{cancellation_notice, AttendeeNotice, NoticeCalendar, NoticeEvent};
use crate::conferencing::{detect_conference, ConferenceSources};
use crate::message::Sentence;
use crate::{Calendar, Event};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum EventOffer {
    Edit,
    /// Open it to read. Its calendar takes no change.
    View,
    Move,
    /// Into a calendar of your choice: one only to read keeps its own.
    Copy,
    /// Beside itself, in its own calendar.
    Duplicate,
    /// Say which other events are the same appointment. No provider hears of it, so an
    /// event of somebody else's calendar can be grouped too.
    Group,
    /// See its group, add to it or take it apart.
    ManageGroup,
    /// Send its guests the invitation as a file.
    SendInvitation,
    /// Kept on this device where the calendar stores none, so any event but a birthday can
    /// have one.
    Colour,
    Delete,
    /// Delete it, and its guests are told.
    CancelNotify,
    /// Delete it, and nobody is told.
    CancelSilent,
}

/// The meeting an event can be joined in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct JoinOffer {
    pub url: String,
    pub label: Sentence,
}

/// What the row of an event offers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct EventOffers {
    /// Leads the menu: five minutes before a meeting, joining is what it is opened for.
    pub join: Option<JoinOffer>,
    pub can: Vec<EventOffer>,
}

/// The calendar an event is in, as it is listed.
#[derive(Clone, Copy, Debug)]
pub struct ListedCalendar<'a> {
    pub calendar: &'a Calendar,
    /// It is made of the birthdays of an address book. Its events are kept nowhere, so
    /// neither is a colour of theirs.
    pub is_birthdays: bool,
}

/// What the row of `event` offers. `listed` is the calendar it is in, where that is listed.
pub fn event_offers(
    event: &Event,
    listed: Option<ListedCalendar<'_>>,
    is_grouped: bool,
) -> EventOffers {
    use EventOffer as O;
    let calendar = listed.map(|listed| listed.calendar);
    let is_only_to_read = calendar.is_some_and(|calendar| calendar.read_only);
    let link = detect_conference(&ConferenceSources {
        location: event.location.as_deref(),
        description: event.description.as_deref(),
        ..ConferenceSources::default()
    });
    let group = match is_grouped {
        true => O::ManageGroup,
        false => O::Group,
    };
    let mut can = match is_only_to_read {
        true => vec![O::View, O::Copy, group],
        false => vec![O::Edit, O::Move, O::Copy, O::Duplicate, group],
    };
    let notice = NoticeEvent::from(event);
    let place = calendar.map(NoticeCalendar::from);
    if sends_by_file(&notice, place.as_ref()) {
        can.push(O::SendInvitation);
    }
    if !listed.is_some_and(|listed| listed.is_birthdays) {
        can.push(O::Colour);
    }
    if !is_only_to_read {
        match cancellation_notice(place.as_ref(), &notice) {
            AttendeeNotice::Offer => can.extend([O::CancelNotify, O::CancelSilent]),
            AttendeeNotice::Always => can.push(O::CancelNotify),
            AttendeeNotice::None | AttendeeNotice::Silent | AttendeeNotice::ByFile => {
                can.push(O::Delete);
            }
        }
    }
    EventOffers {
        join: link.map(|link| JoinOffer {
            url: link.join_url,
            label: link.provider.join_label(),
        }),
        can,
    }
}

/// Whether `event` can be sent to its guests as a file: it is invited that way, it is the
/// account's own, and its calendar offers it. The guests of a feed without an organizer are
/// somebody else's.
pub fn sends_by_file(event: &NoticeEvent, calendar: Option<&NoticeCalendar>) -> bool {
    event.invites_by_file
        && !event.attendees.is_empty()
        && !event.organized_elsewhere
        && calendar.is_some_and(|calendar| calendar.invites_by_file && !calendar.read_only)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum TaskOffer {
    /// Its check box: done, or open again.
    Toggle,
    Edit,
    /// Go to the day the task itself stands on.
    GoToCurrent,
    Plan,
    Duplicate,
    Status,
    Priority,
    /// Back into the backlog now, before its day comes.
    BringBack,
    Move,
    Copy,
    Delete,
}

/// What a row knows of its task.
#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct TaskRowFacts {
    pub is_subtask: bool,
    /// It waits for a day to come back on.
    pub is_deferred: bool,
    /// It is a turn still to come of a task that repeats.
    pub is_to_come: bool,
    /// Its list takes no change.
    pub is_only_to_read: bool,
}

/// What the row of a task offers.
pub fn task_offers(row: TaskRowFacts) -> Vec<TaskOffer> {
    use TaskOffer as O;
    // Every change is made to the turn that is due, which stands on another day.
    if row.is_to_come {
        return vec![O::Edit, O::GoToCurrent];
    }
    // A subtask goes where its parent goes.
    let copy = (!row.is_subtask).then_some(O::Copy);
    if row.is_only_to_read {
        return [O::Edit].into_iter().chain(copy).collect();
    }
    let mut can = vec![
        O::Toggle,
        O::Edit,
        O::Plan,
        O::Duplicate,
        O::Status,
        O::Priority,
    ];
    can.extend(row.is_deferred.then_some(O::BringBack));
    can.extend(copy.map(|_| O::Move));
    can.extend(copy);
    can.push(O::Delete);
    can
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::message::spoken::say;
    use EventOffer as O;

    fn meeting(more: serde_json::Value) -> Event {
        let mut row = json!({
            "id": "e1", "calendar_id": "c1", "title": "Planung", "all_day": false,
            "start": "2026-06-15T08:00:00Z", "end": "2026-06-15T09:00:00Z",
            "reminders": [], "attendees": ["mia@example.com"],
            "created_at": "2026-06-01T00:00:00Z", "updated_at": "2026-06-01T00:00:00Z"
        });
        merge(&mut row, more);
        serde_json::from_value(row).unwrap()
    }

    fn place(more: serde_json::Value) -> Calendar {
        let mut row = json!({
            "id": "c1", "name": "Arbeit", "color": null, "read_only": false,
            "default_sound": null
        });
        merge(&mut row, more);
        serde_json::from_value(row).unwrap()
    }

    fn merge(row: &mut serde_json::Value, more: serde_json::Value) {
        let more = more.as_object().unwrap().clone();
        row.as_object_mut().unwrap().extend(more);
    }

    fn offered(event: serde_json::Value, calendar: serde_json::Value) -> Vec<EventOffer> {
        event_offers(&meeting(event), Some(listed(&place(calendar))), false).can
    }

    fn listed(calendar: &Calendar) -> ListedCalendar<'_> {
        ListedCalendar {
            calendar,
            is_birthdays: false,
        }
    }

    #[test]
    fn an_event_offers_all_of_it_and_says_whether_it_is_grouped() {
        let plain = meeting(json!({ "attendees": [] }));
        let mut can = vec![
            O::Edit,
            O::Move,
            O::Copy,
            O::Duplicate,
            O::Group,
            O::Colour,
            O::Delete,
        ];
        // Also where nothing is known of its calendar.
        for calendar in [Some(place(json!({}))), None] {
            let offers = event_offers(&plain, calendar.as_ref().map(listed), false);
            assert_eq!((offers.join, offers.can), (None, can.clone()));
        }
        can[4] = O::ManageGroup;
        assert_eq!(event_offers(&plain, None, true).can, can);
    }

    #[test]
    fn a_calendar_only_to_read_offers_nothing_that_changes_it() {
        let scheduling = json!({
            "read_only": true, "supports_scheduling": true, "invites_by_file": true
        });
        let can = [O::View, O::Copy, O::Group, O::Colour];
        assert_eq!(offered(json!({ "invites_by_file": true }), scheduling), can);
        let birthdays = place(json!({ "read_only": true }));
        let birthdays = ListedCalendar {
            is_birthdays: true,
            ..listed(&birthdays)
        };
        let of_a_birthday = event_offers(&meeting(json!({})), Some(birthdays), false);
        assert_eq!(of_a_birthday.can, can[..3]);
    }

    #[test]
    fn a_meeting_is_called_off_as_its_provider_can() {
        let last = |event, calendar| offered(event, calendar).split_off(6);
        let scheduling = || json!({ "supports_scheduling": true });
        assert_eq!(
            last(json!({}), scheduling()),
            [O::CancelNotify, O::CancelSilent]
        );
        let always = json!({ "supports_scheduling": true, "always_notifies_attendees": true });
        assert_eq!(last(json!({}), always), [O::CancelNotify]);
        // Somebody else's, one the server is kept out of, and one without guests are deleted.
        for event in [
            json!({ "organized_elsewhere": true }),
            json!({ "scheduling_silenced": true }),
            json!({ "attendees": [] }),
        ] {
            assert_eq!(last(event, scheduling()), [O::Delete]);
        }
    }

    #[test]
    fn an_invitation_is_sent_as_a_file_only_where_it_is_ones_own() {
        let by_file = || json!({ "invites_by_file": true });
        assert!(offered(by_file(), by_file()).contains(&O::SendInvitation));
        for (event, calendar) in [
            (json!({}), by_file()),
            (by_file(), json!({})),
            (
                json!({ "invites_by_file": true, "attendees": [] }),
                by_file(),
            ),
            (
                json!({ "invites_by_file": true, "organized_elsewhere": true }),
                by_file(),
            ),
        ] {
            assert!(!offered(event, calendar).contains(&O::SendInvitation));
        }
    }

    #[test]
    fn a_link_to_a_meeting_is_offered_also_where_nothing_can_be_changed() {
        let url = "https://example.webex.com/example/j.php?MTID=m123";
        let event = meeting(json!({ "location": url }));
        let calendar = place(json!({ "read_only": true }));
        let join = event_offers(&event, Some(listed(&calendar)), false)
            .join
            .unwrap();
        assert_eq!(
            (join.url.as_str(), say("de", &join.label.into())),
            (url, "Webex-Meeting beitreten".to_owned())
        );
    }

    #[test]
    fn a_task_offers_what_its_row_can_do() {
        use TaskOffer as O;
        let plain = TaskRowFacts::default();
        let all = [
            O::Toggle,
            O::Edit,
            O::Plan,
            O::Duplicate,
            O::Status,
            O::Priority,
            O::Move,
            O::Copy,
            O::Delete,
        ];
        assert_eq!(task_offers(plain), all);
        let is_deferred = true;
        let waits = task_offers(TaskRowFacts {
            is_deferred,
            ..plain
        });
        assert_eq!(waits[6], O::BringBack);
        let is_subtask = true;
        let subtask = task_offers(TaskRowFacts {
            is_subtask,
            ..plain
        });
        assert_eq!(subtask, [&all[..6], &all[8..]].concat());
    }

    #[test]
    fn a_turn_to_come_and_a_list_only_to_read_offer_no_change() {
        use TaskOffer as O;
        let row = |is_to_come, is_only_to_read, is_subtask| {
            task_offers(TaskRowFacts {
                is_to_come,
                is_only_to_read,
                is_subtask,
                ..TaskRowFacts::default()
            })
        };
        assert_eq!(row(true, false, false), [O::Edit, O::GoToCurrent]);
        assert_eq!(row(false, true, false), [O::Edit, O::Copy]);
        assert_eq!(row(false, true, true), [O::Edit]);
    }
}
