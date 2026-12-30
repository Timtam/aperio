//! What every adapter this build declares promises about itself.
//!
//! These tests used to walk `crates/*/plugin.json`. That answered "which crates
//! happen to sit next to this one" — precisely the fact that changes the day an
//! adapter moves into its own repository, and every test here would have failed
//! at once on a tree that was perfectly correct.
//!
//! The source is now the REGISTRY: a `PluginManager` that `register_all_static`
//! has populated, exactly as the app populates it, plus the two adapters the
//! host links instead of loading. That set does not change when a crate moves;
//! it changes when the build ships a different adapter, which is when these
//! tests SHOULD have something new to say.
//!
//! Two questions genuinely are about the tree, and they stay there, in
//! [`no_manifest_in_this_repo_is_unaccounted_for`]. A `plugin.json` that no
//! build declares reaches no user, so parsing it proves nothing — but it is
//! also a crate somebody meant to wire up and did not. And two crates claiming
//! one plugin id is a thing the registry structurally cannot see: the manager
//! refuses the second registration, so the pair never arrives as a pair.
//!
//! Each question below is asked of whatever this build links, so a build that
//! ships three adapters gets three answers rather than a failure. The one
//! exception is the tree question, which only has an answer when every adapter
//! is linked; it carries the condition for that on itself.

use plugin_core::manager::PluginManager;
use plugin_core::manifest::PluginManifest;
use std::fs;

mod tree;

/// Every adapter this build declares, paired with the plugin id that owns it.
///
/// Two sources, and together they are the whole set: the bundled plugins, read
/// out of a manager `register_all_static` has filled; and the ones the host
/// implements itself, from `host_core::builtin_adapters`. Neither list is
/// maintained here — asking the two places that already know is what keeps this
/// file from being a third thing that can drift.
///
/// Registration is part of the question, not a cost of asking it: a manifest
/// the loader would reject is not one this build declares, whatever the file
/// says.
fn declared_manifests() -> Vec<(String, PluginManifest)> {
    let manager = PluginManager::new("0.1.0");
    host_plugins::register_all_static(&manager).expect("every bundled plugin registers");

    let mut found: Vec<(String, PluginManifest)> = manager
        .all()
        .into_iter()
        .map(|p| (p.manifest.id.clone(), p.manifest.clone()))
        .collect();
    found.extend(
        host_core::builtin_adapters::builtin_manifests()
            .into_iter()
            .map(|m| (m.id.clone(), m.clone())),
    );
    found
}

/// The plugin ids of the two adapters the host links rather than loads. Named
/// here because they are the two that stay in this repository however many
/// plugin crates move out — so a check that cannot find them is broken, and one
/// that finds only them is right.
const HOST_LINKED_IDS: [&str; 2] = [
    "com.aperio.cal-adapter-local",
    "com.aperio.adapter-device-calendar",
];

#[test]
fn every_manifest_this_build_declares_has_an_id_of_its_own() {
    let declared = declared_manifests();

    for (id, _) in &declared {
        assert!(!id.trim().is_empty(), "a declared manifest has an empty id");
    }

    // The count is derived, not written down: whatever the feature set links
    // plus the host's own. A build that drops an adapter changes both sides.
    assert_eq!(
        declared.len(),
        host_plugins::BUNDLED_PLUGIN_COUNT + host_core::builtin_adapters::builtin_manifests().len(),
        "declared manifests: {:?}",
        declared.iter().map(|(id, _)| id).collect::<Vec<_>>(),
    );
    for id in HOST_LINKED_IDS {
        assert!(
            declared.iter().any(|(seen, _)| seen == id),
            "{id} is not among the declared manifests: {:?}",
            declared.iter().map(|(id, _)| id).collect::<Vec<_>>(),
        );
    }

    let mut ids: Vec<&str> = declared.iter().map(|(id, _)| id.as_str()).collect();
    ids.sort_unstable();
    let before = ids.len();
    ids.dedup();
    assert_eq!(
        ids.len(),
        before,
        "two adapters share a plugin id; the loader keys on it",
    );
}

/// Nothing in this repository ships a manifest that no build declares, and no
/// two crates claim one plugin id.
///
/// The one question here that really is about the directory tree, and the
/// reason it survives the extraction unchanged: after the adapters move out it
/// finds two manifests, both declared, and passes. What it catches is a crate
/// added with a `plugin.json` and never wired into `register_all_static` — a
/// manifest that parses, validates, and reaches nobody.
///
/// The id check has to live here rather than over the registry. `PluginManager`
/// refuses a second registration of an id it already holds, so two crates
/// claiming one id never reach `declared_manifests()` as two — and the crate
/// that gets refused is the one a copy-and-edit produces: everything renamed
/// except the id it was copied from, which then looks accounted for because the
/// crate it was copied from is registered under exactly that id.
///
/// Only compiled when every bundled adapter is linked, and keyed on that
/// CONDITION rather than on the `static` feature that happens to turn them all
/// on: `cal-ffi` enables the twelve one by one and never names `static`, so
/// keying on the name would compile this away for the mobile host's own feature
/// set. A build that links three adapters legitimately leaves nine crates
/// unwired and has no answer to give here. Every other test in this file does
/// have one, which is why this is the only one gated.
#[cfg(all(
    feature = "caldav",
    feature = "ical",
    feature = "google",
    feature = "microsoft-graph",
    feature = "ews",
    feature = "vikunja",
    feature = "todoist",
    feature = "webdav",
    feature = "ftp",
    feature = "sftp",
    feature = "dropbox",
    feature = "webex",
))]
#[test]
fn no_manifest_in_this_repo_is_unaccounted_for() {
    // The walk first, and only then the registry. A manifest that does not
    // parse fails here naming the file; `declared_manifests()` would hit the
    // same bytes through `register_all_static`, whose error carries no path.
    let mut in_tree: Vec<(String, String)> = Vec::new();
    for dir in tree::crates() {
        let path = dir.join("plugin.json");
        if !path.is_file() {
            continue;
        }
        let name = dir
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_string();
        let bytes = fs::read(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
        let manifest = PluginManifest::from_bytes(&bytes)
            .unwrap_or_else(|e| panic!("{} is not a loadable manifest: {e}", path.display()));
        in_tree.push((name, manifest.id));
    }

    let mut by_id: std::collections::BTreeMap<&str, Vec<&str>> = Default::default();
    for (name, id) in &in_tree {
        by_id.entry(id.as_str()).or_default().push(name.as_str());
    }
    let clashes: Vec<_> = by_id
        .iter()
        .filter(|(_, dirs)| dirs.len() > 1)
        .map(|(id, dirs)| format!("{id}: {dirs:?}"))
        .collect();
    assert!(
        clashes.is_empty(),
        "these crates claim one plugin id between them, and the loader keys on \
         it — the second to register is refused, so one of the two adapters is \
         simply absent, and which one depends on load order: {clashes:?}",
    );

    let declared = declared_manifests();
    let stray: Vec<_> = in_tree
        .iter()
        .filter(|(_, id)| !declared.iter().any(|(seen, _)| seen == id))
        .map(|(name, id)| format!("{name} ({id})"))
        .collect();
    assert!(
        stray.is_empty(),
        "these crates ship a manifest no build declares, so nothing loads them \
         and no test above says anything about them — wire them into \
         `register_all_static` or delete the manifest: {stray:?}",
    );

    // Named rather than counted: the number of crates is exactly what the
    // extraction changes, so a floor would fail on a correct tree.
    for dir in [
        "adapter-local",
        "adapter-device-calendar",
        "adapter-caldav-plugin",
    ] {
        assert!(
            in_tree.iter().any(|(name, _)| name == dir),
            "{dir} was not found under {} — the walk is probably wrong (found: {:?})",
            tree::root().display(),
            in_tree.iter().map(|(name, _)| name).collect::<Vec<_>>(),
        );
    }
}

/// Every adapter that can hold a dataset, and the kind it answers to, spelled
/// out here so a rename has to be made twice — once in the manifest, once in
/// front of somebody reading this list.
///
/// These strings are not internal. They are written into `accounts.adapter_kind`
/// and travel in the sync payload, so changing one orphans every account row a
/// user already has.
///
/// Two of the six are not storage backends in the old sense, and that is the
/// point of the consolidations: `google` holds a dataset in Drive with the same
/// account that serves its calendars, and `local` is the built-in store
/// mirroring into a folder. Both got here by folding a separate adapter in.
///
/// Keyed by plugin id rather than by crate directory. The id is what the
/// manifest declares and what the loader keys on; the directory name is an
/// accident of where the crate happens to live, which is the thing extraction
/// takes away.
const SYNC_ADAPTER_KINDS: &[(&str, &str)] = &[
    ("com.aperio.sync-adapter-webdav", "webdav"),
    ("com.aperio.sync-adapter-sftp", "sftp"),
    ("com.aperio.sync-adapter-ftp", "ftp"),
    ("com.aperio.sync-adapter-dropbox", "dropbox"),
    ("com.aperio.cal-adapter-google", "google"),
    ("com.aperio.cal-adapter-local", "local"),
];

/// Every adapter that declares the sync capability declares a kind with it, and
/// that kind is the one the hosts resolve.
///
/// The pass is by CAPABILITY, not by name. It used to filter on a
/// `sync-adapter-` prefix, which stopped meaning anything the moment the
/// prefixes came off — and a test that silently walks nothing is worse than no
/// test, so the guard at the bottom names an adapter that is always there.
///
/// What this guards is the naming: a seventh backend added tomorrow lands here
/// without anyone remembering this file, and it has to be given a kind and a
/// label before it can ship.
#[test]
fn the_sync_adapters_declare_the_kinds_the_hosts_resolve() {
    let manifests = declared_manifests();
    let mut seen = 0usize;

    for (name, manifest) in &manifests {
        if !manifest.has_capability(&plugin_core::Capability::Sync) {
            continue;
        }
        seen += 1;
        assert!(
            manifest.account.is_some(),
            "{name} can hold a dataset but declares no account schema, so nothing \
             can ask the user where to put it",
        );

        let expected = SYNC_ADAPTER_KINDS
            .iter()
            .find(|(dir, _)| dir == name)
            .map(|(_, kind)| *kind)
            .unwrap_or_else(|| {
                panic!(
                    "{name} can hold a dataset and this test has never heard of it. \
                     Add its plugin id to SYNC_ADAPTER_KINDS and give its kind a label \
                     in both locale files — otherwise it reaches a screen reader as \
                     the raw key string.",
                )
            });
        assert_eq!(
            manifest.adapter_kind.as_deref(),
            Some(expected),
            "{name} must declare `{expected}` — the string is persisted in \
             accounts.adapter_kind and travels in the sync payload, so changing it \
             orphans the rows users already have",
        );
    }

    // A test that passes because it found nothing is not a test — and this one
    // matched nothing for exactly one commit, when the prefix it filtered on
    // stopped existing.
    //
    // The guard is a name, not the table's length: a build that links three
    // adapters is a legitimate build with three answers to give, but there is no
    // build without the folder mirror, because it is part of the store the host
    // links in. If that one is missing, nothing was walked.
    assert!(
        seen > 0
            && manifests
                .iter()
                .any(|(id, _)| id == "com.aperio.cal-adapter-local"),
        "the built-in store did not turn up among the {} adapters that can hold a \
         dataset — nothing was walked",
        seen,
    );
}

/// "This device" allows one account per database (decision 183), and every
/// manifest that limits its accounts says which kind it limits.
#[test]
fn the_device_adapter_allows_one_account_per_database() {
    let limited: Vec<String> = declared_manifests()
        .into_iter()
        .filter(|(_, m)| m.single_instance)
        .map(|(name, m)| {
            assert!(
                m.adapter_kind.is_some(),
                "{name} limits accounts of no kind"
            );
            m.adapter_kind.unwrap()
        })
        .collect();
    assert_eq!(limited, vec!["device_calendar".to_string()]);
}

/// No two adapters share an id or answer to one kind, those of the host included, and each
/// speaks both languages of the apps.
#[test]
fn the_adapters_get_along() {
    let manager = PluginManager::new("0.1.0");
    host_plugins::register_all_static(&manager).expect("every bundled plugin registers");
    let host = host_core::builtin_adapters::builtin_manifests();
    adapter_checks::together(&manager, host, &["de", "en"]);
}

/// Nothing in the app's own translations names an adapter any more. These are
/// the texts for everybody; each app holds those it alone says to the same
/// (`namesOfAdapters` in `shared/testing/texts.ts`).
///
/// The other half of the move, and the one that would otherwise rot quietly: a
/// leftover `kindName` block would still resolve, so the app would go on naming
/// the twelve bundled adapters correctly while every out-of-tree adapter went
/// unnamed — the exact asymmetry this was meant to end, hidden by the fact that
/// the only adapters anyone tests with are the bundled ones.
#[test]
fn the_app_no_longer_carries_names_for_adapters() {
    let mut leftovers = Vec::new();
    for lang in ["en", "de"] {
        let path = tree::root()
            .join("locales")
            .join(lang)
            .join("translation.json");
        let bytes = fs::read(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
        let root: serde_json::Value = serde_json::from_slice(&bytes)
            .unwrap_or_else(|e| panic!("{} is not valid JSON: {e}", path.display()));
        for pointer in ["/dialogs/accounts/kindName", "/syncAccountsConnect/kind"] {
            if root.pointer(pointer).is_some() {
                leftovers.push(format!("{lang}: {pointer}"));
            }
        }
    }

    assert!(
        leftovers.is_empty(),
        "the app is naming adapters again; the name belongs to the manifest of \
         the adapter that owns the kind: {leftovers:?}",
    );
}
