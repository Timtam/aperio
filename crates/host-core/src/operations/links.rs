//! What the user ties to an event before its provider has it: the group it belongs to,
//! its private reminders, the colour given to it on this device and the meeting created
//! for it. All of that names the event by its id, and until it stands that is a name of
//! Aperio's own ([`own_name`]), which means nothing anywhere else. So no other device is
//! told of it, and as soon as the event stands here it all goes along to its real id
//! ([`follow`]).

use std::borrow::Cow;

use cal_core::operation::{is_own_name, own_name};
use cal_core::{Event, OVERRIDE_ID_MARKER};
use rusqlite::Connection;

use super::{journal, Waits};
use crate::cache::{created_event, series_of};
use crate::db::{DbError, DbHandle, DbResult};
use crate::event_groups::goes_to;
use crate::event_links::EventLinks;
use crate::event_log::EventLogWriter;
use crate::meeting_successors::moved;
use crate::meetings::{comes, goes_back};

/// What became of an item Aperio named itself.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Became {
    /// It stands in `container` as `id`.
    Stands { container: String, id: String },
    /// It is still to be created, or it was and the store does not have it yet.
    ToCome,
    /// It is not to come any more, or it has long been gone.
    Nothing,
}

/// What became of the event Aperio named `name`. An occurrence goes by the name of its
/// series.
fn what_became_of(c: &Connection, name: &str) -> DbResult<Became> {
    let (series, slot) = name.split_at(name.find(OVERRIDE_ID_MARKER).unwrap_or(name.len()));
    let Some((account, calendar, item)) = journal::place_of(c, series)? else {
        return Ok(match journal::is_kept(c, series)? {
            true => Became::ToCome,
            false => Became::Nothing,
        });
    };
    let row = |item: &str| Event::row(c, &account, &calendar, item);
    let own = match slot {
        "" => None,
        slot => row(&format!("{item}{slot}"))?,
    };
    let id = match own {
        Some(occurrence) => Some(occurrence.id),
        // One without a row of its own is named by its series.
        None => created_event(c, &account, &calendar, &item)?
            .map(|series| format!("{}{slot}", series.id)),
    };
    let container = calendar;
    Ok(id.map_or(Became::ToCome, |id| Became::Stands { container, id }))
}

/// What became of the task Aperio named `name`. Where it stands, its key says which one it
/// is; the store need not have it yet.
pub(crate) fn what_became_of_a_task(c: &Connection, name: &str) -> DbResult<Became> {
    Ok(match journal::place_of(c, name)? {
        Some((_, container, id)) => Became::Stands { container, id },
        None if journal::is_kept(c, name)? => Became::ToCome,
        None => Became::Nothing,
    })
}

/// The calendar and the id by which the event `id` goes now, where Aperio named it itself
/// and it stands: a surface may have been open since before. `None` where `id` is still
/// the one to use.
pub(crate) fn event_by_now(c: &Connection, id: &str) -> Option<(String, String)> {
    if !is_own_name(id) {
        return None;
    }
    match what_became_of(c, id) {
        Ok(Became::Stands { container, id }) => Some((container, id)),
        Ok(Became::ToCome | Became::Nothing) => None,
        Err(err) => {
            tracing::warn!(%err, "what became of a new event is unknown");
            None
        }
    }
}

/// The id of [`event_by_now`], or `id` itself.
pub(crate) fn id_by_now<'a>(c: &Connection, id: &'a str) -> Cow<'a, str> {
    match event_by_now(c, id) {
        Some((_, now)) => Cow::Owned(now),
        None => Cow::Borrowed(id),
    }
}

/// The events something is tied to under a name of Aperio's own, with the calendar where
/// that is named beside it.
fn tied_to_own_names(c: &Connection) -> DbResult<Vec<(String, String)>> {
    let mut stmt = c.prepare_cached(
        "SELECT calendar_id, event_id FROM event_group_members WHERE event_id GLOB ?1
         UNION
         SELECT calendar_id, event_id FROM event_local_reminders WHERE event_id GLOB ?1
         UNION
         SELECT calendar_a, event_a FROM event_group_suggestion_declines
          WHERE event_a GLOB ?1
         UNION
         SELECT calendar_b, event_b FROM event_group_suggestion_declines
          WHERE event_b GLOB ?1
         UNION
         SELECT '', event_id FROM event_color_overrides WHERE event_id GLOB ?1
         UNION
         SELECT '', event_id FROM event_meetings WHERE event_id GLOB ?1
         UNION
         SELECT calendar_id, event_id FROM meeting_successors WHERE event_id GLOB ?1",
    )?;
    let found = stmt.query_map([own_name("*")], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(found.collect::<Result<_, _>>()?)
}

/// The events by a name of Aperio's own that are not to come any more, as you deleted
/// them, and whose meeting goes too ([`MeetingsRepo::goes_along`]): each with its calendar.
///
/// [`MeetingsRepo::goes_along`]: crate::meetings::MeetingsRepo::goes_along
pub(super) fn gone_with_their_meeting(c: &Connection) -> DbResult<Vec<(String, String)>> {
    let mut stmt = c.prepare_cached(
        "SELECT calendar_id, event_id FROM event_meetings
          WHERE goes IS NOT NULL AND event_id GLOB ?1",
    )?;
    let found = stmt.query_map([own_name("*")], |r| Ok((r.get(0)?, r.get(1)?)))?;
    let mut gone = Vec::new();
    for found in found {
        let (calendar, name): (String, String) = found?;
        if what_became_of(c, &name)? == Became::Nothing {
            gone.push((calendar, name));
        }
    }
    Ok(gone)
}

/// The new event at `from` (calendar and id), which was to take the place of the one at `to`,
/// is not to come after all: its meeting and its group, which went along
/// ([`EventLinks::waits_to_move`]), are that one's again. An occurrence is in no group.
pub(super) fn go_back(tx: &Connection, from: (&str, &str), to: (&str, &str)) -> DbResult<()> {
    goes_back(tx, from, to)?;
    moved(tx, from, to)?;
    if series_of(to.1).is_none() {
        goes_to(tx, from, to).map_err(|err| DbError::Invariant(err.to_string()))?;
    }
    Ok(())
}

/// `event`, which Aperio had named itself, stands, though the store does not have it yet: what
/// is tied to it goes along at once.
pub(crate) fn stands(db: &DbHandle, event_log: &EventLogWriter, event: &Event) {
    let Some(own) = &event.was else {
        return;
    };
    let tied = db.with_read_conn(tied_to_own_names).unwrap_or_else(|err| {
        tracing::warn!(%err, "what is tied to a new event could not be read");
        Vec::new()
    });
    let links = EventLinks::new(db, event_log);
    for (from, name) in tied {
        let (series, slot) = name.split_at(name.find(OVERRIDE_ID_MARKER).unwrap_or(name.len()));
        if series == own {
            let id = format!("{}{slot}", event.id);
            links.goes_by((&from, &name), (&event.calendar_id, &id));
        }
    }
}

/// What is tied to an event under the name Aperio gave it goes along to the id it has at
/// its provider, once the store has it there, and goes with an event that is not to come
/// any more. Whether one stands now: its meeting is still to take what became of it
/// ([`crate::meetings::came`]).
///
/// Asked wherever a waiting change moved and wherever a calendar is read, so that whoever
/// shows the event under its real id finds it all there.
pub(crate) fn follow(db: &DbHandle, event_log: &EventLogWriter) -> bool {
    let became = db.with_read_conn(|c| {
        let tied = tied_to_own_names(c)?.into_iter();
        let became = tied.map(|(calendar, name)| {
            let became = what_became_of(c, &name)?;
            Ok((calendar, name, became))
        });
        became.collect::<DbResult<Vec<_>>>()
    });
    let became = became.unwrap_or_else(|err| {
        tracing::warn!(%err, "what is tied to a new event could not be read");
        Vec::new()
    });
    let links = EventLinks::new(db, event_log);
    let mut one_stands = false;
    for (from, name, became) in became {
        match became {
            Became::Stands { container, id } => {
                if let Err(err) = db.with_conn(|c| comes(c, &name)) {
                    tracing::warn!(%err, "a meeting could not be told that its event stands");
                }
                links.goes_by((&from, &name), (&container, &id));
                one_stands = true;
            }
            Became::ToCome => {}
            Became::Nothing => links.never_came(&from, &name),
        }
    }
    one_stands
}
