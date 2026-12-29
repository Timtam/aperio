use cal_core::attendee::MailTo;
use cal_core::booked_meeting::{BookedMeeting, MeetingField};
use cal_core::contact_diff::ContactField;
use cal_core::event_change::EventPart;
use cal_core::message::spoken;
use cal_core::operation::{Hold, OperationKind as K, OperationState as S};
use cal_core::reminder_words::ItemKind;
use cal_core::{Contact, Event, Task, WriteError};
use serde::de::DeserializeOwned;
use serde_json::{json, Value};

use super::*;
use crate::operations::{
    OldSeries, PendingAccount, PendingEdit, PendingNews, PendingOrigin, SeriesSince as Since,
};

// ── What the tests speak of ─────────────────────────────────────────────────

const KINDS: [K; 14] = [
    K::CreateTask,
    K::EditTask,
    K::DeleteTask,
    K::NextTurn,
    K::TurnRecord,
    K::CreateContact,
    K::EditContact,
    K::DeleteContact,
    K::CreateEvent,
    K::EditEvent,
    K::DeleteEvent,
    K::AnswerEvent,
    K::EditMeeting,
    K::DeleteMeeting,
];
const WHERE: &str = "Mehr dazu in den Einstellungen unter „Ausstehende Änderungen“.";

fn at(text: &str) -> DateTime<Utc> {
    text.parse().unwrap()
}

/// So many hours into the day of the tests, which is said without that.
fn ms(hour: i64) -> i64 {
    at("2026-12-24T00:00:00Z").timestamp_millis() + hour * 3_600_000
}

/// `base` with the fields of `over` in it.
fn made<T: DeserializeOwned>(mut base: Value, over: Value) -> T {
    for (field, value) in over.as_object().unwrap() {
        base[field] = value.clone();
    }
    serde_json::from_value(base).unwrap()
}

fn a_task(over: Value) -> Task {
    let task = json!({
        "id": "task-1", "list_id": "list-1", "title": "Milch kaufen", "status": "open",
        "priority": "medium", "effort": "medium", "reminders": [], "assignees": [],
        "created_at": "2026-01-01T00:00:00Z", "updated_at": "2026-01-01T00:00:00Z",
    });
    made(task, over)
}

fn a_contact(over: Value) -> Contact {
    let contact = json!({
        "id": "contact-1", "list_id": "book-1", "display_name": "Ada Lovelace",
        "emails": [], "phone_numbers": [], "urls": [], "addresses": [], "has_photo": false,
        "created_at": "2026-01-01T00:00:00Z", "updated_at": "2026-01-01T00:00:00Z",
    });
    made(contact, over)
}

/// An hour on 24 December.
fn an_event(over: Value) -> Event {
    let event = json!({
        "id": "event-1", "calendar_id": "cal-1", "title": "Zahnarzt",
        "start": "2026-12-24T09:30:00Z", "end": "2026-12-24T10:30:00Z", "all_day": false,
        "reminders": [], "attendees": [],
        "created_at": "2026-01-01T00:00:00Z", "updated_at": "2026-01-01T00:00:00Z",
    });
    made(event, over)
}

/// A meeting of which only the name is known.
fn a_meeting(over: Value) -> BookedMeeting {
    made(json!({ "id": "meeting-1", "title": "Planung" }), over)
}

fn edit<T, F>(before: T, after: Option<T>, fields: Vec<F>) -> PendingEdit<T, F> {
    PendingEdit {
        before,
        after,
        fields,
        theirs: None,
        their_fields: Vec::new(),
        can_keep_mine: false,
    }
}

type TaskEdit = PendingEdit<Task, TaskField>;
type ContactEdit = PendingEdit<Contact, ContactField>;
type EventEdit = PendingEdit<Event, EventPart>;
type MeetingEdit = PendingEdit<BookedMeeting, MeetingField>;

/// From medium to high.
fn task_edit() -> TaskEdit {
    let after = a_task(json!({ "priority": "high" }));
    edit(a_task(json!({})), Some(after), vec![TaskField::Priority])
}

/// It adds a note.
fn contact_edit() -> ContactEdit {
    let after = a_contact(json!({ "notes": "Turin" }));
    edit(a_contact(json!({})), Some(after), vec![ContactField::Notes])
}

/// It names a place.
fn event_edit() -> EventEdit {
    let after = an_event(json!({ "location": "Praxis" }));
    edit(an_event(json!({})), Some(after), vec![EventPart::Location])
}

/// Your answer to an invitation.
fn answer() -> EventEdit {
    let says = |status: &str| {
        let you = json!({ "email": "ich@example.org", "name": null, "status": status });
        an_event(json!({ "attendee_responses": [you] }))
    };
    let after = Some(says("accepted"));
    edit(says("needs-action"), after, vec![EventPart::Answer])
}

/// It takes over the new name of its event.
fn meeting_edit() -> MeetingEdit {
    let after = a_meeting(json!({ "title": "Planung Herbst" }));
    edit(a_meeting(json!({})), Some(after), vec![MeetingField::Title])
}

fn deleted<T, F>(edit: PendingEdit<T, F>) -> PendingEdit<T, F> {
    PendingEdit {
        after: None,
        fields: Vec::new(),
        ..edit
    }
}

fn of_task(edit: TaskEdit) -> Option<PendingWhat> {
    Some(PendingWhat::Task(Box::new(edit)))
}

fn of_contact(edit: ContactEdit) -> Option<PendingWhat> {
    Some(PendingWhat::Contact(Box::new(edit)))
}

fn of_event(edit: EventEdit) -> Option<PendingWhat> {
    Some(PendingWhat::Event(Box::new(edit)))
}

fn of_meeting(edit: MeetingEdit) -> Option<PendingWhat> {
    Some(PendingWhat::Meeting(Box::new(edit)))
}

/// A waiting change of the account "google".
fn change(kind: K) -> PendingChange {
    let gone = kind.is_deletion();
    let (list, item, title, what) = match kind.subject() {
        Subject::Task => {
            let what = if gone {
                deleted(task_edit())
            } else {
                task_edit()
            };
            ("list-1", "task-1", "Milch kaufen", of_task(what))
        }
        Subject::Contact => {
            let what = if gone {
                deleted(contact_edit())
            } else {
                contact_edit()
            };
            ("book-1", "contact-1", "Ada Lovelace", of_contact(what))
        }
        Subject::Event => {
            let what = match kind {
                K::AnswerEvent => answer(),
                _ if gone => deleted(event_edit()),
                _ => event_edit(),
            };
            ("cal-1", "event-1", "Zahnarzt", of_event(what))
        }
        Subject::Meeting => {
            let what = if gone {
                deleted(meeting_edit())
            } else {
                meeting_edit()
            };
            ("google::meetings", "meeting-1", "Planung", of_meeting(what))
        }
    };
    PendingChange {
        id: "change-1".into(),
        account_id: "google".into(),
        account_name: None,
        list_id: list.into(),
        item_id: Some(item.into()),
        kind,
        of_a_move: false,
        origin: None,
        since: None,
        state: S::Waiting,
        title: title.into(),
        occurrence: None,
        what,
        reason: None,
        unsure: false,
        in_part: false,
        taken_back: false,
        account_changed: false,
        mails: None,
        asks_for_mail: false,
        behind_another: false,
        of_split: false,
        old_series: None,
        hold: None,
        next_at_ms: None,
        changed_at_ms: 0,
    }
}

/// `change`, of which it asks you something.
fn asks(change: PendingChange) -> PendingChange {
    PendingChange {
        state: S::Question,
        ..change
    }
}

fn reason(what: Value) -> Option<WriteError> {
    Some(serde_json::from_value(what).unwrap())
}

/// The server refused the rest.
fn partly() -> Option<WriteError> {
    reason(json!({
        "class": "network", "leftover": "partly-saved", "step": "assignees",
        "cause": { "class": "forbidden", "refusal": "server-refused" },
    }))
}

fn from(list_id: &str, of_series: bool) -> Option<PendingOrigin> {
    Some(PendingOrigin {
        list_id: list_id.into(),
        of_series,
    })
}

fn google() -> PendingAccount {
    PendingAccount {
        account_id: "google".into(),
        paused: false,
        hold: None,
        next_at_ms: None,
    }
}

fn stopped() -> PendingAccount {
    PendingAccount {
        paused: true,
        ..google()
    }
}

fn words() -> PendingWords {
    let container = |of, id: &str, name: &str| ((of, id.to_owned()), name.to_owned());
    PendingWords {
        device: Zone::UTC,
        now: at("2026-12-24T12:00:00Z"),
        scale: PriorityScale::Three,
        names: Names {
            containers: HashMap::from([
                container(Subject::Task, "list-1", "Privat"),
                container(Subject::Task, "list-2", "Arbeit"),
                container(Subject::Event, "cal-1", "Familie"),
                container(Subject::Event, "cal-2", "Büro"),
                container(Subject::Contact, "privat", "Privat"),
                container(Subject::Contact, "arbeit", "Arbeit"),
            ]),
            sections: HashMap::from([("s1".into(), "Einkauf".into())]),
            colours: HashMap::from([("c1".into(), "Rot".into())]),
        },
    }
}

fn de(message: &Message) -> String {
    spoken::say("de", message)
}

fn list(changes: Vec<PendingChange>) -> PendingChanges {
    PendingChanges {
        accounts: vec![google()],
        changes,
    }
}

fn entry_of(change: &PendingChange, account: PendingAccount) -> PendingEntry {
    let list = PendingChanges {
        accounts: vec![account],
        changes: vec![change.clone()],
    };
    words().entry(change, &list)
}

fn entry(change: &PendingChange) -> PendingEntry {
    entry_of(change, google())
}

fn stands(change: &PendingChange) -> String {
    de(&entry(change).standing)
}

fn summary(change: &PendingChange) -> String {
    de(&entry(change).summary)
}

fn parts(change: &PendingChange) -> Vec<String> {
    entry(change).parts.iter().map(de).collect()
}

/// What giving it up costs.
fn costs(change: &PendingChange) -> String {
    de(&entry(change).can.discard.expect("it can be given up"))
}

/// Both answers to it, where it asks for one. Yours is offered.
fn answers(over: PendingChange) -> (String, String) {
    let mut change = asks(over);
    match change.what.as_mut().unwrap() {
        PendingWhat::Task(edit) => edit.can_keep_mine = true,
        PendingWhat::Contact(edit) => edit.can_keep_mine = true,
        PendingWhat::Event(edit) => edit.can_keep_mine = true,
        PendingWhat::Meeting(edit) => edit.can_keep_mine = true,
    }
    let can = entry(&change).can;
    (de(&can.keep_mine.unwrap()), de(&can.keep_theirs.unwrap()))
}

fn pair(mine: &str, theirs: &str) -> (String, String) {
    (mine.to_owned(), theirs.to_owned())
}

#[track_caller]
fn has(text: &str, part: &str) {
    assert!(text.contains(part), "{part:?} is not in {text:?}");
}

// ── Where a change stands ───────────────────────────────────────────────────

#[test]
fn it_names_what_holds_a_change_and_when_aperio_tries_again() {
    let held = |hold| {
        stands(&PendingChange {
            next_at_ms: Some(ms(15)),
            hold,
            ..change(K::EditTask)
        })
    };
    assert_eq!(
        held(Some(Hold::Busy)),
        "Noch nicht gesendet, weil der Anbieter ausgelastet ist. Nächster Versuch: 15:00."
    );
    has(&held(Some(Hold::Offline)), "nicht erreichbar");
    has(&held(Some(Hold::SignIn)), "neue Anmeldung");
    assert_eq!(held(None), "Noch nicht gesendet. Nächster Versuch: 15:00.");
    // Its account is not in the list any more.
    let alone = words().stands_now(
        "change-1",
        &PendingChanges {
            accounts: Vec::new(),
            changes: vec![change(K::EditTask)],
        },
    );
    assert_eq!(de(&alone), "Noch nicht gesendet.");
}

/// Of a day that is not today the day is said, by the clock of the device.
#[test]
fn a_time_of_another_day_is_said_with_its_day() {
    let next = |device: &str, next: &str| {
        let words = PendingWords {
            device: Zone::named(device).unwrap(),
            ..words()
        };
        let waits = PendingChange {
            next_at_ms: Some(at(next).timestamp_millis()),
            ..change(K::EditTask)
        };
        let entry = words.entry(&waits, &list(Vec::new()));
        // Said on the clock of Greenwich, like every text of a test.
        de(&entry.summary)
    };
    let today = "Aufgabe ändern, noch nicht gesendet, nächster Versuch";
    assert_eq!(
        next("UTC", "2026-12-24T23:30:00Z"),
        format!("{today} 23:30")
    );
    has(&next("UTC", "2026-12-25T00:30:00Z"), "25. Dezember 2026");
    has(
        &next("Europe/Berlin", "2026-12-24T23:30:00Z"),
        "24. Dezember 2026",
    );
}

#[test]
fn it_says_what_else_a_change_waits_for_before_that() {
    let behind = |kind, of_a_move| {
        stands(&PendingChange {
            behind_another: true,
            hold: Some(Hold::Busy),
            of_a_move,
            ..change(kind)
        })
    };
    let another = "Wartet, bis eine andere Änderung daran angekommen ist.";
    assert_eq!(behind(K::EditTask, false), another);
    // The original of a moved task goes after those of its subtasks.
    assert_eq!(
        behind(K::DeleteTask, true),
        "Wartet, bis eine andere Änderung daran oder an einer Unteraufgabe angekommen ist."
    );
    assert_eq!(behind(K::DeleteEvent, true), another);
    let held = PendingChange {
        hold: Some(Hold::Busy),
        ..change(K::EditTask)
    };
    assert_eq!(
        de(&entry_of(&held, stopped()).standing),
        "Noch nicht gesendet, weil du dieses Konto pausiert hast."
    );
}

#[test]
fn a_deletion_taken_back_is_not_sent_again() {
    let kept = |hold, next_at_ms| PendingChange {
        unsure: true,
        taken_back: true,
        hold,
        next_at_ms,
        ..change(K::DeleteTask)
    };
    assert_eq!(
        stands(&kept(None, Some(ms(15)))),
        "Du hast „Milch kaufen“ danach wieder gespeichert. Aperio sieht nach, ob die Löschung \
         schon angekommen ist, und schickt sie nicht noch einmal. Nächster Versuch: 15:00."
    );
    let sign_in = stands(&kept(Some(Hold::SignIn), None));
    has(&sign_in, "noch einmal. Der Anbieter verlangt");
    let paused = entry_of(&kept(Some(Hold::Offline), None), stopped()).standing;
    has(&de(&paused), "noch einmal. Pausiert: ");
}

#[test]
fn it_names_what_the_last_try_met_where_that_holds_nothing() {
    let met = PendingChange {
        reason: reason(json!({ "class": "network" })),
        next_at_ms: Some(ms(15)),
        ..change(K::EditTask)
    };
    assert_eq!(
        stands(&met),
        "Noch nicht gesendet, denn die Verbindung zum Anbieter ist gescheitert. \
         Nächster Versuch: 15:00."
    );
}

#[test]
fn one_that_went_out_is_never_called_not_sent() {
    let unsure = |hold, reason, account| {
        let went = PendingChange {
            unsure: true,
            hold,
            reason,
            ..change(K::EditTask)
        };
        let entry = entry_of(&went, account);
        (de(&entry.standing), de(&entry.summary))
    };
    let unclear = "Ob die letzte Anfrage angekommen ist, ist unklar. \
                   Bevor Aperio die Änderung noch einmal schickt, sieht es nach.";
    let (stands, short) = unsure(None, reason(json!({ "class": "network" })), google());
    assert_eq!(stands, unclear);
    assert_eq!(short, "Aufgabe ändern, unklar, ob angekommen");
    assert_eq!(
        unsure(Some(Hold::Offline), None, google()).0,
        format!("{unclear} Der Anbieter ist nicht erreichbar.")
    );
    let (stands, short) = unsure(Some(Hold::Offline), None, stopped());
    assert_eq!(
        stands,
        format!("{unclear} Pausiert: Aperio schickt nichts, bis du das Konto fortsetzt.")
    );
    assert_eq!(short, "Aufgabe ändern, unklar, ob angekommen, pausiert");
    let (stands, short) = unsure(None, partly(), google());
    assert_eq!(
        stands,
        "Bisher ist nur ein Teil gespeichert. \
         Aperio sieht nach, was noch fehlt, und schickt den Rest."
    );
    assert_eq!(short, "Aufgabe ändern, nur zum Teil gespeichert");
    let question = asks(PendingChange {
        unsure: true,
        ..change(K::EditTask)
    });
    assert_eq!(
        summary(&question),
        "Aufgabe ändern, wartet auf deine Entscheidung"
    );
}

#[test]
fn it_names_what_is_over_and_why_it_was_refused() {
    let over = |state, reason| {
        stands(&PendingChange {
            state,
            reason,
            changed_at_ms: ms(7),
            ..change(K::EditTask)
        })
    };
    assert_eq!(over(S::Sending, None), "Wird gerade gesendet.");
    assert_eq!(over(S::Landed, None), "Beim Anbieter angekommen: 07:00.");
    assert_eq!(
        over(S::GivenUp, None),
        "Aufgegeben, weil das Konto entfernt wurde."
    );
    assert_eq!(
        over(S::Refused, None),
        "Nicht gespeichert: Der Anbieter hat die Änderung abgelehnt."
    );
    assert_eq!(
        over(S::Refused, reason(json!({ "class": "forbidden" }))),
        "Nicht gespeichert, denn der Anbieter erlaubt es nicht."
    );
    let below = json!({ "class": "conflict", "detail": "x", "refusal": "subtasks-below" });
    assert_eq!(
        over(S::Refused, reason(below)),
        "Nicht gespeichert, denn darunter steht noch eine Unteraufgabe, und manche Anbieter \
         löschen die mit."
    );
    // Part of it stands: the reason is that of the rest.
    let some = PendingChange {
        state: S::Refused,
        reason: partly(),
        ..change(K::EditTask)
    };
    assert_eq!(
        stands(&some),
        "Nur zum Teil gespeichert, denn der Server hat es abgelehnt."
    );
    assert_eq!(summary(&some), "Aufgabe ändern, nur zum Teil gespeichert");
    assert_eq!(
        costs(&some),
        "Was der Anbieter von deiner Änderung an „Milch kaufen“ abgelehnt hat, geht verloren. \
         Was schon gespeichert ist, bleibt."
    );
}

/// A waiting change does not keep the provider's own text, and shows no hole for it.
#[test]
fn a_reason_is_whole_without_the_words_of_the_provider() {
    for why in [
        json!({ "class": "invalid_input", "refusal": "server-refused" }),
        json!({ "class": "forbidden" }),
        json!({ "class": "unsupported" }),
        json!({ "class": "network" }),
        json!({ "class": "not_found" }),
        json!({ "class": "conflict" }),
        json!({ "class": "internal" }),
    ] {
        let words = change::reason_words(&reason(why.clone()).unwrap());
        for language in ["de", "en"] {
            let said = spoken::say(language, &words);
            let is_whole = !said.trim().is_empty() && !said.trim_end().ends_with(':');
            assert!(is_whole && !said.contains('{'), "{why}: {said}");
        }
    }
}

// ── What a change asks ──────────────────────────────────────────────────────

/// The question about an edited task whose title somebody changed meanwhile.
fn contested() -> PendingChange {
    asks(PendingChange {
        what: of_task(PendingEdit {
            theirs: Some(a_task(json!({ "title": "Brot" }))),
            their_fields: vec![TaskField::Title],
            ..task_edit()
        }),
        ..change(K::EditTask)
    })
}

#[test]
fn it_asks_what_the_question_is_about() {
    has(&stands(&contested()), "Was soll gelten?");
    let deletion = PendingChange {
        kind: K::DeleteTask,
        ..contested()
    };
    has(&stands(&deletion), "trotzdem gelöscht");
    let elsewhere = |change| PendingChange {
        account_changed: true,
        ..change
    };
    let still = "Gehört diese Änderung noch dorthin?";
    has(&stands(&elsewhere(contested())), still);
    // Before all else: nobody can decide about what cannot be read.
    let unread = PendingChange {
        what: None,
        ..elsewhere(contested())
    };
    has(&stands(&unread), "andere Version von Aperio");
    // Of what is to be created there is never a copy to compare with.
    has(&stands(&asks(change(K::NextTurn))), still);
    has(&stands(&asks(elsewhere(change(K::NextTurn)))), still);
    // Of a new one something is there that may be it. Asked first is whether the account
    // is still the one.
    let fresh = asks(change(K::CreateTask));
    has(&stands(&fresh), "Soll Aperio deins trotzdem anlegen?");
    has(&stands(&elsewhere(fresh.clone())), "noch dorthin?");
    // Where Aperio cannot look for it, it says so instead of naming one it found.
    let unclear = PendingChange {
        reason: reason(json!({ "class": "unsupported" })),
        ..fresh
    };
    has(
        &stands(&unclear),
        "Aperio kann dort nicht selbst danach suchen",
    );
    // The task is not there: neither "changed there" nor "delete it anyway".
    for kind in [K::EditTask, K::DeleteTask] {
        let gone = asks(PendingChange {
            what: of_task(task_edit()),
            ..change(kind)
        });
        assert!(stands(&gone).starts_with("Aperio findet „Milch kaufen“ beim Anbieter"));
    }
}

#[test]
fn it_says_why_yours_cannot_be_kept_unless_the_question_does() {
    let why = |change: &PendingChange| entry(change).cannot_keep.as_ref().map(de);
    let elsewhere = |what, state| PendingChange {
        account_changed: true,
        what,
        state,
        ..change(K::EditTask)
    };
    assert_eq!(why(&asks(change(K::EditTask))), None);
    let gone = why(&elsewhere(of_task(task_edit()), S::Question)).unwrap();
    assert!(
        gone.starts_with("Aperio findet „Milch kaufen“ beim"),
        "{gone}"
    );
    let there = PendingEdit {
        theirs: Some(a_task(json!({}))),
        can_keep_mine: true,
        ..task_edit()
    };
    assert_eq!(why(&elsewhere(of_task(there), S::Question)), None);
    assert_eq!(why(&elsewhere(None, S::Question)), None);
    assert_eq!(why(&elsewhere(of_task(task_edit()), S::Waiting)), None);
}

#[test]
fn it_asks_about_what_became_of_a_series_that_waits_to_be_moved() {
    let of = |since| {
        asks(PendingChange {
            origin: from("c", false),
            since: Some(since),
            ..change(K::CreateEvent)
        })
    };
    let moved = "Seit du die Serie „Zahnarzt“ verschoben hast, ";
    let lost = "Das kann Aperio nicht mitnehmen. Soll die Serie trotzdem umziehen?";
    assert_eq!(
        stands(&of(Since::Gone)),
        format!(
            "{moved}ist sie aus dem alten Kalender verschwunden. \
             Soll Aperio sie im neuen Kalender trotzdem anlegen?"
        )
    );
    assert_eq!(
        stands(&of(Since::Cancelled)),
        "„Zahnarzt“ wurde im alten Kalender abgesagt, nachdem du es verschoben hast. \
         Soll es trotzdem umziehen?"
    );
    has(
        &stands(&of(Since::Times)),
        "ihre Zeiten oder ihre Wiederholung geändert.",
    );
    assert_eq!(
        stands(&of(Since::Dates(1))),
        format!(
            "{moved}wurde im alten Kalender einer ihrer Termine geändert oder gelöscht. {lost}"
        )
    );
    assert_eq!(
        stands(&of(Since::Dates(3))),
        format!("{moved}wurden im alten Kalender 3 ihrer Termine geändert oder gelöscht. {lost}")
    );
    // Asked first is whether the account is still the one. The same answer is for both.
    let elsewhere = |change| PendingChange {
        account_changed: true,
        ..change
    };
    let both = stands(&elsewhere(of(Since::Dates(3))));
    has(&both, "noch dorthin? Seit du die Serie");
    has(&both, lost);
    let plain = PendingChange {
        since: None,
        ..of(Since::Gone)
    };
    for change in [plain.clone(), of(Since::Unread)] {
        has(&stands(&change), "Soll Aperio deins trotzdem anlegen?");
        assert!(stands(&elsewhere(change)).ends_with("noch dorthin?"));
    }
    let both = pair("Trotzdem verschieben", "Nicht verschieben");
    for since in [Since::Times, Since::Cancelled, Since::Dates(2)] {
        assert_eq!(answers(of(since)), both, "{since:?}");
    }
    // One that is gone there is created here, and not moved any more.
    let anew = pair("Trotzdem anlegen", "Nicht anlegen");
    for change in [of(Since::Gone), of(Since::Unread), plain] {
        assert_eq!(answers(change), anew);
    }
}

#[test]
fn it_asks_about_what_stands_of_a_new_series_you_gave_up() {
    let plain = asks(PendingChange {
        since: Some(Since::InPart),
        in_part: true,
        ..change(K::CreateEvent)
    });
    let moved = PendingChange {
        origin: from("cal-2", false),
        ..plain.clone()
    };
    let split = PendingChange {
        of_split: true,
        ..plain.clone()
    };
    for asks in [plain, moved, split] {
        assert_eq!(
            stands(&asks),
            "Die Serie „Zahnarzt“ steht beim Anbieter erst zum Teil: Was du an einzelnen \
             Terminen geändert oder gelöscht hast, fehlt dort vielleicht noch. Soll Aperio sie \
             dort wieder löschen, oder soll sie so stehen bleiben?"
        );
        let both = pair("So stehen lassen", "Beim Anbieter löschen");
        assert_eq!(answers(asks.clone()), both);
        let said = |mine| de(&words().decided(&asks, mine, &list(Vec::new())));
        assert_eq!(
            said(true),
            "Die Serie bleibt beim Anbieter, wie sie dort steht."
        );
        assert_eq!(said(false), "Die Serie wird beim Anbieter wieder gelöscht.");
        let told = PendingChange {
            since: Some(Since::InPartTold),
            ..asks
        };
        has(&stands(&told), "bekommen sie eine Absage");
        assert_eq!(answers(told), both);
    }
}

/// Of a series that was split: its new part, or the end of the old one.
fn split(kind: K, since: Option<Since>) -> PendingChange {
    PendingChange {
        of_split: true,
        since,
        ..change(kind)
    }
}

#[test]
fn it_asks_about_what_became_of_a_series_that_waits_to_be_split() {
    let of = |since| asks(split(K::CreateEvent, Some(since)));
    let was = "Seit du die Serie „Zahnarzt“ geteilt hast, ";
    assert_eq!(
        stands(&of(Since::Gone)),
        format!(
            "{was}ist sie aus ihrem Kalender verschwunden. \
             Soll Aperio den neuen Teil trotzdem anlegen?"
        )
    );
    assert_eq!(
        stands(&of(Since::Dates(3))),
        format!(
            "{was}wurden beim Anbieter 3 der Termine geändert oder gelöscht, die jetzt zum neuen \
             Teil gehören. Das kann Aperio nicht mitnehmen. Soll Aperio die Serie trotzdem teilen?"
        )
    );
    let both = pair("Trotzdem teilen", "Nicht teilen");
    assert_eq!(answers(of(Since::Times)), both);
    let anew = pair("Trotzdem anlegen", "Nicht anlegen");
    assert_eq!(answers(of(Since::Gone)), anew);

    // The new part stands, and the old one was not cut.
    let cut = |since| asks(split(K::EditEvent, Some(since)));
    assert_eq!(
        stands(&cut(Since::Uncut)),
        "Der neue Teil der Serie „Zahnarzt“ ist schon angelegt, aber der alte ist beim Anbieter \
         nicht beendet. Soll Aperio den neuen Teil wieder löschen, oder sollen beide stehen \
         bleiben?"
    );
    has(
        &stands(&cut(Since::UncutTold)),
        "bekommen die Gäste eine Absage",
    );
    for since in [Since::Uncut, Since::UncutTold] {
        let both = pair("Beide stehen lassen", "Neuen Teil löschen");
        assert_eq!(answers(cut(since)), both);
        // Neither answer sends the change, so nobody gets mail for that.
        let mails = PendingChange {
            mails: Some(MailTo::Guests),
            ..cut(since)
        };
        assert_eq!(stands(&mails), stands(&cut(since)));
    }

    // It is about to be cut, and something of the old one changed since.
    let there = |since| PendingChange {
        what: of_event(PendingEdit {
            theirs: Some(an_event(json!({}))),
            ..event_edit()
        }),
        ..cut(since)
    };
    has(
        &stands(&there(Since::Dates(1))),
        "wurde beim Anbieter einer der Termine geändert",
    );
    has(
        &stands(&there(Since::Dates(3))),
        "wurden beim Anbieter 3 der Termine geändert",
    );
    has(
        &stands(&there(Since::Times)),
        "die Zeiten oder die Wiederholung des alten Teils",
    );
    let end = pair("Alten Teil trotzdem beenden", "Alten Teil nicht beenden");
    assert_eq!(answers(cut(Since::Dates(1))), end);
}

#[test]
fn it_says_where_a_series_cannot_be_read() {
    let of = |of_split, hold, unsure, why: Option<Value>| {
        stands(&PendingChange {
            since: Some(Since::Unread),
            of_split,
            hold,
            unsure,
            reason: why.and_then(reason),
            ..change(K::CreateEvent)
        })
    };
    let network = || Some(json!({ "class": "network" }));
    // One that is split names no old calendar.
    assert_eq!(
        of(true, Some(Hold::Offline), false, None),
        "Noch nicht gesendet, weil der Anbieter nicht erreichbar ist."
    );
    assert_eq!(
        of(true, None, false, None),
        "Noch nicht gesendet, weil Aperio die Serie vorher noch einmal lesen muss."
    );
    has(
        &of(true, None, false, network()),
        "konnte die Serie noch nicht lesen: die Verbindung zum Anbieter ist gescheitert.",
    );
    let why = "Noch nicht gesendet, weil der Anbieter des alten Kalenders ";
    for (hold, said) in [
        (Hold::Offline, "nicht erreichbar ist."),
        (Hold::Busy, "ausgelastet ist."),
        (Hold::SignIn, "eine neue Anmeldung verlangt."),
    ] {
        assert_eq!(of(false, Some(hold), false, None), format!("{why}{said}"));
    }
    let went = of(false, Some(Hold::Offline), true, None);
    assert!(went.ends_with(" Der Anbieter des alten Kalenders ist nicht erreichbar."));
    has(
        &of(false, None, false, None),
        "vorher noch einmal im alten Kalender lesen muss.",
    );
    has(
        &of(false, None, false, network()),
        "im alten Kalender noch nicht lesen: die Verbindung zum Anbieter ist gescheitert.",
    );
}

#[test]
fn a_new_part_waits_for_the_account_of_its_old_series() {
    let said = |paused| {
        stands(&PendingChange {
            old_series: Some(OldSeries {
                account_id: "other".into(),
                paused,
            }),
            ..split(K::CreateEvent, Some(Since::Unread))
        })
    };
    assert_eq!(
        said(true),
        "Noch nicht gesendet, weil du das Konto der alten Serie pausiert hast."
    );
    has(
        &said(false),
        "weil Aperio die Serie vorher noch einmal lesen muss.",
    );
}

// ── Mail ────────────────────────────────────────────────────────────────────

fn mails(to: MailTo, change: PendingChange) -> PendingChange {
    PendingChange {
        mails: Some(to),
        ..change
    }
}

fn asks_for_mail(change: PendingChange) -> PendingChange {
    asks(PendingChange {
        asks_for_mail: true,
        ..change
    })
}

#[test]
fn it_says_beforehand_that_it_asks_because_somebody_gets_mail() {
    let plain = stands(&change(K::EditEvent));
    assert_eq!(
        stands(&mails(MailTo::Guests, change(K::EditEvent))),
        format!(
            "{plain} Bevor Aperio die Änderung sendet, fragt es dich, \
             denn die Teilnehmer bekommen dazu Post."
        )
    );
    let deletion = |to| stands(&mails(to, change(K::DeleteEvent)));
    has(&deletion(MailTo::Guests), "bekommen dann eine Absage.");
    has(&deletion(MailTo::Organizer), "bekommt dann deine Absage.");
    // One that is on its way is not asked about any more.
    let goes = PendingChange {
        state: S::Sending,
        ..mails(MailTo::Guests, change(K::EditEvent))
    };
    assert_eq!(stands(&goes), "Wird gerade gesendet.");
}

#[test]
fn it_asks_whether_the_mail_may_go_out_and_who_gets_it() {
    let mail = |to, kind| stands(&asks_for_mail(mails(to, change(kind))));
    assert_eq!(
        mail(MailTo::Guests, K::EditEvent),
        "Die Teilnehmer von „Zahnarzt“ bekommen Post, wenn deine Änderung hinausgeht. \
         Soll Aperio sie jetzt senden?"
    );
    let deletion = mail(MailTo::Guests, K::DeleteEvent);
    assert!(deletion.starts_with("Die Teilnehmer von "));
    has(&deletion, "eine Absage");
    assert!(mail(MailTo::Organizer, K::DeleteEvent).starts_with("Der Organisator"));
    // Whoever would have got it is not in it any more.
    let nobody = |kind| {
        let there = PendingEdit {
            theirs: Some(an_event(json!({}))),
            ..event_edit()
        };
        stands(&asks_for_mail(PendingChange {
            what: of_event(there),
            ..change(kind)
        }))
    };
    let edit = nobody(K::EditEvent);
    assert!(edit.starts_with("Deine Änderung "), "{edit}");
    has(&edit, "niemand mehr");
    assert!(edit.ends_with(" jetzt senden?"), "{edit}");
    assert!(nobody(K::DeleteEvent).ends_with(" jetzt löschen?"));

    // Somebody else changed it as well: that is the question, the mail goes with your answer.
    let both = |theirs, field, can_keep_mine| {
        let there = PendingEdit {
            theirs: Some(theirs),
            their_fields: vec![field],
            can_keep_mine,
            ..event_edit()
        };
        let what = of_event(there);
        stands(&asks(mails(
            MailTo::Guests,
            PendingChange {
                what,
                ..change(K::EditEvent)
            },
        )))
    };
    let renamed = || an_event(json!({ "title": "Zahnärztin" }));
    assert!(both(renamed(), EventPart::Title, true)
        .ends_with("Was soll gelten? Sendest du deine Änderung, bekommen die Teilnehmer Post."));
    assert!(both(renamed(), EventPart::Title, false).ends_with("Was soll gelten?"));
    // Who was invited since is told of the mail with their names, once.
    let invited = an_event(json!({ "attendees": ["ada@example.com"] }));
    assert!(
        both(invited, EventPart::Attendees, true).ends_with("benachrichtigen. Was soll gelten?")
    );
}

#[test]
fn an_event_somebody_was_invited_to_meanwhile_asks_with_their_names() {
    let guests = ["ada@example.com", "Bob <bob@example.com>"];
    let theirs = || an_event(json!({ "attendees": guests }));
    let edited = |before| {
        asks(PendingChange {
            what: of_event(PendingEdit {
                before,
                theirs: Some(theirs()),
                their_fields: vec![EventPart::Attendees],
                can_keep_mine: true,
                ..event_edit()
            }),
            ..change(K::EditEvent)
        })
    };
    assert_eq!(
        stands(&edited(an_event(json!({})))),
        "Seit du gespeichert hast, wurde zu „Zahnarzt“ jemand eingeladen: ada@example.com und \
         Bob <bob@example.com>. Sendest du deine Änderung, kann der Anbieter die Teilnehmer \
         benachrichtigen. Was soll gelten?"
    );
    // Guests of before are no news, and a deletion asks as any other does.
    let known = an_event(json!({ "attendees": [guests[0]] }));
    has(&stands(&edited(known)), "passt nicht zusammen");
    let deletion = asks(PendingChange {
        what: of_event(PendingEdit {
            theirs: Some(theirs()),
            their_fields: vec![EventPart::Attendees],
            ..deleted(event_edit())
        }),
        ..change(K::DeleteEvent)
    });
    has(&stands(&deletion), "trotzdem gelöscht");
    // You did not delete an original: you moved the event.
    let original = PendingChange {
        of_a_move: true,
        ..deletion
    };
    assert_eq!(
        stands(&original),
        "„Zahnarzt (Original)“ wurde beim Anbieter geändert, seit du den Termin verschoben hast. \
         Soll es trotzdem gelöscht werden?"
    );
    let detached = PendingChange {
        occurrence: Some(at("2026-12-24T09:30:00Z")),
        ..original
    };
    assert_eq!(
        stands(&detached),
        "„Zahnarzt am 24. Dezember 2026 (Original)“ wurde beim Anbieter geändert, seit daraus ein \
         eigener Termin geworden ist. Soll es trotzdem gelöscht werden?"
    );
}

#[test]
fn your_answer_to_an_invitation_says_where_it_goes_and_why_it_asks() {
    let organizer = |change| mails(MailTo::Organizer, change);
    let waits = stands(&organizer(change(K::AnswerEvent)));
    assert!(waits.ends_with("fragt es dich, denn sie geht an den Organisator."));
    assert_eq!(
        stands(&asks_for_mail(organizer(change(K::AnswerEvent)))),
        "Deine Antwort auf die Einladung „Zahnarzt“ geht an den Organisator. \
         Soll Aperio sie jetzt senden?"
    );
    let since = |theirs| {
        asks(PendingChange {
            what: of_event(PendingEdit {
                theirs: Some(theirs),
                can_keep_mine: true,
                ..answer()
            }),
            ..change(K::AnswerEvent)
        })
    };
    let moved = since(an_event(json!({ "start": "2026-12-24T08:30:00Z" })));
    assert_eq!(
        stands(&moved),
        "Seit du die Einladung „Zahnarzt“ beantwortet hast, wurde der Termin beim Anbieter \
         geändert. Soll Aperio deine Antwort trotzdem senden?"
    );
    assert!(
        stands(&organizer(moved)).ends_with("senden? Sendest du sie, bekommt sie der Organisator.")
    );
    let called_off = since(an_event(json!({ "cancelled": true })));
    has(&stands(&called_off), "wurde der Termin abgesagt");
}

// ── Meetings ────────────────────────────────────────────────────────────────

#[test]
fn a_meeting_that_goes_says_whose_it_is_and_asks_before_its_guests_get_mail() {
    let goes = change(K::DeleteMeeting);
    let entry = entry(&goes);
    assert_eq!(de(&entry.title), "Meeting zu Planung");
    // Where the event was not known any more, its name is not.
    let nameless = PendingChange {
        title: String::new(),
        ..goes.clone()
    };
    assert_eq!(de(&self::entry(&nameless).title), "Meeting");
    assert_eq!(de(&entry.summary), "Meeting löschen, noch nicht gesendet");
    assert!(entry.parts.is_empty());
    // Aperio has nowhere to show it.
    assert!(entry.can.retry && entry.can.discard.is_some() && entry.can.open.is_none());
    has(
        &stands(&mails(MailTo::Guests, goes.clone())),
        "Bevor Aperio das Meeting beim Anbieter löscht, fragt es dich, \
         denn die Teilnehmer bekommen dann eine Absage.",
    );
    assert_eq!(
        stands(&asks_for_mail(mails(MailTo::Guests, goes))),
        "Die Teilnehmer von „Meeting zu Planung“ bekommen eine Absage, wenn du es löschst. \
         Soll Aperio es jetzt löschen?"
    );
}

/// The end of a meeting's event is saved, whatever becomes of the meeting.
#[test]
fn a_meeting_that_follows_its_event_says_what_it_takes_over() {
    let follows = change(K::EditMeeting);
    let taken = |before, after, fields| {
        parts(&PendingChange {
            what: of_meeting(edit(before, Some(after), fields)),
            ..change(K::EditMeeting)
        })
    };
    assert_eq!(de(&entry(&follows).title), "Meeting zu Planung");
    assert_eq!(summary(&follows), "Meeting ändern, noch nicht gesendet");
    assert_eq!(
        parts(&follows),
        ["Titel: vorher „Planung“, neu „Planung Herbst“."]
    );
    // Its beginning and its end are one, on this device's clock.
    let times = |start: &str, end: &str| a_meeting(json!({ "start": start, "end": end }));
    let after = || times("2026-12-02T23:00:00Z", "2026-12-03T01:00:00Z");
    let before = times("2026-12-01T09:00:00Z", "2026-12-01T10:00:00Z");
    assert_eq!(
        taken(
            before,
            after(),
            vec![MeetingField::Start, MeetingField::End]
        ),
        [
            "Zeit: vorher 1. Dezember 2026, 09:00 bis 10:00, neu 2. Dezember 2026, 23:00 bis \
             3. Dezember 2026, 01:00."
        ]
    );
    // What it was told before is not known of every meeting.
    let unknown = a_meeting(json!({ "title": "" }));
    let all = vec![MeetingField::Title, MeetingField::Start, MeetingField::End];
    assert_eq!(
        taken(unknown, after(), all),
        ["Titel: geändert.", "Zeit: geändert."]
    );
    has(
        &stands(&mails(MailTo::Guests, follows.clone())),
        "Bevor Aperio das Meeting beim Anbieter ändert, fragt es dich, \
         denn die Teilnehmer bekommen dazu Post.",
    );
    assert_eq!(
        costs(&follows),
        "„Meeting zu Planung“ wird beim Anbieter nicht mehr geändert. \
         Dein Termin bleibt, wie du ihn gespeichert hast."
    );
    let went = PendingChange {
        unsure: true,
        ..follows
    };
    assert_eq!(
        stands(&went),
        "Ob die letzte Anfrage angekommen ist, ist unklar. \
         Deshalb schickt Aperio sie noch einmal."
    );
}

#[test]
fn the_meeting_of_a_series_says_how_it_repeats_and_which_dates_are_different() {
    let times = json!({ "start": "2026-12-07T09:00:00Z", "end": "2026-12-07T10:00:00Z" });
    let series = |apart: Value| {
        let mut series = times.clone();
        let rrule = "FREQ=WEEKLY;INTERVAL=1;BYDAY=MO";
        series["repeat"] = json!({ "rrule": rrule, "timezone": "UTC" });
        series["apart"] = apart;
        a_meeting(series)
    };
    let taken = |before, after, field| {
        parts(&PendingChange {
            what: of_meeting(edit(before, Some(after), vec![field])),
            ..change(K::EditMeeting)
        })
    };
    assert_eq!(
        taken(
            a_meeting(times.clone()),
            series(json!([])),
            MeetingField::Repeat
        ),
        ["Wiederholung: vorher nichts, neu jeden Montag."]
    );
    let slot = |day: u32| format!("2026-12-{day:02}T09:00:00Z");
    let held = |title: &str, day: u32, hours: [u32; 2]| {
        let [start, end] = hours.map(|hour| format!("2026-12-{day:02}T{hour:02}:00:00Z"));
        json!({ "title": title, "start": start, "end": end })
    };
    let apart = json!([
        { "slot": slot(14), "held": null },
        { "slot": slot(21), "held": held("Review", 22, [9, 10]) },
        { "slot": slot(28), "held": held("Planung", 28, [11, 12]) },
    ]);
    assert_eq!(
        taken(series(json!([])), series(apart), MeetingField::Occurrences),
        [
            "Einzelne Termine: vorher nichts, neu 14. Dezember 2026 entfällt; \
             21. Dezember 2026 wird zu „Review“, 22. Dezember 2026, 09:00 bis 10:00; \
             28. Dezember 2026 wird zu 28. Dezember 2026, 11:00 bis 12:00."
        ]
    );
    // More than anybody wants to hear one by one.
    let many = (1..=6).map(|day| json!({ "slot": slot(day), "held": null }));
    let many = series(many.collect());
    assert_eq!(
        taken(series(json!([])), many, MeetingField::Occurrences),
        ["Einzelne Termine: geändert."]
    );
}

// ── What a change changes ───────────────────────────────────────────────────

fn task_parts(what: TaskEdit) -> Vec<String> {
    parts(&PendingChange {
        what: of_task(what),
        ..change(K::EditTask)
    })
}

#[test]
fn it_says_from_what_to_what_a_day_with_its_time_as_one() {
    let after = a_task(json!({
        "title": "Brot kaufen",
        "scheduled_date": "2026-12-24",
        "scheduled_time": "09:00:00",
        "scheduled_end_time": "09:30:00",
        "section_id": "s1",
        "color_label": "c1",
    }));
    let fields = vec![
        TaskField::Title,
        TaskField::ScheduledDate,
        TaskField::ScheduledTime,
        TaskField::ScheduledEnd,
        TaskField::Section,
        TaskField::Color,
    ];
    assert_eq!(
        task_parts(edit(a_task(json!({})), Some(after), fields)),
        [
            "Titel: vorher „Milch kaufen“, neu „Brot kaufen“.",
            "Geplant für: vorher nichts, neu 24. Dezember 2026, 09:00 bis 09:30.",
            "Abschnitt: vorher nichts, neu Einkauf.",
            "Farb-Label: vorher nichts, neu Rot.",
        ]
    );
    // Your own text is set off.
    let after = a_task(json!({ "description": " Bitte zurückrufen.\n" }));
    assert_eq!(
        task_parts(edit(
            a_task(json!({})),
            Some(after),
            vec![TaskField::Description]
        )),
        ["Beschreibung: vorher nichts, neu „Bitte zurückrufen.“."]
    );
}

#[test]
fn reminders_and_repeats_have_the_words_of_the_editor() {
    let repeat = |over: Value| {
        let every = json!({
            "frequency": "weekly", "interval": 1, "anchor": "from_date", "placement": "schedule",
        });
        made::<Value>(every, over)
    };
    let before = a_task(json!({ "recurrence": repeat(json!({})) }));
    let after = a_task(json!({
        "recurrence": repeat(json!({ "interval": 2, "day_of_week": ["monday"] })),
        "reminders": [{ "kind": { "type": "relative", "minutes_before": 0 } }],
        "deadline_reminder_days": 2,
    }));
    let fields = vec![
        TaskField::DeadlineReminder,
        TaskField::Recurrence,
        TaskField::Reminders,
    ];
    assert_eq!(
        task_parts(edit(before, Some(after), fields)),
        [
            "Frühe Erinnerung: vorher Standard (global), neu 2 Tage vorher.",
            "Wiederholung: vorher wöchentlich, neu alle 2 Wochen am Montag.",
            "Erinnerungen: vorher nichts, neu Bei Fälligkeit.",
        ]
    );
}

/// The provider made it low, and you high.
fn priorities() -> PendingChange {
    asks(PendingChange {
        what: of_task(PendingEdit {
            theirs: Some(a_task(json!({ "priority": "low" }))),
            their_fields: vec![TaskField::Priority],
            ..task_edit()
        }),
        ..change(K::EditTask)
    })
}

#[test]
fn it_names_the_two_levels_where_the_app_has_two() {
    let say = |change: PendingChange| {
        let words = PendingWords {
            scale: PriorityScale::Two,
            ..words()
        };
        let entry = words.entry(&change, &list(Vec::new()));
        entry.parts.iter().map(de).collect::<Vec<_>>()
    };
    assert_eq!(say(change(K::EditTask)), ["Wichtig: vorher nein, neu ja."]);
    // What the provider changed is nothing those two levels tell apart.
    assert_eq!(
        say(priorities()),
        ["Priorität: von dir und beim Anbieter geändert."]
    );
}

#[test]
fn it_says_only_that_it_changed_where_the_values_have_no_words_here() {
    let after = || a_task(json!({ "section_id": "unknown", "parent_id": "p" }));
    let fields = vec![TaskField::Section, TaskField::Parent, TaskField::Recurrence];
    assert_eq!(
        task_parts(edit(a_task(json!({})), Some(after()), fields)),
        [
            "Abschnitt: geändert.",
            "Übergeordnete Aufgabe: geändert.",
            "Wiederholung: geändert.",
        ]
    );
    let both = PendingEdit {
        theirs: Some(a_task(json!({ "parent_id": "q" }))),
        their_fields: vec![TaskField::Parent],
        ..edit(a_task(json!({})), Some(after()), vec![TaskField::Parent])
    };
    let asked = asks(PendingChange {
        what: of_task(both),
        ..change(K::EditTask)
    });
    assert_eq!(
        parts(&asked),
        ["Übergeordnete Aufgabe: von dir und beim Anbieter geändert."]
    );
}

#[test]
fn it_names_the_provider_beside_yours_where_you_decide() {
    let priority = "Priorität: vorher Mittel, von dir Hoch, beim Anbieter Niedrig.";
    assert_eq!(parts(&priorities()), [priority]);
    // Once the account is another, it says what else is different there.
    let renamed = PendingEdit {
        theirs: Some(a_task(
            json!({ "title": "Steuererklärung", "priority": "low" }),
        )),
        their_fields: vec![TaskField::Title, TaskField::Priority],
        ..task_edit()
    };
    let asked = PendingChange {
        what: of_task(renamed),
        ..priorities()
    };
    let elsewhere = PendingChange {
        account_changed: true,
        ..asked.clone()
    };
    let title = "Titel: vorher „Milch kaufen“, beim Anbieter „Steuererklärung“.";
    assert_eq!(parts(&elsewhere), [title, priority]);
    assert_eq!(parts(&asked), [priority]);
}

#[test]
fn a_deletion_says_what_somebody_else_changed_there() {
    let what = PendingEdit {
        theirs: Some(a_task(json!({ "title": "Brot kaufen" }))),
        their_fields: vec![TaskField::Title],
        ..deleted(task_edit())
    };
    let asked = asks(PendingChange {
        what: of_task(what),
        ..change(K::DeleteTask)
    });
    assert_eq!(
        parts(&asked),
        ["Titel: vorher „Milch kaufen“, beim Anbieter „Brot kaufen“."]
    );
    assert!(parts(&change(K::DeleteTask)).is_empty());
    let unread = PendingChange {
        what: None,
        ..change(K::EditTask)
    };
    assert!(parts(&unread).is_empty());
}

fn contact_parts(what: ContactEdit) -> Vec<String> {
    parts(&PendingChange {
        what: of_contact(what),
        ..change(K::EditContact)
    })
}

#[test]
fn a_contact_has_the_words_of_its_editor() {
    let before = a_contact(json!({
        "phone_numbers": ["030 1", { "value": "0170 2", "label": "cell" }],
        "anniversary": "2015-06-01",
    }));
    let after = a_contact(json!({
        "display_name": "Ada King",
        "organization": " Engines ",
        "phone_numbers": [
            { "value": "030 1", "label": "work" },
            { "value": "0170 2", "label": "Ferienhaus" },
        ],
        "birthday": "1815-12-10",
        // A provider that keeps no year.
        "anniversary": "1604-06-01",
        "addresses": [
            { "label": "home", "street": "Weg 1\nHof", "postal_code": "10115", "city": "Berlin" },
            { "country": "Italien" },
        ],
    }));
    let fields = vec![
        ContactField::Name,
        ContactField::Organization,
        ContactField::PhoneNumbers,
        ContactField::Birthday,
        ContactField::Anniversary,
        ContactField::Addresses,
    ];
    assert_eq!(
        contact_parts(edit(before, Some(after), fields)),
        [
            "Name: vorher „Ada Lovelace“, neu „Ada King“.",
            "Organisation: vorher nichts, neu „Engines“.",
            "Telefonnummern: vorher 030 1 und 0170 2 (Mobil), neu 030 1 (Dienstlich) und 0170 2 \
             (Ferienhaus).",
            "Geburtstag: vorher nichts, neu 10. Dezember 1815.",
            "Jahrestag: vorher 1. Juni 2015, neu 1. Juni.",
            "Postanschriften: vorher nichts, neu „Weg 1, Hof, 10115 Berlin“ und „Italien“.",
        ]
    );
    // Where the words are the same, only that it changed.
    let after = a_contact(json!({ "family_name": "Lovelace" }));
    let named = edit(a_contact(json!({})), Some(after), vec![ContactField::Name]);
    assert_eq!(contact_parts(named), ["Name: geändert."]);
}

#[test]
fn a_group_names_its_members_and_counts_many() {
    let group = |count: usize| {
        let member = |at| {
            let name = (at == 0).then_some("Ada");
            json!({ "name": name, "email": format!("m{at}@example.com") })
        };
        let members: Vec<_> = (0..count).map(member).collect();
        a_contact(json!({ "members": members }))
    };
    assert_eq!(
        contact_parts(edit(group(2), Some(group(12)), vec![ContactField::Members])),
        ["Mitglieder: vorher Ada und m1@example.com, neu 12 Mitglieder."]
    );
}

#[test]
fn a_moved_contact_says_from_which_address_book_to_which() {
    let moved = |list_id: &str| PendingChange {
        list_id: list_id.into(),
        origin: from("privat", false),
        ..change(K::CreateContact)
    };
    assert_eq!(
        parts(&moved("arbeit"))[0],
        "Aus dem Kontaktbuch „Privat“ in das Kontaktbuch „Arbeit“."
    );
    // Where a book has no name here, nothing is said of the way.
    assert!(!parts(&moved("fort")).concat().contains("Privat"));
    has(&costs(&moved("arbeit")), "bleibt, wo es war");
}

#[test]
fn a_contact_you_decide_about_names_what_is_there_now() {
    let theirs = || Some(a_contact(json!({ "notes": "London" })));
    let asked = asks(PendingChange {
        what: of_contact(PendingEdit {
            theirs: theirs(),
            their_fields: vec![ContactField::Notes],
            can_keep_mine: true,
            ..contact_edit()
        }),
        ..change(K::EditContact)
    });
    assert_eq!(
        parts(&asked),
        ["Notizen: vorher nichts, von dir „Turin“, beim Anbieter „London“."]
    );
    assert!(stands(&asked).starts_with("Seit du gespeichert hast, wurde „Ada"));
    let gone = |theirs, their_fields, of_a_move| {
        asks(PendingChange {
            of_a_move,
            what: of_contact(PendingEdit {
                theirs,
                their_fields,
                ..deleted(contact_edit())
            }),
            ..change(K::DeleteContact)
        })
    };
    let deletion = gone(theirs(), vec![ContactField::Notes], false);
    assert_eq!(
        parts(&deletion),
        ["Notizen: vorher nichts, beim Anbieter „London“."]
    );
    has(&stands(&deletion), "trotzdem gelöscht");
    // Of a moved original it says where nobody can see what was changed.
    let unseen = stands(&gone(theirs(), Vec::new(), true));
    has(&unseen, "kann Aperio hier nicht sehen");
    let seen = stands(&gone(theirs(), vec![ContactField::Notes], true));
    assert!(!seen.contains("nicht sehen"), "{seen}");
}

fn event_parts(after: Value, fields: Vec<EventPart>) -> Vec<String> {
    parts(&PendingChange {
        what: of_event(edit(an_event(json!({})), Some(an_event(after)), fields)),
        ..change(K::EditEvent)
    })
}

#[test]
fn an_event_has_the_words_of_its_editor() {
    let after = json!({
        "title": "Kieferorthopäde",
        "location": " Praxis ",
        "description": "Karte mitnehmen",
        "reminders": [{ "kind": { "type": "relative", "minutes_before": 15 } }],
        "color_label": "c1",
    });
    let fields = vec![
        EventPart::Title,
        EventPart::Location,
        EventPart::Description,
        EventPart::Reminders,
        EventPart::Color,
    ];
    assert_eq!(
        event_parts(after, fields),
        [
            "Titel: vorher „Zahnarzt“, neu „Kieferorthopäde“.",
            "Ort: vorher nichts, neu „Praxis“.",
            "Beschreibung: vorher nichts, neu „Karte mitnehmen“.",
            "Erinnerungen: vorher nichts, neu 15 Minuten vor Beginn.",
            "Farb-Label: geändert.",
        ]
    );
}

#[test]
fn an_event_says_when_it_takes_place_and_how_often() {
    let moved = |after| event_parts(after, vec![EventPart::Time]);
    let was = "Zeit: vorher 24. Dezember 2026, 09:30 bis 10:30, neu 24. Dezember 2026";
    assert_eq!(
        moved(json!({ "end": "2026-12-24T11:00:00Z" })),
        [format!("{was}, 09:30 bis 11:00.")]
    );
    for (end, said) in [
        ("2026-12-25T01:00:00Z", "01:00"),
        ("2026-12-25T00:00:00Z", "00:00"),
    ] {
        assert_eq!(
            moved(json!({ "end": end })),
            [format!("{was}, 09:30 bis 25. Dezember 2026, {said}.")]
        );
    }
    let days = |end: &str| {
        let start = "2026-12-24T00:00:00Z";
        moved(json!({ "all_day": true, "start": start, "end": end }))
    };
    assert_eq!(days("2026-12-25T00:00:00Z"), [format!("{was}.")]);
    assert_eq!(
        days("2026-12-27T00:00:00Z"),
        [format!("{was} bis 26. Dezember 2026.")]
    );
    let weekly = json!({
        "recurrence": { "rrule": "FREQ=WEEKLY;BYDAY=TH", "exceptions": [] },
        "tzid": "Europe/Berlin",
    });
    let [said] = &event_parts(weekly, vec![EventPart::Repeat])[..] else {
        panic!("one part");
    };
    assert!(said.starts_with("Wiederholung: vorher nichts, neu "));
    has(said, "Donnerstag");
}

#[test]
fn it_names_what_insisting_takes_back() {
    let on = |day: u32, location: Option<&str>| {
        an_event(json!({
            "start": format!("2026-12-{day}T09:30:00Z"),
            "end": format!("2026-12-{day}T10:00:00Z"),
            "location": location,
        }))
    };
    let what = PendingEdit {
        before: on(24, None),
        after: Some(on(24, Some("Praxis"))),
        fields: vec![EventPart::Location, EventPart::Time],
        theirs: Some(on(25, None)),
        their_fields: vec![EventPart::Time],
        can_keep_mine: true,
    };
    let asked = asks(PendingChange {
        what: of_event(what),
        ..change(K::EditEvent)
    });
    assert_eq!(
        parts(&asked),
        [
            "Ort: vorher nichts, neu „Praxis“.",
            "Zeit: beim Anbieter 25. Dezember 2026, 09:30 bis 10:00, mit deiner Änderung wieder \
             24. Dezember 2026, 09:30 bis 10:00.",
        ]
    );
}

#[test]
fn an_answer_says_what_you_answered_and_what_of_the_event_is_another_by_now() {
    let yours = "Deine Antwort: vorher Keine Antwort, neu Zugesagt.";
    assert_eq!(parts(&change(K::AnswerEvent)), [yours]);
    let what = PendingEdit {
        theirs: Some(an_event(json!({ "start": "2026-12-24T08:30:00Z" }))),
        their_fields: vec![EventPart::Time],
        ..answer()
    };
    let asked = asks(PendingChange {
        what: of_event(what),
        ..change(K::AnswerEvent)
    });
    assert_eq!(
        parts(&asked),
        [
            "Zeit: vorher 24. Dezember 2026, 09:30 bis 10:30, beim Anbieter 24. Dezember 2026, \
             08:30 bis 10:30.",
            yours,
        ]
    );
}

#[test]
fn what_you_moved_says_from_where_to_where() {
    let task = |list_id: &str| {
        let after = a_task(json!({ "scheduled_date": "2026-12-24" }));
        parts(&PendingChange {
            what: of_task(edit(a_task(json!({})), Some(after), Vec::new())),
            origin: from(list_id, false),
            ..change(K::CreateTask)
        })
    };
    let day = "Geplant für: 24. Dezember 2026.";
    let way = "Von der Liste „Arbeit“ in die Liste „Privat“.";
    assert_eq!(task("list-2"), [way, day]);
    // Its list is gone here.
    assert_eq!(task("list-3"), [day]);
    let event = |list_id: &str, of_series| {
        parts(&PendingChange {
            what: of_event(PendingEdit {
                fields: Vec::new(),
                ..event_edit()
            }),
            origin: from(list_id, of_series),
            ..change(K::CreateEvent)
        })
    };
    let way = "Aus dem Kalender „Büro“ in den Kalender „Familie“.";
    assert_eq!(event("cal-2", false), [way]);
    assert_eq!(event("cal-2", true), [way]);
    // It became an event of its own where it was.
    assert!(event("cal-1", true).is_empty());
    assert!(event("cal-3", false).is_empty());
}

#[test]
fn a_task_to_be_created_says_its_days() {
    let creates = |kind, after| {
        parts(&PendingChange {
            what: of_task(edit(a_task(json!({})), Some(a_task(after)), Vec::new())),
            ..change(kind)
        })
    };
    assert!(creates(K::NextTurn, json!({})).is_empty());
    let planned = json!({ "scheduled_date": "2026-12-24", "scheduled_time": "09:30:00" });
    let said = "Geplant für: 24. Dezember 2026, 09:30.";
    let mut both = planned.clone();
    both["deadline_date"] = json!("2026-12-31");
    assert_eq!(
        creates(K::NextTurn, both),
        [said, "Spätestens bis: 31. Dezember 2026."]
    );
    assert_eq!(
        creates(K::NextTurn, json!({ "resurface_date": "2027-01-02" })),
        ["Taucht wieder auf am: 2. Januar 2027."]
    );
    // So of one you created yourself.
    assert_eq!(creates(K::CreateTask, planned), [said]);
}

// ── An entry, and what can be done with it ──────────────────────────────────

#[test]
fn an_entry_says_what_it_does_where_it_stands_and_when_it_goes() {
    let next = PendingChange {
        next_at_ms: Some(ms(15)),
        ..change(K::EditTask)
    };
    assert_eq!(
        summary(&next),
        "Aufgabe ändern, noch nicht gesendet, nächster Versuch 15:00"
    );
    let paused = |change: &PendingChange| de(&entry_of(change, stopped()).summary);
    assert_eq!(paused(&change(K::EditTask)), "Aufgabe ändern, pausiert");
    let original = |kind| PendingChange {
        of_a_move: true,
        ..change(kind)
    };
    assert_eq!(
        summary(&original(K::DeleteEvent)),
        "Original eines verschobenen Termins löschen, noch nicht gesendet"
    );
    assert_eq!(
        summary(&original(K::DeleteTask)),
        "Original einer verschobenen Aufgabe löschen, noch nicht gesendet"
    );
    let detached = PendingChange {
        occurrence: Some(at("2026-12-24T09:30:00Z")),
        ..original(K::DeleteEvent)
    };
    assert_eq!(
        summary(&detached),
        "Termin einer Serie löschen, der jetzt ein eigener Termin ist, noch nicht gesendet"
    );
    // A pause holds only what waits.
    assert_eq!(
        paused(&asks(change(K::DeleteTask))),
        "Aufgabe löschen, wartet auf deine Entscheidung"
    );
}

fn can(change: PendingChange) -> Vec<&'static str> {
    let can = entry(&change).can;
    let offered = [
        ("discard", can.discard.is_some()),
        ("keep_mine", can.keep_mine.is_some()),
        ("keep_theirs", can.keep_theirs.is_some()),
        ("open", can.open.is_some()),
        ("remove", can.remove),
        ("retry", can.retry),
    ];
    let offered = offered.into_iter().filter(|(_, is_offered)| *is_offered);
    offered.map(|(name, _)| name).collect()
}

#[test]
fn it_offers_what_can_be_done_with_an_entry() {
    let of = |kind, state| PendingChange {
        state,
        ..change(kind)
    };
    let all = ["discard", "open", "retry"];
    assert_eq!(can(of(K::EditTask, S::Waiting)), all);
    assert_eq!(can(of(K::CreateTask, S::Waiting)), all);
    assert_eq!(can(of(K::EditTask, S::Sending)), ["open"]);
    for kind in [K::EditTask, K::CreateTask, K::EditContact, K::EditEvent] {
        assert_eq!(can(of(kind, S::Landed)), ["open"], "{kind:?}");
    }
    // The task it knows is the completed one, not what is created.
    for kind in [K::DeleteTask, K::DeleteContact, K::DeleteEvent, K::NextTurn] {
        assert!(can(of(kind, S::Landed)).is_empty(), "{kind:?}");
    }
    assert_eq!(can(of(K::TurnRecord, S::Refused)), ["discard", "retry"]);
    // Turned away, it is shown nowhere else.
    let nowhere = PendingChange {
        item_id: None,
        ..of(K::CreateTask, S::Refused)
    };
    assert_eq!(can(nowhere), ["discard", "retry"]);
    assert_eq!(can(of(K::EditTask, S::GivenUp)), ["remove"]);
    assert_eq!(can(of(K::EditTask, S::Refused)), all);
    // What this version cannot read it cannot send either.
    let unread = |state, item_id: Option<&str>| PendingChange {
        what: None,
        item_id: item_id.map(str::to_owned),
        ..of(K::EditTask, state)
    };
    assert_eq!(can(unread(S::Refused, Some("task-1"))), ["discard", "open"]);
    assert_eq!(can(unread(S::Question, None)), ["discard"]);
    assert_eq!(can(of(K::EditTask, S::Question)), ["keep_theirs", "open"]);
    let mine = PendingChange {
        what: of_task(PendingEdit {
            can_keep_mine: true,
            ..task_edit()
        }),
        ..of(K::EditTask, S::Question)
    };
    assert_eq!(can(mine), ["keep_mine", "keep_theirs", "open"]);
    // Asked for the mail alone: send it or give it up.
    let mail = PendingChange {
        what: of_event(PendingEdit {
            can_keep_mine: true,
            ..event_edit()
        }),
        ..asks_for_mail(mails(MailTo::Guests, change(K::EditEvent)))
    };
    assert_eq!(can(mail), ["discard", "keep_mine", "open"]);
}

#[test]
fn an_entry_opens_its_item() {
    let opens = |kind| entry(&change(kind)).can.open.unwrap();
    let (id, list_id) = ("task-1".to_owned(), "list-1".to_owned());
    assert_eq!(opens(K::EditTask), OpensItem::Task { id, list_id });
    let (id, list_id) = ("contact-1".to_owned(), "book-1".to_owned());
    assert_eq!(opens(K::EditContact), OpensItem::Contact { id, list_id });
    let (id, calendar_id) = ("event-1".to_owned(), "cal-1".to_owned());
    assert_eq!(opens(K::EditEvent), OpensItem::Event { id, calendar_id });
}

#[test]
fn it_drops_no_end_of_a_series_that_may_have_arrived() {
    let can_drop = |change| can(change).contains(&"discard");
    let unsure = |change| PendingChange {
        unsure: true,
        ..change
    };
    assert!(can_drop(split(K::EditEvent, None)));
    assert!(!can_drop(unsure(split(K::EditEvent, None))));
    assert!(can_drop(unsure(change(K::EditEvent))));
    assert!(can_drop(unsure(split(K::CreateEvent, None))));
}

#[test]
fn it_names_what_giving_a_change_up_costs() {
    assert_eq!(
        costs(&change(K::EditTask)),
        "Deine Änderung an „Milch kaufen“ wird nicht mehr gesendet. \
         Aperio zeigt dann wieder den Stand des Anbieters."
    );
    let unsure = PendingChange {
        unsure: true,
        ..change(K::EditTask)
    };
    assert!(costs(&unsure).ends_with("schon angekommen."));
    // Of what a part stands, it says what is asked next.
    let in_part = PendingChange {
        unsure: true,
        in_part: true,
        ..change(K::CreateEvent)
    };
    assert_eq!(
        costs(&in_part),
        "„Zahnarzt“ wird nicht angelegt, und auf diesem Gerät geht es verloren. Ein Teil davon \
         steht aber schon beim Anbieter. Aperio fragt dich dann, ob er dort wieder gelöscht \
         werden soll."
    );
    assert_eq!(
        costs(&change(K::DeleteTask)),
        "„Milch kaufen“ wird nicht mehr gelöscht."
    );
    let of = |kind, state, origin| {
        costs(&PendingChange {
            state,
            origin,
            ..change(kind)
        })
    };
    assert_eq!(
        of(K::EditTask, S::Refused, None),
        "Deine Änderung an „Milch kaufen“ geht verloren. Der Anbieter hat sie abgelehnt."
    );
    for state in [S::Waiting, S::Refused] {
        assert_eq!(
            of(K::NextTurn, state, None),
            "Die nächste Fälligkeit von „Milch kaufen“ wird nicht angelegt."
        );
        assert_eq!(
            of(K::CreateTask, state, None),
            "„Milch kaufen“ wird nicht angelegt, und auf diesem Gerät geht es verloren."
        );
        // It is again where it was.
        let since = "Was du seitdem daran geändert hast, geht verloren.";
        assert_eq!(
            of(K::CreateTask, state, from("list-2", false)),
            format!(
                "„Milch kaufen“ wird nicht verschoben und bleibt, wo es war. Unteraufgaben, die \
                 noch mit umziehen sollten, bleiben ebenfalls dort. {since}"
            )
        );
        assert_eq!(
            of(K::CreateEvent, state, from("cal-2", false)),
            format!("„Zahnarzt“ wird nicht verschoben und bleibt, wo es war. {since}")
        );
        assert_eq!(
            of(K::CreateEvent, state, from("cal-2", true)),
            format!(
                "„Zahnarzt“ wird kein eigener Termin und steht wieder in der Serie, wie es war. \
                 {since}"
            )
        );
    }
}

#[test]
fn it_names_both_answers_to_a_question() {
    let provider = "Stand des Anbieters behalten";
    for kind in [K::EditTask, K::EditContact, K::EditEvent] {
        let both = pair("Meine Änderung senden", provider);
        assert_eq!(answers(change(kind)), both, "{kind:?}");
    }
    for kind in [K::DeleteTask, K::DeleteContact, K::DeleteEvent] {
        let both = pair("Trotzdem löschen", provider);
        assert_eq!(answers(change(kind)), both, "{kind:?}");
    }
    for kind in [K::NextTurn, K::CreateTask] {
        let both = pair("Trotzdem anlegen", "Nicht anlegen");
        assert_eq!(answers(change(kind)), both, "{kind:?}");
    }
    let sent = pair("Trotzdem senden", "Nicht senden");
    assert_eq!(answers(change(K::AnswerEvent)), sent);
    // What goes out with the mail it asks for.
    for (kind, german, english) in [
        (K::EditEvent, "Jetzt senden", "Send now"),
        (K::DeleteEvent, "Jetzt löschen", "Delete now"),
    ] {
        let what = PendingEdit {
            can_keep_mine: true,
            ..event_edit()
        };
        let mail = PendingChange {
            what: of_event(what),
            ..asks_for_mail(mails(MailTo::Guests, change(kind)))
        };
        let mine = entry(&mail).can.keep_mine.unwrap();
        assert_eq!(de(&mine), german);
        assert_eq!(spoken::say("en", &mine), english);
    }
}

// ── What is said once something was done ────────────────────────────────────

#[test]
fn it_says_where_a_change_stands_after_you_sent_it_or_that_it_is_gone() {
    let gone = "Diese Änderung steht nicht mehr aus.";
    let landed = PendingChange {
        state: S::Landed,
        ..change(K::EditTask)
    };
    let sent = words().retried(Some(&landed));
    assert_eq!(sent.state, Some(S::Landed));
    has(&de(&sent.said), "angekommen");
    let none = words().retried(None);
    assert_eq!((none.state, de(&none.said)), (None, gone.to_owned()));

    // One that could not be handled.
    let now = |list: &PendingChanges| de(&words().stands_now("change-1", list));
    let sending = PendingChange {
        state: S::Sending,
        ..change(K::EditTask)
    };
    assert_eq!(now(&list(vec![sending])), "Wird gerade gesendet.");
    assert_eq!(now(&list(Vec::new())), gone);
    // An account you stopped is why.
    let held = PendingChanges {
        accounts: vec![stopped()],
        changes: vec![change(K::EditTask)],
    };
    has(&now(&held), "pausiert");
}

#[test]
fn it_says_that_yours_goes_out_only_where_it_does() {
    let said = |after: PendingChange, account| {
        let after = PendingChanges {
            accounts: vec![account],
            changes: vec![after],
        };
        de(&words().decided(&asks(change(K::EditTask)), true, &after))
    };
    let goes = "Deine Änderung wird gesendet.";
    let of = |state| PendingChange {
        state,
        ..change(K::EditTask)
    };
    for state in [S::Waiting, S::Sending, S::Landed] {
        assert_eq!(said(of(state), google()), goes, "{state:?}");
    }
    let other = PendingChange {
        id: "other".into(),
        ..change(K::EditTask)
    };
    assert_eq!(said(other, google()), goes);
    assert_eq!(
        said(of(S::Waiting), stopped()),
        "Noch nicht gesendet, weil du dieses Konto pausiert hast."
    );
    let offline = PendingChange {
        hold: Some(Hold::Offline),
        ..change(K::EditTask)
    };
    has(&said(offline, google()), "nicht erreichbar");
    let behind = PendingChange {
        behind_another: true,
        ..change(K::EditTask)
    };
    assert!(said(behind, google()).starts_with("Wartet, bis"));
    has(&said(contested(), google()), "Was soll gelten?");
    assert!(said(of(S::Refused), google()).starts_with("Nicht gespeichert"));
}

#[test]
fn it_says_what_becomes_of_both_parts_of_a_series_that_could_not_be_split() {
    let of = |since| asks(split(K::EditEvent, Some(since)));
    let none = list(Vec::new());
    for since in [Since::Uncut, Since::UncutTold] {
        let said = |mine| de(&words().decided(&of(since), mine, &none));
        assert_eq!(said(true), "Beide Teile bleiben stehen.");
        assert_eq!(said(false), "Der neue Teil wird wieder gelöscht.");
    }
    // The old part is not ended, and what becomes of the new one is asked next.
    let dates = of(Since::Dates(2));
    let next = list(vec![of(Since::Uncut)]);
    let asked = de(&words().decided(&dates, false, &next));
    assert!(
        asked.ends_with("oder sollen beide stehen bleiben?"),
        "{asked}"
    );
    let theirs = de(&words().decided(&dates, false, &none));
    assert_eq!(theirs, "Der Stand des Anbieters bleibt.");
    let mine = de(&words().decided(&dates, true, &none));
    assert_eq!(mine, "Deine Änderung wird gesendet.");
    // Nor is anything discarded where the end of the old part is given up.
    let waits = split(K::EditEvent, None);
    assert_eq!(de(&words().dropped(&waits, &next)), asked);
    assert_eq!(de(&words().dropped(&waits, &none)), "Änderung verworfen.");
    // One that is over is taken out of the list, and nothing of it is lost.
    let over = PendingChange {
        state: S::GivenUp,
        ..waits
    };
    let removed = de(&words().dropped(&over, &none));
    assert_ne!(removed, "Änderung verworfen.");
}

// ── The list ────────────────────────────────────────────────────────────────

fn named(id: &str, name: &str) -> (String, String) {
    (id.to_owned(), name.to_owned())
}

/// What needs you stands first, and the newest before the older.
#[test]
fn the_entries_stand_under_their_accounts() {
    let of = |id: &str, account: &str, state| PendingChange {
        id: id.into(),
        account_id: account.into(),
        account_name: (account == "x").then(|| "Altes Konto".into()),
        state,
        ..change(K::EditTask)
    };
    let changes = vec![
        of("landed", "google", S::Landed),
        of("old", "google", S::Waiting),
        of("new", "google", S::Sending),
        of("gone", "x", S::GivenUp),
        of("refused", "google", S::Refused),
        of("asks", "google", S::Question),
        of("other", "nextcloud", S::Waiting),
    ];
    let accounts = [
        named("nextcloud", "Nextcloud"),
        named("google", "Google"),
        named("quiet", "Ohne"),
    ];
    let list = PendingChanges {
        accounts: vec![
            stopped(),
            PendingAccount {
                account_id: "quiet".into(),
                hold: Some(Hold::Busy),
                next_at_ms: Some(ms(15)),
                ..google()
            },
        ],
        changes,
    };
    let shown = words().list(&list, &accounts);
    let groups = shown.groups.iter().map(|group| {
        let ids = group.entries.iter().map(|entry| entry.id.as_str());
        (group.name.as_str(), ids.collect::<Vec<_>>())
    });
    assert_eq!(
        groups.collect::<Vec<_>>(),
        [
            ("Nextcloud", vec!["other"]),
            ("Google", vec!["asks", "refused", "new", "old", "landed"]),
            ("Altes Konto", vec!["gone"]),
        ]
    );
    let accounts = shown.accounts.iter().map(|account| {
        let state = account.state.as_ref().map(de);
        (account.name.as_str(), account.paused, state.unwrap())
    });
    assert_eq!(
        accounts.collect::<Vec<_>>(),
        [
            (
                "Google",
                true,
                "Pausiert: Aperio schickt nichts, bis du das Konto fortsetzt.".to_owned()
            ),
            (
                "Ohne",
                false,
                "Der Anbieter ist ausgelastet. Nächster Versuch: 15:00.".to_owned()
            ),
        ]
    );
    let quiet = words().list(&self::list(Vec::new()), &[]);
    assert_eq!(quiet.accounts[0].state, None);
}

#[test]
fn the_way_to_the_list_says_how_much_is_in_it() {
    let shown = |changes| words().list(&list(changes), &[]);
    let of = |state| PendingChange {
        state,
        ..change(K::EditTask)
    };
    let states = [
        S::Waiting,
        S::Sending,
        S::Question,
        S::Refused,
        S::GivenUp,
        S::Landed,
    ];
    let all = shown(states.map(of).to_vec());
    assert_eq!(
        de(&all.button),
        "Ausstehende Änderungen, 5 Änderungen, 1 wartet auf deine Entscheidung, 2 fehlgeschlagen"
    );
    assert_eq!(
        de(&all.status),
        "2 Änderungen stehen aus. 1 Änderung wartet auf deine Entscheidung. \
         2 Änderungen sind fehlgeschlagen."
    );
    assert_eq!(all.needs_you, 3);
    let one = shown(vec![change(K::EditTask)]);
    assert_eq!(de(&one.button), "Ausstehende Änderungen, 1 Änderung");
    assert_eq!(one.needs_you, 0);
    for none in [shown(vec![of(S::Landed)]), shown(Vec::new())] {
        assert_eq!(de(&none.button), "Ausstehende Änderungen");
        assert_eq!(none.status, Message::default());
        assert_eq!(none.needs_you, 0);
    }
    // When the next of them goes.
    let next = |next_at_ms| PendingChange {
        next_at_ms,
        ..change(K::EditTask)
    };
    let waiting = shown(vec![next(Some(ms(19))), next(Some(ms(15))), next(None)]);
    assert_eq!(
        de(&waiting.status),
        "3 Änderungen stehen aus. Nächster Versuch: 15:00."
    );
}

#[test]
fn what_is_left_says_what_needs_you() {
    let ids = |count: usize| vec![String::from("x"); count];
    let left = Left {
        waiting: ids(3),
        questions: ids(1),
        failed: ids(2),
        ..Left::default()
    };
    let left = PendingLeft::from(left);
    assert_eq!(
        de(&left.for_you),
        "1 Änderung wartet auf deine Entscheidung. 2 Änderungen sind fehlgeschlagen."
    );
    let quiet = PendingLeft::from(Left {
        waiting: ids(3),
        ..Left::default()
    });
    assert_eq!(quiet.for_you, Message::default());
}

/// Names are read only where a change needs one: that takes the listings of every account.
#[test]
fn a_list_wants_names_only_where_a_change_needs_them() {
    let of = |change: PendingChange| NamesWanted::of(&list(vec![change]));
    assert_eq!(of(change(K::EditTask)), NamesWanted::default());
    let moved = PendingChange {
        origin: from("cal-2", false),
        ..change(K::CreateEvent)
    };
    let containers = BTreeSet::from([Subject::Event]);
    let wanted = NamesWanted {
        containers,
        ..NamesWanted::default()
    };
    assert_eq!(of(moved), wanted);
    let fields = |fields| {
        of(PendingChange {
            what: of_task(PendingEdit {
                fields,
                ..task_edit()
            }),
            ..change(K::EditTask)
        })
    };
    let sections_of = BTreeSet::from(["list-1".to_owned()]);
    let wanted = NamesWanted {
        sections_of,
        ..NamesWanted::default()
    };
    assert_eq!(fields(vec![TaskField::Section]), wanted);
    let wanted = NamesWanted {
        colours: true,
        ..NamesWanted::default()
    };
    assert_eq!(fields(vec![TaskField::Color]), wanted);
}

#[test]
fn an_account_that_is_removed_is_asked_about_with_what_has_not_arrived_there() {
    let asked = |changes| {
        de(&account_removal_question(
            "google",
            "Arbeit",
            Some(&list(changes)),
        ))
    };
    let plain = de(&account_removal_question("google", "Arbeit", None));
    assert!(plain.starts_with("Konto „Arbeit“ wirklich entfernen?"));
    let of = |state| PendingChange {
        state,
        ..change(K::EditTask)
    };
    let other = PendingChange {
        account_id: "other".into(),
        ..change(K::EditTask)
    };
    let over = vec![of(S::Landed), of(S::Refused), of(S::GivenUp), other];
    assert_eq!(asked(over), plain);
    let one = asked(vec![of(S::Waiting)]);
    assert_eq!(
        one,
        format!(
            "{plain} Dort ist noch 1 Änderung nicht angekommen. Aperio sendet sie dann nicht \
             mehr; unter „Ausstehende Änderungen“ kannst du sie weiter nachlesen."
        )
    );
    has(
        &asked(vec![of(S::Question), of(S::Sending)]),
        "Dort sind noch 2 Änderungen nicht angekommen.",
    );
    // The end of an old series goes with its new part, wherever that is.
    let split = |old: &str| PendingChange {
        account_id: "other".into(),
        old_series: Some(OldSeries {
            account_id: old.into(),
            paused: false,
        }),
        ..split(K::CreateEvent, None)
    };
    assert_eq!(asked(vec![split("google")]), one);
    assert_eq!(asked(vec![split("third")]), plain);
}

// ── The news ────────────────────────────────────────────────────────────────

fn news(state: S, kind: K) -> PendingNews {
    PendingNews {
        id: "change-1".into(),
        item: "milk".into(),
        account_id: "google".into(),
        account_name: None,
        kind,
        of_a_move: false,
        origin: None,
        of_split: false,
        new_part_stays: false,
        state,
        title: "Milch".into(),
        occurrence: None,
        reason: None,
        back: Vec::new(),
    }
}

fn told(news: &[PendingNews]) -> String {
    let told = words().news(news, &[]);
    let is_urgent = news.iter().any(|it| it.state != S::Landed);
    assert_eq!(told.urgent, is_urgent);
    assert!(told.refused_requests.is_empty() && told.requests_over.is_empty());
    de(&told.said)
}

fn refused(kind: K, why: Value) -> PendingNews {
    PendingNews {
        reason: (!why.is_null()).then(|| reason(why).unwrap()),
        ..news(S::Refused, kind)
    }
}

#[test]
fn the_news_name_the_one_item_and_count_several() {
    assert_eq!(told(&[]), "");
    let landed = news(S::Landed, K::EditTask);
    assert_eq!(
        told(std::slice::from_ref(&landed)),
        "Die Änderung an „Milch“ ist beim Anbieter angekommen."
    );
    let gone = news(S::Landed, K::DeleteTask);
    assert_eq!(
        told(std::slice::from_ref(&gone)),
        "„Milch“ ist jetzt auch beim Anbieter gelöscht."
    );
    assert_eq!(
        told(&[landed, gone]),
        "2 Änderungen sind beim Anbieter angekommen."
    );
}

#[test]
fn the_news_name_an_original_and_the_day_of_an_occurrence() {
    let original = |state, kind| PendingNews {
        of_a_move: true,
        ..news(state, kind)
    };
    assert_eq!(
        told(&[original(S::Landed, K::DeleteTask)]),
        "„Milch (Original)“ ist jetzt auch beim Anbieter gelöscht."
    );
    has(
        &told(&[original(S::Refused, K::DeleteEvent)]),
        "„Milch (Original)“",
    );
    let on = |news| PendingNews {
        occurrence: Some(at("2026-12-24T09:30:00Z")),
        ..news
    };
    has(
        &told(&[on(original(S::Refused, K::DeleteEvent))]),
        "„Milch am 24. Dezember 2026 (Original)“",
    );
    assert_eq!(
        told(&[on(news(S::Landed, K::DeleteEvent))]),
        "„Milch am 24. Dezember 2026“ ist jetzt auch beim Anbieter gelöscht."
    );
    assert_eq!(
        told(&[on(news(S::Refused, K::EditEvent))]),
        format!(
            "Deine Änderung an „Milch am 24. Dezember 2026“ ist nicht gespeichert, weil der \
             Anbieter sie abgelehnt hat. {WHERE}"
        )
    );
}

#[test]
fn the_news_name_the_deleted_occurrences_that_came_back_with_a_series() {
    let series = PendingNews {
        title: "Yoga".into(),
        back: vec![at("2026-08-03T09:00:00Z"), at("2026-08-10T09:00:00Z")],
        ..news(S::Landed, K::EditEvent)
    };
    let came = "„Yoga“ ist gespeichert. 2 gelöschte Vorkommen hat Exchange dabei zurückgebracht, \
                und Aperio konnte sie nicht wieder löschen: 3. August 2026 und 10. August 2026. \
                Lösche sie bitte einzeln.";
    assert_eq!(told(std::slice::from_ref(&series)), came);
    assert_eq!(
        told(&[series, news(S::Landed, K::EditTask)]),
        format!("Die Änderung an „Milch“ ist beim Anbieter angekommen. {came}")
    );
}

#[test]
fn the_news_say_what_needs_you_first_and_where_it_is() {
    assert_eq!(
        told(&[
            news(S::Landed, K::EditTask),
            news(S::Refused, K::EditTask),
            news(S::Question, K::DeleteTask),
        ]),
        format!(
            "Die Löschung von „Milch“ wartet auf deine Entscheidung. Deine Änderung an „Milch“ \
             ist nicht gespeichert, weil der Anbieter sie abgelehnt hat. Die Änderung an „Milch“ \
             ist beim Anbieter angekommen. {WHERE}"
        )
    );
    assert_eq!(
        told(&[news(S::GivenUp, K::EditTask)]),
        format!(
            "Deine Änderung an „Milch“ wird nicht mehr gesendet, weil das Konto entfernt wurde. \
             {WHERE}"
        )
    );
}

#[test]
fn the_news_say_why_something_is_not_saved_and_that_a_part_of_it_is() {
    let gone = || json!({ "class": "not_found" });
    assert_eq!(
        told(&[refused(K::EditTask, gone())]),
        format!(
            "Deine Änderung an „Milch“ ist nicht gespeichert, weil es beim Anbieter nicht mehr \
             zu finden ist. {WHERE}"
        )
    );
    // Deleted here, and its whole list there: no change to save.
    assert_eq!(
        told(&[refused(K::DeleteTask, gone())]),
        format!(
            "Die Löschung von „Milch“ ist nicht angekommen, weil es beim Anbieter nicht mehr \
             zu finden ist. {WHERE}"
        )
    );
    // The original of a moved task, with a subtask still under it.
    let below = json!({ "class": "conflict", "refusal": "subtasks-below" });
    let original = PendingNews {
        of_a_move: true,
        ..refused(K::DeleteTask, below)
    };
    assert_eq!(
        told(&[original]),
        format!(
            "„Milch (Original)“ ist nicht gelöscht, weil darunter noch eine Unteraufgabe steht. \
             {WHERE}"
        )
    );
    let some = PendingNews {
        reason: partly(),
        ..news(S::Refused, K::EditTask)
    };
    let whole = refused(K::EditTask, Value::Null);
    assert_eq!(
        told(std::slice::from_ref(&some)),
        format!("Deine Änderung an „Milch“ ist nur zum Teil gespeichert. {WHERE}")
    );
    assert_eq!(
        told(&[whole.clone(), some]),
        format!("2 Änderungen sind nicht oder nur zum Teil gespeichert. {WHERE}")
    );
    assert_eq!(
        told(&[whole.clone(), whole]),
        format!("2 Änderungen sind nicht gespeichert. {WHERE}")
    );
}

#[test]
fn the_news_say_that_a_new_contact_arrived_without_its_photo() {
    let bare = json!({ "class": "forbidden", "leftover": "partly-saved", "step": "photo" });
    let new = |title: &str, origin| PendingNews {
        title: title.into(),
        origin,
        reason: reason(bare.clone()),
        ..news(S::Landed, K::CreateContact)
    };
    let ada = "„Ada“ wurde nun auch beim Anbieter angelegt, aber ohne das Foto.";
    assert_eq!(told(&[new("Ada", None)]), ada);
    assert_eq!(
        told(&[new("Ada", None), new("Emmy", None)]),
        "„Ada“ und „Emmy“ wurden nun auch beim Anbieter angelegt, aber ohne ihre Fotos."
    );
    assert_eq!(
        told(&[news(S::Landed, K::EditTask), new("Ada", None)]),
        format!("Die Änderung an „Milch“ ist beim Anbieter angekommen. {ada}")
    );
    // One you moved keeps its original for that.
    let moved = |title| new(title, from("list-2", false));
    assert_eq!(
        told(&[moved("Ada")]),
        "„Ada“ wurde verschoben, aber ohne das Foto. Deshalb steht das Original noch im alten \
         Kontaktbuch."
    );
    assert_eq!(
        told(&[moved("Ada"), moved("Emmy")]),
        "„Ada“ und „Emmy“ wurden verschoben, aber ohne ihre Fotos. Deshalb stehen die Originale \
         noch im alten Kontaktbuch."
    );
    let landed = PendingChange {
        state: S::Landed,
        reason: reason(bare.clone()),
        changed_at_ms: ms(7),
        ..change(K::CreateContact)
    };
    assert_eq!(
        stands(&landed),
        "Beim Anbieter angekommen, aber ohne das Foto: 07:00."
    );
}

#[test]
fn the_news_tell_of_what_you_moved_and_of_an_occurrence_of_its_own() {
    let of = |state, kind, of_series, why: Value| {
        told(&[PendingNews {
            state,
            origin: from("list-2", of_series),
            ..refused(kind, why)
        }])
    };
    let null = Value::Null;
    assert_eq!(
        of(S::Landed, K::CreateTask, false, null.clone()),
        "„Milch“ ist jetzt auch beim Anbieter verschoben."
    );
    assert_eq!(
        of(S::Refused, K::CreateTask, false, null.clone()),
        format!("„Milch“ ist nicht verschoben, weil der Anbieter es abgelehnt hat. {WHERE}")
    );
    assert_eq!(
        of(
            S::Refused,
            K::CreateTask,
            false,
            json!({ "class": "not_found" })
        ),
        format!(
            "„Milch“ ist nicht verschoben, weil Aperio beim Anbieter nicht mehr findet, wohin es \
             soll. {WHERE}"
        )
    );
    assert_eq!(
        of(S::Landed, K::CreateEvent, true, null.clone()),
        "„Milch“ ist jetzt auch beim Anbieter ein eigener Termin."
    );
    assert_eq!(
        of(S::Refused, K::CreateEvent, true, null),
        format!(
            "„Milch“ ist kein eigener Termin geworden, weil der Anbieter es abgelehnt hat. {WHERE}"
        )
    );
}

#[test]
fn the_news_of_a_cut_that_was_turned_away_say_whether_the_new_part_stays() {
    let cut = |new_part_stays, why| {
        told(&[PendingNews {
            of_split: true,
            new_part_stays,
            ..refused(K::EditEvent, why)
        }])
    };
    for why in [Value::Null, json!({ "class": "conflict" })] {
        has(
            &cut(false, why.clone()),
            "Aperio löscht den neuen Teil dort wieder.",
        );
        has(&cut(true, why), "Der neue Teil bleibt neben ihr stehen.");
    }
    has(
        &cut(true, json!({ "class": "not_found" })),
        "Der neue Teil bleibt stehen.",
    );
}

#[test]
fn the_news_tell_of_a_task_created_beside_the_one_you_completed() {
    assert_eq!(
        told(&[news(S::Landed, K::NextTurn)]),
        "Die nächste Fälligkeit von „Milch“ ist beim Anbieter angelegt."
    );
    assert_eq!(
        told(&[news(S::Refused, K::TurnRecord)]),
        format!(
            "Der Erledigt-Eintrag von „Milch“ ist nicht angelegt, weil der Anbieter es abgelehnt \
             hat. {WHERE}"
        )
    );
    has(
        &told(&[refused(K::NextTurn, json!({ "class": "not_found" }))]),
        "weil Aperio die Liste beim Anbieter nicht mehr findet",
    );
}

/// What was asked of Siri was said to be created, so a refusal of it is told apart.
#[test]
fn a_refused_request_is_told_apart() {
    let request = |item: &str, of| RequestedItem {
        item: item.into(),
        of,
    };
    let requested = [
        request("milk", ItemKind::Task),
        request("later", ItemKind::Event),
    ];
    let forbidden = json!({ "class": "forbidden" });
    let other = PendingNews {
        item: "other".into(),
        ..news(S::Landed, K::EditTask)
    };
    let ask = |news: PendingNews| words().news(&[news, other.clone()], &requested);

    let away = ask(refused(K::CreateTask, forbidden));
    let [only] = &away.refused_requests[..] else {
        panic!("one request was turned away");
    };
    assert_eq!(only.item, "milk");
    let said = de(&only.said);
    has(&said, "Milch");
    has(&said, "der Anbieter erlaubt es nicht");
    assert!(said.ends_with(WHERE), "{said}");
    assert_eq!(away.requests_over, ["milk"]);
    // Nothing else says it once more.
    assert!(!away.urgent);
    assert_eq!(
        de(&away.said),
        "Die Änderung an „Milch“ ist beim Anbieter angekommen."
    );

    let nowhere = ask(refused(K::CreateTask, json!({ "class": "not_found" })));
    has(
        &de(&nowhere.refused_requests[0].said),
        "weil Aperio beim Anbieter nicht mehr findet, wohin es gehört",
    );
    // Arrived, it is news like any other, and over. One that asks may still be turned away.
    for (state, is_over) in [(S::Landed, true), (S::GivenUp, true), (S::Question, false)] {
        let told = ask(news(state, K::CreateTask));
        assert!(told.refused_requests.is_empty());
        assert_eq!(!told.requests_over.is_empty(), is_over, "{state:?}");
        assert_eq!(told.urgent, state != S::Landed);
    }
}

// ── Every text there is ─────────────────────────────────────────────────────

/// [`spoken::say`] fails on a text that is missing, or whose slots are not filled.
#[test]
fn there_are_words_for_every_state_and_kind_in_both_languages() {
    let with = |kind, origin, of_split, since| PendingChange {
        origin,
        of_split,
        since,
        ..change(kind)
    };
    let mut changes: Vec<_> = KINDS.map(change).to_vec();
    changes.extend([
        with(K::CreateTask, from("list-2", false), false, None),
        with(K::CreateContact, from("privat", false), false, None),
        with(K::CreateEvent, from("cal-2", false), false, None),
        with(K::CreateEvent, from("cal-2", true), false, None),
        with(K::CreateEvent, None, true, None),
        with(K::EditEvent, None, true, None),
    ]);
    let since = [
        Since::Gone,
        Since::Cancelled,
        Since::Times,
        Since::Dates(1),
        Since::Dates(2),
        Since::Unread,
        Since::InPart,
        Since::InPartTold,
    ];
    for since in since.map(Some) {
        changes.push(with(K::CreateEvent, from("cal-2", false), false, since));
        changes.push(with(K::CreateEvent, None, true, since));
    }
    let of_cut = [
        Since::Uncut,
        Since::UncutTold,
        Since::Times,
        Since::Dates(1),
        Since::Dates(2),
    ];
    changes.extend(of_cut.map(|since| with(K::EditEvent, None, true, Some(since))));
    let why = [
        Value::Null,
        json!({ "class": "not_found" }),
        json!({ "class": "conflict" }),
    ];
    let states = [S::Landed, S::Question, S::Refused, S::GivenUp];
    let say = |message: &Message| {
        for language in ["de", "en"] {
            assert!(!spoken::say(language, message).is_empty());
        }
    };
    for change in changes {
        for state in [S::Waiting, S::Sending].into_iter().chain(states) {
            let entry = entry(&PendingChange {
                state,
                ..change.clone()
            });
            say(&entry.title);
            say(&entry.does);
            say(&entry.summary);
            say(&entry.standing);
            entry.parts.iter().for_each(say);
            entry.can.discard.iter().for_each(say);
        }
        answers(change.clone());
        for state in states {
            for why in &why {
                let one = PendingNews {
                    title: change.title.clone(),
                    of_a_move: change.of_a_move,
                    origin: change.origin.clone(),
                    of_split: change.of_split,
                    state,
                    ..refused(change.kind, why.clone())
                };
                say(&words().news(std::slice::from_ref(&one), &[]).said);
                say(&words().news(&[one.clone(), one], &[]).said);
            }
        }
    }
}
