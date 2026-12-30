//! What Aperio asks of every adapter.

adapter_checks::every_check!(
    adapter_webex_plugin,
    kinds: ["webex"],
    secrets: ["oauth_client_secret", "refresh_token"],
);
