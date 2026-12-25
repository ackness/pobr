//! E1 zero-seed offline compiler: compiles locked `facts/<patch>-<n>` ZIP directly
//! into a compact, deterministic `GamePack` with zero `compat_seed` or PoB2 files.

mod domains;
mod locale;
mod zip_read;

pub use locale::compile_locale_pack;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use pobr_core::pack::{
    CsdBranch, CsdRecord, GamePack, ModRecord, ModStatRange, PACK_SCHEMA_VERSION, PackMeta,
    SkillStatSetRecord, StatRecord,
};
use serde::Deserialize;
use serde_json::Value;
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

pub(crate) fn convert_csd_branches(raw: Vec<CsdRawBranch>) -> Vec<CsdBranch> {
    raw.into_iter()
        .map(|b| {
            let negate = b
                .quantifier_tokens_raw
                .iter()
                .any(|q| q == "negate" || q == "negate_and_double");
            let per_minute = b
                .quantifier_tokens_raw
                .iter()
                .any(|q| q.contains("per_minute_to_per_second"));
            CsdBranch {
                conditions: b.condition_tokens_raw,
                template: b.template_raw,
                negate,
                per_minute,
            }
        })
        .collect()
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

/// Compiles a verified `repoe-facts-*.zip` into a `GamePack` and any requested `LocalePack`s
/// in a single pass (reading and parsing `descriptions.json` only once).
pub fn compile_facts_and_locales(
    facts_zip_path: &Path,
    expected_sha256: Option<&str>,
    langs: &[String],
) -> Result<(GamePack, Vec<pobr_core::LocalePack>), String> {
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
    Ok((pack, locale_packs))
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
    ];
    let mut member_bytes = BTreeMap::new();
    for path in consumed {
        member_bytes.insert(path, verify_member(zip, root_manifest, path)?);
    }

    let stats_table: TableDoc<StatRow> = serde_json::from_slice(&member_bytes[consumed[0]])
        .map_err(|e| format!("parse Stats.json: {e}"))?;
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

    let referenced_implicit_mods: BTreeSet<usize> =
        domains::collect_implicit_mod_rows(&member_bytes)?;

    let mods_table: TableDoc<BTreeMap<String, Value>> =
        serde_json::from_slice(&member_bytes[consumed[1]])
            .map_err(|e| format!("parse Mods.json: {e}"))?;
    let mut mod_ids_by_row: BTreeMap<usize, String> = BTreeMap::new();
    let mut mods = Vec::new();
    for row in mods_table.rows {
        let v = &row.values;
        if let Some(id_str) = v.get("Id").and_then(Value::as_str) {
            mod_ids_by_row.insert(row.row, id_str.to_owned());
        }
        let domain = val_u16(v.get("Domain"))?;
        let gen_type = val_u16(v.get("GenerationType"))?;
        // Compile all Domain=1 item prefixes/suffixes plus all BaseItemTypes implicit mods.
        let is_item_affix = domain == 1 && matches!(gen_type, 1 | 2);
        let is_base_implicit = referenced_implicit_mods.contains(&row.row);
        if !is_item_affix && !is_base_implicit {
            continue;
        }
        let id = v
            .get("Id")
            .and_then(Value::as_str)
            .ok_or("Mod row missing Id")?
            .to_owned();
        let level = val_u16(v.get("Level")).unwrap_or(0);
        let mut mod_stats = Vec::new();
        for idx in 1..=8 {
            let Some(fk) = v.get(&format!("Stat{idx}")).and_then(Value::as_u64) else {
                continue;
            };
            let (stat_id, is_local) = stat_by_row
                .get(&(fk as usize))
                .ok_or_else(|| format!("Mod {id} references unknown Stat row {fk}"))?;
            let min = v
                .get(&format!("Stat{idx}Min"))
                .and_then(Value::as_i64)
                .unwrap_or(0) as i32;
            let max = v
                .get(&format!("Stat{idx}Max"))
                .and_then(Value::as_i64)
                .unwrap_or(min as i64) as i32;
            mod_stats.push(ModStatRange {
                stat_id: stat_id.clone(),
                min,
                max,
                is_local: *is_local,
            });
        }
        mods.push(ModRecord {
            id,
            domain,
            generation_type: gen_type,
            level,
            stats: mod_stats,
        });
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

    let mut effect_ids_by_row: BTreeMap<usize, String> = BTreeMap::new();
    let mut cast_time_by_effect_row: BTreeMap<usize, u32> = BTreeMap::new();
    let mut primary_stat_set_by_effect_row: BTreeMap<usize, Option<usize>> = BTreeMap::new();
    let mut skill_sets = Vec::new();
    for row in ge_table.rows {
        let ge = row.values;
        effect_ids_by_row.insert(row.row, ge.id.clone());
        cast_time_by_effect_row.insert(row.row, ge.cast_time);
        primary_stat_set_by_effect_row.insert(row.row, ge.stat_set);
        let mut refs = Vec::new();
        if let Some(primary) = ge.stat_set {
            refs.push((primary, true));
        }
        for add in ge.additional_stat_sets {
            refs.push((add, false));
        }
        for (set_row, is_primary) in refs {
            let Some(ss) = gss_by_row.get(&set_row) else {
                continue;
            };
            (ss.constant_stats.len() == ss.constant_stats_values.len()).ok_or_else(|| {
                format!(
                    "mismatched ConstantStats/Values length in stat set `{}` ({} vs {})",
                    ss.id,
                    ss.constant_stats.len(),
                    ss.constant_stats_values.len()
                )
            })?;
            let mut constant_stats = Vec::new();
            for (stat_fk, val) in ss.constant_stats.iter().zip(&ss.constant_stats_values) {
                if let Some((sid, _)) = stat_by_row.get(stat_fk) {
                    constant_stats.push((sid.clone(), *val));
                }
            }
            let implicit_stats = ss
                .implicit_stats
                .iter()
                .filter_map(|fk| stat_by_row.get(fk).map(|(s, _)| s.clone()))
                .collect();
            let ignored_stats = ss
                .ignored_stats
                .iter()
                .filter_map(|fk| stat_by_row.get(fk).map(|(s, _)| s.clone()))
                .collect();
            skill_sets.push(SkillStatSetRecord {
                effect_id: ge.id.clone(),
                set_id: ss.id.clone(),
                is_support: ge.is_support,
                is_primary,
                constant_stats,
                implicit_stats,
                ignored_stats,
            });
        }
    }

    // Compile item CSD description records across en / zh-CN / zh-TW groups, preserving negate.
    let csd_doc: CsdDoc = serde_json::from_slice(&member_bytes[consumed[4]])
        .map_err(|e| format!("parse item-descriptions: {e}"))?;
    let mut csd = Vec::new();
    // GamePack keeps ONLY canonical English CSD (lang = None);
    // all translated CSD templates live exclusively in decoupled LocalePacks.
    for file_obj in csd_doc.files.values() {
        for rec in &file_obj.records {
            if rec.kind != "description" || rec.ids.is_empty() {
                continue;
            }
            for group in &rec.groups {
                if group.lang.is_some() {
                    continue;
                }
                csd.push(CsdRecord {
                    ids: rec.ids.clone(),
                    lang: None,
                    branches: convert_csd_branches(group.branches.clone()),
                });
            }
        }
    }

    let compiled_domains = domains::compile_domains(
        &member_bytes,
        &mod_ids_by_row,
        &effect_ids_by_row,
        &cast_time_by_effect_row,
        &primary_stat_set_by_effect_row,
        &stat_by_row,
    )?;

    let pack = GamePack {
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
        base_items: compiled_domains.base_items,
        skill_levels: compiled_domains.skill_levels,
        monster_levels: compiled_domains.monster_levels,
    };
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

fn val_u16(val: Option<&Value>) -> Result<u16, String> {
    val.and_then(Value::as_u64)
        .and_then(|n| u16::try_from(n).ok())
        .ok_or_else(|| "missing or invalid u16 column".into())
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

#[derive(Deserialize)]
struct StatRow {
    #[serde(rename = "Id")]
    id: String,
    #[serde(rename = "IsLocal")]
    is_local: Option<bool>,
}

#[derive(Deserialize)]
struct GrantedEffectRow {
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

#[derive(Clone, Deserialize)]
pub(crate) struct CsdRawBranch {
    #[serde(default)]
    pub(crate) condition_tokens_raw: Vec<String>,
    #[serde(default)]
    pub(crate) quantifier_tokens_raw: Vec<String>,
    #[serde(default)]
    pub(crate) template_raw: String,
}
