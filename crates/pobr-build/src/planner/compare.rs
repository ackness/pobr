//! Whole-build comparison, stat diffing, weapon-set normalization, and structural diffs.
//!
//! Mirrors `web/src/lib/compare.ts`, `web/src/lib/weaponSets.ts`, and the stat-format
//! classification in `web/src/lib/statDisplay.ts` with deterministic ordering.

use std::collections::{BTreeMap, BTreeSet};

use pobr_data::catalog::{PassiveNodeDef, PassiveNodeKind};
use pobr_data::display_stat::{DisplayStatCategory, DisplayStatValue, StatValueType};
use serde::{Deserialize, Serialize};

use super::objective::{calculate_planner_snapshot, cmp_f64_desc};
use super::passive::implicit_class_starts;
use crate::api::ApiError;
use crate::api::decode::build_to_json;
use crate::api::request::{
    CalculateBuildRequest, JewelInput, SlotItemInput, SocketGroupInput, UtilitySlotInput,
    WeaponSwapInput,
};
use crate::breakdown::MainSkillBreakdown;
use crate::jewel_tree::PassiveJewelState;
use crate::{BuildData, decode_pob_code};

/// Passive node ID for Manifold Master (`enable_third_weapon_set`).
pub const THIRD_WEAPON_SET_NODE: u32 = 50042;

/// Stat delta threshold below which float noise is treated as unchanged.
pub const STAT_CHANGE_EPSILON: f64 = 0.005;

/// Config comparison basis: compare each build under its own configuration or share A's config.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConfigBasis {
    #[default]
    Own,
    A,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StatFormat {
    Int,
    Float2,
    Percent,
    Rate,
    Modifier,
    Pierce,
    ChanceMultiplier,
}

/// Returns `true` for stats whose delta is expressed in percentage points rather than relative %.
pub fn is_percentage_stat(format: StatFormat) -> bool {
    matches!(
        format,
        StatFormat::Percent | StatFormat::Modifier | StatFormat::ChanceMultiplier
    )
}

/// Sidebar-defined display format overrides (matching `web/src/lib/statDisplay.ts`).
fn sidebar_stat_format(stat: &str) -> Option<StatFormat> {
    match stat {
        "CritBifurcates" => Some(StatFormat::ChanceMultiplier),
        "CritMultiplier" | "EffectiveMovementSpeedMod" | "MovementSpeedWhileUsingSkill" => {
            Some(StatFormat::Modifier)
        }
        "PierceCount" => Some(StatFormat::Pierce),
        "HitSpeed" | "ActionRate" | "FiringRate" => Some(StatFormat::Rate),
        "MainHandAccuracy"
        | "OffHandAccuracy"
        | "ManaCost"
        | "Life"
        | "Mana"
        | "EnergyShield"
        | "Spirit"
        | "SpiritUnreserved"
        | "Ward"
        | "MaximumNightguard"
        | "Rage"
        | "RageOnLifeFlaskExpiry"
        | "RageOnIgniteHit"
        | "RageOnLifeFlaskUse"
        | "RageOnSpellHit"
        | "PowerChargeOnInfusionConsumption"
        | "MaximumDarkness"
        | "Killstreak"
        | "ReapersTouch"
        | "OfferingLife"
        | "Armour"
        | "Evasion"
        | "StunThreshold"
        | "ArmourBreakTaken"
        | "TotalEHP"
        | "PhysicalMaxHit"
        | "FireMaxHit"
        | "ColdMaxHit"
        | "LightningMaxHit"
        | "ChaosMaxHit"
        | "SpellCastEnergyShieldSacrifice"
        | "GuardOnSavageHit"
        | "DodgeRollLifeSacrifice"
        | "DodgeRollGuardFromLife"
        | "DodgeRollGuardFromMissingES"
        | "WarcryLifeRecovery"
        | "WarcryManaRecovery"
        | "BannerLifeRecovery"
        | "BannerManaRecovery"
        | "PresenceDeathLifeRecovery"
        | "PresenceDeathManaRecovery"
        | "MinionRevivalLifeRecovery"
        | "CompanionRevivalLifeRecovery"
        | "LowLifeTriggerLifeRecovery"
        | "ComboExpendedLifeRecovery"
        | "EnduranceChargeConsumeLifeRecovery"
        | "PowerChargeConsumeManaRecovery"
        | "Str"
        | "Dex"
        | "Int"
        | "ActiveMinionLimit"
        | "DifferentCompanionAllowance"
        | "UniqueTamedBeastLimit"
        | "ShadeLife"
        | "ShadeLimit"
        | "TrapLimit"
        | "OrbLimit"
        | "AdditionalOrbLimit"
        | "FinalStrikesInSuccession"
        | "WitheredStacksEffective"
        | "MeleeSplashTargets"
        | "IgniteSpreadTargets"
        | "CurseSpreadTargets"
        | "CurseSpreadApplications"
        | "ReqStr"
        | "ReqDex"
        | "ReqInt"
        | "StoredUses" => Some(StatFormat::Int),
        _ => None,
    }
}

/// Resolves the canonical display format for a stat ID using the engine's display catalog.
pub fn stat_format(stat: &str) -> StatFormat {
    let canonical = match stat {
        "MainMinionDPS" | "MainSkillHitDPS" => "TotalDPS",
        "MainSkillDotDPS" => "TotalDotDPS",
        "MainSkillCombinedDPS" => "CombinedDPS",
        other => other,
    };
    if let Some(def) = crate::display::catalog::display_catalog_ref()
        .iter()
        .find(|entry| entry.id.as_str() == canonical)
    {
        match def.value_type {
            StatValueType::Percent => return StatFormat::Percent,
            StatValueType::TimeSeconds => return StatFormat::Float2,
            _ => {}
        }
    }
    sidebar_stat_format(stat).unwrap_or(StatFormat::Float2)
}

/// Stats that require a selected main skill (`Offence` + `Skill mechanics` sections plus `CombinedDPS`/`TotalDPS`).
const SKILL_REQUIRING_STATS: &[&str] = &[
    "CombinedDPS",
    "TotalDPS",
    // Offence section
    "DecayDPS",
    "DecayInflictedPerSecond",
    "MirageBurningGroundDPS",
    "ReservationDPS",
    "MirageDPS",
    "BurningGroundDPS",
    "ExplodeChance",
    "CombinedAvgToMonsterLife",
    "CritBifurcates",
    "AverageDamage",
    "AverageBurstDamage",
    "CombinedAvg",
    "HitSpeed",
    "IgniteDamage",
    "BleedDamage",
    "PoisonDamage",
    "WithIgniteDPS",
    "WithBleedDPS",
    "WithPoisonDPS",
    "MainHandAccuracy",
    "OffHandAccuracy",
    "AccuracyHitChanceUncapped",
    "QuantityMultiplier",
    "TotalDotDPS",
    "TotalHitAvg",
    "ActionRate",
    "HitChance",
    "CritChance",
    "CritMultiplier",
    "IgniteDPS",
    "BleedDPS",
    "PoisonDPS",
    "ManaCost",
    "PreEffectiveCritChance",
    "TotalDot",
    "WithDotDPS",
    "CullingDPS",
    "MeleeSplashSecondaryDPS",
    "IgniteSpreadTotalDamage",
    "PurifyExplosionBaseDamage",
    "OverkillNearbyDamage",
    "HitThornsChance",
    "HitThornsAverageDamage",
    "DecimatingStrikeActive",
    "CritKillExplodeLifePercent",
    "BlockCorruptedBloodDPS",
    "BlockCorruptedBloodDuration",
    // Skill mechanics section
    "MovementSpeedWhileUsingSkill",
    "AuraEffectMod",
    "CurseEffectMod",
    "ActiveMinionLimit",
    "DifferentCompanionAllowance",
    "UniqueTamedBeastLimit",
    "ShadeLife",
    "ShadeLimit",
    "ShadeDuration",
    "TrapLimit",
    "OrbLimit",
    "AdditionalOrbLimit",
    "BannerLinger",
    "BannerExpiryGlory",
    "ValourPerGloryUse",
    "GloryPerWarcry",
    "GloryPerTwoSeconds",
    "GloryPerSecondAfterLifeFlask",
    "GloryPerBoostedSkill",
    "GloryPerKill",
    "GloryPerRareOrUniqueInterval",
    "ValourPerRareOrUniqueInterval",
    "GloryGenerationModifier",
    "BoostedIntimidateChance",
    "BoostedIntimidateMagnitude",
    "IntimidateOnHitChance",
    "IntimidateOnHitMagnitude",
    "CrossbowNotConsumeAmmoChance",
    "WarcryExplodeCorpsePercent",
    "AttackAggravateChance",
    "OpeningBlowFreezeChance",
    "SunderArmourChance",
    "CorruptedBloodPerHit",
    "ChargePreservationChance",
    "InfusionPreservationChance",
    "ElementalInfusionDuration",
    "NeurotoxinBuildupPerSpectralImpale",
    "FinalStrikesInSuccession",
    "ExtraSpellRepeatChance",
    "CascadableSpellEchoChance",
    "ReadyStanceSwordEchoChance",
    "RearmChance",
    "FirstStealthTrapRearmChance",
    "SecondStealthTrapRearmChance",
    "ThirdStealthTrapRearmChance",
    "AdditionalHazardFreezeUses",
    "AdditionalHazardElectrocuteUses",
    "DoubleProjectileChance",
    "AftershockChance",
    "AftershockHits",
    "AftershockAreaMod",
    "AftershockRadiusMetres",
    "AdditionalFissureChance",
    "AdditionalFissureBranchChance",
    "ArmourBreakDuration",
    "ArmourBreakMaimActive",
    "EnemyLifeRegenerationBlocked",
    "EnemyLifeRegeneration",
    "WitheredStacksEffective",
    "WitheredStacksPersist",
    "AbyssalWastingActive",
    "AbyssalWastingPersists",
    "MeleeSplashTargets",
    "IgniteSpreadDelay",
    "IgniteSpreadTargets",
    "CurseSpreadTargets",
    "CurseSpreadApplications",
    "CrushingBlowPrimedThreshold",
    "CrushingBlowHeavyStuns",
    "CompanionReviveTime",
    "MinionRevivalSpeedModifier",
    "PurifyOnKillingBlowChance",
    "Duration",
    "DurationSecondary",
    "AuraDuration",
    "ReserveDuration",
    "AreaOfEffectRadiusMetres",
    "PierceCount",
    "ForkCount",
    "ChainMax",
    "SplitCount",
    "BounceCount",
    "TerrainChainChance",
    "DetonationTime",
    "MeleeStrikeRange",
    "DecayTransferredOnKill",
    "ReqStr",
    "ReqDex",
    "ReqInt",
    "ManaPercentCost",
    "ManaPercentPerSecondCost",
    "ManaPerSecondCost",
    "ManaCostSelfDamage",
    "LifePercentCost",
    "LifePercentPerSecondCost",
    "LifePerSecondCost",
    "ESCost",
    "ESPercentCost",
    "ESPercentPerSecondCost",
    "ESPerSecondCost",
    "WardCost",
    "WardPercentCost",
    "WardPercentPerSecondCost",
    "WardPerSecondCost",
    "RageCost",
    "RagePerSecondCost",
    "TotalTotemPlacementTime",
    "TrapThrowingTime",
    "TrapThrowCount",
    "MineLayingTime",
    "MineThrowCount",
    "WarcryCastTime",
    "ChannelTimeToTrigger",
    "ChannelTime",
    "StoredUses",
    "FiringRate",
    "ReloadTime",
    "ProjectileSpeedMod",
];

pub fn is_skill_requiring_stat(id: &str) -> bool {
    SKILL_REQUIRING_STATS.contains(&id)
}

/// Stat entry for comparison inputs (preserving finite values vs explicit null/unbounded).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StatInput {
    pub id: String,
    pub value: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<DisplayStatCategory>,
}

impl From<&DisplayStatValue> for StatInput {
    fn from(stat: &DisplayStatValue) -> Self {
        Self {
            id: stat.id.as_str().to_owned(),
            value: stat.value.is_finite().then_some(stat.value),
            category: Some(stat.category.clone()),
        }
    }
}

/// Per-stat comparison result preserving three-state presence:
/// - `None` (omitted in JSON): stat absent on that side (`undefined` in JS)
/// - `Some(None)` (`null` in JSON): stat present but unbounded/null (`∞` or explicit `null`)
/// - `Some(Some(x))`: finite numeric value
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StatComparison {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before: Option<Option<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after: Option<Option<f64>>,
    pub delta: Option<f64>,
    pub percent: Option<f64>,
    pub changed: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DiffEntry {
    pub id: String,
    pub before: f64,
    pub after: f64,
    pub delta: f64,
}

fn canonical_stat_value(v: Option<f64>) -> Option<f64> {
    v.filter(|n| n.is_finite())
}

fn same_raw_stat_presence(a: Option<Option<f64>>, b: Option<Option<f64>>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(None), Some(None)) => true,
        (Some(Some(x)), Some(Some(y))) => x.to_bits() == y.to_bits() || (x == 0.0 && y == 0.0),
        _ => false,
    }
}

/// Compares two stat lists without inventing zeroes for missing, null, or unbounded stats.
pub fn compare_stats(before: &[StatInput], after: &[StatInput]) -> Vec<StatComparison> {
    let mut order = Vec::new();
    let mut seen = BTreeSet::new();
    let mut map_a: BTreeMap<&str, Option<f64>> = BTreeMap::new();
    let mut map_b: BTreeMap<&str, Option<f64>> = BTreeMap::new();

    for stat in before {
        if seen.insert(stat.id.as_str()) {
            order.push(stat.id.as_str());
        }
        map_a.insert(stat.id.as_str(), canonical_stat_value(stat.value));
    }
    for stat in after {
        if seen.insert(stat.id.as_str()) {
            order.push(stat.id.as_str());
        }
        map_b.insert(stat.id.as_str(), canonical_stat_value(stat.value));
    }

    order
        .into_iter()
        .map(|id| {
            let before_val = map_a.get(id).copied();
            let after_val = map_b.get(id).copied();
            let format = stat_format(id);
            let unbounded_pierce = format == StatFormat::Pierce
                && (matches!(before_val, Some(Some(v)) if v >= 100.0)
                    || matches!(after_val, Some(Some(v)) if v >= 100.0));
            let delta = match (before_val, after_val) {
                (Some(Some(a)), Some(Some(b))) if !unbounded_pierce => Some(b - a),
                _ => None,
            };
            let percent = match (delta, before_val) {
                (Some(d), Some(Some(a))) if a != 0.0 && !is_percentage_stat(format) => {
                    Some(d / a.abs() * 100.0)
                }
                _ => None,
            };
            let changed = match delta {
                Some(d) => d.abs() >= STAT_CHANGE_EPSILON,
                None => !same_raw_stat_presence(before_val, after_val),
            };
            StatComparison {
                id: id.to_owned(),
                before: before_val,
                after: after_val,
                delta,
                percent,
                changed,
            }
        })
        .collect()
}

/// Non-zero finite differences sorted by descending magnitude (`|delta|`) then stat ID.
pub fn diff_stats(before: &[StatInput], after: &[StatInput]) -> Vec<DiffEntry> {
    let mut entries: Vec<DiffEntry> = compare_stats(before, after)
        .into_iter()
        .filter_map(|row| {
            if !row.changed {
                return None;
            }
            let delta = row.delta?;
            let before = row.before.flatten()?;
            let after = row.after.flatten()?;
            Some(DiffEntry {
                id: row.id,
                before,
                after,
                delta,
            })
        })
        .collect();
    entries
        .sort_by(|a, b| cmp_f64_desc(a.delta.abs(), b.delta.abs()).then_with(|| a.id.cmp(&b.id)));
    entries
}

/// Normalizes two calculation requests for side-by-side comparison.
///
/// Forces `mode_effective = Some(true)` and `config_context = false` on both sides.
/// Under [`ConfigBasis::A`], copies A's config/enemy/party/custom modifiers onto B while
/// preserving B's `main_socket_group` and build contents.
pub fn comparison_requests(
    a: &CalculateBuildRequest,
    b: &CalculateBuildRequest,
    basis: ConfigBasis,
) -> (CalculateBuildRequest, CalculateBuildRequest) {
    let mut own_a = a.clone();
    own_a.mode_effective = Some(true);
    own_a.config_context = false;

    let mut own_b = b.clone();
    own_b.mode_effective = Some(true);
    own_b.config_context = false;

    if basis == ConfigBasis::A {
        own_b.enemy_tier = a.enemy_tier.clone();
        own_b.config_inputs = a.config_inputs.clone();
        own_b.party = a.party.clone();
        own_b.extra_modifiers = a.extra_modifiers.clone();
        own_b.custom_modifier_blocks = a.custom_modifier_blocks.clone();
    }
    (own_a, own_b)
}

/// Filters skill-requiring stats when `main_skill` is absent and appends `MainSkill*DPS` rows
/// when `main_skill` is present.
pub fn comparison_stats(
    stats: &[DisplayStatValue],
    main_skill: Option<&MainSkillBreakdown>,
) -> Vec<StatInput> {
    let mut out: Vec<StatInput> = stats
        .iter()
        .filter(|stat| main_skill.is_some() || !is_skill_requiring_stat(stat.id.as_str()))
        .map(StatInput::from)
        .collect();
    if let Some(main) = main_skill {
        out.push(StatInput {
            id: "MainSkillHitDPS".to_owned(),
            value: main.hit_dps.is_finite().then_some(main.hit_dps),
            category: Some(DisplayStatCategory::Offence),
        });
        out.push(StatInput {
            id: "MainSkillDotDPS".to_owned(),
            value: main.dot_dps.is_finite().then_some(main.dot_dps),
            category: Some(DisplayStatCategory::Offence),
        });
        out.push(StatInput {
            id: "MainSkillCombinedDPS".to_owned(),
            value: main.combined_dps.is_finite().then_some(main.combined_dps),
            category: Some(DisplayStatCategory::Offence),
        });
    }
    out
}

/// Returns the two inactive weapon sets in canonical swap-slot order `(alternate, third)`.
pub fn other_weapon_sets(active: u8) -> (u8, u8) {
    match active {
        1 => (2, 3),
        2 => (1, 3),
        _ => (1, 2),
    }
}

fn is_weapon_slot(slot: &str) -> bool {
    matches!(slot, "weapon1" | "weapon2")
}

/// Comparable build snapshot covering items, flasks/charms, limbs, weapon swap, skills,
/// tree allocations, jewels, and config inputs.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct CompareBuildState {
    pub items: Vec<SlotItemInput>,
    pub flasks: Vec<UtilitySlotInput>,
    pub limbs: Vec<SlotItemInput>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weapon_swap: Option<WeaponSwapInput>,
    pub socket_groups: Vec<SocketGroupInput>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub main_socket_group: Option<usize>,
    pub allocated_nodes: Vec<u32>,
    pub attribute_choices: BTreeMap<u32, String>,
    pub jewels: Vec<JewelInput>,
    pub config_inputs: BTreeMap<String, serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enemy_tier: Option<String>,
    pub extra_modifiers: Vec<String>,
}

pub fn has_third_weapon_set(state: &CompareBuildState) -> bool {
    state.allocated_nodes.contains(&THIRD_WEAPON_SET_NODE)
        || state.weapon_swap.as_ref().is_some_and(|swap| {
            swap.active == 3
                || swap.third_items.as_ref().is_some_and(|v| !v.is_empty())
                || swap
                    .third_exclusive_nodes
                    .as_ref()
                    .is_some_and(|v| !v.is_empty())
        })
        || state.socket_groups.iter().any(|group| {
            group.weapon_set == Some(3) || group.weapon_set_mask.is_some_and(|mask| mask[2])
        })
}

/// Switches a build state's active weapon set to `target` (`1 | 2 | 3`) without leaking
/// weapon-set items or exclusive passives across sets.
pub fn switch_weapons(state: &CompareBuildState, target: u8) -> CompareBuildState {
    let target = target.clamp(1, 3);
    let swap = state.weapon_swap.clone().unwrap_or(WeaponSwapInput {
        active: 1,
        alternate_items: Vec::new(),
        third_items: None,
        exclusive_nodes: [Vec::new(), Vec::new()],
        third_exclusive_nodes: None,
    });
    if swap.active == target {
        return state.clone();
    }
    let (old_alt, old_third) = other_weapon_sets(swap.active);
    let mut weapons_by_set: [Vec<SlotItemInput>; 4] =
        [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
    weapons_by_set[usize::from(swap.active.clamp(1, 3))] = state
        .items
        .iter()
        .filter(|item| is_weapon_slot(&item.slot))
        .cloned()
        .collect();
    weapons_by_set[usize::from(old_alt)] = swap
        .alternate_items
        .iter()
        .filter(|item| is_weapon_slot(&item.slot))
        .cloned()
        .collect();
    weapons_by_set[usize::from(old_third)] = swap
        .third_items
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .filter(|item| is_weapon_slot(&item.slot))
        .cloned()
        .collect();

    let opaque_alt: Vec<SlotItemInput> = swap
        .alternate_items
        .iter()
        .filter(|item| !is_weapon_slot(&item.slot))
        .cloned()
        .collect();
    let opaque_third: Vec<SlotItemInput> = swap
        .third_items
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .filter(|item| !is_weapon_slot(&item.slot))
        .cloned()
        .collect();

    let (new_alt, new_third) = other_weapon_sets(target);
    let all_exclusive = swap.all_exclusive_nodes();
    let mut next_alt = weapons_by_set[usize::from(new_alt)].clone();
    next_alt.extend(opaque_alt);
    let mut next_third = weapons_by_set[usize::from(new_third)].clone();
    next_third.extend(opaque_third);
    let keep_third = target == 3 || swap.third_items.is_some() || !next_third.is_empty();

    let mut next_items: Vec<SlotItemInput> = state
        .items
        .iter()
        .filter(|item| !is_weapon_slot(&item.slot))
        .cloned()
        .collect();
    next_items.extend(weapons_by_set[usize::from(target)].clone());

    let old_excl: BTreeSet<u32> = all_exclusive[usize::from(swap.active.clamp(1, 3) - 1)]
        .iter()
        .copied()
        .collect();
    let mut next_nodes = Vec::new();
    let mut seen_nodes = BTreeSet::new();
    for &node in &state.allocated_nodes {
        if !old_excl.contains(&node) && seen_nodes.insert(node) {
            next_nodes.push(node);
        }
    }
    for &node in &all_exclusive[usize::from(target - 1)] {
        if seen_nodes.insert(node) {
            next_nodes.push(node);
        }
    }

    let mut next = state.clone();
    next.items = next_items;
    next.allocated_nodes = next_nodes;
    next.weapon_swap = Some(WeaponSwapInput {
        active: target,
        alternate_items: next_alt,
        third_items: keep_third.then_some(next_third),
        exclusive_nodes: swap.exclusive_nodes,
        third_exclusive_nodes: swap.third_exclusive_nodes,
    });
    next
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemSection {
    Items,
    Flasks,
    Limbs,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ItemDifference {
    pub section: ItemSection,
    pub slot: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WeaponDifference {
    pub set: u8,
    pub slot: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SkillDifference {
    pub index: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before: Option<SocketGroupInput>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after: Option<SocketGroupInput>,
    pub main_a: bool,
    pub main_b: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ConfigDifference {
    pub key: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after: Option<serde_json::Value>,
}

type SectionSlotPairs<'a> = (
    ItemSection,
    Vec<(&'a str, &'a str)>,
    Vec<(&'a str, &'a str)>,
);

pub fn item_differences(a: &CompareBuildState, b: &CompareBuildState) -> Vec<ItemDifference> {
    let mut diffs = Vec::new();
    let sections: [SectionSlotPairs<'_>; 3] = [
        (
            ItemSection::Items,
            a.items
                .iter()
                .map(|i| (i.slot.as_str(), i.text.as_str()))
                .collect(),
            b.items
                .iter()
                .map(|i| (i.slot.as_str(), i.text.as_str()))
                .collect(),
        ),
        (
            ItemSection::Flasks,
            a.flasks
                .iter()
                .map(|i| (i.slot.as_str(), i.text.as_str()))
                .collect(),
            b.flasks
                .iter()
                .map(|i| (i.slot.as_str(), i.text.as_str()))
                .collect(),
        ),
        (
            ItemSection::Limbs,
            a.limbs
                .iter()
                .map(|i| (i.slot.as_str(), i.text.as_str()))
                .collect(),
            b.limbs
                .iter()
                .map(|i| (i.slot.as_str(), i.text.as_str()))
                .collect(),
        ),
    ];
    for (section, left, right) in sections {
        let mut order = Vec::new();
        let mut seen = BTreeSet::new();
        let mut map_a: BTreeMap<&str, &str> = BTreeMap::new();
        let mut map_b: BTreeMap<&str, &str> = BTreeMap::new();
        for (slot, text) in left {
            if seen.insert(slot) {
                order.push(slot);
            }
            map_a.insert(slot, text);
        }
        for (slot, text) in right {
            if seen.insert(slot) {
                order.push(slot);
            }
            map_b.insert(slot, text);
        }
        for slot in order {
            if section == ItemSection::Items && is_weapon_slot(slot) {
                continue;
            }
            let before = map_a.get(slot).copied();
            let after = map_b.get(slot).copied();
            if before != after {
                diffs.push(ItemDifference {
                    section,
                    slot: slot.to_owned(),
                    before: before.map(str::to_owned),
                    after: after.map(str::to_owned),
                });
            }
        }
    }
    diffs
}

pub fn weapon_differences(a: &CompareBuildState, b: &CompareBuildState) -> Vec<WeaponDifference> {
    let sets: &[u8] = if has_third_weapon_set(a) || has_third_weapon_set(b) {
        &[1, 2, 3]
    } else {
        &[1, 2]
    };
    let mut diffs = Vec::new();
    for &set in sets {
        let aa = switch_weapons(a, set);
        let bb = switch_weapons(b, set);
        for slot in ["weapon1", "weapon2"] {
            let before = aa
                .items
                .iter()
                .find(|item| item.slot == slot)
                .map(|item| item.text.clone());
            let after = bb
                .items
                .iter()
                .find(|item| item.slot == slot)
                .map(|item| item.text.clone());
            if before != after {
                diffs.push(WeaponDifference {
                    set,
                    slot: slot.to_owned(),
                    before,
                    after,
                });
            }
        }
    }
    diffs
}

pub fn skill_differences(a: &CompareBuildState, b: &CompareBuildState) -> Vec<SkillDifference> {
    let len = a.socket_groups.len().max(b.socket_groups.len());
    let mut diffs = Vec::new();
    for index in 0..len {
        let before = a.socket_groups.get(index).cloned();
        let after = b.socket_groups.get(index).cloned();
        let main_a = a.main_socket_group == Some(index);
        let main_b = b.main_socket_group == Some(index);
        if before != after || main_a != main_b {
            diffs.push(SkillDifference {
                index,
                before,
                after,
                main_a,
                main_b,
            });
        }
    }
    diffs
}

pub fn config_differences(a: &CompareBuildState, b: &CompareBuildState) -> Vec<ConfigDifference> {
    let mut keys = BTreeSet::new();
    keys.extend(a.config_inputs.keys().map(String::as_str));
    keys.extend(b.config_inputs.keys().map(String::as_str));
    let mut diffs = Vec::new();
    for key in keys {
        let before = a.config_inputs.get(key);
        let after = b.config_inputs.get(key);
        if before != after {
            diffs.push(ConfigDifference {
                key: key.to_owned(),
                before: before.cloned(),
                after: after.cloned(),
            });
        }
    }
    diffs
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AllocationSide {
    A,
    B,
    Both,
    None,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TreeOverlayEntry {
    pub skill: u32,
    pub side: AllocationSide,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub jewel_a: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub jewel_b: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TreeComparison {
    pub only_a: Vec<u32>,
    pub only_b: Vec<u32>,
    pub both: Vec<u32>,
    pub overlay: Vec<TreeOverlayEntry>,
    pub unplaced_a: Vec<u32>,
    pub unplaced_b: Vec<u32>,
}

fn node_has_position(node: &PassiveNodeDef) -> bool {
    node.x.is_some_and(f64::is_finite) && node.y.is_some_and(f64::is_finite)
}

fn is_attribute_node(node: &PassiveNodeDef) -> bool {
    node.name.as_deref() == Some("Attribute")
        && node
            .stats
            .iter()
            .any(|line| line.contains("any") && line.contains("Attribute"))
}

pub fn compare_tree_allocations<'a>(
    a: &CompareBuildState,
    b: &CompareBuildState,
    catalog: impl IntoIterator<Item = &'a PassiveNodeDef>,
) -> TreeComparison {
    let aa: BTreeSet<u32> = a.allocated_nodes.iter().copied().collect();
    let bb: BTreeSet<u32> = b.allocated_nodes.iter().copied().collect();
    let by_id: BTreeMap<u32, &PassiveNodeDef> =
        catalog.into_iter().map(|node| (node.skill, node)).collect();
    let jewels_a: BTreeMap<u32, &str> = a
        .jewels
        .iter()
        .map(|jewel| (jewel.socket_node, jewel.text.as_str()))
        .collect();
    let jewels_b: BTreeMap<u32, &str> = b
        .jewels
        .iter()
        .map(|jewel| (jewel.socket_node, jewel.text.as_str()))
        .collect();

    let only_a: Vec<u32> = aa.difference(&bb).copied().collect();
    let only_b: Vec<u32> = bb.difference(&aa).copied().collect();
    let both: Vec<u32> = aa.intersection(&bb).copied().collect();

    let mut overlay = Vec::new();
    for &id in by_id.keys() {
        let side = match (aa.contains(&id), bb.contains(&id)) {
            (true, true) => AllocationSide::Both,
            (true, false) => AllocationSide::A,
            (false, true) => AllocationSide::B,
            (false, false) => AllocationSide::None,
        };
        let jewel_a = jewels_a.get(&id).copied().map(str::to_owned);
        let jewel_b = jewels_b.get(&id).copied().map(str::to_owned);
        if side != AllocationSide::None || jewel_a.is_some() || jewel_b.is_some() {
            overlay.push(TreeOverlayEntry {
                skill: id,
                side,
                jewel_a,
                jewel_b,
            });
        }
    }

    let unplaced = |ids: &BTreeSet<u32>| -> Vec<u32> {
        ids.iter()
            .copied()
            .filter(|id| by_id.get(id).is_none_or(|node| !node_has_position(node)))
            .collect()
    };

    TreeComparison {
        only_a,
        only_b,
        both,
        overlay,
        unplaced_a: unplaced(&aa),
        unplaced_b: unplaced(&bb),
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct AttributeTotals {
    pub str: usize,
    pub dex: usize,
    pub int: usize,
    pub unassigned: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct TreeAllocationTotals {
    pub passive: Option<usize>,
    pub ascendancy: usize,
    pub unknown: Vec<u32>,
    pub attributes: AttributeTotals,
}

pub fn tree_allocation_totals<'a>(
    state: &CompareBuildState,
    nodes: impl IntoIterator<Item = &'a PassiveNodeDef>,
    effects: Option<&PassiveJewelState>,
) -> TreeAllocationTotals {
    let by_id: BTreeMap<u32, &PassiveNodeDef> =
        nodes.into_iter().map(|node| (node.skill, node)).collect();
    let starts = implicit_class_starts(effects);
    let mut passive = 0usize;
    let mut ascendancy = 0usize;
    let mut unknown = Vec::new();
    let mut attributes = AttributeTotals::default();
    let unique_nodes: BTreeSet<u32> = state.allocated_nodes.iter().copied().collect();
    for id in unique_nodes {
        let Some(node) = by_id.get(&id) else {
            unknown.push(id);
            continue;
        };
        if starts.contains(&id) || node.kind == PassiveNodeKind::AscendancyStart {
            continue;
        }
        if node.ascendancy_id.is_some() {
            ascendancy += 1;
        } else {
            passive += 1;
        }
        if is_attribute_node(node) {
            match state.attribute_choices.get(&id).map(String::as_str) {
                Some("str") => attributes.str += 1,
                Some("dex") => attributes.dex += 1,
                Some("int") => attributes.int += 1,
                _ => attributes.unassigned += 1,
            }
        }
    }
    let has_class_starts = effects.is_some_and(|e| !e.class_starts.is_empty());
    TreeAllocationTotals {
        passive: has_class_starts.then_some(passive),
        ascendancy,
        unknown,
        attributes,
    }
}

/// Materializes a [`CompareBuildState`] from a [`CalculateBuildRequest`] by decoding
/// `pob_code` (when present) and overlaying any explicit request overrides.
pub fn materialize_compare_state(
    req: &CalculateBuildRequest,
    data: &BuildData,
) -> Result<CompareBuildState, ApiError> {
    let mut state = if !req.pob_code.trim().is_empty() {
        let xml = decode_pob_code(&req.pob_code)
            .map_err(|e| ApiError::decode_error(format!("decode pob_code: {e}")))?;
        let (build, _) = crate::api::request::import_build_from_request_with_classes(
            req,
            &data.passive_classes,
        )?;
        let decoded = build_to_json(&build, &xml).map_err(ApiError::decode_error)?;
        CompareBuildState {
            items: decoded
                .items
                .equipped
                .into_iter()
                .map(|i| SlotItemInput {
                    slot: i.slot,
                    text: i.text,
                })
                .collect(),
            flasks: decoded
                .items
                .flasks
                .into_iter()
                .map(|f| UtilitySlotInput {
                    slot: f.slot,
                    text: f.text,
                    active: f.active,
                })
                .collect(),
            limbs: decoded
                .items
                .limbs
                .into_iter()
                .map(|i| SlotItemInput {
                    slot: i.slot,
                    text: i.text,
                })
                .collect(),
            weapon_swap: decoded.weapon_swap.map(|swap| WeaponSwapInput {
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
            }),
            socket_groups: decoded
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
                        .map(|gem| crate::api::request::GemInput {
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
            main_socket_group: decoded.main_socket_group,
            allocated_nodes: decoded.tree.allocated_nodes,
            attribute_choices: decoded
                .tree
                .attribute_choices
                .into_iter()
                .map(|(k, v)| (k, v.to_owned()))
                .collect(),
            jewels: decoded
                .items
                .socket_jewels
                .into_iter()
                .map(|j| JewelInput {
                    socket_node: j.socket_node,
                    text: j.text,
                    timeless_choices: j.timeless_choices,
                })
                .collect(),
            config_inputs: decoded.config_inputs,
            enemy_tier: None,
            extra_modifiers: Vec::new(),
        }
    } else {
        CompareBuildState::default()
    };

    if let Some(items) = &req.items {
        state.items = items.clone();
    }
    if let Some(flasks) = &req.flasks {
        state.flasks = flasks.clone();
    }
    if let Some(limbs) = &req.limbs {
        state.limbs = limbs.clone();
    }
    if let Some(swap) = &req.weapon_swap {
        state.weapon_swap = Some(swap.clone());
    }
    if let Some(groups) = &req.socket_groups {
        state.socket_groups = groups.clone();
    }
    if let Some(main) = req.main_socket_group {
        state.main_socket_group = Some(main);
    }
    if let Some(nodes) = &req.allocated_nodes {
        state.allocated_nodes = nodes.clone();
    }
    if let Some(choices) = &req.attribute_choices {
        state.attribute_choices = choices.clone();
    }
    if let Some(jewels) = &req.jewels {
        state.jewels = jewels.clone();
    }
    for (k, v) in &req.config_inputs {
        state.config_inputs.insert(k.clone(), v.clone());
    }
    if let Some(tier) = &req.enemy_tier {
        state.enemy_tier = Some(tier.clone());
    }
    if !req.extra_modifiers.is_empty() {
        state.extra_modifiers = req.extra_modifiers.clone();
    }
    Ok(state)
}

#[derive(Debug, Clone, Deserialize)]
pub struct CompareBuildsRequest {
    pub a: CalculateBuildRequest,
    pub b: CalculateBuildRequest,
    #[serde(default)]
    pub basis: ConfigBasis,
    /// When `true` (default), compute structural diffs (items, weapons, skills, config, tree).
    #[serde(default = "default_true")]
    pub include_structural_diff: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize)]
pub struct CompareSideSummary {
    pub main_skill: Option<MainSkillBreakdown>,
    pub main_minion_index: Option<usize>,
    pub stats: Vec<StatInput>,
    pub unsupported_modifiers: Vec<String>,
    pub item_errors: Vec<crate::api::request::SlotIssue>,
    pub tree_totals: TreeAllocationTotals,
}

#[derive(Debug, Clone, Serialize)]
pub struct StructuralDiff {
    pub items: Vec<ItemDifference>,
    pub weapons: Vec<WeaponDifference>,
    pub skills: Vec<SkillDifference>,
    pub config: Vec<ConfigDifference>,
    pub tree: TreeComparison,
}

#[derive(Debug, Clone, Serialize)]
pub struct CompareBuildsResponse {
    pub basis: ConfigBasis,
    pub before: CompareSideSummary,
    pub after: CompareSideSummary,
    pub stats: Vec<StatComparison>,
    pub diffs: Vec<DiffEntry>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub structural: Option<StructuralDiff>,
}

/// Evaluates both builds under the requested [`ConfigBasis`] and returns stat + structural diffs.
pub fn compare_builds(
    data: &BuildData,
    req: &CompareBuildsRequest,
    localize: impl Fn(&str) -> String + Copy,
) -> Result<CompareBuildsResponse, ApiError> {
    let (mut req_a, mut req_b) = comparison_requests(&req.a, &req.b, req.basis);
    req_a.breakdowns = Some(Vec::new());
    req_b.breakdowns = Some(Vec::new());

    let snap_a = calculate_planner_snapshot(data, &req_a, localize)?;
    let snap_b = calculate_planner_snapshot(data, &req_b, localize)?;

    let stats_a = comparison_stats(&snap_a.display_stats, snap_a.main_skill.as_ref());
    let stats_b = comparison_stats(&snap_b.display_stats, snap_b.main_skill.as_ref());
    let stats = compare_stats(&stats_a, &stats_b);
    let diffs = diff_stats(&stats_a, &stats_b);

    let state_a = materialize_compare_state(&req_a, data)?;
    let state_b = materialize_compare_state(&req_b, data)?;
    let totals_a = tree_allocation_totals(
        &state_a,
        data.passive_nodes.values(),
        Some(&snap_a.tree_effects),
    );
    let totals_b = tree_allocation_totals(
        &state_b,
        data.passive_nodes.values(),
        Some(&snap_b.tree_effects),
    );

    let structural = req.include_structural_diff.then(|| StructuralDiff {
        items: item_differences(&state_a, &state_b),
        weapons: weapon_differences(&state_a, &state_b),
        skills: skill_differences(&state_a, &state_b),
        config: config_differences(&state_a, &state_b),
        tree: compare_tree_allocations(&state_a, &state_b, data.passive_nodes.values()),
    });

    Ok(CompareBuildsResponse {
        basis: req.basis,
        before: CompareSideSummary {
            main_skill: snap_a.main_skill,
            main_minion_index: snap_a.main_minion_index,
            stats: stats_a,
            unsupported_modifiers: snap_a.unsupported_modifiers,
            item_errors: snap_a.item_errors,
            tree_totals: totals_a,
        },
        after: CompareSideSummary {
            main_skill: snap_b.main_skill,
            main_minion_index: snap_b.main_minion_index,
            stats: stats_b,
            unsupported_modifiers: snap_b.unsupported_modifiers,
            item_errors: snap_b.item_errors,
            tree_totals: totals_b,
        },
        stats,
        diffs,
        structural,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::request::GemInput;
    use serde_json::json;

    fn stat(id: &str, value: Option<f64>) -> StatInput {
        StatInput {
            id: id.to_owned(),
            value,
            category: Some(DisplayStatCategory::Offence),
        }
    }

    fn base_state() -> CompareBuildState {
        CompareBuildState {
            items: vec![SlotItemInput {
                slot: "ring1".into(),
                text: "Original".into(),
            }],
            socket_groups: vec![SocketGroupInput {
                enabled: true,
                gems: vec![GemInput {
                    skill_id: "SparkPlayer".into(),
                    level: 5,
                    quality: 0,
                    ..Default::default()
                }],
                ..Default::default()
            }],
            main_socket_group: Some(0),
            allocated_nodes: vec![1, 2],
            attribute_choices: BTreeMap::from([(2, "dex".into())]),
            config_inputs: BTreeMap::from([
                ("falseFlag".into(), json!(false)),
                ("zero".into(), json!(0)),
            ]),
            ..Default::default()
        }
    }

    fn passive(skill: u32) -> PassiveNodeDef {
        PassiveNodeDef {
            skill,
            id: skill.to_string(),
            name: None,
            kind: PassiveNodeKind::Normal,
            stats: Vec::new(),
            native_stats: None,
            group: None,
            orbit: None,
            orbit_index: None,
            x: Some(f64::from(skill) * 100.0),
            y: Some(0.0),
            connections: Vec::new(),
            ascendancy_id: None,
            unlock_constraint: None,
            variants: Vec::new(),
            variant_effects: Vec::new(),
            icon: None,
            apply_to_armour: false,
        }
    }

    #[test]
    fn diff_stats_sorts_by_magnitude_and_ignores_noise_and_null() {
        let before = vec![
            stat("TotalDPS", Some(100.0)),
            stat("Life", Some(50.0)),
            stat("Mana", Some(40.0)),
            stat("ChaosMaxHit", None),
        ];
        let after = vec![
            stat("TotalDPS", Some(150.0)),
            stat("Life", Some(45.0)),
            stat("Mana", Some(40.001)),
            stat("ChaosMaxHit", Some(999.0)),
        ];
        let diffs = diff_stats(&before, &after);
        assert_eq!(
            diffs.iter().map(|d| d.id.as_str()).collect::<Vec<_>>(),
            vec!["TotalDPS", "Life"]
        );
        assert_eq!(diffs[0].delta, 50.0);
        assert_eq!(diffs[1].delta, -5.0);
    }

    #[test]
    fn compare_stats_handles_percent_modifier_pierce_missing_and_infinity() {
        let rows = compare_stats(
            &[
                stat("EvadeChance", Some(40.0)),
                stat("Life", Some(0.0)),
                stat("Mana", Some(10.0)),
                stat("ChaosMaxHit", None),
                stat("Infinite", Some(f64::INFINITY)),
                stat("EffectiveMovementSpeedMod", Some(1.0)),
                stat("CritBifurcates", Some(1.2)),
                stat("PierceCount", Some(1.0)),
            ],
            &[
                stat("EvadeChance", Some(50.0)),
                stat("Life", Some(50.0)),
                stat("ChaosMaxHit", Some(20.0)),
                stat("Infinite", Some(f64::INFINITY)),
                stat("New", Some(5.0)),
                stat("EffectiveMovementSpeedMod", Some(1.1)),
                stat("CritBifurcates", Some(1.3)),
                stat("PierceCount", Some(100.0)),
            ],
        );
        let find = |id: &str| rows.iter().find(|r| r.id == id).unwrap();
        assert_eq!(find("EvadeChance").delta, Some(10.0));
        assert_eq!(find("EvadeChance").percent, None);
        assert!(find("EvadeChance").changed);

        assert_eq!(find("Life").delta, Some(50.0));
        assert_eq!(find("Life").percent, None);

        assert_eq!(find("Mana").after, None);
        assert_eq!(find("Mana").delta, None);
        assert!(find("Mana").changed);

        assert_eq!(find("ChaosMaxHit").before, Some(None));
        assert_eq!(find("ChaosMaxHit").delta, None);
        assert!(find("ChaosMaxHit").changed);

        assert_eq!(find("Infinite").delta, None);
        assert!(!find("Infinite").changed);

        assert_eq!(find("New").before, None);
        assert!(find("New").changed);

        assert_eq!(find("EffectiveMovementSpeedMod").percent, None);
        assert_eq!(find("CritBifurcates").percent, None);
        assert_eq!(find("PierceCount").delta, None);
        assert!(find("PierceCount").changed);
    }

    #[test]
    fn comparison_requests_shares_only_a_config_without_replacing_b_skill() {
        let a = CalculateBuildRequest {
            main_socket_group: Some(0),
            enemy_tier: Some("boss".into()),
            config_inputs: BTreeMap::from([
                ("zero".into(), json!(0)),
                ("flag".into(), json!(false)),
            ]),
            ..Default::default()
        };
        let b = CalculateBuildRequest {
            main_socket_group: Some(2),
            enemy_tier: Some("uber".into()),
            config_inputs: BTreeMap::from([("other".into(), json!(true))]),
            extra_modifiers: vec!["+20 to maximum Life".into()],
            ..Default::default()
        };
        let (_, own_b) = comparison_requests(&a, &b, ConfigBasis::Own);
        assert_eq!(own_b.enemy_tier.as_deref(), Some("uber"));
        assert_eq!(own_b.extra_modifiers, vec!["+20 to maximum Life"]);

        let (aa, bb) = comparison_requests(&a, &b, ConfigBasis::A);
        assert_eq!(aa.main_socket_group, Some(0));
        assert_eq!(bb.main_socket_group, Some(2));
        assert_eq!(bb.enemy_tier.as_deref(), Some("boss"));
        assert_eq!(bb.config_inputs, a.config_inputs);
        assert!(bb.extra_modifiers.is_empty());
        assert_eq!(bb.mode_effective, Some(true));
        assert!(!bb.config_context);
    }

    #[test]
    fn weapon_differences_compare_all_three_sets_by_actual_set() {
        let a = CompareBuildState {
            allocated_nodes: vec![1, 30],
            items: vec![
                SlotItemInput {
                    slot: "weapon1".into(),
                    text: "A Set 3".into(),
                },
                SlotItemInput {
                    slot: "ring1".into(),
                    text: "Ring".into(),
                },
            ],
            weapon_swap: Some(WeaponSwapInput {
                active: 3,
                alternate_items: vec![SlotItemInput {
                    slot: "weapon1".into(),
                    text: "A Set 1".into(),
                }],
                third_items: Some(vec![SlotItemInput {
                    slot: "weapon1".into(),
                    text: "A Set 2".into(),
                }]),
                exclusive_nodes: [vec![10], vec![20]],
                third_exclusive_nodes: Some(vec![30]),
            }),
            ..base_state()
        };
        let b = CompareBuildState {
            allocated_nodes: vec![1, 10],
            items: vec![
                SlotItemInput {
                    slot: "weapon1".into(),
                    text: "B Set 1".into(),
                },
                SlotItemInput {
                    slot: "ring1".into(),
                    text: "Ring".into(),
                },
            ],
            weapon_swap: Some(WeaponSwapInput {
                active: 1,
                alternate_items: vec![SlotItemInput {
                    slot: "weapon1".into(),
                    text: "B Set 2".into(),
                }],
                third_items: Some(vec![SlotItemInput {
                    slot: "weapon1".into(),
                    text: "B Set 3".into(),
                }]),
                exclusive_nodes: [vec![10], vec![20]],
                third_exclusive_nodes: Some(vec![30]),
            }),
            ..base_state()
        };
        assert!(item_differences(&a, &b).is_empty());
        let diffs = weapon_differences(&a, &b);
        assert_eq!(diffs.len(), 3);
        assert_eq!(diffs[0].set, 1);
        assert_eq!(diffs[0].before.as_deref(), Some("A Set 1"));
        assert_eq!(diffs[0].after.as_deref(), Some("B Set 1"));
        assert_eq!(diffs[1].set, 2);
        assert_eq!(diffs[1].before.as_deref(), Some("A Set 2"));
        assert_eq!(diffs[1].after.as_deref(), Some("B Set 2"));
        assert_eq!(diffs[2].set, 3);
        assert_eq!(diffs[2].before.as_deref(), Some("A Set 3"));
        assert_eq!(diffs[2].after.as_deref(), Some("B Set 3"));
    }

    #[test]
    fn tree_comparison_and_totals_match_ts_semantics() {
        let mut n1 = passive(1);
        n1.name = Some("NEW START".into());
        let mut n2 = passive(2);
        n2.name = Some("Attribute".into());
        n2.stats = vec!["+5 to any Attribute".into()];
        let mut n3 = passive(3);
        n3.ascendancy_id = Some("Deadeye".into());
        n3.kind = PassiveNodeKind::AscendancyStart;
        let mut n4 = passive(4);
        n4.ascendancy_id = Some("Deadeye".into());
        let mut n5 = passive(5);
        n5.name = Some("Attribute".into());
        n5.stats = vec!["+5 to any Attribute".into()];
        n5.x = None;
        let mut n6 = passive(6);
        n6.kind = PassiveNodeKind::JewelSocket;
        let nodes = [n1, n2, n3, n4, n5, n6];

        let state = CompareBuildState {
            allocated_nodes: vec![1, 2, 2, 3, 4, 5, 6, 99],
            attribute_choices: BTreeMap::from([(2, "int".into()), (100, "str".into())]),
            ..base_state()
        };
        let mut effects = PassiveJewelState::default();
        effects.class_starts.insert("wayfarer".into(), 1);
        let totals = tree_allocation_totals(&state, &nodes, Some(&effects));
        assert_eq!(totals.passive, Some(3));
        assert_eq!(totals.ascendancy, 1);
        assert_eq!(totals.unknown, vec![99]);
        assert_eq!(
            totals.attributes,
            AttributeTotals {
                str: 0,
                dex: 0,
                int: 1,
                unassigned: 1,
            }
        );
        assert_eq!(tree_allocation_totals(&state, &nodes, None).passive, None);

        let cmp = compare_tree_allocations(&state, &base_state(), &nodes);
        assert_eq!(cmp.unplaced_a, vec![5, 99]);
        assert!(cmp.unplaced_b.is_empty());
    }
}
