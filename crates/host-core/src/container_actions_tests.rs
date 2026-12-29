//! What is asked, written and said of containers, against the real local store and a
//! provider that says what it was asked ([`crate::containers::tests`]).

use cal_core::message::spoken::say;
use cal_core::outcome::Stands;
use cal_core::question::{Ahead, Question};

use super::*;
use crate::containers::tests::{section, with, Provider, ACC};
use crate::write_fixture::Store;

fn actions(store: &Store) -> ContainerActions<'_> {
    ContainerActions(store.containers())
}

/// How much stands, and what is said.
fn told(outcome: &Outcome) -> (Stands, String) {
    (outcome.stands, say("de", &outcome.said))
}

fn whole(said: &str) -> (Stands, String) {
    (Stands::Whole, said.to_owned())
}

fn at(kind: SourceKind, id: &str, name: &str) -> ContainerAt {
    ContainerAt {
        kind,
        id: id.to_owned(),
        name: name.to_owned(),
    }
}

/// With every question answered.
fn sure() -> Said {
    Said {
        answers: [("sure".to_owned(), "yes".to_owned())].into(),
        go: true,
    }
}

fn asked<T: std::fmt::Debug>(step: Step<T>) -> Question {
    match step {
        Step::Ask(question) => question,
        other => panic!("{other:?}"),
    }
}

fn done(step: Step<Outcome>) -> (Stands, String) {
    match step {
        Step::Done(outcome) => told(&outcome),
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn what_is_created_is_named_without_the_blanks_around_it() {
    let (provider, store) = with(Provider::default());
    let new = |name: &str| {
        let (name, account_id) = (name.to_owned(), ACC.to_owned());
        NewContainer::Tasks { name, account_id }
    };
    let actions = actions(&store);
    let made = actions.create(new(" Haus ")).await;
    let said = "Aufgabenliste „Haus\" wurde angelegt.";
    assert_eq!(told(&made.outcome), whole(said));
    assert_eq!(made.id.as_deref(), Some("new"));
    assert_eq!(provider.asked(), ["create Haus"]);
    let unnamed = actions.create(new("  ")).await;
    let missing = "Bitte gib einen Namen ein.".to_owned();
    assert_eq!(told(&unnamed.outcome), (Stands::Nothing, missing));
    assert_eq!((unnamed.id, provider.asked()), (None, Vec::new()));
}

/// Whose name it is now is said, and an empty one gives back the provider's.
#[tokio::test]
async fn a_new_name_says_where_it_counts() {
    use SourceKind::{Calendars, Contacts};
    let renamed = |store: &Store, kind, name: &'static str| {
        let kept = store.containers();
        let id = if kind == Contacts { "book" } else { "both" };
        let at = at(kind, id, "Alt");
        async move { told(&ContainerActions(kept).rename(at, name).await) }
    };
    let (provider, store) = with(Provider::default());
    let there = "Umbenannt zu „Neu\" — auch beim Anbieter.";
    assert_eq!(renamed(&store, Calendars, " Neu ").await, whole(there));
    assert_eq!(provider.asked(), ["rename both to Neu"]);
    assert_eq!(renamed(&store, Calendars, "Alt").await, whole(""));
    assert_eq!(renamed(&store, Contacts, "").await.0, Stands::Nothing);
    assert_eq!(provider.asked(), [""; 0]);

    let (provider, store) = with(Provider {
        no_names: true,
        ..Default::default()
    });
    let kept = || store.name_here("both", ContainerKind::Calendar);
    let here = renamed(&store, Calendars, "Neu").await.1;
    assert!(here.contains("nur in Aperio"), "{here}");
    assert_eq!(kept().as_deref(), Some("Neu"));
    provider.asked();
    let given_back = "Standardname wiederhergestellt.";
    assert_eq!(renamed(&store, Calendars, " ").await, whole(given_back));
    assert_eq!((kept(), provider.asked()), (None, Vec::new()));
    let refused = renamed(&store, Contacts, "Neu").await;
    assert_eq!(refused.0, Stands::Nothing);

    // One of Aperio's own has no other name to go back to.
    let own = store.containers().create_calendar("Alt", None).unwrap().id;
    let own = at(Calendars, &own, "Alt");
    let unnamed = actions(&store).rename(own, "").await;
    assert_eq!(told(&unnamed).1, "Bitte gib einen Namen ein.");
}

#[tokio::test]
async fn a_colour_that_is_gone_is_given_to_nothing() {
    let store = Store::new();
    let own = store.containers().create_calendar("Haus", None).unwrap().id;
    let own = at(SourceKind::Calendars, &own, "Haus");
    let gone = Some(ColorLabelId::new("gone"));
    assert_eq!(actions(&store).colour(&own, gone).stands, Stands::Nothing);
    let kept = store.local.get_calendar_by_id(&own.id).unwrap().unwrap();
    assert_eq!(kept.color_label, None);
}

/// The question names the account, and a calendar that goes along; nothing is deleted
/// until it is answered and put away.
#[tokio::test]
async fn a_list_is_deleted_once_you_are_sure() {
    let (provider, store) = with(Provider::default());
    let actions = actions(&store);
    let both = at(SourceKind::Tasks, "both", "Haus");
    let question = asked(actions.remove(&both, &Said::default()).await);
    let text = say("de", &question.text);
    assert!(
        text.contains("„Haus“ ist bei Work zugleich ein Kalender"),
        "{text}"
    );
    let answered = Said {
        go: false,
        ..sure()
    };
    let ready = actions.remove(&both, &answered).await;
    assert_eq!(ready, Step::Ready(Ahead::default()));
    assert_eq!(provider.asked(), [""; 0]);
    let gone = "Aufgabenliste „Haus\" wurde gelöscht.";
    assert_eq!(done(actions.remove(&both, &sure()).await), whole(gone));
    assert_eq!(provider.asked(), ["delete both"]);

    let own = store.containers().create_calendar("Haus", None).unwrap().id;
    let own = at(SourceKind::Calendars, &own, "Haus");
    let question = asked(actions.remove(&own, &Said::default()).await);
    assert!(say("de", &question.text).starts_with("„Haus“ und alle enthaltenen Termine"));
}

/// A section of an account: its provider hears of its name alone, and only where that is
/// another. Its colour is this device's.
#[tokio::test]
async fn a_section_is_written_as_far_as_it_is_another() {
    let (provider, store) = with(Provider::default());
    let actions = actions(&store);
    let red = store.local.create_color_label("Rot", "#ff0000").unwrap().id;
    let save = |before: Option<&Section>, name: &str, colour: Option<&ColorLabelId>| {
        let save = SectionToSave {
            list_id: "both".into(),
            before: before.cloned(),
            name: name.into(),
            colour: colour.cloned(),
        };
        actions.save_section(save)
    };
    let made = save(None, " Heute ", Some(&red)).await;
    let said = "Abschnitt „Heute\" wurde angelegt.";
    assert_eq!(told(&made.outcome), whole(said));
    assert_eq!(provider.asked(), ["call section s-new of both Heute"]);
    let made = made.section.unwrap();
    assert_eq!(made.color_label.as_ref(), Some(&red));
    let colours = || {
        let shared = store.db.shared();
        let repo = crate::overrides::OverridesRepo::new(&shared);
        repo.list_section_color_overrides().unwrap().len()
    };
    assert_eq!(colours(), 1);

    let same = save(Some(&made), "Heute", Some(&red)).await;
    assert_eq!(told(&same.outcome), whole(""));
    assert_eq!(same.section.as_ref(), Some(&made));
    let renamed = save(Some(&made), "Morgen", Some(&red)).await;
    let said = "Abschnitt in „Morgen\" umbenannt.";
    assert_eq!(told(&renamed.outcome), whole(said));
    assert_eq!(provider.asked(), ["call section s-new of both Morgen"]);
    assert_eq!(colours(), 1, "a new name leaves the colour");
    let renamed = renamed.section.unwrap();
    let plain = save(Some(&renamed), "Morgen", None).await;
    let said = "Farbe für Abschnitt „Morgen\" entfernt.";
    assert_eq!(told(&plain.outcome), whole(said));
    assert_eq!((colours(), provider.asked()), (0, Vec::new()));

    let nameless = save(None, " ", None).await;
    assert_eq!(nameless.outcome.stands, Stands::Nothing);
    assert_eq!(provider.asked(), [""; 0]);
}

/// The section stands, and creating it again would make two.
#[tokio::test]
async fn a_section_whose_colour_failed_stands_all_the_same() {
    let (_, store) = with(Provider::default());
    let save = |before: Option<Section>, name: &str| SectionToSave {
        list_id: "both".into(),
        before,
        name: name.into(),
        colour: Some(ColorLabelId::new("gone")),
    };
    let actions = actions(&store);
    let made = actions.save_section(save(None, "Heute")).await;
    let (stands, said) = told(&made.outcome);
    assert_eq!(stands, Stands::Partly);
    assert!(said.contains("beim Speichern der Farbe"), "{said}");
    let made = made.section.unwrap();
    assert_eq!(made.color_label, None);
    // Nothing was written before the colour.
    let kept = actions
        .save_section(save(Some(made.clone()), "Heute"))
        .await;
    assert_eq!(kept.outcome.stands, Stands::Nothing);
    assert_eq!(kept.section, Some(made));
}

#[tokio::test]
async fn a_section_its_provider_refuses_is_as_it_was() {
    let (_, store) = with(Provider {
        is_busy: true,
        ..Default::default()
    });
    let actions = actions(&store);
    let save = SectionToSave {
        list_id: "both".into(),
        before: None,
        name: "Heute".into(),
        colour: None,
    };
    let refused = actions.save_section(save).await;
    assert_eq!(refused.outcome.stands, Stands::Nothing);
    assert_eq!(refused.section, None);
    let today = section("s1", "both", "Heute");
    let refused = done(actions.remove_section(&today, &sure()).await);
    assert_eq!(refused.0, Stands::Nothing);
    assert!(!refused.1.is_empty());
}
