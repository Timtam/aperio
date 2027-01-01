//! Contacts that are moved to an address book of another account, or of this device.

use cal_core::contact_limits::{ContactLimit, ContactLimits, ContactPart};
use cal_core::{GroupMember, OriginalDeletion};

use super::new_contacts::{picture, with_picture};
use super::*;
use crate::contact_save::{contact_losses, contact_photo, create_contact, PhotoChange};

#[path = "contact_actions_tests.rs"]
mod actions;

const THERE: &str = "acc-g";
const TO: &str = "book-g";

/// The account of a [`Fixture`], and another one its contacts are moved to.
struct Moves {
    f: Fixture,
    there: Arc<People>,
}

impl Moves {
    async fn new() -> Self {
        Self::to(People::default()).await
    }

    async fn to(there: People) -> Self {
        Self::between(People::default(), there).await
    }

    async fn between(home: People, there: People) -> Self {
        let (f, there) = (Fixture::with(home).await, Arc::new(there));
        (f.store).contact_account(THERE, "suite", there.clone(), &[TO]);
        f.people.asked();
        Self { f, there }
    }

    /// Ada has a picture at her provider.
    fn has_picture(&self) {
        let photos = &self.f.people.photos;
        photos.lock().unwrap().insert("Ada".into(), picture(1));
        self.f.people.elsewhere("Ada", |row| row.has_photo = true);
    }

    /// The copy arrives, and before the original goes you are asked.
    async fn arrives_and_asks(&self) {
        self.f.operations.pause(THERE, false).unwrap();
        for _ in 0..3 {
            self.f.later().await;
        }
        assert_eq!(self.names_there(), ["Ada"]);
        assert!(self.f.people.row("Ada").is_some());
        let listed = self.f.listed();
        let asks = listed.iter().find(|it| it.of_a_move).unwrap();
        assert_eq!(asks.state, OperationState::Question);
    }

    async fn reads(&self) {
        let cache = &self.f.store.cache;
        let read = refresh_contacts(cache, &*self.f.people, ACC, BOOK);
        read.await.unwrap();
        self.f.people.asked();
    }

    /// Move the contact `id`, as an editor opened just now shows it, to `book`.
    async fn moves(&self, id: &str, book: &str) -> cal_core::Result<Contact> {
        let opened = self.f.shown(id).unwrap();
        let there = |row: &mut Contact| row.list_id = book.into();
        self.f.saves_over(opened, there).await
    }

    /// [`Self::moves`] to the other account, which cannot be reached.
    async fn waits(&self, id: &str) -> Contact {
        let no_route = Answer::Fails(Error::unreached("no route"));
        self.there.writes.lock().unwrap().push_back(no_route);
        let shown = self.moves(id, TO).await.unwrap();
        assert_eq!(shown.pending, Some(PendingMark::NotSent));
        self.there.asked();
        shown
    }

    fn names_there(&self) -> Vec<String> {
        let rows = self.there.rows.lock().unwrap();
        rows.iter().map(|row| row.display_name.clone()).collect()
    }

    fn home(&self) -> String {
        let local = &self.f.store.local;
        local.create_contact_list("Home", None, None).unwrap().id
    }
}

/// It is created there first, with its picture and what the editor changed, and then its
/// original goes.
#[tokio::test]
async fn a_contact_goes_to_another_account() {
    let m = Moves::new().await;
    m.has_picture();
    m.reads().await;
    let opened = m.f.shown("Ada").unwrap();
    let there = |row: &mut Contact| {
        row.list_id = TO.into();
        row.notes = Some("Göttingen".into());
    };
    let moved = m.f.saves_over(opened, there).await.unwrap();
    assert_eq!((moved.list_id.as_str(), moved.pending), (TO, None));
    assert_eq!(moved.original_left_in, None);
    assert!(moved.has_photo);
    assert_eq!(moved.notes.as_deref(), Some("Göttingen"));
    assert_eq!(m.there.asked()[0], "create Ada in book-g");
    assert_eq!(m.f.people.row("Ada"), None);
    assert_eq!(m.f.shown("Ada"), None);
    assert_eq!(m.f.listed().len(), 0);
}

/// Without a connection it stands at its new place already and no more at its old one, and
/// both are made true later.
#[tokio::test]
async fn a_move_waits_for_its_new_account() {
    let m = Moves::new().await;
    let shown = m.waits("Ada").await;
    assert_eq!(shown.list_id, TO);
    assert_eq!(m.f.shown("Ada"), None);
    assert!(m.f.people.row("Ada").is_some());
    let origin = m.f.listed().remove(0).origin.unwrap();
    assert_eq!(origin.list_id, BOOK);
    // Whoever still has it open hears that it was moved.
    let opened = m.f.people.row("Ada").unwrap();
    let saved = m.f.saves_over(opened, notes("late")).await;
    assert!(matches!(saved, Err(Error::NotFound(_))), "{saved:?}");
    let deleted = m.f.deletes("Ada").await;
    assert!(matches!(deleted, Err(Error::NotFound(_))), "{deleted:?}");

    m.f.later().await;
    m.f.later().await;
    assert_eq!(m.names_there(), ["Ada"]);
    assert_eq!(m.f.people.row("Ada"), None);
}

/// Given up, it stands where it was.
#[tokio::test]
async fn a_move_you_discard_leaves_it_where_it_was() {
    let m = Moves::new().await;
    m.waits("Ada").await;
    let id = m.f.listed().remove(0).id;
    m.f.operations.discard(&id).unwrap();
    assert!(m.f.shown("Ada").is_some());
    m.f.later().await;
    assert_eq!(m.names_there(), [""; 0]);
    assert!(m.f.people.row("Ada").is_some());
}

/// Its old provider does not answer: the move stands, and the original goes later.
#[tokio::test]
async fn an_original_that_cannot_go_now_waits() {
    let m = Moves::new().await;
    m.f.offline();
    let moved = m.moves("Ada", TO).await.unwrap();
    let left = moved.original_left_in.unwrap();
    assert_eq!(left.container, BOOK);
    assert_eq!(left.deletion, OriginalDeletion::Waits);
    assert_eq!(m.names_there(), ["Ada"]);
    m.f.later().await;
    assert_eq!(m.f.people.row("Ada"), None);
}

/// The other account has no place for the picture: only the original has it, so that stays.
/// So it is where the move had waited.
#[tokio::test]
async fn an_original_stays_for_its_picture() {
    let blind = || People {
        blind: true,
        ..People::default()
    };
    for waits in [false, true] {
        let m = Moves::to(blind()).await;
        m.has_picture();
        m.reads().await;
        match waits {
            false => {
                let moved = m.moves("Ada", TO).await.unwrap();
                let left = moved.original_left_in.unwrap();
                assert_eq!(left.deletion, OriginalDeletion::Kept);
            }
            true => {
                m.waits("Ada").await;
                m.f.later().await;
                m.f.later().await;
            }
        }
        assert_eq!(m.names_there(), ["Ada"], "{waits}");
        assert!(m.f.people.row("Ada").is_some(), "{waits}");
        assert!(m.f.shown("Ada").is_some(), "{waits}");
    }
}

/// So it does where the picture came through after all, and only the answer to it got lost: you
/// are told why it is still there.
#[tokio::test]
async fn an_original_that_stayed_for_its_picture_is_told_of() {
    let m = Moves::to(People {
        silent: true,
        ..People::default()
    })
    .await;
    m.has_picture();
    m.reads().await;
    m.waits("Ada").await;
    m.f.later().await;
    m.f.later().await;
    assert!(m.there.rows.lock().unwrap()[0].has_photo);
    assert!(m.f.people.row("Ada").is_some());
    let news = m.f.operations.news().unwrap();
    let step = news[0].reason.as_ref().and_then(|why| why.step.clone());
    assert_eq!(step.as_deref(), Some(cal_core::PHOTO_STEP), "{news:?}");
}

/// The save that moves it can take its picture away or give it another one.
#[tokio::test]
async fn a_move_takes_the_picture_of_its_save() {
    for to in [None, Some(picture(7))] {
        let m = Moves::new().await;
        m.has_picture();
        m.reads().await;
        let opened = m.f.shown("Ada").unwrap();
        let mut edit = opened.clone();
        edit.list_id = TO.into();
        let photo = Some(PhotoChange { to: to.clone() });
        let moved = update_contact(&m.f.host(), edit, Some(opened), photo)
            .await
            .unwrap();
        assert_eq!(moved.original_left_in, None);
        let there = m.there.get_contact_photo(&moved.id).await.unwrap();
        assert_eq!(there, to);
        assert_eq!(m.f.people.row("Ada"), None);
    }
}

/// What somebody else changed since the editor was opened goes along, and the same thing
/// changed twice moves nothing.
#[tokio::test]
async fn a_move_takes_along_what_others_changed() {
    let m = Moves::new().await;
    let opened = m.f.shown("Ada").unwrap();
    m.f.people.elsewhere("Ada", org("Royal Society"));
    m.reads().await;
    let there = |row: &mut Contact| {
        row.list_id = TO.into();
        row.organization = Some("Analytical".into());
    };
    let moved = m.f.saves_over(opened.clone(), there).await;
    assert!(matches!(moved, Err(Error::Conflict(_))), "{moved:?}");
    assert_eq!(m.names_there(), [""; 0]);
    let there = |row: &mut Contact| row.list_id = TO.into();
    let moved = m.f.saves_over(opened, there).await.unwrap();
    assert_eq!(moved.organization.as_deref(), Some("Royal Society"));
}

/// To this device and from it.
#[tokio::test]
async fn a_contact_moves_between_this_device_and_an_account() {
    let m = Moves::new().await;
    m.has_picture();
    m.reads().await;
    let home = m.home();
    let local = &m.f.store.local;
    let kept = m.moves("Ada", &home).await.unwrap();
    assert_eq!((kept.list_id.as_str(), kept.pending), (home.as_str(), None));
    assert_eq!(kept.original_left_in, None);
    let photo = local.get_contact_photo(&kept.id).await.unwrap();
    assert_eq!(photo, Some(picture(1)));
    assert_eq!(m.f.people.row("Ada"), None);

    let there = |row: &mut Contact| row.list_id = TO.into();
    let moved = m.f.saves_over(kept, there).await.unwrap();
    assert_eq!(moved.original_left_in, None);
    assert!(moved.has_photo);
    assert_eq!(local.get_contacts(&home).await.unwrap(), []);
}

/// From this device without a connection: it is not shown here any more, not even in a
/// search, and goes once its copy stands.
#[tokio::test]
async fn a_contact_of_this_device_waits_to_move() {
    let m = Moves::new().await;
    let home = m.home();
    let local = &m.f.store.local;
    let emmy = create_contact(&m.f.host(), &home, with_picture("Emmy"))
        .await
        .unwrap();
    let no_route = Answer::Fails(Error::unreached("no route"));
    m.there.writes.lock().unwrap().push_back(no_route);
    let there = |row: &mut Contact| row.list_id = TO.into();
    let shown = m.f.saves_over(emmy.clone(), there).await.unwrap();
    assert_eq!(shown.pending, Some(PendingMark::NotSent));
    let photo = contact_photo(&m.f.host(), &shown.id, Some(TO)).await;
    assert_eq!(photo.unwrap(), Some(picture(1)));
    assert_eq!(local.get_contacts(&home).await.unwrap(), []);
    assert_eq!(local.search_contacts("Emmy").await.unwrap(), []);
    let row = |id: &str| {
        let id = id.to_owned();
        let read = move |c: &rusqlite::Connection| {
            Ok::<_, crate::db::DbError>(adapter_local::contact_by_id(c, &id).unwrap())
        };
        m.f.store.db.with_read_conn(read).unwrap()
    };
    assert!(row(&emmy.id).is_some());

    m.f.later().await;
    m.f.later().await;
    assert_eq!(m.names_there(), ["Emmy"]);
    assert_eq!(row(&emmy.id), None);
}

/// The book contacts are moved to, with `limits`.
fn book_of(limits: ContactLimits) -> ContactList {
    ContactList {
        name_key: None,
        id: TO.into(),
        name: "Exchange".into(),
        color: None,
        color_label: None,
        read_only: false,
        limits,
    }
}

impl Moves {
    fn is_limited(&self, limits: ContactLimits) {
        let cache = &self.f.store.cache;
        cache
            .replace_contact_lists(THERE, &[book_of(limits)])
            .unwrap();
    }

    /// What is said to be lost of `id` before it goes to `book`.
    async fn loses(&self, id: &str, book: &str) -> Vec<(ContactPart, Vec<String>)> {
        let opened = self.f.shown(id).unwrap();
        let edit = Contact {
            list_id: book.into(),
            ..opened.clone()
        };
        let lost = contact_losses(&self.f.host(), &edit, &opened).await;
        let lost = lost.unwrap().into_iter();
        lost.map(|loss| (loss.part, loss.values)).collect()
    }
}

fn no_notes() -> ContactLimits {
    ContactLimits {
        person: vec![ContactLimit::none(ContactPart::Notes)],
        ..ContactLimits::default()
    }
}

fn member(name: &str, email: &str) -> GroupMember {
    GroupMember {
        name: Some(name.into()),
        email: email.into(),
        reference: None,
    }
}

/// What a book has no place for is known from what the cache has of it, also offline.
#[tokio::test]
async fn what_a_book_cannot_keep_is_known_before() {
    let m = Moves::new().await;
    m.is_limited(no_notes());
    m.f.people.elsewhere("Ada", notes("Göttingen"));
    m.reads().await;
    *m.f.people.unread.lock().unwrap() = true;
    let of_notes = (ContactPart::Notes, vec!["Göttingen".to_owned()]);
    assert_eq!(m.loses("Ada", TO).await, [of_notes]);
    assert_eq!(m.loses("Ada", &m.home()).await, []);
}

/// What the old book does not show of a contact goes along, or is named before.
#[tokio::test]
async fn what_a_book_does_not_show_is_not_lost() {
    let there = People::default();
    let people = People {
        untold: Some(|row| row.notes = Some("Göttingen".into())),
        ..People::default()
    };
    let f = Fixture::with(people).await;
    let there = Arc::new(there);
    (f.store).contact_account(THERE, "suite", there.clone(), &[TO]);
    let m = Moves { f, there };
    m.is_limited(no_notes());
    assert_eq!(m.f.shown("Ada").unwrap().notes, None);
    let of_notes = (ContactPart::Notes, vec!["Göttingen".to_owned()]);
    assert_eq!(m.loses("Ada", TO).await, [of_notes]);
    let moved = m.moves("Ada", TO).await.unwrap();
    assert_eq!(moved.notes.as_deref(), Some("Göttingen"));
    assert_eq!(moved.original_left_in, None);
    assert_eq!(m.f.people.row("Ada"), None);
}

/// Somebody changed it since its book was read: that goes along, also where the move waits.
#[tokio::test]
async fn a_change_nobody_read_goes_along() {
    for waits in [false, true] {
        let m = Moves::new().await;
        m.f.people.elsewhere("Ada", org("Royal Society"));
        match waits {
            true => {
                m.waits("Ada").await;
                m.f.later().await;
                m.f.later().await;
            }
            false => {
                let moved = m.moves("Ada", TO).await.unwrap();
                assert_eq!(moved.original_left_in, None);
            }
        }
        let there = m.there.rows.lock().unwrap()[0].clone();
        let org = there.organization.as_deref();
        assert_eq!(org, Some("Royal Society"), "{waits}");
        assert_eq!(m.f.people.row("Ada"), None, "{waits}");
    }
}

/// While the move waits somebody else changes what you changed as well: yours is on the copy,
/// and the original does not go before you were asked.
#[tokio::test]
async fn what_both_changed_keeps_the_original() {
    let m = Moves::new().await;
    let opened = m.f.shown("Ada").unwrap();
    let no_route = Answer::Fails(Error::unreached("no route"));
    m.there.writes.lock().unwrap().push_back(no_route);
    let there = |row: &mut Contact| {
        row.list_id = TO.into();
        row.organization = Some("Analytical".into());
    };
    m.f.saves_over(opened, there).await.unwrap();
    m.f.people.elsewhere("Ada", org("Royal Society"));
    m.reads().await;
    m.f.later().await;
    m.f.later().await;
    let copy = m.there.rows.lock().unwrap()[0].organization.clone();
    assert_eq!(copy.as_deref(), Some("Analytical"));
    assert!(m.f.people.row("Ada").is_some());
    let asks = m.f.listed().into_iter().find(|it| it.of_a_move).unwrap();
    assert_eq!(asks.state, OperationState::Question);
    m.f.operations.decide(&asks.id, true).unwrap();
    m.f.later().await;
    assert_eq!(m.f.people.row("Ada"), None);
}

/// You delete the contact in its new book before anybody knows whether it arrived there. Its
/// original goes with it, also where only that has the picture.
#[tokio::test]
async fn an_original_goes_with_the_contact_you_deleted() {
    for blind in [false, true] {
        let m = Moves::to(People {
            blind,
            ..People::default()
        })
        .await;
        m.has_picture();
        m.reads().await;
        let lost = Answer::Lost(Error::created_may_stand("time", false, None));
        m.there.writes.lock().unwrap().push_back(lost);
        let shown = m.moves("Ada", TO).await.unwrap();
        delete_contact(&m.f.host(), &shown.id, Some(TO))
            .await
            .unwrap();
        for _ in 0..4 {
            m.f.later().await;
        }
        assert_eq!(m.names_there(), [""; 0], "{blind}");
        assert_eq!(m.f.people.row("Ada"), None, "{blind}");
    }
}

/// The old account is removed before anybody knows whether the contact arrived with its
/// picture: it did, and nobody hears otherwise.
#[tokio::test]
async fn a_picture_that_came_through_is_not_missed_without_the_old_account() {
    let m = Moves::new().await;
    m.has_picture();
    m.reads().await;
    let lost = Answer::Lost(Error::created_may_stand("time", false, None));
    m.there.writes.lock().unwrap().push_back(lost);
    m.moves("Ada", TO).await.unwrap();
    let gone = |c: &rusqlite::Connection| crate::operations::give_up_account(c, ACC);
    m.f.store.db.with_conn(gone).unwrap();
    for _ in 0..3 {
        m.f.later().await;
    }
    assert!(m.there.rows.lock().unwrap()[0].has_photo);
    assert_eq!(m.f.kept_photos(), 0);
    let news = m.f.operations.news().unwrap();
    assert!(news.iter().all(|it| it.reason.is_none()), "{news:?}");
}

/// Some providers say of every contact they hand out that it has a picture. One found again
/// after its answer got lost may have none, so the original stays.
#[tokio::test]
async fn a_picture_nobody_vouches_for_keeps_the_original() {
    for untold in [false, true] {
        let m = Moves::new().await;
        m.has_picture();
        m.reads().await;
        m.is_limited(ContactLimits {
            pictures_untold: untold,
            ..ContactLimits::default()
        });
        let lost = Answer::Lost(Error::created_may_stand("time", false, None));
        m.there.writes.lock().unwrap().push_back(lost);
        m.moves("Ada", TO).await.unwrap();
        for _ in 0..3 {
            let read = refresh_contacts(&m.f.store.cache, &*m.there, THERE, TO);
            read.await.unwrap();
            m.f.later().await;
        }
        assert_eq!(m.names_there(), ["Ada"], "{untold}");
        assert_eq!(m.f.people.row("Ada").is_some(), untold);
    }
}

/// A book lets only the contacts of its account into a group: whoever is none is named
/// before, and the rest goes.
#[tokio::test]
async fn members_a_book_does_not_know_are_named_before() {
    for unasked in [false, true] {
        let m = Moves::to(People {
            lets_in: Some(if unasked { &[] } else { &["emmy@example.org"] }),
            ..People::default()
        })
        .await;
        m.f.people.elsewhere("Ada", |row| {
            row.members = Some(vec![
                member("Emmy", "emmy@example.org"),
                member("Sofja", "sofja@example.org"),
                member("Grace", ""),
                // Whom nobody knows is not named, and goes nowhere.
                GroupMember {
                    reference: Some("9".into()),
                    ..GroupMember::default()
                },
            ]);
        });
        m.reads().await;
        m.is_limited(ContactLimits {
            members_are_contacts: true,
            ..ContactLimits::default()
        });
        let mut emmy = contact("Emmy");
        emmy.list_id = TO.into();
        emmy.emails = vec![cal_core::ContactValue::bare("Emmy@example.org")];
        m.there.rows.lock().unwrap().push(emmy);
        let read = refresh_contacts(&m.f.store.cache, &*m.there, THERE, TO);
        read.await.unwrap();

        let left = vec!["Sofja".to_owned(), "Grace".to_owned()];
        assert_eq!(m.loses("Ada", TO).await, [(ContactPart::Members, left)]);
        let grace = (ContactPart::Members, vec!["Grace".to_owned()]);
        assert_eq!(m.loses("Ada", &m.home()).await, [grace]);
        let moved = m.moves("Ada", TO).await.unwrap();
        // What nobody spoke of keeps the original.
        let left = moved.original_left_in.map(|left| left.deletion);
        assert_eq!(left, unasked.then_some(OriginalDeletion::Kept));
        assert_eq!(m.f.people.row("Ada").is_some(), unasked);
        let names = moved.members.unwrap();
        assert_eq!(names.len(), usize::from(!unasked));
    }
}

/// The original of a group that arrived with fewer members stays for good, not only until the
/// next run.
#[tokio::test]
async fn a_group_that_arrived_smaller_keeps_its_original() {
    let m = Moves::to(People {
        lets_in: Some(&[]),
        ..People::default()
    })
    .await;
    let emmy = member("Emmy", "emmy@example.org");
    (m.f.people).elsewhere("Ada", |row| row.members = Some(vec![emmy]));
    m.reads().await;
    let moved = m.moves("Ada", TO).await.unwrap();
    let left = moved.original_left_in.map(|left| left.deletion);
    assert_eq!(left, Some(OriginalDeletion::Kept));
    for _ in 0..2 {
        m.f.later().await;
    }
    assert!(m.f.people.row("Ada").is_some());
    assert_eq!(m.f.listed().len(), 0);
}

/// A book that has no members at all was agreed to before: the original goes.
#[tokio::test]
async fn a_group_goes_without_members_where_you_agreed() {
    let m = Moves::to(People {
        lets_in: Some(&[]),
        ..People::default()
    })
    .await;
    let emmy = member("Emmy", "emmy@example.org");
    (m.f.people).elsewhere("Ada", |row| row.members = Some(vec![emmy]));
    m.reads().await;
    m.is_limited(ContactLimits {
        group: vec![ContactLimit::none(ContactPart::Members)],
        ..ContactLimits::default()
    });
    let left = (ContactPart::Members, vec!["Emmy".to_owned()]);
    assert_eq!(m.loses("Ada", TO).await, [left]);
    let moved = m.moves("Ada", TO).await.unwrap();
    assert_eq!(moved.original_left_in, None);
    assert_eq!(m.f.people.row("Ada"), None);
}

/// One that no provider has yet is asked about nowhere, and goes to another book.
#[tokio::test]
async fn a_contact_still_to_be_created_goes_elsewhere() {
    let m = Moves::new().await;
    m.f.offline();
    let emmy = create_contact(&m.f.host(), BOOK, with_picture("Emmy")).await;
    let emmy = emmy.unwrap();
    m.is_limited(no_notes());
    assert_eq!(m.loses(&emmy.id, TO).await, []);
    let moved = m.moves(&emmy.id, TO).await.unwrap();
    assert_eq!(moved.list_id, TO);
}

/// The name is corrected in the same save, of which the book told only a part.
#[tokio::test]
async fn an_edit_goes_beside_what_the_book_does_not_show() {
    let people = People {
        untold: Some(|row| row.name_prefix = Some("Dr.".into())),
        ..People::default()
    };
    let f = Fixture::with(people).await;
    let there = Arc::new(People::default());
    (f.store).contact_account(THERE, "suite", there.clone(), &[TO]);
    let m = Moves { f, there };
    // Somebody else changed another thing, which nobody read.
    m.f.people.elsewhere("Ada", org("Royal Society"));
    let opened = m.f.shown("Ada").unwrap();
    let edit = |row: &mut Contact| {
        row.list_id = TO.into();
        row.family_name = Some("King".into());
    };
    let moved = m.f.saves_over(opened, edit).await.unwrap();
    assert_eq!(moved.name_prefix.as_deref(), Some("Dr."));
    assert_eq!(moved.family_name.as_deref(), Some("King"));
    assert_eq!(moved.organization.as_deref(), Some("Royal Society"));
    assert_eq!(moved.original_left_in, None);
    assert_eq!(m.f.people.row("Ada"), None);
}

/// While the move waits somebody changes something the book does not tell, such as the
/// picture: you are asked before the original goes, also where something else of it went along.
#[tokio::test]
async fn a_change_nobody_can_see_keeps_the_original() {
    // Only its version tells, or its book leaves something out.
    for in_part in [false, true] {
        let m = Moves::new().await;
        if in_part {
            let mut book = book_of(ContactLimits {
                listed_in_part: true,
                ..ContactLimits::default()
            });
            book.id = BOOK.into();
            m.f.store.cache.replace_contact_lists(ACC, &[book]).unwrap();
        }
        m.waits("Ada").await;
        m.f.people.elsewhere("Ada", |row| {
            if in_part {
                row.organization = Some("Royal Society".into());
            }
        });
        m.reads().await;
        for _ in 0..3 {
            m.f.later().await;
        }
        let there = m.there.rows.lock().unwrap()[0].clone();
        assert_eq!(there.organization.is_some(), in_part);
        assert!(m.f.people.row("Ada").is_some(), "{in_part}");
        let listed = m.f.listed();
        let asks = listed.iter().find(|it| it.of_a_move).unwrap();
        assert_eq!(asks.state, OperationState::Question);
        assert!(m.f.operations.decide(&asks.id, true).unwrap());
        m.f.later().await;
        assert_eq!(m.f.people.row("Ada"), None, "{in_part}");
    }
}

/// A picture that goes along may be another one by the time it arrives.
#[tokio::test]
async fn a_picture_changed_with_something_else_keeps_the_original() {
    let m = Moves::new().await;
    m.has_picture();
    m.reads().await;
    m.waits("Ada").await;
    let photos = &m.f.people.photos;
    photos.lock().unwrap().insert("Ada".into(), picture(2));
    let elsewhere = |row: &mut Contact| row.organization = Some("Royal Society".into());
    m.f.people.elsewhere("Ada", elsewhere);
    m.reads().await;
    for _ in 0..3 {
        m.f.later().await;
    }
    assert_eq!(m.names_there(), ["Ada"]);
    assert!(m.f.people.row("Ada").is_some());
    let listed = m.f.listed();
    let asks = listed.iter().find(|it| it.of_a_move).unwrap();
    assert_eq!(asks.state, OperationState::Question);
}

/// So may one that somebody chose before an edit of your own arrived.
#[tokio::test]
async fn a_picture_chosen_before_your_edit_arrived_keeps_the_original() {
    let m = Moves::new().await;
    m.f.operations.pause(ACC, true).unwrap();
    let opened = m.f.people.row("Ada").unwrap();
    m.f.saves_over(opened, notes("mine")).await.unwrap();
    m.waits("Ada").await;
    m.f.operations.pause(THERE, true).unwrap();
    m.has_picture();
    m.f.operations.pause(ACC, false).unwrap();
    for _ in 0..2 {
        m.f.later().await;
    }
    assert_eq!(
        m.f.people.row("Ada").unwrap().notes.as_deref(),
        Some("mine")
    );
    m.reads().await;
    m.arrives_and_asks().await;
}

/// So does one chosen before Aperio found out that your edit had arrived.
#[tokio::test]
async fn a_picture_chosen_after_an_answer_was_lost_keeps_the_original() {
    let m = Moves::new().await;
    let lost = Answer::Lost(Error::Network("timed out".into()));
    m.f.people.writes.lock().unwrap().push_back(lost);
    let saved = m.f.saves("Ada", notes("mine")).await.unwrap();
    assert_eq!(saved.pending, Some(PendingMark::Unconfirmed));
    *m.f.people.unread.lock().unwrap() = true;
    m.waits("Ada").await;
    m.f.operations.pause(THERE, true).unwrap();
    m.has_picture();
    *m.f.people.unread.lock().unwrap() = false;
    for _ in 0..2 {
        m.f.later().await;
    }
    m.arrives_and_asks().await;
}

/// Your own edit of a contact with a picture is no question, also where its server takes
/// it without a version only.
#[tokio::test]
async fn an_edit_sent_without_a_version_is_no_question() {
    for weak in [false, true] {
        let home = People {
            weak,
            ..People::default()
        };
        let m = Moves::between(home, People::default()).await;
        m.has_picture();
        m.reads().await;
        m.f.operations.pause(ACC, true).unwrap();
        m.f.saves("Ada", notes("mine")).await.unwrap();
        m.waits("Ada").await;
        m.f.operations.pause(THERE, true).unwrap();
        m.f.operations.pause(ACC, false).unwrap();
        m.f.later().await;
        let edited = m.f.people.row("Ada").unwrap();
        assert_eq!(edited.notes.as_deref(), Some("mine"));
        m.f.operations.pause(THERE, false).unwrap();
        for _ in 0..3 {
            m.f.later().await;
        }
        assert_eq!(m.names_there(), ["Ada"], "{weak}");
        assert_eq!(m.f.people.row("Ada"), None, "{weak}: {:?}", m.f.listed());
    }
}

impl Moves {
    /// The new account turns the copy down. Which change that was.
    async fn is_turned_away(&self) -> String {
        let no = Answer::Fails(Error::Forbidden("no".into()));
        self.there.writes.lock().unwrap().push_back(no);
        self.f.later().await;
        let is_refused = |change: &PendingChange| change.state == OperationState::Refused;
        self.f.listed().into_iter().find(is_refused).unwrap().id
    }

    /// The copy arrived, with these notes, and the original went without a question.
    async fn has_moved_with(&self, notes: &str) {
        for _ in 0..3 {
            self.f.later().await;
        }
        let made = self.there.rows.lock().unwrap()[0].clone();
        assert_eq!(made.notes.as_deref(), Some(notes));
        assert_eq!(self.f.people.row("Ada"), None, "{:?}", self.f.listed());
    }
}

/// Turned away, the move shows the contact in its old book again. What you change there by
/// then goes along once it is tried again, and that waits until it arrived.
#[tokio::test]
async fn an_edit_after_the_move_was_turned_away_goes_along() {
    for waits in [false, true] {
        let m = Moves::new().await;
        m.waits("Ada").await;
        let refused = m.is_turned_away().await;
        m.f.operations.pause(ACC, waits).unwrap();
        m.f.saves("Ada", notes("mine")).await.unwrap();
        if waits {
            m.f.offline();
            let tried = m.f.operations.retry(&refused).await.unwrap().unwrap();
            assert_eq!(tried.state, OperationState::Refused);
            let why = tried.reason.unwrap().refusal;
            assert_eq!(why, Some(cal_core::WriteRefusal::EarlierChangeWaits));
            assert_eq!(m.names_there(), [""; 0]);
            m.f.operations.pause(ACC, false).unwrap();
        }
        m.f.operations.retry(&refused).await.unwrap();
        m.has_moved_with("mine").await;
    }
}

/// An edit from before the move is in the copy already. Arriving after that was turned away,
/// it is no question either.
#[tokio::test]
async fn an_edit_that_arrives_after_the_move_was_turned_away_is_no_question() {
    let m = Moves::new().await;
    m.has_picture();
    m.reads().await;
    m.f.operations.pause(ACC, true).unwrap();
    m.f.saves("Ada", notes("mine")).await.unwrap();
    m.waits("Ada").await;
    let refused = m.is_turned_away().await;
    m.f.operations.pause(ACC, false).unwrap();
    m.f.later().await;
    m.f.operations.retry(&refused).await.unwrap();
    m.has_moved_with("mine").await;
}

/// Nor is it where you wrote something else as you moved the contact.
#[tokio::test]
async fn an_edit_you_moved_over_is_no_question() {
    let m = Moves::new().await;
    m.f.operations.pause(ACC, true).unwrap();
    m.f.saves("Ada", notes("one")).await.unwrap();
    let no_route = Answer::Fails(Error::unreached("no route"));
    m.there.writes.lock().unwrap().push_back(no_route);
    let opened = m.f.shown("Ada").unwrap();
    let there = |row: &mut Contact| {
        row.list_id = TO.into();
        row.notes = Some("two".into());
    };
    m.f.saves_over(opened, there).await.unwrap();
    let refused = m.is_turned_away().await;
    m.f.operations.pause(ACC, false).unwrap();
    m.f.later().await;
    m.f.operations.retry(&refused).await.unwrap();
    m.has_moved_with("two").await;
}

/// An edit that was turned away before the move is not in the copy, as it was not shown. Tried
/// again, it goes along, whether the move waits or was turned away as well.
#[tokio::test]
async fn an_edit_turned_away_before_the_move_is_not_lost() {
    for is_refused in [true, false] {
        let m = Moves::new().await;
        m.f.answers(Answer::Fails(Error::unreached("no route")));
        m.f.saves("Ada", notes("mine")).await.unwrap();
        m.f.answers(Answer::Fails(Error::server_refused(403, "read only")));
        m.f.later().await;
        let edit = m.f.listed().remove(0);
        assert_eq!(edit.state, OperationState::Refused);
        m.waits("Ada").await;
        let of_the_move = m.f.listed().into_iter().find(|it| it.origin.is_some());
        let of_the_move = of_the_move.unwrap().id;
        if is_refused {
            m.is_turned_away().await;
        }
        m.f.operations.retry(&edit.id).await.unwrap();
        if is_refused {
            m.f.operations.retry(&of_the_move).await.unwrap();
        }
        m.has_moved_with("mine").await;
    }
}

/// What you add to an edit that waits since before the move is not in the copy. It goes along
/// once that is tried again.
#[tokio::test]
async fn an_edit_that_joins_an_older_one_is_not_lost() {
    let m = Moves::new().await;
    m.f.operations.pause(ACC, true).unwrap();
    m.f.saves("Ada", notes("one")).await.unwrap();
    m.waits("Ada").await;
    let refused = m.is_turned_away().await;
    let title = |row: &mut Contact| row.job_title = Some("Engineer".into());
    m.f.saves("Ada", title).await.unwrap();
    m.f.operations.pause(ACC, false).unwrap();
    m.f.later().await;
    m.f.operations.retry(&refused).await.unwrap();
    m.has_moved_with("one").await;
    let made = m.there.rows.lock().unwrap()[0].clone();
    assert_eq!(made.job_title.as_deref(), Some("Engineer"));
}

/// Its provider writes down in its own way what you changed before the move. That is no change
/// of somebody else, and the copy keeps what you wrote.
#[tokio::test]
async fn an_edit_its_provider_spells_otherwise_is_no_question() {
    let m = Moves::between(
        People {
            spells: Some(|row| row.display_name = "Lovelace, Ada".into()),
            ..People::default()
        },
        People::default(),
    )
    .await;
    m.f.operations.pause(ACC, true).unwrap();
    let named = |row: &mut Contact| row.display_name = "Ada L.".into();
    m.f.saves("Ada", named).await.unwrap();
    m.waits("Ada").await;
    m.f.operations.pause(THERE, true).unwrap();
    m.f.operations.pause(ACC, false).unwrap();
    m.f.later().await;
    let spelled = m.f.people.row("Ada").unwrap();
    assert_eq!(spelled.display_name, "Lovelace, Ada");
    m.f.operations.pause(THERE, false).unwrap();
    for _ in 0..3 {
        m.f.later().await;
    }
    assert_eq!(m.names_there(), ["Ada L."]);
    assert_eq!(m.f.people.row("Ada"), None, "{:?}", m.f.listed());
}

/// Nor is one you make only then: it goes along, and nobody else changed anything.
#[tokio::test]
async fn an_edit_after_the_move_was_turned_away_is_no_question() {
    let m = Moves::new().await;
    m.has_picture();
    m.reads().await;
    m.waits("Ada").await;
    let refused = m.is_turned_away().await;
    m.f.saves("Ada", notes("later")).await.unwrap();
    m.f.operations.retry(&refused).await.unwrap();
    m.has_moved_with("later").await;
}

/// What you changed yourself is no question, though its server names no version for it.
#[tokio::test]
async fn your_own_edit_is_no_change_of_somebody_else() {
    let m = Moves::new().await;
    *m.f.people.unnamed.lock().unwrap() = true;
    m.f.operations.pause(ACC, true).unwrap();
    let opened = m.f.people.row("Ada").unwrap();
    m.f.saves_over(opened, notes("mine")).await.unwrap();
    m.waits("Ada").await;
    m.f.operations.pause(THERE, true).unwrap();
    m.f.operations.pause(ACC, false).unwrap();
    m.f.later().await;
    assert_eq!(
        m.f.people.row("Ada").unwrap().notes.as_deref(),
        Some("mine")
    );
    m.reads().await;
    m.f.operations.pause(THERE, false).unwrap();
    for _ in 0..3 {
        m.f.later().await;
    }
    assert_eq!(m.f.people.row("Ada"), None, "{:?}", m.f.listed());
    assert_eq!(m.names_there(), ["Ada"]);
}

/// A picture of which the old book has only the address is named before.
#[tokio::test]
async fn a_picture_that_is_only_an_address_is_named_before() {
    let m = Moves::new().await;
    m.f.people.elsewhere("Ada", |row| row.has_photo = true);
    m.reads().await;
    let photo = (ContactPart::Photo, Vec::new());
    assert_eq!(m.loses("Ada", TO).await, [photo]);
    let moved = m.moves("Ada", TO).await.unwrap();
    assert_eq!(moved.original_left_in, None);
}

/// While the move waits, what a provider finds of the original is not shown beside the copy.
#[tokio::test]
async fn a_search_finds_what_is_moved_once() {
    let m = Moves::new().await;
    m.waits("Ada").await;
    let found = vec![
        m.f.people.row("Ada").unwrap(),
        m.f.people.row("Grace").unwrap(),
    ];
    let shown = m.f.store.cache.shown_over_found(ACC, found);
    let names: Vec<_> = shown.iter().map(|row| row.id.as_str()).collect();
    assert_eq!(names, ["Grace"]);
}

/// A new contact that waits is not shown in place of those a provider finds in its book.
#[tokio::test]
async fn a_search_finds_others_beside_a_new_contact() {
    let m = Moves::new().await;
    m.f.offline();
    let emmy = create_contact(&m.f.host(), BOOK, with_picture("Emmy")).await;
    emmy.unwrap();
    let found = ["Ada", "Grace"].map(|id| m.f.people.row(id).unwrap());
    let shown = m.f.store.cache.shown_over_found(ACC, found.to_vec());
    let names: Vec<_> = shown.iter().map(|row| row.id.as_str()).collect();
    assert_eq!(names, ["Ada", "Grace"]);
}

/// One that waits to be created and goes to this device takes the picture of that save.
#[tokio::test]
async fn a_new_contact_comes_here_with_the_picture_of_its_save() {
    let m = Moves::new().await;
    let home = m.home();
    m.f.offline();
    let emmy = create_contact(&m.f.host(), BOOK, with_picture("Emmy")).await;
    let emmy = emmy.unwrap();
    let edit = Contact {
        list_id: home,
        ..emmy.clone()
    };
    let photo = Some(PhotoChange {
        to: Some(picture(7)),
    });
    let here = update_contact(&m.f.host(), edit, Some(emmy), photo).await;
    let local = &m.f.store.local;
    let there = local.get_contact_photo(&here.unwrap().id).await.unwrap();
    assert_eq!(there, Some(picture(7)));
}
