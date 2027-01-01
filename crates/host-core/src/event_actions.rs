//! What you do with an event outside its editor, and what is said of it
//! (DESIGN-core-frontends.md §3.20). Deleting one is in [`crate::event_removal`], moving and
//! copying it in [`crate::event_anew`].

use cal_core::failure_words::{event_write_failed, Failure};
use cal_core::message::{key, Message};
use cal_core::new_event::{an_hour, Typed};
use cal_core::operation::Asked;
use cal_core::outcome::Outcome;
use cal_core::question::Halt;
use cal_core::{series_master_id, ColorLabelId, Error, Event, OVERRIDE_ID_MARKER};
use serde::Deserialize;

use crate::cache::dates_are_rows;
use crate::calendar_facts::{give_colour, keeps_colours_here, zones_kept};
use crate::event_save::{create_event, update_event, EventCreate, EventSave, EventWriteHost};
use crate::reads::ReadHost;
use crate::waiting_words::{SavedItem, WaitingFacts};

/// An event of an hour, as it was typed into a quick add.
#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct EventToAdd {
    pub calendar_id: String,
    pub title: String,
    /// `YYYY-MM-DD`.
    pub day: String,
    /// `HH:MM`.
    pub time: String,
    /// The zone of this device.
    pub device: Option<String>,
}

/// Create an event of a title, a day and a time. It gets the default reminders of its
/// calendar, where those are written into its events.
pub async fn add_event(writes: &EventWriteHost<'_>, asked: EventToAdd) -> Outcome {
    let EventToAdd {
        calendar_id,
        title,
        day,
        time,
        device,
    } = asked;
    let typed = Typed {
        title: &title,
        day: &day,
        time: &time,
    };
    let zones = zones_kept(writes.registry, writes.cache, &calendar_id);
    let event = match an_hour(&typed, zones.as_ref(), device.as_deref()) {
        Ok(event) => event,
        Err(why) => return Outcome::refused(why),
    };
    if calendar_id.is_empty() {
        return Outcome::refused(key("dialogs.event.calendarRequired"));
    }
    let create = EventCreate {
        calendar_id,
        event,
        use_calendar_defaults: true,
        may_wait: true,
        asked: Asked::default(),
    };
    match create_event(writes, create).await {
        Ok(event) => {
            let waits = WaitingFacts::read(writes.operations, &writes.db.shared());
            let said = key("actions.added").with("title", event.title.as_str());
            let waits = waits.of_saved(&[SavedItem::from(&event)], false);
            Outcome::whole(Message::from(said).then(waits))
        }
        Err(err) => event_failed(&err),
    }
}

/// It stops as `err` says.
pub fn refused(err: Error) -> Halt {
    Halt::Refused(event_write_failed(&Failure::from(&err)))
}

pub(crate) fn event_failed(err: &Error) -> Outcome {
    Outcome {
        said: event_write_failed(&Failure::from(err)),
        ..Outcome::failed(err)
    }
}

/// Another colour for an event.
#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct EventToColour {
    /// The event as the surface showed it: a series, or an occurrence of one.
    pub event: Event,
    /// The label it gets; `None` takes its colour away.
    pub label: Option<ColorLabelId>,
}

/// Give an event another colour, and where it is an occurrence, its series.
pub async fn colour_event(
    reads: &ReadHost<'_>,
    writes: &EventWriteHost<'_>,
    asked: EventToColour,
) -> Outcome {
    let title = asked.event.title.clone();
    match coloured(reads, writes, asked).await {
        Ok(saved) => {
            let waits = WaitingFacts::read(writes.operations, &writes.db.shared());
            let saved: Vec<_> = saved.iter().map(SavedItem::from).collect();
            let said = key("chipMenu.colorSet").with("title", title);
            Outcome::whole(Message::from(said).then(waits.of_saved(&saved, false)))
        }
        Err(err) => event_failed(&err),
    }
}

/// The rows that were saved for it: none where this device keeps the colour.
async fn coloured(
    reads: &ReadHost<'_>,
    writes: &EventWriteHost<'_>,
    asked: EventToColour,
) -> cal_core::Result<Vec<Event>> {
    let EventToColour { event, label } = asked;
    let calendar = event.calendar_id.clone();
    let series = series_master_id(&event.id).to_owned();
    let is_apart = event.id.contains(OVERRIDE_ID_MARKER);
    if keeps_colours_here(writes.registry, writes.cache, &calendar) {
        let shared = writes.db.shared();
        let is_as_its_series = {
            let conn = shared.lock().expect("db mutex poisoned");
            dates_are_rows(&conn, &calendar, &series)
        };
        let label = label.as_ref().map(ColorLabelId::as_str);
        // A changed occurrence wears a colour of its own, so that of its series alone would not
        // show where it was given: it gets it too. Where every date is a row, each has that of
        // the series, unless it has its own.
        let its_own = match is_as_its_series.map_err(|err| Error::Internal(err.to_string()))? {
            true => None,
            false => label,
        };
        let apart = is_apart.then_some((event.id.as_str(), its_own));
        for (id, label) in std::iter::once((series.as_str(), label)).chain(apart) {
            give_colour(writes.registry, writes.cache, &shared, id, &calendar, label)
                .map_err(|err| Error::Internal(err.to_string()))?;
        }
        // What shows it outside the app hears of no write.
        writes.notice.changed();
        return Ok(Vec::new());
    }
    // As it is stored: the row of an occurrence has the start and end of that one, and
    // saved as the series it would move all of it there.
    let stored = reads.event(&series, Some(&calendar))?;
    let stored = stored.ok_or_else(|| Error::NotFound(format!("event {series}")))?;
    let version = stored.etag.clone();
    let mut saved = vec![recoloured(writes, stored, version, &label).await?];
    if is_apart {
        // A CalDAV server keeps it in one file with the series, whose version the save just
        // changed: it is compared with the file as it is read now.
        saved.push(recoloured(writes, event, None, &label).await?);
    }
    Ok(saved)
}

/// Save `before` with the colour of `label`, against the `version` of it.
async fn recoloured(
    writes: &EventWriteHost<'_>,
    before: Event,
    version: Option<String>,
    label: &Option<ColorLabelId>,
) -> cal_core::Result<Event> {
    let save = EventSave {
        event: Event {
            color_label: label.clone(),
            // The colour it was read with goes too: "none" would take nothing away.
            color_hex: None,
            etag: version,
            ..before.clone()
        },
        previous_calendar_id: Some(before.calendar_id.clone()),
        before: Some(before),
        changed_occurrences: Vec::new(),
        may_wait: true,
        kept: None,
    };
    update_event(writes, save).await
}
