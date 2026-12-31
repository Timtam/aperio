//! Microsoft Graph REST client. Shape: same as the Google adapter
//! — `ApiState` carries the access token, the token endpoint URL,
//! the API base URL, and the client_id. `send_with_refresh` wraps
//! every request with a 401 → refresh-token-grant → retry-once
//! dance so callers don't have to think about expiry. The first
//! request of all gets its access token the same way.

use std::sync::Arc;

use cal_core::{AttendeeStatus, Calendar, DateRange, Event, FreeBusy, FreeBusySlot, NewEvent};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use series_steps::Answer;
use tokio::sync::Mutex;
use tracing::warn;
use url::Url;

use crate::auth::{self, TokenSet};
use crate::error::{GraphError, GraphResult};
use crate::mapping::{
    event_to_body, map_calendar, map_event, CalendarListResponse, EventBodyRead,
    EventDeltaResponse, EventEntry, EventListResponse, EventWriteBody, GraphDateTime,
};

pub const API_BASE: &str = "https://graph.microsoft.com/v1.0";

#[derive(Debug, Clone)]
pub struct ApiState {
    pub tokens: Arc<Mutex<TokenSet>>,
    pub client_id: String,
    pub http: reqwest::Client,
    pub token_url: String,
    pub api_base: String,
}

impl ApiState {
    pub fn new(
        tokens: TokenSet,
        client_id: String,
        token_url: String,
        http: reqwest::Client,
    ) -> Self {
        Self {
            tokens: Arc::new(Mutex::new(tokens)),
            client_id,
            http,
            token_url,
            api_base: API_BASE.to_string(),
        }
    }

    pub async fn get_json<T: DeserializeOwned>(&self, path_and_query: &str) -> GraphResult<T> {
        let url = self.build_url(path_and_query)?;
        let response = self
            .send_with_refresh(|access| self.http.get(url.clone()).bearer_auth(access))
            .await?;
        decode_json(response, false).await
    }

    /// [`Self::post_json`] for a request that writes nothing (`getSchedule`):
    /// a 503 with `Retry-After` reads as a busy Graph there (decision 270),
    /// where a write answered so may have been carried out.
    pub async fn post_query_json<B: Serialize, T: DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
    ) -> GraphResult<T> {
        let url = self.build_url(path)?;
        let json = serde_json::to_string(body)?;
        let response = self
            .send_with_refresh(|access| {
                self.http
                    .post(url.clone())
                    .bearer_auth(access)
                    .header("content-type", "application/json")
                    .body(json.clone())
            })
            .await?;
        decode_json(response, false).await
    }

    pub async fn post_json<B: Serialize, T: DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
    ) -> GraphResult<T> {
        let url = self.build_url(path)?;
        let json = serde_json::to_string(body)?;
        let response = self
            .send_with_refresh(|access| {
                self.http
                    .post(url.clone())
                    .bearer_auth(access)
                    .header("content-type", "application/json")
                    .body(json.clone())
            })
            .await?;
        decode_json(response, true).await
    }

    pub async fn patch_json<B: Serialize, T: DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
    ) -> GraphResult<T> {
        let url = self.build_url(path)?;
        let json = serde_json::to_string(body)?;
        let response = self
            .send_with_refresh(|access| {
                self.http
                    .patch(url.clone())
                    .bearer_auth(access)
                    .header("content-type", "application/json")
                    .body(json.clone())
            })
            .await?;
        decode_json(response, true).await
    }

    /// POST a JSON body and discard the response payload. The RSVP
    /// action endpoints (`/accept`, `/decline`, `/tentativelyAccept`)
    /// answer `202 Accepted` with an empty body, so `post_json` (which
    /// decodes a typed response) would choke — this keeps just the
    /// status.
    pub async fn post_no_content<B: Serialize>(&self, path: &str, body: &B) -> GraphResult<()> {
        let url = self.build_url(path)?;
        let json = serde_json::to_string(body)?;
        let response = self
            .send_with_refresh(|access| {
                self.http
                    .post(url.clone())
                    .bearer_auth(access)
                    .header("content-type", "application/json")
                    .body(json.clone())
            })
            .await?;
        let status = response.status();
        if status.is_success() {
            return Ok(());
        }
        let wait = retry_after(response.headers());
        let text = response.text().await.unwrap_or_default();
        Err(answer_error(status.as_u16(), wait, &text, true))
    }

    pub async fn delete_request(&self, path: &str) -> GraphResult<()> {
        let url = self.build_url(path)?;
        let response = self
            .send_with_refresh(|access| self.http.delete(url.clone()).bearer_auth(access))
            .await?;
        let status = response.status();
        if status.is_success() {
            return Ok(());
        }
        let wait = retry_after(response.headers());
        let text = response.text().await.unwrap_or_default();
        Err(answer_error(status.as_u16(), wait, &text, true))
    }

    /// One request as a new series written in steps sends it
    /// ([`crate::series_create`]): whatever status Graph answers comes back as
    /// an [`Answer`], for the run to judge. Only a request that failed on its
    /// way is an error: one that never left ([`GraphError::Unreached`], or
    /// [`GraphError::NotBuilt`] when it could not be built), one whose answer
    /// was lost ([`GraphError::Network`]), and one Graph answered 401 whose
    /// sign-in could not be renewed ([`not_renewed`]).
    pub(crate) async fn send_raw(
        &self,
        method: reqwest::Method,
        path_and_query: &str,
        body: Option<&serde_json::Value>,
    ) -> GraphResult<Answer> {
        let url = self.build_url(path_and_query)?;
        let json = body.map(|b| b.to_string());
        let build = |access: &str| {
            let request = self
                .http
                .request(method.clone(), url.clone())
                .bearer_auth(access);
            match &json {
                Some(json) => request
                    .header("content-type", "application/json")
                    .body(json.clone()),
                None => request,
            }
        };
        let access = self.access().await?;
        let mut response = build(&access).send().await?;
        if response.status() == reqwest::StatusCode::UNAUTHORIZED {
            self.refresh_access_token().await?;
            response = build(&self.access().await?).send().await?;
        }
        let status = response.status().as_u16();
        // A header that names no wait still ahead is none: the run then backs
        // off by its own clock.
        let retry_after = retry_after(response.headers()).filter(|wait| !wait.is_zero());
        let body = response.text().await?;
        // No path: it names the calendar and the event.
        tracing::debug!(method = %method, status, "graph response");
        Ok(Answer {
            status,
            retry_after,
            body,
        })
    }

    /// GET a binary blob and return it together with the
    /// `Content-Type` header. Used for contact photo
    /// downloads (`/me/contacts/{id}/photo/$value` returns raw
    /// image bytes, not JSON).
    pub async fn get_bytes(&self, path: &str) -> GraphResult<(Vec<u8>, Option<String>)> {
        let url = self.build_url(path)?;
        let response = self
            .send_with_refresh(|access| self.http.get(url.clone()).bearer_auth(access))
            .await?;
        let status = response.status();
        let content_type = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(|s| s.to_string());
        let wait = retry_after(response.headers());
        let bytes = response.bytes().await.map_err(GraphError::from)?.to_vec();
        if !status.is_success() {
            let preview = String::from_utf8_lossy(&bytes[..bytes.len().min(300)]).to_string();
            return Err(answer_error(status.as_u16(), wait, &preview, false));
        }
        Ok((bytes, content_type))
    }

    /// PUT raw bytes with a chosen `Content-Type`. Used by Phase
    /// 10i for contact photo uploads — Graph expects the image
    /// payload as the request body, no base64 wrapping.
    pub async fn put_bytes(
        &self,
        path: &str,
        content_type: &str,
        body: Vec<u8>,
    ) -> GraphResult<()> {
        let url = self.build_url(path)?;
        let response = self
            .send_with_refresh(|access| {
                self.http
                    .put(url.clone())
                    .bearer_auth(access)
                    .header("content-type", content_type)
                    .body(body.clone())
            })
            .await?;
        let status = response.status();
        if status.is_success() {
            return Ok(());
        }
        let wait = retry_after(response.headers());
        let text = response.text().await.unwrap_or_default();
        Err(answer_error(status.as_u16(), wait, &text, true))
    }

    fn build_url(&self, path_and_query: &str) -> GraphResult<Url> {
        // Graph paginates via `@odata.nextLink` which is an
        // absolute URL — allow callers to pass either a relative
        // path or a full link.
        if path_and_query.starts_with("http://") || path_and_query.starts_with("https://") {
            Url::parse(path_and_query).map_err(|e| GraphError::Config(format!("bad url: {e}")))
        } else {
            Url::parse(&format!("{}{}", self.api_base, path_and_query))
                .map_err(|e| GraphError::Config(format!("bad url: {e}")))
        }
    }

    async fn send_with_refresh<F>(&self, build: F) -> GraphResult<reqwest::Response>
    where
        F: Fn(&str) -> reqwest::RequestBuilder,
    {
        let access = self.access().await?;
        let response = build(&access).send().await?;
        if response.status() == reqwest::StatusCode::UNAUTHORIZED {
            self.refresh_access_token().await?;
            return Ok(build(&self.access().await?).send().await?);
        }
        Ok(response)
    }

    /// The access token a request is sent with. An account is opened without one
    /// ([`TokenSet::from_refresh`]), so the first request gets it.
    async fn access(&self) -> GraphResult<String> {
        if self.tokens.lock().await.access_token.is_empty() {
            self.refresh_access_token().await?;
        }
        Ok(self.tokens.lock().await.access_token.clone())
    }

    async fn refresh_access_token(&self) -> GraphResult<()> {
        let refresh = self
            .tokens
            .lock()
            .await
            .refresh_token
            .clone()
            .ok_or_else(|| GraphError::Http {
                status: 401,
                message: "no refresh token; reconnect required".into(),
            })?;
        let fresh = auth::refresh(&self.client_id, &self.token_url, &refresh, &self.http)
            .await
            .map_err(|err| {
                warn!(?err, "refresh-token grant failed");
                not_renewed(err)
            })?;
        let mut guard = self.tokens.lock().await;
        guard.access_token = fresh.access_token;
        if let Some(rt) = fresh.refresh_token {
            guard.refresh_token = Some(rt);
        }
        guard.expires_at = fresh.expires_at;
        Ok(())
    }
}

/// Why the sign-in was not renewed, as the answer of the request that needed
/// it: Graph had answered that request 401 or was never sent it, so it was not
/// carried out.
///
/// A token endpoint that answered 400 or 401 — a revoked or expired grant
/// (`invalid_grant`), a client it does not know — or 403 refused the sign-in:
/// said as a 401, the request reads as a sign-in failure. As its own status, a
/// write read it as the calendar server refusing the change (decision 147). A
/// throttled one says so, with the wait it named (decision 270). Anything else
/// leaves the request unreached: the endpoint's 404 is not the event's, which
/// a delete takes for done, and its 500 does not leave a change unsure.
fn not_renewed(err: GraphError) -> GraphError {
    match err {
        GraphError::Http {
            status: status @ (400 | 401 | 403),
            message,
        } => GraphError::Http {
            status: 401,
            message: format!("token refresh refused (HTTP {status}): {message}"),
        },
        busy @ GraphError::Busy { .. } => busy,
        other => GraphError::Unreached(format!("sign-in not renewed: {other}")),
    }
}

/// `err`, met by a read that a write waits for, as the answer to the write.
/// Graph did not turn the change down, which never got there: a 403 is a
/// sign-in failure, as for every read, and is said as a 401, since a write's
/// own 403 is the server's refusal (F7, DESIGN-write-operations.md §10). Any
/// other status a write reads as one is an answer Aperio did not expect. Where
/// the read's own answer was lost, the change was never sent.
fn read_before_write(err: GraphError) -> GraphError {
    match err {
        GraphError::Network(message) => GraphError::Unreached(message),
        GraphError::Http {
            status: 403,
            message,
        } => GraphError::Http {
            status: 401,
            message,
        },
        GraphError::Http { status, message }
            if cal_core::WriteRefusal::turned_down_by_status(status).is_some() =>
        {
            GraphError::Protocol(format!("HTTP {status}: {message}"))
        }
        other => other,
    }
}

/// How a status asks to slow down (decision 270): 429, which did nothing, and
/// 503 with a `Retry-After` header on a request that `writes` nothing — a write
/// answered 503 may have been carried out, so it stays unsure (critique P23).
/// `None` for every other answer.
pub(crate) fn throttled(
    status: u16,
    names_a_wait: bool,
    writes: bool,
) -> Option<cal_core::BusyDetail> {
    match status {
        429 => Some(cal_core::BusyDetail::TooManyRequests),
        503 if !writes && names_a_wait => Some(cal_core::BusyDetail::Unavailable),
        _ => None,
    }
}

/// What a failed answer says: a busy Graph where it asks to slow down
/// ([`throttled`]; `retry_after` is `Some` whenever the header is there,
/// [`retry_after`]), the status otherwise. The wait it names travels with the
/// busy refusal for the account's gate, which honours it from stage 1b-1b on
/// (DESIGN-write-operations.md §9.4.5a), never into a sentence (decision 278).
pub(crate) fn answer_error(
    status: u16,
    retry_after: Option<std::time::Duration>,
    text: &str,
    writes: bool,
) -> GraphError {
    match throttled(status, retry_after.is_some(), writes) {
        Some(detail) => {
            // The wait goes to the normal log, never into a sentence (278).
            tracing::info!(
                status,
                detail = detail.word(),
                ?retry_after,
                "graph asks to slow down"
            );
            GraphError::Busy {
                detail,
                retry_after,
            }
        }
        None => GraphError::Http {
            status,
            message: text.chars().take(300).collect(),
        },
    }
}

/// The wait a `Retry-After` header names, in seconds or as an HTTP date
/// ([`cal_core::retry_after`]). `Some` whenever the header is there, as Graph
/// throttles with it: zero where it names no wait still ahead (`0`, a date
/// gone by, a value no reader takes), which travels as no wait.
pub(crate) fn retry_after(headers: &reqwest::header::HeaderMap) -> Option<std::time::Duration> {
    let value = headers.get(reqwest::header::RETRY_AFTER)?;
    Some(
        value
            .to_str()
            .ok()
            .and_then(|value| cal_core::retry_after(value, chrono::Utc::now()))
            .unwrap_or_default(),
    )
}

async fn decode_json<T: DeserializeOwned>(
    response: reqwest::Response,
    writes: bool,
) -> GraphResult<T> {
    let status = response.status();
    let wait = retry_after(response.headers());
    let text = response.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(answer_error(status.as_u16(), wait, &text, writes));
    }
    serde_json::from_str(&text).map_err(|e| GraphError::Protocol(format!("json: {e}: {text}")))
}

// ── Reads ───────────────────────────────────────────────────────────────

pub async fn list_calendars(state: &ApiState) -> GraphResult<Vec<Calendar>> {
    let mut out = Vec::new();
    let mut next: Option<String> = Some("/me/calendars".into());
    while let Some(path) = next {
        let resp: CalendarListResponse = state.get_json(&path).await?;
        for entry in resp.value {
            out.push(map_calendar(entry));
        }
        next = resp.next_link;
    }
    Ok(out)
}

/// Range-scoped event read. We use the `/calendarView` endpoint
/// (`startDateTime` / `endDateTime` query params) so Graph expands
/// recurring events server-side. For the local, Google
/// and iCal adapters `cal_core::expansion` does it; for Graph it's
/// simpler to use the expanded view.
pub async fn get_events(
    state: &ApiState,
    calendar_id: &str,
    start: chrono::DateTime<chrono::Utc>,
    end: chrono::DateTime<chrono::Utc>,
) -> GraphResult<Vec<Event>> {
    let cal_enc = urlencoding(calendar_id);
    let path = format!(
        "/me/calendars/{cal_enc}/calendarView?startDateTime={tm}&endDateTime={tx}\
         &$top=500",
        tm = urlencoding(&start.to_rfc3339()),
        tx = urlencoding(&end.to_rfc3339()),
    );
    let mut out = Vec::new();
    let mut next: Option<String> = Some(path);
    while let Some(p) = next {
        let resp: EventListResponse = state.get_json(&p).await?;
        for entry in resp.value {
            if let Some(ev) = map_event(entry, calendar_id)? {
                out.push(ev);
            }
        }
        next = resp.next_link;
    }
    Ok(out)
}

/// Outcome of one `calendarView/delta` round: upserted/created rows,
/// the ids of removed rows, and the `@odata.deltaLink` to pass back next
/// time (stored opaquely by the host as the sync token).
#[derive(Debug, Default)]
pub struct EventDelta {
    pub changes: Vec<Event>,
    pub deletions: Vec<String>,
    pub new_token: Option<String>,
}

/// Bootstrap a delta sync: a full `calendarView/delta` over `[start,
/// end)` that also yields the initial `@odata.deltaLink`. The window is
/// baked into the returned link, so [`follow_events_delta`] doesn't
/// re-send it. Equivalent live set to [`get_events`]; used for the
/// no-token and expired-token (410) paths.
pub async fn initial_events_delta(
    state: &ApiState,
    calendar_id: &str,
    start: chrono::DateTime<chrono::Utc>,
    end: chrono::DateTime<chrono::Utc>,
) -> GraphResult<EventDelta> {
    let cal_enc = urlencoding(calendar_id);
    let first = format!(
        "/me/calendars/{cal_enc}/calendarView/delta?startDateTime={tm}&endDateTime={tx}",
        tm = urlencoding(&start.to_rfc3339()),
        tx = urlencoding(&end.to_rfc3339()),
    );
    drain_events_delta(state, first, calendar_id, start, end).await
}

/// Resume a delta sync from a stored `@odata.deltaLink`. The link is an
/// absolute Graph URL carrying the `$deltatoken` and the original window,
/// so we follow it as-is. A `410 Gone` (token aged out) surfaces as
/// `GraphError::Http { status: 410, .. }`; the caller re-bootstraps.
pub async fn follow_events_delta(
    state: &ApiState,
    delta_link: &str,
    calendar_id: &str,
    start: chrono::DateTime<chrono::Utc>,
    end: chrono::DateTime<chrono::Utc>,
) -> GraphResult<EventDelta> {
    drain_events_delta(state, delta_link.to_string(), calendar_id, start, end).await
}

/// Drain every page of a delta query starting at `first_url`, following
/// `@odata.nextLink` until the final page hands back `@odata.deltaLink`.
///
/// Each `value` element is either a live event or a tombstone
/// (`@removed`). Tombstones — and events that turned `isCancelled` — go
/// into `deletions` by id (already native). Live events map normally;
/// singles are range-filtered to `[start, end)`, recurring masters pass
/// (matching the full read and the other delta adapters). `calendarView`
/// already expands series server-side, so in practice every row is a
/// single — the master branch is just defensive.
async fn drain_events_delta(
    state: &ApiState,
    first_url: String,
    calendar_id: &str,
    start: chrono::DateTime<chrono::Utc>,
    end: chrono::DateTime<chrono::Utc>,
) -> GraphResult<EventDelta> {
    let mut delta = EventDelta::default();
    let mut next: Option<String> = Some(first_url);
    while let Some(p) = next {
        let resp: EventDeltaResponse = state.get_json(&p).await?;
        for raw in resp.value {
            // Tombstone: `{ "id": "…", "@removed": { "reason": "…" } }`.
            if raw.get("@removed").is_some() {
                if let Some(id) = raw.get("id").and_then(|v| v.as_str()) {
                    delta.deletions.push(id.to_string());
                }
                continue;
            }
            let entry: EventEntry = match serde_json::from_value(raw) {
                Ok(e) => e,
                Err(err) => {
                    // A row we can't parse shouldn't abort the whole drain
                    // — log and skip, same tolerance as the EWS read path.
                    warn!(?err, "skipping undecodable delta event row");
                    continue;
                }
            };
            // A cancellation arrives as a normal row with isCancelled=true;
            // `map_event` keeps it VISIBLE (flagged `cancelled`) rather than
            // dropping it. Genuine removals come as `@removed` tombstones,
            // handled above — so a `None` here is only a real map failure/skip.
            let id = entry.id.clone();
            match map_event(entry, calendar_id)? {
                Some(ev) if event_in_window(&ev, start, end) => delta.changes.push(ev),
                Some(_) => {} // live but outside the window — skip
                None => delta.deletions.push(id),
            }
        }
        // `@odata.deltaLink` only appears on the final page.
        if resp.delta_link.is_some() {
            delta.new_token = resp.delta_link;
        }
        next = resp.next_link;
    }
    Ok(delta)
}

/// Window predicate shared by the delta drain: recurring masters always
/// pass (the core's expander handles the visible window); singles must
/// overlap `[start, end)`.
fn event_in_window(
    ev: &Event,
    start: chrono::DateTime<chrono::Utc>,
    end: chrono::DateTime<chrono::Utc>,
) -> bool {
    ev.recurrence.is_some() || (ev.end >= start && ev.start < end)
}

// ── Writes ──────────────────────────────────────────────────────────────

pub async fn create_event(
    state: &ApiState,
    calendar_id: &str,
    new: NewEvent,
) -> GraphResult<Event> {
    // Graph takes no deleted occurrences with a new series: it is created bare
    // and they are deleted one by one (decisions 202-213, 225, 263-269). With
    // every one of them in the past (263) it is created as any series is, and
    // shows them again.
    let adjustments = if new.settles_in_steps() {
        series_steps::Adjustments::from_today(&new, chrono::Utc::now(), &chrono::Local)
    } else {
        series_steps::Adjustments::default()
    };
    if adjustments.is_empty() && adjustments.past() > 0 {
        tracing::info!(
            target: "adapter_microsoft_graph::write",
            past = adjustments.past(),
            "a series whose deleted occurrences all lie in the past shows them again"
        );
    }
    let budget = new.settle_budget();
    let transaction = new
        .key
        .clone()
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    crate::series_create::create(
        state,
        calendar_id,
        new,
        &adjustments,
        &chrono::Local,
        budget,
        series_steps::Pacing::DOUBLING,
        transaction,
    )
    .await
}

/// The id of the event a create of `event` under `key` made in the calendar,
/// `None` where it holds none
/// ([`cal_core::CalendarFeature::created_event_id`]). Looked for around its
/// start: one somebody moved farther since is not found, and Graph itself then
/// knows the key of a create sent again.
pub async fn created_event_id(
    state: &ApiState,
    calendar_id: &str,
    event: &NewEvent,
    key: &str,
) -> GraphResult<Option<String>> {
    let mut next = Some(crate::series_create::search_path(calendar_id, event.start));
    while let Some(path) = next {
        let page: crate::series_create::FoundPage = state.get_json(&path).await?;
        if let Some(id) = page.made_by(key) {
            return Ok(Some(id.to_owned()));
        }
        next = page.next_link;
    }
    Ok(None)
}

/// The event `event_id` as it is now, mapped as the calendar's read maps it.
pub async fn event_now(
    state: &ApiState,
    calendar_id: &str,
    event_id: &str,
) -> GraphResult<Option<Event>> {
    let path = format!("/me/events/{}", urlencoding(event_id));
    map_event(state.get_json(&path).await?, calendar_id)
}

pub async fn update_event(state: &ApiState, ev: &Event) -> GraphResult<Event> {
    // Graph's PATCH endpoint is mounted at `/me/events/{id}` —
    // there's no per-calendar variant. The event id is globally
    // unique within the mailbox.
    let id_enc = urlencoding(&ev.id);
    let path = format!("/me/events/{id_enc}");
    // Do not rewrite a description the user did not touch.
    //
    // Aperio's `Event.description` is PLAIN TEXT, but an Outlook body is
    // usually HTML — meeting invitations especially, with their dial-in blocks
    // and links. Sending the flattened text back would replace the server's
    // formatted body with its own plain-text shadow on every save, even one
    // that only moved the event by an hour. So: read what the server has,
    // flatten it exactly as the read path does, and if that equals what we are
    // about to send, omit `body` from the PATCH. Graph leaves an omitted
    // property untouched.
    //
    // The extra GET costs one round-trip per update and is worth it: the
    // alternative is silent, irreversible, server-side data loss. For the same
    // reason nothing is sent where it fails: the save says so, and waits if it
    // can.
    let current: EventEntry = state.get_json(&path).await.map_err(read_before_write)?;
    let body = body_for_update(&current, ev)?;

    let entry: EventEntry = state.patch_json(&path, &body).await?;
    map_event(entry, &ev.calendar_id)?
        .ok_or_else(|| GraphError::Protocol("update returned cancelled event".into()))
}

/// Whether the description the caller is about to write is the same text the
/// server already has, ignoring differences that survive neither the HTML
/// flattening nor a text field: trailing whitespace and line-ending style.
///
/// `None` and `Some("")` are the same thing here — an event with no description
/// and one with an empty description are indistinguishable to the user, and
/// treating them as different would rewrite the body on every save of an event
/// that never had one.
fn description_matches(server: Option<&str>, outgoing: Option<&str>) -> bool {
    fn norm(v: Option<&str>) -> String {
        v.unwrap_or_default()
            .replace("\r\n", "\n")
            .trim()
            .to_string()
    }
    norm(server) == norm(outgoing)
}

/// Build the PATCH body for an update, dropping `body` when the description is
/// the one already on the server. Split out from [`update_event`] so the
/// decision is unit-testable without an HTTP round-trip — it is the part that
/// prevents server-side data loss, so it deserves a direct test rather than one
/// that infers it from a serialised request.
fn body_for_update(current: &EventEntry, ev: &Event) -> GraphResult<EventWriteBody> {
    let mut body = event_to_body(ev)?;
    // Nothing to take away where the server holds no pattern: an occurrence,
    // or a series some other client made single already (decision 280).
    if matches!(body.recurrence, Some(None)) && current.recurrence.is_none() {
        body.recurrence = None;
    }
    let server_text = current
        .body
        .as_ref()
        .and_then(EventBodyRead::as_plain_text)
        .filter(|s| !s.is_empty())
        .or_else(|| current.body_preview.clone());
    if description_matches(server_text.as_deref(), ev.description.as_deref()) {
        body.body = None;
    }
    Ok(body)
}

pub async fn delete_event(state: &ApiState, event_id: &str) -> GraphResult<()> {
    let id_enc = urlencoding(event_id);
    let path = format!("/me/events/{id_enc}");
    state.delete_request(&path).await
}

/// `POST /me/events/{id}/cancel` — the ORGANIZER cancels a meeting: Graph
/// emails a cancellation to every attendee and marks the event cancelled.
/// Microsoft documents that the action moves the event to Deleted Items, and a
/// move gives an Outlook item a new id unless immutable ids are asked for
/// (this adapter does not), so the id may be gone afterwards. Organizer-only;
/// Graph rejects it for a non-organizer or a non-meeting. The caller
/// (`delete_event` with `send_cancellations`) pairs it with a follow-up DELETE
/// to remove the row wherever it still is, and takes a 404 there as done.
pub async fn cancel_event(state: &ApiState, event_id: &str) -> GraphResult<()> {
    let id_enc = urlencoding(event_id);
    let path = format!("/me/events/{id_enc}/cancel");
    // Graph accepts an optional `{ "Comment": "…" }`; we send none.
    #[derive(Serialize)]
    struct CancelBody {}
    state.post_no_content(&path, &CancelBody {}).await
}

/// RSVP via Graph's dedicated action endpoints
/// (`POST /me/events/{id}/accept|decline|tentativelyAccept`). `sendResponse`
/// controls whether Graph emails the reply to the organizer. `NeedsAction`
/// is not a respondable state (it's the absence of a reply).
pub async fn respond_to_event(
    state: &ApiState,
    event_id: &str,
    status: AttendeeStatus,
    send_response: bool,
) -> GraphResult<()> {
    let action = match status {
        AttendeeStatus::Accepted => "accept",
        AttendeeStatus::Declined => "decline",
        AttendeeStatus::Tentative => "tentativelyAccept",
        AttendeeStatus::NeedsAction => {
            return Err(GraphError::Protocol(
                "cannot RSVP with status needs-action".into(),
            ));
        }
    };
    let id_enc = urlencoding(event_id);
    let path = format!("/me/events/{id_enc}/{action}");

    #[derive(Serialize)]
    struct RespondBody {
        #[serde(rename = "sendResponse")]
        send_response: bool,
    }
    state
        .post_no_content(&path, &RespondBody { send_response })
        .await
}

/// `POST /me/calendar/getSchedule` — attendee availability. Each schedule's
/// `scheduleItems` carry a status (`free`/`tentative`/`busy`/`oof`/…); we
/// surface everything except `free` as a busy block. We request a UTC window;
/// Graph echoes `scheduleId` so we can map results back to emails.
/// The connected account's email via `GET /me`. Prefers `mail` (the
/// SMTP address); falls back to `userPrincipalName` (the login, usually
/// the same address). Used to decide whether the user is an attendee of
/// a meeting (RSVP gate).
pub async fn current_user_email(state: &ApiState) -> GraphResult<Option<String>> {
    #[derive(Deserialize)]
    struct Me {
        mail: Option<String>,
        #[serde(rename = "userPrincipalName")]
        user_principal_name: Option<String>,
    }
    let me: Me = state.get_json("/me").await?;
    Ok(me
        .mail
        .or(me.user_principal_name)
        .filter(|s| s.contains('@')))
}

pub async fn query_free_busy(
    state: &ApiState,
    emails: &[&str],
    range: DateRange,
) -> GraphResult<Vec<FreeBusy>> {
    let fmt = |dt: chrono::DateTime<chrono::Utc>| dt.format("%Y-%m-%dT%H:%M:%S").to_string();
    let body = GetScheduleRequest {
        schedules: emails.iter().map(|e| e.to_string()).collect(),
        start_time: ScheduleTime {
            date_time: fmt(range.start),
            time_zone: "UTC".into(),
        },
        end_time: ScheduleTime {
            date_time: fmt(range.end),
            time_zone: "UTC".into(),
        },
        availability_view_interval: 30,
    };
    let resp: GetScheduleResponse = state
        .post_query_json("/me/calendar/getSchedule", &body)
        .await?;
    let mut out = Vec::new();
    for info in resp.value {
        let mut slots = Vec::new();
        for item in &info.schedule_items {
            if item.status.eq_ignore_ascii_case("free") {
                continue;
            }
            slots.push(FreeBusySlot {
                start: item.start.to_utc()?,
                end: item.end.to_utc()?,
            });
        }
        out.push(FreeBusy {
            email: info.schedule_id,
            slots,
        });
    }
    Ok(out)
}

#[derive(Serialize)]
struct GetScheduleRequest {
    schedules: Vec<String>,
    #[serde(rename = "startTime")]
    start_time: ScheduleTime,
    #[serde(rename = "endTime")]
    end_time: ScheduleTime,
    #[serde(rename = "availabilityViewInterval")]
    availability_view_interval: u32,
}

#[derive(Serialize)]
struct ScheduleTime {
    #[serde(rename = "dateTime")]
    date_time: String,
    #[serde(rename = "timeZone")]
    time_zone: String,
}

#[derive(Deserialize)]
struct GetScheduleResponse {
    #[serde(default)]
    value: Vec<ScheduleInfo>,
}

#[derive(Deserialize)]
struct ScheduleInfo {
    #[serde(rename = "scheduleId", default)]
    schedule_id: String,
    #[serde(rename = "scheduleItems", default)]
    schedule_items: Vec<ScheduleItem>,
}

#[derive(Deserialize)]
struct ScheduleItem {
    #[serde(default)]
    status: String,
    start: GraphDateTime,
    end: GraphDateTime,
}

pub async fn rename_calendar(
    state: &ApiState,
    calendar_id: &str,
    new_name: &str,
) -> GraphResult<()> {
    let cal_enc = urlencoding(calendar_id);
    let path = format!("/me/calendars/{cal_enc}");
    let body = serde_json::json!({ "name": new_name });
    let _: serde_json::Value = state.patch_json(&path, &body).await?;
    Ok(())
}

/// Percent-encode for a URL path segment or query value: the RFC 3986
/// unreserved set passes through, everything else becomes `%HH`.
pub(crate) fn urlencoding(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn fixture_state(server_url: &str) -> ApiState {
        ApiState {
            tokens: Arc::new(Mutex::new(TokenSet {
                access_token: "initial-token".into(),
                refresh_token: Some("refresh-token".into()),
                expires_at: chrono::Utc::now() + chrono::Duration::hours(1),
                scope: None,
            })),
            client_id: "test-client".into(),
            http: reqwest::Client::new(),
            token_url: format!("{server_url}/token"),
            api_base: server_url.to_string(),
        }
    }

    /// An account that came from another device brings its refresh token alone, and is opened no
    /// differently on the first.
    #[tokio::test]
    async fn an_account_with_its_refresh_token_alone_gets_an_access_token_first() {
        let mut server = mockito::Server::new_async().await;
        let refresh = server
            .mock("POST", "/token")
            .match_body(mockito::Matcher::Regex("refresh_token=lasts".into()))
            .with_body(r#"{"access_token":"first-token","expires_in":3600}"#)
            .expect(1)
            .create_async()
            .await;
        let list = server
            .mock("GET", mockito::Matcher::Regex("^/me/calendars".into()))
            .match_header("authorization", "Bearer first-token")
            .with_body(r#"{"value":[]}"#)
            .expect(2)
            .create_async()
            .await;
        let state = fixture_state(&server.url());
        *state.tokens.lock().await = TokenSet::from_refresh("lasts".into());
        for _ in 0..2 {
            assert!(list_calendars(&state).await.unwrap().is_empty());
        }
        refresh.assert_async().await;
        list.assert_async().await;
    }

    #[tokio::test]
    async fn list_calendars_maps_response() {
        let mut server = mockito::Server::new_async().await;
        server
            .mock("GET", "/me/calendars")
            .with_status(200)
            .with_body(
                r##"{
                    "value": [
                        {"id": "AAAA", "name": "Main", "hexColor": "#0078d4", "canEdit": true},
                        {"id": "BBBB", "name": "Shared", "canEdit": false}
                    ]
                }"##,
            )
            .create_async()
            .await;
        let state = fixture_state(&server.url());
        let cals = list_calendars(&state).await.unwrap();
        assert_eq!(cals.len(), 2);
        assert_eq!(cals[0].name, "Main");
        assert!(!cals[0].read_only);
        assert!(cals[1].read_only);
    }

    #[tokio::test]
    async fn get_events_uses_calendar_view_with_range() {
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock(
                "GET",
                mockito::Matcher::Regex(
                    r"^/me/calendars/cal-1/calendarView\?startDateTime=.*endDateTime=".to_string(),
                ),
            )
            .with_status(200)
            .with_body(r#"{"value":[]}"#)
            .create_async()
            .await;
        let state = fixture_state(&server.url());
        let from = chrono::Utc.with_ymd_and_hms(2026, 5, 1, 0, 0, 0).unwrap();
        let to = chrono::Utc.with_ymd_and_hms(2026, 6, 1, 0, 0, 0).unwrap();
        let evs = get_events(&state, "cal-1", from, to).await.unwrap();
        assert!(evs.is_empty());
        m.assert_async().await;
    }

    fn delta_window() -> (chrono::DateTime<chrono::Utc>, chrono::DateTime<chrono::Utc>) {
        (
            chrono::Utc.with_ymd_and_hms(2026, 5, 1, 0, 0, 0).unwrap(),
            chrono::Utc.with_ymd_and_hms(2026, 6, 1, 0, 0, 0).unwrap(),
        )
    }

    #[tokio::test]
    async fn initial_events_delta_collects_events_and_delta_link() {
        let mut server = mockito::Server::new_async().await;
        let delta_link = format!(
            "{}/me/calendars/cal-1/calendarView/delta?$deltatoken=DT1",
            server.url()
        );
        let body = r##"{
          "value": [
            {"id":"e1","subject":"One","isAllDay":false,"isReminderOn":false,
             "start":{"dateTime":"2026-05-10T08:00:00","timeZone":"UTC"},
             "end":{"dateTime":"2026-05-10T09:00:00","timeZone":"UTC"}}
          ],
          "@odata.deltaLink": "DELTA_LINK"
        }"##
        .replace("DELTA_LINK", &delta_link);
        server
            .mock(
                "GET",
                mockito::Matcher::Regex(
                    r"^/me/calendars/cal-1/calendarView/delta\?startDateTime=".to_string(),
                ),
            )
            .with_status(200)
            .with_body(body)
            .create_async()
            .await;

        let state = fixture_state(&server.url());
        let (from, to) = delta_window();
        let delta = initial_events_delta(&state, "cal-1", from, to)
            .await
            .unwrap();
        assert_eq!(
            delta
                .changes
                .iter()
                .map(|e| e.id.as_str())
                .collect::<Vec<_>>(),
            ["e1"]
        );
        assert!(delta.deletions.is_empty());
        assert_eq!(delta.new_token.as_deref(), Some(delta_link.as_str()));
    }

    #[tokio::test]
    async fn follow_events_delta_splits_changes_and_removals() {
        let mut server = mockito::Server::new_async().await;
        let prev_link = format!(
            "{}/me/calendars/cal-1/calendarView/delta?$deltatoken=DT1",
            server.url()
        );
        let next_link = format!(
            "{}/me/calendars/cal-1/calendarView/delta?$deltatoken=DT2",
            server.url()
        );
        // e1 updated (in window) → change; e2 tombstone → deletion;
        // e3 isCancelled (in window) → change, flagged cancelled (stays visible,
        // reminder-free); e4 out of window → skipped.
        let body = r##"{
          "value": [
            {"id":"e1","subject":"Updated","isAllDay":false,"isReminderOn":false,
             "start":{"dateTime":"2026-05-10T08:00:00","timeZone":"UTC"},
             "end":{"dateTime":"2026-05-10T09:00:00","timeZone":"UTC"}},
            {"id":"e2","@removed":{"reason":"deleted"}},
            {"id":"e3","subject":"Canceled: Gone","isCancelled":true,"isAllDay":false,"isReminderOn":false,
             "start":{"dateTime":"2026-05-12T08:00:00","timeZone":"UTC"},
             "end":{"dateTime":"2026-05-12T09:00:00","timeZone":"UTC"}},
            {"id":"e4","subject":"Far","isAllDay":false,"isReminderOn":false,
             "start":{"dateTime":"2030-01-01T08:00:00","timeZone":"UTC"},
             "end":{"dateTime":"2030-01-01T09:00:00","timeZone":"UTC"}}
          ],
          "@odata.deltaLink": "NEXT_LINK"
        }"##
        .replace("NEXT_LINK", &next_link);
        server
            .mock(
                "GET",
                mockito::Matcher::Regex(r"deltatoken=DT1".to_string()),
            )
            .with_status(200)
            .with_body(body)
            .create_async()
            .await;

        let state = fixture_state(&server.url());
        let (from, to) = delta_window();
        let delta = follow_events_delta(&state, &prev_link, "cal-1", from, to)
            .await
            .unwrap();
        let mut changed = delta
            .changes
            .iter()
            .map(|e| e.id.as_str())
            .collect::<Vec<_>>();
        changed.sort_unstable();
        assert_eq!(changed, ["e1", "e3"]);
        // e3 rides in as a change but flagged cancelled (visible, reminder-free).
        let e3 = delta.changes.iter().find(|e| e.id == "e3").unwrap();
        assert!(e3.cancelled);
        assert_eq!(delta.deletions, vec!["e2".to_string()]);
        assert_eq!(delta.new_token.as_deref(), Some(next_link.as_str()));
    }

    #[tokio::test]
    async fn follow_events_delta_410_bubbles_as_http() {
        let mut server = mockito::Server::new_async().await;
        let stale = format!(
            "{}/me/calendars/cal-1/calendarView/delta?$deltatoken=STALE",
            server.url()
        );
        server
            .mock(
                "GET",
                mockito::Matcher::Regex(r"deltatoken=STALE".to_string()),
            )
            .with_status(410)
            .with_body(r#"{"error":{"code":"syncStateNotFound"}}"#)
            .create_async()
            .await;
        let state = fixture_state(&server.url());
        let (from, to) = delta_window();
        let err = follow_events_delta(&state, &stale, "cal-1", from, to)
            .await
            .unwrap_err();
        assert!(matches!(err, GraphError::Http { status: 410, .. }));
    }

    /// Build an Event for the update tests without spelling out 20 fields.
    fn event_fixture(description: Option<&str>) -> Event {
        serde_json::from_value(serde_json::json!({
            "id": "ev1",
            "calendar_id": "cal-1",
            "title": "Weekly",
            "description": description,
            "location": null,
            "start": "2026-05-25T10:00:00Z",
            "end": "2026-05-25T10:30:00Z",
            "all_day": false,
            "recurrence": null,
            "color_label": null,
            "reminders": [],
            "sound": null,
            "attendees": [],
            "created_at": "2026-05-01T00:00:00Z",
            "updated_at": "2026-05-01T00:00:00Z",
            "etag": null,
        }))
        .expect("event fixture")
    }

    const SERVER_EVENT_HTML: &str = r##"{
        "id": "ev1",
        "subject": "Weekly",
        "isAllDay": false,
        "isReminderOn": false,
        "bodyPreview": "Join the meeting Code 1234",
        "body": {
            "contentType": "html",
            "content": "<html><body><p>Join the meeting</p><p>Code 1234</p></body></html>"
        },
        "start": {"dateTime": "2026-05-25T10:00:00", "timeZone": "UTC"},
        "end":   {"dateTime": "2026-05-25T10:30:00", "timeZone": "UTC"}
    }"##;

    #[test]
    fn update_omits_the_body_when_the_description_was_not_touched() {
        // THE regression this whole change exists for. The user moved the
        // event, not its description — so the formatted HTML body on the server
        // must survive, which means the PATCH carries no `body` at all.
        let current: EventEntry = serde_json::from_str(SERVER_EVENT_HTML).expect("entry");
        // What the editor round-trips back: the flattened text it was shown.
        let ev = event_fixture(Some("Join the meeting\nCode 1234"));
        let body = body_for_update(&current, &ev).expect("body");
        assert!(
            body.body.is_none(),
            "an untouched description must not be written back"
        );
        assert_eq!(
            body.subject.as_deref(),
            Some("Weekly"),
            "the rest still goes"
        );
        // And the serialised request really has no `body` key — `body` is
        // `skip_serializing_if = "Option::is_none"`, but that is the property
        // the fix depends on, so assert it rather than assume it.
        let json = serde_json::to_string(&body).expect("serialise");
        assert!(!json.contains("\"body\""), "serialised as {json}");
    }

    #[test]
    fn update_omits_the_body_for_an_event_that_never_had_a_description() {
        // `None` on both sides must also count as unchanged, or every save of a
        // description-less event would write an empty body.
        let current: EventEntry = serde_json::from_value(serde_json::json!({
            "id": "ev1",
            "subject": "Weekly",
            "isAllDay": false,
            "isReminderOn": false,
            "start": {"dateTime": "2026-05-25T10:00:00", "timeZone": "UTC"},
            "end":   {"dateTime": "2026-05-25T10:30:00", "timeZone": "UTC"},
        }))
        .expect("entry");
        let body = body_for_update(&current, &event_fixture(None)).expect("body");
        assert!(body.body.is_none());
    }

    /// Decision 280: the pattern goes with `null` while the server still holds
    /// one; where it holds none (an occurrence, or a series another client
    /// made single already) there is nothing to take away.
    #[test]
    fn update_takes_a_pattern_away_only_where_the_server_has_one() {
        let single: EventEntry = serde_json::from_str(SERVER_EVENT_HTML).expect("entry");
        let series: EventEntry = serde_json::from_value(serde_json::json!({
            "id": "ev1",
            "subject": "Weekly",
            "isAllDay": false,
            "isReminderOn": false,
            "start": {"dateTime": "2026-05-25T10:00:00", "timeZone": "UTC"},
            "end":   {"dateTime": "2026-05-25T10:30:00", "timeZone": "UTC"},
            "recurrence": {
                "pattern": {"type": "weekly", "interval": 1, "daysOfWeek": ["monday"]},
                "range": {"type": "noEnd", "startDate": "2026-05-25"}
            }
        }))
        .expect("entry");
        let made_single = Event {
            clear_recurrence: true,
            ..event_fixture(None)
        };
        let null = |body: &EventWriteBody| {
            serde_json::to_value(body)
                .expect("serialise")
                .get("recurrence")
                == Some(&serde_json::Value::Null)
        };
        assert!(null(&body_for_update(&series, &made_single).expect("body")));
        let body = body_for_update(&single, &made_single).expect("body");
        assert!(body.recurrence.is_none(), "nothing to take away");
        let body = body_for_update(&series, &event_fixture(None)).expect("body");
        assert!(body.recurrence.is_none(), "no signal, no delete");
    }

    #[tokio::test]
    async fn update_sends_the_body_when_the_description_really_changed() {
        let mut server = mockito::Server::new_async().await;
        let get = server
            .mock("GET", "/me/events/ev1")
            .with_status(200)
            .with_body(SERVER_EVENT_HTML)
            .create_async()
            .await;
        let patch = server
            .mock("PATCH", "/me/events/ev1")
            .match_body(mockito::Matcher::Regex(
                r#""content":"Rewritten by the user""#.into(),
            ))
            .with_status(200)
            .with_body(SERVER_EVENT_HTML)
            .create_async()
            .await;

        let state = fixture_state(&server.url());
        let ev = event_fixture(Some("Rewritten by the user"));
        update_event(&state, &ev).await.unwrap();

        get.assert_async().await;
        patch.assert_async().await;
    }

    /// Without the read nobody knows whether the description on the server is the
    /// one the user saw, with its formatting: nothing is sent.
    #[tokio::test]
    async fn a_failed_read_before_an_update_sends_nothing() {
        for status in [500, 404] {
            let mut server = mockito::Server::new_async().await;
            let _get = server
                .mock("GET", "/me/events/ev1")
                .with_status(status)
                .with_body("{}")
                .create_async()
                .await;
            let patch = server
                .mock("PATCH", "/me/events/ev1")
                .expect(0)
                .create_async()
                .await;
            let state = fixture_state(&server.url());
            let err = update_event(&state, &event_fixture(Some("anything"))).await;
            let as_answered = matches!(
                err, Err(GraphError::Http { status: said, .. }) if usize::from(said) == status
            );
            assert!(as_answered, "{status}: {err:?}");
            patch.assert_async().await;
        }
    }

    /// What the read before a write met is not Graph's answer to the write.
    #[test]
    fn a_read_before_a_write_turned_nothing_down() {
        let answered = |status| {
            read_before_write(GraphError::Http {
                status,
                message: "no".into(),
            })
        };
        assert!(matches!(
            answered(403),
            GraphError::Http { status: 401, .. }
        ));
        assert!(matches!(answered(400), GraphError::Protocol(_)));
        assert!(matches!(
            answered(404),
            GraphError::Http { status: 404, .. }
        ));
        let lost = read_before_write(GraphError::Network("timed out".into()));
        assert!(matches!(&lost, GraphError::Unreached(m) if m == "timed out"));
    }

    /// A single in Berlin is PATCHed in Berlin, at its wall time, and an
    /// answer that names the zone by its Windows id is read
    /// (DESIGN-event-time-zone.md, T3 and T4): a write that landed must not
    /// read as failed.
    #[tokio::test]
    async fn a_single_is_updated_in_its_zone_and_a_windows_answer_is_read() {
        let mut server = mockito::Server::new_async().await;
        let get = server
            .mock("GET", "/me/events/ev1")
            .with_status(200)
            .with_body(SERVER_EVENT_HTML)
            .create_async()
            .await;
        let patch = server
            .mock("PATCH", "/me/events/ev1")
            .match_body(mockito::Matcher::PartialJson(serde_json::json!({
                "start": {"dateTime": "2026-05-25T12:00:00", "timeZone": "Europe/Berlin"},
                "end": {"dateTime": "2026-05-25T12:30:00", "timeZone": "Europe/Berlin"}
            })))
            .with_status(200)
            .with_body(
                r#"{
                    "id": "ev1",
                    "subject": "Weekly",
                    "isAllDay": false,
                    "start": {"dateTime": "2026-05-25T12:00:00.0000000", "timeZone": "W. Europe Standard Time"},
                    "end":   {"dateTime": "2026-05-25T12:30:00.0000000", "timeZone": "W. Europe Standard Time"},
                    "originalStartTimeZone": "W. Europe Standard Time",
                    "originalEndTimeZone": "W. Europe Standard Time"
                }"#,
            )
            .create_async()
            .await;

        let state = fixture_state(&server.url());
        let ev = Event {
            tzid: Some("Europe/Berlin".into()),
            end_tzid: Some("Europe/Berlin".into()),
            ..event_fixture(None)
        };
        let updated = update_event(&state, &ev).await.unwrap();
        get.assert_async().await;
        patch.assert_async().await;
        assert_eq!(updated.start, ev.start);
        assert_eq!(
            (updated.tzid.as_deref(), updated.end_tzid.as_deref()),
            (Some("Europe/Berlin"), Some("Europe/Berlin"))
        );
        assert!(!updated.zones_read_only, "a single's zones are its own");
    }

    /// H4: the answer to a saved occurrence is read like every row, so the
    /// row the save returns is marked and has no zones, as the next read
    /// gives it, even where the row sent is unmarked and carries zones (as an
    /// editor could send it): the answer decides, not the row sent.
    #[tokio::test]
    async fn an_occurrence_patched_reads_back_marked_without_zones() {
        let mut server = mockito::Server::new_async().await;
        let get = server
            .mock("GET", "/me/events/ev1")
            .with_status(200)
            .with_body(SERVER_EVENT_HTML)
            .create_async()
            .await;
        let patch = server
            .mock("PATCH", "/me/events/ev1")
            .with_status(200)
            .with_body(
                r#"{
                    "id": "ev1",
                    "subject": "Weekly",
                    "type": "exception",
                    "seriesMasterId": "master-1",
                    "isAllDay": false,
                    "start": {"dateTime": "2026-05-25T12:00:00.0000000", "timeZone": "W. Europe Standard Time"},
                    "end":   {"dateTime": "2026-05-25T12:30:00.0000000", "timeZone": "W. Europe Standard Time"},
                    "originalStartTimeZone": "W. Europe Standard Time",
                    "originalEndTimeZone": "W. Europe Standard Time"
                }"#,
            )
            .create_async()
            .await;

        let state = fixture_state(&server.url());
        let ev = Event {
            tzid: Some("Europe/Berlin".into()),
            end_tzid: Some("Europe/Berlin".into()),
            ..event_fixture(None)
        };
        assert!(!ev.zones_read_only);
        let updated = update_event(&state, &ev).await.unwrap();
        get.assert_async().await;
        patch.assert_async().await;
        assert!(updated.zones_read_only);
        assert_eq!((updated.tzid, updated.end_tzid), (None, None));
    }

    #[test]
    fn description_matches_ignores_line_endings_and_empty_versus_absent() {
        assert!(description_matches(Some("a\r\nb"), Some("a\nb")));
        assert!(description_matches(Some("text  \n"), Some("text")));
        assert!(description_matches(None, Some("")));
        assert!(description_matches(Some(""), None));
        assert!(description_matches(None, None));
        assert!(!description_matches(Some("old"), Some("new")));
    }

    #[tokio::test]
    async fn a_raw_request_brings_back_any_answer() {
        let mut server = mockito::Server::new_async().await;
        let patch = server
            .mock("PATCH", "/me/events/s1")
            .match_header("authorization", "Bearer initial-token")
            .match_header("content-type", "application/json")
            .match_body(mockito::Matcher::Json(serde_json::json!({"attendees": []})))
            .with_status(503)
            .with_header("retry-after", "3")
            .with_body(r#"{"error":{"code":"ServiceUnavailable"}}"#)
            .create_async()
            .await;
        // A wait of nothing is none.
        let bare = server
            .mock("DELETE", "/me/events/s1")
            .match_header("content-type", mockito::Matcher::Missing)
            .with_status(429)
            .with_header("retry-after", "0")
            .create_async()
            .await;
        let state = fixture_state(&server.url());
        let answer = state
            .send_raw(
                reqwest::Method::PATCH,
                "/me/events/s1",
                Some(&serde_json::json!({"attendees": []})),
            )
            .await
            .unwrap();
        patch.assert_async().await;
        // Not an error: the run judges the status.
        assert_eq!(answer.status, 503);
        assert_eq!(answer.retry_after, Some(std::time::Duration::from_secs(3)));
        assert!(answer.body.contains("ServiceUnavailable"));
        let answer = state
            .send_raw(reqwest::Method::DELETE, "/me/events/s1", None)
            .await
            .unwrap();
        bare.assert_async().await;
        assert_eq!((answer.status, answer.retry_after), (429, None));
    }

    /// The next page of a listing is asked for by the whole address Graph
    /// names.
    #[tokio::test]
    async fn a_raw_request_takes_a_whole_address() {
        let mut server = mockito::Server::new_async().await;
        let page = server
            .mock("GET", "/me/events/s1/instances?$skip=2")
            .with_status(200)
            .with_body("{}")
            .create_async()
            .await;
        let state = fixture_state(&server.url());
        let next = format!("{}/me/events/s1/instances?$skip=2", server.url());
        let answer = state
            .send_raw(reqwest::Method::GET, &next, None)
            .await
            .unwrap();
        page.assert_async().await;
        assert_eq!(answer.status, 200);
    }

    /// Graph's answer to the token request, and what the raw request it held
    /// up comes to.
    async fn raw_after_401(token_status: u16, token_body: &str) -> GraphResult<Answer> {
        let mut server = mockito::Server::new_async().await;
        let _stale = server
            .mock("GET", "/me/events/s1")
            .match_header("authorization", "Bearer initial-token")
            .with_status(401)
            .expect(1)
            .create_async()
            .await;
        let _token = server
            .mock("POST", "/token")
            .with_status(token_status.into())
            .with_header("retry-after", "30")
            .with_body(token_body)
            .create_async()
            .await;
        let _fresh = server
            .mock("GET", "/me/events/s1")
            .match_header("authorization", "Bearer fresh-token")
            .with_status(200)
            .with_body("{}")
            .create_async()
            .await;
        fixture_state(&server.url())
            .send_raw(reqwest::Method::GET, "/me/events/s1", None)
            .await
    }

    #[tokio::test]
    async fn a_raw_request_renews_the_sign_in_or_was_not_carried_out() {
        let renewed = r#"{"access_token":"fresh-token","expires_in":3600,"token_type":"Bearer"}"#;
        assert_eq!(raw_after_401(200, renewed).await.unwrap().status, 200);
        // Refused: the sign-in has to be renewed by hand, as everywhere.
        for status in [400, 401, 403] {
            let err = raw_after_401(status, r#"{"error":"invalid_grant"}"#)
                .await
                .unwrap_err();
            assert!(
                matches!(err, GraphError::Http { status: 401, .. }),
                "{status}: {err:?}"
            );
        }
        // Throttled: busy, with the wait the token endpoint named.
        let err = raw_after_401(429, "{}").await.unwrap_err();
        assert!(
            matches!(
                err,
                GraphError::Busy { retry_after: Some(wait), .. }
                    if wait == std::time::Duration::from_secs(30)
            ),
            "{err:?}"
        );
        // Failed: never an answer that was lost.
        let err = raw_after_401(500, "{}").await.unwrap_err();
        assert!(
            matches!(&err, GraphError::Unreached(m) if m.starts_with("sign-in not renewed: ")),
            "{err:?}"
        );
    }

    /// A series of three weeks from `first` on, its second occurrence deleted.
    fn three_weeks(first: chrono::DateTime<chrono::Utc>) -> NewEvent {
        NewEvent {
            organized_elsewhere: false,
            organizer: None,
            title: "Teamrunde".into(),
            description: None,
            location: None,
            start: first,
            end: first + chrono::Duration::hours(1),
            all_day: false,
            recurrence: Some(cal_core::EventRecurrence {
                rrule: "FREQ=WEEKLY;COUNT=3".into(),
                exceptions: vec![first + chrono::Duration::weeks(1)],
            }),
            tzid: Some("UTC".into()),
            end_tzid: Some("UTC".into()),
            color_label: None,
            color_hex: None,
            reminders: vec![],
            sound: None,
            attendees: vec!["Lea <lea@example.com>".into()],
            send_invitations: true,
            uid_to_keep: None,
            key: None,
            resumes: None,
            keeps_invitation: false,
            invites_by_file: false,
            changed_occurrences: Vec::new(),
        }
    }

    /// Graph's answer naming the series `s1` of [`three_weeks`].
    fn series_row(first: chrono::DateTime<chrono::Utc>) -> String {
        let day = first.format("%Y-%m-%d");
        serde_json::json!({
            "id": "s1",
            "@odata.etag": "W/\"2\"",
            "type": "seriesMaster",
            "subject": "Teamrunde",
            "isAllDay": false,
            "isReminderOn": false,
            "start": {"dateTime": format!("{day}T09:00:00"), "timeZone": "UTC"},
            "end": {"dateTime": format!("{day}T10:00:00"), "timeZone": "UTC"},
            "recurrence": {
                "pattern": {
                    "type": "weekly",
                    "interval": 1,
                    "daysOfWeek": [first.format("%A").to_string().to_lowercase()],
                },
                "range": {
                    "type": "numbered",
                    "startDate": day.to_string(),
                    "numberOfOccurrences": 3,
                },
            },
        })
        .to_string()
    }

    /// Nine o'clock UTC, `days` from today.
    fn nine_o_clock(days: i64) -> chrono::DateTime<chrono::Utc> {
        let day = chrono::Utc::now().date_naive() + chrono::Duration::days(days);
        day.and_hms_opt(9, 0, 0).unwrap().and_utc()
    }

    /// Through the real requests: created bare under a transaction, the
    /// deleted occurrence deleted and seen to be gone, then the invitation.
    #[tokio::test]
    async fn a_new_series_with_a_deleted_occurrence_is_written_in_steps() {
        let first = nine_o_clock(30);
        let mut server = mockito::Server::new_async().await;
        let created = server
            .mock("POST", "/me/calendars/cal-1/events")
            .match_request(|request| {
                let body: serde_json::Value =
                    serde_json::from_slice(request.body().unwrap()).unwrap();
                body.get("attendees").is_none()
                    && body["transactionId"]
                        .as_str()
                        .is_some_and(|t| t.len() == 36)
            })
            .with_status(201)
            .with_body(series_row(first))
            .expect(1)
            .create_async()
            .await;
        let listing = |weeks: &[i64]| {
            let rows: Vec<_> = weeks
                .iter()
                .map(|week| {
                    let at = first + chrono::Duration::weeks(*week);
                    serde_json::json!({
                        "id": format!("o{week}"),
                        "type": "occurrence",
                        "originalStart": at.to_rfc3339(),
                    })
                })
                .collect();
            serde_json::json!({ "value": rows }).to_string()
        };
        let instances = || mockito::Matcher::Regex(r"^/me/events/s1/instances\?".into());
        let before = server
            .mock("GET", instances())
            .with_body(listing(&[0, 1, 2]))
            .expect(1)
            .create_async()
            .await;
        let after = server
            .mock("GET", instances())
            .with_body(listing(&[0, 2]))
            .expect_at_least(1)
            .create_async()
            .await;
        let deleted = server
            .mock("DELETE", "/me/events/o1")
            .with_status(204)
            .expect(1)
            .create_async()
            .await;
        let invited = server
            .mock("PATCH", "/me/events/s1")
            .match_request(|request| {
                let body: serde_json::Value =
                    serde_json::from_slice(request.body().unwrap()).unwrap();
                body.as_object().is_some_and(|fields| fields.len() == 1)
                    && body["attendees"][0]["emailAddress"]["address"] == "lea@example.com"
            })
            .with_body(series_row(first))
            .expect(1)
            .create_async()
            .await;
        let read = server
            .mock(
                "GET",
                mockito::Matcher::Regex(r"^/me/events/s1(\?.*)?$".into()),
            )
            .with_body(series_row(first))
            .create_async()
            .await;
        let state = fixture_state(&server.url());
        let stored = create_event(&state, "cal-1", three_weeks(first))
            .await
            .unwrap();
        for request in [created, before, after, deleted, invited, read] {
            request.assert_async().await;
        }
        assert_eq!(stored.id, "s1");
        assert_eq!(stored.calendar_id, "cal-1");
        assert_eq!(stored.etag.as_deref(), Some("W/\"2\""));
        assert_eq!(
            stored.recurrence.map(|r| r.exceptions),
            Some(vec![first + chrono::Duration::weeks(1)]),
            "what was deleted is told with the series"
        );
    }

    /// Deleted occurrences that all lie in the past cost no steps (263): the
    /// series is created as any other is, its invitees with it.
    #[tokio::test]
    async fn a_new_series_deleted_only_in_the_past_is_created_in_one_request() {
        let first = nine_o_clock(-10);
        let mut server = mockito::Server::new_async().await;
        let created = server
            .mock("POST", "/me/calendars/cal-1/events")
            .match_request(|request| {
                let body: serde_json::Value =
                    serde_json::from_slice(request.body().unwrap()).unwrap();
                body.get("attendees").is_some() && body["transactionId"] == "the-key"
            })
            .with_status(201)
            .with_body(series_row(first))
            .expect(1)
            .create_async()
            .await;
        let state = fixture_state(&server.url());
        let mut new = three_weeks(first);
        new.key = Some("the-key".into());
        let stored = create_event(&state, "cal-1", new).await.unwrap();
        created.assert_async().await;
        assert_eq!(stored.id, "s1");
    }

    #[tokio::test]
    async fn create_event_posts_to_calendar_events() {
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("POST", "/me/calendars/cal-1/events")
            .match_body(mockito::Matcher::AllOf(vec![
                mockito::Matcher::Regex("\"subject\":\"Standup\"".into()),
                mockito::Matcher::Regex("\"transactionId\":\"[0-9a-f-]{36}\"".into()),
            ]))
            .with_status(200)
            .with_body(
                r##"{
                    "id": "ev1",
                    "subject": "Standup",
                    "isAllDay": false,
                    "isReminderOn": false,
                    "start": {"dateTime": "2026-05-25T10:00:00", "timeZone": "UTC"},
                    "end":   {"dateTime": "2026-05-25T10:30:00", "timeZone": "UTC"}
                }"##,
            )
            .create_async()
            .await;
        let state = fixture_state(&server.url());
        let new = NewEvent {
            organized_elsewhere: false,
            organizer: None,
            title: "Standup".into(),
            description: None,
            location: None,
            start: chrono::Utc.with_ymd_and_hms(2026, 5, 25, 10, 0, 0).unwrap(),
            end: chrono::Utc
                .with_ymd_and_hms(2026, 5, 25, 10, 30, 0)
                .unwrap(),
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
            key: None,
            resumes: None,
            keeps_invitation: false,
            invites_by_file: false,
            changed_occurrences: Vec::new(),
        };
        let ev = create_event(&state, "cal-1", new).await.unwrap();
        assert_eq!(ev.id, "ev1");
        m.assert_async().await;
    }

    /// Whether an earlier try made the event: every page of the calendar's
    /// events around its start, each compared by the key it was made under.
    #[tokio::test]
    async fn an_event_an_earlier_try_made_is_found_by_its_key() {
        let first = nine_o_clock(3);
        let mut event = three_weeks(first);
        event.key = Some("the-key".into());
        for (second, found) in [
            (
                r#"{"value":[{"id":"mine","transactionId":"the-key"}]}"#,
                Some("mine"),
            ),
            (
                r#"{"value":[{"id":"theirs","transactionId":"another"}]}"#,
                None,
            ),
        ] {
            let mut server = mockito::Server::new_async().await;
            let more = format!("{}/more", server.url());
            let page = serde_json::json!({
                "value": [{ "id": "other" }],
                "@odata.nextLink": more,
            });
            let searched = server
                .mock("GET", "/me/calendars/cal-1/events")
                .match_query(mockito::Matcher::Any)
                .with_body(page.to_string())
                .expect(1)
                .create_async()
                .await;
            let next = server
                .mock("GET", "/more")
                .with_body(second)
                .expect(1)
                .create_async()
                .await;
            let state = fixture_state(&server.url());
            let id = created_event_id(&state, "cal-1", &event, "the-key").await;
            searched.assert_async().await;
            next.assert_async().await;
            assert_eq!(id.unwrap().as_deref(), found);
        }
        // A calendar that could not be read says nothing.
        let mut server = mockito::Server::new_async().await;
        server
            .mock("GET", "/me/calendars/cal-1/events")
            .match_query(mockito::Matcher::Any)
            .with_status(503)
            .create_async()
            .await;
        let state = fixture_state(&server.url());
        assert!(created_event_id(&state, "cal-1", &event, "the-key")
            .await
            .is_err());
    }

    #[tokio::test]
    async fn delete_event_hits_me_events_id() {
        let mut server = mockito::Server::new_async().await;
        server
            .mock("DELETE", "/me/events/ev-x")
            .with_status(204)
            .create_async()
            .await;
        let state = fixture_state(&server.url());
        delete_event(&state, "ev-x").await.unwrap();
    }

    #[tokio::test]
    async fn cancel_event_posts_to_cancel_action() {
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("POST", "/me/events/ev-x/cancel")
            .with_status(202)
            .create_async()
            .await;
        let state = fixture_state(&server.url());
        cancel_event(&state, "ev-x").await.unwrap();
        m.assert_async().await;
    }

    #[tokio::test]
    async fn query_free_busy_parses_schedule_items() {
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("POST", "/me/calendar/getSchedule")
            .match_body(mockito::Matcher::Regex(r#""schedules""#.into()))
            .with_status(200)
            .with_body(
                r##"{ "value": [
                    { "scheduleId": "alice@example.com", "scheduleItems": [
                        { "status": "busy",
                          "start": {"dateTime":"2026-05-25T10:00:00.0000000","timeZone":"UTC"},
                          "end":   {"dateTime":"2026-05-25T11:00:00.0000000","timeZone":"UTC"} },
                        { "status": "free",
                          "start": {"dateTime":"2026-05-25T12:00:00.0000000","timeZone":"UTC"},
                          "end":   {"dateTime":"2026-05-25T13:00:00.0000000","timeZone":"UTC"} }
                    ] }
                ] }"##,
            )
            .create_async()
            .await;
        let state = fixture_state(&server.url());
        let range = DateRange::new(
            "2026-05-25T09:00:00Z".parse().unwrap(),
            "2026-05-25T17:00:00Z".parse().unwrap(),
        );
        let fb = query_free_busy(&state, &["alice@example.com"], range)
            .await
            .unwrap();
        m.assert_async().await;
        assert_eq!(fb.len(), 1);
        assert_eq!(fb[0].email, "alice@example.com");
        // The "free" item is dropped; only the busy one remains.
        assert_eq!(fb[0].slots.len(), 1);
        assert_eq!(
            fb[0].slots[0].start.to_rfc3339(),
            "2026-05-25T10:00:00+00:00"
        );
    }

    #[tokio::test]
    async fn rename_calendar_patches_name() {
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("PATCH", "/me/calendars/cal-1")
            .match_body(mockito::Matcher::Regex("\"name\":\"Arbeit\"".into()))
            .with_status(200)
            .with_body(r##"{"id":"cal-1","name":"Arbeit"}"##)
            .create_async()
            .await;
        let state = fixture_state(&server.url());
        rename_calendar(&state, "cal-1", "Arbeit").await.unwrap();
        m.assert_async().await;
    }

    #[tokio::test]
    async fn respond_to_event_posts_to_accept_action() {
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("POST", "/me/events/EV-1/accept")
            .match_body(mockito::Matcher::Regex("\"sendResponse\":true".into()))
            .with_status(202)
            .expect(1)
            .create_async()
            .await;
        let state = fixture_state(&server.url());
        respond_to_event(&state, "EV-1", AttendeeStatus::Accepted, true)
            .await
            .unwrap();
        m.assert_async().await;
    }

    #[tokio::test]
    async fn respond_to_event_rejects_needs_action() {
        let state = fixture_state("http://unused.invalid");
        let err = respond_to_event(&state, "EV-1", AttendeeStatus::NeedsAction, false)
            .await
            .unwrap_err();
        assert!(matches!(err, GraphError::Protocol(_)));
    }

    #[tokio::test]
    async fn current_user_email_prefers_mail_then_upn() {
        let mut server = mockito::Server::new_async().await;
        server
            .mock("GET", "/me")
            .with_status(200)
            .with_body(
                r#"{"mail":"bob@contoso.com","userPrincipalName":"bob@contoso.onmicrosoft.com"}"#,
            )
            .create_async()
            .await;
        let state = fixture_state(&server.url());
        let email = current_user_email(&state).await.unwrap();
        assert_eq!(email.as_deref(), Some("bob@contoso.com"));
    }

    #[tokio::test]
    async fn current_user_email_falls_back_to_upn_when_mail_null() {
        let mut server = mockito::Server::new_async().await;
        server
            .mock("GET", "/me")
            .with_status(200)
            .with_body(r#"{"mail":null,"userPrincipalName":"carol@contoso.com"}"#)
            .create_async()
            .await;
        let state = fixture_state(&server.url());
        let email = current_user_email(&state).await.unwrap();
        assert_eq!(email.as_deref(), Some("carol@contoso.com"));
    }

    #[tokio::test]
    async fn get_json_refreshes_on_401() {
        let mut server = mockito::Server::new_async().await;
        server
            .mock("GET", "/me/calendars")
            .match_header("authorization", "Bearer initial-token")
            .with_status(401)
            .expect(1)
            .create_async()
            .await;
        server
            .mock("POST", "/token")
            .with_status(200)
            .with_body(r#"{"access_token":"new","expires_in":3600,"token_type":"Bearer"}"#)
            .expect(1)
            .create_async()
            .await;
        server
            .mock("GET", "/me/calendars")
            .match_header("authorization", "Bearer new")
            .with_status(200)
            .with_body(r#"{"value":[]}"#)
            .expect(1)
            .create_async()
            .await;
        let state = fixture_state(&server.url());
        let cals = list_calendars(&state).await.unwrap();
        assert!(cals.is_empty());
    }
}
