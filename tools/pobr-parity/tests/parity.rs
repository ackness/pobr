//! Current reference comparison and corpus regression suite.

use std::path::{Path, PathBuf};

use pobr_build::{ImportedBuild, import_build_from_code_with_classes};
use pobr_parity::accuracy::builds_in;
use pobr_parity::corpus::CURRENT_BUILDS;
use pobr_parity::diagnose::repo_root;

fn parity_data() -> &'static pobr_parity::ParityData {
    static DATA: std::sync::LazyLock<pobr_parity::ParityData> = std::sync::LazyLock::new(|| {
        pobr_parity::ParityData::load(&pobr_gamedata::current_data_dir())
            .expect("load current repository parity data")
    });
    &DATA
}

fn corpus_dir() -> PathBuf {
    repo_root().join(CURRENT_BUILDS)
}

fn current_builds() -> Vec<PathBuf> {
    builds_in(&corpus_dir()).expect("read current reference builds")
}

fn import(dir: &Path) -> ImportedBuild {
    let code = std::fs::read_to_string(dir.join("code.txt")).expect("read code.txt");
    import_build_from_code_with_classes(&code, &parity_data().full_data().passive_classes)
        .unwrap_or_else(|e| panic!("{}: import failed: {e}", dir.display()))
}

#[path = "parity/golden_canary.rs"]
mod golden_canary;
#[path = "parity/modifier_corpus.rs"]
mod modifier_corpus;
#[path = "parity/reference_report.rs"]
mod reference_report;
