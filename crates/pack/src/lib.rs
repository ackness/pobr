//! E1 zero-seed offline compiler: compiles locked `facts/<patch>-<n>` ZIP directly
//! into a compact, deterministic `GamePack` with zero `compat_seed` or PoB2 files.

mod domains;
mod locale;
mod ui_catalog;
mod zip_read;

pub use locale::compile_locale_pack;
pub use ui_catalog::UiCatalog;

use domains::parse_member;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use pobr_core::pack::{
    CsdBranch, CsdRecord, GamePack, ModRecord, ModStatRange, PACK_SCHEMA_VERSION, PackMeta,
    SkillStatSetRecord, StatRecord,
};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use zip_read::SafeZip;

/// Compiles a verified `repoe-facts-*.zip` directly into a `GamePack`.
/// If `expected_sha256` is provided, rejects mismatched archive bytes before parsing.
pub(crate) fn read_verified_zip(
    facts_zip_path: &Path,
    expected_sha256: Option<&str>,
) -> Result<(SafeZip, RootManifest, String), String> {
    let raw_zip = fs::read(facts_zip_path).map_err(|e| format!("failed to read facts zip: {e}"))?;
    let actual_sha = hex_sha256(&raw_zip);
    if let Some(want) = expected_sha256 {
        (actual_sha == want)
            .ok_or_else(|| format!("facts sha256 mismatch: expected {want}, got {actual_sha}"))?;
    }
    let zip = SafeZip::from_bytes(raw_zip)?;
    let root_manifest: RootManifest = parse_json(&zip, "manifest.json")?;
    (!root_manifest.target.game_patch.is_empty())
        .ok_or("facts manifest target.game_patch must be non-empty")?;
    (root_manifest.target.realm == "international").ok_or_else(|| {
        format!(
            "facts manifest target.realm must be 'international', got '{}'",
            root_manifest.target.realm
        )
    })?;
    Ok((zip, root_manifest, actual_sha))
}

// CSD names the transformed stat with a 1-based index. Several operations can
// address one value, and different values in the same line can have different units.
fn csd_branch(b: &CsdRawBranch, count: usize) -> Option<CsdBranch> {
    let mut units = Vec::new();
    for pair in b.quantifier_tokens_raw.windows(2) {
        let Ok(i) = pair[1].parse::<usize>() else {
            continue;
        };
        let op = pair[0].trim_suffix("_if_required");
        let name = op
            .rsplit_once('_')
            .filter(|(_, precision)| precision.ends_with("dp"))
            .map_or(op, |(q, _)| q);
        let (scale, shift) = match name {
            "negate" => (-1., 0.),
            "negate_and_double" => (-0.5, 0.),
            "double" => (0.5, 0.),
            "times_twenty" => (0.05, 0.),
            "divide_by_two" => (2., 0.),
            "divide_by_three" => (3., 0.),
            "divide_by_four" => (4., 0.),
            "divide_by_five" => (5., 0.),
            "divide_by_ten" | "deciseconds_to_seconds" => (10., 0.),
            "divide_by_fifteen" => (15., 0.),
            "divide_by_fifty" => (50., 0.),
            "per_minute_to_per_second" => (60., 0.),
            "divide_by_one_hundred" => (100., 0.),
            "divide_by_one_hundred_and_negate" => (-100., 0.),
            "milliseconds_to_seconds" => (1000., 0.),
            "add_one" => (1., -1.),
            "subtract_one" => (1., 1.),
            "plus_two_hundred" => (1., -200.),
            "canonical_stat"
            | "affliction_reward_type"
            | "display_indexable_support"
            | "specific_skill"
            | "mod_value_to_item_class"
            | "tree_expansion_jewel_passive" => continue,
            q if ["_name", "_index", "_hash", "_affinity"]
                .iter()
                .any(|suffix| q.ends_with(suffix)) =>
            {
                continue;
            }
            _ => return None,
        };
        units.resize(count, [1., 0.]);
        let [factor, offset] = units.get_mut(i.checked_sub(1)?)?;
        *offset += *factor * shift;
        *factor *= scale;
    }
    Some(CsdBranch {
        conditions: b.condition_tokens_raw.clone(),
        template: b.template_raw.clone(),
        units,
    })
}

pub(crate) fn collect_csd_records(csd_doc: &CsdDoc, target_lang: Option<&str>) -> Vec<CsdRecord> {
    let mut csd = Vec::new();
    for file_obj in csd_doc.files.values() {
        for rec in &file_obj.records {
            if rec.kind != "description" || rec.ids.is_empty() {
                continue;
            }
            for group in &rec.groups {
                if group.lang.as_deref() != target_lang {
                    continue;
                }
                csd.push(CsdRecord {
                    ids: rec.ids.clone(),
                    lang: group.lang.clone(),
                    branches: group
                        .branches
                        .iter()
                        .filter_map(|b| csd_branch(b, rec.ids.len()))
                        .collect(),
                });
            }
        }
    }
    csd
}

pub(crate) fn verify_member(
    zip: &SafeZip,
    manifest: &RootManifest,
    path: &str,
) -> Result<Vec<u8>, String> {
    let meta = manifest
        .files
        .get(path)
        .ok_or_else(|| format!("facts manifest missing entry: {path}"))?;
    let data = zip.read_entry(path)?;
    (data.len() as u64 == meta.bytes).ok_or_else(|| format!("size mismatch for {path}"))?;
    (hex_sha256(&data) == meta.sha256).ok_or_else(|| format!("sha256 mismatch for {path}"))?;
    Ok(data)
}

/// Compiles a verified `repoe-facts-*.zip` into a `GamePack`, requested `LocalePack`s,
/// and an optional decoupled `UiCatalog` in a single pass.
pub fn compile_facts_bundle(
    facts_zip_path: &Path,
    expected_sha256: Option<&str>,
    langs: &[String],
    with_ui_catalog: bool,
) -> Result<(GamePack, Vec<pobr_core::LocalePack>, Option<UiCatalog>), String> {
    let (zip, root_manifest, actual_sha) = &read_verified_zip(facts_zip_path, expected_sha256)?;
    let game_patch = root_manifest.target.game_patch.clone();
    let realm = root_manifest.target.realm.clone();

    // Verify inner member digests against the root manifest for every file we consume.
    let consumed = [
        "facts/tables/Stats.json",
        "facts/tables/Mods.json",
        "facts/tables/GrantedEffects.json",
        "facts/tables/GrantedEffectStatSets.json",
        "stat-descriptions/item-descriptions/descriptions.json",
        "facts/passives.json",
        "facts/tables/PassiveSkills.json",
        "display-tables/default/tables.json",
        "facts/tables/BaseItemTypes.json",
        "facts/tables/WeaponTypes.json",
        "facts/tables/ArmourTypes.json",
        "facts/tables/ShieldTypes.json",
        "facts/tables/GrantedEffectsPerLevel.json",
        "facts/tables/GrantedEffectStatSetsPerLevel.json",
        "facts/tables/DefaultMonsterStats.json",
        "facts/tables/ActiveSkills.json",
        "facts/tables/ActiveSkillType.json",
        "stat-descriptions/supplement/tables.json",
        "facts/tables/GrantedEffectQualityStats.json",
        "facts/tables/MonsterVarieties.json",
        "facts/tables/MonsterTypes.json",
        "facts/tables/MonsterResistances.json",
        "facts/tables/MinionGemLevelScaling.json",
        "facts/tables/ComponentCharges.json",
        "facts/tables/Flasks.json",
        "facts/tables/ItemClasses.json",
        "facts/tables/SoulCoreTypes.json",
        "facts/tables/SoulCores.json",
        "facts/tables/SoulCoreStats.json",
        "facts/tables/SoulCoreStatCategories.json",
        "facts/tables/MinionType.json",
        "facts/tables/CostTypes.json",
        "facts/tables/BuffDefinitions.json",
        "facts/tables/BuffTemplates.json",
        "facts/tables/Characters.json",
    ];
    let mut member_bytes = BTreeMap::new();
    for path in consumed {
        member_bytes.insert(path, verify_member(zip, root_manifest, path)?);
    }
    for path in [
        "facts/tables/AttributeRequirements.json",
        "facts/tables/SkillGems.json",
    ] {
        if root_manifest.files.contains_key(path) {
            member_bytes.insert(path, verify_member(zip, root_manifest, path)?);
        }
    }
    if with_ui_catalog {
        let path = "facts/tables/GrantedEffectLabels.json";
        member_bytes.insert(path, verify_member(zip, root_manifest, path)?);
    }
    if let Some(tree_path) = root_manifest.files.keys().find(|p| {
        p.starts_with("passive-tree/tree-reference/official-tree-") && p.ends_with(".json")
    }) {
        member_bytes.insert(
            "passive-tree/tree-reference/official-tree.json",
            verify_member(zip, root_manifest, tree_path)?,
        );
    }

    let stats_table: TableDoc<StatRow> = parse_member(&member_bytes, consumed[0])?;
    let base_inputs = domains::base_inputs(&member_bytes, &stats_table)?;
    let mut stat_by_row: BTreeMap<usize, (String, bool)> = BTreeMap::new();
    let mut stats = Vec::with_capacity(stats_table.rows.len());
    for row in stats_table.rows {
        let is_local = row.values.is_local.unwrap_or(false);
        stat_by_row.insert(row.row, (row.values.id.clone(), is_local));
        stats.push(StatRecord {
            id: row.values.id,
            is_local,
            // Boolean stats have no magnitude even when the row permits scaling.
            unscalable: !row.values.scalable || row.values.semantic == 4,
        });
    }

    let supplement: SupplementTablesDoc = parse_member(&member_bytes, consumed[17])?;
    let mut affinities = pobr_core::pack::Affinities::default();
    let mut tag_masks = BTreeMap::new();
    {
        let tags: TableDoc<TypeIdRow> =
            verified_json(zip, root_manifest, "facts/tables/Tags.json")?;
        let tags = tags.index(|t| t.id);
        for row in supplement.affinity_types.rows {
            let tag = row.values.tag;
            let name = tags.get(&tag).ok_or("unknown affinity tag")?;
            let mask = 1u32
                .checked_shl(row.row.try_into().map_err(|_| "invalid affinity type")?)
                .ok_or("too many affinities")?;
            if tag_masks.insert(tag, mask).is_some()
                || affinities.tags.insert(name.clone(), mask).is_some()
            {
                return Err("duplicate affinity tag".into());
            }
        }
    }

    let mods_table: TableDoc<ModRow> = parse_member(&member_bytes, consumed[1])?;
    let mut mod_ids_by_row: BTreeMap<usize, String> = BTreeMap::new();
    let mut mods = Vec::new();
    for row in mods_table.rows {
        let v = row.values;
        if let Some(id_str) = &v.id {
            mod_ids_by_row.insert(row.row, id_str.clone());
        }
        // Player versions of stolen modifiers have their own rolls. Skip scripted and aura effects.
        let player_mod = v.domain == 3
            && v.id
                .as_deref()
                .is_some_and(|id| id.starts_with("PlayerMonster"))
            && v.monster_metadata.is_empty()
            && v.monster_on_death.is_empty()
            && v.buff_template.is_none()
            && v.buff_template2.is_empty()
            && v.granted_effects_per_level.is_empty();
        let is_item_affix = v.domain == 1 && matches!(v.generation_type, 1 | 2);
        let is_base_implicit = base_inputs.implicits.contains(&row.row);
        let rolls = [
            (v.stat1, v.stat1_min, v.stat1_max),
            (v.stat2, v.stat2_min, v.stat2_max),
            (v.stat3, v.stat3_min, v.stat3_max),
            (v.stat4, v.stat4_min, v.stat4_max),
            (v.stat5, v.stat5_min, v.stat5_max),
            (v.stat6, v.stat6_min, v.stat6_max),
            (v.stat7, v.stat7_min, v.stat7_max),
            (v.stat8, v.stat8_min, v.stat8_max),
        ];
        if v.domain == 1 || is_base_implicit {
            let mask = v
                .implicit_tags
                .iter()
                .filter_map(|t| tag_masks.get(t))
                .fold(0, |a, b| a | b);
            for (stat, ..) in &rolls {
                if let Some((id, _)) = stat.and_then(|key| stat_by_row.get(&key)) {
                    let groups = affinities.modifiers.entry(id.clone()).or_default();
                    for (i, group) in groups.iter_mut().enumerate() {
                        if is_base_implicit || i == usize::from(v.generation_type == 3) {
                            let bounds = group.get_or_insert([mask; 2]);
                            bounds[0] &= mask;
                            bounds[1] |= mask;
                        }
                    }
                }
            }
        }
        if !is_item_affix
            && !is_base_implicit
            && !player_mod
            && v.id.as_deref() != Some("UniquePackleader1")
        {
            continue;
        }
        let id = v.id.ok_or("Mod row missing Id")?;
        let mut mod_stats = Vec::new();
        for (stat_fk, min_opt, max_opt) in rolls {
            let Some(fk) = stat_fk else {
                continue;
            };
            let (stat_id, is_local) = stat_by_row
                .get(&fk)
                .ok_or_else(|| format!("Mod {id} references unknown Stat row {fk}"))?;
            let min = min_opt.unwrap_or(0);
            let max = max_opt.unwrap_or(min);
            mod_stats.push(ModStatRange {
                stat_id: stat_id.clone(),
                min,
                max,
                is_local: *is_local,
            });
        }
        let record = ModRecord {
            id,
            domain: v.domain,
            generation_type: v.generation_type,
            level: v.level,
            stats: mod_stats,
        };
        if !player_mod || record.is_stolen_modifier() {
            mods.push(record);
        }
    }

    // Compile skill/support stat sets preserving authored vs ignored stat provenance.
    let ge_table: TableDoc<GrantedEffectRow> = parse_member(&member_bytes, consumed[2])?;
    let gss_table: TableDoc<StatSetRow> = parse_member(&member_bytes, consumed[3])?;
    let gss_by_row: BTreeMap<usize, StatSetRow> = gss_table.index(|v| v);

    let types = |path| -> Result<BTreeMap<usize, String>, String> {
        let doc: TableDoc<TypeIdRow> = parse_member(&member_bytes, path)?;
        Ok(doc.index(|v| v.id))
    };
    let active_skill_type_by_row = types("facts/tables/ActiveSkillType.json")?;
    let minion_types = types("facts/tables/MinionType.json")?;
    let active_skills_table: TableDoc<ActiveSkillRow> =
        parse_member(&member_bytes, "facts/tables/ActiveSkills.json")?;
    let active_skills = active_skills_table.index(|r| r);

    type QualityEntry = (Vec<i32>, Vec<(String, i32)>);
    let quality_table: TableDoc<QualityStatsRow> =
        parse_member(&member_bytes, "facts/tables/GrantedEffectQualityStats.json")?;
    let mut quality_by_ge: BTreeMap<usize, Vec<QualityEntry>> = BTreeMap::new();
    for r in quality_table.rows {
        let v = r.values;
        let Some(ge_row) = v.granted_effect else {
            continue;
        };
        (v.stats.len() == v.stats_values_permille.len()).ok_or_else(|| {
            format!(
                "GrantedEffectQualityStats.json row {} has mismatched Stats ({}) vs StatsValuesPermille ({})",
                r.row,
                v.stats.len(),
                v.stats_values_permille.len()
            )
        })?;
        let mut pairs = Vec::with_capacity(v.stats.len());
        for (&stat_fk, &permille) in v.stats.iter().zip(&v.stats_values_permille) {
            let (sid, _) = stat_by_row.get(&stat_fk).ok_or_else(|| {
                format!(
                    "GrantedEffectQualityStats.json row {} references unknown Stat row {stat_fk}",
                    r.row
                )
            })?;
            pairs.push((sid.clone(), permille));
        }
        if !pairs.is_empty() {
            quality_by_ge
                .entry(ge_row)
                .or_default()
                .push((v.apply_to_stat_sets, pairs));
        }
    }

    let resolve_type_list = |rows: &[usize], ge_id: &str| -> Result<Vec<String>, String> {
        let mut out = Vec::with_capacity(rows.len());
        for &tr in rows {
            let tid = active_skill_type_by_row.get(&tr).ok_or_else(|| {
                format!(
                    "GrantedEffects `{ge_id}` references out-of-bounds ActiveSkillType row {tr}"
                )
            })?;
            out.push(tid.clone());
        }
        Ok(out)
    };

    let mut effects = BTreeMap::new();
    let mut skill_sets = Vec::new();
    let mut pack_types = BTreeMap::new();
    for row in ge_table.rows {
        let ge = row.values;
        if ge.additional_stat_sets.len() > u8::MAX as usize {
            return Err(format!("too many additional stat sets on {}", ge.id));
        }
        for (set_index, set_row) in ge.sets() {
            let Some(set_row) = set_row else { continue };
            let is_primary = set_index == 0;
            let ss = gss_by_row.get(&set_row).ok_or_else(|| {
                format!(
                    "GrantedEffects.json row {} (`{}`) references unknown GrantedEffectStatSet row {set_row}",
                    row.row, ge.id
                )
            })?;
            (ss.constant_stats.len() == ss.constant_stats_values.len()).ok_or_else(|| {
                format!(
                    "mismatched ConstantStats/Values length in stat set `{}` ({} vs {})",
                    ss.id,
                    ss.constant_stats.len(),
                    ss.constant_stats_values.len()
                )
            })?;
            let resolve_stat_fk = |fk: usize, field: &str| -> Result<String, String> {
                stat_by_row.get(&fk).map(|(s, _)| s.clone()).ok_or_else(|| {
                    format!(
                        "GrantedEffectStatSets row {set_row} (`{}`) {field} references unknown Stat row {fk}",
                        ss.id
                    )
                })
            };
            let mut constant_stats = Vec::with_capacity(ss.constant_stats.len());
            for (&stat_fk, &val) in ss.constant_stats.iter().zip(&ss.constant_stats_values) {
                constant_stats.push((resolve_stat_fk(stat_fk, "ConstantStats")?, val));
            }
            let implicit_stats = ss
                .implicit_stats
                .iter()
                .map(|&fk| resolve_stat_fk(fk, "ImplicitStats"))
                .collect::<Result<Vec<_>, _>>()?;
            let ignored_stats = ss
                .ignored_stats
                .iter()
                .map(|&fk| resolve_stat_fk(fk, "IgnoredStats"))
                .collect::<Result<Vec<_>, _>>()?;
            let (skill_types, minion_skill_types) =
                if is_primary && let Some(as_row) = ge.active_skill {
                    let active = active_skills.get(&as_row).ok_or_else(|| {
                        format!(
                            "GrantedEffects `{}` references out-of-bounds ActiveSkill row {as_row}",
                            ge.id
                        )
                    })?;
                    let mut tags = resolve_type_list(&active.active_skill_types, &ge.id)?;
                    tags.sort();
                    tags.dedup();
                    let mut mtags = resolve_type_list(&active.minion_active_skill_types, &ge.id)?;
                    mtags.sort();
                    mtags.dedup();
                    (tags, mtags)
                } else {
                    (Vec::new(), Vec::new())
                };
            let mut quality_stats = Vec::new();
            if let Some(qlist) = quality_by_ge.get(&row.row) {
                for (apply_sets, pairs) in qlist {
                    if apply_sets.is_empty() || apply_sets.contains(&i32::from(set_index)) {
                        quality_stats.extend(pairs.iter().cloned());
                    }
                }
            }
            if skill_types.iter().any(|id| id == "CreatesPackCompanion")
                && let Some(kind) = ge.minion_type.and_then(|id| minion_types.get(&id))
            {
                pack_types.insert(ge.id.clone(), format!("/{kind}PlayerSummoned"));
            }
            let support_types = |rows: &[usize]| {
                if is_primary && ge.is_support {
                    resolve_type_list(rows, &ge.id)
                } else {
                    Ok(Vec::new())
                }
            };
            skill_sets.push(SkillStatSetRecord {
                socket_level_cap: if is_primary { ge.socket_level_cap } else { 0 },
                effect_id: ge.id.clone(),
                set_id: ss.id.clone(),
                set_index,
                is_support: ge.is_support,
                is_primary,
                use_set_attack_multi: ss.use_set_attack_multi,
                constant_stats,
                implicit_stats,
                ignored_stats,
                skill_types,
                minion_skill_types,
                quality_stats,
                allowed_skill_types: support_types(&ge.allowed_active_skill_types)?,
                excluded_skill_types: support_types(&ge.excluded_active_skill_types)?,
                added_skill_types: support_types(&ge.added_active_skill_types)?,
                added_minion_skill_types: support_types(&ge.added_minion_active_skill_types)?,
                ignore_minion_types: is_primary && ge.ignore_minion_types,
                ..Default::default()
            });
        }
        effects.insert(row.row, ge);
    }

    // Compile item CSD description records across en / zh-CN / zh-TW groups, preserving negate.
    let csd_doc: CsdDoc = parse_member(&member_bytes, consumed[4])?;
    // GamePack keeps ONLY canonical English CSD (lang = None);
    // all translated CSD templates live exclusively in decoupled LocalePacks.
    let mut csd = collect_csd_records(&csd_doc, None);

    let bases: TableDoc<BaseNameRow> =
        parse_member(&member_bytes, "facts/tables/BaseItemTypes.json")?;
    let bases = bases.index(|v| v);
    let gems: TableDoc<SkillGemLinkRow> =
        if with_ui_catalog || member_bytes.contains_key("facts/tables/SkillGems.json") {
            parse_member(&member_bytes, "facts/tables/SkillGems.json")?
        } else {
            TableDoc { rows: vec![] }
        };
    let (gem_effects, mut grants) =
        compile_gem_effects(zip, root_manifest, &gems, &bases, &active_skills, &effects)?;
    let gem_bases: BTreeMap<_, _> = gems
        .rows
        .iter()
        .filter_map(|row| {
            let base = bases.get(&row.values.base_item_type?)?;
            Some((row.row, &base.id))
        })
        .collect();
    let mut specific_gems = BTreeMap::new();
    for row in &supplement.skill_gems_for_unique_stat.rows {
        let v = &row.values;
        let [key] = v.skill_gems.as_slice() else {
            return Err("ambiguous specific gem".into());
        };
        let &base = gem_bases.get(key).ok_or("unknown specific gem base")?;
        if v.index == 0
            || !gem_effects.contains_key(base)
            || specific_gems.insert(v.index, base.clone()).is_some()
        {
            return Err(format!("invalid specific gem index {}", v.index));
        }
    }
    affinities
        .modifiers
        .retain(|_, groups| groups.iter().flatten().any(|b| b[1] != 0));
    let legacies = compile_grants(
        supplement.unique_mages_legacy,
        supplement.affinities,
        &stat_by_row,
        &mut affinities,
        &mut csd,
    )?;
    let compiled_domains =
        domains::compile_domains(&member_bytes, &mod_ids_by_row, &effects, &stat_by_row)?;

    for set in skill_sets.iter_mut().filter(|s| s.is_primary) {
        if let Some(grant) = grants.get_mut(&set.effect_id) {
            set.additional_granted_effects = std::mem::take(&mut grant.additional);
            set.gem_tags = grant.tags.take().unwrap_or_default();
            if set.is_support {
                set.support_colour = grant.colour;
            }
        }
        if let Some(suffix) = pack_types.get(&set.effect_id) {
            // The grant has a MinionType, not a variety FK. Accept only a unique exact native ID.
            let mut candidates = compiled_domains
                .monster_varieties
                .iter()
                .filter(|v| v.id.ends_with(suffix));
            if let (Some(v), None) = (candidates.next(), candidates.next()) {
                set.pack_member = Some(v.id.clone());
            }
        }
    }

    let active_by_effect: BTreeMap<_, _> = effects
        .values()
        .filter_map(|ge| Some((ge.id.as_str(), active_skills.get(&ge.active_skill?)?)))
        .collect();
    let mut passive_skills = BTreeMap::new();
    for row in compiled_domains.passive_rows.values() {
        let Some(gem) = row.granted_skill else {
            continue;
        };
        let node = row.graph_id.ok_or("missing passive grant node")?;
        let grant = gem_bases
            .get(&gem)
            .and_then(|id| gem_effects.get(*id))
            .ok_or_else(|| format!("unknown granted gem {gem} on passive {node}"))?;
        let alias = active_by_effect
            .get(grant.as_str())
            .and_then(|a| gem_effects.get(&a.id))
            .filter(|&id| id != grant);
        if passive_skills
            .insert(node, (grant.clone(), alias.cloned()))
            .is_some()
        {
            return Err(format!("duplicate grant for passive {node}"));
        }
    }

    let mut pack = GamePack {
        meta: PackMeta {
            schema_version: PACK_SCHEMA_VERSION,
            game_patch,
            realm,
            facts_sha256: actual_sha.to_string(),
        },
        stats,
        mods,
        csd,
        skill_sets,
        passives: compiled_domains.passives,
        class_overrides: compiled_domains.class_overrides,
        base_items: compiled_domains.base_items,
        socket_grants: base_inputs.augments,
        buff_templates: domains::player_buffs(&member_bytes, &stat_by_row)?,
        skill_levels: compiled_domains.skill_levels,
        monster_levels: compiled_domains.monster_levels,
        monster_varieties: compiled_domains.monster_varieties,
        minion_level_scaling: compiled_domains.minion_level_scaling,
        legacies,
        affinities,
        jewel_slots: Vec::new(),
        jewel_radii: BTreeMap::new(),
        constants: compile_constants(zip, root_manifest)?,
        gem_effects,
        specific_gems,
        passive_skills,
    };
    compile_jewels(
        &mut pack,
        zip,
        root_manifest,
        &compiled_domains.passive_rows,
    )?;
    pack.sort_for_lookup();
    for set in pack.skill_sets.iter().filter(|s| s.socket_level_cap != 0) {
        let granted = set
            .skill_types
            .iter()
            .any(|id| id == "SkillGrantedBySupport");
        let levels = pack.skill_level_slice(&set.effect_id, 0);
        if !(set.is_support || granted)
            || levels.last().map(|l| l.level) != Some(set.socket_level_cap)
        {
            return Err(format!("invalid socket level limit for {}", set.effect_id));
        }
    }
    let catalog = with_ui_catalog
        .then(|| {
            ui_catalog::compile(
                &pack,
                &member_bytes,
                &active_by_effect,
                &gss_by_row,
                &grants,
                &compiled_domains.passive_rows,
            )
        })
        .transpose()?;
    let locales = langs
        .iter()
        .map(|lang| {
            locale::compile_locale_pack_from_zip(zip, root_manifest, actual_sha, &csd_doc, lang)
        })
        .collect::<Result<_, _>>()?;
    Ok((pack, locales, catalog))
}

/// Compiles a verified `repoe-facts-*.zip` into a `GamePack` and any requested `LocalePack`s
/// in a single pass (reading and parsing `descriptions.json` only once).
pub fn compile_facts_and_locales(
    facts_zip_path: &Path,
    expected_sha256: Option<&str>,
    langs: &[String],
) -> Result<(GamePack, Vec<pobr_core::LocalePack>), String> {
    let (pack, locales, _) = compile_facts_bundle(facts_zip_path, expected_sha256, langs, false)?;
    Ok((pack, locales))
}

pub fn compile_facts_zip(
    facts_zip_path: &Path,
    expected_sha256: Option<&str>,
) -> Result<GamePack, String> {
    let (pack, _) = compile_facts_and_locales(facts_zip_path, expected_sha256, &[])?;
    Ok(pack)
}

fn verified_json<T: for<'de> Deserialize<'de>>(
    zip: &SafeZip,
    manifest: &RootManifest,
    path: &str,
) -> Result<T, String> {
    serde_json::from_slice(&verify_member(zip, manifest, path)?)
        .map_err(|e| format!("parse {path}: {e}"))
}

pub(crate) fn parse_json<T: for<'de> Deserialize<'de>>(
    zip: &SafeZip,
    path: &str,
) -> Result<T, String> {
    let data = zip.read_entry(path)?;
    serde_json::from_slice(&data).map_err(|e| format!("parse {path}: {e}"))
}

fn hex_sha256(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

#[derive(Deserialize)]
pub(crate) struct RootManifest {
    pub(crate) target: RootTarget,
    pub(crate) files: BTreeMap<String, ManifestFile>,
}

#[derive(Deserialize)]
pub(crate) struct RootTarget {
    pub(crate) game_patch: String,
    pub(crate) realm: String,
}

#[derive(Deserialize)]
struct ManifestFile {
    bytes: u64,
    sha256: String,
}

#[derive(Deserialize)]
pub(crate) struct TableDoc<T> {
    pub(crate) rows: Vec<TableRow<T>>,
}

impl<T> TableDoc<T> {
    fn index<V>(self, f: impl Fn(T) -> V) -> BTreeMap<usize, V> {
        self.rows
            .into_iter()
            .map(|r| (r.row, f(r.values)))
            .collect()
    }
}

#[derive(Deserialize)]
pub(crate) struct TableRow<T> {
    #[serde(rename = "_row")]
    pub(crate) row: usize,
    pub(crate) values: T,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct ModRow {
    implicit_tags: Vec<usize>,
    id: Option<String>,
    domain: u16,
    generation_type: u16,
    level: u16,
    monster_metadata: String,
    monster_on_death: String,
    buff_template: Option<usize>,
    buff_template2: Vec<usize>,
    granted_effects_per_level: Vec<usize>,
    stat1: Option<usize>,
    stat1_min: Option<i32>,
    stat1_max: Option<i32>,
    stat2: Option<usize>,
    stat2_min: Option<i32>,
    stat2_max: Option<i32>,
    stat3: Option<usize>,
    stat3_min: Option<i32>,
    stat3_max: Option<i32>,
    stat4: Option<usize>,
    stat4_min: Option<i32>,
    stat4_max: Option<i32>,
    stat5: Option<usize>,
    stat5_min: Option<i32>,
    stat5_max: Option<i32>,
    stat6: Option<usize>,
    stat6_min: Option<i32>,
    stat6_max: Option<i32>,
    stat7: Option<usize>,
    stat7_min: Option<i32>,
    stat7_max: Option<i32>,
    stat8: Option<usize>,
    stat8_min: Option<i32>,
    stat8_max: Option<i32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct StatRow {
    id: String,
    is_local: Option<bool>,
    #[serde(default)]
    semantic: u8,
    #[serde(rename = "IsScalable", default)]
    scalable: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct GrantedEffectRow {
    minion_type: Option<usize>,
    id: String,
    #[serde(default)]
    is_support: bool,
    // Check this unsigned limit against the effect kind and level progression below.
    #[serde(rename = "Unknown6")]
    socket_level_cap: u16,
    #[serde(default)]
    cast_time: u32,
    stat_set: Option<usize>,
    #[serde(default)]
    additional_stat_sets: Vec<usize>,
    active_skill: Option<usize>,
    #[serde(default)]
    allowed_active_skill_types: Vec<usize>,
    #[serde(default)]
    excluded_active_skill_types: Vec<usize>,
    #[serde(default)]
    added_active_skill_types: Vec<usize>,
    #[serde(default)]
    added_minion_active_skill_types: Vec<usize>,
    #[serde(default)]
    ignore_minion_types: bool,
    #[serde(default)]
    cost_types: Vec<usize>,
}

impl GrantedEffectRow {
    fn sets(&self) -> impl Iterator<Item = (u8, Option<usize>)> {
        std::iter::once(self.stat_set)
            .chain(self.additional_stat_sets.iter().copied().map(Some))
            .enumerate()
            .map(|(i, row)| (i as u8, row))
    }
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct QualityStatsRow {
    granted_effect: Option<usize>,
    stats: Vec<usize>,
    stats_values_permille: Vec<i32>,
    apply_to_stat_sets: Vec<i32>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct ActiveSkillRow {
    id: String,
    displayed_name: String,
    active_skill_types: Vec<usize>,
    minion_active_skill_types: Vec<usize>,
}

#[derive(Deserialize)]
struct TypeIdRow {
    #[serde(rename = "Id")]
    id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct StatSetRow {
    id: String,
    label: Option<usize>,
    #[serde(default)]
    use_set_attack_multi: bool,
    #[serde(default)]
    constant_stats: Vec<usize>,
    #[serde(default)]
    constant_stats_values: Vec<f64>,
    #[serde(default)]
    implicit_stats: Vec<usize>,
    #[serde(default)]
    ignored_stats: Vec<usize>,
}

#[derive(Deserialize)]
pub(crate) struct CsdDoc {
    pub(crate) files: BTreeMap<String, CsdFile>,
}

#[derive(Deserialize)]
pub(crate) struct CsdFile {
    pub(crate) records: Vec<CsdRawRecord>,
}

#[derive(Deserialize)]
pub(crate) struct CsdRawRecord {
    pub(crate) kind: String,
    #[serde(default)]
    pub(crate) ids: Vec<String>,
    #[serde(default)]
    pub(crate) groups: Vec<CsdRawGroup>,
}

#[derive(Deserialize)]
pub(crate) struct CsdRawGroup {
    #[serde(default, rename = "declared_language")]
    pub(crate) lang: Option<String>,
    #[serde(default)]
    pub(crate) branches: Vec<CsdRawBranch>,
}

#[derive(Deserialize)]
pub(crate) struct CsdRawBranch {
    #[serde(default)]
    pub(crate) condition_tokens_raw: Vec<String>,
    #[serde(default)]
    pub(crate) quantifier_tokens_raw: Vec<String>,
    #[serde(default)]
    pub(crate) template_raw: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct SupplementTablesDoc {
    unique_mages_legacy: TableDoc<UniqueMagesLegacyRow>,
    affinities: TableDoc<AffinityRow>,
    affinity_types: TableDoc<AffinityType>,
    skill_gems_for_unique_stat: TableDoc<SpecificGem>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct SpecificGem {
    index: u16,
    skill_gems: Vec<usize>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
struct UniqueMagesLegacyRow {
    name: String,
    stats: Vec<usize>,
    stat_values: Vec<i32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct AffinityType {
    tag: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct AffinityRow {
    affinity_type: u32,
    affinity_tier: usize,
    key: u16,
    id: String,
    stat1: Option<usize>,
    stat2: Option<usize>,
    stat3: Option<usize>,
    stat4: Option<usize>,
    stat5: Option<usize>,
    stat6: Option<usize>,
    stat7: Option<usize>,
    value1: i32,
    value2: i32,
    value3: i32,
    value4: i32,
    value5: i32,
    value6: i32,
    value7: i32,
}

type Grants = BTreeMap<String, Vec<(String, i32)>>;

fn compile_grants(
    legacies: TableDoc<UniqueMagesLegacyRow>,
    choices: TableDoc<AffinityRow>,
    stat_by_row: &BTreeMap<usize, (String, bool)>,
    affinities: &mut pobr_core::pack::Affinities,
    csd: &mut Vec<CsdRecord>,
) -> Result<Grants, String> {
    let mut map = Grants::new();
    let mut labels = BTreeMap::new();
    for row in legacies.rows {
        let v = row.values;
        if v.name.trim().is_empty() {
            return Err("UniqueMagesLegacy row has empty name".to_string());
        }
        (v.stats.len() == v.stat_values.len()).ok_or_else(|| {
            format!(
                "UniqueMagesLegacy `{}` stats/values length mismatch",
                v.name
            )
        })?;
        let mut pairs = Vec::with_capacity(v.stats.len());
        for (fk, val) in v.stats.into_iter().zip(v.stat_values) {
            let (stat_id, _) = stat_by_row.get(&fk).ok_or_else(|| {
                format!(
                    "UniqueMagesLegacy `{}` references unknown Stat row {fk}",
                    v.name
                )
            })?;
            pairs.push((stat_id.clone(), val));
        }
        if !pairs.is_empty() && map.insert(format!("Legacy of {}", v.name), pairs).is_some() {
            return Err(format!("duplicate Mage's Legacy {}", v.name));
        }
    }
    for row in choices.rows {
        let v = row.values;
        if v.id.trim().is_empty() {
            return Err("Affinities row has empty id".to_string());
        }
        let slots = [
            (v.stat1, v.value1),
            (v.stat2, v.value2),
            (v.stat3, v.value3),
            (v.stat4, v.value4),
            (v.stat5, v.value5),
            (v.stat6, v.value6),
            (v.stat7, v.value7),
        ];
        let mut pairs = Vec::new();
        for (fk_opt, val) in slots {
            if let Some(fk) = fk_opt {
                let (stat_id, _) = stat_by_row.get(&fk).ok_or_else(|| {
                    format!("Affinities `{}` references unknown Stat row {fk}", v.id)
                })?;
                pairs.push((stat_id.clone(), val));
            }
        }
        let tier = ["lesser", "medium", "greater"]
            .get(v.affinity_tier)
            .ok_or("invalid affinity tier")?;
        let stat = format!("unique_jewel_conquerors_demand_{tier}_affinity_selection");
        let tag = 1u32
            .checked_shl(v.affinity_type)
            .ok_or("invalid affinity type")?;
        let grant = pobr_core::pack::Affinity { tag, stats: pairs };
        if !affinities.tags.values().any(|&v| v == tag)
            || v.key == 0
            || grant.stats.len() != 3 + v.affinity_tier * 2
            || affinities
                .choices
                .entry(stat.clone())
                .or_default()
                .insert(v.key, grant)
                .is_some()
        {
            return Err(format!("invalid affinity {}", v.id));
        }
        let label = labels.entry(stat.clone()).or_insert_with(|| CsdRecord {
            ids: vec![stat],
            ..Default::default()
        });
        label.branches.push(CsdBranch {
            conditions: vec![v.key.to_string()],
            template: format!("Grants {}", v.id),
            ..Default::default()
        });
    }
    csd.extend(labels.into_values());
    Ok(map)
}

#[derive(Deserialize)]
struct PassiveTreeSuppDoc {
    #[serde(rename = "PassiveJewelSlots", default)]
    passive_jewel_slots: Option<TableDoc<JewelSlotRow>>,
    #[serde(rename = "PassiveJewelRadii")]
    radii: TableDoc<JewelRadiusRow>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct JewelRadiusRow {
    #[serde(rename = "ID")]
    id: String,
    radius: u16,
    ring_inner_radius: u16,
    ring_outer_radius: u16,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct GameConstant {
    id: String,
    value: i32,
    divisor: i32,
}

#[derive(Deserialize)]
struct JewelSlotRow {
    #[serde(rename = "Slot")]
    slot: Option<usize>,
}

fn compile_constants(
    zip: &SafeZip,
    manifest: &RootManifest,
) -> Result<pobr_core::pack_domains::GameConstants, String> {
    use serde::de::value::{Error, MapDeserializer};
    let table: TableDoc<GameConstant> =
        verified_json(zip, manifest, "facts/tables/GameConstants.json")?;
    let mut values = BTreeMap::new();
    for row in table.rows {
        let c = row.values;
        if c.divisor <= 0
            || values
                .insert(c.id, f64::from(c.value) / f64::from(c.divisor))
                .is_some()
        {
            return Err(format!("invalid GameConstants row {}", row.row));
        }
    }
    let rules = pobr_core::pack_domains::GameConstants::deserialize(
        MapDeserializer::<_, Error>::new(values.into_iter()),
    )
    .map_err(|e| format!("GameConstants: {e}"))?;
    rules.validate()?;
    Ok(rules)
}

fn compile_jewels(
    pack: &mut GamePack,
    zip: &SafeZip,
    manifest: &RootManifest,
    passives: &BTreeMap<usize, domains::PassiveSkillRow>,
) -> Result<(), String> {
    const PATH: &str = "passive-tree/supplement/tables.json";
    if !manifest.files.contains_key(PATH) {
        return Ok(());
    }
    let doc: PassiveTreeSuppDoc = verified_json(zip, manifest, PATH)?;
    let project = |raw| {
        let v = f64::from(raw) * pack.constants.passive_tree_jewel_distance_multiplier;
        (v > 0. && v <= f64::from(u16::MAX))
            .then(|| v.round() as u16)
            .ok_or("invalid jewel distance")
    };
    for r in doc.radii.rows {
        let v = r.values;
        let size = [
            project(v.radius)?,
            project(v.ring_inner_radius)?,
            project(v.ring_outer_radius)?,
        ];
        if size[0] == 0 || size[1] >= size[2] || pack.jewel_radii.insert(v.id, size).is_some() {
            return Err(format!("invalid jewel radius row {}", r.row));
        }
    }
    let Some(slots_table) = doc.passive_jewel_slots else {
        return Ok(());
    };
    for r in slots_table.rows {
        if let Some(pk) = r.values.slot
            && let Some(gid) = passives.get(&pk).and_then(|p| p.graph_id)
            && gid > 0
        {
            pack.jewel_slots.push((r.row as u32, gid));
        }
    }
    pack.jewel_slots.sort_unstable();
    Ok(())
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct BaseNameRow {
    id: String,
    name: String,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct SkillGemLinkRow {
    gem_colour: Option<u8>,
    base_item_type: Option<usize>,
    gem_effects: Vec<usize>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct GemEffectLinkRow {
    name: String,
    support_text: String,
    granted_effect: Option<usize>,
    additional_granted_effects: Vec<usize>,
    gem_tags: Vec<usize>,
}

#[derive(Default)]
struct GemGrant {
    base_id: Option<String>,
    name: String,
    colour: u8,
    support_text: Option<String>,
    additional: Vec<String>,
    tags: Option<Vec<String>>,
}

type GemEffectsCompiled = (BTreeMap<String, String>, BTreeMap<String, GemGrant>);

fn compile_gem_effects(
    zip: &SafeZip,
    manifest: &RootManifest,
    gems: &TableDoc<SkillGemLinkRow>,
    bases: &BTreeMap<usize, BaseNameRow>,
    active: &BTreeMap<usize, ActiveSkillRow>,
    effects: &BTreeMap<usize, GrantedEffectRow>,
) -> Result<GemEffectsCompiled, String> {
    // Select the player grant for an active skill shared by several entities.
    let mut best_active: BTreeMap<String, (u32, String)> = BTreeMap::new();
    for effect in effects.values() {
        let Some(a) = effect
            .active_skill
            .and_then(|k| active.get(&k))
            .filter(|a| !a.id.is_empty())
        else {
            continue;
        };
        let (aid, gid) = (&a.id, &effect.id);
        let score = (u32::from(gid.ends_with("Player")) << 20)
            | (u32::from(!gid.starts_with("Unique")) << 19)
            | (u32::from(!gid.starts_with("Monster")) << 18)
            | 1024u32.saturating_sub(gid.len() as u32);
        match best_active.get(aid) {
            Some((prev, _)) if *prev >= score => {}
            _ => {
                best_active.insert(aid.clone(), (score, gid.clone()));
            }
        }
    }
    let mut map: BTreeMap<_, _> = best_active
        .into_iter()
        .map(|(aid, (_, gid))| (aid, gid))
        .collect();

    let mut grants = BTreeMap::<String, GemGrant>::new();
    // SkillGems BaseItemType -> primary GrantedEffects.Id (covers every active & support gem).
    const GE_PATH: &str = "facts/tables/GemEffects.json";
    if manifest.files.contains_key("facts/tables/SkillGems.json")
        && manifest.files.contains_key(GE_PATH)
    {
        let links: TableDoc<GemEffectLinkRow> = verified_json(zip, manifest, GE_PATH)?;
        let tags: TableDoc<TypeIdRow> = verified_json(zip, manifest, "facts/tables/GemTags.json")?;
        let tags = tags.index(|tag| tag.id);
        let mut by_row = BTreeMap::new();
        for row in links.rows {
            let Some(parent) = row.values.granted_effect.and_then(|fk| effects.get(&fk)) else {
                continue;
            };
            by_row.insert(row.row, (parent, row.values.name, row.values.support_text));
            let grant = grants.entry(parent.id.clone()).or_default();
            if !parent.is_support {
                let native = row
                    .values
                    .gem_tags
                    .iter()
                    .map(|id| tags.get(id).cloned().ok_or("unknown gem tag"))
                    .collect::<Result<Vec<_>, _>>()?;
                // A shared grant only proves tags common to all its variants.
                if let Some(known) = &mut grant.tags {
                    known.retain(|t| native.contains(t));
                } else {
                    grant.tags = Some(native);
                }
            }
            for child in row.values.additional_granted_effects {
                let id = &effects.get(&child).ok_or("unknown additional grant")?.id;
                if !grant.additional.contains(id) {
                    grant.additional.push(id.clone());
                }
            }
        }
        for r in &gems.rows {
            let gem = &r.values;
            let Some(base) = gem.base_item_type.and_then(|k| bases.get(&k)) else {
                continue;
            };
            for (effect, name, text) in gem.gem_effects.iter().filter_map(|k| by_row.get(k)) {
                let id = &effect.id;
                map.entry(base.id.clone()).or_insert_with(|| id.clone());
                let grant = grants.get_mut(id).unwrap();
                if grant.base_id.is_some()
                    && grant.colour != gem.gem_colour.unwrap_or_default()
                    && effect.is_support
                {
                    return Err(format!("conflicting support gem colours for {id}"));
                }
                if grant.base_id.is_none() {
                    grant.base_id = Some(base.id.clone());
                    grant.name = if base.name.is_empty() {
                        name
                    } else {
                        &base.name
                    }
                    .clone();
                    grant.colour = gem.gem_colour.unwrap_or_default();
                    grant.support_text = (!text.is_empty()).then(|| text.clone());
                }
            }
        }
    }
    Ok((map, grants))
}
