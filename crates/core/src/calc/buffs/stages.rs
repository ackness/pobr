//! Stacks have independent capacities, generation periods and observed counts.
use super::{BTreeMap, BuffInput, GamePack, UnsupLog};
use crate::{BuildSpec, ScenarioVar as V};

pub(in crate::calc) fn inject_actor_buffs(mods: &mut super::ModStore, snap: &super::StatSnapshot) {
    use crate::calc::mod_store::ModEntry;
    use crate::rules::{
        AggMode as M, ConditionKey as C, FlagId as F, ModKey as K, ModTag as Tag, NamedBuff as NB,
        StatRef as SR, TagMask as T, TargetSel as TS,
    };
    fn push(
        mods: &mut super::ModStore,
        target: TS,
        key: K,
        mode: M,
        req: T,
        val: f64,
        tags: Vec<Tag>,
    ) {
        mods.add(
            target,
            key,
            ModEntry {
                skill_only: false,
                mode,
                val,
                req,
                exc: T::NONE,
                tags,
            },
        );
    }
    if mods.contains(K::Flag(F::GrantExecutioner)) {
        // `T[668] Executioner`: +100% cull threshold and +100% damage vs low-life enemies.
        push(
            mods,
            TS::Player,
            K::CullThreshold,
            M::Inc,
            T::NONE,
            100.,
            vec![],
        );
        push(
            mods,
            TS::Player,
            K::HitDamage,
            M::Inc,
            T::NONE,
            100.,
            vec![C::EnemyLowLife.into()],
        );
    }
    if mods.contains(K::NamedBuffDuration(NB::BloodthirstyGladiator)) {
        // `T[676] BloodthirstyGladiator`: 10% faster bleed, 30% inc armour.
        let cond = vec![C::BloodthirstyGladiator.into()];
        push(
            mods,
            TS::Player,
            K::AilmentFaster,
            M::Inc,
            T::BLEED,
            10.,
            cond.clone(),
        );
        push(mods, TS::Player, K::Armour, M::Inc, T::NONE, 30., cond);
    }
    if mods.contains(K::NamedBuffDuration(NB::SkilledGladiator)) {
        // `T[677] SkilledGladiator`: 10% inc skill speed, 30% inc evasion.
        let cond = vec![C::SkilledGladiator.into()];
        push(
            mods,
            TS::Player,
            K::Speed,
            M::Inc,
            T::NONE,
            10.,
            cond.clone(),
        );
        push(mods, TS::Player, K::Evasion, M::Inc, T::NONE, 30., cond);
    }
    if mods.contains(K::NamedBuffDuration(NB::GladiatorsProwess)) {
        // `T[678] GladiatorsProwess`: 15% skill speed, 15% faster bleed, 30% inc armour & evasion.
        let cond = vec![C::GladiatorsProwess.into()];
        push(
            mods,
            TS::Player,
            K::Speed,
            M::Inc,
            T::NONE,
            15.,
            cond.clone(),
        );
        push(
            mods,
            TS::Player,
            K::AilmentFaster,
            M::Inc,
            T::BLEED,
            15.,
            cond.clone(),
        );
        push(
            mods,
            TS::Player,
            K::Armour,
            M::Inc,
            T::NONE,
            30.,
            cond.clone(),
        );
        push(mods, TS::Player, K::Evasion, M::Inc, T::NONE, 30., cond);
    }
    if mods.contains(K::NamedBuffDuration(NB::RedbladeFerocity))
        && mods.contains(K::RedbladePowerThreshold)
    {
        // `BD[3433] redblade_ferocity`: `shield_skills_always_crit`.
        push(
            mods,
            TS::Player,
            K::Flag(F::AlwaysCrit),
            M::Flag,
            T::SHIELD_SKILL,
            1.,
            vec![C::RedbladeFerocity.into()],
        );
    }
    if mods.contains(K::StackGain(V::ValourStacks)) || mods.contains(K::StackLimit(V::ValourStacks))
    {
        // `GameConstants::MoreArmourAndEvasionPerValour = 1` (additive per stack).
        let per = vec![Tag::per_var(V::ValourStacks, 1.)];
        push(
            mods,
            TS::Player,
            K::Armour,
            M::More,
            T::NONE,
            1.,
            per.clone(),
        );
        push(mods, TS::Player, K::Evasion, M::More, T::NONE, 1., per);
    }
    if mods.contains(K::StackGain(V::DaressosDanceStacks)) {
        // `T[672] DaressosDance`: +10% of Evasion as Deflection Rating and +2% Skill Speed per stack.
        push(
            mods,
            TS::Player,
            K::DeflectionRating,
            M::Base,
            T::NONE,
            10.,
            vec![
                Tag::per_var(V::DaressosDanceStacks, 1.),
                Tag::PercentStat {
                    stat: SR::Evasion,
                    cap: None,
                },
            ],
        );
        push(
            mods,
            TS::Player,
            K::Speed,
            M::Inc,
            T::NONE,
            2.,
            vec![Tag::per_var(V::DaressosDanceStacks, 1.)],
        );
    }
    if mods.contains(K::StackGain(V::FearIncarnateStacks)) {
        // `T[627] FearIncarnate`: +10% culling strike threshold per stack.
        push(
            mods,
            TS::Player,
            K::CullThreshold,
            M::Inc,
            T::NONE,
            10.,
            vec![Tag::per_var(V::FearIncarnateStacks, 1.)],
        );
    }
    if mods.contains(K::GloryConsumedAttackPct) {
        // `CSD[304]` (`BD[2866]`): shared 60% cap across all sources per Glory consumed in last 6s.
        let rate = mods
            .view(TS::Player, snap)
            .base(K::GloryConsumedAttackPct, T::ATTACK)
            .max(0.);
        if rate > 0. {
            push(
                mods,
                TS::Player,
                K::Damage,
                M::Inc,
                T::ATTACK,
                rate,
                vec![Tag::PerVar {
                    var: V::GloryConsumedRecently,
                    div: 1.,
                    cap: Some(60.),
                }],
            );
        }
    }
    if mods.contains(K::StackGain(V::PuppetMasterStacks))
        || mods.contains(K::StackLimit(V::PuppetMasterStacks))
        || mods.contains(K::PuppetMasterEffect)
    {
        // `T[669] PuppetMaster`: +10% minion command dmg, +5% command speed, -3% command move penalty,
        // +2% minion move speed, +3% minion skill speed per stack, scaled by `puppet_master_effect_+%`.
        let tags = vec![
            Tag::BuffGrant(SR::PuppetMasterEffect),
            Tag::per_var(V::PuppetMasterStacks, 1.),
        ];
        push(
            mods,
            TS::Minion,
            K::Damage,
            M::Inc,
            T::MINION | T::COMMAND,
            10.,
            tags.clone(),
        );
        push(
            mods,
            TS::Player,
            K::Speed,
            M::Inc,
            T::COMMAND,
            5.,
            tags.clone(),
        );
        push(
            mods,
            TS::Player,
            K::MovementPenalty,
            M::Inc,
            T::COMMAND,
            -3.,
            tags.clone(),
        );
        push(
            mods,
            TS::Minion,
            K::MovementSpeed,
            M::Inc,
            T::MINION | T::MOVE,
            2.,
            tags.clone(),
        );
        push(mods, TS::Minion, K::Speed, M::Inc, T::MINION, 3., tags);
    }
}

impl super::StatSnapshot {
    pub(in crate::calc) fn settle_stacks(&mut self, mods: &super::ModStore) {
        use crate::{ConditionKey as C, ModKey as K, TagMask as T, TargetSel::Player};
        self.max_rage = mods
            .view(Player, self)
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
                .view(Player, self)
                .flag(crate::FlagId::LoseRageAtMaximum, T::NONE);
            let lost = if reached && lose { rage } else { 0. };
            if lose {
                self.skill_use.insert("rage_lost_at_max".into(), lost);
            }
            self.vars.insert(V::Rage, rage - lost);
            self.set_condition(C::AtMaxRage, reached && !lose);
        }
        let p = mods.view(Player, self);
        let jade_cap = p.base(K::StackLimit(V::JadeStacks), T::NONE);
        if jade_cap > 0. {
            let interval = p.base(K::StackInterval(V::JadeStacks), T::NONE);
            let stacks = self.var(V::JadeStacks).floor().clamp(0., jade_cap);
            self.vars.insert(V::JadeStacks, stacks);
            self.skill_use.extend([
                ("jade_stacks".into(), stacks),
                ("max_jade_stacks".into(), jade_cap),
                ("jade_buildup_seconds".into(), interval),
            ]);
        }
        let p = mods.view(Player, self);
        let tag = T::TEACHINGS;
        let cap = p.base(K::StackLimit(V::MountainTeachings), T::NONE);
        if cap > 0. {
            let duration = p.eval(K::BuffDuration, tag, 0.);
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
            let gain = (p.base(K::OnImmobiliseChance, tag) / 100.).clamp(0., cap - stacks);
            self.set_condition(C::HasStoneSkin, stacks > 0.);
            self.skill_use.extend([
                ("mountain_teachings".into(), stacks),
                ("teachings_per_power".into(), gain),
                ("teaching_expiry_seconds".into(), duration),
                ("max_teachings".into(), cap),
            ]);
        }

        let p = mods.view(Player, self);
        let buff_dur = p.mult(K::BuffDuration, T::NONE);
        let blood_dur = p.base(
            K::NamedBuffDuration(crate::rules::NamedBuff::BloodthirstyGladiator),
            T::NONE,
        );
        let sand_dur = p.base(
            K::NamedBuffDuration(crate::rules::NamedBuff::SkilledGladiator),
            T::NONE,
        );
        let prowess_dur = p.base(
            K::NamedBuffDuration(crate::rules::NamedBuff::GladiatorsProwess),
            T::NONE,
        );
        if prowess_dur > 0.
            && self.has_cond(C::BloodthirstyGladiator)
            && self.has_cond(C::SkilledGladiator)
        {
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

        let p = mods.view(Player, self);
        let valour_gain = p.base(K::StackGain(V::ValourStacks), T::NONE);
        if valour_gain > 0. || mods.contains(K::StackLimit(V::ValourStacks)) {
            let cap = p
                .eval(K::StackLimit(V::ValourStacks), T::NONE, 40.)
                .floor()
                .max(0.);
            let stacks = self.var(V::ValourStacks).floor().clamp(0., cap);
            self.vars.insert(V::ValourStacks, stacks);
            self.skill_use.extend([
                ("valour_stacks".into(), stacks),
                ("max_valour_stacks".into(), cap),
            ]);
            if valour_gain > 0. {
                self.skill_use
                    .insert("valour_per_10_glory".into(), valour_gain);
            }
        }

        let p = mods.view(Player, self);
        let dance_gain = p.base(K::StackGain(V::DaressosDanceStacks), T::NONE);
        let dance_loss = p.base(K::StackLoss(V::DaressosDanceStacks), T::NONE);
        if dance_gain > 0. {
            // `BD[3350] daressos_dance` fixed stack limit is 10.
            let cap = 10.;
            let stacks = self.var(V::DaressosDanceStacks).floor().clamp(0., cap);
            self.vars.insert(V::DaressosDanceStacks, stacks);
            self.skill_use.extend([
                ("daressos_dance_stacks".into(), stacks),
                ("max_daressos_dance_stacks".into(), cap),
                ("daressos_dance_per_frenzy_consumed".into(), dance_gain),
            ]);
        }
        if dance_loss > 0. {
            self.skill_use
                .insert("daressos_dance_lost_on_hit_taken".into(), dance_loss);
        }

        let p = mods.view(Player, self);
        if p.base(K::StackGain(V::FearIncarnateStacks), T::NONE) > 0. {
            // `BD[3091] fear_incarnate_buff` (`T[627]`, dur=10s) fixed stack limit is 20.
            let cap = 20.;
            let stacks = self.var(V::FearIncarnateStacks).floor().clamp(0., cap);
            self.vars.insert(V::FearIncarnateStacks, stacks);
            self.skill_use.extend([
                ("fear_incarnate_stacks".into(), stacks),
                ("max_fear_incarnate_stacks".into(), cap),
                ("fear_incarnate_duration_seconds".into(), 10. * buff_dur),
            ]);
        }

        let p = mods.view(Player, self);
        let pm_chance = p.base(K::StackGain(V::PuppetMasterStacks), T::NONE);
        let has_pm = pm_chance > 0.
            || mods.contains(K::StackLimit(V::PuppetMasterStacks))
            || mods.contains(K::PuppetMasterEffect);
        if has_pm {
            // Baseline Puppet Master cap is 5 stacks (`BD[1261]`, `virtual_max_puppet_master_stacks`).
            let cap = p
                .eval(K::StackLimit(V::PuppetMasterStacks), T::NONE, 5.)
                .floor()
                .max(0.);
            let effect = p.mult(K::PuppetMasterEffect, T::NONE).max(0.);
            let stacks = self.var(V::PuppetMasterStacks).floor().clamp(0., cap);
            self.puppet_master_effect = effect;
            self.vars.insert(V::PuppetMasterStacks, stacks);
            self.skill_use.extend([
                ("puppet_master_stacks".into(), stacks),
                ("max_puppet_master_stacks".into(), cap),
            ]);
            if effect != 1. {
                self.skill_use
                    .insert("puppet_master_effect_mult".into(), 100. * effect);
            }
            if pm_chance > 0. {
                self.skill_use
                    .insert("puppet_master_on_command_pct".into(), pm_chance);
            }
        }
    }
}

const STACK_TIME: &str = "base_active_skill_buff_stack_gain_frequency_ms";
const MOTES: [(V, &str); 3] = [
    (V::StrengthMotes, "strength"),
    (V::DexterityMotes, "dexterity"),
    (V::IntelligenceMotes, "intelligence"),
];

pub(super) enum Cycle {
    Motes(f64, [f64; 3]),
    Stages(Option<V>, f64, Option<f64>),
    Shrouds(f64),
    Periodic {
        ms: f64,
        cap: f64,
        peak: &'static str,
    },
    Value(&'static str, f64),
}

impl Cycle {
    pub(super) fn relevant_vars(&self, vars: &mut std::collections::BTreeSet<V>) {
        match *self {
            Self::Motes(..) => vars.extend(MOTES.map(|(v, _)| v)),
            Self::Stages(Some(v), ..) => {
                vars.insert(v);
            }
            _ => {}
        }
    }

    pub(super) fn take(stats: &mut BTreeMap<&str, f64>) -> Option<Self> {
        use V::{ScavengedPlatingStacks, WindDancerStacks};
        #[rustfmt::skip]
        let stages = [
            ("wind_dancer_maximum_number_of_stages", Some(WindDancerStacks), Some("wind_dancer_stages_gained_every_x_ms")),
            ("maximum_number_of_arctic_armour_stationary_stacks", None, Some(STACK_TIME)),
            ("scavenged_plating_maximum_stacks_display", Some(ScavengedPlatingStacks), None),
            ("skill_buff_grants_maximum_jagged_edges_+", Some(V::JaggedEdges), None),
        ];
        for (limit, var, clock) in stages {
            if let Some(&max) = stats.get(limit)
                && max > 0.
            {
                let ms = match clock {
                    Some(id) => Some(stats.remove(id)?),
                    None => None,
                };
                stats.remove(limit);
                return Some(Self::Stages(var, max, ms));
            }
        }
        if stats.keys().any(|id| id.starts_with("gem_barrier_")) {
            return Some(Self::Motes(stats.remove(STACK_TIME)?, [0.; 3]));
        }
        let mut take = |id: &str| match stats.get(id) {
            Some(n) if *n > 0. => stats.remove(id),
            _ => None,
        };
        for (id, field) in [
            ("herald_of_thunder_storm_max_hits", "storm_hits"),
            ("skill_time_of_need_gain_x_life", "life_per_repeat"),
        ] {
            if let Some(value) = take(id) {
                return Some(Self::Value(field, value));
            }
        }
        use crate::calc::{CRITICAL_WEAKNESS_LIMIT, WITHER_LIMIT};
        #[rustfmt::skip]
        let periodic = [
            ("skill_withering_presence_frequency_ms", WITHER_LIMIT, "peak_withered_stacks"),
            ("critical_chance_against_aura_apply_brittle_every_x_ms", CRITICAL_WEAKNESS_LIMIT, "peak_critical_weakness_stacks"),
        ];
        for (id, cap, peak) in periodic {
            if let Some(ms) = take(id) {
                return Some(Self::Periodic { ms, cap, peak });
            }
        }
        take("ghost_dance_max_stacks").map(Self::Shrouds)
    }
}

impl BuffInput {
    pub(crate) fn cap_stages(
        &mut self,
        b: &mut BuildSpec,
        pack: &GamePack,
        log: &mut Vec<crate::UnsupportedEntry>,
    ) {
        if let Some(super::spell::Grant::Sigil(var, [max, ..], _)) = self.spell
            && let Some(n) = b.scenario.vars.get_mut(&var)
            && (n.fract() != 0. || !(0.0..=max).contains(n))
        {
            log.log(
                &self.id,
                "circle_of_power_max_stages",
                *n,
                "invalid_event_input",
            );
            *n = 0.;
        }
        let mut clamp = |var, max: f64| {
            if let Some(n) = b.scenario.vars.get_mut(&var) {
                *n = n.floor().clamp(0., max.max(0.));
            }
        };
        match &mut self.cycle {
            Some(Cycle::Stages(Some(var), max, _)) => clamp(*var, *max),
            Some(Cycle::Motes(_, caps)) => {
                let stat = "base_maximum_number_of_gemling_barrier_stacks";
                let (base, n) = crate::resolve::strip_stat_sum(&mut b.packets, stat);
                if base <= 0. {
                    log.log0(&self.id, stat, "missing_mote_limit");
                } else {
                    b.resolved_slots += n;
                    caps.fill(base);
                }
                for id in &b.socketed_skills {
                    let Some(set) = pack.primary_skill_set(id).filter(|s| !s.is_support) else {
                        log.log0(&self.id, id, "unknown_secondary_skill");
                        continue;
                    };
                    let needs = MOTES.map(|(_, tag)| super::has_ci(&set.gem_tags, tag));
                    let points = 1. + f64::from(needs.iter().filter(|&&v| v).count() == 1);
                    for (n, used) in caps.iter_mut().zip(needs) {
                        *n += points * f64::from(used);
                    }
                }
                for ((var, _), n) in MOTES.into_iter().zip(*caps) {
                    clamp(var, n);
                }
            }
            _ => {}
        }
    }
}

impl Cycle {
    pub(super) fn project(
        &self,
        repeat: Option<f64>,
        duration: f64,
        mut put: impl FnMut(&str, f64),
    ) {
        let mut stages = |max: f64, delay: Option<f64>| {
            put("max_stacks", max);
            if let Some(seconds) = delay {
                if matches!(self, Cycle::Stages(..)) {
                    put("stack_interval_seconds", seconds);
                }
                put("time_to_max_stacks_seconds", max * seconds);
            }
        };
        match *self {
            Cycle::Shrouds(n) => stages(n, repeat),
            Cycle::Stages(_, n, time) => stages(n, time.map(|ms| ms / 1000.)),
            Cycle::Motes(ms, caps) => {
                put("stack_interval_seconds", ms / 1000.);
                for ((_, name), cap) in MOTES.into_iter().zip(caps) {
                    put(&format!("max_{name}_motes"), cap);
                }
            }
            Cycle::Value(field, n) => put(field, n),
            Cycle::Periodic { ms, cap, peak } => {
                put("stack_interval_seconds", ms / 1000.);
                put(peak, (duration / ms).ceil().min(cap));
            }
        }
    }
}
