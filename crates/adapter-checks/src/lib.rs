//! What Aperio asks of every adapter, for the tests of the repository the adapter lives in.
//!
//! An adapter's plugin crate runs all of it with one line in `tests/aperio.rs`:
//!
//! ```ignore
//! adapter_checks::every_check!(adapter_vikunja_plugin, kinds: ["vikunja"], secrets: ["api_token"]);
//! ```
//!
//! An app runs [`together`] over the adapters it takes: each is sound on its own, but only the
//! app knows which of them meet.

use std::collections::BTreeMap;

use plugin_core::account_schema::{AccountActionEntry, AccountFieldKind, AccountSecretSlot};
use plugin_core::manager::{LinkedPlugin, PluginManager};
use plugin_core::manifest::PluginManifest;
use plugin_core::{Capability, PluginType};

mod sources;

pub use sources::{
    catches_its_panics, hands_over_what_it_does, names_only_the_sdk, names_what_it_lists,
};

/// Writes one test for each check. `kinds` are those accounts name: the adapter's own first,
/// then the ones it adopts. They stand here a second time on purpose: a kind is stored with
/// every account and travels between devices, so a new spelling is no rename but an account
/// without its adapter. `secrets` are the places its credentials are kept in, in the order of the
/// manifest, `refresh_token` last: another place would leave everybody signed out. `slow_enough: "why"` stands for an adapter that declares no gap between
/// its calls, and says why it needs none.
#[macro_export]
macro_rules! every_check {
    ($plugin:ident, kinds: [$($kind:literal),+], secrets: [$($secret:literal),*]
     $(, slow_enough: $why:literal)? $(,)?) => {
        #[test]
        fn it_is_taken_in() {
            $crate::is_taken_in($plugin::linked);
        }

        #[test]
        fn its_exports_are_those_its_manifest_speaks_of() {
            $crate::exports_what_it_says(&$plugin::linked());
        }

        #[test]
        fn it_answers_to_the_kinds_accounts_have() {
            $crate::answers_to(&$plugin::linked(), &[$($kind),+]);
        }

        #[test]
        fn it_finds_the_credentials_accounts_have() {
            $crate::keeps_its_secrets(&$plugin::linked(), &[$($secret),*]);
        }

        #[test]
        fn what_it_lists_has_names() {
            $crate::names_what_it_lists(&$plugin::linked(), env!("CARGO_MANIFEST_DIR"));
        }

        #[test]
        fn its_kinds_have_names() {
            $crate::names_its_kinds(&$plugin::linked());
        }

        #[test]
        fn its_form_can_be_filled_in() {
            $crate::has_a_form(&$plugin::linked());
        }

        #[test]
        fn it_says_how_fast_it_may_be_asked() {
            #[allow(unused_mut, unused_assignments)]
            let mut slow_enough: Option<&str> = None;
            $( slow_enough = Some($why); )?
            $crate::says_its_gap(&$plugin::linked(), slow_enough);
        }

        #[test]
        fn it_catches_its_panics() {
            $crate::catches_its_panics(env!("CARGO_MANIFEST_DIR"));
        }

        #[test]
        fn it_hands_over_what_it_does() {
            $crate::hands_over_what_it_does(env!("CARGO_MANIFEST_DIR"));
        }

        #[test]
        fn it_names_only_the_sdk() {
            $crate::names_only_the_sdk(env!("CARGO_MANIFEST_DIR"));
        }
    };
}

fn manifest_of(plugin: &LinkedPlugin) -> PluginManifest {
    PluginManifest::from_bytes(plugin.manifest())
        .unwrap_or_else(|e| panic!("plugin.json is no manifest Aperio can read: {e}"))
}

/// Aperio takes the plugin in, twice, and finds it under the id its manifest names. What the
/// manifest promises is in the vtable, or the manager refuses it.
pub fn is_taken_in(linked: fn() -> LinkedPlugin) {
    let manifest = manifest_of(&linked());
    // A second manager from scratch: a plugin keeps nothing in the process that the first
    // one used up.
    for _ in 0..2 {
        let manager = PluginManager::new(cal_core::VERSION);
        manager
            .register_linked(linked())
            .unwrap_or_else(|e| panic!("{} is refused: {e}", manifest.id));
        let taken = manager
            .get(&manifest.id)
            .unwrap_or_else(|| panic!("{} is not there after it was taken in", manifest.id));
        let said = taken.descriptor_names();
        assert_eq!(
            said,
            (
                manifest.id.clone(),
                manifest.name.clone(),
                manifest.version.clone()
            ),
            "`declare_lifecycle!` and plugin.json name the plugin differently",
        );
    }
    assert_eq!(manifest.plugin_type, PluginType::Adapter);
    assert!(
        !manifest.capabilities.is_empty(),
        "{} declares no capability, so it registers against nothing and only looks installed",
        manifest.id,
    );
}

/// An optional export is there exactly where the manifest leads the app to it: a sign-in, a
/// "find the server" button, a host key to trust, a file to import.
pub fn exports_what_it_says(plugin: &LinkedPlugin) {
    let manifest = manifest_of(plugin);
    let account = manifest.account.as_ref();
    let hooks = plugin.hooks();
    let discovers = account.is_some_and(|it| {
        it.actions
            .iter()
            .any(|action| action.entry == AccountActionEntry::Discover)
    });
    for (what, says, has) in [
        (
            "interactive_auth: account.oauth",
            account.is_some_and(|it| it.oauth.is_some()),
            hooks.interactive_auth_fn.is_some(),
        ),
        (
            "discover: an account.actions entry",
            discovers,
            hooks.discover_fn.is_some(),
        ),
        (
            "probe_host_key: account.host_key_pin",
            account.is_some_and(|it| it.host_key_pin.is_some()),
            hooks.probe_host_key_fn.is_some(),
        ),
        (
            "import_file: file_imports",
            !manifest.file_imports.is_empty(),
            hooks.import_file_fn.is_some(),
        ),
    ] {
        assert_eq!(
            says, has,
            "{what} — the manifest says {says}, `declare_linked!` says {has}",
        );
    }
}

/// The adapter's own kind is the first of `kinds`, and it adopts the rest.
pub fn answers_to(plugin: &LinkedPlugin, kinds: &[&str]) {
    let manifest = manifest_of(plugin);
    let own = manifest.adapter_kind.iter();
    let says: Vec<_> = own.chain(&manifest.adopts_adapter_kinds).collect();
    assert_eq!(says, kinds, "accounts on people's devices name these kinds");
}

/// The credentials of the adapter's accounts are kept in `secrets`.
pub fn keeps_its_secrets(plugin: &LinkedPlugin, secrets: &[&str]) {
    let schema = manifest_of(plugin).account.unwrap_or_default();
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

/// Every kind the adapter answers to has a name and a short one of its own, in every language
/// the plugin speaks and in English. An account row is labelled from the kind, and a screen
/// reader would read out a missing one as the raw key.
pub fn names_its_kinds(plugin: &LinkedPlugin) {
    let manifest = manifest_of(plugin);
    let mut problems = Vec::new();
    let mut langs = manifest.strings.languages();
    if !langs.iter().any(|it| it == plugin_core::FALLBACK_LANG) {
        assert!(
            manifest.strings.is_empty(),
            "strings without {}, which is what every other language falls back on",
            plugin_core::FALLBACK_LANG,
        );
        langs.push(plugin_core::FALLBACK_LANG.to_string());
    }
    let own = manifest.adapter_kind.iter();
    for kind in own.chain(&manifest.adopts_adapter_kinds) {
        let entry = manifest.kind_names.get(kind);
        if entry.is_none() {
            problems.push(format!("{kind} has no kind_names entry"));
        }
        for lang in &langs {
            let (name, short) =
                plugin_core::resolve_kind_name(&manifest, &manifest.strings, kind, lang);
            for (what, said) in [("name", name), ("short name", short)] {
                if said.trim().is_empty() || said == *kind {
                    problems.push(format!("{kind} has no {what} in {lang}"));
                }
            }
            let keys = entry.map(|it| [it.name_key.as_deref(), it.short_name_key.as_deref()]);
            for key in keys.into_iter().flatten().flatten() {
                if manifest.strings.lookup(key, lang).is_none() {
                    problems.push(format!("{kind} is named by `{key}`, which {lang} lacks"));
                }
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// The adapter has a form somebody can fill in: whoever holds a dataset asks where, and a
/// choice has something to choose from.
pub fn has_a_form(plugin: &LinkedPlugin) {
    let manifest = manifest_of(plugin);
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
    for field in &account.fields {
        assert!(
            field.kind != AccountFieldKind::Choice || !field.options.is_empty(),
            "`{}` is a choice with nothing to choose from",
            field.key,
        );
    }
}

/// An adapter that asks a provider for an account's data says how far apart its calls have to
/// be: the core knows no provider's limits, and asks one that says nothing as fast as it can.
pub fn says_its_gap(plugin: &LinkedPlugin, slow_enough: Option<&str>) {
    let manifest = manifest_of(plugin);
    let asks = manifest.capabilities.iter().any(|c| *c != Capability::Sync);
    let silent = manifest.min_call_gap_ms == 0;
    match slow_enough {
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

/// What an app asks of the adapters it has taken in together, beside those of the host
/// (`host`, `host_core::builtin_adapters::builtin_manifests()`): no two share an id or answer
/// to one kind. An account names its kind, so with two claimants it would go to whichever came
/// first.
pub fn together<'a>(plugins: &PluginManager, host: impl IntoIterator<Item = &'a PluginManifest>) {
    let loaded = plugins.all();
    assert!(!loaded.is_empty(), "this app has no adapter at all");
    let mut ids: BTreeMap<String, usize> = BTreeMap::new();
    let mut kinds: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut take = |manifest: &PluginManifest| {
        *ids.entry(manifest.id.clone()).or_default() += 1;
        let own = manifest.adapter_kind.iter();
        for kind in own.chain(&manifest.adopts_adapter_kinds) {
            let who = kinds.entry(kind.clone()).or_default();
            who.push(manifest.id.clone());
        }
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
}
