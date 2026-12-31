//! The sample as a library, with the question for a host key: `tests/loads.rs` loads it.

use sample_plugins::vault;

plugin_sdk::declare_cdylib_exports! {
    plugin_crate: vault,
    probe_host_key: yes,
}
