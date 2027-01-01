use cal_core::licences::Licences;

use super::*;

fn metadata(packages: Value, nodes: Value) -> Metadata {
    let resolve = json!({ "nodes": nodes });
    let said = json!({ "workspace_root": "/", "packages": packages, "resolve": resolve });
    serde_json::from_value(said).unwrap()
}

fn package(name: &str, kind: &str) -> Value {
    json!({
        "id": name, "name": name, "version": "1.0.0", "authors": [],
        "manifest_path": format!("/{name}/Cargo.toml"), "targets": [{ "kind": [kind] }]
    })
}

fn node(name: &str, needs: &[(&str, &[Option<&str>])]) -> Value {
    let deps = needs.iter().map(|(pkg, kinds)| {
        let kinds: Vec<Value> = kinds.iter().map(|it| json!({ "kind": it })).collect();
        json!({ "pkg": pkg, "dep_kinds": kinds })
    });
    json!({ "id": name, "deps": deps.collect::<Vec<_>>() })
}

/// What an app runs with is passed on, and what helped to build or to test it is not.
#[test]
fn only_what_goes_into_the_app_counts() {
    let names = ["app", "used", "below", "builds", "both", "tests", "other"];
    let mut packages: Vec<Value> = names.iter().map(|it| package(it, "lib")).collect();
    packages.push(package("macro", "proc-macro"));
    packages.push(package("of a macro", "lib"));
    let said = metadata(
        json!(packages),
        json!([
            node(
                "app",
                &[
                    ("used", &[None]),
                    ("builds", &[Some("build")]),
                    ("both", &[Some("build"), None]),
                    ("tests", &[Some("dev")]),
                    ("macro", &[None])
                ]
            ),
            // They may need each other.
            node("used", &[("below", &[None])]),
            node("below", &[("used", &[None])]),
            node("both", &[]),
            node("macro", &[("of a macro", &[None])])
        ]),
    );
    let used = said.used_by(&["app"]);
    let mut used: Vec<&str> = used.iter().map(|it| &*it.name).collect();
    used.sort_unstable();
    assert_eq!(used, ["app", "below", "both", "used"]);
}

/// A package finds another one below itself first, then beside each it is in. What a folder of
/// ours needs counts, and the folder itself is none from others.
#[test]
fn an_npm_package_is_found_where_npm_finds_it() {
    let lock: Lock = serde_json::from_value(json!({
        "packages": {
            "": {
                "dependencies": { "a": "1", "@scope/b": "1", "tool": "1", "ours": "1" },
                "peerDependencies": { "host": "1" }
            },
            "node_modules/a": {
                "dependencies": { "c": "1" },
                "peerDependencies": { "peer": "1", "nowhere": "1" }
            },
            "node_modules/a/node_modules/c": { "dependencies": { "d": "2" } },
            "node_modules/a/node_modules/d": {},
            "node_modules/@scope/b": { "optionalDependencies": { "c": "1", "d": "1" } },
            "node_modules/c": {},
            "node_modules/d": {},
            "node_modules/host": {},
            "node_modules/peer": {},
            "node_modules/tool": { "dependencies": { "of a tool": "1" } },
            "node_modules/of a tool": {},
            "node_modules/tests": {},
            "node_modules/ours": { "resolved": "core/ours", "link": true },
            "core/ours": { "dependencies": { "below": "1" } },
            "node_modules/below": {}
        }
    }))
    .unwrap();
    let used = lock.used(&["tool"]);
    let mut used: Vec<&str> = used.iter().map(String::as_str).collect();
    used.sort_unstable();
    let expected = [
        "node_modules/@scope/b",
        "node_modules/a",
        "node_modules/a/node_modules/c",
        "node_modules/a/node_modules/d",
        "node_modules/below",
        "node_modules/c",
        "node_modules/d",
        "node_modules/peer",
    ];
    assert_eq!(used, expected);
}

/// The files of a library are its texts, and those of what it took over as well. Where there is
/// a choice, the short licence is enough.
#[test]
fn a_library_is_passed_on_with_its_texts() {
    let folder = tempfile::tempdir().unwrap();
    let files = [
        ("LICENSE-APACHE", "Apache"),
        ("LICENSE-Apache-2.0_WITH_LLVM-exception", "LLVM"),
        ("LICENSE.MIT", "MIT"),
        ("LICENSE-THIRD-PARTY", "Third"),
        ("NOTICE", "Notice"),
        ("COPYING-2.0", "Two"),
        ("license.rs", "fn code() {}"),
        ("README.md", "Read me"),
        ("LICENSES/ISC.txt", "ISC"),
        ("licences/list.json", "[]"),
        ("vendor/c/LICENSE-APACHE", "Taken over"),
        ("vendor/c/code.c", "code"),
        ("node_modules/other/LICENSE", "Other"),
    ];
    for (name, text) in files {
        let file = folder.path().join(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }
    let texts = |licence: &str, whole: bool| {
        let mut texts = texts_of("it", licence, Files::of(folder.path(), whole), "");
        texts.sort_unstable();
        texts
    };
    let chosen = ["ISC", "MIT", "Notice", "Taken over", "Third", "Two"];
    assert_eq!(texts("MIT OR Apache-2.0", true), chosen);
    assert_eq!(texts("Apache-2.0/MIT", true), chosen);
    let chosen = ["Apache", "LLVM", "MIT", "Notice", "Third", "Two"];
    assert_eq!(texts("MIT OR ISC", false), chosen);
    let all = [
        "Apache",
        "ISC",
        "LLVM",
        "MIT",
        "Notice",
        "Taken over",
        "Third",
        "Two",
    ];
    assert_eq!(texts("MIT AND ISC", true), all);
    assert_eq!(texts("Apache-2.0", true), all);

    // Without a file the known text stands in, with who wrote it.
    let none = |licence: &str, holder: &str| texts_of("it", licence, Files::default(), holder);
    let mit = none("Zlib OR Apache-2.0 OR MIT", "Ada");
    assert!(
        mit[0].starts_with("Copyright (c) Ada\n\nPermission is hereby granted"),
        "{mit:?}"
    );
    assert!(none("MIT/Apache-2.0", " ")[0].starts_with("Copyright (c) the authors of it\n"));
    let both = none("(Apache-2.0 OR MIT) AND BSD-3-Clause", "Ada");
    assert_eq!(both.len(), 2);
    assert!(both[1].contains("Redistribution and use"));
}

/// What no file of the library itself is about gets the known text: its one file is about the
/// other licence, or belongs to something it took over.
#[test]
fn a_text_that_is_missing_is_added() {
    let folder = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| {
        let file = folder.path().join(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    };
    let texts = |licence| texts_of("it", licence, Files::of(folder.path(), true), "Ada");
    write("LICENSE.spdx", "PackageName: it");
    write("vendor/LICENSE", "Taken over");
    let both = texts("MIT");
    assert_eq!(both.len(), 2, "{both:?}");
    assert!(both[0].starts_with("Copyright (c) Ada"));
    assert_eq!(both[1], "Taken over");
    write("LICENSE.MIT", "Own");
    assert_eq!(texts("MIT"), ["Own", "Taken over"]);
    assert_eq!(texts("MIT OR BSD-3-Clause"), ["Own", "Taken over"]);
    let both = texts("BSD-3-Clause AND MIT");
    assert_eq!(both[1..], ["Own", "Taken over"]);
    assert!(both[0].contains("endorse"), "{both:?}");
    // One that names none is about all of them.
    write("LICENSE", "All");
    assert_eq!(texts("BSD-3-Clause AND MIT"), ["All", "Own", "Taken over"]);
    let with = known("Apache-2.0 WITH LLVM-exception", "Ada").unwrap();
    assert!(with[0].contains("Apache License") && with[1].contains("LLVM Exceptions"));
}

/// Our own crates are no libraries: not the app itself, whatever licence lies beside it, and
/// none that has no licence file. One that was taken over is.
#[test]
fn our_own_crates_are_none_of_the_libraries() {
    let folder = tempfile::tempdir().unwrap();
    let names = |source: Option<&str>, is_root: bool| {
        let package: Package = serde_json::from_value(json!({
            "id": "it", "name": "it", "version": "1.0.0", "authors": [], "targets": [],
            "manifest_path": folder.path().join("Cargo.toml"), "source": source, "license": "MIT"
        }))
        .unwrap();
        let mut list = List::default();
        list.add_crate(&package, is_root);
        let names = list.libraries.into_keys().map(|(name, _)| name);
        names.collect::<Vec<_>>()
    };
    let adapter = Some("git+https://github.com/aperio-cal/caldav?tag=v1#1");
    let other = Some("registry+https://github.com/rust-lang/crates.io-index");
    assert!(names(None, false).is_empty());
    assert!(names(adapter, false).is_empty());
    assert_eq!(names(other, false), ["it"]);
    fs::write(folder.path().join("LICENSE-MIT"), "MIT").unwrap();
    assert!(names(None, true).is_empty());
    assert_eq!(names(None, false), ["it"]);
}

/// The npm packages come with what they say of themselves. A build that is passed on needs all
/// of them but those for another system.
#[test]
fn the_npm_packages_are_read_where_they_are_installed() {
    let folder = tempfile::tempdir().unwrap();
    let list = |is_passed_on: bool| {
        let mut list = List::default();
        list.packages_for(folder.path(), &["tool"], is_passed_on);
        Licences::read(&list.said().to_string())
    };
    let stops = || {
        let asked = std::panic::AssertUnwindSafe(|| drop(list(true)));
        let why = std::panic::catch_unwind(asked).expect_err("it stops");
        let why = why.downcast_ref::<String>().cloned();
        why.unwrap_or_else(|| "the licences of the npm packages are missing".into())
    };
    assert!(list(false).libraries().is_empty());
    assert!(stops().contains("npm packages are missing"));

    let write = |name: &str, said: Value| {
        let file = folder.path().join(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, said.to_string()).unwrap();
    };
    let needs = json!({ "a": "1", "tool": "1", "late": "1", "elsewhere": "1" });
    let places = json!({
        "": { "dependencies": needs }, "node_modules/a": {}, "node_modules/tool": {},
        "node_modules/late": {}, "node_modules/elsewhere": { "optional": true }
    });
    write("package-lock.json", json!({ "packages": places }));
    let author = json!({ "name": "Ada" });
    write(
        "node_modules/a/package.json",
        json!({ "name": "a", "version": "1.2.3", "license": "MIT", "author": author }),
    );
    write("node_modules/tool/package.json", json!({ "name": "tool" }));
    let read = list(false);
    let rows = read.libraries();
    assert_eq!((rows.len(), &*rows[0].title), (1, "a 1.2.3"));
    assert_eq!(&*rows[0].licence, "MIT");
    assert!(read.text(0).unwrap().starts_with("Copyright (c) Ada\n"));
    assert!(stops().contains("node_modules/late is not installed"));
    write(
        "node_modules/late/package.json",
        json!({ "name": "late", "version": "1.0.0", "license": "ISC" }),
    );
    fs::write(folder.path().join("node_modules/late/LICENSE"), "Late").unwrap();
    assert_eq!(list(true).libraries().len(), 2);
}

#[test]
#[should_panic(expected = "it brings no licence text")]
fn a_library_without_a_text_stops_the_build() {
    texts_of("it", "Strange-1.0", Files::default(), "Ada");
}

/// A text is broken where its lines were full, and not where a line ends on purpose. What was
/// drawn with signs goes.
#[test]
fn a_text_loses_the_breaks_of_its_page() {
    let page = "\
        The Licence\n===========\n\n\
        Copyright (c) 2020 Ada, who wrote most of what there is in here\n\
        Copyright (c) 2021 Bo\n(c) Cy\n\n\n\
        Permission is hereby granted to anybody who gets a copy of\n  \
        this software to do with it whatever they like, as long as\n\
        they say so:\n\
        1. to everybody who asks them for it, and to those as well\n\
        who do not\n\
        2. in writing\n\n\
        ************************************************************\n\
        *                                                          *\n\
        *  No warranty. This is provided as it is, and whoever     *\n\
        *  uses it does so at their own risk.                      *\n\
        *                                                          *\n\
        ************************************************************\n";
    let expected = "\
        The Licence\n\n\
        Copyright (c) 2020 Ada, who wrote most of what there is in here\n\
        Copyright (c) 2021 Bo\n(c) Cy\n\n\
        Permission is hereby granted to anybody who gets a copy of \
        this software to do with it whatever they like, as long as \
        they say so:\n\
        1. to everybody who asks them for it, and to those as well \
        who do not\n\
        2. in writing\n\n\
        No warranty. This is provided as it is, and whoever \
        uses it does so at their own risk.";
    assert_eq!(unwrapped(page), expected);
}

/// What is written here is what the apps read, and a text many share is there once.
#[test]
fn the_core_reads_the_list() {
    let mut list = List::default();
    let texts = |it: &[&str]| it.iter().map(|it| (*it).to_owned()).collect();
    list.add("b", "2.0", "MIT".into(), None, texts(&["One\ntext", "Two"]));
    list.add(
        "a",
        "",
        "ISC".into(),
        Some("https://a.example".into()),
        texts(&["One text"]),
    );
    let read = Licences::read(&list.said().to_string());
    let rows = read.libraries();
    assert_eq!((&*rows[0].title, &*rows[0].licence), ("a", "ISC"));
    assert_eq!(rows[0].source.as_deref(), Some("https://a.example"));
    assert_eq!(rows[1].title, "b 2.0");
    assert_eq!(read.text(0).as_deref(), Some("One text"));
    assert_eq!(read.text(1).as_deref(), Some("One text\n\nTwo"));
}

/// What no lockfile knows is named with its licence, or with what there is to say instead.
#[test]
fn a_library_is_named_by_hand() {
    let file = tempfile::NamedTempFile::new().unwrap();
    let source = "https://a.example";
    let named = json!([
        { "name": "a", "licence": "BSD-2-Clause", "source": source, "holder": "Ada" },
        { "name": "b", "licence": "Own", "source": source, "holder": "Bo", "text": "See there." }
    ]);
    fs::write(file.path(), named.to_string()).unwrap();
    let mut list = List::default();
    list.named_in(file.path());
    let read = Licences::read(&list.said().to_string());
    let known = read.text(0).unwrap();
    assert!(known.starts_with("Copyright (c) Ada.") && !known.contains("endorse"));
    assert_eq!(read.text(1).as_deref(), Some("See there."));
}

/// The engine every app has in it. Our own crates are none of its libraries, and what one of
/// them took over is, as is what comes with Rust.
#[test]
fn the_libraries_of_the_engine_are_found() {
    let target = match cfg!(windows) {
        true => "x86_64-pc-windows-msvc",
        false => "x86_64-unknown-linux-gnu",
    };
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.toml");
    let mut list = List::default();
    list.crates(manifest, &["aperio-host"], target);
    let names: HashSet<&str> = list.libraries.keys().map(|(name, _)| &**name).collect();
    for there in [
        "serde",
        "rrule",
        "tzdata",
        "Unicode CLDR",
        "rusqlite",
        "Rust standard library",
    ] {
        assert!(names.contains(there), "{there}: {names:?}");
    }
    for missing in ["cal-core", "aperio-host", "serde_derive", "syn", "tempfile"] {
        assert!(!names.contains(missing), "{missing}");
    }
    let rrule = list.libraries.iter().find(|((name, _), _)| name == "rrule");
    assert!(rrule.unwrap().1.texts[0].contains("Permission is hereby granted"));
}
