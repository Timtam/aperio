//! What Aperio asks of every adapter.

adapter_checks::every_check!(
    adapter_microsoft_graph_plugin,
    kinds: ["microsoft_graph"],
    secrets: ["refresh_token"],
);
