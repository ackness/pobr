//! Projection of user-toggleable scenario conditions and numeric variables referenced
//! by a build's resolved effects, active buffs/banners, flasks, and diagnostics.

use std::collections::BTreeSet;

use crate::rules::{
    AdaptationStat, BuffWindow, ConditionKey as C, EffectOp, FlagId, ModKey, ModTag, NamedBuff,
    ScenarioVar as V, StatRef, TagMask, ValueExpr as E,
};
use crate::types::DamageType;

use super::{BuildSpec, FlaskReport, StageOutputs, mod_store};

const ELEM_AILMENTS: [C; 5] = [
    C::EnemyIgnited,
    C::EnemyShocked,
    C::EnemyFrozen,
    C::EnemyElectrocuted,
    C::EnemyElectrocutedByYou,
];

const DERIVED_VARS: &[V] = &[
    V::FreezeConsumed,
    V::PlayerLevel,
    V::PlayerInt,
    V::PlayerMaxLife,
    V::PlayerMaxMana,
    V::CommandSkillsUsedRecently,
    V::BannerValour,
    V::CorruptedItems,
    V::GrandSpectrumCount,
    V::RedSupportsSocketed,
    V::GreenSupportsSocketed,
    V::BlueSupportsSocketed,
    V::TailwindStacks,
    V::JaggedEdges,
    V::SelfCurses,
];

const DERIVED_CONDS: &[C] = &[
    C::EnemyCursedByYou,
    C::WeaponSetOne,
    C::WeaponSetTwo,
    C::DualWielding,
    C::AffectedByHerald,
    C::AffectedByHeraldAsh,
    C::AffectedByHeraldIce,
    C::AffectedByHeraldThunder,
    C::EnemyInPresence,
    C::EnemyCloseRange,
    C::RaisingShield,
    C::InStealth,
    C::HelmetArmourGtEvasion,
    C::HelmetEvasionGtArmour,
    C::HasRubyEmerald,
    C::HasEmeraldSapphire,
    C::HasRubySapphire,
    C::AffectedByDamagingAilment,
    C::EnemyChilled,
    C::EnemyHighAlert,
    C::ConsumedEnduranceChargeRecently,
    C::DetonationHit,
    C::TwoDifferentActiveOfferings,
];

fn record_var(var: V, conds: &mut BTreeSet<C>, vars: &mut BTreeSet<V>) {
    match var {
        V::FrenzyChargesOnUse => {
            vars.insert(V::FrenzyCharges);
        }
        V::EnemyElementalAilments => conds.extend(ELEM_AILMENTS),
        v if DERIVED_VARS.contains(&v) => {}
        other => {
            vars.insert(other);
        }
    }
}

fn record_recent_for_event(var: V, conds: &mut BTreeSet<C>, vars: &mut BTreeSet<V>) {
    for &(event, recent) in mod_store::RECENT {
        if event == var {
            record_cond(recent, conds, vars);
        }
    }
}

fn record_cond(cond: C, conds: &mut BTreeSet<C>, vars: &mut BTreeSet<V>) {
    let mapped: &[V] = match cond {
        C::SprintedRecently => {
            conds.extend([C::SprintedRecently, C::Sprinting]);
            &[V::SecondsSinceLongSprint]
        }
        C::EnemyOnIgnitedGround => {
            conds.insert(C::EnemyOnIgnitedGround);
            &[V::SecondsSinceIgnitedGroundDropped]
        }
        C::EnemyBurning => {
            conds.extend([C::EnemyIgnited, C::EnemyOnIgnitedGround]);
            &[V::SecondsSinceIgnitedGroundDropped]
        }
        C::EnemyUndeadOrDemon => {
            conds.extend([C::EnemyUndead, C::EnemyDemon]);
            &[]
        }
        C::NotHitRecently => {
            conds.insert(cond);
            &[V::SecondsSinceHitTaken]
        }
        C::NotCritRecently => {
            conds.insert(cond);
            &[V::SecondsSinceCrit]
        }
        C::HitEnemyRecently => {
            conds.extend([cond, C::CritRecently]);
            &[V::SecondsSinceCrit, V::HitsDealtRecently]
        }
        C::MeleeHitEnemyRecently => &[V::SecondsSinceMeleeHit],
        C::NoNearbyEnemies => &[V::NearbyEnemies],
        C::PaidLifeCost => &[V::SkillLifeCost, V::MissingLifePct],
        C::EnemyPoisoned => &[V::PoisonStacksOnEnemy],
        C::EnemyWasting => &[V::SecondsSinceHitOnTarget],
        C::HasCharge => &[V::PowerCharges, V::FrenzyCharges, V::EnduranceCharges],
        C::HighMana => {
            conds.insert(C::HighMana);
            &[V::MissingManaPct]
        }
        C::Above90PctMana => &[V::MissingManaPct],
        C::OnLowEs => {
            conds.insert(C::OnLowEs);
            &[V::MissingEnergyShieldPct]
        }
        C::WhileMissingWard => &[V::MissingWardPct],
        C::AtMaxRage | C::EnragedSkill => &[V::Rage],
        C::UsedLifeFlaskRecently => &[V::SecondsSinceLifeFlaskUse],
        C::UsedManaFlaskRecently => &[V::SecondsSinceManaFlaskUse],
        C::ConsumedPowerChargeRecently => &[V::SecondsSincePowerChargeConsumed],
        C::ConsumedEnduranceChargeRecently => &[V::SecondsSinceEnduranceChargeConsumed],
        C::ConsumedFrenzyChargeRecently => &[V::SecondsSinceFrenzyChargeConsumed],
        C::AncestrallyBoosted => &[V::SecondsSinceAncestralBoost],
        C::UsedFlaskWithin(_) => &[V::SecondsSinceLifeFlaskUse, V::SecondsSinceManaFlaskUse],
        C::HasStoneSkin => &[V::MountainTeachings, V::SecondsSinceMountainTeaching],
        C::ArchonActive => &[
            V::SecondsSinceSpendingMaxMana,
            V::SecondsSinceEsRechargeStart,
            V::SecondsSinceArchonLost,
        ],
        C::InfusionCollected(DamageType::Fire) => &[V::SecondsSinceFireInfusion],
        C::InfusionCollected(DamageType::Cold) => &[V::SecondsSinceColdInfusion],
        C::InfusionCollected(DamageType::Lightning) => &[V::SecondsSinceLightningInfusion],
        C::InfusionCollected(_) => &[],
        C::EnemyAffectedByAilment => {
            conds.extend(ELEM_AILMENTS);
            conds.extend([C::EnemyBleeding, C::BleedAggravated]);
            &[V::PoisonStacksOnEnemy, V::EnemyBleedAge]
        }
        C::Within(var, seconds) => {
            record_var(var, conds, vars);
            if seconds >= 4 {
                record_recent_for_event(var, conds, vars);
            }
            &[]
        }
        C::MostSupports(V::RedSupportsSocketed) => {
            conds.insert(C::MajorityRedSupports);
            &[]
        }
        C::MostSupports(V::GreenSupportsSocketed) => {
            conds.insert(C::MajorityGreenSupports);
            &[]
        }
        C::MostSupports(V::BlueSupportsSocketed) => {
            conds.insert(C::MajorityBlueSupports);
            &[]
        }
        C::MostSupports(_) => &[],
        other if DERIVED_CONDS.contains(&other) => &[],
        other => {
            conds.insert(other);
            &[]
        }
    };
    vars.extend(mapped);
}

pub(super) fn record_tag(tag: &ModTag, conds: &mut BTreeSet<C>, vars: &mut BTreeSet<V>) {
    match *tag {
        ModTag::Cond(c, _) | ModTag::ScaleWhen(c, _) => record_cond(c, conds, vars),
        ModTag::VarThresh { var, .. } | ModTag::PerVar { var, .. } | ModTag::During(var) => {
            record_var(var, conds, vars);
        }
        ModTag::StatThresh { stat, .. }
        | ModTag::PerStat { stat, .. }
        | ModTag::InvPerStat { stat }
        | ModTag::PercentStat { stat, .. }
        | ModTag::BuffGrant(stat) => match stat {
            StatRef::CurrentMana => {
                vars.insert(V::MissingManaPct);
            }
            StatRef::CurrentEs | StatRef::CurrentEsPct => {
                vars.insert(V::MissingEnergyShieldPct);
            }
            StatRef::CurrentWardPct => {
                vars.insert(V::MissingWardPct);
            }
            StatRef::MinionInPresence => {
                vars.insert(V::MinionsInPresence);
                conds.insert(C::CompanionInPresence);
            }
            StatRef::CharmEffect => {
                conds.insert(C::CharmActive);
            }
            _ => {}
        },
        _ => {}
    }
}

fn record_tags(tags: &[ModTag], conds: &mut BTreeSet<C>, vars: &mut BTreeSet<V>) {
    for tag in tags {
        record_tag(tag, conds, vars);
    }
}

fn record_expr(expr: &E, conds: &mut BTreeSet<C>, vars: &mut BTreeSet<V>) {
    if let E::Periodic { var, .. }
    | E::CappedPerVar { var, .. }
    | E::PerResourceStep { var, .. }
    | E::PerVarCappedStacks { var, .. }
    | E::BasePlusPerVar { var, .. } = *expr
    {
        record_var(var, conds, vars);
    }
}

fn record_window(win: Option<&BuffWindow>, conds: &mut BTreeSet<C>, vars: &mut BTreeSet<V>) {
    let Some(w) = win else {
        return;
    };
    for &v in &w.events {
        record_var(v, conds, vars);
    }
    for c in w.more.map(|(c, _)| c).into_iter().chain(w.fallback) {
        record_cond(c, conds, vars);
    }
}

fn record_effect_key(
    out: &StageOutputs,
    key: ModKey,
    req: TagMask,
    conds: &mut BTreeSet<C>,
    vars: &mut BTreeSet<V>,
) {
    match key {
        ModKey::BannerExposure => conds.extend([C::BannerPlanted, C::EnemyInBanner]),
        ModKey::GuardPool => {
            conds.insert(C::GuardActive);
        }
        ModKey::GuardOnBlockPct => {
            conds.extend([C::BlockedRecently, C::GuardActive]);
        }
        ModKey::StackInterval(V::ValourStacks)
            if out
                .actors
                .mods
                .contains(ModKey::StackInterval(V::ValourStacks)) =>
        {
            vars.insert(V::ValourStacks);
            conds.insert(C::EnemyRareOrUnique);
        }
        ModKey::StackLimit(V::MountainTeachings) => {
            vars.extend([V::MountainTeachings, V::SecondsSinceMountainTeaching]);
        }
        ModKey::StackLimit(V::JadeStacks) => {
            vars.insert(V::JadeStacks);
        }
        ModKey::ArmourBreakOnHeavyStunPct | ModKey::SandDiskArmourBreak => {
            conds.extend([
                C::EnemyMagic,
                C::EnemyRare,
                C::EnemyUnique,
                C::EnemyRareOrUnique,
            ]);
        }
        ModKey::StackInterval(V::DefilerStacks) if out.skill_use.contains_key("defiler_stacks") => {
            vars.insert(V::DefilerStacks);
        }
        ModKey::StackGain(V::DefilerStacks) if out.skill_use.contains_key("defiler_stacks") => {
            vars.insert(V::DefilerStacks);
            conds.insert(C::EnemyRareOrUnique);
        }
        ModKey::StackGain(V::PuppetMasterStacks)
            if out.skill_use.contains_key("puppet_master_stacks") =>
        {
            vars.insert(V::PuppetMasterStacks);
        }
        ModKey::StackGain(var)
            if !matches!(var, V::PuppetMasterStacks | V::DefilerStacks)
                && out.actors.mods.contains(ModKey::StackGain(var)) =>
        {
            vars.insert(var);
        }
        ModKey::Adaptation(AdaptationStat::GainOnHit)
            if out
                .skill_use
                .get("max_adaptations")
                .is_some_and(|&max| max > 0.) =>
        {
            vars.extend(V::ADAPTATIONS);
        }
        ModKey::GloryConsumedAttackPct => {
            vars.insert(V::GloryConsumedRecently);
        }
        ModKey::NamedBuffDuration(NamedBuff::BloodthirstyGladiator) => {
            conds.insert(C::BloodthirstyGladiator);
        }
        ModKey::NamedBuffDuration(NamedBuff::SkilledGladiator) => {
            conds.insert(C::SkilledGladiator);
        }
        ModKey::NamedBuffDuration(NamedBuff::GladiatorsProwess) => {
            conds.insert(C::GladiatorsProwess);
        }
        ModKey::NamedBuffDuration(NamedBuff::RedbladeFerocity) | ModKey::RedbladePowerThreshold => {
            conds.insert(C::RedbladeFerocity);
            vars.insert(V::WarcryPower);
        }
        ModKey::NamedBuffDuration(NamedBuff::OverflowingChalice)
            if out
                .actors
                .mods
                .contains(ModKey::NamedBuffDuration(NamedBuff::OverflowingChalice)) =>
        {
            conds.insert(C::OverflowingChalice);
        }
        ModKey::Flag(FlagId::GrantExecutioner) => {
            conds.insert(C::EnemyLowLife);
        }
        ModKey::ExcessHitToCritPct => {
            conds.extend([C::EnemyMaimed, C::EnemyPinned, C::EnemyBlinded]);
        }
        ModKey::MaimAfterUnpinSeconds => {
            conds.extend([C::EnemyMaimed, C::EnemyPinned]);
            vars.insert(V::SecondsSinceEnemyUnpinned);
        }
        ModKey::HauntedOnBlindSeconds => {
            conds.extend([C::EnemyHaunted, C::EnemyBlinded]);
            vars.insert(V::SecondsSinceBlindingTarget);
        }
        ModKey::LocalWeaponPurifyPct => {
            conds.extend([C::EnemyUndead, C::EnemyDemon]);
        }
        ModKey::Flag(FlagId::GrantElementalArchon) => {
            vars.insert(V::SecondsSinceArchonLost);
            if req == TagMask::MANA || req == TagMask::NONE {
                vars.insert(V::SecondsSinceSpendingMaxMana);
            }
            if req == TagMask::ES || req == TagMask::NONE {
                vars.insert(V::SecondsSinceEsRechargeStart);
            }
        }
        ModKey::Flag(FlagId::ChillingGroundOnFreeze) => {
            conds.insert(C::EnemyOnChilledGround);
        }
        ModKey::Flag(FlagId::RunicInflux) => {
            vars.insert(V::SecondsSinceRunicInflux);
        }
        ModKey::Flag(FlagId::SandsOfTime) => {
            vars.insert(V::SecondsSinceSandsOfTime);
        }
        ModKey::Flag(FlagId::Nightguard) => {
            vars.insert(V::ReservedNightguard);
        }
        ModKey::HitDamageRedirect if req == TagMask::COMPANION => {
            vars.insert(V::MissingCompanionLifePct);
        }
        ModKey::CoverInAshDuration => {
            conds.insert(C::EnemyCoveredInAsh);
            vars.insert(V::SecondsSinceHitOnTarget);
        }
        ModKey::ElementalGroundGainPct => {
            conds.extend([
                C::EnemyOnIgnitedGround,
                C::EnemyOnChilledGround,
                C::EnemyOnShockedGround,
            ]);
        }
        ModKey::AncestralInterval if out.skill_use.contains_key("ancestral_interval_seconds") => {
            vars.insert(V::SecondsSinceAncestralBoost);
        }
        ModKey::VampiricBoostInterval
            if out
                .skill_use
                .contains_key("vampiric_boost_interval_seconds") =>
        {
            vars.insert(V::SecondsSinceVampiricBoost);
        }
        ModKey::DefaultStanceAttackTime => {
            conds.insert(C::Shapeshifted);
        }
        ModKey::ExtraChargesConsumed => {
            vars.insert(V::PowerCharges);
        }
        _ => {}
    }
}

fn record_effect(
    out: &StageOutputs,
    build: &BuildSpec,
    op: &EffectOp,
    conds: &mut BTreeSet<C>,
    vars: &mut BTreeSet<V>,
) {
    match op {
        EffectOp::Mod {
            key,
            req,
            expr,
            tags,
            ..
        } => {
            record_effect_key(out, *key, *req, conds, vars);
            if *key != ModKey::SandDiskDamage
                || build.is_sand_disk
                || crate::resolve::has_ci(&build.active_skill_types, "CreatesSandDisk")
            {
                record_tags(tags, conds, vars);
            }
            record_expr(expr, conds, vars);
        }
        EffectOp::AddDamageRange {
            window_ms, tags, ..
        } => {
            record_tags(tags, conds, vars);
            record_window(window_ms.as_ref(), conds, vars);
        }
        EffectOp::ConvertOrGain {
            expr,
            window_ms,
            tags,
            ..
        } => {
            record_tags(tags, conds, vars);
            record_expr(expr, conds, vars);
            record_window(window_ms.as_ref(), conds, vars);
        }
        EffectOp::Plugin { .. } | EffectOp::GemBonus(_) | EffectOp::NoCombatEffect => {}
    }
}

fn record_flask_guards(
    flasks: &[FlaskReport],
    pack: Option<&crate::GamePack>,
    conds: &mut BTreeSet<C>,
    vars: &mut BTreeSet<V>,
) {
    for flask in flasks {
        let has_4s = flask.on_use.contains_key("guard_4s");
        let has_expiry = flask.on_use.contains_key("guard_on_expiry");
        if !has_4s && !has_expiry {
            continue;
        }
        conds.insert(C::GuardActive);
        if has_expiry {
            vars.insert(V::MissingWardPct);
        }
        let is_mana = pack
            .and_then(|p| p.base_item(&flask.base_id))
            .and_then(|b| b.flask)
            .is_some_and(|p| p.mana > 0);
        vars.insert(if is_mana {
            V::SecondsSinceManaFlaskUse
        } else {
            V::SecondsSinceLifeFlaskUse
        });
    }
}

impl StageOutputs {
    /// Collects user-toggleable scenario conditions and numeric variables referenced by the
    /// build's resolved effects, active banners, and missing-input diagnostics.
    pub(crate) fn relevant_inputs(
        &self,
        build: &BuildSpec,
        pack: Option<&crate::GamePack>,
    ) -> (Vec<C>, Vec<V>, BTreeSet<V>) {
        let mut missing = BTreeSet::new();
        let (mut conds, mut vars) = (BTreeSet::new(), BTreeSet::new());

        for (_, _, _, bound) in &self.resolved.effects {
            record_effect(self, build, &bound.op, &mut conds, &mut vars);
            if bound.op.modifies(crate::TargetSel::AlliesInPresence) {
                conds.insert(C::HasAllyInPresence);
            }
        }

        let player = self
            .actors
            .mods
            .view(crate::TargetSel::Player, &self.snapshot);
        if player.flag(FlagId::RevealWeakness, TagMask::NONE) {
            conds.insert(C::EnemyHasOpenWeakness);
        }
        if crate::resolve::has_ci(&build.active_skill_types, "Wolf")
            && player.mult(ModKey::BuffEffect, TagMask::SHAPESHIFT) > 0.
        {
            conds.insert(C::Sprinting);
        }
        if self.actors.has_charm_buff && !player.flag(FlagId::CannotUseCharms, TagMask::NONE) {
            conds.insert(C::CharmActive);
        }
        if self.skill_use.contains_key("archon_duration_seconds") {
            conds.insert(C::ArchonActive);
            vars.insert(V::SecondsSinceArchonLost);
        }
        if let Some(action) = self.resolved.action {
            action.relevant_inputs(&mut conds, &mut vars);
        }
        for &var in &self.resolved.required_vars {
            record_var(var, &mut conds, &mut vars);
            if var == V::RandomGainElement && !matches!(self.snapshot.var(var), 1. | 2. | 3.) {
                missing.insert(var);
            }
        }
        for entry in &self.resolved.coverage_gate.unsupported {
            if let Some(field) = entry.reason.strip_prefix("missing_scenario_input:")
                && let Ok(var) = serde_json::from_str::<V>(&format!("\"{field}\""))
            {
                missing.insert(var);
                record_var(var, &mut conds, &mut vars);
            }
        }
        if build.scenario.apply_crit_average && build.minion.is_some() {
            vars.insert(V::CriticalWeaknessStacks);
        }
        if self.rates.channel_release {
            vars.insert(V::ChannellingSeconds);
        }
        if self.rates.trigger_status.is_some() {
            vars.insert(V::TriggerRate);
            if build.trigger_energy.is_some()
                && !self.hits.skill_ctx.intersects(TagMask::INVOCATION)
            {
                vars.extend([V::TriggerEventsPerSecond, V::TriggerEnergyPerEvent]);
            }
        }
        if self.resolved.pack_order.is_some() && self.minion.unavailable.is_none() {
            conds.insert(C::PackCommanded);
            vars.extend([V::MeleeAttacksUsedRecently, V::PriorMeleeAttacks]);
        }
        for &cond in &self.resolved.buff_conds {
            record_cond(cond, &mut conds, &mut vars);
        }
        if let Some(debuff) = build.skill_debuff {
            vars.insert(debuff.input_var());
        }
        for &var in &self.resolved.buff_vars {
            record_var(var, &mut conds, &mut vars);
        }
        if let Some(pack) = pack
            && build.active_buffs.iter().any(|(eff, _)| {
                pack.buff_set(eff)
                    .is_some_and(|(_, ss)| crate::resolve::has_ci(&ss.skill_types, "Banner"))
            })
        {
            conds.insert(C::BannerPlanted);
        }
        if self.snapshot.has_cond(C::EnemyShocked) {
            vars.insert(V::EnemyShockEffect);
        }
        if self.survival.max_es > 0. {
            vars.insert(V::MissingEnergyShieldPct);
        }
        for (_, var, label) in super::skill::EXPOSURE_TRIGGERS {
            if self.skill_use.contains_key(label)
                || self.buff_stats.values().any(|row| row.contains_key(label))
            {
                vars.insert(var);
            }
        }
        record_flask_guards(&self.flasks, pack, &mut conds, &mut vars);
        if mod_store::cannot_ambush(build) {
            conds.remove(&C::Ambushing);
        }
        if player.flag(FlagId::CannotUseCharms, TagMask::NONE) {
            conds.remove(&C::CharmActive);
        }
        if !self.skill_use.contains_key("defiler_stacks") {
            vars.remove(&V::DefilerStacks);
        }

        if conds.contains(&C::HasAllyInPresence) {
            conds.insert(C::CompanionInPresence);
        }
        if vars.contains(&V::MissingManaPct)
            || conds.contains(&C::OnLowMana)
            || build.scenario.vars.contains_key(&V::CurrentMana)
        {
            vars.extend([V::CurrentMana, V::MissingManaPct]);
            conds.extend([C::HighMana, C::OnLowMana]);
            if missing.contains(&V::MissingManaPct) {
                missing.insert(V::CurrentMana);
            }
        }
        (
            conds.into_iter().collect(),
            vars.into_iter().collect(),
            missing,
        )
    }
}
