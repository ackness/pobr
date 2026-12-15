//! PoB2 comparison / regression test aggregate binary.
//!
//! Two kinds of contract:
//!   A) **Recorded PoB2 reference** — asserts externally recorded exact values
//!      (PoB2 `player_stats` / oracle) against the active data
//!      version. L3 agreement gates follow the pinned reference's data version;
//!      historical fixtures keep their recorded identity. See the maintainer guide.
//!   B) **Logic / smoke and native L2 snapshot** — relations, ranges,
//!      determinism, and import correctness run against the
//!      active `data_version()`. L2 separately
//!      records native PoBR outputs under the exact runtime lock identity.
//!
//! Aggregated test binary: originally separate test files, merged into submodules
//! (22→4) to cut the number of linked test binaries and speed up builds.
//! Physical directories are no longer grouped by category — `#[path]` already
//! decouples file location from the binary, and several files use file-relative
//! `include_str!`, so moving them would be fragile. Use the grouping below plus
//! each file's own loading convention (A and B both use `data_version()`,
//! or load no data) as the source of truth.
#![allow(clippy::all)]

/// One immutable snapshot per test process, matching `skills.rs`.
/// Suites that validate data identity or independent loads open their own snapshots.
fn test_data() -> &'static pobr_build::BuildData {
    static DATA: std::sync::LazyLock<pobr_build::BuildData> = std::sync::LazyLock::new(|| {
        pobr_build::BuildData::load(&pobr_gamedata::GameData::new(
            pobr_gamedata::current_data_dir(),
        ))
        .expect("load current repository game data")
    });
    &DATA
}

// A) Recorded PoB2 reference fixtures (no offline rule pruning required)
#[path = "parity/coc_trigger_golden.rs"]
mod coc_trigger_golden;
#[path = "parity/crossbow_reload_golden.rs"]
mod crossbow_reload_golden;
#[path = "parity/skill_dot_golden.rs"]
mod skill_dot_golden;
#[path = "parity/stored_hand_output.rs"]
mod stored_hand_output;

// B) Logic, smoke and self-snapshot checks for the active version
#[path = "support/current_builds.rs"]
mod current_builds;
#[path = "parity/e2e_real_build.rs"]
// real build end-to-end: only asserts ranges/determinism/import correctness
mod e2e_real_build;
#[path = "parity/golden_regression.rs"]
// minimal text-only calculation and codec regressions
mod golden_regression;
#[path = "parity/multi_version.rs"]
// data acceptance entry point for the active game snapshot
mod multi_version;
#[path = "parity/output_snapshot.rs"]
mod output_snapshot;
#[path = "parity/special_oracle_differential.rs"]
// active special_mods vs live oracle (skip-guarded)
mod special_oracle_differential;
// current tree label and unknown-node diagnosis
#[path = "parity/tree_version_diag.rs"]
mod tree_version_diag;
