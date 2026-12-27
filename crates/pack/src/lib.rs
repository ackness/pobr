//! E1 zero-seed offline compiler: compiles locked `facts/<patch>-<n>` ZIP directly
//! into a compact, deterministic `GamePack` with zero `compat_seed` or PoB2 files.

mod domains;
mod locale;
mod ui_catalog;
mod zip_read;

pub use locale::compile_locale_pack;
pub use ui_catalog::UiCatalog;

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
    let (zip, root_manifest, actual_sha) = read_verified_zip(facts_zip_path, expected_sha256)?;
    let (pack, csd_doc) = compile_game_pack_inner(&zip, &root_manifest, &actual_sha)?;
    let mut locale_packs = Vec::with_capacity(langs.len());
    for lang in langs {
        locale_packs.push(locale::compile_locale_pack_from_zip(
            &zip,
            &root_manifest,
            &actual_sha,
            &csd_doc,
            lang,
        )?);
    }
    let catalog = if with_ui_catalog {
        Some(ui_catalog::compile_ui_catalog_from_zip(
            &zip,
            &root_manifest,
            &actual_sha,
            &pack,
        )?)
    } else {
        None
    };
    Ok((pack, locale_packs, catalog))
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

fn compile_game_pack_inner(
    zip: &SafeZip,
    root_manifest: &RootManifest,
    actual_sha: &str,
) -> Result<(GamePack, CsdDoc), String> {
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
    if root_manifest
        .files
        .contains_key("facts/tables/AttributeRequirements.json")
    {
        member_bytes.insert(
            "facts/tables/AttributeRequirements.json",
            verify_member(
                zip,
                root_manifest,
                "facts/tables/AttributeRequirements.json",
            )?,
        );
    }
    if let Some(tree_path) = root_manifest.files.keys().find(|p| {
        p.starts_with("passive-tree/tree-reference/official-tree-") && p.ends_with(".json")
    }) {
        member_bytes.insert(
            "passive-tree/tree-reference/official-tree.json",
            verify_member(zip, root_manifest, tree_path)?,
        );
    }

    let stats_table: TableDoc<StatRow> = serde_json::from_slice(&member_bytes[consumed[0]])
        .map_err(|e| format!("parse Stats.json: {e}"))?;
    let base_inputs = domains::base_inputs(&member_bytes, &stats_table)?;
    let mut stat_by_row: BTreeMap<usize, (String, bool)> = BTreeMap::new();
    let mut stats = Vec::with_capacity(stats_table.rows.len());
    for row in stats_table.rows {
        let is_local = row.values.is_local.unwrap_or(false);
        stat_by_row.insert(row.row, (row.values.id.clone(), is_local));
        stats.push(StatRecord {
            id: row.values.id,
            is_local,
        });
    }

    let mods_table: TableDoc<ModRow> = serde_json::from_slice(&member_bytes[consumed[1]])
        .map_err(|e| format!("parse Mods.json: {e}"))?;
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
        if !is_item_affix
            && !is_base_implicit
            && !player_mod
            && v.id.as_deref() != Some("UniquePackleader1")
        {
            continue;
        }
        let id = v.id.ok_or("Mod row missing Id")?;
        let mut mod_stats = Vec::new();
        for (stat_fk, min_opt, max_opt) in [
            (v.stat1, v.stat1_min, v.stat1_max),
            (v.stat2, v.stat2_min, v.stat2_max),
            (v.stat3, v.stat3_min, v.stat3_max),
            (v.stat4, v.stat4_min, v.stat4_max),
            (v.stat5, v.stat5_min, v.stat5_max),
            (v.stat6, v.stat6_min, v.stat6_max),
            (v.stat7, v.stat7_min, v.stat7_max),
            (v.stat8, v.stat8_min, v.stat8_max),
        ] {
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
    let ge_table: TableDoc<GrantedEffectRow> =
        serde_json::from_slice(&member_bytes[consumed[2]])
            .map_err(|e| format!("parse GrantedEffects.json: {e}"))?;
    let gss_table: TableDoc<StatSetRow> = serde_json::from_slice(&member_bytes[consumed[3]])
        .map_err(|e| format!("parse GrantedEffectStatSets.json: {e}"))?;
    let gss_by_row: BTreeMap<usize, StatSetRow> = gss_table
        .rows
        .into_iter()
        .map(|r| (r.row, r.values))
        .collect();

    let types = |path| -> Result<BTreeMap<usize, String>, String> {
        let doc: TableDoc<TypeIdRow> = serde_json::from_slice(&member_bytes[path])
            .map_err(|e| format!("parse {path}: {e}"))?;
        Ok(doc.rows.into_iter().map(|r| (r.row, r.values.id)).collect())
    };
    let active_skill_type_by_row = types("facts/tables/ActiveSkillType.json")?;
    let minion_types = types("facts/tables/MinionType.json")?;
    let active_skills_table: TableDoc<ActiveSkillRow> =
        serde_json::from_slice(&member_bytes["facts/tables/ActiveSkills.json"])
            .map_err(|e| format!("parse ActiveSkills.json: {e}"))?;
    let active_skills_by_row: BTreeMap<usize, (Vec<usize>, Vec<usize>)> = active_skills_table
        .rows
        .into_iter()
        .map(|r| {
            (
                r.row,
                (
                    r.values.active_skill_types,
                    r.values.minion_active_skill_types,
                ),
            )
        })
        .collect();

    type QualityEntry = (Vec<i32>, Vec<(String, i32)>);
    let quality_table: TableDoc<QualityStatsRow> =
        serde_json::from_slice(&member_bytes["facts/tables/GrantedEffectQualityStats.json"])
            .map_err(|e| format!("parse GrantedEffectQualityStats.json: {e}"))?;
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
        let sup_allowed = if ge.is_support {
            resolve_type_list(&ge.allowed_active_skill_types, &ge.id)?
        } else {
            Vec::new()
        };
        let sup_excluded = if ge.is_support {
            resolve_type_list(&ge.excluded_active_skill_types, &ge.id)?
        } else {
            Vec::new()
        };
        let sup_added = if ge.is_support {
            resolve_type_list(&ge.added_active_skill_types, &ge.id)?
        } else {
            Vec::new()
        };
        let sup_added_minion = if ge.is_support {
            resolve_type_list(&ge.added_minion_active_skill_types, &ge.id)?
        } else {
            Vec::new()
        };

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
                    let (type_rows, mtype_rows) = active_skills_by_row.get(&as_row).ok_or_else(|| {
                    format!(
                        "GrantedEffects `{}` references out-of-bounds ActiveSkill row {as_row}",
                        ge.id
                    )
                })?;
                    let mut tags = resolve_type_list(type_rows, &ge.id)?;
                    tags.sort();
                    tags.dedup();
                    let mut mtags = resolve_type_list(mtype_rows, &ge.id)?;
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
            skill_sets.push(SkillStatSetRecord {
                pack_member: None,
                effect_id: ge.id.clone(),
                set_id: ss.id.clone(),
                set_index,
                is_support: ge.is_support,
                is_primary,
                constant_stats,
                implicit_stats,
                ignored_stats,
                skill_types,
                minion_skill_types,
                quality_stats,
                allowed_skill_types: if is_primary {
                    sup_allowed.clone()
                } else {
                    Vec::new()
                },
                excluded_skill_types: if is_primary {
                    sup_excluded.clone()
                } else {
                    Vec::new()
                },
                added_skill_types: if is_primary {
                    sup_added.clone()
                } else {
                    Vec::new()
                },
                added_minion_skill_types: if is_primary {
                    sup_added_minion.clone()
                } else {
                    Vec::new()
                },
                ignore_minion_types: is_primary && ge.ignore_minion_types,
                additional_granted_effects: Vec::new(),
            });
        }
        effects.insert(row.row, ge);
    }

    // Compile item CSD description records across en / zh-CN / zh-TW groups, preserving negate.
    let csd_doc: CsdDoc = serde_json::from_slice(&member_bytes[consumed[4]])
        .map_err(|e| format!("parse item-descriptions: {e}"))?;
    // GamePack keeps ONLY canonical English CSD (lang = None);
    // all translated CSD templates live exclusively in decoupled LocalePacks.
    let csd = collect_csd_records(&csd_doc, None);

    let named_grants = compile_named_grants(&member_bytes[consumed[17]], &stat_by_row)?;
    let jewel_slots = compile_jewel_slots(
        zip,
        root_manifest,
        &member_bytes["facts/tables/PassiveSkills.json"],
    )?;
    let (gem_effects, additional_by_ge) = compile_gem_effects(
        zip,
        root_manifest,
        &member_bytes["facts/tables/BaseItemTypes.json"],
        &member_bytes["facts/tables/ActiveSkills.json"],
        &member_bytes["facts/tables/GrantedEffects.json"],
    )?;
    let compiled_domains =
        domains::compile_domains(&member_bytes, &mod_ids_by_row, &effects, &stat_by_row)?;

    for set in skill_sets.iter_mut().filter(|s| s.is_primary) {
        if let Some(extra) = additional_by_ge.get(&set.effect_id) {
            set.additional_granted_effects = extra.clone();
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
        named_grants,
        jewel_slots,
        gem_effects,
    };
    pack.sort_for_lookup();
    Ok((pack, csd_doc))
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

#[derive(Deserialize)]
pub(crate) struct TableRow<T> {
    #[serde(rename = "_row")]
    pub(crate) row: usize,
    pub(crate) values: T,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct ModRow {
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
struct StatRow {
    #[serde(rename = "Id")]
    id: String,
    #[serde(rename = "IsLocal")]
    is_local: Option<bool>,
    #[serde(rename = "IsScalable", default)]
    scalable: bool,
}

#[derive(Deserialize)]
struct GrantedEffectRow {
    #[serde(rename = "MinionType")]
    minion_type: Option<usize>,
    #[serde(rename = "Id")]
    id: String,
    #[serde(rename = "IsSupport", default)]
    is_support: bool,
    #[serde(rename = "CastTime", default)]
    cast_time: u32,
    #[serde(rename = "StatSet")]
    stat_set: Option<usize>,
    #[serde(rename = "AdditionalStatSets", default)]
    additional_stat_sets: Vec<usize>,
    #[serde(rename = "ActiveSkill", default)]
    active_skill: Option<usize>,
    #[serde(rename = "AllowedActiveSkillTypes", default)]
    allowed_active_skill_types: Vec<usize>,
    #[serde(rename = "ExcludedActiveSkillTypes", default)]
    excluded_active_skill_types: Vec<usize>,
    #[serde(rename = "AddedActiveSkillTypes", default)]
    added_active_skill_types: Vec<usize>,
    #[serde(rename = "AddedMinionActiveSkillTypes", default)]
    added_minion_active_skill_types: Vec<usize>,
    #[serde(rename = "IgnoreMinionTypes", default)]
    ignore_minion_types: bool,
    #[serde(rename = "CostTypes", default)]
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

#[derive(Deserialize)]
struct QualityStatsRow {
    #[serde(rename = "GrantedEffect", default)]
    granted_effect: Option<usize>,
    #[serde(rename = "Stats", default)]
    stats: Vec<usize>,
    #[serde(rename = "StatsValuesPermille", default)]
    stats_values_permille: Vec<i32>,
    #[serde(rename = "ApplyToStatSets", default)]
    apply_to_stat_sets: Vec<i32>,
}

#[derive(Deserialize)]
struct ActiveSkillRow {
    #[serde(rename = "ActiveSkillTypes", default)]
    active_skill_types: Vec<usize>,
    #[serde(rename = "MinionActiveSkillTypes", default)]
    minion_active_skill_types: Vec<usize>,
}

#[derive(Deserialize)]
struct TypeIdRow {
    #[serde(rename = "Id")]
    id: String,
}

#[derive(Deserialize)]
struct StatSetRow {
    #[serde(rename = "Id")]
    id: String,
    #[serde(rename = "ConstantStats", default)]
    constant_stats: Vec<usize>,
    #[serde(rename = "ConstantStatsValues", default)]
    constant_stats_values: Vec<f64>,
    #[serde(rename = "ImplicitStats", default)]
    implicit_stats: Vec<usize>,
    #[serde(rename = "IgnoredStats", default)]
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
struct SupplementTablesDoc {
    #[serde(rename = "UniqueMagesLegacy")]
    unique_mages_legacy: TableDoc<UniqueMagesLegacyRow>,
    #[serde(rename = "Affinities")]
    affinities: TableDoc<AffinityRow>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
struct UniqueMagesLegacyRow {
    name: String,
    stats: Vec<usize>,
    stat_values: Vec<i32>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
struct AffinityRow {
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

type NamedGrant = (String, Vec<(String, i32)>);

fn compile_named_grants(
    bytes: &[u8],
    stat_by_row: &BTreeMap<usize, (String, bool)>,
) -> Result<Vec<NamedGrant>, String> {
    let doc: SupplementTablesDoc = serde_json::from_slice(bytes)
        .map_err(|e| format!("parse stat-descriptions/supplement/tables.json: {e}"))?;
    let mut map: BTreeMap<String, Vec<(String, i32)>> = BTreeMap::new();
    let mut insert_grant =
        |key: String, pairs: Vec<(String, i32)>, table: &str| -> Result<(), String> {
            if key.trim().is_empty() {
                return Err(format!("{table} row has empty grant key"));
            }
            if pairs.is_empty() {
                return Ok(());
            }
            if map.insert(key.clone(), pairs).is_some() {
                return Err(format!("duplicate named grant key `{key}` in {table}"));
            }
            Ok(())
        };
    for row in doc.unique_mages_legacy.rows {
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
        insert_grant(format!("Legacy of {}", v.name), pairs, "UniqueMagesLegacy")?;
    }
    for row in doc.affinities.rows {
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
        insert_grant(v.id, pairs, "Affinities")?;
    }
    Ok(map.into_iter().collect())
}

#[derive(Deserialize)]
struct PassiveTreeSuppDoc {
    #[serde(rename = "PassiveJewelSlots", default)]
    passive_jewel_slots: Option<TableDoc<JewelSlotRow>>,
}

#[derive(Deserialize)]
struct JewelSlotRow {
    #[serde(rename = "Slot")]
    slot: Option<usize>,
}

#[derive(Deserialize)]
struct PassiveGraphIdRow {
    #[serde(rename = "PassiveSkillGraphId", default)]
    graph_id: u32,
}

fn compile_jewel_slots(
    zip: &SafeZip,
    manifest: &RootManifest,
    passive_skills_bytes: &[u8],
) -> Result<Vec<(u32, u32)>, String> {
    const PATH: &str = "passive-tree/supplement/tables.json";
    if !manifest.files.contains_key(PATH) {
        return Ok(Vec::new());
    }
    let raw = verify_member(zip, manifest, PATH)?;
    let doc: PassiveTreeSuppDoc =
        serde_json::from_slice(&raw).map_err(|e| format!("parse {PATH}: {e}"))?;
    let Some(slots_table) = doc.passive_jewel_slots else {
        return Ok(Vec::new());
    };
    let ps_table: TableDoc<PassiveGraphIdRow> = serde_json::from_slice(passive_skills_bytes)
        .map_err(|e| format!("parse PassiveSkills.json for jewel slots: {e}"))?;
    let ps_by_row: BTreeMap<usize, u32> = ps_table
        .rows
        .into_iter()
        .map(|r| (r.row, r.values.graph_id))
        .collect();
    let mut out = Vec::new();
    for r in slots_table.rows {
        if let Some(pk) = r.values.slot
            && let Some(&gid) = ps_by_row.get(&pk)
            && gid > 0
        {
            out.push((r.row as u32, gid));
        }
    }
    out.sort_unstable();
    Ok(out)
}

#[derive(Deserialize)]
struct IdOnlyRow {
    #[serde(rename = "Id", default)]
    id: String,
}

#[derive(Deserialize)]
struct SkillGemLinkRow {
    #[serde(rename = "BaseItemType")]
    base_item_type: Option<usize>,
    #[serde(rename = "GemEffects", default)]
    gem_effects: Vec<usize>,
}

#[derive(Deserialize)]
struct GemEffectLinkRow {
    #[serde(rename = "GrantedEffect")]
    granted_effect: Option<usize>,
    #[serde(rename = "AdditionalGrantedEffects", default)]
    additional_granted_effects: Vec<usize>,
}

type GemEffectsCompiled = (Vec<(String, String)>, BTreeMap<String, Vec<String>>);

fn compile_gem_effects(
    zip: &SafeZip,
    manifest: &RootManifest,
    base_items_bytes: &[u8],
    active_skills_bytes: &[u8],
    granted_effects_bytes: &[u8],
) -> Result<GemEffectsCompiled, String> {
    let ge_table: TableDoc<GrantedEffectRow> = serde_json::from_slice(granted_effects_bytes)
        .map_err(|e| format!("parse GrantedEffects.json for gem_effects: {e}"))?;
    let ge_by_row: BTreeMap<usize, (String, Option<usize>)> = ge_table
        .rows
        .into_iter()
        .map(|r| (r.row, (r.values.id, r.values.active_skill)))
        .collect();
    let mut map: BTreeMap<String, String> = BTreeMap::new();

    // ActiveSkills.Id -> best matching player GrantedEffects.Id (for item-granted / ascendancy skills).
    let as_table: TableDoc<IdOnlyRow> = serde_json::from_slice(active_skills_bytes)
        .map_err(|e| format!("parse ActiveSkills.json for gem_effects: {e}"))?;
    let as_by_row: BTreeMap<usize, String> = as_table
        .rows
        .into_iter()
        .map(|r| (r.row, r.values.id))
        .collect();
    let mut best_active: BTreeMap<String, (u32, String)> = BTreeMap::new();
    for (gid, act_fk) in ge_by_row.values() {
        let Some(aid) = act_fk.and_then(|k| as_by_row.get(&k)) else {
            continue;
        };
        if aid.is_empty() {
            continue;
        }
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
    for (aid, (_, gid)) in best_active {
        map.insert(aid, gid);
    }

    let mut additional_by_ge: BTreeMap<String, Vec<String>> = BTreeMap::new();
    // SkillGems BaseItemType -> primary GrantedEffects.Id (covers every active & support gem).
    const SG_PATH: &str = "facts/tables/SkillGems.json";
    const GE_PATH: &str = "facts/tables/GemEffects.json";
    if manifest.files.contains_key(SG_PATH) && manifest.files.contains_key(GE_PATH) {
        let bi_table: TableDoc<IdOnlyRow> = serde_json::from_slice(base_items_bytes)
            .map_err(|e| format!("parse BaseItemTypes.json for gem_effects: {e}"))?;
        let bi_by_row: BTreeMap<usize, String> = bi_table
            .rows
            .into_iter()
            .map(|r| (r.row, r.values.id))
            .collect();
        let sg_raw = verify_member(zip, manifest, SG_PATH)?;
        let ef_raw = verify_member(zip, manifest, GE_PATH)?;
        let sg_table: TableDoc<SkillGemLinkRow> =
            serde_json::from_slice(&sg_raw).map_err(|e| format!("parse {SG_PATH}: {e}"))?;
        let ef_table: TableDoc<GemEffectLinkRow> =
            serde_json::from_slice(&ef_raw).map_err(|e| format!("parse {GE_PATH}: {e}"))?;
        let mut ef_by_row: BTreeMap<usize, usize> = BTreeMap::new();
        for r in ef_table.rows {
            if let Some(g) = r.values.granted_effect {
                ef_by_row.insert(r.row, g);
                if !r.values.additional_granted_effects.is_empty()
                    && let Some((gid, _)) = ge_by_row.get(&g)
                {
                    let extras: Vec<String> = r
                        .values
                        .additional_granted_effects
                        .iter()
                        .filter_map(|ag| ge_by_row.get(ag).map(|(id, _)| id.clone()))
                        .collect();
                    if !extras.is_empty() {
                        let slot = additional_by_ge.entry(gid.clone()).or_default();
                        for e in extras {
                            if !slot.contains(&e) {
                                slot.push(e);
                            }
                        }
                    }
                }
            }
        }
        for r in sg_table.rows {
            let Some(base_id) = r.values.base_item_type.and_then(|k| bi_by_row.get(&k)) else {
                continue;
            };
            if let Some(ge_id) = r
                .values
                .gem_effects
                .iter()
                .find_map(|ef| ef_by_row.get(ef).and_then(|g| ge_by_row.get(g)))
                .map(|(id, _)| id)
            {
                map.insert(base_id.clone(), ge_id.clone());
            }
        }
    }
    Ok((map.into_iter().collect(), additional_by_ge))
}
