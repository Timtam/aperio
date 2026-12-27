//! What an adapter does beyond the defaults of its traits reaches the host only through a
//! slot its plugin fills. An empty one means "the default", so a forgotten slot compiles,
//! loads and quietly answers less than the adapter could.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// The traits of `cal_core::adapter`, and the vtables their methods are handed over in.
const VTABLES: [(&str, &str, &str); 3] = [
    ("CalendarFeature", "CalendarVtable", "calendar.rs"),
    ("TasksFeature", "TasksVtable", "tasks.rs"),
    ("ContactsFeature", "ContactsVtable", "contacts.rs"),
];

fn crates() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn parse(path: &Path) -> syn::File {
    let source =
        std::fs::read_to_string(path).unwrap_or_else(|err| panic!("{}: {err}", path.display()));
    syn::parse_file(&source).unwrap_or_else(|err| panic!("{}: {err}", path.display()))
}

fn ends_in(ty: &syn::Type, name: &str) -> bool {
    matches!(ty, syn::Type::Path(path)
        if path.path.segments.last().is_some_and(|last| last.ident == name))
}

/// The slots of the vtable `name`.
fn slots(name: &str, file: &str) -> BTreeSet<String> {
    let file = parse(&crates().join("plugin-core/src/vtables").join(file));
    let found = file.items.into_iter().find_map(|item| match item {
        syn::Item::Struct(it) if it.ident == name => Some(it.fields),
        _ => None,
    });
    let fields = found.unwrap_or_else(|| panic!("no vtable {name}"));
    let names = fields.into_iter().filter_map(|field| field.ident);
    names.map(|name| name.to_string()).collect()
}

/// The slots `plugin` fills of the vtable `name`.
fn filled(plugin: &syn::File, name: &str) -> BTreeSet<String> {
    let tables = plugin.items.iter().filter_map(|item| match item {
        syn::Item::Static(it) if ends_in(&it.ty, name) => Some(&*it.expr),
        _ => None,
    });
    let mut filled = BTreeSet::new();
    for table in tables {
        let syn::Expr::Struct(table) = table else {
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

/// The methods of `name` the adapter in `dir` has of its own.
fn done(dir: &Path, name: &str) -> BTreeSet<String> {
    let mut done = BTreeSet::new();
    for entry in std::fs::read_dir(dir.join("src")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|it| it != "rs") {
            continue;
        }
        for item in parse(&path).items {
            let syn::Item::Impl(it) = item else { continue };
            let of_trait = it
                .trait_
                .as_ref()
                .and_then(|(_, path, _)| path.segments.last());
            if of_trait.is_none_or(|last| last.ident != name) {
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

#[test]
fn what_an_adapter_does_has_its_slot() {
    let mut seen = BTreeMap::new();
    let mut empty = Vec::new();
    for entry in std::fs::read_dir(crates()).unwrap() {
        let name = entry.unwrap().file_name().into_string().unwrap();
        let Some(adapter) = name.strip_suffix("-plugin") else {
            continue;
        };
        let dir = crates().join(adapter);
        if !dir.is_dir() {
            continue;
        }
        let plugin = parse(&crates().join(&name).join("src/lib.rs"));
        for (of_trait, vtable, file) in VTABLES {
            let slots = slots(vtable, file);
            let done: BTreeSet<_> = done(&dir, of_trait).intersection(&slots).cloned().collect();
            *seen.entry(of_trait).or_insert(0) += done.len();
            let filled = filled(&plugin, vtable);
            empty.extend(
                done.difference(&filled)
                    .map(|slot| format!("{name}: {slot}")),
            );
        }
    }
    assert_eq!(
        empty, [""; 0],
        "the adapter has it, its plugin does not hand it over"
    );
    assert!(
        seen.len() == VTABLES.len() && seen.values().all(|it| *it > 10),
        "{seen:?}"
    );
}
