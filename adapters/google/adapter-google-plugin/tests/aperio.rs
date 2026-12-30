//! What Aperio asks of every adapter.

adapter_checks::every_check!(
    adapter_google_plugin,
    kinds: ["google", "googledrive"],
    secrets: ["oauth_client_secret", "refresh_token"],
);
