//! Character-level named buffs, Gladiator stances, and stack counters.
use crate::calc::mod_store::ModEntry;
use crate::rules::{
    AggMode as M, ConditionKey as C, FlagId as F, ModKey as K, ModTag as Tag, NamedBuff as NB,
    ScenarioVar as V, StatRef as SR, TagMask as T, TargetSel as TS,
};

type Grant = (TS, K, M, T, f64);

const GLADIATOR_STANCES: &[(NB, C, &[Grant])] = &[
    // `T[676] BloodthirstyGladiator`: 10% faster bleed, 30% inc armour.
    (
        NB::BloodthirstyGladiator,
        C::BloodthirstyGladiator,
        &[
            (TS::Player, K::AilmentFaster, M::Inc, T::BLEED, 10.),
            (TS::Player, K::Armour, M::Inc, T::NONE, 30.),
        ],
    ),
    // `T[677] SkilledGladiator`: 10% inc skill speed, 30% inc evasion.
    (
        NB::SkilledGladiator,
        C::SkilledGladiator,
        &[
            (TS::Player, K::Speed, M::Inc, T::NONE, 10.),
            (TS::Player, K::Evasion, M::Inc, T::NONE, 30.),
        ],
    ),
    // `T[678] GladiatorsProwess`: 15% skill speed, 15% faster bleed, 30% inc armour & evasion.
    (
        NB::GladiatorsProwess,
        C::GladiatorsProwess,
        &[
            (TS::Player, K::Speed, M::Inc, T::NONE, 15.),
            (TS::Player, K::AilmentFaster, M::Inc, T::BLEED, 15.),
            (TS::Player, K::Armour, M::Inc, T::NONE, 30.),
            (TS::Player, K::Evasion, M::Inc, T::NONE, 30.),
        ],
    ),
];

// `T[669] PuppetMaster`: +10% minion command dmg, +5% command speed, -3% command move penalty,
// +2% minion move speed, +3% minion skill speed per stack, scaled by `puppet_master_effect_+%`.
const PUPPET_MASTER_GRANTS: &[Grant] = &[
    (TS::Minion, K::Damage, M::Inc, T::MINION.or(T::COMMAND), 10.),
    (TS::Player, K::Speed, M::Inc, T::COMMAND, 5.),
    (TS::Player, K::MovementPenalty, M::Inc, T::COMMAND, -3.),
    (
        TS::Minion,
        K::MovementSpeed,
        M::Inc,
        T::MINION.or(T::MOVE),
        2.,
    ),
    (TS::Minion, K::Speed, M::Inc, T::MINION, 3.),
];

fn push_all(mods: &mut super::ModStore, grants: &[Grant], tags: &[Tag]) {
    for &(target, key, mode, req, val) in grants {
        mods.add(
            target,
            key,
            ModEntry {
                skill_only: false,
                mode,
                val,
                req,
                exc: T::NONE,
                tags: tags.to_vec(),
            },
        );
    }
}

pub(in crate::calc) fn inject_actor_buffs(
    mods: &mut super::ModStore,
    snap: &super::StatSnapshot,
    has_puppet_consumer: bool,
    has_overflowing_chalice: bool,
    buffs: &[super::BuffInput],
) {
    if mods.contains(K::Flag(F::GrantExecutioner)) {
        // `T[668] Executioner`: +100% cull threshold and +100% hit damage vs low-life enemies.
        push_all(
            mods,
            &[(TS::Player, K::CullThreshold, M::Inc, T::NONE, 100.)],
            &[],
        );
        push_all(
            mods,
            &[(TS::Player, K::HitDamage, M::Inc, T::NONE, 100.)],
            &[C::EnemyLowLife.into()],
        );
    }
    for &(buff, cond, grants) in GLADIATOR_STANCES {
        if mods.contains(K::NamedBuffDuration(buff)) {
            push_all(mods, grants, &[cond.into()]);
        }
    }
    if mods.contains(K::NamedBuffDuration(NB::RedbladeFerocity))
        && mods.contains(K::RedbladePowerThreshold)
    {
        // `BD[3433] redblade_ferocity`: `shield_skills_always_crit`.
        push_all(
            mods,
            &[(
                TS::Player,
                K::Flag(F::AlwaysCrit),
                M::Flag,
                T::SHIELD_SKILL,
                1.,
            )],
            &[C::RedbladeFerocity.into()],
        );
    }

    if has_overflowing_chalice {
        // `BT[662]`/`BD[638] OverflowingChalice`: +120 Life/Mana flask charges/min, +30% Life/Mana flask recovery.
        push_all(
            mods,
            &[
                (TS::Player, K::ChargesPerMinute, M::Base, T::FLASK, 120.),
                (TS::Player, K::FlaskRecovery, M::Inc, T::FLASK, 30.),
            ],
            &[C::OverflowingChalice.into()],
        );
    }
    inject_persistent_buffs(mods, buffs);

    let (has_valour, has_dance, has_fear, glory_rate, has_puppet) = {
        let p = mods.view(TS::Player, snap);
        (
            p.base(K::StackGain(V::ValourStacks), T::NONE) > 0.,
            p.base(K::StackGain(V::DaressosDanceStacks), T::NONE) > 0.,
            p.base(K::StackGain(V::FearIncarnateStacks), T::NONE) > 0.,
            p.base(K::GloryConsumedAttackPct, T::ATTACK).max(0.),
            has_puppet_consumer && p.base(K::StackGain(V::PuppetMasterStacks), T::NONE) > 0.,
        )
    };
    if has_valour {
        // `GameConstants::MoreArmourAndEvasionPerValour = 1` (additive per stack).
        push_all(
            mods,
            &[
                (TS::Player, K::Armour, M::More, T::NONE, 1.),
                (TS::Player, K::Evasion, M::More, T::NONE, 1.),
            ],
            &[Tag::per_var(V::ValourStacks, 1.)],
        );
    }
    if has_dance {
        // `T[672] DaressosDance`: +10% of Evasion as Deflection Rating and +2% Skill Speed per stack.
        push_all(
            mods,
            &[(TS::Player, K::DeflectionRating, M::Base, T::NONE, 10.)],
            &[
                Tag::per_var(V::DaressosDanceStacks, 1.),
                Tag::PercentStat {
                    stat: SR::Evasion,
                    cap: None,
                },
            ],
        );
        push_all(
            mods,
            &[(TS::Player, K::Speed, M::Inc, T::NONE, 2.)],
            &[Tag::per_var(V::DaressosDanceStacks, 1.)],
        );
    }
    if has_fear {
        // `T[627] FearIncarnate`: +10% culling strike threshold per stack.
        push_all(
            mods,
            &[(TS::Player, K::CullThreshold, M::Inc, T::NONE, 10.)],
            &[Tag::per_var(V::FearIncarnateStacks, 1.)],
        );
    }
    if glory_rate > 0. {
        // `CSD[304]` (`BD[2866]`): shared 60% cap across all sources per Glory consumed in last 6s.
        push_all(
            mods,
            &[(TS::Player, K::Damage, M::Inc, T::ATTACK, glory_rate)],
            &[Tag::PerVar {
                var: V::GloryConsumedRecently,
                div: 1.,
                cap: Some(60.),
            }],
        );
    }
    if has_puppet {
        push_all(
            mods,
            PUPPET_MASTER_GRANTS,
            &[
                Tag::BuffGrant(SR::PuppetMasterEffect),
                Tag::per_var(V::PuppetMasterStacks, 1.),
            ],
        );
    }
}

fn inject_persistent_buffs(mods: &mut super::ModStore, buffs: &[super::BuffInput]) {
    for buff in buffs {
        if let Some([per_sec, max_seconds, cull_threshold]) = buff.attrition {
            let max_s = max_seconds.max(0.);
            let cull = cull_threshold.max(0.);
            push_all(
                mods,
                &[(TS::Player, K::HitDamage, M::More, T::NONE, per_sec)],
                &[
                    C::EnemyRareOrUnique.into(),
                    Tag::PerVar {
                        var: V::AttritionSeconds,
                        div: 1.,
                        cap: Some((per_sec * max_s).max(0.)),
                    },
                ],
            );
            if max_s >= cull {
                push_all(
                    mods,
                    &[(TS::Player, K::Flag(F::CullingStrike), M::Flag, T::NONE, 1.)],
                    &[
                        C::EnemyRareOrUnique.into(),
                        Tag::at_least(V::AttritionSeconds, cull),
                    ],
                );
            }
        }
        if buff.blood_harvest.is_some() {
            // `BD[3447] blood_harvest`: Strikes are Vampirically Boosted (+30% more Phys, 30% Phys Attack Life Leech).
            push_all(
                mods,
                &[(
                    TS::Player,
                    K::Flag(F::VampiricBoost),
                    M::Flag,
                    T::STRIKE,
                    1.,
                )],
                &[C::BloodHarvest.into()],
            );
            // `BD[3445] blood_harvest_reservation`: gain Blood Tithe instead of recovering Life from Leech.
            push_all(
                mods,
                &[(TS::Player, K::Flag(F::CannotLeech), M::Flag, T::LIFE, 1.)],
                &[Tag::Cond(C::BloodHarvest, true)],
            );
        }
    }
}

impl super::StatSnapshot {
    fn clamp_stacks(
        &mut self,
        var: V,
        cap: f64,
        active_key: &'static str,
        max_key: &'static str,
    ) -> f64 {
        let stacks = self.var(var).floor().clamp(0., cap);
        self.vars.insert(var, stacks);
        self.skill_use
            .extend([(active_key.into(), stacks), (max_key.into(), cap)]);
        stacks
    }

    fn settle_gladiator_stances(&mut self, mods: &super::ModStore, buff_dur: f64) {
        let (blood_dur, sand_dur, prowess_dur) = {
            let p = mods.view(TS::Player, self);
            (
                p.base(K::NamedBuffDuration(NB::BloodthirstyGladiator), T::NONE),
                p.base(K::NamedBuffDuration(NB::SkilledGladiator), T::NONE),
                p.base(K::NamedBuffDuration(NB::GladiatorsProwess), T::NONE),
            )
        };
        if blood_dur <= 0. {
            self.conditions.remove(&C::BloodthirstyGladiator);
        }
        if sand_dur <= 0. {
            self.conditions.remove(&C::SkilledGladiator);
        }
        if prowess_dur <= 0. {
            self.conditions.remove(&C::GladiatorsProwess);
        } else if self.has_cond(C::BloodthirstyGladiator) && self.has_cond(C::SkilledGladiator) {
            self.conditions.insert(C::GladiatorsProwess);
        }
        if self.has_cond(C::GladiatorsProwess) {
            self.conditions.remove(&C::BloodthirstyGladiator);
            self.conditions.remove(&C::SkilledGladiator);
        }
        for (name, base_s) in [
            ("bloodthirsty_gladiator_duration_seconds", blood_dur),
            ("skilled_gladiator_duration_seconds", sand_dur),
            ("gladiators_prowess_duration_seconds", prowess_dur),
        ] {
            if base_s > 0. {
                self.skill_use.insert(name.into(), base_s * buff_dur);
            }
        }
    }

    pub(in crate::calc) fn settle_stacks(
        &mut self,
        mods: &super::ModStore,
        has_puppet_consumer: bool,
        has_overflowing_chalice: bool,
        has_blood_harvest: bool,
    ) {
        if !has_overflowing_chalice {
            self.conditions.remove(&C::OverflowingChalice);
        }
        if !has_blood_harvest {
            self.conditions.remove(&C::BloodHarvest);
        }
        if let Some(secs) = self.vars.get_mut(&V::AttritionSeconds) {
            *secs = if secs.is_finite() {
                secs.floor().max(0.)
            } else {
                0.
            };
        }
        self.max_rage = mods
            .view(TS::Player, self)
            .eval(K::MaxRage, T::NONE, self.constants.base_maximum_rage)
            .floor()
            .max(0.);
        if self.has_cond(C::AtMaxRage) {
            self.vars.entry(V::Rage).or_insert(self.max_rage);
        }
        let rage = self.var(V::Rage).floor().clamp(0., self.max_rage);
        let reached = self.max_rage > 0. && rage == self.max_rage;
        if self.vars.contains_key(&V::Rage) {
            let lose = mods
                .view(TS::Player, self)
                .flag(F::LoseRageAtMaximum, T::NONE);
            let lost = if reached && lose { rage } else { 0. };
            if lose {
                self.skill_use.insert("rage_lost_at_max".into(), lost);
            }
            self.vars.insert(V::Rage, rage - lost);
            self.set_condition(C::AtMaxRage, reached && !lose);
        }

        let (jade_cap, jade_interval) = {
            let p = mods.view(TS::Player, self);
            (
                p.base(K::StackLimit(V::JadeStacks), T::NONE),
                p.base(K::StackInterval(V::JadeStacks), T::NONE),
            )
        };
        if jade_cap > 0. {
            self.clamp_stacks(V::JadeStacks, jade_cap, "jade_stacks", "max_jade_stacks");
            self.skill_use
                .insert("jade_buildup_seconds".into(), jade_interval);
        }

        let p = mods.view(TS::Player, self);
        let cap = p.base(K::StackLimit(V::MountainTeachings), T::NONE);
        if cap > 0. {
            let duration = p.eval(K::BuffDuration, T::TEACHINGS, 0.);
            let age = V::SecondsSinceMountainTeaching;
            let active = self
                .vars
                .get(&V::MountainTeachings)
                .copied()
                .unwrap_or_else(|| f64::from(self.has_cond(C::HasStoneSkin)));
            let stacks = if self.vars.contains_key(&age) && !self.within(age, duration) {
                0.
            } else {
                active.floor().clamp(0., cap)
            };
            let gain = (p.base(K::OnImmobiliseChance, T::TEACHINGS) / 100.).clamp(0., cap - stacks);
            self.set_condition(C::HasStoneSkin, stacks > 0.);
            self.skill_use.extend([
                ("mountain_teachings".into(), stacks),
                ("teachings_per_power".into(), gain),
                ("teaching_expiry_seconds".into(), duration),
                ("max_teachings".into(), cap),
            ]);
        }

        let buff_dur = mods.view(TS::Player, self).mult(K::BuffDuration, T::NONE);
        self.settle_gladiator_stances(mods, buff_dur);

        let (valour_gain, valour_cap) = {
            let p = mods.view(TS::Player, self);
            (
                p.base(K::StackGain(V::ValourStacks), T::NONE),
                p.eval(K::StackLimit(V::ValourStacks), T::NONE, 40.)
                    .floor()
                    .max(0.),
            )
        };
        if valour_gain > 0. {
            self.clamp_stacks(
                V::ValourStacks,
                valour_cap,
                "valour_stacks",
                "max_valour_stacks",
            );
            self.skill_use
                .insert("valour_per_10_glory".into(), valour_gain);
        }

        let (dance_gain, dance_loss) = {
            let p = mods.view(TS::Player, self);
            (
                p.base(K::StackGain(V::DaressosDanceStacks), T::NONE),
                p.base(K::StackLoss(V::DaressosDanceStacks), T::NONE),
            )
        };
        if dance_gain > 0. {
            // `BD[3350] daressos_dance` fixed stack limit is 10.
            self.clamp_stacks(
                V::DaressosDanceStacks,
                10.,
                "daressos_dance_stacks",
                "max_daressos_dance_stacks",
            );
            self.skill_use
                .insert("daressos_dance_per_frenzy_consumed".into(), dance_gain);
        }
        if dance_loss > 0. {
            self.skill_use
                .insert("daressos_dance_lost_on_hit_taken".into(), dance_loss);
        }

        if mods
            .view(TS::Player, self)
            .base(K::StackGain(V::FearIncarnateStacks), T::NONE)
            > 0.
        {
            // `BD[3091] fear_incarnate_buff` (`T[627]`, dur=10s) fixed stack limit is 20.
            self.clamp_stacks(
                V::FearIncarnateStacks,
                20.,
                "fear_incarnate_stacks",
                "max_fear_incarnate_stacks",
            );
            self.skill_use
                .insert("fear_incarnate_duration_seconds".into(), 10. * buff_dur);
        }

        let (pm_chance, pm_cap, pm_effect) = {
            let p = mods.view(TS::Player, self);
            (
                p.base(K::StackGain(V::PuppetMasterStacks), T::NONE),
                p.eval(K::StackLimit(V::PuppetMasterStacks), T::NONE, 5.)
                    .floor()
                    .max(0.),
                p.mult(K::PuppetMasterEffect, T::NONE).max(0.),
            )
        };
        if has_puppet_consumer && pm_chance > 0. {
            // Baseline Puppet Master cap is 5 stacks (`BD[1261]`, `virtual_max_puppet_master_stacks`).
            self.puppet_master_effect = pm_effect;
            self.clamp_stacks(
                V::PuppetMasterStacks,
                pm_cap,
                "puppet_master_stacks",
                "max_puppet_master_stacks",
            );
            if pm_effect != 1. {
                self.skill_use
                    .insert("puppet_master_effect_mult".into(), 100. * pm_effect);
            }
            self.skill_use
                .insert("puppet_master_on_command_pct".into(), pm_chance);
        }
    }
}
