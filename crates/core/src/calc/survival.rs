//! Stage 2 survival & defence calculations (runs BEFORE offence so `StatSnapshot` feeds
//! `PerStat` / `InvPerStat` / `StatThresh` offence & exposure scaling in one immutable pass).

mod enemy;
mod pools;

use crate::plugins::{Nightguard, Shade};
use crate::resolve::UnsupLog;
use crate::rules::{ConditionKey, FlagId, ModKey, TagMask, TargetSel};
use crate::types::{DamageType, SlotKind};

use super::mod_store::StatSnapshot;
use super::{ActorInputs, BuildSpec, FlaskReport, buffs::BuffInput, flasks};

const INHERENT_MANA_REGEN_FRAC_PS: f64 = 0.04;
const INHERENT_BLOCK_CHANCE_MAX: f64 = 50.0;
const PDR_CAP: f64 = 0.90;

/// Settled defence, resource pool, recovery, max-hit, and EHP outputs.
#[derive(Debug, Clone)]
pub(crate) struct Survival {
    pub max_life: f64,
    pub life_before_hit: f64,
    pub max_mana: f64,
    pub max_es: f64,
    pub armour: f64,
    pub evasion: f64,
    /// `[fire, cold, lightning, chaos]`
    pub resists: [f64; 4],
    /// `[phys, fire, cold, lightning, chaos]`
    pub max_hits: [f64; 5],
    pub worst_max_hit: f64,
    pub net_life_per_second: f64,
    pub mana_regen: f64,
    pub evade_chance: Option<f64>,
    pub deflection_rating: f64,
    pub deflect_chance: Option<f64>,
    pub block_chance: f64,
    pub ehp: Option<f64>,
    pub companion_redirect: Option<super::buffs::CompanionRedirect>,
    pub chaos_es_absorbed: f64,
    pub chaos_life_taken: f64,
    pub spirit: f64,
    pub movement_speed: f64,
    pub es_recharge_delay: f64,
    pub stun_threshold: f64,
    pub ailment_threshold: f64,
    pub max_ward: f64,
    pub guard_pool: f64,
    pub es_regen: f64,
    pub freeze_threshold: f64,
    pub curse_effect_on_self: f64,
    pub remnant_effect_mult: f64,
    pub mana_remnant_gain: f64,
}

/// The forward and inverse hit calculations use the same cap before Overwhelm.
#[derive(Clone, Copy)]
struct Reduction {
    base: f64,
    cap: f64,
    overwhelm: f64,
}

impl Reduction {
    const ARMOUR: Self = Self {
        base: 0.,
        cap: PDR_CAP,
        overwhelm: 0.,
    };

    fn taken(self, armour: f64, hit: f64) -> f64 {
        let dr = self.base + super::hit::phys_pdr(armour, hit);
        hit * (1. - (dr.min(self.cap) - self.overwhelm).max(0.))
    }

    fn max_hit(self, budget: f64, armour: f64) -> f64 {
        if budget <= 0. {
            return 0.;
        }
        if armour <= 0. {
            return budget / self.taken(0., 1.);
        }
        let max_dr = (self.cap - self.overwhelm).max(0.);
        let upper = budget / (1. - max_dr);
        // Solve the uncapped quadratic, then bound its root by the zero and capped DR hits.
        let c = 1. - self.base + self.overwhelm;
        let (qa, qb, qc) = (10. * c, armour * (c - 1.) - 10. * budget, -armour * budget);
        let root = (-qb + (qb * qb - 4. * qa * qc).sqrt()) / (2. * qa);
        root.max(budget).min(upper)
    }
}

fn rating_chance(rating: f64, accuracy: Option<f64>, scale: f64, multiplier: f64) -> Option<f64> {
    if rating <= 0. {
        return Some(0.);
    }
    let accuracy = accuracy.filter(|a| a.is_finite() && *a >= 0.)?;
    let rating = rating * scale;
    Some((multiplier * rating / (rating + accuracy)).min(95.))
}

fn reroll(chance: f64, luck: f64) -> f64 {
    let split = chance * (1. - chance / 100.);
    if luck > 0. {
        chance + split
    } else if luck < 0. {
        chance - split
    } else {
        chance
    }
}

fn class_base_attributes(class_name: &str) -> (f64, f64, f64) {
    match class_name {
        "Warrior" | "Marauder" => (15.0, 7.0, 7.0),
        "Ranger" | "Huntress" => (7.0, 15.0, 7.0),
        "Witch" | "Sorceress" => (7.0, 7.0, 15.0),
        "Duelist" | "Mercenary" => (11.0, 11.0, 7.0),
        "Monk" | "Shadow" => (7.0, 11.0, 11.0),
        "Druid" | "Templar" => (11.0, 7.0, 11.0),
        _ => (0.0, 0.0, 0.0),
    }
}

fn shade_redirect(
    buffs: &[BuffInput],
    active_shade: Option<Shade>,
    mods: &super::ModStore,
    snap: &StatSnapshot,
    gate: &mut crate::CoverageGate,
) -> (f64, f64) {
    let passive = mods
        .view(TargetSel::Shade, snap)
        .base(ModKey::HitDamageRedirect, TagMask::NONE)
        / 100.;
    if passive <= 0. {
        return (0., 0.);
    }
    let active = active_shade.map(|s| s.max_life(mods.view(TargetSel::Player, snap)));
    let mut lives = buffs
        .iter()
        .filter_map(|b| b.shade_life(mods, snap))
        .chain(active);
    let Some(first) = lives.next() else {
        gate.unsupported.log(
            "defence",
            "shade_takes_%_damage_before_you",
            passive * 100.,
            "missing_shade_source",
        );
        return (0., 0.);
    };
    if lives.any(|life| (life - first).abs() > 1e-6) {
        gate.unsupported.log(
            "defence",
            "shade_takes_%_damage_before_you",
            passive * 100.,
            "ambiguous_shade_redirect",
        );
        return (0., 0.);
    }
    (passive.clamp(0., 1.), first)
}

fn has_arcane_surge(
    build: &BuildSpec,
    mods: &super::ModStore,
    snap: &StatSnapshot,
    buffs: &[super::buffs::BuffInput],
    spent: f64,
    on_crit: f64,
) -> bool {
    use {FlagId as F, ModKey as K, TagMask as TM};
    let p = mods.view(TargetSel::Player, snap);
    if p.flag(F::GrantArcaneSurge, TM::NONE) {
        return true;
    }
    let recent_crit = snap.has_cond(ConditionKey::Within(
        crate::ScenarioVar::SecondsSinceCrit,
        8,
    ));
    if on_crit == 1. && recent_crit {
        return true;
    }
    if snap.max_mana <= 0. {
        return false;
    }
    if spent > 0. && snap.within(crate::ScenarioVar::SecondsSinceSpendingMaxMana, 8.) {
        return true;
    }
    let main_ctx =
        super::build_skill_ctx(build, None) | super::skill_elem_mask(&build.active_skill_types);
    let main_dur = p.duration_mult(main_ctx);
    let main_linked = p
        .entries(K::Flag(F::GrantArcaneSurge), TM::MANA)
        .filter(|e| e.req == TM::MANA)
        .any(|e| match e.tags.as_slice() {
            [crate::ModTag::During(clock)] => snap.within(*clock, e.val * main_dur),
            _ => p.entry_value(e).is_some_and(|v| v != 0.0),
        });
    main_linked
        || buffs.iter().any(|b| {
            b.arcane_surge_seconds(mods, snap).is_some_and(|s| {
                snap.within(crate::ScenarioVar::SecondsSinceSupportedManaThreshold, s)
            })
        })
}

pub(super) fn evaluate_survival(
    build: &BuildSpec,
    actors: &ActorInputs,
    mut snap: StatSnapshot,
    mut items: Vec<flasks::Equipped<'_>>,
    skills: &crate::resolve::SkillInputs,
    active_shade: Option<Shade>,
    gate: &mut crate::CoverageGate,
) -> (Survival, StatSnapshot, Vec<FlaskReport>) {
    use {DamageType as D, FlagId as F, ModKey as K, TagMask as TM};
    let buffs = &skills.buffs;
    let mods = &actors.mods;
    let has_puppet = super::has_puppet_consumer(build, buffs, super::build_skill_ctx(build, None));
    snap.settle_stacks(mods, has_puppet);
    let [
        mut body,
        mut helmet,
        mut shield,
        mut focus,
        mut boots,
        mut gloves,
    ] = [[0.; 3]; 6];
    let mut lowest = None;
    for crate::ArmourOverride(s, id, v, ..) in &build.item_armour_overrides {
        let piece = match s {
            SlotKind::Armour if id.contains("/BodyArmours/") => {
                snap.equipped |= TM::BODY_ARMOUR;
                &mut body
            }
            SlotKind::Armour if id.contains("/Helmets/") => &mut helmet,
            SlotKind::Shield | SlotKind::WeaponOff if id.contains("/Shields/") => &mut shield,
            SlotKind::WeaponOff if id.contains("/Foci/") || id.contains("/Focii/") => &mut focus,
            SlotKind::Armour if id.contains("/Boots/") => &mut boots,
            SlotKind::Armour if id.contains("/Gloves/") => &mut gloves,
            _ => continue,
        };
        for (total, value) in piece.iter_mut().zip(v) {
            *total += value;
        }
        snap.equipped_armour += v[0];
        snap.equipped_evasion += v[1];
        let [ev, es] = lowest.get_or_insert([v[1], v[2]]);
        *ev = ev.min(v[1]);
        *es = es.min(v[2]);
    }
    // Missing slots don't participate, but an empty loadout grants neither bonus.
    [snap.lowest_item_evasion, snap.lowest_item_es] = lowest.unwrap_or_default();
    [snap.body_armour, snap.body_evasion, snap.body_es] = body;
    [snap.helmet_armour, snap.helmet_evasion, snap.helmet_es] = helmet;
    [snap.boots_armour, snap.boots_evasion, snap.boots_es] = boots;
    [snap.shield_armour, snap.shield_evasion, _] = shield;
    snap.focus_es = focus[2];
    snap.gloves_armour = gloves[0];

    let none = TM::NONE;
    if mods
        .view(TargetSel::Player, &snap)
        .flag(F::CannotUseCharms, none)
    {
        snap.conditions.remove(&ConditionKey::CharmActive);
    }
    if mods
        .view(TargetSel::Player, &snap)
        .flag(F::CannotConsumeInfusion, TM::LIGHTNING)
    {
        snap.conditions.remove(&ConditionKey::LightningInfused);
    }
    snap.surrounded_offset = mods
        .view(TargetSel::Player, &snap)
        .base(K::SurroundedOffset, none);
    let (all_ll, flk_alw, ci_flag, fm_ll, fl_ll) = {
        let vf = mods.view(TargetSel::Player, &snap);
        (
            vf.flag(F::AlwaysLowLife, none),
            vf.flag(F::FlaskAlwaysActive, none),
            vf.flag(F::ChaosInoculation, none),
            vf.flag(F::FullManaOnLowMana, none),
            vf.flag(F::FullLifeOnLowLife, none),
        )
    };
    snap.always_low_life = all_ll;
    snap.flask_always_active = flk_alw;
    if mods
        .view(TargetSel::Player, &snap)
        .flag(F::ConstantLifeFlasks, none)
    {
        flasks::apply_reverie(build, &mut items, &mut snap, gate);
    }
    snap.full_mana_on_low_mana = fm_ll;
    snap.full_life_on_low_life = fl_ll;
    if ci_flag {
        snap.conditions.insert(ConditionKey::OnFullLife);
    }
    if mods
        .view(TargetSel::Player, &snap)
        .flag(F::GrantOnslaught, none)
    {
        snap.conditions.insert(ConditionKey::Onslaught);
    }
    if mods
        .view(TargetSel::Player, &snap)
        .flag(F::ConsecratedGround, none)
    {
        snap.conditions.insert(ConditionKey::OnConsecratedGround);
    }
    let v = mods.view(TargetSel::Player, &snap);
    let ground = snap.has_cond(ConditionKey::OnConsecratedGround);
    let immune = v.flag(F::CurseImmune, none);
    let despair = !immune && v.flag(F::SelfDespair, none);
    let curse_effect_on_self = if immune {
        0.
    } else {
        100. * v.mult_with_inc(K::CurseEffectOnSelf, none, if ground { -50. } else { 0. })
    };
    let curses = crate::ScenarioVar::SelfCurses;
    if immune || despair && snap.var(curses) < 1. {
        snap.vars.insert(curses, f64::from(despair));
    }
    enemy::settle(&mut snap, mods, build.can_hit());
    let v0 = mods.view(TargetSel::Player, &snap);
    let [
        has_ci,
        has_eb,
        has_ir,
        has_bm,
        has_mom,
        has_gb,
        has_us,
        has_iw,
    ] = [
        F::ChaosInoculation,
        F::EldritchBattery,
        F::IronReflexes,
        F::BloodMagic,
        F::MindOverMatter,
        F::GiantsBlood,
        F::UnwaveringStance,
        F::IndomitableWill,
    ]
    .map(|f| v0.flag(f, none));
    if has_bm {
        snap.max_mana = 0.;
    }
    let v0 = mods.view(TargetSel::Player, &snap);
    let (cls_str, cls_dex, cls_int) = class_base_attributes(&build.class_name);
    let all_attr = v0.eval(K::AllAttributes, none, 0.0);
    // Consumers use whole points. Multiply before dividing so 50 × 113% rounds to 57.
    let points = |key, class: f64| {
        let (flat, inc, more, ..) = v0.agg(key, none);
        ((class + all_attr + flat) * (100. + inc) * more / 100.).round()
    };
    (snap.strength, snap.dexterity, snap.intelligence) = (
        points(K::Strength, cls_str),
        points(K::Dexterity, cls_dex),
        points(K::Intelligence, cls_int),
    );
    snap.indomitable_will = has_iw;

    let v1 = mods.view(TargetSel::Player, &snap);
    let (life_base, life_inc, life_more, ..) = v1.agg(K::Life, none);
    let life_per_str = if has_gb { 1.0 } else { 2.0 };
    let total_base_life =
        (snap.max_life + snap.strength.max(0.0) * life_per_str + life_base).max(0.0);
    // Share only the dedicated source modifiers, before caps or campaign penalties.
    let resistance = |view: super::ModView<'_>, dt| {
        if dt == D::Chaos && has_ci {
            return 100.;
        }
        let ctx = TM::damage_ctx(dt);
        let eval = |key, share, base| {
            let copy = match dt {
                D::Cold | D::Lightning => {
                    view.base(key, TM::FIRE) * view.base(share, TM::FIRE) / 100.
                }
                _ => 0.,
            };
            view.eval(key, ctx, base + copy)
        };
        let penalty = if dt == D::Chaos {
            0.
        } else {
            build.scenario.base_resistance_penalty
        };
        let mut r = eval(K::Resist, K::ShareResist, penalty);
        if dt == D::Chaos && despair {
            r -= (0.30 * curse_effect_on_self).floor();
        }
        if dt == D::Chaos && view.flag(F::ChaosResistDoubled, none) {
            r *= 2.;
        }
        r.min((75. + eval(K::MaxResist, K::ShareMaxResist, 0.)).clamp(0., 90.))
    };
    // Both destinations draw from the same unscaled pool. Only the remainder scales as Life.
    let to_es = v1.base(K::LifeToEsPct, none).max(0.);
    let to_armour = v1.base(K::LifeToArmourPerChaosRes, none).max(0.)
        * resistance(v1, D::Chaos).max(0.).floor();
    let total = to_es + to_armour;
    let share = if has_ci {
        0.
    } else {
        total_base_life / total.max(100.)
    };
    let conv_life = share * to_es;
    let extra_base_armour = share * to_armour * 2.;
    // Chaos Inoculation overrides the pool but not the Life used for player thresholds.
    let threshold_life =
        ((total_base_life - share * total) * (1. + life_inc / 100.) * life_more).max(1.);
    let max_life = if has_ci { 1. } else { threshold_life };
    snap.base_life = if has_ci { 1. } else { total_base_life };
    snap.max_life = max_life;
    let reserved = if has_ci {
        0.
    } else {
        mods.view(TargetSel::Player, &snap)
            .reserved_life(build, &skills.reservations, gate)
    };
    if reserved >= max_life {
        use crate::resolve::UnsupLog;
        gate.unsupported.log(
            "reservation",
            "reserved_life",
            reserved,
            "insufficient_life_to_reserve",
        );
    }
    let unreserved = (max_life - reserved).max(0.);
    let loss = crate::ScenarioVar::MissingLifePct;
    let pct = snap.var(loss);
    let missing = unreserved * pct / 100.;
    // Missing life is relative to the available pool. Both thresholds use maximum life.
    let low = unreserved * (100. - pct) <= max_life * 35.;
    if snap.vars.contains_key(&loss) {
        snap.set_condition(ConditionKey::OnFullLife, reserved == 0. && pct == 0.);
        snap.set_condition(ConditionKey::OnLowLife, low);
    } else if low {
        snap.conditions.insert(ConditionKey::OnLowLife);
    }

    // Transfer the original base and additions to Total separately. Gains stay in this pool.
    let defence = |s: &StatSnapshot, (k, sk, idx, base): (K, K, usize, f64), gain, convert| {
        let v = mods.view(TargetSel::Player, s);
        let (flat, inc, more, fixed, total) = v.agg(k, none);
        let pool = (base + flat).max(0.);
        let scale = |val: f64| val * (1. + inc / 100.) * more;
        if convert {
            return (scale(gain).max(0.), fixed.unwrap_or(pool), total);
        }
        let value = fixed.unwrap_or_else(|| {
            let bonus = [
                (body[idx], TM::BODY_ARMOUR),
                (helmet[idx], TM::HELMET),
                (shield[idx], TM::SHIELD),
                (focus[idx], TM::FOCUS),
            ]
            .into_iter()
            .filter(|&(base, _)| base > 0.)
            .map(|(base, m)| base * v.eval(sk, m, 0.) / 100.)
            .sum::<f64>();
            scale(pool + gain) + bonus * more
        });
        ((value + total).max(0.), pool, 0.)
    };
    // Stat gains use original base pools. Newly gained or converted ES cannot feed Battery.
    let mana = snap.max_mana + snap.intelligence.max(0.) * 2.;
    snap.base_mana = if has_bm {
        0.
    } else {
        (mana + mods.view(TargetSel::Player, &snap).base(K::Mana, none)).max(0.)
    };
    let v2 = mods.view(TargetSel::Player, &snap);
    let es = (K::EnergyShield, K::SlotEsPct, 2, build.base_es);
    let gained = conv_life + v2.base(K::GainedEnergyShield, none);
    let convert_es = has_eb && !v2.flag(F::CannotConvertEnergyShield, none);
    let (max_es, base_es, mana_total) = defence(&snap, es, gained, convert_es);
    snap.max_es = max_es;
    let eb_mana = if convert_es { base_es } else { 0. };
    let max_mana = if has_bm {
        0.0
    } else {
        mods.view(TargetSel::Player, &snap)
            .eval(K::Mana, none, mana + eb_mana)
            + mana_total
    };
    snap.max_mana = max_mana;
    let p = mods.view(TargetSel::Player, &snap);
    let spent = p.base(K::UseThreshold, TM::MANA);
    let on_crit = p.chance_on_hit(TM::CRITICAL, TM::ARCANE_SURGE);
    let linked = p
        .entries(K::UseThreshold, TM::ARCANE_SURGE)
        .map(|m| m.val)
        .reduce(f64::min)
        .unwrap_or_default();
    if has_arcane_surge(build, mods, &snap, buffs, spent, on_crit) {
        snap.conditions.insert(ConditionKey::ArcaneSurge);
    }
    for (name, threshold) in [
        ("surge_mana_threshold", spent),
        ("linked_surge_mana_threshold", linked),
    ] {
        if threshold > 0. && max_mana > 0. {
            snap.skill_use
                .insert(name.into(), (max_mana * threshold / 100.).ceil());
        }
    }
    if on_crit > 0. {
        snap.skill_use
            .insert("surge_on_crit_pct".into(), 100. * on_crit);
    }
    if let Some(buff) = crate::plugins::archon::resolve(build, mods, &snap) {
        if buff.active {
            snap.elemental_archon = mods.contains(K::Flag(F::GrantElementalArchon));
            snap.archon_effect = buff.effect;
        }
        snap.set_condition(ConditionKey::ArchonActive, buff.active);
        snap.skill_use.extend([
            ("archon_recovery_seconds".into(), buff.recovery),
            ("archon_duration_seconds".into(), buff.duration),
            ("archon_active_effect_pct".into(), 100. * snap.archon_effect),
        ]);
    }
    let spirit = {
        let vs = mods.view(TargetSel::Player, &snap);
        if vs.flag(F::SpiritDoesNotExist, none) {
            0.0
        } else {
            vs.eval(K::Spirit, none, 0.0).max(0.0)
        }
    };
    snap.spirit = spirit;
    let ev = (K::Evasion, K::SlotEvasionPct, 1, build.base_evasion);
    let (evasion, base_evasion, armour_total) = defence(&snap, ev, 0., has_ir);
    snap.base_evasion = base_evasion;
    let ir = if has_ir { base_evasion } else { 0. };
    let ar = (K::Armour, K::SlotArmourPct, 0, build.base_armour);
    let armour_raw = defence(&snap, ar, extra_base_armour + ir, false).0 + armour_total;
    let v_def = mods.view(TargetSel::Player, &snap);
    let mut incoming_tags = none;
    if snap.has_cond(ConditionKey::IncomingProjectileAttack) {
        incoming_tags |= TM::PROJECTILE | TM::ATTACK;
    }
    let mut crit = 1.;
    if let Some(&bonus) = snap.vars.get(&crate::ScenarioVar::IncomingCritBonus) {
        if bonus.is_finite() && bonus >= 0. {
            incoming_tags |= TM::CRITICAL;
            crit += bonus / 100. * v_def.incoming_crit_bonus_mult();
        } else {
            gate.unsupported
                .log0("scenario", "incoming_crit_bonus", "invalid_event_input");
        }
    }
    let (defend, double) = v_def.defence_armour(incoming_tags, gate);
    let armour = armour_raw * defend;
    (snap.armour, snap.evasion) = (armour_raw, evasion);

    // Upfront costs depend on settled pools and feed both flasks and hit damage.
    if let Some(costs) = &build.skill_costs
        && let Some(tag) = costs.infusion
        && tag != TM::NONE
        && mods
            .view(TargetSel::Player, &snap)
            .flag(F::CannotConsumeInfusion, tag)
    {
        snap.inhibited = true;
        gate.unsupported.log(
            "active_skill",
            "skill_set_index",
            f64::from(build.skill_set_index),
            "inhibited_infusion",
        );
    } else if let Some(costs) = &build.skill_costs {
        let ctx = super::build_skill_ctx(build, None);
        let var = crate::ScenarioVar::SkillLifeCost;
        let p = mods.view(TargetSel::Player, &snap);
        snap.skill_use.extend(p.costs(
            ctx,
            costs,
            build.skill_cost_multiplier,
            snap.vars.get(&var).copied(),
            "active_skill",
            gate,
        ));
        if let Some(&life) = snap.skill_use.get("life_cost") {
            snap.vars.insert(var, life);
        }
        let life_cost = snap.skill_use.get("life_cost").copied().unwrap_or_default();
        let life_ps = snap
            .skill_use
            .get("life_cost_per_second")
            .copied()
            .unwrap_or_default();
        if mods
            .view(TargetSel::Player, &snap)
            .flag(F::EternalLife, none)
            && (life_cost > 0. || life_ps > 0.)
        {
            snap.inhibited = true;
            gate.unsupported.log(
                "active_skill",
                "life_cost",
                if life_cost > 0. { life_cost } else { life_ps },
                "inhibited_life_cost",
            );
        }
    }
    let v = mods.view(TargetSel::Player, &snap);
    // A conditional payment cannot spend reserved life, the base cost or the last life.
    if v.entries(K::UseThreshold, TM::LIFE).next().is_some() {
        let cost = v.base(K::UseThreshold, TM::LIFE).floor();
        let paid = !v.flag(F::EternalLife, none)
            && unreserved - missing > snap.var(crate::ScenarioVar::SkillLifeCost) + cost;
        snap.set_condition(ConditionKey::PaidLifeCost, paid);
        snap.skill_use
            .insert("conditional_life_cost".into(), if paid { cost } else { 0. });
    }
    let v = mods.view(TargetSel::Player, &snap);
    let max_ward = v.eval(K::Ward, none, build.base_ward).max(0.).floor();
    let missing_ward = snap.var(crate::ScenarioVar::MissingWardPct);
    let ward = max_ward * (1. - missing_ward / 100.);
    let drain = if ward > 0. {
        v.base(K::ResourceLoss, TM::WARD).max(0.)
    } else {
        0.
    };
    snap.ward = ward;
    // A depleted Leyline dissipates. The ward drain is a loss, not a skill cost.
    snap.set_condition(ConditionKey::OnLeyline, drain > 0.);
    if missing_ward > 0. && max_ward > 0. {
        snap.conditions.insert(ConditionKey::WhileMissingWard);
    }
    let uses = flasks::settle_all(
        items,
        mods.view(TargetSel::Player, &snap),
        build.scenario.charm_event,
        gate,
    );
    snap.gain_all_as[D::Physical.idx()] = uses.bloodwell;
    let v = mods.view(TargetSel::Player, &snap);
    const NON_PHYS: [D; 4] = [D::Fire, D::Cold, D::Lightning, D::Chaos];
    let mut resists = NON_PHYS.map(|dt| resistance(v, dt));
    let mut accuracy = snap.enemy_rating(build.scenario.enemy_accuracy);
    if v.flag(F::EnemyAccuracyFalloff, none) {
        accuracy = accuracy.map(|a| v.accuracy_at_range(a, 1.));
    }
    let evade_chance = rating_chance(evasion, accuracy, 0.25, 95.)
        .map(|pct| pct.min(v.eval(K::MaxEvade, none, 95.)));
    let deflection_rating = v.eval(K::DeflectionRating, none, 0.).max(0.);
    // The 0.5.0 curve caps the first roll. Luck changes the outcome, not the rating.
    snap.deflect_chance = rating_chance(deflection_rating, accuracy, 0.12, 150.);
    snap.low_elemental_resists = resists[..3].iter().filter(|&&r| r < 50.).count() as f64;
    let v = mods.view(TargetSel::Player, &snap);
    let luck = v.base(K::DeflectChanceLuck, none);
    let deflect_chance = snap.deflect_chance.map(|pct| reroll(pct, luck));
    let raw_lit_res = resists[2];
    let no_lit_res = v.flag(F::NoLightningResForLightning, none);
    if no_lit_res {
        resists[2] = 0.;
    }
    let res90_chance = (v.base(K::TreatResistsAs90Chance, none) / 100.).clamp(0., 1.);
    let res90 = [
        90.,
        90.,
        if no_lit_res { 0. } else { 90. },
        if has_ci { 100. } else { 90. },
    ];
    let max_hit_res = if res90_chance >= 1. { res90 } else { resists };

    let taken = D::ALL.map(|dt| {
        let ctx = TM::damage_ctx(dt) | incoming_tags;
        (v.base(K::DamageTaken, ctx), v.incoming_mult(ctx).max(1e-9))
    });
    let cap = (v.eval(K::MaxPhysDamageReduction, none, 100. * PDR_CAP) / 100.).clamp(0., PDR_CAP);
    let physical = Reduction {
        base: (v.eval(K::PhysDamageReduction, none, 0.) / 100.).clamp(0., cap),
        cap,
        overwhelm: (build.scenario.enemy_phys_overwhelm / 100.).clamp(0., 1.),
    };
    let mom_frac = if has_mom {
        1.0
    } else {
        (v.eval(K::ManaBeforeLife, none, 0.0) / 100.0).clamp(0.0, 1.0)
    };
    let before = v
        .base(K::MissingLifeRecoveredBeforeHit, none)
        .clamp(0., 100.);
    let life_before_hit = unreserved - missing * (1. - before / 100.);
    let mut delayed = v.base(K::DelayedLifeLoss, none) / 100.;
    if !(0. ..1.).contains(&delayed) {
        gate.unsupported
            .log0("life", "delayed_life_loss", "invalid_delayed_life_loss");
        delayed = 0.;
    }
    let eternal_life = v.flag(F::EternalLife, none);
    let es_bypass = (v.eval(K::EsBypassPct, none, 0.0) / 100.0).clamp(0.0, 1.0);
    let current_es = snap.stat(crate::rules::StatRef::CurrentEs);
    let usable_es = if eternal_life && es_bypass >= 1.0 {
        gate.unsupported
            .log0("survival", "eternal_life", "unmodeled_full_es_bypass");
        0.0
    } else {
        current_es
    };
    let guard_on = snap.has_cond(ConditionKey::GuardActive);
    let flask_guard = if guard_on {
        uses.guard.max(uses.potential_guard)
    } else {
        uses.guard
    };
    let guard_pool = v.strongest_guard().max(flask_guard);
    let active_guard = if guard_on { guard_pool } else { uses.guard };
    let nightguard = v
        .flag(F::Nightguard, none)
        .then(|| Nightguard::resolve(build))
        .transpose()
        .unwrap_or_else(|reason| {
            gate.unsupported
                .log0("scenario", "keystone_darkness", reason);
            None
        });
    let mana_conflict =
        nightguard.as_ref().is_some_and(|p| p.available > 0.) && mom_frac > 0. && max_mana > 0.;
    if mana_conflict {
        // The keystone specifies ES and life, but not how mana redirection interacts.
        gate.unsupported.log0(
            "survival",
            "keystone_darkness",
            "unmodeled_nightguard_mana_order",
        );
    }
    let es_chaos_cap = if build.scenario.chaos_no_double_es_loss {
        usable_es
    } else {
        usable_es * 0.5
    };
    let barrier = buffs
        .iter()
        .filter_map(|b| b.barrier(&snap).map(|(amount, _)| amount))
        .fold(0., f64::max);
    let (all_hits, elemental) = if v.flag(F::BarrierAllHits, none) {
        (barrier, 0.)
    } else {
        (0., barrier)
    };
    let (companion_slot, mut companion_redirect) =
        BuffInput::hit_share(buffs, skills.other_companions, mods, &snap, build, gate);
    let pools = pools::HitPools {
        life: life_before_hit,
        ward: snap.ward,
        guard: active_guard,
        nightguard: nightguard
            .as_ref()
            .filter(|_| !mana_conflict)
            .map_or(0., |p| p.available),
        es: [usable_es, es_chaos_cap],
        es_bypass,
        eternal_life,
        mana: max_mana.max(0.),
        mana_fraction: mom_frac,
        redirects: [
            companion_slot,
            shade_redirect(buffs, active_shade, mods, &snap, gate),
        ],
    };
    // Only the immediate hit benefits. The debt still drains life over four seconds.
    let capacity = |fraction| pools.capacity(fraction).map(|p| p + all_hits);
    let [full_pool, chaos_pool] = capacity(1. - delayed);

    use crate::rules::{ModTag::PerStat, StatRef::DeflectChance};
    let armour_for_elem = build.scenario.armour_applies_to_elem;
    if !armour_for_elem
        && deflect_chance.is_none()
        && v.entries(K::ArmourAppliesToElem, TM::ELEM)
            .flat_map(|e| &e.tags)
            .any(|tag| {
                matches!(
                    tag,
                    PerStat {
                        stat: DeflectChance,
                        ..
                    }
                )
            })
    {
        gate.unsupported
            .log0("scenario", "enemy_accuracy", "missing_enemy_accuracy");
    }
    let ratings = NON_PHYS.map(|dt| {
        let tags = TM::damage_ctx(dt);
        let full = dt == D::Chaos && v.flag(F::ArmourAppliesToChaos, none);
        let pct = if armour_for_elem && dt != D::Chaos {
            100.
        } else {
            v.eval(K::ArmourAppliesToElem, tags, 100. * f64::from(full))
                .max(0.)
        };
        let ev = v.eval(K::ChaosDrFromEvasion, tags, 0.).max(0.);
        (armour * pct / 100., evasion * ev / 100.)
    });
    let rating = |i: usize, scale| ratings[i].0 * scale + ratings[i].1;
    let enemy = mods.view(TargetSel::Enemy, &snap);
    let enemy_conv = enemy.conversions(none, false);
    let dealt = enemy.mult(K::Damage, none).max(0.) * crit;
    let mut shifts = None;
    for to in D::ALL {
        let key = K::TakenAs(to);
        if mods.contains(key) {
            let matrix = shifts.get_or_insert([[0.; 5]; 5]);
            for from in D::ALL {
                matrix[from.idx()][to.idx()] = v.base(key, TM::damage_ctx(from));
            }
        }
    }
    let incoming = |base: [f64; 5]| {
        let hit = enemy_conv
            .as_ref()
            .map_or(base, |t| super::hit::apply_conversion_and_gain(base, t))
            .map(|amount| amount * dealt);
        shifts
            .as_ref()
            .map_or(hit, |s| super::hit::redistribute(hit, s, false))
    };
    let es_phys_armour = v.eval(K::PhysArmourBonus, none, 0.).max(0.);
    let phys_arm = if armour_for_elem {
        0.0
    } else {
        (armour_raw + es_phys_armour) * defend
    };
    let (limit, _, small_hit, ..) = v.agg(K::SmallHitTaken, none);
    let cutoff = if limit > 0. {
        max_life * limit / 100.
    } else {
        f64::INFINITY
    };
    let split_hit = |dmg: [f64; 5], scale: f64, res: [f64; 4]| {
        let phys = physical.taken(phys_arm * scale, dmg[0]);
        let other: [f64; 4] = std::array::from_fn(|i| {
            let raw = dmg[i + 1];
            let pr = raw * (1. - res[i] / 100.).max(0.);
            Reduction::ARMOUR.taken(rating(i, scale), pr)
        });
        // The entire hit qualifies together, after mitigation and before damage taken modifiers.
        let mult = if phys + other.iter().sum::<f64>() <= cutoff {
            small_hit
        } else {
            1.
        };
        // A flat adjustment applies to its own post-mitigation channel before multipliers.
        std::array::from_fn::<_, 5, _>(|i| {
            let (flat, factor) = taken[i];
            let amount = if i == 0 { phys } else { other[i - 1] };
            if dmg[i] > 0. {
                (amount + flat).max(0.) * factor * mult
            } else {
                0.
            }
        })
    };
    let drain_ratio = |hit: [f64; 5], [full, chaos]: [f64; 2]| {
        let cost = |amount: f64, pool: f64| {
            if amount <= 0. {
                0.
            } else if pool > 0. {
                amount / pool
            } else {
                f64::INFINITY
            }
        };
        let chaos_drain = cost(hit[4], chaos);
        let total = cost(hit[..4].iter().sum(), full) + chaos_drain;
        if elemental == 0. {
            return total;
        }
        // A shared barrier can extend the whole hit budget, but cannot protect
        // against the physical and chaos portion even when some capacity remains.
        let bypass = cost(hit[0], full) + chaos_drain;
        let barrier_drain = cost(hit[..4].iter().sum(), full + elemental)
            + if full > 0. {
                chaos_drain * full / (full + elemental)
            } else {
                0.
            };
        bypass.max(barrier_drain)
    };
    let max_hits = D::ALL.map(|dt| {
        let mut unit = [0.; 5];
        unit[dt.idx()] = 1.;
        let damage = incoming(unit);
        // Keep the closed form for pure hits. A mixed hit must settle all channels together.
        let mut types = D::ALL.into_iter().filter(|d| damage[d.idx()] > 0.);
        let dt = types.next().unwrap_or(dt);
        if small_hit == 1. && types.next().is_none() {
            let i = dt.idx();
            let (flat, factor) = taken[i];
            let pool = match dt {
                D::Chaos => chaos_pool,
                D::Physical => full_pool,
                _ => full_pool + elemental,
            };
            let budget = pool / factor - flat;
            let hit = if i == 0 {
                physical.max_hit(budget, phys_arm)
            } else {
                let j = i - 1;
                Reduction::ARMOUR.max_hit(budget, rating(j, 1.))
                    / (1. - max_hit_res[j] / 100.).max(1e-9)
            };
            return hit / damage[i].max(1e-9);
        }
        let drain = |h: f64| {
            drain_ratio(
                split_hit(damage.map(|v| v * h), 1., max_hit_res),
                [full_pool, chaos_pool],
            )
        };
        let (mut lo, mut hi) = (0., full_pool.max(1.));
        while hi.is_finite() && drain(hi) < 1. {
            hi *= 2.;
        }
        if hi.is_finite() {
            for _ in 0..50 {
                let m = (lo + hi) * 0.5;
                *(if drain(m) >= 1. { &mut hi } else { &mut lo }) = m;
            }
        }
        hi
    });
    let worst_max_hit = max_hits.into_iter().fold(f64::INFINITY, f64::min);

    let (chaos_es_absorbed, chaos_life_taken, debt) =
        if has_ci || build.scenario.incoming_chaos_hit <= 0.0 {
            (0.0, 0.0, 0.0)
        } else {
            pools.chaos_hit(
                (build.scenario.incoming_chaos_hit - all_hits).max(0.),
                delayed,
            )
        };

    let as_mult = if snap.has_cond(ConditionKey::ArcaneSurge) {
        1.0 + 0.20 * v.mult(K::BuffEffect, TM::ARCANE_SURGE)
    } else {
        1.0
    };
    let as_to_life = v.flag(F::ArcaneSurgeToLifeRegen, none);
    let life_as_mult = if as_to_life { as_mult } else { 1.0 };
    let mana_as_mult = if as_to_life { 1.0 } else { as_mult };
    let regen_pct = v.eval(K::LifeRegenPct, none, if ground { 5. } else { 0. });
    let pct_life_regen = max_life * (regen_pct / 100.);
    let base_life_regen = v.base(K::LifeRegen, none) + pct_life_regen;
    let raw_net_life = v.eval(K::LifeRegen, none, pct_life_regen)
        * life_as_mult
        * v.mult(K::RecoveryRate, TM::LIFE)
        - v.base(K::ResourceLoss, TM::LIFE).max(0.)
        - uses.life_loss;
    let net_life_per_second = if eternal_life { 0.0 } else { raw_net_life };
    let base_mr = if v.flag(F::NoInherentManaRegen, none) {
        0.0
    } else {
        max_mana * INHERENT_MANA_REGEN_FRAC_PS
    };
    let mom_m = if has_mom { 0.5 } else { 1.0 };
    let mana_rec_rate = v.mult(K::RecoveryRate, TM::MANA);
    let recovery = v.eval(K::ManaRegen, none, base_mr) * mom_m * mana_as_mult * mana_rec_rate;
    let mana_regen = (recovery - v.base(K::ResourceLoss, TM::MANA).max(0.)).max(0.);
    let ward_regen = v.eval(
        K::WardRegen,
        none,
        max_ward * snap.constants.base_ward_regeneration_percent_per_minute / 6000.,
    ) + if v.flag(F::ManaRegenAlsoWard, none) {
        recovery
    } else {
        0.
    };

    let block_cap = v
        .eval(K::MaxBlock, none, INHERENT_BLOCK_CHANCE_MAX)
        .clamp(0., 75.);
    let raw_block = v
        .eval(K::BlockChance, none, build.base_block_chance)
        .clamp(0.0, block_cap);
    let block_chance = reroll(raw_block, v.base(K::BlockChanceLuck, none));
    let block_dmg_taken = (v.eval(K::BlockDamageTakenPct, none, 0.) / 100.).clamp(0., 1.);
    let prevented = D::ALL.map(|dt| {
        let tags = incoming_tags | TM::damage_ctx(dt);
        (40. + v.base(K::DeflectedDamagePct, tags)).clamp(0., 90.) / 100.
    });
    snap.base_life_regen = base_life_regen;
    snap.block_chance = block_chance;
    snap.lightning_resist = raw_lit_res;
    let expected_split = |dmg: [f64; 5], scale: f64| {
        let mut out = split_hit(dmg, scale, resists);
        if res90_chance > 0. {
            let capped = split_hit(dmg, scale, res90);
            for (value, alt) in out.iter_mut().zip(capped) {
                *value += (alt - *value) * res90_chance;
            }
        }
        out
    };
    let hit = build.scenario.enemy_hit().map(|dmg| {
        let incoming = incoming(dmg);
        let mut hit = expected_split(incoming, 1.);
        // Average post-mitigation hits. Max-hit remains a guaranteed threshold.
        if double > 0. && defend > 0. && defend < 2. {
            let second = expected_split(incoming, 2. / defend);
            for (value, higher) in hit.iter_mut().zip(second) {
                *value += (higher - *value) * double;
            }
        }
        (dmg, hit)
    });
    let after_barrier = hit.map(|(_, damage)| {
        let total = damage.iter().sum::<f64>();
        (total - all_hits - elemental.min(damage[1..4].iter().sum())).max(0.)
    });
    if let Some(redirect) = &mut companion_redirect
        && let Some(amount) = after_barrier.filter(|_| pools.redirects[0].0 > 0.)
    {
        redirect.hit_taken = Some(pools.redirect_slot(0, amount));
    }
    if let Some(amount) = after_barrier.filter(|_| pools.redirects[1].0 > 0.) {
        snap.skill_use
            .insert("shade_hit_taken".into(), pools.redirect_slot(1, amount));
    }
    let ehp = hit.and_then(|(dmg, mut hit)| {
        let chance = deflect_chance? / 100.;
        for (value, reduction) in hit.iter_mut().zip(prevented) {
            *value *= 1. - chance * reduction;
        }
        let drain = drain_ratio(hit, capacity(1.));
        let eff_block = (block_chance / 100.0) * (1.0 - block_dmg_taken);
        let hp = ((1.0 - evade_chance? / 100.0) * (1.0 - eff_block)).max(1e-9);
        Some(if drain == 0.0 {
            f64::INFINITY
        } else {
            (dmg.iter().sum::<f64>() / drain) / hp
        })
    });

    if let Some(pool) = nightguard {
        let row = &mut snap.skill_use;
        row.insert("max_nightguard".into(), pool.maximum);
        row.insert("nightguard_before_hit".into(), pool.available);
        row.insert("nightguard_reservation_seconds".into(), Nightguard::SECONDS);
        if let Some(amount) = after_barrier
            && !mana_conflict
        {
            row.insert("nightguard_reserved_by_hit".into(), pools.reserve(amount));
        }
    }
    let vu = mods.view(TargetSel::Player, &snap);
    let base_speed = if vu.flag(F::IgnoreArmourMovementPenalties, none) {
        100.
    } else {
        (100. + f64::from(build.armour_movement_bp) / 100.).max(0.)
    };
    let (movement, sprint_bonus) = if snap.has_cond(ConditionKey::Sprinting) {
        (TM::SPRINT, if has_us { 25. } else { 50. })
    } else {
        (none, 0.)
    };
    let movement_speed = base_speed * vu.mult_with_inc(K::MovementSpeed, movement, sprint_bonus);
    let es_delay_speed = (1.0 - vu.inc(K::EsRechargeDelay, none) / 100.0).max(0.1);
    let es_recharge_delay =
        if snap.has_cond(ConditionKey::CharmActive) && vu.flag(F::CharmStartsEsRecharge, none) {
            0.0
        } else {
            (4.0 - vu.base(K::EsRechargeDelay, none)).max(0.) / es_delay_speed
        };
    let extra = |pool: f64, key| pool * vu.eval(key, none, 0.).max(0.) / 100.;
    let stun_base = threshold_life + extra(snap.equipped_armour, K::ArmourToStunThreshold);
    let stun_threshold = vu.eval(K::StunThreshold, none, stun_base).max(0.);
    // PlayerAilmentThresholdLifeFactor applies only to life, before other grants.
    let ailment_base = threshold_life * 0.5 + extra(evasion, K::EvasionToAilmentThreshold);
    let ailment_threshold = vu.eval(K::AilmentThreshold, none, ailment_base).max(0.);
    let freeze_threshold = vu
        .eval(K::FreezeThreshold, TM::FREEZE, ailment_threshold)
        .max(0.0);
    let es_regen = (evasion * vu.eval(K::EsRegenFromEvasion, TM::ES, 0.) / 100.).max(0.)
        + if vu.flag(F::ZealotsOath, none) {
            net_life_per_second.max(0.)
        } else {
            0.0
        };
    let remnant_effect_mult = 100.0 * vu.mult(K::RemnantEffect, none);
    let mana_remnant_gain =
        vu.eval(K::ManaRemnantGain, TM::MANA, 0.0).max(0.0) * (remnant_effect_mult / 100.0);
    let ward_gain = |key| snap.ward_recovery(vu.base(key, TM::WARD));
    for (name, value) in [
        ("delayed_life_loss_pct", delayed * 100.),
        ("chaos_hit_life_loss_per_second", debt / 4.),
        ("ward_before_hit", snap.ward),
        ("ward_per_second", snap.ward_recovery(ward_regen) - drain),
        ("ward_on_block", ward_gain(K::BlockRecovery)),
        ("guard_duration_seconds", vu.base(K::GuardDuration, none)),
        (
            "ward_on_charm_use",
            if vu.flag(F::CannotUseCharms, none) {
                0.
            } else {
                ward_gain(K::CharmRecovery)
            },
        ),
        ("resist_90_hit_chance_pct", res90_chance * 100.),
        (
            "max_darkness",
            if mods.contains(K::Darkness)
                || mods.contains(K::DarknessRegen)
                || mods.contains(K::DarknessConsumed)
            {
                vu.eval(K::Darkness, none, 30.)
            } else {
                0.
            },
        ),
        ("darkness_per_second", vu.eval(K::DarknessRegen, none, 0.)),
        (
            "darkness_consumed_mult",
            if mods.contains(K::DarknessConsumed) {
                100. * vu.mult(K::DarknessConsumed, none)
            } else {
                0.
            },
        ),
    ] {
        if value != 0. || max_ward > 0. && name == "ward_before_hit" {
            snap.skill_use.insert(name.into(), value);
        }
    }
    (
        Survival {
            max_life,
            life_before_hit,
            max_mana,
            max_es,
            armour,
            evasion,
            resists,
            max_hits,
            worst_max_hit,
            net_life_per_second,
            mana_regen,
            evade_chance,
            deflection_rating,
            deflect_chance,
            block_chance,
            ehp,
            companion_redirect,
            chaos_es_absorbed,
            chaos_life_taken,
            spirit,
            movement_speed,
            es_recharge_delay,
            stun_threshold,
            ailment_threshold,
            max_ward,
            guard_pool,
            es_regen,
            freeze_threshold,
            curse_effect_on_self,
            remnant_effect_mult,
            mana_remnant_gain,
        },
        snap,
        uses.reports,
    )
}
