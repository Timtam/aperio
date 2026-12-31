//! What Aperio asks of every adapter.

adapter_checks::every_check!(
    adapter_vikunja_plugin,
    kinds: ["vikunja"],
    secrets: ["api_token"],
    assigns: Multiple,
);
