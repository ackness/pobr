//! Static grants, amounts per use and chances for one eligible hit or placement.
//! No event frequency, target uptime or additional damage is inferred.
use pobr_data::prelude::*;

use super::Env;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ActionEffects {
    pub rage_on_life_flask_expiry: f64,
    pub armour_granted_to_allies: f64,
    pub warcry_life_recovery: f64,
    pub warcry_mana_recovery: f64,
    pub banner_life_recovery: f64,
    pub banner_mana_recovery: f64,
    pub banner_removes_damaging_ailments: bool,
    pub final_strikes_in_succession: f64,
    pub guard_on_block_percent: f64,
    pub guard_on_savage_hit: f64,
    pub dodge_roll_life_sacrifice: f64,
    pub dodge_roll_guard_from_life: f64,
    pub dodge_roll_guard_from_missing_es: f64,
    pub guard_on_block_duration: f64,
    pub deflected_hit_light_stun_immunity: bool,
    pub deflected_hit_bleeding_immunity: bool,
    pub deflected_hit_maim_immunity: bool,
    pub spell_cast_energy_shield_sacrifice: f64,
    pub energy_shield_sacrifice_does_not_interrupt_recharge: bool,
    pub enemy_stealth_detection_range_modifier: f64,
    pub delayed_enemy_hit_damage_percent: f64,
    pub delayed_enemy_hit_damage_delay: f64,
    pub presence_death_life_recovery: f64,
    pub presence_death_mana_recovery: f64,
    pub minion_revival_life_recovery: f64,
    pub companion_revival_life_recovery: f64,
    pub low_life_trigger_life_recovery: f64,
    pub combo_expended_life_recovery: f64,
    pub deflect_evasion_life_recovery: f64,
    pub banner_linger: f64,
    pub banner_expiry_glory: f64,
    pub valour_per_glory_use: f64,
    pub glory_per_warcry: f64,
    pub glory_per_second_after_life_flask: f64,
    pub glory_per_two_seconds: f64,
    pub glory_per_boosted_skill: f64,
    pub glory_per_kill: f64,
    pub glory_per_rare_or_unique_interval: f64,
    pub valour_per_rare_or_unique_interval: f64,
    pub glory_generation_modifier: f64,
    pub boosted_intimidate_chance: f64,
    pub boosted_intimidate_magnitude: f64,
    pub attack_aggravate_chance: f64,
    pub charge_preservation_chance: f64,
    pub infusion_preservation_chance: f64,
    pub extra_random_charge_chance: f64,
    pub extra_spell_repeat_chance: f64,
    pub cascadable_spell_echo_chance: f64,
    pub ready_stance_sword_echo_chance: f64,
    pub rearm_chance: f64,
    pub first_stealth_trap_rearm_chance: f64,
    pub second_stealth_trap_rearm_chance: f64,
    pub third_stealth_trap_rearm_chance: f64,
    pub additional_hazard_freeze_uses: f64,
    pub additional_hazard_electrocute_uses: f64,
    pub has_shrine_effect: bool,
    pub endurance_charge_consume_life_recovery: f64,
    pub power_charge_consume_mana_recovery: f64,
    pub avoid_death_from_hits_chance: f64,
    pub crossbow_not_consume_ammo_chance: f64,
    pub warcry_explode_corpse_percent: f64,
    pub crit_kill_explode_life_percent: f64,
    pub intimidate_on_hit_chance: f64,
    pub intimidate_on_hit_magnitude: f64,
    pub block_corrupted_blood_dps: f64,
    pub block_corrupted_blood_duration: f64,
    pub life_leech_can_overflow: bool,
    pub periodic_regen_burst_life_recovery: f64,
    pub periodic_regen_burst_interval: f64,
}

pub(super) fn calculate(env: &mut Env) {
    let cfg = &env.cfg;
    let db = &env.player.mod_db;
    let out = &mut env.player.output;
    let base = |name| db.sum_by_name(ModType::Base, cfg, &[name]).max(0.0);
    let chance = |name| base(name).min(100.0);
    let inc = |name| db.sum_by_name(ModType::Inc, cfg, &[name]);
    let factor = |name| ((1.0 + inc(name) / 100.0) * db.more_by_name(cfg, &[name])).max(0.0);
    let can_recover_life =
        !db.flag(cfg, "CannotGainLife") && !db.flag(cfg, "CannotRecoverLifeOutsideLeech");
    let life = if can_recover_life { out.life } else { 0.0 };
    let mana = if db.flag(cfg, "CannotGainMana") {
        0.0
    } else {
        out.mana
    };
    let recovered = |pool: f64, percent: f64| (pool * percent / 100.0).floor();
    let warcry = base("WarcryRecoveryPercent");
    let effects = &mut out.action_effects;
    effects.rage_on_life_flask_expiry = base("RageOnLifeFlaskExpiry");
    effects.armour_granted_to_allies = base("ArmourGrantedToAllies");
    effects.warcry_life_recovery = recovered(life, warcry + base("WarcryLifeRecoveryPercent"));
    effects.warcry_mana_recovery = recovered(mana, warcry);
    effects.presence_death_life_recovery = recovered(life, base("PresenceDeathLifePercent"));
    effects.presence_death_mana_recovery = recovered(mana, base("PresenceDeathManaPercent"));
    effects.minion_revival_life_recovery = recovered(life, base("MinionRevivalLifePercent"));
    effects.companion_revival_life_recovery =
        recovered(life, base("CompanionRevivalLifeRecoveryPercent"));
    effects.low_life_trigger_life_recovery =
        recovered(life, base("LowLifeTriggerLifeRecoveryPercent"));
    effects.combo_expended_life_recovery =
        recovered(life, base("ComboExpendedLifeRecoveryPercent"));
    let deflect_evasion_percent = base("DeflectEvasionLifeRecoveryPercent");
    effects.deflect_evasion_life_recovery = if can_recover_life && deflect_evasion_percent > 0.0 {
        cfg.multiplier("EvasionOnAllArmourItems") * deflect_evasion_percent / 100.0
    } else {
        0.0
    };
    // A Valour grant requires at least one nearby Rare or Unique. Its value
    // is independent of their count and of the selected skill's Glory cost.
    effects.valour_per_rare_or_unique_interval = base("ValourPerRareOrUniqueInterval");

    // These are potential grants from separate events. In particular a
    // Savage Hit cannot be mitigated by the Guard that it creates.
    let cap = super::utility::guard_cap(db, cfg, out.life).1;
    effects.guard_on_savage_hit = recovered(out.life, base("GuardOnSavageHitPercent")).min(cap);
    if !cfg.condition("CannotDodgeRoll") && !db.flag(cfg, "Condition:CannotDodgeRoll") {
        let missing = base("MissingEnergyShieldBeforeDodgeRoll").min(out.energy_shield);
        effects.dodge_roll_guard_from_missing_es =
            recovered(missing, base("GuardOnRollMissingESPercent")).min(cap);
        effects.dodge_roll_life_sacrifice = recovered(out.life, base("SacrificeLifeOnRollPercent"));
        effects.dodge_roll_guard_from_life = effects.dodge_roll_life_sacrifice.min(cap);
    }

    // Both effects describe a single event. The base is the amount blocked
    // or the damaging enemy hit, never the character's average incoming DPS.
    effects.guard_on_block_percent = base("GuardOnBlockPercent");
    if effects.guard_on_block_percent > 0.0 {
        effects.guard_on_block_duration =
            db.max_of_by_name(ModType::Base, cfg, &["GuardOnBlockDuration"]);
    }
    effects.delayed_enemy_hit_damage_percent = base("DelayedEnemyHitDamagePercent");
    if effects.delayed_enemy_hit_damage_percent > 0.0 {
        effects.delayed_enemy_hit_damage_delay =
            db.max_of_by_name(ModType::Base, cfg, &["DelayedEnemyHitDamageDelay"]);
    }
    effects.deflected_hit_light_stun_immunity = db.flag(cfg, "DeflectedHitLightStunImmunity");
    effects.deflected_hit_bleeding_immunity = db.flag(cfg, "DeflectedHitBleedingImmunity");
    effects.deflected_hit_maim_immunity = db.flag(cfg, "DeflectedHitMaimImmunity");
    effects.spell_cast_energy_shield_sacrifice =
        recovered(out.energy_shield, base("SpellCastSacrificeESPercent"));
    effects.energy_shield_sacrifice_does_not_interrupt_recharge =
        db.flag(cfg, "EnergyShieldSacrificeDoesNotInterruptRecharge");
    effects.enemy_stealth_detection_range_modifier = inc("NearbyEnemyStealthDetectionRange");
    effects.final_strikes_in_succession =
        db.max_of_by_name(ModType::Base, cfg, &["FinalStrikesInSuccession"]);

    // A support can lower the cost. The reservation effect has no Glory
    // cost and must not grant the placement or expiry benefits.
    let glory = base("SkillGloryRequired") * db.more_by_name(cfg, &["SkillGloryRequired"]);
    // Let the skill and history tags account for an inactive belt even
    // when the selected skill does not use Glory.
    let after_life_flask = base("GloryPerSecondAfterLifeFlask");
    let periodic_glory = base("GloryPerTwoSeconds");
    if glory > 0.0 {
        let generation = factor("GloryGeneration");
        effects.glory_generation_modifier = super::round((generation - 1.0) * 100.0);
        // skill_glory_gain_per_2_seconds is a fixed interval for Glory skills.
        effects.glory_per_two_seconds = super::round(periodic_glory * generation);
        effects.glory_per_warcry = super::round(base("GloryPerWarcry") * generation);
        effects.glory_per_kill = super::round(base("GloryPerKill") * generation);
        effects.glory_per_rare_or_unique_interval =
            super::round(base("GloryPerRareOrUniqueInterval") * generation);
        effects.glory_per_second_after_life_flask = super::round(after_life_flask * generation);
        effects.glory_per_boosted_skill = super::round(base("GloryPerBoostedSkill") * generation);
        effects.valour_per_glory_use = (glory / 10.0).floor() * base("ValourPerTenGlory");
        if cfg.skill_types_contain(SkillTypes::BANNER) {
            effects.banner_life_recovery = recovered(life, base("BannerLifeRecoveryPercent"));
            effects.banner_mana_recovery = recovered(mana, base("BannerManaRecoveryPercent"));
            effects.banner_removes_damaging_ailments =
                db.flag(cfg, "BannerRemovesDamagingAilments");
            effects.banner_expiry_glory =
                super::round(glory * base("BannerGloryRefundPercent") / 100.0);
            effects.banner_linger = base("BannerLinger");
        }
    }

    effects.boosted_intimidate_chance = chance("BoostedIntimidateChance");
    if effects.boosted_intimidate_chance > 0.0 {
        // Only the debuff this skill would inflict. A separately configured
        // Intimidate need not have this skill as its source.
        effects.boosted_intimidate_magnitude = super::setup_env::intimidate_magnitude(
            db,
            cfg,
            &["IntimidateEffect", "BoostedIntimidateEffect"],
        );
    }
    if !db.flag(cfg, "CannotAggravate") && !db.flag(cfg, "Condition:CannotAggravate") {
        effects.attack_aggravate_chance = chance("AttackAggravateChance");
    }
    effects.charge_preservation_chance = chance("ChargePreservationChance");
    effects.infusion_preservation_chance = chance("InfusionPreservationChance");
    effects.extra_random_charge_chance = chance("ExtraRandomChargeChance");
    let (repeat_chance, echo_chance) = super::scaled_damage::spell_repeat_echo_chances(db, cfg);
    effects.extra_spell_repeat_chance = repeat_chance;
    effects.cascadable_spell_echo_chance = echo_chance;
    effects.ready_stance_sword_echo_chance = chance("ReadyStanceSwordEchoChance");

    // A trap placement can be both ThrowsTrap and Hazard. Each position
    // inherits the shared chance exactly once, including values above 100%.
    effects.rearm_chance = base("RearmChance");
    let ordered = |name| {
        let bonus = base(name);
        if bonus > 0.0 {
            effects.rearm_chance + bonus
        } else {
            0.0
        }
    };
    effects.first_stealth_trap_rearm_chance = ordered("FirstStealthTrapRearmBonus");
    effects.second_stealth_trap_rearm_chance = ordered("SecondStealthTrapRearmBonus");
    effects.third_stealth_trap_rearm_chance = ordered("ThirdStealthTrapRearmBonus");
    effects.additional_hazard_freeze_uses = base("AdditionalHazardFreezeUses");
    effects.additional_hazard_electrocute_uses = base("AdditionalHazardElectrocuteUses");

    effects.has_shrine_effect =
        cfg.condition("HasShrineEffect") || db.flag(cfg, "Condition:HasShrineEffect");
    effects.endurance_charge_consume_life_recovery =
        recovered(life, base("EnduranceChargeConsumeLifeRecoveryPercent"));
    effects.power_charge_consume_mana_recovery =
        recovered(mana, base("PowerChargeConsumeManaRecoveryPercent"));
    effects.avoid_death_from_hits_chance = chance("AvoidDeathFromHitsChance");
    effects.crossbow_not_consume_ammo_chance = chance("CrossbowNotConsumeAmmoChance");
    effects.warcry_explode_corpse_percent = base("WarcryExplodeCorpsePercent");
    effects.crit_kill_explode_life_percent = base("EnemyExplodeOnCritKillPercent");
    effects.intimidate_on_hit_chance = chance("IntimidateOnHitChance");
    if effects.intimidate_on_hit_chance > 0.0 {
        effects.intimidate_on_hit_magnitude =
            super::setup_env::intimidate_magnitude(db, cfg, &["IntimidateEffect"]);
    }
    let block_cb_percent = base("BlockCorruptedBloodLifePercent");
    let block_cb_stacks = db
        .max_of_by_name(ModType::Base, cfg, &["BlockCorruptedBloodStacks"])
        .max(1.0);
    let block_cb_duration = db.max_of_by_name(ModType::Base, cfg, &["BlockCorruptedBloodDuration"]);
    if block_cb_percent > 0.0 {
        effects.block_corrupted_blood_dps =
            super::round(out.life * block_cb_percent / 100.0 * block_cb_stacks);
        effects.block_corrupted_blood_duration = block_cb_duration;
    }
    effects.life_leech_can_overflow = db.flag(cfg, "LifeLeechCanOverflow");
    let burst_interval = db.max_of_by_name(ModType::Base, cfg, &["PeriodicRegenBurstInterval"]);
    let burst_amount = base("PeriodicRegenBurstAmount");
    let burst_per_regen = db.max_of_by_name(ModType::Base, cfg, &["PeriodicRegenBurstPerRegen"]);
    if can_recover_life && burst_interval > 0.0 && burst_amount > 0.0 && burst_per_regen > 0.0 {
        effects.periodic_regen_burst_interval = burst_interval;
        effects.periodic_regen_burst_life_recovery =
            super::round((out.life_regen.max(0.0) / burst_per_regen) * burst_amount);
    }
}
