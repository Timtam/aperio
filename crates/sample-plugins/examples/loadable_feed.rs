//! The sample as a library, with the import of a file: `tests/loads.rs` loads it.

use sample_plugins::feed;

plugin_sdk::declare_cdylib_exports! {
    plugin_crate: feed,
    import_file: yes,
}
