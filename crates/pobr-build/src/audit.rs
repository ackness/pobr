//! Engine-native PoE2 build audit:
//! 1. **Config Dewatering (`Raw` vs `PinnacleSustained`)** — strips unsustainable
//!    temporary buffs, flasks, charges, and inflated enemy-ailment overrides in
//!    memory and attributes exact DPS inflation per active setting.
//! 2. **Native `LineUsage` Coverage / Red-Text Gate** — reads PoBR's exact
//!    modifier-fate ledger (`unparsed`, `unmodelled`, `inactive`, `unset_conditions`,
//!    `unmapped_gem_stats`) to produce a deterministic `gate_key` and actionable
//!    config hints without heuristic string guessing.
//! 3. **Multi-Dimensional Bottleneck & HC Audit** — checks elemental resistances
//!    against `cap + overcap` (never equalizing), chaos floor (CI-aware), Spirit
//!    overflow, attribute deficits, mana sustain, 3-layer defense breakdown
//!    (Avoidance / Mitigation / Recovery), and HC Max Hit / ES-bypass risks.

use std::collections::{BTreeMap, BTreeSet};

use pobr_data::display_stat::DisplayStatValue;
use pobr_gamedata::sha256_hex;
use serde::Serialize;
use serde_json::{Value, json};

use crate::api::ApiError;
use crate::api::request::{
    CalculateBuildRequest, apply_request_overrides_with, calculate_build_with_full_dps,
    import_build_from_request_with_classes, orchestrator_options_with,
};
use crate::usage::{LineStatus, LineUsage, line_usage};
use crate::{BuildData, diagnose};

/// Tuning parameters for [`audit_build`].
#[derive(Debug, Clone)]
pub struct AuditOptions {
    /// Required elemental overcap margin above max resist (PoE2 Exposure is -30%; default 15%).
    pub overcap: f64,
    /// Minimum acceptable Chaos resistance when not Chaos-immune (default 0%, HC default 60%).
    pub chaos_floor: f64,
    /// Enable Hardcore / Pinnacle one-shot risk checks.
    pub hc: bool,
    /// Include all unmodelled/unparsed lines rather than capping suspects to top high-impact items.
    pub all_unmodelled: bool,
    /// Evaluate Full DPS if enabled on socket groups.
    pub full_dps: bool,
}

impl Default for AuditOptions {
    fn default() -> Self {
        Self {
            overcap: 15.0,
            chaos_floor: 0.0,
            hc: false,
            all_unmodelled: false,
            full_dps: false,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct AuditCharacterSummary {
    pub level: u32,
    pub class_name: String,
    pub ascendancy_name: String,
    pub main_skill: Option<String>,
    pub enemy_tier: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct AuditMetrics {
    pub primary_dps: f64,
    pub primary_dps_stat: String,
    pub total_dps: f64,
    pub combined_dps: f64,
    pub full_dps: f64,
    pub total_ehp: f64,
    pub life: f64,
    pub life_unreserved: f64,
    pub energy_shield: f64,
    pub mana: f64,
    pub mana_unreserved: f64,
    pub spirit: f64,
    pub spirit_reserved: f64,
    pub spirit_unreserved: f64,
    pub fire_resist: f64,
    pub fire_resist_max: f64,
    pub fire_overcap: f64,
    pub cold_resist: f64,
    pub cold_resist_max: f64,
    pub cold_overcap: f64,
    pub lightning_resist: f64,
    pub lightning_resist_max: f64,
    pub lightning_overcap: f64,
    pub chaos_resist: f64,
    pub chaos_resist_max: f64,
    pub chaos_immune: bool,
    pub armour: f64,
    pub evasion: f64,
    pub evade_chance: f64,
    pub block_chance: f64,
    pub spell_block_chance: f64,
    pub deflect_chance: f64,
    pub movement_speed_mod: f64,
    pub str_val: f64,
    pub dex_val: f64,
    pub int_val: f64,
    pub req_str: f64,
    pub req_dex: f64,
    pub req_int: f64,
    pub mana_cost_per_sec: f64,
    pub net_mana_regen: f64,
    pub mana_leech_rate: f64,
    pub phys_max_hit: f64,
    pub fire_max_hit: f64,
    pub cold_max_hit: f64,
    pub lightning_max_hit: f64,
    pub chaos_max_hit: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct InflationDriver {
    pub key: String,
    pub category: &'static str,
    pub raw_value: String,
    pub sustained_value: String,
    pub dps_without: f64,
    pub dps_inflation_pct: f64,
    pub reason: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct DewaterReport {
    pub raw_dps: f64,
    pub sustained_dps: f64,
    pub raw_ehp: f64,
    pub sustained_ehp: f64,
    pub inflation_ratio: f64,
    pub dps_inflation_pct: f64,
    pub sheet_dps_unreliable: bool,
    pub pinnacle_forced: bool,
    pub flasks_disabled: usize,
    pub drivers: Vec<InflationDriver>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CoverageSuspect {
    pub status: &'static str,
    pub source_kind: String,
    pub source_id: Option<String>,
    pub holder: Option<String>,
    pub text: String,
    pub core_impact: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct InactiveConfigHint {
    pub condition: String,
    pub config_option: String,
    pub affected_modifiers: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct CoverageGate {
    pub required: bool,
    pub gate_key: String,
    pub total_lines: usize,
    pub applied_lines: usize,
    pub partial_lines: usize,
    pub inactive_lines: usize,
    pub unread_lines: usize,
    pub unmodelled_lines: usize,
    pub unparsed_lines: usize,
    pub unmapped_gem_stats: usize,
    pub item_errors: usize,
    pub core_suspects: Vec<CoverageSuspect>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub inactive_config_hints: Vec<InactiveConfigHint>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub confirm_prompts: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AvoidanceLayer {
    pub evade_chance: f64,
    pub block_chance: f64,
    pub spell_block_chance: f64,
    pub deflect_chance: f64,
    pub avoid_all_hits: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct MitigationLayer {
    pub total_ehp: f64,
    pub armour: f64,
    pub phys_max_hit: f64,
    pub fire_max_hit: f64,
    pub cold_max_hit: f64,
    pub lightning_max_hit: f64,
    pub chaos_max_hit: f64,
    pub crit_extra_damage_reduction: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct RecoveryLayer {
    pub life_regen: f64,
    pub net_life_regen: f64,
    pub life_leech_rate: f64,
    pub es_recharge_rate: f64,
    pub net_es_regen: f64,
    pub net_mana_regen: f64,
    pub mana_leech_rate: f64,
    pub ward: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct DefenseLayers {
    pub avoidance: AvoidanceLayer,
    pub mitigation: MitigationLayer,
    pub recovery: RecoveryLayer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BottleneckSeverity {
    Critical,
    High,
    Medium,
    Low,
}

#[derive(Debug, Clone, Serialize)]
pub struct Bottleneck {
    pub severity: BottleneckSeverity,
    pub category: &'static str,
    pub title: String,
    pub detail: String,
    pub remediation: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct HcAuditSummary {
    pub min_elemental_max_hit: f64,
    pub phys_max_hit: f64,
    pub chaos_max_hit: f64,
    pub es_bypass_risk: bool,
    pub risk_notes: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AuditReport {
    pub character: AuditCharacterSummary,
    pub baseline: AuditMetrics,
    pub dewatering: DewaterReport,
    pub coverage_gate: CoverageGate,
    pub defense_layers: DefenseLayers,
    pub bottlenecks: Vec<Bottleneck>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hc_summary: Option<HcAuditSummary>,
}

/// Config switches that inflate sheet DPS/EHP under unrealistic or temporary uptime.
struct DewaterRule {
    key: &'static str,
    category: &'static str,
    reason: &'static str,
    /// When `Some(cap)`, numeric inputs above `cap` are capped instead of removed.
    numeric_cap: Option<f64>,
}

const DEWATER_RULES: &[DewaterRule] = &[
    // Dimension 1: Temporary / on-kill / burst player buffs
    DewaterRule {
        key: "buffAdrenaline",
        category: "temp_buff",
        reason: "Adrenaline is a temporary burst buff, not guaranteed sustained Pinnacle uptime",
        numeric_cap: None,
    },
    DewaterRule {
        key: "buffOnslaught",
        category: "temp_buff",
        reason: "Onslaught is often on-kill or temporary unless backed by permanent source",
        numeric_cap: None,
    },
    DewaterRule {
        key: "buffArcaneSurge",
        category: "temp_buff",
        reason: "Arcane Surge toggle stripped for conservative baseline unless self-sustained",
        numeric_cap: None,
    },
    DewaterRule {
        key: "buffUnholyMight",
        category: "temp_buff",
        reason: "Unholy Might is frequently temporary or conditional",
        numeric_cap: None,
    },
    DewaterRule {
        key: "buffChaoticMight",
        category: "temp_buff",
        reason: "Chaotic Might is a temporary buff",
        numeric_cap: None,
    },
    DewaterRule {
        key: "buffElusive",
        category: "temp_buff",
        reason: "Elusive decays over time and is not fixed peak uptime",
        numeric_cap: None,
    },
    DewaterRule {
        key: "buffFanaticism",
        category: "temp_buff",
        reason: "Fanaticism has intermittent burst uptime",
        numeric_cap: None,
    },
    DewaterRule {
        key: "buffDivinity",
        category: "temp_buff",
        reason: "Divinity is a short temporary buff",
        numeric_cap: None,
    },
    DewaterRule {
        key: "conditionKilledRecently",
        category: "on_kill",
        reason: "On-kill conditions do not hold reliably during single-target Pinnacle bossing",
        numeric_cap: None,
    },
    DewaterRule {
        key: "conditionKilledAffectedByDoT",
        category: "on_kill",
        reason: "On-kill DoT condition does not hold on solo Pinnacle bosses",
        numeric_cap: None,
    },
    DewaterRule {
        key: "conditionSurrounded",
        category: "conditional",
        reason: "Surrounded rarely holds on isolated Pinnacle bosses",
        numeric_cap: None,
    },
    DewaterRule {
        key: "conditionFullLife",
        category: "conditional",
        reason: "Full Life is not guaranteed under sustained boss damage",
        numeric_cap: None,
    },
    DewaterRule {
        key: "conditionLowLife",
        category: "conditional",
        reason: "Low Life toggle inflated unless locked by reservation",
        numeric_cap: None,
    },
    DewaterRule {
        key: "conditionFocused",
        category: "temp_buff",
        reason: "Focus is a short cooldown burst window",
        numeric_cap: None,
    },
    DewaterRule {
        key: "conditionUsingFlask",
        category: "flask",
        reason: "Active flask assumption is unsustainable on long Pinnacle fights",
        numeric_cap: None,
    },
    // Dimension 2: Charge & Rage assumptions
    DewaterRule {
        key: "usePowerCharges",
        category: "charges",
        reason: "Power Charges stripped unless verified sustained on single-target bosses",
        numeric_cap: None,
    },
    DewaterRule {
        key: "useFrenzyCharges",
        category: "charges",
        reason: "Frenzy Charges stripped unless verified sustained on single-target bosses",
        numeric_cap: None,
    },
    DewaterRule {
        key: "useEnduranceCharges",
        category: "charges",
        reason: "Endurance Charges stripped unless verified sustained on single-target bosses",
        numeric_cap: None,
    },
    DewaterRule {
        key: "multiplierRage",
        category: "charges",
        reason: "Manual Rage stack count stripped for zero-ramp baseline",
        numeric_cap: Some(0.0),
    },
    // Dimension 3: Inflated enemy ailment / debuff overrides
    DewaterRule {
        key: "conditionEnemyShocked",
        category: "enemy_debuff",
        reason: "Manual Shock toggle inflates DPS when not verified against boss ailment threshold",
        numeric_cap: None,
    },
    DewaterRule {
        key: "enemyShockEffect",
        category: "enemy_debuff",
        reason: "Manual Shock magnitude override capped at 20% for conservative Pinnacle baseline",
        numeric_cap: Some(20.0),
    },
    DewaterRule {
        key: "conditionEnemyBrittle",
        category: "enemy_debuff",
        reason: "Manual Brittle override stripped for conservative baseline",
        numeric_cap: None,
    },
    DewaterRule {
        key: "conditionEnemyScorched",
        category: "enemy_debuff",
        reason: "Manual Scorch override stripped for conservative baseline",
        numeric_cap: None,
    },
    DewaterRule {
        key: "conditionEnemyIntimidated",
        category: "enemy_debuff",
        reason: "Manual Intimidate toggle stripped unless verified",
        numeric_cap: None,
    },
    DewaterRule {
        key: "conditionEnemyCrushed",
        category: "enemy_debuff",
        reason: "Manual Crushed toggle stripped unless verified",
        numeric_cap: None,
    },
    DewaterRule {
        key: "conditionEnemyCoveredInAsh",
        category: "enemy_debuff",
        reason: "Manual Covered in Ash toggle stripped unless verified",
        numeric_cap: None,
    },
    DewaterRule {
        key: "conditionEnemyArmourBroken",
        category: "enemy_debuff",
        reason: "Fully Broken Armour toggle stripped unless verified uptime",
        numeric_cap: None,
    },
    DewaterRule {
        key: "conditionEnemyWithered",
        category: "enemy_debuff",
        reason: "Manual Withered toggle stripped for conservative baseline",
        numeric_cap: None,
    },
    DewaterRule {
        key: "multiplierWitheredStackCount",
        category: "enemy_debuff",
        reason: "Manual Withered stack override capped at 0 for conservative baseline",
        numeric_cap: Some(0.0),
    },
];

fn stat_val(map: &BTreeMap<&str, f64>, key: &str) -> f64 {
    map.get(key).copied().unwrap_or(0.0)
}

fn stats_to_map(stats: &[DisplayStatValue]) -> BTreeMap<&str, f64> {
    stats
        .iter()
        .filter_map(|s| s.value.is_finite().then_some((s.id.as_str(), s.value)))
        .collect()
}

fn primary_dps_of(map: &BTreeMap<&str, f64>, full_dps_total: Option<f64>) -> (String, f64) {
    if let Some(fd) = full_dps_total
        && fd.is_finite()
        && fd > 0.0
    {
        return ("FullDPS".to_string(), fd);
    }
    for key in ["FullDPS", "CombinedDPS", "TotalDPS", "TotalDotDPS"] {
        let v = stat_val(map, key);
        if v > 0.0 {
            return (key.to_string(), v);
        }
    }
    ("CombinedDPS".to_string(), 0.0)
}

fn extract_metrics(stats: &[DisplayStatValue], full_dps_total: Option<f64>) -> AuditMetrics {
    let map = stats_to_map(stats);
    let (primary_dps_stat, primary_dps) = primary_dps_of(&map, full_dps_total);
    let life = stat_val(&map, "Life");
    let chaos_resist = stat_val(&map, "ChaosResist");
    let chaos_immune = (life - 1.0).abs() < 0.01 && chaos_resist >= 99.5;
    AuditMetrics {
        primary_dps,
        primary_dps_stat,
        total_dps: stat_val(&map, "TotalDPS"),
        combined_dps: stat_val(&map, "CombinedDPS"),
        full_dps: full_dps_total.unwrap_or_else(|| stat_val(&map, "FullDPS")),
        total_ehp: stat_val(&map, "TotalEHP"),
        life,
        life_unreserved: stat_val(&map, "LifeUnreserved"),
        energy_shield: stat_val(&map, "EnergyShield"),
        mana: stat_val(&map, "Mana"),
        mana_unreserved: stat_val(&map, "ManaUnreserved"),
        spirit: stat_val(&map, "Spirit"),
        spirit_reserved: stat_val(&map, "SpiritReserved"),
        spirit_unreserved: stat_val(&map, "SpiritUnreserved"),
        fire_resist: stat_val(&map, "FireResist"),
        fire_resist_max: stat_val(&map, "FireResistMax").max(75.0),
        fire_overcap: stat_val(&map, "FireResistOverCap"),
        cold_resist: stat_val(&map, "ColdResist"),
        cold_resist_max: stat_val(&map, "ColdResistMax").max(75.0),
        cold_overcap: stat_val(&map, "ColdResistOverCap"),
        lightning_resist: stat_val(&map, "LightningResist"),
        lightning_resist_max: stat_val(&map, "LightningResistMax").max(75.0),
        lightning_overcap: stat_val(&map, "LightningResistOverCap"),
        chaos_resist,
        chaos_resist_max: stat_val(&map, "ChaosResistMax").max(75.0),
        chaos_immune,
        armour: stat_val(&map, "Armour"),
        evasion: stat_val(&map, "Evasion"),
        evade_chance: stat_val(&map, "EvadeChance"),
        block_chance: stat_val(&map, "BlockChance"),
        spell_block_chance: stat_val(&map, "SpellBlockChance"),
        deflect_chance: stat_val(&map, "DeflectChance"),
        movement_speed_mod: stat_val(&map, "MovementSpeedMod"),
        str_val: stat_val(&map, "Str"),
        dex_val: stat_val(&map, "Dex"),
        int_val: stat_val(&map, "Int"),
        req_str: stat_val(&map, "ReqStr"),
        req_dex: stat_val(&map, "ReqDex"),
        req_int: stat_val(&map, "ReqInt"),
        mana_cost_per_sec: stat_val(&map, "ManaPerSecondCost"),
        net_mana_regen: stat_val(&map, "NetManaRegen"),
        mana_leech_rate: stat_val(&map, "ManaLeechRate"),
        phys_max_hit: stat_val(&map, "PhysicalMaxHit"),
        fire_max_hit: stat_val(&map, "FireMaxHit"),
        cold_max_hit: stat_val(&map, "ColdMaxHit"),
        lightning_max_hit: stat_val(&map, "LightningMaxHit"),
        chaos_max_hit: stat_val(&map, "ChaosMaxHit"),
    }
}

fn extract_defense_layers(stats: &[DisplayStatValue]) -> DefenseLayers {
    let map = stats_to_map(stats);
    DefenseLayers {
        avoidance: AvoidanceLayer {
            evade_chance: stat_val(&map, "EvadeChance"),
            block_chance: stat_val(&map, "BlockChance"),
            spell_block_chance: stat_val(&map, "SpellBlockChance"),
            deflect_chance: stat_val(&map, "DeflectChance"),
            avoid_all_hits: stat_val(&map, "AvoidAllDamageFromHits"),
        },
        mitigation: MitigationLayer {
            total_ehp: stat_val(&map, "TotalEHP"),
            armour: stat_val(&map, "Armour"),
            phys_max_hit: stat_val(&map, "PhysicalMaxHit"),
            fire_max_hit: stat_val(&map, "FireMaxHit"),
            cold_max_hit: stat_val(&map, "ColdMaxHit"),
            lightning_max_hit: stat_val(&map, "LightningMaxHit"),
            chaos_max_hit: stat_val(&map, "ChaosMaxHit"),
            crit_extra_damage_reduction: stat_val(&map, "CritExtraDamageReduction"),
        },
        recovery: RecoveryLayer {
            life_regen: stat_val(&map, "LifeRegen"),
            net_life_regen: stat_val(&map, "NetLifeRegen"),
            life_leech_rate: stat_val(&map, "LifeLeechRate"),
            es_recharge_rate: stat_val(&map, "EsRechargeRate"),
            net_es_regen: stat_val(&map, "NetEnergyShieldRegen"),
            net_mana_regen: stat_val(&map, "NetManaRegen"),
            mana_leech_rate: stat_val(&map, "ManaLeechRate"),
            ward: stat_val(&map, "Ward"),
        },
    }
}

fn rule_triggers_on_value(rule: &DewaterRule, val: &Value) -> bool {
    match (rule.numeric_cap, val) {
        (None, Value::Bool(true)) => true,
        (None, Value::Number(n)) => n.as_f64().is_some_and(|v| v > 0.0),
        (Some(cap), Value::Number(n)) => n.as_f64().is_some_and(|v| v > cap),
        (Some(_), Value::Bool(true)) => true,
        _ => false,
    }
}

fn apply_dewater_rule(cfg: &mut BTreeMap<String, Value>, rule: &DewaterRule) -> String {
    match rule.numeric_cap {
        Some(cap) => {
            cfg.insert(rule.key.to_string(), json!(cap));
            format!("{cap}")
        }
        None => {
            cfg.insert(rule.key.to_string(), Value::Bool(false));
            "false".to_string()
        }
    }
}

fn is_low_impact_cosmetic_line(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower.contains("light radius")
        || lower.contains("character size")
        || lower.contains("rarity of items found")
        || lower.contains("gold found")
        || lower.contains("experience gain")
        || lower.contains("vendor")
}

fn build_coverage_gate(
    usage: &LineUsage,
    item_errors: usize,
    all_unmodelled: bool,
) -> CoverageGate {
    let mut suspects: Vec<CoverageSuspect> = Vec::new();
    let mut seen: BTreeSet<(String, String)> = BTreeSet::new();

    for line in &usage.lines {
        let status_label = match line.status {
            LineStatus::Unparsed => "unparsed",
            LineStatus::Unmodelled => "unmodelled",
            _ => continue,
        };
        let Some(text) = line
            .text
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let kind = line
            .source_kind
            .clone()
            .unwrap_or_else(|| "Unknown".to_string());
        let dedup_key = (
            line.source_id.clone().unwrap_or_else(|| kind.clone()),
            text.to_string(),
        );
        if !seen.insert(dedup_key) {
            continue;
        }
        let core_impact = !is_low_impact_cosmetic_line(text) && !matches!(kind.as_str(), "Flask");
        suspects.push(CoverageSuspect {
            status: status_label,
            source_kind: kind,
            source_id: line.source_id.clone(),
            holder: line.holder.clone(),
            text: text.to_string(),
            core_impact,
        });
    }

    // Also include any unparsed lines recorded outside `usage.lines` (e.g. engine limit notices).
    for up in &usage.unparsed {
        let text = up.text.trim();
        if text.is_empty() {
            continue;
        }
        let (kind, id, holder) = up
            .sources
            .first()
            .map(|s| (s.kind.to_string(), s.id.clone(), s.holder.clone()))
            .unwrap_or_else(|| ("Engine".to_string(), None, None));
        let dedup_key = (id.clone().unwrap_or_else(|| kind.clone()), text.to_string());
        if !seen.insert(dedup_key) {
            continue;
        }
        suspects.push(CoverageSuspect {
            status: "unparsed",
            source_kind: kind,
            source_id: id,
            holder,
            text: text.to_string(),
            core_impact: !is_low_impact_cosmetic_line(text),
        });
    }

    // Sort core impacts first, then deterministic by (status, source_kind, text).
    suspects.sort_by(|a, b| {
        b.core_impact
            .cmp(&a.core_impact)
            .then_with(|| a.status.cmp(b.status))
            .then_with(|| a.source_kind.cmp(&b.source_kind))
            .then_with(|| a.text.cmp(&b.text))
    });

    let core_count = suspects.iter().filter(|s| s.core_impact).count();
    let required = core_count > 0 || item_errors > 0 || usage.summary.unmapped_gem_stats > 0;

    let mut gate_material = String::new();
    for s in suspects.iter().filter(|s| s.core_impact) {
        gate_material.push_str(s.status);
        gate_material.push('|');
        gate_material.push_str(&s.source_kind);
        gate_material.push('|');
        gate_material.push_str(&s.text);
        gate_material.push('\n');
    }
    let gate_key = if required {
        sha256_hex(gate_material.as_bytes())[..12].to_string()
    } else {
        "clean".to_string()
    };

    if !all_unmodelled && suspects.len() > 12 {
        suspects.truncate(12);
    }

    let mut inactive_config_hints: Vec<InactiveConfigHint> = usage
        .conditions
        .iter()
        .filter_map(|c| {
            let opt = c.config_option.as_ref()?;
            Some(InactiveConfigHint {
                condition: c.condition.clone(),
                config_option: opt.clone(),
                affected_modifiers: c.modifiers.len(),
            })
        })
        .collect();
    inactive_config_hints.sort_by(|a, b| {
        b.affected_modifiers
            .cmp(&a.affected_modifiers)
            .then_with(|| a.condition.cmp(&b.condition))
    });
    inactive_config_hints.truncate(10);

    let mut confirm_prompts = Vec::new();
    if core_count > 0 {
        confirm_prompts.push(format!(
            "{core_count} core modifier line(s) are unparsed or unmodelled by the engine; confirm whether they drive core scaling before cutting slots or passives."
        ));
    }
    if item_errors > 0 {
        confirm_prompts.push(format!(
            "{item_errors} item(s) failed to parse and were omitted from baseline numbers."
        ));
    }
    if !inactive_config_hints.is_empty() {
        let preview: Vec<&str> = inactive_config_hints
            .iter()
            .take(3)
            .map(|h| h.config_option.as_str())
            .collect();
        confirm_prompts.push(format!(
            "Conditional modifiers are currently inactive; verify whether combat settings ({}) apply in real play.",
            preview.join(", ")
        ));
    }

    CoverageGate {
        required,
        gate_key,
        total_lines: usage.summary.lines,
        applied_lines: usage.summary.lines_applied,
        partial_lines: usage.summary.lines_partial,
        inactive_lines: usage.summary.lines_inactive,
        unread_lines: usage.summary.lines_unread,
        unmodelled_lines: usage.summary.lines_unmodelled,
        unparsed_lines: usage.summary.lines_unparsed,
        unmapped_gem_stats: usage.summary.unmapped_gem_stats,
        item_errors,
        core_suspects: suspects,
        inactive_config_hints,
        confirm_prompts,
    }
}

fn diagnose_bottlenecks(
    m: &AuditMetrics,
    dewater: &DewaterReport,
    gate: &CoverageGate,
    opts: &AuditOptions,
) -> (Vec<Bottleneck>, Option<HcAuditSummary>) {
    let mut list = Vec::new();

    // 1. Spirit overflow (cannot enter maps / activates broken reservations)
    if m.spirit_unreserved < -0.01 {
        list.push(Bottleneck {
            severity: BottleneckSeverity::Critical,
            category: "spirit",
            title: format!("Spirit deficit ({:.0} unreserved)", m.spirit_unreserved),
            detail: format!(
                "Spirit total {:.0}, reserved {:.0}, unreserved {:.0}.",
                m.spirit, m.spirit_reserved, m.spirit_unreserved
            ),
            remediation: "Run `pobr solve spirit` or inspect weapon-set bindings and aura/support Spirit reservations.".to_string(),
        });
    }

    // 2. Attribute requirements
    for (name, have, req) in [
        ("Strength", m.str_val, m.req_str),
        ("Dexterity", m.dex_val, m.req_dex),
        ("Intelligence", m.int_val, m.req_int),
    ] {
        if req > have + 0.01 {
            let gap = (req - have).ceil();
            list.push(Bottleneck {
                severity: BottleneckSeverity::Critical,
                category: "attributes",
                title: format!("{name} deficit (-{gap:.0})"),
                detail: format!("Have {have:.0} {name}, require {req:.0}."),
                remediation: "Run `pobr solve fix-gaps` or adjust travel attribute nodes (`pobr tree set-attr`).".to_string(),
            });
        }
    }

    // 3. Elemental resistances: cap + overcap (NEVER equalize elemental resistances!)
    for (name, res, max_res, overcap) in [
        ("Fire", m.fire_resist, m.fire_resist_max, m.fire_overcap),
        ("Cold", m.cold_resist, m.cold_resist_max, m.cold_overcap),
        (
            "Lightning",
            m.lightning_resist,
            m.lightning_resist_max,
            m.lightning_overcap,
        ),
    ] {
        if res < max_res - 0.1 {
            let deficit = max_res - res;
            list.push(Bottleneck {
                severity: BottleneckSeverity::Critical,
                category: "resistance",
                title: format!("{name} Resistance uncapped ({res:.0}% / {max_res:.0}%)"),
                detail: format!(
                    "Missing {deficit:.0}% to reach cap ({max_res:.0}%), plus {:.0}% recommended overcap for Exposure (-30%).",
                    opts.overcap
                ),
                remediation: "Run `pobr solve fix-gaps` or `pobr solve runes` (cap + overcap; never equalize resists).".to_string(),
            });
        } else if overcap < opts.overcap - 0.1 {
            let gap = opts.overcap - overcap;
            list.push(Bottleneck {
                severity: if opts.hc {
                    BottleneckSeverity::High
                } else {
                    BottleneckSeverity::Medium
                },
                category: "resistance",
                title: format!(
                    "{name} Resistance thin overcap (+{overcap:.0}% vs target +{:.0}%)",
                    opts.overcap
                ),
                detail: format!(
                    "Exposure (-30%) or curses can drop {name} Resistance below {max_res:.0}% cap; missing {gap:.0}% overcap."
                ),
                remediation: "Add rune/gear resistance margin (`pobr solve fix-gaps --overcap 15`).".to_string(),
            });
        }
    }

    // 4. Chaos resistance (CI-aware)
    let chaos_target = if opts.hc {
        opts.chaos_floor.max(60.0)
    } else {
        opts.chaos_floor
    };
    if !m.chaos_immune && m.chaos_resist < chaos_target - 0.1 {
        let gap = chaos_target - m.chaos_resist;
        list.push(Bottleneck {
            severity: if opts.hc || m.chaos_resist < 0.0 {
                BottleneckSeverity::High
            } else {
                BottleneckSeverity::Medium
            },
            category: "resistance",
            title: format!(
                "Chaos Resistance below target ({:.0}% vs {:.0}%)",
                m.chaos_resist, chaos_target
            ),
            detail: format!("Missing {gap:.0}% Chaos Resistance (not Chaos Inoculation)."),
            remediation: "Socket Soul Core of Tacati or upgrade ring/belt/amethyst suffixes (`pobr solve fix-gaps`).".to_string(),
        });
    }

    // 5. Dewatering / sheet inflation warning
    if dewater.sheet_dps_unreliable {
        list.push(Bottleneck {
            severity: BottleneckSeverity::High,
            category: "dewatering",
            title: format!(
                "Inflated sheet DPS ({:.2}x raw vs Pinnacle sustained)",
                dewater.inflation_ratio
            ),
            detail: format!(
                "Raw {:.0} vs sustained {:.0} (+{:.1}% from temporary buffs/flasks/enemy toggles).",
                dewater.raw_dps, dewater.sustained_dps, dewater.dps_inflation_pct
            ),
            remediation: "Evaluate upgrades against Pinnacle sustained DPS rather than inflated burst toggles.".to_string(),
        });
    }

    // 6. Mana sustain
    let total_mana_recovery = m.net_mana_regen + m.mana_leech_rate;
    if m.mana_cost_per_sec > 0.0 && m.mana_cost_per_sec > total_mana_recovery * 1.15 + 10.0 {
        list.push(Bottleneck {
            severity: BottleneckSeverity::Medium,
            category: "mana",
            title: format!(
                "Mana sustain gap (cost {:.1}/s vs recovery {:.1}/s)",
                m.mana_cost_per_sec, total_mana_recovery
            ),
            detail: format!(
                "Net regen {:.1}/s + leech {:.1}/s with {:.0} unreserved mana.",
                m.net_mana_regen, m.mana_leech_rate, m.mana_unreserved
            ),
            remediation: "Check `pobr optimize supports --objective dpsPerMana` or add mana regeneration/cost reduction.".to_string(),
        });
    }

    // 7. Coverage gate notice
    if gate.required {
        list.push(Bottleneck {
            severity: BottleneckSeverity::Medium,
            category: "coverage",
            title: format!(
                "Engine coverage gate active (unparsed={}, unmodelled={}, item_errors={})",
                gate.unparsed_lines, gate.unmodelled_lines, gate.item_errors
            ),
            detail: format!("Gate key: `{}`.", gate.gate_key),
            remediation: "Review `coverage_gate.core_suspects` and `pobr calc usage --only-issues` before automating cuts.".to_string(),
        });
    }

    // 8. HC / Pinnacle Max Hit & ES bypass checks
    let min_ele_max = m.fire_max_hit.min(m.cold_max_hit).min(m.lightning_max_hit);
    let es_bypass_risk = !m.chaos_immune && m.energy_shield > m.life * 1.5 && m.life < 1800.0;
    let mut hc_notes = Vec::new();
    if m.phys_max_hit > 0.0 && m.phys_max_hit < 8000.0 {
        let sev = if opts.hc {
            BottleneckSeverity::Critical
        } else {
            BottleneckSeverity::Medium
        };
        let msg = format!(
            "Physical Max Hit is {:.0} (vulnerable to heavy Pinnacle slams).",
            m.phys_max_hit
        );
        hc_notes.push(msg.clone());
        if opts.hc || m.phys_max_hit < 5000.0 {
            list.push(Bottleneck {
                severity: sev,
                category: "defence",
                title: format!("Low Physical Max Hit ({:.0})", m.phys_max_hit),
                detail: msg,
                remediation: "Increase Life/ES pool, Armour, physical-taken-as conversion, or Block/Deflection.".to_string(),
            });
        }
    }
    if min_ele_max > 0.0 && min_ele_max < 15000.0 {
        let msg = format!(
            "Lowest elemental Max Hit is {:.0} (Fire {:.0}, Cold {:.0}, Lightning {:.0}).",
            min_ele_max, m.fire_max_hit, m.cold_max_hit, m.lightning_max_hit
        );
        hc_notes.push(msg.clone());
        if opts.hc {
            list.push(Bottleneck {
                severity: BottleneckSeverity::High,
                category: "defence",
                title: format!("Low Elemental Max Hit ({min_ele_max:.0})"),
                detail: msg,
                remediation: "Raise max elemental resistances or total hit pool (Life/ES)."
                    .to_string(),
            });
        }
    }
    if es_bypass_risk {
        let msg = format!(
            "ES-heavy build ({:.0} ES vs {:.0} Life) without Chaos Immunity is exposed to Bleed/Poison/Chaos ES bypass.",
            m.energy_shield, m.life
        );
        hc_notes.push(msg.clone());
        if opts.hc {
            list.push(Bottleneck {
                severity: BottleneckSeverity::High,
                category: "hc_bypass",
                title: "ES bypass risk (Bleed / Chaos vs low Life)".to_string(),
                detail: msg,
                remediation: "Cap Chaos Resistance, add Bleed/Poison charms/immunity, or transition to Chaos Inoculation.".to_string(),
            });
        }
    }

    list.sort_by(|a, b| {
        a.severity
            .cmp(&b.severity)
            .then_with(|| a.category.cmp(b.category))
            .then_with(|| a.title.cmp(&b.title))
    });

    let hc_summary = opts.hc.then_some(HcAuditSummary {
        min_elemental_max_hit: min_ele_max,
        phys_max_hit: m.phys_max_hit,
        chaos_max_hit: m.chaos_max_hit,
        es_bypass_risk,
        risk_notes: hc_notes,
    });

    (list, hc_summary)
}

/// Runs a full engine-native audit on a [`CalculateBuildRequest`].
pub fn audit_build(
    req: &CalculateBuildRequest,
    data: &BuildData,
    opts: &AuditOptions,
    localize: impl Fn(&str) -> String + Copy,
) -> Result<AuditReport, ApiError> {
    // 1. Raw baseline diagnosis + LineUsage ledger
    let (mut raw_build, mut item_errors) =
        import_build_from_request_with_classes(req, &data.passive_classes)?;
    item_errors.extend(apply_request_overrides_with(
        &mut raw_build,
        req,
        data,
        localize,
    )?);
    let raw_opts = orchestrator_options_with(req, localize)?;
    let raw_diag = diagnose(&raw_build, data, &raw_opts).map_err(|e| format!("diagnose: {e}"))?;
    let usage = line_usage(&raw_diag, &raw_build, data);

    let want_full_dps = opts.full_dps || req.full_dps;
    let raw_calc = calculate_build_with_full_dps(
        &raw_build,
        data,
        &raw_opts,
        want_full_dps,
        req.socket_groups.as_deref(),
        None,
    )
    .map_err(|e| format!("calculate raw: {e}"))?;
    let raw_full_total = raw_calc.session.output().full_dps.as_ref().map(|f| f.dps);
    let raw_stats = crate::extract_display_values(raw_calc.session.output());
    let baseline = extract_metrics(&raw_stats, raw_full_total);
    let defense_layers = extract_defense_layers(&raw_stats);

    // 2. Build PinnacleSustained dewatered request in memory (zero file mutation)
    let mut sustained_req = req.clone();
    let original_tier = req
        .enemy_tier
        .as_deref()
        .unwrap_or("pinnacle")
        .to_ascii_lowercase();
    let pinnacle_forced = !matches!(original_tier.as_str(), "pinnacle" | "uber");
    if pinnacle_forced {
        sustained_req.enemy_tier = Some("pinnacle".to_string());
    }
    if req.mode_effective == Some(false) {
        sustained_req.mode_effective = Some(true);
    }

    // Disable active flasks (preserve Charms which are passive reactive items in PoE2)
    let mut flasks_disabled = 0usize;
    if let Some(flasks) = sustained_req.flasks.as_mut() {
        for f in flasks.iter_mut() {
            if f.active && !f.slot.to_ascii_lowercase().starts_with("charm") {
                f.active = false;
                flasks_disabled += 1;
            }
        }
    }

    // Identify triggered config dewatering rules
    let mut triggered_rules: Vec<(&DewaterRule, Value)> = Vec::new();
    let raw_cfg = req.config_inputs.clone();
    let mut sustained_cfg = raw_cfg.clone();
    for rule in DEWATER_RULES {
        if let Some(val) = raw_cfg.get(rule.key)
            && rule_triggers_on_value(rule, val)
        {
            triggered_rules.push((rule, val.clone()));
            apply_dewater_rule(&mut sustained_cfg, rule);
        }
    }
    sustained_req.config_inputs = sustained_cfg;

    // Evaluate PinnacleSustained baseline
    let (mut sus_build, _) =
        import_build_from_request_with_classes(&sustained_req, &data.passive_classes)?;
    let _ = apply_request_overrides_with(&mut sus_build, &sustained_req, data, localize)?;
    let sus_opts = orchestrator_options_with(&sustained_req, localize)?;
    let sus_calc = calculate_build_with_full_dps(
        &sus_build,
        data,
        &sus_opts,
        want_full_dps,
        sustained_req.socket_groups.as_deref(),
        None,
    )
    .map_err(|e| format!("calculate sustained: {e}"))?;
    let sus_stats = crate::extract_display_values(sus_calc.session.output());
    let sus_metrics = extract_metrics(
        &sus_stats,
        sus_calc.session.output().full_dps.as_ref().map(|f| f.dps),
    );

    // Per-driver single-factor inflation attribution (only for active suspicious switches)
    let mut drivers: Vec<InflationDriver> = Vec::new();
    for (rule, orig_val) in &triggered_rules {
        let mut probe_req = req.clone();
        let mut probe_cfg = raw_cfg.clone();
        let sus_val_str = apply_dewater_rule(&mut probe_cfg, rule);
        probe_req.config_inputs = probe_cfg;
        if let Ok((mut probe_build, _)) =
            import_build_from_request_with_classes(&probe_req, &data.passive_classes)
            && apply_request_overrides_with(&mut probe_build, &probe_req, data, localize).is_ok()
            && let Ok(probe_opts) = orchestrator_options_with(&probe_req, localize)
            && let Ok(probe_calc) = calculate_build_with_full_dps(
                &probe_build,
                data,
                &probe_opts,
                want_full_dps,
                probe_req.socket_groups.as_deref(),
                None,
            )
        {
            let probe_stats = crate::extract_display_values(probe_calc.session.output());
            let probe_m = extract_metrics(
                &probe_stats,
                probe_calc.session.output().full_dps.as_ref().map(|f| f.dps),
            );
            let infl_pct = if probe_m.primary_dps > 0.0 {
                ((baseline.primary_dps - probe_m.primary_dps) / probe_m.primary_dps) * 100.0
            } else {
                0.0
            };
            if infl_pct.abs() >= 0.5 || !matches!(orig_val, Value::Bool(false)) {
                drivers.push(InflationDriver {
                    key: rule.key.to_string(),
                    category: rule.category,
                    raw_value: orig_val.to_string(),
                    sustained_value: sus_val_str,
                    dps_without: probe_m.primary_dps,
                    dps_inflation_pct: infl_pct,
                    reason: rule.reason,
                });
            }
        }
    }
    if flasks_disabled > 0 {
        let mut probe_req = req.clone();
        if let Some(flasks) = probe_req.flasks.as_mut() {
            for f in flasks.iter_mut() {
                if f.active && !f.slot.to_ascii_lowercase().starts_with("charm") {
                    f.active = false;
                }
            }
        }
        if let Ok((mut probe_build, _)) =
            import_build_from_request_with_classes(&probe_req, &data.passive_classes)
            && apply_request_overrides_with(&mut probe_build, &probe_req, data, localize).is_ok()
            && let Ok(probe_opts) = orchestrator_options_with(&probe_req, localize)
            && let Ok(probe_calc) = calculate_build_with_full_dps(
                &probe_build,
                data,
                &probe_opts,
                want_full_dps,
                probe_req.socket_groups.as_deref(),
                None,
            )
        {
            let probe_stats = crate::extract_display_values(probe_calc.session.output());
            let probe_m = extract_metrics(
                &probe_stats,
                probe_calc.session.output().full_dps.as_ref().map(|f| f.dps),
            );
            let infl_pct = if probe_m.primary_dps > 0.0 {
                ((baseline.primary_dps - probe_m.primary_dps) / probe_m.primary_dps) * 100.0
            } else {
                0.0
            };
            if infl_pct.abs() >= 0.5 {
                drivers.push(InflationDriver {
                    key: "active_flasks".to_string(),
                    category: "flask",
                    raw_value: format!("{flasks_disabled} active"),
                    sustained_value: "0 active".to_string(),
                    dps_without: probe_m.primary_dps,
                    dps_inflation_pct: infl_pct,
                    reason: "Active utility/life/mana flasks are not sustained across Pinnacle boss phases",
                });
            }
        }
    }
    drivers.sort_by(|a, b| {
        b.dps_inflation_pct
            .total_cmp(&a.dps_inflation_pct)
            .then_with(|| a.key.cmp(&b.key))
    });

    let inflation_ratio = if sus_metrics.primary_dps > 0.0 {
        baseline.primary_dps / sus_metrics.primary_dps
    } else {
        1.0
    };
    let dps_inflation_pct = (inflation_ratio - 1.0) * 100.0;
    let sheet_dps_unreliable = inflation_ratio >= 1.25 || pinnacle_forced;

    let dewatering = DewaterReport {
        raw_dps: baseline.primary_dps,
        sustained_dps: sus_metrics.primary_dps,
        raw_ehp: baseline.total_ehp,
        sustained_ehp: sus_metrics.total_ehp,
        inflation_ratio,
        dps_inflation_pct,
        sheet_dps_unreliable,
        pinnacle_forced,
        flasks_disabled,
        drivers,
    };

    // 3. Coverage gate & bottlenecks
    let coverage_gate = build_coverage_gate(&usage, item_errors.len(), opts.all_unmodelled);
    let (bottlenecks, hc_summary) =
        diagnose_bottlenecks(&baseline, &dewatering, &coverage_gate, opts);

    let character = AuditCharacterSummary {
        level: raw_build.character.level,
        class_name: raw_build.character.class_name.clone(),
        ascendancy_name: raw_build.character.ascendancy_name.clone(),
        main_skill: usage.main_skill.clone(),
        enemy_tier: original_tier,
    };

    Ok(AuditReport {
        character,
        baseline,
        dewatering,
        coverage_gate,
        defense_layers,
        bottlenecks,
        hc_summary,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::request::CharacterOverride;

    #[test]
    fn audit_detects_config_inflation_and_resistance_bottlenecks() {
        let data = crate::synthetic_build_data();
        let mut cfg = BTreeMap::new();
        cfg.insert("buffOnslaught".to_string(), Value::Bool(true));
        cfg.insert("conditionEnemyShocked".to_string(), Value::Bool(true));

        let req = CalculateBuildRequest {
            character: Some(CharacterOverride {
                level: Some(90),
                class_name: Some("Ranger".to_string()),
                ascendancy_name: Some("Deadeye".to_string()),
            }),
            config_inputs: cfg,
            enemy_tier: Some("none".to_string()),
            ..Default::default()
        };

        let report = audit_build(&req, &data, &AuditOptions::default(), |s| s.to_string()).unwrap();
        assert!(report.dewatering.pinnacle_forced);
        assert!(report.dewatering.sheet_dps_unreliable);
        assert!(
            report
                .bottlenecks
                .iter()
                .any(|b| b.category == "resistance"),
            "bare level 90 build must report uncapped resistance bottlenecks"
        );
        assert!(
            !report
                .bottlenecks
                .iter()
                .any(|b| b.detail.to_ascii_lowercase().contains("equalize")),
            "audit must never suggest equalizing elemental resistances"
        );
    }
}
