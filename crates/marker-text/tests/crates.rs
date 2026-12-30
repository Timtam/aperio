//! What the crates of the core's workspace write, but for the core itself, which
//! holds the token tables and the one renderer, and for the guard, which names
//! what it looks for.

use std::path::Path;

#[test]
fn no_production_rust_writes_marker_text_by_hand() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let folders: Vec<_> = std::fs::read_dir(&crates)
        .unwrap()
        .flatten()
        .filter(|entry| {
            !["cal-core", "marker-text"]
                .map(Into::into)
                .contains(&entry.file_name())
        })
        .map(|entry| entry.path().join("src"))
        .collect();
    marker_text::none_in(&folders, 200);
}
