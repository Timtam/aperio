//! CalDAV calendar + task adapter (DESIGN.md §6.2).
//!
//! One `CaldavAdapter`, constructed from `Credentials`, holds a shared
//! `reqwest::Client` and the URLs [`CaldavAdapter::discover`] finds (server
//! discovery + auth, down to the calendar-home and address-book-home
//! collections). It implements the `cal-core` `CalendarFeature`,
//! `TasksFeature` (VTODO) and `ContactsFeature` (CardDAV) surface.

mod auth;
pub mod calendars;
pub mod config;
pub mod contacts;
mod created;
pub mod ctag;
pub mod discovery;
pub mod error;
pub mod events;
pub mod freebusy;
mod http;
// The iCalendar mapping is shared with the iCal feeds and Exchange
// (`ical-mapping`); its modules keep their old paths here.
use ical_mapping::ical_raw;
use ical_mapping::zone_definitions;
pub use ical_mapping::{identity, mapping};
mod scheduling;

use identity::OwnIdentity;
use scheduling::WriteCtx;
pub mod sync;
pub mod tasks;
pub mod vcard;
mod xml;

use std::sync::Mutex;
use std::time::Duration;

use async_trait::async_trait;
use cal_core::{
    AttendeeStatus, Calendar, CalendarFeature, ChangeSet, Contact, ContactList, ContactsFeature,
    DateRange, Error as CoreError, Event, FreeBusy, ItemRef, MovedEvent, NewContact, NewEvent,
    NewTask, Result as CoreResult, Task, TaskList, TasksFeature,
};
use reqwest::Client;
use url::Url;

pub use config::{AuthKind, CaldavAccountConfig, Credentials};
pub use discovery::Discovery;
pub use error::{CaldavError, CaldavResult};

/// Cached listing result with the timestamp it was fetched at.
/// Returned to the trait impl in cloned form so the lock can be
/// released before any await point.
#[derive(Debug, Clone)]
struct ListingCache<T> {
    items: Vec<T>,
    cached_at: chrono::DateTime<chrono::Utc>,
}

/// One configured CalDAV account. Cheap to clone — the `Client`s
/// are reference-counted by reqwest and the `Mutex`es only protect
/// the lazily-cached discovery + listing results.
pub struct CaldavAdapter {
    credentials: Credentials,
    /// Used for every "real" CalDAV operation (PROPFIND on
    /// calendar-home, PROPPATCH, REPORT, PUT, DELETE, …). Follows
    /// HTTP redirects up to 5 hops so a server's transparent move
    /// (Nextcloud reverse-proxy reshuffle, iCloud route changes)
    /// doesn't break the user.
    http: Client,
    /// Discovery-only client. The well-known step
    /// (`/.well-known/caldav`) is supposed to land on a 3xx whose
    /// `Location:` header carries the actual DAV root — and
    /// `discovery::resolve_well_known` needs to *see* that
    /// redirect rather than have reqwest swallow it, otherwise it
    /// would chase the 3xx with a GET and most CalDAV servers
    /// answer those with 405 / 501. Kept on a separate Client so
    /// the regular Client can follow redirects safely.
    http_no_redirect: Client,
    /// Filled on first `discover()` call so subsequent reads don't
    /// re-walk the well-known chain. Cleared when the user changes
    /// credentials (currently by constructing a fresh adapter).
    discovery: Mutex<Option<Discovery>>,
    /// Cached calendar listing. PROPFIND on the calendar-home is the
    /// expensive part — typically 500 ms–2 s against iCloud — and a
    /// freshly-mounted sidebar can trigger it three or four times in
    /// a row through the refresh paths.
    calendars_cache: Mutex<Option<ListingCache<Calendar>>>,
    /// Same idea for VTODO collections.
    task_lists_cache: Mutex<Option<ListingCache<TaskList>>>,
    /// And for CardDAV address books. The trait impl bails with an
    /// empty Vec when discovery didn't surface an
    /// `addressbook-home-set` — see `addressbook_home_url`
    /// handling below.
    contact_lists_cache: Mutex<Option<ListingCache<ContactList>>>,
    /// Freshness window for the two listing caches. Default 5 min —
    /// calendars are rarely added/removed/renamed, so this trades a
    /// short staleness window (a calendar created on iCloud's web
    /// UI shows up within 5 min) for snappy renames and account adds
    /// here in Aperio. The `rename_*` paths explicitly invalidate.
    listing_ttl: chrono::Duration,
    /// The device's zone, asked once for every events read
    /// ([`zone_definitions::device_zone`]); a test pins one.
    device_zone: fn() -> Option<&'static str>,
}

impl CaldavAdapter {
    /// Construct an adapter for a single account.
    ///
    /// `connect_timeout` defaults to 10s when `None` — most CalDAV
    /// servers respond within that window and the user should not
    /// be left waiting on a typo'd URL for the full system default.
    pub fn new(credentials: Credentials, connect_timeout: Option<Duration>) -> CaldavResult<Self> {
        let connect = connect_timeout.unwrap_or(Duration::from_secs(10));
        // Both clients drop idle pooled connections after 25 s — well below
        // reqwest's 90 s default. iCloud's CalDAV hosts kill idle keep-alive
        // sockets much earlier than that, and a request riding such a dead
        // socket fails with "error sending request" before any HTTP response
        // (seen as a spurious network error on the first write after the app
        // sat idle). See `http::SendRetrying` for the second line of defense.
        let pool_idle = Duration::from_secs(25);
        // Production client: follow redirects up to 5 hops. CalDAV
        // PROPFIND / PROPPATCH / REPORT / PUT / DELETE on a moved
        // collection should land on the new URL transparently
        // instead of failing the request.
        let http = Client::builder()
            .redirect(reqwest::redirect::Policy::limited(5))
            .connect_timeout(connect)
            .timeout(Duration::from_secs(30))
            .pool_idle_timeout(pool_idle)
            .build()?;
        // Discovery client: never auto-follow. The well-known
        // discovery step needs to see the 301/302 directly to read
        // the `Location:` header — letting reqwest chase it would
        // land us on the final endpoint with a GET, which most
        // CalDAV servers answer with 405 / 501.
        let http_no_redirect = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(connect)
            .timeout(Duration::from_secs(30))
            .pool_idle_timeout(pool_idle)
            .build()?;
        Ok(Self {
            credentials,
            http,
            http_no_redirect,
            discovery: Mutex::new(None),
            calendars_cache: Mutex::new(None),
            task_lists_cache: Mutex::new(None),
            contact_lists_cache: Mutex::new(None),
            listing_ttl: chrono::Duration::minutes(5),
            device_zone: zone_definitions::device_zone,
        })
    }

    /// Override the listing-cache freshness window. Production
    /// callers use the 5-min default; tests inject a zero TTL when
    /// they want to verify the network-fetch path runs every time.
    #[doc(hidden)]
    pub fn with_listing_ttl(mut self, ttl: std::time::Duration) -> Self {
        self.listing_ttl =
            chrono::Duration::from_std(ttl).unwrap_or_else(|_| chrono::Duration::zero());
        self
    }

    /// Drop both listing caches. Called from `rename_*` after a
    /// successful PROPPATCH so the next `list_*` call walks the
    /// network and surfaces the new displayname. Public for the
    /// unlikely future case of "the user knows the server changed
    /// out-of-band" — currently only the rename paths invoke it.
    pub fn invalidate_listing_caches(&self) {
        *self.calendars_cache.lock().expect("poison") = None;
        *self.task_lists_cache.lock().expect("poison") = None;
        *self.contact_lists_cache.lock().expect("poison") = None;
    }

    /// Return the cached calendars if any are within the TTL window.
    /// Pulled out as a helper so the trait impl below stays readable
    /// and the mutex guard is dropped before the await point.
    fn cached_calendars(&self) -> Option<Vec<Calendar>> {
        let guard = self.calendars_cache.lock().expect("poison");
        let entry = guard.as_ref()?;
        let age = chrono::Utc::now().signed_duration_since(entry.cached_at);
        if age >= chrono::Duration::zero() && age < self.listing_ttl {
            Some(entry.items.clone())
        } else {
            None
        }
    }

    fn cached_task_lists(&self) -> Option<Vec<TaskList>> {
        let guard = self.task_lists_cache.lock().expect("poison");
        let entry = guard.as_ref()?;
        let age = chrono::Utc::now().signed_duration_since(entry.cached_at);
        if age >= chrono::Duration::zero() && age < self.listing_ttl {
            Some(entry.items.clone())
        } else {
            None
        }
    }

    fn cached_contact_lists(&self) -> Option<Vec<ContactList>> {
        let guard = self.contact_lists_cache.lock().expect("poison");
        let entry = guard.as_ref()?;
        let age = chrono::Utc::now().signed_duration_since(entry.cached_at);
        if age >= chrono::Duration::zero() && age < self.listing_ttl {
            Some(entry.items.clone())
        } else {
            None
        }
    }

    // ── sync-collection delta helpers (CACHE-9) ────────────────────────

    /// Obtain a fresh tagged delta token for a collection: a `sync:` token
    /// when the server supports RFC 6578 sync-collection, otherwise a
    /// `ctag:` token, otherwise `None`. Collection-agnostic — shared by
    /// the events, tasks and contacts bootstrap paths.
    /// The token a bootstrap mints: the sync-token, else the CTag, else none.
    /// A busy server ends the bootstrap instead (decision 270): a snapshot
    /// stored without its token would be read again in full next time.
    async fn bootstrap_token(&self, url: &Url) -> CoreResult<Option<String>> {
        match sync::read_sync_token(&self.http, url, &self.credentials).await {
            Ok(Some(st)) => Ok(Some(format!("sync:{st}"))),
            Err(err) if busy_detail(&err).is_some() => Err(to_core_error(err)),
            _ => match ctag::read_ctag(&self.http, url, &self.credentials).await {
                Ok(ctag) => Ok(ctag.map(|c| format!("ctag:{c}"))),
                Err(err) if busy_detail(&err).is_some() => Err(to_core_error(err)),
                Err(_) => Ok(None),
            },
        }
    }

    /// Bootstrap the events delta (no prior token).
    ///
    /// Enumerates every resource via a Depth-1 PROPFIND, then batched
    /// multiget fetches the bodies. This is the only approach that holds
    /// up on large iCloud calendars: a windowed `calendar-query` REPORT
    /// makes iCloud scan the whole collection to apply the time-range
    /// filter and times out (>30s); an empty-token `sync-collection`
    /// answers with only a partial set (so most of the calendar would be
    /// missing). The fresh sync-token comes from `bootstrap_token`, so
    /// every subsequent refresh is a fast per-resource delta.
    ///
    /// Servers that don't answer the PROPFIND fall back to the windowed
    /// time-range read + CTag/legacy token (small/legacy CalDAV servers).
    async fn events_bootstrap(
        &self,
        cal_url: &Url,
        range: DateRange,
        device: Option<&str>,
    ) -> CoreResult<ChangeSet<Event>> {
        match sync::list_resource_hrefs(&self.http, cal_url, &self.credentials).await {
            Ok(hrefs) => {
                // Folder-complete: the PROPFIND enumerated EVERY resource,
                // so multiget the whole collection (unbounded range) and
                // mark the set complete. The host then caches an unbounded
                // window and serves any later range from the snapshot
                // instead of forcing a fresh cold sync per view.
                let (changes, skipped) = self
                    .multiget_events_windowed(cal_url, &hrefs, whole_collection_range(), device)
                    .await?;
                // Persist the sync-token ONLY when the snapshot is complete. If the
                // server wouldn't serve some resources, leave the token unset: the
                // next refresh re-bootstraps and retries them. Persisting it here
                // would advance past the gap and hide those events for good (deltas
                // only carry future CHANGES, never the resources we skipped).
                // The skipped hrefs ride along as `unfetched` (an event's native
                // id IS its href), so the host preserves their previously cached
                // rows instead of dropping them with the wholesale replace —
                // otherwise every retry bootstrap with a different skip set
                // jittered the visible event count until one clean pass.
                let new_token = if skipped.is_empty() {
                    self.bootstrap_token(cal_url).await?
                } else {
                    None
                };
                Ok(ChangeSet {
                    changes,
                    deletions: Vec::new(),
                    new_token,
                    full_resync: true,
                    complete: true,
                    unfetched: skipped,
                })
            }
            // A busy server starts no fallback (decision 270): the windowed
            // read would meet the same throttle and store a bounded window.
            Err(err) if busy_detail(&err).is_some() => Err(to_core_error(err)),
            Err(err) => {
                // The server didn't answer the resource-enumeration PROPFIND, so we
                // fall back to a windowed time-range read. The cached window then
                // stays BOUNDED to `range` (complete=false), so dates outside it are
                // a cache miss until a later read in that window refreshes — a prime
                // suspect when events "go missing" navigating far ahead or back.
                tracing::warn!(
                    target: "aperio::caldav",
                    calendar = %cal_url,
                    ?err,
                    range_start = %range.start.to_rfc3339(),
                    range_end = %range.end.to_rfc3339(),
                    "CalDAV PROPFIND enumeration failed; falling back to a windowed \
                     range read (bounded cache window, complete=false)"
                );
                let events = self.read_events(cal_url, range, device).await?;
                let new_token = self.bootstrap_token(cal_url).await?;
                Ok(ChangeSet {
                    changes: events,
                    deletions: Vec::new(),
                    new_token,
                    full_resync: true,
                    complete: false,
                    unfetched: Vec::new(),
                })
            }
        }
    }

    /// `calendar-multiget` the bodies of `hrefs` in bounded batches and
    /// map them into in-window events.
    ///
    /// Batching keeps each REPORT well under the request timeout when the
    /// initial sync enumerates a large calendar's resource set. On a batch
    /// failure we retry the batch ONE resource at a time and skip any that
    /// still fail: iCloud can hang indefinitely serving `calendar-data`
    /// for the odd corrupt resource, and a single unreadable event must
    /// not sink the whole calendar. An error is only surfaced when EVERY
    /// resource failed (a real outage) — so a healthy snapshot, minus the
    /// bad resource, is cached and the sync-token persists.
    async fn multiget_events_windowed(
        &self,
        cal_url: &Url,
        hrefs: &[String],
        range: DateRange,
        device: Option<&str>,
    ) -> CoreResult<(Vec<Event>, Vec<String>)> {
        // 50 resources per REPORT: small enough that even a body-heavy
        // batch lands well inside the 30s client timeout, large enough to
        // keep the round-trip count sane on big calendars.
        const MULTIGET_BATCH: usize = 50;
        let mut changes = Vec::new();
        let mut fetched = 0usize;
        // Hrefs the server wouldn't serve even one-at-a-time. Tracked (not just
        // counted) so the warning can name them, and so the caller can refuse to
        // advance the sync-token past a gap — leaving the resources to a later
        // retry instead of masking their events permanently.
        let mut skipped: Vec<String> = Vec::new();
        let mut last_err: Option<CoreError> = None;
        for batch in hrefs.chunks(MULTIGET_BATCH) {
            match self.multiget_batch(cal_url, batch, range, device).await {
                Ok((mut evs, n)) => {
                    changes.append(&mut evs);
                    fetched += n;
                }
                // A busy server: no resource is at fault, and asking for each
                // on its own would only meet the throttle many times
                // (decision 270). The read fails, and the cache stays.
                Err(e) if e.is_provider_busy() => return Err(e),
                // Batch failed and there's more than one resource in it —
                // isolate the offender by fetching each on its own.
                Err(_) if batch.len() > 1 => {
                    for href in batch {
                        match self
                            .multiget_batch(cal_url, std::slice::from_ref(href), range, device)
                            .await
                        {
                            Ok((mut evs, n)) => {
                                changes.append(&mut evs);
                                fetched += n;
                            }
                            Err(e) if e.is_provider_busy() => return Err(e),
                            Err(e) => {
                                skipped.push(href.clone());
                                last_err = Some(e);
                            }
                        }
                    }
                }
                Err(e) => {
                    skipped.extend(batch.iter().cloned());
                    last_err = Some(e);
                }
            }
        }
        // Nothing came back AND something failed → a real outage, not a
        // single poison resource. Propagate so the caller serves stale and
        // retries, rather than caching an empty snapshot + persisting the
        // token (which would mask the calendar until the token resets).
        if fetched == 0 && !skipped.is_empty() {
            return Err(last_err.expect("a skipped resource implies a recorded error"));
        }
        // Some resources came back but the server wouldn't serve others — their
        // events are NOT in this snapshot. Surface it (the desktop dlopen plugin
        // now forwards its tracing to the host log) and return the hrefs so the
        // caller leaves the sync-token un-advanced (and, on a bootstrap, reports
        // them as `unfetched` for the host's row preservation).
        if !skipped.is_empty() {
            tracing::warn!(
                target: "aperio::caldav",
                calendar = %cal_url,
                skipped = skipped.len(),
                hrefs = ?skipped,
                "CalDAV multiget could not fetch some resources; their events are \
                 omitted from this snapshot. Leaving the sync-token un-advanced so \
                 the next refresh retries them instead of masking them permanently."
            );
        }
        // Per-calendar fetch summary so a "missing events" report can be traced to
        // the layer that dropped them: `enumerated` = resources the PROPFIND listed,
        // `returned` = resources the server actually served, `events` = rows mapped
        // into the snapshot, `skipped` = resources the server refused. A healthy
        // sync has enumerated == returned + skipped; `events` may legitimately be
        // lower (a VTODO resource maps to no event), but events far below `returned`
        // points at the mapper.
        tracing::info!(
            target: "aperio::caldav",
            calendar = %cal_url,
            enumerated = hrefs.len(),
            returned = fetched,
            events = changes.len(),
            skipped = skipped.len(),
            "CalDAV multiget complete",
        );
        Ok((changes, skipped))
    }

    /// One `calendar-multiget` REPORT for `hrefs`. Returns the in-window
    /// events plus the count of resources the server actually returned —
    /// the count lets the caller tell "fetched but filtered out of the
    /// window" apart from "the fetch itself failed".
    async fn multiget_batch(
        &self,
        cal_url: &Url,
        hrefs: &[String],
        range: DateRange,
        device: Option<&str>,
    ) -> CoreResult<(Vec<Event>, usize)> {
        let calendar_id = cal_url.as_str();
        let entries = sync::calendar_multiget(&self.http, cal_url, hrefs, &self.credentials)
            .await
            .map_err(to_core_error)?;
        let fetched = entries.len();
        let own = self.identity_for(&entries).await?;
        let mut out = Vec::new();
        for entry in entries {
            let Some(ical) = entry.calendar_data else {
                continue;
            };
            let Ok(mut evs) = mapping::parse_calendar_data_on(
                &ical,
                calendar_id,
                Some(&entry.href),
                &own,
                device,
            ) else {
                continue;
            };
            for ev in &mut evs {
                if let Some(etag) = entry.etag.clone() {
                    ev.etag = Some(etag);
                }
                // Singles outside the cached window are dropped; recurring
                // masters always pass (the frontend expands them).
                if event_in_window(ev, range) {
                    out.push(ev.clone());
                }
            }
        }
        Ok((out, fetched))
    }

    /// Bootstrap the tasks delta: a full VTODO read plus a fresh token.
    async fn tasks_bootstrap(&self, list_url: &Url) -> CoreResult<ChangeSet<Task>> {
        let tasks = tasks::get_tasks(&self.http, list_url, &self.credentials)
            .await
            .map_err(to_core_error)?;
        let new_token = self.bootstrap_token(list_url).await?;
        Ok(ChangeSet {
            changes: tasks,
            deletions: Vec::new(),
            new_token,
            full_resync: true,
            complete: false,
            unfetched: Vec::new(),
        })
    }

    /// CTag-gated tasks path for servers without sync-collection.
    async fn tasks_ctag_gated(
        &self,
        list_url: &Url,
        prev_ctag: Option<&str>,
    ) -> CoreResult<ChangeSet<Task>> {
        let ctag = ctag::read_ctag(&self.http, list_url, &self.credentials)
            .await
            .map_err(to_core_error)?;
        if let (Some(current), Some(prev)) = (ctag.as_deref(), prev_ctag) {
            if current == prev {
                return Ok(ChangeSet {
                    changes: Vec::new(),
                    deletions: Vec::new(),
                    new_token: Some(format!("ctag:{current}")),
                    full_resync: false,
                    complete: false,
                    unfetched: Vec::new(),
                });
            }
        }
        let tasks = tasks::get_tasks(&self.http, list_url, &self.credentials)
            .await
            .map_err(to_core_error)?;
        Ok(ChangeSet {
            changes: tasks,
            deletions: Vec::new(),
            new_token: ctag.map(|c| format!("ctag:{c}")),
            full_resync: true,
            complete: false,
            unfetched: Vec::new(),
        })
    }

    /// Per-resource sync-collection tasks delta. Unlike events, a CalDAV
    /// task's cal-core id is `{href}|{uid}`, so a removed href maps to the
    /// cached row's `native_id` directly — deletions need no full re-list.
    async fn tasks_sync_incremental(
        &self,
        list_url: &Url,
        sync_token: &str,
    ) -> CoreResult<ChangeSet<Task>> {
        let result = match sync::sync_collection(
            &self.http,
            list_url,
            sync_token,
            &self.credentials,
        )
        .await
        {
            Ok(r) => r,
            // A busy server starts no full read (decision 270).
            Err(err) if busy_detail(&err).is_some() => return Err(to_core_error(err)),
            Err(_) => return self.tasks_bootstrap(list_url).await,
        };
        let next_token = result
            .sync_token
            .clone()
            .unwrap_or_else(|| sync_token.to_string());
        let entries =
            sync::calendar_multiget(&self.http, list_url, &result.changed, &self.credentials)
                .await
                .map_err(to_core_error)?;
        let mut changes = tasks::parse_task_entries(&entries, list_url.as_str());
        // A changed subtask's RELATED-TO may name a parent that didn't
        // itself change — its `{href}|{uid}` id then isn't derivable from
        // the delta alone. One id listing supplies the missing uid → id
        // entries (rare: only deltas whose parent link crosses the change
        // set pay for it; the listing parses tolerantly, so one garbled
        // resource can't sink it). When even that read fails, FAIL the
        // whole delta: the token isn't advanced and the next sync retries,
        // instead of persisting a falsified flat parent into the cache —
        // which a later Aperio edit would then write back to the server.
        let mut index = tasks::uid_index(&changes);
        if tasks::any_unresolved_parent(&changes, &index) {
            let full = tasks::get_task_uid_index(&self.http, list_url, &self.credentials)
                .await
                .map_err(to_core_error)?;
            index.extend(full);
        }
        tasks::resolve_parent_ids(&mut changes, &index);
        Ok(ChangeSet {
            changes,
            deletions: result.deleted,
            new_token: Some(format!("sync:{next_token}")),
            full_resync: false,
            complete: false,
            unfetched: Vec::new(),
        })
    }

    /// Bootstrap the contacts delta: a full vCard read plus a fresh token.
    async fn contacts_bootstrap(&self, book_url: &Url) -> CoreResult<ChangeSet<Contact>> {
        let contacts = contacts::get_contacts(&self.http, book_url, &self.credentials)
            .await
            .map_err(to_core_error)?;
        let new_token = self.bootstrap_token(book_url).await?;
        Ok(ChangeSet {
            changes: contacts,
            deletions: Vec::new(),
            new_token,
            full_resync: true,
            complete: false,
            unfetched: Vec::new(),
        })
    }

    /// CTag-gated contacts path for servers without sync-collection.
    async fn contacts_ctag_gated(
        &self,
        book_url: &Url,
        prev_ctag: Option<&str>,
    ) -> CoreResult<ChangeSet<Contact>> {
        let ctag = ctag::read_ctag(&self.http, book_url, &self.credentials)
            .await
            .map_err(to_core_error)?;
        if let (Some(current), Some(prev)) = (ctag.as_deref(), prev_ctag) {
            if current == prev {
                return Ok(ChangeSet {
                    changes: Vec::new(),
                    deletions: Vec::new(),
                    new_token: Some(format!("ctag:{current}")),
                    full_resync: false,
                    complete: false,
                    unfetched: Vec::new(),
                });
            }
        }
        let contacts = contacts::get_contacts(&self.http, book_url, &self.credentials)
            .await
            .map_err(to_core_error)?;
        Ok(ChangeSet {
            changes: contacts,
            deletions: Vec::new(),
            new_token: ctag.map(|c| format!("ctag:{c}")),
            full_resync: true,
            complete: false,
            unfetched: Vec::new(),
        })
    }

    /// Per-resource sync-collection contacts delta. Like tasks, a CalDAV
    /// contact's id is `{href}|{uid}`, so removed hrefs map to `native_id`
    /// and per-resource deletions work directly.
    async fn contacts_sync_incremental(
        &self,
        book_url: &Url,
        sync_token: &str,
    ) -> CoreResult<ChangeSet<Contact>> {
        let result = match sync::sync_collection(
            &self.http,
            book_url,
            sync_token,
            &self.credentials,
        )
        .await
        {
            Ok(r) => r,
            // A busy server starts no full read (decision 270).
            Err(err) if busy_detail(&err).is_some() => return Err(to_core_error(err)),
            Err(_) => return self.contacts_bootstrap(book_url).await,
        };
        let next_token = result
            .sync_token
            .clone()
            .unwrap_or_else(|| sync_token.to_string());
        let entries =
            sync::addressbook_multiget(&self.http, book_url, &result.changed, &self.credentials)
                .await
                .map_err(to_core_error)?;
        let changes = contacts::parse_contact_entries(&entries, book_url.as_str());
        Ok(ChangeSet {
            changes,
            deletions: result.deleted,
            new_token: Some(format!("sync:{next_token}")),
            full_resync: false,
            complete: false,
            unfetched: Vec::new(),
        })
    }

    /// CTag-gated path for servers without sync-collection. Unchanged ⇒
    /// empty no-op; changed ⇒ full windowed re-list.
    async fn events_ctag_gated(
        &self,
        cal_url: &Url,
        range: DateRange,
        prev_ctag: Option<&str>,
        device: Option<&str>,
    ) -> CoreResult<ChangeSet<Event>> {
        let ctag = ctag::read_ctag(&self.http, cal_url, &self.credentials)
            .await
            .map_err(to_core_error)?;
        if let (Some(current), Some(prev)) = (ctag.as_deref(), prev_ctag) {
            if current == prev {
                return Ok(ChangeSet {
                    changes: Vec::new(),
                    deletions: Vec::new(),
                    new_token: Some(format!("ctag:{current}")),
                    full_resync: false,
                    complete: false,
                    unfetched: Vec::new(),
                });
            }
        }
        let events = self.read_events(cal_url, range, device).await?;
        Ok(ChangeSet {
            changes: events,
            deletions: Vec::new(),
            new_token: ctag.map(|c| format!("ctag:{c}")),
            full_resync: true,
            complete: false,
            unfetched: Vec::new(),
        })
    }

    /// Per-resource sync-collection events path. Multigets only the
    /// changed resources (range-filtering singles) and emits removed
    /// hrefs as per-resource deletions — the `{href}|{uid}` event id
    /// means a removed href maps onto the cache row's `native_id`
    /// directly. Any sync-collection failure (expired token, server
    /// hiccup) recovers via a clean bootstrap.
    async fn events_sync_incremental(
        &self,
        cal_url: &Url,
        range: DateRange,
        sync_token: &str,
        device: Option<&str>,
    ) -> CoreResult<ChangeSet<Event>> {
        let result =
            match sync::sync_collection(&self.http, cal_url, sync_token, &self.credentials).await {
                Ok(r) => r,
                // A busy server starts no full read (decision 270).
                Err(err) if busy_detail(&err).is_some() => return Err(to_core_error(err)),
                Err(_) => return self.events_bootstrap(cal_url, range, device).await,
            };
        let next_token = result
            .sync_token
            .clone()
            .unwrap_or_else(|| sync_token.to_string());

        // Folder-complete: the snapshot already holds the whole collection
        // (the bootstrap cached it unbounded), so fold the changed
        // resources in at any date — no view-window filter — and keep the
        // set marked complete.
        let (changes, skipped) = self
            .multiget_events_windowed(cal_url, &result.changed, whole_collection_range(), device)
            .await?;
        // If a changed resource couldn't be fetched, keep the OLD sync-token so the
        // next delta re-runs from here and retries it — advancing past it would drop
        // that change permanently (the next delta would never report it again). No
        // `unfetched` reporting here: this is an incremental MERGE, so a skipped
        // resource's cached rows simply stay untouched.
        let token: &str = if skipped.is_empty() {
            &next_token
        } else {
            sync_token
        };
        tracing::info!(
            target: "aperio::caldav",
            calendar = %cal_url,
            changed = result.changed.len(),
            deleted = result.deleted.len(),
            "CalDAV incremental delta applied",
        );
        Ok(ChangeSet {
            changes,
            deletions: result.deleted,
            new_token: Some(format!("sync:{token}")),
            full_resync: false,
            complete: true,
            unfetched: Vec::new(),
        })
    }

    /// Pick a URL on the contact server that the photo-CRUD
    /// helpers can join contact resource paths against. The
    /// `ContactsFeature` photo methods take only `contact_id`
    /// (which encodes the resource href), so we need a base URL
    /// from the same host for `Url::join` to resolve absolute
    /// paths against. Any address-book URL works; the home URL
    /// is preferred because discovery already cached it.
    async fn contact_resource_base(&self) -> CoreResult<Url> {
        let discovery = self.discover_contacts().await.map_err(account_read)?;
        discovery.addressbook_home_url.ok_or_else(|| {
            CoreError::NotFound(
                "no addressbook-home-set; this server does not advertise CardDAV".into(),
            )
        })
    }

    /// Returns the discovered calendar-home URL, running the
    /// discovery chain once and caching the result. Subsequent calls
    /// return the cached value without any HTTP traffic.
    pub async fn discover(&self) -> CaldavResult<Discovery> {
        {
            if let Some(d) = self.discovery.lock().expect("poison").as_ref() {
                return Ok(d.clone());
            }
        }
        // Discovery uses the no-redirect client so the well-known
        // chain's 3xx can be read directly.
        let fresh = discovery::run(&self.http_no_redirect, &self.credentials).await?;
        *self.discovery.lock().expect("poison") = Some(fresh.clone());
        Ok(fresh)
    }

    /// [`Self::discover`] for what needs the calendar home: a probe for it
    /// that got no answer is asked again, and its error is the answer while it
    /// keeps failing. Read as "no calendars", the account's calendars would
    /// empty and a delete would say the event is gone.
    async fn discover_calendars(&self) -> CaldavResult<Discovery> {
        let mut discovery = self.discover().await?;
        if discovery.calendar_home_probe_failed {
            discovery.calendar_home_url = discovery::probe_calendar_home(
                &self.http_no_redirect,
                &discovery.principal_url,
                &self.credentials,
            )
            .await?;
            discovery.calendar_home_probe_failed = false;
            *self.discovery.lock().expect("poison") = Some(discovery.clone());
        }
        Ok(discovery)
    }

    /// [`Self::discover_calendars`] for the address-book home.
    async fn discover_contacts(&self) -> CaldavResult<Discovery> {
        let mut discovery = self.discover().await?;
        if discovery.addressbook_home_probe_failed {
            discovery.addressbook_home_url = discovery::probe_addressbook_home(
                &self.http_no_redirect,
                &discovery.principal_url,
                &self.credentials,
            )
            .await?;
            discovery.addressbook_home_probe_failed = false;
            *self.discovery.lock().expect("poison") = Some(discovery.clone());
        }
        Ok(discovery)
    }

    /// The account's addresses for reading `entries`: whether it organizes
    /// each event, and which rows are its own, is read from the server's text
    /// against every one of them (decision 70a; `mapping::parse_calendar_data_as`).
    /// Needed only when an entry names an ORGANIZER at all, so a calendar
    /// without meetings never asks.
    ///
    /// The host keeps the result with the event and a delta never re-reads an
    /// unchanged one, so a guess would stay. When the addresses are unknown
    /// because discovery or the scheduling probe failed, the read fails
    /// instead, and the host keeps what it has and tries again. A server that
    /// answers without addresses is an answer: then no event with an
    /// organizer counts as the account's.
    async fn identity_for(&self, entries: &[xml::ResponseEntry]) -> CoreResult<OwnIdentity> {
        let names_an_organizer = entries
            .iter()
            .filter_map(|e| e.calendar_data.as_deref())
            .any(mapping::names_an_organizer);
        if names_an_organizer {
            self.own_identity().await
        } else {
            Ok(OwnIdentity::default())
        }
    }

    /// Every event in `range` of the calendar at `cal_url`, read for this
    /// account (see [`Self::identity_for`]) on the device zone `device`.
    async fn read_events(
        &self,
        cal_url: &Url,
        range: DateRange,
        device: Option<&str>,
    ) -> CoreResult<Vec<Event>> {
        let entries = events::report_events(&self.http, cal_url, range, &self.credentials)
            .await
            .map_err(to_core_error)?;
        let own = self.identity_for(&entries).await?;
        events::events_from_entries(entries, cal_url.as_str(), &own, device).map_err(to_core_error)
    }

    /// The front of every events token this adapter mints,
    /// `zt-{reading}~{device}:`, before the `sync:` or `ctag:` token. A zone
    /// only a body defines is named by its clock, the device's zone first
    /// (DESIGN-event-time-zone.md, F5), so the cached events depend on the
    /// device's zone and on how the shared reader reads a body
    /// ([`zone_definitions::zone_reading`]) as well as on the server. A token
    /// with another front, or from a build before it, starts a bootstrap, and
    /// the host replaces the calendar's events once: a device that moved
    /// reads its calendars again, as Exchange re-emits its folders (decision
    /// 216). Tasks and contacts keep bare tokens.
    fn events_token_front(device: Option<&str>) -> String {
        format!(
            "zt-{}~{}:",
            zone_definitions::zone_reading(),
            device.unwrap_or_default()
        )
    }

    /// The account's calendar-user addresses; see [`Self::discovery_with_scheduling`].
    async fn own_identity(&self) -> CoreResult<OwnIdentity> {
        Ok(identity_of(&self.discovery_with_scheduling().await?))
    }

    /// The rows of the resource the event `id` of `calendar` lies in: its series and the
    /// changed occurrences.
    async fn rows_of(&self, calendar_id: &str, id: &str) -> CoreResult<Vec<Event>> {
        let calendar =
            Url::parse(calendar_id).map_err(|err| CoreError::InvalidInput(err.to_string()))?;
        let own = self.own_identity().await?;
        let (http, credentials) = (&self.http, &self.credentials);
        events::series_events(http, &calendar, id, calendar_id, credentials, &own)
            .await
            .map_err(to_core_error)
    }

    /// The event `id` as `calendar_id` has it: one an earlier create made. One request
    /// makes the whole of it, so nothing is missing.
    async fn standing_event(&self, calendar_id: &str, id: &str) -> CoreResult<Event> {
        let rows = self.rows_of(calendar_id, id).await?;
        let is_whole = |row: &Event| cal_core::series_master_id(&row.id) == row.id;
        let row = rows.into_iter().find(is_whole);
        row.ok_or_else(|| CoreError::NotFound(format!("event {id}")))
    }

    /// Discovery, with a scheduling probe that failed for a reason that may
    /// pass asked again; its answer is kept. Fails while it keeps failing.
    /// When the answer changes whether the server schedules, the calendar
    /// listing is read again, because each calendar carries that capability.
    async fn discovery_with_scheduling(&self) -> CoreResult<discovery::Discovery> {
        let discovery = self.discover().await.map_err(account_read)?;
        if !discovery.scheduling_probe_failed {
            return Ok(discovery);
        }
        let scheduling = discovery::probe_scheduling(
            &self.http_no_redirect,
            &discovery.principal_url,
            &self.credentials,
        )
        .await;
        if let Some((detail, wait)) = scheduling.busy {
            return Err(CoreError::provider_busy_waiting(
                detail,
                cal_core::BusyReach::Family,
                wait,
            ));
        }
        if scheduling.failed {
            // Nothing of a write that waits for them was sent.
            return Err(CoreError::unreached(
                "the account's calendar-user addresses could not be read",
            ));
        }
        let mut fresh = discovery;
        let schedules_changed = fresh.supports_scheduling != scheduling.supports_scheduling;
        fresh.apply_scheduling(scheduling);
        *self.discovery.lock().expect("poison") = Some(fresh.clone());
        if schedules_changed {
            *self.calendars_cache.lock().expect("poison") = None;
        }
        Ok(fresh)
    }

    /// [`Self::discovery_with_scheduling`] for an answer to an invitation or
    /// from a guest, which needs the account's addresses: while the server does
    /// not answer for them, it is refused as [`Self::write_ctx`] refuses a
    /// write that invites.
    async fn discovery_to_answer(&self) -> CoreResult<discovery::Discovery> {
        let discovery = self.discover().await.map_err(account_read)?;
        if !discovery.scheduling_probe_failed {
            return Ok(discovery);
        }
        match self.discovery_with_scheduling().await {
            Err(err) if !err.is_provider_busy() => {
                Err(to_write_error(scheduling::identity_unknown()))
            }
            answer => answer,
        }
    }

    /// What a write needs to know about the account on this server. The
    /// account's addresses are left unknown when the scheduling probe keeps
    /// failing: a write that changes a meeting is then refused by
    /// [`scheduling::plan_block`], and a plain one goes ahead. One that
    /// `invites`, naming guests the server is to be told about, is refused the
    /// same way: written without the account's addresses, the new meeting
    /// would lose them without a word. A busy server stops every write
    /// (decision 270).
    async fn write_ctx(&self, invites: bool) -> CoreResult<WriteCtx> {
        let discovery = self.discover().await.map_err(account_read)?;
        let discovery = if discovery.scheduling_probe_failed {
            match self.discovery_with_scheduling().await {
                Ok(fresh) => fresh,
                Err(err) if err.is_provider_busy() => return Err(err),
                Err(_) if invites => return Err(to_write_error(scheduling::identity_unknown())),
                Err(_) => {
                    return Ok(WriteCtx {
                        identity: None,
                        schedules: false,
                        organizer_address: None,
                        writes_color: self.supports_event_color(),
                        apple_silent_alarm: self.is_icloud(),
                    })
                }
            }
        } else {
            discovery
        };
        Ok(WriteCtx {
            identity: Some(OwnIdentity::from_hrefs(
                &discovery.calendar_user_hrefs,
                &discovery.principal_url,
            )),
            schedules: discovery.supports_scheduling,
            organizer_address: discovery.calendar_user_address.clone(),
            writes_color: self.supports_event_color(),
            apple_silent_alarm: self.is_icloud(),
        })
    }

    /// Whether the account is on iCloud, the one server the editors name when
    /// they say who informs the guests (decision 76a). The same URL check as
    /// [`Self::supports_event_color`].
    fn is_icloud(&self) -> bool {
        self.credentials.config.server_url.contains("icloud.com")
    }

    /// Whether this account stores a per-event color natively (RFC 7986
    /// `COLOR`). True for every CalDAV server *except* iCloud: iCloud
    /// auto-schedules (RFC 6638), so a `COLOR`-bearing PUT on an event with
    /// attendees would email them — Stage 1 keeps iCloud per-event colors as
    /// host-local overrides instead. URL-based heuristic; a generic server
    /// that silently ignores `COLOR` simply drops the color on next sync
    /// (rare, user-reportable). Drives both the calendar capability flag and
    /// the write-side gate that clears `color_hex` before an iCloud PUT.
    fn supports_event_color(&self) -> bool {
        !self.is_icloud()
    }

    /// Test-only: peek at the cached result without going to the wire.
    #[cfg(test)]
    fn cached_calendar_home(&self) -> Option<url::Url> {
        self.discovery
            .lock()
            .expect("poison")
            .as_ref()
            .and_then(|d| d.calendar_home_url.clone())
    }
}

/// [`to_core_error`] for a write. A status with which the server turned the
/// write down whole ([`cal_core::Error::turned_down`]) is a refusal, not a
/// protocol error: a caller deciding whether the write may have landed —
/// splitting a series undoes its new part only when the cut certainly did not
/// (decision 144) — must be told that nothing was written. A 403 is the server
/// refusing this change, not the credentials, which fail with a 401; discovery
/// and the listings a write walks stay [`to_core_error`], where it means them.
fn to_write_error(err: CaldavError) -> CoreError {
    if let CaldavError::Http { status, message } = &err {
        if let Some(refused) = CoreError::turned_down(*status, "") {
            tracing::warn!(status, %message, "the server refused the change");
            return refused;
        }
    }
    if let CaldavError::PartlySaved { step, cause } = err {
        return to_write_error(*cause).after_landed(step);
    }
    to_core_error(err)
}

/// [`to_core_error`] for what a write reads to find its way — discovery, the
/// calendars, the task lists, the address books. Its "not found" is not the
/// changed item's, which a delete takes for done, nor is its conflict.
fn account_read(err: CaldavError) -> CoreError {
    match err {
        CaldavError::Http {
            status: status @ (404 | 409 | 410 | 412),
            message,
        } => CoreError::Protocol(format!("HTTP {status}: {message}")),
        other => to_core_error(other),
    }
}

/// A calendar-user address as attendees carry it: without its scheme.
fn without_mailto(address: &str) -> &str {
    let address = address.trim();
    address
        .strip_prefix("mailto:")
        .or_else(|| address.strip_prefix("MAILTO:"))
        .unwrap_or(address)
}

/// The calendar-user addresses `discovery` found for the account.
fn identity_of(discovery: &discovery::Discovery) -> OwnIdentity {
    OwnIdentity::from_hrefs(&discovery.calendar_user_hrefs, &discovery.principal_url)
}

/// The address an answer to an invitation is given for.
fn answering_address(discovery: &discovery::Discovery) -> CoreResult<&str> {
    let address = discovery.calendar_user_address.as_deref();
    address.map(without_mailto).ok_or_else(|| {
        CoreError::Unsupported(
            "RSVP needs the account's calendar-user-address, which this server didn't advertise"
                .into(),
        )
    })
}

/// Whether the server turned a request away because it is busy, and how
/// (decision 270): HTTP 429, which did nothing, and a read's 503 with
/// `Retry-After` ([`CaldavError::Busy`], `http::busy_answer`,
/// `http::read_failure`). A replay's 429 never gets here: it may be about a
/// first attempt that landed, and reads as unsure
/// (`http::WriteAnswer::settled`).
pub(crate) fn busy_detail(err: &CaldavError) -> Option<cal_core::BusyDetail> {
    err.busy().map(|(detail, _)| detail)
}

/// Whether a write's failure leaves it unsure — it may have landed — as the
/// shells read it (`cal_core::Error::never_landed`): a walk keeps such an
/// answer past whatever a later calendar says (277).
pub(crate) fn may_have_landed(err: &CaldavError) -> bool {
    busy_detail(err).is_none() && !to_write_error(err.clone()).never_landed()
}

/// Translate a CalDAV-specific error into the shared `cal_core::Error`
/// shape so the rest of the app can pattern-match it uniformly.
fn to_core_error(err: CaldavError) -> CoreError {
    match err {
        // Throttling: nothing was done, try later (decision 270), with the
        // wait the server named (§9.4.5a).
        CaldavError::Busy {
            detail,
            retry_after,
        } => {
            tracing::debug!(detail = detail.word(), ?retry_after, "the server is busy");
            CoreError::provider_busy_waiting(detail, cal_core::BusyReach::Family, retry_after)
        }
        CaldavError::Network(msg) => CoreError::Network(msg),
        CaldavError::Unreached(msg) => CoreError::unreached(msg),
        CaldavError::Http { status, message } => match status {
            401 | 403 => CoreError::Authentication(message),
            404 => CoreError::NotFound(message),
            409 | 412 => CoreError::Conflict(message),
            _ => CoreError::Protocol(format!("HTTP {status}: {message}")),
        },
        CaldavError::Protocol(msg) => CoreError::Protocol(msg),
        CaldavError::Discovery(msg) => CoreError::Protocol(format!("discovery: {msg}")),
        CaldavError::Config(msg) => CoreError::InvalidInput(msg),
        CaldavError::Refused {
            class,
            refusal,
            detail,
        } => CoreError::refused(class, refusal, detail),
        CaldavError::PartlySaved { step, cause } => to_core_error(*cause).after_landed(step),
    }
}

/// Window predicate for the sync-collection incremental read: recurring
/// masters always pass (the frontend expander handles the visible
/// window); singles must overlap `[range.start, range.end)`. Mirrors the
/// EWS/Google/Graph delta adapters so the cache stays windowed even
/// though `sync-collection` reports across the whole collection.
fn event_in_window(ev: &Event, range: DateRange) -> bool {
    ev.recurrence.is_some() || (ev.end >= range.start && ev.start < range.end)
}

/// The unbounded range used by the folder-complete event sync. A CalDAV
/// calendar reached via PROPFIND-enumeration + RFC 6578 sync-collection is
/// cached in its entirety (every resource, any date), so the multiget must
/// keep events of all dates instead of filtering to a view window. Passing
/// this range makes [`event_in_window`] accept everything; the change set
/// is then marked `complete: true` and the host records an unbounded
/// snapshot window, so every later view range is served straight from the
/// cache (no per-range cold re-sync).
fn whole_collection_range() -> DateRange {
    DateRange::new(
        chrono::DateTime::<chrono::Utc>::MIN_UTC,
        chrono::DateTime::<chrono::Utc>::MAX_UTC,
    )
}

#[async_trait]
impl CalendarFeature for CaldavAdapter {
    async fn list_calendars(&self) -> CoreResult<Vec<Calendar>> {
        if let Some(cached) = self.cached_calendars() {
            return Ok(cached);
        }
        let discovery = self.discover_calendars().await.map_err(to_core_error)?;
        // CardDAV-only server (no calendar-home-set) → no calendars.
        let Some(home) = discovery.calendar_home_url.as_ref() else {
            return Ok(Vec::new());
        };
        let mut fresh = calendars::list_calendars(
            &self.http,
            home,
            &self.credentials,
            discovery.supports_scheduling,
        )
        .await
        .map_err(to_core_error)?;
        // RFC 7986 native per-event COLOR: advertise it for every calendar on
        // a color-capable (non-iCloud) account so the host routes recolors
        // through the provider; iCloud keeps the Stage 1 host-local override.
        let color_capable = self.supports_event_color();
        // On an RFC 6638 server the organizer's copy is the invitation: the
        // server mails the guests about every saved change and about a delete
        // (decisions 76a, 80a).
        let notifier =
            (discovery.supports_scheduling && self.is_icloud()).then(|| "iCloud".to_string());
        for cal in &mut fresh {
            cal.supports_event_color = color_capable;
            cal.always_notifies_attendees = discovery.supports_scheduling;
            // And the other way round: on someone else's meeting such a server
            // takes only this account's own reply and alarms (§3.2.2.1), so
            // the editors show it read-only (77a). Same source as the write
            // path's `ctx.schedules`, so editor and adapter cannot disagree.
            cal.invitations_reply_only = discovery.supports_scheduling;
            cal.notifier_name = notifier.clone();
        }
        *self.calendars_cache.lock().expect("poison") = Some(ListingCache {
            items: fresh.clone(),
            cached_at: chrono::Utc::now(),
        });
        Ok(fresh)
    }

    async fn get_events(&self, calendar_id: &str, range: DateRange) -> CoreResult<Vec<Event>> {
        // The calendar id is the absolute collection URL produced
        // by `list_calendars`. Re-parse it so the request lands at
        // the exact path the server told us about; falling back to
        // a join against the discovered home would be too lax.
        let cal_url =
            Url::parse(calendar_id).map_err(|err| CoreError::InvalidInput(err.to_string()))?;
        self.read_events(&cal_url, range, (self.device_zone)())
            .await
    }

    async fn get_events_delta(
        &self,
        calendar_id: &str,
        range: DateRange,
        since_token: Option<&str>,
    ) -> CoreResult<ChangeSet<Event>> {
        let cal_url =
            Url::parse(calendar_id).map_err(|err| CoreError::InvalidInput(err.to_string()))?;
        // The device's zone, asked once for every body of this delta and named
        // in the token it mints ([`Self::events_token_front`]).
        let device = (self.device_zone)();
        let front = Self::events_token_front(device);
        // Behind the front, the token is tagged so we know which mechanism
        // minted it:
        //   `sync:<token>` → RFC 6578 per-resource sync-collection,
        //   `ctag:<ctag>`  → the CTag gate (server lacks sync-collection),
        //   None / bare    → bootstrap (legacy CTag tokens land here too,
        //                     and upgrade to `sync:` if the server supports it).
        // A token without this front (another device zone, another reading
        // rule, an older build) bootstraps too. Never split at a `:`: a
        // sync-token is a URI.
        let mut changes = match since_token.and_then(|t| t.strip_prefix(front.as_str())) {
            Some(t) => {
                if let Some(sync_token) = t.strip_prefix("sync:") {
                    self.events_sync_incremental(&cal_url, range, sync_token, device)
                        .await
                } else if let Some(ctag) = t.strip_prefix("ctag:") {
                    self.events_ctag_gated(&cal_url, range, Some(ctag), device)
                        .await
                } else {
                    self.events_bootstrap(&cal_url, range, device).await
                }
            }
            None => self.events_bootstrap(&cal_url, range, device).await,
        }?;
        changes.new_token = changes.new_token.map(|token| format!("{front}{token}"));
        Ok(changes)
    }

    async fn create_event(&self, calendar_id: &str, event: NewEvent) -> CoreResult<Event> {
        if let Some(id) = &event.resumes {
            return self.standing_event(calendar_id, id).await;
        }
        let cal_url =
            Url::parse(calendar_id).map_err(|err| CoreError::InvalidInput(err.to_string()))?;
        let guests = std::iter::once(&event.attendees)
            .chain(event.changed_occurrences.iter().map(|row| &row.attendees))
            .any(|attendees| !attendees.is_empty());
        let told = event.send_invitations || event.keeps_invitation;
        let ctx = self.write_ctx(guests && told).await?;
        events::create_event(&self.http, &cal_url, event, &self.credentials, &ctx)
            .await
            .map_err(to_write_error)
    }

    async fn created_event_id(
        &self,
        calendar_id: &str,
        event: &NewEvent,
    ) -> CoreResult<Option<String>> {
        let cal_url =
            Url::parse(calendar_id).map_err(|err| CoreError::InvalidInput(err.to_string()))?;
        let key = event.key_to_look_by()?;
        events::created_event_id(&self.http, &cal_url, key, &self.credentials)
            .await
            .map_err(to_core_error)
    }

    fn moves_events(&self) -> bool {
        true
    }

    async fn move_event(
        &self,
        event_id: &str,
        from_calendar_id: &str,
        to_calendar_id: &str,
    ) -> CoreResult<MovedEvent> {
        let from =
            Url::parse(from_calendar_id).map_err(|err| CoreError::InvalidInput(err.to_string()))?;
        let to =
            Url::parse(to_calendar_id).map_err(|err| CoreError::InvalidInput(err.to_string()))?;
        let ctx = self.write_ctx(false).await?;
        let destination =
            events::move_resource(&self.http, &from, event_id, &to, &self.credentials)
                .await
                .map_err(to_write_error)?;
        // The move has landed: where the event now lies holds whatever the
        // read back says (review round 4, finding 1).
        let own = ctx.identity.clone().unwrap_or_default();
        Ok(
            match events::read_moved(
                &self.http,
                &destination,
                to_calendar_id,
                &self.credentials,
                &own,
            )
            .await
            {
                Ok(event) => MovedEvent {
                    id: event.id.clone(),
                    calendar_id: to_calendar_id.to_string(),
                    event: Some(event),
                    read_error: None,
                },
                Err(err) => MovedEvent {
                    id: events::moved_event_id(event_id, &destination),
                    calendar_id: to_calendar_id.to_string(),
                    event: None,
                    read_error: Some(to_core_error(err).to_write_error()),
                },
            },
        )
    }

    async fn get_series_rows(&self, master: &Event) -> CoreResult<Vec<Event>> {
        self.rows_of(&master.calendar_id, &master.id).await
    }

    async fn record_guest_answer(
        &self,
        meeting: &Event,
        address: &str,
        status: AttendeeStatus,
        occurrence: Option<chrono::DateTime<chrono::Utc>>,
    ) -> CoreResult<bool> {
        let calendar = Url::parse(&meeting.calendar_id)
            .map_err(|err| CoreError::InvalidInput(err.to_string()))?;
        let own = identity_of(&self.discovery_to_answer().await?);
        events::record_guest_answer(
            &self.http,
            &calendar,
            &meeting.id,
            address,
            status,
            occurrence,
            &self.credentials,
            &own,
        )
        .await
        .map_err(to_write_error)
    }

    async fn update_event(&self, mut event: Event) -> CoreResult<Event> {
        if !self.supports_event_color() {
            event.color_hex = None;
        }
        let invites =
            event.send_invitations && !event.invites_by_file && !event.attendees.is_empty();
        let ctx = self.write_ctx(invites).await?;
        events::update_event(&self.http, event, &self.credentials, &ctx)
            .await
            .map_err(to_write_error)
    }

    async fn add_event_exdate(
        &self,
        series: &ItemRef,
        occurrence: chrono::DateTime<chrono::Utc>,
        _send_cancellations: bool,
    ) -> CoreResult<()> {
        // `send_cancellations` is not honoured explicitly: CalDAV scheduling is
        // SERVER-driven (RFC 6638 implicit scheduling). On a scheduling-aware
        // collection (e.g. iCloud) adding the EXDATE to the organizer's event
        // makes the server itself email a per-occurrence CANCEL to attendees;
        // non-scheduling servers just store the EXDATE. Either way the write is
        // the same, so we ignore the flag here.
        let calendar = collection_of(series)?;
        events::add_event_exdate(
            &self.http,
            &calendar,
            &series.id,
            occurrence,
            &self.credentials,
        )
        .await
        .map_err(to_write_error)
    }

    async fn delete_event(&self, event: &ItemRef, send_cancellations: bool) -> CoreResult<()> {
        // An override id names one occurrence, and deleting it skips that slot
        // (see the trait). It lives in the resource of its whole series, so the
        // DELETE below would take the series with it.
        if let Some((series_id, slot)) = cal_core::split_override_id(&event.id)? {
            return self
                .add_event_exdate(&event.sibling(series_id), slot, send_cancellations)
                .await;
        }
        // `send_cancellations` is not honoured here: CalDAV scheduling is
        // SERVER-driven (RFC 6638 implicit scheduling). On a scheduling-aware
        // collection (e.g. iCloud) the server itself emails a CANCEL to every
        // attendee when the ORGANIZER's resource is DELETEd — Aperio can't
        // reliably force that on or off from the client, so a plain DELETE is
        // the honest behaviour either way (notify-on-delete, server's call).
        // The precise choice is offered only where the adapter genuinely
        // controls it (EWS / Graph / Google).
        let calendar = collection_of(event)?;
        let seen = event.version.as_deref();
        let deleted =
            events::delete_event(&self.http, &calendar, &event.id, seen, &self.credentials)
                .await
                .map_err(to_write_error)?;
        match deleted {
            // The first try may have removed it before its answer was lost.
            events::DeleteOutcome::Deleted | events::DeleteOutcome::GoneOnReplay => Ok(()),
            events::DeleteOutcome::NotFound => Err(CoreError::NotFound(format!(
                "event '{}' not found in its calendar",
                event.id
            ))),
        }
    }

    async fn get_free_busy(&self, emails: &[&str], range: DateRange) -> CoreResult<Vec<FreeBusy>> {
        if emails.is_empty() {
            return Ok(Vec::new());
        }
        // Free-busy rides RFC 6638: POST an iTIP VFREEBUSY to the
        // principal's schedule-outbox. Needs both the outbox URL and a
        // usable ORGANIZER address (the user's calendar-user-address).
        // Discovery is cached; a server without an outbox — or a
        // discovery failure — degrades to "availability unknown"
        // (empty slots per address) rather than erroring.
        let discovery = match self.discover().await {
            Ok(d) => d,
            // A busy server says so (decision 270), where "unknown" read as
            // every attendee free.
            Err(err) if busy_detail(&err).is_some() => return Err(to_core_error(err)),
            Err(_) => return Ok(freebusy::unknown(emails)),
        };
        // A scheduling probe that met a busy server left no outbox: asked
        // again, a busy answer is said rather than read as no scheduling.
        let discovery = if discovery.scheduling_probe_failed {
            match self.discovery_with_scheduling().await {
                Ok(fresh) => fresh,
                Err(err) if err.is_provider_busy() => return Err(err),
                Err(_) => discovery,
            }
        } else {
            discovery
        };
        let (Some(outbox), Some(organizer)) = (
            discovery.schedule_outbox_url,
            discovery.calendar_user_address,
        ) else {
            return Ok(freebusy::unknown(emails));
        };
        freebusy::query_free_busy(
            &self.http,
            &outbox,
            &organizer,
            emails,
            range,
            &self.credentials,
        )
        .await
        .map_err(to_core_error)
    }

    async fn current_user_email(&self) -> CoreResult<Option<String>> {
        // The principal's calendar-user-address (RFC 6638, discovered
        // once and cached) is the user's mailto: identity. Strip the
        // scheme so it matches attendee SMTP addresses. A discovery
        // failure degrades to None (RSVP simply hidden), never an error.
        let discovery = match self.discover().await {
            Ok(d) => d,
            Err(_) => return Ok(None),
        };
        let address = discovery.calendar_user_address.as_deref();
        Ok(address.map(|address| without_mailto(address).to_string()))
    }

    async fn respond_to_event(
        &self,
        event: &ItemRef,
        status: AttendeeStatus,
        send_response: bool,
    ) -> CoreResult<()> {
        // Need our own calendar-user-address to find our ATTENDEE row,
        // and any base URL (scheme+host) — the event id's encoded href
        // supplies the resource path. RFC 6638 servers (iCloud) emit the
        // iTIP REPLY automatically when we PUT the PARTSTAT change.
        let discovery = self.discovery_to_answer().await?;
        let self_email = answering_address(&discovery)?;
        events::respond_to_event(
            &self.http,
            &discovery.dav_root,
            &event.id,
            self_email,
            status,
            send_response,
            &self.credentials,
        )
        .await
        .map_err(to_write_error)
    }

    /// One occurrence of a series: our `PARTSTAT` in the occurrence's own
    /// block alone ([`events::respond_to_occurrence`]). An occurrence the
    /// server keeps no block for is refused, never answered as the series.
    async fn respond_to_occurrence(
        &self,
        series: &ItemRef,
        occurrence: chrono::DateTime<chrono::Utc>,
        status: AttendeeStatus,
        send_response: bool,
    ) -> CoreResult<()> {
        let discovery = self.discovery_to_answer().await?;
        let self_email = answering_address(&discovery)?;
        let own = identity_of(&discovery);
        let answered = events::respond_to_occurrence(
            &self.http,
            &discovery.dav_root,
            &series.id,
            occurrence,
            self_email,
            status,
            send_response,
            &self.credentials,
            &own,
        )
        .await
        .map_err(to_write_error)?;
        if answered {
            Ok(())
        } else {
            Err(CoreError::Unsupported(
                "this occurrence has no copy of its own on the server; answering it alone is not supported yet".into(),
            ))
        }
    }

    async fn rename_calendar(&self, calendar_id: &str, new_name: &str) -> CoreResult<()> {
        // Calendar id == collection URL in CalDAV (see `to_calendar`).
        let url = Url::parse(calendar_id)
            .map_err(|e| CoreError::InvalidInput(format!("calendar id is not a URL: {e}")))?;
        calendars::proppatch_displayname(&self.http, &url, new_name, &self.credentials)
            .await
            .map_err(to_write_error)?;
        // The cached listing still has the old displayname. Drop
        // both calendar + task-list caches conservatively — some
        // servers expose VEVENT + VTODO collections at the same
        // URL, and a rename there would shift the name in both
        // listings.
        self.invalidate_listing_caches();
        Ok(())
    }
}

#[async_trait]
impl TasksFeature for CaldavAdapter {
    async fn list_task_lists(&self) -> CoreResult<Vec<TaskList>> {
        if let Some(cached) = self.cached_task_lists() {
            return Ok(cached);
        }
        let discovery = self.discover_calendars().await.map_err(to_core_error)?;
        // CardDAV-only server (no calendar-home-set) → no task lists.
        let Some(home) = discovery.calendar_home_url.as_ref() else {
            return Ok(Vec::new());
        };
        let fresh = tasks::list_task_lists(&self.http, home, &self.credentials)
            .await
            .map_err(to_core_error)?;
        *self.task_lists_cache.lock().expect("poison") = Some(ListingCache {
            items: fresh.clone(),
            cached_at: chrono::Utc::now(),
        });
        Ok(fresh)
    }

    async fn get_tasks(&self, list_id: &str) -> CoreResult<Vec<Task>> {
        let list_url =
            Url::parse(list_id).map_err(|err| CoreError::InvalidInput(err.to_string()))?;
        tasks::get_tasks(&self.http, &list_url, &self.credentials)
            .await
            .map_err(to_core_error)
    }

    async fn get_tasks_delta(
        &self,
        list_id: &str,
        since_token: Option<&str>,
    ) -> CoreResult<ChangeSet<Task>> {
        let list_url =
            Url::parse(list_id).map_err(|err| CoreError::InvalidInput(err.to_string()))?;
        match since_token {
            Some(t) => {
                if let Some(sync_token) = t.strip_prefix("sync:") {
                    self.tasks_sync_incremental(&list_url, sync_token).await
                } else if let Some(ctag) = t.strip_prefix("ctag:") {
                    self.tasks_ctag_gated(&list_url, Some(ctag)).await
                } else {
                    self.tasks_bootstrap(&list_url).await
                }
            }
            None => self.tasks_bootstrap(&list_url).await,
        }
    }

    async fn create_task(&self, list_id: &str, task: NewTask) -> CoreResult<Task> {
        let list_url =
            Url::parse(list_id).map_err(|err| CoreError::InvalidInput(err.to_string()))?;
        tasks::create_task(&self.http, &list_url, task, &self.credentials)
            .await
            .map_err(to_write_error)
    }

    async fn created_task_id(&self, list_id: &str, key: &str) -> CoreResult<Option<String>> {
        let list = Url::parse(list_id).map_err(|err| CoreError::InvalidInput(err.to_string()))?;
        tasks::created_task_id(&self.http, &list, key, &self.credentials)
            .await
            .map_err(to_core_error)
    }

    async fn update_task(&self, task: Task) -> CoreResult<Task> {
        tasks::update_task(&self.http, task, &self.credentials)
            .await
            .map_err(to_write_error)
    }

    async fn delete_task(&self, task_id: &str) -> CoreResult<()> {
        // A task's id does not say which list it is in, so every list is
        // asked. A 404 from the wrong one keeps the search going instead of
        // fooling us into thinking the row was already gone (`DeleteWalk`).
        let discovery = self.discover_calendars().await.map_err(account_read)?;
        let lists = match discovery.calendar_home_url.as_ref() {
            Some(home) => tasks::list_task_lists(&self.http, home, &self.credentials)
                .await
                .map_err(account_read)?,
            // No calendar home (CardDAV-only) → nothing to walk.
            None => Vec::new(),
        };
        let mut walk = events::DeleteWalk::default();
        for list in lists {
            let url = match Url::parse(&list.id) {
                Ok(u) => u,
                Err(_) => continue,
            };
            let outcome =
                tasks::delete_task(&self.http, &url, task_id, None, &self.credentials).await;
            if walk.step(outcome) {
                break;
            }
        }
        walk.finish(format!("task '{task_id}' not found in any list"))
            .map_err(to_write_error)
    }

    async fn rename_task_list(&self, list_id: &str, new_name: &str) -> CoreResult<()> {
        // Same as calendars — VTODO collections are renamed via the
        // same PROPPATCH on the collection URL.
        let url = Url::parse(list_id)
            .map_err(|e| CoreError::InvalidInput(format!("task list id is not a URL: {e}")))?;
        calendars::proppatch_displayname(&self.http, &url, new_name, &self.credentials)
            .await
            .map_err(to_write_error)?;
        self.invalidate_listing_caches();
        Ok(())
    }

    async fn create_task_list(&self, name: &str, _parent_id: Option<&str>) -> CoreResult<TaskList> {
        let discovery = self.discover_calendars().await.map_err(account_read)?;
        // Creating a task list needs a calendar home to create the VTODO
        // collection in; a CardDAV-only account has none.
        let Some(home) = discovery.calendar_home_url.as_ref() else {
            return Err(CoreError::Unsupported(
                "this CalDAV account exposes no calendar home; cannot create a task list".into(),
            ));
        };
        let created = tasks::create_task_list(&self.http, home, name, &self.credentials)
            .await
            .map_err(to_write_error)?;
        self.invalidate_listing_caches();
        Ok(created)
    }

    async fn delete_task_list(&self, list_id: &str) -> CoreResult<()> {
        let url = Url::parse(list_id)
            .map_err(|e| CoreError::InvalidInput(format!("task list id is not a URL: {e}")))?;
        tasks::delete_task_list(&self.http, &url, &self.credentials)
            .await
            .map_err(to_write_error)?;
        self.invalidate_listing_caches();
        Ok(())
    }
}

#[async_trait]
impl ContactsFeature for CaldavAdapter {
    async fn list_contact_lists(&self) -> CoreResult<Vec<ContactList>> {
        if let Some(cached) = self.cached_contact_lists() {
            return Ok(cached);
        }
        let discovery = self.discover_contacts().await.map_err(to_core_error)?;
        let Some(home) = discovery.addressbook_home_url.as_ref() else {
            // No CardDAV on this server. Cache an empty Vec so we
            // don't re-walk discovery every time the sidebar
            // refreshes — the registry still routes a future contact
            // through whichever adapter is around.
            *self.contact_lists_cache.lock().expect("poison") = Some(ListingCache {
                items: Vec::new(),
                cached_at: chrono::Utc::now(),
            });
            return Ok(Vec::new());
        };
        let fresh = contacts::list_contact_lists(&self.http, home, &self.credentials)
            .await
            .map_err(to_core_error)?;
        *self.contact_lists_cache.lock().expect("poison") = Some(ListingCache {
            items: fresh.clone(),
            cached_at: chrono::Utc::now(),
        });
        Ok(fresh)
    }

    async fn get_contacts(&self, list_id: &str) -> CoreResult<Vec<Contact>> {
        let list_url =
            Url::parse(list_id).map_err(|err| CoreError::InvalidInput(err.to_string()))?;
        contacts::get_contacts(&self.http, &list_url, &self.credentials)
            .await
            .map_err(to_core_error)
    }

    async fn get_contacts_delta(
        &self,
        list_id: &str,
        since_token: Option<&str>,
    ) -> CoreResult<ChangeSet<Contact>> {
        let list_url =
            Url::parse(list_id).map_err(|err| CoreError::InvalidInput(err.to_string()))?;
        match since_token {
            Some(t) => {
                if let Some(sync_token) = t.strip_prefix("sync:") {
                    self.contacts_sync_incremental(&list_url, sync_token).await
                } else if let Some(ctag) = t.strip_prefix("ctag:") {
                    self.contacts_ctag_gated(&list_url, Some(ctag)).await
                } else {
                    self.contacts_bootstrap(&list_url).await
                }
            }
            None => self.contacts_bootstrap(&list_url).await,
        }
    }

    async fn search_contacts(&self, query: &str) -> CoreResult<Vec<Contact>> {
        // CardDAV defines `addressbook-query` REPORT with `prop-filter`
        // that the server can execute, but implementations are
        // wildly inconsistent (iCloud rejects most non-trivial
        // queries with 403; Nextcloud handles them, Radicale
        // partially). The cheap, universally-correct alternative
        // is to read every book and filter client-side — the
        // listings are cached anyway, and a few hundred vCards is
        // a comfortable in-memory grep. Empty / whitespace queries
        // short-circuit so a stray keystroke doesn't trigger a
        // sync.
        let needle = query.trim().to_lowercase();
        if needle.is_empty() {
            return Ok(Vec::new());
        }
        let lists = self.list_contact_lists().await?;
        let mut out = Vec::new();
        for list in lists {
            // Per-list errors don't fail the whole search — same
            // tolerance pattern the calendar fan-out uses.
            let Ok(contacts) = self.get_contacts(&list.id).await else {
                continue;
            };
            for c in contacts {
                if c.matches(&needle) {
                    out.push(c);
                }
            }
        }
        Ok(out)
    }

    async fn create_contact(&self, list_id: &str, contact: NewContact) -> CoreResult<Contact> {
        let list_url =
            Url::parse(list_id).map_err(|err| CoreError::InvalidInput(err.to_string()))?;
        contacts::create_contact(&self.http, &list_url, contact, &self.credentials)
            .await
            .map_err(to_write_error)
    }

    async fn created_contact_id(&self, list_id: &str, key: &str) -> CoreResult<Option<String>> {
        let book = Url::parse(list_id).map_err(|err| CoreError::InvalidInput(err.to_string()))?;
        contacts::created_contact_id(&self.http, &book, key, &self.credentials)
            .await
            .map_err(to_core_error)
    }

    async fn update_contact(&self, contact: Contact) -> CoreResult<Contact> {
        contacts::update_contact(&self.http, contact, &self.credentials)
            .await
            .map_err(to_write_error)
    }

    async fn delete_contact(&self, contact: &ItemRef) -> CoreResult<()> {
        let book = collection_of(contact)?;
        let seen = contact.version.as_deref();
        contacts::delete_contact(&self.http, &book, &contact.id, seen, &self.credentials)
            .await
            .map_err(to_write_error)
    }

    async fn rename_contact_list(&self, list_id: &str, new_name: &str) -> CoreResult<()> {
        // Address book displayname rename is the same PROPPATCH
        // shape as calendars / task lists. iCloud rejects this
        // (read-only address books); other servers (Nextcloud,
        // Radicale) accept it. The override-aware command layer
        // falls back to a local rename on Unsupported, but we
        // surface server-side errors verbatim here so the user
        // sees the real reason.
        let url = Url::parse(list_id)
            .map_err(|e| CoreError::InvalidInput(format!("contact list id is not a URL: {e}")))?;
        calendars::proppatch_displayname(&self.http, &url, new_name, &self.credentials)
            .await
            .map_err(to_write_error)?;
        // Drop the contacts cache so the next listing sees the
        // new name. Calendars and tasks aren't affected.
        *self.contact_lists_cache.lock().expect("poison") = None;
        Ok(())
    }

    async fn get_contact_photo(
        &self,
        contact_id: &str,
    ) -> CoreResult<Option<cal_core::ContactPhoto>> {
        let base = self.contact_resource_base().await?;
        contacts::get_contact_photo(&self.http, &base, contact_id, &self.credentials)
            .await
            .map_err(to_core_error)
    }

    async fn whole_contact(&self, contact: &Contact) -> CoreResult<Option<Contact>> {
        if contact.members.is_none() {
            return Ok(None);
        }
        let book = Url::parse(&contact.list_id)
            .map_err(|e| CoreError::InvalidInput(format!("contact list id is not a URL: {e}")))?;
        let whole = contacts::whole_group(&self.http, &book, contact, &self.credentials).await;
        whole.map(Some).map_err(to_core_error)
    }

    async fn set_contact_photo(
        &self,
        contact: &ItemRef,
        photo: cal_core::ContactPhoto,
    ) -> CoreResult<()> {
        let book = collection_of(contact)?;
        contacts::set_contact_photo(&self.http, &book, &contact.id, photo, &self.credentials)
            .await
            .map_err(to_write_error)
    }

    async fn delete_contact_photo(&self, contact: &ItemRef) -> CoreResult<()> {
        let book = collection_of(contact)?;
        contacts::delete_contact_photo(&self.http, &book, &contact.id, &self.credentials)
            .await
            .map_err(to_write_error)
    }

    async fn invalidate_contacts_cache(&self) -> CoreResult<()> {
        // CardDAV's listing cache is the only stateful contact
        // cache the adapter holds — individual contact rows are
        // fetched per-request without an intermediate cache.
        *self.contact_lists_cache.lock().expect("poison") = None;
        Ok(())
    }
}

/// The collection an event or contact lies in: its calendar's or address book's
/// id is its URL.
fn collection_of(item: &ItemRef) -> CoreResult<Url> {
    Url::parse(&item.container_id)
        .map_err(|e| CoreError::InvalidInput(format!("container id is not a URL: {e}")))
}

#[cfg(test)]
mod write_refusal_tests {
    use super::*;

    /// A status with which the server turned the write down whole is a
    /// refusal (decision 144), a 429 a busy provider (270); a server failure
    /// and the named statuses keep their error. A 403 is a refusal only to a
    /// write: to a read it means the credentials, as a 401 does to both.
    #[test]
    fn a_write_the_server_turned_down_is_a_refusal() {
        assert_eq!(
            to_write_error(CaldavError::Busy {
                detail: cal_core::BusyDetail::TooManyRequests,
                retry_after: Some(std::time::Duration::from_secs(7)),
            })
            .message(),
            "provider-busy: http-429 wait=7"
        );
        assert_eq!(
            to_write_error(CaldavError::Busy {
                detail: cal_core::BusyDetail::TooManyRequests,
                retry_after: None,
            })
            .message(),
            "provider-busy: http-429"
        );
        for status in [400, 403, 413, 415, 422, 507] {
            let core = to_write_error(CaldavError::Http {
                status,
                message: "no".into(),
            });
            assert_eq!(
                (core.code(), core.message()),
                (
                    "forbidden",
                    format!("server-refused: HTTP {status}").as_str()
                )
            );
            assert_eq!(core.refusal(), Some(cal_core::WriteRefusal::ServerRefused));
        }
        let http = |status| CaldavError::Http {
            status,
            message: "no".into(),
        };
        assert!(matches!(to_write_error(http(500)), CoreError::Protocol(_)));
        assert!(matches!(to_write_error(http(412)), CoreError::Conflict(_)));
        assert!(matches!(
            to_write_error(http(401)),
            CoreError::Authentication(_)
        ));
        assert!(matches!(
            to_core_error(http(403)),
            CoreError::Authentication(_)
        ));
        assert!(matches!(
            to_write_error(CaldavError::Network("reset".into())),
            CoreError::Network(_)
        ));
    }

    /// A server that could not be reached was sent nothing, and says so to the
    /// core; one whose answer was lost, or that failed, may have saved it.
    #[test]
    fn only_a_write_that_went_out_may_have_landed() {
        let unreached = CaldavError::Unreached("refused".into());
        assert!(!may_have_landed(&unreached));
        assert_eq!(
            to_write_error(unreached).to_write_error().class,
            cal_core::ErrorClass::Unreached
        );
        let http = |status| CaldavError::Http {
            status,
            message: "no".into(),
        };
        assert!(may_have_landed(&CaldavError::Network("reset".into())));
        assert!(may_have_landed(&http(503)));
        assert!(!may_have_landed(&http(403)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{AuthKind, CaldavAccountConfig};
    use mockito::Server;

    /// The wait an error names, in whole seconds.
    fn wait_of(err: &CoreError) -> Option<u64> {
        err.provider_wait().map(|wait| wait.as_secs())
    }

    const PRINCIPAL_RESPONSE: &str = r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:">
  <d:response>
    <d:href>/</d:href>
    <d:propstat>
      <d:prop>
        <d:current-user-principal>
          <d:href>/principals/users/alice/</d:href>
        </d:current-user-principal>
      </d:prop>
      <d:status>HTTP/1.1 200 OK</d:status>
    </d:propstat>
  </d:response>
</d:multistatus>"#;

    const HOME_SET_RESPONSE: &str = r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:response>
    <d:href>/principals/users/alice/</d:href>
    <d:propstat>
      <d:prop>
        <c:calendar-home-set>
          <d:href>/calendars/alice/</d:href>
        </c:calendar-home-set>
      </d:prop>
      <d:status>HTTP/1.1 200 OK</d:status>
    </d:propstat>
  </d:response>
</d:multistatus>"#;

    #[tokio::test]
    async fn discover_caches_after_first_call() {
        let mut server = Server::new_async().await;
        let _wk = server
            .mock("GET", "/.well-known/caldav")
            .with_status(404)
            .create_async()
            .await;
        // Expect exactly one PROPFIND per phase — second discover()
        // call must hit the cache, not the wire.
        let _principal = server
            .mock("PROPFIND", "/")
            .with_status(207)
            .with_body(PRINCIPAL_RESPONSE)
            .expect(1)
            .create_async()
            .await;
        let _home = server
            .mock("PROPFIND", "/principals/users/alice/")
            .with_status(207)
            .with_body(HOME_SET_RESPONSE)
            .expect(1)
            .create_async()
            .await;

        let adapter = CaldavAdapter::new(
            Credentials::new(
                CaldavAccountConfig {
                    server_url: server.url(),
                    username: "alice".into(),
                    auth_kind: AuthKind::Basic,
                },
                "hunter2".into(),
            ),
            Some(Duration::from_secs(3)),
        )
        .unwrap();

        let first = adapter.discover().await.unwrap();
        let second = adapter.discover().await.unwrap();
        assert_eq!(first.calendar_home_url, second.calendar_home_url);
        assert!(adapter.cached_calendar_home().is_some());
    }

    /// A well-known probe a busy server turned away — 429, or 503 with
    /// Retry-After — ends discovery as busy: the base-URL fallback would run
    /// discovery somewhere the server never pointed to (decision 270).
    #[tokio::test]
    async fn a_busy_well_known_probe_starts_no_fallback() {
        for (status, wait, named) in [
            (429, None, None),
            (429, Some("12"), Some(12)),
            (503, Some("30"), Some(30)),
        ] {
            let mut server = Server::new_async().await;
            let mut probe = server
                .mock("GET", "/.well-known/caldav")
                .with_status(status);
            if let Some(wait) = wait {
                probe = probe.with_header("retry-after", wait);
            }
            probe.create_async().await;
            let fallback = server.mock("PROPFIND", "/").expect(0).create_async().await;
            let adapter = build_adapter(&server);
            let err = adapter.discover().await.unwrap_err();
            assert!(busy_detail(&err).is_some(), "{status}: {err:?}");
            assert_eq!(wait_of(&to_core_error(err)), named, "{status}");
            fallback.assert_async().await;
        }
    }

    /// A scheduling probe a busy server turned away is no answer about the
    /// server: never cached as "does not schedule", it is asked again, and
    /// says busy (decision 270).
    #[tokio::test]
    async fn a_busy_scheduling_probe_is_asked_again_and_says_busy() {
        let mut server = Server::new_async().await;
        server
            .mock("GET", "/.well-known/caldav")
            .with_status(404)
            .create_async()
            .await;
        server
            .mock("PROPFIND", "/")
            .with_status(207)
            .with_body(PRINCIPAL_RESPONSE)
            .create_async()
            .await;
        server
            .mock("PROPFIND", "/principals/users/alice/")
            .match_body(mockito::Matcher::Regex("calendar-home-set".into()))
            .with_status(207)
            .with_body(HOME_SET_RESPONSE)
            .create_async()
            .await;
        let busy = server
            .mock("PROPFIND", "/principals/users/alice/")
            .match_body(mockito::Matcher::Regex("schedule-outbox-URL".into()))
            .with_status(429)
            .with_header("retry-after", "45")
            .expect(2)
            .create_async()
            .await;
        let adapter = build_adapter(&server);
        assert!(adapter.discover().await.unwrap().scheduling_probe_failed);
        let err = adapter.own_identity().await.unwrap_err();
        assert!(err.is_provider_busy(), "{err:?}");
        assert_eq!(
            wait_of(&err),
            Some(45),
            "the probe asked again names its wait"
        );
        assert_eq!(
            err.busy().map(|busy| busy.reach),
            Some(cal_core::BusyReach::Family)
        );
        busy.assert_async().await;
    }

    /// A busy answer to a home-set probe is no answer about that side: never
    /// cached as an account without calendars, the listing says busy
    /// (decision 270).
    #[tokio::test]
    async fn a_busy_home_set_probe_is_no_empty_account() {
        let mut server = Server::new_async().await;
        server
            .mock("GET", "/.well-known/caldav")
            .with_status(404)
            .create_async()
            .await;
        server
            .mock("PROPFIND", "/")
            .with_status(207)
            .with_body(PRINCIPAL_RESPONSE)
            .create_async()
            .await;
        server
            .mock("PROPFIND", "/principals/users/alice/")
            .match_body(mockito::Matcher::Regex("calendar-home-set".into()))
            .with_status(429)
            .with_header("retry-after", "15")
            .create_async()
            .await;
        let adapter = build_adapter(&server);
        let err = adapter.list_calendars().await.unwrap_err();
        assert!(err.is_provider_busy(), "{err:?}");
        assert_eq!(wait_of(&err), Some(15));
        assert!(adapter.cached_calendar_home().is_none());
    }

    /// A home-set probe the server failed to answer is no answer about that
    /// side. Taken for "no calendars", a delete said for certain that the
    /// event was gone, and the account's calendars emptied. It is asked again
    /// when the calendars are needed, and the other side goes on.
    #[tokio::test]
    async fn a_failed_home_set_probe_is_asked_again() {
        let mut server = Server::new_async().await;
        server
            .mock("GET", "/.well-known/caldav")
            .with_status(404)
            .create_async()
            .await;
        server
            .mock("PROPFIND", "/")
            .with_status(207)
            .with_body(PRINCIPAL_RESPONSE)
            .create_async()
            .await;
        let contacts = r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:" xmlns:card="urn:ietf:params:xml:ns:carddav">
  <d:response>
    <d:href>/principals/users/alice/</d:href>
    <d:propstat>
      <d:prop>
        <card:addressbook-home-set><d:href>/addressbooks/alice/</d:href></card:addressbook-home-set>
      </d:prop>
      <d:status>HTTP/1.1 200 OK</d:status>
    </d:propstat>
  </d:response>
</d:multistatus>"#;
        server
            .mock("PROPFIND", "/principals/users/alice/")
            .match_body(mockito::Matcher::Regex("addressbook-home-set".into()))
            .with_status(207)
            .with_body(contacts)
            .create_async()
            .await;
        let failing = server
            .mock("PROPFIND", "/principals/users/alice/")
            .match_body(mockito::Matcher::Regex("calendar-home-set".into()))
            .with_status(500)
            .create_async()
            .await;

        let adapter = build_adapter(&server);
        for err in [
            adapter.delete_task("t@aperio").await,
            adapter.list_calendars().await.map(drop),
            adapter.list_task_lists().await.map(drop),
        ] {
            let err = err.unwrap_err();
            assert_eq!(err.class(), cal_core::ErrorClass::Protocol, "{err:?}");
        }
        let found = adapter.discover_contacts().await.unwrap();
        assert!(found.addressbook_home_url.is_some());
        failing.remove_async().await;

        let answering = server
            .mock("PROPFIND", "/principals/users/alice/")
            .match_body(mockito::Matcher::Regex("calendar-home-set".into()))
            .with_status(207)
            .with_body(HOME_SET_RESPONSE)
            .expect(1)
            .create_async()
            .await;
        for _ in 0..2 {
            let found = adapter.discover_calendars().await.unwrap();
            assert!(found.calendar_home_url.is_some());
            // Taken over without losing the other side.
            assert!(found.addressbook_home_url.is_some());
        }
        answering.assert_async().await;
    }

    /// What a delete reads to find its way says nothing about the task: a
    /// discovery the server does not know is no "not found" of its own, which
    /// a delete takes for done.
    #[tokio::test]
    async fn a_discovery_not_found_is_not_the_tasks() {
        let mut server = Server::new_async().await;
        server
            .mock("GET", mockito::Matcher::Any)
            .with_status(404)
            .create_async()
            .await;
        server
            .mock("PROPFIND", mockito::Matcher::Any)
            .with_status(404)
            .create_async()
            .await;
        let adapter = build_adapter(&server);
        let err = adapter.delete_task("t@aperio").await.unwrap_err();
        assert_eq!(err.class(), cal_core::ErrorClass::Protocol, "{err:?}");
    }

    /// An event or contact is looked for in the calendar or book it was seen in,
    /// and nowhere else: the server is not even asked which others there are. A
    /// bare id is a name in that collection; the same one in another is somebody
    /// else's.
    #[tokio::test]
    async fn only_the_collection_named_is_asked() {
        let mut server = Server::new_async().await;
        let other = server
            .mock("PROPFIND", mockito::Matcher::Any)
            .expect(0)
            .create_async()
            .await;
        let event = server
            .mock("DELETE", "/calendars/alice/work/ev%40aperio.ics")
            .with_status(404)
            .expect(1)
            .create_async()
            .await;
        let read = server
            .mock("GET", "/calendars/alice/work/ev%40aperio.ics")
            .with_status(404)
            .expect(1)
            .create_async()
            .await;
        let contact = server
            .mock("DELETE", "/contacts/alice/book/c%40aperio.vcf")
            .with_status(204)
            .expect(1)
            .create_async()
            .await;
        let adapter = build_adapter(&server);
        let work = format!("{}/calendars/alice/work/", server.url());
        let event_ref = ItemRef::new(work, "ev@aperio");
        let slot = "2026-12-14T09:00:00Z".parse().unwrap();
        for err in [
            adapter.delete_event(&event_ref, false).await,
            adapter.add_event_exdate(&event_ref, slot, false).await,
        ] {
            let err = err.unwrap_err();
            assert!(matches!(err, CoreError::NotFound(_)), "{err:?}");
        }
        let book = format!("{}/contacts/alice/book/", server.url());
        let contact_ref = ItemRef::new(book, "c@aperio");
        adapter.delete_contact(&contact_ref).await.unwrap();
        event.assert_async().await;
        read.assert_async().await;
        contact.assert_async().await;
        other.assert_async().await;
    }

    /// A new meeting whose guests the server is to invite needs the account's
    /// addresses. While they cannot be read it is not created: it would stand
    /// without its guests, and nobody would know. One that names no guests
    /// goes ahead.
    #[tokio::test]
    async fn a_failed_scheduling_probe_stops_only_a_write_that_invites() {
        let mut server = Server::new_async().await;
        server
            .mock("GET", "/.well-known/caldav")
            .with_status(404)
            .create_async()
            .await;
        server
            .mock("PROPFIND", "/")
            .with_status(207)
            .with_body(PRINCIPAL_RESPONSE)
            .create_async()
            .await;
        server
            .mock("PROPFIND", "/principals/users/alice/")
            .match_body(mockito::Matcher::Regex("calendar-home-set".into()))
            .with_status(207)
            .with_body(HOME_SET_RESPONSE)
            .create_async()
            .await;
        server
            .mock("PROPFIND", "/principals/users/alice/")
            .match_body(mockito::Matcher::Regex("schedule-outbox-URL".into()))
            .with_status(500)
            .create_async()
            .await;
        let put = server
            .mock("PUT", mockito::Matcher::Any)
            .with_status(201)
            .expect(2)
            .create_async()
            .await;
        let adapter = build_adapter(&server);
        let calendar = format!("{}/calendars/alice/work/", server.url());
        // Nothing was sent, and it says so; asked again later it may go through.
        let refused = |err: CoreError| {
            assert_eq!(err.class(), cal_core::ErrorClass::Unreached, "{err:?}");
            let refusal = Some(cal_core::WriteRefusal::IdentityUnknown);
            assert_eq!(err.refusal(), refusal, "{err:?}");
            assert!(err.never_landed(), "{err:?}");
        };
        let event = |guests: &[&str]| -> NewEvent {
            serde_json::from_value(serde_json::json!({
                "title": "Planning", "description": null, "location": null,
                "start": "2026-06-20T09:00:00Z", "end": "2026-06-20T09:30:00Z",
                "all_day": false, "recurrence": null, "color_label": null,
                "reminders": [], "sound": null, "send_invitations": true,
                "attendees": guests
            }))
            .unwrap()
        };
        let err = adapter
            .create_event(&calendar, event(&["bob@example.com"]))
            .await
            .unwrap_err();
        refused(err);
        let created = adapter.create_event(&calendar, event(&[])).await.unwrap();
        // Guests invited by file are nothing the server is told about.
        let mut by_file = event(&["bob@example.com"]);
        by_file.send_invitations = false;
        by_file.invites_by_file = true;
        let by_file = adapter.create_event(&calendar, by_file).await.unwrap();
        assert_eq!(by_file.attendees, ["bob@example.com"]);

        // The same for guests a plain event gets later.
        let mut invited = created;
        invited.attendees = vec!["bob@example.com".into()];
        invited.send_invitations = true;
        refused(adapter.update_event(invited).await.unwrap_err());

        // An answer waits for the address as well; the server did not say that
        // there is none.
        let accepted = AttendeeStatus::Accepted;
        let meeting = ItemRef::new(&calendar, "/calendars/alice/work/m.ics|m");
        let answer = adapter.respond_to_event(&meeting, accepted, true);
        refused(answer.await.unwrap_err());
        let answer = adapter.record_guest_answer(&by_file, "bob@example.com", accepted, None);
        refused(answer.await.unwrap_err());
        put.assert_async().await;
    }

    /// A new event needs the account's addresses to keep its invitees: a
    /// scheduling probe the server is still too busy to answer stops the
    /// save as busy, and nothing is written (decision 270).
    #[tokio::test]
    async fn a_busy_scheduling_probe_stops_a_write() {
        let mut server = Server::new_async().await;
        server
            .mock("GET", "/.well-known/caldav")
            .with_status(404)
            .create_async()
            .await;
        server
            .mock("PROPFIND", "/")
            .with_status(207)
            .with_body(PRINCIPAL_RESPONSE)
            .create_async()
            .await;
        server
            .mock("PROPFIND", "/principals/users/alice/")
            .match_body(mockito::Matcher::Regex("calendar-home-set".into()))
            .with_status(207)
            .with_body(HOME_SET_RESPONSE)
            .create_async()
            .await;
        server
            .mock("PROPFIND", "/principals/users/alice/")
            .match_body(mockito::Matcher::Regex("schedule-outbox-URL".into()))
            .with_status(429)
            .with_header("retry-after", "45")
            .create_async()
            .await;
        let put = server
            .mock("PUT", mockito::Matcher::Any)
            .expect(0)
            .create_async()
            .await;
        let adapter = build_adapter(&server);
        let event: NewEvent = serde_json::from_value(serde_json::json!({
            "title": "Planning", "description": null, "location": null,
            "start": "2026-06-20T09:00:00Z", "end": "2026-06-20T09:30:00Z",
            "all_day": false, "recurrence": null, "color_label": null,
            "reminders": [], "sound": null,
            "attendees": ["bob@example.com"]
        }))
        .unwrap();
        let calendar = format!("{}/calendars/alice/work/", server.url());
        let err = adapter.create_event(&calendar, event).await.unwrap_err();
        assert!(err.is_provider_busy(), "{err:?}");
        assert_eq!(wait_of(&err), Some(45));
        put.assert_async().await;
    }

    /// A delta a busy server turned away starts no full read: the bootstrap
    /// would meet the same throttle (decision 270).
    #[tokio::test]
    async fn a_busy_delta_starts_no_bootstrap() {
        let mut server = Server::new_async().await;
        // The wait named as a date, measured against the device clock.
        let started = std::time::Instant::now();
        let until = (chrono::Utc::now() + chrono::Duration::minutes(2)).to_rfc2822();
        server
            .mock("REPORT", "/calendars/alice/work/")
            .with_status(429)
            .with_header("retry-after", &until)
            .create_async()
            .await;
        let bootstrap = server
            .mock("PROPFIND", "/calendars/alice/work/")
            .expect(0)
            .create_async()
            .await;
        let adapter = build_adapter(&server);
        let range = DateRange::new(chrono::Utc::now(), chrono::Utc::now());
        let err = adapter
            .get_events_delta(
                &format!("{}/calendars/alice/work/", server.url()),
                range,
                Some(&events_token("sync:tok-1")),
            )
            .await
            .unwrap_err();
        assert!(err.is_provider_busy(), "{err:?}");
        let wait = wait_of(&err).expect("a wait");
        // Less by however long the machine took to get here.
        let least = 119 - started.elapsed().as_secs();
        assert!((least..=120).contains(&wait), "{wait}");
        bootstrap.assert_async().await;
    }

    /// A bootstrap whose sync-token read a busy server turned away ends
    /// there: taken as "no sync-token support", the collection would go on
    /// the CTag path for good (decision 270).
    #[tokio::test]
    async fn a_busy_sync_token_read_ends_the_bootstrap() {
        let mut server = Server::new_async().await;
        // The enumeration answers with an empty calendar: nothing to fetch.
        server
            .mock("PROPFIND", "/calendars/alice/work/")
            .match_body(mockito::Matcher::Regex("getetag".into()))
            .with_status(207)
            .with_body(r#"<?xml version="1.0"?><d:multistatus xmlns:d="DAV:"/>"#)
            .create_async()
            .await;
        server
            .mock("PROPFIND", "/calendars/alice/work/")
            .match_body(mockito::Matcher::Regex("sync-token".into()))
            .with_status(429)
            .with_header("retry-after", "20")
            .create_async()
            .await;
        let ctag = server
            .mock("PROPFIND", "/calendars/alice/work/")
            .match_body(mockito::Matcher::Regex("getctag".into()))
            .with_status(207)
            .expect(0)
            .create_async()
            .await;
        let adapter = build_adapter(&server);
        let range = DateRange::new(chrono::Utc::now(), chrono::Utc::now());
        let err = adapter
            .get_events_delta(
                &format!("{}/calendars/alice/work/", server.url()),
                range,
                None,
            )
            .await
            .unwrap_err();
        assert!(err.is_provider_busy(), "{err:?}");
        assert_eq!(wait_of(&err), Some(20));
        ctag.assert_async().await;
    }

    /// A multiget a busy server turned away is not asked again one resource
    /// at a time: no resource is at fault (decision 270).
    #[tokio::test]
    async fn a_busy_multiget_is_not_asked_resource_by_resource() {
        let mut server = Server::new_async().await;
        let changed = r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:">
  <d:response><d:href>/calendars/alice/work/a.ics</d:href><d:propstat><d:prop><d:getetag>"1"</d:getetag></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>
  <d:response><d:href>/calendars/alice/work/b.ics</d:href><d:propstat><d:prop><d:getetag>"2"</d:getetag></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>
  <d:sync-token>tok-2</d:sync-token>
</d:multistatus>"#;
        server
            .mock("REPORT", "/calendars/alice/work/")
            .match_body(mockito::Matcher::Regex("sync-collection".into()))
            .with_status(207)
            .with_body(changed)
            .create_async()
            .await;
        let multiget = server
            .mock("REPORT", "/calendars/alice/work/")
            .match_body(mockito::Matcher::Regex("calendar-multiget".into()))
            .with_status(429)
            .with_header("retry-after", "25")
            .expect(1)
            .create_async()
            .await;
        let adapter = build_adapter(&server);
        let range = DateRange::new(chrono::Utc::now(), chrono::Utc::now());
        let err = adapter
            .get_events_delta(
                &format!("{}/calendars/alice/work/", server.url()),
                range,
                Some(&events_token("sync:tok-1")),
            )
            .await
            .unwrap_err();
        assert!(err.is_provider_busy(), "{err:?}");
        assert_eq!(wait_of(&err), Some(25));
        multiget.assert_async().await;
    }

    /// A read answered 503 with `Retry-After` is a busy server, with the
    /// wait it names; one it names as zero, as a time past or in words is
    /// still busy, with no wait. Without the header, the 503 says nothing
    /// either way. A 429 is busy with or without one.
    #[tokio::test]
    async fn a_read_503_with_a_wait_is_busy() {
        let past = (chrono::Utc::now() - chrono::Duration::minutes(5)).to_rfc2822();
        for (status, header, said) in [
            (503, Some("30"), Some("provider-busy: http-503 wait=30")),
            (503, Some("0"), Some("provider-busy: http-503")),
            (503, Some("soon"), Some("provider-busy: http-503")),
            (503, Some(past.as_str()), Some("provider-busy: http-503")),
            (503, None, None),
            (429, None, Some("provider-busy: http-429")),
            (429, Some("90"), Some("provider-busy: http-429 wait=90")),
        ] {
            let mut server = Server::new_async().await;
            let mut report = server
                .mock("REPORT", "/calendars/alice/work/")
                .with_status(status);
            if let Some(header) = header {
                report = report.with_header("retry-after", header);
            }
            report.create_async().await;
            let adapter = build_adapter(&server);
            let range = DateRange::new(chrono::Utc::now(), chrono::Utc::now());
            let err = adapter
                .get_events_delta(
                    &format!("{}/calendars/alice/work/", server.url()),
                    range,
                    Some(&events_token("sync:tok-1")),
                )
                .await
                .unwrap_err();
            match said {
                Some(said) => {
                    assert_eq!(err.message(), said, "{status} {header:?}");
                    // Calendars and contacts may sit on servers of their own.
                    assert_eq!(
                        err.busy().map(|busy| busy.reach),
                        Some(cal_core::BusyReach::Family)
                    );
                }
                None => {
                    assert!(!err.is_provider_busy(), "{status} {header:?}: {err:?}");
                    assert_eq!(err.provider_wait(), None);
                }
            }
        }
    }

    /// A scheduling probe that failed on a server error leaves the account's
    /// addresses unknown. Asking for them repeats the probe; while it keeps
    /// failing the read fails (the host keeps its cache rather than storing
    /// a guess), and once it answers, every address it names is kept.
    #[tokio::test]
    async fn a_failed_scheduling_probe_is_asked_again() {
        let mut server = Server::new_async().await;
        server
            .mock("GET", "/.well-known/caldav")
            .with_status(404)
            .create_async()
            .await;
        server
            .mock("PROPFIND", "/")
            .with_status(207)
            .with_body(PRINCIPAL_RESPONSE)
            .create_async()
            .await;
        server
            .mock("PROPFIND", "/principals/users/alice/")
            .match_body(mockito::Matcher::Regex("calendar-home-set".into()))
            .with_status(207)
            .with_body(HOME_SET_RESPONSE)
            .create_async()
            .await;
        let failing = server
            .mock("PROPFIND", "/principals/users/alice/")
            .match_body(mockito::Matcher::Regex("schedule-outbox-URL".into()))
            .with_status(503)
            .expect(2)
            .create_async()
            .await;

        let adapter = build_adapter(&server);
        assert!(adapter.discover().await.unwrap().scheduling_probe_failed);
        let err = adapter.own_identity().await.unwrap_err();
        assert_eq!(err.class(), cal_core::ErrorClass::Unreached, "{err:?}");
        failing.assert_async().await;
        failing.remove_async().await;

        let answer = r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:response>
    <d:href>/principals/users/alice/</d:href>
    <d:propstat>
      <d:prop>
        <c:calendar-user-address-set>
          <d:href>mailto:alice@me.com</d:href>
          <d:href>mailto:alice@icloud.com</d:href>
        </c:calendar-user-address-set>
        <c:schedule-outbox-URL><d:href>/calendars/alice/outbox/</d:href></c:schedule-outbox-URL>
      </d:prop>
      <d:status>HTTP/1.1 200 OK</d:status>
    </d:propstat>
  </d:response>
</d:multistatus>"#;
        server
            .mock("PROPFIND", "/principals/users/alice/")
            .match_body(mockito::Matcher::Regex("schedule-outbox-URL".into()))
            .with_status(207)
            .with_body(answer)
            .expect(1)
            .create_async()
            .await;
        let own = adapter.own_identity().await.unwrap();
        assert_eq!(own.mail_addresses(), ["alice@me.com", "alice@icloud.com"]);
        let kept = adapter.discover().await.unwrap();
        assert!(!kept.scheduling_probe_failed);
        assert!(kept.supports_scheduling);
        // Kept: asking again needs no request.
        assert_eq!(adapter.own_identity().await.unwrap(), own);
    }

    #[test]
    fn supports_event_color_is_false_only_for_icloud() {
        let mk = |url: &str| {
            CaldavAdapter::new(
                Credentials::new(
                    CaldavAccountConfig {
                        server_url: url.into(),
                        username: "alice".into(),
                        auth_kind: AuthKind::Basic,
                    },
                    "hunter2".into(),
                ),
                Some(Duration::from_secs(3)),
            )
            .unwrap()
        };
        // iCloud auto-schedules — a COLOR-bearing PUT would email attendees,
        // so it keeps the host-local override (Stage 1).
        assert!(!mk("https://caldav.icloud.com/123/calendars/").supports_event_color());
        // Generic CalDAV servers round-trip RFC 7986 COLOR natively.
        assert!(mk("https://cloud.example.com/remote.php/dav").supports_event_color());
        assert!(mk("https://radicale.example.org/").supports_event_color());
    }

    /// Minimal PROPFIND-on-home-set response: one VEVENT-capable
    /// calendar at `/calendars/alice/work/`. Enough for the cache /
    /// invalidation tests below.
    const HOME_LISTING_RESPONSE: &str = r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:response>
    <d:href>/calendars/alice/work/</d:href>
    <d:propstat><d:prop>
      <d:displayname>Work</d:displayname>
      <d:resourcetype><d:collection/><c:calendar/></d:resourcetype>
      <c:supported-calendar-component-set>
        <c:comp name="VEVENT"/>
      </c:supported-calendar-component-set>
    </d:prop></d:propstat>
  </d:response>
</d:multistatus>"#;

    /// An events token as this device mints it: `inner` behind the front that
    /// names the device's zone and the reading rule (F5, 4c).
    fn events_token(inner: &str) -> String {
        format!(
            "{}{inner}",
            CaldavAdapter::events_token_front(zone_definitions::device_zone())
        )
    }

    fn build_adapter(server: &Server) -> CaldavAdapter {
        CaldavAdapter::new(
            Credentials::new(
                CaldavAccountConfig {
                    server_url: server.url(),
                    username: "alice".into(),
                    auth_kind: AuthKind::Basic,
                },
                "hunter2".into(),
            ),
            Some(Duration::from_secs(3)),
        )
        .unwrap()
    }

    async fn mock_discovery_chain(server: &mut Server) {
        server
            .mock("GET", "/.well-known/caldav")
            .with_status(404)
            .create_async()
            .await;
        server
            .mock("PROPFIND", "/")
            .with_status(207)
            .with_body(PRINCIPAL_RESPONSE)
            .create_async()
            .await;
        server
            .mock("PROPFIND", "/principals/users/alice/")
            .with_status(207)
            .with_body(HOME_SET_RESPONSE)
            .create_async()
            .await;
    }

    #[tokio::test]
    async fn list_calendars_uses_the_listing_cache() {
        let mut server = Server::new_async().await;
        mock_discovery_chain(&mut server).await;
        // Only ONE PROPFIND on the calendar-home is expected — the
        // second `list_calendars` must serve from the cache.
        let m = server
            .mock("PROPFIND", "/calendars/alice/")
            .with_status(207)
            .with_body(HOME_LISTING_RESPONSE)
            .expect(1)
            .create_async()
            .await;

        let adapter = build_adapter(&server);
        let first = adapter.list_calendars().await.unwrap();
        let second = adapter.list_calendars().await.unwrap();
        assert_eq!(first.len(), 1);
        assert_eq!(first.len(), second.len());
        assert_eq!(first[0].name, "Work");
        m.assert_async().await;
    }

    /// A calendar on a scheduling server says both things about a meeting's
    /// people: the server mails them about every change the account makes as
    /// organizer (76a), and it takes only this account's own changes on a
    /// meeting somebody else organizes (77a). A server without scheduling
    /// says neither.
    #[tokio::test]
    async fn a_scheduling_server_says_an_invitation_is_read_only() {
        let scheduling = r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:response>
    <d:href>/principals/users/alice/</d:href>
    <d:propstat>
      <d:prop>
        <c:calendar-user-address-set>
          <d:href>mailto:alice@me.com</d:href>
        </c:calendar-user-address-set>
        <c:schedule-outbox-URL><d:href>/calendars/alice/outbox/</d:href></c:schedule-outbox-URL>
      </d:prop>
      <d:status>HTTP/1.1 200 OK</d:status>
    </d:propstat>
  </d:response>
</d:multistatus>"#;
        for (scheduler, expected) in [(Some(scheduling), true), (None, false)] {
            let mut server = Server::new_async().await;
            server
                .mock("GET", "/.well-known/caldav")
                .with_status(404)
                .create_async()
                .await;
            server
                .mock("PROPFIND", "/")
                .with_status(207)
                .with_body(PRINCIPAL_RESPONSE)
                .create_async()
                .await;
            server
                .mock("PROPFIND", "/principals/users/alice/")
                .match_body(mockito::Matcher::Regex("calendar-home-set".into()))
                .with_status(207)
                .with_body(HOME_SET_RESPONSE)
                .create_async()
                .await;
            server
                .mock("PROPFIND", "/principals/users/alice/")
                .match_body(mockito::Matcher::Regex("schedule-outbox-URL".into()))
                .with_status(207)
                .with_body(scheduler.unwrap_or(HOME_SET_RESPONSE))
                .create_async()
                .await;
            server
                .mock("PROPFIND", "/calendars/alice/")
                .with_status(207)
                .with_body(HOME_LISTING_RESPONSE)
                .create_async()
                .await;

            let calendars = build_adapter(&server).list_calendars().await.unwrap();
            assert_eq!(calendars.len(), 1);
            assert_eq!(calendars[0].invitations_reply_only, expected);
            assert_eq!(calendars[0].always_notifies_attendees, expected);
        }
    }

    /// Moving a changed occurrence to another calendar deletes it from the
    /// source by its override id. That id's resource is the whole series, so a
    /// DELETE of it took every occurrence along.
    #[tokio::test]
    async fn deleting_an_override_skips_its_slot_and_keeps_the_series() {
        let mut server = Server::new_async().await;
        server
            .mock("GET", "/calendars/alice/work/series.ics")
            .with_status(200)
            .with_header("etag", "\"server-etag\"")
            .with_body(
                "BEGIN:VCALENDAR\r\nVERSION:2.0\r\n\
BEGIN:VEVENT\r\nUID:series-1\r\nDTSTART:20260608T070000Z\r\nDTEND:20260608T073000Z\r\n\
RRULE:FREQ=WEEKLY;BYDAY=MO\r\nSUMMARY:Weekly sync\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:series-1\r\nRECURRENCE-ID:20260615T070000Z\r\n\
DTSTART:20260618T120000Z\r\nDTEND:20260618T123000Z\r\nSUMMARY:Moved far\r\nEND:VEVENT\r\n\
END:VCALENDAR\r\n",
            )
            .create_async()
            .await;
        let put = server
            .mock("PUT", "/calendars/alice/work/series.ics")
            .match_body(mockito::Matcher::AllOf(vec![
                mockito::Matcher::Regex("RRULE:FREQ=WEEKLY;BYDAY=MO".into()),
                mockito::Matcher::Regex("EXDATE:20260615T070000Z".into()),
            ]))
            .with_status(204)
            .create_async()
            .await;
        let delete = server
            .mock("DELETE", mockito::Matcher::Any)
            .expect(0)
            .create_async()
            .await;

        let adapter = build_adapter(&server);
        let occurrence = ItemRef::new(
            format!("{}/calendars/alice/work/", server.url()),
            "/calendars/alice/work/series.ics|series-1::rid::2026-06-15T07:00:00Z",
        );
        adapter.delete_event(&occurrence, false).await.unwrap();
        put.assert_async().await;
        delete.assert_async().await;
    }

    /// A series an earlier try made is whole: it is read, and nothing is written. One that
    /// is gone is not made once more.
    #[tokio::test]
    async fn a_series_an_earlier_try_made_is_only_read() {
        let mut server = Server::new_async().await;
        mock_discovery_chain(&mut server).await;
        let resource = "/calendars/alice/work/series-1.ics";
        let there = server
            .mock("GET", resource)
            .with_status(200)
            .with_header("etag", "\"server-etag\"")
            .with_body(
                "BEGIN:VCALENDAR\r\nVERSION:2.0\r\n\
BEGIN:VEVENT\r\nUID:series-1\r\nDTSTART:20260608T070000Z\r\nDTEND:20260608T073000Z\r\n\
RRULE:FREQ=WEEKLY;BYDAY=MO\r\nEXDATE:20260615T070000Z\r\nSUMMARY:Weekly sync\r\n\
END:VEVENT\r\nEND:VCALENDAR\r\n",
            )
            .create_async()
            .await;
        let written = server.mock("PUT", mockito::Matcher::Any).expect(0);
        let written = written.create_async().await;

        let adapter = build_adapter(&server);
        let calendar = format!("{}/calendars/alice/work/", server.url());
        let id = format!("{resource}|series-1");
        let new = serde_json::json!({
            "title": "Weekly sync", "start": "2026-06-08T07:00:00Z",
            "end": "2026-06-08T07:30:00Z", "all_day": false,
            "recurrence": { "rrule": "FREQ=WEEKLY;BYDAY=MO", "exceptions": [] },
            "reminders": [], "attendees": [], "key": "series-1", "resumes": id,
        });
        let new: NewEvent = serde_json::from_value(new).unwrap();
        let event = adapter.create_event(&calendar, new.clone()).await.unwrap();
        assert_eq!((event.id, event.title), (id, "Weekly sync".to_owned()));
        assert_eq!(event.recurrence.unwrap().exceptions.len(), 1);

        there.remove_async().await;
        let gone = server.mock("GET", resource).with_status(404);
        gone.create_async().await;
        let err = adapter.create_event(&calendar, new).await.unwrap_err();
        assert!(matches!(err, CoreError::NotFound(_)), "{err}");
        written.assert_async().await;
    }

    #[tokio::test]
    async fn invalidate_listing_caches_forces_a_fresh_propfind() {
        let mut server = Server::new_async().await;
        mock_discovery_chain(&mut server).await;
        // Two PROPFINDs expected: one before invalidate, one after.
        let m = server
            .mock("PROPFIND", "/calendars/alice/")
            .with_status(207)
            .with_body(HOME_LISTING_RESPONSE)
            .expect(2)
            .create_async()
            .await;

        let adapter = build_adapter(&server);
        adapter.list_calendars().await.unwrap();
        adapter.invalidate_listing_caches();
        adapter.list_calendars().await.unwrap();
        m.assert_async().await;
    }

    #[tokio::test]
    async fn zero_ttl_bypasses_the_cache_on_every_call() {
        let mut server = Server::new_async().await;
        mock_discovery_chain(&mut server).await;
        // TTL=0 ⇒ every call walks the network.
        let m = server
            .mock("PROPFIND", "/calendars/alice/")
            .with_status(207)
            .with_body(HOME_LISTING_RESPONSE)
            .expect(2)
            .create_async()
            .await;

        let adapter = build_adapter(&server).with_listing_ttl(Duration::ZERO);
        adapter.list_calendars().await.unwrap();
        adapter.list_calendars().await.unwrap();
        m.assert_async().await;
    }

    // A CTag-only server's PROPFIND body: the collection carries the
    // CTag (for the gate + token), and a member resource carries a
    // getetag (for the Depth-1 bootstrap enumeration). The collection's
    // own trailing-slash href is filtered out of the resource list.
    const CTAG_RESPONSE: &str = r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:" xmlns:cs="http://calendarserver.org/ns/">
  <d:response>
    <d:href>/calendars/alice/work/</d:href>
    <d:propstat><d:prop><cs:getctag>v1</cs:getctag></d:prop>
    <d:status>HTTP/1.1 200 OK</d:status></d:propstat>
  </d:response>
  <d:response>
    <d:href>/calendars/alice/work/e1.ics</d:href>
    <d:propstat><d:prop><d:getetag>"e1"</d:getetag></d:prop>
    <d:status>HTTP/1.1 200 OK</d:status></d:propstat>
  </d:response>
</d:multistatus>"#;

    const DELTA_REPORT_RESPONSE: &str = r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:response>
    <d:href>/calendars/alice/work/e1.ics</d:href>
    <d:propstat><d:prop>
      <d:getetag>"e1"</d:getetag>
      <c:calendar-data>BEGIN:VCALENDAR
VERSION:2.0
BEGIN:VEVENT
UID:evt-1
SUMMARY:Standup
DTSTART:20260520T080000Z
DTEND:20260520T083000Z
END:VEVENT
END:VCALENDAR</c:calendar-data>
    </d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>
  </d:response>
</d:multistatus>"#;

    /// PROPFIND `DAV:sync-token` response advertising a token — marks the
    /// server as sync-collection capable.
    use chrono::TimeZone;

    fn delta_range() -> DateRange {
        DateRange::new(
            chrono::Utc.with_ymd_and_hms(2026, 5, 20, 0, 0, 0).unwrap(),
            chrono::Utc.with_ymd_and_hms(2026, 5, 21, 0, 0, 0).unwrap(),
        )
    }

    /// Both reads, the range query and the delta's multiget, know the
    /// account's own meetings by every address the server lists, here by the
    /// principal path alone: the ORGANIZER's EMAIL is an alias the server did
    /// not list. (A read without any ORGANIZER does not ask for the
    /// addresses at all: `get_events_delta_falls_back_to_ctag_gate` mocks no
    /// discovery.)
    #[tokio::test]
    async fn a_read_knows_the_accounts_meetings_by_every_address() {
        let mut server = Server::new_async().await;
        server
            .mock("GET", "/.well-known/caldav")
            .with_status(404)
            .create_async()
            .await;
        server
            .mock("PROPFIND", "/")
            .with_status(207)
            .with_body(PRINCIPAL_RESPONSE)
            .create_async()
            .await;
        server
            .mock("PROPFIND", "/principals/users/alice/")
            .match_body(mockito::Matcher::Regex("calendar-home-set".into()))
            .with_status(207)
            .with_body(HOME_SET_RESPONSE)
            .create_async()
            .await;
        server
            .mock("PROPFIND", "/principals/users/alice/")
            .match_body(mockito::Matcher::Regex("schedule-outbox-URL".into()))
            .with_status(207)
            .with_body(
                r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:response>
    <d:href>/principals/users/alice/</d:href>
    <d:propstat>
      <d:prop>
        <c:calendar-user-address-set>
          <d:href>mailto:alice@me.com</d:href>
          <d:href>/principals/users/alice/</d:href>
        </c:calendar-user-address-set>
        <c:schedule-outbox-URL><d:href>/calendars/alice/outbox/</d:href></c:schedule-outbox-URL>
      </d:prop>
      <d:status>HTTP/1.1 200 OK</d:status>
    </d:propstat>
  </d:response>
</d:multistatus>"#,
            )
            .create_async()
            .await;
        server
            .mock("PROPFIND", "/calendars/alice/work/")
            .with_status(207)
            .with_body(CTAG_RESPONSE)
            .create_async()
            .await;
        let meeting = DELTA_REPORT_RESPONSE.replace(
            "SUMMARY:Standup\n",
            "SUMMARY:Standup\nORGANIZER;EMAIL=alias@elsewhere.example:/principals/users/alice/\nATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:bob@example.net\n",
        );
        server
            .mock("REPORT", "/calendars/alice/work/")
            .with_status(207)
            .with_body(meeting)
            .expect(2)
            .create_async()
            .await;

        let adapter = build_adapter(&server);
        let cal_url = format!("{}/calendars/alice/work/", server.url());
        let events = adapter.get_events(&cal_url, delta_range()).await.unwrap();
        assert_eq!(events.len(), 1);
        assert!(!events[0].organized_elsewhere, "the range query");
        assert_eq!(events[0].attendees, ["bob@example.net"]);
        let delta = adapter
            .get_events_delta(&cal_url, delta_range(), None)
            .await
            .unwrap();
        assert_eq!(delta.changes.len(), 1);
        assert!(!delta.changes[0].organized_elsewhere, "the multiget");
    }

    #[tokio::test]
    async fn get_events_delta_falls_back_to_ctag_gate() {
        // No sync-token advertised (PROPFIND returns the CTag body, no
        // <d:sync-token>) → the adapter degrades to the CTag gate and
        // tags the token `ctag:`.
        let mut server = Server::new_async().await;
        let _ctag_mock = server
            .mock("PROPFIND", "/calendars/alice/work/")
            .with_status(207)
            .with_body(CTAG_RESPONSE)
            .create_async()
            .await;
        // Bootstrap enumerates via the PROPFIND above, then makes exactly
        // one multiget REPORT for the enumerated resource. The gated second
        // call (unchanged CTag) skips the REPORT entirely.
        let report_mock = server
            .mock("REPORT", "/calendars/alice/work/")
            .with_status(207)
            .with_body(DELTA_REPORT_RESPONSE)
            .expect(1)
            .create_async()
            .await;

        let adapter = build_adapter(&server);
        let cal_url = format!("{}/calendars/alice/work/", server.url());

        let first = adapter
            .get_events_delta(&cal_url, delta_range(), None)
            .await
            .unwrap();
        assert!(first.full_resync);
        assert_eq!(first.changes.len(), 1);
        assert_eq!(first.new_token, Some(events_token("ctag:v1")));

        // Tagged ctag token, unchanged CTag → empty no-op, no REPORT.
        let second = adapter
            .get_events_delta(&cal_url, delta_range(), Some(&events_token("ctag:v1")))
            .await
            .unwrap();
        assert!(!second.full_resync);
        assert!(second.changes.is_empty());
        assert_eq!(second.new_token, Some(events_token("ctag:v1")));

        report_mock.assert_async().await;
    }

    #[tokio::test]
    async fn get_events_delta_bootstrap_enumerates_via_propfind() {
        // Bootstrap enumerates resources with a Depth-1 PROPFIND (NOT a
        // windowed calendar-query, which times out on large iCloud
        // calendars), batch-multigets the bodies, and tags the fresh
        // sync-token. The collection's own trailing-slash href is dropped
        // from the resource list — multi-getting it would ask the server
        // for the whole calendar and hang.
        let mut server = Server::new_async().await;
        // PROPFIND #1 (getetag): resource enumeration → the collection
        // self-ref (filtered) + one member resource.
        let _enumerate = server
            .mock("PROPFIND", "/calendars/alice/work/")
            .match_body(mockito::Matcher::Regex("getetag".into()))
            .with_status(207)
            .with_body(
                r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:">
  <d:response>
    <d:href>/calendars/alice/work/</d:href>
    <d:propstat><d:prop></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>
  </d:response>
  <d:response>
    <d:href>/calendars/alice/work/e1.ics</d:href>
    <d:propstat><d:prop><d:getetag>"e1"</d:getetag></d:prop>
    <d:status>HTTP/1.1 200 OK</d:status></d:propstat>
  </d:response>
</d:multistatus>"#,
            )
            .create_async()
            .await;
        // Batched multiget fetches the enumerated body.
        let _multiget = server
            .mock("REPORT", "/calendars/alice/work/")
            .match_body(mockito::Matcher::Regex("calendar-multiget".into()))
            .with_status(207)
            .with_body(DELTA_REPORT_RESPONSE)
            .create_async()
            .await;
        // PROPFIND #2 (sync-token): the server advertises a token → tagged
        // `sync:`.
        let _token = server
            .mock("PROPFIND", "/calendars/alice/work/")
            .match_body(mockito::Matcher::Regex("sync-token".into()))
            .with_status(207)
            .with_body(
                r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:">
  <d:response>
    <d:href>/calendars/alice/work/</d:href>
    <d:propstat><d:prop><d:sync-token>ST1</d:sync-token></d:prop>
    <d:status>HTTP/1.1 200 OK</d:status></d:propstat>
  </d:response>
</d:multistatus>"#,
            )
            .create_async()
            .await;
        // No time-range calendar-query is allowed on the bootstrap path.
        let no_query = server
            .mock("REPORT", "/calendars/alice/work/")
            .match_body(mockito::Matcher::Regex("calendar-query".into()))
            .with_status(500)
            .expect(0)
            .create_async()
            .await;

        let adapter = build_adapter(&server);
        let cal_url = format!("{}/calendars/alice/work/", server.url());
        let first = adapter
            .get_events_delta(&cal_url, delta_range(), None)
            .await
            .unwrap();
        assert!(first.full_resync);
        // Folder-complete: the PROPFIND enumerated the whole collection, so
        // the change set covers any date and the host caches an unbounded
        // window (no per-range cold re-sync on later views).
        assert!(first.complete);
        assert_eq!(first.changes.len(), 1);
        assert_eq!(first.new_token, Some(events_token("sync:ST1")));
        no_query.assert_async().await;
    }

    #[tokio::test]
    async fn get_events_delta_sync_incremental_multigets_only_changed() {
        let mut server = Server::new_async().await;
        // sync-collection REPORT → one changed href, fresh token, no deletes.
        let _sync = server
            .mock("REPORT", "/calendars/alice/work/")
            .match_body(mockito::Matcher::Regex("sync-collection".into()))
            .with_status(207)
            .with_body(
                r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:">
  <d:response>
    <d:href>/calendars/alice/work/e1.ics</d:href>
    <d:propstat><d:prop><d:getetag>"v2"</d:getetag></d:prop>
    <d:status>HTTP/1.1 200 OK</d:status></d:propstat>
  </d:response>
  <d:sync-token>ST2</d:sync-token>
</d:multistatus>"#,
            )
            .create_async()
            .await;
        // multiget REPORT → the changed resource's body.
        let _multiget = server
            .mock("REPORT", "/calendars/alice/work/")
            .match_body(mockito::Matcher::Regex("calendar-multiget".into()))
            .with_status(207)
            .with_body(DELTA_REPORT_RESPONSE)
            .create_async()
            .await;

        let adapter = build_adapter(&server);
        let cal_url = format!("{}/calendars/alice/work/", server.url());
        let cs = adapter
            .get_events_delta(&cal_url, delta_range(), Some(&events_token("sync:ST1")))
            .await
            .unwrap();
        assert!(!cs.full_resync);
        // Incremental deltas stay folder-complete: the snapshot already
        // holds the whole collection, so changed resources fold in at any
        // date and the window stays unbounded.
        assert!(cs.complete);
        assert_eq!(cs.changes.len(), 1);
        assert_eq!(cs.new_token, Some(events_token("sync:ST2")));
    }

    #[tokio::test]
    async fn get_events_delta_sync_emits_per_resource_changes_and_deletions() {
        // With `{href}|{uid}` event ids, a removed href maps to the cache
        // native_id — so a deletion is a per-resource removal, not a full
        // re-list.
        let mut server = Server::new_async().await;
        let _sync = server
            .mock("REPORT", "/calendars/alice/work/")
            .match_body(mockito::Matcher::Regex("sync-collection".into()))
            .with_status(207)
            .with_body(
                r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:">
  <d:response>
    <d:href>/calendars/alice/work/e1.ics</d:href>
    <d:propstat><d:prop><d:getetag>"v2"</d:getetag></d:prop>
    <d:status>HTTP/1.1 200 OK</d:status></d:propstat>
  </d:response>
  <d:response>
    <d:href>/calendars/alice/work/gone.ics</d:href>
    <d:status>HTTP/1.1 404 Not Found</d:status>
  </d:response>
  <d:sync-token>ST3</d:sync-token>
</d:multistatus>"#,
            )
            .create_async()
            .await;
        let _multiget = server
            .mock("REPORT", "/calendars/alice/work/")
            .match_body(mockito::Matcher::Regex("calendar-multiget".into()))
            .with_status(207)
            .with_body(DELTA_REPORT_RESPONSE)
            .create_async()
            .await;

        let adapter = build_adapter(&server);
        let cal_url = format!("{}/calendars/alice/work/", server.url());
        let cs = adapter
            .get_events_delta(&cal_url, delta_range(), Some(&events_token("sync:ST1")))
            .await
            .unwrap();
        assert!(!cs.full_resync);
        assert_eq!(cs.changes.len(), 1);
        // The changed event id now carries the href (native_id = href).
        assert!(cs.changes[0].id.ends_with("|evt-1"));
        assert_eq!(
            cs.deletions,
            vec!["/calendars/alice/work/gone.ics".to_string()]
        );
        assert_eq!(cs.new_token, Some(events_token("sync:ST3")));
    }

    /// An event in Outlook's "Customized Time Zone", which only its
    /// VTIMEZONE defines.
    const CUSTOM_ZONE_BODY: &str = "BEGIN:VCALENDAR
VERSION:2.0
BEGIN:VTIMEZONE
TZID:Customized Time Zone
BEGIN:STANDARD
DTSTART:16010101T030000
TZOFFSETFROM:+0200
TZOFFSETTO:+0100
RRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=-1SU;BYMONTH=10
END:STANDARD
BEGIN:DAYLIGHT
DTSTART:16010101T020000
TZOFFSETFROM:+0100
TZOFFSETTO:+0200
RRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=-1SU;BYMONTH=3
END:DAYLIGHT
END:VTIMEZONE
BEGIN:VEVENT
UID:evt-1
SUMMARY:Standup
DTSTART;TZID=Customized Time Zone:20260520T100000
DTEND;TZID=Customized Time Zone:20260520T103000
END:VEVENT
END:VCALENDAR";

    /// [`CUSTOM_ZONE_BODY`] as a multiget answers it.
    fn custom_zone_report() -> String {
        format!(
            r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:response>
    <d:href>/calendars/alice/work/e1.ics</d:href>
    <d:propstat><d:prop>
      <d:getetag>"e1"</d:getetag>
      <c:calendar-data>{CUSTOM_ZONE_BODY}</c:calendar-data>
    </d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>
  </d:response>
</d:multistatus>"#
        )
    }

    /// A token without this device's front, from a build before it or from
    /// another device zone, reads the whole calendar again, once (F5): the
    /// token that read mints carries the front, the read names a zone only
    /// the body defines on the device's zone, and the next delta with that
    /// token is incremental, with no second enumeration.
    #[tokio::test]
    async fn an_events_token_without_this_front_reads_the_calendar_again_once() {
        // Paris runs the definition's clock and is not the core's first
        // choice (Budapest), so only the device's zone names it Paris.
        let paris = || Some("Europe/Paris");
        let token = |inner: &str| {
            format!(
                "{}{inner}",
                CaldavAdapter::events_token_front(Some("Europe/Paris"))
            )
        };
        let other_zone = format!(
            "zt-{}~Europe/Berlin:sync:ST1",
            zone_definitions::zone_reading()
        );
        let other_rule = "zt-0.20261021.0~Europe/Paris:sync:ST1".to_string();
        // The rule before a changed occurrence read its own zones (4c).
        let rule_one = format!(
            "zt-{}.1~Europe/Paris:sync:ST1",
            zone_definitions::zone_reading().rsplit_once('.').unwrap().0
        );
        // The rule before an event's `DURATION` was read (L1).
        let rule_two = format!(
            "zt-{}.2~Europe/Paris:sync:ST1",
            zone_definitions::zone_reading().rsplit_once('.').unwrap().0
        );
        // The rule before a definition's `UNTIL`, an ended rule and a skipped
        // time read as RFC 5545 has them (L2).
        let rule_three = format!(
            "zt-{}.3~Europe/Paris:sync:ST1",
            zone_definitions::zone_reading().rsplit_once('.').unwrap().0
        );
        // The rule before an all-day edge on a day without a midnight.
        let rule_four = format!(
            "zt-{}.4~Europe/Paris:sync:ST1",
            zone_definitions::zone_reading().rsplit_once('.').unwrap().0
        );
        for stale in [
            "sync:ST1".to_string(),
            other_zone,
            other_rule,
            rule_one,
            rule_two,
            rule_three,
            rule_four,
        ] {
            let mut server = Server::new_async().await;
            let enumerate = server
                .mock("PROPFIND", "/calendars/alice/work/")
                .match_body(mockito::Matcher::Regex("getetag".into()))
                .with_status(207)
                .with_body(
                    r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:">
  <d:response>
    <d:href>/calendars/alice/work/e1.ics</d:href>
    <d:propstat><d:prop><d:getetag>"e1"</d:getetag></d:prop>
    <d:status>HTTP/1.1 200 OK</d:status></d:propstat>
  </d:response>
</d:multistatus>"#,
                )
                .expect(1)
                .create_async()
                .await;
            let _multiget = server
                .mock("REPORT", "/calendars/alice/work/")
                .match_body(mockito::Matcher::Regex("calendar-multiget".into()))
                .with_status(207)
                .with_body(custom_zone_report())
                .create_async()
                .await;
            let _token = server
                .mock("PROPFIND", "/calendars/alice/work/")
                .match_body(mockito::Matcher::Regex("sync-token".into()))
                .with_status(207)
                .with_body(
                    r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:">
  <d:response>
    <d:href>/calendars/alice/work/</d:href>
    <d:propstat><d:prop><d:sync-token>ST1</d:sync-token></d:prop>
    <d:status>HTTP/1.1 200 OK</d:status></d:propstat>
  </d:response>
</d:multistatus>"#,
                )
                .create_async()
                .await;
            let _sync = server
                .mock("REPORT", "/calendars/alice/work/")
                .match_body(mockito::Matcher::Regex("sync-collection".into()))
                .with_status(207)
                .with_body(
                    r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:">
  <d:response>
    <d:href>/calendars/alice/work/e1.ics</d:href>
    <d:propstat><d:prop><d:getetag>"e2"</d:getetag></d:prop>
    <d:status>HTTP/1.1 200 OK</d:status></d:propstat>
  </d:response>
  <d:sync-token>ST2</d:sync-token>
</d:multistatus>"#,
                )
                .create_async()
                .await;

            let mut adapter = build_adapter(&server);
            adapter.device_zone = paris;
            let cal_url = format!("{}/calendars/alice/work/", server.url());
            let first = adapter
                .get_events_delta(&cal_url, delta_range(), Some(&stale))
                .await
                .unwrap();
            assert!(first.full_resync, "{stale}");
            assert_eq!(first.changes.len(), 1, "{stale}");
            assert_eq!(first.new_token, Some(token("sync:ST1")), "{stale}");
            // Read on the device zone the token names, in the bootstrap and
            // in the incremental read after it.
            assert_eq!(
                first.changes[0].tzid.as_deref(),
                Some("Europe/Paris"),
                "{stale}"
            );
            let second = adapter
                .get_events_delta(&cal_url, delta_range(), first.new_token.as_deref())
                .await
                .unwrap();
            assert!(!second.full_resync, "{stale}");
            assert_eq!(second.new_token, Some(token("sync:ST2")), "{stale}");
            assert_eq!(
                second.changes[0].tzid.as_deref(),
                Some("Europe/Paris"),
                "{stale}"
            );
            enumerate.assert_async().await;
        }
    }

    #[tokio::test]
    async fn get_tasks_delta_sync_emits_per_resource_changes_and_deletions() {
        // A CalDAV task id is `{href}|{uid}` (native_id = href), so a
        // removed href maps to the cache row directly — no full re-list.
        let mut server = Server::new_async().await;
        let _sync = server
            .mock("REPORT", "/cal/tasks/")
            .match_body(mockito::Matcher::Regex("sync-collection".into()))
            .with_status(207)
            .with_body(
                r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:">
  <d:response>
    <d:href>/cal/tasks/t1.ics</d:href>
    <d:propstat><d:prop><d:getetag>"t-v2"</d:getetag></d:prop>
    <d:status>HTTP/1.1 200 OK</d:status></d:propstat>
  </d:response>
  <d:response>
    <d:href>/cal/tasks/gone.ics</d:href>
    <d:status>HTTP/1.1 404 Not Found</d:status>
  </d:response>
  <d:sync-token>ST2</d:sync-token>
</d:multistatus>"#,
            )
            .create_async()
            .await;
        let _multiget = server
            .mock("REPORT", "/cal/tasks/")
            .match_body(mockito::Matcher::Regex("calendar-multiget".into()))
            .with_status(207)
            .with_body(
                r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:response>
    <d:href>/cal/tasks/t1.ics</d:href>
    <d:propstat><d:prop>
      <d:getetag>"t-v2"</d:getetag>
      <c:calendar-data>BEGIN:VCALENDAR
VERSION:2.0
BEGIN:VTODO
UID:task-1@aperio
SUMMARY:Write report
END:VTODO
END:VCALENDAR</c:calendar-data>
    </d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>
  </d:response>
</d:multistatus>"#,
            )
            .create_async()
            .await;

        let adapter = build_adapter(&server);
        let list_url = format!("{}/cal/tasks/", server.url());
        let cs = adapter
            .get_tasks_delta(&list_url, Some("sync:ST1"))
            .await
            .unwrap();
        assert!(!cs.full_resync);
        assert_eq!(cs.changes.len(), 1);
        assert!(cs.changes[0].id.ends_with("|task-1@aperio"));
        // The removed href is emitted as a per-resource deletion.
        assert_eq!(cs.deletions, vec!["/cal/tasks/gone.ics".to_string()]);
        assert_eq!(cs.new_token.as_deref(), Some("sync:ST2"));
    }

    #[tokio::test]
    async fn get_contacts_delta_sync_emits_per_resource_changes_and_deletions() {
        let mut server = Server::new_async().await;
        let _sync = server
            .mock("REPORT", "/book/")
            .match_body(mockito::Matcher::Regex("sync-collection".into()))
            .with_status(207)
            .with_body(
                r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:">
  <d:response>
    <d:href>/book/c1.vcf</d:href>
    <d:propstat><d:prop><d:getetag>"c-v2"</d:getetag></d:prop>
    <d:status>HTTP/1.1 200 OK</d:status></d:propstat>
  </d:response>
  <d:response>
    <d:href>/book/gone.vcf</d:href>
    <d:status>HTTP/1.1 404 Not Found</d:status>
  </d:response>
  <d:sync-token>ST2</d:sync-token>
</d:multistatus>"#,
            )
            .create_async()
            .await;
        let _multiget = server
            .mock("REPORT", "/book/")
            .match_body(mockito::Matcher::Regex("addressbook-multiget".into()))
            .with_status(207)
            .with_body(
                r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:" xmlns:cr="urn:ietf:params:xml:ns:carddav">
  <d:response>
    <d:href>/book/c1.vcf</d:href>
    <d:propstat><d:prop>
      <d:getetag>"c-v2"</d:getetag>
      <cr:address-data>BEGIN:VCARD
VERSION:3.0
UID:contact-1@aperio
FN:Alice
END:VCARD</cr:address-data>
    </d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>
  </d:response>
</d:multistatus>"#,
            )
            .create_async()
            .await;

        let adapter = build_adapter(&server);
        let book_url = format!("{}/book/", server.url());
        let cs = adapter
            .get_contacts_delta(&book_url, Some("sync:ST1"))
            .await
            .unwrap();
        assert!(!cs.full_resync);
        assert_eq!(cs.changes.len(), 1);
        assert_eq!(cs.deletions, vec!["/book/gone.vcf".to_string()]);
        assert_eq!(cs.new_token.as_deref(), Some("sync:ST2"));
    }
}
