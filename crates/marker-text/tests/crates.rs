//! What the crates of the core's workspace write, but for the core itself, which
//! holds the token tables and the one renderer, and for the guard, which names
//! what it looks for.

use std::path::{Path, PathBuf};

#[test]
fn no_production_rust_writes_marker_text_by_hand() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let within = |dir: PathBuf| std::fs::read_dir(dir).unwrap().flatten();
    // Each adapter has a folder of its own.
    let adapters = within(root.join("adapters")).flat_map(|entry| within(entry.path()));
    let folders: Vec<_> = within(root.join("crates"))
        .chain(adapters)
        .filter(|entry| {
            let name = entry.file_name();
            name != "cal-core" && name != "marker-text"
        })
        .map(|entry| entry.path().join("src"))
        .collect();
    marker_text::none_in(&folders, 200);
}
