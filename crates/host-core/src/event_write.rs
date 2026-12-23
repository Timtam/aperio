//! The host's guard in front of every event write (decisions 67a, 70a, 71a,
//! 72a and 106).
//!
//! The rules live in `cal_core::attendee` and `cal_core::event_diff`; this
//! module only feeds them what a host has and a frontend does not: the event as
//! the cache last read it, and whether the cache has been read from the
//! provider since this app last wrote there — which the ticket it hands out
//! keeps true while the write is in flight. Both hosts, the desktop commands
//! and the mobile `Host`, call it before any adapter or the local store sees an
//! event, so neither can forget a path the other covers.

use cal_core::{Calendar, Event, EventRecurrence, NewEvent};

use crate::cache::CacheStore;

/// An event write in progress, from the guard until the host drops it
/// (decision 106). While it is held, and after it ends however it ends, no
/// cached row of that calendar counts as the copy an editor opened until a
/// refresh has read the calendar again ([`CacheStore::events_proven`]). Hold
/// it across the adapter call: `let _write = guard_update(..)`. `let _ = ..`
/// would drop it at once.
#[must_use = "the write is fenced only while the ticket is held"]
pub struct EventWriteTicket {
    cache: CacheStore,
    account: String,
    calendar: String,
    held_id: Option<String>,
}

impl EventWriteTicket {
    /// The id of the cached row the guard compared the write with, where the
    /// cache held one. It can differ from the id the write was sent under:
    /// an editor opened before a refresh re-minted the id (Exchange folds a
    /// ChangeKey into it) still sends the old one, and the cache finds the row
    /// by its item (`CacheStore::read_event`). Whoever follows the saved
    /// event to a new id follows this one too.
    pub fn held_id(&self) -> Option<&str> {
        self.held_id.as_deref()
    }
}

impl Drop for EventWriteTicket {
    fn drop(&mut self) {
        self.cache.end_event_write(&self.account, &self.calendar);
    }
}

/// Before an update. The organizer leaves the invitees, a send intent survives
/// only for an event the account organizes with someone else invited, and the
/// adapter is told to leave the provider's attendee list alone when the edit
/// did not change who is invited.
///
/// `read_calendar` is the calendar the event was read from: on a move to
/// another calendar, the one it leaves. The cache does not hold local events,
/// so for those there is nothing to compare with and the list is written as
/// always.
///
/// And the fields the edit left exactly as that copy has them are marked kept
/// (decision 106), so an adapter that writes field by field leaves them as the
/// provider has them — only while every cached row of the calendar was read
/// from the provider after this app's last write there
/// ([`CacheStore::events_proven`]). A write only marks the cache stale and
/// leaves the rows, so until the next refresh a row is the one from BEFORE that
/// write, and an edit rebuilt from it — a split's restore, a revert, a meeting
/// link removed right after it was added — would look untouched field by field
/// and never be written. The proof is asked before the row is read, so a
/// refresh landing in between can only make the row newer, never older.
///
/// A series whose repeat the edit removed is marked so
/// ([`Event::clear_recurrence`], decision 280) when that copy had one and is
/// the version the edit was made from: an adapter that leaves out a missing
/// rule then sends its delete value, and only then. A zone the edit took away
/// is marked the same way, each edge on its own ([`Event::clear_zone`],
/// [`Event::clear_end_zone`]; DESIGN-event-time-zone.md, 3d, D1). An edge
/// whose zone the edit names anew, compared as text with that copy, is marked
/// without that proof ([`Event::zone_changed`], [`Event::end_zone_changed`];
/// 2f): a respelling takes nothing away.
///
/// Returns the write's ticket: the host holds it across the adapter call.
pub fn guard_update(
    cache: &CacheStore,
    account: &str,
    read_calendar: &str,
    event: &mut Event,
) -> EventWriteTicket {
    let proven = cache.events_proven(account, read_calendar);
    let read = match cache.read_event(account, read_calendar, &event.id) {
        Ok(read) => read,
        Err(err) => {
            tracing::warn!(?err, event_id = %event.id, "reading the cached event for the write guard failed");
            None
        }
    };
    cal_core::attendee::guard_update(event, read.as_ref());
    // Always assigned, never merged: an event that comes back from a save and
    // is sent again must not carry an old list in.
    event.keep_fields = cal_core::event_diff::kept_fields(event, read.as_ref(), proven);
    // Assigned the same way: the repeat is removed only from the version the
    // edit was made from (decision 280).
    event.clear_recurrence = cal_core::event_diff::clears_recurrence(event, read.as_ref());
    (event.clear_zone, event.clear_end_zone) =
        cal_core::event_diff::clears_zones(event, read.as_ref());
    // And so are the edges whose zone the edit names anew: a writer that
    // spells zones in its platform's names respells only those (2f).
    (event.zone_changed, event.end_zone_changed) =
        cal_core::event_diff::changed_zones(event, read.as_ref());
    // The hint of a create that returned the row belongs to that create.
    event.last_look_error = None;
    // Begun only now, so this write's own ticket never disproves the copy it
    // was just compared with.
    cache.begin_event_write(account, read_calendar);
    EventWriteTicket {
        cache: cache.clone(),
        account: account.to_string(),
        calendar: read_calendar.to_string(),
        held_id: read.map(|read| read.id),
    }
}

/// Before a create: see `cal_core::attendee::guard_create`.
pub fn guard_create(event: &mut NewEvent) {
    cal_core::attendee::guard_create(event);
}

/// Before a create that brings the changed occurrences of its series
/// ([`NewEvent::changed_occurrences`]): only into a calendar that takes them
/// (`takes`, the manifest's `recurrence.takes_changed_occurrences`), only with
/// a series, and each a standing occurrence with a slot of its own. Anything
/// else is refused: the surface counted them as kept and asked about none, so
/// none may be dropped.
pub fn guard_changed_occurrences(
    recurrence: Option<&EventRecurrence>,
    rows: &[Event],
    takes: impl FnOnce() -> bool,
) -> cal_core::Result<()> {
    if rows.is_empty() {
        return Ok(());
    }
    let refuse = |why: &str| Err(cal_core::Error::invalid_input(why));
    if !takes() {
        return refuse("this calendar takes no changed occurrences with a new series");
    }
    let Some(recurrence) = recurrence else {
        return refuse("changed occurrences belong to a series, and this event is none");
    };
    let mut slots = std::collections::HashSet::new();
    for row in rows {
        let Some((_, slot)) = cal_core::split_override_id(&row.id)? else {
            return refuse("a changed occurrence names no occurrence of the series");
        };
        if row.cancelled || recurrence.exceptions.contains(&slot) {
            return refuse("a deleted occurrence is no changed one");
        }
        if !slots.insert(slot) {
            return refuse("two changed occurrences name the same one");
        }
    }
    Ok(())
}

/// The event a move into another calendar creates there, where the provider
/// does not move it itself ([`move_by_provider`]): `event` as the save carries
/// it, with the `changed` occurrences of its series that the target takes.
/// `other_account`: the target belongs to another account than the source.
///
/// Silent: a move is no new invitation. The organizer goes along, so the
/// create guard keeps it out of the invitees at the target too (decision 72a).
///
/// It gets a new UID there: created before the source is gone, the same one
/// would stand twice at the provider for a moment, which nobody measured a
/// server to accept (DESIGN-file-import.md). A meeting whose invitations went
/// out as a file keeps its UID into another account, where it cannot stand
/// twice: the guests' calendars know it by that UID
/// (DESIGN-invitation-file.md).
pub fn event_at_target(event: &Event, changed: Vec<Event>, other_account: bool) -> NewEvent {
    NewEvent {
        title: event.title.clone(),
        description: event.description.clone(),
        location: event.location.clone(),
        start: event.start,
        end: event.end,
        all_day: event.all_day,
        recurrence: event.recurrence.clone(),
        tzid: event.tzid.clone(),
        end_tzid: event.end_tzid.clone(),
        color_label: event.color_label.clone(),
        // The target adapter writes or drops it as its service allows (iCloud
        // drops it).
        color_hex: event.color_hex.clone(),
        reminders: event.reminders.clone(),
        sound: event.sound.clone(),
        attendees: event.attendees.clone(),
        send_invitations: false,
        organizer: event.organizer.clone(),
        organized_elsewhere: event.organized_elsewhere,
        uid_to_keep: (event.invites_by_file && other_account)
            .then(|| event.ical_uid.clone())
            .flatten(),
        keeps_invitation: false,
        // Who invites stays the user's choice at the target.
        invites_by_file: event.invites_by_file,
        changed_occurrences: changed,
    }
}

/// The ids a carried occurrence had and has: what Aperio keeps itself under
/// an occurrence's id (its private reminders) follows it to the new series.
/// `rows` are the occurrences as they were sent, `old_series` the ids their
/// series is known by at the source, `created` the new one's. The new id names
/// its slot to the second in UTC; where an adapter reads it back in another
/// spelling, the reminder scan's repair finds the row by its title and start.
pub fn carried_occurrence_ids(
    rows: &[Event],
    old_series: &[&str],
    created: &str,
) -> Vec<(String, String)> {
    let marker = cal_core::OVERRIDE_ID_MARKER;
    rows.iter()
        .filter_map(|row| row.id.split_once(marker))
        .filter_map(|(_, slot)| {
            let at = chrono::DateTime::parse_from_rfc3339(slot).ok()?;
            let at = at
                .to_utc()
                .to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
            let new = format!("{created}{marker}{at}");
            Some(
                old_series
                    .iter()
                    .map(move |series| (format!("{series}{marker}{slot}"), new.clone())),
            )
        })
        .flatten()
        .collect()
}

/// Before the create of a meeting whose invitations the user sends as a
/// file (DESIGN-invitation-file.md): only where the calendar offers it. A
/// calendar that is not in `calendars`, or does not offer it, keeps the
/// provider's way, so a provider that cannot keep quiet is never told it
/// should. The meeting's iCalendar UID, which the file carries, is the
/// adapter's to give: each hands back the one it stored (Exchange and a local
/// calendar mint one for such a meeting, CalDAV and Google always have one).
pub fn guard_invites_by_file(event: &mut NewEvent, calendars: &[Calendar], calendar_id: &str) {
    if event.invites_by_file
        && !calendars
            .iter()
            .any(|c| c.id == calendar_id && c.invites_by_file)
    {
        event.invites_by_file = false;
    }
}

/// Before the create of an imported invitation: see
/// `cal_core::attendee::guard_invitation_import`. `calendars` is the listing
/// the target calendar is in; one that is not there keeps nothing, the way in
/// which nobody is told anything.
pub fn guard_invitation_import(event: &mut NewEvent, calendars: &[Calendar], calendar_id: &str) {
    let import = calendars
        .iter()
        .find(|c| c.id == calendar_id)
        .map(|c| c.invitation_import)
        .unwrap_or_default();
    cal_core::attendee::guard_invitation_import(event, import);
}

/// Move `event` — as the save carries it, its `calendar_id` already the
/// target — out of `from_calendar_id` into another calendar of the same
/// account the way the provider moves it
/// ([`cal_core::CalendarFeature::move_event`]), where a re-create would lose
/// what matters: a meeting invited by file keeps the UID its guests know it by
/// (DESIGN-invitation-file.md; measured 2026-11-29, iCloud refuses a second
/// resource under the same UID).
///
/// Such a meeting is one invited by file as the save asks, or as it is stored
/// (`stored_by_file`): a save that switches it back to the provider moves it
/// all the same, and the switch is written onto the moved event, under the
/// UID the guests know (review round 4, finding 2).
///
/// `Ok(None)`: not such a move, or the provider cannot move; the caller
/// creates at the target and deletes at the source, as for any other move.
/// `Ok(Some(moved))`: the event lies at its new place under `moved`'s id,
/// whether or not it could be read back there. The caller carries what it
/// keys by the old id across at once, then writes the rest of the save with
/// [`write_edit_after_move`]: a failure there leaves the move standing
/// (review round 3, findings 3 and 8; round 4, finding 1).
pub async fn move_by_provider(
    adapter: &dyn cal_core::CalendarFeature,
    event: &Event,
    from_calendar_id: &str,
    stored_by_file: bool,
) -> cal_core::Result<Option<cal_core::MovedEvent>> {
    if !(event.invites_by_file || stored_by_file)
        || cal_core::split_override_id(&event.id)?.is_some()
    {
        return Ok(None);
    }
    match adapter
        .move_event(&event.id, from_calendar_id, &event.calendar_id)
        .await
    {
        Ok(moved) => Ok(Some(moved)),
        Err(cal_core::Error::Unsupported(_)) => Ok(None),
        Err(err) => Err(err),
    }
}

/// Write what else the save carried onto the event [`move_by_provider`] put
/// in place: the fields it changed, and the way its invitations go when the
/// save switched it (review round 3, finding 2). Nothing changed, nothing is
/// written. A failure is a save that stands in part
/// ([`cal_core::Error::after_landed`]): the move landed.
pub async fn write_edit_after_move(
    adapter: &dyn cal_core::CalendarFeature,
    event: &Event,
    moved: Event,
) -> cal_core::Result<Event> {
    if cal_core::event_diff::changed_fields(event, &moved).is_empty()
        && event.invites_by_file == moved.invites_by_file
    {
        return Ok(moved);
    }
    let mut edited = event.clone();
    edited.id = moved.id.clone();
    edited.etag = moved.etag.clone();
    edited.calendar_id = moved.calendar_id.clone();
    adapter
        .update_event(edited)
        .await
        .map_err(|err| err.after_landed("update"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    fn meeting(id: &str, calendar: &str, title: &str) -> Event {
        let mut event: Event = serde_json::from_value(serde_json::json!({
            "id": id,
            "calendar_id": calendar,
            "title": title,
            "start": "2026-12-14T09:00:00Z",
            "end": "2026-12-14T10:00:00Z",
            "all_day": false,
            "reminders": [],
            "attendees": ["Ana <ana@example.org>"],
            "created_at": "2026-01-01T00:00:00Z",
            "updated_at": "2026-01-01T00:00:00Z"
        }))
        .unwrap();
        event.invites_by_file = true;
        event
    }

    /// The occurrence of 21 December of the series `ev-1`, changed.
    fn row(slot: &str) -> Event {
        meeting(
            &format!("ev-1{}{slot}", cal_core::OVERRIDE_ID_MARKER),
            "cal-a",
            "Moved",
        )
    }

    fn series() -> EventRecurrence {
        EventRecurrence {
            rrule: "FREQ=WEEKLY".into(),
            exceptions: vec!["2026-12-28T09:00:00Z".parse().unwrap()],
        }
    }

    /// Changed occurrences reach only a calendar that takes them, with their
    /// series, each naming a standing occurrence of its own. Without any, the
    /// calendar is not even asked.
    #[test]
    fn changed_occurrences_go_only_where_all_of_them_can_be_kept() {
        let weekly = series();
        let ok = |rows: &[Event]| guard_changed_occurrences(Some(&weekly), rows, || true);
        let refused = |answer: cal_core::Result<()>| {
            assert!(
                matches!(answer, Err(cal_core::Error::InvalidInput(_))),
                "{answer:?}"
            );
        };
        let first = row("2026-12-21T09:00:00Z");

        guard_changed_occurrences(None, &[], || unreachable!("nothing to ask for")).unwrap();
        ok(&[first.clone(), row("2027-01-04T09:00:00Z")]).unwrap();

        let one = std::slice::from_ref(&first);
        refused(guard_changed_occurrences(Some(&weekly), one, || false));
        refused(guard_changed_occurrences(None, one, || true));
        // No occurrence, or none that can be read.
        refused(ok(&[meeting("ev-1", "cal-a", "Series")]));
        refused(ok(&[row("some day")]));
        // Deleted in the series, or a deletion itself.
        refused(ok(&[row("2026-12-28T09:00:00Z")]));
        refused(ok(&[Event {
            cancelled: true,
            ..first.clone()
        }]));
        // The same occurrence twice, in two spellings.
        refused(ok(&[first, row("2026-12-21T10:00:00+01:00")]));
    }

    /// The copy a move creates tells nobody, names the organizer, takes the
    /// changed occurrences along, and keeps its UID only where that cannot
    /// stand twice: for a meeting invited by file, in another account.
    #[test]
    fn the_copy_at_the_target_brings_what_the_move_carries() {
        let mut event = meeting("ev-1", "cal-b", "Planning");
        event.recurrence = Some(series());
        event.organizer = Some("toni@example.org".into());
        event.ical_uid = Some("uid-1".into());
        event.send_invitations = true;
        let rows = vec![row("2026-12-21T09:00:00Z")];

        let made = event_at_target(&event, rows.clone(), true);
        assert_eq!(made.changed_occurrences, rows);
        assert_eq!(made.recurrence, event.recurrence);
        assert_eq!(made.attendees, event.attendees);
        assert_eq!(made.organizer.as_deref(), Some("toni@example.org"));
        assert!(!made.send_invitations);
        assert!(made.invites_by_file);
        assert_eq!(made.uid_to_keep.as_deref(), Some("uid-1"));

        let within = event_at_target(&event, Vec::new(), false);
        assert_eq!(within.uid_to_keep, None);
        event.invites_by_file = false;
        assert_eq!(event_at_target(&event, Vec::new(), true).uid_to_keep, None);
    }

    /// What is kept under a changed occurrence's id finds it under the new
    /// series, from every id the old one was known by.
    #[test]
    fn a_carried_occurrence_is_found_under_its_new_series() {
        let rows = [
            row("2026-12-21T09:00:00Z"),
            // As Exchange spells its slots.
            row("2027-01-04T09:00:00+00:00"),
        ];
        let pair = |old: &str, new: &str| (old.to_string(), new.to_string());
        assert_eq!(
            carried_occurrence_ids(&rows, &["ev-1|ck2", "ev-1|ck1"], "new-1"),
            [
                pair(
                    "ev-1|ck2::rid::2026-12-21T09:00:00Z",
                    "new-1::rid::2026-12-21T09:00:00Z"
                ),
                pair(
                    "ev-1|ck1::rid::2026-12-21T09:00:00Z",
                    "new-1::rid::2026-12-21T09:00:00Z"
                ),
                pair(
                    "ev-1|ck2::rid::2027-01-04T09:00:00+00:00",
                    "new-1::rid::2027-01-04T09:00:00Z"
                ),
                pair(
                    "ev-1|ck1::rid::2027-01-04T09:00:00+00:00",
                    "new-1::rid::2027-01-04T09:00:00Z"
                ),
            ]
        );
    }

    /// A provider that moves or cannot, and says what it was asked.
    struct Mover {
        moves: bool,
        update_fails: bool,
        calls: Mutex<Vec<String>>,
    }

    impl Mover {
        fn new(moves: bool, update_fails: bool) -> Self {
            Self {
                moves,
                update_fails,
                calls: Mutex::new(Vec::new()),
            }
        }
        fn calls(&self) -> Vec<String> {
            self.calls.lock().unwrap().clone()
        }
    }

    #[async_trait::async_trait]
    impl cal_core::CalendarFeature for Mover {
        async fn list_calendars(&self) -> cal_core::Result<Vec<Calendar>> {
            unreachable!()
        }
        async fn get_events(
            &self,
            _calendar: &str,
            _range: cal_core::DateRange,
        ) -> cal_core::Result<Vec<Event>> {
            unreachable!()
        }
        async fn create_event(&self, _calendar: &str, _event: NewEvent) -> cal_core::Result<Event> {
            unreachable!("a move by the provider creates nothing")
        }
        async fn update_event(&self, event: Event) -> cal_core::Result<Event> {
            self.calls.lock().unwrap().push(format!(
                "update {} {} {} {:?}",
                event.id, event.calendar_id, event.title, event.etag
            ));
            if self.update_fails {
                return Err(cal_core::Error::Protocol("refused".into()));
            }
            Ok(event)
        }
        async fn delete_event(&self, _id: &str, _notify: bool) -> cal_core::Result<()> {
            unreachable!("a move by the provider deletes nothing")
        }
        async fn get_free_busy(
            &self,
            _emails: &[&str],
            _range: cal_core::DateRange,
        ) -> cal_core::Result<Vec<cal_core::FreeBusy>> {
            unreachable!()
        }
        async fn move_event(
            &self,
            id: &str,
            from: &str,
            to: &str,
        ) -> cal_core::Result<cal_core::MovedEvent> {
            self.calls
                .lock()
                .unwrap()
                .push(format!("move {id} {from} {to}"));
            if !self.moves {
                return Err(cal_core::Error::Unsupported("no move".into()));
            }
            let mut moved = meeting("moved-1", to, "Planning");
            moved.etag = Some("e2".into());
            Ok(cal_core::MovedEvent {
                id: moved.id.clone(),
                calendar_id: to.to_string(),
                event: Some(moved),
                read_error: None,
            })
        }
    }

    async fn moved(mover: &Mover, event: &Event) -> Event {
        move_by_provider(mover, event, "cal-a", false)
            .await
            .unwrap()
            .expect("moved")
            .event
            .expect("read back")
    }

    /// A meeting invited by file moves as the provider moves it, keeping the
    /// UID its guests know (DESIGN-invitation-file.md, 2026-11-29); nothing
    /// else changed, nothing else is written.
    #[tokio::test]
    async fn a_meeting_invited_by_file_moves_as_the_provider_moves_it() {
        let mover = Mover::new(true, false);
        let event = meeting("ev-1", "cal-b", "Planning");
        let landed = moved(&mover, &event).await;
        let written = write_edit_after_move(&mover, &event, landed).await.unwrap();
        assert_eq!(written.id, "moved-1");
        assert_eq!(mover.calls(), ["move ev-1 cal-a cal-b"]);
    }

    /// What else the save changed is written onto the moved event, under its
    /// new id, version and calendar.
    #[tokio::test]
    async fn the_edit_rides_on_the_moved_event() {
        let mover = Mover::new(true, false);
        let event = meeting("ev-1", "cal-b", "Planning, later");
        let landed = moved(&mover, &event).await;
        let written = write_edit_after_move(&mover, &event, landed).await.unwrap();
        assert_eq!(written.title, "Planning, later");
        assert_eq!(
            mover.calls(),
            [
                "move ev-1 cal-a cal-b",
                "update moved-1 cal-b Planning, later Some(\"e2\")"
            ]
        );
    }

    /// A save that switches a meeting to the file's way as it moves writes
    /// the switch onto the moved event, though no field changed (review
    /// round 3, finding 2).
    #[tokio::test]
    async fn a_switch_of_the_way_rides_on_the_moved_event() {
        let mover = Mover::new(true, false);
        let event = meeting("ev-1", "cal-b", "Planning");
        let mut landed = meeting("moved-1", "cal-b", "Planning");
        landed.invites_by_file = false;
        landed.etag = Some("e2".into());
        let written = write_edit_after_move(&mover, &event, landed).await.unwrap();
        assert!(written.invites_by_file);
        assert_eq!(
            mover.calls(),
            ["update moved-1 cal-b Planning Some(\"e2\")"]
        );
    }

    /// Anything else, an occurrence, and a provider that cannot move go the
    /// old way, with nothing asked of the provider but the move.
    #[tokio::test]
    async fn other_moves_go_the_old_way() {
        let mover = Mover::new(true, false);
        let mut plain = meeting("ev-1", "cal-b", "Planning");
        plain.invites_by_file = false;
        assert!(move_by_provider(&mover, &plain, "cal-a", false)
            .await
            .unwrap()
            .is_none());
        let occurrence = meeting("ev-1::rid::2026-12-14T09:00:00Z", "cal-b", "Planning");
        assert!(move_by_provider(&mover, &occurrence, "cal-a", true)
            .await
            .unwrap()
            .is_none());
        assert!(mover.calls().is_empty());

        let cannot = Mover::new(false, false);
        let event = meeting("ev-1", "cal-b", "Planning");
        assert!(move_by_provider(&cannot, &event, "cal-a", false)
            .await
            .unwrap()
            .is_none());
    }

    /// A meeting stored as invited by file moves as the provider moves it
    /// though the save switches it back to the provider: the switch is
    /// written onto the moved event, under the UID the guests know (review
    /// round 4, finding 2).
    #[tokio::test]
    async fn a_switch_back_to_the_provider_still_moves_by_the_provider() {
        let mover = Mover::new(true, false);
        let mut back = meeting("ev-1", "cal-b", "Planning");
        back.invites_by_file = false;
        let landed = move_by_provider(&mover, &back, "cal-a", true)
            .await
            .unwrap()
            .expect("moved")
            .event
            .expect("read back");
        let written = write_edit_after_move(&mover, &back, landed).await.unwrap();
        assert!(!written.invites_by_file);
        assert_eq!(
            mover.calls(),
            [
                "move ev-1 cal-a cal-b",
                "update moved-1 cal-b Planning Some(\"e2\")"
            ]
        );
    }

    /// An edit that fails after the move landed says the save stands in part.
    #[tokio::test]
    async fn a_failed_edit_after_the_move_is_a_partial_save() {
        let mover = Mover::new(true, true);
        let event = meeting("ev-1", "cal-b", "Planning, later");
        let landed = moved(&mover, &event).await;
        let err = write_edit_after_move(&mover, &event, landed)
            .await
            .unwrap_err();
        assert!(!err.never_landed(), "{err:?}");
    }
}
