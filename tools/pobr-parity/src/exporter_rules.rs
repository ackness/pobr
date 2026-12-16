//! Offline PoB2 exporter-coverage metadata, rule detection, and `BuildData`
//! pruning.
//!
//! Production crates (`pobr-data`, `pobr-core`, `pobr-build`) carry no
//! exporter-coverage fields or reference-basis rule filters. This module owns
//! the complete offline classification:
//! 1. `special_mods.json` `"exporter"` annotations (`absent` / `differs` / `same`),
//!    loaded directly from `data/overlay-common/special_mods.json` +
//!    `<data_dir>/overlay/special_mods.json` (+ `generated/special_{derived,vendor}.json`).
//! 2. `dodge_roll_distance` (built-in parser rule in `mod_parser/engine.rs`).
//! 3. PoBR-owned `skill_stats` rules that PoB2's exporter lacks (`absent`).
//! 4. The 3 `combo_generation:<stat>` rules (`absent`), preserving
//!    `Multiplier:ComboStacksMax` via a synthetic stat-map alias when
//!    `combo_generation:skill_maximum_number_of_combo_stacks` is disabled.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use pobr_build::BuildData;
use pobr_calc::{ModDb, ModValue, Modifier};
use pobr_data::catalog::parser_rules::{ModParserRulesDoc, SpecialTemplateDef};
use pobr_data::catalog::stat_map::{SkillStatMapDef, StatMapEntry, StatMapMod};
use pobr_data::catalog::weapon_types::WeaponTypeTable;
use pobr_gamedata::{GameData, LoadError};
use pobr_rules::parse::mod_parser::{CompiledParserRules, ParseStatus, parse_mod_engine};
use pobr_rules::rules::stat_map_engine::StatMapCatalog;
use pobr_rules::session::CalculationSession;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Rule ID for the built-in dodge roll distance parser rule.
pub const DODGE_ROLL_DISTANCE_RULE_ID: &str = "dodge_roll_distance";

/// Game source text for `dodge_roll_distance`.
const DODGE_ROLL_DISTANCE_GAME_SOURCE: &str =
    "dodge_roll_base_travel_distance; dodge_roll_travel_distance_*";

/// Synthetic `special_mods` pattern that preempts `parse_dodge_roll_distance`
/// as an `S0` no-op when `dodge_roll_distance` is disabled on reference basis.
const DODGE_ROLL_SUPPRESS_PATTERN: &str = r"^[+-]\d+(?:\.\d+)? metres? to dodge roll distance(?: while surrounded| if you(?:'ve| have| haven't| have not) dodge rolled recently)?$";

/// Synthetic stat id substituted for `skill_maximum_number_of_combo_stacks`
/// when `combo_generation:skill_maximum_number_of_combo_stacks` is disabled:
/// maps only to `Multiplier:ComboStacksMax BASE`, omitting `ComboMaximum`.
const SYNTHETIC_COMBO_STACKS_MAX_STAT: &str = "__pobr_parity_combo_stacks_max_only";

/// PoBR-owned `skill_stats` rules that the PoB2 exporter lacks.
pub const ABSENT_SKILL_STATS: &[&str] = &[
    "base_spell_mana_cost_efficiency_+%",
    "active_skill_damaging_ailment_effect_+%_final",
    "base_skill_buff_banner_attack_speed_+%_to_apply",
    "armour_break_physical_damage_%_dealt_as_armour_break",
    "armour_break_fire_damage_%_dealt_as_armour_break",
    "chaos_damage_%_dealt_as_armour_break",
    "armour_break_damage_%_dealt_as_armour_break",
    "support_increased_armour_break_armour_break_amount_+%_final",
    "base_chance_to_daze_%",
    "maim_on_hit_%",
    "global_maim_on_hit",
    "attacks_chance_to_blind_on_hit_%",
    "cannot_daze",
    "cannot_inflict_maim",
    "cannot_inflict_blind",
    "curse_delay_duration_ms",
    "chance_%_to_create_additional_remnant",
    "pin_almost_pinned_enemies",
    "pin_duration_+%",
    "support_pin_pin_duration_+%_final",
    "support_ancestral_call_damage_+%_final",
    "ancestral_cry_empowered_attacks_strike_X_additional_enemies",
    "ancestral_cry_non_skill_physical_to_fire_convert_%",
    "gem_quality_ancestral_cry_global_fire_damage_granted_+%_final",
    "cast_on_dodge_dodge_roll_distance_granted_+",
    "active_skill_aftershock_damage_+%_final",
    "number_of_dual_cascade_aftershocks",
    "aftershock_damage_+%_final_from_support_dual_cascade_aftershocks",
    "aftershock_area_of_effect_+%_final_from_support_dual_cascade_aftershocks",
    "support_dual_cascade_aftershocks_attack_speed_+%_final",
];

/// The 3 `combo_generation:<stat>` rules that the PoB2 exporter lacks:
/// `(rule_id, stat_id, modifier_name)`.
pub const ABSENT_COMBO_STATS: &[(&str, &str, &str)] = &[
    (
        "combo_generation:skill_maximum_number_of_combo_stacks",
        "skill_maximum_number_of_combo_stacks",
        pobr_calc::calc::combo::MAXIMUM,
    ),
    (
        "combo_generation:support_combo_finisher_required_number_of_combo_stacks",
        "support_combo_finisher_required_number_of_combo_stacks",
        pobr_calc::calc::combo::FINISHER_REQUIRED,
    ),
    (
        "combo_generation:active_skill_required_number_of_combo_stacks",
        "active_skill_required_number_of_combo_stacks",
        pobr_calc::calc::combo::REQUIRED,
    ),
];

/// How the reference exporter (PoB2) covers a PoBR rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExporterCoverage {
    /// Both sides model the rule the same way.
    #[default]
    Same,
    /// PoBR models the rule from game data; the reference exporter lacks it.
    /// Excluded on reference basis.
    Absent,
    /// Both sides model the rule, but differently. Kept enabled in both modes.
    Differs,
}

impl ExporterCoverage {
    pub const fn is_same(self) -> bool {
        matches!(self, Self::Same)
    }
}

/// Offline provenance for a non-`same` rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExporterRule {
    pub id: String,
    pub exporter: ExporterCoverage,
    pub game_source: String,
}

/// Errors while loading or compiling offline parity rules.
#[derive(Debug, Error)]
pub enum ExporterRuleError {
    #[error("game data load error: {0}")]
    GameData(#[from] LoadError),
    #[error("build data load error: {0}")]
    BuildData(#[from] pobr_build::BuildError),
    #[error("failed reading `{path}`: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("failed parsing `{path}`: {source}")]
    Json {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
    #[error("invalid special_mods exporter annotation for `{entry_id}`: {reason}")]
    InvalidAnnotation { entry_id: String, reason: String },
    #[error("parser rule compilation failed: {0}")]
    Compile(String),
}

#[derive(Debug, Deserialize)]
struct RawSpecialModsFile {
    #[serde(default)]
    entries: Vec<RawSpecialModEntry>,
}

#[derive(Debug, Clone, Deserialize)]
struct RawSpecialModEntry {
    id: String,
    #[serde(default)]
    exporter: ExporterCoverage,
    #[serde(default)]
    game_source: Option<String>,
}

fn read_raw_special_file(
    path: &Path,
    patch_root: Option<&Path>,
) -> Result<Option<Vec<RawSpecialModEntry>>, ExporterRuleError> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(source) => {
            return Err(ExporterRuleError::Io {
                path: path.to_path_buf(),
                source,
            });
        }
    };
    let base_doc: RawSpecialModsFile =
        serde_json::from_slice(&bytes).map_err(|source| ExporterRuleError::Json {
            path: path.to_path_buf(),
            source,
        })?;
    if let Some(data_dir) = patch_root
        && let Ok(rel) = path.strip_prefix(data_dir)
    {
        let patch_path = data_dir.join("patch").join(rel);
        match std::fs::read(&patch_path) {
            Ok(patch_bytes) => {
                let base_val: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|source| ExporterRuleError::Json {
                        path: path.to_path_buf(),
                        source,
                    })?;
                let patch_val: serde_json::Value =
                    serde_json::from_slice(&patch_bytes).map_err(|source| {
                        ExporterRuleError::Json {
                            path: patch_path.clone(),
                            source,
                        }
                    })?;
                let merged = pobr_gamedata::merge(base_val, patch_val).map_err(|err| {
                    ExporterRuleError::GameData(LoadError::Overlay {
                        path: patch_path.clone(),
                        message: err.to_string(),
                    })
                })?;
                let doc: RawSpecialModsFile =
                    serde_json::from_value(merged).map_err(|source| ExporterRuleError::Json {
                        path: patch_path,
                        source,
                    })?;
                return Ok(Some(doc.entries));
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(source) => {
                return Err(ExporterRuleError::Io {
                    path: patch_path,
                    source,
                });
            }
        }
    }
    Ok(Some(base_doc.entries))
}

/// Loads merged `special_mods` exporter annotations from the same layers as
/// `GameData::load_ruleset()`, validating every non-`same` annotation.
pub fn load_special_mod_exporter_rules(
    data_dir: &Path,
) -> Result<BTreeMap<String, ExporterRule>, ExporterRuleError> {
    let common_path = data_dir
        .parent()
        .map(|parent| parent.join("overlay-common/special_mods.json"));
    let version_path = data_dir.join("overlay/special_mods.json");
    let derived_path = data_dir.join("generated/special_derived.json");
    let vendor_path = data_dir.join("generated/special_vendor.json");

    let common = match common_path {
        Some(path) => read_raw_special_file(&path, None)?,
        None => None,
    };
    let version = read_raw_special_file(&version_path, Some(data_dir))?;
    let mut merged: Vec<RawSpecialModEntry> = match (common, version) {
        (None, None) => Vec::new(),
        (Some(entries), None) | (None, Some(entries)) => entries,
        (Some(mut common), Some(version)) => {
            let mut by_id: HashMap<String, usize> = common
                .iter()
                .enumerate()
                .map(|(i, e)| (e.id.clone(), i))
                .collect();
            for entry in version {
                if let Some(&idx) = by_id.get(&entry.id) {
                    common[idx] = entry;
                } else {
                    by_id.insert(entry.id.clone(), common.len());
                    common.push(entry);
                }
            }
            common
        }
    };
    if let Some(derived) = read_raw_special_file(&derived_path, Some(data_dir))? {
        merged.extend(derived);
    }
    if let Some(vendor) = read_raw_special_file(&vendor_path, Some(data_dir))? {
        merged.extend(vendor);
    }

    validate_raw_entries(&merged)?;

    let mut rules = BTreeMap::new();
    for entry in merged {
        if !entry.exporter.is_same() {
            rules.insert(
                entry.id.clone(),
                ExporterRule {
                    id: entry.id,
                    exporter: entry.exporter,
                    game_source: entry.game_source.unwrap_or_default(),
                },
            );
        }
    }
    Ok(rules)
}

fn validate_raw_entries(entries: &[RawSpecialModEntry]) -> Result<(), ExporterRuleError> {
    for entry in entries {
        if entry.id.starts_with("vnd_") && !entry.exporter.is_same() {
            return Err(ExporterRuleError::InvalidAnnotation {
                entry_id: entry.id.clone(),
                reason: "vnd_* entry must keep default exporter=same".to_string(),
            });
        }
        if !entry.exporter.is_same()
            && entry
                .game_source
                .as_deref()
                .is_none_or(|src| src.trim().is_empty())
        {
            return Err(ExporterRuleError::InvalidAnnotation {
                entry_id: entry.id.clone(),
                reason: "non-same exporter entry requires a non-empty game_source".to_string(),
            });
        }
    }
    Ok(())
}

/// Validates a standalone `special_mods.json` file's exporter annotations.
pub fn validate_special_mods_exporter_file(path: &Path) -> Result<usize, ExporterRuleError> {
    let entries = read_raw_special_file(path, None)?.unwrap_or_default();
    validate_raw_entries(&entries)?;
    Ok(entries.iter().filter(|e| !e.exporter.is_same()).count())
}

/// Offline parity bundle for a data version directory: full `BuildData`,
/// reference-basis pruned `BuildData` (all `absent` rules disabled), and a
/// cache of single-rule re-enabled parser rule sets for `exporter_rule_impacts`.
pub struct ParityData {
    fresh_guard: bool,
    data_dir: PathBuf,
    full_data: BuildData,
    reference_data: BuildData,
    special_exporter_rules: BTreeMap<String, ExporterRule>,
    all_absent_ids: BTreeSet<String>,
    mod_parser_rules: Option<ModParserRulesDoc>,
    raw_special_entries: Vec<SpecialTemplateDef>,
    raw_special_vendor_start: usize,
    weapon_types: WeaponTypeTable,
    base_stat_map_def: Option<SkillStatMapDef>,
    /// Cache: `rule_id -> CompiledParserRules` where all absent rules EXCEPT
    /// `rule_id` are suppressed.
    single_rule_parser_cache: Mutex<HashMap<String, Arc<CompiledParserRules>>>,
}

impl ParityData {
    /// Loads full + reference-pruned data for `data_dir`.
    pub fn load(data_dir: &Path) -> Result<Self, ExporterRuleError> {
        Self::load_for_comparison(data_dir, false)
    }

    /// The same game patch can be exported with or without active Guard.
    /// Keep the optional comparison independent of the default cached data.
    pub fn for_comparison(
        data_dir: &Path,
        fresh_guard: bool,
    ) -> Result<Arc<Self>, ExporterRuleError> {
        if fresh_guard {
            Ok(Arc::new(Self::load_for_comparison(data_dir, true)?))
        } else {
            cached_parity_data(data_dir)
        }
    }

    pub fn reference_options(
        &self,
        options: pobr_build::DataOrchestratorOptions,
    ) -> pobr_build::DataOrchestratorOptions {
        let mut reference = crate::basis::on_reference_basis(options);
        reference.fresh_flask_guard = self.fresh_guard;
        reference
    }

    fn load_for_comparison(data_dir: &Path, fresh_guard: bool) -> Result<Self, ExporterRuleError> {
        let game = GameData::new(data_dir);
        let full_data = BuildData::load(&game)?;
        let mut special_exporter_rules = load_special_mod_exporter_rules(data_dir)?;
        // The 1.0 oracle (0.26.0, ModParser and CalcPerform.addFlaskGuard)
        // recognises all three grants. The packaged annotations predate it.
        // Keep the rules for comparison even when recovery or timing differs.
        let fresh_guard = fresh_guard && full_data.constants.poe_1_0_enemy_rules;
        if fresh_guard {
            for id in [
                "charm_guard",
                "mana_flask_grants_guard_on_use",
                "life_flask_grants_guard_on_use",
            ] {
                if let Some(rule) = special_exporter_rules.get_mut(id)
                    && rule.exporter == ExporterCoverage::Absent
                {
                    rule.exporter = ExporterCoverage::Differs;
                }
            }
        }
        let ruleset = game.load_ruleset()?;
        let mod_parser_rules = game.mod_parser_rules()?;
        let raw_special_vendor_start = ruleset.special_vendor_start;
        let raw_special_entries = ruleset.special_mods.unwrap_or_default();
        let weapon_types = ruleset.weapon_types.unwrap_or_default();
        let base_stat_map_def = game.skill_stat_map()?;

        let mut all_absent_ids = BTreeSet::new();
        for rule in special_exporter_rules.values() {
            if rule.exporter == ExporterCoverage::Absent {
                all_absent_ids.insert(rule.id.clone());
            }
        }
        all_absent_ids.insert(DODGE_ROLL_DISTANCE_RULE_ID.to_string());
        for &stat in ABSENT_SKILL_STATS {
            all_absent_ids.insert(stat.to_string());
        }
        for &(rule_id, _, _) in ABSENT_COMBO_STATS {
            all_absent_ids.insert(rule_id.to_string());
        }

        let reference_data = build_pruned_data(
            &full_data,
            &all_absent_ids,
            mod_parser_rules.as_ref(),
            raw_special_entries.split_at(raw_special_vendor_start),
            &weapon_types,
            base_stat_map_def.as_ref(),
            None,
        )?;

        Ok(Self {
            fresh_guard,
            data_dir: data_dir.to_path_buf(),
            full_data,
            reference_data,
            special_exporter_rules,
            all_absent_ids,
            mod_parser_rules,
            raw_special_entries,
            raw_special_vendor_start,
            weapon_types,
            base_stat_map_def,
            single_rule_parser_cache: Mutex::new(HashMap::new()),
        })
    }

    /// Whether fresh flask/charm Guard comparison is active (gated by 1.0 enemy rules).
    pub const fn fresh_guard(&self) -> bool {
        self.fresh_guard
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    /// Full native `BuildData` (all game rules enabled).
    pub fn full_data(&self) -> &BuildData {
        &self.full_data
    }

    /// Reference-basis `BuildData` (all `absent` rules pruned offline).
    pub fn reference_data(&self) -> &BuildData {
        &self.reference_data
    }

    /// Non-`same` `special_mods` rules indexed by `id`.
    pub fn special_exporter_rules(&self) -> &BTreeMap<String, ExporterRule> {
        &self.special_exporter_rules
    }

    /// Builds a `BuildData` with every `absent` rule suppressed EXCEPT
    /// `enabled_rule_id`, used by `exporter_rule_impacts` to measure the
    /// isolated effect of one rule.
    pub fn data_with_only_rule_enabled(
        &self,
        enabled_rule_id: &str,
    ) -> Result<BuildData, ExporterRuleError> {
        let mut disabled = self.all_absent_ids.clone();
        disabled.remove(enabled_rule_id);

        let is_parser_rule = enabled_rule_id == DODGE_ROLL_DISTANCE_RULE_ID
            || self.special_exporter_rules.contains_key(enabled_rule_id);

        let cached_parser = if is_parser_rule {
            let guard = self.single_rule_parser_cache.lock().unwrap();
            guard.get(enabled_rule_id).cloned()
        } else {
            self.reference_data.parser_rules.clone()
        };

        let pruned = build_pruned_data(
            &self.full_data,
            &disabled,
            self.mod_parser_rules.as_ref(),
            self.raw_special_entries
                .split_at(self.raw_special_vendor_start),
            &self.weapon_types,
            self.base_stat_map_def.as_ref(),
            cached_parser,
        )?;

        if is_parser_rule && let Some(compiled) = &pruned.parser_rules {
            let mut guard = self.single_rule_parser_cache.lock().unwrap();
            guard
                .entry(enabled_rule_id.to_string())
                .or_insert_with(|| compiled.clone());
        }
        Ok(pruned)
    }

    /// Detects every distinct non-`same` rule that produced at least one
    /// modifier in `session` (which must have been calculated with
    /// [`Self::full_data`]), ordered by rule id.
    pub fn detected_exporter_rules(&self, session: &CalculationSession) -> Vec<ExporterRule> {
        let mut found: BTreeMap<String, ExporterRule> = BTreeMap::new();
        let mut text_cache: HashMap<String, Option<ExporterRule>> = HashMap::new();
        let full_rules = self.full_data.parser_rules.as_deref();

        self.scan_mod_db(session.mod_db(), full_rules, &mut text_cache, &mut found);
        self.scan_mod_db(
            session.enemy_mod_db(),
            full_rules,
            &mut text_cache,
            &mut found,
        );
        for minion_db in session.minion_mod_dbs() {
            self.scan_mod_db(minion_db, full_rules, &mut text_cache, &mut found);
        }

        found.into_values().collect()
    }

    fn scan_mod_db(
        &self,
        db: &ModDb,
        full_rules: Option<&CompiledParserRules>,
        text_cache: &mut HashMap<String, Option<ExporterRule>>,
        found: &mut BTreeMap<String, ExporterRule>,
    ) {
        for modifier in db.iter_mods() {
            self.scan_modifier(modifier, full_rules, text_cache, found);
        }
    }

    fn scan_modifier(
        &self,
        modifier: &Modifier,
        full_rules: Option<&CompiledParserRules>,
        text_cache: &mut HashMap<String, Option<ExporterRule>>,
        found: &mut BTreeMap<String, ExporterRule>,
    ) {
        // 1. Combo generation rules (identified by exact modifier name).
        for &(rule_id, stat_id, mod_name) in ABSENT_COMBO_STATS {
            if modifier.name.as_str() == mod_name {
                found
                    .entry(rule_id.to_string())
                    .or_insert_with(|| ExporterRule {
                        id: rule_id.to_string(),
                        exporter: ExporterCoverage::Absent,
                        game_source: stat_id.to_string(),
                    });
            }
        }

        // 2. Skill-stat rules (identified from ModifierSource source_id / parent_source_id).
        if let Some(origin) = &modifier.origin {
            check_skill_stat_source_id(&origin.source_id.id, found);
            if let Some(parent) = &origin.parent_source_id {
                check_skill_stat_source_id(&parent.id, found);
            }
        }

        // 3. Text-parsed rules (`special_mods` + `dodge_roll_distance`).
        // Container modifiers holding NestedMods carry the item's base name as
        // `source`; check their nested modifiers directly instead.
        if let ModValue::NestedMods(nested) = &modifier.value {
            for child in nested {
                self.scan_modifier(child, full_rules, text_cache, found);
            }
            return;
        }

        if let Some(rules) = full_rules {
            let raw_text = modifier
                .origin
                .as_ref()
                .and_then(|origin| origin.raw_text.as_deref());
            let source_text = modifier.source.as_deref();
            for candidate in [raw_text, source_text].into_iter().flatten() {
                if candidate.is_empty() {
                    continue;
                }
                if let Some(rule) = self.classify_text_line(candidate, rules, text_cache) {
                    found.entry(rule.id.clone()).or_insert(rule);
                    break;
                }
            }
        }
    }

    fn classify_text_line(
        &self,
        text: &str,
        rules: &CompiledParserRules,
        cache: &mut HashMap<String, Option<ExporterRule>>,
    ) -> Option<ExporterRule> {
        if let Some(cached) = cache.get(text) {
            return cached.clone();
        }
        let outcome = parse_mod_engine(text, rules);
        let result = if let Some(entry_id) = outcome
            .special_meta
            .as_ref()
            .map(|meta| meta.entry_id.as_str())
        {
            self.special_exporter_rules.get(entry_id).cloned()
        } else if outcome.status == ParseStatus::Parsed
            && outcome
                .mods
                .iter()
                .any(|m| m.name.as_str() == pobr_calc::calc::energy::DODGE_ROLL_DISTANCE)
        {
            Some(ExporterRule {
                id: DODGE_ROLL_DISTANCE_RULE_ID.to_string(),
                exporter: ExporterCoverage::Absent,
                game_source: DODGE_ROLL_DISTANCE_GAME_SOURCE.to_string(),
            })
        } else {
            None
        };
        cache.insert(text.to_string(), result.clone());
        result
    }
}

fn check_skill_stat_source_id(source_id: &str, found: &mut BTreeMap<String, ExporterRule>) {
    let tail = source_id.rsplit('.').next().unwrap_or(source_id);
    if ABSENT_SKILL_STATS.contains(&tail) {
        found
            .entry(tail.to_string())
            .or_insert_with(|| ExporterRule {
                id: tail.to_string(),
                exporter: ExporterCoverage::Absent,
                game_source: tail.to_string(),
            });
    }
}

fn build_pruned_data(
    full_data: &BuildData,
    disabled_ids: &BTreeSet<String>,
    mod_parser_rules: Option<&ModParserRulesDoc>,
    (primary_raw, vendor_raw): (&[SpecialTemplateDef], &[SpecialTemplateDef]),
    weapon_types: &WeaponTypeTable,
    base_stat_map_def: Option<&SkillStatMapDef>,
    reuse_parser_rules: Option<Arc<CompiledParserRules>>,
) -> Result<BuildData, ExporterRuleError> {
    let mut data = full_data.clone();

    // 1. Prune parser rules (special_mods + dodge_roll_distance).
    if let Some(reused) = reuse_parser_rules {
        data.parser_rules = Some(reused);
    } else if let Some(doc) = mod_parser_rules {
        let suppress = |entry: &SpecialTemplateDef| {
            if disabled_ids.contains(&entry.id) {
                let mut suppressed = entry.clone();
                suppressed.mods.clear();
                suppressed.handler_id = None;
                suppressed.handler_args.clear();
                suppressed.enums.clear();
                suppressed.batch = "S0".to_string();
                suppressed
            } else {
                entry.clone()
            }
        };
        let mut primary: Vec<SpecialTemplateDef> = primary_raw.iter().map(suppress).collect();
        let vendor: Vec<SpecialTemplateDef> = vendor_raw.iter().map(suppress).collect();

        if disabled_ids.contains(DODGE_ROLL_DISTANCE_RULE_ID) {
            primary.push(SpecialTemplateDef {
                id: "__pobr_parity_suppress_dodge_roll_distance".to_string(),
                pattern: DODGE_ROLL_SUPPRESS_PATTERN.to_string(),
                vendor_pattern: None,
                game_source: Some(DODGE_ROLL_DISTANCE_GAME_SOURCE.to_string()),
                mods: Vec::new(),
                handler_id: None,
                handler_args: Vec::new(),
                enums: BTreeMap::new(),
                verified: true,
                batch: "S0".to_string(),
                source_note: Some("pobr-parity offline suppression".to_string()),
                examples: Vec::new(),
            });
        }

        let compiled = CompiledParserRules::compile_for_tables_with_vendor(
            doc,
            &primary,
            &vendor,
            weapon_types,
            data.skill_type_table.clone(),
        )
        .map_err(|e| ExporterRuleError::Compile(format!("{e:?}")))?;
        data.parser_rules = Some(Arc::new(compiled));
    }

    // 2. Prune absent skill_stats and combo_generation stats.
    let disabled_stats: BTreeSet<&str> = ABSENT_SKILL_STATS
        .iter()
        .copied()
        .filter(|stat| disabled_ids.contains(*stat))
        .chain(
            ABSENT_COMBO_STATS
                .iter()
                .filter(|&&(rule_id, stat_id, _)| {
                    stat_id != "skill_maximum_number_of_combo_stacks"
                        && disabled_ids.contains(rule_id)
                })
                .map(|&(_, stat_id, _)| stat_id),
        )
        .collect();

    let replace_combo_max =
        disabled_ids.contains("combo_generation:skill_maximum_number_of_combo_stacks");

    if !disabled_stats.is_empty() || replace_combo_max {
        for stat_set_def in data.skill_stat_sets.values_mut() {
            for set in &mut stat_set_def.sets {
                prune_damage_stats(&mut set.constant_stats, &disabled_stats, replace_combo_max);
                set.implicit_stats
                    .retain(|stat| !disabled_stats.contains(stat.as_str()));
                if replace_combo_max {
                    for stat in &mut set.implicit_stats {
                        if stat == "skill_maximum_number_of_combo_stacks" {
                            *stat = SYNTHETIC_COMBO_STACKS_MAX_STAT.to_string();
                        }
                    }
                }
                for level in &mut set.levels {
                    prune_damage_stats(&mut level.stats, &disabled_stats, replace_combo_max);
                    prune_damage_stats(
                        &mut level.per_effectiveness,
                        &disabled_stats,
                        replace_combo_max,
                    );
                }
            }
        }
        for quality_list in data.gem_quality_stats.values_mut() {
            quality_list.retain(|q| !disabled_stats.contains(q.stat.as_str()));
            if replace_combo_max {
                for q in quality_list.iter_mut() {
                    if q.stat == "skill_maximum_number_of_combo_stacks" {
                        q.stat = SYNTHETIC_COMBO_STACKS_MAX_STAT.to_string();
                    }
                }
            }
        }
    }

    if replace_combo_max && let Some(base_def) = base_stat_map_def {
        let mut def = base_def.clone();
        def.global.insert(
            SYNTHETIC_COMBO_STACKS_MAX_STAT.to_string(),
            StatMapEntry {
                mods: vec![StatMapMod {
                    kind: "mod".to_string(),
                    name: Some("Multiplier:ComboStacksMax".to_string()),
                    mod_type: Some("BASE".to_string()),
                    value: None,
                    flags: Vec::new(),
                    keyword_flags: Vec::new(),
                    tags: Vec::new(),
                    scalar: None,
                    div: None,
                    mult: None,
                    base: None,
                    mods: Vec::new(),
                }],
                ..Default::default()
            },
        );
        data.stat_map_catalog = Some(Arc::new(
            StatMapCatalog::new(def).with_skill_type_table(data.skill_type_table.clone()),
        ));
    }

    Ok(data)
}

fn prune_damage_stats(
    stats: &mut Vec<pobr_data::catalog::SkillDamageStat>,
    disabled_stats: &BTreeSet<&str>,
    replace_combo_max: bool,
) {
    stats.retain(|s| !disabled_stats.contains(s.stat.as_str()));
    if replace_combo_max {
        for s in stats.iter_mut() {
            if s.stat == "skill_maximum_number_of_combo_stacks" {
                s.stat = SYNTHETIC_COMBO_STACKS_MAX_STAT.to_string();
            }
        }
    }
}

/// Process-wide cache of [`ParityData`] keyed by canonical data directory.
pub fn cached_parity_data(data_dir: &Path) -> Result<Arc<ParityData>, ExporterRuleError> {
    static CACHE: std::sync::LazyLock<Mutex<HashMap<PathBuf, Arc<ParityData>>>> =
        std::sync::LazyLock::new(|| Mutex::new(HashMap::new()));
    let key = data_dir
        .canonicalize()
        .unwrap_or_else(|_| data_dir.to_path_buf());
    {
        let guard = CACHE.lock().unwrap();
        if let Some(found) = guard.get(&key) {
            return Ok(found.clone());
        }
    }
    let loaded = Arc::new(ParityData::load(data_dir)?);
    let mut guard = CACHE.lock().unwrap();
    Ok(guard.entry(key).or_insert_with(|| loaded.clone()).clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn current_data_special_mods_exporter_annotations_are_valid() {
        let data_dir = pobr_gamedata::current_data_dir();
        let rules = load_special_mod_exporter_rules(&data_dir).expect("valid exporter metadata");
        assert!(
            !rules.is_empty(),
            "expected non-same exporter rules in overlay-common/special_mods.json"
        );
        for rule in rules.values() {
            assert!(!rule.id.starts_with("vnd_"));
            assert!(!rule.game_source.trim().is_empty());
        }
    }

    #[test]
    fn validation_rejects_missing_game_source_and_vendor_non_same() {
        let missing_source = vec![RawSpecialModEntry {
            id: "custom_rule".into(),
            exporter: ExporterCoverage::Absent,
            game_source: Some("  ".into()),
        }];
        assert!(validate_raw_entries(&missing_source).is_err());

        let vendor_non_same = vec![RawSpecialModEntry {
            id: "vnd_123".into(),
            exporter: ExporterCoverage::Differs,
            game_source: Some("stat_id".into()),
        }];
        assert!(validate_raw_entries(&vendor_non_same).is_err());
    }

    #[test]
    fn load_special_mod_exporter_rules_merges_version_patch_layers() {
        use serde_json::json;

        let tmp =
            std::env::temp_dir().join(format!("pobr-exporter-patch-merge-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let data_dir = tmp.join("1.0.test");
        let write = |rel: &str, value: serde_json::Value| {
            let path = tmp.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, serde_json::to_vec(&value).unwrap()).unwrap();
        };

        write(
            "overlay-common/special_mods.json",
            json!({
                "entries": [
                    { "id": "common_kept", "exporter": "absent", "game_source": "Stats.dat: common" },
                    { "id": "common_reverted", "exporter": "absent", "game_source": "Stats.dat: old" }
                ]
            }),
        );
        write(
            "1.0.test/overlay/special_mods.json",
            json!({
                "entries": [
                    { "id": "version_rule", "exporter": "same" },
                    { "id": "common_reverted", "exporter": "absent", "game_source": "Stats.dat: old" }
                ]
            }),
        );
        write(
            "1.0.test/generated/special_derived.json",
            json!({
                "entries": [
                    { "id": "keystone_test" }
                ]
            }),
        );
        write(
            "1.0.test/generated/special_vendor.json",
            json!({
                "entries": [
                    { "id": "vnd_100" }
                ]
            }),
        );

        // Patch layer marks version & derived rules absent, appends a new patched rule,
        // and reverts `common_reverted` back to `same`.
        write(
            "1.0.test/patch/overlay/special_mods.json",
            json!({
                "entries": [
                    { "id": "version_rule", "exporter": "absent", "game_source": "Stats.dat: patched_version" },
                    { "id": "common_reverted", "exporter": "same" },
                    { "id": "patch_only_rule", "exporter": "differs", "game_source": "Stats.dat: patch_only" }
                ]
            }),
        );
        write(
            "1.0.test/patch/generated/special_derived.json",
            json!({
                "entries": [
                    { "id": "keystone_test", "exporter": "absent", "game_source": "PassiveSkills.dat: keystone_test" }
                ]
            }),
        );
        write(
            "1.0.test/patch/generated/special_vendor.json",
            json!({
                "entries": [
                    { "id": "vnd_100", "exporter": "same" }
                ]
            }),
        );

        let rules = load_special_mod_exporter_rules(&data_dir).expect("patched rules should load");
        assert_eq!(
            rules.keys().map(String::as_str).collect::<Vec<_>>(),
            [
                "common_kept",
                "keystone_test",
                "patch_only_rule",
                "version_rule"
            ]
        );
        assert_eq!(rules["version_rule"].exporter, ExporterCoverage::Absent);
        assert_eq!(
            rules["version_rule"].game_source,
            "Stats.dat: patched_version"
        );
        assert_eq!(rules["patch_only_rule"].exporter, ExporterCoverage::Differs);
        assert_eq!(rules["keystone_test"].exporter, ExporterCoverage::Absent);

        // Patching a vendor rule to non-same must be rejected.
        write(
            "1.0.test/patch/generated/special_vendor.json",
            json!({
                "entries": [
                    { "id": "vnd_100", "exporter": "differs", "game_source": "Stats.dat: bad" }
                ]
            }),
        );
        assert!(matches!(
            load_special_mod_exporter_rules(&data_dir),
            Err(ExporterRuleError::InvalidAnnotation { ref entry_id, .. }) if entry_id == "vnd_100"
        ));

        // Restore valid vendor patch and verify invalid exporter typo in patch is rejected.
        write(
            "1.0.test/patch/generated/special_vendor.json",
            json!({ "entries": [{ "id": "vnd_100", "exporter": "same" }] }),
        );
        write(
            "1.0.test/patch/overlay/special_mods.json",
            json!({
                "entries": [
                    { "id": "version_rule", "exporter": "absnet", "game_source": "Stats.dat: typo" }
                ]
            }),
        );
        assert!(matches!(
            load_special_mod_exporter_rules(&data_dir),
            Err(ExporterRuleError::Json { .. })
        ));

        // Merge type conflict in patch must fail closed.
        write(
            "1.0.test/patch/overlay/special_mods.json",
            json!({ "entries": {} }),
        );
        assert!(matches!(
            load_special_mod_exporter_rules(&data_dir),
            Err(ExporterRuleError::GameData(LoadError::Overlay { .. }))
        ));

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
