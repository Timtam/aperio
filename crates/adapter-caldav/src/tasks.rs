//! VTODO (RFC 5545) read/write for CalDAV servers that surface task
//! collections.
//!
//! CalDAV doesn't separate "calendars" from "task lists" at the
//! protocol level — both are calendar collections that advertise
//! either VEVENT, VTODO, or both via
//! `supported-calendar-component-set`. The listing side filters on
//! VTODO; the iCal payload uses BEGIN:VTODO/END:VTODO instead of
//! VEVENT.
//!
//! Phase 6b.3 ships a minimal-but-correct subset:
//!   - list_task_lists: PROPFIND depth 1 on the calendar-home,
//!     keeping only VTODO-capable collections
//!   - get_tasks: REPORT calendar-query with a VTODO comp-filter
//!     (no time-range — many task servers reject it, and a task
//!     without a due date should still come back)
//!   - create_task / update_task / delete_task: PUT/DELETE on the
//!     resource URL with the matching iCal body
//!
//! Status, priority, scheduled/due dates, recurrence (`RRULE`, via
//! `cal_core::{task_recurrence_to_rrule, rrule_to_task_recurrence}`),
//! the completed_at flag and the subtask link (`RELATED-TO` with the
//! default RELTYPE=PARENT; see `resolve_parent_ids` for how the bare
//! UID becomes a composite task id) all round-trip. A rule that says more
//! than Aperio reads keeps its text. Per-occurrence
//! overrides (`EXDATE`) aren't surfaced for tasks yet. Reminders
//! (VALARM) and sound overrides come with the later wave that
//! addresses VALARM mapping in general.

use cal_core::{
    apply_task_extras, decode_payload, encode_payload, extras_for_task, keep_moved, moved_on,
    recurrence_needs_extras, rrule_to_task_recurrence, rule_beyond, task_recurrence_to_rrule,
    MovedFrom, NewTask, RuleDays, Task, TaskList, TaskPriority, TaskRecurrence, TaskStatus,
};
use chrono::{DateTime, Days, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc};
use icalendar::{Calendar as ICalendar, CalendarDateTime, Component, DatePerhapsTime, Todo};
use reqwest::{
    header::{HeaderName, HeaderValue, CONTENT_TYPE, IF_MATCH, IF_NONE_MATCH},
    Client, Method, StatusCode,
};
use rrule::{RRule, RRuleSet, Tz, Unvalidated};
use url::Url;
use uuid::Uuid;

use crate::auth::auth_header;
use crate::calendars;
use crate::config::Credentials;
use crate::created::{created_under, minted_uid, put_new, Holds};
use crate::error::{CaldavError, CaldavResult};
use crate::events::{get_resource, urlencoding};
use crate::http::{expect_write, SendRetrying};
// A task id has the same `{href}|{uid}` shape as an event id.
use crate::mapping::decode_event_id as decode_id;
use crate::xml::{parse_multistatus, ResponseEntry};

const TASK_LIST_PROPFIND_BODY: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"
           xmlns:ical="http://apple.com/ns/ical/">
  <d:prop>
    <d:displayname/>
    <d:resourcetype/>
    <c:supported-calendar-component-set/>
    <ical:calendar-color/>
  </d:prop>
</d:propfind>"#;

const VTODO_QUERY_BODY: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<c:calendar-query xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:prop>
    <d:getetag/>
    <c:calendar-data/>
  </d:prop>
  <c:filter>
    <c:comp-filter name="VCALENDAR">
      <c:comp-filter name="VTODO"/>
    </c:comp-filter>
  </c:filter>
</c:calendar-query>"#;

/// PROPFIND the calendar-home with depth 1 and keep only the
/// collections that declare VTODO support.
pub async fn list_task_lists(
    client: &Client,
    home_url: &Url,
    credentials: &Credentials,
) -> CaldavResult<Vec<TaskList>> {
    let entries = propfind(client, home_url, TASK_LIST_PROPFIND_BODY, credentials, 1).await?;
    Ok(entries
        .into_iter()
        .filter(|e| e.is_calendar)
        .filter(supports_vtodo)
        .map(|e| to_task_list(home_url, e))
        .collect())
}

fn supports_vtodo(entry: &ResponseEntry) -> bool {
    // When the server is silent we conservatively assume the
    // collection is event-only — there are far more event-only
    // calendars in the wild than universally-typed ones.
    entry
        .supported_components
        .iter()
        .any(|c| c.eq_ignore_ascii_case("VTODO"))
}

fn to_task_list(home_url: &Url, entry: ResponseEntry) -> TaskList {
    let id = home_url
        .join(&entry.href)
        .map(|u| u.to_string())
        .unwrap_or(entry.href.clone());

    let color = entry.calendar_color.and_then(|raw| {
        let trimmed = raw.trim();
        if trimmed.starts_with('#') && (trimmed.len() == 7 || trimmed.len() == 9) {
            Some(cal_core::ContainerColor {
                hex: trimmed[..7].to_string(),
                source: cal_core::ColorSource::Native,
            })
        } else {
            None
        }
    });

    TaskList {
        color_label: None,
        id,
        name: entry
            .displayname
            .unwrap_or_else(|| "Unnamed task list".into()),
        color,
        default_sound: None,
        embedded_in_calendar: None,
        parent_id: None,
        read_only: false,
    }
}

/// `MKCALENDAR` a new VTODO collection under the calendar-home set
/// (RFC 4791 §5.3.1). The new collection lives at `home_url + {uuid}/`
/// and is created with the VTODO component set so the server lists it
/// as a task collection. CalDAV task lists are flat — `parent_id` is
/// ignored. Returns the created list (its URL becomes the list id).
pub async fn create_task_list(
    client: &Client,
    home_url: &Url,
    name: &str,
    credentials: &Credentials,
) -> CaldavResult<TaskList> {
    let segment = format!("{}/", Uuid::new_v4());
    let collection_url = home_url
        .join(&segment)
        .map_err(|e| CaldavError::Config(format!("building collection url: {e}")))?;

    let method = Method::from_bytes(b"MKCALENDAR").expect("MKCALENDAR");
    let mut headers = auth_header(credentials)?;
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_static("application/xml; charset=utf-8"),
    );
    let escaped = calendars::escape_xml(name);
    let body = format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<C:mkcalendar xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav">
  <D:set>
    <D:prop>
      <D:displayname>{escaped}</D:displayname>
      <C:supported-calendar-component-set>
        <C:comp name="VTODO"/>
      </C:supported-calendar-component-set>
    </D:prop>
  </D:set>
</C:mkcalendar>"#
    );

    let answer = client
        .request(method, collection_url.clone())
        .headers(headers)
        .body(body)
        .send_write()
        .await?;
    // A replay answered 405: the collection exists, made by the first attempt.
    let made_before = answer.replayed && answer.response.status() == StatusCode::METHOD_NOT_ALLOWED;
    let response = if made_before {
        answer.response
    } else {
        answer.settled(collection_url.as_str()).await?
    };
    let status = response.status();
    if !status.is_success() && !made_before {
        return Err(crate::http::write_failure(response).await);
    }

    Ok(TaskList {
        color_label: None,
        id: collection_url.to_string(),
        name: name.to_string(),
        color: None,
        default_sound: None,
        embedded_in_calendar: None,
        parent_id: None,
        read_only: false,
    })
}

/// `DELETE` a task collection at `list_url` (RFC 4918 §9.6). The
/// server removes the collection and every VTODO inside it.
pub async fn delete_task_list(
    client: &Client,
    list_url: &Url,
    credentials: &Credentials,
) -> CaldavResult<()> {
    let headers = auth_header(credentials)?;
    let answer = client
        .delete(list_url.clone())
        .headers(headers)
        .send_write()
        .await?;
    // A replay answered 404: the first attempt removed it.
    if answer.replayed && answer.response.status() == StatusCode::NOT_FOUND {
        return Ok(());
    }
    let response = answer.settled(list_url.as_str()).await?;
    let status = response.status();
    if !status.is_success() {
        return Err(crate::http::write_failure(response).await);
    }
    Ok(())
}

/// REPORT calendar-query for VTODO, returning the raw multistatus
/// entries. Shared by `get_tasks` (full mapping) and
/// `get_task_uid_index` (id harvesting for the delta path's parent
/// resolution).
async fn vtodo_query(
    client: &Client,
    list_url: &Url,
    credentials: &Credentials,
) -> CaldavResult<Vec<ResponseEntry>> {
    let method = Method::from_bytes(b"REPORT").expect("REPORT");
    let mut headers = auth_header(credentials)?;
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_static("application/xml; charset=utf-8"),
    );
    headers.insert(
        HeaderName::from_static("depth"),
        HeaderValue::from_static("1"),
    );
    let response = client
        .request(method, list_url.clone())
        .headers(headers)
        .body(VTODO_QUERY_BODY)
        .send_retrying()
        .await?;
    let status = response.status();
    if status != StatusCode::from_u16(207).unwrap() && !status.is_success() {
        return Err(crate::http::read_failure(response).await);
    }
    let text = response.text().await?;
    parse_multistatus(&text)
}

/// `uid → composite id` over the FULL collection, parsed tolerantly (a
/// single garbled VTODO is skipped like in `parse_task_entries`, not
/// fatal — the delta path only needs the ids it can see, and a strict
/// parse would make one broken resource sink every cross-delta parent
/// resolution forever).
pub async fn get_task_uid_index(
    client: &Client,
    list_url: &Url,
    credentials: &Credentials,
) -> CaldavResult<std::collections::HashMap<String, String>> {
    let entries = vtodo_query(client, list_url, credentials).await?;
    Ok(uid_index(&parse_task_entries(&entries, list_url.as_str())))
}

/// REPORT calendar-query for VTODO and map each task into the
/// `cal_core::Task` shape. ETag from the server is preserved on
/// every task so the write paths can use If-Match.
pub async fn get_tasks(
    client: &Client,
    list_url: &Url,
    credentials: &Credentials,
) -> CaldavResult<Vec<Task>> {
    let entries = vtodo_query(client, list_url, credentials).await?;
    let list_id = list_url.as_str();
    let mut out = Vec::new();
    for entry in entries {
        let Some(ical) = entry.calendar_data else {
            continue;
        };
        let parsed: ICalendar = ical
            .parse()
            .map_err(|err: String| CaldavError::Protocol(format!("ical: {err}")))?;
        for comp in parsed.components {
            if let icalendar::CalendarComponent::Todo(todo) = comp {
                // Pass the server's actual href into the id encoder
                // — without it, delete/update later would build a
                // URL from the UID alone, which doesn't match how
                // iCloud (and others) name their VTODO resources.
                if let Some(mut task) = map_todo(&todo, list_id, Some(&entry.href), Some(&ical)) {
                    if let Some(etag) = &entry.etag {
                        task.etag = Some(etag.clone());
                    }
                    out.push(task);
                }
            }
        }
    }
    // The full listing is the authoritative set: a parent UID it can't
    // resolve doesn't exist on the server, so it's dropped inside.
    let index = uid_index(&out);
    resolve_parent_ids(&mut out, &index);
    Ok(out)
}

/// Map multistatus entries carrying `calendar-data` (from `get_tasks`'s
/// VTODO query or a sync-collection `calendar-multiget`) into tasks.
/// Tolerant — a single unparseable resource is skipped, not fatal — so
/// the delta read can't be sunk by one bad VTODO. The `{href}|{uid}` id
/// shape matches `get_tasks` exactly so the cache stays consistent across
/// the full and incremental read paths.
///
/// `parent_id` still holds the BARE parent UID here: an incremental
/// change set may reference a parent that didn't itself change, so the
/// caller decides which set to resolve against (see `uid_index` +
/// `resolve_parent_ids`; the delta path in `lib.rs` falls back to
/// `get_task_uid_index` when a UID points outside the change set).
pub fn parse_task_entries(entries: &[ResponseEntry], list_id: &str) -> Vec<Task> {
    let mut out = Vec::new();
    for entry in entries {
        let Some(ical) = entry.calendar_data.as_deref() else {
            continue;
        };
        let Ok(parsed) = ical.parse::<ICalendar>() else {
            continue;
        };
        for comp in parsed.components {
            if let icalendar::CalendarComponent::Todo(todo) = comp {
                if let Some(mut task) = map_todo(&todo, list_id, Some(&entry.href), Some(ical)) {
                    if let Some(etag) = &entry.etag {
                        task.etag = Some(etag.clone());
                    }
                    out.push(task);
                }
            }
        }
    }
    out
}

pub async fn create_task(
    client: &Client,
    list_url: &Url,
    new: NewTask,
    credentials: &Credentials,
) -> CaldavResult<Task> {
    let uid = minted_uid(new.key.as_deref());
    let resource = resource_url(list_url, &uid)?;
    // A task CREATED as completed stamps "now" as its completion instant:
    // `NewTask` carries none, and a VTODO claiming STATUS:COMPLETED without
    // a COMPLETED date is a shape Apple's own clients never produce —
    // servers that key completion on the date (EventKit does) may normalize
    // it back to NEEDS-ACTION, silently reopening the task on the next read.
    let completed_at = matches!(new.status, TaskStatus::Completed).then(Utc::now);
    let body = build_vtodo_body(&uid, &new, completed_at, None);
    let mut headers = auth_header(credentials)?;
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_static("text/calendar; charset=utf-8"),
    );
    headers.insert(IF_NONE_MATCH, HeaderValue::from_static("*"));
    let etag = put_new(
        client,
        &resource,
        Holds::Calendar,
        headers,
        body,
        credentials,
    )
    .await?;
    let now = Utc::now();
    Ok(Task {
        left_out: Vec::new(),
        pending: None,
        was: None,
        original_left_in: None,
        assignees: Vec::new(),
        id: uid,
        list_id: list_url.to_string(),
        title: new.title,
        description: new.description,
        status: new.status,
        priority: new.priority,
        effort: new.effort,
        scheduled_date: new.scheduled_date,
        scheduled_time: new.scheduled_time,
        scheduled_end_time: new.scheduled_end_time,
        deadline_date: new.deadline_date,
        deadline_time: new.deadline_time,
        deadline_reminder_days: new.deadline_reminder_days,
        recurrence: new.recurrence,
        parent_id: new.parent_id,
        section_id: None,
        color_label: new.color_label,
        reminders: new.reminders,
        sound: new.sound,
        created_at: now,
        updated_at: now,
        completed_at,
        etag,
        resurface_date: new.resurface_date,
        moved_from: new.moved_from,
        series_id: new.series_id,
    })
}

/// Under which id the task stands that [`create_task`] made under `key`, the one it returns.
pub async fn created_task_id(
    client: &Client,
    list_url: &Url,
    key: &str,
    credentials: &Credentials,
) -> CaldavResult<Option<String>> {
    let resource = |uid: &str| resource_url(list_url, uid);
    let made = created_under(client, key, resource, Holds::Calendar, credentials).await?;
    Ok(made.map(|(_, uid)| uid))
}

/// `task`, just written as `body`, as the next read gives it: without what a
/// VTODO does not carry (reminders, a colour, a section). The host keeps the
/// answer as the server's copy, and would take what goes missing at the next read
/// for somebody else's change.
fn as_read_back(task: Task, body: &str) -> Task {
    let parsed = body.parse::<ICalendar>().ok();
    let todo = parsed.as_ref().and_then(task_itself);
    let Some(read) = todo.and_then(|todo| map_todo(todo, &task.list_id, None, None)) else {
        return task;
    };
    Task {
        id: task.id,
        parent_id: task.parent_id,
        created_at: task.created_at,
        updated_at: task.updated_at,
        etag: task.etag,
        ..read
    }
}

/// The task itself in a resource, without a turn of it that was written down for
/// itself.
fn task_itself(resource: &ICalendar) -> Option<&Todo> {
    let mut components = resource.components.iter();
    components.find_map(|component| match component {
        icalendar::CalendarComponent::Todo(todo) => {
            Some(todo).filter(|todo| todo.property_value("RECURRENCE-ID").is_none())
        }
        _ => None,
    })
}

/// The rule in the text `rule`, a server's. `None` where it cannot be read.
fn read_rule(rule: &str) -> Option<RRule<Unvalidated>> {
    rule.parse().ok()
}

/// The days of `rule` from `first` on.
fn days_from(rule: RRule<Unvalidated>, first: NaiveDate) -> impl Iterator<Item = NaiveDate> {
    let start = Tz::UTC.from_utc_datetime(&first.and_time(NaiveTime::MIN));
    let rule = rule.validate(start).ok();
    let days = rule.map(|rule| RRuleSet::new(start).rrule(rule).limit().into_iter());
    days.into_iter().flatten().map(|at| at.date_naive())
}

/// The day of `rule` after `day`, which is one of it.
fn day_after(rule: &RRule<Unvalidated>, day: NaiveDate) -> Option<NaiveDate> {
    days_from(rule.clone(), day).find(|next| *next > day)
}

/// The days of `rule` a year around `day`, as if it left out none. None where it
/// names no days.
fn days_around(rule: &RRule<Unvalidated>, day: NaiveDate) -> Vec<NaiveDate> {
    let named = !rule.get_by_weekday().is_empty()
        || !rule.get_by_month_day().is_empty()
        || !rule.get_by_year_day().is_empty();
    let year = Days::new(366);
    let (first, last) = (day.checked_sub_days(year), day.checked_add_days(year));
    let Some((first, last)) = first.zip(last).filter(|_| named) else {
        return Vec::new();
    };
    let days = days_from(rule.clone().interval(1), first);
    days.take_while(|day| *day <= last).collect()
}

/// `task` as a save writes it, and the text of its rule where the server's own says
/// more than Aperio reads of it ([`rule_beyond`]). Only the resource has that text,
/// so a task that repeats is read first.
///
/// One that completes a turn is on its next one: the server only keeps the rule, and
/// whoever completes a turn moves the task on, as other clients do. An edit of a
/// task that stands completed there already completes none.
async fn as_it_is_written(
    client: &Client,
    resource: &Url,
    task: Task,
    credentials: &Credentials,
) -> CaldavResult<(Task, Option<String>)> {
    let rule = task.recurrence.as_ref();
    let Some(rule) = rule.filter(|rule| !recurrence_needs_extras(rule)) else {
        return Ok((task, None));
    };
    let (body, _) = get_resource(client, resource, credentials).await?;
    let parsed = body.parse::<ICalendar>().ok();
    let there = |name| {
        let todo = parsed.as_ref().and_then(task_itself);
        todo.and_then(|todo| todo.property_value(name))
    };
    let is_done = |status: &str| status.eq_ignore_ascii_case("COMPLETED");
    let completes = task.status == TaskStatus::Completed && !there("STATUS").is_some_and(is_done);
    let next = completes.then(|| {
        let endless = TaskRecurrence {
            end: None,
            ..rule.clone()
        };
        let theirs = there("RRULE").and_then(|theirs| rule_beyond(theirs, &endless));
        let theirs = theirs.as_deref().and_then(read_rule);
        let at = task.completed_at.unwrap_or_else(Utc::now);
        let day = at.with_timezone(&Local).date_naive();
        match theirs {
            Some(theirs) => {
                let days = RuleDays {
                    after: &|day| day_after(&theirs, day),
                    around: &|day| days_around(&theirs, day),
                };
                moved_on(&task, day, Some(&days))
            }
            None => moved_on(&task, day, None),
        }
    });
    let task = next.flatten().unwrap_or(task);
    let theirs = there("RRULE").zip(task.recurrence.as_ref());
    let rule = theirs.and_then(|(theirs, rule)| rule_beyond(theirs, rule));
    Ok((task, rule))
}

/// Write `task`. One that completes a turn is answered on its next one.
pub async fn update_task(
    client: &Client,
    task: Task,
    credentials: &Credentials,
) -> CaldavResult<Task> {
    let list_url = Url::parse(&task.list_id)
        .map_err(|e| CaldavError::Config(format!("task.list_id is not a URL: {e}")))?;
    // Resolve the actual resource URL the server stored the VTODO at.
    // `get_tasks` encodes `{href}|{uid}` into task.id so we can recover
    // the server's filename here — iCloud chooses its own paths for
    // VTODO resources, and falling back to `{list}/{uid}.ics` reaches
    // a 404 every time. The legacy uid-only path still applies to
    // freshly-created tasks that haven't been refetched yet.
    let resource = resource_url_for_task(&list_url, &task.id)?;
    let (task, rule) = as_it_is_written(client, &resource, task, credentials).await?;
    let body = build_vtodo_from_task(&task, rule);
    let mut headers = auth_header(credentials)?;
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_static("text/calendar; charset=utf-8"),
    );
    if let Some(etag) = &task.etag {
        let value = HeaderValue::from_str(etag).map_err(|e| CaldavError::Config(e.to_string()))?;
        headers.insert(IF_MATCH, value);
    }
    let response = client
        .put(resource.clone())
        .headers(headers)
        .body(body.clone())
        .send_write()
        .await?
        .settled(resource.as_str())
        .await?;
    let new_etag = expect_write(&response)?;
    let written = as_read_back(task, &body);
    Ok(Task {
        etag: new_etag.or(written.etag.clone()),
        updated_at: Utc::now(),
        ..written
    })
}

pub async fn delete_task(
    client: &Client,
    list_url: &Url,
    task_id: &str,
    etag: Option<&str>,
    credentials: &Credentials,
) -> CaldavResult<crate::events::DeleteOutcome> {
    // See `update_task` for why the resource URL has to come from the
    // server-provided href encoded into the id rather than from
    // `{list}/{uid}.ics`.
    //
    // 404 → `DeleteOutcome::NotFound` rather than success: the walk over the
    // task lists in `lib.rs::delete_task` keeps looking past the first list
    // that does not have it.
    let resource = resource_url_for_task(list_url, task_id)?;
    let mut headers = auth_header(credentials)?;
    if let Some(etag) = etag {
        let value = HeaderValue::from_str(etag).map_err(|e| CaldavError::Config(e.to_string()))?;
        headers.insert(IF_MATCH, value);
    }
    let what = resource.to_string();
    let answer = client
        .delete(resource)
        .headers(headers)
        .send_write()
        .await?;
    if answer.response.status() == StatusCode::NOT_FOUND {
        // On a replay, the first DELETE may have removed it (`DeleteWalk`).
        return Ok(if answer.replayed {
            crate::events::DeleteOutcome::GoneOnReplay
        } else {
            crate::events::DeleteOutcome::NotFound
        });
    }
    let response = answer.settled(&what).await?;
    let status = response.status();
    if !status.is_success() {
        return Err(crate::http::write_failure(response).await);
    }
    Ok(crate::events::DeleteOutcome::Deleted)
}

// ── iCal helpers ─────────────────────────────────────────────────────────

/// `rule` is the text of the rule `task` goes by; `None` where Aperio's own says all
/// of it.
fn build_vtodo_body(
    uid: &str,
    task: &NewTask,
    completed_at: Option<DateTime<Utc>>,
    rule: Option<String>,
) -> String {
    let mut todo = Todo::new();
    apply_common(&mut todo, uid, task, completed_at, rule);
    let mut cal = ICalendar::new();
    cal.push(todo.done());
    cal.to_string()
}

fn build_vtodo_from_task(task: &Task, rule: Option<String>) -> String {
    let new = NewTask {
        keep_what_landed: false,
        assignees: Vec::new(),
        title: task.title.clone(),
        description: task.description.clone(),
        status: task.status,
        priority: task.priority,
        effort: task.effort,
        scheduled_date: task.scheduled_date,
        scheduled_time: task.scheduled_time,
        scheduled_end_time: task.scheduled_end_time,
        deadline_date: task.deadline_date,
        deadline_time: task.deadline_time,
        deadline_reminder_days: task.deadline_reminder_days,
        recurrence: task.recurrence.clone(),
        parent_id: task.parent_id.clone(),
        section_id: None,
        color_label: task.color_label.clone(),
        reminders: task.reminders.clone(),
        sound: task.sound.clone(),
        resurface_date: task.resurface_date,
        moved_from: task.moved_from,
        series_id: task.series_id.clone(),
        key: None,
    };
    // The id may be the composite `{href}|{uid}` we encode in
    // `map_todo`; strip the href back off so the iCal UID matches what
    // the server already stored.
    let (_, uid) = decode_id(&task.id);
    build_vtodo_body(uid, &new, task.completed_at, rule)
}

fn apply_common(
    todo: &mut Todo,
    uid: &str,
    task: &NewTask,
    completed_at: Option<DateTime<Utc>>,
    rule: Option<String>,
) {
    todo.uid(uid);
    todo.summary(&task.title);
    if let Some(desc) = &task.description {
        todo.description(desc);
    }
    // STATUS is mandatory for an interpretable VTODO.
    let status_str = match task.status {
        TaskStatus::Open => "NEEDS-ACTION",
        TaskStatus::InProgress => "IN-PROCESS",
        TaskStatus::Completed => "COMPLETED",
        TaskStatus::Cancelled => "CANCELLED",
    };
    todo.add_property("STATUS", status_str);

    // PRIORITY: RFC 5545 reserves 1 (high) – 9 (low). We map our
    // three-level priority into the three canonical anchor points
    // so other clients can round-trip a sensible value.
    let prio = match task.priority {
        TaskPriority::High => 1,
        TaskPriority::Medium => 5,
        TaskPriority::Low => 9,
    };
    todo.add_property("PRIORITY", prio.to_string());

    // DTSTART / DUE: emit through the typed icalendar helpers so the
    // `VALUE=DATE` parameter goes on the wire when we hand over a
    // date-only value. The previous raw `add_property("DTSTART", "20260521")`
    // path produced a property *without* the parameter, which RFC 5545
    // says is a malformed DATE-TIME — iCloud's CalDAV server reacted
    // by silently dropping the property, leaving every stored task
    // "dateless" no matter how many times the user set the date.
    //
    // Mapping: DTSTART carries Aperio's `scheduled_date` (+ optional
    // `scheduled_time` as a UTC DATE-TIME), DUE carries `deadline_date`
    // (+ optional `deadline_time`). The previous "on" vs "by" enum
    // we used to stash in `X-APERIO-DEADLINE-TYPE` is gone — every
    // deadline is now "by" semantics — and the X- property is no
    // longer written. Older VTODOs with that property are read by
    // ignoring it; DTSTART and DUE flow into their natural slots.
    apply_task_dates(
        todo,
        task.scheduled_date,
        task.scheduled_time,
        task.scheduled_end_time,
        task.deadline_date,
        task.deadline_time,
    );
    if let Some(completed) = completed_at {
        todo.add_property("COMPLETED", completed.format("%Y%m%dT%H%M%SZ").to_string());
    }
    // RRULE: a plain scheduled rule serializes to an RFC 5545 rule. A
    // backlog/on-demand rule (DESIGN §9.12) has no RRULE expression, so it
    // rides the X-property below instead and no RRULE is written.
    // (EXDATE / per-occurrence overrides aren't surfaced for tasks yet.)
    if let Some(rec) = &task.recurrence {
        if !recurrence_needs_extras(rec) {
            let rule = rule.unwrap_or_else(|| task_recurrence_to_rrule(rec));
            todo.add_property("RRULE", rule);
        }
    }

    // DESIGN §9.12: the Aperio-only fields ride an invisible `X-APERIO-EXTRAS`
    // property — CalDAV has a real custom-property channel, so nothing
    // pollutes the user-facing description. Empty bag ⇒ no property.
    let mut extras = extras_for_task(
        task.recurrence.as_ref(),
        task.resurface_date,
        task.series_id.as_deref(),
        task.effort,
        task.deadline_reminder_days,
        task.moved_from,
    );
    // Aperio moves the task on to its next turn itself, whoever holds the rule.
    keep_moved(&mut extras, task.moved_from);
    if let Some(payload) = encode_payload(&extras) {
        todo.add_property("X-APERIO-EXTRAS", payload);
    }

    // Subtask link: RELATED-TO names the PARENT's UID (RFC 5545 §3.2.15;
    // the parameter-less form defaults to RELTYPE=PARENT, which is what
    // every other client emits). `parent_id` may be our composite
    // `{href}|{uid}` — strip it to the bare UID so other clients (and our
    // own read path) can resolve it. No parent ⇒ no property, which is
    // also how an update REMOVES the link: the whole VTODO is regenerated.
    if let Some(parent) = &task.parent_id {
        let (_, parent_uid) = decode_id(parent);
        if !parent_uid.is_empty() {
            todo.add_property("RELATED-TO", parent_uid);
        }
    }
}

/// `raw` is the resource's raw iCalendar text when the caller has it —
/// needed for a correct RELATED-TO read (see the comment at the
/// extraction below); `None` falls back to the parsed component.
fn map_todo(todo: &Todo, list_id: &str, href: Option<&str>, raw: Option<&str>) -> Option<Task> {
    let uid_raw = todo.get_uid()?.to_string();
    // Encode the server's resource href into the id when we have it
    // (`{href}|{uid}`). This lets the write paths reach the right URL
    // even when the server names its VTODO files arbitrarily — iCloud
    // does this for its Reminders collections. Without the href the
    // delete path falls through to a 404 (which we treat as success)
    // and the user sees "deleted" with the task still present on the
    // server. Tasks read before this fix kept the legacy bare-UID id
    // and continue to work via the fallback in `resource_url_for_task`.
    let uid = match href {
        Some(h) if !h.is_empty() => format!("{h}|{uid_raw}"),
        _ => uid_raw.clone(),
    };
    let title = todo.get_summary().unwrap_or("").to_string();
    let description = todo.get_description().map(|s| s.to_string());

    let status = match todo
        .property_value("STATUS")
        .map(|s| s.to_ascii_uppercase())
        .as_deref()
    {
        Some("IN-PROCESS") => TaskStatus::InProgress,
        Some("COMPLETED") => TaskStatus::Completed,
        Some("CANCELLED") => TaskStatus::Cancelled,
        _ => TaskStatus::Open,
    };
    let priority = match todo
        .property_value("PRIORITY")
        .and_then(|s| s.parse::<u8>().ok())
    {
        Some(p) if p <= 3 => TaskPriority::High,
        Some(p) if p >= 7 => TaskPriority::Low,
        _ => TaskPriority::Medium,
    };

    let dtstart = read_task_dt(todo, "DTSTART");
    // The RAW start, before the midnight sentinel: a span carrier beside it is
    // proof the 00:00 was chosen rather than a server's way of writing a plain
    // day, and a night-shift block deserves to survive that.
    let raw_start = raw_local_time(dtstart.clone());
    let (scheduled_date, scheduled_time) = local_date_time(dtstart);
    let (deadline_date, deadline_time) = local_date_time(read_task_dt(todo, "DUE"));
    let scheduled_end_time = read_planned_end(todo, raw_start);
    let scheduled_time = match (scheduled_time, scheduled_end_time) {
        (None, Some(_)) => raw_start,
        (start, _) => start,
    };
    let completed_at = todo.property_value("COMPLETED").and_then(parse_compact_utc);
    let created_at = todo
        .property_value("CREATED")
        .and_then(parse_compact_utc)
        .or_else(|| todo.property_value("DTSTAMP").and_then(parse_compact_utc))
        .unwrap_or_else(Utc::now);
    let updated_at = todo
        .property_value("LAST-MODIFIED")
        .and_then(parse_compact_utc)
        .or_else(|| todo.property_value("DTSTAMP").and_then(parse_compact_utc))
        .unwrap_or(created_at);

    // Subtask link: RELATED-TO carries the PARENT's bare UID (a missing
    // RELTYPE parameter defaults to PARENT per RFC 5545 §3.2.15;
    // CHILD/SIBLING entries are other clients' bookkeeping and are
    // ignored). The bare UID is rewritten to the fetched set's composite
    // `{href}|{uid}` id by `resolve_parent_ids` once the whole set is
    // known — a raw `map_todo` result is NOT directly comparable to task
    // ids yet.
    //
    // The link is scanned from the RAW iCalendar text when the caller has
    // it: icalendar 0.16.17 files RELATED-TO into its single-value
    // property map (the property is missing from the parser's multi
    // list), so of several RELATED-TO lines — RFC 5545 allows any number,
    // and clients like jtx Board write reciprocal RELTYPE=CHILD entries
    // next to the parent link — only the LAST survives parsing. Reading
    // the parsed component would flatten such tasks order-dependently,
    // and the next Aperio edit would then regenerate the VTODO without
    // the link, deleting it from the server. The parsed-property fallback
    // below only serves callers without the raw text.
    let parent_uid = raw
        .and_then(|text| parent_uid_from_raw(text, &uid_raw))
        .unwrap_or_else(|| {
            todo.properties()
                .get("RELATED-TO")
                .filter(|p| {
                    related_to_is_parent(
                        p.params()
                            .iter()
                            .find(|(k, _)| k.eq_ignore_ascii_case("RELTYPE"))
                            .map(|(_, v)| v.value()),
                    )
                })
                .map(|p| p.value().to_string())
        })
        .filter(|uid| !uid.is_empty());

    // DESIGN §9.12: a plain scheduled rule comes from RRULE; the on-demand
    // axes / resurface_date / series_id come from the X-property and
    // override it (the bag's recurrence is authoritative when present).
    let mut recurrence = todo
        .property_value("RRULE")
        .and_then(rrule_to_task_recurrence);
    let mut resurface_date = None;
    let mut moved_from = MovedFrom::default();
    let mut series_id = None;
    let mut effort = cal_core::TaskEffort::default();
    let mut deadline_reminder_days = None;
    if let Some(extras) = todo
        .property_value("X-APERIO-EXTRAS")
        .and_then(decode_payload)
    {
        apply_task_extras(
            &extras,
            &mut recurrence,
            &mut resurface_date,
            &mut series_id,
            &mut effort,
            &mut deadline_reminder_days,
            &mut moved_from,
        );
    }

    Some(Task {
        left_out: Vec::new(),
        pending: None,
        was: None,
        original_left_in: None,
        assignees: Vec::new(),
        id: uid,
        list_id: list_id.to_string(),
        title,
        description,
        status,
        priority,
        effort,
        scheduled_date,
        scheduled_time,
        scheduled_end_time,
        deadline_date,
        deadline_time,
        deadline_reminder_days,
        recurrence,
        parent_id: parent_uid,
        section_id: None,
        color_label: None,
        reminders: Vec::new(),
        sound: None,
        created_at,
        updated_at,
        completed_at,
        etag: None,
        resurface_date,
        moved_from,
        series_id,
    })
}

/// DTSTART or DUE as a typed value, falling back to the layouts servers emit
/// when the property is not strictly conformant.
///
/// The typed reader is the one that understands the `TZID` parameter, so it
/// goes first. It also insists on `VALUE=DATE` before it will read `20260520`
/// as a date — correct per RFC 5545, and not what every server sends. A bare
/// date with no parameter is common enough in the wild (it is what one of this
/// module's own fixtures carries) that refusing it would re-open the bug this
/// function exists to close, one shape further along.
fn read_task_dt(todo: &Todo, prop: &str) -> Option<DatePerhapsTime> {
    if let Some(typed) = match prop {
        "DTSTART" => todo.get_start(),
        "DUE" => todo.get_due(),
        _ => None,
    } {
        return Some(typed);
    }
    let raw = todo.property_value(prop)?;
    if let Ok(date) = NaiveDate::parse_from_str(raw, "%Y%m%d") {
        return Some(DatePerhapsTime::Date(date));
    }
    if let Ok(naive) = NaiveDateTime::parse_from_str(raw, "%Y%m%dT%H%M%SZ") {
        return Some(DatePerhapsTime::DateTime(CalendarDateTime::Utc(
            Utc.from_utc_datetime(&naive),
        )));
    }
    // A naive DATE-TIME. Its zone, if the property names one, rides the TZID
    // parameter rather than the value — which is exactly the case the old
    // string parser could not see.
    let naive = NaiveDateTime::parse_from_str(raw, "%Y%m%dT%H%M%S").ok()?;
    match todo
        .properties()
        .get(prop)
        .and_then(|p| p.params().get("TZID"))
        .map(|p| p.value().to_string())
    {
        Some(tzid) => Some(DatePerhapsTime::DateTime(CalendarDateTime::WithTimezone {
            date_time: naive,
            tzid,
        })),
        None => Some(DatePerhapsTime::DateTime(CalendarDateTime::Floating(naive))),
    }
}

/// An iCalendar DTSTART / DUE value as cal-core stores it: a calendar date
/// plus an optional LOCAL wall-clock time.
///
/// It takes the typed `DatePerhapsTime` the icalendar crate parses (the same
/// shape the event path resolves in `mapping.rs`) rather than re-reading the
/// raw string, because the string alone cannot answer the question. RFC 5545
/// gives a DATE-TIME three forms — UTC with a `Z`, zoned via a `TZID`
/// PARAMETER, and floating — and the old string parser recognised exactly two
/// literal layouts, `YYYYMMDD` and `YYYYMMDDTHHMMSSZ`. Everything else fell
/// through to "no date at all": a VTODO written by Thunderbird, Tasks.org or
/// iCloud as `DUE;TZID=Europe/Berlin:20260812T090000` did not merely lose its
/// time in Aperio, it lost its DAY and showed up undated.
///
/// All three forms land on the same answer, the local wall clock, because that
/// is what `Task.scheduled_time` / `deadline_time` mean everywhere else in the
/// app (the reminder engine reads them back through `Local`). A zoned value is
/// resolved in its own zone and then converted; a floating one is already local
/// by definition and is taken verbatim.
///
/// A DATE value yields no time — that is iCalendar's all-day shape, and the
/// absence of a time is how Aperio says the same thing.
///
/// A time of exactly 00:00 reads as "no time". Aperio no longer WRITES a
/// synthetic midnight (see `apply_task_dates`), but plenty of servers and
/// clients still emit `DTSTART:…T000000` for what a user meant as a plain day,
/// and taking that literally puts a chip at midnight in the hour grid and
/// announces it there. The cost is that a task deliberately scheduled at
/// midnight reads back as scheduled for the day — and a block starting at
/// midnight keeps its span, because a DURATION beside it says the start was
/// real.
fn local_date_time(value: Option<DatePerhapsTime>) -> (Option<NaiveDate>, Option<NaiveTime>) {
    let Some(value) = value else {
        return (None, None);
    };
    let local: NaiveDateTime = match value {
        DatePerhapsTime::Date(d) => return (Some(d), None),
        DatePerhapsTime::DateTime(CalendarDateTime::Utc(instant)) => {
            instant.with_timezone(&Local).naive_local()
        }
        DatePerhapsTime::DateTime(CalendarDateTime::WithTimezone { date_time, tzid }) => {
            match resolve_in_zone(date_time, &tzid) {
                Some(instant) => instant.with_timezone(&Local).naive_local(),
                // An unknown TZID must not cost the DAY. Reading the value as
                // local wall-clock keeps the date and is at worst an
                // offset-sized error on the time.
                None => date_time,
            }
        }
        DatePerhapsTime::DateTime(CalendarDateTime::Floating(naive)) => naive,
    };
    let time = local.time();
    if time == NaiveTime::from_hms_opt(0, 0, 0).expect("00:00 is a valid time") {
        (Some(local.date()), None)
    } else {
        (Some(local.date()), Some(time))
    }
}

/// The end of a task's planned block, from whichever of the two carriers the
/// VTODO uses.
///
/// RFC 5545 says a VTODO's span is `DTSTART`..`DUE`, or `DTSTART` plus
/// `DURATION` — and that DUE and DURATION are mutually exclusive. Aperio
/// already spends DUE on the DEADLINE, which is a different question ("by
/// when") from the block ("while"), so the two cannot both live in the
/// standard slots. DURATION carries it where there is no deadline in the way,
/// which is the common case and the one Thunderbird draws as a real block;
/// where a deadline occupies DUE, an X- property carries it instead. Both are
/// read, whichever a server hands back.
fn read_planned_end(todo: &Todo, start: Option<NaiveTime>) -> Option<NaiveTime> {
    let start = start?;
    let end = match todo.property_value("DURATION").and_then(parse_iso_duration) {
        Some(span) => {
            // chrono hands back the wrapped SECONDS, not a flag: non-zero
            // means the span left the day.
            let (end, wrapped_secs) = start.overflowing_add_signed(span);
            // A span that runs past midnight is one this model cannot hold. The
            // overflow flag is the only thing that says so: without it P1DT2H
            // came back as a tidy-looking two-hour block, drawn and announced
            // as if the user had planned one.
            if wrapped_secs != 0 {
                return None;
            }
            end
        }
        None => {
            let raw = todo.property_value(X_SCHEDULED_END)?;
            NaiveTime::parse_from_str(raw, "%H%M%S").ok()?
        }
    };
    (end > start).then_some(end)
}

/// An iCalendar DURATION as a chrono span. Only the shapes a task block can
/// have are accepted — hours, minutes, seconds, no weeks and no negative sign,
/// since a block that runs backwards is not one. A whole-day component is
/// parsed so the caller can see the span and reject it; a day is longer than
/// any block this model holds.
fn parse_iso_duration(raw: &str) -> Option<chrono::TimeDelta> {
    let rest = raw.strip_prefix('P')?;
    let (date_part, time_part) = match rest.split_once('T') {
        Some((d, t)) => (d, Some(t)),
        None => (rest, None),
    };
    let mut seconds: i64 = 0;
    let mut digits = String::new();
    for ch in date_part.chars() {
        match ch {
            '0'..='9' => digits.push(ch),
            'D' => seconds += digits.parse::<i64>().ok()? * 86_400,
            // Weeks (and anything else) describe a span no single day can hold.
            _ => return None,
        }
        if !ch.is_ascii_digit() {
            digits.clear();
        }
    }
    if let Some(time_part) = time_part {
        for ch in time_part.chars() {
            match ch {
                '0'..='9' => digits.push(ch),
                'H' => seconds += digits.parse::<i64>().ok()? * 3_600,
                'M' => seconds += digits.parse::<i64>().ok()? * 60,
                'S' => seconds += digits.parse::<i64>().ok()?,
                _ => return None,
            }
            if !ch.is_ascii_digit() {
                digits.clear();
            }
        }
    }
    (seconds > 0).then(|| chrono::TimeDelta::seconds(seconds))
}

/// Where a planned end goes when DUE is already spoken for by the deadline.
const X_SCHEDULED_END: &str = "X-APERIO-SCHEDULED-END";

/// Write DTSTART and DUE for a task.
///
/// A time is emitted FLOATING — `20260812T090000`, no `Z`, no `TZID`. That is
/// not a shortcut, it is the only honest encoding of what cal-core holds: a
/// naive wall-clock time with no zone attached. The old code declared that time
/// to be UTC, so a task set to 09:00 in Berlin reached every other client as
/// 11:00; Aperio agreed with itself only because it made the same mistake in
/// reverse when reading. Floating means "09:00 wherever you are", which is what
/// the user chose, and it needs no VTIMEZONE — a TZID that no VTIMEZONE defines
/// is the shape iCloud has already been seen to drop on the floor.
///
/// The two properties keep their OWN value types, which for a task that has a
/// scheduled time and a whole-day deadline (or the reverse) deviates from RFC
/// 5545 §3.8.2.3 — DUE "MUST be the same as the DTSTART property".
///
/// Matching them was tried and reverted, because the only value available for
/// the property that has no time is midnight, and midnight means opposite
/// things on the two ends. On DTSTART it reads as "from the start of the day",
/// which is harmless. On DUE it reads as "due at 00:00", which every other
/// client renders as due a whole day earlier than the user wrote — silently,
/// and invisibly from inside Aperio, which closed its own loop through the
/// midnight sentinel. A technical deviation that servers have tolerated since
/// before this branch is the smaller harm than telling Thunderbird, Nextcloud
/// and Apple Reminders that a deadline is a day sooner than it is.
fn apply_task_dates(
    todo: &mut Todo,
    scheduled_date: Option<NaiveDate>,
    scheduled_time: Option<NaiveTime>,
    scheduled_end_time: Option<NaiveTime>,
    deadline_date: Option<NaiveDate>,
    deadline_time: Option<NaiveTime>,
) {
    // Each property says what it actually is: a DATE when the user gave no
    // time, a floating DATE-TIME when they did.
    let value_for = |date: NaiveDate, time: Option<NaiveTime>| -> DatePerhapsTime {
        match time {
            Some(at) => DatePerhapsTime::DateTime(CalendarDateTime::Floating(date.and_time(at))),
            None => DatePerhapsTime::Date(date),
        }
    };
    if let Some(date) = scheduled_date {
        let value = value_for(date, scheduled_time);
        todo.append_property(value.to_property("DTSTART"));
    }
    if let Some(date) = deadline_date {
        todo.due(value_for(date, deadline_time));
    }
    // The block's end. DURATION is the standard carrier and the one other
    // clients understand, but RFC 5545 §3.8.2.3 forbids it beside DUE — so a
    // task that also has a deadline hands the end to an X- property instead of
    // emitting something no server should accept.
    if let (Some(start), Some(end)) = (scheduled_time, scheduled_end_time) {
        if end > start {
            let minutes = (end - start).num_minutes();
            if deadline_date.is_none() {
                todo.add_property("DURATION", format!("PT{minutes}M"));
            } else {
                todo.add_property(X_SCHEDULED_END, end.format("%H%M%S").to_string());
            }
        }
    }
}

/// The local time of a DTSTART/DUE value, midnight included.
///
/// `local_date_time` folds 00:00 into "no time"; this is the same conversion
/// without that step, for the one caller that can tell a deliberate midnight
/// apart — a span carrier sitting beside it.
fn raw_local_time(value: Option<DatePerhapsTime>) -> Option<NaiveTime> {
    match value? {
        DatePerhapsTime::Date(_) => None,
        DatePerhapsTime::DateTime(CalendarDateTime::Utc(instant)) => {
            Some(instant.with_timezone(&Local).naive_local().time())
        }
        DatePerhapsTime::DateTime(CalendarDateTime::WithTimezone { date_time, tzid }) => {
            Some(match resolve_in_zone(date_time, &tzid) {
                Some(instant) => instant.with_timezone(&Local).naive_local().time(),
                None => date_time.time(),
            })
        }
        DatePerhapsTime::DateTime(CalendarDateTime::Floating(naive)) => Some(naive.time()),
    }
}

/// A naive wall-clock time read in a named IANA zone. `None` for a name the
/// core does not know (`cal_core::zone_of`: any ASCII case, links followed;
/// Windows-style names and a server's inventions are unknown) and for a
/// local time the zone skips or shows twice (`WallPolicy::Strict`).
fn resolve_in_zone(naive: NaiveDateTime, tzid: &str) -> Option<DateTime<Utc>> {
    cal_core::zone_of(tzid)?.to_utc(naive, cal_core::WallPolicy::Strict)
}

fn parse_compact_utc(s: &str) -> Option<DateTime<Utc>> {
    if let Ok(dt) = chrono::NaiveDateTime::parse_from_str(s, "%Y%m%dT%H%M%SZ") {
        return Some(Utc.from_utc_datetime(&dt));
    }
    chrono::DateTime::parse_from_rfc3339(s)
        .ok()
        .map(|dt| dt.with_timezone(&Utc))
}

async fn propfind(
    client: &Client,
    url: &Url,
    body: &'static str,
    credentials: &Credentials,
    depth: u8,
) -> CaldavResult<Vec<ResponseEntry>> {
    let method = Method::from_bytes(b"PROPFIND").expect("PROPFIND");
    let mut headers = auth_header(credentials)?;
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_static("application/xml; charset=utf-8"),
    );
    headers.insert(
        HeaderName::from_static("depth"),
        HeaderValue::from_str(&depth.to_string()).expect("digit"),
    );
    let response = client
        .request(method, url.clone())
        .headers(headers)
        .body(body)
        .send_retrying()
        .await?;
    let status = response.status();
    if status != StatusCode::from_u16(207).unwrap() && !status.is_success() {
        return Err(crate::http::read_failure(response).await);
    }
    let text = response.text().await?;
    parse_multistatus(&text)
}

fn resource_url(list_url: &Url, uid: &str) -> CaldavResult<Url> {
    let slug = format!("{}.ics", urlencoding(uid));
    list_url.join(&slug).map_err(Into::into)
}

/// `uid → task id` lookup over mapped tasks, for resolving the bare
/// parent UIDs a `RELATED-TO` property carries into the composite
/// `{href}|{uid}` ids the rest of the app compares against.
pub fn uid_index(tasks: &[Task]) -> std::collections::HashMap<String, String> {
    tasks
        .iter()
        .map(|t| {
            let (_, uid) = decode_id(&t.id);
            (uid.to_string(), t.id.clone())
        })
        .collect()
}

/// True when at least one task's `parent_id` (a bare UID fresh out of
/// `map_todo`) has no entry in `index` — i.e. the parent lives outside
/// the mapped set and resolving needs a wider index.
pub fn any_unresolved_parent(
    tasks: &[Task],
    index: &std::collections::HashMap<String, String>,
) -> bool {
    tasks.iter().any(|t| {
        t.parent_id
            .as_ref()
            .is_some_and(|uid| !index.contains_key(uid))
    })
}

/// Rewrite the bare parent UIDs `map_todo` leaves in `parent_id` into
/// the composite ids from `index`, so a subtask's `parent_id` matches
/// its parent's `Task.id` exactly. A UID with no entry (parent deleted
/// or a dangling RELATED-TO) and a self-reference (malformed VTODO —
/// keeping it would send the UI's tree walk in a circle) both clear to
/// `None`.
pub fn resolve_parent_ids(tasks: &mut [Task], index: &std::collections::HashMap<String, String>) {
    for task in tasks.iter_mut() {
        let Some(uid) = task.parent_id.take() else {
            continue;
        };
        match index.get(&uid) {
            Some(id) if *id != task.id => task.parent_id = Some(id.clone()),
            _ => {}
        }
    }
}

/// Unfold RFC 5545 §3.1 line continuations: a line break followed by a
/// space or tab continues the previous line. Handles CRLF and bare-LF
/// input (servers emit both).
fn unfold_ical(raw: &str) -> String {
    raw.replace("\r\n ", "")
        .replace("\r\n\t", "")
        .replace("\n ", "")
        .replace("\n\t", "")
}

/// Split one unfolded content line into its `name[;params]` head and its
/// value, honouring quoted parameter values (a `:` inside `"…"` is not
/// the separator).
fn split_property_line(line: &str) -> Option<(&str, &str)> {
    let mut in_quotes = false;
    for (i, ch) in line.char_indices() {
        match ch {
            '"' => in_quotes = !in_quotes,
            ':' if !in_quotes => return Some((&line[..i], &line[i + 1..])),
            _ => {}
        }
    }
    None
}

/// Whether a RELATED-TO's RELTYPE value means "this names my parent".
/// `None` (no parameter) defaults to PARENT per RFC 5545 §3.2.15; the
/// compare is case-insensitive and tolerates a quoted value.
fn related_to_is_parent(reltype: Option<&str>) -> bool {
    match reltype {
        None => true,
        Some(v) => v.trim_matches('"').eq_ignore_ascii_case("PARENT"),
    }
}

/// Scan the raw iCalendar text for the parent UID of the VTODO carrying
/// `uid`. Returns `None` when no VTODO block with that UID exists in the
/// text (caller falls back to the parsed component), `Some(None)` when
/// the block exists but has no parent-typed RELATED-TO, and
/// `Some(Some(parent_uid))` for the first parent link.
///
/// This exists because icalendar 0.16.17 keeps only ONE RELATED-TO per
/// component (last line wins — the property is missing from its
/// multi-property list), while RFC 5545 allows several and real clients
/// write reciprocal RELTYPE=CHILD entries next to the parent link.
/// Names and parameter keys compare case-insensitively (RFC 5545 §2).
fn parent_uid_from_raw(raw: &str, uid: &str) -> Option<Option<String>> {
    let unfolded = unfold_ical(raw);
    let mut in_vtodo = false;
    let mut block_uid: Option<String> = None;
    let mut block_parent: Option<String> = None;
    for line in unfolded.lines() {
        let line = line.trim_end_matches('\r');
        if line.eq_ignore_ascii_case("BEGIN:VTODO") {
            in_vtodo = true;
            block_uid = None;
            block_parent = None;
            continue;
        }
        if line.eq_ignore_ascii_case("END:VTODO") {
            if in_vtodo && block_uid.as_deref() == Some(uid) {
                return Some(block_parent);
            }
            in_vtodo = false;
            continue;
        }
        if !in_vtodo {
            continue;
        }
        let Some((head, value)) = split_property_line(line) else {
            continue;
        };
        let mut parts = head.split(';');
        let name = parts.next().unwrap_or("");
        if name.eq_ignore_ascii_case("UID") {
            block_uid = Some(value.trim().to_string());
        } else if name.eq_ignore_ascii_case("RELATED-TO") && block_parent.is_none() {
            let reltype = parts
                .filter_map(|param| param.split_once('='))
                .find(|(k, _)| k.trim().eq_ignore_ascii_case("RELTYPE"))
                .map(|(_, v)| v);
            if related_to_is_parent(reltype) {
                let value = value.trim();
                if !value.is_empty() {
                    block_parent = Some(value.to_string());
                }
            }
        }
    }
    None
}

/// Resolve the absolute URL of the VTODO resource. Prefers the
/// server-provided href encoded into the id by `map_todo`; falls back
/// to the legacy `{list}/{uid}.ics` shape for tasks that haven't been
/// refetched since the bug fix.
fn resource_url_for_task(list_url: &Url, task_id: &str) -> CaldavResult<Url> {
    let (href, uid) = decode_id(task_id);
    if let Some(href) = href {
        // `Url::join` resolves both absolute-path-only ("/calendars/…")
        // and absolute-URL hrefs against the list base, so this works
        // regardless of how the server formatted its href.
        return list_url.join(href).map_err(Into::into);
    }
    resource_url(list_url, uid)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{AuthKind, CaldavAccountConfig};
    use mockito::Server;

    fn creds(server_url: &str) -> Credentials {
        Credentials::new(
            CaldavAccountConfig {
                server_url: server_url.into(),
                username: "alice".into(),
                auth_kind: AuthKind::Basic,
            },
            "hunter2".into(),
        )
    }

    fn client() -> Client {
        Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap()
    }

    fn sample_new_task() -> NewTask {
        NewTask {
            keep_what_landed: false,
            assignees: Vec::new(),
            title: "Buy milk".into(),
            description: None,
            status: TaskStatus::Open,
            priority: TaskPriority::Medium,
            effort: cal_core::TaskEffort::Medium,
            deadline_reminder_days: None,
            scheduled_date: Some(NaiveDate::from_ymd_opt(2026, 5, 20).unwrap()),
            scheduled_time: None,
            scheduled_end_time: None,
            deadline_date: None,
            deadline_time: None,
            recurrence: None,
            parent_id: None,
            section_id: None,
            color_label: None,
            reminders: Vec::new(),
            sound: None,
            resurface_date: None,
            moved_from: Default::default(),
            series_id: None,
            key: None,
        }
    }

    #[tokio::test]
    async fn list_task_lists_keeps_only_vtodo_capable() {
        let body = r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:response>
    <d:href>/calendars/alice/tasks/</d:href>
    <d:propstat><d:prop>
      <d:displayname>Tasks</d:displayname>
      <d:resourcetype><d:collection/><c:calendar/></d:resourcetype>
      <c:supported-calendar-component-set>
        <c:comp name="VTODO"/>
      </c:supported-calendar-component-set>
    </d:prop></d:propstat>
  </d:response>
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
        let mut server = Server::new_async().await;
        let _m = server
            .mock("PROPFIND", "/calendars/alice/")
            .with_status(207)
            .with_body(body)
            .create_async()
            .await;
        let home = Url::parse(&format!("{}/calendars/alice/", server.url())).unwrap();
        let lists = list_task_lists(&client(), &home, &creds(&server.url()))
            .await
            .unwrap();
        assert_eq!(lists.len(), 1);
        assert_eq!(lists[0].name, "Tasks");
    }

    #[tokio::test]
    async fn get_tasks_returns_mapped_vtodos() {
        let body = r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:response>
    <d:href>/calendars/alice/tasks/t1.ics</d:href>
    <d:propstat><d:prop>
      <d:getetag>"todo-1"</d:getetag>
      <c:calendar-data>BEGIN:VCALENDAR
VERSION:2.0
PRODID:-//test//EN
BEGIN:VTODO
UID:todo-1@aperio
SUMMARY:Buy milk
STATUS:NEEDS-ACTION
PRIORITY:5
DTSTART:20260520
END:VTODO
END:VCALENDAR</c:calendar-data>
    </d:prop></d:propstat>
  </d:response>
</d:multistatus>"#;
        let mut server = Server::new_async().await;
        let _m = server
            .mock("REPORT", "/calendars/alice/tasks/")
            .with_status(207)
            .with_body(body)
            .create_async()
            .await;
        let url = Url::parse(&format!("{}/calendars/alice/tasks/", server.url())).unwrap();
        let tasks = get_tasks(&client(), &url, &creds(&server.url()))
            .await
            .unwrap();
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].title, "Buy milk");
        assert!(matches!(tasks[0].status, TaskStatus::Open));
        assert!(matches!(tasks[0].priority, TaskPriority::Medium));
        assert_eq!(
            tasks[0].scheduled_date,
            Some(NaiveDate::from_ymd_opt(2026, 5, 20).unwrap())
        );
        assert_eq!(tasks[0].etag.as_deref(), Some("\"todo-1\""));
    }

    #[tokio::test]
    async fn get_tasks_resolves_related_to_into_the_parents_composite_id() {
        let body = r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:response>
    <d:href>/calendars/alice/tasks/p.ics</d:href>
    <d:propstat><d:prop>
      <d:getetag>"p"</d:getetag>
      <c:calendar-data>BEGIN:VCALENDAR
VERSION:2.0
PRODID:-//test//EN
BEGIN:VTODO
UID:parent-1@aperio
SUMMARY:Parent
STATUS:NEEDS-ACTION
END:VTODO
END:VCALENDAR</c:calendar-data>
    </d:prop></d:propstat>
  </d:response>
  <d:response>
    <d:href>/calendars/alice/tasks/c.ics</d:href>
    <d:propstat><d:prop>
      <d:getetag>"c"</d:getetag>
      <c:calendar-data>BEGIN:VCALENDAR
VERSION:2.0
PRODID:-//test//EN
BEGIN:VTODO
UID:child-1@aperio
SUMMARY:Child
STATUS:NEEDS-ACTION
RELATED-TO:parent-1@aperio
END:VTODO
END:VCALENDAR</c:calendar-data>
    </d:prop></d:propstat>
  </d:response>
</d:multistatus>"#;
        let mut server = Server::new_async().await;
        let _m = server
            .mock("REPORT", "/calendars/alice/tasks/")
            .with_status(207)
            .with_body(body)
            .create_async()
            .await;
        let url = Url::parse(&format!("{}/calendars/alice/tasks/", server.url())).unwrap();
        let tasks = get_tasks(&client(), &url, &creds(&server.url()))
            .await
            .unwrap();
        // The bare RELATED-TO UID resolves to the parent's full
        // `{href}|{uid}` id, so the subtask groups under it everywhere
        // task ids are compared.
        let child = tasks.iter().find(|t| t.title == "Child").unwrap();
        assert_eq!(
            child.parent_id.as_deref(),
            Some("/calendars/alice/tasks/p.ics|parent-1@aperio"),
        );
        let parent = tasks.iter().find(|t| t.title == "Parent").unwrap();
        assert_eq!(parent.parent_id, None);
    }

    /// Parse a one-VTODO calendar exactly like the read path does and map
    /// it. `extra_lines` lets a test inject e.g. a RELATED-TO property
    /// (include the trailing newline).
    fn mapped_task(uid: &str, extra_lines: &str, href: &str) -> Task {
        let body = format!(
            "BEGIN:VCALENDAR\nVERSION:2.0\nPRODID:-//test//EN\nBEGIN:VTODO\nUID:{uid}\nSUMMARY:x\nSTATUS:NEEDS-ACTION\n{extra_lines}END:VTODO\nEND:VCALENDAR",
        );
        let parsed = body.parse::<ICalendar>().expect("valid ical");
        let todo = parsed
            .components
            .iter()
            .find_map(|c| match c {
                icalendar::CalendarComponent::Todo(t) => Some(t),
                _ => None,
            })
            .expect("has a VTODO");
        map_todo(todo, "list", Some(href), Some(&body)).expect("maps")
    }

    #[test]
    fn map_todo_reads_only_parent_typed_related_to() {
        // Parameter-less RELATED-TO defaults to RELTYPE=PARENT → captured
        // as the (unresolved) bare parent UID.
        let plain = mapped_task("c@x", "RELATED-TO:p@x\n", "/cal/c.ics");
        assert_eq!(plain.parent_id.as_deref(), Some("p@x"));
        // An explicit PARENT (any case, quoted or not) is the same link.
        let explicit = mapped_task("c@x", "RELATED-TO;RELTYPE=parent:p@x\n", "/cal/c.ics");
        assert_eq!(explicit.parent_id.as_deref(), Some("p@x"));
        let quoted = mapped_task("c@x", "RELATED-TO;RELTYPE=\"PARENT\":p@x\n", "/cal/c.ics");
        assert_eq!(quoted.parent_id.as_deref(), Some("p@x"));
        // CHILD/SIBLING relations are other clients' bookkeeping, not a
        // parent link — regardless of the parameter key's case (RFC 5545
        // names are case-insensitive; some emitters lowercase them).
        let child_typed = mapped_task("c@x", "RELATED-TO;RELTYPE=CHILD:p@x\n", "/cal/c.ics");
        assert_eq!(child_typed.parent_id, None);
        let lowercase = mapped_task("c@x", "RELATED-TO;reltype=CHILD:p@x\n", "/cal/c.ics");
        assert_eq!(lowercase.parent_id, None);
    }

    #[test]
    fn map_todo_survives_multiple_related_to_lines() {
        // RFC 5545 allows several RELATED-TO per component; clients like
        // jtx Board keep reciprocal RELTYPE=CHILD bookkeeping next to the
        // parent link. icalendar 0.16.17 only keeps the LAST parsed line,
        // so the raw-text scan must find the parent REGARDLESS of order —
        // before it, a trailing CHILD line flattened the task and the next
        // Aperio edit deleted the parent link from the server.
        let child_last = mapped_task(
            "c@x",
            "RELATED-TO:p@x\nRELATED-TO;RELTYPE=CHILD:kid@x\n",
            "/cal/c.ics",
        );
        assert_eq!(child_last.parent_id.as_deref(), Some("p@x"));
        let child_first = mapped_task(
            "c@x",
            "RELATED-TO;RELTYPE=CHILD:kid@x\nRELATED-TO:p@x\n",
            "/cal/c.ics",
        );
        assert_eq!(child_first.parent_id.as_deref(), Some("p@x"));
        // Only CHILD entries ⇒ no parent.
        let only_child = mapped_task(
            "c@x",
            "RELATED-TO;RELTYPE=CHILD:kid@x\nRELATED-TO;RELTYPE=CHILD:kid2@x\n",
            "/cal/c.ics",
        );
        assert_eq!(only_child.parent_id, None);
    }

    #[test]
    fn parent_uid_from_raw_unfolds_continuation_lines() {
        // RFC 5545 §3.1 folds long lines with CRLF + space; the raw scan
        // must see the logical line, not the physical fragments.
        let raw = "BEGIN:VCALENDAR\r\nBEGIN:VTODO\r\nUID:c@x\r\nRELATED-TO:very-long-\r\n parent-uid@x\r\nEND:VTODO\r\nEND:VCALENDAR";
        assert_eq!(
            parent_uid_from_raw(raw, "c@x"),
            Some(Some("very-long-parent-uid@x".into())),
        );
        // Unknown UID ⇒ outer None (caller falls back to the parsed
        // component); block without a parent link ⇒ Some(None).
        assert_eq!(parent_uid_from_raw(raw, "other@x"), None);
        let flat = "BEGIN:VTODO\nUID:c@x\nSUMMARY:x\nEND:VTODO";
        assert_eq!(parent_uid_from_raw(flat, "c@x"), Some(None));
    }

    #[test]
    fn resolve_parent_ids_maps_dangling_and_self_references_to_none() {
        // Resolvable: the child's bare UID becomes the parent's composite id.
        let parent = mapped_task("p@x", "", "/cal/p.ics");
        let child = mapped_task("c@x", "RELATED-TO:p@x\n", "/cal/c.ics");
        let mut tasks = vec![parent, child];
        let index = uid_index(&tasks);
        assert!(!any_unresolved_parent(&tasks, &index));
        resolve_parent_ids(&mut tasks, &index);
        assert_eq!(tasks[1].parent_id.as_deref(), Some("/cal/p.ics|p@x"));

        // Dangling: the referenced UID isn't in the set → flagged for the
        // delta path's wider lookup, cleared on resolve.
        let mut dangling = vec![mapped_task("c@x", "RELATED-TO:gone@x\n", "/cal/c.ics")];
        let index = uid_index(&dangling);
        assert!(any_unresolved_parent(&dangling, &index));
        resolve_parent_ids(&mut dangling, &index);
        assert_eq!(dangling[0].parent_id, None);

        // Self-reference: a malformed VTODO naming itself must not produce
        // a task that is its own parent (the UI's tree walk would cycle).
        let mut selfy = vec![mapped_task("s@x", "RELATED-TO:s@x\n", "/cal/s.ics")];
        let index = uid_index(&selfy);
        resolve_parent_ids(&mut selfy, &index);
        assert_eq!(selfy[0].parent_id, None);
    }

    #[test]
    fn build_vtodo_completed_carries_the_completion_instant() {
        // STATUS:COMPLETED alone is a shape Apple's own clients never write
        // (EventKit keys completion on the date); a server normalizing it
        // could silently reopen the task. The body builder must emit the
        // COMPLETED property whenever a completion instant is supplied.
        let mut new = sample_new_task();
        new.status = TaskStatus::Completed;
        let body = build_vtodo_body("uid-done", &new, Some(Utc::now()), None);
        assert!(body.contains("STATUS:COMPLETED"), "got:\n{body}");
        assert!(body.contains("COMPLETED:"), "got:\n{body}");
    }

    #[tokio::test]
    async fn create_task_completed_stamps_completed_at() {
        // The create path supplies that instant itself (NewTask carries
        // none) and reports it on the returned Task, so later edits keep
        // re-uploading the COMPLETED property instead of stripping it.
        let mut server = Server::new_async().await;
        let m = server
            .mock(
                "PUT",
                mockito::Matcher::Regex(r"^/calendars/alice/tasks/.+\.ics$".into()),
            )
            .match_body(mockito::Matcher::Regex(r"COMPLETED:\d{8}T\d{6}Z".into()))
            .with_status(201)
            .with_header("etag", "\"done\"")
            .create_async()
            .await;
        let url = Url::parse(&format!("{}/calendars/alice/tasks/", server.url())).unwrap();
        let mut new = sample_new_task();
        new.status = TaskStatus::Completed;
        let created = create_task(&client(), &url, new, &creds(&server.url()))
            .await
            .unwrap();
        m.assert_async().await;
        assert_eq!(created.status, TaskStatus::Completed);
        assert!(created.completed_at.is_some());
    }

    #[test]
    fn build_vtodo_emits_related_to_with_the_bare_parent_uid() {
        let mut new = sample_new_task();
        // The caller hands us the parent's COMPOSITE id; the wire property
        // must carry only the UID so other clients can resolve it.
        new.parent_id = Some("/calendars/alice/tasks/p.ics|parent-1@aperio".into());
        let body = build_vtodo_body("uid-child", &new, None, None);
        assert!(
            body.contains("RELATED-TO:parent-1@aperio"),
            "VTODO must carry the bare parent UID, got:\n{body}",
        );
        // No parent ⇒ no property (also how an update removes the link,
        // since the whole VTODO is regenerated).
        let mut flat = sample_new_task();
        flat.parent_id = None;
        let body = build_vtodo_body("uid-flat", &flat, None, None);
        assert!(!body.contains("RELATED-TO"), "got:\n{body}");
    }

    #[tokio::test]
    async fn get_tasks_keeps_the_day_of_a_zoned_vtodo() {
        // What Thunderbird, Tasks.org and Nextcloud write when a task has a
        // time: the value is a naive wall clock and the zone rides a TZID
        // PARAMETER. The old parser matched the value against two literal
        // layouts, neither of which this is, so the task arrived with NO date
        // and sat in the backlog as if it had never been planned.
        let body = r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:response>
    <d:href>/calendars/alice/tasks/zoned.ics</d:href>
    <d:propstat><d:prop>
      <d:getetag>"zoned-1"</d:getetag>
      <c:calendar-data>BEGIN:VCALENDAR
VERSION:2.0
PRODID:-//test//EN
BEGIN:VTODO
UID:zoned@aperio
SUMMARY:Take pills
STATUS:NEEDS-ACTION
DTSTART;TZID=Europe/Berlin:20260812T120000
DUE;TZID=Europe/Berlin:20260812T180000
END:VTODO
END:VCALENDAR</c:calendar-data>
    </d:prop></d:propstat>
  </d:response>
</d:multistatus>"#;
        let mut server = Server::new_async().await;
        let _m = server
            .mock("REPORT", "/calendars/alice/tasks/")
            .with_status(207)
            .with_body(body)
            .create_async()
            .await;
        let url = Url::parse(&format!("{}/calendars/alice/tasks/", server.url())).unwrap();
        let tasks = get_tasks(&client(), &url, &creds(&server.url()))
            .await
            .unwrap();
        assert_eq!(tasks.len(), 1);
        // Midday in Berlin is the same calendar day at every offset a test
        // machine plausibly runs at, so the DAY is assertable outright.
        assert_eq!(
            tasks[0].scheduled_date,
            Some(NaiveDate::from_ymd_opt(2026, 8, 12).unwrap()),
            "a zoned DTSTART must not cost the task its day",
        );
        assert!(
            tasks[0].scheduled_time.is_some(),
            "and it carries a time of day",
        );
        assert_eq!(
            tasks[0].deadline_date,
            Some(NaiveDate::from_ymd_opt(2026, 8, 12).unwrap()),
        );
    }

    #[test]
    fn build_vtodo_emits_value_date_parameter_for_date_only_fields() {
        // Regression for the iCloud "task saves but date is gone"
        // bug: when scheduled_date / deadline_date are pure NaiveDate
        // (no time), DTSTART and DUE must carry `VALUE=DATE`. Without
        // it, RFC 5545 interprets a bare `20260520` as a malformed
        // DATE-TIME and Apple's CalDAV server silently drops the
        // property when it persists the VTODO.
        let new = NewTask {
            keep_what_landed: false,
            assignees: Vec::new(),
            title: "Pay bill".into(),
            description: None,
            status: TaskStatus::Open,
            priority: TaskPriority::Medium,
            effort: cal_core::TaskEffort::Medium,
            deadline_reminder_days: None,
            scheduled_date: Some(NaiveDate::from_ymd_opt(2026, 5, 21).unwrap()),
            scheduled_time: None,
            scheduled_end_time: None,
            deadline_date: Some(NaiveDate::from_ymd_opt(2026, 5, 22).unwrap()),
            deadline_time: None,
            recurrence: None,
            parent_id: None,
            section_id: None,
            color_label: None,
            reminders: Vec::new(),
            sound: None,
            resurface_date: None,
            moved_from: Default::default(),
            series_id: None,
            key: None,
        };
        let body = build_vtodo_body("uid-1", &new, None, None);
        assert!(
            body.contains("DTSTART;VALUE=DATE:20260521"),
            "DTSTART must include VALUE=DATE parameter, got:\n{body}",
        );
        assert!(
            body.contains("DUE;VALUE=DATE:20260522"),
            "DUE must include VALUE=DATE parameter, got:\n{body}",
        );
    }

    #[test]
    fn build_vtodo_with_due_time_emits_floating_datetime() {
        // The other half of the same property: when the user picked a specific
        // time of day, DUE is a FLOATING DATE-TIME — no VALUE parameter (RFC
        // 5545's default) and no `Z`. It used to be written as UTC, which
        // declared a Berlin user's 14:30 to be 16:30 for every other client.
        let new = NewTask {
            keep_what_landed: false,
            assignees: Vec::new(),
            title: "Status call".into(),
            description: None,
            status: TaskStatus::Open,
            priority: TaskPriority::Medium,
            effort: cal_core::TaskEffort::Medium,
            deadline_reminder_days: None,
            scheduled_date: None,
            scheduled_time: None,
            scheduled_end_time: None,
            deadline_date: Some(NaiveDate::from_ymd_opt(2026, 5, 22).unwrap()),
            deadline_time: Some(NaiveTime::from_hms_opt(14, 30, 0).unwrap()),
            recurrence: None,
            parent_id: None,
            section_id: None,
            color_label: None,
            reminders: Vec::new(),
            sound: None,
            resurface_date: None,
            moved_from: Default::default(),
            series_id: None,
            key: None,
        };
        let body = build_vtodo_body("uid-2", &new, None, None);
        assert!(
            body.contains("DUE:20260522T143000\r\n") || body.contains("DUE:20260522T143000\n"),
            "DUE must be a floating DATE-TIME when a time is set, got:\n{body}",
        );
        assert!(
            !body.contains("DUE:20260522T143000Z"),
            "the wall clock the user chose must not be labelled UTC, got:\n{body}",
        );
        assert!(
            !body.contains("VALUE=DATE-TIME"),
            "DUE date-time should not carry VALUE=DATE-TIME (RFC 5545 default), got:\n{body}",
        );
    }

    #[test]
    fn a_planned_block_travels_as_duration_when_due_is_free() {
        // DURATION is the standard carrier and the one Thunderbird lays out as
        // a real block, so it is used wherever RFC 5545 allows it.
        let mut new = sample_new_task();
        new.scheduled_date = Some(NaiveDate::from_ymd_opt(2026, 8, 12).unwrap());
        new.scheduled_time = Some(NaiveTime::from_hms_opt(9, 0, 0).unwrap());
        new.scheduled_end_time = Some(NaiveTime::from_hms_opt(10, 30, 0).unwrap());
        new.deadline_date = None;
        new.deadline_time = None;
        let body = build_vtodo_body("uid-span", &new, None, None);
        assert!(body.contains("DURATION:PT90M"), "got:\n{body}");
        assert!(!body.contains("X-APERIO-SCHEDULED-END"), "got:\n{body}");
    }

    #[test]
    fn a_deadline_pushes_the_block_end_onto_an_x_property() {
        // RFC 5545 §3.8.2.3: DUE and DURATION are mutually exclusive, and DUE
        // is already spoken for by the deadline. Emitting both would be
        // malformed, which is how tasks lost their dates on iCloud before.
        let mut new = sample_new_task();
        new.scheduled_date = Some(NaiveDate::from_ymd_opt(2026, 8, 12).unwrap());
        new.scheduled_time = Some(NaiveTime::from_hms_opt(9, 0, 0).unwrap());
        new.scheduled_end_time = Some(NaiveTime::from_hms_opt(10, 30, 0).unwrap());
        new.deadline_date = Some(NaiveDate::from_ymd_opt(2026, 8, 20).unwrap());
        let body = build_vtodo_body("uid-both", &new, None, None);
        assert!(!body.contains("DURATION"), "got:\n{body}");
        assert!(
            body.contains("X-APERIO-SCHEDULED-END:103000"),
            "got:\n{body}",
        );
    }

    #[tokio::test]
    async fn a_block_that_starts_at_midnight_survives_the_sentinel() {
        // 00:00 normally reads as "no time" — plenty of servers write a plain
        // day that way. A DURATION beside it says this one was chosen, and a
        // night-shift block should not be demoted to an undated task.
        let body = r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:response>
    <d:href>/calendars/alice/tasks/night.ics</d:href>
    <d:propstat><d:prop>
      <d:getetag>"night-1"</d:getetag>
      <c:calendar-data>BEGIN:VCALENDAR
VERSION:2.0
PRODID:-//test//EN
BEGIN:VTODO
UID:night@aperio
SUMMARY:Night shift
DTSTART:20260812T000000
DURATION:PT90M
END:VTODO
END:VCALENDAR</c:calendar-data>
    </d:prop></d:propstat>
  </d:response>
</d:multistatus>"#;
        let mut server = Server::new_async().await;
        let _m = server
            .mock("REPORT", "/calendars/alice/tasks/")
            .with_status(207)
            .with_body(body)
            .create_async()
            .await;
        let url = Url::parse(&format!("{}/calendars/alice/tasks/", server.url())).unwrap();
        let tasks = get_tasks(&client(), &url, &creds(&server.url()))
            .await
            .unwrap();
        assert_eq!(
            tasks[0].scheduled_time,
            Some(NaiveTime::from_hms_opt(0, 0, 0).unwrap()),
        );
        assert_eq!(
            tasks[0].scheduled_end_time,
            Some(NaiveTime::from_hms_opt(1, 30, 0).unwrap()),
        );
    }

    #[test]
    fn a_span_longer_than_the_day_is_no_span_at_all() {
        // P1DT2H wrapped to a tidy-looking two-hour block, drawn and announced
        // as if the user had planned one. chrono reports the wrapped seconds
        // rather than a flag, which is why it was easy to drop.
        let start = NaiveTime::from_hms_opt(9, 0, 0).unwrap();
        let todo = {
            let mut t = Todo::new();
            t.add_property("DURATION", "P1DT2H");
            t.done()
        };
        assert_eq!(read_planned_end(&todo, Some(start)), None);
    }

    #[test]
    fn an_iso_duration_reads_back_as_the_hours_and_minutes_it_names() {
        assert_eq!(
            parse_iso_duration("PT1H30M"),
            Some(chrono::TimeDelta::minutes(90)),
        );
        assert_eq!(
            parse_iso_duration("PT45M"),
            Some(chrono::TimeDelta::minutes(45))
        );
        assert_eq!(
            parse_iso_duration("P1D"),
            Some(chrono::TimeDelta::hours(24))
        );
        // A week is a span no single day can hold, and a zero-length one is not
        // a block at all.
        assert_eq!(parse_iso_duration("P2W"), None);
        assert_eq!(parse_iso_duration("PT0M"), None);
        assert_eq!(parse_iso_duration("nonsense"), None);
    }

    #[test]
    fn a_whole_day_deadline_stays_a_whole_day_beside_a_timed_start() {
        // RFC 5545 §3.8.2.3 asks for matching value types, and matching them
        // here would mean emitting DUE at midnight — which every other client
        // reads as due a whole day earlier than the user wrote. The deviation
        // is deliberate; see `apply_task_dates`.
        let mut new = sample_new_task();
        new.scheduled_date = Some(NaiveDate::from_ymd_opt(2026, 8, 12).unwrap());
        new.scheduled_time = Some(NaiveTime::from_hms_opt(9, 0, 0).unwrap());
        new.deadline_date = Some(NaiveDate::from_ymd_opt(2026, 8, 20).unwrap());
        new.deadline_time = None;
        let body = build_vtodo_body("uid-mixed", &new, None, None);
        assert!(body.contains("DTSTART:20260812T090000"), "got:\n{body}");
        assert!(
            body.contains("DUE;VALUE=DATE:20260820"),
            "a whole-day deadline must not be demoted to 00:00, got:\n{body}",
        );
    }

    // ── reading every shape RFC 5545 allows ────────────────────────────────

    #[test]
    fn reads_a_floating_date_time_as_the_wall_clock_it_is() {
        let naive = NaiveDate::from_ymd_opt(2026, 8, 12)
            .unwrap()
            .and_hms_opt(9, 0, 0)
            .unwrap();
        assert_eq!(
            local_date_time(Some(DatePerhapsTime::DateTime(CalendarDateTime::Floating(
                naive
            )))),
            (
                Some(NaiveDate::from_ymd_opt(2026, 8, 12).unwrap()),
                Some(NaiveTime::from_hms_opt(9, 0, 0).unwrap()),
            ),
        );
    }

    #[test]
    fn reads_a_date_value_as_a_day_without_a_time() {
        assert_eq!(
            local_date_time(Some(DatePerhapsTime::Date(
                NaiveDate::from_ymd_opt(2026, 8, 12).unwrap()
            ))),
            (Some(NaiveDate::from_ymd_opt(2026, 8, 12).unwrap()), None),
        );
    }

    #[test]
    fn a_zoned_date_time_keeps_its_day() {
        // THE regression. `DUE;TZID=Europe/Berlin:20260812T120000` matched
        // neither branch of the old string parser, so the task arrived with no
        // date at all — not a wrong time, no day. Midday keeps the assertion
        // true at every offset a test machine might run at.
        let berlin = cal_core::Zone::named("Europe/Berlin").expect("a bundled zone");
        let naive = NaiveDate::from_ymd_opt(2026, 8, 12)
            .unwrap()
            .and_hms_opt(12, 0, 0)
            .unwrap();
        let expected = berlin
            .from_local_datetime(&naive)
            .single()
            .unwrap()
            .with_timezone(&Local)
            .naive_local();
        assert_eq!(
            local_date_time(Some(DatePerhapsTime::DateTime(
                CalendarDateTime::WithTimezone {
                    date_time: naive,
                    tzid: "Europe/Berlin".into(),
                }
            ))),
            (Some(expected.date()), Some(expected.time())),
        );
    }

    #[test]
    fn an_unknown_zone_still_costs_only_the_offset_never_the_day() {
        // Windows zone names and server inventions do not parse. Falling back
        // to the wall clock keeps the day, which is the part that matters.
        assert_eq!(
            local_date_time(Some(DatePerhapsTime::DateTime(
                CalendarDateTime::WithTimezone {
                    date_time: NaiveDate::from_ymd_opt(2026, 8, 12)
                        .unwrap()
                        .and_hms_opt(12, 0, 0)
                        .unwrap(),
                    tzid: "W. Europe Standard Time".into(),
                }
            ))),
            (
                Some(NaiveDate::from_ymd_opt(2026, 8, 12).unwrap()),
                Some(NaiveTime::from_hms_opt(12, 0, 0).unwrap()),
            ),
        );
    }

    #[test]
    fn a_utc_date_time_arrives_in_local_time() {
        let instant = Utc
            .with_ymd_and_hms(2026, 8, 12, 12, 0, 0)
            .single()
            .unwrap();
        let expected = instant.with_timezone(&Local).naive_local();
        assert_eq!(
            local_date_time(Some(DatePerhapsTime::DateTime(CalendarDateTime::Utc(
                instant
            )))),
            (Some(expected.date()), Some(expected.time())),
        );
    }

    #[test]
    fn build_vtodo_round_trips_recurrence_through_rrule() {
        use cal_core::{RecurrenceEnd, RecurrenceFrequency, TaskRecurrence, Weekday};
        let rec = TaskRecurrence {
            frequency: RecurrenceFrequency::Weekly,
            interval: 2,
            day_of_week: Some(vec![Weekday::Monday, Weekday::Wednesday]),
            day_of_month: None,
            end: Some(RecurrenceEnd::After { occurrences: 6 }),
            anchor: Default::default(),
            placement: Default::default(),
            fixed_dates: None,
        };
        let new = NewTask {
            keep_what_landed: false,
            assignees: Vec::new(),
            title: "Water plants".into(),
            description: None,
            status: TaskStatus::Open,
            priority: TaskPriority::Medium,
            effort: cal_core::TaskEffort::Medium,
            deadline_reminder_days: None,
            scheduled_date: Some(NaiveDate::from_ymd_opt(2026, 5, 21).unwrap()),
            scheduled_time: None,
            scheduled_end_time: None,
            deadline_date: None,
            deadline_time: None,
            recurrence: Some(rec.clone()),
            parent_id: None,
            section_id: None,
            color_label: None,
            reminders: Vec::new(),
            sound: None,
            resurface_date: None,
            moved_from: Default::default(),
            series_id: None,
            key: None,
        };
        let body = build_vtodo_body("uid-rec", &new, None, None);
        assert!(
            body.contains("RRULE:FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,WE;COUNT=6"),
            "VTODO must carry the RRULE, got:\n{body}",
        );
        // Parse it back exactly as the read path does and confirm the
        // structured recurrence survives the round-trip.
        let parsed = body.parse::<ICalendar>().expect("valid ical");
        let todo = parsed
            .components
            .iter()
            .find_map(|c| match c {
                icalendar::CalendarComponent::Todo(t) => Some(t),
                _ => None,
            })
            .expect("has a VTODO");
        let task = map_todo(todo, "list", None, None).expect("maps");
        assert_eq!(task.recurrence, Some(rec));
    }

    #[test]
    fn build_vtodo_carries_backlog_extras_in_x_property() {
        use cal_core::{
            MonthDay, RecurrenceAnchor, RecurrenceEnd, RecurrenceFrequency, RecurrencePlacement,
            TaskRecurrence,
        };
        let rec = TaskRecurrence {
            frequency: RecurrenceFrequency::Yearly,
            interval: 1,
            day_of_week: None,
            day_of_month: None,
            end: Some(RecurrenceEnd::Never),
            anchor: RecurrenceAnchor::FromCompletion,
            placement: RecurrencePlacement::Backlog,
            fixed_dates: Some(vec![
                MonthDay { month: 4, day: 1 },
                MonthDay { month: 10, day: 1 },
            ]),
        };
        let mut new = sample_new_task();
        new.title = "Swap shoes".into();
        new.recurrence = Some(rec.clone());
        new.resurface_date = Some(NaiveDate::from_ymd_opt(2026, 10, 1).unwrap());
        new.series_id = Some("series-shoes".into());

        let body = build_vtodo_body("uid-bl", &new, None, None);
        // Rides the invisible X-property; no RRULE for a backlog rule.
        assert!(body.contains("X-APERIO-EXTRAS:aperio:1:"), "got:\n{body}");
        assert!(
            !body.contains("RRULE"),
            "a backlog rule must not emit an RRULE:\n{body}"
        );

        let parsed = body.parse::<ICalendar>().expect("valid ical");
        let todo = parsed
            .components
            .iter()
            .find_map(|c| match c {
                icalendar::CalendarComponent::Todo(t) => Some(t),
                _ => None,
            })
            .expect("has a VTODO");
        let task = map_todo(todo, "list", None, None).expect("maps");
        assert_eq!(task.recurrence, Some(rec));
        assert_eq!(
            task.resurface_date,
            Some(NaiveDate::from_ymd_opt(2026, 10, 1).unwrap()),
        );
        assert_eq!(task.series_id.as_deref(), Some("series-shoes"));

        // Aperio moves on a task whose rule the server holds, too, and has to know from where.
        let mut moved = weekly_done("https://dav.example", 3);
        moved.moved_from.deadline = Some(cal_core::MovedDay {
            from: NaiveDate::from_ymd_opt(2026, 7, 31),
            to: moved.deadline_date,
            due: None,
        });
        let body = build_vtodo_body("uid-moved", &NewTask::copy_of(&moved), None, None);
        assert!(body.contains("RRULE"), "got:\n{body}");
        let parsed = body.parse::<ICalendar>().expect("valid ical");
        let todo = parsed.components.iter().find_map(|c| match c {
            icalendar::CalendarComponent::Todo(t) => Some(t),
            _ => None,
        });
        let task = map_todo(todo.unwrap(), "list", None, None).expect("maps");
        assert_eq!(task.moved_from, moved.moved_from);
    }

    /// A weekly task planned for Monday the third and due the day after, `turns`
    /// before its end, as it is saved once it was completed.
    fn weekly_done(server_url: &str, turns: u32) -> Task {
        let mut new = sample_new_task();
        new.status = TaskStatus::Completed;
        new.scheduled_date = NaiveDate::from_ymd_opt(2026, 8, 3);
        new.deadline_date = NaiveDate::from_ymd_opt(2026, 8, 4);
        new.recurrence = Some(cal_core::TaskRecurrence {
            frequency: cal_core::RecurrenceFrequency::Weekly,
            interval: 1,
            day_of_week: None,
            day_of_month: None,
            end: Some(cal_core::RecurrenceEnd::After { occurrences: turns }),
            anchor: Default::default(),
            placement: Default::default(),
            fixed_dates: None,
        });
        let at = Utc.with_ymd_and_hms(2026, 8, 3, 12, 0, 0).unwrap();
        Task {
            id: "/calendars/alice/tasks/w.ics|weekly@x".into(),
            etag: Some("\"v1\"".into()),
            ..new.not_yet_created(&format!("{server_url}/calendars/alice/tasks/"), at)
        }
    }

    /// The resource of the task as the server has it: a turn of it that another client
    /// wrote down beside it, and the task itself, standing on `status` with `rule`.
    fn task_there((status, rule): (&str, &str)) -> String {
        format!(
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//test//EN\r\n\
             BEGIN:VTODO\r\nUID:weekly@x\r\nSUMMARY:Buy milk\r\nSTATUS:COMPLETED\r\n\
             RECURRENCE-ID;VALUE=DATE:20260727\r\nRRULE:FREQ=YEARLY;BYDAY=1SU\r\n\
             END:VTODO\r\nBEGIN:VTODO\r\nUID:weekly@x\r\nSUMMARY:Buy milk\r\nSTATUS:{status}\r\n\
             DTSTART;VALUE=DATE:20260803\r\nRRULE:{rule}\r\nEND:VTODO\r\n\
             END:VCALENDAR\r\n"
        )
    }

    /// The save of `task`, and what was written: the server has it with this status and
    /// rule when asked, and is not to be asked where that is `None`.
    async fn saved_over(
        server: &mut Server,
        task: Task,
        there: Option<(&str, &str)>,
    ) -> (CaldavResult<Task>, String) {
        let path = "/calendars/alice/tasks/w.ics";
        let read = server
            .mock("GET", path)
            .with_status(200)
            .with_header("etag", "\"v1\"")
            .with_body(there.map(task_there).unwrap_or_default())
            .expect(usize::from(there.is_some()))
            .create_async()
            .await;
        let written = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
        let body = std::sync::Arc::clone(&written);
        let put = server
            .mock("PUT", path)
            .match_header("if-match", "\"v1\"")
            .with_status(204)
            .with_header("etag", "\"v2\"")
            .with_body_from_request(move |request| {
                *body.lock().unwrap() = request.utf8_lossy_body().unwrap().into_owned();
                Vec::new()
            })
            .create_async()
            .await;
        let saved = update_task(&client(), task, &creds(&server.url())).await;
        read.assert_async().await;
        put.assert_async().await;
        let written = written.lock().unwrap().clone();
        (saved, written)
    }

    /// No CalDAV server moves a repeating task on: whoever completes a turn does.
    /// It is open again a week later, still due the day after, with one turn less.
    #[tokio::test]
    async fn a_completed_turn_moves_the_task_on() {
        let mut server = Server::new_async().await;
        let task = weekly_done(&server.url(), 3);
        let there = Some(("NEEDS-ACTION", "FREQ=WEEKLY;COUNT=3"));
        let (saved, body) = saved_over(&mut server, task.clone(), there).await;
        for line in [
            "STATUS:NEEDS-ACTION",
            "DTSTART;VALUE=DATE:20260810",
            "DUE;VALUE=DATE:20260811",
            "RRULE:FREQ=WEEKLY;COUNT=2",
        ] {
            assert!(
                body.lines().any(|l| l == line),
                "{line} is missing in\n{body}"
            );
        }
        assert!(!body.contains("COMPLETED"), "{body}");
        let saved = saved.unwrap();
        assert_eq!((saved.id, saved.status), (task.id, TaskStatus::Open));
        assert_eq!(saved.scheduled_date, NaiveDate::from_ymd_opt(2026, 8, 10));
        assert_eq!(saved.deadline_date, NaiveDate::from_ymd_opt(2026, 8, 11));
        assert_eq!(saved.completed_at, None);
        assert_eq!(saved.etag.as_deref(), Some("\"v2\""));
    }

    /// After the last turn it stays done, and an edit of a task that is done there
    /// completes nothing.
    #[tokio::test]
    async fn a_task_that_is_done_for_good_stays_on_its_day() {
        for (turns, there) in [(1, "NEEDS-ACTION"), (3, "COMPLETED")] {
            let mut server = Server::new_async().await;
            let task = weekly_done(&server.url(), turns);
            let there = Some((there, "FREQ=WEEKLY"));
            let (saved, body) = saved_over(&mut server, task, there).await;
            assert!(body.contains("STATUS:COMPLETED"), "{body}");
            assert!(body.contains("DTSTART;VALUE=DATE:20260803"), "{body}");
            assert_eq!(saved.unwrap().status, TaskStatus::Completed);
        }
    }

    /// The server's rule says more than Aperio reads. The task goes to the day that
    /// comes next by it, and the text stays, but for the turns left. What cannot be
    /// read at all is moved on by what Aperio knows of it.
    #[tokio::test]
    async fn a_rule_of_another_client_keeps_its_days_and_its_text() {
        let rows = [
            ("FREQ=MONTHLY;BYDAY=1MO", "20260907", None),
            (
                "FREQ=MONTHLY;BYMONTHDAY=3,15;COUNT=3",
                "20260815",
                Some("FREQ=MONTHLY;BYMONTHDAY=3,15;COUNT=2"),
            ),
            ("FREQ=DAILY;BYDAY=MO,FR", "20260807", None),
            ("FREQ=DAILY;BYDAY=MO,TU;BYHOUR=8,9,10", "20260804", None),
            ("FREQ=MONTHLY;BYDAY=1MO;X-MORE=1", "20260903", None),
        ];
        for (rule, day, left) in rows {
            let mut server = Server::new_async().await;
            let done = Task {
                recurrence: rrule_to_task_recurrence(rule),
                ..weekly_done(&server.url(), 1)
            };
            let there = Some(("NEEDS-ACTION", rule));
            let (saved, body) = saved_over(&mut server, done.clone(), there).await;
            let lines = [
                format!("DTSTART;VALUE=DATE:{day}"),
                format!("RRULE:{}", left.unwrap_or(rule)),
            ];
            for line in lines {
                assert!(
                    body.lines().any(|l| l == line),
                    "{line} is missing in\n{body}"
                );
            }
            assert_eq!(saved.unwrap().status, TaskStatus::Open);

            // An edit keeps the text too, unless it is another rule.
            let open = Task {
                status: TaskStatus::Open,
                completed_at: None,
                ..done
            };
            let mut daily = open.clone();
            daily.recurrence = rrule_to_task_recurrence("FREQ=DAILY;INTERVAL=3");
            for (task, text) in [(open, rule), (daily, "FREQ=DAILY;INTERVAL=3")] {
                let mut server = Server::new_async().await;
                let list_id = format!("{}/calendars/alice/tasks/", server.url());
                let task = Task { list_id, ..task };
                let (_, body) = saved_over(&mut server, task, there).await;
                let line = format!("RRULE:{text}");
                assert!(
                    body.lines().any(|l| l == line),
                    "{line} is missing in\n{body}"
                );
                assert!(body.contains("DTSTART;VALUE=DATE:20260803"), "{body}");
            }
        }
    }

    /// Such a rule names the day of a turn as well: planned for its deadline by the end,
    /// the task keeps the days between the two.
    #[tokio::test]
    async fn a_deadline_keeps_its_distance_by_the_rule_of_another_client() {
        let rows = [
            ("FREQ=MONTHLY;BYDAY=2MO", 14, ("20260914", "20260918")),
            ("FREQ=MONTHLY;BYMONTHDAY=3,15", 7, ("20260815", "20260819")),
            (
                "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO;WKST=SU",
                7,
                ("20260817", "20260821"),
            ),
            (
                "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO;WKST=SU",
                10,
                ("20260824", "20260824"),
            ),
            // It names none, and goes by the planned day.
            ("FREQ=WEEKLY;BYHOUR=8", 7, ("20260814", "20260814")),
        ];
        for (rule, day, (planned, due)) in rows {
            let mut server = Server::new_async().await;
            let on = NaiveDate::from_ymd_opt(2026, 8, day);
            let done = Task {
                recurrence: rrule_to_task_recurrence(rule),
                scheduled_date: on,
                deadline_date: on,
                completed_at: Utc.with_ymd_and_hms(2026, 8, day, 12, 0, 0).single(),
                ..weekly_done(&server.url(), 1)
            };
            let there = Some(("NEEDS-ACTION", rule));
            let (_, body) = saved_over(&mut server, done, there).await;
            for line in [
                format!("DTSTART;VALUE=DATE:{planned}"),
                format!("DUE;VALUE=DATE:{due}"),
            ] {
                assert!(
                    body.lines().any(|l| l == line),
                    "{rule}: {line} is missing in\n{body}"
                );
            }
        }
    }

    /// Every other save of a repeating task leaves it on its day. A task that does not
    /// repeat, or whose rule no server knows, is not asked for.
    #[tokio::test]
    async fn an_edit_moves_no_task_on() {
        for status in [
            TaskStatus::Open,
            TaskStatus::InProgress,
            TaskStatus::Cancelled,
        ] {
            let mut server = Server::new_async().await;
            let task = Task {
                status,
                completed_at: None,
                ..weekly_done(&server.url(), 3)
            };
            let there = Some(("NEEDS-ACTION", "FREQ=WEEKLY;COUNT=3"));
            let (saved, body) = saved_over(&mut server, task, there).await;
            assert!(body.contains("DTSTART;VALUE=DATE:20260803"), "{body}");
            assert!(body.contains("COUNT=3"), "{body}");
            assert_eq!(saved.unwrap().status, status);
        }
        for repeats in [false, true] {
            let mut server = Server::new_async().await;
            let mut task = weekly_done(&server.url(), 3);
            task.recurrence = task.recurrence.filter(|_| repeats);
            if let Some(rule) = &mut task.recurrence {
                rule.anchor = cal_core::RecurrenceAnchor::FromCompletion;
            }
            let (saved, body) = saved_over(&mut server, task, None).await;
            assert!(body.contains("STATUS:COMPLETED"), "{body}");
            assert_eq!(saved.unwrap().status, TaskStatus::Completed);
        }
    }

    /// Where the server does not say how the task stands there, nothing is written.
    #[tokio::test]
    async fn a_completed_turn_is_not_guessed() {
        let mut server = Server::new_async().await;
        let _read = server
            .mock("GET", mockito::Matcher::Any)
            .with_status(404)
            .create_async()
            .await;
        let put = server
            .mock("PUT", mockito::Matcher::Any)
            .expect(0)
            .create_async()
            .await;
        let task = weekly_done(&server.url(), 3);
        let saved = update_task(&client(), task, &creds(&server.url())).await;
        assert!(matches!(saved, Err(CaldavError::Http { status: 404, .. })));
        put.assert_async().await;
    }

    #[tokio::test]
    async fn create_task_puts_a_vtodo_body() {
        let mut server = Server::new_async().await;
        let m = server
            .mock(
                "PUT",
                mockito::Matcher::Regex(r"^/calendars/alice/tasks/.+\.ics$".into()),
            )
            .match_header("if-none-match", "*")
            .with_status(201)
            .with_header("etag", "\"new\"")
            .create_async()
            .await;
        let url = Url::parse(&format!("{}/calendars/alice/tasks/", server.url())).unwrap();
        let created = create_task(&client(), &url, sample_new_task(), &creds(&server.url()))
            .await
            .unwrap();
        m.assert_async().await;
        assert!(created.id.contains("@aperio"));
        assert_eq!(created.etag.as_deref(), Some("\"new\""));
    }

    /// A new task goes into the resource its key names. Where the answer gets lost, that is
    /// asked for, and later on as well.
    #[tokio::test]
    async fn a_task_is_found_by_its_key() {
        const KEY: &str = "0f8fad5bd9cb469fa16570867728950e";
        const UID: &str = "0f8fad5b-d9cb-469f-a165-70867728950e@aperio";
        let path = format!("/calendars/alice/tasks/{}.ics", UID.replace('@', "%40"));
        for (status, body, stands) in [
            (200, "BEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n", Some(true)),
            (200, "<html>Sign in</html>", None),
            (404, "", Some(false)),
            (410, "", Some(false)),
            (403, "", None),
        ] {
            let mut server = Server::new_async().await;
            let put = server
                .mock("PUT", path.as_str())
                .match_header("if-none-match", "*")
                .with_status(500)
                .create_async()
                .await;
            let _get = server
                .mock("GET", path.as_str())
                .match_header("accept", "text/calendar")
                .with_status(status)
                .with_body(body)
                .create_async()
                .await;
            let url = Url::parse(&format!("{}/calendars/alice/tasks/", server.url())).unwrap();
            let creds = creds(&server.url());
            let found = created_task_id(&client(), &url, KEY, &creds).await;
            let expected = stands.map(|stands| stands.then(|| UID.to_owned()));
            assert_eq!(found.ok(), expected, "{status} {body}");
            let new = NewTask {
                key: Some(KEY.into()),
                ..sample_new_task()
            };
            let created = create_task(&client(), &url, new, &creds).await;
            assert_eq!(created.is_ok(), stands == Some(true), "{status} {body}");
            if let Ok(created) = created {
                assert_eq!((created.id.as_str(), created.etag), (UID, None));
            }
            put.assert_async().await;
        }
    }

    #[test]
    fn resource_url_for_task_prefers_server_href() {
        let list_url = Url::parse("https://server.example/calendars/alice/tasks/").unwrap();
        // With href the resolved URL must use the server's filename,
        // not `{list}/{uid}.ics` — that's the regression that made
        // every iCloud task delete silently 404.
        let resolved = resource_url_for_task(
            &list_url,
            "/calendars/alice/tasks/8B0F-EE.ics|todo-1@aperio",
        )
        .unwrap();
        assert_eq!(
            resolved.as_str(),
            "https://server.example/calendars/alice/tasks/8B0F-EE.ics",
        );
        // Without href we fall back to the legacy UID-derived URL so
        // tasks that haven't been refetched since the fix still work.
        let legacy = resource_url_for_task(&list_url, "todo-1@aperio").unwrap();
        assert_eq!(
            legacy.as_str(),
            "https://server.example/calendars/alice/tasks/todo-1%40aperio.ics",
        );
    }

    #[tokio::test]
    async fn delete_task_uses_server_provided_href() {
        // Mirrors how iCloud names VTODO resources: the file lives at
        // a server-chosen path (`8B0F-EE.ics`), not at `{uid}.ics`.
        // The test asserts that delete actually hits the server-chosen
        // path; before the fix this DELETE would go to
        // `/calendars/alice/tasks/todo-1%40aperio.ics`, 404 silently,
        // and report success.
        let mut server = Server::new_async().await;
        let delete_mock = server
            .mock("DELETE", "/calendars/alice/tasks/8B0F-EE.ics")
            .with_status(204)
            .expect(1)
            .create_async()
            .await;
        let url = Url::parse(&format!("{}/calendars/alice/tasks/", server.url())).unwrap();
        let composite_id = "/calendars/alice/tasks/8B0F-EE.ics|todo-1@aperio";
        delete_task(&client(), &url, composite_id, None, &creds(&server.url()))
            .await
            .unwrap();
        delete_mock.assert_async().await;
    }

    #[tokio::test]
    async fn get_tasks_encodes_href_into_id() {
        // Verifies the read path stamps the href onto each task so
        // later writes can route to the right resource. Without this
        // round-trip the composite id never appears and the delete
        // fix above would never trigger.
        let body = r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:response>
    <d:href>/calendars/alice/tasks/8B0F-EE.ics</d:href>
    <d:propstat><d:prop>
      <d:getetag>"todo-1"</d:getetag>
      <c:calendar-data>BEGIN:VCALENDAR
VERSION:2.0
PRODID:-//test//EN
BEGIN:VTODO
UID:todo-1@aperio
SUMMARY:Buy milk
STATUS:NEEDS-ACTION
END:VTODO
END:VCALENDAR</c:calendar-data>
    </d:prop></d:propstat>
  </d:response>
</d:multistatus>"#;
        let mut server = Server::new_async().await;
        let _m = server
            .mock("REPORT", "/calendars/alice/tasks/")
            .with_status(207)
            .with_body(body)
            .create_async()
            .await;
        let url = Url::parse(&format!("{}/calendars/alice/tasks/", server.url())).unwrap();
        let tasks = get_tasks(&client(), &url, &creds(&server.url()))
            .await
            .unwrap();
        assert_eq!(tasks.len(), 1);
        assert_eq!(
            tasks[0].id,
            "/calendars/alice/tasks/8B0F-EE.ics|todo-1@aperio",
        );
    }

    #[tokio::test]
    async fn create_task_list_mkcalendars_a_vtodo_collection() {
        let mut server = Server::new_async().await;
        // The collection path is a fresh UUID, so match on method +
        // any path under the home set and assert the body carries the
        // VTODO component and the escaped display name.
        let create_mock = server
            .mock("MKCALENDAR", mockito::Matcher::Any)
            .match_body(mockito::Matcher::AllOf(vec![
                mockito::Matcher::Regex("<C:comp name=\"VTODO\"/>".into()),
                mockito::Matcher::Regex("<D:displayname>Errands &amp; Co</D:displayname>".into()),
            ]))
            .with_status(201)
            .expect(1)
            .create_async()
            .await;
        let home = Url::parse(&format!("{}/calendars/alice/", server.url())).unwrap();
        let created = create_task_list(&client(), &home, "Errands & Co", &creds(&server.url()))
            .await
            .unwrap();
        create_mock.assert_async().await;
        assert!(created
            .id
            .starts_with(&format!("{}/calendars/alice/", server.url())));
        assert_eq!(created.name, "Errands & Co");
        assert!(created.parent_id.is_none());
    }

    #[tokio::test]
    async fn create_task_list_surfaces_http_failure() {
        let mut server = Server::new_async().await;
        let _m = server
            .mock("MKCALENDAR", mockito::Matcher::Any)
            .with_status(507)
            .with_body("Insufficient Storage")
            .create_async()
            .await;
        let home = Url::parse(&format!("{}/calendars/alice/", server.url())).unwrap();
        let err = create_task_list(&client(), &home, "Whatever", &creds(&server.url()))
            .await
            .unwrap_err();
        assert!(matches!(err, CaldavError::Http { status: 507, .. }));
    }

    #[tokio::test]
    async fn delete_task_list_deletes_the_collection() {
        let mut server = Server::new_async().await;
        let delete_mock = server
            .mock("DELETE", "/calendars/alice/work/")
            .with_status(204)
            .expect(1)
            .create_async()
            .await;
        let url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        delete_task_list(&client(), &url, &creds(&server.url()))
            .await
            .unwrap();
        delete_mock.assert_async().await;
    }

    #[tokio::test]
    async fn delete_task_list_surfaces_http_failure() {
        let mut server = Server::new_async().await;
        let _m = server
            .mock("DELETE", "/calendars/alice/work/")
            .with_status(403)
            .with_body("Forbidden")
            .create_async()
            .await;
        let url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let err = delete_task_list(&client(), &url, &creds(&server.url()))
            .await
            .unwrap_err();
        assert!(matches!(err, CaldavError::Http { status: 403, .. }));
    }

    /// The answer to a save is the task as the next read gives it: what a VTODO
    /// does not carry is not in it.
    #[test]
    fn a_saved_task_reads_as_it_is_kept() {
        let task: Task = serde_json::from_value(serde_json::json!({
            "id": "/tasks/t1.ics|t1@aperio", "list_id": "https://dav.example/tasks/",
            "title": "Buy milk", "description": "Two, or three", "status": "completed",
            "priority": "high", "scheduled_date": "2026-05-20", "scheduled_time": "09:00:00",
            "scheduled_end_time": "10:30:00", "deadline_date": "2026-05-21",
            "deadline_time": "18:00:00",
            "recurrence": { "frequency": "weekly", "interval": 2, "placement": "backlog" },
            "resurface_date": "2026-05-25", "series_id": "series", "parent_id": "/tasks/p.ics|p",
            "section_id": "5", "color_label": "red", "sound": null, "deadline_reminder_days": 2,
            "reminders": [{ "kind": { "type": "relative", "minutes_before": 10 }, "sound": null }],
            "created_at": "2026-05-01T00:00:00Z", "updated_at": "2026-05-01T00:00:00Z",
            "completed_at": "2026-05-20T10:00:00Z", "etag": "\"etag-1\""
        }))
        .unwrap();
        let read = as_read_back(task.clone(), &build_vtodo_from_task(&task, None));
        let kept = Task {
            section_id: None,
            color_label: None,
            reminders: Vec::new(),
            ..task
        };
        assert_eq!(read, kept);
        // A time without its day is not kept either.
        let off = Task {
            scheduled_date: None,
            ..kept.clone()
        };
        let read = as_read_back(off.clone(), &build_vtodo_from_task(&off, None));
        assert_eq!((read.scheduled_time, read.scheduled_end_time), (None, None));
        assert_eq!(as_read_back(kept.clone(), "no calendar"), kept);
    }

    /// A replayed task PUT whose first attempt may have landed, answered
    /// 429: the answer may be about the first attempt, so it is unsure —
    /// never a busy provider, which would say nothing was changed (P24).
    #[tokio::test]
    async fn a_429_to_a_replayed_task_put_is_unsure() {
        let base = crate::http::first_attempt_lost_then(
            b"HTTP/1.1 429 Too Many Requests\r\nretry-after: 30\r\ncontent-length: 0\r\n\r\n",
        )
        .await;
        let task: Task = serde_json::from_value(serde_json::json!({
            "id": "t1@aperio", "list_id": format!("{base}/calendars/alice/tasks/"),
            "title": "Buy milk", "description": null, "status": "open",
            "priority": "medium", "scheduled_date": null, "scheduled_time": null,
            "scheduled_end_time": null, "deadline_date": null, "deadline_time": null,
            "recurrence": null, "resurface_date": null, "series_id": null,
            "parent_id": null, "section_id": null, "color_label": null,
            "reminders": [], "sound": null, "deadline_reminder_days": null,
            "created_at": "2026-05-01T00:00:00Z", "updated_at": "2026-05-01T00:00:00Z",
            "completed_at": null, "etag": "\"etag-1\""
        }))
        .unwrap();
        let err = update_task(&client(), task, &creds(&base))
            .await
            .unwrap_err();
        assert!(matches!(err, CaldavError::Network(_)), "{err:?}");
        // The wait it names may be about the first attempt too: none goes.
        assert_eq!(crate::to_core_error(err).provider_wait(), None);
    }

    /// A replayed create answered 412 under `If-None-Match: *`: the first
    /// attempt made the resource, so the create is done.
    #[tokio::test]
    async fn a_412_to_a_replayed_create_is_the_first_attempts_task() {
        let base = crate::http::first_attempt_lost_then(
            b"HTTP/1.1 412 Precondition Failed\r\ncontent-length: 0\r\n\r\n",
        )
        .await;
        let url = Url::parse(&format!("{base}/calendars/alice/tasks/")).unwrap();
        let created = create_task(&client(), &url, sample_new_task(), &creds(&base))
            .await
            .unwrap();
        assert!(created.id.contains("@aperio"));
        assert_eq!(created.etag, None);
    }

    /// A replayed MKCALENDAR answered 405: the collection exists, made by the
    /// first attempt. Answered 429, it is unsure.
    #[tokio::test]
    async fn a_replayed_mkcalendar_reads_its_answer_as_the_first_attempts() {
        let base = crate::http::first_attempt_lost_then(
            b"HTTP/1.1 405 Method Not Allowed\r\ncontent-length: 0\r\n\r\n",
        )
        .await;
        let home = Url::parse(&format!("{base}/calendars/alice/")).unwrap();
        let made = create_task_list(&client(), &home, "Errands", &creds(&base))
            .await
            .unwrap();
        assert_eq!(made.name, "Errands");

        let base = crate::http::first_attempt_lost_then(
            b"HTTP/1.1 429 Too Many Requests\r\nretry-after: 30\r\ncontent-length: 0\r\n\r\n",
        )
        .await;
        let home = Url::parse(&format!("{base}/calendars/alice/")).unwrap();
        let err = create_task_list(&client(), &home, "Errands", &creds(&base))
            .await
            .unwrap_err();
        assert!(matches!(err, CaldavError::Network(_)), "{err:?}");
        assert_eq!(crate::to_core_error(err).provider_wait(), None);
    }

    /// A first attempt answered 429 did nothing: a busy provider, with the
    /// wait it names.
    #[tokio::test]
    async fn a_429_to_a_create_is_a_busy_provider() {
        let mut server = Server::new_async().await;
        server
            .mock("PUT", mockito::Matcher::Any)
            .with_status(429)
            .with_header("retry-after", "30")
            .create_async()
            .await;
        let url = Url::parse(&format!("{}/calendars/alice/tasks/", server.url())).unwrap();
        let err = create_task(&client(), &url, sample_new_task(), &creds(&server.url()))
            .await
            .unwrap_err();
        assert_eq!(
            err.busy(),
            Some((
                cal_core::BusyDetail::TooManyRequests,
                Some(std::time::Duration::from_secs(30))
            )),
            "{err:?}"
        );
    }

    /// A delete, of a task or of its list, answered 429 did nothing either:
    /// busy, with the wait it names. Answered 503, it may have been carried
    /// out (P23): its status, no wait.
    #[tokio::test]
    async fn a_busy_delete_names_its_wait_and_a_503_none() {
        for (status, said) in [(429, Some("provider-busy: http-429 wait=30")), (503, None)] {
            let mut server = Server::new_async().await;
            server
                .mock("DELETE", mockito::Matcher::Any)
                .with_status(status)
                .with_header("retry-after", "30")
                .create_async()
                .await;
            let list = Url::parse(&format!("{}/calendars/alice/tasks/", server.url())).unwrap();
            let task = delete_task(&client(), &list, "t1@aperio", None, &creds(&server.url()))
                .await
                .unwrap_err();
            let whole = delete_task_list(&client(), &list, &creds(&server.url()))
                .await
                .unwrap_err();
            for err in [task, whole] {
                let core = crate::to_core_error(err);
                match said {
                    Some(said) => assert_eq!(core.message(), said),
                    None => {
                        assert!(!core.is_provider_busy(), "{core:?}");
                        assert_eq!(core.provider_wait(), None);
                    }
                }
            }
        }
    }
}
