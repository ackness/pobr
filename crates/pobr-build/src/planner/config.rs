//! Configuration option visibility, applicability predicates, defaults, and enemy preset inheritance.
//!
//! Mirrors `web/src/lib/configVisibility.ts`, `web/src/lib/configDefaults.ts`,
//! `web/src/lib/configEncounter.ts`, `web/src/lib/configGameRelevance.json`,
//! and `web/src/app/enemy.ts`.

use std::collections::{BTreeMap, BTreeSet};

use pobr_calc::calc::energy::EnergyTriggerTerms;
use pobr_data::catalog::config_def::{ConfigInputType, ConfigOptionDef};
use pobr_data::catalog::enemy_presets::{EnemyPresetsTable, EnemyTierPreset};
use pobr_gamedata::GameData;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::objective::calculate_planner_snapshot;
use crate::BuildData;
use crate::api::ApiError;
use crate::api::config_context::ConfigContext;
use crate::api::request::{CalculateBuildRequest, SocketGroupInput};
use crate::breakdown::MainSkillBreakdown;

/// Engine default enemy tier when `enemy_tier` is unset and no custom `enemyIsBoss` is provided.
pub const ENGINE_DEFAULT_TIER: &str = "pinnacle";

/// Config controls audited as absent from PoE2 gameplay (`web/src/lib/configGameRelevance.json`).
pub const EXCLUDED_GAME_CONFIG_VARS: &[&str] = &[
    "ActiveBrands",
    "ConcPathBypassCD",
    "VigilantStrikeBypassCD",
    "buffFanaticism",
    "conditionConvergence",
    "conditionEnemyUnnerved",
    "conditionInsane",
    "enemySizePreset",
    "multiplierBoltsReloadedPer6Seconds",
    "multiplierCorrosionStackCount",
    "overrideChallengerCharges",
    "useChallengerCharges",
];

/// Config parameters that inherit values from the selected enemy preset rather than catalog examples.
pub const ENEMY_PRESET_PARAMETERS: &[&str] = &[
    "enemyFireResist",
    "enemyColdResist",
    "enemyLightningResist",
    "enemyChaosResist",
    "enemyArmour",
    "enemyEvasion",
    "enemyPhysicalReduction",
    "enemyLevel",
];

/// Meta skills whose energy generation scales with enemy power (`skill_env/triggers.rs`).
const ENEMY_POWER_META_SKILLS: &[&str] = &[
    "MetaCastOnCritPlayer",
    "MetaCastOnFreezePlayer",
    "MetaCastOnIgnitePlayer",
    "MetaCastOnShockPlayer",
];

/// Non-enemy-power trigger sources suppressed from pack-power explanations.
const SUPPRESSED_ENERGY_SOURCES: &[&str] = &["Block", "MinionDeath", "DodgeRoll"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Applicability {
    Applicable,
    NotApplicable,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConfigListOptionSpec {
    pub value: Value,
    #[serde(default)]
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<f64>,
}

/// Flexible config option descriptor compatible with both `ConfigOptionDef` and
/// frontend `ConfigOption` JSON payloads (including scalar defaults and arbitrary visibility keys).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ConfigOptionSpec {
    pub var: String,
    #[serde(default)]
    pub input_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub list_options: Vec<ConfigListOptionSpec>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub visibility: BTreeMap<String, Vec<String>>,
}

fn input_type_str(kind: ConfigInputType) -> &'static str {
    match kind {
        ConfigInputType::Check => "check",
        ConfigInputType::Count => "count",
        ConfigInputType::CountAllowZero => "count_allow_zero",
        ConfigInputType::Integer => "integer",
        ConfigInputType::Float => "float",
        ConfigInputType::List => "list",
        ConfigInputType::Text => "text",
    }
}

impl From<&ConfigOptionDef> for ConfigOptionSpec {
    fn from(def: &ConfigOptionDef) -> Self {
        let mut visibility = BTreeMap::new();
        for (family, values) in def.visibility.fields() {
            if !values.is_empty() {
                visibility.insert(family.to_owned(), values.to_vec());
            }
        }
        Self {
            var: def.var.clone(),
            input_type: input_type_str(def.input_type).to_owned(),
            section: Some(def.section.clone()),
            label: def.label.clone(),
            tooltip: def.tooltip.clone(),
            default: def
                .default
                .as_ref()
                .and_then(|d| serde_json::to_value(d).ok()),
            list_options: def
                .list_options
                .iter()
                .map(|opt| ConfigListOptionSpec {
                    value: Value::String(opt.value.clone()),
                    label: opt.label.clone(),
                    number: opt.number,
                })
                .collect(),
            visibility,
        }
    }
}

/// Converts a raw `effective_config_rows()` JSON row into a [`ConfigOptionSpec`].
pub fn config_option_from_value(value: &Value) -> Option<ConfigOptionSpec> {
    let obj = value.as_object()?;
    let var = obj.get("var")?.as_str()?.to_owned();
    let input_type = obj
        .get("input_type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let section = obj
        .get("section")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let label = obj.get("label").and_then(Value::as_str).map(str::to_owned);
    let tooltip = obj
        .get("tooltip")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let default = obj.get("default").cloned();
    let list_options = obj
        .get("list_options")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|item| {
                    let row = item.as_object()?;
                    Some(ConfigListOptionSpec {
                        value: row.get("value")?.clone(),
                        label: row
                            .get("label")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_owned(),
                        number: row.get("number").and_then(Value::as_f64),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let mut visibility = BTreeMap::new();
    if let Some(vis) = obj.get("visibility").and_then(Value::as_object) {
        for (family, args) in vis {
            let Some(arr) = args.as_array() else {
                continue;
            };
            let values: Vec<String> = arr
                .iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect();
            if !values.is_empty() {
                visibility.insert(family.clone(), values);
            }
        }
    }
    Some(ConfigOptionSpec {
        var,
        input_type,
        section,
        label,
        tooltip,
        default,
        list_options,
        visibility,
    })
}

/// The most recent PoE2 data patch whose `EXCLUDED_GAME_CONFIG_VARS` table has been audited.
/// Unaudited newer patches leave excluded options visible until audited.
const AUDITED_CONFIG_DATA_VERSION: &str = "1.0.0.5.3";

/// Resolves the catalog default matching `web/src/lib/configDefaults.ts` and the Rust config interpreter.
pub fn config_default_value(option: &ConfigOptionSpec) -> Option<Value> {
    if let Some(default) = &option.default
        && !default.is_object()
        && !default.is_null()
    {
        return Some(default.clone());
    }
    let obj = option.default.as_ref().and_then(Value::as_object);
    if option.input_type == "check" {
        let state = obj
            .and_then(|map| map.get("state_bool"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        return Some(Value::Bool(state));
    }
    if option.input_type == "list" {
        let idx = obj
            .and_then(|map| map.get("index"))
            .and_then(Value::as_u64)
            .unwrap_or(1)
            .checked_sub(1)
            .and_then(|i| usize::try_from(i).ok())?;
        return option
            .list_options
            .get(idx)
            .map(|entry| entry.value.clone());
    }
    obj.and_then(|map| {
        map.get("state_number")
            .filter(|v| !v.is_null())
            .or_else(|| map.get("placeholder_number").filter(|v| !v.is_null()))
            .cloned()
    })
}

fn checkbox_truthy(value: &Value) -> Option<bool> {
    match value {
        Value::Bool(b) => Some(*b),
        Value::Number(n) => n.as_f64().map(|v| v != 0.0 && !v.is_nan()),
        _ => None,
    }
}

fn json_values_equal(a: Option<&Value>, b: Option<&Value>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(Value::Number(x)), Some(Value::Number(y))) => x.as_f64() == y.as_f64(),
        (Some(x), Some(y)) => x == y,
        _ => false,
    }
}

/// Whether `current` differs from `imported` (with catalog default fallback for absent values).
pub fn config_value_differs(
    option: &ConfigOptionSpec,
    current: Option<&Value>,
    imported: Option<&Value>,
) -> bool {
    let fallback = config_default_value(option);
    let value = current.or(fallback.as_ref());
    let baseline = imported.or(fallback.as_ref());
    if option.input_type == "check"
        && let (Some(v), Some(b)) = (
            value.and_then(checkbox_truthy),
            baseline.and_then(checkbox_truthy),
        )
    {
        return v != b;
    }
    !json_values_equal(value, baseline)
}

/// Whether a config control exists in the audited game snapshot.
/// Unknown or unloaded snapshot versions stay visible until audited.
pub fn config_exists_in_game(
    var: &str,
    data_version: Option<&str>,
    audited_data_version: Option<&str>,
) -> bool {
    let Some(audited) = audited_data_version else {
        return true;
    };
    if data_version != Some(audited) {
        return true;
    }
    !EXCLUDED_GAME_CONFIG_VARS.contains(&var)
}

/// Merges catalog defaults under explicit inputs for `if_option` visibility evaluation
/// without mutating saved inputs.
pub fn config_visibility_inputs(
    options: &[ConfigOptionSpec],
    inputs: &BTreeMap<String, Value>,
) -> BTreeMap<String, Value> {
    let mut merged = BTreeMap::new();
    for option in options {
        if let Some(default) = config_default_value(option) {
            merged.insert(option.var.clone(), default);
        }
    }
    for (k, v) in inputs {
        merged.insert(k.clone(), v.clone());
    }
    merged
}

/// Evaluates an option's visibility predicates: alternatives within a family use OR,
/// separate families use AND.
pub fn config_applicability(
    option: &ConfigOptionSpec,
    context: Option<&ConfigContext>,
    inputs: &BTreeMap<String, Value>,
) -> Applicability {
    let mut unknown = false;
    for (family, args) in &option.visibility {
        if args.is_empty() {
            continue;
        }
        let mut any_true = false;
        let mut any_unknown = false;
        for arg in args {
            let result = if family == "if_option" {
                // Catalog option truthiness: explicit zero and empty string are truthy.
                Some(inputs.get(arg).is_some_and(|v| v != &Value::Bool(false)))
            } else {
                context
                    .and_then(|ctx| ctx.predicates.get(family))
                    .and_then(|map| map.get(arg))
                    .copied()
                    .flatten()
            };
            match result {
                Some(true) => {
                    any_true = true;
                    break;
                }
                None => any_unknown = true,
                Some(false) => {}
            }
        }
        if any_true {
            continue;
        }
        if any_unknown {
            unknown = true;
        } else {
            return Applicability::NotApplicable;
        }
    }
    if unknown {
        Applicability::Unknown
    } else {
        Applicability::Applicable
    }
}

/// Whether a config control should be shown given its applicability, saved inputs, and `all_options`.
pub fn show_config_option(
    option: &ConfigOptionSpec,
    applicability: Applicability,
    inputs: &BTreeMap<String, Value>,
    all_options: bool,
) -> bool {
    all_options || inputs.contains_key(&option.var) || applicability != Applicability::NotApplicable
}

/// Resolves the effective enemy tier (`"none" | "boss" | "pinnacle" | "uber" | "custom"`).
pub fn resolve_enemy_tier(tier: Option<&str>, config_inputs: &BTreeMap<String, Value>) -> String {
    if let Some(tier) = tier.filter(|t| !t.trim().is_empty()) {
        return tier.to_ascii_lowercase();
    }
    if config_inputs.contains_key("enemyIsBoss") {
        "custom".to_owned()
    } else {
        ENGINE_DEFAULT_TIER.to_owned()
    }
}

pub fn inherits_enemy_value(var: &str) -> bool {
    ENEMY_PRESET_PARAMETERS.contains(&var)
}

pub fn encounter_preset<'a>(
    table: Option<&'a EnemyPresetsTable>,
    tier: &str,
) -> Option<&'a EnemyTierPreset> {
    if tier.eq_ignore_ascii_case("custom") {
        return None;
    }
    table?
        .tiers
        .iter()
        .find(|preset| preset.id.eq_ignore_ascii_case(tier))
}

/// Base preset inputs inherited from the selected enemy tier (elemental/chaos resists and
/// clamped enemy level). Armour/evasion ratings require monster level scaling and remain absent.
pub fn encounter_inherited_values(
    table: Option<&EnemyPresetsTable>,
    tier: &str,
    character_level: Option<u32>,
    inputs: &BTreeMap<String, Value>,
) -> BTreeMap<String, f64> {
    let Some(table) = table else {
        return BTreeMap::new();
    };
    let Some(preset) = encounter_preset(Some(table), tier) else {
        return BTreeMap::new();
    };
    let mut values = BTreeMap::from([
        ("enemyFireResist".to_owned(), preset.elemental_resist_bonus),
        ("enemyColdResist".to_owned(), preset.elemental_resist_bonus),
        (
            "enemyLightningResist".to_owned(),
            preset.elemental_resist_bonus,
        ),
        ("enemyChaosResist".to_owned(), preset.chaos_resist_bonus),
    ]);
    let explicit_level = inputs
        .get("enemyLevel")
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite() && *v > 0.0);
    let level = explicit_level.or_else(|| character_level.map(f64::from));
    if let Some(level) = level
        && level.is_finite()
    {
        let clamped = (level.floor() as i64)
            .max(i64::from(preset.min_level))
            .min(i64::from(table.max_enemy_level))
            .max(1);
        values.insert("enemyLevel".to_owned(), clamped as f64);
    }
    values
}

/// Prefers explicit input, then pinned enemy preset facts for enemy parameters, then catalog default.
pub fn encounter_value(
    option: &ConfigOptionSpec,
    raw: Option<&Value>,
    inherited: &BTreeMap<String, f64>,
) -> Option<Value> {
    if let Some(raw) = raw {
        return Some(raw.clone());
    }
    if inherits_enemy_value(&option.var) {
        return inherited
            .get(&option.var)
            .and_then(|&v| serde_json::Number::from_f64(v).map(Value::Number));
    }
    config_default_value(option)
}

/// Returns damage types dealt by the headline player skill (empty for minion builds).
pub fn encounter_hit_types(
    main_skill: Option<&MainSkillBreakdown>,
    main_minion_index: Option<usize>,
) -> BTreeSet<String> {
    if main_minion_index.is_some() {
        return BTreeSet::new();
    }
    let Some(main) = main_skill else {
        return BTreeSet::new();
    };
    main.hit_damage
        .iter()
        .filter(|part| part.avg.is_finite() && part.avg > 0.0)
        .map(|part| part.damage_type.clone())
        .collect()
}

/// Whether the main skill uses an enemy-power-dependent Meta trigger skill with a valid active source.
pub fn has_energy_trigger(
    trigger: Option<&EnergyTriggerTerms>,
    main_skill: Option<&MainSkillBreakdown>,
    main_minion_index: Option<usize>,
    groups: &[SocketGroupInput],
) -> bool {
    let (Some(trigger), Some(main)) = (trigger, main_skill) else {
        return false;
    };
    let Some(source) = trigger.source.as_deref() else {
        return false;
    };
    if !trigger.maximum_energy.is_finite()
        || trigger.maximum_energy <= 0.0
        || trigger.at_own_rate
        || trigger.missing_source.is_some()
        || main_minion_index.is_some()
        || SUPPRESSED_ENERGY_SOURCES.contains(&source)
    {
        return false;
    }
    let Some(group) = groups.get(main.group_index) else {
        return false;
    };
    if !group.enabled {
        return false;
    }
    let has_source = groups.iter().any(|candidate| {
        candidate.enabled
            && candidate
                .gems
                .iter()
                .any(|gem| gem.enabled && gem.skill_id == source)
    });
    if !has_source {
        return false;
    }
    let metas: Vec<&str> = group
        .gems
        .iter()
        .filter(|gem| gem.enabled && gem.skill_id.starts_with("Meta"))
        .map(|gem| gem.skill_id.as_str())
        .collect();
    metas.len() == 1 && ENEMY_POWER_META_SKILLS.contains(&metas[0])
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ResolveConfigRequest {
    /// Optional build calculation request; when supplied and `context` is omitted,
    /// runs an in-memory calculation with `config_context: true`.
    #[serde(default)]
    pub request: Option<CalculateBuildRequest>,
    /// Precomputed [`ConfigContext`] (skips calculation when supplied).
    #[serde(default)]
    pub context: Option<ConfigContext>,
    /// Optional explicit option definitions (defaults to loaded game config catalog).
    #[serde(default)]
    pub options: Option<Vec<ConfigOptionSpec>>,
    /// Explicit config inputs (defaults to `request.config_inputs`).
    #[serde(default)]
    pub config_inputs: Option<BTreeMap<String, Value>>,
    /// Enemy tier override (defaults to `request.enemy_tier`).
    #[serde(default)]
    pub enemy_tier: Option<String>,
    /// Character level override for enemy-level clamping.
    #[serde(default)]
    pub character_level: Option<u32>,
    /// Include non-applicable options in `visible_vars` and `options[].visible`.
    #[serde(default)]
    pub all_options: bool,
    /// Snapshot data version for `config_exists_in_game` gating (defaults to `data.native_data_version`).
    #[serde(default)]
    pub data_version: Option<String>,
    /// Audited data version for `config_exists_in_game` gating (defaults to `data.native_data_version`).
    #[serde(default)]
    pub audited_data_version: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ResolvedConfigOption {
    pub var: String,
    pub input_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub section: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub exists_in_game: bool,
    pub applicability: Applicability,
    pub visible: bool,
    pub inherits_enemy_preset: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_value: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effective_value: Option<Value>,
    pub is_explicit: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ResolveConfigResponse {
    pub enemy_tier: String,
    pub inherited_enemy_values: BTreeMap<String, f64>,
    pub hit_types: Vec<String>,
    pub has_energy_trigger: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub config_context: Option<ConfigContext>,
    pub options: Vec<ResolvedConfigOption>,
    pub visible_vars: Vec<String>,
}

fn load_config_options(data: &BuildData, game: Option<&GameData>) -> Vec<ConfigOptionSpec> {
    if let Some(game) = game
        && let Ok(rows) = game.effective_config_rows()
    {
        let parsed: Vec<ConfigOptionSpec> =
            rows.iter().filter_map(config_option_from_value).collect();
        if !parsed.is_empty() {
            return parsed;
        }
    }
    data.config_catalog
        .as_ref()
        .map(|catalog| catalog.options.iter().map(ConfigOptionSpec::from).collect())
        .unwrap_or_default()
}

/// Resolves config option visibility, defaults, and enemy preset inheritance.
pub fn resolve_config_options(
    data: &BuildData,
    game: Option<&GameData>,
    req: &ResolveConfigRequest,
    localize: impl Fn(&str) -> String + Copy,
) -> Result<ResolveConfigResponse, ApiError> {
    let mut context = req.context.clone();
    let mut main_skill = None;
    let mut main_minion_index = None;
    let mut energy_trigger = None;
    let mut snapshot_level = None;

    let hydrated_req = match &req.request {
        Some(build_req) if !build_req.pob_code.trim().is_empty() => Some(
            crate::api::planner::hydrate_request_with_config(data, build_req)?,
        ),
        other => other.clone(),
    };

    if let Some(build_req) = &hydrated_req
        && context.is_none()
    {
        let mut calc_req = build_req.clone();
        calc_req.config_context = true;
        calc_req.breakdowns = Some(Vec::new());
        let snapshot = calculate_planner_snapshot(data, &calc_req, localize)?;
        context = snapshot.config_context;
        main_skill = snapshot.main_skill;
        main_minion_index = snapshot.main_minion_index;
        energy_trigger = snapshot.energy_trigger;
        snapshot_level = Some(snapshot.character_level);
    }

    let options = match &req.options {
        Some(explicit) => explicit.clone(),
        None => load_config_options(data, game),
    };
    let inputs = req
        .config_inputs
        .clone()
        .or_else(|| hydrated_req.as_ref().map(|r| r.config_inputs.clone()))
        .unwrap_or_default();
    let tier_input = req
        .enemy_tier
        .as_deref()
        .or_else(|| hydrated_req.as_ref().and_then(|r| r.enemy_tier.as_deref()));
    let enemy_tier = resolve_enemy_tier(tier_input, &inputs);
    let character_level = req.character_level.or(snapshot_level).or_else(|| {
        hydrated_req
            .as_ref()
            .and_then(|r| r.character.as_ref())
            .and_then(|c| c.level)
    });
    let inherited_enemy_values = encounter_inherited_values(
        Some(&data.constants.enemy_presets),
        &enemy_tier,
        character_level,
        &inputs,
    );
    let visibility_inputs = config_visibility_inputs(&options, &inputs);
    let data_version = req
        .data_version
        .as_deref()
        .or(data.native_data_version.as_deref());
    let audited_data_version = req
        .audited_data_version
        .as_deref()
        .or(Some(AUDITED_CONFIG_DATA_VERSION));

    let mut resolved = Vec::with_capacity(options.len());
    let mut visible_vars = Vec::new();
    for option in &options {
        let exists_in_game = config_exists_in_game(&option.var, data_version, audited_data_version);
        let applicability = config_applicability(option, context.as_ref(), &visibility_inputs);
        let visible =
            exists_in_game && show_config_option(option, applicability, &inputs, req.all_options);
        if visible {
            visible_vars.push(option.var.clone());
        }
        let raw = inputs.get(&option.var);
        let default_value = config_default_value(option);
        let effective_value = encounter_value(option, raw, &inherited_enemy_values);
        resolved.push(ResolvedConfigOption {
            var: option.var.clone(),
            input_type: option.input_type.clone(),
            section: option.section.clone(),
            label: option.label.clone(),
            exists_in_game,
            applicability,
            visible,
            inherits_enemy_preset: inherits_enemy_value(&option.var),
            default_value,
            effective_value,
            is_explicit: raw.is_some(),
        });
    }

    let groups = hydrated_req
        .as_ref()
        .and_then(|r| r.socket_groups.as_deref())
        .unwrap_or(&[]);
    let hit_types: Vec<String> = encounter_hit_types(main_skill.as_ref(), main_minion_index)
        .into_iter()
        .collect();
    let energy_active = has_energy_trigger(
        energy_trigger.as_ref(),
        main_skill.as_ref(),
        main_minion_index,
        groups,
    );

    Ok(ResolveConfigResponse {
        enemy_tier,
        inherited_enemy_values,
        hit_types,
        has_energy_trigger: energy_active,
        config_context: context,
        options: resolved,
        visible_vars,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::request::GemInput;
    use crate::breakdown::MainSkillHitPart;
    use serde_json::json;

    fn sample_context() -> ConfigContext {
        ConfigContext {
            main_skill: Some("spark".into()),
            skill_types: vec!["Spell".into()],
            predicates: BTreeMap::from([
                (
                    "if_skill".into(),
                    BTreeMap::from([
                        ("Spark".into(), Some(true)),
                        ("Fireball".into(), Some(false)),
                    ]),
                ),
                (
                    "if_skill_type".into(),
                    BTreeMap::from([("Spell".into(), Some(true)), ("Attack".into(), Some(false))]),
                ),
                (
                    "if_cond".into(),
                    BTreeMap::from([
                        ("LowLife".into(), Some(true)),
                        ("KilledRecently".into(), Some(false)),
                    ]),
                ),
                (
                    "if_stat".into(),
                    BTreeMap::from([("Life".into(), Some(true))]),
                ),
                (
                    "if_flag".into(),
                    BTreeMap::from([("attack".into(), Some(false)), ("spell".into(), Some(true))]),
                ),
            ]),
        }
    }

    #[test]
    fn game_data_exclusions_gate_only_audited_version() {
        assert!(!config_exists_in_game(
            "ActiveBrands",
            Some("1.0.0.5.3"),
            Some("1.0.0.5.3")
        ));
        assert!(config_exists_in_game(
            "ActiveBrands",
            Some("0.99.0"),
            Some("1.0.0.5.3")
        ));
        assert!(config_exists_in_game(
            "ActiveBrands",
            None,
            Some("1.0.0.5.3")
        ));
        assert!(config_exists_in_game(
            "ActiveBrands",
            Some("1.0.0.5.3"),
            None
        ));
        assert!(config_exists_in_game(
            "conditionShockEffect",
            Some("1.0.0.5.3"),
            Some("1.0.0.5.3")
        ));
        assert!(!config_exists_in_game(
            "multiplierCorrosionStackCount",
            Some("1.0.0.5.3"),
            Some("1.0.0.5.3")
        ));
    }

    #[test]
    fn visibility_predicates_match_or_within_family_and_across_families() {
        let ctx = sample_context();
        let opt = ConfigOptionSpec {
            var: "skillSetting".into(),
            input_type: "count".into(),
            visibility: BTreeMap::from([
                ("if_skill".into(), vec!["Fireball".into(), "Spark".into()]),
                ("if_skill_type".into(), vec!["Spell".into()]),
            ]),
            ..Default::default()
        };
        assert_eq!(
            config_applicability(&opt, Some(&ctx), &BTreeMap::new()),
            Applicability::Applicable
        );

        let mismatched = ConfigOptionSpec {
            visibility: BTreeMap::from([
                ("if_skill".into(), vec!["Spark".into()]),
                ("if_flag".into(), vec!["attack".into()]),
            ]),
            ..opt.clone()
        };
        assert_eq!(
            config_applicability(&mismatched, Some(&ctx), &BTreeMap::new()),
            Applicability::NotApplicable
        );

        let unknown_only = ConfigOptionSpec {
            visibility: BTreeMap::from([("future_rule".into(), vec!["x".into()])]),
            ..opt.clone()
        };
        assert_eq!(
            config_applicability(&unknown_only, Some(&ctx), &BTreeMap::new()),
            Applicability::Unknown
        );

        let not_applicable_beats_unknown = ConfigOptionSpec {
            visibility: BTreeMap::from([
                ("if_skill".into(), vec!["Fireball".into()]),
                ("future_rule".into(), vec!["x".into()]),
            ]),
            ..opt
        };
        assert_eq!(
            config_applicability(&not_applicable_beats_unknown, Some(&ctx), &BTreeMap::new()),
            Applicability::NotApplicable
        );
    }

    #[test]
    fn if_option_preserves_catalog_truthiness_and_defaults() {
        let ctx = sample_context();
        let enabled = ConfigOptionSpec {
            var: "enabled".into(),
            input_type: "check".into(),
            default: Some(json!({ "state_bool": true })),
            ..Default::default()
        };
        let dep = ConfigOptionSpec {
            var: "dep".into(),
            input_type: "count".into(),
            visibility: BTreeMap::from([("if_option".into(), vec!["enabled".into()])]),
            ..Default::default()
        };
        assert_eq!(
            config_applicability(&dep, Some(&ctx), &BTreeMap::new()),
            Applicability::NotApplicable
        );
        assert_eq!(
            config_applicability(
                &dep,
                Some(&ctx),
                &BTreeMap::from([("enabled".into(), json!(false))])
            ),
            Applicability::NotApplicable
        );
        assert_eq!(
            config_applicability(
                &dep,
                Some(&ctx),
                &BTreeMap::from([("enabled".into(), json!(0))])
            ),
            Applicability::Applicable
        );
        let with_defaults =
            config_visibility_inputs(std::slice::from_ref(&enabled), &BTreeMap::new());
        assert_eq!(
            config_applicability(&dep, Some(&ctx), &with_defaults),
            Applicability::Applicable
        );
        let overridden = config_visibility_inputs(
            &[enabled],
            &BTreeMap::from([("enabled".into(), json!(false))]),
        );
        assert_eq!(
            config_applicability(&dep, Some(&ctx), &overridden),
            Applicability::NotApplicable
        );
    }

    #[test]
    fn defaults_and_differs_match_config_defaults_ts() {
        let count = ConfigOptionSpec {
            var: "count".into(),
            input_type: "count".into(),
            default: Some(json!({ "state_number": 0, "placeholder_number": 20 })),
            ..Default::default()
        };
        assert_eq!(config_default_value(&count), Some(json!(0)));
        assert!(!config_value_differs(&count, Some(&json!(0)), None));
        assert!(config_value_differs(&count, Some(&json!("0")), None));

        let check = ConfigOptionSpec {
            var: "flag".into(),
            input_type: "check".into(),
            default: Some(json!({ "state_bool": true })),
            ..Default::default()
        };
        assert!(!config_value_differs(&check, Some(&json!(1)), None));
        assert!(config_value_differs(&check, Some(&json!(false)), None));
        assert!(config_value_differs(
            &check,
            Some(&json!(true)),
            Some(&json!(false))
        ));
    }

    #[test]
    fn enemy_preset_inheritance_and_tier_resolution() {
        let table = EnemyPresetsTable::default();
        assert_eq!(resolve_enemy_tier(None, &BTreeMap::new()), "pinnacle");
        assert_eq!(
            resolve_enemy_tier(
                None,
                &BTreeMap::from([("enemyIsBoss".into(), json!("custom"))])
            ),
            "custom"
        );
        let inherited =
            encounter_inherited_values(Some(&table), "pinnacle", Some(20), &BTreeMap::new());
        assert_eq!(inherited.get("enemyFireResist"), Some(&50.0));
        assert_eq!(inherited.get("enemyChaosResist"), Some(&0.0));
        assert_eq!(inherited.get("enemyLevel"), Some(&82.0));
        assert_eq!(
            encounter_inherited_values(Some(&table), "pinnacle", Some(100), &BTreeMap::new())
                .get("enemyLevel"),
            Some(&85.0)
        );
        assert_eq!(
            encounter_inherited_values(
                Some(&table),
                "pinnacle",
                Some(84),
                &BTreeMap::from([("enemyLevel".into(), json!(83))])
            )
            .get("enemyLevel"),
            Some(&83.0)
        );
        assert!(
            encounter_inherited_values(Some(&table), "custom", Some(84), &BTreeMap::new())
                .is_empty()
        );

        let fire_opt = ConfigOptionSpec {
            var: "enemyFireResist".into(),
            input_type: "count".into(),
            default: Some(json!({ "placeholder_number": 75 })),
            ..Default::default()
        };
        assert_eq!(
            encounter_value(&fire_opt, None, &inherited),
            Some(json!(50.0))
        );
        assert_eq!(
            encounter_value(&fire_opt, Some(&json!(0)), &inherited),
            Some(json!(0))
        );
        assert_eq!(encounter_value(&fire_opt, None, &BTreeMap::new()), None);
    }

    #[test]
    fn encounter_hit_types_and_energy_trigger_checks() {
        let main = MainSkillBreakdown {
            group_index: 0,
            active_skill_index: 2,
            skill_id: "CometPlayer".into(),
            hit_damage: vec![MainSkillHitPart {
                damage_type: "Fire".into(),
                min: 80.0,
                max: 120.0,
                avg: 100.0,
            }],
            hit_dps: 10.0,
            dot_dps: 0.0,
            combined_dps: 10.0,
        };
        assert_eq!(
            encounter_hit_types(Some(&main), None),
            BTreeSet::from(["Fire".to_owned()])
        );
        assert!(encounter_hit_types(Some(&main), Some(0)).is_empty());

        let trigger = EnergyTriggerTerms {
            maximum_energy: 100.0,
            energy_per_trigger: 100.0,
            source: Some("SparkPlayer".into()),
            at_own_rate: false,
            missing_source: None,
            events_per_second: 1.0,
            energy_per_event: 10.0,
            refund_half_chance: 0.0,
            events_per_trigger: 10.0,
            energy_limited_rate: 0.1,
            trigger_rate_cap: 10.0,
            triggers_per_second: 0.1,
            invocation: false,
            rate_multiplier: 1.0,
        };
        let groups = vec![
            SocketGroupInput {
                enabled: true,
                gems: vec![
                    GemInput {
                        skill_id: "MetaCastOnCritPlayer".into(),
                        ..Default::default()
                    },
                    GemInput {
                        skill_id: "CometPlayer".into(),
                        ..Default::default()
                    },
                ],
                ..Default::default()
            },
            SocketGroupInput {
                enabled: true,
                gems: vec![GemInput {
                    skill_id: "SparkPlayer".into(),
                    ..Default::default()
                }],
                ..Default::default()
            },
        ];
        assert!(has_energy_trigger(
            Some(&trigger),
            Some(&main),
            None,
            &groups
        ));
        assert!(!has_energy_trigger(
            Some(&trigger),
            Some(&main),
            Some(0),
            &groups
        ));
        let mut block_trigger = trigger.clone();
        block_trigger.source = Some("Block".into());
        assert!(!has_energy_trigger(
            Some(&block_trigger),
            Some(&main),
            None,
            &groups
        ));
    }
}
