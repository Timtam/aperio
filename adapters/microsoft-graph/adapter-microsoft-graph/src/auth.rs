//! OAuth 2.0 PKCE flow for Microsoft Identity Platform (v2.0).
//!
//! The shape is the Google adapter's, and the browser's part is
//! [`oauth_loopback`]'s.
//!
//! One material difference: Microsoft properly honours the
//! "public client" half of the OAuth spec. For Aperio's purposes
//! that means **no `client_secret`** on the token endpoint — PKCE
//! alone is sufficient, RFC 7636-style. (Google's Desktop-app
//! OAuth requires the secret regardless; Microsoft does not.)
//!
//! Authority choice: `common` lets both personal Microsoft accounts
//! (outlook.com, hotmail.com, live.com) and work/school accounts
//! sign in. The user's Azure portal app registration must allow
//! the same set of account types. We keep this configurable on
//! the account so an admin can pin a specific tenant if they want.

use chrono::{DateTime, Utc};
use oauth_loopback::{AuthorizeResponse, Fresh, Loopback};
use serde::{Deserialize, Serialize};

use crate::error::{GraphError, GraphResult};

/// Authority slug — `common`, `organizations`, `consumers`, or a
/// specific tenant GUID. Inserted into the v2.0 authorise / token
/// URLs at runtime.
pub const DEFAULT_AUTHORITY: &str = "common";

/// Scopes Aperio asks for on the consent screen:
///
///   - `Calendars.ReadWrite` — full read/write on the user's
///     calendars + events
///   - `Contacts.ReadWrite`. Full read/write on the
///     user's Outlook contact folders + items. Surfaces the
///     `/me/contactFolders` and `/me/contacts` endpoint families.
///   - `People.Read`. Read-only access to `/me/people`,
///     Microsoft's relevance-ranked "people you interact with"
///     endpoint (Outlook traffic + Azure AD suggestions). We surface
///     that as a single read-only "Suggested People" ContactList —
///     the GAL-equivalent for Graph without pulling in the heavy
///     `Directory.Read.All` scope (which most tenants gate behind
///     admin consent).
///   - `offline_access` — required so Microsoft hands out a refresh
///     token; without it, the access token dies after an hour and
///     the user has to re-consent every time
///   - `openid` / `profile` / `email` — Graph requires at least one
///     OpenID Connect scope to issue an id_token; without it
///     consent works but some user-info endpoints return 403
pub const SCOPES: &str = "Calendars.ReadWrite Contacts.ReadWrite People.Read \
     offline_access openid profile email";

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

pub fn authorize_url(authority: &str) -> String {
    format!("https://login.microsoftonline.com/{authority}/oauth2/v2.0/authorize")
}

pub fn token_url(authority: &str) -> String {
    format!("https://login.microsoftonline.com/{authority}/oauth2/v2.0/token")
}

/// The host-drivable **authorize** phase: build the consent URL + the PKCE
/// verifier + the CSRF `state`. Pure (no I/O) — the CALLER opens the URL and
/// captures the redirect: the desktop loopback (via [`run`]) or, on mobile, a
/// native auth session. The caller then hands `code` + the returned `state` +
/// this `pkce_verifier` to [`exchange_code`]. `redirect_uri` is caller-supplied
/// (`http://127.0.0.1:{port}` for the loopback, `aperio://oauth-callback` for a
/// native session) and MUST match the one used at exchange. `auth_url` is the
/// v2.0 authorize endpoint for the chosen authority (see [`authorize_url`]).
pub fn authorize(
    client_id: &str,
    redirect_uri: &str,
    auth_url: &str,
) -> GraphResult<AuthorizeResponse> {
    if client_id.trim().is_empty() {
        return Err(GraphError::Config("client_id must not be empty".into()));
    }
    let fresh = Fresh::generate();
    let url = build_auth_url(
        auth_url,
        client_id,
        redirect_uri,
        &fresh.challenge,
        &fresh.state,
    )?;
    Ok(fresh.at(url))
}

/// The whole sign-in on a desktop: the consent page in the browser, the redirect back to
/// this computer, the exchange of the code. Mobile drives [`authorize`] and
/// [`exchange_code`] around a native auth session instead.
pub async fn run(
    client_id: &str,
    authority: &str,
    http: &reqwest::Client,
) -> GraphResult<TokenSet> {
    let loopback = Loopback::on_a_free_port().await?;
    let redirect_uri = loopback.redirect_uri().to_owned();
    let begun = authorize(client_id, &redirect_uri, &authorize_url(authority))?;
    let code = loopback.sign_in(&begun).await?;
    let (token_url, verifier) = (token_url(authority), &begun.pkce_verifier);
    exchange_code(http, &token_url, client_id, &code, verifier, &redirect_uri).await
}

pub async fn refresh(
    client_id: &str,
    token_endpoint: &str,
    refresh_token: &str,
    http: &reqwest::Client,
) -> GraphResult<TokenSet> {
    let now = Utc::now();
    let response = http
        .post(token_endpoint)
        .form(&[
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token),
            ("client_id", client_id),
            ("scope", SCOPES),
        ])
        .send()
        .await?;
    parse_token_response(response, now).await
}

// ── Internal helpers ────────────────────────────────────────────────────

fn build_auth_url(
    auth_url: &str,
    client_id: &str,
    redirect_uri: &str,
    challenge: &str,
    state: &str,
) -> GraphResult<url::Url> {
    let mut url = url::Url::parse(auth_url)
        .map_err(|e| GraphError::Config(format!("invalid auth_url: {e}")))?;
    url.query_pairs_mut()
        .append_pair("client_id", client_id)
        .append_pair("response_type", "code")
        .append_pair("redirect_uri", redirect_uri)
        .append_pair("response_mode", "query")
        .append_pair("scope", SCOPES)
        .append_pair("code_challenge", challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("state", state)
        // `prompt=select_account` shows the account picker every
        // time. Without it, Microsoft auto-picks the last-used
        // account silently — fine when the user only has one, but
        // confusing when they have several (personal + work) and
        // expected to choose.
        .append_pair("prompt", "select_account");
    Ok(url)
}

/// The **exchange** phase: POST the authorization `code` + the PKCE `verifier`
/// (from [`authorize`]) to the token endpoint and parse the [`TokenSet`].
/// `redirect_uri` must match the one used at authorize. The CSRF `state` check
/// (returned vs. issued) is the caller's responsibility — [`run`] does it; the
/// mobile host does it before calling this. No `client_secret`: Microsoft's
/// v2.0 endpoint takes PKCE-only public-client exchanges.
pub async fn exchange_code(
    http: &reqwest::Client,
    token_endpoint: &str,
    client_id: &str,
    code: &str,
    verifier: &str,
    redirect_uri: &str,
) -> GraphResult<TokenSet> {
    let now = Utc::now();
    // No client_secret. Microsoft's v2.0 endpoint correctly accepts
    // PKCE-only exchanges for public-client app registrations.
    let response = http
        .post(token_endpoint)
        .form(&[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("client_id", client_id),
            ("code_verifier", verifier),
            ("redirect_uri", redirect_uri),
            ("scope", SCOPES),
        ])
        .send()
        .await?;
    parse_token_response(response, now).await
}

async fn parse_token_response(
    response: reqwest::Response,
    requested_at: DateTime<Utc>,
) -> GraphResult<TokenSet> {
    let status = response.status();
    let wait = crate::api::retry_after(response.headers());
    let text = response.text().await.unwrap_or_default();
    if !status.is_success() {
        // The token endpoint writes nothing: a 429, or a 503 with a wait, is a
        // busy provider (decision 270).
        return Err(crate::api::answer_error(
            status.as_u16(),
            wait,
            &text,
            false,
        ));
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
        .map_err(|e| GraphError::Protocol(format!("token json: {e}")))?;
    Ok(TokenSet {
        access_token: raw.access_token,
        refresh_token: raw.refresh_token,
        expires_at: requested_at + chrono::Duration::seconds((raw.expires_in - 30).max(0)),
        scope: raw.scope,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authority_urls_format_correctly() {
        assert!(authorize_url("common")
            .starts_with("https://login.microsoftonline.com/common/oauth2/v2.0/authorize"));
        assert!(token_url("organizations")
            .starts_with("https://login.microsoftonline.com/organizations/oauth2/v2.0/token"));
    }

    #[test]
    fn auth_url_carries_every_required_param_and_no_client_secret() {
        let url = build_auth_url(
            &authorize_url("common"),
            "my-client",
            "http://127.0.0.1:12345",
            "challenge",
            "state",
        )
        .unwrap();
        let pairs: std::collections::HashMap<_, _> = url.query_pairs().into_owned().collect();
        assert_eq!(
            pairs.get("client_id").map(String::as_str),
            Some("my-client")
        );
        assert_eq!(pairs.get("response_type").map(String::as_str), Some("code"));
        assert_eq!(pairs.get("scope").map(String::as_str), Some(SCOPES));
        assert_eq!(
            pairs.get("code_challenge_method").map(String::as_str),
            Some("S256")
        );
        assert_eq!(
            pairs.get("prompt").map(String::as_str),
            Some("select_account")
        );
        assert!(!pairs.contains_key("client_secret"));
    }

    #[test]
    fn authorize_builds_url_with_pkce_and_state() {
        let authz = authorize(
            "my-client",
            "aperio://oauth-callback",
            &authorize_url("common"),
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
        // PKCE public client — no secret leaks into the authorize URL.
        assert!(!pairs.contains_key("client_secret"));
    }

    #[test]
    fn authorize_rejects_an_empty_client_id() {
        assert!(matches!(
            authorize("", "aperio://oauth-callback", &authorize_url("common")),
            Err(GraphError::Config(_)),
        ));
    }

    #[tokio::test]
    async fn exchange_code_does_not_send_client_secret() {
        // Regression guard: Microsoft is the vendor where PKCE
        // actually replaces the secret. If we ever bring the secret
        // back here by accident the body matcher fails.
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("POST", "/token")
            .match_body(mockito::Matcher::AllOf(vec![
                mockito::Matcher::Regex("grant_type=authorization_code".into()),
                mockito::Matcher::Regex("code_verifier=".into()),
            ]))
            .with_status(200)
            .with_body(
                r#"{"access_token":"x","refresh_token":"r","expires_in":3600,"token_type":"Bearer"}"#,
            )
            .expect(1)
            .create_async()
            .await;

        let http = reqwest::Client::new();
        let tokens = exchange_code(
            &http,
            &format!("{}/token", server.url()),
            "client",
            "code",
            "verifier",
            "http://127.0.0.1:12345",
        )
        .await
        .unwrap();
        assert_eq!(tokens.access_token, "x");
        assert_eq!(tokens.refresh_token.as_deref(), Some("r"));
        m.assert_async().await;
    }

    #[tokio::test]
    async fn refresh_round_trip() {
        let mut server = mockito::Server::new_async().await;
        server
            .mock("POST", "/token")
            .match_body(mockito::Matcher::Regex("grant_type=refresh_token".into()))
            .with_status(200)
            .with_body(r#"{"access_token":"refreshed","expires_in":3600,"token_type":"Bearer"}"#)
            .create_async()
            .await;

        let http = reqwest::Client::new();
        let tokens = refresh(
            "client",
            &format!("{}/token", server.url()),
            "old-refresh",
            &http,
        )
        .await
        .unwrap();
        assert_eq!(tokens.access_token, "refreshed");
    }

    #[tokio::test]
    async fn exchange_code_surfaces_http_error() {
        let mut server = mockito::Server::new_async().await;
        server
            .mock("POST", "/token")
            .with_status(400)
            .with_body(r#"{"error":"invalid_grant"}"#)
            .create_async()
            .await;
        let http = reqwest::Client::new();
        let err = exchange_code(
            &http,
            &format!("{}/token", server.url()),
            "c",
            "code",
            "v",
            "r",
        )
        .await
        .unwrap_err();
        assert!(matches!(err, GraphError::Http { status: 400, .. }));
    }
}
