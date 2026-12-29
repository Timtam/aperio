use super::*;
use crate::message::spoken::say;
use crate::{BusyDetail, BusyReach, Error};

fn names() -> ContainerNames {
    let names = [("L1", "Haushalt"), ("L2", "Arbeit"), ("L3", "Privat")];
    names
        .map(|(id, name)| (id.to_owned(), name.to_owned()))
        .into()
}

fn row(title: &str) -> MovedRow {
    MovedRow {
        title: title.into(),
        container: "L2".into(),
        ..MovedRow::default()
    }
}

fn left(title: &str, container: &str, deletion: OriginalDeletion) -> MovedRow {
    let container = container.to_owned();
    MovedRow {
        original_left_in: Some(OriginalLeft {
            container,
            deletion,
        }),
        ..row(title)
    }
}

fn without(row: MovedRow, left_out: &[(TaskPart, Option<&Error>)]) -> MovedRow {
    let left_out = left_out.iter().map(|(part, cause)| match cause {
        Some(cause) => LeftOut::new(*part, cause),
        None => LeftOut::unexplained(*part),
    });
    MovedRow {
        left_out: left_out.collect(),
        ..row
    }
}

fn busy() -> Error {
    Error::provider_busy(BusyDetail::TooManyRequests, BusyReach::Family)
}

fn full() -> Error {
    Error::from(WriteError {
        refusal: Some(WriteRefusal::SectionFull),
        ..WriteError::new(crate::ErrorClass::Forbidden, "vikunja-10004")
    })
}

fn moved(rows: &[MovedRow]) -> String {
    say("de", &moved_words(rows, &names()))
}

use OriginalDeletion::{Busy, Failed, Kept, Refused, Waits};
use TaskPart::{Assignees, Parent, Section, Status};

#[test]
fn a_move_that_took_everything_along_says_nothing_more() {
    assert_eq!(moved(&[row("Einkaufen"), row("Milch")]), "");
    assert_eq!(moved(&[]), "");
}

#[test]
fn an_original_that_stayed_is_named_with_its_list() {
    let rows = [left("Einkaufen", "L1", Busy), row("Milch")];
    let said = "„Einkaufen“ wurde verschoben, aber das Original in „Haushalt“ ließ sich nicht \
                entfernen, weil der Anbieter gerade ausgelastet ist. Lösche es dort selbst; \
                verschiebe es nicht noch einmal.";
    assert_eq!(moved(&rows), said);
    let nameless = moved(&[left("Einkaufen", "L9", Busy)]);
    assert!(nameless.contains("„L9“"), "{nameless}");
}

#[test]
fn it_says_what_becomes_of_an_original() {
    let says = |deletion| moved(&[left("Standup", "L1", deletion)]);
    assert_eq!(
        says(Waits),
        "„Standup“ wurde verschoben. Das Original in „Haushalt“ löscht Aperio, sobald das \
         möglich ist. Verschiebe es nicht noch einmal."
    );
    assert!(says(Refused).contains("Unter „Ausstehende Änderungen“ steht, warum"));
    assert!(says(Failed).contains("Lösche es dort selbst, falls es noch da ist"));
    assert!(says(Kept).contains("hat Aperio stehen lassen"));
}

#[test]
fn originals_share_a_sentence_by_their_list_and_by_what_becomes_of_them() {
    let rows = [
        left("Einkaufen", "L1", Waits),
        left("Milch", "L2", Waits),
        left("Brot", "L1", Waits),
        left("Käse", "L1", Refused),
    ];
    let of = |at: &[usize]| {
        let rows: Vec<_> = at.iter().map(|at| rows[*at].clone()).collect();
        moved(&rows)
    };
    assert_eq!(moved(&rows), [of(&[0, 2]), of(&[1]), of(&[3])].join(" "));
    assert_eq!(
        of(&[0, 2]),
        "Verschoben. Diese Originale in „Haushalt“ löscht Aperio, sobald das möglich ist: \
         „Einkaufen“ und „Brot“. Verschiebe sie nicht noch einmal."
    );
    for deletion in [Kept, Busy, Refused, Failed] {
        let said = moved(&[left("Brot", "L1", deletion), left("Käse", "L1", deletion)]);
        assert!(said.contains("„Brot“ und „Käse“"), "{said}");
    }
}

#[test]
fn a_place_kept_in_the_series_is_said_as_an_edit_there_and_as_a_move_elsewhere() {
    let said = |container: &str, deletion| {
        let detached = MovedRow {
            container: container.into(),
            ..left("Planung", "L2", deletion)
        };
        say("de", &detached_words(&detached, &names()))
    };
    assert_eq!(
        said("L2", Waits),
        "„Planung“ ist als eigener Termin gespeichert. Der Termin der Serie in „Arbeit“ ist \
         noch da; Aperio löscht ihn, sobald das möglich ist. Speichere nicht noch einmal."
    );
    assert!(said("L2", Busy).contains("ließ sich nicht auslassen"));
    assert!(said("L2", Refused).contains("Unter „Ausstehende Änderungen“ steht, warum"));
    assert!(said("L2", Failed).contains("Lösche ihn dort selbst, falls er noch da ist"));
    let moved = said("L1", Busy);
    assert!(
        moved.contains("wurde verschoben, aber das Original in „Arbeit“"),
        "{moved}"
    );
    assert_eq!(
        detached_words(&row("Planung"), &names()),
        Message::default()
    );
}

#[test]
fn people_who_stayed_with_the_old_list_are_not_to_be_set_again() {
    let stayed = (Assignees, None);
    assert_eq!(
        moved(&[without(row("Einkaufen"), &[stayed])]),
        "„Einkaufen“ wurde verschoben, aber ohne die zugewiesenen Personen."
    );
    // The section can be, all the same.
    assert_eq!(
        moved(&[without(
            row("Einkaufen"),
            &[stayed, (Section, Some(&busy()))]
        )]),
        "„Einkaufen“ wurde verschoben, aber ohne die zugewiesenen Personen und den Abschnitt. \
         Grund: der Anbieter ist gerade ausgelastet. Setze das später im Editor erneut."
    );
}

#[test]
fn each_copy_short_of_a_part_is_named_and_one_without_its_parent_stands_alone() {
    let rows = [
        without(row("Einkaufen"), &[(Assignees, Some(&busy()))]),
        without(row("Milch"), &[(Parent, Some(&busy()))]),
    ];
    assert_eq!(
        moved(&rows),
        "Verschoben, aber nicht vollständig: „Einkaufen“ ohne die zugewiesenen Personen und \
         „Milch“ ohne die übergeordnete Aufgabe. Grund: der Anbieter ist gerade ausgelastet. \
         Setze das später im Editor erneut. „Milch“ steht jetzt als eigene Aufgabe in der Liste."
    );
    let two = ["Milch", "Brot"].map(|title| without(row(title), &[(Parent, Some(&busy()))]));
    let said = moved(&two);
    assert!(!said.contains("Editor"), "{said}");
    assert!(
        said.contains("„Milch“ und „Brot“ stehen jetzt als eigene Aufgaben in der Liste."),
        "{said}"
    );
}

#[test]
fn a_part_is_set_again_later_only_where_its_own_provider_was_busy() {
    let refused = Error::Forbidden("project is archived".into());
    assert_eq!(
        moved(&[without(row("Einkaufen"), &[(Status, Some(&refused))])]),
        "„Einkaufen“ wurde verschoben, aber ohne den Status „erledigt“. Grund: der Anbieter \
         erlaubt es nicht (project is archived). Setze das im Editor erneut."
    );
    // The busy one is a parent, which no editor sets.
    let said = moved(&[without(
        row("Milch"),
        &[(Parent, Some(&busy())), (Section, None)],
    )]);
    assert!(said.contains("Setze das im Editor erneut."), "{said}");
    assert_eq!(
        moved(&[without(row("Einkaufen"), &[(Section, None)])]),
        "„Einkaufen“ wurde verschoben, aber ohne den Abschnitt. Setze das im Editor erneut."
    );
}

#[test]
fn a_full_section_is_the_reason_and_wants_room_first() {
    let (busy, full) = (busy(), full());
    let of = |left: &[(TaskPart, Option<&Error>)]| moved(&[without(row("Einkaufen"), left)]);
    let alone = of(&[(Section, Some(&full))]);
    assert!(
        alone.ends_with("Schaffe im Abschnitt zuerst Platz, dann setze das im Editor erneut."),
        "{alone}"
    );
    let both = of(&[(Assignees, Some(&busy)), (Section, Some(&full))]);
    assert!(both.contains("Grund: der Abschnitt ist voll"), "{both}");
    assert!(both.contains("dann setze das später im Editor"), "{both}");
}

#[test]
fn a_busy_provider_is_named_once() {
    let people = [(Assignees, Some(&busy()))];
    let kept = left("Einkaufen", "L1", Busy);
    let original = moved(std::slice::from_ref(&kept));
    assert_eq!(
        moved(&[without(kept.clone(), &people)]),
        format!(
            "{original} Die Kopie steht außerdem ohne die zugewiesenen Personen. Setze das \
             später im Editor erneut."
        )
    );
    assert_eq!(
        moved(&[kept.clone(), without(row("Milch"), &people)]),
        format!(
            "{original} „Milch“ wurde verschoben, aber ohne die zugewiesenen Personen. Setze \
             das später im Editor erneut."
        )
    );
    let several = moved(&[without(kept, &people), without(row("Milch"), &people)]);
    assert!(
        several.contains("Außerdem nicht vollständig: „Einkaufen“ ohne"),
        "{several}"
    );
    // An original that waits names no busy provider.
    let waits = moved(&[without(left("Einkaufen", "L1", Waits), &people)]);
    assert!(
        waits.contains("Grund: der Anbieter ist gerade ausgelastet."),
        "{waits}"
    );
}

/// What is said of a family that stopped with `cause`.
struct Stop {
    cause: Error,
    missing: &'static [&'static str],
    deeper: bool,
    status_left: bool,
    in_place: bool,
}

fn stop(cause: Error) -> Stop {
    Stop {
        cause,
        missing: &["Milch"],
        deeper: false,
        status_left: false,
        in_place: false,
    }
}

impl Stop {
    fn said(&self, rows: &[MovedRow]) -> String {
        let cause = Error::from(self.cause.to_write_error());
        let failure = cause.after_others_landed("subtasks").to_write_error();
        let missing: Vec<_> = self.missing.iter().map(|title| title.to_string()).collect();
        let stopped = Stopped {
            failure: &failure,
            missing: &missing,
            deeper: self.deeper,
            status_left: self.status_left,
            in_place: self.in_place,
        };
        say("de", &stopped_words(rows, &stopped, &names()))
    }
}

/// The task where it went, its original left with what is under it.
fn task() -> MovedRow {
    left("Einkaufen", "L1", Kept)
}

#[test]
fn a_family_that_stopped_says_what_is_missing_and_what_to_do() {
    let two = Stop {
        missing: &["Milch", "Brot"],
        ..stop(busy())
    };
    assert_eq!(
        two.said(&[task()]),
        "„Einkaufen“ wurde verschoben, aber ohne die Unteraufgaben „Milch“ und „Brot“, denn der \
         Anbieter ist gerade ausgelastet. Das Original von „Einkaufen“ in „Haushalt“ hat Aperio \
         stehen lassen, damit nichts verloren geht, was darunter steht. Verschiebe es nicht noch \
         einmal. Öffne später „Einkaufen“ in „Arbeit“ und lege unter „Unteraufgaben“ neu an, was \
         dort fehlt. Lösche erst danach in „Haushalt“ das Original mit allem, was darunter steht."
    );
    let refused = stop(Error::Forbidden("HTTP 403".into())).said(&[task()]);
    assert!(
        refused.contains("aber ohne die Unteraufgabe „Milch“, denn "),
        "{refused}"
    );
    assert!(
        refused.contains("Öffne „Einkaufen“ in „Arbeit“ und lege"),
        "{refused}"
    );
}

#[test]
fn a_subtask_whose_answer_was_lost_is_never_called_missing() {
    let lost = |missing| Stop {
        missing,
        ..stop(Error::Network("reset".into()))
    };
    let one = lost(&["Milch"]).said(&[task()]);
    assert!(
        one.contains("Ob auch die Unteraufgabe „Milch“ angekommen ist, ist unklar, denn "),
        "{one}"
    );
    assert!(!one.contains("danach nicht mehr"), "{one}");
    let more = lost(&["Milch", "Brot", "Käse"]).said(&[task()]);
    assert!(
        more.contains("Die Unteraufgaben „Brot“ und „Käse“ wurden danach nicht mehr verschoben."),
        "{more}"
    );
}

#[test]
fn a_subtask_of_a_subtask_is_added_below_that_one() {
    let deeper = Stop {
        deeper: true,
        ..stop(busy())
    };
    let said = deeper.said(&[task()]);
    let word =
        "was dort fehlt. Was unter einer anderen Unteraufgabe stand, legst du bei dieser an.";
    assert!(said.contains(word), "{said}");
}

#[test]
fn the_original_of_the_task_stands_for_those_below_it_in_its_list() {
    let alone = stop(busy()).said(&[task()]);
    assert_eq!(
        stop(busy()).said(&[task(), left("Brot", "L1", Kept)]),
        alone
    );
    let elsewhere = stop(busy()).said(&[task(), left("Brot", "L3", Kept)]);
    assert!(
        elsewhere.contains("Das Original von „Brot“ in „Privat“"),
        "{elsewhere}"
    );
    assert!(
        elsewhere.ends_with(
            "Lösche erst danach in „Haushalt“ und „Privat“ die Originale mit allem, was darunter \
             steht."
        ),
        "{elsewhere}"
    );
    let going = stop(busy()).said(&[task(), left("Brot", "L1", Waits)]);
    assert!(
        going.contains("„Brot“ wurde verschoben. Das Original in „Haushalt“ löscht"),
        "{going}"
    );
    let gone = stop(busy()).said(&[row("Einkaufen")]);
    assert!(
        gone.ends_with("Steht es danach noch in der alten Liste, lösche es dort."),
        "{gone}"
    );
}

#[test]
fn a_task_that_stayed_the_one_it_was_has_nothing_to_add_again() {
    let in_place = Stop {
        in_place: true,
        ..stop(busy())
    };
    assert_eq!(
        in_place.said(&[row("Einkaufen")]),
        "„Einkaufen“ wurde verschoben, aber ohne die Unteraufgabe „Milch“, denn der Anbieter ist \
         gerade ausgelastet. Was fehlt, gehört weiter zu „Einkaufen“, steht aber noch am alten \
         Platz. Verschiebe es später selbst."
    );
}

#[test]
fn a_stop_names_a_busy_provider_once_and_the_status_right_after_why() {
    let short = without(task(), &[(Assignees, Some(&busy()))]);
    let rows = [short, row("Brot")];
    let with_status = Stop {
        status_left: true,
        ..stop(busy())
    };
    let said = with_status.said(&rows);
    assert_eq!(said.matches("ausgelastet").count(), 1, "{said}");
    // The moved subtask missed it as well as the one that did not go.
    assert!(
        said.contains(
            "ist gerade ausgelastet. Deshalb haben die Unteraufgaben den neuen Status von \
             „Einkaufen“ nicht übernommen. Das Original"
        ),
        "{said}"
    );
    let refused = stop(Error::Forbidden("HTTP 403".into())).said(&rows);
    assert_eq!(refused.matches("ausgelastet").count(), 1, "{refused}");
}
