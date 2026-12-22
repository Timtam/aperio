//! Calendar and event commands.

use adapter_local::LocalAdapter;
use cal_core::{
    AttendeeStatus, Calendar, CalendarFeature, ColorLabelId, DateRange, Event, FreeBusy, NewEvent,
};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use std::sync::Arc;
use sync_core::{EventPayload, IdPayload, SyncEvent};
use tauri::{AppHandle, State};

use super::cache_swr;
use super::cache_swr::TauriCacheObserver;
use crate::cache::{
    own_address, CacheObserver, CacheStore, Lookup, RefreshCoordinator, SeriesRows, SyncScope,
};

use host_core::builtin_adapters::{
    local_reminder_capabilities, recurrence_capabilities_for_account,
    reminder_capabilities_for_account,
};
use plugin_core::{PluginManager, RecurrenceCapabilities, ReminderCapabilities};

use super::birthdays::{
    is_birthday_calendar_id, list_birthday_calendars, synthesise_birthday_events,
};
use super::{CommandError, CommandResult};
use crate::accounts::{AccountsRepo, AdapterKind};
use crate::db::DbHandle;
use crate::event_log::EventLogWriter;
use crate::overrides::{
    apply_color_to_calendars, apply_color_to_events, apply_to_calendars, heal_event_color_anchors,
    OverridesRepo,
};
use host_core::series_read::{whole_series, Trust, WholeSeries};
// The row shape is declared once, in host-core, so the desktop and the mobile
// bridge cannot answer with different fields — see `host_core::wire`.
use host_core::wire::CalendarRow;

use crate::registry::{AdapterRegistry, LOCAL_ID};
use crate::reminders::SchedulerHandle;

/// Frontend-supplied payload for creating a local calendar.
#[derive(Debug, Deserialize)]
pub struct CreateCalendarRequest {
    pub name: String,
    /// Bind the new calendar's color to this color-label id (or `None`
    /// for no color). The rendered hex resolves from the label live.
    #[serde(default)]
    pub color_label: Option<String>,
}

#[tauri::command]
pub async fn list_calendars(
    app: AppHandle,
    adapter: State<'_, LocalAdapter>,
    registry: State<'_, Arc<AdapterRegistry>>,
    cache: State<'_, Arc<CacheStore>>,
    coord: State<'_, Arc<RefreshCoordinator>>,
    plugin_manager: State<'_, Arc<PluginManager>>,
    db: State<'_, DbHandle>,
) -> CommandResult<Vec<CalendarRow>> {
    tracing::info!(
        target: "aperio::commands",
        "list_calendars command invoked",
    );
    let registry = Arc::clone(&registry);
    let cache = Arc::clone(&cache);
    let coord = Arc::clone(&coord);
    // Local first so the implicit "local" account stays at the top
    // of the user's calendar list. Each local calendar id is
    // pre-registered in the route map so the write-path commands
    // can recognise it without falling back to the legacy "assume
    // local" branch.
    let local = adapter.list_calendars().await?;
    for c in &local {
        registry.note_calendar_route(&c.id, LOCAL_ID);
    }
    // External calendars: cache-first, background-refreshed (SWR) so the
    // sidebar isn't gated on the slowest provider at startup.
    let mut external = external_calendars_swr(&app, &registry, &cache, &coord).await;
    tracing::info!(
        target: "aperio::commands",
        local_count = local.len(),
        external_count = external.len(),
        "list_calendars aggregation",
    );
    let mut out = local;
    out.append(&mut external);
    // Stamp local rename overrides on top of whatever each adapter
    // returned. The adapter never sees the override so its
    // edit-path (where it exists) keeps writing into the source
    // server with the source name — the override is purely a
    // frontend-facing read-time projection.
    let shared = db.shared();
    let repo = OverridesRepo::new(&shared);
    apply_to_calendars(&repo, &mut out);
    // External calendars get their user-chosen color-label binding from
    // the override layer; local calendars already carry it on the row.
    apply_color_to_calendars(&repo, &mut out);
    // Synthesised birthday calendars (DESIGN.md §10.3) — one per
    // contact list that has at least one contact with a `birthday`
    // set. Each carries `read_only = true` so the UI hides edit /
    // delete affordances; rendered events flow through `get_events`
    // with the prefix-routed shim below. We stamp the route map
    // here too so subsequent `get_events` calls reach the right
    // contacts adapter via the same registry mechanism real
    // calendars use.
    let birthday_rows = list_birthday_calendars(&*adapter, &registry, &cache).await;
    for (cal, account_id) in &birthday_rows {
        registry.note_calendar_route(&cal.id, account_id);
    }

    // Snapshot account_id → adapter_kind once so the per-row caps
    // lookup is a cheap map hit rather than a SQL round-trip each.
    // A read failure degrades to "every account looks local" → full
    // RFC-5545 support, which is the safe permissive default.
    let account_kinds: std::collections::HashMap<String, AdapterKind> = AccountsRepo::new(&shared)
        .list()
        .map(|accounts| {
            accounts
                .into_iter()
                .map(|a| (a.id, a.adapter_kind))
                .collect()
        })
        .unwrap_or_default();

    // Decorate each row with its owning account id (from the
    // registry's route map) + the source's recurrence capabilities.
    // Local rows fall back to LOCAL_ID; external rows look themselves
    // up in the routes. The frontend uses account_id for the
    // account-grouped sidebar and recurrence_capabilities to grey out
    // unsupported options in the EventDialog — both stamped here so
    // neither needs a second round-trip.
    let mut decorated: Vec<CalendarRow> = out
        .into_iter()
        .map(|cal| {
            let account_id = registry
                .account_for_calendar(&cal.id)
                .unwrap_or_else(|| LOCAL_ID.to_string());
            let recurrence_capabilities =
                recurrence_capabilities_for_account(&plugin_manager, &account_id, &account_kinds);
            let reminder_capabilities =
                reminder_capabilities_for_account(&plugin_manager, &account_id, &account_kinds);
            let moves_events = registry.moves_events(&account_id);
            CalendarRow::new(
                cal,
                account_id,
                recurrence_capabilities,
                reminder_capabilities,
                moves_events,
            )
        })
        .collect();
    for (cal, account_id) in birthday_rows {
        // Birthday calendars are read-only synthetics — recurrence
        // editing never targets them, so the default (full) is moot
        // but kept consistent.
        let recurrence_capabilities =
            recurrence_capabilities_for_account(&plugin_manager, &account_id, &account_kinds);
        // `new` stamps the birthday layer from the id, and with it the
        // reminders a birthday calendar keeps (all: they stay in Aperio).
        decorated.push(CalendarRow::new(
            cal,
            account_id,
            recurrence_capabilities,
            ReminderCapabilities::default(),
            false,
        ));
    }
    Ok(decorated)
}

/// Cache-first aggregation of every external account's calendars. Serves
/// the snapshot instantly (registering routes so `get_events` can resolve
/// them), refreshing past the freshness window. Same stale-while-
/// revalidate shape as `external_task_lists_swr`.
async fn external_calendars_swr(
    app: &AppHandle,
    registry: &Arc<AdapterRegistry>,
    cache: &Arc<CacheStore>,
    coord: &Arc<RefreshCoordinator>,
) -> Vec<Calendar> {
    let mut out = Vec::new();
    for (account, adapter) in registry.snapshot_calendar_adapters() {
        let state = cache
            .get_sync_state(&account, SyncScope::Calendars, "")
            .ok()
            .flatten();
        // Cache-first and NEVER blocking — the catalog read must not await
        // the network at startup, or a single slow provider (a CalDAV
        // calendar-home PROPFIND, an EWS folder walk) gates the whole UI:
        // `list_calendars` feeds the frontend's `storeLoading`, which in
        // turn holds `useEvents`/`useTasks` from fetching anything. We serve
        // whatever the snapshot holds (empty on a true first run) and, when
        // it's missing or stale, spawn ONE deduplicated background refresh.
        // The refresh's write closure registers the routes and emits
        // `cache-updated`, which re-runs this listing (now warm) and
        // re-fetches items — so external calendars fill in a beat later
        // instead of blocking first paint. `is_stale` is true for a cold
        // snapshot (`last_refreshed_at` is None), so the first run refreshes
        // exactly once.
        let cached = cache_swr::rows_or_logged_empty(
            cache.read_calendars(&account),
            "calendars listing",
            &account,
        );
        for c in &cached {
            registry.note_calendar_route(&c.id, &account);
        }
        if cache_swr::is_stale(&state, cache_swr::SWR_TTL_SECS) {
            let adapter_bg = Arc::clone(&adapter);
            let reg = Arc::clone(registry);
            let acc = account.clone();
            let rt = tauri::async_runtime::handle();
            cache_swr::spawn_refresh(
                rt.inner(),
                Arc::new(TauriCacheObserver { app: app.clone() }) as Arc<dyn CacheObserver>,
                Arc::clone(cache),
                Arc::clone(coord),
                SyncScope::Calendars,
                account.clone(),
                String::new(),
                move || async move { adapter_bg.list_calendars().await },
                move |c, cals: &[Calendar]| {
                    for cal in cals {
                        reg.note_calendar_route(&cal.id, &acc);
                    }
                    c.replace_calendars(&acc, cals)
                },
            );
        }
        out.extend(cached);
    }
    out
}

#[tauri::command]
pub async fn create_calendar(
    adapter: State<'_, LocalAdapter>,
    event_log: State<'_, Arc<EventLogWriter>>,
    request: CreateCalendarRequest,
) -> CommandResult<CalendarRow> {
    let color_label = request.color_label.map(cal_core::ColorLabelId);
    let cal = adapter.create_calendar(&request.name, None, color_label, None)?;
    // Local creates always belong to the implicit local account.
    // Mint a CalendarCreated event so other devices in the sync
    // mesh learn about the new container.
    if let Ok(fields) = serde_json::to_value(&cal) {
        event_log.append(SyncEvent::CalendarCreated(EventPayload {
            id: cal.id.clone(),
            fields,
        }));
    }
    // Local calendars live in the host's own SQLite store, which has no
    // recurrence restrictions — full RFC-5545 — and keeps any reminder.
    Ok(CalendarRow::new(
        cal,
        LOCAL_ID.to_string(),
        RecurrenceCapabilities::default(),
        local_reminder_capabilities(),
        false,
    ))
}

#[tauri::command]
pub async fn delete_calendar(
    adapter: State<'_, LocalAdapter>,
    event_log: State<'_, Arc<EventLogWriter>>,
    db: State<'_, DbHandle>,
    scheduler: State<'_, SchedulerHandle>,
    id: String,
) -> CommandResult<()> {
    adapter.delete_calendar(&id)?;
    // The worker sleeps until the next reminder it planned; one of this
    // calendar's would still ring. Wake it to plan again.
    scheduler.invalidate();
    event_log.append(SyncEvent::CalendarDeleted(IdPayload { id: id.clone() }));
    // The calendar's events went with it, so no group can go on counting them.
    super::forget_calendar_groupings(&db, &event_log, &id);
    // Nor can a private reminder name one of them. Local and unannounced: the
    // calendar's deletion is what travels, and every device that applies it
    // clears its own rows from the same evidence.
    if let Err(err) =
        host_core::event_reminders::EventRemindersRepo::new(&db.shared()).forget_calendar(&id)
    {
        tracing::warn!(calendar_id = %id, ?err, "couldn't drop the calendar's private reminders");
    }
    Ok(())
}

#[derive(Debug, Deserialize)]
pub struct EventRangeRequest {
    pub calendar_id: String,
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
}

/// Whether the external calendar `calendar_id` (owned by `account`) stores a
/// per-event color natively (RFC 7986 `COLOR`). Read from the cached calendar
/// listing — which the sidebar populates before any event edit. An unknown /
/// uncached id degrades to `false` (the safe default: the color stays a
/// host-local override, matching Stage 1).
fn calendar_supports_event_color(cache: &CacheStore, account: &str, calendar_id: &str) -> bool {
    cache
        .read_calendars(account)
        .ok()
        .into_iter()
        .flatten()
        .find(|c| c.id == calendar_id)
        .map(|c| c.supports_event_color)
        .unwrap_or(false)
}

/// Resolve an event's `color_label` to the `#rrggbb` a color-capable provider
/// stores in `COLOR`. `None` (no label, or the label was deleted) clears the
/// provider color on the next write.
///
/// The lookup is a real query, and its result is written straight to the
/// provider — so a failed read must not degrade to `None`. That would clear a
/// colour the user never touched, on the remote, and propagate the loss to
/// every device. Failing the whole save leaves the event as it was.
fn resolve_color_hex(
    adapter: &LocalAdapter,
    label: Option<&ColorLabelId>,
) -> cal_core::Result<Option<String>> {
    let Some(label) = label else {
        return Ok(None);
    };
    adapter.resolve_label_to_hex(label.as_str())
}

/// Map each event's native `color_hex` (set by a color-capable adapter from
/// the provider's `COLOR`) back to a `color_label`, in place. Runs *before*
/// the host-local override stamp so a user override still wins for a
/// non-capable provider (whose events never carry `color_hex`).
fn map_color_hex_to_labels(adapter: &LocalAdapter, events: &mut [Event]) {
    for ev in events.iter_mut() {
        let Some(hex) = ev.color_hex.as_deref() else {
            continue;
        };
        if let Ok(Some(label)) = adapter.match_hex_to_label(hex) {
            ev.color_label = Some(ColorLabelId::new(label));
        }
    }
}

#[tauri::command]
pub async fn get_events(
    app: AppHandle,
    adapter: State<'_, LocalAdapter>,
    registry: State<'_, Arc<AdapterRegistry>>,
    cache: State<'_, Arc<CacheStore>>,
    coord: State<'_, Arc<RefreshCoordinator>>,
    db: State<'_, DbHandle>,
    request: EventRangeRequest,
) -> CommandResult<Vec<Event>> {
    let range = DateRange::new(request.start, request.end);
    // Synthesised birthday calendars short-circuit the adapter
    // routing — they aren't backed by any provider and have no
    // events of their own. The `synthesise_birthday_events`
    // helper computes them on the fly from the underlying
    // contact list. Returns `None` when the id doesn't carry the
    // birthday prefix; in that case we fall through to the
    // regular adapter path.
    if is_birthday_calendar_id(&request.calendar_id) {
        if let Some(events) =
            synthesise_birthday_events(&*adapter, &registry, &cache, &request.calendar_id, range)
                .await
        {
            return Ok(events);
        }
        // Unknown synthesised id (e.g. the underlying contact
        // list has been removed since the listing). Surface an
        // empty list rather than 404 — the sidebar still has
        // the layer ticked, the next refresh will drop it.
        return Ok(Vec::new());
    }
    let account = registry
        .account_for_calendar(&request.calendar_id)
        .unwrap_or_else(|| LOCAL_ID.to_string());
    tracing::info!(
        target: "aperio::commands",
        calendar_id = %request.calendar_id,
        account_id = %account,
        is_local = (account == LOCAL_ID),
        range_start = %range.start.to_rfc3339(),
        range_end = %range.end.to_rfc3339(),
        "get_events command invoked",
    );
    if account == LOCAL_ID {
        return Ok(adapter.get_events(&request.calendar_id, range).await?);
    }
    let Some(ext) = registry.calendar_adapter(&account) else {
        tracing::warn!(
            target: "aperio::commands",
            calendar_id = %request.calendar_id,
            account_id = %account,
            "get_events: calendar mapped to account but no CalendarFeature adapter registered",
        );
        return Err(CommandError::from(
            host_core::registry::calendar_not_routable(&request.calendar_id),
        ));
    };

    // Stale-while-revalidate. Read the sync state once, serve whatever the
    // snapshot holds for `range` immediately (covered or only partially —
    // `read_events` filters to the range either way, so the first paint never
    // blocks on the network), and queue a background refresh when the snapshot
    // is STALE *or* doesn't COVER the requested range.
    //
    // Refreshing on a coverage miss — not just staleness — stops events "going
    // missing" when the view moves to a date the cached window never reached
    // (issue #1). The whole decision, INCLUDING the cold-cache feedback-loop
    // cooldown, lives in the shared `cache_swr::event_self_warm` so the
    // desktop command and the mobile cal-ffi host self-warm identically; see its
    // doc for the loop rationale. `covers`/`stale` here only feed the diagnostic
    // log below.
    let state = cache
        .get_sync_state(&account, SyncScope::Events, &request.calendar_id)
        .ok()
        .flatten();
    let covers = matches!(
        state.as_ref().map(|s| (s.window_start, s.window_end)),
        Some((Some(ws), Some(we))) if ws <= range.start && we >= range.end
    );
    let stale = cache_swr::is_stale(&state, cache_swr::SWR_TTL_SECS);
    let mut cached = cache_swr::rows_or_logged_empty(
        cache.read_events(&account, &request.calendar_id, range),
        "events",
        &request.calendar_id,
    );
    // Native per-event colors first: a color-capable provider (RFC 7986
    // COLOR) carries `color_hex` on the event — map it back to a color label.
    map_color_hex_to_labels(&adapter, &mut cached);
    // Then stamp host-local color overrides for external events whose provider
    // can't store a per-event color (iCloud etc.). `apply_color_to_events`
    // skips any event already carrying a native `color_hex`, so a leftover
    // Stage-1 override can never shadow a provider's native color here.
    let shared = db.shared();
    let overrides = OverridesRepo::new(&shared);
    // The events of this calendar are in hand and the window is the one they
    // were fetched for — the moment to keep the colour bindings anchored (see
    // `heal_event_color_anchors`).
    heal_event_color_anchors(
        &overrides,
        &request.calendar_id,
        &cached,
        (range.start, range.end),
    );
    // The meeting bindings hang on the same ids and are anchored the same way
    // (migration 0045) — losing one strands a meeting on the provider.
    host_core::meetings::heal_event_meeting_anchors(
        &host_core::meetings::MeetingsRepo::new(&shared),
        &request.calendar_id,
        &cached,
        (range.start, range.end),
    );
    // And the group memberships, the fourth table anchored on those ids
    // (migration 0035). This used to be recomputed in the frontend on every
    // render and applied one round trip per finding; the decision lives in
    // `cal_core::event_anchor` now and is applied here, where the evidence is.
    host_core::event_groups::heal_event_group_anchors(
        &host_core::event_groups::EventGroupsRepo::new(&shared),
        &request.calendar_id,
        &cached,
        (range.start, range.end),
    );
    apply_color_to_events(&overrides, &mut cached);
    tracing::info!(
        target: "aperio::cache",
        calendar_id = %request.calendar_id,
        count = cached.len(),
        covers,
        stale,
        "get_events served from cache",
    );
    if let Some(why) = cache_swr::event_self_warm(&state, range) {
        let ext_bg = Arc::clone(&ext);
        let cache_bg = Arc::clone(&cache);
        let acc = account.clone();
        let cal = request.calendar_id.clone();
        let rt = tauri::async_runtime::handle();
        cache_swr::spawn_read_refresh(
            rt.inner(),
            Arc::new(TauriCacheObserver { app: app.clone() }) as Arc<dyn CacheObserver>,
            Arc::clone(&cache),
            Arc::clone(&coord),
            SyncScope::Events,
            account.clone(),
            request.calendar_id.clone(),
            why,
            move || async move {
                cache_swr::refresh_events(&cache_bg, ext_bg.as_ref(), &acc, &cal, range).await
            },
        );
    }
    Ok(cached)
}

#[derive(Debug, Deserialize)]
pub struct SeriesRowsRequest {
    pub calendar_id: String,
    pub series_id: String,
}

/// The cached rows of one series besides its master, whatever their dates and
/// cancelled ones included, and how far the calendar's cache reaches
/// (decisions 135 and 139). What splitting a series needs to know which of its
/// occurrences were changed or deleted.
///
/// Unlike `get_events` it never warms, heals or hides cancelled rows: it only
/// looks at what the cache holds. The phone answers the same question through
/// `get_events_json` with a `series_id`; both go through
/// `host_core::cache::series_rows`.
#[tauri::command]
pub async fn get_series_rows(
    registry: State<'_, Arc<AdapterRegistry>>,
    cache: State<'_, Arc<CacheStore>>,
    request: SeriesRowsRequest,
) -> CommandResult<SeriesRows> {
    Ok(crate::cache::series_rows(
        &registry,
        &cache,
        &request.calendar_id,
        &request.series_id,
    )?)
}

/// A series to be written anew — moved to another calendar, copied or
/// duplicated — with every changed occurrence, or nothing: a read that cannot
/// vouch for them is an error (`host_core::series_read`). `live` asks the
/// provider even where the cache is complete: for a move, whose original goes.
///
/// The phone's `whole_series_json` answers the same question.
#[tauri::command]
pub async fn get_whole_series(
    registry: State<'_, Arc<AdapterRegistry>>,
    cache: State<'_, Arc<CacheStore>>,
    event: Event,
    live: bool,
) -> CommandResult<WholeSeries> {
    let trust = if live {
        Trust::Provider
    } else {
        Trust::CompleteCache
    };
    Ok(whole_series(&registry, &cache, event, trust).await?)
}

#[derive(Debug, Deserialize)]
pub struct CreateEventRequest {
    pub calendar_id: String,
    #[serde(flatten)]
    pub event: NewEvent,
    /// True when the caller made no reminder choice at all (an untouched
    /// editor, a quick-add) — then a calendar set to "attach" writes its
    /// default reminders into the new appointment. Absent from older callers,
    /// which keeps their events exactly as they were.
    #[serde(default)]
    pub use_calendar_defaults: bool,
}

#[tauri::command]
pub async fn create_event(
    adapter: State<'_, LocalAdapter>,
    registry: State<'_, Arc<AdapterRegistry>>,
    cache: State<'_, Arc<CacheStore>>,
    scheduler: State<'_, SchedulerHandle>,
    event_log: State<'_, Arc<EventLogWriter>>,
    db: State<'_, DbHandle>,
    request: CreateEventRequest,
) -> CommandResult<Event> {
    let account = registry
        .account_for_calendar(&request.calendar_id)
        .unwrap_or_else(|| LOCAL_ID.to_string());
    let is_local = account == LOCAL_ID;
    let mut new_event = request.event;
    // The organizer is never an invitee, and only an event the account
    // organizes may notify (decisions 67a, 72a).
    host_core::event_write::guard_create(&mut new_event);
    // An imported invitation keeps its organizer and invitees only where the
    // calendar keeps invitations quietly (DESIGN-file-import.md, I6). A
    // meeting invited by file only where the calendar offers it, with its
    // UID from the start (DESIGN-invitation-file.md).
    if new_event.keeps_invitation || new_event.invites_by_file {
        let calendars = if is_local {
            adapter.list_calendars().await?
        } else {
            cache.read_calendars(&account).unwrap_or_default()
        };
        if new_event.keeps_invitation {
            host_core::event_write::guard_invitation_import(
                &mut new_event,
                &calendars,
                &request.calendar_id,
            );
        }
        host_core::event_write::guard_invites_by_file(
            &mut new_event,
            &calendars,
            &request.calendar_id,
        );
    }
    // A calendar whose default reminders are set to "attach" writes them into
    // a brand-new appointment the editor left without any — the caller says
    // whether the reminders were a choice or merely unset.
    host_core::reminders::apply_default_reminder_policy(
        &db.shared(),
        &request.calendar_id,
        &mut new_event,
        request.use_calendar_defaults,
    );
    let event = if is_local {
        adapter
            .create_event(&request.calendar_id, new_event)
            .await?
    } else {
        let Some(ext) = registry.calendar_adapter(&account) else {
            return Err(CommandError::from(
                host_core::registry::calendar_not_routable(&request.calendar_id),
            ));
        };
        // Color-capable provider: resolve the label to a hex so the adapter
        // writes a native RFC 7986 COLOR. Non-capable providers keep the
        // color as a host-local override (set separately via set_event_color).
        if calendar_supports_event_color(&cache, &account, &request.calendar_id) {
            new_event.color_hex = resolve_color_hex(&adapter, new_event.color_label.as_ref())?;
        }
        let created = ext.create_event(&request.calendar_id, new_event).await;
        if created.is_err() {
            // A create that failed may still have written: a new series taken
            // back again, or one that may stand (decisions 203, 210). The next
            // read must show what the provider holds, and a refresh that read
            // it halfway must not land.
            let _ = cache.invalidate_after_create(&account, &request.calendar_id);
            scheduler.external_calendar_written(&request.calendar_id);
            scheduler.invalidate();
        }
        created?
    };
    // Only LOCAL events flow through the event log — external
    // adapters (Google, iCloud, EWS, Graph) handle their own
    // multi-device sync via the respective provider APIs, see
    // DESIGN.md §19.12. Pushing those through the event log too
    // would race against the provider's authoritative source.
    if is_local {
        if let Ok(fields) = serde_json::to_value(&event) {
            event_log.append(SyncEvent::EventCreated(EventPayload {
                id: event.id.clone(),
                fields,
            }));
        }
    } else {
        // A new row changes none the cache holds: what a refresh proved about
        // them stands (decision 106), or the truncate that follows a split's
        // create would write back every field it carries.
        let _ = cache.invalidate_after_create(&account, &request.calendar_id);
        // Its reminders ring from the next scan, not when the reminder cache
        // runs out.
        scheduler.external_calendar_written(&request.calendar_id);
    }
    scheduler.invalidate();
    Ok(event)
}

#[tauri::command]
pub async fn update_event(
    adapter: State<'_, LocalAdapter>,
    registry: State<'_, Arc<AdapterRegistry>>,
    cache: State<'_, Arc<CacheStore>>,
    scheduler: State<'_, SchedulerHandle>,
    event_log: State<'_, Arc<EventLogWriter>>,
    db: State<'_, DbHandle>,
    event: Event,
    previous_calendar_id: Option<String>,
) -> CommandResult<Event> {
    Ok(save_event(
        adapter,
        registry,
        cache,
        scheduler,
        event_log,
        db,
        event,
        previous_calendar_id,
    )
    .await?)
}

/// [`update_event`] with the core's error: a meeting command reads it after a
/// step of its own landed (decision 277), so it reaches that command as it is
/// and never read back from a code. Every error here is the core's, a
/// calendar that cannot be routed included; the shell gets it through
/// `CommandError::from`.
pub(crate) async fn save_event(
    adapter: State<'_, LocalAdapter>,
    registry: State<'_, Arc<AdapterRegistry>>,
    cache: State<'_, Arc<CacheStore>>,
    scheduler: State<'_, SchedulerHandle>,
    event_log: State<'_, Arc<EventLogWriter>>,
    db: State<'_, DbHandle>,
    event: Event,
    previous_calendar_id: Option<String>,
) -> cal_core::Result<Event> {
    let target_account = registry
        .account_for_calendar(&event.calendar_id)
        .unwrap_or_else(|| LOCAL_ID.to_string());
    // Before anything reaches a store: the organizer is never an invitee, only
    // an event the account organizes may notify, and a list the edit did not
    // change stays as the provider has it (decisions 67a, 70a, 71a). Compared
    // with the event as read, in the calendar it was read from.
    let mut event = event;
    let read_calendar = previous_calendar_id
        .clone()
        .unwrap_or_else(|| event.calendar_id.clone());
    let read_account = registry
        .account_for_calendar(&read_calendar)
        .unwrap_or_else(|| LOCAL_ID.to_string());
    // Held until this command returns, however it returns: while it is, and
    // after, no cached row of the calendar counts as an opened copy until a
    // refresh has read it again (decision 106).
    let write =
        host_core::event_write::guard_update(&cache, &read_account, &read_calendar, &mut event);

    // Cross-calendar move detection. When the frontend captured the
    // event's *original* calendar_id on dialog open and passes it
    // through here, we can tell that the save also moves the event
    // — the EventDialog's calendar picker doubles as a move
    // gesture, in addition to the dedicated MoveCopyDialog.
    //
    // Without this detection, a save against a different calendar
    // would PUT to a resource that doesn't exist on the target,
    // carrying the old calendar's ETag in If-Match. iCloud rejects
    // that with 412 because the precondition can never be met for
    // a non-existent target resource — the user sees "Conflict"
    // and the move silently fails.
    let is_move = previous_calendar_id
        .as_deref()
        .map(|prev| prev != event.calendar_id)
        .unwrap_or(false);

    if is_move {
        let previous = previous_calendar_id.expect("checked above");
        let source_account = registry
            .account_for_calendar(&previous)
            .unwrap_or_else(|| LOCAL_ID.to_string());

        // Local ↔ Local moves go through `update_event` directly:
        // the LocalAdapter handles the calendar_id change as a
        // single SQL UPDATE without resource-URL gymnastics, so
        // there's nothing to gain from a two-call dance here.
        if source_account == LOCAL_ID && target_account == LOCAL_ID {
            let moved_to = event.calendar_id.clone();
            let updated = adapter.update_event(event).await?;
            // A move is not an unlinking: the copy still means the same
            // appointment, it just lives elsewhere now. Membership is keyed by
            // (calendar, event), so it has to be carried across.
            super::relocate_event_grouping(
                &db,
                &event_log,
                &previous,
                &updated.id,
                &moved_to,
                &updated.id,
            );
            // The private reminders are keyed the same way, and follow for the
            // same reason.
            super::relocate_event_local_reminders(
                &db,
                &event_log,
                &previous,
                &updated.id,
                &moved_to,
                &updated.id,
            );
            // Local↔Local move surfaces as a single UPDATE on the
            // calendar_id column — emit one EventUpdated event
            // carrying the full row.
            if let Ok(fields) = serde_json::to_value(&updated) {
                event_log.append(SyncEvent::EventUpdated(EventPayload {
                    id: updated.id.clone(),
                    fields,
                }));
            }
            scheduler.invalidate();
            return Ok(updated);
        }

        // Within one account a meeting invited by file — as the save asks
        // or as it is stored — moves as the provider moves it, keeping the
        // UID its guests know it by (DESIGN-invitation-file.md, measured
        // 2026-11-29). A provider that cannot move goes the way below.
        if source_account == target_account && source_account != LOCAL_ID {
            if let Some(ext) = registry.calendar_adapter(&source_account) {
                let mut event = event.clone();
                let stored_by_file = cache
                    .read_event(&source_account, &previous, &event.id)
                    .ok()
                    .flatten()
                    .is_some_and(|stored| stored.invites_by_file);
                let capable =
                    calendar_supports_event_color(&cache, &target_account, &event.calendar_id);
                if capable {
                    // As an in-place save does: the label as the provider's
                    // COLOR, so the edit after the move writes a changed one
                    // (review round 3, finding 5).
                    event.color_hex = resolve_color_hex(&adapter, event.color_label.as_ref())?;
                }
                let written = |calendar: &str| {
                    let _ = cache.invalidate(&source_account, SyncScope::Events, calendar);
                    scheduler.external_calendar_written(calendar);
                };
                let landed = match host_core::event_write::move_by_provider(
                    ext.as_ref(),
                    &event,
                    &previous,
                    stored_by_file,
                )
                .await
                {
                    Ok(landed) => landed,
                    Err(err) => {
                        // A move may have landed in part.
                        written(&previous);
                        written(&event.calendar_id);
                        scheduler.invalidate();
                        return Err(err);
                    }
                };
                if let Some(landed) = landed {
                    // What is keyed by the old id follows at once, to where
                    // the event now lies, whether or not it could be read
                    // back there: the move stands whatever comes next
                    // (review round 3, findings 3 and 8; round 4, finding 1).
                    super::relocate_event_grouping(
                        &db,
                        &event_log,
                        &previous,
                        &event.id,
                        &landed.calendar_id,
                        &landed.id,
                    );
                    super::relocate_event_local_reminders(
                        &db,
                        &event_log,
                        &previous,
                        &event.id,
                        &landed.calendar_id,
                        &landed.id,
                    );
                    // And from the id the cache holds now, where a refresh
                    // re-minted it while the editor was open (review round 5,
                    // finding 1).
                    if let Some(held) = write.held_id().filter(|held| *held != event.id) {
                        super::relocate_event_grouping(
                            &db,
                            &event_log,
                            &previous,
                            held,
                            &landed.calendar_id,
                            &landed.id,
                        );
                        super::relocate_event_local_reminders(
                            &db,
                            &event_log,
                            &previous,
                            held,
                            &landed.calendar_id,
                            &landed.id,
                        );
                    }
                    let saved = match landed.event {
                        Some(read) => {
                            host_core::event_write::write_edit_after_move(
                                ext.as_ref(),
                                &event,
                                read,
                            )
                            .await
                        }
                        None => {
                            tracing::warn!(
                                error = landed.read_error.as_ref().map(tracing::field::display),
                                "the moved event could not be read back"
                            );
                            // The read's own error: busy as busy, any other in
                            // words (review rounds 2 and 3 of #309).
                            Err(cal_core::Error::read_back_failed(
                                landed.read_error.as_ref(),
                            ))
                        }
                    };
                    written(&previous);
                    written(&event.calendar_id);
                    scheduler.invalidate();
                    let saved = saved?;
                    if saved.id != landed.id {
                        // The edit re-minted the id (Exchange's ChangeKey):
                        // the membership and the private reminders follow it
                        // there, the membership with the saved title and
                        // start (review round 4, finding 3).
                        super::follow_saved_event_grouping(
                            &db,
                            &saved.calendar_id,
                            &landed.id,
                            None,
                            &saved,
                        );
                        super::relocate_event_local_reminders(
                            &db,
                            &event_log,
                            &landed.calendar_id,
                            &landed.id,
                            &saved.calendar_id,
                            &saved.id,
                        );
                    }
                    if capable {
                        // The provider's COLOR is authoritative now, as after
                        // an in-place save.
                        let shared = db.shared();
                        let repo = OverridesRepo::new(&shared);
                        if let Err(err) = repo.clear_event_color_label(&saved.id) {
                            tracing::warn!(?err, event_id = %saved.id, "clearing stale event color override failed; non-fatal");
                        }
                    }
                    return Ok(saved);
                }
            }
        }

        // Cross-calendar move involving at least one external
        // adapter (two iCloud calendars, iCloud → Google,
        // Local → CalDAV, etc.) all reduce to the same shape:
        // create on the target, then delete from the source. We
        // create FIRST so a half-failed move can never lose data
        // — if the create succeeds and the delete fails, the user
        // sees a duplicate they can resolve manually rather than
        // an empty calendar where their event used to live.
        let mut new_payload = NewEvent {
            // The moved event's organizer, so the create guard keeps it out of
            // the invitees at the target too (decision 72a).
            organized_elsewhere: event.organized_elsewhere,
            organizer: event.organizer.clone(),
            // A cross-calendar move re-creates the event at the target; the
            // organizer-notify intent isn't carried through this path (a
            // dedicated "notify on move" decision is future work, DESIGN §7.5).
            send_invitations: false,
            title: event.title.clone(),
            description: event.description.clone(),
            location: event.location.clone(),
            start: event.start,
            end: event.end,
            all_day: event.all_day,
            recurrence: event.recurrence.clone(),
            tzid: event.tzid.clone(),
            end_tzid: event.end_tzid.clone(),
            color_label: event.color_label.clone(),
            // Carry the native color hex across the move; the target adapter
            // emits/strips it per its own capability (iCloud clears it).
            color_hex: event.color_hex.clone(),
            reminders: event.reminders.clone(),
            sound: event.sound.clone(),
            attendees: event.attendees.clone(),
            // A new UID at the target: created before the source is gone, the
            // same one would stand twice at the provider for a moment, which
            // nobody measured a server to accept (DESIGN-file-import.md). A
            // meeting whose invitations went out as a file keeps its UID into
            // another account, where it cannot stand twice: the guests'
            // calendars know it by that UID (DESIGN-invitation-file.md); within
            // one account it moved above, where the provider can move.
            uid_to_keep: (event.invites_by_file && source_account != target_account)
                .then(|| event.ical_uid.clone())
                .flatten(),
            keeps_invitation: false,
            // Who invites stays the user's choice at the target.
            invites_by_file: event.invites_by_file,
        };
        host_core::event_write::guard_create(&mut new_payload);
        // Only where the target offers that way.
        if new_payload.invites_by_file {
            let target_calendars = if target_account == LOCAL_ID {
                adapter.list_calendars().await?
            } else {
                cache.read_calendars(&target_account).unwrap_or_default()
            };
            host_core::event_write::guard_invites_by_file(
                &mut new_payload,
                &target_calendars,
                &event.calendar_id,
            );
        }
        // A copy in another calendar of somebody else's meeting invites
        // nobody (81b).
        cal_core::attendee::invitees_of_moved_copy(&mut new_payload);
        // Preserve the color when moving INTO a color-capable provider:
        // resolve the label to a hex so the target stores it natively (the
        // incoming event carries `color_label`, not `color_hex`).
        if target_account != LOCAL_ID
            && calendar_supports_event_color(&cache, &target_account, &event.calendar_id)
        {
            new_payload.color_hex = resolve_color_hex(&adapter, new_payload.color_label.as_ref())?;
        }

        let mut created = if target_account == LOCAL_ID {
            adapter
                .create_event(&event.calendar_id, new_payload)
                .await?
        } else {
            let Some(ext) = registry.calendar_adapter(&target_account) else {
                return Err(host_core::registry::calendar_not_routable(
                    &event.calendar_id,
                ));
            };
            let created = ext.create_event(&event.calendar_id, new_payload).await;
            if created.is_err() {
                // The create may still have written at the target (decisions
                // 203, 210); the source is untouched.
                let _ = cache.invalidate_after_create(&target_account, &event.calendar_id);
                scheduler.external_calendar_written(&event.calendar_id);
                scheduler.invalidate();
            }
            created?
        };

        // Carry the grouping over to the copy at the target. A cross-adapter
        // move re-creates the event, so the new id is the created one, not the
        // old. Done before the source delete so the order is the same whether
        // or not that delete ever routes through the command that clears a
        // deleted event's membership.
        //
        // Asked under the id the cache held too, when that is another one: an
        // editor opened before a refresh re-minted the id (Exchange's
        // ChangeKey) still sends the old one, while the member and the
        // reminders were healed onto the newer (TODO A9, 2026-11-28).
        let held = write.held_id().filter(|held| *held != event.id);
        if !super::relocate_event_grouping(
            &db,
            &event_log,
            &previous,
            &event.id,
            &event.calendar_id,
            &created.id,
        ) {
            if let Some(held) = held {
                super::relocate_event_grouping(
                    &db,
                    &event_log,
                    &previous,
                    held,
                    &event.calendar_id,
                    &created.id,
                );
            }
        }
        // The private reminders are keyed the same way, and follow for the
        // same reason.
        if !super::relocate_event_local_reminders(
            &db,
            &event_log,
            &previous,
            &event.id,
            &event.calendar_id,
            &created.id,
        ) {
            if let Some(held) = held {
                super::relocate_event_local_reminders(
                    &db,
                    &event_log,
                    &previous,
                    held,
                    &event.calendar_id,
                    &created.id,
                );
            }
        }

        // Delete from source. We log on failure rather than
        // bubbling — the create already succeeded, the event
        // exists at the target. Bubbling here would make the
        // command return Err even though the move is partially
        // through, and the user might retry, doubling the
        // duplicate. A warning + best-effort cleanup is the
        // less-bad failure mode.
        let delete_result = if source_account == LOCAL_ID {
            adapter
                // A cross-calendar move is not a cancellation — the event
                // still exists at the target, so never email attendees here.
                .delete_event(&event.id, false)
                .await
        } else if let Some(ext) = registry.calendar_adapter(&source_account) {
            ext.delete_event(&event.id, false).await
        } else {
            // Source isn't routable (account was removed between
            // the dialog opening and save). Treat as a "no
            // cleanup needed" — the create on the target stands.
            Ok(())
        };
        if let Err(err) = &delete_result {
            tracing::warn!(
                event_id = %event.id,
                source = %previous,
                target = %event.calendar_id,
                %err,
                "delete from source calendar failed after move; duplicate may exist",
            );
        }
        // A busy provider kept the original: the move stands, and the
        // surfaces say to delete it (decision 277). Said on the row returned
        // below, never in the sync event.
        let kept = host_core::moves::original_kept(&delete_result);

        // Sync-event emission for cross-adapter moves. A move is
        // create-on-target + delete-from-source under the hood,
        // and the event log records the same shape: each side
        // emits its own event IF the side is local. External-
        // adapter sides stay silent (the provider's own sync
        // mesh propagates the change).
        if target_account == LOCAL_ID {
            if let Ok(fields) = serde_json::to_value(&created) {
                event_log.append(SyncEvent::EventCreated(EventPayload {
                    id: created.id.clone(),
                    fields,
                }));
            }
        }
        if source_account == LOCAL_ID {
            event_log.append(SyncEvent::EventDeleted(IdPayload {
                id: event.id.clone(),
            }));
        }

        // Write-through: re-fetch both ends of an external move.
        if target_account != LOCAL_ID {
            let _ = cache.invalidate(&target_account, SyncScope::Events, &event.calendar_id);
            scheduler.external_calendar_written(&event.calendar_id);
        }
        if source_account != LOCAL_ID {
            let _ = cache.invalidate(&source_account, SyncScope::Events, &previous);
            scheduler.external_calendar_written(&previous);
        }

        scheduler.invalidate();
        if kept {
            created.original_left_in = Some(previous.clone());
        }
        return Ok(created);
    }

    // Plain in-place update — no calendar change, the existing
    // single-PUT/SQL-UPDATE path handles it.
    let is_local = target_account == LOCAL_ID;
    // The id as sent: a provider may hand the event back under a new one
    // (Exchange folds its ChangeKey into the id), and the grouping follows.
    let sent_id = event.id.clone();
    let updated = if is_local {
        adapter.update_event(event).await?
    } else {
        let Some(ext) = registry.calendar_adapter(&target_account) else {
            return Err(host_core::registry::calendar_not_routable(
                &event.calendar_id,
            ));
        };
        let capable = calendar_supports_event_color(&cache, &target_account, &event.calendar_id);
        let mut event = event;
        if capable {
            // Color-capable provider: resolve the label to a hex so the
            // adapter writes (or clears) the native RFC 7986 COLOR.
            event.color_hex = resolve_color_hex(&adapter, event.color_label.as_ref())?;
        }
        let calendar_id = event.calendar_id.clone();
        let updated = match ext.update_event(event).await {
            Ok(updated) => updated,
            Err(err) => {
                // A failed update may have landed in part — an occurrence
                // detached into a single whose old exception stayed (decision
                // 277): the next read shows what the provider holds.
                let _ = cache.invalidate(&target_account, SyncScope::Events, &calendar_id);
                scheduler.external_calendar_written(&calendar_id);
                scheduler.invalidate();
                return Err(err);
            }
        };
        if capable {
            // The provider's COLOR is now authoritative — drop any host-local
            // override left over from Stage 1 (when this calendar was treated
            // as non-capable) so it can't shadow the native color on read.
            let shared = db.shared();
            let repo = OverridesRepo::new(&shared);
            if let Err(err) = repo.clear_event_color_label(&updated.id) {
                tracing::warn!(?err, event_id = %updated.id, "clearing stale event color override failed; non-fatal");
            }
        }
        updated
    };
    // A save that minted a new id would leave the membership on the old one
    // until a view healed it, and a group dialog left open would offer a copy
    // that cannot be found.
    super::follow_saved_event_grouping(
        &db,
        &updated.calendar_id,
        &sent_id,
        write.held_id(),
        &updated,
    );
    if is_local {
        if let Ok(fields) = serde_json::to_value(&updated) {
            event_log.append(SyncEvent::EventUpdated(EventPayload {
                id: updated.id.clone(),
                fields,
            }));
        }
    } else {
        // The snapshot holds the series under the id the save was sent with;
        // served as it is, the next read would show the event under an id
        // that no longer exists and heal the member back onto it.
        if let Err(err) = cache.write_through_renamed_series(
            &target_account,
            &updated.calendar_id,
            &sent_id,
            write.held_id(),
            &updated,
        ) {
            tracing::warn!(?err, "could not write the saved event through to the cache");
        }
        let _ = cache.invalidate(&target_account, SyncScope::Events, &updated.calendar_id);
        scheduler.external_calendar_written(&updated.calendar_id);
    }
    scheduler.invalidate();
    Ok(updated)
}

#[tauri::command]
pub async fn delete_event(
    adapter: State<'_, LocalAdapter>,
    registry: State<'_, Arc<AdapterRegistry>>,
    cache: State<'_, Arc<CacheStore>>,
    scheduler: State<'_, SchedulerHandle>,
    event_log: State<'_, Arc<EventLogWriter>>,
    db: State<'_, DbHandle>,
    id: String,
    calendar_id: Option<String>,
    send_cancellations: Option<bool>,
) -> CommandResult<()> {
    // The frontend now passes the parent calendar_id so the registry
    // can route the delete to the right adapter. Older callers
    // (pre-6b.4) that only sent `id` are still served by the local
    // adapter — its own data model can locate the row by uid alone.
    let account = calendar_id
        .as_deref()
        .and_then(|cid| registry.account_for_calendar(cid))
        .unwrap_or_else(|| LOCAL_ID.to_string());
    // Organizer-side cancellation: only meaningful for external,
    // scheduling-capable calendars (the frontend gates it on
    // `supports_scheduling`); defaults off when the caller omits it.
    let send_cancellations = send_cancellations.unwrap_or(false);
    let is_local = account == LOCAL_ID;
    // A meeting invited by file is never cancelled by its provider: Aperio
    // offers its own cancellation (stage 7; review round 6).
    let send_cancellations = match calendar_id.as_deref() {
        Some(cid) if !is_local => host_core::invitation_mail::provider_may_cancel(
            &cache,
            &account,
            cid,
            &id,
            send_cancellations,
        ),
        _ => send_cancellations,
    };
    if is_local {
        adapter.delete_event(&id, false).await?;
    } else {
        let Some(ext) = registry.calendar_adapter(&account) else {
            return Err(CommandError::from(
                host_core::registry::calendar_not_routable(
                    calendar_id.as_deref().unwrap_or_default(),
                ),
            ));
        };
        let deleted = ext.delete_event(&id, send_cancellations).await;
        if let Some(cid) = &calendar_id {
            // Failed or not: a delete that failed may have landed in part — a
            // calendar walk that lost an answer, a meeting cancelled before its
            // DELETE failed (decision 277) — so the next read asks the provider
            // what it holds.
            let _ = cache.invalidate(&account, SyncScope::Events, cid);
            scheduler.external_calendar_written(cid);
        }
        if let Err(err) = deleted {
            scheduler.invalidate();
            return Err(err.into());
        }
    }
    if is_local {
        event_log.append(SyncEvent::EventDeleted(IdPayload { id: id.clone() }));
    }
    // The event is gone, so it cannot go on meaning the same appointment as
    // anything. A membership row pointing at nothing is worse than none: the
    // group still counts it and still names it. Passing the id through as-is
    // is deliberate — memberships store the SERIES master id, so deleting a
    // single occurrence finds no row and correctly changes nothing.
    if let Some(cid) = &calendar_id {
        super::forget_event_grouping(&db, &event_log, cid, &id);
        // A private reminder cannot go on naming an appointment that is gone —
        // and an orphan is not inert here: the scan's repair would re-point it
        // at the one event of the calendar sharing its title and start. On
        // every device, so the retirement travels.
        super::forget_event_local_reminders(&db, &event_log, cid, &id);
    }
    scheduler.invalidate();
    Ok(())
}

/// Frontend payload for a free/busy query: which calendar's account to ask
/// through, the attendee emails to look up, and the window.
#[derive(Debug, Deserialize)]
pub struct FreeBusyRequest {
    pub calendar_id: String,
    pub emails: Vec<String>,
    pub range_start: DateTime<Utc>,
    pub range_end: DateTime<Utc>,
}

/// Query attendee availability through the account that owns `calendar_id`.
/// Best-effort: local/iCal calendars and any failure other than a busy
/// provider degrade to an empty result, so the dialog never blocks on it. A
/// busy provider is an error (`host_core::free_busy`, decision 270): the
/// editor says the check could not be made, never "all free".
#[tauri::command]
pub async fn query_free_busy(
    registry: State<'_, Arc<AdapterRegistry>>,
    request: FreeBusyRequest,
) -> CommandResult<Vec<FreeBusy>> {
    let account = registry
        .account_for_calendar(&request.calendar_id)
        .unwrap_or_else(|| LOCAL_ID.to_string());
    if account == LOCAL_ID {
        return Ok(Vec::new());
    }
    let ext = registry.calendar_adapter(&account);
    let range = DateRange::new(request.range_start, request.range_end);
    let refs: Vec<&str> = request.emails.iter().map(|s| s.as_str()).collect();
    // The rule once, in the core (decision 270): a busy provider is said.
    Ok(host_core::free_busy::query_free_busy(ext.as_deref(), &refs, range).await?)
}

/// The connected account's email for `calendar_id`, used by the RSVP
/// affordance to decide whether the user is an *attendee* (not the
/// organizer) of a meeting. Local/iCal calendars and any provider that
/// can't report an identity return `None`, which hides the RSVP buttons.
/// The calendar the user opened asks, held or not (G14); what it answers
/// is noted, and a lookup that fails answers what was noted
/// (`host_core::cache::own_address`).
#[tauri::command]
pub async fn calendar_current_user_email(
    registry: State<'_, Arc<AdapterRegistry>>,
    cache: State<'_, Arc<CacheStore>>,
    calendar_id: String,
) -> CommandResult<Option<String>> {
    Ok(own_address_for(&registry, &cache, &calendar_id, Lookup::Asks).await)
}

/// The address of `calendar_id`'s account offered among the reply
/// addresses of an invitation sent as a file: a held account answers the
/// address noted last, and is asked only where none is known (Toni
/// 2026-12-21, stage 1b-1b-5a).
#[tauri::command]
pub async fn own_address_suggestion(
    registry: State<'_, Arc<AdapterRegistry>>,
    cache: State<'_, Arc<CacheStore>>,
    calendar_id: String,
) -> CommandResult<Option<String>> {
    Ok(own_address_for(&registry, &cache, &calendar_id, Lookup::WaitsUnlessUnknown).await)
}

/// Your own address at `calendar_id`'s account; `None` for a local or
/// unroutable calendar and for a lookup that fails with nothing noted.
async fn own_address_for(
    registry: &AdapterRegistry,
    cache: &CacheStore,
    calendar_id: &str,
    lookup: Lookup,
) -> Option<String> {
    let account = registry
        .account_for_calendar(calendar_id)
        .unwrap_or_else(|| LOCAL_ID.to_string());
    if account == LOCAL_ID {
        return None;
    }
    let ext = registry.calendar_adapter(&account)?;
    own_address(cache, ext.as_ref(), &account, lookup)
        .await
        .unwrap_or(None)
}

/// RSVP to an invitation: set the connected user's participation status
/// on `event_id`. When `send_response` is true the provider also emails
/// the reply to the organizer. Invalidates the calendar's event cache so
/// the next read reflects the new status. Local/iCal calendars and
/// unroutable accounts return a not-found error (the UI only offers RSVP
/// on scheduling-capable, non-organizer meetings). An id of the form
/// `{series}::rid::{slot}` answers that one occurrence alone, or is refused
/// (`host_core::rsvp::respond`).
#[tauri::command]
pub async fn respond_to_event(
    registry: State<'_, Arc<AdapterRegistry>>,
    cache: State<'_, Arc<CacheStore>>,
    scheduler: State<'_, SchedulerHandle>,
    calendar_id: String,
    event_id: String,
    status: AttendeeStatus,
    send_response: bool,
) -> CommandResult<()> {
    let account = registry
        .account_for_calendar(&calendar_id)
        .unwrap_or_else(|| LOCAL_ID.to_string());
    if account == LOCAL_ID {
        return Err(CommandError {
            code: "unsupported",
            message: "RSVP is only available on external calendar accounts".into(),
        });
    }
    let Some(ext) = registry.calendar_adapter(&account) else {
        return Err(CommandError::from(
            host_core::registry::calendar_not_routable(&calendar_id),
        ));
    };
    // One occurrence where the id names one, never widened to the series.
    let responded = host_core::rsvp::respond(&*ext, &event_id, status, send_response).await;
    // A decline takes an Exchange meeting out of the calendar, and with it
    // its reminder. Failed or not (decision 277: an answer that was lost may
    // have landed), the next read and the next scan ask the provider.
    let _ = cache.invalidate(&account, SyncScope::Events, &calendar_id);
    scheduler.external_calendar_written(&calendar_id);
    scheduler.invalidate();
    responded?;
    Ok(())
}

/// The by-id event read, callable from another command module.
///
/// `get_event_by_id` is a Tauri command and takes `State` wrappers, which
/// another command cannot hand it. The meeting commands need the same lookup,
/// so the body lives here and both call it — rather than a second, subtly
/// different read that would drift from the recurring-master handling this one
/// was fixed for.
pub(crate) async fn read_event_for_meeting(
    adapter: &LocalAdapter,
    registry: &Arc<AdapterRegistry>,
    cache: &Arc<CacheStore>,
    db: &DbHandle,
    id: &str,
    calendar_id: &str,
) -> cal_core::Result<Option<Event>> {
    let account = registry
        .account_for_calendar(calendar_id)
        .unwrap_or_else(|| LOCAL_ID.to_string());
    if account == LOCAL_ID {
        return adapter.get_event_by_id(id);
    }
    let whole = DateRange::new(
        "0001-01-01T00:00:00Z"
            .parse()
            .expect("valid lower wide-range bound"),
        "9999-12-31T23:59:59Z"
            .parse()
            .expect("valid upper wide-range bound"),
    );
    let _ = db;
    let events = cache_swr::rows_or_logged_empty(
        cache.read_events(&account, calendar_id, whole),
        "events",
        calendar_id,
    );
    // An id from before a save re-minted it still finds its event, or a
    // meeting removed right after it was created leaves its link behind.
    Ok(cache.pick_event(&account, calendar_id, id, events))
}

#[tauri::command]
pub async fn get_event_by_id(
    adapter: State<'_, LocalAdapter>,
    registry: State<'_, Arc<AdapterRegistry>>,
    cache: State<'_, Arc<CacheStore>>,
    db: State<'_, DbHandle>,
    id: String,
    calendar_id: Option<String>,
) -> CommandResult<Option<Event>> {
    // Route by the owning calendar when the caller knows it. A LOCAL calendar (or
    // an absent/unknown calendar_id) reads the stored row directly. An EXTERNAL
    // calendar has no by-id adapter fetch (CalendarFeature exposes none), so look
    // the master up in the SWR snapshot cache — warm after the list read that
    // necessarily preceded this edit/split. Mirrors the mobile cal-ffi
    // `get_event_by_id_json`; without it the desktop lookup was local-only, so an
    // external recurring master resolved to `null` and "delete this and following"
    // fell through to a destructive WHOLE-series delete (+ attendee cancellations).
    // `id` is the series master id (callers pass seriesIdOf), which is what the
    // cache stores un-expanded.
    let account = calendar_id
        .as_deref()
        .and_then(|cid| registry.account_for_calendar(cid))
        .unwrap_or_else(|| LOCAL_ID.to_string());
    if account == LOCAL_ID {
        return Ok(adapter.get_event_by_id(&id)?);
    }
    // No range on a by-id lookup → scan the whole cached window. The 4-digit-year
    // bounds keep the cache's lexicographic RFC-3339 comparison valid.
    let whole = DateRange::new(
        "0001-01-01T00:00:00Z"
            .parse()
            .expect("valid lower wide-range bound"),
        "9999-12-31T23:59:59Z"
            .parse()
            .expect("valid upper wide-range bound"),
    );
    let cid = calendar_id.as_deref().unwrap_or_default();
    let mut events =
        cache_swr::rows_or_logged_empty(cache.read_events(&account, cid, whole), "events", cid);
    // Resolve colour the same way the list read does (native color_hex → label,
    // then host-local overrides) so the editor's colour picker seeds correctly.
    for ev in events.iter_mut() {
        if let Some(hex) = ev.color_hex.clone() {
            if let Ok(Some(label)) = adapter.match_hex_to_label(&hex) {
                ev.color_label = Some(ColorLabelId(label));
            }
        }
    }
    apply_color_to_events(&OverridesRepo::new(&db.shared()), &mut events);
    // An id from before a save or a refresh re-minted it still opens its
    // event (Exchange folds a ChangeKey into the id).
    Ok(cache.pick_event(&account, cid, &id, events))
}

#[tauri::command]
pub async fn add_event_exdate(
    adapter: State<'_, LocalAdapter>,
    registry: State<'_, Arc<AdapterRegistry>>,
    cache: State<'_, Arc<CacheStore>>,
    scheduler: State<'_, SchedulerHandle>,
    event_log: State<'_, Arc<EventLogWriter>>,
    id: String,
    occurrence: DateTime<Utc>,
    calendar_id: String,
    send_cancellations: Option<bool>,
) -> CommandResult<()> {
    // A calendar no account claims is a local one.
    let account = registry
        .account_for_calendar(&calendar_id)
        .unwrap_or_else(|| LOCAL_ID.to_string());
    let is_local = account == LOCAL_ID;
    // Only the organizer's cancel-this-occurrence choice passes `true`; the
    // plain "delete only this occurrence" omits it → silent local skip.
    let notify = send_cancellations.unwrap_or(false);
    // A series invited by file: its provider tells no guest (review round 6).
    let notify = if is_local {
        notify
    } else {
        host_core::invitation_mail::provider_may_cancel(&cache, &account, &calendar_id, &id, notify)
    };
    if is_local {
        // Local events have no attendees to notify; the flag is a no-op.
        adapter.add_event_exdate(&id, occurrence)?;
    } else {
        let Some(ext) = registry.calendar_adapter(&account) else {
            return Err(CommandError::from(
                host_core::registry::calendar_not_routable(&calendar_id),
            ));
        };
        let skipped = ext.add_event_exdate(&id, occurrence, notify).await;
        // A skip whose answer was lost may have landed (decision 277):
        // failed or not, the next read asks the provider.
        let _ = cache.invalidate(&account, SyncScope::Events, &calendar_id);
        scheduler.external_calendar_written(&calendar_id);
        if let Err(err) = skipped {
            scheduler.invalidate();
            return Err(err.into());
        }
    }
    // For local events the exdate mutation rewrote the master
    // event's recurrence.exceptions list. Re-read the row so the
    // event log carries the new state. Cheap — single SQL row
    // fetch — and the alternative (id-only payload) would force
    // the applier to do the same read against its local DB.
    if is_local {
        if let Ok(Some(refreshed)) = adapter.get_event_by_id(&id) {
            if let Ok(fields) = serde_json::to_value(&refreshed) {
                event_log.append(SyncEvent::EventUpdated(EventPayload {
                    id: id.clone(),
                    fields,
                }));
            }
        }
    }
    scheduler.invalidate();
    Ok(())
}

// ────────────────────────────────────────────────────────────────────────────
// Smoke test: round-trip a calendar + event through the command layer
// using an in-memory adapter. Mirrors what the frontend will do at startup.
// ────────────────────────────────────────────────────────────────────────────
#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::CommandError;
    use adapter_local::LocalAdapter;
    use chrono::Duration;

    fn fresh_adapter() -> LocalAdapter {
        // Use the shared test schema so it tracks later migrations (e.g.
        // the container color-label columns from 0022) without each test
        // helper having to re-list every CREATE/ALTER.
        LocalAdapter::new(adapter_local::test_support::open_test_db())
    }

    #[tokio::test]
    async fn create_calendar_then_event() {
        let a = fresh_adapter();
        let cal = a.create_calendar("Work", None, None, None).unwrap();
        let now = Utc::now();
        let ev = a
            .create_event(
                &cal.id,
                NewEvent {
                    organized_elsewhere: false,
                    organizer: None,
                    title: "Standup".into(),
                    description: None,
                    location: None,
                    start: now,
                    end: now + Duration::minutes(15),
                    all_day: false,
                    recurrence: None,
                    tzid: None,
                    end_tzid: None,
                    color_label: None,
                    color_hex: None,
                    reminders: vec![],
                    sound: None,
                    attendees: vec![],
                    send_invitations: false,
                    uid_to_keep: None,
                    keeps_invitation: false,
                    invites_by_file: false,
                },
            )
            .await
            .unwrap();

        // The CommandError mapping must preserve the original error code.
        let err: CommandError = cal_core::Error::NotFound("x".into()).into();
        assert_eq!(err.code, "not_found");

        let cals = a.list_calendars().await.unwrap();
        assert_eq!(cals[0].id, cal.id);
        let evs = a
            .get_events(
                &cal.id,
                DateRange::new(now - Duration::minutes(1), now + Duration::hours(1)),
            )
            .await
            .unwrap();
        assert_eq!(evs[0].id, ev.id);
    }
}
