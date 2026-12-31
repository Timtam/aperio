//! What Aperio asks of every adapter.

adapter_checks::every_check!(
    adapter_ical_plugin,
    kinds: ["ical"],
    secrets: ["password"],
    slow_enough: "a feed is one file, fetched once in a while",
);
