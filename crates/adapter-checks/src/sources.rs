//! The checks that read an adapter's sources: what a compiler lets pass and a run would only
//! show on the day it matters.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use plugin_core::account_schema::{AccountField, AccountSecretSlot};
use plugin_core::manifest::PluginManifest;
use plugin_core::{vtables, Capability};
use syn::ext::IdentExt;
use syn::punctuated::Punctuated;
use syn::visit::Visit;

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn parse(path: &Path) -> syn::File {
    syn::parse_file(&read(path)).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// Every `.rs` file under `dir`. A folder without one is an error: a check that read nothing
/// would pass.
fn rust_files(dir: &Path) -> Vec<PathBuf> {
    fn walk(dir: &Path, found: &mut Vec<PathBuf>) {
        let entries =
            std::fs::read_dir(dir).unwrap_or_else(|e| panic!("read {}: {e}", dir.display()));
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, found);
            } else if path.extension().is_some_and(|it| it == "rs") {
                found.push(path);
            }
        }
    }
    let mut found = Vec::new();
    walk(dir, &mut found);
    assert!(!found.is_empty(), "no Rust source in {}", dir.display());
    found
}

/// Ways a body can reach a `catch_unwind`. A name is looked for in the text, coarsely on
/// purpose: `dispatch` covers the helpers under every alias they are imported as.
const GUARDS: [&str; 4] = [
    // `guarded` and `guarded_void`.
    "guarded",
    // `cal_dispatch`, `sync_dispatch_unit`, and the aliases they arrive under.
    "dispatch",
    // The exports the SDK's macros write.
    "catching_panics_into(",
    // `open_instance_with`, `discover_with`, `interactive_auth_with`, `probe_host_key_with`,
    // `strings_with`: helpers of the SDK that catch inside.
    "_with(",
];

/// The body of the `extern "C"` fn whose signature starts at `at`, from the brace that opens it
/// to the matching close.
fn body_after(text: &str, at: usize) -> Option<(&str, usize)> {
    let open = text[at..].find('{')? + at;
    let mut depth = 0usize;
    for (offset, ch) in text[open..].char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some((&text[open..open + offset], open + offset));
                }
            }
            _ => {}
        }
    }
    None
}

/// Every `extern "C"` function of the plugin crate in `folder` catches its panics.
///
/// One that unwinds is a process abort, so a panic in one adapter would take all of Aperio
/// down: every other account, mid-sentence, with nothing on screen that names the adapter.
/// There is no list of exceptions.
pub fn catches_its_panics(folder: &str) {
    let mut unguarded = Vec::new();
    let mut checked = 0usize;
    for path in rust_files(&Path::new(folder).join("src")) {
        let text = read(&path);
        let mut at = 0;
        while let Some(hit) = text[at..].find("extern \"C\" fn ") {
            let start = at + hit;
            let name: String = text[start + "extern \"C\" fn ".len()..]
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            let (body, end) = body_after(&text, start)
                .unwrap_or_else(|| panic!("{}: no end to {name}", path.display()));
            checked += 1;
            if !GUARDS.iter().any(|guard| body.contains(guard)) {
                unguarded.push(format!("{}: {name}", path.display()));
            }
            at = end;
        }
    }
    assert!(checked > 0, "no `extern \"C\"` function in {folder}");
    assert!(
        unguarded.is_empty(),
        "these can unwind across the FFI boundary, which aborts Aperio. Wrap the body in \
         `plugin_sdk::guarded` (`guarded_void` where it returns nothing) or use a dispatch \
         helper:\n{}",
        unguarded.join("\n"),
    );
}

/// What an adapter can do, the trait it does it with, and the vtable its plugin hands that over
/// in.
const FAMILIES: [(Capability, &str, &str, &str); 5] = [
    (
        Capability::Calendar,
        "CalendarFeature",
        "CalendarVtable",
        vtables::sources::CALENDAR,
    ),
    (
        Capability::Tasks,
        "TasksFeature",
        "TasksVtable",
        vtables::sources::TASKS,
    ),
    (
        Capability::Contacts,
        "ContactsFeature",
        "ContactsVtable",
        vtables::sources::CONTACTS,
    ),
    (
        Capability::Sync,
        "SyncAdapter",
        "SyncVtable",
        vtables::sources::SYNC,
    ),
    (
        Capability::Videoconference,
        "VcAdapter",
        "VcVtable",
        vtables::sources::VIDEOCONFERENCE,
    ),
];

fn last_is(path: &syn::Path, name: &str) -> bool {
    path.segments.last().is_some_and(|last| last.ident == name)
}

fn find_struct(file: syn::File, name: &str) -> Option<syn::ItemStruct> {
    file.items.into_iter().find_map(|item| match item {
        syn::Item::Struct(it) if it.ident == name => Some(it),
        _ => None,
    })
}

/// The slots of the vtable `name`.
fn slots(name: &str, source: &str) -> BTreeSet<String> {
    let file = syn::parse_file(source).unwrap_or_else(|e| panic!("{name}: {e}"));
    let found = find_struct(file, name).unwrap_or_else(|| panic!("no `struct {name}`"));
    let fields = found.fields;
    let names = fields.into_iter().filter_map(|field| field.ident);
    names.map(|name| name.to_string()).collect()
}

/// The slots `plugin` fills of the vtable `name`.
fn filled(plugin: &syn::File, name: &str) -> BTreeSet<String> {
    let mut filled = BTreeSet::new();
    for item in &plugin.items {
        let syn::Item::Static(it) = item else {
            continue;
        };
        if !matches!(&*it.ty, syn::Type::Path(ty) if last_is(&ty.path, name)) {
            continue;
        }
        let syn::Expr::Struct(table) = &*it.expr else {
            panic!("{name} is not written out");
        };
        for field in &table.fields {
            if let syn::Member::Named(slot) = &field.member {
                filled.insert(slot.to_string());
            }
        }
    }
    filled
}

/// The methods of the trait `name` the adapter in `dir` has of its own.
fn done(dir: &Path, name: &str) -> BTreeSet<String> {
    let mut done = BTreeSet::new();
    for path in rust_files(&dir.join("src")) {
        for item in parse(&path).items {
            let syn::Item::Impl(it) = item else { continue };
            let of_trait = it.trait_.as_ref().is_some_and(|it| last_is(&it.1, name));
            if !of_trait {
                continue;
            }
            done.extend(it.items.iter().filter_map(|item| match item {
                syn::ImplItem::Fn(it) => Some(it.sig.ident.to_string()),
                _ => None,
            }));
        }
    }
    done
}

/// The adapter lies beside its plugin: `x` and `x-plugin`.
fn adapter_beside(folder: &str) -> PathBuf {
    let folder = Path::new(folder);
    let name = folder.file_name().and_then(|it| it.to_str()).unwrap();
    let adapter = name.strip_suffix("-plugin").unwrap_or_else(|| {
        panic!("{name} is not called `<adapter>-plugin`, after the folder of the adapter beside it")
    });
    folder.with_file_name(adapter)
}

/// The adapter does what its manifest declares, and nothing it does not declare. Whatever it
/// does beyond the defaults of its traits has its slot in the vtable the plugin in `folder`
/// fills.
///
/// An empty slot means "the default", so a forgotten one compiles, loads and quietly answers
/// less than the adapter could.
pub fn hands_over_what_it_does(manifest: &PluginManifest, folder: &str) {
    let dir = adapter_beside(folder);
    let plugin = parse(&Path::new(folder).join("src/lib.rs"));
    let mut forgotten = Vec::new();
    for (capability, of_trait, vtable, source) in FAMILIES {
        let done = done(&dir, of_trait);
        assert_eq!(
            manifest.has_capability(&capability),
            !done.is_empty(),
            "plugin.json and the `impl {of_trait}` in {} disagree on whether it is there",
            dir.display(),
        );
        let slots = slots(vtable, source);
        let filled = filled(&plugin, vtable);
        let missing = done.intersection(&slots).filter(|it| !filled.contains(*it));
        forgotten.extend(missing.map(|it| format!("{vtable}: {it}")));
    }
    assert!(
        forgotten.is_empty(),
        "the adapter has it, its plugin does not hand it over: {forgotten:?}",
    );
}

/// What the plugin in `folder` is opened with: the keys of its `InitConfig`, and whether each
/// can be left out. Of what serde can be told, this reads `default` and `rename = "…"`; any
/// other word may change the keys, so it is an error here instead of a guess.
/// `None` where there is no `InitConfig`.
fn opened_with(folder: &str) -> Option<BTreeMap<String, bool>> {
    let file = parse(&Path::new(folder).join("src/lib.rs"));
    let config = find_struct(file, "InitConfig")?;
    let of_serde = |it: &&syn::Attribute| it.path().is_ident("serde");
    assert!(
        !config.attrs.iter().any(|it| of_serde(&it)),
        "write what serde is told about `InitConfig` at its fields, or nobody checks its keys",
    );
    let mut keys = BTreeMap::new();
    for field in config.fields {
        let mut key = field
            .ident
            .map(|it| it.unraw().to_string())
            .unwrap_or_default();
        let mut optional = matches!(&field.ty, syn::Type::Path(it) if last_is(&it.path, "Option"));
        for attr in field.attrs.iter().filter(of_serde) {
            let read = attr.parse_nested_meta(|it| {
                let given = it.input.peek(syn::Token![=]);
                if it.path.is_ident("default") {
                    optional = true;
                    if given {
                        it.value()?.parse::<syn::LitStr>()?;
                    }
                } else if it.path.is_ident("rename") && given {
                    key = it.value()?.parse::<syn::LitStr>()?.value();
                } else {
                    return Err(it.error("only `default` and `rename = \"…\"` can be checked"));
                }
                Ok(())
            });
            read.unwrap_or_else(|e| panic!("`{key}` of `InitConfig`: {e}"));
        }
        keys.insert(key, optional);
    }
    Some(keys)
}

/// The form asks for what the plugin in `folder` is opened with. The manifest and `InitConfig`
/// say the same thing in two languages: a key only the form knows is dropped without a word, and
/// one the plugin cannot do without, but that somebody may leave out, is an account that never
/// opens.
pub fn asks_for_what_it_reads(manifest: &PluginManifest, folder: &str) {
    let Some(account) = &manifest.account else {
        return;
    };
    // Of what is typed, some may be left out, and some stays on the device it was typed on: the
    // account then comes to the others without it. Only a place for the dataset stays there too.
    let everywhere = |field: &&AccountField| {
        let travels = field
            .secret_slot
            .map_or(!field.device_local, AccountSecretSlot::travels);
        travels || manifest.only_syncs()
    };
    let stays = |it: &&AccountField| it.is_secret() && it.required && !everywhere(it);
    let stays = account.fields.iter().find(stays);
    assert!(
        stays.is_none(),
        "the form requires {:?}, a credential that stays on the device it was typed on: no other \
         device would open the account",
        stays.map(|field| &field.key),
    );
    let fields = account.fields.iter();
    let mut asked: BTreeMap<_, _> = fields
        .map(|field| (field.key.as_str(), field.required && everywhere(&field)))
        .collect();
    // What a sign-in and the question about a host key give. An access token is another thing
    // that stays where it was given.
    if let Some(oauth) = &account.oauth {
        asked.insert(oauth.client_id_field.as_str(), true);
        let refresh = oauth.refresh_token_field.as_deref();
        asked.extend(refresh.map(|key| (key, true)));
        let access = oauth.access_token_field.as_deref();
        asked.extend(access.map(|key| (key, false)));
    }
    asked.extend(
        account
            .host_key_pin
            .iter()
            .map(|it| (it.field.as_str(), true)),
    );
    // What the host adds where it can: the plugin has to do without.
    let host_token = plugin_core::abi::HOST_TOKEN_CONFIG_KEY;
    let added = [
        account.state_dir_field.as_deref(),
        account.host_channel.then_some(host_token),
    ];
    asked.extend(added.into_iter().flatten().map(|key| (key, false)));
    // Without an `InitConfig` nothing is read, which is right where nothing is asked.
    let reads = opened_with(folder);
    assert!(
        reads.is_some() || asked.is_empty(),
        "no `struct InitConfig`"
    );
    let reads = reads.unwrap_or_default();
    let unread: Vec<_> = asked
        .keys()
        .filter(|key| !reads.contains_key(**key))
        .collect();
    assert!(unread.is_empty(), "`InitConfig` does not read {unread:?}");
    let needed = reads.iter().filter(|(_, optional)| !**optional);
    let not_asked: Vec<_> = needed
        .map(|(key, _)| key)
        .filter(|key| asked.get(key.as_str()) != Some(&true))
        .collect();
    assert!(
        not_asked.is_empty(),
        "`InitConfig` cannot do without {not_asked:?}, which is not there on every device: the form \
         does not require it, or it stays where it was typed",
    );
}

/// Neither the plugin in `folder` nor its adapter writes the text of a refusal or a wait by hand
/// (`marker_text`): the app reads those as data, and would take such an error for any other.
pub fn writes_no_marker_text(folder: &str) {
    let folders = [Path::new(folder).to_owned(), adapter_beside(folder)];
    for folder in folders {
        marker_text::none_in(&[folder.join("src")], 1);
    }
}

/// The texts named by a `name_key` in Rust, and how many were named in a way this cannot read.
#[derive(Default)]
struct NameKeys {
    found: Vec<String>,
    unread: usize,
}

impl NameKeys {
    /// `member` is given `value`.
    fn given(&mut self, member: &syn::Member, value: &syn::Expr) {
        struct Texts(Vec<String>);
        impl<'ast> Visit<'ast> for Texts {
            fn visit_lit_str(&mut self, text: &'ast syn::LitStr) {
                self.0.push(text.value());
            }
        }
        if matches!(member, syn::Member::Named(name) if name == "name_key") {
            let none = matches!(value, syn::Expr::Path(it) if last_is(&it.path, "None"));
            let mut texts = Texts(Vec::new());
            texts.visit_expr(value);
            self.unread += usize::from(!none && texts.0.is_empty());
            self.found.extend(texts.0);
        }
    }
}

impl<'ast> Visit<'ast> for NameKeys {
    fn visit_field_value(&mut self, field: &'ast syn::FieldValue) {
        self.given(&field.member, &field.expr);
        syn::visit::visit_field_value(self, field);
    }

    fn visit_expr_assign(&mut self, assign: &'ast syn::ExprAssign) {
        if let syn::Expr::Field(left) = &*assign.left {
            self.given(&left.member, &assign.right);
        }
        syn::visit::visit_expr_assign(self, assign);
    }

    /// To `syn` what stands in a `vec![…]` is only tokens.
    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        let values = Punctuated::<syn::Expr, syn::Token![,]>::parse_terminated;
        match mac.parse_body_with(values) {
            Ok(values) => values.iter().for_each(|it| self.visit_expr(it)),
            Err(_) => self.unread += usize::from(mac.tokens.to_string().contains("name_key")),
        }
    }
}

/// A list, a calendar or an address book the provider has no name for is called by a text of
/// the plugin (`name_key`). Every one the adapter gives is there in every language the plugin
/// speaks.
pub fn names_what_it_lists(manifest: &PluginManifest, folder: &str) {
    let mut keys = NameKeys::default();
    for path in rust_files(&adapter_beside(folder).join("src")) {
        keys.visit_file(&parse(&path));
    }
    assert_eq!(
        keys.unread, 0,
        "write each `name_key` out, or nobody checks it"
    );
    assert_eq!(super::untold(manifest, keys.found), [""; 0]);
}

/// The crates a plugin reaches through the SDK instead of naming them.
const BEHIND_THE_SDK: [&str; 4] = ["cal-core", "sync-core", "vc-core", "plugin-core"];

/// The plugin crate in `folder` names the SDK and none of the crates behind it: every Aperio
/// crate an adapter names is one more it has to keep in step. The adapter itself, a client of
/// its provider with no plugin about it, may name the core.
pub fn names_only_the_sdk(folder: &str) {
    let text = read(&Path::new(folder).join("Cargo.toml"));
    let mut named = Vec::new();
    for line in text.lines().map(str::trim) {
        let of_behind = BEHIND_THE_SDK.iter().any(|behind| {
            line.strip_prefix(behind)
                .is_some_and(|rest| rest.starts_with([' ', '.', '=']))
        });
        if of_behind {
            named.push(line.to_owned());
        }
    }
    assert!(text.contains("plugin-sdk"), "{folder} is no plugin crate");
    assert!(
        named.is_empty(),
        "reach these through `plugin_sdk::` instead: {named:?}",
    );
}
