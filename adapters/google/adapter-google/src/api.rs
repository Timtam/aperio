//! Google Calendar REST API client.
//!
//! Wraps the v3 endpoints we need for read access plus the
//! transparent token-refresh dance: every request runs with the
//! current access token; before the first request of all, and on a
//! 401, we use the stored refresh token to mint a new access token
//! (`grant_type=refresh_token`), and after a 401 the request is
//! retried once. Refresh failures bubble out as
//! `GoogleError::Http { status: 401, .. }` so the trait-impl
//! mapping marks them as `Authentication` — the user is asked to
//! reconnect the account.

use std::sync::Arc;

use cal_core::series_cut::LastSlot;
use cal_core::{
    AttendeeStatus, Calendar, DateRange, Event, FreeBusy, FreeBusySlot, ItemRef, NewEvent,
};
use chrono::{DateTime, Duration, Utc};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;
use tracing::{debug, warn};
use url::Url;

pub(crate) use series_steps::Answer;

use crate::auth::{self, TokenSet, GOOGLE_TOKEN_URL};
use crate::error::{GoogleError, GoogleResult};
use crate::mapping::{
    all_day_slot, event_to_body, invitation_import_body, local_midnight, map_calendar, map_event,
    CalendarListResponse, EventEntry, EventListResponse,
};

const API_BASE: &str = "https://www.googleapis.com/calendar/v3";

/// Shared mutable state across API calls. Wrapped in `Arc<Mutex>`
/// so the adapter — itself shared behind `Arc<dyn CalendarFeature>`
/// in the registry — can mutate the token set during refresh
/// without the caller having to hold a write-lock.
#[derive(Debug, Clone)]
pub struct ApiState {
    pub tokens: Arc<Mutex<TokenSet>>,
    pub client_id: String,
    /// Google's token endpoint demands the OAuth client secret on
    /// every grant (auth-code exchange + refresh), even with PKCE
    /// in the mix — see `auth::run` for the chapter and verse.
    pub client_secret: String,
    pub http: reqwest::Client,
    /// Token endpoint. Production code passes the Google URL; tests
    /// inject mockito.
    pub token_url: String,
    /// API base URL — overridable for tests.
    pub api_base: String,
    /// People API base URL — overridable for tests.
    pub people_base: String,
    /// Tasks API base URL — overridable for tests.
    pub tasks_base: String,
}

impl ApiState {
    pub fn new(
        tokens: TokenSet,
        client_id: String,
        client_secret: String,
        http: reqwest::Client,
    ) -> Self {
        Self {
            tokens: Arc::new(Mutex::new(tokens)),
            client_id,
            client_secret,
            http,
            token_url: GOOGLE_TOKEN_URL.to_string(),
            api_base: API_BASE.to_string(),
            people_base: crate::contacts::PEOPLE_API_BASE.to_string(),
            tasks_base: crate::tasks::TASKS_API_BASE.to_string(),
        }
    }

    /// Send a GET, decode the JSON body, transparently refresh on
    /// 401. The closure builds the URL — accepting it as a fn so
    /// the retry doesn't accidentally reuse a stale URL when a
    /// caller embeds the access token in the URL itself (we don't,
    /// but defensive).
    pub async fn get_json<T: DeserializeOwned>(&self, path_and_query: &str) -> GoogleResult<T> {
        debug!(method = "GET", path = path_and_query, "google request");
        let url = self.build_url(path_and_query)?;
        let response = self
            .send_with_refresh(|access| self.http.get(url.clone()).bearer_auth(access))
            .await?;
        decode_json(response).await
    }

    /// POST a JSON body to `path`, return the decoded response.
    /// Same 401-refresh-and-retry-once semantics as `get_json`.
    pub async fn post_json<B: Serialize, T: DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
    ) -> GoogleResult<T> {
        debug!(method = "POST", path, "google request");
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
        decode_json(response).await
    }

    /// PATCH a JSON body. Same model as POST. With `seen`, only over that version
    /// (`If-Match`): Google answers 412 where the resource has another by now.
    pub async fn patch_json<B: Serialize, T: DeserializeOwned>(
        &self,
        path: &str,
        seen: Option<&str>,
        body: &B,
    ) -> GoogleResult<T> {
        debug!(method = "PATCH", path, "google request");
        let url = self.build_url(path)?;
        let json = serde_json::to_string(body)?;
        let response = self
            .send_with_refresh(|access| {
                let request = self
                    .http
                    .patch(url.clone())
                    .bearer_auth(access)
                    .header("content-type", "application/json")
                    .body(json.clone());
                only_over(request, seen)
            })
            .await?;
        decode_json(response).await
    }

    /// DELETE with no body, no response payload. Returns Ok(()) on
    /// any 2xx (including the typical 204 No Content). `seen` as for
    /// [`Self::patch_json`].
    pub async fn delete_request(&self, path: &str, seen: Option<&str>) -> GoogleResult<()> {
        debug!(method = "DELETE", path, "google request");
        let url = self.build_url(path)?;
        let response = self
            .send_with_refresh(|access| {
                only_over(self.http.delete(url.clone()).bearer_auth(access), seen)
            })
            .await?;
        let status = response.status();
        debug!(
            method = "DELETE",
            path,
            status = status.as_u16(),
            "google response"
        );
        if status.is_success() {
            return Ok(());
        }
        let retry_after = retry_after_of(response.headers());
        let text = response.text().await.unwrap_or_default();
        if let Some(turned_away) = throttled(
            status.as_u16(),
            retry_after,
            &text,
            cal_core::BusyReach::Family,
        ) {
            warn!(method = "DELETE", path, %turned_away, "google turned the request away");
            return Err(turned_away);
        }
        let message: String = text.chars().take(300).collect();
        warn!(
            method = "DELETE",
            path,
            status = status.as_u16(),
            body = %message,
            "google request failed"
        );
        Err(GoogleError::Http {
            status: status.as_u16(),
            message,
        })
    }

    /// One request as a new series written in steps sends it
    /// ([`crate::series_create`]): whatever status Google answers comes back
    /// as an [`Answer`], for the run to judge. Only a request that failed on
    /// its way is an error: one that never left ([`GoogleError::Unreached`],
    /// or [`GoogleError::NotBuilt`] when it could not be built), one whose
    /// answer was lost ([`GoogleError::Network`]), and one Google
    /// answered 401 whose sign-in could not be renewed ([`not_renewed`]).
    pub(crate) async fn send_raw(
        &self,
        method: reqwest::Method,
        path_and_query: &str,
        body: Option<&serde_json::Value>,
    ) -> GoogleResult<Answer> {
        debug!(method = %method, path = path_and_query, "google request");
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
        let retry_after = retry_after_of(response.headers());
        let body = response.text().await?;
        debug!(method = %method, path = path_and_query, status, "google response");
        Ok(Answer {
            status,
            retry_after,
            body,
        })
    }

    fn build_url(&self, path_and_query: &str) -> GoogleResult<Url> {
        Url::parse(&format!("{}{}", self.api_base, path_and_query))
            .map_err(|e| GoogleError::Config(format!("bad url: {e}")))
    }

    /// Common send-then-refresh-on-401 wrapper. Builds the request
    /// twice (once with current access token, once with a refreshed
    /// one) using a caller-provided closure. The closure receives
    /// the bearer token to attach and returns a `RequestBuilder` —
    /// keeping body construction in the caller so we don't have to
    /// genericise over body types here.
    ///
    /// `pub(crate)` so the tasks module can drive its own
    /// absolute-URL flow without duplicating the refresh logic. The
    /// public Calendar surface still uses the convenience wrappers
    /// above (`get_json`, `post_json`, …) — this lower-level entry
    /// stays internal because it requires the caller to build the
    /// full RequestBuilder themselves.
    pub(crate) async fn send_with_refresh<F>(&self, build: F) -> GoogleResult<reqwest::Response>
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
    async fn access(&self) -> GoogleResult<String> {
        if self.tokens.lock().await.access_token.is_empty() {
            self.refresh_access_token().await?;
        }
        if self.is_drive_alone().await {
            // Google would answer every request 403, which says nothing of the way out: signing
            // in again asks for all of it.
            return Err(GoogleError::Http {
                status: 401,
                message: "this account was connected for Drive storage only; reconnect it to use \
                          its calendars, tasks and contacts"
                    .into(),
            });
        }
        Ok(self.tokens.lock().await.access_token.clone())
    }

    /// Whether Google has said that this account was connected for Drive alone, as the retired
    /// Drive adapter did.
    async fn is_drive_alone(&self) -> bool {
        let tokens = self.tokens.lock().await;
        tokens.scope.as_deref().is_some_and(auth::is_drive_alone)
    }

    /// Whether this account has no address books: it was connected for Drive alone. Google
    /// says so with the first access token; where it cannot be asked now, the account has them.
    pub(crate) async fn has_no_contacts(&self) -> bool {
        let _ = self.access().await;
        self.is_drive_alone().await
    }

    /// Run the refresh-token grant and replace the in-memory token
    /// set. The refresh token typically lives in keychain across
    /// app restarts; the adapter only updates the in-memory copy
    /// here.
    async fn refresh_access_token(&self) -> GoogleResult<()> {
        let refresh = self
            .tokens
            .lock()
            .await
            .refresh_token
            .clone()
            .ok_or_else(|| GoogleError::Http {
                status: 401,
                message: "no refresh token; reconnect required".into(),
            })?;
        let fresh = auth::refresh(
            &self.client_id,
            &self.client_secret,
            &self.token_url,
            &refresh,
            &self.http,
        )
        .await
        .map_err(|err| {
            warn!(?err, "refresh-token grant failed");
            not_renewed(err)
        })?;
        let mut guard = self.tokens.lock().await;
        guard.access_token = fresh.access_token;
        // Google sometimes omits the refresh token in the response —
        // RFC 6749 §6 allows reusing the previously stored value.
        if let Some(rt) = fresh.refresh_token {
            guard.refresh_token = Some(rt);
        }
        guard.expires_at = fresh.expires_at;
        guard.scope = fresh.scope.or(guard.scope.take());
        Ok(())
    }
}

/// The reason Google names for an error: `error.errors[0].reason` of its
/// answer (`rateLimitExceeded`, `quotaExceeded`, `forbiddenForNonOrganizer`,
/// …). Read from the whole answer: the message ahead of it can be longer
/// than what an error keeps of it.
pub(crate) fn error_reason(body: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(body).ok()?;
    value
        .get("error")?
        .get("errors")?
        .get(0)?
        .get("reason")?
        .as_str()
        .map(str::to_string)
}

/// What Google asked to wait before the next request (`Retry-After`, in
/// seconds or as an HTTP date, [`cal_core::retry_after`]).
pub(crate) fn retry_after_of(headers: &reqwest::header::HeaderMap) -> Option<std::time::Duration> {
    headers
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| cal_core::retry_after(value, Utc::now()))
}

/// The usage-limit reasons a 403 names when a limit is used up for a while
/// (decision 275): not a sign-in failure, and not a throttle either.
const USAGE_LIMIT_REASONS: &[&str] = &[
    "quotaExceeded",
    "dailyLimitExceeded",
    "calendarUsageLimitsExceeded",
];

/// Whether Google turned a request away because it is busy (decision 270) or
/// a usage limit is used up (275), read from the status and the whole answer. One it names
/// the end of is waited out like a busy answer (E5):
/// the error keeps only the start of a long one. `None` for any other answer,
/// which keeps its [`GoogleError::Http`]. `reach` is how far a busy answer
/// goes (G7): an API's throttle only the kind of data of the call (Calendar,
/// Tasks and People are limited apart), the token endpoint's this account.
pub(crate) fn throttled(
    status: u16,
    retry_after: Option<std::time::Duration>,
    body: &str,
    reach: cal_core::BusyReach,
) -> Option<GoogleError> {
    use cal_core::{BusyDetail, WriteRefusal};
    if WriteRefusal::turned_down_by_status(status) == Some(WriteRefusal::ProviderBusy) {
        return Some(GoogleError::Busy {
            detail: BusyDetail::TooManyRequests,
            retry_after,
            reach,
        });
    }
    if status != 403 {
        return None;
    }
    let reason = error_reason(body)?;
    let detail = match reason.as_str() {
        "rateLimitExceeded" => BusyDetail::RateLimit,
        "userRateLimitExceeded" => BusyDetail::UserRateLimit,
        other if USAGE_LIMIT_REASONS.contains(&other) => match retry_after {
            Some(_) => BusyDetail::QuotaUsedUp,
            None => return Some(GoogleError::UsageLimit { reason }),
        },
        _ => return None,
    };
    Some(GoogleError::Busy {
        detail,
        retry_after,
        reach,
    })
}

/// Why the sign-in was not renewed, as the answer of the request that needed
/// it: Google had answered that request 401 or was never sent it, so it was not
/// carried out.
///
/// A token endpoint that answered 400 or 401 — a revoked or expired grant
/// (`invalid_grant`), a client it does not know — or 403 refused the sign-in:
/// said as a 401, the request reads as a sign-in failure. As its own status, a
/// write read it as the calendar server refusing the change (decision 147). A
/// throttled one says so, with the wait it named (decision 270). Anything else
/// leaves the request unreached: the endpoint's 404 is not the event's, which
/// a delete takes for done, and its 500 does not leave a change unsure.
fn not_renewed(err: GoogleError) -> GoogleError {
    match err {
        GoogleError::Http {
            status: status @ (400 | 401 | 403),
            message,
        } => GoogleError::Http {
            status: 401,
            message: format!("token refresh refused (HTTP {status}): {message}"),
        },
        busy @ GoogleError::Busy { .. } => busy,
        other => GoogleError::Unreached(format!("sign-in not renewed: {other}")),
    }
}

/// `err`, met by a read that a write waits for, as the answer to the write.
/// Google did not turn the change down, which never got there: a 403 is a
/// sign-in failure, as for every read, and is said as a 401, since a write's
/// own 403 is the server's refusal (F7, DESIGN-write-operations.md §10). Any
/// other status a write reads as one is an answer Aperio did not expect. Where
/// the read's own answer was lost, the change was never sent.
pub(crate) fn read_before_write(err: GoogleError) -> GoogleError {
    match err {
        GoogleError::Network(message) => GoogleError::Unreached(message),
        GoogleError::Http {
            status: 403,
            message,
        } => GoogleError::Http {
            status: 401,
            message,
        },
        GoogleError::Http { status, message }
            if cal_core::WriteRefusal::turned_down_by_status(status).is_some() =>
        {
            GoogleError::Protocol(format!("HTTP {status}: {message}"))
        }
        other => other,
    }
}

/// [`read_before_write`] for what a write reads to find its way — the
/// calendars, the task lists, the account's own address. Its "not found" is not
/// the changed item's, which a delete takes for done, nor its conflict.
pub(crate) fn account_read(err: GoogleError) -> GoogleError {
    match err {
        GoogleError::Http {
            status: status @ (404 | 409 | 410 | 412),
            message,
        } => GoogleError::Protocol(format!("HTTP {status}: {message}")),
        other => read_before_write(other),
    }
}

/// The one non-success answer that is not a failure: Google refusing a
/// DIRECTORY listing to an account that has none.
///
/// Kept beside the logging it silences, and deliberately narrow — the status
/// AND the precondition signature, so a genuine `400 INVALID_ARGUMENT` (a bad
/// readMask, a request bug of ours) still shouts. `contacts::directory_unavailable`
/// makes the same judgement for the error VALUE; this one exists because the
/// logging happens a layer below, before any caller has judged anything.
fn is_directory_precondition(status: u16, body: &str) -> bool {
    if status != 400 {
        return false;
    }
    let lower = body.to_ascii_lowercase();
    lower.contains("failed_precondition") || lower.contains("g suite domain")
}

/// The other answer that is not a failure: Google refusing a directory listing
/// or search because the sign-in never asked for the directory scope. That is
/// every account on the build's own registration (decision 281), and
/// `contacts::directory_unavailable` turns it into an empty directory.
///
/// Narrow on all three counts: the status, the two directory methods (read
/// from the request path, since the answer names its method only past the cut
/// an error keeps), and Google's reason for a scope not granted, read from the
/// WHOLE answer. A Calendar or Tasks call refused for a missing scope is a
/// real problem and keeps its warning.
fn is_directory_scope_not_granted(status: u16, path: &str, body: &str) -> bool {
    status == 403
        && (path.ends_with("people:listDirectoryPeople")
            || path.ends_with("people:searchDirectoryPeople"))
        && lacks_scope(body)
}

/// Whether a 403's answer says the sign-in was not granted the scope the
/// request needs. Read from Google's words, so that the cut answer an error
/// keeps says so too: the reason, first in the older envelope, and the
/// message, first in the newer one, whose own reason comes past the cut.
pub(crate) fn lacks_scope(body: &str) -> bool {
    [
        "\"insufficientPermissions\"",
        "insufficient authentication scopes",
        "ACCESS_TOKEN_SCOPE_INSUFFICIENT",
    ]
    .iter()
    .any(|said| body.contains(said))
}

/// Decode the response body as JSON, surfacing HTTP errors as
/// `GoogleError::Http`. `pub(crate)` for the tasks module — same
/// rationale as `send_with_refresh` above.
pub(crate) async fn decode_json<T: DeserializeOwned>(
    response: reqwest::Response,
) -> GoogleResult<T> {
    let status = response.status();
    let retry_after = retry_after_of(response.headers());
    let path = response.url().path().to_string();
    let text = response.text().await.unwrap_or_default();
    if !status.is_success() {
        if let Some(turned_away) = throttled(
            status.as_u16(),
            retry_after,
            &text,
            cal_core::BusyReach::Family,
        ) {
            warn!(%turned_away, "google turned the request away");
            return Err(turned_away);
        }
        let message: String = text.chars().take(300).collect();
        // Log the body — Google's error payload says WHY (e.g. "Invalid resource id
        // value") and is otherwise lost inside the propagated error.
        //
        // At WARN, except for the one answer that is not a failure. A personal
        // account — and a Workspace one whose domain does not publish its
        // directory — gets `400 FAILED_PRECONDITION "Must be a G Suite domain
        // user."` for the directory listing, and the caller turns exactly that
        // into an empty directory (`contacts::directory_unavailable`). This
        // layer cannot see that decision, so it used to warn every refresh
        // round, forever: one user's log carried 116 of them over two weeks and
        // read as a broken Google account while nothing was wrong. A log that
        // cries every half hour about an expected answer is a log nobody reads
        // when something real happens. The same goes for a sign-in that never
        // asked for the directory (`is_directory_scope_not_granted`).
        if is_directory_precondition(status.as_u16(), &message)
            || is_directory_scope_not_granted(status.as_u16(), &path, &text)
        {
            tracing::debug!(
                status = status.as_u16(),
                body = %message,
                "google directory unavailable for this account (expected; empty directory)",
            );
        } else {
            warn!(status = status.as_u16(), body = %message, "google request failed");
        }
        return Err(GoogleError::Http {
            status: status.as_u16(),
            message,
        });
    }
    serde_json::from_str(&text).map_err(|e| GoogleError::Protocol(format!("json: {e}: {text}")))
}

// ── Absolute-URL helpers shared across modules ─────────────────────────
//
// Calendar's REST surface is under `googleapis.com/calendar/v3`,
// Tasks under `tasks.googleapis.com/tasks/v1`, People under
// `people.googleapis.com/v1`. The `ApiState::get_json` etc.
// shortcuts assume the Calendar base URL; modules targeting the
// other hosts build absolute URLs and route through these.

/// GET an absolute URL, decode the JSON body, transparent refresh
/// on 401.
pub(crate) async fn get_absolute<T: DeserializeOwned>(
    state: &ApiState,
    url: &str,
) -> GoogleResult<T> {
    debug!(method = "GET", url, "google request");
    let url_owned = url.to_string();
    let response = state
        .send_with_refresh(|access| state.http.get(&url_owned).bearer_auth(access))
        .await?;
    decode_json(response).await
}

/// POST a JSON body to an absolute URL, decode the JSON response.
pub(crate) async fn post_absolute<B: Serialize, T: DeserializeOwned>(
    state: &ApiState,
    url: &str,
    body: &B,
) -> GoogleResult<T> {
    debug!(method = "POST", url, "google request");
    let url_owned = url.to_string();
    let json = serde_json::to_string(body)?;
    let response = state
        .send_with_refresh(|access| {
            state
                .http
                .post(&url_owned)
                .bearer_auth(access)
                .header("content-type", "application/json")
                .body(json.clone())
        })
        .await?;
    decode_json(response).await
}

/// PATCH a JSON body to an absolute URL, decode the JSON response.
pub(crate) async fn patch_absolute<B: Serialize, T: DeserializeOwned>(
    state: &ApiState,
    url: &str,
    body: &B,
) -> GoogleResult<T> {
    debug!(method = "PATCH", url, "google request");
    let url_owned = url.to_string();
    let json = serde_json::to_string(body)?;
    let response = state
        .send_with_refresh(|access| {
            state
                .http
                .patch(&url_owned)
                .bearer_auth(access)
                .header("content-type", "application/json")
                .body(json.clone())
        })
        .await?;
    decode_json(response).await
}

/// PUT a JSON body to an absolute URL, decode the JSON response.
/// ContactGroup updates use PUT (not PATCH) per the People API
/// reference.
pub(crate) async fn put_absolute<B: Serialize, T: DeserializeOwned>(
    state: &ApiState,
    url: &str,
    body: &B,
) -> GoogleResult<T> {
    debug!(method = "PUT", url, "google request");
    let url_owned = url.to_string();
    let json = serde_json::to_string(body)?;
    let response = state
        .send_with_refresh(|access| {
            state
                .http
                .put(&url_owned)
                .bearer_auth(access)
                .header("content-type", "application/json")
                .body(json.clone())
        })
        .await?;
    decode_json(response).await
}

/// DELETE an absolute URL. Returns Ok(()) on any 2xx (typically 200
/// for People-API contact deletes, 204 for the rest).
pub(crate) async fn delete_absolute(state: &ApiState, url: &str) -> GoogleResult<()> {
    debug!(method = "DELETE", url, "google request");
    let url_owned = url.to_string();
    let response = state
        .send_with_refresh(|access| state.http.delete(&url_owned).bearer_auth(access))
        .await?;
    let status = response.status();
    debug!(
        method = "DELETE",
        url,
        status = status.as_u16(),
        "google response"
    );
    if status.is_success() {
        return Ok(());
    }
    let retry_after = retry_after_of(response.headers());
    let text = response.text().await.unwrap_or_default();
    if let Some(turned_away) = throttled(
        status.as_u16(),
        retry_after,
        &text,
        cal_core::BusyReach::Family,
    ) {
        warn!(method = "DELETE", url, %turned_away, "google turned the request away");
        return Err(turned_away);
    }
    Err(GoogleError::Http {
        status: status.as_u16(),
        message: text.chars().take(300).collect(),
    })
}

/// GET an absolute URL with the OAuth bearer attached and return
/// the raw response bytes. Used by the photo-fetch path — Google
/// returns photo URLs (CDN endpoints) rather than inline bytes,
/// and we need to download the binary on the user's behalf.
pub(crate) async fn get_absolute_bytes(
    state: &ApiState,
    url: &str,
) -> GoogleResult<(Vec<u8>, Option<String>)> {
    let url_owned = url.to_string();
    let response = state
        .send_with_refresh(|access| state.http.get(&url_owned).bearer_auth(access))
        .await?;
    let status = response.status();
    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    if !status.is_success() {
        if let Some(turned_away) = throttled(
            status.as_u16(),
            retry_after_of(response.headers()),
            "",
            cal_core::BusyReach::Family,
        ) {
            warn!(%turned_away, "google turned the photo fetch away");
            return Err(turned_away);
        }
        return Err(GoogleError::Http {
            status: status.as_u16(),
            message: format!("photo fetch returned status {status}"),
        });
    }
    let bytes = response
        .bytes()
        .await
        .map_err(|e| GoogleError::Network(e.to_string()))?
        .to_vec();
    Ok((bytes, content_type))
}

/// `GET /users/me/calendarList`. Pages through `nextPageToken` until
/// Google stops returning one — for typical users this is one call.
pub async fn list_calendars(state: &ApiState) -> GoogleResult<Vec<Calendar>> {
    let mut out = Vec::new();
    let mut page_token: Option<String> = None;
    loop {
        let path = match &page_token {
            Some(t) => format!("/users/me/calendarList?pageToken={t}"),
            None => "/users/me/calendarList".to_string(),
        };
        let resp: CalendarListResponse = state.get_json(&path).await?;
        for entry in resp.items {
            out.push(map_calendar(entry));
        }
        match resp.next_page_token {
            Some(t) => page_token = Some(t),
            None => break,
        }
    }
    Ok(out)
}

/// `GET /calendars/{id}/events?timeMin={from}&timeMax={to}&singleEvents=false`.
///
/// `singleEvents=false` keeps recurring-master rows intact (with their
/// `RRULE` / `EXDATE` in `recurrence: [...]`); the core lays out
/// their occurrences (`cal_core::expansion`), as for the local,
/// CalDAV and iCal adapters.
pub async fn get_events(
    state: &ApiState,
    calendar_id: &str,
    start: chrono::DateTime<chrono::Utc>,
    end: chrono::DateTime<chrono::Utc>,
) -> GoogleResult<Vec<Event>> {
    // The non-delta read path discards the sync token; the delta path
    // (`list_events_full`) keeps it.
    Ok(list_events_full(state, calendar_id, start, end).await?.0)
}

/// Full window sync: page every live event in `[start, end)` AND capture
/// the `nextSyncToken` Google returns on the last page. The token seeds
/// the incremental [`list_events_incremental`] path so subsequent
/// refreshes only pull the delta.
///
/// `showDeleted=true` so ALREADY-cancelled recurring instances are fetched: the
/// master's RRULE still generates their slots, so `map_event` turns each into a
/// cancelled RECURRENCE-ID override that suppresses the master occurrence (the
/// show-cancelled filter then hides it). Whole-event tombstones map to `None` and
/// are simply absent from the live set. The token bakes in `showDeleted` +
/// `timeMin`/`timeMax`, so the incremental leg inherits them without re-sending
/// (they're incompatible with `syncToken`).
pub async fn list_events_full(
    state: &ApiState,
    calendar_id: &str,
    start: chrono::DateTime<chrono::Utc>,
    end: chrono::DateTime<chrono::Utc>,
) -> GoogleResult<(Vec<Event>, Option<String>)> {
    let mut out = Vec::new();
    let mut page_token: Option<String> = None;
    let mut sync_token: Option<String> = None;
    let cal_enc = urlencoding(calendar_id);
    loop {
        let mut path = format!(
            "/calendars/{cal_enc}/events?singleEvents=false&showDeleted=true\
             &maxResults=2500&timeMin={tm}&timeMax={tx}",
            tm = urlencoding(&start.to_rfc3339()),
            tx = urlencoding(&end.to_rfc3339()),
        );
        if let Some(t) = &page_token {
            path.push_str("&pageToken=");
            path.push_str(&urlencoding(t));
        }
        let resp: EventListResponse = state.get_json(&path).await?;
        for entry in resp.items {
            if let Some(ev) = map_event(entry, calendar_id)? {
                out.push(ev);
            }
        }
        // The token only appears on the final page.
        if resp.next_sync_token.is_some() {
            sync_token = resp.next_sync_token;
        }
        match resp.next_page_token {
            Some(t) => page_token = Some(t),
            None => break,
        }
    }
    Ok((out, sync_token))
}

/// Outcome of one incremental sync round: upserted/created rows, the
/// native ids of removed rows, and the refreshed token for the next call.
#[derive(Debug, Default)]
pub struct EventDelta {
    pub changes: Vec<Event>,
    pub deletions: Vec<String>,
    pub new_token: Option<String>,
}

/// Incremental sync via `syncToken`. Returns only what changed since the
/// token was issued: created/updated events in `changes`, the ids of
/// deleted (Google `status: "cancelled"`) events in `deletions`, and the
/// fresh `nextSyncToken`.
///
/// A `410 Gone` surfaces as `GoogleError::Http { status: 410, .. }` — the
/// caller drops the token and re-runs a full sync.
///
/// `singleEvents=false` MUST match the full sync that issued the token.
/// `timeMin`/`timeMax` are deliberately omitted — they're incompatible
/// with `syncToken`, and the window is already baked into it. Created /
/// updated singles are range-filtered to the cache's window (`[start,
/// end)`); recurring masters always pass, matching the full read and the
/// EWS adapter. Deletions are NOT range-filtered — a cancelled row often
/// carries no usable start/end, and removing an id that isn't cached is a
/// harmless no-op host-side.
pub async fn list_events_incremental(
    state: &ApiState,
    calendar_id: &str,
    sync_token: &str,
    start: chrono::DateTime<chrono::Utc>,
    end: chrono::DateTime<chrono::Utc>,
) -> GoogleResult<EventDelta> {
    let mut delta = EventDelta::default();
    let mut page_token: Option<String> = None;
    let cal_enc = urlencoding(calendar_id);
    loop {
        let mut path = format!(
            "/calendars/{cal_enc}/events?singleEvents=false&maxResults=2500\
             &syncToken={st}",
            st = urlencoding(sync_token),
        );
        if let Some(t) = &page_token {
            path.push_str("&pageToken=");
            path.push_str(&urlencoding(t));
        }
        let resp: EventListResponse = state.get_json(&path).await?;
        for entry in resp.items {
            // A cancelled WHOLE event is a tombstone → delete by its native id. A
            // cancelled recurring INSTANCE instead flows through `map_event`, which
            // turns it into a `cancelled` RECURRENCE-ID override kept in `changes`
            // so it SUPPRESSES (and hides) the master's now-deleted occurrence —
            // deleting it would let the master's slot ghost back.
            if entry.status.as_deref() == Some("cancelled") && entry.recurring_event_id.is_none() {
                delta.deletions.push(entry.id);
                continue;
            }
            if let Some(ev) = map_event(entry, calendar_id)? {
                // A cancelled recurring-instance override is a SUPPRESSION marker,
                // not a displayable event: it MUST reach the cache so the master's
                // now-deleted occurrence stays hidden — even when the override's own
                // (zero-duration, often PAST-dated) slot falls outside the sync
                // window. Range-filtering it here, as we do for real singles to keep
                // the cache lean, dropped it while the token still advanced past the
                // cancellation, so the deleted occurrence ghosted back and only a
                // full resync could recover it. It carries its OWN native id (the
                // `::rid::` id, not the master's), so keeping it never purges the
                // master group in apply_events_delta.
                if ev.cancelled || event_in_window(&ev, start, end) {
                    delta.changes.push(ev);
                }
            }
        }
        if resp.next_sync_token.is_some() {
            delta.new_token = resp.next_sync_token;
        }
        match resp.next_page_token {
            Some(t) => page_token = Some(t),
            None => break,
        }
    }
    Ok(delta)
}

/// Window predicate shared by the incremental sync: recurring masters
/// always pass (the core's expander handles the visible window);
/// singles must overlap `[start, end)`.
fn event_in_window(
    ev: &Event,
    start: chrono::DateTime<chrono::Utc>,
    end: chrono::DateTime<chrono::Utc>,
) -> bool {
    ev.recurrence.is_some() || (ev.end >= start && ev.start < end)
}

/// `POST /calendars/{id}/events` — create a new event.
pub async fn create_event(
    state: &ApiState,
    calendar_id: &str,
    new: NewEvent,
) -> GoogleResult<Event> {
    // Someone else's meeting from a file goes in as a private copy of theirs
    // (I6f). Only a marked create asks who the account is. An import is one
    // call: a series' deleted occurrences go with it as deletion lines, which
    // Google was never measured to heed, as for a create (TODO B14).
    if new.keeps_invitation {
        let own = current_user_email(state).await.map_err(account_read)?;
        if let Some(organizer) = cal_core::attendee::invitation_organizer(&new, own.as_deref()) {
            return import_invitation(state, calendar_id, &new, &organizer, own.as_deref()).await;
        }
    }
    // A series with deleted or changed occurrences is created bare and they
    // are cancelled or written one by one (decisions 202-213, 263-269):
    // whether Google heeds a deletion line with a new series was never
    // measured, and a changed occurrence it takes only once the series
    // stands. The surfaces wait for it (`Ahead::in_steps`), never for an
    // import above.
    let budget = new.settle_budget();
    let id = crate::mapping::id_of_new_event(new.key.as_deref());
    crate::series_create::create(
        state,
        calendar_id,
        new,
        &chrono::Local,
        Utc::now(),
        budget,
        series_steps::Pacing::DOUBLING,
        id,
    )
    .await
}

/// Whether Google holds the event a create under `key` made
/// ([`cal_core::CalendarFeature::created_event_id`]). One deleted since still
/// answers, as cancelled, and counts: it was made.
pub async fn created_event_id(
    state: &ApiState,
    calendar_id: &str,
    key: &str,
) -> GoogleResult<Option<String>> {
    let id = crate::mapping::id_of_new_event(Some(key));
    let path = format!("/calendars/{}/events/{id}", urlencoding(calendar_id));
    match state.get_json::<serde_json::Value>(&path).await {
        Ok(_) | Err(GoogleError::Http { status: 410, .. }) => Ok(Some(id)),
        // Never made, or deleted so long ago that Google forgot it.
        Err(GoogleError::Http { status: 404, .. }) => Ok(None),
        Err(err) => Err(err),
    }
}

/// `POST /calendars/{id}/events/import` — a meeting someone else organizes,
/// from a file, kept as theirs and telling nobody (DESIGN-file-import.md, I6f).
///
/// Built from Google's documentation, not measured (no Google account to test
/// with). `events.import` adds "a private copy of an existing event": it takes
/// the organizer, which a create may not set, and the iCalendar UID, which it
/// requires, and it has no `sendUpdates` — an attendee's copy imported so
/// gets no invitation mail. The calendar's owner must be the organizer or an
/// attendee, so the account is among the invitees; only the primary calendar
/// says it keeps invitations ([`crate::mapping::map_calendar`]).
///
/// Google does not say what an import does with a UID the calendar already
/// holds, so the calendar is asked first, and a held one is refused as
/// `uid-taken`, as a CalDAV server refuses it (Toni, 2026-10-26). A copy
/// imported without the file's UID gets one of its own. Where Google answers
/// with the account as the organizer after all (a report says it may), the
/// appointment stays as Google made it (Toni, 2026-10-26): nothing was sent,
/// and it reads as the account's own meeting.
async fn import_invitation(
    state: &ApiState,
    calendar_id: &str,
    new: &NewEvent,
    organizer: &str,
    own: Option<&str>,
) -> GoogleResult<Event> {
    let cal_enc = urlencoding(calendar_id);
    let uid = match new.uid_to_keep.as_deref().map(str::trim) {
        Some(uid) if !uid.is_empty() => {
            let held: EventListResponse = state
                .get_json(&format!(
                    "/calendars/{cal_enc}/events?iCalUID={}&maxResults=1",
                    urlencoding(uid)
                ))
                .await
                .map_err(read_before_write)?;
            if !held.items.is_empty() {
                return Err(GoogleError::Refused {
                    class: cal_core::ErrorClass::Conflict,
                    refusal: cal_core::WriteRefusal::UidTaken,
                    detail: uid.to_string(),
                });
            }
            uid.to_string()
        }
        _ => format!("{}@aperio", uuid::Uuid::new_v4()),
    };
    let attendees = cal_core::attendee::invitation_attendees(&new.attendees, organizer, own);
    let body = invitation_import_body(new, &uid, organizer, &attendees);
    let entry: EventEntry = state
        .post_json(&format!("/calendars/{cal_enc}/events/import"), &body)
        .await?;
    let imported = map_event(entry, calendar_id)?
        .ok_or_else(|| GoogleError::Protocol("import returned cancelled event".into()))?;
    if !imported.organized_elsewhere {
        warn!(
            calendar_id,
            "Google kept an imported invitation as the account's own meeting"
        );
    }
    Ok(imported)
}

/// `PATCH /calendars/{id}/events/{eventId}` — update an existing
/// event. Google accepts a partial body, but we send the full
/// user-visible state so the local copy and the server stay in
/// step without diffing.
///
/// An override id (`{master}::rid::{slot}`) is no Google id. It is resolved to
/// the instance Google keeps in that slot, see `instance_in_slot`, and the
/// PATCH goes to that instance's own id; the answer maps back to the same
/// override id. An empty or cancelled slot is refused: the write would have
/// nowhere to go but the whole series.
///
/// It goes only over the version the edit was made from ([`Event::etag`]): the
/// body carries title, notes, place and reminders whether the user changed them
/// or not.
pub async fn update_event(state: &ApiState, ev: &Event) -> GoogleResult<Event> {
    let cal_enc = urlencoding(&ev.calendar_id);
    let target = match cal_core::split_override_id(&ev.id)
        .map_err(|e| GoogleError::Protocol(e.to_string()))?
    {
        Some((master_id, slot)) => {
            let master: EventEntry = state
                .get_json(&format!(
                    "/calendars/{cal_enc}/events/{}",
                    urlencoding(master_id)
                ))
                .await
                .map_err(read_before_write)?;
            match instance_in_slot(state, &cal_enc, &master, slot).await? {
                Some(instance) if instance.status.as_deref() != Some("cancelled") => instance.id,
                _ => {
                    return Err(GoogleError::Protocol(format!(
                        "the occurrence of {master_id} at {} is no longer in its series; \
                         refusing to write the whole series instead",
                        slot.to_rfc3339(),
                    )))
                }
            }
        }
        None => ev.id.clone(),
    };
    let ev_enc = urlencoding(&target);
    // Removed invitees count too: with every one removed (`clear_attendees`)
    // they may still get a cancellation (decision 74a).
    // Never where the user sends the invitations as a file.
    let su = send_updates_param(
        ev.send_invitations
            && (!ev.attendees.is_empty() || ev.clear_attendees)
            && !ev.invites_by_file,
    );
    let path = format!("/calendars/{cal_enc}/events/{ev_enc}?sendUpdates={su}");
    let body = event_to_body(ev);
    let entry: EventEntry = state.patch_json(&path, ev.etag.as_deref(), &body).await?;
    // Read before mapping: a rule Aperio cannot read maps to no rule at all.
    let still_repeats = entry.recurrence.as_ref().is_some_and(|l| !l.is_empty());
    let updated = map_event(entry, &ev.calendar_id)?
        .ok_or_else(|| GoogleError::Protocol("update returned cancelled event".into()))?;

    // The repeat taken away (decision 280). A changed occurrence is a SEPARATE
    // stored event, as in a cut's dropped tail below, and whether Google
    // removes it along with the repeat is unmeasured; left, it would stand
    // beside the single as a ghost. Removed silently and best-effort like a
    // cut's: the save itself has landed, and a failure here must not undo it.
    // Only once Google's answer shows the repeat gone: the delete value is
    // documented, not measured, and deleting an instance of a series that
    // still repeats would cancel that occurrence for good.
    let took_repeat_away = matches!(body.recurrence, Some(None));
    if took_repeat_away && still_repeats {
        warn!(
            master = %ev.id,
            "update_event: Google kept the repeat it was told to remove; changed occurrences left alone"
        );
    }
    if took_repeat_away && !still_repeats {
        if let Err(e) =
            drop_modified_instances(state, &ev.calendar_id, &ev.id, updated.ical_uid.as_deref())
                .await
        {
            warn!(
                master = %ev.id,
                error = %e,
                "update_event: changed occurrences of a series made single not removed (ghost tolerated)"
            );
        }
    }

    // "This and all following": the master's rule now ends earlier, but a
    // provider-modified occurrence in the dropped tail is a SEPARATE stored event
    // that survives the truncation as a ghost. Best-effort cleanup — a failure
    // here must NOT fail the (already-committed) truncation, so a leftover ghost
    // is no worse than before this feature.
    if ev.truncate_tail_overrides {
        // The end as the views read it, on the series' clock (101b, 116a).
        if let Some(last) = LastSlot::of(ev) {
            if let Err(e) = drop_tail_modified_instances(state, &ev.calendar_id, &ev.id, last).await
            {
                warn!(
                    master = %ev.id,
                    error = %e,
                    "update_event: tail-override cleanup failed (ghost tolerated)"
                );
            }
        }
    }
    Ok(updated)
}

/// Cancel the SEPARATE modified-instance events of `master_id` that sit in the
/// deleted tail (original slot after `last`). `singleEvents=false` returns only
/// STORED events (the master + its finite modified instances), not the expanded
/// occurrences, so the set is small and complete even after the master was
/// truncated. Silent (`sendUpdates=none`): the master update already carried the
/// attendee notification for the series change, so per-instance deletes are
/// cleanup, not a second round of cancellation emails.
async fn drop_tail_modified_instances(
    state: &ApiState,
    calendar_id: &str,
    master_id: &str,
    last: LastSlot,
) -> GoogleResult<()> {
    let cal_enc = urlencoding(calendar_id);
    // Widen the lower bound so an instance MOVED slightly before its original
    // slot still surfaces; the precise gate below is on the ORIGINAL start. The
    // upper bound is generous — modified instances are finite and near-term.
    let end = match last {
        LastSlot::At(end) => end,
        LastSlot::Day(day) => local_midnight(day),
    };
    let lo = end - Duration::days(1);
    let hi = end + Duration::days(3660);
    let path = format!(
        "/calendars/{cal_enc}/events?singleEvents=false&showDeleted=false&maxResults=2500\
         &timeMin={}&timeMax={}",
        urlencoding(&lo.to_rfc3339()),
        urlencoding(&hi.to_rfc3339()),
    );
    let resp: EventListResponse = state.get_json(&path).await?;
    let ids = modified_instance_ids(&resp.items, master_id, |slot| last.is_before(slot));
    debug!(
        master = master_id,
        count = ids.len(),
        "drop_tail_modified_instances"
    );
    delete_instances_silently(state, &cal_enc, ids).await
}

/// Cancel EVERY changed-occurrence event of `master_id`, once the series is
/// a single (decision 280). Found by the series' iCalendar UID, which its
/// changed occurrences share: `singleEvents=false` returns only stored events,
/// so the answer is the single and those, wherever in time they were moved.
/// Without a UID nothing can be looked up, and nothing is removed.
async fn drop_modified_instances(
    state: &ApiState,
    calendar_id: &str,
    master_id: &str,
    ical_uid: Option<&str>,
) -> GoogleResult<()> {
    let Some(uid) = ical_uid else {
        debug!(
            master = master_id,
            "drop_modified_instances: no iCalUID, nothing looked up"
        );
        return Ok(());
    };
    let cal_enc = urlencoding(calendar_id);
    let path = format!(
        "/calendars/{cal_enc}/events?singleEvents=false&showDeleted=false&maxResults=2500&iCalUID={}",
        urlencoding(uid),
    );
    let resp: EventListResponse = state.get_json(&path).await?;
    let ids = modified_instance_ids(&resp.items, master_id, |_| true);
    debug!(
        master = master_id,
        count = ids.len(),
        "drop_modified_instances"
    );
    delete_instances_silently(state, &cal_enc, ids).await
}

/// Every stored event of the series `master_id`: the series head and its
/// changed and cancelled occurrences, wherever in time they lie
/// (`CalendarFeature::get_series_rows`). Found by the series' iCalendar UID,
/// which they share: `singleEvents=false` returns only stored events,
/// `showDeleted=true` the cancelled ones too. Mapped as the full read maps
/// them, so they carry the ids the cache gives them. Without a UID at hand
/// the head is read for it.
pub async fn series_rows(
    state: &ApiState,
    calendar_id: &str,
    master_id: &str,
    ical_uid: Option<&str>,
) -> GoogleResult<Vec<Event>> {
    let cal_enc = urlencoding(calendar_id);
    let uid = match ical_uid {
        Some(uid) => uid.to_string(),
        None => state
            .get_json::<EventEntry>(&format!(
                "/calendars/{cal_enc}/events/{}",
                urlencoding(master_id)
            ))
            .await?
            .ical_uid
            .filter(|uid| !uid.trim().is_empty())
            .ok_or_else(|| GoogleError::Protocol(format!("series {master_id} has no iCalUID")))?,
    };
    let mut out = Vec::new();
    let mut page_token: Option<String> = None;
    loop {
        let mut path = format!(
            "/calendars/{cal_enc}/events?singleEvents=false&showDeleted=true&maxResults=2500&iCalUID={}",
            urlencoding(&uid),
        );
        if let Some(t) = &page_token {
            path.push_str("&pageToken=");
            path.push_str(&urlencoding(t));
        }
        let resp: EventListResponse = state.get_json(&path).await?;
        for entry in resp.items {
            // The head and its occurrences; another series under the same UID
            // (an imported copy) stays out.
            if entry.id != master_id && entry.recurring_event_id.as_deref() != Some(master_id) {
                continue;
            }
            if let Some(ev) = map_event(entry, calendar_id)? {
                out.push(ev);
            }
        }
        match resp.next_page_token {
            Some(t) => page_token = Some(t),
            None => break,
        }
    }
    debug!(master = master_id, count = out.len(), "series_rows");
    Ok(out)
}

/// DELETE each instance with `sendUpdates=none`: cleanup after a series
/// change that already told the guests, not a second round of cancellations.
async fn delete_instances_silently(
    state: &ApiState,
    cal_enc: &str,
    ids: Vec<String>,
) -> GoogleResult<()> {
    for id in ids {
        let inst_enc = urlencoding(&id);
        let del_path = format!("/calendars/{cal_enc}/events/{inst_enc}?sendUpdates=none");
        match state.delete_request(&del_path, None).await {
            // Already gone → idempotent success.
            Ok(())
            | Err(GoogleError::Http {
                status: 404 | 410, ..
            }) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// The ids of `master_id`'s modified-instance events whose ORIGINAL slot
/// `goes`. Pure, for testing. Skips already-cancelled instances and any event
/// that isn't a modified instance of `master_id`.
fn modified_instance_ids(
    items: &[EventEntry],
    master_id: &str,
    goes: impl Fn(DateTime<Utc>) -> bool,
) -> Vec<String> {
    items
        .iter()
        .filter_map(|it| {
            if it.recurring_event_id.as_deref() != Some(master_id) {
                return None;
            }
            if it.status.as_deref() == Some("cancelled") {
                return None;
            }
            let src = it.original_start_time.as_ref().unwrap_or(&it.start);
            let (orig, _) = src.resolve().ok()?;
            goes(orig).then(|| it.id.clone())
        })
        .collect()
}

/// `DELETE /calendars/{id}/events/{eventId}` — delete an entire
/// event row (or a single non-recurring instance), as the user saw it.
pub async fn delete_event(
    state: &ApiState,
    event: &ItemRef,
    send_cancellations: bool,
) -> GoogleResult<()> {
    let cal_enc = urlencoding(&event.container_id);
    let ev_enc = urlencoding(&event.id);
    let su = send_updates_param(send_cancellations);
    let path = format!("/calendars/{cal_enc}/events/{ev_enc}?sendUpdates={su}");
    state.delete_request(&path, event.version.as_deref()).await
}

/// `request` for the version `seen` alone, where one is named.
fn only_over(request: reqwest::RequestBuilder, seen: Option<&str>) -> reqwest::RequestBuilder {
    match seen {
        Some(version) => request.header(reqwest::header::IF_MATCH, version),
        None => request,
    }
}

/// Google's `sendUpdates` query value: `all` emails attendees, `none`
/// stores/deletes silently.
fn send_updates_param(notify: bool) -> &'static str {
    if notify {
        "all"
    } else {
        "none"
    }
}

/// `POST /freeBusy` — attendee availability. Returns one [`FreeBusy`] per
/// requested email the API answered for; an email Google can't see (no
/// permission / unknown) is simply omitted (the host reads that as
/// "couldn't determine").
pub async fn query_free_busy(
    state: &ApiState,
    emails: &[&str],
    range: DateRange,
) -> GoogleResult<Vec<FreeBusy>> {
    let body = FreeBusyQuery {
        time_min: range.start.to_rfc3339(),
        time_max: range.end.to_rfc3339(),
        items: emails.iter().map(|e| FreeBusyItem { id: e }).collect(),
    };
    let resp: FreeBusyResponse = state.post_json("/freeBusy", &body).await?;
    Ok(emails
        .iter()
        .filter_map(|email| {
            let cal = resp.calendars.get(*email)?;
            Some(FreeBusy {
                email: (*email).to_string(),
                slots: cal
                    .busy
                    .iter()
                    .map(|b| FreeBusySlot {
                        start: b.start,
                        end: b.end,
                    })
                    .collect(),
            })
        })
        .collect())
}

/// The connected account's email. On Google, the **primary calendar's
/// id IS the user's address**, so a single GET on `/calendars/primary`
/// yields the identity without needing the `userinfo` scope.
pub async fn current_user_email(state: &ApiState) -> GoogleResult<Option<String>> {
    #[derive(Deserialize)]
    struct PrimaryCalendar {
        id: String,
    }
    let cal: PrimaryCalendar = state.get_json("/calendars/primary").await?;
    Ok(cal.id.contains('@').then_some(cal.id))
}

/// RSVP to an event. Google has no dedicated RSVP endpoint: we PATCH the
/// event's `attendees`, flipping the connected user's `responseStatus`,
/// with `sendUpdates` controlling whether the organizer is emailed.
pub async fn respond_to_event(
    state: &ApiState,
    event: &ItemRef,
    status: AttendeeStatus,
    send_response: bool,
) -> GoogleResult<()> {
    let resp_status = response_status(status)?;
    let me = own_address(state).await?;
    let path = event_path(event);
    let entry: EventEntry = state.get_json(&path).await.map_err(read_before_write)?;
    answer(state, &path, entry, &me, resp_status, send_response).await
}

/// Where `event` lies: its calendar, and it on that.
fn event_path(event: &ItemRef) -> String {
    let cal_enc = urlencoding(&event.container_id);
    let ev_enc = urlencoding(&event.id);
    format!("/calendars/{cal_enc}/events/{ev_enc}")
}

/// Enter the answer `resp_status` of the account's own address `me` in the
/// attendees of `entry`, which lies at `path`.
async fn answer(
    state: &ApiState,
    path: &str,
    entry: EventEntry,
    me: &str,
    resp_status: &str,
    send_response: bool,
) -> GoogleResult<()> {
    let attendees = self_answered(entry, me, resp_status);
    let path = format!("{path}?sendUpdates={}", send_updates_param(send_response));
    let _: EventEntry = state
        .patch_json(&path, None, &EventAttendeesPatch { attendees })
        .await?;
    Ok(())
}

/// The account's own address, for an answer to an invitation.
async fn own_address(state: &ApiState) -> GoogleResult<String> {
    current_user_email(state)
        .await
        .map_err(account_read)?
        .ok_or_else(|| {
            GoogleError::Protocol("cannot RSVP without knowing the account's own email".into())
        })
}

/// Google's `responseStatus` for an answer. `NeedsAction` is no answer.
fn response_status(status: AttendeeStatus) -> GoogleResult<&'static str> {
    match status {
        AttendeeStatus::Accepted => Ok("accepted"),
        AttendeeStatus::Declined => Ok("declined"),
        AttendeeStatus::Tentative => Ok("tentative"),
        AttendeeStatus::NeedsAction => Err(GoogleError::Protocol(
            "cannot RSVP with status needs-action".into(),
        )),
    }
}

/// `event`'s attendees with our own row answered `resp_status`: the whole
/// array, as Google's PATCH replaces it, every other row as it stood.
fn self_answered(event: EventEntry, me: &str, resp_status: &str) -> Vec<AttendeePatch> {
    event
        .attendees
        .into_iter()
        .filter_map(|a| {
            let email = a.email?;
            let is_self = email.eq_ignore_ascii_case(me);
            Some(AttendeePatch {
                response_status: if is_self {
                    Some(resp_status.to_string())
                } else {
                    a.response_status
                },
                email,
            })
        })
        .collect()
}

/// RSVP to ONE occurrence of a recurring series: the instance in `slot`, as
/// Google hands it back ([`instance_in_slot`]), gets the answer on its own
/// attendees — never the series, whose answer would hold for every
/// occurrence (Toni, 2026-11-30).
pub async fn respond_to_occurrence(
    state: &ApiState,
    series: &ItemRef,
    slot: DateTime<Utc>,
    status: AttendeeStatus,
    send_response: bool,
) -> GoogleResult<()> {
    let resp_status = response_status(status)?;
    let me = own_address(state).await?;
    let master: EventEntry = state
        .get_json(&event_path(series))
        .await
        .map_err(read_before_write)?;
    let cal_enc = urlencoding(&series.container_id);
    let series_id = &series.id;
    let Some(instance) = instance_in_slot(state, &cal_enc, &master, slot).await? else {
        return Err(GoogleError::Protocol(format!(
            "Google has no occurrence of {series_id} at {}; nothing was answered",
            slot.to_rfc3339(),
        )));
    };
    if instance.status.as_deref() == Some("cancelled") {
        return Err(GoogleError::Protocol(format!(
            "the occurrence of {series_id} at {} is cancelled; nothing was answered",
            slot.to_rfc3339(),
        )));
    }
    let path = event_path(&series.sibling(&instance.id));
    answer(state, &path, instance, &me, resp_status, send_response).await
}

#[derive(Serialize)]
struct AttendeePatch {
    email: String,
    #[serde(rename = "responseStatus", skip_serializing_if = "Option::is_none")]
    response_status: Option<String>,
}

#[derive(Serialize)]
struct EventAttendeesPatch {
    attendees: Vec<AttendeePatch>,
}

#[derive(Serialize)]
struct FreeBusyQuery<'a> {
    #[serde(rename = "timeMin")]
    time_min: String,
    #[serde(rename = "timeMax")]
    time_max: String,
    items: Vec<FreeBusyItem<'a>>,
}

#[derive(Serialize)]
struct FreeBusyItem<'a> {
    id: &'a str,
}

#[derive(Deserialize)]
struct FreeBusyResponse {
    #[serde(default)]
    calendars: std::collections::HashMap<String, FreeBusyCalendar>,
}

#[derive(Deserialize)]
struct FreeBusyCalendar {
    #[serde(default)]
    busy: Vec<BusyPeriod>,
}

#[derive(Deserialize)]
struct BusyPeriod {
    start: DateTime<Utc>,
    end: DateTime<Utc>,
}

/// Delete a single occurrence of a recurring event (Aperio's "delete only this
/// occurrence" flow).
///
/// Google models a per-occurrence deletion as a cancelled INSTANCE resource, NOT
/// as an EXDATE on the master: its own deletions never appear as EXDATE lines.
/// Patching a UTC EXDATE onto the master was a no-op in the field (July 2026);
/// why was never measured — the reporter's build could not read cancelled
/// instances back then, and RFC 5545 itself allows a UTC EXDATE. Instead
/// we cancel the instance Google keeps in the slot, found by `instance_in_slot`
/// however far it was moved. [`map_event`] turns the cancelled instance back into
/// a `{master}::rid::{start}` cancelled override, so the next read suppresses the
/// occurrence. Never rewrites the master.
pub async fn add_event_exdate(
    state: &ApiState,
    series: &ItemRef,
    occurrence: DateTime<Utc>,
    send_cancellations: bool,
) -> GoogleResult<()> {
    let cal_enc = urlencoding(&series.container_id);
    // Cancel one occurrence the way Google documents: look the instance up and
    // cancel the id GOOGLE returns — do NOT build `{master}_{time}` ourselves. A
    // self-constructed instance id is rejected with HTTP 400 ("invalid resource
    // id") even when the UTC instant is correct; only an id the API handed back is
    // a valid address.
    let master: EventEntry = state
        .get_json(&event_path(series))
        .await
        .map_err(read_before_write)?;
    let Some(instance) = instance_in_slot(state, &cal_enc, &master, occurrence).await? else {
        // With `showDeleted=true` a slot cancelled before is found, and answered
        // below. No instance at all means the slot is not one Google's copy of
        // the rule makes, and the occurrence the user sees is still there.
        return Err(GoogleError::Protocol(format!(
            "Google has no occurrence of {} at {}; nothing was cancelled",
            series.id,
            occurrence.to_rfc3339(),
        )));
    };
    if instance.status.as_deref() == Some("cancelled") {
        return Ok(());
    }
    // Cancel via PATCH status:"cancelled" on the id GOOGLE returned — its documented
    // "retrieve the instance then update it" path. The id is guaranteed valid, so no
    // 400; `map_event` reads the resulting cancelled instance back as a
    // `{master}::rid::{start}` override that suppresses the occurrence on next read.
    // `sendUpdates=all` when the organizer opted to notify attendees that just
    // this occurrence was cancelled; `none` for a silent local skip.
    let inst_enc = urlencoding(&instance.id);
    let patch_path = format!(
        "/calendars/{cal_enc}/events/{inst_enc}?sendUpdates={}",
        send_updates_param(send_cancellations),
    );
    match state
        .patch_json::<_, serde_json::Value>(
            &patch_path,
            None,
            &serde_json::json!({ "status": "cancelled" }),
        )
        .await
    {
        Ok(_) => Ok(()),
        // Already gone → idempotent success.
        Err(GoogleError::Http {
            status: 404 | 410, ..
        }) => Ok(()),
        Err(e) => Err(e),
    }
}

/// The instance of `master` in the slot `slot`, as Google hands it back, or
/// `None` if Google has none there.
///
/// `GET …/events/{master}/instances?originalStart=…` is Google's own answer for
/// a client that expands a series itself: it returns "either zero or one item,
/// depending on whether the instance with the exact original start date
/// exists". It asks by the ORIGINAL start, the slot, so an instance moved any
/// distance is found; a `timeMin`/`timeMax` window filters by where an instance
/// is now and misses one moved out of it. `showDeleted=true` keeps a cancelled
/// slot visible, so a second delete of it stays idempotent.
///
/// The master says how its slots are spelled. A timed series' slot is an
/// instant, sent as RFC 3339; Google answers in the event's own zone
/// (`2026-07-23T13:00:00+02:00`), so the answer is compared as a parsed instant,
/// never by its digits. An all-day series' slot is a day, sent and compared as
/// a date: see [`all_day_slot`]. The answer is never trusted unchecked.
async fn instance_in_slot(
    state: &ApiState,
    cal_enc: &str,
    master: &EventEntry,
    slot: DateTime<Utc>,
) -> GoogleResult<Option<EventEntry>> {
    let day = master.start.date.is_some().then(|| all_day_slot(slot));
    let original_start = match day {
        Some(day) => day.format("%Y-%m-%d").to_string(),
        None => slot.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
    };
    let path = format!(
        "/calendars/{cal_enc}/events/{}/instances?showDeleted=true&originalStart={}",
        urlencoding(&master.id),
        urlencoding(&original_start),
    );
    // Every caller writes to the instance.
    let resp: EventListResponse = state.get_json(&path).await.map_err(read_before_write)?;
    let found = resp.items.len();
    let instance = resp.items.into_iter().find(|it| {
        let src = it.original_start_time.as_ref().unwrap_or(&it.start);
        match (day, src.date) {
            (Some(want), Some(got)) => got == want,
            _ => src.resolve().is_ok_and(|(start, _)| start == slot),
        }
    });
    debug!(
        master = %master.id,
        %original_start,
        found,
        matched = ?instance.as_ref().map(|it| &it.id),
        "instance lookup by original start"
    );
    Ok(instance)
}

/// `PATCH /calendars/{id}` with `{ "summary": "..." }`. Google's
/// calendar-rename endpoint; counterpart to CalDAV's PROPPATCH
/// `displayname`.
pub async fn rename_calendar(
    state: &ApiState,
    calendar_id: &str,
    new_name: &str,
) -> GoogleResult<()> {
    let cal_enc = urlencoding(calendar_id);
    let path = format!("/calendars/{cal_enc}");
    let body = serde_json::json!({ "summary": new_name });
    // We don't care about the response body; serde_json::Value is
    // a fine generic catch-all for "decode whatever Google sent".
    let _: serde_json::Value = state.patch_json(&path, None, &body).await?;
    Ok(())
}

/// Percent-encode for URL query / path segment use. We do this
/// manually so we don't pull in a dedicated crate for one helper.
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
    use cal_core::EventRecurrence;
    use cal_core::{CalendarFeature, ContactsFeature, TasksFeature};
    use chrono::{NaiveDate, TimeZone};

    #[test]
    fn modified_instance_ids_picks_only_the_masters_tail() {
        let items: Vec<EventEntry> = serde_json::from_value(serde_json::json!([
            // Modified instance of "m" in the deleted tail → picked.
            { "id": "m_20260817", "status": "confirmed", "recurringEventId": "m",
              "start": { "dateTime": "2026-08-17T11:00:00Z" },
              "originalStartTime": { "dateTime": "2026-08-17T09:00:00Z" } },
            // Modified instance of "m" BEFORE the cutoff → kept (not picked).
            { "id": "m_20260803", "status": "confirmed", "recurringEventId": "m",
              "start": { "dateTime": "2026-08-03T11:00:00Z" },
              "originalStartTime": { "dateTime": "2026-08-03T09:00:00Z" } },
            // Already-cancelled tail instance → skipped.
            { "id": "m_20260824", "status": "cancelled", "recurringEventId": "m",
              "start": { "dateTime": "2026-08-24T09:00:00Z" },
              "originalStartTime": { "dateTime": "2026-08-24T09:00:00Z" } },
            // A modified instance of a DIFFERENT master → skipped.
            { "id": "other_20260901", "status": "confirmed", "recurringEventId": "other",
              "start": { "dateTime": "2026-09-01T09:00:00Z" },
              "originalStartTime": { "dateTime": "2026-09-01T09:00:00Z" } },
            // The master row itself (no recurringEventId) → skipped.
            { "id": "m", "status": "confirmed",
              "start": { "dateTime": "2026-08-03T09:00:00Z" } },
        ]))
        .unwrap();
        let last = LastSlot::At(Utc.with_ymd_and_hms(2026, 8, 10, 8, 59, 59).unwrap());
        assert_eq!(
            modified_instance_ids(&items, "m", |slot| last.is_before(slot)),
            vec!["m_20260817".to_string()],
        );
    }

    #[tokio::test]
    async fn a_raw_request_brings_back_any_answer() {
        let mut server = mockito::Server::new_async().await;
        let patch = server
            .mock("PATCH", "/calendars/cal/events/inst_1?sendUpdates=none")
            .match_header("authorization", "Bearer initial-token")
            .match_header("content-type", "application/json")
            .match_body(mockito::Matcher::Json(
                serde_json::json!({"status": "cancelled"}),
            ))
            .with_status(403)
            .with_header("retry-after", "3")
            .with_body(r#"{"error":{"code":403,"errors":[{"reason":"rateLimitExceeded"}]}}"#)
            .create_async()
            .await;
        let state = fixture_state(&server.url());
        let answer = state
            .send_raw(
                reqwest::Method::PATCH,
                "/calendars/cal/events/inst_1?sendUpdates=none",
                Some(&serde_json::json!({"status": "cancelled"})),
            )
            .await
            .unwrap();
        patch.assert_async().await;
        // Not an error: the run judges the status.
        assert_eq!(answer.status, 403);
        assert_eq!(answer.retry_after, Some(std::time::Duration::from_secs(3)));
        assert_eq!(
            error_reason(&answer.body).as_deref(),
            Some("rateLimitExceeded")
        );
    }

    #[tokio::test]
    async fn a_raw_request_renews_the_sign_in_once() {
        let mut server = mockito::Server::new_async().await;
        let stale = server
            .mock("GET", "/calendars/cal/events/s1")
            .match_header("authorization", "Bearer initial-token")
            .with_status(401)
            .create_async()
            .await;
        let token = server
            .mock("POST", "/token")
            .with_status(200)
            .with_body(r#"{"access_token":"fresh-token","expires_in":3600,"token_type":"Bearer"}"#)
            .create_async()
            .await;
        let fresh = server
            .mock("GET", "/calendars/cal/events/s1")
            .match_header("authorization", "Bearer fresh-token")
            .with_status(200)
            .with_body("{}")
            .create_async()
            .await;
        let state = fixture_state(&server.url());
        let answer = state
            .send_raw(reqwest::Method::GET, "/calendars/cal/events/s1", None)
            .await
            .unwrap();
        stale.assert_async().await;
        token.assert_async().await;
        fresh.assert_async().await;
        assert_eq!(answer.status, 200);
    }

    #[tokio::test]
    async fn a_raw_request_whose_sign_in_is_refused_says_so() {
        for status in [400, 401, 403] {
            a_refused_refresh_is_a_sign_in_failure(status).await;
        }
    }

    async fn a_refused_refresh_is_a_sign_in_failure(status: usize) {
        let mut server = mockito::Server::new_async().await;
        let _stale = server
            .mock("POST", "/calendars/cal/events?sendUpdates=none")
            .with_status(401)
            .expect(1)
            .create_async()
            .await;
        let _token = server
            .mock("POST", "/token")
            .with_status(status)
            .with_body(r#"{"error":"invalid_grant"}"#)
            .create_async()
            .await;
        let state = fixture_state(&server.url());
        let err = state
            .send_raw(
                reqwest::Method::POST,
                "/calendars/cal/events?sendUpdates=none",
                Some(&serde_json::json!({})),
            )
            .await
            .unwrap_err();
        // A refused sign-in, not a lost answer: nothing was carried out.
        assert!(
            matches!(err, GoogleError::Http { status: 401, .. }),
            "{err:?}"
        );
    }

    #[test]
    fn throttling_is_read_from_the_status_and_the_whole_answer() {
        use cal_core::{BusyDetail, BusyReach};
        let throttled = |status: u16, wait: Option<std::time::Duration>, body: &str| {
            super::throttled(status, wait, body, BusyReach::Family)
        };
        let envelope = |reason: &str| {
            // Google's own message ahead of the reason, longer than an error keeps.
            let long = "x".repeat(400);
            format!(
                r#"{{"error":{{"code":403,"message":"{long}","errors":[{{"domain":"usageLimits","reason":"{reason}"}}]}}}}"#
            )
        };
        let wait = Some(std::time::Duration::from_secs(7));
        // Google may name the wait as an HTTP date too.
        let mut headers = reqwest::header::HeaderMap::new();
        let later = (Utc::now() + Duration::minutes(10)).to_rfc2822();
        headers.insert(reqwest::header::RETRY_AFTER, later.parse().unwrap());
        let named = retry_after_of(&headers).unwrap();
        assert!(named > std::time::Duration::from_secs(590), "{named:?}");
        assert!(named <= std::time::Duration::from_secs(600), "{named:?}");
        headers.insert(reqwest::header::RETRY_AFTER, "120".parse().unwrap());
        assert_eq!(
            retry_after_of(&headers),
            Some(std::time::Duration::from_secs(120))
        );
        headers.insert(reqwest::header::RETRY_AFTER, "soon".parse().unwrap());
        assert_eq!(retry_after_of(&headers), None);
        // The wait reaches the log lines that show the error, never a
        // sentence (decision 278).
        let shown = throttled(429, wait, "").unwrap().to_string();
        assert!(shown.ends_with("it asks to wait 7 s"), "{shown}");
        let shown = throttled(429, None, "").unwrap().to_string();
        assert!(!shown.contains("wait"), "{shown}");
        assert!(matches!(
            throttled(429, wait, ""),
            Some(GoogleError::Busy { detail: BusyDetail::TooManyRequests, retry_after, reach: BusyReach::Family }) if retry_after == wait
        ));
        assert!(matches!(
            throttled(403, None, &envelope("rateLimitExceeded")),
            Some(GoogleError::Busy {
                detail: BusyDetail::RateLimit,
                ..
            })
        ));
        assert!(matches!(
            throttled(403, None, &envelope("userRateLimitExceeded")),
            Some(GoogleError::Busy {
                detail: BusyDetail::UserRateLimit,
                ..
            })
        ));
        for reason in [
            "quotaExceeded",
            "dailyLimitExceeded",
            "calendarUsageLimitsExceeded",
        ] {
            assert!(
                matches!(throttled(403, None, &envelope(reason)), Some(GoogleError::UsageLimit { reason: r }) if r == reason),
                "{reason}"
            );
            // Google names when it is filled again: it is waited for.
            let hours = Some(std::time::Duration::from_secs(9 * 60 * 60));
            assert!(
                matches!(
                    throttled(403, hours, &envelope(reason)),
                    Some(GoogleError::Busy {
                        detail: BusyDetail::QuotaUsedUp,
                        retry_after,
                        ..
                    }) if retry_after == hours
                ),
                "{reason}"
            );
        }
        assert!(throttled(403, None, &envelope("insufficientPermissions")).is_none());
        assert!(throttled(403, None, "not json").is_none());
        assert!(throttled(500, None, &envelope("rateLimitExceeded")).is_none());
        assert!(throttled(400, None, "").is_none());
    }

    #[tokio::test]
    async fn a_raw_request_whose_sign_in_is_throttled_says_busy() {
        let mut server = mockito::Server::new_async().await;
        let _stale = server
            .mock("GET", "/calendars/cal/events/s1")
            .with_status(401)
            .create_async()
            .await;
        let _token = server
            .mock("POST", "/token")
            .with_status(429)
            .with_header("retry-after", "30")
            .with_body(r#"{"error":"rate_limit_exceeded"}"#)
            .create_async()
            .await;
        let state = fixture_state(&server.url());
        let err = state
            .send_raw(reqwest::Method::GET, "/calendars/cal/events/s1", None)
            .await
            .unwrap_err();
        // Busy, not a request that may have run, naming the token endpoint's
        // wait; its throttle reaches this account alone (G7).
        assert!(
            matches!(
                err,
                GoogleError::Busy {
                    retry_after: Some(wait),
                    reach: cal_core::BusyReach::Account,
                    ..
                } if wait == std::time::Duration::from_secs(30)
            ),
            "{err:?}"
        );
    }

    /// A raw request Google answered 401 whose sign-in could not be renewed
    /// for any reason but a refusal or a throttle was not carried out: it is
    /// unreached, so nothing was changed and the queue may send it again
    /// (DESIGN-write-operations.md §4.3).
    #[tokio::test]
    async fn a_raw_request_whose_sign_in_fails_was_not_carried_out() {
        let mut server = mockito::Server::new_async().await;
        let _stale = server
            .mock("GET", "/calendars/cal/events/s1")
            .with_status(401)
            .create_async()
            .await;
        let _token = server
            .mock("POST", "/token")
            .with_status(500)
            .create_async()
            .await;
        let state = fixture_state(&server.url());
        let err = state
            .send_raw(reqwest::Method::GET, "/calendars/cal/events/s1", None)
            .await
            .unwrap_err();
        assert!(
            matches!(&err, GoogleError::Unreached(m) if m.starts_with("sign-in not renewed: ")),
            "{err:?}"
        );
        assert_eq!(
            crate::to_core_error(err).class(),
            cal_core::ErrorClass::Unreached
        );
    }

    /// Any write Google answered 401 whose token endpoint cannot be reached
    /// was sent, but not carried out: unreached, as the raw request's is.
    #[tokio::test]
    async fn a_write_whose_sign_in_cannot_be_renewed_was_not_carried_out() {
        let mut server = mockito::Server::new_async().await;
        let _stale = server
            .mock("GET", "/users/me/calendarList")
            .with_status(401)
            .create_async()
            .await;
        let state = ApiState {
            token_url: "http://127.0.0.1:1/token".into(),
            ..fixture_state(&server.url())
        };
        let err = state
            .get_json::<serde_json::Value>("/users/me/calendarList")
            .await
            .unwrap_err();
        assert!(matches!(err, GoogleError::Unreached(_)), "{err:?}");
        assert_eq!(
            crate::to_core_error(err).class(),
            cal_core::ErrorClass::Unreached
        );
    }

    #[test]
    fn a_reason_is_read_from_the_whole_answer() {
        // Google's own message ahead of the reason, longer than an error keeps.
        let long = "x".repeat(400);
        let body = format!(
            r#"{{"error":{{"code":403,"message":"{long}","errors":[{{"message":"{long}","domain":"usageLimits","reason":"userRateLimitExceeded"}}]}}}}"#
        );
        assert_eq!(
            error_reason(&body).as_deref(),
            Some("userRateLimitExceeded")
        );
        assert_eq!(error_reason("not json"), None);
        assert_eq!(error_reason(r#"{"error":{"code":500}}"#), None);
    }

    #[tokio::test]
    async fn a_server_that_cannot_be_reached_got_nothing() {
        // Nothing listens on port 1: the connection is refused, so the
        // request never left.
        let state = fixture_state("http://127.0.0.1:1");
        let err = state
            .get_json::<serde_json::Value>("/calendars/primary/events")
            .await
            .unwrap_err();
        assert!(matches!(err, GoogleError::Unreached(_)), "{err:?}");
    }

    /// The answer to a read that a write waits for got lost: the write was
    /// never sent, whatever became of the read.
    #[test]
    fn a_lost_read_before_a_write_changed_nothing() {
        for read in [read_before_write, account_read] {
            let err = read(GoogleError::Network("timed out".into()));
            assert!(matches!(&err, GoogleError::Unreached(m) if m == "timed out"));
            assert_eq!(crate::to_write_error(err).landed(), cal_core::Landed::Never);
        }
    }

    fn fixture_state(server_url: &str) -> ApiState {
        ApiState {
            tokens: Arc::new(Mutex::new(TokenSet {
                access_token: "initial-token".into(),
                refresh_token: Some("refresh-token".into()),
                expires_at: chrono::Utc::now() + chrono::Duration::hours(1),
                scope: None,
            })),
            client_id: "test-client".into(),
            client_secret: "test-secret".into(),
            http: reqwest::Client::new(),
            token_url: format!("{server_url}/token"),
            api_base: server_url.to_string(),
            people_base: server_url.to_string(),
            tasks_base: server_url.to_string(),
        }
    }

    #[tokio::test]
    async fn list_calendars_maps_response() {
        let mut server = mockito::Server::new_async().await;
        server
            .mock("GET", "/users/me/calendarList")
            .with_status(200)
            .with_body(
                r##"{
                    "items": [
                      {"id": "primary", "summary": "Me", "accessRole": "owner", "backgroundColor": "#1e88e5"},
                      {"id": "team@google", "summary": "Team", "accessRole": "reader"}
                    ]
                }"##,
            )
            .create_async()
            .await;

        let state = fixture_state(&server.url());
        let cals = list_calendars(&state).await.unwrap();
        assert_eq!(cals.len(), 2);
        assert_eq!(cals[0].name, "Me");
        assert!(!cals[0].read_only);
        assert!(cals[1].read_only);
    }

    #[tokio::test]
    async fn respond_to_event_patches_self_attendee_status() {
        let mut server = mockito::Server::new_async().await;
        // current_user_email → primary calendar id is the account email.
        server
            .mock("GET", "/calendars/primary")
            .with_status(200)
            .with_body(r#"{"id": "me@gmail.com"}"#)
            .create_async()
            .await;
        // GET the event to read its attendees.
        server
            .mock("GET", "/calendars/primary/events/EV-1")
            .with_status(200)
            .with_body(
                r#"{"id":"EV-1","start":{"dateTime":"2026-05-25T10:00:00Z"},
                    "end":{"dateTime":"2026-05-25T11:00:00Z"},
                    "attendees":[
                      {"email":"boss@example.com","responseStatus":"accepted"},
                      {"email":"me@gmail.com","responseStatus":"needsAction"}
                    ]}"#,
            )
            .create_async()
            .await;
        // PATCH flips our row to "declined" and notifies (sendUpdates=all).
        let patch = server
            .mock("PATCH", "/calendars/primary/events/EV-1?sendUpdates=all")
            .match_body(mockito::Matcher::AllOf(vec![
                mockito::Matcher::Regex(r#""email":"me@gmail.com""#.into()),
                mockito::Matcher::Regex(r#""responseStatus":"declined""#.into()),
                // The other attendee's accepted status is preserved.
                mockito::Matcher::Regex(r#""responseStatus":"accepted""#.into()),
            ]))
            .with_status(200)
            .with_body(r#"{"id":"EV-1","start":{"dateTime":"2026-05-25T10:00:00Z"},"end":{"dateTime":"2026-05-25T11:00:00Z"}}"#)
            .expect(1)
            .create_async()
            .await;

        let state = fixture_state(&server.url());
        respond_to_event(
            &state,
            &ItemRef::new("primary", "EV-1"),
            AttendeeStatus::Declined,
            true,
        )
        .await
        .unwrap();
        patch.assert_async().await;
    }

    /// One occurrence answered is its instance, as Google hands it back; the
    /// series' own attendees are never patched (Toni, 2026-11-30).
    #[tokio::test]
    async fn an_answer_to_one_occurrence_patches_its_instance() {
        let mut server = mockito::Server::new_async().await;
        server
            .mock("GET", "/calendars/primary")
            .with_status(200)
            .with_body(r#"{"id": "me@gmail.com"}"#)
            .create_async()
            .await;
        server
            .mock("GET", "/calendars/primary/events/SER")
            .with_status(200)
            .with_body(
                r#"{"id":"SER","start":{"dateTime":"2026-12-07T09:00:00Z"},
                    "end":{"dateTime":"2026-12-07T10:00:00Z"},
                    "recurrence":["RRULE:FREQ=WEEKLY"],
                    "attendees":[{"email":"me@gmail.com","responseStatus":"accepted"}]}"#,
            )
            .create_async()
            .await;
        server
            .mock(
                "GET",
                mockito::Matcher::Regex(r"^/calendars/primary/events/SER/instances\?".into()),
            )
            .with_status(200)
            .with_body(
                r#"{"items":[{"id":"SER_20261214T090000Z",
                    "recurringEventId":"SER",
                    "originalStartTime":{"dateTime":"2026-12-14T09:00:00Z"},
                    "start":{"dateTime":"2026-12-14T09:00:00Z"},
                    "end":{"dateTime":"2026-12-14T10:00:00Z"},
                    "attendees":[
                      {"email":"boss@example.com","responseStatus":"accepted"},
                      {"email":"me@gmail.com","responseStatus":"accepted"}
                    ]}]}"#,
            )
            .create_async()
            .await;
        let instance = server
            .mock(
                "PATCH",
                "/calendars/primary/events/SER_20261214T090000Z?sendUpdates=all",
            )
            .match_body(mockito::Matcher::Regex(r#""responseStatus":"declined""#.into()))
            .with_status(200)
            .with_body(r#"{"id":"SER_20261214T090000Z","start":{"dateTime":"2026-12-14T09:00:00Z"},"end":{"dateTime":"2026-12-14T10:00:00Z"}}"#)
            .expect(1)
            .create_async()
            .await;
        let series = server
            .mock(
                "PATCH",
                mockito::Matcher::Regex(r"^/calendars/primary/events/SER\?".into()),
            )
            .expect(0)
            .create_async()
            .await;

        let state = fixture_state(&server.url());
        let slot = "2026-12-14T09:00:00Z".parse().unwrap();
        respond_to_occurrence(
            &state,
            &ItemRef::new("primary", "SER"),
            slot,
            AttendeeStatus::Declined,
            true,
        )
        .await
        .unwrap();
        instance.assert_async().await;
        series.assert_async().await;
    }

    /// An event its calendar does not hand out is not answered. A read's 403 is
    /// a sign-in failure, never the answer turned down.
    #[tokio::test]
    async fn an_answer_to_an_event_that_cannot_be_read_is_not_sent() {
        for (status, said) in [(500, 500), (403, 401), (404, 404)] {
            let mut server = mockito::Server::new_async().await;
            server
                .mock("GET", "/calendars/primary")
                .with_status(200)
                .with_body(r#"{"id": "me@gmail.com"}"#)
                .create_async()
                .await;
            server
                .mock("GET", "/calendars/a/events/EV")
                .with_status(status)
                .create_async()
                .await;
            let patched = server
                .mock("PATCH", mockito::Matcher::Any)
                .expect(0)
                .create_async()
                .await;
            let state = fixture_state(&server.url());
            let event = ItemRef::new("a", "EV");
            let slot = "2026-12-14T09:00:00Z".parse().unwrap();
            for err in [
                respond_to_event(&state, &event, AttendeeStatus::Accepted, true).await,
                respond_to_occurrence(&state, &event, slot, AttendeeStatus::Accepted, true).await,
            ] {
                let err = err.unwrap_err();
                assert!(
                    matches!(err, GoogleError::Http { status, .. } if status == said),
                    "{status}: {err:?}"
                );
            }
            patched.assert_async().await;
        }
    }

    #[tokio::test]
    async fn current_user_email_reads_primary_calendar_id() {
        let mut server = mockito::Server::new_async().await;
        server
            .mock("GET", "/calendars/primary")
            .with_status(200)
            .with_body(r#"{"id": "alice@gmail.com", "summary": "alice@gmail.com"}"#)
            .create_async()
            .await;
        let state = fixture_state(&server.url());
        let email = current_user_email(&state).await.unwrap();
        assert_eq!(email.as_deref(), Some("alice@gmail.com"));
    }

    #[tokio::test]
    async fn get_events_passes_range_to_query() {
        let mut server = mockito::Server::new_async().await;
        // Mockito's path matcher receives the full request target
        // (path + query string), so we match on a regex that just
        // checks both timeMin and timeMax are present together with
        // the singleEvents=false flag we always send.
        let m = server
            .mock(
                "GET",
                mockito::Matcher::Regex(
                    r"^/calendars/primary/events\?.*singleEvents=false.*showDeleted=true.*timeMin=.*timeMax="
                        .to_string(),
                ),
            )
            .with_status(200)
            .with_body(r#"{"items":[]}"#)
            .create_async()
            .await;

        let state = fixture_state(&server.url());
        let from = chrono::Utc.with_ymd_and_hms(2026, 5, 1, 0, 0, 0).unwrap();
        let to = chrono::Utc.with_ymd_and_hms(2026, 6, 1, 0, 0, 0).unwrap();
        let evs = get_events(&state, "primary", from, to).await.unwrap();
        assert!(evs.is_empty());
        m.assert_async().await;
    }

    #[tokio::test]
    async fn list_events_full_captures_sync_token() {
        let mut server = mockito::Server::new_async().await;
        server
            .mock(
                "GET",
                mockito::Matcher::Regex(r"^/calendars/primary/events\?.*timeMin=".to_string()),
            )
            .with_status(200)
            .with_body(
                r##"{
                  "items": [
                    {"id":"e1","summary":"One",
                     "start":{"dateTime":"2026-05-10T08:00:00Z"},
                     "end":{"dateTime":"2026-05-10T09:00:00Z"}}
                  ],
                  "nextSyncToken":"TOK-1"
                }"##,
            )
            .create_async()
            .await;
        let state = fixture_state(&server.url());
        let from = chrono::Utc.with_ymd_and_hms(2026, 5, 1, 0, 0, 0).unwrap();
        let to = chrono::Utc.with_ymd_and_hms(2026, 6, 1, 0, 0, 0).unwrap();
        let (evs, tok) = list_events_full(&state, "primary", from, to).await.unwrap();
        assert_eq!(evs.len(), 1);
        assert_eq!(tok.as_deref(), Some("TOK-1"));
    }

    #[tokio::test]
    async fn list_events_incremental_splits_changes_and_deletions() {
        let mut server = mockito::Server::new_async().await;
        // The incremental request must carry syncToken and must NOT send
        // timeMin/timeMax (incompatible with a sync token).
        let m = server
            .mock(
                "GET",
                mockito::Matcher::Regex(
                    r"^/calendars/primary/events\?.*syncToken=TOK-1".to_string(),
                ),
            )
            .with_status(200)
            .with_body(
                r##"{
                  "items": [
                    {"id":"e1","summary":"Updated",
                     "start":{"dateTime":"2026-05-10T08:00:00Z"},
                     "end":{"dateTime":"2026-05-10T09:00:00Z"}},
                    {"id":"e2","status":"cancelled",
                     "start":{"dateTime":"2026-05-11T08:00:00Z"},
                     "end":{"dateTime":"2026-05-11T09:00:00Z"}},
                    {"id":"e3","summary":"OutOfWindow",
                     "start":{"dateTime":"2030-01-01T08:00:00Z"},
                     "end":{"dateTime":"2030-01-01T09:00:00Z"}}
                  ],
                  "nextSyncToken":"TOK-2"
                }"##,
            )
            .create_async()
            .await;
        let state = fixture_state(&server.url());
        let from = chrono::Utc.with_ymd_and_hms(2026, 5, 1, 0, 0, 0).unwrap();
        let to = chrono::Utc.with_ymd_and_hms(2026, 6, 1, 0, 0, 0).unwrap();
        let delta = list_events_incremental(&state, "primary", "TOK-1", from, to)
            .await
            .unwrap();
        // e1 in window → change; e3 out-of-window single → filtered;
        // e2 cancelled → deletion (its bare id).
        assert_eq!(
            delta
                .changes
                .iter()
                .map(|e| e.id.as_str())
                .collect::<Vec<_>>(),
            ["e1"]
        );
        assert_eq!(delta.deletions, vec!["e2".to_string()]);
        assert_eq!(delta.new_token.as_deref(), Some("TOK-2"));
        m.assert_async().await;
    }

    #[tokio::test]
    async fn cancelled_instance_surfaces_as_override_whole_event_is_a_deletion() {
        // A cancelled recurring INSTANCE (has recurringEventId) must become a
        // `cancelled` RECURRENCE-ID override in `changes` so it suppresses the
        // master's slot — NOT a plain deletion, which would let the slot ghost
        // back. A cancelled WHOLE event (no recurringEventId) stays a deletion.
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock(
                "GET",
                mockito::Matcher::Regex(
                    r"^/calendars/primary/events\?.*syncToken=TOK-1".to_string(),
                ),
            )
            .with_status(200)
            .with_body(
                r##"{
                  "items": [
                    {"id":"master-1_20260614T100000Z","status":"cancelled",
                     "recurringEventId":"master-1",
                     "originalStartTime":{"dateTime":"2026-06-14T10:00:00Z"}},
                    {"id":"whole-gone","status":"cancelled"}
                  ],
                  "nextSyncToken":"TOK-2"
                }"##,
            )
            .create_async()
            .await;
        let state = fixture_state(&server.url());
        let from = chrono::Utc.with_ymd_and_hms(2026, 6, 1, 0, 0, 0).unwrap();
        let to = chrono::Utc.with_ymd_and_hms(2026, 7, 1, 0, 0, 0).unwrap();
        let delta = list_events_incremental(&state, "primary", "TOK-1", from, to)
            .await
            .unwrap();
        // The instance is a suppressing cancelled override…
        let override_ids: Vec<_> = delta.changes.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(override_ids, ["master-1::rid::2026-06-14T10:00:00Z"]);
        assert!(delta.changes[0].cancelled);
        // …and only the whole-event cancellation is a deletion.
        assert_eq!(delta.deletions, vec!["whole-gone".to_string()]);
        m.assert_async().await;
    }

    #[tokio::test]
    async fn cancelled_instance_override_is_kept_even_when_out_of_window() {
        // A PAST-dated cancelled instance — its slot is BEFORE the sync window start
        // — must still be kept as a suppressing override. Range-filtering it (as we
        // do for real singles) dropped the cancellation while the token advanced
        // past it, so the deleted occurrence ghosted back until a full resync. The
        // override carries its own `::rid::` native id, so caching it never purges
        // the master group. (Root cause of Lea's Google occurrence-delete ghost.)
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock(
                "GET",
                mockito::Matcher::Regex(
                    r"^/calendars/primary/events\?.*syncToken=TOK-1".to_string(),
                ),
            )
            .with_status(200)
            .with_body(
                r##"{
                  "items": [
                    {"id":"m_20260713T103000Z","status":"cancelled",
                     "recurringEventId":"m",
                     "originalStartTime":{"dateTime":"2026-07-13T10:30:00Z"}}
                  ],
                  "nextSyncToken":"TOK-2"
                }"##,
            )
            .create_async()
            .await;
        let state = fixture_state(&server.url());
        // The window STARTS after the cancelled slot (07-13 is in the past).
        let from = chrono::Utc.with_ymd_and_hms(2026, 7, 16, 0, 0, 0).unwrap();
        let to = chrono::Utc.with_ymd_and_hms(2026, 10, 28, 0, 0, 0).unwrap();
        let delta = list_events_incremental(&state, "primary", "TOK-1", from, to)
            .await
            .unwrap();
        let ids: Vec<_> = delta.changes.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, ["m::rid::2026-07-13T10:30:00Z"]);
        assert!(delta.changes[0].cancelled);
        m.assert_async().await;
    }

    #[tokio::test]
    async fn list_events_incremental_410_bubbles_as_http() {
        let mut server = mockito::Server::new_async().await;
        server
            .mock(
                "GET",
                mockito::Matcher::Regex(r"^/calendars/primary/events\?.*syncToken=".to_string()),
            )
            .with_status(410)
            .with_body("Sync token is no longer valid")
            .create_async()
            .await;
        let state = fixture_state(&server.url());
        let from = chrono::Utc.with_ymd_and_hms(2026, 5, 1, 0, 0, 0).unwrap();
        let to = chrono::Utc.with_ymd_and_hms(2026, 6, 1, 0, 0, 0).unwrap();
        let err = list_events_incremental(&state, "primary", "STALE", from, to)
            .await
            .unwrap_err();
        assert!(matches!(err, GoogleError::Http { status: 410, .. }));
    }

    /// An account that came from another device brings its refresh token alone, and is opened no
    /// differently on the first.
    #[tokio::test]
    async fn an_account_with_its_refresh_token_alone_gets_an_access_token_first() {
        let mut server = mockito::Server::new_async().await;
        let refresh = server
            .mock("POST", "/token")
            .match_body(mockito::Matcher::Regex(
                "refresh_token=lasts.*client_secret=test-secret".into(),
            ))
            .with_body(r#"{"access_token":"first-token","expires_in":3600}"#)
            .expect(1)
            .create_async()
            .await;
        let list = server
            .mock("GET", "/users/me/calendarList")
            .match_header("authorization", "Bearer first-token")
            .with_body(r#"{"items":[]}"#)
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

    /// What the retired Drive adapter signed in for opens no calendar, and the account says what
    /// helps. It asks Google once, not with every request.
    #[tokio::test]
    async fn an_account_connected_for_drive_alone_says_so() {
        let mut server = mockito::Server::new_async().await;
        let refresh = server
            .mock("POST", "/token")
            .with_body(format!(
                r#"{{"access_token":"t","expires_in":3600,"scope":"{}"}}"#,
                auth::SCOPE_DRIVE_FILE
            ))
            .expect(1)
            .create_async()
            .await;
        let list = server
            .mock("GET", "/users/me/calendarList")
            .expect(0)
            .create_async()
            .await;
        let state = fixture_state(&server.url());
        *state.tokens.lock().await = TokenSet::from_refresh("lasts".into());
        let adapter = crate::GoogleAdapter { state };
        // The address books are the same for every account, and still this one has none. That
        // is an answer: the ones it had until now go.
        assert_eq!(adapter.list_contact_lists().await.unwrap(), []);
        let refused = [
            adapter.list_calendars().await.unwrap_err(),
            adapter.list_task_lists().await.unwrap_err(),
        ];
        for err in refused {
            assert!(matches!(err, cal_core::Error::Authentication(_)), "{err:?}");
            assert!(err.message().contains("Drive storage only"), "{err:?}");
        }
        refresh.assert_async().await;
        list.assert_async().await;
        assert!(!auth::is_drive_alone(&auth::scopes(
            auth::ClientRegistration::Builtin
        )));
    }

    /// Where Google cannot be asked, an account keeps the address books it has.
    #[tokio::test]
    async fn the_address_books_are_there_without_an_access_token() {
        let mut server = mockito::Server::new_async().await;
        let refresh = server.mock("POST", "/token").with_status(503);
        let _refresh = refresh.create_async().await;
        let state = fixture_state(&server.url());
        *state.tokens.lock().await = TokenSet::from_refresh("lasts".into());
        let adapter = crate::GoogleAdapter { state };
        assert_eq!(adapter.list_contact_lists().await.unwrap().len(), 3);
    }

    #[tokio::test]
    async fn get_json_refreshes_token_on_401_and_retries() {
        let mut server = mockito::Server::new_async().await;
        // First request with old token → 401.
        let initial = server
            .mock("GET", "/users/me/calendarList")
            .match_header("authorization", "Bearer initial-token")
            .with_status(401)
            .with_body("expired")
            .expect(1)
            .create_async()
            .await;
        // Refresh-token POST → mint a new access token.
        let refresh = server
            .mock("POST", "/token")
            .match_body(mockito::Matcher::Regex("grant_type=refresh_token".into()))
            .with_status(200)
            .with_body(r#"{"access_token":"new-token","expires_in":3600,"token_type":"Bearer"}"#)
            .expect(1)
            .create_async()
            .await;
        // Retry with new token → succeed.
        let retry = server
            .mock("GET", "/users/me/calendarList")
            .match_header("authorization", "Bearer new-token")
            .with_status(200)
            .with_body(r#"{"items":[]}"#)
            .expect(1)
            .create_async()
            .await;

        let state = fixture_state(&server.url());
        let cals = list_calendars(&state).await.unwrap();
        assert!(cals.is_empty());
        initial.assert_async().await;
        refresh.assert_async().await;
        retry.assert_async().await;

        // The in-memory token set should now hold the refreshed value.
        let current = state.tokens.lock().await;
        assert_eq!(current.access_token, "new-token");
        // Refresh token wasn't returned by the refresh response — old
        // value must be retained.
        assert_eq!(current.refresh_token.as_deref(), Some("refresh-token"));
    }

    #[tokio::test]
    async fn create_event_posts_json_and_maps_response() {
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("POST", "/calendars/primary/events")
            .match_query(mockito::Matcher::Any)
            .match_header("authorization", "Bearer initial-token")
            .match_header("content-type", "application/json")
            .match_body(mockito::Matcher::Regex("\"summary\":\"Standup\"".into()))
            .with_status(200)
            .with_body(
                r##"{
                  "id": "abc123",
                  "summary": "Standup",
                  "start": { "dateTime": "2026-05-25T10:00:00Z" },
                  "end":   { "dateTime": "2026-05-25T10:30:00Z" }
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
        let ev = create_event(&state, "primary", new).await.unwrap();
        assert_eq!(ev.id, "abc123");
        assert_eq!(ev.title, "Standup");
        m.assert_async().await;
    }

    fn kept_invitation(uid: Option<&str>) -> NewEvent {
        NewEvent {
            organized_elsewhere: true,
            organizer: Some("mailto:Boss@Example.net".into()),
            title: "Jour fixe".into(),
            description: None,
            location: None,
            start: chrono::Utc.with_ymd_and_hms(2026, 11, 24, 9, 0, 0).unwrap(),
            end: chrono::Utc
                .with_ymd_and_hms(2026, 11, 24, 10, 0, 0)
                .unwrap(),
            all_day: false,
            recurrence: None,
            tzid: None,
            end_tzid: None,
            color_label: None,
            color_hex: None,
            reminders: vec![],
            sound: None,
            attendees: vec!["boss@example.net".into(), "Gast <gast@example.net>".into()],
            send_invitations: false,
            uid_to_keep: uid.map(str::to_string),
            key: None,
            resumes: None,
            keeps_invitation: true,
            invites_by_file: false,
            changed_occurrences: Vec::new(),
        }
    }

    async fn primary_is(server: &mut mockito::Server, address: &str) -> mockito::Mock {
        server
            .mock("GET", "/calendars/primary")
            .with_status(200)
            .with_body(format!(r#"{{"id": "{address}", "summary": "{address}"}}"#))
            .create_async()
            .await
    }

    async fn uid_held(server: &mut mockito::Server, uid: &str, items: &str) -> mockito::Mock {
        server
            .mock("GET", "/calendars/primary/events")
            .match_query(mockito::Matcher::AllOf(vec![
                mockito::Matcher::UrlEncoded("iCalUID".into(), uid.into()),
                mockito::Matcher::UrlEncoded("maxResults".into(), "1".into()),
            ]))
            .with_status(200)
            .with_body(format!(r#"{{"items": {items}}}"#))
            .create_async()
            .await
    }

    const IMPORTED: &str = r##"{
      "id": "imp1", "summary": "Jour fixe", "iCalUID": "jf-1@example.net",
      "start": { "dateTime": "2026-11-24T09:00:00Z" },
      "end":   { "dateTime": "2026-11-24T10:00:00Z" },
      "organizer": { "email": "Boss@Example.net", "self": false },
      "attendees": [
        { "email": "gast@example.net", "displayName": "Gast", "responseStatus": "needsAction" },
        { "email": "toni@gmail.com", "self": true, "responseStatus": "needsAction" }
      ]
    }"##;

    /// Someone else's meeting goes in through `events.import`, which takes
    /// the organizer and the UID and has no `sendUpdates`; the account joins
    /// the invitees, the organizer is none of them, and the copy reads as
    /// someone else's.
    #[tokio::test]
    async fn a_kept_invitation_goes_in_through_import_and_tells_nobody() {
        let mut server = mockito::Server::new_async().await;
        let who = primary_is(&mut server, "toni@gmail.com").await;
        let held = uid_held(&mut server, "jf-1@example.net", "[]").await;
        let import = server
            .mock("POST", "/calendars/primary/events/import")
            .match_query(mockito::Matcher::Missing)
            .match_body(mockito::Matcher::PartialJson(serde_json::json!({
                "summary": "Jour fixe",
                "iCalUID": "jf-1@example.net",
                "organizer": { "email": "Boss@Example.net" },
                "attendees": [
                    { "email": "gast@example.net", "displayName": "Gast" },
                    { "email": "toni@gmail.com" }
                ]
            })))
            .with_status(200)
            .with_body(IMPORTED)
            .expect(1)
            .create_async()
            .await;
        let ordinary = server
            .mock("POST", "/calendars/primary/events")
            .match_query(mockito::Matcher::Any)
            .expect(0)
            .create_async()
            .await;

        let state = fixture_state(&server.url());
        let ev = create_event(&state, "primary", kept_invitation(Some("jf-1@example.net")))
            .await
            .unwrap();
        who.assert_async().await;
        held.assert_async().await;
        import.assert_async().await;
        ordinary.assert_async().await;
        assert_eq!(ev.id, "imp1");
        assert!(ev.organized_elsewhere);
        assert_eq!(ev.organizer.as_deref(), Some("Boss@Example.net"));
        assert_eq!(ev.ical_uid.as_deref(), Some("jf-1@example.net"));
    }

    /// Google does not say what an import does with a UID the calendar holds:
    /// it is asked first, and a held one is refused as `uid-taken` without an
    /// import.
    #[tokio::test]
    async fn a_uid_the_calendar_holds_is_refused_before_any_import() {
        let mut server = mockito::Server::new_async().await;
        primary_is(&mut server, "toni@gmail.com").await;
        let held = uid_held(&mut server, "jf-1@example.net", IMPORTED_LIST).await;
        let import = server
            .mock("POST", "/calendars/primary/events/import")
            .expect(0)
            .create_async()
            .await;

        let state = fixture_state(&server.url());
        let err = create_event(&state, "primary", kept_invitation(Some("jf-1@example.net")))
            .await
            .unwrap_err();
        held.assert_async().await;
        import.assert_async().await;
        match err {
            GoogleError::Refused {
                class: cal_core::ErrorClass::Conflict,
                refusal: cal_core::WriteRefusal::UidTaken,
                detail,
            } => assert_eq!(detail, "jf-1@example.net"),
            other => panic!("expected the uid-taken refusal, got {other:?}"),
        }
    }

    const IMPORTED_LIST: &str = r##"[{
      "id": "imp0", "summary": "Jour fixe", "iCalUID": "jf-1@example.net",
      "start": { "dateTime": "2026-11-24T09:00:00Z" },
      "end":   { "dateTime": "2026-11-24T10:00:00Z" }
    }]"##;

    /// A copy imported without the file's UID asks nothing and gets a UID of
    /// its own.
    #[tokio::test]
    async fn a_copy_without_the_files_uid_gets_one_of_its_own() {
        let mut server = mockito::Server::new_async().await;
        primary_is(&mut server, "toni@gmail.com").await;
        let asked = server
            .mock("GET", "/calendars/primary/events")
            .match_query(mockito::Matcher::Any)
            .expect(0)
            .create_async()
            .await;
        let import = server
            .mock("POST", "/calendars/primary/events/import")
            .match_body(mockito::Matcher::Regex(
                r#""iCalUID":"[0-9a-f-]{36}@aperio""#.into(),
            ))
            .with_status(200)
            .with_body(IMPORTED)
            .expect(1)
            .create_async()
            .await;

        let state = fixture_state(&server.url());
        create_event(&state, "primary", kept_invitation(None))
            .await
            .unwrap();
        asked.assert_async().await;
        import.assert_async().await;
    }

    /// The account's own meeting from a file is no invitation: it goes the
    /// ordinary way, telling nobody, as the host's guard left it.
    #[tokio::test]
    async fn the_accounts_own_meeting_from_a_file_goes_the_ordinary_way() {
        let mut server = mockito::Server::new_async().await;
        primary_is(&mut server, "boss@example.net").await;
        let import = server
            .mock("POST", "/calendars/primary/events/import")
            .expect(0)
            .create_async()
            .await;
        let ordinary = server
            .mock("POST", "/calendars/primary/events")
            .match_query(mockito::Matcher::UrlEncoded(
                "sendUpdates".into(),
                "none".into(),
            ))
            .with_status(200)
            .with_body(
                r##"{ "id": "own1", "summary": "Jour fixe",
                      "start": { "dateTime": "2026-11-24T09:00:00Z" },
                      "end":   { "dateTime": "2026-11-24T10:00:00Z" } }"##,
            )
            .expect(1)
            .create_async()
            .await;

        let state = fixture_state(&server.url());
        create_event(&state, "primary", kept_invitation(Some("jf-1@example.net")))
            .await
            .unwrap();
        import.assert_async().await;
        ordinary.assert_async().await;
    }

    /// A create that is no imported invitation never asks who the account is.
    #[tokio::test]
    async fn an_ordinary_create_does_not_ask_who_the_account_is() {
        let mut server = mockito::Server::new_async().await;
        let who = server
            .mock("GET", "/calendars/primary")
            .expect(0)
            .create_async()
            .await;
        server
            .mock("POST", "/calendars/primary/events")
            .match_query(mockito::Matcher::Any)
            .with_status(200)
            .with_body(
                r##"{ "id": "ev1", "summary": "Jour fixe",
                      "start": { "dateTime": "2026-11-24T09:00:00Z" },
                      "end":   { "dateTime": "2026-11-24T10:00:00Z" } }"##,
            )
            .create_async()
            .await;
        let state = fixture_state(&server.url());
        let plain = NewEvent {
            keeps_invitation: false,
            invites_by_file: false,
            ..kept_invitation(None)
        };
        create_event(&state, "primary", plain).await.unwrap();
        who.assert_async().await;
    }

    #[tokio::test]
    async fn delete_event_204_is_ok() {
        let mut server = mockito::Server::new_async().await;
        server
            .mock("DELETE", "/calendars/primary/events/abc123")
            .match_query(mockito::Matcher::Any)
            .with_status(204)
            .create_async()
            .await;
        let state = fixture_state(&server.url());
        delete_event(&state, &ItemRef::new("primary", "abc123"), false)
            .await
            .unwrap();
    }

    /// A change and a deletion go over the version they were made from alone. Google
    /// answers 412 where the event has another by now, and nothing is asked again.
    /// Where no version is known, none is named.
    #[tokio::test]
    async fn a_change_and_a_deletion_name_the_version_they_were_made_from() {
        const ANSWER: &str = r##"{"id":"flight-1","status":"confirmed","summary":"Flight",
             "etag":"\"8\"",
             "start":{"dateTime":"2026-06-05T08:00:00Z"},
             "end":{"dateTime":"2026-06-05T16:00:00Z"}}"##;
        let seen = Some("\"7\"".to_string());
        for (version, status) in [(seen.clone(), 412), (seen, 200), (None, 200)] {
            let mut server = mockito::Server::new_async().await;
            let named = || match &version {
                Some(version) => mockito::Matcher::Exact(version.clone()),
                None => mockito::Matcher::Missing,
            };
            let path = "/calendars/primary/events/flight-1?sendUpdates=none";
            let mut asked = Vec::new();
            for method in ["PATCH", "DELETE"] {
                let mock = server.mock(method, path).match_header("if-match", named());
                let mock = mock.with_status(status).with_body(ANSWER).expect(1);
                asked.push(mock.create_async().await);
            }
            let state = fixture_state(&server.url());
            let edit = Event {
                id: "flight-1".into(),
                etag: version.clone(),
                ..moved_override()
            };
            let changed = update_event(&state, &edit).await;
            let event = ItemRef::new("primary", "flight-1").seen_as(version.clone());
            let deleted = delete_event(&state, &event, false).await;
            for mock in asked {
                mock.assert_async().await;
            }
            if status == 200 {
                assert_eq!(changed.unwrap().etag.as_deref(), Some("\"8\""));
                deleted.unwrap();
                continue;
            }
            for err in [changed.unwrap_err(), deleted.unwrap_err()] {
                assert!(
                    matches!(err, GoogleError::Http { status: 412, .. }),
                    "{err:?}"
                );
            }
        }
    }

    #[tokio::test]
    async fn query_free_busy_parses_busy_blocks() {
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("POST", "/freeBusy")
            .match_body(mockito::Matcher::Regex(
                r#""id":"alice@example.com""#.into(),
            ))
            .with_status(200)
            .with_body(
                r##"{ "calendars": {
                    "alice@example.com": { "busy": [
                      { "start": "2026-05-25T10:00:00Z", "end": "2026-05-25T11:00:00Z" }
                    ] },
                    "bob@example.com": { "busy": [] }
                } }"##,
            )
            .create_async()
            .await;
        let state = fixture_state(&server.url());
        let range = DateRange::new(
            chrono::Utc.with_ymd_and_hms(2026, 5, 25, 9, 0, 0).unwrap(),
            chrono::Utc.with_ymd_and_hms(2026, 5, 25, 17, 0, 0).unwrap(),
        );
        let fb = query_free_busy(&state, &["alice@example.com", "bob@example.com"], range)
            .await
            .unwrap();
        m.assert_async().await;
        assert_eq!(fb.len(), 2);
        let alice = fb.iter().find(|f| f.email == "alice@example.com").unwrap();
        assert_eq!(alice.slots.len(), 1);
        assert_eq!(
            alice.slots[0].start.to_rfc3339(),
            "2026-05-25T10:00:00+00:00"
        );
        assert!(fb
            .iter()
            .find(|f| f.email == "bob@example.com")
            .unwrap()
            .slots
            .is_empty());
    }

    #[tokio::test]
    async fn create_with_attendees_and_notify_sets_send_updates_all() {
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("POST", "/calendars/primary/events")
            .match_query(mockito::Matcher::UrlEncoded(
                "sendUpdates".into(),
                "all".into(),
            ))
            .match_body(mockito::Matcher::AllOf(vec![
                mockito::Matcher::Regex(r#""email":"alice@example.com""#.into()),
                mockito::Matcher::Regex(r#""displayName":"Alice""#.into()),
            ]))
            .with_status(200)
            .with_body(
                r##"{ "id": "ev1", "summary": "Review",
                      "start": { "dateTime": "2026-05-25T10:00:00Z" },
                      "end":   { "dateTime": "2026-05-25T10:30:00Z" } }"##,
            )
            .create_async()
            .await;
        let state = fixture_state(&server.url());
        let new = NewEvent {
            organized_elsewhere: false,
            organizer: None,
            title: "Review".into(),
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
            attendees: vec!["Alice <alice@example.com>".into()],
            send_invitations: true,
            uid_to_keep: None,
            key: None,
            resumes: None,
            keeps_invitation: false,
            invites_by_file: false,
            changed_occurrences: Vec::new(),
        };
        create_event(&state, "primary", new).await.unwrap();
        m.assert_async().await;
    }

    /// A meeting whose invitations the user sends as a file is created and
    /// changed with `sendUpdates=none`, whatever the send flag says, and
    /// carries Aperio's marker (DESIGN-invitation-file.md).
    #[tokio::test]
    async fn a_meeting_invited_by_file_is_written_silently() {
        let mut server = mockito::Server::new_async().await;
        let answer = r##"{ "id": "ev1", "summary": "Review",
                      "start": { "dateTime": "2026-05-25T10:00:00Z" },
                      "end":   { "dateTime": "2026-05-25T10:30:00Z" },
                      "organizer": { "email": "me@example.com", "self": true },
                      "attendees": [{ "email": "alice@example.com" }],
                      "extendedProperties": { "private": { "aperioInvitesByFile": "true" } } }"##;
        let marked = mockito::Matcher::Regex(r#""aperioInvitesByFile":"true""#.into());
        let create = server
            .mock("POST", "/calendars/primary/events")
            .match_query(mockito::Matcher::UrlEncoded(
                "sendUpdates".into(),
                "none".into(),
            ))
            .match_body(marked.clone())
            .with_status(200)
            .with_body(answer)
            .create_async()
            .await;
        let patch = server
            .mock("PATCH", "/calendars/primary/events/ev1?sendUpdates=none")
            .match_body(marked)
            .with_status(200)
            .with_body(answer)
            .create_async()
            .await;
        let state = fixture_state(&server.url());
        let new = NewEvent {
            organized_elsewhere: false,
            organizer: None,
            title: "Review".into(),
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
            attendees: vec!["alice@example.com".into()],
            send_invitations: true,
            uid_to_keep: None,
            key: None,
            resumes: None,
            keeps_invitation: false,
            invites_by_file: true,
            changed_occurrences: Vec::new(),
        };
        let created = create_event(&state, "primary", new).await.unwrap();
        assert!(created.invites_by_file);
        let edit = Event {
            title: "Review, moved".into(),
            send_invitations: true,
            ..created
        };
        update_event(&state, &edit).await.unwrap();
        create.assert_async().await;
        patch.assert_async().await;
    }

    #[tokio::test]
    async fn rename_calendar_patches_summary() {
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("PATCH", "/calendars/primary")
            .match_body(mockito::Matcher::Regex("\"summary\":\"Arbeit\"".into()))
            .with_status(200)
            .with_body(r##"{"id":"primary","summary":"Arbeit"}"##)
            .create_async()
            .await;
        let state = fixture_state(&server.url());
        rename_calendar(&state, "primary", "Arbeit").await.unwrap();
        m.assert_async().await;
    }

    #[tokio::test]
    async fn add_event_exdate_cancels_the_matched_instance_via_patch() {
        let mut server = mockito::Server::new_async().await;
        // GET master (the calendar-walk lands here).
        let get_master = server
            .mock("GET", "/calendars/primary/events/master-1")
            .with_status(200)
            .with_body(
                r##"{"id":"master-1","start":{"dateTime":"2026-05-25T18:00:00Z"},
                     "end":{"dateTime":"2026-05-25T19:00:00Z"},
                     "recurrence":["RRULE:FREQ=WEEKLY"]}"##,
            )
            .create_async()
            .await;
        // Ask for the slot → Google returns the instance in the EVENT'S ZONE
        // (+02:00) with its own id. We must match on the parsed-to-UTC instant
        // (18:00Z), not the wall-clock "20:00" — the bug that made an earlier
        // lookup find nothing.
        let get_instances = server
            .mock(
                "GET",
                "/calendars/primary/events/master-1/instances\
                 ?showDeleted=true&originalStart=2026-06-01T18%3A00%3A00Z",
            )
            .with_status(200)
            .with_body(
                r##"{"items":[
                  {"id":"master-1_20260601T180000Z","status":"confirmed",
                   "start":{"dateTime":"2026-06-01T20:00:00+02:00"},
                   "originalStartTime":{"dateTime":"2026-06-01T20:00:00+02:00"}}
                ]}"##,
            )
            .create_async()
            .await;
        // Cancel via PATCH status:cancelled on the id GOOGLE returned.
        let patch = server
            .mock(
                "PATCH",
                "/calendars/primary/events/master-1_20260601T180000Z?sendUpdates=none",
            )
            .match_body(mockito::Matcher::Regex(
                r#""status":"cancelled""#.to_string(),
            ))
            .with_status(200)
            .with_body(r#"{"id":"master-1_20260601T180000Z","status":"cancelled"}"#)
            .create_async()
            .await;

        let state = fixture_state(&server.url());
        let occ = chrono::Utc.with_ymd_and_hms(2026, 6, 1, 18, 0, 0).unwrap();
        add_event_exdate(&state, &ItemRef::new("primary", "master-1"), occ, false)
            .await
            .unwrap();
        get_master.assert_async().await;
        get_instances.assert_async().await;
        patch.assert_async().await;
    }

    #[tokio::test]
    async fn add_event_exdate_cancels_an_all_day_instance() {
        let mut server = mockito::Server::new_async().await;
        server
            .mock("GET", "/calendars/primary/events/bday-1")
            .with_status(200)
            .with_body(
                r##"{"id":"bday-1","start":{"date":"2026-05-25"},"end":{"date":"2026-05-26"},
                     "recurrence":["RRULE:FREQ=DAILY"]}"##,
            )
            .create_async()
            .await;
        // An all-day series spells its slots as dates.
        server
            .mock(
                "GET",
                "/calendars/primary/events/bday-1/instances\
                 ?showDeleted=true&originalStart=2026-06-01",
            )
            .with_status(200)
            .with_body(
                r##"{"items":[
                  {"id":"bday-1_20260601","status":"confirmed",
                   "start":{"date":"2026-06-01"},
                   "originalStartTime":{"date":"2026-06-01"}}
                ]}"##,
            )
            .create_async()
            .await;
        let patch = server
            .mock(
                "PATCH",
                "/calendars/primary/events/bday-1_20260601?sendUpdates=none",
            )
            .with_status(200)
            .with_body(r#"{"id":"bday-1_20260601","status":"cancelled"}"#)
            .create_async()
            .await;

        let state = fixture_state(&server.url());
        let occ = chrono::Local
            .with_ymd_and_hms(2026, 6, 1, 0, 0, 0)
            .unwrap()
            .with_timezone(&chrono::Utc);
        add_event_exdate(&state, &ItemRef::new("primary", "bday-1"), occ, false)
            .await
            .unwrap();
        patch.assert_async().await;
    }

    /// Past a clock change the views hand in an all-day slot an hour off local
    /// midnight (they expand an all-day series in plain UTC). It still names
    /// its day, and Google answers that day with a date.
    #[tokio::test]
    async fn add_event_exdate_reads_an_all_day_slot_as_its_day() {
        for drift in [1, -1] {
            let mut server = mockito::Server::new_async().await;
            server
                .mock("GET", "/calendars/primary/events/bday-1")
                .with_status(200)
                .with_body(
                    r##"{"id":"bday-1","start":{"date":"2026-03-02"},"end":{"date":"2026-03-03"},
                         "recurrence":["RRULE:FREQ=DAILY"]}"##,
                )
                .create_async()
                .await;
            let lookup = server
                .mock(
                    "GET",
                    "/calendars/primary/events/bday-1/instances\
                     ?showDeleted=true&originalStart=2026-06-01",
                )
                .with_status(200)
                .with_body(
                    r##"{"items":[
                      {"id":"bday-1_20260601","status":"confirmed",
                       "originalStartTime":{"date":"2026-06-01"}}
                    ]}"##,
                )
                .create_async()
                .await;
            let patch = server
                .mock(
                    "PATCH",
                    "/calendars/primary/events/bday-1_20260601?sendUpdates=none",
                )
                .with_status(200)
                .with_body(r#"{"id":"bday-1_20260601","status":"cancelled"}"#)
                .create_async()
                .await;

            let state = fixture_state(&server.url());
            let slot = chrono::Local
                .with_ymd_and_hms(2026, 6, 1, 0, 0, 0)
                .unwrap()
                .with_timezone(&chrono::Utc)
                + chrono::Duration::hours(drift);
            add_event_exdate(&state, &ItemRef::new("primary", "bday-1"), slot, false)
                .await
                .unwrap();
            lookup.assert_async().await;
            patch.assert_async().await;
        }
    }

    #[tokio::test]
    async fn add_event_exdate_notifies_attendees_when_requested() {
        // Organizer cancelling just this occurrence with notification →
        // the instance PATCH carries sendUpdates=all (not none).
        let mut server = mockito::Server::new_async().await;
        server
            .mock("GET", "/calendars/primary/events/master-1")
            .with_status(200)
            .with_body(
                r##"{"id":"master-1","start":{"dateTime":"2026-05-25T18:00:00Z"},
                     "end":{"dateTime":"2026-05-25T19:00:00Z"},
                     "recurrence":["RRULE:FREQ=WEEKLY"]}"##,
            )
            .create_async()
            .await;
        server
            .mock(
                "GET",
                mockito::Matcher::Regex(
                    r"^/calendars/primary/events/master-1/instances\?.*".to_string(),
                ),
            )
            .with_status(200)
            .with_body(
                r##"{"items":[
                  {"id":"master-1_20260601T180000Z","status":"confirmed",
                   "originalStartTime":{"dateTime":"2026-06-01T18:00:00Z"}}
                ]}"##,
            )
            .create_async()
            .await;
        // The PATCH must hit sendUpdates=all — a mock without it would 501.
        let patch = server
            .mock(
                "PATCH",
                "/calendars/primary/events/master-1_20260601T180000Z?sendUpdates=all",
            )
            .match_body(mockito::Matcher::Regex(
                r#""status":"cancelled""#.to_string(),
            ))
            .with_status(200)
            .with_body(r#"{"id":"master-1_20260601T180000Z","status":"cancelled"}"#)
            .create_async()
            .await;

        let state = fixture_state(&server.url());
        let occ = chrono::Utc.with_ymd_and_hms(2026, 6, 1, 18, 0, 0).unwrap();
        add_event_exdate(&state, &ItemRef::new("primary", "master-1"), occ, true)
            .await
            .unwrap();
        patch.assert_async().await;
    }

    #[tokio::test]
    async fn add_event_exdate_is_idempotent_when_instance_already_cancelled() {
        let mut server = mockito::Server::new_async().await;
        server
            .mock("GET", "/calendars/primary/events/master-2")
            .with_status(200)
            .with_body(
                r##"{"id":"master-2","start":{"dateTime":"2026-05-25T18:00:00Z"},
                     "end":{"dateTime":"2026-05-25T19:00:00Z"},
                     "recurrence":["RRULE:FREQ=WEEKLY"]}"##,
            )
            .create_async()
            .await;
        // The slot is ALREADY cancelled — showDeleted surfaces it — so we recognise
        // it and issue NO PATCH (no PATCH mock below, so a stray call would 501/panic).
        server
            .mock(
                "GET",
                mockito::Matcher::Regex(
                    r"^/calendars/primary/events/master-2/instances\?.*showDeleted=true"
                        .to_string(),
                ),
            )
            .with_status(200)
            .with_body(
                r##"{"items":[
                  {"id":"master-2_20260601T180000Z","status":"cancelled",
                   "originalStartTime":{"dateTime":"2026-06-01T18:00:00Z"}}
                ]}"##,
            )
            .create_async()
            .await;

        let state = fixture_state(&server.url());
        let occ = chrono::Utc.with_ymd_and_hms(2026, 6, 1, 18, 0, 0).unwrap();
        add_event_exdate(&state, &ItemRef::new("primary", "master-2"), occ, false)
            .await
            .unwrap();
    }

    /// A weekly master whose 1 June 18:00Z instance was moved three days on.
    async fn serve_moved_instance(server: &mut mockito::Server) {
        server
            .mock("GET", "/calendars/primary/events/master-1")
            .with_status(200)
            .with_body(
                r##"{"id":"master-1","start":{"dateTime":"2026-05-25T18:00:00Z"},
                     "end":{"dateTime":"2026-05-25T19:00:00Z"},
                     "recurrence":["RRULE:FREQ=WEEKLY"]}"##,
            )
            .create_async()
            .await;
        server
            .mock(
                "GET",
                "/calendars/primary/events/master-1/instances\
                 ?showDeleted=true&originalStart=2026-06-01T18%3A00%3A00Z",
            )
            .with_status(200)
            .with_body(
                r##"{"items":[
                  {"id":"master-1_20260601T180000Z","status":"confirmed",
                   "recurringEventId":"master-1",
                   "start":{"dateTime":"2026-06-04T20:00:00+02:00"},
                   "end":{"dateTime":"2026-06-04T21:00:00+02:00"},
                   "originalStartTime":{"dateTime":"2026-06-01T20:00:00+02:00"}}
                ]}"##,
            )
            .create_async()
            .await;
    }

    #[tokio::test]
    async fn add_event_exdate_finds_an_instance_moved_far_by_its_slot() {
        // A window around the slot misses an instance moved out of it, and in a
        // daily series its nearest neighbour sat inside the window instead.
        let mut server = mockito::Server::new_async().await;
        serve_moved_instance(&mut server).await;
        let patch = server
            .mock(
                "PATCH",
                "/calendars/primary/events/master-1_20260601T180000Z?sendUpdates=none",
            )
            .match_body(mockito::Matcher::Regex(
                r#""status":"cancelled""#.to_string(),
            ))
            .with_status(200)
            .with_body(r#"{"id":"master-1_20260601T180000Z","status":"cancelled"}"#)
            .create_async()
            .await;

        let state = fixture_state(&server.url());
        let slot = chrono::Utc.with_ymd_and_hms(2026, 6, 1, 18, 0, 0).unwrap();
        add_event_exdate(&state, &ItemRef::new("primary", "master-1"), slot, false)
            .await
            .unwrap();
        patch.assert_async().await;
    }

    #[tokio::test]
    async fn add_event_exdate_never_cancels_another_slot() {
        // Whatever comes back, only the exact slot is cancelled. Nothing in it
        // is an error, not a success: the occurrence the user sees is still there.
        let mut server = mockito::Server::new_async().await;
        server
            .mock("GET", "/calendars/primary/events/master-1")
            .with_status(200)
            .with_body(
                r##"{"id":"master-1","start":{"dateTime":"2026-05-25T18:00:00Z"},
                     "end":{"dateTime":"2026-05-25T19:00:00Z"},
                     "recurrence":["RRULE:FREQ=DAILY"]}"##,
            )
            .create_async()
            .await;
        server
            .mock(
                "GET",
                mockito::Matcher::Regex(
                    r"^/calendars/primary/events/master-1/instances\?".to_string(),
                ),
            )
            .with_status(200)
            .with_body(
                r##"{"items":[
                  {"id":"master-1_20260531T180000Z","status":"confirmed",
                   "originalStartTime":{"dateTime":"2026-05-31T18:00:00Z"}}
                ]}"##,
            )
            .create_async()
            .await;
        let patch = server
            .mock("PATCH", mockito::Matcher::Any)
            .expect(0)
            .create_async()
            .await;

        let state = fixture_state(&server.url());
        let slot = chrono::Utc.with_ymd_and_hms(2026, 6, 1, 18, 0, 0).unwrap();
        let err = add_event_exdate(&state, &ItemRef::new("primary", "master-1"), slot, false)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("nothing was cancelled"), "{err}");
        patch.assert_async().await;
    }

    fn moved_override() -> Event {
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
            id: "master-1::rid::2026-06-01T18:00:00Z".into(),
            calendar_id: "primary".into(),
            title: "Moved again".into(),
            description: None,
            location: None,
            start: chrono::Utc.with_ymd_and_hms(2026, 6, 5, 18, 0, 0).unwrap(),
            end: chrono::Utc.with_ymd_and_hms(2026, 6, 5, 19, 0, 0).unwrap(),
            all_day: false,
            recurrence: None,
            tzid: None,
            end_tzid: None,
            color_label: None,
            color_hex: None,
            reminders: vec![],
            sound: None,
            attendees: vec![],
            created_at: chrono::Utc::now(),
            updated_at: chrono::Utc::now(),
            etag: None,
            organizer: None,
            attendee_responses: vec![],
            send_invitations: false,
            truncate_tail_overrides: false,
            accepts_exception_loss: false,
            occurrence_shift_minutes: None,
            deletions_not_restored: Vec::new(),
            deletions_left: Vec::new(),
            last_look_error: None,
            cancelled: false,
            scheduling_silenced: false,
            invites_by_file: false,
            ical_uid: None,
        }
    }

    #[tokio::test]
    async fn update_event_on_an_override_patches_the_instance_in_its_slot() {
        let mut server = mockito::Server::new_async().await;
        serve_moved_instance(&mut server).await;
        let sent = Arc::new(std::sync::Mutex::new(String::new()));
        let sink = Arc::clone(&sent);
        let patch = server
            .mock(
                "PATCH",
                "/calendars/primary/events/master-1_20260601T180000Z?sendUpdates=none",
            )
            .with_status(200)
            .with_body_from_request(move |request| {
                *sink.lock().unwrap() = request.utf8_lossy_body().unwrap().into_owned();
                br##"{"id":"master-1_20260601T180000Z","status":"confirmed",
                     "summary":"Moved again","recurringEventId":"master-1",
                     "start":{"dateTime":"2026-06-05T18:00:00Z","timeZone":"Europe/Berlin"},
                     "end":{"dateTime":"2026-06-05T19:00:00Z","timeZone":"America/New_York"},
                     "originalStartTime":{"dateTime":"2026-06-01T18:00:00Z"}}"##
                    .to_vec()
            })
            .create_async()
            .await;

        let state = fixture_state(&server.url());
        // The row carries the occurrence's zones, each edge its own (T9).
        let moved = Event {
            tzid: Some("Europe/Berlin".into()),
            end_tzid: Some("America/New_York".into()),
            ..moved_override()
        };
        let updated = update_event(&state, &moved).await.unwrap();
        patch.assert_async().await;
        let sent = sent.lock().unwrap().clone();
        assert!(sent.contains(r#""summary":"Moved again""#), "{sent}");
        assert!(
            !sent.contains("recurrence"),
            "one occurrence carries no rule of its own: {sent}"
        );
        let body: serde_json::Value = serde_json::from_str(&sent).unwrap();
        assert_eq!(
            (&body["start"]["timeZone"], &body["end"]["timeZone"]),
            (
                &serde_json::json!("Europe/Berlin"),
                &serde_json::json!("America/New_York")
            ),
            "an occurrence goes out in its own zones (T9, 4d): {sent}"
        );
        assert_eq!(updated.id, moved_override().id, "keeps its override id");
        assert_eq!(updated.title, "Moved again");
        assert_eq!(
            (updated.tzid.as_deref(), updated.end_tzid.as_deref()),
            (Some("Europe/Berlin"), Some("America/New_York"))
        );
    }

    /// A single read in its zones is written back in them, each edge in its
    /// own, and Google's answer reads the same (DESIGN-event-time-zone.md,
    /// T3 and T4).
    #[tokio::test]
    async fn a_read_single_is_written_back_in_its_zones() {
        const ROW: &str = r##"{"id":"flight-1","status":"confirmed","summary":"Flight",
             "start":{"dateTime":"2026-06-05T08:00:00Z","timeZone":"Europe/Berlin"},
             "end":{"dateTime":"2026-06-05T16:00:00Z","timeZone":"America/New_York"}}"##;
        let mut server = mockito::Server::new_async().await;
        let sent = Arc::new(std::sync::Mutex::new(String::new()));
        let sink = Arc::clone(&sent);
        let patch = server
            .mock(
                "PATCH",
                "/calendars/primary/events/flight-1?sendUpdates=none",
            )
            .with_status(200)
            .with_body_from_request(move |request| {
                *sink.lock().unwrap() = request.utf8_lossy_body().unwrap().into_owned();
                ROW.as_bytes().to_vec()
            })
            .create_async()
            .await;

        let entry: EventEntry = serde_json::from_str(ROW).unwrap();
        let read = map_event(entry, "primary").unwrap().unwrap();
        assert_eq!(
            (read.tzid.as_deref(), read.end_tzid.as_deref()),
            (Some("Europe/Berlin"), Some("America/New_York"))
        );
        let state = fixture_state(&server.url());
        let updated = update_event(&state, &read).await.unwrap();
        patch.assert_async().await;
        let sent = sent.lock().unwrap().clone();
        let body: serde_json::Value = serde_json::from_str(&sent).unwrap();
        assert_eq!(body["start"]["timeZone"], "Europe/Berlin", "{sent}");
        assert_eq!(body["end"]["timeZone"], "America/New_York", "{sent}");
        assert_eq!(
            (updated.tzid.as_deref(), updated.end_tzid.as_deref()),
            (Some("Europe/Berlin"), Some("America/New_York"))
        );
    }

    /// A new single hands Google each edge's zone, and the echo reads them
    /// back.
    #[tokio::test]
    async fn create_event_sends_a_singles_zones() {
        let mut server = mockito::Server::new_async().await;
        let sent = Arc::new(std::sync::Mutex::new(String::new()));
        let sink = Arc::clone(&sent);
        let post = server
            .mock("POST", "/calendars/primary/events")
            .match_query(mockito::Matcher::Any)
            .with_status(200)
            .with_body_from_request(move |request| {
                *sink.lock().unwrap() = request.utf8_lossy_body().unwrap().into_owned();
                br##"{"id":"new-1","summary":"Flight",
                     "start":{"dateTime":"2026-06-05T08:00:00Z","timeZone":"Europe/Berlin"},
                     "end":{"dateTime":"2026-06-05T16:00:00Z","timeZone":"America/New_York"}}"##
                    .to_vec()
            })
            .create_async()
            .await;

        let state = fixture_state(&server.url());
        let new = NewEvent {
            organized_elsewhere: false,
            organizer: None,
            title: "Flight".into(),
            description: None,
            location: None,
            start: chrono::Utc.with_ymd_and_hms(2026, 6, 5, 8, 0, 0).unwrap(),
            end: chrono::Utc.with_ymd_and_hms(2026, 6, 5, 16, 0, 0).unwrap(),
            all_day: false,
            recurrence: None,
            tzid: Some("Europe/Berlin".into()),
            end_tzid: Some("America/New_York".into()),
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
        let ev = create_event(&state, "primary", new).await.unwrap();
        post.assert_async().await;
        let sent = sent.lock().unwrap().clone();
        let body: serde_json::Value = serde_json::from_str(&sent).unwrap();
        assert_eq!(body["start"]["timeZone"], "Europe/Berlin", "{sent}");
        assert_eq!(body["end"]["timeZone"], "America/New_York", "{sent}");
        assert_eq!(
            (ev.tzid.as_deref(), ev.end_tzid.as_deref()),
            (Some("Europe/Berlin"), Some("America/New_York"))
        );
    }

    /// A series made single (decision 280): the PATCH sends Google's delete
    /// value, and the changed occurrences Google keeps as events of their own
    /// are removed afterwards, silently — only the series' own, and not one
    /// that is cancelled already.
    #[tokio::test]
    async fn update_event_takes_the_repeat_away_and_removes_the_changed_occurrences() {
        let mut server = mockito::Server::new_async().await;
        let patch = server
            .mock(
                "PATCH",
                "/calendars/primary/events/master-1?sendUpdates=none",
            )
            .match_body(mockito::Matcher::Regex(r#""recurrence":null"#.into()))
            .with_status(200)
            .with_body(
                r##"{"id":"master-1","status":"confirmed","summary":"Moved again",
                     "iCalUID":"series-1@google.com",
                     "start":{"dateTime":"2026-06-05T18:00:00Z"},
                     "end":{"dateTime":"2026-06-05T19:00:00Z"}}"##,
            )
            .create_async()
            .await;
        let listed = server
            .mock("GET", "/calendars/primary/events")
            .match_query(mockito::Matcher::AllOf(vec![
                mockito::Matcher::UrlEncoded("iCalUID".into(), "series-1@google.com".into()),
                mockito::Matcher::UrlEncoded("singleEvents".into(), "false".into()),
            ]))
            .with_status(200)
            .with_body(
                r##"{"items":[
                  {"id":"master-1","status":"confirmed","iCalUID":"series-1@google.com",
                   "start":{"dateTime":"2026-06-05T18:00:00Z"},
                   "end":{"dateTime":"2026-06-05T19:00:00Z"}},
                  {"id":"master-1_20260601T180000Z","status":"confirmed",
                   "recurringEventId":"master-1",
                   "start":{"dateTime":"2026-05-30T18:00:00Z"},
                   "end":{"dateTime":"2026-05-30T19:00:00Z"},
                   "originalStartTime":{"dateTime":"2026-06-01T18:00:00Z"}},
                  {"id":"master-1_20260615T180000Z","status":"cancelled",
                   "recurringEventId":"master-1",
                   "start":{"dateTime":"2026-06-15T18:00:00Z"},
                   "end":{"dateTime":"2026-06-15T19:00:00Z"},
                   "originalStartTime":{"dateTime":"2026-06-15T18:00:00Z"}},
                  {"id":"other_20260608T180000Z","status":"confirmed",
                   "recurringEventId":"other",
                   "start":{"dateTime":"2026-06-08T18:00:00Z"},
                   "end":{"dateTime":"2026-06-08T19:00:00Z"},
                   "originalStartTime":{"dateTime":"2026-06-08T18:00:00Z"}}
                ]}"##,
            )
            .create_async()
            .await;
        let removed = server
            .mock(
                "DELETE",
                "/calendars/primary/events/master-1_20260601T180000Z?sendUpdates=none",
            )
            .with_status(204)
            .create_async()
            .await;
        let left = server
            .mock(
                "DELETE",
                mockito::Matcher::Regex(
                    r"^/calendars/primary/events/(other|master-1_20260615)".into(),
                ),
            )
            .expect(0)
            .create_async()
            .await;

        let state = fixture_state(&server.url());
        let made_single = Event {
            id: "master-1".into(),
            clear_recurrence: true,
            ..moved_override()
        };
        let updated = update_event(&state, &made_single).await.unwrap();
        patch.assert_async().await;
        listed.assert_async().await;
        removed.assert_async().await;
        left.assert_async().await;
        assert!(updated.recurrence.is_none());
    }

    /// The changed occurrences behind the end of a series that was cut go as well, of a
    /// series of whole days those of the days behind it.
    #[tokio::test]
    async fn a_cut_series_of_days_loses_its_changed_occurrences_behind_the_end() {
        let instance = |day: &str| {
            serde_json::json!({
                "id": format!("master-1_{day}"), "status": "confirmed",
                "recurringEventId": "master-1", "originalStartTime": { "date": day },
                "start": { "date": day }, "end": { "date": "2026-08-20" },
            })
        };
        let mut server = mockito::Server::new_async().await;
        let _patch = server
            .mock(
                "PATCH",
                "/calendars/primary/events/master-1?sendUpdates=none",
            )
            .with_body(
                r#"{"id":"master-1","status":"confirmed","summary":"Moved again",
                    "start":{"date":"2026-08-03"},"end":{"date":"2026-08-04"}}"#,
            )
            .create_async()
            .await;
        let days = ["2026-08-09", "2026-08-10", "2026-08-11", "2026-08-12"];
        let _listed = server
            .mock("GET", "/calendars/primary/events")
            .match_query(mockito::Matcher::Any)
            .with_body(serde_json::json!({ "items": days.map(instance) }).to_string())
            .create_async()
            .await;
        let mut deletions = Vec::new();
        for (day, times) in days.iter().zip([0, 0, 1, 1]) {
            let path = format!("/calendars/primary/events/master-1_{day}?sendUpdates=none");
            let deletion = server.mock("DELETE", path.as_str()).with_status(204);
            deletions.push(deletion.expect(times).create_async().await);
        }

        let first = NaiveDate::from_ymd_opt(2026, 8, 3).unwrap();
        let cut = Event {
            id: "master-1".into(),
            all_day: true,
            start: local_midnight(first),
            end: local_midnight(first.succ_opt().unwrap()),
            recurrence: Some(EventRecurrence {
                rrule: "FREQ=DAILY;UNTIL=20260810".into(),
                exceptions: Vec::new(),
            }),
            truncate_tail_overrides: true,
            ..moved_override()
        };
        update_event(&fixture_state(&server.url()), &cut)
            .await
            .unwrap();
        for deletion in deletions {
            deletion.assert_async().await;
        }
    }

    /// Without the host's signal a series edit neither deletes the repeat nor
    /// looks for changed occurrences; and a cleanup that fails leaves the
    /// save standing.
    #[tokio::test]
    async fn only_the_signal_removes_a_repeat_and_a_failed_cleanup_keeps_the_save() {
        let mut server = mockito::Server::new_async().await;
        let sent = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let sink = Arc::clone(&sent);
        let patch = server
            .mock(
                "PATCH",
                "/calendars/primary/events/master-1?sendUpdates=none",
            )
            .with_status(200)
            .with_body_from_request(move |request| {
                sink.lock()
                    .unwrap()
                    .push(request.utf8_lossy_body().unwrap().into_owned());
                br##"{"id":"master-1","status":"confirmed","summary":"Moved again",
                     "iCalUID":"series-1@google.com",
                     "start":{"dateTime":"2026-06-05T18:00:00Z"},
                     "end":{"dateTime":"2026-06-05T19:00:00Z"}}"##
                    .to_vec()
            })
            .expect(2)
            .create_async()
            .await;
        let listed = server
            .mock("GET", "/calendars/primary/events")
            .match_query(mockito::Matcher::Any)
            .with_status(500)
            .with_body(r#"{"error":{"code":500,"message":"backend"}}"#)
            .expect(1)
            .create_async()
            .await;

        let state = fixture_state(&server.url());
        let edit = Event {
            id: "master-1".into(),
            ..moved_override()
        };
        update_event(&state, &edit).await.unwrap();
        let made_single = Event {
            clear_recurrence: true,
            ..edit
        };
        let updated = update_event(&state, &made_single).await.unwrap();
        assert_eq!(updated.title, "Moved again");
        patch.assert_async().await;
        listed.assert_async().await;
        let sent = sent.lock().unwrap().clone();
        assert!(!sent[0].contains("recurrence"), "{}", sent[0]);
        assert!(sent[1].contains(r#""recurrence":null"#), "{}", sent[1]);
    }

    /// Decision 280: the changed occurrences go only once Google's answer
    /// shows the repeat gone. One that still repeats, even with a rule
    /// Aperio cannot read, keeps them: deleting an instance of a live series
    /// would cancel it.
    #[tokio::test]
    async fn a_repeat_google_kept_keeps_its_changed_occurrences() {
        for kept in ["RRULE:FREQ=WEEKLY", "RRULE:FREQ=FORTNIGHTLY-ISH"] {
            let mut server = mockito::Server::new_async().await;
            let patch = server
                .mock(
                    "PATCH",
                    "/calendars/primary/events/master-1?sendUpdates=none",
                )
                .match_body(mockito::Matcher::Regex(r#""recurrence":null"#.into()))
                .with_status(200)
                .with_body(format!(
                    r#"{{"id":"master-1","status":"confirmed","summary":"Moved again",
                        "iCalUID":"series-1@google.com","recurrence":["{kept}"],
                        "start":{{"dateTime":"2026-06-05T18:00:00Z"}},
                        "end":{{"dateTime":"2026-06-05T19:00:00Z"}}}}"#
                ))
                .create_async()
                .await;
            let listed = server
                .mock("GET", mockito::Matcher::Any)
                .expect(0)
                .create_async()
                .await;
            let removed = server
                .mock("DELETE", mockito::Matcher::Any)
                .expect(0)
                .create_async()
                .await;

            let state = fixture_state(&server.url());
            let made_single = Event {
                id: "master-1".into(),
                clear_recurrence: true,
                ..moved_override()
            };
            update_event(&state, &made_single).await.unwrap();
            patch.assert_async().await;
            listed.assert_async().await;
            removed.assert_async().await;
        }
    }

    #[tokio::test]
    async fn update_event_on_an_override_refuses_an_empty_slot() {
        let mut server = mockito::Server::new_async().await;
        server
            .mock("GET", "/calendars/primary/events/master-1")
            .with_status(200)
            .with_body(
                r##"{"id":"master-1","start":{"dateTime":"2026-05-25T18:00:00Z"},
                     "end":{"dateTime":"2026-05-25T19:00:00Z"},
                     "recurrence":["RRULE:FREQ=WEEKLY"]}"##,
            )
            .create_async()
            .await;
        server
            .mock(
                "GET",
                mockito::Matcher::Regex(
                    r"^/calendars/primary/events/master-1/instances\?".to_string(),
                ),
            )
            .with_status(200)
            .with_body(r#"{"items":[]}"#)
            .create_async()
            .await;
        let patch = server
            .mock("PATCH", mockito::Matcher::Any)
            .expect(0)
            .create_async()
            .await;

        let state = fixture_state(&server.url());
        let err = update_event(&state, &moved_override()).await.unwrap_err();
        assert!(err.to_string().contains("refusing"), "{err}");
        patch.assert_async().await;
    }

    #[tokio::test]
    async fn get_json_surfaces_non_401_failure_immediately() {
        let mut server = mockito::Server::new_async().await;
        server
            .mock("GET", "/users/me/calendarList")
            .with_status(500)
            .with_body("server error")
            .create_async()
            .await;
        let state = fixture_state(&server.url());
        let err = list_calendars(&state).await.unwrap_err();
        assert!(matches!(err, GoogleError::Http { status: 500, .. }));
    }

    /// A Berlin series whose deletion another app wrote in Google's own
    /// spelling, renamed: what the PATCH carries.
    async fn rename_series(keep_fields: Vec<cal_core::event_diff::EventField>) -> String {
        let mut server = mockito::Server::new_async().await;
        let sent = Arc::new(std::sync::Mutex::new(String::new()));
        let sink = Arc::clone(&sent);
        let answer = br##"{"id":"series-1","summary":"Renamed",
            "start":{"dateTime":"2026-05-25T07:00:00Z","timeZone":"Europe/Berlin"},
            "end":{"dateTime":"2026-05-25T08:00:00Z","timeZone":"Europe/Berlin"},
            "recurrence":["RRULE:FREQ=WEEKLY","EXDATE;TZID=Europe/Berlin:20260601T090000"]}"##;
        let patch = server
            .mock(
                "PATCH",
                "/calendars/primary/events/series-1?sendUpdates=none",
            )
            .with_status(200)
            .with_body_from_request(move |request| {
                *sink.lock().unwrap() = request.utf8_lossy_body().unwrap().into_owned();
                answer.to_vec()
            })
            .expect(1)
            .create_async()
            .await;
        let read: EventEntry = serde_json::from_slice(answer).unwrap();
        let mut series = map_event(read, "primary").unwrap().unwrap();
        series.title = "Renamed".into();
        series.keep_fields = keep_fields;

        let state = fixture_state(&server.url());
        update_event(&state, &series).await.unwrap();
        patch.assert_async().await;
        let body = sent.lock().unwrap().clone();
        body
    }

    /// Decision 205: a rename leaves Google's start, end and repeat lines as
    /// they are, so another app's deletion, any line Aperio does not read and
    /// another device's newer start all stay, and stay together.
    #[tokio::test]
    async fn a_rename_leaves_the_repeat_lines_alone() {
        use cal_core::event_diff::EventField;
        let body = rename_series(vec![
            EventField::Description,
            EventField::Location,
            EventField::Start,
            EventField::End,
            EventField::AllDay,
            EventField::Recurrence,
            EventField::Zone,
            EventField::EndZone,
            EventField::Reminders,
        ])
        .await;
        assert!(body.contains(r#""summary":"Renamed""#), "{body}");
        for left_alone in ["recurrence", "\"start\"", "\"end\""] {
            assert!(!body.contains(left_alone), "{left_alone}: {body}");
        }
    }

    /// Without a copy proven to be the one the editor opened, the lines are
    /// written — the deletion among them, as Google spelled it. Before, it
    /// was not read, so the save erased it and the occurrence came back.
    #[tokio::test]
    async fn a_series_written_whole_keeps_another_apps_deletion() {
        let body = rename_series(Vec::new()).await;
        let json: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(
            json["recurrence"],
            serde_json::json!([
                "RRULE:FREQ=WEEKLY",
                "EXDATE;TZID=Europe/Berlin:20260601T090000"
            ]),
            "{body}"
        );
    }

    /// A series comes whole by its UID: the head and its changed and
    /// cancelled occurrences wherever they lie, under the ids the full read
    /// gives them; a row of another series stays out (review rounds 2 and 3).
    #[tokio::test]
    async fn series_rows_finds_every_occurrence_by_its_uid() {
        use chrono::Datelike;
        let mut server = mockito::Server::new_async().await;
        let listed = server
            .mock("GET", "/calendars/primary/events")
            .match_query(mockito::Matcher::AllOf(vec![
                mockito::Matcher::UrlEncoded("iCalUID".into(), "jf-1@aperio".into()),
                mockito::Matcher::UrlEncoded("singleEvents".into(), "false".into()),
                mockito::Matcher::UrlEncoded("showDeleted".into(), "true".into()),
            ]))
            .with_status(200)
            .with_body(
                r##"{"items":[
                  {"id":"m1","iCalUID":"jf-1@aperio","status":"confirmed",
                   "start":{"dateTime":"2026-06-01T09:00:00+02:00","timeZone":"Europe/Berlin"},
                   "end":{"dateTime":"2026-06-01T10:00:00+02:00","timeZone":"Europe/Berlin"},
                   "recurrence":["RRULE:FREQ=WEEKLY"]},
                  {"id":"m1_20310602T070000Z","recurringEventId":"m1","iCalUID":"jf-1@aperio",
                   "status":"confirmed",
                   "originalStartTime":{"dateTime":"2031-06-02T09:00:00+02:00"},
                   "start":{"dateTime":"2031-06-02T12:00:00+02:00","timeZone":"Europe/Berlin"},
                   "end":{"dateTime":"2031-06-02T13:00:00+02:00","timeZone":"America/New_York"}},
                  {"id":"m1_20300603T070000Z","recurringEventId":"m1","status":"cancelled",
                   "originalStartTime":{"dateTime":"2030-06-03T09:00:00+02:00"}},
                  {"id":"other_20300603T070000Z","recurringEventId":"other","status":"cancelled",
                   "originalStartTime":{"dateTime":"2030-06-03T09:00:00+02:00"}}
                ]}"##,
            )
            .create_async()
            .await;
        let state = fixture_state(&server.url());
        let rows = series_rows(&state, "primary", "m1", Some("jf-1@aperio"))
            .await
            .unwrap();
        listed.assert_async().await;
        assert_eq!(rows.len(), 3, "{rows:?}");
        assert!(
            rows.iter().any(|r| r.id == "m1" && r.recurrence.is_some()),
            "{rows:?}"
        );
        assert!(
            rows.iter()
                .all(|r| r.id == "m1" || r.id.starts_with("m1::rid::")),
            "{rows:?}"
        );
        assert!(rows.iter().any(|r| !r.cancelled && r.start.year() == 2031));
        assert!(rows.iter().any(|r| r.cancelled && r.start.year() == 2030));
        // The head and a changed occurrence read their own zones (T9, 4d); a
        // cancelled one Google sends without a `start` has none.
        for row in &rows {
            let zones = (row.tzid.as_deref(), row.end_tzid.as_deref());
            if row.id == "m1" {
                assert_eq!(zones, (Some("Europe/Berlin"), Some("Europe/Berlin")));
            } else if row.cancelled {
                assert_eq!(zones, (None, None), "{}", row.id);
            } else {
                assert_eq!(
                    zones,
                    (Some("Europe/Berlin"), Some("America/New_York")),
                    "{}",
                    row.id
                );
            }
        }
    }

    /// Without a UID at hand, the master is read for it.
    #[tokio::test]
    async fn series_rows_reads_the_uid_it_lacks() {
        let mut server = mockito::Server::new_async().await;
        let master = server
            .mock("GET", "/calendars/primary/events/m1")
            .with_status(200)
            .with_body(
                r#"{"id":"m1","iCalUID":"jf-1@aperio",
                    "start":{"dateTime":"2026-06-01T07:00:00Z"},
                    "end":{"dateTime":"2026-06-01T08:00:00Z"},
                    "recurrence":["RRULE:FREQ=WEEKLY"]}"#,
            )
            .create_async()
            .await;
        let listed = server
            .mock("GET", "/calendars/primary/events")
            .match_query(mockito::Matcher::UrlEncoded(
                "iCalUID".into(),
                "jf-1@aperio".into(),
            ))
            .with_status(200)
            .with_body(r#"{"items":[]}"#)
            .create_async()
            .await;
        let state = fixture_state(&server.url());
        let rows = series_rows(&state, "primary", "m1", None).await.unwrap();
        master.assert_async().await;
        listed.assert_async().await;
        assert!(rows.is_empty());
    }
}

#[cfg(test)]
mod directory_precondition_tests {
    use super::{is_directory_precondition, is_directory_scope_not_granted};

    /// Google's answer to a scope the sign-in did not ask for. The method name
    /// sits far past the 300 characters an error keeps.
    const NOT_GRANTED: &str = r#"{"error":{"code":403,"message":"Request had insufficient authentication scopes.","errors":[{"message":"Insufficient Permission","domain":"global","reason":"insufficientPermissions"}],"status":"PERMISSION_DENIED","details":[{"@type":"type.googleapis.com/google.rpc.ErrorInfo","reason":"ACCESS_TOKEN_SCOPE_INSUFFICIENT","domain":"googleapis.com","metadata":{"service":"people.googleapis.com","method":"google.people.v1.PeopleService.ListDirectoryPeople"}}]}}"#;

    /// A built-in sign-in has no directory scope (decision 281): both
    /// directory methods answer 403, and neither is a failure.
    #[test]
    fn a_directory_scope_not_granted_is_expected() {
        for path in [
            "/v1/people:listDirectoryPeople",
            "/v1/people:searchDirectoryPeople",
        ] {
            assert!(
                is_directory_scope_not_granted(403, path, NOT_GRANTED),
                "{path}"
            );
        }
        // Only the ErrorInfo reason, no `errors` list: still recognised.
        let details_only = r#"{"error":{"code":403,"status":"PERMISSION_DENIED","details":[{"reason":"ACCESS_TOKEN_SCOPE_INSUFFICIENT"}]}}"#;
        assert!(is_directory_scope_not_granted(
            403,
            "/v1/people:listDirectoryPeople",
            details_only
        ));
    }

    /// A missing scope anywhere else is a real problem and keeps its warning,
    /// and so does any other refusal of the directory.
    #[test]
    fn a_scope_missing_elsewhere_still_warns() {
        for path in [
            "/calendar/v3/calendars/primary",
            "/tasks/v1/users/@me/lists",
            "/v1/people:searchContacts",
        ] {
            assert!(
                !is_directory_scope_not_granted(403, path, NOT_GRANTED),
                "{path}"
            );
        }
        let other = r#"{"error":{"code":403,"errors":[{"reason":"forbidden"}],"status":"PERMISSION_DENIED"}}"#;
        assert!(!is_directory_scope_not_granted(
            403,
            "/v1/people:listDirectoryPeople",
            other
        ));
        assert!(!is_directory_scope_not_granted(
            401,
            "/v1/people:listDirectoryPeople",
            NOT_GRANTED
        ));
    }

    /// The answer that costs nothing and used to shout every half hour.
    #[test]
    fn the_directory_precondition_is_recognised() {
        let body = r#"{"error":{"code":400,"message":"Must be a G Suite domain user.","status":"FAILED_PRECONDITION"}}"#;
        assert!(is_directory_precondition(400, body));
    }

    /// A request bug of ours must keep shouting: same status, different reason.
    #[test]
    fn a_real_bad_request_still_warns() {
        let body =
            r#"{"error":{"code":400,"message":"Invalid readMask","status":"INVALID_ARGUMENT"}}"#;
        assert!(!is_directory_precondition(400, body));
    }

    /// And nothing else is silenced by accident.
    #[test]
    fn another_status_is_never_silenced() {
        let body = r#"{"error":{"status":"FAILED_PRECONDITION"}}"#;
        assert!(!is_directory_precondition(403, body));
        assert!(!is_directory_precondition(500, body));
    }
}
