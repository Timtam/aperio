//! The sample as a library, with a search for the server: `tests/loads.rs` loads it.

use sample_plugins::mailbox;

plugin_sdk::declare_cdylib_exports! {
    plugin_crate: mailbox,
    discover: yes,
}
