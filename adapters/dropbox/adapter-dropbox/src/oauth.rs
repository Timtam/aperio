//! OAuth 2.0 PKCE flow for Dropbox's desktop-app model.
//!
//! The browser's part is [`oauth_loopback`]'s, as it is
//! Google's. Differences to Google worth noting:
//!
//! - Dropbox supports two app types: **public** apps (PKCE
//!   only, no client_secret) and **confidential** apps
//!   (client_secret required). The adapter accepts both; an
//!   empty `client_secret` means "this is a public app".
//! - Dropbox requires `token_access_type=offline` to issue a
//!   refresh token (analogous to Google's `access_type=offline`).
//! - Dropbox doesn't have a `prompt=consent` analogue; the
//!   refresh token comes back on every successful authorise as
//!   long as the offline scope was requested.
//!
//! Refresh uses `grant_type=refresh_token` against the same
//! token endpoint. The refresh token is long-lived (no
//! published expiry on Dropbox's side; effectively until the
//! user revokes the app's access) and gets stored next to the
//! access token in the platform keychain by the command layer.

use chrono::{DateTime, Utc};
use oauth_loopback::{AuthorizeResponse, Fresh, Loopback};
use serde::{Deserialize, Serialize};

use crate::error::{DropboxError, DropboxResult};

pub const DROPBOX_AUTH_URL: &str = "https://www.dropbox.com/oauth2/authorize";
pub const DROPBOX_TOKEN_URL: &str = "https://api.dropboxapi.com/oauth2/token";

/// Bundle of tokens we get back from Dropbox's `/oauth2/token`
/// endpoint plus the moment we expect the access token to
/// expire. `refresh_token` is optional because re-auths may
/// omit it (the caller is expected to preserve the previously
/// stored one in that case).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenSet {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_at: DateTime<Utc>,
}

/// The host-drivable **authorize** phase: build the consent URL + the PKCE
/// verifier + the CSRF `state`. Pure (no I/O) — the CALLER opens the URL and
/// captures the redirect: the desktop loopback (via [`run`]) or, on mobile, a
/// native auth session. The caller then hands `code` + the returned `state` +
/// this `pkce_verifier` to [`exchange_code`]. `redirect_uri` is caller-supplied
/// (`http://127.0.0.1:{port}` for the loopback, `aperio://oauth-callback` for a
/// native session) and MUST match the one used at exchange.
pub fn authorize(
    client_id: &str,
    redirect_uri: &str,
    auth_url: &str,
) -> DropboxResult<AuthorizeResponse> {
    if client_id.trim().is_empty() {
        return Err(DropboxError::Config("client_id must not be empty".into()));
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
///
/// `client_secret` may be empty: Dropbox's PKCE-only public apps have none.
pub async fn run(
    client_id: &str,
    client_secret: &str,
    http: &reqwest::Client,
) -> DropboxResult<TokenSet> {
    let loopback = Loopback::on_a_free_port().await?;
    let redirect_uri = loopback.redirect_uri().to_owned();
    let begun = authorize(client_id, &redirect_uri, DROPBOX_AUTH_URL)?;
    let code = loopback.sign_in(&begun).await?;
    exchange_code(
        http,
        DROPBOX_TOKEN_URL,
        client_id,
        client_secret,
        &code,
        &begun.pkce_verifier,
        &redirect_uri,
    )
    .await
}

/// Use a refresh token to mint a fresh access token. Called by
/// the API layer when the cached token is about to expire or
/// the API responds 401.
///
/// Returns a fresh [`TokenSet`]; `refresh_token` may be `None`
/// (Dropbox's policy is to keep reusing the old one). Callers
/// preserve the previously stored refresh token if the response
/// omits it.
pub async fn refresh(
    client_id: &str,
    client_secret: &str,
    refresh_token: &str,
    http: &reqwest::Client,
) -> DropboxResult<TokenSet> {
    let now = Utc::now();
    let mut pairs = vec![
        ("grant_type", "refresh_token"),
        ("refresh_token", refresh_token),
        ("client_id", client_id),
    ];
    if !client_secret.is_empty() {
        pairs.push(("client_secret", client_secret));
    }
    let response = http.post(DROPBOX_TOKEN_URL).form(&pairs).send().await?;
    parse_token_response(response, now).await
}

// ── Internal helpers ─────────────────────────────────────────────

fn build_auth_url(
    auth_url: &str,
    client_id: &str,
    redirect_uri: &str,
    challenge: &str,
    state: &str,
) -> DropboxResult<url::Url> {
    let mut url = url::Url::parse(auth_url)
        .map_err(|e| DropboxError::Config(format!("invalid auth_url: {e}")))?;
    url.query_pairs_mut()
        .append_pair("client_id", client_id)
        .append_pair("redirect_uri", redirect_uri)
        .append_pair("response_type", "code")
        .append_pair("code_challenge", challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("state", state)
        // `token_access_type=offline` makes Dropbox issue a
        // refresh token. Without this, only an access token
        // comes back and the adapter can't keep the
        // connection alive past 4 hours.
        .append_pair("token_access_type", "offline");
    Ok(url)
}

/// The **exchange** phase: POST the authorization `code` + the PKCE `verifier`
/// (from [`authorize`]) to the token endpoint and parse the [`TokenSet`].
/// `redirect_uri` must match the one used at authorize; the caller validates the
/// CSRF `state` (returned vs. issued) before calling. `client_secret` may be
/// empty (Dropbox's PKCE-only public-app model).
pub async fn exchange_code(
    http: &reqwest::Client,
    token_url: &str,
    client_id: &str,
    client_secret: &str,
    code: &str,
    verifier: &str,
    redirect_uri: &str,
) -> DropboxResult<TokenSet> {
    let now = Utc::now();
    let mut pairs = vec![
        ("grant_type", "authorization_code"),
        ("code", code),
        ("client_id", client_id),
        ("code_verifier", verifier),
        ("redirect_uri", redirect_uri),
    ];
    if !client_secret.is_empty() {
        pairs.push(("client_secret", client_secret));
    }
    let response = http.post(token_url).form(&pairs).send().await?;
    parse_token_response(response, now).await
}

async fn parse_token_response(
    response: reqwest::Response,
    requested_at: DateTime<Utc>,
) -> DropboxResult<TokenSet> {
    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(DropboxError::Http {
            status: status.as_u16(),
            message: text.chars().take(300).collect(),
        });
    }

    #[derive(Deserialize)]
    struct Raw {
        access_token: String,
        #[serde(default)]
        refresh_token: Option<String>,
        #[serde(default = "default_expires_in")]
        expires_in: i64,
    }
    /// Dropbox's contract: tokens last 4 hours by default;
    /// callers that don't see `expires_in` in the response
    /// should assume a conservative fallback. 14400 = 4h.
    fn default_expires_in() -> i64 {
        14_400
    }
    let raw: Raw = serde_json::from_str(&text)
        .map_err(|e| DropboxError::Protocol(format!("token json: {e}")))?;
    Ok(TokenSet {
        access_token: raw.access_token,
        refresh_token: raw.refresh_token,
        // 30 s safety margin so the adapter refreshes a little
        // before the strict expiry, saving a wasted 401.
        expires_at: requested_at + chrono::Duration::seconds((raw.expires_in - 30).max(0)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_auth_url_threads_every_parameter() {
        let url = build_auth_url(
            "https://example.com/auth",
            "client-x",
            "http://127.0.0.1:1234",
            "challenge-x",
            "state-x",
        )
        .unwrap();
        let s = url.to_string();
        assert!(s.contains("client_id=client-x"));
        assert!(s.contains("redirect_uri=http%3A%2F%2F127.0.0.1%3A1234"));
        assert!(s.contains("response_type=code"));
        assert!(s.contains("code_challenge=challenge-x"));
        assert!(s.contains("code_challenge_method=S256"));
        assert!(s.contains("state=state-x"));
        assert!(s.contains("token_access_type=offline"));
    }

    #[test]
    fn authorize_builds_url_with_pkce_and_state() {
        let authz = authorize("client-x", "aperio://oauth-callback", DROPBOX_AUTH_URL).unwrap();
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
            authorize("", "aperio://oauth-callback", DROPBOX_AUTH_URL),
            Err(DropboxError::Config(_)),
        ));
    }
}
