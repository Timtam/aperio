//! `cargo xtask <task>` in the desktop's folder — what its build needs beside cargo and vite.
//!
//! The bundled plugins are the core's: which there are, how they are built and what a staged
//! one looks like is said in its own `xtask`. This one asks it, with the folder the desktop
//! looks for them in: beside its own binary.

use std::env;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

mod dist;
mod ui_embedded;

/// Where the core is, seen from the desktop's folder.
const CORE: &str = "..";

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let done = match args.first().map(String::as_str) {
        Some("stage-plugins") => stage_plugins(&args[1..]),
        Some("ui-embedded") => ui_embedded::ui_embedded(&args[1..]),
        Some("dist") => dist::dist(&args[1..]),
        _ => Err(USAGE.to_string()),
    };
    match done {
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
  stage-plugins [--release] [--target <triple>] [--build | --check] [--dir <path>]
        Put every bundled plugin into target/<profile>/plugins/bundled/ (or
        --dir), beside the desktop's binary, which looks for them there. The
        core builds them (--build), copies them, and proves they are all there
        (--check). What tauri.conf.json runs.

  ui-embedded <binary> [--dist <dir>]
        Prove a built desktop binary carries its user interface: every file of
        the frontend build (dist/, or --dist) must be in the binary under the
        path Tauri serves it at (`/index.html`, `/assets/...`). Tauri embeds
        the frontend only with its `custom-protocol` feature, which
        `tauri build` switches on by itself and a plain `cargo build` does not;
        without it the binary loads the dev server's address and opens an
        empty window. For CI, after every artifact build. Changes nothing.

  dist [--no-build] [--version <v>] [--label <label>] [--out <dir>] [--zip]
        Build the desktop artifact as CI does and assemble its portable folder:
        `npm run tauri -- build` (plugins built and staged, frontend, binary
        with the frontend embedded), then `stage-plugins --release
        --check` and `ui-embedded`, then `Aperio-<version>-<label>/` with the
        binary and `plugins/` side by side, under dist-stage/ (or --out).
        Before building it says which built-in OAuth clients and keys the
        build can bake (names and source only). Run `npm ci` first.

        --no-build  skip the build: for CI, which runs `tauri build` as its
                    own step with the secrets in that step's environment.
        --version   default: the short commit; a leading `v` is dropped.
        --label     default: this platform, e.g. windows-x86_64.
        --zip       also write Aperio-<version>-<label>.zip beside the folder.
        Under GitHub Actions it appends `name=<folder>` to GITHUB_OUTPUT.";

/// The desktop's folder and the one its builds are in.
struct Desktop {
    root: PathBuf,
    target: PathBuf,
}

impl Desktop {
    fn find() -> Result<Self, String> {
        let cargo = env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
        let out = Command::new(cargo)
            .args(["metadata", "--format-version", "1", "--no-deps"])
            .output()
            .map_err(|e| format!("cargo metadata: {e}"))?;
        if !out.status.success() {
            return Err(format!(
                "cargo metadata failed:\n{}",
                String::from_utf8_lossy(&out.stderr)
            ));
        }
        let metadata: serde_json::Value =
            serde_json::from_slice(&out.stdout).map_err(|e| format!("cargo metadata: {e}"))?;
        let folder = |field: &str| {
            metadata[field]
                .as_str()
                .map(PathBuf::from)
                .ok_or_else(|| format!("cargo metadata has no {field}"))
        };
        Ok(Self {
            root: folder("workspace_root")?,
            target: folder("target_directory")?,
        })
    }

    fn core(&self) -> PathBuf {
        self.root.join(CORE)
    }
}

fn stage_plugins(args: &[String]) -> Result<String, String> {
    let desktop = Desktop::find()?;
    let args = for_the_core(args, &desktop.target, &env::current_dir().map_err(told)?)?;
    let done = Command::new("cargo")
        .args(["xtask", "stage-plugins"])
        .args(&args)
        .current_dir(desktop.core())
        .status()
        .map_err(|e| format!("cargo xtask in {}: {e}", desktop.core().display()))?;
    match done.success() {
        true => Ok("the core's `cargo xtask stage-plugins` is done".to_string()),
        false => Err("the core's `cargo xtask stage-plugins` failed".to_string()),
    }
}

fn told(err: std::io::Error) -> String {
    err.to_string()
}

/// `args` with the folder spelled out: the one given, seen from `here`, or the one beside the
/// binary the desktop's build of the same profile and target writes.
fn for_the_core(args: &[String], target: &Path, here: &Path) -> Result<Vec<String>, String> {
    let mut passed = Vec::new();
    let mut dir = None;
    let mut built = target.to_path_buf();
    let mut release = false;
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        let mut value = || {
            rest.next()
                .ok_or_else(|| format!("{arg} needs a value\n\n{USAGE}"))
        };
        match arg.as_str() {
            "--dir" => dir = Some(here.join(value()?)),
            "--target" => {
                let triple = value()?;
                built.push(triple);
                passed.extend([arg.clone(), triple.clone()]);
            }
            other => {
                release |= other == "--release";
                passed.push(arg.clone());
            }
        }
    }
    built.push(if release { "release" } else { "debug" });
    let dir = dir.unwrap_or_else(|| built.join("plugins").join("bundled"));
    passed.extend(["--dir".to_string(), dir.display().to_string()]);
    Ok(passed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(args: &[&str]) -> Vec<String> {
        let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        for_the_core(&args, Path::new("target"), Path::new("here")).unwrap()
    }

    fn told(parts: &[&str]) -> String {
        parts.iter().collect::<PathBuf>().display().to_string()
    }

    #[test]
    fn the_core_stages_beside_the_binary_of_the_same_build() {
        let beside = told(&["target", "debug", "plugins", "bundled"]);
        assert_eq!(asked(&["--build"]), ["--build", "--dir", &beside]);
        let beside = told(&["target", "arm", "release", "plugins", "bundled"]);
        assert_eq!(
            asked(&["--release", "--target", "arm", "--check"]),
            ["--release", "--target", "arm", "--check", "--dir", &beside]
        );
    }

    #[test]
    fn a_folder_given_is_seen_from_where_it_was_asked() {
        assert_eq!(
            asked(&["--check", "--dir", "stage"]),
            ["--check", "--dir", &told(&["here", "stage"])]
        );
        let missing = for_the_core(&["--dir".into()], Path::new("t"), Path::new("h"));
        assert!(missing.unwrap_err().starts_with("--dir needs a value"));
    }

    #[test]
    fn the_desktop_writes_no_marker_text_by_hand() {
        let desktop = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        marker_text::none_in(&[desktop.join("src-tauri/src")], 20);
    }

    /// `Cargo.toml` builds libraries for size and names the core's crates as built for speed;
    /// one it does not name would be slow without a word.
    #[test]
    fn every_crate_of_the_core_is_built_for_speed() {
        let lock = include_str!("../../Cargo.lock");
        let manifest = include_str!("../../Cargo.toml").replace("\r\n", "\n");
        let of_the_core: Vec<&str> = lock
            .split("[[package]]")
            .skip(1)
            .filter(|package| !package.contains("source = "))
            .filter_map(|package| package.split('"').nth(1))
            .filter(|name| !["aperio", "desktop-xtask"].contains(name))
            .collect();
        assert!(of_the_core.contains(&"cal-core"), "{of_the_core:?}");
        for name in of_the_core {
            let entry = format!("[profile.release.package.{name}]\nopt-level = 3\n");
            assert!(manifest.contains(&entry), "{name} is built for size");
        }
    }
}
