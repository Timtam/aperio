//! What a frontend says of the guests before an event is saved or deleted: who
//! tells them, whether there is a choice, or that nobody does.
//!
//! The provider's own answers decide, never a comparison of addresses here: what
//! the calendar states (`supports_scheduling`, `always_notifies_attendees`,
//! `invitations_reply_only`) and what the event does (`organized_elsewhere`,
//! `scheduling_silenced`). Who then really gets mail is
//! [`mail_with`](crate::attendee::mail_with).

use serde::{Deserialize, Serialize};

use crate::message::{key, Message, Sentence};
use crate::{Calendar, Event};

/// Who tells the guests.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub enum AttendeeNotice {
    /// Nobody is there to tell, or the calendar cannot.
    None,
    /// The provider, if it is asked to.
    Offer,
    /// The provider, whatever it is asked.
    Always,
    /// Nobody: the event itself keeps the server out of it (RFC 6638
    /// `SCHEDULE-AGENT`), which overrules what the calendar can do.
    Silent,
    /// You, with a file (DESIGN-invitation-file.md).
    ByFile,
}

impl AttendeeNotice {
    /// Whether the provider tells them, where `chosen` answers it if that is a choice.
    pub fn tells(self, chosen: bool) -> bool {
        self == Self::Always || self == Self::Offer && chosen
    }
}

/// What a calendar states about its invitations.
#[derive(Clone, Debug, Default, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export, optional_fields))]
#[serde(default)]
pub struct NoticeCalendar {
    #[cfg_attr(feature = "ts-export", ts(as = "Option<bool>"))]
    pub supports_scheduling: bool,
    #[cfg_attr(feature = "ts-export", ts(as = "Option<bool>"))]
    pub always_notifies_attendees: bool,
    #[cfg_attr(feature = "ts-export", ts(as = "Option<bool>"))]
    pub invitations_reply_only: bool,
    #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
    pub notifier_name: Option<String>,
    #[cfg_attr(feature = "ts-export", ts(as = "Option<bool>"))]
    pub invites_by_file: bool,
    #[cfg_attr(feature = "ts-export", ts(as = "Option<bool>"))]
    pub read_only: bool,
}

impl From<&Calendar> for NoticeCalendar {
    fn from(calendar: &Calendar) -> Self {
        Self {
            supports_scheduling: calendar.supports_scheduling,
            always_notifies_attendees: calendar.always_notifies_attendees,
            invitations_reply_only: calendar.invitations_reply_only,
            notifier_name: calendar.notifier_name.clone(),
            invites_by_file: calendar.invites_by_file,
            read_only: calendar.read_only,
        }
    }
}

/// What an event states about its guests.
#[derive(Clone, Debug, Default, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export, optional_fields))]
#[serde(default)]
pub struct NoticeEvent {
    #[cfg_attr(feature = "ts-export", ts(as = "Option<String>"))]
    pub title: String,
    #[cfg_attr(feature = "ts-export", ts(as = "Option<Vec<String>>"))]
    pub attendees: Vec<String>,
    #[cfg_attr(feature = "ts-export", ts(as = "Option<bool>"))]
    pub organized_elsewhere: bool,
    #[cfg_attr(feature = "ts-export", ts(as = "Option<bool>"))]
    pub scheduling_silenced: bool,
    #[cfg_attr(feature = "ts-export", ts(as = "Option<bool>"))]
    pub invites_by_file: bool,
}

impl From<&Event> for NoticeEvent {
    fn from(event: &Event) -> Self {
        Self {
            title: event.title.clone(),
            attendees: event.attendees.clone(),
            organized_elsewhere: event.organized_elsewhere,
            scheduling_silenced: event.scheduling_silenced,
            invites_by_file: event.invites_by_file,
        }
    }
}

/// Who tells the guests of a save with `attendees`. `original` is the event as it
/// was opened, `None` for a new one: a guest the save removes may still be told
/// (74a). `by_file`: the save sends the invitations as a file.
pub fn attendee_notice(
    calendar: Option<&NoticeCalendar>,
    attendees: &[String],
    original: Option<&NoticeEvent>,
    by_file: bool,
) -> AttendeeNotice {
    let had_guests = original.is_some_and(|event| !event.attendees.is_empty());
    if original.is_some_and(|event| event.organized_elsewhere)
        || attendees.is_empty() && !had_guests
    {
        return AttendeeNotice::None;
    }
    // Your own way overrules the provider's: it tells nobody, as a local calendar.
    if by_file {
        return AttendeeNotice::ByFile;
    }
    match calendar {
        Some(calendar) if calendar.supports_scheduling => {
            if original.is_some_and(|event| event.scheduling_silenced) {
                AttendeeNotice::Silent
            } else if calendar.always_notifies_attendees {
                AttendeeNotice::Always
            } else {
                AttendeeNotice::Offer
            }
        }
        _ => AttendeeNotice::None,
    }
}

/// Who tells the guests that `event` is deleted.
pub fn cancellation_notice(
    calendar: Option<&NoticeCalendar>,
    event: &NoticeEvent,
) -> AttendeeNotice {
    attendee_notice(
        calendar,
        &event.attendees,
        Some(event),
        event.invites_by_file,
    )
}

/// Whether the provider keeps `event` as somebody else's: it takes no more than
/// the account's own answer and reminders (77a). An editor shows the rest read-only
/// instead of offering what the server would refuse.
pub fn invitation_locked(calendar: Option<&NoticeCalendar>, event: &NoticeEvent) -> bool {
    event.organized_elsewhere && calendar.is_some_and(|calendar| calendar.invitations_reply_only)
}

/// The service that tells the guests, where the adapter knows its name.
fn service(calendar: Option<&NoticeCalendar>) -> Option<&str> {
    let name = calendar?.notifier_name.as_deref()?.trim();
    (!name.is_empty()).then_some(name)
}

/// `base` as it names the service, or as it does without.
pub(crate) fn by_service(base: &str, calendar: Option<&NoticeCalendar>) -> Sentence {
    match service(calendar) {
        Some(name) => key(format!("{base}Named")).with("service", name),
        None => key(base),
    }
}

/// What an editor says under the guests where there is no choice; nothing where
/// there is one, or nobody to tell.
pub fn change_notice_words(
    calendar: Option<&NoticeCalendar>,
    notice: AttendeeNotice,
) -> Option<Message> {
    let base = match notice {
        AttendeeNotice::Always => "dialogs.event.fields.notifyAlways",
        AttendeeNotice::Silent => "dialogs.event.fields.notifySilent",
        _ => return None,
    };
    Some(by_service(base, calendar).into())
}

/// What a deletion says of who hears of it, where that is not yours to choose: the
/// organizer gets a decline or hears nothing (83b), the provider tells the guests
/// (80a), or nobody does (98).
pub fn removal_words(calendar: Option<&NoticeCalendar>, event: &NoticeEvent) -> Option<Sentence> {
    if invitation_locked(calendar, event) {
        return Some(key(if event.scheduling_silenced {
            "dialogs.deleteScope.organizerNotTold"
        } else {
            "dialogs.deleteScope.organizerGetsDecline"
        }));
    }
    match cancellation_notice(calendar, event) {
        AttendeeNotice::Always => Some(by_service("dialogs.deleteScope.notifyAlways", calendar)),
        AttendeeNotice::Silent => Some(key("dialogs.deleteScope.attendeesNotTold")),
        _ => None,
    }
}

/// The question before somebody else's meeting is moved out of `calendar`: a move
/// is a copy and a deletion, so the organizer gets a decline, and the copy has
/// nobody invited (81b). Nothing where there is nothing to ask.
pub fn invitation_move_question(
    calendar: Option<&NoticeCalendar>,
    event: &NoticeEvent,
) -> Option<Message> {
    if !invitation_locked(calendar, event) {
        return None;
    }
    let question = key(if event.scheduling_silenced {
        "dialogs.moveCopy.invitationMoveQuestionSilent"
    } else {
        "dialogs.moveCopy.invitationMoveQuestion"
    });
    Some(question.with("title", event.title.as_str()).into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::message::spoken::say;

    fn calendar(state: impl FnOnce(&mut NoticeCalendar)) -> NoticeCalendar {
        let mut calendar = NoticeCalendar {
            supports_scheduling: true,
            ..Default::default()
        };
        state(&mut calendar);
        calendar
    }

    fn always() -> NoticeCalendar {
        calendar(|c| {
            c.always_notifies_attendees = true;
            c.notifier_name = Some("iCloud".into());
        })
    }

    fn meeting() -> NoticeEvent {
        NoticeEvent {
            title: "Quartalsrunde".into(),
            attendees: guests(),
            ..Default::default()
        }
    }

    fn guests() -> Vec<String> {
        vec!["bob@example.com".into()]
    }

    fn elsewhere() -> NoticeEvent {
        NoticeEvent {
            organized_elsewhere: true,
            ..meeting()
        }
    }

    fn silenced(event: NoticeEvent) -> NoticeEvent {
        NoticeEvent {
            scheduling_silenced: true,
            ..event
        }
    }

    #[test]
    fn a_calendar_says_whether_its_provider_tells_the_guests() {
        let notice = |calendar: Option<&NoticeCalendar>, guests: &[String]| {
            attendee_notice(calendar, guests, None, false)
        };
        let offers = calendar(|_| ());
        assert_eq!(notice(Some(&offers), &guests()), AttendeeNotice::Offer);
        assert_eq!(notice(Some(&always()), &guests()), AttendeeNotice::Always);
        assert_eq!(notice(Some(&always()), &[]), AttendeeNotice::None);
        let local = NoticeCalendar::default();
        assert_eq!(notice(Some(&local), &guests()), AttendeeNotice::None);
        assert_eq!(notice(None, &guests()), AttendeeNotice::None);
    }

    /// Whoever the save removes may still be told (74a).
    #[test]
    fn the_last_guest_removed_is_somebody_to_tell() {
        let offers = calendar(|_| ());
        let of =
            |original: &NoticeEvent| attendee_notice(Some(&offers), &[], Some(original), false);
        assert_eq!(of(&meeting()), AttendeeNotice::Offer);
        assert_eq!(of(&NoticeEvent::default()), AttendeeNotice::None);
    }

    #[test]
    fn somebody_elses_meeting_has_no_guests_of_yours() {
        for calendar in [calendar(|_| ()), always()] {
            let notice = attendee_notice(Some(&calendar), &guests(), Some(&elsewhere()), false);
            assert_eq!(notice, AttendeeNotice::None);
            assert_eq!(
                cancellation_notice(Some(&calendar), &elsewhere()),
                AttendeeNotice::None
            );
        }
    }

    /// Whatever the calendar's provider would do, and where it would do nothing.
    #[test]
    fn your_own_file_overrules_the_provider() {
        fn by_file(
            calendar: Option<&NoticeCalendar>,
            guests: &[String],
            original: Option<&NoticeEvent>,
        ) -> AttendeeNotice {
            attendee_notice(calendar, guests, original, true)
        }
        assert_eq!(
            by_file(Some(&always()), &guests(), None),
            AttendeeNotice::ByFile
        );
        assert_eq!(by_file(None, &guests(), None), AttendeeNotice::ByFile);
        assert_eq!(by_file(None, &[], None), AttendeeNotice::None);
        assert_eq!(
            by_file(None, &guests(), Some(&elsewhere())),
            AttendeeNotice::None
        );
        let sent = NoticeEvent {
            invites_by_file: true,
            ..meeting()
        };
        assert_eq!(
            cancellation_notice(Some(&always()), &sent),
            AttendeeNotice::ByFile
        );
    }

    /// Decision 98, seen on iCloud: an invitation that came as a file keeps the
    /// server out of its scheduling, so no sentence promises mail nobody sends.
    #[test]
    fn an_event_that_keeps_the_server_out_overrules_the_calendar() {
        for calendar in [calendar(|_| ()), always()] {
            let quiet = silenced(meeting());
            let notice = attendee_notice(Some(&calendar), &guests(), Some(&quiet), false);
            assert_eq!(notice, AttendeeNotice::Silent);
            let nobody = NoticeEvent {
                attendees: Vec::new(),
                ..quiet
            };
            let notice = attendee_notice(Some(&calendar), &[], Some(&nobody), false);
            assert_eq!(notice, AttendeeNotice::None);
        }
    }

    #[test]
    fn an_editor_says_who_tells_the_guests_where_there_is_no_choice() {
        let said = |calendar: &NoticeCalendar, notice| {
            change_notice_words(Some(calendar), notice).map(|words| say("en", &words))
        };
        let unnamed = calendar(|c| c.notifier_name = Some("  ".into()));
        let named = said(&always(), AttendeeNotice::Always).unwrap();
        assert!(named.contains("iCloud"), "{named}");
        let nameless = said(&unnamed, AttendeeNotice::Always).unwrap();
        assert!(!nameless.contains("iCloud") && nameless != named);
        let silent = said(&always(), AttendeeNotice::Silent).unwrap();
        assert!(silent.contains("iCloud") && silent != named, "{silent}");
        assert!(said(&unnamed, AttendeeNotice::Silent).is_some());
        for notice in [
            AttendeeNotice::None,
            AttendeeNotice::Offer,
            AttendeeNotice::ByFile,
        ] {
            assert_eq!(said(&always(), notice), None);
        }
    }

    #[test]
    fn a_deletion_says_who_hears_of_it_where_that_is_not_yours_to_choose() {
        let said = |calendar: &NoticeCalendar, event: &NoticeEvent| {
            removal_words(Some(calendar), event).map(|words| say("en", &words.into()))
        };
        let told = said(&always(), &meeting()).unwrap();
        assert!(told.contains("iCloud"), "{told}");
        assert_eq!(said(&calendar(|_| ()), &meeting()), None, "a choice");
        let nobody = said(&always(), &silenced(meeting())).unwrap();
        assert!(!nobody.contains("iCloud"), "there is nothing to name");

        let locks = calendar(|c| c.invitations_reply_only = true);
        let declines = said(&locks, &elsewhere()).unwrap();
        let quiet = said(&locks, &silenced(elsewhere())).unwrap();
        assert!(declines != quiet && quiet != nobody);
        assert_eq!(said(&calendar(|_| ()), &elsewhere()), None);
    }

    #[test]
    fn moving_somebody_elses_meeting_is_a_question() {
        let locks = calendar(|c| c.invitations_reply_only = true);
        assert!(invitation_locked(Some(&locks), &elsewhere()));
        assert!(!invitation_locked(Some(&locks), &meeting()));
        assert!(!invitation_locked(None, &elsewhere()));

        let asked = |event| invitation_move_question(Some(&locks), &event);
        let question = say("en", &asked(elsewhere()).unwrap());
        assert!(question.contains("Quartalsrunde"), "{question}");
        let quiet = say("en", &asked(silenced(elsewhere())).unwrap());
        assert_ne!(question, quiet);
        assert_eq!(asked(meeting()), None);
        assert_eq!(invitation_move_question(None, &elsewhere()), None);
    }

    /// What is said before a write and who then gets mail are one rule.
    #[test]
    fn what_is_said_is_what_happens() {
        use crate::attendee::{mail_with, MailTo};

        for (scheduling, by_itself, silenced, by_file) in
            (0..16).map(|n| (n & 1 > 0, n & 2 > 0, n & 4 > 0, n & 8 > 0))
        {
            let calendar: Calendar = serde_json::from_value(serde_json::json!({
                "id": "c", "name": "C", "color": null, "read_only": false,
                "default_sound": null, "supports_scheduling": scheduling,
                "always_notifies_attendees": by_itself,
            }))
            .unwrap();
            let event: Event = serde_json::from_value(serde_json::json!({
                "id": "e", "calendar_id": "c", "title": "E", "all_day": false,
                "start": "2027-01-04T09:00:00Z", "end": "2027-01-04T10:00:00Z",
                "description": null, "location": null, "recurrence": null,
                "attendees": guests(), "reminders": [], "sound": null, "color_label": null,
                "created_at": "2026-12-01T00:00:00Z", "updated_at": "2026-12-01T00:00:00Z",
                "scheduling_silenced": silenced, "invites_by_file": by_file,
            }))
            .unwrap();
            let notice = cancellation_notice(Some(&(&calendar).into()), &(&event).into());
            let mails = |asked| mail_with(Some(&calendar), &event, None, asked);
            let asked = matches!(notice, AttendeeNotice::Offer | AttendeeNotice::Always);
            let unasked = notice == AttendeeNotice::Always;
            assert_eq!(mails(true) == Some(MailTo::Guests), asked, "{notice:?}");
            assert_eq!(mails(false) == Some(MailTo::Guests), unasked, "{notice:?}");
        }
    }
}
