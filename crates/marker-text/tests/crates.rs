//! What the crates of the core's workspace write, but for the core itself, which
//! holds the token tables and the one renderer, and for the guard, which names
//! what it looks for. An adapter asks it of itself (`adapter_checks::every_check!`).

use std::path::{Path, PathBuf};

#[test]
fn no_production_rust_writes_marker_text_by_hand() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let within = |dir: PathBuf| std::fs::read_dir(dir).unwrap().flatten();
    let folders: Vec<_> = within(root.join("crates"))
        .filter(|entry| {
            let name = entry.file_name();
            name != "cal-core" && name != "marker-text"
        })
        .map(|entry| entry.path().join("src"))
        .collect();
    marker_text::none_in(&folders, 200);
}
