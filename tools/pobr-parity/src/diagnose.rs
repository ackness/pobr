//! `pobr-parity diagnose`: one build, everything it said that the result does
//! not reflect (import losses, reference differences, and every dropped input).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use pobr_build::{
    DataOrchestratorOptions, ImportedBuild, ModifierRef, calculate_with_data, diagnose,
    import_build_from_code_with_classes,
};

use crate::accuracy::{TOL, builds_in};
use crate::basis::on_reference_basis;
use crate::corpus::CURRENT_BUILDS;
use crate::exporter_rules::cached_parity_data;
use crate::reference_check::compare_build_to_reference;

/// Resolves the repository root from `CARGO_MANIFEST_DIR` (`tools/pobr-parity`).
pub fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn build_code(target: &str, repo: &Path) -> Result<(String, String), String> {
    let path = PathBuf::from(target);
    let read = |file: &Path| {
        std::fs::read_to_string(file).map_err(|e| format!("read {}: {e}", file.display()))
    };
    if path.join("code.txt").is_file() {
        return Ok((target.to_string(), read(&path.join("code.txt"))?));
    }
    if path.is_file() {
        return Ok((target.to_string(), read(&path)?));
    }
    let matches: Vec<PathBuf> = builds_in(&repo.join(CURRENT_BUILDS))?
        .into_iter()
        .filter(|dir| {
            dir.file_name()
                .is_some_and(|name| name.to_string_lossy().contains(target))
        })
        .collect();
    match matches.as_slice() {
        [dir] => Ok((
            dir.file_name().unwrap().to_string_lossy().to_string(),
            read(&dir.join("code.txt"))?,
        )),
        [] => Err(format!(
            "{target}: no such directory, file or committed build"
        )),
        many => Err(format!(
            "{target} matches {} builds: {:?}",
            many.len(),
            many.iter()
                .map(|dir| dir.file_name().unwrap().to_string_lossy().to_string())
                .collect::<Vec<_>>()
        )),
    }
}

fn committed_codes(repo: &Path) -> Vec<String> {
    builds_in(&repo.join(CURRENT_BUILDS))
        .unwrap_or_default()
        .into_iter()
        .filter_map(|dir| std::fs::read_to_string(dir.join("code.txt")).ok())
        .collect()
}

fn print_modifiers<'a>(modifiers: impl Iterator<Item = &'a ModifierRef>) {
    let mut last = String::new();
    for modifier in modifiers {
        let head = format!("{} {:?}", modifier.name, modifier.mod_type);
        if head != last {
            println!("    {head}");
            last = head;
        }
        println!("        {:>10}  {}", modifier.value, modifier.source);
    }
}

fn from_config(modifier: &ModifierRef) -> bool {
    ["Config:", "EnemyConfig:", "GameConstant:"]
        .iter()
        .any(|kind| modifier.source.starts_with(kind))
}

fn resolve_data_version(data_dir: &Path) -> String {
    pobr_gamedata::GameData::new(data_dir)
        .manifest()
        .map(|manifest| manifest.poe_version)
        .unwrap_or_else(|_| {
            data_dir.file_name().map_or_else(
                || data_dir.display().to_string(),
                |name| name.to_string_lossy().into_owned(),
            )
        })
}

fn format_energy_trigger_summary(output: &pobr_calc::calc::OutputTable) -> Option<String> {
    if output.energy_trigger_maximum <= 0.0 {
        return None;
    }
    Some(match &output.energy_trigger_source {
        Some(source) => format!(
            "triggered {:.3} times a second: its meta gem holds {:.0} Energy and {source} gives it {:.2} per critical hit",
            output.skill_trigger_rate,
            output.energy_trigger_maximum,
            output.energy_per_trigger_event,
        ),
        None => {
            let reason = output
                .energy_trigger
                .as_ref()
                .and_then(|terms| terms.missing_source)
                .map(|missing| format!(" ({missing})"))
                .unwrap_or_default();
            format!(
                "in a meta gem that holds {:.0} Energy; no Energy source fills it{reason}, so trigger rate and DPS are 0",
                output.energy_trigger_maximum,
            )
        }
    })
}

/// Runs the full diagnostic report for `target` (build directory, code file, or
/// committed build name fragment) and prints it to stdout (matching the
/// historical `diagnose_build` output format).
pub fn run_diagnose(target: &str, data_dir: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let repo = repo_root();
    let (name, code) = build_code(target, &repo)?;
    let parity = cached_parity_data(data_dir)?;
    let data = parity.full_data();
    let ImportedBuild { build, report } =
        import_build_from_code_with_classes(&code, &data.passive_classes)
            .map_err(|e| format!("{name}: import failed: {e}"))?;
    let ref_data = parity.reference_data();
    let options = DataOrchestratorOptions::against_reference_enemy();
    let diagnosis =
        diagnose(&build, data, &options).map_err(|e| format!("{name}: calculation failed: {e}"))?;
    let output = diagnosis.session.output();

    println!("\n################ {name} ################");
    println!(
        "{} / {} level {}, data {}",
        build.character.class_name,
        build.character.ascendancy_name,
        build.character.level,
        resolve_data_version(data_dir),
    );

    match &diagnosis.main_skill {
        Some(skill) => {
            let from = if skill.gem_id == skill.skill_id {
                String::new()
            } else {
                format!(", at the level of {}", skill.gem_id)
            };
            println!(
                "main skill {}{from}: gem level {} + {} from items, passives and supports, quality {}, stat set {}",
                skill.skill_id,
                skill.gem_level,
                skill.bonus_levels,
                skill.quality,
                skill
                    .stat_set_index
                    .map_or_else(|| "default".to_string(), |index| index.to_string()),
            );
        }
        None => println!("main skill: none resolves"),
    }
    if let Some(summary) = format_energy_trigger_summary(output) {
        println!("{summary}");
    }

    println!("\n== 1. Import: what the build code holds that the build does not");
    let mut import_losses = 0;
    for item in report.missing_items() {
        import_losses += 1;
        println!(
            "    item not read, in {:?}: {} ({})",
            item.used_in, item.name, item.reason
        );
    }
    for item in &report.unmodelled_slots {
        import_losses += 1;
        println!("    slot not modelled, {}: {}", item.slot, item.name);
    }
    if import_losses == 0 {
        println!("    nothing");
    }

    println!(
        "\n== 2. Result against the reference the code carries (tolerance {:.0}%)",
        TOL * 100.0
    );
    if report.reference_stats.is_empty() {
        println!("    the code carries no reference stats");
    } else {
        let on_ref = calculate_with_data(&build, ref_data, &on_reference_basis(options.clone()))
            .map_err(|e| format!("{name}: calculation failed: {e}"))?;
        if output
            .energy_trigger
            .as_ref()
            .is_some_and(|terms| !terms.at_own_rate)
        {
            println!(
                "    (the triggered spell is counted at its own rate of use, as the reference counts it)"
            );
        }
        let rows = compare_build_to_reference(&build, ref_data, &on_ref, &report);
        let misses: Vec<_> = rows.iter().filter(|row| !row.agrees(TOL)).collect();
        println!(
            "    {} of {} stats agree",
            rows.len() - misses.len(),
            rows.len()
        );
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

    println!(
        "\n== 3. Lines no rule parses ({})",
        diagnosis.unparsed_lines.len()
    );
    for line in &diagnosis.unparsed_lines {
        println!("    {line}");
    }

    println!(
        "\n== 4. Gem stats with a stat-map entry the engine rejected ({}; {} more have no entry)",
        diagnosis.unmapped_stats.len(),
        diagnosis.unknown_stats.len(),
    );
    for stat in &diagnosis.unmapped_stats {
        println!("    {:<40} {:<46} {}", stat.owner, stat.stat, stat.reason);
    }
    let mut owner = "";
    for (stat_owner, stat) in &diagnosis.unknown_stats {
        if stat_owner != owner {
            owner = stat_owner;
            println!("   no entry, {owner}:");
        }
        println!("        {stat}");
    }

    let config_sets = |variable: &str| {
        let name = format!("Multiplier:{variable}");
        data.config_catalog.as_ref().is_some_and(|catalog| {
            catalog.options.iter().any(|option| {
                option
                    .effects
                    .iter()
                    .chain(option.option_effects.values().flatten())
                    .any(|effect| effect.name == name)
            })
        })
    };
    println!(
        "\n== 5. Modifiers that scale by a multiplier nothing set ({})",
        diagnosis.unprovided_multipliers.len()
    );
    let mut last = "";
    for (variable, modifier) in &diagnosis.unprovided_multipliers {
        if variable != last {
            let provider = if config_sets(variable) {
                "a config option can set it; this build did not"
            } else {
                "no config option sets it: the engine must, and did not"
            };
            println!("    Multiplier:{variable}  ({provider})");
            last = variable;
        }
        println!(
            "        {} {:?} {}  {}",
            modifier.name, modifier.mod_type, modifier.value, modifier.source
        );
    }

    let (config_off, nothing_sets): (Vec<_>, Vec<_>) = diagnosis
        .unset_conditions
        .iter()
        .partition(|unset| unset.config_option.is_some());
    println!(
        "\n== 6. Modifiers that wait for a condition nothing sets ({} conditions)",
        nothing_sets.len()
    );
    for unset in nothing_sets {
        let flag = if unset.flagged {
            "; a stored Condition flag says it holds, and nothing copies that into the calculation"
        } else {
            ""
        };
        println!(
            "    {}  ({} modifiers{flag})",
            unset.condition,
            unset.modifiers.len()
        );
        for modifier in unset.modifiers.iter().take(3) {
            println!(
                "        {} {:?} {}  {}",
                modifier.name, modifier.mod_type, modifier.value, modifier.source
            );
        }
        if unset.modifiers.len() > 3 {
            println!("        … and {} more", unset.modifiers.len() - 3);
        }
    }
    if !config_off.is_empty() {
        println!("   config: off (a config option sets these; this build leaves it off):");
        for unset in config_off {
            println!(
                "    {:<36}{:<40}{} modifiers",
                unset.condition,
                unset.config_option.as_deref().unwrap_or_default(),
                unset.modifiers.len()
            );
        }
    }

    let mut read_somewhere: BTreeSet<String> = diagnosis.read_names.iter().cloned().collect();
    for other in committed_codes(&repo) {
        if let Ok(imported) = import_build_from_code_with_classes(&other, &data.passive_classes)
            && let Ok(other) = diagnose(&imported.build, data, &options)
        {
            read_somewhere.extend(other.read_names);
        }
    }
    let (no_reader, unused): (Vec<&ModifierRef>, Vec<&ModifierRef>) = diagnosis
        .unread_modifiers
        .iter()
        .partition(|modifier| !read_somewhere.contains(&modifier.name));
    let (from_config, from_build): (Vec<&ModifierRef>, Vec<&ModifierRef>) = no_reader
        .into_iter()
        .partition(|modifier| from_config(modifier));

    println!(
        "\n== 7. Stored modifiers no committed build's calculation reads ({})",
        from_build.len()
    );
    println!("   The character has these; the name they are stored under has no reader.");
    print_modifiers(from_build.into_iter());

    let set_by_build = |modifier: &ModifierRef| {
        modifier
            .source
            .strip_prefix("Config:config.")
            .and_then(|rest| rest.split(' ').next())
            .is_some_and(|var| build.config.raw_inputs.values.contains_key(var))
    };
    let (set, defaults): (Vec<&ModifierRef>, Vec<&ModifierRef>) = from_config
        .into_iter()
        .partition(|modifier| set_by_build(modifier));
    println!(
        "\n== 8. Config inputs this build sets, written to a name nothing reads ({})",
        set.len()
    );
    for modifier in set {
        println!(
            "    {:<44}{:>8}  {}",
            modifier.name, modifier.value, modifier.source
        );
    }
    let mut default_names: Vec<&str> = defaults
        .iter()
        .map(|modifier| modifier.name.as_str())
        .collect();
    default_names.dedup();
    println!(
        "   and {} config defaults under names nothing reads: {}",
        defaults.len(),
        default_names.join(", ")
    );

    let mut names: Vec<&str> = unused
        .iter()
        .map(|modifier| modifier.name.as_str())
        .collect();
    names.dedup();
    println!(
        "\n== 9. Stored modifiers this build's skill had no use for ({} under {} names; other builds read them)",
        unused.len(),
        names.len()
    );
    println!("    {}", names.join(", "));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use pobr_calc::calc::OutputTable;
    use pobr_calc::calc::energy::EnergyTriggerTerms;

    #[test]
    fn resolve_data_version_reads_given_data_dir_manifest_or_dir_name() {
        let tmp =
            std::env::temp_dir().join(format!("pobr-diagnose-version-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let dir = tmp.join("9.9.9.custom");
        std::fs::create_dir_all(&dir).unwrap();

        // Without manifest.json, falls back to directory name instead of data/CURRENT.
        assert_eq!(resolve_data_version(&dir), "9.9.9.custom");

        // With manifest.json, reads `poe_version` from that directory.
        std::fs::write(
            dir.join("manifest.json"),
            r#"{"schema_version":3,"contract_version":1,"poe_version":"9.9.9.manifest","domains":{"base":[],"overlay":[],"generated":[]},"languages":[],"files":{}}"#,
        )
        .unwrap();
        assert_eq!(resolve_data_version(&dir), "9.9.9.manifest");

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn energy_trigger_summary_reports_zero_rate_and_dps_when_source_is_missing() {
        let mut output = OutputTable::default();
        assert!(format_energy_trigger_summary(&output).is_none());

        output.energy_trigger_maximum = 240.0;
        output.energy_trigger = Some(EnergyTriggerTerms {
            maximum_energy: 240.0,
            energy_per_trigger: 240.0,
            source: None,
            at_own_rate: false,
            missing_source: Some("EnergyNeedsDodgeRolls"),
            events_per_second: 0.0,
            energy_per_event: 0.0,
            refund_half_chance: 0.0,
            events_per_trigger: 0.0,
            energy_limited_rate: 0.0,
            trigger_rate_cap: 10.0,
            triggers_per_second: 0.0,
            invocation: false,
            rate_multiplier: 0.0,
        });
        let missing = format_energy_trigger_summary(&output).expect("missing source summary");
        assert!(missing.contains("240 Energy"), "{missing}");
        assert!(missing.contains("EnergyNeedsDodgeRolls"), "{missing}");
        assert!(missing.contains("trigger rate and DPS are 0"), "{missing}");
        assert!(!missing.contains("at its own rate"), "{missing}");

        output.energy_trigger_source = Some("SparkPlayer".into());
        output.skill_trigger_rate = 1.25;
        output.energy_per_trigger_event = 20.0;
        let sourced = format_energy_trigger_summary(&output).expect("sourced summary");
        assert!(sourced.contains("1.250 times a second"), "{sourced}");
        assert!(sourced.contains("SparkPlayer"), "{sourced}");
    }
}
