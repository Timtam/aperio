//! What Aperio asks of every adapter.

adapter_checks::every_check!(
    adapter_sftp_plugin,
    kinds: ["sftp"],
    secrets: ["password", "key_passphrase"],
);
