//! The sample as a library, with a sign-in in the browser: `tests/loads.rs` loads it.

use sample_plugins::suite;

plugin_sdk::declare_cdylib_exports! {
    plugin_crate: suite,
    interactive_auth: yes,
}
