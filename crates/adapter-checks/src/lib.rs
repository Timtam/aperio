//! What Aperio asks of every adapter, for the tests of the repository the adapter lives in.
//!
//! An adapter's plugin crate runs all of it with one line in `tests/aperio.rs`:
//!
//! ```ignore
//! adapter_checks::every_check!(my_adapter_plugin, kinds: ["mine"], secrets: ["api_token"]);
//! ```
//!
//! An app runs [`together`] over the adapters it takes: each is sound on its own, but only the
//! app knows which of them meet. One that loads them asks [`is_what_it_says`] and
//! [`exports_what_it_says`] of each too.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use plugin_core::account_schema::{
    AccountActionEntry, AccountField, AccountFieldKind, AccountSecretSlot,
};
use plugin_core::manager::{LinkedPlugin, LoadedPlugin, PluginManager};
use plugin_core::manifest::PluginManifest;
use plugin_core::{Capability, PluginType};

pub use plugin_core::TaskAssignment;

mod sources;

pub use sources::{
    asks_for_what_it_reads, catches_its_panics, hands_over_what_it_does, names_only_the_sdk,
    names_what_it_lists, writes_no_marker_text,
};

/// Writes one test for each check.
///
/// `kinds` are those accounts name: the adapter's own first, then the ones it adopts. They stand
/// here a second time on purpose: a kind is stored with every account and travels between
/// devices, so a new spelling is no rename but an account without its adapter. `secrets` are the
/// places its credentials are kept in, in the order of the manifest, `refresh_token` last:
/// another place would leave everybody signed out.
///
/// `assigns: Single` or `Multiple` stands for an adapter whose tasks can be given to somebody,
/// and `slow_enough: "why"` for one that declares no gap between its calls, and says why it
/// needs none. `travels: "why"` stands for one that holds a dataset and more: its accounts go to
/// the other devices, those of a mere place for the dataset do not.
#[macro_export]
macro_rules! every_check {
    // `$folder` is the plugin crate's.
    (@in $folder:expr; $plugin:ident,
     kinds: [$($kind:literal),+], secrets: [$($secret:literal),*]
     $(, assigns: $assigns:ident)? $(, slow_enough: $why:literal)?
     $(, travels: $because:literal)? $(,)?) => {
        #[test]
        fn it_is_taken_in() {
            $crate::is_taken_in($plugin::linked);
        }

        #[test]
        fn its_exports_are_those_its_manifest_speaks_of() {
            $crate::exports_what_it_says(&$crate::taken_in($plugin::linked()));
        }

        #[test]
        fn it_answers_to_the_kinds_accounts_have() {
            $crate::answers_to(&$crate::manifest_of(&$plugin::linked()), &[$($kind),+]);
        }

        #[test]
        fn it_finds_the_credentials_accounts_have() {
            $crate::keeps_its_secrets(&$crate::manifest_of(&$plugin::linked()), &[$($secret),*]);
        }

        #[test]
        fn a_task_is_given_to_as_many_as_it_says() {
            let manifest = $crate::manifest_of(&$plugin::linked());
            $crate::assigns(&manifest, &[$($crate::TaskAssignment::$assigns)?]);
        }

        #[test]
        fn its_kinds_have_names() {
            $crate::names_its_kinds(&$crate::manifest_of(&$plugin::linked()));
        }

        #[test]
        fn it_says_everything_in_every_language() {
            let manifest = $crate::manifest_of(&$plugin::linked());
            $crate::says_it_in_every_language(&manifest);
            $crate::names_what_it_lists(&manifest, $folder);
        }

        #[test]
        fn its_form_can_be_filled_in() {
            $crate::has_a_form(&$crate::manifest_of(&$plugin::linked()));
        }

        #[test]
        fn its_form_asks_for_what_it_reads() {
            let manifest = $crate::manifest_of(&$plugin::linked());
            $crate::asks_for_what_it_reads(&manifest, $folder);
        }

        #[test]
        fn it_says_how_fast_it_may_be_asked() {
            $crate::says_its_gap(&$crate::manifest_of(&$plugin::linked()), &[$($why)?]);
        }

        #[test]
        fn a_place_for_the_dataset_travels_for_a_reason() {
            let manifest = $crate::manifest_of(&$plugin::linked());
            $crate::says_why_it_travels(&manifest, &[$($because)?]);
        }

        #[test]
        fn it_catches_its_panics() {
            $crate::catches_its_panics($folder);
        }

        #[test]
        fn it_hands_over_what_it_does() {
            let manifest = $crate::manifest_of(&$plugin::linked());
            $crate::hands_over_what_it_does(&manifest, $folder);
        }

        #[test]
        fn it_names_only_the_sdk() {
            $crate::names_only_the_sdk($folder);
        }

        #[test]
        fn it_writes_no_marker_text() {
            $crate::writes_no_marker_text($folder);
        }
    };
    ($plugin:ident, $($asked:tt)*) => {
        $crate::every_check!(@in env!("CARGO_MANIFEST_DIR"); $plugin, $($asked)*);
    };
}

/// The manifest an app reads when it takes the plugin in.
pub fn manifest_of(plugin: &LinkedPlugin) -> PluginManifest {
    PluginManifest::from_bytes(plugin.manifest())
        .unwrap_or_else(|e| panic!("plugin.json is no manifest Aperio can read: {e}"))
}

/// The plugin as an app has it once it is taken in.
pub fn taken_in(plugin: LinkedPlugin) -> Arc<LoadedPlugin> {
    let id = manifest_of(&plugin).id;
    let manager = PluginManager::new(cal_core::VERSION);
    manager
        .register_linked(plugin)
        .unwrap_or_else(|e| panic!("{id} is refused: {e}"));
    manager
        .get(&id)
        .unwrap_or_else(|| panic!("{id} is not there after it was taken in"))
}

/// Aperio takes the plugin in, twice, and finds it under the id its manifest names. What the
/// manifest promises is in the vtable, or the manager refuses it.
pub fn is_taken_in(linked: fn() -> LinkedPlugin) {
    let manifest = manifest_of(&linked());
    // Into a second manager too: a plugin keeps nothing in the process that the first one
    // used up.
    for _ in 0..2 {
        is_what_it_says(&taken_in(linked()));
    }
    assert_eq!(manifest.plugin_type, PluginType::Adapter);
    // The manager lets one pass that it does not know, for a plugin made for a later Aperio.
    let unknown = manifest.capabilities.iter().find(|it| !it.is_known());
    assert_eq!(unknown, None, "{} is asked for nothing there", manifest.id);
}

/// The code gives the id, the name and the version of the manifest beside it. An app that loads
/// its adapters asks it of what it ships: a library of yesterday lies beside today's manifest
/// where only one of the two was replaced.
pub fn is_what_it_says(plugin: &LoadedPlugin) {
    let manifest = &plugin.manifest;
    assert_eq!(
        plugin.descriptor_names(),
        (
            manifest.id.clone(),
            manifest.name.clone(),
            manifest.version.clone()
        ),
        "the code and plugin.json name the plugin differently",
    );
}

/// An optional export is there exactly where the manifest leads the app to it: a sign-in, a
/// "find the server" button, a host key to trust, a file to import. Asked of a plugin that is
/// taken in, so an app that loads its adapters can ask it of what it ships: there the exports
/// are those of the shell around the adapter. `strings` is not among them, as no manifest
/// speaks of it.
pub fn exports_what_it_says(plugin: &LoadedPlugin) {
    let account = plugin.manifest.account.as_ref();
    let discovers = account.is_some_and(|it| {
        it.actions
            .iter()
            .any(|action| action.entry == AccountActionEntry::Discover)
    });
    for (what, says, has) in [
        (
            "interactive_auth: account.oauth",
            account.is_some_and(|it| it.oauth.is_some()),
            plugin.has_interactive_auth(),
        ),
        (
            "discover: an account.actions entry",
            discovers,
            plugin.has_discover(),
        ),
        (
            "probe_host_key: account.host_key_pin",
            account.is_some_and(|it| it.host_key_pin.is_some()),
            plugin.has_probe_host_key(),
        ),
        (
            "import_file: file_imports",
            !plugin.manifest.file_imports.is_empty(),
            plugin.has_import_file(),
        ),
    ] {
        assert_eq!(
            says, has,
            "{}: {what} — the manifest says {says}, the plugin's exports say {has}",
            plugin.manifest.id,
        );
    }
}

/// The adapter's own kind is the first of `kinds`, and it adopts the rest.
pub fn answers_to(manifest: &PluginManifest, kinds: &[&str]) {
    let own = manifest.adapter_kind.iter();
    let says: Vec<_> = own.chain(&manifest.adopts_adapter_kinds).collect();
    assert_eq!(says, kinds, "accounts on people's devices name these kinds");
}

/// The credentials of the adapter's accounts are kept in `secrets`.
pub fn keeps_its_secrets(manifest: &PluginManifest, secrets: &[&str]) {
    let schema = manifest.account.clone().unwrap_or_default();
    let typed = schema.fields.iter().filter_map(|field| field.secret_slot);
    let mut says: Vec<_> = typed.map(|slot| slot.wire_name()).collect();
    if schema
        .oauth
        .is_some_and(|it| it.refresh_token_field.is_some())
    {
        says.push(AccountSecretSlot::RefreshToken.wire_name());
    }
    assert_eq!(
        says, secrets,
        "accounts on people's devices have their credentials there"
    );
}

/// The manifest says how many people a task can be given to: `says`, or none. The editor offers
/// people where it does, and a provider that keeps none would drop their names after a save
/// that went well.
pub fn assigns(manifest: &PluginManifest, says: &[TaskAssignment]) {
    let says = says.first().copied().unwrap_or_default();
    assert_eq!(manifest.tasks.task_assignment, says, "{}", manifest.id);
}

/// Every kind the adapter answers to has a name and a short one of its own. An account row is
/// labelled from the kind, and a screen reader would read out a missing one as the raw key.
pub fn names_its_kinds(manifest: &PluginManifest) {
    let mut problems = Vec::new();
    let own = manifest.adapter_kind.iter();
    for kind in own.chain(&manifest.adopts_adapter_kinds) {
        if !manifest.kind_names.contains_key(kind) {
            problems.push(format!("{kind} has no kind_names entry"));
        }
        let lang = plugin_core::FALLBACK_LANG;
        let (name, short) = plugin_core::resolve_kind_name(manifest, &manifest.strings, kind, lang);
        for (what, said) in [("name", name), ("short name", short)] {
            if said.trim().is_empty() || said == *kind {
                problems.push(format!("{kind} has no {what}"));
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// Every text of the plugin is there in every language it speaks, and so is every one its
/// manifest names (`label_key`, `hint_key` and the others). One that is missing is said in
/// English, or as the label beside it, and only somebody with that language would notice.
pub fn says_it_in_every_language(manifest: &PluginManifest) {
    let named = serde_json::to_value(manifest).expect("a manifest is JSON");
    let mut keys = Vec::new();
    texts_named(&named, &mut keys);
    assert_eq!(untold(manifest, keys), [""; 0], "{}", manifest.id);
    if manifest.strings.is_empty() {
        return;
    }
    assert!(
        manifest.strings.has_fallback(),
        "{} has strings, but none in {}, which every other language falls back on",
        manifest.id,
        plugin_core::FALLBACK_LANG,
    );
    let fields = manifest.account.iter().flat_map(|it| &it.fields);
    let plain: Vec<_> = fields
        .filter(|field| field.label_key.is_none())
        .map(|field| &field.key)
        .collect();
    assert_eq!(
        plain, [""; 0],
        "these fields have a label in one language only"
    );
}

/// The texts a manifest names: every `…_key` in it.
fn texts_named(value: &serde_json::Value, found: &mut Vec<String>) {
    match value {
        serde_json::Value::Object(it) => {
            for (name, value) in it {
                match value.as_str() {
                    Some(key) if name.ends_with("_key") => found.push(key.to_owned()),
                    _ => texts_named(value, found),
                }
            }
        }
        serde_json::Value::Array(it) => it.iter().for_each(|value| texts_named(value, found)),
        _ => {}
    }
}

/// What is missing of `named` and of the plugin's other texts, and in which language. Asked of
/// each language itself: `StringCatalogue::lookup` would answer with the English one.
fn untold(manifest: &PluginManifest, named: Vec<String>) -> Vec<String> {
    let languages = &manifest.strings.0;
    let all = languages.values().flat_map(|texts| texts.keys().cloned());
    let keys: BTreeSet<_> = all.chain(named).collect();
    if languages.is_empty() {
        return keys.into_iter().collect();
    }
    let gaps = languages.iter().flat_map(|(lang, texts)| {
        let gone = |key: &&String| texts.get(*key).is_none_or(|text| text.trim().is_empty());
        keys.iter()
            .filter(gone)
            .map(move |key| format!("{key} in {lang}"))
    });
    gaps.collect()
}

/// The adapter has a form somebody can fill in: whoever holds a dataset asks where, and a
/// choice has something to choose from. A file is on one device alone, so its path does not go
/// to the others with the account.
pub fn has_a_form(manifest: &PluginManifest) {
    let Some(account) = &manifest.account else {
        assert!(
            !manifest.has_capability(&Capability::Sync),
            "{} can hold a dataset but declares no account, so nobody can say where",
            manifest.id,
        );
        return;
    };
    assert!(
        manifest.adapter_kind.is_some(),
        "{} has a form for accounts of no kind",
        manifest.id,
    );
    let kind = manifest.adapter_kind.as_deref().unwrap_or_default();
    let names = |field: &AccountField| !field.is_secret() && !field.device_local;
    assert!(
        !manifest.takes_new_place(kind)
            || account.named_after.is_some()
            || !account.fields.iter().any(names),
        "{} can be set up before there is an account, but does not say what to call it after \
         (`named_after`)",
        manifest.id,
    );
    for field in &account.fields {
        assert!(
            field.kind != AccountFieldKind::Choice || !field.options.is_empty(),
            "`{}` is a choice with nothing to choose from",
            field.key,
        );
        assert!(
            !matches!(
                field.kind,
                AccountFieldKind::File | AccountFieldKind::Directory
            ) || field.device_local,
            "`{}` is a path on this device and has to say so (`device_local`)",
            field.key,
        );
    }
}

/// An adapter that asks a provider for an account's data says how far apart its calls have to
/// be: the core knows no provider's limits, and asks one that says nothing as fast as it can.
pub fn says_its_gap(manifest: &PluginManifest, slow_enough: &[&str]) {
    let asks = manifest.capabilities.iter().any(|c| *c != Capability::Sync);
    let silent = manifest.min_call_gap_ms == 0;
    match slow_enough.first() {
        Some(why) => assert!(
            asks && silent,
            "{} needs no `slow_enough` ({why}): it declares {} ms",
            manifest.id,
            manifest.min_call_gap_ms,
        ),
        None => assert!(
            !asks || !silent,
            "{} declares no min_call_gap_ms; where it needs none, say why with `slow_enough`",
            manifest.id,
        ),
    }
}

/// An adapter that holds a dataset and has more to offer says why its accounts may go to the
/// other devices. The account of a mere place stays where it was set up, for it names the server
/// the devices meet at, often by a path of this device; with a calendar beside it, it travels.
pub fn says_why_it_travels(manifest: &PluginManifest, because: &[&str]) {
    let holds = manifest.has_capability(&Capability::Sync);
    let travels = holds && manifest.capabilities.iter().any(|c| *c != Capability::Sync);
    match because.first() {
        Some(why) => assert!(
            travels,
            "{} needs no `travels` ({why}): it holds no dataset, or nothing else",
            manifest.id,
        ),
        None => assert!(
            !travels,
            "{} holds a dataset and more, so its accounts go to the other devices: see that \
             nothing in them belongs to one device, and say why with `travels`",
            manifest.id,
        ),
    }
}

/// What an app asks of the adapters it has taken in together, beside those of the host
/// (`host`, `host_core::builtin_adapters::builtin_manifests()`): no two share an id or answer
/// to one kind, and each speaks the languages of the app (`languages`). An account names its
/// kind, so with two claimants it would go to whichever came first.
pub fn together<'a>(
    plugins: &PluginManager,
    host: impl IntoIterator<Item = &'a PluginManifest>,
    languages: &[&str],
) {
    let loaded = plugins.all();
    assert!(!loaded.is_empty(), "this app has no adapter at all");
    let mut ids: BTreeMap<String, usize> = BTreeMap::new();
    let mut kinds: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut silent = Vec::new();
    let mut take = |manifest: &PluginManifest| {
        *ids.entry(manifest.id.clone()).or_default() += 1;
        let own = manifest.adapter_kind.iter();
        for kind in own.chain(&manifest.adopts_adapter_kinds) {
            let who = kinds.entry(kind.clone()).or_default();
            who.push(manifest.id.clone());
        }
        let speaks = manifest.strings.languages();
        let missing = languages
            .iter()
            .filter(|lang| !speaks.iter().any(|it| it == *lang));
        silent.extend(missing.map(|lang| format!("{} in {lang}", manifest.id)));
    };
    loaded.iter().for_each(|it| take(&it.manifest));
    host.into_iter().for_each(&mut take);
    ids.retain(|_, n| *n > 1);
    assert!(ids.is_empty(), "two adapters under one id: {ids:?}");
    kinds.retain(|_, who| who.len() > 1);
    assert!(
        kinds.is_empty(),
        "more than one adapter answers to a kind: {kinds:?}"
    );
    assert_eq!(silent, [""; 0], "the app speaks a language these do not");
}
