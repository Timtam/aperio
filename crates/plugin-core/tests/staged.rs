//! The plugins as they ship: the libraries `cargo xtask stage-plugins` put into
//! `target/<profile>/plugins/bundled/`, loaded as a program finds them, not linked.
//!
//! Skipped where nothing is staged, so that `cargo test` alone passes on a fresh checkout. CI
//! stages first, and there an empty place is an error: a skip reads as green.

use std::path::PathBuf;

use plugin_core::{PluginManager, BUNDLED_PLUGINS_DIR};
use tempfile::TempDir;

const HOST: &str = env!("CARGO_PKG_VERSION");

/// Beside the profile's binaries; a test runs from `deps/` below them.
fn staged() -> Option<PathBuf> {
    let test = std::env::current_exe().expect("the test's own path");
    let profile = test.parent().and_then(|deps| deps.parent());
    let staged = profile.expect("target/<profile>/deps").join(BUNDLED_PLUGINS_DIR);
    if staged.is_dir() {
        return Some(staged);
    }
    assert!(
        std::env::var_os("CI").is_none(),
        "nothing is staged in {}",
        staged.display()
    );
    eprintln!("skipping: nothing is staged; run `cargo xtask stage-plugins --build`");
    None
}

/// A plugin whose manifest says it signs in interactively MUST export the
/// symbol that does it.
///
/// This is a two-file invariant with nothing holding the halves together:
/// the handler is declared in the `-plugin` rlib, and the `#[no_mangle]`
/// export is emitted by the `-cdylib` shell, which has to opt in with
/// `interactive_auth: yes`. Forget that one line and everything still
/// compiles, every test passes, the plugin loads — and the first person to
/// press "Add account" gets "doesn't support interactive auth". That is
/// exactly how it shipped for Webex.
///
/// The manifest is the right thing to check against, because it is where
/// the plugin already promises an OAuth flow: an `account.oauth` block IS
/// the claim that connecting runs an interactive sign-in.
#[test]
fn a_plugin_that_declares_oauth_actually_exports_its_auth_entry_point() {
    let Some(scan_dir) = staged() else { return };
    let manager = PluginManager::new(HOST);
    let errors = manager.scan_dir(&scan_dir);
    assert!(errors.is_empty(), "scan_dir reported {errors:?}");

    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");

    let mut checked = 0usize;
    for plugin in manager.all() {
        let declares_oauth = plugin
            .manifest
            .account
            .as_ref()
            .is_some_and(|account| account.oauth.is_some());
        if !declares_oauth {
            continue;
        }
        checked += 1;
        let id = plugin.manifest.id.clone();
        // Deliberately malformed arguments: reaching the handler at all is
        // the whole question. A plugin that IS wired rejects them with its
        // own parse error; one that is not answers `Unsupported` before
        // any argument is looked at.
        let outcome = runtime.block_on(manager.interactive_auth(&id, "{}"));
        assert!(
            !matches!(
                outcome,
                Err(plugin_core::InteractiveAuthError::Unsupported(_))
            ),
            "{id} declares account.oauth but its cdylib does not export \
             aperio_plugin_interactive_auth — add `interactive_auth: yes` to its \
             declare_cdylib_exports!",
        );
    }
    assert!(
        checked > 0,
        "no plugin declared account.oauth, so this guard checked nothing — \
         it has stopped testing what it was written for",
    );
}

#[test]
fn every_staged_plugin_loads() {
    let Some(scan_dir) = staged() else { return };

    let manager = PluginManager::new(HOST);
    let errors = manager.scan_dir(&scan_dir);
    assert!(
        errors.is_empty(),
        "scan_dir against staged plugins should report no errors, got {errors:?}",
    );

    // What is on disk is what `cargo xtask stage-plugins` put there, and it
    // verifies its own work — that every plugin the workspace declares
    // arrived with both halves, and that nothing of ours is there that the
    // workspace does not declare. So the question left for this test is the
    // one only the host can answer: can it actually LOAD them.
    //
    // Deliberately no list of ids. There used to be one here and another in
    // `build.rs`, and a third derivation in the release workflow; keeping
    // three copies in step is what put a `17` under a list of fourteen.
    let staged = std::fs::read_dir(&scan_dir)
        .expect("the staged dir was found above")
        .flatten()
        .filter(|e| e.path().is_dir())
        .count();
    assert_eq!(
        manager.len(),
        staged,
        "every staged plugin should load: {} of {staged} did",
        manager.len(),
    );

    // Named rather than counted, because the number is the thing that
    // changes when an adapter is retired on purpose. The built-in store is
    // not among them — it is linked, not loaded — so the anchor is the
    // adapter every desktop install has a use for.
    assert!(
        manager.get("com.aperio.cal-adapter-caldav").is_some(),
        "CalDAV did not load from {}; staged: {:?}",
        scan_dir.display(),
        manager
            .all()
            .iter()
            .map(|p| p.manifest.id.clone())
            .collect::<Vec<_>>(),
    );
}

/// Every real adapter survives being packed into a `.aperio` archive and
/// installed back out of it.
///
/// The archive format had a complete reader — inspect, install, the
/// path-traversal guard, the confirmation dialog — and, until the packer
/// was written, nothing anywhere that produced one. The only `.aperio` file
/// that had ever existed was a unit-test fixture holding a dummy library.
///
/// So this is the format meeting real plugins for the first time: twelve
/// adapters, each with a ten-megabyte cdylib and its own manifest, packed
/// and installed and then LOADED — because an archive that unpacks into a
/// directory the host cannot dlopen has proved nothing. The first
/// out-of-tree adapter author should not be the one to find out.
#[test]
fn every_staged_plugin_survives_being_packed_and_installed() {
    let Some(scan_dir) = staged() else { return };

    let work = TempDir::new().expect("tempdir");
    let archives = work.path().join("archives");
    let installed_root = work.path().join("installed");
    std::fs::create_dir_all(&archives).expect("mkdir");

    let mut ids = Vec::new();
    for entry in std::fs::read_dir(&scan_dir)
        .expect("read staged dir")
        .flatten()
    {
        let dir = entry.path();
        if !dir.is_dir() {
            continue;
        }
        let name = dir
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_string();
        let archive = archives.join(format!("{name}.aperio"));

        let packed = plugin_core::pack_archive(&dir, &archive)
            .unwrap_or_else(|e| panic!("packing {name}: {e}"));
        assert_eq!(packed.id, name, "the staged dir is named for the plugin id");

        // The dialog's preview path, before anything is written.
        let inspected = plugin_core::inspect_archive(&archive)
            .unwrap_or_else(|e| panic!("inspecting {name}: {e}"));
        assert_eq!(inspected.id, packed.id);

        let installed = plugin_core::install_archive(&archive, &installed_root)
            .unwrap_or_else(|e| panic!("installing {name}: {e}"));
        assert_eq!(installed.plugin_dir, installed_root.join(&name));
        ids.push(name);
    }

    // The whole point: what came out of the archives is loadable, by the
    // same manager and the same code path a user's install would take.
    let manager = PluginManager::new(HOST);
    for id in &ids {
        manager
            .load_from_dir(installed_root.join(id))
            .unwrap_or_else(|e| {
                panic!("{id} installed from its archive but will not load: {e}")
            });
    }
    assert_eq!(
        manager.len(),
        ids.len(),
        "every installed plugin should be loaded: {} of {}",
        manager.len(),
        ids.len(),
    );

    // Named, not counted — the number is what changes when an adapter is
    // retired on purpose.
    assert!(
        ids.iter().any(|id| id == "com.aperio.cal-adapter-caldav"),
        "CalDAV was not among the plugins packed: {ids:?}",
    );
}
