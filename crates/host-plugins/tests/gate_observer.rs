//! The account gate's observers forward every method of the four adapter
//! traits (stage 1b-1b-3, `host-core/src/gate_observer.rs`): a method left
//! to its trait default would answer that default instead of asking the
//! adapter. A busy calendar's `can_list_meetings` answering `false` would
//! drop a meeting calendar without a word, and an unforwarded write would
//! say "not supported". Each forward must call the same method of the
//! adapter, once, and name its trait's family where it asks the provider: a
//! delete of a list sent as a delete of a task, or a contacts wait held for
//! the calendars, would compile alike. Read from the sources, so a method
//! added to a trait fails here until its observer forwards it. Whether a
//! success lifts the gate is a decision about the gate (G3), so the table
//! below names it once more: a method moved from one answer to the other
//! fails here until the table says so too.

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

/// The calls whose success lifts nothing (`Answer::Maybe` in the
/// observer): they may answer from memory, a default or a slot the plugin
/// left empty, or are left out as rare. Every other call that asks lifts
/// the gate when it succeeds; a sync method names no answer.
const LIFTS_NOTHING: [&str; 18] = [
    "current_user",
    "current_user_email",
    "get_contact_photo",
    "get_contacts",
    "get_free_busy",
    "get_meeting",
    "get_series_rows",
    "invalidate_contacts_cache",
    "list_calendars",
    "list_contact_lists",
    "list_sections",
    "list_task_list_members",
    "list_task_list_shares",
    "list_task_lists",
    "resolve_meeting",
    "search_contacts",
    "search_users",
    "whole_contact",
];

/// The calls that always ask and change nothing (`Answer::Provider`). What is
/// in neither table changes something at the provider (`Answer::Write`): it lifts
/// the gate as these do, and goes before them where you wait for it (stage 4-4).
const READS: [&str; 9] = [
    "created_contact_id",
    "created_event_id",
    "created_task_id",
    "get_contacts_delta",
    "get_events",
    "get_events_delta",
    "get_tasks",
    "get_tasks_delta",
    "list_meetings",
];

/// What one forward does: the methods it calls on `self.inner`, the
/// families it names, and the answers (`Answer::…`) it names.
#[derive(Debug, Default, PartialEq)]
struct Forward {
    inner_calls: Vec<String>,
    families: BTreeSet<String>,
    answers: BTreeSet<String>,
    asks: bool,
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
        let segments: Vec<String> = path
            .path
            .segments
            .iter()
            .map(|s| s.ident.to_string())
            .collect();
        if let [kind, answer] = segments.as_slice() {
            if kind == "Answer" {
                self.answers.insert(answer.clone());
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
                            let mut forward = Forward {
                                asks: f.sig.asyncness.is_some(),
                                ..Forward::default()
                            };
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
    let mut lifting_nothing = BTreeSet::new();
    let mut reads = BTreeSet::new();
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
            // A sync method asks nobody, so nothing waits for a family.
            let family = family.filter(|_| forward.asks);
            let families: BTreeSet<String> = family.into_iter().map(str::to_owned).collect();
            assert_eq!(
                forward.families, families,
                "{observer}::{name} must name its trait's family where it asks"
            );
            let answer = if !forward.asks {
                None
            } else if LIFTS_NOTHING.contains(&name.as_str()) {
                lifting_nothing.insert(name.clone());
                Some("Maybe")
            } else if READS.contains(&name.as_str()) {
                reads.insert(name.clone());
                Some("Provider")
            } else {
                Some("Write")
            };
            let answers: BTreeSet<String> = answer.into_iter().map(str::to_owned).collect();
            assert_eq!(
                forward.answers, answers,
                "{observer}::{name} must name the answer the table gives it"
            );
        }
    }
    let table: BTreeSet<String> = LIFTS_NOTHING.iter().map(|name| name.to_string()).collect();
    assert_eq!(
        lifting_nothing, table,
        "every call the table names lifts nothing in its observer"
    );
    let table: BTreeSet<String> = READS.iter().map(|name| name.to_string()).collect();
    assert_eq!(
        reads, table,
        "every read the table names is one in its observer"
    );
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

/// The name the last `let` of `block` binds to `self.<watched>(..)`; `None`
/// where none does, or a later `let` binds that name to something else.
fn watched_binding(block: &syn::Block, watched: &str) -> Option<String> {
    let mut bound = None;
    for stmt in &block.stmts {
        let syn::Stmt::Local(local) = stmt else {
            continue;
        };
        let pat = match &local.pat {
            syn::Pat::Type(typed) => &*typed.pat,
            pat => pat,
        };
        let syn::Pat::Ident(name) = pat else {
            continue;
        };
        let name = name.ident.to_string();
        let from_watch = local.init.as_ref().is_some_and(|init| {
            matches!(&*init.expr, syn::Expr::MethodCall(call)
                if call.method == watched
                    && matches!(&*call.receiver, syn::Expr::Path(p) if p.path.is_ident("self")))
        });
        if from_watch {
            bound = Some(name);
        } else if bound.as_deref() == Some(name.as_str()) {
            bound = None;
        }
    }
    bound
}

/// The value of every two-argument `.insert(..)` in a body, by its name;
/// anything that is not a plain name reads as `<not a name>`.
#[derive(Default)]
struct Inserted(Vec<String>);

impl<'ast> Visit<'ast> for Inserted {
    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        if call.method == "insert" && call.args.len() == 2 {
            let value = match &call.args[1] {
                syn::Expr::Path(p) => p.path.get_ident().map(|ident| ident.to_string()),
                _ => None,
            };
            self.0
                .push(value.unwrap_or_else(|| "<not a name>".to_string()));
        }
        syn::visit::visit_expr_method_call(self, call);
    }
}

/// Whether a function is there for tests only: it opens nothing a host uses.
fn only_in_tests(f: &syn::ImplItemFn) -> bool {
    f.attrs.iter().any(|a| {
        a.path().is_ident("cfg")
            && a.parse_args::<syn::Path>()
                .is_ok_and(|under| under.is_ident("test"))
    })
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
            syn::ImplItem::Fn(f) if !only_in_tests(f) => Some(f),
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
        // And what it stores is what the watch returned, not the adapter
        // beside it.
        let bound = watched_binding(&f.block, watched)
            .unwrap_or_else(|| panic!("AdapterRegistry::{insert} binds no {watched}"));
        let mut inserted = Inserted::default();
        inserted.visit_block(&f.block);
        assert_eq!(
            inserted.0,
            vec![bound],
            "AdapterRegistry::{insert} stores something else than {watched} returned"
        );
    }
    // Only these store into the adapter maps: each insert_* its own map,
    // the host's own adapters (they ask no provider), the meeting calendar
    // (it reads through the watched meeting adapter), and the drop on
    // unregistering.
    let mut writes = BTreeMap::new();
    for f in &registry {
        let mut stores = Stores::default();
        stores.visit_block(&f.block);
        if !stores.0.is_empty() {
            writes.insert(f.sig.ident.to_string(), stores.0);
        }
    }
    let maps = |names: &[&str]| names.iter().map(|name| name.to_string()).collect();
    let expected: BTreeMap<String, BTreeSet<String>> = [
        ("insert_calendar", maps(&["external_cal"])),
        ("insert_tasks", maps(&["external_tasks"])),
        ("insert_contacts", maps(&["external_contacts"])),
        ("insert_vc", maps(&["external_vc"])),
        (
            "register_host_adapter",
            maps(&["external_cal", "external_tasks"]),
        ),
        ("register_host_contacts", maps(&["external_contacts"])),
        ("place_surfaces", maps(&["external_cal"])),
        (
            "drop_adapters",
            maps(&[
                "external_cal",
                "external_contacts",
                "external_tasks",
                "external_vc",
            ]),
        ),
    ]
    .into_iter()
    .map(|(name, maps)| (name.to_string(), maps))
    .collect();
    assert_eq!(
        writes, expected,
        "an adapter map of the registry is written outside the watched paths"
    );
    // A plugin's surface is opened only to be watched, or by the probe,
    // which asks with a form's values and stores nothing.
    let mut opened = BTreeMap::new();
    for f in &registry {
        let mut built = Built::default();
        built.visit_block(&f.block);
        let ffi: BTreeSet<String> = built
            .0
            .into_iter()
            .filter(|path| path.starts_with("Ffi") && path.ends_with("Adapter::new"))
            .collect();
        if !ffi.is_empty() {
            opened.insert(f.sig.ident.to_string(), ffi);
        }
    }
    let paths = |names: &[&str]| names.iter().map(|name| name.to_string()).collect();
    let expected: BTreeMap<String, BTreeSet<String>> = [
        ("insert_calendar", paths(&["FfiCalendarAdapter::new"])),
        ("insert_tasks", paths(&["FfiTasksAdapter::new"])),
        ("insert_contacts", paths(&["FfiContactsAdapter::new"])),
        ("insert_vc", paths(&["FfiVcAdapter::new"])),
        (
            "probe_account",
            paths(&["FfiCalendarAdapter::new", "FfiTasksAdapter::new"]),
        ),
    ]
    .into_iter()
    .map(|(name, paths)| (name.to_string(), paths))
    .collect();
    assert_eq!(
        opened, expected,
        "a plugin's surface is opened outside the watched paths"
    );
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

/// The adapter maps (`self.external_…`) a fn body takes the write lock of.
#[derive(Default)]
struct Stores(BTreeSet<String>);

impl<'ast> Visit<'ast> for Stores {
    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        if call.method == "write" {
            if let syn::Expr::Field(field) = &*call.receiver {
                let on_self = matches!(&*field.base, syn::Expr::Path(p) if p.path.is_ident("self"));
                if let (true, syn::Member::Named(name)) = (on_self, &field.member) {
                    let name = name.to_string();
                    if name.starts_with("external_") {
                        self.0.insert(name);
                    }
                }
            }
        }
        syn::visit::visit_expr_method_call(self, call);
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
