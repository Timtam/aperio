//! `cargo xtask <task>` — repository automation that needs to run at a moment
//! no build script can: what it writes is part of the sources.

use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

mod windows_zones;

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let task = args.first().map(String::as_str);
    match task {
        Some("ts-types") => run(ts_types(&args[1..])),
        Some("tz-list") => run(tz_list(&args[1..])),
        Some("windows-zones") => run(windows_zones::windows_zones(&args[1..])),
        _ => {
            eprintln!("{USAGE}");
            ExitCode::FAILURE
        }
    }
}

fn run(outcome: Result<String, String>) -> ExitCode {
    match outcome {
        Ok(report) => {
            println!("{report}");
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}

const USAGE: &str = "\
cargo xtask <task>

Tasks:
  ts-types [--check]
        Regenerate shared/generated/ — the TypeScript declarations both
        frontends parse — from the Rust types carrying `#[derive(ts_rs::TS)]`.
        Run it after changing any of them.

        --check   generate into a scratch directory and compare, changing
                  nothing. For CI, so a Rust field that never reached the
                  frontends is a red build rather than a value nobody reads.

  tz-list [--check]
        Regenerate crates/cal-core/src/series_clock/zone_names.rs — every
        tzdata name, the zone each link resolves to, and the zones outside
        Etc/ — from the names jiff-tzdb bundles and the tzdata files pinned in
        crates/cal-core/tzdata/ (backward, etcetera, version; release and
        sha256 in tzdata/SOURCE). Run it after a jiff-tzdb bump or a new pin.
        xtask compiles cal-core, which includes that file:
        if it is missing or broken, restore it first with
        `git restore --source origin/main -- crates/cal-core/src/series_clock/zone_names.rs`.

        --check   generate in memory and compare, changing nothing. For CI, so
                  the core never resolves zone names from another tzdata
                  release than the one its zones are read from.

  windows-zones [--check]
        Regenerate crates/cal-core/src/windows_zone/table.rs — the Windows
        time-zone ids Exchange and Outlook's files speak — from the CLDR
        windowsZones.xml pinned in crates/cal-core/cldr/ (release, date and sha256 in
        cldr/SOURCE). Names resolve through cal_core, so run tz-list first after
        a jiff-tzdb bump. Zones CLDR has no Windows id for, and zones whose
        Windows id runs another clock in the five years after the release, are
        listed and never written. To update CLDR, take windowsZones.xml and
        LICENSE from one release tag, write that tag, its publication date,
        both URLs and the XML's sha256 into SOURCE, then run this.

        --check   generate in memory and compare, changing nothing. For CI, so a
                  CLDR or tzdata update is a red build until the table is
                  regenerated.";

/// What `cargo metadata` says about this workspace, its dependencies included: the release of
/// jiff-tzdb is asked of it.
fn metadata() -> Result<serde_json::Value, String> {
    let cargo = env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
    let out = Command::new(cargo)
        .args(["metadata", "--format-version", "1"])
        .output()
        .map_err(|e| format!("running `cargo metadata`: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "`cargo metadata` failed: {}",
            String::from_utf8_lossy(&out.stderr).trim(),
        ));
    }
    serde_json::from_slice(&out.stdout).map_err(|e| format!("parsing `cargo metadata`: {e}"))
}

/// `ts-types` — regenerate `shared/generated/` from the Rust declarations.
///
/// # Why the frontends do not restate the domain
///
/// `shared/types.ts` used to be 285 lines of hand-written TypeScript whose own
/// header said "the crate `cal-core` is the source of truth; if a field changes
/// there, mirror it here". Nothing checked that anyone did, and the mirror had
/// drifted: a reminder's `minutes_before` was `number` where the wire carries an
/// i64, `Task.recurrence` had given up and said `unknown`, and half of
/// `TaskCapabilities` was optional for fields the backend always sends.
///
/// Now the shapes are generated, so a field added in Rust is a TypeScript
/// compile error in the same commit rather than a value that arrives and is
/// never read.
///
/// # Which crates
///
/// Not a list. Every workspace member that declares a `ts-export` feature is
/// one — the feature exists for exactly this purpose, so a fourth crate joins
/// by declaring it and nothing here has to remember. Zero of them is an error,
/// not a quiet success.
fn ts_types(args: &[String]) -> Result<String, String> {
    let mut check = false;
    for arg in args {
        match arg.as_str() {
            "--check" => check = true,
            other => return Err(format!("unknown argument `{other}`\n\n{USAGE}")),
        }
    }

    let meta = metadata()?;
    let root = PathBuf::from(
        meta["workspace_root"]
            .as_str()
            .ok_or("`cargo metadata` printed no workspace_root")?,
    );
    let committed = root.join("shared").join("generated");
    let crates = ts_export_members(&meta)?;

    // Generated somewhere else first, always. Writing in place would leave the
    // file of a type that has been RENAMED or removed sitting in the tree,
    // still compiling, describing something that no longer exists.
    let staging = env::temp_dir().join(format!("aperio-ts-types-{}", std::process::id()));
    let _ = fs::remove_dir_all(&staging);
    fs::create_dir_all(&staging).map_err(|e| format!("creating {}: {e}", staging.display()))?;

    let cargo = env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
    let mut cmd = Command::new(cargo);
    cmd.current_dir(&root)
        .env("TS_RS_EXPORT_DIR", &staging)
        // What crosses is JSON, and `JSON.parse` knows no `bigint`.
        .env("TS_RS_LARGE_INT", "number")
        .arg("test");
    for name in &crates {
        cmd.args(["-p", name]);
    }
    cmd.arg("--features")
        .arg(
            crates
                .iter()
                .map(|c| format!("{c}/ts-export"))
                .collect::<Vec<_>>()
                .join(","),
        )
        // The generator IS a test: `#[ts(export)]` emits one per type, and
        // running it writes the file.
        .arg("export_bindings");
    let out = cmd
        .output()
        .map_err(|e| format!("running `cargo test … export_bindings`: {e}"))?;
    if !out.status.success() {
        let _ = fs::remove_dir_all(&staging);
        return Err(format!(
            "generating the bindings failed:\n{}",
            String::from_utf8_lossy(&out.stderr).trim(),
        ));
    }

    let twice = names_given_twice(&String::from_utf8_lossy(&out.stdout));
    if !twice.is_empty() {
        let _ = fs::remove_dir_all(&staging);
        return Err(format!(
            "several Rust types write the same file of shared/generated, and the last one \
             wins: {}. Give each a name of its own.",
            twice.join(", "),
        ));
    }

    let fresh = read_ts_dir(&staging)?;
    if fresh.is_empty() {
        let _ = fs::remove_dir_all(&staging);
        return Err(format!(
            "the generator wrote no files at all, from {} crate(s): {}. Every \
             `#[derive(ts_rs::TS)]` needs `#[ts(export)]` beside it, or nothing is \
             written and this task would report success over an empty tree.",
            crates.len(),
            crates.join(", "),
        ));
    }

    if check {
        let have = read_ts_dir(&committed)?;
        let report = describe_drift(&have, &fresh);
        let _ = fs::remove_dir_all(&staging);
        return match report {
            None => Ok(format!(
                "shared/generated is current — {} type(s) from {}.",
                fresh.len(),
                crates.join(", "),
            )),
            Some(drift) => Err(format!(
                "shared/generated does not match the Rust declarations:\n{drift}\n\nRun \
                 `cargo xtask ts-types` and commit the result."
            )),
        };
    }

    let _ = fs::remove_dir_all(&committed);
    fs::create_dir_all(&committed).map_err(|e| format!("creating {}: {e}", committed.display()))?;
    for (name, body) in &fresh {
        fs::write(committed.join(name), body)
            .map_err(|e| format!("writing {}: {e}", committed.join(name).display()))?;
    }
    let _ = fs::remove_dir_all(&staging);
    Ok(format!(
        "shared/generated: {} type(s) written from {}.",
        fresh.len(),
        crates.join(", "),
    ))
}

/// Workspace members that declare a `ts-export` feature.
fn ts_export_members(meta: &serde_json::Value) -> Result<Vec<String>, String> {
    let members: BTreeSet<&str> = meta["workspace_members"]
        .as_array()
        .ok_or("`cargo metadata` printed no workspace_members")?
        .iter()
        .filter_map(|m| m.as_str())
        .collect();
    let mut out: Vec<String> = meta["packages"]
        .as_array()
        .ok_or("`cargo metadata` printed no packages")?
        .iter()
        .filter(|p| p["id"].as_str().is_some_and(|id| members.contains(id)))
        .filter(|p| p["features"].get("ts-export").is_some())
        .filter_map(|p| p["name"].as_str().map(str::to_string))
        .collect();
    out.sort();
    if out.is_empty() {
        return Err(
            "no workspace member declares a `ts-export` feature, so there is nothing \
                    to generate. That feature is how a crate says it owns part of the \
                    frontend domain; if one were renamed, this task would otherwise report \
                    success and leave shared/generated frozen."
                .to_string(),
        );
    }
    Ok(out)
}

/// Every `.ts` file in `dir`, by name, with line endings normalised — a Windows
/// checkout may carry CRLF where the generator writes LF, and that is not drift.
fn read_ts_dir(dir: &Path) -> Result<Vec<(String, String)>, String> {
    let mut out = Vec::new();
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(out),
        Err(e) => return Err(format!("reading {}: {e}", dir.display())),
    };
    for entry in entries {
        let entry = entry.map_err(|e| format!("reading {}: {e}", dir.display()))?;
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("ts") {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        let body = fs::read_to_string(&path)
            .map_err(|e| format!("reading {}: {e}", path.display()))?
            .replace("\r\n", "\n");
        out.push((name, body));
    }
    out.sort();
    Ok(out)
}

/// The types whose file more than one of them wrote, as the tests that write them are
/// called: `test shapes::export_bindings_circle ... ok`.
fn names_given_twice(tests: &str) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let written = tests.lines().filter_map(|line| {
        let name = line.split("export_bindings_").nth(1)?;
        name.split_whitespace().next()
    });
    let twice: BTreeSet<&str> = written.filter(|name| !seen.insert(*name)).collect();
    twice.into_iter().map(str::to_owned).collect()
}

/// What changed, by NAME. A count would say "31 files, expected 32" and leave
/// the reader to work out which one.
fn describe_drift(have: &[(String, String)], fresh: &[(String, String)]) -> Option<String> {
    let mut lines = Vec::new();
    for (name, body) in fresh {
        match have.iter().find(|(n, _)| n == name) {
            None => lines.push(format!("  missing:  {name}")),
            Some((_, old)) if old != body => lines.push(format!("  outdated: {name}")),
            Some(_) => {}
        }
    }
    for (name, _) in have {
        if !fresh.iter().any(|(n, _)| n == name) {
            lines.push(format!(
                "  stale:    {name} (no Rust type generates it any more)"
            ));
        }
    }
    if lines.is_empty() {
        None
    } else {
        lines.sort();
        Some(lines.join("\n"))
    }
}

/// Where `tz-list` writes, relative to the workspace root.
const ZONE_NAMES: &str = "crates/cal-core/src/series_clock/zone_names.rs";

/// Names every generation must hold, by name. A read that went wrong would
/// otherwise write a table that compiles and resolves nothing.
const TZ_MUST_HAVE: &[&str] = &[
    "Etc/UTC",
    "Etc/GMT",
    "UTC",
    "Europe/Berlin",
    "Asia/Kolkata",
    "Asia/Calcutta",
    "Europe/Kyiv",
    "America/Argentina/Buenos_Aires",
];

/// `tz-list` — generate the zone names `cal_core::series_clock` resolves, from
/// the tzdata jiff-tzdb bundles.
///
/// # Why a table, and where it comes from
///
/// The core answers which stored names a series repeats on. That needs every
/// tzdata name and the zone each link points at, and no offsets, so the core
/// carries a generated table instead of a tzdata dependency twelve adapter
/// repositories and the WebAssembly module would compile. The names are the
/// ones jiff-tzdb bundles, because cal-zone reads every zone from that data:
/// every zone the core resolves a name to is then one cal-zone knows, from the
/// same release.
///
/// jiff-tzdb holds TZif data by name but says nothing about which names are
/// links, so the links and their kinds come from tzdata's `backward` and
/// `etcetera`, pinned in `crates/cal-core/tzdata` with their sha256. Every
/// other bundled name is a zone. What the pinned files declare is checked
/// against the bundled data: the release, every name, every link's bytes
/// against its target's, and the UTC rule's premise — that the names
/// resolving to `Etc/UTC` or `Etc/GMT` are exactly the clocks that always read
/// UTC — against cal-zone's own offsets.
fn tz_list(args: &[String]) -> Result<String, String> {
    let mut check = false;
    for arg in args {
        match arg.as_str() {
            "--check" => check = true,
            other => return Err(format!("unknown argument `{other}`\n\n{USAGE}")),
        }
    }

    let meta = metadata()?;
    let root = PathBuf::from(
        meta["workspace_root"]
            .as_str()
            .ok_or("`cargo metadata` printed no workspace_root")?,
    );
    let crate_version = jiff_tzdb_version(&meta)?;
    let pinned = read_pinned_tzdata(&root)?;
    let (declared_zones, links) = read_tz_sources(&pinned.sources)?;
    let bundled = bundled_names()?;
    let zones: BTreeSet<String> = bundled
        .iter()
        .filter(|name| !links.contains_key(*name))
        .cloned()
        .collect();
    let names = zone_table(&zones, &links)?;
    agrees_with_jiff_tzdb(&names, &declared_zones, &bundled, &pinned.version)?;
    let fresh = render_zone_names(&names, &crate_version);
    let listed = names.iter().filter(|(n, t, _)| is_listed(n, t)).count();
    let tzdata = jiff_tzdb::VERSION;

    let target = root.join(ZONE_NAMES);
    if check {
        let have = match fs::read_to_string(&target) {
            Ok(text) => text.replace("\r\n", "\n"),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(format!("reading {}: {e}", target.display())),
        };
        return match describe_zone_drift(&have, &fresh) {
            None => Ok(format!(
                "{ZONE_NAMES} is current — {} names, {listed} listed zones, tzdata {tzdata}.",
                names.len(),
            )),
            Some(drift) => Err(format!(
                "{ZONE_NAMES} does not match the tzdata jiff-tzdb {crate_version} bundles and \
                 {TZDATA_DIR} pins:\n{drift}\n\nRun `cargo xtask tz-list` and commit the result."
            )),
        };
    }

    // Written beside the table and moved over it: a write that fails halfway
    // must not leave a broken table, because xtask cannot build without one.
    let staging = target.with_extension("rs.tmp");
    fs::write(&staging, &fresh).map_err(|e| format!("writing {}: {e}", staging.display()))?;
    fs::rename(&staging, &target).map_err(|e| {
        format!(
            "moving {} over {}: {e}",
            staging.display(),
            target.display()
        )
    })?;
    Ok(format!(
        "{ZONE_NAMES}: {} names, {listed} listed zones, from jiff-tzdb {crate_version} \
         (tzdata {tzdata}) and {TZDATA_DIR}.",
        names.len(),
    ))
}

/// Where the pinned tzdata files live, relative to the workspace root.
const TZDATA_DIR: &str = "crates/cal-core/tzdata";

/// Bundled names that are no zone: tzdata's placeholder for a machine whose
/// zone was never set. Each must be bundled, so a removal is noticed by name.
const NOT_NAMES: &[&str] = &["Factory"];

/// The jiff-tzdb package in the dependency graph: its version. Two versions
/// in the graph is an error — which one's names the core should carry is not
/// this task's guess to make.
fn jiff_tzdb_version(meta: &serde_json::Value) -> Result<String, String> {
    let found: Vec<&str> = meta["packages"]
        .as_array()
        .ok_or("`cargo metadata` printed no packages")?
        .iter()
        .filter(|p| p["name"] == "jiff-tzdb")
        .filter_map(|p| p["version"].as_str())
        .collect();
    match found.as_slice() {
        [version] => Ok(version.to_string()),
        [] => Err(
            "`cargo metadata` lists no jiff-tzdb package, and the zone names are the ones it \
             bundles"
                .to_string(),
        ),
        many => Err(format!(
            "`cargo metadata` lists jiff-tzdb {}: with more than one version, which tzdata \
             the core should carry is ambiguous",
            many.join(", "),
        )),
    }
}

/// Every bundled name but [`NOT_NAMES`], once each.
fn bundled_names() -> Result<BTreeSet<String>, String> {
    let all: BTreeSet<String> = jiff_tzdb::available().map(str::to_string).collect();
    let mut problems = Vec::new();
    for name in NOT_NAMES {
        if !all.contains(*name) {
            problems.push(format!(
                "{name} is no longer bundled: drop it from NOT_NAMES"
            ));
        }
    }
    if problems.is_empty() {
        Ok(all
            .into_iter()
            .filter(|name| !NOT_NAMES.contains(&name.as_str()))
            .collect())
    } else {
        Err(problems.join("\n"))
    }
}

/// The pinned tzdata: `backward` and `etcetera` as sources, and the release
/// `version` names.
struct PinnedTzdata {
    sources: Vec<(String, String)>,
    version: String,
}

/// The files `tzdata/SOURCE` pins, each checked against its sha256 with CRLF
/// read as LF, so a checkout that turned the line endings still matches.
fn read_pinned_tzdata(root: &Path) -> Result<PinnedTzdata, String> {
    let dir = root.join(TZDATA_DIR);
    let read = |name: &str| {
        fs::read_to_string(dir.join(name))
            .map(|text| text.replace("\r\n", "\n"))
            .map_err(|e| format!("reading {TZDATA_DIR}/{name}: {e}"))
    };
    let pins = read_tzdata_source(&read("SOURCE")?)?;
    let mut problems = Vec::new();
    let mut files = BTreeMap::new();
    for (file, key) in [
        ("backward", "backward-sha256"),
        ("etcetera", "etcetera-sha256"),
        ("version", "version-sha256"),
        ("LICENSE", "licence-sha256"),
    ] {
        let text = read(file)?;
        let have = windows_zones::sha256_hex(text.as_bytes());
        if pins.get(key) != Some(&have) {
            problems.push(format!(
                "{TZDATA_DIR}/{file} has sha256 {have}, but SOURCE pins {}",
                pins.get(key).map_or("nothing", String::as_str)
            ));
        }
        files.insert(file, text);
    }
    if !problems.is_empty() {
        return Err(format!(
            "the pinned tzdata files do not match {TZDATA_DIR}/SOURCE:\n  {}\n\nTake backward, \
             etcetera, version and LICENSE from one release tarball and write their sha256 \
             into SOURCE; never edit the files.",
            problems.join("\n  ")
        ));
    }
    let version = files["version"].trim().to_string();
    if Some(&version) != pins.get("release") {
        return Err(format!(
            "{TZDATA_DIR}/version names {version}, but SOURCE pins release {}",
            pins.get("release").map_or("nothing", String::as_str)
        ));
    }
    Ok(PinnedTzdata {
        sources: ["backward", "etcetera"]
            .iter()
            .map(|file| (file.to_string(), files[file].clone()))
            .collect(),
        version,
    })
}

/// `tzdata/SOURCE`: `key = value` lines, comments and blank lines; unknown or
/// repeated keys are refused.
fn read_tzdata_source(text: &str) -> Result<BTreeMap<String, String>, String> {
    const KEYS: &[&str] = &[
        "release",
        "published",
        "url",
        "tarball-sha256",
        "backward-sha256",
        "etcetera-sha256",
        "version-sha256",
        "licence-sha256",
    ];
    let mut values = BTreeMap::new();
    for (at, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (key, value) = line
            .split_once('=')
            .ok_or_else(|| format!("{TZDATA_DIR}/SOURCE:{}: not `key = value`: {line}", at + 1))?;
        let key = key.trim();
        if !KEYS.contains(&key) {
            return Err(format!(
                "{TZDATA_DIR}/SOURCE:{}: unknown key `{key}`",
                at + 1
            ));
        }
        if values
            .insert(key.to_string(), value.trim().to_ascii_lowercase())
            .is_some()
        {
            return Err(format!("{TZDATA_DIR}/SOURCE:{}: `{key}` twice", at + 1));
        }
    }
    for key in KEYS {
        if !values.contains_key(*key) {
            return Err(format!("{TZDATA_DIR}/SOURCE has no `{key}`"));
        }
    }
    Ok(values)
}

/// The sections of tzdata's `backward` file, by the first line of their
/// heading, and the kind of name each one keeps (`cal_core::series_clock::NameKind`).
const BACKWARD_SECTIONS: &[(&str, &str)] = &[
    ("Pre-1993 naming conventions", "Pre1993"),
    (
        "Two-part names that were renamed mostly to three-part names in 1995",
        "Renamed1995",
    ),
    (
        "Pre-2013 practice, which typically had a Zone per zone.tab line",
        "MergedZoneTab",
    ),
    (
        "Non-zone.tab locations with timestamps since 1970 that duplicate",
        "MergedNonZoneTab",
    ),
    ("Alternate names for the same location", "Alternate"),
];

/// Links by name: the zone each points at, and the kind of name it is.
type Links = BTreeMap<String, (String, &'static str)>;

/// A tzdata name, the zone it resolves to, and its kind (`Zone` for a zone).
type NameRow = (String, String, &'static str);

/// The zones and the links tzdata's source files declare.
///
/// Only three kinds of line start at column 0: `Rule`, `Zone` and `Link`.
/// Indented lines continue a zone, and `#` starts a comment. Any other line is
/// an error that names its file and line, rather than a line skipped.
///
/// A link's kind is the section of `backward` that declares it, read from the
/// heading above the section's `# Link TARGET LINK-NAME` column line, or
/// `Etcetera` for a link in `etcetera`. A comment after a blank line starts a
/// new heading and ends the section above it. A link anywhere else, before the
/// first section, under a heading without its column line, or under a heading
/// this reader does not know is an error too: the kind decides how the zone
/// list names the link, and a guess would name it wrongly without a sound.
fn read_tz_sources(sources: &[(String, String)]) -> Result<(BTreeSet<String>, Links), String> {
    let mut zones = BTreeSet::new();
    let mut links = Links::new();
    for (file, text) in sources {
        let mut section: Option<&'static str> = None;
        let mut paragraph: Vec<&str> = Vec::new();
        let mut heading: Option<&str> = None;
        let mut after_blank = false;
        for (at, raw) in text.lines().enumerate() {
            if file == "backward" {
                let trimmed = raw.trim();
                let blank_before = after_blank;
                after_blank = trimmed.is_empty();
                if trimmed.is_empty() {
                    if let Some(first) = paragraph.first() {
                        heading = Some(*first);
                    }
                    paragraph.clear();
                } else if let Some(comment) = trimmed.strip_prefix('#') {
                    let comment = comment.trim();
                    if comment.starts_with("Link")
                        && comment.contains("TARGET")
                        && comment.contains("LINK-NAME")
                    {
                        let title = paragraph.first().copied().or(heading).unwrap_or("");
                        let kind = BACKWARD_SECTIONS
                            .iter()
                            .find(|(known, _)| *known == title)
                            .map(|(_, kind)| *kind)
                            .ok_or_else(|| {
                                format!(
                                    "{file}:{}: a section this reader does not know: {title:?}",
                                    at + 1
                                )
                            })?;
                        section = Some(kind);
                    } else {
                        if blank_before {
                            // A new heading: the links below it are not the
                            // previous section's until its column line says so.
                            section = None;
                        }
                        paragraph.push(comment);
                    }
                }
            }
            let line = raw.split('#').next().unwrap_or("");
            if line.trim().is_empty() || line.starts_with(char::is_whitespace) {
                continue;
            }
            let fields: Vec<&str> = line.split_whitespace().collect();
            match fields.as_slice() {
                ["Rule", ..] => {}
                ["Zone", name, ..] => {
                    if !zones.insert(name.to_string()) {
                        return Err(format!("{file}:{}: zone {name} is declared twice", at + 1));
                    }
                }
                ["Link", target, name, ..] => {
                    let kind = match (file.as_str(), section) {
                        ("etcetera", _) => "Etcetera",
                        ("backward", Some(kind)) => kind,
                        ("backward", None) => {
                            return Err(format!(
                                "{file}:{}: link {name} is not under a section this reader knows",
                                at + 1
                            ))
                        }
                        _ => {
                            return Err(format!(
                                "{file}:{}: link {name} is outside `backward` and `etcetera`, so \
                                 this reader cannot say what kind of name it is",
                                at + 1
                            ))
                        }
                    };
                    if links
                        .insert(name.to_string(), (target.to_string(), kind))
                        .is_some()
                    {
                        return Err(format!("{file}:{}: link {name} is declared twice", at + 1));
                    }
                }
                _ => {
                    return Err(format!(
                        "{file}:{}: a line this reader does not know: {raw:?}",
                        at + 1
                    ))
                }
            }
        }
    }
    Ok((zones, links))
}

/// Every name with the zone it resolves to, sorted by the name with ASCII
/// letters lowercased — the order `cal_core::series_clock` searches.
///
/// Refused, each by name: a link that is also a zone, a link whose target is
/// not a zone (a missing one, or another link, which the core's one-step
/// lookup could not follow), two names that differ only in ASCII case (the
/// lookup could not tell them apart), and a name that is empty, not ASCII, or
/// holds whitespace, a quote or a backslash.
fn zone_table(zones: &BTreeSet<String>, links: &Links) -> Result<Vec<NameRow>, String> {
    let mut problems = Vec::new();
    for (name, (target, _)) in links {
        if zones.contains(name) {
            problems.push(format!("{name} is both a zone and a link"));
        }
        if !zones.contains(target) {
            let why = if links.contains_key(target) {
                " (a link to a link)"
            } else {
                ""
            };
            problems.push(format!(
                "{name} links to {target}, which is not a zone{why}"
            ));
        }
    }
    let mut names: Vec<NameRow> = zones
        .iter()
        .map(|zone| (zone.clone(), zone.clone(), "Zone"))
        .chain(
            links
                .iter()
                .map(|(name, (target, kind))| (name.clone(), target.clone(), *kind)),
        )
        .collect();
    names.sort_by_key(|(name, _, _)| name.to_ascii_lowercase());
    for pair in names.windows(2) {
        if pair[0].0.eq_ignore_ascii_case(&pair[1].0) {
            problems.push(format!(
                "{} and {} differ only in ASCII case",
                pair[0].0, pair[1].0
            ));
        }
    }
    for (name, _, _) in &names {
        if name.is_empty()
            || !name.is_ascii()
            || name.contains(|c: char| c.is_whitespace() || c == '"' || c == '\\')
        {
            problems.push(format!("{name:?} is not a name the table can hold"));
        }
    }
    if problems.is_empty() {
        Ok(names)
    } else {
        Err(format!(
            "the tzdata names do not form a table:\n  {}",
            problems.join("\n  ")
        ))
    }
}

/// The names read agree with the data jiff-tzdb bundles, from the same
/// release, and the UTC rule's premise holds on cal-zone's own offsets.
/// Every problem is listed, by name.
fn agrees_with_jiff_tzdb(
    names: &[NameRow],
    declared_zones: &BTreeSet<String>,
    bundled: &BTreeSet<String>,
    pinned_release: &str,
) -> Result<(), String> {
    let mut problems = Vec::new();

    let bundled_release = jiff_tzdb::VERSION;
    if pinned_release != bundled_release || cal_core::tzdata_version() != bundled_release {
        problems.push(format!(
            "jiff-tzdb bundles tzdata {bundled_release} (cal-zone reads {}), but {TZDATA_DIR} \
             pins {pinned_release}",
            cal_core::tzdata_version(),
        ));
    }

    let read: BTreeMap<&str, &str> = names
        .iter()
        .map(|(name, target, _)| (name.as_str(), target.as_str()))
        .collect();
    for zone in declared_zones {
        if !bundled.contains(zone) {
            problems.push(format!(
                "{zone} is a Zone in the pinned files, but jiff-tzdb bundles no such name"
            ));
        }
    }
    for (name, target) in &read {
        if !bundled.contains(*name) {
            problems.push(format!(
                "{name} links to {target}, but jiff-tzdb bundles no such name"
            ));
        }
    }

    // Bytes, both ways: a link carries its target's data, and two names with
    // the same data resolve to the same zone. This catches a pinned file that
    // does not fit the bundled release in either direction.
    let bytes = |name: &str| jiff_tzdb::get(name).map(|(_, data)| data);
    let mut by_bytes: BTreeMap<&[u8], BTreeSet<&str>> = BTreeMap::new();
    for (name, target) in &read {
        let (Some(own), Some(theirs)) = (bytes(name), bytes(target)) else {
            continue;
        };
        if name != target && own != theirs {
            problems.push(format!(
                "{name} links to {target}, but the bundled data of the two differ"
            ));
        }
        by_bytes.entry(own).or_default().insert(target);
    }
    for targets in by_bytes.values().filter(|targets| targets.len() > 1) {
        problems.push(format!(
            "{} carry the same bundled data, but none links to another",
            targets.iter().copied().collect::<Vec<_>>().join(", ")
        ));
    }

    let linked: BTreeSet<&str> = names
        .iter()
        .filter(|(_, target, _)| target == "Etc/UTC" || target == "Etc/GMT")
        .map(|(name, _, _)| name.as_str())
        .collect();
    let measured: BTreeSet<&str> = names
        .iter()
        .map(|(name, _, _)| name.as_str())
        .filter(|name| cal_core::Zone::named(name).is_some_and(keeps_utc))
        .collect();
    if linked != measured {
        problems.push(format!(
            "the names resolving to Etc/UTC or Etc/GMT ({}) are not the zones whose clock \
             reads UTC at every sample ({}), and the UTC rule in cal_core::series_clock rests \
             on the two being the same",
            linked.iter().copied().collect::<Vec<_>>().join(", "),
            measured.iter().copied().collect::<Vec<_>>().join(", "),
        ));
    }
    for (name, _, _) in names {
        if cal_core::Zone::named(name).is_none() {
            problems.push(format!("{name} does not parse as a bundled zone"));
        }
    }

    for name in TZ_MUST_HAVE {
        if !read.contains_key(name) {
            problems.push(format!("{name} is missing"));
        }
    }

    if problems.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "the tzdata read does not add up:\n  {}",
            problems.join("\n  ")
        ))
    }
}

/// Whether a zone's clock reads UTC in the middle of every month from 1800 to
/// 2099. Before about 1900 every place kept its local mean time, so a zone that
/// only has offset zero today (Africa/Abidjan) fails at the first sample, and a
/// zone with daylight saving fails in its first summer.
fn keeps_utc(zone: cal_core::Zone) -> bool {
    (1800..2100).all(|year| {
        (1..=12).all(|month| {
            chrono::NaiveDate::from_ymd_opt(year, month, 15)
                .and_then(|day| day.and_hms_opt(12, 0, 0))
                .is_some_and(|at| zone.offset_at(at.and_utc()).local_minus_utc() == 0)
        })
    })
}

/// A zone the list of a series' zone is chosen from: a zone, not a link, with a
/// region part, and not one of tzdata's `Etc/` fixed offsets and UTC names. The
/// region part keeps out the POSIX-style names (`EST5EDT`), which tzdata 2026d
/// turns from links back into zones.
fn is_listed(name: &str, target: &str) -> bool {
    name == target && name.contains('/') && !name.starts_with("Etc/")
}

/// The generated Rust file. One entry per line, so a tzdata update reads as a
/// diff of the names it touched.
fn render_zone_names(names: &[NameRow], crate_version: &str) -> String {
    let tzdata = jiff_tzdb::VERSION;
    let mut out = format!(
        "// @generated by `cargo xtask tz-list` from jiff-tzdb {crate_version} (IANA tzdata {tzdata})\n\
         // and {TZDATA_DIR} (backward, etcetera).\n\
         // Do not edit: run the task and commit what it writes. See ../series_clock.rs.\n\
         \n\
         use super::NameKind::{{self, *}};\n\
         \n\
         /// The IANA tzdata release these names were read from.\n\
         pub const TZDATA_VERSION: &str = \"{tzdata}\";\n\
         \n\
         /// Every tzdata name, zones and links, with the zone it resolves to and its\n\
         /// kind. Sorted by the name with ASCII letters lowercased, which is how it is\n\
         /// searched.\n\
         pub const NAMES: &[(&str, &str, NameKind)] = &[\n"
    );
    for (name, target, kind) in names {
        out.push_str(&format!("    (\"{name}\", \"{target}\", {kind}),\n"));
    }
    out.push_str(
        "];\n\n/// The zones outside `Etc/` with a region part, in the same order.\n\
         pub const LISTED: &[&str] = &[\n",
    );
    for (name, _, _) in names
        .iter()
        .filter(|(name, target, _)| is_listed(name, target))
    {
        out.push_str(&format!("    \"{name}\",\n"));
    }
    out.push_str("];\n");
    out
}

/// A generated file read back: its tzdata release, names (with target and
/// kind) and listed zones.
struct GeneratedZones {
    tzdata: Option<String>,
    names: BTreeMap<String, (String, String)>,
    listed: BTreeSet<String>,
}

fn read_zone_names(text: &str) -> GeneratedZones {
    let mut out = GeneratedZones {
        tzdata: None,
        names: BTreeMap::new(),
        listed: BTreeSet::new(),
    };
    let mut section = "";
    for line in text.lines().map(str::trim) {
        if let Some(value) = line.strip_prefix("pub const TZDATA_VERSION: &str = ") {
            out.tzdata = Some(value.trim_end_matches(';').trim_matches('"').to_string());
        } else if line.starts_with("pub const NAMES") {
            section = "names";
        } else if line.starts_with("pub const LISTED") {
            section = "listed";
        } else if line == "];" {
            section = "";
        } else if section == "names" {
            let row = line
                .strip_prefix("(\"")
                .and_then(|rest| rest.strip_suffix("),"))
                .and_then(|inner| inner.split_once("\", \""))
                .and_then(|(name, rest)| {
                    rest.rsplit_once("\", ")
                        .map(|(target, kind)| (name, target, kind))
                });
            if let Some((name, target, kind)) = row {
                out.names
                    .insert(name.to_string(), (target.to_string(), kind.to_string()));
            }
        } else if section == "listed" {
            if let Some(name) = line
                .strip_prefix('"')
                .and_then(|rest| rest.strip_suffix("\","))
            {
                out.listed.insert(name.to_string());
            }
        }
    }
    out
}

/// What moved between the committed table and a fresh one, by NAME.
fn describe_zone_drift(have: &str, fresh: &str) -> Option<String> {
    if have == fresh {
        return None;
    }
    if have.is_empty() {
        return Some(format!("  missing:  {ZONE_NAMES} does not exist"));
    }
    let old = read_zone_names(have);
    let new = read_zone_names(fresh);
    let mut lines = Vec::new();
    if old.tzdata != new.tzdata {
        lines.push(format!(
            "  tzdata:   {} -> {}",
            old.tzdata.as_deref().unwrap_or("none"),
            new.tzdata.as_deref().unwrap_or("none"),
        ));
    }
    for (name, (target, kind)) in &new.names {
        match old.names.get(name) {
            None => lines.push(format!("  added:    {name} -> {target} ({kind})")),
            Some((was, _)) if was != target => {
                lines.push(format!("  moved:    {name} -> {target} (was {was})"))
            }
            Some((_, was_kind)) if was_kind != kind => {
                lines.push(format!("  kind:     {name} {was_kind} -> {kind}"))
            }
            Some(_) => {}
        }
    }
    for name in old
        .names
        .keys()
        .filter(|name| !new.names.contains_key(*name))
    {
        lines.push(format!("  removed:  {name}"));
    }
    for name in new.listed.difference(&old.listed) {
        lines.push(format!("  listed:   {name}"));
    }
    for name in old.listed.difference(&new.listed) {
        lines.push(format!("  unlisted: {name}"));
    }
    if lines.is_empty() {
        lines.push(
            "  the names agree, but the file's text does not (its header, layout or order)"
                .to_string(),
        );
    }
    Some(lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn pair(name: &str, body: &str) -> (String, String) {
        (name.to_string(), body.to_string())
    }

    #[test]
    fn two_types_of_one_name_are_named() {
        let tests = "running 3 tests\n\
            test expansion::export_bindings_shown ... ok\n\
            test grouping::export_bindings_grouping ... ok\n\
            test sources::export_bindings_shown ... ok\n";
        assert_eq!(names_given_twice(tests), ["shown"]);
        assert!(names_given_twice("test a::export_bindings_shown ... ok").is_empty());
    }

    /// The drift report NAMES what moved. A count ("31 files, expected 32")
    /// leaves the reader to find which one, which is how a guard becomes a
    /// thing people re-run until it goes green.
    #[test]
    fn drift_names_every_file_that_moved() {
        let have = vec![
            pair("Task.ts", "old"),
            pair("Ghost.ts", "left over"),
            pair("Section.ts", "same"),
        ];
        let fresh = vec![
            pair("Task.ts", "new"),
            pair("Section.ts", "same"),
            pair("Weekday.ts", "added"),
        ];
        let report = describe_drift(&have, &fresh).expect("three of these differ");
        assert!(report.contains("outdated: Task.ts"), "{report}");
        assert!(report.contains("missing:  Weekday.ts"), "{report}");
        assert!(report.contains("stale:    Ghost.ts"), "{report}");
        assert!(
            !report.contains("Section.ts"),
            "an unchanged file has nothing to report: {report}"
        );
    }

    #[test]
    fn an_identical_tree_is_no_drift() {
        let files = vec![pair("Task.ts", "x"), pair("Section.ts", "y")];
        assert!(describe_drift(&files, &files).is_none());
    }

    /// Line endings are not drift. A Windows checkout can hand back CRLF where
    /// the generator wrote LF; without normalising, every file would read as
    /// outdated on every Windows run.
    #[test]
    fn crlf_in_the_checkout_is_not_drift() {
        let dir = std::env::temp_dir().join(format!("aperio-ts-crlf-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("mkdir");
        fs::write(dir.join("Task.ts"), "export type Task = {\r\n};\r\n").expect("write");
        // A file that is not TypeScript is not part of the answer.
        fs::write(dir.join("notes.txt"), "ignore me").expect("write");
        let read = read_ts_dir(&dir).expect("read");
        assert_eq!(read, vec![pair("Task.ts", "export type Task = {\n};\n")]);
        let _ = fs::remove_dir_all(&dir);
    }

    /// A crate that declares `ts-export` is one of the sources; every other
    /// workspace member is not, and a package outside the workspace never is.
    #[test]
    fn the_sources_are_the_crates_that_declare_the_feature() {
        let meta = json!({
            "workspace_members": ["cal-core 0.1.0 (path+file:///c)", "aperio-db 0.1.0 (path+file:///d)"],
            "packages": [
                {"id": "cal-core 0.1.0 (path+file:///c)", "name": "cal-core",
                 "features": {"ts-export": ["dep:ts-rs"]}},
                {"id": "aperio-db 0.1.0 (path+file:///d)", "name": "aperio-db",
                 "features": {}},
                // Not a member: a dependency that happens to have such a feature.
                {"id": "elsewhere 1.0.0 (registry+…)", "name": "elsewhere",
                 "features": {"ts-export": []}},
            ]
        });
        assert_eq!(
            ts_export_members(&meta).unwrap(),
            vec!["cal-core".to_string()]
        );
    }

    /// Nobody declaring it is an ERROR, not an empty success. Otherwise a
    /// renamed feature leaves `shared/generated/` frozen while the check keeps
    /// reporting that it is current.
    #[test]
    fn no_source_at_all_is_an_error() {
        let meta = json!({
            "workspace_members": ["aperio-db 0.1.0 (path+file:///d)"],
            "packages": [
                {"id": "aperio-db 0.1.0 (path+file:///d)", "name": "aperio-db", "features": {}},
            ]
        });
        let err = ts_export_members(&meta).unwrap_err();
        assert!(err.contains("ts-export"), "{err}");
    }

    /// Shaped like the real files: a rule and zones with a continuation line.
    const TZ_ZONES: &str = "\
# A comment line
Rule\tEU\t1981\tmax\t-\tMar\tlastSun\t 1:00u\t1:00\tS
Zone\tEurope/Berlin\t0:53:28 -\tLMT\t1893 Apr
\t\t\t1:00\tEU\tCE%sT
Zone\tEtc/UTC\t0\t-\tUTC
Zone\tAmerica/New_York\t-5:00\tUS\tE%sT
";

    /// Shaped like tzdata's `backward`: two sections, each a heading, a blank
    /// line and a column line; a trailing comment, a sub-comment and a link
    /// commented out.
    const TZ_BACKWARD: &str = "\
# Links and zones for backward compatibility


# Pre-1993 naming conventions

# Link\tTARGET\t\t\tLINK-NAME\t#= TARGET1
Link\tAmerica/New_York\tUS/Eastern


# Pre-2013 practice, which typically had a Zone per zone.tab line

# Link\tTARGET\t\t\tLINK-NAME
Link\tEurope/Berlin\t\tEurope/Oslo\t# merged in 2022
# Vanguard section, for most .zi parsers.
#Link\tEtc/UTC\t\tCommented/Out
";

    #[test]
    fn the_tz_reader_takes_zones_and_links_with_their_kind() {
        let (zones, links) = read_tz_sources(&[
            pair("europe", TZ_ZONES),
            pair("backward", TZ_BACKWARD),
            pair("etcetera", "Link\tEtc/UTC\t\tZulu\n"),
        ])
        .expect("readable");
        assert_eq!(
            zones.iter().map(String::as_str).collect::<Vec<_>>(),
            ["America/New_York", "Etc/UTC", "Europe/Berlin"],
        );
        let link = |name: &str| {
            links
                .get(name)
                .map(|(target, kind)| (target.as_str(), *kind))
        };
        assert_eq!(
            link("Europe/Oslo"),
            Some(("Europe/Berlin", "MergedZoneTab"))
        );
        assert_eq!(link("US/Eastern"), Some(("America/New_York", "Pre1993")));
        assert_eq!(link("Zulu"), Some(("Etc/UTC", "Etcetera")));
        assert!(!links.contains_key("Commented/Out"));
    }

    #[test]
    fn the_tz_reader_refuses_a_link_it_cannot_give_a_kind() {
        let outside = read_tz_sources(&[pair("europe", "Link\tA/B\tC/D\n")])
            .expect_err("a link outside backward and etcetera");
        assert!(
            outside.contains("europe:1") && outside.contains("outside"),
            "{outside}"
        );
        let early = read_tz_sources(&[pair("backward", "Link\tA/B\tC/D\n")])
            .expect_err("a link before any section");
        assert!(
            early.contains("backward:1") && early.contains("not under a section"),
            "{early}"
        );
        let unknown = read_tz_sources(&[pair(
            "backward",
            "# Brand-new reasons\n\n# Link\tTARGET\t\tLINK-NAME\nLink\tA/B\tC/D\n",
        )])
        .expect_err("a section this reader does not know");
        assert!(
            unknown.contains("backward:3") && unknown.contains("Brand-new reasons"),
            "{unknown}"
        );
        // A new heading without its column line: its links would otherwise take
        // the kind of the section above.
        let headless = read_tz_sources(&[pair(
            "backward",
            "# Pre-1993 naming conventions\n\n# Link\tTARGET\t\tLINK-NAME\nLink\tA/B\tC/D\n\n# Brand-new reasons\nLink\tE/F\tG/H\n",
        )])
        .expect_err("a link under a heading without its column line");
        assert!(
            headless.contains("backward:7") && headless.contains("not under a section"),
            "{headless}"
        );
    }

    #[test]
    fn the_list_keeps_zones_with_a_region_part_only() {
        assert!(is_listed("Europe/Berlin", "Europe/Berlin"));
        assert!(
            !is_listed("EST5EDT", "EST5EDT"),
            "tzdata 2026d makes the POSIX names zones again"
        );
        assert!(!is_listed("Etc/GMT+8", "Etc/GMT+8"));
        assert!(!is_listed("Europe/Oslo", "Europe/Berlin"));
    }

    #[test]
    fn the_tz_reader_names_a_line_it_does_not_know() {
        let err = read_tz_sources(&[pair("asia", "Zone\tA/B\t0\t-\tX\nLeap\t2016\tDec\t31\n")])
            .expect_err("a leap-second line is not tzdata's zone syntax");
        assert!(err.contains("asia:2"), "{err}");
    }

    #[test]
    fn a_link_must_point_at_a_zone() {
        let zones: BTreeSet<String> = ["Etc/UTC".to_string()].into();
        let links: Links = [
            ("UTC".to_string(), ("Zulu".to_string(), "Etcetera")),
            ("Zulu".to_string(), ("Etc/UTC".to_string(), "Etcetera")),
            (
                "Gone".to_string(),
                ("Nowhere/Else".to_string(), "Alternate"),
            ),
        ]
        .into();
        let err = zone_table(&zones, &links).expect_err("two links go nowhere");
        assert!(
            err.contains("UTC links to Zulu, which is not a zone (a link to a link)"),
            "{err}"
        );
        assert!(
            err.contains("Gone links to Nowhere/Else, which is not a zone"),
            "{err}"
        );
    }

    #[test]
    fn names_that_differ_only_in_case_are_refused() {
        let zones: BTreeSet<String> = ["Etc/UTC".to_string(), "etc/utc".to_string()].into();
        let err = zone_table(&zones, &Links::new()).expect_err("a case collision");
        assert!(err.contains("differ only in ASCII case"), "{err}");
    }

    #[test]
    fn the_generated_table_reads_back_and_its_drift_is_named() {
        let names: Vec<NameRow> = vec![
            ("Etc/UTC".to_string(), "Etc/UTC".to_string(), "Zone"),
            (
                "EST5EDT".to_string(),
                "America/New_York".to_string(),
                "Pre1993",
            ),
            (
                "Europe/Berlin".to_string(),
                "Europe/Berlin".to_string(),
                "Zone",
            ),
            (
                "Europe/Oslo".to_string(),
                "Europe/Berlin".to_string(),
                "MergedZoneTab",
            ),
        ];
        let text = render_zone_names(&names, "0.0.0");
        let read = read_zone_names(&text);
        assert_eq!(read.names.len(), 4);
        assert_eq!(
            read.names.get("Europe/Oslo"),
            Some(&("Europe/Berlin".to_string(), "MergedZoneTab".to_string()))
        );
        assert_eq!(read.tzdata.as_deref(), Some(jiff_tzdb::VERSION));
        assert_eq!(
            read.listed.iter().map(String::as_str).collect::<Vec<_>>(),
            ["Europe/Berlin"]
        );
        assert_eq!(describe_zone_drift(&text, &text), None);

        let mut changed = names.clone();
        changed[3].1 = "Europe/Oslo".to_string();
        changed[3].2 = "Zone";
        changed[1].2 = "Alternate";
        changed.remove(0);
        changed.push(("Europe/Kyiv".to_string(), "Europe/Kyiv".to_string(), "Zone"));
        let report =
            describe_zone_drift(&text, &render_zone_names(&changed, "0.0.0")).expect("drift");
        assert!(
            report.contains("moved:    Europe/Oslo -> Europe/Oslo (was Europe/Berlin)"),
            "{report}"
        );
        assert!(
            report.contains("kind:     EST5EDT Pre1993 -> Alternate"),
            "{report}"
        );
        assert!(
            report.contains("added:    Europe/Kyiv -> Europe/Kyiv"),
            "{report}"
        );
        assert!(report.contains("removed:  Etc/UTC"), "{report}");
        assert!(report.contains("listed:   Europe/Oslo"), "{report}");

        let report = describe_zone_drift(&text, &render_zone_names(&names, "0.0.1"))
            .expect("the header names another crate version");
        assert!(report.contains("the names agree"), "{report}");
        assert_eq!(
            describe_zone_drift("", &text).as_deref(),
            Some(format!("  missing:  {ZONE_NAMES} does not exist").as_str()),
        );
    }
}
