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
    /// Native endpoints are distinct from a monster's average-only attack.
    #[serde(skip)]
    pub native_damage_range: Option<[[f64; 5]; 2]>,
    pub base_aps: f64,
    pub added_attack_time_ms: f64,
    pub cooldown_ms: Option<f64>,
    #[serde(skip)]
    pub commanded: bool,
    pub base_life: f64,
    #[serde(skip)]
    pub life_to_toughness_pct: f64,
    #[serde(skip)]
    pub damage_taken_final_pct: f64,
    pub base_armour: f64,
    pub base_evasion: f64,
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
    /// Native `(radius_dm, duration_ms)` of a monster's triggered Mana Wave buff (e.g. Navira's Calming).
    #[serde(skip)]
    pub mana_wave: Option<(f64, f64)>,
}

impl Default for MinionSpec {
    fn default() -> Self {
        Self {
            base_damage: 0.0,
            base_damages: None,
            native_damage_range: None,
            base_aps: 0.0,
            added_attack_time_ms: 0.0,
            cooldown_ms: None,
            commanded: false,
            base_life: 0.0,
            life_to_toughness_pct: 0.,
            damage_taken_final_pct: 0.,
            base_armour: 0.0,
            base_evasion: 0.0,
            base_crit_pct: 5.0,
            base_elem_resist: 0.0,
            native_resists: [0; 4],
            damage_type: None,
            is_spell: false,
            skill_types: Vec::new(),
            deals_no_damage: false,
            is_secondary: false,
            is_squire: false,
            mana_wave: None,
        }
    }
}

impl MinionSpec {
    pub(super) fn is_companion(&self, build: &BuildSpec) -> bool {
        self.is_squire
            || crate::resolve::has_ci(&self.skill_types, "Companion")
            || crate::resolve::has_ci(&build.active_skill_types, "CreatesCompanion")
            // An untyped manual actor previews both kinds of minion.
            || (build.active_minion.is_none() && self.skill_types.is_empty())
    }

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
            base_armour: f64::from(level.armour.max(0)),
            base_evasion: f64::from(level.evasion.max(0)),
            native_resists: var.resists,
            base_aps,
            base_crit_pct: f64::from(var.attack_crit_bp) / 100.,
            ..Self::default()
        }
    }

    pub(crate) fn skill_context(&self, build: &BuildSpec, actor: TagMask) -> TagMask {
        let style = if !self.skill_types.is_empty() {
            let mask = super::skill_types_to_mask(&self.skill_types);
            let need = !mask.intersects(TagMask::ATTACK | TagMask::SPELL);
            mask | if !need {
                TagMask::NONE
            } else if self.is_spell {
                TagMask::SPELL
            } else if build.active_minion.is_some() && self.base_damages.is_some() {
                TagMask::SECONDARY
            } else {
                TagMask::ATTACK
            }
        } else if self.is_spell {
            TagMask::SPELL | TagMask::AREA
        } else {
            TagMask::ATTACK | TagMask::MELEE
        };
        let mut ctx = actor | style;
        if self.commanded {
            ctx |= TagMask::COMMAND;
        }
        ctx
    }

    pub(crate) fn max_life(&self, mv: super::ModView<'_>, ctx: TagMask) -> f64 {
        if self.is_squire {
            // Squire Strength grants no Life. Toughness replaces increases and reductions only.
            if self.life_to_toughness_pct == 0. {
                return mv.eval(ModKey::Life, ctx, self.base_life).max(0.);
            }
            let (flat, _, more, override_life, total) = mv.agg(ModKey::Life, ctx);
            return (override_life.unwrap_or((self.base_life + flat) * more) + total).max(0.);
        }
        let strength = mv.eval(ModKey::Strength, ctx, 0.).max(0.);
        mv.eval(ModKey::Life, ctx, self.base_life.max(0.) + strength * 2.)
            .max(0.)
    }

    fn damage_taken(&self, mv: super::ModView<'_>, life_ctx: TagMask, ctx: TagMask) -> f64 {
        let taken =
            mv.mult(ModKey::DamageTaken, ctx) * (1. + self.damage_taken_final_pct / 100.).max(0.);
        if self.life_to_toughness_pct == 0. {
            return taken;
        }
        let inc = mv.inc(ModKey::Life, life_ctx);
        let toughness = inc * self.life_to_toughness_pct / 10_000.;
        if toughness >= 0. {
            taken / (1. + toughness)
        } else {
            taken * (1. - toughness)
        }
    }

    pub(crate) fn resist(&self, mv: super::ModView<'_>, actor: TagMask, dt: DamageType) -> f64 {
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

    pub(crate) fn chaos_resistance(&self, mv: super::ModView<'_>, actor: TagMask) -> f64 {
        self.resist(mv, actor, DamageType::Chaos)
    }

    pub(crate) fn life_regen(&self, mv: super::ModView<'_>, actor: TagMask, max_life: f64) -> f64 {
        let regen = max_life * mv.eval(ModKey::LifeRegenPct, actor, 0.) / 100.;
        mv.eval_regen(ModKey::LifeRegen, actor, TagMask::LIFE, regen)
            .max(0.)
    }

    pub(crate) fn settle_infernal_legion(
        &self,
        mv: super::ModView<'_>,
        build: &BuildSpec,
        actor: TagMask,
        max_life: f64,
        mut put: impl FnMut(&'static str, f64),
    ) {
        let self_fire = mv.eval(ModKey::MinionSelfFireTakenPct, actor | TagMask::FIRE, 0.);
        if self_fire > 0. {
            let fire_res = self.resist(mv, actor, DamageType::Fire);
            let degen = max_life
                * (self_fire / 100.)
                * (1. - fire_res / 100.).max(0.)
                * self.damage_taken(
                    mv,
                    self.skill_context(build, actor),
                    actor | TagMask::FIRE | TagMask::DOT,
                );
            put("minion_self_fire_degen", degen);
        }
        let legion_pct = mv.eval(ModKey::InfernalLegionLifePct, actor | TagMask::FIRE, 0.);
        if legion_pct > 0. {
            let (burn_dps, _) =
                mv.unscaled_ignite(build, actor | TagMask::FIRE, max_life * (legion_pct / 100.));
            put("infernal_legion_dps", burn_dps);
        }
        let legion_radius = mv.base(ModKey::InfernalLegionRadius, actor | TagMask::AREA);
        if legion_radius > 0. {
            let burn_area = mv.mult(ModKey::AreaOfEffect, actor | TagMask::AREA);
            put(
                "infernal_legion_radius_m",
                super::area_radius(legion_radius, burn_area),
            );
        }
    }

    pub(crate) fn settle_instability(
        &self,
        mv: super::ModView<'_>,
        build: &BuildSpec,
        actor: TagMask,
        max_life: f64,
        mut put: impl FnMut(&'static str, f64),
    ) {
        let pct = mv.base(
            ModKey::MinionInstabilityPct,
            actor | TagMask::FIRE | TagMask::AREA,
        );
        if pct <= 0. || max_life <= 0. {
            return;
        }
        let exp_ctx = actor | TagMask::AREA | TagMask::SECONDARY;
        let base_dmgs = [0., max_life * (pct / 100.), 0., 0., 0.];
        let post_dmgs = mv.conversions(exp_ctx, true).map_or(base_dmgs, |table| {
            super::hit::apply_conversion_and_gain(base_dmgs, &table, None)
        });
        let blocked = mv.prohibited_damage(exp_ctx);
        let (mut dealt, ..) = super::hit::DamageTaken::new(0., 1., 0., false);
        for dt in DamageType::ALL {
            let base = post_dmgs[dt.idx()];
            if base <= 0. || TagMask::damage_ctx(dt).intersects(blocked) {
                continue;
            }
            let amount = base * mv.hit_damage_mult(exp_ctx | TagMask::damage_ctx(dt), 0.);
            dealt.draw(dt, amount, amount, 0., false);
            dealt.mitigate(mv, build, exp_ctx, dt, 0., 0.);
        }
        put("minion_instability_life_pct", pct);
        put("minion_instability_hit", dealt.expected(|v| v.iter().sum()));
    }

    pub(crate) fn settle_defences(
        &self,
        mv: super::ModView<'_>,
        build: &BuildSpec,
        actor: TagMask,
        max_life: f64,
        mut put: impl FnMut(&'static str, f64),
    ) {
        // The pack does not supply base mana regeneration or ailment thresholds.
        // Keep their multipliers separate from the known flat amount granted.
        for (name, key, tag) in [
            ("minion_mana_regen_mult", ModKey::ManaRegen, actor),
            ("minion_stun_threshold_mult", ModKey::StunThreshold, actor),
            (
                "minion_ailment_threshold_mult",
                ModKey::AilmentThreshold,
                actor,
            ),
            (
                "minion_self_ailment_duration_mult",
                ModKey::SelfAilmentDuration,
                actor | TagMask::AILMENT,
            ),
        ] {
            let factor = mv.mult(key, tag);
            if factor != 1. {
                put(name, 100. * factor);
            }
        }
        let extra_mana = mv.eval(ModKey::ManaRegen, actor, 0.);
        if extra_mana != 0. {
            put("minion_added_mana_regen", extra_mana);
        }
        let ally_armour = if mv.receives_presence() {
            build.ally_armour
        } else {
            0.
        };
        let minion_armour = mv
            .eval(
                ModKey::Armour,
                actor,
                self.base_armour.max(0.) + ally_armour,
            )
            .max(0.);
        let minion_evasion = mv
            .eval(ModKey::Evasion, actor, self.base_evasion.max(0.))
            .max(0.);
        if minion_armour > 0. {
            put("minion_armour", minion_armour);
        }
        if minion_evasion > 0. {
            put("minion_evasion", minion_evasion);
        }
        let minion_pdr = mv.base(ModKey::PhysDamageReduction, actor).clamp(0., 90.);
        if minion_pdr > 0. {
            put("minion_phys_damage_reduction_pct", minion_pdr);
        }
        let minion_extra_es =
            max_life.max(0.) * mv.base(ModKey::GainedEnergyShield, actor).max(0.) / 100.;
        if minion_extra_es > 0. {
            put("minion_max_es", minion_extra_es);
        }
    }
}

impl super::ModView<'_> {
    /// Time from one death with an idle timer. Later deaths share the same timer.
    pub(crate) fn first_revive(self) -> Option<f64> {
        let speed = self.mult(ModKey::RevivalSpeed, TagMask::MINION);
        (speed > 0.).then_some(8. / speed)
    }

    pub(crate) fn settle_minion_hit_procs(
        self,
        ctx: TagMask,
        damaging_hit: [f64; 5],
        mut put: impl FnMut(&'static str, f64),
    ) {
        let poison_tags = ctx | TagMask::POISON.ailment_ctx();
        let poison = if !self.flag(FlagId::CannotBuild, poison_tags)
            && self.contribution(ctx, TagMask::POISON, damaging_hit) > 0.
        {
            self.eval(ModKey::AilmentChance, poison_tags, 0.)
        } else {
            0.
        };
        for (name, pct) in [
            ("minion_poison_on_hit_pct", poison),
            (
                "minion_wither_on_hit_pct",
                100. * self.chance_on_hit(ctx, TagMask::WITHER),
            ),
            (
                "minion_maim_on_hit_pct",
                100. * self.chance_on_hit(ctx, TagMask::MAIM),
            ),
            (
                "minion_blind_on_hit_pct",
                100. * self.chance_on_hit(ctx, TagMask::BLIND),
            ),
            (
                "minion_knockback_on_hit_pct",
                100. * self.chance_on_hit(ctx, TagMask::KNOCKBACK),
            ),
            (
                "companion_onslaught_on_kill_pct",
                self.base(ModKey::OnKillChance, ctx | TagMask::ONSLAUGHT),
            ),
        ] {
            if pct > 0. {
                put(name, pct.min(100.));
            }
        }
        let rage_on_hit = self.rage_on_hit(ctx);
        if rage_on_hit > 0. {
            put("minion_rage_on_hit", rage_on_hit);
        }
    }

    pub(crate) fn report_minion_armour_break(
        self,
        ctx: TagMask,
        dealt_break: Option<f64>,
        mut put: impl FnMut(&'static str, f64),
    ) {
        let break_mult = self.armour_break_mult(ctx);
        let break_on_hit = dealt_break
            .unwrap_or_else(|| self.base(ModKey::ArmourBreakAmount, ctx).max(0.) * break_mult);
        if break_mult != 1.
            && (break_on_hit > 0.
                || self
                    .entries(ModKey::ArmourBreakAmount, ctx)
                    .next()
                    .is_some())
        {
            put("minion_armour_break_mult", 100. * break_mult);
        }
        if break_on_hit > 0. {
            put("minion_armour_break_on_hit", break_on_hit);
        }
    }

    /// Grants to one nearby ally, before that ally's own stats and modifiers.
    pub(super) fn presence_grants(
        self,
        armour: f64,
        row: &mut std::collections::BTreeMap<String, f64>,
    ) {
        let mut put = |name: &str, value, default| {
            if value != default {
                row.insert(name.into(), value);
            }
        };
        let might = self.unholy_might_gain();
        put("ally_unholy_might_gain_pct", might, 0.);
        let (ally_explode_pct, ally_explode_life) = self.on_kill_explosions();
        put("ally_explode_on_kill_pct", ally_explode_pct, 0.);
        put("ally_explode_enemy_life_pct", ally_explode_life, 0.);
        if let Some(extra) = self.conversions(TagMask::NONE, false) {
            for (name, dt) in crate::rules_damage::types() {
                let amount = extra.gain_all_as[dt.idx()];
                let reported = if dt == DamageType::Chaos { might } else { 0. };
                put(&format!("ally_{name}_gain_pct"), amount, reported);
            }
        }
        for (key, mode, tag, name) in crate::rules_items::presence_fields() {
            if mode == crate::AggMode::Inc {
                put(name, self.mult(key, tag) * 100., 100.);
            } else {
                let local = if key == ModKey::Armour { armour } else { 0. };
                put(name, self.base(key, tag) + local, 0.);
            }
        }
    }
}

#[derive(Debug, Clone, Default)]
pub(crate) struct MinionSummary {
    pub unavailable: Option<&'static str>,
    pub avg_hit: f64,
    pub max_life: f64,
    pub aps: f64,
    pub elem_resist: f64,
    pub chaos_resist: f64,
    pub life_regen: f64,
    pub glory_gen_mult: f64,
    pub rage_regen: f64,
}

pub(super) fn has_minion_duration(
    build: &BuildSpec,
    effects: &[(crate::SlotKind, u8, usize, crate::BoundEffect)],
) -> bool {
    build.minion.as_ref().is_some_and(|m| {
        m.mana_wave.is_some()
            || effects.iter().any(|(_, flags, _, bound)| {
                matches!(
                    bound.op,
                    crate::rules::EffectOp::Mod {
                        target,
                        key: ModKey::SkillDuration,
                        mode: crate::AggMode::Base,
                        ..
                    } if target == TargetSel::Minion
                        || (flags & (super::PKT_PLAYER | super::PKT_MINION) == super::PKT_MINION)
                        || (!m.is_secondary
                            && (flags & super::PKT_SKILL_SRC != 0)
                            && bound
                                .slot_values
                                .iter()
                                .any(|s| s.stat_id == "base_skill_effect_duration"))
                )
            })
    })
}

pub(super) fn uses_projectiles(m: &MinionSpec, build: &BuildSpec, base_ctx: TagMask) -> bool {
    !m.deals_no_damage
        && base_ctx.intersects(TagMask::PROJECTILE | TagMask::PROJECTILE_NUMBER)
        && (build.active_minion_skill_types.is_empty()
            || crate::resolve::has_ci(&build.active_minion_skill_types, "Projectile")
            || crate::resolve::has_ci(&build.active_minion_skill_types, "ProjectileNumber"))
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
    let companion = m.is_companion(build);
    let pack = crate::resolve::has_ci(&build.active_skill_types, "CreatesPackCompanion");
    if companion && !pack && order.is_some() {
        return MinionSummary {
            unavailable: Some("packleader_non_pack_companion"),
            ..Default::default()
        };
    }
    let actor = if companion {
        TagMask::MINION | TagMask::COMPANION
    } else {
        TagMask::MINION
    };
    let base_ctx = m.skill_context(build, actor);
    let mv = actors.mods.view(TargetSel::Minion, snap);
    let ev = mv.for_target(TargetSel::Enemy);
    let max_life = m.max_life(mv, base_ctx);
    if m.is_squire {
        let added = mv.eval(ModKey::Strength, base_ctx, 0.);
        if added != 0. {
            report.insert("squire_added_strength".into(), added);
        }
    }
    mv.report_ground(base_ctx, |name, value| {
        report.insert(format!("minion_{name}"), value);
    });
    let mut multiplier = |stat: &str, value| {
        if value != 100. {
            report.insert(format!("minion_{stat}_mult"), value);
        }
    };
    let movement = mv.mult(ModKey::MovementSpeed, actor | TagMask::MOVE);
    multiplier("movement_speed", movement * 100.);
    multiplier("area", mv.mult(ModKey::AreaOfEffect, base_ctx) * 100.);
    multiplier("damage_taken", m.damage_taken(mv, base_ctx, actor) * 100.);
    for (name, kind) in [
        ("stun_buildup", TagMask::STUN),
        ("pin_buildup", TagMask::PIN),
        ("freeze_buildup", TagMask::FREEZE),
        ("electrocute_buildup", TagMask::ELECTROCUTE),
    ] {
        multiplier(name, mv.buildup(base_ctx, kind));
    }
    if !m.deals_no_damage && mv.flag(FlagId::MeleeSplash, base_ctx) {
        let splash_area = mv.mult(ModKey::AreaOfEffect, base_ctx | TagMask::AREA);
        report.insert(
            "minion_splash_radius_m".into(),
            super::area_radius(15., splash_area),
        );
    }
    m.settle_infernal_legion(mv, build, actor, max_life, |name, val| {
        report.insert(name.into(), val);
    });
    if !crate::resolve::has_ci(&build.active_skill_types, "MinionsAreUndamagable") {
        m.settle_instability(mv, build, actor, max_life, |name, val| {
            report.insert(name.into(), val);
        });
    }
    if let Some((radius_dm, dur_ms)) = m.mana_wave {
        let rate = mv
            .for_target(TargetSel::Player)
            .base(ModKey::ManaWaveRegenPct, TagMask::NONE);
        // The monster grants the wave geometry and duration independently of the summon's regen roll.
        let wave_area = mv.mult(ModKey::AreaOfEffect, actor | TagMask::SPELL | TagMask::AREA);
        let wave_dur = mv.mult(ModKey::SkillDuration, actor | TagMask::SPELL);
        report.insert(
            "mana_wave_radius_m".into(),
            super::area_radius(radius_dm, wave_area),
        );
        report.insert(
            "mana_wave_duration_seconds".into(),
            dur_ms * wave_dur / 1000.,
        );
        if rate > 0. {
            report.insert("mana_wave_mana_regen_rate_pct".into(), rate);
        }
    }
    m.settle_defences(mv, build, actor, max_life, |name, val| {
        report.insert(name.into(), val);
    });
    if uses_projectiles(m, build, base_ctx) {
        let extra_proj = mv.base(ModKey::ExtraProjectileChance, base_ctx).max(0.);
        if extra_proj > 0. {
            report.insert("minion_extra_projectiles".into(), extra_proj / 100.);
        }
    }
    let own_dur = mv.base(ModKey::SkillDuration, base_ctx);
    let (base_dur, mut inc, mut more) = if m.is_secondary {
        (own_dur, 0., 1.)
    } else {
        let pv = mv.for_target(TargetSel::Player);
        let skill_ctx = super::build_skill_ctx(build, None);
        (
            own_dur.max(pv.base(ModKey::SkillDuration, skill_ctx)),
            pv.inc(ModKey::SkillDuration, skill_ctx),
            pv.more(ModKey::SkillDuration, skill_ctx),
        )
    };
    if base_dur > 0. {
        for e in mv.entries(ModKey::SkillDuration, base_ctx) {
            let Some(v) = mv.entry_value(e) else { continue };
            match e.mode {
                crate::AggMode::Inc => inc += v,
                crate::AggMode::More => more *= (1. + v / 100.).max(0.),
                _ => {}
            }
        }
        let mult = (1. + inc / 100.).max(0.) * more;
        report.insert("minion_duration_seconds".into(), base_dur * mult);
    }
    let use_squire_w = m.is_squire && !actors.settled_squire_weapons.is_empty();
    let (range, base_aps, base_crit_pct, local_pen, local_cm) = if use_squire_w {
        let n = actors.settled_squire_weapons.len() as f64;
        let (mut dmgs, mut aps_sum, mut crit_sum, mut pen, mut cm) =
            ([[0.0; 5]; 2], 0.0, 0.0, [0.0; 5], 0.0);
        for w in &actors.settled_squire_weapons {
            for i in 0..5 {
                dmgs[0][i] += w.base_min[i] / n;
                dmgs[1][i] += w.base_max[i] / n;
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
        (
            m.native_damage_range.unwrap_or([dmgs; 2]),
            m.base_aps,
            m.base_crit_pct,
            [0.0; 5],
            0.0,
        )
    };
    let crit_chance = if mv.flag(FlagId::CannotCrit, base_ctx) {
        0.0
    } else {
        let weakness = snap.var(crate::ScenarioVar::CriticalWeaknessStacks);
        ((base_crit_pct.max(0.) * mv.mult(ModKey::CritChance, base_ctx) + weakness) / 100.)
            .clamp(0., 1.)
    };
    let crit_mult = (1.0
        + (mv.eval(ModKey::CritMult, base_ctx, 100.0 + local_cm) + snap.mark.crit_mult) / 100.0)
        .max(1.0);
    let (mut dealt, ..) = super::hit::DamageTaken::new(
        crit_chance,
        crit_mult,
        0.,
        build.scenario.apply_crit_average,
    );
    let no_mit = !use_squire_w && m.base_damages.is_none() && m.damage_type.is_none();
    let conversion = mv.conversions(base_ctx, true);
    let added = DamageType::ALL.map(|dt| {
        mv.base(ModKey::Damage, base_ctx | TagMask::damage_ctx(dt))
            .max(0.)
    });
    let [post_min, post_max] = range.map(|base| {
        if m.deals_no_damage {
            return [0.; 5];
        }
        let amounts = std::array::from_fn(|i| base[i].max(0.) + added[i]);
        conversion.as_ref().map_or(amounts, |table| {
            super::hit::apply_conversion_and_gain(amounts, table, None)
        })
    });
    let mut damaging_hit = [0.; 5];
    let blocked = mv.prohibited_damage(base_ctx);
    let critical =
        super::hit::crit_factor(build.scenario.apply_crit_average, crit_chance, crit_mult);
    for dt in DamageType::ALL {
        let ctx = base_ctx | TagMask::damage_ctx(dt);
        let i = dt.idx();
        if post_max[i] <= 0. || TagMask::damage_ctx(dt) & blocked != TagMask::NONE {
            continue;
        }
        let mult = mv.hit_damage_mult(ctx, 0.) * order.filter(|_| pack).map_or(1., |o| o.damage);
        let min = post_min[i] * mult;
        let max = (post_max[i] * mult * mv.more(ModKey::DamageMax, ctx)).max(min);
        damaging_hit[i] = dealt.draw(dt, min, max, 0., false) * critical;
        if no_mit {
            dealt.settle(dt, ev, ctx, 0., |hit, _| hit);
        } else {
            dealt.mitigate(mv, build, base_ctx, dt, local_pen[dt.idx()], 0.);
        }
    }
    let avg_hit = dealt.expected(|v| v.iter().sum());
    mv.cold_ailments(base_ctx, dealt.by_type(), "minion_", report);
    if avg_hit > 0. {
        mv.settle_minion_hit_procs(base_ctx, damaging_hit, |name, val| {
            report.insert(name.into(), val);
        });
        if mv.flag(FlagId::CullingStrike, base_ctx) {
            report.insert(
                "minion_cull_threshold_pct".into(),
                (snap.base_cull_threshold() * mv.mult(ModKey::CullThreshold, base_ctx))
                    .clamp(0., 100.),
            );
        }
    }
    if !m.deals_no_damage {
        let dealt_break = mv
            .armour_break(base_ctx, &super::LocalWeaponMods::default(), &dealt)
            .0;
        mv.report_minion_armour_break(base_ctx, Some(dealt_break), |name, val| {
            report.insert(name.into(), val);
        });
        let (explode_pct, explode_life) = mv.on_kill_explosions();
        if explode_pct > 0. {
            report.insert("minion_explode_on_kill_pct".into(), explode_pct);
            report.insert("minion_explode_enemy_life_pct".into(), explode_life);
        }
    }

    let mut aps = base_aps.max(0.0) * mv.mult(ModKey::Speed, base_ctx);
    if aps > 0.0 && m.added_attack_time_ms > 0.0 {
        aps = 1.0 / (1.0 / aps + m.added_attack_time_ms / 1000.0);
    }
    if aps > 0.0
        && let Some(cd_ms) = m.cooldown_ms.filter(|&c| c > 0.0)
    {
        aps = mv.cooldown(base_ctx, Some(cd_ms), 1).limit(aps);
    }
    if pack && order.is_some_and(|o| !o.attacks) {
        aps = 0.;
    }
    let glory_gen_mult = 100.0 * mv.mult(ModKey::GloryGen, TagMask::MINION | TagMask::BANNER);
    let rage_regen = mv.eval(ModKey::RageRegen, TagMask::MINION, 0.0).max(0.0);
    MinionSummary {
        unavailable: None,
        avg_hit,
        max_life,
        aps,
        elem_resist: m.elemental_resistance(mv, actor),
        chaos_resist: m.chaos_resistance(mv, actor),
        life_regen: m.life_regen(mv, actor, max_life),
        glory_gen_mult,
        rage_regen,
    }
}
