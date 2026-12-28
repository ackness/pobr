//! Stage 2 survival & defence calculations (runs BEFORE offence so `StatSnapshot` feeds
//! `PerStat` / `InvPerStat` / `StatThresh` offence & exposure scaling in one immutable pass).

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
    pub block_chance: f64,
    pub ehp: Option<f64>,
    pub companion_hit_taken: Option<f64>,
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

fn phys_dr_with_overwhelm(armour: f64, hit: f64, base_pdr_pct: f64, ovw_pct: f64) -> f64 {
    let adr = super::hit::phys_pdr(armour, hit);
    let capped = ((base_pdr_pct / 100.0).clamp(0.0, PDR_CAP) + adr).clamp(0.0, PDR_CAP);
    (capped - (ovw_pct / 100.0).clamp(0.0, 1.0)).max(0.0)
}

fn solve_armoured_max_hit(pool: f64, arm: f64, bp_pct: f64, ovw_pct: f64, dt_mult: f64) -> f64 {
    if pool <= 0.0 {
        return 0.0;
    }
    let bp = (bp_pct / 100.0).clamp(0.0, PDR_CAP);
    let ovw = (ovw_pct / 100.0).clamp(0.0, 1.0);
    let pe = pool / dt_mult.max(1e-9);
    if arm <= 0.0 {
        return pe / (1.0 - (bp - ovw).max(0.0));
    }
    let cap_dr = (PDR_CAP - ovw).max(0.0);
    if cap_dr <= 0.0 {
        return pe;
    }
    let h_cap = pe / (1.0 - cap_dr);
    if bp + arm / (arm + 10.0 * h_cap) >= PDR_CAP {
        return h_cap;
    }
    if ovw > bp && bp + arm / (arm + 10.0 * pe) <= ovw {
        return pe;
    }
    let c = (1.0 - bp + ovw).max(1e-9);
    let (qa, qb, qc) = (10.0 * c, arm * (c - 1.0) - 10.0 * pe, -arm * pe);
    ((-qb + (qb * qb - 4.0 * qa * qc).max(0.0).sqrt()) / (2.0 * qa)).max(0.0)
}

fn compute_evade_chance(evasion: f64, enemy_accuracy: Option<f64>) -> Option<f64> {
    if evasion <= 0.0 {
        return Some(0.0);
    }
    let acc = enemy_accuracy.filter(|a| a.is_finite() && *a >= 0.0)?;
    let hit = if acc == 0.0 {
        0.05
    } else {
        (1.0 - 0.95 * evasion / (evasion + 4.0 * acc)).clamp(0.05, 1.0)
    };
    Some(((1.0 - hit) * 100.0).clamp(0.0, 95.0))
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

pub(super) fn evaluate_survival(
    build: &BuildSpec,
    actors: &ActorInputs,
    mut snap: StatSnapshot,
    mut items: Vec<flasks::Equipped<'_>>,
    buffs: &[BuffInput],
    gate: &mut crate::CoverageGate,
) -> (Survival, StatSnapshot, Vec<FlaskReport>) {
    use {DamageType as D, FlagId as F, ModKey as K, TagMask as TM};
    let mods = &actors.mods;
    snap.settle_stacks(mods);
    let mut defs = [[0.0_f64; 3]; 6];
    let mut lowest = None;
    for crate::ArmourOverride(s, id, v, ..) in &build.item_armour_overrides {
        let k = match s {
            SlotKind::Armour if id.contains("/BodyArmours/") => 0,
            SlotKind::Armour if id.contains("/Helmets/") => 1,
            SlotKind::Shield | SlotKind::WeaponOff if id.contains("/Shields/") => 2,
            SlotKind::WeaponOff if id.contains("/Foci/") || id.contains("/Focii/") => 3,
            SlotKind::Armour if id.contains("/Boots/") => 4,
            SlotKind::Armour if id.contains("/Gloves/") => 5,
            _ => continue,
        };
        (0..3).for_each(|i| defs[k][i] += v[i]);
        snap.equipped_armour += v[0];
        snap.equipped_evasion += v[1];
        let [ev, es] = lowest.get_or_insert([v[1], v[2]]);
        *ev = ev.min(v[1]);
        *es = es.min(v[2]);
    }
    // Missing slots don't participate, but an empty loadout grants neither bonus.
    [snap.lowest_item_evasion, snap.lowest_item_es] = lowest.unwrap_or_default();
    let [b, h, sh, f, bt, gl] = defs;
    (
        snap.body_armour,
        snap.body_evasion,
        snap.body_es,
        snap.helmet_armour,
        snap.helmet_evasion,
        snap.helmet_es,
        snap.boots_armour,
        snap.boots_evasion,
        snap.boots_es,
        snap.gloves_armour,
    ) = (
        b[0], b[1], b[2], h[0], h[1], h[2], bt[0], bt[1], bt[2], gl[0],
    );
    (snap.shield_armour, snap.shield_evasion, snap.focus_es) = (sh[0], sh[1], f[2]);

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
    let (all_ll, flk_alw, ci_flag, fm_ll) = {
        let vf = mods.view(TargetSel::Player, &snap);
        (
            vf.flag(F::AlwaysLowLife, none),
            vf.flag(F::FlaskAlwaysActive, none),
            vf.flag(F::ChaosInoculation, none),
            vf.flag(F::FullManaOnLowMana, none),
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
    if ci_flag {
        snap.conditions.insert(ConditionKey::OnFullLife);
    }
    if mods
        .view(TargetSel::Player, &snap)
        .flag(F::GrantOnslaught, none)
    {
        snap.conditions.insert(ConditionKey::Onslaught);
    }
    let v = mods.view(TargetSel::Player, &snap);
    let ground = v.flag(F::ConsecratedGround, none);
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
    settle_enemy(&mut snap, mods, build.can_hit());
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
    let (cls_str, cls_dex, cls_int) = class_base_attributes(&build.class_name);
    let all_attr = v0.eval(K::AllAttributes, none, 0.0);
    (snap.strength, snap.dexterity, snap.intelligence) = (
        v0.eval(K::Strength, none, cls_str + all_attr),
        v0.eval(K::Dexterity, none, cls_dex + all_attr),
        v0.eval(K::Intelligence, none, cls_int + all_attr),
    );
    snap.indomitable_will = has_iw;

    let v1 = mods.view(TargetSel::Player, &snap);
    let (life_base, life_inc, life_more, _) = v1.agg(K::Life, none);
    let life_to_es_frac = (v1.eval(K::LifeToEsPct, none, 0.0) / 100.0).clamp(0.0, 1.0);
    let life_per_str = if has_gb { 1.0 } else { 2.0 };
    let total_base_life =
        (snap.max_life + snap.strength.max(0.0) * life_per_str + life_base).max(0.0);
    let conv_life = if !has_ci {
        total_base_life * life_to_es_frac
    } else {
        0.0
    };
    let mut max_life = if has_ci {
        1.0
    } else {
        ((total_base_life - conv_life) * (1.0 + life_inc / 100.0) * life_more).max(1.0)
    };
    let life_to_armour_rate = v1.eval(K::LifeToArmourPerChaosRes, none, 0.0).max(0.0);
    let mut extra_base_armour = 0.0_f64;
    if !has_ci && life_to_armour_rate > 0.0 {
        let ch_ctx = TM::damage_ctx(D::Chaos);
        let mut ch_res = v1.eval(K::Resist, ch_ctx, 0.0);
        if v1.flag(F::ChaosResistDoubled, none) {
            ch_res *= 2.0;
        }
        ch_res = ch_res.min((75.0 + v1.eval(K::MaxResist, ch_ctx, 0.0)).clamp(0.0, 90.0));
        let frac = (life_to_armour_rate * ch_res.max(0.0) / 100.0).clamp(0.0, 0.99);
        let converted = max_life * frac;
        max_life = (max_life - converted).max(1.0);
        extra_base_armour = converted * 2.0;
    }
    snap.max_life = max_life;
    let reserved = if has_ci {
        0.
    } else {
        mods.view(TargetSel::Player, &snap)
            .reserved_life(&build.life_reservations)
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
    let missing = unreserved * snap.var(crate::ScenarioVar::MissingLifePct) / 100.;
    if unreserved - missing <= max_life * 0.35 {
        snap.conditions.insert(ConditionKey::OnLowLife);
    }

    let slot_bonus = |sk, k, idx: usize, s: &StatSnapshot| {
        let v = mods.view(TargetSel::Player, s);
        [
            (b[idx], TM::BODY_ARMOUR),
            (h[idx], TM::HELMET),
            (sh[idx], TM::SHIELD),
            (f[idx], TM::FOCUS),
        ]
        .into_iter()
        .filter(|&(base, _)| base > 0.0)
        .map(|(base, m)| base * v.eval(sk, m, 0.0) / 100.0)
        .sum::<f64>()
            * v.more(k, none)
    };
    let eff_base_es = build.base_es + conv_life;
    let v2 = mods.view(TargetSel::Player, &snap);
    let (max_es, eb_mana) = if has_eb {
        (0.0, (eff_base_es + v2.base(K::EnergyShield, none)).max(0.0))
    } else {
        let raw = v2.eval(K::EnergyShield, none, eff_base_es)
            + slot_bonus(K::SlotEsPct, K::EnergyShield, 2, &snap);
        (raw.max(0.0), 0.0)
    };
    snap.max_es = max_es;
    let base_mana = snap.max_mana + snap.intelligence.max(0.0) * 2.0 + eb_mana;
    let max_mana = if has_bm {
        0.0
    } else {
        mods.view(TargetSel::Player, &snap)
            .eval(K::Mana, none, base_mana)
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
    if p.flag(F::GrantArcaneSurge, none)
        || on_crit == 1.
            && snap.has_cond(ConditionKey::Within(
                crate::ScenarioVar::SecondsSinceCrit,
                8,
            ))
        || (max_mana > 0.
            && (p.flag(F::GrantArcaneSurge, TM::MANA)
                || (spent > 0.
                    && snap.within(crate::ScenarioVar::SecondsSinceSpendingMaxMana, 8.))))
    {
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
    let (arm_b, eva_b) = (
        slot_bonus(K::SlotArmourPct, K::Armour, 0, &snap),
        slot_bonus(K::SlotEvasionPct, K::Evasion, 1, &snap),
    );
    let v_def = mods.view(TargetSel::Player, &snap);
    extra_base_armour += buffs
        .iter()
        .filter_map(|b| b.barkskin_armour(&snap))
        .fold(0., f64::max);
    let base_arm_total = build.base_armour + extra_base_armour;
    let (armour_raw, evasion) = if has_ir {
        let ir = base_arm_total + (build.base_evasion + v_def.base(K::Evasion, none)).max(0.0);
        ((v_def.eval(K::Armour, none, ir) + arm_b).max(0.0), 0.0)
    } else {
        (
            (v_def.eval(K::Armour, none, base_arm_total) + arm_b).max(0.0),
            (v_def.eval(K::Evasion, none, build.base_evasion) + eva_b).max(0.0),
        )
    };
    let double = if v_def.flag(F::DefendWithDoubleArmour, none) {
        1.
    } else {
        (v_def.base(K::DoubleArmourChance, none) / 100.).clamp(0., 1.)
    };
    let defend = v_def.agg(K::ArmourDefendPct, none).3.unwrap_or(100.);
    let armour = armour_raw * (defend.max(0.) / 100.) * if double == 1. { 2. } else { 1. };
    (snap.armour, snap.evasion) = (armour, evasion);

    // Upfront costs depend on settled pools and feed both flasks and hit damage.
    if let Some(costs) = &build.skill_costs {
        let ctx = super::build_skill_ctx(build, build.weapons.first().map(|w| w.slot));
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
    }
    let v = mods.view(TargetSel::Player, &snap);
    let body_ward = ((snap.body_armour + snap.body_evasion) / 5.0).floor()
        * v.base(K::WardFromBodyDef, TM::BODY_ARMOUR).max(0.0)
        + (snap.body_es / 5.0).floor() * v.base(K::WardFromBodyDef, TM::ES).max(0.0);
    let max_ward = v
        .eval(K::Ward, none, build.base_ward + body_ward)
        .max(0.0)
        .floor();
    let missing_ward = snap.var(crate::ScenarioVar::MissingWardPct);
    let ward = max_ward * (1. - missing_ward / 100.);
    let drain = if ward > 0. {
        v.base(K::WardDrain, none).max(0.)
    } else {
        0.
    };
    snap.ward = ward;
    // A depleted Leyline dissipates. The ward drain is a loss, not a skill cost.
    snap.set_condition(ConditionKey::OnLeyline, drain > 0.);
    if missing_ward > 0. && max_ward > 0. {
        snap.conditions.insert(ConditionKey::WhileMissingWard);
    }
    let mut uses = flasks::Uses::default();
    let v = mods.view(TargetSel::Player, &snap);
    for item in items {
        item.settle(v, &snap, gate, &mut uses);
    }
    uses.trigger_charms(v, build.scenario.charm_event, gate);
    uses.reports.sort_unstable_by_key(|f| f.base_index);
    snap.gain_all_as[D::Physical.idx()] = uses.bloodwell;
    let v = mods.view(TargetSel::Player, &snap);
    const NON_PHYS: [D; 4] = [D::Fire, D::Cold, D::Lightning, D::Chaos];
    let penalty = build.scenario.base_resistance_penalty;
    let no_lit_res = v.flag(F::NoLightningResForLightning, none);
    let mut resists = NON_PHYS.map(|dt| {
        if dt == D::Chaos && has_ci {
            return 100.0;
        }
        let ctx = TM::damage_ctx(dt);
        let mut r = v.eval(K::Resist, ctx, if dt != D::Chaos { penalty } else { 0.0 });
        if dt == D::Chaos && despair {
            // Unlevelled Despair lowers chaos resistance by 30 percentage points.
            r -= (0.30 * curse_effect_on_self).floor();
        }
        if dt == D::Chaos && v.flag(F::ChaosResistDoubled, none) {
            r *= 2.0;
        }
        r.min((75.0 + v.eval(K::MaxResist, ctx, 0.0)).clamp(0.0, 90.0))
    });
    let raw_lit_res = resists[2];
    if no_lit_res {
        resists[2] = 0.0;
    }

    let [dt_mult, fire, cold, lightning, chaos] =
        D::ALL.map(|dt| v.incoming_mult(TM::damage_ctx(dt)).max(1e-9));
    let elem_taken = [fire, cold, lightning, chaos];
    let flat_phys_taken = v.base(K::DamageTaken, TM::PHYS);
    let base_pdr = v.eval(K::PhysDamageReduction, none, 0.0);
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
    let es_bypass = (v.eval(K::EsBypassPct, none, 0.0) / 100.0).clamp(0.0, 1.0);
    let eff_es = max_es * (1.0 - es_bypass);
    let guard_pool = v.eval(K::GuardPool, none, 0.0).max(uses.guard);
    let active_guard = if snap.has_cond(ConditionKey::GuardActive) {
        guard_pool
    } else {
        uses.guard
    };
    let (share, available) = BuffInput::hit_share(buffs, mods, &snap, gate);
    let redirect = |hit: f64| (hit * share).min(available);
    let es_chaos_cap = if build.scenario.chaos_no_double_es_loss {
        eff_es
    } else {
        eff_es * 0.5
    };
    let pools = |immediate: f64| {
        // Ward absorbs only lethal hit damage, after life-loss prevention.
        let protected = (life_before_hit + snap.ward) / immediate;
        let mana = if mom_frac >= 1. {
            max_mana.max(0.)
        } else {
            (protected * mom_frac / (1. - mom_frac)).min(max_mana.max(0.))
        };
        [eff_es, es_chaos_cap].map(|es| {
            let own = (protected + es + mana + active_guard).max(0.);
            own + redirect(own / (1. - share))
        })
    };
    // Only the immediate hit benefits. The debt still drains life over four seconds.
    let [full_pool, chaos_pool] = pools(1. - delayed);

    let armour_for_elem = build.scenario.armour_applies_to_elem;
    let low_res_cnt = resists[..3].iter().filter(|&&r| r < 50.0).count() as f64;
    let per_low_res_pct = v.eval(K::ArmourToElemPerLowRes, none, 0.0).max(0.0) * low_res_cnt;
    let from_evasion = NON_PHYS.map(|dt| {
        evasion
            * v.eval(K::ChaosDrFromEvasion, TM::damage_ctx(dt), 0.)
                .max(0.)
            / 100.
    });
    let from_armour = NON_PHYS.map(|dt| {
        let pct = if dt == D::Chaos {
            if v.flag(F::ArmourAppliesToChaos, none) {
                100.
            } else {
                0.
            }
        } else if armour_for_elem {
            100.
        } else {
            v.eval(K::ArmourAppliesToElem, TM::damage_ctx(dt), 0.)
                .max(0.)
                + per_low_res_pct
        };
        armour * pct / 100.
    });
    let enemy = mods.view(TargetSel::Enemy, &snap);
    let enemy_conv = enemy.conversions(none, false);
    let dealt = enemy.mult(K::Damage, none).max(0.);
    let incoming = |base: [f64; 5]| {
        enemy_conv
            .as_ref()
            .map_or(base, |t| super::hit::apply_conversion_and_gain(base, t))
            .map(|amount| amount * dealt)
    };
    let mut phys_shift =
        NON_PHYS.map(|dt| (v.eval(K::PhysTakenAs, TM::element_req(dt), 0.0) / 100.0).max(0.0));
    let shift_sum: f64 = phys_shift.iter().sum();
    if shift_sum > 1.0 {
        phys_shift.iter_mut().for_each(|s| *s /= shift_sum);
    }
    let phys_rem = (1.0 - shift_sum.min(1.0)).max(0.0);
    let phys_arm = if armour_for_elem { 0.0 } else { armour };
    let ovw = build.scenario.enemy_phys_overwhelm;
    let (limit, _, small_hit, _) = v.agg(K::SmallHitTaken, none);
    let cutoff = if limit > 0. {
        max_life * limit / 100.
    } else {
        f64::INFINITY
    };
    let split_hit = |dmg: [f64; 5], scale: f64| {
        let p = dmg[0] * phys_rem;
        let phys = p * (1. - phys_dr_with_overwhelm(phys_arm * scale, p, base_pdr, ovw));
        let other: [f64; 4] = std::array::from_fn(|i| {
            let raw = dmg[i + 1] + dmg[0] * phys_shift[i];
            let pr = raw * (1. - resists[i] / 100.).max(0.);
            let a = scale * from_armour[i] + from_evasion[i];
            pr * (1. - phys_dr_with_overwhelm(a, pr, 0., 0.))
        });
        // The entire hit qualifies together, after mitigation and before damage taken modifiers.
        let mult = if phys + other.iter().sum::<f64>() <= cutoff {
            small_hit
        } else {
            1.
        };
        let pm = if p > 0. {
            (phys * dt_mult + flat_phys_taken).max(0.)
        } else {
            0.
        };
        let em: f64 = (0..3).map(|i| other[i] * elem_taken[i]).sum();
        ((pm + em) * mult, other[3] * elem_taken[3] * mult)
    };
    let drain_ratio = |t: f64, p: f64| {
        if t <= 0.0 {
            0.0
        } else if p > 0.0 {
            t / p
        } else {
            f64::INFINITY
        }
    };
    let max_hits = D::ALL.map(|dt| {
        let i = dt.idx();
        let mut unit = [0.; 5];
        unit[i] = 1.;
        let damage = incoming(unit);
        // Keep the closed form for pure hits. A mixed hit must settle all channels together.
        if small_hit == 1.
            && (i != 0 || shift_sum == 0.)
            && damage.iter().enumerate().all(|(j, &v)| i == j || v == 0.)
        {
            if i == 0 {
                return solve_armoured_max_hit(
                    (full_pool - flat_phys_taken).max(0.),
                    phys_arm,
                    base_pdr,
                    ovw,
                    dt_mult,
                ) / damage[i].max(1e-9);
            }
            let pool = if dt == D::Chaos {
                chaos_pool
            } else {
                full_pool
            };
            let j = i - 1;
            let rt = (1. - resists[j] / 100.).max(1e-9);
            let arm = from_armour[j] + from_evasion[j];
            return solve_armoured_max_hit(pool, arm, 0., 0., elem_taken[j])
                / (rt * damage[i].max(1e-9));
        }
        let drain = |h: f64| {
            let (nc, ch) = split_hit(damage.map(|v| v * h), 1.);
            drain_ratio(nc, full_pool) + drain_ratio(ch, chaos_pool)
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
            let raw = build.scenario.incoming_chaos_hit;
            let inc_ch = raw - redirect(raw);
            let absorbed = inc_ch.min(es_chaos_cap);
            let after_es = (inc_ch - absorbed).max(0.0);
            let mana_taken = (after_es * mom_frac).min(max_mana.max(0.0));
            let life = (after_es - mana_taken).max(0.);
            let loss = life * (1. - delayed);
            let protected = if loss >= life_before_hit {
                (loss - (life_before_hit - 1.).max(0.)).min(snap.ward)
            } else {
                0.
            };
            (absorbed, loss - protected, life * delayed)
        };

    let rage_degen_pct = v.eval(K::RageLifeDegenPct, none, 0.0).max(0.0);
    let cur_rage = snap.var(crate::rules::ScenarioVar::Rage).max(0.0);
    let as_mult = if snap.has_cond(ConditionKey::ArcaneSurge) {
        1.0 + 0.20 * v.mult(K::BuffEffect, TM::ARCANE_SURGE)
    } else {
        1.0
    };
    let as_to_life = v.flag(F::ArcaneSurgeToLifeRegen, none);
    let life_as_mult = if as_to_life { as_mult } else { 1.0 };
    let mana_as_mult = if as_to_life { 1.0 } else { as_mult };
    let regen_pct = v.eval(K::LifeRegenPct, none, if ground { 5. } else { 0. });
    let net_life_per_second = (v.eval(K::LifeRegen, none, 0.0)
        + max_life * (regen_pct / 100.0) * v.mult(K::LifeRegen, none))
        * life_as_mult
        * v.mult(K::RecoveryRate, TM::LIFE)
        - max_life * (rage_degen_pct * cur_rage / 100.0)
        - uses.life_loss;
    let base_mr = if v.flag(F::NoInherentManaRegen, none) {
        0.0
    } else {
        max_mana * INHERENT_MANA_REGEN_FRAC_PS
    };
    let mom_m = if has_mom { 0.5 } else { 1.0 };
    let mana_rec_rate = v.mult(K::RecoveryRate, TM::MANA);
    let mana_degen = max_mana * (v.eval(K::ManaDegenPct, none, 0.0).max(0.0) / 100.0);
    let recovery = v.eval(K::ManaRegen, none, base_mr) * mom_m * mana_as_mult * mana_rec_rate;
    let mana_regen = (recovery - mana_degen).max(0.);
    let ward_regen = v.eval(
        K::WardRegen,
        none,
        max_ward * snap.constants.base_ward_regeneration_percent_per_minute / 6000.,
    ) + if v.flag(F::ManaRegenAlsoWard, none) {
        recovery
    } else {
        0.
    };

    let mut eff_enemy_acc = snap.enemy_rating(build.scenario.enemy_accuracy);
    if v.flag(F::EnemyAccuracyFalloff, none) {
        eff_enemy_acc = eff_enemy_acc.map(|a| v.accuracy_at_range(a, 1.));
    }
    let evade_chance = if has_us {
        Some(0.0)
    } else {
        compute_evade_chance(evasion, eff_enemy_acc)
    };
    let (max_blk_base, _, _, max_blk_ov) = v.agg(K::MaxBlock, none);
    let block_cap = max_blk_ov
        .unwrap_or(INHERENT_BLOCK_CHANCE_MAX + max_blk_base)
        .clamp(0.0, 75.0);
    let raw_block = v
        .eval(K::BlockChance, none, build.base_block_chance)
        .clamp(0.0, block_cap);
    let blk_luck = v.base(K::BlockChanceLuck, none);
    let block_chance = if blk_luck > 0.0 {
        let p = raw_block / 100.0;
        (1.0 - (1.0 - p) * (1.0 - p)) * 100.0
    } else if blk_luck < 0.0 {
        let p = raw_block / 100.0;
        (p * p) * 100.0
    } else {
        raw_block
    };
    let deflect_ev_pct = v.eval(K::DeflectionFromEvasion, none, 0.0).max(0.0);
    let deflect_arm_pct = v.eval(K::DeflectionFromArmour, none, 0.0).max(0.0);
    let deflect_rating = evasion * deflect_ev_pct / 100.0 + armour * deflect_arm_pct / 100.0;
    let deflect_red = (0.40 + v.eval(K::DeflectedDamagePct, none, 0.0) / 100.0).clamp(0.0, 0.90);
    let block_dmg_taken = (v.eval(K::BlockDamageTakenPct, none, 0.0) / 100.0).clamp(0.0, 1.0);
    let deflect_mult = eff_enemy_acc
        .filter(|a| deflect_rating > 0.0 && a.is_finite() && *a >= 0.0)
        .map_or(1.0, |acc| {
            let p = if acc == 0.0 {
                1.0
            } else {
                (deflect_rating / (deflect_rating + 4.0 * acc)).clamp(0.0, 1.0)
            };
            let chance = if v.flag(F::LuckyDeflect, none) {
                1. - (1. - p).powi(2)
            } else {
                p
            };
            1.0 - chance * deflect_red
        });
    snap.block_chance = block_chance;
    snap.lightning_resist = raw_lit_res;
    let hit = build.scenario.enemy_hit().map(|dmg| {
        let incoming = incoming(dmg);
        let (mut nc, mut ch) = split_hit(incoming, 1.);
        // Average post-mitigation hits, not armour. Max-hit remains a guaranteed threshold.
        if double > 0. && double < 1. {
            let (nc2, ch2) = split_hit(incoming, 2.);
            nc += (nc2 - nc) * double;
            ch += (ch2 - ch) * double;
        }
        (dmg, (nc, ch))
    });
    let companion_hit_taken = hit
        .filter(|_| share > 0.)
        .map(|(_, (nc, ch))| redirect(nc + ch));
    let ehp = hit.and_then(|(dmg, (nc, ch))| {
        let [full_pool, chaos_pool] = pools(1.);
        let drain = (drain_ratio(nc, full_pool) + drain_ratio(ch, chaos_pool)) * deflect_mult;
        let eff_block = (block_chance / 100.0) * (1.0 - block_dmg_taken);
        let hp = ((1.0 - evade_chance? / 100.0) * (1.0 - eff_block)).max(1e-9);
        Some(if drain == 0.0 {
            f64::INFINITY
        } else {
            (dmg.iter().sum::<f64>() / drain) / hp
        })
    });

    let vu = mods.view(TargetSel::Player, &snap);
    let base_speed = if vu.flag(F::IgnoreArmourMovementPenalties, none) {
        100.
    } else {
        (100. + f64::from(build.armour_movement_bp) / 100.).max(0.)
    };
    let movement = if snap.has_cond(ConditionKey::Sprinting) {
        TM::SPRINT
    } else {
        none
    };
    let movement_speed = base_speed * vu.mult(K::MovementSpeed, movement);
    let es_delay_speed = (1.0 - vu.inc(K::EsRechargeDelay, none) / 100.0).max(0.1);
    let es_recharge_delay =
        if snap.has_cond(ConditionKey::CharmActive) && vu.flag(F::CharmStartsEsRecharge, none) {
            0.0
        } else {
            (4.0 - vu.base(K::EsRechargeDelay, none)).max(0.) / es_delay_speed
        };
    let arm_to_stun = armour * vu.eval(K::ArmourToStunThreshold, none, 0.0).max(0.0) / 100.0;
    let stun_threshold = vu
        .eval(K::StunThreshold, none, max_life + arm_to_stun)
        .max(0.0)
        * if has_us { 2.0 } else { 1.0 };
    let ev_to_ailment = evasion * vu.eval(K::EvasionToAilmentThreshold, none, 0.0).max(0.0) / 100.0;
    let ailment_threshold = vu
        .eval(K::AilmentThreshold, none, max_life + ev_to_ailment)
        .max(0.0);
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
        (
            "ward_on_charm_use",
            if vu.flag(F::CannotUseCharms, none) {
                0.
            } else {
                ward_gain(K::CharmRecovery)
            },
        ),
        (
            "max_darkness",
            if mods.contains(K::Darkness) {
                vu.eval(K::Darkness, none, 30.)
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
            block_chance,
            ehp,
            companion_hit_taken,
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

// A hit grants a debuff for subsequent events. Never assume a first hit has already landed.
fn settle_enemy(snap: &mut StatSnapshot, mods: &super::mod_store::ModStore, can_hit: bool) {
    use crate::{ConditionKey as C, FlagId as F, ModKey as K, ScenarioVar as V, TagMask as T};
    // Slowing a target's timers by 75% quadruples elapsed duration.
    snap.debuff_duration = mods
        .view(TargetSel::Enemy, snap)
        .mult(K::EnemyExpiry, T::NONE)
        .max(0.25)
        .recip();
    let p = mods.view(TargetSel::Player, snap);
    let limit = crate::resolve::curse_limit(
        p.base(K::CurseLimit, T::CURSE),
        p.flag(F::HexMaster, T::NONE),
    );
    if snap.has_cond(C::EnemyArmourBroken) {
        let types = [T::FIRE, T::COLD, T::LIGHTNING, T::CHAOS]
            .into_iter()
            .filter(|&t| p.flag(F::BrokenArmourHits, t))
            .fold(T::PHYS, T::union);
        let effect = p.mult(K::BrokenArmourEffect, T::NONE);
        let sunder = if snap.has_cond(C::EnemyArmourSundered) {
            p.base(K::BrokenArmourEffect, T::NONE).max(25.)
        } else {
            0.
        };
        snap.broken_hits = (types, (25. * effect).floor() + (sunder * effect).floor());
    }
    let p = mods.view(TargetSel::Player, snap);
    let collect = p.flag(F::CollectOnStealthBreak, T::NONE);
    let radius = super::area_radius(40., p.presence_area());
    let wasting = p.flag(F::WastingOnHit, T::NONE);
    let penalty = 50. * p.mult(K::BuffEffect, T::WASTING).max(0.);
    let wasting_time = 6. * snap.debuff_duration;
    let active = wasting && snap.within(V::SecondsSinceHitOnTarget, wasting_time);
    // Undistanced encounters use the in-Presence target. Distance overrides that assumption.
    snap.set_condition(
        C::EnemyInPresence,
        snap.enemy_distance.is_none_or(|d| d <= radius * 10.),
    );
    if active {
        snap.conditions.insert(C::EnemyWasting);
    }
    if snap.var(V::WitheredStacks) == 0.
        && mods
            .view(TargetSel::Player, snap)
            .flag(F::WitherOnEntry, T::NONE)
    {
        snap.vars.insert(V::WitheredStacks, 1.);
    }
    let p = mods.view(TargetSel::Player, snap);
    let blind = 4. * p.mult(K::BuffDuration, T::BLIND) * snap.debuff_duration;
    let hinder = if snap.has_cond(C::EnemyHindered) || p.flag(F::EnemyHindered, T::NONE) {
        30.
    } else {
        p.base(K::HinderMagnitude, T::NONE)
    } * p.mult(K::SlowPotency, T::HINDER)
        * super::enemy_debuff_mult(&snap.conditions);
    let guaranteed =
        |tag, seconds| can_hit && snap.after_hit(seconds) && p.chance_on_hit(T::NONE, tag) >= 1.;
    let exposure =
        p.flag(F::NearbyExposure, T::NONE) || guaranteed(T::EXPOSURE, 4. * snap.debuff_duration);
    let blind_clock = V::SecondsSinceBlindingTarget;
    for (state, granted) in [
        (
            C::EnemyBlinded,
            p.flag(F::EnemyBlinded, T::NONE)
                || snap.within(blind_clock, blind)
                || !snap.vars.contains_key(&blind_clock) && guaranteed(T::BLIND, blind),
        ),
        (
            C::EnemyDebilitated,
            guaranteed(T::DEBILITATE, snap.debuff_duration)
                || p.flag(F::WarcryDebilitate, T::NONE)
                    && snap.within(V::SecondsSinceWarcryHit, snap.debuff_duration),
        ),
        (C::EnemyLowLife, p.flag(F::EnemyCountsAsLowLife, T::NONE)),
        (C::EnemyHindered, hinder > 0.),
        (C::EnemyIntimidated, p.flag(F::Intimidate, T::NONE)),
    ] {
        if granted {
            snap.conditions.insert(state);
        }
    }
    snap.global_exposure = exposure;
    let p = mods.view(TargetSel::Player, snap);
    let regen = p.mult_with_inc(
        K::EnemyLifeRegen,
        T::NONE,
        if active { -penalty } else { 0. },
    );
    let crit = p.mult(K::EnemyCritChance, T::NONE);
    let cannot_inflict = p.flag(F::EnemyCannotInflictElementalAilments, T::NONE);
    let no_recharge = p.flag(F::EnemyCannotRechargeEs, T::NONE);
    let intimidate = 10. * p.mult(K::IntimidateEffect, T::NONE);
    let blind_effect = p.mult(K::BlindEffect, T::BLIND);
    let stacks = snap.var(V::WitheredStacks);
    if stacks > 0. {
        let hits = [T::CHAOS, T::FIRE]
            .into_iter()
            .filter(|&t| p.flag(F::WitheredHits, t))
            .fold(T::NONE, T::union);
        snap.withered_pct = stacks * (5. * p.mult(K::WitheredEffect, T::NONE)).floor();
        snap.withered_hits = hits;
    }
    if snap.has_cond(C::EnemyBlinded) {
        snap.blind_penalty = (0.20 * blind_effect).clamp(0., 0.80);
        if snap.has_cond(C::EnemyInPresence) && snap.var(V::BlindedEnemiesInPresence) < 1. {
            snap.vars.insert(V::BlindedEnemiesInPresence, 1.);
        }
    }
    if snap.var(V::BlindedEnemiesInPresence) >= 1. {
        snap.stolen_sight = blind_effect;
    }
    if snap.has_cond(C::EnemyIntimidated) {
        snap.intimidate_pct = intimidate;
    }
    let row = &mut snap.skill_use;
    if limit != 1 || snap.conditions.contains(&C::EnemyCursedByYou) {
        row.insert("curse_limit".into(), limit as f64);
    }
    if collect {
        row.insert("stealth_pickup_radius_m".into(), radius);
    }
    if snap.enemy_distance.is_some() || radius != 4. {
        row.insert("presence_radius_m".into(), radius);
    }
    if hinder > 0. {
        row.insert("hinder_slow_pct".into(), hinder);
    }
    if wasting {
        row.insert("abyssal_wasting_seconds".into(), wasting_time);
        row.insert("abyssal_wasting_regen_reduction_pct".into(), penalty);
    }
    if cannot_inflict {
        row.insert("enemy_cannot_inflict_elemental_ailments".into(), 1.);
    }
    if no_recharge {
        row.insert("enemy_es_recharge_mult".into(), 0.);
    }
    if blind != 4. || snap.vars.contains_key(&V::SecondsSinceBlindingTarget) {
        row.insert("blind_duration_seconds".into(), blind);
    }
    for (name, multiplier) in [
        ("enemy_life_regen_mult", regen),
        ("enemy_crit_chance_mult", crit),
    ] {
        if multiplier != 1. {
            row.insert(name.into(), 100. * multiplier.max(0.));
        }
    }
}
