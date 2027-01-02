//! Event-log applier — the consumer side of the event log.
//!
//! Integrates [`sync_core::EventEnvelope`]s, decoded by the caller
//! from a [`sync_core::LogFile`] or a snapshot's tail, into the local
//! SQLite cache. The pipeline is:
//!
//! ```text
//!   LogFile bytes ──► EventEnvelope[]
//!                     │
//!                     ▼  sort chronologically
//!                     │
//!                     ├─ skip envelopes from this device's id (we
//!                     │  already applied them when we minted them)
//!                     ├─ skip envelopes whose `id` is already in
//!                     │  sync_applied_events (idempotency)
//!                     │
//!                     ▼  dispatch on SyncEvent variant
//!                     │
//!         ┌───────────┼───────────────┐
//!         ▼           ▼               ▼
//!     events/      tasks/         color_labels/
//!     calendars    task_lists     settings (user_prefs)
//!         │           │               │
//!         └─ upsert helpers on LocalAdapter (`*_from_sync`)
//!         └─ idempotent INSERT OR DO UPDATE
//!         └─ record event_id in sync_applied_events
//! ```
//!
//! An `*Updated` event is merged field by field; where both sides changed the same
//! field, the conflict is recorded (DESIGN.md §19.3).
//!
//! ## What the applier does NOT do
//!
//! - **Cursor management.** Which files were fetched already is the
//!   orchestrator's business; the applier acts on the envelopes it is handed.
//! - **Snapshots** are [`crate::snapshot`]'s.
//! - **shortcut.*** event variants are defined, but nothing emits them. They log a
//!   debug line and change nothing, so a dataset from a later Aperio does not
//!   break this one.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use adapter_local::LocalAdapter;
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::{Map, Value};
use sync_core::{
    AccountPayload, CredentialPayload, DeviceId, EventEnvelope, EventPayload, IdPayload,
    PluginPayload, RowKey, SettingsPayload, Snapshot, SyncError, SyncEvent, SyncResult,
};
use tracing::{debug, warn};

use cal_core::spawn::{note_moves, note_other_side};
use cal_core::task_diff::TaskField;

use crate::changed::{changed, together};
use crate::held::{gone_in, leave, links_of, unlink, Held, HeldRow};
use crate::{
    ConflictKind, NewConflict, RowClock, RowWrite, SecretSlot, SecretStore, SnapshotAccount,
    StoreError, SyncStore,
};

/// Fields the merge path treats as metadata — never user-surfaced
/// as conflicts. `updated_at` and `created_at` diverge mechanically
/// every time someone edits the row; `etag` is the remote
/// provider's bookkeeping. Showing the user a "your `etag` differs
/// from their `etag`" dialog would be noise. An event's `ical_uid` is set
/// once at the create and nobody edits it: a row that lacks it here takes the
/// one another device sends, and that is never a question for the user.
pub(crate) const METADATA_FIELDS: &[&str] = &["updated_at", "created_at", "etag", "ical_uid"];

/// The field of a task that holds where its days were moved from.
pub(crate) const MOVED_FROM: &str = "moved_from";

/// Round-trip a `recurrence` field value through its typed model so two
/// semantically-identical recurrences that serialize differently compare equal.
/// The §9.12 `#[serde(default)]` axes (anchor/placement/fixed_dates) are always
/// emitted by the current model but omitted by older payloads; without this,
/// "default present" vs "absent" raises a spurious conflict. Returns the value
/// unchanged if it can't be parsed as the expected type (so a genuinely
/// malformed/foreign value still compares by its raw form).
///
/// An event's rule from a build before 0.3.0 carries the series' zone
/// (`tzid`, see [`lift_rule_zone`]), as a conflict recorded then still does.
/// It stays part of the rule here, compared by the clock it names like the
/// event's zones ([`same_zone_clock`]), so a stored conflict over the zone
/// alone stays a conflict.
fn canonicalize_recurrence(kind: ConflictKind, value: &Value) -> Value {
    let canon = match kind {
        ConflictKind::Task => {
            serde_json::from_value::<Option<cal_core::TaskRecurrence>>(value.clone())
                .ok()
                .and_then(|r| serde_json::to_value(r).ok())
        }
        ConflictKind::Event => {
            serde_json::from_value::<Option<cal_core::EventRecurrence>>(value.clone())
                .ok()
                .and_then(|r| serde_json::to_value(r).ok())
                .map(|mut canon| {
                    let rule_zone = value.get("tzid").and_then(Value::as_str);
                    if let (Some(rule), Some(zone)) =
                        (canon.as_object_mut(), series_clock_name(rule_zone))
                    {
                        rule.insert("tzid".to_string(), Value::String(zone));
                    }
                    canon
                })
        }
        _ => None,
    };
    canon.unwrap_or_else(|| value.clone())
}

/// The event fields that hold a zone (DESIGN-event-time-zone.md, T1).
const ZONE_FIELDS: &[&str] = &["tzid", "end_tzid"];

/// Whether two values of an event's zone field name the same clock
/// (DESIGN-series-time-zone.md, stage 14; 120a): every name of UTC and none
/// are one clock, and an alias is its zone (`Asia/Calcutta` is
/// `Asia/Kolkata`). Two devices that spell one clock differently raise no
/// conflict. A name tzdata does not know stays as written, so two different
/// unknown names still conflict. The rule is a series' clock's, and every
/// event's zone is read on it (DESIGN-event-time-zone.md, T3).
fn same_zone_clock(local: &Value, remote: &Value) -> bool {
    match (local, remote) {
        (Value::String(_) | Value::Null, Value::String(_) | Value::Null) => {
            series_clock_name(local.as_str()) == series_clock_name(remote.as_str())
        }
        _ => local == remote,
    }
}

/// Moves a zone written in the rule onto the event
/// (DESIGN-event-time-zone.md, T1).
///
/// Builds before 0.3.0 kept a series' zone in its rule (`recurrence.tzid`)
/// and wrote no zone on the event; their envelopes still stand in the log.
/// The rule's zone becomes the zone of the start and of the end: only a
/// series had a zone, and its end ran on its start's clock. Such an event
/// whose rule names no zone, or that has no rule, has none: every envelope
/// writes the whole event, and one with a `recurrence` but no `tzid` is
/// theirs. A rule's zone that a conflict hands back lands on the event the
/// same way. Anything else stays as it is.
pub fn lift_rule_zone(event: &mut Value) {
    let Some(fields) = event.as_object_mut() else {
        return;
    };
    let rule_zone = fields
        .get_mut("recurrence")
        .and_then(Value::as_object_mut)
        .and_then(|rule| rule.remove("tzid"));
    if let Some(zone) = rule_zone {
        fields.insert("tzid".to_string(), zone.clone());
        fields.insert("end_tzid".to_string(), zone);
    } else if fields.contains_key("recurrence") && !fields.contains_key("tzid") {
        fields.insert("tzid".to_string(), Value::Null);
        fields.insert("end_tzid".to_string(), Value::Null);
    }
}

/// An event with `field` set to `value`, as a conflict's resolution takes
/// the other device's side. A rule recorded by a build before 0.3.0 brings
/// its zone onto the event ([`lift_rule_zone`]). Such a record is known by a
/// zone in either side's rule (`recorded_local` is this device's side as the
/// conflict stored it): that build left the zone out of a rule without one,
/// so taking a rule without a zone, or no rule, leaves the event without a
/// zone, as taking it did there.
pub fn take_remote_event_field(
    event: &cal_core::Event,
    field: &str,
    recorded_local: Option<&str>,
    value: &Value,
) -> serde_json::Result<cal_core::Event> {
    let names_rule_zone = |side: &Value| side.get("tzid").is_some();
    let older_record = field == "recurrence"
        && (names_rule_zone(value)
            || recorded_local
                .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
                .is_some_and(|local| names_rule_zone(&local)));
    let mut row = serde_json::to_value(event)?;
    if let Some(fields) = row.as_object_mut() {
        if older_record {
            // The zones come from the rule taken, or there are none.
            fields.remove("tzid");
            fields.remove("end_tzid");
        }
        fields.insert(field.to_string(), value.clone());
    }
    lift_rule_zone(&mut row);
    serde_json::from_value(row)
}

/// Where the device that sent the task `patch` had moved the day `field` from, as JSON.
/// `None` for any other field, and for a day it chose.
fn moved_there(kind: ConflictKind, field: &str, patch: &Map<String, Value>) -> Option<String> {
    let day = match (kind, field) {
        (ConflictKind::Task, "scheduled_date") => "scheduled",
        (ConflictKind::Task, "deadline_date") => "deadline",
        _ => return None,
    };
    let moved = patch.get("moved_from")?.get(day)?;
    (!moved.is_null()).then(|| moved.to_string())
}

/// A task with `field` set to `value`, as a conflict's resolution takes the
/// other device's side. With a day comes where that device had moved it from
/// (`moved`, [`NewConflict::remote_moved`]): its repeat goes on as it would there.
pub fn take_remote_task_field(
    task: &cal_core::Task,
    field: &str,
    value: &Value,
    moved: Option<&str>,
) -> serde_json::Result<cal_core::Task> {
    let mut row = serde_json::to_value(task)?;
    if let Some(fields) = row.as_object_mut() {
        fields.insert(field.to_string(), value.clone());
    }
    let mut taken: cal_core::Task = serde_json::from_value(row)?;
    let day = match field {
        "scheduled_date" => Some(TaskField::ScheduledDate),
        "deadline_date" => Some(TaskField::DeadlineDate),
        _ => None,
    };
    match day {
        Some(day) => {
            let moved = moved.map(serde_json::from_str).transpose()?;
            note_other_side(&mut taken, task, day, moved);
        }
        None => note_moves(&mut taken, task),
    }
    Ok(taken)
}

/// The clock a stored series zone names, spelled once: `None` for every name
/// of UTC and for none, the canonical zone for a name tzdata knows, and the
/// name as written for one it does not.
fn series_clock_name(tzid: Option<&str>) -> Option<String> {
    let tzid = tzid?;
    match cal_core::canonical_zone(tzid) {
        Some("Etc/UTC" | "Etc/GMT") => None,
        Some(zone) => Some(zone.to_string()),
        None => Some(tzid.to_string()),
    }
}

/// Whether a STORED conflict is still a genuine field difference under the
/// CURRENT comparison rules. The live merge path (below) already skips metadata
/// fields and canonicalizes `recurrence` before raising a conflict — but it only
/// guards NEW envelopes, so a conflict RECORDED by an older build (before those
/// rules existed) lingers in `sync_conflicts` forever even after the user
/// updates. This is the retroactive counterpart: `false` means the stored
/// conflict is spurious under today's rules and can be auto-resolved. Mirrors the
/// exact predicates the merge loop uses, so the two never disagree.
pub fn conflict_still_genuine(
    kind: ConflictKind,
    field: &str,
    local: &Value,
    remote: &Value,
) -> bool {
    if METADATA_FIELDS.contains(&field) {
        return false;
    }
    if field == "recurrence" {
        return canonicalize_recurrence(kind, local) != canonicalize_recurrence(kind, remote);
    }
    if kind == ConflictKind::Event && ZONE_FIELDS.contains(&field) {
        return !same_zone_clock(local, remote);
    }
    local != remote
}

/// Per-call summary the applier hands back so callers (the sync
/// scheduler, settings dialog "Reapply log" actions, tests) can
/// surface what happened without grovelling through tracing
/// output.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ApplyReport {
    /// Envelopes whose `event` actually wrote to SQLite.
    pub applied: usize,
    /// Envelopes whose `device_id` matched the local one — we
    /// minted them and applied them at write time, so the
    /// loopback pass through the applier is a no-op.
    pub skipped_own: usize,
    /// Envelopes whose `id` was already in
    /// `sync_applied_events`. Re-fetches and overlapping log
    /// files both end up here.
    pub skipped_already_applied: usize,
    /// Variants we don't have a handler for (shortcut.*). Logged at
    /// debug.
    pub skipped_unsupported: usize,
    /// Envelopes older than their row's clock (`sync_row_clock`): a newer
    /// change already reached the row, so this one does not win — a change
    /// written offline and uploaded late, or a grown file fetched again
    /// (DESIGN-sync-snapshot-coverage.md).
    pub skipped_older: usize,
    /// Per-envelope failures. Doesn't sink the run — we keep
    /// applying the remaining envelopes; a single bad row
    /// shouldn't strand a 1000-row log file. The number here
    /// signals whether we should warn the user that some data
    /// didn't make it.
    pub failed: usize,
    /// The `user_prefs` keys this pass actually wrote (DESIGN.md §19.2.1
    /// settings). Named rather than counted, because the frontend needs to
    /// know WHICH setting arrived: a running app holds these in memory and
    /// would otherwise show a value another device has already changed until
    /// the next launch. Empty for the overwhelming majority of rounds.
    pub settings_keys: Vec<String>,
    /// Whether this pass wrote anything day-marker shaped — the vocabulary or
    /// a day's log. A flag rather than a list of ids because every reader of
    /// this data reads all of it: the vocabulary is a handful of rows and a
    /// view's summaries come from one range query, so "something moved" is the
    /// whole of what a frontend needs to act.
    ///
    /// Same reason as `settings_keys`: both frontends hold this in memory, and
    /// without the signal a day ticked on the phone would sit in SQLite while
    /// the desktop went on showing an unmarked day until the next launch.
    pub day_markers_touched: bool,
    /// Whether this pass wrote reminders somebody keeps of a provider's event only in
    /// Aperio. They ring, and what is planned was read without them.
    pub reminders_touched: bool,
    /// Field-level conflicts the applier wrote into
    /// `sync_conflicts` during this pass (DESIGN.md §19.3).
    /// Surfaced through `SyncRoundReport` so the scheduler can
    /// fire a §19.9 system notification when the count goes up
    /// in a single round — the user shouldn't have to
    /// rediscover unresolved conflicts by checking the status
    /// indicator after a quiet sync.
    pub conflicts: usize,
    /// Whether an edit brought a row back that had gone with what it was in: it came with the
    /// values the other device had, and newer ones may have been through here before. Only a
    /// catch-up puts them in again.
    pub brought_older: bool,
}

/// What [`EventLogApplier::without_deleted`] leaves of a change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Left {
    Whole,
    /// It names one thing less.
    Less,
    /// It is in something that is deleted, and went along.
    Nothing,
}

/// The applier itself.
pub struct EventLogApplier {
    /// Local store seam — idempotency (`sync_applied_events`), conflict
    /// recording, settings, accounts and remote-plugin announcements.
    store: Arc<dyn SyncStore>,
    /// Credential store seam — used by the `credential.set` handler to
    /// write synced secrets into the platform keychain.
    secrets: Arc<dyn SecretStore>,
    /// Reference to the local adapter so we can call its
    /// `*_from_sync` upsert helpers. Wrapped in `Arc` because the
    /// applier is constructed once and held by the sync scheduler.
    adapter: Arc<LocalAdapter>,
    /// This device's id. Envelopes carrying this id originated
    /// here and have already been applied locally during their
    /// emit — skipping them in the applier prevents re-running
    /// the same insert.
    local_device_id: DeviceId,
    /// Per-batch conflict counter. Reset to 0 on
    /// entry to `apply_envelopes`; bumped by `merge_fields` on
    /// every successful `repo.record(...)`. Read into the
    /// `ApplyReport` before returning.
    ///
    /// Interior mutability via `AtomicUsize` lets `merge_fields`
    /// stay `&self`, avoiding a refactor of the whole apply
    /// dispatch to thread mutable counters through. The
    /// `InFlightGuard` on the orchestrator guarantees only one
    /// `apply_envelopes` runs at a time, so the relaxed
    /// ordering is sufficient — we don't actually rely on
    /// cross-thread synchronisation.
    pending_conflicts: std::sync::atomic::AtomicUsize,
}

impl EventLogApplier {
    pub fn new(
        store: Arc<dyn SyncStore>,
        secrets: Arc<dyn SecretStore>,
        adapter: Arc<LocalAdapter>,
        local_device_id: DeviceId,
    ) -> Self {
        Self {
            store,
            secrets,
            adapter,
            local_device_id,
            pending_conflicts: std::sync::atomic::AtomicUsize::new(0),
        }
    }

    /// Where the secrets it applies go.
    pub fn secrets(&self) -> &dyn SecretStore {
        self.secrets.as_ref()
    }

    /// Apply a batch of envelopes. The caller can hand in
    /// envelopes from any source (one log file, several, or a
    /// snapshot's appended tail) — the applier sorts them by
    /// (timestamp, id) before dispatching, so the same input set
    /// produces the same final state regardless of source order.
    pub fn apply_envelopes(&self, envelopes: Vec<EventEnvelope>) -> SyncResult<ApplyReport> {
        self.apply_round(envelopes, &PassContext::default())
    }

    /// [`Self::apply_envelopes`] for a pass more is known of.
    pub fn apply_round(
        &self,
        envelopes: Vec<EventEnvelope>,
        context: &PassContext,
    ) -> SyncResult<ApplyReport> {
        self.apply_envelopes_inner(envelopes, false, context)
    }

    /// The catch-up (DESIGN-sync-snapshot-coverage.md, Toni 2026-10-30): a
    /// device whose record is not exact takes every event again — its own
    /// included, already-applied ones included — and a change wins only
    /// where it is newer than its row, without a conflict: what the row
    /// holds is either the same change or a newer one. Nothing is reset, and
    /// a row an old snapshot upsert reverted gets its newer change back.
    ///
    /// This device's own changes count as applied: its rows hold them. An
    /// applied change is weighed again only against a known time. A row no
    /// change has stamped yet (its clock came with this version, and its
    /// table keeps no `updated_at`) holds this change or a newer one, maybe
    /// from a file already gone: it stays as it is and its clock goes just
    /// past the change — until the catch-up itself changes the row.
    ///
    /// Not one of this device's own changes that is not on the remote yet,
    /// though ([`PassContext`]): the peers will take it, so it is weighed as
    /// they will weigh it (review round 3 of #130).
    pub fn catch_up_envelopes(
        &self,
        envelopes: Vec<EventEnvelope>,
        context: &PassContext,
    ) -> SyncResult<ApplyReport> {
        self.apply_envelopes_inner(envelopes, true, context)
    }

    /// Takes away what `snapshot` says is deleted or empty: only its rows go over this device's.
    /// A list goes with what is in it, and that comes back with it ([`Self::weigh_held`]).
    pub fn clear(&self, snapshot: &Snapshot, held: &Held) -> SyncResult<()> {
        let merge = Merge {
            clock: None,
            quiet: true,
        };
        for event in gone_in(snapshot, held)? {
            let envelope = EventEnvelope::new(self.local_device_id.clone(), event);
            self.apply_one(&envelope, &merge)?;
        }
        Ok(())
    }

    /// Weighs what this device `held` against the dataset it took in since, of which `known`
    /// are the rows. What changed here later stands here again, field by field where the others
    /// take it so, what was deleted there later is deleted here, and the answer is what the other
    /// devices are to hear: that, and what the dataset knows nothing of, each dated as it
    /// changed. Where nobody knows when a row changed here, the dataset's stays.
    ///
    /// Everything told is taken in here too, so this device holds what the others will.
    pub fn weigh_held(
        &self,
        held: Held,
        known: &HashSet<RowKey>,
    ) -> SyncResult<Vec<EventEnvelope>> {
        let mut told = Vec::new();
        // What is there again, with the time it was gone since.
        let mut back: HashMap<RowKey, DateTime<Utc>> = HashMap::new();
        for HeldRow { mut change, clock } in held.0 {
            let at = clock.as_ref().map(|clock| clock.changed);
            let key = change.row_key();
            let is_known = key.as_ref().is_some_and(|key| known.contains(key));
            let is_gone = change.is_delete();
            if !is_known && is_gone {
                continue;
            }
            let time = self.row_time(key.as_ref(), &change)?;
            if is_known && !time.deleted {
                if let Some(fields) = self.weigh_fields(&change, clock, time.clock.as_ref())? {
                    told.extend(fields);
                    continue;
                }
            }
            let is_there = match &change {
                SyncEvent::SectionCreated(row) => self.section_exists(&row.id)?,
                _ => time.present,
            };
            // It went with what it is in, and that is back.
            let links = links_of(&change).into_iter();
            let links = links.filter(|link| link.goes_along);
            let went = links.filter_map(|link| back.get(&link.row).copied()).max();
            let left = self.without_deleted(&mut change)?;
            let mut envelope = EventEnvelope::new(self.local_device_id.clone(), change);
            // Of a row without a time every change anybody knows of is newer.
            envelope.timestamp = at.unwrap_or(DateTime::UNIX_EPOCH);
            if let Some(went) = went {
                // Dated before the deletion it would go again wherever that is taken in later.
                let after = went + chrono::Duration::microseconds(1);
                envelope.timestamp = envelope.timestamp.max(after);
            }
            if is_known {
                let since = match time.deleted {
                    true => time.written,
                    false => time.changed,
                };
                let is_newer = at.is_some_and(|at| since.is_none_or(|since| at > since));
                if !is_newer {
                    if time.deleted && !is_gone {
                        self.delete_here(key.as_ref(), &envelope)?;
                    }
                    if time.deleted || is_gone || is_there || went.is_none() {
                        continue;
                    }
                    envelope.timestamp = envelope.timestamp.max(since.unwrap_or_default());
                }
            }
            if left == Left::Nothing {
                continue;
            }
            // What does not fit in here, in something that went along, would not there either.
            let context = PassContext::of_unpushed([envelope.id.clone()]);
            let weighed = self.catch_up_envelopes(vec![envelope.clone()], &context)?;
            if weighed.applied == 0 {
                continue;
            }
            if let (Some(key), true) = (key, time.deleted || !is_there) {
                let since = time.written.filter(|_| time.deleted).or(went);
                back.insert(key, since.unwrap_or(envelope.timestamp));
            }
            told.push(envelope);
        }
        Ok(told)
    }

    /// Weighs a row this device held, as `change` makes it, against the one the dataset has, and
    /// answers what the others are to hear of it. None where that has none, or where such a row
    /// goes over another as a whole.
    fn weigh_fields(
        &self,
        change: &SyncEvent,
        ours: Option<RowClock>,
        theirs: Option<&RowClock>,
    ) -> SyncResult<Option<Vec<EventEnvelope>>> {
        let (kind, updated): (_, fn(EventPayload) -> SyncEvent) = match change {
            SyncEvent::EventCreated(_) => (ConflictKind::Event, SyncEvent::EventUpdated),
            SyncEvent::TaskCreated(_) => (ConflictKind::Task, SyncEvent::TaskUpdated),
            SyncEvent::TaskListCreated(_) => (ConflictKind::TaskList, SyncEvent::TaskListUpdated),
            SyncEvent::CalendarCreated(_) => (ConflictKind::Calendar, SyncEvent::CalendarUpdated),
            SyncEvent::ColorLabelCreated(_) => {
                (ConflictKind::ColorLabel, SyncEvent::ColorLabelUpdated)
            }
            _ => return Ok(None),
        };
        let mut change = change.clone();
        let mut left_out = vec!["id", MOVED_FROM];
        left_out.extend(METADATA_FIELDS);
        for link in links_of(&change) {
            let clock = self.store.row_clock(&link.row).map_err(store_to_sync)?;
            if !clock.is_some_and(|clock| clock.deleted) {
                continue;
            }
            match link.goes_along {
                // The dataset's stands somewhere else, and stays there.
                true => left_out.extend(together(kind, link.field)),
                false => unlink(&mut change, link.field),
            }
        }
        let (SyncEvent::EventCreated(held)
        | SyncEvent::TaskCreated(held)
        | SyncEvent::TaskListCreated(held)
        | SyncEvent::CalendarCreated(held)
        | SyncEvent::ColorLabelCreated(held)) = change
        else {
            return Ok(None);
        };
        let there = self.row_of(kind, &held.id)?;
        let (Some(Value::Object(there)), Value::Object(here)) = (there, &held.fields) else {
            return Ok(None);
        };
        // Of a row without a time every change anybody knows of is newer.
        let Some(ours) = ours else {
            return Ok(Some(Vec::new()));
        };
        let names: BTreeSet<&String> = here.keys().chain(there.keys()).collect();
        let mut later: BTreeMap<DateTime<Utc>, Vec<String>> = BTreeMap::new();
        for name in names {
            let at = ours.time_of(name);
            // Of a field nobody here knows the time of, the dataset's stays as well.
            let is_newer =
                at > DateTime::UNIX_EPOCH && theirs.is_none_or(|theirs| at > theirs.time_of(name));
            if is_newer && !left_out.contains(&name.as_str()) {
                later.entry(at).or_default().push(name.clone());
            }
        }
        let differs = changed(kind, &there, here);
        let mut told = Vec::new();
        for (at, names) in later {
            if !names.iter().any(|name| differs.contains(name)) {
                continue;
            }
            let row = |mut fields: Value| {
                // The stamp of the row is that of its newest change, which may be another one: it
                // would pass for the time of every field.
                if let Some(stamp) = fields.get_mut("updated_at") {
                    let written = serde_json::from_value::<DateTime<Utc>>(stamp.clone());
                    if written.is_ok_and(|written| written > at) {
                        *stamp = serde_json::json!(at);
                    }
                }
                let changed = Some(names.clone());
                let row = EventPayload::new(held.id.clone(), fields);
                updated(EventPayload { changed, ..row })
            };
            let event = row(held.fields.clone());
            let mut envelope = EventEnvelope::new(self.local_device_id.clone(), event);
            envelope.timestamp = at;
            let context = PassContext::of_unpushed([envelope.id.clone()]);
            let weighed = self.catch_up_envelopes(vec![envelope.clone()], &context)?;
            if weighed.applied == 0 {
                continue;
            }
            // The rest of it as it stands now.
            if let Some(now) = self.row_of(kind, &held.id)? {
                envelope.event = row(now);
            }
            told.push(envelope);
        }
        Ok(Some(told))
    }

    /// The row as it is told, where there is one.
    fn row_of(&self, kind: ConflictKind, id: &str) -> SyncResult<Option<Value>> {
        fn told<R: Serialize>(row: cal_core::Result<Option<R>>) -> SyncResult<Option<Value>> {
            let row = row.map_err(core_to_sync)?;
            Ok(row.as_ref().map(serde_json::to_value).transpose()?)
        }
        match kind {
            ConflictKind::Event => told(self.adapter.get_event_by_id(id)),
            ConflictKind::Task => told(self.adapter.get_task_by_id(id)),
            ConflictKind::TaskList => told(self.adapter.get_task_list_by_id(id)),
            ConflictKind::Calendar => told(self.adapter.get_calendar_by_id(id)),
            ConflictKind::ColorLabel => told(self.adapter.get_color_label_by_id(id)),
        }
    }

    /// The secrets of this device's accounts of which it knows when they changed, to weigh
    /// beside what it [holds](Held).
    pub fn held_secrets(&self) -> SyncResult<Vec<HeldSecret>> {
        let clocks = self.store.row_clocks().map_err(store_to_sync)?;
        let held = clocks.into_iter().filter_map(|(key, clock)| {
            let (account, slot) = match key.kind {
                "credential" if clock.changed > DateTime::UNIX_EPOCH => key.id.rsplit_once('/')?,
                _ => return None,
            };
            let (account, slot) = (account.to_owned(), SecretSlot::syncable_from_wire(slot)?);
            // Of one that is not here its time says nothing.
            self.secrets.retrieve(&account, slot).ok()?;
            let at = clock.changed;
            Some(HeldSecret {
                key,
                account,
                slot,
                at,
            })
        });
        Ok(held.collect())
    }

    /// Puts back every secret that changed here later than in the dataset this device took in
    /// since, with the time it changed. Answers their accounts, of which the others are to hear.
    /// Only what the dataset has `written_over` is put back: an adapter may have renewed one of
    /// the others meanwhile, and the old one may be worth nothing any more.
    pub fn weigh_secrets(
        &self,
        held: &[HeldSecret],
        written_over: &[WrittenOver],
    ) -> SyncResult<Vec<String>> {
        let mut told = Vec::new();
        for held in held {
            let clock = self.store.row_clock(&held.key).map_err(store_to_sync)?;
            if clock.is_some_and(|clock| clock.changed >= held.at) {
                continue;
            }
            let mut over = written_over.iter();
            let over = over.find(|it| it.account == held.account && it.slot == held.slot);
            if let Some(WrittenOver { before, .. }) = over {
                let stored = self.secrets.store(&held.account, held.slot, before);
                if let Err(err) = stored {
                    warn!(?err, account_id = %held.account, "could not put a credential back");
                    continue;
                }
            }
            let write = RowWrite::Whole;
            let dated = self.store.advance_row_clock(&held.key, held.at, write);
            dated.map_err(store_to_sync)?;
            told.push(held.account.clone());
        }
        Ok(told)
    }

    /// Deletes a row the dataset deleted after it changed here.
    fn delete_here(&self, key: Option<&RowKey>, held: &EventEnvelope) -> SyncResult<()> {
        let Some(event) = key.and_then(RowKey::deletion) else {
            return Ok(());
        };
        let deletion = EventEnvelope {
            event,
            ..held.clone()
        };
        let merge = Merge {
            clock: None,
            quiet: true,
        };
        self.apply_one(&deletion, &merge).map(|_| ())
    }

    /// Takes out of `change` what it names and the dataset deleted.
    fn without_deleted(&self, change: &mut SyncEvent) -> SyncResult<Left> {
        let mut left = Left::Whole;
        for link in links_of(change) {
            let clock = self.store.row_clock(&link.row).map_err(store_to_sync)?;
            if !clock.is_some_and(|clock| clock.deleted) {
                continue;
            }
            match (link.goes_along, self.edited_here(change)?) {
                (false, _) => unlink(change, link.field),
                (true, None) => return Ok(Left::Nothing),
                // It was moved there, and stands somewhere else here. It stays where it is, with
                // what else was changed of it.
                (true, Some((kind, here))) => leave(change, &together(kind, link.field), &here),
            }
            left = Left::Less;
        }
        Ok(left)
    }

    /// The row that is here, of a `change` that edits it field by field.
    fn edited_here(&self, change: &SyncEvent) -> SyncResult<Option<(ConflictKind, Value)>> {
        let (kind, row) = match change {
            SyncEvent::EventUpdated(row) => (ConflictKind::Event, row),
            SyncEvent::TaskUpdated(row) => (ConflictKind::Task, row),
            SyncEvent::TaskListUpdated(row) => (ConflictKind::TaskList, row),
            _ => return Ok(None),
        };
        Ok(self.row_of(kind, &row.id)?.map(|here| (kind, here)))
    }

    fn apply_envelopes_inner(
        &self,
        mut envelopes: Vec<EventEnvelope>,
        catch_up: bool,
        context: &PassContext,
    ) -> SyncResult<ApplyReport> {
        // Reset the per-pass conflict counter. `merge_fields`
        // bumps it on every recorded conflict; we fold the final
        // value into the report below.
        self.pending_conflicts
            .store(0, std::sync::atomic::Ordering::Relaxed);
        // Chronological order. ULID-prefixed ids sort
        // lexicographically by timestamp too — so the secondary
        // key is just for ties at the same wall-clock moment.
        envelopes.sort_by(|a, b| a.timestamp.cmp(&b.timestamp).then_with(|| a.id.cmp(&b.id)));

        let mut report = ApplyReport::default();
        // A change may be older than what it needs: a list renamed today is told as of today by
        // the device that brings it into a dataset, and its task as of last week. So what fails
        // is weighed again after the others, for as long as that gets one in. By then the heading
        // it stands under may be deleted: it comes in without.
        loop {
            let before = envelopes.len();
            let mut failed = Vec::new();
            for env in envelopes {
                if let Err(err) = self.weigh(&env, catch_up, context, &mut report) {
                    failed.push((env, err));
                }
            }
            let mut fits_better = false;
            for (env, _) in &mut failed {
                fits_better |= self.without_deleted(&mut env.event)? == Left::Less;
            }
            if failed.is_empty() || failed.len() == before && !fits_better {
                for (mut env, err) in failed {
                    // What it is in was deleted, and nobody can bring it in any more: the device
                    // that brings that back tells anew of everything in it. So this counts as
                    // taken, or its file would stay for good. Not where a file did not read: that
                    // may have brought it back.
                    let gone = self.without_deleted(&mut env.event)? == Left::Nothing;
                    if gone && !context.has_gaps {
                        report.skipped_older += 1;
                        self.mark_applied(&env.id)?;
                        continue;
                    }
                    warn!(
                        event_id = %env.id,
                        device_id = %env.device_id,
                        ?err,
                        "failed to apply envelope; skipping",
                    );
                    report.failed += 1;
                }
                break;
            }
            envelopes = failed.into_iter().map(|(env, _)| env).collect();
        }
        // Fold the per-pass conflict counter into the report so
        // the orchestrator can decide whether to fire a §19.9
        // system notification after the round.
        report.conflicts = self
            .pending_conflicts
            .load(std::sync::atomic::Ordering::Relaxed);
        Ok(report)
    }

    /// Applies `env` where it is newer than its row, and counts in `report` what became of it.
    /// An error is that of a change that did not fit in, and is not counted.
    fn weigh(
        &self,
        env: &EventEnvelope,
        catch_up: bool,
        context: &PassContext,
        report: &mut ApplyReport,
    ) -> SyncResult<()> {
        let own = env.device_id == self.local_device_id;
        if own && !catch_up {
            report.skipped_own += 1;
            return Ok(());
        }
        let applied = match self.is_already_applied(&env.id) {
            Ok(true) if !catch_up => {
                report.skipped_already_applied += 1;
                return Ok(());
            }
            // Our own change is in our rows: held, as the compactor
            // counts it (review round 2 of #130) — unless it is not on
            // the remote yet. A snapshot this pass applied may have put
            // an older value back, and the peers will take the change:
            // it is weighed as they will weigh it (review round 3).
            Ok(applied) => !context.unpushed.contains(&env.id) && (applied || own),
            Err(err) => {
                warn!(
                    event_id = %env.id,
                    ?err,
                    "could not check sync_applied_events; skipping envelope",
                );
                report.failed += 1;
                return Ok(());
            }
        };

        // The row's time. An older change does not win: a whole-row
        // write or a create is skipped behind any newer change, a delete
        // only behind a newer whole-row write, and a field merge weighs
        // it as the row's time — but stays out of a row that was written
        // here and is gone: it was deleted, and an edit does not bring it
        // back on the device that deleted it.
        let key = env.event.row_key();
        let RowTime {
            clock,
            changed,
            written,
            deleted,
            present,
            absent,
            container_gone,
            seeded,
        } = match self.row_time(key.as_ref(), &env.event) {
            Ok(time) => time,
            Err(err) => {
                warn!(event_id = %env.id, ?err, "could not read the row's time; skipping envelope");
                report.failed += 1;
                return Ok(());
            }
        };
        let write = RowWrite::of(&env.event);
        let whole = !matches!(write, RowWrite::Fields(_));
        // A row whose clock is only seeded is still of unknown time, in
        // this pass and in a later one (review round 5 of #130).
        if applied && (changed.is_none() || seeded) {
            // A row of unknown time keeps what it holds: this change or
            // a newer one. Its clock goes just past the change, so the
            // change itself, met again in a later pass or by a device
            // taking a snapshot of this row, does not win over it. A row
            // that is missing was deleted after it; one still there after
            // a delete was made again (review round 4 of #130). But a
            // task or appointment whose list, calendar or parent task is
            // gone too may have been taken along: not deleted itself, so
            // an edit moving it elsewhere still applies (review round 5).
            // One said again without a time ([`EventLogWriter::repeat`]) tells
            // none of the row either: the next one like it is no older.
            if let Some(key) = key.filter(|_| env.timestamp > DateTime::UNIX_EPOCH) {
                let seed = match (present, write) {
                    (false, RowWrite::Delete) => RowWrite::Delete,
                    (false, _) if container_gone => RowWrite::Whole,
                    (false, _) => RowWrite::Delete,
                    (true, RowWrite::Delete) => RowWrite::Whole,
                    (true, write) => write,
                };
                let past = env.timestamp + chrono::Duration::microseconds(1);
                if let Err(err) = self.store.seed_row_clock(&key, past, seed) {
                    warn!(event_id = %env.id, ?err, "couldn't seed the row's clock");
                }
            }
            report.skipped_already_applied += 1;
            return Ok(());
        }
        // Which of its fields are older, the merge says.
        let older = if env.event.is_delete() {
            written.is_some_and(|at| at > env.timestamp)
        } else if whole {
            changed.is_some_and(|at| at > env.timestamp)
        } else {
            absent && deleted
        };
        if older {
            report.skipped_older += 1;
            // Recorded, so a re-fetch does not weigh it again.
            if let Err(err) = self.mark_applied(&env.id) {
                warn!(event_id = %env.id, ?err, "couldn't record an older envelope as applied");
            }
            return Ok(());
        }

        match self.apply_one(
            env,
            &Merge {
                clock: clock.clone(),
                quiet: catch_up,
            },
        ) {
            Ok(true) => {
                if let Some(key) = key {
                    let next = RowClock::of(env.timestamp, write);
                    let next = clock.filter(|_| !whole).map_or_else(
                        || next.clone(),
                        // What the row's own stamp says of the other fields, no clock may know.
                        |clock| clock.joined(&next),
                    );
                    if let Err(err) = self.store.advance_row_clocks(&[(key, next)]) {
                        warn!(event_id = %env.id, ?err, "couldn't advance the row's clock");
                    }
                }
                // Mark as applied. If marking itself fails we
                // log + count as `failed` so callers know to
                // raise a "sync state inconsistent" alert —
                // re-running the applier would re-apply the
                // event, which our handlers tolerate (idempotent
                // upserts) but it's still worth visibility.
                if let Err(err) = self.mark_applied(&env.id) {
                    warn!(
                        event_id = %env.id,
                        ?err,
                        "applied envelope but couldn't write idempotency row",
                    );
                    report.failed += 1;
                } else {
                    report.applied += 1;
                    report.brought_older |= absent;
                    // Remember the key of a settings write. Collected
                    // here rather than inside the handler so the dispatch
                    // keeps its plain `Ok(bool)` shape, and only for
                    // envelopes that actually landed — an event that was
                    // skipped or failed changed nothing to re-read.
                    if let SyncEvent::SettingsUpdated(payload) = &env.event {
                        report.settings_keys.push(payload.key.clone());
                    }
                    if matches!(
                        &env.event,
                        SyncEvent::DayMarkerWritten(_)
                            | SyncEvent::DayMarkerDeleted(_)
                            | SyncEvent::DayLogSet(_)
                    ) {
                        report.day_markers_touched = true;
                    }
                    if matches!(
                        &env.event,
                        SyncEvent::EventLocalRemindersSet(_) | SyncEvent::TaskLocalRemindersSet(_)
                    ) {
                        report.reminders_touched = true;
                    }
                }
            }
            Ok(false) => {
                report.skipped_unsupported += 1;
            }
            Err(err) => return Err(err),
        }
        Ok(())
    }

    /// Dispatch one envelope to its variant handler. Returns
    /// `Ok(true)` when something was actually applied,
    /// `Ok(false)` when the variant is one we don't handle
    /// (shortcut.*), `Err` on a real failure.
    fn apply_one(&self, env: &EventEnvelope, merge: &Merge) -> SyncResult<bool> {
        match &env.event {
            SyncEvent::EventCreated(payload) => {
                self.apply_event_upsert(payload)?;
                Ok(true)
            }
            // `*Updated` events go through the field-level
            // merge path. The envelope timestamp + device id steer
            // conflict detection.
            SyncEvent::EventUpdated(payload) => {
                self.apply_event_merge(payload, env, merge)?;
                Ok(true)
            }
            SyncEvent::EventDeleted(payload) => {
                self.apply_event_delete(payload)?;
                Ok(true)
            }
            SyncEvent::TaskCreated(payload) => {
                self.apply_task_upsert(payload)?;
                Ok(true)
            }
            SyncEvent::TaskUpdated(payload) => {
                self.apply_task_merge(payload, env, merge)?;
                Ok(true)
            }
            SyncEvent::TaskDeleted(payload) => {
                self.apply_task_delete(payload)?;
                Ok(true)
            }
            SyncEvent::TaskListCreated(payload) => {
                self.apply_task_list_upsert(payload)?;
                Ok(true)
            }
            SyncEvent::TaskListUpdated(payload) => {
                self.apply_task_list_merge(payload, env, merge)?;
                Ok(true)
            }
            SyncEvent::TaskListDeleted(payload) => {
                self.apply_task_list_delete(payload)?;
                Ok(true)
            }
            // Sections are simple metadata: both create and update take
            // the full row last-write-wins (no field-level merge path).
            SyncEvent::SectionCreated(payload) | SyncEvent::SectionUpdated(payload) => {
                self.apply_section_upsert(payload)?;
                Ok(true)
            }
            SyncEvent::SectionDeleted(payload) => {
                self.apply_section_delete(payload)?;
                Ok(true)
            }
            SyncEvent::CalendarCreated(payload) => {
                self.apply_calendar_upsert(payload)?;
                Ok(true)
            }
            SyncEvent::CalendarUpdated(payload) => {
                self.apply_calendar_merge(payload, env, merge)?;
                Ok(true)
            }
            SyncEvent::CalendarDeleted(payload) => {
                self.apply_calendar_delete(payload)?;
                Ok(true)
            }
            SyncEvent::EventGroupUpdated(payload) => {
                self.apply_event_group_upsert(payload)?;
                Ok(true)
            }
            SyncEvent::EventGroupSuggestionDeclined(payload) => {
                let decline: cal_core::SuggestionDecline =
                    serde_json::from_value(payload.fields.clone()).map_err(|err| {
                        SyncError::protocol(format!("suggestion decline payload not valid: {err}",))
                    })?;
                self.adapter
                    .upsert_suggestion_decline_from_sync(&decline)
                    .map_err(core_to_sync)?;
                Ok(true)
            }
            SyncEvent::EventLocalRemindersSet(payload) => {
                let row: cal_core::EventLocalReminders =
                    serde_json::from_value(payload.fields.clone()).map_err(|err| {
                        SyncError::protocol(format!("local reminders payload not valid: {err}"))
                    })?;
                self.adapter
                    .upsert_event_local_reminders_from_sync(&row)
                    .map_err(core_to_sync)?;
                Ok(true)
            }
            SyncEvent::TaskLocalRemindersSet(payload) => {
                let row: cal_core::TaskLocalReminders =
                    serde_json::from_value(payload.fields.clone()).map_err(|err| {
                        SyncError::protocol(format!("task reminders payload not valid: {err}"))
                    })?;
                self.adapter
                    .upsert_task_local_reminders_from_sync(&row)
                    .map_err(core_to_sync)?;
                Ok(true)
            }
            SyncEvent::EventGroupDissolved(payload) => {
                // The envelope's timestamp, not ours: it says WHEN the other
                // device decided, which is what an arriving update has to be
                // compared against.
                self.adapter
                    .delete_event_group_from_sync(&payload.id, &env.timestamp.to_rfc3339())
                    .map_err(core_to_sync)?;
                Ok(true)
            }
            SyncEvent::ColorLabelCreated(payload) => {
                self.apply_color_label_upsert(payload)?;
                Ok(true)
            }
            SyncEvent::ColorLabelUpdated(payload) => {
                self.apply_color_label_merge(payload, env, merge)?;
                Ok(true)
            }
            SyncEvent::ColorLabelDeleted(payload) => {
                self.apply_color_label_delete(payload)?;
                Ok(true)
            }
            SyncEvent::DayMarkerWritten(payload) => {
                self.apply_day_marker_written(payload)?;
                Ok(true)
            }
            SyncEvent::DayMarkerDeleted(payload) => {
                self.apply_day_marker_deleted(payload)?;
                Ok(true)
            }
            SyncEvent::DayLogSet(payload) => {
                self.apply_day_log_set(payload)?;
                Ok(true)
            }
            SyncEvent::SettingsUpdated(payload) => {
                self.apply_settings_updated(payload)?;
                Ok(true)
            }
            SyncEvent::PluginInstalled(payload) | SyncEvent::PluginUpdated(payload) => {
                self.apply_plugin_announcement(payload, env)?;
                Ok(true)
            }
            SyncEvent::PluginUninstalled(payload) => {
                self.apply_plugin_uninstall(payload)?;
                Ok(true)
            }
            SyncEvent::AccountCreated(payload) | SyncEvent::AccountUpdated(payload) => {
                self.apply_account_upsert(payload)?;
                Ok(true)
            }
            SyncEvent::AccountDeleted(payload) => {
                self.apply_account_delete(payload)?;
                Ok(true)
            }
            SyncEvent::CredentialSet(payload) => {
                self.apply_credential_set(payload)?;
                Ok(true)
            }
            SyncEvent::ShortcutSet(_)
            | SyncEvent::ShortcutReset(_)
            | SyncEvent::ShortcutCleared(_) => {
                // Forward-compat: variants without local handlers
                // log + skip. Once the shortcut overrides land
                // they'll grow handlers here.
                debug!(
                    event_id = %env.id,
                    "skipping envelope: variant not handled yet",
                );
                Ok(false)
            }
        }
    }

    fn apply_event_upsert(&self, payload: &EventPayload) -> SyncResult<()> {
        let mut fields = payload.fields.clone();
        lift_rule_zone(&mut fields);
        let event: cal_core::Event = serde_json::from_value(fields).map_err(|err| {
            SyncError::protocol(format!("event upsert payload not a valid Event: {err}",))
        })?;
        // Pin the wire id even if the deserialised payload's
        // `id` differs (defensive: shouldn't happen, but the
        // envelope's `id` is the canonical one for sync).
        let mut event = event;
        event.id = payload.id.clone();
        self.adapter
            .upsert_event_from_sync(&event)
            .map_err(core_to_sync)
    }

    fn apply_event_delete(&self, payload: &IdPayload) -> SyncResult<()> {
        self.adapter
            .delete_event_from_sync(&payload.id)
            .map_err(core_to_sync)
    }

    fn apply_task_upsert(&self, payload: &EventPayload) -> SyncResult<()> {
        let task: cal_core::Task =
            serde_json::from_value(payload.fields.clone()).map_err(|err| {
                SyncError::protocol(format!("task upsert payload not a valid Task: {err}",))
            })?;
        let mut task = task;
        task.id = payload.id.clone();
        self.adapter
            .upsert_task_from_sync(&task)
            .map_err(core_to_sync)
    }

    fn apply_task_delete(&self, payload: &IdPayload) -> SyncResult<()> {
        self.adapter
            .delete_task_from_sync(&payload.id)
            .map_err(core_to_sync)
    }

    fn apply_task_list_upsert(&self, payload: &EventPayload) -> SyncResult<()> {
        let list: cal_core::TaskList =
            serde_json::from_value(payload.fields.clone()).map_err(|err| {
                SyncError::protocol(format!(
                    "task_list upsert payload not a valid TaskList: {err}",
                ))
            })?;
        let mut list = list;
        list.id = payload.id.clone();
        self.adapter
            .upsert_task_list_from_sync(&list)
            .map_err(core_to_sync)
    }

    fn apply_task_list_delete(&self, payload: &IdPayload) -> SyncResult<()> {
        self.adapter
            .delete_task_list_from_sync(&payload.id)
            .map_err(core_to_sync)
    }

    fn apply_section_upsert(&self, payload: &EventPayload) -> SyncResult<()> {
        let section: cal_core::Section =
            serde_json::from_value(payload.fields.clone()).map_err(|err| {
                SyncError::protocol(format!("section upsert payload not a valid Section: {err}",))
            })?;
        let mut section = section;
        section.id = payload.id.clone();
        self.adapter
            .upsert_section_from_sync(&section)
            .map_err(core_to_sync)
    }

    fn apply_section_delete(&self, payload: &IdPayload) -> SyncResult<()> {
        self.adapter
            .delete_section_from_sync(&payload.id)
            .map_err(core_to_sync)
    }

    fn apply_calendar_upsert(&self, payload: &EventPayload) -> SyncResult<()> {
        let cal: cal_core::Calendar =
            serde_json::from_value(payload.fields.clone()).map_err(|err| {
                SyncError::protocol(format!(
                    "calendar upsert payload not a valid Calendar: {err}",
                ))
            })?;
        let mut cal = cal;
        cal.id = payload.id.clone();
        self.adapter
            .upsert_calendar_from_sync(&cal)
            .map_err(core_to_sync)
    }

    fn apply_calendar_delete(&self, payload: &IdPayload) -> SyncResult<()> {
        self.adapter
            .delete_calendar_from_sync(&payload.id)
            .map_err(core_to_sync)
    }

    fn apply_event_group_upsert(&self, payload: &EventPayload) -> SyncResult<()> {
        let group: cal_core::EventGroup =
            serde_json::from_value(payload.fields.clone()).map_err(|err| {
                SyncError::protocol(format!(
                    "event_group upsert payload not a valid EventGroup: {err}",
                ))
            })?;
        self.adapter
            .upsert_event_group_from_sync(&group)
            .map_err(core_to_sync)
    }

    fn apply_color_label_upsert(&self, payload: &EventPayload) -> SyncResult<()> {
        let label: cal_core::ColorLabel =
            serde_json::from_value(payload.fields.clone()).map_err(|err| {
                SyncError::protocol(format!(
                    "color_label upsert payload not a valid ColorLabel: {err}",
                ))
            })?;
        self.adapter
            .upsert_color_label_from_sync(&label)
            .map_err(core_to_sync)
    }

    fn apply_color_label_delete(&self, payload: &IdPayload) -> SyncResult<()> {
        self.adapter
            .delete_color_label_from_sync(&payload.id)
            .map_err(core_to_sync)
    }

    /// A day-marker vocabulary entry, written whole.
    ///
    /// Whole-row rather than a field merge: a marker is four small fields the
    /// user edits together in one dialog, and the merge machinery next door
    /// exists for rows several devices touch different parts of. This is not
    /// one of those.
    fn apply_day_marker_written(&self, payload: &EventPayload) -> SyncResult<()> {
        let marker: cal_core::DayMarker =
            serde_json::from_value(payload.fields.clone()).map_err(|err| {
                SyncError::protocol(format!("day_marker payload not a valid DayMarker: {err}",))
            })?;
        self.adapter.write_day_marker(&marker).map_err(core_to_sync)
    }

    fn apply_day_marker_deleted(&self, payload: &IdPayload) -> SyncResult<()> {
        self.adapter
            .delete_day_marker(&payload.id)
            .map_err(core_to_sync)
    }

    /// One day's log, written whole and keyed by the day.
    ///
    /// A log that arrives with nothing on it means the day was emptied — the
    /// store's own `set_day_log` deletes the row for exactly that case, so no
    /// separate deletion event is needed.
    fn apply_day_log_set(&self, payload: &EventPayload) -> SyncResult<()> {
        let log: cal_core::DayLog =
            serde_json::from_value(payload.fields.clone()).map_err(|err| {
                SyncError::protocol(format!("day_log payload not a valid DayLog: {err}"))
            })?;
        self.adapter.set_day_log(&log).map_err(core_to_sync)
    }

    // -----------------------------------------------------------------
    // Field-level merge handlers for `*Updated` variants.
    //
    // Each handler:
    //   1. Loads the live local row.
    //   2. If absent: falls through to the full-row upsert path —
    //      the patch is treated as the initial seed.
    //   3. Otherwise computes a per-field merge against the patch:
    //      - Fields where both sides agree: no-op.
    //      - Fields where only one side changed: auto-merge — take
    //        whichever value differs from the merged baseline.
    //      - Fields where local was modified after the envelope's
    //        timestamp AND values diverge: record a conflict and
    //        keep the local value pending user resolution.
    //   4. Writes the merged row back via the same `upsert_*_from_sync`
    //      helper the full-row path uses, so cascading FKs are
    //      preserved exactly as before.
    //
    // The §19.3 design promises field-level merge "when possible";
    // this heuristic is the conservative pass. True concurrent edits
    // (both devices touch the same field within a small window
    // without seeing each other) still resolve last-write-wins
    // because we lack vector clocks here — see §19.3 caveats. The
    // common single-user-on-multiple-devices pattern (where one
    // device's edit travels first, then the other device edits the
    // same row) IS caught.
    // -----------------------------------------------------------------

    fn apply_event_merge(
        &self,
        payload: &EventPayload,
        env: &EventEnvelope,
        merge: &Merge,
    ) -> SyncResult<()> {
        let local = self
            .adapter
            .get_event_by_id(&payload.id)
            .map_err(core_to_sync)?;
        let Some(local) = local else {
            return self.apply_event_upsert(payload);
        };
        let mut fields = payload.fields.clone();
        lift_rule_zone(&mut fields);
        let merged = self.merge_fields(
            &local,
            &fields,
            merge,
            env,
            ConflictKind::Event,
            &payload.id,
        )?;
        let mut event: cal_core::Event = serde_json::from_value(merged).map_err(|err| {
            SyncError::protocol(format!("merged event row not deserialisable: {err}",))
        })?;
        event.id = payload.id.clone();
        self.adapter
            .upsert_event_from_sync(&event)
            .map_err(core_to_sync)
    }

    fn apply_task_merge(
        &self,
        payload: &EventPayload,
        env: &EventEnvelope,
        merge: &Merge,
    ) -> SyncResult<()> {
        let local = self
            .adapter
            .get_task_by_id(&payload.id)
            .map_err(core_to_sync)?;
        let Some(local) = local else {
            return self.apply_task_upsert(payload);
        };
        let merged = self.merge_fields(
            &local,
            &payload.fields,
            merge,
            env,
            ConflictKind::Task,
            &payload.id,
        )?;
        let mut task: cal_core::Task = serde_json::from_value(merged).map_err(|err| {
            SyncError::protocol(format!("merged task row not deserialisable: {err}",))
        })?;
        task.id = payload.id.clone();
        self.adapter
            .upsert_task_from_sync(&task)
            .map_err(core_to_sync)
    }

    fn apply_task_list_merge(
        &self,
        payload: &EventPayload,
        env: &EventEnvelope,
        merge: &Merge,
    ) -> SyncResult<()> {
        let local = self
            .adapter
            .get_task_list_by_id(&payload.id)
            .map_err(core_to_sync)?;
        let Some(local) = local else {
            return self.apply_task_list_upsert(payload);
        };
        let merged = self.merge_fields(
            &local,
            &payload.fields,
            merge,
            env,
            ConflictKind::TaskList,
            &payload.id,
        )?;
        let mut list: cal_core::TaskList = serde_json::from_value(merged).map_err(|err| {
            SyncError::protocol(format!("merged task_list row not deserialisable: {err}",))
        })?;
        list.id = payload.id.clone();
        self.adapter
            .upsert_task_list_from_sync(&list)
            .map_err(core_to_sync)
    }

    fn apply_calendar_merge(
        &self,
        payload: &EventPayload,
        env: &EventEnvelope,
        merge: &Merge,
    ) -> SyncResult<()> {
        let local = self
            .adapter
            .get_calendar_by_id(&payload.id)
            .map_err(core_to_sync)?;
        let Some(local) = local else {
            return self.apply_calendar_upsert(payload);
        };
        let merged = self.merge_fields(
            &local,
            &payload.fields,
            merge,
            env,
            ConflictKind::Calendar,
            &payload.id,
        )?;
        let mut cal: cal_core::Calendar = serde_json::from_value(merged).map_err(|err| {
            SyncError::protocol(format!("merged calendar row not deserialisable: {err}",))
        })?;
        cal.id = payload.id.clone();
        self.adapter
            .upsert_calendar_from_sync(&cal)
            .map_err(core_to_sync)
    }

    fn apply_color_label_merge(
        &self,
        payload: &EventPayload,
        env: &EventEnvelope,
        merge: &Merge,
    ) -> SyncResult<()> {
        // Try to extract the id from the payload — color labels use
        // the wire id from the payload directly since `EventPayload`
        // requires it.
        let local = self
            .adapter
            .get_color_label_by_id(&payload.id)
            .map_err(core_to_sync)?;
        let Some(local) = local.filter(is_named) else {
            return self.apply_color_label_upsert(payload);
        };
        let merged = self.merge_fields(
            &local,
            &payload.fields,
            merge,
            env,
            ConflictKind::ColorLabel,
            &payload.id,
        )?;
        let label: cal_core::ColorLabel = serde_json::from_value(merged).map_err(|err| {
            SyncError::protocol(format!("merged color_label row not deserialisable: {err}",))
        })?;
        self.adapter
            .upsert_color_label_from_sync(&label)
            .map_err(core_to_sync)
    }

    /// The row `local` with the fields of `patch` that `env` changed, each where it is newer than
    /// what stands here. A newer one stands, and where both sides changed it, that is recorded as
    /// a conflict, or kept `quiet`.
    fn merge_fields<L: Serialize>(
        &self,
        local: &L,
        patch: &Value,
        merge: &Merge,
        env: &EventEnvelope,
        kind: ConflictKind,
        row_id: &str,
    ) -> SyncResult<Value> {
        let local_val = serde_json::to_value(local)
            .map_err(|err| SyncError::internal(format!("serialise local row: {err}")))?;
        let Some(patch_obj) = patch.as_object() else {
            // Patch isn't a JSON object — fall back to the patch
            // verbatim. The applier's upsert path will fail the
            // deserialise step downstream and surface a clear
            // protocol error.
            return Ok(patch.clone());
        };
        let mut merged = local_val.as_object().cloned().unwrap_or_default();
        let changed = env.event.changed_fields();
        let touches = |field: &str| changed.is_none_or(|all| all.iter().any(|it| it == field));
        // Where a task was moved from goes with the day it was moved to, and says nothing beside
        // another: nobody has to choose.
        if kind == ConflictKind::Task {
            let days = [
                ("scheduled", "scheduled_date"),
                ("deadline", "deadline_date"),
            ];
            for (part, day) in days {
                let theirs = patch_obj.get(MOVED_FROM).and_then(|moved| moved.get(part));
                let ours = merged.get_mut(MOVED_FROM).and_then(Value::as_object_mut);
                if let (Some(ours), true) = (ours, touches(day) && !merge.is_newer(day, env)) {
                    ours.insert(part.to_owned(), theirs.cloned().unwrap_or(Value::Null));
                }
            }
        }
        // A field may be left out where it holds nothing.
        let names = patch_obj.keys().chain(changed.into_iter().flatten());
        for field in names.collect::<BTreeSet<_>>() {
            // The row id is pinned by the envelope and the
            // upsert helper overrides any payload-side value.
            if field == "id" || kind == ConflictKind::Task && field == MOVED_FROM {
                continue;
            }
            let theirs = patch_obj.get(field);
            let patch_val = theirs.unwrap_or(&Value::Null);
            let local_field = merged.get(field).cloned().unwrap_or(Value::Null);
            if local_field == *patch_val {
                continue; // already aligned, no-op
            }
            let mut take = || match theirs {
                Some(theirs) => merged.insert(field.clone(), theirs.clone()),
                None => merged.remove(field),
            };
            // Metadata fields (`updated_at`, `created_at`, `etag`) are
            // bookkeeping — silently take the remote so the merged
            // row is consistent. They're never user-surfaced as
            // conflicts.
            if METADATA_FIELDS.contains(&field.as_str()) {
                // `updated_at` only from a patch at least as new as the row:
                // an older one would lower the row's time, and the next older
                // change would win over it (review round 2 of #130).
                if theirs.is_some() && (field != "updated_at" || !merge.is_newer_row(env)) {
                    take();
                }
                continue;
            }
            // The rest of the row, for a device that lost it.
            if !touches(field) {
                continue;
            }
            // The `recurrence` field carries `#[serde(default)]` axes
            // (anchor/placement/fixed_dates, §9.12) that the CURRENT model always
            // serializes but older payloads omit. A raw-JSON compare then reads
            // "key present at its default" vs "key absent" as a difference and
            // raises a SPURIOUS conflict for a recurrence that is in fact
            // identical. Compare the typed values so a serialization difference
            // alone can't conflict.
            if field == "recurrence"
                && canonicalize_recurrence(kind, &local_field)
                    == canonicalize_recurrence(kind, patch_val)
            {
                continue;
            }
            // An event's zone is compared by the clock it names.
            if kind == ConflictKind::Event
                && ZONE_FIELDS.contains(&field.as_str())
                && same_zone_clock(&local_field, patch_val)
            {
                continue;
            }
            if !merge.is_newer(field, env) {
                take();
            } else if !merge.quiet {
                // It changed here AFTER the remote envelope was minted — divergent
                // timelines on this field. Record a conflict, keep the local value.
                let new_conflict = NewConflict {
                    row_kind: kind,
                    row_id: row_id.to_string(),
                    field: field.clone(),
                    local_value: serde_json::to_string(&local_field).ok(),
                    remote_value: serde_json::to_string(patch_val).ok(),
                    remote_device_id: env.device_id.as_str().to_string(),
                    remote_timestamp: env.timestamp,
                    remote_moved: moved_there(kind, field, patch_obj),
                };
                match self.store.record_conflict(&new_conflict) {
                    Ok(()) => {
                        // Bump the per-pass counter; the
                        // outer `apply_envelopes` folds the
                        // total into the ApplyReport.
                        self.pending_conflicts
                            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    }
                    // Better to keep the local value silently than to stall the sync.
                    Err(err) => warn!(
                        field = %field,
                        ?err,
                        "couldn't persist sync conflict; the local value of this field stays",
                    ),
                }
            }
        }
        Ok(Value::Object(merged))
    }

    /// Settings live in `user_prefs`. The writer's whitelist
    /// already gates which keys propagate; the applier writes
    /// whatever it receives (the whitelist on the writer side is
    /// the producer's responsibility, not the consumer's). Value
    /// = JSON null encodes "delete the row".
    fn apply_settings_updated(&self, payload: &SettingsPayload) -> SyncResult<()> {
        if payload.value.is_null() {
            self.store.delete_pref(&payload.key).map_err(|err| {
                SyncError::internal(format!(
                    "user_prefs delete failed for {}: {err}",
                    payload.key,
                ))
            })?;
        } else {
            // Encode the JSON value back to a string. The
            // user_prefs table holds opaque strings; the
            // frontend re-parses on read. A bare string value
            // round-trips as a JSON-quoted string ("foo") to
            // match the writer's emission semantics — the writer
            // tries `from_str` first so this re-quoting stays
            // symmetric.
            let stored = match &payload.value {
                serde_json::Value::String(s) => s.clone(),
                other => serde_json::to_string(other)?,
            };
            self.store.set_pref(&payload.key, &stored).map_err(|err| {
                SyncError::internal(format!("user_prefs set failed for {}: {err}", payload.key,))
            })?;
        }
        Ok(())
    }

    /// Mirror a remote plugin announcement (`plugin.installed`
    /// or `plugin.updated`) into the local `remote_plugins`
    /// table. The Settings → Plugins panel reads from there to
    /// render the "Plugin benötigt" section (DESIGN.md §20.8).
    /// We unconditionally upsert; the panel decides whether to
    /// show the row by cross-checking against the local
    /// PluginManager's list.
    fn apply_plugin_announcement(
        &self,
        payload: &PluginPayload,
        env: &EventEnvelope,
    ) -> SyncResult<()> {
        self.store
            .upsert_remote_plugin(
                &payload.id,
                payload.name.as_deref(),
                &payload.version,
                payload.plugin_type.as_deref(),
                payload.source.as_deref(),
                env.device_id.as_str(),
            )
            .map_err(|err| {
                SyncError::internal(format!("remote_plugins upsert for {}: {err}", payload.id,))
            })
    }

    /// Drop a remote plugin announcement when the
    /// corresponding `plugin.uninstalled` event arrives.
    fn apply_plugin_uninstall(&self, payload: &IdPayload) -> SyncResult<()> {
        self.store.delete_remote_plugin(&payload.id).map_err(|err| {
            SyncError::internal(format!("remote_plugins delete for {}: {err}", payload.id,))
        })
    }

    /// Insert-or-update the `accounts` row mirroring a
    /// `account.created` / `account.updated` event from another
    /// device. Reuses the store's `upsert_account` (the same upsert the
    /// snapshot path uses). Secrets are NOT included in the payload; the
    /// receiving device surfaces the existing
    /// `list_accounts_missing_credentials` wizard for the user to enter
    /// them locally. The implicit `local` account is skipped so a stray
    /// event from a peer can't overwrite its bootstrap timestamps.
    fn apply_account_upsert(&self, payload: &AccountPayload) -> SyncResult<()> {
        // Both halves of the same rule. The id check protects the built-in
        // store's bootstrap row; the kind check refuses anything that describes
        // one machine — a peer's device calendar has no meaning here, and
        // applying it creates an account whose plugin will never load.
        if payload.id == "local" || sync_core::event::is_host_internal_kind(&payload.adapter_kind) {
            return Ok(());
        }
        let account = SnapshotAccount {
            id: payload.id.clone(),
            adapter_kind: payload.adapter_kind.clone(),
            display_name: payload.display_name.clone(),
            config_json: payload.config_json.clone(),
            created_at: payload.created_at.clone(),
            updated_at: payload.updated_at.clone(),
        };
        self.store.upsert_account(&account).map_err(|err| {
            SyncError::internal(format!("accounts upsert for {}: {err}", payload.id,))
        })
    }

    /// Remove the `accounts` row matching an `account.deleted`
    /// event. Refuses to touch `local` for the same reason
    /// `apply_account_upsert` does. Secret cleanup is a host
    /// concern (we don't have keychain access at this layer);
    /// the originating device already cleaned its own keychain
    /// in `delete_account`.
    fn apply_account_delete(&self, payload: &IdPayload) -> SyncResult<()> {
        if payload.id == "local" {
            return Ok(());
        }
        self.store.delete_account(&payload.id).map_err(|err| {
            SyncError::internal(format!("accounts delete for {}: {err}", payload.id,))
        })
    }

    /// Apply a `credential.set` event by writing the synced secret into
    /// the local keychain. Only reached for events that arrived inside an
    /// E2E-encrypted log — a plaintext log can't legitimately carry these
    /// (the emit gate refuses to append them when E2E is off, and the
    /// E2E-disable downgrade strips them). The slot is validated against
    /// the syncable allowlist ([`SecretSlot::syncable_from_wire`]) so a
    /// stray `access_token` or the E2E key itself can never be written
    /// here. Best-effort: a keychain failure (locked / unavailable) is
    /// logged and skipped so the rest of the batch still integrates; the
    /// account just stays "credentials missing" until a later sync retries.
    fn apply_credential_set(&self, payload: &CredentialPayload) -> SyncResult<()> {
        if payload.account_id == "local" {
            return Ok(());
        }
        let Some(slot) = SecretSlot::syncable_from_wire(&payload.slot) else {
            warn!(
                slot = %payload.slot,
                account_id = %payload.account_id,
                "credential.set: non-syncable slot rejected",
            );
            return Ok(());
        };
        if let Err(err) = self
            .secrets
            .store(&payload.account_id, slot, &payload.secret)
        {
            warn!(
                ?err,
                account_id = %payload.account_id,
                "credential.set: keychain write failed (account stays credentials-missing)",
            );
        }
        Ok(())
    }

    fn is_already_applied(&self, event_id: &str) -> SyncResult<bool> {
        self.store.is_event_applied(event_id).map_err(store_to_sync)
    }

    fn mark_applied(&self, event_id: &str) -> SyncResult<()> {
        self.store
            .mark_event_applied(event_id)
            .map_err(store_to_sync)
    }

    /// The row's time: the newest change its clock has seen — raised to its
    /// own `updated_at` where its table keeps one (appointments, tasks; a
    /// snapshot writes that, not the clock) — the newest whole-row write,
    /// and, for a field merge, whether the row is missing.
    fn row_time(&self, key: Option<&RowKey>, event: &SyncEvent) -> SyncResult<RowTime> {
        let clock = match key {
            Some(key) => self.store.row_clock(key).map_err(store_to_sync)?,
            None => None,
        };
        // (whether the row exists, its own `updated_at`)
        let mut container_gone = false;
        let (present, updated_at) = match event {
            SyncEvent::EventCreated(payload) | SyncEvent::EventUpdated(payload) => {
                let row = self
                    .adapter
                    .get_event_by_id(&payload.id)
                    .map_err(core_to_sync)?;
                if row.is_none() {
                    if let Some(calendar) =
                        payload.fields.get("calendar_id").and_then(|v| v.as_str())
                    {
                        container_gone = !self.calendar_exists(calendar)?;
                    }
                }
                (row.is_some(), row.map(|row| row.updated_at))
            }
            SyncEvent::TaskCreated(payload) | SyncEvent::TaskUpdated(payload) => {
                let row = self
                    .adapter
                    .get_task_by_id(&payload.id)
                    .map_err(core_to_sync)?;
                if row.is_none() {
                    // Its list, or its parent task: deleting either takes it
                    // along.
                    let field = |name: &str| payload.fields.get(name).and_then(|v| v.as_str());
                    let list_gone = match field("list_id") {
                        Some(list) => !self.task_list_exists(list)?,
                        None => false,
                    };
                    let parent_gone = match field("parent_id") {
                        Some(parent) => self
                            .adapter
                            .get_task_by_id(parent)
                            .map_err(core_to_sync)?
                            .is_none(),
                        None => false,
                    };
                    container_gone = list_gone || parent_gone;
                }
                (row.is_some(), row.map(|row| row.updated_at))
            }
            // A delete of a row that is there — a snapshot brought it back —
            // weighs the row's own time too (review round 3 of #130).
            SyncEvent::EventDeleted(payload) => {
                let row = self
                    .adapter
                    .get_event_by_id(&payload.id)
                    .map_err(core_to_sync)?;
                (row.is_some(), row.map(|row| row.updated_at))
            }
            SyncEvent::TaskDeleted(payload) => {
                let row = self
                    .adapter
                    .get_task_by_id(&payload.id)
                    .map_err(core_to_sync)?;
                (row.is_some(), row.map(|row| row.updated_at))
            }
            SyncEvent::TaskListCreated(payload) | SyncEvent::TaskListUpdated(payload) => {
                (self.task_list_exists(&payload.id)?, None)
            }
            SyncEvent::TaskListDeleted(payload) => (self.task_list_exists(&payload.id)?, None),
            SyncEvent::CalendarCreated(payload) | SyncEvent::CalendarUpdated(payload) => {
                (self.calendar_exists(&payload.id)?, None)
            }
            SyncEvent::CalendarDeleted(payload) => (self.calendar_exists(&payload.id)?, None),
            SyncEvent::ColorLabelCreated(payload) | SyncEvent::ColorLabelUpdated(payload) => {
                (self.color_label_exists(&payload.id)?, None)
            }
            SyncEvent::ColorLabelDeleted(payload) => (self.color_label_exists(&payload.id)?, None),
            _ => (true, None),
        };
        let (written, deleted, seeded) = match &clock {
            Some(clock) => (clock.written, clock.deleted, clock.seeded),
            None => (None, false, false),
        };
        let clock = RowClock::stamped(clock, updated_at);
        Ok(RowTime {
            changed: clock.as_ref().map(|clock| clock.changed),
            clock,
            written,
            deleted,
            present,
            absent: event.merges_fields() && !present,
            container_gone,
            seeded,
        })
    }

    fn task_list_exists(&self, id: &str) -> SyncResult<bool> {
        Ok(self
            .adapter
            .get_task_list_by_id(id)
            .map_err(core_to_sync)?
            .is_some())
    }

    fn section_exists(&self, id: &str) -> SyncResult<bool> {
        let section = self.adapter.get_section_by_id(id).map_err(core_to_sync)?;
        Ok(section.is_some())
    }

    fn calendar_exists(&self, id: &str) -> SyncResult<bool> {
        Ok(self
            .adapter
            .get_calendar_by_id(id)
            .map_err(core_to_sync)?
            .is_some())
    }

    fn color_label_exists(&self, id: &str) -> SyncResult<bool> {
        Ok(self
            .adapter
            .get_color_label_by_id(id)
            .map_err(core_to_sync)?
            .is_some_and(|label| is_named(&label)))
    }
}

/// Whether `label` is one, and not what keeps the place of one that a row names and nobody told
/// of yet.
fn is_named(label: &cal_core::ColorLabel) -> bool {
    !(label.name.is_empty() && label.hex.is_empty())
}

/// A secret that is in this device's keychain, and when it changed.
pub struct HeldSecret {
    key: RowKey,
    account: String,
    slot: SecretSlot,
    at: DateTime<Utc>,
}

/// A secret the dataset wrote over.
#[derive(Debug, PartialEq)]
pub struct WrittenOver {
    pub account: String,
    pub slot: SecretSlot,
    /// What stood there right before. An adapter may have renewed it after it was
    /// [held](HeldSecret).
    pub before: String,
}

/// What a pass knows beyond the envelopes it weighs
/// (DESIGN-sync-snapshot-coverage.md).
#[derive(Debug, Clone, Default)]
pub struct PassContext {
    /// This device's own changes that are not on the remote yet (the
    /// catch-up): the peers will take them, so they are weighed as the
    /// peers will weigh them, never held.
    pub unpushed: HashSet<String>,
    /// Whether a file of the pass did not read: what does not fit in may need what it holds.
    pub has_gaps: bool,
}

impl PassContext {
    /// Of a pass every file was read for, with these own changes that are not on the remote yet.
    pub fn of_unpushed(unpushed: impl IntoIterator<Item = String>) -> Self {
        Self {
            unpushed: unpushed.into_iter().collect(),
            has_gaps: false,
        }
    }
}

/// A row's time as the pass weighs it ([`EventLogApplier::row_time`]).
struct RowTime {
    clock: Option<RowClock>,
    /// Its newest change.
    changed: Option<DateTime<Utc>>,
    written: Option<DateTime<Utc>>,
    /// The newest whole-row write was a delete.
    deleted: bool,
    /// The row is there (assumed so for the kinds not looked up).
    present: bool,
    /// A field merge's row is missing.
    absent: bool,
    /// The row is missing, and so is the list, calendar or parent task the
    /// change names: it may have taken the row along (no delete of its own).
    container_gone: bool,
    /// The clock is only seeded ([`crate::RowClock::seeded`]).
    seeded: bool,
}

/// What a field merge weighs besides the row: when its fields changed, and
/// whether a newer one is kept quietly. Of a row without a clock every change is newer.
struct Merge {
    clock: Option<RowClock>,
    quiet: bool,
}

impl Merge {
    /// Whether `field` changed here after `env`.
    fn is_newer(&self, field: &str, env: &EventEnvelope) -> bool {
        let clock = self.clock.as_ref();
        clock.is_some_and(|clock| clock.time_of(field) > env.timestamp)
    }

    /// Whether anything of the row changed here after `env`.
    fn is_newer_row(&self, env: &EventEnvelope) -> bool {
        let clock = self.clock.as_ref();
        clock.is_some_and(|clock| clock.changed > env.timestamp)
    }
}

/// Map a store-seam error into the apply path's `SyncError`. The store
/// methods (idempotency, conflicts, settings, accounts, plugins) surface
/// backend failures as [`StoreError`]; the applier reports them as
/// `Internal` — "the sync hit an unexpected local-storage state".
fn store_to_sync(err: StoreError) -> SyncError {
    SyncError::Internal(err.to_string())
}

/// Convert a cal-core error from an adapter call into a SyncError
/// flavour appropriate for the apply path. Most cal-core variants
/// map to `Internal` because they signal "the row payload doesn't
/// match local invariants" — exactly the case where the user
/// needs to know "the sync hit an unexpected state" without us
/// claiming a particular root cause.
fn core_to_sync(err: cal_core::Error) -> SyncError {
    SyncError::Internal(err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn recurrence_serialization_drift_is_not_a_conflict() {
        // The exact shapes from a real cross-device conflict: the remote payload
        // was written by an older build that predates the §9.12 axes, so it omits
        // `anchor`/`placement`/`fixed_dates`; the local row, re-serialized through
        // the current model, always emits them at their defaults. The two are the
        // SAME daily recurrence.
        let legacy_remote = json!({
            "day_of_month": null,
            "day_of_week": null,
            "end": { "type": "never" },
            "frequency": "daily",
            "interval": 1
        });
        let current_local = json!({
            "anchor": "from_date",
            "day_of_month": null,
            "day_of_week": null,
            "end": { "type": "never" },
            "fixed_dates": null,
            "frequency": "daily",
            "interval": 1,
            "placement": "schedule"
        });

        // Raw JSON differs only by the default-valued keys the older build omitted.
        assert_ne!(legacy_remote, current_local);

        // Canonicalized through the typed model they are identical, so merge_fields
        // treats them as aligned and records NO conflict (the bug was a spurious
        // recurrence conflict surfacing in the sync-conflicts dialog).
        assert_eq!(
            canonicalize_recurrence(ConflictKind::Task, &legacy_remote),
            canonicalize_recurrence(ConflictKind::Task, &current_local),
        );
    }

    #[test]
    fn genuinely_different_recurrence_still_differs_after_canonicalize() {
        // A real difference (daily vs weekly) must survive canonicalization so a
        // true recurrence conflict is still detected.
        let daily = json!({ "end": { "type": "never" }, "frequency": "daily", "interval": 1 });
        let weekly = json!({ "end": { "type": "never" }, "frequency": "weekly", "interval": 1 });
        assert_ne!(
            canonicalize_recurrence(ConflictKind::Task, &daily),
            canonicalize_recurrence(ConflictKind::Task, &weekly),
        );
    }

    #[test]
    fn conflict_still_genuine_prunes_spurious_keeps_real() {
        // Recurrence serialization drift (the §9.12 default axes present vs
        // absent) is NOT a genuine conflict — so a stale record like this can be
        // pruned retroactively.
        let with_axes = json!({
            "anchor": "from_date", "end": { "type": "never" }, "fixed_dates": null,
            "frequency": "daily", "interval": 1, "placement": "schedule"
        });
        let without = json!({ "end": { "type": "never" }, "frequency": "daily", "interval": 1 });
        assert!(!conflict_still_genuine(
            ConflictKind::Task,
            "recurrence",
            &with_axes,
            &without
        ));
        // A real recurrence difference (daily vs weekly) stays genuine.
        let weekly = json!({ "end": { "type": "never" }, "frequency": "weekly", "interval": 1 });
        assert!(conflict_still_genuine(
            ConflictKind::Task,
            "recurrence",
            &without,
            &weekly
        ));
        // Metadata fields are never genuine conflicts.
        assert!(!conflict_still_genuine(
            ConflictKind::Task,
            "updated_at",
            &json!("2026-06-01T00:00:00Z"),
            &json!("2026-06-02T00:00:00Z"),
        ));
        // A normal field with different values IS genuine (kept for the user).
        assert!(conflict_still_genuine(
            ConflictKind::Task,
            "status",
            &json!("completed"),
            &json!("open"),
        ));
    }

    /// A series' zone is compared by its clock (stage 14): two spellings of
    /// one clock raise no conflict, two zones do, and two names tzdata does
    /// not know are compared as written.
    #[test]
    fn a_series_zone_is_compared_by_its_clock() {
        let repeat = |tzid: Value| json!({ "rrule": "FREQ=WEEKLY;BYDAY=MO", "exceptions": [], "tzid": tzid });
        let genuine = |a: Value, b: Value| {
            conflict_still_genuine(ConflictKind::Event, "recurrence", &repeat(a), &repeat(b))
        };
        // Every name of UTC and none are one clock.
        assert!(!genuine(json!("UTC"), Value::Null));
        assert!(!genuine(json!("Etc/UTC"), json!("GMT")));
        // An alias is its zone, in any ASCII case.
        assert!(!genuine(json!("Asia/Calcutta"), json!("Asia/Kolkata")));
        assert!(!genuine(json!("europe/berlin"), json!("Europe/Berlin")));
        // Two zones conflict, and a zone against UTC does.
        assert!(genuine(json!("Europe/Berlin"), json!("America/New_York")));
        assert!(genuine(json!("Europe/Berlin"), Value::Null));
        // Zones with the same rules are still two zones.
        assert!(genuine(json!("Europe/Vienna"), json!("Europe/Berlin")));
        // Names tzdata does not know stay as written.
        assert!(genuine(json!("Mars/Olympus"), json!("Mars/Tharsis")));
        assert!(!genuine(json!("Mars/Olympus"), json!("Mars/Olympus")));
        // A rule that differs still conflicts, whatever the zones.
        let weekly_tu = json!({ "rrule": "FREQ=WEEKLY;BYDAY=TU", "exceptions": [], "tzid": "UTC" });
        assert!(conflict_still_genuine(
            ConflictKind::Event,
            "recurrence",
            &repeat(Value::Null),
            &weekly_tu
        ));
    }

    /// The zone of an event's start and of its end are compared by their
    /// clock, as a series' zone in its rule was (DESIGN-event-time-zone.md,
    /// T5): two spellings of one clock are no conflict, two zones are.
    #[test]
    fn an_events_zones_are_compared_by_their_clock() {
        for field in ["tzid", "end_tzid"] {
            let genuine =
                |a: Value, b: Value| conflict_still_genuine(ConflictKind::Event, field, &a, &b);
            assert!(!genuine(json!("UTC"), Value::Null), "{field}");
            assert!(!genuine(json!("Etc/UTC"), json!("GMT")), "{field}");
            assert!(
                !genuine(json!("Asia/Calcutta"), json!("Asia/Kolkata")),
                "{field}"
            );
            assert!(
                genuine(json!("Europe/Berlin"), json!("America/New_York")),
                "{field}"
            );
            assert!(genuine(json!("Europe/Berlin"), Value::Null), "{field}");
            assert!(
                genuine(json!("Mars/Olympus"), json!("Mars/Tharsis")),
                "{field}"
            );
        }
        // Only an event has zone fields: elsewhere the values compare as written.
        assert!(conflict_still_genuine(
            ConflictKind::Task,
            "tzid",
            &json!("UTC"),
            &Value::Null
        ));
    }

    /// An envelope from a build before 0.3.0 carries a series' zone in its
    /// rule; it lands on the event as the zone of the start and of the end
    /// (T1). A series without a zone and a single event get none, and an
    /// envelope that carries the zones on the event keeps them.
    #[test]
    fn a_rule_zone_from_an_older_build_lands_on_the_event() {
        let mut legacy = json!({
            "id": "s",
            "recurrence": { "rrule": "FREQ=WEEKLY", "exceptions": [], "tzid": "Europe/Berlin" },
        });
        lift_rule_zone(&mut legacy);
        assert_eq!(
            legacy["recurrence"],
            json!({ "rrule": "FREQ=WEEKLY", "exceptions": [] })
        );
        assert_eq!(legacy["tzid"], json!("Europe/Berlin"));
        assert_eq!(legacy["end_tzid"], json!("Europe/Berlin"));

        for recurrence in [
            json!({ "rrule": "FREQ=DAILY", "exceptions": [], "tzid": null }),
            json!({ "rrule": "FREQ=DAILY", "exceptions": [] }),
            Value::Null,
        ] {
            let mut old = json!({ "id": "e", "recurrence": recurrence });
            lift_rule_zone(&mut old);
            assert_eq!(old["tzid"], Value::Null, "{old}");
            assert_eq!(old["end_tzid"], Value::Null, "{old}");
            assert!(old["recurrence"].get("tzid").is_none(), "{old}");
        }

        let current = json!({
            "id": "s",
            "recurrence": { "rrule": "FREQ=WEEKLY", "exceptions": [] },
            "tzid": "America/New_York",
            "end_tzid": "America/New_York",
        });
        let mut kept = current.clone();
        lift_rule_zone(&mut kept);
        assert_eq!(kept, current);
        // Without a repeat to read, nothing is added.
        let untouched = json!({ "id": "s", "title": "Planung" });
        let mut kept = untouched.clone();
        lift_rule_zone(&mut kept);
        assert_eq!(kept, untouched);
    }

    /// Both devices gave the same turn another day. Put off there, it is still that turn;
    /// where the day was chosen there, its repeat goes on from it.
    #[test]
    fn a_task_on_the_other_sides_day_is_on_the_turn_it_has_there() {
        use cal_core::spawn::next_recurrence_instance;

        let task: cal_core::Task = serde_json::from_value(json!({
            "id": "t",
            "list_id": "l",
            "title": "Müll",
            "status": "open",
            "priority": "medium",
            "scheduled_date": "2026-08-10",
            "moved_from": { "scheduled": { "from": "2026-08-07", "to": "2026-08-10" } },
            "recurrence": {
                "frequency": "weekly",
                "interval": 1,
                "day_of_week": null,
                "day_of_month": null,
                "end": { "type": "never" },
            },
            "assignees": [],
            "reminders": [],
            "created_at": "2026-08-01T00:00:00Z",
            "updated_at": "2026-08-01T00:00:00Z",
        }))
        .expect("a task");
        let day = |day| chrono::NaiveDate::from_ymd_opt(2026, 8, day);

        let take = |field, value: &str, moved| {
            take_remote_task_field(&task, field, &json!(value), moved).expect("the side taken")
        };
        let put_off = r#"{ "from": "2026-08-07", "to": "2026-08-09" }"#;
        let taken = take("scheduled_date", "2026-08-09", Some(put_off));
        assert_eq!(taken.scheduled_date, day(9));
        let moved = taken.moved_from.scheduled.expect("its own day");
        assert_eq!((moved.from, moved.to), (day(7), day(9)));

        let chosen = take("scheduled_date", "2026-08-09", None);
        assert_eq!(chosen.scheduled_date, day(9));
        assert_eq!(chosen.moved_from, Default::default());

        let titled = take("title", "Papier", None);
        assert_eq!(titled.moved_from, task.moved_from);

        // Taken off its day there, and given a deadline here: it still has its own day, whether
        // the deadline stays or goes as well.
        let off = r#"{ "from": "2026-08-07", "to": null, "due": null }"#;
        let here = cal_core::Task {
            scheduled_date: day(7),
            deadline_date: day(13),
            moved_from: Default::default(),
            ..task.clone()
        };
        let none = json!(null);
        let off = take_remote_task_field(&here, "scheduled_date", &none, Some(off)).unwrap();
        let days = |task: &cal_core::Task| {
            let next = next_recurrence_instance(task, chrono::NaiveDate::MIN).expect("a turn");
            (next.scheduled_date, next.deadline_date)
        };
        assert_eq!(days(&off), (day(14), day(20)));
        let open = take_remote_task_field(&off, "deadline_date", &none, None).unwrap();
        assert_eq!(days(&open), (day(14), None));

        // Taken off its day here, and its deadline chosen anew there.
        let mut off = cal_core::Task {
            deadline_date: day(10),
            ..here.clone()
        };
        let before = off.clone();
        off.scheduled_date = None;
        note_moves(&mut off, &before);
        let late = json!("2026-08-12");
        let late = take_remote_task_field(&off, "deadline_date", &late, None).unwrap();
        assert_eq!(days(&late), (day(14), day(19)));

        // What it was due on goes, and with that its own day: it begins on the one it is on.
        let mut planned = cal_core::Task {
            scheduled_date: None,
            ..before.clone()
        };
        let before = planned.clone();
        planned.scheduled_date = day(8);
        note_moves(&mut planned, &before);
        let open = take_remote_task_field(&planned, "deadline_date", &none, None).unwrap();
        assert_eq!(days(&open), (day(15), None));
    }

    /// Taking the other device's side of a conflict: a zone field is set as
    /// it came, and a repeat recorded by a build before 0.3.0 brings its zone
    /// onto the event instead of being read without it (T1, T5).
    #[test]
    fn taking_the_other_side_puts_the_zone_on_the_event() {
        let series: cal_core::Event = serde_json::from_value(json!({
            "id": "s",
            "calendar_id": "c",
            "title": "Planung",
            "start": "2026-12-14T08:00:00Z",
            "end": "2026-12-14T09:00:00Z",
            "all_day": false,
            "recurrence": { "rrule": "FREQ=WEEKLY", "exceptions": [] },
            "tzid": "Europe/Berlin",
            "end_tzid": "Europe/Berlin",
            "reminders": [],
            "attendees": [],
            "created_at": "2026-12-01T00:00:00Z",
            "updated_at": "2026-12-01T00:00:00Z",
        }))
        .expect("an event");

        let moved = take_remote_event_field(
            &series,
            "tzid",
            Some(r#""Europe/Berlin""#),
            &json!("America/New_York"),
        )
        .expect("the zone taken");
        assert_eq!(moved.tzid.as_deref(), Some("America/New_York"));
        assert_eq!(moved.end_tzid.as_deref(), Some("Europe/Berlin"));

        let legacy_rule = json!({
            "rrule": "FREQ=WEEKLY;BYDAY=TU",
            "exceptions": [],
            "tzid": "Asia/Tokyo",
        });
        let taken = take_remote_event_field(&series, "recurrence", None, &legacy_rule)
            .expect("the repeat taken");
        assert_eq!(
            taken.recurrence.as_ref().map(|r| r.rrule.as_str()),
            Some("FREQ=WEEKLY;BYDAY=TU")
        );
        assert_eq!(taken.tzid.as_deref(), Some("Asia/Tokyo"));
        assert_eq!(taken.end_tzid.as_deref(), Some("Asia/Tokyo"));

        // A repeat written by 0.3.0 leaves the zones as the row has them.
        let rule = json!({ "rrule": "FREQ=DAILY", "exceptions": [] });
        let current_local = r#"{"rrule":"FREQ=WEEKLY","exceptions":[]}"#;
        let kept = take_remote_event_field(&series, "recurrence", Some(current_local), &rule)
            .expect("the repeat taken");
        assert_eq!(kept.tzid.as_deref(), Some("Europe/Berlin"));
        assert_eq!(kept.end_tzid.as_deref(), Some("Europe/Berlin"));

        // Recorded by a build before 0.3.0: this side's rule named its zone,
        // so the other side's rule without one ran on UTC, and no rule had
        // none. Taking either leaves the event without a zone, as it did
        // there.
        let older_local = r#"{"rrule":"FREQ=WEEKLY","exceptions":[],"tzid":"Europe/Berlin"}"#;
        let on_utc = take_remote_event_field(&series, "recurrence", Some(older_local), &rule)
            .expect("the repeat taken");
        assert_eq!(
            on_utc.recurrence.as_ref().map(|r| r.rrule.as_str()),
            Some("FREQ=DAILY")
        );
        assert_eq!((on_utc.tzid, on_utc.end_tzid), (None, None));
        let single =
            take_remote_event_field(&series, "recurrence", Some(older_local), &Value::Null)
                .expect("the repeat taken");
        assert!(single.recurrence.is_none());
        assert_eq!((single.tzid, single.end_tzid), (None, None));
    }

    /// An event's UID is set once at the create (file import I4): a row that
    /// lacks it on one device and has it on another is never a question for
    /// the user.
    #[test]
    fn an_events_uid_is_never_a_conflict() {
        assert!(!conflict_still_genuine(
            ConflictKind::Event,
            "ical_uid",
            &Value::Null,
            &json!("imported-1@example.test"),
        ));
    }

    #[test]
    fn non_recurrence_kinds_pass_values_through_unchanged() {
        // For kinds without a recurrence type the helper is a no-op, so it can't
        // accidentally normalize an unrelated field.
        let v = json!({ "frequency": "daily" });
        assert_eq!(canonicalize_recurrence(ConflictKind::Calendar, &v), v);
    }
}
