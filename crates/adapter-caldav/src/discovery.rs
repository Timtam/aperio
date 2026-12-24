//! CalDAV server discovery (RFC 6764).
//!
//! Given a base URL the user typed, find the URL of the user's
//! calendar-home collection in three hops:
//!
//! 1. **Well-known**. Try `<base>/.well-known/caldav`. Most servers
//!    answer with a redirect (3xx, `Location:`) to the actual DAV
//!    root. Some answer with a 200 directly. If well-known is not
//!    served (404), we keep using the base URL.
//! 2. **Current user principal**. PROPFIND the DAV root with depth 0
//!    + `<current-user-principal>`. The server returns the URL that
//!    identifies the authenticated user.
//! 3. **Calendar home set**. PROPFIND the principal URL with depth 0
//!    + `<calendar-home-set>` from the CalDAV namespace. The
//!    returned URL points at the collection that contains the
//!    user's calendars.
//!
//! The final URL is what the next phase (calendar listing) uses as
//! its PROPFIND target. We keep the absolute URL on this side so
//! relative `<href>` values from the server are joined against the
//! right base.

use reqwest::header::{HeaderName, HeaderValue, CONTENT_TYPE};
use reqwest::{Client, Method, Response, StatusCode};
use tracing::debug;
use url::Url;

use crate::auth::auth_header;
use crate::config::Credentials;
use crate::error::{CaldavError, CaldavResult};
use crate::http::SendRetrying;
use crate::xml::{extract_first_nested_href, extract_nested_hrefs, NestedHref};

const PROPFIND: &str = "PROPFIND";

const PRINCIPAL_BODY: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:">
  <d:prop>
    <d:current-user-principal/>
  </d:prop>
</d:propfind>"#;

const HOME_SET_BODY: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:prop>
    <c:calendar-home-set/>
  </d:prop>
</d:propfind>"#;

/// Same PROPFIND shape as above, but for CardDAV's
/// `addressbook-home-set`. Asked separately rather than packed into
/// the single PROPFIND so servers without CardDAV support (a
/// plain calendar host) don't reject the whole request — most
/// servers respond with a 404 for unknown properties on the same
/// principal, but a separate request lets us read the addressbook
/// status independently and treat it as "no addressbooks
/// available" rather than "discovery failed".
const ADDRESSBOOK_HOME_SET_BODY: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:" xmlns:cr="urn:ietf:params:xml:ns:carddav">
  <d:prop>
    <cr:addressbook-home-set/>
  </d:prop>
</d:propfind>"#;

/// RFC 6638 scheduling probe: the principal's `schedule-outbox-URL` (its
/// presence means the server auto-schedules) plus `calendar-user-address-set`
/// (the user's `mailto:` for `ORGANIZER`).
const SCHEDULING_BODY: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:prop>
    <c:calendar-user-address-set/>
    <c:schedule-outbox-URL/>
  </d:prop>
</d:propfind>"#;

/// Result of a full discovery pass.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Discovery {
    /// The base URL we settled on after well-known. All other URLs
    /// are absolute and joined against this.
    pub dav_root: Url,
    /// Absolute URL of the authenticated user's principal resource.
    pub principal_url: Url,
    /// CalDAV `calendar-home-set` — the collection that contains the
    /// user's calendars. Optional: a CardDAV-only server (e.g. Synology
    /// Contacts) advertises no calendar home. Absent ⇒ the adapter
    /// returns empty calendar/task listings rather than failing.
    pub calendar_home_url: Option<Url>,
    /// CardDAV `addressbook-home-set`. Optional: a server may
    /// advertise CalDAV only (Apple Calendar server in
    /// calendar-only mode, some Radicale set-ups). Absent ⇒ the
    /// adapter returns empty contact listings. Discovery fails only
    /// when BOTH homes are absent (see `run`).
    pub addressbook_home_url: Option<Url>,
    /// The probe for `calendar_home_url` got no answer about it: `None` there
    /// is then unknown, not absent, and the adapter asks again before it
    /// relies on it ([`probe_calendar_home`]). Taken for absent, a delete
    /// said the event was gone.
    pub calendar_home_probe_failed: bool,
    /// The same for `addressbook_home_url` ([`probe_addressbook_home`]).
    pub addressbook_home_probe_failed: bool,
    /// True when the server advertises RFC 6638 calendar auto-scheduling
    /// (it exposes a `schedule-outbox-URL` on the principal) AND we found a
    /// usable `mailto:` organizer address. When false the adapter never
    /// writes `ORGANIZER`/`ATTENDEE`, so the server never emails attendees.
    pub supports_scheduling: bool,
    /// The user's `mailto:` calendar-user-address (from
    /// `calendar-user-address-set`), used as `ORGANIZER` when writing a
    /// scheduled event. `None` when the server advertised none.
    pub calendar_user_address: Option<String>,
    /// Every `mailto:` in `calendar-user-address-set`, the one the server
    /// marks preferred first, then in the server's order; the first is
    /// `calendar_user_address`.
    pub calendar_user_addresses: Vec<String>,
    /// Every href of `calendar-user-address-set`: the `mailto:`s, principal
    /// paths and `urn:`s. RFC 6638 makes each of them the account's own, and
    /// a server writes whichever it likes into ORGANIZER; iCloud writes a
    /// principal path (live measurement M1). See [`crate::identity`].
    pub calendar_user_hrefs: Vec<String>,
    /// The scheduling probe failed for a reason that may pass: a network
    /// error or a server error. Then the addresses above are unknown, not
    /// absent, and the adapter asks again before it relies on them.
    pub scheduling_probe_failed: bool,
    /// Absolute URL of the principal's `schedule-outbox-URL` (RFC 6638).
    /// We POST an iTIP `VFREEBUSY` request here to query attendees'
    /// availability. `None` when the server doesn't advertise an outbox
    /// (free-busy then degrades to "unknown").
    pub schedule_outbox_url: Option<Url>,
}

pub async fn run(client: &Client, credentials: &Credentials) -> CaldavResult<Discovery> {
    let base = parse_base_url(&credentials.config.server_url)?;
    let dav_root = resolve_well_known(client, &base, credentials).await?;
    let principal_url = find_principal(client, &dav_root, credentials).await?;
    // Both homes are best-effort: a server may surface only CalDAV
    // (calendars/tasks) or only CardDAV (contacts — e.g. Synology
    // Contacts advertises an addressbook-home-set but no
    // calendar-home-set). The trait methods then return empty listings for
    // the other side. We only tear discovery down when NEITHER home is
    // present (below), which is the real "wrong URL / not a DAV server"
    // signal. A probe without an answer is marked and asked again when its
    // side is needed. A busy server ends discovery (decision 270).
    let calendar_home = probe_calendar_home(client, &principal_url, credentials).await;
    let addressbook_home = probe_addressbook_home(client, &principal_url, credentials).await;
    if let Some(busy) = [&calendar_home, &addressbook_home]
        .into_iter()
        .filter_map(|home| home.as_ref().err())
        .find(|err| err.busy().is_some())
    {
        return Err(busy.clone());
    }
    let calendar_home_probe_failed = calendar_home.is_err();
    let addressbook_home_probe_failed = addressbook_home.is_err();
    let (calendar_home_url, addressbook_home_url) = match (calendar_home, addressbook_home) {
        (Ok(None), Ok(None)) => {
            return Err(CaldavError::Discovery(
                "server advertised neither a calendar-home-set nor an addressbook-home-set".into(),
            ))
        }
        // No side was found, and one of them was not told: that is why.
        (Err(err), Err(_) | Ok(None)) | (Ok(None), Err(err)) => return Err(err),
        (calendars, contacts) => (calendars.ok().flatten(), contacts.ok().flatten()),
    };
    // RFC 6638 scheduling support + organizer address. Best-effort: a
    // server without the properties (or an odd response) just means "no
    // scheduling", which hides the notify toggle rather than failing.
    let mut discovery = Discovery {
        dav_root,
        principal_url,
        calendar_home_url,
        addressbook_home_url,
        calendar_home_probe_failed,
        addressbook_home_probe_failed,
        supports_scheduling: false,
        calendar_user_address: None,
        calendar_user_addresses: Vec::new(),
        calendar_user_hrefs: Vec::new(),
        scheduling_probe_failed: false,
        schedule_outbox_url: None,
    };
    let scheduling = probe_scheduling(client, &discovery.principal_url, credentials).await;
    discovery.apply_scheduling(scheduling);
    Ok(discovery)
}

impl Discovery {
    /// Take over what a scheduling probe found.
    pub fn apply_scheduling(&mut self, scheduling: Scheduling) {
        self.supports_scheduling = scheduling.supports_scheduling;
        self.calendar_user_address = scheduling.calendar_user_addresses.first().cloned();
        self.calendar_user_addresses = scheduling.calendar_user_addresses;
        self.calendar_user_hrefs = scheduling.calendar_user_hrefs;
        self.schedule_outbox_url = scheduling.schedule_outbox_url;
        self.scheduling_probe_failed = scheduling.failed;
    }
}

/// What the RFC 6638 probe on the principal found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Scheduling {
    /// The server auto-schedules (it has a `schedule-outbox-URL`) and names
    /// a `mailto:` to write as `ORGANIZER`.
    pub supports_scheduling: bool,
    /// Every `mailto:` in `calendar-user-address-set`, the preferred one
    /// first, each once.
    pub calendar_user_addresses: Vec<String>,
    /// Every href of `calendar-user-address-set`, in the server's order.
    pub calendar_user_hrefs: Vec<String>,
    pub schedule_outbox_url: Option<Url>,
    /// A network error, a server error (5xx) or a busy server stopped the
    /// probe, so it says nothing about the server. Any other 4xx or an answer
    /// without the properties is the server's answer: no scheduling, no
    /// addresses.
    pub failed: bool,
    /// The probe met a busy server (decision 270), how, and the wait it
    /// named: asked again, it says so rather than that the addresses could
    /// not be read.
    pub busy: Option<(cal_core::BusyDetail, Option<std::time::Duration>)>,
}

/// Best-effort RFC 6638 probe on the principal. Never errors: any failure,
/// or a server that doesn't expose the properties, degrades to "no
/// scheduling" so the rest of discovery still succeeds and the UI simply
/// hides the "notify attendees" toggle for this account. A failure that may
/// pass is marked (`Scheduling::failed`) so the adapter can ask again.
pub async fn probe_scheduling(
    client: &Client,
    principal_url: &Url,
    credentials: &Credentials,
) -> Scheduling {
    let body = match propfind(client, principal_url, SCHEDULING_BODY, credentials, 0).await {
        Ok(resp) => match expect_207(resp).await {
            Ok(b) => b,
            Err(err) => {
                // A 429 is no answer about the server: never cached as "does
                // not schedule" (decision 270).
                let busy = err.busy();
                let failed = busy.is_some()
                    || !matches!(err, CaldavError::Http { status, .. } if status < 500);
                debug!(?err, failed, "scheduling probe answered with an error");
                return Scheduling {
                    failed,
                    busy,
                    ..Scheduling::default()
                };
            }
        },
        Err(err) => {
            debug!(?err, "scheduling probe failed");
            return Scheduling {
                failed: true,
                ..Scheduling::default()
            };
        }
    };
    // Resolve the outbox href against the principal so it's absolute and
    // ready to POST to.
    let outbox_url = extract_first_nested_href(&body, b"schedule-outbox-URL")
        .ok()
        .flatten()
        .and_then(|href| principal_url.join(&href).ok());
    let hrefs = extract_nested_hrefs(&body, b"calendar-user-address-set").unwrap_or_default();
    let addresses = mailtos(&hrefs);
    // Need BOTH server auto-scheduling AND a usable organizer address —
    // without the latter we can't write a valid ORGANIZER.
    Scheduling {
        supports_scheduling: outbox_url.is_some() && !addresses.is_empty(),
        calendar_user_addresses: addresses,
        calendar_user_hrefs: hrefs.into_iter().map(|h| h.href).collect(),
        schedule_outbox_url: outbox_url,
        failed: false,
        busy: None,
    }
}

/// The `mailto:` hrefs among `hrefs` (the scheme in any case), the one marked
/// preferred first, each address once. `ORGANIZER`/`ATTENDEE` need the
/// `mailto:` form.
fn mailtos(hrefs: &[NestedHref]) -> Vec<String> {
    let mut ordered: Vec<&NestedHref> = hrefs.iter().filter(|h| h.preferred).collect();
    ordered.extend(hrefs.iter().filter(|h| !h.preferred));
    let mut found: Vec<String> = Vec::new();
    for href in ordered {
        let addr = href.href.trim();
        let is_mailto = addr
            .get(..7)
            .is_some_and(|scheme| scheme.eq_ignore_ascii_case("mailto:"));
        if is_mailto
            && addr.len() > "mailto:".len()
            && !found
                .iter()
                .any(|seen| cal_core::attendee::same_address(seen, addr))
        {
            found.push(addr.to_string());
        }
    }
    found
}

fn parse_base_url(raw: &str) -> CaldavResult<Url> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(CaldavError::Config("server URL is empty".into()));
    }
    // Accept "example.com" without scheme — default to https://, the
    // only scheme any real CalDAV server publishes on. We never
    // silently fall back to plain HTTP.
    if !trimmed.contains("://") {
        return Ok(Url::parse(&format!("https://{trimmed}"))?);
    }
    let url = Url::parse(trimmed)?;
    if url.scheme() != "http" && url.scheme() != "https" {
        return Err(CaldavError::Config(format!(
            "unsupported URL scheme: {}",
            url.scheme()
        )));
    }
    Ok(url)
}

async fn resolve_well_known(
    client: &Client,
    base: &Url,
    credentials: &Credentials,
) -> CaldavResult<Url> {
    // RFC 6764 places the well-known URIs at the HOST ROOT regardless of
    // the path the user pasted. Try CalDAV first, then CardDAV: a
    // contacts-only server (e.g. Synology Contacts) only answers the
    // `carddav` one. This is purely additive — for servers that already
    // resolved via `caldav` (redirect or 200) nothing changes; only the
    // previous "caldav 404 → base URL" path now gets a `carddav` probe
    // before falling back to the pasted URL.
    for path in ["/.well-known/caldav", "/.well-known/carddav"] {
        if let Some(resolved) = probe_well_known(client, base, path, credentials).await? {
            return Ok(resolved);
        }
    }
    Ok(base.clone())
}

/// Probe one well-known path on the host root. Returns:
///   - `Some(url)` on a usable redirect (Location resolved) or a 200,
///   - `None` on 404 / unusable redirect / transient error, so the
///     caller tries the next candidate or falls back to the base URL.
async fn probe_well_known(
    client: &Client,
    base: &Url,
    path: &str,
    credentials: &Credentials,
) -> CaldavResult<Option<Url>> {
    let mut wk = base.clone();
    wk.set_path(path);
    wk.set_query(None);
    wk.set_fragment(None);

    let response = match client
        .request(Method::GET, wk.clone())
        .headers(auth_header(credentials)?)
        .send_retrying()
        .await
    {
        Ok(r) => r,
        Err(_) => {
            debug!(path, "well-known request errored");
            return Ok(None);
        }
    };

    let status = response.status();
    if status.is_redirection() {
        if let Some(loc) = response.headers().get(reqwest::header::LOCATION) {
            if let Ok(s) = loc.to_str() {
                if let Ok(joined) = wk.join(s) {
                    return Ok(Some(joined));
                }
            }
        }
        debug!(
            path,
            "well-known redirected but Location header was unusable"
        );
        return Ok(None);
    }
    if status.is_success() {
        // 200 on well-known: the server serves DAV from there.
        return Ok(Some(wk));
    }
    if status == StatusCode::NOT_FOUND {
        // Common case — many servers don't bother. Try the next probe.
        return Ok(None);
    }
    // A busy server says so (decision 270) — a 429, or a 503 with
    // Retry-After, as `read_failure` reads every read: treated as soft, the
    // base-URL fallback ran discovery somewhere the server never pointed to.
    let failure = crate::http::read_failure(response).await;
    if crate::busy_detail(&failure).is_some() {
        return Err(failure);
    }
    // Anything else (5xx, 401) we treat as soft — let the next probe or
    // the base-URL fallback surface a real error downstream.
    debug!(path, ?status, "well-known returned unexpected status");
    Ok(None)
}

async fn find_principal(
    client: &Client,
    dav_root: &Url,
    credentials: &Credentials,
) -> CaldavResult<Url> {
    let response = propfind(client, dav_root, PRINCIPAL_BODY, credentials, 0).await?;
    let body = expect_207(response).await?;
    let href = extract_first_nested_href(&body, b"current-user-principal")?.ok_or_else(|| {
        CaldavError::Discovery("server did not return a current-user-principal".into())
    })?;
    dav_root.join(&href).map_err(Into::into)
}

/// The account's calendar home, or `None` where the server answered that it
/// has none (`told`).
pub async fn probe_calendar_home(
    client: &Client,
    principal_url: &Url,
    credentials: &Credentials,
) -> CaldavResult<Option<Url>> {
    told(find_calendar_home(client, principal_url, credentials).await)
}

/// The account's address-book home, as [`probe_calendar_home`].
pub async fn probe_addressbook_home(
    client: &Client,
    principal_url: &Url,
    credentials: &Credentials,
) -> CaldavResult<Option<Url>> {
    told(find_addressbook_home(client, principal_url, credentials).await)
}

/// What a home-set probe says about its side of the account. An answer that
/// names no home, or one that turns the question itself down (a 400, 405, 415,
/// 422 or 501), is the server's: it has none. Anything else says nothing about
/// it, and is the error: a lost answer, a server error, a refused sign-in, a
/// busy server, or a "not found" for the principal discovery was just given,
/// as a proxy answers while the server behind it starts.
fn told(found: CaldavResult<Url>) -> CaldavResult<Option<Url>> {
    match found {
        Ok(url) => Ok(Some(url)),
        Err(err) => {
            debug!(?err, "home-set probe found no home");
            match err {
                CaldavError::Discovery(_) => Ok(None),
                CaldavError::Http {
                    status: 400 | 405 | 415 | 422 | 501,
                    ..
                } => Ok(None),
                err => Err(err),
            }
        }
    }
}

async fn find_calendar_home(
    client: &Client,
    principal_url: &Url,
    credentials: &Credentials,
) -> CaldavResult<Url> {
    let response = propfind(client, principal_url, HOME_SET_BODY, credentials, 0).await?;
    let body = expect_207(response).await?;
    let href = extract_first_nested_href(&body, b"calendar-home-set")?.ok_or_else(|| {
        CaldavError::Discovery("server did not return a calendar-home-set".into())
    })?;
    principal_url.join(&href).map_err(Into::into)
}

async fn find_addressbook_home(
    client: &Client,
    principal_url: &Url,
    credentials: &Credentials,
) -> CaldavResult<Url> {
    let response = propfind(
        client,
        principal_url,
        ADDRESSBOOK_HOME_SET_BODY,
        credentials,
        0,
    )
    .await?;
    let body = expect_207(response).await?;
    let href = extract_first_nested_href(&body, b"addressbook-home-set")?.ok_or_else(|| {
        CaldavError::Discovery("server did not return an addressbook-home-set".into())
    })?;
    principal_url.join(&href).map_err(Into::into)
}

async fn propfind(
    client: &Client,
    url: &Url,
    body: &'static str,
    credentials: &Credentials,
    depth: u8,
) -> CaldavResult<Response> {
    let method = Method::from_bytes(PROPFIND.as_bytes()).expect("PROPFIND is valid");
    let mut headers = auth_header(credentials)?;
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_static("application/xml; charset=utf-8"),
    );
    headers.insert(
        HeaderName::from_static("depth"),
        HeaderValue::from_str(&depth.to_string()).expect("digit"),
    );
    let resp = client
        .request(method, url.clone())
        .headers(headers)
        .body(body)
        .send_retrying()
        .await?;
    Ok(resp)
}

async fn expect_207(response: Response) -> CaldavResult<String> {
    let status = response.status();
    if status != StatusCode::from_u16(207).unwrap() && !status.is_success() {
        return Err(crate::http::read_failure(response).await);
    }
    response.text().await.map_err(Into::into)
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

    /// Test client mirrors the production setup in `CaldavAdapter::new`:
    /// reqwest's auto-redirect must be off so the well-known step
    /// can read the Location header itself.
    fn test_client() -> Client {
        Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap()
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

    /// A CardDAV-only principal: advertises an `addressbook-home-set`
    /// but NO `calendar-home-set` (e.g. Synology Contacts). The same
    /// body answers the calendar-home, addressbook-home and scheduling
    /// PROPFINDs — only the addressbook probe finds its element.
    const ADDRESSBOOK_ONLY_RESPONSE: &str = r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:" xmlns:card="urn:ietf:params:xml:ns:carddav">
  <d:response>
    <d:href>/principals/users/alice/</d:href>
    <d:propstat>
      <d:prop>
        <card:addressbook-home-set>
          <d:href>/addressbooks/alice/</d:href>
        </card:addressbook-home-set>
      </d:prop>
      <d:status>HTTP/1.1 200 OK</d:status>
    </d:propstat>
  </d:response>
</d:multistatus>"#;

    /// A principal that advertises neither home — a wrong URL or a
    /// non-DAV endpoint. Discovery must reject this.
    const NO_HOME_RESPONSE: &str = r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:">
  <d:response>
    <d:href>/principals/users/alice/</d:href>
    <d:propstat>
      <d:prop/>
      <d:status>HTTP/1.1 404 Not Found</d:status>
    </d:propstat>
  </d:response>
</d:multistatus>"#;

    #[tokio::test]
    async fn full_discovery_via_well_known_404_fallback() {
        let mut server = Server::new_async().await;
        let _wk = server
            .mock("GET", "/.well-known/caldav")
            .with_status(404)
            .create_async()
            .await;
        let _principal = server
            .mock("PROPFIND", "/")
            .match_header("depth", "0")
            .with_status(207)
            .with_body(PRINCIPAL_RESPONSE)
            .create_async()
            .await;
        let _home = server
            .mock("PROPFIND", "/principals/users/alice/")
            .match_header("depth", "0")
            .with_status(207)
            .with_body(HOME_SET_RESPONSE)
            .create_async()
            .await;

        let client = test_client();
        let discovery = run(&client, &creds(&server.url())).await.unwrap();
        assert_eq!(discovery.principal_url.path(), "/principals/users/alice/");
        assert_eq!(
            discovery.calendar_home_url.as_ref().unwrap().path(),
            "/calendars/alice/",
        );
    }

    #[tokio::test]
    async fn contacts_only_server_discovers_without_calendar_home() {
        // The Synology Contacts case: the principal advertises an
        // addressbook-home-set but no calendar-home-set. Discovery must
        // succeed with calendar_home_url=None (so calendar/task listings
        // come back empty) rather than erroring "not found".
        let mut server = Server::new_async().await;
        let _wk_caldav = server
            .mock("GET", "/.well-known/caldav")
            .with_status(404)
            .create_async()
            .await;
        let _wk_carddav = server
            .mock("GET", "/.well-known/carddav")
            .with_status(404)
            .create_async()
            .await;
        let _principal = server
            .mock("PROPFIND", "/")
            .match_header("depth", "0")
            .with_status(207)
            .with_body(PRINCIPAL_RESPONSE)
            .create_async()
            .await;
        let _home = server
            .mock("PROPFIND", "/principals/users/alice/")
            .match_header("depth", "0")
            .with_status(207)
            .with_body(ADDRESSBOOK_ONLY_RESPONSE)
            .create_async()
            .await;

        let client = test_client();
        let discovery = run(&client, &creds(&server.url())).await.unwrap();
        assert!(
            discovery.calendar_home_url.is_none(),
            "contacts-only server should have no calendar home",
        );
        assert_eq!(
            discovery.addressbook_home_url.as_ref().unwrap().path(),
            "/addressbooks/alice/",
        );
    }

    /// An answer without a home, and one that turns the question down, are the
    /// server's; anything else says nothing about that side.
    #[test]
    fn only_an_answer_says_a_home_is_absent() {
        let http = |status| CaldavError::Http {
            status,
            message: String::new(),
        };
        for absent in [
            CaldavError::Discovery("no home".into()),
            http(400),
            http(405),
            http(501),
        ] {
            assert!(matches!(told(Err(absent)), Ok(None)));
        }
        for unknown in [
            CaldavError::Network("reset".into()),
            CaldavError::Unreached("refused".into()),
            CaldavError::Protocol("no XML".into()),
            http(401),
            http(403),
            http(404),
            http(408),
            http(410),
            http(500),
            http(503),
        ] {
            assert!(told(Err(unknown.clone())).is_err(), "{unknown:?}");
        }
    }

    #[tokio::test]
    async fn neither_home_returns_discovery_error() {
        // A principal that advertises neither home — wrong URL / not a
        // DAV server. Discovery rejects it (the real "not found" case).
        let mut server = Server::new_async().await;
        let _wk_caldav = server
            .mock("GET", "/.well-known/caldav")
            .with_status(404)
            .create_async()
            .await;
        let _wk_carddav = server
            .mock("GET", "/.well-known/carddav")
            .with_status(404)
            .create_async()
            .await;
        let _principal = server
            .mock("PROPFIND", "/")
            .match_header("depth", "0")
            .with_status(207)
            .with_body(PRINCIPAL_RESPONSE)
            .create_async()
            .await;
        let _home = server
            .mock("PROPFIND", "/principals/users/alice/")
            .match_header("depth", "0")
            .with_status(207)
            .with_body(NO_HOME_RESPONSE)
            .create_async()
            .await;

        let client = test_client();
        let result = run(&client, &creds(&server.url())).await;
        assert!(
            matches!(result, Err(CaldavError::Discovery(_))),
            "expected a Discovery error, got {result:?}",
        );
    }

    #[tokio::test]
    async fn well_known_redirect_is_followed() {
        let mut server = Server::new_async().await;
        let new_root = format!("{}/dav/", server.url());
        let _wk = server
            .mock("GET", "/.well-known/caldav")
            .with_status(301)
            .with_header("location", &new_root)
            .create_async()
            .await;
        let _principal = server
            .mock("PROPFIND", "/dav/")
            .with_status(207)
            .with_body(PRINCIPAL_RESPONSE)
            .create_async()
            .await;
        let _home = server
            .mock("PROPFIND", "/principals/users/alice/")
            .with_status(207)
            .with_body(HOME_SET_RESPONSE)
            .create_async()
            .await;

        let client = test_client();
        let discovery = run(&client, &creds(&server.url())).await.unwrap();
        assert!(discovery.dav_root.path().ends_with("/dav/"));
    }

    #[tokio::test]
    async fn missing_principal_returns_discovery_error() {
        let mut server = Server::new_async().await;
        let _wk = server
            .mock("GET", "/.well-known/caldav")
            .with_status(404)
            .create_async()
            .await;
        let empty = r#"<d:multistatus xmlns:d="DAV:"></d:multistatus>"#;
        let _principal = server
            .mock("PROPFIND", "/")
            .with_status(207)
            .with_body(empty)
            .create_async()
            .await;

        let client = test_client();
        let err = run(&client, &creds(&server.url())).await.unwrap_err();
        assert!(matches!(err, CaldavError::Discovery(_)));
    }

    #[tokio::test]
    async fn unauthorized_surfaces_http_401() {
        let mut server = Server::new_async().await;
        let _wk = server
            .mock("GET", "/.well-known/caldav")
            .with_status(404)
            .create_async()
            .await;
        let _principal = server
            .mock("PROPFIND", "/")
            .with_status(401)
            .with_body("Unauthorized")
            .create_async()
            .await;

        let client = test_client();
        let err = run(&client, &creds(&server.url())).await.unwrap_err();
        match err {
            CaldavError::Http { status, .. } => assert_eq!(status, 401),
            other => panic!("expected HTTP 401, got {other:?}"),
        }
    }

    #[test]
    fn parse_base_url_defaults_to_https() {
        let url = parse_base_url("example.com").unwrap();
        assert_eq!(url.scheme(), "https");
        assert_eq!(url.host_str(), Some("example.com"));
    }

    #[test]
    fn parse_base_url_rejects_unsupported_scheme() {
        let err = parse_base_url("ftp://example.com").unwrap_err();
        assert!(matches!(err, CaldavError::Config(_)));
    }

    fn address_set(inner: &str) -> Vec<NestedHref> {
        let body = format!(
            "<d:multistatus xmlns:d=\"DAV:\" xmlns:c=\"urn:ietf:params:xml:ns:caldav\"><d:response><d:propstat><d:prop><c:calendar-user-address-set>{inner}</c:calendar-user-address-set><c:schedule-outbox-URL><d:href>/outbox/</d:href></c:schedule-outbox-URL></d:prop></d:propstat></d:response></d:multistatus>"
        );
        extract_nested_hrefs(&body, b"calendar-user-address-set").unwrap()
    }

    #[test]
    fn mailtos_picks_the_mailto_addresses() {
        let hrefs = address_set(
            "<d:href>/principals/users/alice/</d:href><d:href>mailto:alice@example.com</d:href>",
        );
        assert_eq!(mailtos(&hrefs), ["mailto:alice@example.com"]);
        assert!(mailtos(&address_set("<d:href>/no/mailto/here/</d:href>")).is_empty());
    }

    /// The shape measured live (M1): principal paths, a urn and the mail
    /// address marked preferred. Every href is kept; the preferred mailto
    /// comes first, whatever its case, and each address once. The outbox
    /// href of the same body is not one of them.
    #[test]
    fn the_address_set_keeps_every_href() {
        let hrefs = address_set(
            "<d:href>/1974/principal</d:href>\
             <d:href>mailto:alice@me.com</d:href>\
             <d:href>/aB1/principal/</d:href>\
             <d:href>urn:uuid:1974</d:href>\
             <d:href preferred=\"1\">MAILTO:alice@icloud.com</d:href>\
             <d:href>mailto:ALICE@me.com</d:href>",
        );
        assert_eq!(
            hrefs.iter().map(|h| h.href.as_str()).collect::<Vec<_>>(),
            [
                "/1974/principal",
                "mailto:alice@me.com",
                "/aB1/principal/",
                "urn:uuid:1974",
                "MAILTO:alice@icloud.com",
                "mailto:ALICE@me.com"
            ]
        );
        assert_eq!(
            mailtos(&hrefs),
            ["MAILTO:alice@icloud.com", "mailto:alice@me.com"]
        );
    }

    async fn scheduling_probe_answering(status: usize) -> Scheduling {
        scheduling_probe_answering_with(status, None).await
    }

    async fn scheduling_probe_answering_with(
        status: usize,
        retry_after: Option<&str>,
    ) -> Scheduling {
        let mut server = Server::new_async().await;
        let mut sched = server
            .mock("PROPFIND", "/principals/users/alice/")
            .with_status(status);
        if let Some(wait) = retry_after {
            sched = sched.with_header("retry-after", wait);
        }
        let _sched = sched.create_async().await;
        let principal = Url::parse(&format!("{}/principals/users/alice/", server.url())).unwrap();
        probe_scheduling(&test_client(), &principal, &creds(&server.url())).await
    }

    /// A server error says nothing about the server, so the probe is marked
    /// to be asked again. A refusal (4xx) is the server's answer.
    #[tokio::test]
    async fn only_a_passing_failure_marks_the_probe() {
        let failed = scheduling_probe_answering(503).await;
        assert!(failed.failed);
        assert!(failed.calendar_user_addresses.is_empty());

        let refused = scheduling_probe_answering(403).await;
        assert!(!refused.failed);
        assert!(!refused.supports_scheduling);
    }

    /// A busy server marks the probe too, and it keeps the wait the server
    /// named, for the probe asked again to say.
    #[tokio::test]
    async fn a_busy_probe_keeps_its_wait() {
        let busy = scheduling_probe_answering_with(429, Some("45")).await;
        assert!(busy.failed);
        assert_eq!(
            busy.busy,
            Some((
                cal_core::BusyDetail::TooManyRequests,
                Some(std::time::Duration::from_secs(45))
            ))
        );
        let unavailable = scheduling_probe_answering_with(503, Some("soon")).await;
        assert_eq!(
            unavailable.busy,
            Some((cal_core::BusyDetail::Unavailable, None))
        );
        assert_eq!(scheduling_probe_answering(503).await.busy, None);
    }

    const SCHEDULING_RESPONSE: &str = r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:response>
    <d:href>/principals/users/alice/</d:href>
    <d:propstat>
      <d:prop>
        <c:calendar-user-address-set>
          <d:href>mailto:alice@example.com</d:href>
          <d:href>/principals/users/alice/</d:href>
        </c:calendar-user-address-set>
        <c:schedule-outbox-URL>
          <d:href>/calendars/alice/outbox/</d:href>
        </c:schedule-outbox-URL>
      </d:prop>
      <d:status>HTTP/1.1 200 OK</d:status>
    </d:propstat>
  </d:response>
</d:multistatus>"#;

    #[tokio::test]
    async fn discovery_detects_rfc6638_scheduling() {
        let mut server = Server::new_async().await;
        let _wk = server
            .mock("GET", "/.well-known/caldav")
            .with_status(404)
            .create_async()
            .await;
        let _principal = server
            .mock("PROPFIND", "/")
            .with_status(207)
            .with_body(PRINCIPAL_RESPONSE)
            .create_async()
            .await;
        // Two PROPFINDs hit the principal — route them by requested property.
        let _home = server
            .mock("PROPFIND", "/principals/users/alice/")
            .match_body(mockito::Matcher::Regex("calendar-home-set".into()))
            .with_status(207)
            .with_body(HOME_SET_RESPONSE)
            .create_async()
            .await;
        let _sched = server
            .mock("PROPFIND", "/principals/users/alice/")
            .match_body(mockito::Matcher::Regex("schedule-outbox-URL".into()))
            .with_status(207)
            .with_body(SCHEDULING_RESPONSE)
            .create_async()
            .await;

        let client = test_client();
        let d = run(&client, &creds(&server.url())).await.unwrap();
        assert!(d.supports_scheduling);
        assert!(!d.scheduling_probe_failed);
        assert_eq!(
            d.calendar_user_address.as_deref(),
            Some("mailto:alice@example.com")
        );
        assert_eq!(d.calendar_user_addresses, ["mailto:alice@example.com"]);
        // Every href is the account's, the principal path too (see
        // `identity`): iCloud writes ORGANIZER as a principal path.
        assert_eq!(
            d.calendar_user_hrefs,
            ["mailto:alice@example.com", "/principals/users/alice/"]
        );
        // The outbox href is resolved to an absolute URL ready to POST to.
        let expected_outbox = format!("{}/calendars/alice/outbox/", server.url());
        assert_eq!(
            d.schedule_outbox_url.as_ref().map(Url::as_str),
            Some(expected_outbox.as_str())
        );
    }
}
