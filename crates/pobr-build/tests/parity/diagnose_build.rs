//! Diagnosis observer invariant: `pobr_build::diagnose` must never alter
//! calculation outputs relative to `pobr_build::calculate_with_data`.
//!
//! The interactive per-build diagnostic report CLI now lives in
//! `tools/pobr-parity` (`pobr-parity diagnose <target>`).

use std::path::{Path, PathBuf};

use pobr_build::{DataOrchestratorOptions, diagnose, import_build_from_code};

fn repo_path(relative: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(relative)
}

/// The committed builds exercised for diagnosis invariance (holdout excluded).
const WORKED_CORPORA: [&str; 3] = [
    "examples/reference-builds/tuned/builds",
    "examples/wasm-benchmark/builds",
    "examples/demo-bd-test/builds",
];

fn committed_codes() -> Vec<String> {
    WORKED_CORPORA
        .iter()
        .flat_map(|corpus| std::fs::read_dir(repo_path(corpus)).into_iter().flatten())
        .filter_map(|entry| std::fs::read_to_string(entry.ok()?.path().join("code.txt")).ok())
        .collect()
}

/// Diagnosing a build is observing it: the numbers are those of a plain
/// calculation, for every committed build.
#[test]
fn diagnosis_does_not_change_the_result() {
    let data = super::test_data();
    let options = DataOrchestratorOptions::against_reference_enemy();
    let codes = committed_codes();
    assert!(codes.len() >= 20, "{} committed builds", codes.len());
    for code in codes {
        let build = import_build_from_code(&code).expect("import").build;
        let plain = pobr_build::calculate_with_data(&build, &data, &options).expect("calculate");
        let diagnosis = diagnose(&build, &data, &options).expect("diagnose");
        let name = format!(
            "{} {}",
            build.character.ascendancy_name, build.character.level
        );
        // Debug text, so a NaN output still compares equal to itself.
        assert_eq!(
            format!("{:?}", diagnosis.session.output()),
            format!("{plain:?}"),
            "{name}"
        );
        assert_eq!(
            diagnosis.unparsed_lines,
            diagnosis.session.unsupported_modifier_texts(),
            "{name}"
        );
        assert!(!diagnosis.read_names.is_empty(), "{name}");
    }
}
