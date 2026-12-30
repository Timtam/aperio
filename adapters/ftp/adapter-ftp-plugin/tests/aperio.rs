//! What Aperio asks of every adapter.

adapter_checks::every_check!(adapter_ftp_plugin, kinds: ["ftp"], secrets: ["password"]);
