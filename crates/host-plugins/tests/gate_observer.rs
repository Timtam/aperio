//! The account gate's observers forward every method of the four adapter
//! traits (stage 1b-1b-3, `host-core/src/gate_observer.rs`): a method left
//! to its trait default would answer that default instead of asking the
//! adapter. A busy calendar's `can_list_meetings` answering `false` would
//! drop a meeting calendar without a word, and an unforwarded write would
//! say "not supported". Each forward must call the same method of the
//! adapter, once, and name its trait's family: a delete of a list sent as a
//! delete of a task, or a contacts wait held for the calendars, would
//! compile alike. Read from the sources, so a method added to a trait fails
//! here until its observer forwards it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use syn::visit::Visit;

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

/// What one forward does: the methods it calls on `self.inner`, and the
/// families it names.
#[derive(Debug, Default, PartialEq)]
struct Forward {
    inner_calls: Vec<String>,
    families: BTreeSet<String>,
}

impl<'ast> Visit<'ast> for Forward {
    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        let on_inner = matches!(&*call.receiver, syn::Expr::Field(field)
            if matches!(&field.member, syn::Member::Named(name) if name == "inner")
                && matches!(&*field.base, syn::Expr::Path(base) if base.path.is_ident("self")));
        if on_inner {
            self.inner_calls.push(call.method.to_string());
        }
        syn::visit::visit_expr_method_call(self, call);
    }

    fn visit_expr_path(&mut self, path: &'ast syn::ExprPath) {
        if let Some(ident) = path.path.get_ident() {
            let name = ident.to_string();
            if ["CALENDARS", "TASKS", "CONTACTS"].contains(&name.as_str()) {
                self.families.insert(name);
            }
        }
        syn::visit::visit_expr_path(self, path);
    }
}

/// Every fn of the impl of `trait_name` for `observer` in the observers'
/// file, with what it does.
fn observer_fns(trait_name: &str, observer: &str) -> BTreeMap<String, Forward> {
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
                        syn::ImplItem::Fn(f) => {
                            let mut forward = Forward::default();
                            forward.visit_block(&f.block);
                            Some((f.sig.ident.to_string(), forward))
                        }
                        _ => None,
                    })
                    .collect::<BTreeMap<_, _>>()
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
            Some("CALENDARS"),
        ),
        (
            "crates/cal-core/src/adapter.rs",
            "TasksFeature",
            "ObservedTasks",
            Some("TASKS"),
        ),
        (
            "crates/cal-core/src/adapter.rs",
            "ContactsFeature",
            "ObservedContacts",
            Some("CONTACTS"),
        ),
        // A meeting provider's calls have no family.
        ("crates/vc-core/src/lib.rs", "VcAdapter", "ObservedVc", None),
    ];
    for (path, trait_name, observer, family) in traits {
        let declared = trait_fns(path, trait_name);
        let forwarded = observer_fns(trait_name, observer);
        let names: BTreeSet<String> = forwarded.keys().cloned().collect();
        let missing: Vec<_> = declared.difference(&names).collect();
        assert!(
            missing.is_empty(),
            "{observer} leaves {missing:?} of {trait_name} to the trait default"
        );
        assert!(!declared.is_empty(), "{trait_name} read no methods");
        for (name, forward) in &forwarded {
            assert_eq!(
                forward.inner_calls,
                std::slice::from_ref(name),
                "{observer}::{name} must call the adapter's {name} once, and nothing else"
            );
            let families: BTreeSet<String> = family.into_iter().map(str::to_owned).collect();
            assert_eq!(
                forward.families, families,
                "{observer}::{name} must name its trait's family"
            );
        }
    }
    // The sync one the gate must never miss.
    assert!(trait_fns("crates/vc-core/src/lib.rs", "VcAdapter").contains("can_list_meetings"));
}

/// The methods `self` calls in a fn body.
#[derive(Default)]
struct SelfCalls(BTreeSet<String>);

impl<'ast> Visit<'ast> for SelfCalls {
    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        if matches!(&*call.receiver, syn::Expr::Path(p) if p.path.is_ident("self")) {
            self.0.insert(call.method.to_string());
        }
        syn::visit::visit_expr_method_call(self, call);
    }
}

#[test]
fn every_surface_the_registry_opens_is_watched() {
    let path = "crates/host-core/src/registry.rs";
    let file = parse(path);
    let registry = file
        .items
        .iter()
        .filter_map(|item| match item {
            syn::Item::Impl(i)
                if i.trait_.is_none()
                    && matches!(&*i.self_ty, syn::Type::Path(p)
                        if p.path.is_ident("AdapterRegistry")) =>
            {
                Some(i)
            }
            _ => None,
        })
        .flat_map(|i| i.items.iter())
        .filter_map(|item| match item {
            syn::ImplItem::Fn(f) => Some(f),
            _ => None,
        })
        .collect::<Vec<_>>();
    for (insert, watched) in [
        ("insert_calendar", "watched_calendar"),
        ("insert_tasks", "watched_tasks"),
        ("insert_contacts", "watched_contacts"),
        ("insert_vc", "watched_vc"),
    ] {
        let f = registry
            .iter()
            .find(|f| f.sig.ident == insert)
            .unwrap_or_else(|| panic!("no AdapterRegistry::{insert} in {path}"));
        let mut calls = SelfCalls::default();
        calls.visit_block(&f.block);
        assert!(
            calls.0.contains(watched),
            "AdapterRegistry::{insert} stores its adapter without {watched}"
        );
    }
    // Each watched_* puts its adapter behind the observer of its kind.
    for (watched, observer) in [
        ("watched_calendar", "ObservedCalendar"),
        ("watched_tasks", "ObservedTasks"),
        ("watched_contacts", "ObservedContacts"),
        ("watched_vc", "ObservedVc"),
    ] {
        let f = registry
            .iter()
            .find(|f| f.sig.ident == watched)
            .unwrap_or_else(|| panic!("no AdapterRegistry::{watched} in {path}"));
        let mut built = Built::default();
        built.visit_block(&f.block);
        assert!(
            built.0.contains(&format!("{observer}::new")),
            "AdapterRegistry::{watched} builds no {observer}"
        );
    }
}

/// The `Type::fn` paths a fn body calls.
#[derive(Default)]
struct Built(BTreeSet<String>);

impl<'ast> Visit<'ast> for Built {
    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        if let syn::Expr::Path(path) = &*call.func {
            let segments: Vec<String> = path
                .path
                .segments
                .iter()
                .map(|s| s.ident.to_string())
                .collect();
            if segments.len() >= 2 {
                self.0.insert(segments[segments.len() - 2..].join("::"));
            }
        }
        syn::visit::visit_expr_call(self, call);
    }
}
