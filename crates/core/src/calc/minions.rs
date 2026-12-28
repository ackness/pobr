//! Independent Minion / Companion actor evaluation consuming `TargetSel::Minion` modifiers
//! through the shared `ModStore` and immutable `StatSnapshot`.

use serde::{Deserialize, Serialize};

use super::mod_store::StatSnapshot;
use super::{ActorInputs, BuildSpec};
use crate::rules::{FlagId, ModKey, TagMask, TargetSel};
use crate::types::DamageType;

/// Baseline stats for an active Minion or Companion actor.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MinionSpec {
    pub base_damage: f64,
    pub base_damages: Option<[f64; 5]>,
    pub base_aps: f64,
    pub cooldown_ms: Option<f64>,
    #[serde(skip)]
    pub commanded: bool,
    pub base_life: f64,
    pub base_crit_pct: f64,
    pub base_elem_resist: f64,
    #[serde(skip)]
    pub native_resists: [i32; 4],
    pub damage_type: Option<DamageType>,
    pub is_spell: bool,
    pub skill_types: Vec<String>,
    pub deals_no_damage: bool,
    /// True for a background companion (e.g. secondary Summon Squire) that should not absorb main-skill supports.
    pub is_secondary: bool,
    /// True ONLY when this minion actor is the Knight's Squire companion (gates `import_squire_*` / `ui_slot:squire_*`).
    pub is_squire: bool,
}

impl Default for MinionSpec {
    fn default() -> Self {
        Self {
            base_damage: 0.0,
            base_damages: None,
            base_aps: 0.0,
            cooldown_ms: None,
            commanded: false,
            base_life: 0.0,
            base_crit_pct: 5.0,
            base_elem_resist: 0.0,
            native_resists: [0; 4],
            damage_type: None,
            is_spell: false,
            skill_types: Vec::new(),
            deals_no_damage: false,
            is_secondary: false,
            is_squire: false,
        }
    }
}

impl MinionSpec {
    pub(crate) fn from_variety(
        var: &crate::MonsterVarietyRecord,
        level: &crate::MonsterLevelRecord,
    ) -> Self {
        let base_aps = crate::resolve::rate_from_ms(var.attack_speed_ms);
        let damage = level.minion_damage.floor() * f64::from(var.damage_mult.max(0)) / 100.;
        Self {
            // The type decides whether the native figure is per hit or per second.
            base_damage: if var.base_damage_ignores_attack_speed {
                damage
            } else {
                damage / base_aps
            },
            base_life: f64::from(level.ally_life.max(0)) * (f64::from(var.life_mult.max(0)) / 100.),
            native_resists: var.resists,
            base_aps,
            base_crit_pct: f64::from(var.attack_crit_bp) / 100.,
            ..Self::default()
        }
    }

    pub(crate) fn max_life(&self, mv: super::ModView<'_>, ctx: TagMask) -> f64 {
        let strength = mv.eval(ModKey::Strength, ctx, 0.).max(0.);
        mv.eval(ModKey::Life, ctx, self.base_life.max(0.) + strength * 2.)
            .max(0.)
    }

    fn resist(&self, mv: super::ModView<'_>, actor: TagMask, dt: DamageType) -> f64 {
        let elem = if dt == DamageType::Chaos {
            0.
        } else {
            self.base_elem_resist
        };
        let base = f64::from(self.native_resists[dt.idx() - 1]) + elem;
        let ctx = actor | TagMask::damage_ctx(dt);
        mv.eval(ModKey::Resist, ctx, base)
            .min(mv.eval(ModKey::MaxResist, ctx, 75.).clamp(0., 90.))
    }

    pub(crate) fn elemental_resistance(&self, mv: super::ModView<'_>, actor: TagMask) -> f64 {
        DamageType::ALL[1..4]
            .iter()
            .map(|&d| self.resist(mv, actor, d))
            .sum::<f64>()
            / 3.
    }
}

impl super::ModView<'_> {
    /// Time from one death with an idle timer. Later deaths share the same timer.
    pub(super) fn first_revive(self) -> Option<f64> {
        let speed = self.mult(ModKey::RevivalSpeed, TagMask::MINION);
        (speed > 0.).then_some(8. / speed)
    }

    /// Grants to one nearby ally, before that ally's own stats and modifiers.
    pub(super) fn presence_grants(
        self,
        armour: f64,
        row: &mut std::collections::BTreeMap<String, f64>,
    ) {
        use {ModKey as K, TagMask as T};
        let mut put = |name: &str, value, default| {
            if value != default {
                row.insert(name.into(), value);
            }
        };
        put("ally_armour", armour + self.base(K::Armour, T::NONE), 0.);
        put("ally_evasion", self.base(K::Evasion, T::NONE), 0.);
        put("ally_unholy_might_gain_pct", self.unholy_might_gain(), 0.);
        put("ally_mana_regen", self.base(K::ManaRegen, T::NONE), 0.);
        put("ally_rage_per_second", self.base(K::RageRegen, T::NONE), 0.);
        put(
            "ally_stun_threshold_mult",
            100. * self.mult(K::StunThreshold, T::NONE),
            100.,
        );
        put(
            "ally_ailment_threshold_mult",
            100. * self.mult(K::AilmentThreshold, T::NONE),
            100.,
        );
        for &(_, key, (mode, _), tag, name) in crate::rules_items::PRESENCE {
            if mode == crate::AggMode::Inc {
                put(name, self.mult(key, tag) * 100., 100.);
            } else {
                put(name, self.base(key, tag), 0.);
            }
        }
    }
}

#[derive(Debug, Clone, Default)]
pub(crate) struct MinionSummary {
    pub avg_hit: f64,
    pub max_life: f64,
    pub aps: f64,
    pub elem_resist: f64,
    pub chaos_resist: f64,
    pub life_regen: f64,
    pub glory_gen_mult: f64,
    pub rage_regen: f64,
}

pub(super) fn evaluate_minion(
    build: &BuildSpec,
    actors: &ActorInputs,
    snap: &StatSnapshot,
    order: Option<crate::plugins::companions::PackOrder>,
    report: &mut std::collections::BTreeMap<String, f64>,
) -> MinionSummary {
    let Some(m) = &build.minion else {
        return MinionSummary::default();
    };
    let style = if !m.skill_types.is_empty() {
        let mask = super::skill_types_to_mask(&m.skill_types);
        let need = (mask & (TagMask::ATTACK | TagMask::SPELL)).0 == 0;
        mask | if !need {
            TagMask::NONE
        } else if m.is_spell {
            TagMask::SPELL
        } else {
            TagMask::ATTACK
        }
    } else if m.is_spell {
        TagMask::SPELL | TagMask::AREA
    } else {
        TagMask::ATTACK | TagMask::MELEE
    };
    // A manually supplied untyped actor is the combined minion/companion preview.
    let companion = m.is_squire
        || crate::resolve::has_ci(&m.skill_types, "Companion")
        || crate::resolve::has_ci(&build.active_skill_types, "CreatesCompanion")
        || (build.active_minion.is_none() && m.skill_types.is_empty());
    let pack = crate::resolve::has_ci(&build.active_skill_types, "CreatesPackCompanion");
    if companion && !pack && order.is_some() {
        return MinionSummary::default();
    }
    let actor = if companion {
        TagMask::MINION | TagMask::COMPANION
    } else {
        TagMask::MINION
    };
    let mut base_ctx = actor | style;
    if m.commanded {
        base_ctx |= TagMask::COMMAND;
    }
    let max_life = m.max_life(actors.mods.view(TargetSel::Minion, snap), base_ctx);
    let mut msnap = snap.clone();
    msnap.minion_max_life = max_life;
    let (mv, ev) = (
        actors.mods.view(TargetSel::Minion, &msnap),
        actors.mods.view(TargetSel::Enemy, &msnap),
    );
    for (name, kind) in [
        ("stun", TagMask::STUN),
        ("pin", TagMask::PIN),
        ("freeze", TagMask::FREEZE),
        ("electrocute", TagMask::ELECTROCUTE),
    ] {
        let value = mv.buildup(base_ctx, kind);
        if value != 100. {
            report.insert(format!("minion_{name}_buildup_mult"), value);
        }
    }
    let use_squire_w = m.is_squire && !actors.settled_squire_weapons.is_empty();
    let (elem_dmgs, base_aps, base_crit_pct, local_pen, local_cm) = if use_squire_w {
        let n = actors.settled_squire_weapons.len() as f64;
        let (mut dmgs, mut aps_sum, mut crit_sum, mut pen, mut cm) =
            ([0.0; 5], 0.0, 0.0, [0.0; 5], 0.0);
        for w in &actors.settled_squire_weapons {
            for i in 0..5 {
                dmgs[i] += (w.base_min[i] + w.base_max[i]) * 0.5 / n;
                pen[i] += w.lw.pen[i] / n;
            }
            aps_sum += w.local_aps / n;
            crit_sum += w.base_crit_pct / n;
            cm += w.lw.crit_mult / n;
        }
        (dmgs, aps_sum, crit_sum, pen, cm)
    } else {
        let dmgs = m.base_damages.unwrap_or_else(|| {
            let mut a = [0.0; 5];
            a[m.damage_type.unwrap_or(DamageType::Physical).idx()] = m.base_damage.max(0.0);
            a
        });
        (dmgs, m.base_aps, m.base_crit_pct, [0.0; 5], 0.0)
    };
    let crit_chance = if mv.flag(FlagId::CannotCrit, base_ctx) {
        0.0
    } else {
        (base_crit_pct.max(0.0) * mv.mult(ModKey::CritChance, base_ctx) / 100.0).clamp(0.0, 1.0)
    };
    let crit_mult = (1.0 + mv.eval(ModKey::CritMult, base_ctx, 100.0 + local_cm) / 100.0).max(1.0);
    let (mut dealt, ..) = super::hit::DamageTaken::new(
        crit_chance,
        crit_mult,
        0.,
        build.scenario.apply_crit_average,
    );
    let no_mit = !use_squire_w && m.base_damages.is_none() && m.damage_type.is_none();
    let mut base_dmgs = [0.0_f64; 5];
    if !m.deals_no_damage {
        for dt in DamageType::ALL {
            let ctx = base_ctx | TagMask::damage_ctx(dt);
            base_dmgs[dt.idx()] =
                elem_dmgs[dt.idx()].max(0.0) + mv.base(ModKey::Damage, ctx).max(0.0);
        }
    }
    let post_dmgs = mv.conversions(base_ctx, true).map_or(base_dmgs, |table| {
        super::hit::apply_conversion_and_gain(base_dmgs, &table)
    });
    let mut damaging_hit = [0.; 5];
    let critical =
        super::hit::crit_factor(build.scenario.apply_crit_average, crit_chance, crit_mult);
    for dt in DamageType::ALL {
        let ctx = base_ctx | TagMask::damage_ctx(dt);
        let base = post_dmgs[dt.idx()];
        let elem = matches!(
            dt,
            DamageType::Fire | DamageType::Cold | DamageType::Lightning
        );
        if base <= 0.0
            || (elem && mv.flag(FlagId::DealNoElementalDamage, ctx))
            || (dt == DamageType::Chaos && mv.flag(FlagId::DealNoChaosDamage, ctx))
        {
            continue;
        }
        let amount =
            base * mv.mult(ModKey::Damage, ctx) * order.filter(|_| pack).map_or(1., |o| o.damage);
        damaging_hit[dt.idx()] = amount * critical;
        if no_mit {
            dealt.settle(dt, ev, ctx, |m, _| amount * m);
        } else if dt == DamageType::Physical {
            let phys = 1. - build.scenario.enemy_resists[0].clamp(-200., 90.) / 100.;
            dealt.settle(dt, ev, ctx, |m, _| {
                amount * m * (1. - snap.enemy_pdr(amount * m)) * phys
            });
        } else {
            let player = actors.mods.view(TargetSel::Player, &msnap);
            let res = player.target_resist(ev, build, base_ctx, dt);
            let (normal, critical) = mv.resist_multipliers(ctx, dt, res, local_pen[dt.idx()]);
            dealt.settle(dt, ev, ctx, |m, crit| {
                amount * m * if crit { critical } else { normal }
            });
        }
    }
    let avg_hit = dealt.expected(|v| v.iter().sum());
    mv.cold_ailments(base_ctx, damaging_hit, "minion_", report);
    if avg_hit > 0. {
        let poison = if mv.contribution(base_ctx, TagMask::POISON, damaging_hit) > 0. {
            mv.eval(
                ModKey::AilmentChance,
                base_ctx | TagMask::POISON | TagMask::AILMENT | TagMask::DAMAGING_AILMENT,
                0.,
            )
        } else {
            0.
        };
        for (name, pct) in [
            ("minion_poison_on_hit_pct", poison),
            (
                "minion_wither_on_hit_pct",
                100. * mv.chance_on_hit(base_ctx, TagMask::WITHER),
            ),
            (
                "companion_onslaught_on_kill_pct",
                mv.base(ModKey::OnKillChance, base_ctx | TagMask::ONSLAUGHT),
            ),
        ] {
            if pct > 0. {
                report.insert(name.into(), pct.min(100.));
            }
        }
    }

    let mut aps = base_aps.max(0.0) * mv.mult(ModKey::Speed, base_ctx);
    if aps > 0.0
        && let Some(cd_ms) = m.cooldown_ms.filter(|&c| c > 0.0)
    {
        let cd = mv.cooldown(base_ctx, Some(cd_ms), 1, 0.);
        aps = cd.seconds.map_or(0., |seconds| {
            let ticks = (seconds / super::SERVER_TICK_S).ceil().max(1.);
            aps.min(1. / (ticks * super::SERVER_TICK_S))
        });
    }
    if pack && order.is_some_and(|o| !o.attacks) {
        aps = 0.;
    }
    let life_regen = (mv.eval(ModKey::LifeRegen, actor, 0.)
        + max_life * mv.eval(ModKey::LifeRegenPct, actor, 0.) / 100.)
        .max(0.);
    let glory_gen_mult = 100.0 * mv.mult(ModKey::GloryGen, TagMask::MINION | TagMask::BANNER);
    let rage_regen = mv.eval(ModKey::RageRegen, TagMask::MINION, 0.0).max(0.0);
    MinionSummary {
        avg_hit,
        max_life,
        aps,
        elem_resist: m.elemental_resistance(mv, actor),
        chaos_resist: m.resist(mv, actor, DamageType::Chaos),
        life_regen,
        glory_gen_mult,
        rage_regen,
    }
}
