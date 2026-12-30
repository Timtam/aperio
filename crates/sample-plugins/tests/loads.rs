//! A plugin as somebody installs it: a library and its manifest, packed, unpacked and loaded.
//! The apps load or link the adapters people use; that a plugin can be loaded at all is the
//! core's to know.

use std::env::consts::{DLL_PREFIX, DLL_SUFFIX};
use std::path::{Path, PathBuf};

use plugin_sdk::plugin_core::{self, PluginManager, MANIFEST_FILENAME};
use sample_plugins::suite;

const ID: &str = "com.aperio.sample-suite";

/// `examples/loadable.rs`. Cargo builds it for this crate's tests, beside their folder.
fn library() -> PathBuf {
    let test = std::env::current_exe().unwrap();
    let built = test.parent().and_then(Path::parent).unwrap();
    let name = format!("{DLL_PREFIX}loadable{DLL_SUFFIX}");
    let library = built.join("examples").join(name);
    assert!(
        library.is_file(),
        "{} is not there: `cargo test -p sample-plugins` builds it",
        library.display(),
    );
    library
}

/// A plugin's folder in `at`, as `plugins/user/` holds it.
fn folder(at: &Path) -> PathBuf {
    let folder = at.join(ID);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join(MANIFEST_FILENAME), suite::MANIFEST).unwrap();
    std::fs::copy(library(), folder.join(format!("{ID}{DLL_SUFFIX}"))).unwrap();
    folder
}

fn is_whole(plugins: &PluginManager) {
    let loaded = plugins.get(ID).expect("it is loaded");
    adapter_checks::exports_what_it_says(&loaded);
    assert_eq!(loaded.descriptor_names().0, ID);
}

#[test]
fn a_plugin_is_found_and_loaded() {
    let there = tempfile::tempdir().unwrap();
    folder(there.path());
    let plugins = PluginManager::new(plugin_sdk::cal_core::VERSION);
    let errors = plugins.scan_dir(there.path());
    assert!(errors.is_empty(), "{errors:?}");
    is_whole(&plugins);
}

#[test]
fn a_plugin_is_loaded_from_its_archive() {
    let there = tempfile::tempdir().unwrap();
    let archive = there.path().join("suite.aperio");
    let packed = plugin_core::pack_archive(folder(there.path()), &archive).unwrap();
    assert_eq!(packed.id, ID);
    assert_eq!(plugin_core::inspect_archive(&archive).unwrap().id, ID);

    let into = there.path().join("installed");
    let installed = plugin_core::install_archive(&archive, &into).unwrap();
    assert_eq!(installed.plugin_dir, into.join(ID));
    let plugins = PluginManager::new(plugin_sdk::cal_core::VERSION);
    plugins.load_from_dir(&installed.plugin_dir).unwrap();
    is_whole(&plugins);
}
