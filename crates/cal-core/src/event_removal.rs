//! Deleting an event: what is asked before, in which order, and what is said after.
//!
//! Three things are asked, each only where there is something to choose: how much of a
//! series goes, whether the guests are told, and whether the event's online meeting
//! goes too. Where neither of the first two is a question, one asks whether it is to
//! be deleted at all.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::attendee_notice::{
    cancellation_notice, invitation_locked, removal_words, AttendeeNotice, NoticeCalendar,
    NoticeEvent,
};
use crate::message::{key, Message, Sentence};
use crate::question::{Answers, Choices, Question};
use crate::Event;

/// How much of a series goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum RemovalReach {
    Occurrence,
    ThisAndFuture,
    /// All of it, and an event that does not repeat.
    Series,
}

impl RemovalReach {
    /// `base` as it is called for this much of a series.
    fn of(self, base: &str) -> Sentence {
        key(format!("{base}.{}", self.word()))
    }

    fn word(self) -> &'static str {
        match self {
            Self::Occurrence => "occurrence",
            Self::ThisAndFuture => "thisAndFuture",
            Self::Series => "series",
        }
    }
}

impl Choices for RemovalReach {
    const QUESTION: &'static str = "reach";
    const ALL: &'static [Self] = &[Self::Occurrence, Self::ThisAndFuture, Self::Series];

    fn id(self) -> &'static str {
        match self {
            Self::Occurrence => "occurrence",
            Self::ThisAndFuture => "this_and_future",
            Self::Series => "series",
        }
    }
}

/// Whether the guests hear that it is off.
#[derive(Clone, Copy, PartialEq)]
enum Guests {
    Leave,
    Tell,
}

impl Choices for Guests {
    const QUESTION: &'static str = "guests";
    const ALL: &'static [Self] = &[Self::Leave, Self::Tell];

    fn id(self) -> &'static str {
        match self {
            Self::Leave => "leave",
            Self::Tell => "tell",
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Sure;

impl Choices for Sure {
    const QUESTION: &'static str = "sure";
    const ALL: &'static [Self] = &[Self];

    fn id(self) -> &'static str {
        "yes"
    }
}

/// Whether the online meeting of the event goes too.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MeetingGoes {
    Stays,
    Too,
}

impl Choices for MeetingGoes {
    const QUESTION: &'static str = "meeting";
    const ALL: &'static [Self] = &[Self::Stays, Self::Too];

    fn id(self) -> &'static str {
        match self {
            Self::Stays => "keep",
            Self::Too => "delete",
        }
    }
}

/// What is to be deleted, as far as the questions need it.
#[derive(Clone, Debug, Default)]
pub struct Leaving {
    pub calendar: Option<NoticeCalendar>,
    /// The event, or the occurrence of a series you picked.
    pub event: NoticeEvent,
    /// The series, where it is one or belongs to one.
    pub series: Option<NoticeEvent>,
}

impl Leaving {
    /// What goes, for so much of a series.
    fn of(&self, reach: RemovalReach) -> &NoticeEvent {
        match (reach, &self.series) {
            (RemovalReach::Occurrence, _) | (_, None) => &self.event,
            (_, Some(series)) => series,
        }
    }
}

/// What was settled where the deletion started.
#[derive(Clone, Copy, Debug, Default)]
pub struct Settled {
    /// An editor was opened for so much of the series.
    pub reach: Option<RemovalReach>,
    /// The menu entry says whether the guests are told.
    pub tells: Option<bool>,
}

/// What you agreed to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Agreed {
    pub reach: RemovalReach,
    /// Its provider is asked to tell the guests.
    pub tells: bool,
}

/// What you agreed to with `answers`, or the next question.
pub fn agreed(leaving: &Leaving, settled: Settled, answers: &Answers) -> Result<Agreed, Question> {
    let known = match leaving.series {
        Some(_) => settled.reach,
        None => Some(RemovalReach::Series),
    };
    let Some(reach) = known.or_else(|| RemovalReach::answered(answers)) else {
        return Err(ask_reach(leaving));
    };
    let notice = cancellation_notice(leaving.calendar.as_ref(), leaving.of(reach));
    let offers = notice == AttendeeNotice::Offer;
    let settled = settled.tells.filter(|_| offers);
    let answered = || Guests::answered(answers).map(|guests| guests == Guests::Tell);
    let tells = match offers {
        true => settled.or_else(answered),
        false => Some(notice == AttendeeNotice::Always),
    };
    let Some(tells) = tells else {
        return Err(ask_guests(leaving, reach));
    };
    // A question that was answered said that it is to be deleted.
    let has_asked = known.is_none() || offers && settled.is_none();
    if !has_asked && Sure::answered(answers).is_none() {
        return Err(ask_whether(leaving, reach, notice, tells));
    }
    Ok(Agreed { reach, tells })
}

fn ask_reach(leaving: &Leaving) -> Question {
    let calendar = leaving.calendar.as_ref();
    let text = with_title("dialogs.deleteScope.message", &leaving.event).into();
    let title = key("dialogs.deleteScope.title");
    let question = RemovalReach::ask(
        title,
        followed(text, removal_words(calendar, &leaving.event)),
    );
    // To end somebody else's series early is a change of its rule, which its provider
    // refuses (77a).
    let is_locked = invitation_locked(calendar, &leaving.event);
    let offered = RemovalReach::ALL
        .iter()
        .filter(|reach| !is_locked || **reach != RemovalReach::ThisAndFuture);
    offered.fold(question, |question, reach| {
        question.or(reach.taking(reach.of("dialogs.deleteScope")))
    })
}

fn ask_guests(leaving: &Leaving, reach: RemovalReach) -> Question {
    let text = match reach {
        RemovalReach::Occurrence => "occurrenceMessage",
        RemovalReach::ThisAndFuture => "thisAndFutureMessage",
        RemovalReach::Series => "message",
    };
    let text = with_title(&format!("{CANCEL}.{text}"), leaving.of(reach));
    Guests::ask(key(format!("{CANCEL}.title")), text)
        .or(Guests::Leave.taking(silently()))
        .or(Guests::Tell.taking(cancels(reach)))
}

/// Whether it is to be deleted at all, where nothing else was asked.
fn ask_whether(
    leaving: &Leaving,
    reach: RemovalReach,
    notice: AttendeeNotice,
    tells: bool,
) -> Question {
    let calendar = leaving.calendar.as_ref();
    let event = leaving.of(reach);
    let who = removal_words(calendar, event);
    if let (AttendeeNotice::Always, Some(who)) = (notice, &who) {
        let text = match reach {
            RemovalReach::Occurrence => "alwaysOccurrenceMessage",
            RemovalReach::ThisAndFuture => "alwaysThisAndFutureMessage",
            RemovalReach::Series => "alwaysMessage",
        };
        let text = with_title(&format!("{CANCEL}.{text}"), event).with("sentence", who.clone());
        return Sure::ask(key(format!("{CANCEL}.title")), text).or(Sure.taking(cancels(reach)));
    }
    let text = match leaving.series {
        Some(_) => format!("dialogs.deleteScope.sure.{}", reach.word()),
        None => "dialogs.confirm.deleteEventMessage".to_owned(),
    };
    let text = followed(with_title(&text, event).into(), who);
    let (title, label) = match (notice, tells) {
        (AttendeeNotice::Offer, true) => (key(format!("{CANCEL}.title")), cancels(reach)),
        (AttendeeNotice::Offer, false) => (key(PLAIN_TITLE), silently()),
        _ if invitation_locked(calendar, event) => {
            (key(PLAIN_TITLE), key("dialogs.event.deleteAndDecline"))
        }
        _ => (key(PLAIN_TITLE), key("dialogs.event.delete")),
    };
    Sure::ask(title, text).or(Sure.taking(label))
}

const CANCEL: &str = "dialogs.event.cancelChoice";
const PLAIN_TITLE: &str = "dialogs.confirm.deleteEventTitle";

fn with_title(text: &str, event: &NoticeEvent) -> Sentence {
    key(text).with("title", event.title.as_str())
}

fn followed(message: Message, next: Option<Sentence>) -> Message {
    match next {
        Some(next) => message.then(next),
        None => message,
    }
}

fn silently() -> Sentence {
    key(format!("{CANCEL}.removeSilently"))
}

fn cancels(reach: RemovalReach) -> Sentence {
    key(match reach {
        RemovalReach::Occurrence => format!("{CANCEL}.cancelOccurrence"),
        RemovalReach::ThisAndFuture => format!("{CANCEL}.cancelThisAndFuture"),
        RemovalReach::Series => format!("{CANCEL}.cancelMeeting"),
    })
}

/// The online meeting that can go with an event, as the question names it.
#[derive(Clone, Copy, Debug)]
pub struct MeetingAlong<'a> {
    /// Its service ("Webex").
    pub service: &'a str,
    /// Aperio made it for this event.
    pub made: bool,
    /// Its service tells the guests that it is off.
    pub tells_guests: bool,
    /// How many more go, which single dates of the series have.
    pub more: u32,
}

/// Whether the meeting goes with the event `title`.
pub fn ask_meeting(meeting: MeetingAlong<'_>, title: &str) -> Question {
    let asks = key(if meeting.made {
        "dialogs.meetingToo.made"
    } else {
        "dialogs.meetingToo.linked"
    });
    let mut text = Message::from(asks.with("title", title).with("service", meeting.service));
    if meeting.more > 0 {
        text = text.then(key("dialogs.meetingToo.more").with("count", meeting.more));
    }
    if meeting.tells_guests {
        let tells = key("dialogs.meetingToo.tellsGuests").with("service", meeting.service);
        text = text.then(tells);
    }
    MeetingGoes::ask(key("dialogs.meetingToo.title"), text)
        .or(MeetingGoes::Stays.choice(key("dialogs.meetingToo.keep")))
        .or(MeetingGoes::Too.taking(key("dialogs.meetingToo.delete")))
}

/// What is said once the event `title`, or so much of its series, is gone. `told`: its
/// provider told the guests. `cut`: the series stands, without what came later; one with
/// nothing before is gone as a whole (118).
pub fn removed_words(reach: RemovalReach, told: bool, cut: bool, title: &str) -> Sentence {
    let said = match (reach, told) {
        (RemovalReach::Occurrence, true) => "occurrenceCancelled",
        (RemovalReach::Occurrence, false) => "occurrenceDeleted",
        (RemovalReach::Series, true) => "meetingCancelled",
        (RemovalReach::Series, false) => "deleted",
        (RemovalReach::ThisAndFuture, true) if cut => "thisAndFutureCancelled",
        (RemovalReach::ThisAndFuture, false) if cut => "thisAndFutureDeleted",
        (RemovalReach::ThisAndFuture, true) => "thisAndFutureCancelledWhole",
        (RemovalReach::ThisAndFuture, false) => "thisAndFutureDeletedWhole",
    };
    key(format!("dialogs.event.{said}")).with("title", title)
}

/// The deleted occurrences that came back as `saved` was written, by their days (253):
/// those that could not be deleted again, then those Aperio deletes later.
pub fn came_back_words(saved: &Event) -> Vec<Sentence> {
    let named = |said: &str, days: &[DateTime<Utc>]| {
        (!days.is_empty()).then(|| {
            key(format!("dialogs.event.{said}"))
                .with("count", days.len() as u32)
                .with("days", days.to_vec())
        })
    };
    // Guests who were told of the save hear of the deletion too, and that asks first.
    let asks = saved.send_invitations && !saved.attendees.is_empty();
    let later = if asks {
        "deletionsLeftAsk"
    } else {
        "deletionsLeft"
    };
    [
        named("deletionsNotRestored", &saved.deletions_not_restored),
        named(later, &saved.deletions_left),
    ]
    .into_iter()
    .flatten()
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::message::spoken::say;

    fn meeting() -> Leaving {
        Leaving {
            calendar: Some(NoticeCalendar {
                supports_scheduling: true,
                ..Default::default()
            }),
            event: NoticeEvent {
                title: "Jour fixe".into(),
                attendees: vec!["bob@example.com".into()],
                ..Default::default()
            },
            series: None,
        }
    }

    fn date(leaving: Leaving) -> Leaving {
        Leaving {
            series: Some(leaving.event.clone()),
            ..leaving
        }
    }

    fn alone() -> Leaving {
        let mut leaving = meeting();
        leaving.event.attendees.clear();
        leaving
    }

    fn told_anyway() -> Leaving {
        let mut leaving = meeting();
        let calendar = leaving.calendar.as_mut().unwrap();
        calendar.always_notifies_attendees = true;
        calendar.notifier_name = Some("iCloud".into());
        leaving
    }

    fn somebody_elses() -> Leaving {
        let mut leaving = meeting();
        leaving.event.organized_elsewhere = true;
        leaving.calendar.as_mut().unwrap().invitations_reply_only = true;
        leaving
    }

    /// The ids of the questions asked, each answered with `take`'s choice, and what was
    /// agreed to. Every sentence is said in both languages on the way.
    fn asked(
        leaving: &Leaving,
        settled: Settled,
        take: &[(&str, &str)],
    ) -> (Vec<(String, Vec<String>)>, Agreed) {
        let mut answers = Answers::new();
        let mut questions = Vec::new();
        loop {
            let question = match agreed(leaving, settled, &answers) {
                Ok(agreed) => return (questions, agreed),
                Err(question) => question,
            };
            for language in ["de", "en"] {
                say(language, &question.title);
                assert!(say(language, &question.text).contains("Jour fixe"));
                for choice in &question.choices {
                    say(language, &choice.label);
                    assert!(choice.destructive);
                }
            }
            let offered: Vec<_> = question.choices.iter().map(|c| c.id.clone()).collect();
            let (_, taken) = take.iter().find(|(id, _)| *id == question.id).unwrap();
            assert!(offered.contains(&(*taken).to_owned()), "{offered:?}");
            assert!(
                answers
                    .insert(question.id.clone(), (*taken).to_owned())
                    .is_none(),
                "{} is asked twice",
                question.id
            );
            questions.push((question.id, offered));
        }
    }

    fn ids(questions: &[(String, Vec<String>)]) -> Vec<&str> {
        questions.iter().map(|(id, _)| id.as_str()).collect()
    }

    fn text(leaving: &Leaving, settled: Settled) -> String {
        let question = agreed(leaving, settled, &Answers::new()).unwrap_err();
        say("en", &question.text)
    }

    const ALL: Settled = Settled {
        reach: None,
        tells: None,
    };

    #[test]
    fn nothing_goes_without_a_question() {
        let yes = [("sure", "yes")];
        for leaving in [alone(), told_anyway(), somebody_elses()] {
            let (questions, agreed) = asked(&leaving, ALL, &yes);
            assert_eq!(ids(&questions), ["sure"]);
            assert_eq!(agreed.reach, RemovalReach::Series);
            // What its provider does anyway it is asked for as well.
            let is_told_anyway = leaving
                .calendar
                .as_ref()
                .is_some_and(|calendar| calendar.always_notifies_attendees);
            assert_eq!(agreed.tells, is_told_anyway);
        }
        assert!(text(&told_anyway(), ALL).contains("iCloud informs"));
        assert!(text(&somebody_elses(), ALL).contains("gets a decline"));
    }

    #[test]
    fn of_a_series_it_asks_how_much_first_and_then_nothing_twice() {
        for (taken, reach) in [
            ("occurrence", RemovalReach::Occurrence),
            ("this_and_future", RemovalReach::ThisAndFuture),
            ("series", RemovalReach::Series),
        ] {
            let (questions, agreed) = asked(&date(alone()), ALL, &[("reach", taken)]);
            assert_eq!(ids(&questions), ["reach"]);
            assert_eq!(
                agreed,
                Agreed {
                    reach,
                    tells: false
                }
            );

            let take = [("reach", taken), ("guests", "tell")];
            let (questions, agreed) = asked(&date(meeting()), ALL, &take);
            assert_eq!(ids(&questions), ["reach", "guests"]);
            assert_eq!(agreed, Agreed { reach, tells: true });

            // An editor knows how much; whether is asked all the same.
            let settled = Settled {
                reach: Some(reach),
                tells: None,
            };
            let (questions, agreed) = asked(&date(alone()), settled, &[("sure", "yes")]);
            assert_eq!(ids(&questions), ["sure"]);
            assert_eq!(
                agreed,
                Agreed {
                    reach,
                    tells: false
                }
            );
            let (questions, agreed) = asked(&date(told_anyway()), settled, &[("sure", "yes")]);
            assert_eq!(ids(&questions), ["sure"]);
            assert_eq!(agreed, Agreed { reach, tells: true });
        }
    }

    #[test]
    fn each_reach_has_words_of_its_own() {
        for leaving in [alone(), meeting(), told_anyway()] {
            let of = |reach| {
                let settled = Settled {
                    reach: Some(reach),
                    tells: None,
                };
                text(&date(leaving.clone()), settled)
            };
            let [one, following, all] = [
                RemovalReach::Occurrence,
                RemovalReach::ThisAndFuture,
                RemovalReach::Series,
            ]
            .map(of);
            assert!(one != following && following != all && one != all);
        }
    }

    /// Whoever is invited to one occurrence alone hears of nothing where the series goes.
    #[test]
    fn who_is_told_goes_by_what_is_deleted() {
        let mut leaving = date(meeting());
        leaving.series.as_mut().unwrap().attendees.clear();
        let take = |reach| [("reach", reach), ("guests", "tell")];
        let (questions, _) = asked(&leaving, ALL, &take("occurrence"));
        assert_eq!(ids(&questions), ["reach", "guests"]);
        for reach in ["this_and_future", "series"] {
            let (questions, agreed) = asked(&leaving, ALL, &take(reach));
            assert_eq!(ids(&questions), ["reach"]);
            assert!(!agreed.tells);
        }
    }

    /// Its provider refuses to end it early (77a).
    #[test]
    fn somebody_elses_series_is_not_cut() {
        let take = [("reach", "occurrence")];
        let (questions, _) = asked(&date(somebody_elses()), ALL, &take);
        assert_eq!(questions[0].1, ["occurrence", "series"]);
        let (questions, _) = asked(&date(alone()), ALL, &take);
        assert_eq!(questions[0].1, ["occurrence", "this_and_future", "series"]);
    }

    #[test]
    fn what_a_menu_entry_said_of_the_guests_is_not_asked_again() {
        for tells in [true, false] {
            let settled = Settled {
                reach: None,
                tells: Some(tells),
            };
            let (questions, agreed) = asked(&meeting(), settled, &[("sure", "yes")]);
            assert_eq!(ids(&questions), ["sure"]);
            assert_eq!(agreed.tells, tells);
            let take = [("reach", "series")];
            let (questions, agreed) = asked(&date(meeting()), settled, &take);
            assert_eq!(ids(&questions), ["reach"]);
            assert_eq!(agreed.tells, tells);
        }
        // Where there is no choice, it counts for nothing.
        let settled = Settled {
            reach: None,
            tells: Some(false),
        };
        let (_, agreed) = asked(&told_anyway(), settled, &[("sure", "yes")]);
        assert!(agreed.tells);
    }

    #[test]
    fn the_question_about_the_meeting_names_what_else_goes() {
        let asks = |made, tells_guests, more| {
            let meeting = MeetingAlong {
                service: "Webex",
                made,
                tells_guests,
                more,
            };
            let question = ask_meeting(meeting, "Jour fixe");
            assert_eq!(
                question
                    .choices
                    .iter()
                    .map(|choice| choice.destructive)
                    .collect::<Vec<_>>(),
                [false, true]
            );
            for language in ["de", "en"] {
                say(language, &question.text);
            }
            say("en", &question.text)
        };
        let plain = asks(true, false, 0);
        assert_ne!(plain, asks(false, false, 0));
        let whole = asks(true, true, 2);
        assert!(whole.starts_with(&plain) && whole.contains('2'), "{whole}");
        assert!(asks(true, false, 1).len() > plain.len());
    }

    #[test]
    fn what_is_said_after_tells_what_became_of_it() {
        let mut said = std::collections::BTreeSet::new();
        for reach in RemovalReach::ALL {
            for (told, cut) in [(false, false), (true, false), (false, true), (true, true)] {
                if cut && *reach != RemovalReach::ThisAndFuture {
                    continue;
                }
                for language in ["de", "en"] {
                    let words = removed_words(*reach, told, cut, "Jour fixe").into();
                    said.insert(say(language, &words));
                }
            }
        }
        assert_eq!(said.len(), 16, "{said:?}");
    }

    #[test]
    fn occurrences_that_came_back_are_named_by_their_days() {
        let mut saved: Event = serde_json::from_value(serde_json::json!({
            "id": "e", "calendar_id": "c", "title": "Jour fixe", "all_day": false,
            "start": "2027-01-04T09:00:00Z", "end": "2027-01-04T10:00:00Z",
            "description": null, "location": null, "recurrence": null,
            "attendees": ["bob@example.com"], "reminders": [], "sound": null,
            "color_label": null,
            "created_at": "2026-12-01T00:00:00Z", "updated_at": "2026-12-01T00:00:00Z",
        }))
        .unwrap();
        saved.send_invitations = false;
        assert_eq!(came_back_words(&saved), []);

        let day = |day| format!("2027-02-{day}T09:00:00Z").parse().unwrap();
        saved.deletions_not_restored = vec![day("01")];
        saved.deletions_left = vec![day("08"), day("15")];
        let said = |saved: &Event| say("en", &Message(came_back_words(saved)));
        let quiet = said(&saved);
        assert!(quiet.contains("one deleted occurrence"), "{quiet}");
        assert!(quiet.contains("back 2 deleted"), "{quiet}");
        assert!(!quiet.contains("asks you first"));
        saved.send_invitations = true;
        assert!(said(&saved).contains("asks you first"));
    }
}
