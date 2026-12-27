//! A series you split goes on as another one, and both carry the link of one meeting. Its
//! service holds a single series for that. So the meeting stays with the old part while
//! that has dates to come, and the service goes on as if nothing had been split
//! ([`crate::meeting_plan::until_it_passes`]); then the new part takes it over
//! ([`passes_on`]).

use cal_core::Event;
use rusqlite::{params, Connection, OptionalExtension};

use crate::cache::event_key;
use crate::db::DbResult;
use crate::event_meetings::carries;
use crate::meetings::{bound_to, follows};
use crate::operations::links::id_by_now;

/// An event that takes over a meeting later.
pub(crate) struct Successor {
    /// The account of the meeting, and its id there.
    pub(crate) meeting: (String, String),
    pub(crate) link: String,
    /// The calendar and the id of the event that takes it over.
    pub(crate) event: (String, String),
    /// Those of the event that has it.
    pub(crate) of: (String, String),
}

/// Of one meeting the one that is next comes first. A meeting that is gone has none, and
/// nor has one that only the event itself still has.
fn all(c: &Connection) -> DbResult<Vec<Successor>> {
    let mut stmt = c.prepare_cached(
        "SELECT next.account_id, next.meeting_id, bound.join_url,
                next.calendar_id, next.event_id, bound.calendar_id, bound.event_id
           FROM meeting_successors AS next
           JOIN event_meetings AS bound
             ON bound.account_id = next.account_id AND bound.meeting_id = next.meeting_id
          ORDER BY next.starts_at, bound.origin IS 'made' DESC",
    )?;
    let found = stmt.query_map([], |row| {
        Ok(Successor {
            meeting: (row.get(0)?, row.get(1)?),
            link: row.get(2)?,
            event: (row.get(3)?, row.get(4)?),
            of: (row.get(5)?, row.get(6)?),
        })
    })?;
    let mut found = found.collect::<Result<Vec<_>, _>>()?;
    found.retain(|next| event_key(&next.event.1) != event_key(&next.of.1));
    Ok(found)
}

/// The next one of each meeting that has any.
pub(crate) fn next_of_each(c: &Connection) -> DbResult<Vec<Successor>> {
    let mut found: Vec<Successor> = Vec::new();
    for next in all(c)? {
        if !found.iter().any(|there| there.meeting == next.meeting) {
            found.push(next);
        }
    }
    Ok(found)
}

/// The next one of the meeting `id` of `account`.
pub(crate) fn next_of(c: &Connection, (account, id): (&str, &str)) -> DbResult<Option<Successor>> {
    let is_of_it = |next: &Successor| next.meeting.0 == account && next.meeting.1 == id;
    Ok(all(c)?.into_iter().find(is_of_it))
}

/// The event at `place` (its calendar and its id) as one that takes over a meeting.
pub(crate) fn successor(c: &Connection, place: (&str, &str)) -> DbResult<Option<Successor>> {
    let key = event_key(&id_by_now(c, place.1));
    let is_it = |next: &Successor| next.event.0 == place.0 && event_key(&next.event.1) == key;
    Ok(all(c)?.into_iter().find(is_it))
}

/// The series at `from` was split, and `tail` goes on where it is to end. It takes over the
/// meeting that follows the other, or that the other is to take over, where it carries its
/// link.
pub(crate) fn goes_on_as(c: &Connection, from: (&str, &str), tail: &Event) -> DbResult<()> {
    let meeting = match follows(c, from)? {
        Some(meeting) => meeting,
        None => match successor(c, from)? {
            Some(from) => from.meeting,
            None => return Ok(()),
        },
    };
    let link: Option<String> = c
        .query_row(
            "SELECT join_url FROM event_meetings WHERE account_id = ?1 AND meeting_id = ?2",
            [&meeting.0, &meeting.1],
            |row| row.get(0),
        )
        .optional()?;
    if !link.is_some_and(|link| carries(tail, &link)) {
        return Ok(());
    }
    // Nobody else tidies up after a meeting that is gone.
    c.execute(
        "DELETE FROM meeting_successors
          WHERE NOT EXISTS (SELECT 1 FROM event_meetings AS bound
                             WHERE bound.account_id = meeting_successors.account_id
                               AND bound.meeting_id = meeting_successors.meeting_id)",
        [],
    )?;
    c.execute(
        "INSERT OR REPLACE INTO meeting_successors
                (account_id, meeting_id, calendar_id, event_id, starts_at)
         VALUES (?, ?, ?, ?, ?)",
        params![
            meeting.0,
            meeting.1,
            tail.calendar_id,
            tail.id,
            tail.start.to_rfc3339()
        ],
    )?;
    Ok(())
}

/// Whether `next` is still to take over the meeting from the same event. It was read a while
/// ago, and the meeting may have gone over since, or be bound to another event.
fn is_next(c: &Connection, next: &Successor) -> DbResult<bool> {
    let is_it = |now: &Successor| {
        now.meeting == next.meeting && now.event == next.event && now.of == next.of
    };
    Ok(all(c)?.iter().any(is_it))
}

/// The event that has the meeting has nothing to come any more, or is gone: `next` has it
/// from here on, and is still to tell it what it is like itself ([`crate::meetings::came`]).
/// Not where it was given another meeting meanwhile.
pub(crate) fn passes_on(c: &Connection, next: &Successor) -> DbResult<()> {
    if !is_next(c, next)? {
        return Ok(());
    }
    let (calendar, id) = (&next.event.0, &next.event.1);
    if let Some(own) = bound_to(c, (calendar, id))? {
        if (&own.account_id, &own.meeting_id) != (&next.meeting.0, &next.meeting.1) {
            return falls_out(c, next);
        }
        // What the service was told stands with the other one.
        c.execute(
            "DELETE FROM event_meetings WHERE event_id = ?1",
            [own.event_id],
        )?;
    }
    // It is described once it is seen: until then its old description would name the other.
    // Where nobody wrote down what the service was told, that was how the other is.
    c.execute(
        "UPDATE event_meetings
            SET event_id = ?, calendar_id = ?, title = '', starts_at = '', came = 1,
                said_title = COALESCE(said_title, title),
                said_start = COALESCE(said_start, starts_at)
          WHERE event_id = ?",
        params![id, calendar, next.of.1],
    )?;
    forgets(c, next)
}

/// `next` does not take over the meeting any more. What the service was not told for its
/// sake, it is told now.
pub(crate) fn falls_out(c: &Connection, next: &Successor) -> DbResult<()> {
    if !is_next(c, next)? {
        return Ok(());
    }
    c.execute(
        "UPDATE event_meetings SET came = 1 WHERE account_id = ?1 AND meeting_id = ?2",
        [&next.meeting.0, &next.meeting.1],
    )?;
    forgets(c, next)
}

fn forgets(c: &Connection, next: &Successor) -> DbResult<()> {
    c.execute(
        "DELETE FROM meeting_successors
          WHERE account_id = ? AND meeting_id = ? AND calendar_id = ? AND event_id = ?",
        params![next.meeting.0, next.meeting.1, next.event.0, next.event.1],
    )?;
    Ok(())
}

/// The event at `place` takes over no meeting.
pub(crate) fn takes_over_none(c: &Connection, place: (&str, &str)) -> DbResult<()> {
    match successor(c, place)? {
        Some(next) => falls_out(c, &next),
        None => Ok(()),
    }
}

/// The event at `place` was deleted. The next one has its meeting now.
pub(crate) fn gone(c: &Connection, place: (&str, &str)) -> DbResult<()> {
    takes_over_none(c, place)?;
    let Some(bound) = bound_to(c, place)? else {
        return Ok(());
    };
    // The next one may have been given the same meeting by hand.
    let is_after_it = |next: &Successor| {
        next.meeting.0 == bound.account_id
            && next.meeting.1 == bound.meeting_id
            && event_key(&next.of.1) == event_key(&bound.event_id)
    };
    match all(c)?.into_iter().find(is_after_it) {
        Some(next) => passes_on(c, &next),
        None => Ok(()),
    }
}

/// The calendar was deleted, and its events with it. None of them takes over the meeting of
/// another.
pub(crate) fn gone_with(c: &Connection, calendar: &str) -> DbResult<()> {
    for next in all(c)? {
        if next.event.0 == calendar {
            falls_out(c, &next)?;
        }
    }
    let mut stmt = c.prepare("SELECT event_id FROM event_meetings WHERE calendar_id = ?1")?;
    let bound = stmt.query_map([calendar], |row| row.get::<_, String>(0))?;
    for id in bound.collect::<Result<Vec<_>, _>>()? {
        gone(c, (calendar, &id))?;
    }
    Ok(())
}

/// The event at `from` lies under `to` now.
pub(crate) fn moved(c: &Connection, from: (&str, &str), to: (&str, &str)) -> DbResult<()> {
    let key = event_key(from.1);
    for next in all(c)? {
        if next.event.0 == from.0 && event_key(&next.event.1) == key {
            c.execute(
                "UPDATE OR REPLACE meeting_successors SET calendar_id = ?, event_id = ?
                  WHERE calendar_id = ? AND event_id = ?",
                params![to.0, to.1, next.event.0, next.event.1],
            )?;
        }
    }
    Ok(())
}
