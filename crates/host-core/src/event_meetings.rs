//! The online meeting of an event: made, looked up, adopted and removed, for both hosts.
//!
//! Three things belong together: the meeting at its provider, its link in the event, and
//! the binding that says which meeting is the event's own ([`crate::meetings`]). A link
//! without the binding is a meeting nobody can remove again, so the binding is written as
//! soon as there is a meeting, and goes only once the meeting is gone.
//!
//! The link goes into the event's own fields, so that whoever reads the event, in Outlook,
//! on a phone or as a colleague who has never heard of Aperio, can join.

use std::collections::{HashSet, VecDeque};
use std::sync::Arc;

use adapter_local::{SearchFilters, SearchKind};
use cal_core::conferencing::{detect_conference, meeting_block, without_meeting_block};
use cal_core::conferencing::{ConferenceLink, ConferenceSources};
use cal_core::operation::is_leaving;
use cal_core::{series_master_id, Error, ErrorClass, Event, Landed};
use chrono::Utc;
use plugin_core::{StringCatalogue, FALLBACK_LANG};
use serde::{Deserialize, Serialize};
use vc_core::{Meeting, MeetingId, MeetingRemoval, NewMeeting, Repeats, VcAdapter};

use crate::accounts::AccountsRepo;
use crate::cache::event_key;
use crate::calendar_facts::{can_invite, is_locked, tells_guests};
use crate::event_groups::EventGroupsRepo;
use crate::event_save::{self, update_event, EventSave, EventWriteHost};
use crate::meeting_plan::{has_more, window_of_new};
use crate::meeting_successors::next_of;
use crate::meetings::{
    block_lines, meeting_guests, service_tells, should_provider_notify, EventMeeting,
    MeetingsError, MeetingsRepo, Origin,
};
use crate::reads::ReadHost;
use crate::registry::meeting_account_not_routable;
use crate::vc_calendar::account_for_calendar;

/// The event a meeting is asked about.
#[derive(Debug, Deserialize)]
pub struct MeetingEvent {
    /// A series' own id: one meeting serves all its occurrences.
    pub event_id: String,
    pub calendar_id: String,
}

#[derive(Debug, Deserialize)]
pub struct AttachMeetingRequest {
    #[serde(flatten)]
    pub at: MeetingEvent,
    /// The account that makes it.
    pub account_id: String,
    /// Link the account's permanent room instead of making a meeting.
    #[serde(default)]
    pub use_personal_room: bool,
    /// The language of the lines written into the event, English where none is named. It
    /// is the guests' language rather than the app's: the lines land in other people's
    /// calendars, where nothing words them anew.
    #[serde(default)]
    pub invitation_lang: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct AdoptMeetingRequest {
    #[serde(flatten)]
    pub at: MeetingEvent,
    /// The account that knew the link ([`EventMeetings::inspect`]).
    pub account_id: String,
    pub meeting_id: MeetingId,
    pub join_url: String,
}

/// An event with the meeting made for it, its link written in.
#[derive(Debug, Serialize)]
pub struct AttachedMeeting {
    pub event: Event,
    pub meeting: Meeting,
}

/// What is known about the meeting on an event.
#[derive(Debug, Default, Serialize)]
pub struct EventMeetingInspection {
    /// Set where the meeting is the event's own, so that Aperio can remove it.
    pub binding: Option<EventMeeting>,
    /// The meeting as its provider describes it, with those it says are invited. None
    /// where the event carries no meeting, or one no connected account knows.
    pub meeting: Option<Meeting>,
    /// The account that answered.
    pub account_id: Option<String>,
}

/// The question whether an event's meeting is deleted with it.
#[derive(Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct MeetingToo {
    /// The account the meeting is at.
    pub account_id: String,
    /// Aperio made it for this event, so the answer is most likely yes.
    pub preselected: bool,
    /// Its service mails the guests that it is off: their calendar cannot.
    pub tells_guests: bool,
}

/// What the meetings of events are read and written with.
pub struct EventMeetings<'a> {
    pub reads: ReadHost<'a>,
    pub writes: EventWriteHost<'a>,
}

impl EventMeetings<'_> {
    /// Make a meeting for an event and write its link into it.
    ///
    /// The meeting is the event's own before the event is saved, and the binding follows
    /// the event to the id that save may give it. Where the save is turned away, the
    /// meeting is taken down again. Where nobody knows what became of the save, or where
    /// the meeting cannot be taken down, it stays the event's own: it can still be
    /// removed, and the error says that part of this stands.
    ///
    /// One at a time: an editor opened anew while a meeting is being made for its event
    /// would make a second one.
    pub async fn attach(&self, request: AttachMeetingRequest) -> cal_core::Result<AttachedMeeting> {
        let _alone = self.writes.operations.meetings.lock().await;
        let vc = self.account(&request.account_id)?;
        let MeetingEvent {
            event_id,
            calendar_id,
        } = &request.at;
        let event = self.reads.event_for_meeting(event_id, calendar_id)?;
        let event = event.ok_or_else(gone)?;
        let shared = self.writes.db.shared();
        let meetings = MeetingsRepo::new(&shared);
        let own = meetings.get_including_copies(calendar_id, &event.id);
        if own.map_err(unread)?.is_some() {
            let text = "this event already has a meeting; remove it first";
            return Err(Error::InvalidInput(text.into()));
        }

        let calendar_tells = self.mails(&event);
        let guests = meeting_guests(&event);
        let notify = should_provider_notify(&guests, calendar_tells);
        // The dates of a series that are different follow as the link is saved.
        let window = window_of_new(&event, Utc::now());
        let made = vc.create_meeting(NewMeeting {
            title: event.title.clone(),
            start_time: Some(window.start_time),
            end_time: Some(window.end_time),
            repeat: match window.repeat {
                Repeats::By(repeat) => Some(repeat),
                Repeats::Once | Repeats::NoLonger => None,
            },
            description: event.description.clone(),
            use_personal_room: request.use_personal_room,
            attendees: guests.clone(),
            notify_attendees: notify,
        });
        // A room is only looked up, so nothing can be left of it.
        let meeting = made.await.map_err(|err| match err.into_core() {
            err if err.landed() == Landed::Maybe && !request.use_personal_room => {
                err.meeting_may_stand()
            }
            err => err,
        })?;
        // Whoever was told of the meeting is told that it is off.
        let removal = || MeetingRemoval::new(meeting.id.clone(), notify);

        let origin = if request.use_personal_room {
            Origin::Room
        } else {
            Origin::Made
        };
        let it = (request.account_id.as_str(), meeting.id.as_str());
        let bound = meetings.bind_to(&event, it, &meeting.join_url, origin);
        let own = match bound {
            Ok(own) => own,
            Err(err) => {
                return Err(match take_down(vc.as_ref(), removal()).await {
                    Ok(()) => unread(err),
                    Err(_) => unread(err).after_landed("event"),
                })
            }
        };
        let lang = request.invitation_lang.as_deref().unwrap_or(FALLBACK_LANG);
        let words = self.words_of(&request.account_id);
        let lines = block_lines(
            &meeting.join_details,
            &meeting.join_url,
            words.as_ref(),
            lang,
        );
        let linked = Event {
            // One channel tells the guests: the calendar where it can, else the provider.
            send_invitations: calendar_tells,
            ..with_link(event.clone(), &meeting.join_url, &meeting_block(&lines))
        };
        // The link never waits: guests are not to be told later of a meeting that may be
        // gone by then.
        let err = match self.save(linked, event.clone(), false).await {
            Ok(event) => return Ok(AttachedMeeting { event, meeting }),
            Err(err) => err,
        };
        if err.landed() != Landed::Never || take_down(vc.as_ref(), removal()).await.is_err() {
            return Err(err.after_landed("event"));
        }
        if let Err(err) = self.let_go(&request.at, &own, &[]) {
            tracing::warn!(?err, "a meeting that is gone is still the event's own");
        }
        Err(err)
    }

    /// Everything known about the meeting on an event.
    ///
    /// One of the event's own, or of a copy of it, is asked for by its id. Any other is
    /// looked up by its link, the only thing about a meeting that reaches a calendar:
    /// every account is asked in turn, and the first that knows it answers.
    ///
    /// A meeting that is just being made or removed is waited for.
    pub async fn inspect(&self, at: MeetingEvent) -> cal_core::Result<EventMeetingInspection> {
        drop(self.writes.operations.meetings.lock().await);
        let binding = self.binding(&at)?;
        if let Some(own) = &binding {
            if let Some(vc) = self.reads.registry.vc_adapter(&own.account_id) {
                return Ok(EventMeetingInspection {
                    meeting: vc.get_meeting(&own.meeting_id).await.unwrap_or(None),
                    account_id: Some(own.account_id.clone()),
                    binding,
                });
            }
        }
        let event = self.reads.event(&at.event_id, Some(&at.calendar_id))?;
        let link = event.as_ref().and_then(conference_of);
        if let Some(link) = link {
            for (account_id, vc) in self.reads.registry.snapshot_vc_adapters() {
                if let Ok(Some(meeting)) = vc.resolve_meeting(&link.join_url).await {
                    return Ok(EventMeetingInspection {
                        binding,
                        meeting: Some(meeting),
                        account_id: Some(account_id),
                    });
                }
            }
        }
        Ok(EventMeetingInspection {
            binding,
            ..Default::default()
        })
    }

    /// Make a meeting Aperio did not create the event's own, so that it can be removed
    /// here. The event carries the link already and is not written.
    pub fn adopt(&self, request: AdoptMeetingRequest) -> cal_core::Result<EventMeeting> {
        let AdoptMeetingRequest {
            at,
            account_id,
            meeting_id,
            join_url,
        } = request;
        let event = self.reads.event(&at.event_id, Some(&at.calendar_id))?;
        let event = event.ok_or_else(gone)?;
        let shared = self.writes.db.shared();
        let it = (account_id.as_str(), meeting_id.as_str());
        let bound = MeetingsRepo::new(&shared).bind_to(&event, it, &join_url, Origin::Adopted);
        bound.map_err(unread)
    }

    /// Remove the event's own meeting, or that of a copy of it, and take its link out of
    /// every copy. Answers the event without the link, then the copies as they were
    /// saved; nothing where it has no meeting of its own: another's link stays, and
    /// joining goes on working.
    ///
    /// The meeting goes first. Where that fails nothing is changed, and it stays the
    /// event's own.
    pub async fn detach(&self, at: MeetingEvent) -> cal_core::Result<Vec<Event>> {
        let _alone = self.writes.operations.meetings.lock().await;
        let Some(own) = self.binding(&at)? else {
            return Ok(Vec::new());
        };
        let vc = self.account(&own.account_id)?;
        let link = own.join_url.as_str();
        let opened = self
            .reads
            .event_for_meeting(&at.event_id, &at.calendar_id)?;
        let linked = self.linked(link, opened.as_ref(), &own)?;
        let notify = !self.calendars_tell(&own, &linked)?;
        let removal = MeetingRemoval::new(own.meeting_id.clone(), notify);
        take_down(vc.as_ref(), removal).await?;
        let forgotten = self.let_go(&at, &own, &linked);
        forgotten.map_err(|err| unread(err).after_landed("event"))?;

        let is_opened =
            |event: &&Event| opened.as_ref().is_some_and(|it| place(it) == place(event));
        let (opened, copies): (Vec<_>, Vec<_>) = linked.iter().partition(is_opened);
        let stands = match opened.first() {
            Some(event) => self.without_link(event, link, true).await,
            // Nothing to save: it has no link, or loses it by its calendar's own doing.
            None => self.reads.event(&at.event_id, Some(&at.calendar_id)),
        };
        let mut rows = vec![stands.and_then(|event| Ok(unlinked(event.ok_or_else(gone)?, link)))];
        // Every copy is cleared, also where another could not be.
        for copy in copies {
            let saved = self.without_link(copy, link, false).await;
            rows.extend(saved.transpose());
        }
        let rows: cal_core::Result<_> = rows.into_iter().collect();
        rows.map_err(|err| err.after_landed("event"))
    }

    /// What to ask before a whole event or series is deleted: whether its meeting goes too.
    ///
    /// Nothing where there is none to delete: it belongs to somebody else, its account is
    /// not connected, or it is the account's own room, which stays. And nothing where
    /// another event leads to the meeting still, or is to take it over. That one can remove
    /// it later.
    pub fn before_deletion(&self, at: &MeetingEvent) -> cal_core::Result<Option<MeetingToo>> {
        let event = self.reads.event(&at.event_id, Some(&at.calendar_id))?;
        let Some(event) = event.filter(|event| !event.organized_elsewhere) else {
            return Ok(None);
        };
        let Some(own) = self.binding(at)? else {
            return Ok(None);
        };
        let is_served = self.reads.registry.vc_adapter(&own.account_id).is_some();
        let is_room = own.origin == Some(Origin::Room);
        if !is_served || is_room || self.goes_over(&own)? {
            return Ok(None);
        }
        if self.is_elsewhere(&own.join_url, &event)? {
            return Ok(None);
        }
        Ok(Some(MeetingToo {
            tells_guests: self.service_tells(&event),
            preselected: own.origin == Some(Origin::Made),
            account_id: own.account_id,
        }))
    }

    /// Delete an event, or one occurrence of a series its provider holds as a row of its
    /// own. `calendar` says whose it is; without one it is the local store's.
    /// `send_cancellations`: the organizer asked the provider to tell the guests.
    /// `with_meeting`: its meeting goes too, once the event is gone
    /// ([`Self::before_deletion`]).
    ///
    /// `Some`, the event as it is shown, where the deletion waits: it stays in sight until
    /// it arrived ([`EventSave::may_wait`]).
    pub async fn delete_event(
        &self,
        id: &str,
        calendar: Option<&str>,
        send_cancellations: bool,
        with_meeting: bool,
        may_wait: bool,
    ) -> cal_core::Result<Option<Event>> {
        let meeting = match calendar.filter(|_| with_meeting) {
            Some(calendar) => self.goes_along(calendar, id)?,
            None => None,
        };
        let (host, tells) = (&self.writes, send_cancellations);
        event_save::delete_event(host, id, calendar, tells, may_wait, meeting).await
    }

    /// The meeting of the event is its own from here on, where it was that of a copy or of
    /// an event that is gone. Whether its service tells the guests that it is off, `None`
    /// where the event has no meeting.
    fn goes_along(&self, calendar: &str, id: &str) -> cal_core::Result<Option<bool>> {
        let at = MeetingEvent {
            event_id: id.to_owned(),
            calendar_id: calendar.to_owned(),
        };
        let Some(own) = self.binding(&at)? else {
            return Ok(None);
        };
        let Some(event) = self.reads.event(id, Some(calendar))? else {
            return Ok(None);
        };
        let made_for = (own.calendar_id.as_str(), own.event_id.as_str());
        let shared = self.writes.db.shared();
        let meetings = MeetingsRepo::new(&shared);
        meetings.moved(made_for, place(&event)).map_err(unread)?;
        // Where nobody wrote down what its service was told, the list of what waits names the
        // meeting as its event is named.
        let (title, start) = (event.title.as_str(), event.start.to_rfc3339());
        let named = meetings.refresh_signature(&event.id, &event.calendar_id, title, &start);
        named.map_err(unread)?;
        Ok(Some(self.service_tells(&event)))
    }

    fn service_tells(&self, event: &Event) -> bool {
        service_tells(self.reads.registry, self.reads.cache, event)
    }

    /// Whether a series is to take over the meeting once its event is gone or over.
    fn goes_over(&self, own: &EventMeeting) -> cal_core::Result<bool> {
        let meeting = (own.account_id.as_str(), own.meeting_id.as_str());
        let next = self.writes.db.with_read_conn(|c| next_of(c, meeting));
        next.map(|next| next.is_some())
            .map_err(|err| Error::Internal(err.to_string()))
    }

    /// Whether an event of yours other than `event` and its occurrences names the link, and
    /// is to stay. One that is over does not count where this one is not: a series you split
    /// leaves the meeting to its new part, and names it for good.
    fn is_elsewhere(&self, link: &str, event: &Event) -> cal_core::Result<bool> {
        let words = link.split(|c: char| !c.is_alphanumeric());
        let words: Vec<_> = words.filter(|word| !word.is_empty()).collect();
        let filters = SearchFilters {
            kind: SearchKind::Events,
            ..Default::default()
        };
        let found = self.reads.search(&words.join(" "), &filters)?;
        let whole = |event: &Event| {
            let series = event_key(series_master_id(&event.id)).to_owned();
            (event.calendar_id.clone(), series)
        };
        let now = Utc::now();
        let has_more = |event: &Event| has_more(event, now);
        Ok(found.events.iter().any(|other| {
            carries(other, link)
                && (has_more(other) || !has_more(event))
                && !other.organized_elsewhere
                && !is_leaving(other.pending)
                && whole(other) != whole(event)
                && account_for_calendar(&other.calendar_id).is_none()
        }))
    }

    /// The events to take the link out of: `opened`, the one the meeting was made for, the
    /// organizer's where one of them is a guest's, and every copy of those.
    ///
    /// Left out is what nobody can change here ([`is_locked`]), such as the row in the
    /// calendar of the meeting's own account. And where the organizer's event and a guest's
    /// have one id, as at Google, they are one to the server: the organizer's is written.
    fn linked(
        &self,
        link: &str,
        opened: Option<&Event>,
        own: &EventMeeting,
    ) -> cal_core::Result<Vec<Event>> {
        let opened = opened.map(|event| (event.calendar_id.clone(), event.id.clone()));
        let made_for = (own.calendar_id.clone(), own.event_id.clone());
        let mut places: VecDeque<_> = opened.iter().cloned().chain([made_for]).collect();
        let shared = self.writes.db.shared();
        let groups = EventGroupsRepo::new(&shared);
        let mut seen = HashSet::new();
        let mut found: Vec<Event> = Vec::new();
        while let Some(at) = places.pop_front() {
            if !seen.insert(at.clone()) {
                continue;
            }
            let copies = groups.groups_for_events(std::slice::from_ref(&at));
            let copies = copies.map_err(|err| Error::Internal(err.to_string()))?;
            let copies = copies.into_iter().flat_map(|group| group.members);
            places.extend(copies.map(|copy| (copy.calendar_id, copy.event_id)));
            let (calendar, id) = at;
            let Some(event) = self.reads.event(&id, Some(&calendar))? else {
                continue;
            };
            if !carries(&event, link) {
                continue;
            }
            // Known by the id alone, it may have copies under the place it really has.
            places.push_back((event.calendar_id.clone(), event.id.clone()));
            places.extend(self.reads.organizers_copy(&event));
            let known = found.iter().any(|had| place(had) == place(&event));
            if !known && !is_locked(self.reads.registry, self.reads.cache, &event) {
                found.extend(self.reads.event_for_meeting(&id, &calendar)?);
            }
        }
        let organized = found.iter().filter(|event| !event.organized_elsewhere);
        let organized: HashSet<_> = organized.map(|event| event.id.clone()).collect();
        found.retain(|event| !(event.organized_elsewhere && organized.contains(&event.id)));
        Ok(found)
    }

    /// Whether the guests hear from a calendar that the meeting is gone, with the link taken
    /// out of `linked`. Otherwise its provider is to tell them, also where the event has no
    /// guests: an adopted meeting may have some the event never knew.
    ///
    /// Of an event that cannot be read, only its calendar is known.
    fn calendars_tell(&self, own: &EventMeeting, linked: &[Event]) -> cal_core::Result<bool> {
        let calendar = own.calendar_id.as_str();
        let is_known = self.reads.event(&own.event_id, Some(calendar))?.is_some();
        Ok(linked.iter().any(|event| self.mails(event))
            || !is_known && can_invite(self.reads.registry, self.reads.cache, calendar))
    }

    /// Whether the event's calendar tells its guests of a change.
    fn mails(&self, event: &Event) -> bool {
        let tells = tells_guests(self.reads.registry, self.reads.cache, event);
        tells && !meeting_guests(event).is_empty()
    }

    /// The event with the link taken out of it, saved only where it still carries it. It is
    /// read again: the meeting's provider may have taken its time. The meeting is gone, so
    /// the link goes when it can. None where the event is gone, or is on its way out: saved
    /// once more it would stay, which only the one you `opened` is to.
    async fn without_link(
        &self,
        event: &Event,
        link: &str,
        opened: bool,
    ) -> cal_core::Result<Option<Event>> {
        let event = self.reads.event(&event.id, Some(&event.calendar_id))?;
        let Some(event) = event.filter(|event| opened || !is_leaving(event.pending)) else {
            return Ok(None);
        };
        if !carries(&event, link) {
            return Ok(Some(event));
        }
        let cleared = Event {
            send_invitations: self.mails(&event),
            ..unlinked(event.clone(), link)
        };
        match self.save(cleared, event, true).await {
            Err(err) if err.class() == ErrorClass::NotFound => Ok(None),
            saved => saved.map(Some),
        }
    }

    /// Let go of a meeting, by the id its event has now: while the provider was asked, a
    /// change that waited may have gone out and given the event another. An event of
    /// `linked` lets go of it as well: two may have been given the same personal room
    /// before they became copies of each other.
    fn let_go(
        &self,
        at: &MeetingEvent,
        own: &EventMeeting,
        linked: &[Event],
    ) -> Result<(), MeetingsError> {
        let is_it = |it: &EventMeeting| {
            (&it.account_id, &it.meeting_id) == (&own.account_id, &own.meeting_id)
        };
        let now = self.binding(at).ok().flatten().filter(is_it);
        let shared = self.writes.db.shared();
        let meetings = MeetingsRepo::new(&shared);
        meetings.unbind(&now.as_ref().unwrap_or(own).event_id)?;
        for event in linked {
            if meetings.get(&event.id)?.as_ref().is_some_and(is_it) {
                meetings.unbind(&event.id)?;
            }
        }
        Ok(())
    }

    /// The meeting of the event's own, or of a copy of it. It is looked up by the id the
    /// event has now: an editor may have been open since before a save gave it another.
    /// Where neither has one, that of an event that is gone or on its way out, whose link
    /// this one carries.
    fn binding(&self, at: &MeetingEvent) -> cal_core::Result<Option<EventMeeting>> {
        let event = self.reads.event(&at.event_id, Some(&at.calendar_id))?;
        let id = event.as_ref().map_or(&at.event_id, |event| &event.id);
        let shared = self.writes.db.shared();
        let meetings = MeetingsRepo::new(&shared);
        let found = meetings.get_including_copies(&at.calendar_id, id);
        let found = found.map_err(unread)?;
        let Some(event) = event.filter(|_| found.is_none()) else {
            return Ok(found);
        };
        for own in meetings.list().map_err(unread)? {
            if own.calendar_id.is_empty() || !carries(&event, &own.join_url) {
                continue;
            }
            let made_for = self.reads.event(&own.event_id, Some(&own.calendar_id))?;
            if made_for.is_none_or(|made_for| is_leaving(made_for.pending)) {
                return Ok(Some(own));
            }
        }
        Ok(None)
    }

    /// Save what became of the event as it was read, where it lies.
    async fn save(&self, event: Event, before: Event, may_wait: bool) -> cal_core::Result<Event> {
        let save = EventSave {
            event,
            previous_calendar_id: None,
            before: Some(before),
            changed_occurrences: Vec::new(),
            may_wait,
        };
        update_event(&self.writes, save).await
    }

    fn account(&self, id: &str) -> cal_core::Result<Arc<dyn VcAdapter>> {
        let vc = self.reads.registry.vc_adapter(id);
        vc.ok_or_else(|| meeting_account_not_routable(id))
    }

    /// The words the account's plugin has for the lines of an invitation. Without any,
    /// its lines keep the labels it gave them.
    fn words_of(&self, account: &str) -> Option<StringCatalogue> {
        let shared = self.writes.db.shared();
        let account = AccountsRepo::new(&shared).get(account).ok().flatten()?;
        let kind = account.adapter_kind.as_str();
        let plugin = self.writes.plugins.plugin_for_adapter_kind(kind)?;
        let words = plugin.manifest.strings.clone();
        (!words.is_empty()).then_some(words)
    }
}

/// Take a meeting down at its provider. One that is gone already needs nothing, and
/// neither does a permanent room: it belongs to the account, so for the event it is only
/// a link to be taken out.
pub(crate) async fn take_down(vc: &dyn VcAdapter, removal: MeetingRemoval) -> cal_core::Result<()> {
    let Err(err) = vc.delete_meeting(removal).await else {
        return Ok(());
    };
    let err = err.into_core();
    tracing::info!(%err, "a meeting was not taken down");
    match err.class() {
        ErrorClass::NotFound | ErrorClass::Unsupported => Ok(()),
        _ => Err(err),
    }
}

/// `event` with the lines of its meeting: under its description, and the link as its
/// place where it names none. "Room 3.14" stays, people sit there.
fn with_link(event: Event, link: &str, lines: &str) -> Event {
    let filled = |text: &Option<String>| text.clone().filter(|text| !text.trim().is_empty());
    Event {
        description: Some(match filled(&event.description) {
            Some(text) => format!("{}\n\n{lines}", text.trim()),
            None => lines.to_string(),
        }),
        location: Some(filled(&event.location).unwrap_or_else(|| link.to_string())),
        ..event
    }
}

/// `event` without the lines and the link of its meeting.
fn unlinked(event: Event, link: &str) -> Event {
    if !carries(&event, link) {
        return event;
    }
    let text = event.description.as_deref();
    let text = text.map(|text| without_meeting_block(text, link));
    Event {
        description: text.filter(|text| !text.is_empty()),
        location: event.location.clone().filter(|_| !is_place(&event, link)),
        ..event
    }
}

/// What names an event: ids are unique within a calendar only.
fn place(event: &Event) -> (&str, &str) {
    (&event.calendar_id, &event.id)
}

/// Whether the event names the link, as its place or in its text.
pub(crate) fn carries(event: &Event, link: &str) -> bool {
    let text = event.description.as_deref().unwrap_or_default();
    is_place(event, link) || text.contains(link)
}

fn is_place(event: &Event, link: &str) -> bool {
    event.location.as_deref().map(str::trim) == Some(link)
}

/// The conference whose link the event carries.
fn conference_of(event: &Event) -> Option<ConferenceLink> {
    detect_conference(&ConferenceSources {
        location: event.location.as_deref(),
        description: event.description.as_deref(),
        ..Default::default()
    })
}

fn unread(err: MeetingsError) -> Error {
    Error::Internal(err.to_string())
}

fn gone() -> Error {
    Error::NotFound("the event no longer exists".into())
}
