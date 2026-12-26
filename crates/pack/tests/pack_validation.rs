//! Regression tests for `pobr-pack` fail-closed validation (Codex #18):
//! mismatched `GrantedEffectQualityStats` lengths and invalid `MonsterVarieties.GrantedEffects` FKs
//! must abort compilation with explicit row diagnostics rather than silently truncating or shifting indices.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use sha2::{Digest, Sha256};

fn write_stored_zip(entries: &BTreeMap<&str, Vec<u8>>) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in entries {
        let offset = out.len() as u32;
        let crc = crc32fast::hash(data);
        let len = data.len() as u32;
        let nb = name.as_bytes();
        let nlen = nb.len() as u16;
        // Local file header
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // stored
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&nlen.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(nb);
        out.extend_from_slice(data);
        // Central directory header
        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&len.to_le_bytes());
        central.extend_from_slice(&len.to_le_bytes());
        central.extend_from_slice(&nlen.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(nb);
    }
    let cd_off = out.len() as u32;
    let cd_len = central.len() as u32;
    let count = entries.len() as u16;
    out.extend_from_slice(&central);
    // EOCD
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_len.to_le_bytes());
    out.extend_from_slice(&cd_off.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

fn minimal_facts_zip(overrides: &[(&str, &str)], tag: &str) -> PathBuf {
    let mut files: BTreeMap<&str, Vec<u8>> = BTreeMap::from([
        (
            "facts/tables/Stats.json",
            br#"{"rows":[{"_row":0,"values":{"Id":"base_maximum_life","IsLocal":false}}]}"#
                .to_vec(),
        ),
        ("facts/tables/Mods.json", br#"{"rows":[]}"#.to_vec()),
        (
            "facts/tables/GrantedEffects.json",
            br#"{"rows":[]}"#.to_vec(),
        ),
        (
            "facts/tables/GrantedEffectStatSets.json",
            br#"{"rows":[]}"#.to_vec(),
        ),
        (
            "stat-descriptions/item-descriptions/descriptions.json",
            br#"{"files":{}}"#.to_vec(),
        ),
        (
            "facts/passives.json",
            br#"{"default_graph_instances":[],"definitions":[]}"#.to_vec(),
        ),
        (
            "facts/tables/PassiveSkills.json",
            br#"{"rows":[]}"#.to_vec(),
        ),
        (
            "display-tables/default/tables.json",
            br#"{"Ascendancy":{"rows":[]}}"#.to_vec(),
        ),
        (
            "facts/tables/BaseItemTypes.json",
            br#"{"rows":[]}"#.to_vec(),
        ),
        (
            "facts/tables/ComponentCharges.json",
            br#"{"rows":[]}"#.to_vec(),
        ),
        ("facts/tables/ItemClasses.json", br#"{"rows":[]}"#.to_vec()),
        (
            "facts/tables/SoulCoreTypes.json",
            br#"{"rows":[]}"#.to_vec(),
        ),
        ("facts/tables/SoulCores.json", br#"{"rows":[]}"#.to_vec()),
        (
            "facts/tables/SoulCoreStats.json",
            br#"{"rows":[]}"#.to_vec(),
        ),
        (
            "facts/tables/SoulCoreStatCategories.json",
            br#"{"rows":[]}"#.to_vec(),
        ),
        ("facts/tables/Flasks.json", br#"{"rows":[]}"#.to_vec()),
        ("facts/tables/WeaponTypes.json", br#"{"rows":[]}"#.to_vec()),
        ("facts/tables/ArmourTypes.json", br#"{"rows":[]}"#.to_vec()),
        ("facts/tables/ShieldTypes.json", br#"{"rows":[]}"#.to_vec()),
        (
            "facts/tables/GrantedEffectsPerLevel.json",
            br#"{"rows":[]}"#.to_vec(),
        ),
        (
            "facts/tables/GrantedEffectStatSetsPerLevel.json",
            br#"{"rows":[]}"#.to_vec(),
        ),
        (
            "facts/tables/DefaultMonsterStats.json",
            br#"{"rows":[]}"#.to_vec(),
        ),
        ("facts/tables/ActiveSkills.json", br#"{"rows":[]}"#.to_vec()),
        (
            "facts/tables/ActiveSkillType.json",
            br#"{"rows":[]}"#.to_vec(),
        ),
        (
            "stat-descriptions/supplement/tables.json",
            br#"{"UniqueMagesLegacy":{"rows":[]},"Affinities":{"rows":[]}}"#.to_vec(),
        ),
        (
            "facts/tables/GrantedEffectQualityStats.json",
            br#"{"rows":[]}"#.to_vec(),
        ),
        (
            "facts/tables/MonsterVarieties.json",
            br#"{"rows":[]}"#.to_vec(),
        ),
        ("facts/tables/MonsterTypes.json", br#"{"rows":[]}"#.to_vec()),
        (
            "facts/tables/MonsterResistances.json",
            br#"{"rows":[]}"#.to_vec(),
        ),
        (
            "facts/tables/MinionGemLevelScaling.json",
            br#"{"rows":[]}"#.to_vec(),
        ),
    ]);
    for &(k, v) in overrides {
        files.insert(k, v.as_bytes().to_vec());
    }
    let mut manifest_files = serde_json::Map::new();
    for (k, v) in &files {
        let mut h = Sha256::new();
        h.update(v);
        let hex: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
        manifest_files.insert(
            (*k).to_owned(),
            serde_json::json!({ "bytes": v.len(), "sha256": hex }),
        );
    }
    let manifest = serde_json::json!({
        "target": { "game_patch": "1.0.1.2.2", "realm": "international" },
        "files": manifest_files,
    });
    files.insert("manifest.json", serde_json::to_vec(&manifest).unwrap());

    let path = std::env::temp_dir().join(format!(
        "pobr_pack_validation_{tag}_{}.zip",
        std::process::id()
    ));
    fs::write(&path, write_stored_zip(&files)).unwrap();
    path
}

#[test]
fn rejects_mismatched_quality_stats_and_unknown_monster_granted_effect_fk() {
    // 1. Mismatched Stats vs StatsValuesPermille length must error with row number.
    let p1 = minimal_facts_zip(
        &[(
            "facts/tables/GrantedEffectQualityStats.json",
            r#"{"rows":[{"_row":7,"values":{"GrantedEffect":0,"Stats":[0,1],"StatsValuesPermille":[500],"StatSetIndexes":[]}}]}"#,
        )],
        "qual_len",
    );
    let err1 = pobr_pack::compile_facts_zip(&p1, None).unwrap_err();
    let _ = fs::remove_file(&p1);
    assert!(
        err1.contains("row 7") && err1.contains("mismatched"),
        "unexpected error: {err1}"
    );

    // 2. Unknown MonsterVarieties.GrantedEffects FK must error with row number & monster id.
    let p2 = minimal_facts_zip(
        &[(
            "facts/tables/MonsterVarieties.json",
            r#"{"rows":[{"_row":42,"values":{"Id":"Metadata/Monsters/Broken","Name":"Broken","MonsterTypesKey":0,"LifeMultiplier":100,"DamageMultiplier":100,"AttackSpeed":1000,"CriticalStrikeChance":500,"GrantedEffects":[999]}}]}"#,
        )],
        "mon_fk",
    );
    let err2 = pobr_pack::compile_facts_zip(&p2, None).unwrap_err();
    let _ = fs::remove_file(&p2);
    assert!(
        err2.contains("row 42") && err2.contains("999"),
        "unexpected error: {err2}"
    );

    // 3. Codex re-check #12: mismatched FloatStats/BaseResolvedValues length must error with row number.
    let p3 = minimal_facts_zip(
        &[
            (
                "facts/tables/GrantedEffects.json",
                r#"{"rows":[{"_row":0,"values":{"Id":"TestSkill","IsSupport":false,"StatSet":0}}]}"#,
            ),
            (
                "facts/tables/GrantedEffectStatSets.json",
                r#"{"rows":[{"_row":0,"values":{"Id":"TestSet"}}]}"#,
            ),
            (
                "facts/tables/GrantedEffectStatSetsPerLevel.json",
                r#"{"rows":[{"_row":11,"values":{"StatSet":0,"GemLevel":1,"FloatStats":[0,0],"BaseResolvedValues":[100]}}]}"#,
            ),
        ],
        "float_len",
    );
    let err3 = pobr_pack::compile_facts_zip(&p3, None).unwrap_err();
    let _ = fs::remove_file(&p3);
    assert!(
        err3.contains("row 11") && err3.contains("mismatched"),
        "unexpected error: {err3}"
    );

    // 4. Unknown ConstantStats FK must error with row number & stat fk.
    let p4 = minimal_facts_zip(
        &[
            (
                "facts/tables/GrantedEffects.json",
                r#"{"rows":[{"_row":0,"values":{"Id":"TestSkill","IsSupport":false,"StatSet":19}}]}"#,
            ),
            (
                "facts/tables/GrantedEffectStatSets.json",
                r#"{"rows":[{"_row":19,"values":{"Id":"TestSet","ConstantStats":[888],"ConstantStatsValues":[10]}}]}"#,
            ),
        ],
        "const_fk",
    );
    let err4 = pobr_pack::compile_facts_zip(&p4, None).unwrap_err();
    let _ = fs::remove_file(&p4);
    assert!(
        err4.contains("row 19") && err4.contains("888"),
        "unexpected error: {err4}"
    );

    // 5. Unknown GrantedEffects.StatSet row must error with row number.
    let p5 = minimal_facts_zip(
        &[(
            "facts/tables/GrantedEffects.json",
            r#"{"rows":[{"_row":23,"values":{"Id":"BrokenSkill","IsSupport":false,"StatSet":777}}]}"#,
        )],
        "statset_fk",
    );
    let err5 = pobr_pack::compile_facts_zip(&p5, None).unwrap_err();
    let _ = fs::remove_file(&p5);
    assert!(
        err5.contains("row 23") && err5.contains("777"),
        "unexpected error: {err5}"
    );

    // 6. Codex 373c3d0a #8: Missing GemLevel must NOT bypass FloatStats/BaseResolvedValues check or skip silently.
    let p6 = minimal_facts_zip(
        &[
            (
                "facts/tables/GrantedEffects.json",
                r#"{"rows":[{"_row":0,"values":{"Id":"TestSkill","IsSupport":false,"StatSet":0}}]}"#,
            ),
            (
                "facts/tables/GrantedEffectStatSets.json",
                r#"{"rows":[{"_row":0,"values":{"Id":"TestSet"}}]}"#,
            ),
            (
                "facts/tables/GrantedEffectStatSetsPerLevel.json",
                r#"{"rows":[{"_row":11,"values":{"StatSet":0,"FloatStats":[0,0],"BaseResolvedValues":[100]}}]}"#,
            ),
        ],
        "sspl_no_lvl_bad_len",
    );
    let err6 = pobr_pack::compile_facts_zip(&p6, None).unwrap_err();
    let _ = fs::remove_file(&p6);
    assert!(
        err6.contains("row 11") && err6.contains("mismatched"),
        "unexpected error: {err6}"
    );

    let p7 = minimal_facts_zip(
        &[
            (
                "facts/tables/GrantedEffects.json",
                r#"{"rows":[{"_row":0,"values":{"Id":"TestSkill","IsSupport":false,"StatSet":0}}]}"#,
            ),
            (
                "facts/tables/GrantedEffectStatSets.json",
                r#"{"rows":[{"_row":0,"values":{"Id":"TestSet"}}]}"#,
            ),
            (
                "facts/tables/GrantedEffectStatSetsPerLevel.json",
                r#"{"rows":[{"_row":12,"values":{"StatSet":0}}]}"#,
            ),
        ],
        "sspl_no_lvl",
    );
    let err7 = pobr_pack::compile_facts_zip(&p7, None).unwrap_err();
    let _ = fs::remove_file(&p7);
    assert!(
        err7.contains("row 12") && err7.contains("missing GemLevel"),
        "unexpected error: {err7}"
    );
}

#[test]
fn rejects_orphan_flask_properties() {
    let path = minimal_facts_zip(
        &[(
            "facts/tables/Flasks.json",
            r#"{"rows":[{"_row":9,"values":{"BaseItemType":42,"RecoveryTime":30,"LifePerUse":100,"ManaPerUse":0}}]}"#,
        )],
        "flask_fk",
    );
    let err = pobr_pack::compile_facts_zip(&path, None).unwrap_err();
    let _ = fs::remove_file(path);
    assert!(err.contains("unknown base in Flasks row 9"), "{err}");
}
