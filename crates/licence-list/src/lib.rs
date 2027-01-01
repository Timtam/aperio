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
const TEXTS: [(&str, &str); 4] = [
    ("MIT", include_str!("../texts/MIT.txt")),
    ("Apache-2.0", include_str!("../texts/Apache-2.0.txt")),
    ("BSD-3-Clause", include_str!("../texts/BSD-3-Clause.txt")),
    ("MPL-2.0", include_str!("../texts/MPL-2.0.txt")),
];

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

impl List {
    /// The crates that go into `roots` built for `target`, from the workspace of `manifest`. What
    /// only helps to build them, and macros, stay behind.
    ///
    /// Our own crates are none. One that was taken over has licence files of its own, and what
    /// else one brings along stands in its manifest:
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
        again_after(&manifest.with_file_name("Cargo.lock"));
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
        for package in said.used_by(roots) {
            self.add_crate(package);
        }
    }

    fn add_crate(&mut self, package: &Package) {
        let folder = package
            .manifest_path
            .parent()
            .expect("a crate has a folder");
        let brings = package.metadata["licences"].as_array();
        for more in brings.into_iter().flatten() {
            let said = |key: &str| more[key].as_str().map(str::to_owned);
            let file = said("file").expect("what a crate brings names its licence file");
            let library = Library {
                licence: said("licence").expect("what a crate brings names its licence"),
                source: said("source"),
                texts: vec![unwrapped(&read(&folder.join(file)))],
            };
            let name = said("name").expect("what a crate brings has a name");
            self.libraries.insert((name, String::new()), library);
        }
        let is_ours = package
            .source
            .as_ref()
            .is_none_or(|it| it.contains("/aperio-cal/"));
        let mut files = licence_files(folder);
        files.extend(package.license_file.iter().map(|it| folder.join(it)));
        if is_ours && files.is_empty() {
            return;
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
    /// A build that is passed on does.
    pub fn packages(&mut self, folder: impl AsRef<Path>, without: &[&str]) {
        let folder = folder.as_ref();
        again_after(&folder.join("package-lock.json"));
        again_after(&folder.join("node_modules/.package-lock.json"));
        if !folder.join("node_modules").is_dir() {
            let is_passed_on = env::var("PROFILE").is_ok_and(|it| it == "release");
            assert!(
                !is_passed_on,
                "the licences of the npm packages are missing: `npm ci` first"
            );
            return;
        }
        let lock = read(&folder.join("package-lock.json"));
        let lock: Lock = serde_json::from_str(&lock).expect("package-lock.json is read");
        for place in lock.used(without) {
            // One for another system is not installed.
            let Ok(package) = fs::read_to_string(folder.join(&place).join("package.json")) else {
                continue;
            };
            let package: Value = serde_json::from_str(&package).expect("a package.json is read");
            let said = |key: &str| package[key].as_str().map(str::to_owned);
            let (Some(name), false) = (said("name"), lock.packages[&place].link) else {
                continue;
            };
            let licence = said("license").unwrap_or_default();
            let author = &package["author"];
            let holder = author.as_str().or_else(|| author["name"].as_str());
            let files = licence_files(&folder.join(&place));
            let texts = texts_of(&name, &licence, files, holder.unwrap_or_default());
            let source = format!("https://www.npmjs.com/package/{name}");
            let version = said("version").unwrap_or_default();
            self.add(&name, &version, licence, Some(source), texts);
        }
    }

    /// The libraries `file` names, which no lockfile does: a list of objects with `name`,
    /// `licence`, `source` and `holder`.
    pub fn named_in(&mut self, file: impl AsRef<Path>) {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Named {
            name: String,
            licence: String,
            source: String,
            holder: String,
        }
        let file = file.as_ref();
        again_after(file);
        let named: Vec<Named> = serde_json::from_str(&read(file)).expect("the list is read");
        for it in named {
            let texts = texts_of(&it.name, &it.licence, Vec::new(), &it.holder);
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
/// the next word had no room in it.
fn unwrapped(text: &str) -> String {
    let mut whole = String::new();
    for paragraph in text.split("\n\n") {
        let lines: Vec<&str> = paragraph.lines().map(str::trim).collect();
        let width = |line: &&str| line.chars().count();
        let room = lines.iter().map(width).max().unwrap_or_default();
        let mut before = None;
        for line in lines.iter().filter(|it| !it.is_empty()) {
            let word = line.split(' ').next().unwrap_or_default();
            match before {
                None if whole.is_empty() => {}
                None => whole.push_str("\n\n"),
                Some(last) if room > 50 && width(last) + 1 + width(&word) > room => whole.push(' '),
                Some(_) => whole.push('\n'),
            }
            whole.push_str(line);
            before = Some(line);
        }
    }
    whole
}

/// Has cargo run the build script again once `file` changed.
fn again_after(file: &Path) {
    println!("cargo:rerun-if-changed={}", file.display());
}

fn read(file: &Path) -> String {
    let text = fs::read(file).unwrap_or_else(|err| panic!("{}: {err}", file.display()));
    String::from_utf8_lossy(&text).replace("\r\n", "\n")
}

/// The files in `folder` that say how it may be passed on.
fn licence_files(folder: &Path) -> Vec<PathBuf> {
    const NAMES: [&str; 6] = [
        "licen",
        "copying",
        "notice",
        "unlicense",
        "copyright",
        "ofl",
    ];
    const TEXTS: [&str; 4] = ["", "md", "txt", "markdown"];
    let here = fs::read_dir(folder).into_iter().flatten().flatten();
    let mut files = Vec::new();
    for entry in here {
        let name = entry.file_name().to_string_lossy().to_lowercase();
        if !NAMES.iter().any(|it| name.starts_with(it)) {
            continue;
        }
        let path = entry.path();
        if path.is_dir() {
            let within = fs::read_dir(&path).into_iter().flatten().flatten();
            files.extend(within.map(|it| it.path()).filter(|it| it.is_file()));
        } else if name.rsplit_once('.').is_none_or(|(_, kind)| {
            // `LICENSE-2.0` is no file of the kind `0`.
            TEXTS.contains(&kind) || kind.chars().all(|it| it.is_ascii_digit())
        }) {
            files.push(path);
        }
    }
    files.sort();
    files
}

/// The texts of a library, from its `files`. Of several licences to choose from MIT alone, where
/// it stands by itself: it says the least. Without a file the known text of the one it names.
fn texts_of(name: &str, licence: &str, mut files: Vec<PathBuf>, holder: &str) -> Vec<String> {
    let choice: Vec<&str> = licence.split(['/', ' ', '(', ')']).collect();
    let is_ours_to_choose = !choice.contains(&"AND") && choice.contains(&"MIT");
    let of = |file: &PathBuf, what: &str| {
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        name.to_lowercase().contains(what)
    };
    if is_ours_to_choose && files.iter().any(|it| of(it, "mit")) {
        files.retain(|it| of(it, "mit") || of(it, "notice") || of(it, "copyright"));
    }
    let texts = files.iter().map(|it| unwrapped(&read(it)));
    let texts: Vec<String> = texts.filter(|it| !it.is_empty()).collect();
    if !texts.is_empty() {
        return texts;
    }
    let holder = match holder.trim() {
        "" => format!("the authors of {name}"),
        holder => holder.to_owned(),
    };
    let known = licence.split(" AND ").map(|part| {
        let part: Vec<&str> = part.split(['/', ' ', '(', ')']).collect();
        let text = TEXTS.iter().find(|(known, _)| part.contains(known));
        let (_, text) = text.unwrap_or_else(|| {
            panic!("{name} brings no licence text, and nobody here knows one of `{licence}`")
        });
        unwrapped(&text.replace("{holder}", &holder))
    });
    known.collect()
}

/// What `cargo metadata` says, as far as it is asked here.
#[derive(Deserialize)]
struct Metadata {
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
    /// A folder of ours.
    #[serde(default)]
    link: bool,
}

impl Lock {
    /// The places of what the app needs, in no order.
    fn used(&self, without: &[&str]) -> HashSet<String> {
        let mut open = vec![String::new()];
        let mut used = HashSet::new();
        while let Some(place) = open.pop() {
            if !used.insert(place.clone()) {
                continue;
            }
            let of = &self.packages[&place];
            let needs = of
                .dependencies
                .keys()
                .chain(of.optional_dependencies.keys());
            // The app's own peers are for whoever would use it.
            let peers = of.peer_dependencies.keys().filter(|_| !place.is_empty());
            let needs = needs.chain(peers).filter(|it| !without.contains(&&***it));
            open.extend(needs.filter_map(|name| self.place_of(name, &place)));
        }
        used.remove("");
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
