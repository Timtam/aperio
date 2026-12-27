//! Exchange Web Services (EWS) adapter.
//!
//! EWS is the SOAP-over-HTTP API Microsoft shipped for on-premise
//! Exchange servers and a handful of Exchange-alike products
//! (Kerio Connect, Zimbra-with-EWS-plugin, …). It's the lowest-
//! common-denominator API in the Microsoft ecosystem — once Exchange
//! Online started pushing customers towards Graph the EWS surface
//! stopped growing, but on-premise installs still rely on it as
//! their default external interface.
//!
//! Feature surface (built up incrementally across phases):
//!
//!   - **Calendar** (Phase 6f.1a/1b/1c): `IPF.Appointment` folders,
//!     `SyncFolderItems` deltas into a local cache, enriched by
//!     `GetItem` (series are cached as masters with their recurrence),
//!     full CRUD including recurring-master series editing.
//!   - **Tasks** (Phase 6f.2): `IPF.Task` folders, `<t:Task>` items,
//!     full CRUD without recurrence (recurring tasks are out of
//!     scope for the first cut).
//!   - **Contacts** (Phase 10e): `IPF.Contact` folders,
//!     `<t:Contact>` items, full CRUD with indexed property
//!     handling for emails / phone numbers and a client-side
//!     fan-out for cross-list search.
//!
//! Auth + transport:
//!
//!   - Manual server URL (no `Autodiscover.svc` resolution yet)
//!   - Basic auth (no NTLM, no OAuth-against-EWS for Online)
//!   - 5-minute listing-cache TTL across all three feature surfaces,
//!     mirroring CalDAV / Google / Graph

pub mod api;

/// A bundled tzdata zone by name, for tests: cal-zone's zones are no
/// constants.
#[cfg(test)]
pub(crate) fn test_zone(name: &str) -> cal_core::Zone {
    cal_core::Zone::named(name).unwrap_or_else(|| panic!("{name} is a bundled zone"))
}
pub mod auth;
pub mod autodiscover;
pub mod contacts;
pub mod error;
mod kept_invitation;
pub mod mapping;
mod series_create;
pub mod soap;
pub mod tasks;
pub mod windows_tz;
pub mod zone_definition;

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use async_trait::async_trait;
use cal_core::{
    AttendeeStatus, Calendar, CalendarFeature, ChangeSet, Contact, ContactList, ContactsFeature,
    DateRange, Error as CoreError, Event, FreeBusy, ItemRef, NewContact, NewEvent, NewTask,
    Result as CoreResult, Task, TaskList, TasksFeature,
};
use tokio::sync::Mutex;

use crate::api::SyncedFolderState;
use crate::mapping::{to_event, ParsedItem};
use crate::windows_tz::ServerTimeZones;

pub use auth::BasicCredentials;
pub use autodiscover::{discover, discover_client, DiscoveredEndpoints};
pub use error::{EwsError, EwsResult};

use crate::api::EwsClient;

#[derive(Debug)]
pub struct EwsAdapter {
    client: EwsClient,
    calendars_cache: Mutex<Option<(Vec<Calendar>, chrono::DateTime<chrono::Utc>)>>,
    task_lists_cache: Mutex<Option<(Vec<TaskList>, chrono::DateTime<chrono::Utc>)>>,
    contact_lists_cache: Mutex<Option<(Vec<ContactList>, chrono::DateTime<chrono::Utc>)>>,
    /// GAL enumeration is a 39-prefix ResolveNames walk that
    /// burns ~3-5 seconds plus full server round-trips. Cache
    /// the result for half an hour so a second panel open
    /// inside the same session is instant, and a `gal_fetch_lock`
    /// dedupes concurrent first-call attempts (e.g. React
    /// StrictMode's double-invocation in dev) so the server
    /// never sees the parallel double-walk.
    gal_cache: Mutex<Option<(Vec<Contact>, chrono::DateTime<chrono::Utc>)>>,
    gal_fetch_lock: Mutex<()>,
    /// The Windows zone ids the server knows, asked on the first write that
    /// needs them (decision 41a). `None` until then.
    server_zones: Mutex<Option<ServerTimeZones>>,
    listing_ttl: chrono::Duration,
    gal_ttl: chrono::Duration,
    /// Per-folder cache for the Outlook-style `SyncFolderItems`
    /// read path. Keyed by the Aperio calendar id (the encoded
    /// `<folder-id>|<change-key>` form). Each entry holds every
    /// item the adapter has ever heard about for that folder
    /// plus the server-issued sync cookie so the next round only
    /// pulls deltas.
    ///
    /// Lives in memory by default. When the plugin's
    /// `InitConfig.state_dir` is set, the adapter additionally
    /// loads the prior state at construction time and writes it
    /// back after every successful refresh — so an app restart
    /// resumes from a delta-sync against the persisted cookie
    /// instead of doing a full re-sync of every folder.
    events_sync: Mutex<HashMap<String, SyncedFolderState>>,
    /// Host-supplied directory for persistent state. `None`
    /// disables persistence entirely (test path, smoke-test
    /// ephemeral instances).
    state_dir: Option<PathBuf>,
}

impl EwsAdapter {
    pub fn new(endpoint: String, credentials: BasicCredentials) -> Self {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(30))
            // Some on-premise Exchange installs sit behind an
            // SSL-terminating proxy that issues a 301 to the
            // canonicalised host; reqwest follows up to 10 redirects
            // by default which is plenty.
            .build()
            .expect("reqwest client");
        Self {
            client: EwsClient::new(endpoint, credentials, http),
            calendars_cache: Mutex::new(None),
            task_lists_cache: Mutex::new(None),
            contact_lists_cache: Mutex::new(None),
            gal_cache: Mutex::new(None),
            gal_fetch_lock: Mutex::new(()),
            server_zones: Mutex::new(None),
            listing_ttl: chrono::Duration::minutes(5),
            gal_ttl: chrono::Duration::minutes(30),
            events_sync: Mutex::new(HashMap::new()),
            state_dir: None,
        }
    }

    /// Attach a persistent state directory. Called by the plugin's
    /// `open_instance` when the host provides one (production
    /// path); leaves the adapter in pure-memory mode when omitted
    /// (test path / smoke-test ephemeral instances).
    ///
    /// On attach the constructor synchronously loads the previous
    /// sync state from `<dir>/events_sync.json` (best-effort:
    /// missing/corrupt → start from scratch + log). Subsequent
    /// successful refreshes write back atomically.
    pub fn with_state_dir(mut self, dir: PathBuf) -> Self {
        // Best-effort load: a missing or malformed file is not
        // fatal — a full re-sync recovers either way. We log so
        // an unexpected deserialize failure shows up in the
        // protocol viewer.
        let path = dir.join("events_sync.json");
        match std::fs::read(&path) {
            Ok(bytes) => match serde_json::from_slice::<HashMap<String, SyncedFolderState>>(&bytes)
            {
                Ok(restored) => {
                    let count = restored.len();
                    // Replace the empty Mutex with the loaded
                    // map. Safe because nothing has touched
                    // `self.events_sync` yet (we're still inside
                    // `with_state_dir`).
                    self.events_sync = Mutex::new(restored);
                    tracing::debug!(
                        target: "adapter_ews::sync",
                        path = %path.display(),
                        folders = count,
                        "loaded persisted sync state",
                    );
                }
                Err(err) => {
                    tracing::warn!(
                        target: "adapter_ews::sync",
                        path = %path.display(),
                        ?err,
                        "couldn't deserialize sync state; starting fresh",
                    );
                }
            },
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                // First run for this account; no state to load.
            }
            Err(err) => {
                tracing::warn!(
                    target: "adapter_ews::sync",
                    path = %path.display(),
                    ?err,
                    "couldn't read sync state; starting fresh",
                );
            }
        }
        self.state_dir = Some(dir);
        self
    }

    /// Snapshot the current sync map to disk. Called from
    /// `refresh_and_read_events` after each successful round so
    /// the next process boot can resume from the persisted
    /// cookie. Atomic via write-then-rename so a crash during
    /// the serialise can't leave a half-written file that fails
    /// to deserialize next boot.
    ///
    /// Best-effort: failures log but don't fail the refresh —
    /// the next round will retry, and the worst case is "next
    /// boot does a full re-sync", same as before persistence
    /// shipped.
    async fn persist_events_sync(&self, snapshot: &HashMap<String, SyncedFolderState>) {
        let Some(dir) = self.state_dir.as_ref() else {
            return;
        };
        let path = dir.join("events_sync.json");
        let tmp = dir.join("events_sync.json.tmp");
        let bytes = match serde_json::to_vec(snapshot) {
            Ok(b) => b,
            Err(err) => {
                tracing::warn!(
                    target: "adapter_ews::sync",
                    ?err,
                    "couldn't serialize sync state",
                );
                return;
            }
        };
        // The actual file I/O is sync; run it on the blocking
        // pool so we don't stall the async runtime on slow disks.
        let path_for_task = path.clone();
        let tmp_for_task = tmp.clone();
        let result = tokio::task::spawn_blocking(move || -> std::io::Result<()> {
            std::fs::write(&tmp_for_task, &bytes)?;
            std::fs::rename(&tmp_for_task, &path_for_task)?;
            Ok(())
        })
        .await;
        match result {
            Ok(Ok(())) => {}
            Ok(Err(err)) => {
                tracing::warn!(
                    target: "adapter_ews::sync",
                    path = %path.display(),
                    ?err,
                    "couldn't write sync state",
                );
            }
            Err(err) => {
                // JoinError from spawn_blocking — pool shutdown
                // or the task panicked. Log + move on.
                tracing::warn!(
                    target: "adapter_ews::sync",
                    ?err,
                    "sync state write task failed",
                );
            }
        }
    }

    async fn cached_calendars(&self) -> Option<Vec<Calendar>> {
        let guard = self.calendars_cache.lock().await;
        let (items, ts) = guard.as_ref()?;
        let age = chrono::Utc::now().signed_duration_since(*ts);
        if age >= chrono::Duration::zero() && age < self.listing_ttl {
            Some(items.clone())
        } else {
            None
        }
    }

    async fn cached_task_lists(&self) -> Option<Vec<TaskList>> {
        let guard = self.task_lists_cache.lock().await;
        let (items, ts) = guard.as_ref()?;
        let age = chrono::Utc::now().signed_duration_since(*ts);
        if age >= chrono::Duration::zero() && age < self.listing_ttl {
            Some(items.clone())
        } else {
            None
        }
    }

    async fn cached_contact_lists(&self) -> Option<Vec<ContactList>> {
        let guard = self.contact_lists_cache.lock().await;
        let (items, ts) = guard.as_ref()?;
        let age = chrono::Utc::now().signed_duration_since(*ts);
        if age >= chrono::Duration::zero() && age < self.listing_ttl {
            Some(items.clone())
        } else {
            None
        }
    }

    /// Cached read of the GAL contact set. The actual fetch is
    /// expensive (39 ResolveNames round-trips) so we cache the
    /// whole result for `gal_ttl` (30 min) and dedupe concurrent
    /// callers via `gal_fetch_lock` — without that, React
    /// StrictMode's double-effect-invocation in dev fires two
    /// parallel walks, doubling the load on Exchange (which
    /// then throttles, compounding the wait).
    async fn get_gal_contacts_cached(&self) -> CoreResult<Vec<Contact>> {
        // Fast path: cache hit without ever touching the
        // dedupe lock. Concurrent fast-path readers all walk
        // straight through.
        if let Some(cached) = self.cached_gal().await {
            tracing::debug!(
                target: "adapter_ews::gal",
                cached = cached.len(),
                "GAL cache hit",
            );
            return Ok(cached);
        }
        // Slow path: take the dedupe lock and re-check the cache
        // inside the critical section. The first arrival does
        // the actual fetch and populates the cache; every other
        // caller blocks on `_lock`, then sees the cache hit on
        // re-check and exits.
        let _lock = self.gal_fetch_lock.lock().await;
        if let Some(cached) = self.cached_gal().await {
            return Ok(cached);
        }
        let started = chrono::Utc::now();
        let fresh = contacts::get_contacts(&self.client, contacts::GAL_LIST_ID)
            .await
            .map_err(to_core_error)?;
        *self.gal_cache.lock().await = Some((fresh.clone(), chrono::Utc::now()));
        tracing::debug!(
            target: "adapter_ews::gal",
            count = fresh.len(),
            elapsed_ms = chrono::Utc::now()
                .signed_duration_since(started)
                .num_milliseconds(),
            "GAL fetched and cached",
        );
        Ok(fresh)
    }

    async fn cached_gal(&self) -> Option<Vec<Contact>> {
        let guard = self.gal_cache.lock().await;
        let (items, ts) = guard.as_ref()?;
        let age = chrono::Utc::now().signed_duration_since(*ts);
        if age >= chrono::Duration::zero() && age < self.gal_ttl {
            Some(items.clone())
        } else {
            None
        }
    }

    /// Drive a `SyncFolderItems` delta against `calendar_id`,
    /// merge the changes into the per-folder cache, then translate
    /// the cached items into cal-core Events.
    ///
    /// Filtering rules:
    ///   - Recurring masters always pass through (the frontend
    ///     expander computes occurrences within the visible range).
    ///   - Single events pass through only when their start/end
    ///     overlap `[range.start, range.end]`. Cached singles
    ///     outside the window stay in the cache (the next call for
    ///     a different range surfaces them) but don't bloat the
    ///     returned vec.
    ///
    /// On `ErrorInvalidSyncStateData`, we discard the cookie + the
    /// cached items and retry once with a fresh full sync. That
    /// recovers from server-side state expiry / mailbox rebuilds
    /// without surfacing a user-visible error.
    async fn refresh_and_read_events(
        &self,
        calendar_id: &str,
        range: DateRange,
    ) -> EwsResult<Vec<Event>> {
        // Lock the map briefly to take the current state, run the
        // sync without holding the global lock, then re-acquire to
        // write back. Concurrent calls to refresh_and_read_events
        // for DIFFERENT folders proceed in parallel; same-folder
        // concurrent callers serialise on the second take.
        let prior = {
            let mut guard = self.events_sync.lock().await;
            Self::from_current_parser(guard.remove(calendar_id).unwrap_or_default())
        };
        let mut updated =
            match api::sync_events_to_completion(&self.client, calendar_id, prior).await {
                Ok(s) => s,
                Err(err) if is_sync_state_invalid(&err) => {
                    tracing::warn!(
                        target: "adapter_ews::sync",
                        calendar = %calendar_id,
                        "SyncFolderItems cookie invalid; doing a full re-sync",
                    );
                    api::sync_events_to_completion(
                        &self.client,
                        calendar_id,
                        SyncedFolderState::default(),
                    )
                    .await?
                }
                Err(err) => return Err(err),
            };
        updated.parser = api::ITEM_PARSER;

        // Translate cached items to cal-core Events. The map order
        // is non-deterministic; the frontend sorts events anyway,
        // so we don't bother stabilising here.
        let cache_size = updated.items.len();
        let mut translate_failures = 0usize;
        let mut skipped_occurrence = 0usize;
        let mut filtered_out_of_range = 0usize;
        let mut overrides_emitted = 0usize;
        let mut masters_emitted = 0usize;
        let mut singles_emitted = 0usize;
        let mut out: Vec<Event> = Vec::with_capacity(updated.items.len());
        for item in updated.items.values() {
            let before = out.len();
            match emit_item_events(item, calendar_id, range, &mut out) {
                // `out.len() - before - 1` is the count of synthetic
                // override events pushed ahead of the base event.
                Ok(ItemEmit::Master) => {
                    masters_emitted += 1;
                    overrides_emitted += out.len() - before - 1;
                }
                Ok(ItemEmit::Single) => {
                    singles_emitted += 1;
                    overrides_emitted += out.len() - before - 1;
                }
                Ok(ItemEmit::SkippedOccurrence) => skipped_occurrence += 1,
                Ok(ItemEmit::SkippedOutOfRange) => filtered_out_of_range += 1,
                Err(err) => {
                    // Per-item failure (an unsupported recurrence shape, a
                    // missing Start/End): log and drop the row rather than
                    // failing the whole refresh.
                    translate_failures += 1;
                    tracing::warn!(
                        target: "adapter_ews::sync",
                        item_id = %item.item_id,
                        ?err,
                        "skipping item: could not translate to cal-core Event",
                    );
                }
            }
        }

        let cancelled_emitted = out.iter().filter(|e| e.cancelled).count();
        tracing::info!(
            target: "adapter_ews::sync",
            calendar = %calendar_id,
            cache_size,
            singles_emitted,
            masters_emitted,
            overrides_emitted,
            cancelled_emitted,
            filtered_out_of_range,
            skipped_occurrence,
            translate_failures,
            "EWS get_events: cache → cal-core",
        );

        // Write the updated state back into the map for the next
        // round to consume.
        let snapshot = {
            let mut guard = self.events_sync.lock().await;
            guard.insert(calendar_id.to_string(), updated);
            // Clone the full map so the persist runs without
            // holding the lock — the file write hops over to a
            // blocking task, and we don't want other folders'
            // refreshes blocking on disk I/O.
            guard.clone()
        };
        self.persist_events_sync(&snapshot).await;
        Ok(out)
    }

    /// Whether writing this edge could name a zone: one with a zone on an event
    /// that is not all-day (`cal_core::written_zone`, decision 46a).
    fn writes_a_zone(zone: Option<&str>, all_day: bool) -> bool {
        cal_core::written_zone(zone, all_day).is_some()
    }

    /// A folder state filled by an older item parser is dropped, so the folder
    /// is drained again from scratch (see [`api::ITEM_PARSER`]).
    fn from_current_parser(state: SyncedFolderState) -> SyncedFolderState {
        if state.parser < api::ITEM_PARSER {
            SyncedFolderState::default()
        } else {
            state
        }
    }

    /// The Windows zone ids this server knows, asked once and kept for the
    /// adapter's life (decision 41a). A server that answers with none is kept
    /// as knowing none, and the CLDR ids are written as before. A failed
    /// request, or an answer that cannot be read, is not kept: the CLDR ids
    /// are written and the next save asks again.
    async fn server_zones(&self) -> Option<ServerTimeZones> {
        let mut known = self.server_zones.lock().await;
        if known.is_none() {
            match api::server_time_zones(&self.client).await {
                Ok(zones) => {
                    tracing::info!(
                        target: "adapter_ews::zones",
                        known = zones.len(),
                        "the server's Windows time zones",
                    );
                    *known = Some(zones);
                }
                Err(err) => {
                    tracing::warn!(
                        target: "adapter_ews::zones",
                        ?err,
                        "could not ask the server which time zones it knows; writing CLDR ids",
                    );
                }
            }
        }
        known.clone()
    }

    /// The token the host keeps for an EWS events folder:
    /// `zt-{translation}~{device zone}:{cookie}` — the `SyncFolderItems`
    /// cookie, prefixed with what the emitted events were made with
    /// ([`Self::emitted_with`]). The host stores a token only together with
    /// the change set it came with, so a token naming this build's translation
    /// and this device's zone proves the host holds events made by them.
    fn events_token(cookie: Option<&str>) -> Option<String> {
        cookie.map(|cookie| format!("zt-{}:{cookie}", Self::emitted_with()))
    }

    /// What the emitted events depend on beyond Exchange's data: the zone
    /// translation ([`windows_tz::translation_id`]), and the device's zone. An
    /// all-day series' start, its exceptions and the slot in its single
    /// changes' ids are the device's local midnights (`all_day_anchor`,
    /// decision 215), so a device that moved to another zone reads the folder
    /// again rather than keep ids no write finds any more (decision 216).
    fn emitted_with() -> String {
        format!(
            "{}~{}",
            windows_tz::translation_id(),
            iana_time_zone::get_timezone().unwrap_or_default()
        )
    }

    /// A host token split into the zone translation it names, if any, and the
    /// cookie. A token from a build before the prefix is the bare cookie; an
    /// EWS cookie is base64, which has no `-` or `:`.
    fn split_events_token(token: &str) -> (Option<&str>, &str) {
        match token
            .strip_prefix("zt-")
            .and_then(|rest| rest.split_once(':'))
        {
            Some((translation, cookie)) => (Some(translation), cookie),
            None => (None, token),
        }
    }

    /// Incremental sibling of [`refresh_and_read_events`] backing
    /// [`CalendarFeature::get_events_delta`]. Drives one `SyncFolderItems`
    /// delta, persists the merged per-folder state, and hands the host a
    /// `ChangeSet` to fold into its snapshot cache.
    ///
    /// The host replaces wholesale whenever it has no prior token OR we
    /// flag `full_resync`; in both cases `changes` must be the COMPLETE
    /// in-range set. We declare a full resync when our own per-folder
    /// state had no cookie (cold), when the host passed no `since_token`,
    /// when the server invalidated the cookie and we re-drained from
    /// scratch, or when the host's token names another zone translation
    /// than this build's (see [`Self::events_token`]; the cached folder is
    /// emitted again without a re-drain). Otherwise the result is purely
    /// incremental: changed items translated (masters keep their RRULE plus
    /// synthetic in-range overrides) and the deleted EWS ItemIds verbatim —
    /// those are the provider-native ids the host removes by `native_id`,
    /// which fans a master's deletion out to its cached occurrence overrides.
    async fn refresh_events_delta(
        &self,
        calendar_id: &str,
        range: DateRange,
        since_token: Option<&str>,
    ) -> EwsResult<ChangeSet<Event>> {
        let prior = {
            let mut guard = self.events_sync.lock().await;
            Self::from_current_parser(guard.remove(calendar_id).unwrap_or_default())
        };
        // Host-authoritative cursor. The snapshot cache the host folds this
        // delta into is keyed to `since_token`, so we MUST drain from THAT,
        // not from our own persisted cookie. `get_events` (the reminder
        // scan's read path) shares this same per-folder state and advances +
        // persists the cookie on its own schedule; draining from our cookie
        // would then silently skip every change that read already consumed
        // but the host never saw — leaving edited events stuck at their old
        // time until a full resync. We keep the accumulated `items` (so a
        // changed recurring master still emits with its overrides) and only
        // reset the cursor to the host's. With no `since_token`, or when our
        // own snapshot is cold (no cookie/items to merge a delta into), the
        // host replaces wholesale, so we drain the COMPLETE folder from
        // scratch instead.
        let adapter_warm = prior.sync_state.is_some();
        let mut force_full = since_token.is_none() || !adapter_warm;
        // The host's snapshot holds events translated with the zone
        // translation, and read on the device zone, its token names. A token
        // from another translation or zone — an older build's, one without the
        // prefix, or one from before the device moved — gets every cached item
        // emitted again from what Exchange sent, so no view keeps a zone an
        // old table read, and no edit writes that zone back to Exchange under
        // a new id. Nothing is re-drained: the cookie inside the token still
        // resumes the drain. The host stores a token only together with the
        // change set it came with, so an emit it never stored is emitted again.
        let (token_translation, cookie) = match since_token {
            Some(token) => {
                let (translation, cookie) = Self::split_events_token(token);
                (translation, Some(cookie))
            }
            None => (None, None),
        };
        let translation_current = token_translation == Some(Self::emitted_with().as_str());
        let seed = match cookie {
            Some(tok) if adapter_warm => SyncedFolderState {
                sync_state: Some(tok.to_string()),
                ..prior
            },
            _ => SyncedFolderState::default(),
        };
        let (updated, changed_ids, deleted_ids) =
            match api::sync_events_delta(&self.client, calendar_id, seed).await {
                Ok(t) => t,
                Err(err) if is_sync_state_invalid(&err) => {
                    tracing::warn!(
                        target: "adapter_ews::sync",
                        calendar = %calendar_id,
                        "SyncFolderItems cookie invalid; doing a full re-sync",
                    );
                    // A from-scratch re-drain returns the whole folder;
                    // flag a full resync so the host wipes rows that
                    // vanished while the cookie was stale instead of
                    // merging a partial set.
                    force_full = true;
                    api::sync_events_delta(&self.client, calendar_id, SyncedFolderState::default())
                        .await?
                }
                Err(err) => return Err(err),
            };

        // Folder-complete emit: the host caches the whole folder and
        // serves every view range from that single snapshot, so we emit
        // every item regardless of the caller's `range`. An unbounded
        // range disables the single/override range filter inside
        // `emit_item_events` without duplicating its recurrence logic.
        // (Masters always pass anyway; the frontend expander windows them.)
        let full = DateRange::new(
            chrono::DateTime::<chrono::Utc>::MIN_UTC,
            chrono::DateTime::<chrono::Utc>::MAX_UTC,
        );
        let emit_all = force_full || !translation_current;
        let change_set = if emit_all {
            let mut changes = Vec::with_capacity(updated.items.len());
            for item in updated.items.values() {
                emit_into(item, calendar_id, full, &mut changes);
            }
            ChangeSet {
                changes,
                deletions: Vec::new(),
                new_token: Self::events_token(updated.sync_state.as_deref()),
                full_resync: true,
                // EWS SyncFolderItems keeps the whole folder in `items`,
                // and we emit it unfiltered above — the host may treat
                // this snapshot as covering any range (unbounded window).
                complete: true,
                unfetched: Vec::new(),
            }
        } else {
            let mut changes = Vec::new();
            for id in &changed_ids {
                if let Some(item) = updated.items.get(id) {
                    emit_into(item, calendar_id, full, &mut changes);
                }
            }
            ChangeSet {
                changes,
                deletions: deleted_ids,
                new_token: Self::events_token(updated.sync_state.as_deref()),
                full_resync: false,
                // Incremental, but still folder-complete: the cache holds
                // the whole folder from the prior full sync and this merge
                // keeps it current.
                complete: true,
                unfetched: Vec::new(),
            }
        };

        // Persist the merged state for the next round (mirrors
        // refresh_and_read_events: clone the map, then write off-lock).
        let snapshot = {
            let mut guard = self.events_sync.lock().await;
            guard.insert(calendar_id.to_string(), updated);
            guard.clone()
        };
        self.persist_events_sync(&snapshot).await;

        tracing::info!(
            target: "adapter_ews::sync",
            calendar = %calendar_id,
            full_resync = change_set.full_resync,
            changes = change_set.changes.len(),
            deletions = change_set.deletions.len(),
            range_start = %range.start.to_rfc3339(),
            range_end = %range.end.to_rfc3339(),
            "EWS get_events_delta: drain → ChangeSet (folder-complete)",
        );
        Ok(change_set)
    }

    /// Shared probe logic for the Tasks/Contacts delta read. Runs the
    /// cheap IdOnly `SyncFolderItems` probe against `list_id` and reports
    /// whether the caller must do a full `FindItem` re-read, with the fresh
    /// cookie.
    ///
    /// The probe starts from the host's `since_token` and from nothing else:
    /// that one stands for the rows the host has. A cookie remembered here
    /// would be ahead of them whenever the read after the probe failed or the
    /// host dropped its rows, and the next probe would find nothing new. A full
    /// read is forced when the folder changed, the cookie aged out, or
    /// `since_token` is `None` (the host then replaces wholesale and `changes`
    /// must be the complete set).
    async fn probe_list_changes(
        &self,
        list_id: &str,
        since_token: Option<&str>,
    ) -> EwsResult<(bool, String)> {
        let outcome = match api::probe_folder_sync(&self.client, list_id, since_token).await {
            Ok(o) => o,
            Err(err) if is_sync_state_invalid(&err) => {
                tracing::warn!(
                    target: "adapter_ews::sync",
                    list = %list_id,
                    "SyncFolderItems probe cookie invalid; re-probing from scratch",
                );
                // Cold re-probe; a stale cookie means the cached snapshot
                // may be wrong, so force the full re-read.
                let mut o = api::probe_folder_sync(&self.client, list_id, None).await?;
                o.changed = true;
                o
            }
            Err(err) => return Err(err),
        };
        let need_full = outcome.changed || since_token.is_none();
        Ok((need_full, outcome.sync_state))
    }
}

/// Outcome of translating one cached item, reported back so the full
/// read path can keep its diagnostic counters.
enum ItemEmit {
    /// A recurring master was emitted (plus any in-range overrides).
    Master,
    /// A single event was emitted.
    Single,
    /// A defensive-filtered `Occurrence` row — nothing emitted.
    SkippedOccurrence,
    /// A single event whose slot fell entirely outside `range`.
    SkippedOutOfRange,
}

/// Translate one cached [`ParsedItem`] into cal-core events, pushing them
/// onto `out`, and report what happened.
///
/// Shared by the full read ([`EwsAdapter::refresh_and_read_events`]) and
/// the incremental delta ([`EwsAdapter::refresh_events_delta`]) so both
/// surface series identically. Emission rules:
///   - `Occurrence`-typed rows are dropped defensively — `SyncFolderItems`
///     on a calendar folder shouldn't surface them.
///   - Recurring masters always pass (the frontend expander handles the
///     visible window), and each in-range [`ModifiedOccurrence`] is emitted
///     as a synthetic standalone event at the moved time, carrying the
///     OCCURRENCE's own content where the enrichment could read it
///     (`mapping::override_event`, decision 58a) and the master's where it
///     could not. The master's EXDATE list (built in `to_event`)
///     already vacates the original slot, so the expander doesn't double-
///     render. The synthetic id is derived from the master's, so it shares
///     the master's `native_id` host-side and is purged together with it.
///   - Single events pass only when they overlap `range`.
///
/// [`ModifiedOccurrence`]: crate::mapping::ModifiedOccurrence
fn emit_item_events(
    item: &ParsedItem,
    calendar_id: &str,
    range: DateRange,
    out: &mut Vec<Event>,
) -> EwsResult<ItemEmit> {
    if item
        .item_type
        .as_deref()
        .map(|t| t.eq_ignore_ascii_case("Occurrence"))
        .unwrap_or(false)
    {
        return Ok(ItemEmit::SkippedOccurrence);
    }
    let ev = to_event(item.clone(), calendar_id)?;
    // Range filter applies to singles only; masters carry a recurrence and
    // the frontend expander handles the window.
    if ev.recurrence.is_none() && (ev.end < range.start || ev.start >= range.end) {
        return Ok(ItemEmit::SkippedOutOfRange);
    }
    if !item.modified_occurrences.is_empty() {
        for ov in &item.modified_occurrences {
            if ov.end < range.start || ov.start >= range.end {
                continue;
            }
            // The occurrence's OWN content where the enrichment could read it,
            // the master's where it could not (decision 58a). The id is
            // `{master}::rid::{original_start}` either way — the shape CalDAV
            // and Google emit, and the only one the shared frontend takes for
            // an occurrence rather than a standalone event.
            out.push(crate::mapping::override_event(&ev, item, ov, calendar_id)?);
        }
    }
    let outcome = if ev.recurrence.is_some() {
        ItemEmit::Master
    } else {
        ItemEmit::Single
    };
    out.push(ev);
    Ok(outcome)
}

/// `emit_item_events` for callers that don't track counters: a per-item
/// translation failure is logged and the row dropped, never fatal to the
/// surrounding drain.
fn emit_into(item: &ParsedItem, calendar_id: &str, range: DateRange, out: &mut Vec<Event>) {
    if let Err(err) = emit_item_events(item, calendar_id, range, out) {
        tracing::warn!(
            target: "adapter_ews::sync",
            item_id = %item.item_id,
            ?err,
            "delta: skipping item that could not translate to cal-core Event",
        );
    }
}

/// EWS reports an expired / unknown sync cookie via the
/// `ErrorInvalidSyncStateData` response code. The SOAP fault
/// surfaces through `check_for_fault` as a `EwsError::Soap`
/// with the code carried in the message. We pattern-match on the
/// substring rather than introducing a typed variant for one
/// case — the alternative happens often enough that the caller
/// branches once.
fn is_sync_state_invalid(err: &EwsError) -> bool {
    matches!(
        err,
        EwsError::Soap { code, .. } if code == "ErrorInvalidSyncStateData",
    )
}

#[async_trait]
impl CalendarFeature for EwsAdapter {
    async fn list_calendars(&self) -> CoreResult<Vec<Calendar>> {
        if let Some(cached) = self.cached_calendars().await {
            tracing::debug!(
                target: "adapter_ews::sync",
                count = cached.len(),
                "EwsAdapter::list_calendars cache hit",
            );
            return Ok(cached);
        }
        let result = api::list_calendars(&self.client).await;
        match &result {
            Ok(fresh) => tracing::info!(
                target: "adapter_ews::sync",
                count = fresh.len(),
                "EwsAdapter::list_calendars fetched",
            ),
            Err(err) => tracing::warn!(
                target: "adapter_ews::sync",
                ?err,
                "EwsAdapter::list_calendars failed",
            ),
        }
        let fresh = result.map_err(to_core_error)?;
        *self.calendars_cache.lock().await = Some((fresh.clone(), chrono::Utc::now()));
        Ok(fresh)
    }

    async fn get_events(&self, calendar_id: &str, range: DateRange) -> CoreResult<Vec<Event>> {
        // INFO-level entry log so a user diagnosing "EWS events
        // don't show up" can immediately tell whether the trait
        // is even being hit — separates "frontend isn't asking"
        // from "frontend is asking but sync fails" / "sync ok but
        // 0 events emitted".
        tracing::info!(
            target: "adapter_ews::sync",
            calendar = %calendar_id,
            range_start = %range.start.to_rfc3339(),
            range_end = %range.end.to_rfc3339(),
            "EwsAdapter::get_events called",
        );
        // SyncFolderItems-backed read path: pull deltas into the
        // per-folder cache, then translate cached ParsedItems to
        // cal-core Events. Masters keep their RRULE; singles are
        // filtered by the date range. Frontend handles the local
        // expansion exactly like CalDAV/iCal.
        let result = self.refresh_and_read_events(calendar_id, range).await;
        if let Err(ref err) = result {
            tracing::warn!(
                target: "adapter_ews::sync",
                calendar = %calendar_id,
                ?err,
                "EwsAdapter::get_events failed",
            );
        }
        result.map_err(to_core_error)
    }

    /// Host-driven incremental read (CACHE-8). Backs the snapshot cache's
    /// per-calendar delta refresh via the same `SyncFolderItems` cookie
    /// the full read uses, so the host only re-pulls the rows Exchange
    /// reports as touched. See `EwsAdapter::refresh_events_delta` for
    /// the full-resync vs. incremental decision and the deletion/native-id
    /// contract.
    async fn get_events_delta(
        &self,
        calendar_id: &str,
        range: DateRange,
        since_token: Option<&str>,
    ) -> CoreResult<ChangeSet<Event>> {
        tracing::info!(
            target: "adapter_ews::sync",
            calendar = %calendar_id,
            has_token = since_token.is_some(),
            "EwsAdapter::get_events_delta called",
        );
        let result = self
            .refresh_events_delta(calendar_id, range, since_token)
            .await;
        if let Err(ref err) = result {
            tracing::warn!(
                target: "adapter_ews::sync",
                calendar = %calendar_id,
                ?err,
                "EwsAdapter::get_events_delta failed",
            );
        }
        result.map_err(to_core_error)
    }

    async fn create_event(&self, calendar_id: &str, event: NewEvent) -> CoreResult<Event> {
        // Only an event with a zone at either edge asks the server which zones
        // it knows (DESIGN-event-time-zone.md, 3d).
        let zones = if Self::writes_a_zone(event.tzid.as_deref(), event.all_day)
            || Self::writes_a_zone(event.end_tzid.as_deref(), event.all_day)
        {
            self.server_zones().await
        } else {
            None
        };
        api::create_event(&self.client, calendar_id, event, zones.as_ref())
            .await
            .map_err(to_write_error)
    }

    async fn created_event_id(
        &self,
        calendar_id: &str,
        event: &NewEvent,
    ) -> CoreResult<Option<String>> {
        api::created_event_id(&self.client, calendar_id, event, event.key_to_look_by()?)
            .await
            .map_err(to_core_error)
    }

    async fn update_event(&self, event: Event) -> CoreResult<Event> {
        // Every timed event but an occurrence asks, not only one with a zone:
        // a zone taken away, or an edge without one beside an edge with one,
        // writes Exchange's own `UTC` zone (decision 99a, T4), which a server
        // may not list; and a moved one writes its zones again (3d). An
        // occurrence writes no zone in place (P3), but a changed one Exchange
        // will not move is created as a single of its own, in the zones its
        // row carries (E6, `api::detach_exception`): one saved with a zone
        // asks too (4e), so an id the server does not know falls away from
        // that single (F3, 41a) rather than refuse it.
        let decoded = crate::mapping::decode_event_id(&event.id);
        let occurrence = crate::mapping::addresses_single_occurrence(&decoded);
        let detached_with_a_zone = decoded.recurrence_id.is_some()
            && (Self::writes_a_zone(event.tzid.as_deref(), event.all_day)
                || Self::writes_a_zone(event.end_tzid.as_deref(), event.all_day));
        let zones = if !event.all_day && (!occurrence || detached_with_a_zone) {
            self.server_zones().await
        } else {
            None
        };
        api::update_event(&self.client, &event, zones.as_ref())
            .await
            .map_err(to_write_error)
    }

    async fn delete_event(&self, event: &ItemRef, send_cancellations: bool) -> CoreResult<()> {
        let seen = event.version.as_deref();
        api::delete_event(&self.client, &event.id, seen, send_cancellations)
            .await
            .map_err(to_write_error)
    }

    async fn get_series_rows(&self, master: &Event) -> CoreResult<Vec<Event>> {
        let item = api::series_item(&self.client, &master.id)
            .await
            .map_err(to_core_error)?;
        // Every row, whatever its date: the whole series is asked for.
        let everywhere = DateRange::new(
            chrono::DateTime::<chrono::Utc>::MIN_UTC,
            chrono::DateTime::<chrono::Utc>::MAX_UTC,
        );
        let mut rows = Vec::new();
        emit_item_events(&item, &master.calendar_id, everywhere, &mut rows)
            .map_err(to_core_error)?;
        Ok(rows)
    }

    fn moves_events(&self) -> bool {
        true
    }

    async fn move_event(
        &self,
        event_id: &str,
        _from_calendar_id: &str,
        to_calendar_id: &str,
    ) -> CoreResult<cal_core::MovedEvent> {
        // The item id alone says where the item is; only the target folder
        // matters to `MoveItem`.
        api::move_event(&self.client, event_id, to_calendar_id)
            .await
            .map_err(to_write_error)
    }

    async fn rename_calendar(&self, calendar_id: &str, new_name: &str) -> CoreResult<()> {
        api::rename_calendar(&self.client, calendar_id, new_name)
            .await
            .map_err(to_write_error)?;
        // Drop the cached calendar list so the next list_calendars
        // round-trip picks up the new display name. The calendar id
        // itself is stable (just the folder EntryID), so the rename's
        // server-side ChangeKey bump doesn't affect it.
        *self.calendars_cache.lock().await = None;
        Ok(())
    }

    async fn get_free_busy(&self, emails: &[&str], range: DateRange) -> CoreResult<Vec<FreeBusy>> {
        api::query_free_busy(&self.client, emails, range)
            .await
            .map_err(to_core_error)
    }

    async fn current_user_email(&self) -> CoreResult<Option<String>> {
        // Not an email (`DOMAIN\user`): None, and the RSVP UI stays hidden
        // rather than guessing wrong.
        Ok(api::own_address(&self.client))
    }

    async fn respond_to_event(
        &self,
        event: &ItemRef,
        status: AttendeeStatus,
        send_response: bool,
    ) -> CoreResult<()> {
        api::respond_to_event(&self.client, &event.id, status, send_response)
            .await
            .map_err(to_write_error)
    }

    /// One occurrence of a series, by the series' MASTER id and the
    /// occurrence's slot: answered on the occurrence's own item
    /// ([`api::respond_to_occurrence`]), never on the master, which would
    /// answer the whole series.
    async fn respond_to_occurrence(
        &self,
        series: &ItemRef,
        occurrence: chrono::DateTime<chrono::Utc>,
        status: AttendeeStatus,
        send_response: bool,
    ) -> CoreResult<()> {
        let decoded = crate::mapping::decode_event_id(&series.id);
        if decoded.kind != crate::mapping::EventIdKind::RecurringMaster {
            return Err(cal_core::Error::InvalidInput(format!(
                "'{}' is no series; an occurrence is answered by its series and slot",
                series.id
            )));
        }
        api::respond_to_occurrence(
            &self.client,
            &decoded.item_id,
            decoded.change_key.as_deref(),
            occurrence,
            status,
            send_response,
        )
        .await
        .map_err(to_write_error)
    }

    /// Skip / cancel a single occurrence of a recurring series.
    ///
    /// The read path surfaces a series as its MASTER (`M:…`); the frontend
    /// expands it client-side, so this receives the MASTER id + the occurrence's
    /// datetime. EWS `DeleteItem` on a master id deletes the WHOLE series, so for
    /// a master we address the one occurrence by `OccurrenceItemId(master, index)`
    /// via [`api::delete_series_occurrence`], which locates the index from the
    /// server's own occurrence dates (the `occurrence` datetime is the target).
    /// With `send_cancellations` the organizer notifies attendees that just this
    /// occurrence was cancelled.
    ///
    /// A genuine Occurrence/Exception id (not produced by the live read path
    /// today, but possible via other callers) still deletes the row it addresses.
    async fn add_event_exdate(
        &self,
        series: &ItemRef,
        occurrence: chrono::DateTime<chrono::Utc>,
        send_cancellations: bool,
    ) -> CoreResult<()> {
        let decoded = crate::mapping::decode_event_id(&series.id);
        if decoded.kind == crate::mapping::EventIdKind::RecurringMaster {
            return api::delete_series_occurrence(
                &self.client,
                &decoded.item_id,
                decoded.change_key.as_deref(),
                occurrence,
                send_cancellations,
            )
            .await
            .map_err(to_write_error);
        }
        api::add_event_exdate(&self.client, &series.id, send_cancellations)
            .await
            .map_err(to_write_error)
    }
}

#[async_trait]
impl TasksFeature for EwsAdapter {
    async fn list_task_lists(&self) -> CoreResult<Vec<TaskList>> {
        if let Some(cached) = self.cached_task_lists().await {
            return Ok(cached);
        }
        let fresh = tasks::list_task_lists(&self.client)
            .await
            .map_err(to_core_error)?;
        *self.task_lists_cache.lock().await = Some((fresh.clone(), chrono::Utc::now()));
        Ok(fresh)
    }

    async fn get_tasks(&self, list_id: &str) -> CoreResult<Vec<Task>> {
        tasks::get_tasks(&self.client, list_id)
            .await
            .map_err(to_core_error)
    }

    /// Host-driven incremental task read (CACHE-8). EWS has no per-item
    /// task delta we can merge cleanly (the cal-core id embeds the
    /// rotating ChangeKey), so this is CTag-style instead: a cheap IdOnly
    /// `SyncFolderItems` probe gates a full `FindItem` re-read. Unchanged
    /// folders return an empty no-op ChangeSet; a changed folder (or the
    /// bootstrap / a token-less call) returns the full task set as a
    /// `full_resync` so the host replaces wholesale.
    async fn get_tasks_delta(
        &self,
        list_id: &str,
        since_token: Option<&str>,
    ) -> CoreResult<ChangeSet<Task>> {
        let (need_full, cookie) = self
            .probe_list_changes(list_id, since_token)
            .await
            .map_err(to_core_error)?;
        if need_full {
            let tasks = tasks::get_tasks(&self.client, list_id)
                .await
                .map_err(to_core_error)?;
            Ok(ChangeSet {
                changes: tasks,
                deletions: Vec::new(),
                new_token: Some(cookie),
                full_resync: true,
                complete: false,
                unfetched: Vec::new(),
            })
        } else {
            Ok(ChangeSet {
                changes: Vec::new(),
                deletions: Vec::new(),
                new_token: Some(cookie),
                full_resync: false,
                complete: false,
                unfetched: Vec::new(),
            })
        }
    }

    async fn create_task(&self, list_id: &str, task: NewTask) -> CoreResult<Task> {
        tasks::create_task(&self.client, list_id, task)
            .await
            .map_err(to_write_error)
    }

    async fn created_task_id(&self, list_id: &str, key: &str) -> CoreResult<Option<String>> {
        tasks::created_task_id(&self.client, list_id, key)
            .await
            .map_err(to_core_error)
    }

    async fn update_task(&self, task: Task) -> CoreResult<Task> {
        tasks::update_task(&self.client, &task)
            .await
            .map_err(to_write_error)
    }

    async fn delete_task(&self, task_id: &str) -> CoreResult<()> {
        tasks::delete_task(&self.client, task_id)
            .await
            .map_err(to_write_error)
    }

    async fn rename_task_list(&self, list_id: &str, new_name: &str) -> CoreResult<()> {
        tasks::rename_task_list(&self.client, list_id, new_name)
            .await
            .map_err(to_write_error)?;
        // Same cache invalidation pattern as `rename_calendar`: drop
        // the cached list so the next list_task_lists round-trip
        // picks up the new display name.
        *self.task_lists_cache.lock().await = None;
        Ok(())
    }

    async fn create_task_list(&self, name: &str, _parent_id: Option<&str>) -> CoreResult<TaskList> {
        let created = tasks::create_task_list(&self.client, name)
            .await
            .map_err(to_write_error)?;
        // Drop the cache so the freshly-created folder shows up on the
        // next listing round-trip.
        *self.task_lists_cache.lock().await = None;
        Ok(created)
    }

    async fn delete_task_list(&self, list_id: &str) -> CoreResult<()> {
        tasks::delete_task_list(&self.client, list_id)
            .await
            .map_err(to_write_error)?;
        *self.task_lists_cache.lock().await = None;
        Ok(())
    }
}

#[async_trait]
impl ContactsFeature for EwsAdapter {
    async fn list_contact_lists(&self) -> CoreResult<Vec<ContactList>> {
        if let Some(cached) = self.cached_contact_lists().await {
            return Ok(cached);
        }
        let fresh = contacts::list_contact_lists(&self.client)
            .await
            .map_err(to_core_error)?;
        *self.contact_lists_cache.lock().await = Some((fresh.clone(), chrono::Utc::now()));
        Ok(fresh)
    }

    async fn get_contacts(&self, list_id: &str) -> CoreResult<Vec<Contact>> {
        if list_id == contacts::GAL_LIST_ID {
            return self.get_gal_contacts_cached().await;
        }
        contacts::get_contacts(&self.client, list_id)
            .await
            .map_err(to_core_error)
    }

    /// Host-driven incremental contact read (CACHE-8). Same CTag-style
    /// probe-gated full re-read as `get_tasks_delta`. The synthetic GAL
    /// list is a ResolveNames walk with no folder to sync, so it returns
    /// `Unsupported` and the host falls back to a full read.
    async fn get_contacts_delta(
        &self,
        list_id: &str,
        since_token: Option<&str>,
    ) -> CoreResult<ChangeSet<Contact>> {
        if list_id == contacts::GAL_LIST_ID {
            return Err(CoreError::Unsupported(
                "the EWS GAL (ResolveNames) has no per-folder delta sync".into(),
            ));
        }
        let (need_full, cookie) = self
            .probe_list_changes(list_id, since_token)
            .await
            .map_err(to_core_error)?;
        if need_full {
            let contacts = contacts::get_contacts(&self.client, list_id)
                .await
                .map_err(to_core_error)?;
            Ok(ChangeSet {
                changes: contacts,
                deletions: Vec::new(),
                new_token: Some(cookie),
                full_resync: true,
                complete: false,
                unfetched: Vec::new(),
            })
        } else {
            Ok(ChangeSet {
                changes: Vec::new(),
                deletions: Vec::new(),
                new_token: Some(cookie),
                full_resync: false,
                complete: false,
                unfetched: Vec::new(),
            })
        }
    }

    async fn search_contacts(&self, query: &str) -> CoreResult<Vec<Contact>> {
        // EWS supports server-side `Restriction` queries but their
        // shape varies across Exchange releases (CompanyName matching
        // doesn't compose with EmailAddresses matching in older
        // servers). Aperio's caches make the client-side grep cheap:
        // list books → for each book fetch its contacts → filter.
        // An empty / whitespace query short-circuits so a stray
        // keystroke doesn't trigger network traffic.
        let needle = query.trim().to_lowercase();
        if needle.is_empty() {
            return Ok(Vec::new());
        }
        let lists = self.list_contact_lists().await?;
        let mut out = Vec::new();
        for list in lists {
            // Skip the synthetic GAL list here — enumerating it
            // would pull the whole directory per keystroke. The
            // `ResolveNames` fan-out below handles GAL hits in
            // O(1) round-trips with server-side prefix matching.
            if list.id == contacts::GAL_LIST_ID {
                continue;
            }
            // Tolerate per-list failures — a broken book shouldn't
            // mute the whole search.
            let Ok(rows) = self.get_contacts(&list.id).await else {
                continue;
            };
            for c in rows {
                if c.matches(&needle) {
                    out.push(c);
                }
            }
        }
        // GAL search runs alongside the personal-folder fan-out.
        // ResolveNames does the matching server-side and caps the
        // result set itself, so a typeahead "ma" against a
        // 5000-entry directory is one round-trip with maybe 100
        // rows back. Per-query failures (`ErrorNameResolutionNoResults`
        // is the common one for nonsense queries) are logged and
        // ignored — the personal-folder hits still surface.
        match contacts::search_gal(&self.client, query).await {
            Ok(gal_hits) => out.extend(gal_hits),
            Err(err) => {
                tracing::debug!(
                    target: "adapter_ews::gal",
                    ?err,
                    "GAL search returned no usable results",
                );
            }
        }
        Ok(out)
    }

    async fn create_contact(&self, list_id: &str, contact: NewContact) -> CoreResult<Contact> {
        contacts::create_contact(&self.client, list_id, contact)
            .await
            .map_err(to_write_error)
    }

    async fn created_contact_id(&self, list_id: &str, key: &str) -> CoreResult<Option<String>> {
        contacts::created_contact_id(&self.client, list_id, key)
            .await
            .map_err(to_core_error)
    }

    async fn update_contact(&self, contact: Contact) -> CoreResult<Contact> {
        contacts::update_contact(&self.client, &contact)
            .await
            .map_err(to_write_error)
    }

    async fn delete_contact(&self, contact: &ItemRef) -> CoreResult<()> {
        contacts::delete_contact(&self.client, &contact.id, contact.version.as_deref())
            .await
            .map_err(to_write_error)
    }

    async fn rename_contact_list(&self, list_id: &str, new_name: &str) -> CoreResult<()> {
        contacts::rename_contact_list(&self.client, list_id, new_name)
            .await
            .map_err(to_write_error)?;
        // Mirror the calendar / tasks pattern: drop the cache so the
        // next list_contact_lists picks up the new display name.
        *self.contact_lists_cache.lock().await = None;
        Ok(())
    }

    async fn get_contact_photo(
        &self,
        contact_id: &str,
    ) -> CoreResult<Option<cal_core::ContactPhoto>> {
        contacts::get_contact_photo(&self.client, contact_id)
            .await
            .map_err(to_core_error)
    }

    async fn whole_contact(&self, contact: &Contact) -> CoreResult<Option<Contact>> {
        if contact.list_id == contacts::GAL_LIST_ID {
            return Ok(None);
        }
        let whole = contacts::whole_contact(&self.client, contact).await;
        whole.map(Some).map_err(to_core_error)
    }

    async fn set_contact_photo(
        &self,
        contact: &ItemRef,
        photo: cal_core::ContactPhoto,
    ) -> CoreResult<()> {
        contacts::set_contact_photo(&self.client, &contact.id, photo)
            .await
            .map_err(to_write_error)
    }

    async fn delete_contact_photo(&self, contact: &ItemRef) -> CoreResult<()> {
        contacts::delete_contact_photo(&self.client, &contact.id)
            .await
            .map_err(to_write_error)
    }

    async fn invalidate_contacts_cache(&self) -> CoreResult<()> {
        // Drop both the IPF.Contact folder listing and the
        // expensive GAL pull snapshot. The next
        // `list_contact_lists` / `get_contacts(GAL_LIST_ID)`
        // walks Exchange again — which for the GAL means re-running
        // the a-z ResolveNames enumeration, but that's exactly
        // what the user clicked the button for.
        *self.contact_lists_cache.lock().await = None;
        *self.gal_cache.lock().await = None;
        Ok(())
    }
}

/// [`to_core_error`] for a write. A status with which the server turned it
/// down whole is its refusal ([`CoreError::turned_down`]), not a protocol
/// error: a caller deciding whether the write may have landed — splitting a
/// series undoes its new part only when the cut certainly did not (decision
/// 144) — must be told that nothing was written.
///
/// Only the SOAP codes with which Exchange turns a write down while it checks
/// or throttles the request count ([`REFUSED_WRITE_CODES`]), no rights among
/// them: a meeting update may save the item and then fail while sending it
/// (send-as denied, a quota, the store going away), so any other code says
/// nothing either way.
/// Such a code is read from a SOAP fault sent with HTTP 500 too — the usual
/// shape of `ErrorServerBusy`. The codes [`to_core_error`] already names
/// (sign-in, not found) keep their error.
fn to_write_error(err: EwsError) -> CoreError {
    // A busy server wrote nothing either, and says so as itself (decision
    // 270): trying later helps, where the server's refusal would not.
    if busy_detail(&err).is_some() {
        return to_core_error(err);
    }
    match err {
        EwsError::Http {
            status: 500,
            message,
        } => match soap::check_for_fault(&message) {
            Err(EwsError::Soap {
                code, message: why, ..
            }) if refused_write_code(&code).is_some() => {
                let code = refused_write_code(&code).unwrap_or_default();
                tracing::warn!(%code, %why, "Exchange refused the write");
                server_refused(code)
            }
            _ => to_core_error(EwsError::Http {
                status: 500,
                message,
            }),
        },
        // The status alone: the answer is a page or a fault, no reason.
        EwsError::Http { status, message } => match CoreError::turned_down(status, "") {
            Some(refused) => {
                tracing::warn!(status, %message, "Exchange refused the write");
                refused
            }
            None => to_core_error(EwsError::Http { status, message }),
        },
        EwsError::Soap { code, message, .. } if refused_write_code(&code).is_some() => {
            let code = refused_write_code(&code).unwrap_or_default();
            tracing::warn!(%code, %message, "Exchange refused the write");
            server_refused(code)
        }
        // Nothing was sent: an all-day day, or a cut's end, counted on a zone
        // Aperio cannot read (decisions 237, 256), an item or series whose
        // copy could not be read
        // (248), or a rewrite of start and end, zone or pattern that would
        // drop occurrences of the series without the user's consent
        // (246-253). Forbidden, so the phone keeps the message and a split
        // knows the write never landed.
        EwsError::Refused {
            refusal:
                refusal @ (cal_core::WriteRefusal::DayZoneUnreadable
                | cal_core::WriteRefusal::CopyUnreadable),
            detail,
        } => CoreError::refused(cal_core::ErrorClass::Forbidden, refusal, detail),
        EwsError::ExceptionsWouldBeLost { loss } => {
            CoreError::exceptions_would_be_lost(cal_core::ErrorClass::Forbidden, loss)
        }
        other => to_core_error(other),
    }
}

/// The server turned a write down whole, for `detail`: a status or a code.
fn server_refused(detail: impl Into<String>) -> CoreError {
    CoreError::refused(
        cal_core::ErrorClass::Forbidden,
        cal_core::WriteRefusal::ServerRefused,
        detail,
    )
}

/// Whether Exchange turned a write down whole, so nothing was saved or sent:
/// a refused HTTP status ([`cal_core::WriteRefusal::refused_status`]) or a
/// code of [`REFUSED_WRITE_CODES`], in a SOAP answer or a fault sent with
/// HTTP 500.
pub(crate) fn turned_down_whole(err: &EwsError) -> bool {
    match err {
        EwsError::Busy { .. } => true,
        EwsError::Http { status, .. } if cal_core::WriteRefusal::refused_status(*status) => true,
        EwsError::Http {
            status: 500,
            message,
        } => matches!(
            soap::check_for_fault(message),
            Err(EwsError::Soap { code, .. }) if refused_write_code(&code).is_some()
        ),
        EwsError::Soap { code, .. } => refused_write_code(code).is_some(),
        _ => false,
    }
}

/// The SOAP codes with which Exchange turns a write down before it saves
/// anything: the request does not validate, the account may not change this,
/// or the server is busy (`ErrorServerBusy`, which [`busy_detail`] reads
/// first: a busy provider, decision 270). See [`to_write_error`]. In a
/// `CreateItem`, `ErrorInvalidChangeKey` names the folder's key. An
/// `UpdateItem` of a task is sent with `AlwaysOverwrite`, so no
/// ChangeKey is checked before the save, and a conflict code
/// (`ErrorIrresolvableConflict`, `ErrorStaleObject`) comes from somewhere else:
/// it is not on this list and stays unsure. An appointment's or a contact's says
/// that it changed ([`EwsError::Conflict`]).
const REFUSED_WRITE_CODES: &[&str] = &[
    "ErrorServerBusy",
    // No rights: to a write the server's refusal, as signing in again changes
    // nothing (F7). A read answered so stays a sign-in failure
    // ([`SIGN_IN_SOAP_CODES`]).
    "ErrorAccessDenied",
    "ErrorInvalidRequest",
    "ErrorSchemaValidation",
    "ErrorInvalidPropertySet",
    "ErrorInvalidPropertyDelete",
    "ErrorInvalidPropertyUpdateSentMessage",
    "ErrorCalendarInvalidRecurrence",
    "ErrorInvalidIdMalformed",
    "ErrorInvalidChangeKey",
    // An occurrence would overlap the next: Exchange checks the series' span
    // against its pattern before it saves anything (the zone-first live test,
    // an all-day daily series given a time).
    "ErrorOccurrenceTimeSpanTooBig",
    // A property the save would leave invalid, named in `MessageXml`: an end
    // before the start once the update is applied (live round F7, run 080806:
    // a zone written alone relabels its edge's wall clock, and every refusal
    // named `calendar:End`). The item kept its ChangeKey (the run's SOAP
    // protocol, Z7 and S1: the same ChangeKey before and after the refused
    // update): nothing was saved.
    "ErrorItemSavePropertyError",
];

/// The code, without the namespace prefix a fault's `faultcode` carries
/// (`a:ErrorServerBusy`), when it is one of [`REFUSED_WRITE_CODES`].
fn refused_write_code(code: &str) -> Option<&str> {
    let bare = code.rsplit(':').next().unwrap_or(code);
    REFUSED_WRITE_CODES.contains(&bare).then_some(bare)
}

/// The SOAP codes with which Exchange says the sign-in or a permission failed.
const SIGN_IN_SOAP_CODES: &[&str] = &[
    "ErrorAccessDenied",
    "ErrorInvalidAccessToken",
    "ErrorPasswordExpired",
    "ErrorADUnavailable",
    "ErrorNoFreeBusyAccess",
];

/// The SOAP codes with which Exchange says the item or its folder is gone.
const GONE_SOAP_CODES: &[&str] = &["ErrorItemNotFound", "ErrorFolderNotFound"];

/// Whether an error says the sign-in failed or the item is gone: what
/// [`to_core_error`] names `Authentication` or `NotFound`, and a 404 of the
/// address itself. Asking again at once mends none, so the error is reported as
/// itself; none of them did anything.
pub(crate) fn names_sign_in_or_gone(err: &EwsError) -> bool {
    match err {
        EwsError::Http { status, .. } => matches!(status, 401 | 403 | 404),
        EwsError::Soap { code, .. } => {
            SIGN_IN_SOAP_CODES.contains(&code.as_str()) || GONE_SOAP_CODES.contains(&code.as_str())
        }
        EwsError::DiscoveryFailed(_) | EwsError::Gone(_) => true,
        EwsError::Busy { .. }
        | EwsError::Network(_)
        | EwsError::Unreached(_)
        | EwsError::NotBuilt(_)
        | EwsError::Protocol(_)
        | EwsError::Conflict(_)
        | EwsError::Refused { .. }
        | EwsError::ExceptionsWouldBeLost { .. }
        | EwsError::ZoneNotStorable { .. }
        | EwsError::Config(_)
        | EwsError::NotKept { .. }
        | EwsError::PartlySaved { .. }
        | EwsError::TakenBack { .. }
        | EwsError::Unfinished { .. } => false,
    }
}

/// Whether Exchange turned a request away because it is busy, and how
/// (decision 270): `ErrorServerBusy` as a response code or as a fault sent
/// with HTTP 500, or HTTP 429 (which the client answers as
/// [`EwsError::Busy`]). Read from the answer's own code, never from text
/// somebody wrote. Nothing was done, and trying later may work.
pub(crate) fn busy_detail(err: &EwsError) -> Option<cal_core::BusyDetail> {
    let server_busy = |code: &str| code.rsplit(':').next() == Some("ErrorServerBusy");
    match err {
        EwsError::Busy { .. } => Some(cal_core::BusyDetail::TooManyRequests),
        EwsError::Http {
            status: 500,
            message,
        } => matches!(
            soap::check_for_fault(message),
            Err(EwsError::Soap { code, .. }) if server_busy(&code)
        )
        .then_some(cal_core::BusyDetail::ServerBusy),
        EwsError::Soap { code, .. } if server_busy(code) => Some(cal_core::BusyDetail::ServerBusy),
        _ => None,
    }
}

/// How far a busy Exchange answer reaches: the whole account, as Exchange
/// throttles per mailbox (G7).
pub(crate) const BUSY_REACH: cal_core::BusyReach = cal_core::BusyReach::Account;

/// The wait a busy Exchange named ([`busy_detail`]): `Retry-After` on HTTP
/// 429, `BackOffMilliseconds` with `ErrorServerBusy` in an answer or in a
/// fault sent with HTTP 500 (DESIGN-write-operations.md §9.4.5a). `None`
/// where it named none, or was not busy.
pub(crate) fn busy_wait(err: &EwsError) -> Option<std::time::Duration> {
    busy_detail(err)?;
    match err {
        EwsError::Busy { wait } => *wait,
        EwsError::Soap { back_off, .. } => *back_off,
        EwsError::Http {
            status: 500,
            message,
        } => match soap::check_for_fault(message) {
            Err(EwsError::Soap { back_off, .. }) => back_off,
            _ => None,
        },
        _ => None,
    }
}

/// [`to_core_error`], for the tests of the request helpers.
#[cfg(test)]
pub(crate) fn to_core_error_for_tests(err: EwsError) -> CoreError {
    to_core_error(err)
}

/// The core's error for a read's failure, and for a write's that Exchange did
/// not turn down whole ([`to_write_error`]).
fn to_core_error(err: EwsError) -> CoreError {
    use EwsError::*;
    // Throttling: nothing was done, try later (decision 270).
    if let Some(detail) = busy_detail(&err) {
        let wait = busy_wait(&err);
        tracing::debug!(detail = detail.word(), ?wait, %err, "Exchange is busy");
        return CoreError::provider_busy_waiting(detail, BUSY_REACH, wait);
    }
    match err {
        // A later step failed after an earlier one landed (decision 277):
        // never a refusal, by the core's rule.
        PartlySaved { step, cause } => {
            tracing::debug!(step, %cause, "Exchange saved the change in part");
            to_write_error(*cause).after_landed(step)
        }
        // Nothing stands: a refusal, whatever the failed step said — but a
        // busy Exchange says so, as trying again later may work.
        TakenBack { step, cause } => match to_core_error(*cause) {
            busy if busy.is_provider_busy() => busy,
            other => server_refused(format!("{step}: {other}")),
        },
        Network(m) | NotBuilt(m) => CoreError::Network(m),
        Unreached(m) => CoreError::unreached(m),
        // Taken back, nothing stands: a refusal (203). Not taken back, the
        // series may stand: a network error naming the leftover, which no
        // surface reads as "never landed" (210).
        NotKept {
            undone: true,
            why,
            invited,
            wait,
            answer,
        } => CoreError::deletions_not_kept(&why, invited, wait).with_wait_busy(answer),
        NotKept {
            undone: false,
            why,
            invited,
            wait,
            answer,
        } => CoreError::created_may_stand(&why, invited, wait).with_wait_busy(answer),
        Unfinished { why } => CoreError::left_unfinished(CoreError::refused(
            cal_core::ErrorClass::Forbidden,
            cal_core::WriteRefusal::ServerRefused,
            why,
        )),
        Http { status, message } => match status {
            401 | 403 => CoreError::Authentication(message),
            // Nothing at the address speaks Exchange just now, so nothing was done: it
            // names a missing item in the body (`GONE_SOAP_CODES`).
            404 => CoreError::unreached(format!("EWS HTTP 404: {message}")),
            409 | 412 => CoreError::Conflict(message),
            _ => CoreError::Protocol(format!("EWS HTTP {status}: {message}")),
        },
        // EWS encodes auth + permission failures in the SOAP body even though
        // the HTTP status is 200. Route the familiar codes into the matching
        // cal-core variants so the UI can present "wrong password"
        // specifically rather than a generic protocol error.
        Soap { code, message, .. } if SIGN_IN_SOAP_CODES.contains(&code.as_str()) => {
            CoreError::Authentication(message)
        }
        Soap { code, message, .. } if GONE_SOAP_CODES.contains(&code.as_str()) => {
            CoreError::NotFound(message)
        }
        Soap { code, message, .. } => CoreError::Protocol(format!("EWS SOAP {code}: {message}")),
        // Read by `busy_detail` above; never reached.
        Busy { wait } => CoreError::provider_busy_waiting(
            cal_core::BusyDetail::TooManyRequests,
            BUSY_REACH,
            wait,
        ),
        Protocol(m) => CoreError::Protocol(m),
        Conflict(m) => CoreError::Conflict(m),
        Gone(m) => CoreError::NotFound(m),
        // Turned down before anything was sent; the update and create
        // mappers name the ones a caller reads as refused by the account.
        Refused { refusal, detail } => {
            CoreError::refused(cal_core::ErrorClass::Protocol, refusal, detail)
        }
        ExceptionsWouldBeLost { loss } => {
            CoreError::exceptions_would_be_lost(cal_core::ErrorClass::Protocol, loss)
        }
        ZoneNotStorable { zone, reason } => CoreError::series_zone_not_storable(
            cal_core::ErrorClass::Protocol,
            zone,
            reason.token(),
        ),
        Config(m) => CoreError::InvalidInput(m),
        DiscoveryFailed(m) => CoreError::NotFound(m),
    }
}

#[cfg(test)]
mod create_error_tests {
    //! How a create reports what stands (decisions 202-213, critique 13).
    use super::*;

    /// A write Aperio turned down before sending anything reaches the core as
    /// its facts (stage 2-2c): forbidden where the create or update mapper
    /// names the refusal, a protocol error otherwise, never landed either way,
    /// and in the words it always had; a rewrite's loss and a zone Exchange
    /// cannot store as facts of their own (stage 2-3f).
    #[test]
    fn a_refusal_before_sending_reaches_the_core_as_its_facts() {
        use cal_core::WriteRefusal::*;
        let refused = |refusal, detail: &str| EwsError::refused(refusal, detail);
        let loss = cal_core::SeriesLoss::new(cal_core::SeriesRewrite::Zone, 1, 0);
        let lost = || EwsError::ExceptionsWouldBeLost { loss };
        let utc = || {
            EwsError::zone_not_storable(
                crate::windows_tz::NotStorable::NotOnServer { windows: "UTC" },
                "UTC",
            )
        };
        let cases = [
            (
                to_write_error(refused(DayZoneUnreadable, "no-zone")),
                "forbidden",
                DayZoneUnreadable,
                "day-zone-unreadable: no-zone",
            ),
            (
                to_write_error(utc()),
                "protocol",
                SeriesZoneNotStorable,
                "series-zone-not-storable: UTC not-on-server",
            ),
            (
                to_write_error(utc()),
                "protocol",
                SeriesZoneNotStorable,
                "series-zone-not-storable: UTC not-on-server",
            ),
            (
                to_write_error(refused(DayZoneUnreadable, "no-midnight")),
                "forbidden",
                DayZoneUnreadable,
                "day-zone-unreadable: no-midnight",
            ),
            (
                to_write_error(refused(CopyUnreadable, "gone")),
                "forbidden",
                CopyUnreadable,
                "copy-unreadable: gone",
            ),
            (
                to_write_error(lost()),
                "forbidden",
                ExceptionsWouldBeLost,
                "exceptions-would-be-lost: zone:1:0",
            ),
            (
                to_core_error(lost()),
                "protocol",
                ExceptionsWouldBeLost,
                "exceptions-would-be-lost: zone:1:0",
            ),
            (
                to_write_error(refused(OccurrenceNotWritable, "own-copy-unreadable")),
                "protocol",
                OccurrenceNotWritable,
                "occurrence-not-writable: own-copy-unreadable",
            ),
            (
                to_core_error(refused(DayZoneUnreadable, "no-zone")),
                "protocol",
                DayZoneUnreadable,
                "day-zone-unreadable: no-zone",
            ),
        ];
        for (core, code, refusal, text) in cases {
            assert_eq!((core.code(), core.message()), (code, text));
            assert_eq!(core.refusal(), Some(refusal), "{text}");
            assert!(core.never_landed(), "{text}");
        }
        let facts = |core: CoreError| {
            let facts = core.facts().cloned().expect("facts");
            (facts.loss, facts.zone, facts.detail)
        };
        assert_eq!(
            facts(to_write_error(lost())),
            (Some(loss), None, String::new())
        );
        assert_eq!(
            facts(to_write_error(EwsError::zone_not_storable(
                crate::windows_tz::NotStorable::OtherClock { windows: "x" },
                "America/Scoresbysund",
            ))),
            (
                None,
                Some("America/Scoresbysund".to_string()),
                "other-clock".to_string()
            )
        );
    }

    fn soap(code: &str) -> EwsError {
        EwsError::Soap {
            code: code.into(),
            message: "no".into(),
            back_off: None,
        }
    }

    /// A new series deleted again after its deletions failed: nothing
    /// stands, a refusal the surfaces read back (203).
    #[test]
    fn a_series_taken_back_is_a_refusal() {
        let core = to_write_error(EwsError::NotKept {
            undone: true,
            why: "after-control".into(),
            invited: true,
            wait: None,
            answer: None,
        });
        assert_eq!(
            (core.code(), core.message()),
            ("forbidden", "deletions-not-kept: invited after-control")
        );
        assert_eq!(
            core.refusal(),
            Some(cal_core::WriteRefusal::DeletionsNotKept)
        );
        assert!(core.never_landed());
        // While the wait still runs, the answer behind it comes along, and
        // the outcome stays the run's refusal.
        let mailbox = cal_core::Busy {
            detail: cal_core::BusyDetail::ServerBusy,
            reach: cal_core::BusyReach::Account,
        };
        let core = to_write_error(EwsError::NotKept {
            undone: true,
            why: "after-control".into(),
            invited: false,
            wait: Some(std::time::Duration::from_secs(5)),
            answer: Some(mailbox),
        });
        assert_eq!(core.wait_busy(), Some(mailbox));
        assert_eq!(core.busy(), None, "never a busy refusal");
        assert_eq!(
            core.refusal(),
            Some(cal_core::WriteRefusal::DeletionsNotKept)
        );
    }

    /// One that could not be deleted again may stand: never a refusing
    /// error — the surfaces would read it as never landed and undo the rest
    /// of the split — but a network error naming the leftover (210).
    #[test]
    fn a_series_that_may_stand_is_never_a_refusal() {
        for why in ["no-occurrence", "create-answer-lost"] {
            let mailbox = cal_core::Busy {
                detail: cal_core::BusyDetail::ServerBusy,
                reach: cal_core::BusyReach::Account,
            };
            let core = to_write_error(EwsError::NotKept {
                undone: false,
                why: why.into(),
                invited: false,
                wait: Some(std::time::Duration::from_millis(29_001)),
                answer: Some(mailbox),
            });
            // The answer behind the wait goes along, never into the text.
            assert_eq!(
                (core.code(), core.message()),
                (
                    "network",
                    format!("created-may-stand: {why} wait=30").as_str()
                )
            );
            assert_eq!(core.wait_busy(), Some(mailbox));
            assert_eq!(core.refusal(), None, "{core:?}");
            assert_eq!(
                core.facts().and_then(|facts| facts.leftover),
                Some(cal_core::WriteLeftover::CreatedMayStand)
            );
            assert!(!core.never_landed());
        }
    }

    /// A create Exchange turned down whole saved nothing: a refusal, as for
    /// an update — plain creates too, which said a protocol error before.
    /// A busy server says so as itself (decision 270).
    #[test]
    fn a_create_turned_down_whole_is_a_server_refusal() {
        let core = to_write_error(soap("ErrorCalendarInvalidRecurrence"));
        assert_eq!(
            (core.code(), core.message()),
            (
                "forbidden",
                "server-refused: ErrorCalendarInvalidRecurrence"
            )
        );
        assert_eq!(core.refusal(), Some(cal_core::WriteRefusal::ServerRefused));
        for (err, word) in [
            (soap("ErrorServerBusy"), "server-busy"),
            (EwsError::Busy { wait: None }, "http-429"),
            (
                EwsError::Http {
                    status: 500,
                    message: r#"<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"><s:Body><s:Fault><faultcode xmlns:a="http://schemas.microsoft.com/exchange/services/2006/types">a:ErrorServerBusy</faultcode><faultstring>busy</faultstring></s:Fault></s:Body></s:Envelope>"#.into(),
                },
                "server-busy",
            ),
        ] {
            let core = to_write_error(err);
            assert!(core.is_provider_busy(), "{core:?}");
            assert_eq!(core.message(), format!("provider-busy: {word}"));
        }
        // Never sent: unreached, under a network error's code, nothing that
        // may stand.
        let core = to_write_error(EwsError::Unreached("refused".into()));
        assert_eq!(core.class(), cal_core::ErrorClass::Unreached, "{core:?}");
        assert_eq!(core.code(), "network");
        assert!(core.never_landed());
        assert_eq!(core.facts().and_then(|facts| facts.leftover), None);
        // Never built: it would fail again, a plain network error (§4.3).
        let core = to_write_error(EwsError::NotBuilt("relative URL without a base".into()));
        assert!(matches!(core, CoreError::Network(_)), "{core:?}");
        // The sign-in and a gone folder keep their errors.
        assert!(matches!(
            to_write_error(soap("ErrorPasswordExpired")),
            CoreError::Authentication(_)
        ));
        assert!(matches!(
            to_write_error(soap("ErrorFolderNotFound")),
            CoreError::NotFound(_)
        ));
    }

    /// A connection that could not be made is a request never sent; one
    /// that could not be built never left either, but is no unreached one.
    #[tokio::test]
    async fn a_request_that_never_left_is_unreached_and_one_never_built_is_not() {
        let client = reqwest::Client::new();
        let refused = client.get("http://127.0.0.1:1/").send().await.unwrap_err();
        assert!(refused.is_connect(), "{refused:?}");
        let err = EwsError::from(refused);
        assert!(matches!(err, EwsError::Unreached(_)), "{err:?}");
        assert_eq!(to_core_error(err).class(), cal_core::ErrorClass::Unreached);
        let unbuilt = client.get("not a url").send().await.unwrap_err();
        assert!(unbuilt.is_builder(), "{unbuilt:?}");
        let err = EwsError::from(unbuilt);
        assert!(matches!(err, EwsError::NotBuilt(_)), "{err:?}");
        // Said as before the two were told apart: the Autodiscover hook
        // shows it.
        assert!(
            err.to_string().starts_with("network error (not sent): "),
            "{err}"
        );
        assert_eq!(to_core_error(err).class(), cal_core::ErrorClass::Network);
    }
}

#[cfg(test)]
mod update_refusal_tests {
    use super::*;

    fn soap(code: &str) -> EwsError {
        EwsError::Soap {
            code: code.into(),
            message: "no".into(),
            back_off: None,
        }
    }

    /// Exchange turned the update down while checking it: nothing was saved,
    /// and it is a refusal (decision 144). Throttled, it is a busy provider,
    /// which trying later helps (decision 270).
    #[test]
    fn a_soap_error_answer_to_an_update_is_a_refusal() {
        for code in [
            "ErrorInvalidPropertySet",
            "ErrorCalendarInvalidRecurrence",
            "ErrorItemSavePropertyError",
            // No rights: signing in again changes nothing (F7).
            "ErrorAccessDenied",
        ] {
            let core = to_write_error(soap(code));
            assert_eq!(
                (core.code(), core.message()),
                ("forbidden", format!("server-refused: {code}").as_str())
            );
            assert_eq!(core.refusal(), Some(cal_core::WriteRefusal::ServerRefused));
        }
        assert_eq!(
            to_write_error(soap("ErrorServerBusy")).message(),
            "provider-busy: server-busy"
        );
        assert_eq!(
            to_write_error(EwsError::Busy { wait: None }).message(),
            "provider-busy: http-429"
        );
        for status in [400, 403] {
            let http = || EwsError::Http {
                status,
                message: "bad".into(),
            };
            let core = to_write_error(http());
            assert_eq!(
                (core.code(), core.message()),
                (
                    "forbidden",
                    format!("server-refused: HTTP {status}").as_str()
                )
            );
            assert_eq!(core.refusal(), Some(cal_core::WriteRefusal::ServerRefused));
            assert!(to_core_error(http()).refusal().is_none(), "a read");
        }
        // To a read, no rights is a sign-in failure.
        assert!(matches!(
            to_core_error(soap("ErrorAccessDenied")),
            CoreError::Authentication(_)
        ));
    }

    /// ...but any other code may come after the item was saved — a meeting
    /// update saves, then sends — and stays unsure; a named error keeps its
    /// name.
    #[test]
    fn a_server_failure_stays_unsure_and_a_named_error_keeps_its_name() {
        for code in [
            "ErrorInternalServerError",
            "ErrorInternalServerTransientError",
            "ErrorTimeoutExpired",
            "ErrorSendAsDenied",
            "ErrorQuotaExceeded",
            "ErrorSubmissionQuotaExceeded",
            "ErrorMessageSizeExceeded",
            "ErrorMailboxStoreUnavailable",
            "Unknown",
            "s:Server",
            "ErrorIrresolvableConflict",
            "ErrorStaleObject",
        ] {
            assert!(
                matches!(to_write_error(soap(code)), CoreError::Protocol(_)),
                "{code}"
            );
        }
        assert!(matches!(
            to_write_error(soap("ErrorInvalidAccessToken")),
            CoreError::Authentication(_)
        ));
        assert!(matches!(
            to_write_error(soap("ErrorItemNotFound")),
            CoreError::NotFound(_)
        ));
        assert!(matches!(
            to_write_error(EwsError::Http {
                status: 503,
                message: "busy".into(),
            }),
            CoreError::Protocol(_)
        ));
    }

    /// The wait a busy Exchange named goes behind the busy word
    /// (DESIGN-write-operations.md §9.4.5a): `BackOffMilliseconds` in an
    /// answer or in a fault sent with HTTP 500, `Retry-After` on HTTP 429,
    /// rounded up to whole seconds. A busy answer naming none carries no
    /// wait, and a refusal never does.
    #[test]
    fn a_busy_exchange_names_the_wait_it_asked_for() {
        let fault = |back_off: &str| EwsError::Http {
            status: 500,
            message: format!(
                r#"<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"><s:Body><s:Fault><faultcode xmlns:a="http://schemas.microsoft.com/exchange/services/2006/types">a:ErrorServerBusy</faultcode><faultstring>busy</faultstring><detail><e:ResponseCode xmlns:e="http://schemas.microsoft.com/exchange/services/2006/errors">ErrorServerBusy</e:ResponseCode><e:MessageXml xmlns:e="http://schemas.microsoft.com/exchange/services/2006/errors"><t:Value xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types" Name="BackOffMilliseconds">{back_off}</t:Value></e:MessageXml></detail></s:Fault></s:Body></s:Envelope>"#
            ),
        };
        assert_eq!(
            to_write_error(fault("29845")).message(),
            "provider-busy: server-busy wait=30"
        );
        assert_eq!(
            to_write_error(fault("1000")).message(),
            "provider-busy: server-busy wait=1"
        );
        assert_eq!(
            to_core_error(fault("0")).message(),
            "provider-busy: server-busy"
        );
        let answered = EwsError::Soap {
            code: "ErrorServerBusy".into(),
            message: "busy".into(),
            back_off: Some(Duration::from_millis(5_001)),
        };
        assert_eq!(
            to_write_error(answered).message(),
            "provider-busy: server-busy wait=6"
        );
        for (wait, said) in [
            (
                Some(Duration::from_secs(120)),
                "provider-busy: http-429 wait=120",
            ),
            (None, "provider-busy: http-429"),
        ] {
            assert_eq!(to_write_error(EwsError::Busy { wait }).message(), said);
        }
        let refused = EwsError::Soap {
            code: "ErrorAccessDenied".into(),
            message: "no".into(),
            back_off: Some(Duration::from_secs(5)),
        };
        assert_eq!(busy_wait(&refused), None);
    }

    fn fault_500(code: &str) -> EwsError {
        EwsError::Http {
            status: 500,
            message: format!(
                r#"<?xml version="1.0" encoding="utf-8"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/">
  <s:Body>
    <s:Fault>
      <faultcode xmlns:a="http://schemas.microsoft.com/exchange/services/2006/types">a:{code}</faultcode>
      <faultstring xml:lang="en-US">The server cannot service this request right now. Try again later.</faultstring>
    </s:Fault>
  </s:Body>
</s:Envelope>"#
            ),
        }
    }

    /// Exchange throttles with a SOAP fault sent as HTTP 500: read from the
    /// fault, it is a busy provider, to a write and a read alike (decision
    /// 270); any other 500 stays unsure.
    #[test]
    fn a_throttling_fault_sent_as_500_is_a_busy_provider() {
        for core in [
            to_write_error(fault_500("ErrorServerBusy")),
            to_core_error(fault_500("ErrorServerBusy")),
        ] {
            assert_eq!(
                (core.code(), core.message()),
                ("forbidden", "provider-busy: server-busy")
            );
            assert_eq!(
                core.busy().map(|busy| busy.reach),
                Some(cal_core::BusyReach::Account)
            );
        }
        assert!(matches!(
            to_write_error(fault_500("ErrorInternalServerError")),
            CoreError::Protocol(_)
        ));
        assert!(matches!(
            to_write_error(EwsError::Http {
                status: 500,
                message: "<html>Server Error</html>".into(),
            }),
            CoreError::Protocol(_)
        ));
    }
}

#[cfg(test)]
mod state_persistence_tests {
    use super::*;
    use crate::mapping::ParsedItem;

    /// `with_state_dir` should ROUNDTRIP through disk: a freshly
    /// constructed adapter with a pre-populated state file must
    /// surface the same sync_state cookie + cached items the
    /// previous instance wrote out.
    #[tokio::test]
    async fn state_roundtrip_through_disk() {
        // Unique temp dir per run — multiple test invocations in
        // parallel get isolated state.
        let dir = std::env::temp_dir().join(format!(
            "aperio-ews-state-test-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0),
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let creds = BasicCredentials {
            username: "u".into(),
            password: "p".into(),
        };

        // Round 1: adapter writes one folder's worth of state.
        {
            let adapter =
                EwsAdapter::new("https://example/EWS/Exchange.asmx".into(), creds.clone())
                    .with_state_dir(dir.clone());
            let mut state = SyncedFolderState {
                sync_state: Some("COOKIE-XYZ".into()),
                ..Default::default()
            };
            state.items.insert(
                "ITEM-1".into(),
                ParsedItem {
                    item_id: "ITEM-1".into(),
                    subject: "Persisted".into(),
                    ..ParsedItem::default()
                },
            );
            let mut snap = HashMap::new();
            snap.insert("CAL-1".into(), state);
            adapter.persist_events_sync(&snap).await;
        }

        // Round 2: a fresh adapter constructed against the same
        // dir picks up the previous state on load.
        let adapter2 = EwsAdapter::new("https://example/EWS/Exchange.asmx".into(), creds)
            .with_state_dir(dir.clone());
        let loaded = adapter2.events_sync.lock().await;
        let restored = loaded.get("CAL-1").expect("CAL-1 state restored");
        assert_eq!(restored.sync_state.as_deref(), Some("COOKIE-XYZ"));
        assert!(restored.items.contains_key("ITEM-1"));
        assert_eq!(restored.items["ITEM-1"].subject, "Persisted");

        // Cleanup — best-effort, doesn't fail the test if the
        // dir lingers.
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A corrupt state file must NOT prevent the adapter from
    /// constructing — it should log + start with an empty
    /// `events_sync` so the next refresh does a full re-sync.
    #[tokio::test]
    async fn corrupt_state_file_is_not_fatal() {
        let dir = std::env::temp_dir().join(format!(
            "aperio-ews-state-corrupt-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0),
        ));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("events_sync.json"), b"{not valid json at all").unwrap();

        let adapter = EwsAdapter::new(
            "https://example/EWS/Exchange.asmx".into(),
            BasicCredentials {
                username: "u".into(),
                password: "p".into(),
            },
        )
        .with_state_dir(dir.clone());
        let map = adapter.events_sync.lock().await;
        assert!(
            map.is_empty(),
            "corrupt state should fall back to empty map",
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod delta_read_tests {
    //! `get_events_delta` against a mocked `SyncFolderItems` server.
    //!
    //! Each drain is two POSTs — the SyncFolderItems page, then the
    //! GetItem body/recurrence enrichment fan-out — and mockito serves
    //! `.expect(1)` mocks in FIFO creation order, so we lay the four
    //! POSTs of a cold-then-warm sequence out as four ordered mocks.
    use super::*;
    use mockito::Server;

    fn creds() -> BasicCredentials {
        BasicCredentials {
            username: "alice".into(),
            password: "pw".into(),
        }
    }

    fn range() -> DateRange {
        DateRange::new(
            "2026-05-20T00:00:00Z".parse().unwrap(),
            "2026-05-21T00:00:00Z".parse().unwrap(),
        )
    }

    /// A SyncFolderItems page wrapping the supplied `<m:Changes>` body,
    /// terminating the drain (`IncludesLastItemInRange=true`).
    fn sync_page(cookie: &str, changes: &str) -> String {
        format!(
            r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body><m:SyncFolderItemsResponse><m:ResponseMessages>
    <m:SyncFolderItemsResponseMessage ResponseClass="Success">
      <m:ResponseCode>NoError</m:ResponseCode>
      <m:SyncState>{cookie}</m:SyncState>
      <m:IncludesLastItemInRange>true</m:IncludesLastItemInRange>
      <m:Changes>{changes}</m:Changes>
    </m:SyncFolderItemsResponseMessage>
  </m:ResponseMessages></m:SyncFolderItemsResponse></s:Body>
</s:Envelope>"#
        )
    }

    /// A minimal GetItem enrichment response carrying just the ItemIds —
    /// enough to flip `detail_fetched` without changing the base fields.
    fn getitem_body(items: &str) -> String {
        format!(
            r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body><m:GetItemResponse><m:ResponseMessages>
    <m:GetItemResponseMessage ResponseClass="Success">
      <m:ResponseCode>NoError</m:ResponseCode>
      <m:Items>{items}</m:Items>
    </m:GetItemResponseMessage>
  </m:ResponseMessages></m:GetItemResponse></s:Body>
</s:Envelope>"#
        )
    }

    fn single_create(id: &str, ck: &str, subject: &str, start: &str, end: &str) -> String {
        format!(
            r#"<t:Create><t:CalendarItem>
                 <t:ItemId Id="{id}" ChangeKey="{ck}"/>
                 <t:Subject>{subject}</t:Subject>
                 <t:Start>{start}</t:Start>
                 <t:End>{end}</t:End>
                 <t:CalendarItemType>Single</t:CalendarItemType>
               </t:CalendarItem></t:Create>"#
        )
    }

    #[tokio::test]
    async fn cold_call_is_full_resync_then_warm_call_is_incremental() {
        let mut server = Server::new_async().await;

        // ── Cold drain: two creates, then enrichment of both. ──
        let cold_changes = format!(
            "{}{}",
            single_create(
                "A",
                "CKA1",
                "Alpha",
                "2026-05-20T08:00:00Z",
                "2026-05-20T09:00:00Z"
            ),
            single_create(
                "B",
                "CKB1",
                "Bravo",
                "2026-05-20T10:00:00Z",
                "2026-05-20T11:00:00Z"
            ),
        );
        let _cold_sync = server
            .mock("POST", "/")
            .with_status(200)
            .with_body(sync_page("COOKIE-1", &cold_changes))
            .expect(1)
            .create_async()
            .await;
        let _cold_enrich = server
            .mock("POST", "/")
            .with_status(200)
            .with_body(getitem_body(
                r#"<t:CalendarItem><t:ItemId Id="A" ChangeKey="CKA1"/></t:CalendarItem>
                   <t:CalendarItem><t:ItemId Id="B" ChangeKey="CKB1"/></t:CalendarItem>"#,
            ))
            .expect(1)
            .create_async()
            .await;

        // ── Warm drain: update A (new ChangeKey), delete B, enrich A. ──
        let warm_changes = r#"<t:Update><t:CalendarItem>
                 <t:ItemId Id="A" ChangeKey="CKA2"/>
                 <t:Subject>Alpha v2</t:Subject>
                 <t:Start>2026-05-20T08:30:00Z</t:Start>
                 <t:End>2026-05-20T09:30:00Z</t:End>
                 <t:CalendarItemType>Single</t:CalendarItemType>
               </t:CalendarItem></t:Update>
               <t:Delete><t:ItemId Id="B"/></t:Delete>"#
            .to_string();
        let _warm_sync = server
            .mock("POST", "/")
            .with_status(200)
            .with_body(sync_page("COOKIE-2", &warm_changes))
            .expect(1)
            .create_async()
            .await;
        let _warm_enrich = server
            .mock("POST", "/")
            .with_status(200)
            .with_body(getitem_body(
                r#"<t:CalendarItem><t:ItemId Id="A" ChangeKey="CKA2"/></t:CalendarItem>"#,
            ))
            .expect(1)
            .create_async()
            .await;

        let adapter = EwsAdapter::new(server.url(), creds());

        // Cold call: no token → full resync with the complete in-range set.
        let cold = adapter
            .get_events_delta("FA|FCK", range(), None)
            .await
            .unwrap();
        assert!(cold.full_resync, "first (token-less) call is a full resync");
        assert_eq!(cold.changes.len(), 2);
        assert!(cold.deletions.is_empty());
        assert_eq!(cold.new_token, EwsAdapter::events_token(Some("COOKIE-1")));
        let mut ids: Vec<&str> = cold.changes.iter().map(|e| e.id.as_str()).collect();
        ids.sort_unstable();
        assert_eq!(ids, ["S:A|CKA1", "S:B|CKB1"]);

        // Warm call: the token the cold call returned → incremental. Only A
        // changed; B is a deletion carrying the raw native ItemId.
        let warm = adapter
            .get_events_delta("FA|FCK", range(), cold.new_token.as_deref())
            .await
            .unwrap();
        assert!(!warm.full_resync, "warm call with a token is incremental");
        assert_eq!(warm.changes.len(), 1);
        assert_eq!(warm.changes[0].id, "S:A|CKA2");
        assert_eq!(warm.changes[0].title, "Alpha v2");
        // Deletion is the bare EWS ItemId — matches the cached row's
        // native_id host-side.
        assert_eq!(warm.deletions, vec!["B".to_string()]);
        assert_eq!(warm.new_token, EwsAdapter::events_token(Some("COOKIE-2")));
    }

    /// Regression: the adapter's own SyncFolderItems cookie can be advanced
    /// (and persisted) independently by the `get_events` read path — the
    /// reminder scan drains the same per-folder state on its own schedule.
    /// The host-facing delta must therefore re-drain from the HOST's
    /// `since_token`, never from our advanced cookie; otherwise a change that
    /// read already consumed but never wrote to the host cache is lost (an
    /// edited Outlook event stuck at its old time until a full resync). Here
    /// the adapter sits at `ADAPTER-AHEAD` while the host is still at
    /// `HOST-BEHIND`; the delta must hit the server with `HOST-BEHIND`.
    #[tokio::test]
    async fn delta_drains_from_host_token_not_the_adapters_advanced_cookie() {
        use mockito::Matcher;
        let mut server = Server::new_async().await;

        // The SyncFolderItems page is served ONLY when the request carries the
        // host's cursor. If the code regressed to draining from the adapter's
        // own (advanced) cookie, this matcher fails → the mock 501s → the call
        // errors → the test fails loudly.
        let update = r#"<t:Update><t:CalendarItem>
                 <t:ItemId Id="A" ChangeKey="CKA2"/>
                 <t:Subject>Alpha v2</t:Subject>
                 <t:Start>2026-05-20T08:30:00Z</t:Start>
                 <t:End>2026-05-20T09:30:00Z</t:End>
                 <t:CalendarItemType>Single</t:CalendarItemType>
               </t:CalendarItem></t:Update>"#;
        let _sync = server
            .mock("POST", "/")
            .match_body(Matcher::AllOf(vec![
                Matcher::Regex("SyncFolderItems".into()),
                Matcher::Regex("HOST-BEHIND".into()),
            ]))
            .with_status(200)
            .with_body(sync_page("COOKIE-3", update))
            .expect(1)
            .create_async()
            .await;
        let _enrich = server
            .mock("POST", "/")
            .match_body(Matcher::Regex("GetItem".into()))
            .with_status(200)
            .with_body(getitem_body(
                r#"<t:CalendarItem><t:ItemId Id="A" ChangeKey="CKA2"/></t:CalendarItem>"#,
            ))
            .expect(1)
            .create_async()
            .await;

        let adapter = EwsAdapter::new(server.url(), creds());
        // Seed the per-folder state as if a prior get_events drain advanced
        // the cookie past the change and persisted it, with the OLD item still
        // cached.
        {
            let mut guard = adapter.events_sync.lock().await;
            let mut state = SyncedFolderState {
                sync_state: Some("ADAPTER-AHEAD".into()),
                parser: api::ITEM_PARSER,
                ..Default::default()
            };
            state.items.insert(
                "A".into(),
                ParsedItem {
                    item_id: "A".into(),
                    subject: "Alpha".into(),
                    ..ParsedItem::default()
                },
            );
            guard.insert("FA|FCK".into(), state);
        }

        // The host's token, emitted by this build: incremental.
        let host_token = EwsAdapter::events_token(Some("HOST-BEHIND"));
        let cs = adapter
            .get_events_delta("FA|FCK", range(), host_token.as_deref())
            .await
            .expect("delta must re-drain from the host token, not the adapter cookie");
        assert!(!cs.full_resync, "host has a token → incremental");
        assert_eq!(cs.changes.len(), 1);
        assert_eq!(cs.changes[0].id, "S:A|CKA2");
        assert_eq!(cs.changes[0].title, "Alpha v2");
        assert_eq!(cs.new_token, EwsAdapter::events_token(Some("COOKIE-3")));
    }

    /// READ_RULE 9 reads every timed event's zones, a single's too: a token
    /// from READ_RULE 8, which read a zone only for a series, emits every
    /// cached single again with its zones (DESIGN-event-time-zone.md, 3d).
    #[tokio::test]
    async fn a_token_from_an_older_read_rule_emits_singles_with_their_zones() {
        use mockito::Matcher;
        let mut server = Server::new_async().await;
        let _sync = server
            .mock("POST", "/")
            .match_body(Matcher::AllOf(vec![
                Matcher::Regex("SyncFolderItems".into()),
                Matcher::Regex("HOST-TOKEN".into()),
            ]))
            .with_status(200)
            .with_body(sync_page("COOKIE-2", ""))
            .expect(1)
            .create_async()
            .await;
        let _enrich = server
            .mock("POST", "/")
            .match_body(Matcher::Regex("GetItem".into()))
            .with_status(200)
            .with_body(getitem_body(
                r#"<t:CalendarItem><t:ItemId Id="S" ChangeKey="CKS"/></t:CalendarItem>"#,
            ))
            .create_async()
            .await;
        let adapter = EwsAdapter::new(server.url(), creds());
        {
            let mut guard = adapter.events_sync.lock().await;
            let mut state = SyncedFolderState {
                sync_state: Some("HOST-TOKEN".into()),
                parser: api::ITEM_PARSER,
                ..Default::default()
            };
            state.items.insert(
                "S".into(),
                ParsedItem {
                    item_id: "S".into(),
                    change_key: Some("CKS".into()),
                    subject: "Call".into(),
                    start: Some("2026-05-21T08:00:00Z".parse().unwrap()),
                    end: Some("2026-05-21T09:00:00Z".parse().unwrap()),
                    item_type: Some("Single".into()),
                    start_time_zone: Some("W. Europe Standard Time".into()),
                    end_time_zone: Some("W. Europe Standard Time".into()),
                    ..ParsedItem::default()
                },
            );
            guard.insert("FA|FCK".into(), state);
        }
        let current = EwsAdapter::emitted_with();
        let rule = format!(".{}~", crate::windows_tz::READ_RULE);
        assert!(current.contains(&rule), "{current}");
        let older = current.replacen(&rule, &format!(".{}~", crate::windows_tz::READ_RULE - 1), 1);
        let cs = adapter
            .get_events_delta("FA|FCK", range(), Some(&format!("zt-{older}:HOST-TOKEN")))
            .await
            .expect("delta");
        assert!(
            cs.full_resync,
            "an older reading rule replaces the host's snapshot"
        );
        assert_eq!(cs.changes.len(), 1);
        assert_eq!(
            (
                cs.changes[0].tzid.as_deref(),
                cs.changes[0].end_tzid.as_deref()
            ),
            (Some("Europe/Berlin"), Some("Europe/Berlin"))
        );
    }

    /// READ_RULE 10 gives a changed occurrence's row its series' zones (4e,
    /// P3): a token from READ_RULE 9 emits the series again from the cache,
    /// each changed occurrence, its own item read or not, with the series'
    /// zones, and nothing is fetched again: the cache holds what it needs.
    #[tokio::test]
    async fn a_token_from_an_older_read_rule_emits_changed_occurrences_in_their_series_zones() {
        use crate::mapping::{
            EwsRecurrence, EwsRecurrencePattern, EwsRecurrenceRange, ModifiedOccurrence,
        };
        use mockito::Matcher;
        let at = |s: &str| -> chrono::DateTime<chrono::Utc> { s.parse().unwrap() };
        let mut server = Server::new_async().await;
        let _sync = server
            .mock("POST", "/")
            .match_body(Matcher::AllOf(vec![
                Matcher::Regex("SyncFolderItems".into()),
                Matcher::Regex("HOST-TOKEN".into()),
            ]))
            .with_status(200)
            .with_body(sync_page("COOKIE-2", ""))
            .expect(1)
            .create_async()
            .await;
        let fetched = server
            .mock("POST", "/")
            .match_body(Matcher::Regex("GetItem".into()))
            .expect(0)
            .create_async()
            .await;
        let adapter = EwsAdapter::new(server.url(), creds());
        {
            let mut guard = adapter.events_sync.lock().await;
            let mut state = SyncedFolderState {
                sync_state: Some("HOST-TOKEN".into()),
                parser: api::ITEM_PARSER,
                ..Default::default()
            };
            let own = ParsedItem {
                item_id: "OCC".into(),
                change_key: Some("CK-OCC".into()),
                subject: "Weekly, later".into(),
                start: Some(at("2026-05-20T10:00:00Z")),
                end: Some(at("2026-05-20T11:00:00Z")),
                item_type: Some("Exception".into()),
                detail_fetched: true,
                ..ParsedItem::default()
            };
            state.items.insert(
                "M".into(),
                ParsedItem {
                    item_id: "M".into(),
                    change_key: Some("CKM".into()),
                    subject: "Weekly".into(),
                    start: Some(at("2026-05-18T08:00:00Z")),
                    end: Some(at("2026-05-18T09:00:00Z")),
                    is_recurring: true,
                    item_type: Some("RecurringMaster".into()),
                    start_time_zone: Some("W. Europe Standard Time".into()),
                    end_time_zone: Some("Eastern Standard Time".into()),
                    recurrence: Some(EwsRecurrence {
                        pattern: EwsRecurrencePattern::Daily { interval: 1 },
                        range: EwsRecurrenceRange::NoEnd,
                    }),
                    modified_occurrences: vec![
                        ModifiedOccurrence {
                            item_id: "OCC".into(),
                            change_key: Some("CK-OCC".into()),
                            start: at("2026-05-20T10:00:00Z"),
                            end: at("2026-05-20T11:00:00Z"),
                            original_start: at("2026-05-20T08:00:00Z"),
                            cancelled: false,
                            own: Some(Box::new(own)),
                        },
                        ModifiedOccurrence {
                            item_id: "OCC-2".into(),
                            change_key: Some("CK-OCC-2".into()),
                            start: at("2026-05-20T14:00:00Z"),
                            end: at("2026-05-20T15:00:00Z"),
                            original_start: at("2026-05-21T08:00:00Z"),
                            cancelled: false,
                            own: None,
                        },
                    ],
                    detail_fetched: true,
                    ..ParsedItem::default()
                },
            );
            guard.insert("FA|FCK".into(), state);
        }
        let current = EwsAdapter::emitted_with();
        let rule = format!(".{}~", crate::windows_tz::READ_RULE);
        assert!(current.contains(&rule), "{current}");
        let older = current.replacen(&rule, &format!(".{}~", crate::windows_tz::READ_RULE - 1), 1);
        let cs = adapter
            .get_events_delta("FA|FCK", range(), Some(&format!("zt-{older}:HOST-TOKEN")))
            .await
            .expect("delta");
        assert!(
            cs.full_resync,
            "an older reading rule replaces the host's snapshot"
        );
        let mut occurrences: Vec<_> = cs
            .changes
            .iter()
            .filter(|e| e.id.contains("::rid::"))
            .map(|e| (e.title.as_str(), e.tzid.as_deref(), e.end_tzid.as_deref()))
            .collect();
        occurrences.sort();
        assert_eq!(
            occurrences,
            [
                ("Weekly", Some("Europe/Berlin"), Some("America/New_York")),
                (
                    "Weekly, later",
                    Some("Europe/Berlin"),
                    Some("America/New_York")
                ),
            ]
        );
        fetched.assert_async().await;
    }

    /// A token from another zone translation — an older build's has no prefix
    /// at all — means the host's snapshot holds zones another translation
    /// read. The delta emits EVERY cached item again (from the raw Windows ids
    /// Exchange sent), not only the changed one, and its new token names this
    /// build's translation, so the next delta is incremental. Because that fact
    /// lives in the host's token, an emit the host never stored is emitted
    /// again. Without this, a series cached as `America/Chihuahua` by an old
    /// table would keep that zone in the views and be written back to Exchange
    /// under the new table's id on its next edit.
    #[tokio::test]
    async fn a_token_from_another_zone_translation_emits_every_cached_item() {
        use mockito::Matcher;
        // READ_RULE 10 gives a changed occurrence's row its series' zones:
        // every cached item is translated again under it.
        assert!(
            crate::windows_tz::translation_id().ends_with(".10"),
            "{}",
            crate::windows_tz::translation_id()
        );
        let mut server = Server::new_async().await;
        let update = r#"<t:Update><t:CalendarItem>
                 <t:ItemId Id="A" ChangeKey="CKA2"/>
                 <t:Subject>Alpha v2</t:Subject>
                 <t:Start>2026-05-20T08:30:00Z</t:Start>
                 <t:End>2026-05-20T09:30:00Z</t:End>
                 <t:CalendarItemType>Single</t:CalendarItemType>
               </t:CalendarItem></t:Update>"#;
        let _first = server
            .mock("POST", "/")
            .match_body(Matcher::AllOf(vec![
                Matcher::Regex("SyncFolderItems".into()),
                Matcher::Regex("HOST-TOKEN".into()),
            ]))
            .with_status(200)
            .with_body(sync_page("COOKIE-4", update))
            .expect(1)
            .create_async()
            .await;
        let _second = server
            .mock("POST", "/")
            .match_body(Matcher::AllOf(vec![
                Matcher::Regex("SyncFolderItems".into()),
                Matcher::Regex("COOKIE-4".into()),
            ]))
            .with_status(200)
            .with_body(sync_page("COOKIE-5", ""))
            .expect(1)
            .create_async()
            .await;
        let _third = server
            .mock("POST", "/")
            .match_body(Matcher::AllOf(vec![
                Matcher::Regex("SyncFolderItems".into()),
                Matcher::Regex("COOKIE-5".into()),
            ]))
            .with_status(200)
            .with_body(sync_page("COOKIE-6", ""))
            .expect(1)
            .create_async()
            .await;
        let _fourth = server
            .mock("POST", "/")
            .match_body(Matcher::AllOf(vec![
                Matcher::Regex("SyncFolderItems".into()),
                Matcher::Regex("COOKIE-6".into()),
            ]))
            .with_status(200)
            .with_body(sync_page("COOKIE-7", ""))
            .expect(1)
            .create_async()
            .await;
        let _enrich = server
            .mock("POST", "/")
            .match_body(Matcher::Regex("GetItem".into()))
            .with_status(200)
            .with_body(getitem_body(
                r#"<t:CalendarItem><t:ItemId Id="A" ChangeKey="CKA2"/></t:CalendarItem>"#,
            ))
            .create_async()
            .await;

        let adapter = EwsAdapter::new(server.url(), creds());
        {
            let mut guard = adapter.events_sync.lock().await;
            let mut state = SyncedFolderState {
                sync_state: Some("HOST-TOKEN".into()),
                parser: api::ITEM_PARSER,
                ..Default::default()
            };
            for (id, subject) in [("A", "Alpha"), ("B", "Bravo")] {
                state.items.insert(
                    id.into(),
                    ParsedItem {
                        item_id: id.into(),
                        change_key: Some(format!("CK{id}")),
                        subject: subject.into(),
                        start: Some("2026-05-21T08:00:00Z".parse().unwrap()),
                        end: Some("2026-05-21T09:00:00Z".parse().unwrap()),
                        ..ParsedItem::default()
                    },
                );
            }
            guard.insert("FA|FCK".into(), state);
        }
        let titles = |cs: &ChangeSet<Event>| {
            let mut titles: Vec<String> = cs.changes.iter().map(|e| e.title.clone()).collect();
            titles.sort_unstable();
            titles
        };

        // An older build's token: the bare cookie, naming no translation.
        let first = adapter
            .get_events_delta("FA|FCK", range(), Some("HOST-TOKEN"))
            .await
            .expect("first delta");
        assert!(
            first.full_resync,
            "a token without this translation replaces the host's snapshot"
        );
        assert_eq!(
            titles(&first),
            ["Alpha v2", "Bravo"],
            "the unchanged item is emitted too"
        );
        assert_eq!(first.new_token, EwsAdapter::events_token(Some("COOKIE-4")));

        // The token it returned names this translation: incremental.
        let second = adapter
            .get_events_delta("FA|FCK", range(), first.new_token.as_deref())
            .await
            .expect("second delta");
        assert!(
            !second.full_resync,
            "this translation's token is incremental"
        );
        assert!(second.changes.is_empty());

        // A token another translation wrote: everything again.
        let third = adapter
            .get_events_delta("FA|FCK", range(), Some("zt-0000000000000000.0:COOKIE-5"))
            .await
            .expect("third delta");
        assert!(
            third.full_resync,
            "another translation's token is a full resync"
        );
        assert_eq!(titles(&third), ["Alpha v2", "Bravo"]);

        // Decision 216: the token names the device's zone too ...
        let zone = iana_time_zone::get_timezone().expect("the test machine names its zone");
        assert!(
            second
                .new_token
                .as_deref()
                .is_some_and(|token| token.contains(&format!("~{zone}:"))),
            "{:?}",
            second.new_token
        );
        // ... and one with this translation, but read on another device zone —
        // the device moved, and its all-day slots are other local midnights
        // now — emits everything again, so the ids follow.
        let moved = format!("zt-{}~Not/This_Zone:COOKIE-6", windows_tz::translation_id());
        let fourth = adapter
            .get_events_delta("FA|FCK", range(), Some(&moved))
            .await
            .expect("fourth delta");
        assert!(
            fourth.full_resync,
            "a token read on another device zone is a full resync"
        );
        assert_eq!(titles(&fourth), ["Alpha v2", "Bravo"]);
    }

    /// State filled by an older item parser lacks fields the read rule needs
    /// (the end zone, 43b). It is dropped and the folder drained from scratch,
    /// even under a current token: the result is a full resync with only what
    /// the server now reports. Kept, the current token would have made the
    /// delta incremental, and the stale item would have stayed.
    #[tokio::test]
    async fn state_from_an_older_item_parser_is_drained_again() {
        let mut server = Server::new_async().await;
        let create = r#"<t:Create><t:CalendarItem>
                 <t:ItemId Id="B" ChangeKey="CKB1"/>
                 <t:Subject>Bravo</t:Subject>
                 <t:Start>2026-05-20T08:30:00Z</t:Start>
                 <t:End>2026-05-20T09:30:00Z</t:End>
                 <t:CalendarItemType>Single</t:CalendarItemType>
               </t:CalendarItem></t:Create>"#;
        let _sync = server
            .mock("POST", "/")
            .match_body(mockito::Matcher::Regex("SyncFolderItems".into()))
            .with_status(200)
            .with_body(sync_page("FRESH-COOKIE", create))
            .expect(1)
            .create_async()
            .await;
        let _enrich = server
            .mock("POST", "/")
            .match_body(mockito::Matcher::Regex("GetItem".into()))
            .with_status(200)
            .with_body(getitem_body(
                r#"<t:CalendarItem><t:ItemId Id="B" ChangeKey="CKB1"/></t:CalendarItem>"#,
            ))
            .create_async()
            .await;

        let adapter = EwsAdapter::new(server.url(), creds());
        {
            let mut guard = adapter.events_sync.lock().await;
            let mut state = SyncedFolderState {
                sync_state: Some("OLD-COOKIE".into()),
                parser: 0,
                ..Default::default()
            };
            state.items.insert(
                "A".into(),
                ParsedItem {
                    item_id: "A".into(),
                    change_key: Some("CKA".into()),
                    subject: "Alpha".into(),
                    start: Some("2026-05-20T10:00:00Z".parse().unwrap()),
                    end: Some("2026-05-20T11:00:00Z".parse().unwrap()),
                    ..ParsedItem::default()
                },
            );
            guard.insert("FA|FCK".into(), state);
        }

        let token = EwsAdapter::events_token(Some("OLD-COOKIE"));
        let cs = adapter
            .get_events_delta("FA|FCK", range(), token.as_deref())
            .await
            .expect("delta");
        assert!(cs.full_resync, "an older parser's state is drained again");
        let titles: Vec<&str> = cs.changes.iter().map(|e| e.title.as_str()).collect();
        assert_eq!(titles, ["Bravo"], "the stale cached item is gone");
        assert_eq!(
            adapter.events_sync.lock().await["FA|FCK"].parser,
            api::ITEM_PARSER
        );
    }

    /// The reminder scan's read (`get_events`) drops an older parser's state
    /// the same way: the folder is drained from scratch, and the stale item,
    /// which lies in the range, is not read.
    #[tokio::test]
    async fn get_events_drains_an_older_parsers_state_again() {
        let mut server = Server::new_async().await;
        let create = r#"<t:Create><t:CalendarItem>
                 <t:ItemId Id="B" ChangeKey="CKB1"/>
                 <t:Subject>Bravo</t:Subject>
                 <t:Start>2026-05-20T08:30:00Z</t:Start>
                 <t:End>2026-05-20T09:30:00Z</t:End>
                 <t:CalendarItemType>Single</t:CalendarItemType>
               </t:CalendarItem></t:Create>"#;
        let _sync = server
            .mock("POST", "/")
            .match_body(mockito::Matcher::Regex("SyncFolderItems".into()))
            .with_status(200)
            .with_body(sync_page("FRESH-COOKIE", create))
            .expect(1)
            .create_async()
            .await;
        let _enrich = server
            .mock("POST", "/")
            .match_body(mockito::Matcher::Regex("GetItem".into()))
            .with_status(200)
            .with_body(getitem_body(
                r#"<t:CalendarItem><t:ItemId Id="B" ChangeKey="CKB1"/></t:CalendarItem>"#,
            ))
            .create_async()
            .await;

        let adapter = EwsAdapter::new(server.url(), creds());
        {
            let mut guard = adapter.events_sync.lock().await;
            let mut state = SyncedFolderState {
                sync_state: Some("OLD-COOKIE".into()),
                parser: 0,
                ..Default::default()
            };
            state.items.insert(
                "A".into(),
                ParsedItem {
                    item_id: "A".into(),
                    change_key: Some("CKA".into()),
                    subject: "Alpha".into(),
                    start: Some("2026-05-20T10:00:00Z".parse().unwrap()),
                    end: Some("2026-05-20T11:00:00Z".parse().unwrap()),
                    ..ParsedItem::default()
                },
            );
            guard.insert("FA|FCK".into(), state);
        }

        let events = adapter.get_events("FA|FCK", range()).await.expect("read");
        let titles: Vec<&str> = events.iter().map(|e| e.title.as_str()).collect();
        assert_eq!(titles, ["Bravo"], "the stale cached item is gone");
        let guard = adapter.events_sync.lock().await;
        assert_eq!(guard["FA|FCK"].parser, api::ITEM_PARSER);
        assert_eq!(guard["FA|FCK"].sync_state.as_deref(), Some("FRESH-COOKIE"));
    }
}

#[cfg(test)]
mod tasks_contacts_delta_tests {
    //! `get_tasks_delta` / `get_contacts_delta` — the CTag-style probe
    //! that gates a full `FindItem` re-read. EWS posts everything to one
    //! endpoint, so the request sequence is laid out as ordered `.expect(1)`
    //! mocks (FIFO), like the existing event-drain test.
    use super::*;
    use mockito::Server;

    fn creds() -> BasicCredentials {
        BasicCredentials {
            username: "alice".into(),
            password: "pw".into(),
        }
    }

    /// An IdOnly SyncFolderItems probe page that terminates the drain.
    fn probe_page(cookie: &str, changes_inner: &str) -> String {
        format!(
            r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body><m:SyncFolderItemsResponse><m:ResponseMessages>
    <m:SyncFolderItemsResponseMessage ResponseClass="Success">
      <m:ResponseCode>NoError</m:ResponseCode>
      <m:SyncState>{cookie}</m:SyncState>
      <m:IncludesLastItemInRange>true</m:IncludesLastItemInRange>
      <m:Changes>{changes_inner}</m:Changes>
    </m:SyncFolderItemsResponseMessage>
  </m:ResponseMessages></m:SyncFolderItemsResponse></s:Body>
</s:Envelope>"#
        )
    }

    const ONE_TASK_FIND: &str = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body><m:FindItemResponse><m:ResponseMessages>
    <m:FindItemResponseMessage ResponseClass="Success">
      <m:ResponseCode>NoError</m:ResponseCode>
      <m:RootFolder TotalItemsInView="1"><t:Items>
        <t:Task>
          <t:ItemId Id="T1" ChangeKey="K1"/>
          <t:Subject>Buy milk</t:Subject>
          <t:Status>NotStarted</t:Status>
        </t:Task>
      </t:Items></m:RootFolder>
    </m:FindItemResponseMessage>
  </m:ResponseMessages></m:FindItemResponse></s:Body>
</s:Envelope>"#;

    #[tokio::test]
    async fn tasks_delta_probe_gates_full_read() {
        let mut server = Server::new_async().await;
        // POST 1 — cold probe with a Create → changed.
        let _probe1 = server
            .mock("POST", "/")
            .with_status(200)
            .with_body(probe_page(
                "TC1",
                r#"<t:Create><t:Task><t:ItemId Id="T1" ChangeKey="K1"/></t:Task></t:Create>"#,
            ))
            .expect(1)
            .create_async()
            .await;
        // POST 2 — the gated full FindItem read.
        let _find = server
            .mock("POST", "/")
            .with_status(200)
            .with_body(ONE_TASK_FIND)
            .expect(1)
            .create_async()
            .await;
        // POST 3 — warm probe, no changes → no-op.
        let _probe2 = server
            .mock("POST", "/")
            .with_status(200)
            .with_body(probe_page("TC2", ""))
            .expect(1)
            .create_async()
            .await;

        let adapter = EwsAdapter::new(server.url(), creds());

        // Cold (no token): probe sees a change → full read → full_resync.
        let cold = adapter.get_tasks_delta("TF|TCK", None).await.unwrap();
        assert!(cold.full_resync);
        assert_eq!(cold.changes.len(), 1);
        assert_eq!(cold.changes[0].title, "Buy milk");
        assert_eq!(cold.new_token.as_deref(), Some("TC1"));

        // Warm (prior cookie): probe sees nothing → empty no-op, fresh cookie.
        let warm = adapter
            .get_tasks_delta("TF|TCK", Some("TC1"))
            .await
            .unwrap();
        assert!(!warm.full_resync);
        assert!(warm.changes.is_empty());
        assert_eq!(warm.new_token.as_deref(), Some("TC2"));
    }

    /// The probe found a change and the read after it failed: the host still
    /// has the old rows and the old cookie, so the next call finds the change
    /// again. One that started from the newer cookie would call them current.
    #[tokio::test]
    async fn a_read_that_failed_after_the_probe_is_made_up_for() {
        use mockito::Matcher::Regex;
        let mut server = Server::new_async().await;
        let changed = r#"<t:Update><t:Task><t:ItemId Id="T1" ChangeKey="K1"/></t:Task></t:Update>"#;
        let from_the_hosts = server
            .mock("POST", "/")
            .match_body(Regex("<m:SyncState>TC0</m:SyncState>".into()))
            .with_body(probe_page("TC1", changed))
            .expect(2)
            .create_async()
            .await;
        let reads = [(500, ""), (200, ONE_TASK_FIND)];
        for (status, body) in reads {
            server
                .mock("POST", "/")
                .match_body(Regex("<m:FindItem ".into()))
                .with_status(status)
                .with_body(body)
                .expect(1)
                .create_async()
                .await;
        }
        let adapter = EwsAdapter::new(server.url(), creds());
        let read = || adapter.get_tasks_delta("TF|TCK", Some("TC0"));
        read().await.unwrap_err();
        let made_up = read().await.unwrap();
        assert!(made_up.full_resync);
        assert_eq!(made_up.changes.len(), 1);
        assert_eq!(made_up.new_token.as_deref(), Some("TC1"));
        from_the_hosts.assert_async().await;
    }

    #[tokio::test]
    async fn contacts_delta_gal_is_unsupported() {
        // The GAL is a ResolveNames walk with no folder cookie — it must
        // surface Unsupported so the host falls back to a full read.
        let server = Server::new_async().await;
        let adapter = EwsAdapter::new(server.url(), creds());
        let err = adapter
            .get_contacts_delta(crate::contacts::GAL_LIST_ID, None)
            .await
            .unwrap_err();
        assert!(matches!(err, CoreError::Unsupported(_)));
    }
}

#[cfg(test)]
mod occurrence_cancellation_tests {
    use super::*;
    use crate::mapping::{
        EwsRecurrence, EwsRecurrencePattern, EwsRecurrenceRange, ModifiedOccurrence, ParsedItem,
    };
    use cal_core::DateRange;
    use chrono::{DateTime, Utc};

    fn dt(s: &str) -> DateTime<Utc> {
        s.parse().unwrap()
    }

    /// A recurring master (not itself cancelled) with two exception overrides:
    /// one the organizer cancelled, one merely moved. The cancelled occurrence's
    /// emitted override must carry `cancelled=true` (so it is dimmed + announced);
    /// the moved one must stay `false`; the master stays a non-cancelled series.
    /// Decision 58a, measured in live round 5: a changed occurrence showed the
    /// SERIES' subject, location, body and reminder, and saving wrote them
    /// back over it. Its own item is read now, and the row is built from it.
    #[test]
    fn a_changed_occurrence_carries_its_own_content() {
        let own = ParsedItem {
            item_id: "OCC-MOVED".into(),
            change_key: Some("CK-OCC".into()),
            subject: "Nur dieser Termin: Retrospektive".into(),
            body: Some("Agenda der Ausnahme".into()),
            location: Some("Raum 2".into()),
            start: Some(dt("2026-08-20T15:00:00Z")),
            end: Some(dt("2026-08-20T15:30:00Z")),
            original_start: Some(dt("2026-08-20T12:00:00Z")),
            reminder_is_set: true,
            reminder_minutes_before_start: Some(5),
            created: Some(dt("2026-07-01T09:00:00Z")),
            last_modified: Some(dt("2026-08-19T08:00:00Z")),
            ..Default::default()
        };
        let master = ParsedItem {
            item_id: "M1".into(),
            subject: "Austausch Frank - Toni".into(),
            location: Some("Raum 1".into()),
            body: Some("Agenda der Serie".into()),
            start: Some(dt("2026-07-23T12:00:00Z")),
            end: Some(dt("2026-07-23T12:30:00Z")),
            is_recurring: true,
            reminder_is_set: true,
            reminder_minutes_before_start: Some(60),
            recurrence: Some(EwsRecurrence {
                pattern: EwsRecurrencePattern::Daily { interval: 14 },
                range: EwsRecurrenceRange::NoEnd,
            }),
            modified_occurrences: vec![ModifiedOccurrence {
                item_id: "OCC-MOVED".into(),
                change_key: Some("CK-OCC".into()),
                start: dt("2026-08-20T15:00:00Z"),
                end: dt("2026-08-20T15:30:00Z"),
                original_start: dt("2026-08-20T12:00:00Z"),
                cancelled: false,
                own: Some(Box::new(own)),
            }],
            ..Default::default()
        };
        let range = DateRange {
            start: dt("2026-08-01T00:00:00Z"),
            end: dt("2026-09-01T00:00:00Z"),
        };
        let mut out = Vec::new();
        emit_item_events(&master, "cal", range, &mut out).unwrap();

        let occurrence = out
            .iter()
            .find(|e| e.id.contains("::rid::"))
            .expect("the occurrence is emitted");
        assert_eq!(occurrence.title, "Nur dieser Termin: Retrospektive");
        assert_eq!(occurrence.location.as_deref(), Some("Raum 2"));
        assert_eq!(
            occurrence.description.as_deref(),
            Some("Agenda der Ausnahme")
        );
        assert_eq!(
            occurrence.reminders.len(),
            1,
            "its own reminder, not the series' hour"
        );
        assert!(
            matches!(
                occurrence.reminders[0].kind,
                cal_core::ReminderKind::Relative { minutes_before: 5 }
            ),
            "{:?}",
            occurrence.reminders
        );
        // The slot is still the master's, and the rule stays with the series.
        assert_eq!(occurrence.start, dt("2026-08-20T15:00:00Z"));
        assert!(occurrence.recurrence.is_none());
        assert_eq!(occurrence.etag.as_deref(), Some("CK-OCC"));
        assert_eq!(occurrence.calendar_id, "cal");
        // Its own timestamps, not a fresh "now" that would churn every read.
        assert_eq!(occurrence.updated_at, dt("2026-08-19T08:00:00Z"));

        let master_ev = out
            .iter()
            .find(|e| e.recurrence.is_some())
            .expect("the master is emitted");
        assert_eq!(master_ev.title, "Austausch Frank - Toni");
        assert_eq!(master_ev.location.as_deref(), Some("Raum 1"));
    }

    /// Where the occurrence's own item could not be read, the row is what it
    /// always was: the series' content at the occurrence's own slot. Wrong,
    /// but not invented — and the write refuses rather than persisting it.
    #[test]
    fn an_unread_occurrence_still_inherits_the_series() {
        let master = ParsedItem {
            item_id: "M1".into(),
            subject: "Austausch Frank - Toni".into(),
            location: Some("Raum 1".into()),
            start: Some(dt("2026-07-23T12:00:00Z")),
            end: Some(dt("2026-07-23T12:30:00Z")),
            is_recurring: true,
            recurrence: Some(EwsRecurrence {
                pattern: EwsRecurrencePattern::Daily { interval: 14 },
                range: EwsRecurrenceRange::NoEnd,
            }),
            modified_occurrences: vec![ModifiedOccurrence {
                item_id: "OCC-MOVED".into(),
                change_key: None,
                start: dt("2026-08-20T15:00:00Z"),
                end: dt("2026-08-20T15:30:00Z"),
                original_start: dt("2026-08-20T12:00:00Z"),
                cancelled: false,
                own: None,
            }],
            ..Default::default()
        };
        let range = DateRange {
            start: dt("2026-08-01T00:00:00Z"),
            end: dt("2026-09-01T00:00:00Z"),
        };
        let mut out = Vec::new();
        emit_item_events(&master, "cal", range, &mut out).unwrap();
        let occurrence = out
            .iter()
            .find(|e| e.id.contains("::rid::"))
            .expect("the occurrence is emitted");
        assert_eq!(occurrence.title, "Austausch Frank - Toni");
        assert_eq!(occurrence.location.as_deref(), Some("Raum 1"));
        assert_eq!(occurrence.start, dt("2026-08-20T15:00:00Z"));
    }

    /// The series' content under an occurrence's slot is a different version
    /// from the occurrence's own copy, although both belong to one occurrence
    /// key: the host takes an equal ETag as proof that the editor opened this
    /// very content (decision 106), and a flip between the two must never pass
    /// for "the same".
    #[test]
    fn an_inherited_row_is_never_the_same_version_as_the_occurrences_own() {
        let own = ParsedItem {
            item_id: "OCC-MOVED".into(),
            subject: "Retrospektive".into(),
            start: Some(dt("2026-08-20T15:00:00Z")),
            end: Some(dt("2026-08-20T15:30:00Z")),
            ..Default::default()
        };
        let master = |own: Option<ParsedItem>, occurrence_key: Option<&str>| ParsedItem {
            item_id: "M1".into(),
            change_key: Some("MCK".into()),
            subject: "Austausch Frank - Toni".into(),
            start: Some(dt("2026-07-23T12:00:00Z")),
            end: Some(dt("2026-07-23T12:30:00Z")),
            is_recurring: true,
            recurrence: Some(EwsRecurrence {
                pattern: EwsRecurrencePattern::Daily { interval: 14 },
                range: EwsRecurrenceRange::NoEnd,
            }),
            modified_occurrences: vec![ModifiedOccurrence {
                item_id: "OCC-MOVED".into(),
                change_key: occurrence_key.map(str::to_string),
                start: dt("2026-08-20T15:00:00Z"),
                end: dt("2026-08-20T15:30:00Z"),
                original_start: dt("2026-08-20T12:00:00Z"),
                cancelled: false,
                own: own.map(Box::new),
            }],
            ..Default::default()
        };
        let range = DateRange {
            start: dt("2026-08-01T00:00:00Z"),
            end: dt("2026-09-01T00:00:00Z"),
        };
        let etag_of = |item: &ParsedItem| {
            let mut out = Vec::new();
            emit_item_events(item, "cal", range, &mut out).unwrap();
            out.into_iter()
                .find(|e| e.id.contains("::rid::"))
                .expect("the occurrence is emitted")
                .etag
        };
        assert_eq!(
            etag_of(&master(Some(own), Some("CK-OCC"))).as_deref(),
            Some("CK-OCC")
        );
        assert_eq!(
            etag_of(&master(None, Some("CK-OCC"))).as_deref(),
            Some("inherited:CK-OCC:MCK")
        );
        assert_eq!(etag_of(&master(None, None)), None, "no version is invented");
    }

    #[test]
    fn cancelled_occurrence_override_is_emitted_cancelled() {
        let master = ParsedItem {
            item_id: "M1".into(),
            subject: "Austausch Frank - Toni".into(),
            start: Some(dt("2026-07-23T12:00:00Z")),
            end: Some(dt("2026-07-23T12:30:00Z")),
            is_recurring: true,
            recurrence: Some(EwsRecurrence {
                pattern: EwsRecurrencePattern::Daily { interval: 14 },
                range: EwsRecurrenceRange::NoEnd,
            }),
            modified_occurrences: vec![
                ModifiedOccurrence {
                    item_id: "OCC-CANCELLED".into(),
                    change_key: None,
                    start: dt("2026-08-06T12:00:00Z"),
                    end: dt("2026-08-06T12:30:00Z"),
                    original_start: dt("2026-08-06T12:00:00Z"),
                    cancelled: true,
                    own: None,
                },
                ModifiedOccurrence {
                    item_id: "OCC-MOVED".into(),
                    change_key: None,
                    start: dt("2026-08-20T15:00:00Z"),
                    end: dt("2026-08-20T15:30:00Z"),
                    original_start: dt("2026-08-20T12:00:00Z"),
                    cancelled: false,
                    own: None,
                },
            ],
            ..Default::default()
        };
        let range = DateRange {
            start: dt("2026-08-01T00:00:00Z"),
            end: dt("2026-09-01T00:00:00Z"),
        };
        let mut out = Vec::new();
        emit_item_events(&master, "cal", range, &mut out).unwrap();

        let aug6 = out
            .iter()
            .find(|e| e.start == dt("2026-08-06T12:00:00Z"))
            .expect("cancelled occurrence emitted");
        assert!(
            aug6.cancelled,
            "organizer-cancelled occurrence must be marked cancelled"
        );

        let aug20 = out
            .iter()
            .find(|e| e.start == dt("2026-08-20T15:00:00Z"))
            .expect("moved occurrence emitted");
        assert!(
            !aug20.cancelled,
            "a merely moved occurrence must stay not-cancelled"
        );

        let master_ev = out
            .iter()
            .find(|e| e.recurrence.is_some())
            .expect("master emitted");
        assert!(
            !master_ev.cancelled,
            "the series master stays not-cancelled"
        );
    }
}

#[cfg(test)]
mod server_zone_tests {
    //! Decision 41a through the adapter: the server is asked once which
    //! Windows zones it knows, before the first write that may name one (an
    //! event created with a zone, a timed single or series updated, a changed
    //! occurrence saved with a zone, which may be created as a single of its
    //! own). An id it does not know refuses a series' write by name (decision
    //! 98a) and falls away from a single's (F3).
    use super::*;

    /// The refusal a forbidden error says, with its detail: `None` for any
    /// other error.
    fn forbidden(err: &CoreError) -> Option<(cal_core::WriteRefusal, &str)> {
        let facts = err.facts().filter(|_| err.code() == "forbidden")?;
        facts
            .refusal
            .map(|refusal| (refusal, facts.detail.as_str()))
    }
    use cal_core::EventRecurrence;
    use chrono::{DateTime, Utc};
    use mockito::Server;
    use std::sync::{Arc, Mutex as StdMutex};

    const ZONES: &str = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body><m:GetServerTimeZonesResponse><m:ResponseMessages>
    <m:GetServerTimeZonesResponseMessage ResponseClass="Success">
      <m:ResponseCode>NoError</m:ResponseCode>
      <m:TimeZoneDefinitions>
        <t:TimeZoneDefinition Name="(UTC+01:00) Amsterdam, Berlin" Id="W. Europe Standard Time"><t:Periods/></t:TimeZoneDefinition>
        <t:TimeZoneDefinition Name="(UTC) Coordinated Universal Time" Id="UTC"><t:Periods/></t:TimeZoneDefinition>
      </m:TimeZoneDefinitions>
    </m:GetServerTimeZonesResponseMessage>
  </m:ResponseMessages></m:GetServerTimeZonesResponse></s:Body>
</s:Envelope>"#;

    const CREATED: &str = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body><m:CreateItemResponse><m:ResponseMessages>
    <m:CreateItemResponseMessage ResponseClass="Success">
      <m:ResponseCode>NoError</m:ResponseCode>
      <m:Items><t:CalendarItem><t:ItemId Id="NEW" ChangeKey="CK"/></t:CalendarItem></m:Items>
    </m:CreateItemResponseMessage>
  </m:ResponseMessages></m:CreateItemResponse></s:Body>
</s:Envelope>"#;

    fn event(title: &str, tzid: Option<&str>) -> NewEvent {
        NewEvent {
            organized_elsewhere: false,
            organizer: None,
            title: title.into(),
            description: None,
            location: None,
            start: "2026-05-20T08:00:00Z".parse().unwrap(),
            end: "2026-05-20T09:00:00Z".parse().unwrap(),
            all_day: false,
            recurrence: tzid.map(|_| EventRecurrence {
                rrule: "FREQ=WEEKLY".into(),
                exceptions: Vec::new(),
            }),
            tzid: tzid.map(str::to_string),
            end_tzid: tzid.map(str::to_string),
            color_label: None,
            color_hex: None,
            reminders: Vec::new(),
            sound: None,
            attendees: Vec::new(),
            send_invitations: false,
            uid_to_keep: None,
            key: None,
            resumes: None,
            keeps_invitation: false,
            invites_by_file: false,
            changed_occurrences: Vec::new(),
        }
    }

    /// The server is asked once, before the first series with a zone, and
    /// an id it does not know refuses that create by name (decision 98a):
    /// nothing goes out for it.
    #[tokio::test]
    async fn the_server_is_asked_once_and_an_unknown_id_refuses_the_create() {
        let mut server = Server::new_async().await;
        let requests = Arc::new(StdMutex::new(Vec::<String>::new()));
        let seen = Arc::clone(&requests);
        let _any = server
            .mock("POST", "/")
            .with_status(200)
            .with_body_from_request(move |request| {
                let body = request.utf8_lossy_body().unwrap().into_owned();
                let answer = if body.contains("GetServerTimeZones") {
                    ZONES
                } else {
                    CREATED
                };
                seen.lock().unwrap().push(body);
                answer.as_bytes().to_vec()
            })
            .create_async()
            .await;

        let adapter = EwsAdapter::new(
            server.url(),
            BasicCredentials {
                username: "alice".into(),
                password: "pw".into(),
            },
        );
        for (title, tzid) in [
            ("Single", None),
            ("Berlin", Some("Europe/Berlin")),
            ("Sao Tome", Some("Africa/Sao_Tome")),
            ("Berlin again", Some("Europe/Berlin")),
        ] {
            let created = adapter.create_event("FA|FCK", event(title, tzid)).await;
            if title == "Sao Tome" {
                let err = created.expect_err("Sao Tome is refused");
                assert!(
                    err.to_string()
                        .contains("series-zone-not-storable: Africa/Sao_Tome not-on-server"),
                    "{err}"
                );
            } else {
                created.unwrap_or_else(|err| panic!("create {title}: {err:?}"));
            }
        }

        let requests = requests.lock().unwrap();
        let kinds: Vec<&str> = requests
            .iter()
            .map(|body| {
                if body.contains("GetServerTimeZones") {
                    "zones"
                } else if body.contains("Sao Tome") {
                    "Sao Tome"
                } else if body.contains("Berlin again") {
                    "Berlin again"
                } else if body.contains("Berlin") {
                    "Berlin"
                } else {
                    "Single"
                }
            })
            .collect();
        assert_eq!(
            kinds,
            ["Single", "zones", "Berlin", "Berlin again"],
            "asked once, before the first series with a zone; Sao Tome not sent"
        );
        let start = r#"<t:StartTimeZone Id="W. Europe Standard Time"/>"#;
        assert!(requests[2].contains(start), "Berlin: {}", requests[2]);
        assert!(requests[3].contains(start), "Berlin again: {}", requests[3]);
    }

    /// 3d: a single with a zone at either edge asks too, once, before its
    /// first create; a single without one never asks.
    #[tokio::test]
    async fn a_single_with_a_zone_asks_the_server_once() {
        for (title, start, end, expected) in [
            ("none", None, None, &["no zone", "no zone"][..]),
            (
                "start only",
                Some("Europe/Berlin"),
                None,
                &["zones", "other zone", "other zone"][..],
            ),
            (
                "end only",
                None,
                Some("Europe/Berlin"),
                &["zones", "other zone", "other zone"][..],
            ),
        ] {
            let mut server = Server::new_async().await;
            let (_mock, requests) = recording_server(&mut server, |_| ZONES.to_string()).await;
            let adapter = EwsAdapter::new(server.url(), alice());
            let single = NewEvent {
                recurrence: None,
                tzid: start.map(str::to_string),
                end_tzid: end.map(str::to_string),
                ..event(title, None)
            };
            // Twice: the second create asks no more.
            for _ in 0..2 {
                adapter
                    .create_event("FA|FCK", single.clone())
                    .await
                    .unwrap_or_else(|err| panic!("create {title}: {err:?}"));
            }
            assert_eq!(shapes(&requests.lock().unwrap()), expected, "{title}");
        }
    }

    /// A timed single as Exchange stores it, in W. Europe at both edges.
    const STORED_TIMED: &str = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body><m:GetItemResponse><m:ResponseMessages>
    <m:GetItemResponseMessage ResponseClass="Success">
      <m:ResponseCode>NoError</m:ResponseCode>
      <m:Items><t:CalendarItem>
        <t:ItemId Id="IID" ChangeKey="CK"/>
        <t:Subject>Call</t:Subject>
        <t:Start>2026-05-20T08:00:00Z</t:Start>
        <t:End>2026-05-20T09:00:00Z</t:End>
        <t:IsAllDayEvent>false</t:IsAllDayEvent>
        <t:CalendarItemType>Single</t:CalendarItemType>
        <t:StartTimeZone Id="W. Europe Standard Time"/>
        <t:EndTimeZone Id="W. Europe Standard Time"/>
      </t:CalendarItem></m:Items>
    </m:GetItemResponseMessage>
  </m:ResponseMessages></m:GetItemResponse></s:Body>
</s:Envelope>"#;

    /// Serves zone requests with `ZONES`, every read with the timed single,
    /// anything else with `CREATED`; records each request body.
    async fn timed_single_server(
        server: &mut Server,
    ) -> (mockito::Mock, Arc<StdMutex<Vec<String>>>) {
        let requests = Arc::new(StdMutex::new(Vec::<String>::new()));
        let seen = Arc::clone(&requests);
        let mock = server
            .mock("POST", "/")
            .with_status(200)
            .with_body_from_request(move |request| {
                let body = request.utf8_lossy_body().unwrap().into_owned();
                let answer = if body.contains("GetServerTimeZones") {
                    ZONES
                } else if body.contains("<m:GetItem>") {
                    STORED_TIMED
                } else {
                    CREATED
                };
                seen.lock().unwrap().push(body);
                answer.as_bytes().to_vec()
            })
            .create_async()
            .await;
        (mock, requests)
    }

    /// The timed single, retitled, with `zone` at both edges.
    fn retitled_single(id: &str, zone: Option<&str>) -> Event {
        Event {
            id: id.into(),
            title: "Call, later".into(),
            start: "2026-05-20T08:00:00Z".parse().unwrap(),
            end: "2026-05-20T09:00:00Z".parse().unwrap(),
            all_day: false,
            tzid: zone.map(str::to_string),
            end_tzid: zone.map(str::to_string),
            ..moved_to_tuesday()
        }
    }

    fn zone_requests(requests: &StdMutex<Vec<String>>) -> usize {
        requests
            .lock()
            .unwrap()
            .iter()
            .filter(|body| body.contains("GetServerTimeZones"))
            .count()
    }

    /// 3d: updating a timed single asks the server which zones it knows (a
    /// moved one writes its zones again, a zone taken away writes `UTC`); an
    /// occurrence never asks.
    #[tokio::test]
    async fn updating_a_timed_single_asks_for_the_servers_zones() {
        let mut server = Server::new_async().await;
        let (_mock, requests) = timed_single_server(&mut server).await;
        let adapter = EwsAdapter::new(server.url(), alice());
        // Whether the occurrence's write itself goes through does not matter
        // here, only that it does not ask.
        let _ = adapter
            .update_event(retitled_single("O:OID|CK", Some("Europe/Berlin")))
            .await;
        assert_eq!(zone_requests(&requests), 0, "an occurrence never asks");
        adapter
            .update_event(retitled_single("S:IID|CK", Some("Europe/Berlin")))
            .await
            .expect("update");
        assert_eq!(zone_requests(&requests), 1);
    }

    /// 4e: a changed occurrence saved with a zone asks too: Exchange may
    /// refuse to move it in place, and then it is created as a single of its
    /// own in those zones (E6), where an id the server does not know falls
    /// away (F3, 41a). One without a zone never asks.
    #[tokio::test]
    async fn a_changed_occurrence_saved_with_a_zone_asks_for_the_servers_zones() {
        let mut server = Server::new_async().await;
        let (_mock, requests) = timed_single_server(&mut server).await;
        let adapter = EwsAdapter::new(server.url(), alice());
        let id = crate::mapping::encode_override_event_id(
            "M:MID|MCK",
            "2026-05-20T08:00:00Z".parse().unwrap(),
        );
        // Whether the writes themselves go through does not matter here, only
        // whether they ask.
        let _ = adapter.update_event(retitled_single(&id, None)).await;
        assert_eq!(zone_requests(&requests), 0, "no zone, no question");
        let _ = adapter
            .update_event(retitled_single(&id, Some("Europe/Berlin")))
            .await;
        assert_eq!(zone_requests(&requests), 1);
    }

    /// 3d, D1: a single saved from a row read without its zones takes none
    /// away: the update goes out without a zone.
    #[tokio::test]
    async fn a_single_saved_from_an_old_row_takes_no_zone_away() {
        let mut server = Server::new_async().await;
        let (_mock, requests) = timed_single_server(&mut server).await;
        let adapter = EwsAdapter::new(server.url(), alice());
        adapter
            .update_event(retitled_single("S:IID|CK", None))
            .await
            .expect("update");
        let requests = requests.lock().unwrap();
        let update = requests
            .iter()
            .find(|body| body.contains("UpdateItem"))
            .expect("an UpdateItem");
        assert!(update.contains("Call, later"), "{update}");
        assert!(!update.contains("TimeZone"), "{update}");
    }

    /// Serves each zone request from `zones(how many were asked before)` and
    /// every other POST with `CREATED`, and records each request body.
    async fn recording_server(
        server: &mut Server,
        zones: impl Fn(usize) -> String + Send + Sync + 'static,
    ) -> (mockito::Mock, Arc<StdMutex<Vec<String>>>) {
        let requests = Arc::new(StdMutex::new(Vec::<String>::new()));
        let seen = Arc::clone(&requests);
        let mock = server
            .mock("POST", "/")
            .with_status(200)
            .with_body_from_request(move |request| {
                let body = request.utf8_lossy_body().unwrap().into_owned();
                let mut seen = seen.lock().unwrap();
                let answer = if body.contains("GetServerTimeZones") {
                    let asked = seen
                        .iter()
                        .filter(|b| b.contains("GetServerTimeZones"))
                        .count();
                    zones(asked)
                } else {
                    CREATED.to_string()
                };
                seen.push(body);
                answer.into_bytes()
            })
            .create_async()
            .await;
        (mock, requests)
    }

    fn alice() -> BasicCredentials {
        BasicCredentials {
            username: "alice".into(),
            password: "pw".into(),
        }
    }

    /// What each recorded request was: a zone request, the read a write makes
    /// first (decision 58a), a create naming São Tomé's id, or a create
    /// without a zone.
    fn shapes(requests: &[String]) -> Vec<&'static str> {
        requests
            .iter()
            .map(|body| {
                if body.contains("GetServerTimeZones") {
                    "zones"
                } else if body.contains("<m:GetItem>") {
                    // Before the zone shapes: the detail shape names
                    // `calendar:StartTimeZone`, so a read would read as a
                    // write that carries a zone.
                    "read"
                } else if body.contains(r#"<t:StartTimeZone Id="Sao Tome Standard Time"/>"#) {
                    "with id"
                } else if body.contains("TimeZone") {
                    "other zone"
                } else {
                    "no zone"
                }
            })
            .collect()
    }

    /// A zone request that fails is not kept: the save writes CLDR's id, and
    /// the next save asks again and follows the answer, which here refuses
    /// it (decision 98a) and keeps refusing without asking a third time.
    #[tokio::test]
    async fn a_failed_zone_request_is_asked_again_on_the_next_save() {
        let mut server = Server::new_async().await;
        let (_mock, requests) = recording_server(&mut server, |asked| {
            if asked == 0 {
                ZONES
                    .replace(r#"ResponseClass="Success""#, r#"ResponseClass="Error""#)
                    .replace(
                        "<m:ResponseCode>NoError",
                        "<m:ResponseCode>ErrorInternalServerError",
                    )
            } else {
                ZONES.to_string()
            }
        })
        .await;
        let adapter = EwsAdapter::new(server.url(), alice());
        let mut refused = Vec::new();
        for _ in 0..3 {
            refused.push(
                adapter
                    .create_event("FA|FCK", event("Sao Tome", Some("Africa/Sao_Tome")))
                    .await
                    .is_err(),
            );
        }
        assert_eq!(refused, [false, true, true]);
        assert_eq!(
            shapes(&requests.lock().unwrap()),
            ["zones", "with id", "zones"]
        );
    }

    /// A server that knows no zones is kept as knowing none: it is asked once,
    /// and CLDR's ids are written.
    #[tokio::test]
    async fn an_empty_zone_answer_is_kept() {
        let mut server = Server::new_async().await;
        let empty = ZONES
            .lines()
            .filter(|line| !line.contains("TimeZoneDefinition "))
            .collect::<Vec<_>>()
            .join("\n");
        let (_mock, requests) = recording_server(&mut server, move |_| empty.clone()).await;
        let adapter = EwsAdapter::new(server.url(), alice());
        for _ in 0..2 {
            adapter
                .create_event("FA|FCK", event("Sao Tome", Some("Africa/Sao_Tome")))
                .await
                .expect("create");
        }
        assert_eq!(
            shapes(&requests.lock().unwrap()),
            ["zones", "with id", "with id"]
        );
    }

    /// Decision 46a through the adapter: an all-day series with a stored zone
    /// neither asks the server for its zones nor writes one.
    #[tokio::test]
    async fn an_all_day_series_neither_asks_for_nor_writes_a_zone() {
        let mut server = Server::new_async().await;
        let (_mock, requests) = recording_server(&mut server, |_| ZONES.to_string()).await;
        let adapter = EwsAdapter::new(server.url(), alice());
        let mut all_day = event("All-day Berlin", Some("Europe/Berlin"));
        all_day.all_day = true;
        all_day.start = "2026-10-18T22:00:00Z".parse().unwrap();
        all_day.end = "2026-10-19T22:00:00Z".parse().unwrap();
        adapter
            .create_event("FA|FCK", all_day)
            .await
            .expect("create");
        assert_eq!(shapes(&requests.lock().unwrap()), ["no zone"]);
    }

    /// The same on update: saving an all-day series that stores Outlook's zone
    /// neither asks the server nor writes the zone back.
    #[tokio::test]
    async fn updating_an_all_day_series_neither_asks_for_nor_writes_a_zone() {
        let mut server = Server::new_async().await;
        // The series as Exchange stores it, in W. Europe, a week earlier: the
        // update moves its day, so the write goes out (decision 237 writes an
        // all-day day only with the zones the copy names).
        const STORED: &str = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body><m:GetItemResponse><m:ResponseMessages>
    <m:GetItemResponseMessage ResponseClass="Success">
      <m:ResponseCode>NoError</m:ResponseCode>
      <m:Items><t:CalendarItem>
        <t:ItemId Id="IID" ChangeKey="CK"/>
        <t:Subject>All-day Berlin</t:Subject>
        <t:Start>2026-10-11T22:00:00Z</t:Start>
        <t:End>2026-10-12T22:00:00Z</t:End>
        <t:IsAllDayEvent>true</t:IsAllDayEvent>
        <t:CalendarItemType>Single</t:CalendarItemType>
        <t:StartTimeZone Id="W. Europe Standard Time"/>
        <t:EndTimeZone Id="W. Europe Standard Time"/>
      </t:CalendarItem></m:Items>
    </m:GetItemResponseMessage>
  </m:ResponseMessages></m:GetItemResponse></s:Body>
</s:Envelope>"#;
        let requests = Arc::new(StdMutex::new(Vec::<String>::new()));
        let seen = Arc::clone(&requests);
        let _mock = server
            .mock("POST", "/")
            .with_status(200)
            .with_body_from_request(move |request| {
                let body = request.utf8_lossy_body().unwrap().into_owned();
                let answer = if body.contains("GetServerTimeZones") {
                    ZONES
                } else if body.contains("<m:GetItem>") {
                    STORED
                } else {
                    CREATED
                };
                seen.lock().unwrap().push(body);
                answer.as_bytes().to_vec()
            })
            .create_async()
            .await;
        let adapter = EwsAdapter::new(server.url(), alice());
        let stamp: chrono::DateTime<chrono::Utc> = "2026-09-15T00:00:00Z".parse().unwrap();
        let series = Event {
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
            id: "S:IID|CK".into(),
            calendar_id: "FA|FCK".into(),
            title: "All-day Berlin".into(),
            description: None,
            location: None,
            start: "2026-10-18T22:00:00Z".parse().unwrap(),
            end: "2026-10-19T22:00:00Z".parse().unwrap(),
            all_day: true,
            recurrence: Some(EventRecurrence {
                rrule: "FREQ=WEEKLY;BYDAY=MO".into(),
                exceptions: Vec::new(),
            }),
            tzid: Some("Europe/Berlin".into()),
            end_tzid: Some("Europe/Berlin".into()),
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
            created_at: stamp,
            updated_at: stamp,
            etag: Some("CK".into()),
            organizer: None,
            attendee_responses: Vec::new(),
            cancelled: false,
            scheduling_silenced: false,
            invites_by_file: false,
            ical_uid: None,
        };
        adapter.update_event(series).await.expect("update");
        assert_eq!(
            shapes(&requests.lock().unwrap()),
            // The read is decision 58a's; what this test measures is the
            // write after it, which still neither asks for zones nor names one.
            ["read", "no zone"],
        );
    }

    /// An all-day single as Exchange stores it, its start zone given as
    /// `zone_xml`, on Monday 12 October in W. Europe.
    fn stored_single(zone_xml: &str) -> String {
        format!(
            r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body><m:GetItemResponse><m:ResponseMessages>
    <m:GetItemResponseMessage ResponseClass="Success">
      <m:ResponseCode>NoError</m:ResponseCode>
      <m:Items><t:CalendarItem>
        <t:ItemId Id="IID" ChangeKey="CK"/>
        <t:Subject>Custom</t:Subject>
        <t:Start>2026-10-11T22:00:00Z</t:Start>
        <t:End>2026-10-12T22:00:00Z</t:End>
        <t:IsAllDayEvent>true</t:IsAllDayEvent>
        <t:CalendarItemType>Single</t:CalendarItemType>
        {zone_xml}
      </t:CalendarItem></m:Items>
    </m:GetItemResponseMessage>
  </m:ResponseMessages></m:GetItemResponse></s:Body>
</s:Envelope>"#
        )
    }

    /// A custom zone with W. Europe's rules (synthetic; the 8a live test
    /// captured Exchange 2019 echoing only a definition the test wrote, none
    /// from an iPhone or an invitation).
    const CUSTOM_W_EUROPE: &str = r#"<t:StartTimeZone Id="Customized Time Zone" Name="">
          <t:Periods>
            <t:Period Bias="-PT1H" Name="Standard" Id="c/std"/>
            <t:Period Bias="-PT2H" Name="Daylight" Id="c/dst"/>
          </t:Periods>
          <t:TransitionsGroups><t:TransitionsGroup Id="0">
            <t:RecurringDayTransition><t:To Kind="Period">c/dst</t:To><t:TimeOffset>PT2H</t:TimeOffset><t:Month>3</t:Month><t:DayOfWeek>Sunday</t:DayOfWeek><t:Occurrence>-1</t:Occurrence></t:RecurringDayTransition>
            <t:RecurringDayTransition><t:To Kind="Period">c/std</t:To><t:TimeOffset>PT3H</t:TimeOffset><t:Month>10</t:Month><t:DayOfWeek>Sunday</t:DayOfWeek><t:Occurrence>-1</t:Occurrence></t:RecurringDayTransition>
          </t:TransitionsGroup></t:TransitionsGroups>
          <t:Transitions><t:Transition><t:To Kind="Group">0</t:To></t:Transition></t:Transitions>
        </t:StartTimeZone>"#;

    /// The same appointment moved to Tuesday 13 October, on this device's
    /// midnights (an all-day day is kept that way).
    fn moved_to_tuesday() -> Event {
        let stamp: chrono::DateTime<chrono::Utc> = "2026-10-01T00:00:00Z".parse().unwrap();
        let midnight = |d: &str| {
            crate::mapping::local_midnight_in(d.parse().unwrap(), &chrono::Local).unwrap()
        };
        Event {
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
            id: "S:IID|CK".into(),
            calendar_id: "FA|FCK".into(),
            title: "Custom".into(),
            description: None,
            location: None,
            start: midnight("2026-10-13"),
            end: midnight("2026-10-14"),
            all_day: true,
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
            created_at: stamp,
            updated_at: stamp,
            etag: Some("CK".into()),
            organizer: None,
            attendee_responses: Vec::new(),
            cancelled: false,
            scheduling_silenced: false,
            invites_by_file: false,
            ical_uid: None,
        }
    }

    async fn serve_stored(server: &mut Server, stored: String) -> Arc<StdMutex<Vec<String>>> {
        let requests = Arc::new(StdMutex::new(Vec::<String>::new()));
        let seen = Arc::clone(&requests);
        server
            .mock("POST", "/")
            .with_status(200)
            .with_body_from_request(move |request| {
                let body = request.utf8_lossy_body().unwrap().into_owned();
                let answer = if body.contains("<m:GetItem>") {
                    stored.clone()
                } else {
                    CREATED.to_string()
                };
                seen.lock().unwrap().push(body);
                answer.into_bytes()
            })
            .create_async()
            .await;
        requests
    }

    /// Decisions 232 and 47a through the adapter: a custom zone's day moves
    /// on the midnights its definition gives, with no zone written.
    #[tokio::test]
    async fn an_all_day_day_in_a_custom_zone_moves_on_its_definition() {
        let mut server = Server::new_async().await;
        let requests = serve_stored(&mut server, stored_single(CUSTOM_W_EUROPE)).await;
        let adapter = EwsAdapter::new(server.url(), alice());
        adapter
            .update_event(moved_to_tuesday())
            .await
            .expect("update");
        let requests = requests.lock().unwrap();
        let update = requests
            .iter()
            .find(|b| b.contains("UpdateItem"))
            .expect("an UpdateItem");
        assert!(
            update.contains("<t:Start>2026-10-12T22:00:00Z</t:Start>")
                && update.contains("<t:End>2026-10-13T22:00:00Z</t:End>"),
            "{update}"
        );
        assert!(!update.contains("TimeZone"), "{update}");
    }

    /// A weekly Monday series, 10:00 in Berlin, four times, as Exchange
    /// stores it in W. Europe.
    const STORED_WEEKLY_W_EUROPE: &str = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body><m:GetItemResponse><m:ResponseMessages>
    <m:GetItemResponseMessage ResponseClass="Success">
      <m:ResponseCode>NoError</m:ResponseCode>
      <m:Items><t:CalendarItem>
        <t:ItemId Id="IID" ChangeKey="CK"/>
        <t:Subject>Weekly</t:Subject>
        <t:Start>2026-11-02T09:00:00Z</t:Start>
        <t:End>2026-11-02T10:00:00Z</t:End>
        <t:IsAllDayEvent>false</t:IsAllDayEvent>
        <t:CalendarItemType>RecurringMaster</t:CalendarItemType>
        <t:Recurrence>
          <t:WeeklyRecurrence>
            <t:Interval>1</t:Interval>
            <t:DaysOfWeek>Monday</t:DaysOfWeek>
            <t:FirstDayOfWeek>Monday</t:FirstDayOfWeek>
          </t:WeeklyRecurrence>
          <t:NumberedRecurrence>
            <t:StartDate>2026-11-02+01:00</t:StartDate>
            <t:NumberOfOccurrences>4</t:NumberOfOccurrences>
          </t:NumberedRecurrence>
        </t:Recurrence>
        <t:StartTimeZone Id="W. Europe Standard Time"/>
        <t:EndTimeZone Id="W. Europe Standard Time"/>
      </t:CalendarItem></m:Items>
    </m:GetItemResponseMessage>
  </m:ResponseMessages></m:GetItemResponse></s:Body>
</s:Envelope>"#;

    /// Decisions 240 and 241 through the adapter: a weekly Monday series
    /// Exchange stores in W. Europe, read back as Aperio reads it, switched to
    /// New York at the same instant. The request names the zone first, then
    /// the slot on the new clock; 10:00 in Berlin is the same Monday in New
    /// York, so no rule goes out.
    #[tokio::test]
    async fn a_zone_switch_writes_the_zone_before_the_slot_and_no_rule() {
        let stored = STORED_WEEKLY_W_EUROPE;
        let item = crate::mapping::parse_get_calendar_items_response(stored)
            .unwrap()
            .remove(0);
        let opened = crate::mapping::to_event(item, "FA|FCK").unwrap();
        assert_eq!(opened.series_zone(), Some("Europe/Berlin"));
        let mut edit = opened.clone();
        edit.tzid = Some("America/New_York".into());
        edit.keep_fields = cal_core::event_diff::kept_fields(&edit, Some(&opened), true);

        let mut server = Server::new_async().await;
        let requests = serve_stored(&mut server, stored.to_string()).await;
        let adapter = EwsAdapter::new(server.url(), alice());
        adapter.update_event(edit).await.expect("update");
        let requests = requests.lock().unwrap();
        let update = requests
            .iter()
            .find(|b| b.contains("UpdateItem"))
            .expect("an UpdateItem");
        let zone = update
            .find(r#"FieldURI="calendar:StartTimeZone""#)
            .expect("the zone");
        let start = update
            .find(r#"FieldURI="calendar:Start""#)
            .expect("the slot");
        assert!(zone < start, "{update}");
        assert!(
            update.contains(r#"<t:StartTimeZone Id="Eastern Standard Time"/>"#),
            "{update}"
        );
        assert!(
            update.contains("<t:Start>2026-11-02T09:00:00Z</t:Start>"),
            "{update}"
        );
        assert!(!update.contains("calendar:Recurrence"), "{update}");
    }

    /// [`STORED_WEEKLY_W_EUROPE`] with one occurrence changed on its own (the
    /// 9th, moved an hour later) and, with `deleted`, the 16th deleted.
    fn stored_with_occurrences(changed: bool, deleted: bool) -> String {
        let mut extra = String::new();
        if changed {
            extra.push_str(
                "<t:ModifiedOccurrences><t:Occurrence>
          <t:ItemId Id=\"OCC9\" ChangeKey=\"OCK9\"/>
          <t:Start>2026-11-09T10:00:00Z</t:Start>
          <t:End>2026-11-09T11:00:00Z</t:End>
          <t:OriginalStart>2026-11-09T09:00:00Z</t:OriginalStart>
        </t:Occurrence></t:ModifiedOccurrences>",
            );
        }
        if deleted {
            extra.push_str(
                "<t:DeletedOccurrences><t:DeletedOccurrence>
          <t:Start>2026-11-16T09:00:00Z</t:Start>
        </t:DeletedOccurrence></t:DeletedOccurrences>",
            );
        }
        STORED_WEEKLY_W_EUROPE.replace("</t:Recurrence>", &format!("</t:Recurrence>{extra}"))
    }

    /// The series read back as Aperio reads it, and `change` applied as the
    /// editor saves it.
    fn opened_and_edited(stored: &str, change: impl FnOnce(&mut Event)) -> Event {
        let item = crate::mapping::parse_get_calendar_items_response(stored)
            .unwrap()
            .remove(0);
        let opened = crate::mapping::to_event(item, "FA|FCK").unwrap();
        let mut edit = opened.clone();
        change(&mut edit);
        edit.keep_fields = cal_core::event_diff::kept_fields(&edit, Some(&opened), true);
        edit
    }

    /// A server that answers by the request: `answer` gets each body and
    /// whether an UpdateItem has already been answered.
    async fn serve_routed(
        server: &mut Server,
        answer: impl Fn(&str, bool) -> String + Send + Sync + 'static,
    ) -> Arc<StdMutex<Vec<String>>> {
        let requests = Arc::new(StdMutex::new(Vec::<String>::new()));
        let seen = Arc::clone(&requests);
        server
            .mock("POST", "/")
            .with_status(200)
            .with_body_from_request(move |request| {
                let body = request.utf8_lossy_body().unwrap().into_owned();
                let mut seen = seen.lock().unwrap();
                let updated = seen.iter().any(|b| b.contains("<m:UpdateItem"));
                let reply = answer(&body, updated);
                seen.push(body);
                reply.into_bytes()
            })
            .create_async()
            .await;
        requests
    }

    fn envelope(inner: &str) -> String {
        format!(
            r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body>{inner}</s:Body>
</s:Envelope>"#
        )
    }

    fn updated(change_key: &str) -> String {
        envelope(&format!(
            r#"<m:UpdateItemResponse><m:ResponseMessages>
    <m:UpdateItemResponseMessage ResponseClass="Success">
      <m:ResponseCode>NoError</m:ResponseCode>
      <m:Items><t:CalendarItem><t:ItemId Id="IID" ChangeKey="{change_key}"/></t:CalendarItem></m:Items>
    </m:UpdateItemResponseMessage>
  </m:ResponseMessages></m:UpdateItemResponse>"#
        ))
    }

    fn deleted_answer() -> String {
        envelope(
            r#"<m:DeleteItemResponse><m:ResponseMessages>
    <m:DeleteItemResponseMessage ResponseClass="Success">
      <m:ResponseCode>NoError</m:ResponseCode>
    </m:DeleteItemResponseMessage>
  </m:ResponseMessages></m:DeleteItemResponse>"#,
        )
    }

    /// One occurrence as a GetItem on its `OccurrenceItemId` answers it.
    fn occurrence(start: &str) -> String {
        let start: DateTime<Utc> = start.parse().unwrap();
        let end = start + chrono::Duration::hours(1);
        envelope(&format!(
            r#"<m:GetItemResponse><m:ResponseMessages>
    <m:GetItemResponseMessage ResponseClass="Success">
      <m:ResponseCode>NoError</m:ResponseCode>
      <m:Items><t:CalendarItem>
        <t:ItemId Id="OCC" ChangeKey="OCK"/>
        <t:Subject>Weekly</t:Subject>
        <t:Start>{}</t:Start>
        <t:End>{}</t:End>
        <t:CalendarItemType>Occurrence</t:CalendarItemType>
      </t:CalendarItem></m:Items>
    </m:GetItemResponseMessage>
  </m:ResponseMessages></m:GetItemResponse>"#,
            start.format("%Y-%m-%dT%H:%M:%SZ"),
            end.format("%Y-%m-%dT%H:%M:%SZ"),
        ))
    }

    fn instance_index(body: &str) -> Option<u32> {
        let at = body.find("InstanceIndex=\"")? + "InstanceIndex=\"".len();
        body[at..].split('"').next()?.parse().ok()
    }

    /// Decisions 245 and 247 through the adapter: the series with one
    /// occurrence changed on its own, switched to New York. Writing its slot
    /// again would make Exchange drop that change (the zone-first live test,
    /// L3a), so without the user's consent nothing is sent, and the refusal,
    /// carried as Forbidden, says what would be rewritten and how many would be
    /// lost. With the consent the update goes out.
    #[tokio::test]
    async fn a_zone_switch_that_would_drop_a_change_asks_first() {
        let stored = stored_with_occurrences(true, false);
        let switch = |e: &mut Event| e.tzid = Some("America/New_York".into());

        let mut server = Server::new_async().await;
        let requests = serve_stored(&mut server, stored.clone()).await;
        let adapter = EwsAdapter::new(server.url(), alice());
        let err = adapter
            .update_event(opened_and_edited(&stored, switch))
            .await
            .unwrap_err();
        assert_eq!(
            forbidden(&err),
            Some((cal_core::WriteRefusal::ExceptionsWouldBeLost, ""))
        );
        assert_eq!(
            err.facts().and_then(|facts| facts.loss),
            Some(cal_core::SeriesLoss::new(
                cal_core::SeriesRewrite::Zone,
                1,
                0
            ))
        );
        assert!(
            !requests
                .lock()
                .unwrap()
                .iter()
                .any(|b| b.contains("UpdateItem")),
            "nothing is sent"
        );

        let mut server = Server::new_async().await;
        let stored_again = stored.clone();
        let requests = serve_routed(&mut server, move |body, _| {
            if body.contains("<m:UpdateItem") {
                updated("CK2")
            } else {
                stored_again.clone()
            }
        })
        .await;
        let adapter = EwsAdapter::new(server.url(), alice());
        let consented = opened_and_edited(&stored, |e| {
            switch(e);
            e.accepts_exception_loss = true;
        });
        let saved = adapter.update_event(consented).await.expect("update");
        assert!(
            !saved.accepts_exception_loss,
            "the consent was for this write only"
        );
        assert!(saved.deletions_not_restored.is_empty());
        assert!(
            requests
                .lock()
                .unwrap()
                .iter()
                .any(|b| b.contains("<m:UpdateItem")),
            "the update goes out"
        );
    }

    /// Live round F7 through the adapter (B8, C1 to C4): the same series with
    /// a changed and a deleted occurrence, only its end put in London. Both
    /// zones and then the slot go out, the slot at the instants it had, and
    /// Exchange keeps both occurrences: nothing is asked, no occurrence is
    /// looked up, none is deleted again.
    #[tokio::test]
    async fn an_end_zone_change_on_a_series_with_changes_goes_out_unasked() {
        let stored = stored_with_occurrences(true, true);
        let mut server = Server::new_async().await;
        let stored_again = stored.clone();
        let requests = serve_routed(&mut server, move |body, _| {
            if body.contains("<m:UpdateItem") {
                updated("CK2")
            } else {
                stored_again.clone()
            }
        })
        .await;
        let adapter = EwsAdapter::new(server.url(), alice());
        let saved = adapter
            .update_event(opened_and_edited(&stored, |e| {
                e.end_tzid = Some("Europe/London".into());
            }))
            .await
            .expect("no question first");
        assert!(saved.deletions_not_restored.is_empty());
        let requests = requests.lock().unwrap();
        let update = requests
            .iter()
            .find(|b| b.contains("<m:UpdateItem"))
            .expect("the update goes out");
        assert!(
            update.contains(r#"<t:EndTimeZone Id="GMT Standard Time"/>"#),
            "{update}"
        );
        assert!(
            update.contains("<t:Start>2026-11-02T09:00:00Z</t:Start>"),
            "{update}"
        );
        assert!(
            !requests
                .iter()
                .any(|b| b.contains("InstanceIndex") || b.contains("<m:DeleteItem")),
            "no occurrence is looked up or deleted again"
        );
    }

    /// Decision 253 through the adapter, as live round 6 measured it (R1): a
    /// series with only a deleted occurrence, two hours later. Nothing is lost,
    /// so nothing is asked: the update goes out, and the occurrence Exchange
    /// brought back is deleted again where it now stands — the third, at its
    /// moved time, confirmed by its start before the delete.
    #[tokio::test]
    async fn a_move_deletes_a_deleted_occurrence_again_where_it_now_stands() {
        let stored = stored_with_occurrences(false, true);
        let later = |e: &mut Event| {
            e.start += chrono::Duration::hours(2);
            e.end += chrono::Duration::hours(2);
        };
        // After the update: the series two hours later, nothing deleted.
        let after = STORED_WEEKLY_W_EUROPE
            .replace("2026-11-02T09:00:00Z", "2026-11-02T11:00:00Z")
            .replace("2026-11-02T10:00:00Z", "2026-11-02T12:00:00Z")
            .replace("ChangeKey=\"CK\"", "ChangeKey=\"CK3\"");
        for (occurrences_answer_right, back) in
            [(true, Vec::new()), (false, vec!["2026-11-16T11:00:00Z"])]
        {
            let mut server = Server::new_async().await;
            let (stored, after) = (stored.clone(), after.clone());
            let requests = serve_routed(&mut server, move |body, was_updated| {
                if body.contains("<m:UpdateItem") {
                    updated("CK2")
                } else if body.contains("<m:DeleteItem") {
                    deleted_answer()
                } else if let Some(index) = instance_index(body) {
                    // The 2nd, 9th, 16th, 23rd at 11:00Z — or, where the
                    // server answers otherwise, at 09:00Z, which never passes.
                    let hour = if occurrences_answer_right { 11 } else { 9 };
                    let day = 2 + 7 * (index - 1);
                    occurrence(&format!("2026-11-{day:02}T{hour:02}:00:00Z"))
                } else if was_updated {
                    after.clone()
                } else {
                    stored.clone()
                }
            })
            .await;
            let adapter = EwsAdapter::new(server.url(), alice());
            let saved = adapter
                .update_event(opened_and_edited(
                    &stored_with_occurrences(false, true),
                    later,
                ))
                .await
                .expect("update");
            let back: Vec<DateTime<Utc>> = back.iter().map(|s| s.parse().unwrap()).collect();
            assert_eq!(saved.deletions_not_restored, back);
            let requests = requests.lock().unwrap();
            let deletes: Vec<Option<u32>> = requests
                .iter()
                .filter(|b| b.contains("<m:DeleteItem"))
                .map(|b| instance_index(b))
                .collect();
            if occurrences_answer_right {
                assert_eq!(deletes, [Some(3)], "the third, again");
                assert_eq!(saved.etag.as_deref(), Some("CK3"), "read after the delete");
            } else {
                assert!(deletes.is_empty(), "nothing unconfirmed is deleted");
            }
        }
    }

    /// Exchange brought the deleted occurrence back and has no time for the
    /// rest, wherever it says so — on the series' read after the update, on the
    /// look at an occurrence, on the delete. The save stands, nothing more is
    /// asked, and the occurrence is handed back as one still to delete, not as
    /// one Exchange refused. A delete refused for good is one that did not come
    /// right.
    #[tokio::test]
    async fn an_occurrence_a_busy_exchange_brought_back_is_left_for_later() {
        let stored = stored_with_occurrences(false, true);
        let after = STORED_WEEKLY_W_EUROPE
            .replace("2026-11-02T09:00:00Z", "2026-11-02T11:00:00Z")
            .replace("2026-11-02T10:00:00Z", "2026-11-02T12:00:00Z");
        for (at, code, later) in [
            ("read", "ErrorServerBusy", true),
            ("look", "ErrorServerBusy", true),
            ("delete", "ErrorServerBusy", true),
            ("delete", "ErrorAccessDenied", false),
        ] {
            let mut server = Server::new_async().await;
            let (stored_answer, after_answer) = (stored.clone(), after.clone());
            let requests = serve_routed(&mut server, move |body, was_updated| {
                let step = if body.contains("<m:UpdateItem") {
                    return updated("CK2");
                } else if body.contains("<m:DeleteItem") {
                    "delete"
                } else if instance_index(body).is_some() {
                    "look"
                } else if was_updated {
                    "read"
                } else {
                    return stored_answer.clone();
                };
                if step == at {
                    return envelope(&format!(
                        r#"<m:GetItemResponse><m:ResponseMessages>
    <m:GetItemResponseMessage ResponseClass="Error">
      <m:MessageText>No.</m:MessageText>
      <m:ResponseCode>{code}</m:ResponseCode>
    </m:GetItemResponseMessage>
  </m:ResponseMessages></m:GetItemResponse>"#
                    ));
                }
                match instance_index(body) {
                    Some(index) => {
                        occurrence(&format!("2026-11-{:02}T11:00:00Z", 2 + 7 * (index - 1)))
                    }
                    None => after_answer.clone(),
                }
            })
            .await;
            let adapter = EwsAdapter::new(server.url(), alice());
            // The editor moves the deleted ones along with the series.
            let edit = opened_and_edited(&stored, |e| {
                e.start += chrono::Duration::hours(2);
                e.end += chrono::Duration::hours(2);
                for slot in &mut e.recurrence.as_mut().expect("a series").exceptions {
                    *slot += chrono::Duration::hours(2);
                }
            });
            let saved = adapter.update_event(edit).await.expect("the save stands");
            let there: Vec<DateTime<Utc>> = vec!["2026-11-16T11:00:00Z".parse().unwrap()];
            let (left, told) = if later {
                (there, Vec::new())
            } else {
                (Vec::new(), there)
            };
            assert_eq!(saved.deletions_left, left, "{at} {code}");
            assert_eq!(saved.deletions_not_restored, told, "{at} {code}");
            if later {
                let requests = requests.lock().unwrap();
                let last = requests.last().expect("a request");
                let asked_last = if last.contains("<m:DeleteItem") {
                    "delete"
                } else if instance_index(last).is_some() {
                    "look"
                } else {
                    "read"
                };
                assert_eq!(asked_last, at, "nothing more is asked");
            }
        }
    }

    /// The update told the attendees, and the series they were sent has the
    /// deleted occurrence again: deleting it again cancels it for them too.
    #[tokio::test]
    async fn a_notified_move_cancels_the_deleted_occurrence_again() {
        let stored = stored_with_occurrences(false, true);
        let after = STORED_WEEKLY_W_EUROPE
            .replace("2026-11-02T09:00:00Z", "2026-11-02T11:00:00Z")
            .replace("2026-11-02T10:00:00Z", "2026-11-02T12:00:00Z");
        let mut server = Server::new_async().await;
        let (stored_answer, after_answer) = (stored.clone(), after.clone());
        let requests = serve_routed(&mut server, move |body, was_updated| {
            if body.contains("<m:UpdateItem") {
                updated("CK2")
            } else if body.contains("<m:DeleteItem") {
                deleted_answer()
            } else if let Some(index) = instance_index(body) {
                occurrence(&format!("2026-11-{:02}T11:00:00Z", 2 + 7 * (index - 1)))
            } else if was_updated {
                after_answer.clone()
            } else {
                stored_answer.clone()
            }
        })
        .await;
        let adapter = EwsAdapter::new(server.url(), alice());
        let edit = opened_and_edited(&stored, |e| {
            e.start += chrono::Duration::hours(2);
            e.end += chrono::Duration::hours(2);
            e.attendees = vec!["bob@example.com".into()];
            e.send_invitations = true;
        });
        let saved = adapter.update_event(edit).await.expect("update");
        assert!(saved.deletions_not_restored.is_empty());
        let requests = requests.lock().unwrap();
        let delete = requests
            .iter()
            .find(|b| b.contains("<m:DeleteItem"))
            .expect("the third deleted again");
        assert!(
            delete.contains(r#"SendMeetingCancellations="SendToAllAndSaveCopy""#),
            "{delete}"
        );
    }

    /// A meeting whose invitations the user sends as a file: its change tells
    /// nobody whatever the send flag says, nor does deleting the occurrence
    /// it brought back, and Aperio's marker goes on with it (X1).
    #[tokio::test]
    async fn a_change_to_a_meeting_invited_by_file_tells_nobody() {
        let stored = stored_with_occurrences(false, true);
        let after = STORED_WEEKLY_W_EUROPE
            .replace("2026-11-02T09:00:00Z", "2026-11-02T11:00:00Z")
            .replace("2026-11-02T10:00:00Z", "2026-11-02T12:00:00Z");
        let mut server = Server::new_async().await;
        let (stored_answer, after_answer) = (stored.clone(), after.clone());
        let requests = serve_routed(&mut server, move |body, was_updated| {
            if body.contains("<m:UpdateItem") {
                updated("CK2")
            } else if body.contains("<m:DeleteItem") {
                deleted_answer()
            } else if let Some(index) = instance_index(body) {
                occurrence(&format!("2026-11-{:02}T11:00:00Z", 2 + 7 * (index - 1)))
            } else if was_updated {
                after_answer.clone()
            } else {
                stored_answer.clone()
            }
        })
        .await;
        let adapter = EwsAdapter::new(server.url(), alice());
        let edit = opened_and_edited(&stored, |e| {
            e.start += chrono::Duration::hours(2);
            e.end += chrono::Duration::hours(2);
            e.attendees = vec!["bob@example.com".into()];
            e.send_invitations = true;
            e.invites_by_file = true;
        });
        adapter.update_event(edit).await.expect("update");
        let requests = requests.lock().unwrap();
        let update = requests
            .iter()
            .find(|b| b.contains("<m:UpdateItem"))
            .expect("the update");
        assert!(
            update.contains(r#"SendMeetingInvitationsOrCancellations="SendToNone""#),
            "{update}"
        );
        assert!(update.contains("AperioInvitesByFile"), "{update}");
        let delete = requests
            .iter()
            .find(|b| b.contains("<m:DeleteItem"))
            .expect("the third deleted again");
        assert!(
            delete.contains(r#"SendMeetingCancellations="SendToNone""#),
            "{delete}"
        );
    }

    /// Decision 253 under a new pattern (round 6, P1): Mondays become Mondays
    /// and Wednesdays, four times. A deleted Monday the new pattern still has
    /// is deleted again at its own instant; one it no longer reaches — past the
    /// new end — brought nothing back and is not named; and one whose place
    /// cannot be read is named, as nothing proves it stayed away.
    #[tokio::test]
    async fn a_new_pattern_deletes_again_only_what_it_still_has() {
        // After the update: Mondays and Wednesdays, four times from the 2nd —
        // the 2nd, 4th, 9th and 11th.
        let after = STORED_WEEKLY_W_EUROPE
            .replace(
                "<t:DaysOfWeek>Monday</t:DaysOfWeek>",
                "<t:DaysOfWeek>Monday Wednesday</t:DaysOfWeek>",
            )
            .replace("ChangeKey=\"CK\"", "ChangeKey=\"CK3\"");
        let starts = ["2026-11-02", "2026-11-04", "2026-11-09", "2026-11-11"];
        // (deleted day, whether the probe of its index answers, expected
        // re-deletes, expected named)
        let cases: [(&str, bool, Vec<Option<u32>>, Vec<&str>); 3] = [
            ("2026-11-09T09:00:00Z", true, vec![Some(3)], vec![]),
            ("2026-11-16T09:00:00Z", true, vec![], vec![]),
            (
                "2026-11-09T09:00:00Z",
                false,
                vec![],
                vec!["2026-11-09T09:00:00Z"],
            ),
        ];
        for (gone, answers, deletes_expected, named) in cases {
            let stored = stored_with_occurrences(false, true).replace(
                "<t:Start>2026-11-16T09:00:00Z</t:Start>",
                &format!("<t:Start>{gone}</t:Start>"),
            );
            let mut server = Server::new_async().await;
            let (stored_answer, after_answer) = (stored.clone(), after.clone());
            let requests = serve_routed(&mut server, move |body, was_updated| {
                if body.contains("<m:UpdateItem") {
                    updated("CK2")
                } else if body.contains("<m:DeleteItem") {
                    deleted_answer()
                } else if let Some(index) = instance_index(body) {
                    match starts.get(index as usize - 1) {
                        // The probe of the 9th's place fails to read.
                        Some(&"2026-11-09") if !answers => "not a SOAP answer".into(),
                        Some(day) => occurrence(&format!("{day}T09:00:00Z")),
                        // Past the end of the series.
                        None => envelope(
                            r#"<m:GetItemResponse><m:ResponseMessages>
    <m:GetItemResponseMessage ResponseClass="Error">
      <m:ResponseCode>ErrorCalendarOccurrenceIndexIsOutOfRecurrenceRange</m:ResponseCode>
    </m:GetItemResponseMessage>
  </m:ResponseMessages></m:GetItemResponse>"#,
                        ),
                    }
                } else if was_updated {
                    after_answer.clone()
                } else {
                    stored_answer.clone()
                }
            })
            .await;
            let adapter = EwsAdapter::new(server.url(), alice());
            let edit = opened_and_edited(&stored, |e| {
                e.recurrence.as_mut().unwrap().rrule = "FREQ=WEEKLY;BYDAY=MO,WE;COUNT=4".into();
            });
            let saved = adapter.update_event(edit).await.expect("update");
            let named: Vec<DateTime<Utc>> = named.iter().map(|s| s.parse().unwrap()).collect();
            assert_eq!(saved.deletions_not_restored, named, "{gone}, {answers}");
            let requests = requests.lock().unwrap();
            let deletes: Vec<Option<u32>> = requests
                .iter()
                .filter(|b| b.contains("<m:DeleteItem"))
                .map(|b| instance_index(b))
                .collect();
            assert_eq!(deletes, deletes_expected, "{gone}, {answers}");
        }
    }

    /// An occurrence a GetItem on its `OccurrenceItemId` does not return, with
    /// Exchange's reason.
    fn no_occurrence(code: &str) -> String {
        envelope(&format!(
            r#"<m:GetItemResponse><m:ResponseMessages>
    <m:GetItemResponseMessage ResponseClass="Error">
      <m:ResponseCode>{code}</m:ResponseCode>
    </m:GetItemResponseMessage>
  </m:ResponseMessages></m:GetItemResponse>"#
        ))
    }

    /// `stored` with `days` deleted.
    fn with_deleted(stored: &str, days: &[&str]) -> String {
        let deleted: String = days
            .iter()
            .map(|day| {
                format!("<t:DeletedOccurrence><t:Start>{day}</t:Start></t:DeletedOccurrence>")
            })
            .collect();
        stored.replace(
            "</t:Recurrence>",
            &format!("</t:Recurrence><t:DeletedOccurrences>{deleted}</t:DeletedOccurrences>"),
        )
    }

    /// The InstanceIndexes a run deleted, as its requests say.
    fn deleted_indexes(requests: &StdMutex<Vec<String>>) -> Vec<Option<u32>> {
        requests
            .lock()
            .unwrap()
            .iter()
            .filter(|b| b.contains("<m:DeleteItem"))
            .map(|b| instance_index(b))
            .collect()
    }

    /// Decision 253, where an occurrence does not stand exactly where it is
    /// expected. The series of four Mondays moved two hours later: where
    /// Exchange answers an occurrence at another time — here an hour off — it
    /// came back unconfirmed and is named, also next to one just deleted
    /// again, and as the last of the series. Where Exchange kept the deletion
    /// at the index the rule gives, nothing came back. (One a gap of the clock
    /// pushed stands at the expected, pushed place and is deleted again:
    /// `a_move_into_the_gap_of_a_clock_change_deletes_again`.)
    #[tokio::test]
    async fn a_deleted_occurrence_is_named_unless_the_series_shows_it_stayed_away() {
        let after = STORED_WEEKLY_W_EUROPE
            .replace("2026-11-02T09:00:00Z", "2026-11-02T11:00:00Z")
            .replace("2026-11-02T10:00:00Z", "2026-11-02T12:00:00Z")
            .replace("ChangeKey=\"CK\"", "ChangeKey=\"CK3\"");
        // (deleted, the index whose deletion Exchange kept, the index Exchange
        // answers an hour off, expected re-deletes, expected named)
        let cases: [(
            Vec<&str>,
            Option<u32>,
            Option<u32>,
            Vec<Option<u32>>,
            Vec<&str>,
        ); 3] = [
            (
                vec!["2026-11-16T09:00:00Z", "2026-11-23T09:00:00Z"],
                None,
                Some(4),
                vec![Some(3)],
                vec!["2026-11-23T11:00:00Z"],
            ),
            (
                vec!["2026-11-23T09:00:00Z"],
                None,
                Some(4),
                vec![],
                vec!["2026-11-23T11:00:00Z"],
            ),
            (vec!["2026-11-16T09:00:00Z"], Some(3), None, vec![], vec![]),
        ];
        for (deleted, kept, off, deletes_expected, named) in cases {
            let stored = with_deleted(STORED_WEEKLY_W_EUROPE, &deleted);
            let mut server = Server::new_async().await;
            let (stored_answer, after_answer) = (stored.clone(), after.clone());
            let deleted_again = Arc::new(StdMutex::new(Vec::<u32>::new()));
            let requests = serve_routed(&mut server, move |body, was_updated| {
                if body.contains("<m:UpdateItem") {
                    updated("CK2")
                } else if body.contains("<m:DeleteItem") {
                    deleted_again.lock().unwrap().extend(instance_index(body));
                    deleted_answer()
                } else if let Some(index) = instance_index(body) {
                    let day = 2 + 7 * (index - 1);
                    if index > 4 {
                        no_occurrence("ErrorCalendarOccurrenceIndexIsOutOfRecurrenceRange")
                    } else if kept == Some(index) || deleted_again.lock().unwrap().contains(&index)
                    {
                        no_occurrence("ErrorCalendarOccurrenceIsDeletedFromRecurrence")
                    } else if off == Some(index) {
                        occurrence(&format!("2026-11-{day:02}T12:00:00Z"))
                    } else {
                        occurrence(&format!("2026-11-{day:02}T11:00:00Z"))
                    }
                } else if was_updated {
                    after_answer.clone()
                } else {
                    stored_answer.clone()
                }
            })
            .await;
            let adapter = EwsAdapter::new(server.url(), alice());
            let edit = opened_and_edited(&stored, |e| {
                e.start += chrono::Duration::hours(2);
                e.end += chrono::Duration::hours(2);
            });
            let saved = adapter.update_event(edit).await.expect("update");
            let named: Vec<DateTime<Utc>> = named.iter().map(|s| s.parse().unwrap()).collect();
            assert_eq!(saved.deletions_not_restored, named, "{deleted:?}");
            assert_eq!(deleted_indexes(&requests), deletes_expected, "{deleted:?}");
        }
    }

    /// Decision 253 under a new pattern that leaves out the start's own
    /// weekday: Mondays become Wednesdays with the deleted Monday the 2nd as
    /// the first start. The new series has no occurrence that day, whether
    /// Exchange keeps the master's start or moves it to the first Wednesday,
    /// so nothing came back and nothing is named.
    #[tokio::test]
    async fn a_new_pattern_without_the_deleted_day_brings_nothing_back() {
        let stored = with_deleted(STORED_WEEKLY_W_EUROPE, &["2026-11-02T09:00:00Z"]);
        let wednesdays = STORED_WEEKLY_W_EUROPE
            .replace(
                "<t:DaysOfWeek>Monday</t:DaysOfWeek>",
                "<t:DaysOfWeek>Wednesday</t:DaysOfWeek>",
            )
            .replace("ChangeKey=\"CK\"", "ChangeKey=\"CK3\"");
        let moved = wednesdays
            .replace("2026-11-02T09:00:00Z", "2026-11-04T09:00:00Z")
            .replace("2026-11-02T10:00:00Z", "2026-11-04T10:00:00Z");
        for after in [wednesdays, moved] {
            let mut server = Server::new_async().await;
            let (stored_answer, after_answer) = (stored.clone(), after.clone());
            let requests = serve_routed(&mut server, move |body, was_updated| {
                if body.contains("<m:UpdateItem") {
                    updated("CK2")
                } else if body.contains("<m:DeleteItem") {
                    deleted_answer()
                } else if let Some(index) = instance_index(body) {
                    if index > 4 {
                        no_occurrence("ErrorCalendarOccurrenceIndexIsOutOfRecurrenceRange")
                    } else {
                        // The 4th, 11th, 18th and 25th.
                        occurrence(&format!("2026-11-{:02}T09:00:00Z", 4 + 7 * (index - 1)))
                    }
                } else if was_updated {
                    after_answer.clone()
                } else {
                    stored_answer.clone()
                }
            })
            .await;
            let adapter = EwsAdapter::new(server.url(), alice());
            let edit = opened_and_edited(&stored, |e| {
                e.recurrence.as_mut().unwrap().rrule = "FREQ=WEEKLY;BYDAY=WE;COUNT=4".into();
            });
            let saved = adapter.update_event(edit).await.expect("update");
            assert!(
                saved.deletions_not_restored.is_empty(),
                "{:?}",
                saved.deletions_not_restored
            );
            assert!(deleted_indexes(&requests).is_empty());
        }
    }

    /// An index the restore has just deleted again still says where its
    /// occurrence stood. Mondays and Sundays become Mondays only, with Monday
    /// the 9th and Sunday the 15th deleted: the 9th is deleted again at index
    /// 2, and the 15th, which the new pattern does not have, lies between it
    /// and Monday the 16th — nothing came back.
    #[tokio::test]
    async fn an_index_deleted_again_still_says_where_it_stood() {
        let mondays_and_sundays = STORED_WEEKLY_W_EUROPE
            .replace(
                "<t:DaysOfWeek>Monday</t:DaysOfWeek>",
                "<t:DaysOfWeek>Monday Sunday</t:DaysOfWeek>",
            )
            .replace(
                "<t:NumberOfOccurrences>4</t:NumberOfOccurrences>",
                "<t:NumberOfOccurrences>8</t:NumberOfOccurrences>",
            );
        let stored = with_deleted(
            &mondays_and_sundays,
            &["2026-11-09T09:00:00Z", "2026-11-15T09:00:00Z"],
        );
        let after = STORED_WEEKLY_W_EUROPE.replace("ChangeKey=\"CK\"", "ChangeKey=\"CK3\"");
        let mut server = Server::new_async().await;
        let (stored_answer, after_answer) = (stored.clone(), after.clone());
        let deleted_again = Arc::new(StdMutex::new(Vec::<u32>::new()));
        let requests = serve_routed(&mut server, move |body, was_updated| {
            if body.contains("<m:UpdateItem") {
                updated("CK2")
            } else if body.contains("<m:DeleteItem") {
                deleted_again.lock().unwrap().extend(instance_index(body));
                deleted_answer()
            } else if let Some(index) = instance_index(body) {
                if index > 4 {
                    no_occurrence("ErrorCalendarOccurrenceIndexIsOutOfRecurrenceRange")
                } else if deleted_again.lock().unwrap().contains(&index) {
                    no_occurrence("ErrorCalendarOccurrenceIsDeletedFromRecurrence")
                } else {
                    occurrence(&format!("2026-11-{:02}T09:00:00Z", 2 + 7 * (index - 1)))
                }
            } else if was_updated {
                after_answer.clone()
            } else {
                stored_answer.clone()
            }
        })
        .await;
        let adapter = EwsAdapter::new(server.url(), alice());
        let edit = opened_and_edited(&stored, |e| {
            e.recurrence.as_mut().unwrap().rrule = "FREQ=WEEKLY;BYDAY=MO;COUNT=4".into();
        });
        let saved = adapter.update_event(edit).await.expect("update");
        assert!(
            saved.deletions_not_restored.is_empty(),
            "{:?}",
            saved.deletions_not_restored
        );
        assert_eq!(deleted_indexes(&requests), [Some(2)]);
    }

    /// Where the series cannot be read again after the update, every deleted
    /// occurrence is named where the update moved it, on the kind it gave the
    /// series: an all-day series given 14:00 names the instant on Monday the
    /// 16th, not the day after; a series at 9:00 in New York made all-day
    /// names the 16th as the device's day, not an instant early that morning.
    #[tokio::test]
    async fn where_the_series_cannot_be_read_again_its_deleted_days_follow_the_new_kind() {
        use chrono::TimeZone as _;
        let all_day = with_deleted(
            &STORED_WEEKLY_W_EUROPE
                .replace("2026-11-02T09:00:00Z", "2026-11-01T23:00:00Z")
                .replace("2026-11-02T10:00:00Z", "2026-11-02T23:00:00Z")
                .replace(
                    "<t:IsAllDayEvent>false</t:IsAllDayEvent>",
                    "<t:IsAllDayEvent>true</t:IsAllDayEvent>",
                ),
            &["2026-11-15T23:00:00Z"],
        );
        let new_york = with_deleted(
            &STORED_WEEKLY_W_EUROPE
                .replace("W. Europe Standard Time", "Eastern Standard Time")
                .replace("2026-11-02T09:00:00Z", "2026-11-02T14:00:00Z")
                .replace("2026-11-02T10:00:00Z", "2026-11-02T15:00:00Z")
                .replace("2026-11-02+01:00", "2026-11-02-05:00"),
            &["2026-11-16T14:00:00Z"],
        );
        let local_midnight = |day: u32| {
            chrono::Local
                .with_ymd_and_hms(2026, 11, day, 0, 0, 0)
                .single()
                .unwrap()
                .with_timezone(&Utc)
        };
        let timed = |e: &mut Event| {
            e.all_day = false;
            e.start = "2026-11-02T13:00:00Z".parse().unwrap();
            e.end = "2026-11-02T14:00:00Z".parse().unwrap();
        };
        let whole_day = |e: &mut Event| {
            e.all_day = true;
            e.start = local_midnight(2);
            e.end = local_midnight(3);
        };
        let cases: [(&str, &dyn Fn(&mut Event), DateTime<Utc>); 2] = [
            (&all_day, &timed, "2026-11-16T13:00:00Z".parse().unwrap()),
            (&new_york, &whole_day, local_midnight(16)),
        ];
        for (stored, change, named) in cases {
            let mut server = Server::new_async().await;
            let stored_answer = stored.to_string();
            let requests = serve_routed(&mut server, move |body, was_updated| {
                if body.contains("<m:UpdateItem") {
                    updated("CK2")
                } else if was_updated {
                    "not a SOAP answer".into()
                } else {
                    stored_answer.clone()
                }
            })
            .await;
            let adapter = EwsAdapter::new(server.url(), alice());
            let saved = adapter
                .update_event(opened_and_edited(stored, change))
                .await
                .expect("update");
            assert_eq!(saved.deletions_not_restored, [named]);
            assert!(deleted_indexes(&requests).is_empty());
        }
    }

    /// A deleted occurrence that cannot be deleted again is named where it
    /// stands, on the series' clock. Mondays at 23:30 in Berlin, six times
    /// from 19 October (summer time), with the 9 November deleted, moved a
    /// week later — across the end of summer time, so the first start moves
    /// seven days and an hour in UTC but seven days on the wall. The deleted
    /// one now stands on Monday 16 November at 23:30, 22:30Z; an hour later
    /// would be Tuesday. Named there when its delete fails, and when the
    /// series cannot be read again.
    #[tokio::test]
    async fn an_occurrence_that_stays_back_is_named_on_the_series_clock() {
        let stored = with_deleted(
            &STORED_WEEKLY_W_EUROPE
                .replace("2026-11-02T09:00:00Z", "2026-10-19T21:30:00Z")
                .replace("2026-11-02T10:00:00Z", "2026-10-19T22:30:00Z")
                .replace("2026-11-02+01:00", "2026-10-19+02:00")
                .replace(
                    "<t:NumberOfOccurrences>4</t:NumberOfOccurrences>",
                    "<t:NumberOfOccurrences>6</t:NumberOfOccurrences>",
                ),
            &["2026-11-09T22:30:00Z"],
        );
        let after = stored
            .replace("2026-10-19T21:30:00Z", "2026-10-26T22:30:00Z")
            .replace("2026-10-19T22:30:00Z", "2026-10-26T23:30:00Z")
            .replace("2026-10-19+02:00", "2026-10-26+01:00")
            .replace("ChangeKey=\"CK\"", "ChangeKey=\"CK3\"");
        let refused_delete = envelope(
            r#"<m:DeleteItemResponse><m:ResponseMessages>
    <m:DeleteItemResponseMessage ResponseClass="Error">
      <m:MessageText>Access is denied.</m:MessageText>
      <m:ResponseCode>ErrorAccessDenied</m:ResponseCode>
    </m:DeleteItemResponseMessage>
  </m:ResponseMessages></m:DeleteItemResponse>"#,
        );
        for series_reads_again in [true, false] {
            let mut server = Server::new_async().await;
            let (stored_answer, after_answer, refused) =
                (stored.clone(), after.clone(), refused_delete.clone());
            serve_routed(&mut server, move |body, was_updated| {
                if body.contains("<m:UpdateItem") {
                    updated("CK2")
                } else if body.contains("<m:DeleteItem") {
                    refused.clone()
                } else if let Some(index) = instance_index(body) {
                    if index > 6 {
                        no_occurrence("ErrorCalendarOccurrenceIndexIsOutOfRecurrenceRange")
                    } else {
                        // Mondays at 23:30 Berlin from 26 October: 22:30Z.
                        let start = "2026-10-26T22:30:00Z".parse::<DateTime<Utc>>().unwrap()
                            + chrono::Duration::weeks(i64::from(index) - 1);
                        occurrence(&start.format("%Y-%m-%dT%H:%M:%SZ").to_string())
                    }
                } else if was_updated && !series_reads_again {
                    "not a SOAP answer".into()
                } else if was_updated {
                    after_answer.clone()
                } else {
                    stored_answer.clone()
                }
            })
            .await;
            let adapter = EwsAdapter::new(server.url(), alice());
            let edit = opened_and_edited(&stored, |e| {
                e.start += chrono::Duration::days(7) + chrono::Duration::hours(1);
                e.end += chrono::Duration::days(7) + chrono::Duration::hours(1);
            });
            let saved = adapter.update_event(edit).await.expect("update");
            let named: DateTime<Utc> = "2026-11-16T22:30:00Z".parse().unwrap();
            assert_eq!(
                saved.deletions_not_restored,
                [named],
                "series reads again: {series_reads_again}"
            );
        }
    }

    /// A move into the gap of a change of the clock. A daily Berlin series,
    /// ten times from Monday 22 March 2027, with Sunday 28 March deleted — the
    /// day summer time begins, when 02:00 to 03:00 does not exist — moved an
    /// hour later. At 01:30 it lands on 02:30, which Exchange pushes to 03:30
    /// summer time; at 02:30 (its 28 March already pushed to 03:30) it lands on
    /// 03:30. Either way the occurrence that came back stands where it is
    /// expected and is deleted again.
    #[tokio::test]
    async fn a_move_into_the_gap_of_a_clock_change_deletes_again() {
        use chrono::TimeZone as _;
        // The instant of `local` on day `index` (1 = 22 March) in Berlin, as
        // Exchange places it: a skipped wall time an hour later.
        fn on_day(index: u32, local: &str) -> DateTime<Utc> {
            let berlin = crate::test_zone("Europe/Berlin");
            let day = chrono::NaiveDate::from_ymd_opt(2027, 3, 22).unwrap()
                + chrono::Duration::days(i64::from(index) - 1);
            let naive = day.and_time(chrono::NaiveTime::parse_from_str(local, "%H:%M").unwrap());
            berlin
                .from_local_datetime(&naive)
                .earliest()
                .or_else(|| {
                    berlin
                        .from_local_datetime(&(naive + chrono::Duration::hours(1)))
                        .earliest()
                })
                .unwrap()
                .with_timezone(&Utc)
        }
        let iso = |at: DateTime<Utc>| at.format("%Y-%m-%dT%H:%M:%SZ").to_string();
        for (before, after) in [("01:30", "02:30"), ("02:30", "03:30")] {
            let first = on_day(1, before);
            let daily = STORED_WEEKLY_W_EUROPE
                .replace("WeeklyRecurrence", "DailyRecurrence")
                .replace("<t:DaysOfWeek>Monday</t:DaysOfWeek>", "")
                .replace("<t:FirstDayOfWeek>Monday</t:FirstDayOfWeek>", "")
                .replace("2026-11-02+01:00", "2027-03-22+01:00")
                .replace(
                    "<t:NumberOfOccurrences>4</t:NumberOfOccurrences>",
                    "<t:NumberOfOccurrences>10</t:NumberOfOccurrences>",
                )
                .replace("2026-11-02T09:00:00Z", &iso(first))
                .replace(
                    "2026-11-02T10:00:00Z",
                    &iso(first + chrono::Duration::hours(1)),
                );
            let stored = with_deleted(&daily, &[&iso(on_day(7, before))]);
            let moved_first = on_day(1, after);
            let after_answer = daily
                .replace(
                    &iso(first + chrono::Duration::hours(1)),
                    &iso(moved_first + chrono::Duration::hours(1)),
                )
                .replace(&iso(first), &iso(moved_first))
                .replace("ChangeKey=\"CK\"", "ChangeKey=\"CK3\"");
            let mut server = Server::new_async().await;
            let stored_answer = stored.clone();
            let deleted_again = Arc::new(StdMutex::new(Vec::<u32>::new()));
            let after_local = after.to_string();
            let requests = serve_routed(&mut server, move |body, was_updated| {
                if body.contains("<m:UpdateItem") {
                    updated("CK2")
                } else if body.contains("<m:DeleteItem") {
                    deleted_again.lock().unwrap().extend(instance_index(body));
                    deleted_answer()
                } else if let Some(index) = instance_index(body) {
                    if index > 10 {
                        no_occurrence("ErrorCalendarOccurrenceIndexIsOutOfRecurrenceRange")
                    } else if deleted_again.lock().unwrap().contains(&index) {
                        no_occurrence("ErrorCalendarOccurrenceIsDeletedFromRecurrence")
                    } else {
                        let at = on_day(index, &after_local);
                        occurrence(&at.format("%Y-%m-%dT%H:%M:%SZ").to_string())
                    }
                } else if was_updated {
                    after_answer.clone()
                } else {
                    stored_answer.clone()
                }
            })
            .await;
            let adapter = EwsAdapter::new(server.url(), alice());
            let edit = opened_and_edited(&stored, |e| {
                e.start = moved_first;
                e.end = moved_first + chrono::Duration::hours(1);
            });
            let saved = adapter.update_event(edit).await.expect("update");
            assert!(
                saved.deletions_not_restored.is_empty(),
                "{before}: {:?}",
                saved.deletions_not_restored
            );
            assert_eq!(deleted_indexes(&requests), [Some(7)], "{before}");
        }
    }

    /// Decision 248 through the adapter: a series whose copy cannot be read is
    /// not written blind — what it holds, and so what a rewrite drops, is
    /// unknown. Nothing is sent, and the refusal says so.
    #[tokio::test]
    async fn a_series_is_not_written_without_its_copy() {
        let edit = opened_and_edited(&stored_with_occurrences(false, false), |e| {
            e.title = "Renamed".into();
        });
        let mut server = Server::new_async().await;
        // The server answers without the item.
        let requests = serve_stored(&mut server, CREATED.to_string()).await;
        let adapter = EwsAdapter::new(server.url(), alice());
        let err = adapter.update_event(edit).await.unwrap_err();
        assert_eq!(
            forbidden(&err).map(|(refusal, _)| refusal),
            Some(cal_core::WriteRefusal::CopyUnreadable)
        );
        assert!(
            !requests
                .lock()
                .unwrap()
                .iter()
                .any(|b| b.contains("UpdateItem")),
            "nothing is sent"
        );
    }

    /// Decision 233 through the adapter: a start and an end stored in
    /// different zones each move on their own zone's midnight. Greenwich for
    /// the start, W. Europe for the end: the shape Exchange gave R3-2's series.
    #[tokio::test]
    async fn each_all_day_boundary_moves_on_its_own_stored_zone() {
        let mut server = Server::new_async().await;
        let requests = serve_stored(
            &mut server,
            stored_single(
                r#"<t:StartTimeZone Id="Greenwich Standard Time"/>
        <t:EndTimeZone Id="W. Europe Standard Time"/>"#,
            ),
        )
        .await;
        let adapter = EwsAdapter::new(server.url(), alice());
        adapter
            .update_event(moved_to_tuesday())
            .await
            .expect("update");
        let requests = requests.lock().unwrap();
        let update = requests
            .iter()
            .find(|b| b.contains("UpdateItem"))
            .expect("an UpdateItem");
        assert!(
            update.contains("<t:Start>2026-10-13T00:00:00Z</t:Start>")
                && update.contains("<t:End>2026-10-13T22:00:00Z</t:End>"),
            "{update}"
        );
    }

    /// Decision 237 through the adapter: a custom zone Exchange names by id
    /// alone has no clock; the day is refused by name, carried as Forbidden
    /// so the phone keeps the sentence, and nothing is sent.
    #[tokio::test]
    async fn an_all_day_day_in_an_unreadable_zone_is_refused_and_nothing_is_sent() {
        let mut server = Server::new_async().await;
        let requests = serve_stored(
            &mut server,
            stored_single(r#"<t:StartTimeZone Id="Customized Time Zone" Name=""/>"#),
        )
        .await;
        let adapter = EwsAdapter::new(server.url(), alice());
        let err = adapter.update_event(moved_to_tuesday()).await.unwrap_err();
        assert_eq!(
            forbidden(&err),
            Some((cal_core::WriteRefusal::DayZoneUnreadable, "no-zone"))
        );
        assert!(
            !requests
                .lock()
                .unwrap()
                .iter()
                .any(|b| b.contains("UpdateItem")),
            "nothing is sent"
        );
    }

    /// Without the copy no stored zone is known, and an all-day day is not
    /// written blind. Nothing is sent, and the error says so as a refusal
    /// (`copy-unreadable`), carried as Forbidden: a split then knows nothing
    /// landed (decision 144). Its detail is what kept the copy away.
    #[tokio::test]
    async fn an_all_day_day_is_not_written_without_the_copy() {
        // The server answers without the item.
        let mut server = Server::new_async().await;
        let requests = serve_stored(&mut server, CREATED.to_string()).await;
        let adapter = EwsAdapter::new(server.url(), alice());
        let err = adapter.update_event(moved_to_tuesday()).await.unwrap_err();
        assert_eq!(
            forbidden(&err),
            Some((
                cal_core::WriteRefusal::CopyUnreadable,
                "the server answered without the item"
            ))
        );
        assert!(
            !requests
                .lock()
                .unwrap()
                .iter()
                .any(|b| b.contains("UpdateItem")),
            "nothing is sent"
        );

        // The read itself fails: the server is down.
        let mut server = Server::new_async().await;
        let failed = Arc::new(StdMutex::new(Vec::<String>::new()));
        let seen = Arc::clone(&failed);
        server
            .mock("POST", "/")
            .with_status(503)
            .with_body_from_request(move |request| {
                seen.lock()
                    .unwrap()
                    .push(request.utf8_lossy_body().unwrap().into_owned());
                b"Service Unavailable".to_vec()
            })
            .create_async()
            .await;
        let adapter = EwsAdapter::new(server.url(), alice());
        let err = adapter.update_event(moved_to_tuesday()).await.unwrap_err();
        let (refusal, why) = forbidden(&err).expect("a refusal");
        assert_eq!(refusal, cal_core::WriteRefusal::CopyUnreadable);
        assert!(why.contains("503"), "the read's own error: {why}");
        assert!(
            !failed
                .lock()
                .unwrap()
                .iter()
                .any(|b| b.contains("UpdateItem")),
            "nothing is sent"
        );
    }

    /// A 429 that names how long to wait carries it behind the busy word
    /// (DESIGN-write-operations.md §9.4.5a), as an HTTP date too.
    #[tokio::test]
    async fn a_busy_answer_names_its_retry_after() {
        let later = (Utc::now() + chrono::Duration::seconds(600))
            .format("%a, %d %b %Y %H:%M:%S GMT")
            .to_string();
        for (header, low, high) in [("120", 120, 120), (later.as_str(), 595, 601)] {
            let mut server = Server::new_async().await;
            server
                .mock("POST", "/")
                .with_status(429)
                .with_header("retry-after", header)
                .with_body("Too Many Requests")
                .create_async()
                .await;
            let adapter = EwsAdapter::new(server.url(), alice());
            let err = adapter.update_event(moved_to_tuesday()).await.unwrap_err();
            assert!(err.is_provider_busy(), "{err:?}");
            let wait = err.provider_wait().expect("a wait").as_secs();
            assert!((low..=high).contains(&wait), "{header}: {err:?}");
        }
    }

    /// A copy a busy server would not hand out is said as busy, where a series
    /// head and an all-day day read it (decision 270): trying later helps,
    /// which `copy-unreadable` does not say. Nothing is sent.
    #[tokio::test]
    async fn a_busy_copy_read_is_said_as_busy() {
        let series = opened_and_edited(&stored_with_occurrences(false, false), |e| {
            e.title = "Renamed".into();
        });
        for edit in [moved_to_tuesday(), series] {
            let mut server = Server::new_async().await;
            let seen = Arc::new(StdMutex::new(Vec::<String>::new()));
            let log = Arc::clone(&seen);
            server
                .mock("POST", "/")
                .with_status(429)
                .with_body_from_request(move |request| {
                    log.lock()
                        .unwrap()
                        .push(request.utf8_lossy_body().unwrap().into_owned());
                    b"Too Many Requests".to_vec()
                })
                .create_async()
                .await;
            let adapter = EwsAdapter::new(server.url(), alice());
            let err = adapter.update_event(edit).await.unwrap_err();
            assert_eq!(err.message(), "provider-busy: http-429", "{err:?}");
            assert!(
                !seen
                    .lock()
                    .unwrap()
                    .iter()
                    .any(|b| b.contains("UpdateItem")),
                "nothing is sent"
            );
        }
    }

    /// A failed sign-in or an item that is gone keeps its own error when the
    /// copy cannot be read: "try again" would not help. Both count as nothing
    /// written, and nothing is sent.
    #[tokio::test]
    async fn a_failed_sign_in_or_a_gone_item_keeps_its_error_without_the_copy() {
        // The item was deleted in Outlook.
        let gone = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages">
  <s:Body><m:GetItemResponse><m:ResponseMessages>
    <m:GetItemResponseMessage ResponseClass="Error">
      <m:MessageText>The specified object was not found in the store.</m:MessageText>
      <m:ResponseCode>ErrorItemNotFound</m:ResponseCode>
    </m:GetItemResponseMessage>
  </m:ResponseMessages></m:GetItemResponse></s:Body>
</s:Envelope>"#;
        let mut server = Server::new_async().await;
        let requests = serve_stored(&mut server, gone.to_string()).await;
        let adapter = EwsAdapter::new(server.url(), alice());
        let err = adapter.update_event(moved_to_tuesday()).await.unwrap_err();
        assert!(matches!(err, CoreError::NotFound(_)), "{err:?}");
        assert!(
            !requests
                .lock()
                .unwrap()
                .iter()
                .any(|b| b.contains("UpdateItem")),
            "nothing is sent"
        );

        // The password changed.
        let mut server = Server::new_async().await;
        let failed = Arc::new(StdMutex::new(Vec::<String>::new()));
        let seen = Arc::clone(&failed);
        server
            .mock("POST", "/")
            .with_status(401)
            .with_body_from_request(move |request| {
                seen.lock()
                    .unwrap()
                    .push(request.utf8_lossy_body().unwrap().into_owned());
                b"Unauthorized".to_vec()
            })
            .create_async()
            .await;
        let adapter = EwsAdapter::new(server.url(), alice());
        let err = adapter.update_event(moved_to_tuesday()).await.unwrap_err();
        assert!(matches!(err, CoreError::Authentication(_)), "{err:?}");
        assert!(
            !failed
                .lock()
                .unwrap()
                .iter()
                .any(|b| b.contains("UpdateItem")),
            "nothing is sent"
        );
    }
}

#[cfg(test)]
mod sign_in_or_gone_tests {
    use super::*;

    /// `names_sign_in_or_gone` and `to_core_error` read the same codes: the
    /// one says which errors stay themselves, the other what they become.
    #[test]
    fn names_sign_in_or_gone_agrees_with_to_core_error() {
        let soap = |code: &str| EwsError::Soap {
            code: code.into(),
            message: "no".into(),
            back_off: None,
        };
        let http = |status: u16| EwsError::Http {
            status,
            message: "no".into(),
        };
        let mut errors: Vec<EwsError> = SIGN_IN_SOAP_CODES
            .iter()
            .chain(GONE_SOAP_CODES)
            .chain(&["ErrorServerBusy", "ErrorInternalServerError"])
            .map(|code| soap(code))
            .collect();
        errors.extend([400, 401, 403, 404, 409, 429, 500, 503].map(http));
        errors.extend([
            EwsError::Busy { wait: None },
            EwsError::Network("reset".into()),
            EwsError::Protocol("bad".into()),
            EwsError::Config("bad".into()),
            EwsError::DiscoveryFailed("x".into()),
        ]);
        for err in errors {
            let label = format!("{err:?}");
            let named = names_sign_in_or_gone(&err);
            // The address itself is no item that is gone.
            let address = matches!(err, EwsError::Http { status: 404, .. });
            let core = to_core_error(err);
            let says = match address {
                true => core.class() == cal_core::ErrorClass::Unreached,
                false => matches!(core, CoreError::Authentication(_) | CoreError::NotFound(_)),
            };
            assert_eq!(named, says, "{label} -> {core:?}");
        }
    }
}
