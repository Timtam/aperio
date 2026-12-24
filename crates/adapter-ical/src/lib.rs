//! Read-only iCal feed adapter (DESIGN.md §6.2 — Phase 6c).
//!
//! Subscribes to a static `.ics` URL served over HTTP(S). Typical
//! examples: public holiday calendars, school timetables, sports
//! schedules, geteilte iCloud-Public-Links. The adapter:
//!
//!   - GETs the feed on every `get_events` call,
//!   - keeps the last body in memory + the server's `ETag` /
//!     `Last-Modified` so a follow-up GET sends conditional headers
//!     and gets a cheap `304 Not Modified` when nothing changed,
//!   - presents the feed as one synthetic `Calendar` whose
//!     `read_only` flag is `true` so the frontend knows not to offer
//!     create/edit actions,
//!   - returns `Error::Unsupported` from every write operation
//!     (RFC 5545 iCal feeds are a one-way distribution channel; to
//!     edit events the user needs a CalDAV account or the local
//!     adapter),
//!   - reads a server that asks to slow down — a 429, or a 503 with
//!     `Retry-After` — as a busy provider with the wait it names
//!     (`DESIGN-write-operations.md` §9.4.5a, G6).
//!
//! Parsing reuses [`ical_mapping::mapping::parse_calendar_data`]
//! — the iCal feed body and a CalDAV REPORT's CALDATA blob are the
//! same syntax (VCALENDAR with VEVENTs), so a single parser covers
//! both.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use async_trait::async_trait;
use base64::Engine;
use cal_core::{
    Calendar, CalendarFeature, DateRange, Error, Event, FreeBusy, ItemRef, NewEvent, Result,
};
use ical_mapping::mapping;
use reqwest::header::{
    HeaderValue, ACCEPT, AUTHORIZATION, ETAG, IF_MODIFIED_SINCE, IF_NONE_MATCH, LAST_MODIFIED,
    RETRY_AFTER,
};
use reqwest::{Client, Response, StatusCode};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tracing::warn;
use url::Url;

pub mod error {
    use thiserror::Error;

    #[derive(Debug, Error)]
    pub enum IcalError {
        #[error("invalid configuration: {0}")]
        Config(String),
        #[error("invalid URL: {0}")]
        Url(String),
        #[error("authentication failed (HTTP {0})")]
        Auth(u16),
        #[error("network error: {0}")]
        Network(String),
        #[error("server returned HTTP {0}")]
        Server(u16),
        #[error("parse error: {0}")]
        Parse(String),
        /// The feed's server turned the GET away for throttling (G6,
        /// decision 270): a 429, or a 503 with `Retry-After`. A feed is only
        /// read, so nothing was done either way.
        #[error("the feed's server is busy ({})", .detail.word())]
        Busy {
            detail: cal_core::BusyDetail,
            /// The wait its `Retry-After` named (§9.4.5a): `None` where it
            /// named none Aperio can keep.
            retry_after: Option<std::time::Duration>,
        },
    }

    pub type IcalResult<T> = std::result::Result<T, IcalError>;

    impl From<reqwest::Error> for IcalError {
        fn from(err: reqwest::Error) -> Self {
            IcalError::Network(err.to_string())
        }
    }
}

pub use error::{IcalError, IcalResult};

pub mod import;

/// Account configuration persisted in `accounts.config_json`.
/// `feed_url` is the public `.ics` URL; the optional username covers
/// the rare case of a private feed behind Basic auth (the password
/// lives in the platform keychain via the secrets module).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IcalAccountConfig {
    pub feed_url: String,
    pub username: Option<String>,
}

/// Runtime bundle of the persisted config + the resolved secret.
#[derive(Debug, Clone)]
pub struct Credentials {
    pub config: IcalAccountConfig,
    pub password: Option<String>,
}

impl Credentials {
    pub fn new(config: IcalAccountConfig, password: Option<String>) -> Self {
        Self { config, password }
    }
}

/// One configured iCal feed account.
#[derive(Debug)]
pub struct IcalAdapter {
    credentials: Credentials,
    http: Client,
    /// Last successful fetch with its caching headers. Used to send
    /// conditional GETs on subsequent reads so unchanged feeds don't
    /// re-download the body — and, inside the `cache_ttl` window, to
    /// skip the network entirely.
    cache: Mutex<Option<CachedFeed>>,
    /// In-memory freshness window. Within this duration after the
    /// last successful fetch, `fetch_body` returns the cached body
    /// directly without even a conditional GET. Past the window we
    /// still re-validate with `If-None-Match`. Default 30 s — long
    /// enough to absorb a typical view-switch storm, short enough
    /// that a feed update is picked up within a coffee sip.
    cache_ttl: chrono::Duration,
    /// How many times the feed asked to wait. A body whose request left
    /// before the latest such answer is the feed's answer from before it
    /// asked: it is kept for a conditional GET, never served as fresh. The
    /// host's account gate takes a read's success for an answer of the feed
    /// (stage 1b-1b-3).
    busy_answers: AtomicU64,
}

#[derive(Debug, Clone)]
struct CachedFeed {
    etag: Option<String>,
    last_modified: Option<String>,
    body: String,
    fetched_at: chrono::DateTime<chrono::Utc>,
    /// Whether no busy answer came after this body's request left: only
    /// then may it be served without asking ([`IcalAdapter::busy_answers`]).
    fresh: bool,
}

impl IcalAdapter {
    /// Construct an adapter for a single account. The `connect_timeout`
    /// (default 10 s) and request timeout (30 s) match the CalDAV
    /// adapter so a typo'd URL doesn't hang the UI.
    pub fn new(credentials: Credentials) -> IcalResult<Self> {
        if credentials.config.feed_url.trim().is_empty() {
            return Err(IcalError::Config("feed_url must not be empty".into()));
        }
        // Validate URL eagerly so the user finds out at account
        // creation, not on the first failed fetch.
        Url::parse(&credentials.config.feed_url).map_err(|e| IcalError::Url(e.to_string()))?;

        let http = Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|e| IcalError::Network(e.to_string()))?;

        Ok(Self {
            credentials,
            http,
            cache: Mutex::new(None),
            cache_ttl: chrono::Duration::seconds(30),
            busy_answers: AtomicU64::new(0),
        })
    }

    /// Stable, deterministic calendar id derived from the feed URL.
    /// Same URL → same id across restarts. The 8-byte SHA-256 prefix
    /// is collision-resistant in practice and keeps the id short.
    pub fn calendar_id(&self) -> String {
        Self::id_for_url(&self.credentials.config.feed_url)
    }

    fn id_for_url(url: &str) -> String {
        let mut hasher = Sha256::new();
        hasher.update(url.as_bytes());
        let digest = hasher.finalize();
        format!("ical:{}", hex::encode(&digest[..8]))
    }

    /// Override the in-memory freshness window. The default 30 s is
    /// the right knob for production use; tests that need to
    /// exercise the network-revalidation path inject a zero TTL so
    /// every `fetch_body` call still hits the wire (with
    /// `If-None-Match`).
    #[doc(hidden)]
    pub fn with_cache_ttl(mut self, ttl: std::time::Duration) -> Self {
        self.cache_ttl =
            chrono::Duration::from_std(ttl).unwrap_or_else(|_| chrono::Duration::zero());
        self
    }

    /// Every event of the feed.
    ///
    /// A feed is read-only and offers no way to invite: attendees without an
    /// ORGANIZER here are somebody else's data, not a meeting the user sends
    /// as a file (DESIGN-invitation-file.md; review round 1, finding 6).
    async fn feed_events(&self) -> Result<Vec<Event>> {
        let body = self.fetch_body().await.map_err(to_core_error)?;
        let mut events = mapping::parse_calendar_data(&body, &self.calendar_id())
            .map_err(|e| Error::Protocol(format!("ical parse: {e}")))?;
        for ev in &mut events {
            ev.invites_by_file = false;
        }
        Ok(events)
    }

    /// Fetch the feed, honouring HTTP caching. Returns the iCal text
    /// (whether freshly fetched or read from the in-memory cache
    /// after a 304 Not Modified).
    async fn fetch_body(&self) -> IcalResult<String> {
        let url = Url::parse(&self.credentials.config.feed_url)
            .map_err(|e| IcalError::Url(e.to_string()))?;

        // Short-circuit when the cached body is still fresh. We
        // copy the body out of the mutex first (the borrow checker
        // would otherwise force us to hold the guard across the
        // `await`) and return without touching the network.
        {
            let guard = self.cache.lock().expect("cache poison");
            if let Some(c) = guard.as_ref().filter(|c| c.fresh) {
                let age = chrono::Utc::now().signed_duration_since(c.fetched_at);
                if age >= chrono::Duration::zero() && age < self.cache_ttl {
                    return Ok(c.body.clone());
                }
            }
        }
        let busy_before = self.busy_answers.load(Ordering::SeqCst);

        let (cached_etag, cached_lastmod, cached_body) = {
            let guard = self.cache.lock().expect("cache poison");
            match guard.as_ref() {
                Some(c) => (
                    c.etag.clone(),
                    c.last_modified.clone(),
                    Some(c.body.clone()),
                ),
                None => (None, None, None),
            }
        };

        let mut req = self.http.get(url.clone()).header(
            ACCEPT,
            HeaderValue::from_static("text/calendar, application/calendar+xml, */*;q=0.1"),
        );
        if let Some(etag) = cached_etag.as_deref() {
            if let Ok(v) = HeaderValue::from_str(etag) {
                req = req.header(IF_NONE_MATCH, v);
            }
        }
        if let Some(lm) = cached_lastmod.as_deref() {
            if let Ok(v) = HeaderValue::from_str(lm) {
                req = req.header(IF_MODIFIED_SINCE, v);
            }
        }
        if let (Some(user), Some(pass)) = (
            self.credentials.config.username.as_ref(),
            self.credentials.password.as_ref(),
        ) {
            let token = base64::engine::general_purpose::STANDARD.encode(format!("{user}:{pass}"));
            if let Ok(v) = HeaderValue::from_str(&format!("Basic {token}")) {
                req = req.header(AUTHORIZATION, v);
            }
        }

        let response = req.send().await?;
        let status = response.status();

        if status == StatusCode::NOT_MODIFIED {
            // Server confirmed the cache is fresh — return the
            // previous body without re-downloading.
            if let Some(body) = cached_body {
                return Ok(body);
            }
            // If we somehow got a 304 without ever having cached a
            // body, treat it as a server bug — fall through.
            return Err(IcalError::Server(status.as_u16()));
        }
        if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
            return Err(IcalError::Auth(status.as_u16()));
        }
        if let Some(busy) = busy_answer(&response) {
            self.asked_to_wait();
            return Err(busy);
        }
        if !status.is_success() {
            return Err(IcalError::Server(status.as_u16()));
        }

        let etag = response
            .headers()
            .get(ETAG)
            .and_then(|h| h.to_str().ok())
            .map(|s| s.to_string());
        let last_modified = response
            .headers()
            .get(LAST_MODIFIED)
            .and_then(|h| h.to_str().ok())
            .map(|s| s.to_string());
        let body = response.text().await?;

        // The count is read under the lock that `asked_to_wait` takes after
        // counting: a busy answer either counts before this read, and the
        // body is kept stale, or marks it stale once it is stored.
        let mut kept = self.cache.lock().expect("cache poison");
        let fresh = self.busy_answers.load(Ordering::SeqCst) == busy_before;
        *kept = Some(CachedFeed {
            etag,
            last_modified,
            body: body.clone(),
            fetched_at: chrono::Utc::now(),
            fresh,
        });
        drop(kept);

        Ok(body)
    }

    /// The feed asked to wait: no body kept so far is served as fresh.
    fn asked_to_wait(&self) {
        self.busy_answers.fetch_add(1, Ordering::SeqCst);
        if let Some(c) = self.cache.lock().expect("cache poison").as_mut() {
            c.fresh = false;
        }
    }

    /// Derive a display name. Most producers (Apple, Google, others)
    /// emit `X-WR-CALNAME:Foo` near the top of the file. The icalendar
    /// crate's typed API doesn't surface X-WR-* properties, so we
    /// scan the lines ourselves and stop at the first match.
    ///
    /// Fallback chain when X-WR-CALNAME is missing:
    ///   1. last path segment of the URL, sans `.ics` extension
    ///      — `/.../schulferien-sachsen-anhalt.ics` becomes
    ///      `schulferien-sachsen-anhalt`. Beats the bare hostname
    ///      because two feeds from the same provider would otherwise
    ///      share a name in the sidebar.
    ///   2. URL host (`feiertage-deutschland.de`).
    ///   3. The literal "iCal feed" if URL parsing fails entirely.
    fn derive_calendar_name(&self, body: &str) -> String {
        for raw in body.lines() {
            let line = raw.trim();
            if let Some(rest) = line
                .strip_prefix("X-WR-CALNAME:")
                .or_else(|| line.strip_prefix("X-WR-CALNAME;"))
            {
                let value = rest
                    .split_once(':')
                    .map(|(_params, v)| v)
                    .unwrap_or(rest)
                    .trim();
                if !value.is_empty() {
                    return value.to_string();
                }
            }
        }
        let parsed = Url::parse(&self.credentials.config.feed_url).ok();
        // Try the path's filename first — `.ics` files almost always
        // have a meaningful slug here.
        if let Some(url) = parsed.as_ref() {
            if let Some(last) = url
                .path_segments()
                .and_then(|segments| segments.rev().find(|s| !s.is_empty()))
            {
                let trimmed = last
                    .strip_suffix(".ics")
                    .or_else(|| last.strip_suffix(".ICS"))
                    .or_else(|| last.strip_suffix(".ical"))
                    .unwrap_or(last);
                if !trimmed.is_empty() {
                    return trimmed.to_string();
                }
            }
        }
        parsed
            .and_then(|u| u.host_str().map(|s| s.to_string()))
            .unwrap_or_else(|| "iCal feed".to_string())
    }
}

#[async_trait]
impl CalendarFeature for IcalAdapter {
    async fn list_calendars(&self) -> Result<Vec<Calendar>> {
        let body = self.fetch_body().await.map_err(to_core_error)?;
        let name = self.derive_calendar_name(&body);
        Ok(vec![Calendar {
            color_label: None,
            id: self.calendar_id(),
            name,
            color: None,
            read_only: true,
            default_sound: None,
            supports_scheduling: false,
            // Read-only subscription feed; nothing to write a color back to.
            supports_event_color: false,
            always_notifies_attendees: false,
            invitations_reply_only: false,
            stores_occurrence_exceptions: false,
            notifier_name: None,
            invites_by_file: false,
            invitation_import: Default::default(),
            keeps_uid: false,
            // Read-only: what a feed names is read, nothing written (T8 defaults).
            time_zones: cal_core::CalendarZones::Every,
            end_zone: true,
            occurrence_zone: false,
            clears_zone: true,
        }])
    }

    async fn get_events(&self, calendar_id: &str, range: DateRange) -> Result<Vec<Event>> {
        if calendar_id != self.calendar_id() {
            // Routed to the wrong adapter. The registry shouldn't do
            // this, but be defensive — return an empty list rather
            // than a misleading error so the aggregating command
            // sees "no events from this account" and moves on.
            warn!(
                expected = %self.calendar_id(),
                got = %calendar_id,
                "get_events on iCal adapter with unknown calendar_id"
            );
            return Ok(Vec::new());
        }
        let mut events = self.feed_events().await?;
        // Local range filter. iCal feeds aren't queryable, so the
        // server hands us the whole calendar — we trim here. Recurring
        // events stay regardless of range because the frontend expands
        // them in the user's local timezone via rrule.js and applies
        // the visible-range clip after expansion.
        let DateRange { start, end } = range;
        events.retain(|ev| ev.recurrence.is_some() || (ev.end > start && ev.start < end));
        Ok(events)
    }

    /// A copy of a feed's series is written from these rows, which a calendar
    /// cache only holds as far as it was read.
    async fn get_series_rows(&self, master: &Event) -> Result<Vec<Event>> {
        let series = cal_core::series_master_id(&master.id);
        let mut events = self.feed_events().await?;
        events.retain(|ev| cal_core::series_master_id(&ev.id) == series);
        Ok(events)
    }

    async fn create_event(&self, _calendar_id: &str, _event: NewEvent) -> Result<Event> {
        Err(Error::Unsupported(
            "iCal feed accounts are read-only".into(),
        ))
    }

    async fn update_event(&self, _event: Event) -> Result<Event> {
        Err(Error::Unsupported(
            "iCal feed accounts are read-only".into(),
        ))
    }

    async fn delete_event(&self, _event: &ItemRef, _send_cancellations: bool) -> Result<()> {
        Err(Error::Unsupported(
            "iCal feed accounts are read-only".into(),
        ))
    }

    async fn get_free_busy(&self, _emails: &[&str], _range: DateRange) -> Result<Vec<FreeBusy>> {
        // iCal feeds don't carry per-attendee availability — they're
        // single-author distribution. Return empty rather than
        // Unsupported so the aggregating free/busy command can still
        // merge results across accounts.
        Ok(Vec::new())
    }

    async fn add_event_exdate(
        &self,
        _series: &ItemRef,
        _occurrence: chrono::DateTime<chrono::Utc>,
        _send_cancellations: bool,
    ) -> Result<()> {
        Err(Error::Unsupported(
            "iCal feed accounts are read-only".into(),
        ))
    }
}

/// A feed server's answer that asks to slow down (G6, decision 270): a 429,
/// or a 503 with `Retry-After` (any value), with the wait its `Retry-After`
/// names, measured against the device clock (`cal_core::retry_after`). A feed
/// is only read, so either answer did nothing. Logs one line at `info` with
/// the header as sent: the sentences never say how long (decision 278), the
/// log does.
fn busy_answer(response: &Response) -> Option<IcalError> {
    let status = response.status();
    let detail = if status == StatusCode::TOO_MANY_REQUESTS {
        cal_core::BusyDetail::TooManyRequests
    } else if status == StatusCode::SERVICE_UNAVAILABLE
        && response.headers().contains_key(RETRY_AFTER)
    {
        cal_core::BusyDetail::Unavailable
    } else {
        return None;
    };
    let retry_after = response
        .headers()
        .get(RETRY_AFTER)
        .and_then(|v| v.to_str().ok());
    tracing::info!(
        status = status.as_u16(),
        retry_after,
        "the iCal feed's server asks to slow down"
    );
    Some(IcalError::Busy {
        detail,
        retry_after: retry_after.and_then(|v| cal_core::retry_after(v, chrono::Utc::now())),
    })
}

fn to_core_error(err: IcalError) -> Error {
    use IcalError::*;
    match err {
        // Throttling: nothing was done, try later (G6, decision 270), with
        // the wait the server named (§9.4.5a).
        Busy {
            detail,
            retry_after,
        } => Error::provider_busy_waiting(detail, cal_core::BusyReach::Account, retry_after),
        Auth(_) => Error::Authentication(err.to_string()),
        Url(_) | Config(_) => Error::InvalidInput(err.to_string()),
        Parse(_) => Error::Protocol(err.to_string()),
        Server(_) | Network(_) => Error::Network(err.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn cfg(url: &str) -> Credentials {
        Credentials::new(
            IcalAccountConfig {
                feed_url: url.to_string(),
                username: None,
            },
            None,
        )
    }

    #[test]
    fn calendar_id_is_stable_for_the_same_url() {
        let a = IcalAdapter::new(cfg("https://example.com/cal.ics")).unwrap();
        let b = IcalAdapter::new(cfg("https://example.com/cal.ics")).unwrap();
        assert_eq!(a.calendar_id(), b.calendar_id());
        assert!(a.calendar_id().starts_with("ical:"));
    }

    #[test]
    fn calendar_id_differs_per_url() {
        let a = IcalAdapter::new(cfg("https://example.com/one.ics")).unwrap();
        let b = IcalAdapter::new(cfg("https://example.com/two.ics")).unwrap();
        assert_ne!(a.calendar_id(), b.calendar_id());
    }

    #[test]
    fn rejects_empty_url() {
        let err = IcalAdapter::new(cfg("")).unwrap_err();
        assert!(matches!(err, IcalError::Config(_)));
    }

    #[test]
    fn rejects_unparseable_url() {
        let err = IcalAdapter::new(cfg("not a url")).unwrap_err();
        assert!(matches!(err, IcalError::Url(_)));
    }

    #[test]
    fn derive_calendar_name_reads_x_wr_calname() {
        let adapter = IcalAdapter::new(cfg("https://example.com/cal.ics")).unwrap();
        let body =
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nX-WR-CALNAME:My Schedule\r\nEND:VCALENDAR\r\n";
        assert_eq!(adapter.derive_calendar_name(body), "My Schedule");
    }

    #[test]
    fn derive_calendar_name_falls_back_to_path_slug() {
        // `schulferien-sachsen-anhalt.ics` doesn't carry an
        // X-WR-CALNAME but the path-segment fallback yields a
        // meaningful name; two distinct feeds from the same host
        // therefore land on distinct sidebar entries.
        let adapter = IcalAdapter::new(cfg(
            "https://www.feiertage-deutschland.de/kalender-download/ics/schulferien-sachsen-anhalt.ics",
        ))
        .unwrap();
        let body = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nEND:VCALENDAR\r\n";
        assert_eq!(
            adapter.derive_calendar_name(body),
            "schulferien-sachsen-anhalt"
        );
    }

    #[test]
    fn derive_calendar_name_falls_back_to_host_when_path_is_empty() {
        // URL ends with a slash — no usable filename. The hostname
        // is the next-best identifier.
        let adapter = IcalAdapter::new(cfg("https://example.com/")).unwrap();
        let body = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nEND:VCALENDAR\r\n";
        assert_eq!(adapter.derive_calendar_name(body), "example.com");
    }

    #[test]
    fn derive_calendar_name_strips_ics_extension_case_insensitively() {
        let adapter = IcalAdapter::new(cfg("https://example.com/Holidays.ICS")).unwrap();
        let body = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nEND:VCALENDAR\r\n";
        assert_eq!(adapter.derive_calendar_name(body), "Holidays");
    }

    #[tokio::test]
    async fn fetch_body_uses_cache_on_304() {
        let mut server = mockito::Server::new_async().await;
        let body = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nX-WR-CALNAME:Test\r\nEND:VCALENDAR\r\n";

        let m1 = server
            .mock("GET", "/cal.ics")
            .with_status(200)
            .with_header("etag", "\"v1\"")
            .with_header("content-type", "text/calendar")
            .with_body(body)
            .expect(1)
            .create_async()
            .await;

        let m2 = server
            .mock("GET", "/cal.ics")
            .match_header("if-none-match", "\"v1\"")
            .with_status(304)
            .expect(1)
            .create_async()
            .await;

        // TTL=0 forces every fetch_body to hit the wire — otherwise
        // the second call would short-circuit on the in-memory body
        // and the 304 path under test would never run.
        let adapter = IcalAdapter::new(cfg(&format!("{}/cal.ics", server.url())))
            .unwrap()
            .with_cache_ttl(std::time::Duration::ZERO);

        // First call: 200 with body.
        let first = adapter.fetch_body().await.unwrap();
        assert!(first.contains("X-WR-CALNAME"));

        // Second call: server returns 304, adapter serves cached body.
        let second = adapter.fetch_body().await.unwrap();
        assert_eq!(first, second);

        m1.assert_async().await;
        m2.assert_async().await;
    }

    #[tokio::test]
    async fn a_body_sent_before_a_busy_answer_is_asked_for_again() {
        // Two reads overlap: one gets the body while the other's busy
        // answer arrives. The body is the feed's answer from before it
        // asked to wait, so the next read asks again instead of serving it.
        let mut server = mockito::Server::new_async().await;
        let body = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nEND:VCALENDAR\r\n";
        let ok = server
            .mock("GET", "/cal.ics")
            .with_status(200)
            .with_body_from_request(move |_| {
                std::thread::sleep(std::time::Duration::from_millis(300));
                body.into()
            })
            .expect(2)
            .create_async()
            .await;
        let adapter = std::sync::Arc::new(
            IcalAdapter::new(cfg(&format!("{}/cal.ics", server.url()))).unwrap(),
        );
        let reading = {
            let adapter = adapter.clone();
            tokio::spawn(async move { adapter.fetch_body().await })
        };
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        adapter.asked_to_wait();
        reading.await.unwrap().unwrap();
        adapter.fetch_body().await.unwrap();
        ok.assert_async().await;
        // That answer came after the feed asked to wait: it is fresh.
        adapter.fetch_body().await.unwrap();
        ok.assert_async().await;
    }

    #[tokio::test]
    async fn a_busy_answer_makes_the_kept_body_stale() {
        let mut server = mockito::Server::new_async().await;
        let body = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nEND:VCALENDAR\r\n";
        let ok = server
            .mock("GET", "/cal.ics")
            .with_status(200)
            .with_body(body)
            .expect(2)
            .create_async()
            .await;
        let adapter = IcalAdapter::new(cfg(&format!("{}/cal.ics", server.url()))).unwrap();
        adapter.fetch_body().await.unwrap();
        // Another read met a busy feed meanwhile.
        adapter.asked_to_wait();
        adapter.fetch_body().await.unwrap();
        ok.assert_async().await;
    }

    #[tokio::test]
    async fn list_calendars_synthesises_one_read_only_row() {
        let mut server = mockito::Server::new_async().await;
        server
            .mock("GET", "/cal.ics")
            .with_status(200)
            .with_body(
                "BEGIN:VCALENDAR\r\n\
                 VERSION:2.0\r\n\
                 X-WR-CALNAME:Schulkalender\r\n\
                 END:VCALENDAR\r\n",
            )
            .create_async()
            .await;

        let adapter = IcalAdapter::new(cfg(&format!("{}/cal.ics", server.url()))).unwrap();
        let cals = adapter.list_calendars().await.unwrap();
        assert_eq!(cals.len(), 1);
        assert_eq!(cals[0].name, "Schulkalender");
        assert!(cals[0].read_only);
        // A feed is only read: the defaults (T8).
        assert_eq!(cals[0].time_zones, cal_core::CalendarZones::Every);
        assert!(cals[0].end_zone);
        assert!(!cals[0].occurrence_zone);
    }

    /// A feed's attendees without an ORGANIZER are somebody else's data, not
    /// a meeting the user sends as a file (review round 1, finding 6).
    #[tokio::test]
    async fn a_feed_meeting_is_never_one_invited_by_file() {
        let mut server = mockito::Server::new_async().await;
        server
            .mock("GET", "/cal.ics")
            .with_status(200)
            .with_body(
                "BEGIN:VCALENDAR\r\n\
                 VERSION:2.0\r\n\
                 BEGIN:VEVENT\r\n\
                 UID:ev-1@example.com\r\n\
                 SUMMARY:Board\r\n\
                 DTSTART:20260520T100000Z\r\n\
                 DTEND:20260520T110000Z\r\n\
                 ATTENDEE:mailto:ana@example.org\r\n\
                 END:VEVENT\r\n\
                 END:VCALENDAR\r\n",
            )
            .create_async()
            .await;
        let adapter = IcalAdapter::new(cfg(&format!("{}/cal.ics", server.url()))).unwrap();
        let cal_id = adapter.calendar_id();
        let range = DateRange::new(
            chrono::Utc.with_ymd_and_hms(2026, 5, 1, 0, 0, 0).unwrap(),
            chrono::Utc.with_ymd_and_hms(2026, 6, 1, 0, 0, 0).unwrap(),
        );
        let events = adapter.get_events(&cal_id, range).await.unwrap();
        assert_eq!(events[0].attendees.len(), 1);
        assert!(!events[0].invites_by_file);
    }

    #[tokio::test]
    async fn get_events_parses_and_filters_to_range() {
        let mut server = mockito::Server::new_async().await;
        server
            .mock("GET", "/cal.ics")
            .with_status(200)
            .with_body(
                "BEGIN:VCALENDAR\r\n\
                 VERSION:2.0\r\n\
                 BEGIN:VEVENT\r\n\
                 UID:ev-1@example.com\r\n\
                 SUMMARY:In range\r\n\
                 DTSTART:20260520T100000Z\r\n\
                 DTEND:20260520T110000Z\r\n\
                 END:VEVENT\r\n\
                 BEGIN:VEVENT\r\n\
                 UID:ev-2@example.com\r\n\
                 SUMMARY:Out of range (past)\r\n\
                 DTSTART:20250101T100000Z\r\n\
                 DTEND:20250101T110000Z\r\n\
                 END:VEVENT\r\n\
                 END:VCALENDAR\r\n",
            )
            .create_async()
            .await;

        let adapter = IcalAdapter::new(cfg(&format!("{}/cal.ics", server.url()))).unwrap();
        let cal_id = adapter.calendar_id();
        let range = DateRange::new(
            chrono::Utc.with_ymd_and_hms(2026, 5, 1, 0, 0, 0).unwrap(),
            chrono::Utc.with_ymd_and_hms(2026, 6, 1, 0, 0, 0).unwrap(),
        );
        let events = adapter.get_events(&cal_id, range).await.unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].title, "In range");
    }

    /// A copy of a feed's series knows its changed occurrences, wherever they
    /// lie, and no other series' (the host reads them before it copies).
    #[tokio::test]
    async fn a_series_is_read_with_its_changed_occurrences_only() {
        let mut server = mockito::Server::new_async().await;
        let vevent = |lines: &str| format!("BEGIN:VEVENT\r\n{lines}END:VEVENT\r\n");
        let body = [
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\n".to_string(),
            vevent(
                "UID:one@example.com\r\nSUMMARY:Series\r\n\
                 DTSTART:20260520T100000Z\r\nDTEND:20260520T110000Z\r\n\
                 RRULE:FREQ=WEEKLY\r\n",
            ),
            vevent(
                "UID:one@example.com\r\nRECURRENCE-ID:20270106T100000Z\r\n\
                 SUMMARY:Changed\r\nATTENDEE:mailto:guest@example.com\r\n\
                 DTSTART:20270106T120000Z\r\nDTEND:20270106T130000Z\r\n",
            ),
            vevent(
                "UID:one@example.com.other\r\nSUMMARY:Another series\r\n\
                 DTSTART:20260520T100000Z\r\nDTEND:20260520T110000Z\r\n\
                 RRULE:FREQ=DAILY\r\n",
            ),
            "END:VCALENDAR\r\n".to_string(),
        ]
        .concat();
        server
            .mock("GET", "/cal.ics")
            .with_status(200)
            .with_body(body)
            .create_async()
            .await;
        let adapter = IcalAdapter::new(cfg(&format!("{}/cal.ics", server.url()))).unwrap();
        let day = |y, m, d| chrono::Utc.with_ymd_and_hms(y, m, d, 0, 0, 0).unwrap();
        let range = DateRange::new(day(2026, 5, 1), day(2026, 6, 1));
        let listed = adapter
            .get_events(&adapter.calendar_id(), range)
            .await
            .unwrap();
        let master = listed.iter().find(|e| e.title == "Series").unwrap();

        let rows = adapter.get_series_rows(master).await.unwrap();

        let titles: Vec<&str> = rows.iter().map(|e| e.title.as_str()).collect();
        assert_eq!(titles, ["Series", "Changed"]);
        assert!(rows.iter().all(|e| !e.invites_by_file));
    }

    #[tokio::test]
    async fn write_operations_return_unsupported() {
        let adapter = IcalAdapter::new(cfg("https://example.com/cal.ics")).unwrap();
        let err = adapter
            .delete_event(&ItemRef::new("feed", "anything"), false)
            .await
            .unwrap_err();
        assert!(matches!(err, Error::Unsupported(_)));
    }

    #[tokio::test]
    async fn http_401_maps_to_authentication_error() {
        let mut server = mockito::Server::new_async().await;
        server
            .mock("GET", "/cal.ics")
            .with_status(401)
            .create_async()
            .await;

        let adapter = IcalAdapter::new(cfg(&format!("{}/cal.ics", server.url()))).unwrap();
        let err = adapter.list_calendars().await.unwrap_err();
        assert!(matches!(err, Error::Authentication(_)));
    }

    /// A feed server that asks to slow down is a busy provider with the wait
    /// its `Retry-After` names (G6): a 429 with or without one, a 503 only
    /// with one, also where its value reads as no wait. A 503 without it and
    /// any other failure stay a network error, the wait word unread.
    #[tokio::test]
    async fn a_throttling_answer_is_a_busy_provider_with_its_wait() {
        use cal_core::BusyDetail::{TooManyRequests, Unavailable};
        for (status, retry_after, busy, wait) in [
            (429, Some("120"), Some(TooManyRequests), Some(120)),
            (429, None, Some(TooManyRequests), None),
            (503, Some("30"), Some(Unavailable), Some(30)),
            (503, Some("soon"), Some(Unavailable), None),
            (503, None, None, None),
            (500, Some("30"), None, None),
        ] {
            let mut server = mockito::Server::new_async().await;
            let mut mock = server.mock("GET", "/cal.ics").with_status(status);
            if let Some(value) = retry_after {
                mock = mock.with_header("retry-after", value);
            }
            let _mock = mock.create_async().await;
            let adapter = IcalAdapter::new(cfg(&format!("{}/cal.ics", server.url()))).unwrap();
            let range = DateRange {
                start: chrono::Utc.with_ymd_and_hms(2026, 12, 1, 0, 0, 0).unwrap(),
                end: chrono::Utc.with_ymd_and_hms(2027, 1, 1, 0, 0, 0).unwrap(),
            };
            let calendar_id = adapter.calendar_id();
            for err in [
                adapter.list_calendars().await.unwrap_err(),
                adapter.get_events(&calendar_id, range).await.unwrap_err(),
            ] {
                let case = format!("{status} {retry_after:?}: {err:?}");
                match busy {
                    Some(detail) => {
                        let expected = Error::provider_busy_waiting(
                            detail,
                            cal_core::BusyReach::Account,
                            wait.map(std::time::Duration::from_secs),
                        );
                        assert_eq!(err.to_string(), expected.to_string(), "{case}");
                        assert!(err.is_provider_busy(), "{case}");
                        assert_eq!(err.busy(), expected.busy(), "{case}");
                    }
                    None => {
                        assert!(matches!(err, Error::Network(_)), "{case}");
                        assert!(!err.is_provider_busy(), "{case}");
                    }
                }
                assert_eq!(
                    err.provider_wait(),
                    wait.map(std::time::Duration::from_secs),
                    "{case}"
                );
            }
            // Each busy answer leaves every body sent before it stale.
            assert_eq!(
                adapter.busy_answers.load(Ordering::SeqCst),
                if busy.is_some() { 2 } else { 0 },
                "{status} {retry_after:?}"
            );
        }
    }

    #[tokio::test]
    async fn cache_ttl_skips_the_network_within_the_window() {
        let mut server = mockito::Server::new_async().await;
        let body = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nEND:VCALENDAR\r\n";

        // Mockito expectation: exactly ONE request reaches the
        // server. A second `fetch_body` inside the TTL window should
        // serve directly from the in-memory cache.
        let m = server
            .mock("GET", "/cal.ics")
            .with_status(200)
            .with_body(body)
            .expect(1)
            .create_async()
            .await;

        // Default TTL (30 s) is well past any test runtime; the
        // second call must hit the cache regardless.
        let adapter = IcalAdapter::new(cfg(&format!("{}/cal.ics", server.url()))).unwrap();
        let first = adapter.fetch_body().await.unwrap();
        let second = adapter.fetch_body().await.unwrap();
        assert_eq!(first, second);
        m.assert_async().await;
    }
}
