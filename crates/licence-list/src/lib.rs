//! Gathers the libraries an app is built from, each with its licences, while the app is built.
//!
//! Most of them may be passed on only with their copyright notice. So the build script of an app
//! asks cargo and npm what goes into this very build, and writes that with the texts into one
//! file, which the app takes in and reads with `cal_core::licences`:
//!
//! ```no_run
//! let mut list = licence_list::List::default();
//! list.crates("Cargo.toml", &["aperio"], &std::env::var("TARGET").unwrap());
//! list.write();
//! ```
//!
//! A library without any licence text stops the build: it would be passed on without one.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Deserialize;
use serde_json::{json, Value};

/// The name of the file [`List::write`] leaves in the build script's folder (`OUT_DIR`).
pub const FILE: &str = "licences.json";

/// The texts of licences some libraries name and do not bring along. `{holder}` is who wrote them.
const TEXTS: [(&str, &str); 7] = [
    ("MIT", include_str!("../texts/MIT.txt")),
    ("Apache-2.0", include_str!("../texts/Apache-2.0.txt")),
    ("BSD-2-Clause", include_str!("../texts/BSD-2-Clause.txt")),
    ("BSD-3-Clause", include_str!("../texts/BSD-3-Clause.txt")),
    ("MPL-2.0", include_str!("../texts/MPL-2.0.txt")),
    ("BSL-1.0", include_str!("../texts/BSL-1.0.txt")),
    ("Unicode-3.0", include_str!("../texts/Unicode-3.0.txt")),
];

/// What `WITH` adds to one of them.
const LLVM_EXCEPTION: &str = include_str!("../texts/LLVM-exception.txt");

/// Who wrote what Rust's own library is made of, for the systems the apps are built for. It is
/// what Rust says itself, in `share/doc/rust/COPYRIGHT-library.html`.
const OF_RUST: &str = "The Rust Project Developers
Copyright (c) 2003-2019 University of Illinois at Urbana-Champaign
Copyright (c) 2010-2014 Rich Geldreich and Tenacious Software LLC
Copyright (c) 2013-2014 RAD Game Tools and Valve Software
Copyright (c) 2014 Alex Crichton
Copyright (c) 2015 Andrew Gallant
Copyright (c) 2015 The Gimli Developers
Copyright (c) 2016 Amanieu d'Antras
Copyright (c) 2017 Frommi
Copyright (c) 2017-2024 oyvindln
Copyright (c) 2019 The Crossbeam Project Developers
Copyright (c) Jonas Schievink";

/// The libraries of an app.
#[derive(Default)]
pub struct List {
    /// By name and version, whatever brought them.
    libraries: BTreeMap<(String, String), Library>,
}

struct Library {
    /// As its maker says it, mostly an SPDX expression.
    licence: String,
    source: Option<String>,
    texts: Vec<String>,
}

/// A library named by hand.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Named {
    name: String,
    licence: String,
    source: String,
    holder: String,
    /// What is said of it, where nobody here knows the text of its licence.
    text: Option<String>,
}

impl List {
    /// The crates that go into `roots` built for `target`, from the workspace of `manifest`. What
    /// only helps to build them, and macros, stay behind.
    ///
    /// Our own crates are none. One that was taken over has licence files of its own, and what
    /// else one brings along stands in its manifest. What Rust itself brings is among them.
    ///
    /// ```toml
    /// [[package.metadata.licences]]
    /// name = "tzdata"
    /// licence = "public domain"
    /// source = "https://www.iana.org/time-zones"
    /// file = "tzdata/LICENSE"
    /// ```
    pub fn crates(&mut self, manifest: impl AsRef<Path>, roots: &[&str], target: &str) {
        let manifest = manifest.as_ref();
        let cargo = env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
        let asked = Command::new(cargo)
            .args(["metadata", "--format-version", "1", "--locked"])
            .args(["--filter-platform", target, "--manifest-path"])
            .arg(manifest)
            .output()
            .expect("cargo runs");
        let why = String::from_utf8_lossy(&asked.stderr);
        assert!(asked.status.success(), "cargo metadata: {why}");
        let said: Metadata = serde_json::from_slice(&asked.stdout).expect("cargo metadata is read");
        again_after(&said.workspace_root.join("Cargo.lock"));
        for package in said.used_by(roots) {
            if package.source.is_none() {
                // The lockfile does not say what a crate is needed for.
                again_after(&package.manifest_path);
            }
            self.add_crate(package, roots.contains(&&*package.name));
        }
        self.named([Named {
            name: "Rust standard library".into(),
            licence: "(MIT OR Apache-2.0) AND Unicode-3.0 AND Apache-2.0 WITH LLVM-exception"
                .into(),
            source: "https://github.com/rust-lang/rust".into(),
            holder: OF_RUST.into(),
            text: None,
        }]);
    }

    /// `is_root`: it is a part of the app itself.
    fn add_crate(&mut self, package: &Package, is_root: bool) {
        let folder = package
            .manifest_path
            .parent()
            .expect("a crate has a folder");
        let brings = package.metadata["licences"].as_array();
        for more in brings.into_iter().flatten() {
            let said = |key: &str| more[key].as_str().map(str::to_owned);
            let file = said("file").expect("what a crate brings names its licence file");
            let file = folder.join(file);
            again_after(&file);
            let library = Library {
                licence: said("licence").expect("what a crate brings names its licence"),
                source: said("source"),
                texts: vec![unwrapped(&read(&file))],
            };
            let name = said("name").expect("what a crate brings has a name");
            self.libraries.insert((name, String::new()), library);
        }
        let is_ours = package
            .source
            .as_ref()
            .is_none_or(|it| it.contains("/aperio-cal/"));
        let mut files = Files::of(folder, !is_ours);
        if let Some(named) = &package.license_file {
            files.add(folder.join(named));
        }
        if is_ours && (is_root || files.are_none()) {
            return;
        }
        if package.source.is_none() {
            files.all().for_each(|it| again_after(it));
        }
        let licence = package.license.clone().unwrap_or_default();
        let holder = package.authors.join(", ");
        let texts = texts_of(&package.name, &licence, files, &holder);
        let source = package
            .repository
            .clone()
            .or_else(|| package.homepage.clone());
        let page = || format!("https://crates.io/crates/{}", package.name);
        self.add(
            &package.name,
            &package.version,
            licence,
            source.or_else(|| Some(page())),
            texts,
        );
    }

    /// The npm packages `folder/package.json` depends on, as they are installed there. `without`
    /// names those that only help to build, with what only they need.
    ///
    /// Where nothing is installed there are none: a check of the Rust code alone needs no npm.
    /// A build that is passed on does, and everything the lockfile names.
    pub fn packages(&mut self, folder: impl AsRef<Path>, without: &[&str]) {
        let is_passed_on = env::var("PROFILE").is_ok_and(|it| it == "release");
        self.packages_for(folder.as_ref(), without, is_passed_on);
    }

    fn packages_for(&mut self, folder: &Path, without: &[&str], is_passed_on: bool) {
        again_after(&folder.join("package-lock.json"));
        if !folder.join("node_modules").is_dir() {
            assert!(
                !is_passed_on,
                "the licences of the npm packages are missing: `npm ci` first"
            );
            return;
        }
        again_after(&folder.join("node_modules/.package-lock.json"));
        let lock = read(&folder.join("package-lock.json"));
        let lock: Lock = serde_json::from_str(&lock).expect("package-lock.json is read");
        for place in lock.used(without) {
            let Ok(package) = fs::read_to_string(folder.join(&place).join("package.json")) else {
                // One for another system.
                let may_be_missing = lock.packages[&place].optional;
                assert!(
                    may_be_missing || !is_passed_on,
                    "{place} is not installed: `npm ci` first"
                );
                continue;
            };
            let package: Value = serde_json::from_str(&package).expect("a package.json is read");
            let said = |key: &str| package[key].as_str().map(str::to_owned);
            let Some(name) = said("name") else {
                continue;
            };
            let licence = said("license").unwrap_or_default();
            let author = &package["author"];
            let holder = author.as_str().or_else(|| author["name"].as_str());
            let files = Files::of(&folder.join(&place), true);
            let texts = texts_of(&name, &licence, files, holder.unwrap_or_default());
            let source = format!("https://www.npmjs.com/package/{name}");
            let version = said("version").unwrap_or_default();
            self.add(&name, &version, licence, Some(source), texts);
        }
    }

    /// The libraries `file` names, which no lockfile does: a list of objects with `name`,
    /// `licence`, `source` and `holder`, and `text` for a licence without a text here.
    pub fn named_in(&mut self, file: impl AsRef<Path>) {
        let file = file.as_ref();
        again_after(file);
        let named: Vec<Named> = serde_json::from_str(&read(file)).expect("the list is read");
        self.named(named);
    }

    fn named(&mut self, named: impl IntoIterator<Item = Named>) {
        for it in named {
            let texts = match it.text {
                Some(text) => vec![text],
                None => texts_of(&it.name, &it.licence, Files::default(), &it.holder),
            };
            self.add(&it.name, "", it.licence, Some(it.source), texts);
        }
    }

    fn add(
        &mut self,
        name: &str,
        version: &str,
        licence: String,
        source: Option<String>,
        texts: Vec<String>,
    ) {
        let library = Library {
            licence,
            source,
            texts,
        };
        let key = (name.to_owned(), version.to_owned());
        self.libraries.insert(key, library);
    }

    /// Writes the list into the build script's folder, as [`FILE`].
    pub fn write(self) {
        let folder = env::var_os("OUT_DIR").expect("a build script has a folder");
        let file = PathBuf::from(folder).join(FILE);
        fs::write(file, self.said().to_string()).expect("the list is written");
    }

    /// The list as `cal_core::licences` reads it. A text many share stands there once.
    fn said(self) -> Value {
        let mut texts = Vec::new();
        let mut places = HashMap::new();
        let libraries = self.libraries.into_iter().map(|((name, version), it)| {
            let place = |text: String| {
                let words: Vec<&str> = text.split_whitespace().collect();
                *places.entry(words.join(" ")).or_insert_with(|| {
                    texts.push(text);
                    texts.len() - 1
                })
            };
            let texts: Vec<usize> = it.texts.into_iter().map(place).collect();
            json!({
                "name": name,
                "version": version,
                "licence": it.licence,
                "source": it.source,
                "texts": texts,
            })
        });
        let libraries: Vec<Value> = libraries.collect();
        json!({ "libraries": libraries, "texts": texts })
    }
}

/// `text` with the line breaks it has for its sense alone: a line goes on in the next one where
/// the next word had no room in it. Lines and boxes that were only drawn go: a screen reader
/// would spell them out.
fn unwrapped(text: &str) -> String {
    let lines: Vec<&str> = text.lines().map(undrawn).collect();
    let paragraphs = lines.split(|it| it.is_empty());
    let paragraphs = paragraphs.filter(|it| !it.is_empty());
    let whole = paragraphs.map(|lines| {
        let width = |line: &str| line.chars().count();
        let room = lines.iter().map(|it| width(it)).max().unwrap_or_default();
        let mut whole = lines[0].to_owned();
        for (before, line) in lines.iter().zip(&lines[1..]) {
            let word = line.split(' ').next().unwrap_or_default();
            let is_full = room > 50 && width(before) + 1 + width(word) > room;
            whole.push(if is_full && !begins(line) { ' ' } else { '\n' });
            whole.push_str(line);
        }
        whole
    });
    whole.collect::<Vec<_>>().join("\n\n")
}

/// `line` out of the box it stands in; nothing where it says nothing.
fn undrawn(line: &str) -> &str {
    let line = line.trim();
    let boxed = line.strip_prefix("* ").and_then(|it| it.strip_suffix(" *"));
    let line = boxed.map_or(line, str::trim);
    match line.chars().any(char::is_alphanumeric) {
        true => line,
        false => "",
    }
}

/// Whether `line` is the first of something, however full the one before it is: of a notice, or
/// of a point in a list.
fn begins(line: &str) -> bool {
    const WITH: [&str; 6] = ["copyright", "(c) ", "\u{a9}", "- ", "* ", "\u{2022}"];
    let line = line.to_lowercase();
    let word = line.split(' ').next().unwrap_or_default();
    let point = word.strip_suffix(['.', ')']).unwrap_or_default();
    let point = point.trim_start_matches('(');
    let is_number = !point.is_empty() && point.chars().all(|it| it.is_ascii_digit());
    is_number || point.chars().count() == 1 || WITH.iter().any(|it| line.starts_with(it))
}

/// Has cargo run the build script again once `file` changed.
fn again_after(file: &Path) {
    println!("cargo:rerun-if-changed={}", file.display());
}

fn read(file: &Path) -> String {
    let text = fs::read(file).unwrap_or_else(|err| panic!("{}: {err}", file.display()));
    String::from_utf8_lossy(&text).replace("\r\n", "\n")
}

/// The files that say how a library may be passed on.
#[derive(Default)]
struct Files {
    /// Of the library itself.
    own: Vec<PathBuf>,
    /// Further in: of what it took over from others.
    within: Vec<PathBuf>,
}

impl Files {
    /// Those in `folder`. `whole`: wherever they are in it, and not only on top.
    fn of(folder: &Path, whole: bool) -> Self {
        let mut files = Self::default();
        files.look_in(folder, whole, true, false);
        files.own.sort();
        files.within.sort();
        files
    }

    /// `is_own`: what is there is of the library itself. `of_licences`: all of it is licences.
    fn look_in(&mut self, folder: &Path, whole: bool, is_own: bool, of_licences: bool) {
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().to_lowercase();
            let is_one = is_of_licences(&name);
            let path = entry.path();
            // A package in there has a place of its own in the list.
            if path.is_dir() && name != "node_modules" && (whole || is_one) {
                self.look_in(&path, whole, is_own && is_one, is_one);
            } else if path.is_file() && (is_one || of_licences) && !is_code(&name) {
                match is_own {
                    true => self.own.push(path),
                    false => self.within.push(path),
                }
            }
        }
    }

    fn add(&mut self, file: PathBuf) {
        if !self.own.contains(&file) && !self.within.contains(&file) {
            self.own.push(file);
        }
    }

    fn are_none(&self) -> bool {
        self.all().next().is_none()
    }

    fn all(&self) -> impl Iterator<Item = &PathBuf> {
        self.own.iter().chain(&self.within)
    }

    /// Whether nothing of the library itself says `part` of its `licence`. A file that names no
    /// licence says all of it.
    fn lack(&self, part: &str, licence: &str) -> bool {
        let (all, part) = (words_of(licence), words_of(part));
        let names_one = self.own.iter().all(|it| is_about(it, &all));
        names_one && !self.own.iter().any(|it| is_about(it, &part))
    }
}

/// Whether a file or a folder is called like one that says how something may be passed on.
fn is_of_licences(name: &str) -> bool {
    const NAMES: [&str; 6] = [
        "licen",
        "copying",
        "notice",
        "unlicense",
        "copyright",
        "ofl",
    ];
    NAMES.iter().any(|it| name.starts_with(it))
}

/// Whether the file `name` is for a machine. What a text ends in can be anything, as in
/// `LICENSE.MIT` and `LICENSE-2.0`.
fn is_code(name: &str) -> bool {
    const KINDS: [&str; 32] = [
        "c", "cjs", "cpp", "css", "cts", "go", "h", "hbs", "hpp", "html", "java", "js", "json",
        "jsx", "kt", "lock", "map", "mjs", "mts", "png", "py", "rs", "sh", "spdx", "svg", "swift",
        "toml", "ts", "tsx", "xml", "yaml", "yml",
    ];
    let kind = name.rsplit_once('.').map(|(_, kind)| kind);
    kind.is_some_and(|it| KINDS.contains(&it))
}

/// The texts of a library, from its `files`. Of several licences to choose from MIT alone, where
/// it stands by itself: it says the least. What is of none of them stays, as it is about what the
/// library took over. For what no file of its own is about the known text stands in.
fn texts_of(name: &str, licence: &str, mut files: Files, holder: &str) -> Vec<String> {
    let parts: Vec<&str> = licence.split(" AND ").collect();
    let missing = parts.iter().filter(|it| files.lack(it, licence));
    let holder = match holder.trim() {
        "" => format!("the authors of {name}"),
        holder => holder.to_owned(),
    };
    let missing = missing.flat_map(|part| {
        known(part, &holder).unwrap_or_else(|| {
            panic!("{name} brings no licence text, and nobody here knows one of `{licence}`")
        })
    });
    let missing: Vec<String> = missing.collect();
    let (mit, others): (Vec<_>, Vec<_>) = words_of(licence).into_iter().partition(|it| it == "mit");
    let is_there = !mit.is_empty() && files.own.iter().any(|it| is_about(it, &mit));
    if parts.len() == 1 && is_there {
        files.own.retain(|it| !is_about(it, &others));
    }
    let texts = files.all().map(|it| unwrapped(&read(it)));
    missing.into_iter().chain(texts).collect()
}

/// The text of `part`, one licence or several to choose from, and of what it is `WITH`.
fn known(part: &str, holder: &str) -> Option<Vec<String>> {
    let is_sign = |it: char| "/() ".contains(it);
    let words: Vec<&str> = part.split(is_sign).collect();
    let (id, text) = TEXTS.iter().find(|(known, _)| words.contains(known))?;
    let mut texts = vec![unwrapped(&text.replace("{holder}", holder))];
    if part.contains(&format!("{id} WITH LLVM-exception")) {
        texts.push(unwrapped(LLVM_EXCEPTION));
    }
    Some(texts)
}

/// What the licences in `licence` are called in the name of a file, as `apache` for `Apache-2.0`
/// in `LICENSE-APACHE`.
fn words_of(licence: &str) -> Vec<String> {
    let words = licence.split(['/', ' ', '(', ')']);
    let words = words.filter(|it| !["", "AND", "OR", "WITH"].contains(it));
    let first = words.filter_map(|it| it.split('-').next());
    first.map(str::to_lowercase).collect()
}

/// Whether the name of `file` says one of `words`.
fn is_about(file: &Path, words: &[String]) -> bool {
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let name = name.to_lowercase();
    let mut said = name.split(|it: char| !it.is_alphanumeric());
    said.any(|said| words.iter().any(|it| said.starts_with(&**it)))
}

/// What `cargo metadata` says, as far as it is asked here.
#[derive(Deserialize)]
struct Metadata {
    workspace_root: PathBuf,
    packages: Vec<Package>,
    resolve: Resolve,
}

#[derive(Deserialize)]
struct Package {
    id: String,
    name: String,
    version: String,
    source: Option<String>,
    license: Option<String>,
    license_file: Option<PathBuf>,
    repository: Option<String>,
    homepage: Option<String>,
    authors: Vec<String>,
    manifest_path: PathBuf,
    targets: Vec<Target>,
    #[serde(default)]
    metadata: Value,
}

#[derive(Deserialize)]
struct Target {
    kind: Vec<String>,
}

#[derive(Deserialize)]
struct Resolve {
    nodes: Vec<Node>,
}

#[derive(Deserialize)]
struct Node {
    id: String,
    deps: Vec<Needs>,
}

#[derive(Deserialize)]
struct Needs {
    pkg: String,
    dep_kinds: Vec<How>,
}

#[derive(Deserialize)]
struct How {
    /// `build` or `dev`; none for what the crate itself uses.
    kind: Option<String>,
}

impl Metadata {
    /// The crates in `roots`, those themselves among them.
    fn used_by(&self, roots: &[&str]) -> Vec<&Package> {
        let packages = self.packages.iter().map(|it| (&*it.id, it));
        let packages: HashMap<&str, &Package> = packages.collect();
        let nodes = self.resolve.nodes.iter().map(|it| (&*it.id, it));
        let nodes: HashMap<&str, &Node> = nodes.collect();
        let asked = roots.iter().map(|root| {
            let found = self.packages.iter().find(|it| it.name == *root);
            let found = found.unwrap_or_else(|| panic!("no crate is called {root}"));
            &*found.id
        });
        let mut open: Vec<&str> = asked.collect();
        let mut used = HashSet::new();
        let mut found = Vec::new();
        while let Some(id) = open.pop() {
            let package = packages[id];
            let kinds = package.targets.iter().flat_map(|it| &it.kind);
            let is_macro = kinds.into_iter().any(|it| it == "proc-macro");
            if is_macro || !used.insert(id) {
                continue;
            }
            found.push(package);
            let needs = nodes[id].deps.iter();
            let needs = needs.filter(|it| it.dep_kinds.iter().any(|how| how.kind.is_none()));
            open.extend(needs.map(|it| &*it.pkg));
        }
        found
    }
}

/// `package-lock.json`, as far as it is asked here.
#[derive(Deserialize)]
struct Lock {
    /// By their places, such as `node_modules/a/node_modules/b`. The app itself is at ``.
    packages: HashMap<String, Locked>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Locked {
    #[serde(default)]
    dependencies: HashMap<String, Value>,
    #[serde(default)]
    optional_dependencies: HashMap<String, Value>,
    #[serde(default)]
    peer_dependencies: HashMap<String, Value>,
    /// It stands for a folder of ours, which is at [`Self::resolved`].
    #[serde(default)]
    link: bool,
    /// It may be missing where it is installed, mostly as it is for another system.
    #[serde(default)]
    optional: bool,
    resolved: Option<String>,
}

impl Lock {
    /// The places of what the app needs from others, in no order.
    fn used(&self, without: &[&str]) -> HashSet<String> {
        let mut open = vec![String::new()];
        let mut used = HashSet::new();
        while let Some(place) = open.pop() {
            if !used.insert(place.clone()) {
                continue;
            }
            let of = &self.packages[&place];
            if of.link {
                open.extend(of.resolved.clone());
                continue;
            }
            let needs = of
                .dependencies
                .keys()
                .chain(of.optional_dependencies.keys());
            // The app's own peers are for whoever would use it.
            let peers = of.peer_dependencies.keys().filter(|_| !place.is_empty());
            let needs = needs.chain(peers).filter(|it| !without.contains(&&***it));
            open.extend(needs.filter_map(|name| self.place_of(name, &place)));
        }
        used.retain(|it| it.contains("node_modules/") && !self.packages[it].link);
        used
    }

    /// Where the package at `from` finds `name`: below itself, or beside one it is in.
    fn place_of(&self, name: &str, from: &str) -> Option<String> {
        let mut from = from;
        loop {
            let slash = if from.is_empty() { "" } else { "/" };
            let place = format!("{from}{slash}node_modules/{name}");
            if self.packages.contains_key(&place) {
                return Some(place);
            }
            if from.is_empty() {
                return None;
            }
            from = from.rfind("node_modules/").map_or("", |at| &from[..at]);
            from = from.trim_end_matches('/');
        }
    }
}

#[cfg(test)]
mod tests;
