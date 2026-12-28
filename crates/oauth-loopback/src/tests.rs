use tokio::task::JoinHandle;

use super::*;

/// RFC 7636 §4.1 and §4.2: 43 characters, and the hash of them, not of the random bytes.
#[test]
fn the_challenge_is_the_hash_of_the_verifier() {
    let (one, other) = (Fresh::generate(), Fresh::generate());
    assert_eq!((one.verifier.len(), one.challenge.len()), (43, 43));
    let url_safe = |text: &str| !text.contains(['+', '/', '=']);
    assert!(url_safe(&one.verifier) && url_safe(&one.challenge));
    let hash = Sha256::digest(one.verifier.as_bytes());
    let hash = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(hash);
    assert_eq!(one.challenge, hash);
    assert_eq!(one.state.len(), 32);
    assert!(one.state.chars().all(|c| c.is_ascii_hexdigit()));
    assert_ne!(one.verifier, other.verifier);
    assert_ne!(one.state, other.state);
}

type Waiting = JoinHandle<Result<String, SignInError>>;

/// A sign-in that waits for the redirect with the state "ours", and its port.
async fn waiting() -> (u16, Waiting) {
    let loopback = Loopback::on_a_free_port().await.unwrap();
    let port = loopback.listener.local_addr().unwrap().port();
    assert_eq!(loopback.redirect_uri(), format!("http://127.0.0.1:{port}"));
    (port, tokio::spawn(loopback.code("ours")))
}

/// Say `sent` to the port and read the whole answer.
async fn tell(port: u16, sent: &[u8]) -> String {
    let mut socket = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    socket.write_all(sent).await.unwrap();
    let mut answer = Vec::new();
    // It may be hung up on.
    let _ = socket.read_to_end(&mut answer).await;
    String::from_utf8(answer).unwrap()
}

async fn get(port: u16, target: &str) -> String {
    let request = format!("GET {target} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
    tell(port, request.as_bytes()).await
}

#[tokio::test]
async fn the_redirect_brings_the_code() {
    let (port, sign_in) = waiting().await;
    let page = get(port, "/?code=a%2Fb&state=ours").await;
    assert!(page.starts_with("HTTP/1.1 200 OK\r\n"), "{page}");
    assert!(page.contains("Anmeldung empfangen"), "{page}");
    assert_eq!(sign_in.await.unwrap().unwrap(), "a/b");
}

/// Whoever else comes to the port does not end the sign-in, nor does one that holds its
/// connection open and says nothing.
#[tokio::test]
async fn others_at_the_port_do_not_end_the_sign_in() {
    let (port, sign_in) = waiting().await;
    for other in [
        "/favicon.ico?code=no&state=ours",
        "/",
        "/?state=ours",
        "nonsense",
    ] {
        let page = get(port, other).await;
        assert!(page.starts_with("HTTP/1.1 404 Not Found\r\n"), "{page}");
    }
    // TLS, spoken to a port without it.
    assert_eq!(tell(port, b"\x16\x03\x01\xff\xfe\n\r\n").await, "");
    drop(TcpStream::connect(("127.0.0.1", port)).await.unwrap());
    let silent = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    get(port, "/?code=yes&state=ours").await;
    assert_eq!(sign_in.await.unwrap().unwrap(), "yes");
    drop(silent);
}

/// Headers without an end are read up to a limit.
#[tokio::test]
async fn a_long_request_is_cut_off() {
    let (port, sign_in) = waiting().await;
    let endless = "X-Long: 1\r\n".repeat(MAX_REQUEST_BYTES as usize);
    let mut socket = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    // The other end may hang up before all of it is written.
    let _ = socket.write_all(b"GET /other HTTP/1.1\r\n").await;
    let _ = socket.write_all(endless.as_bytes()).await;
    get(port, "/?code=yes&state=ours").await;
    assert_eq!(sign_in.await.unwrap().unwrap(), "yes");
}

#[tokio::test]
async fn a_denied_sign_in_ends_and_so_does_one_of_somebody_else() {
    let long = "x".repeat(500);
    let cut = format!("access_denied — {}", "x".repeat(200));
    for (target, expected) in [
        ("/?error=access_denied".into(), "access_denied"),
        (
            "/?error=access%0D%0A_denied&error_description=Not%20today&state=ours".into(),
            "access_denied — Not today",
        ),
        (
            format!("/?error=access_denied&error_description={long}"),
            cut.as_str(),
        ),
    ] {
        let (port, sign_in) = waiting().await;
        let page = get(port, &target).await;
        assert!(page.contains("Verbindung fehlgeschlagen"), "{page}");
        let err = sign_in.await.unwrap().unwrap_err();
        assert_eq!(err.to_string(), expected, "{target}");
    }
    for target in ["/?code=c&state=theirs", "/?code=c"] {
        let (port, sign_in) = waiting().await;
        get(port, target).await;
        let err = sign_in.await.unwrap().unwrap_err();
        assert!(matches!(err, SignInError::OtherSignIn), "{err}");
    }
}

/// Nobody comes back from the browser.
#[tokio::test(start_paused = true)]
async fn it_does_not_wait_forever() {
    let (_, sign_in) = waiting().await;
    let err = sign_in.await.unwrap().unwrap_err();
    assert!(matches!(err, SignInError::TimedOut), "{err}");
}

/// A provider that knows one address only: the port and the path are its own, and a port
/// that is taken is said.
#[tokio::test]
async fn one_address_is_as_it_was_registered() {
    let free = Loopback::on_a_free_port().await.unwrap();
    let port = free.listener.local_addr().unwrap().port();
    let taken = Loopback::on(port, "/oauth/x").await.err().unwrap();
    assert_eq!(taken.kind(), std::io::ErrorKind::AddrInUse);
    drop(free);
    let loopback = Loopback::on(port, "/oauth/x").await.unwrap();
    let uri = format!("http://127.0.0.1:{port}/oauth/x");
    assert_eq!(loopback.redirect_uri(), uri);
    let sign_in = tokio::spawn(loopback.code("ours"));
    assert!(get(port, "/?code=c&state=ours").await.contains(" 404 "));
    get(port, "/oauth/x?code=c&state=ours").await;
    assert_eq!(sign_in.await.unwrap().unwrap(), "c");
}
