//! What a calendar states about itself, for the writes that depend on it.
//!
//! An adapter says on each calendar's row which ways it offers: invitations,
//! an import that tells nobody, a colour kept with the event. Both hosts ask
//! here before they write, and an answer nobody has is the careful one: a
//! calendar never listed, or one the cache cannot read, offers nothing.

use adapter_local::LocalAdapter;
use cal_core::attendee::{mail_with, MailTo};
use cal_core::event_zone_form::EventZoneCalendar;
use cal_core::{Calendar, ColorLabelId, Event, NewEvent, OVERRIDE_ID_MARKER};

use crate::cache::CacheStore;
use crate::db::SharedConn;
use crate::operations::links::event_by_now;
use crate::overrides::{OverridesError, OverridesRepo};
use crate::reads::rows_or_logged_empty;
use crate::registry::{AdapterRegistry, LOCAL_ID};

/// Before a create, a move's copy at its target included: an imported
/// invitation keeps its organizer and guests only where the calendar keeps
/// invitations quietly (DESIGN-file-import.md, I6), and a meeting is invited by
/// file only where the calendar offers that way (DESIGN-invitation-file.md).
/// The UID the file carries is the adapter's to give: each hands back the one
/// it stored.
pub fn guard_invitations(
    event: &mut NewEvent,
    local: &LocalAdapter,
    registry: &AdapterRegistry,
    cache: &CacheStore,
    calendar: &str,
) -> cal_core::Result<()> {
    if event.keeps_invitation || event.invites_by_file {
        let stated = match external(registry, calendar) {
            Some(account) => listed(cache, &account, calendar),
            None => local.get_calendar_by_id(calendar)?,
        };
        keep_offered(event, stated.as_ref());
    }
    Ok(())
}

fn keep_offered(event: &mut NewEvent, calendar: Option<&Calendar>) {
    if event.keeps_invitation {
        let import = calendar.map(|c| c.invitation_import).unwrap_or_default();
        cal_core::attendee::guard_invitation_import(event, import);
    }
    event.invites_by_file &= calendar.is_some_and(|c| c.invites_by_file);
}

/// Whether the calendar's provider invites the attendees itself and collects
/// their replies. A local calendar invites nobody. The careful answer is no:
/// one invitation too many is better than a meeting nobody was told about.
pub fn can_invite(registry: &AdapterRegistry, cache: &CacheStore, calendar: &str) -> bool {
    external(registry, calendar)
        .and_then(|account| listed(cache, &account, calendar))
        .is_some_and(|c| c.supports_scheduling)
}

/// Whether nobody can change `row` here: its calendar is read-only, such as a subscribed one
/// or that of a meeting account, or takes no more than an answer to someone else's meeting.
pub(crate) fn is_locked(registry: &AdapterRegistry, cache: &CacheStore, row: &Event) -> bool {
    external(registry, &row.calendar_id)
        .and_then(|account| listed(cache, &account, &row.calendar_id))
        .is_some_and(|c| c.read_only || (c.invitations_reply_only && row.organized_elsewhere))
}

/// Whether the calendar's provider mails the guests when `row` is saved as it stands there.
/// The careful answer is no, as for [`can_invite`].
pub(crate) fn tells_guests(registry: &AdapterRegistry, cache: &CacheStore, row: &Event) -> bool {
    let mails = |calendar: &Calendar| mail_with(Some(calendar), row, Some(row), true);
    external(registry, &row.calendar_id)
        .and_then(|account| listed(cache, &account, &row.calendar_id))
        .is_some_and(|calendar| mails(&calendar) == Some(MailTo::Guests))
}

/// Whether an external calendar stores an event's colour itself (RFC 7986
/// `COLOR`).
fn stores_colours(registry: &AdapterRegistry, cache: &CacheStore, calendar: &str) -> bool {
    external(registry, calendar)
        .and_then(|account| listed(cache, &account, calendar))
        .is_some_and(|c| c.supports_event_color)
}

/// Whether a changed occurrence stays inside its series there. Elsewhere a save makes it an
/// event of its own.
pub(crate) fn keeps_changed_dates(
    registry: &AdapterRegistry,
    cache: &CacheStore,
    calendar: &str,
) -> bool {
    external(registry, calendar)
        .and_then(|account| listed(cache, &account, calendar))
        .is_some_and(|c| c.stores_occurrence_exceptions)
}

/// Whether this device keeps the colours of a calendar's events, which does not store any.
pub(crate) fn keeps_colours_here(
    registry: &AdapterRegistry,
    cache: &CacheStore,
    calendar: &str,
) -> bool {
    external(registry, calendar).is_some() && !stores_colours(registry, cache, calendar)
}

/// Before a write into `calendar`: the colour an external calendar that stores
/// colours is sent. The label the save names gives its own; where it names
/// none, or one no longer here, `hex` stays, the colour the event was read
/// with. Whoever takes a colour away names neither ([`crate::event_edit`]):
/// that a label here has the colour of the row says nothing, as a row may come
/// without its label.
///
/// Any other calendar is sent no colour, unless its account was never listed:
/// then nobody knows, and the event goes as it came. What this device keeps of
/// the colour then is [`keep_colour`]'s.
///
/// A lookup that fails fails the save: what it answers is written to the
/// provider, and `None` would clear the colour on every device.
pub(crate) fn send_colour(
    local: &LocalAdapter,
    registry: &AdapterRegistry,
    cache: &CacheStore,
    calendar: &str,
    label: Option<&ColorLabelId>,
    hex: &mut Option<String>,
) -> cal_core::Result<()> {
    let stores = match external(registry, calendar) {
        Some(account) => match listed(cache, &account, calendar) {
            Some(calendar) => calendar.supports_event_color,
            None => return Ok(()),
        },
        None => false,
    };
    if !stores {
        *hex = None;
    } else if let Some(label) = label {
        *hex = local.resolve_label_to_hex(label.as_str())?.or(hex.take());
    }
    Ok(())
}

/// Drop the colour given to an event on this device, its provider's now being
/// the one that counts. One that cannot be dropped is only named in the log:
/// the save has landed.
pub fn forget_colour(db: &SharedConn, event: &str) {
    if let Err(err) = OverridesRepo::new(db).clear_event_color_label(event) {
        tracing::warn!(
            ?err,
            "an event's colour on this device could not be dropped"
        );
    }
}

/// Give an external event a colour on this device, or take it away again with
/// `None` (DESIGN.md §8.5). Nothing where the colour travels with the event: in
/// a local calendar, and in one that stores colours itself. `event` is the id
/// of the series, or of an occurrence that wears its own.
pub fn give_colour(
    registry: &AdapterRegistry,
    cache: &CacheStore,
    db: &SharedConn,
    event: &str,
    calendar: &str,
    label: Option<&str>,
) -> Result<(), OverridesError> {
    let stands = event_by_now(&db.lock().expect("db mutex poisoned"), event);
    let (calendar, event) = match &stands {
        Some((calendar, event)) => (calendar.as_str(), event.as_str()),
        None => (calendar, event),
    };
    if !keeps_colours_here(registry, cache, calendar) {
        return Ok(());
    }
    let given = OverridesRepo::new(db);
    match label {
        Some(label) => given.set_event_color_label(event, label),
        None => given.clear_event_color_label(event),
    }
}

/// What a save says of its event's colour, for the one this device keeps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Colour {
    /// Nothing. The one that is kept stays, and goes where the event goes.
    Unsaid,
    /// The event has none any more.
    Gone,
    Is(ColorLabelId),
}

impl Colour {
    /// Of an event written anew.
    pub(crate) fn given(label: Option<&ColorLabelId>) -> Self {
        label.map_or(Self::Unsaid, |label| Self::Is(label.clone()))
    }

    /// Of `event`, made from the copy `opened`.
    pub(crate) fn of(event: &Event, opened: Option<&Event>) -> Self {
        let had_one = opened.is_some_and(|opened| opened.color_label.is_some());
        match &event.color_label {
            None if had_one => Self::Gone,
            label => Self::given(label.as_ref()),
        }
    }

    /// [`Self::of`], where the event stays in its calendar: one the save leaves as it was
    /// may have been given another colour since. An occurrence wears that of its series
    /// until it is changed, and from then on one of its own: the one it is shown in.
    pub(crate) fn of_edit(event: &Event, opened: Option<&Event>) -> Self {
        let is_as_opened = opened.is_some_and(|opened| opened.color_label == event.color_label);
        if is_as_opened && !event.id.contains(OVERRIDE_ID_MARKER) {
            return Self::Unsaid;
        }
        Self::of(event, opened)
    }
}

/// An event a save wrote lies under `to` now (calendar and id), and what was known here
/// of its colour with it. The `colour` the save names is kept on this device where that
/// calendar stores none; where the colour travels with the event, nothing is kept.
pub(crate) fn keep_colour(
    registry: &AdapterRegistry,
    cache: &CacheStore,
    db: &SharedConn,
    to: (&str, &str),
    colour: &Colour,
) {
    // One that was to be created later may have come to stand since the save.
    let stands = event_by_now(&db.lock().expect("db mutex poisoned"), to.1);
    let (calendar, event) = match &stands {
        Some((calendar, event)) => (calendar.as_str(), event.as_str()),
        None => to,
    };
    if !keeps_colours_here(registry, cache, calendar) {
        return forget_colour(db, event);
    }
    match colour {
        Colour::Unsaid => {}
        Colour::Gone => forget_colour(db, event),
        Colour::Is(label) => {
            let kept = OverridesRepo::new(db).set_event_color_label(event, label.as_str());
            if let Err(err) = kept {
                tracing::warn!(?err, "a saved event's colour could not be kept here");
            }
        }
    }
}

/// What a calendar says of the zones it keeps; `None` where it was never listed, and for
/// one of Aperio's own, which keeps every zone.
pub(crate) fn zones_kept(
    registry: &AdapterRegistry,
    cache: &CacheStore,
    calendar: &str,
) -> Option<EventZoneCalendar> {
    let account = external(registry, calendar)?;
    let row = listed(cache, &account, calendar)?;
    Some(EventZoneCalendar {
        time_zones: row.time_zones,
        end_zone: row.end_zone,
        occurrence_zone: row.occurrence_zone,
        clears_zone: row.clears_zone,
    })
}

/// The external account a calendar belongs to.
fn external(registry: &AdapterRegistry, calendar: &str) -> Option<String> {
    registry
        .account_for_calendar(calendar)
        .filter(|account| account != LOCAL_ID)
}

/// The calendar's row in its account's last listing.
fn listed(cache: &CacheStore, account: &str, calendar: &str) -> Option<Calendar> {
    rows_or_logged_empty(cache.read_calendars(account), "calendars listing", account)
        .into_iter()
        .find(|c| c.id == calendar)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use cal_core::InvitationImport;
    use plugin_core::PluginManager;

    use super::*;
    use crate::cache::tests::{calendar, setup_in, ACC, CAL};
    use crate::db::DbHandle;
    use crate::event_write::event_at_target;

    struct Fixture {
        db: SharedConn,
        local: LocalAdapter,
        registry: AdapterRegistry,
        cache: CacheStore,
    }

    /// The external calendar `CAL` as `state` makes it, and a local one, whose
    /// id comes back too.
    fn with(state: impl FnOnce(&mut Calendar)) -> (Fixture, String) {
        let db = DbHandle::open_in_memory().unwrap();
        let cache = setup_in(db.clone());
        let db = db.shared();
        let mut row = calendar(CAL);
        state(&mut row);
        cache.replace_calendars(ACC, &[row]).unwrap();
        let secrets = Arc::new(sync_engine::test_support::FakeSecrets::default());
        let registry = AdapterRegistry::new(Arc::new(PluginManager::new("0.1.0")), secrets);
        registry.note_calendar_route(CAL, ACC);
        registry.note_calendar_route("unlisted", ACC);
        let local = LocalAdapter::new(Arc::clone(&db));
        let home = local.create_calendar("Home", None, None, None).unwrap().id;
        let facts = Fixture {
            db,
            local,
            registry,
            cache,
        };
        (facts, home)
    }

    impl Fixture {
        fn guard(&self, calendar: &str, mut event: NewEvent) -> NewEvent {
            guard_invitations(
                &mut event,
                &self.local,
                &self.registry,
                &self.cache,
                calendar,
            )
            .unwrap();
            event
        }

        /// What is sent for a label and the colour the event was read with.
        fn sent(&self, calendar: &str, label: Option<&str>, read: Option<&str>) -> Option<String> {
            let label = label.map(ColorLabelId::new);
            let mut hex = read.map(str::to_owned);
            let sent = send_colour(
                &self.local,
                &self.registry,
                &self.cache,
                calendar,
                label.as_ref(),
                &mut hex,
            );
            sent.unwrap();
            hex
        }

        fn given(&self) -> Vec<(String, String)> {
            let rows = OverridesRepo::new(&self.db)
                .list_event_color_overrides()
                .unwrap();
            rows.into_iter()
                .map(|row| (row.event_id, row.color_label_id))
                .collect()
        }

        fn give(&self, calendar: &str, label: Option<&str>) {
            give_colour(
                &self.registry,
                &self.cache,
                &self.db,
                "ev-1",
                calendar,
                label,
            )
            .unwrap();
        }
    }

    fn meeting() -> NewEvent {
        let mut event = crate::cache::tests::event("ev-1", 8, 9);
        event.attendees = vec!["ana@example.org".into()];
        event.organizer = Some("bo@example.org".into());
        event_at_target(&event, Vec::new(), true)
    }

    /// A meeting invited by file keeps the choice where the calendar offers it
    /// and loses it elsewhere; its UID is the adapter's to give.
    #[test]
    fn a_meeting_is_invited_by_file_only_where_offered() {
        let by_file = || NewEvent {
            invites_by_file: true,
            ..meeting()
        };
        let (offers, home) = with(|c| c.invites_by_file = true);
        for calendar in [CAL, home.as_str()] {
            let kept = offers.guard(calendar, by_file());
            assert!(kept.invites_by_file, "{calendar}");
            assert_eq!(kept.uid_to_keep, None, "the adapter mints it");
        }
        // One the request brings stays; not asked for, nothing happens.
        let given = NewEvent {
            uid_to_keep: Some("file-1@example.net".into()),
            ..by_file()
        };
        let given = offers.guard(CAL, given).uid_to_keep;
        assert_eq!(given.as_deref(), Some("file-1@example.net"));
        assert!(!offers.guard(CAL, meeting()).invites_by_file);

        let (silent, _) = with(|_| ());
        assert!(!silent.guard(CAL, by_file()).invites_by_file);
        assert!(!offers.guard("unlisted", by_file()).invites_by_file);
    }

    #[test]
    fn an_imported_invitation_keeps_its_guests_only_where_nobody_is_told() {
        let imported = || NewEvent {
            keeps_invitation: true,
            ..meeting()
        };
        let (quiet, home) = with(|c| c.invitation_import = InvitationImport::Kept);
        for calendar in [CAL, home.as_str()] {
            let kept = quiet.guard(calendar, imported());
            assert!(kept.keeps_invitation, "{calendar}");
            assert_eq!(kept.attendees, ["ana@example.org"], "{calendar}");
        }
        let dropped = quiet.guard("unlisted", imported());
        assert!(!dropped.keeps_invitation && dropped.attendees.is_empty());
        assert_eq!(dropped.organizer, None);
    }

    #[test]
    fn only_a_listed_calendar_that_says_so_invites() {
        let (f, home) = with(|c| c.supports_scheduling = true);
        let invites = |calendar| can_invite(&f.registry, &f.cache, calendar);
        assert!(invites(CAL));
        assert!(!invites("unlisted") && !invites("unheard") && !invites(&home));
        let (silent, _) = with(|_| ());
        assert!(!can_invite(&silent.registry, &silent.cache, CAL));
    }

    /// The phone sent the label's id and the colour as read: a colour chosen
    /// there never reached the provider, and the desktop cleared one no label
    /// here matches with every save.
    #[test]
    fn a_calendar_that_stores_colours_is_sent_the_one_chosen() {
        let (f, home) = with(|c| c.supports_event_color = true);
        let label = |name, hex| f.local.create_color_label(name, hex).unwrap().id;
        let (red, blue) = (label("Red", "#ff0000"), label("Blue", "#0000ff"));
        let (red, blue) = (Some(red.as_str()), Some(blue.as_str()));

        let sent = |label, read| f.sent(CAL, label, read);
        assert_eq!(sent(red, None).as_deref(), Some("#ff0000"), "chosen");
        let changed = sent(blue, Some("#ff0000"));
        assert_eq!(changed.as_deref(), Some("#0000ff"), "changed");
        assert_eq!(sent(None, None), None, "taken away");
        // No label is named: the colour read stays, whether a label here has
        // it (a row of the cache, which comes without its label) or not.
        for read in ["#ff0000", "#123456"] {
            assert_eq!(sent(None, Some(read)).as_deref(), Some(read));
        }
        // So does the one read with a label deleted since.
        let gone = sent(Some("gone"), Some("#ff0000"));
        assert_eq!(gone.as_deref(), Some("#ff0000"));

        // A calendar that keeps none is sent none; one never listed, what
        // the event came with.
        let read = Some("#123456");
        assert_eq!(f.sent(&home, red, read), None);
        let (keeps_none, _) = with(|_| ());
        let mut hex = read.map(str::to_owned);
        let (local, registry) = (&keeps_none.local, &keeps_none.registry);
        send_colour(local, registry, &keeps_none.cache, CAL, None, &mut hex).unwrap();
        assert_eq!(hex, None);
        assert_eq!(f.sent("unlisted", red, read).as_deref(), read);
    }

    #[test]
    fn a_colour_stays_on_this_device_only_where_the_calendar_keeps_none() {
        let red = |f: &Fixture| f.local.create_color_label("Red", "#ff0000").unwrap().id;
        let (f, home) = with(|_| ());
        let id = red(&f);
        f.give(CAL, Some(id.as_str()));
        assert_eq!(f.given(), [("ev-1".to_owned(), id.as_str().to_owned())]);
        f.give(CAL, None);
        assert!(f.given().is_empty());
        f.give(&home, Some(id.as_str()));
        assert!(f.given().is_empty(), "a local event carries its own");

        let (stores, _) = with(|c| c.supports_event_color = true);
        let id = red(&stores);
        stores.give(CAL, Some(id.as_str()));
        assert!(stores.given().is_empty());
        // One given before the calendar stored colours goes with a save.
        OverridesRepo::new(&stores.db)
            .set_event_color_label("ev-1", id.as_str())
            .unwrap();
        assert_eq!(stores.given().len(), 1);
        forget_colour(&stores.db, "ev-1");
        assert!(stores.given().is_empty());
    }
}
