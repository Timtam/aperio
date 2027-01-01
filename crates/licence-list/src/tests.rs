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
