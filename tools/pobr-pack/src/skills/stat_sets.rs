//! Per-level damage stat set adapter (`GrantedEffectStatSets` +
//! `GrantedEffectStatSetsPerLevel` -> `granted_effect_stat_sets.json`).

use std::collections::{BTreeMap, BTreeSet};

use pobr_data::catalog::{
    SkillDamageStat, SkillStatSetDef, SkillStatSetLevel, StatSetDef, UserLevelScaling,
};
use serde::Deserialize;

/// A set with fewer level rows than this is resolved at the level of whoever
/// uses it (a gem's set has a row per gem level). The tables give each row
/// an actor level and each stat an interpolation, but the export has
/// neither column; PoB2 draws the line here too.
const USER_LEVEL_ROWS: usize = 5;
const ADDED_ATTACK_TIME_STAT: &str = "additional_weapon_base_attack_time_ms";

#[derive(Deserialize)]
struct RawStatId {
    #[serde(rename = "_index")]
    index: usize,
    #[serde(rename = "Id")]
    id: String,
}

#[derive(Deserialize)]
struct RawGrantedEffectStatSetLink {
    #[serde(rename = "Id")]
    id: String,
    /// `GrantedEffectStatSets` row index (negative/missing -> no stat set).
    #[serde(rename = "StatSet")]
    stat_set: Option<i64>,
    /// **Additional** statSet row indices (multiple sets, FK -> `GrantedEffectStatSets`, column order preserved).
    #[serde(rename = "AdditionalStatSets", default)]
    additional_stat_sets: Vec<i64>,
}

#[derive(Deserialize)]
struct RawStatSet {
    /// The stable statSet id (e.g. `IceNovaColdInfusedPlayer`).
    #[serde(rename = "Id", default)]
    id: String,
    /// Foreign key into `GrantedEffectLabels`; null/negative means no label.
    #[serde(rename = "Label")]
    label: Option<i64>,
    #[serde(rename = "BaseEffectiveness")]
    base_effectiveness: Option<f64>,
    /// How the set's effectiveness grows per level of whoever uses it.
    #[serde(rename = "IncrementalEffectiveness", default)]
    incremental_effectiveness: Option<f64>,
    #[serde(rename = "DamageIncrementalEffectiveness", default)]
    damage_incremental_effectiveness: Option<f64>,
    /// Stats the set has without a value (`Stats` row indices): what its
    /// hits are rather than how much they deal, e.g. `base_is_projectile`,
    /// `is_area_damage`. Absent from an export made before the column was
    /// read: the set is then written without them.
    #[serde(rename = "ImplicitStats", default)]
    implicit_stats: Vec<usize>,
    /// Level-independent constant stats (`Stats` row indices) and their
    /// values (positionally paired; e.g. a support's `damage_+%_final`).
    #[serde(rename = "ConstantStats", default)]
    constant_stats: Vec<usize>,
    #[serde(rename = "ConstantStatsValues", default)]
    constant_stats_values: Vec<i64>,
    /// (Backlog #7-2) Stats this set should **remove** (`Stats` row
    /// indices) — the community schema's column name `IgnoredStats` =
    /// vendor `Export/spec.lua`'s `RemoveStats`. Vendor's export
    /// (`Export/Scripts/skills.lua:572-597`) zeroes these stats' values in
    /// merged rows (only the **first occurrence**, i.e. the main set's copy
    /// spliced in by base-merge). Typical example: Essence Drain's DoT set
    /// removes the main set's `spell_min/max_base_chaos_damage` (pure DoT
    /// has no hit damage). A missing column (from an old table download) -> empty = nothing removed (a resilience degradation, matching existing missing-column handling).
    #[serde(rename = "IgnoredStats", default)]
    ignored_stats: Vec<usize>,
}

#[derive(Deserialize)]
struct RawStatSetPerLevel {
    /// `GrantedEffectStatSets` row index.
    #[serde(rename = "StatSet")]
    stat_set: Option<usize>,
    #[serde(rename = "GemLevel")]
    gem_level: Option<i64>,
    /// Per-level float stats (`Stats` row indices) and their resolved values (positionally paired).
    #[serde(rename = "FloatStats", default)]
    float_stats: Vec<usize>,
    #[serde(rename = "BaseResolvedValues", default)]
    base_resolved_values: Vec<i64>,
    /// `FloatStats[i]`'s value per point of the set's effectiveness.
    #[serde(rename = "FloatStatsValues", default)]
    float_stats_values: Vec<f64>,
    /// Additional stats (`Stats` row indices) and their values (positionally paired).
    #[serde(rename = "AdditionalStats", default)]
    additional_stats: Vec<usize>,
    #[serde(rename = "AdditionalStatsValues", default)]
    additional_stats_values: Vec<i64>,
    /// Stats the row has without a value (`Stats` row indices), like the
    /// set's `ImplicitStats` but for this level only.
    #[serde(rename = "AdditionalFlags", default)]
    additional_flags: Vec<usize>,
    /// Raw skill damage multiplier value (permyriad); multiplier = `1 + BaseMultiplier/10000`.
    #[serde(rename = "BaseMultiplier")]
    base_multiplier: Option<i64>,
}

/// The adapted per-level stat set output.
pub struct StatSetsBundle {
    /// Granted effects with at least one stat (main set + additional sets, T5.2), sorted by effect id.
    pub sets: Vec<SkillStatSetDef>,
}

fn adapt_labels(
    en: &(impl super::SkillTables + ?Sized),
    sets: &[RawStatSet],
) -> Result<Vec<Option<String>>, String> {
    #[derive(Deserialize)]
    struct RawLabel {
        #[serde(rename = "_index")]
        index: usize,
        #[serde(rename = "Text")]
        text: String,
    }

    // Older snapshots did not export labels. No table is needed when no
    // set references one; a real reference must never silently disappear.
    if !sets.iter().any(|set| set.label.is_some_and(|i| i >= 0)) {
        return Ok(vec![None; sets.len()]);
    }
    let rows = en.read_table::<RawLabel>("GrantedEffectLabels")?;
    let mut labels = BTreeMap::new();
    for row in rows {
        if labels.insert(row.index, row.text).is_some() {
            return Err(format!(
                "GrantedEffectLabels: duplicate row index {}",
                row.index
            ));
        }
    }
    sets.iter()
        .map(|set| {
            let Some(index) = set.label.filter(|&i| i >= 0) else {
                return Ok(None);
            };
            let label = usize::try_from(index)
                .ok()
                .and_then(|index| labels.get(&index))
                .ok_or_else(|| {
                    format!("GrantedEffectStatSets {}: dangling Label {index}", set.id)
                })?;
            Ok((!label.is_empty()).then(|| label.clone()))
        })
        .collect()
}

/// Reads the base skill crit chance directly from
/// `GrantedEffectStatSetsPerLevel`: `effect id -> gem level -> crit chance
/// (percentage points)`, feeding [`super::levels::adapt_levels`]'s
/// `SkillLevelDef::crit_chance` (replacing the `overlay/skill_overrides.json` crit-merge source).
///
/// Column-name mismatch note (community schema vs vendor `Export/spec.lua`;
/// see PoBR `pipeline/README.md` at tag `engine-crates/20261102` for the cross-reference table):
/// - Community `SpellCritChance` = vendor `AttackCritChance` (the primary column, `/100`);
/// - Community `AttackCritChance` = vendor `OffhandCritChance` (**overrides**
///   the primary column when nonzero, vendor `Export/Scripts/skills.lua:281-286`).
///
/// statSet attribution (matching vendor's `GrantedEffect`-joined behavior):
/// the main `StatSet` takes priority; if the main set has no crit chance
/// anywhere but an **additional** set (`AdditionalStatSets`, FK ->
/// `GrantedEffectStatSets`) does, take the first additional set that has
/// one (e.g. GalvanicFieldBuffPlayer's main set 164 has no crit chance,
/// while additional set 900 has 9.0 — verified during W0 against 201/201
/// matches with vendor's rule).
///
/// Function-boundary note: T4 only adds this function within this file (a
/// T5-owned file) without touching existing logic; T5's multi-statSet
/// overhaul should align the call sites accordingly.
pub(super) fn crit_from_statset_levels(
    en: &(impl super::SkillTables + ?Sized),
) -> Result<BTreeMap<String, BTreeMap<u32, f64>>, String> {
    /// A minimal row read for just the two crit columns (kept separate from
    /// [`RawStatSetPerLevel`]: this function only cares about crit columns).
    #[derive(Deserialize)]
    struct RawCritRow {
        #[serde(rename = "StatSet")]
        stat_set: Option<usize>,
        #[serde(rename = "GemLevel")]
        gem_level: Option<i64>,
        /// Community column name (= vendor's primary `AttackCritChance` column), in 1/100 percentage points (e.g. 900 = 9%).
        #[serde(rename = "SpellCritChance")]
        spell_crit_chance: Option<f64>,
        /// Community column name (= vendor's `OffhandCritChance` override column).
        #[serde(rename = "AttackCritChance")]
        attack_crit_chance: Option<f64>,
    }
    /// The three statSet-attribution columns on a `GrantedEffects` row.
    #[derive(Deserialize)]
    struct RawEffectSetLink {
        #[serde(rename = "Id")]
        id: String,
        #[serde(rename = "StatSet")]
        stat_set: Option<i64>,
        #[serde(rename = "AdditionalStatSets", default)]
        additional_stat_sets: Vec<i64>,
    }

    let rows = en.read_table::<RawCritRow>("GrantedEffectStatSetsPerLevel")?;
    // set row index -> {gem level -> crit chance} (a later write at the same
    // level overwrites within file order; Offhand overrides the primary column within a row).
    let mut crit_by_set: BTreeMap<usize, BTreeMap<u32, f64>> = BTreeMap::new();
    for row in &rows {
        let (Some(si), Some(level)) = (row.stat_set, row.gem_level.filter(|&l| l > 0)) else {
            continue;
        };
        let spell = row.spell_crit_chance.unwrap_or(0.0);
        let offhand = row.attack_crit_chance.unwrap_or(0.0);
        let value = if offhand != 0.0 {
            Some(offhand / 100.0)
        } else if spell != 0.0 {
            Some(spell / 100.0)
        } else {
            None
        };
        if let Some(v) = value {
            crit_by_set.entry(si).or_default().insert(level as u32, v);
        }
    }

    let links = en.read_table::<RawEffectSetLink>("GrantedEffects")?;
    let mut out: BTreeMap<String, BTreeMap<u32, f64>> = BTreeMap::new();
    for link in links {
        if link.id.is_empty() {
            continue;
        }
        // Candidate sets: the main StatSet first, then AdditionalStatSets in column order; take the first with a crit value.
        let candidates = link
            .stat_set
            .into_iter()
            .chain(link.additional_stat_sets)
            .filter(|&i| i >= 0)
            .map(|i| i as usize);
        for si in candidates {
            if let Some(map) = crit_by_set.get(&si).filter(|m| !m.is_empty()) {
                out.insert(link.id, map.clone());
                break;
            }
        }
    }
    Ok(out)
}

/// Adapts `GrantedEffectStatSets` + `GrantedEffectStatSetsPerLevel` (plus the
/// `Stats` / `GrantedEffects` foreign keys) into the "effect id -> multiple
/// statSets, each with per-level stats" domain.
///
/// Resolution approach (cross-referenced against PoB2
/// `Export/Scripts/skills.lua`'s statSets handling):
/// - Main set: `GrantedEffects.StatSet` row index -> a `GrantedEffectStatSets` row;
/// - Additional sets: `GrantedEffects.AdditionalStatSets` in column order
///   (verified during W0 that the FK target is `GrantedEffectStatSets` — an
///   earlier belief that it "points to another GrantedEffects row" was wrong and has been corrected);
/// - Per row, `FloatStats[i]` <-> `BaseResolvedValues[i]` and
///   `AdditionalStats[i]` <-> `AdditionalStatsValues[i]` are positionally
///   paired, and stat row indices resolve to stable ids via `Stats`;
/// - Additional sets are **merged and stored together** with the main set,
///   following vendor's export semantics (`skills.lua:498-553`): constant
///   stats are concatenated (main ++ this set), per-level rows are
///   concatenated by array-position pairing with the main set's rows,
///   `BaseEffectiveness` falls back to the main set when it's the default 1,
///   and `BaseMultiplier != 0` takes this row's value, otherwise falls back
///   to the paired main-set row — the consumption side just picks a set and uses it, no runtime merge needed.
///
/// **Full stat storage**: the data layer no longer applies any stat
/// whitelist (the adapter-side whitelist suffix predicate has been removed)
/// — the statmap data engine (`pobr-core::rules::stat_map_engine`, T2) needs
/// to see every stat to exhaustively cross-reference them.
///
/// Verification baseline: FireballPlayer L1 -> `spell_minimum/maximum_base_fire_damage` = 8 / 12
/// (matches PoB's own parsed `Data/Skills/act_int.lua` byte-for-byte; the
/// main set's content matches the single-set era value-for-value — the
/// consumption side defaults to the main set, which is the migration invariant).
pub(crate) fn adapt_stat_sets_from(
    en: &(impl super::SkillTables + ?Sized),
    added_attack_times: Option<&BTreeMap<&str, i32>>,
) -> Result<StatSetsBundle, String> {
    // stat row index -> stable id (positioned by `_index`, out-of-range entries stay an empty string).
    let raw_stats = en.read_table::<RawStatId>("Stats")?;
    let max_stat = raw_stats
        .iter()
        .map(|r| r.index)
        .max()
        .map_or_default(|m| m + 1);
    let mut stat_id = vec![String::new(); max_stat];
    for r in &raw_stats {
        stat_id[r.index] = r.id.clone();
    }

    let sets = en.read_table::<RawStatSet>("GrantedEffectStatSets")?;
    let labels = adapt_labels(en, &sets)?;
    let links = en.read_table::<RawGrantedEffectStatSetLink>("GrantedEffects")?;

    // Per-level rows are grouped by StatSet row index (file order = vendor's GetRowList order, the basis for positional pairing).
    let per_level = en.read_table::<RawStatSetPerLevel>("GrantedEffectStatSetsPerLevel")?;
    let mut rows_by_set: BTreeMap<usize, Vec<&RawStatSetPerLevel>> = BTreeMap::new();
    for row in &per_level {
        if let Some(si) = row.stat_set {
            rows_by_set.entry(si).or_default().push(row);
        }
    }

    // Positional-pairing resolution of a single row's stats (stored in full, no filtering).
    // A stat the row has without a value is on at this level: value 1, as
    // the set's valueless stats are read.
    let resolve_row_stats = |row: &RawStatSetPerLevel| -> Vec<SkillDamageStat> {
        row.float_stats
            .iter()
            .zip(row.base_resolved_values.iter())
            .chain(
                row.additional_stats
                    .iter()
                    .zip(row.additional_stats_values.iter()),
            )
            .chain(row.additional_flags.iter().zip(std::iter::repeat(&1)))
            .filter_map(|(&stat_idx, &value)| {
                stat_id
                    .get(stat_idx)
                    .filter(|s| !s.is_empty())
                    .map(|sid| SkillDamageStat {
                        stat: sid.clone(),
                        value: value as f64,
                    })
            })
            .collect()
    };
    // A row's float stats per point of effectiveness, for a set used at the
    // level of whoever uses it.
    let resolve_row_per_effectiveness = |row: &RawStatSetPerLevel| -> Vec<SkillDamageStat> {
        row.float_stats
            .iter()
            .zip(row.float_stats_values.iter())
            .filter_map(|(&stat_idx, &value)| {
                stat_id
                    .get(stat_idx)
                    .filter(|s| !s.is_empty())
                    .map(|sid| SkillDamageStat {
                        stat: sid.clone(),
                        value,
                    })
            })
            .collect()
    };
    // The growth of a set of fewer than five level rows: such a set (a
    // minion's skill) is resolved at the level of whoever uses it; a gem's
    // set has a row per gem level, resolved at that level.
    let user_level_scaling = |set: &RawStatSet, rows: &[&RawStatSetPerLevel]| {
        (rows.len() < USER_LEVEL_ROWS).then(|| UserLevelScaling {
            incremental_effectiveness: set.incremental_effectiveness.unwrap_or(0.0),
            damage_incremental_effectiveness: set.damage_incremental_effectiveness.unwrap_or(0.0),
        })
    };
    // Positional-pairing resolution of constant stats.
    let resolve_constants = |set: &RawStatSet| -> Vec<SkillDamageStat> {
        set.constant_stats
            .iter()
            .zip(set.constant_stats_values.iter())
            .filter_map(|(&stat_idx, &value)| {
                stat_id
                    .get(stat_idx)
                    .filter(|s| !s.is_empty())
                    .map(|sid| SkillDamageStat {
                        stat: sid.clone(),
                        value: value as f64,
                    })
            })
            .collect()
    };
    // The valueless stats of a set. An additional set has the main set's
    // (`inherited`) and its own, less those it ignores: an ignored stat
    // loses its first occurrence, which is the inherited one, so a stat the
    // set both ignores and declares stays. The game lists some stats twice;
    // each is kept once.
    let resolve_implicit = |inherited: &[String], set: &RawStatSet| -> Vec<String> {
        let mut stats = inherited.to_vec();
        stats.extend(
            set.implicit_stats
                .iter()
                .filter_map(|&idx| stat_id.get(idx).filter(|s| !s.is_empty()).cloned()),
        );
        for &idx in &set.ignored_stats {
            let Some(sid) = stat_id.get(idx).filter(|s| !s.is_empty()) else {
                continue;
            };
            if let Some(position) = stats.iter().position(|s| s == sid) {
                stats.remove(position);
            }
        }
        let mut seen = BTreeSet::new();
        stats.retain(|s| seen.insert(s.clone()));
        stats
    };
    let raw_multiplier = |row: &RawStatSetPerLevel| {
        1.0 + f64::from(row.base_multiplier.unwrap_or(0) as i32) / 10000.0
    };
    // (Backlog #7-2) RemoveStats/IgnoredStats zeroing (vendor
    // skills.lua:589-596): for every stat a set declares as removed, zero
    // out its **first occurrence** within a row (in a merged row, the
    // earlier occurrence is the main set's copy spliced in by base-merge);
    // any other occurrence is left alone.
    // ponytail: when the same stat appears more than once in IgnoredStats,
    // vendor zeroes multiple placeholders — current data never has this shape, so a repeated entry is handled as a single occurrence.
    let apply_ignored =
        |stats: &mut Vec<SkillDamageStat>, ignored: &[usize], removed: Option<usize>| {
            for &idx in ignored {
                if removed == Some(idx) {
                    continue;
                }
                let Some(sid) = stat_id.get(idx).filter(|s| !s.is_empty()) else {
                    continue;
                };
                if let Some(slot) = stats.iter_mut().find(|s| &s.stat == sid) {
                    slot.value = 0.0;
                }
            }
        };
    let ignored_attack_time = |set: &RawStatSet| {
        set.ignored_stats.iter().copied().find(|&idx| {
            stat_id
                .get(idx)
                .is_some_and(|id| id == ADDED_ATTACK_TIME_STAT)
        })
    };

    let mut out = Vec::new();
    for link in &links {
        if link.id.is_empty() {
            continue;
        }
        let Some(main_idx) = link.stat_set.filter(|&i| i >= 0).map(|i| i as usize) else {
            continue;
        };
        let Some(main_set) = sets.get(main_idx) else {
            continue;
        };

        let main_constants = resolve_constants(main_set);
        let main_implicit = resolve_implicit(&[], main_set);
        let main_rows = rows_by_set.get(&main_idx).map_or_default(Vec::as_slice);
        let main_scaling = user_level_scaling(main_set, main_rows);

        // Main set: parsed as-is, the same as the single-set era (the migration-invariant anchor).
        let mut main_levels = Vec::new();
        for row in main_rows {
            let Some(gem_level) = row.gem_level.filter(|&l| l > 0).map(|l| l as u32) else {
                continue;
            };
            let mut stats = resolve_row_stats(row);
            apply_ignored(&mut stats, &main_set.ignored_stats, None);
            let damage_multiplier = raw_multiplier(row);
            let per_effectiveness = if main_scaling.is_some() {
                resolve_row_per_effectiveness(row)
            } else {
                Vec::new()
            };
            // Include level rows that have a stat or a non-trivial multiplier.
            if !stats.is_empty() || (damage_multiplier - 1.0).abs() > f64::EPSILON {
                main_levels.push(SkillStatSetLevel {
                    gem_level,
                    damage_multiplier,
                    stats,
                    per_effectiveness,
                });
            }
        }
        main_levels.sort_by_key(|l| l.gem_level);

        let added_attack_time = added_attack_times.and_then(|times| times.get(link.id.as_str()));
        let mut main = StatSetDef {
            set_id: main_set.id.clone(),
            label: labels[main_idx].clone(),
            // Import/export compatibility indices are supplied separately.
            vendor_set_index: None,
            base_effectiveness: main_set.base_effectiveness.unwrap_or(0.0),
            user_level_scaling: main_scaling,
            constant_stats: main_constants.clone(),
            // statSet baseMods (e.g. Flicker's `Speed MORE 285`) aren't in
            // GGG's `.dat` tables — they're PoB2's own built-in constants,
            // merged in from overlay/skill_overrides.json during loading; left empty during adaptation.
            skill_attack_speed_more: None,
            // dotIs* are likewise vendor baseMods booleans with no `.dat`
            // column, merged in from the overlay during loading; kept at their conservative default (all false) during adaptation.
            dot_flags: Default::default(),
            explode_corpse: false,
            implicit_stats: main_implicit.clone(),
            levels: main_levels,
        };
        if let Some(&milliseconds) = added_attack_time {
            project_added_attack_time(
                &mut main,
                milliseconds,
                ignored_attack_time(main_set).is_some(),
            );
        }
        let mut def_sets = vec![main];

        // Additional sets (vendor's base-merge semantics, skills.lua:498-553).
        for &add_raw in &link.additional_stat_sets {
            let Some(add_idx) = usize::try_from(add_raw).ok() else {
                continue;
            };
            let Some(add_set) = sets.get(add_idx) else {
                continue;
            };
            let excluded_attack_time = ignored_attack_time(add_set);
            // Drop this attack-time stat from the inherited portion before adding
            // the child's authored stats, which may define a replacement.
            let inherited = |mut stats: Vec<SkillDamageStat>| {
                if excluded_attack_time.is_some() {
                    stats.retain(|stat| stat.stat != ADDED_ATTACK_TIME_STAT);
                }
                stats
            };
            let mut constant_stats = inherited(main_constants.clone());
            constant_stats.extend(resolve_constants(add_set));
            // Effectiveness: falls back to the main set when this set's raw value is the export default 1 (:506-508).
            let base_effectiveness = match add_set.base_effectiveness {
                Some(v) if v != 1.0 => v,
                _ => main_set.base_effectiveness.unwrap_or(0.0),
            };
            // Per-level: this set's rows are paired with the main set's rows
            // by array position (:521 `skill.baseStatRow[indx]`), stats =
            // paired main row ++ this row (:541-549 tableConcat).
            let add_rows = rows_by_set.get(&add_idx).map_or_default(Vec::as_slice);
            let add_scaling = user_level_scaling(add_set, add_rows);
            let mut levels = Vec::new();
            for (indx, row) in add_rows.iter().enumerate() {
                let Some(gem_level) = row.gem_level.filter(|&l| l > 0).map(|l| l as u32) else {
                    continue;
                };
                let paired = main_rows.get(indx);
                let base_stats = paired.map_or_default(|p| resolve_row_stats(p));
                // Keep the level if filtering makes it empty, so lookup cannot
                // fall back to a lower level with a different authored attack time.
                let had_base_stats = !base_stats.is_empty();
                let mut stats = inherited(base_stats);
                stats.extend(resolve_row_stats(row));
                // Other RemoveStats entries keep their merged-row semantics
                // (e.g. Essence Drain zeroes the inherited hit damage).
                apply_ignored(&mut stats, &add_set.ignored_stats, excluded_attack_time);
                // Multiplier: takes this row's value when its BaseMultiplier
                // != 0 (:533-541, both branches resolve to this row's
                // `/10000+1`; the UseSetAttackMulti column isn't downloaded), otherwise falls back to the paired main-set row.
                let damage_multiplier = if row.base_multiplier.unwrap_or(0) != 0 {
                    raw_multiplier(row)
                } else {
                    paired.map(|p| raw_multiplier(p)).unwrap_or(1.0)
                };
                let per_effectiveness = if add_scaling.is_some() {
                    let mut values =
                        inherited(paired.map_or_default(|p| resolve_row_per_effectiveness(p)));
                    values.extend(resolve_row_per_effectiveness(row));
                    values
                } else {
                    Vec::new()
                };
                if had_base_stats
                    || !stats.is_empty()
                    || (damage_multiplier - 1.0).abs() > f64::EPSILON
                {
                    levels.push(SkillStatSetLevel {
                        gem_level,
                        damage_multiplier,
                        stats,
                        per_effectiveness,
                    });
                }
            }
            levels.sort_by_key(|l| l.gem_level);
            let mut additional = StatSetDef {
                set_id: add_set.id.clone(),
                label: labels[add_idx].clone(),
                vendor_set_index: None,
                base_effectiveness,
                user_level_scaling: add_scaling,
                constant_stats,
                skill_attack_speed_more: None,
                dot_flags: Default::default(),
                explode_corpse: false,
                implicit_stats: resolve_implicit(&main_implicit, add_set),
                levels,
            };
            if let Some(&milliseconds) = added_attack_time {
                project_added_attack_time(
                    &mut additional,
                    milliseconds,
                    excluded_attack_time.is_some(),
                );
            }
            def_sets.push(additional);
        }

        // All sets are empty (no constants, no level rows, no valueless stats) -> skip this effect.
        if def_sets.iter().all(|s| {
            s.levels.is_empty() && s.constant_stats.is_empty() && s.implicit_stats.is_empty()
        }) {
            continue;
        }
        out.push(SkillStatSetDef {
            effect_id: link.id.clone(),
            sets: def_sets,
        });
    }
    out.sort_by(|a, b| a.effect_id.cmp(&b.effect_id));

    Ok(StatSetsBundle { sets: out })
}

fn project_added_attack_time(output: &mut StatSetDef, milliseconds: i32, ignored: bool) {
    // The effect-level value applies to each use. A stat set can opt out of
    // it (e.g. Sunder's Shockwave) or supply the named stat itself.
    let explicit = output
        .implicit_stats
        .iter()
        .any(|id| id == ADDED_ATTACK_TIME_STAT)
        || output
            .constant_stats
            .iter()
            .chain(output.levels.iter().flat_map(|level| &level.stats))
            .any(|stat| stat.stat == ADDED_ATTACK_TIME_STAT);
    if !ignored && !explicit {
        output.constant_stats.push(SkillDamageStat {
            stat: ADDED_ATTACK_TIME_STAT.into(),
            value: f64::from(milliseconds),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use std::fs;
    use std::path::PathBuf;

    fn tables(name: &str, files: &[(&str, Value)]) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("pobr-stat-sets-{}-{name}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        for (file, value) in files {
            fs::write(dir.join(file), serde_json::to_vec(value).unwrap()).unwrap();
        }
        dir
    }

    fn label_tables(name: &str, mut sets: Value, labels: Option<Value>) -> PathBuf {
        for set in sets.as_array_mut().unwrap() {
            set["ImplicitStats"] = json!([0]);
        }
        let mut files = vec![
            ("Stats.json", json!([{"_index": 0, "Id": "is_area_damage"}])),
            ("GrantedEffectStatSets.json", sets),
            (
                "GrantedEffects.json",
                json!([{"Id": "ExamplePlayer", "StatSet": 0, "AdditionalStatSets": [1, 2]}]),
            ),
            ("GrantedEffectStatSetsPerLevel.json", json!([])),
        ];
        if let Some(labels) = labels {
            files.push(("GrantedEffectLabels.json", labels));
        }
        tables(name, &files)
    }

    #[test]
    fn added_attack_time_follows_stat_set_inheritance_without_overriding_authored_stats() {
        let dir = tables(
            "added-attack-time",
            &[
                (
                    "Stats.json",
                    json!([{"_index":0,"Id":ADDED_ATTACK_TIME_STAT}]),
                ),
                (
                    "GrantedEffects.json",
                    json!([
                        {"Id":"ExampleAttack","StatSet":0,"AdditionalStatSets":[1,2,3,4]},
                        {"Id":"OtherAttack","StatSet":0}
                    ]),
                ),
                (
                    "GrantedEffectStatSets.json",
                    json!([
                        {"Id":"Main"},
                        {"Id":"Inherited"},
                        {"Id":"SecondaryHit","IgnoredStats":[0]},
                        {"Id":"AuthoredConstant","ConstantStats":[0],"ConstantStatsValues":[250]},
                        {"Id":"AuthoredLevel"}
                    ]),
                ),
                (
                    "GrantedEffectStatSetsPerLevel.json",
                    json!([
                        {"StatSet":0,"GemLevel":1,"BaseMultiplier":1000},
                        {"StatSet":1,"GemLevel":1,"BaseMultiplier":1000},
                        {"StatSet":2,"GemLevel":1,"BaseMultiplier":1000},
                        {"StatSet":4,"GemLevel":1,"AdditionalStats":[0],"AdditionalStatsValues":[500]}
                    ]),
                ),
            ],
        );
        let times = BTreeMap::from([("ExampleAttack", 700)]);
        let bundle = adapt_stat_sets_from(dir.as_path(), Some(&times)).unwrap();
        let sets = &bundle.sets[0].sets;
        let matching_values = |set: &StatSetDef| {
            set.constant_stats
                .iter()
                .chain(set.levels.iter().flat_map(|level| &level.stats))
                .filter(|stat| stat.stat == ADDED_ATTACK_TIME_STAT)
                .map(|stat| stat.value)
                .collect::<Vec<_>>()
        };
        assert_eq!(matching_values(&sets[0]), [700.0]);
        assert_eq!(matching_values(&sets[1]), [700.0]);
        assert!(matching_values(&sets[2]).is_empty());
        assert_eq!(matching_values(&sets[3]), [250.0]);
        assert_eq!(matching_values(&sets[4]), [500.0]);
        assert!(matching_values(&bundle.sets[1].sets[0]).is_empty());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn ignored_added_attack_time_removes_inherited_values_and_keeps_child_values() {
        let dir = tables(
            "ignored-added-attack-time",
            &[
                (
                    "Stats.json",
                    json!([
                        {"_index":0,"Id":ADDED_ATTACK_TIME_STAT},
                        {"_index":1,"Id":"physical_damage_+%"},
                        {"_index":2,"Id":"spell_minimum_base_fire_damage"}
                    ]),
                ),
                (
                    "GrantedEffects.json",
                    json!([{"Id":"ExampleAttack","StatSet":0,"AdditionalStatSets":[1,2,3]}]),
                ),
                (
                    "GrantedEffectStatSets.json",
                    json!([
                        {"Id":"Main","ConstantStats":[0,1],"ConstantStatsValues":[250,20]},
                        {"Id":"Excluded","IgnoredStats":[0,2]},
                        {"Id":"Replacement","IgnoredStats":[0],"ConstantStats":[0],"ConstantStatsValues":[150]},
                        {"Id":"Inherited"}
                    ]),
                ),
                (
                    "GrantedEffectStatSetsPerLevel.json",
                    json!([
                        {"StatSet":0,"GemLevel":1,"BaseMultiplier":1000,"FloatStats":[0],
                         "BaseResolvedValues":[300],"FloatStatsValues":[30],"AdditionalStats":[2],"AdditionalStatsValues":[12]},
                        {"StatSet":0,"GemLevel":2,"AdditionalStats":[0],"AdditionalStatsValues":[350]},
                        {"StatSet":1,"GemLevel":1,"AdditionalStats":[2],"AdditionalStatsValues":[5]},
                        {"StatSet":2,"GemLevel":1,"FloatStats":[0],"BaseResolvedValues":[450],"FloatStatsValues":[45]},
                        {"StatSet":2,"GemLevel":2},
                        {"StatSet":2,"GemLevel":3,"AdditionalStats":[0],"AdditionalStatsValues":[500]},
                        {"StatSet":3,"GemLevel":1}
                    ]),
                ),
            ],
        );
        let times = BTreeMap::from([("ExampleAttack", 700)]);
        let bundle = adapt_stat_sets_from(dir.as_path(), Some(&times)).unwrap();
        let sets = &bundle.sets[0].sets;
        let values = |stats: &[SkillDamageStat], id| {
            stats
                .iter()
                .filter(|stat| stat.stat == id)
                .map(|stat| stat.value)
                .collect::<Vec<_>>()
        };

        for set in [&sets[0], &sets[3]] {
            assert_eq!(values(&set.constant_stats, ADDED_ATTACK_TIME_STAT), [250.0]);
            assert_eq!(
                values(&set.levels[0].stats, ADDED_ATTACK_TIME_STAT),
                [300.0]
            );
            assert_eq!(
                values(&set.levels[0].per_effectiveness, ADDED_ATTACK_TIME_STAT),
                [30.0]
            );
        }
        let excluded = &sets[1];
        assert!(values(&excluded.constant_stats, ADDED_ATTACK_TIME_STAT).is_empty());
        assert!(values(&excluded.levels[0].stats, ADDED_ATTACK_TIME_STAT).is_empty());
        assert!(
            values(
                &excluded.levels[0].per_effectiveness,
                ADDED_ATTACK_TIME_STAT
            )
            .is_empty()
        );
        assert_eq!(
            values(&excluded.constant_stats, "physical_damage_+%"),
            [20.0]
        );
        assert_eq!(
            values(&excluded.levels[0].stats, "spell_minimum_base_fire_damage"),
            [0.0, 5.0]
        );
        assert_eq!(excluded.levels[0].damage_multiplier, 1.1);

        let replacement = &sets[2];
        assert_eq!(
            values(&replacement.constant_stats, ADDED_ATTACK_TIME_STAT),
            [150.0]
        );
        assert_eq!(
            values(&replacement.levels[0].stats, ADDED_ATTACK_TIME_STAT),
            [450.0]
        );
        assert_eq!(
            values(
                &replacement.levels[0].per_effectiveness,
                ADDED_ATTACK_TIME_STAT
            ),
            [45.0]
        );
        assert_eq!(replacement.levels[1].gem_level, 2);
        assert!(replacement.levels[1].stats.is_empty());
        assert_eq!(
            values(&replacement.levels[2].stats, ADDED_ATTACK_TIME_STAT),
            [500.0]
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn labels_follow_foreign_keys_without_changing_set_identity_or_order() {
        let dir = label_tables(
            "labels",
            json!([
                {"Id": "Primary", "Label": 7},
                {"Id": "Alternate", "Label": 2},
                {"Id": "Unlabelled", "Label": 8}
            ]),
            Some(json!([
                {"_index": 2, "Id": "AlternateLabel", "Text": "Alternate form"},
                {"_index": 8, "Id": "EmptyLabel", "Text": ""},
                {"_index": 7, "Id": "PrimaryLabel", "Text": "Primary form"}
            ])),
        );
        let bundle = adapt_stat_sets_from(dir.as_path(), None).unwrap();
        let sets = &bundle.sets[0].sets;
        assert_eq!(bundle.sets[0].effect_id, "ExamplePlayer");
        assert_eq!(
            sets.iter()
                .map(|set| set.set_id.as_str())
                .collect::<Vec<_>>(),
            ["Primary", "Alternate", "Unlabelled"]
        );
        assert_eq!(sets[0].label.as_deref(), Some("Primary form"));
        assert_eq!(sets[1].label.as_deref(), Some("Alternate form"));
        assert_eq!(sets[2].label, None);
        assert!(sets.iter().all(|set| set.vendor_set_index.is_none()));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn absent_labels_keep_older_table_snapshots_readable() {
        let dir = label_tables(
            "labels-absent",
            json!([
                {"Id": "Primary"},
                {"Id": "Alternate", "Label": null},
                {"Id": "Unlabelled", "Label": -1}
            ]),
            None,
        );
        let bundle = adapt_stat_sets_from(dir.as_path(), None).unwrap();
        assert!(bundle.sets[0].sets.iter().all(|set| set.label.is_none()));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn referenced_labels_require_a_unique_resolvable_table_row() {
        for (name, labels, expected) in [
            ("missing", None, "GrantedEffectLabels.json"),
            ("dangling", Some(json!([])), "Primary: dangling Label 7"),
            (
                "duplicate",
                Some(json!([
                    {"_index": 7, "Text": "First"},
                    {"_index": 7, "Text": "Second"}
                ])),
                "duplicate row index 7",
            ),
        ] {
            let dir = label_tables(
                &format!("labels-{name}"),
                json!([{"Id": "Primary", "Label": 7}]),
                labels,
            );
            let error = adapt_stat_sets_from(dir.as_path(), None)
                .err()
                .expect("invalid label input must fail");
            assert!(error.contains(expected), "{name}: {error}");
            fs::remove_dir_all(dir).unwrap();
        }
    }

    /// The valueless stats of a set: an additional set has the main set's
    /// and its own, less those it ignores; a stat it both ignores and
    /// declares stays, once. An effect with nothing but valueless stats is
    /// written, and a level's own valueless stats are on at that level.
    #[test]
    fn a_set_has_the_valueless_stats_of_the_main_set_and_its_own() {
        let dir = tables(
            "implicit",
            &[
                (
                    "Stats.json",
                    json!([
                        {"_index": 0, "Id": "base_is_projectile"},
                        {"_index": 1, "Id": "is_area_damage"},
                        {"_index": 2, "Id": "spell_minimum_base_fire_damage"},
                        {"_index": 3, "Id": "flag_at_this_level"}
                    ]),
                ),
                (
                    "GrantedEffectStatSets.json",
                    json!([
                        {"Id": "Bolt", "ImplicitStats": [0]},
                        {"Id": "Explosion", "ImplicitStats": [1, 1]},
                        {"Id": "Burning", "IgnoredStats": [0]},
                        {"Id": "Again", "ImplicitStats": [0], "IgnoredStats": [0]},
                        {"Id": "Marks", "ImplicitStats": [1]}
                    ]),
                ),
                (
                    "GrantedEffects.json",
                    json!([
                        {"Id": "FireboltPlayer", "StatSet": 0, "AdditionalStatSets": [1, 2, 3]},
                        {"Id": "MarksOnlyPlayer", "StatSet": 4}
                    ]),
                ),
                (
                    "GrantedEffectStatSetsPerLevel.json",
                    json!([
                        {"StatSet": 0, "GemLevel": 1, "FloatStats": [2], "BaseResolvedValues": [8],
                         "AdditionalFlags": [3]}
                    ]),
                ),
            ],
        );
        let bundle = adapt_stat_sets_from(dir.as_path(), None).unwrap();
        let implicit = |effect: &str| -> Vec<Vec<String>> {
            let def = bundle
                .sets
                .iter()
                .find(|def| def.effect_id == effect)
                .unwrap();
            def.sets
                .iter()
                .map(|set| set.implicit_stats.clone())
                .collect()
        };
        assert_eq!(
            implicit("FireboltPlayer"),
            [
                vec!["base_is_projectile"],
                vec!["base_is_projectile", "is_area_damage"],
                vec![],
                vec!["base_is_projectile"],
            ]
        );
        assert_eq!(implicit("MarksOnlyPlayer"), [vec!["is_area_damage"]]);
        let bolt = &bundle.sets[0].sets[0];
        let flag = bolt.levels[0]
            .stats
            .iter()
            .find(|stat| stat.stat == "flag_at_this_level")
            .expect("the level's valueless stat");
        assert_eq!(flag.value, 1.0);
    }
}
