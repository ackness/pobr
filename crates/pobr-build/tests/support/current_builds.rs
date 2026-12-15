use std::path::{Path, PathBuf};

const BUILDS_DIR: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../examples/reference-builds/current/builds"
);

pub const ICE_SHOT_CODE: &str = include_str!(
    "../../../../examples/reference-builds/current/builds/user-2026-12-14-monk-acolyte-of-chayula-ice-shot-72cced22ce69/code.txt"
);
pub const ICE_NOVA_CODE: &str = include_str!(
    "../../../../examples/reference-builds/current/builds/user-2026-12-14-sorceress-chronomancer-ice-nova-b3502949c4dc/code.txt"
);

pub fn code_paths() -> Vec<(String, PathBuf)> {
    let mut paths: Vec<_> = std::fs::read_dir(Path::new(BUILDS_DIR))
        .expect("read current build corpus")
        .map(|entry| entry.expect("read build directory entry"))
        .filter(|entry| entry.file_type().expect("read build entry type").is_dir())
        .map(|entry| {
            let name = entry.file_name().into_string().expect("UTF-8 build name");
            (name, entry.path().join("code.txt"))
        })
        .collect();
    paths.sort();
    paths
}
