//! Shared stale-while-revalidate helpers for external-adapter reads
//! (CACHE-1/2). The snapshot cache is served instantly; a deduplicated
//! background refresh repopulates it and notifies the host via
//! [`CacheObserver::cache_updated`].

use std::future::Future;
use std::sync::Arc;

use chrono::{DateTime, Datelike, Duration, TimeZone, Timelike, Utc};

use cal_core::account_gate::{held_answer, GateEntry, GateScope};
use cal_core::{CalendarFeature, ChangeSet, ContactsFeature, DateRange, Section, TasksFeature};

use super::{
    tell_refreshed, unbounded_window, Attempt, CacheObserver, CacheStore, CacheUpdatedPayload,
    Delta, RefreshCoordinator, SyncScope, SyncState,
};
use crate::account_traffic::{for_a_view, for_something_waited_for};
use crate::db::DbResult;

/// Freshness window before a cached snapshot triggers a background
/// refresh. Short enough to keep an open session current, long enough to
/// spare the network on rapid reads and to break the refresh →
/// `cache-updated` → invalidate → re-read feedback loop.
pub const SWR_TTL_SECS: i64 = 60;

/// True when a cached snapshot exists at all (a refresh has completed at
/// least once for this scope/container).
pub fn has_snapshot(state: &Option<SyncState>) -> bool {
    state.as_ref().and_then(|s| s.last_refreshed_at).is_some()
}

/// True when the snapshot is missing or older than `ttl_secs`.
pub fn is_stale(state: &Option<SyncState>, ttl_secs: i64) -> bool {
    match state.as_ref().and_then(|s| s.last_refreshed_at) {
        Some(t) => Utc::now().signed_duration_since(t) > chrono::Duration::seconds(ttl_secs),
        None => true,
    }
}

/// Cooldown (seconds) suppressing a coverage-miss event self-warm for a
/// calendar refreshed this recently — see [`event_self_warm`].
const COVERAGE_REFRESH_COOLDOWN_SECS: i64 = 5;

/// Whether a cached event read ([`crate::reads::ReadHost::events`], the one
/// both hosts use) should kick a background self-warm.
///
/// Refresh when the snapshot is STALE, or when its window doesn't COVER the
/// requested `range` — EXCEPT skip the coverage-miss case for a calendar
/// refreshed within `COVERAGE_REFRESH_COOLDOWN_SECS`. On a COLD cache every
/// read is a coverage miss, and a refresh's `cache-updated` makes the host
/// re-read all calendars; without the cooldown the still-cold calendars
/// re-spawn on every re-read — a sub-second feedback loop (the coverage branch
/// is intentionally NOT TTL-gated, so `SWR_TTL_SECS` never bounds it; a warm
/// cache simply has no uncovered calendars to fuel it, which is why the loop
/// only appears on a freshly-wiped cache). A just-refreshed calendar's window
/// was just written, so an immediate re-fetch can't change coverage; skip it
/// briefly. `stale` still refreshes on its own cadence, and a genuine range
/// navigation refreshes once the cooldown lapses.
pub fn event_self_warm(state: &Option<SyncState>, range: DateRange) -> Option<ReadRefresh> {
    let covers = matches!(
        state.as_ref().map(|s| (s.window_start, s.window_end)),
        Some((Some(ws), Some(we))) if ws <= range.start && we >= range.end
    );
    if covers {
        return is_stale(state, SWR_TTL_SECS).then_some(ReadRefresh::Stale);
    }
    let recently_refreshed = state
        .as_ref()
        .and_then(|s| s.last_refreshed_at)
        .is_some_and(|t| {
            Utc::now().signed_duration_since(t)
                < chrono::Duration::seconds(COVERAGE_REFRESH_COOLDOWN_SECS)
        });
    if !recently_refreshed {
        return Some(ReadRefresh::Uncovered(range));
    }
    is_stale(state, SWR_TTL_SECS).then_some(ReadRefresh::Stale)
}

/// Why a read refreshes its container in the background.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadRefresh {
    /// The snapshot is old. Paused while the provider is busy (decision
    /// 271): the snapshot is there to show.
    Stale,
    /// The snapshot does not reach this range — a week or month never
    /// loaded, or a container with no snapshot at all (its whole range).
    /// Asked once even while the provider is busy without naming a wait
    /// (Toni, 2026-10-23): otherwise the view shows empty days or an empty
    /// list with nothing to say why ([`CacheStore::ask_uncovered`]). While
    /// a wait it named holds, not at all (G1, Toni 2026-12-19).
    Uncovered(DateRange),
}

impl ReadRefresh {
    /// `read`, asked as it is waited for: what the view shows already has time, and
    /// for what it cannot show yet you wait.
    async fn ask<T>(self, read: impl Future<Output = T>) -> T {
        match self {
            Self::Stale => for_a_view(read).await,
            Self::Uncovered(_) => for_something_waited_for(read).await,
        }
    }
}

/// Why a read of a whole container refreshes it: an old snapshot, or none at
/// all — then it is asked once while the provider is busy, as a range never
/// loaded is (Toni, 2026-10-23).
fn container_refresh(
    cache: &CacheStore,
    account: &str,
    scope: SyncScope,
    container: &str,
) -> ReadRefresh {
    let state = cache
        .get_sync_state(account, scope, container)
        .ok()
        .flatten();
    if has_snapshot(&state) {
        ReadRefresh::Stale
    } else {
        ReadRefresh::Uncovered(super::unbounded_window())
    }
}

/// Spawn a deduplicated, fire-and-forget background refresh: `fetch`
/// pulls fresh data from the adapter, `write` persists it into the
/// snapshot cache, then the observer is notified — but ONLY when the
/// write reports that cached content actually changed, so no-op refreshes
/// don't trigger frontend reload waves. On a fetch failure the error is
/// recorded through `mark_failure` with `Attempt::Read` — a busy answer does
/// not count and pauses the container — and the stale snapshot is left in
/// place.
/// Deduplicated through the [`RefreshCoordinator`] so concurrent reads of
/// the same container don't stack refreshes.
pub fn spawn_refresh<T, Fut, Fetch, Write>(
    rt: &tokio::runtime::Handle,
    observer: Arc<dyn CacheObserver>,
    cache: Arc<CacheStore>,
    coord: Arc<RefreshCoordinator>,
    scope: SyncScope,
    account: String,
    container: String,
    fetch: Fetch,
    write: Write,
) where
    T: Send + 'static,
    Fut: Future<Output = cal_core::Result<Vec<T>>> + Send + 'static,
    Fetch: FnOnce() -> Fut + Send + 'static,
    Write: FnOnce(&CacheStore, &[T]) -> DbResult<bool> + Send + 'static,
{
    // Not while the OS withholds this family: the attempt would fail the same
    // way at once, on every read (bursts of dozens a second after a phone
    // move). The warm pass still asks, and a grant lifts this. Nor, for an
    // old snapshot, while the provider is busy for this container (decision
    // 271); a listing never loaded is asked once anyway.
    if cache.access_withheld(&account, scope) {
        return;
    }
    // Nor while a wait the provider named holds this family (G1): not for
    // an old snapshot, not for what was never loaded. It records nothing.
    if cache.held(&account, scope).is_some() {
        return;
    }
    let why = container_refresh(&cache, &account, scope, &container);
    let paused = match why {
        ReadRefresh::Stale => cache.busy_paused(&account, scope, &container),
        ReadRefresh::Uncovered(range) => !cache.ask_uncovered(&account, scope, &container, range),
    };
    if paused {
        return;
    }
    let key = format!("{}:{}:{}", scope.as_str(), account, container);
    // Claim against the CURRENT generation: a refresh already running for an
    // older one was started before the change and cannot answer for it.
    let generation = cache.refresh_generation(&account, scope, &container);
    if !coord.try_claim(&key, generation) {
        return; // an equally fresh refresh for this container is already in flight
    }
    rt.spawn(async move {
        match why.ask(fetch()).await {
            // Changed here meanwhile, or read from an adapter that is gone: the
            // next read asks again.
            Ok(_) if cache.refresh_generation(&account, scope, &container) != generation => {}
            Ok(items) => match write(&cache, &items) {
                Ok(true) => tell_refreshed(&*observer, &cache, scope, &account, &container),
                Ok(false) => {} // content identical — nothing for the UI to reload
                Err(err) => {
                    tracing::warn!(target: "aperio::cache", ?err, "background refresh: cache write failed")
                }
            },
            Err(err) => {
                // Logged when it is news, not on every identical retry.
                let news = cache
                    .mark_failure(&account, scope, &container, &err, Attempt::Read { generation })
                    .unwrap_or(true);
                if let (ReadRefresh::Uncovered(range), true) = (why, err.is_provider_busy()) {
                    cache.note_uncovered_busy(&account, scope, &container, generation, range);
                }
                if news {
                    tracing::warn!(
                        target: "aperio::cache",
                        scope = scope.as_str(),
                        account = %account,
                        container = %container,
                        ?err,
                        "background refresh failed",
                    );
                }
            }
        }
        coord.release(&key);
    });
}

/// [`spawn_read_refresh`] for a read of a whole container — tasks,
/// sections, contacts: an old snapshot ([`ReadRefresh::Stale`]), or none at
/// all, asked once while the provider is busy.
#[allow(clippy::too_many_arguments)]
pub fn spawn_item_refresh<F, Fut>(
    rt: &tokio::runtime::Handle,
    observer: Arc<dyn CacheObserver>,
    cache: Arc<CacheStore>,
    coord: Arc<RefreshCoordinator>,
    scope: SyncScope,
    account: String,
    container: String,
    refresh: F,
) where
    F: FnOnce() -> Fut + Send + 'static,
    Fut: Future<Output = cal_core::Result<bool>> + Send + 'static,
{
    let why = container_refresh(&cache, &account, scope, &container);
    spawn_read_refresh(
        rt, observer, cache, coord, scope, account, container, why, refresh,
    );
}

/// Spawn a deduplicated background refresh whose body already writes the
/// cache (the delta-aware `refresh_*` helpers below). Notifies the
/// observer only when the refresh reports changed content (no-op
/// refreshes stay UI-silent); on a genuine provider failure records it
/// through `mark_failure` with `Attempt::Read`, as [`spawn_refresh`] does.
pub fn spawn_read_refresh<F, Fut>(
    rt: &tokio::runtime::Handle,
    observer: Arc<dyn CacheObserver>,
    cache: Arc<CacheStore>,
    coord: Arc<RefreshCoordinator>,
    scope: SyncScope,
    account: String,
    container: String,
    why: ReadRefresh,
    refresh: F,
) where
    F: FnOnce() -> Fut + Send + 'static,
    Fut: Future<Output = cal_core::Result<bool>> + Send + 'static,
{
    // See spawn_refresh: not while the OS withholds this family, nor, for an
    // old snapshot, while the provider is busy for this container. What was
    // never loaded is asked once anyway (Toni, 2026-10-23).
    if cache.access_withheld(&account, scope) {
        return;
    }
    // Nor while a wait the provider named holds this family (G1).
    if cache.held(&account, scope).is_some() {
        return;
    }
    let paused = match why {
        ReadRefresh::Stale => cache.busy_paused(&account, scope, &container),
        ReadRefresh::Uncovered(range) => !cache.ask_uncovered(&account, scope, &container, range),
    };
    if paused {
        return;
    }
    let key = format!("{}:{}:{}", scope.as_str(), account, container);
    let generation = cache.refresh_generation(&account, scope, &container);
    if !coord.try_claim(&key, generation) {
        return;
    }
    rt.spawn(async move {
        match why.ask(refresh()).await {
            Ok(true) => {
                tell_refreshed(&*observer, &cache, scope, &account, &container);
                // A contacts change can also change the CALENDAR LISTING:
                // §10.3 birthday calendars are synthesised per contact list
                // that has a contact with a birthday, and for external
                // accounts `list_birthday_calendars` reads the CACHE only.
                // Without this signal the freshly-cached contacts never reach
                // the calendar list, so a birthday calendar only shows up an
                // app start later. Account-wide, hence no container id.
                if matches!(scope, SyncScope::Contacts) {
                    observer.cache_updated(&CacheUpdatedPayload {
                        scope: SyncScope::Calendars.as_str().to_string(),
                        account_id: account.clone(),
                        container_id: String::new(),
                    });
                }
            }
            Ok(false) => {} // content identical — nothing for the UI to reload
            Err(err) => {
                // Logged when it is news, not on every identical retry.
                let news = cache
                    .mark_failure(
                        &account,
                        scope,
                        &container,
                        &err,
                        Attempt::Read { generation },
                    )
                    .unwrap_or(true);
                if let (ReadRefresh::Uncovered(range), true) = (why, err.is_provider_busy()) {
                    cache.note_uncovered_busy(&account, scope, &container, generation, range);
                }
                if news {
                    tracing::warn!(
                        target: "aperio::cache",
                        scope = scope.as_str(),
                        account = %account,
                        container = %container,
                        ?err,
                        "background item refresh failed",
                    );
                }
            }
        }
        coord.release(&key);
    });
}

// ── Delta-or-full refresh (CACHE-4) ───────────────────────────────────
//
// The single refresh path for item containers: try the adapter's
// incremental `get_*_delta`, fall back to a full fetch when the adapter
// returns `Unsupported` (the all-default state today, so behaviour is
// unchanged). Cache-write errors are best-effort (logged via the `_`);
// only a genuine provider/network error propagates so the caller can
// serve a stale snapshot.

/// Refresh one external calendar's events into the snapshot cache.
///
/// Returns whether the cached content actually CHANGED (`false` for a
/// no-op delta, a byte-identical full re-fetch, or a write dropped by the
/// generation guard), so callers can skip the `cache-updated`
/// notification — the frontend must not reload on refreshes that changed
/// nothing.
pub async fn refresh_events(
    cache: &CacheStore,
    ext: &dyn CalendarFeature,
    account: &str,
    calendar: &str,
    range: DateRange,
) -> cal_core::Result<bool> {
    // Widen the requested view range to whole months before fetching. A
    // range-scoped adapter (Google/Graph) bakes `timeMin`/`timeMax` into its delta
    // token, so the token only ever covers what THIS fetch asked for. Fetching the
    // exact day/week on screen therefore makes every navigation a coverage miss
    // that re-fetches and clobbers the previous range (the day-to-day thrash).
    // Caching the surrounding month(s) instead makes the token AND the recorded
    // window span the whole block, so panning within it is served from the
    // snapshot and stays incrementally fresh. Folder-complete adapters (CalDAV/EWS)
    // return the whole collection regardless of the range, so widening is a
    // harmless no-op for them.
    let range = snap_to_month_window(range);
    let state = cache
        .get_sync_state(account, SyncScope::Events, calendar)
        .ok()
        .flatten();
    let token = state.as_ref().and_then(|s| s.sync_token.clone());
    // Folder-complete cache: once a delta-capable calendar has been
    // fully synced, its window is unbounded (set below) and every view
    // range is served straight from the snapshot. We only force a
    // token-less FULL sync when the cached window doesn't yet cover the
    // requested range — i.e. the very first sync, or migrating an older
    // range-scoped snapshot left over from before this change. In that
    // case the adapter re-emits the whole folder and we widen the window
    // to unbounded; an incremental delta against a partial window would
    // silently miss everything that didn't change since the cookie.
    let covered = matches!(
        state.as_ref().map(|s| (s.window_start, s.window_end)),
        Some((Some(ws), Some(we))) if ws <= range.start && we >= range.end
    );
    let effective_token = if covered { token.as_deref() } else { None };
    // A full resync ends in `replace_calendar_events`, which clobbers the
    // calendar's ENTIRE cached set and records only the fetched window.
    // Fetching just the view range would shrink a warm −3…+12-month cache
    // down to the month on screen (visible as the day's entries collapsing
    // and re-growing when the next wide warm pass restores them). The DELTA
    // call therefore always carries the wide window — computed ONCE, so the
    // recorded window below is exactly what was fetched:
    //   - token-less bootstrap: the full set is fetched (and, on
    //     range-scoped adapters, tokenised) over the wide window;
    //   - token present: range-scoped adapters ignore the range on the
    //     token path (Google forbids timeMin with syncToken; Graph's
    //     deltaLink carries its own window; sync-collection/EWS never look
    //     at it) — EXCEPT when the provider answers with an unexpected
    //     full resync (Google 410 re-sync, CalDAV ctag change re-list): the
    //     response then spans the range we sent, and because we sent the
    //     wide one it can be written directly. (An earlier revision sent
    //     the narrow view range and RE-FETCHED wide on that answer — which
    //     doubled every ctag-detected change on ctag-only CalDAV servers.)
    let fetch_range = full_resync_range(range, Utc::now());
    // Snapshot the generation before the fetch (see refresh_tasks): drop a stale
    // write if a local mutation invalidates this calendar mid-fetch.
    let gen = cache.refresh_generation(account, SyncScope::Events, calendar);
    // Decision 106: what this refresh can prove, taken before it reads.
    let proof_mark = cache.event_proof_mark(account, calendar);
    let delta = ext.get_events_delta(calendar, fetch_range, effective_token);
    match changes_since(ext.offers_changes(), delta).await {
        Ok(Some(cs)) => {
            if cache.refresh_generation(account, SyncScope::Events, calendar) != gen {
                return Ok(false);
            }
            if cs.full_resync || effective_token.is_none() {
                // Folder-complete adapters (EWS/CalDAV) return the WHOLE
                // collection, so the snapshot now covers any range —
                // record an unbounded window. Range-scoped adapters
                // (Google/Graph) only fetched `fetch_range`, so the window
                // must stay bounded to that range or we'd serve empty for
                // the months we never fetched.
                let window = if cs.complete {
                    unbounded_window()
                } else {
                    fetch_range
                };
                // Resources the adapter enumerated but could not FETCH
                // (`unfetched`, e.g. CalDAV multiget skips) are absent
                // from `changes` without having been deleted — carry
                // their previously cached rows into the replace so a
                // partially-failing bootstrap can only ever GROW the
                // snapshot toward the true set, instead of jittering the
                // visible count with each retry's different skip set.
                let mut changes = cs.changes;
                let fetched = changes.len();
                if !cs.unfetched.is_empty() {
                    // The cache is the ONLY place these rows still exist. An
                    // empty result here is indistinguishable from "nothing was
                    // cached", and the replace below would then delete them
                    // while `set_token` advanced the cursor past the deletion —
                    // they would never come back. So a read failure abandons
                    // the round instead: snapshot and token both stay as they
                    // were, and the next refresh retries from the same point.
                    let preserved =
                        match cache.read_events_by_native(account, calendar, &cs.unfetched) {
                            Ok(rows) => rows,
                            Err(err) => {
                                tracing::warn!(
                                    target: "aperio::cache",
                                    account = %account,
                                    calendar = %calendar,
                                    skipped = cs.unfetched.len(),
                                    ?err,
                                    "couldn't read the rows the adapter skipped; \
                                     leaving the cached snapshot and its token untouched",
                                );
                                return Ok(false);
                            }
                        };
                    let kept: Vec<_> = {
                        let fetched_ids: std::collections::HashSet<&str> =
                            changes.iter().map(|e| e.id.as_str()).collect();
                        preserved
                            .into_iter()
                            .filter(|e| !fetched_ids.contains(e.id.as_str()))
                            .collect()
                    };
                    changes.extend(kept);
                }
                let carried_unfetched = changes.len() > fetched;
                // Asked again under the writer lock: a save may have
                // invalidated the calendar while this waited for it.
                let changed = match cache
                    .replace_calendar_events_if_current(account, calendar, window, &changes, gen)
                {
                    Ok(Some(changed)) => changed,
                    Ok(None) => return Ok(false),
                    // Rows, window and freshness rolled back. So does the
                    // token, by not being written: a token ahead of its rows
                    // would let the next delta skip what this one failed to
                    // write — and prove rows that were never written.
                    Err(_) => return Ok(true),
                };
                // Decision 106: every row now is what this fetch read — unless
                // some were carried over unread.
                if !carried_unfetched {
                    cache.mark_events_refreshed(account, calendar, proof_mark);
                }
                let _ = cache.set_token(
                    account,
                    SyncScope::Events,
                    calendar,
                    cs.new_token.as_deref(),
                );
                Ok(changed)
            } else {
                // The token is written in the same transaction as the rows.
                match cache.apply_events_delta_if_current(
                    account,
                    calendar,
                    &Delta {
                        changes: cs.changes,
                        deletions: cs.deletions,
                        new_token: cs.new_token,
                    },
                    gen,
                ) {
                    Ok(Some(changed)) => {
                        // Decision 106: a delta is every change since a token
                        // that is only ever stored with the rows it covers,
                        // this app's own writes among them.
                        cache.mark_events_refreshed(account, calendar, proof_mark);
                        Ok(changed)
                    }
                    Ok(None) => Ok(false),
                    Err(_) => Ok(true),
                }
            }
        }
        Ok(None) => {
            // No delta support (device EventKit, iCal): EVERY refresh is a
            // full fetch, so fetching the wide window here would repeat a
            // 15-month expansion on each stale view read. Fetch only the
            // (month-snapped) view range and write it through the
            // RANGE-SCOPED replace, which touches just the overlapping rows
            // and unions the recorded window — no clobber of the warm
            // cache, no per-read wide fetch. The warm pass still passes the
            // wide window explicitly, which keeps the whole swath fresh
            // (and reconciles out-of-range deletions) on its own cadence.
            let events = ext.get_events(calendar, range).await?;
            if cache.refresh_generation(account, SyncScope::Events, calendar) != gen {
                return Ok(false);
            }
            Ok(cache
                .replace_calendar_events_in_range(account, calendar, range, &events)
                .unwrap_or(true))
        }
        Err(err) => Err(err),
    }
}

/// The window a FULL resync rebuilds: the warm pass's rolling window
/// (−[`refresh::WINDOW_PAST_DAYS`]…+[`refresh::WINDOW_FUTURE_DAYS`] around
/// `now`) united with the requested view range, so a navigation outside
/// the rolling window is still covered. A full resync replaces the
/// calendar's ENTIRE cached set and records only the fetched window — a
/// narrower fetch would shrink whatever wider window the warm pass had
/// built (visible as day counts collapsing until the next wide pass).
///
/// Endpoints are truncated to WHOLE SECONDS: the range crosses the mobile
/// FFI as RFC-3339 strings, and the iOS EventKit bridge's ISO-8601 parser
/// rejects fractional seconds — a `Utc::now()`-precision endpoint made
/// every device-calendar refresh throw "invalid event range".
fn full_resync_range(view: DateRange, now: DateTime<Utc>) -> DateRange {
    let now = now.with_nanosecond(0).unwrap_or(now);
    let wide_start = now - Duration::days(super::refresh::WINDOW_PAST_DAYS);
    let wide_end = now + Duration::days(super::refresh::WINDOW_FUTURE_DAYS);
    DateRange::new(
        truncate_subsec(view.start.min(wide_start)),
        truncate_subsec(view.end.max(wide_end)),
    )
}

/// Drop sub-second precision (see [`full_resync_range`]).
fn truncate_subsec(dt: DateTime<Utc>) -> DateTime<Utc> {
    dt.with_nanosecond(0).unwrap_or(dt)
}

/// Expand a view-sized range to whole-month UTC boundaries so a range-scoped
/// adapter caches (and tokenises) a block wide enough that day/week panning within
/// it stays a snapshot hit. A range already wider than ~13 months — a
/// folder-complete unbounded fetch, or an unusually large custom range — is left
/// untouched. Never shrinks the requested range.
fn snap_to_month_window(range: DateRange) -> DateRange {
    if range.end <= range.start || range.end - range.start > Duration::days(400) {
        return range;
    }
    let start = month_start(range.start);
    let end = month_ceil(range.end);
    if start <= range.start && end >= range.end {
        DateRange::new(start, end)
    } else {
        // Defensive: any pathological calendar arithmetic → keep the exact range.
        range
    }
}

/// First instant (UTC) of `dt`'s month.
fn month_start(dt: DateTime<Utc>) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(dt.year(), dt.month(), 1, 0, 0, 0)
        .single()
        .unwrap_or(dt)
}

/// Start of the month at or after `dt`: `dt` itself when it is already a month
/// start, else the first instant of the following month.
fn month_ceil(dt: DateTime<Utc>) -> DateTime<Utc> {
    let start = month_start(dt);
    if start == dt {
        return dt;
    }
    let (year, month) = if dt.month() == 12 {
        (dt.year() + 1, 1)
    } else {
        (dt.year(), dt.month() + 1)
    };
    Utc.with_ymd_and_hms(year, month, 1, 0, 0, 0)
        .single()
        .unwrap_or(dt)
}

/// What `delta` reads of a container since the last time; `None` where the adapter
/// has no such call, and the whole container is read. One that does not even
/// `offer` it is not asked: that would take a turn of its account for nothing
/// ([`crate::account_traffic`]).
async fn changes_since<T>(
    offered: bool,
    delta: impl Future<Output = cal_core::Result<ChangeSet<T>>>,
) -> cal_core::Result<Option<ChangeSet<T>>> {
    if !offered {
        return Ok(None);
    }
    match delta.await {
        Err(cal_core::Error::Unsupported(_)) => Ok(None),
        read => read.map(Some),
    }
}

/// Refresh one external task list into the snapshot cache. Returns whether
/// cached content changed (see [`refresh_events`]).
pub async fn refresh_tasks(
    cache: &CacheStore,
    ext: &dyn TasksFeature,
    account: &str,
    list: &str,
) -> cal_core::Result<bool> {
    let kept = reread_tasks(cache, ext, account, list).await?;
    Ok(kept.map_or(true, |changed| changed.unwrap_or(false)))
}

/// [`refresh_tasks`] for a caller that decides by the rows it brings: whether
/// they were kept, `Ok(Some(changed))`; `Ok(None)` where this app wrote the list
/// meanwhile and they were dropped, `Err` where they could not be stored.
pub(crate) async fn reread_tasks(
    cache: &CacheStore,
    ext: &dyn TasksFeature,
    account: &str,
    list: &str,
) -> cal_core::Result<DbResult<Option<bool>>> {
    // Snapshot the generation BEFORE the (slow) fetch. If a local mutation
    // invalidates this list while we fetch (e.g. a task completed in the
    // day-start review), the generation changes and we drop our now-stale write
    // so it can't clobber the invalidation with the pre-mutation snapshot. The
    // store compares it inside its transaction.
    let gen = cache.refresh_generation(account, SyncScope::Tasks, list);
    let token = cache
        .get_sync_state(account, SyncScope::Tasks, list)
        .ok()
        .flatten()
        .and_then(|s| s.sync_token);
    let delta = ext.get_tasks_delta(list, token.as_deref());
    match changes_since(ext.offers_changes(), delta).await {
        Ok(Some(cs)) if cs.full_resync || token.is_none() => {
            let kept = cache.replace_list_tasks_if_current(account, list, &cs.changes, gen);
            // Only with its rows: a token ahead of them would let the next delta
            // skip what this one failed to store.
            if matches!(kept, Ok(Some(_))) {
                let _ = cache.set_token(account, SyncScope::Tasks, list, cs.new_token.as_deref());
            }
            Ok(kept)
        }
        Ok(Some(cs)) => Ok(cache.apply_tasks_delta_if_current(
            account,
            list,
            &Delta {
                changes: cs.changes,
                deletions: cs.deletions,
                new_token: cs.new_token,
            },
            gen,
        )),
        Ok(None) => {
            let tasks = ext.get_tasks(list).await?;
            Ok(cache.replace_list_tasks_if_current(account, list, &tasks, gen))
        }
        Err(err) => Err(err),
    }
}

/// Refresh one external task list's SECTIONS into the snapshot cache.
///
/// Sections have no provider delta path (`TasksFeature::list_sections`
/// always returns the full set), so this is a straight full-fetch +
/// `replace_sections` — no token, no delta merge. The generation guard is
/// kept identical to `refresh_tasks`: snapshot the container's refresh
/// generation before the (slow) fetch and drop the write if a local
/// mutation invalidated the list mid-fetch, so we can't clobber the
/// invalidation with a pre-mutation snapshot.
pub async fn refresh_sections(
    cache: &CacheStore,
    ext: &dyn TasksFeature,
    account: &str,
    list: &str,
) -> cal_core::Result<bool> {
    let gen = cache.refresh_generation(account, SyncScope::Sections, list);
    let sections = sections_of(ext, list).await?;
    Ok(keep_sections(cache, account, list, gen, &sections))
}

/// The sections of `list` at the provider. An adapter without sections has none,
/// and is not asked: it would take a turn of its account for nothing.
async fn sections_of(ext: &dyn TasksFeature, list: &str) -> cal_core::Result<Vec<Section>> {
    match ext.offers_sections() {
        true => ext.list_sections(list).await,
        false => Ok(Vec::new()),
    }
}

/// Keep `sections`, read from the provider at refresh generation `gen`,
/// as the list's snapshot: dropped where a write of this app changed the
/// list since that read began (see [`refresh_sections`]), asked under the
/// writer lock ([`CacheStore::replace_sections_if_current`]). Whether the
/// snapshot changed; a write that fails counts as a change.
fn keep_sections(
    cache: &CacheStore,
    account: &str,
    list: &str,
    gen: u64,
    sections: &[Section],
) -> bool {
    match cache.replace_sections_if_current(account, list, sections, gen) {
        Ok(Some(changed)) => changed,
        Ok(None) => false,
        Err(_) => true,
    }
}

/// The sections of an external list for a host that reads them from the
/// provider (the desktop; the phone serves them from the cache and its
/// refresh waits for the gate). What the provider answers is kept in the
/// cache, as the warm pass keeps it, so a later wait serves the sections
/// this host last saw (review round 1 of #345). While a wait the provider
/// named holds the account's tasks, it serves what the cache keeps and asks
/// nothing (G1, stage 1b-1b-5b). A list the cache never read answers what
/// the gate kept, as the busy provider would: its reader says why (decision
/// 273), and a later read tries again, asking once the gate lets go; so does
/// a cache that cannot be read. The same where the wait is named while the read
/// stands in line for its turn, or by its own answer (stage 4-4). `fresh` asks
/// anyway: the read after a section write is part of that write (G2).
pub async fn sections_unless_held(
    cache: &CacheStore,
    ext: &dyn TasksFeature,
    account: &str,
    list: &str,
    fresh: bool,
) -> cal_core::Result<Vec<Section>> {
    let live = live_sections(cache, ext, account, list);
    if fresh {
        return live.await;
    }
    if let Some((gate, entry)) = cache.held(account, SyncScope::Sections) {
        return kept_sections(cache, account, list, gate, &entry);
    }
    let read = for_something_waited_for(live).await;
    let busy = matches!(&read, Err(err) if err.busy().is_some());
    match cache.held(account, SyncScope::Sections) {
        Some((gate, entry)) if busy => kept_sections(cache, account, list, gate, &entry),
        _ => read,
    }
}

/// The sections of `list` read from the provider now, and kept.
async fn live_sections(
    cache: &CacheStore,
    ext: &dyn TasksFeature,
    account: &str,
    list: &str,
) -> cal_core::Result<Vec<Section>> {
    let gen = cache.refresh_generation(account, SyncScope::Sections, list);
    let sections = sections_of(ext, list).await?;
    keep_sections(cache, account, list, gen, &sections);
    Ok(sections)
}

/// What the cache keeps of the sections of `list` while `gate` holds the account by
/// `entry`; the wait where it never read them, or cannot now.
fn kept_sections(
    cache: &CacheStore,
    account: &str,
    list: &str,
    gate: GateScope,
    entry: &GateEntry,
) -> cal_core::Result<Vec<Section>> {
    let kept = cache
        .ever_loaded(account, SyncScope::Sections, list)
        .and_then(|loaded| {
            if loaded {
                cache.read_sections(account, list).map(Some)
            } else {
                Ok(None)
            }
        });
    match kept {
        Ok(Some(sections)) => Ok(sections),
        Ok(None) => Err(held_answer(gate, entry)),
        Err(err) => {
            tracing::warn!(
                target: "aperio::cache",
                account,
                list,
                error = %err,
                "the kept sections could not be read; answering the wait",
            );
            Err(held_answer(gate, entry))
        }
    }
}

/// Refresh one external contact list into the snapshot cache. Returns
/// whether cached content changed (see [`refresh_events`]).
pub async fn refresh_contacts(
    cache: &CacheStore,
    ext: &dyn ContactsFeature,
    account: &str,
    list: &str,
) -> cal_core::Result<bool> {
    // Snapshot the generation before the fetch (see refresh_tasks): drop a stale
    // write if a local mutation invalidates this list mid-fetch.
    let gen = cache.refresh_generation(account, SyncScope::Contacts, list);
    let token = cache
        .get_sync_state(account, SyncScope::Contacts, list)
        .ok()
        .flatten()
        .and_then(|s| s.sync_token);
    let delta = ext.get_contacts_delta(list, token.as_deref());
    match changes_since(ext.offers_changes(), delta).await {
        Ok(Some(cs)) => {
            if cache.refresh_generation(account, SyncScope::Contacts, list) != gen {
                return Ok(false);
            }
            if cs.full_resync || token.is_none() {
                let kept = cache.replace_list_contacts(account, list, &cs.changes);
                // Only with its rows, as for tasks.
                if kept.is_ok() {
                    let token = cs.new_token.as_deref();
                    let _ = cache.set_token(account, SyncScope::Contacts, list, token);
                }
                Ok(kept.unwrap_or(true))
            } else {
                Ok(cache
                    .apply_contacts_delta(
                        account,
                        list,
                        &Delta {
                            changes: cs.changes,
                            deletions: cs.deletions,
                            new_token: cs.new_token,
                        },
                    )
                    .unwrap_or(true))
            }
        }
        Ok(None) => {
            let contacts = ext.get_contacts(list).await?;
            if cache.refresh_generation(account, SyncScope::Contacts, list) != gen {
                return Ok(false);
            }
            Ok(cache
                .replace_list_contacts(account, list, &contacts)
                .unwrap_or(true))
        }
        Err(err) => Err(err),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::account_traffic::Rank;
    use crate::db::DbHandle;
    use chrono::Duration;
    use std::sync::Mutex;

    /// Records every `cache_updated` payload so a test can assert exactly
    /// which scopes a refresh announced.
    #[derive(Default)]
    struct RecordingObserver {
        seen: Mutex<Vec<(String, String)>>,
    }

    impl RecordingObserver {
        fn scopes(&self) -> Vec<String> {
            self.seen
                .lock()
                .expect("observer poisoned")
                .iter()
                .map(|(scope, _)| scope.clone())
                .collect()
        }
    }

    impl CacheObserver for RecordingObserver {
        fn cache_updated(&self, payload: &CacheUpdatedPayload) {
            self.seen
                .lock()
                .expect("observer poisoned")
                .push((payload.scope.clone(), payload.container_id.clone()));
        }
        fn refresh_status(&self, _status: &crate::cache::CacheRefreshStatus) {}
        fn pending_changed(&self) {}
    }

    /// What a view shows already is read anew behind all else, and keeps the longer
    /// gap after a busy answer. For what it cannot show yet you wait (stage 4-4).
    #[tokio::test(start_paused = true)]
    async fn a_range_never_loaded_is_asked_like_what_you_open() {
        let traffic = DbHandle::open_in_memory().unwrap().traffic("acc");
        traffic.turned_away(None);
        traffic.turn(Rank::Look).await;
        let missing = ReadRefresh::Uncovered(unbounded_window());
        let missing = missing.ask(traffic.turn(Rank::Look)).await;
        assert_eq!(missing.began_ms, 0);
        let shown = ReadRefresh::Stale.ask(traffic.turn(Rank::Look)).await;
        assert_eq!(shown.began_ms, 1_000);
    }

    /// Drive `spawn_item_refresh` for `scope` with a refresh that reports the
    /// content as CHANGED, and return the scopes it announced.
    async fn announced_scopes_for(scope: SyncScope) -> Vec<String> {
        let observer = Arc::new(RecordingObserver::default());
        let cache = Arc::new(CacheStore::new(DbHandle::open_in_memory().unwrap()));
        let coord = Arc::new(RefreshCoordinator::new());
        let handle = tokio::runtime::Handle::current();
        spawn_item_refresh(
            &handle,
            Arc::clone(&observer) as Arc<dyn CacheObserver>,
            cache,
            coord,
            scope,
            "acc-1".to_string(),
            "list-1".to_string(),
            || async { Ok(true) },
        );
        // The refresh is spawned; let it run to completion.
        tokio::task::yield_now().await;
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        observer.scopes()
    }

    /// How many times a per-read refresh actually fetched for an Events read
    /// of a container that failed with `failure`: through `spawn_refresh`
    /// (lists) or `spawn_item_refresh` (the day views' event reads).
    async fn fetches_with(failure: cal_core::Error, item: bool) -> usize {
        let db = DbHandle::open_in_memory().unwrap();
        db.with_conn(|c| {
            c.execute(
                "INSERT INTO accounts (id, adapter_kind, display_name, config_json, created_at, updated_at)
                 VALUES ('acc-1', 'device_calendar', 'Dieses Gerät', '{}', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
                [],
            )
        })
        .unwrap();
        let cache = Arc::new(CacheStore::new(db.clone()));
        cache
            .mark_failure(
                "acc-1",
                SyncScope::Events,
                "cal-1",
                &failure,
                Attempt::Read { generation: 0 },
            )
            .unwrap();
        // An old snapshot: the container was loaded once (one never loaded
        // is asked once anyway, see below).
        db.with_conn(|c| {
            c.execute(
                "UPDATE cache_sync_state SET last_refreshed_at = '2026-01-01T00:00:00+00:00'
                  WHERE account_id = 'acc-1' AND scope = 'events' AND container_id = 'cal-1'",
                [],
            )
        })
        .unwrap();
        fetches_from(cache, item).await
    }

    /// How often a list refresh (`item` false) or an item refresh of cal-1
    /// at acc-1 asks.
    async fn fetches_from(cache: Arc<CacheStore>, item: bool) -> usize {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let fetched = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&fetched);
        let observer = Arc::new(RecordingObserver::default()) as Arc<dyn CacheObserver>;
        if item {
            spawn_item_refresh(
                &tokio::runtime::Handle::current(),
                observer,
                cache,
                Arc::new(RefreshCoordinator::new()),
                SyncScope::Events,
                "acc-1".to_string(),
                "cal-1".to_string(),
                move || {
                    counter.fetch_add(1, Ordering::SeqCst);
                    async { Ok(false) }
                },
            );
        } else {
            spawn_refresh::<cal_core::Event, _, _, _>(
                &tokio::runtime::Handle::current(),
                observer,
                cache,
                Arc::new(RefreshCoordinator::new()),
                SyncScope::Events,
                "acc-1".to_string(),
                "cal-1".to_string(),
                move || {
                    counter.fetch_add(1, Ordering::SeqCst);
                    async { Ok(Vec::new()) }
                },
                |_, _| Ok(false),
            );
        }
        tokio::task::yield_now().await;
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        fetched.load(Ordering::SeqCst)
    }

    #[tokio::test]
    async fn a_withheld_os_grant_stops_the_per_read_refreshes() {
        // After a phone move every read of the device account retried at
        // once and failed the same way, dozens a second.
        // Both paths: the lists' and the day views' event reads.
        for item in [false, true] {
            let withheld = cal_core::Error::AccessNotGranted("calendars: Denied".into());
            assert_eq!(fetches_with(withheld, item).await, 0, "item: {item}");
            // Any other failure still retries on the next read.
            let down = cal_core::Error::Network("down".into());
            assert_eq!(fetches_with(down, item).await, 1, "item: {item}");
        }
    }

    /// A store with the account the cache rows hang on.
    fn store_with_account() -> Arc<CacheStore> {
        let db = DbHandle::open_in_memory().unwrap();
        db.with_conn(|c| {
            c.execute(
                "INSERT INTO accounts (id, adapter_kind, display_name, config_json, created_at, updated_at)
                 VALUES ('acc-1', 'caldav', 'Work', '{}', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
                [],
            )
        })
        .unwrap();
        Arc::new(CacheStore::new(db))
    }

    fn busy() -> cal_core::Error {
        cal_core::Error::provider_busy(
            cal_core::BusyDetail::TooManyRequests,
            cal_core::BusyReach::Account,
        )
    }

    /// How many times a read of cal-1 refreshed for `why`. The refresh runs
    /// `during` first, then fails with `fails` or succeeds.
    async fn read_fetches(
        cache: &Arc<CacheStore>,
        why: ReadRefresh,
        fails: Option<cal_core::Error>,
        during: impl FnOnce(&CacheStore) + Send + 'static,
    ) -> usize {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let fetched = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&fetched);
        let inner = Arc::clone(cache);
        spawn_read_refresh(
            &tokio::runtime::Handle::current(),
            Arc::new(RecordingObserver::default()) as Arc<dyn CacheObserver>,
            Arc::clone(cache),
            Arc::new(RefreshCoordinator::new()),
            SyncScope::Events,
            "acc-1".to_string(),
            "cal-1".to_string(),
            why,
            move || {
                counter.fetch_add(1, Ordering::SeqCst);
                during(&inner);
                async move {
                    match fails {
                        Some(err) => Err(err),
                        None => Ok(false),
                    }
                }
            },
        );
        tokio::task::yield_now().await;
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        fetched.load(Ordering::SeqCst)
    }

    /// A container the provider was busy for is not asked again by the reads
    /// of an old snapshot (decision 271), on either path; a week never loaded
    /// is asked anyway (Toni, 2026-10-23).
    #[tokio::test]
    async fn a_busy_container_pauses_its_reads_but_not_what_was_never_loaded() {
        for item in [false, true] {
            assert_eq!(fetches_with(busy(), item).await, 0, "item: {item}");
        }
        let cache = store_with_account();
        assert_eq!(
            read_fetches(&cache, ReadRefresh::Stale, Some(busy()), |_| {}).await,
            1
        );
        assert_eq!(
            read_fetches(&cache, ReadRefresh::Stale, None, |_| {}).await,
            0
        );
        assert_eq!(
            read_fetches(&cache, ReadRefresh::Uncovered(range()), None, |_| {}).await,
            1
        );
    }

    /// A busy answer of the whole account that names a wait of ten minutes.
    fn named_wait() -> cal_core::Error {
        cal_core::Error::provider_busy_waiting(
            cal_core::BusyDetail::TooManyRequests,
            cal_core::BusyReach::Account,
            Some(std::time::Duration::from_secs(600)),
        )
    }

    /// While a wait the provider named holds the family, a read asks
    /// nothing, neither for an old snapshot nor for what was never loaded
    /// (G1), and records nothing. Once the wait has passed, the gate
    /// decides instead of the busy pause: the next read asks.
    #[tokio::test]
    async fn a_named_wait_holds_every_read_until_it_passes() {
        let cache = store_with_account();
        cache
            .mark_failure(
                "acc-1",
                SyncScope::Events,
                "cal-1",
                &busy(),
                Attempt::Background { generation: 0 },
            )
            .unwrap();
        cache
            .gates
            .note(
                "acc-1",
                Some(cal_core::account_gate::Family::Calendars),
                &named_wait(),
            )
            .unwrap();
        for why in [ReadRefresh::Stale, ReadRefresh::Uncovered(range())] {
            assert_eq!(read_fetches(&cache, why, None, |_| {}).await, 0, "{why:?}");
        }
        // The wait ran out ten minutes ago.
        let long_ago = crate::account_gate::now_ms() - 20 * 60 * 1000;
        let passed = store_with_account();
        passed
            .mark_failure(
                "acc-1",
                SyncScope::Events,
                "cal-1",
                &busy(),
                Attempt::Background { generation: 0 },
            )
            .unwrap();
        passed
            .gates
            .note_at(
                "acc-1",
                Some(cal_core::account_gate::Family::Calendars),
                &named_wait(),
                long_ago,
            )
            .unwrap();
        assert_eq!(
            read_fetches(&passed, ReadRefresh::Stale, None, |_| {}).await,
            1,
            "the busy pause gives way to the gate"
        );
    }

    /// The lists' and the items' refreshes ask nothing either while a
    /// named wait holds the family (G1).
    #[tokio::test]
    async fn a_named_wait_holds_the_list_and_item_refreshes() {
        for item in [false, true] {
            let held = store_with_account();
            held.gates
                .note(
                    "acc-1",
                    Some(cal_core::account_gate::Family::Calendars),
                    &named_wait(),
                )
                .unwrap();
            assert_eq!(fetches_from(held, item).await, 0, "item: {item}");
            assert_eq!(
                fetches_from(store_with_account(), item).await,
                1,
                "item: {item}"
            );
        }
    }

    /// A container never loaded — a list whose first read met the busy
    /// provider — is asked once during the pause, on either path, then
    /// paused: with no snapshot to show, it would stay empty with nothing to
    /// say why (Toni, 2026-10-23).
    #[tokio::test]
    async fn a_container_never_loaded_is_asked_once_while_busy() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        for item in [false, true] {
            let cache = store_with_account();
            cache
                .mark_failure(
                    "acc-1",
                    SyncScope::Tasks,
                    "L1",
                    &busy(),
                    Attempt::Background { generation: 0 },
                )
                .unwrap();
            assert!(cache.busy_paused("acc-1", SyncScope::Tasks, "L1"));
            let fetched = Arc::new(AtomicUsize::new(0));
            for _ in 0..2 {
                let counter = Arc::clone(&fetched);
                let observer = Arc::new(RecordingObserver::default()) as Arc<dyn CacheObserver>;
                if item {
                    spawn_item_refresh(
                        &tokio::runtime::Handle::current(),
                        observer,
                        Arc::clone(&cache),
                        Arc::new(RefreshCoordinator::new()),
                        SyncScope::Tasks,
                        "acc-1".to_string(),
                        "L1".to_string(),
                        move || {
                            counter.fetch_add(1, Ordering::SeqCst);
                            async { Err(busy()) }
                        },
                    );
                } else {
                    spawn_refresh::<cal_core::Task, _, _, _>(
                        &tokio::runtime::Handle::current(),
                        observer,
                        Arc::clone(&cache),
                        Arc::new(RefreshCoordinator::new()),
                        SyncScope::Tasks,
                        "acc-1".to_string(),
                        "L1".to_string(),
                        move || {
                            counter.fetch_add(1, Ordering::SeqCst);
                            async { Err(busy()) }
                        },
                        |_, _| Ok(false),
                    );
                }
                tokio::task::yield_now().await;
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
            assert_eq!(fetched.load(Ordering::SeqCst), 1, "item: {item}");
        }
    }

    /// A pause stored before a restart outlives it, and the ranges never
    /// loaded are asked once in it too: the new process has no note of what
    /// was asked, so the first busy answer starts one (decision 271).
    #[tokio::test]
    async fn after_a_restart_a_range_never_loaded_is_asked_once_while_busy() {
        let db = DbHandle::open_in_memory().unwrap();
        db.with_conn(|c| {
            c.execute(
                "INSERT INTO accounts (id, adapter_kind, display_name, config_json, created_at, updated_at)
                 VALUES ('acc-1', 'caldav', 'Work', '{}', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
                [],
            )
        })
        .unwrap();
        let before = Arc::new(CacheStore::new(db.clone()));
        assert_eq!(
            read_fetches(&before, ReadRefresh::Stale, Some(busy()), |_| {}).await,
            1
        );
        // The process ends; the stored busy row stays.
        let after = Arc::new(CacheStore::new(db));
        assert!(after.busy_paused("acc-1", SyncScope::Events, "cal-1"));
        let uncovered = ReadRefresh::Uncovered(range());
        assert_eq!(
            read_fetches(&after, uncovered, Some(busy()), |_| {}).await,
            1
        );
        assert_eq!(
            read_fetches(&after, uncovered, Some(busy()), |_| {}).await,
            0
        );
    }

    /// A range never loaded is asked once during a busy pause, then paused
    /// like an old snapshot: a failed ask writes no window, so every read of
    /// it would ask again. So after Aperio's own write, which clears the
    /// window: the read the hosts compute lets one ask through, then pauses
    /// at the new generation (decision 271).
    #[tokio::test]
    async fn a_range_never_loaded_is_asked_once_while_busy() {
        let cache = store_with_account();
        let week = range();
        let next = DateRange::new(week.end, week.end + Duration::days(7));
        // Outside a pause, a range is asked whenever it is read.
        let lost = || cal_core::Error::Network("connection reset".into());
        for _ in 0..2 {
            assert_eq!(
                read_fetches(&cache, ReadRefresh::Uncovered(week), Some(lost()), |_| {}).await,
                1
            );
        }
        assert_eq!(
            read_fetches(&cache, ReadRefresh::Stale, Some(busy()), |_| {}).await,
            1
        );
        let uncovered = ReadRefresh::Uncovered(week);
        assert_eq!(
            read_fetches(&cache, uncovered, Some(busy()), |_| {}).await,
            1
        );
        assert_eq!(
            read_fetches(&cache, uncovered, Some(busy()), |_| {}).await,
            0
        );
        assert_eq!(
            read_fetches(&cache, ReadRefresh::Uncovered(next), Some(busy()), |_| {}).await,
            1
        );
        // What was asked stays asked while the pause holds.
        assert_eq!(
            read_fetches(&cache, uncovered, Some(busy()), |_| {}).await,
            0
        );

        cache
            .invalidate("acc-1", SyncScope::Events, "cal-1")
            .unwrap();
        // Busy again at the new generation: what was asked before is asked
        // once more.
        assert_eq!(
            read_fetches(&cache, ReadRefresh::Stale, Some(busy()), |_| {}).await,
            1
        );
        assert_eq!(
            read_fetches(&cache, ReadRefresh::Uncovered(next), Some(busy()), |_| {}).await,
            1
        );
        let why = || {
            let state = cache
                .get_sync_state("acc-1", SyncScope::Events, "cal-1")
                .unwrap();
            event_self_warm(&state, week).expect("the cleared window refreshes")
        };
        assert_eq!(why(), ReadRefresh::Uncovered(week));
        assert_eq!(read_fetches(&cache, why(), Some(busy()), |_| {}).await, 1);
        assert_eq!(read_fetches(&cache, why(), Some(busy()), |_| {}).await, 0);

        // A success lifts the pause: what it noted is asked again.
        cache
            .set_token("acc-1", SyncScope::Events, "cal-1", None)
            .unwrap();
        assert_eq!(
            read_fetches(&cache, uncovered, Some(lost()), |_| {}).await,
            1
        );
    }

    /// Aperio's own write lets one read through; busy again, it pauses at the
    /// new generation.
    #[tokio::test]
    async fn an_own_write_lets_one_read_through() {
        let cache = store_with_account();
        assert_eq!(
            read_fetches(&cache, ReadRefresh::Stale, Some(busy()), |_| {}).await,
            1
        );
        cache
            .invalidate("acc-1", SyncScope::Events, "cal-1")
            .unwrap();
        assert_eq!(
            read_fetches(&cache, ReadRefresh::Stale, Some(busy()), |_| {}).await,
            1
        );
        assert_eq!(
            read_fetches(&cache, ReadRefresh::Stale, None, |_| {}).await,
            0
        );
    }

    /// A write that lands while a busy read is in flight is not paused by
    /// that read: the pause belongs to the generation the read was claimed
    /// at, not the one current when it failed.
    #[tokio::test]
    async fn a_write_during_a_busy_fetch_is_not_paused_again() {
        let cache = store_with_account();
        let fetched = read_fetches(&cache, ReadRefresh::Stale, Some(busy()), |store| {
            store
                .invalidate("acc-1", SyncScope::Events, "cal-1")
                .unwrap();
        })
        .await;
        assert_eq!(fetched, 1);
        assert_eq!(
            read_fetches(&cache, ReadRefresh::Stale, None, |_| {}).await,
            1
        );
    }

    #[tokio::test]
    async fn a_contacts_refresh_also_announces_the_calendar_listing() {
        // §10.3 birthday calendars are synthesised from CACHED contacts, so
        // fresh contacts must invalidate the calendar LISTING too — without
        // this the birthday calendar only appeared an app start later.
        let scopes = announced_scopes_for(SyncScope::Contacts).await;
        assert!(
            scopes.iter().any(|s| s == SyncScope::Contacts.as_str()),
            "the contacts change itself must still be announced: {scopes:?}"
        );
        assert!(
            scopes.iter().any(|s| s == SyncScope::Calendars.as_str()),
            "a contacts change must also invalidate the calendar listing: {scopes:?}"
        );
    }

    #[tokio::test]
    async fn a_non_contacts_refresh_announces_only_its_own_scope() {
        // The extra signal is contacts-specific; events/tasks must not drag
        // a calendar re-listing along on every refresh.
        let scopes = announced_scopes_for(SyncScope::Tasks).await;
        assert_eq!(scopes, vec![SyncScope::Tasks.as_str().to_string()]);
    }

    /// A `SyncState` refreshed `refreshed_secs_ago` seconds ago, with an optional
    /// window expressed as day offsets from now.
    fn state(refreshed_secs_ago: i64, window_days: Option<(i64, i64)>) -> Option<SyncState> {
        let now = Utc::now();
        Some(SyncState {
            last_refreshed_at: Some(now - Duration::seconds(refreshed_secs_ago)),
            window_start: window_days.map(|(s, _)| now + Duration::days(s)),
            window_end: window_days.map(|(_, e)| now + Duration::days(e)),
            ..Default::default()
        })
    }

    /// The viewed range: now .. now + 1 day.
    fn range() -> DateRange {
        let now = Utc::now();
        DateRange::new(now, now + Duration::days(1))
    }

    fn at(y: i32, m: u32, d: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(y, m, d, 0, 0, 0).unwrap()
    }

    #[test]
    fn snap_widens_a_single_day_to_its_whole_month() {
        // A Wednesday in the middle of June → the whole of June.
        let snapped = snap_to_month_window(DateRange::new(at(2026, 6, 17), at(2026, 6, 18)));
        assert_eq!(snapped.start, at(2026, 6, 1));
        assert_eq!(snapped.end, at(2026, 7, 1));
    }

    #[test]
    fn snap_maps_every_day_of_a_month_to_the_same_window() {
        // The whole point: day-to-day panning within a month lands on ONE window,
        // so it's a snapshot hit instead of a re-fetch each day.
        let june = snap_to_month_window(DateRange::new(at(2026, 6, 1), at(2026, 6, 2)));
        for day in [3, 15, 30] {
            let start = at(2026, 6, day);
            let other = snap_to_month_window(DateRange::new(start, start + Duration::days(1)));
            assert_eq!(other.start, june.start);
            assert_eq!(other.end, june.end);
        }
    }

    #[test]
    fn snap_spans_both_months_for_a_cross_month_week() {
        // A week Dec 28 2026 .. Jan 4 2027 → Dec 1 .. Feb 1 (both months).
        let snapped = snap_to_month_window(DateRange::new(at(2026, 12, 28), at(2027, 1, 4)));
        assert_eq!(snapped.start, at(2026, 12, 1));
        assert_eq!(snapped.end, at(2027, 2, 1));
    }

    #[test]
    fn snap_leaves_month_aligned_ends_alone() {
        // A month view whose exclusive end is already a month boundary must not
        // over-extend into the next month.
        let snapped = snap_to_month_window(DateRange::new(at(2026, 6, 1), at(2026, 7, 1)));
        assert_eq!(snapped.start, at(2026, 6, 1));
        assert_eq!(snapped.end, at(2026, 7, 1));
    }

    #[test]
    fn snap_leaves_a_huge_range_untouched() {
        // A folder-complete unbounded fetch (or an outsized custom range) is not
        // widened — snapping is only for view-sized ranges.
        let huge = DateRange::new(at(2020, 1, 1), at(2030, 1, 1));
        let snapped = snap_to_month_window(huge);
        assert_eq!(snapped.start, huge.start);
        assert_eq!(snapped.end, huge.end);
    }

    #[test]
    fn full_resync_range_covers_the_warm_window() {
        // A view inside the rolling window → the full warm-pass window, so
        // a token-less rebuild can't shrink the cache below what the warm
        // pass maintains.
        let now = at(2026, 6, 15);
        let view = DateRange::new(at(2026, 6, 1), at(2026, 7, 1));
        let wide = full_resync_range(view, now);
        assert_eq!(wide.start, now - Duration::days(92));
        assert_eq!(wide.end, now + Duration::days(366));
    }

    #[test]
    fn full_resync_range_truncates_subseconds() {
        // The endpoints cross the mobile FFI as RFC-3339 strings and the iOS
        // bridge's ISO-8601 parser rejects fractional seconds — a raw
        // Utc::now() endpoint broke every device-calendar refresh.
        let now = at(2026, 6, 15) + Duration::nanoseconds(123_456_789);
        let view = DateRange::new(at(2026, 6, 1), at(2026, 7, 1));
        let wide = full_resync_range(view, now);
        assert_eq!(wide.start.timestamp_subsec_nanos(), 0);
        assert_eq!(wide.end.timestamp_subsec_nanos(), 0);
        assert_eq!(wide.start, at(2026, 6, 15) - Duration::days(92));
        assert_eq!(wide.end, at(2026, 6, 15) + Duration::days(366));
    }

    #[test]
    fn full_resync_range_extends_to_an_out_of_window_view() {
        // Navigating years ahead: the rebuild must still cover the view.
        let now = at(2026, 6, 15);
        let view = DateRange::new(at(2030, 1, 1), at(2030, 2, 1));
        let wide = full_resync_range(view, now);
        assert_eq!(wide.start, now - Duration::days(92));
        assert_eq!(wide.end, at(2030, 2, 1));
    }

    #[test]
    fn cold_state_warms() {
        // No snapshot at all → stale → warm (the genuine first cold load).
        let range = range();
        assert_eq!(
            event_self_warm(&None, range),
            Some(ReadRefresh::Uncovered(range))
        );
    }

    #[test]
    fn fresh_and_covered_does_not_warm() {
        // Refreshed 1s ago, window -1..+2 days covers the 0..+1 view.
        assert_eq!(event_self_warm(&state(1, Some((-1, 2))), range()), None);
    }

    #[test]
    fn fresh_uncovered_within_cooldown_does_not_warm() {
        // Refreshed 1s ago (inside the cooldown), window +10..+20 days misses the
        // view — this is the cold-cache loop case the cooldown suppresses.
        assert_eq!(event_self_warm(&state(1, Some((10, 20))), range()), None);
    }

    #[test]
    fn fresh_uncovered_past_cooldown_warms() {
        // Refreshed 10s ago (past the 5s cooldown, still < 60s TTL), uncovered →
        // a genuine navigation to an out-of-window range refreshes.
        let range = range();
        assert_eq!(
            event_self_warm(&state(10, Some((10, 20))), range),
            Some(ReadRefresh::Uncovered(range))
        );
    }

    #[test]
    fn stale_warms_even_if_covered() {
        // Refreshed 120s ago (> 60s TTL) → stale regardless of coverage.
        assert_eq!(
            event_self_warm(&state(120, Some((-1, 2))), range()),
            Some(ReadRefresh::Stale)
        );
    }
}
