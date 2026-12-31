//! What Aperio asks of every adapter.

adapter_checks::every_check!(
    adapter_dropbox_plugin,
    kinds: ["dropbox"],
    secrets: ["oauth_client_secret", "refresh_token"],
);
