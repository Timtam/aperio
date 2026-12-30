//! Plugins as somebody installs them: a library and its manifest, packed, unpacked and loaded.
//! The apps load or link the adapters people use; that a plugin can be loaded and asked at all
//! is the core's to know.
//!
//! The libraries are this crate's examples. `cargo test -p sample-plugins` builds them first;
//! with `--test loads` cargo builds this file alone and it loads those of the last build.

use std::env::consts::{DLL_PREFIX, DLL_SUFFIX};
use std::path::{Path, PathBuf};

use plugin_sdk::cal_core;
use plugin_sdk::plugin_core::{self, PluginManager, MANIFEST_FILENAME};
use sample_plugins::{feed, mailbox, suite, vault};
use serde_json::Value;

const FEED: &str = "com.aperio.sample-feed";
const MAILBOX: &str = "com.aperio.sample-mailbox";
const SUITE: &str = "com.aperio.sample-suite";
const VAULT: &str = "com.aperio.sample-vault";

/// Each with the example it is built from, one for every optional export.
const LOADABLE: [(&str, &str, &[u8]); 4] = [
    (FEED, "loadable_feed", feed::MANIFEST),
    (MAILBOX, "loadable_mailbox", mailbox::MANIFEST),
    (SUITE, "loadable_suite", suite::MANIFEST),
    (VAULT, "loadable_vault", vault::MANIFEST),
];

/// The library cargo made of `example`: in `examples` of the folder this very test was built
/// in, however deep below that it lies.
fn library(example: &str) -> PathBuf {
    let name = format!("{DLL_PREFIX}{example}{DLL_SUFFIX}");
    let test = std::env::current_exe().unwrap();
    let mut places = test.ancestors().map(|it| it.join("examples").join(&name));
    places
        .find(|it| it.is_file())
        .unwrap_or_else(|| panic!("{name} is not there: `cargo test -p sample-plugins` builds it"))
}

/// The folder of each plugin in `at`, as `plugins/user/` holds them.
fn folders(at: &Path) -> Vec<PathBuf> {
    let folder = |(id, example, manifest): (&str, &str, &[u8])| {
        let folder = at.join(id);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join(MANIFEST_FILENAME), manifest).unwrap();
        std::fs::copy(library(example), folder.join(format!("{id}{DLL_SUFFIX}"))).unwrap();
        folder
    };
    LOADABLE.map(folder).to_vec()
}

/// All of them are there, each with what it exports, and each answers across the border between
/// two libraries.
async fn are_whole(plugins: &PluginManager) {
    for (id, _, _) in LOADABLE {
        let loaded = plugins
            .get(id)
            .unwrap_or_else(|| panic!("{id} is not loaded"));
        adapter_checks::exports_what_it_says(&loaded);
        assert_eq!(loaded.descriptor_names().0, id);
    }

    let page = r#"{ "phase": "authorize", "client_id": "c", "redirect_uri": "app://back" }"#;
    let page = plugins.interactive_auth(SUITE, page).await.unwrap();
    let page: Value = serde_json::from_slice(&page).unwrap();
    assert_eq!(page["state"], "AAAA");

    let address = r#"{ "email": "anna@example.org" }"#;
    let found = plugins.discover(MAILBOX, address).await.unwrap();
    let found: Value = serde_json::from_slice(&found).unwrap();
    assert_eq!(found["address"], "https://example.org/");

    let nobody = plugins.probe_host_key(VAULT, "{}").await.unwrap_err();
    assert!(
        nobody.to_string().ends_with("nobody shows a key"),
        "{nobody}"
    );

    let read = plugins.import_file(FEED, "ics", "a.ics", b"Choir").await;
    let read: cal_core::FileImport = serde_json::from_slice(&read.unwrap()).unwrap();
    assert_eq!(read.events[0].title, "Choir");

    let feed = || plugins.get(FEED).unwrap();
    let opened = plugins.open_instance(feed(), r#"{ "feed_url": "https://example.org/" }"#);
    assert!(opened.is_ok());
    let refused = plugins.open_instance(feed(), r#"{ "feed_url": "nowhere" }"#);
    let refused = refused.err().unwrap().to_string();
    assert!(refused.contains("that is no address"), "{refused}");
}

#[tokio::test]
async fn plugins_are_found_and_loaded() {
    let there = tempfile::tempdir().unwrap();
    folders(there.path());
    let plugins = PluginManager::new(cal_core::VERSION);
    let errors = plugins.scan_dir(there.path());
    assert!(errors.is_empty(), "{errors:?}");
    are_whole(&plugins).await;
}

#[tokio::test]
async fn plugins_are_loaded_from_their_archives() {
    let there = tempfile::tempdir().unwrap();
    let plugins = PluginManager::new(cal_core::VERSION);
    for ((id, example, _), folder) in LOADABLE.into_iter().zip(folders(there.path())) {
        let archive = there.path().join(format!("{example}.aperio"));
        assert_eq!(plugin_core::pack_archive(folder, &archive).unwrap().id, id);
        assert_eq!(plugin_core::inspect_archive(&archive).unwrap().id, id);

        let into = there.path().join("installed");
        let installed = plugin_core::install_archive(&archive, &into).unwrap();
        assert_eq!(installed.plugin_dir, into.join(id));
        plugins.load_from_dir(&installed.plugin_dir).unwrap();
    }
    are_whole(&plugins).await;
}
