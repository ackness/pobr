//! Character-level named buffs, Gladiator stances, and stack counters.
mod stacks;

use crate::calc::{ModStore, ModView, mod_store::ModEntry};
use crate::resolve::UnsupLog;
use crate::rules::{
    AdaptationStat as A, AggMode as M, ConditionKey as C, CoverageGate, FlagId as F, ModKey as K,
    ModTag as Tag, NamedBuff as NB, ScenarioVar as V, StatRef as SR, TagMask as T, TargetSel as TS,
};

type Grant = (TS, K, M, T, f64);

const GLADIATOR_STANCES: [(NB, C, &str, &[Grant]); 3] = [
    // `T[676] BloodthirstyGladiator`: 10% faster bleed, 30% inc armour.
    (
        NB::BloodthirstyGladiator,
        C::BloodthirstyGladiator,
        "bloodthirsty_gladiator_duration_seconds",
        &[
            (TS::Player, K::AilmentFaster, M::Inc, T::BLEED, 10.),
            (TS::Player, K::Armour, M::Inc, T::NONE, 30.),
        ],
    ),
    // `T[677] SkilledGladiator`: 10% inc skill speed, 30% inc evasion.
    (
        NB::SkilledGladiator,
        C::SkilledGladiator,
        "skilled_gladiator_duration_seconds",
        &[
            (TS::Player, K::Speed, M::Inc, T::NONE, 10.),
            (TS::Player, K::Evasion, M::Inc, T::NONE, 30.),
        ],
    ),
    // `T[678] GladiatorsProwess`: 15% skill speed, 15% faster bleed, 30% inc armour & evasion.
    (
        NB::GladiatorsProwess,
        C::GladiatorsProwess,
        "gladiators_prowess_duration_seconds",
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

impl ModStore {
    fn grant_player(&mut self, key: K, mode: M, req: T, value: f64, tags: &[Tag]) {
        push_all(self, &[(TS::Player, key, mode, req, value)], tags);
    }
}

impl ModView<'_> {
    fn stack_gain(self, var: V) -> f64 {
        self.base(K::StackGain(var), T::NONE)
    }

    fn stack_limit(self, var: V, base: f64) -> f64 {
        self.eval(K::StackLimit(var), T::NONE, base).floor().max(0.)
    }
}

fn push_all(mods: &mut ModStore, grants: &[Grant], tags: &[Tag]) {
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

const ADAPTATION_SLOTS: [(T, V, &str); 3] = [
    (T::FIRE, V::FireAdaptations, "fire_adaptations"),
    (T::COLD, V::ColdAdaptations, "cold_adaptations"),
    (
        T::LIGHTNING,
        V::LightningAdaptations,
        "lightning_adaptations",
    ),
];

struct AdaptationState {
    has_source: bool,
    max_stacks: f64,
    effect_mult: f64,
    per_matching: f64,
    duration_s: Option<f64>,
    bonuses: [f64; 3],
    counts: [f64; 3],
    invalid_vars: [bool; 3],
    invalid_total: bool,
}

impl AdaptationState {
    fn read(mods: &ModStore, snap: &super::StatSnapshot) -> Self {
        let p = mods.view(TS::Player, snap);
        let has_source = p.base(K::Adaptation(A::GainOnHit), T::NONE) > 0.;
        // Default Adaptation cap is 3 (`KeywordPopups`); `base_max_adaptations` overrides the base
        // without stacking across sources, and `max_adaptations_+` adds via `AggMode::Total`.
        let max_stacks = if has_source {
            p.eval(K::Adaptation(A::Max), T::NONE, 3.).floor().max(0.)
        } else {
            0.
        };
        let effect_mult = if p.flag(F::DoubleAdaptationEffect, T::NONE) {
            2.
        } else {
            1.
        };
        let per_matching = p.base(K::Adaptation(A::DamageTakenPerStack), T::NONE);
        let dur_base = p.base(K::Adaptation(A::Duration), T::NONE);
        // `BD[1750..1752]` (`fire/cold/lightning_adaptation`) use category 18 (not Buff category 1),
        // so duration scales only with `adaptation_duration_+%`, not generic player buff duration.
        let duration_s =
            (dur_base > 0.).then(|| p.eval(K::Adaptation(A::Duration), T::NONE, 0.).max(0.));

        let mut counts = [0.; 3];
        let mut invalid_vars = [false; 3];
        for (i, &(_, var, _)) in ADAPTATION_SLOTS.iter().enumerate() {
            let Some(&raw) = snap.vars.get(&var) else {
                continue;
            };
            if raw.is_finite() && raw >= 0. && raw.fract() == 0. {
                counts[i] = raw;
            } else {
                invalid_vars[i] = true;
            }
        }
        let total: f64 = counts.iter().sum();
        let any_invalid_var = invalid_vars.iter().any(|&bad| bad);
        let invalid_total = !any_invalid_var && total > 0. && (!has_source || total > max_stacks);

        let [fire, cold, lightning] = counts;
        Self {
            has_source,
            max_stacks,
            effect_mult,
            per_matching,
            duration_s,
            bonuses: [
                p.base(K::Adaptation(A::DamagePerFire), T::NONE) * fire,
                p.base(K::Adaptation(A::SpeedPerCold), T::NONE) * cold,
                p.base(K::Adaptation(A::CritPerLightning), T::NONE) * lightning,
            ],
            counts,
            invalid_vars,
            invalid_total,
        }
    }

    fn is_valid(&self) -> bool {
        !self.invalid_total && !self.invalid_vars.iter().any(|&bad| bad)
    }
}

fn inject_adaptation(mods: &mut ModStore, snap: &super::StatSnapshot, gate: &mut CoverageGate) {
    let state = AdaptationState::read(mods, snap);
    for (bad, &(_, _, key)) in state.invalid_vars.into_iter().zip(&ADAPTATION_SLOTS) {
        if bad {
            gate.unsupported
                .log0("scenario", key, "invalid_event_input");
        }
    }
    if state.invalid_total {
        gate.unsupported
            .log0("scenario", "adaptations", "invalid_event_input");
    }
    if !state.has_source || !state.is_valid() {
        return;
    }

    if state.per_matching != 0. {
        for (&(elem, _, _), count) in ADAPTATION_SLOTS.iter().zip(state.counts) {
            if count <= 0. {
                continue;
            }
            // Clamp at -100% so excessive stacks never invert `DamageTaken` into a negative factor.
            let pct = (state.per_matching * state.effect_mult * count).max(-100.);
            mods.grant_player(K::DamageTaken, M::More, elem, pct, &[]);
        }
    }

    let [fire, cold, lightning] = state.counts;
    let [damage, speed, crit] = state.bonuses;
    if damage != 0. && fire > 0. {
        mods.grant_player(K::Damage, M::Inc, T::NONE, damage, &[]);
    }
    if speed != 0. && cold > 0. {
        for tag in [T::ATTACK, T::SPELL] {
            mods.grant_player(K::Speed, M::Inc, tag, speed, &[]);
        }
    }
    if crit != 0. && lightning > 0. {
        mods.grant_player(K::CritChance, M::Inc, T::NONE, crit, &[]);
    }
}

pub(in crate::calc) fn inject_actor_buffs(
    mods: &mut ModStore,
    snap: &super::StatSnapshot,
    buffs: &[super::BuffInput],
    has_puppet_consumer: bool,
    gate: &mut CoverageGate,
) {
    if mods.contains(K::Flag(F::GrantExecutioner)) {
        // `T[668] Executioner`: +100% cull threshold and +100% hit damage vs low-life enemies.
        mods.grant_player(K::CullThreshold, M::Inc, T::NONE, 100., &[]);
        mods.grant_player(
            K::HitDamage,
            M::Inc,
            T::NONE,
            100.,
            &[C::EnemyLowLife.into()],
        );
    }
    for (buff, cond, _, grants) in GLADIATOR_STANCES {
        if mods.contains(K::NamedBuffDuration(buff)) {
            push_all(mods, grants, &[cond.into()]);
        }
    }
    if mods.contains(K::NamedBuffDuration(NB::RedbladeFerocity))
        && mods.contains(K::RedbladePowerThreshold)
    {
        // `BD[3433] redblade_ferocity`: `shield_skills_always_crit`.
        mods.grant_player(
            K::Flag(F::AlwaysCrit),
            M::Flag,
            T::SHIELD_SKILL,
            1.,
            &[C::RedbladeFerocity.into()],
        );
    }

    if mods.contains(K::NamedBuffDuration(NB::OverflowingChalice))
        || buffs.iter().any(super::BuffInput::has_overflowing_chalice)
    {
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
    if mods.contains(K::Flag(F::SandsOfTime)) {
        let (speed, area) = crate::plugins::sands_of_time(snap.var(V::SecondsSinceSandsOfTime));
        push_all(
            mods,
            &[
                (TS::Player, K::Speed, M::Inc, T::NONE, speed),
                (TS::Player, K::AreaOfEffect, M::Inc, T::NONE, area),
            ],
            &[],
        );
    }
    inject_persistent_buffs(mods, buffs, snap);
    inject_stack_buffs(mods, snap, has_puppet_consumer);
    inject_adaptation(mods, snap, gate);
}

fn inject_stack_buffs(mods: &mut ModStore, snap: &super::StatSnapshot, has_puppet_consumer: bool) {
    let (has_valour, has_dance, has_fear, glory_rate, has_puppet, has_defiler) = {
        let p = mods.view(TS::Player, snap);
        (
            p.stack_gain(V::ValourStacks) > 0.
                || p.base(K::StackInterval(V::ValourStacks), T::NONE) > 0.,
            p.stack_gain(V::DaressosDanceStacks) > 0.,
            p.stack_gain(V::FearIncarnateStacks) > 0.,
            p.base(K::GloryConsumedAttackPct, T::ATTACK).max(0.),
            has_puppet_consumer && p.stack_gain(V::PuppetMasterStacks) > 0.,
            p.base(K::StackInterval(V::DefilerStacks), T::NONE) > 0.
                || p.stack_gain(V::DefilerStacks) > 0.,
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
        mods.grant_player(
            K::DeflectionRating,
            M::Base,
            T::NONE,
            10.,
            &[
                Tag::per_var(V::DaressosDanceStacks, 1.),
                Tag::PercentStat {
                    stat: SR::Evasion,
                    cap: None,
                },
            ],
        );
        mods.grant_player(
            K::Speed,
            M::Inc,
            T::NONE,
            2.,
            &[Tag::per_var(V::DaressosDanceStacks, 1.)],
        );
    }
    if has_fear {
        // `T[627] FearIncarnate`: +10% culling strike threshold per stack.
        mods.grant_player(
            K::CullThreshold,
            M::Inc,
            T::NONE,
            10.,
            &[Tag::per_var(V::FearIncarnateStacks, 1.)],
        );
    }
    if glory_rate > 0. {
        // `CSD[304]` (`BD[2866]`): shared 60% cap across all sources per Glory consumed in last 6s.
        mods.grant_player(
            K::Damage,
            M::Inc,
            T::ATTACK,
            glory_rate,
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
    if has_defiler {
        // `KeywordPopups[Defiler]`: having any amount of Defiler grants 10% more Physical Spell
        // damage (scaled by `bones_buff_effect_+%`, independent of stack count).
        mods.grant_player(
            K::Damage,
            M::More,
            T::SPELL | T::PHYS,
            10.,
            &[
                Tag::at_least(V::DefilerStacks, 1.),
                Tag::BuffGrant(SR::DefilerEffect),
            ],
        );
    }
}

fn inject_persistent_buffs(
    mods: &mut ModStore,
    buffs: &[super::BuffInput],
    snap: &super::StatSnapshot,
) {
    for buff in buffs {
        if let Some([per_sec, max_seconds, cull_threshold]) = buff.attrition {
            let max_s = max_seconds.max(0.);
            let cull = cull_threshold.max(0.);
            mods.grant_player(
                K::HitDamage,
                M::More,
                T::NONE,
                per_sec,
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
                mods.grant_player(
                    K::Flag(F::CullingStrike),
                    M::Flag,
                    T::NONE,
                    1.,
                    &[
                        C::EnemyRareOrUnique.into(),
                        Tag::at_least(V::AttritionSeconds, cull),
                    ],
                );
            }
        }
        if buff.blood_harvest.is_some() {
            // `BD[3447] blood_harvest`: Strikes are Vampirically Boosted (+30% more Phys, 30% Phys Attack Life Leech).
            mods.grant_player(
                K::Flag(F::VampiricBoost),
                M::Flag,
                T::STRIKE,
                1.,
                &[C::BloodHarvest.into()],
            );
            // `BD[3445] blood_harvest_reservation`: gain Blood Tithe instead of recovering Life from Leech.
            mods.grant_player(
                K::Flag(F::CannotLeech),
                M::Flag,
                T::LIFE,
                1.,
                &[Tag::Cond(C::BloodHarvest, true)],
            );
        }
    }
    // The strongest active source wins. A lower-tier buff can expire sooner.
    let sources = buffs.iter().filter_map(|b| b.local.mysticism);
    let lingering = sources
        .clone()
        .filter(|&(_, time)| snap.within(V::SecondsSinceLeavingFullEs, time));
    let full = [C::OnFullEs.into()];
    let after = [
        Tag::Cond(C::OnFullEs, true),
        Tag::StatThresh {
            stat: SR::MaxEs,
            op: crate::CmpOp::Gt,
            val: 0.,
        },
    ];
    for (bonus, tags) in [
        (sources.map(|x| x.0).reduce(f64::max), full.as_slice()),
        (lingering.map(|x| x.0).reduce(f64::max), after.as_slice()),
    ] {
        let Some(more_spell) = bonus else { continue };
        push_all(
            mods,
            &[
                (TS::Player, K::Damage, M::More, T::SPELL, more_spell),
                (TS::Player, K::Flag(F::SpellsCostEs), M::Flag, T::SPELL, 1.),
            ],
            tags,
        );
    }
}
