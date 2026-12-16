//! Reported views of effects the selected skill applies on hit and of
//! character limits that no other output reads.
//!
//! None of these views changes damage or defence. The configured enemy state
//! still decides the effect: Armour Break enters damage through
//! `conditionEnemyArmourBroken` / `multiplierArmourBreak`
//! (`armour_break::apply_armour_break`), and Daze, Maim and Blind through
//! their enemy conditions. The views tell the player what to configure.
//!
//! Game sources (game table `KeywordPopups`, patch 0.5.5.4.2):
//! - Armour Break: "Some Skills, Items, Support Gems and other effects can
//!   Break Armour, which lowers a target's Armour by a specified amount. If
//!   this brings the target's Armour value to 0, their Armour is Fully Broken
//!   ... Players Break 3 times Armour against Normal Monsters and 2 times
//!   Armour against Magic Monsters."
//! - Daze: "Daze lasts for 8 seconds"; Maim: "Maim lasts for 4 seconds unless
//!   otherwise specified"; Blind: "lasts for 4 seconds unless otherwise
//!   specified".
//! - Elemental Infusions: "You can have up to 3 of each Infusion by default"
//!   (game table `GameConstants` `BaseMaximumInfusionCount` = 3).
//! - Surrounded: "You are Surrounded if there are at least 5 enemies within
//!   3 metres of you."

use pobr_data::prelude::*;

use crate::{CalcConfig, ModDb};

use super::{Env, OutputTable};

/// KeywordPopups Armour Break: break against Normal monsters is tripled and
/// against Magic monsters is doubled.
pub const ARMOUR_BREAK_VS_NORMAL: f64 = 3.0;
pub const ARMOUR_BREAK_VS_MAGIC: f64 = 2.0;
/// KeywordPopups Daze, Maim, Blind and Cover in Ash base durations, in seconds.
pub const DAZE_BASE_DURATION: f64 = 8.0;
pub const MAIM_BASE_DURATION: f64 = 4.0;
pub const BLIND_BASE_DURATION: f64 = 4.0;
pub const COVER_IN_ASH_BASE_DURATION: f64 = 4.0;
/// GameConstants `BaseMaximumInfusionCount`.
pub const BASE_MAXIMUM_INFUSIONS: f64 = 3.0;
/// 1.0 GameConstants `ImpaleMaximumStacks`.
pub const BASE_MAXIMUM_IMPALES: f64 = 20.0;
/// 1.0 GameConstants `ImpalePercentage` and `SpectralImpaleAoEDamagePercentage`.
const IMPALE_STORED_FRACTION: f64 = 0.30;
const SPECTRAL_IMPALE_EXPLOSION_FRACTION: f64 = 0.60;
/// 1.0 GameConstants.ElectrifiedImpaleAoEDamagePercentage (40 / 100).
const ELECTRIFIED_IMPALE_EXPLOSION_FRACTION: f64 = 0.40;
/// KeywordPopups Surrounded: 3 metres, in the engine's tenths of a metre.
pub const SURROUNDED_BASE_RADIUS: f64 = 30.0;

/// Damage types whose dealt damage can Break Armour, with the modifier
/// naming the percentage ("Break Armour equal to #% of Physical Damage dealt").
const DAMAGE_BREAK: [(DamageType, &str); 3] = [
    (DamageType::Physical, "PhysicalDamageAsArmourBreak"),
    (DamageType::Fire, "FireDamageAsArmourBreak"),
    (DamageType::Chaos, "ChaosDamageAsArmourBreak"),
];
/// "Break Armour equal to #% of Hit Damage dealt": every type counts.
const HIT_DAMAGE_BREAK: &str = "HitDamageAsArmourBreak";
const PHYSICAL_CRIT_DAMAGE_BREAK: &str = "PhysicalCritDamageAsArmourBreak";

/// One per-hit Armour Break, with the inputs that reconstruct it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ArmourBreakTerms {
    /// Flat Armour Break per landed hit, including each weapon's share.
    pub flat: f64,
    /// Share of the unbroken target's Armour removed on a Heavy Stunning hit.
    pub heavy_stun_percent: f64,
    /// Expected pre-scaling break contributed by critical hits only.
    pub critical_base: f64,
    pub critical_increased: f64,
    /// (modifier name, average dealt damage of that kind per hit, percentage).
    pub from_damage: Vec<(String, f64, f64)>,
    pub increased: f64,
    pub more: f64,
    pub rarity_multiplier: f64,
    /// The enemy's Armour before any configured break.
    pub enemy_armour: f64,
    /// Landed hits per second of the selected skill.
    pub hit_rate: f64,
}

impl ArmourBreakTerms {
    pub fn per_hit(&self) -> f64 {
        let damage: f64 = self
            .from_damage
            .iter()
            .map(|(_, damage, percent)| damage * percent / 100.0)
            .sum();
        let stun = self.enemy_armour * self.heavy_stun_percent / 100.0;
        (((self.flat + stun + damage) * (1.0 + self.increased / 100.0)
            + self.critical_base * self.critical_increased / 100.0)
            * self.more
            * self.rarity_multiplier)
            .max(0.0)
    }

    /// Hits until the enemy's Armour reaches 0 (Fully Broken); 0 when the
    /// hit breaks nothing or the enemy has no Armour.
    pub fn hits_to_fully_break(&self) -> f64 {
        let per_hit = self.per_hit();
        if per_hit <= 0.0 || self.enemy_armour <= 0.0 {
            return 0.0;
        }
        (super::round(self.enemy_armour / per_hit)).ceil()
    }

    pub fn time_to_fully_break(&self) -> f64 {
        if self.hit_rate <= 0.0 {
            return 0.0;
        }
        self.hits_to_fully_break() / self.hit_rate
    }
}

/// The uptime of a debuff the selected skill applies on hit.
///
/// Convention (no in-game test): landed hits are evenly spaced, each applies
/// the debuff independently with `chance`, and an application refreshes the
/// full duration. The debuff is up while at least one of the hits in the last
/// `duration` seconds applied it. With `n = hit_rate × duration` hits per
/// window, `k = ⌊n⌋` and `f = n − k`, a fraction `f` of the time the window
/// holds `k + 1` hits and `1 − f` holds `k`:
/// uptime = f·(1 − (1 − p)^(k+1)) + (1 − f)·(1 − (1 − p)^k).
/// At 100% chance this is min(1, hit_rate × duration). The exact spacing is
/// used rather than a Poisson approximation because hits of a repeated skill
/// are periodic, not random arrivals.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DebuffUptimeTerms {
    /// Chance to apply per landed hit, in percent.
    pub chance: f64,
    pub hit_rate: f64,
    pub base_duration: f64,
    pub increased_duration: f64,
    /// The enemy's debuff expiration multiplier (`ailment::debuff_duration_mult`).
    pub enemy_duration: f64,
    pub enabled: bool,
}

impl DebuffUptimeTerms {
    pub fn duration(&self) -> f64 {
        (self.base_duration * (1.0 + self.increased_duration / 100.0) * self.enemy_duration)
            .max(0.0)
    }

    pub fn hits_per_duration(&self) -> f64 {
        self.hit_rate * self.duration()
    }

    /// Uptime in percent.
    pub fn uptime(&self) -> f64 {
        if !self.enabled {
            return 0.0;
        }
        let p = (self.chance / 100.0).clamp(0.0, 1.0);
        let n = self.hits_per_duration().max(0.0);
        if p <= 0.0 || n <= 0.0 {
            return 0.0;
        }
        let k = n.floor();
        let f = n - k;
        let miss = 1.0 - p;
        100.0 * (f * (1.0 - miss.powf(k + 1.0)) + (1.0 - f) * (1.0 - miss.powf(k)))
    }
}

/// A count, radius or delay from a base and its modifiers.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ScaledTerms {
    pub base: f64,
    pub added: f64,
    pub increased: f64,
    pub more: f64,
    pub enabled: bool,
}

impl ScaledTerms {
    fn factor(&self) -> f64 {
        ((1.0 + self.increased / 100.0) * self.more).max(0.0)
    }
}

/// Every view this module fills, held in the output table.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EffectTerms {
    pub armour_break: ArmourBreakTerms,
    pub pin: PinApplicationTerms,
    pub impale: ImpaleTerms,
    /// Percent of landed hits that directly Freeze the configured full-life
    /// target through Opening Blows, weighted by each hand's chance to land.
    pub opening_blow_freeze_chance: f64,
    /// Chance per landed weapon hit to Sunder the target's Fully Broken Armour.
    pub sunder_armour_chance: f64,
    /// Corrupted Blood from one landed hit before the enemy's storage limit.
    pub corrupted_blood_per_hit: f64,
    /// Daze, Maim, Blind and Covered in Ash, in [`DEBUFFS`] order.
    pub uptime: [DebuffUptimeTerms; 4],
    /// Sand in the Eyes reflects a successful hit's Blind, without a second roll.
    pub self_blind_chance_on_hit: f64,
    /// Self Immolation (`ignites_reflected_to_self`) reflects Ignite inflicted on hit.
    pub self_ignite_chance_on_hit: f64,
    /// Fire, Cold and Lightning maximum Infusions (base + added).
    pub infusions: [ScaledTerms; 3],
    /// Duration of a collected Elemental Infusion in seconds.
    pub infusion_duration: ScaledTerms,
    /// Surrounded radius (tenths of a metre before the area factor).
    pub surrounded: ScaledTerms,
    /// Curse activation delay (seconds before modifiers).
    pub curse_delay: ScaledTerms,
    /// Remnants per use: 1 + chance / 100 (`added` is the chance).
    pub remnants: ScaledTerms,
}

/// Static Impale figures for the selected skill and the configured target.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ImpaleTerms {
    pub maximum: f64,
    /// Pre-mitigation damage stored by one newly inflicted stack.
    pub stored_per_stack: f64,
    /// Pre-mitigation Chaos area damage when one such stack is extracted.
    pub spectral_explosion_per_stack: f64,
    /// Estimated Neurotoxin accumulation (%) from one extracted Spectral Impale
    /// explosion using `GameConstants.NeurotoxinMultiplier` (80), gated by
    /// `MinNeurotoxinPercentAppliedPerHit` (1%) and capped at
    /// `MaxNeurotoxinPercentAppliedPerHitVsUnique` (20%) against Unique targets
    /// (100% otherwise). Client `KeywordPopups.Neurotoxin` prose says "1% per 5%"
    /// (`* 20`); we prefer the runtime `GameConstants` numeric table over tooltip
    /// text (unverified in-game).
    pub neurotoxin_buildup_per_stack: f64,
    /// Base Lightning area damage per extracted Electrified Impale.
    pub electrified_explosion_per_stack: f64,
    /// Expected number of pre-existing stacks extracted by a landed hit.
    pub extracted_per_hit: f64,
}

pub(super) fn impale_limit(db: &ModDb, cfg: &CalcConfig) -> f64 {
    (BASE_MAXIMUM_IMPALES + base(db, &global_cfg(cfg), "AdditionalMaximumImpales")).max(0.0)
}

pub(super) fn configured_impales(env: &Env, maximum: f64) -> f64 {
    let cfg = env
        .cfg
        .clone()
        .with_condition("Combat", env.cfg.mode_combat);
    env.enemy
        .mod_db
        .get_multiplier("ImpaleStacks", &cfg)
        .floor()
        .clamp(0.0, maximum)
}

fn impale_terms(env: &Env, pre_mitigation: &[(DamageType, f64)], hit_rate: f64) -> ImpaleTerms {
    let db = &env.player.mod_db;
    let mut terms = ImpaleTerms {
        maximum: impale_limit(db, &env.cfg),
        ..Default::default()
    };
    if hit_rate <= 0.0 {
        return terms;
    }

    let available = env
        .cfg
        .multiplier(super::PassMultiplier::ImpalesOnTarget.as_str());
    if available == 0.0
        && db.named("ImpalesOnHit").next().is_none()
        && db.named("ImpalesOnHitPerMonsterPower").next().is_none()
    {
        return terms;
    }
    let mut landed = 0.0;
    let mut inflicted = 0.0;
    let mut spectral = 0.0;
    let mut electrified = 0.0;
    let output = &env.player.output;
    for (hand, cfg, _) in super::perform::pass_scopes(env) {
        let hand = match hand {
            crate::HandTag::Single | crate::HandTag::MainHand => output.main_hand.as_ref(),
            crate::HandTag::OffHand => output.off_hand.as_ref(),
        };
        let cfg = hit_cfg(&cfg);
        let hit_chance = hand.map_or(output.hit_chance, |hand| hand.hit_chance);
        landed += hit_chance;
        // Graven Stakes is a single-weapon attack. Target Power changes how
        // many Impales it applies, which does not change the damage per stack.
        let count = base(db, &cfg, "ImpalesOnHit").max(0.0)
            + f64::from(u8::from(db.flag(&cfg, "ImpalesOnHitPerMonsterPower")));
        if count > 0.0 && !db.flag(&cfg, "CannotImpale") {
            let cold_can_impale = db.flag(&cfg, "ColdCanImpale");
            let basis: f64 = hand
                .map_or(pre_mitigation, |hand| hand.stored_combined_avg.as_slice())
                .iter()
                .filter(|(kind, _)| {
                    *kind == DamageType::Physical || (*kind == DamageType::Cold && cold_can_impale)
                })
                .map(|(_, damage)| damage)
                .sum();
            let magnitude = ["ImpaleEffect"];
            let stored = basis
                * IMPALE_STORED_FRACTION
                * (1.0 + db.sum_by_name(ModType::Inc, &cfg, &magnitude) / 100.0).max(0.0)
                * db.more_by_name(&cfg, &magnitude);
            let weight = count.min(terms.maximum) * hit_chance;
            terms.stored_per_stack += weight * stored;
            inflicted += weight;
            if db.flag(&cfg, "SpectralImpales") {
                terms.spectral_explosion_per_stack +=
                    weight * stored * SPECTRAL_IMPALE_EXPLOSION_FRACTION;
                spectral += weight;
            }
            // local_impales_are_electrified applies only to stacks from this hand.
            if db.flag(&cfg, "ElectrifiedImpales") {
                terms.electrified_explosion_per_stack +=
                    weight * stored * ELECTRIFIED_IMPALE_EXPLOSION_FRACTION;
                electrified += weight;
            }
            // 1.0 Impale tooltip: a hit capable of inflicting Impale cannot extract.
            continue;
        }
        if (cfg.is_attack() || (cfg.is_spell() && db.flag(&cfg, "SpellsCanExtractImpale")))
            && !db.flag(&cfg, "CannotExtractImpale")
        {
            // Dreadfist (`critical_hits_cannot_extract_impale`): only non-critical
            // hits extract Impale stacks.
            let extract_share = if db.flag(&cfg, "CritCannotExtractImpale") {
                let crit_chance = hand
                    .map_or(output.crit_chance, |hand| hand.crit_chance)
                    .clamp(0.0, 1.0);
                1.0 - crit_chance
            } else {
                1.0
            };
            let extra = base(db, &cfg, "AdditionalImpalesExtracted").max(0.0);
            // Each full 100% guarantees an extra, with one roll for the remainder.
            let chance = base(db, &cfg, "SurpassingAdditionalImpaleExtractionChance").max(0.0);
            terms.extracted_per_hit +=
                hit_chance * extract_share * available.min(1.0 + extra + chance / 100.0);
        }
    }
    if inflicted > 0.0 {
        terms.stored_per_stack /= inflicted;
    }
    if spectral > 0.0 {
        terms.spectral_explosion_per_stack /= spectral;
        if db.flag(&env.cfg, "ImpaleExplosionsInflictNeurotoxin") {
            let threshold = super::perform::enemy_ailment_threshold_effective(
                &env.enemy.mod_db,
                &env.cfg,
                env.enemy.level,
            );
            if threshold > 0.0 {
                // `GameConstants.NeurotoxinMultiplier` (80, Divisor 1) sits in the same
                // family/units as `IgniteChanceMultiplier` (20) and `ShockChanceMultiplier`
                // (25): `(damage / threshold) * multiplier`. Client `KeywordPopups.Neurotoxin`
                // prose still states "1% for every 5% of the target's Ailment Threshold"
                // (`* 20`, 4x lower); we follow the numeric `GameConstants` table rather
                // than tooltip text and apply both `MinNeurotoxinPercentAppliedPerHit` (1%)
                // and `MaxNeurotoxinPercentAppliedPerHitVsUnique` (20% vs Unique, 100%
                // otherwise). Unverified in-game.
                let game = env.cfg.constants.game();
                let raw =
                    (terms.spectral_explosion_per_stack / threshold) * game.neurotoxin_multiplier;
                if raw >= game.neurotoxin_min_buildup_per_hit {
                    let cap = if env.enemy.mod_db.flag(&env.cfg, "Condition:Unique") {
                        game.neurotoxin_max_buildup_per_hit_vs_unique
                    } else {
                        100.0
                    };
                    terms.neurotoxin_buildup_per_stack = raw.min(cap);
                }
            }
        }
    }
    if electrified > 0.0 {
        terms.electrified_explosion_per_stack /= electrified;
    }
    if landed > 0.0 {
        terms.extracted_per_hit /= landed;
    }
    terms
}

/// Pin application requirements, not a prediction of the enemy's current state.
/// `KeywordPopups.PrimedPin` gives 40/50/60/70% buildup by monster rarity.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PinApplicationTerms {
    pub enabled: bool,
    pub on_primed: bool,
    pub primed_threshold: f64,
    pub duration: super::ailment::AilmentDurationTerms,
    pub enemy_duration: f64,
}

impl PinApplicationTerms {
    pub fn required_buildup(&self) -> f64 {
        if !self.enabled {
            0.0
        } else if self.on_primed {
            self.primed_threshold
        } else {
            100.0
        }
    }

    pub fn duration(&self) -> f64 {
        if self.enabled {
            (self.duration.value() * self.enemy_duration).max(0.0)
        } else {
            0.0
        }
    }
}

/// One uptime view: (output id, chance modifier, duration modifier, base
/// duration, flag that stops the skill inflicting it, enemy immunity flag).
pub type DebuffView = (
    &'static str,
    &'static str,
    Option<&'static str>,
    f64,
    &'static str,
    Option<&'static str>,
);

/// Uptime views for Daze, Maim, Blind and Covered in Ash.
pub const DEBUFFS: [DebuffView; 4] = [
    (
        "DazeUptime",
        "DazeChance",
        Some("DazeDuration"),
        DAZE_BASE_DURATION,
        "CannotDaze",
        None,
    ),
    (
        "MaimUptime",
        "MaimChance",
        None,
        MAIM_BASE_DURATION,
        "CannotMaim",
        Some("MaimImmune"),
    ),
    (
        "BlindUptime",
        "BlindChance",
        Some("BlindDuration"),
        BLIND_BASE_DURATION,
        "CannotBlind",
        Some("BlindImmune"),
    ),
    (
        "CoveredInAshUptime",
        "CoverInAshChance",
        Some("CoverInAshDuration"),
        COVER_IN_ASH_BASE_DURATION,
        "CannotCoverInAsh",
        None,
    ),
];

pub const INFUSIONS: [(&str, &str); 3] = [
    ("MaximumFireInfusions", "MaximumFireInfusions"),
    ("MaximumColdInfusions", "MaximumColdInfusions"),
    ("MaximumLightningInfusions", "MaximumLightningInfusions"),
];
/// "+# to maximum number of Elemental Infusions" (`additional_maximum_infusion_stacks`).
pub const ALL_INFUSIONS: &str = "MaximumElementalInfusions";

impl EffectTerms {
    pub fn surrounded_radius_metres(&self) -> f64 {
        if !self.surrounded.enabled {
            return 0.0;
        }
        super::skill_mechanics::calc_radius(
            self.surrounded.base + self.surrounded.added,
            self.surrounded.factor(),
        ) / 10.0
    }

    pub fn curse_activation_delay(&self) -> f64 {
        if !self.curse_delay.enabled {
            return 0.0;
        }
        ((self.curse_delay.base + self.curse_delay.added) * self.curse_delay.factor()).max(0.0)
    }

    pub fn maximum_infusions(&self, index: usize) -> f64 {
        let t = &self.infusions[index];
        (t.base + t.added).max(0.0)
    }

    pub fn elemental_infusion_duration(&self) -> f64 {
        (self.infusion_duration.base * self.infusion_duration.factor()).max(0.0)
    }

    pub fn remnants_per_use(&self) -> f64 {
        if !self.remnants.enabled {
            return 0.0;
        }
        self.remnants.base + self.remnants.added.max(0.0) / 100.0
    }
}

fn hit_cfg(cfg: &CalcConfig) -> CalcConfig {
    cfg.clone()
        .with_flags(cfg.flags | ModFlags::HIT)
        .with_keyword_flags(cfg.keyword_flags | KeywordFlags::HIT)
}

fn global_cfg(cfg: &CalcConfig) -> CalcConfig {
    let mut global = cfg.clone();
    global.flags = ModFlags::NONE;
    global.keyword_flags = KeywordFlags::NONE;
    global.skill_types = SkillTypes::NONE;
    global.skill_name = None;
    global
}

fn base(db: &ModDb, cfg: &CalcConfig, name: &str) -> f64 {
    db.sum_by_name(ModType::Base, cfg, &[name])
}

/// Landed hits per second of the selected skill: its effective rate, the DPS
/// multiplier the hit DPS uses (repeats and the like) and the chance to hit.
/// Zero for a skill that does not hit.
pub(crate) fn landed_hit_rate(env: &Env) -> f64 {
    let cfg = &env.cfg;
    let can_hit = cfg.flags.intersects(ModFlags::HIT) || cfg.skill_name.is_none();
    if !can_hit || env.player.mod_db.flag(cfg, "DealNoDamage") {
        return 0.0;
    }
    let out = &env.player.output;
    let multiplier = super::scaled_damage::dps_end_factors(&env.player.mod_db, cfg, None)
        .hit_rate_multiplier
        .max(0.0);
    out.effective_action_rate.max(0.0) * multiplier * out.hit_chance.clamp(0.0, 1.0)
}

/// Both alternating and simultaneous dual attacks attempt one hit from each
/// hand per pair. Divide each hand's chance by the expected landed hits per pair.
fn landed_hand_weights(out: &OutputTable) -> [f64; 2] {
    let chances = [&out.main_hand, &out.off_hand]
        .map(|hand| hand.as_ref().map_or(0.0, |hand| hand.hit_chance));
    let total: f64 = chances.iter().sum();
    if total > 0.0 {
        chances.map(|chance| chance / total)
    } else {
        [0.0; 2]
    }
}

fn weapon_hit_chances(env: &Env, hit_rate: f64) -> (f64, f64) {
    let player = &env.player.mod_db;
    let enemy = &env.enemy.mod_db;
    if hit_rate <= 0.0
        || (player.named("FreezeOnOpeningBlow").next().is_none()
            && player.named("SunderArmourChance").next().is_none())
    {
        return (0.0, 0.0);
    }

    let [main, off] = landed_hand_weights(&env.player.output);
    let mut freeze = 0.0;
    let mut sunder = 0.0;
    for (hand, cfg, _) in super::perform::pass_scopes(env) {
        let weight = match hand {
            crate::HandTag::Single | crate::HandTag::MainHand => main,
            crate::HandTag::OffHand => off,
        };
        let cfg = hit_cfg(&cfg);
        if weight <= 0.0 || player.flag(&cfg, "DealNoDamage") {
            continue;
        }
        if player.flag(&cfg, "FreezeOnOpeningBlow")
            && !player.flag(&cfg, "CannotFreeze")
            && !enemy.flag(&cfg, "FreezeImmune")
            && !enemy.flag(&cfg, "ElementalAilmentImmune")
        {
            freeze += weight;
        }
        // local_chance_%_to_inflict_sundered_armour_on_hit rolls for the
        // hitting hand. The rule requires an already Fully Broken target.
        if cfg.mode_effective && !enemy.flag(&cfg, "ArmourBreakImmune") {
            sunder += weight * base(player, &cfg, "SunderArmourChance").clamp(0.0, 100.0);
        }
    }
    ((100.0 * freeze).clamp(0.0, 100.0), sunder.clamp(0.0, 100.0))
}

/// Average damage per landed hit by type, using mitigated averages in effective
/// mode and stored averages in panel mode.
fn dealt_damage(
    out: &OutputTable,
    combined: &[(DamageType, f64)],
    weights: [f64; 2],
    critical_only: bool,
) -> Vec<(DamageType, f64)> {
    if out.main_hand.is_none() && out.off_hand.is_none() {
        return combined.to_vec();
    }
    let mut totals: Vec<(DamageType, f64)> = Vec::new();
    for (hand, weight) in [&out.main_hand, &out.off_hand].into_iter().zip(weights) {
        let Some(hand) = hand else { continue };
        if weight == 0.0 {
            continue;
        }
        let damage_by_type = if critical_only {
            &hand.crit_avg
        } else if hand.mitigated_avg.is_empty() {
            &hand.stored_combined_avg
        } else {
            &hand.mitigated_avg
        };
        for &(kind, damage) in damage_by_type {
            let share = damage * weight;
            match totals.iter_mut().find(|(k, _)| *k == kind) {
                Some(entry) => entry.1 += share,
                None => totals.push((kind, share)),
            }
        }
    }
    totals
}

fn flat_armour_break(env: &Env, cfg: &CalcConfig, [main, off]: [f64; 2], stun: f64) -> (f64, f64) {
    let db = &env.player.mod_db;
    let name = "ArmourBreakPerHit";
    let crit_name = "ArmourBreakOnCrit";
    let has_weapon_break = !env.hand_sources.is_empty()
        && db.named(name).chain(db.named(crit_name)).any(|modifier| {
            modifier.mod_type == ModType::Base
                && modifier.tags.iter().any(|tag| {
                    matches!(
                        tag,
                        crate::ModTag::Condition { var, .. }
                            if matches!(var.as_str(), "MainHandAttack" | "OffHandAttack")
                    )
                })
        });
    if !has_weapon_break {
        let flat = base(db, cfg, name);
        let crit_flat = base(db, cfg, crit_name);
        let out = &env.player.output;
        let crit = match (&out.main_hand, &out.off_hand) {
            (Some(a), Some(b)) => main * a.crit_chance + off * b.crit_chance,
            _ => out.crit_chance,
        };
        let crit_added = crit_flat * crit;
        return (flat + crit_added, (flat + stun) * crit + crit_added);
    }

    let mut broken = 0.0;
    let mut critical = 0.0;
    for (hand, scope, _) in super::perform::pass_scopes(env) {
        let weight = match hand {
            crate::HandTag::Single | crate::HandTag::MainHand => main,
            crate::HandTag::OffHand => off,
        };
        if weight > 0.0 {
            let scope_cfg = hit_cfg(&scope);
            let amount = weight * base(db, &scope_cfg, name);
            let crit_amount = weight * base(db, &scope_cfg, crit_name);
            let source = match hand {
                crate::HandTag::Single | crate::HandTag::MainHand => {
                    env.player.output.main_hand.as_ref()
                }
                crate::HandTag::OffHand => env.player.output.off_hand.as_ref(),
            };
            let crit_chance = source.map_or(0.0, |hand| hand.crit_chance);
            let crit_added = crit_amount * crit_chance;
            broken += amount + crit_added;
            critical += (amount + weight * stun) * crit_chance + crit_added;
        }
    }
    (broken, critical)
}

fn armour_break_terms(
    env: &Env,
    combined: &[(DamageType, f64)],
    crit_avg: &[(DamageType, f64)],
    hit_rate: f64,
) -> ArmourBreakTerms {
    let db = &env.player.mod_db;
    let enemy = &env.enemy.mod_db;
    let cfg = hit_cfg(&env.cfg);
    if hit_rate <= 0.0 && env.cfg.skill_name.is_some()
        || db.flag(&cfg, "CannotArmourBreak")
        || enemy.flag(&cfg, "ArmourBreakImmune")
    {
        return ArmourBreakTerms {
            more: 1.0,
            rarity_multiplier: 1.0,
            ..Default::default()
        };
    }
    let out = &env.player.output;
    let weights = landed_hand_weights(out);
    let damage = dealt_damage(out, combined, weights, false);
    let enemy_armour = env
        .unbroken_enemy_armour
        .unwrap_or_else(|| super::armour_break::enemy_armour(enemy, &env.cfg));
    // Shattering Blow (armour_break_%_of_armour_on_heavy_stunning).
    // Use the explicit per-hit assumption, never the enemy's current stun.
    let heavy_stun_percent = if env.heavy_stun_terms.as_ref().is_some_and(|t| t.enabled) {
        base(db, &cfg, "ArmourBreakOnHeavyStunPercent")
    } else {
        0.0
    };
    let (flat, mut critical_base) = flat_armour_break(
        env,
        &cfg,
        weights,
        enemy_armour * heavy_stun_percent / 100.0,
    );
    let critical_increased = db.sum_by_name(ModType::Inc, &cfg, &["CriticalArmourBreak"]);
    let spell_crit_percent = base(db, &cfg, PHYSICAL_CRIT_DAMAGE_BREAK);
    // crit_avg already includes the chance to crit and the mitigation of
    // that leg. A second multiplication by critical chance would undercount.
    let critical = if critical_increased != 0.0 || spell_crit_percent != 0.0 {
        dealt_damage(out, crit_avg, weights, true)
    } else {
        Vec::new()
    };
    let mut from_damage = Vec::new();
    for (kind, name) in DAMAGE_BREAK
        .into_iter()
        .map(|(k, n)| (Some(k), n))
        .chain([(None, HIT_DAMAGE_BREAK)])
    {
        let percent = base(db, &cfg, name);
        if percent != 0.0 {
            let sum = |parts: &[(DamageType, f64)]| {
                parts
                    .iter()
                    .filter(|(k, _)| kind.is_none_or(|t| t == *k))
                    .map(|(_, d)| d)
                    .sum::<f64>()
            };
            from_damage.push((name.to_string(), sum(&damage), percent));
            critical_base += sum(&critical) * percent / 100.0;
        }
    }
    if spell_crit_percent != 0.0 {
        let physical: f64 = critical
            .iter()
            .filter(|(k, _)| *k == DamageType::Physical)
            .map(|(_, d)| d)
            .sum();
        from_damage.push((
            PHYSICAL_CRIT_DAMAGE_BREAK.to_string(),
            physical,
            spell_crit_percent,
        ));
        critical_base += physical * spell_crit_percent / 100.0;
    }
    let names = ["ArmourBreakPerHit"];
    let rarity_multiplier = if enemy.flag(&cfg, "Condition:Unique")
        || enemy.flag(&cfg, "Condition:Rare")
        || enemy.flag(&cfg, "Condition:RareOrUnique")
    {
        1.0
    } else if enemy.flag(&cfg, "Condition:Magic") {
        ARMOUR_BREAK_VS_MAGIC
    } else {
        ARMOUR_BREAK_VS_NORMAL
    };
    ArmourBreakTerms {
        flat,
        heavy_stun_percent,
        critical_base,
        critical_increased,
        from_damage,
        increased: db.sum_by_name(ModType::Inc, &cfg, &names),
        more: db.more_by_name(&cfg, &names),
        rarity_multiplier,
        enemy_armour,
        hit_rate,
    }
}

fn uptime_terms(env: &Env, hit_rate: f64) -> [DebuffUptimeTerms; 4] {
    let db = &env.player.mod_db;
    let enemy = &env.enemy.mod_db;
    let cfg = hit_cfg(&env.cfg);
    DEBUFFS.map(|(id, chance, duration, base_duration, cannot, immune)| {
        let chance = if id == "DazeUptime" {
            env.player.output.daze_chance
        } else {
            base(db, &cfg, chance).clamp(0.0, 100.0)
        };
        let base_duration = if id == "CoveredInAshUptime" {
            let custom = db.max_of_by_name(ModType::Base, &cfg, &["CoverInAshDurationBase"]);
            if custom > 0.0 { custom } else { base_duration }
        } else {
            base_duration
        };
        DebuffUptimeTerms {
            chance,
            hit_rate,
            base_duration,
            increased_duration: duration
                .map_or_default(|name| db.sum_by_name(ModType::Inc, &cfg, &[name])),
            enemy_duration: super::ailment::debuff_duration_mult(enemy, &env.cfg),
            enabled: !db.flag(&cfg, cannot) && !immune.is_some_and(|flag| enemy.flag(&cfg, flag)),
        }
    })
}

fn scaled(db: &ModDb, cfg: &CalcConfig, base: f64, added: &[&str], names: &[&str]) -> ScaledTerms {
    ScaledTerms {
        base,
        added: db.sum_by_name(ModType::Base, cfg, added),
        increased: db.sum_by_name(ModType::Inc, cfg, names),
        more: db.more_by_name(cfg, names),
        enabled: true,
    }
}

fn curse_delay_terms(db: &ModDb, cfg: &CalcConfig) -> ScaledTerms {
    let applies_curse = cfg.skill_types_intersect(SkillTypes::APPLIES_CURSE);
    if !applies_curse {
        return ScaledTerms::default();
    }
    // `curse_delay_+%` reads "#% slower Curse Activation" and parses as a
    // negative CurseActivation speed; CurseDelay is the delay itself.
    let mut terms = scaled(db, cfg, 0.0, &["CurseDelayBase"], &["CurseDelay"]);
    terms.increased -= db.sum_by_name(ModType::Inc, cfg, &["CurseActivation"]);
    terms
}

/// Default consumptions of a fresh Freeze or Pin, not a count of remaining uses.
/// The 1.0 patch notes distinguish Normal/Magic, Rare and Unique monsters.
pub fn base_immobilisation_consumptions(env: &Env) -> u8 {
    if env.enemy.mod_db.flag(&env.cfg, "Condition:Unique") {
        3
    } else if env.enemy.mod_db.flag(&env.cfg, "Condition:Rare")
        || env.enemy.mod_db.flag(&env.cfg, "Condition:RareOrUnique")
    {
        2
    } else {
        1
    }
}

pub(super) fn primed_buildup_threshold(enemy: &ModDb, cfg: &CalcConfig) -> f64 {
    if enemy.flag(cfg, "Condition:Unique") {
        70.0
    } else if enemy.flag(cfg, "Condition:Rare") || enemy.flag(cfg, "Condition:RareOrUnique") {
        60.0
    } else if enemy.flag(cfg, "Condition:Magic") {
        50.0
    } else {
        40.0
    }
}

fn pin_application_terms(env: &Env, hit_rate: f64) -> PinApplicationTerms {
    let db = &env.player.mod_db;
    let enemy = &env.enemy.mod_db;
    let cfg = hit_cfg(&env.cfg);
    let on_primed = db.flag(&cfg, "PinOnPrimed");
    let names = ["EnemyPinDuration"];
    let target = ["SelfPinDuration"];
    PinApplicationTerms {
        enabled: hit_rate > 0.0
            && !db.flag(&cfg, "CannotPin")
            && !enemy.flag(&cfg, "PinImmune")
            && (on_primed || env.player.output.pin_buildup_avg > 0.0),
        on_primed,
        primed_threshold: primed_buildup_threshold(enemy, &cfg),
        duration: super::ailment::AilmentDurationTerms {
            base: cfg.constants.game().pin_base_duration,
            increased: db.sum_by_name(ModType::Inc, &cfg, &names)
                + enemy.sum_by_name(ModType::Inc, &cfg, &target),
            more: db.more_by_name(&cfg, &names) * enemy.more_by_name(&cfg, &target),
        },
        enemy_duration: super::ailment::debuff_duration_mult(enemy, &cfg),
    }
}

/// `combined` is the selected hit's per-type damage (mitigated in effective
/// mode), the same input Heavy Stun and Pin buildup read.
pub(super) fn fill(
    env: &mut Env,
    combined: &[(DamageType, f64)],
    crit_avg: &[(DamageType, f64)],
    pre_mitigation: &[(DamageType, f64)],
) {
    let hit_rate = landed_hit_rate(env);
    let db = &env.player.mod_db;
    let cfg = &env.cfg;
    let global = global_cfg(cfg);
    let generates_remnants = cfg.skill_types_intersect(SkillTypes::GENERATES_REMNANTS);
    let mut remnants = scaled(db, cfg, 1.0, &["AdditionalRemnantChance"], &[]);
    remnants.enabled = generates_remnants;
    let uptime = uptime_terms(env, hit_rate);
    let blind = &uptime[2];
    let self_blind_chance_on_hit = if db.flag(cfg, "ReflectBlindToSelf")
        && blind.enabled
        && hit_rate > 0.0
        && !db.flag(cfg, "BlindImmune")
        && !db.flag(cfg, "Condition:CannotBeBlinded")
    {
        blind.chance
    } else {
        0.0
    };
    let self_ignite_chance_on_hit = if db.flag(cfg, "ReflectIgniteToSelf")
        && hit_rate > 0.0
        && !db.flag(cfg, "CannotIgnite")
        && !db.flag(cfg, "IgniteImmune")
        && env.player.output.avoid_ignite < 100.0
    {
        let out = &env.player.output;
        let apply_chance = out
            .ailment_terms
            .iter()
            .find(|(kind, _)| *kind == AilmentType::Ignite)
            .map_or(0.0, |(_, stage)| {
                let [main, off] = landed_hand_weights(out);
                if stage.passes.len() > 1 && (main > 0.0 || off > 0.0) {
                    stage
                        .passes
                        .iter()
                        .map(|(hand, t)| {
                            let weight = match hand {
                                crate::HandTag::Single | crate::HandTag::MainHand => main,
                                crate::HandTag::OffHand => off,
                            };
                            weight * t.apply_chance
                        })
                        .sum::<f64>()
                } else {
                    stage.passes.first().map_or(0.0, |(_, t)| t.apply_chance)
                }
            });
        let avoid = (out.avoid_ignite / 100.0).clamp(0.0, 1.0);
        (apply_chance * (1.0 - avoid) * 100.0).clamp(0.0, 100.0)
    } else {
        0.0
    };
    let (opening_blow_freeze_chance, sunder_armour_chance) = weapon_hit_chances(env, hit_rate);
    // Malice (ambushing_strikes_inflict_corrupted_blood_%_damage_dealt)
    // uses damage dealt by the hit, including non-Physical components. The
    // debuff is consumed separately, so it adds nothing to this hit's DPS.
    let percent = base(db, cfg, "HitDamageAsCorruptedBlood");
    let corrupted_blood_per_hit =
        if percent > 0.0 && hit_rate > 0.0 && !env.enemy.mod_db.flag(cfg, "CorruptedBloodImmune") {
            let out = &env.player.output;
            let dealt = dealt_damage(out, combined, landed_hand_weights(out), false);
            dealt.iter().map(|(_, damage)| damage).sum::<f64>() * percent / 100.0
        } else {
            0.0
        };
    let terms = EffectTerms {
        armour_break: armour_break_terms(env, combined, crit_avg, hit_rate),
        pin: pin_application_terms(env, hit_rate),
        impale: impale_terms(env, pre_mitigation, hit_rate),
        opening_blow_freeze_chance,
        sunder_armour_chance,
        corrupted_blood_per_hit,
        uptime,
        self_blind_chance_on_hit,
        self_ignite_chance_on_hit,
        infusions: INFUSIONS.map(|(_, name)| {
            scaled(
                db,
                &global,
                BASE_MAXIMUM_INFUSIONS,
                &[name, ALL_INFUSIONS],
                &[],
            )
        }),
        // Collected Elemental Infusion duration from `GameConstants.BaseInfusionDurationMs`
        // (20000 ms = 20s; distinct from ground remnant `InfusionRemnantBaseDuration` = 12000 ms).
        infusion_duration: scaled(
            db,
            &global,
            env.cfg.constants.game().base_infusion_duration_seconds,
            &[],
            &["ElementalInfusionDuration"],
        ),
        surrounded: scaled(
            db,
            &global,
            SURROUNDED_BASE_RADIUS,
            &[],
            &["SurroundedArea"],
        ),
        curse_delay: curse_delay_terms(db, cfg),
        remnants,
    };
    env.player.output.effect_terms = terms;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uptime_reduces_to_rate_times_duration_at_full_chance() {
        let t = |chance, hit_rate| DebuffUptimeTerms {
            chance,
            hit_rate,
            base_duration: 4.0,
            increased_duration: 0.0,
            enemy_duration: 1.0,
            enabled: true,
        };
        // One hit every 10 s with a 4 s debuff: up 40% of the time.
        assert!((t(100.0, 0.1).uptime() - 40.0).abs() < 1e-9);
        assert!((t(100.0, 2.0).uptime() - 100.0).abs() < 1e-9);
        // 2 hits/s × 4 s = 8 hits per window at 10%: 1 − 0.9^8.
        assert!((t(10.0, 2.0).uptime() - 100.0 * (1.0 - 0.9f64.powi(8))).abs() < 1e-9);
        // 1.5 hits per window at 50%: half the time 1 hit, half 2 hits.
        let half = 0.5 * (1.0 - 0.25) + 0.5 * 0.5;
        assert!((t(50.0, 0.375).uptime() - 100.0 * half).abs() < 1e-9);
    }

    #[test]
    fn hits_to_fully_break_round_up() {
        let t = ArmourBreakTerms {
            flat: 100.0,
            heavy_stun_percent: 0.0,
            critical_base: 0.0,
            critical_increased: 0.0,
            from_damage: vec![("PhysicalDamageAsArmourBreak".into(), 1000.0, 10.0)],
            increased: 50.0,
            more: 1.0,
            rarity_multiplier: 1.0,
            enemy_armour: 1000.0,
            hit_rate: 2.0,
        };
        // (100 + 10% × 1000) × 1.5 = 300 per hit; 1000 / 300 → 4 hits, 2 s.
        assert_eq!(t.per_hit(), 300.0);
        assert_eq!(t.hits_to_fully_break(), 4.0);
        assert_eq!(t.time_to_fully_break(), 2.0);
    }

    #[test]
    fn flat_and_damage_based_armour_break_share_landed_hit_weights() {
        use crate::calc::{Actor, ActorBaseStats, HandOutput, HandSource, WeaponBase};
        use crate::{ModTag, Modifier};

        let mut env = Env::new(Actor::new(80, ActorBaseStats::default()));
        env.hand_sources = vec![
            HandSource::main_hand(WeaponBase::default()),
            HandSource::off_hand(WeaponBase::default()),
        ];
        env.player.output.main_hand = Some(HandOutput {
            hit_chance: 0.9,
            crit_chance: 0.25,
            crit_avg: vec![(DamageType::Physical, 400.0)],
            mitigated_avg: vec![(DamageType::Physical, 1000.0)],
            ..Default::default()
        });
        env.player.output.off_hand = Some(HandOutput {
            hit_chance: 0.5,
            mitigated_avg: vec![(DamageType::Physical, 100.0)],
            ..Default::default()
        });
        env.enemy.mod_db.add_mod(Modifier::flag("Condition:Rare"));
        // MaceImplicitLocalArmourBreakOnHit2 and AbyssMod1HMaceAmanamuSuffixBreakPercentArmourPhysicalDamage.
        env.player.mod_db.add_list([
            Modifier::number("ArmourBreakPerHit", ModType::Base, 224.0)
                .with_tag(ModTag::condition("MainHandAttack", false)),
            Modifier::number("PhysicalDamageAsArmourBreak", ModType::Base, 4.0),
        ]);

        let terms = armour_break_terms(&env, &[], &[], 1.4);
        assert!((terms.flat - 144.0).abs() < 1e-9);
        assert!((terms.from_damage[0].1 - 950.0 / 1.4).abs() < 1e-9);
        assert!((terms.per_hit() - 171.14285714285714).abs() < 1e-9);

        env.player
            .mod_db
            .add_mod(Modifier::number("CriticalArmourBreak", ModType::Inc, 25.0));
        let boosted = armour_break_terms(&env, &[], &[], 1.4);
        // Only main-hand crits break extra Armour. The flat part uses
        // critical chance, the other part uses the crit share of damage.
        let expected = 0.9 / 1.4 * (224.0 * 0.25 + 400.0 * 0.04) * 0.25;
        assert!((boosted.per_hit() - terms.per_hit() - expected).abs() < 1e-9);

        // A flat skill grant applies to both hands, whose crit chances
        // must still be weighted by successful hits.
        env.player.mod_db = ModDb::default();
        env.player.mod_db.add_list([
            Modifier::number("ArmourBreakPerHit", ModType::Base, 4918.0),
            Modifier::number("CriticalArmourBreak", ModType::Inc, 25.0),
        ]);
        let both = armour_break_terms(&env, &[], &[], 1.4);
        assert!((both.per_hit() - 4918.0 * (1.0 + 0.25 * 0.25 * 0.9 / 1.4)).abs() < 1e-9);
    }
}
