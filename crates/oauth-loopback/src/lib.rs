//! The browser sign-in of an OAuth provider, as far as it is the same for all of them:
//! what a sign-in is made of (PKCE, RFC 7636, and the `state` against somebody else's
//! redirect) and, on a desktop, the listener on this computer that the browser is sent
//! back to (RFC 8252 §7.3).
//!
//! What a provider does its own way stays in its adapter: its addresses, its scopes, what
//! else its consent page is asked for, and how a code is exchanged for tokens.
//!
//! `oauth2`, the crate, would pull in reqwest with `native-tls` and so OpenSSL on Linux.
//! This is all that is needed of it.

use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

use base64::Engine;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::Instant;
use tracing::{debug, warn};

/// How long the user has for the provider's pages. Unused codes lapse after a similar
/// time, and the port is held as long.
const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(300);
/// How long one connection may take to say what it wants. The one that matters is a
/// browser's redirect, which arrives complete.
const PER_CONNECTION_TIMEOUT: Duration = Duration::from_millis(if cfg!(test) { 300 } else { 5000 });
/// The most that is read of one request's line and headers.
const MAX_REQUEST_BYTES: u64 = 16 * 1024;

/// What a sign-in begins with. The host keeps `pkce_verifier` and `state` for the exchange
/// of the code; the adapter keeps nothing between the two.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthorizeResponse {
    /// The provider's consent page.
    pub authorize_url: String,
    pub pkce_verifier: String,
    pub state: String,
}

/// The random part of one sign-in.
pub struct Fresh {
    /// Goes with the code when it is exchanged.
    pub verifier: String,
    /// Goes to the consent page: the verifier's hash (`S256`).
    pub challenge: String,
    /// Comes back with the redirect.
    pub state: String,
}

impl Fresh {
    pub fn generate() -> Self {
        let mut bytes = [0u8; 32];
        rand::thread_rng().fill_bytes(&mut bytes);
        let encode = |bytes: &[u8]| base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes);
        let verifier = encode(&bytes);
        let challenge = encode(&Sha256::digest(verifier.as_bytes()));
        let mut bytes = [0u8; 16];
        rand::thread_rng().fill_bytes(&mut bytes);
        Self {
            verifier,
            challenge,
            state: hex::encode(bytes),
        }
    }

    /// The start of a sign-in at `authorize_url`, which was built with the challenge and
    /// the state.
    pub fn at(self, authorize_url: impl Into<String>) -> AuthorizeResponse {
        AuthorizeResponse {
            authorize_url: authorize_url.into(),
            pkce_verifier: self.verifier,
            state: self.state,
        }
    }
}

/// Why a sign-in brought no code.
#[derive(Debug, thiserror::Error)]
pub enum SignInError {
    #[error("the sign-in was not completed in time")]
    TimedOut,
    /// The provider's word for it, and its sentence where it sent one.
    #[error("{0}")]
    Denied(String),
    #[error("the redirect carries another state than was issued; it is not of this sign-in")]
    OtherSignIn,
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

/// The listener on this computer that the provider sends the browser back to.
pub struct Loopback {
    listener: TcpListener,
    path: &'static str,
    redirect_uri: String,
}

impl Loopback {
    /// On whatever port is free, for a provider that takes any port of 127.0.0.1.
    pub async fn on_a_free_port() -> std::io::Result<Self> {
        let listener = Self::bind(0).await?;
        let port = listener.local_addr()?.port();
        Ok(Self {
            listener,
            path: "/",
            redirect_uri: format!("http://127.0.0.1:{port}"),
        })
    }

    /// On the one address a provider has registered: `path` begins with a slash.
    pub async fn on(port: u16, path: &'static str) -> std::io::Result<Self> {
        Ok(Self {
            listener: Self::bind(port).await?,
            path,
            redirect_uri: format!("http://127.0.0.1:{port}{path}"),
        })
    }

    /// Only on 127.0.0.1, as an address: `localhost` is a name, and a browser may resolve
    /// it to another listener than this one.
    async fn bind(port: u16) -> std::io::Result<TcpListener> {
        TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, port))).await
    }

    /// Where the provider is to send the browser. The exchange of the code names it again,
    /// letter for letter.
    pub fn redirect_uri(&self) -> &str {
        &self.redirect_uri
    }

    /// Open the browser at the consent page of `begun` and wait for the code.
    pub async fn sign_in(self, begun: &AuthorizeResponse) -> Result<String, SignInError> {
        debug!(url = %begun.authorize_url, "opening the consent page");
        if let Err(err) = open::that(begun.authorize_url.as_str()) {
            warn!(
                ?err,
                "no browser could be opened; the address must be opened by hand"
            );
        }
        self.code(&begun.state).await
    }

    /// Wait for the redirect that answers `state`.
    ///
    /// Others may come to the port as well: a browser that asks for an icon or loads
    /// ahead, a security program that looks what is there. One that asks for something
    /// else is told so; one that says nothing in time, breaks off or speaks something else
    /// is let go. None of them ends the sign-in.
    async fn code(self, state: &str) -> Result<String, SignInError> {
        let deadline = Instant::now() + SIGN_IN_TIMEOUT;
        loop {
            let accepted = tokio::time::timeout_at(deadline, self.listener.accept()).await;
            let (socket, peer) = accepted.map_err(|_| SignInError::TimedOut)??;
            let until = deadline.min(Instant::now() + PER_CONNECTION_TIMEOUT);
            let mut reader = BufReader::new(socket);
            let line = match tokio::time::timeout_at(until, read_request(&mut reader)).await {
                Ok(Ok(line)) => line,
                Ok(Err(err)) => {
                    debug!(%peer, ?err, "a connection could not be read; ignoring it");
                    continue;
                }
                Err(_) => {
                    debug!(%peer, "a connection sent nothing in time; ignoring it");
                    continue;
                }
            };
            let target = line.split_whitespace().nth(1).unwrap_or_default();
            let Some(answer) = self.answer_in(target) else {
                debug!(%peer, "a request for something else; ignoring it");
                respond(reader, until, "404 Not Found", NOT_FOUND).await;
                continue;
            };
            // The page speaks of the redirect alone: whether the sign-in holds shows only
            // once the code was exchanged.
            let page = if answer.is_ok() { RECEIVED } else { FAILED };
            respond(reader, until, "200 OK", page).await;
            let (code, returned) = answer.map_err(SignInError::Denied)?;
            if returned.as_deref() != Some(state) {
                return Err(SignInError::OtherSignIn);
            }
            return Ok(code);
        }
    }

    /// What the provider answers in a request for `target`: the code and the state, or
    /// that it denies the sign-in and why. `None` where it is no redirect of a provider.
    fn answer_in(&self, target: &str) -> Option<Result<(String, Option<String>), String>> {
        let asked = target.starts_with('/');
        let asked = asked.then(|| url::Url::parse(&format!("http://127.0.0.1{target}")));
        let asked = asked?.ok().filter(|asked| asked.path() == self.path)?;
        let mut said: HashMap<String, String> = asked.query_pairs().into_owned().collect();
        if let Some(error) = said.get("error") {
            let word = printable(error);
            let sentence = said.get("error_description").map(|said| printable(said));
            return Some(Err(match sentence {
                Some(sentence) if !sentence.is_empty() => format!("{word} — {sentence}"),
                _ => word,
            }));
        }
        let code = said.remove("code")?;
        Some(Ok((code, said.remove("state"))))
    }
}

/// What came over the port, which anybody on this computer can reach, for a message: cut
/// short and without control characters.
fn printable(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).take(200).collect()
}

/// The request's first line. Its headers are read as well, as the browser would otherwise
/// see the connection break off.
async fn read_request(reader: &mut BufReader<TcpStream>) -> std::io::Result<String> {
    let mut request = reader.take(MAX_REQUEST_BYTES);
    let mut line = String::new();
    request.read_line(&mut line).await?;
    let mut header = String::new();
    while request.read_line(&mut header).await? > 0 && !header.trim_end().is_empty() {
        header.clear();
    }
    Ok(line)
}

async fn respond(reader: BufReader<TcpStream>, until: Instant, status: &str, body: &str) {
    let page = format!(
        "<!doctype html><html lang=\"de\"><head><meta charset=\"utf-8\"><title>Aperio</title>\
         </head><body style=\"font-family:sans-serif;padding:2rem\">{body}</body></html>"
    );
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{page}",
        page.len(),
    );
    let mut socket = reader.into_inner();
    let send = async {
        socket.write_all(response.as_bytes()).await?;
        socket.shutdown().await
    };
    // Whoever does not take the answer goes without.
    let _ = tokio::time::timeout_at(until, send).await;
}

const RECEIVED: &str = "<h1>Anmeldung empfangen</h1><p>Du kannst diesen Tab schließen. \
     Aperio schließt die Verbindung ab.</p>";
const FAILED: &str = "<h1>Verbindung fehlgeschlagen</h1><p>Du kannst diesen Tab schließen und \
     es in Aperio erneut versuchen.</p>";
const NOT_FOUND: &str = "<p>Diese Adresse gehört nicht zur Anmeldung.</p>";

#[cfg(test)]
mod tests;
