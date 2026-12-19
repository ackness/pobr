//! Unified planner API dispatch shared by `pobr-cli` and `pobr-wasm`.
//!
//! Exposes strongly typed [`PlanRequest`] / [`PlanResponse`] enums covering every
//! planning, optimization, trade, comparison, item-text, and config-resolution
//! operation in [`crate::planner`], plus JSON entry points [`plan_json`] and
//! [`plan_json_with_data`].

use std::collections::{BTreeMap, BTreeSet};

use pobr_gamedata::GameData;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::ApiError;
use super::decode::build_to_json;
use super::request::{
    CalculateBuildRequest, CharacterOverride, GemInput, JewelInput, SlotItemInput,
    SocketGroupInput, UtilitySlotInput, WeaponSwapInput, is_full_dps_stat,
};
use crate::BuildData;
use crate::decode_pob_code;
use crate::jewel_tree::PassiveJewelState;
use crate::planner::compare::{CompareBuildsRequest, CompareBuildsResponse, compare_builds};
use crate::planner::config::{ResolveConfigRequest, ResolveConfigResponse, resolve_config_options};
use crate::planner::equipment::{
    EQUIPMENT_MAX_REPLACEMENTS, EquipmentCandidate, EquipmentFitResult, EquipmentPlanningResult,
    FitStatValue, LiveEquipmentServices, find_base_in_catalog, fit_equipment,
    plan_equipment_upgrades,
};
use crate::planner::item_text::{
    CraftBaseSpec, ItemEditRow, base_draft_text, classify_and_build_edit_rows, write_item_edits,
};
use crate::planner::jewel_passive::{
    JewelPassiveCandidate, JewelPassivePlannerOptions, JewelPassivePlannerResult,
    plan_jewel_passive_upgrades,
};
use crate::planner::objective::{
    BuildVariantEvaluator, Objective, calculate_planner_snapshot, objective_preset,
};
use crate::planner::passive::{
    PASSIVE_POINT_LIMIT, PassivePlanMode, PassivePlannerResult, passive_planning_context,
    plan_passive_upgrades,
};
use crate::planner::support::{
    CompareSupportsResult, SupportComparisonBaseline, SupportOptimizationResult,
    build_support_catalog, compare_support_candidates, engine_judge_groups,
    optimize_supports_with_data, usable_support_level,
};
use crate::planner::trade::{
    EquipmentScore, GemPlan, GemTradeFilter, OptimizeTradeAffixesOptions, PositionAnalysis,
    RankedUpgradePosition, TradeCatalog, TradeOptimizationResult, TradeQueryOptions,
    TradeStatTemplate, WeightedStat, affix_pool, build_trade_query, category_affix_pool,
    category_affix_tiers, category_search_mods, encode_trade_url_from_query,
    equipped_text_for_slot, gem_trade_url, jewel_search_type, max_affix_item_level,
    optimize_trade_affixes_with_stats, plan_gem_upgrades, plan_gem_upgrades_with_stats,
    rank_upgrade_positions, reference_base, score_equipment,
};
use crate::planner::{jewel_trade_bases, load_trade_catalog, sorted_passive_nodes};

const MAX_TRADE_EVALUATIONS: usize = 8192;
const MAX_BEAM_WIDTH: usize = 64;
const MAX_PRIORITY_SLOTS: usize = 32;
const MAX_SCORE_ITEMS: usize = 512;

fn default_true() -> bool {
    true
}

fn default_passive_points() -> usize {
    3
}

/// Defines [`PlanRequest`] alongside an externally-tagged mirror for JSON deserialization.
///
/// Serde's `#[serde(tag = "kind")]` buffers through `serde::__private::de::Content`, which
/// cannot deserialize integer-keyed maps (`BTreeMap<u32, _>` in `CalculateBuildRequest` /
/// `JewelInput`, or `BTreeMap<usize, _>` in `EditItemLines.edits`) from JSON string keys.
/// Extracting `"kind"` and delegating to an externally-tagged enum via `serde_json::Value`
/// avoids buffering while keeping the exact same wire format and public enum shape.
macro_rules! define_plan_request {
    (
        $(#[$meta:meta])*
        pub enum $Name:ident {
            $(
                $Variant:ident $( { $( $(#[$fmeta:meta])* $field:ident : $fty:ty ),* $(,)? } )? $( ( $tty:ty ) )?
            ),* $(,)?
        }
    ) => {
        $(#[$meta])*
        pub enum $Name {
            $(
                $Variant $( { $( $field : $fty ),* } )? $( ( $tty ) )?,
            )*
        }

        #[derive(Deserialize)]
        #[serde(rename_all = "snake_case")]
        enum PlanRequestWire {
            $(
                $Variant $( { $( $(#[$fmeta])* $field : $fty ),* } )? $( ( $tty ) )?,
            )*
        }

        impl From<PlanRequestWire> for $Name {
            fn from(wire: PlanRequestWire) -> Self {
                define_plan_request!(@from wire, $Name, [] ; $( $Variant $( { $( $field ),* } )? $( ( $tty ) )?, )*)
            }
        }
    };
    (@from $wire:expr, $To:ident, [ $( $arms:tt )* ] ; ) => {
        match $wire { $( $arms )* }
    };
    (@from $wire:expr, $To:ident, [ $( $arms:tt )* ] ; $Variant:ident { $( $field:ident ),* }, $( $rest:tt )*) => {
        define_plan_request!(@from $wire, $To, [ $( $arms )* PlanRequestWire::$Variant { $( $field ),* } => $To::$Variant { $( $field ),* }, ] ; $( $rest )*)
    };
    (@from $wire:expr, $To:ident, [ $( $arms:tt )* ] ; $Variant:ident ( $tty:ty ), $( $rest:tt )*) => {
        define_plan_request!(@from $wire, $To, [ $( $arms )* PlanRequestWire::$Variant(v) => $To::$Variant(v), ] ; $( $rest )*)
    };
}

define_plan_request! {
    /// Unified planner request dispatched by `kind`.
    #[derive(Debug, Clone)]
    pub enum PlanRequest {
    OptimizeSupports {
        request: CalculateBuildRequest,
        #[serde(default)]
        group_index: Option<usize>,
        #[serde(default)]
        capacity: Option<usize>,
        #[serde(default)]
        objective: Option<Objective>,
        #[serde(default)]
        objective_preset: Option<String>,
        #[serde(default = "default_true")]
        include_lineage: bool,
        #[serde(default)]
        excluded_skill_ids: Vec<String>,
        #[serde(default)]
        catalog: Option<TradeCatalog>,
    },
    CompareSupports {
        request: CalculateBuildRequest,
        #[serde(default)]
        group_index: Option<usize>,
        skill_ids: Vec<String>,
        #[serde(default)]
        candidate_gems: Option<BTreeMap<String, GemInput>>,
        #[serde(default)]
        damage_stat: Option<String>,
        #[serde(default)]
        baseline: Option<SupportComparisonBaseline>,
        #[serde(default)]
        catalog: Option<TradeCatalog>,
    },
    PlanPassives {
        request: CalculateBuildRequest,
        #[serde(default = "default_passive_points")]
        points: usize,
        #[serde(default)]
        mode: PassivePlanMode,
        #[serde(default)]
        objective: Option<Objective>,
        #[serde(default)]
        objective_preset: Option<String>,
        #[serde(default)]
        exclusive_nodes: Option<Vec<u32>>,
        #[serde(default)]
        tree_effects: Option<PassiveJewelState>,
    },
    PlanJewelPassives {
        request: CalculateBuildRequest,
        candidates: Vec<JewelPassiveCandidate>,
        #[serde(default = "default_passive_points")]
        points: usize,
        #[serde(default)]
        mode: PassivePlanMode,
        #[serde(default)]
        objective: Option<Objective>,
        #[serde(default)]
        objective_preset: Option<String>,
        #[serde(default)]
        exclusive_nodes: Option<Vec<u32>>,
        #[serde(default)]
        catalog: Option<TradeCatalog>,
    },
    PlanEquipment {
        request: CalculateBuildRequest,
        candidates: Vec<EquipmentCandidate>,
        #[serde(default)]
        max_replacements: Option<usize>,
        #[serde(default)]
        objective: Option<Objective>,
        #[serde(default)]
        objective_preset: Option<String>,
        #[serde(default)]
        catalog: Option<TradeCatalog>,
    },
    FitEquipment {
        request: CalculateBuildRequest,
        raw: String,
        slots: Vec<String>,
        #[serde(default)]
        before: Option<Vec<FitStatValue>>,
        #[serde(default)]
        catalog: Option<TradeCatalog>,
    },
    TradeWeights {
        request: CalculateBuildRequest,
        slot: String,
        #[serde(default)]
        category: Option<String>,
        #[serde(default)]
        item_level: Option<u32>,
        #[serde(default)]
        objective: Option<Objective>,
        #[serde(default)]
        objective_preset: Option<String>,
        #[serde(default)]
        max_evaluations: Option<usize>,
        #[serde(default)]
        catalog: Option<TradeCatalog>,
    },
    OptimizeTradeAffixes {
        request: CalculateBuildRequest,
        slot: String,
        #[serde(default)]
        category: Option<String>,
        #[serde(default)]
        item_level: Option<u32>,
        #[serde(default)]
        objective: Option<Objective>,
        #[serde(default)]
        objective_preset: Option<String>,
        #[serde(default)]
        max_evaluations: Option<usize>,
        #[serde(default)]
        beam_width: Option<usize>,
        #[serde(default = "default_true")]
        combinations: bool,
        #[serde(default)]
        catalog: Option<TradeCatalog>,
    },
    ScoreTradeItems {
        items: Vec<String>,
        weighted: Vec<WeightedStat>,
        #[serde(default)]
        templates: Option<Vec<TradeStatTemplate>>,
        #[serde(default)]
        catalog: Option<TradeCatalog>,
    },
    TradePriority {
        #[serde(default)]
        results: Option<BTreeMap<String, PositionAnalysis>>,
        #[serde(default)]
        request: Option<CalculateBuildRequest>,
        #[serde(default)]
        slots: Vec<String>,
        #[serde(default)]
        objective: Option<Objective>,
        #[serde(default)]
        objective_preset: Option<String>,
        #[serde(default)]
        damage_stat: Option<String>,
        #[serde(default)]
        max_evaluations_per_slot: Option<usize>,
        #[serde(default)]
        catalog: Option<TradeCatalog>,
    },
    PlanGemUpgrades {
        request: CalculateBuildRequest,
        #[serde(default)]
        group_index: Option<usize>,
        #[serde(default)]
        objective: Option<Objective>,
        #[serde(default)]
        objective_preset: Option<String>,
        #[serde(default)]
        catalog: Option<TradeCatalog>,
    },
    BuildTradeUrl {
        league: String,
        weighted: Vec<WeightedStat>,
        #[serde(default)]
        options: TradeQueryOptions,
    },
    BuildGemTradeUrl {
        league: String,
        gem: GemTradeFilter,
        #[serde(default)]
        options: TradeQueryOptions,
    },
    CompareBuilds(Box<CompareBuildsRequest>),
    CraftBaseText {
        #[serde(default)]
        base: Option<CraftBaseSpec>,
        #[serde(default)]
        base_name: Option<String>,
        rarity: String,
        item_level: i32,
        #[serde(default)]
        quality: i32,
        #[serde(default)]
        catalog: Option<TradeCatalog>,
    },
    EditItemLines {
        text: String,
        #[serde(default)]
        rows: Option<Vec<ItemEditRow>>,
        #[serde(default)]
        edits: BTreeMap<usize, Option<String>>,
        #[serde(default)]
        added: Vec<String>,
    },
    ResolveConfig(Box<ResolveConfigRequest>),
}
}

impl<'de> Deserialize<'de> for PlanRequest {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let mut obj = serde_json::Map::<String, Value>::deserialize(deserializer)?;
        let kind = obj
            .remove("kind")
            .ok_or_else(|| serde::de::Error::missing_field("kind"))?;
        let kind_str = kind
            .as_str()
            .ok_or_else(|| serde::de::Error::custom("`kind` must be a string"))?
            .to_owned();
        let mut wrapped = serde_json::Map::with_capacity(1);
        wrapped.insert(kind_str, Value::Object(obj));
        crate::from_json_value::<PlanRequestWire>(&Value::Object(wrapped))
            .map(PlanRequest::from)
            .map_err(serde::de::Error::custom)
    }
}

/// Unified planner response tagged by matching `kind`.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PlanResponse {
    OptimizeSupports(SupportOptimizationResult),
    CompareSupports(CompareSupportsResult),
    PlanPassives(PassivePlannerResult),
    PlanJewelPassives(JewelPassivePlannerResult),
    PlanEquipment(EquipmentPlanningResult),
    FitEquipment(EquipmentFitResult),
    TradeWeights(TradeOptimizationResult),
    OptimizeTradeAffixes(TradeOptimizationResult),
    ScoreTradeItems {
        scores: Vec<EquipmentScore>,
    },
    TradePriority {
        positions: Vec<RankedUpgradePosition>,
        analyses: BTreeMap<String, PositionAnalysis>,
    },
    PlanGemUpgrades {
        plans: Vec<GemPlan>,
    },
    BuildTradeUrl {
        url: String,
        query: Value,
    },
    BuildGemTradeUrl {
        url: String,
    },
    CompareBuilds(Box<CompareBuildsResponse>),
    CraftBaseText {
        text: String,
    },
    EditItemLines {
        text: String,
        rows: Vec<ItemEditRow>,
    },
    ResolveConfig(ResolveConfigResponse),
}

fn resolve_objective(
    objective: Option<&Objective>,
    preset: Option<&str>,
) -> Result<Objective, ApiError> {
    if let Some(obj) = objective {
        return Ok(obj.clone());
    }
    if let Some(id) = preset {
        return objective_preset(id)
            .ok_or_else(|| ApiError::bad_request(format!("unknown objective preset: {id}")));
    }
    Ok(Objective::default())
}

fn hydrate_request_impl(
    data: &BuildData,
    req: &CalculateBuildRequest,
    include_config: bool,
) -> Result<CalculateBuildRequest, ApiError> {
    if req.pob_code.trim().is_empty() {
        return Ok(req.clone());
    }
    let partial_character = req.character.as_ref().is_some_and(|c| {
        c.level.is_none() || c.class_name.is_none() || c.ascendancy_name.is_none()
    });
    let needs_hydration = include_config
        || req.character.is_none()
        || partial_character
        || req.allocated_nodes.is_none()
        || req.attribute_choices.is_none()
        || req.variant_overrides.is_none()
        || req.socket_groups.is_none()
        || req.items.is_none()
        || req.flasks.is_none()
        || req.limbs.is_none()
        || req.squire_items.is_none()
        || req.jewels.is_none()
        || req.equipment_jewels.is_none()
        || req.tattoo_runes.is_none()
        || req.beast_companion.is_none()
        || req.weapon_swap.is_none()
        || req.main_socket_group.is_none()
        || req.tree_version.is_none();
    if !needs_hydration {
        return Ok(req.clone());
    }

    let xml = decode_pob_code(&req.pob_code)
        .map_err(|e| ApiError::decode_error(format!("decode pob_code: {e}")))?;
    let imported = crate::xml_build::import_build_with_classes(
        &xml,
        req.allocated_nodes.as_deref(),
        &data.passive_classes,
    )
    .map_err(|e| ApiError::decode_error(format!("parse build XML: {e}")))?;
    let decoded = build_to_json(&imported.build, &xml).map_err(ApiError::decode_error)?;

    let mut out = req.clone();
    match &mut out.character {
        None => {
            out.character = Some(CharacterOverride {
                level: Some(decoded.character.level),
                class_name: Some(decoded.character.class_name),
                ascendancy_name: Some(decoded.character.ascendancy_name),
            });
        }
        Some(ch) => {
            ch.level.get_or_insert(decoded.character.level);
            ch.class_name.get_or_insert(decoded.character.class_name);
            ch.ascendancy_name
                .get_or_insert(decoded.character.ascendancy_name);
        }
    }
    if out.tree_version.is_none() {
        out.tree_version = decoded.tree.tree_version;
    }
    if out.allocated_nodes.is_none() {
        out.allocated_nodes = Some(decoded.tree.allocated_nodes);
    }
    if out.attribute_choices.is_none() {
        out.attribute_choices = Some(
            decoded
                .tree
                .attribute_choices
                .into_iter()
                .map(|(k, v)| (k, v.to_owned()))
                .collect(),
        );
    }
    if out.variant_overrides.is_none() && !decoded.tree.variant_overrides.is_empty() {
        out.variant_overrides = Some(decoded.tree.variant_overrides);
    }
    if out.socket_groups.is_none() {
        out.socket_groups = Some(
            decoded
                .socket_groups
                .into_iter()
                .map(|g| SocketGroupInput {
                    full_dps_enabled: None,
                    include_in_full_dps: g.include_in_full_dps,
                    group_count: g.group_count,
                    weapon_set: g.weapon_set,
                    weapon_set_mask: g.weapon_set_mask,
                    slot: g.slot,
                    enabled: g.enabled,
                    main_active_skill: g.main_active_skill,
                    source: g.source,
                    gems: g
                        .gems
                        .into_iter()
                        .map(|gem| GemInput {
                            enabled: gem.enabled,
                            count: gem.count,
                            enable_global_1: gem.enable_global_1,
                            enable_global_2: gem.enable_global_2,
                            skill_id: gem.skill_id,
                            level: gem.level,
                            quality: gem.quality,
                            stat_set_index: gem.stat_set_index,
                            stat_set_indexes: gem.stat_set_indexes,
                            name_spec: gem.name_spec,
                            corrupted: gem.corrupted,
                            minion: gem.minion,
                            minion_skill: gem.minion_skill,
                        })
                        .collect(),
                })
                .collect(),
        );
    }
    if out.main_socket_group.is_none() {
        out.main_socket_group = decoded.main_socket_group;
    }
    if out.items.is_none() {
        out.items = Some(
            decoded
                .items
                .equipped
                .into_iter()
                .map(|i| SlotItemInput {
                    slot: i.slot,
                    text: i.text,
                })
                .collect(),
        );
    }
    if out.flasks.is_none() {
        out.flasks = Some(
            decoded
                .items
                .flasks
                .into_iter()
                .map(|f| UtilitySlotInput {
                    slot: f.slot,
                    text: f.text,
                    active: f.active,
                })
                .collect(),
        );
    }
    if out.limbs.is_none() {
        out.limbs = Some(
            decoded
                .items
                .limbs
                .into_iter()
                .map(|i| SlotItemInput {
                    slot: i.slot,
                    text: i.text,
                })
                .collect(),
        );
    }
    if out.squire_items.is_none() {
        out.squire_items = Some(
            decoded
                .items
                .squire_items
                .into_iter()
                .map(|i| SlotItemInput {
                    slot: i.slot,
                    text: i.text,
                })
                .collect(),
        );
    }
    if out.jewels.is_none() {
        out.jewels = Some(
            decoded
                .items
                .socket_jewels
                .into_iter()
                .map(|j| JewelInput {
                    socket_node: j.socket_node,
                    text: j.text,
                    timeless_choices: j.timeless_choices,
                })
                .collect(),
        );
    }
    if out.equipment_jewels.is_none() && !decoded.items.equipment_jewels.is_empty() {
        out.equipment_jewels = Some(
            decoded
                .items
                .equipment_jewels
                .into_iter()
                .map(|i| SlotItemInput {
                    slot: i.slot,
                    text: i.text,
                })
                .collect(),
        );
    }
    if out.tattoo_runes.is_none() && !decoded.items.tattoo_runes.is_empty() {
        out.tattoo_runes = Some(decoded.items.tattoo_runes);
    }
    if out.beast_companion.is_none() {
        out.beast_companion = decoded.beast_companion;
    }
    if out.weapon_swap.is_none() {
        out.weapon_swap = decoded.weapon_swap.map(|swap| WeaponSwapInput {
            active: swap.active,
            alternate_items: swap
                .alternate_items
                .into_iter()
                .map(|i| SlotItemInput {
                    slot: i.slot,
                    text: i.text,
                })
                .collect(),
            third_items: swap.third_items.map(|items| {
                items
                    .into_iter()
                    .map(|i| SlotItemInput {
                        slot: i.slot,
                        text: i.text,
                    })
                    .collect()
            }),
            exclusive_nodes: swap.exclusive_nodes,
            third_exclusive_nodes: swap.third_exclusive_nodes,
        });
        // An explicit allocation replaces every set on import. The decoded
        // XML still carries the original exclusives alongside its weapons.
        if req.allocated_nodes.is_some()
            && let Some(swap) = &mut out.weapon_swap
        {
            swap.exclusive_nodes = Default::default();
            swap.third_exclusive_nodes = None;
        }
    }
    if include_config {
        let mut merged_inputs = decoded.config_inputs;
        for (k, v) in out.config_inputs {
            merged_inputs.insert(k, v);
        }
        out.config_inputs = merged_inputs;
        if out.custom_modifier_blocks.is_none() && !decoded.custom_modifier_blocks.is_empty() {
            out.custom_modifier_blocks = Some(decoded.custom_modifier_blocks);
        }
        if out.party.is_none() && !decoded.party.members.is_empty() {
            out.party = Some(decoded.party);
        }
    }
    Ok(out)
}

/// Hydrates missing override fields (`items`, `socket_groups`, `allocated_nodes`, etc.)
/// from `pob_code` so CLI callers can invoke every planner directly on a bare PoB code
/// while preserving any explicit overrides provided by Web/SDK callers.
fn hydrate_request(
    data: &BuildData,
    req: &CalculateBuildRequest,
) -> Result<CalculateBuildRequest, ApiError> {
    hydrate_request_impl(data, req, false)
}

/// Full request hydration including XML `<Config>`, `<Custom>`, and `<Party>` layers.
pub(crate) fn hydrate_request_with_config(
    data: &BuildData,
    req: &CalculateBuildRequest,
) -> Result<CalculateBuildRequest, ApiError> {
    hydrate_request_impl(data, req, true)
}

fn resolve_ascendancy_id<'a>(
    data: &'a BuildData,
    ascendancy_name: Option<&'a str>,
) -> Option<&'a str> {
    let name = ascendancy_name?.trim();
    if name.is_empty() {
        return None;
    }
    data.passive_classes
        .iter()
        .flat_map(|c| &c.ascendancies)
        .find(|a| a.name.eq_ignore_ascii_case(name) || a.id.eq_ignore_ascii_case(name))
        .map(|a| a.id.as_str())
        .or(Some(name))
}

fn exclusive_nodes_for(req: &CalculateBuildRequest, explicit: Option<&[u32]>) -> Vec<u32> {
    if let Some(nodes) = explicit {
        return nodes.to_vec();
    }
    req.weapon_swap
        .as_ref()
        .map(|swap| swap.all_exclusive_nodes().into_iter().flatten().collect())
        .unwrap_or_default()
}

fn resolve_group_index(
    data: &BuildData,
    hydrated: &CalculateBuildRequest,
    explicit: Option<usize>,
    localize: impl Fn(&str) -> String + Copy,
) -> usize {
    if let Some(idx) = explicit {
        return idx;
    }
    if let Some(idx) = hydrated.main_socket_group {
        return idx;
    }
    calculate_planner_snapshot(data, hydrated, localize)
        .ok()
        .and_then(|snap| snap.main_skill.map(|main| main.group_index))
        .unwrap_or(0)
}

struct TradeSlotParams<'a> {
    slot: &'a str,
    category: Option<&'a str>,
    item_level: Option<u32>,
    objective: &'a Objective,
    extra_stats: &'a [&'a str],
    max_evaluations: usize,
    beam_width: usize,
    combinations: bool,
}

/// Infers the trade category of `item_text` from `BuildData::base_items` when its base name
/// is not present in `catalog.bases` (for example, newer PoE2 bases like `Chronal Sceptre`),
/// preserving exact catalog categories (such as `armour.buckler`) for known bases.
pub fn infer_slot_trade_category(
    data: &BuildData,
    catalog: &TradeCatalog,
    item_text: &str,
) -> Option<&'static str> {
    if item_text.trim().is_empty() {
        return None;
    }
    let lines: BTreeSet<&str> = item_text
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l).trim())
        .filter(|l| !l.is_empty())
        .collect();
    // Keep exact catalog matches untouched (e.g. `armour.buckler` vs `armour.shield`).
    if catalog
        .bases
        .iter()
        .any(|b| lines.contains(b.name.as_str()))
    {
        return None;
    }
    if let Ok(parsed) = pobr_rules::ingest::item_text::parse_item_text(item_text)
        && let Some(def) = data.base_items.get(&parsed.base.to_string())
        && let Some(cat) = crate::planner::item_text::equipment_category(&def.item_class)
    {
        return Some(cat);
    }
    lines
        .iter()
        .find_map(|line| data.base_items.get(*line))
        .and_then(|def| crate::planner::item_text::equipment_category(&def.item_class))
}

fn run_trade_slot(
    data: &BuildData,
    hydrated: &CalculateBuildRequest,
    catalog: &TradeCatalog,
    params: &TradeSlotParams<'_>,
    localize: impl Fn(&str) -> String + Copy,
) -> Result<(String, TradeOptimizationResult), ApiError> {
    let slot = params.slot;
    let char_level = hydrated
        .character
        .as_ref()
        .and_then(|c| c.level)
        .unwrap_or(1);
    let item_level = params
        .item_level
        .unwrap_or_else(|| max_affix_item_level(char_level));
    let equipped_text = equipped_text_for_slot(hydrated, slot);
    let normalized_equipped = equipped_text.map(localize);
    let item_text = normalized_equipped.as_deref().unwrap_or("");
    let inferred_category = params
        .category
        .or_else(|| infer_slot_trade_category(data, catalog, item_text));
    let base = reference_base(
        catalog,
        slot,
        item_text,
        inferred_category,
        char_level,
        None,
    )
    .ok_or_else(|| {
        ApiError::bad_request(format!("no reference base available for slot: {slot}"))
    })?;

    let jtype = slot.starts_with("Jewel@").then(|| jewel_search_type(base));
    let pool = category_affix_pool(catalog, &base.category, item_level, char_level, jtype);
    let search_mods = category_search_mods(catalog, &base.category, item_level, jtype);
    let combo_pool = affix_pool(catalog, base, item_level);
    let tier_pool = category_affix_tiers(catalog, &base.category, char_level, jtype);
    let search_tier_pool = category_search_mods(catalog, &base.category, u32::MAX, jtype);

    let mut evaluator = BuildVariantEvaluator::new(data, localize);
    let options = OptimizeTradeAffixesOptions {
        request: hydrated,
        slot,
        base,
        pool: &pool,
        search_mods: &search_mods,
        item_level,
        objective: params.objective,
        max_evaluations: params.max_evaluations,
        beam_width: params.beam_width,
        combinations: params.combinations,
        combination_pool: Some(&combo_pool),
        tier_pool: Some(&tier_pool),
        special_tier_pool: Some(&catalog.mods),
        search_tier_pool: Some(&search_tier_pool),
    };
    let result =
        optimize_trade_affixes_with_stats(&options, params.extra_stats, &mut evaluator, localize)?;
    Ok((base.category.clone(), result))
}

/// Executes a [`PlanRequest`] directly against [`BuildData`] (without `GameData` or locale parsing).
pub fn plan(data: &BuildData, req: &PlanRequest) -> Result<PlanResponse, ApiError> {
    plan_with_game(data, None, req, str::to_owned)
}

/// Executes a [`PlanRequest`] against [`BuildData`] and optional [`GameData`] + item-text localizer.
pub fn plan_with_game(
    data: &BuildData,
    game: Option<&GameData>,
    req: &PlanRequest,
    localize: impl Fn(&str) -> String + Copy,
) -> Result<PlanResponse, ApiError> {
    match req {
        PlanRequest::OptimizeSupports {
            request,
            group_index,
            capacity,
            objective,
            objective_preset: preset,
            include_lineage,
            excluded_skill_ids,
            catalog,
        } => {
            let mut hydrated = hydrate_request(data, request)?;
            let trade_catalog = load_trade_catalog(data, game, catalog.as_ref())?;
            let support_catalog =
                build_support_catalog(data, trade_catalog.gems.as_deref().unwrap_or(&[]));
            let group_idx = resolve_group_index(data, &hydrated, *group_index, localize);
            let obj = resolve_objective(objective.as_ref(), preset.as_deref())?;
            if group_index.is_some() && !is_full_dps_stat(&obj.stat) {
                hydrated.main_socket_group = Some(group_idx);
            }
            let mut evaluator = BuildVariantEvaluator::new(data, localize);
            let result = optimize_supports_with_data(
                &hydrated,
                group_idx,
                &support_catalog,
                data,
                capacity.unwrap_or(5),
                &obj,
                *include_lineage,
                excluded_skill_ids,
                &mut evaluator,
                |groups| engine_judge_groups(data, groups),
            )?;
            Ok(PlanResponse::OptimizeSupports(result))
        }
        PlanRequest::CompareSupports {
            request,
            group_index,
            skill_ids,
            candidate_gems,
            damage_stat,
            baseline,
            catalog,
        } => {
            let mut hydrated = hydrate_request(data, request)?;
            let group_idx = resolve_group_index(data, &hydrated, *group_index, localize);
            let dmg_stat = damage_stat.as_deref().unwrap_or("TotalDPS");
            if group_index.is_some() && !is_full_dps_stat(dmg_stat) {
                hydrated.main_socket_group = Some(group_idx);
            }
            let (effective_ids, gems) = match candidate_gems {
                Some(explicit) => (skill_ids.clone(), explicit.clone()),
                None => {
                    let trade_catalog = load_trade_catalog(data, game, catalog.as_ref())?;
                    let support_catalog =
                        build_support_catalog(data, trade_catalog.gems.as_deref().unwrap_or(&[]));
                    let char_level = hydrated
                        .character
                        .as_ref()
                        .and_then(|c| c.level)
                        .unwrap_or(1);
                    let by_id: BTreeMap<&str, _> = support_catalog
                        .iter()
                        .map(|meta| (meta.skill_id.as_str(), meta))
                        .collect();
                    let mut valid_ids = Vec::with_capacity(skill_ids.len());
                    let mut out = BTreeMap::new();
                    for id in skill_ids {
                        let Some(meta) = by_id.get(id.as_str()) else {
                            continue;
                        };
                        if !meta.is_support {
                            continue;
                        }
                        let level = usable_support_level(meta, char_level);
                        if level == 0 {
                            continue;
                        }
                        valid_ids.push(id.clone());
                        out.insert(
                            id.clone(),
                            GemInput {
                                skill_id: id.clone(),
                                level,
                                quality: 0,
                                ..Default::default()
                            },
                        );
                    }
                    (valid_ids, out)
                }
            };
            let mut evaluator = BuildVariantEvaluator::new(data, localize);
            let result = compare_support_candidates(
                &hydrated,
                group_idx,
                &effective_ids,
                &gems,
                dmg_stat,
                baseline.clone(),
                &mut evaluator,
            )?;
            Ok(PlanResponse::CompareSupports(result))
        }
        PlanRequest::PlanPassives {
            request,
            points,
            mode,
            objective,
            objective_preset: preset,
            exclusive_nodes,
            tree_effects,
        } => {
            if !(1..=PASSIVE_POINT_LIMIT).contains(points) {
                return Err(ApiError::bad_request(format!(
                    "Passive point budget must be between 1 and {PASSIVE_POINT_LIMIT}"
                )));
            }
            let hydrated = hydrate_request(data, request)?;
            let obj = resolve_objective(objective.as_ref(), preset.as_deref())?;
            let effects = match tree_effects {
                Some(explicit) => explicit.clone(),
                None => calculate_planner_snapshot(data, &hydrated, localize)?.tree_effects,
            };
            let nodes = sorted_passive_nodes(data);
            let allocated = hydrated.allocated_nodes.as_deref().unwrap_or(&[]);
            let class_name = hydrated
                .character
                .as_ref()
                .and_then(|c| c.class_name.as_deref());
            let ascendancy = resolve_ascendancy_id(
                data,
                hydrated
                    .character
                    .as_ref()
                    .and_then(|c| c.ascendancy_name.as_deref()),
            );
            let excl = exclusive_nodes_for(&hydrated, exclusive_nodes.as_deref());
            let jewel_sockets: Vec<u32> = hydrated
                .jewels
                .as_deref()
                .unwrap_or(&[])
                .iter()
                .map(|j| j.socket_node)
                .collect();
            let context = passive_planning_context(
                &nodes,
                allocated,
                class_name,
                &excl,
                &jewel_sockets,
                ascendancy,
                Some(&effects),
            );
            let mut evaluator = BuildVariantEvaluator::new(data, localize);
            let result =
                plan_passive_upgrades(&hydrated, &context, *points, *mode, &obj, &mut evaluator)?;
            Ok(PlanResponse::PlanPassives(result))
        }
        PlanRequest::PlanJewelPassives {
            request,
            candidates,
            points,
            mode,
            objective,
            objective_preset: preset,
            exclusive_nodes,
            catalog,
        } => {
            if !(1..=PASSIVE_POINT_LIMIT).contains(points) {
                return Err(ApiError::bad_request(format!(
                    "Passive point budget must be between 1 and {PASSIVE_POINT_LIMIT}"
                )));
            }
            let hydrated = hydrate_request(data, request)?;
            let obj = resolve_objective(objective.as_ref(), preset.as_deref())?;
            let trade_catalog = load_trade_catalog(data, game, catalog.as_ref())?;
            let extra_jewel_bases = jewel_trade_bases(data);
            let nodes = sorted_passive_nodes(data);
            let class_name = hydrated
                .character
                .as_ref()
                .and_then(|c| c.class_name.as_deref());
            let ascendancy = resolve_ascendancy_id(
                data,
                hydrated
                    .character
                    .as_ref()
                    .and_then(|c| c.ascendancy_name.as_deref()),
            );
            let excl = exclusive_nodes_for(&hydrated, exclusive_nodes.as_deref());
            let options = JewelPassivePlannerOptions {
                request: &hydrated,
                nodes: &nodes,
                class_name,
                ascendancy,
                exclusive_nodes: &excl,
                candidates,
                points: *points,
                mode: *mode,
                objective: &obj,
                catalog: &trade_catalog,
                extra_jewel_bases: &extra_jewel_bases,
            };
            let mut services = LiveEquipmentServices::new(data, game, localize);
            let mut evaluator = BuildVariantEvaluator::new(data, localize);
            let result = plan_jewel_passive_upgrades(&options, &mut services, &mut evaluator)?;
            Ok(PlanResponse::PlanJewelPassives(result))
        }
        PlanRequest::PlanEquipment {
            request,
            candidates,
            max_replacements,
            objective,
            objective_preset: preset,
            catalog,
        } => {
            let hydrated = hydrate_request(data, request)?;
            let trade_catalog = load_trade_catalog(data, game, catalog.as_ref())?;
            let obj = if objective.is_some() || preset.is_some() {
                Some(resolve_objective(objective.as_ref(), preset.as_deref())?)
            } else {
                None
            };
            let limit = max_replacements
                .unwrap_or_else(|| candidates.len().clamp(1, EQUIPMENT_MAX_REPLACEMENTS));
            let mut services = LiveEquipmentServices::new(data, game, localize);
            let mut evaluator = BuildVariantEvaluator::new(data, localize);
            let result = plan_equipment_upgrades(
                &hydrated,
                candidates,
                limit,
                obj.as_ref(),
                &trade_catalog,
                &mut services,
                &mut evaluator,
            )?;
            Ok(PlanResponse::PlanEquipment(result))
        }
        PlanRequest::FitEquipment {
            request,
            raw,
            slots,
            before,
            catalog,
        } => {
            let hydrated = hydrate_request(data, request)?;
            let trade_catalog = load_trade_catalog(data, game, catalog.as_ref())?;
            let before_stats = match before {
                Some(explicit) => explicit.clone(),
                None => calculate_planner_snapshot(data, &hydrated, localize)?
                    .display_stats
                    .into_iter()
                    .map(|s| FitStatValue {
                        id: s.id.as_str().to_owned(),
                        value: s.value.is_finite().then_some(s.value),
                    })
                    .collect(),
            };
            let mut services = LiveEquipmentServices::new(data, game, localize);
            let mut evaluator = BuildVariantEvaluator::new(data, localize);
            let result = fit_equipment(
                &hydrated,
                &before_stats,
                raw,
                slots,
                &trade_catalog,
                &mut services,
                &mut evaluator,
            )?;
            Ok(PlanResponse::FitEquipment(result))
        }
        PlanRequest::TradeWeights {
            request,
            slot,
            category,
            item_level,
            objective,
            objective_preset: preset,
            max_evaluations,
            catalog,
        } => {
            let max_evals = max_evaluations.unwrap_or(2048);
            if !(1..=MAX_TRADE_EVALUATIONS).contains(&max_evals) {
                return Err(ApiError::bad_request(format!(
                    "max_evaluations must be between 1 and {MAX_TRADE_EVALUATIONS}"
                )));
            }
            let hydrated = hydrate_request(data, request)?;
            let trade_catalog = load_trade_catalog(data, game, catalog.as_ref())?;
            let obj = resolve_objective(objective.as_ref(), preset.as_deref())?;
            let (_, result) = run_trade_slot(
                data,
                &hydrated,
                &trade_catalog,
                &TradeSlotParams {
                    slot,
                    category: category.as_deref(),
                    item_level: *item_level,
                    objective: &obj,
                    extra_stats: &[],
                    max_evaluations: max_evals,
                    beam_width: 6,
                    combinations: false,
                },
                localize,
            )?;
            Ok(PlanResponse::TradeWeights(result))
        }
        PlanRequest::OptimizeTradeAffixes {
            request,
            slot,
            category,
            item_level,
            objective,
            objective_preset: preset,
            max_evaluations,
            beam_width,
            combinations,
            catalog,
        } => {
            let max_evals = max_evaluations.unwrap_or(768);
            if !(1..=MAX_TRADE_EVALUATIONS).contains(&max_evals) {
                return Err(ApiError::bad_request(format!(
                    "max_evaluations must be between 1 and {MAX_TRADE_EVALUATIONS}"
                )));
            }
            let width = beam_width.unwrap_or(6);
            if !(1..=MAX_BEAM_WIDTH).contains(&width) {
                return Err(ApiError::bad_request(format!(
                    "beam_width must be between 1 and {MAX_BEAM_WIDTH}"
                )));
            }
            let hydrated = hydrate_request(data, request)?;
            let trade_catalog = load_trade_catalog(data, game, catalog.as_ref())?;
            let obj = resolve_objective(objective.as_ref(), preset.as_deref())?;
            let (_, result) = run_trade_slot(
                data,
                &hydrated,
                &trade_catalog,
                &TradeSlotParams {
                    slot,
                    category: category.as_deref(),
                    item_level: *item_level,
                    objective: &obj,
                    extra_stats: &[],
                    max_evaluations: max_evals,
                    beam_width: width,
                    combinations: *combinations,
                },
                localize,
            )?;
            Ok(PlanResponse::OptimizeTradeAffixes(result))
        }
        PlanRequest::ScoreTradeItems {
            items,
            weighted,
            templates,
            catalog,
        } => {
            if items.len() > MAX_SCORE_ITEMS {
                return Err(ApiError::bad_request(format!(
                    "too many items to score (maximum {MAX_SCORE_ITEMS})"
                )));
            }
            let weighted_templates: Vec<TradeStatTemplate> =
                weighted.iter().map(|w| w.template.clone()).collect();
            let loaded_catalog = if templates.is_none() && (catalog.is_some() || game.is_some()) {
                Some(load_trade_catalog(data, game, catalog.as_ref())?)
            } else {
                None
            };
            let empty_aliases = BTreeMap::new();
            let mut per_category_cache: BTreeMap<(String, Option<bool>), Vec<TradeStatTemplate>> =
                BTreeMap::new();
            let scores = items
                .iter()
                .map(|text| {
                    let normalized = localize(text);
                    if let Some(explicit) = templates {
                        return score_equipment(&normalized, weighted, explicit);
                    }
                    if let Some(cat) = &loaded_catalog
                        && let Some(base) = find_base_in_catalog(&normalized, cat, &empty_aliases)
                    {
                        let jtype = (base.category == "jewel").then(|| jewel_search_type(base));
                        let cache_key = (
                            base.category.clone(),
                            jtype.map(|jt| {
                                matches!(jt, crate::planner::trade::JewelSearchType::Radius)
                            }),
                        );
                        let scoped = per_category_cache.entry(cache_key).or_insert_with(|| {
                            let mut list = weighted_templates.clone();
                            for m in category_affix_tiers(cat, &base.category, u32::MAX, jtype) {
                                list.extend(m.stats);
                            }
                            for m in category_search_mods(cat, &base.category, u32::MAX, jtype) {
                                list.extend(m.stats);
                            }
                            list
                        });
                        return score_equipment(&normalized, weighted, scoped);
                    }
                    // When the item base cannot be scoped to one category, match only against
                    // the caller's weighted templates rather than mixing conflicting cross-category
                    // local/global stat IDs.
                    score_equipment(&normalized, weighted, &weighted_templates)
                })
                .collect();
            Ok(PlanResponse::ScoreTradeItems { scores })
        }
        PlanRequest::TradePriority {
            results,
            request,
            slots,
            objective,
            objective_preset: preset,
            damage_stat,
            max_evaluations_per_slot,
            catalog,
        } => {
            let obj = resolve_objective(objective.as_ref(), preset.as_deref())?;
            let mut inferred_damage_stat: Option<&'static str> = None;
            let analyses = if let Some(existing) = results {
                existing.clone()
            } else if let Some(build_req) = request {
                let eval_cap = max_evaluations_per_slot.unwrap_or(768);
                if !(1..=MAX_TRADE_EVALUATIONS).contains(&eval_cap) {
                    return Err(ApiError::bad_request(format!(
                        "max_evaluations_per_slot must be between 1 and {MAX_TRADE_EVALUATIONS}"
                    )));
                }
                let mut unique_slots = Vec::new();
                let mut seen_slots = BTreeSet::new();
                for slot in slots {
                    if seen_slots.insert(slot.as_str()) {
                        unique_slots.push(slot);
                    }
                }
                if unique_slots.len() > MAX_PRIORITY_SLOTS {
                    return Err(ApiError::bad_request(format!(
                        "too many slots for trade_priority (maximum {MAX_PRIORITY_SLOTS})"
                    )));
                }
                let hydrated = hydrate_request(data, build_req)?;
                let trade_catalog = load_trade_catalog(data, game, catalog.as_ref())?;
                let extra_stats: Vec<&str> = damage_stat
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .into_iter()
                    .collect();
                let mut map = BTreeMap::new();
                for slot in unique_slots {
                    if slot == "gems" {
                        let group_idx = resolve_group_index(data, &hydrated, None, localize);
                        let mut evaluator = BuildVariantEvaluator::new(data, localize);
                        match plan_gem_upgrades_with_stats(
                            data,
                            &hydrated,
                            &trade_catalog,
                            group_idx,
                            &obj,
                            &extra_stats,
                            &mut evaluator,
                        ) {
                            Ok(plans) => {
                                if inferred_damage_stat.is_none()
                                    && let Some(base) =
                                        plans.iter().find_map(|p| p.baseline.as_ref())
                                    && base.get("TotalDPS").copied().unwrap_or(0.0) <= 0.0
                                    && base.get("MainMinionDPS").copied().unwrap_or(0.0) > 0.0
                                {
                                    inferred_damage_stat = Some("MainMinionDPS");
                                }
                                map.insert(
                                    slot.clone(),
                                    PositionAnalysis {
                                        category: None,
                                        weights: None,
                                        gems: Some(plans),
                                        error: None,
                                    },
                                );
                            }
                            Err(err) => {
                                map.insert(
                                    slot.clone(),
                                    PositionAnalysis {
                                        error: Some(err.message),
                                        ..Default::default()
                                    },
                                );
                            }
                        }
                    } else {
                        match run_trade_slot(
                            data,
                            &hydrated,
                            &trade_catalog,
                            &TradeSlotParams {
                                slot,
                                category: None,
                                item_level: None,
                                objective: &obj,
                                extra_stats: &extra_stats,
                                max_evaluations: eval_cap,
                                beam_width: 6,
                                combinations: true,
                            },
                            localize,
                        ) {
                            Ok((cat, weights)) => {
                                if inferred_damage_stat.is_none()
                                    && weights.baseline.get("TotalDPS").copied().unwrap_or(0.0)
                                        <= 0.0
                                    && weights
                                        .baseline
                                        .get("MainMinionDPS")
                                        .copied()
                                        .unwrap_or(0.0)
                                        > 0.0
                                {
                                    inferred_damage_stat = Some("MainMinionDPS");
                                }
                                map.insert(
                                    slot.clone(),
                                    PositionAnalysis {
                                        category: Some(cat),
                                        weights: Some(weights),
                                        gems: None,
                                        error: None,
                                    },
                                );
                            }
                            Err(err) => {
                                map.insert(
                                    slot.clone(),
                                    PositionAnalysis {
                                        error: Some(err.message),
                                        ..Default::default()
                                    },
                                );
                            }
                        }
                    }
                }
                map
            } else {
                return Err(ApiError::bad_request(
                    "trade_priority requires either `results` or `request` + `slots`",
                ));
            };
            let dmg_stat = damage_stat
                .as_deref()
                .or(inferred_damage_stat)
                .unwrap_or("TotalDPS");
            let positions = rank_upgrade_positions(&analyses, &obj, dmg_stat);
            Ok(PlanResponse::TradePriority {
                positions,
                analyses,
            })
        }
        PlanRequest::PlanGemUpgrades {
            request,
            group_index,
            objective,
            objective_preset: preset,
            catalog,
        } => {
            let mut hydrated = hydrate_request(data, request)?;
            let trade_catalog = load_trade_catalog(data, game, catalog.as_ref())?;
            let group_idx = resolve_group_index(data, &hydrated, *group_index, localize);
            let obj = resolve_objective(objective.as_ref(), preset.as_deref())?;
            if group_index.is_some() && !is_full_dps_stat(&obj.stat) {
                hydrated.main_socket_group = Some(group_idx);
            }
            let mut evaluator = BuildVariantEvaluator::new(data, localize);
            let plans = plan_gem_upgrades(
                data,
                &hydrated,
                &trade_catalog,
                group_idx,
                &obj,
                &mut evaluator,
            )?;
            Ok(PlanResponse::PlanGemUpgrades { plans })
        }
        PlanRequest::BuildTradeUrl {
            league,
            weighted,
            options,
        } => {
            let query = build_trade_query(weighted, options)?;
            let url = encode_trade_url_from_query(league, &query, options.realm)?;
            Ok(PlanResponse::BuildTradeUrl { url, query })
        }
        PlanRequest::BuildGemTradeUrl {
            league,
            gem,
            options,
        } => {
            let url = gem_trade_url(league, gem, options)?;
            Ok(PlanResponse::BuildGemTradeUrl { url })
        }
        PlanRequest::CompareBuilds(cmp_req) => {
            let response = compare_builds(data, cmp_req, localize)?;
            Ok(PlanResponse::CompareBuilds(Box::new(response)))
        }
        PlanRequest::CraftBaseText {
            base,
            base_name,
            rarity,
            item_level,
            quality,
            catalog,
        } => {
            let spec = match base {
                Some(explicit) => explicit.clone(),
                None => {
                    let name = base_name.as_deref().ok_or_else(|| {
                        ApiError::bad_request("craft_base_text requires `base` or `base_name`")
                    })?;
                    let trade_catalog = load_trade_catalog(data, game, catalog.as_ref())?;
                    if let Some(found) = trade_catalog
                        .bases
                        .iter()
                        .find(|b| b.name.eq_ignore_ascii_case(name))
                    {
                        CraftBaseSpec {
                            name: found.name.clone(),
                            level: found.level,
                            requirement_known: found.requirement_known,
                            implicits: found.implicits.clone(),
                            affix_limit: found.affix_limit,
                            radius: found.radius.clone(),
                        }
                    } else if let Some(found) = data.base_items.get(name) {
                        CraftBaseSpec {
                            name: found.name.clone(),
                            level: found.drop_level,
                            requirement_known: Some(true),
                            implicits: found.implicits.clone(),
                            affix_limit: None,
                            radius: None,
                        }
                    } else {
                        return Err(ApiError::bad_request(format!("unknown base item: {name}")));
                    }
                }
            };
            let text = base_draft_text(&spec, rarity, *item_level, *quality)?;
            Ok(PlanResponse::CraftBaseText { text })
        }
        PlanRequest::EditItemLines {
            text,
            rows,
            edits,
            added,
        } => {
            let edit_rows = match rows {
                Some(explicit) => explicit.clone(),
                None => classify_and_build_edit_rows(text),
            };
            let next_text = write_item_edits(text, &edit_rows, edits, added)?;
            let next_rows = classify_and_build_edit_rows(&next_text);
            Ok(PlanResponse::EditItemLines {
                text: next_text,
                rows: next_rows,
            })
        }
        PlanRequest::ResolveConfig(cfg_req) => {
            let response = resolve_config_options(data, game, cfg_req, localize)?;
            Ok(PlanResponse::ResolveConfig(response))
        }
    }
}

/// JSON planner entry point operating directly on [`BuildData`].
/// Serializes either [`PlanResponse`] or an [`ApiError`] JSON envelope.
pub fn plan_json(data: &BuildData, request_json: &str) -> String {
    match plan_json_with_data(
        request_json,
        || Ok(data),
        || Ok::<Option<&GameData>, ApiError>(None),
        str::to_owned,
    ) {
        Ok(json) => json,
        Err(err) => err.into_json(),
    }
}

/// JSON planner entry point for hosts (`pobr-wasm` / `pobr-cli`) providing lazy [`BuildData`],
/// optional [`GameData`], and localized item-text normalization.
pub fn plan_json_with_data<D, G>(
    request_json: &str,
    get_data: impl FnOnce() -> Result<D, ApiError>,
    get_game: impl FnOnce() -> Result<Option<G>, ApiError>,
    localize: impl Fn(&str) -> String + Copy,
) -> Result<String, ApiError>
where
    D: std::ops::Deref<Target = BuildData>,
    G: std::ops::Deref<Target = GameData>,
{
    let req: PlanRequest = serde_json::from_slice(request_json.as_bytes())
        .map_err(|e| ApiError::bad_request(format!("invalid plan request json: {e}")))?;
    let data = get_data()?;
    let game = get_game()?;
    let response = plan_with_game(&data, game.as_deref(), &req, localize)?;
    serde_json::to_string(&response).map_err(|e| ApiError::from(format!("serialize: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn plan_request_deserializes_integer_keyed_maps_over_json() {
        // Hydrated CalculateBuildRequest with attribute_choices, variant_overrides,
        // tattoo_runes, and jewel timeless_choices (all u32-keyed BTreeMaps).
        let payload = json!({
            "kind": "optimize_supports",
            "request": {
                "character": { "class_name": "Sorceress", "level": 90 },
                "allocated_nodes": [1433, 2000],
                "attribute_choices": { "1433": "int" },
                "variant_overrides": { "2000": 3 },
                "tattoo_runes": { "1433": "Iron Rune" },
                "jewels": [{
                    "socket_node": 500,
                    "text": "Rarity: RARE\nTest\nRuby",
                    "timeless_choices": { "501": "NotableA" }
                }]
            }
        });
        let req: PlanRequest =
            serde_json::from_value(payload).expect("deserialize optimize_supports");
        let PlanRequest::OptimizeSupports {
            request,
            include_lineage,
            ..
        } = req
        else {
            panic!("expected OptimizeSupports");
        };
        assert!(include_lineage, "default_true must still apply");
        assert_eq!(
            request
                .attribute_choices
                .as_ref()
                .and_then(|m| m.get(&1433))
                .map(String::as_str),
            Some("int")
        );
        assert_eq!(
            request
                .variant_overrides
                .as_ref()
                .and_then(|m| m.get(&2000))
                .copied(),
            Some(3)
        );
        assert_eq!(
            request
                .tattoo_runes
                .as_ref()
                .and_then(|m| m.get("1433"))
                .map(String::as_str),
            Some("Iron Rune")
        );
        assert_eq!(
            request
                .jewels
                .as_ref()
                .and_then(|j| j.first())
                .and_then(|j| j.timeless_choices.get(&501))
                .map(String::as_str),
            Some("NotableA")
        );

        // EditItemLines with usize-keyed `edits` map.
        let edit_payload = json!({
            "kind": "edit_item_lines",
            "text": "Rarity: RARE\nLoop\nIron Ring\n--------\n+40 to maximum Life",
            "edits": { "4": "+70 to maximum Life", "5": null },
            "added": ["+20% to Fire Resistance"]
        });
        let edit_req: PlanRequest =
            serde_json::from_value(edit_payload).expect("deserialize edit_item_lines");
        let PlanRequest::EditItemLines { edits, added, .. } = edit_req else {
            panic!("expected EditItemLines");
        };
        assert_eq!(
            edits.get(&4),
            Some(&Some("+70 to maximum Life".to_string()))
        );
        assert_eq!(edits.get(&5), Some(&None));
        assert_eq!(added, vec!["+20% to Fire Resistance"]);

        // Tuple variants (`compare_builds`, `resolve_config`) with empty/nested u32 maps.
        let cmp_payload = json!({
            "kind": "compare_builds",
            "a": { "attribute_choices": { "10": "str" } },
            "b": { "attribute_choices": { "10": "dex" } },
            "basis": "a"
        });
        let cmp_req: PlanRequest =
            serde_json::from_value(cmp_payload).expect("deserialize compare_builds");
        assert!(matches!(cmp_req, PlanRequest::CompareBuilds(_)));

        let cfg_req: PlanRequest = serde_json::from_value(json!({ "kind": "resolve_config" }))
            .expect("deserialize empty resolve_config");
        assert!(matches!(cfg_req, PlanRequest::ResolveConfig(_)));

        // Missing or unknown `kind` produces descriptive errors.
        assert!(serde_json::from_value::<PlanRequest>(json!({})).is_err());
        assert!(serde_json::from_value::<PlanRequest>(json!({ "kind": "bogus" })).is_err());
    }
}
