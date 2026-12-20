//! The account gate's observers forward every method of the four adapter
//! traits (stage 1b-1b-3, `host-core/src/gate_observer.rs`): a method left
//! to its trait default would answer that default instead of asking the
//! adapter. A busy calendar's `can_list_meetings` answering `false` would
//! drop a meeting calendar without a word, and an unforwarded write would
//! say "not supported". Read from the sources, so a method added to a trait
//! fails here until its observer forwards it.

use std::collections::BTreeSet;
use std::path::Path;

/// Every fn of `trait_name` in the file at `path`, sync ones included.
fn trait_fns(path: &str, trait_name: &str) -> BTreeSet<String> {
    let file = parse(path);
    let found = file.items.iter().find_map(|item| match item {
        syn::Item::Trait(t) if t.ident == trait_name => Some(
            t.items
                .iter()
                .filter_map(|item| match item {
                    syn::TraitItem::Fn(f) => Some(f.sig.ident.to_string()),
                    _ => None,
                })
                .collect::<BTreeSet<_>>(),
        ),
        _ => None,
    });
    found.unwrap_or_else(|| panic!("no trait {trait_name} in {path}"))
}

/// Every fn of the impl of `trait_name` for `observer` in the observers'
/// file.
fn observer_fns(trait_name: &str, observer: &str) -> BTreeSet<String> {
    let path = "crates/host-core/src/gate_observer.rs";
    let file = parse(path);
    let found = file.items.iter().find_map(|item| match item {
        syn::Item::Impl(i) => {
            let names_trait = i
                .trait_
                .as_ref()
                .and_then(|(_, path, _)| path.segments.last())
                .is_some_and(|segment| segment.ident == trait_name);
            let for_observer = matches!(&*i.self_ty, syn::Type::Path(p)
                if p.path.segments.last().is_some_and(|s| s.ident == observer));
            (names_trait && for_observer).then(|| {
                i.items
                    .iter()
                    .filter_map(|item| match item {
                        syn::ImplItem::Fn(f) => Some(f.sig.ident.to_string()),
                        _ => None,
                    })
                    .collect::<BTreeSet<_>>()
            })
        }
        _ => None,
    });
    found.unwrap_or_else(|| panic!("no impl {trait_name} for {observer} in {path}"))
}

fn parse(path: &str) -> syn::File {
    let full = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(path);
    let source =
        std::fs::read_to_string(&full).unwrap_or_else(|err| panic!("{}: {err}", full.display()));
    syn::parse_file(&source).unwrap_or_else(|err| panic!("{}: {err}", full.display()))
}

#[test]
fn every_adapter_method_is_forwarded_through_the_gate() {
    let traits = [
        (
            "crates/cal-core/src/adapter.rs",
            "CalendarFeature",
            "ObservedCalendar",
        ),
        (
            "crates/cal-core/src/adapter.rs",
            "TasksFeature",
            "ObservedTasks",
        ),
        (
            "crates/cal-core/src/adapter.rs",
            "ContactsFeature",
            "ObservedContacts",
        ),
        ("crates/vc-core/src/lib.rs", "VcAdapter", "ObservedVc"),
    ];
    for (path, trait_name, observer) in traits {
        let declared = trait_fns(path, trait_name);
        let forwarded = observer_fns(trait_name, observer);
        let missing: Vec<_> = declared.difference(&forwarded).collect();
        assert!(
            missing.is_empty(),
            "{observer} leaves {missing:?} of {trait_name} to the trait default"
        );
        assert!(!declared.is_empty(), "{trait_name} read no methods");
    }
    // The sync one the gate must never miss.
    assert!(trait_fns("crates/vc-core/src/lib.rs", "VcAdapter").contains("can_list_meetings"));
}
