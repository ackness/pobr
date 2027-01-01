//! PoB2-inspired orthogonal `ModStore` with `TagMask([u128; 2])` filtering and composable `ModTag`
//! evaluation against an immutable `StatSnapshot`. Zero string lookups; zero per-stat branches.

use std::collections::{BTreeMap, BTreeSet};

use crate::SlotKind;
use crate::calc::{BuildSpec, weapon_context};
use crate::rules::{
    AggMode, ConditionKey, FlagId, ModKey, ModTag, ScenarioVar, StatRef, TagMask, TargetSel,
};

/// Immutable snapshot of character attributes, pools, defences, and scenario state.
/// Defence pass populates the settled stat fields so offence, exposure, and minion passes can
/// evaluate `PerStat` / `InvPerStat` / `PercentStat` / `StatThresh` cleanly in one pass.
#[derive(Debug, Clone, Default)]
pub(crate) struct StatSnapshot {
    pub constants: crate::pack_domains::GameConstants,
    pub max_rage: f64,
    pub level: f64,
    pub strength: f64,
    pub dexterity: f64,
    pub intelligence: f64,
    pub base_life: f64,
    pub base_mana: f64,
    pub base_evasion: f64,
    pub max_life: f64,
    pub base_life_regen: f64,
    pub main_hand_damage: [[f64; 5]; 2],
    pub max_mana: f64,
    pub max_es: f64,
    pub ward: f64,
    pub max_ward: f64,
    pub detonation_time: f64,
    pub armour: f64,
    pub evasion: f64,
    pub block_chance: f64,
    pub deflect_chance: Option<f64>,
    pub low_elemental_resists: f64,
    /// `[fire, cold, lightning, chaos]`
    pub uncapped_resists: [f64; 4],
    pub spirit: f64,
    pub lightning_resist: f64,
    pub helmet_armour: f64,
    pub helmet_evasion: f64,
    pub helmet_es: f64,
    pub boots_armour: f64,
    pub boots_evasion: f64,
    pub boots_es: f64,
    pub gloves_armour: f64,
    pub body_armour: f64,
    pub body_evasion: f64,
    pub body_es: f64,
    pub equipped: TagMask,
    wielded: [TagMask; 2],
    pub equipped_armour: f64,
    pub equipped_evasion: f64,
    pub lowest_item_evasion: f64,
    pub lowest_item_es: f64,
    pub shield_armour: f64,
    pub shield_evasion: f64,
    pub focus_es: f64,
    pub boots_gloves_helmet_req_str: f64,
    pub empty_charm_slots: f64,
    pub equipped_charms: f64,
    pub charm_effect: f64,
    pub indomitable_will: bool,
    pub surrounded_offset: f64,
    pub dual_wielding: bool,
    pub always_low_life: bool,
    pub flask_always_active: bool,
    pub full_mana_on_low_mana: bool,
    pub full_life_on_low_life: bool,
    pub conditions: BTreeSet<ConditionKey>,
    pub vars: BTreeMap<ScenarioVar, f64>,
    pub skill_use: BTreeMap<String, f64>,
    pub inhibited: bool,
    pub impact: super::projectiles::Impact,
    pub mark: super::buffs::marks::Mark,
    pub enemy_distance: Option<f64>,
    pub exposures: [f64; 5],
    pub rod: f64,
    pub drenched_freeze: f64,
    pub drenched_shock: f64,
    pub pinnacle: f64,
    pub tempest: f64,
    pub ambrosia: f64,
    pub global_exposure: bool,
    pub elemental_archon: bool,
    pub archon_effect: f64,
    pub puppet_master_effect: f64,
    pub defiler_effect: f64,
    pub intimidate_pct: f64,
    pub enemy_armour: f64,
    pub leech_resistance: Option<[u16; 2]>,
    pub debuff_duration: f64,
    pub broken_hits: (TagMask, f64),
    pub withered_pct: f64,
    pub jolt_pct: f64,
    pub withered_hits: TagMask,
    pub blind_penalty: f64,
    pub self_blind_effect: f64,
    pub stolen_sight: f64,
    pub gain_all_as: [f64; 5],
    pub flame_breath_gain_pct: f64,
    pub barrage_repeats: f64,
    pub ancestral_bonus: f64,
    pub vampiric_boosted: bool,
    pub started_shapeshifted: bool,
    pub is_sand_disk: bool,
    pub is_parry_skill: bool,
    pub is_wind_ground_skill: bool,
    pub frenzy_double: f64,
}

// A recent event proves a longer window. An explicit clock takes precedence.
pub(super) const RECENT: &[(ScenarioVar, ConditionKey)] = {
    use {ConditionKey as C, ScenarioVar as V};
    &[
        (V::SecondsSinceCrit, C::CritRecently),
        (V::SecondsSinceKill, C::KilledRecently),
        (V::SecondsSinceHitTaken, C::BeenHitRecently),
        (V::SecondsSinceCorpseConsumed, C::ConsumedCorpseRecently),
        (V::SecondsSinceMeleeHit, C::MeleeHitRecently),
        (V::SecondsSinceMeleeHit, C::MeleeHitEnemyRecently),
        (
            V::SecondsSincePowerChargeConsumed,
            C::ConsumedPowerChargeRecently,
        ),
        (
            V::SecondsSinceFrenzyChargeConsumed,
            C::ConsumedFrenzyChargeRecently,
        ),
        (
            V::SecondsSinceEnduranceChargeConsumed,
            C::ConsumedEnduranceChargeRecently,
        ),
        (V::SecondsSinceLifeFlaskUse, C::UsedLifeFlaskRecently),
        (V::SecondsSinceManaFlaskUse, C::UsedManaFlaskRecently),
    ]
};

fn apply_support_majority_conds(build: &BuildSpec, conditions: &mut BTreeSet<ConditionKey>) {
    use ConditionKey::{
        MajorityBlueSupports, MajorityGreenSupports, MajorityRedSupports, MostSupports,
    };
    let colours = [
        MajorityRedSupports,
        MajorityGreenSupports,
        MajorityBlueSupports,
    ];
    let counts =
        ScenarioVar::SUPPORTS.map(|v| build.scenario.vars.get(&v).copied().unwrap_or_default());
    let top = counts.into_iter().fold(0., f64::max);
    let sole = counts.iter().filter(|&&n| n == top).count() == 1;
    for (i, flag) in colours.into_iter().enumerate() {
        if (top > 0. && counts[i] == top) || conditions.contains(&flag) {
            conditions.insert(MostSupports(ScenarioVar::SUPPORTS[i]));
            if sole {
                conditions.insert(flag);
            }
        }
    }
}

fn is_non_belt_jewellery_source(id: &str) -> bool {
    if id.starts_with("ui_slot:amulet") {
        return true;
    }
    id.strip_prefix("wg_item:")
        .and_then(|rest| rest.split_once(':'))
        .is_some_and(|(_, tail)| tail.starts_with("Amulet") || tail.starts_with("Chakra"))
}

pub(super) fn is_belt_packet(pkt: &crate::SourcePacket, slot: SlotKind, pack_loaded: bool) -> bool {
    if slot != SlotKind::Jewellery
        || pkt.provenance.ring.is_some()
        || is_non_belt_jewellery_source(&pkt.instance_id.0)
    {
        return false;
    }
    // Reject empty `entity_id` when a GamePack is loaded so unknown-base amulets, WeGame Chakra
    // slots, and orphan Jewellery packets fail closed; keep custom web `"belt"` and packless tests.
    let entity = pkt.provenance.entity_id.as_str();
    entity == "belt"
        || entity.rsplit('/').nth(1) == Some("Belts")
        || (!pack_loaded && entity.is_empty())
}

#[inline]
pub(super) fn uses_frenzy_on_use(tags: &[ModTag]) -> bool {
    tags.iter().any(|t| {
        matches!(
            t,
            ModTag::PerVar {
                var: ScenarioVar::FrenzyChargesOnUse,
                ..
            } | ModTag::VarThresh {
                var: ScenarioVar::FrenzyChargesOnUse,
                ..
            }
        )
    })
}

pub(crate) fn cannot_ambush(build: &BuildSpec) -> bool {
    use TagMask as T;
    let indirect = T::SPELL | T::TOTEM | T::TRAP | T::TRIGGERED | T::PROXY | T::SECONDARY;
    !super::build_skill_ctx(build, None).matches(T::ATTACK, indirect)
        || crate::resolve::has_ci(&build.active_skill_types, "DoesNotBreakStealth")
}

impl StatSnapshot {
    pub(crate) fn from_build(build: &BuildSpec, pack: Option<&crate::GamePack>) -> Self {
        let mut conditions = build.scenario.conditions.clone();
        apply_support_majority_conds(build, &mut conditions);
        let started_shapeshifted = conditions.contains(&ConditionKey::Shapeshifted);
        if crate::resolve::has_ci(&build.active_skill_types, "Shapeshift") {
            conditions.insert(ConditionKey::Shapeshifted);
        }
        // Ambushing requires breaking Stealth on a directly used attack.
        if cannot_ambush(build) {
            conditions.remove(&ConditionKey::Ambushing);
        }
        if build.scenario.explicit_enemy_poisoned.unwrap_or_else(|| {
            build
                .scenario
                .vars
                .get(&ScenarioVar::PoisonStacksOnEnemy)
                .is_some_and(|&n| n >= 1.)
        }) {
            conditions.insert(ConditionKey::EnemyPoisoned);
        }
        if conditions.contains(&ConditionKey::MeleeHitEnemyRecently) {
            conditions.insert(ConditionKey::MeleeHitRecently);
        }
        use ConditionKey::{EnemyArmourBroken, EnemyArmourSundered};
        let remaining = build.scenario.remaining_armour();
        if !remaining.is_ok_and(|armour| armour <= 0.) {
            conditions.remove(&EnemyArmourBroken);
        } else if conditions.contains(&EnemyArmourSundered) {
            conditions.insert(EnemyArmourBroken);
        }
        let level = f64::from(build.level);
        let delta = build
            .base_pool_level
            .map_or(0., |base| level - f64::from(base));
        let (max_life, max_mana) = BuildSpec::grow_pools(build.base_life, build.base_mana, delta);
        let mut snap = Self {
            constants: pack.map_or_default(|p| p.constants),
            enemy_armour: remaining.unwrap_or_default(),
            leech_resistance: build
                .scenario
                .enemy_level
                .and_then(|level| pack?.monster_level(level))
                .map(|m| m.leech_resistance),
            level,
            max_life,
            max_mana,
            max_es: build.base_es,
            armour: build.base_armour,
            evasion: build.base_evasion,
            block_chance: build.base_block_chance,
            wielded: [SlotKind::WeaponMain, SlotKind::WeaponOff].map(|s| weapon_context(build, s)),
            boots_gloves_helmet_req_str: build.boots_gloves_helmet_req_str,
            dual_wielding: build.weapons.len() >= 2,
            started_shapeshifted,
            is_sand_disk: build.is_sand_disk,
            is_parry_skill: build.is_parry_skill
                || crate::resolve::has_ci(&build.active_skill_types, "AppliesParried"),
            is_wind_ground_skill: crate::resolve::has_ci(&build.active_skill_types, "Wind")
                && crate::resolve::has_ci(
                    &build.active_skill_types,
                    "InteractsWithElementalGround",
                ),
            conditions,
            vars: build.scenario.vars.clone(),
            enemy_distance: build.scenario.enemy_distance,
            puppet_master_effect: 1.,
            defiler_effect: 1.,
            ..Default::default()
        };
        for &(event, flag) in RECENT {
            let recent = snap.within(event, 4.);
            if recent || snap.vars.contains_key(&event) {
                snap.set_condition(flag, recent);
            }
        }
        snap
    }

    /// Resolve one observation against the final pool. Never turn a malformed value into full mana.
    pub(super) fn settle_mana(&mut self, gate: &mut crate::CoverageGate) {
        use crate::resolve::UnsupLog;
        use ScenarioVar::{CurrentMana, MissingManaPct};
        let points = self.vars.get(&CurrentMana).copied();
        let loss = self.vars.get(&MissingManaPct).copied();
        let max = self.max_mana.max(0.);
        let current = match (points, loss) {
            (None, None) => return,
            (Some(n), None) if n >= 0. && n.fract() == 0. && n <= 1.5 * max => {
                // Overflow supplies real mana for Pact, but never negative missing mana.
                let pct = if n < max { (max - n) * 100. / max } else { 0. };
                self.vars.insert(MissingManaPct, pct);
                n
            }
            (None, Some(pct)) if (0. ..=100.).contains(&pct) => {
                // Subtract before dividing so 80% missing from 1000 gives two complete hundreds.
                max * (100. - pct) / 100.
            }
            _ => {
                self.vars.remove(&CurrentMana);
                self.vars.remove(&MissingManaPct);
                gate.unsupported.log0(
                    "scenario",
                    if points.is_some() {
                        "current_mana"
                    } else {
                        "missing_mana_pct"
                    },
                    "invalid_event_input",
                );
                return;
            }
        };
        self.vars.insert(CurrentMana, current);
        self.skill_use.insert("current_mana".into(), current);
    }

    pub(crate) fn stat(&self, stat: StatRef) -> f64 {
        use StatRef as S;
        match stat {
            S::Level => self.level,
            S::Strength => self.strength,
            S::Dexterity => self.dexterity,
            S::Intelligence => self.intelligence,
            S::LowestAttribute => self.strength.min(self.dexterity).min(self.intelligence),
            S::BaseLife => self.base_life,
            S::BaseMana => self.base_mana,
            S::BaseEvasion => self.base_evasion,
            S::MaxLife => self.max_life,
            S::BaseLifeRegen => self.base_life_regen,
            S::MainHandDamage(dt) => {
                (self.main_hand_damage[0][dt.idx()] + self.main_hand_damage[1][dt.idx()]) * 0.5
            }
            S::MaxRage => self.max_rage,
            S::MaxMana => self.max_mana,
            S::CurrentMana => self.var(ScenarioVar::CurrentMana),
            S::MaxEs => self.max_es,
            S::CurrentEs => {
                self.max_es * (1. - self.var(ScenarioVar::MissingEnergyShieldPct) / 100.)
            }
            S::CurrentEsPct if self.max_es > 0. => {
                100. - self
                    .var(ScenarioVar::MissingEnergyShieldPct)
                    .clamp(0., 100.)
            }
            S::CurrentEsPct => 0.,
            S::Armour => self.armour,
            S::Evasion => self.evasion,
            S::BlockChance => self.block_chance,
            S::DeflectChance => self.deflect_chance.unwrap_or_default(),
            S::LowElementalResists => self.low_elemental_resists,
            S::UncappedResist(dt) => dt
                .idx()
                .checked_sub(1)
                .and_then(|i| self.uncapped_resists.get(i).copied())
                .unwrap_or(0.0),
            S::Spirit => self.spirit,
            S::HelmetArmour => self.helmet_armour,
            S::HelmetEvasion => self.helmet_evasion,
            S::HelmetEs => self.helmet_es,
            S::HelmetMinArmourEvasion => self.helmet_armour.min(self.helmet_evasion),
            S::BootsArmour => self.boots_armour,
            S::BootsEvasion => self.boots_evasion,
            S::BootsEs => self.boots_es,
            S::BootsMinArmourEvasion => self.boots_armour.min(self.boots_evasion),
            S::GlovesArmour => self.gloves_armour,
            S::BodyArmour => self.body_armour,
            S::BodyEvasion => self.body_evasion,
            S::BodyArmourAndEvasion => self.body_armour + self.body_evasion,
            S::BodyEs => self.body_es,
            S::EquippedArmour => self.equipped_armour,
            S::EquippedEvasion => self.equipped_evasion,
            S::LowestItemEvasion => self.lowest_item_evasion,
            S::LowestItemEs => self.lowest_item_es,
            S::ShieldArmour => self.shield_armour,
            S::ShieldEvasion => self.shield_evasion,
            S::ShieldArmourOrEvasion => self.shield_armour + self.shield_evasion,
            S::FocusEs => self.focus_es,
            S::BootsGlovesHelmetReqStr => self.boots_gloves_helmet_req_str,
            S::ThresholdEsPool => {
                if self.indomitable_will {
                    self.max_mana
                } else {
                    self.max_es
                }
            }
            S::ArchonEffect => self.archon_effect,
            S::ElementalArchonEffect => {
                if self.elemental_archon {
                    self.archon_effect
                } else {
                    0.
                }
            }
            S::StolenSightEffect => self.stolen_sight,
            S::PuppetMasterEffect => self.puppet_master_effect,
            S::DefilerEffect => self.defiler_effect,
            S::TargetsPierced => self.impact.path.map_or(0., |p| f64::from(p.pierced)),
            S::MaxWard => self.max_ward,
            S::CurrentWardPct if self.max_ward > 0. => {
                100. - self.var(ScenarioVar::MissingWardPct).clamp(0., 100.)
            }
            S::CurrentWardPct => 0.,
            S::MinionInPresence => {
                let present = self.vars.get(&ScenarioVar::MinionsInPresence).map_or_else(
                    || {
                        self.has_cond(ConditionKey::CompanionInPresence)
                            || self.var(ScenarioVar::PersistentMinionTypesInPresence) >= 1.
                    },
                    |&v| v.floor() >= 1.,
                );
                f64::from(present)
            }
            S::DetonationTime => self.detonation_time,
            S::EmptyCharmSlots => self.empty_charm_slots,
            S::EquippedCharms => self.equipped_charms,
            S::CharmEffect => self.charm_effect,
        }
    }

    pub(crate) fn var(&self, var: ScenarioVar) -> f64 {
        let value = self.vars.get(&var).copied().unwrap_or_default();
        match var {
            ScenarioVar::EnemyElementalAilments if !self.vars.contains_key(&var) => {
                use ConditionKey::*;
                [
                    EnemyIgnited,
                    EnemyChilled,
                    EnemyFrozen,
                    EnemyShocked,
                    EnemyElectrocuted,
                ]
                .into_iter()
                .filter(|&c| self.has_cond(c))
                .count() as f64
            }
            ScenarioVar::TrinityResonance => value.clamp(0., 300.),
            ScenarioVar::WitheredStacks => value.floor().clamp(0., super::WITHER_LIMIT),
            ScenarioVar::CriticalWeaknessStacks => {
                value.floor().clamp(0., super::CRITICAL_WEAKNESS_LIMIT)
            }
            ScenarioVar::CorpsesConsumedOnUse => value.floor().clamp(0., 10.),
            ScenarioVar::SacrificialFlames
            | ScenarioVar::ElementalSkillsUsedLastEightSeconds
            | ScenarioVar::WhirlwindStages => value.floor().clamp(0., 3.),
            ScenarioVar::EarthenPillars
            | ScenarioVar::MinionsInPresence
            | ScenarioVar::CrossbowAmmoTypesFiredLastTenSeconds
            | ScenarioVar::CrossbowBoltsReloadedLastFourSeconds
            | ScenarioVar::CrossbowBoltsReloadedLastEightSeconds => value.floor().max(0.),
            ScenarioVar::NearbyBuriedBlades => value.floor().clamp(0., 5.),
            ScenarioVar::PlayerLevel => self.level,
            ScenarioVar::PlayerInt => self.intelligence,
            ScenarioVar::PlayerMaxLife => self.max_life,
            ScenarioVar::PlayerMaxMana => self.max_mana,
            ScenarioVar::MissingLifePct
            | ScenarioVar::MissingWardPct
            | ScenarioVar::MissingManaPct
            | ScenarioVar::MissingEnergyShieldPct => value.clamp(0., 100.),
            _ => value,
        }
    }

    pub(crate) fn count(&self, var: ScenarioVar) -> Option<f64> {
        self.vars
            .get(&var)
            .copied()
            .filter(|v| *v >= 0. && v.fract() == 0.)
    }

    pub(crate) fn base_cull_threshold(&self) -> f64 {
        if self.has_cond(ConditionKey::EnemyRare) {
            self.constants.culling_strike_rare_threshold
        } else if self.has_cond(ConditionKey::EnemyRareOrUnique) {
            self.constants.culling_strike_unique_threshold
        } else if self.has_cond(ConditionKey::EnemyMagic) {
            self.constants.culling_strike_magic_threshold
        } else {
            self.constants.culling_strike_normal_threshold
        }
    }

    pub(super) fn nearby_count_error(&self, tag: &ModTag) -> Option<&'static str> {
        use ConditionKey as C;
        let ModTag::Cond(cond @ (C::WhileSurrounded | C::NoNearbyEnemies), _) = tag else {
            return None;
        };
        // Surrounded rules out an empty area. Only an observed zero proves it is empty.
        let key = ScenarioVar::NearbyEnemies;
        if self.conditions.contains(&C::WhileSurrounded) || self.count(key).is_some() {
            return None;
        }
        if self.vars.contains_key(&key) {
            return Some("invalid_event_input");
        }
        (*cond == C::NoNearbyEnemies).then_some("missing_scenario_input:nearby_enemies")
    }

    pub(super) fn ward_recovery(&self, amount: f64) -> f64 {
        if self.has_cond(ConditionKey::OnLeyline) {
            0.
        } else {
            amount
        }
    }

    pub(super) fn after_hit(&self, seconds: f64) -> bool {
        let clock = ScenarioVar::SecondsSinceHitOnTarget;
        self.within(clock, seconds)
            || !self.vars.contains_key(&clock) && self.has_cond(ConditionKey::EffectiveMode)
    }

    pub(crate) fn within(&self, clock: ScenarioVar, seconds: f64) -> bool {
        use ScenarioVar as V;
        let active = |event| {
            self.vars
                .get(&event)
                .is_some_and(|t| (0.0..seconds).contains(t))
        };
        // A specific event proves its parent, never the reverse.
        active(clock)
            || match clock {
                V::SecondsSinceKill => [
                    V::SecondsSinceBoostedKill,
                    V::SecondsSinceCombustionKill,
                    V::SecondsSinceSupportedCull,
                ]
                .into_iter()
                .any(active),
                V::SecondsSinceHitTaken => {
                    active(V::SecondsSinceEnemyHitYou) || active(V::SecondsSinceEnemyHitOnLowLife)
                }
                V::SecondsSinceCrit => active(V::SecondsSinceSupportedCrit),
                V::SecondsSinceInflictedDamagingAilment => active(V::SecondsSinceSupportedIgnite),
                _ => false,
            }
    }

    pub(super) fn within_or_recent(&self, event: ScenarioVar, seconds: f64) -> bool {
        self.within(event, seconds)
            || (seconds >= 4.0
                && !self.vars.contains_key(&event)
                && RECENT
                    .iter()
                    .any(|&(clock, c)| clock == event && self.has_cond(c)))
    }

    pub(super) fn enemy_rating(&self, rating: Option<f64>) -> Option<f64> {
        rating.map(|v| v * (1. - self.blind_penalty))
    }

    pub(super) fn check_requirements(&mut self, mods: &ModStore) -> Option<f64> {
        use {ConditionKey as C, ScenarioVar as V, TagMask as T};
        if !mods.contains(ModKey::UseThreshold) {
            return None;
        }
        let p = mods.view(TargetSel::Player, self);
        let distance = p.base(ModKey::UseThreshold, T::MOVE);
        let cost = p.base(ModKey::UseThreshold, T::RAGE);
        let retain = (p.base(ModKey::RageRetention, T::NONE) / 100.).clamp(0., 1.);
        let rage = self.var(V::Rage);
        if distance > 0.
            && let Some(&moved) = self.vars.get(&V::MetresMovedDuringSkill)
        {
            self.set_condition(C::HaveMomentum, moved >= distance);
        }
        if cost <= 0. {
            return None;
        }
        if rage < cost {
            return Some(rage);
        }
        self.conditions.insert(C::EnragedSkill);
        Some(rage - cost * (1. - retain))
    }

    pub(super) fn set_condition(&mut self, cond: ConditionKey, active: bool) {
        if active {
            self.conditions.insert(cond);
        } else {
            self.conditions.remove(&cond);
        }
    }

    fn not_recent(&self, neg: ConditionKey, pos: ConditionKey, clock: Option<ScenarioVar>) -> bool {
        // A missing event clock does not prove an event-free interval.
        let elapsed = clock
            .and_then(|v| self.vars.get(&v))
            .is_some_and(|t| t.is_finite() && *t >= 4.);
        (self.conditions.contains(&neg) || elapsed) && !self.has_cond(pos)
    }

    pub(crate) fn has_cond(&self, cond: ConditionKey) -> bool {
        use {ConditionKey as C, ScenarioVar as V};
        let has = |c| self.conditions.contains(&c);
        match cond {
            C::InfusionCollected(element) => {
                let clock = match element {
                    crate::DamageType::Fire => V::SecondsSinceFireInfusion,
                    crate::DamageType::Cold => V::SecondsSinceColdInfusion,
                    crate::DamageType::Lightning => V::SecondsSinceLightningInfusion,
                    _ => return false,
                };
                self.within(clock, 8.) || !self.vars.contains_key(&clock) && has(cond)
            }
            C::Within(event, seconds) => self.within_or_recent(event, f64::from(seconds)),
            C::UsedFlaskWithin(t) => [V::SecondsSinceLifeFlaskUse, V::SecondsSinceManaFlaskUse]
                .iter()
                .any(|&v| self.has_cond(C::Within(v, t))),
            C::HasAllyInPresence => has(cond) || has(C::CompanionInPresence),
            C::BeenHitRecently => {
                has(cond)
                    || has(C::LostGhostShroudRecently)
                    || has(C::TakenSavageHitRecently)
                    || has(C::DeflectedHitRecently)
                    || has(C::HitByFireRecently)
                    || has(C::HitByColdRecently)
                    || has(C::HitByLightningRecently)
                    || self.within(V::SecondsSinceHitTaken, 4.)
                    || self.var(V::EnemyHitsTakenRecently) >= 1.
                    || self.var(V::EsLostToHitsRecently) > 0.
            }
            C::NotHitRecently => {
                self.not_recent(cond, C::BeenHitRecently, Some(V::SecondsSinceHitTaken))
            }
            C::CritRecently => has(cond) || self.within(V::SecondsSinceCrit, 4.),
            C::NotCritRecently => self.not_recent(cond, C::CritRecently, Some(V::SecondsSinceCrit)),
            C::NotCastSpellRecently => self.not_recent(cond, C::CastSpellRecently, None),
            C::NotDodgeRolledRecently => self.not_recent(cond, C::DodgeRolledRecently, None),
            C::HitEnemyRecently => {
                has(cond)
                    || has(C::CritRecently)
                    || has(C::MeleeHitRecently)
                    || self.var(V::HitsDealtRecently) >= 1.
            }
            C::StunnedEnemyRecently => {
                has(cond)
                    || has(C::HeavyStunnedEnemyRecently)
                    || has(C::StunnedWithTwoHandedMeleeRecently)
            }
            C::EmpoweredAttack => has(cond) || self.has_cond(C::Boosted),
            C::Boosted => has(cond) || has(C::AncestrallyBoosted) || self.vampiric_boosted,
            C::BladePillarInPresence => has(cond) || self.var(V::NearbyBuriedBlades) >= 1.,
            C::EnemyCursed => {
                has(cond) || has(C::EnemyCursedByYou) || self.var(V::CursesOnEnemy) >= 1.
            }
            C::CurseHalfExpired => has(cond) && self.has_cond(C::EnemyCursed),
            C::EnemyBleeding => {
                has(cond) || has(C::BleedAggravated) || self.var(V::EnemyBleedAge) > 0.
            }
            C::EnemyAffectedByAilment => {
                self.var(V::EnemyElementalAilments) > 0.
                    || self.has_cond(C::EnemyBleeding)
                    || has(C::EnemyPoisoned)
            }
            C::WhilePoisoned => has(cond) || self.var(V::PoisonStacksOnSelf) >= 1.,
            C::EnemyStunned => has(cond) || has(C::EnemyHeavyStunned),
            C::EnemyIgnited => has(cond) || has(C::EnemyIgnitedByYou),
            C::EnemyPinned => has(cond) || has(C::EnemyPinnedByYou),
            C::EnemyElectrocuted => has(cond) || has(C::EnemyElectrocutedByYou),
            C::EnemyImmobilised => {
                has(cond)
                    || has(C::EnemyHeavyStunned)
                    || has(C::EnemyFrozen)
                    || self.has_cond(C::EnemyPinned)
                    || self.has_cond(C::EnemyElectrocuted)
            }
            C::EnemyRareOrUnique => has(cond) || has(C::EnemyRare) || has(C::EnemyUnique),
            C::WhileMoving => has(cond) || has(C::Sprinting) || has(C::DodgeRolling),
            C::SprintedRecently => {
                has(cond) || has(C::Sprinting) || self.within(V::SecondsSinceLongSprint, 4.)
            }
            C::EnemyOnIgnitedGround => {
                has(cond) || self.within(V::SecondsSinceIgnitedGroundDropped, 8.)
            }
            C::EnemyBurning => {
                self.has_cond(C::EnemyIgnited) || self.has_cond(C::EnemyOnIgnitedGround)
            }
            C::EnemyUndeadOrDemon => has(C::EnemyUndead) || has(C::EnemyDemon),
            C::StunnedRecently => has(cond) || has(C::HeavyStunnedRecently),
            C::WhileLeeching => {
                has(cond)
                    || has(C::WhileLifeLeeching)
                    || has(C::WhileManaLeeching)
                    || has(C::WhileEsLeeching)
            }
            C::DualWielding => self.dual_wielding,
            C::OnFullEs => {
                has(cond) && !self.has_cond(C::OnLowEs) && self.stat(StatRef::CurrentEsPct) == 100.
            }
            C::OnLowEs => {
                self.max_es > 0.
                    && self
                        .vars
                        .get(&V::MissingEnergyShieldPct)
                        .map_or_else(|| has(cond), |&v| v >= 65.)
            }
            C::OnFullLife => {
                has(C::OnFullLife) || self.full_life_on_low_life && self.has_cond(C::OnLowLife)
            }
            C::OnLowMana => {
                self.max_mana > 0.
                    && self
                        .vars
                        .get(&V::MissingManaPct)
                        .map_or_else(|| has(cond), |&v| v >= 65.)
            }
            C::HighMana => {
                self.max_mana > 0.
                    && (self.vars.get(&V::MissingManaPct).map_or_else(
                        || !has(C::OnLowMana) && (has(cond) || has(C::Above90PctMana)),
                        |&v| v <= 35.,
                    ) || self.full_mana_on_low_mana && self.has_cond(C::OnLowMana))
            }
            C::Above90PctMana => {
                self.max_mana > 0.
                    && (self
                        .vars
                        .get(&V::MissingManaPct)
                        .map_or_else(|| has(cond), |&v| v < 10.)
                        || self.full_mana_on_low_mana && self.has_cond(C::OnLowMana))
            }
            C::OnLowLife => self.always_low_life || has(C::OnLowLife),
            C::DuringFlask => self.flask_always_active || has(C::DuringFlask),
            C::EnemyCloseRange => {
                has(C::EnemyCloseRange) || self.enemy_distance.is_some_and(|d| d <= 20.0)
            }
            C::HelmetArmourGtEvasion => {
                self.helmet_armour > self.helmet_evasion && self.helmet_armour > 0.0
            }
            C::HelmetEvasionGtArmour => {
                self.helmet_evasion > self.helmet_armour && self.helmet_evasion > 0.0
            }
            C::NoNearbyEnemies => {
                !has(C::WhileSurrounded) && self.count(V::NearbyEnemies) == Some(0.)
            }
            C::WhileSurrounded => {
                has(C::WhileSurrounded)
                    || self
                        .count(V::NearbyEnemies)
                        .is_some_and(|n| n >= (5.0 + self.surrounded_offset).max(1.0))
            }
            C::HasCharge => V::CHARGES.into_iter().any(|v| self.var(v) >= 1.),
            // A shock on this target proves a recent shock. Other targets can also qualify.
            C::ShockedEnemyRecently => has(cond) || self.within(V::SecondsSinceShockingTarget, 4.),
            C::HasRage => self
                .vars
                .get(&ScenarioVar::Rage)
                .map_or_else(|| has(C::HasRage), |&r| r > 0.0),
            other => has(other),
        }
    }

    /// True when `OnLowEs` is asserted via boolean toggle without an explicit missing-ES
    /// percentage, leaving continuous current-ES pools and scalings underdetermined.
    pub(crate) fn has_ambiguous_low_es(&self) -> bool {
        self.max_es > 0.
            && !self.vars.contains_key(&ScenarioVar::MissingEnergyShieldPct)
            && self.has_cond(ConditionKey::OnLowEs)
    }
}

fn cond_reads_missing_es_pct(cond: ConditionKey) -> bool {
    matches!(
        cond,
        ConditionKey::MostSupports(ScenarioVar::MissingEnergyShieldPct)
            | ConditionKey::Within(ScenarioVar::MissingEnergyShieldPct, _)
    )
}

pub(crate) fn tag_reads_current_es(tag: &ModTag) -> bool {
    use ScenarioVar::MissingEnergyShieldPct;
    use StatRef::{CurrentEs, CurrentEsPct};
    matches!(
        tag,
        ModTag::StatThresh {
            stat: CurrentEs | CurrentEsPct,
            ..
        } | ModTag::PerStat {
            stat: CurrentEs | CurrentEsPct,
            ..
        } | ModTag::InvPerStat {
            stat: CurrentEs | CurrentEsPct,
        } | ModTag::PercentStat {
            stat: CurrentEs | CurrentEsPct,
            ..
        } | ModTag::BuffGrant(CurrentEs | CurrentEsPct)
            | ModTag::VarThresh {
                var: MissingEnergyShieldPct,
                ..
            }
            | ModTag::PerVar {
                var: MissingEnergyShieldPct,
                ..
            }
            | ModTag::During(MissingEnergyShieldPct)
    ) || matches!(
        tag,
        ModTag::Cond(c, _) | ModTag::ScaleWhen(c, _) if cond_reads_missing_es_pct(*c)
    )
}

fn tags_active_without_current_es(
    val: f64,
    tags: &[ModTag],
    snap: &StatSnapshot,
    links: [u32; 3],
) -> bool {
    if !tags.iter().any(tag_reads_current_es) {
        return false;
    }
    tags.iter()
        .filter(|t| !tag_reads_current_es(t))
        .all(|t| eval_with_links(val, std::slice::from_ref(t), snap, links, None).is_some())
}

/// Evaluates a composable tag chain against a modifier value and immutable snapshot.
/// Returns `None` if any gating predicate fails.
pub(crate) fn eval_tags(val: f64, tags: &[ModTag], snap: &StatSnapshot) -> Option<f64> {
    eval_with_links(val, tags, snap, [0; 3], None)
}

#[inline]
fn scale_per(v: f64, base: f64, div: f64, cap: Option<f64>) -> Option<f64> {
    if div <= 0.0 {
        return None;
    }
    let s = v * (base / div).floor().max(0.0);
    Some(cap.map_or(s, |c| s.min(c)))
}

#[inline]
fn distance_ramp_mult(d: f64, near: f64, far: f64, near_mult: f64, far_mult: f64) -> f64 {
    let t = if far > near {
        ((d - near) / (far - near)).clamp(0.0, 1.0)
    } else {
        f64::from(u8::from(d >= far))
    };
    near_mult + (far_mult - near_mult) * t
}

#[inline]
fn eval_with_links(
    mut val: f64,
    tags: &[ModTag],
    snap: &StatSnapshot,
    links: [u32; 3],
    bound: Option<usize>,
) -> Option<f64> {
    for tag in tags {
        if snap.has_ambiguous_low_es() && tag_reads_current_es(tag) {
            return None;
        }
        match *tag {
            // All qualifiers must match the same item, even when either hand is eligible.
            ModTag::Equipped(slot)
                if !snap.equipped.matches(slot, TagMask::NONE)
                    && !snap.wielded.iter().any(|w| w.matches(slot, TagMask::NONE)) =>
            {
                return None;
            }
            ModTag::Cond(c, neg) if snap.has_cond(c) == neg => return None,
            ModTag::VarThresh { var, op, val: t } if !op.test(snap.var(var), t) => return None,
            ModTag::StatThresh { stat, op, val: t } if !op.test(snap.stat(stat), t) => return None,
            ModTag::PerConnectedSupport(i) => val *= f64::from(*links.get(i)?),
            ModTag::PerVar { var, div, cap } => val = scale_per(val, snap.var(var), div, cap)?,
            ModTag::PerStat { stat, div, cap } => val = scale_per(val, snap.stat(stat), div, cap)?,
            ModTag::InvPerStat { .. } if val <= 0.0 => return None,
            ModTag::InvPerStat { stat } => val = (snap.stat(stat) / val).floor().max(0.0),
            ModTag::PercentStat { stat, cap } => {
                let base = match (stat, bound) {
                    (StatRef::MainHandDamage(dt), Some(i)) => snap.main_hand_damage[i][dt.idx()],
                    _ => snap.stat(stat),
                };
                let raw = base * (val / 100.0);
                val = cap.map_or(raw, |c| raw.min(c));
            }
            ModTag::During(since) if !snap.within_or_recent(since, val) => return None,
            ModTag::BuffGrant(stat) => val = super::trunc_scaled(val * snap.stat(stat)),
            ModTag::Scale(f) => val *= f,
            ModTag::ScaleWhen(c, factor) if snap.has_cond(c) => val *= factor,
            ModTag::DistanceRamp {
                near,
                far,
                near_mult,
                far_mult,
            } => val *= distance_ramp_mult(snap.enemy_distance?, near, far, near_mult, far_mult),
            ModTag::Equipped(_)
            | ModTag::Cond(..)
            | ModTag::During(_)
            | ModTag::ScaleWhen(..)
            | ModTag::VarThresh { .. }
            | ModTag::StatThresh { .. } => {}
        }
    }
    Some(val)
}

#[derive(Debug, Clone)]
pub(crate) struct ModEntry {
    pub skill_only: bool,
    pub mode: AggMode,
    pub val: f64,
    pub req: TagMask,
    pub exc: TagMask,
    pub tags: Vec<ModTag>,
}

#[derive(Debug, Clone)]
struct Conversion {
    actor: TargetSel,
    from: Option<crate::DamageType>,
    to: crate::DamageType,
    gain: bool,
    skill_phase: bool,
    modifier: ModEntry,
}

/// Private modifier store indexed strictly by `(TargetSel, ModKey)`.
#[derive(Debug, Default, Clone)]
pub(crate) struct ModStore {
    pub(super) connected: [u32; 3],
    pub(super) ranges: Vec<super::AddedRangeEntry>,
    entries: BTreeMap<(TargetSel, ModKey), Vec<ModEntry>>,
    conversions: Vec<Conversion>,
}

impl ModStore {
    pub(super) fn add_range(
        &mut self,
        actor: TargetSel,
        op: &crate::EffectOp,
        min: f64,
        max: f64,
        skill_only: bool,
    ) {
        let crate::EffectOp::AddDamageRange {
            req,
            exc,
            element,
            tags,
            ..
        } = op
        else {
            unreachable!()
        };
        self.ranges.push(super::AddedRangeEntry {
            actor,
            skill_only,
            req: *req,
            exc: *exc,
            element: *element,
            min,
            max,
            tags: tags.clone(),
        });
    }

    pub(crate) fn add(&mut self, target: TargetSel, key: ModKey, entry: ModEntry) {
        self.entries.entry((target, key)).or_default().push(entry);
    }

    pub(crate) fn collect_relevant(
        &self,
        conds: &mut BTreeSet<ConditionKey>,
        vars: &mut BTreeSet<ScenarioVar>,
    ) {
        let all_tags = self
            .entries
            .values()
            .flatten()
            .flat_map(|e| &e.tags)
            .chain(self.conversions.iter().flat_map(|c| &c.modifier.tags))
            .chain(self.ranges.iter().flat_map(|r| &r.tags));
        for tag in all_tags {
            super::relevant::record_tag(tag, conds, vars);
        }
    }

    pub(super) fn add_conversion(
        &mut self,
        actor: TargetSel,
        op: &crate::EffectOp,
        val: f64,
        local: bool,
    ) {
        let crate::EffectOp::ConvertOrGain {
            target,
            req,
            exc,
            from,
            to,
            tags,
            is_gain,
            expr,
            ..
        } = op
        else {
            unreachable!()
        };
        // Periodic gains from Charged Shots belong to the support, even on a qualifying shot.
        let skill_only = *target == TargetSel::SupportedSkill;
        let skill_phase = skill_only && matches!(expr, crate::ValueExpr::Slot(_));
        self.conversions.push(Conversion {
            actor,
            from: *from,
            to: *to,
            gain: *is_gain,
            skill_phase,
            modifier: ModEntry {
                skill_only: local || skill_only,
                mode: AggMode::Base,
                val,
                req: *req,
                exc: *exc,
                tags: tags.clone(),
            },
        });
    }

    pub(crate) fn contains(&self, key: ModKey) -> bool {
        self.contains_for(TargetSel::Player, key)
    }

    pub(crate) fn contains_for(&self, target: TargetSel, key: ModKey) -> bool {
        self.entries.contains_key(&(target, key))
    }

    pub(crate) fn has_active_current_es_tag(&self, snap: &StatSnapshot) -> bool {
        self.entries
            .values()
            .flatten()
            .any(|e| tags_active_without_current_es(e.val, &e.tags, snap, self.connected))
            || self.conversions.iter().any(|c| {
                tags_active_without_current_es(
                    c.modifier.val,
                    &c.modifier.tags,
                    snap,
                    self.connected,
                )
            })
            || self
                .ranges
                .iter()
                .any(|r| tags_active_without_current_es(1., &r.tags, snap, self.connected))
    }

    pub(crate) fn view<'a>(&'a self, target: TargetSel, snap: &'a StatSnapshot) -> ModView<'a> {
        ModView {
            store: self,
            target,
            snap,
            local: None,
            local_attack_chain_chance: 0.,
        }
    }
}

pub(super) static NO_LINKS: std::sync::LazyLock<ModStore> =
    std::sync::LazyLock::new(ModStore::default);

/// Ergonomic read-only projection of `ModStore` bound to a fixed `(TargetSel, &StatSnapshot)`.
#[derive(Clone, Copy)]
pub(crate) struct ModView<'a> {
    store: &'a ModStore,
    pub(super) target: TargetSel,
    pub(crate) snap: &'a StatSnapshot,
    local: Option<&'a ModStore>,
    local_attack_chain_chance: f64,
}

impl<'a> ModView<'a> {
    /// Replace the main skill's entries with this skill's own links. Global entries
    /// and links share one aggregation pass, including grouped multipliers.
    pub(super) fn for_skill(self, local: &'a ModStore) -> Self {
        Self {
            local: Some(local),
            ..self
        }
    }

    /// Overlay the active weapon hand's local attack chain chance during projectile impact settlement.
    pub(super) fn with_local_chain_chance(mut self, pct: f64) -> Self {
        self.local_attack_chain_chance = pct;
        self
    }

    /// Change the recipient while retaining the same skill's linked modifiers.
    pub(crate) fn for_target(self, target: TargetSel) -> Self {
        Self { target, ..self }
    }

    pub(crate) fn entry_value(self, e: &ModEntry) -> Option<f64> {
        self.tagged_value(e.val, &e.tags, e.skill_only, None)
    }

    fn tagged_value(
        self,
        value: f64,
        tags: &[ModTag],
        skill_only: bool,
        bound: Option<usize>,
    ) -> Option<f64> {
        let mut v = eval_with_links(
            value,
            tags,
            self.snap,
            self.local.unwrap_or(self.store).connected,
            bound,
        )?;
        if skill_only && self.snap.frenzy_double > 0. && uses_frenzy_on_use(tags) {
            v *= 1. + self.snap.frenzy_double;
        }
        Some(v)
    }

    pub(crate) fn receives_presence(self) -> bool {
        self.target == TargetSel::Minion && self.snap.has_cond(ConditionKey::HasAllyInPresence)
    }

    pub(super) fn added_ranges(
        self,
        ctx: TagMask,
    ) -> impl Iterator<Item = (crate::DamageType, f64, f64)> {
        self.store
            .ranges
            .iter()
            .filter(move |r| self.local.is_none() || !r.skill_only)
            .chain(self.local.into_iter().flat_map(|m| &m.ranges))
            .filter(move |r| {
                r.actor == self.target
                    || r.actor == TargetSel::AlliesInPresence && self.receives_presence()
            })
            .filter(move |r| ctx.matches(r.req, r.exc))
            .filter_map(move |r| {
                Some((
                    r.element,
                    self.tagged_value(r.min, &r.tags, r.skill_only, Some(0))?,
                    self.tagged_value(r.max, &r.tags, r.skill_only, Some(1))?,
                ))
            })
    }

    /// Keep both bounds until the recipient has converted and scaled the hit.
    pub(crate) fn granted_damage(self, ctx: TagMask) -> [[f64; 5]; 2] {
        let mut added = [[0.; 5]; 2];
        for (dt, lo, hi) in self.added_ranges(ctx) {
            added[0][dt.idx()] += lo;
            added[1][dt.idx()] += hi;
        }
        for dt in crate::DamageType::ALL {
            for e in self.entries(ModKey::Damage, ctx | TagMask::damage_ctx(dt)) {
                if !matches!(e.mode, AggMode::Base | AggMode::Cap) {
                    continue;
                }
                for (i, row) in added.iter_mut().enumerate() {
                    if let Some(value) = self.tagged_value(e.val, &e.tags, e.skill_only, Some(i)) {
                        row[dt.idx()] += value;
                    }
                }
            }
        }
        added
    }

    pub(crate) fn entries(self, k: ModKey, c: TagMask) -> impl Iterator<Item = &'a ModEntry> {
        let key = (self.target, k);
        let grants = self
            .receives_presence()
            .then_some((TargetSel::AlliesInPresence, k));
        self.store
            .entries
            .get(&key)
            .into_iter()
            .chain(grants.and_then(|id| self.store.entries.get(&id)))
            .flatten()
            .filter(move |e| self.local.is_none() || !e.skill_only)
            .chain(
                self.local
                    .and_then(|m| m.entries.get(&key))
                    .into_iter()
                    .flatten(),
            )
            .filter(move |e| c.matches(e.req, e.exc))
    }

    // Overlapping grants share one buff. Its magnitude belongs to the granting player.
    pub(super) fn unholy_might_gain(self) -> f64 {
        if !self.flag(FlagId::GrantUnholyMight, TagMask::NONE) {
            return 0.;
        }
        let owner = self.store.view(TargetSel::Player, self.snap);
        30. * owner.mult(ModKey::BuffEffect, TagMask::UNHOLY_MIGHT)
    }

    pub(crate) fn conversions(
        self,
        ctx: TagMask,
        hit: bool,
    ) -> Option<super::hit::ConversionTable> {
        let mut table = None;
        for c in self
            .store
            .conversions
            .iter()
            .filter(|c| self.local.is_none() || !c.modifier.skill_only)
            .chain(self.local.into_iter().flat_map(|m| &m.conversions))
        {
            let m = &c.modifier;
            let shared = c.actor == TargetSel::AlliesInPresence && self.receives_presence();
            if c.actor != self.target && !shared || !ctx.matches(m.req, m.exc) {
                continue;
            }
            let Some(pct) = self.entry_value(m).filter(|v| *v > 0.) else {
                continue;
            };
            let table = table.get_or_insert_with(super::hit::ConversionTable::default);
            let dst = c.to.idx();
            match (c.gain, c.from) {
                (true, from) if c.skill_phase => table.skill_gains.push((from, c.to, pct)),
                (true, Some(src)) => table.gains[src.idx()][dst] += pct,
                (true, None) => table.gain_all_as[dst] += pct,
                (false, Some(src)) if c.skill_phase => table.skill[src.idx()][dst] += pct,
                (false, Some(src)) => table.global[src.idx()][dst] += pct,
                (false, None) => unreachable!(),
            }
        }
        if hit && self.flag(FlagId::AvatarOfFire, ctx) {
            // The keystone converts every non-Fire source in the global phase, including Chaos.
            let fire = crate::DamageType::Fire.idx();
            let global = &mut table.get_or_insert_default().global;
            for (src, row) in global.iter_mut().enumerate() {
                if src != fire {
                    row[fire] += 75.;
                }
            }
        }
        let chaos = self.unholy_might_gain();
        if chaos > 0. {
            table.get_or_insert_default().gain_all_as[crate::DamageType::Chaos.idx()] += chaos;
        }
        let storm = if self.target == TargetSel::Player && self.local.is_none() {
            self.snap.tempest + self.snap.ambrosia
        } else {
            0.
        };
        let lightning = storm + if hit { self.snap.rod } else { 0. };
        if lightning > 0. {
            table.get_or_insert_default().gain_all_as[crate::DamageType::Lightning.idx()] +=
                lightning;
        }
        self.add_ground_gain(ctx, &mut table);
        if let Some(t) = &mut table {
            t.gain_as_cold_instead = self.flag(FlagId::GainAllAsColdInstead, ctx);
        }
        table
    }

    #[inline]
    fn add_ground_gain(self, ctx: TagMask, table: &mut Option<super::hit::ConversionTable>) {
        if self.target != TargetSel::Player || self.local.is_some() {
            return;
        }
        let ground_gain = self.base(ModKey::ElementalGroundGainPct, ctx);
        if ground_gain <= 0. {
            return;
        }
        for (dt, cond) in [
            (crate::DamageType::Fire, ConditionKey::EnemyOnIgnitedGround),
            (crate::DamageType::Cold, ConditionKey::EnemyOnChilledGround),
            (
                crate::DamageType::Lightning,
                ConditionKey::EnemyOnShockedGround,
            ),
        ] {
            let weight = if self.snap.has_cond(cond) {
                1.
            } else if self.snap.is_wind_ground_skill {
                (self.base(ModKey::WindGroundBoostChance, TagMask::element_req(dt)) / 100.)
                    .clamp(0., 1.)
            } else {
                0.
            };
            if weight > 0. {
                table
                    .get_or_insert_default()
                    .skill_gains
                    .push((None, dt, ground_gain * weight));
            }
        }
    }

    #[inline]
    fn agg_store_entries(self, k: ModKey, c: TagMask) -> (f64, f64, f64, Option<f64>, f64) {
        let (mut base, mut inc, mut more, mut ov) = (0.0, 0.0, 1.0, None);
        let mut total = 0.;
        let mut grouped: BTreeMap<u16, f64> = BTreeMap::new();
        for e in self.entries(k, c) {
            let Some(v) = self.entry_value(e) else {
                continue;
            };
            match e.mode {
                AggMode::Base | AggMode::Cap => base += v,
                AggMode::Total => total += v,
                AggMode::Inc => inc += v,
                AggMode::More => more *= 1.0 + v / 100.0,
                AggMode::GroupedMore(g) => *grouped.entry(g).or_insert(0.0) += v,
                AggMode::Override => ov = Some(v),
                AggMode::Flag => {}
            }
        }
        for &g in grouped.values() {
            more *= 1.0 + g / 100.0;
        }
        (base, inc, more, ov, total)
    }

    #[inline]
    fn apply_main_skill_synthetic(
        self,
        k: ModKey,
        c: TagMask,
        base: &mut f64,
        inc: &mut f64,
        more: &mut f64,
    ) {
        if self.snap.ancestral_bonus > 0. {
            match k {
                ModKey::AreaOfEffect => *inc += 25. * self.snap.ancestral_bonus,
                ModKey::Damage => *more *= 1. + 0.30 * self.snap.ancestral_bonus,
                _ => {}
            }
        }
        match k {
            ModKey::Damage => {
                if self.snap.is_parry_skill {
                    *inc += self.inc(ModKey::ParryDamage, c);
                }
                if self.snap.is_sand_disk {
                    *more *= self.more(ModKey::SandDiskDamage, c).max(0.);
                }
                if self.is_vampiric(c) && c.matches(TagMask::PHYS, TagMask::NONE) {
                    *more *= 1.30;
                }
            }
            ModKey::AreaOfEffect if self.snap.is_sand_disk => {
                *inc += self.inc(ModKey::SandDiskArea, c);
                *more *= self.more(ModKey::SandDiskArea, c).max(0.);
            }
            ModKey::PhysicalLeech
                if c.matches(TagMask::ATTACK | TagMask::LIFE, TagMask::NONE)
                    && self.is_vampiric(c) =>
            {
                *base += 30.;
            }
            _ => {}
        }
    }

    fn strength_and_spell_increases(self, ctx: TagMask) -> f64 {
        use TagMask as T;
        let transfer = ctx.matches(T::ATTACK, T::SPELL | T::SECONDARY)
            && self.flag(FlagId::SpellDamageToAttacks, T::NONE);
        let per_two = (self.snap.strength.max(0.) / 2.).floor();
        let mut inc = 0.;
        if ctx.matches(T::ATTACK | T::PROJECTILE, T::SPELL | T::SECONDARY)
            && self.flag(FlagId::IronGrip, T::NONE)
        {
            inc += per_two;
        }
        if (ctx.contains(T::SPELL) || transfer) && self.flag(FlagId::IronWill, T::NONE) {
            inc += per_two;
        }
        if transfer {
            // Keep the attack's element and exclusions. Generic increases already applied once.
            inc += self
                .entries(ModKey::Damage, ctx | T::SPELL)
                .filter(|e| !e.skill_only && e.mode == AggMode::Inc && e.req.contains(T::SPELL))
                .filter_map(|e| self.entry_value(e))
                .sum::<f64>();
        }
        inc
    }

    #[inline]
    fn apply_player_synthetic(
        self,
        k: ModKey,
        c: TagMask,
        base: &mut f64,
        inc: &mut f64,
        more: &mut f64,
    ) {
        // Full-life immunity depends on reservation, which settles after enemy effects.
        if matches!(k, ModKey::Accuracy | ModKey::Evasion)
            && self.snap.self_blind_effect != 0.
            && !self.immune(TagMask::BLIND)
        {
            *more *= 1. + self.snap.self_blind_effect;
        }
        if k == ModKey::Damage {
            *inc += self.strength_and_spell_increases(c);
            if c.matches(TagMask::ELEM, TagMask::NONE) {
                *more *= 1. + self.snap.pinnacle / 100.;
            }
            // Copy only the matching global increase. Shared damage and local supports already
            // belong to their own recipients and must never be copied a second time.
            for (enabled, source, tag) in [
                (
                    self.flag(FlagId::CompanionDamageToPlayer, TagMask::NONE),
                    TargetSel::Minion,
                    TagMask::COMPANION,
                ),
                (
                    self.flag(FlagId::MinionDamageToPlayer, TagMask::NONE),
                    TargetSel::Minion,
                    TagMask::MINION,
                ),
            ] {
                if enabled {
                    *inc += self
                        .store
                        .view(source, self.snap)
                        .entries(k, tag)
                        .filter(|e| !e.skill_only && e.mode == AggMode::Inc && e.req == tag)
                        .filter_map(|e| self.entry_value(e))
                        .sum::<f64>();
                }
            }
        }
        if self.local.is_none() {
            if k == ModKey::Projectile(crate::ProjectileStat::ChainChance)
                && c.matches(TagMask::ATTACK, TagMask::NONE)
            {
                *base += self.local_attack_chain_chance;
            }
            self.apply_main_skill_synthetic(k, c, base, inc, more);
        }
        if k == ModKey::AreaOfEffect && self.flag(FlagId::LightRadiusToAreaOfEffect, TagMask::NONE)
        {
            *inc += self.inc(ModKey::LightRadius, TagMask::NONE);
        }
        if k == ModKey::AilmentEffect
            && c.matches(TagMask::IGNITE, TagMask::NONE)
            && self.flag(FlagId::LightRadiusToIgniteMagnitude, TagMask::NONE)
        {
            *inc += self.inc(ModKey::LightRadius, TagMask::NONE);
        }
        if self.snap.conditions.contains(&ConditionKey::Onslaught) {
            match k {
                ModKey::Speed => *inc += 20.,
                ModKey::MovementSpeed => *inc += 10.,
                _ => {}
            }
        }
    }

    #[inline]
    fn apply_enemy_synthetic(self, k: ModKey, c: TagMask, inc: &mut f64, more: &mut f64) {
        match k {
            ModKey::Damage => {
                *inc -= self.snap.intimidate_pct;
                if self.snap.has_cond(ConditionKey::EnemyDebilitated) {
                    *more *= 0.9;
                }
            }
            ModKey::EnemyDamageTaken => {
                // A visible segment increases damage taken after mitigation. Overlap never stacks.
                if self.snap.has_cond(ConditionKey::EnemyHasOpenWeakness)
                    && !c.intersects(
                        TagMask::MINION | TagMask::PROXY | TagMask::TOTEM | TagMask::TRAP,
                    )
                {
                    *more *= 1.2;
                }
                *inc += self.snap.intimidate_pct + self.snap.mark.taken;
                if c.intersects(TagMask::LIGHTNING) {
                    *inc += self.snap.jolt_pct;
                }
                if self.snap.has_cond(ConditionKey::EnemyShocked) {
                    *inc += self
                        .snap
                        .vars
                        .get(&ScenarioVar::EnemyShockEffect)
                        .copied()
                        .unwrap_or(self.snap.constants.base_shock_magnitude)
                        .clamp(0., 100.);
                }
                let (types, pct) = self.snap.broken_hits;
                if c & TagMask::DOT == TagMask::NONE && c & types != TagMask::NONE {
                    *inc += pct;
                }
                if (c & (TagMask::DOT | self.snap.withered_hits)) != TagMask::NONE {
                    *inc += self.snap.withered_pct;
                }
            }
            _ => {}
        }
    }

    pub(crate) fn agg(self, k: ModKey, c: TagMask) -> (f64, f64, f64, Option<f64>, f64) {
        let (mut base, mut inc, mut more, ov, total) = self.agg_store_entries(k, c);
        if k == ModKey::CurseDelay {
            if self.flag(FlagId::NoCurseDelay, c) {
                more = 0.;
            } else if self.flag(FlagId::HexMaster, c) {
                more *= 2.;
            }
        }
        match self.target {
            TargetSel::Player => {
                self.apply_player_synthetic(k, c, &mut base, &mut inc, &mut more);
            }
            TargetSel::Enemy => self.apply_enemy_synthetic(k, c, &mut inc, &mut more),
            TargetSel::Minion
                if matches!(k, ModKey::Speed | ModKey::MovementSpeed)
                    && self.flag(
                        FlagId::GrantOnslaught,
                        c & (TagMask::MINION | TagMask::COMPANION),
                    ) =>
            {
                inc += if k == ModKey::Speed { 20. } else { 10. };
            }
            _ => {}
        }
        (base, inc, more, ov, total)
    }
    pub(crate) fn eval(self, key: ModKey, ctx: TagMask, base_default: f64) -> f64 {
        let (base, inc, more, ov, total) = self.agg(key, ctx);
        ov.unwrap_or((base_default + base) * (1.0 + inc / 100.0) * more) + total
    }

    /// Recovery and regeneration increases share a sum. More and less modifiers multiply.
    pub(crate) fn eval_regen(
        self,
        key: ModKey,
        ctx: TagMask,
        pool: TagMask,
        base_default: f64,
    ) -> f64 {
        let (base, inc, more, ov, total) = self.agg(key, ctx);
        let (_, rec_inc, rec_more, ..) = self.agg(ModKey::RecoveryRate, ctx | pool);
        let scaled = ov.unwrap_or_else(|| {
            (base_default + base) * (1.0 + (inc + rec_inc) / 100.0).max(0.0) * more
        });
        (scaled + total) * rec_more.max(0.0)
    }
    pub(crate) fn mult(self, key: ModKey, ctx: TagMask) -> f64 {
        self.mult_with_inc(key, ctx, 0.0)
    }
    pub(crate) fn mult_with_inc(self, key: ModKey, ctx: TagMask, extra: f64) -> f64 {
        let (_, inc, more, ..) = self.agg(key, ctx);
        (1.0 + (inc + extra) / 100.0).max(0.0) * more.max(0.0)
    }
    pub(crate) fn duration_mult(self, ctx: TagMask) -> f64 {
        if self.flag(FlagId::SunderDuration, ctx) {
            return self.mult(ModKey::ArmourBreakDuration, ctx);
        }
        self.mult(ModKey::SkillDuration, ctx)
    }
    pub(crate) fn base(self, k: ModKey, c: TagMask) -> f64 {
        self.agg(k, c).0
    }
    pub(crate) fn inc(self, k: ModKey, c: TagMask) -> f64 {
        self.agg(k, c).1
    }
    pub(crate) fn more(self, k: ModKey, c: TagMask) -> f64 {
        self.agg(k, c).2
    }
    // Independent Guard applications keep the strongest remaining buff.
    pub(super) fn strongest_guard(self) -> f64 {
        self.entries(ModKey::GuardPool, TagMask::NONE)
            .filter_map(|e| self.entry_value(e))
            .fold(0., f64::max)
    }
    /// Effective Warcry Power after multipliers and the literal 10-Power minimum flag.
    pub(in crate::calc) fn warcry_power(self, raw: f64, tags: TagMask) -> f64 {
        let min = if self.flag(FlagId::WarcryMinimum, tags) {
            10.
        } else {
            0.
        };
        (raw * self.mult(ModKey::WarcryPower, tags)).max(min)
    }
    pub(super) fn reserved_life(
        self,
        build: &BuildSpec,
        resolved: &[Option<crate::resolve::reservation::LifeReservation>],
        gate: &mut crate::CoverageGate,
    ) -> f64 {
        use crate::resolve::UnsupLog;
        let global = self.global();
        let groups = build.life_reserved_groups.iter().zip(resolved);
        let reservations = groups.filter_map(|((id, level, _), group)| {
            if let Some(g) = group {
                let eff = global.mult_with_inc(ModKey::ReservationEfficiency, g.tags, g.efficiency);
                if eff > 0. {
                    return Some(g.percent * global.mult(ModKey::ReservationAmount, g.tags) / eff);
                }
            }
            gate.unsupported.log(
                "reservation",
                id,
                f64::from(*level),
                "invalid_life_reservation_group",
            );
            None
        });
        // Each reservation costs whole life, rounded up separately.
        self.entries(ModKey::LifeReservedPct, TagMask::NONE)
            .filter_map(|e| self.entry_value(e))
            .chain(build.life_reservations.iter().copied())
            .chain(reservations)
            .map(|pct| (self.snap.max_life * pct / 100. - 1e-9).ceil().max(0.))
            .sum()
    }

    pub(super) fn global(self) -> Self {
        self.for_skill(&NO_LINKS)
    }

    pub(crate) fn incoming_crit_bonus_mult(self) -> f64 {
        if self.flag(FlagId::NoExtraCritDamageTaken, TagMask::NONE) {
            return 0.;
        }
        let reduction = self.base(ModKey::CritDamageReduction, TagMask::NONE);
        self.for_target(TargetSel::Enemy)
            .mult_with_inc(ModKey::CritMult, TagMask::NONE, -reduction)
    }

    pub(super) fn defence_armour(self, ctx: TagMask, gate: &mut crate::CoverageGate) -> (f64, f64) {
        use crate::resolve::UnsupLog;
        let double = if self.flag(FlagId::DefendWithDoubleArmour, ctx) {
            1.
        } else {
            (self.base(ModKey::DoubleArmourChance, ctx) / 100.).clamp(0., 1.)
        };
        let mut best = None::<f64>;
        let mut overlap = false;
        let factors = self
            .entries(ModKey::ArmourDefendPct, ctx)
            .filter_map(|m| self.entry_value(m))
            .map(|pct| pct / 100.);
        for value in factors {
            overlap |= best.is_some_and(|previous| previous != value);
            best = Some(best.map_or(value, |n| n.max(value)));
        }
        // Absolute defence values describe the same hit. Preview the strongest,
        // but do not certify a stacking rule the client text doesn't specify.
        if overlap || double > 0. && best.is_some_and(|v| v != 2.) {
            gate.unsupported
                .log0("defence", "armour", "unverified_armour_overlap");
        }
        let factor = best.unwrap_or(1.).max(0.);
        if double == 1. {
            (factor.max(2.), 0.)
        } else {
            (factor, double)
        }
    }

    pub(crate) fn incoming_mult(self, ctx: TagMask) -> f64 {
        let scale = self.mult(ModKey::DamageTaken, ctx);
        if self.flag(FlagId::RunicInflux, TagMask::NONE) {
            scale
                * crate::plugins::runic_influx(
                    self.snap
                        .vars
                        .get(&ScenarioVar::SecondsSinceRunicInflux)
                        .copied(),
                    ctx.matches(TagMask::DOT, TagMask::NONE),
                )
        } else {
            scale
        }
    }

    /// One use consumes whole charges. Retention and double benefit are independent.
    pub(crate) fn charge_use(self, kind: TagMask) -> (f64, f64, f64) {
        let var = match kind {
            TagMask::POWER => ScenarioVar::PowerCharges,
            TagMask::ENDURANCE => ScenarioVar::EnduranceCharges,
            TagMask::FRENZY => ScenarioVar::FrenzyCharges,
            _ => return (0., 0., 0.),
        };
        let charges = self.snap.var(var).max(0.).floor();
        if self.flag(FlagId::CannotConsumeCharges, kind) {
            return (0., 0., charges);
        }
        let chance = |key| (self.base(key, kind) / 100.).clamp(0., 1.);
        (
            charges,
            chance(ModKey::ChargeDoubleEffect),
            charges * chance(ModKey::ChargeRetention),
        )
    }

    fn is_vampiric(self, c: TagMask) -> bool {
        (self.snap.vampiric_boosted && c.matches(TagMask::ATTACK, TagMask::NONE))
            || (self.snap.is_sand_disk && self.flag(FlagId::VampiricSandDisks, c))
    }

    pub(crate) fn charge_use_for(self, ctx: TagMask, kind: TagMask) -> (f64, f64, f64) {
        let (real, double, left) = self.charge_use(kind);
        let extra = if real >= 1.
            && ctx.matches(TagMask::ATTACK | TagMask::QUARTERSTAFF, TagMask::SHAPESHIFT)
        {
            self.base(ModKey::ExtraChargesConsumed, ctx | kind).max(0.)
        } else {
            0.
        };
        (real + extra, double, left)
    }

    pub(crate) fn presence_area(self) -> f64 {
        let doubled = self.flag(FlagId::DoublePresenceRadius, TagMask::NONE);
        self.mult(ModKey::PresenceArea, TagMask::NONE).max(0.) * if doubled { 4. } else { 1. }
    }

    pub(crate) fn chance_on_hit(self, ctx: TagMask, effect: TagMask) -> f64 {
        (self.base(ModKey::OnHitChance, ctx | effect) / 100.).clamp(0., 1.)
    }

    pub(super) fn surge_speed(self) -> f64 {
        if self.snap.has_cond(ConditionKey::ArcaneSurge) {
            15. * self.mult(ModKey::BuffEffect, TagMask::ARCANE_SURGE)
        } else {
            0.
        }
    }

    pub(super) fn action_speed(self, ctx: TagMask, spell: bool) -> f64 {
        self.mult_with_inc(
            ModKey::Speed,
            ctx,
            if spell { self.surge_speed() } else { 0. },
        )
    }

    pub(crate) fn flag(self, f: FlagId, c: TagMask) -> bool {
        self.entries(ModKey::Flag(f), c)
            .any(|e| self.entry_value(e).is_some_and(|v| v != 0.0))
    }

    pub(super) fn immune(self, ctx: TagMask) -> bool {
        self.entries(ModKey::SelfImmunity, ctx)
            .any(|e| self.entry_value(e).is_some_and(|v| v > 0.))
    }

    /// Settles independent `(element, life_pct)` on-kill explosion buckets into
    /// `(combined_chance_pct, expected_enemy_life_pct)`.
    pub(crate) fn on_kill_explosions(self) -> (f64, f64) {
        const BUCKETS: &[(TagMask, u8)] = &[
            (TagMask::PHYS, 10),
            (TagMask::PHYS, 100),
            (TagMask::FIRE, 10),
            (TagMask::CHAOS, 25),
        ];
        let mut fail_prob = 1.0;
        let mut expected_life_pct = 0.0;
        for &(elem, life_pct) in BUCKETS {
            let chance = self
                .entries(ModKey::ExplodeOnKill(life_pct), elem)
                .filter(|e| e.req == elem)
                .filter_map(|e| self.entry_value(e))
                .sum::<f64>()
                .clamp(0.0, 100.0);
            if chance > 0.0 {
                fail_prob *= 1.0 - chance / 100.0;
                expected_life_pct += chance * f64::from(life_pct) / 100.0;
            }
        }
        (100.0 * (1.0 - fail_prob), expected_life_pct)
    }

    pub(super) fn ailment_immunities(self) -> TagMask {
        let mut immune = TagMask::NONE;
        for (_, tag) in TagMask::AILMENTS {
            if self.immune(tag.ailment_ctx()) {
                immune |= tag;
            }
        }
        immune
    }
}
