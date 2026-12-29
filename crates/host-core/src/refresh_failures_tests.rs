use cal_core::message::spoken::say;

use super::*;
use crate::cache::FailingAccount;
use RefreshCause::{Access, Auth, Busy, Other};

const ALL: [RefreshCause; 4] = [Other, Busy, Auth, Access];

fn error(scope: &str, cause: RefreshCause, read: Option<&str>) -> ContainerRefreshError {
    ContainerRefreshError {
        scope: scope.into(),
        container_id: String::new(),
        container_name: None,
        error: "as the provider says".into(),
        last_success_at: read.map(Into::into),
        cause,
    }
}

fn account(id: &str, errors: Vec<ContainerRefreshError>) -> AccountRefreshErrors {
    AccountRefreshErrors {
        account_id: id.into(),
        cause: errors.iter().map(|error| error.cause).max().unwrap(),
        errors,
    }
}

fn fails(id: &str, cause: RefreshCause) -> AccountRefreshErrors {
    account(id, vec![error("events", cause, None)])
}

fn shown(failing: &[AccountRefreshErrors]) -> RefreshFailures {
    let names = [("a", "Arbeit"), ("z", "Zuhause")];
    let names = names.map(|(id, name)| (id.to_owned(), name.to_owned()));
    RefreshFailures::new(failing, &names.into())
}

/// What is said of an account with these errors: its note, then its entries.
fn lines(errors: Vec<ContainerRefreshError>) -> Vec<String> {
    let shown = shown(&[account("a", errors)]);
    let account = &shown.accounts[0];
    std::iter::once(&account.note)
        .chain(account.entries.iter().map(|entry| &entry.said))
        .map(|line| say("de", line))
        .collect()
}

fn pass(failing: &[(&str, &str, RefreshCause)], all_failed: bool) -> PassOutcome {
    PassOutcome {
        failing: failing
            .iter()
            .map(|&(id, name, cause)| FailingAccount {
                account_id: id.into(),
                name: name.into(),
                cause,
            })
            .collect(),
        all_failed,
    }
}

#[test]
fn the_end_of_a_pass_names_who_is_not_up_to_date() {
    let two = [("z", "Zuhause", Other), ("a", "Arbeit", Access)];
    for (outcome, said) in [
        (None, "Aktualisierung externer Daten beendet."),
        (Some(pass(&[], false)), "Externe Daten aktualisiert."),
        (
            Some(pass(&two, false)),
            "Externe Daten aktualisiert, außer: Arbeit und Zuhause.",
        ),
        (
            Some(pass(&two, true)),
            "Externe Daten konnten nicht aktualisiert werden.",
        ),
        // Nothing was read, and nothing shows it before it happens again.
        (
            Some(pass(&[], true)),
            "Aktualisierung externer Daten beendet.",
        ),
    ] {
        assert_eq!(
            say(
                "de",
                &pass_ended(outcome.as_ref(), CollationLanguage::from_tag("de"))
            ),
            said
        );
    }
}

#[test]
fn an_account_is_warned_of_once_and_again_when_it_grows_worse() {
    let mut told = ToldFailures::default();
    let mut news = |failing: &[AccountRefreshErrors]| say("de", &told.news(failing));
    let announced = |cause| say("de", &by_cause("announce", cause));

    let first = news(&[fails("a", Auth)]);
    assert_eq!(first, announced(Auth));
    assert!(first.contains("Anmeldeproblem"), "{first}");
    assert_eq!(news(&[fails("a", Auth)]), "");
    // Worded by what is new, not by the worse that is known.
    assert_eq!(news(&[fails("a", Auth), fails("z", Busy)]), announced(Busy));
    // It eases, and is as bad as before again.
    assert_eq!(news(&[fails("a", Other), fails("z", Busy)]), "");
    assert_eq!(news(&[fails("a", Auth), fails("z", Busy)]), "");
    let worse = [fails("a", Access), fails("z", Auth)];
    assert_eq!(news(&worse), announced(Access));
    // Read again, and then no more.
    assert_eq!(news(&[]), "");
    assert_eq!(news(&[fails("a", Other)]), announced(Other));
}

#[test]
fn what_the_end_of_a_pass_named_is_not_warned_of_as_well() {
    let ended = |told: &mut ToldFailures, cause, all_failed| {
        told.named(&pass(&[("a", "Arbeit", cause)], all_failed));
        say("de", &told.news(&[fails("a", cause)]))
    };
    let mut told = ToldFailures::default();
    assert_eq!(ended(&mut told, Other, false), "");
    // The sentence does not say that it is worse now.
    let worse = ended(&mut told, Auth, false);
    assert_eq!(worse, say("de", &by_cause("announce", Auth)));
    // "Nothing could be updated" names nobody.
    let nobody = ended(&mut ToldFailures::default(), Auth, true);
    assert_eq!(nobody, worse);
}

#[test]
fn every_cause_has_its_words() {
    for cause in ALL {
        let failing = shown(&[fails("a", cause)]);
        let account = &failing.accounts[0];
        assert_eq!(account.cause, cause);
        for language in ["de", "en"] {
            for said in [&account.row, &failing.banner, &by_cause("announce", cause)] {
                let said = say(language, said);
                assert!(said.ends_with('.'), "{language} {cause:?}: {said}");
            }
        }
    }
    // The worst of them stands for all.
    let all = shown(&[fails("a", Busy), fails("z", Auth), fails("gone", Access)]);
    assert_eq!(all.banner, by_cause("banner", Auth));
    assert_eq!(all.accounts.len(), 2);
    assert_eq!(
        say("de", &all.accounts[1].heading),
        "Aktualisierungsprobleme bei Zuhause"
    );
    assert_eq!(shown(&[]), RefreshFailures::default());
}

#[test]
fn an_entry_says_what_it_is_and_how_old() {
    let named = ContainerRefreshError {
        container_name: Some("Familie".into()),
        error: format!("  down\n\n for {}", "ä".repeat(200)),
        ..error("events", Other, Some("2026-12-24T09:00:00Z"))
    };
    let said = lines(vec![named, error("task_lists", Auth, None)]);
    assert_eq!(said[0], "");
    let cut = "ä".repeat(150);
    assert_eq!(
        said[1],
        format!(
            "Familie: down for {cut}…. Letzte erfolgreiche Aktualisierung: \
             24. Dezember 2026 um 09:00."
        )
    );
    assert_eq!(
        said[2],
        "Aufgabenlisten-Katalog: as the provider says. Noch nie erfolgreich aktualisiert."
    );
}

/// Never what was recorded: "access denied: provider-busy: …" reads like a failed sign-in.
#[test]
fn a_busy_provider_is_said_to_be_busy() {
    let said = lines(vec![error("events", Busy, None)]);
    assert!(said[0].contains("von selbst erneut"), "{said:?}");
    assert!(
        said[1].starts_with("Kalender: Der Anbieter ist ausgelastet."),
        "{said:?}"
    );
}

#[test]
fn what_the_system_withholds_is_one_line() {
    let read = |at| Some(at);
    let said = lines(vec![
        error("calendars", Access, read("2026-09-20T10:00:00Z")),
        error("task_lists", Access, read("2026-09-18T08:00:00Z")),
        error("contacts", Other, read("2026-01-01T00:00:00Z")),
    ]);
    assert_eq!(said.len(), 2);
    assert!(
        said[0].contains("die Kalender und die Erinnerungen"),
        "{said:?}"
    );
    assert!(
        said[0].ends_with("18. September 2026 um 08:00."),
        "the oldest of it: {said:?}"
    );
    let never = lines(vec![
        error("calendars", Access, read("2026-09-18T08:00:00Z")),
        error("events", Access, None),
    ]);
    assert!(
        never[0].ends_with("Noch nie erfolgreich aktualisiert."),
        "{never:?}"
    );
    let unknown = lines(vec![error("events", Access, None)]);
    assert!(
        unknown[0].contains("die Daten dieses Kontos"),
        "{unknown:?}"
    );
}
