//! Meetings Aperio itself created, and the events they belong to.
//!
//! Joining works for any meeting, from any tool, because the join URL travels
//! in the event where every calendar client can read it (`cal_core`'s
//! conference detection does the reading). *Owning* one is different: to look a
//! meeting up or delete it, the provider wants its own id, and a join URL does
//! not carry one — Webex's link has an `MTID` and nothing else.
//!
//! So this module keeps the one fact that cannot be recovered from the event:
//! which provider-side meeting Aperio minted for which event, and through which
//! account. It is host-local (see migration 0034 for why), and it is what lets
//! a meeting be removed again, by itself or with its event
//! ([`crate::event_meetings`]).
//!
//! Nothing here knows a provider. The account id routes to whatever
//! videoconference adapter is registered for it, and the meeting id is opaque.

use cal_core::booked_meeting::{BookedMeeting, MeetingRepeat};
use cal_core::operation::own_name;
use cal_core::{override_id, series_master_id, split_override_id, Event};
use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OptionalExtension, Row};

use crate::cache::{event_key, series_of, CacheStore};
use crate::calendar_facts::tells_guests;
use crate::db::{DbResult, SharedConn};
use crate::meeting_plan::by_its_rule;
use crate::operations::links::id_by_now;
use crate::registry::AdapterRegistry;

/// How a meeting came to its event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// Aperio made it for the event.
    Made,
    /// It is the account's own room. Any event may use it, and it stays for good.
    Room,
    /// It stood at the service already, and the event carried its link.
    Adopted,
}

impl Origin {
    const ALL: [Self; 3] = [Self::Made, Self::Room, Self::Adopted];

    const fn word(self) -> &'static str {
        match self {
            Self::Made => "made",
            Self::Room => "room",
            Self::Adopted => "adopted",
        }
    }

    fn read(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|origin| origin.word() == word)
    }
}

/// The meeting Aperio created for an event.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct EventMeeting {
    /// That of a series names the meeting of all its dates, which repeats as it does; that of
    /// one date the one of its own, which the series' leaves out.
    pub event_id: String,
    /// The videoconference account that minted it. Routes the later lookup or
    /// delete back to the same adapter.
    pub account_id: String,
    /// Provider-side id. Opaque here.
    pub meeting_id: String,
    /// What the user actually clicks. Kept alongside so the UI can show the
    /// binding without a network call.
    pub join_url: String,
    /// The title the appointment had when the read path last saw it, the start
    /// it had, and the calendar it lives in — the SIGNATURE that lets the row
    /// find its event again after the provider remints the id (migration
    /// 0045). Written with the binding ([`MeetingsRepo::bind_to`]) and again
    /// whenever the event is read; see [`cal_core::event_anchor`].
    #[serde(skip)]
    pub title: String,
    #[serde(skip)]
    pub starts_at: String,
    #[serde(skip)]
    pub calendar_id: String,
    /// `None` where nobody wrote it down (before migration 0068).
    #[serde(skip)]
    pub origin: Option<Origin>,
}

impl EventMeeting {
    const COLUMNS: &'static str = "event_id, account_id, meeting_id, join_url, title, starts_at,
                                   calendar_id, origin";

    fn of_row(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            event_id: row.get(0)?,
            account_id: row.get(1)?,
            meeting_id: row.get(2)?,
            join_url: row.get(3)?,
            title: row.get(4)?,
            starts_at: row.get(5)?,
            calendar_id: row.get(6)?,
            origin: row
                .get::<_, Option<String>>(7)?
                .and_then(|word| Origin::read(&word)),
        })
    }
}

/// The meeting `id` of `account`, as its service was told of it; where nobody wrote that
/// down, as its event is now, and with no end.
pub(crate) fn booked(c: &Connection, account: &str, id: &str) -> DbResult<Option<BookedMeeting>> {
    let mut stmt = c.prepare_cached(
        "SELECT COALESCE(said_title, title), COALESCE(said_start, starts_at), said_end,
                said_rule, said_zone, said_apart
           FROM event_meetings WHERE account_id = ?1 AND meeting_id = ?2
          ORDER BY origin IS 'made' DESC LIMIT 1",
    )?;
    let time = |at: String| DateTime::parse_from_rfc3339(&at).ok();
    let row = stmt.query_row([account, id], |row| {
        let rule: Option<String> = row.get(3)?;
        let repeat = rule.zip(row.get(4)?);
        let apart: Option<String> = row.get(5)?;
        Ok(BookedMeeting {
            id: id.to_owned(),
            title: row.get(0)?,
            start: time(row.get(1)?).map(|start| start.to_utc()),
            end: row
                .get::<_, Option<String>>(2)?
                .and_then(time)
                .map(|end| end.to_utc()),
            repeat: repeat.map(|(rrule, timezone)| MeetingRepeat { rrule, timezone }),
            apart: apart
                .and_then(|apart| serde_json::from_str(&apart).ok())
                .unwrap_or_default(),
        })
    });
    Ok(row.optional()?)
}

/// The service of `meeting`, one of `account`, has it like that now.
pub(crate) fn said(c: &Connection, account: &str, meeting: &BookedMeeting) -> DbResult<()> {
    let of_meeting = "account_id = ? AND meeting_id = ?";
    write_said(c, (of_meeting, [account, &meeting.id]), meeting)?;
    Ok(())
}

/// Write down `bound`, over what the event had before: nothing that was noted of that
/// meeting stays.
fn write_binding(c: &Connection, bound: &EventMeeting) -> rusqlite::Result<()> {
    c.execute(
        "INSERT INTO event_meetings (event_id, account_id, meeting_id, join_url, title,
                                     starts_at, calendar_id, created_at, origin)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT(event_id) DO UPDATE SET
            account_id  = excluded.account_id,
            meeting_id  = excluded.meeting_id,
            join_url    = excluded.join_url,
            title       = excluded.title,
            starts_at   = excluded.starts_at,
            calendar_id = excluded.calendar_id,
            created_at  = excluded.created_at,
            origin      = excluded.origin,
            goes        = NULL,
            said_title  = NULL,
            said_start  = NULL,
            said_end    = NULL,
            said_rule   = NULL,
            said_zone   = NULL,
            said_apart  = NULL,
            came        = NULL",
        params![
            bound.event_id,
            bound.account_id,
            bound.meeting_id,
            bound.join_url,
            bound.title,
            bound.starts_at,
            bound.calendar_id,
            Utc::now().to_rfc3339(),
            bound.origin.map(Origin::word),
        ],
    )?;
    Ok(())
}

/// Write down for the bindings `of` that the service has `meeting` like that.
fn write_said(
    c: &Connection,
    (of, named): (&str, [&str; 2]),
    meeting: &BookedMeeting,
) -> rusqlite::Result<()> {
    let time = |at: Option<DateTime<Utc>>| at.map(|at| at.to_rfc3339());
    let repeat = meeting.repeat.as_ref();
    let apart = Some(&meeting.apart).filter(|apart| !apart.is_empty());
    let apart = apart.map(serde_json::to_string).transpose();
    c.execute(
        &format!(
            "UPDATE event_meetings SET said_title = ?, said_start = ?, said_end = ?,
                    said_rule = ?, said_zone = ?, said_apart = ?
              WHERE {of}"
        ),
        params![
            meeting.title,
            time(meeting.start),
            time(meeting.end),
            repeat.map(|repeat| &repeat.rrule),
            repeat.map(|repeat| &repeat.timezone),
            apart.map_err(|err| rusqlite::Error::ToSqlConversionFailure(err.into()))?,
            named[0],
            named[1]
        ],
    )?;
    Ok(())
}

/// The account and the id of the meeting that takes the title and the time of the event
/// `place` names (its calendar and its id). One that was made for the event does, and any
/// other that is no second event's: nobody could say which of them it is to follow. The
/// room of an account follows nobody.
pub(crate) fn follows(c: &Connection, place: (&str, &str)) -> DbResult<Option<(String, String)>> {
    let Some(bound) = bound_to(c, place)? else {
        return Ok(None);
    };
    let is_one_events = "SELECT COUNT(*) = 1 FROM event_meetings
                          WHERE account_id = ?1 AND meeting_id = ?2";
    let meeting = [&bound.account_id, &bound.meeting_id];
    let follows = match bound.origin {
        Some(Origin::Made) => true,
        Some(Origin::Room) => false,
        Some(Origin::Adopted) | None => c.query_row(is_one_events, meeting, |row| row.get(0))?,
    };
    Ok(follows.then_some((bound.account_id, bound.meeting_id)))
}

/// The meeting `id` of `account` is gone, for every event it was written down for.
pub(crate) fn unbooked(c: &Connection, account: &str, id: &str) -> DbResult<()> {
    c.execute(
        "DELETE FROM event_meetings WHERE account_id = ?1 AND meeting_id = ?2",
        [account, id],
    )?;
    Ok(())
}

/// The event `event_id` of `calendar_id` is gone. Its meeting where that goes too
/// ([`MeetingsRepo::goes_along`]), which is asked for once: its account, itself, and
/// whether its service tells the guests.
pub(crate) fn takes_along(
    c: &Connection,
    (calendar_id, event_id): (&str, &str),
) -> DbResult<Option<(String, BookedMeeting, bool)>> {
    let place = (calendar_id, event_id);
    let Some((bound, tells)) = bound_to(c, place)?.zip(goes_too(c, place)?) else {
        return Ok(None);
    };
    set_goes(c, &bound, None)?;
    let booked = booked(c, &bound.account_id, &bound.meeting_id)?;
    Ok(booked.map(|meeting| (bound.account_id, meeting, tells)))
}

/// Whether the meeting of the event at `place` goes with that
/// ([`MeetingsRepo::goes_along`]), its service telling the guests or not; `None` where it
/// stays.
fn goes_too(c: &Connection, place: (&str, &str)) -> DbResult<Option<bool>> {
    let Some(bound) = bound_to(c, place)? else {
        return Ok(None);
    };
    let goes = "SELECT goes FROM event_meetings WHERE event_id = ?1";
    Ok(c.query_row(goes, [&bound.event_id], |row| row.get(0))?)
}

/// The meeting of the event `event_id` of `calendar_id` stays, whatever becomes of that
/// ([`MeetingsRepo::goes_along`]), and with that of a series those of its dates.
pub(crate) fn stays(c: &Connection, place: (&str, &str)) -> DbResult<()> {
    let own = bound_to(c, place)?;
    for bound in own.into_iter().chain(bound_dates(c, place)?) {
        set_goes(c, &bound, None)?;
    }
    Ok(())
}

/// The event Aperio named `name` itself stands at its provider now. Its meeting is to take
/// what became of it while it waited ([`came`]).
pub(crate) fn comes(c: &Connection, name: &str) -> DbResult<()> {
    c.execute(
        "UPDATE event_meetings SET came = 1 WHERE event_id = ?1",
        [name],
    )?;
    Ok(())
}

/// The series `event_id` of `calendar_id` was saved, and which of its dates are different
/// now is only known once its calendar is read again. Its meeting takes them then ([`came`]).
pub(crate) fn comes_again(c: &Connection, place: (&str, &str)) -> DbResult<()> {
    let bound = bound_to(c, place)?;
    bound.map_or(Ok(()), |bound| comes(c, &bound.event_id))
}

/// The event at `from`, which took the meeting of the one at `to` along, is not to come after
/// all: the meeting is that one's again, and stays there. It is described anew, and the meeting
/// of its series, if it is a date, leaves it out as before. Those of its own dates go back too.
pub(crate) fn goes_back(c: &Connection, from: (&str, &str), to: (&str, &str)) -> DbResult<()> {
    dates_go(c, from, to, None)?;
    let Some(bound) = bound_to(c, from)? else {
        return Ok(());
    };
    c.execute(
        "UPDATE OR IGNORE event_meetings
            SET event_id = ?1, calendar_id = ?2, came = 1, goes = NULL
          WHERE event_id = ?3",
        [to.1, to.0, &bound.event_id],
    )?;
    // Unless that has the meeting already: it was found there by its link.
    c.execute(
        "DELETE FROM event_meetings
          WHERE event_id = ?1
            AND (account_id, meeting_id) IN
                (SELECT account_id, meeting_id FROM event_meetings WHERE event_id = ?2)",
        [&bound.event_id, to.1],
    )?;
    comes_again(c, (to.0, series_master_id(to.1)))
}

/// The events whose meetings did not take yet all that became of them ([`seen`]): new
/// ones that stand now, series whose dates were not read since, and those that took over the
/// meeting of another one ([`crate::meeting_successors`]). Each with its calendar, the dates
/// of a series before that: it is told which of them have meetings of their own.
pub(crate) fn came(c: &Connection) -> DbResult<Vec<(String, String)>> {
    let mut stmt = c.prepare_cached(
        "SELECT calendar_id, event_id FROM event_meetings
          WHERE came IS NOT NULL AND event_id NOT GLOB ?1
          ORDER BY instr(event_id, '::rid::') = 0",
    )?;
    let found = stmt.query_map([own_name("*")], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(found.collect::<Result<_, _>>()?)
}

/// The meeting of the event `id` took what became of that, `is_all` there is to take. It is
/// written down as `event` is now: one that took over the meeting was not described yet, and
/// its id may have changed since ([`heal_event_meeting_anchors`] finds none without a title).
pub(crate) fn seen(c: &Connection, id: &str, event: &Event, is_all: bool) -> DbResult<()> {
    if is_all {
        settled(c, id)?;
    }
    c.execute(
        "UPDATE OR IGNORE event_meetings SET event_id = ?, title = ?, starts_at = ?
          WHERE event_id = ? AND title = ''",
        params![event.id, event.title, event.start.to_rfc3339(), id],
    )?;
    Ok(())
}

/// There is nothing more for the meeting of the event `id` to take.
pub(crate) fn settled(c: &Connection, id: &str) -> DbResult<()> {
    c.execute(
        "UPDATE event_meetings SET came = NULL WHERE event_id = ?1",
        [id],
    )?;
    Ok(())
}

fn set_goes(c: &Connection, bound: &EventMeeting, tells: Option<bool>) -> DbResult<()> {
    c.execute(
        "UPDATE event_meetings SET goes = ? WHERE event_id = ?",
        params![tells, bound.event_id],
    )?;
    Ok(())
}

/// What is written down for the event `event_id` of `calendar_id`, whichever version of
/// itself its id names (Exchange). One id may name an event in two calendars: Google's
/// organizer and guest have the same.
pub(crate) fn bound_to(
    c: &Connection,
    (calendar_id, event_id): (&str, &str),
) -> DbResult<Option<EventMeeting>> {
    let key = event_key(&id_by_now(c, event_id));
    let sql = format!("SELECT {} FROM event_meetings", EventMeeting::COLUMNS);
    let mut stmt = c.prepare_cached(&sql)?;
    let rows = stmt.query_map([], EventMeeting::of_row)?;
    for row in rows {
        let row = row?;
        let lies_there = row.calendar_id.is_empty() || row.calendar_id == calendar_id;
        if lies_there && event_key(&row.event_id) == key {
            return Ok(Some(row));
        }
    }
    Ok(None)
}

/// What is written down for dates of the series `series_id` of `calendar_id`: the meetings of
/// their own.
pub(crate) fn bound_dates(
    c: &Connection,
    (calendar_id, series_id): (&str, &str),
) -> DbResult<Vec<EventMeeting>> {
    let by_now = id_by_now(c, series_id);
    Ok(dates_in(c, calendar_id, &event_key(&by_now))?)
}

fn dates_in(c: &Connection, calendar_id: &str, key: &str) -> rusqlite::Result<Vec<EventMeeting>> {
    let sql = format!("SELECT {} FROM event_meetings", EventMeeting::COLUMNS);
    let mut stmt = c.prepare_cached(&sql)?;
    let rows = stmt.query_map([], EventMeeting::of_row)?;
    let mut rows = rows.collect::<Result<Vec<_>, _>>()?;
    rows.retain(|row| row.calendar_id == calendar_id && series_of(&row.event_id) == Some(key));
    Ok(rows)
}

/// The dates of the series at `from` that have meetings of their own are dates of the one at
/// `to` now: those from `since` on, where it was split there.
pub(crate) fn dates_go(
    c: &Connection,
    from: (&str, &str),
    to: (&str, &str),
    since: Option<DateTime<Utc>>,
) -> rusqlite::Result<()> {
    if from == to {
        return Ok(());
    }
    for bound in dates_in(c, from.0, &event_key(from.1))? {
        let Ok(Some((_, slot))) = split_override_id(&bound.event_id) else {
            continue;
        };
        if since.is_some_and(|since| slot < since) {
            continue;
        }
        c.execute(
            "UPDATE OR IGNORE event_meetings
                SET event_id = ?1, calendar_id = ?2,
                    title = CASE WHEN ?3 THEN '' ELSE title END,
                    starts_at = CASE WHEN ?3 THEN '' ELSE starts_at END
              WHERE event_id = ?4",
            params![
                override_id(to.1, slot),
                to.0,
                from.0 != to.0,
                bound.event_id
            ],
        )?;
    }
    Ok(())
}

/// The series at `place` was saved. Which of its dates stand, and when, is known once its
/// calendar is read again.
pub(crate) fn dates_come(c: &Connection, place: (&str, &str)) -> DbResult<()> {
    for bound in bound_dates(c, place)? {
        comes(c, &bound.event_id)?;
    }
    Ok(())
}

/// The bare email addresses in an event's attendee list.
///
/// Aperio's attendees are display strings — `"Alice Smith <alice@example.test>"`
/// from the contact picker, and the same shape read back from Google, Graph,
/// EWS and CalDAV. A meeting provider wants an address and nothing else, so the
/// split has to happen before the list leaves the host: handing Webex the whole
/// display string puts `"Alice Smith <alice@example.test>"` in a field the API
/// validates as an address, and the meeting is refused outright.
///
/// Uses the same [`cal_core::attendee::parse`] every calendar adapter uses, so
/// there is one parser rather than five. Entries that yield no address at all —
/// a contact with only a name — are dropped: an address is what the provider
/// can act on, and a name in an address field reaches nobody.
pub fn attendee_addresses(attendees: &[String]) -> Vec<String> {
    attendees
        .iter()
        .map(|entry| cal_core::attendee::parse(entry).1)
        .map(|address| address.trim().to_string())
        .filter(|address| address.contains('@'))
        .collect()
}

/// Whom a meeting provider may invite to a meeting attached to `event`: its
/// invitees as addresses ([`attendee_addresses`]), never the organizer, whom
/// a cached row may still list (decision 67a). Nobody at all for an event
/// someone else organizes: only the organizer tells the guests anything
/// (decision 70a), and the provider mails whomever it holds, on attach and
/// again on removal.
pub fn meeting_guests(event: &cal_core::Event) -> Vec<String> {
    if event.organized_elsewhere {
        return Vec::new();
    }
    attendee_addresses(&cal_core::attendee::without_organizer(
        &event.attendees,
        event.organizer.as_deref(),
    ))
}

/// Whether the videoconference provider should email the people invited to a
/// NEW meeting. Takes the bare addresses from [`attendee_addresses`].
///
/// Only when nothing else will. A calendar that can invite server-side is the
/// channel that should carry the invitation — it is the one whose replies come
/// back as RSVPs, and a provider mail alongside it delivers a SECOND iCalendar
/// attachment, which lands as a duplicate entry in every attendee's calendar.
///
/// When the calendar cannot invite — a local calendar, a subscribed feed, a
/// CalDAV server without RFC 6638 — the provider's mail is the only invitation
/// that exists, and suppressing it means nobody is told at all. That was the
/// state before this: the flag was an account checkbox, defaulted off for the
/// duplicate risk, and so the case where it was the ONLY channel was off too.
///
/// Nobody to notify means no mail, whatever the calendar can do. The caller
/// owes the complement: when this answers `false` because the calendar tells
/// them, the calendar write has to actually carry the invitation
/// (`Event::send_invitations`), or the two channels agree on silence and the
/// join link reaches nobody at all.
pub fn should_provider_notify(addresses: &[String], calendar_tells: bool) -> bool {
    !addresses.is_empty() && !calendar_tells
}

/// Whether the service of the meeting `event` has is to tell the guests what became of
/// that: only where no calendar can. One that can was asked to, or was not on purpose.
pub(crate) fn service_tells(
    registry: &AdapterRegistry,
    cache: &CacheStore,
    event: &cal_core::Event,
) -> bool {
    should_provider_notify(&meeting_guests(event), tells_guests(registry, cache, event))
}

/// The lines of the block Aperio writes into an event, with every label already
/// resolved into `lang`.
///
/// The adapter names each line and supplies the value; the plugin's own
/// catalogue supplies the words; this turns the pair into what
/// [`cal_core::conferencing::meeting_block`] renders. Nothing here knows a
/// provider — it knows that a meeting has labelled facts and that somebody has
/// to pick the language before they are frozen into somebody else's calendar.
///
/// `join_url` is the safety net: an adapter is *supposed* to list the link
/// first, and one that forgets would otherwise produce a block with no way in.
/// If no line carries it, it is prepended under a plain English label — worse
/// than the adapter doing it properly, far better than an invitation nobody can
/// accept.
pub fn block_lines(
    details: &[vc_core::JoinDetail],
    join_url: &str,
    catalogue: Option<&plugin_core::StringCatalogue>,
    lang: &str,
) -> Vec<(String, String)> {
    let mut lines: Vec<(String, String)> = details
        .iter()
        .filter(|detail| !detail.value.trim().is_empty())
        .map(|detail| {
            let label = plugin_core::resolve_label(
                catalogue,
                detail.label_key.as_deref(),
                &detail.label,
                lang,
            );
            (label.to_string(), detail.value.trim().to_string())
        })
        .collect();
    if !lines.iter().any(|(_, value)| value == join_url.trim()) {
        lines.insert(
            0,
            ("Join the meeting".to_string(), join_url.trim().to_string()),
        );
    }
    lines
}

#[derive(Debug, thiserror::Error)]
pub enum MeetingsError {
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
}

/// Read/write access to the event↔meeting bindings.
pub struct MeetingsRepo<'a> {
    db: &'a SharedConn,
}

impl<'a> MeetingsRepo<'a> {
    pub fn new(db: &'a SharedConn) -> Self {
        Self { db }
    }

    /// Write down that `meeting_id` of `account_id` is the meeting of `event`, described as
    /// that stands: it is found again even where its provider gives it another id before any
    /// view has shown it. `origin`: how the meeting came to it. From here on its service is
    /// told what of the title and the time becomes different, and which dates of a series are.
    ///
    /// An upsert: a second meeting for an event replaces the binding. The caller deletes the
    /// previous meeting first if it wants to — dropping the row on its own would orphan the
    /// old meeting, which is exactly the failure this table exists to prevent.
    pub fn bind_to(
        &self,
        event: &cal_core::Event,
        (account_id, meeting_id): (&str, &str),
        join_url: &str,
        origin: Origin,
    ) -> Result<EventMeeting, MeetingsError> {
        let conn = self.db.lock().expect("db mutex poisoned");
        let bound = EventMeeting {
            event_id: id_by_now(&conn, &event.id).to_string(),
            account_id: account_id.to_string(),
            meeting_id: meeting_id.to_string(),
            join_url: join_url.to_string(),
            title: event.title.clone(),
            starts_at: event.start.to_rfc3339(),
            calendar_id: event.calendar_id.clone(),
            origin: Some(origin),
        };
        write_binding(&conn, &bound)?;
        let of_event = (
            "event_id = ? AND meeting_id = ?",
            [&*bound.event_id, meeting_id],
        );
        write_said(&conn, of_event, &by_its_rule(meeting_id, event))?;
        Ok(bound)
    }

    /// The binding of an event this device knows no more of than its id, as those made
    /// before migration 0045 are.
    #[cfg(test)]
    pub fn bind(
        &self,
        event_id: &str,
        account_id: &str,
        meeting_id: &str,
        join_url: &str,
    ) -> Result<EventMeeting, MeetingsError> {
        let conn = self.db.lock().expect("db mutex poisoned");
        let bound = EventMeeting {
            event_id: id_by_now(&conn, event_id).to_string(),
            account_id: account_id.to_string(),
            meeting_id: meeting_id.to_string(),
            join_url: join_url.to_string(),
            title: String::new(),
            starts_at: String::new(),
            calendar_id: String::new(),
            origin: None,
        };
        write_binding(&conn, &bound)?;
        Ok(bound)
    }

    /// The meeting of the event at `place` (its calendar and its id) goes once the event is
    /// gone, its service telling the guests or not.
    pub fn goes_along(&self, place: (&str, &str), tells: bool) -> DbResult<()> {
        let conn = self.db.lock().expect("db mutex poisoned");
        let bound = bound_to(&conn, place)?;
        bound.map_or(Ok(()), |bound| set_goes(&conn, &bound, Some(tells)))
    }

    /// Neither the meeting of the event at `place` goes with that, nor one of its dates'.
    pub fn stays(&self, place: (&str, &str)) -> DbResult<()> {
        stays(&self.db.lock().expect("db mutex poisoned"), place)
    }

    /// The meeting bound to `event_id`, if Aperio created one.
    pub fn get(&self, event_id: &str) -> Result<Option<EventMeeting>, MeetingsError> {
        let conn = self.db.lock().expect("db mutex poisoned");
        let mut stmt = conn.prepare(&format!(
            "SELECT {} FROM event_meetings WHERE event_id = ?",
            EventMeeting::COLUMNS
        ))?;
        let row = stmt
            .query_row(params![id_by_now(&conn, event_id)], EventMeeting::of_row)
            .optional()?;
        Ok(row)
    }

    /// The meeting bound to this event — or to any COPY of it, with the
    /// calendar the event it is bound to lies in. A binding that does not know
    /// its calendar yet is given the one its event was found by.
    ///
    /// A meeting hangs on exactly one event, and which one is a coincidence of
    /// the moment it was attached. Before groups that was simply how it was:
    /// open the private copy and the Join button was missing, because the link
    /// had been made from the work copy. A group says those are one
    /// appointment, so its meeting is the appointment's, and it is reachable
    /// from whichever copy the user happens to be looking at.
    ///
    /// The binding still LIVES on one event. Moving the row to the group would
    /// mean a second table and a migration for something the lookup can answer
    /// — and it would have to decide what happens to the meeting when the
    /// group is dissolved, which nobody has asked for yet.
    ///
    /// Members are tried in the group's own order, so the answer is the same
    /// on every device. A group lookup that fails is treated as "not grouped":
    /// this is a read on the way to a Join button, and degrading to the plain
    /// binding is exactly what the app did before.
    pub fn get_including_copies(
        &self,
        calendar_id: &str,
        event_id: &str,
    ) -> Result<Option<EventMeeting>, MeetingsError> {
        let bound_in = |calendar: &str, event: &str| -> Result<_, MeetingsError> {
            let mut found = self.get(event)?;
            // One id may name an event in two calendars: Google's organizer and
            // guest have the same.
            if let Some(meeting) = found.as_mut().filter(|own| own.calendar_id.is_empty()) {
                meeting.calendar_id = calendar.to_string();
            }
            Ok(found)
        };
        if let Some(own) = bound_in(calendar_id, event_id)? {
            return Ok(Some(own));
        }
        let groups = crate::event_groups::EventGroupsRepo::new(self.db);
        let found = groups
            .groups_for_events(&[(calendar_id.to_string(), event_id.to_string())])
            .unwrap_or_default();
        for group in found {
            for member in &group.members {
                if member.event_id == event_id {
                    continue;
                }
                if let Some(meeting) = bound_in(&member.calendar_id, &member.event_id)? {
                    return Ok(Some(meeting));
                }
            }
        }
        Ok(None)
    }

    /// Every binding. Small by nature — one row per event Aperio made a
    /// meeting for — and the anchor repair needs them all at once.
    pub fn list(&self) -> Result<Vec<EventMeeting>, MeetingsError> {
        let conn = self.db.lock().expect("db mutex poisoned");
        let mut stmt = conn.prepare(&format!(
            "SELECT {} FROM event_meetings",
            EventMeeting::COLUMNS
        ))?;
        let rows = stmt.query_map([], EventMeeting::of_row)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// Write down what the event looks like NOW, so the binding can be found
    /// again once the provider remints its id.
    ///
    /// `created_at` deliberately does not move: this describes the event, it
    /// does not change when the meeting was made.
    pub fn refresh_signature(
        &self,
        event_id: &str,
        calendar_id: &str,
        title: &str,
        starts_at: &str,
    ) -> Result<(), MeetingsError> {
        let conn = self.db.lock().expect("db mutex poisoned");
        conn.execute(
            "UPDATE event_meetings
                SET calendar_id = ?, title = ?, starts_at = ?
              WHERE event_id = ?",
            params![calendar_id, title, starts_at, event_id],
        )?;
        Ok(())
    }

    /// Point a binding at the id its event carries now.
    ///
    /// Only the clean case is repaired: a row already sitting on the new id is
    /// the meeting made for the appointment that is actually there, and the
    /// caller's evidence — "this id was not in this fetch of this calendar" —
    /// is not proof the other event is gone. Nothing is deleted on that: a
    /// binding is the ONLY record of a meeting Aperio created, so dropping the
    /// wrong one strands that meeting on the provider for good.
    pub fn heal(&self, old_event_id: &str, new_event_id: &str) -> Result<bool, MeetingsError> {
        if old_event_id == new_event_id {
            return Ok(false);
        }
        let conn = self.db.lock().expect("db mutex poisoned");
        let exists = |id: &str| -> Result<bool, rusqlite::Error> {
            conn.prepare("SELECT 1 FROM event_meetings WHERE event_id = ?")?
                .exists(params![id])
        };
        if !exists(old_event_id)? || exists(new_event_id)? {
            return Ok(false);
        }
        let changed = conn.execute(
            "UPDATE event_meetings SET event_id = ? WHERE event_id = ?",
            params![new_event_id, old_event_id],
        )?;
        Ok(changed > 0)
    }

    /// The event lies under `to` now (calendar and id), and so does its meeting. In
    /// another calendar it is described anew once it is seen there: by its old
    /// description it would be taken for its look-alike in the calendar it left.
    pub fn moved(&self, from: (&str, &str), to: (&str, &str)) -> Result<(), MeetingsError> {
        let goes = from.1 == to.1 || self.heal(from.1, to.1)?;
        match goes && from.0 != to.0 {
            true => self.refresh_signature(to.1, to.0, "", ""),
            false => Ok(()),
        }
    }

    /// The dates of the series at `from` that have meetings of their own are dates of the one
    /// at `to` now, and so are these ([`Self::moved`]).
    pub fn dates_moved(&self, from: (&str, &str), to: (&str, &str)) -> Result<(), MeetingsError> {
        let conn = self.db.lock().expect("db mutex poisoned");
        Ok(dates_go(&conn, from, to, None)?)
    }

    /// Forget the binding. Returns what was there.
    pub fn unbind(&self, event_id: &str) -> Result<Option<EventMeeting>, MeetingsError> {
        let existing = self.get(event_id)?;
        if let Some(meeting) = &existing {
            let conn = self.db.lock().expect("db mutex poisoned");
            conn.execute(
                "DELETE FROM event_meetings WHERE event_id = ?",
                params![meeting.event_id],
            )?;
        }
        Ok(existing)
    }
}

/// Keep the meeting bindings of one calendar's events anchored, while the
/// events that prove it are in hand.
///
/// A binding names its event by the provider's id, and ids change underneath
/// us. What to repair — and, mostly, what to leave alone — is decided by
/// [`cal_core::event_anchor::plan_repairs`], which every table of this kind
/// shares; this only applies the answer.
///
/// Losing a binding is quieter than losing a colour or a reminder: the meeting
/// is no longer offered for removal, so it stays on the provider with nothing
/// left pointing at it.
/// That is the failure migration 0034 exists to prevent, which is why these
/// rows are anchored too.
pub fn heal_event_meeting_anchors(
    repo: &MeetingsRepo<'_>,
    calendar_id: &str,
    events: &[cal_core::Event],
    range: (DateTime<Utc>, DateTime<Utc>),
) {
    let Ok(rows) = repo.list() else {
        return;
    };
    let anchored: Vec<cal_core::event_anchor::Anchored> = rows
        .iter()
        .map(|row| cal_core::event_anchor::Anchored {
            event_id: row.event_id.clone(),
            calendar_id: row.calendar_id.clone(),
            title: row.title.clone(),
            starts_at: row.starts_at.clone(),
        })
        .collect();
    for repair in cal_core::event_anchor::plan_repairs_with(
        &anchored,
        calendar_id,
        events,
        range,
        &crate::cache::item_key,
    ) {
        let outcome = match repair {
            cal_core::event_anchor::Repair::Refresh {
                event_id,
                calendar_id,
                title,
                starts_at,
            } => repo.refresh_signature(&event_id, &calendar_id, &title, &starts_at),
            cal_core::event_anchor::Repair::Repoint { event_id, to } => {
                repo.heal(&event_id, &to).map(|_| ())
            }
        };
        if let Err(err) = outcome {
            tracing::warn!(
                ?err,
                "couldn't anchor a meeting binding; it stays where it is"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::DbHandle;

    fn fresh() -> (tempfile::TempDir, DbHandle) {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = DbHandle::open(dir.path().join("test.sqlite")).expect("open");
        (dir, db)
    }

    fn meeting_event(id: &str, title: &str, start: DateTime<Utc>) -> cal_core::Event {
        cal_core::Event {
            original_left_in: None,
            keep_attendees: false,
            keep_fields: Vec::new(),
            clear_attendees: false,
            clear_recurrence: false,
            clear_zone: false,
            clear_end_zone: false,
            zone_changed: false,
            end_zone_changed: false,
            pending: None,
            was: None,
            zones_read_only: false,
            organized_elsewhere: false,
            id: id.into(),
            calendar_id: "webex:cal".into(),
            title: title.into(),
            description: None,
            location: None,
            start,
            end: start + chrono::Duration::hours(1),
            all_day: false,
            recurrence: None,
            tzid: None,
            end_tzid: None,
            color_label: None,
            color_hex: None,
            reminders: Vec::new(),
            sound: None,
            attendees: Vec::new(),
            send_invitations: false,
            truncate_tail_overrides: false,
            accepts_exception_loss: false,
            occurrence_shift_minutes: None,
            deletions_not_restored: Vec::new(),
            deletions_left: Vec::new(),
            last_look_error: None,
            created_at: start,
            updated_at: start,
            etag: None,
            organizer: None,
            attendee_responses: Vec::new(),
            cancelled: false,
            scheduling_silenced: false,
            invites_by_file: false,
            ical_uid: None,
        }
    }

    /// The whole point: the provider reminted the id, and the binding follows —
    /// so the Join button keeps working and the meeting can still be taken
    /// down with its event instead of being stranded.
    #[test]
    fn a_meeting_binding_survives_a_reminted_id() {
        use chrono::TimeZone;
        let (_tmp, db) = fresh();
        let shared = db.shared();
        let repo = MeetingsRepo::new(&shared);
        let start = Utc.with_ymd_and_hms(2026, 6, 1, 9, 0, 0).unwrap();
        let window = (
            start - chrono::Duration::days(1),
            start + chrono::Duration::days(1),
        );
        repo.bind("old", "acc-1", "mtg-1", "https://example.test/j/1")
            .unwrap();

        // First render: the row learns what its event looks like. A binding
        // made before migration 0045 has no signature at all, and this is
        // where it gets one.
        heal_event_meeting_anchors(
            &repo,
            "webex:cal",
            &[meeting_event("old", "Weekly", start)],
            window,
        );
        let row = repo.get("old").unwrap().expect("still there");
        assert_eq!(row.title, "Weekly");
        assert_eq!(row.calendar_id, "webex:cal");

        // The id was reminted; the binding follows.
        heal_event_meeting_anchors(
            &repo,
            "webex:cal",
            &[meeting_event("new", " weekly ", start)],
            window,
        );
        assert!(repo.get("old").unwrap().is_none());
        let moved = repo.get("new").unwrap().expect("moved");
        assert_eq!(moved.meeting_id, "mtg-1");
        assert_eq!(moved.join_url, "https://example.test/j/1");
    }

    /// A binding is the only record of a meeting Aperio created, so a repair
    /// that collides destroys neither row — stranding the wrong meeting on the
    /// provider is not recoverable.
    #[test]
    fn a_colliding_meeting_repair_destroys_nothing() {
        let (_tmp, db) = fresh();
        let shared = db.shared();
        let repo = MeetingsRepo::new(&shared);
        repo.bind("old", "acc-1", "mtg-old", "https://example.test/j/old")
            .unwrap();
        repo.bind("new", "acc-1", "mtg-new", "https://example.test/j/new")
            .unwrap();
        assert!(!repo.heal("old", "new").unwrap());
        assert_eq!(repo.get("old").unwrap().unwrap().meeting_id, "mtg-old");
        assert_eq!(repo.get("new").unwrap().unwrap().meeting_id, "mtg-new");
    }

    /// The same appointment in another calendar is a different event, and its
    /// meeting is not this one's to take.
    #[test]
    fn a_meeting_binding_is_never_taken_from_another_calendar() {
        use chrono::TimeZone;
        let (_tmp, db) = fresh();
        let shared = db.shared();
        let repo = MeetingsRepo::new(&shared);
        let start = Utc.with_ymd_and_hms(2026, 6, 1, 9, 0, 0).unwrap();
        let window = (
            start - chrono::Duration::days(1),
            start + chrono::Duration::days(1),
        );
        repo.bind("work:evt", "acc-1", "mtg-1", "https://example.test/j/1")
            .unwrap();
        heal_event_meeting_anchors(
            &repo,
            "webex:cal",
            &[meeting_event("work:evt", "Jour fixe", start)],
            window,
        );

        // Rendering a DIFFERENT calendar that holds its own copy.
        let mut copy = meeting_event("private:evt", "Jour fixe", start);
        copy.calendar_id = "private:cal".into();
        heal_event_meeting_anchors(&repo, "private:cal", &[copy], window);
        assert!(
            repo.get("work:evt").unwrap().is_some(),
            "the binding stayed put"
        );
        assert!(repo.get("private:evt").unwrap().is_none());
    }

    #[test]
    fn a_binding_round_trips() {
        let (_tmp, db) = fresh();
        let shared = db.shared();
        let repo = MeetingsRepo::new(&shared);
        assert_eq!(repo.get("ev-1").unwrap(), None);

        let bound = repo
            .bind(
                "ev-1",
                "acc-1",
                "m-123",
                "https://example.webex.com/j.php?MTID=m1",
            )
            .unwrap();
        let read = repo.get("ev-1").unwrap().expect("bound");
        assert_eq!(read, bound);
        assert_eq!(read.meeting_id, "m-123");
    }

    /// The wish belongs to one deletion of one event: it is asked for once, and a meeting
    /// bound afresh knows nothing of it.
    #[test]
    fn a_meeting_goes_along_once() {
        let (_tmp, db) = fresh();
        let shared = db.shared();
        let repo = MeetingsRepo::new(&shared);
        let start = "2026-08-03T08:00:00Z".parse().unwrap();
        let event = cal_core::Event {
            calendar_id: "cal-a".into(),
            ..meeting_event("S:ev-1|a", "Standup", start)
        };
        let bind = || repo.bind_to(&event, ("webex", "m-9"), "link", Origin::Made);
        let goes = |place: (&str, &str)| db.with_conn(|c| takes_along(c, place)).unwrap();
        let here = ("cal-a", "S:ev-1|b");

        bind().unwrap();
        assert_eq!(goes(here), None);
        for tells in [true, false] {
            repo.goes_along(here, tells).unwrap();
            // Another event may have the same id elsewhere.
            assert_eq!(goes(("cal-b", "S:ev-1|b")), None);
            let meeting = BookedMeeting {
                id: "m-9".into(),
                title: "Standup".into(),
                start: Some(start),
                end: Some(event.end),
                ..Default::default()
            };
            assert_eq!(goes(here), Some(("webex".into(), meeting, tells)));
            assert_eq!(goes(here), None);
        }
        repo.goes_along(here, true).unwrap();
        repo.stays(here).unwrap();
        assert_eq!(goes(here), None);
        repo.goes_along(here, true).unwrap();
        bind().unwrap();
        assert_eq!(goes(here), None);
        assert!(repo.get("S:ev-1|a").unwrap().is_some());

        db.with_conn(|c| unbooked(c, "other", "m-9")).unwrap();
        assert!(repo.get("S:ev-1|a").unwrap().is_some());
        db.with_conn(|c| unbooked(c, "webex", "m-9")).unwrap();
        assert!(repo.get("S:ev-1|a").unwrap().is_none());
    }

    /// A date whose event does not come has its meeting again: it is described as the date is
    /// now, also where the series has no meeting, and the wish for that event is not one for it.
    #[test]
    fn a_meeting_that_goes_back_stays_and_is_described_anew() {
        let (_tmp, db) = fresh();
        let shared = db.shared();
        let repo = MeetingsRepo::new(&shared);
        let name = cal_core::operation::own_name("n-1");
        let event = cal_core::Event {
            calendar_id: "cal-b".into(),
            ..meeting_event(&name, "Standup", "2026-08-03T08:00:00Z".parse().unwrap())
        };
        repo.bind_to(&event, ("webex", "m-9"), "link", Origin::Made)
            .unwrap();
        repo.goes_along(("cal-b", &name), true).unwrap();
        let date = ("cal-a", "ev-1::rid::2026-08-03T08:00:00Z");
        db.with_conn(|c| goes_back(c, ("cal-b", &name), date))
            .unwrap();
        assert_eq!(
            db.with_conn(came).unwrap(),
            [(date.0.into(), date.1.into())]
        );
        assert_eq!(db.with_conn(|c| takes_along(c, date)).unwrap(), None);
        assert!(repo.get(date.1).unwrap().is_some());
        assert!(repo.get(&name).unwrap().is_none());
    }

    #[test]
    fn binding_again_replaces_rather_than_duplicating() {
        // One event, one meeting. A second create for the same event means the
        // first was replaced — the caller is expected to have deleted it, and
        // keeping both rows would only hide that it did not.
        let (_tmp, db) = fresh();
        let shared = db.shared();
        let repo = MeetingsRepo::new(&shared);
        repo.bind("ev-1", "acc-1", "m-1", "https://a.test/1")
            .unwrap();
        repo.bind("ev-1", "acc-2", "m-2", "https://a.test/2")
            .unwrap();
        let read = repo.get("ev-1").unwrap().unwrap();
        assert_eq!(read.meeting_id, "m-2");
        assert_eq!(read.account_id, "acc-2");
    }

    #[test]
    fn unbind_reports_what_it_removed_so_the_meeting_can_be_taken_down() {
        let (_tmp, db) = fresh();
        let shared = db.shared();
        let repo = MeetingsRepo::new(&shared);
        repo.bind("ev-1", "acc-1", "m-1", "https://a.test/1")
            .unwrap();

        let removed = repo.unbind("ev-1").unwrap().expect("was bound");
        assert_eq!(removed.meeting_id, "m-1");
        assert_eq!(repo.get("ev-1").unwrap(), None);
        // Idempotent: deleting an event twice must not look like a meeting to
        // delete twice.
        assert_eq!(repo.unbind("ev-1").unwrap(), None);
    }

    #[test]
    fn an_event_without_a_meeting_is_simply_absent() {
        let (_tmp, db) = fresh();
        let shared = db.shared();
        let repo = MeetingsRepo::new(&shared);
        assert_eq!(repo.get("never-had-one").unwrap(), None);
        assert_eq!(repo.unbind("never-had-one").unwrap(), None);
    }

    // ── should_provider_notify ──────────────────────────────────────────────

    #[test]
    fn the_provider_mails_only_when_the_calendar_cannot() {
        let guests = vec!["a@example.test".to_string()];
        // The calendar will invite: a provider mail on top is the duplicate.
        assert!(!should_provider_notify(&guests, true));
        // The calendar cannot: the provider's mail is the only invitation.
        assert!(should_provider_notify(&guests, false));
    }

    #[test]
    fn nobody_to_notify_means_no_mail_either_way() {
        assert!(!should_provider_notify(&[], false));
        assert!(!should_provider_notify(&[], true));
    }

    // ── attendee_addresses ──────────────────────────────────────────────────

    #[test]
    fn a_display_name_never_reaches_the_provider_as_an_address() {
        // The contact picker's own output. Handing this to a meeting provider
        // verbatim puts a display string in a field the API validates as an
        // address — Webex refuses the whole meeting.
        let picked = vec![
            "Alice Smith <alice@example.test>".to_string(),
            "  bob@example.test  ".to_string(),
            "\"Quoted Name\" <carol@example.test>".to_string(),
        ];
        assert_eq!(
            attendee_addresses(&picked),
            vec![
                "alice@example.test".to_string(),
                "bob@example.test".to_string(),
                "carol@example.test".to_string(),
            ]
        );
    }

    /// The provider invites the invitees, never the organizer (67a), and
    /// nobody for a meeting someone else organizes (70a).
    #[test]
    fn a_meeting_invites_only_the_organizers_own_guests() {
        let mut event = meeting_event("ev-1", "Sync", Utc::now());
        event.organizer = Some("toni@example.test".into());
        event.attendees = vec![
            "Toni <TONI@example.test>".into(),
            "Bob <bob@example.test>".into(),
        ];
        assert_eq!(meeting_guests(&event), ["bob@example.test"]);

        event.organizer = Some("boss@example.test".into());
        event.organized_elsewhere = true;
        let guests = meeting_guests(&event);
        assert!(guests.is_empty(), "{guests:?}");
        assert!(!should_provider_notify(&guests, false));
    }

    #[test]
    fn an_entry_with_no_address_is_dropped_rather_than_mailed_into_the_void() {
        // A contact with a name and no address, and plain whitespace. Neither
        // reaches anybody, so neither should count as a guest either.
        let entries = vec!["Alice Smith".to_string(), "   ".to_string(), String::new()];
        assert!(attendee_addresses(&entries).is_empty());
        assert!(!should_provider_notify(
            &attendee_addresses(&entries),
            false
        ));
    }
}
