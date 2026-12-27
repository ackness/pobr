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
        (
            "stat-descriptions/item-descriptions/descriptions.json",
            br#"{"files":{}}"#.to_vec(),
        ),
        (
            "facts/passives.json",
            br#"{"class_overrides":[],"default_graph_instances":[],"definitions":[]}"#.to_vec(),
        ),
        (
            "display-tables/default/tables.json",
            br#"{"Ascendancy":{"rows":[]}}"#.to_vec(),
        ),
        (
            "stat-descriptions/supplement/tables.json",
            br#"{"UniqueMagesLegacy":{"rows":[]},"Affinities":{"rows":[]},"AffinityTypes":{"rows":[]},"SkillGemsForUniqueStat":{"rows":[]}}"#.to_vec(),
        ),
    ]);
    for path in [
        "facts/tables/ActiveSkillType.json",
        "facts/tables/ActiveSkills.json",
        "facts/tables/ArmourTypes.json",
        "facts/tables/BaseItemTypes.json",
        "facts/tables/Characters.json",
        "facts/tables/ComponentCharges.json",
        "facts/tables/CostTypes.json",
        "facts/tables/BuffDefinitions.json",
        "facts/tables/BuffTemplates.json",
        "facts/tables/DefaultMonsterStats.json",
        "facts/tables/Flasks.json",
        "facts/tables/GrantedEffectQualityStats.json",
        "facts/tables/GrantedEffectStatSets.json",
        "facts/tables/GrantedEffectStatSetsPerLevel.json",
        "facts/tables/GrantedEffects.json",
        "facts/tables/GrantedEffectsPerLevel.json",
        "facts/tables/ItemClasses.json",
        "facts/tables/MinionGemLevelScaling.json",
        "facts/tables/MinionType.json",
        "facts/tables/Mods.json",
        "facts/tables/MonsterResistances.json",
        "facts/tables/MonsterTypes.json",
        "facts/tables/MonsterVarieties.json",
        "facts/tables/PassiveSkills.json",
        "facts/tables/ShieldTypes.json",
        "facts/tables/SoulCoreStatCategories.json",
        "facts/tables/SoulCoreStats.json",
        "facts/tables/SoulCoreTypes.json",
        "facts/tables/SoulCores.json",
        "facts/tables/Tags.json",
        "facts/tables/WeaponTypes.json",
    ] {
        files.insert(path, br#"{"rows":[]}"#.to_vec());
    }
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

#[track_caller]
fn reject(overrides: &[(&str, &str)], tag: &str, expected: &[&str]) {
    let path = minimal_facts_zip(overrides, tag);
    let error = pobr_pack::compile_facts_zip(&path, None).unwrap_err();
    let _ = fs::remove_file(path);
    assert!(
        expected.iter().all(|s| error.contains(s)),
        "{tag}: expected {expected:?}, got {error}"
    );
}

#[test]
fn ui_stat_sets_keep_native_indices_across_hidden_labels() {
    use serde_json::json;

    let constants =
        serde_json::to_value(pobr_core::pack_domains::GameConstants::default()).unwrap();
    let rows: Vec<_> = constants
        .as_object()
        .unwrap()
        .keys()
        .enumerate()
        .map(|(i, id)| json!({"_row":i,"values":{"Id":id,"Value":1,"Divisor":1}}))
        .collect();
    let constants = json!({"rows":rows}).to_string();
    let display = r#"{"Ascendancy":{"rows":[]},"GemEffects":{"rows":[]}}"#;
    let active = r#"{"rows":[{"_row":2,"values":{"Id":"Skill","DisplayedName":"Skill"}}]}"#;
    let effects = r#"{"rows":[
        {"_row":0,"values":{"Id":"Test","ActiveSkill":2,"Unknown6":0,"StatSet":9,"AdditionalStatSets":[4,8]}}
    ]}"#;
    let sets = r#"{"rows":[
        {"_row":4,"values":{"Id":"HiddenPart","Label":0}},
        {"_row":8,"values":{"Id":"SecondHit","Label":5}},
        {"_row":9,"values":{"Id":"FirstHit","Label":null}}
    ]}"#;
    let labels = r#"{"rows":[
        {"_row":5,"values":{"Id":"Explosion","Text":"Explosion","Flag0":true}},
        {"_row":0,"values":{"Id":"Hidden","Text":"Hidden","Flag0":false}}
    ]}"#;
    let path = minimal_facts_zip(
        &[
            ("facts/tables/GameConstants.json", &constants),
            (
                "passive-tree/tree-reference/official-tree-test.json",
                r#"{"skillOverrides":{}}"#,
            ),
            ("display-tables/default/tables.json", display),
            ("facts/tables/SkillGems.json", r#"{"rows":[]}"#),
            ("facts/tables/ActiveSkills.json", active),
            ("facts/tables/GrantedEffects.json", effects),
            ("facts/tables/GrantedEffectStatSets.json", sets),
            ("facts/tables/GrantedEffectLabels.json", labels),
        ],
        "ui_sets",
    );
    let compiled = pobr_pack::compile_facts_bundle(&path, None, &[], true);
    fs::remove_file(path).unwrap();
    let (pack, _, catalog) = compiled.unwrap();
    assert_eq!(pack.skill_sets.len(), 3);
    assert_eq!(
        json!(catalog.unwrap().skills[0])["stat_sets"],
        json!([{"index":0,"set_id":"FirstHit"},{"index":2,"set_id":"SecondHit","label":"Explosion"}])
    );
}

#[test]
fn rejects_mismatched_quality_stats_and_unknown_monster_granted_effect_fk() {
    reject(
        &[(
            "facts/tables/GrantedEffectQualityStats.json",
            r#"{"rows":[{"_row":7,"values":{"GrantedEffect":0,"Stats":[0,1],"StatsValuesPermille":[500],"StatSetIndexes":[]}}]}"#,
        )],
        "qual_len",
        &["row 7", "mismatched"],
    );

    reject(
        &[(
            "facts/tables/MonsterVarieties.json",
            r#"{"rows":[{"_row":42,"values":{"Id":"Metadata/Monsters/Broken","Name":"Broken","MonsterTypesKey":0,"LifeMultiplier":100,"DamageMultiplier":100,"AttackSpeed":1000,"CriticalStrikeChance":500,"GrantedEffects":[999]}}]}"#,
        )],
        "mon_fk",
        &["row 42", "999"],
    );

    // Missing GemLevel must not bypass validation of paired arrays.
    for (tag, row, expected) in [
        (
            "float_len",
            r#"{"rows":[{"_row":11,"values":{"StatSet":0,"GemLevel":1,"FloatStats":[0,0],"BaseResolvedValues":[100]}}]}"#,
            ["row 11", "mismatched"],
        ),
        (
            "sspl_no_lvl_bad_len",
            r#"{"rows":[{"_row":11,"values":{"StatSet":0,"FloatStats":[0,0],"BaseResolvedValues":[100]}}]}"#,
            ["row 11", "mismatched"],
        ),
        (
            "sspl_no_lvl",
            r#"{"rows":[{"_row":12,"values":{"StatSet":0}}]}"#,
            ["row 12", "missing GemLevel"],
        ),
    ] {
        reject(
            &[
                (
                    "facts/tables/GrantedEffects.json",
                    r#"{"rows":[{"_row":0,"values":{"Id":"TestSkill","IsSupport":false,"Unknown6":0,"StatSet":0}}]}"#,
                ),
                (
                    "facts/tables/GrantedEffectStatSets.json",
                    r#"{"rows":[{"_row":0,"values":{"Id":"TestSet"}}]}"#,
                ),
                ("facts/tables/GrantedEffectStatSetsPerLevel.json", row),
            ],
            tag,
            &expected,
        );
    }

    reject(
        &[
            (
                "facts/tables/GrantedEffects.json",
                r#"{"rows":[{"_row":0,"values":{"Id":"TestSkill","IsSupport":false,"Unknown6":0,"StatSet":19}}]}"#,
            ),
            (
                "facts/tables/GrantedEffectStatSets.json",
                r#"{"rows":[{"_row":19,"values":{"Id":"TestSet","ConstantStats":[888],"ConstantStatsValues":[10]}}]}"#,
            ),
        ],
        "const_fk",
        &["row 19", "888"],
    );

    reject(
        &[(
            "facts/tables/GrantedEffects.json",
            r#"{"rows":[{"_row":23,"values":{"Id":"BrokenSkill","IsSupport":false,"Unknown6":0,"StatSet":777}}]}"#,
        )],
        "statset_fk",
        &["row 23", "777"],
    );
}

#[test]
fn rejects_orphan_flask_properties() {
    reject(
        &[(
            "facts/tables/Flasks.json",
            r#"{"rows":[{"_row":9,"values":{"BaseItemType":42,"RecoveryTime":30,"LifePerUse":100,"ManaPerUse":0}}]}"#,
        )],
        "flask_fk",
        &["unknown base in Flasks row 9"],
    );
}

#[test]
fn rejects_partial_buff_templates() {
    reject(
        &[
            (
                "facts/tables/BuffDefinitions.json",
                r#"{"rows":[{"_row":3,"values":{"GrantedStats":[0],"GrantedFlags":[]}}]}"#,
            ),
            (
                "facts/tables/BuffTemplates.json",
                r#"{"rows":[{"_row":4,"values":{"Id":"ArchonElemental","BuffDefinition":3,"Buff_StatValues":[],"Unknown0":10}}]}"#,
            ),
        ],
        "buff_len",
        &["ArchonElemental", "invalid buff values"],
    );
}
