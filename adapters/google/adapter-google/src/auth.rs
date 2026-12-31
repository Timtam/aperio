//! OAuth 2.0 PKCE flow for Google's "installed app" model: the user signs in at Google in
//! the browser, which comes back with a code, and the code is exchanged at
//! `https://oauth2.googleapis.com/token` for the tokens. The browser's part is
//! [`oauth_loopback`]'s.
//!
//! Refresh uses `grant_type=refresh_token` against the same token
//! endpoint. The refresh token is long-lived (≈ 6 months) and gets
//! stored next to the access token in the platform keychain.

use chrono::{DateTime, Utc};
use oauth_loopback::{AuthorizeResponse, Fresh, Loopback};
use serde::{Deserialize, Serialize};
use tracing::warn;

use crate::error::{GoogleError, GoogleResult};

pub const GOOGLE_AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
pub const GOOGLE_TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
/// Read + write events on every calendar the user can reach: `events.list`
/// (sync, the iCalUID lookups), `get`, `instances`, `insert`, `import`,
/// `patch` and `delete` — owned calendars, shared ones the user may write to,
/// and subscribed ones Aperio only reads. Asked for up front so a write never
/// triggers a second consent screen.
///
/// One of four narrow Calendar scopes that replaced the full `calendar` scope.
/// That one also lets an app share calendars (ACL), change the user's Calendar
/// settings, and create or delete whole calendars; Aperio does none of it.
pub const SCOPE_CALENDAR_EVENTS: &str = "https://www.googleapis.com/auth/calendar.events";
/// `calendarList.list` — which calendars the account has, their colour and the
/// user's access role. Read-only: Aperio never adds, removes, hides or recolours
/// a calendar-list entry.
pub const SCOPE_CALENDAR_LIST_READONLY: &str =
    "https://www.googleapis.com/auth/calendar.calendarlist.readonly";
/// `calendars.get` on `primary` (the account's own address, for RSVPs and
/// invitation imports) and `calendars.patch` (renaming a calendar). The only
/// scope short of the full one that renames a calendar the app did not create.
pub const SCOPE_CALENDAR_CALENDARS: &str = "https://www.googleapis.com/auth/calendar.calendars";
/// `freebusy.query` — attendee availability in the event editor.
/// [`SCOPE_CALENDAR_EVENTS`] does not authorize that method. This one is
/// documented as "the availability on Google calendars you have access to",
/// which is what looking up an attendee's address needs.
pub const SCOPE_CALENDAR_FREEBUSY: &str =
    "https://www.googleapis.com/auth/calendar.events.freebusy";
/// Read + write Tasks access. Same rationale as the events scope
/// — the listing/CRUD flows both need write so we may as well ask
/// up front.
pub const SCOPE_TASKS: &str = "https://www.googleapis.com/auth/tasks";
/// Read + write People API access. Covers `people` +
/// `contactGroups` — full CRUD on the user's own address book.
pub const SCOPE_CONTACTS: &str = "https://www.googleapis.com/auth/contacts";
/// Read-only access to "Other contacts" — the auto-collected
/// addresses Gmail builds from people the user emails but never
/// explicitly adds to their book. Read-only by spec (Google
/// owns the curation), and Aperio surfaces it as a read-only
/// ContactList that the user can opt into via the sidebar.
pub const SCOPE_CONTACTS_OTHER_READONLY: &str =
    "https://www.googleapis.com/auth/contacts.other.readonly";
/// Read-only access to the Workspace / G Suite directory — the
/// organisation-wide address book analogous to the EWS GAL. Only
/// returns useful results for Workspace accounts; personal
/// `@gmail.com` accounts respond with 403 / empty, so the list
/// renders as empty there and that's the documented behaviour.
///
/// Requested only on [`ClientRegistration::BringYourOwn`]. A sign-in through
/// the build's own registration leaves it out, and the directory list then
/// reads as empty exactly as it does for a personal account: Google answers 403
/// for a scope that was not granted.
pub const SCOPE_DIRECTORY_READONLY: &str = "https://www.googleapis.com/auth/directory.readonly";
/// Per-file Drive access — the narrowest scope Google offers for it. It grants
/// the app nothing but the files it created itself, so an Aperio account can
/// hold the sync dataset in Drive without being able to see anything else the
/// user keeps there.
///
/// It is requested on EVERY Google sign-in, not only when the account is later
/// picked as the sync target. Google's incremental authorization would allow
/// the narrower thing, at the cost of a second consent screen appearing in the
/// middle of the sync settings; the decision to ask once was deliberate.
pub const SCOPE_DRIVE_FILE: &str = "https://www.googleapis.com/auth/drive.file";

/// Whose OAuth client registration a sign-in uses.
///
/// The host passes this as a generic fact — `client_source: "builtin"` in the
/// interactive-auth arguments, nothing for a client the user typed in — and
/// knows no scope names. Which scopes follow from it is this adapter's call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClientRegistration {
    /// The registration the app build carries. Google verifies every scope a
    /// published app's consent screen asks for, so this one asks for nothing
    /// beyond what Aperio uses in every account: no Workspace directory.
    Builtin,
    /// A client the user created in their own Google Cloud project. It also
    /// asks for [`SCOPE_DIRECTORY_READONLY`], as it always has.
    BringYourOwn,
}

/// The combined scope string we request on the consent screen.
/// Google's OAuth dialog renders one entry per space-separated
/// scope; granting once covers every feature this adapter exposes
/// (Calendar + Tasks + Contacts incl. the auto-collected Other
/// list, and the Workspace Directory on a client the user brought)
/// so users don't see a separate dialog when they later open another
/// surface of the app — Drive included, since one Google account can
/// now also hold the sync dataset.
///
/// **Re-consent note:** tokens keep the scopes they were granted with, and
/// older ones lack the contacts or their read-only additions. The next call
/// against a missing scope
/// fails with 403; the wrapping command should surface the standard
/// "reconnect this account" affordance rather than silently degrading.
/// Tokens minted before the four narrow Calendar scopes hold the full
/// `calendar` scope instead, which covers every call the narrow ones do, so
/// those accounts keep working without a reconnect. A reconnect asks for this
/// list only (no `include_granted_scopes`, and `prompt=consent`), so the
/// token it mints carries only this list.
pub fn scopes(registration: ClientRegistration) -> String {
    let mut scopes = vec![
        SCOPE_CALENDAR_EVENTS,
        SCOPE_CALENDAR_LIST_READONLY,
        SCOPE_CALENDAR_CALENDARS,
        SCOPE_CALENDAR_FREEBUSY,
        SCOPE_TASKS,
        SCOPE_CONTACTS,
        SCOPE_CONTACTS_OTHER_READONLY,
    ];
    if registration == ClientRegistration::BringYourOwn {
        scopes.push(SCOPE_DIRECTORY_READONLY);
    }
    scopes.push(SCOPE_DRIVE_FILE);
    scopes.join(" ")
}

/// Whether `granted`, the `scope` Google names beside a token, is Drive's alone. That is what the
/// retired Drive adapter asked for, whose accounts this one adopts.
pub(crate) fn is_drive_alone(granted: &str) -> bool {
    granted.trim() == SCOPE_DRIVE_FILE
}

/// Bundle of tokens we get back from Google's `/token` endpoint plus
/// the moment we expect the access token to expire. Everything except
/// `access_token` is optional because Google only returns
/// `refresh_token` on the FIRST consent — on subsequent re-auths
/// (e.g. when the user re-grants permission) the refresh token may
/// be omitted and the previously stored one must be reused.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenSet {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_at: DateTime<Utc>,
    pub scope: Option<String>,
}

impl TokenSet {
    /// What an account is opened with: the refresh token alone. An access token lasts an hour
    /// and stays on the device it was given to, so the first request gets one.
    pub fn from_refresh(refresh_token: String) -> Self {
        Self {
            access_token: String::new(),
            refresh_token: Some(refresh_token),
            expires_at: DateTime::UNIX_EPOCH,
            scope: None,
        }
    }
}

/// The host-drivable **authorize** phase: build the consent URL + the PKCE
/// verifier + the CSRF `state`. Pure (no I/O) — the CALLER opens the URL and
/// captures the redirect: the desktop loopback (via [`run`]) or, on mobile, a
/// native auth session. The caller then hands `code` + the returned `state` +
/// this `pkce_verifier` to [`exchange_code`]. `redirect_uri` is caller-supplied
/// (`http://127.0.0.1:{port}` for the loopback, `aperio://oauth-callback` for a
/// native session) and MUST match the one used at exchange. `registration`
/// decides the scopes (see [`scopes`]).
pub fn authorize(
    client_id: &str,
    redirect_uri: &str,
    auth_url: &str,
    registration: ClientRegistration,
) -> GoogleResult<AuthorizeResponse> {
    if client_id.trim().is_empty() {
        return Err(GoogleError::Config("client_id must not be empty".into()));
    }
    let fresh = Fresh::generate();
    let url = build_auth_url(
        auth_url,
        client_id,
        redirect_uri,
        registration,
        &fresh.challenge,
        &fresh.state,
    )?;
    Ok(fresh.at(url))
}

/// The whole sign-in on a desktop: the consent page in the browser, the redirect back to
/// this computer, the exchange of the code. Mobile drives [`authorize`] and
/// [`exchange_code`] around a native auth session instead.
///
/// Google issues `client_id` and `client_secret` together with a Desktop-app OAuth client,
/// and its token endpoint wants the secret although PKCE would do without: "Desktop apps
/// store the client secret in the source code. In this context, the client secret is not
/// treated as a secret." `registration` decides the scopes (see [`scopes`]).
pub async fn run(
    client_id: &str,
    client_secret: &str,
    registration: ClientRegistration,
    http: &reqwest::Client,
) -> GoogleResult<TokenSet> {
    if client_secret.trim().is_empty() {
        return Err(GoogleError::Config(
            "client_secret must not be empty — Google's token endpoint rejects requests without it"
                .into(),
        ));
    }
    let loopback = Loopback::on_a_free_port().await?;
    let redirect_uri = loopback.redirect_uri().to_owned();
    let begun = authorize(client_id, &redirect_uri, GOOGLE_AUTH_URL, registration)?;
    let code = loopback.sign_in(&begun).await?;
    let verifier = &begun.pkce_verifier;
    exchange_code(
        http,
        GOOGLE_TOKEN_URL,
        client_id,
        client_secret,
        &code,
        verifier,
        &redirect_uri,
    )
    .await
}

/// Use a refresh token to mint a new access token. Called by the API
/// layer when a request comes back with 401. Returns a new [`TokenSet`]
/// — the `refresh_token` field may be `None` (Google's policy is to
/// keep reusing the old one), in which case the caller is expected to
/// preserve the previously stored refresh token.
pub async fn refresh(
    client_id: &str,
    client_secret: &str,
    token_url: &str,
    refresh_token: &str,
    http: &reqwest::Client,
) -> GoogleResult<TokenSet> {
    let now = Utc::now();
    let response = http
        .post(token_url)
        .form(&[
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token),
            ("client_id", client_id),
            ("client_secret", client_secret),
        ])
        .send()
        .await?;
    parse_token_response(response, now).await
}

// ── Internal helpers ─────────────────────────────────────────────────────

fn build_auth_url(
    auth_url: &str,
    client_id: &str,
    redirect_uri: &str,
    registration: ClientRegistration,
    challenge: &str,
    state: &str,
) -> GoogleResult<url::Url> {
    let mut url = url::Url::parse(auth_url)
        .map_err(|e| GoogleError::Config(format!("invalid auth_url: {e}")))?;
    url.query_pairs_mut()
        .append_pair("client_id", client_id)
        .append_pair("redirect_uri", redirect_uri)
        .append_pair("response_type", "code")
        .append_pair("scope", &scopes(registration))
        .append_pair("code_challenge", challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("state", state)
        // `access_type=offline` makes Google issue a refresh token.
        // Without this, only an access token comes back and Aperio
        // can't keep the connection alive past the first hour.
        .append_pair("access_type", "offline")
        // `prompt=consent` forces the consent screen even on re-auth
        // so the refresh token always shows up — otherwise Google
        // omits it after the first grant and we lose the chance.
        .append_pair("prompt", "consent");
    Ok(url)
}

/// The **exchange** phase: POST the authorization `code` + the PKCE `verifier`
/// (from [`authorize`]) to the token endpoint and parse the [`TokenSet`].
/// `redirect_uri` must match the one used at authorize. The CSRF `state` check
/// (returned vs. issued) is the caller's responsibility — [`run`] does it; the
/// mobile host does it before calling this.
pub async fn exchange_code(
    http: &reqwest::Client,
    token_url: &str,
    client_id: &str,
    client_secret: &str,
    code: &str,
    verifier: &str,
    redirect_uri: &str,
) -> GoogleResult<TokenSet> {
    let now = Utc::now();
    let response = http
        .post(token_url)
        .form(&[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("client_id", client_id),
            ("client_secret", client_secret),
            ("code_verifier", verifier),
            ("redirect_uri", redirect_uri),
        ])
        .send()
        .await?;
    parse_token_response(response, now).await
}

async fn parse_token_response(
    response: reqwest::Response,
    requested_at: DateTime<Utc>,
) -> GoogleResult<TokenSet> {
    let status = response.status();
    let retry_after = crate::api::retry_after_of(response.headers());
    let text = response.text().await.unwrap_or_default();
    if !status.is_success() {
        // The token endpoint throttles too; nothing was granted.
        // It reaches this account alone (G7).
        if let Some(turned_away) = crate::api::throttled(
            status.as_u16(),
            retry_after,
            &text,
            cal_core::BusyReach::Account,
        ) {
            warn!(%turned_away, "google's token endpoint turned the request away");
            return Err(turned_away);
        }
        return Err(GoogleError::Http {
            status: status.as_u16(),
            message: text.chars().take(300).collect(),
        });
    }

    #[derive(Deserialize)]
    struct Raw {
        access_token: String,
        #[serde(default)]
        refresh_token: Option<String>,
        expires_in: i64,
        #[serde(default)]
        scope: Option<String>,
    }
    let raw: Raw = serde_json::from_str(&text)
        .map_err(|e| GoogleError::Protocol(format!("token json: {e}")))?;
    Ok(TokenSet {
        access_token: raw.access_token,
        refresh_token: raw.refresh_token,
        // Subtract a 30 s safety margin from `expires_in` so the
        // adapter starts trying to refresh before the token strictly
        // dies — saves a wasted 401 round-trip.
        expires_at: requested_at + chrono::Duration::seconds((raw.expires_in - 30).max(0)),
        scope: raw.scope,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The two lists, spelled out. A scope that joins or leaves either one is
    /// a change to what Google's verification reviews (the built-in
    /// registration) or to what a user who brought a client has granted, so it
    /// has to show up as a changed line here.
    #[test]
    fn each_registration_asks_for_exactly_its_scopes() {
        assert_eq!(
            scopes(ClientRegistration::Builtin),
            "https://www.googleapis.com/auth/calendar.events \
             https://www.googleapis.com/auth/calendar.calendarlist.readonly \
             https://www.googleapis.com/auth/calendar.calendars \
             https://www.googleapis.com/auth/calendar.events.freebusy \
             https://www.googleapis.com/auth/tasks \
             https://www.googleapis.com/auth/contacts \
             https://www.googleapis.com/auth/contacts.other.readonly \
             https://www.googleapis.com/auth/drive.file"
        );
        assert_eq!(
            scopes(ClientRegistration::BringYourOwn),
            "https://www.googleapis.com/auth/calendar.events \
             https://www.googleapis.com/auth/calendar.calendarlist.readonly \
             https://www.googleapis.com/auth/calendar.calendars \
             https://www.googleapis.com/auth/calendar.events.freebusy \
             https://www.googleapis.com/auth/tasks \
             https://www.googleapis.com/auth/contacts \
             https://www.googleapis.com/auth/contacts.other.readonly \
             https://www.googleapis.com/auth/directory.readonly \
             https://www.googleapis.com/auth/drive.file"
        );
    }

    /// Neither list asks for the full Calendar scope, and only a client the
    /// user brought asks for the Workspace directory — said as properties, so
    /// a reordered list does not hide either.
    #[test]
    fn no_registration_asks_for_full_calendar_and_only_bring_your_own_for_the_directory() {
        for registration in [
            ClientRegistration::Builtin,
            ClientRegistration::BringYourOwn,
        ] {
            let list = scopes(registration);
            let asked: Vec<&str> = list.split(' ').collect();
            assert!(
                !asked.contains(&"https://www.googleapis.com/auth/calendar"),
                "{registration:?}: {list}"
            );
            assert_eq!(
                asked.contains(&SCOPE_DIRECTORY_READONLY),
                registration == ClientRegistration::BringYourOwn,
                "{registration:?}: {list}"
            );
        }
    }

    /// The consent URL carries the registration's list, for both.
    #[test]
    fn authorize_asks_for_the_scopes_of_its_registration() {
        for registration in [
            ClientRegistration::Builtin,
            ClientRegistration::BringYourOwn,
        ] {
            let authz = authorize(
                "my-client-id.apps.googleusercontent.com",
                "aperio://oauth-callback",
                GOOGLE_AUTH_URL,
                registration,
            )
            .unwrap();
            let url = url::Url::parse(&authz.authorize_url).unwrap();
            let pairs: std::collections::HashMap<_, _> = url.query_pairs().into_owned().collect();
            assert_eq!(
                pairs.get("scope").map(String::as_str),
                Some(scopes(registration).as_str()),
                "{registration:?}"
            );
        }
    }

    #[test]
    fn build_auth_url_carries_every_required_param() {
        let url = build_auth_url(
            GOOGLE_AUTH_URL,
            "my-client-id.apps.googleusercontent.com",
            "http://127.0.0.1:12345",
            ClientRegistration::BringYourOwn,
            "challenge",
            "state",
        )
        .unwrap();
        let pairs: std::collections::HashMap<_, _> = url.query_pairs().into_owned().collect();
        assert_eq!(
            pairs.get("client_id").map(String::as_str),
            Some("my-client-id.apps.googleusercontent.com")
        );
        assert_eq!(
            pairs.get("redirect_uri").map(String::as_str),
            Some("http://127.0.0.1:12345")
        );
        assert_eq!(pairs.get("response_type").map(String::as_str), Some("code"));
        assert_eq!(
            pairs.get("scope").map(String::as_str),
            Some(scopes(ClientRegistration::BringYourOwn).as_str())
        );
        assert_eq!(
            pairs.get("code_challenge_method").map(String::as_str),
            Some("S256")
        );
        assert_eq!(
            pairs.get("code_challenge").map(String::as_str),
            Some("challenge")
        );
        assert_eq!(pairs.get("state").map(String::as_str), Some("state"));
        assert_eq!(
            pairs.get("access_type").map(String::as_str),
            Some("offline")
        );
        assert_eq!(pairs.get("prompt").map(String::as_str), Some("consent"));
    }

    #[test]
    fn authorize_builds_url_with_pkce_and_state() {
        let authz = authorize(
            "my-client-id.apps.googleusercontent.com",
            "aperio://oauth-callback",
            GOOGLE_AUTH_URL,
            ClientRegistration::Builtin,
        )
        .unwrap();
        // 32-byte verifier → 43 base64url chars; 16-byte state → 32 hex chars.
        assert_eq!(authz.pkce_verifier.len(), 43);
        assert_eq!(authz.state.len(), 32);
        let url = url::Url::parse(&authz.authorize_url).unwrap();
        let pairs: std::collections::HashMap<_, _> = url.query_pairs().into_owned().collect();
        assert_eq!(
            pairs.get("redirect_uri").map(String::as_str),
            Some("aperio://oauth-callback"),
        );
        assert_eq!(
            pairs.get("state").map(String::as_str),
            Some(authz.state.as_str())
        );
        // The hash of the verifier, never the verifier itself.
        assert_eq!(pairs["code_challenge"].len(), 43);
        assert_ne!(pairs["code_challenge"], authz.pkce_verifier);
    }

    #[test]
    fn authorize_rejects_an_empty_client_id() {
        assert!(matches!(
            authorize(
                "",
                "aperio://oauth-callback",
                GOOGLE_AUTH_URL,
                ClientRegistration::Builtin
            ),
            Err(GoogleError::Config(_)),
        ));
    }

    #[tokio::test]
    async fn exchange_code_parses_a_well_formed_response() {
        let mut server = mockito::Server::new_async().await;
        server
            .mock("POST", "/token")
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(
                r#"{
                  "access_token": "ya29.fake",
                  "refresh_token": "1//0e.fake",
                  "expires_in": 3600,
                  "scope": "https://www.googleapis.com/auth/calendar",
                  "token_type": "Bearer"
                }"#,
            )
            .create_async()
            .await;

        let http = reqwest::Client::new();
        let tokens = exchange_code(
            &http,
            &format!("{}/token", server.url()),
            "my-client",
            "shh-secret",
            "auth-code",
            "verifier",
            "http://127.0.0.1:12345",
        )
        .await
        .unwrap();
        assert_eq!(tokens.access_token, "ya29.fake");
        assert_eq!(tokens.refresh_token.as_deref(), Some("1//0e.fake"));
        assert!(tokens.expires_at > Utc::now());
    }

    #[tokio::test]
    async fn refresh_works_without_a_returned_refresh_token() {
        // Google's refresh response often omits `refresh_token` — the
        // caller is expected to keep using the previously stored one.
        let mut server = mockito::Server::new_async().await;
        server
            .mock("POST", "/token")
            .with_status(200)
            .with_body(
                r#"{
                  "access_token": "ya29.refreshed",
                  "expires_in": 3600,
                  "scope": "https://www.googleapis.com/auth/calendar",
                  "token_type": "Bearer"
                }"#,
            )
            .create_async()
            .await;

        let http = reqwest::Client::new();
        let tokens = refresh(
            "my-client",
            "shh-secret",
            &format!("{}/token", server.url()),
            "old-refresh",
            &http,
        )
        .await
        .unwrap();
        assert_eq!(tokens.access_token, "ya29.refreshed");
        assert!(tokens.refresh_token.is_none());
    }

    #[tokio::test]
    async fn exchange_code_sends_client_secret_in_form_body() {
        // Regression: Google's token endpoint rejects PKCE Desktop-
        // app exchanges that omit client_secret with
        // `invalid_request: client_secret is missing`, even though
        // RFC 7636 says PKCE alone should be enough. We have to
        // send the secret regardless.
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("POST", "/token")
            .match_body(mockito::Matcher::Regex(
                "client_secret=shh-secret".to_string(),
            ))
            .with_status(200)
            .with_body(r#"{"access_token":"ya29.fake","expires_in":3600,"token_type":"Bearer"}"#)
            .expect(1)
            .create_async()
            .await;

        let http = reqwest::Client::new();
        exchange_code(
            &http,
            &format!("{}/token", server.url()),
            "my-client",
            "shh-secret",
            "code",
            "verifier",
            "http://127.0.0.1:12345",
        )
        .await
        .unwrap();
        m.assert_async().await;
    }

    #[tokio::test]
    async fn refresh_also_sends_client_secret() {
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("POST", "/token")
            .match_body(mockito::Matcher::AllOf(vec![
                mockito::Matcher::Regex("grant_type=refresh_token".into()),
                mockito::Matcher::Regex("client_secret=shh-secret".into()),
            ]))
            .with_status(200)
            .with_body(
                r#"{"access_token":"ya29.refreshed","expires_in":3600,"token_type":"Bearer"}"#,
            )
            .expect(1)
            .create_async()
            .await;

        let http = reqwest::Client::new();
        refresh(
            "my-client",
            "shh-secret",
            &format!("{}/token", server.url()),
            "old-refresh",
            &http,
        )
        .await
        .unwrap();
        m.assert_async().await;
    }

    #[tokio::test]
    async fn exchange_code_surfaces_http_failure() {
        let mut server = mockito::Server::new_async().await;
        server
            .mock("POST", "/token")
            .with_status(400)
            .with_body(r#"{"error":"invalid_grant","error_description":"code expired"}"#)
            .create_async()
            .await;
        let http = reqwest::Client::new();
        let err = exchange_code(
            &http,
            &format!("{}/token", server.url()),
            "c",
            "s",
            "code",
            "v",
            "r",
        )
        .await
        .unwrap_err();
        assert!(matches!(err, GoogleError::Http { status: 400, .. }));
    }
}
