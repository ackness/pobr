//! Target primary `base_multiplier` projection paired with evergreen retained
//! gameplay interpretation overrides (`overlay/skill_overrides.json`, schema
//! `skill_overrides/v1`, no `compat_seed` or `branch_codec` dependency).

mod policy;
mod source;

use std::collections::BTreeMap;
use std::path::Path;

use pobr_data::catalog::skill_overrides::{
    OVERRIDE_STAT_BASE_MULTIPLIER, SkillOverrideEntry, SkillOverridesDef,
};
use serde_json::{Value, json};

use super::stat_set_codec::read_json;
use crate::facts::reader::{Tables, VerifiedFacts};
use crate::raw_source::sha256_hex;
use crate::schema_id;

pub(super) const TABLES: [&str; 5] = [
    "Stats",
    "GrantedEffects",
    "GrantedEffectStatSets",
    "GrantedEffectStatSetsPerLevel",
    "GrantedEffectsPerLevel",
];

#[expect(dead_code, reason = "domain receipt retained from adapter converter")]
pub(super) struct Converted {
    pub overlay: BTreeMap<String, Vec<u8>>,
    pub policy_bytes: Vec<u8>,
    pub receipt: Value,
}

pub(super) fn validate_policy_doc(doc: Value) -> Result<(), String> {
    let policy: policy::Policy =
        serde_json::from_value(doc).map_err(|e| format!("skill-overrides policy: {e}"))?;
    policy.validate()
}

pub(super) fn convert(input: &VerifiedFacts, policy_path: &Path) -> Result<Converted, String> {
    let pinned_policy = read_json(policy_path, "skill-overrides policy")?;
    let policy: policy::Policy = serde_json::from_value(pinned_policy.document)
        .map_err(|e| format!("skill-overrides policy: {e}"))?;
    policy.validate()?;

    let tables = Tables::selected(input, &TABLES)?;
    let facts = source::read(input, &tables)?;
    let overrides = build_overrides(&facts, &policy)?;

    let policy_sha256 = sha256_hex(&pinned_policy.bytes);
    let document = json!({
        "_meta": {
            "schema": schema_id::SKILL_OVERRIDES,
            "generator": "pobr-pack ordinary-facts skill-overrides",
            "game_patch": input.manifest["source_identity"]["game_patch"],
            "source_identity": input.manifest["source_identity"],
            "facts_manifest_sha256": sha256_hex(&input.manifest_bytes),
            "policy_sha256": policy_sha256,
            "formula": "1.0 + raw as f64 / 10000.0",
            "numeric_source": "GrantedEffects primary StatSet -> GrantedEffectStatSetsPerLevel.BaseMultiplier at each actual positive GemLevel",
        },
        "overrides": overrides,
    });
    // Recheck the emitted shape against the consumer DTO.
    let _: SkillOverridesDef = serde_json::from_value(document.clone())
        .map_err(|e| format!("converted skill-overrides: {e}"))?;

    let target_numeric = overrides
        .iter()
        .filter(|e| e.stat == OVERRIDE_STAT_BASE_MULTIPLIER)
        .count();
    let receipt = json!({
        "entries": overrides.len(),
        "target_numeric_entries": target_numeric,
        "retained_interpretation_entries": policy.retained_entries.len(),
        "policy": {"bytes": pinned_policy.bytes.len(), "sha256": policy_sha256},
        "statement": policy.statement,
    });
    Ok(Converted {
        overlay: BTreeMap::from([(
            "skill_overrides.json".into(),
            super::pretty_bytes(&document)?,
        )]),
        policy_bytes: pinned_policy.bytes,
        receipt,
    })
}

fn build_overrides(
    facts: &source::Facts,
    policy: &policy::Policy,
) -> Result<Vec<SkillOverrideEntry>, String> {
    let mut overrides = Vec::new();

    for (skill_id, &effect_row) in &facts.effects {
        let Some(&primary_set_row) = facts.effect_primary_set.get(&effect_row) else {
            continue;
        };
        let Some(set_rows) = facts.set_levels.get(&primary_set_row) else {
            continue;
        };
        let positive_rows: Vec<(u32, i32)> = set_rows
            .iter()
            .filter_map(|(&lvl, &raw)| u32::try_from(lvl).ok().filter(|&l| l > 0).map(|l| (l, raw)))
            .collect();
        let non_zero: Vec<(u32, i32)> = positive_rows
            .iter()
            .copied()
            .filter(|&(_, raw)| raw != 0)
            .collect();
        if non_zero.is_empty() {
            continue;
        }

        let effect_pos_levels: Vec<u32> = facts
            .effect_levels
            .get(&effect_row)
            .into_iter()
            .flat_map(|m| m.keys().copied())
            .filter_map(|lvl| u32::try_from(lvl).ok().filter(|&l| l > 0))
            .collect();
        let first_raw = positive_rows[0].1;
        let uniform_non_zero = first_raw != 0
            && positive_rows.iter().all(|&(_, raw)| raw == first_raw)
            && !effect_pos_levels.is_empty()
            && effect_pos_levels
                .iter()
                .all(|&lvl| set_rows.contains_key(&(lvl as i32)));

        let entry = if uniform_non_zero {
            SkillOverrideEntry {
                skill: skill_id.clone(),
                stat: OVERRIDE_STAT_BASE_MULTIPLIER.into(),
                stat_set: None,
                value: Some(multiplier(first_raw)),
                per_level: None,
                stat_id: None,
            }
        } else {
            SkillOverrideEntry {
                skill: skill_id.clone(),
                stat: OVERRIDE_STAT_BASE_MULTIPLIER.into(),
                stat_set: None,
                value: None,
                per_level: Some(
                    non_zero
                        .into_iter()
                        .map(|(lvl, raw)| (lvl, multiplier(raw)))
                        .collect(),
                ),
                stat_id: None,
            }
        };
        overrides.push(entry);
    }

    for retained in &policy.retained_entries {
        let present = facts.effects.contains_key(&retained.skill);
        if retained.virtual_skill {
            if present {
                return Err(format!(
                    "skill-overrides policy virtual_skill {:?} now exists in GrantedEffects",
                    retained.skill
                ));
            }
        } else if !present {
            return Err(format!(
                "skill-overrides policy retained skill {:?} absent from GrantedEffects",
                retained.skill
            ));
        }
        if let Some(stat_id) = &retained.stat_id
            && !facts.stats.contains_key(stat_id)
        {
            return Err(format!(
                "skill-overrides policy implicit_stat {:?} on {:?} absent from Stats",
                stat_id, retained.skill
            ));
        }
        overrides.push(retained.to_override_entry());
    }

    overrides.sort_by(|a, b| {
        (&a.skill, &a.stat, a.stat_set, &a.stat_id)
            .cmp(&(&b.skill, &b.stat, b.stat_set, &b.stat_id))
    });
    Ok(overrides)
}

fn multiplier(raw: i32) -> f64 {
    1.0 + f64::from(raw) / 10000.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn repo_policy_validates_without_compat_seed() {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../rules/policies/skill-overrides.json");
        let input = read_json(&path, "skill-overrides policy").unwrap();
        let policy: policy::Policy = serde_json::from_value(input.document).unwrap();
        policy.validate().unwrap();
        assert_eq!(policy.retained_entries.len(), 17);
        assert!(
            policy
                .retained_entries
                .iter()
                .all(|e| e.stat != OVERRIDE_STAT_BASE_MULTIPLIER)
        );
    }

    #[test]
    fn projects_base_multipliers_with_compression_and_validates_retained_entries() {
        let facts = source::Facts {
            stats: BTreeMap::from([("skill_can_fire_arrows".into(), 0)]),
            effects: BTreeMap::from([
                ("ConstantSkill".into(), 0),
                ("RisenArbalestSnipe".into(), 1),
                ("ZeroSkill".into(), 2),
                ("FlickerStrikePlayer".into(), 3),
            ]),
            effect_primary_set: BTreeMap::from([(0, 10), (1, 11), (2, 12)]),
            set_levels: BTreeMap::from([
                (10, BTreeMap::from([(1, 5000), (2, 5000)])),
                (11, BTreeMap::from([(1, 16500)])),
                (12, BTreeMap::from([(1, 0), (2, 0)])),
            ]),
            effect_levels: BTreeMap::from([
                (0, BTreeMap::from([(1, 0), (2, 1)])),
                (1, BTreeMap::from([(1, 2), (2, 3)])),
                (2, BTreeMap::from([(1, 4), (2, 5)])),
            ]),
        };
        let policy = policy::Policy {
            schema: policy::POLICY_SCHEMA.into(),
            statement: "test".into(),
            retained_entries: vec![
                policy::RetainedEntry {
                    skill: "EnemyExplode".into(),
                    stat: "explode_corpse".into(),
                    stat_set: 1,
                    value: Some(1.0),
                    stat_id: None,
                    virtual_skill: true,
                },
                policy::RetainedEntry {
                    skill: "FlickerStrikePlayer".into(),
                    stat: "skill_attack_speed_more".into(),
                    stat_set: 1,
                    value: Some(285.0),
                    stat_id: None,
                    virtual_skill: false,
                },
                policy::RetainedEntry {
                    skill: "RisenArbalestSnipe".into(),
                    stat: "implicit_stat".into(),
                    stat_set: 1,
                    value: None,
                    stat_id: Some("skill_can_fire_arrows".into()),
                    virtual_skill: false,
                },
            ],
        };
        policy.validate().unwrap();

        let entries = build_overrides(&facts, &policy).unwrap();
        assert_eq!(entries.len(), 5);
        assert_eq!(entries[0].skill, "ConstantSkill");
        assert_eq!(entries[0].value, Some(1.5));
        assert_eq!(entries[0].per_level, None);

        let snipe_bm = entries
            .iter()
            .find(|e| e.skill == "RisenArbalestSnipe" && e.stat == "base_multiplier")
            .unwrap();
        assert_eq!(snipe_bm.value, None);
        assert_eq!(snipe_bm.per_level, Some(vec![(1, 2.65)]));
        assert!(entries.iter().all(|e| e.skill != "ZeroSkill"));

        let mut bad = policy::Policy {
            schema: policy::POLICY_SCHEMA.into(),
            statement: "test".into(),
            retained_entries: vec![policy::RetainedEntry {
                skill: "MissingSkill".into(),
                stat: "explode_corpse".into(),
                stat_set: 1,
                value: Some(1.0),
                stat_id: None,
                virtual_skill: false,
            }],
        };
        assert!(
            build_overrides(&facts, &bad)
                .unwrap_err()
                .contains("absent from GrantedEffects")
        );

        bad.retained_entries[0] = policy::RetainedEntry {
            skill: "ConstantSkill".into(),
            stat: "explode_corpse".into(),
            stat_set: 1,
            value: Some(1.0),
            stat_id: None,
            virtual_skill: true,
        };
        assert!(
            build_overrides(&facts, &bad)
                .unwrap_err()
                .contains("now exists in GrantedEffects")
        );
    }
}
