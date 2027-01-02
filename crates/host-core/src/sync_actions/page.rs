//! The page of the sync, in words: how it stands with the place of the dataset, the accounts
//! that could hold it, the devices that take part, and how the last rounds went.

use std::collections::BTreeMap;

use cal_core::message::{words, Message, Sentence, Slot};
use chrono::{DateTime, Utc};
use plugin_core::PluginManager;
use serde::Serialize;
use sync_core::LogFileName;
use sync_engine::{UnreadableLogs, SYNC_UNREADABLE_LOGS_PREF_KEY};

use super::{moment, refusal_said, said, short_id, SyncActions};
use crate::account_actions::AccountActions;
use crate::account_host::{AccountError, AccountRow};
use crate::builtin_adapters::all_adapter_kinds;
use crate::device_names::{local_device_name, DeviceNamesRepo};
use crate::event_log::DeviceSummary;
use crate::sync_log::{SyncLogEntry, SyncLogRepo, SyncLogResult, SyncTrigger, MAX_LOG_ROWS};
use crate::sync_standing::SyncStanding;
use crate::sync_target::{LoadedPlugins, Refusal, SyncPlugins};

/// Where this device syncs, and where it could.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct SyncPage {
    /// The account this device syncs through, or is to. It is missing below where no adapter
    /// serves it.
    pub current: Option<String>,
    /// Whether it does, for the head of the page.
    pub state: Message,
    /// What it syncs through, beside the button that ends it; none where nothing is chosen.
    pub through: Option<Message>,
    /// Whose files in the dataset do not read, a sentence each; none where all of them do.
    pub unread: Option<Message>,
    /// What it syncs through once more, above the accounts that can hold the dataset.
    pub status: Message,
    /// Those accounts, by the kind of their adapter.
    pub groups: Vec<SyncPlaceGroup>,
}

/// The accounts of one kind.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct SyncPlaceGroup {
    pub adapter_kind: String,
    /// As its adapter calls it.
    pub name: String,
    pub places: Vec<SyncPlaceRow>,
}

/// An account that can hold the dataset.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct SyncPlaceRow {
    pub account_id: String,
    pub name: String,
    /// What it is to the sync, in the list beside its name.
    pub summary: Message,
    /// The same in a sentence.
    pub note: Message,
    /// Syncs through it; none where this device does already.
    pub choose: Option<SyncPlaceButton>,
    /// The fingerprint of its server that was confirmed on this device, for whoever wants to
    /// trust it no longer. The server is not asked: revoking matters most where it does not
    /// answer.
    pub fingerprint: Option<Message>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct SyncPlaceButton {
    pub label: Message,
    /// While it works.
    pub busy_label: Message,
}

/// Where a device that starts can put the dataset, or take over the one that is there.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct NewSyncPlaces {
    /// The kinds a form is enough for, in the order of the accounts one can add.
    pub kinds: Vec<NewSyncPlace>,
    /// How the others are reached, which need an account signed in to first.
    pub others: Option<Message>,
    /// Those others by their names, for an app that cannot add an account.
    pub by_account: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct NewSyncPlace {
    pub adapter_kind: String,
    /// As its adapter calls it.
    pub name: String,
}

/// The places of [`NewSyncPlaces`], named in `lang`.
pub fn new_sync_places(plugins: &PluginManager, lang: &str) -> NewSyncPlaces {
    let all = all_adapter_kinds(plugins, lang).into_iter();
    // The folder of this device is offered to nobody who adds an account: it has one.
    let can = all.filter(|kind| kind.can_sync && (kind.offered || kind.implicit));
    let (kinds, others): (Vec<_>, Vec<_>) = can.partition(|kind| {
        let manifest = LoadedPlugins(plugins).manifest(&kind.kind);
        manifest.is_some_and(|it| it.takes_new_place(&kind.kind))
    });
    let by_account: Vec<String> = others.into_iter().map(|kind| kind.name).collect();
    let others = (!by_account.is_empty())
        .then(|| said("placesByAccount").with("names", by_account.join(", ")));
    NewSyncPlaces {
        kinds: kinds
            .into_iter()
            .map(|kind| NewSyncPlace {
                adapter_kind: kind.kind,
                name: kind.name,
            })
            .collect(),
        others: others.map(Into::into),
        by_account,
    }
}

/// The devices that take part.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct SyncDevices {
    /// How many there are, or why nobody knows.
    pub status: Message,
    /// They could not be read, and the status says why.
    pub failed: bool,
    pub devices: Vec<SyncDeviceRow>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct SyncDeviceRow {
    pub id: String,
    pub name: Message,
    /// It cannot take itself off the list: its next round would put it back.
    pub is_this_device: bool,
    /// When it was last here, what it runs, and whether it is behind: a sentence each.
    pub facts: Message,
    /// Its whole id, to compare it with what another device shows.
    pub known_as: Message,
}

/// A round of the log.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct SyncLogLine {
    pub id: i64,
    pub at: DateTime<Utc>,
    pub success: bool,
    /// Why it began.
    pub trigger: Message,
    /// What it did, or why it failed.
    pub summary: Message,
    pub took: Option<Message>,
}

impl SyncActions<'_> {
    /// Where this device syncs, and where it could. `standing` is how the sync stands now.
    pub fn page(
        &self,
        accounts: &AccountActions<'_>,
        standing: &SyncStanding,
    ) -> Result<SyncPage, AccountError> {
        let current = self.current();
        let is_configured = standing.status.configured;
        // Behind a changed host key nothing syncs either, nor where the dataset is gone or is
        // another, and trying again leads to the question about it.
        let code = standing.status.last_error_code.as_deref();
        let refuses = matches!(
            code,
            Some("host_key_changed" | "not_found" | "other_dataset")
        );
        let runs = is_configured && !refuses;
        let (state, through, status) = match &current {
            None => ("stateUnconfigured", None, said("targetStatusNone")),
            Some(current) => {
                let name = &*current.display_name;
                let (state, through) = match is_configured {
                    true => ("stateConfiguredSimple", "connectedSummary"),
                    false => ("stateChosenNotRunning", "connectedSummaryNotRunning"),
                };
                let status = match runs {
                    true => "targetStatusCurrent",
                    false => "targetStatusBroken",
                };
                let through = said(through).with("detail", name).into();
                (state, Some(through), said(status).with("name", name))
            }
        };
        let current = current.map(|it| it.account_id);
        let rows = accounts.host.rows(Some(accounts.lang))?;
        let kinds = all_adapter_kinds(self.sync.plugins, accounts.lang).into_iter();
        let groups = kinds.filter(|kind| kind.can_sync).map(|kind| {
            let of_it = rows
                .iter()
                .filter(|row| row.account.adapter_kind.as_str() == kind.kind);
            let places = of_it.map(|row| {
                let is_current = current.as_deref() == Some(&*row.account.id);
                self.place(row, is_current.then_some(runs))
            });
            SyncPlaceGroup {
                places: places.collect(),
                name: kind.name,
                adapter_kind: kind.kind,
            }
        });
        let groups = groups.filter(|group| !group.places.is_empty()).collect();
        Ok(SyncPage {
            current,
            state: said(state).into(),
            unread: is_configured.then(|| self.unread()).flatten(),
            through,
            status: status.into(),
            groups,
        })
    }

    /// The devices whose files this one cannot read.
    fn unread(&self) -> Option<Message> {
        let raw = self.prefs().get(SYNC_UNREADABLE_LOGS_PREF_KEY).ok()?;
        let names = UnreadableLogs::names(raw.as_deref(), self.sync.event_log.device_id());
        let mut files = BTreeMap::<String, u32>::new();
        for name in names
            .iter()
            .filter_map(|it| LogFileName::from_filename(it).ok())
        {
            *files.entry(name.device_id.as_str().to_owned()).or_default() += 1;
        }
        let known = DeviceNamesRepo::new(self.sync.db);
        let sentences = files.into_iter().map(|(device, count)| {
            let name = known.get(&device).ok().flatten();
            said("filesUnread")
                .with("count", count)
                .with("device", Slot::Message(named(name, &device)))
        });
        sentences.fold(None, |said: Option<Message>, next| {
            Some(said.unwrap_or_default().then(next))
        })
    }

    /// `runs`: this device syncs through it, or is to and does not; none for any other.
    fn place(&self, row: &AccountRow, runs: Option<bool>) -> SyncPlaceRow {
        let name = &*row.account.display_name;
        let of_it = |word: &str| said(word).with("name", name);
        let (summary, note, choose) = match runs {
            None => (
                "targetOptionAvailable",
                "targetOtherNote",
                Some("targetUse"),
            ),
            Some(true) => ("targetOptionCurrent", "targetCurrentNote", None),
            Some(false) => (
                "targetOptionBroken",
                "targetBrokenNote",
                Some("targetRetry"),
            ),
        };
        let pin = self.sync.host_key_pin_of(&row.account.id);
        let pin = pin.unwrap_or_else(|refusal| {
            tracing::warn!(%refusal, "the confirmed fingerprint of a server cannot be read");
            None
        });
        let fingerprint = pin.and_then(|pin| pin.fingerprint).map(|fingerprint| {
            let words = said("sftpPinCurrentWithValue").with("fingerprint", fingerprint);
            words.into()
        });
        SyncPlaceRow {
            account_id: row.account.id.clone(),
            name: name.to_owned(),
            summary: said(summary).into(),
            note: of_it(note).into(),
            choose: choose.map(|label| SyncPlaceButton {
                label: of_it(label).into(),
                busy_label: of_it("targetUseBusy").into(),
            }),
            fingerprint,
        }
    }

    /// The devices that take part, read from the dataset now.
    pub async fn devices(&self) -> SyncDevices {
        let devices = match self.sync.devices().await {
            Ok(devices) => devices,
            Err(refusal) => return SyncDevices::unread(&refusal),
        };
        let others = devices.iter().filter(|it| !it.is_this_device).count();
        let status = match u32::try_from(others).unwrap_or(u32::MAX) {
            0 => said("devicesStatusNone"),
            count => said("devicesStatus").with("count", count),
        };
        SyncDevices {
            status: status.into(),
            failed: false,
            devices: devices.iter().map(|it| self.device(it)).collect(),
        }
    }

    fn device(&self, device: &DeviceSummary) -> SyncDeviceRow {
        // Of this one its own name, not the one in the dataset, which only the next round
        // brings there. That also holds where the name was taken away.
        let name = match device.is_this_device {
            true => local_device_name(&self.prefs()),
            false => device.name.clone(),
        };
        // "Unknown" for a dataset from before the stamp was written. Its content horizon is
        // no answer: it stands still where nothing happens, however often a device syncs.
        let seen = match &device.last_seen {
            _ if device.is_this_device => said("deviceThisOne"),
            Some(at) if DateTime::parse_from_rfc3339(at).is_ok() => {
                said("deviceLastSeen").with("when", moment(at))
            }
            _ => said("deviceLastSeenUnknown"),
        };
        let runs = said("deviceAppVersion").with("version", &*device.app_version);
        let facts = Message::from(seen).then(runs);
        SyncDeviceRow {
            id: device.id.clone(),
            name: named(name, &device.id),
            is_this_device: device.is_this_device,
            facts: match device.stale {
                true => facts.then(said("deviceStaleNote")),
                false => facts,
            },
            known_as: said("deviceIdFull").with("id", &*device.id).into(),
        }
    }

    /// The last rounds, the newest first.
    pub fn log(&self) -> SyncLogResult<Vec<SyncLogLine>> {
        let entries = SyncLogRepo::new(self.sync.db).list(MAX_LOG_ROWS)?;
        Ok(entries.into_iter().map(SyncLogLine::from).collect())
    }
}

/// A device by its `name`, or by its id where it has none.
fn named(name: Option<String>, id: &str) -> Message {
    let name = name.as_deref().map(str::trim);
    match name.filter(|name| !name.is_empty()) {
        Some(name) => words(name).into(),
        None => said("deviceUnnamed").with("id", short_id(id)).into(),
    }
}

impl SyncDevices {
    fn unread(refusal: &Refusal) -> Self {
        let failed = refusal.code != "not_configured";
        let status = match failed {
            true => said("devicesLoadFailed").with("message", refusal_said(refusal)),
            false => said("devicesNoTarget"),
        };
        Self {
            status: status.into(),
            failed,
            devices: Vec::new(),
        }
    }
}

impl From<SyncLogEntry> for SyncLogLine {
    fn from(entry: SyncLogEntry) -> Self {
        let count = |of: Option<u32>| of.unwrap_or(0).to_string();
        let is_compaction = entry.trigger == SyncTrigger::Compaction.as_str();
        let error = || entry.error.clone().unwrap_or_else(|| "?".to_owned());
        let counted = |sentence: Sentence| {
            sentence
                .with("pushed", count(entry.pushed_logs))
                .with("fetched", count(entry.fetched_logs))
                .with("applied", count(entry.applied))
        };
        let summary = match (entry.success, is_compaction) {
            // A round that failed altogether counted nothing.
            (false, false) if entry.pushed_logs.is_some() => {
                counted(said("protocolSummaryPartly")).with("error", error())
            }
            (false, _) => said("protocolSummaryFailure").with("error", error()),
            // A compaction counts the logs it removed as applied.
            (true, true) => said("protocolSummaryCompaction").with("deleted", count(entry.applied)),
            (true, false) => counted(said("protocolSummarySuccess")),
        };
        let took = entry.duration_ms;
        Self {
            id: entry.id,
            at: entry.recorded_at,
            success: entry.success,
            trigger: trigger_words(&entry.trigger).into(),
            summary: summary.into(),
            took: took.map(|ms| said("protocolDuration").with("ms", ms.to_string()).into()),
        }
    }
}

/// One a newer version wrote keeps its own word.
fn trigger_words(trigger: &str) -> Sentence {
    said(match trigger {
        "manual" => "protocolTriggerManual",
        "periodic" => "protocolTriggerPeriodic",
        "background" => "protocolTriggerBackground",
        "kick" => "protocolTriggerKick",
        "app_start" => "protocolTriggerAppStart",
        "app_exit" => "protocolTriggerAppExit",
        "compaction" => "protocolTriggerCompaction",
        _ => return words(trigger),
    })
}

#[cfg(test)]
#[path = "page_tests.rs"]
mod tests;
