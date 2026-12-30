//! What a tap on a notification opens (DESIGN §14.3, TODO A5).
//!
//! A tap on the reminder of an appointment opens THAT occurrence straight away (Toni,
//! 2026-11-07): after a reminder one wants to look, at the time, the place, the link to
//! join, and not to choose between this one and the whole series. The editor still
//! offers the choice, as a field, for whoever goes on to change something.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// What a notification carries for the tap on it, in every app and unchanged by the
/// system: flat, and of text only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Tap {
    Event {
        event_id: String,
        calendar_id: String,
        /// The start of the occurrence it is about.
        start: DateTime<Utc>,
    },
    Task {
        task_id: String,
        list_id: String,
    },
    /// The review at the start of the day.
    DayStart,
    /// The list of the pending changes.
    PendingChanges,
}

/// What a notification carries: anything, as other builds and other apps write some too.
#[derive(Debug, Clone, Deserialize)]
#[serde(transparent)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export, type = "unknown"))]
pub struct Carried(Value);

impl Tap {
    /// What a notification carried; `None` for one that is not Aperio's, or of a build
    /// that wrote something else: the next planning replaces it.
    pub fn read(Carried(carried): Carried) -> Option<Self> {
        serde_json::from_value(carried).ok()
    }

    /// What the address of a tapped Live Activity asks for: `aperio://event?event_id=…
    /// &calendar_id=…&start=…`, as `tapURL` in Swift and `openIntent` in Kotlin write it.
    /// `None` for every other address: a shared file comes this way too.
    pub fn of_address(address: &str) -> Option<Self> {
        let address = url::Url::parse(address).ok()?;
        if address.scheme() != "aperio" || address.host_str() != Some("event") {
            return None;
        }
        let given: HashMap<_, _> = address.query_pairs().collect();
        Self::read(Carried(json!({
            "kind": "event",
            "event_id": given.get("event_id")?,
            "calendar_id": given.get("calendar_id")?,
            "start": given.get("start")?,
        })))
    }
}

#[cfg(test)]
#[path = "reminder_tap_tests.rs"]
mod tests;
