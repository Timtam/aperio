//! What is asked and said when a contact is saved or deleted ([`crate::contact_actions`]).

use cal_core::contact_form::{contact_form, ContactForm, ContactFormOn};
use cal_core::message::spoken::say;
use cal_core::message::Message;
use cal_core::outcome::Stands;
use cal_core::question::{Answers, Question, Said, Step};

use super::*;
use crate::contact_actions::{ContactActions, ContactDone, ContactToSave};
use crate::reads::ReadHost;
use crate::write_fixture::NoViews;

fn book(id: &str, name: &str, limits: ContactLimits) -> ContactList {
    ContactList {
        id: id.into(),
        name: name.into(),
        ..book_of(limits)
    }
}

impl Moves {
    /// The books "Privat" and "Arbeit", which keeps no notes.
    async fn named() -> Self {
        let m = Self::new().await;
        m.lists(false);
        m
    }

    fn lists(&self, read_only: bool) {
        let home = ContactList {
            read_only,
            ..book(BOOK, "Privat", ContactLimits::default())
        };
        let there = book(TO, "Arbeit", no_notes());
        for (account, people, book) in [(ACC, &self.f.people, home), (THERE, &self.there, there)] {
            *people.books.lock().unwrap() = vec![book.clone()];
            let cache = &self.f.store.cache;
            cache.replace_contact_lists(account, &[book]).unwrap();
        }
    }

    fn actions(&self) -> ContactActions<'_> {
        let store = &self.f.store;
        ContactActions {
            reads: ReadHost {
                local: &store.local,
                registry: &store.registry,
                cache: &store.cache,
                coord: &self.f.coord,
                db: &store.db,
                event_log: &store.log,
                runtime: tokio::runtime::Handle::current(),
                observer: Arc::new(NoViews),
            },
            writes: self.f.host(),
            lang: "de",
        }
    }

    /// Save Ada as `change` leaves her form, and give her the picture `to`.
    async fn edits(
        &self,
        change: impl FnOnce(&mut ContactForm),
        to: Option<ContactPhoto>,
        said: &Said,
    ) -> Step<ContactDone> {
        let contact = self.f.shown("Ada").unwrap();
        let mut form = contact_form(ContactFormOn::Contact {
            contact: contact.clone(),
        });
        change(&mut form);
        let save = ContactToSave {
            form,
            contact: Some(contact),
            photo: to.map(|to| PhotoChange { to: Some(to) }),
        };
        self.actions().save(save, said).await
    }

    async fn makes(&self, name: &str, photo: Option<ContactPhoto>) -> (String, Stands) {
        let form = ContactForm {
            display_name: name.into(),
            ..contact_form(ContactFormOn::New {
                list_id: BOOK.into(),
            })
        };
        let save = ContactToSave {
            form,
            contact: None,
            photo: photo.map(|to| PhotoChange { to: Some(to) }),
        };
        told(self.actions().save(save, &Said::default()).await)
    }
}

fn german(said: &Message) -> String {
    say("de", said)
}

fn told(step: Step<ContactDone>) -> (String, Stands) {
    match step {
        Step::Done(done) => (german(&done.outcome.said), done.outcome.stands),
        step => panic!("{step:?}"),
    }
}

fn asks(step: Step<ContactDone>) -> Question {
    match step {
        Step::Ask(question) => question,
        step => panic!("{step:?}"),
    }
}

fn yes(question: &Question) -> Said {
    let taken = (question.id.clone(), question.choices[0].id.clone());
    Said {
        answers: Answers::from([taken]),
        go: true,
    }
}

fn whole(said: &str) -> (String, Stands) {
    (said.into(), Stands::Whole)
}

#[tokio::test]
async fn a_save_says_what_became_of_it() {
    let m = Moves::named().await;
    let said = Said::default();
    let saved = m.edits(|form| form.notes = "Turin".into(), None, &said);
    assert_eq!(told(saved.await), whole("Ada gespeichert."));
    let notes = m.f.people.row("Ada").unwrap().notes;
    assert_eq!(notes.as_deref(), Some("Turin"));
    let made = m.makes(" Emmy ", Some(picture(1))).await;
    assert_eq!(made, whole("Emmy hinzugefügt."));

    m.f.offline();
    let (said, stands) = m.makes("Hedy", None).await;
    assert!(said.starts_with("Hedy hinzugefügt. Auf diesem Gerät gespeichert."));
    assert_eq!(stands, Stands::Whole);
}

#[tokio::test]
async fn what_is_missing_is_said_and_nothing_written() {
    let m = Moves::named().await;
    let nothing = |said: &str| (said.to_owned(), Stands::Nothing);
    let refused = m.makes(" ", None).await;
    assert_eq!(refused, nothing("Bitte gib einen Anzeigenamen ein."));
    m.lists(true);
    let refused = m.makes("Emmy", None).await;
    let why = "„Emmy“ wurde nicht gespeichert: Aperio kann „Privat“ nicht bearbeiten.";
    assert_eq!(refused, nothing(why));
    assert!(m
        .f
        .people
        .asked()
        .iter()
        .all(|asked| asked.starts_with("read")));
}

/// A picture is written after the contact, which stands without it all the same.
#[tokio::test]
async fn a_picture_that_was_not_taken_is_named() {
    let m = Moves::named().await;
    let saved = m.edits(|_| {}, Some(picture(7)), &Said::default()).await;
    let (said, stands) = told(saved);
    let start = "Ada gespeichert. Das Foto ließ sich nicht ändern. Grund: ";
    assert!(said.starts_with(start), "{said}");
    assert_eq!(stands, Stands::Partly);

    let m = Moves::between(
        People {
            blind: true,
            ..People::default()
        },
        People::default(),
    )
    .await;
    let (said, stands) = m.makes("Emmy", Some(picture(1))).await;
    assert!(said.starts_with("Kontakt Emmy angelegt, aber ohne Foto"));
    assert_eq!(stands, Stands::Partly);
}

/// Before a contact goes to a book that has no place for all of it, you are asked; one
/// that finds everything there goes at once.
#[tokio::test]
async fn a_move_asks_about_what_it_would_lose() {
    let m = Moves::named().await;
    let there = |form: &mut ContactForm| {
        form.list_id = TO.into();
        form.notes = "Turin".into();
    };
    let question = asks(m.edits(there, None, &Said::default()).await);
    let text = german(&question.text);
    assert!(text.starts_with("„Arbeit“ kann nicht alles von Ada behalten. Notizen: Turin."));
    assert_eq!(m.names_there(), [""; 0]);
    let more = |form: &mut ContactForm| {
        there(form);
        form.notes.push_str(", Genua");
    };
    asks(m.edits(more, None, &yes(&question)).await);
    let moved = m.edits(there, None, &yes(&question)).await;
    assert_eq!(told(moved), whole("Ada gespeichert."));
    assert_eq!(m.names_there(), ["Ada"]);
    assert_eq!(m.f.people.row("Ada"), None);
}

/// It is where its picture is, which the new book did not take.
#[tokio::test]
async fn an_original_that_stayed_is_told_of() {
    let m = Moves::to(People {
        blind: true,
        ..People::default()
    })
    .await;
    m.has_picture();
    m.reads().await;
    m.lists(false);
    let there = |form: &mut ContactForm| form.list_id = TO.into();
    let (said, stands) = told(m.edits(there, None, &Said::default()).await);
    assert!(said.starts_with("„Ada“ wurde verschoben, aber ohne Foto"));
    assert!(said.contains("das Original in „Privat“ stehen lassen"));
    assert_eq!(stands, Stands::Partly);
}

#[tokio::test]
async fn a_deletion_asks_first() {
    let m = Moves::named().await;
    let removes = |id: &str, said: Said| {
        let contact = m.f.shown(id).unwrap();
        let m = &m;
        async move { m.actions().remove(&contact, &said).await }
    };
    let question = asks(removes("Ada", Said::default()).await);
    let text = "„Ada“ wirklich löschen? Das kann nicht rückgängig gemacht werden.";
    assert_eq!(german(&question.text), text);
    assert!(m.f.people.row("Ada").is_some());
    let gone = removes("Ada", yes(&question)).await;
    assert_eq!(told(gone), whole("Ada gelöscht."));
    assert_eq!(m.f.people.row("Ada"), None);

    m.f.offline();
    let (said, stands) = told(removes("Grace", yes(&question)).await);
    assert!(said.starts_with("„Grace“ wird gelöscht, "), "{said}");
    assert_eq!(stands, Stands::Whole);

    m.lists(true);
    let refused = removes("Grace", yes(&question)).await;
    let Step::Refused { why } = refused else {
        panic!("{refused:?}");
    };
    assert!(german(&why).contains("schreibgeschützt"));
}

/// A search may find one whose book is not listed. Nobody would find it to delete it.
#[tokio::test]
async fn one_of_a_book_that_is_not_listed_stays() {
    let m = Moves::named().await;
    let contact = Contact {
        list_id: "book-elsewhere".into(),
        ..m.f.shown("Ada").unwrap()
    };
    let refused = m.actions().remove(&contact, &Said::default()).await;
    let Step::Refused { why } = refused else {
        panic!("{refused:?}");
    };
    assert!(german(&why).contains("schreibgeschützt"));
}
