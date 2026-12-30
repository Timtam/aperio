//! Where the crates of this workspace lie, for the tests that read their sources.

use std::fs;
use std::path::{Path, PathBuf};

pub fn root() -> PathBuf {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    here.ancestors()
        .nth(2)
        .expect("host-plugins lives under crates/")
        .to_path_buf()
}

/// Every crate: the core's in `crates/`, and each adapter's in its folder under `adapters/`.
pub fn crates() -> Vec<PathBuf> {
    let folders = |dir: PathBuf| {
        let entries = fs::read_dir(&dir).unwrap_or_else(|e| panic!("read {}: {e}", dir.display()));
        entries
            .map(|entry| entry.expect("dir entry").path())
            .filter(|path| path.is_dir())
    };
    let adapters = folders(root().join("adapters")).flat_map(folders);
    folders(root().join("crates"))
        .chain(adapters)
        .filter(|path| path.join("Cargo.toml").is_file())
        .collect()
}
