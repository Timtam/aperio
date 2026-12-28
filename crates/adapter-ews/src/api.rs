//! EWS SOAP client.
//!
//! Compared to the Graph / Google adapters this layer is markedly
//! simpler:
//!
//!   - No token refresh dance — Basic auth headers don't expire.
//!   - No JSON serialisation — we build SOAP bodies by hand in
//!     `soap.rs` and parse responses in `mapping.rs`.
//!   - No pagination beyond the `SyncFolderItems` drains:
//!     [`sync_events_delta`] (behind [`sync_events_to_completion`]) and
//!     [`probe_folder_sync`] each loop on the sync state every answer
//!     returns, capped at 64 pages.
//!
//! All HTTP calls go to the same `endpoint` URL. EWS rejects requests
//! whose `Content-Type` isn't `text/xml; charset=utf-8`, so we set it
//! explicitly even though reqwest would default to no header.

use cal_core::{
    AttendeeStatus, Calendar, DateRange, Event, FreeBusy, NewEvent, OriginalDeletion, OriginalLeft,
};
use chrono::{DateTime, Utc};
use reqwest::header::{HeaderValue, CONTENT_TYPE};

use crate::auth::{basic_auth_header, BasicCredentials};
use crate::error::{EwsError, EwsResult};
use crate::mapping::{
    decode_event_id, encode_event_id, parse_find_folder_response, parse_first_item_id,
    parse_get_user_availability, parse_server_time_zones, parse_sync_folder_items_counts,
    parse_sync_folder_items_response, split_calendar_id, to_calendar, DecodedEventId, EventIdKind,
    ParsedItem, SyncChange,
};
use crate::soap::{
    check_for_fault, delete_calendar_item, delete_occurrence_item, find_calendar_folders,
    find_item_by_key, get_occurrence_item, get_recurring_master, get_server_time_zones,
    get_user_availability, respond_to_meeting, sync_folder_items, sync_folder_items_idonly,
    update_calendar_item, update_folder_displayname,
};
use crate::windows_tz::ServerTimeZones;

/// The Windows zone ids this server knows (`GetServerTimeZones`), for writing
/// only ids it accepts (decision 41a).
pub async fn server_time_zones(client: &EwsClient) -> EwsResult<ServerTimeZones> {
    let response = client.post_soap(get_server_time_zones()).await?;
    parse_server_time_zones(&response)
}

/// State carried by the adapter — endpoint + credentials + reqwest
/// client. `Clone` because the trait impls hand it off to async tasks.
#[derive(Debug, Clone)]
pub struct EwsClient {
    pub endpoint: String,
    pub credentials: BasicCredentials,
    pub http: reqwest::Client,
}

impl EwsClient {
    pub fn new(endpoint: String, credentials: BasicCredentials, http: reqwest::Client) -> Self {
        Self {
            endpoint,
            credentials,
            http,
        }
    }

    /// POST a SOAP body to the EWS endpoint and return the response
    /// body as a string. The caller hands the result to
    /// `check_for_fault` first, then to an operation-specific parser.
    ///
    /// Debug logging: both request and response bodies go out on
    /// `tracing::debug!` under the `adapter_ews::soap` target.
    /// Enable with `RUST_LOG=adapter_ews=debug` to see exactly
    /// what Exchange is being asked and what it sends back — useful
    /// when an event shows up in Outlook but not in Aperio.
    /// Bodies are truncated to 16 KiB per direction to keep the log
    /// readable; the truncation marker stays in the line.
    ///
    /// Crate-visible so `tasks.rs` can route its own SOAP envelopes
    /// through the same client without duplicating the HTTP +
    /// fault-check plumbing.
    pub(crate) async fn post_soap(&self, body: String) -> EwsResult<String> {
        let text = self.post_soap_raw(body).await?;
        check_for_fault(&text)?;
        Ok(text)
    }

    /// Like [`post_soap`] but **without** the [`check_for_fault`] pass.
    ///
    /// Used by `GetUserAvailability`, where a per-mailbox
    /// `<m:ResponseMessage ResponseClass="Error">` (an attendee we
    /// can't resolve or aren't permitted to see) is an expected,
    /// partial outcome that must NOT abort the whole free/busy query —
    /// `check_for_fault` bails on the first such message, which is
    /// exactly the wrong behaviour here. The availability parser
    /// instead degrades that one mailbox to "no data". Genuine
    /// transport faults still surface via the HTTP status check below.
    pub(crate) async fn post_soap_raw(&self, body: String) -> EwsResult<String> {
        let auth = basic_auth_header(&self.credentials)?;
        tracing::debug!(
            target: "adapter_ews::soap",
            endpoint = %self.endpoint,
            request = %truncate_for_log(&body),
            "EWS request",
        );
        let mut req = self.http.post(&self.endpoint).body(body).header(
            CONTENT_TYPE,
            HeaderValue::from_static("text/xml; charset=utf-8"),
        );
        // Microsoft documents `SOAPAction: ""` (empty) for EWS; some
        // older servers reject a missing header and accept the empty
        // string only.
        req = req.header("SOAPAction", HeaderValue::from_static("\"\""));
        for (k, v) in auth.iter() {
            req = req.header(k, v.clone());
        }

        let res = req.send().await?;
        let status = res.status();
        let retry_after = res
            .headers()
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        let text = res.text().await.unwrap_or_default();
        tracing::debug!(
            target: "adapter_ews::soap",
            status = %status.as_u16(),
            response = %truncate_for_log(&text),
            "EWS response",
        );
        log_busy_answer(status.as_u16(), retry_after.as_deref(), &text);
        if status.as_u16() == 429 {
            // Throttled: nothing was done, and not before the wait it named
            // (DESIGN-write-operations.md §9.4.5a).
            return Err(EwsError::Busy {
                wait: retry_after
                    .as_deref()
                    .and_then(|value| cal_core::retry_after(value, chrono::Utc::now())),
            });
        }
        if !status.is_success() {
            return Err(EwsError::Http {
                status: status.as_u16(),
                message: if text.is_empty() {
                    status.canonical_reason().unwrap_or("").to_string()
                } else {
                    text
                },
            });
        }
        Ok(text)
    }
}

/// One line in the normal log for an answer that asks to slow down — HTTP
/// 429, or `ErrorServerBusy` with the back-off Exchange names — so the wait
/// the sentences never say (decision 278) is in the log. The error carries it
/// on to the core as well ([`crate::busy_wait`]).
fn log_busy_answer(status: u16, retry_after: Option<&str>, body: &str) {
    let busy = status == 429
        || body.contains("ResponseCode>ErrorServerBusy<")
        || body.contains(":ErrorServerBusy<");
    if !busy {
        return;
    }
    tracing::info!(
        target: "adapter_ews::soap",
        status,
        retry_after,
        back_off = ?crate::soap::back_off_in(body),
        "Exchange asks to slow down"
    );
}

/// Enumerate every calendar folder reachable from the user's
/// mailbox root. With write paths landed in 6f.1b every folder the
/// server hands us is editable — Aperio's "read-only" flag is meant
/// for "the adapter can't write back to this source at all", which
/// no longer applies once CreateItem/UpdateItem/DeleteItem are
/// wired up.
pub async fn list_calendars(client: &EwsClient) -> EwsResult<Vec<Calendar>> {
    let body = find_calendar_folders();
    let xml = client.post_soap(body).await?;
    let parsed = parse_find_folder_response(&xml)?;
    Ok(parsed.into_iter().map(|f| to_calendar(f, false)).collect())
}

/// Result of one full `SyncFolderItems` drain against `folder_id`:
/// the absolute set of currently-known items + the cookie to pass
/// next time. The caller (the adapter wrapper) folds this into its
/// per-folder cache.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct SyncedFolderState {
    /// All items currently believed to live in the folder, keyed
    /// by EWS ItemId. After Create/Update merges and Delete
    /// removals, this is "the truth as of `new_sync_state`".
    pub items: std::collections::HashMap<String, ParsedItem>,
    /// Server cookie to pass back on the next sync. `None` only
    /// when this state has never seen a successful round.
    pub sync_state: Option<String>,
    /// Which item parser filled `items` ([`ITEM_PARSER`]). `0` for state
    /// written before the field existed.
    #[serde(default)]
    pub parser: u32,
}

/// The item parser's version. A cached item from an older parser lacks fields
/// the read rule needs, so a folder state with a lower `parser` is dropped and
/// the folder drained from scratch once.
///
/// Raise `windows_tz::READ_RULE` with it, or the host's cached rows may never
/// get the new field: this version is not in the events token, and the
/// reminder scan's read (`get_events`) shares the folder state, so it can
/// drain the folder first; the host's next delta then resumes from its cookie
/// and emits only what changed. A new `READ_RULE` makes that delta emit every
/// item again. (8 came without one; `READ_RULE` 8, merged a day later,
/// carried it to the host.)
///
/// 1: stage 4 review — items carry `end_time_zone` (decision 43b).
/// 2: items carry `my_response_type`, whether the mailbox organizes them
///    (decision 70a).
/// 3: a changed occurrence carries its OWN item (`ModifiedOccurrence::own`,
///    decision 58a), so the row stops showing the series' subject, location,
///    body and reminder. A state written by parser 2 holds occurrences whose
///    `own` is `None` and whose cached rows carry the series' content, and
///    the enrichment alone would not mend the rows already handed out.
/// 4: a row that inherits the series' content carries a version of its own
///    (`inherited:{occurrence key}:{series key}`, decision 106), so the host
///    can never take it for the occurrence's own copy. Rows handed out by
///    parser 3 carry the occurrence's bare key for both.
/// 5: items carry their zones' full definitions (`start_zone_definition`,
///    `end_zone_definition`, decision 232), which the all-day read uses for a
///    zone the CLDR table does not know (decision 239).
/// 6: items carry their iCalendar UID (`uid`, file import I4), which only the
///    detail enrichment reads; a parser-5 row is enriched already and would
///    never be asked again.
/// 7: a zone with an empty id is named by its `Name` (`element_zone_id`),
///    where Exchange keeps an imported file's TZID (I6); a parser-6 row holds
///    the empty id, and its series repeats in UTC.
/// 8: items carry Aperio's invitations-by-file marker (`invites_by_file`,
///    DESIGN-invitation-file.md), which only the detail enrichment reads; a
///    parser-7 row is enriched already and would never be asked again.
pub const ITEM_PARSER: u32 = 8;

/// How many changes to ask for per `SyncFolderItems` request.
/// Exchange Online caps at 512 per call; smaller is fine but means
/// more round-trips on the initial drain. We pick the maximum to
/// minimise initial-sync latency on cold caches.
const SYNC_BATCH_SIZE: u32 = 512;

/// Run `SyncFolderItems` in a loop against `calendar_id` until the
/// server reports `IncludesLastItemInRange=true`, applying each
/// batch's changes to `state`. Returns the updated state with the
/// freshest sync-cookie.
///
/// On `ErrorInvalidSyncStateData` (the cookie has aged out or the
/// mailbox was rebuilt), the caller should drop `state` and call
/// again with `None` to do a full re-sync. We surface that error
/// verbatim so the caller can branch — handling it inline would
/// silently mask other auth/protocol failures.
pub async fn sync_events_to_completion(
    client: &EwsClient,
    calendar_id: &str,
    state: SyncedFolderState,
) -> EwsResult<SyncedFolderState> {
    // Thin wrapper over `sync_events_delta`: the full-snapshot read path
    // (`refresh_and_read_events`) only needs the merged state, not which
    // ids moved. The delta read path calls `sync_events_delta` directly.
    let (state, _changed, _deleted) = sync_events_delta(client, calendar_id, state).await?;
    Ok(state)
}

/// Like [`sync_events_to_completion`], but additionally reports which
/// item ids the drain touched: `changed` (Create/Update, still present
/// once the drain settles) and `deleted` (Delete, confirmed gone). These
/// drive the incremental cache merge in `EwsAdapter::get_events_delta` —
/// `changed` ids translate into the `ChangeSet`'s events, `deleted` ids
/// are the raw EWS ItemIds the host removes by native id.
///
/// Touched ids are reconciled across pages and against the final merged
/// state: a Create/Update cancels a prior Delete of the same id (and
/// vice-versa), so a server that recreates an id mid-drain reports it
/// once, on the correct side.
pub async fn sync_events_delta(
    client: &EwsClient,
    calendar_id: &str,
    mut state: SyncedFolderState,
) -> EwsResult<(SyncedFolderState, Vec<String>, Vec<String>)> {
    let (folder_id, change_key) = split_calendar_id(calendar_id);
    let cold_start = state.sync_state.is_none();
    let items_before = state.items.len();
    let started = std::time::Instant::now();
    tracing::info!(
        target: "adapter_ews::sync",
        calendar = %calendar_id,
        cold_start,
        items_before,
        "starting SyncFolderItems drain",
    );
    let mut page = 0usize;
    let mut totals = (0usize, 0usize, 0usize); // creates, updates, deletes
                                               // Bound the loop in case a buggy server keeps reporting
                                               // includes_last=false. 64 pages × 512 items = 32 768 items per
                                               // refresh, well past any plausible calendar size.
                                               // Ids touched this drain. A later Delete moves an id out of
                                               // `changed` and into `deleted`; a later Create/Update moves it
                                               // back. Final membership is reconciled against `state.items`.
    let mut changed: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut deleted: std::collections::HashSet<String> = std::collections::HashSet::new();
    for _ in 0..64 {
        page += 1;
        let body = sync_folder_items(
            &folder_id,
            change_key.as_deref(),
            state.sync_state.as_deref(),
            SYNC_BATCH_SIZE,
        );
        let xml = client.post_soap(body).await?;
        // DEBUG-only stderr dump of the raw SOAP response. The
        // plugin's tracing dispatcher is cdylib-isolated, so
        // tracing-based debug logs disappear; eprintln! reaches
        // the process stderr unconditionally. Wrapped in an env
        // toggle so it only fires when the user explicitly opts
        // in.
        if std::env::var("APERIO_EWS_DUMP_SOAP").is_ok() {
            eprintln!(
                "[EWS] === SyncFolderItems response (page {}) ===\n{xml}\n[EWS] === end ===",
                page,
            );
        }
        let result = parse_sync_folder_items_response(&xml).inspect_err(|err| {
            eprintln!("[EWS] parse_sync_folder_items_response FAILED on page {page}: {err}",);
        })?;
        let (mut c, mut u, mut d) = (0usize, 0usize, 0usize);
        for change in result.changes {
            match change {
                SyncChange::Create(item) => {
                    eprintln!(
                        "[EWS] Create item_id={} subject={:?} item_type={:?} is_recurring={} has_recurrence={} mods={} dels={}",
                        item.item_id,
                        item.subject,
                        item.item_type,
                        item.is_recurring,
                        item.recurrence.is_some(),
                        item.modified_occurrences.len(),
                        item.deleted_occurrence_starts.len(),
                    );
                    c += 1;
                    deleted.remove(&item.item_id);
                    changed.insert(item.item_id.clone());
                    state.items.insert(item.item_id.clone(), item);
                }
                SyncChange::Update(item) => {
                    eprintln!(
                        "[EWS] Update item_id={} subject={:?} item_type={:?} is_recurring={} has_recurrence={}",
                        item.item_id,
                        item.subject,
                        item.item_type,
                        item.is_recurring,
                        item.recurrence.is_some(),
                    );
                    u += 1;
                    deleted.remove(&item.item_id);
                    changed.insert(item.item_id.clone());
                    state.items.insert(item.item_id.clone(), item);
                }
                SyncChange::Delete(id) => {
                    eprintln!("[EWS] Delete item_id={}", id);
                    d += 1;
                    changed.remove(&id);
                    deleted.insert(id.clone());
                    state.items.remove(&id);
                }
            }
        }
        totals.0 += c;
        totals.1 += u;
        totals.2 += d;
        tracing::debug!(
            target: "adapter_ews::sync",
            calendar = %calendar_id,
            page,
            creates = c,
            updates = u,
            deletes = d,
            includes_last = result.includes_last,
            "SyncFolderItems page",
        );
        state.sync_state = Some(result.new_sync_state);
        if result.includes_last {
            tracing::info!(
                target: "adapter_ews::sync",
                calendar = %calendar_id,
                cold_start,
                pages = page,
                creates = totals.0,
                updates = totals.1,
                deletes = totals.2,
                items_after = state.items.len(),
                duration_ms = started.elapsed().as_millis() as u64,
                "SyncFolderItems drain complete",
            );
            // SyncFolderItems silently strips the complex calendar
            // properties from its response — recurrence shapes AND
            // the description (`<t:Body>`) only come back via GetItem.
            // Fan out before returning so the caller sees a fully-
            // populated state (and persists it with recurrence + body
            // already filled in, sparing the next boot the round-trip).
            enrich_item_details(client, &mut state).await?;
            // Reconcile the touched-id sets against the merged truth:
            // drop any changed id the state no longer holds, and any
            // deleted id it somehow still does.
            let changed_ids: Vec<String> = changed
                .into_iter()
                .filter(|id| state.items.contains_key(id))
                .collect();
            let deleted_ids: Vec<String> = deleted
                .into_iter()
                .filter(|id| !state.items.contains_key(id))
                .collect();
            // Every cached item now comes from the current parser: the caller
            // hands in a state from it or an empty one (`ITEM_PARSER`).
            state.parser = ITEM_PARSER;
            return Ok((state, changed_ids, deleted_ids));
        }
    }
    Err(EwsError::Protocol(
        "SyncFolderItems didn't terminate after 64 pages".into(),
    ))
}

/// Outcome of an IdOnly `SyncFolderItems` probe drain: whether the folder
/// changed since the supplied cookie, and the fresh cookie to store.
#[derive(Debug, Clone)]
pub struct ProbeOutcome {
    pub changed: bool,
    pub sync_state: String,
}

/// Drain an IdOnly `SyncFolderItems` probe against `list_id` to
/// completion, reporting whether ANY item changed since `sync_state` plus
/// the freshest cookie. Cheap — IdOnly responses carry just ids, no item
/// bodies — so the Tasks/Contacts delta path can gate a full re-read on
/// it (the CalDAV CTag pattern, EWS-style).
///
/// `ErrorInvalidSyncStateData` (the cookie aged out) surfaces verbatim,
/// same as [`sync_events_delta`]; the caller drops the cookie and
/// re-probes from `None`.
pub async fn probe_folder_sync(
    client: &EwsClient,
    list_id: &str,
    sync_state: Option<&str>,
) -> EwsResult<ProbeOutcome> {
    let (folder_id, change_key) = split_calendar_id(list_id);
    let mut cookie = sync_state.map(|s| s.to_string());
    let mut changed = false;
    for _ in 0..64 {
        let body = sync_folder_items_idonly(
            &folder_id,
            change_key.as_deref(),
            cookie.as_deref(),
            SYNC_BATCH_SIZE,
        );
        let xml = client.post_soap(body).await?;
        let probe = parse_sync_folder_items_counts(&xml)?;
        if probe.change_count > 0 {
            changed = true;
        }
        cookie = Some(probe.new_sync_state);
        if probe.includes_last {
            return Ok(ProbeOutcome {
                changed,
                sync_state: cookie.unwrap_or_default(),
            });
        }
    }
    Err(EwsError::Protocol(
        "SyncFolderItems probe didn't terminate after 64 pages".into(),
    ))
}

/// Per-request cap for the GetItem fan-out. Microsoft documents a
/// throttling limit around 1000 ids but anything past ~200 starts
/// producing unwieldy request bodies; 100 keeps each round-trip
/// comfortably under 100 KiB and gives the server room under its
/// per-call CPU quota.
const GET_ITEM_BATCH_SIZE: usize = 100;

/// For every cached item whose detail hasn't been fetched yet,
/// batch-GetItem the missing fields (the description `<t:Body>` for
/// all items, plus the `<t:Recurrence>` shape + occurrence overrides
/// for masters) and merge them back into `state.items`. No-op if
/// nothing needs enriching (warm reads where the previous run
/// already populated everything).
///
/// We deliberately drive enrichment off the **cached state**, not
/// off the latest sync batch's deltas: that handles three flows
/// uniformly — cold start (every item is new), Update for an item
/// (the Update overwrites the cached row with `detail_fetched=false`,
/// so it re-qualifies and a changed body/recurrence is re-pulled),
/// and resumed sync after a crash before persistence (still picks
/// them up on the next run).
///
/// The `detail_fetched` flag — not "body is None" — gates the work,
/// so the (very common) bodyless item isn't re-fetched on every
/// single sync.
async fn enrich_item_details(client: &EwsClient, state: &mut SyncedFolderState) -> EwsResult<()> {
    let to_enrich: Vec<(String, Option<String>)> = state
        .items
        .values()
        .filter(|it| !it.detail_fetched)
        .map(|it| (it.item_id.clone(), it.change_key.clone()))
        .collect();

    if to_enrich.is_empty() {
        return Ok(());
    }

    tracing::info!(
        target: "adapter_ews::sync",
        items = to_enrich.len(),
        "GetItem fan-out for body + recurrence enrichment",
    );

    for batch in to_enrich.chunks(GET_ITEM_BATCH_SIZE) {
        let body = crate::soap::get_calendar_items_with_recurrence(batch);
        let xml = client.post_soap(body).await?;
        if std::env::var("APERIO_EWS_DUMP_SOAP").is_ok() {
            eprintln!("[EWS] === GetItem (recurrence) response ===\n{xml}\n[EWS] === end ===",);
        }
        let parsed = crate::mapping::parse_get_calendar_items_response(&xml)?;
        for fresh in parsed {
            let Some(cached) = state.items.get_mut(&fresh.item_id) else {
                continue;
            };
            // Merge the detail-only fields the SyncFolderItems shape
            // couldn't carry: the description (`body`) for every item
            // and the recurrence shape + occurrence overrides for
            // masters. The base fields (subject/start/end/…) keep the
            // authoritative values from the sync drain — don't clobber
            // them with the GetItem copy. `detail_fetched` flips true
            // so this row isn't re-pulled on the next sync.
            cached.body = fresh.body;
            cached.recurrence = fresh.recurrence;
            cached.modified_occurrences = fresh.modified_occurrences;
            cached.deleted_occurrence_starts = fresh.deleted_occurrence_starts;
            // Organizer + attendees (RSVP / availability) are detail-only
            // too: the SyncFolderItems shape never carries them, so they
            // arrive solely through this GetItem fan-out. Merge them here
            // or the read path renders every meeting with an empty
            // attendee list.
            cached.organizer = fresh.organizer;
            cached.my_response_type = fresh.my_response_type;
            cached.attendees = fresh.attendees;
            // The iCalendar UID, by which an import finds what is already
            // here: detail-only as well.
            cached.uid = fresh.uid;
            // Aperio's invitations-by-file marker: detail-only too.
            cached.invites_by_file = fresh.invites_by_file;
            cached.detail_fetched = true;
            // Refresh the ChangeKey if GetItem returned a newer one
            // — detail reads don't bump it server-side typically,
            // but it costs nothing to keep in sync.
            if fresh.change_key.is_some() {
                cached.change_key = fresh.change_key;
            }
            tracing::debug!(
                target: "adapter_ews::sync",
                item_id = %cached.item_id,
                has_body = cached.body.is_some(),
                has_recurrence = cached.recurrence.is_some(),
                attendees = cached.attendees.len(),
                "EWS detail enrich",
            );
        }
    }

    enrich_occurrence_details(client, state, &to_enrich).await?;

    Ok(())
}

/// Second GetItem pass, run after the master enrichment: a recurring master's
/// `ModifiedOccurrences` each point to a separate EXCEPTION item, and when the
/// organizer cancels just one instance of a series it arrives as a *cancelled
/// exception* — but the inline `<t:ModifiedOccurrences>` shape carries no
/// cancelled flag (only ItemId / Start / End / OriginalStart). Without this the
/// adapter emits a synthetic override for that slot inheriting the master's
/// (un-cancelled) state, so a cancelled occurrence renders as a normal event.
///
/// We fetch the exception items for the masters just enriched, resolve each
/// one's cancelled state from its own `IsCancelled`/`AppointmentState`/subject,
/// and stamp `ModifiedOccurrence.cancelled`.
///
/// Two failure modes are handled deliberately, because the caller persists
/// `detail_fetched=true` for these masters and an unchanged master never
/// re-enriches — so a silently-skipped batch would leave the cancelled state
/// permanently wrong until the series next changes:
///   * A single deleted/inaccessible exception in a 100-id batch comes back as
///     a per-item `ResponseClass="Error"`. We POST via [`post_soap_raw`] (NOT
///     `post_soap`) so `check_for_fault` doesn't abort the whole batch on it —
///     the failed id simply yields no `CalendarItem` and its override stays
///     un-cancelled, while every other exception in the chunk is still stamped.
///   * A genuine transport/parse failure IS propagated (`?`): the surrounding
///     drain then fails without persisting, so the next drain re-runs from the
///     same sync cookie and retries — rather than baking in a half-filled state.
async fn enrich_occurrence_details(
    client: &EwsClient,
    state: &mut SyncedFolderState,
    to_enrich: &[(String, Option<String>)],
) -> EwsResult<()> {
    let enriched: std::collections::HashSet<&str> =
        to_enrich.iter().map(|(id, _)| id.as_str()).collect();

    // WHICH occurrences to ask about:
    //   - those of the masters just enriched, as always;
    //   - every occurrence still without its own item, whatever master it
    //     belongs to. A master is enriched once (`detail_fetched`), so an
    //     occurrence whose GetItem failed that one time would otherwise keep
    //     the series' subject for ever;
    //   - those whose ChangeKey moved since we read them: the master's inline
    //     list was just re-read, and a bumped key is the server saying this
    //     occurrence changed.
    // De-duplicated by item id, so a series with many occurrences asks once.
    let mut seen = std::collections::HashSet::new();
    let exception_refs: Vec<(String, Option<String>)> = state
        .items
        .values()
        .flat_map(|it| {
            let fresh = enriched.contains(it.item_id.as_str());
            it.modified_occurrences.iter().map(move |ov| (fresh, ov))
        })
        .filter(|(fresh, ov)| {
            let stale_key = ov
                .own
                .as_deref()
                .is_some_and(|own| own.change_key != ov.change_key);
            *fresh || ov.own.is_none() || stale_key
        })
        .filter(|(_, ov)| seen.insert(ov.item_id.clone()))
        .map(|(_, ov)| (ov.item_id.clone(), ov.change_key.clone()))
        .collect();

    if exception_refs.is_empty() {
        return Ok(());
    }

    tracing::info!(
        target: "adapter_ews::sync",
        exceptions = exception_refs.len(),
        "GetItem fan-out for the occurrences' own items",
    );

    let mut own_by_id: std::collections::HashMap<String, crate::mapping::ParsedItem> =
        std::collections::HashMap::new();
    for batch in exception_refs.chunks(GET_ITEM_BATCH_SIZE) {
        let body = crate::soap::get_exception_items(batch);
        // `post_soap_raw` skips the fault check so a per-item Error (a deleted or
        // inaccessible occurrence) doesn't poison the whole batch; the successful
        // rows still parse. Transport failures still surface as `Err` here.
        let xml = client.post_soap_raw(body).await?;
        // A fault for the WHOLE batch parses as "no items", which used to read
        // as "nothing changed" and left every occurrence with the series'
        // content, silently. Name it — the code and the ids it hit — and go on
        // to the next batch; the per-item tolerance above is untouched.
        if let Err(err) = crate::soap::check_for_fault(&xml) {
            // A busy server is no answer about these occurrences (decision
            // 270): the drain fails without persisting, and the cache keeps
            // what it had rather than the series' content in their place.
            if crate::busy_detail(&err).is_some() {
                return Err(err);
            }
            tracing::warn!(
                target: "adapter_ews::sync",
                error = %err,
                ids = ?batch.iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>(),
                "the server refused a whole batch of occurrence items; \
                 those occurrences keep the series' content for now",
            );
            continue;
        }
        let parsed = crate::mapping::parse_get_calendar_items_response(&xml)?;
        for exc in parsed {
            own_by_id.insert(exc.item_id.clone(), exc);
        }
    }

    if own_by_id.is_empty() {
        return Ok(());
    }
    // Stamped across EVERY cached master, not only the ones just enriched:
    // the request list above may hold occurrences of a master enriched long
    // ago, and dropping their answers on the floor would mean asking for them
    // again on every drain, for ever.
    for it in state.items.values_mut() {
        for ov in it.modified_occurrences.iter_mut() {
            let Some(own) = own_by_id.get(&ov.item_id) else {
                continue;
            };
            ov.cancelled = crate::mapping::resolve_cancelled(own);
            // The item must still fill the slot the master named. A server
            // that answers for another slot has moved the occurrence under
            // us, and inheriting the series' content is the safe reading.
            match own.original_start {
                Some(slot) if slot != ov.original_start => {
                    tracing::warn!(
                        target: "adapter_ews::sync",
                        item = %ov.item_id,
                        expected = %ov.original_start,
                        answered = %slot,
                        "an occurrence item answered for another slot; keeping the series' content",
                    );
                    ov.own = None;
                }
                _ => ov.own = Some(Box::new(own.clone())),
            }
        }
    }
    Ok(())
}

/// Create a new calendar item in `calendar_id`. Returns the
/// freshly-saved event with the server-assigned ItemId in
/// `Event.id`, prefixed with the CalendarItemType so the next
/// edit/delete cycle routes correctly.
///
/// Implementation note: a plain create issues no follow-up `GetItem`
/// to reconstruct the full event from the server. The fields we have
/// on the `NewEvent` are already canonical (the user just typed them
/// in), so we mint the resulting `Event` locally from the request
/// payload and only pull the freshly assigned ItemId from the
/// response. That's one round-trip instead of two. A series with
/// deleted occurrences from the device's today on, or with changed
/// ones, takes several requests, and the ChangeKey it returns is the
/// one of its last read of the series (`series_create`).
pub async fn create_event(
    client: &EwsClient,
    calendar_id: &str,
    mut event: NewEvent,
    server_zones: Option<&ServerTimeZones>,
) -> EwsResult<Event> {
    // Someone else's meeting from a file goes in the way Exchange takes one:
    // as their request, made an appointment by a tentative reply (I6).
    let own = own_address(client);
    if let Some(organizer) = cal_core::attendee::invitation_organizer(&event, own.as_deref()) {
        return crate::kept_invitation::create(
            client,
            calendar_id,
            &event,
            &organizer,
            own.as_deref(),
        )
        .await;
    }
    // One the caller gave is sent under again: what is left unfinished here is
    // brought to its end then.
    let keyed = event.key.is_some();
    event
        .key
        .get_or_insert_with(|| uuid::Uuid::new_v4().to_string());
    // A meeting whose invitations the user sends as a file needs its UID at
    // once, for the first file: Exchange keeps one given on create (ICS-6)
    // and hands back none of its own until the next read.
    let event = with_uid_for_files(event);
    // Exchange takes a series' rule but not its deleted and changed
    // occurrences: such a series is created bare and they are deleted and
    // written again one by one (decisions 202-213, 225, 263-266). The surfaces
    // wait for it (`createRunsInSteps`: an invitation kept went in above, its
    // deletions with its request).
    let budget = event.settle_budget();
    crate::series_create::create(
        client,
        calendar_id,
        event,
        keyed,
        server_zones,
        &chrono::Local,
        Utc::now(),
        budget,
        crate::series_create::Pacing::EXCHANGE,
    )
    .await
}

/// The id of the event `create_event` made of `event` under `key`, `None`
/// where the calendar holds none.
pub async fn created_event_id(
    client: &EwsClient,
    calendar_id: &str,
    event: &NewEvent,
    key: &str,
) -> EwsResult<Option<String>> {
    let found = created_item(client, calendar_id, key).await?;
    let kind = crate::series_create::created_kind(event);
    Ok(found.map(|item| encode_event_id(kind, &item.id, item.change_key.as_deref())))
}

/// The item of the folder `folder` that was created under `key`.
pub(crate) async fn created_item(
    client: &EwsClient,
    folder: &str,
    key: &str,
) -> EwsResult<Option<crate::mapping::ItemRef>> {
    let (folder_id, change_key) = split_calendar_id(folder);
    let envelope = find_item_by_key(&folder_id, change_key.as_deref(), key);
    let response = client.post_soap(envelope).await?;
    crate::series_create::found_item(&response)
}

/// `event` with a UID of its own where it is a meeting whose invitations the
/// user sends as a file and it names none.
fn with_uid_for_files(mut event: NewEvent) -> NewEvent {
    if event.invites_by_file
        && !event.attendees.is_empty()
        && event
            .uid_to_keep
            .as_deref()
            .is_none_or(|uid| uid.trim().is_empty())
    {
        let own = || uuid::Uuid::new_v4().to_string();
        let key = event.key.clone().unwrap_or_else(own);
        event.uid_to_keep = Some(format!("{key}@aperio"));
    }
    event
}

/// The mailbox's own SMTP address, as far as the account says it.
///
/// EWS has no cheap "who am I" call (Autodiscover/GetUserSettings is
/// heavyweight). The configured login is the SMTP address on the vast majority
/// of Exchange/Outlook setups; when it isn't an email (e.g. `DOMAIN\user`), it
/// cannot be matched against attendee addresses, so it is `None` rather than a
/// guess.
pub fn own_address(client: &EwsClient) -> Option<String> {
    let username = client.credentials.username.trim();
    (username.contains('@') && !username.contains('\\')).then(|| username.to_string())
}

/// Update an existing calendar item with the supplied event payload.
/// Fields with a value are set; some emptied ones become DeleteItemField
/// blocks so EWS clears them server-side (see
/// [`crate::mapping::event_to_update_field_xml_in`]).
///
/// A plain occurrence id resolves to its series master (`GetItem` with
/// `RecurringMasterItemId`), and the edit applies to the whole series. An
/// override id (`{master}::rid::{original_start}`) resolves to the exception's
/// own item through `resolve_override_target`; that update never deletes
/// `calendar:Recurrence`, which Exchange refuses on an exception
/// (`ErrorInvalidPropertyDelete`), and the event comes back with its override
/// id unchanged and the exception's new ChangeKey as `etag`. Skipping an
/// occurrence goes through `add_event_exdate`.
///
/// Exchange will not move an exception onto or past a neighbouring occurrence
/// of its series (`ErrorOccurrenceCrossingBoundary`; Outlook has the same
/// rule), nor let its time overlap one (`ErrorOccurrenceTimeSpanTooBig`).
/// Such an exception is detached instead, see [`detach_exception`], the way
/// Aperio moves every unchanged occurrence on its own.
/// The kind of id an updated item comes back under: what the update left it,
/// as the next read mints it from its `CalendarItemType`. A single stays a
/// single and a series-wide write (a master, or a master resolved from an
/// occurrence) ends on the master — unless the update gave the item a rule or
/// deleted its rule: then it is a series, or a single, now. Minting the kind
/// the id was sent with handed back an id no read produces, and whatever
/// followed it (a group's member, a group dialog) looked for nothing (Toni's
/// manual round, 2026-11-28).
///
/// An exception keeps the override id it was written through: that id names
/// the occurrence, and its own ItemId is looked up live on every write
/// (`resolve_override_target`). Minting a new id from the exception's ItemId
/// would turn it into a series head for the next edit.
fn saved_kind(sent: EventIdKind, recurs: Option<bool>) -> EventIdKind {
    match (sent, recurs) {
        (EventIdKind::Exception, _) => EventIdKind::Exception,
        (_, Some(true)) => EventIdKind::RecurringMaster,
        (_, Some(false)) | (EventIdKind::Single, None) => EventIdKind::Single,
        (_, None) => EventIdKind::RecurringMaster,
    }
}

pub async fn update_event(
    client: &EwsClient,
    event: &Event,
    server_zones: Option<&ServerTimeZones>,
) -> EwsResult<Event> {
    let decoded = decode_event_id(&event.id);
    let target = resolve_write_target(client, &decoded).await?;
    // The provider's own copy, so the update writes what the edit CHANGED
    // rather than every field the row happens to carry (decision 58a). Read
    // here, after the target is resolved: an exception's own ItemId is only
    // known once `resolve_write_target` has found it.
    //
    // An exception is never written without its own copy: every field written
    // blind there is exactly the round-5 defect. What the user is told depends
    // on what went wrong (decision 92: say it). A failed request keeps its own
    // error — a dropped connection, an expired sign-in, a busy or vanished
    // item are not facts about the occurrence, and a retry or a new sign-in
    // may well work. Only an answer that arrives WITHOUT the occurrence's copy
    // is the refusal.
    let mut read_error = None;
    let copy = match read_before(client, &target, &event.calendar_id).await {
        Ok(None) if target.kind == EventIdKind::Exception => {
            tracing::warn!(
                target: "adapter_ews::write",
                event_id = %event.id,
                "the server answered without the occurrence's own copy; refusing to write",
            );
            return Err(EwsError::refused(
                cal_core::WriteRefusal::OccurrenceNotWritable,
                "own-copy-unreadable",
            ));
        }
        Ok(found) => found,
        Err(err) if target.kind == EventIdKind::Exception => {
            tracing::warn!(
                target: "adapter_ews::write",
                ?err,
                event_id = %event.id,
                "the occurrence's own copy could not be read; nothing is written",
            );
            return Err(err);
        }
        Err(err) => {
            // A single: the row is the user's own, so it is written without a
            // comparison — every field the host did not mark as left alone
            // (decision 106). Whether it is written at all is known only once
            // the update is built; that is logged below. A series head is not
            // written without its copy (248, below).
            tracing::warn!(
                target: "adapter_ews::write",
                ?err,
                event_id = %event.id,
                "the current copy could not be read",
            );
            read_error = Some(err);
            None
        }
    };
    // A series head is never written blind (decision 248): what Exchange holds
    // of it — its changed and deleted occurrences, which a rewrite of its start,
    // zone or pattern drops — is unknown without the copy. Nothing is sent, as
    // for an all-day day below; a failed sign-in or a vanished item keeps its
    // own error.
    if target.kind == EventIdKind::RecurringMaster && copy.is_none() {
        let why = read_error.as_ref().map_or_else(
            || "the server answered without the item".into(),
            ToString::to_string,
        );
        tracing::warn!(
            target: "adapter_ews::write",
            event_id = %event.id,
            %why,
            "a series is not written without its current copy; nothing is written",
        );
        if let Some(err) = read_error.take_if(|err| keeps_its_own_error(err)) {
            return Err(err);
        }
        return Err(EwsError::refused(
            cal_core::WriteRefusal::CopyUnreadable,
            why,
        ));
    }
    let (before, stored, series) = match copy {
        Some(copy) => (Some(copy.event), copy.zones, copy.series),
        None => (None, crate::mapping::StoredZones::default(), None),
    };
    // Not the version the user saw: nothing is written, and the host lays the edit
    // over what stands there now. A raw occurrence id is left out: it resolves to
    // its series, whose version its row never named.
    if decoded.recurrence_id.is_some() || !decoded.kind.is_occurrence_like() {
        let held = before.as_ref().and_then(|b| b.etag.as_deref());
        still_as_seen(seen_key(event.etag.as_deref()), held)?;
    }
    // Without the copy the zones the item is stored in are unknown, and an
    // all-day day is never written blind (decision 237). Nothing is sent, and
    // the error says so: `copy-unreadable`, with the read's own failure (or an
    // answer without the item) as its detail. Returned as the read's error, a
    // dropped connection read as a write that may have landed, and a split
    // kept its new part next to the uncut series (decision 144). A failed
    // sign-in or an item that is gone stays itself, as the same edit of a
    // timed appointment reports it: "try again" would not help, and both
    // already count as nothing written.
    let plan = match crate::mapping::plan_update_in(
        event,
        before.as_ref(),
        &stored,
        server_zones,
        target.kind,
        &chrono::Local,
    ) {
        Err(
            err @ EwsError::Refused {
                refusal: cal_core::WriteRefusal::DayZoneUnreadable,
                ..
            },
        ) if before.is_some() => {
            tracing::warn!(
                target: "adapter_ews::write",
                event_id = %event.id,
                %err,
                "a day counted on a zone Aperio cannot read (an all-day day, 237, or a cut's end, 256); nothing is written",
            );
            return Err(err);
        }
        Err(EwsError::Refused {
            refusal: cal_core::WriteRefusal::DayZoneUnreadable,
            ..
        }) => {
            let why = read_error.as_ref().map_or_else(
                || "the server answered without the item".into(),
                ToString::to_string,
            );
            tracing::warn!(
                target: "adapter_ews::write",
                event_id = %event.id,
                %why,
                "an all-day day is not written without the current copy; nothing is written",
            );
            if let Some(err) = read_error.take_if(|err| keeps_its_own_error(err)) {
                return Err(err);
            }
            return Err(EwsError::refused(
                cal_core::WriteRefusal::CopyUnreadable,
                why,
            ));
        }
        other => other?,
    };
    let (set_xml, delete_xml) = (plan.set.as_str(), plan.del.as_str());
    // Nothing to write. Asked of the BUILT XML, not of the diff: the diff can
    // report attendees changed while `keep_attendees` suppresses that block,
    // and an `UpdateItem` with an empty `<t:Updates>` is a fault. This sits
    // AFTER `resolve_write_target`, so an occurrence that is no longer an
    // exception in its series is still refused rather than reported saved.
    if set_xml.is_empty() && delete_xml.is_empty() {
        tracing::info!(
            target: "adapter_ews::write",
            event_id = %event.id,
            "nothing changed; sending no update",
        );
        return Ok(Event {
            etag: before
                .as_ref()
                .and_then(|b| b.etag.clone())
                .or_else(|| event.etag.clone()),
            updated_at: Utc::now(),
            accepts_exception_loss: false,
            occurrence_shift_minutes: None,
            ..event.clone()
        });
    }
    // Decisions 243-253: an update that writes a series' start and end at
    // new instants, the clock of its start's zone or its pattern again makes
    // Exchange drop every changed and deleted occurrence of it (the zone-first
    // live test, L3a, M3, M6; round 6, P1, P2); its end's zone alone, where
    // both edges are stored on a named zone, does not (live round F7, B8, C1
    // to C4). The deleted ones Aperio deletes again afterwards where it can
    // tell where they stand (253); the changed ones,
    // and deleted ones it cannot place, are lost, and that is asked first:
    // without the user's consent nothing is sent, and the refusal says what
    // would be rewritten and how many changed and deleted ones would be lost,
    // counted from the copy just read (252).
    let restore = match (plan.rewrite, series.as_ref()) {
        (Some(rewrite), Some(shape)) if shape.changed > 0 || !shape.deleted.is_empty() => {
            let placeable = plan.placement != crate::mapping::Placement::Unknown;
            let deleted_lost = if placeable { 0 } else { shape.deleted.len() };
            if shape.changed + deleted_lost > 0 && !event.accepts_exception_loss {
                tracing::info!(
                    target: "adapter_ews::write",
                    event_id = %event.id,
                    rewrite = rewrite.token(),
                    changed = shape.changed,
                    deleted = deleted_lost,
                    "the update would drop occurrences of the series; asking first",
                );
                return Err(EwsError::ExceptionsWouldBeLost {
                    loss: cal_core::SeriesLoss::new(rewrite, shape.changed, deleted_lost),
                });
            }
            if placeable {
                shape.deleted.clone()
            } else {
                Vec::new()
            }
        }
        _ => Vec::new(),
    };
    if before.is_none() {
        tracing::warn!(
            target: "adapter_ews::write",
            event_id = %event.id,
            "writing a single without the current copy: every field not kept",
        );
    }
    // Removed invitees count too: with every one removed (`clear_attendees`)
    // they may still get a cancellation (decision 74a).
    // Never for a meeting whose invitations the user sends as a file (X1).
    let notify = event.send_invitations
        && (!event.attendees.is_empty() || event.clear_attendees)
        && !event.invites_by_file;
    // The version the update is applied to is the one the read answered with,
    // not the one the id was minted with (decision 58a). The set is a delta
    // against THAT copy, so that copy is what it belongs on: a change somebody
    // made since the read is refused (`update_calendar_item`).
    let change_key = before
        .as_ref()
        .and_then(|b| b.etag.clone())
        .or_else(|| target.change_key.clone());
    let envelope = update_calendar_item(
        &target.item_id,
        change_key.as_deref(),
        set_xml,
        delete_xml,
        notify,
    );
    let response = match client.post_soap(envelope).await {
        Err(EwsError::Soap { code, .. })
            if target.kind == EventIdKind::Exception
                && crate::series_create::crosses_a_neighbour(&code) =>
        {
            // The detached single is CREATED, and a create writes everything
            // it has. What the user did not touch is the occurrence's own, not
            // whatever this device's row said (decision 106): an exception is
            // never written without its own copy, so `before` is here. Its
            // zones are the edit's, the series' its row was read with (E6,
            // 4e): that copy carries none.
            let detached = match before.as_ref() {
                Some(own) => cal_core::event_diff::take_kept_content(event, own),
                None => event.clone(),
            };
            return detach_exception(client, &detached, &target, server_zones).await;
        }
        Err(EwsError::Soap { code, message, .. }) if is_changed_code(&code) => {
            return Err(EwsError::Conflict(message));
        }
        other => other?,
    };
    let mut item_ref = parse_first_item_id(&response)?;
    // The update landed. The deleted occurrences it brought back are deleted
    // again where they now stand (decision 253); any that cannot be confirmed
    // or deleted is named on the event that comes back, so the surfaces say
    // so, and any Exchange only had no time for is named apart, so the host
    // deletes it later. Deleting an occurrence changes the series' ChangeKey,
    // so the series is read once more for it, unless Exchange has no time.
    let mut back = Back::default();
    if let (false, Some(shape)) = (restore.is_empty(), series.as_ref()) {
        back = restore_deletions(
            client,
            &target.item_id,
            shape,
            stored.start.as_ref(),
            Restore {
                placement: plan.placement,
                written_start: plan.written_start,
                written_all_day: plan.written_all_day,
                written_clock: plan.written_clock.clone(),
                notify,
                // Each one left of a meeting whose guests were told would ask
                // for its own cancellation, so there the save takes its time.
                within: (!notify).then_some(cal_core::SERIES_WITH_DELETIONS.settle),
            },
            &restore,
        )
        .await;
        if back.left.is_empty() {
            if let Ok(Some(change_key)) = current_change_key(client, &target.item_id).await {
                item_ref.change_key = Some(change_key);
            }
        }
    }
    let new_id = match saved_kind(target.kind, plan.recurs) {
        EventIdKind::Exception => event.id.clone(),
        kind => encode_event_id(kind, &item_ref.id, item_ref.change_key.as_deref()),
    };
    Ok(Event {
        id: new_id,
        etag: item_ref.change_key,
        updated_at: Utc::now(),
        // The consent was for this write; the event that comes back is reused
        // for later ones (the carry offer), which must ask again.
        accepts_exception_loss: false,
        occurrence_shift_minutes: None,
        deletions_not_restored: back.told,
        deletions_left: back.left,
        last_look_error: None,
        ..event.clone()
    })
}

/// Delete again the occurrences of a series the user had deleted and an
/// update brought back (decision 253), where they now stand: each moved as
/// the series' first occurrence moved, on the clocks before and after
/// ([`Placement::Shifted`](crate::mapping::Placement::Shifted)), or at its
/// own instant under a new pattern
/// ([`Placement::Same`](crate::mapping::Placement::Same)), where that pattern
/// still has it.
///
/// Each is found as `delete_series_occurrence` finds one: the index the
/// series' rule gives, then that index and its neighbours read from the
/// server; only an occurrence whose start is exactly the one expected is
/// deleted (live round 6, R1-R3). Where the update told the attendees
/// (`notify`), the series they were sent has it again, so they are told it is
/// cancelled again too; otherwise it goes without a cancellation.
///
/// Nothing came back where the series, read index by index, steps over the
/// place: from an occurrence before it, or the series' start, straight to one
/// after it, or the series' end — it now begins or ends beyond the place, or
/// a new pattern no longer has it. Nor where the index the rule gives is a
/// deletion Exchange kept. An index this restore has just deleted again
/// stands for the occurrence it held, not for the place. Anything else — an
/// occurrence at the place that is not the one expected, a probe that could
/// not be read, a delete that failed — is returned: where it now stands, as
/// the read anchors a day for an all-day series, so the surfaces name the day
/// the user sees. Where the series cannot be read again, every one is
/// returned, moved as the update moved the first start, on the kind and the
/// clock the update left the series on.
///
/// Once Exchange has no time or cannot be reached ([`has_no_time`]), or
/// [`Restore::within`] is over, nothing more is sent: what is not deleted by
/// then is returned as [`Back::left`], for the host to delete later.
async fn restore_deletions(
    client: &EwsClient,
    master_id: &str,
    before: &SeriesShape,
    old_clock: Option<&crate::mapping::DayZone>,
    restore: Restore,
    deleted: &[DateTime<Utc>],
) -> Back {
    use crate::mapping::Placement;
    let Restore {
        placement,
        written_start,
        written_all_day,
        written_clock,
        notify,
        within,
    } = restore;
    let until = within.map(|time| tokio::time::Instant::now() + time);
    let mut turned_away = false;
    let wall = |when: DateTime<Utc>, clock: Option<&crate::mapping::DayZone>| {
        clock.and_then(|zone| zone.wall(when))
    };
    // The wall time a deleted occurrence was scheduled at on the old clock: its
    // day at the series' own time of day. One a change of the clock pushed
    // past its gap was still scheduled at that time, and that schedule is what
    // a move moves.
    let series_time = wall(before.start, old_clock).map(|first| first.time());
    let scheduled = |gone: DateTime<Utc>| {
        wall(gone, old_clock).map(|at| match series_time {
            Some(time) => at.date().and_time(time),
            None => at,
        })
    };
    // Where a deleted occurrence stands now, as far as the update itself says:
    // moved on the clocks as the first start it wrote.
    let shifted = |gone: DateTime<Utc>| match (placement, written_start) {
        (Placement::Shifted, Some(written)) => {
            let moved = wall(written, written_clock.as_ref())
                .zip(wall(before.start, old_clock))
                .map(|(now, then)| now - then);
            moved_on_clocks(
                gone,
                scheduled(gone),
                written_clock.as_ref(),
                moved,
                written - before.start,
            )
        }
        _ => gone,
    };
    // The series as Exchange holds it now: its rule, first start and zone.
    let now = match client
        .post_soap(crate::soap::get_calendar_items_with_recurrence(&[(
            master_id.to_string(),
            None,
        )]))
        .await
        .and_then(|xml| crate::mapping::parse_get_calendar_items_response(&xml))
    {
        Ok(items) => items.into_iter().find(|it| it.item_id == master_id),
        Err(err) => {
            tracing::warn!(target: "adapter_ews::write", %err, "the series could not be read again; its deleted occurrences stay back");
            turned_away = has_no_time(&err);
            None
        }
    };
    let Some((rule, first, new_clock, all_day)) = now.as_ref().and_then(|item| {
        Some((
            item.recurrence.as_ref()?,
            item.start?,
            crate::mapping::StoredZones::of(item).start,
            item.is_all_day,
        ))
    }) else {
        // Where they stand, as the update moved them: a day where it left the
        // series all-day, read on the clock it left it on; an instant where it
        // gave it a time.
        let stand = deleted.iter().map(|&gone| {
            let near = shifted(gone);
            if written_all_day {
                crate::mapping::all_day_anchor(near, written_clock.as_ref())
            } else {
                near
            }
        });
        let mut back = Back::default();
        match turned_away {
            true => back.left.extend(stand),
            false => back.told.extend(stand),
        }
        return back;
    };
    // The day the user sees, for one that is returned.
    let as_seen = |when: DateTime<Utc>| {
        if all_day {
            crate::mapping::all_day_anchor(when, new_clock.as_ref())
        } else {
            when
        }
    };
    // How far the first occurrence moved on the series' clocks.
    let first_moved = wall(first, new_clock.as_ref())
        .zip(wall(before.start, old_clock))
        .map(|(now, then)| now - then);
    let mut back = Back::default();
    // The occurrences this restore has deleted again, by index, with where
    // they stood: a probe of one answers "deleted" for it.
    let mut deleted_again: Vec<(u32, DateTime<Utc>)> = Vec::new();
    for &gone in deleted {
        // Where it is expected now — the index is read from it, and it is
        // named there if it cannot be confirmed — and exactly, by the test its
        // start must pass: moved on the clocks as the first occurrence moved,
        // or at its own instant.
        let (near, moved_by) = match (placement, first_moved) {
            (Placement::Shifted, Some(moved)) => (
                moved_on_clocks(
                    gone,
                    scheduled(gone),
                    new_clock.as_ref(),
                    Some(moved),
                    first - before.start,
                ),
                Some((scheduled(gone), moved)),
            ),
            (Placement::Same, _) => (gone, None),
            _ => {
                back.told.push(as_seen(shifted(gone)));
                continue;
            }
        };
        if turned_away || until.is_some_and(|until| tokio::time::Instant::now() >= until) {
            back.left.push(as_seen(near));
            continue;
        }
        // A moved schedule that falls into a gap of the new clock has no wall
        // time to match: the occurrence stands where the gap pushes it, which
        // is `near`.
        let matches = |start: DateTime<Utc>| match moved_by {
            Some((then, moved)) => {
                then.zip(wall(start, new_clock.as_ref()))
                    .is_some_and(|(then, now)| now - then == moved)
                    || start == near
            }
            None => start == gone,
        };
        let side_of = |start: DateTime<Utc>| {
            if (start - near).abs() < chrono::Duration::hours(12) {
                Side::Place
            } else if start < near {
                Side::Before
            } else {
                Side::After
            }
        };
        // Without an index from the rule — it has no occurrence up to two
        // days after the place, or it cannot be expanded — the series is read
        // from its first occurrence.
        let candidate = crate::mapping::nominal_occurrence_index(rule, first, near).unwrap_or(1);
        // Index 0 is the series' start, before every place.
        let mut sides = vec![(0, Side::Before)];
        let mut found = None;
        for index in candidate_indices(candidate) {
            let side = match probe_occurrence(client, master_id, index).await {
                Probe::At(start) if matches(start) => {
                    found = Some((index, start));
                    break;
                }
                Probe::At(start) => side_of(start),
                Probe::Deleted => deleted_again
                    .iter()
                    .find(|(again, _)| *again == index)
                    .map_or(Side::Kept, |&(_, start)| side_of(start)),
                Probe::PastEnd => Side::After,
                Probe::Unreadable => Side::Unknown,
                Probe::Later => {
                    turned_away = true;
                    break;
                }
            };
            sides.push((index, side));
        }
        let side_at = |index: u32| {
            sides
                .iter()
                .find(|(at, _)| *at == index)
                .map(|&(_, side)| side)
        };
        // Nothing came back: no occurrence stands at the place, and the
        // series steps over it or the rule's index is a kept deletion.
        let nothing_back = !sides.iter().any(|&(_, side)| side == Side::Place)
            && (sides.iter().any(|&(index, side)| {
                side == Side::Before && side_at(index + 1) == Some(Side::After)
            }) || side_at(candidate) == Some(Side::Kept));
        match found {
            Some((index, start)) => {
                let envelope = delete_occurrence_item(master_id, None, index, notify);
                match client.post_soap(envelope).await {
                    Ok(_) => deleted_again.push((index, start)),
                    Err(err) if has_no_time(&err) => {
                        tracing::warn!(target: "adapter_ews::write", %err, index, "Exchange has no time to delete an occurrence again; left for later");
                        turned_away = true;
                        back.left.push(as_seen(start));
                    }
                    Err(err) => {
                        tracing::warn!(target: "adapter_ews::write", %err, index, "a deleted occurrence came back and could not be deleted again");
                        // Named where it was read to stand.
                        back.told.push(as_seen(start));
                    }
                }
            }
            None if turned_away => back.left.push(as_seen(near)),
            None if nothing_back => {}
            None => {
                tracing::warn!(target: "adapter_ews::write", %near, ?sides, "a deleted occurrence may have come back where it could not be confirmed");
                back.told.push(as_seen(near));
            }
        }
    }
    back
}

/// Whether Exchange is busy or cannot be reached just now, so the same request
/// may go through later. A lost answer counts: deleting an occurrence again
/// that is gone already finds it gone.
fn has_no_time(err: &EwsError) -> bool {
    crate::busy_detail(err).is_some()
        || matches!(err, EwsError::Unreached(_) | EwsError::Network(_))
}

/// The occurrences [`restore_deletions`] did not take out again, each where it
/// now stands.
#[derive(Debug, Default)]
struct Back {
    /// Not confirmed, or refused: only the user can delete it
    /// ([`Event::deletions_not_restored`]).
    told: Vec<DateTime<Utc>>,
    /// Exchange had no time for it ([`Event::deletions_left`]).
    left: Vec<DateTime<Utc>>,
}

/// Where an occurrence at `gone`, scheduled at the wall time `then` on the old
/// clock, stands once its series moved by `moved` on the clocks: `then`
/// moved, read on `new` — as Exchange moves every occurrence of a moved series
/// (round 6, R1-R3), so a move across a change of daylight saving time, or
/// into a zone that changes on other days, keeps its wall time, and one that
/// lands in a gap is pushed past it. By `utc_moved` where a clock cannot say.
fn moved_on_clocks(
    gone: DateTime<Utc>,
    then: Option<chrono::NaiveDateTime>,
    new: Option<&crate::mapping::DayZone>,
    moved: Option<chrono::Duration>,
    utc_moved: chrono::Duration,
) -> DateTime<Utc> {
    then.zip(moved)
        .zip(new)
        .and_then(|((then, moved), zone)| zone.instant_of(then + moved))
        .unwrap_or(gone + utc_moved)
}

/// How [`restore_deletions`] places and deletes, from the update it follows.
#[derive(Debug, Clone)]
struct Restore {
    placement: crate::mapping::Placement,
    /// The first start the update wrote, as it went on the wire.
    written_start: Option<DateTime<Utc>>,
    /// Whether the update left the series all-day, and the clock it left it
    /// on: an all-day day is anchored on them when the series cannot be read
    /// again.
    written_all_day: bool,
    written_clock: Option<crate::mapping::DayZone>,
    /// Whether the update told the attendees.
    notify: bool,
    /// How long it may take before the rest is left for later; `None`: as long
    /// as it takes.
    within: Option<std::time::Duration>,
}

/// Where an index the restore read stands against the place a deleted
/// occurrence is expected at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    /// An occurrence, or the start of the series, before the place.
    Before,
    /// An occurrence at the place — within half a day of it, closer than any
    /// two of a series' occurrences stand — that is not the one expected.
    Place,
    /// An occurrence after the place, or the series' end.
    After,
    /// A deletion Exchange kept: where it stood is not said.
    Kept,
    /// An answer that says nothing.
    Unknown,
}

/// The ChangeKey Exchange holds for an item now.
async fn current_change_key(client: &EwsClient, item_id: &str) -> EwsResult<Option<String>> {
    let xml = client
        .post_soap(crate::soap::get_calendar_items_with_recurrence(&[(
            item_id.to_string(),
            None,
        )]))
        .await?;
    Ok(crate::mapping::parse_get_calendar_items_response(&xml)?
        .into_iter()
        .find(|it| it.item_id == item_id)
        .and_then(|it| it.change_key))
}

/// The appointment of its own a changed occurrence becomes where Exchange does
/// not keep it in its series.
pub(crate) fn single_of(event: &Event) -> NewEvent {
    let mut single = NewEvent {
        // The exception's own organizer and who organizes it, so the rule
        // below can keep the organizer out of the invitees (decision 72a).
        organized_elsewhere: event.organized_elsewhere,
        organizer: event.organizer.clone(),
        title: event.title.clone(),
        description: event.description.clone(),
        location: event.location.clone(),
        start: event.start,
        end: event.end,
        all_day: event.all_day,
        recurrence: None,
        tzid: event.tzid.clone(),
        end_tzid: event.end_tzid.clone(),
        color_label: event.color_label.clone(),
        color_hex: event.color_hex.clone(),
        reminders: event.reminders.clone(),
        sound: event.sound.clone(),
        attendees: event.attendees.clone(),
        send_invitations: event.send_invitations,
        uid_to_keep: None,
        key: None,
        resumes: None,
        keeps_invitation: false,
        // Who invites stays the user's choice for the detached single.
        invites_by_file: event.invites_by_file,
        changed_occurrences: Vec::new(),
    };
    cal_core::attendee::guard_create(&mut single);
    with_uid_for_files(single)
}

/// Take an exception out of its series where Exchange will not have it at its
/// new time: create `event` as a single appointment of its own, then delete the
/// exception.
///
/// This is how Aperio moves any unchanged occurrence "only this one": out of
/// its series and on its own. It is reached only after Exchange refused the
/// write in place because of a neighbour
/// ([`crate::series_create::crosses_a_neighbour`]), and that refusal wrote
/// nothing, so the exception is still as it was.
///
/// Created first, so a failure halfway leaves a duplicate rather than a gap.
/// The delete sends no cancellation: the appointment still exists, it only
/// moved. The move stands also where that fails; the event that comes back is
/// the new single, and says that the exception is still there
/// (`Event::original_left_in`). The host deletes it by itself then. An error
/// instead would have it send the change again, and detach another single.
///
/// The single is created in the zones `event` carries, each edge its own: a
/// changed occurrence's row reads its series' (DESIGN-event-time-zone.md, E6;
/// step 4e). One the server cannot store falls away from it (F3, 41a), as
/// from any single; a series' zone is never looked up in its place.
async fn detach_exception(
    client: &EwsClient,
    event: &Event,
    exception: &WriteTarget,
    server_zones: Option<&ServerTimeZones>,
) -> EwsResult<Event> {
    let single = single_of(event);
    let mut created = create_event(client, &event.calendar_id, single, server_zones).await?;
    let envelope = delete_calendar_item(&exception.item_id, exception.change_key.as_deref(), false);
    if let Err(err) = client.post_soap(envelope).await {
        tracing::warn!(
            occurrence = %event.id,
            single = %created.id,
            %err,
            "the exception was detached as a single but stays in its series for now",
        );
        created.original_left_in = Some(OriginalLeft {
            container: event.calendar_id.clone(),
            deletion: match crate::busy_detail(&err) {
                Some(_) => OriginalDeletion::Busy,
                None => OriginalDeletion::Failed,
            },
        });
    }
    Ok(created)
}

/// The series head `master_id` names as Exchange holds it now, read by its
/// item id alone (a ChangeKey the caller holds may be stale), with each
/// changed occurrence's own item read the way a sync reads it
/// (`enrich_occurrence_details`). Its deleted occurrences are on the head's
/// list, as a sync reads them (`CalendarFeature::get_series_rows`).
pub async fn series_item(client: &EwsClient, master_id: &str) -> EwsResult<ParsedItem> {
    let decoded = decode_event_id(master_id);
    let xml = client
        .post_soap(crate::soap::get_calendar_items_with_recurrence(&[(
            decoded.item_id.clone(),
            None,
        )]))
        .await?;
    let item = crate::mapping::parse_get_calendar_items_response(&xml)?
        .into_iter()
        .find(|item| item.item_id == decoded.item_id)
        .ok_or_else(|| EwsError::Protocol(format!("series {master_id} could not be read")))?;
    let id = item.item_id.clone();
    let mut state = SyncedFolderState::default();
    state.items.insert(id.clone(), item);
    enrich_occurrence_details(client, &mut state, &[(id.clone(), None)]).await?;
    state
        .items
        .remove(&id)
        .ok_or_else(|| EwsError::Protocol(format!("series {master_id} could not be read")))
}

/// Move a series or single into another calendar folder of the mailbox with
/// `MoveItem`: the item keeps its UID, its changed occurrences and Aperio's
/// marker, and Exchange sends nothing (measured 2026-11-29,
/// `ews-invite verschieben`). The moved item has a new ItemId, which the
/// answer names; it is then read back under `to_calendar_id`. A read that
/// fails leaves the move standing and is said in the result (review round 4,
/// finding 1). An occurrence is refused: a move takes the whole series.
pub async fn move_event(
    client: &EwsClient,
    event_id: &str,
    to_calendar_id: &str,
) -> EwsResult<cal_core::MovedEvent> {
    let decoded = decode_event_id(event_id);
    if decoded.recurrence_id.is_some() || decoded.kind.is_occurrence_like() {
        return Err(EwsError::Config(format!(
            "'{event_id}' names one occurrence; a move takes its whole series"
        )));
    }
    let (folder_id, _) = split_calendar_id(to_calendar_id);
    let answer = client
        .post_soap(crate::soap::move_item(&decoded.item_id, &folder_id))
        .await?;
    let moved = parse_first_item_id(&answer)?;
    let id = encode_event_id(decoded.kind, &moved.id, moved.change_key.as_deref());
    let read = async {
        let detail = client
            .post_soap(crate::soap::get_calendar_items_with_recurrence(&[(
                moved.id.clone(),
                moved.change_key.clone(),
            )]))
            .await?;
        let item = crate::mapping::parse_get_calendar_items_response(&detail)?
            .into_iter()
            .find(|item| item.item_id == moved.id)
            .ok_or_else(|| EwsError::Protocol("the moved item could not be read back".into()))?;
        crate::mapping::to_event(item, to_calendar_id)
    };
    Ok(match read.await {
        Ok(event) => cal_core::MovedEvent {
            id: event.id.clone(),
            calendar_id: to_calendar_id.to_string(),
            event: Some(event),
            read_error: None,
        },
        Err(err) => cal_core::MovedEvent {
            id,
            calendar_id: to_calendar_id.to_string(),
            event: None,
            read_error: Some(crate::to_core_error(err).to_write_error()),
        },
    })
}

/// Delete an appointment or a whole series. `seen` is the version the user saw:
/// where Exchange holds another by now, nothing is deleted. `DeleteItem` has no
/// setting that asks for it, so the version is read right before.
pub async fn delete_event(
    client: &EwsClient,
    event_id: &str,
    seen: Option<&str>,
    send_cancellations: bool,
) -> EwsResult<()> {
    let decoded = decode_event_id(event_id);
    let mut target = match decoded.recurrence_id {
        Some(slot) => match exception_target(client, &decoded, slot).await? {
            Some(target) => target,
            // It is no exception any more: gone, or as its series has it.
            None => {
                let (id, key) = (&decoded.item_id, decoded.change_key.as_deref());
                return delete_series_occurrence(client, id, key, slot, send_cancellations).await;
            }
        },
        None => resolve_write_target(client, &decoded).await?,
    };
    if let (Some(seen), false) = (seen_key(seen), decoded.kind.is_occurrence_like()) {
        let held = current_change_key(client, &target.item_id).await?;
        still_as_seen(Some(seen), held.as_deref())?;
        target.change_key = held;
    }
    let envelope = delete_calendar_item(
        &target.item_id,
        target.change_key.as_deref(),
        send_cancellations,
    );
    client.post_soap(envelope).await?;
    Ok(())
}

/// The ChangeKey a row's version is. A changed occurrence whose own item could not
/// be read names none (`inherited:`, `override_without_its_copy`): its row says
/// what the series says.
fn seen_key(version: Option<&str>) -> Option<&str> {
    version.filter(|version| !version.starts_with("inherited:"))
}

/// [`EwsError::Conflict`] where Exchange holds another version than the one the
/// user saw. Nothing to say where either is not known.
pub(crate) fn still_as_seen(seen: Option<&str>, held: Option<&str>) -> EwsResult<()> {
    match (seen, held) {
        (Some(seen), Some(held)) if seen != held => Err(EwsError::Conflict(
            "the item has been changed since it was read".into(),
        )),
        _ => Ok(()),
    }
}

/// The codes of an `UpdateItem` whose ChangeKey is no longer the item's.
pub(crate) fn is_changed_code(code: &str) -> bool {
    matches!(code, "ErrorIrresolvableConflict" | "ErrorStaleObject")
}

/// Skip a single occurrence of a recurring series. EWS doesn't model
/// EXDATE as an editable property on the master — the equivalent is
/// to `DeleteItem` the specific occurrence id, which removes that
/// date from future expansions without touching the rest of the
/// series. We deliberately *do not* resolve to the master here.
///
/// Single (non-recurring) events shouldn't normally hit this path —
/// the frontend only offers "delete only this occurrence" on series
/// events — but if they do, we delete the row regardless, which is
/// the same result the user would get by clicking the regular
/// delete button.
pub async fn add_event_exdate(
    client: &EwsClient,
    event_id: &str,
    send_cancellations: bool,
) -> EwsResult<()> {
    let decoded = decode_event_id(event_id);
    // `DeleteItem` on the occurrence id removes just this date from the series.
    // With `send_cancellations` the organizer notifies attendees that this one
    // occurrence was cancelled (`SendToAllAndSaveCopy`); without it the drop is
    // silent (`SendToNone`), the plain "delete only this occurrence" behaviour.
    let envelope = delete_calendar_item(
        &decoded.item_id,
        decoded.change_key.as_deref(),
        send_cancellations,
    );
    client.post_soap(envelope).await?;
    Ok(())
}

/// The code of an occurrence that was deleted from its series.
pub(crate) const DELETED_OCCURRENCE: &str = "ErrorCalendarOccurrenceIsDeletedFromRecurrence";

/// The slot occurrence `index` (1-based) of a recurring master fills: its
/// `OriginalStart` for an exception, which stays put when the exception is
/// moved, else its `Start`. `Ok(None)` when there is none, as past the end of the
/// series (EWS returns a per-item `ResponseClass="Error"`, which parses to no
/// CalendarItem). Uses `post_soap_raw` so that out-of-range Error doesn't abort
/// via `check_for_fault`.
async fn occurrence_item(
    client: &EwsClient,
    master_id: &str,
    change_key: Option<&str>,
    index: u32,
) -> EwsResult<Option<(DateTime<Utc>, crate::mapping::ParsedItem)>> {
    let xml = client
        .post_soap_raw(get_occurrence_item(master_id, change_key, index))
        .await?;
    // A busy server says nothing about this index (decision 270): never
    // "past the series' end".
    if let Some(busy) = busy_answer(&xml) {
        return Err(busy);
    }
    let items = crate::mapping::parse_get_calendar_items_response(&xml)?;
    // Without the OriginalStart, an exception moved more than the tolerance
    // away from its slot never matched: the delete aborted, and a move that had
    // already created the new event left the exception behind as a duplicate.
    Ok(items
        .into_iter()
        .find_map(|it| it.original_start.or(it.start).map(|slot| (slot, it))))
}

/// What reading occurrence `index` of a series found, for
/// [`restore_deletions`]: an occurrence and its slot; none, because Exchange
/// says it is deleted, or past the series' end; nothing it can tell from; or
/// nothing yet, because Exchange has no time ([`has_no_time`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Probe {
    At(DateTime<Utc>),
    Deleted,
    PastEnd,
    Unreadable,
    Later,
}

/// [`occurrence_start`], telling "deleted" and "past the end" apart from each
/// other and from any other answer without an occurrence, which proves
/// nothing.
async fn probe_occurrence(client: &EwsClient, master_id: &str, index: u32) -> Probe {
    let xml = match client
        .post_soap_raw(get_occurrence_item(master_id, None, index))
        .await
    {
        Ok(xml) => xml,
        Err(err) => {
            tracing::warn!(target: "adapter_ews::write", %err, index, "an occurrence could not be read");
            return match has_no_time(&err) {
                true => Probe::Later,
                false => Probe::Unreadable,
            };
        }
    };
    if let Some(err) = busy_answer(&xml) {
        tracing::warn!(target: "adapter_ews::write", %err, index, "an occurrence could not be read");
        return Probe::Later;
    }
    let start = crate::mapping::parse_get_calendar_items_response(&xml)
        .ok()
        .and_then(|items| {
            items
                .into_iter()
                .find_map(|it| it.original_start.or(it.start))
        });
    match start {
        Some(start) => Probe::At(start),
        None if xml.contains(DELETED_OCCURRENCE) => Probe::Deleted,
        None if xml.contains("ErrorCalendarOccurrenceIndexIsOutOfRecurrenceRange") => {
            Probe::PastEnd
        }
        None => {
            tracing::warn!(target: "adapter_ews::write", index, "an occurrence's answer named none and no reason");
            Probe::Unreadable
        }
    }
}

/// The candidate InstanceIndexes to probe: the computed ordinal plus its
/// neighbours, clamped to `>= 1`. The ±1 covers a UTC-vs-local off-by-one at a
/// day boundary (see `nominal_occurrence_index`), which the server verify then
/// resolves.
fn candidate_indices(candidate: u32) -> Vec<u32> {
    let mut v = vec![candidate];
    if candidate > 1 {
        v.push(candidate - 1);
    }
    v.push(candidate + 1);
    v
}

/// Where the occurrence of the series `master_id` standing at `target` is on
/// the server: the InstanceIndex computed from the master's rule
/// (`candidate`), and the probed occurrence whose slot lands within the
/// tolerance of `target`, with its index and its own item — `None` where none
/// does. See [`delete_series_occurrence`] for why the index is computed and
/// then verified. `is_deleted`: the series names it among those that were deleted. What
/// Exchange answers for the computed index says nothing of that: the index may be
/// another occurrence's.
struct Located {
    candidate: u32,
    found: Option<(u32, crate::mapping::ParsedItem)>,
    is_deleted: bool,
}

async fn locate_occurrence(
    client: &EwsClient,
    master_id: &str,
    change_key: Option<&str>,
    target: DateTime<Utc>,
    what: &str,
) -> EwsResult<Located> {
    // Frontend and server expand the same rule, so the occurrence's Start lands
    // on `target`; allow a few hours for DST / zone skew while staying well under
    // any real inter-occurrence gap (daily = 24h).
    const TOLERANCE_SECS: i64 = 6 * 3600;

    // 1. Fetch the master's recurrence rule + anchor start.
    let master_xml = client
        .post_soap(crate::soap::get_calendar_items_with_recurrence(&[(
            master_id.to_string(),
            change_key.map(str::to_string),
        )]))
        .await?;
    let master = crate::mapping::parse_get_calendar_items_response(&master_xml)?
        .into_iter()
        .next()
        .ok_or_else(|| EwsError::Protocol(format!("recurring master not found for {what}")))?;
    let (Some(rec), Some(start)) = (master.recurrence.as_ref(), master.start) else {
        return Err(EwsError::Protocol(
            "recurring master carries no recurrence rule; cannot target an occurrence".into(),
        ));
    };

    // 2. The occurrence's nominal 1-based InstanceIndex from the pattern.
    let candidate =
        crate::mapping::nominal_occurrence_index(rec, start, target).ok_or_else(|| {
            EwsError::Protocol(format!(
                "could not compute the InstanceIndex for the occurrence at {target}"
            ))
        })?;

    // 3. Verify the candidate (and ±1) against the server: the occurrence
    //    whose real slot matches `target`, else none. On an all-day series the
    //    server's slot is midnight in the series' zone, and `target` the local
    //    midnight of that day — an occurrence the views expanded, or an override
    //    id (`override_slot`). Where Exchange names the series' zone, the
    //    server's slot is read in it (decision 217) and compared as the read
    //    anchors it: the day is exact, so a neighbour, a whole day away, never
    //    comes within the tolerance. Where it names none, the raw instants are
    //    compared as before, and a device far from the mailbox's zone aborts
    //    rather than trust a day the sample 13:45 in may get wrong.
    let day_zone = if master.is_all_day {
        crate::mapping::all_day_zone(&master)
    } else {
        None
    };
    let away = |slot: DateTime<Utc>| {
        let slot = match &day_zone {
            Some(zone) => crate::mapping::all_day_anchor(slot, Some(zone)),
            None => slot,
        };
        (slot - target).num_seconds().abs()
    };
    let mut deleted = master.deleted_occurrence_starts.iter();
    let is_deleted = deleted.any(|slot| away(*slot) <= TOLERANCE_SECS);
    let mut best: Option<(u32, i64, crate::mapping::ParsedItem)> = None;
    for index in candidate_indices(candidate) {
        if let Some((slot, item)) = occurrence_item(client, master_id, change_key, index).await? {
            let delta = away(slot);
            if best.as_ref().map(|(_, bd, _)| delta < *bd).unwrap_or(true) {
                best = Some((index, delta, item));
            }
        }
    }
    Ok(Located {
        candidate,
        found: best
            .filter(|(_, delta, _)| *delta <= TOLERANCE_SECS)
            .map(|(index, _, item)| (index, item)),
        is_deleted,
    })
}

/// Delete / cancel ONE occurrence of a recurring series addressed by its MASTER
/// id (`M:…`) + the occurrence's UTC instant `target`.
///
/// The read path only ever surfaces the master (the frontend expands the series
/// client-side), so "delete/cancel only this occurrence" hands us the master id.
/// `DeleteItem` on a master deletes the WHOLE series — so instead we address the
/// single occurrence by EWS `OccurrenceItemId(master, InstanceIndex)`.
///
/// InstanceIndex is the occurrence's position in the ORIGINAL recurrence pattern
/// (deletions leave index holes and do NOT renumber), so we compute it by
/// expanding the master's own recurrence rule (`nominal_occurrence_index`); a
/// date-based search over live occurrences is defeated by those holes. We then
/// GetItem-verify the candidate index — and its ±1 neighbours, to recover a
/// UTC-vs-local off-by-one — against the SERVER: only if a probed occurrence's
/// slot (an exception's `OriginalStart`, else its real Start) lands within a few
/// hours of `target` do we delete it, otherwise we ABORT rather than risk
/// removing the wrong date. One that is deleted already is [`EwsError::Gone`]. With
/// `send_cancellations` the deleted occurrence emails a per-occurrence CANCEL to attendees.
pub async fn delete_series_occurrence(
    client: &EwsClient,
    master_id: &str,
    change_key: Option<&str>,
    target: DateTime<Utc>,
    send_cancellations: bool,
) -> EwsResult<()> {
    let located =
        locate_occurrence(client, master_id, change_key, target, "occurrence delete").await?;
    match located.found {
        Some((index, _)) => {
            client
                .post_soap(delete_occurrence_item(
                    master_id,
                    change_key,
                    index,
                    send_cancellations,
                ))
                .await?;
            Ok(())
        }
        None if located.is_deleted => Err(EwsError::Gone(format!(
            "the occurrence at {target} is deleted already"
        ))),
        None => Err(EwsError::Protocol(format!(
            "could not confirm the occurrence at {target} on the server \
             (nearest computed index {}); not deleting to avoid removing the wrong date",
            located.candidate,
        ))),
    }
}

/// RSVP to ONE occurrence of a recurring series addressed by its MASTER id +
/// the occurrence's UTC instant `target`. The occurrence is found as for a
/// delete ([`locate_occurrence`]), and the response object references the
/// occurrence's OWN item: Exchange then answers that occurrence alone.
/// Referencing the master answers the whole series, and a decline then takes
/// the series out of the calendar (Toni, 2026-11-30: one occurrence declined
/// from Aperio declined the whole series). An occurrence the server does not
/// confirm is an error, never an answer to the series.
pub async fn respond_to_occurrence(
    client: &EwsClient,
    master_id: &str,
    change_key: Option<&str>,
    target: DateTime<Utc>,
    status: AttendeeStatus,
    send_response: bool,
) -> EwsResult<()> {
    let element = response_element(status)?;
    let located =
        locate_occurrence(client, master_id, change_key, target, "occurrence answer").await?;
    let Some((_, item)) = located.found else {
        return Err(EwsError::Protocol(format!(
            "could not confirm the occurrence at {target} on the server \
             (nearest computed index {}); not answering, so as not to answer the whole series",
            located.candidate,
        )));
    };
    client
        .post_soap(respond_to_meeting(
            &item.item_id,
            item.change_key.as_deref(),
            element,
            send_response,
        ))
        .await?;
    Ok(())
}

/// Resolve the (id, change_key) pair to use when writing against a
/// decoded Aperio event id. For Single / RecurringMaster the decoded
/// id is the target directly. An override id (`recurrence_id` set)
/// resolves to the exception's own pair with kind `Exception` through
/// [`resolve_override_target`], and an occurrence it cannot find is an
/// error, never widened to the series. Any other Occurrence / Exception
/// id asks the server for its master via a `GetItem` with the special
/// `RecurringMasterItemId` form and returns the master's pair with kind
/// `RecurringMaster`.
async fn resolve_write_target(
    client: &EwsClient,
    decoded: &DecodedEventId,
) -> EwsResult<WriteTarget> {
    // An override id — `{master}::rid::{original_start}`. Its `item_id` is the
    // SERIES head, so writing against it as-is edits or deletes every
    // occurrence. Resolve the exception's own item instead.
    //
    // This branch has to come first, and it has to be an error rather than a
    // fallback when the occurrence cannot be found. The id says the user is
    // acting on one instance; silently widening that to the series is the one
    // outcome nobody would ask for, and it is unrecoverable — Exchange does not
    // keep the pre-edit occurrences.
    if let Some(original_start) = decoded.recurrence_id {
        return resolve_override_target(client, decoded, original_start).await;
    }
    if !decoded.kind.is_occurrence_like() {
        return Ok(WriteTarget {
            kind: decoded.kind,
            item_id: decoded.item_id.clone(),
            change_key: decoded.change_key.clone(),
            series_zones: None,
        });
    }
    let envelope = get_recurring_master(&decoded.item_id, decoded.change_key.as_deref());
    let response = client.post_soap(envelope).await?;
    let master = parse_first_item_id(&response)?;
    Ok(WriteTarget {
        kind: EventIdKind::RecurringMaster,
        item_id: master.id,
        change_key: master.change_key,
        series_zones: None,
    })
}

/// The exception item behind a `…::rid::…` override id ([`exception_target`]). Where there
/// is none, the write is refused, not widened. The occurrence is gone from the series —
/// someone deleted it, or the series was rewritten — and the only other thing this function
/// could return is the series head, which would turn "edit this one" into "edit all of
/// them". Nothing was sent, and it would end the same way again: a refusal, never an answer
/// that may have landed.
async fn resolve_override_target(
    client: &EwsClient,
    decoded: &DecodedEventId,
    original_start: chrono::DateTime<chrono::Utc>,
) -> EwsResult<WriteTarget> {
    let target = exception_target(client, decoded, original_start).await?;
    target.ok_or_else(|| {
        tracing::warn!(
            target: "adapter_ews::write",
            series = %decoded.item_id,
            slot = %original_start.to_rfc3339(),
            "the occurrence is no longer an exception in the series; nothing is written",
        );
        EwsError::refused(
            cal_core::WriteRefusal::OccurrenceNotWritable,
            "no-exception",
        )
    })
}

/// The exception item behind a `…::rid::…` override id; `None` where its series has none
/// in that slot.
///
/// One `GetItem` against the series head, whose `ModifiedOccurrences` carry
/// each exception's own ItemId and ChangeKey — already parsed, see
/// [`crate::mapping::ModifiedOccurrence`]. Matched on `original_start`, the
/// RRULE slot the override displaces, which is the one value that stays put
/// when somebody moves the occurrence to another day.
///
/// Read live rather than baked into the id on purpose: a ChangeKey is an
/// optimistic-concurrency token that goes stale the moment anything else
/// touches the item, and an id that carried one would start failing writes
/// after any unrelated edit from Outlook.
async fn exception_target(
    client: &EwsClient,
    decoded: &DecodedEventId,
    original_start: chrono::DateTime<chrono::Utc>,
) -> EwsResult<Option<WriteTarget>> {
    // The series head's own ChangeKey rides along: GetItem accepts it and a
    // stale one is answered with the current item rather than a failure, so it
    // costs nothing and saves a round trip when it is fresh.
    let envelope = crate::soap::get_calendar_items_with_recurrence(&[(
        decoded.item_id.clone(),
        decoded.change_key.clone(),
    )]);
    let response = client.post_soap(envelope).await?;
    let items = crate::mapping::parse_get_calendar_items_response(&response)?;
    // The slot as the id names it (`override_slot`): the local midnight of the
    // day on an all-day series, and the raw instant on an id minted before
    // decision 215.
    let occurrence = items
        .iter()
        .flat_map(|item| item.modified_occurrences.iter().map(move |ov| (item, ov)))
        .find(|(item, ov)| crate::mapping::names_override(item, ov, original_start));
    Ok(occurrence.map(|(master, ov)| WriteTarget {
        kind: EventIdKind::Exception,
        item_id: ov.item_id.clone(),
        change_key: ov.change_key.clone(),
        series_zones: Some(crate::mapping::SeriesZones::of(master)),
    }))
}

/// The provider's current copy of the item this update will write.
///
/// Read with the shape that carries every field `changed_fields` compares —
/// the widened detail shape for a single or a series head, the occurrence
/// shape for an exception — so "the location is gone" and "the last reminder
/// is gone" are facts about the item rather than about what the shape forgot
/// to ask for.
///
/// Asked by ITEM ID ALONE, never by the version the caller happens to hold:
/// the point is the copy the server has NOW. A ChangeKey here would make a
/// stale one (the id's, minted whenever the host last read the row) refuse the
/// read, and with it the write it is there to make safe.
///
/// `Ok(None)` when the server answered without the item; a transport or parse
/// failure is `Err`, and the caller decides what that means for the kind of
/// item it is about to write.
///
/// The copy comes with the zones Exchange stores its boundaries in: an all-day
/// day is written as midnight in them (decision 47a), a zone the update writes
/// moves the slot along where it names another clock (240), and a series'
/// rule starts on its first day on the clock the update leaves it on (234,
/// 241; see `rule_start`).
async fn read_before(
    client: &EwsClient,
    target: &WriteTarget,
    calendar_id: &str,
) -> EwsResult<Option<ServerCopy>> {
    let ids = vec![(target.item_id.clone(), None)];
    let body = match target.kind {
        EventIdKind::Exception => crate::soap::get_exception_items(&ids),
        _ => crate::soap::get_calendar_items_with_recurrence(&ids),
    };
    let xml = client.post_soap(body).await?;
    let items = crate::mapping::parse_get_calendar_items_response(&xml)?;
    let Some(mut item) = items.into_iter().find(|it| it.item_id == target.item_id) else {
        return Ok(None);
    };
    // An exception's row is read in its series' zone (`override_event`), and
    // the exception shape asks for no zone of its own: read here without one,
    // an all-day day the series' zone names otherwise would count as moved,
    // and a title-only edit would write the slot back (decision 217).
    if let Some(series) = &target.series_zones {
        item.take_series_zones(series);
    }
    let zones = crate::mapping::StoredZones::of(&item);
    let series = match (&item.recurrence, item.start) {
        (Some(_), Some(start)) => Some(SeriesShape {
            start,
            changed: item.modified_occurrences.len(),
            deleted: item.deleted_occurrence_starts.clone(),
        }),
        _ => None,
    };
    Ok(Some(ServerCopy {
        event: crate::mapping::to_event(item, calendar_id)?,
        zones,
        series,
    }))
}

/// The provider's current copy of an item and the zones it is stored in.
#[derive(Debug, Clone)]
struct ServerCopy {
    event: Event,
    zones: crate::mapping::StoredZones,
    /// For a series head, its first start and its changed and deleted
    /// occurrences as Exchange holds them.
    series: Option<SeriesShape>,
}

/// A series head as Exchange holds it: its first start exactly as stored (not
/// the all-day anchor the read gives the event), and its changed and deleted
/// occurrences.
#[derive(Debug, Clone)]
struct SeriesShape {
    start: DateTime<Utc>,
    changed: usize,
    deleted: Vec<DateTime<Utc>>,
}

/// Whether a failed read of the copy a write needs is said as itself, not as
/// `copy-unreadable`: a failed sign-in or a vanished item, which "try again"
/// would not mend, and a busy server, which has a sentence of its own (decision
/// 270). A 404 of the address itself is none of these: nothing at it speaks
/// Exchange just now, and trying again may mend that, as it may a lost connection.
fn keeps_its_own_error(err: &EwsError) -> bool {
    let address = matches!(err, EwsError::Http { status: 404, .. });
    (crate::names_sign_in_or_gone(err) && !address) || crate::busy_detail(err).is_some()
}

/// Helper: the resolved (id, change_key) pair plus the kind we
/// believe we're writing against.
#[derive(Debug, Clone)]
struct WriteTarget {
    kind: EventIdKind,
    item_id: String,
    change_key: Option<String>,
    /// For an exception, its series' StartTimeZone and EndTimeZone, ids and
    /// definitions: the zones its all-day day is read and written in, as its
    /// row is read (`override_event`).
    series_zones: Option<crate::mapping::SeriesZones>,
}

/// Rename a calendar folder via `UpdateFolder` + `folder:DisplayName`.
/// Mirrors the CalDAV adapter's PROPPATCH-displayname flow — the new
/// name lands in Outlook profile next sync.
pub async fn rename_calendar(
    client: &EwsClient,
    calendar_id: &str,
    new_name: &str,
) -> EwsResult<()> {
    let (folder_id, _) = split_calendar_id(calendar_id);
    // The stable calendar id no longer carries a ChangeKey, but
    // UpdateFolder requires one for optimistic concurrency. Harvest a
    // fresh one via FindFolder right before the write.
    let change_key = folder_change_key(client, &folder_id).await?;
    let envelope = update_folder_displayname(&folder_id, change_key.as_deref(), new_name);
    client.post_soap(envelope).await?;
    Ok(())
}

/// The EWS response object for an answer. `NeedsAction` isn't respondable
/// (it's the absence of a reply).
fn response_element(status: AttendeeStatus) -> EwsResult<&'static str> {
    match status {
        AttendeeStatus::Accepted => Ok("AcceptItem"),
        AttendeeStatus::Declined => Ok("DeclineItem"),
        AttendeeStatus::Tentative => Ok("TentativelyAcceptItem"),
        AttendeeStatus::NeedsAction => Err(EwsError::Protocol(
            "cannot RSVP with status needs-action".into(),
        )),
    }
}

/// RSVP to a meeting via an `AcceptItem` / `DeclineItem` /
/// `TentativelyAcceptItem` response object. The event id decodes to the
/// meeting's `ItemId` (+ ChangeKey) that the response references.
/// `NeedsAction` isn't respondable (it's the absence of a reply).
pub async fn respond_to_event(
    client: &EwsClient,
    event_id: &str,
    status: AttendeeStatus,
    send_response: bool,
) -> EwsResult<()> {
    let element = response_element(status)?;
    let decoded = decode_event_id(event_id);
    let envelope = respond_to_meeting(
        &decoded.item_id,
        decoded.change_key.as_deref(),
        element,
        send_response,
    );
    client.post_soap(envelope).await?;
    Ok(())
}

/// Query the free/busy schedule of `emails` over `range` via
/// `GetUserAvailability`.
///
/// Returns one [`FreeBusy`] per requested address, in request order;
/// a mailbox we can't resolve or aren't permitted to see degrades to
/// an empty slot list rather than failing the whole call (so adding
/// one external attendee never blanks the availability of the rest).
/// We send the body through `EwsClient::post_soap_raw` — bypassing
/// the per-message fault check — precisely so those partial errors
/// survive into the tolerant parser.
pub async fn query_free_busy(
    client: &EwsClient,
    emails: &[&str],
    range: DateRange,
) -> EwsResult<Vec<FreeBusy>> {
    if emails.is_empty() {
        return Ok(Vec::new());
    }
    let envelope = get_user_availability(emails, range.start, range.end);
    let xml = client.post_soap_raw(envelope).await?;
    // A busy server is no answer about anyone's day (decision 270): read as
    // empty slots, every attendee would be free.
    if let Some(busy) = busy_answer(&xml) {
        return Err(busy);
    }
    parse_get_user_availability(&xml, emails)
}

/// The error a raw answer (one taken without the fault check) is when its own
/// response code says the server is busy — the error every other path reads
/// as a busy provider (decision 270); `None` for anything else, which the
/// caller tolerates as before.
fn busy_answer(xml: &str) -> Option<EwsError> {
    match crate::soap::check_for_fault(xml) {
        Err(err) if crate::busy_detail(&err).is_some() => Some(err),
        _ => None,
    }
}

/// Resolve the current ChangeKey for `folder_id` via FindFolder. The
/// stable calendar id carries only the folder EntryID (the ChangeKey
/// is volatile — see `mapping::to_calendar`), so writes that need a
/// ChangeKey harvest a fresh one here rather than trusting a stale one
/// baked into the id.
async fn folder_change_key(client: &EwsClient, folder_id: &str) -> EwsResult<Option<String>> {
    let xml = client.post_soap(find_calendar_folders()).await?;
    let folders = parse_find_folder_response(&xml)?;
    Ok(folders
        .into_iter()
        .find(|f| f.folder_id == folder_id)
        .and_then(|f| f.change_key))
}

/// Glue: combine a request-side `NewEvent` with the server-assigned
/// ids into a cal-core `Event`. Used by `create_event` to avoid a
/// follow-up GetItem; the field set is whatever the user typed,
/// timestamps default to "now" so the row sorts sensibly in the
/// frontend cache.
/// Trim a SOAP body for safe logging. EWS responses for big calendars
/// can run into the megabytes; dumping all of that would drown
/// `RUST_LOG=debug` output and slow the app. 16 KiB is plenty to
/// see the FindItem envelope, the response messages, and the first
/// ~30 calendar items; anything beyond that is appended with a
/// truncation marker so the reader knows there's more.
fn truncate_for_log(body: &str) -> String {
    const MAX: usize = 16 * 1024;
    if body.len() <= MAX {
        return body.to_string();
    }
    let mut out = String::with_capacity(MAX + 32);
    // Slicing on a byte boundary risks splitting a UTF-8 codepoint —
    // `char_indices` gives us the last valid prefix boundary.
    let cut = body
        .char_indices()
        .take_while(|(i, _)| *i < MAX)
        .last()
        .map(|(i, c)| i + c.len_utf8())
        .unwrap_or(0);
    out.push_str(&body[..cut]);
    out.push_str("\n… [truncated]");
    out
}

pub(crate) fn build_event_from_new(
    new: &NewEvent,
    calendar_id: &str,
    kind: EventIdKind,
    item_id: &str,
    change_key: Option<String>,
) -> Event {
    let now = Utc::now();
    let aperio_id = encode_event_id(kind, item_id, change_key.as_deref());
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
        send_invitations: false,
        truncate_tail_overrides: false,
        accepts_exception_loss: false,
        occurrence_shift_minutes: None,
        deletions_not_restored: Vec::new(),
        deletions_left: Vec::new(),
        last_look_error: None,
        id: aperio_id,
        calendar_id: calendar_id.to_string(),
        title: new.title.clone(),
        description: new.description.clone(),
        location: new.location.clone(),
        start: new.start,
        end: new.end,
        all_day: new.all_day,
        recurrence: new.recurrence.clone(),
        tzid: new.tzid.clone(),
        end_tzid: new.end_tzid.clone(),
        color_label: new.color_label.clone(),
        // Transport-only; EWS has no native COLOR. Carried through (`None`).
        color_hex: new.color_hex.clone(),
        reminders: new.reminders.clone(),
        sound: new.sound.clone(),
        attendees: new.attendees.clone(),
        created_at: now,
        updated_at: now,
        etag: change_key,
        // Write path: organizer/RSVP metadata are read-only fields.
        organizer: None,
        attendee_responses: Vec::new(),
        // Freshly created/updated by us — never a cancellation.
        cancelled: false,
        scheduling_silenced: false,
        invites_by_file: new.invites_by_file && !new.attendees.is_empty(),
        // The UID a create wrote (`new_event_to_calendar_item_xml_in`); a
        // minted one comes with the next read.
        ical_uid: new
            .uid_to_keep
            .as_deref()
            .map(str::trim)
            .filter(|uid| !uid.is_empty())
            .map(str::to_string),
    }
}

#[cfg(test)]
mod tests {
    /// An updated item comes back under the kind it is now, as the next read
    /// mints it (Toni's manual round, 2026-11-28).
    #[test]
    fn an_updated_item_comes_back_under_the_kind_it_is_now() {
        use super::saved_kind;
        use crate::mapping::EventIdKind::{Exception, Occurrence, RecurringMaster, Single};
        assert_eq!(saved_kind(Single, None), Single);
        assert_eq!(saved_kind(Single, Some(true)), RecurringMaster);
        assert_eq!(saved_kind(RecurringMaster, None), RecurringMaster);
        assert_eq!(saved_kind(RecurringMaster, Some(false)), Single);
        assert_eq!(saved_kind(Occurrence, None), RecurringMaster);
        assert_eq!(saved_kind(Exception, Some(false)), Exception);
    }

    use super::*;
    use mockito::Server;

    fn creds() -> BasicCredentials {
        BasicCredentials {
            username: "alice".into(),
            password: "pw".into(),
        }
    }

    /// A series is read whole for an invitation: the head by its item id
    /// alone, whatever ChangeKey the caller holds, and its changed occurrence
    /// with its own item (review round 3, findings 6 and 7).
    #[tokio::test]
    async fn a_series_is_read_with_its_occurrences_own_items() {
        let mut server = Server::new_async().await;
        let master_detail = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body><m:GetItemResponse><m:ResponseMessages>
    <m:GetItemResponseMessage ResponseClass="Success">
      <m:Items><t:CalendarItem>
        <t:ItemId Id="MASTER" ChangeKey="MCK"/>
        <t:Subject>Austausch</t:Subject>
        <t:Location>Raum 1</t:Location>
        <t:Start>2026-07-23T12:00:00Z</t:Start>
        <t:End>2026-07-23T12:30:00Z</t:End>
        <t:CalendarItemType>RecurringMaster</t:CalendarItemType>
        <t:Recurrence>
          <t:DailyRecurrence><t:Interval>14</t:Interval></t:DailyRecurrence>
          <t:NoEndRecurrence><t:StartDate>2026-07-23Z</t:StartDate></t:NoEndRecurrence>
        </t:Recurrence>
        <t:ModifiedOccurrences><t:Occurrence>
          <t:ItemId Id="OCC" ChangeKey="OCK"/>
          <t:Start>2026-08-20T15:00:00Z</t:Start>
          <t:End>2026-08-20T15:30:00Z</t:End>
          <t:OriginalStart>2026-08-20T12:00:00Z</t:OriginalStart>
        </t:Occurrence></t:ModifiedOccurrences>
      </t:CalendarItem></m:Items>
    </m:GetItemResponseMessage>
  </m:ResponseMessages></m:GetItemResponse></s:Body>
</s:Envelope>"#;
        let occurrence_detail = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body><m:GetItemResponse><m:ResponseMessages>
    <m:GetItemResponseMessage ResponseClass="Success">
      <m:Items><t:CalendarItem>
        <t:ItemId Id="OCC" ChangeKey="OCK"/>
        <t:Subject>Nur dieser Termin</t:Subject>
        <t:Location>Raum 2</t:Location>
        <t:Start>2026-08-20T15:00:00Z</t:Start>
        <t:End>2026-08-20T15:30:00Z</t:End>
        <t:OriginalStart>2026-08-20T12:00:00Z</t:OriginalStart>
        <t:CalendarItemType>Exception</t:CalendarItemType>
      </t:CalendarItem></m:Items>
    </m:GetItemResponseMessage>
  </m:ResponseMessages></m:GetItemResponse></s:Body>
</s:Envelope>"#;
        let occurrence = server
            .mock("POST", "/")
            .match_body(mockito::Matcher::Regex(
                r#"(?s)GetItem.*calendar:OriginalStart"#.into(),
            ))
            .with_status(200)
            .with_body(occurrence_detail)
            .expect(1)
            .create_async()
            .await;
        let master = server
            .mock("POST", "/")
            .match_body(mockito::Matcher::Regex(
                r#"(?s)GetItem.*calendar:ModifiedOccurrences"#.into(),
            ))
            .with_status(200)
            .with_body(master_detail)
            .expect(1)
            .create_async()
            .await;
        let item = series_item(&client_for(&server), "M:MASTER|STALE")
            .await
            .unwrap();
        master.assert_async().await;
        occurrence.assert_async().await;
        assert_eq!(item.item_id, "MASTER");
        let own = item.modified_occurrences[0]
            .own
            .as_deref()
            .expect("the occurrence's own item");
        assert_eq!(own.subject, "Nur dieser Termin");
    }

    /// A meeting invited by file moves into another folder with `MoveItem`
    /// and comes back as it stands there: under its new ItemId and the target
    /// folder, with its UID and the marker (measured 2026-11-29). An
    /// occurrence is refused, the series moves whole.
    #[tokio::test]
    async fn a_move_keeps_the_uid_and_the_marker() {
        let mut server = Server::new_async().await;
        const MOVED: &str = r#"<?xml version="1.0"?><s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"><s:Body><m:MoveItemResponse xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages" xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types"><m:ResponseMessages><m:MoveItemResponseMessage ResponseClass="Success"><m:ResponseCode>NoError</m:ResponseCode><m:Items><t:CalendarItem><t:ItemId Id="MOVED" ChangeKey="CK2"/></t:CalendarItem></m:Items></m:MoveItemResponseMessage></m:ResponseMessages></m:MoveItemResponse></s:Body></s:Envelope>"#;
        const READ: &str = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body><m:GetItemResponse><m:ResponseMessages>
    <m:GetItemResponseMessage ResponseClass="Success">
      <m:Items>
        <t:CalendarItem>
          <t:ItemId Id="MOVED" ChangeKey="CK2"/>
          <t:Subject>Planning</t:Subject>
          <t:ExtendedProperty><t:ExtendedFieldURI PropertySetId="{1a9b2c8d-4e6f-4a7b-8c9d-0e1f2a3b4c5d}" PropertyName="AperioInvitesByFile" PropertyType="Boolean"/><t:Value>true</t:Value></t:ExtendedProperty>
          <t:Start>2026-12-14T09:00:00Z</t:Start>
          <t:End>2026-12-14T10:00:00Z</t:End>
          <t:CalendarItemType>Single</t:CalendarItemType>
          <t:MyResponseType>Organizer</t:MyResponseType>
          <t:RequiredAttendees><t:Attendee><t:Mailbox><t:Name>Ana</t:Name><t:EmailAddress>ana@example.org</t:EmailAddress></t:Mailbox><t:ResponseType>Unknown</t:ResponseType></t:Attendee></t:RequiredAttendees>
          <t:UID>planning-1@aperio</t:UID>
        </t:CalendarItem>
      </m:Items>
    </m:GetItemResponseMessage>
  </m:ResponseMessages></m:GetItemResponse></s:Body>
</s:Envelope>"#;
        let moved = server
            .mock("POST", "/")
            .match_body(mockito::Matcher::AllOf(vec![
                mockito::Matcher::Regex("<m:MoveItem>".into()),
                mockito::Matcher::Regex(r#"<t:FolderId Id="FOLDER-B"/>"#.into()),
                mockito::Matcher::Regex(r#"<t:ItemId Id="ITEM-1"/>"#.into()),
            ]))
            .with_status(200)
            .with_body(MOVED)
            .expect(1)
            .create_async()
            .await;
        let read = server
            .mock("POST", "/")
            .match_body(mockito::Matcher::AllOf(vec![
                mockito::Matcher::Regex("<m:GetItem>".into()),
                mockito::Matcher::Regex("MOVED".into()),
            ]))
            .with_status(200)
            .with_body(READ)
            .expect(1)
            .create_async()
            .await;
        let client = client_for(&server);
        let landed = move_event(&client, "S:ITEM-1|CK1", "FOLDER-B|FCK")
            .await
            .unwrap();
        moved.assert_async().await;
        read.assert_async().await;
        assert_eq!(landed.id, "S:MOVED|CK2");
        assert_eq!(landed.calendar_id, "FOLDER-B|FCK");
        let event = landed.event.expect("read back");
        assert_eq!(event.calendar_id, "FOLDER-B|FCK");
        assert!(event.id.contains("MOVED"), "{}", event.id);
        assert_eq!(event.ical_uid.as_deref(), Some("planning-1@aperio"));
        assert!(event.invites_by_file, "{event:?}");

        let occurrence = "M:ITEM-1|CK1::rid::2026-12-14T09:00:00+00:00";
        assert!(move_event(&client, occurrence, "FOLDER-B").await.is_err());
    }

    /// A move whose read back fails still says where the item lies: the
    /// host carries its grouping and private reminders there (review round 4,
    /// finding 1).
    #[tokio::test]
    async fn a_move_whose_read_back_fails_still_names_the_new_item() {
        let landed = move_whose_read_answers(500).await;
        assert_eq!(landed.id, "S:MOVED|CK2");
        assert_eq!(landed.calendar_id, "FOLDER-B");
        assert!(landed.event.is_none());
        // The read's own error, with its code: said in words, never as busy
        // (review round 3 of #309).
        assert_eq!(
            cal_core::Error::read_back_failed(landed.read_error.as_ref()).message(),
            "partly-saved: read-back protocol: EWS HTTP 500: down"
        );
    }

    /// A read back a throttling Exchange turned away says so: busy, try the
    /// rest later (review round 3 of #309).
    #[tokio::test]
    async fn a_throttled_read_back_reads_as_busy() {
        let landed = move_whose_read_answers(429).await;
        assert_eq!(
            cal_core::Error::read_back_failed(landed.read_error.as_ref()).message(),
            "partly-saved: read-back"
        );
    }

    /// A move that lands, then a read back answered with `status`.
    async fn move_whose_read_answers(status: usize) -> cal_core::MovedEvent {
        let mut server = Server::new_async().await;
        const MOVED: &str = r#"<?xml version="1.0"?><s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"><s:Body><m:MoveItemResponse xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages" xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types"><m:ResponseMessages><m:MoveItemResponseMessage ResponseClass="Success"><m:ResponseCode>NoError</m:ResponseCode><m:Items><t:CalendarItem><t:ItemId Id="MOVED" ChangeKey="CK2"/></t:CalendarItem></m:Items></m:MoveItemResponseMessage></m:ResponseMessages></m:MoveItemResponse></s:Body></s:Envelope>"#;
        let _moved = server
            .mock("POST", "/")
            .match_body(mockito::Matcher::Regex("<m:MoveItem>".into()))
            .with_status(200)
            .with_body(MOVED)
            .create_async()
            .await;
        let _read = server
            .mock("POST", "/")
            .match_body(mockito::Matcher::Regex("<m:GetItem>".into()))
            .with_status(status)
            .with_body("down")
            .create_async()
            .await;
        move_event(&client_for(&server), "S:ITEM-1|CK1", "FOLDER-B")
            .await
            .unwrap()
    }

    fn client_for(server: &Server) -> EwsClient {
        EwsClient::new(
            server.url(),
            creds(),
            reqwest::Client::builder().build().unwrap(),
        )
    }

    /// The login is the mailbox's address only where it is an email: a
    /// `DOMAIN\user` login or a bare name is never matched against attendees.
    #[test]
    fn the_own_address_is_the_login_only_where_it_is_an_email() {
        let own = |username: &str| {
            own_address(&EwsClient::new(
                "https://ews.invalid/EWS/Exchange.asmx".into(),
                BasicCredentials {
                    username: username.into(),
                    password: "pw".into(),
                },
                reqwest::Client::builder().build().unwrap(),
            ))
        };
        assert_eq!(
            own(" toni@example.org ").as_deref(),
            Some("toni@example.org")
        );
        assert_eq!(own(r"EXAMPLE\toni"), None);
        assert_eq!(own(r"EXAMPLE\toni@example.org"), None);
        assert_eq!(own("toni"), None);
    }

    #[tokio::test]
    async fn list_calendars_parses_two_folders() {
        let mut server = Server::new_async().await;
        let body = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body>
    <m:FindFolderResponse>
      <m:ResponseMessages>
        <m:FindFolderResponseMessage ResponseClass="Success">
          <m:ResponseCode>NoError</m:ResponseCode>
          <m:RootFolder>
            <t:Folders>
              <t:CalendarFolder>
                <t:FolderId Id="FA" ChangeKey="K1"/>
                <t:DisplayName>Calendar</t:DisplayName>
              </t:CalendarFolder>
              <t:CalendarFolder>
                <t:FolderId Id="FB"/>
                <t:DisplayName>Work</t:DisplayName>
              </t:CalendarFolder>
            </t:Folders>
          </m:RootFolder>
        </m:FindFolderResponseMessage>
      </m:ResponseMessages>
    </m:FindFolderResponse>
  </s:Body>
</s:Envelope>"#;
        let _m = server
            .mock("POST", "/")
            .with_status(200)
            .with_header("content-type", "text/xml; charset=utf-8")
            .with_body(body)
            .create_async()
            .await;
        let client = client_for(&server);
        let cals = list_calendars(&client).await.unwrap();
        assert_eq!(cals.len(), 2);
        // Stable id = folder EntryID only; the folder's ChangeKey (K1)
        // is deliberately NOT baked into the id (it's volatile).
        assert_eq!(cals[0].id, "FA");
        assert_eq!(cals[0].name, "Calendar");
        assert!(!cals[0].read_only); // 6f.1b made EWS calendars writable
                                     // Someone else's meeting from a file goes in, the answer tentative (I6).
        assert_eq!(
            cals[0].invitation_import,
            cal_core::InvitationImport::KeptTentative
        );
        // A create keeps the file's UID (`t:UID`), so an import finds it again.
        assert!(cals[0].keeps_uid);
        assert_eq!(cals[1].id, "FB");
    }

    #[tokio::test]
    async fn sync_events_drains_two_pages_and_returns_final_cookie() {
        // Two-page drain: first response has includes_last=false +
        // one Create; second has includes_last=true + one more
        // Create with a different id. The mock matches FIFO, so
        // the first POST gets page 1, the second gets page 2.
        let mut server = Server::new_async().await;
        let page1 = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body>
    <m:SyncFolderItemsResponse>
      <m:ResponseMessages>
        <m:SyncFolderItemsResponseMessage ResponseClass="Success">
          <m:ResponseCode>NoError</m:ResponseCode>
          <m:SyncState>COOKIE-1</m:SyncState>
          <m:IncludesLastItemInRange>false</m:IncludesLastItemInRange>
          <m:Changes>
            <t:Create>
              <t:CalendarItem>
                <t:ItemId Id="A" ChangeKey="CKA"/>
                <t:Subject>First</t:Subject>
                <t:Start>2026-05-01T08:00:00Z</t:Start>
                <t:End>2026-05-01T09:00:00Z</t:End>
                <t:CalendarItemType>Single</t:CalendarItemType>
              </t:CalendarItem>
            </t:Create>
          </m:Changes>
        </m:SyncFolderItemsResponseMessage>
      </m:ResponseMessages>
    </m:SyncFolderItemsResponse>
  </s:Body>
</s:Envelope>"#;
        let page2 = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body>
    <m:SyncFolderItemsResponse>
      <m:ResponseMessages>
        <m:SyncFolderItemsResponseMessage ResponseClass="Success">
          <m:ResponseCode>NoError</m:ResponseCode>
          <m:SyncState>COOKIE-2</m:SyncState>
          <m:IncludesLastItemInRange>true</m:IncludesLastItemInRange>
          <m:Changes>
            <t:Create>
              <t:CalendarItem>
                <t:ItemId Id="B" ChangeKey="CKB"/>
                <t:Subject>Second</t:Subject>
                <t:Start>2026-05-02T08:00:00Z</t:Start>
                <t:End>2026-05-02T09:00:00Z</t:End>
                <t:CalendarItemType>Single</t:CalendarItemType>
              </t:CalendarItem>
            </t:Create>
          </m:Changes>
        </m:SyncFolderItemsResponseMessage>
      </m:ResponseMessages>
    </m:SyncFolderItemsResponse>
  </s:Body>
</s:Envelope>"#;
        let _m1 = server
            .mock("POST", "/")
            .with_status(200)
            .with_header("content-type", "text/xml; charset=utf-8")
            .with_body(page1)
            .expect(1)
            .create_async()
            .await;
        let _m2 = server
            .mock("POST", "/")
            .with_status(200)
            .with_header("content-type", "text/xml; charset=utf-8")
            .with_body(page2)
            .expect(1)
            .create_async()
            .await;
        let client = client_for(&server);
        let updated = sync_events_to_completion(&client, "FA|FCK", SyncedFolderState::default())
            .await
            .unwrap();
        // Both items present in the merged cache.
        assert_eq!(updated.items.len(), 2);
        assert!(updated.items.contains_key("A"));
        assert!(updated.items.contains_key("B"));
        // Cookie advanced to the last page's cookie.
        assert_eq!(updated.sync_state.as_deref(), Some("COOKIE-2"));
    }

    #[tokio::test]
    async fn probe_folder_sync_flags_changes_and_advances_cookie() {
        // A Task Create on an IdOnly probe → changed=true, fresh cookie.
        let mut server = Server::new_async().await;
        let body = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body><m:SyncFolderItemsResponse><m:ResponseMessages>
    <m:SyncFolderItemsResponseMessage ResponseClass="Success">
      <m:ResponseCode>NoError</m:ResponseCode>
      <m:SyncState>PC1</m:SyncState>
      <m:IncludesLastItemInRange>true</m:IncludesLastItemInRange>
      <m:Changes>
        <t:Create><t:Task><t:ItemId Id="T1" ChangeKey="K1"/></t:Task></t:Create>
      </m:Changes>
    </m:SyncFolderItemsResponseMessage>
  </m:ResponseMessages></m:SyncFolderItemsResponse></s:Body>
</s:Envelope>"#;
        let _m = server
            .mock("POST", "/")
            .with_status(200)
            .with_body(body)
            .create_async()
            .await;
        let probe = probe_folder_sync(&client_for(&server), "TF|TCK", None)
            .await
            .unwrap();
        assert!(probe.changed);
        assert_eq!(probe.sync_state, "PC1");
    }

    #[tokio::test]
    async fn probe_folder_sync_reports_no_change_on_empty_page() {
        // Empty Changes on the probe → changed=false (host no-ops).
        let mut server = Server::new_async().await;
        let body = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body><m:SyncFolderItemsResponse><m:ResponseMessages>
    <m:SyncFolderItemsResponseMessage ResponseClass="Success">
      <m:ResponseCode>NoError</m:ResponseCode>
      <m:SyncState>PC2</m:SyncState>
      <m:IncludesLastItemInRange>true</m:IncludesLastItemInRange>
      <m:Changes/>
    </m:SyncFolderItemsResponseMessage>
  </m:ResponseMessages></m:SyncFolderItemsResponse></s:Body>
</s:Envelope>"#;
        let _m = server
            .mock("POST", "/")
            .with_status(200)
            .with_body(body)
            .create_async()
            .await;
        let probe = probe_folder_sync(&client_for(&server), "TF|TCK", Some("PC1"))
            .await
            .unwrap();
        assert!(!probe.changed);
        assert_eq!(probe.sync_state, "PC2");
    }

    #[tokio::test]
    async fn list_calendars_surfaces_soap_fault() {
        let mut server = Server::new_async().await;
        let body = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/">
  <s:Body>
    <s:Fault>
      <faultcode>s:Client</faultcode>
      <faultstring>The user is not authorized.</faultstring>
    </s:Fault>
  </s:Body>
</s:Envelope>"#;
        let _m = server
            .mock("POST", "/")
            .with_status(200)
            .with_body(body)
            .create_async()
            .await;
        let err = list_calendars(&client_for(&server)).await.unwrap_err();
        match err {
            EwsError::Soap { code, message, .. } => {
                assert!(code.contains("Client"));
                assert!(message.contains("not authorized"));
            }
            other => panic!("expected Soap, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn list_calendars_surfaces_http_error() {
        let mut server = Server::new_async().await;
        let _m = server
            .mock("POST", "/")
            .with_status(401)
            .with_body("denied")
            .create_async()
            .await;
        let err = list_calendars(&client_for(&server)).await.unwrap_err();
        match err {
            EwsError::Http { status, .. } => assert_eq!(status, 401),
            other => panic!("expected Http, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn post_soap_sends_basic_auth_header() {
        let mut server = Server::new_async().await;
        // mockito's match_header verifies the request carried the
        // Basic-auth value we computed for "alice:pw".
        let _m = server
            .mock("POST", "/")
            .match_header(
                "Authorization",
                "Basic YWxpY2U6cHc=",
            )
            .match_header("Content-Type", "text/xml; charset=utf-8")
            .with_status(200)
            .with_body(
                r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages">
  <s:Body><m:FindFolderResponse><m:ResponseMessages>
    <m:FindFolderResponseMessage ResponseClass="Success">
      <m:ResponseCode>NoError</m:ResponseCode>
      <m:RootFolder><t:Folders xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types"/></m:RootFolder>
    </m:FindFolderResponseMessage>
  </m:ResponseMessages></m:FindFolderResponse></s:Body>
</s:Envelope>"#,
            )
            .create_async()
            .await;
        let cals = list_calendars(&client_for(&server)).await.unwrap();
        assert!(cals.is_empty());
    }

    fn create_item_success_body() -> &'static str {
        r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body>
    <m:CreateItemResponse>
      <m:ResponseMessages>
        <m:CreateItemResponseMessage ResponseClass="Success">
          <m:ResponseCode>NoError</m:ResponseCode>
          <m:Items>
            <t:CalendarItem>
              <t:ItemId Id="NEW-ITEM-ID" ChangeKey="NEW-CK"/>
            </t:CalendarItem>
          </m:Items>
        </m:CreateItemResponseMessage>
      </m:ResponseMessages>
    </m:CreateItemResponse>
  </s:Body>
</s:Envelope>"#
    }

    fn new_event(title: &str) -> NewEvent {
        NewEvent {
            organized_elsewhere: false,
            organizer: None,
            title: title.into(),
            description: Some("notes".into()),
            location: Some("Online".into()),
            start: "2026-05-20T08:00:00Z".parse().unwrap(),
            end: "2026-05-20T09:00:00Z".parse().unwrap(),
            all_day: false,
            recurrence: None,
            tzid: None,
            end_tzid: None,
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

    #[tokio::test]
    async fn create_event_returns_event_with_server_assigned_id() {
        let mut server = Server::new_async().await;
        let _m = server
            .mock("POST", "/")
            .with_status(200)
            .with_body(create_item_success_body())
            .create_async()
            .await;
        let client = client_for(&server);
        let event = create_event(&client, "FOLDER-ID|FCK", new_event("Lunch"), None)
            .await
            .unwrap();
        // Non-recurring create → Single, so the id carries the
        // `S:` prefix.
        assert_eq!(event.id, "S:NEW-ITEM-ID|NEW-CK");
        assert_eq!(event.title, "Lunch");
        assert_eq!(event.calendar_id, "FOLDER-ID|FCK");
        assert_eq!(event.etag.as_deref(), Some("NEW-CK"));
    }

    /// 3d: the row a create returns names the zones it wrote: none where they
    /// fell away from a single (F3), the start's at the end where a server
    /// without `UTC` gave the end the start's zone (T4).
    #[tokio::test]
    async fn a_create_returns_the_zones_it_wrote() {
        let mut server = Server::new_async().await;
        let _m = server
            .mock("POST", "/")
            .with_status(200)
            .with_body(create_item_success_body())
            .create_async()
            .await;
        let client = client_for(&server);
        let without_utc = ServerTimeZones::new(["W. Europe Standard Time"]);
        for (start, end, zones, expected) in [
            (
                Some("Antarctica/Troll"),
                Some("Antarctica/Troll"),
                None,
                (None, None),
            ),
            (
                Some("Europe/Berlin"),
                None,
                Some(&without_utc),
                (Some("Europe/Berlin"), Some("Europe/Berlin")),
            ),
            (
                Some("Europe/Berlin"),
                Some("America/New_York"),
                None,
                (Some("Europe/Berlin"), Some("America/New_York")),
            ),
        ] {
            let event = NewEvent {
                tzid: start.map(str::to_string),
                end_tzid: end.map(str::to_string),
                ..new_event("Call")
            };
            let created = create_event(&client, "FOLDER-ID|FCK", event, zones)
                .await
                .unwrap();
            assert_eq!(
                (created.tzid.as_deref(), created.end_tzid.as_deref()),
                expected,
                "{start:?} {end:?}"
            );
        }
    }

    /// The mailbox's own meeting from a file is no invitation: whatever the
    /// import marked, it goes in as an ordinary create, never as somebody's
    /// request (live round ICS-5, ICS5-5).
    #[tokio::test]
    async fn the_mailboxs_own_meeting_from_a_file_goes_the_ordinary_way() {
        let mut server = Server::new_async().await;
        let request = server
            .mock("POST", "/")
            .match_body(mockito::Matcher::Regex("<t:MimeContent".into()))
            .expect(0)
            .create_async()
            .await;
        let ordinary = server
            .mock("POST", "/")
            .match_body(mockito::Matcher::Regex(
                "<t:Subject>Jour fixe</t:Subject>".into(),
            ))
            .with_status(200)
            .with_body(create_item_success_body())
            .expect(1)
            .create_async()
            .await;
        let client = EwsClient::new(
            server.url(),
            BasicCredentials {
                username: "boss@example.net".into(),
                password: "pw".into(),
            },
            reqwest::Client::builder().build().unwrap(),
        );
        let own_meeting = NewEvent {
            organizer: Some("mailto:Boss@Example.net".into()),
            organized_elsewhere: true,
            uid_to_keep: Some("jf-1@example.net".into()),
            keeps_invitation: true,
            invites_by_file: false,
            ..new_event("Jour fixe")
        };
        create_event(&client, "FOLDER-ID|FCK", own_meeting, None)
            .await
            .unwrap();
        request.assert_async().await;
        ordinary.assert_async().await;
    }

    /// A meeting whose invitations the user sends as a file is saved without
    /// a word to anyone, whatever the send flag says: `SendToNone`, with
    /// Aperio's marker (DESIGN-invitation-file.md, X1). The event that comes
    /// back says so.
    #[tokio::test]
    async fn a_meeting_invited_by_file_is_created_silently() {
        let mut server = Server::new_async().await;
        let silent = server
            .mock("POST", "/")
            .match_body(mockito::Matcher::AllOf(vec![
                mockito::Matcher::Regex(r#"SendMeetingInvitations="SendToNone""#.into()),
                mockito::Matcher::Regex("AperioInvitesByFile".into()),
            ]))
            .with_status(200)
            .with_body(create_item_success_body())
            .expect(1)
            .create_async()
            .await;
        let client = client_for(&server);
        let meeting = NewEvent {
            attendees: vec!["ana@example.org".into()],
            send_invitations: true,
            invites_by_file: true,
            ..new_event("Planning")
        };
        let created = create_event(&client, "FOLDER-ID|FCK", meeting, None)
            .await
            .unwrap();
        silent.assert_async().await;
        assert!(created.invites_by_file);
    }

    /// A create whose answer nobody can read is looked for under the key it was
    /// sent with, one drawn here where the caller gave none.
    #[tokio::test]
    async fn an_event_whose_answer_is_unreadable_is_looked_for_by_its_key() {
        let mut server = Server::new_async().await;
        let sent: std::sync::Arc<std::sync::Mutex<Vec<String>>> = Default::default();
        let created = {
            let sent = sent.clone();
            server
                .mock("POST", "/")
                .match_body(mockito::Matcher::Regex("<m:CreateItem ".into()))
                .with_status(200)
                .with_body_from_request(move |request| {
                    let body = request.utf8_lossy_body().unwrap().into_owned();
                    sent.lock().unwrap().push(body);
                    "<html>gateway</head>".into()
                })
                .expect(1)
                .create_async()
                .await
        };
        let looked = {
            let sent = sent.clone();
            server
                .mock("POST", "/")
                .match_body(mockito::Matcher::Regex("<m:FindItem ".into()))
                .with_status(200)
                .with_body_from_request(move |request| {
                    let body = request.utf8_lossy_body().unwrap().into_owned();
                    sent.lock().unwrap().push(body);
                    found_item_body("FOUND").into()
                })
                .expect(1)
                .create_async()
                .await
        };
        let event = create_event(&client_for(&server), "FOLDER-ID|FCK", new_event("X"), None)
            .await
            .unwrap();
        assert_eq!(event.id, "S:FOUND|FOUND-CK");
        created.assert_async().await;
        looked.assert_async().await;
        let sent = sent.lock().unwrap();
        let after = |body: &str, from: &str| {
            let at = body.find(from).unwrap() + from.len();
            body[at..at + 36].to_owned()
        };
        let key = after(&sent[0], r#"AperioKey" PropertyType="String"/><t:Value>"#);
        assert!(uuid::Uuid::parse_str(&key).is_ok(), "{key}");
        assert_eq!(after(&sent[1], r#"<t:Constant Value=""#), key);
    }

    fn found_item_body(id: &str) -> String {
        let item = match id {
            "" => String::new(),
            _ => format!(
                r#"<t:CalendarItem><t:ItemId Id="{id}" ChangeKey="{id}-CK"/></t:CalendarItem>"#
            ),
        };
        format!(
            r#"<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types"><s:Body>
  <m:FindItemResponse><m:ResponseMessages><m:FindItemResponseMessage ResponseClass="Success">
    <m:ResponseCode>NoError</m:ResponseCode>
    <m:RootFolder TotalItemsInView="{count}" IncludesLastItemInRange="true"><t:Items>{item}</t:Items></m:RootFolder>
  </m:FindItemResponseMessage></m:ResponseMessages></m:FindItemResponse></s:Body></s:Envelope>"#,
            count = u8::from(!id.is_empty()),
        )
    }

    /// The id a lookup answers with is the one the create gives.
    #[tokio::test]
    async fn created_event_id_names_what_stands_under_the_key() {
        let series = NewEvent {
            recurrence: Some(cal_core::EventRecurrence {
                rrule: "FREQ=WEEKLY".into(),
                exceptions: Vec::new(),
            }),
            ..new_event("Weekly")
        };
        for (event, body, expected) in [
            (new_event("X"), found_item_body("A"), Some("S:A|A-CK")),
            (series, found_item_body("B"), Some("M:B|B-CK")),
            (new_event("X"), found_item_body(""), None),
        ] {
            let mut server = Server::new_async().await;
            let _m = server
                .mock("POST", "/")
                .match_body(mockito::Matcher::AllOf(vec![
                    mockito::Matcher::Regex(r#"FolderId Id="FOLDER-ID" ChangeKey="FCK""#.into()),
                    mockito::Matcher::Regex(r#"Constant Value="key-7""#.into()),
                ]))
                .with_status(200)
                .with_body(body)
                .create_async()
                .await;
            let client = client_for(&server);
            let id = created_event_id(&client, "FOLDER-ID|FCK", &event, "key-7").await;
            assert_eq!(id.unwrap().as_deref(), expected);
        }
        // Never looked, never "none".
        let mut server = Server::new_async().await;
        let _m = server.mock("POST", "/").with_status(200).create_async();
        let _m = _m.await;
        let client = client_for(&server);
        let unread = created_event_id(&client, "FOLDER-ID|FCK", &new_event("X"), "k").await;
        assert!(unread.is_err());
    }

    /// So are a task and a contact, by the ids their folders list them under.
    #[tokio::test]
    async fn a_task_and_a_contact_are_found_by_their_key() {
        for (body, expected) in [
            (found_item_body("A"), Some("A|A-CK".to_owned())),
            (found_item_body(""), None),
        ] {
            let mut server = Server::new_async().await;
            let _m = server
                .mock("POST", "/")
                .match_body(mockito::Matcher::AllOf(vec![
                    mockito::Matcher::Regex(r#"FolderId Id="FOLDER-ID" ChangeKey="FCK""#.into()),
                    mockito::Matcher::Regex(r#"Constant Value="key-7""#.into()),
                ]))
                .with_status(200)
                .with_body(body)
                .create_async()
                .await;
            let (client, folder) = (client_for(&server), "FOLDER-ID|FCK");
            let task = crate::tasks::created_task_id(&client, folder, "key-7").await;
            assert_eq!(task.unwrap(), expected);
            let contact = crate::contacts::created_contact_id(&client, folder, "key-7").await;
            assert_eq!(contact.unwrap(), expected);
        }
    }

    #[tokio::test]
    async fn create_event_surfaces_soap_fault_unchanged() {
        let mut server = Server::new_async().await;
        let fault_body = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages">
  <s:Body>
    <m:CreateItemResponse>
      <m:ResponseMessages>
        <m:CreateItemResponseMessage ResponseClass="Error">
          <m:MessageText>Access denied.</m:MessageText>
          <m:ResponseCode>ErrorAccessDenied</m:ResponseCode>
        </m:CreateItemResponseMessage>
      </m:ResponseMessages>
    </m:CreateItemResponse>
  </s:Body>
</s:Envelope>"#;
        let _m = server
            .mock("POST", "/")
            .with_status(200)
            .with_body(fault_body)
            .create_async()
            .await;
        let err = create_event(&client_for(&server), "FOLDER-ID|FCK", new_event("X"), None)
            .await
            .unwrap_err();
        match err {
            EwsError::Soap { code, .. } => assert_eq!(code, "ErrorAccessDenied"),
            other => panic!("expected Soap, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn update_event_replaces_change_key_in_id() {
        let mut server = Server::new_async().await;
        let body = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body>
    <m:UpdateItemResponse>
      <m:ResponseMessages>
        <m:UpdateItemResponseMessage ResponseClass="Success">
          <m:ResponseCode>NoError</m:ResponseCode>
          <m:Items>
            <t:CalendarItem>
              <t:ItemId Id="ITEM-ID" ChangeKey="CK-V2"/>
            </t:CalendarItem>
          </m:Items>
        </m:UpdateItemResponseMessage>
      </m:ResponseMessages>
    </m:UpdateItemResponse>
  </s:Body>
</s:Envelope>"#;
        // A single without a rule still clears one: only an exception target
        // leaves the Recurrence delete out. Without it this mock does not
        // match, and the update fails.
        let _m = server
            .mock("POST", "/")
            .match_body(mockito::Matcher::Regex(
                r#"<t:DeleteItemField>\s*<t:FieldURI FieldURI="calendar:Recurrence"/>"#.into(),
            ))
            .with_status(200)
            .with_body(body)
            .create_async()
            .await;
        let starting = Event {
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
            id: "S:ITEM-ID|CK-V1".into(),
            calendar_id: "FOLDER-ID|FCK".into(),
            title: "Updated".into(),
            description: None,
            location: None,
            start: "2026-05-20T08:00:00Z".parse().unwrap(),
            end: "2026-05-20T09:00:00Z".parse().unwrap(),
            all_day: false,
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
            created_at: "2026-05-19T00:00:00Z".parse().unwrap(),
            updated_at: "2026-05-19T00:00:00Z".parse().unwrap(),
            etag: Some("CK-V1".into()),
            organizer: None,
            attendee_responses: Vec::new(),
            cancelled: false,
            scheduling_silenced: false,
            invites_by_file: false,
            ical_uid: None,
        };
        let updated = update_event(&client_for(&server), &starting, None)
            .await
            .unwrap();
        // ChangeKey advances on every successful UpdateItem; the
        // kind stays Single (no master-lookup happens for `S:` ids).
        assert_eq!(updated.id, "S:ITEM-ID|CK-V2");
        assert_eq!(updated.etag.as_deref(), Some("CK-V2"));
    }

    #[tokio::test]
    async fn delete_event_round_trips_against_server() {
        let mut server = Server::new_async().await;
        let body = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages">
  <s:Body>
    <m:DeleteItemResponse>
      <m:ResponseMessages>
        <m:DeleteItemResponseMessage ResponseClass="Success">
          <m:ResponseCode>NoError</m:ResponseCode>
        </m:DeleteItemResponseMessage>
      </m:ResponseMessages>
    </m:DeleteItemResponse>
  </s:Body>
</s:Envelope>"#;
        let _m = server
            .mock("POST", "/")
            .match_body(mockito::Matcher::Regex(r#"Id="ITEM-ID""#.to_string()))
            .with_status(200)
            .with_body(body)
            .create_async()
            .await;
        delete_event(&client_for(&server), "ITEM-ID|CK", None, false)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn enrich_merges_organizer_and_attendees_into_cached_item() {
        // Regression: the GetItem detail fan-out parsed Organizer +
        // RequiredAttendees but the merge dropped them, so every EWS
        // meeting rendered with an empty attendee list. Drive a cold
        // sync (SyncFolderItems Create → GetItem enrich) and assert the
        // cached item carries the attendees.
        let mut server = Server::new_async().await;
        let sync_body = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body><m:SyncFolderItemsResponse><m:ResponseMessages>
    <m:SyncFolderItemsResponseMessage ResponseClass="Success">
      <m:ResponseCode>NoError</m:ResponseCode>
      <m:SyncState>COOKIE-1</m:SyncState>
      <m:IncludesLastItemInRange>true</m:IncludesLastItemInRange>
      <m:Changes>
        <t:Create>
          <t:CalendarItem>
            <t:ItemId Id="MTG" ChangeKey="CK"/>
            <t:Subject>Planning</t:Subject>
            <t:Start>2026-05-22T08:00:00Z</t:Start>
            <t:End>2026-05-22T09:00:00Z</t:End>
            <t:CalendarItemType>Single</t:CalendarItemType>
          </t:CalendarItem>
        </t:Create>
      </m:Changes>
    </m:SyncFolderItemsResponseMessage>
  </m:ResponseMessages></m:SyncFolderItemsResponse></s:Body>
</s:Envelope>"#;
        let get_body = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body><m:GetItemResponse><m:ResponseMessages>
    <m:GetItemResponseMessage ResponseClass="Success">
      <m:Items>
        <t:CalendarItem>
          <t:ItemId Id="MTG" ChangeKey="CK"/>
          <t:Subject>Planning</t:Subject>
          <t:Organizer><t:Mailbox>
            <t:Name>The Boss</t:Name><t:EmailAddress>boss@example.com</t:EmailAddress>
          </t:Mailbox></t:Organizer>
          <t:RequiredAttendees>
            <t:Attendee>
              <t:Mailbox><t:Name>Me</t:Name><t:EmailAddress>me@example.com</t:EmailAddress></t:Mailbox>
              <t:ResponseType>Accept</t:ResponseType>
            </t:Attendee>
          </t:RequiredAttendees>
          <t:UID>MTG-UID@example.test</t:UID>
        </t:CalendarItem>
      </m:Items>
    </m:GetItemResponseMessage>
  </m:ResponseMessages></m:GetItemResponse></s:Body>
</s:Envelope>"#;
        let _sync = server
            .mock("POST", "/")
            .match_body(mockito::Matcher::Regex("SyncFolderItems".into()))
            .with_status(200)
            .with_body(sync_body)
            .create_async()
            .await;
        let _get = server
            .mock("POST", "/")
            .match_body(mockito::Matcher::Regex("GetItem".into()))
            .with_status(200)
            .with_body(get_body)
            .create_async()
            .await;

        let state = sync_events_to_completion(&client_for(&server), "FA|FCK", Default::default())
            .await
            .unwrap();
        let item = state.items.get("MTG").expect("item cached");
        assert_eq!(item.organizer.as_deref(), Some("boss@example.com"));
        assert_eq!(item.attendees.len(), 1);
        assert_eq!(item.attendees[0].email, "me@example.com");
        assert_eq!(item.attendees[0].response_type.as_deref(), Some("Accept"));
        // The UID is detail-only too (I4).
        assert_eq!(item.uid.as_deref(), Some("MTG-UID@example.test"));
    }

    /// Decision 58a, end to end: a cold drain reads a series with one changed
    /// occurrence, and the occurrence's own item survives into the cached
    /// state instead of one boolean of it.
    #[tokio::test]
    async fn the_occurrences_own_item_is_kept_not_dropped() {
        let mut server = Server::new_async().await;
        let sync_body = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body><m:SyncFolderItemsResponse><m:ResponseMessages>
    <m:SyncFolderItemsResponseMessage ResponseClass="Success">
      <m:ResponseCode>NoError</m:ResponseCode>
      <m:SyncState>COOKIE-1</m:SyncState>
      <m:IncludesLastItemInRange>true</m:IncludesLastItemInRange>
      <m:Changes>
        <t:Create>
          <t:CalendarItem>
            <t:ItemId Id="MASTER" ChangeKey="MCK"/>
            <t:Subject>Austausch</t:Subject>
            <t:Location>Raum 1</t:Location>
            <t:Start>2026-07-23T12:00:00Z</t:Start>
            <t:End>2026-07-23T12:30:00Z</t:End>
            <t:IsRecurring>true</t:IsRecurring>
            <t:CalendarItemType>RecurringMaster</t:CalendarItemType>
          </t:CalendarItem>
        </t:Create>
      </m:Changes>
    </m:SyncFolderItemsResponseMessage>
  </m:ResponseMessages></m:SyncFolderItemsResponse></s:Body>
</s:Envelope>"#;
        // The master's own detail GET carries its occurrence list; the second
        // GET (the fan-out this test is about) answers for the occurrence.
        let master_detail = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body><m:GetItemResponse><m:ResponseMessages>
    <m:GetItemResponseMessage ResponseClass="Success">
      <m:Items><t:CalendarItem>
        <t:ItemId Id="MASTER" ChangeKey="MCK"/>
        <t:Subject>Austausch</t:Subject>
        <t:Location>Raum 1</t:Location>
        <t:Start>2026-07-23T12:00:00Z</t:Start>
        <t:End>2026-07-23T12:30:00Z</t:End>
        <t:CalendarItemType>RecurringMaster</t:CalendarItemType>
        <t:Recurrence>
          <t:DailyRecurrence><t:Interval>14</t:Interval></t:DailyRecurrence>
          <t:NoEndRecurrence><t:StartDate>2026-07-23Z</t:StartDate></t:NoEndRecurrence>
        </t:Recurrence>
        <t:ModifiedOccurrences><t:Occurrence>
          <t:ItemId Id="OCC" ChangeKey="OCK"/>
          <t:Start>2026-08-20T15:00:00Z</t:Start>
          <t:End>2026-08-20T15:30:00Z</t:End>
          <t:OriginalStart>2026-08-20T12:00:00Z</t:OriginalStart>
        </t:Occurrence></t:ModifiedOccurrences>
      </t:CalendarItem></m:Items>
    </m:GetItemResponseMessage>
  </m:ResponseMessages></m:GetItemResponse></s:Body>
</s:Envelope>"#;
        let occurrence_detail = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body><m:GetItemResponse><m:ResponseMessages>
    <m:GetItemResponseMessage ResponseClass="Success">
      <m:Items><t:CalendarItem>
        <t:ItemId Id="OCC" ChangeKey="OCK"/>
        <t:Subject>Nur dieser Termin</t:Subject>
        <t:Location>Raum 2</t:Location>
        <t:Start>2026-08-20T15:00:00Z</t:Start>
        <t:End>2026-08-20T15:30:00Z</t:End>
        <t:OriginalStart>2026-08-20T12:00:00Z</t:OriginalStart>
        <t:CalendarItemType>Exception</t:CalendarItemType>
      </t:CalendarItem></m:Items>
    </m:GetItemResponseMessage>
  </m:ResponseMessages></m:GetItemResponse></s:Body>
</s:Envelope>"#;
        let _sync = server
            .mock("POST", "/")
            .match_body(mockito::Matcher::Regex("SyncFolderItems".into()))
            .with_status(200)
            .with_body(sync_body)
            .create_async()
            .await;
        // The fan-out for the occurrence asks with the exception shape, which
        // never mentions ModifiedOccurrences — that is how the two GETs are
        // told apart here, and it is also the shape's own promise.
        let _occurrence = server
            .mock("POST", "/")
            .match_body(mockito::Matcher::Regex(
                r#"(?s)GetItem.*calendar:OriginalStart"#.into(),
            ))
            .with_status(200)
            .with_body(occurrence_detail)
            .create_async()
            .await;
        let _master = server
            .mock("POST", "/")
            .match_body(mockito::Matcher::Regex(
                r#"(?s)GetItem.*calendar:ModifiedOccurrences"#.into(),
            ))
            .with_status(200)
            .with_body(master_detail)
            .create_async()
            .await;

        let state = sync_events_to_completion(&client_for(&server), "FA|FCK", Default::default())
            .await
            .unwrap();
        let master = state.items.get("MASTER").expect("the master is cached");
        let occurrence = master
            .modified_occurrences
            .first()
            .expect("the occurrence is cached");
        let own = occurrence
            .own
            .as_deref()
            .expect("the occurrence's own item is kept");
        assert_eq!(own.subject, "Nur dieser Termin");
        assert_eq!(own.location.as_deref(), Some("Raum 2"));
        // And the master keeps its own, which is what it used to lend out.
        assert_eq!(master.subject, "Austausch");
        assert_eq!(master.location.as_deref(), Some("Raum 1"));
    }

    /// An item that answers for ANOTHER slot has been moved under us. Taking
    /// it would put one occurrence's content on another's day, so the row
    /// keeps the series' content and the mismatch is said out loud.
    #[tokio::test]
    async fn an_occurrence_item_for_another_slot_is_refused() {
        let mut server = Server::new_async().await;
        let sync_body = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body><m:SyncFolderItemsResponse><m:ResponseMessages>
    <m:SyncFolderItemsResponseMessage ResponseClass="Success">
      <m:ResponseCode>NoError</m:ResponseCode>
      <m:SyncState>COOKIE-1</m:SyncState>
      <m:IncludesLastItemInRange>true</m:IncludesLastItemInRange>
      <m:Changes><t:Create><t:CalendarItem>
        <t:ItemId Id="MASTER" ChangeKey="MCK"/>
        <t:Subject>Austausch</t:Subject>
        <t:Start>2026-07-23T12:00:00Z</t:Start>
        <t:End>2026-07-23T12:30:00Z</t:End>
        <t:IsRecurring>true</t:IsRecurring>
        <t:CalendarItemType>RecurringMaster</t:CalendarItemType>
      </t:CalendarItem></t:Create></m:Changes>
    </m:SyncFolderItemsResponseMessage>
  </m:ResponseMessages></m:SyncFolderItemsResponse></s:Body>
</s:Envelope>"#;
        let master_detail = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body><m:GetItemResponse><m:ResponseMessages>
    <m:GetItemResponseMessage ResponseClass="Success">
      <m:Items><t:CalendarItem>
        <t:ItemId Id="MASTER" ChangeKey="MCK"/>
        <t:Subject>Austausch</t:Subject>
        <t:Start>2026-07-23T12:00:00Z</t:Start>
        <t:End>2026-07-23T12:30:00Z</t:End>
        <t:CalendarItemType>RecurringMaster</t:CalendarItemType>
        <t:Recurrence>
          <t:DailyRecurrence><t:Interval>14</t:Interval></t:DailyRecurrence>
          <t:NoEndRecurrence><t:StartDate>2026-07-23Z</t:StartDate></t:NoEndRecurrence>
        </t:Recurrence>
        <t:ModifiedOccurrences><t:Occurrence>
          <t:ItemId Id="OCC" ChangeKey="OCK"/>
          <t:Start>2026-08-20T15:00:00Z</t:Start>
          <t:End>2026-08-20T15:30:00Z</t:End>
          <t:OriginalStart>2026-08-20T12:00:00Z</t:OriginalStart>
        </t:Occurrence></t:ModifiedOccurrences>
      </t:CalendarItem></m:Items>
    </m:GetItemResponseMessage>
  </m:ResponseMessages></m:GetItemResponse></s:Body>
</s:Envelope>"#;
        // Same item id, but it says it fills the slot a fortnight earlier.
        let wrong_slot = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body><m:GetItemResponse><m:ResponseMessages>
    <m:GetItemResponseMessage ResponseClass="Success">
      <m:Items><t:CalendarItem>
        <t:ItemId Id="OCC" ChangeKey="OCK"/>
        <t:Subject>Ein anderer Termin</t:Subject>
        <t:Start>2026-08-06T15:00:00Z</t:Start>
        <t:End>2026-08-06T15:30:00Z</t:End>
        <t:OriginalStart>2026-08-06T12:00:00Z</t:OriginalStart>
        <t:CalendarItemType>Exception</t:CalendarItemType>
      </t:CalendarItem></m:Items>
    </m:GetItemResponseMessage>
  </m:ResponseMessages></m:GetItemResponse></s:Body>
</s:Envelope>"#;
        let _sync = server
            .mock("POST", "/")
            .match_body(mockito::Matcher::Regex("SyncFolderItems".into()))
            .with_status(200)
            .with_body(sync_body)
            .create_async()
            .await;
        let _occurrence = server
            .mock("POST", "/")
            .match_body(mockito::Matcher::Regex(
                r#"(?s)GetItem.*calendar:OriginalStart"#.into(),
            ))
            .with_status(200)
            .with_body(wrong_slot)
            .create_async()
            .await;
        let _master = server
            .mock("POST", "/")
            .match_body(mockito::Matcher::Regex(
                r#"(?s)GetItem.*calendar:ModifiedOccurrences"#.into(),
            ))
            .with_status(200)
            .with_body(master_detail)
            .create_async()
            .await;

        let state = sync_events_to_completion(&client_for(&server), "FA|FCK", Default::default())
            .await
            .unwrap();
        let occurrence = state.items["MASTER"]
            .modified_occurrences
            .first()
            .expect("the occurrence is cached");
        assert!(
            occurrence.own.is_none(),
            "an item for another slot must not be taken",
        );
    }

    #[tokio::test]
    async fn update_event_on_occurrence_resolves_master_first() {
        // Two POSTs in sequence to the same endpoint:
        //   1. GetItem with RecurringMasterItemId → returns the
        //      master's ItemId (MASTER-ID / MCK-V1).
        //   2. UpdateItem against MASTER-ID → returns the new
        //      ChangeKey (MCK-V2).
        // We use mockito's body-regex matching to bind each mock to
        // the right SOAP body shape, so the order doesn't depend on
        // when the framework happens to evaluate them.
        let mut server = Server::new_async().await;
        let master_lookup_body = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body>
    <m:GetItemResponse>
      <m:ResponseMessages>
        <m:GetItemResponseMessage ResponseClass="Success">
          <m:ResponseCode>NoError</m:ResponseCode>
          <m:Items>
            <t:CalendarItem>
              <t:ItemId Id="MASTER-ID" ChangeKey="MCK-V1"/>
            </t:CalendarItem>
          </m:Items>
        </m:GetItemResponseMessage>
      </m:ResponseMessages>
    </m:GetItemResponse>
  </s:Body>
</s:Envelope>"#;
        let update_body = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body>
    <m:UpdateItemResponse>
      <m:ResponseMessages>
        <m:UpdateItemResponseMessage ResponseClass="Success">
          <m:ResponseCode>NoError</m:ResponseCode>
          <m:Items>
            <t:CalendarItem>
              <t:ItemId Id="MASTER-ID" ChangeKey="MCK-V2"/>
            </t:CalendarItem>
          </m:Items>
        </m:UpdateItemResponseMessage>
      </m:ResponseMessages>
    </m:UpdateItemResponse>
  </s:Body>
</s:Envelope>"#;
        let _m1 = server
            .mock("POST", "/")
            .match_body(mockito::Matcher::Regex("RecurringMasterItemId".into()))
            .with_status(200)
            .with_body(master_lookup_body)
            .create_async()
            .await;
        // The series' own copy, read before writing: a series is never
        // written blind (decision 248).
        let copy_body = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body><m:GetItemResponse><m:ResponseMessages>
    <m:GetItemResponseMessage ResponseClass="Success">
      <m:ResponseCode>NoError</m:ResponseCode>
      <m:Items><t:CalendarItem>
        <t:ItemId Id="MASTER-ID" ChangeKey="MCK-V1"/>
        <t:Subject>Series</t:Subject>
        <t:Start>2026-05-20T08:00:00Z</t:Start>
        <t:End>2026-05-20T09:00:00Z</t:End>
        <t:IsAllDayEvent>false</t:IsAllDayEvent>
        <t:CalendarItemType>RecurringMaster</t:CalendarItemType>
        <t:Recurrence>
          <t:WeeklyRecurrence>
            <t:Interval>1</t:Interval>
            <t:DaysOfWeek>Wednesday</t:DaysOfWeek>
          </t:WeeklyRecurrence>
          <t:NoEndRecurrence><t:StartDate>2026-05-20Z</t:StartDate></t:NoEndRecurrence>
        </t:Recurrence>
      </t:CalendarItem></m:Items>
    </m:GetItemResponseMessage>
  </m:ResponseMessages></m:GetItemResponse></s:Body>
</s:Envelope>"#;
        let _copy = server
            .mock("POST", "/")
            .match_body(mockito::Matcher::Regex(
                r#"(?s)calendar:DeletedOccurrences.*<t:ItemId Id="MASTER-ID""#.into(),
            ))
            .with_status(200)
            .with_body(copy_body)
            .create_async()
            .await;
        let _m2 = server
            .mock("POST", "/")
            .match_body(mockito::Matcher::Regex("UpdateItem".into()))
            .with_status(200)
            .with_body(update_body)
            .create_async()
            .await;

        let starting = Event {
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
            // Occurrence-prefixed id — update_event should resolve
            // master via GetItem before issuing the UpdateItem.
            id: "O:OCC-ID|OCK".into(),
            calendar_id: "FOLDER-ID|FCK".into(),
            title: "Renamed series".into(),
            description: None,
            location: None,
            start: "2026-05-20T08:00:00Z".parse().unwrap(),
            end: "2026-05-20T09:00:00Z".parse().unwrap(),
            all_day: false,
            // The series' own rule, so the write keeps it: a series-wide
            // write that deleted the rule would end on a single (`saved_kind`).
            recurrence: Some(cal_core::EventRecurrence {
                rrule: "FREQ=WEEKLY;BYDAY=WE".into(),
                exceptions: Vec::new(),
            }),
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
            created_at: "2026-05-19T00:00:00Z".parse().unwrap(),
            updated_at: "2026-05-19T00:00:00Z".parse().unwrap(),
            etag: Some("OCK".into()),
            organizer: None,
            attendee_responses: Vec::new(),
            cancelled: false,
            scheduling_silenced: false,
            invites_by_file: false,
            ical_uid: None,
        };
        let updated = update_event(&client_for(&server), &starting, None)
            .await
            .unwrap();
        // After series-wide write the kind flips to RecurringMaster
        // (`M:`), and the id holds the freshly rotated ChangeKey.
        assert_eq!(updated.id, "M:MASTER-ID|MCK-V2");
        assert_eq!(updated.etag.as_deref(), Some("MCK-V2"));
    }

    /// Editing one changed occurrence (an override id): the exception is
    /// resolved from the series head, the update goes to its own item without
    /// deleting a rule Exchange refuses to delete there (live test round 3), and
    /// the returned event keeps the override id.
    #[tokio::test]
    async fn update_event_on_an_override_writes_the_exception_and_keeps_its_id() {
        use std::sync::{Arc, Mutex};
        let mut server = Server::new_async().await;
        let series = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body><m:GetItemResponse><m:ResponseMessages>
    <m:GetItemResponseMessage ResponseClass="Success">
      <m:ResponseCode>NoError</m:ResponseCode>
      <m:Items><t:CalendarItem>
        <t:ItemId Id="MASTER-ID" ChangeKey="MCK-V1"/>
        <t:StartTimeZone Id="W. Europe Standard Time"/>
        <t:EndTimeZone Id="W. Europe Standard Time"/>
        <t:ModifiedOccurrences><t:Occurrence>
          <t:ItemId Id="EXC-ID" ChangeKey="ECK-V1"/>
          <t:Start>2026-10-25T23:00:00Z</t:Start>
          <t:End>2026-10-26T23:00:00Z</t:End>
          <t:OriginalStart>2026-10-25T23:00:00Z</t:OriginalStart>
        </t:Occurrence></t:ModifiedOccurrences>
      </t:CalendarItem></m:Items>
    </m:GetItemResponseMessage>
  </m:ResponseMessages></m:GetItemResponse></s:Body>
</s:Envelope>"#;
        let updated_body = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body><m:UpdateItemResponse><m:ResponseMessages>
    <m:UpdateItemResponseMessage ResponseClass="Success">
      <m:ResponseCode>NoError</m:ResponseCode>
      <m:Items><t:CalendarItem><t:ItemId Id="EXC-ID" ChangeKey="ECK-V2"/></t:CalendarItem></m:Items>
    </m:UpdateItemResponseMessage>
  </m:ResponseMessages></m:UpdateItemResponse></s:Body>
</s:Envelope>"#;
        // The occurrence's own copy, as `read_before` asks for it: the same
        // title and no location of its own, one day earlier than the edit.
        let occurrence = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body><m:GetItemResponse><m:ResponseMessages>
    <m:GetItemResponseMessage ResponseClass="Success">
      <m:ResponseCode>NoError</m:ResponseCode>
      <m:Items><t:CalendarItem>
        <t:ItemId Id="EXC-ID" ChangeKey="ECK-V1"/>
        <t:Subject>Moved to Tuesday</t:Subject>
        <t:Start>2026-10-25T23:00:00Z</t:Start>
        <t:End>2026-10-26T23:00:00Z</t:End>
        <t:IsAllDayEvent>true</t:IsAllDayEvent>
        <t:OriginalStart>2026-10-25T23:00:00Z</t:OriginalStart>
      </t:CalendarItem></m:Items>
    </m:GetItemResponseMessage>
  </m:ResponseMessages></m:GetItemResponse></s:Body>
</s:Envelope>"#;
        let requests = Arc::new(Mutex::new(Vec::<String>::new()));
        let seen = Arc::clone(&requests);
        let _any = server
            .mock("POST", "/")
            .with_status(200)
            .with_body_from_request(move |request| {
                let body = request.utf8_lossy_body().unwrap().into_owned();
                let answer = if body.contains("UpdateItem") {
                    updated_body
                } else if body.contains(r#"Id="EXC-ID""#) {
                    occurrence
                } else {
                    series
                };
                seen.lock().unwrap().push(body);
                answer.as_bytes().to_vec()
            })
            .create_async()
            .await;

        let original_start: chrono::DateTime<chrono::Utc> = "2026-10-25T23:00:00Z".parse().unwrap();
        let override_id =
            crate::mapping::encode_override_event_id("M:MASTER-ID|MCK-V1", original_start);
        let edit = Event {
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
            id: override_id.clone(),
            calendar_id: "FOLDER-ID|FCK".into(),
            title: "Moved to Tuesday".into(),
            description: None,
            location: None,
            // Tuesday 27 to Wednesday 28 October, as this device keeps an
            // all-day day: its own midnights.
            start: crate::mapping::local_midnight_in("2026-10-27".parse().unwrap(), &chrono::Local)
                .unwrap(),
            end: crate::mapping::local_midnight_in("2026-10-28".parse().unwrap(), &chrono::Local)
                .unwrap(),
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
            created_at: "2026-09-18T00:00:00Z".parse().unwrap(),
            updated_at: "2026-09-18T00:00:00Z".parse().unwrap(),
            etag: Some("ECK-V1".into()),
            organizer: None,
            attendee_responses: Vec::new(),
            cancelled: false,
            scheduling_silenced: false,
            invites_by_file: false,
            ical_uid: None,
        };
        let updated = update_event(&client_for(&server), &edit, None)
            .await
            .unwrap();

        let requests = requests.lock().unwrap();
        assert_eq!(
            requests.len(),
            3,
            "the series, the occurrence's own copy, the UpdateItem",
        );
        let read = &requests[1];
        assert!(
            read.contains(r#"<t:ItemId Id="EXC-ID"/>"#),
            "the second read asks for the occurrence by id alone, not for the series: {read}",
        );
        assert!(
            read.contains(r#"FieldURI="calendar:OriginalStart""#),
            "and asks in the exception's own shape: {read}",
        );
        let update = &requests[2];
        assert!(update.contains("UpdateItem"), "{update}");
        assert!(
            update.contains(r#"<t:ItemId Id="EXC-ID" ChangeKey="ECK-V1"/>"#),
            "{update}"
        );
        assert!(!update.contains("calendar:Recurrence"), "{update}");
        // Decision 58a, changed on purpose: this used to assert that the
        // location was WRITTEN on every save — here, a DeleteItemField, on an
        // occurrence that never had a location of its own. Only the slot moved,
        // so only the slot is written.
        assert!(
            !update.contains(r#"FieldURI="calendar:Location""#),
            "an unchanged location is not written: {update}"
        );
        assert!(
            !update.contains("DeleteItemField"),
            "and nothing is deleted either: {update}"
        );
        assert!(
            !update.contains("item:ReminderIsSet"),
            "an unchanged reminder is not written: {update}"
        );
        assert!(!update.contains("item:Subject"), "{update}");
        assert_eq!(
            update.matches("<t:SetItemField>").count(),
            3,
            "Start, End and IsAllDayEvent, and nothing else: {update}"
        );
        // Decision 47a: the day goes out as midnights in the zone its series is
        // stored in, W. Europe here (live round 3, R3-7b), on any device.
        assert!(
            update.contains("<t:Start>2026-10-26T23:00:00Z</t:Start>")
                && update.contains("<t:End>2026-10-27T23:00:00Z</t:End>"),
            "{update}"
        );
        assert!(!update.contains("TimeZone"), "no zone is written: {update}");
        assert_eq!(updated.id, override_id, "the override keeps its id");
        assert_eq!(updated.etag.as_deref(), Some("ECK-V2"));
    }

    /// Decisions 232 and 47a for an exception: its series is stored in a
    /// custom zone Exchange defines in full, and the exception shape asks for
    /// no zone, so the series' definition rides along (`WriteTarget`). Moved
    /// from Monday 26 to Tuesday 27 October, the exception goes out on the
    /// definition's midnights; without the definition its day is refused.
    #[tokio::test]
    async fn an_exception_of_a_custom_zone_series_moves_on_the_series_definition() {
        use std::sync::{Arc, Mutex};
        let mut server = Server::new_async().await;
        let series = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body><m:GetItemResponse><m:ResponseMessages>
    <m:GetItemResponseMessage ResponseClass="Success">
      <m:ResponseCode>NoError</m:ResponseCode>
      <m:Items><t:CalendarItem>
        <t:ItemId Id="MASTER-ID" ChangeKey="MCK-V1"/>
        <t:StartTimeZone Id="Customized Time Zone" Name="">
          <t:Periods>
            <t:Period Bias="-PT1H" Name="Standard" Id="c/std"/>
            <t:Period Bias="-PT2H" Name="Daylight" Id="c/dst"/>
          </t:Periods>
          <t:TransitionsGroups><t:TransitionsGroup Id="0">
            <t:RecurringDayTransition><t:To Kind="Period">c/dst</t:To><t:TimeOffset>PT2H</t:TimeOffset><t:Month>3</t:Month><t:DayOfWeek>Sunday</t:DayOfWeek><t:Occurrence>-1</t:Occurrence></t:RecurringDayTransition>
            <t:RecurringDayTransition><t:To Kind="Period">c/std</t:To><t:TimeOffset>PT3H</t:TimeOffset><t:Month>10</t:Month><t:DayOfWeek>Sunday</t:DayOfWeek><t:Occurrence>-1</t:Occurrence></t:RecurringDayTransition>
          </t:TransitionsGroup></t:TransitionsGroups>
          <t:Transitions><t:Transition><t:To Kind="Group">0</t:To></t:Transition></t:Transitions>
        </t:StartTimeZone>
        <t:ModifiedOccurrences><t:Occurrence>
          <t:ItemId Id="EXC-ID" ChangeKey="ECK-V1"/>
          <t:Start>2026-10-25T23:00:00Z</t:Start>
          <t:End>2026-10-26T23:00:00Z</t:End>
          <t:OriginalStart>2026-10-25T23:00:00Z</t:OriginalStart>
        </t:Occurrence></t:ModifiedOccurrences>
      </t:CalendarItem></m:Items>
    </m:GetItemResponseMessage>
  </m:ResponseMessages></m:GetItemResponse></s:Body>
</s:Envelope>"#;
        let occurrence = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body><m:GetItemResponse><m:ResponseMessages>
    <m:GetItemResponseMessage ResponseClass="Success">
      <m:ResponseCode>NoError</m:ResponseCode>
      <m:Items><t:CalendarItem>
        <t:ItemId Id="EXC-ID" ChangeKey="ECK-V1"/>
        <t:Subject>Custom zone</t:Subject>
        <t:Start>2026-10-25T23:00:00Z</t:Start>
        <t:End>2026-10-26T23:00:00Z</t:End>
        <t:IsAllDayEvent>true</t:IsAllDayEvent>
        <t:OriginalStart>2026-10-25T23:00:00Z</t:OriginalStart>
      </t:CalendarItem></m:Items>
    </m:GetItemResponseMessage>
  </m:ResponseMessages></m:GetItemResponse></s:Body>
</s:Envelope>"#;
        let updated = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body><m:UpdateItemResponse><m:ResponseMessages>
    <m:UpdateItemResponseMessage ResponseClass="Success">
      <m:ResponseCode>NoError</m:ResponseCode>
      <m:Items><t:CalendarItem><t:ItemId Id="EXC-ID" ChangeKey="ECK-V2"/></t:CalendarItem></m:Items>
    </m:UpdateItemResponseMessage>
  </m:ResponseMessages></m:UpdateItemResponse></s:Body>
</s:Envelope>"#;
        let requests = Arc::new(Mutex::new(Vec::<String>::new()));
        let seen = Arc::clone(&requests);
        let _any = server
            .mock("POST", "/")
            .with_status(200)
            .with_body_from_request(move |request| {
                let body = request.utf8_lossy_body().unwrap().into_owned();
                let answer = if body.contains("UpdateItem") {
                    updated
                } else if body.contains(r#"Id="EXC-ID""#) {
                    occurrence
                } else {
                    series
                };
                seen.lock().unwrap().push(body);
                answer.as_bytes().to_vec()
            })
            .create_async()
            .await;

        let original_start: chrono::DateTime<chrono::Utc> = "2026-10-25T23:00:00Z".parse().unwrap();
        let midnight = |d: &str| {
            crate::mapping::local_midnight_in(d.parse().unwrap(), &chrono::Local).unwrap()
        };
        let edit = Event {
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
            id: crate::mapping::encode_override_event_id("M:MASTER-ID|MCK-V1", original_start),
            calendar_id: "FOLDER-ID|FCK".into(),
            title: "Custom zone".into(),
            description: None,
            location: None,
            start: midnight("2026-10-27"),
            end: midnight("2026-10-28"),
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
            created_at: "2026-09-18T00:00:00Z".parse().unwrap(),
            updated_at: "2026-09-18T00:00:00Z".parse().unwrap(),
            etag: Some("ECK-V1".into()),
            organizer: None,
            attendee_responses: Vec::new(),
            cancelled: false,
            scheduling_silenced: false,
            invites_by_file: false,
            ical_uid: None,
        };
        update_event(&client_for(&server), &edit, None)
            .await
            .unwrap();

        let requests = requests.lock().unwrap();
        let update = requests
            .iter()
            .find(|b| b.contains("UpdateItem"))
            .expect("an UpdateItem");
        assert!(
            update.contains("<t:Start>2026-10-26T23:00:00Z</t:Start>")
                && update.contains("<t:End>2026-10-27T23:00:00Z</t:End>"),
            "{update}"
        );
        assert!(!update.contains("TimeZone"), "{update}");
    }

    /// Decision 217: an all-day exception's row is read in its series' zone,
    /// and so is the copy the update compares with — the exception shape asks
    /// for no zone of its own. Read without one, New Zealand's summer named the
    /// day before, the slot counted as moved, and renaming the occurrence wrote
    /// its slot back.
    #[tokio::test]
    async fn an_all_day_exception_renamed_in_auckland_keeps_its_slot() {
        use std::sync::{Arc, Mutex};
        let auckland = crate::test_zone("Pacific/Auckland");
        let mut server = Server::new_async().await;
        let series = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body><m:GetItemResponse><m:ResponseMessages>
    <m:GetItemResponseMessage ResponseClass="Success">
      <m:ResponseCode>NoError</m:ResponseCode>
      <m:Items><t:CalendarItem>
        <t:ItemId Id="MASTER-ID" ChangeKey="MCK-V1"/>
        <t:IsAllDayEvent>true</t:IsAllDayEvent>
        <t:StartTimeZone Id="New Zealand Standard Time"/>
        <t:EndTimeZone Id="New Zealand Standard Time"/>
        <t:ModifiedOccurrences><t:Occurrence>
          <t:ItemId Id="EXC-ID" ChangeKey="ECK-V1"/>
          <t:Start>2027-01-14T11:00:00Z</t:Start>
          <t:End>2027-01-15T11:00:00Z</t:End>
          <t:OriginalStart>2027-01-14T11:00:00Z</t:OriginalStart>
        </t:Occurrence></t:ModifiedOccurrences>
      </t:CalendarItem></m:Items>
    </m:GetItemResponseMessage>
  </m:ResponseMessages></m:GetItemResponse></s:Body>
</s:Envelope>"#;
        let occurrence = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body><m:GetItemResponse><m:ResponseMessages>
    <m:GetItemResponseMessage ResponseClass="Success">
      <m:ResponseCode>NoError</m:ResponseCode>
      <m:Items><t:CalendarItem>
        <t:ItemId Id="EXC-ID" ChangeKey="ECK-V1"/>
        <t:Subject>Old title</t:Subject>
        <t:Start>2027-01-14T11:00:00Z</t:Start>
        <t:End>2027-01-15T11:00:00Z</t:End>
        <t:IsAllDayEvent>true</t:IsAllDayEvent>
        <t:OriginalStart>2027-01-14T11:00:00Z</t:OriginalStart>
      </t:CalendarItem></m:Items>
    </m:GetItemResponseMessage>
  </m:ResponseMessages></m:GetItemResponse></s:Body>
</s:Envelope>"#;
        let updated_body = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body><m:UpdateItemResponse><m:ResponseMessages>
    <m:UpdateItemResponseMessage ResponseClass="Success">
      <m:ResponseCode>NoError</m:ResponseCode>
      <m:Items><t:CalendarItem><t:ItemId Id="EXC-ID" ChangeKey="ECK-V2"/></t:CalendarItem></m:Items>
    </m:UpdateItemResponseMessage>
  </m:ResponseMessages></m:UpdateItemResponse></s:Body>
</s:Envelope>"#;
        let requests = Arc::new(Mutex::new(Vec::<String>::new()));
        let seen = Arc::clone(&requests);
        let _any = server
            .mock("POST", "/")
            .with_status(200)
            .with_body_from_request(move |request| {
                let body = request.utf8_lossy_body().unwrap().into_owned();
                let answer = if body.contains("UpdateItem") {
                    updated_body
                } else if body.contains(r#"Id="EXC-ID""#) {
                    occurrence
                } else {
                    series
                };
                seen.lock().unwrap().push(body);
                answer.as_bytes().to_vec()
            })
            .create_async()
            .await;

        // The row as the read gives it: the local midnights of 15 and 16 January.
        let raw: chrono::DateTime<chrono::Utc> = "2027-01-14T11:00:00Z".parse().unwrap();
        let start =
            crate::mapping::all_day_anchor(raw, Some(&crate::mapping::DayZone::Tz(auckland)));
        let end = crate::mapping::all_day_anchor(
            "2027-01-15T11:00:00Z".parse().unwrap(),
            Some(&crate::mapping::DayZone::Tz(auckland)),
        );
        let edit = Event {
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
            id: crate::mapping::encode_override_event_id("M:MASTER-ID|MCK-V1", start),
            calendar_id: "FOLDER-ID|FCK".into(),
            title: "New title".into(),
            description: None,
            location: None,
            start,
            end,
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
            created_at: "2026-09-18T00:00:00Z".parse().unwrap(),
            updated_at: "2026-09-18T00:00:00Z".parse().unwrap(),
            etag: Some("ECK-V1".into()),
            organizer: None,
            attendee_responses: Vec::new(),
            cancelled: false,
            scheduling_silenced: false,
            invites_by_file: false,
            ical_uid: None,
        };
        update_event(&client_for(&server), &edit, None)
            .await
            .unwrap();
        let requests = requests.lock().unwrap();
        let update = requests
            .iter()
            .find(|body| body.contains("UpdateItem"))
            .expect("an update");
        assert!(update.contains("item:Subject"), "{update}");
        assert!(
            !update.contains("calendar:Start"),
            "the slot stays: {update}"
        );
    }

    /// Answers an exception update with `update_code` and records every
    /// request: the series GetItem, the GetItem for the occurrence's own copy
    /// (decision 58a), the UpdateItem, and whatever follows.
    async fn refuse_exception_update(
        server: &mut Server,
        update_code: &'static str,
    ) -> std::sync::Arc<std::sync::Mutex<Vec<String>>> {
        refuse_exception_update_and_delete(server, update_code, "NoError").await
    }

    /// [`refuse_exception_update`], with the `DeleteItem` of the exception
    /// answered `delete_code`.
    async fn refuse_exception_update_and_delete(
        server: &mut Server,
        update_code: &'static str,
        delete_code: &'static str,
    ) -> std::sync::Arc<std::sync::Mutex<Vec<String>>> {
        use std::sync::{Arc, Mutex};
        let envelope = |inner: String| {
            format!(
                r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body>{inner}</s:Body>
</s:Envelope>"#
            )
        };
        let series = envelope(
            r#"<m:GetItemResponse><m:ResponseMessages>
    <m:GetItemResponseMessage ResponseClass="Success">
      <m:ResponseCode>NoError</m:ResponseCode>
      <m:Items><t:CalendarItem>
        <t:ItemId Id="MASTER-ID" ChangeKey="MCK-V1"/>
        <t:ModifiedOccurrences><t:Occurrence>
          <t:ItemId Id="EXC-ID" ChangeKey="ECK-V1"/>
          <t:Start>2026-10-20T09:00:00Z</t:Start>
          <t:End>2026-10-20T10:00:00Z</t:End>
          <t:OriginalStart>2026-10-20T08:00:00Z</t:OriginalStart>
        </t:Occurrence></t:ModifiedOccurrences>
      </t:CalendarItem></m:Items>
    </m:GetItemResponseMessage>
  </m:ResponseMessages></m:GetItemResponse>"#
                .to_string(),
        );
        let refused = envelope(format!(
            r#"<m:UpdateItemResponse><m:ResponseMessages>
    <m:UpdateItemResponseMessage ResponseClass="Error">
      <m:MessageText>refused</m:MessageText>
      <m:ResponseCode>{update_code}</m:ResponseCode>
    </m:UpdateItemResponseMessage>
  </m:ResponseMessages></m:UpdateItemResponse>"#
        ));
        let created = envelope(
            r#"<m:CreateItemResponse><m:ResponseMessages>
    <m:CreateItemResponseMessage ResponseClass="Success">
      <m:ResponseCode>NoError</m:ResponseCode>
      <m:Items><t:CalendarItem><t:ItemId Id="NEW-ID" ChangeKey="NCK"/></t:CalendarItem></m:Items>
    </m:CreateItemResponseMessage>
  </m:ResponseMessages></m:CreateItemResponse>"#
                .to_string(),
        );
        let class = if delete_code == "NoError" {
            "Success"
        } else {
            "Error"
        };
        let deleted = envelope(format!(
            r#"<m:DeleteItemResponse><m:ResponseMessages>
    <m:DeleteItemResponseMessage ResponseClass="{class}">
      <m:ResponseCode>{delete_code}</m:ResponseCode>
    </m:DeleteItemResponseMessage>
  </m:ResponseMessages></m:DeleteItemResponse>"#
        ));
        // What the exception owns, for `read_before`: its own subject at its
        // own time, so the refused update carries the fields the edit changed.
        let occurrence = envelope(
            r#"<m:GetItemResponse><m:ResponseMessages>
    <m:GetItemResponseMessage ResponseClass="Success">
      <m:ResponseCode>NoError</m:ResponseCode>
      <m:Items><t:CalendarItem>
        <t:ItemId Id="EXC-ID" ChangeKey="ECK-V1"/>
        <t:Subject>Original</t:Subject>
        <t:Start>2026-10-20T09:00:00Z</t:Start>
        <t:End>2026-10-20T10:00:00Z</t:End>
        <t:OriginalStart>2026-10-20T08:00:00Z</t:OriginalStart>
      </t:CalendarItem></m:Items>
    </m:GetItemResponseMessage>
  </m:ResponseMessages></m:GetItemResponse>"#
                .to_string(),
        );
        let requests = Arc::new(Mutex::new(Vec::<String>::new()));
        let seen = Arc::clone(&requests);
        server
            .mock("POST", "/")
            .with_status(200)
            .with_body_from_request(move |request| {
                let body = request.utf8_lossy_body().unwrap().into_owned();
                let answer = if body.contains("UpdateItem") {
                    &refused
                } else if body.contains("CreateItem") {
                    &created
                } else if body.contains("DeleteItem") {
                    &deleted
                } else if body.contains(r#"Id="EXC-ID""#) {
                    &occurrence
                } else {
                    &series
                };
                seen.lock().unwrap().push(body);
                answer.as_bytes().to_vec()
            })
            .create_async()
            .await;
        requests
    }

    /// The exception of the Tuesday 08:00Z slot, dragged to Thursday.
    fn exception_moved_to_thursday() -> Event {
        let original_start: chrono::DateTime<chrono::Utc> = "2026-10-20T08:00:00Z".parse().unwrap();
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
            id: crate::mapping::encode_override_event_id("M:MASTER-ID|MCK-V1", original_start),
            calendar_id: "FOLDER-ID|FCK".into(),
            title: "Retitled".into(),
            description: None,
            location: None,
            start: "2026-10-22T09:00:00Z".parse().unwrap(),
            end: "2026-10-22T10:00:00Z".parse().unwrap(),
            all_day: false,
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
            created_at: "2026-09-18T00:00:00Z".parse().unwrap(),
            updated_at: "2026-09-18T00:00:00Z".parse().unwrap(),
            etag: Some("ECK-V1".into()),
            organizer: None,
            attendee_responses: Vec::new(),
            cancelled: false,
            scheduling_silenced: false,
            invites_by_file: false,
            ical_uid: None,
        }
    }

    /// Exchange will not move an exception past a neighbouring occurrence
    /// (decision 64a), nor into the time of one. The exception is detached instead, as an unchanged
    /// occurrence always is: a single at the new time, the exception gone
    /// from its series without a cancellation.
    #[tokio::test]
    async fn an_exception_exchange_will_not_move_is_detached() {
        for code in [
            "ErrorOccurrenceCrossingBoundary",
            "ErrorOccurrenceTimeSpanTooBig",
        ] {
            is_detached_for(code).await;
        }
    }

    async fn is_detached_for(code: &'static str) {
        let mut server = Server::new_async().await;
        let requests = refuse_exception_update(&mut server, code).await;

        let updated = update_event(&client_for(&server), &exception_moved_to_thursday(), None)
            .await
            .unwrap();

        let requests = requests.lock().unwrap();
        assert_eq!(
            requests.len(),
            5,
            "the series, the occurrence's own copy, UpdateItem, CreateItem, DeleteItem",
        );
        let update = &requests[2];
        assert!(
            update.contains("Retitled") && update.contains("2026-10-22T09:00:00Z"),
            "the refused update carried the title and the time the edit changed: {update}",
        );
        let create = &requests[3];
        assert!(create.contains("CreateItem"), "{create}");
        assert!(create.contains("Retitled"), "{create}");
        assert!(create.contains("2026-10-22T09:00:00Z"), "{create}");
        assert!(!create.contains("<t:Recurrence>"), "{create}");
        // The detached single is CREATED, not updated: it is written in full,
        // with the location the edit carries and none it does not.
        let delete = &requests[4];
        assert!(delete.contains("DeleteItem"), "{delete}");
        assert!(
            delete.contains(r#"<t:ItemId Id="EXC-ID" ChangeKey="ECK-V1"/>"#),
            "the exception's own item, never the series: {delete}"
        );
        assert!(delete.contains("SendToNone"), "{delete}");
        assert_eq!(
            updated.id,
            encode_event_id(EventIdKind::Single, "NEW-ID", Some("NCK")),
            "the event that comes back is the new single"
        );
    }

    /// E6, 4e: the detached single is created in the zones the exception's
    /// row carries, its series', each edge its own; the refused update wrote
    /// none (P3). One Exchange cannot store falls away from the single (F3),
    /// as does one the server does not list (41a); without any the create
    /// names none.
    #[tokio::test]
    async fn a_detached_exception_keeps_its_zones() {
        let in_zones = |start: &str, end: &str| Event {
            tzid: Some(start.into()),
            end_tzid: Some(end.into()),
            ..exception_moved_to_thursday()
        };
        let only_utc = ServerTimeZones::new(["UTC"]);
        for (what, edit, server_zones, wire, returned) in [
            (
                "both zones",
                in_zones("Europe/Berlin", "America/New_York"),
                None,
                Some(("W. Europe Standard Time", "Eastern Standard Time")),
                (Some("Europe/Berlin"), Some("America/New_York")),
            ),
            (
                "a zone Exchange cannot store",
                in_zones("Antarctica/Troll", "Antarctica/Troll"),
                None,
                None,
                (None, None),
            ),
            (
                "zones the server does not list",
                in_zones("Europe/Berlin", "America/New_York"),
                Some(&only_utc),
                None,
                (None, None),
            ),
            (
                "no zone",
                exception_moved_to_thursday(),
                None,
                None,
                (None, None),
            ),
        ] {
            let mut server = Server::new_async().await;
            let requests =
                refuse_exception_update(&mut server, "ErrorOccurrenceCrossingBoundary").await;
            let updated = update_event(&client_for(&server), &edit, server_zones)
                .await
                .expect(what);
            let requests = requests.lock().unwrap();
            assert!(
                !requests[2].contains("TimeZone"),
                "{what}: the refused update named no zone: {}",
                requests[2]
            );
            let create = &requests[3];
            assert!(create.contains("CreateItem"), "{what}: {create}");
            match wire {
                Some((start, end)) => {
                    assert!(
                        create.contains(&format!(r#"<t:StartTimeZone Id="{start}"/>"#)),
                        "{what}: {create}"
                    );
                    assert!(
                        create.contains(&format!(r#"<t:EndTimeZone Id="{end}"/>"#)),
                        "{what}: {create}"
                    );
                }
                None => assert!(!create.contains("TimeZone"), "{what}: {create}"),
            }
            assert_eq!(
                (updated.tzid.as_deref(), updated.end_tzid.as_deref()),
                returned,
                "{what}"
            );
        }
    }

    /// The single stands, and the server kept the exception beside it: the host is told to
    /// delete that. An error would have it detach another single.
    #[tokio::test]
    async fn a_detached_exception_whose_delete_fails_says_that_it_is_still_there() {
        for (code, deletion) in [
            ("ErrorServerBusy", OriginalDeletion::Busy),
            ("ErrorInternalServerError", OriginalDeletion::Failed),
        ] {
            let mut server = Server::new_async().await;
            let requests = refuse_exception_update_and_delete(
                &mut server,
                "ErrorOccurrenceCrossingBoundary",
                code,
            )
            .await;

            let moved = exception_moved_to_thursday();
            let single = update_event(&client_for(&server), &moved, None)
                .await
                .expect(code);

            assert_ne!(single.id, moved.id);
            let left = single.original_left_in.expect(code);
            assert_eq!(left.container, moved.calendar_id);
            assert_eq!(left.deletion, deletion, "{code}");
            let requests = requests.lock().unwrap();
            assert!(requests[3].contains("CreateItem"), "the single was created");
            assert!(
                requests[4].contains("DeleteItem"),
                "and the exception's delete sent"
            );
        }
    }

    /// Any other refusal stays a refusal: nothing is created or deleted.
    #[tokio::test]
    async fn an_exception_update_refused_otherwise_is_an_error() {
        let mut server = Server::new_async().await;
        let requests = refuse_exception_update(&mut server, "ErrorIrresolvableConflict").await;

        let err = update_event(&client_for(&server), &exception_moved_to_thursday(), None)
            .await
            .unwrap_err();

        assert!(
            matches!(err, EwsError::Conflict(_)),
            "it was changed between the read and the write: {err:?}"
        );
        assert_eq!(
            requests.lock().unwrap().len(),
            3,
            "the series, the occurrence's own copy, and the UpdateItem — nothing else",
        );
    }

    /// The server's copy of `ITEM-ID` at version `change_key`: "Standup" in
    /// Room 2, 08:00Z to 09:00Z, plus whatever `extra` the test needs.
    fn server_copy(change_key: &str, extra: &str) -> String {
        format!(
            r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body><m:GetItemResponse><m:ResponseMessages>
    <m:GetItemResponseMessage ResponseClass="Success">
      <m:ResponseCode>NoError</m:ResponseCode>
      <m:Items><t:CalendarItem>
        <t:ItemId Id="ITEM-ID" ChangeKey="{change_key}"/>
        <t:Subject>Standup</t:Subject>
        <t:Location>Room 2</t:Location>
        <t:Start>2026-05-20T08:00:00Z</t:Start>
        <t:End>2026-05-20T09:00:00Z</t:End>
{extra}
      </t:CalendarItem></m:Items>
    </m:GetItemResponseMessage>
  </m:ResponseMessages></m:GetItemResponse></s:Body>
</s:Envelope>"#
        )
    }

    /// A `GetItem` that fails with `code`.
    fn read_fault(code: &str) -> String {
        format!(
            r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body><m:GetItemResponse><m:ResponseMessages>
    <m:GetItemResponseMessage ResponseClass="Error">
      <m:MessageText>no</m:MessageText>
      <m:ResponseCode>{code}</m:ResponseCode>
    </m:GetItemResponseMessage>
  </m:ResponseMessages></m:GetItemResponse></s:Body>
</s:Envelope>"#
        )
    }

    /// A successful `UpdateItem` answer leaving `ITEM-ID` at `change_key`.
    fn update_answer(change_key: &str) -> String {
        format!(
            r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body><m:UpdateItemResponse><m:ResponseMessages>
    <m:UpdateItemResponseMessage ResponseClass="Success">
      <m:ResponseCode>NoError</m:ResponseCode>
      <m:Items><t:CalendarItem><t:ItemId Id="ITEM-ID" ChangeKey="{change_key}"/></t:CalendarItem></m:Items>
    </m:UpdateItemResponseMessage>
  </m:ResponseMessages></m:UpdateItemResponse></s:Body>
</s:Envelope>"#
        )
    }

    /// Answers every `GetItem` with `read` and everything else with `write`,
    /// recording each request body in order.
    async fn read_then_write(
        server: &mut Server,
        read: String,
        write: String,
    ) -> std::sync::Arc<std::sync::Mutex<Vec<String>>> {
        use std::sync::{Arc, Mutex};
        let requests = Arc::new(Mutex::new(Vec::<String>::new()));
        let seen = Arc::clone(&requests);
        server
            .mock("POST", "/")
            .with_status(200)
            .with_body_from_request(move |request| {
                let body = request.utf8_lossy_body().unwrap().into_owned();
                let answer = if body.contains("<m:GetItem>") {
                    read.clone()
                } else {
                    write.clone()
                };
                seen.lock().unwrap().push(body);
                answer.into_bytes()
            })
            .create_async()
            .await;
        requests
    }

    /// The edit the host hands over for `ITEM-ID`: field for field what
    /// [`server_copy`] holds.
    fn saved_single() -> Event {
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
            id: "S:ITEM-ID|CK-V1".into(),
            calendar_id: "FOLDER-ID|FCK".into(),
            title: "Standup".into(),
            description: None,
            location: Some("Room 2".into()),
            start: "2026-05-20T08:00:00Z".parse().unwrap(),
            end: "2026-05-20T09:00:00Z".parse().unwrap(),
            all_day: false,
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
            created_at: "2026-05-19T00:00:00Z".parse().unwrap(),
            updated_at: "2026-05-19T00:00:00Z".parse().unwrap(),
            // It names no version: it goes over the one the server has.
            etag: None,
            organizer: None,
            attendee_responses: Vec::new(),
            cancelled: false,
            scheduling_silenced: false,
            invites_by_file: false,
            ical_uid: None,
        }
    }

    /// A change goes over the version it was made from alone: where Exchange holds
    /// another by now, nothing is written. What a changed occurrence without its own
    /// copy says of itself is no version.
    #[tokio::test]
    async fn a_change_over_another_version_is_turned_down_unsent() {
        for (seen, goes) in [("CK-V9", true), ("CK-V1", false), ("inherited:CK-V1", true)] {
            let mut server = Server::new_async().await;
            let read = server_copy("CK-V9", "");
            let requests = read_then_write(&mut server, read, update_answer("CK-V10")).await;
            let edit = Event {
                title: "Standup, short".into(),
                etag: Some(seen.into()),
                ..saved_single()
            };
            let saved = update_event(&client_for(&server), &edit, None).await;
            let requests = requests.lock().unwrap();
            if goes {
                assert_eq!(saved.unwrap().etag.as_deref(), Some("CK-V10"));
                assert_eq!(requests.len(), 2, "{seen}: {requests:?}");
                assert!(requests[1].contains(r#"ConflictResolution="NeverOverwrite""#));
                assert!(requests[1].contains(r#"ChangeKey="CK-V9""#));
            } else {
                let err = saved.unwrap_err();
                assert!(matches!(err, EwsError::Conflict(_)), "{seen}: {err:?}");
                assert_eq!(requests.len(), 1, "{seen}: {requests:?}");
            }
        }
    }

    /// Nor is it where somebody changed it between the read and the write.
    #[tokio::test]
    async fn a_change_made_between_the_read_and_the_write_is_a_conflict() {
        for code in ["ErrorIrresolvableConflict", "ErrorStaleObject"] {
            let mut server = Server::new_async().await;
            let refusal = read_fault(code).replace("GetItem", "UpdateItem");
            read_then_write(&mut server, server_copy("CK-V9", ""), refusal).await;
            let edit = Event {
                title: "Standup, short".into(),
                ..saved_single()
            };
            let err = update_event(&client_for(&server), &edit, None)
                .await
                .unwrap_err();
            let core = crate::to_core_error_for_tests(err);
            assert!(
                matches!(core, cal_core::Error::Conflict(_)),
                "{code}: {core:?}"
            );
            assert!(core.never_landed(), "{code}: {core:?}");
        }
    }

    /// The same for a deletion. Exchange has no setting for it, so the version is read
    /// right before; without one to compare, nothing is asked.
    #[tokio::test]
    async fn a_deletion_of_another_version_is_turned_down_unsent() {
        let rows = [
            (Some("CK-V9"), Some(2)),
            (Some("CK-V1"), None),
            (Some("inherited:CK-V1"), Some(1)),
            (None, Some(1)),
        ];
        for (seen, sent) in rows {
            let mut server = Server::new_async().await;
            let answer = update_answer("CK-V9").replace("UpdateItem", "DeleteItem");
            let requests = read_then_write(&mut server, server_copy("CK-V9", ""), answer).await;
            let done = delete_event(&client_for(&server), "S:ITEM-ID|CK-V1", seen, false).await;
            let requests = requests.lock().unwrap();
            let deletes = requests.iter().filter(|r| r.contains("<m:DeleteItem"));
            let Some(sent) = sent else {
                let err = done.unwrap_err();
                assert!(matches!(err, EwsError::Conflict(_)), "{seen:?}: {err:?}");
                assert_eq!(deletes.count(), 0, "{seen:?}: {requests:?}");
                continue;
            };
            done.unwrap();
            assert_eq!(deletes.count(), 1, "{seen:?}: {requests:?}");
            assert_eq!(requests.len(), sent, "{seen:?}: {requests:?}");
            assert_eq!(requests[sent - 1].contains("CK-V9"), sent == 2, "{seen:?}");
        }
    }

    /// A save that changes nothing the server stores sends no update at all:
    /// an `UpdateItem` with an empty `<t:Updates>` is a fault, and on a
    /// meeting every write can mail the guests (decision 76a). What comes
    /// back is the version the server has, so the next save compares against
    /// the right one.
    #[tokio::test]
    async fn a_save_that_builds_no_field_sends_no_update() {
        let mut server = Server::new_async().await;
        let requests = read_then_write(
            &mut server,
            server_copy("CK-V9", ""),
            update_answer("CK-V2"),
        )
        .await;

        let saved = update_event(&client_for(&server), &saved_single(), None)
            .await
            .unwrap();

        let requests = requests.lock().unwrap();
        assert_eq!(
            requests.len(),
            1,
            "the read, and nothing after it: {requests:?}"
        );
        assert_eq!(
            saved.etag.as_deref(),
            Some("CK-V9"),
            "the version the server has, not the one the edit carried",
        );
    }

    /// The same when the diff DOES report a change the write then suppresses:
    /// the server's guest list carries a third person this device never read,
    /// and the host says the edit left the invitees alone (decision 71a). The
    /// gate therefore asks the BUILT XML, not the diff.
    #[tokio::test]
    async fn a_save_the_attendee_rules_suppress_sends_no_update() {
        let mut server = Server::new_async().await;
        let requests = read_then_write(
            &mut server,
            server_copy(
                "CK-V9",
                "        <t:RequiredAttendees><t:Attendee><t:Mailbox>\
<t:EmailAddress>carol@example.com</t:EmailAddress></t:Mailbox></t:Attendee>\
</t:RequiredAttendees>",
            ),
            update_answer("CK-V2"),
        )
        .await;

        let edit = Event {
            keep_attendees: true,
            keep_fields: Vec::new(),
            ..saved_single()
        };
        update_event(&client_for(&server), &edit, None)
            .await
            .unwrap();

        assert_eq!(
            requests.lock().unwrap().len(),
            1,
            "the read, and nothing after it",
        );
    }

    /// The update is applied to the version the read answered with, not to
    /// the one baked into the id (which the host may have cached long ago).
    #[tokio::test]
    async fn the_update_carries_the_change_key_the_before_read_returned() {
        let mut server = Server::new_async().await;
        let requests = read_then_write(
            &mut server,
            server_copy("CK-V9", ""),
            update_answer("CK-V10"),
        )
        .await;

        let edit = Event {
            title: "Standup, 15 minutes".into(),
            ..saved_single()
        };
        let saved = update_event(&client_for(&server), &edit, None)
            .await
            .unwrap();

        let requests = requests.lock().unwrap();
        assert_eq!(requests.len(), 2, "the read, then the update");
        assert!(
            requests[0].contains(r#"<t:ItemId Id="ITEM-ID"/>"#),
            "the read asks by id alone: {}",
            requests[0],
        );
        let update = &requests[1];
        assert!(
            update.contains(r#"<t:ItemId Id="ITEM-ID" ChangeKey="CK-V9"/>"#),
            "the version the read answered with, not the id's CK-V1: {update}",
        );
        assert!(
            !update.contains(r#"FieldURI="calendar:Location""#),
            "and only the title is written: {update}",
        );
        assert_eq!(saved.id, "S:ITEM-ID|CK-V10");
    }

    /// A read that fails on a single or a series head is not fatal: the row is
    /// the user's own, the save writes every field as it always did, and the
    /// log says why (decision 102).
    #[tokio::test]
    async fn a_failed_before_read_on_a_single_still_saves_the_whole_edit() {
        let mut server = Server::new_async().await;
        let requests = read_then_write(
            &mut server,
            read_fault("ErrorItemNotFound"),
            update_answer("CK-V2"),
        )
        .await;

        update_event(&client_for(&server), &saved_single(), None)
            .await
            .expect("the save still goes through");

        let requests = requests.lock().unwrap();
        assert_eq!(requests.len(), 2, "the failed read, then the update");
        let update = &requests[1];
        for field in ["item:Subject", "calendar:Location", "calendar:Start"] {
            assert!(
                update.contains(field),
                "{field} is written without a before: {update}",
            );
        }
        assert!(
            update.contains(r#"<t:ItemId Id="ITEM-ID" ChangeKey="CK-V1"/>"#),
            "with the only version there is, the id's: {update}",
        );
    }

    /// Serves the series that names `EXC-ID` as the exception of the Tuesday
    /// 08:00Z slot, answers the read of `EXC-ID` itself with `own_copy`, and
    /// records every request.
    async fn read_exception_with(
        server: &mut Server,
        own_copy: String,
    ) -> std::sync::Arc<std::sync::Mutex<Vec<String>>> {
        use std::sync::{Arc, Mutex};
        let series = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body><m:GetItemResponse><m:ResponseMessages>
    <m:GetItemResponseMessage ResponseClass="Success">
      <m:ResponseCode>NoError</m:ResponseCode>
      <m:Items><t:CalendarItem>
        <t:ItemId Id="MASTER-ID" ChangeKey="MCK-V1"/>
        <t:ModifiedOccurrences><t:Occurrence>
          <t:ItemId Id="EXC-ID" ChangeKey="ECK-V1"/>
          <t:Start>2026-10-20T09:00:00Z</t:Start>
          <t:End>2026-10-20T10:00:00Z</t:End>
          <t:OriginalStart>2026-10-20T08:00:00Z</t:OriginalStart>
        </t:Occurrence></t:ModifiedOccurrences>
      </t:CalendarItem></m:Items>
    </m:GetItemResponseMessage>
  </m:ResponseMessages></m:GetItemResponse></s:Body>
</s:Envelope>"#
            .to_string();
        let requests = Arc::new(Mutex::new(Vec::<String>::new()));
        let seen = Arc::clone(&requests);
        server
            .mock("POST", "/")
            .with_status(200)
            .with_body_from_request(move |request| {
                let body = request.utf8_lossy_body().unwrap().into_owned();
                let answer = if body.contains(r#"Id="EXC-ID""#) {
                    own_copy.clone()
                } else {
                    series.clone()
                };
                seen.lock().unwrap().push(body);
                answer.into_bytes()
            })
            .create_async()
            .await;
        requests
    }

    /// The series has no exception at that slot: nothing is written, not the
    /// series either, and the refusal is final.
    #[tokio::test]
    async fn an_occurrence_that_is_no_exception_is_refused() {
        let mut server = Server::new_async().await;
        let requests = read_exception_with(&mut server, String::new()).await;
        let slot = "2026-10-27T08:00:00Z".parse().unwrap();
        let event = Event {
            id: crate::mapping::encode_override_event_id("M:MASTER-ID|MCK-V1", slot),
            ..exception_moved_to_thursday()
        };
        let err = update_event(&client_for(&server), &event, None)
            .await
            .unwrap_err();
        let core = crate::to_core_error_for_tests(err);
        let refusal = Some(cal_core::WriteRefusal::OccurrenceNotWritable);
        assert_eq!(core.refusal(), refusal, "{core:?}");
        assert!(core.never_landed());
        let requests = requests.lock().unwrap();
        assert_eq!(requests.len(), 1, "only the series is read");
    }

    /// An exception is the one kind where a full write is the measured defect
    /// (live round 5): without its own copy, every field written is the
    /// SERIES'. When the server answers without that copy, the write is
    /// refused, and the surfaces say so in their own sentence.
    #[tokio::test]
    async fn an_exception_whose_own_copy_cannot_be_read_is_refused() {
        let mut server = Server::new_async().await;
        let answered_without_it = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body><m:GetItemResponse><m:ResponseMessages>
    <m:GetItemResponseMessage ResponseClass="Success">
      <m:ResponseCode>NoError</m:ResponseCode>
      <m:Items/>
    </m:GetItemResponseMessage>
  </m:ResponseMessages></m:GetItemResponse></s:Body>
</s:Envelope>"#;
        let requests = read_exception_with(&mut server, answered_without_it.to_string()).await;

        let err = update_event(&client_for(&server), &exception_moved_to_thursday(), None)
            .await
            .unwrap_err();

        let core = crate::to_core_error_for_tests(err);
        assert_eq!(
            core.refusal(),
            Some(cal_core::WriteRefusal::OccurrenceNotWritable),
            "the surfaces read the refusal as a fact of the error: {core:?}",
        );
        assert!(core.message().contains("own-copy-unreadable"), "{core:?}");
        let requests = requests.lock().unwrap();
        assert_eq!(requests.len(), 2, "the series, the copy that was not there");
        assert!(
            !requests.iter().any(|body| body.contains("UpdateItem")),
            "and nothing was written",
        );
    }

    /// A request that FAILS is not a fact about the occurrence. Nothing is
    /// written, but the error keeps its own kind — here a busy server, which a
    /// second attempt may well get past — instead of telling the user this
    /// occurrence cannot be changed on its own.
    #[tokio::test]
    async fn a_failed_read_of_an_exception_keeps_its_own_error() {
        let mut server = Server::new_async().await;
        let requests = read_exception_with(&mut server, read_fault("ErrorServerBusy")).await;

        let err = update_event(&client_for(&server), &exception_moved_to_thursday(), None)
            .await
            .unwrap_err();

        match &err {
            EwsError::Soap { code, .. } => assert_eq!(code, "ErrorServerBusy"),
            other => panic!("expected the server's own fault, got {other:?}"),
        }
        assert!(
            !err.to_string().contains("occurrence-not-writable"),
            "{err}"
        );
        let requests = requests.lock().unwrap();
        assert!(
            !requests.iter().any(|body| body.contains("UpdateItem")),
            "nothing was written",
        );
    }

    /// Nothing at the address speaks Exchange as the copy is read: said as a copy
    /// that could not be read, which wrote nothing.
    #[test]
    fn a_404_of_the_address_is_a_copy_that_cannot_be_read() {
        let http = |status| EwsError::Http {
            status,
            message: "no".into(),
        };
        assert!(!keeps_its_own_error(&http(404)));
        assert!(keeps_its_own_error(&http(401)));
    }

    /// The fields a time-only edit leaves alone, as the host marks them.
    fn kept_but_the_slot() -> Vec<cal_core::event_diff::EventField> {
        use cal_core::event_diff::EventField;
        EventField::ALL
            .into_iter()
            .filter(|f| {
                !matches!(
                    f,
                    EventField::Start
                        | EventField::End
                        | EventField::Attendees
                        | EventField::ColorHex
                )
            })
            .collect()
    }

    /// Decision 106: another device renamed the event after this one read it.
    /// A time-only save leaves the title as the server has it, although this
    /// device's copy — and so the edit — still carries the old one.
    #[tokio::test]
    async fn another_devices_title_survives_a_time_only_save() {
        let mut server = Server::new_async().await;
        let requests = read_then_write(
            &mut server,
            server_copy("CK-V9", ""),
            update_answer("CK-V10"),
        )
        .await;

        let edit = Event {
            title: "Standup, before the rename".into(),
            start: "2026-05-20T09:00:00Z".parse().unwrap(),
            end: "2026-05-20T10:00:00Z".parse().unwrap(),
            keep_fields: kept_but_the_slot(),
            ..saved_single()
        };
        update_event(&client_for(&server), &edit, None)
            .await
            .unwrap();

        let requests = requests.lock().unwrap();
        let update = &requests[1];
        assert!(!update.contains("item:Subject"), "{update}");
        assert!(update.contains(r#"FieldURI="calendar:Start""#), "{update}");
    }

    /// A read that fails on a single still writes in full what the user did
    /// not leave alone — and nothing they did.
    #[tokio::test]
    async fn a_failed_read_still_leaves_the_kept_fields_alone() {
        use cal_core::event_diff::EventField;
        let mut server = Server::new_async().await;
        let requests = read_then_write(
            &mut server,
            read_fault("ErrorServerBusy"),
            update_answer("CK-V2"),
        )
        .await;

        let edit = Event {
            title: "Standup, renamed".into(),
            keep_fields: EventField::ALL
                .into_iter()
                .filter(|f| {
                    !matches!(
                        f,
                        EventField::Title | EventField::Attendees | EventField::ColorHex
                    )
                })
                .collect(),
            ..saved_single()
        };
        update_event(&client_for(&server), &edit, None)
            .await
            .expect("the save goes through");

        let requests = requests.lock().unwrap();
        let update = &requests[1];
        assert!(update.contains("item:Subject"), "{update}");
        for field in ["calendar:Location", "calendar:Start", "item:ReminderIsSet"] {
            assert!(!update.contains(field), "{field} was left alone: {update}");
        }
    }

    /// An exception Exchange will not move is created again as a single. What
    /// the user did not touch comes from the occurrence's own copy, not from a
    /// row that inherited the series' (decision 106).
    #[tokio::test]
    async fn a_detached_occurrence_takes_what_the_user_did_not_touch_from_its_own_copy() {
        use cal_core::event_diff::EventField;
        let mut server = Server::new_async().await;
        let requests =
            refuse_exception_update(&mut server, "ErrorOccurrenceCrossingBoundary").await;

        let edit = Event {
            title: "The series' title".into(),
            keep_fields: vec![
                EventField::Title,
                EventField::Description,
                EventField::Location,
                EventField::Reminders,
            ],
            ..exception_moved_to_thursday()
        };
        update_event(&client_for(&server), &edit, None)
            .await
            .expect("detached");

        let requests = requests.lock().unwrap();
        let update = &requests[2];
        assert!(!update.contains("item:Subject"), "{update}");
        let create = &requests[3];
        assert!(create.contains("CreateItem"), "{create}");
        assert!(
            create.contains("<t:Subject>Original</t:Subject>"),
            "{create}"
        );
        assert!(!create.contains("The series' title"), "{create}");
        assert!(
            create.contains("2026-10-22T09:00:00Z"),
            "the slot is the edit's: {create}"
        );
    }

    /// The diff belongs to the update path alone. An exception Exchange will
    /// not move is CREATED elsewhere, and a create writes everything it has —
    /// there is nothing on the server yet to compare with.
    #[tokio::test]
    async fn a_detached_exception_still_writes_every_field() {
        let mut server = Server::new_async().await;
        let requests =
            refuse_exception_update(&mut server, "ErrorOccurrenceCrossingBoundary").await;

        let edit = Event {
            location: Some("Room 5".into()),
            reminders: vec![cal_core::Reminder {
                kind: cal_core::ReminderKind::Relative { minutes_before: 15 },
                sound: None,
            }],
            ..exception_moved_to_thursday()
        };
        update_event(&client_for(&server), &edit, None)
            .await
            .expect("detached");

        let requests = requests.lock().unwrap();
        let create = &requests[3];
        assert!(create.contains("CreateItem"), "{create}");
        assert!(
            create.contains("<t:Location>Room 5</t:Location>"),
            "{create}"
        );
        assert!(
            create.contains("<t:ReminderIsSet>true</t:ReminderIsSet>"),
            "{create}",
        );
        assert!(
            create.contains("<t:ReminderMinutesBeforeStart>15</t:ReminderMinutesBeforeStart>"),
            "{create}",
        );
    }

    #[tokio::test]
    async fn add_event_exdate_targets_occurrence_directly_no_master_lookup() {
        // A single mock matching the delete envelope is enough — if
        // add_event_exdate accidentally resolved master, mockito would
        // raise "no matching mock for the GetItem POST" and fail the
        // test.
        let mut server = Server::new_async().await;
        let body = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages">
  <s:Body>
    <m:DeleteItemResponse>
      <m:ResponseMessages>
        <m:DeleteItemResponseMessage ResponseClass="Success">
          <m:ResponseCode>NoError</m:ResponseCode>
        </m:DeleteItemResponseMessage>
      </m:ResponseMessages>
    </m:DeleteItemResponse>
  </s:Body>
</s:Envelope>"#;
        let _m = server
            .mock("POST", "/")
            // `DeleteType` only appears in DeleteItem envelopes —
            // if add_event_exdate accidentally resolved master and
            // sent a GetItem first, the mock wouldn't match and
            // mockito would return the default 501. Silent skip →
            // SendToNone (no attendee cancellation).
            .match_body(mockito::Matcher::AllOf(vec![
                mockito::Matcher::Regex("DeleteType".into()),
                mockito::Matcher::Regex("SendToNone".into()),
            ]))
            .with_status(200)
            .with_body(body)
            .create_async()
            .await;
        add_event_exdate(&client_for(&server), "O:OCC-ID|OCK", false)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn add_event_exdate_with_cancellations_notifies_attendees() {
        // Organizer cancelling just this occurrence → DeleteItem the occurrence
        // id with SendToAllAndSaveCopy so attendees get a per-occurrence CANCEL.
        let mut server = Server::new_async().await;
        let body = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages">
  <s:Body>
    <m:DeleteItemResponse>
      <m:ResponseMessages>
        <m:DeleteItemResponseMessage ResponseClass="Success">
          <m:ResponseCode>NoError</m:ResponseCode>
        </m:DeleteItemResponseMessage>
      </m:ResponseMessages>
    </m:DeleteItemResponse>
  </s:Body>
</s:Envelope>"#;
        let _m = server
            .mock("POST", "/")
            .match_body(mockito::Matcher::AllOf(vec![
                mockito::Matcher::Regex("DeleteType".into()),
                mockito::Matcher::Regex("SendToAllAndSaveCopy".into()),
            ]))
            .with_status(200)
            .with_body(body)
            .create_async()
            .await;
        add_event_exdate(&client_for(&server), "O:OCC-ID|OCK", true)
            .await
            .unwrap();
    }

    /// A `GetItemResponse` for one occurrence with the given `Start`.
    fn occurrence_get_response(start_iso: &str) -> String {
        format!(
            r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body><m:GetItemResponse><m:ResponseMessages>
    <m:GetItemResponseMessage ResponseClass="Success">
      <m:ResponseCode>NoError</m:ResponseCode>
      <m:Items><t:CalendarItem>
        <t:ItemId Id="OCC" ChangeKey="OCK"/>
        <t:Start>{start_iso}</t:Start>
        <t:End>{start_iso}</t:End>
        <t:CalendarItemType>Occurrence</t:CalendarItemType>
      </t:CalendarItem></m:Items>
    </m:GetItemResponseMessage>
  </m:ResponseMessages></m:GetItemResponse></s:Body>
</s:Envelope>"#
        )
    }

    /// A `GetItemResponse` for the recurring MASTER "MASTER|CK": a weekly-Monday
    /// series (no end) anchored 2026-07-06 → nominal occurrences 07-06 (idx 1),
    /// 07-13 (2), 07-20 (3), 07-27 (4), …
    fn master_weekly_response() -> String {
        r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body><m:GetItemResponse><m:ResponseMessages>
    <m:GetItemResponseMessage ResponseClass="Success">
      <m:ResponseCode>NoError</m:ResponseCode>
      <m:Items><t:CalendarItem>
        <t:ItemId Id="MASTER" ChangeKey="CK"/>
        <t:Subject>Weekly</t:Subject>
        <t:Start>2026-07-06T09:00:00Z</t:Start>
        <t:End>2026-07-06T09:30:00Z</t:End>
        <t:IsRecurring>true</t:IsRecurring>
        <t:CalendarItemType>RecurringMaster</t:CalendarItemType>
        <t:Recurrence>
          <t:WeeklyRecurrence>
            <t:Interval>1</t:Interval>
            <t:DaysOfWeek>Monday</t:DaysOfWeek>
          </t:WeeklyRecurrence>
          <t:NoEndRecurrence><t:StartDate>2026-07-06</t:StartDate></t:NoEndRecurrence>
        </t:Recurrence>
      </t:CalendarItem></m:Items>
    </m:GetItemResponseMessage>
  </m:ResponseMessages></m:GetItemResponse></s:Body>
</s:Envelope>"#
            .to_string()
    }

    /// Register the master-recurrence GetItem mock (matches the plain
    /// `ItemId Id="MASTER"` request, distinct from the `OccurrenceItemId` probes).
    async fn mock_master(server: &mut Server) -> mockito::Mock {
        server
            .mock("POST", "/")
            .match_body(mockito::Matcher::AllOf(vec![
                mockito::Matcher::Regex("m:GetItem".into()),
                mockito::Matcher::Regex(r#"ItemId Id="MASTER""#.into()),
            ]))
            .with_status(200)
            .with_body(master_weekly_response())
            .create_async()
            .await
    }

    /// A `GetItemResponse` for one occurrence with its own item id.
    fn occurrence_with_id(id: &str, start_iso: &str) -> String {
        occurrence_get_response(start_iso).replace(r#"Id="OCC""#, &format!(r#"Id="{id}""#))
    }

    /// One occurrence declined is that occurrence's own item: the response
    /// object references it, never the master (Toni, 2026-11-30: the master
    /// declined the whole series). An occurrence the server does not confirm
    /// is not answered at all.
    #[tokio::test]
    async fn an_answer_to_one_occurrence_references_its_own_item() {
        let mut server = Server::new_async().await;
        let _master = mock_master(&mut server).await;
        let mut get_mocks = Vec::new();
        for (idx, iso) in [
            (2, "2026-07-13T09:00:00Z"),
            (3, "2026-07-20T09:00:00Z"),
            (4, "2026-07-27T09:00:00Z"),
        ] {
            get_mocks.push(
                server
                    .mock("POST", "/")
                    .match_body(mockito::Matcher::AllOf(vec![
                        mockito::Matcher::Regex("m:GetItem".into()),
                        mockito::Matcher::Regex(format!(r#"InstanceIndex="{idx}""#)),
                    ]))
                    .with_status(200)
                    .with_body(occurrence_with_id(&format!("OCC-{idx}"), iso))
                    .create_async()
                    .await,
            );
        }
        let decline = server
            .mock("POST", "/")
            .match_body(mockito::Matcher::AllOf(vec![
                mockito::Matcher::Regex("<t:DeclineItem>".into()),
                mockito::Matcher::Regex(
                    r#"<t:ReferenceItemId Id="OCC-3" ChangeKey="OCK"/>"#.into(),
                ),
                mockito::Matcher::Regex("SendAndSaveCopy".into()),
            ]))
            .with_status(200)
            .with_body(
                r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages">
  <s:Body><m:CreateItemResponse><m:ResponseMessages>
    <m:CreateItemResponseMessage ResponseClass="Success">
      <m:ResponseCode>NoError</m:ResponseCode>
    </m:CreateItemResponseMessage>
  </m:ResponseMessages></m:CreateItemResponse></s:Body>
</s:Envelope>"#,
            )
            .expect(1)
            .create_async()
            .await;
        let master_answered = server
            .mock("POST", "/")
            .match_body(mockito::Matcher::Regex(
                r#"ReferenceItemId Id="MASTER""#.into(),
            ))
            .expect(0)
            .create_async()
            .await;

        let target = "2026-07-20T09:00:00Z".parse().unwrap();
        respond_to_occurrence(
            &client_for(&server),
            "MASTER",
            Some("CK"),
            target,
            AttendeeStatus::Declined,
            true,
        )
        .await
        .expect("the occurrence is answered");
        decline.assert_async().await;
        master_answered.assert_async().await;

        // A slot no occurrence stands in: nothing is answered.
        let nowhere = "2026-07-21T21:00:00Z".parse().unwrap();
        let err = respond_to_occurrence(
            &client_for(&server),
            "MASTER",
            Some("CK"),
            nowhere,
            AttendeeStatus::Declined,
            true,
        )
        .await
        .unwrap_err();
        assert!(err.to_string().contains("not answering"), "{err}");
        decline.assert_async().await;
        master_answered.assert_async().await;
    }

    #[tokio::test]
    async fn delete_series_occurrence_targets_the_matching_index() {
        // Weekly Monday series; target the 3rd occurrence (2026-07-20). The
        // InstanceIndex is computed from the master's rule (nominal position 3),
        // then verified against the server, and the DeleteItem must hit
        // OccurrenceItemId InstanceIndex=3 — NOT the master, NOT a neighbour.
        let mut server = Server::new_async().await;
        let _master = mock_master(&mut server).await;
        let dates = [
            (2, "2026-07-13T09:00:00Z"),
            (3, "2026-07-20T09:00:00Z"),
            (4, "2026-07-27T09:00:00Z"),
        ];
        let mut get_mocks = Vec::new();
        for (idx, iso) in dates {
            get_mocks.push(
                server
                    .mock("POST", "/")
                    .match_body(mockito::Matcher::AllOf(vec![
                        mockito::Matcher::Regex("m:GetItem".into()),
                        mockito::Matcher::Regex(format!(r#"InstanceIndex="{idx}""#)),
                    ]))
                    .with_status(200)
                    .with_body(occurrence_get_response(iso))
                    .create_async()
                    .await,
            );
        }
        // The delete must hit index 3 with SendToNone (silent skip).
        let del = server
            .mock("POST", "/")
            .match_body(mockito::Matcher::AllOf(vec![
                mockito::Matcher::Regex("DeleteType".into()),
                mockito::Matcher::Regex(r#"InstanceIndex="3""#.into()),
                mockito::Matcher::Regex("SendToNone".into()),
            ]))
            .with_status(200)
            .with_body(
                r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages">
  <s:Body><m:DeleteItemResponse><m:ResponseMessages>
    <m:DeleteItemResponseMessage ResponseClass="Success">
      <m:ResponseCode>NoError</m:ResponseCode>
    </m:DeleteItemResponseMessage>
  </m:ResponseMessages></m:DeleteItemResponse></s:Body>
</s:Envelope>"#,
            )
            .expect(1)
            .create_async()
            .await;

        let target = "2026-07-20T09:00:00Z".parse().unwrap();
        delete_series_occurrence(&client_for(&server), "MASTER", Some("CK"), target, false)
            .await
            .unwrap();
        del.assert_async().await;
    }

    /// The occurrences 2 to 4 of the weekly series, the third as `third` answers.
    async fn mock_occurrences(server: &mut Server, third: String) -> Vec<mockito::Mock> {
        let mut mocks = Vec::new();
        for (index, answer) in [
            (2, occurrence_get_response("2026-07-13T09:00:00Z")),
            (3, third),
            (4, occurrence_get_response("2026-07-27T09:00:00Z")),
        ] {
            let mock = server
                .mock("POST", "/")
                .match_body(mockito::Matcher::AllOf(vec![
                    mockito::Matcher::Regex("m:GetItem".into()),
                    mockito::Matcher::Regex(format!(r#"InstanceIndex="{index}""#)),
                ]))
                .with_status(200)
                .with_body(answer);
            mocks.push(mock.create_async().await);
        }
        mocks
    }

    /// [`mock_master`] of a series from which the occurrence at `slot` was deleted.
    async fn mock_master_without(server: &mut Server, slot: &str) -> mockito::Mock {
        let deleted = format!(
            "</t:Recurrence><t:DeletedOccurrences><t:DeletedOccurrence><t:Start>{slot}</t:Start>\
             </t:DeletedOccurrence></t:DeletedOccurrences>"
        );
        let master = master_weekly_response().replace("</t:Recurrence>", &deleted);
        server
            .mock("POST", "/")
            .match_body(mockito::Matcher::AllOf(vec![
                mockito::Matcher::Regex("m:GetItem".into()),
                mockito::Matcher::Regex(r#"ItemId Id="MASTER""#.into()),
            ]))
            .with_status(200)
            .with_body(master)
            .create_async()
            .await
    }

    /// The computed index may be another occurrence's, one that was deleted: that says
    /// nothing of the one to delete, which may stand.
    #[tokio::test]
    async fn a_deleted_neighbour_is_not_the_occurrence() {
        let mut server = Server::new_async().await;
        let _master = mock_master_without(&mut server, "2026-07-22T09:00:00Z").await;
        let _occurrences = mock_occurrences(&mut server, read_fault(DELETED_OCCURRENCE)).await;
        let target = "2026-07-20T09:00:00Z".parse().unwrap();
        let client = client_for(&server);
        let err = delete_series_occurrence(&client, "MASTER", Some("CK"), target, false).await;
        assert!(matches!(err, Err(EwsError::Protocol(_))), "{err:?}");
    }

    /// The series names the occurrence among those that were deleted: it is gone, which
    /// whoever wanted to delete it takes for done, whatever stands at the computed index.
    /// Its neighbours stay.
    #[tokio::test]
    async fn an_occurrence_deleted_before_is_gone() {
        let mut server = Server::new_async().await;
        let _master = mock_master_without(&mut server, "2026-07-20T09:00:00Z").await;
        let other = occurrence_get_response("2026-07-22T09:00:00Z");
        let _occurrences = mock_occurrences(&mut server, other).await;
        let deletes = server
            .mock("POST", "/")
            .match_body(mockito::Matcher::Regex("DeleteType".into()))
            .expect(0)
            .create_async()
            .await;

        let (client, slot) = (client_for(&server), "2026-07-20T09:00:00Z");
        let target = slot.parse().unwrap();
        let err = delete_series_occurrence(&client, "MASTER", Some("CK"), target, false).await;
        let core = crate::to_core_error_for_tests(err.unwrap_err());
        assert!(matches!(core, cal_core::Error::NotFound(_)), "{core:?}");
        // The same for one that was changed on its own before, by the id of its row.
        let id = crate::mapping::encode_override_event_id("M:MASTER|CK", target);
        let err = delete_event(&client, &id, None, false).await;
        let core = crate::to_core_error_for_tests(err.unwrap_err());
        assert!(matches!(core, cal_core::Error::NotFound(_)), "{core:?}");
        deletes.assert_async().await;
    }

    /// The row of a changed occurrence that is as its series has it again: the occurrence
    /// is deleted, by its slot, and never its series.
    #[tokio::test]
    async fn an_occurrence_that_is_no_exception_is_deleted_by_its_slot() {
        let mut server = Server::new_async().await;
        let _master = mock_master(&mut server).await;
        let third = occurrence_get_response("2026-07-20T09:00:00Z");
        let _occurrences = mock_occurrences(&mut server, third).await;
        let deletes = server
            .mock("POST", "/")
            .match_body(mockito::Matcher::AllOf(vec![
                mockito::Matcher::Regex("DeleteType".into()),
                mockito::Matcher::Regex(r#"InstanceIndex="3""#.into()),
            ]))
            .with_status(200)
            .with_body(
                r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages">
  <s:Body><m:DeleteItemResponse><m:ResponseMessages>
    <m:DeleteItemResponseMessage ResponseClass="Success">
      <m:ResponseCode>NoError</m:ResponseCode>
    </m:DeleteItemResponseMessage>
  </m:ResponseMessages></m:DeleteItemResponse></s:Body>
</s:Envelope>"#,
            )
            .expect(1)
            .create_async()
            .await;

        let slot = "2026-07-20T09:00:00Z".parse().unwrap();
        let id = crate::mapping::encode_override_event_id("M:MASTER|CK", slot);
        delete_event(&client_for(&server), &id, None, false)
            .await
            .unwrap();
        deletes.assert_async().await;
    }

    /// Probes a busy server answered say nothing about the occurrence: the
    /// delete says the provider is busy, never "could not confirm" (270).
    #[tokio::test]
    async fn busy_probes_make_the_occurrence_delete_busy() {
        let mut server = Server::new_async().await;
        let _master = mock_master(&mut server).await;
        let _probes = server
            .mock("POST", "/")
            .match_body(mockito::Matcher::AllOf(vec![
                mockito::Matcher::Regex("m:GetItem".into()),
                mockito::Matcher::Regex("InstanceIndex=".into()),
            ]))
            .with_status(200)
            .with_body(read_fault("ErrorServerBusy"))
            .create_async()
            .await;
        let target = "2026-07-20T09:00:00Z".parse().unwrap();
        let err =
            delete_series_occurrence(&client_for(&server), "MASTER", Some("CK"), target, false)
                .await
                .unwrap_err();
        assert!(crate::busy_detail(&err).is_some(), "{err:?}");
    }

    /// An availability answer a busy server gave is no answer about anyone:
    /// busy, never every attendee free (270).
    #[tokio::test]
    async fn a_busy_availability_answer_is_busy() {
        let mut server = Server::new_async().await;
        let body = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages">
  <s:Body><m:GetUserAvailabilityResponse><m:FreeBusyResponseArray>
    <m:FreeBusyResponse>
      <m:ResponseMessage ResponseClass="Error">
        <m:MessageText>busy</m:MessageText>
        <m:ResponseCode>ErrorServerBusy</m:ResponseCode>
      </m:ResponseMessage>
    </m:FreeBusyResponse>
  </m:FreeBusyResponseArray></m:GetUserAvailabilityResponse></s:Body>
</s:Envelope>"#;
        let _m = server
            .mock("POST", "/")
            .with_status(200)
            .with_body(body)
            .create_async()
            .await;
        let range = DateRange::new(
            "2026-06-01T00:00:00Z".parse().unwrap(),
            "2026-06-02T00:00:00Z".parse().unwrap(),
        );
        let err = query_free_busy(&client_for(&server), &["bob@example.com"], range)
            .await
            .unwrap_err();
        assert!(crate::busy_detail(&err).is_some(), "{err:?}");
    }

    #[tokio::test]
    async fn delete_series_occurrence_aborts_when_no_occurrence_lines_up() {
        // Target 2026-07-21 — a date with NO occurrence (the series is Mondays).
        // The nearest occurrence (07-20) is >6h away, so we must ERROR rather than
        // delete it. No DeleteItem mock: a stray delete would 501 and fail.
        let mut server = Server::new_async().await;
        let _master = mock_master(&mut server).await;
        for (idx, iso) in [(2, "2026-07-13T09:00:00Z"), (4, "2026-07-27T09:00:00Z")] {
            let _m = server
                .mock("POST", "/")
                .match_body(mockito::Matcher::AllOf(vec![
                    mockito::Matcher::Regex("m:GetItem".into()),
                    mockito::Matcher::Regex(format!(r#"InstanceIndex="{idx}""#)),
                ]))
                .with_status(200)
                .with_body(occurrence_get_response(iso))
                .create_async()
                .await;
        }
        // index 3 lookups return the 07-20 occurrence, but the target is 07-21
        // (no occurrence there) — nearest (07-20) is >6h away → abort.
        let _m3 = server
            .mock("POST", "/")
            .match_body(mockito::Matcher::AllOf(vec![
                mockito::Matcher::Regex("m:GetItem".into()),
                mockito::Matcher::Regex(r#"InstanceIndex="3""#.into()),
            ]))
            .with_status(200)
            .with_body(occurrence_get_response("2026-07-20T09:00:00Z"))
            .create_async()
            .await;

        let target = "2026-07-21T09:00:00Z".parse().unwrap();
        let err =
            delete_series_occurrence(&client_for(&server), "MASTER", Some("CK"), target, false)
                .await
                .unwrap_err();
        assert!(matches!(err, EwsError::Protocol(_)));
    }

    /// Decisions 216, 217: an all-day series' slots are the mailbox's midnights
    /// on the server (here Honolulu's, 10:00 UTC) and the device's local
    /// midnights in Aperio — an expanded occurrence, or an override id. The
    /// server's slot is read in the series' zone, so a device far from the
    /// mailbox's zone still deletes the day it names, and only that one.
    #[tokio::test]
    async fn an_all_day_day_is_found_far_from_the_mailboxs_zone() {
        let mut server = Server::new_async().await;
        let _master = server
            .mock("POST", "/")
            .match_body(mockito::Matcher::AllOf(vec![
                mockito::Matcher::Regex("m:GetItem".into()),
                mockito::Matcher::Regex(r#"ItemId Id="MASTER""#.into()),
            ]))
            .with_status(200)
            .with_body(
                r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body><m:GetItemResponse><m:ResponseMessages>
    <m:GetItemResponseMessage ResponseClass="Success">
      <m:ResponseCode>NoError</m:ResponseCode>
      <m:Items><t:CalendarItem>
        <t:ItemId Id="MASTER" ChangeKey="CK"/>
        <t:Subject>Weekly all-day</t:Subject>
        <t:Start>2026-07-06T10:00:00Z</t:Start>
        <t:End>2026-07-07T10:00:00Z</t:End>
        <t:IsAllDayEvent>true</t:IsAllDayEvent>
        <t:StartTimeZone Id="Hawaiian Standard Time"/>
        <t:EndTimeZone Id="Hawaiian Standard Time"/>
        <t:IsRecurring>true</t:IsRecurring>
        <t:CalendarItemType>RecurringMaster</t:CalendarItemType>
        <t:Recurrence>
          <t:WeeklyRecurrence>
            <t:Interval>1</t:Interval>
            <t:DaysOfWeek>Monday</t:DaysOfWeek>
          </t:WeeklyRecurrence>
          <t:NoEndRecurrence><t:StartDate>2026-07-06</t:StartDate></t:NoEndRecurrence>
        </t:Recurrence>
      </t:CalendarItem></m:Items>
    </m:GetItemResponseMessage>
  </m:ResponseMessages></m:GetItemResponse></s:Body>
</s:Envelope>"#,
            )
            .create_async()
            .await;
        let mut probes = Vec::new();
        for (idx, iso) in [
            (1, "2026-07-06T10:00:00Z"),
            (2, "2026-07-13T10:00:00Z"),
            (3, "2026-07-20T10:00:00Z"),
            (4, "2026-07-27T10:00:00Z"),
        ] {
            probes.push(
                server
                    .mock("POST", "/")
                    .match_body(mockito::Matcher::AllOf(vec![
                        mockito::Matcher::Regex("m:GetItem".into()),
                        mockito::Matcher::Regex(format!(r#"InstanceIndex="{idx}""#)),
                    ]))
                    .with_status(200)
                    .with_body(occurrence_get_response(iso))
                    .create_async()
                    .await,
            );
        }
        let del = server
            .mock("POST", "/")
            .match_body(mockito::Matcher::AllOf(vec![
                mockito::Matcher::Regex("DeleteType".into()),
                mockito::Matcher::Regex(r#"InstanceIndex="3""#.into()),
            ]))
            .with_status(200)
            .with_body(
                r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages">
  <s:Body><m:DeleteItemResponse><m:ResponseMessages>
    <m:DeleteItemResponseMessage ResponseClass="Success">
      <m:ResponseCode>NoError</m:ResponseCode>
    </m:DeleteItemResponseMessage>
  </m:ResponseMessages></m:DeleteItemResponse></s:Body>
</s:Envelope>"#,
            )
            .expect(1)
            .create_async()
            .await;

        // The day as this device names it: its local midnight of July 20.
        let day = crate::mapping::all_day_anchor(
            "2026-07-20T10:00:00Z".parse().unwrap(),
            Some(&crate::mapping::DayZone::Tz(crate::test_zone(
                "Pacific/Honolulu",
            ))),
        );
        delete_series_occurrence(&client_for(&server), "MASTER", Some("CK"), day, false)
            .await
            .unwrap();
        del.assert_async().await;
    }

    /// Decision 217: a daily all-day series in an Auckland mailbox, begun in
    /// New Zealand's winter (+12) and deleted from in its summer (+13). Its
    /// January slots are 11:00 UTC the day before. The 12-hour sample read
    /// each as the day before, so the NEXT day's slot named the target and was
    /// deleted. Read in the series' own zone, the day it names is exact.
    #[tokio::test]
    async fn an_all_day_day_in_auckland_s_summer_is_the_day_itself() {
        use chrono::TimeZone;
        let auckland = crate::test_zone("Pacific/Auckland");
        let midnight = |index: i64| -> DateTime<Utc> {
            let day = chrono::NaiveDate::from_ymd_opt(2026, 6, 1).unwrap()
                + chrono::Duration::days(index - 1);
            auckland
                .from_local_datetime(&day.and_hms_opt(0, 0, 0).unwrap())
                .single()
                .unwrap()
                .with_timezone(&Utc)
        };
        let mut server = Server::new_async().await;
        let _master = server
            .mock("POST", "/")
            .match_body(mockito::Matcher::AllOf(vec![
                mockito::Matcher::Regex("m:GetItem".into()),
                mockito::Matcher::Regex(r#"ItemId Id="MASTER""#.into()),
            ]))
            .with_status(200)
            .with_body(
                r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body><m:GetItemResponse><m:ResponseMessages>
    <m:GetItemResponseMessage ResponseClass="Success">
      <m:ResponseCode>NoError</m:ResponseCode>
      <m:Items><t:CalendarItem>
        <t:ItemId Id="MASTER" ChangeKey="CK"/>
        <t:Subject>Daily all-day</t:Subject>
        <t:Start>2026-05-31T12:00:00Z</t:Start>
        <t:End>2026-06-01T12:00:00Z</t:End>
        <t:IsAllDayEvent>true</t:IsAllDayEvent>
        <t:IsRecurring>true</t:IsRecurring>
        <t:CalendarItemType>RecurringMaster</t:CalendarItemType>
        <t:Recurrence>
          <t:DailyRecurrence>
            <t:Interval>1</t:Interval>
          </t:DailyRecurrence>
          <t:NoEndRecurrence><t:StartDate>2026-06-01</t:StartDate></t:NoEndRecurrence>
        </t:Recurrence>
        <t:StartTimeZone Id="New Zealand Standard Time"/>
        <t:EndTimeZone Id="New Zealand Standard Time"/>
      </t:CalendarItem></m:Items>
    </m:GetItemResponseMessage>
  </m:ResponseMessages></m:GetItemResponse></s:Body>
</s:Envelope>"#,
            )
            .create_async()
            .await;
        let mut probes = Vec::new();
        for index in 225..=233 {
            let iso = midnight(index).to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
            probes.push(
                server
                    .mock("POST", "/")
                    .match_body(mockito::Matcher::AllOf(vec![
                        mockito::Matcher::Regex("m:GetItem".into()),
                        mockito::Matcher::Regex(format!(r#"InstanceIndex="{index}""#)),
                    ]))
                    .with_status(200)
                    .with_body(occurrence_get_response(&iso))
                    .create_async()
                    .await,
            );
        }
        // 15 January 2027 is the 229th day.
        let del = server
            .mock("POST", "/")
            .match_body(mockito::Matcher::AllOf(vec![
                mockito::Matcher::Regex("DeleteType".into()),
                mockito::Matcher::Regex(r#"InstanceIndex="229""#.into()),
            ]))
            .with_status(200)
            .with_body(
                r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages">
  <s:Body><m:DeleteItemResponse><m:ResponseMessages>
    <m:DeleteItemResponseMessage ResponseClass="Success">
      <m:ResponseCode>NoError</m:ResponseCode>
    </m:DeleteItemResponseMessage>
  </m:ResponseMessages></m:DeleteItemResponse></s:Body>
</s:Envelope>"#,
            )
            .expect(1)
            .create_async()
            .await;

        // The day as this device names it: its local midnight of 15 January.
        let day = crate::mapping::all_day_anchor(
            midnight(229),
            Some(&crate::mapping::DayZone::Tz(auckland)),
        );
        delete_series_occurrence(&client_for(&server), "MASTER", Some("CK"), day, false)
            .await
            .unwrap();
        del.assert_async().await;
    }

    /// An exception moved three days away from its slot is still the
    /// occurrence of that slot: it is matched by its `OriginalStart`, not by
    /// where it now starts. Matched by its Start it was never found, the delete
    /// aborted, and a move that had already created the new event left the
    /// exception behind as a duplicate.
    #[tokio::test]
    async fn delete_series_occurrence_finds_an_exception_moved_far_by_its_slot() {
        let mut server = Server::new_async().await;
        let _master = mock_master(&mut server).await;
        for (idx, iso) in [(2, "2026-07-13T09:00:00Z"), (4, "2026-07-27T09:00:00Z")] {
            let _m = server
                .mock("POST", "/")
                .match_body(mockito::Matcher::AllOf(vec![
                    mockito::Matcher::Regex("m:GetItem".into()),
                    mockito::Matcher::Regex(format!(r#"InstanceIndex="{idx}""#)),
                ]))
                .with_status(200)
                .with_body(occurrence_get_response(iso))
                .create_async()
                .await;
        }
        // Index 3 is the exception: its slot is 07-20 09:00, but it now starts
        // on 07-23 at 15:00. The probe only gets its OriginalStart when it asks
        // for it, so this mock answers only such a probe.
        let _m3 = server
            .mock("POST", "/")
            .match_body(mockito::Matcher::AllOf(vec![
                mockito::Matcher::Regex("m:GetItem".into()),
                mockito::Matcher::Regex(r#"InstanceIndex="3""#.into()),
                mockito::Matcher::Regex(r#"FieldURI="calendar:OriginalStart""#.into()),
            ]))
            .with_status(200)
            .with_body(
                r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body><m:GetItemResponse><m:ResponseMessages>
    <m:GetItemResponseMessage ResponseClass="Success">
      <m:ResponseCode>NoError</m:ResponseCode>
      <m:Items><t:CalendarItem>
        <t:ItemId Id="EXC" ChangeKey="ECK"/>
        <t:Start>2026-07-23T15:00:00Z</t:Start>
        <t:End>2026-07-23T16:00:00Z</t:End>
        <t:CalendarItemType>Exception</t:CalendarItemType>
        <t:OriginalStart>2026-07-20T09:00:00Z</t:OriginalStart>
      </t:CalendarItem></m:Items>
    </m:GetItemResponseMessage>
  </m:ResponseMessages></m:GetItemResponse></s:Body>
</s:Envelope>"#,
            )
            .create_async()
            .await;
        let del = server
            .mock("POST", "/")
            .match_body(mockito::Matcher::AllOf(vec![
                mockito::Matcher::Regex("DeleteType".into()),
                mockito::Matcher::Regex(r#"InstanceIndex="3""#.into()),
            ]))
            .with_status(200)
            .with_body(
                r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages">
  <s:Body><m:DeleteItemResponse><m:ResponseMessages>
    <m:DeleteItemResponseMessage ResponseClass="Success">
      <m:ResponseCode>NoError</m:ResponseCode>
    </m:DeleteItemResponseMessage>
  </m:ResponseMessages></m:DeleteItemResponse></s:Body>
</s:Envelope>"#,
            )
            .expect(1)
            .create_async()
            .await;

        let slot = "2026-07-20T09:00:00Z".parse().unwrap();
        delete_series_occurrence(&client_for(&server), "MASTER", Some("CK"), slot, false)
            .await
            .unwrap();
        del.assert_async().await;
    }

    #[tokio::test]
    async fn delete_event_on_occurrence_resolves_master_then_deletes_series() {
        let mut server = Server::new_async().await;
        let master_lookup_body = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body>
    <m:GetItemResponse>
      <m:ResponseMessages>
        <m:GetItemResponseMessage ResponseClass="Success">
          <m:ResponseCode>NoError</m:ResponseCode>
          <m:Items>
            <t:CalendarItem>
              <t:ItemId Id="MASTER-ID" ChangeKey="MCK"/>
            </t:CalendarItem>
          </m:Items>
        </m:GetItemResponseMessage>
      </m:ResponseMessages>
    </m:GetItemResponse>
  </s:Body>
</s:Envelope>"#;
        let delete_body = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages">
  <s:Body>
    <m:DeleteItemResponse>
      <m:ResponseMessages>
        <m:DeleteItemResponseMessage ResponseClass="Success">
          <m:ResponseCode>NoError</m:ResponseCode>
        </m:DeleteItemResponseMessage>
      </m:ResponseMessages>
    </m:DeleteItemResponse>
  </s:Body>
</s:Envelope>"#;
        let _m1 = server
            .mock("POST", "/")
            .match_body(mockito::Matcher::Regex("RecurringMasterItemId".into()))
            .with_status(200)
            .with_body(master_lookup_body)
            .create_async()
            .await;
        let _m2 = server
            .mock("POST", "/")
            // Body must mention MASTER-ID — proves we routed to the
            // master id returned by m1, not back to the occurrence.
            // MASTER-ID never appears in the GetItem request itself
            // (only the occurrence id does), so the discriminator is
            // unambiguous.
            .match_body(mockito::Matcher::Regex("MASTER-ID".into()))
            .with_status(200)
            .with_body(delete_body)
            .create_async()
            .await;
        delete_event(&client_for(&server), "O:OCC-ID|OCK", Some("OCK"), false)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn rename_calendar_round_trips_against_server() {
        let mut server = Server::new_async().await;
        // The stable calendar id carries no ChangeKey, so rename first
        // does a FindFolder to harvest a fresh one, then UpdateFolder.
        let find_body = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body>
    <m:FindFolderResponse>
      <m:ResponseMessages>
        <m:FindFolderResponseMessage ResponseClass="Success">
          <m:ResponseCode>NoError</m:ResponseCode>
          <m:RootFolder>
            <t:Folders>
              <t:CalendarFolder>
                <t:FolderId Id="FOLDER-ID" ChangeKey="FCK-V1"/>
                <t:DisplayName>Calendar</t:DisplayName>
              </t:CalendarFolder>
            </t:Folders>
          </m:RootFolder>
        </m:FindFolderResponseMessage>
      </m:ResponseMessages>
    </m:FindFolderResponse>
  </s:Body>
</s:Envelope>"#;
        let _find = server
            .mock("POST", "/")
            .match_body(mockito::Matcher::Regex("FindFolder".to_string()))
            .with_status(200)
            .with_body(find_body)
            .create_async()
            .await;
        let body = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body>
    <m:UpdateFolderResponse>
      <m:ResponseMessages>
        <m:UpdateFolderResponseMessage ResponseClass="Success">
          <m:ResponseCode>NoError</m:ResponseCode>
          <m:Folders>
            <t:CalendarFolder>
              <t:FolderId Id="FOLDER-ID" ChangeKey="FCK-V2"/>
            </t:CalendarFolder>
          </m:Folders>
        </m:UpdateFolderResponseMessage>
      </m:ResponseMessages>
    </m:UpdateFolderResponse>
  </s:Body>
</s:Envelope>"#;
        let _m = server
            .mock("POST", "/")
            .match_body(mockito::Matcher::Regex("DisplayName".to_string()))
            .with_status(200)
            .with_body(body)
            .create_async()
            .await;
        // Pass the new stable id form (folder EntryID only).
        rename_calendar(&client_for(&server), "FOLDER-ID", "Renamed")
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn query_free_busy_sends_mailboxes_and_parses_busy_blocks() {
        let mut server = Server::new_async().await;
        let body = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body>
    <m:GetUserAvailabilityResponse>
      <m:FreeBusyResponseArray>
        <m:FreeBusyResponse>
          <m:ResponseMessage ResponseClass="Success">
            <m:ResponseCode>NoError</m:ResponseCode>
          </m:ResponseMessage>
          <m:FreeBusyView>
            <t:FreeBusyViewType>Detailed</t:FreeBusyViewType>
            <t:CalendarEventArray>
              <t:CalendarEvent>
                <t:StartTime>2026-06-01T09:00:00</t:StartTime>
                <t:EndTime>2026-06-01T10:00:00</t:EndTime>
                <t:BusyType>Busy</t:BusyType>
              </t:CalendarEvent>
            </t:CalendarEventArray>
          </m:FreeBusyView>
        </m:FreeBusyResponse>
      </m:FreeBusyResponseArray>
    </m:GetUserAvailabilityResponse>
  </s:Body>
</s:Envelope>"#;
        let _m = server
            .mock("POST", "/")
            // Assert the request shape: a GetUserAvailability envelope
            // carrying the requested mailbox address.
            .match_body(mockito::Matcher::AllOf(vec![
                mockito::Matcher::Regex("GetUserAvailabilityRequest".to_string()),
                mockito::Matcher::Regex("bob@example.com".to_string()),
            ]))
            .with_status(200)
            .with_header("content-type", "text/xml; charset=utf-8")
            .with_body(body)
            .create_async()
            .await;
        let range = DateRange::new(
            "2026-06-01T00:00:00Z".parse().unwrap(),
            "2026-06-02T00:00:00Z".parse().unwrap(),
        );
        let fb = query_free_busy(&client_for(&server), &["bob@example.com"], range)
            .await
            .unwrap();
        assert_eq!(fb.len(), 1);
        assert_eq!(fb[0].email, "bob@example.com");
        assert_eq!(fb[0].slots.len(), 1);
        assert_eq!(
            fb[0].slots[0].start,
            "2026-06-01T09:00:00Z".parse::<DateTime<Utc>>().unwrap()
        );
    }

    #[tokio::test]
    async fn query_free_busy_empty_emails_short_circuits() {
        // No mailboxes → no round-trip, empty result. The mock with
        // expect(0) asserts we never hit the wire.
        let mut server = Server::new_async().await;
        let m = server
            .mock("POST", "/")
            .with_status(200)
            .with_body("unused")
            .expect(0)
            .create_async()
            .await;
        let range = DateRange::new(
            "2026-06-01T00:00:00Z".parse().unwrap(),
            "2026-06-02T00:00:00Z".parse().unwrap(),
        );
        let fb = query_free_busy(&client_for(&server), &[], range)
            .await
            .unwrap();
        assert!(fb.is_empty());
        m.assert_async().await;
    }
}
