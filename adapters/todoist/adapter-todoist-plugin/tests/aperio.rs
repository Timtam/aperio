//! What Aperio asks of every adapter.

adapter_checks::every_check!(
    adapter_todoist_plugin,
    kinds: ["todoist"],
    secrets: ["api_token"],
    assigns: Single,
);
