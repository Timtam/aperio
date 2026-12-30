//! The suite as a library: what `tests/loads.rs` packs, installs and loads.

use sample_plugins::suite;

plugin_sdk::declare_cdylib_exports! {
    plugin_crate: suite,
    interactive_auth: yes,
}
