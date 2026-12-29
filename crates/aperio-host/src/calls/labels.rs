//! Colour labels and day markers: your own words and colours, which no
//! provider knows. They live on this device and travel through the sync.

use cal_core::{ColorLabel, ColorLabelId, DayLog, DayMarker};
use chrono::{NaiveDate, Utc};
use serde::Serialize;
use sync_core::{EventPayload, IdPayload, SyncEvent};

use crate::call::host_calls;
use crate::{Host, HostError, HostResult};

host_calls! { LabelCalls, host;
    /// Every colour label, those made for a single colour too.
    Read list_color_labels() -> Vec<ColorLabel> = host.adapter.list_color_labels();
    Write create_color_label(name: String, hex: String) -> ColorLabel =
        host.create_label(&name, &hex);
    /// The label of a colour picked freely: the one there is, or a new one
    /// without a name.
    Write get_or_create_ad_hoc_color_label(hex: String) -> ColorLabel = host.ad_hoc_label(&hex);
    Write update_color_label(label: ColorLabel) -> ColorLabel = host.update_label(label);
    /// Delete a colour label. What had it has no colour then.
    Write delete_color_label(id: String) -> () = host.delete_label(id);

    /// The day markers you have, in your order.
    Read list_day_markers() -> Vec<DayMarker> = host.adapter.list_day_markers();
    Write create_day_marker(
        name: String,
        symbol: Option<String>,
        color_label: Option<String>,
    ) -> DayMarker =
        host.create_marker(&name, symbol.as_deref(), color_label);
    /// Save a marker whole: its name, symbol, colour and place.
    Write update_day_marker(marker: DayMarker) -> DayMarker = host.update_marker(marker);
    Write delete_day_marker(id: String) -> () = host.delete_marker(id);
    /// What you noted for a day (`YYYY-MM-DD`); an empty log where nothing is.
    Read day_log(day: String) -> DayLog = host.adapter.day_log(day_of(&day)?);
    /// The days from `from` to `to`, both included, for which something is noted.
    Read day_logs_in_range(from: String, to: String) -> Vec<DayLog> =
        host.adapter.day_logs_in_range(day_of(&from)?, day_of(&to)?);
    Write set_day_log(log: DayLog) -> DayLog = host.set_day_log(log);
}

/// A day as the frontends write it (`shared/dateKey.ts`).
fn day_of(day: &str) -> HostResult<NaiveDate> {
    NaiveDate::parse_from_str(day, "%Y-%m-%d")
        .map_err(|_| HostError::invalid(format!("not a YYYY-MM-DD day: {day:?}")))
}

impl Host {
    /// Hand what was written to the next sync round.
    fn tell<T: Serialize>(&self, event: fn(EventPayload) -> SyncEvent, id: String, written: &T) {
        if let Ok(fields) = serde_json::to_value(written) {
            self.writer.append(event(EventPayload { id, fields }));
        }
    }

    fn create_label(&self, name: &str, hex: &str) -> HostResult<ColorLabel> {
        let label = self.adapter.create_color_label(name, hex)?;
        let id = label.id.as_str().to_string();
        self.tell(SyncEvent::ColorLabelCreated, id, &label);
        Ok(label)
    }

    fn ad_hoc_label(&self, hex: &str) -> HostResult<ColorLabel> {
        let (label, created) = self.adapter.get_or_create_ad_hoc_color_label(hex)?;
        if created {
            let id = label.id.as_str().to_string();
            self.tell(SyncEvent::ColorLabelCreated, id, &label);
        }
        Ok(label)
    }

    fn update_label(&self, label: ColorLabel) -> HostResult<ColorLabel> {
        let label = self.adapter.update_color_label(label)?;
        let id = label.id.as_str().to_string();
        self.tell(SyncEvent::ColorLabelUpdated, id, &label);
        Ok(label)
    }

    fn delete_label(&self, id: String) -> HostResult<()> {
        self.adapter.delete_color_label(&id)?;
        self.writer
            .append(SyncEvent::ColorLabelDeleted(IdPayload { id }));
        Ok(())
    }

    fn create_marker(
        &self,
        name: &str,
        symbol: Option<&str>,
        color_label: Option<String>,
    ) -> HostResult<DayMarker> {
        let colour = color_label.map(ColorLabelId::new);
        let marker = self
            .adapter
            .create_day_marker(name, symbol, colour.as_ref())?;
        self.tell(SyncEvent::DayMarkerWritten, marker.id.clone(), &marker);
        Ok(marker)
    }

    fn update_marker(&self, marker: DayMarker) -> HostResult<DayMarker> {
        let marker = DayMarker {
            updated_at: Utc::now(),
            ..marker
        };
        self.adapter.write_day_marker(&marker)?;
        self.tell(SyncEvent::DayMarkerWritten, marker.id.clone(), &marker);
        Ok(marker)
    }

    fn delete_marker(&self, id: String) -> HostResult<()> {
        self.adapter.delete_day_marker(&id)?;
        self.writer
            .append(SyncEvent::DayMarkerDeleted(IdPayload { id }));
        Ok(())
    }

    /// Told also where it empties the day: that is how "I unticked the last
    /// one" reaches the other devices, which then delete their row.
    fn set_day_log(&self, log: DayLog) -> HostResult<DayLog> {
        let log = DayLog {
            updated_at: Utc::now(),
            ..log
        };
        self.adapter.set_day_log(&log)?;
        let id = log.day.format("%Y-%m-%d").to_string();
        self.tell(SyncEvent::DayLogSet, id, &log);
        Ok(log)
    }
}
