//! What Aperio asks of every adapter.

adapter_checks::every_check!(
    adapter_google_plugin,
    kinds: ["google", "googledrive"],
    secrets: ["oauth_client_secret", "refresh_token"],
    travels: "a client id and a folder in Drive mean the same on every device",
);
