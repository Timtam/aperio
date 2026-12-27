//! New contacts that wait, with their picture.

use cal_core::operation::{is_own_name, OperationKind};
use cal_core::{WriteLeftover, PHOTO_STEP};

use super::*;
use crate::contact_save::{
    contact_photo, create_contact, delete_contact_photo, set_contact_photo, PhotoChange,
};
use crate::operations::new_items::created_among;

/// Another address book of the account.
const OTHER: &str = "book-b";

pub(super) fn new(name: &str) -> NewContact {
    NewContact {
        photo: None,
        ..NewContact::copy_of(&contact(name), None)
    }
}

pub(super) fn picture(of: u8) -> ContactPhoto {
    ContactPhoto {
        content_type: "image/png".into(),
        data: vec![of, 2, 3],
    }
}

pub(super) fn with_picture(name: &str) -> NewContact {
    NewContact {
        photo: Some(picture(1)),
        ..new(name)
    }
}

impl Fixture {
    /// Create `new` without a connection.
    async fn creates_later(&self, new: NewContact) -> Contact {
        self.offline();
        let asked = format!("create {} in {BOOK}", new.display_name);
        let shown = create_contact(&self.host(), BOOK, new).await.unwrap();
        assert_eq!(shown.pending, Some(PendingMark::NotSent));
        assert!(is_own_name(&shown.id));
        assert_eq!(self.people.asked(), [asked]);
        shown
    }

    /// Create `new`, whose answer gets lost though it arrived.
    async fn loses(&self, new: NewContact) -> Contact {
        self.answers(Answer::Lost(Error::Network("reset".into())));
        let shown = create_contact(&self.host(), BOOK, new).await.unwrap();
        assert_eq!(shown.pending, Some(PendingMark::Unconfirmed));
        self.people.asked();
        shown
    }

    /// The names a view of the book shows beside the two contacts that stood there before.
    fn names(&self) -> Vec<String> {
        let rows = self.store.cache.shown_contacts(ACC, BOOK).unwrap();
        let names = rows.into_iter().map(|row| row.display_name);
        names
            .filter(|name| name != "Ada" && name != "Grace")
            .collect()
    }

    /// Save `opened`, changed as `change` does, and its picture with it.
    async fn saves_with(
        &self,
        opened: Contact,
        change: impl FnOnce(&mut Contact),
        to: Option<ContactPhoto>,
    ) -> cal_core::Result<Contact> {
        let mut edit = opened.clone();
        change(&mut edit);
        update_contact(&self.host(), edit, Some(opened), Some(PhotoChange { to })).await
    }

    async fn photo_of(&self, id: &str) -> Option<ContactPhoto> {
        contact_photo(&self.host(), id, Some(BOOK)).await.unwrap()
    }

    pub(super) fn kept_photos(&self) -> i64 {
        let sql = "SELECT count(*) FROM new_contact_photos";
        let count = |c: &rusqlite::Connection| c.query_row(sql, [], |r| r.get(0));
        self.store.db.with_read_conn(count).unwrap()
    }
}

/// Without a connection it stands in its book with its picture, and both go out later. A
/// surface that was open since before goes on with the contact that stands.
#[tokio::test]
async fn a_new_contact_waits_with_its_picture() {
    let f = Fixture::new().await;
    let shown = f.creates_later(with_picture("Emmy")).await;
    assert!(shown.has_photo);
    assert_eq!(f.shown(&shown.id), Some(shown.clone()));
    assert_eq!(f.photo_of(&shown.id).await, Some(picture(1)));
    assert!(!f.store.heard.take().is_empty(), "a birthday may be in it");
    let listed = f.listed().remove(0);
    assert_eq!(listed.kind, OperationKind::CreateContact);
    assert_eq!(listed.title, "Emmy");

    f.later().await;
    let asked = ["read book-a", "create Emmy in book-a", "read book-a"];
    assert_eq!(f.people.asked(), asked);
    assert_eq!(f.states(), [OperationState::Landed]);
    assert_eq!(f.operations.news().unwrap()[0].reason, None);
    let row = f.shown("new2").unwrap();
    assert_eq!(
        (row.was.as_deref(), row.pending),
        (Some(shown.id.as_str()), None)
    );
    assert_eq!(f.names(), ["Emmy"]);
    assert_eq!(f.kept_photos(), 0);
    assert_eq!(f.photo_of(&shown.id).await, Some(picture(1)));
    let saved = f
        .saves_over(shown.clone(), notes("Göttingen"))
        .await
        .unwrap();
    assert_eq!(saved.id, "new2");
    assert_eq!(
        f.people.row("new2").unwrap().notes.as_deref(),
        Some("Göttingen")
    );
    assert_eq!(f.deletes(&shown.id).await.unwrap(), None);
    assert_eq!(f.people.row("new2"), None);
}

/// What you do to it before it goes out is part of it, and one you delete never goes out.
#[tokio::test]
async fn what_you_do_to_a_waiting_contact_is_done_here() {
    let f = Fixture::new().await;
    let shown = f.creates_later(with_picture("Emmy")).await;
    let saved = f
        .saves_over(shown.clone(), notes("Göttingen"))
        .await
        .unwrap();
    assert_eq!(saved.id, shown.id);
    assert_eq!(saved.notes.as_deref(), Some("Göttingen"));
    let host = f.host();
    set_contact_photo(&host, &shown.id, Some(BOOK), picture(7))
        .await
        .unwrap();
    assert_eq!(f.photo_of(&shown.id).await, Some(picture(7)));
    let gone = f.creates_later(with_picture("Hedy")).await;
    assert_eq!(f.deletes(&gone.id).await.unwrap(), None);
    let bare = f.creates_later(with_picture("Lise")).await;
    delete_contact_photo(&host, &bare.id, Some(BOOK))
        .await
        .unwrap();
    assert!(!f.shown(&bare.id).unwrap().has_photo);
    assert_eq!(f.people.asked(), [""; 0]);

    f.later().await;
    assert_eq!(f.names(), ["Emmy", "Lise"]);
    let emmy = f.people.row("new2").unwrap();
    assert_eq!(emmy.notes.as_deref(), Some("Göttingen"));
    assert_eq!(f.photo_of("new2").await, Some(picture(7)));
    assert_eq!(f.photo_of("new3").await, None);
    // Nothing is left to do for the one that never came.
    assert_eq!(f.deletes(&gone.id).await.unwrap(), None);
    let late = set_contact_photo(&host, &gone.id, Some(BOOK), picture(1)).await;
    assert!(matches!(late, Err(Error::NotFound(_))), "{late:?}");
    let late = f.saves_over(gone, notes("Vienna")).await;
    assert!(matches!(late, Err(Error::NotFound(_))), "{late:?}");
}

/// A save of a contact still to be created takes its picture along, whatever else it
/// changes, and wherever that is to be created; one that stands is left as it is.
#[tokio::test]
async fn a_save_takes_the_picture_along() {
    let f = Fixture::new().await;
    f.store.registry.note_contact_list_route(OTHER, ACC);
    let emmy = f.creates_later(with_picture("Emmy")).await;
    let change = notes("Göttingen");
    let saved = f.saves_with(emmy.clone(), change, Some(picture(7))).await;
    assert!(saved.unwrap().has_photo);
    let saved = f.saves_with(emmy.clone(), |_| {}, None).await.unwrap();
    assert!(!saved.has_photo && !f.shown(&emmy.id).unwrap().has_photo);
    assert_eq!(saved.notes.as_deref(), Some("Göttingen"));
    let saved = f.saves_with(emmy, |_| {}, Some(picture(8))).await;
    assert!(saved.unwrap().has_photo);

    let hedy = f.creates_later(with_picture("Hedy")).await;
    let there = |row: &mut Contact| row.list_id = OTHER.into();
    let moved = f.saves_with(hedy.clone(), there, None).await.unwrap();
    assert_eq!((moved.list_id.as_str(), moved.has_photo), (OTHER, false));
    let lise = f.creates_later(new("Lise")).await;
    let moved = f.saves_with(lise.clone(), there, Some(picture(9))).await;
    assert!(moved.unwrap().has_photo);

    f.later().await;
    assert_eq!(f.photo_of("new2").await, Some(picture(8)));
    let mut elsewhere = Vec::new();
    for id in ["new3", "new4"] {
        elsewhere.push(contact_photo(&f.host(), id, Some(OTHER)).await.unwrap());
    }
    assert_eq!(elsewhere, [None, Some(picture(9))]);
    assert_eq!(f.kept_photos(), 0);

    let ada = f.shown("new2").unwrap();
    let saved = f.saves_with(ada, notes("Bryn Mawr"), None).await.unwrap();
    // It goes by its provider's name, so its picture is for the surface to write.
    assert_eq!(saved.id, "new2");
    assert_ne!(saved.was.as_ref(), Some(&saved.id));
    assert_eq!(f.photo_of("new2").await, Some(picture(8)));
}

/// While nobody knows whether it arrived, its fields wait and its picture does not: that is
/// said as a save that stands in part.
#[tokio::test]
async fn a_picture_that_cannot_wait_is_named() {
    let f = Fixture::new().await;
    let shown = f.loses(with_picture("Emmy")).await;
    let saved = f.saves_with(shown.clone(), notes("Göttingen"), Some(picture(7)));
    let facts = saved.await.unwrap_err().to_write_error();
    assert_eq!(facts.leftover, Some(WriteLeftover::PartlySaved));
    assert_eq!(facts.step.as_deref(), Some("photo"));
    let cause = facts.cause.unwrap().refusal;
    assert_eq!(cause, Some(WriteRefusal::EarlierChangeWaits));
    let row = f.shown(&shown.id).unwrap();
    assert_eq!(row.notes.as_deref(), Some("Göttingen"));
}

/// Its answer got lost, and its provider writes the name another way: it is found by the
/// parts of that, not created twice. While nobody knows, no picture is hung on it.
#[tokio::test]
async fn a_lost_contact_is_found_again() {
    let f = Fixture::new().await;
    let emmy = NewContact {
        given_name: Some("Emmy".into()),
        family_name: Some("Noether".into()),
        ..with_picture("Emmy Noether")
    };
    let shown = f.loses(emmy).await;
    let late = set_contact_photo(&f.host(), &shown.id, Some(BOOK), picture(7)).await;
    let refusal = late.unwrap_err().refusal();
    assert_eq!(refusal, Some(WriteRefusal::EarlierChangeWaits));
    f.people
        .elsewhere("new2", |row| row.display_name = "Noether, Emmy".into());
    f.later().await;
    // The save that failed has the book read as well.
    let asked = f.people.asked();
    assert!(
        asked.iter().all(|asked| asked == "read book-a"),
        "{asked:?}"
    );
    assert_eq!(f.names(), ["Noether, Emmy"]);
    assert_eq!(f.states(), [OperationState::Landed]);
    assert_eq!(f.operations.news().unwrap()[0].reason, None);
}

/// Somebody of the same name is not the one whose answer got lost.
#[tokio::test]
async fn a_namesake_is_not_taken_for_a_lost_contact() {
    for (email, state) in [
        (Some("emmy@example.org"), OperationState::Question),
        (None, OperationState::Question),
    ] {
        let f = Fixture::new().await;
        let emmy = NewContact {
            emails: vec!["noether@example.org".into()],
            ..new("Emmy")
        };
        f.answers(Answer::Fails(Error::Network("reset".into())));
        create_contact(&f.host(), BOOK, emmy).await.unwrap();
        let namesake = Contact {
            display_name: "Emmy".into(),
            emails: email.into_iter().map(Into::into).collect(),
            ..contact("theirs")
        };
        f.people.rows.lock().unwrap().push(namesake);
        f.later().await;
        assert_eq!(f.states(), [state]);
        assert_eq!(f.people.rows.lock().unwrap().len(), 3);
    }
}

/// Its book finds it by the key it went out with: somebody of the same name is not asked
/// about, and what was renamed since is still the one. It has its picture, which nobody
/// misses.
#[tokio::test]
async fn a_lost_contact_is_found_by_its_key() {
    for arrived in [true, false] {
        let people = People {
            keyed: true,
            ..People::default()
        };
        let f = Fixture::with(people).await;
        let lost = Error::Network("reset".into());
        f.answers(match arrived {
            true => Answer::Lost(lost),
            false => Answer::Fails(lost),
        });
        let emmy = with_picture("Emmy");
        create_contact(&f.host(), BOOK, emmy).await.unwrap();
        let theirs = Contact {
            display_name: "Emmy".into(),
            emails: vec!["other@example.org".into()],
            ..contact("theirs")
        };
        if arrived {
            f.people
                .elsewhere("new2", |row| row.display_name = "Noether".into());
        }
        f.people.rows.lock().unwrap().push(theirs);
        f.later().await;
        assert_eq!(f.states(), [OperationState::Landed]);
        assert_eq!(f.operations.news().unwrap()[0].reason, None, "{arrived}");
        assert_eq!(f.kept_photos(), 0);
        assert_eq!(f.people.rows.lock().unwrap().len(), 4);
        let keys = f.people.keys.lock().unwrap();
        assert!(keys
            .iter()
            .all(|(key, _)| key.is_some() && *key == keys[0].0));
        assert_eq!(keys.len(), if arrived { 1 } else { 2 });
    }
}

/// The book it is read from may spell its address otherwise than the answer to its creation.
/// One at that very address goes before.
#[test]
fn a_created_contact_is_found_under_another_spelling() {
    let rows = || {
        let other = contact("/book/other.vcf|new@aperio");
        vec![other, contact("/book/new@aperio.vcf|new@aperio")]
    };
    let found = |rows, created: &str| created_among(rows, created).map(|row: Contact| row.id);
    let spelled = "/book/new%40aperio.vcf|new@aperio";
    assert_eq!(
        found(rows().split_off(1), spelled),
        Some(rows()[1].id.clone())
    );
    assert_eq!(found(rows(), &rows()[1].id), Some(rows()[1].id.clone()));
    assert_eq!(found(rows(), "/book/nobody.vcf|nobody@aperio"), None);
}

/// It stands, but its provider did not take the picture: that is said, once.
#[tokio::test]
async fn a_picture_that_was_left_out_is_told() {
    for lost in [false, true] {
        let f = Fixture::with(People {
            blind: true,
            ..People::default()
        })
        .await;
        match lost {
            true => f.loses(with_picture("Emmy")).await,
            false => f.creates_later(with_picture("Emmy")).await,
        };
        f.later().await;
        assert_eq!(f.states(), [OperationState::Landed]);
        let news = f.operations.news().unwrap();
        let step = news[0].reason.as_ref().and_then(|why| why.step.clone());
        assert_eq!(step.as_deref(), Some(PHOTO_STEP), "{news:?}");
        assert_eq!(f.kept_photos(), 0);
        assert!(!f.shown("new2").unwrap().has_photo);
    }
}

/// Whoever deletes the contact by then misses no picture.
#[tokio::test]
async fn the_picture_of_a_contact_you_deleted_is_not_missed() {
    let f = Fixture::with(People {
        blind: true,
        ..People::default()
    })
    .await;
    f.loses(with_picture("Emmy")).await;
    read_again().await;
    assert_eq!(f.deletes("new2").await.unwrap(), None);
    f.later().await;
    assert_eq!((f.names(), f.kept_photos()), (vec![], 0));
    let news = f.operations.news().unwrap();
    assert!(news.iter().all(|news| news.reason.is_none()), "{news:?}");
}

/// [`the_picture_of_a_contact_you_deleted_is_not_missed`] where you deleted it before
/// anything showed that it stands.
#[tokio::test]
async fn nor_is_that_of_one_you_deleted_by_its_own_name() {
    let f = Fixture::with(People {
        blind: true,
        ..People::default()
    })
    .await;
    let shown = f.loses(with_picture("Emmy")).await;
    f.deletes(&shown.id).await.unwrap();
    f.later().await;
    assert_eq!((f.names(), f.kept_photos()), (vec![], 0));
    let news = f.operations.news().unwrap();
    assert!(news.iter().all(|news| news.reason.is_none()), "{news:?}");
}

/// Turned away it stays in the list alone, and saved from its open editor it is tried
/// anew, with its picture.
#[tokio::test]
async fn a_refused_contact_can_be_tried_anew() {
    let f = Fixture::new().await;
    let shown = f.creates_later(with_picture("Emmy")).await;
    f.answers(Answer::Fails(Error::server_refused(400, "no")));
    f.later().await;
    assert_eq!(f.states(), [OperationState::Refused]);
    assert_eq!(f.names(), [""; 0]);
    let saved = f.saves_over(shown, notes("Göttingen")).await.unwrap();
    assert!(saved.has_photo);
    f.later().await;
    assert_eq!(f.states(), [OperationState::Landed]);
    assert_eq!(f.photo_of("new2").await, Some(picture(1)));
    let notes = f.people.row("new2").unwrap().notes;
    assert_eq!(notes.as_deref(), Some("Göttingen"));
}

/// Its editor may name another book as long as it did not go out: of the account, or of
/// this device.
#[tokio::test]
async fn a_waiting_contact_is_moved_here() {
    let f = Fixture::new().await;
    f.store.registry.note_contact_list_route(OTHER, ACC);
    let shown = f.creates_later(with_picture("Emmy")).await;
    let there = |row: &mut Contact| {
        row.list_id = OTHER.into();
        row.notes = Some("Göttingen".into());
    };
    let moved = f.saves_over(shown.clone(), there).await.unwrap();
    assert_eq!((&moved.id, moved.list_id.as_str()), (&shown.id, OTHER));
    assert_eq!(moved.notes.as_deref(), Some("Göttingen"));
    assert_eq!(f.names(), [""; 0]);
    let photo = contact_photo(&f.host(), &shown.id, Some(OTHER)).await;
    assert_eq!(photo.unwrap(), Some(picture(1)));

    let local = &f.store.local;
    let home = local.create_contact_list("Home", None, None).unwrap().id;
    let hedy = f.creates_later(with_picture("Hedy")).await;
    let kept = f
        .saves_over(hedy, |row| row.list_id = home.clone())
        .await
        .unwrap();
    assert_eq!((kept.list_id.as_str(), kept.pending), (home.as_str(), None));
    let photo = local.get_contact_photo(&kept.id).await.unwrap();
    assert_eq!(photo, Some(picture(1)));

    f.later().await;
    let asked = ["read book-b", "create Emmy in book-b", "read book-b"];
    assert_eq!(f.people.asked(), asked);
    let row = f.people.row("new2").unwrap();
    assert_eq!(row.list_id, OTHER);
    assert!(row.has_photo);
}

/// Once it stands nothing moves it: its open editor hears that somebody else was faster.
#[tokio::test]
async fn a_contact_that_stands_by_now_stays_in_its_book() {
    let f = Fixture::new().await;
    f.store.registry.note_contact_list_route(OTHER, ACC);
    let shown = f.creates_later(new("Emmy")).await;
    f.later().await;
    f.people.asked();
    let moved = f.saves_over(shown, |row| row.list_id = OTHER.into()).await;
    assert!(matches!(moved, Err(Error::Conflict(_))), "{moved:?}");
    assert_eq!(f.people.row("new2").unwrap().list_id, BOOK);
    assert_eq!(f.people.asked(), [""; 0]);
}

/// Its answer got lost, and you change what its book shows before anybody looked for it:
/// that was it, whatever it is called now, and nothing is created again.
#[tokio::test]
async fn a_lost_contact_you_change_where_it_stands_is_found() {
    let renamed = |row: &mut Contact| row.display_name = "Amalie".into();
    for (waits, gone) in [(false, false), (false, true), (true, false), (true, true)] {
        let f = Fixture::new().await;
        f.loses(new("Emmy")).await;
        read_again().await;
        let row = f.shown("new2").expect("its book shows it");
        if waits {
            f.offline();
        }
        match gone {
            true => drop(f.deletes("new2").await.unwrap()),
            false => drop(f.saves_over(row, renamed).await.unwrap()),
        }
        if waits {
            // What you changed goes out first.
            let sql = "UPDATE write_operations SET not_before_ms = anchored_at_ms \
                       WHERE item_id = 'new2'";
            let db = &f.store.db;
            db.with_conn(|c| c.execute(sql, [])).unwrap();
            db.with_conn(|c| c.execute("DELETE FROM write_lanes", []))
                .unwrap();
            f.operations.run(Run::Due).await;
        }
        f.later().await;
        let asked = f.people.asked();
        let created = asked.iter().filter(|asked| asked.starts_with("create"));
        assert_eq!(created.count(), 0, "{waits} {gone}: {asked:?}");
        let names: &[&str] = if gone { &[] } else { &["Amalie"] };
        assert_eq!(f.names(), names, "{waits} {gone}");
        let landed = |state: &OperationState| *state == OperationState::Landed;
        assert!(f.states().iter().all(landed), "{:?}", f.states());
    }
}

/// A new picture is a new try as well.
#[tokio::test]
async fn a_refused_contact_goes_out_with_another_picture() {
    for photo in [Some(picture(7)), None] {
        let f = Fixture::new().await;
        let shown = f.creates_later(with_picture("Emmy")).await;
        f.answers(Answer::Fails(Error::server_refused(413, "too large")));
        f.later().await;
        assert_eq!(f.states(), [OperationState::Refused]);
        match photo.clone() {
            Some(photo) => set_contact_photo(&f.host(), &shown.id, Some(BOOK), photo).await,
            None => delete_contact_photo(&f.host(), &shown.id, Some(BOOK)).await,
        }
        .unwrap();
        assert_eq!(f.names(), ["Emmy"]);
        f.later().await;
        assert_eq!(f.states(), [OperationState::Landed]);
        assert_eq!(f.photo_of("new2").await, photo);
    }
}

/// A save that is turned away itself is no new try.
#[tokio::test]
async fn a_refused_contact_stays_so_where_its_save_fails() {
    let f = Fixture::new().await;
    let shown = f.creates_later(new("Emmy")).await;
    f.saves_over(shown.clone(), notes("Göttingen"))
        .await
        .unwrap();
    f.answers(Answer::Fails(Error::server_refused(400, "no")));
    f.later().await;
    let late = f.saves_over(shown, notes("Vienna")).await;
    assert!(matches!(late, Err(Error::Conflict(_))), "{late:?}");
    assert_eq!(f.states(), [OperationState::Refused]);
}

/// Made a group before it goes out it has no picture any more, and none is missed.
#[tokio::test]
async fn a_waiting_contact_that_becomes_a_group_has_no_picture() {
    let f = Fixture::new().await;
    let shown = f.creates_later(with_picture("Emmy")).await;
    f.saves_over(shown, |row| row.members = Some(Vec::new()))
        .await
        .unwrap();
    f.later().await;
    assert_eq!(f.states(), [OperationState::Landed]);
    assert_eq!(f.operations.news().unwrap()[0].reason, None);
    assert!(!f.people.row("new2").unwrap().has_photo);
    assert_eq!(f.kept_photos(), 0);
}
