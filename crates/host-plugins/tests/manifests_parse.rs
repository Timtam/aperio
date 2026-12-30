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
use plugin_core::Capability;
use std::fs;
use std::path::PathBuf;

fn crates_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("host-plugins lives under crates/")
        .to_path_buf()
}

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

/// Every adapter that asks a provider for an account's data says how far apart its
/// calls have to be (stage 4-4). The core knows no provider's limits, so one that
/// says nothing is asked as fast as Aperio can.
#[test]
fn every_provider_declares_the_gap_between_its_calls() {
    // The built-in store and the phone's own calendars ask nobody, and a feed is
    // one file, fetched once in a while.
    let without = ["local", "device_calendar", "ical"];
    let mut asked = 0;
    for (id, manifest) in declared_manifests() {
        let asks = manifest.capabilities.iter().any(|c| *c != Capability::Sync);
        if !asks {
            continue;
        }
        asked += 1;
        let kind = manifest.adapter_kind.as_deref().unwrap_or_default();
        assert_eq!(
            manifest.min_call_gap_ms == 0,
            without.contains(&kind),
            "{id} declares {} ms",
            manifest.min_call_gap_ms
        );
    }
    assert!(asked >= without.len());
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
    let crates = crates_dir();

    // The walk first, and only then the registry. A manifest that does not
    // parse fails here naming the file; `declared_manifests()` would hit the
    // same bytes through `register_all_static`, whose error carries no path.
    let mut in_tree: Vec<(String, String)> = Vec::new();
    for entry in fs::read_dir(&crates).expect("read crates/") {
        let dir = entry.expect("dir entry").path();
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
    for dir in ["adapter-local", "adapter-device-calendar"] {
        assert!(
            in_tree.iter().any(|(name, _)| name == dir),
            "{dir} was not found under {} — the walk is probably wrong (found: {:?})",
            crates.display(),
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

/// One kind, one adapter — across everything this build declares.
///
/// The host resolves kind → plugin by asking the loaded plugins for the first
/// match (`PluginManager::plugin_for_kind`), and account rows carry nothing but
/// the kind. Two adapters answering to one name means an account silently binds
/// to whichever registered first, which differs between the desktop's dlopen
/// order and the mobile static registry — the same row, two adapters, two
/// machines.
///
/// The two host-internal names are checked in the same breath: they have no
/// manifest and never will, so a plugin claiming one is not a duplicate the
/// loader could ever notice.
#[test]
fn no_two_adapters_share_a_kind() {
    let mut by_kind: std::collections::BTreeMap<String, Vec<String>> = Default::default();
    for (name, manifest) in declared_manifests() {
        if let Some(kind) = manifest.adapter_kind {
            by_kind.entry(kind).or_default().push(name);
        }
    }

    assert!(
        !by_kind.is_empty(),
        "no declared manifest names a kind — the registry is probably empty",
    );

    let clashes: Vec<_> = by_kind
        .iter()
        .filter(|(_, dirs)| dirs.len() > 1)
        .map(|(kind, dirs)| format!("{kind}: {dirs:?}"))
        .collect();
    assert!(
        clashes.is_empty(),
        "these kinds are claimed by more than one adapter, so an account row \
         binds to whichever plugin registered first: {clashes:?}",
    );

    // `local` is the built-in store. It DOES declare itself now — a manifest in
    // its own crate, read by `host_core::builtin_adapters` so every surface can
    // describe it like any other adapter — but it is not loaded as a plugin,
    // and `AdapterKind::is_host_internal` short-circuits its registration. So
    // exactly one adapter may claim it, and it is that one; a second claimant
    // would be a plugin that could never be registered.
    assert_eq!(
        by_kind.get("local").map(Vec::as_slice),
        Some(&["com.aperio.cal-adapter-local".to_string()][..]),
        "`local` belongs to the built-in store's own manifest and nothing else",
    );

    // `device_calendar` is the phone's own store, reached through a native
    // bridge the mobile host injects. Same shape as `local`: it declares itself
    // in a manifest and is CALLED directly rather than through the ABI, so
    // exactly one adapter may claim the kind.
    //
    // It used to declare nothing at all, and the string lived as a literal in
    // four places in `cal-ffi`. That is what this pins now — one manifest, one
    // claimant — rather than the old "nobody may claim it", which was only ever
    // true because nothing had been written down.
    assert_eq!(
        by_kind.get("device_calendar").map(Vec::as_slice),
        Some(&["com.aperio.adapter-device-calendar".to_string()][..]),
        "`device_calendar` belongs to the device adapter's own manifest and nothing else",
    );
}

/// An adopted kind belongs to exactly one adapter too — and never to a plugin
/// that is still shipping.
///
/// Adoption exists so a merged adapter can take over the rows of one it
/// replaced ([`PluginManifest::adopts_adapter_kinds`]). Shipping both at once
/// is not a state this tree should ever be in: the resolver prefers the plugin
/// that owns the kind, so the adopting half would sit there serving nothing,
/// and which of them a user's accounts bind to would depend on which is
/// installed — a difference between two machines running the same version.
///
/// When you adopt, delete what you adopted from.
#[test]
fn an_adopted_kind_has_no_other_claimant() {
    let manifests = declared_manifests();
    let mut own: std::collections::BTreeMap<String, String> = Default::default();
    for (name, manifest) in &manifests {
        if let Some(kind) = &manifest.adapter_kind {
            own.insert(kind.clone(), name.clone());
        }
    }

    let mut problems = Vec::new();
    let mut adopted: std::collections::BTreeMap<String, Vec<String>> = Default::default();
    for (name, manifest) in &manifests {
        for kind in &manifest.adopts_adapter_kinds {
            if let Some(owner) = own.get(kind) {
                problems.push(format!(
                    "{name} adopts `{kind}`, which {owner} still declares as its own",
                ));
            }
            adopted.entry(kind.clone()).or_default().push(name.clone());
        }
    }
    for (kind, names) in &adopted {
        if names.len() > 1 {
            problems.push(format!(
                "`{kind}` is adopted by more than one adapter: {names:?}"
            ));
        }
    }

    assert!(
        !manifests.is_empty(),
        "this build declares no adapters at all — the registry is probably empty",
    );
    assert!(problems.is_empty(), "{}", problems.join("; "));
}

/// Every kind an adapter declares has a name a person can hear, in every
/// language that adapter speaks — and the adapter is the one who says it.
///
/// The name used to live in the app's locale files, under
/// `dialogs.accounts.kindName.<kind>` and `syncAccountsConnect.kind.<kind>`.
/// That made naming a thing only Aperio could do: an out-of-tree adapter could
/// be installed, loaded, connected and synced, and its account rows would still
/// have had to be labelled by an entry somebody added to Aperio's translations.
/// A kind with no entry was not merely unnamed — i18next renders a missing key
/// as the key, so a screen reader read out "dialogs dot accounts dot kind name
/// dot googledrive", once per account, forever, with nothing on screen looking
/// wrong to a sighted reviewer.
///
/// So this is a property of ONE manifest, deliberately: an adapter in its own
/// repository can assert exactly this about itself, with no access to Aperio's
/// translation files and nothing to keep in step with them. The old shape —
/// walk the tree, then check the app's locale files — was a question only this
/// repository could ask, about names only this repository could give.
///
/// ADOPTED kinds count. They are listed by `PluginManager::adapter_kinds()`
/// (only `offered` is false), so an account carrying one is drawn, grouped and
/// labelled like any other, and the adopting plugin is the only one left who
/// knows what its rows were.
#[test]
fn every_kind_an_adapter_declares_is_named_in_every_language_it_speaks() {
    let mut problems = Vec::new();

    for (id, manifest) in declared_manifests() {
        let kinds: Vec<&str> = manifest
            .adapter_kind
            .as_deref()
            .into_iter()
            .chain(manifest.adopts_adapter_kinds.iter().map(String::as_str))
            .collect();
        if kinds.is_empty() {
            continue;
        }
        // Its own catalogue's languages, plus the one every catalogue must
        // carry. An adapter that speaks only German is still readable by an
        // English reader — through the verbatim name, which is what
        // `resolve_kind_name` falls back to.
        let mut langs = manifest.strings.languages();
        if !langs.iter().any(|l| l == plugin_core::FALLBACK_LANG) {
            langs.push(plugin_core::FALLBACK_LANG.to_string());
        }

        for kind in kinds {
            for lang in &langs {
                let (name, short) =
                    plugin_core::resolve_kind_name(&manifest, &manifest.strings, kind, lang);
                if name.trim().is_empty() {
                    problems.push(format!("{id}: {kind} has no name in {lang}"));
                }
                if short.trim().is_empty() {
                    problems.push(format!("{id}: {kind} has no short name in {lang}"));
                }
                // The fallback exists so a plugin with no catalogue still
                // renders, but a BUNDLED adapter falling back to the plugin's
                // own name means somebody forgot the `kind_names` entry — and
                // it shows up as two kinds of one plugin sharing a label.
                if name == manifest.name && !manifest.kind_names.contains_key(kind) {
                    problems.push(format!(
                        "{id}: {kind} has no kind_names entry, so it borrows the plugin's \
                         own name `{}`",
                        manifest.name,
                    ));
                }

                // Non-emptiness alone would not catch a MISSING TRANSLATION.
                // `resolve_label` falls back to the verbatim text, which is
                // English and non-empty, so deleting a German catalogue entry
                // would leave every assertion above green while a German reader
                // silently gets the English string. A declared key has to
                // resolve in every language the manifest claims to speak.
                if let Some(entry) = manifest.kind_names.get(kind) {
                    for (what, key) in [
                        ("name", entry.name_key.as_deref()),
                        ("short name", entry.short_name_key.as_deref()),
                    ] {
                        let Some(key) = key else { continue };
                        if manifest.strings.lookup(key, lang).is_none() {
                            problems.push(format!(
                                "{id}: {kind} declares the {what} key `{key}` but the \
                                 catalogue has no {lang} entry for it, so a {lang} reader \
                                 gets the English text",
                            ));
                        }
                    }
                }
            }
        }
    }

    assert!(
        problems.is_empty(),
        "these kinds have no name of their own, and an account row is labelled \
         from the kind:\n  {}",
        problems.join("\n  "),
    );
}

/// Every bundled catalogue carries a non-empty English block.
///
/// The parser lets a plugin declare only German, because refusing it would be
/// worse than its verbatim labels. A BUNDLED plugin is held to the stricter
/// rule, so a lookup that falls back to English finds an English entry rather
/// than whatever the verbatim text happens to say.
#[test]
fn every_bundled_catalogue_carries_the_english_fallback() {
    let missing: Vec<String> = declared_manifests()
        .into_iter()
        .filter(|(_, m)| !m.strings.is_empty() && !m.strings.has_fallback())
        .map(|(id, _)| id)
        .collect();
    assert!(
        missing.is_empty(),
        "these bundled plugins declare strings but no {} block: {missing:?}",
        plugin_core::FALLBACK_LANG,
    );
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
    let repo_root = crates_dir()
        .parent()
        .expect("crates/ lives in the repo root")
        .to_path_buf();

    let mut leftovers = Vec::new();
    for lang in ["en", "de"] {
        let path = repo_root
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

/// What each adapter that can assign a task to somebody declares it can hold
/// (DESIGN §9.7). Spelled out here so a change has to be made twice — once in
/// the manifest, once in front of somebody reading this list.
///
/// The limit is invisible from the outside: Todoist's REST task carries a
/// single `assignee_id`, so its adapter takes `assignees[0]` and warns about
/// the rest. Before this capability existed the editor happily offered a
/// second person, the save reported success, and the name was gone at the next
/// refresh. Anything not listed here declares nothing and is read as `none`,
/// which hides the picker rather than crediting an adapter with an ability
/// whose failure is silent.
///
/// Keyed by plugin id, for the same reason as [`SYNC_ADAPTER_KINDS`].
const TASK_ASSIGNMENT: &[(&str, plugin_core::TaskAssignment)] = &[
    (
        "com.aperio.cal-adapter-todoist",
        plugin_core::TaskAssignment::Single,
    ),
    (
        "com.aperio.cal-adapter-vikunja",
        plugin_core::TaskAssignment::Multiple,
    ),
];

#[test]
fn the_adapters_that_can_assign_say_how_many_people_they_hold() {
    let manifests = declared_manifests();
    // Whichever of them this build links. A build that ships neither has
    // nothing to say here and is not wrong for it — the question is what an
    // adapter promises, not which adapters exist.
    for (id, expected) in TASK_ASSIGNMENT {
        let Some((_, manifest)) = manifests.iter().find(|(seen, _)| seen == id) else {
            continue;
        };
        assert_eq!(
            manifest.tasks.task_assignment, *expected,
            "{id} no longer declares the assignment limit the editor gates on",
        );
    }

    // …but a build that links BOTH has to find both. Without this, the loop
    // above is a question that stops being asked the moment an adapter is no
    // longer where it was looked for — and an adapter moving somewhere else is
    // exactly what is planned. Gated on the features rather than on a count, so
    // it says which build it is talking about.
    #[cfg(all(feature = "todoist", feature = "vikunja"))]
    for (id, _) in TASK_ASSIGNMENT {
        assert!(
            manifests.iter().any(|(seen, _)| seen == id),
            "{id} is linked into this build but declared no manifest here, so \
             the limit above went unchecked. Either it is not registering any \
             more, or this table names an adapter that has moved",
        );
    }
}

#[test]
fn an_adapter_that_says_nothing_cannot_assign() {
    // The default has to be the CAUTIOUS one. Crediting a silent manifest with
    // multi-assignment is how the picker came to offer a choice the source
    // could not keep.
    let manifests = declared_manifests();
    let listed: Vec<&str> = TASK_ASSIGNMENT.iter().map(|(id, _)| *id).collect();
    let mut checked = 0;
    for (id, manifest) in &manifests {
        if listed.contains(&id.as_str()) {
            continue;
        }
        assert_eq!(
            manifest.tasks.task_assignment,
            plugin_core::TaskAssignment::None,
            "{id} declares an assignment mode but is not listed in TASK_ASSIGNMENT",
        );
        checked += 1;
    }
    // Exact, not a floor: every declared adapter is either one this build links
    // from the list above or one that says nothing, so the two have to account
    // for all of them. Counting the listed ones that are actually DECLARED, so
    // a build that links neither still adds up.
    let listed_and_linked = manifests
        .iter()
        .filter(|(id, _)| listed.contains(&id.as_str()))
        .count();
    assert_eq!(
        checked + listed_and_linked,
        manifests.len(),
        "{checked} silent + {listed_and_linked} listed does not account for all {} \
         declared adapters",
        manifests.len(),
    );
}
