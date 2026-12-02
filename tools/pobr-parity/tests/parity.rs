//! PoB2 reference comparison and corpus parity regression suite.
//!
//! All tests in this binary compare PoBR outputs against externally recorded
//! PoB2 values (`meta.json::player_stats`, `panel-golden.json`, or embedded
//! `<PlayerStat>` / `<MinionStat>` XML values) using `pobr-parity`'s offline
//! exporter-rule pruning and reference-basis options.
#![allow(clippy::all)]

fn parity_data() -> &'static pobr_parity::ParityData {
    static DATA: std::sync::LazyLock<pobr_parity::ParityData> = std::sync::LazyLock::new(|| {
        pobr_parity::ParityData::load(&pobr_gamedata::current_data_dir())
            .expect("load current repository parity data")
    });
    &DATA
}

#[path = "parity/defence_panels_golden.rs"]
mod defence_panels_golden;
#[path = "parity/golden_canary.rs"]
mod golden_canary;
#[path = "parity/ninja_parity.rs"]
mod ninja_parity;
#[path = "parity/pob2_parity.rs"]
mod pob2_parity;
#[path = "parity/reference_report.rs"]
mod reference_report;
#[path = "parity/reference_version.rs"]
mod reference_version;
