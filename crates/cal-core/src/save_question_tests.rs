use super::*;
use crate::message::spoken::say;
use crate::question::Choice;

fn asked(loses: SaveLoses<'_>) -> (String, String, Choice) {
    let question = ask_save(loses, Ahead { in_steps: false }).expect("something is lost");
    let yes = question.choices.first().expect("one can agree").clone();
    (say("de", &question.title), say("de", &question.text), yes)
}

fn in_work() -> SaveLoses<'static> {
    SaveLoses {
        calendar: "Arbeit",
        can_keep_reminders: true,
        ..SaveLoses::default()
    }
}

#[test]
fn nothing_lost_is_nothing_asked() {
    assert_eq!(ask_save(in_work(), Ahead { in_steps: false }), None);
}

#[test]
fn a_reminder_that_does_not_arrive_can_be_kept_by_aperio() {
    let lost = RemindersLost {
        after_start: 1,
        ..RemindersLost::default()
    };
    let (title, text, yes) = asked(SaveLoses {
        reminders: lost,
        ..in_work()
    });
    assert_eq!(title, "Trotzdem speichern?");
    assert!(text.starts_with("Eine Erinnerung nach Beginn käme in „Arbeit“ nicht an"));
    assert!(text.contains("Mit „Nur in Aperio“ bliebe sie erhalten."));
    assert!(text.ends_with("Trotzdem so speichern?"));
    assert_eq!(say("de", &yes.label), "Trotzdem speichern");

    // Of a series and of an occurrence of it that was changed: only the first can be kept.
    let (_, text, _) = asked(SaveLoses {
        reminders: lost,
        of_changed: lost,
        ..in_work()
    });
    assert!(text.starts_with("2 Erinnerungen nach Beginn"));
    assert!(text.contains("blieben die der Serie erhalten"));

    let (_, text, _) = asked(SaveLoses {
        of_changed: lost,
        ..in_work()
    });
    assert!(!text.contains("Nur in Aperio"));
    // A local calendar has no "only in Aperio".
    let (_, text, _) = asked(SaveLoses {
        reminders: lost,
        can_keep_reminders: false,
        ..in_work()
    });
    assert!(!text.contains("Nur in Aperio"));
}

#[test]
fn a_series_that_goes_on_utc_says_what_helps() {
    let mut on_utc = OnUtc {
        zone: "Europe/Berlin".into(),
        waits: false,
    };
    let (_, text, _) = asked(SaveLoses {
        on_utc: Some(&on_utc),
        ..in_work()
    });
    assert!(text.contains("„Arbeit“ kann die Zeitzone Berlin nicht speichern"));
    assert!(!text.contains("wieder ein"));
    on_utc.waits = true;
    let (_, text, _) = asked(SaveLoses {
        on_utc: Some(&on_utc),
        ..in_work()
    });
    assert!(text.contains("erst nach dem Speichern wählen"));
}

#[test]
fn an_event_from_a_file_asks_in_the_words_of_an_import() {
    let reasons = |into, held| import_reasons(Some(" chef@firma.de "), true, into, held, "Arbeit");
    assert!(reasons(ImportedAs::New, Held::No).is_empty());
    // Its calendar refuses a second one itself.
    assert!(reasons(ImportedAs::Invitation, Held::Unknowable).is_empty());
    assert_eq!(reasons(ImportedAs::New, Held::Yes).len(), 1);
    assert_eq!(reasons(ImportedAs::New, Held::Failed).len(), 2);
    let without_uid = import_reasons(None, false, ImportedAs::New, Held::Failed, "Arbeit");
    assert!(without_uid.is_empty());

    let (title, text, _) = asked(SaveLoses {
        import: reasons(ImportedAs::SetAside, Held::Unknowable),
        reminders: RemindersLost {
            from_end: 1,
            ..RemindersLost::default()
        },
        ..in_work()
    });
    assert_ne!(title, "Trotzdem speichern?");
    assert!(text.contains("chef@firma.de"));
    assert!(text.contains("Eine Erinnerung ab dem Ende"));
}
