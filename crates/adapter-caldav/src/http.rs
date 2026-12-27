//! Shared HTTP send helper — one retry on transient connection failures.
//!
//! iCloud's CalDAV hosts (`pXX-caldav.icloud.com`) close idle keep-alive
//! connections well below reqwest's default 90 s pool-idle window. A
//! request that rides such a dead pooled socket fails with reqwest's
//! "error sending request" — a connection-level failure *before* any
//! HTTP response exists. One replay on a fresh connection is safe for the
//! writes we send: each leaves the server in the same state when it lands
//! twice (a PUT of the same body, a DELETE, a free-busy query). The shorter
//! `pool_idle_timeout` on the shared clients (see `CaldavAdapter::new`)
//! makes the stale-socket case rare; this retry heals the rest (including
//! genuine one-off network blips).
//!
//! But the same error also comes from a connection that died AFTER the
//! request went out and before the answer came back, and then the server may
//! have processed the first attempt. The replay's ANSWER then describes that
//! attempt, not the replay: a guarded write gets 412 (its ETag is gone), a
//! delete gets 404, a MKCALENDAR gets 405 (the collection exists).
//! Every write is sent with [`SendRetrying::send_write`], which says whether
//! the first attempt may have reached the server — not after a connect
//! failure, which never sent anything — and reads such a replay's failed
//! answer the one way ([`WriteAnswer::settled`]): it may have been saved. A
//! caller's own reading of a replay's answer goes first: a replayed 404 on a
//! delete is gone, a 405 on a MKCALENDAR is a collection that exists, a 412
//! on a create guarded by `If-None-Match` is the first attempt's resource
//! where Aperio named it (a minted UID, or the fresh `{uuid}.ics` of a kept
//! UID that is no plain name); where a kept UID names it, the 412 is
//! `uid-taken`, replay or not.
//!
//! Deliberately NOT retried: timeouts (the server may be mid-processing
//! — replaying a write could double-apply it), redirect-policy errors,
//! and anything after response bytes started flowing.

use reqwest::{header::ETAG, RequestBuilder, Response};

use crate::error::{CaldavError, CaldavResult};

/// True for connection-level failures before any response arrived: connect
/// errors and send-phase errors (a stale pooled socket, a connection reset
/// while sending or before the answer). The server may still have processed
/// the request; see the module doc and [`first_attempt_may_have_landed`].
pub(crate) fn is_transient_send_error(err: &reqwest::Error) -> bool {
    if err.is_timeout() || err.is_redirect() || err.is_status() || err.is_body() || err.is_decode()
    {
        return false;
    }
    err.is_connect() || err.is_request()
}

/// Whether a request that failed with this transient error may still have
/// reached the server. A connect failure sent nothing; any later failure may
/// have come after the server read the request.
pub(crate) fn first_attempt_may_have_landed(err: &reqwest::Error) -> bool {
    !err.is_connect()
}

/// `send()` with a single retry on a transient connection failure. A replay
/// that could not even connect says [`CaldavError::Unreached`] only where the
/// first attempt could not either: otherwise that one may have landed.
pub(crate) trait SendRetrying {
    async fn send_retrying(self) -> CaldavResult<Response>;
    /// As `send_retrying`, and whether the answer is a replay's whose first
    /// attempt may have reached the server (see the module doc): then the
    /// answer may describe that attempt rather than the replay.
    async fn send_retrying_marked(self) -> CaldavResult<(Response, bool)>;
    /// A write, sent as [`Self::send_retrying_marked`] sends it, with its
    /// answer to read through [`WriteAnswer::settled`].
    async fn send_write(self) -> CaldavResult<WriteAnswer>;
}

/// A write's answer, and whether it is a replay's whose first attempt may
/// have reached the server.
pub(crate) struct WriteAnswer {
    pub(crate) response: Response,
    pub(crate) replayed: bool,
}

impl WriteAnswer {
    /// The answer as every write reads it, once the caller's own reading of a
    /// replay went first. A replay whose first attempt may have landed and
    /// that was answered with any failure is unsure: the answer may be about
    /// the first attempt — a 412 because its new ETag refuses the replay, a
    /// 429 or a 507 because it was taken (critique P24). Read as a refusal, a
    /// caller would undo around a write that went through: splitting a series
    /// deleted its new part while the old part was already cut short
    /// (decision 144), and a busy answer would say nothing was changed. `what`
    /// names the resource for the log and the message.
    pub(crate) async fn settled(self, what: &str) -> CaldavResult<Response> {
        if !self.replayed || self.response.status().is_success() {
            return Ok(self.response);
        }
        // The answer itself is kept for the log: it may be the first attempt's,
        // or a refusal the replay met on its own.
        let status = self.response.status().as_u16();
        let body = self.response.text().await.unwrap_or_default();
        tracing::warn!(
            resource = what,
            status,
            body = %body.chars().take(200).collect::<String>(),
            "a replayed write was answered with a failure; the first attempt may have been saved",
        );
        Err(CaldavError::Network(format!(
            "the connection to '{what}' broke after the change was sent \
             (the replay was answered HTTP {status}); it may have been saved"
        )))
    }
}

impl SendRetrying for RequestBuilder {
    async fn send_retrying(self) -> CaldavResult<Response> {
        self.send_retrying_marked()
            .await
            .map(|(response, _)| response)
    }

    async fn send_retrying_marked(self) -> CaldavResult<(Response, bool)> {
        // `try_clone` is `None` only for streaming bodies; every CalDAV
        // request carries a string/no body. A non-clonable request just
        // skips the retry and surfaces the original error.
        let retry = self.try_clone();
        let sent = match self.send().await {
            Err(err) if is_transient_send_error(&err) => match retry {
                Some(builder) => {
                    let landed = first_attempt_may_have_landed(&err);
                    match builder.send().await {
                        Ok(response) => Ok((response, landed)),
                        Err(again) if landed => Err(CaldavError::from(again).after_a_sent_step()),
                        Err(again) => Err(again.into()),
                    }
                }
                None => Err(err.into()),
            },
            Err(err) => Err(err.into()),
            Ok(response) => Ok((response, false)),
        };
        if let Ok((response, _)) = &sent {
            log_busy_answer(response);
        }
        sent
    }

    async fn send_write(self) -> CaldavResult<WriteAnswer> {
        self.send_retrying_marked()
            .await
            .map(|(response, replayed)| WriteAnswer { response, replayed })
    }
}

/// One line in the normal log for an answer that asks to slow down — 429, or
/// 503 with `Retry-After` — with the wait the server names: the sentences
/// never say how long (decision 278), the log does. A replay's answer is
/// logged too; whether its wait goes with the error is for the caller
/// ([`busy_answer`]).
fn log_busy_answer(response: &Response) {
    let status = response.status();
    let retry_after = response
        .headers()
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|v| v.to_str().ok());
    if status == reqwest::StatusCode::TOO_MANY_REQUESTS
        || (status == reqwest::StatusCode::SERVICE_UNAVAILABLE && retry_after.is_some())
    {
        tracing::info!(
            status = status.as_u16(),
            retry_after,
            "the CalDAV server asks to slow down"
        );
    }
}

/// The wait an answer's `Retry-After` names, in seconds or as an HTTP date
/// measured against the device clock (`cal_core::retry_after`): `None` where
/// it names none Aperio can keep — zero, a time past, a value that reads as
/// neither.
fn named_wait(response: &Response) -> Option<std::time::Duration> {
    response
        .headers()
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| cal_core::retry_after(v, chrono::Utc::now()))
}

/// The ETag the answer to a write names, where it went through.
pub(crate) fn expect_write(response: &reqwest::Response) -> CaldavResult<Option<String>> {
    let status = response.status();
    if let Some(busy) = busy_answer(response) {
        return Err(busy);
    }
    if !status.is_success() {
        return Err(CaldavError::Http {
            status: status.as_u16(),
            message: status.canonical_reason().unwrap_or("").to_string(),
        });
    }
    Ok(response
        .headers()
        .get(ETAG)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string()))
}

/// A 429, which did nothing (decision 270): a busy server, with the wait its
/// `Retry-After` names. Only for an answer that is the request's own — a
/// read's, or a write's once settled: a replayed write's failed answer may
/// be about a first attempt that landed and reads as unsure
/// ([`WriteAnswer::settled`]) before it gets here.
pub(crate) fn busy_answer(response: &Response) -> Option<CaldavError> {
    (response.status() == reqwest::StatusCode::TOO_MANY_REQUESTS).then(|| CaldavError::Busy {
        detail: cal_core::BusyDetail::TooManyRequests,
        retry_after: named_wait(response),
    })
}

/// The error for a read's failed answer — a GET, a PROPFIND, a REPORT, or a
/// free/busy POST, all of which write nothing: a 429, or a 503 with
/// `Retry-After` (any value), is a busy server with the wait it names
/// (decision 270; a write answered 503 may have been carried out, so writes
/// never come here), anything else its status.
pub(crate) async fn read_failure(response: Response) -> CaldavError {
    if let Some(busy) = busy_answer(&response) {
        return busy;
    }
    let status = response.status();
    if status == reqwest::StatusCode::SERVICE_UNAVAILABLE
        && response
            .headers()
            .contains_key(reqwest::header::RETRY_AFTER)
    {
        return CaldavError::Busy {
            detail: cal_core::BusyDetail::Unavailable,
            retry_after: named_wait(&response),
        };
    }
    status_failure(response).await
}

/// The error for a write's failed answer once settled: a 429 is a busy
/// server with the wait it names ([`busy_answer`]); anything else is its
/// status. A 503 stays its status, with or without `Retry-After`: a write
/// answered so may have been carried out (P23).
pub(crate) async fn write_failure(response: Response) -> CaldavError {
    if let Some(busy) = busy_answer(&response) {
        return busy;
    }
    status_failure(response).await
}

/// A failed answer as its status, with the start of the server's text or,
/// where it sent none, the status's reason.
async fn status_failure(response: Response) -> CaldavError {
    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    CaldavError::Http {
        status: status.as_u16(),
        message: if text.is_empty() {
            status.canonical_reason().unwrap_or("").to_string()
        } else {
            text.chars().take(200).collect()
        },
    }
}

/// A server whose first connection reads the request and dies without an
/// answer, and whose second answers the replay with `reply`. Returns its
/// base URL.
#[cfg(test)]
pub(crate) async fn first_attempt_lost_then(reply: &'static [u8]) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        if let Ok((mut sock, _)) = listener.accept().await {
            let mut buf = [0u8; 4096];
            let _ = sock.read(&mut buf).await;
            drop(sock);
        }
        if let Ok((mut sock, _)) = listener.accept().await {
            let mut buf = [0u8; 4096];
            let _ = sock.read(&mut buf).await;
            let _ = sock.write_all(reply).await;
            let _ = sock.shutdown().await;
        }
    });
    base
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    /// Spawn a raw TCP server. For each accepted connection it runs the
    /// next entry of `behaviours`: `None` ⇒ drop the socket immediately
    /// (the stale-keep-alive shape: connect succeeds, then the request
    /// hits a dead socket), `Some(response)` ⇒ read the request and
    /// write the raw HTTP response. Returns (url, connection counter).
    async fn spawn_server(behaviours: Vec<Option<&'static str>>) -> (String, Arc<AtomicUsize>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let connections = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&connections);
        tokio::spawn(async move {
            for behaviour in behaviours {
                let (mut sock, _) = match listener.accept().await {
                    Ok(pair) => pair,
                    Err(_) => return,
                };
                counter.fetch_add(1, Ordering::SeqCst);
                match behaviour {
                    None => drop(sock),
                    Some(response) => {
                        let mut buf = [0u8; 2048];
                        let _ = sock.read(&mut buf).await;
                        let _ = sock.write_all(response.as_bytes()).await;
                        let _ = sock.shutdown().await;
                    }
                }
            }
        });
        (url, connections)
    }

    const OK: &str = "HTTP/1.1 200 OK\r\ncontent-length: 0\r\n\r\n";
    const SERVER_ERROR: &str = "HTTP/1.1 500 Internal Server Error\r\ncontent-length: 0\r\n\r\n";

    #[tokio::test]
    async fn retries_once_when_the_connection_dies_before_a_response() {
        // First connection dies mid-send (the stale-pool shape); the
        // retry lands on a healthy one.
        let (url, connections) = spawn_server(vec![None, Some(OK)]).await;
        let response = reqwest::Client::new()
            .get(&url)
            .send_retrying()
            .await
            .expect("retry should succeed");
        assert_eq!(response.status(), 200);
        assert_eq!(connections.load(Ordering::SeqCst), 2, "exactly one retry");
    }

    /// A connect failure sent nothing: the replay's answer is its own. A
    /// connection that died after it was accepted may have carried the
    /// request: the replay's answer may be about the first attempt.
    #[tokio::test]
    async fn only_a_request_that_went_out_may_have_landed() {
        // Not a port just let go: the next test may be listening there.
        let url = "http://127.0.0.1:1/";
        let refused = reqwest::Client::new().get(url).send().await.unwrap_err();
        assert!(is_transient_send_error(&refused), "{refused:?}");
        assert!(!first_attempt_may_have_landed(&refused), "{refused:?}");

        let (url, _) = spawn_server(vec![None]).await;
        let dropped = reqwest::Client::new().get(&url).send().await.unwrap_err();
        assert!(is_transient_send_error(&dropped), "{dropped:?}");
        assert!(first_attempt_may_have_landed(&dropped), "{dropped:?}");
    }

    #[tokio::test]
    async fn gives_up_after_one_retry() {
        // Both attempts die → the error surfaces; no endless loop.
        let (url, connections) = spawn_server(vec![None, None]).await;
        let err = reqwest::Client::new()
            .get(&url)
            .send_retrying()
            .await
            .expect_err("two dead connections must fail");
        assert!(matches!(err, CaldavError::Network(_)), "{err:?}");
        assert_eq!(connections.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn does_not_retry_an_http_error_status() {
        // A 500 is a real server answer — it must pass through untouched
        // (status handling is the caller's business), with NO replay.
        let (url, connections) = spawn_server(vec![Some(SERVER_ERROR), Some(OK)]).await;
        let response = reqwest::Client::new()
            .get(&url)
            .send_retrying()
            .await
            .expect("a status response is not a send error");
        assert_eq!(response.status(), 500);
        assert_eq!(connections.load(Ordering::SeqCst), 1, "no retry on 5xx");
    }

    /// A write is said never to have been sent only where no attempt was: a
    /// replay that finds the server gone leaves the first one, which went out,
    /// as unsure as it was.
    #[tokio::test]
    async fn only_a_write_no_attempt_of_which_went_out_is_unreached() {
        let put = |url: &str| reqwest::Client::new().put(url).body("x").send_write();
        let never = put("http://127.0.0.1:1/")
            .await
            .err()
            .expect("nobody listens");
        assert!(matches!(never, CaldavError::Unreached(_)), "{never:?}");

        // The listener takes one connection, reads the request, then closes
        // itself before the connection: the replay finds nobody.
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 2048];
            let _ = sock.read(&mut buf).await;
            drop(listener);
            drop(sock);
        });
        let unsure = put(&url).await.err().expect("nobody answers");
        assert!(matches!(unsure, CaldavError::Network(_)), "{unsure:?}");
    }
}
