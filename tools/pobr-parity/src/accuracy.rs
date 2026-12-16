//! `pobr-parity accuracy`: agreement with the reference values build codes
//! carry, for the current corpus or an explicit directory of `*/code.txt`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use pobr_build::{
    BuildData, DataOrchestratorOptions, ImportedBuild, calculate_with_data_session,
    import_build_from_code_with_classes,
};

use crate::corpus::CURRENT_BUILDS;
use crate::diagnose::repo_root;
use crate::exporter_impact::exporter_rule_impacts;
use crate::exporter_rules::{ExporterCoverage, ParityData};
use crate::reference_check::{ReferenceRow, compare_build_to_reference, damage_row};

pub const TOL: f64 = 0.05;

/// Build directories (`*/code.txt`) under `root`, sorted by path.
pub fn builds_in(root: &Path) -> Result<Vec<PathBuf>, String> {
    let mut dirs = Vec::new();
    for entry in std::fs::read_dir(root).map_err(|e| format!("read {}: {e}", root.display()))? {
        let path = entry
            .map_err(|e| format!("read {}: {e}", root.display()))?
            .path();
        if path.join("code.txt").is_file() {
            dirs.push(path);
        }
    }
    if dirs.is_empty() {
        return Err(format!(
            "no build directories (*/code.txt) found under {}",
            root.display()
        ));
    }
    dirs.sort();
    Ok(dirs)
}

fn import(dir: &Path, data: &BuildData) -> Result<ImportedBuild, String> {
    let code = std::fs::read_to_string(dir.join("code.txt"))
        .map_err(|e| format!("read {}/code.txt: {e}", dir.display()))?;
    import_build_from_code_with_classes(&code, &data.passive_classes)
        .map_err(|e| format!("{}: import failed: {e}", dir.display()))
}

/// How a corpus compares with the reference its codes carry.
#[derive(Default)]
pub struct Agreement {
    pub builds: usize,
    pub dps_builds: usize,
    pub rows: usize,
    pub agreeing_rows: usize,
    /// stat id -> (agreeing builds, compared builds)
    pub per_stat: BTreeMap<String, (usize, usize)>,
    /// rule_id -> (coverage, present builds, changed builds, changed rows)
    pub beyond: BTreeMap<String, (ExporterCoverage, usize, usize, usize)>,
}

/// Compares every build under `root`; `verbose` prints each build's misses.
pub fn corpus_agreement(
    root: &Path,
    parity: &ParityData,
    verbose: bool,
    impact: bool,
) -> Result<Agreement, String> {
    let full_data = parity.full_data();
    let ref_data = parity.reference_data();
    let native_options = DataOrchestratorOptions::against_reference_enemy();
    let ref_options = parity.reference_options(native_options.clone());

    let mut total = Agreement::default();
    for dir in builds_in(root)? {
        let name = dir.file_name().unwrap().to_string_lossy().to_string();
        let ImportedBuild { build, report } = import(&dir, full_data)?;
        if report.reference_stats.is_empty() {
            if verbose {
                println!("\n##### {name} :: no reference stats in the code #####");
            }
            continue;
        }
        let ref_session = calculate_with_data_session(&build, ref_data, &ref_options)
            .map_err(|error| format!("{name}: calculation failed: {error}"))?;
        if impact {
            let full_session = calculate_with_data_session(&build, full_data, &ref_options)
                .map_err(|e| format!("{name}: full-rules calculation failed: {e}"))?;
            let impacts = exporter_rule_impacts(
                &build,
                parity,
                &native_options,
                &report,
                &full_session,
                &ref_session,
            )
            .map_err(|e| format!("{name}: rule impact failed: {e}"))?;
            for rule in impacts {
                let entry = total
                    .beyond
                    .entry(rule.rule_id)
                    .or_insert((rule.exporter, 0, 0, 0));
                entry.1 += 1;
                entry.2 += usize::from(rule.changed_rows > 0);
                entry.3 += rule.changed_rows;
            }
        }
        let rows = compare_build_to_reference(&build, ref_data, ref_session.output(), &report);
        let misses: Vec<&ReferenceRow> = rows.iter().filter(|row| !row.agrees(TOL)).collect();
        total.builds += 1;
        total.rows += rows.len();
        total.agreeing_rows += rows.len() - misses.len();
        for row in &rows {
            let entry = total.per_stat.entry(row.id.clone()).or_default();
            entry.0 += usize::from(row.agrees(TOL));
            entry.1 += 1;
        }
        total.dps_builds += usize::from(damage_row(&rows).is_some_and(|row| row.agrees(TOL)));
        if !verbose {
            continue;
        }

        println!(
            "\n##### {name} :: {}/{} agree, {} unsupported lines #####",
            rows.len() - misses.len(),
            rows.len(),
            ref_session.unsupported_modifier_texts().len(),
        );
        for item in report.missing_items() {
            println!(
                "  ! missing item {:?} ({}): {}",
                item.used_in, item.name, item.reason
            );
        }
        for row in misses {
            let ratio = row
                .ratio()
                .map_or_else(|| "—".to_string(), |ratio| format!("{ratio:.2}x"));
            println!(
                "    {:<28}{:>16.2}{:>16.2}{:>9}",
                row.id, row.pobr, row.reference, ratio
            );
        }
    }
    Ok(total)
}

fn print_beyond(total: &Agreement) {
    println!(
        "  beyond PoB2 (each absent rule enabled alone on reference basis; differs stays enabled):"
    );
    for (id, (coverage, present, builds, rows)) in &total.beyond {
        println!(
            "    {id} [{coverage:?}]: {present} present builds; {builds} changed builds, {rows} changed rows"
        );
    }
}

fn percent(part: usize, whole: usize) -> f64 {
    100.0 * part as f64 / whole.max(1) as f64
}

/// Runs the `accuracy` dashboard for one directory or the current corpus.
pub fn run_accuracy(
    dir: Option<&Path>,
    data_dir: &Path,
    impact: bool,
    fresh_guard: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let parity = ParityData::for_comparison(data_dir, fresh_guard)?;
    if fresh_guard {
        println!(
            "Reference includes active charm Guard and assumes fresh flask Guard unless an amount was specified."
        );
    }
    let repo = repo_root();

    let Some(root) = dir else {
        println!(
            "\n================ REFERENCE SUMMARY (tol {:.0}%) ================",
            TOL * 100.0
        );
        println!(
            "{:<44}{:>8}{:>14}{:>20}",
            "set", "builds", "TotalDPS", "rows"
        );
        let total = corpus_agreement(&repo.join(CURRENT_BUILDS), &parity, false, impact)?;
        println!(
            "{:<44}{:>8}{:>8} {:>4.0}%{:>11}/{:<5}{:>5.1}%",
            CURRENT_BUILDS,
            total.builds,
            total.dps_builds,
            percent(total.dps_builds, total.builds),
            total.agreeing_rows,
            total.rows,
            percent(total.agreeing_rows, total.rows)
        );
        if impact {
            print_beyond(&total);
        }
        return Ok(());
    };

    let total = corpus_agreement(root, &parity, true, impact)?;
    println!(
        "\n================ REFERENCE SUMMARY (tol {:.0}%) ================",
        TOL * 100.0
    );
    println!("corpus: {}", root.display());
    println!(
        "builds: {}; TotalDPS agrees on {}",
        total.builds, total.dps_builds
    );
    println!(
        "rows: {}/{} = {:.1}%",
        total.agreeing_rows,
        total.rows,
        percent(total.agreeing_rows, total.rows)
    );
    if impact {
        print_beyond(&total);
    }
    println!("stats that disagree on at least one build (agree/compared):");
    let mut stats: Vec<_> = total
        .per_stat
        .into_iter()
        .filter(|(_, (agree, compared))| agree < compared)
        .collect();
    stats.sort_by_key(|(id, (agree, compared))| (*agree * 1000 / *compared, id.clone()));
    for (id, (agree, compared)) in stats {
        println!("    {id:<28}{agree}/{compared}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::builds_in;

    #[test]
    fn builds_in_fails_closed_on_empty_or_non_build_directory_and_sorts_matches() {
        let tmp =
            std::env::temp_dir().join(format!("pobr-accuracy-builds-in-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let err = builds_in(&tmp).unwrap_err();
        assert!(err.contains("no build directories"), "{err}");

        // Non-build entries (loose file and subdirectory without code.txt) still fail.
        std::fs::write(tmp.join("README.md"), "empty").unwrap();
        std::fs::create_dir_all(tmp.join("empty-subdir")).unwrap();
        assert!(builds_in(&tmp).is_err());

        // Valid `*/code.txt` directories are returned in sorted order.
        for name in ["build-b", "build-a"] {
            let dir = tmp.join(name);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("code.txt"), "stub").unwrap();
        }
        let found = builds_in(&tmp).expect("valid builds");
        let names: Vec<String> = found
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["build-a", "build-b"]);

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
