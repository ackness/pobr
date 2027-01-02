//! Stage 2 survival & defence calculations (runs BEFORE offence so `StatSnapshot` feeds
//! `PerStat` / `InvPerStat` / `StatThresh` offence & exposure scaling in one immutable pass).

mod enemy;
mod pools;

use crate::plugins::{Nightguard, Shade};
use crate::resolve::UnsupLog;
use crate::resolve::equipment::{ItemCategory, item_category};
use crate::rules::{ConditionKey, FlagId, ModKey, TagMask, TargetSel};
use crate::types::{DamageType, SlotKind};

use super::mod_store::{ModStore, ModView, StatSnapshot};
use super::{ActorInputs, BuildSpec, FlaskReport, buffs::BuffInput, flasks};

const INHERENT_MANA_REGEN_FRAC_PS: f64 = 0.04;
const INHERENT_BLOCK_CHANCE_MAX: f64 = 50.0;
const PDR_CAP: f64 = 0.90;
const NON_PHYS: [DamageType; 4] = [
    DamageType::Fire,
    DamageType::Cold,
    DamageType::Lightning,
    DamageType::Chaos,
];

/// Settled defence, resource pool, recovery, max-hit, and EHP outputs.
#[derive(Debug, Clone, Default)]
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
    pub spirit_budget: Option<super::SpiritBudget>,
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
    mods: &ModStore,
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
    mods: &ModStore,
    snap: &StatSnapshot,
    buffs: &[BuffInput],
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

#[derive(Default, Clone, Copy)]
struct Keystones {
    ci: bool,
    eb: bool,
    ir: bool,
    bm: bool,
    mom: bool,
    gb: bool,
    us: bool,
    iw: bool,
}

struct IncomingHitModel {
    taken: [(f64, f64); 5],
    physical: Reduction,
    phys_rating: (f64, f64),
    ratings: [(f64, f64); 4],
    enemy_conv: Option<super::hit::ConversionTable>,
    dealt: f64,
    shifts: Option<[[f64; 5]; 5]>,
    small_hit: f64,
    cutoff: f64,
    elemental: f64,
    resists: [f64; 4],
    res90: [f64; 4],
    res90_chance: f64,
    max_hit_res: [f64; 4],
    defend: f64,
    double: f64,
}

impl IncomingHitModel {
    fn phys_rating(&self, scale: f64) -> f64 {
        self.phys_rating.0 * scale + self.phys_rating.1
    }

    fn rating(&self, i: usize, scale: f64) -> f64 {
        self.ratings[i].0 * scale + self.ratings[i].1
    }

    fn incoming(&self, base: [f64; 5]) -> [f64; 5] {
        let hit = self
            .enemy_conv
            .as_ref()
            .map_or(base, |t| {
                super::hit::apply_conversion_and_gain(base, t, None)
            })
            .map(|amount| amount * self.dealt);
        self.shifts
            .as_ref()
            .map_or(hit, |s| super::hit::redistribute(hit, s, false))
    }

    fn split_hit(&self, dmg: [f64; 5], scale: f64, res: [f64; 4]) -> [f64; 5] {
        let phys = self.physical.taken(self.phys_rating(scale), dmg[0]);
        let other: [f64; 4] = std::array::from_fn(|i| {
            let pr = dmg[i + 1] * (1. - res[i] / 100.).max(0.);
            Reduction::ARMOUR.taken(self.rating(i, scale), pr)
        });
        // The entire hit qualifies together, after mitigation and before damage taken modifiers.
        let mult = if phys + other.iter().sum::<f64>() <= self.cutoff {
            self.small_hit
        } else {
            1.
        };
        // A flat adjustment applies to its own post-mitigation channel before multipliers.
        std::array::from_fn(|i| {
            let (flat, factor) = self.taken[i];
            let amount = if i == 0 { phys } else { other[i - 1] };
            if dmg[i] > 0. {
                (amount + flat).max(0.) * factor * mult
            } else {
                0.
            }
        })
    }

    fn drain_ratio(&self, hit: [f64; 5], [full, chaos]: [f64; 2]) -> f64 {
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
        if self.elemental == 0. {
            return total;
        }
        // A shared barrier can extend the whole hit budget, but cannot protect
        // against the physical and chaos portion even when some capacity remains.
        let bypass = cost(hit[0], full) + chaos_drain;
        let barrier_drain = cost(hit[..4].iter().sum(), full + self.elemental)
            + if full > 0. {
                chaos_drain * full / (full + self.elemental)
            } else {
                0.
            };
        bypass.max(barrier_drain)
    }

    fn max_hit_for(&self, dt: DamageType, full_pool: f64, chaos_pool: f64) -> f64 {
        let mut unit = [0.; 5];
        unit[dt.idx()] = 1.;
        let damage = self.incoming(unit);
        // Keep the closed form for pure hits. A mixed hit must settle all channels together.
        let mut types = DamageType::ALL.into_iter().filter(|d| damage[d.idx()] > 0.);
        let dt = types.next().unwrap_or(dt);
        if self.small_hit == 1. && types.next().is_none() {
            let i = dt.idx();
            let (flat, factor) = self.taken[i];
            let pool = match dt {
                DamageType::Chaos => chaos_pool,
                DamageType::Physical => full_pool,
                _ => full_pool + self.elemental,
            };
            let budget = pool / factor - flat;
            let hit = if i == 0 {
                self.physical.max_hit(budget, self.phys_rating(1.))
            } else {
                let j = i - 1;
                Reduction::ARMOUR.max_hit(budget, self.rating(j, 1.))
                    / (1. - self.max_hit_res[j] / 100.).max(1e-9)
            };
            return hit / damage[i].max(1e-9);
        }
        let drain = |h: f64| {
            self.drain_ratio(
                self.split_hit(damage.map(|v| v * h), 1., self.max_hit_res),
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
                if drain(m) >= 1. {
                    hi = m;
                } else {
                    lo = m;
                }
            }
        }
        hi
    }

    fn expected_split(&self, dmg: [f64; 5], scale: f64) -> [f64; 5] {
        let mut out = self.split_hit(dmg, scale, self.resists);
        if self.res90_chance > 0. {
            let capped = self.split_hit(dmg, scale, self.res90);
            for (value, alt) in out.iter_mut().zip(capped) {
                *value += (alt - *value) * self.res90_chance;
            }
        }
        out
    }

    fn expected_enemy_hit(&self, dmg: [f64; 5]) -> [f64; 5] {
        let incoming = self.incoming(dmg);
        let mut hit = self.expected_split(incoming, 1.);
        // Average post-mitigation hits. Max-hit remains a guaranteed threshold.
        if self.double > 0. && self.defend > 0. && self.defend < 2. {
            let second = self.expected_split(incoming, 2. / self.defend);
            for (value, higher) in hit.iter_mut().zip(second) {
                *value += (higher - *value) * self.double;
            }
        }
        hit
    }
}

struct HitPoolSetup {
    pools: pools::HitPools,
    delayed: f64,
    eternal_life: bool,
    nightguard: Option<Nightguard>,
    mana_conflict: bool,
    all_hits: f64,
    elemental: f64,
}

/// Cross-stage intermediate scalars (never exported directly in `Survival`).
#[derive(Default)]
struct SurvivalState {
    pieces: [[f64; 3]; 6],
    keys: Keystones,
    ground: bool,
    despair: bool,
    threshold_life: f64,
    unreserved: f64,
    missing: f64,
    armour_raw: f64,
    defend: f64,
    double: f64,
    incoming_tags: TagMask,
    crit: f64,
    drain: f64,
    flask_life_loss: f64,
    flask_guard: f64,
    flask_potential_guard: f64,
    guard_on_block: f64,
    res90_chance: f64,
    delayed: f64,
    delayed_hit: f64,
    delayed_hit_damage: Option<f64>,
    debt: f64,
    ward_regen: f64,
}

struct ResistMitigation {
    hit_resists: [f64; 4],
    res90: [f64; 4],
    max_hit_res: [f64; 4],
}

/// Stateful runner for the 5 sequential survival stages; preserves exact write-before-read
/// ordering on `StatSnapshot` while avoiding intermediate struct copying.
struct SurvivalPass<'a> {
    build: &'a BuildSpec,
    actors: &'a ActorInputs,
    mods: &'a ModStore,
    snap: StatSnapshot,
    gate: &'a mut crate::CoverageGate,
    out: Survival,
    s: SurvivalState,
}

impl<'a> SurvivalPass<'a> {
    fn new(
        build: &'a BuildSpec,
        actors: &'a ActorInputs,
        snap: StatSnapshot,
        gate: &'a mut crate::CoverageGate,
    ) -> Self {
        Self {
            build,
            actors,
            mods: &actors.mods,
            snap,
            gate,
            out: Survival::default(),
            s: SurvivalState {
                defend: 1.,
                crit: 1.,
                ..Default::default()
            },
        }
    }

    fn player(&self) -> ModView<'_> {
        self.mods.view(TargetSel::Player, &self.snap)
    }

    fn resist_eval(
        view: ModView<'_>,
        dt: DamageType,
        key: ModKey,
        share: ModKey,
        base: f64,
    ) -> f64 {
        use {DamageType as D, TagMask as TM};
        let copy = match dt {
            D::Cold | D::Lightning => view.base(key, TM::FIRE) * view.base(share, TM::FIRE) / 100.,
            _ => 0.,
        };
        view.eval(key, TM::damage_ctx(dt), base + copy)
    }

    fn uncapped_resistance(&self, view: ModView<'_>, dt: DamageType) -> f64 {
        use {DamageType as D, FlagId as F, ModKey as K, TagMask as TM};
        if view.flag(F::NoResistance, TM::damage_ctx(dt)) {
            return 0.;
        }
        let penalty = if dt == D::Chaos {
            0.
        } else {
            self.build.scenario.base_resistance_penalty
        };
        let mut r = Self::resist_eval(view, dt, K::Resist, K::ShareResist, penalty);
        if dt == D::Chaos && self.s.despair {
            r -= (0.30 * self.out.curse_effect_on_self).floor();
        }
        if dt == D::Chaos && view.flag(F::ChaosResistDoubled, TM::NONE) {
            r *= 2.;
        }
        r
    }

    fn resistance(&self, view: ModView<'_>, dt: DamageType) -> f64 {
        use ModKey as K;
        let max_res =
            Self::resist_eval(view, dt, K::MaxResist, K::ShareMaxResist, 75.).clamp(0., 90.);
        self.uncapped_resistance(view, dt).clamp(-200., max_res)
    }

    fn refresh_uncapped_resists(&mut self) {
        let view = self.player();
        self.snap.uncapped_resists = NON_PHYS.map(|dt| self.uncapped_resistance(view, dt));
    }

    fn eval_slot_defence(
        &self,
        (k, sk, idx, base): (ModKey, ModKey, usize, f64),
        gain: f64,
        convert: bool,
    ) -> (f64, f64, f64) {
        use TagMask as TM;
        // Transfer the original base and additions to Total separately. Gains stay in this pool.
        let v = self.player();
        let (flat, inc, more, fixed, total) = v.agg(k, TM::NONE);
        let pool = (base + flat).max(0.);
        let scale = |val: f64| val * (1. + inc / 100.) * more;
        if convert {
            return (scale(gain).max(0.), fixed.unwrap_or(pool), total);
        }
        let value = fixed.unwrap_or_else(|| {
            const SLOTS: [TagMask; 6] = [
                TM::BODY_ARMOUR,
                TM::HELMET,
                TM::SHIELD,
                TM::FOCUS,
                TM::BOOTS,
                TM::GLOVES,
            ];
            // Only replace the global scaling already included for this piece.
            let global_pct = 100. + inc;
            let bonus = self
                .s
                .pieces
                .into_iter()
                .zip(SLOTS)
                .filter(|&(p, _)| p[idx] > 0.)
                .map(|(p, m)| p[idx] * (v.eval(sk, m, global_pct) - global_pct) / 100.)
                .sum::<f64>();
            scale(pool + gain) + bonus * more
        });
        ((value + total).max(0.), pool, 0.)
    }

    /// Stage 1: equipped slot defences, status flags, curses, enemy debuffs, keystones, attributes.
    fn stage1_equipment_and_flags(
        &mut self,
        items: &mut Vec<flasks::Equipped<'_>>,
        buffs: &[BuffInput],
    ) {
        use {FlagId as F, ItemCategory as Cat, ModKey as K, TagMask as TM};
        let skill_ctx = super::build_skill_ctx(self.build, None);
        let has_puppet = super::has_puppet_consumer(self.build, buffs, skill_ctx);
        self.snap.settle_stacks(self.mods, buffs, has_puppet);
        let [
            mut body,
            mut helmet,
            mut shield,
            mut focus,
            mut boots,
            mut gloves,
        ] = [[0.; 3]; 6];
        let mut lowest = None;
        for crate::ArmourOverride(s, id, v, ..) in &self.build.item_armour_overrides {
            let piece = match (s, item_category(id)) {
                (SlotKind::Armour, Some(Cat::BodyArmour)) => {
                    self.snap.equipped |= TM::BODY_ARMOUR;
                    &mut body
                }
                (SlotKind::Armour, Some(Cat::Helmet)) => &mut helmet,
                (SlotKind::Shield | SlotKind::WeaponOff, Some(Cat::Shield)) => &mut shield,
                (SlotKind::Armour | SlotKind::WeaponOff, Some(Cat::Focus)) => &mut focus,
                (SlotKind::Armour, Some(Cat::Boots)) => &mut boots,
                (SlotKind::Armour, Some(Cat::Gloves)) => &mut gloves,
                _ => continue,
            };
            for (total, value) in piece.iter_mut().zip(v) {
                *total += value;
            }
            self.snap.equipped_armour += v[0];
            self.snap.equipped_evasion += v[1];
            let [ev, es] = lowest.get_or_insert([v[1], v[2]]);
            *ev = ev.min(v[1]);
            *es = es.min(v[2]);
        }
        // Missing slots don't participate, but an empty loadout grants neither bonus.
        [self.snap.lowest_item_evasion, self.snap.lowest_item_es] = lowest.unwrap_or_default();
        [
            self.snap.body_armour,
            self.snap.body_evasion,
            self.snap.body_es,
        ] = body;
        [
            self.snap.helmet_armour,
            self.snap.helmet_evasion,
            self.snap.helmet_es,
        ] = helmet;
        [
            self.snap.boots_armour,
            self.snap.boots_evasion,
            self.snap.boots_es,
        ] = boots;
        [self.snap.shield_armour, self.snap.shield_evasion, _] = shield;
        self.snap.focus_es = focus[2];
        self.snap.gloves_armour = gloves[0];
        self.s.pieces = [body, helmet, shield, focus, boots, gloves];

        let none = TM::NONE;
        if self.player().flag(F::Feral, none) {
            if self.snap.dual_wielding {
                self.gate
                    .unsupported
                    .log0("equipment", "keystone_feral", "cannot_dual_wield");
                self.snap.dual_wielding = false;
            } else if skill_ctx.matches(TM::SHAPESHIFT, TM::NONE)
                && super::weapon_context(self.build, SlotKind::WeaponMain)
                    .matches(TM::MELEE_WEAPON, TM::NONE)
            {
                self.snap
                    .skill_use
                    .insert("feral_shapeshift_melee_weapon".into(), 1.);
            }
        }
        if self.player().flag(F::CannotUseCharms, none) {
            self.snap.conditions.remove(&ConditionKey::CharmActive);
        }
        if self.player().flag(F::CannotConsumeInfusion, TM::LIGHTNING) {
            self.snap.conditions.remove(&ConditionKey::LightningInfused);
        }
        self.snap.surrounded_offset = self.player().base(K::SurroundedOffset, none);
        let (all_ll, ci_flag, fm_ll, fl_ll) = {
            let vf = self.player();
            (
                vf.flag(F::AlwaysLowLife, none),
                vf.flag(F::ChaosInoculation, none),
                vf.flag(F::FullManaOnLowMana, none),
                vf.flag(F::FullLifeOnLowLife, none),
            )
        };
        self.snap.always_low_life = all_ll;
        if self.player().flag(F::ConstantLifeFlasks, none) {
            flasks::apply_reverie(self.build, items, &mut self.snap, self.gate);
        }
        self.snap.flask_always_active |= flasks::has_always_drinking(items);
        self.snap.full_mana_on_low_mana = fm_ll;
        self.snap.full_life_on_low_life = fl_ll;
        if ci_flag {
            self.snap.conditions.insert(ConditionKey::OnFullLife);
        }
        if self.player().flag(F::GrantOnslaught, none) {
            self.snap.conditions.insert(ConditionKey::Onslaught);
        }
        if self.player().flag(F::ConsecratedGround, none) {
            self.snap
                .conditions
                .insert(ConditionKey::OnConsecratedGround);
        }
        self.snap.charm_effect = if self.snap.has_cond(ConditionKey::CharmActive) {
            self.player().mult(K::CharmUtility, TM::CHARM)
        } else {
            0.
        };
        let v = self.mods.view(TargetSel::Player, &self.snap);
        self.s.ground = self.snap.has_cond(ConditionKey::OnConsecratedGround);
        let immune = v.flag(F::CurseImmune, none);
        self.s.despair = !immune && v.flag(F::SelfDespair, none);
        self.out.curse_effect_on_self = if immune {
            0.
        } else {
            100. * v.mult_with_inc(
                K::CurseEffectOnSelf,
                none,
                if self.s.ground { -50. } else { 0. },
            )
        };
        let curses = crate::ScenarioVar::SelfCurses;
        if immune || (self.s.despair && self.snap.var(curses) < 1.) {
            self.snap.vars.insert(curses, f64::from(self.s.despair));
        }
        enemy::settle(&mut self.snap, self.mods, self.build.can_hit());

        let v0 = self.player();
        self.s.keys = Keystones {
            ci: v0.flag(F::ChaosInoculation, none),
            eb: v0.flag(F::EldritchBattery, none),
            ir: v0.flag(F::IronReflexes, none),
            bm: v0.flag(F::BloodMagic, none),
            mom: v0.flag(F::MindOverMatter, none),
            gb: v0.flag(F::GiantsBlood, none),
            us: v0.flag(F::UnwaveringStance, none),
            iw: v0.flag(F::IndomitableWill, none),
        };
        if self.s.keys.bm {
            self.snap.max_mana = 0.;
        }
        let v0 = self.player();
        let (cls_str, cls_dex, cls_int) = class_base_attributes(&self.build.class_name);
        let all_attr = v0.eval(K::AllAttributes, none, 0.0);
        // Consumers use whole points. Multiply before dividing so 50 × 113% rounds to 57.
        let points = |key, class: f64| {
            let (flat, inc, more, ..) = v0.agg(key, none);
            ((class + all_attr + flat) * (100. + inc) * more / 100.).round()
        };
        (
            self.snap.strength,
            self.snap.dexterity,
            self.snap.intelligence,
        ) = (
            points(K::Strength, cls_str),
            points(K::Dexterity, cls_dex),
            points(K::Intelligence, cls_int),
        );
        self.snap.indomitable_will = self.s.keys.iw;
    }

    /// Stage 2: Life, ES, Mana, Arcane Surge, Archon, Spirit, Evasion, and Armour pools.
    fn stage2_pools_and_defences(&mut self, skills: &crate::resolve::SkillInputs) {
        use {DamageType as D, FlagId as F, ModKey as K, TagMask as TM};
        let none = TM::NONE;
        let v1 = self.player();
        let (life_base, life_inc, life_more, ..) = v1.agg(K::Life, none);
        let life_per_str = if v1.flag(F::IronGrip, none) || v1.flag(F::IronWill, none) {
            0.
        } else if self.s.keys.gb {
            1.
        } else {
            2.
        };
        let total_base_life =
            (self.snap.max_life + self.snap.strength.max(0.0) * life_per_str + life_base).max(0.0);
        // Both destinations draw from the same unscaled pool. Only the remainder scales as Life.
        let to_es = v1.base(K::LifeToEsPct, none).max(0.);
        let to_armour = v1.base(K::LifeToArmourPerChaosRes, none).max(0.)
            * self.resistance(v1, D::Chaos).max(0.).floor();
        let total = to_es + to_armour;
        let share = if self.s.keys.ci {
            0.
        } else {
            total_base_life / total.max(100.)
        };
        let conv_life = share * to_es;
        let extra_base_armour = share * to_armour * 2.;
        // Chaos Inoculation overrides the pool but not the Life used for player thresholds.
        self.s.threshold_life =
            ((total_base_life - share * total) * (1. + life_inc / 100.) * life_more).max(1.);
        let max_life = if self.s.keys.ci {
            1.
        } else {
            self.s.threshold_life
        };
        self.snap.base_life = if self.s.keys.ci { 1. } else { total_base_life };
        self.snap.max_life = max_life;
        self.out.max_life = max_life;

        let mut reservations = super::spirit::Reservations::default();
        let reserved = reservations.reserved_life(
            self.mods.view(TargetSel::Player, &self.snap),
            self.build,
            self.s.keys.ci,
            &skills.reservations,
            self.gate,
        );
        if reserved >= max_life {
            self.gate.unsupported.log(
                "reservation",
                "reserved_life",
                reserved,
                "insufficient_life_to_reserve",
            );
        }
        self.s.unreserved = (max_life - reserved).max(0.);
        let loss = crate::ScenarioVar::MissingLifePct;
        let pct = self.snap.var(loss);
        self.s.missing = self.s.unreserved * pct / 100.;
        // Missing life is relative to the available pool. Both thresholds use maximum life.
        let low = self.s.unreserved * (100. - pct) <= max_life * 35.;
        if self.snap.vars.contains_key(&loss) {
            self.snap
                .set_condition(ConditionKey::OnFullLife, reserved == 0. && pct == 0.);
            self.snap.set_condition(ConditionKey::OnLowLife, low);
        } else if low {
            self.snap.conditions.insert(ConditionKey::OnLowLife);
        }

        // Stat gains use original base pools. Newly gained or converted ES cannot feed Battery.
        self.refresh_uncapped_resists();
        let mana = self.snap.max_mana + self.snap.intelligence.max(0.) * 2.;
        self.snap.base_mana = if self.s.keys.bm {
            0.
        } else {
            (mana + self.player().base(K::Mana, none)).max(0.)
        };
        let v2 = self.player();
        let gained = conv_life + v2.base(K::GainedEnergyShield, none);
        let convert_es = self.s.keys.eb && !v2.flag(F::CannotConvertEnergyShield, none);
        let es = (K::EnergyShield, K::SlotEsPct, 2, self.build.base_es);
        let (max_es, base_es, mana_total) = self.eval_slot_defence(es, gained, convert_es);
        self.snap.max_es = max_es;
        self.out.max_es = max_es;
        let eb_mana = if convert_es { base_es } else { 0. };
        let max_mana = if self.s.keys.bm {
            0.0
        } else {
            self.player().eval(K::Mana, none, mana + eb_mana) + mana_total
        };
        self.snap.max_mana = max_mana;
        self.out.max_mana = max_mana;
        self.snap.settle_mana(self.gate);
        // Life and mana thresholds are now known, before charge-dependent actions.
        self.snap
            .select_max_charges(self.mods, self.build.use_max_charges);

        self.settle_surge_and_archon(&skills.buffs, max_mana);
        self.refresh_uncapped_resists();

        let disabled = self.player().flag(F::SpiritDoesNotExist, none);
        let gear = !disabled && !self.player().flag(F::CannotGainEquipmentSpirit, none);
        self.out.spirit = if disabled {
            0.
        } else {
            let sources = if gear { TM::EQUIPMENT } else { none };
            self.player().eval(K::Spirit, sources, 0.).max(0.)
        };
        self.snap.spirit = self.out.spirit;
        if self.build.reservation_groups.is_some() {
            let known = self.out.spirit.is_finite() && !(gear && skills.unknown_equipment_spirit);
            let total = known.then(|| (self.out.spirit + 1e-9).floor());
            self.out.spirit_budget = Some(reservations.spirit_budget(
                self.player(),
                total,
                self.build.reservation_sets,
                &skills.reservations,
            ));
        }

        let max_ward = self
            .player()
            .eval(K::Ward, none, self.build.base_ward)
            .max(0.)
            .floor();
        let missing_ward = self.snap.var(crate::ScenarioVar::MissingWardPct);
        let ward = max_ward * (1. - missing_ward / 100.);
        self.out.max_ward = max_ward;
        self.snap.max_ward = max_ward;
        self.snap.ward = ward;
        if missing_ward > 0. && max_ward > 0. {
            self.snap.conditions.insert(ConditionKey::WhileMissingWard);
        }

        let ev = (K::Evasion, K::SlotEvasionPct, 1, self.build.base_evasion);
        let (evasion, base_evasion, armour_total) = self.eval_slot_defence(ev, 0., self.s.keys.ir);
        self.snap.base_evasion = base_evasion;
        let ir = if self.s.keys.ir && base_evasion > 0. {
            // Converted piece evasion becomes piece armour so slot-specific armour modifiers apply.
            for piece in &mut self.s.pieces {
                piece[0] += piece[1];
                piece[1] = 0.;
            }
            base_evasion
        } else {
            0.
        };
        let ar = (K::Armour, K::SlotArmourPct, 0, self.build.base_armour);
        let barkskin: f64 = skills
            .buffs
            .iter()
            .filter_map(|b| b.barkskin_armour(&self.snap))
            .map(|(gained, _)| gained)
            .sum();
        self.s.armour_raw = self
            .eval_slot_defence(ar, extra_base_armour + ir + barkskin, false)
            .0
            + armour_total;

        let v_def = self.mods.view(TargetSel::Player, &self.snap);
        if self.snap.has_cond(ConditionKey::IncomingProjectileAttack) {
            self.s.incoming_tags |= TM::PROJECTILE | TM::ATTACK;
        }
        if let Some(&bonus) = self.snap.vars.get(&crate::ScenarioVar::IncomingCritBonus) {
            if bonus.is_finite() && bonus >= 0. {
                self.s.incoming_tags |= TM::CRITICAL;
                self.s.crit += bonus / 100. * v_def.incoming_crit_bonus_mult();
            } else {
                self.gate.unsupported.log0(
                    "scenario",
                    "incoming_crit_bonus",
                    "invalid_event_input",
                );
            }
        }
        (self.s.defend, self.s.double) = v_def.defence_armour(self.s.incoming_tags, self.gate);
        self.out.armour = self.s.armour_raw * self.s.defend;
        if self.out.armour != self.s.armour_raw {
            self.snap
                .skill_use
                .insert("armour_before_hit_modifiers".into(), self.s.armour_raw);
        }
        self.out.evasion = evasion;
        (self.snap.armour, self.snap.evasion) = (self.s.armour_raw, evasion);
    }

    fn settle_surge_and_archon(&mut self, buffs: &[BuffInput], max_mana: f64) {
        use {FlagId as F, ModKey as K, TagMask as TM};
        let p = self.player();
        let spent = p.base(K::UseThreshold, TM::MANA);
        let on_crit = p.chance_on_hit(TM::CRITICAL, TM::ARCANE_SURGE);
        let linked = p
            .entries(K::UseThreshold, TM::ARCANE_SURGE)
            .map(|m| m.val)
            .reduce(f64::min)
            .unwrap_or_default();
        if has_arcane_surge(self.build, self.mods, &self.snap, buffs, spent, on_crit) {
            self.snap.conditions.insert(ConditionKey::ArcaneSurge);
        }
        for (name, threshold) in [
            ("surge_mana_threshold", spent),
            ("linked_surge_mana_threshold", linked),
        ] {
            if threshold > 0. && max_mana > 0. {
                self.snap
                    .skill_use
                    .insert(name.into(), (max_mana * threshold / 100.).ceil());
            }
        }
        if on_crit > 0. {
            self.snap
                .skill_use
                .insert("surge_on_crit_pct".into(), 100. * on_crit);
        }
        let p = self.player();
        let ign_ctx = TM::IGNITE.ailment_ctx();
        let global_cannot_ignite = p
            .entries(K::Flag(F::CannotBuild), ign_ctx)
            .any(|e| !e.skill_only && p.entry_value(e) == Some(1.));
        let has_archon_on_ignite = p
            .entries(K::ArchonOnIgniteChance, TM::IGNITE)
            .next()
            .is_some();
        let skill_can_ignite = has_archon_on_ignite
            && super::main_skill_can_ignite(self.build, self.actors, &self.snap);
        let any_buff_can_ignite = has_archon_on_ignite
            && !global_cannot_ignite
            && buffs
                .iter()
                .any(|b| b.can_ignite(self.build, self.actors, &self.snap));
        let buff_archon = buffs.iter().any(|b| {
            b.local.mods.contains(K::ArchonOnIgniteChance)
                && b.can_ignite(self.build, self.actors, &self.snap)
        });
        let global_can_ignite = !global_cannot_ignite && (skill_can_ignite || any_buff_can_ignite);
        let on_ignite = p
            .entries(K::ArchonOnIgniteChance, TM::IGNITE)
            .filter(|e| {
                if e.skill_only {
                    skill_can_ignite
                } else {
                    global_can_ignite
                }
            })
            .filter_map(|e| p.entry_value(e))
            .sum::<f64>()
            .clamp(0., 100.);
        let grants_elemental =
            self.mods.contains(K::Flag(F::GrantElementalArchon)) || on_ignite > 0. || buff_archon;
        let elemental_duration =
            grants_elemental.then(|| self.actors.archon_duration.unwrap_or(10.));
        if let Some(buff) =
            crate::plugins::archon::resolve(self.build, self.mods, &self.snap, elemental_duration)
        {
            if buff.active {
                self.snap.elemental_archon = grants_elemental;
                self.snap.archon_effect = buff.effect;
            }
            self.snap
                .set_condition(ConditionKey::ArchonActive, buff.active);
            self.snap.skill_use.extend([
                ("archon_recovery_seconds".into(), buff.recovery),
                ("archon_duration_seconds".into(), buff.duration),
                (
                    "archon_active_effect_pct".into(),
                    100. * self.snap.archon_effect,
                ),
            ]);
            if on_ignite > 0. {
                self.snap
                    .skill_use
                    .insert("archon_on_ignite_chance_pct".into(), on_ignite);
            }
        }
    }

    /// Stage 3: upfront skill costs, Eternal Life inhibition, conditional life cost, Ward, flasks.
    fn stage3_costs_ward_and_flasks(
        &mut self,
        items: Vec<flasks::Equipped<'_>>,
        buffs: &[BuffInput],
    ) -> Vec<FlaskReport> {
        use {DamageType as D, FlagId as F, ModKey as K, TagMask as TM};
        let none = TM::NONE;
        // Upfront costs depend on settled pools and feed both flasks and hit damage.
        if let Some(costs) = &self.build.skill_costs {
            self.settle_skill_costs(costs);
        }
        let v = self.player();
        // A conditional payment cannot spend reserved life, the base cost or the last life.
        if v.entries(K::UseThreshold, TM::LIFE).next().is_some() {
            let cost = v.base(K::UseThreshold, TM::LIFE).floor();
            let paid = !v.flag(F::EternalLife, none)
                && self.s.unreserved - self.s.missing
                    > self.snap.var(crate::ScenarioVar::SkillLifeCost) + cost;
            self.snap.set_condition(ConditionKey::PaidLifeCost, paid);
            self.snap
                .skill_use
                .insert("conditional_life_cost".into(), if paid { cost } else { 0. });
        }
        let v = self.player();
        self.s.drain = if self.snap.ward > 0. {
            v.base(K::ResourceLoss, TM::WARD).max(0.)
        } else {
            0.
        };
        // A depleted Leyline dissipates. The ward drain is a loss, not a skill cost.
        self.snap
            .set_condition(ConditionKey::OnLeyline, self.s.drain > 0.);
        let skill_tags = super::build_skill_ctx(self.build, None)
            | super::skill_elem_mask(&self.build.active_skill_types);
        self.snap.settle_overflowing_chalice(
            self.mods,
            buffs,
            skill_tags,
            self.build.skill_cooldown_ms,
        );
        let uses = flasks::settle_all(
            items,
            self.mods.view(TargetSel::Player, &self.snap),
            self.build.scenario.charm_event,
            self.gate,
        );
        self.snap.gain_all_as[D::Physical.idx()] = uses.bloodwell;
        self.s.flask_life_loss = uses.life_loss;
        self.s.flask_guard = uses.guard;
        self.s.flask_potential_guard = uses.potential_guard;
        // Post-expiry snapshot deducts Ward consumed by Olroth's conversion (prior to later
        // Ward restoration); outside the guard window, Ward reflects the pre-expiry baseline.
        let ward_lost = if uses.ward_lost > 0. {
            uses.ward_lost
        } else if self.snap.has_cond(ConditionKey::GuardActive) && uses.potential_ward_lost > 0. {
            uses.potential_ward_lost
        } else {
            0.
        };
        if ward_lost > 0. {
            self.snap.ward = (self.snap.ward - ward_lost).max(0.);
        }
        uses.reports
    }

    fn settle_skill_costs(&mut self, costs: &super::SkillCosts) {
        use {FlagId as F, TagMask as TM};
        if let Some(tag) = costs.infusion
            && tag != TM::NONE
            && self.player().flag(F::CannotConsumeInfusion, tag)
        {
            self.snap.inhibited = true;
            self.gate.unsupported.log(
                "active_skill",
                "skill_set_index",
                f64::from(self.build.skill_set_index),
                "inhibited_infusion",
            );
            return;
        }
        let ctx = super::build_skill_ctx(self.build, None);
        let var = crate::ScenarioVar::SkillLifeCost;
        let rows = self.mods.view(TargetSel::Player, &self.snap).costs(
            ctx,
            costs,
            self.build.skill_cost_multiplier,
            self.snap.vars.get(&var).copied(),
            "active_skill",
            self.gate,
        );
        self.snap.skill_use.extend(rows);
        if let Some(&life) = self.snap.skill_use.get("life_cost") {
            self.snap.vars.insert(var, life);
        }
        if let Some(cost) = self.player().inhibited_life_cost(&self.snap.skill_use) {
            self.snap.inhibited = true;
            self.gate
                .unsupported
                .log("active_skill", "life_cost", cost, "inhibited_life_cost");
        }
    }

    fn settle_resists_and_deflect(&mut self) -> ResistMitigation {
        use {FlagId as F, ModKey as K, TagMask as TM};
        let none = TM::NONE;
        let v = self.mods.view(TargetSel::Player, &self.snap);
        let mut resists = NON_PHYS.map(|dt| self.resistance(v, dt));
        let mut accuracy = self.snap.enemy_rating(self.build.scenario.enemy_accuracy);
        if v.flag(F::EnemyAccuracyFalloff, none) {
            accuracy = accuracy.map(|a| v.accuracy_at_range(a, 1.));
        }
        self.out.evade_chance = rating_chance(self.out.evasion, accuracy, 0.25, 95.).map(|pct| {
            let capped = pct.min(v.eval(K::MaxEvade, none, 95.));
            reroll(capped, v.base(K::EvadeChanceLuck, none))
        });
        self.out.deflection_rating = v.eval(K::DeflectionRating, none, 0.).max(0.);
        // The 0.5.0 curve caps the first roll. Luck changes the outcome, not the rating.
        self.snap.deflect_chance = rating_chance(self.out.deflection_rating, accuracy, 0.12, 150.);
        self.snap.low_elemental_resists = resists[..3].iter().filter(|&&r| r < 50.).count() as f64;

        // The character sheet retains capped Chaos Resistance even when damage is prevented.
        if self.s.keys.ci {
            self.snap
                .skill_use
                .insert("chaos_resistance_before_immunity_pct".into(), resists[3]);
            resists[3] = 100.;
        }
        let v = self.mods.view(TargetSel::Player, &self.snap);
        let luck = v.base(K::DeflectChanceLuck, none);
        self.out.deflect_chance = self.snap.deflect_chance.map(|pct| reroll(pct, luck));
        // Hit-only mitigation rules leave the character sheet and offensive scaling intact.
        self.out.resists = resists;
        let no_lit_res = v.flag(F::NoLightningResForLightning, none);
        if no_lit_res {
            resists[2] = 0.;
        }
        self.s.res90_chance = (v.base(K::TreatResistsAs90Chance, none) / 100.).clamp(0., 1.);
        let mut res90 = NON_PHYS.map(|dt| {
            if dt == DamageType::Chaos && self.s.keys.ci {
                100.
            } else if v.flag(F::NoResistance, TM::damage_ctx(dt))
                || (dt == DamageType::Lightning && no_lit_res)
            {
                0.
            } else {
                90.
            }
        });
        // Enemy penetration applies only to hits, after capping the player's resistances.
        use crate::ScenarioVar as V;
        for (i, var) in [
            V::EnemyFirePenetration,
            V::EnemyColdPenetration,
            V::EnemyLightningPenetration,
        ]
        .into_iter()
        .enumerate()
        {
            let penetration = self.snap.var(var);
            if penetration > 0. {
                resists[i] = super::hit::apply_penetration(resists[i], penetration);
                res90[i] = super::hit::apply_penetration(res90[i], penetration);
            }
        }
        let max_hit_res = if self.s.res90_chance >= 1. {
            res90
        } else {
            resists
        };
        ResistMitigation {
            hit_resists: resists,
            res90,
            max_hit_res,
        }
    }

    fn build_hit_pools(
        &mut self,
        skills: &crate::resolve::SkillInputs,
        active_shade: Option<Shade>,
    ) -> HitPoolSetup {
        use {FlagId as F, ModKey as K, TagMask as TM};
        let none = TM::NONE;
        let v = self.mods.view(TargetSel::Player, &self.snap);
        let mom_frac = if self.s.keys.mom {
            1.0
        } else {
            (v.eval(K::ManaBeforeLife, none, 0.0) / 100.0).clamp(0.0, 1.0)
        };
        let before = v
            .base(K::MissingLifeRecoveredBeforeHit, none)
            .clamp(0., 100.);
        self.out.life_before_hit = self.s.unreserved - self.s.missing * (1. - before / 100.);
        let mut delayed = v.base(K::DelayedLifeLoss, none) / 100.;
        if !(0. ..1.).contains(&delayed) {
            self.gate
                .unsupported
                .log0("life", "delayed_life_loss", "invalid_delayed_life_loss");
            delayed = 0.;
        }
        let eternal_life = v.flag(F::EternalLife, none);
        let es_bypass = (v.eval(K::EsBypassPct, none, 0.0) / 100.0).clamp(0.0, 1.0);
        let ambiguous_low_es = self.snap.has_ambiguous_low_es();
        let current_es = self.snap.stat(crate::rules::StatRef::CurrentEs);
        let hit_pool_uses_es = current_es > 0. && es_bypass < 1.0;
        let mods_use_current_es = ambiguous_low_es
            && (self.mods.has_active_current_es_tag(&self.snap)
                || skills
                    .buffs
                    .iter()
                    .any(|b| b.local.mods.has_active_current_es_tag(&self.snap)));
        let usable_es = if eternal_life && es_bypass >= 1.0 {
            self.gate
                .unsupported
                .log0("survival", "eternal_life", "unmodeled_full_es_bypass");
            0.0
        } else if ambiguous_low_es && hit_pool_uses_es {
            0.0
        } else {
            current_es
        };
        if ambiguous_low_es && (hit_pool_uses_es || mods_use_current_es) {
            self.gate.unsupported.log0(
                "scenario",
                "missing_energy_shield_pct",
                "missing_scenario_input:missing_energy_shield_pct",
            );
        }
        let guard_on = self.snap.has_cond(ConditionKey::GuardActive);
        let flask_guard = if guard_on {
            self.s.flask_guard.max(self.s.flask_potential_guard)
        } else {
            self.s.flask_guard
        };
        self.out.guard_pool = v.strongest_guard().max(flask_guard);
        let active_guard = if guard_on {
            self.out.guard_pool
        } else {
            self.s.flask_guard
        };
        let nightguard = v
            .flag(F::Nightguard, none)
            .then(|| Nightguard::resolve(self.build))
            .transpose()
            .unwrap_or_else(|reason| {
                self.gate
                    .unsupported
                    .log0("scenario", "keystone_darkness", reason);
                None
            });
        let mana_conflict = nightguard.as_ref().is_some_and(|p| p.available > 0.)
            && mom_frac > 0.
            && self.out.max_mana > 0.;
        if mana_conflict {
            // The keystone specifies ES and life, but not how mana redirection interacts.
            self.gate.unsupported.log0(
                "survival",
                "keystone_darkness",
                "unmodeled_nightguard_mana_order",
            );
        }
        let es_chaos_cap = if self.build.scenario.chaos_no_double_es_loss {
            usable_es
        } else {
            usable_es * 0.5
        };
        let barrier = skills
            .buffs
            .iter()
            .filter_map(|b| b.barrier(&self.snap).map(|(amount, _)| amount))
            .fold(0., f64::max);
        let (all_hits, elemental) = if v.flag(F::BarrierAllHits, none) {
            (barrier, 0.)
        } else {
            (0., barrier)
        };
        let (companion_slot, companion_redirect) =
            crate::plugins::companions::CompanionPack::hit_share(
                skills, self.mods, &self.snap, self.build, self.gate,
            );
        self.out.companion_redirect = companion_redirect;
        let shade_slot = shade_redirect(
            &skills.buffs,
            active_shade,
            self.mods,
            &self.snap,
            self.gate,
        );
        let pools = pools::HitPools {
            life: self.out.life_before_hit,
            ward: self.snap.ward,
            guard: active_guard,
            nightguard: nightguard
                .as_ref()
                .filter(|_| !mana_conflict)
                .map_or(0., |p| p.available),
            es: [usable_es, es_chaos_cap],
            es_bypass,
            eternal_life,
            mana: self.out.max_mana.max(0.),
            mana_fraction: mom_frac,
            redirects: [companion_slot, shade_slot],
        };
        HitPoolSetup {
            pools,
            delayed,
            eternal_life,
            nightguard,
            mana_conflict,
            all_hits,
            elemental,
        }
    }

    fn build_hit_model(&mut self, elemental: f64, res: &ResistMitigation) -> IncomingHitModel {
        use crate::rules::{ModTag::PerStat, StatRef::DeflectChance};
        use {DamageType as D, FlagId as F, ModKey as K, TagMask as TM};
        let none = TM::NONE;
        let v = self.mods.view(TargetSel::Player, &self.snap);
        let taken = D::ALL.map(|dt| {
            let ctx = TM::damage_ctx(dt) | self.s.incoming_tags;
            (v.base(K::DamageTaken, ctx), v.incoming_mult(ctx).max(1e-9))
        });
        let cap =
            (v.eval(K::MaxPhysDamageReduction, none, 100. * PDR_CAP) / 100.).clamp(0., PDR_CAP);
        let physical = Reduction {
            base: (v.eval(K::PhysDamageReduction, none, 0.) / 100.).clamp(0., cap),
            cap,
            overwhelm: (self.build.scenario.enemy_phys_overwhelm / 100.).clamp(0., 1.),
        };
        let armour_for_elem = self.build.scenario.armour_applies_to_elem;
        if !armour_for_elem
            && self.out.deflect_chance.is_none()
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
            self.gate
                .unsupported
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
            let es_bonus = v.eval(K::PhysArmourBonus, tags, 0.).max(0.);
            (
                self.out.armour * pct / 100.,
                self.out.evasion * ev / 100. + es_bonus,
            )
        });
        let enemy = self.mods.view(TargetSel::Enemy, &self.snap);
        let enemy_conv = enemy.conversions(none, false);
        let dealt = enemy.mult(K::Damage, none).max(0.) * self.s.crit;
        let mut shifts = None;
        for to in D::ALL {
            let key = K::TakenAs(to);
            if self.mods.contains(key) {
                let matrix = shifts.get_or_insert([[0.; 5]; 5]);
                for from in D::ALL {
                    matrix[from.idx()][to.idx()] = v.base(key, TM::damage_ctx(from));
                }
            }
        }
        let es_phys_armour = v.eval(K::PhysArmourBonus, TM::PHYS, 0.).max(0.);
        let phys_arm = if armour_for_elem {
            0.0
        } else {
            (self.s.armour_raw + es_phys_armour) * self.s.defend
        };
        let phys_ev = if v.flag(F::EvasionAlsoReducesPhys, none) {
            self.out.evasion
        } else {
            0.0
        };
        let (limit, _, small_hit, ..) = v.agg(K::SmallHitTaken, none);
        let cutoff = if limit > 0. {
            self.out.max_life * limit / 100.
        } else {
            f64::INFINITY
        };
        IncomingHitModel {
            taken,
            physical,
            phys_rating: (phys_arm, phys_ev),
            ratings,
            enemy_conv,
            dealt,
            shifts,
            small_hit,
            cutoff,
            elemental,
            resists: res.hit_resists,
            res90: res.res90,
            res90_chance: self.s.res90_chance,
            max_hit_res: res.max_hit_res,
            defend: self.s.defend,
            double: self.s.double,
        }
    }

    fn settle_recovery_and_block(&mut self, eternal_life: bool) -> (f64, [f64; 5]) {
        use {DamageType as D, FlagId as F, ModKey as K, TagMask as TM};
        let none = TM::NONE;
        let v = self.mods.view(TargetSel::Player, &self.snap);
        let as_mult = if self.snap.has_cond(ConditionKey::ArcaneSurge) {
            1.0 + 0.20 * v.mult(K::BuffEffect, TM::ARCANE_SURGE)
        } else {
            1.0
        };
        let as_to_life = v.flag(F::ArcaneSurgeToLifeRegen, none);
        let life_as_mult = if as_to_life { as_mult } else { 1.0 };
        let mana_as_mult = if as_to_life { 1.0 } else { as_mult };
        let regen_pct = v.eval(K::LifeRegenPct, none, if self.s.ground { 5. } else { 0. });
        let pct_life_regen = self.out.max_life * (regen_pct / 100.);
        let base_life_regen = v.base(K::LifeRegen, none) + pct_life_regen;
        let raw_net_life = v.eval_regen(K::LifeRegen, none, TM::LIFE, pct_life_regen)
            * life_as_mult
            - v.base(K::ResourceLoss, TM::LIFE).max(0.)
            - self.s.flask_life_loss;
        self.out.net_life_per_second = if eternal_life { 0.0 } else { raw_net_life };
        let base_mr = if v.flag(F::NoInherentManaRegen, none) {
            0.0
        } else {
            self.out.max_mana * INHERENT_MANA_REGEN_FRAC_PS
        };
        let mom_m = if self.s.keys.mom { 0.5 } else { 1.0 };
        let recovery = v.eval_regen(K::ManaRegen, none, TM::MANA, base_mr) * mom_m * mana_as_mult;
        self.out.mana_regen = (recovery - v.base(K::ResourceLoss, TM::MANA).max(0.)).max(0.);
        self.s.ward_regen = v.eval(
            K::WardRegen,
            none,
            self.out.max_ward
                * self
                    .snap
                    .constants
                    .base_ward_regeneration_percent_per_minute
                / 6000.,
        ) + if v.flag(F::ManaRegenAlsoWard, none) {
            recovery
        } else {
            0.
        };

        let block_cap = v
            .eval(K::MaxBlock, none, INHERENT_BLOCK_CHANCE_MAX)
            .clamp(0., 75.);
        let raw_block = v
            .eval(K::BlockChance, none, self.build.base_block_chance)
            .clamp(0.0, block_cap);
        let block_chance = reroll(raw_block, v.base(K::BlockChanceLuck, none));
        let block_dmg_taken = (v.eval(K::BlockDamageTakenPct, none, 0.) / 100.).clamp(0., 1.);
        let prevented = D::ALL.map(|dt| {
            let tags = self.s.incoming_tags | TM::damage_ctx(dt);
            (40. + v.base(K::DeflectedDamagePct, tags)).clamp(0., 90.) / 100.
        });
        self.out.block_chance = block_chance;
        self.snap.base_life_regen = base_life_regen;
        self.snap.block_chance = block_chance;
        self.snap.lightning_resist = self.out.resists[2];
        (block_dmg_taken, prevented)
    }

    fn settle_delayed_hit_and_block_guard(
        &mut self,
        hit: Option<([f64; 5], [f64; 5])>,
        block_dmg_taken: f64,
        pools: &mut pools::HitPools,
    ) -> f64 {
        // `AscendancySorceress2Notable4` (Phased Form): `chronomancer_damage_taken_+%_final = -30`
        // reduces immediate hit damage to `0.70 H`; `BD[3128] chronomancer_delayed_self_damage`
        // (`GameConstants::ChronomancerDelayedSelfDamageDelayMs = 4000`, CSD: "4 seconds after
        // being Damaged by an Enemy Hit, take Damage equal to {0}% of that Hit's Damage") deals
        // an extra `0.30` of that post-mitigation hit 4s later (`0.70 H + 0.21 H = 0.91 H` EHP).
        let p = self.player();
        let raw_delayed = p.base(ModKey::DelayedHitDamagePct, TagMask::NONE) / 100.;
        let delayed_hit = if super::is_pos_finite(raw_delayed) {
            raw_delayed
        } else {
            0.
        };
        let has_active_delayed = delayed_hit == 0.
            && p.entries(ModKey::DelayedHitDamagePct, TagMask::NONE)
                .any(|e| p.entry_value(e).is_some());
        if has_active_delayed {
            self.gate.unsupported.log0(
                "survival",
                "chronomancer_take_%_of_hit_damage_4_seconds_after_being_hit",
                "invalid_delayed_hit_damage",
            );
        }
        self.s.delayed_hit = delayed_hit;
        if delayed_hit > 0. {
            self.s.delayed_hit_damage =
                hit.map(|(_, damage)| damage.iter().sum::<f64>() * delayed_hit);
        }

        // `AscendancyDuelist2Notable10_` (Righteous Bastion): 4s Guard = % of post-mitigation
        // damage prevented on a blocked hit (`expected_enemy_hit * (1 - block_dmg_taken)`).
        let guard_block_pct = self.player().base(ModKey::GuardOnBlockPct, TagMask::NONE);
        if !super::is_pos_finite(guard_block_pct) || self.out.block_chance <= 0. {
            return delayed_hit;
        }
        let blocked_dmg = hit.map_or(0., |(_, damage)| {
            damage.iter().sum::<f64>() * (1.0 - block_dmg_taken)
        });
        let guard_on_block = blocked_dmg * (guard_block_pct / 100.0);
        self.s.guard_on_block = guard_on_block;
        if guard_on_block > 0. && self.snap.has_cond(ConditionKey::BlockedRecently) {
            self.out.guard_pool = self.out.guard_pool.max(guard_on_block);
            if self.snap.has_cond(ConditionKey::GuardActive) {
                pools.guard = self.out.guard_pool;
            }
        }
        delayed_hit
    }

    /// Stage 4: resistances, evade/deflect, hit pools, max-hits, recovery, block, and EHP.
    fn stage4_mitigation_and_recovery(
        &mut self,
        skills: &crate::resolve::SkillInputs,
        active_shade: Option<Shade>,
    ) {
        let res = self.settle_resists_and_deflect();
        let mut setup = self.build_hit_pools(skills, active_shade);
        self.s.delayed = setup.delayed;
        let model = self.build_hit_model(setup.elemental, &res);
        let (block_dmg_taken, prevented) = self.settle_recovery_and_block(setup.eternal_life);
        let hit = self
            .build
            .scenario
            .enemy_hit()
            .map(|dmg| (dmg, model.expected_enemy_hit(dmg)));
        let delayed_hit =
            self.settle_delayed_hit_and_block_guard(hit, block_dmg_taken, &mut setup.pools);

        // Only the immediate hit benefits. The debt still drains life over four seconds.
        let capacity = |fraction| setup.pools.capacity(fraction).map(|p| p + setup.all_hits);
        let [full_pool, chaos_pool] = capacity(1. - setup.delayed);
        self.out.max_hits = DamageType::ALL.map(|dt| model.max_hit_for(dt, full_pool, chaos_pool));
        self.out.worst_max_hit = self.out.max_hits.into_iter().fold(f64::INFINITY, f64::min);

        let (chaos_es_absorbed, chaos_life_taken, debt) =
            if self.s.keys.ci || self.build.scenario.incoming_chaos_hit <= 0.0 {
                (0.0, 0.0, 0.0)
            } else {
                setup.pools.chaos_hit(
                    (self.build.scenario.incoming_chaos_hit - setup.all_hits).max(0.),
                    setup.delayed,
                )
            };
        self.out.chaos_es_absorbed = chaos_es_absorbed;
        self.out.chaos_life_taken = chaos_life_taken;
        self.s.debt = debt;

        let after_barrier = hit.map(|(_, damage)| {
            let total = damage.iter().sum::<f64>();
            (total - setup.all_hits - setup.elemental.min(damage[1..4].iter().sum())).max(0.)
        });
        if let Some(redirect) = &mut self.out.companion_redirect
            && let Some(amount) = after_barrier.filter(|_| setup.pools.redirects[0].0 > 0.)
        {
            redirect.hit_taken = Some(setup.pools.redirect_slot(0, amount));
        }
        if let Some(amount) = after_barrier.filter(|_| setup.pools.redirects[1].0 > 0.) {
            self.snap.skill_use.insert(
                "shade_hit_taken".into(),
                setup.pools.redirect_slot(1, amount),
            );
        }
        self.out.ehp = hit.and_then(|(dmg, mut hit)| {
            let chance = self.out.deflect_chance? / 100.;
            for (value, reduction) in hit.iter_mut().zip(prevented) {
                *value *= 1. - chance * reduction;
            }
            let eff_block = (self.out.block_chance / 100.0) * (1.0 - block_dmg_taken);
            let hp = ((1.0 - self.out.evade_chance? / 100.0) * (1.0 - eff_block)).max(1e-9);
            let incoming = dmg.iter().sum::<f64>();
            let ehp = |drain: f64| {
                if drain == 0. {
                    f64::INFINITY
                } else {
                    (incoming / drain) / hp
                }
            };
            // Compare the same expected hit before and after the deferred loss comes due.
            if setup.delayed > 0. || delayed_hit > 0. {
                let immediate = ehp(model.drain_ratio(hit, [full_pool, chaos_pool]));
                if immediate.is_finite() {
                    self.snap
                        .skill_use
                        .insert("ehp_before_delayed_damage".into(), immediate);
                }
            }
            Some(ehp(
                model.drain_ratio(hit, capacity(1.)) * (1.0 + delayed_hit)
            ))
        });

        if let Some(pool) = setup.nightguard {
            let row = &mut self.snap.skill_use;
            row.insert("max_nightguard".into(), pool.maximum);
            row.insert("nightguard_before_hit".into(), pool.available);
            row.insert("nightguard_reservation_seconds".into(), Nightguard::SECONDS);
            if let Some(amount) = after_barrier
                && !setup.mana_conflict
            {
                row.insert(
                    "nightguard_reserved_by_hit".into(),
                    setup.pools.reserve(amount),
                );
            }
        }
    }

    /// Stage 5: movement/sprint, ES recharge delay, thresholds, ES regen, remnants, reports.
    fn stage5_thresholds_and_reports(&mut self) {
        use {FlagId as F, ModKey as K, TagMask as TM};
        let none = TM::NONE;
        let vu = self.mods.view(TargetSel::Player, &self.snap);
        let base_speed = if vu.flag(F::IgnoreArmourMovementPenalties, none) {
            100.
        } else {
            (100. + f64::from(self.build.armour_movement_bp) / 100.).max(0.)
        };
        let (movement, sprint_bonus) = if self.snap.has_cond(ConditionKey::Sprinting) {
            (TM::SPRINT, if self.s.keys.us { 25. } else { 50. })
        } else {
            (none, 0.)
        };
        self.out.movement_speed =
            base_speed * vu.mult_with_inc(K::MovementSpeed, movement, sprint_bonus);
        let es_delay_speed = (1.0 - vu.inc(K::EsRechargeDelay, none) / 100.0).max(0.1);
        self.out.es_recharge_delay = if self.snap.has_cond(ConditionKey::CharmActive)
            && vu.flag(F::CharmStartsEsRecharge, none)
        {
            0.0
        } else {
            (4.0 - vu.base(K::EsRechargeDelay, none)).max(0.) / es_delay_speed
        };
        let extra = |pool: f64, key| pool * vu.eval(key, none, 0.).max(0.) / 100.;
        let stun_base =
            self.s.threshold_life + extra(self.snap.equipped_armour, K::ArmourToStunThreshold);
        self.out.stun_threshold = vu.eval(K::StunThreshold, none, stun_base).max(0.);
        // PlayerAilmentThresholdLifeFactor applies only to life, before other grants.
        let ailment_base =
            self.s.threshold_life * 0.5 + extra(self.out.evasion, K::EvasionToAilmentThreshold);
        self.out.ailment_threshold = vu.eval(K::AilmentThreshold, none, ailment_base).max(0.);
        self.out.freeze_threshold = vu
            .eval(K::FreezeThreshold, TM::FREEZE, self.out.ailment_threshold)
            .max(0.0);
        self.out.es_regen = (self.out.evasion * vu.eval(K::EsRegenFromEvasion, TM::ES, 0.) / 100.)
            .max(0.)
            + if vu.flag(F::ZealotsOath, none) {
                self.out.net_life_per_second.max(0.)
            } else {
                0.0
            };
        self.out.remnant_effect_mult = 100.0 * vu.mult(K::RemnantEffect, none);
        self.out.mana_remnant_gain = vu.eval(K::ManaRemnantGain, TM::MANA, 0.0).max(0.0)
            * (self.out.remnant_effect_mult / 100.0);

        let dot_cannot_bypass_es = vu.flag(F::DotCannotBypassEs, none);
        let ward_gain = |key| self.snap.ward_recovery(vu.base(key, TM::WARD));
        let reports = [
            ("delayed_life_loss_pct", self.s.delayed * 100.),
            ("delayed_hit_damage_pct", self.s.delayed_hit * 100.),
            (
                "delayed_hit_delay_seconds",
                if self.s.delayed_hit > 0. { 4.0 } else { 0.0 },
            ),
            ("chaos_hit_life_loss_per_second", self.s.debt / 4.),
            ("ward_before_hit", self.snap.ward),
            (
                "ward_per_second",
                self.snap.ward_recovery(self.s.ward_regen) - self.s.drain,
            ),
            ("ward_on_block", ward_gain(K::BlockRecovery)),
            // Per deflection, before recovery modifiers. No incoming event frequency is assumed.
            (
                "base_life_over_4s_on_deflect",
                vu.base(K::LifeOnDeflect, TM::LIFE),
            ),
            ("guard_on_block", self.s.guard_on_block),
            ("guard_duration_seconds", vu.base(K::GuardDuration, none)),
            (
                "ward_on_charm_use",
                if vu.flag(F::CannotUseCharms, none) {
                    0.
                } else {
                    ward_gain(K::CharmRecovery)
                },
            ),
            ("resist_90_hit_chance_pct", self.s.res90_chance * 100.),
            (
                "max_darkness",
                if self.mods.contains(K::Darkness)
                    || self.mods.contains(K::DarknessRegen)
                    || self.mods.contains(K::DarknessConsumed)
                {
                    vu.eval(K::Darkness, none, 30.)
                } else {
                    0.
                },
            ),
            ("darkness_per_second", vu.eval(K::DarknessRegen, none, 0.)),
            (
                "darkness_consumed_mult",
                if self.mods.contains(K::DarknessConsumed) {
                    100. * vu.mult(K::DarknessConsumed, none)
                } else {
                    0.
                },
            ),
        ];
        for (name, value) in reports {
            if value != 0. || (self.out.max_ward > 0. && name == "ward_before_hit") {
                self.snap.skill_use.insert(name.into(), value);
            }
        }
        if let Some(dmg) = self.s.delayed_hit_damage {
            self.snap.skill_use.insert("delayed_hit_damage".into(), dmg);
        }
        if dot_cannot_bypass_es {
            self.snap
                .skill_use
                .insert("dot_cannot_bypass_es".into(), 1.);
            self.snap.skill_use.insert("dot_es_bypass_pct".into(), 0.);
        }
    }
}

pub(super) fn evaluate_survival(
    build: &BuildSpec,
    actors: &ActorInputs,
    snap: StatSnapshot,
    mut items: Vec<flasks::Equipped<'_>>,
    skills: &crate::resolve::SkillInputs,
    active_shade: Option<Shade>,
    gate: &mut crate::CoverageGate,
) -> (Survival, StatSnapshot, Vec<FlaskReport>) {
    let mut pass = SurvivalPass::new(build, actors, snap, gate);
    pass.stage1_equipment_and_flags(&mut items, &skills.buffs);
    // Equipment, charm and attribute conditions can change limits used by defences.
    pass.snap
        .select_max_charges(pass.mods, build.use_max_charges);
    pass.stage2_pools_and_defences(skills);
    let reports = pass.stage3_costs_ward_and_flasks(items, &skills.buffs);
    pass.stage4_mitigation_and_recovery(skills, active_shade);
    pass.stage5_thresholds_and_reports();
    (pass.out, pass.snap, reports)
}
