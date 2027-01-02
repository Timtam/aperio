//! What an editor holds, saved ([`crate::event_edit`]): what is asked before, what is
//! written then, and what is said after. This device is in Berlin.

use cal_core::event_edit::{EditedEvent, EditedRepeat, RuleSet};
use cal_core::event_zone_form::EditScope;
use cal_core::file_import::ImportedEvent;
use cal_core::import_into::FromFile;
use cal_core::message::spoken::say;
use cal_core::outcome::Stands;
use cal_core::question::{Question, Said, Step};
use cal_core::save_question::{Held, ImportedAs, OnUtc};
use cal_core::{InvitationImport, Reminder, ReminderKind};

use super::removal::{august, done, mondays, row_of, yes};
use super::*;
use crate::event_anew::EventMoves;
use crate::event_edit::{EventSaved, EventToSave, OpenedEvent, WrittenPart};

/// `event` in an editor, nothing changed yet.
fn edited(event: &Event) -> EditedEvent {
    let rule = event.recurrence.as_ref().map(|it| it.rrule.clone());
    EditedEvent {
        calendar_id: event.calendar_id.clone(),
        title: event.title.clone(),
        location: event.location.clone().unwrap_or_default(),
        description: event.description.clone().unwrap_or_default(),
        start: event.start,
        end: event.end,
        all_day: event.all_day,
        tzid: event.tzid.clone(),
        end_tzid: event.end_tzid.clone(),
        typed_in: None,
        repeat: EditedRepeat {
            rrule: rule,
            ..EditedRepeat::default()
        },
        color_label: event.color_label.clone(),
        reminders: event.reminders.clone(),
        attendees: event.attendees.clone(),
        notify: true,
        by_file: event.invites_by_file,
    }
}

fn to_save(opened: Option<OpenedEvent>, edited: EditedEvent) -> EventToSave {
    EventToSave {
        opened,
        edited,
        use_calendar_defaults: false,
        private_reminders: None,
        on_utc: None,
        from_file: None,
        device: Some("Europe/Berlin".into()),
        language: "de".into(),
    }
}

/// A new event of "cal-a", "Chor" on the 5th.
fn new() -> EventToSave {
    let chor = Event {
        title: " Chor ".into(),
        start: august(5, 18),
        end: august(5, 20),
        ..event("", "cal-a")
    };
    to_save(None, edited(&chor))
}

/// `event` opened, and `changed` there.
pub(super) fn of(event: &Event, change: impl FnOnce(&mut EditedEvent)) -> EventToSave {
    let mut edited = edited(event);
    change(&mut edited);
    let opened = OpenedEvent {
        shown: event.clone(),
        occurrence: None,
        series: None,
        scope: EditScope::Series,
    };
    to_save(Some(opened), edited)
}

/// The date of [`mondays`] on that day opened, meant for `scope`, and changed there.
pub(super) fn of_date(
    day: u32,
    scope: EditScope,
    change: impl FnOnce(&mut EditedEvent),
) -> EventToSave {
    let shown = Event {
        start: august(day, 8),
        end: august(day, 9),
        ..mondays()
    };
    let mut save = of(&shown, change);
    let opened = save.opened.as_mut().unwrap();
    opened.occurrence = Some(august(day, 8));
    opened.series = Some(mondays());
    opened.scope = scope;
    save
}

pub(super) fn renamed(edited: &mut EditedEvent) {
    edited.title = "Plenum".into();
}

fn into_b(edited: &mut EditedEvent) {
    edited.calendar_id = "cal-b".into();
}

fn ten_before() -> Reminder {
    Reminder {
        kind: ReminderKind::Relative { minutes_before: 10 },
        sound: None,
    }
}

impl Office {
    async fn save(&self, save: &EventToSave, answers: &[(&str, &str)]) -> Step<EventSaved> {
        let EventMeetings { reads, writes } = self.meetings();
        let moves = EventMoves { reads, writes };
        let mut said = Said::default();
        for (id, choice) in answers {
            if *id != "save" {
                said.answers.insert((*id).into(), (*choice).into());
                continue;
            }
            let Step::Ask(question) = moves.save(save, &said).await else {
                panic!("it asks nothing")
            };
            said.answers.extend(yes(&question));
        }
        said.go = true;
        moves.save(save, &said).await
    }

    /// What became of it, and what was said.
    pub(super) async fn saved(
        &self,
        save: &EventToSave,
        answers: &[(&str, &str)],
    ) -> (String, EventSaved) {
        let saved = done(self.save(save, answers).await);
        (say("de", &saved.outcome.said), saved)
    }

    /// The question before it. Nothing is written yet.
    async fn asks_first(&self, save: &EventToSave) -> Question {
        match self.save(save, &[]).await {
            Step::Ask(question) => {
                assert!(self.provider.asked().is_empty());
                question
            }
            step => panic!("it asks nothing: {step:?}"),
        }
    }

    pub(super) fn made(&self) -> NewEvent {
        self.provider.made.lock().unwrap().remove(0)
    }

    pub(super) fn written(&self) -> Event {
        self.provider.changed.lock().unwrap().remove(0)
    }

    /// The events with reminders only Aperio knows.
    fn ringing(&self) -> Vec<String> {
        tied(&self.store).1
    }
}

const YES: &[(&str, &str)] = &[("save", "yes")];

#[tokio::test]
async fn a_new_event_goes_into_its_calendar() {
    let office = Office::holding(&[], Provider::default());
    let mut chor = new();
    chor.private_reminders = Some(vec![ten_before()]);
    let (words, saved) = office.saved(&chor, &[]).await;
    assert_eq!(words, "Chor hinzugefügt.");
    assert_eq!(saved.outcome.stands, Stands::Whole);
    assert!(!saved.notice && !saved.may_stand);
    assert_eq!(office.provider.asked(), ["create Chor in cal-a, 0 rows"]);
    assert_eq!(office.ringing(), ["cal-a made"]);
    let written = saved.written.unwrap();
    assert_eq!(written.part, WrittenPart::New);
    assert_eq!(written.saved.id, "made");
    assert_eq!(written.stood, None);
}

#[tokio::test]
async fn what_its_calendar_does_not_keep_is_asked_once() {
    let office = Office::holding(&[], Provider::default());
    let mut chor = new();
    chor.on_utc = Some(OnUtc {
        zone: "Europe/Berlin".into(),
        waits: false,
    });
    let question = office.asks_first(&chor).await;
    assert_eq!(question.id, "save");
    assert_eq!(say("de", &question.title), "Trotzdem speichern?");
    let text = say("de", &question.text);
    assert!(
        text.contains("kann die Zeitzone Berlin nicht speichern"),
        "{text}"
    );
    let (words, _) = office.saved(&chor, YES).await;
    assert_eq!(words, "Chor hinzugefügt.");
}

/// A reminder its calendar has already is none that is lost. One that comes to it is.
#[tokio::test]
async fn a_reminder_that_stands_there_is_not_asked_about_again() {
    let by_mail = |minutes_before| Reminder {
        kind: ReminderKind::Email { minutes_before },
        sound: None,
    };
    let standup = Event {
        reminders: vec![by_mail(10)],
        ..event("ev-1", "cal-a")
    };
    let office = Office::holding(std::slice::from_ref(&standup), Provider::default());
    let another = of(&standup, |it| it.reminders.push(by_mail(60)));
    let question = office.asks_first(&another).await;
    let text = say("de", &question.text);
    assert!(text.contains("Eine Erinnerung per E-Mail"), "{text}");
    let (words, _) = office.saved(&of(&standup, renamed), &[]).await;
    assert_eq!(words, "Plenum gespeichert.");
    assert_eq!(office.written().reminders, [by_mail(10)]);
}

#[tokio::test]
async fn an_event_is_written_over_what_was_opened() {
    let standup = event("ev-1", "cal-a");
    let office = Office::holding(std::slice::from_ref(&standup), Provider::default());
    let (words, saved) = office.saved(&of(&standup, renamed), &[]).await;
    assert_eq!(words, "Plenum gespeichert.");
    assert_eq!(office.provider.asked(), ["update ev-1 in cal-a"]);
    assert_eq!(office.written().title, "Plenum");
    let written = saved.written.unwrap();
    assert_eq!(written.part, WrittenPart::Whole);
    assert_eq!(written.stood.unwrap().title, "Standup");
}

/// Whoever saves is not told a second time where it stands: the editor goes on.
#[tokio::test]
async fn into_another_calendar_it_goes_as_a_whole() {
    let standup = event("ev-1", "cal-a");
    let office = Office::holding(std::slice::from_ref(&standup), Provider::default());
    tie(&office.store, "cal-a", "ev-1");
    let mut there = of(&standup, into_b);
    there.private_reminders = Some(vec![ten_before()]);
    let (words, _) = office.saved(&there, &[]).await;
    assert_eq!(words, "Standup gespeichert.");
    let created = "create Standup in cal-b, 0 rows";
    assert_eq!(office.provider.asked(), [created, "delete ev-1 in cal-a"]);
    assert_eq!(office.ringing(), ["cal-b made"]);

    // It is marked cancelled, and stands there as if it took place.
    let cancelled = Event {
        cancelled: true,
        ..standup
    };
    let office = Office::holding(std::slice::from_ref(&cancelled), Provider::default());
    let there = of(&cancelled, into_b);
    let question = office.asks_first(&there).await;
    let text = say("de", &question.text);
    assert!(text.starts_with("Dieser Termin ist abgesagt."), "{text}");
    office.saved(&there, YES).await;
    assert_eq!(office.provider.asked().len(), 2);
}

/// By the calendar's word, or because it stands there changed already (79b).
#[tokio::test]
async fn one_occurrence_is_saved_where_its_series_holds_it() {
    let keeps = Office::holding(&[mondays()], Provider::default());
    keeps.list(["cal-a", "cal-b"].map(|id| Calendar {
        stores_occurrence_exceptions: true,
        ..calendar(id)
    }));
    let (words, saved) = keeps
        .saved(&of_date(17, EditScope::Occurrence, renamed), &[])
        .await;
    assert_eq!(words, "Plenum gespeichert.");
    let id = override_id("ev-1", august(17, 8));
    assert_eq!(keeps.provider.asked(), [format!("update {id} in cal-a")]);
    let there = keeps.written();
    assert_eq!((there.start, there.recurrence), (august(17, 8), None));
    let written = saved.written.unwrap();
    assert_eq!(written.part, WrittenPart::Occurrence);
    assert_eq!(written.occurrence, Some(august(17, 8)));

    let office = Office::holding(&[mondays(), row_of(17)], Provider::default());
    let mut row = of(&row_of(17), renamed);
    let opened = row.opened.as_mut().unwrap();
    opened.occurrence = Some(august(17, 8));
    opened.scope = EditScope::Occurrence;
    office.saved(&row, &[]).await;
    assert_eq!(office.provider.asked(), [format!("update {id} in cal-a")]);
}

/// Exchange keeps no occurrence on or past its neighbour: you say whether it leaves its
/// series for that.
#[tokio::test]
async fn an_occurrence_its_series_cannot_hold_there_asks_whether_it_leaves() {
    let crosses = Provider {
        crosses: true,
        ..Provider::default()
    };
    let office = Office::holding(&[mondays()], crosses);
    office.list(["cal-a", "cal-b"].map(|id| Calendar {
        stores_occurrence_exceptions: true,
        ..calendar(id)
    }));
    let onto_the_next = |edited: &mut EditedEvent| {
        (edited.start, edited.end) = (august(24, 8), august(24, 9));
    };
    let mut save = of_date(17, EditScope::Occurrence, onto_the_next);
    save.private_reminders = Some(vec![ten_before()]);
    let question = match office.save(&save, &[]).await {
        Step::Ask(question) => question,
        step => panic!("it asks nothing: {step:?}"),
    };
    assert_eq!(question.id, "leaves_series");
    let text = say("de", &question.text);
    assert!(text.ends_with("ein eigener Termin werden?"), "{text}");
    office.provider.asked();
    let (_, saved) = office.saved(&save, &[("leaves_series", "yes")]).await;
    let asked = office.provider.asked();
    let skipped = "skip ev-1 in cal-a on 2026-08-17";
    assert_eq!(asked, ["create Standup in cal-a, 0 rows", skipped]);
    assert_eq!(saved.written.unwrap().part, WrittenPart::OfItsOwn);
    assert_eq!(office.ringing(), ["cal-a made"]);
}

#[tokio::test]
async fn elsewhere_one_occurrence_becomes_an_event_of_its_own() {
    let office = Office::holding(&[mondays()], Provider::default());
    let mut one = of_date(17, EditScope::Occurrence, renamed);
    one.private_reminders = Some(vec![ten_before()]);
    let (words, saved) = office.saved(&one, &[]).await;
    assert_eq!(words, "Plenum gespeichert.");
    let asked = office.provider.asked();
    let skipped = "skip ev-1 in cal-a on 2026-08-17";
    assert_eq!(asked, ["create Plenum in cal-a, 0 rows", skipped]);
    assert_eq!(office.made().recurrence, None);
    assert_eq!(office.ringing(), ["cal-a made"]);
    assert_eq!(saved.written.unwrap().part, WrittenPart::OfItsOwn);
}

#[tokio::test]
async fn from_one_on_the_series_is_cut() {
    let stands = Provider {
        stands: Some(mondays()),
        ..Provider::default()
    };
    let office = Office::holding(&[mondays()], stands);
    let rest = of_date(17, EditScope::ThisAndFuture, renamed);
    let (words, saved) = office.saved(&rest, &[]).await;
    assert_eq!(words, "Plenum gespeichert.");
    assert!(!saved.notice);
    let asked = office.provider.asked();
    assert_eq!(
        asked,
        ["create Plenum in cal-a, 0 rows", "update ev-1 in cal-a"]
    );
    let made = office.made();
    assert_eq!(made.start, august(17, 8));
    assert_eq!(made.recurrence.unwrap().rrule, "FREQ=WEEKLY;BYDAY=MO");
    let head = office.written();
    assert_eq!(head.title, "Standup");
    assert!(head.recurrence.unwrap().rrule.contains("UNTIL=2026081"));
    let written = saved.written.unwrap();
    assert_eq!(written.part, WrittenPart::Rest);
    assert_eq!(written.stood.unwrap().start, august(17, 8));
    assert_eq!(written.head.unwrap().id, "ev-1");
}

/// Nothing is shown before it, so that is the series itself (118).
#[tokio::test]
async fn from_its_first_on_the_series_itself_is_written() {
    let stands = Provider {
        stands: Some(mondays()),
        ..Provider::default()
    };
    let office = Office::holding(&[mondays()], stands);
    let all = of_date(3, EditScope::ThisAndFuture, renamed);
    let (words, saved) = office.saved(&all, &[]).await;
    assert!(
        words.starts_with("„Plenum\" wurde geändert. Davor war"),
        "{words}"
    );
    assert_eq!(office.provider.asked(), ["update ev-1 in cal-a"]);
    assert_eq!(saved.written.unwrap().part, WrittenPart::FromFirst);
}

/// As a save of the whole of it does.
#[tokio::test]
async fn from_its_first_on_it_waits_for_its_provider() {
    let offline = Provider {
        unreached: &["read", "update"],
        ..Provider::default()
    };
    let office = Office::holding(&[mondays()], offline);
    let all = of_date(3, EditScope::ThisAndFuture, renamed);
    let (words, saved) = office.saved(&all, &[]).await;
    assert_eq!(saved.outcome.stands, Stands::Whole, "{words}");
    assert_eq!(office.listed(OperationKind::EditEvent).len(), 1);
}

/// Its account moves it with all that is of it, so nothing is lost by it.
#[tokio::test]
async fn from_its_first_on_an_invitation_moves_as_it_is() {
    let invites = Event {
        invites_by_file: true,
        cancelled: true,
        ..mondays()
    };
    let moves = Provider {
        moves: true,
        stands: Some(invites.clone()),
        apart: vec![row_of(17)],
        ..Provider::default()
    };
    let office = Office::holding(&[invites.clone(), row_of(17)], moves);
    let mut all = of_date(3, EditScope::ThisAndFuture, into_b);
    let opened = all.opened.as_mut().unwrap();
    opened.series = Some(invites.clone());
    opened.shown = invites;
    all.edited.by_file = true;
    let (words, saved) = office.saved(&all, &[]).await;
    assert_eq!(saved.outcome.stands, Stands::Whole, "{words}");
    let asked = office.provider.asked();
    assert_eq!(asked[0], "move ev-1 from cal-a to cal-b", "{asked:?}");
}

/// What was moved at one occurrence moves all of them, and the rule with it.
#[tokio::test]
async fn a_series_opened_at_an_occurrence_moves_as_that_did() {
    let office = Office::holding(&[mondays()], Provider::default());
    let to_tuesday = |edited: &mut EditedEvent| {
        (edited.start, edited.end) = (august(18, 9), august(18, 10));
    };
    let (_, saved) = office
        .saved(&of_date(17, EditScope::Series, to_tuesday), &[])
        .await;
    let there = office.written();
    assert_eq!((there.start, there.end), (august(4, 9), august(4, 10)));
    assert_eq!(there.recurrence.unwrap().rrule, "FREQ=WEEKLY;BYDAY=TU");
    assert_eq!(saved.written.unwrap().part, WrittenPart::Whole);
}

/// Only its provider knows, so it is asked after that turned the save away (243-253).
#[tokio::test]
async fn occurrences_a_save_would_lose_are_asked_about() {
    let loses = Provider {
        loses: true,
        ..Provider::default()
    };
    let office = Office::holding(&[mondays()], loses);
    let save = of(&mondays(), renamed);
    let question = match office.save(&save, &[]).await {
        Step::Ask(question) => question,
        step => panic!("it asks nothing: {step:?}"),
    };
    assert_eq!(question.id, "loss");
    office.provider.asked();
    let (words, _) = office.saved(&save, &[("loss", "yes")]).await;
    assert_eq!(words, "Plenum gespeichert.");
    assert!(office.written().accepts_exception_loss);
}

/// Elsewhere it is made anew, where its changed occurrences do not go.
#[tokio::test]
async fn a_series_that_goes_elsewhere_says_what_stays_behind() {
    let stands = Provider {
        stands: Some(mondays()),
        apart: vec![row_of(17)],
        ..Provider::default()
    };
    let office = Office::holding(&[mondays(), row_of(17)], stands);
    let mut set = of(&mondays(), into_b);
    // Set at another start, all of it moves, and nothing changed fits there any more.
    set.edited.repeat.set = Some(RuleSet {
        at: august(4, 8),
        all_day: false,
    });
    let question = office.asks_first(&set).await;
    let text = say("de", &question.text);
    assert!(text.contains("einzeln geänderter Termin"), "{text}");
}

#[tokio::test]
async fn an_event_that_is_only_shown_writes_what_aperio_keeps() {
    let mut standup = event("ev-1", "cal-a");
    standup.title = String::new();
    let office = Office::holding(std::slice::from_ref(&standup), Provider::default());
    office.list(["cal-a", "cal-b"].map(|id| Calendar {
        read_only: true,
        ..calendar(id)
    }));
    let mut save = of(&standup, |edited| edited.location = "Aula".into());
    save.private_reminders = Some(vec![ten_before()]);
    let (_, saved) = office.saved(&save, &[]).await;
    assert_eq!(saved.outcome.stands, Stands::Whole);
    assert_eq!(saved.written, None);
    assert!(office.provider.asked().is_empty());
    assert_eq!(office.ringing(), ["cal-a ev-1"]);
}

/// Somebody else's meeting takes your own reminders, and none of the fields (77a).
#[tokio::test]
async fn a_locked_invitation_takes_your_reminders_only() {
    let theirs = Event {
        organized_elsewhere: true,
        attendees: vec!["me@example.com".into()],
        ..event("ev-1", "cal-a")
    };
    let office = Office::holding(std::slice::from_ref(&theirs), Provider::default());
    office.list(["cal-a", "cal-b"].map(|id| Calendar {
        invitations_reply_only: true,
        ..calendar(id)
    }));
    let save = of(&theirs, |edited| {
        edited.title = "Meins".into();
        edited.reminders = vec![ten_before()];
    });
    let (words, _) = office.saved(&save, &[]).await;
    assert_eq!(words, "Standup gespeichert.");
    let there = office.written();
    assert_eq!(there.title, "Standup");
    assert_eq!(there.reminders, [ten_before()]);
}

#[tokio::test]
async fn a_calendar_that_can_only_be_read_takes_nothing() {
    let standup = event("ev-1", "cal-a");
    let office = Office::holding(std::slice::from_ref(&standup), Provider::default());
    office.list([
        calendar("cal-a"),
        Calendar {
            read_only: true,
            ..calendar("cal-b")
        },
    ]);
    match office.save(&of(&standup, into_b), &[]).await {
        Step::Refused { why } => {
            let why = say("de", &why);
            assert!(
                why.contains("Aperio kann „Cal cal-b“ nicht bearbeiten"),
                "{why}"
            );
        }
        step => panic!("it is not turned away: {step:?}"),
    }
    assert!(office.provider.asked().is_empty());
}

/// Whether saving again could make a second one is what the editor has to know.
#[tokio::test]
async fn a_save_that_failed_says_whether_it_may_stand() {
    let refuses = Provider {
        refused: &["create"],
        ..Provider::default()
    };
    let (_, saved) = Office::holding(&[], refuses).saved(&new(), &[]).await;
    assert_eq!(saved.outcome.stands, Stands::Nothing);
    assert!(!saved.may_stand && !saved.notice);

    // One whose answer got lost, and that cannot wait until its calendar was read.
    let loses = || Provider {
        lost: &["create"],
        ..Provider::default()
    };
    let by_file = |edited: &mut EditedEvent| {
        edited.attendees = vec!["ada@example.com".into()];
        edited.by_file = true;
    };
    let mut created = new();
    by_file(&mut created.edited);
    let stored = Event {
        title: "Chor".into(),
        ..event("ev-1", "cal-a")
    };
    let moved = of(&stored, |edited| {
        by_file(edited);
        into_b(edited);
    });
    for (save, stored) in [(created, vec![]), (moved, vec![stored])] {
        let office = Office::holding(&stored, loses());
        office.list(["cal-a", "cal-b"].map(|id| Calendar {
            invites_by_file: true,
            ..calendar(id)
        }));
        let (words, saved) = office.saved(&save, &[]).await;
        assert!(
            words.starts_with("Ob „Chor“ im Kalender angekommen ist, ist unklar, denn die Verb"),
            "{words}"
        );
        assert_eq!(saved.outcome.stands, Stands::Partly);
        assert!(saved.may_stand && saved.notice);
    }
}

/// Cut from the 17th on at a provider that fails so, invited by file: nothing of it can wait
/// until its answer comes. What was said, and what became of it.
async fn cuts(provider: Provider) -> (String, EventSaved) {
    let by_file = Event {
        invites_by_file: true,
        attendees: vec!["ada@example.com".into()],
        ..mondays()
    };
    let stands = Some(by_file.clone());
    let provider = Provider { stands, ..provider };
    let office = Office::holding(std::slice::from_ref(&by_file), provider);
    office.list(["cal-a", "cal-b"].map(|id| Calendar {
        invites_by_file: true,
        ..calendar(id)
    }));
    let mut rest = of_date(17, EditScope::ThisAndFuture, |edited| {
        renamed(edited);
        edited.attendees.clone_from(&by_file.attendees);
        edited.by_file = true;
    });
    let opened = rest.opened.as_mut().unwrap();
    for event in [&mut opened.shown, opened.series.as_mut().unwrap()] {
        event.attendees.clone_from(&by_file.attendees);
        event.invites_by_file = true;
    }
    office.saved(&rest, &[]).await
}

/// Two series may stand from there on, and saving again would make a third.
#[tokio::test]
async fn a_new_part_that_may_stand_beside_the_old_series_is_said() {
    let made_twice = Provider {
        refused: &["update"],
        lost: &["delete"],
        ..Provider::default()
    };
    let nobody_knows = Provider {
        lost: &["create"],
        ..Provider::default()
    };
    let not_deleted = "die neue ließ sich nicht wieder löschen";
    let unclear = "Ob die neue Serie angelegt wurde, ist unklar";
    for (provider, why) in [(made_twice, not_deleted), (nobody_knows, unclear)] {
        let (words, saved) = cuts(provider).await;
        let twice = "ab 17. August 2026 möglicherweise doppelt";
        assert!(words.contains(twice) && words.contains(why), "{words}");
        assert_eq!(saved.outcome.stands, Stands::Partly);
        assert!(saved.may_stand && saved.notice);
        assert_eq!(saved.written, None);
    }
}

/// The new part stands, whatever became of the old one: it is saved, and goes to the group.
#[tokio::test]
async fn a_cut_without_an_answer_leaves_the_new_part() {
    let (words, saved) = cuts(Provider {
        lost: &["update"],
        ..Provider::default()
    })
    .await;
    assert!(
        words.contains("Ob die alte Serie jetzt davor endet"),
        "{words}"
    );
    assert_eq!(saved.outcome.stands, Stands::Partly);
    assert!(saved.notice && !saved.may_stand);
    let written = saved.written.unwrap();
    assert_eq!((written.saved.id.as_str(), written.head), ("made", None));
}

/// The old series is as it was, and the editor may try again.
#[tokio::test]
async fn a_cut_that_was_taken_back_is_a_failed_save() {
    let (_, saved) = cuts(Provider {
        refused: &["update"],
        ..Provider::default()
    })
    .await;
    assert_eq!(saved.outcome.stands, Stands::Nothing);
    assert!(!saved.may_stand && !saved.notice);
    assert_eq!(saved.written, None);
}

fn file(into: ImportedAs, held: Held) -> EventToSave {
    let from = serde_json::json!({
        "uid": "u-1", "title": "Chor", "start": august(5, 18), "end": august(5, 20),
        "all_day": false, "reminders": [], "organizer": "ada@example.com",
        "attendees": ["ada@example.com", "me@example.com"],
    });
    let event: ImportedEvent = serde_json::from_value(from).unwrap();
    let mut save = new();
    save.from_file = Some(FromFile { event, into, held });
    save
}

/// Whose it is decides who is named in it, and whether the calendar has it already under
/// which UID it goes in (I4, I6).
#[tokio::test]
async fn an_event_from_a_file_goes_in_as_what_it_is() {
    let office = || {
        let office = Office::holding(&[], Provider::default());
        office.list(["cal-a", "cal-b"].map(|id| Calendar {
            invitation_import: InvitationImport::Kept,
            ..calendar(id)
        }));
        office
    };
    let theirs = office();
    let save = file(ImportedAs::Invitation, Held::No);
    theirs.saved(&save, &[]).await;
    let made = theirs.made();
    assert!(made.organized_elsewhere && made.keeps_invitation);
    // Whoever invited is no guest.
    assert_eq!(made.attendees, ["me@example.com"]);
    assert_eq!(made.uid_to_keep.as_deref(), Some("u-1"));

    let aside = office();
    let save = file(ImportedAs::SetAside, Held::No);
    let question = aside.asks_first(&save).await;
    let text = say("de", &question.text);
    assert!(
        text.starts_with("Eine Einladung von ada@example.com"),
        "{text}"
    );
    aside.saved(&save, YES).await;
    let made = aside.made();
    assert!(!made.organized_elsewhere && made.organizer.is_none());

    let copy = office();
    let save = file(ImportedAs::New, Held::Yes);
    let question = copy.asks_first(&save).await;
    let text = say("de", &question.text);
    assert!(
        text.starts_with("Dieser Termin steht schon in „Cal cal-a“."),
        "{text}"
    );
    copy.saved(&save, YES).await;
    let made = copy.made();
    assert_eq!(made.uid_to_keep, None);
    assert_eq!(made.organizer.as_deref(), Some("ada@example.com"));
}
