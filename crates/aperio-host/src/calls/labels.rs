//! Colour labels and day markers: your own words and colours, which no
//! provider knows. They live on this device and travel through the sync.

use cal_core::color::hex_typed;
use cal_core::container::{ask_label_deletion, ask_marker_deletion};
use cal_core::message::key;
use cal_core::outcome::Outcome;
use cal_core::question::{Said, Step};
use cal_core::{ColorLabel, ColorLabelId, DayLog, DayMarker, DayNote};
use chrono::{NaiveDate, Utc};
use host_core::container_actions::named;
use serde::Serialize;
use sync_core::{EventPayload, IdPayload, SyncEvent};
use sync_engine::{change_of, ConflictKind};

use crate::call::host_calls;
use crate::{Host, HostError, HostEvent, HostResult};

host_calls! { LabelCalls, host;
    /// Every colour label, those made for a single colour too.
    Read list_color_labels() -> Vec<ColorLabel> = host.adapter.list_color_labels();
    Write create_color_label(name: String, hex: String) -> LabelSaved =
        host.create_label(&name, &hex);
    /// The label of a colour picked freely: the one there is, or a new one
    /// without a name.
    Write get_or_create_ad_hoc_color_label(hex: String) -> ColorLabel = host.ad_hoc_label(&hex);
    Write update_color_label(label: ColorLabel) -> LabelSaved = host.update_label(label);
    /// Delete a colour label. What had it has no colour then.
    Write delete_color_label(label: ColorLabel, said: Said) -> Step<Outcome> =
        host.delete_label(label, &said);

    /// The day markers you have, in your order.
    Read list_day_markers() -> Vec<DayMarker> = host.adapter.list_day_markers();
    Write create_day_marker(
        name: String,
        symbol: Option<String>,
        color_label: Option<ColorLabelId>,
    ) -> Outcome =
        host.create_marker(&name, symbol.as_deref(), color_label.as_ref());
    /// Save the name, symbol and colour of a marker; its place is moved.
    Write update_day_marker(marker: DayMarker) -> Outcome = host.update_marker(marker);
    /// Delete a marker. The days that have it keep it, unseen.
    Write delete_day_marker(marker: DayMarker, said: Said) -> Step<Outcome> =
        host.delete_marker(marker, &said);
    /// Bring a marker to a place in your order, 0 being the first. Answers the
    /// markers as they stand then.
    Write move_day_marker(id: String, to: usize) -> Vec<DayMarker> = host.move_marker(&id, to);
    /// What you noted for a day (`YYYY-MM-DD`); an empty log where nothing is.
    Read day_log(day: String) -> DayLog = host.adapter.day_log(day_of(&day)?);
    /// What the calendar says of the days from `from` to `to`, both included; a
    /// day without a marker is not among them.
    Read day_notes(from: String, to: String) -> Vec<DayNote> =
        host.day_notes(day_of(&from)?, day_of(&to)?);
    /// Give a day a marker, or take it away.
    Write mark_day(day: String, marker: String, marked: bool) -> DayLog =
        host.mark_day(day_of(&day)?, &marker, marked);
}

/// What became of a colour label you saved.
#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct LabelSaved {
    #[serde(flatten)]
    pub outcome: Outcome,
    /// As it stands, where it was saved.
    pub label: Option<ColorLabel>,
}

/// A day as the frontends write it (`shared/dateKey.ts`).
fn day_of(day: &str) -> HostResult<NaiveDate> {
    NaiveDate::parse_from_str(day, "%Y-%m-%d")
        .map_err(|_| HostError::invalid(format!("not a YYYY-MM-DD day: {day:?}")))
}

/// A label as it was written, how the other devices hear of it, and what it is called to
/// have been.
type WrittenLabel = (ColorLabel, SyncEvent, &'static str);

impl Host {
    /// Hand what was written to the next sync round.
    fn tell<T: Serialize>(&self, event: fn(EventPayload) -> SyncEvent, id: String, written: &T) {
        if let Ok(fields) = serde_json::to_value(written) {
            self.writer.append(event(EventPayload::new(id, fields)));
        }
    }

    fn create_label(&self, name: &str, hex: &str) -> HostResult<LabelSaved> {
        self.save_label(name, hex, |name, hex| {
            let label = self.adapter.create_color_label(name, hex)?;
            let made = change_of(ConflictKind::ColorLabel, label.id.as_str(), None, &label)?;
            Ok((label, SyncEvent::ColorLabelCreated(made), "created"))
        })
    }

    /// Write a label with `name` and `hex` as they are kept, once both are there.
    fn save_label(
        &self,
        name: &str,
        hex: &str,
        write: impl FnOnce(&str, &str) -> HostResult<WrittenLabel>,
    ) -> HostResult<LabelSaved> {
        let missing = |outcome| {
            let label = None;
            Ok(LabelSaved { outcome, label })
        };
        let name = match named(name) {
            Ok(name) => name,
            Err(outcome) => return missing(outcome),
        };
        let Some(hex) = hex_typed(hex) else {
            return missing(Outcome::refused(key("dialogs.colorLabels.hexInvalid")));
        };
        let (label, event, word) = write(name, &hex)?;
        self.writer.append(event);
        let said = key(format!("dialogs.colorLabels.{word}")).with("name", name);
        Ok(LabelSaved {
            outcome: Outcome::whole(said),
            label: Some(label),
        })
    }

    fn ad_hoc_label(&self, hex: &str) -> HostResult<ColorLabel> {
        let (label, created) = self.adapter.get_or_create_ad_hoc_color_label(hex)?;
        if created {
            let id = label.id.as_str().to_string();
            self.tell(SyncEvent::ColorLabelCreated, id, &label);
        }
        Ok(label)
    }

    fn update_label(&self, label: ColorLabel) -> HostResult<LabelSaved> {
        let (name, hex) = (label.name.clone(), label.hex.clone());
        self.save_label(&name, &hex, |name, hex| {
            let before = self.adapter.get_color_label_by_id(label.id.as_str())?;
            let label = self.adapter.update_color_label(ColorLabel {
                name: name.to_owned(),
                hex: hex.to_owned(),
                ..label
            })?;
            let (kind, id) = (ConflictKind::ColorLabel, label.id.as_str());
            let change = change_of(kind, id, before.as_ref(), &label)?;
            Ok((label, SyncEvent::ColorLabelUpdated(change), "updated"))
        })
    }

    fn delete_label(&self, label: ColorLabel, said: &Said) -> HostResult<Step<Outcome>> {
        let ColorLabel { id, name, .. } = label;
        if let Err(halt) = said.before_deletion(|| ask_label_deletion(&name)) {
            return Ok(halt.into());
        }
        self.adapter.delete_color_label(id.as_str())?;
        let gone = IdPayload {
            id: id.as_str().to_owned(),
        };
        self.writer.append(SyncEvent::ColorLabelDeleted(gone));
        let said = key("dialogs.colorLabels.deleted").with("name", name);
        Ok(Step::Done(Outcome::whole(said)))
    }

    fn create_marker(
        &self,
        name: &str,
        symbol: Option<&str>,
        colour: Option<&ColorLabelId>,
    ) -> HostResult<Outcome> {
        let name = match named(name) {
            Ok(name) => name,
            Err(missing) => return Ok(missing),
        };
        let marker = self.adapter.create_day_marker(name, symbol, colour)?;
        self.marker_written(&marker);
        let said = key("dialogs.settings.dayMarkers.added").with("name", name);
        Ok(Outcome::whole(said))
    }

    fn marker_written(&self, marker: &DayMarker) {
        self.tell(SyncEvent::DayMarkerWritten, marker.id.clone(), marker);
        self.teller.tell(HostEvent::DayMarkers);
    }

    fn update_marker(&self, marker: DayMarker) -> HostResult<Outcome> {
        let name = match named(&marker.name) {
            Ok(name) => name.to_owned(),
            Err(missing) => return Ok(missing),
        };
        let own = self.adapter.list_day_markers()?;
        let own = own.iter().find(|own| own.id == marker.id);
        let symbol = marker.symbol.as_deref().map(str::trim);
        let marker = DayMarker {
            symbol: symbol.filter(|s| !s.is_empty()).map(str::to_owned),
            // The caller may have read it before it was moved.
            position: own.map_or(marker.position, |own| own.position),
            updated_at: Utc::now(),
            name,
            ..marker
        };
        self.adapter.write_day_marker(&marker)?;
        self.marker_written(&marker);
        let said = key("dialogs.settings.dayMarkers.saved").with("name", marker.name);
        Ok(Outcome::whole(said))
    }

    fn move_marker(&self, id: &str, to: usize) -> HostResult<Vec<DayMarker>> {
        let before = self.adapter.list_day_markers()?;
        let Some(mut after) = cal_core::moved_day_marker(&before, id, to) else {
            return Ok(before);
        };
        let now = Utc::now();
        let stood = |marker: &DayMarker| {
            before
                .iter()
                .any(|b| b.id == marker.id && b.position == marker.position)
        };
        let shifted: Vec<&mut DayMarker> =
            after.iter_mut().filter(|marker| !stood(marker)).collect();
        for marker in shifted {
            marker.updated_at = now;
            self.adapter.write_day_marker(marker)?;
            self.tell(SyncEvent::DayMarkerWritten, marker.id.clone(), marker);
        }
        // Once, with all of them in their place.
        self.teller.tell(HostEvent::DayMarkers);
        Ok(after)
    }

    fn delete_marker(&self, marker: DayMarker, said: &Said) -> HostResult<Step<Outcome>> {
        let DayMarker { id, name, .. } = marker;
        if let Err(halt) = said.before_deletion(|| ask_marker_deletion(&name)) {
            return Ok(halt.into());
        }
        self.adapter.delete_day_marker(&id)?;
        self.writer
            .append(SyncEvent::DayMarkerDeleted(IdPayload { id }));
        self.teller.tell(HostEvent::DayMarkers);
        let said = key("dialogs.settings.dayMarkers.deleted").with("name", name);
        Ok(Step::Done(Outcome::whole(said)))
    }

    fn day_notes(&self, from: NaiveDate, to: NaiveDate) -> HostResult<Vec<DayNote>> {
        let vocabulary = self.adapter.list_day_markers()?;
        let logs = self.adapter.day_logs_in_range(from, to)?;
        Ok(logs
            .iter()
            .filter_map(|log| cal_core::day_note(log, &vocabulary))
            .collect())
    }

    /// Told also where it empties the day: that is how "I unticked the last
    /// one" reaches the other devices, which then delete their row.
    fn mark_day(&self, day: NaiveDate, marker: &str, marked: bool) -> HostResult<DayLog> {
        let log = self.adapter.mark_day(day, marker, marked, Utc::now())?;
        let id = day.format("%Y-%m-%d").to_string();
        self.tell(SyncEvent::DayLogSet, id, &log);
        self.teller.tell(HostEvent::DayMarkers);
        Ok(log)
    }
}
