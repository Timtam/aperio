//! No Rust outside the core writes a refusal's, a leftover's or a wait's
//! text by hand (stage 2-2c, DESIGN-write-operations.md §9.5): an error
//! says what it is as data ([`cal_core::WriteError`]), built through the
//! core's constructors, and the core alone renders the text the shells read.
//! A literal that starts with a token, or that names a wait, would put text
//! where a host reads data, and that error would miss every classifier.
//!
//! Parses every Rust file of the workspace's crates and of the desktop host,
//! but the core's own sources, which hold the token tables and the one
//! renderer. Test code is skipped: items under a test-only `cfg` (`test`, a
//! `test-*` feature, `all` naming one, `any` naming only such), files of a
//! `tests` directory, and `tests.rs` / `*_tests.rs` files, which only a
//! test-only `mod` reaches. Expected texts in tests stay literal.
//!
//! It reads literals: strings and byte strings, in code, in macro bodies and
//! in attribute arguments (`#[error("…")]`), doc comments aside. Text built
//! from pieces (`format!` around `WriteRefusal::token`, `concat!`) it cannot
//! see; review keeps that out.

use std::path::{Path, PathBuf};

use syn::visit::Visit;

/// The words a refusal, a leftover or a read refusal starts its text with.
fn tokens() -> Vec<&'static str> {
    let mut tokens: Vec<&str> = cal_core::WriteRefusal::ALL
        .iter()
        .map(|refusal| refusal.token())
        .collect();
    tokens.extend(
        [
            cal_core::WriteLeftover::CreatedMayStand,
            cal_core::WriteLeftover::PartlySaved,
        ]
        .map(cal_core::WriteLeftover::token),
    );
    tokens.push(cal_core::ReadRefusal::TokenRefused.token());
    tokens
}

/// Whether a literal reads as marker text: a token followed by `:` or by
/// nothing, or a wait word anywhere.
fn is_marker_text(text: &str, tokens: &[&str]) -> bool {
    let trimmed = text.trim_start();
    text.contains("wait=")
        || tokens.iter().any(|token| {
            trimmed
                .strip_prefix(token)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with(':'))
        })
}

/// Whether a `cfg` predicate holds only under test: `test` itself, a
/// `test-*` feature (test helpers other crates' tests switch on), an `all`
/// naming one, or an `any` naming nothing else. `not(test)` and
/// `any(windows, test)` are production.
fn test_only(meta: &syn::Meta) -> bool {
    match meta {
        syn::Meta::Path(path) => path.is_ident("test"),
        syn::Meta::NameValue(pair) => {
            pair.path.is_ident("feature")
                && matches!(&pair.value, syn::Expr::Lit(syn::ExprLit { lit: syn::Lit::Str(name), .. })
                    if name.value().starts_with("test-"))
        }
        syn::Meta::List(list) if list.path.is_ident("any") || list.path.is_ident("all") => {
            let Ok(inner) = list.parse_args_with(
                syn::punctuated::Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated,
            ) else {
                return false;
            };
            if list.path.is_ident("all") {
                inner.iter().any(test_only)
            } else {
                !inner.is_empty() && inner.iter().all(test_only)
            }
        }
        syn::Meta::List(_) => false,
    }
}

fn is_test_item(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|attr| {
        attr.path().is_ident("cfg") && attr.parse_args::<syn::Meta>().is_ok_and(|m| test_only(&m))
            || attr.path().is_ident("test")
    })
}

struct Finder<'a> {
    tokens: &'a [&'a str],
    found: Vec<String>,
}

impl Finder<'_> {
    fn check(&mut self, text: &str) {
        if is_marker_text(text, self.tokens) {
            self.found.push(text.to_owned());
        }
    }

    /// A macro's body, or an attribute's arguments, are tokens, not syntax:
    /// every string and byte string literal in them.
    fn check_tokens(&mut self, tokens: proc_macro2::TokenStream) {
        for tree in tokens {
            match tree {
                proc_macro2::TokenTree::Literal(literal) => {
                    match syn::parse_str::<syn::Lit>(&literal.to_string()) {
                        Ok(syn::Lit::Str(text)) => self.check(&text.value()),
                        Ok(syn::Lit::ByteStr(bytes)) => {
                            self.check(&String::from_utf8_lossy(&bytes.value()))
                        }
                        _ => {}
                    }
                }
                proc_macro2::TokenTree::Group(group) => self.check_tokens(group.stream()),
                _ => {}
            }
        }
    }
}

impl<'ast> Visit<'ast> for Finder<'_> {
    fn visit_item(&mut self, item: &'ast syn::Item) {
        let attrs = match item {
            syn::Item::Const(i) => &i.attrs,
            syn::Item::Enum(i) => &i.attrs,
            syn::Item::Fn(i) => &i.attrs,
            syn::Item::Impl(i) => &i.attrs,
            syn::Item::Macro(i) => &i.attrs,
            syn::Item::Mod(i) => &i.attrs,
            syn::Item::Static(i) => &i.attrs,
            syn::Item::Struct(i) => &i.attrs,
            syn::Item::Trait(i) => &i.attrs,
            syn::Item::Use(i) => &i.attrs,
            _ => return syn::visit::visit_item(self, item),
        };
        if !is_test_item(attrs) {
            syn::visit::visit_item(self, item);
        }
    }

    fn visit_impl_item_fn(&mut self, item: &'ast syn::ImplItemFn) {
        if !is_test_item(&item.attrs) {
            syn::visit::visit_impl_item_fn(self, item);
        }
    }

    fn visit_stmt(&mut self, stmt: &'ast syn::Stmt) {
        let skip = match stmt {
            syn::Stmt::Local(local) => is_test_item(&local.attrs),
            syn::Stmt::Macro(mac) => is_test_item(&mac.attrs),
            _ => false,
        };
        if !skip {
            syn::visit::visit_stmt(self, stmt);
        }
    }

    /// A doc comment may quote marker text, as it describes it; it writes
    /// none. Any other attribute's arguments are read as tokens: syn leaves
    /// a list's tokens unvisited, and `#[error("…")]` writes an error's text.
    fn visit_attribute(&mut self, attr: &'ast syn::Attribute) {
        match &attr.meta {
            _ if attr.path().is_ident("doc") => {}
            syn::Meta::List(list) => self.check_tokens(list.tokens.clone()),
            _ => syn::visit::visit_attribute(self, attr),
        }
    }

    fn visit_lit_str(&mut self, literal: &'ast syn::LitStr) {
        self.check(&literal.value());
    }

    fn visit_lit_byte_str(&mut self, literal: &'ast syn::LitByteStr) {
        self.check(&String::from_utf8_lossy(&literal.value()));
    }

    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        self.check_tokens(mac.tokens.clone());
    }
}

/// Every production Rust file under `dir`.
fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if path.is_dir() {
            if !matches!(name.as_str(), "tests" | "target" | "benches" | "examples") {
                rust_files(&path, out);
            }
        } else if name.ends_with(".rs") && name != "tests.rs" && !name.ends_with("_tests.rs") {
            out.push(path);
        }
    }
}

#[test]
fn no_production_rust_writes_marker_text_by_hand() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let core = root.join("crates/cal-core/src");
    let mut files = Vec::new();
    for crate_dir in std::fs::read_dir(root.join("crates")).unwrap().flatten() {
        rust_files(&crate_dir.path().join("src"), &mut files);
    }
    rust_files(&root.join("src-tauri/src"), &mut files);
    files.retain(|file| !file.starts_with(&core));
    assert!(
        files.len() > 200,
        "the walk found only {} files",
        files.len()
    );

    let tokens = tokens();
    let mut found = Vec::new();
    for file in &files {
        let source = std::fs::read_to_string(file).unwrap();
        let syntax =
            syn::parse_file(&source).unwrap_or_else(|err| panic!("{}: {err}", file.display()));
        let mut finder = Finder {
            tokens: &tokens,
            found: Vec::new(),
        };
        finder.visit_file(&syntax);
        let shown = file
            .strip_prefix(&root)
            .unwrap_or(file)
            .display()
            .to_string();
        found.extend(
            finder
                .found
                .into_iter()
                .map(|text| format!("{shown}: {text:?}")),
        );
    }
    assert!(
        found.is_empty(),
        "marker text written by hand, build it with cal_core's constructors:\n{}",
        found.join("\n")
    );
}

/// The guard sees what it is for: a token at the start, a wait anywhere, in
/// a literal and inside a macro; and lets the rest pass.
#[test]
fn the_guard_sees_marker_text_and_nothing_else() {
    let tokens = tokens();
    for text in [
        "server-refused: HTTP 403",
        "reply-only-invitation: {condition}",
        "provider-busy",
        "token-refused: {what}",
        "created-may-stand: {why}",
        "http-429 wait=600",
    ] {
        assert!(is_marker_text(text, &tokens), "{text}");
    }
    for text in [
        "server-refused-by-proxy",
        "the server refused",
        "provider-busy-elsewhere: x",
        "",
    ] {
        assert!(!is_marker_text(text, &tokens), "{text}");
    }
    let syntax: syn::File = syn::parse_str(
        r#"
        /// Says `server-refused: HTTP 403` where the server refused.
        fn production() -> String { format!("server-refused: {}", 1) }
        const WAIT: &str = "busy wait=5";
        #[cfg(test)]
        mod tests { fn t() { let _ = "provider-busy: http-429"; } }
        #[cfg(all(test, feature = "x"))]
        fn also_test() { let _ = "uid-taken"; }
        #[cfg(not(test))]
        fn production_too() { let _ = "uid-taken: x"; }
        #[cfg(any(windows, test))]
        fn production_on_windows() { let _ = "section-full: x"; }
        #[cfg(any(test, feature = "test-support"))]
        fn test_helper() { let _ = "uid-taken"; }
        #[derive(thiserror::Error)]
        enum E { #[error("server-refused: {0}")] Refused(String) }
        const BYTES: &[u8] = b"provider-busy: http-429";
        "#,
    )
    .unwrap();
    let mut finder = Finder {
        tokens: &tokens,
        found: Vec::new(),
    };
    finder.visit_file(&syntax);
    assert_eq!(
        finder.found,
        [
            "server-refused: {}",
            "busy wait=5",
            "uid-taken: x",
            "section-full: x",
            "server-refused: {0}",
            "provider-busy: http-429",
        ]
    );
}
