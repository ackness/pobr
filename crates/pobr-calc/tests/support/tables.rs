//! Minimal test-only loader for `base/monster_scaling.json` used by a couple of
//! pure math integration tests (`evade_stun`, `minion`).
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

use pobr_data::catalog::monster_scaling::MonsterScalingTable;

pub fn test_data_dir() -> PathBuf {
    let data_root = std::env::var_os("POBR_DATA_ROOT")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .parent()
                .and_then(|p| p.parent())
                .expect("workspace root")
                .join("data")
        });
    let version = std::env::var("POBR_DATA_VERSION")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| {
            std::fs::read_to_string(data_root.join("CURRENT"))
                .expect("read data/CURRENT")
                .trim()
                .to_string()
        });
    data_root.join(version.trim())
}

static MONSTER_SCALING: LazyLock<MonsterScalingTable> = LazyLock::new(|| {
    let bytes = std::fs::read(test_data_dir().join("base/monster_scaling.json"))
        .expect("read base/monster_scaling.json");
    serde_json::from_slice(&bytes).expect("parse base/monster_scaling.json")
});

pub fn test_monster_scaling() -> MonsterScalingTable {
    MONSTER_SCALING.clone()
}

pub fn add_game_tables(cfg: &mut pobr_calc::CalcConfig) {
    Arc::make_mut(&mut cfg.constants).monster_scaling = test_monster_scaling();
}
