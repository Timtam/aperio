//! Load the bundled cal-adapter and sync-adapter plugins at
//! host startup (DESIGN.md §20.5 + §22.2).
//!
//! ## Path resolution
//!
//! The release zip lays plugins out next to the binary:
//!
//! ```text
//! Aperio-VERSION-PLATFORM/
//! ├── Aperio.exe
//! └── plugins/
//!     └── bundled/
//!         └── com.aperio.cal-adapter-caldav/
//!             ├── plugin.json
//!             └── com.aperio.cal-adapter-caldav.dll
//! ```
//!
//! At runtime [`build_manager`] looks `plugins/bundled/` up
//! relative to [`std::env::current_exe`], which gives the same
//! layout for the in-tree dev build (`target/<profile>/`) and
//! the release artifact.
//!
//! ## Dev workflow
//!
//! `cargo xtask stage-plugins --build` builds every plugin cdylib (and nothing
//! else of the workspace), then copies each one, with its `plugin.json`, into
//! `target/<profile>/plugins/bundled/<id>/`. Without `--build` it copies what
//! an earlier build left, such as `cargo build --workspace`.
//!
//! A subsequent `cargo run -p aperio` scans that directory and loads each
//! plugin via `libloading`. `cargo tauri dev` and `cargo tauri build` run it
//! themselves, through `tauri.conf.json`'s `beforeDevCommand` /
//! `beforeBuildCommand`.
//!
//! Running `cargo run -p aperio` without staging leaves the bundled-plugins dir
//! empty: aperio starts, and every external calendar/sync/vc adapter surfaces
//! as "plugin missing".
//!
//! ### Why staging runs after the build
//!
//! The plugin crates and `aperio` have NO cargo-dep edges between them, by
//! design — adding them would link twelve copies of `#[no_mangle]
//! aperio_plugin_create` into the host binary and collide. So cargo schedules
//! them in parallel, and nothing during the build can be sure the cdylibs
//! exist yet.
//!
//! Staging used to live in `aperio`'s own `build.rs`, which meant it ran at
//! some non-deterministic point in the middle of that and frequently found
//! nothing. The workaround was to build the app TWICE — the second pass
//! existing only so `cargo:rerun-if-changed` would fire once the libraries had
//! landed — and a cdylib still missing was a `cargo:warning` the build
//! ignored. Copying after the build removes the race instead of racing it, and
//! a missing cdylib is now an error. See `xtask/src/main.rs`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use plugin_core::{PluginManager, BUNDLED_PLUGINS_DIR, USER_PLUGINS_DIR};
use tracing::{info, warn};

/// Build a [`PluginManager`] populated by `dlopen`ing every
/// shared library found under `<binary-dir>/plugins/bundled/`
/// (read-only, ships with the app) AND
/// `<data_dir>/plugins/user/` (user-writable, populated by the
/// §20.7 `.aperio` installer).
///
/// Per-plugin load errors are logged but never fail the startup
/// — a broken plugin must NEVER keep the rest of the app from
/// coming up.
pub fn build_manager(data_dir: &Path) -> Arc<PluginManager> {
    let manager = PluginManager::new(cal_core::VERSION);

    // Bundled scan first — these are guaranteed to be present
    // on every install and shouldn't be overridden by a
    // community plugin with the same id (the duplicate-id
    // check in `PluginManager::insert` ensures the user-side
    // load fails, leaving the bundled copy active).
    match bundled_dir() {
        Some(bundled) => {
            info!(
                path = %bundled.display(),
                "scanning bundled plugins directory",
            );
            let errors = manager.scan_dir(&bundled);
            for err in errors {
                warn!(?err, "bundled plugin failed to load");
            }
        }
        None => {
            warn!(
                "couldn't resolve `plugins/bundled/` relative to current_exe(); \
                 no bundled plugins will load",
            );
        }
    }

    // User scan: `<data_dir>/plugins/user/`. Missing dir is
    // first-run-normal and PluginManager::scan_dir handles
    // that silently.
    let user_dir = user_plugins_dir(data_dir);
    info!(
        path = %user_dir.display(),
        "scanning user plugins directory",
    );
    let errors = manager.scan_dir(&user_dir);
    for err in errors {
        warn!(?err, "user plugin failed to load");
    }

    info!(plugin_count = manager.len(), "all plugins loaded");
    Arc::new(manager)
}

/// `<data_dir>/plugins/user/` — where the §20.7 installer
/// extracts `.aperio` archives.
pub fn user_plugins_dir(data_dir: &Path) -> PathBuf {
    data_dir.join(USER_PLUGINS_DIR)
}

/// Compute the bundled-plugins directory path:
/// `<dir-of-current-exe>/plugins/bundled/`. Returns `None` only
/// when [`std::env::current_exe`] fails (very rare — would mean
/// the OS lost track of the process binary).
fn bundled_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let exe_dir = exe.parent()?;
    Some(exe_dir.join(BUNDLED_PLUGINS_DIR))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whether anything is staged there or not. That what is staged loads is
    /// the core's to prove (`crates/plugin-core/tests/staged.rs`).
    #[test]
    fn bundled_dir_resolves_under_current_exe() {
        let dir = bundled_dir().expect("current_exe should resolve");
        assert!(dir.ends_with("plugins/bundled") || dir.ends_with("plugins\\bundled"));
    }
}
