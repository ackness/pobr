//! Shared access to the current-season reference builds.

#![allow(dead_code)] // Integration test targets use different subsets of these helpers.

use std::path::PathBuf;

pub const FROST_BOMB: &str = "user-2026-12-14-duelist-knight-frost-bomb-19843ddc0937";
pub const COMPANION: &str =
    "user-2026-12-14-duelist-knight-companion-plague-harvester-8dcc778b0251";
pub const ICE_NOVA: &str = "user-2026-12-14-sorceress-chronomancer-ice-nova-b3502949c4dc";
pub const ICE_SHOT: &str = "user-2026-12-14-shadow-assassin-ice-shot-0ddd08bf0789";

pub const BENCHMARK_BUILDS: [&str; 3] = [FROST_BOMB, COMPANION, ICE_SHOT];

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/reference-builds/current/builds")
}

pub fn directories() -> Vec<PathBuf> {
    let mut builds: Vec<_> = std::fs::read_dir(root())
        .expect("current reference builds")
        .map(|entry| entry.expect("build directory entry").path())
        .filter(|path| path.join("code.txt").is_file())
        .collect();
    builds.sort();
    assert!(!builds.is_empty(), "current reference corpus is empty");
    builds
}

pub fn code(build: &str) -> String {
    let path = root().join(build).join("code.txt");
    std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
        .trim()
        .to_owned()
}
