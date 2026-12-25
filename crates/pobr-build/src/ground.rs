//! Verified PoE2 1.0 mechanics grounding cards (`pobr ground`) with live
//! `BuildData.runtime_constants` engine verification (`--verify` / `--strict`).
//!
//! Eliminates PoE1-vs-PoE2 hallucinations for AI agents by bundling concise,
//! structured fact cards that are directly cross-checked against PoBR's loaded
//! official game constants.

use serde::Serialize;

use crate::BuildData;

#[derive(Debug, Clone, Serialize)]
pub struct GroundCard {
    pub id: String,
    pub category: String,
    pub title: String,
    pub aliases: Vec<String>,
    pub poe1_trap: String,
    pub poe2_rule: String,
    pub formula: String,
    pub source: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub probe: Option<GroundProbeResult>,
}

#[derive(Debug, Clone, Serialize)]
pub struct GroundProbeResult {
    pub constant_path: String,
    pub expected: String,
    pub actual: String,
    pub verified: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct GroundReport {
    pub queries: Vec<String>,
    pub verified_mode: bool,
    pub all_probes_passed: bool,
    pub failed_probes: usize,
    pub cards: Vec<GroundCard>,
}

struct BuiltinCardSpec {
    id: &'static str,
    category: &'static str,
    title: &'static str,
    aliases: &'static [&'static str],
    poe1_trap: &'static str,
    poe2_rule: &'static str,
    formula: &'static str,
}

const BUILTIN_CARDS: &[BuiltinCardSpec] = &[
    BuiltinCardSpec {
        id: "conversion",
        category: "damage",
        title: "Single-Step Damage Conversion (No Double-Dipping)",
        aliases: &[
            "convert",
            "conversion",
            "damage conversion",
            "转化",
            "伤害转化",
        ],
        poe1_trap: "In PoE1, converted damage retains original damage type tags and scales with BOTH original and final `% increased` modifiers.",
        poe2_rule: "In PoE2, conversion happens in a single step and modifiers ONLY apply to the FINAL damage type. Original-type `% increased` modifiers do NOT scale converted damage.",
        formula: "Final = Base_converted * (1 + sum(Inc_final)) * prod(More_final)",
    },
    BuiltinCardSpec {
        id: "crit",
        category: "damage",
        title: "Critical Hit Damage Bonus (+100% Base)",
        aliases: &["crit", "critical", "crit multi", "暴击", "爆伤", "暴击伤害"],
        poe1_trap: "PoE1 base Critical Strike Multiplier is 150% (+50% bonus).",
        poe2_rule: "PoE2 base Critical Damage Bonus is +100% (2.0x total hit damage). Spell and attack crit chances are independent unless specified.",
        formula: "CritMult = 1 + (BaseCritBonus=1.00) * (1 + IncCritBonus) + FlatCritBonus",
    },
    BuiltinCardSpec {
        id: "armour",
        category: "defense",
        title: "Armour Physical Damage Reduction (Ratio = 10)",
        aliases: &[
            "armour",
            "armor",
            "pdr",
            "physical mitigation",
            "护甲",
            "物理减伤",
        ],
        poe1_trap: "PoE1 armour uses factor 5: DR = A / (A + 5 * D).",
        poe2_rule: "PoE2 armour uses ArmourRatio = 10 (half as effective per point against big hits as PoE1) and caps player PDR at 90%. Applies to Physical hits only unless modified.",
        formula: "DR = min(0.90, Armour / (Armour + 10 * RawPhysHit))",
    },
    BuiltinCardSpec {
        id: "evasion_deflection",
        category: "defense",
        title: "Evasion Entropy & Deflection Mitigation",
        aliases: &["evasion", "evade", "deflect", "deflection", "闪避", "偏斜"],
        poe1_trap: "PoE1 uses Spell Suppression (50% spell mitigation); PoE2 has no Spell Suppression.",
        poe2_rule: "PoE2 Evasion caps at 95% (entropy-based) and can evade strikes/projectiles (not unblockable/slam AoEs without Acrobatics). Deflection caps at 95% and prevents 40% of deflected hit damage by default.",
        formula: "EvadeCap = 95%, DeflectionCap = 95%, BaseDeflectMitigation = 40%",
    },
    BuiltinCardSpec {
        id: "block",
        category: "defense",
        title: "Block Cap & Passive vs Active Block",
        aliases: &["block", "shield", "格挡", "举盾"],
        poe1_trap: "PoE1 splits Attack Block and Spell Block separately with 75% default cap.",
        poe2_rule: "PoE2 unified Block applies to strikes and projectiles (not ground/red-flash slams unless stated); hard cap is 90% in engine constants (base player cap 50%–75% depending on patch/mods).",
        formula: "HardBlockCap = 90% (GameConstants.block_chance_cap)",
    },
    BuiltinCardSpec {
        id: "resistances_exposure",
        category: "defense",
        title: "Elemental Resistance Cap, Hard Cap & Exposure (-30%)",
        aliases: &[
            "resist",
            "resistance",
            "overcap",
            "exposure",
            "抗性",
            "曝露",
            "溢出抗性",
        ],
        poe1_trap: "Do NOT equalize resistances or stop at exactly 75% in endgame mapping.",
        poe2_rule: "Default max elemental/chaos resistance is 75% (hard cap 90%). PoE2 Exposure lowers resistance by up to -30%, so target Cap + 15%..30% overcap on EACH element independently (never lower a high resist to match a low one).",
        formula: "TargetRes = MaxRes (75%..90%) + Overcap (>=15%), HardCap = 90%",
    },
    BuiltinCardSpec {
        id: "penetration",
        category: "damage",
        title: "Elemental Penetration Floor (0%) vs Exposure/Curses (-200%)",
        aliases: &[
            "penetration",
            "pen",
            "curse",
            "resist floor",
            "穿透",
            "减抗",
            "诅咒",
        ],
        poe1_trap: "In PoE1, Elemental Penetration CAN push enemy resistance negative.",
        poe2_rule: "In PoE2, Penetration CANNOT reduce enemy resistance below 0%. Only Exposure and Curses push enemy resistance negative (down to resist floor -200%).",
        formula: "EffectiveRes = max(0%, EnemyRes - Pen) when EnemyRes > 0; Exposure/Curses apply down to -200%",
    },
    BuiltinCardSpec {
        id: "ailments",
        category: "damage",
        title: "Damaging Ailments (Bleed 30%, Ignite 20%, Poison 20%) & Shock (20%)",
        aliases: &[
            "ailment", "bleed", "ignite", "poison", "shock", "异常", "流血", "点燃", "中毒", "感电",
        ],
        poe1_trap: "PoE1 derives DoT ailments from base damage before hit modifiers; early PoE2 0.x had 15% Bleed/5s, 4s Ignite, 2s Poison.",
        poe2_rule: "PoE2 1.0 damaging ailments scale from final hit damage: Bleed = 30%/s for 8s, Ignite = 20%/s for 5s, Poison = 20%/s for 4s (stackable), Shock base magnitude = 20% increased damage taken for 8s.",
        formula: "Bleed=30%/s*8s, Ignite=20%/s*5s, Poison=20%/s*4s, ShockMin=20%*8s",
    },
    BuiltinCardSpec {
        id: "es_recharge_ci",
        category: "defense",
        title: "Energy Shield Recharge & Chaos Inoculation (CI)",
        aliases: &[
            "es",
            "energy shield",
            "ci",
            "chaos inoculation",
            "recharge",
            "能量护盾",
            "护盾",
            "灵异之体",
        ],
        poe1_trap: "PoE1 ES recharge starts after 2s at 33.3%/s and Chaos bypasses ES.",
        poe2_rule: "PoE2 ES recharge delay is 4.0s at 12.5%/s (750%/min). Chaos damage deals double damage to ES instead of bypassing it directly (except Bleed/Poison/specific effects). CI sets Life=1 and grants full Chaos immunity.",
        formula: "ESDelay = 4.0s, ESRecharge = 750%/min (12.5%/s); CI => Life=1, ChaosImmune=true",
    },
    BuiltinCardSpec {
        id: "spirit",
        category: "skills",
        title: "Spirit Resource & Weapon-Set Persistent Reservations",
        aliases: &[
            "spirit",
            "reservation",
            "aura",
            "herald",
            "buff",
            "精魂",
            "保留",
            "光环",
        ],
        poe1_trap: "PoE1 reserves Mana for auras/heralds.",
        poe2_rule: "PoE2 uses Spirit (separate from Mana) for persistent Buffs, Auras, Heralds, Meta triggers, and Minions. Supports can multiply Spirit reservation cost; Weapon Sets 1/2/3 can allocate different active Spirit setups.",
        formula: "SpiritUnreserved = SpiritTotal - sum(BaseSpirit * SupportReservationMult)",
    },
    BuiltinCardSpec {
        id: "sockets_runes_bonded",
        category: "items",
        title: "Gear Rune/Soul Core/Idol Sockets, Limit=1 & Shaman-Only Bonded",
        aliases: &[
            "rune",
            "soul core",
            "idol",
            "bonded",
            "socket",
            "ancient",
            "符文",
            "魂核",
            "神像",
            "羁绊",
        ],
        poe1_trap: "PoE1 gear sockets hold skill gems; PoE2 skill gems have their own support sockets.",
        poe2_rule: "PoE2 gear sockets hold Runes, Soul Cores, or Idols. Legacy/AncientAugment socketables have build-wide `limit=1` (cannot equip two of the same `limit_id`). `Bonded:` lines ONLY activate on Shaman ascendancy (or Idols paired with Fox Idol in Body Armour) — NEVER count Bonded lines for non-Shaman builds!",
        formula: "count(limit_id='AncientAugment') <= 1 across all gear; Bonded active iff Shaman or Fox Idol",
    },
    BuiltinCardSpec {
        id: "waystone_regex",
        category: "utility",
        title: "PoE2 In-Game Search & Waystone Regex Syntax (<=50 chars)",
        aliases: &[
            "regex",
            "waystone",
            "vendor",
            "stash",
            "search",
            "正则",
            "换界石",
            "过滤",
        ],
        poe1_trap: "Placing `!` inside quotes (`\"!term\"`) searches for a literal exclamation mark.",
        poe2_rule: "In PoE2 search boxes, negation `!` MUST be OUTSIDE double quotes: `!\"term1|term2\"`, and total query length MUST be <= 50 characters.",
        formula: "Negation: !\"a|b|c\" (len <= 50); Include: \"x|y\"",
    },
    BuiltinCardSpec {
        id: "quality_crafting",
        category: "crafting",
        title: "PoE2 Crafting Pools, Tiered Orbs & Corrupted Locks",
        aliases: &[
            "craft", "crafting", "exalt", "chaos", "quality", "catalyst", "做装", "通货", "品质",
        ],
        poe1_trap: "PoE1 Chaos Orbs reroll an entire rare item; PoE1 Scouring Orbs strip rares.",
        poe2_rule: "PoE2 Chaos Orbs remove 1 random modifier and add 1 new modifier (no Scouring Orbs). Greater/Perfect Exalted & Chaos Orbs enforce minimum mod-level floors, eliminating low-tier dilution. Corrupted items lock normal crafting; Mirrored/Sanctified items lock edits.",
        formula: "P(hit) = sum(w_matching) / sum(w_eligible | ilvl >= mod_lvl >= lever_floor, group not blocked)",
    },
    BuiltinCardSpec {
        id: "weapon_sets",
        category: "tree",
        title: "Dual-Specialization Weapon Set Passive Points",
        aliases: &[
            "weapon set",
            "weapon swap",
            "set 1",
            "set 2",
            "武器组",
            "双天赋",
        ],
        poe1_trap: "PoE1 has a single static passive tree for both weapon sets.",
        poe2_rule: "PoE2 grants Weapon Set Skill Points that allocate exclusive passive branches per weapon set, and each skill can bind to Weapon Set 1, 2, or 3.",
        formula: "ActiveTree(set) = SharedNodes U ExclusiveNodes[set]",
    },
];

fn run_probe(id: &str, data: &BuildData) -> Option<GroundProbeResult> {
    let g = data.constants.game();
    let c = data.constants.character();
    let probe_f64 = |path: &str, expected: f64, actual: f64| GroundProbeResult {
        constant_path: path.to_string(),
        expected: format!("{expected}"),
        actual: format!("{actual}"),
        verified: (expected - actual).abs() <= 1e-6,
    };
    match id {
        "crit" => Some(probe_f64(
            "runtime_constants.character.base_critical_hit_damage_bonus",
            100.0,
            c.base_critical_hit_damage_bonus,
        )),
        "armour" => Some(probe_f64(
            "runtime_constants.game.armour_ratio",
            10.0,
            g.armour_ratio,
        )),
        "evasion_deflection" => Some(GroundProbeResult {
            constant_path: "runtime_constants.game.{evade_chance_cap,deflect_effect}".to_string(),
            expected: "evade=95, deflect=40".to_string(),
            actual: format!("evade={}, deflect={}", g.evade_chance_cap, g.deflect_effect),
            verified: (g.evade_chance_cap - 95.0).abs() <= 1e-6
                && (g.deflect_effect - 40.0).abs() <= 1e-6,
        }),
        "block" => Some(probe_f64(
            "runtime_constants.game.block_chance_cap",
            90.0,
            g.block_chance_cap,
        )),
        "resistances_exposure" => Some(GroundProbeResult {
            constant_path: "runtime_constants.{character.base_max_res,game.resist_hard_cap}"
                .to_string(),
            expected: "base_max=75, hard_cap=90".to_string(),
            actual: format!(
                "base_max={}, hard_cap={}",
                c.base_maximum_all_resistances_pct, g.resist_hard_cap
            ),
            verified: (c.base_maximum_all_resistances_pct - 75.0).abs() <= 1e-6
                && (g.resist_hard_cap - 90.0).abs() <= 1e-6,
        }),
        "penetration" => Some(probe_f64(
            "runtime_constants.game.resist_floor",
            -200.0,
            g.resist_floor,
        )),
        "ailments" => Some(GroundProbeResult {
            constant_path:
                "runtime_constants.game.{bleed,ignite,poison}_base_fraction+duration+shock_min_effect"
                    .to_string(),
            expected: "bleed=0.3/8s, ignite=0.2/5s, poison=0.2/4s, shock=20".to_string(),
            actual: format!(
                "bleed={}/{}s, ignite={}/{}s, poison={}/{}s, shock={}",
                g.bleed_base_fraction,
                g.bleed_base_duration,
                g.ignite_base_fraction,
                g.ignite_base_duration,
                g.poison_base_fraction,
                g.poison_base_duration,
                g.shock_min_effect
            ),
            verified: (g.bleed_base_fraction - 0.30).abs() <= 1e-6
                && (g.bleed_base_duration - 8.0).abs() <= 1e-6
                && (g.ignite_base_fraction - 0.20).abs() <= 1e-6
                && (g.ignite_base_duration - 5.0).abs() <= 1e-6
                && (g.poison_base_fraction - 0.20).abs() <= 1e-6
                && (g.poison_base_duration - 4.0).abs() <= 1e-6
                && (g.shock_min_effect - 20.0).abs() <= 1e-6,
        }),
        "es_recharge_ci" => Some(GroundProbeResult {
            constant_path:
                "runtime_constants.character.{es_recharge_delay,es_recharge_rate_per_min}"
                    .to_string(),
            expected: "delay=4, rate_per_min=750".to_string(),
            actual: format!(
                "delay={}, rate_per_min={}",
                c.energy_shield_recharge_delay_seconds,
                c.energy_shield_recharge_rate_per_minute_pct
            ),
            verified: (c.energy_shield_recharge_delay_seconds - 4.0).abs() <= 1e-6
                && (c.energy_shield_recharge_rate_per_minute_pct - 750.0).abs() <= 1e-6,
        }),
        _ => None,
    }
}

/// Parses optional user-supplied `poe2-logic.md` markdown sections (`## Title`)
/// into custom GroundCard entries.
pub fn parse_user_logic_markdown(markdown: &str) -> Vec<GroundCard> {
    let mut cards = Vec::new();
    let mut current_title: Option<String> = None;
    let mut current_body = Vec::new();
    let flush = |title: Option<String>, body: &mut Vec<String>, out: &mut Vec<GroundCard>| {
        if let Some(t) = title {
            let text = body.join("\n").trim().to_string();
            if !text.is_empty() {
                let id = t
                    .to_ascii_lowercase()
                    .chars()
                    .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                    .collect::<String>();
                out.push(GroundCard {
                    id: format!("custom_{}", id.trim_matches('_')),
                    category: "custom".to_string(),
                    title: t,
                    aliases: Vec::new(),
                    poe1_trap: String::new(),
                    poe2_rule: text,
                    formula: String::new(),
                    source: "user_logic",
                    probe: None,
                });
            }
        }
        body.clear();
    };
    for line in markdown.lines() {
        if let Some(heading) = line.strip_prefix("## ").or_else(|| line.strip_prefix("# ")) {
            flush(current_title.take(), &mut current_body, &mut cards);
            current_title = Some(heading.trim().to_string());
        } else {
            current_body.push(line.to_string());
        }
    }
    flush(current_title, &mut current_body, &mut cards);
    cards
}

pub fn query_ground_cards(
    queries: &[String],
    category: Option<&str>,
    verify_against: Option<&BuildData>,
    extra_user_markdown: Option<&str>,
) -> GroundReport {
    let mut all_cards: Vec<GroundCard> = BUILTIN_CARDS
        .iter()
        .map(|spec| GroundCard {
            id: spec.id.to_string(),
            category: spec.category.to_string(),
            title: spec.title.to_string(),
            aliases: spec.aliases.iter().map(|s| (*s).to_string()).collect(),
            poe1_trap: spec.poe1_trap.to_string(),
            poe2_rule: spec.poe2_rule.to_string(),
            formula: spec.formula.to_string(),
            source: "builtin",
            probe: verify_against.and_then(|d| run_probe(spec.id, d)),
        })
        .collect();

    if let Some(md) = extra_user_markdown {
        all_cards.extend(parse_user_logic_markdown(md));
    }

    let cat_low = category
        .map(|c| c.trim().to_ascii_lowercase())
        .filter(|c| !c.is_empty());

    let filtered: Vec<GroundCard> = all_cards
        .into_iter()
        .filter(|card| {
            if let Some(cat) = cat_low.as_deref()
                && card.category.to_ascii_lowercase() != cat
            {
                return false;
            }
            if queries.is_empty() {
                return true;
            }
            let hay = format!(
                "{} {} {} {} {} {}",
                card.id,
                card.category,
                card.title,
                card.aliases.join(" "),
                card.poe2_rule,
                card.poe1_trap
            )
            .to_ascii_lowercase();
            queries.iter().any(|q| {
                let ql = q.trim().to_ascii_lowercase();
                !ql.is_empty() && hay.contains(&ql)
            })
        })
        .collect();

    let failed_probes = filtered
        .iter()
        .filter(|c| c.probe.as_ref().is_some_and(|p| !p.verified))
        .count();

    GroundReport {
        queries: queries.to_vec(),
        verified_mode: verify_against.is_some(),
        all_probes_passed: failed_probes == 0,
        failed_probes,
        cards: filtered,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ground_verify_passes_poe2_1_0_constants_and_detects_legacy_drift() {
        // Legacy Default fallback (pre-1.0 bleed=0.15/5s) MUST be flagged as drift!
        let legacy = BuildData::empty();
        let legacy_report = query_ground_cards(&[], None, Some(&legacy), None);
        assert!(!legacy_report.all_probes_passed);
        assert_eq!(legacy_report.failed_probes, 1);

        // PoE2 1.0 official constants pass every single probe.
        let mut v1 = BuildData::empty();
        let mut rt = (*v1.constants).clone();
        rt.game_constants.game.bleed_base_fraction = 0.3;
        rt.game_constants.game.bleed_base_duration = 8.0;
        rt.game_constants.game.ignite_base_duration = 5.0;
        rt.game_constants.game.poison_base_duration = 4.0;
        v1.constants = std::sync::Arc::new(rt);
        let report = query_ground_cards(&[], None, Some(&v1), None);
        assert!(report.cards.len() >= 14);
        assert!(
            report.all_probes_passed,
            "failed probes: {:?}",
            report
                .cards
                .iter()
                .filter_map(|c| c.probe.as_ref().filter(|p| !p.verified))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn ground_batch_queries_and_user_markdown_parse() {
        let report = query_ground_cards(
            &["暴击".to_string(), "armour".to_string()],
            None,
            None,
            Some("## Custom Rule\nAlways cap chaos res in T16."),
        );
        assert!(report.cards.iter().any(|c| c.id == "crit"));
        assert!(report.cards.iter().any(|c| c.id == "armour"));
        let custom = query_ground_cards(
            &["chaos".to_string()],
            Some("custom"),
            None,
            Some("## Custom Rule\nAlways cap chaos res in T16."),
        );
        assert_eq!(custom.cards.len(), 1);
        assert_eq!(custom.cards[0].source, "user_logic");
    }
}
