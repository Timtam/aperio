use chrono::Duration;
use serde_json::json;

use super::*;
use crate::event_zone_form::{EventZoneCalendar, EventZoneDevice};
use crate::group_carry::CopyChange;
use crate::message::spoken::say;
use crate::series_fixture::at;
use crate::written_anew::Here;
use crate::{Event, SeriesLoss, SeriesRewrite, ShiftRefusal, Zone};

fn event(title: &str, tzid: Option<&str>) -> Event {
    let start = at("2026-08-03 08:00");
    let event = json!({
        "id": "e1", "calendar_id": "c1", "title": title,
        "start": start, "end": start + Duration::minutes(30), "all_day": false,
        "tzid": tzid, "end_tzid": tzid, "reminders": [], "attendees": [],
        "created_at": "2026-01-01T00:00:00Z", "updated_at": "2026-01-01T00:00:00Z",
    });
    serde_json::from_value(event).unwrap()
}

fn titled(reach: Reach) -> CopyChange {
    change(reach, event("Runde", None))
}

fn change(reach: Reach, after: Event) -> CopyChange {
    CopyChange {
        reach,
        before: event("Standup", None),
        after,
        clock: None,
    }
}

fn asked(change: &CopyChange, others: &[Named]) -> Option<Question> {
    let every = EventZoneCalendar::default();
    let device = EventZoneDevice::default();
    let here = Here {
        zone: Zone::UTC,
        now: at("2026-07-01 12:00"),
    };
    let carrying = Carrying::new(change, (&every, &every), &device, here);
    ask_carry(&carrying, others, Ahead::default())
}

fn text(question: &Question) -> String {
    say("de", &question.text)
}

fn named(calendar: &str, other: Other) -> Named {
    Named {
        calendar: calendar.into(),
        told_by: NoticeCalendar::default(),
        other,
    }
}

fn gets(calendar: &str, write: Write, zones: ZonesTaken) -> Named {
    named(calendar, Other::Gets(Box::new(CopyGets { write, zones })))
}

fn over() -> Write {
    Write::Over {
        before: Box::new(event("Standup", None)),
        event: Box::new(event("Runde", None)),
    }
}

fn follows(calendar: &str) -> Named {
    gets(calendar, over(), ZonesTaken::AsItIs)
}

const FROM: Reach = Reach::From {
    slot: DateTime::<Utc>::UNIX_EPOCH,
};

#[test]
fn the_question_names_the_calendars_and_what_travels() {
    let question = asked(
        &titled(Reach::Whole),
        &[follows("Arbeit"), follows("Privat")],
    )
    .unwrap();
    assert_eq!(
        text(&question),
        "Diese Verabredung steht auch in Arbeit und Privat. Die Änderung (Titel) mitziehen?"
    );
    assert_eq!(say("de", &question.title), "Die anderen Kopien");
    let labels = question.choices.iter().map(|it| say("de", &it.label));
    assert_eq!(labels.collect::<Vec<_>>(), ["Mitziehen"]);
    let leave = question.leave.unwrap();
    assert_eq!(say("de", &leave), "Andere unverändert lassen");
}

/// Everything that is known before is said before.
#[test]
fn what_does_not_follow_is_named_before_you_decide() {
    let rest = Write::Rest {
        cut: at("2026-08-17 08:00"),
        head_rule: "FREQ=WEEKLY;COUNT=2".into(),
        event: Box::new(event("Runde", None)),
        changed: Vec::new(),
        lost: 2,
    };
    let stays = |why| Write::Stays(why);
    let ordinal = Stays::RuleCannotMove(ShiftRefusal::OrdinalWeekday);
    let others = [
        gets("Arbeit", rest, ZonesTaken::AsItIs),
        named("Ferien", Other::ReadOnly),
        named("Verein", Other::Theirs),
        gets("Schule", stays(Stays::NoOccurrence), ZonesTaken::AsItIs),
        gets("Chor", stays(ordinal), ZonesTaken::AsItIs),
    ];
    let said = text(&asked(&titled(FROM), &others).unwrap());
    let order = [
        "steht auch in Arbeit.",
        "Betrifft dieses und alle folgenden Vorkommen.",
        "In Arbeit gehen die Änderungen an 2 einzeln geänderten Terminen verloren.",
        "Die Kopie in Ferien kann nicht geändert werden — dieser Kalender ist nur lesbar.",
        "Die Kopie in Verein kann nicht geändert werden — sie organisiert jemand anderes.",
        "Die Kopie in Schule hat ab dieser Stelle keinen Termin mehr;",
        "Die Kopie in Chor bleibt, wie sie ist, denn ihre Wiederholung kann nicht",
        "Die Änderung (Titel) mitziehen?",
    ];
    let mut from = 0;
    for part in order {
        let at = said[from..].find(part);
        from += at.unwrap_or_else(|| panic!("{part:?} in {said}"));
    }
}

/// Where you can choose whether the guests hear of it, that is a choice of its own, for all
/// copies at once; where you cannot, it is said.
#[test]
fn the_guests_of_a_copy_count_before_it_follows() {
    let told_by = |always, name: &str| NoticeCalendar {
        supports_scheduling: true,
        always_notifies_attendees: always,
        notifier_name: Some(name.into()),
        ..NoticeCalendar::default()
    };
    let with_guest = |calendar: &str, told_by| {
        let invited = Event {
            attendees: vec!["bob@example.com".into()],
            ..event("Runde", None)
        };
        let write = Write::Over {
            before: Box::new(event("Standup", None)),
            event: Box::new(invited),
        };
        Named {
            told_by,
            ..gets(calendar, write, ZonesTaken::AsItIs)
        }
    };
    let ask = |others: &[Named]| asked(&titled(Reach::Whole), others).unwrap();
    let labels = |question: &Question| {
        let labels = question.choices.iter().map(|it| say("de", &it.label));
        labels.collect::<Vec<_>>()
    };
    let answered = |question: &Question, which: usize| {
        let id = question.choices[which].id.clone();
        let answers = Answers::from([(question.id.clone(), id)]);
        assert!(question.is_agreed(&answers));
        tells_guests(question, &answers)
    };

    let icloud = with_guest("Privat", told_by(true, "iCloud"));
    let always = ask(std::slice::from_ref(&icloud));
    let said = "Privat: iCloud informiert die Teilnehmer über jede Änderung. Die Änderung (Titel)";
    assert!(text(&always).contains(said), "{}", text(&always));
    assert_eq!(labels(&always), ["Mitziehen"]);
    assert!(!answered(&always, 0), "there is nothing to choose");

    let google = with_guest("Arbeit", told_by(false, "Google"));
    let both = ask(&[google, icloud, follows("Verein")]);
    let said = text(&both);
    assert!(said.contains("Privat: iCloud informiert"), "{said}");
    assert!(
        said.contains("In Arbeit sind Teilnehmer eingetragen. Die Änderung (Titel) mitziehen?"),
        "{said}"
    );
    let choices = [
        "Mitziehen & Teilnehmer benachrichtigen",
        "Ohne Benachrichtigung mitziehen",
    ];
    assert_eq!(labels(&both), choices);
    assert!(answered(&both, 0));
    assert!(!answered(&both, 1));
    // A calendar that tells nobody has none to speak of.
    let local = with_guest("Arbeit", NoticeCalendar::default());
    assert!(!text(&ask(&[local])).contains("Teilnehmer"));
}

/// Somebody may be invited to a changed occurrence alone.
#[test]
fn a_changed_occurrence_that_goes_along_has_guests_too() {
    let invited = Event {
        attendees: vec!["bob@example.com".into()],
        ..event("Runde", None)
    };
    let rest = |changed| CopyGets {
        write: Write::Rest {
            cut: at("2026-08-17 08:00"),
            head_rule: "FREQ=WEEKLY;COUNT=2".into(),
            event: Box::new(event("Runde", None)),
            changed,
            lost: 0,
        },
        zones: ZonesTaken::AsItIs,
    };
    let offers = NoticeCalendar {
        supports_scheduling: true,
        ..NoticeCalendar::default()
    };
    assert_eq!(rest(vec![invited]).notice(&offers), AttendeeNotice::Offer);
    assert_eq!(rest(Vec::new()).notice(&offers), AttendeeNotice::None);
}

/// Nobody is interrupted only to hear that a calendar is read-only.
#[test]
fn nothing_is_asked_where_nothing_can_follow() {
    let unread = [
        named("Ferien", Other::ReadOnly),
        named("Verein", Other::Theirs),
    ];
    assert_eq!(asked(&titled(Reach::Whole), &unread), None);
    let has_it = [gets("Arbeit", Write::Nothing, ZonesTaken::AsItIs)];
    assert_eq!(asked(&titled(Reach::Whole), &has_it), None);
    let same = change(Reach::Whole, event("Standup", None));
    assert_eq!(asked(&same, &[follows("Arbeit")]), None);

    // It takes place at another time from here on: that is worth it.
    let away = change(Reach::Whole, event("Standup", Some("America/New_York")));
    let question = asked(&away, &unread).unwrap();
    assert!(question.choices.is_empty());
    let said = text(&question);
    assert!(
        said.starts_with("Keine Kopie kann die Änderung bekommen."),
        "{said}"
    );
    let leave = question.leave.unwrap();
    assert_eq!(say("de", &leave), "Schließen");
}

#[test]
fn a_zone_is_named_by_its_city_and_the_reason_with_it() {
    let away = change(Reach::Whole, event("Standup", Some("America/New_York")));
    let why = ZoneRefused {
        reason: ZoneCarryRefusal::ZoneNotStorable,
        rule: None,
    };
    let refused = ZonesTaken::Refused {
        why,
        times_stay: false,
    };
    let others = [
        gets("Arbeit", over(), ZonesTaken::Taken { days: -1 }),
        gets("Privat", Write::Nothing, refused),
    ];
    assert_eq!(
        text(&asked(&away, &others).unwrap()),
        "Diese Verabredung steht auch in Arbeit. In Arbeit liegen die Termine danach einen Tag \
         früher. Die Kopie in Privat bekommt die Zeitzone nicht: dieser Kalender kann die \
         Zeitzone New York nicht speichern. Die Änderung (Zeitzone: New York) mitziehen?"
    );
}

#[test]
fn a_loss_is_asked_about_once_for_all() {
    let loss = SeriesLoss::new(SeriesRewrite::Slot, 2, 0);
    let question = ask_losses(&[("Arbeit".into(), loss)]);
    let said = text(&question);
    assert!(said.contains("Arbeit: "), "{said}");
    assert!(said.ends_with("Trotzdem übertragen?"), "{said}");
    assert_eq!(question.id, LossAccepted::QUESTION);
}

/// What is said of each copy has its calendar, and every sentence its words.
#[test]
fn every_outcome_has_its_words() {
    let day = at("2026-08-17 08:00");
    let reason = || Message::from(words_of_a_reason());
    for said in [
        CopySaid::Failed(reason()),
        CopySaid::Kept,
        CopySaid::LosesMore(2),
        CopySaid::CutUnsure(day),
        CopySaid::RestMayStand(day),
        CopySaid::RestUnsure(day, reason()),
        CopySaid::Twice(day),
        CopySaid::OwnUnsure(day, reason()),
        CopySaid::Also(words_of_a_reason()),
    ] {
        for language in ["de", "en"] {
            let line = say(language, &said.clone().words("Arbeit").into());
            assert!(line.contains("Arbeit"), "{line}");
        }
    }
    assert_eq!(done_words(0), Message::default());
    assert_eq!(say("de", &done_words(2)), "2 Kopien aktualisiert.");
    let report = ask_again(done_words(1), true);
    assert_eq!(report.choices.len(), 1);
    assert!(ask_again(done_words(1), false).choices.is_empty());
}

fn words_of_a_reason() -> Sentence {
    crate::message::words("der Server ist beschäftigt")
}
