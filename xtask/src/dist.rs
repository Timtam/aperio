//! `cargo xtask dist` — the desktop artifact, built and assembled locally the
//! way CI's `Build artifacts` workflow does it, in one command.
//!
//! CI ran four steps after `tauri build`: prove every bundled plugin is
//! staged, prove the binary carries its user interface, resolve the version,
//! and copy the binary and `plugins/` into `Aperio-<version>-<label>/`. A local
//! build had to know and repeat all of them; this task is those steps, and CI
//! calls it too (`--no-build`, after its own `tauri build` step, which keeps
//! the secrets in that step's environment).
//!
//! The built-in OAuth clients and the feedback key are baked by
//! `crates/builtin-oauth/build.rs` from the environment or
//! `oauth-clients.local.env`. Before building, this task says which of them
//! the build can bake, by name and source only — never a value or a length,
//! as build logs get pasted into issues.
//!
//! A clean release build runs for many minutes, so the task names each step
//! as it starts (`dist step 2 of 4: ...`) and prints what a step found as soon
//! as it is done, not in one report at the end.

use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

/// The names `builtin-oauth` bakes in; its `build.rs` holds the same list.
const BAKED_VARS: &[&str] = &[
    "APERIO_OAUTH_WEBEX_CLIENT_ID",
    "APERIO_OAUTH_WEBEX_CLIENT_SECRET",
    "APERIO_OAUTH_GOOGLE_CLIENT_ID",
    "APERIO_OAUTH_GOOGLE_CLIENT_SECRET",
    "APERIO_OAUTH_MICROSOFT_CLIENT_ID",
    "APERIO_STATICFORMS_API_KEY",
];
const CLIENTS_FILE_VAR: &str = "APERIO_OAUTH_CLIENTS_FILE";
const CLIENTS_FILE: &str = "oauth-clients.local.env";

pub(crate) fn dist(args: &[String]) -> Result<String, String> {
    let mut build = true;
    let mut zip = false;
    let mut version: Option<String> = None;
    let mut label: Option<String> = None;
    let mut out: Option<PathBuf> = None;
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "--no-build" => build = false,
            "--zip" => zip = true,
            "--version" => {
                version = Some(
                    rest.next()
                        .ok_or_else(|| "--version needs a value".to_string())?
                        .clone(),
                )
            }
            "--label" => {
                label = Some(
                    rest.next()
                        .ok_or_else(|| "--label needs a value".to_string())?
                        .clone(),
                )
            }
            "--out" => {
                out = Some(PathBuf::from(
                    rest.next()
                        .ok_or_else(|| "--out needs a path".to_string())?,
                ))
            }
            other => return Err(format!("unknown argument `{other}`\n\n{}", super::USAGE)),
        }
    }

    let metadata = super::metadata()?;
    let root = PathBuf::from(
        metadata["workspace_root"]
            .as_str()
            .ok_or("cargo metadata has no workspace_root")?,
    );
    let target_dir = PathBuf::from(
        metadata["target_directory"]
            .as_str()
            .ok_or("cargo metadata has no target_directory")?,
    );
    let started = Instant::now();
    let mut progress = Progress::new(3 + usize::from(build) + usize::from(zip));

    if build {
        println!("{}", baked_report(&root));
        if !root.join("node_modules").is_dir() {
            return Err(format!(
                "{} has no node_modules; run `npm ci` there first",
                root.display(),
            ));
        }
        progress.step(
            "npm run tauri -- build: the workspace in release, the plugins staged, \
             the frontend, then the app with the frontend embedded",
        );
        let build_started = Instant::now();
        run_tauri_build(&root)?;
        println!("dist: the build took {}", took(build_started.elapsed()));
    }

    let release_dir = target_dir.join("release");
    let binary_name = if cfg!(windows) {
        "aperio.exe"
    } else {
        "aperio"
    };
    let binary = release_dir.join(binary_name);
    if !binary.is_file() {
        return Err(format!(
            "{} does not exist; build it first (without --no-build, this task does)",
            binary.display(),
        ));
    }

    // The same two proofs CI ran as steps of their own.
    progress.step("checking that every bundled plugin is staged");
    println!(
        "{}",
        super::stage_plugins(&["--release".into(), "--check".into()])?
    );
    progress.step("checking that the binary carries the frontend");
    println!(
        "{}",
        super::ui_embedded(&[
            binary.display().to_string(),
            "--dist".into(),
            root.join("dist").display().to_string(),
        ])?
    );

    let version = match dist_version(version.as_deref()) {
        Some(v) => v,
        None => short_commit(&root)?,
    };
    let label = label.unwrap_or_else(|| host_label(std::env::consts::OS, std::env::consts::ARCH));
    let name = format!("Aperio-{version}-{label}");
    let out = out.unwrap_or_else(|| root.join("dist-stage"));
    let stage = out.join(&name);
    progress.step(&format!("assembling {}", stage.display()));
    assemble(&binary, &release_dir.join("plugins"), &stage)?;
    let mut result = format!("assembled {}", stage.display());

    if zip {
        let archive = out.join(format!("{name}.zip"));
        progress.step(&format!("zipping {}", archive.display()));
        zip_dir(&out, &name, &archive)?;
        result = format!("{result}\nzipped {}", archive.display());
    }

    // CI names the uploaded artifact after the folder.
    if let Ok(path) = std::env::var("GITHUB_OUTPUT") {
        let mut file = fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(&path)
            .map_err(|e| format!("opening GITHUB_OUTPUT {path}: {e}"))?;
        writeln!(file, "name={name}").map_err(|e| format!("writing GITHUB_OUTPUT: {e}"))?;
    }

    Ok(format!(
        "{result}\ndist: done after {}",
        took(started.elapsed())
    ))
}

/// Names each step as it starts, with its place among all of them.
struct Progress {
    total: usize,
    current: usize,
}

impl Progress {
    fn new(total: usize) -> Self {
        Self { total, current: 0 }
    }

    fn step(&mut self, what: &str) {
        self.current += 1;
        println!("dist step {} of {}: {what}", self.current, self.total);
    }
}

/// A duration as a person reads it: `47 s`, `12 min 3 s`.
fn took(elapsed: Duration) -> String {
    let secs = elapsed.as_secs();
    if secs < 60 {
        format!("{secs} s")
    } else {
        format!("{} min {} s", secs / 60, secs % 60)
    }
}

/// The version in the folder name: the given one without a leading `v` (a tag
/// passes `v1.2.3`), or none when it is missing or empty, so the caller falls
/// back to the short commit, as CI does for builds that are no release.
fn dist_version(given: Option<&str>) -> Option<String> {
    let v = given?.trim();
    let v = v.strip_prefix('v').unwrap_or(v);
    (!v.is_empty()).then(|| v.to_string())
}

fn short_commit(root: &Path) -> Result<String, String> {
    let output = Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .current_dir(root)
        .output()
        .map_err(|e| format!("running git rev-parse: {e}"))?;
    if !output.status.success() {
        return Err("git rev-parse --short HEAD failed; pass --version".into());
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// The label CI gives this platform: `windows-x86_64`, `windows-arm64`,
/// `linux-x86_64`, `macos-arm64`.
fn host_label(os: &str, arch: &str) -> String {
    let arch = if arch == "aarch64" { "arm64" } else { arch };
    format!("{os}-{arch}")
}

/// `npm run tauri -- build`: its `beforeBuildCommand` builds the workspace in
/// release, stages the plugins and builds the frontend, then Tauri builds the
/// binary with the frontend embedded.
fn run_tauri_build(root: &Path) -> Result<(), String> {
    // npm is a batch file on Windows, which only cmd starts.
    let mut command = if cfg!(windows) {
        let mut c = Command::new("cmd");
        c.args(["/C", "npm", "run", "tauri", "--", "build"]);
        c
    } else {
        let mut c = Command::new("npm");
        c.args(["run", "tauri", "--", "build"]);
        c
    };
    let status = command
        .current_dir(root)
        .status()
        .map_err(|e| format!("starting `npm run tauri -- build`: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("`npm run tauri -- build` failed ({status})"))
    }
}

/// Which built-in keys the build can bake, and from where: the environment
/// first, then the clients file, as `builtin-oauth/build.rs` reads them.
fn baked_report(root: &Path) -> String {
    let file = std::env::var(CLIENTS_FILE_VAR)
        .ok()
        .filter(|p| !p.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join(CLIENTS_FILE));
    let in_file = fs::read_to_string(&file)
        .map(|text| names_with_values(&text))
        .unwrap_or_default();
    let mut lines = vec![format!(
        "built-in keys (environment, then {}):",
        file.display()
    )];
    for var in BAKED_VARS {
        let from_env = std::env::var(var).is_ok_and(|v| !v.trim().is_empty());
        let source = if from_env {
            "present (environment)"
        } else if in_file.iter().any(|n| n == var) {
            "present (file)"
        } else {
            "MISSING"
        };
        lines.push(format!("  {var}: {source}"));
    }
    lines.join("\n")
}

/// The names a `NAME=value` file gives a non-empty value, read as
/// `builtin-oauth/build.rs` reads it: blank lines and `#` comments skipped, a
/// leading `export ` tolerated, surrounding quotes stripped.
fn names_with_values(text: &str) -> Vec<String> {
    let mut names = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").unwrap_or(line).trim_start();
        let Some((name, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim();
        let value = value
            .strip_prefix('"')
            .and_then(|v| v.strip_suffix('"'))
            .or_else(|| value.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')))
            .unwrap_or(value);
        if !name.trim().is_empty() && !value.trim().is_empty() {
            names.push(name.trim().to_string());
        }
    }
    names
}

/// The portable layout: the binary and `plugins/` side by side in `stage`,
/// which is replaced if it exists. The host finds its plugins at
/// `current_exe().parent()/plugins/bundled`, so the folder runs as it is.
fn assemble(binary: &Path, plugins: &Path, stage: &Path) -> Result<(), String> {
    if !plugins.is_dir() {
        return Err(format!(
            "{} does not exist; stage the plugins first",
            plugins.display()
        ));
    }
    if stage.exists() {
        fs::remove_dir_all(stage).map_err(|e| format!("clearing {}: {e}", stage.display()))?;
    }
    fs::create_dir_all(stage).map_err(|e| format!("creating {}: {e}", stage.display()))?;
    let file_name = binary.file_name().ok_or("the binary has no file name")?;
    fs::copy(binary, stage.join(file_name))
        .map_err(|e| format!("copying {}: {e}", binary.display()))?;
    copy_dir(plugins, &stage.join("plugins"))
}

fn copy_dir(from: &Path, to: &Path) -> Result<(), String> {
    fs::create_dir_all(to).map_err(|e| format!("creating {}: {e}", to.display()))?;
    let entries = fs::read_dir(from).map_err(|e| format!("reading {}: {e}", from.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("reading {}: {e}", from.display()))?;
        let path = entry.path();
        let dest = to.join(entry.file_name());
        if path.is_dir() {
            copy_dir(&path, &dest)?;
        } else {
            fs::copy(&path, &dest).map_err(|e| format!("copying {}: {e}", path.display()))?;
        }
    }
    Ok(())
}

/// Zip `base/<name>/` into `archive`, the folder kept as the top level, as
/// the release workflow's archives are. Files under `<name>/` that are the
/// binary keep an executable mode for unpacking on Linux and macOS.
fn zip_dir(base: &Path, name: &str, archive: &Path) -> Result<(), String> {
    let mut files = Vec::new();
    collect_files(&base.join(name), &mut files)?;
    files.sort();
    let file =
        fs::File::create(archive).map_err(|e| format!("creating {}: {e}", archive.display()))?;
    let mut writer = zip::ZipWriter::new(file);
    for path in files {
        let relative = path
            .strip_prefix(base)
            .map_err(|_| format!("{} is outside {}", path.display(), base.display()))?;
        let entry = relative
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/");
        let executable = relative
            .parent()
            .map(|p| p.as_os_str() == name)
            .unwrap_or(false)
            && path.file_stem().is_some_and(|s| s == "aperio");
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .unix_permissions(if executable { 0o755 } else { 0o644 });
        writer
            .start_file(entry.as_str(), options)
            .map_err(|e| format!("adding {entry}: {e}"))?;
        let bytes = fs::read(&path).map_err(|e| format!("reading {}: {e}", path.display()))?;
        writer
            .write_all(&bytes)
            .map_err(|e| format!("writing {entry}: {e}"))?;
    }
    writer
        .finish()
        .map_err(|e| format!("finishing {}: {e}", archive.display()))?;
    Ok(())
}

fn collect_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = fs::read_dir(dir).map_err(|e| format!("reading {}: {e}", dir.display()))?;
    for entry in entries {
        let path = entry
            .map_err(|e| format!("reading {}: {e}", dir.display()))?
            .path();
        if path.is_dir() {
            collect_files(&path, out)?;
        } else {
            out.push(path);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_drops_a_tag_prefix_and_falls_back_when_empty() {
        assert_eq!(dist_version(Some("v1.2.3")).as_deref(), Some("1.2.3"));
        assert_eq!(dist_version(Some("0.3.0")).as_deref(), Some("0.3.0"));
        assert_eq!(dist_version(Some("")), None);
        assert_eq!(dist_version(Some("  ")), None);
        assert_eq!(dist_version(None), None);
    }

    #[test]
    fn durations_read_in_seconds_then_minutes() {
        assert_eq!(took(Duration::from_millis(47_900)), "47 s");
        assert_eq!(took(Duration::from_secs(60)), "1 min 0 s");
        assert_eq!(took(Duration::from_secs(723)), "12 min 3 s");
    }

    #[test]
    fn label_matches_the_ci_names() {
        assert_eq!(host_label("windows", "x86_64"), "windows-x86_64");
        assert_eq!(host_label("windows", "aarch64"), "windows-arm64");
        assert_eq!(host_label("linux", "x86_64"), "linux-x86_64");
        assert_eq!(host_label("macos", "aarch64"), "macos-arm64");
    }

    #[test]
    fn names_with_values_reads_the_clients_file_as_its_build_script_does() {
        let text = "# comment\n\nexport A=1\nB=\"two\"\nC=''\nD=\n  E = five \nnot a line\n";
        assert_eq!(names_with_values(text), vec!["A", "B", "E"]);
    }

    #[test]
    fn assembles_the_portable_layout_and_zips_it_under_its_folder() {
        let dir = std::env::temp_dir().join(format!("aperio-dist-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let release = dir.join("release");
        let plugin = release
            .join("plugins")
            .join("bundled")
            .join("com.aperio.test");
        fs::create_dir_all(&plugin).unwrap();
        fs::write(plugin.join("plugin.json"), "{}").unwrap();
        let binary = release.join("aperio.exe");
        fs::write(&binary, "binary").unwrap();
        let out = dir.join("out");
        let stage = out.join("Aperio-1.0.0-test");
        // A stale file from an earlier run is gone afterwards.
        fs::create_dir_all(&stage).unwrap();
        fs::write(stage.join("stale.txt"), "old").unwrap();

        assemble(&binary, &release.join("plugins"), &stage).unwrap();
        assert!(stage.join("aperio.exe").is_file());
        assert!(stage
            .join("plugins/bundled/com.aperio.test/plugin.json")
            .is_file());
        assert!(!stage.join("stale.txt").exists());

        let archive = out.join("Aperio-1.0.0-test.zip");
        zip_dir(&out, "Aperio-1.0.0-test", &archive).unwrap();
        let mut reader = zip::ZipArchive::new(fs::File::open(&archive).unwrap()).unwrap();
        let mut names: Vec<String> = (0..reader.len())
            .map(|i| reader.by_index(i).unwrap().name().to_string())
            .collect();
        names.sort();
        assert_eq!(
            names,
            vec![
                "Aperio-1.0.0-test/aperio.exe",
                "Aperio-1.0.0-test/plugins/bundled/com.aperio.test/plugin.json",
            ]
        );
        let mode = reader
            .by_name("Aperio-1.0.0-test/aperio.exe")
            .unwrap()
            .unix_mode();
        assert_eq!(mode.map(|m| m & 0o777), Some(0o755));
        let _ = fs::remove_dir_all(&dir);
    }
}
