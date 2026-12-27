//! Closed families shared by items, passives, active skills and supports.

use crate::rules::{
    AggMode as M, BindingRegistry, ConditionKey as C, EffectOp, ModKey as K, ModTag as Tag,
    ScenarioVar as V, StatRef as SR, TagMask as TM, TargetSel as T, UnitKind as U, ValueExpr,
};
use crate::rules_items::m;
use crate::types::DamageType as D;

fn types() -> impl Iterator<Item = (&'static str, D)> {
    D::NAMES.into_iter().zip(D::ALL)
}

const ELEMENTS: [D; 3] = [D::Fire, D::Cold, D::Lightning];

pub(crate) fn register(reg: &mut BindingRegistry) -> Result<(), String> {
    register_ranges(reg)?;
    register_conversions(reg)?;
    let broken =
        |tag| crate::rules_items::mflag(T::Player, crate::FlagId::BrokenArmourHits, tag, vec![]);
    let prefix = "fully_broken_armour_and_sundered_armour_you_inflict_also_applies_to";
    reg.register_single(
        format!("{prefix}_cold_and_lightning_damage"),
        [TM::COLD, TM::LIGHTNING].map(broken).into(),
    )?;
    for (name, dt) in types() {
        let req = TM::element_req(dt);
        if dt != D::Lightning {
            reg.register_single(
                format!("{name}_dot_multiplier_+"),
                vec![m(T::Player, K::Unmodeled, M::Base, U::PercentPoints, req)],
            )?;
        }
        if dt == D::Physical {
            continue;
        }
        let stat = |key, mode, mask| m(T::Player, key, mode, U::PercentPoints, mask);
        for (id, key, mode) in [
            (format!("{name}_damage_+%"), K::Damage, M::Inc),
            (
                format!("base_{name}_damage_resistance_%"),
                K::Resist,
                M::Base,
            ),
            (
                format!("base_maximum_{name}_damage_resistance_%"),
                K::MaxResist,
                M::Base,
            ),
            (
                format!("physical_damage_taken_%_as_{name}"),
                K::PhysTakenAs,
                M::Base,
            ),
        ] {
            reg.register_single(id, vec![stat(key, mode, req)])?;
        }
        if ELEMENTS.contains(&dt) {
            reg.register_single(
                format!("maximum_{name}_damage_resistance_+%"),
                vec![stat(K::MaxResist, M::Base, req)],
            )?;
            reg.register_single(format!("{prefix}_{name}_damage"), vec![broken(req)])?;
            reg.register_single(
                format!("base_reduce_enemy_{name}_resistance_%"),
                vec![stat(K::Penetration, M::Base, req)],
            )?;
            reg.register_single(
                format!("{name}_and_chaos_damage_resistance_%"),
                [req, TM::CHAOS]
                    .map(|mask| stat(K::Resist, M::Base, mask))
                    .into(),
            )?;
            reg.register_single(
                format!("{name}_damage_taken_goes_to_life_over_4_seconds_%"),
                vec![stat(K::LifeRecoup, M::Base, req)],
            )?;
        }
    }
    reg.register_single(
        "physical_damage_from_hits_%_taken_as_random_element",
        ELEMENTS
            .map(|dt| EffectOp::Mod {
                target: T::Player,
                key: K::PhysTakenAs,
                mode: M::Base,
                unit: U::PercentPoints,
                req: TM::element_req(dt),
                exc: TM::NONE,
                expr: ValueExpr::Scale {
                    slot: 0,
                    factor: 1.0 / 3.0,
                },
                tags: vec![],
            })
            .into(),
    )
}

fn register_ranges(reg: &mut BindingRegistry) -> Result<(), String> {
    reg.register_multi(
        vec![
            "support_fiery_demise_buff_grant_minimum_added_fire_damage".into(),
            "support_fiery_demise_buff_grant_maximum_added_fire_damage".into(),
            "support_fiery_demise_base_buff_duration".into(),
        ],
        vec![EffectOp::AddDamageRange {
            target: T::BuffOwner,
            req: TM::ATTACK,
            exc: TM::NONE,
            element: D::Fire,
            min_slot: 0,
            max_slot: 1,
            window_ms: Some((V::SecondsSinceCombustionKill, 2)),
            tags: vec![],
        }],
    )?;
    let mut pair = |prefix: &str, suffix: &str, target, req, element, tags| {
        let ids = ["minimum", "maximum"].map(|bound| format!("{prefix}{bound}_{suffix}"));
        reg.register_multi(
            ids.into(),
            vec![EffectOp::AddDamageRange {
                target,
                req,
                element,
                tags,
                exc: TM::NONE,
                min_slot: 0,
                max_slot: 1,
                window_ms: None,
            }],
        )
    };
    for (name, dt) in types() {
        let suffix = format!("added_{name}_damage");
        for (prefix, target) in [
            ("local_", T::SelfItem),
            ("attack_", T::Player),
            ("allies_in_presence_attack_", T::AlliesInPresence),
        ] {
            pair(prefix, &suffix, target, TM::ATTACK, dt, vec![])?;
        }
        pair(
            "local_",
            &format!("{suffix}_per_player_level"),
            T::SelfItem,
            TM::ATTACK,
            dt,
            vec![Tag::PerStat {
                stat: SR::Level,
                div: 1.,
                cap: None,
            }],
        )?;
        if ELEMENTS.contains(&dt) {
            pair("spell_", &suffix, T::Player, TM::SPELL, dt, vec![])?;
        }
    }
    let per = |var| {
        vec![Tag::PerVar {
            var,
            div: 1.,
            cap: None,
        }]
    };
    #[rustfmt::skip]
    let ranges = [
        ("thorns_", "base_physical_damage", T::Player, TM::THORNS, D::Physical, vec![]),
        ("", "added_cold_damage_per_frenzy_charge", T::Player, TM::NONE, D::Cold, per(V::FrenzyCharges)),
        ("", "added_fire_damage_if_blocked_recently", T::Player, TM::NONE, D::Fire, vec![Tag::Cond(C::BlockedRecently, false)]),
        ("skill_buff_grants_jagged_edge_melee_attack_", "added_physical_damage", T::Player, TM::ATTACK | TM::MELEE, D::Physical, per(V::JaggedEdges)),
        ("local_display_socketed_gems_", "added_fire_damage", T::SelfItem, TM::NONE, D::Fire, vec![]),
    ];
    for (prefix, suffix, target, req, dt, tags) in ranges {
        pair(prefix, suffix, target, req, dt, tags)?;
    }
    Ok(())
}

pub(crate) fn gain(target: T, req: TM, from: Option<D>, to: D, tags: Vec<Tag>) -> EffectOp {
    EffectOp::ConvertOrGain {
        target,
        req,
        from,
        to,
        tags,
        exc: TM::NONE,
        pct_slot: 0,
        is_gain: true,
    }
}

fn convert(target: T, req: TM, from: D, to: D) -> EffectOp {
    EffectOp::ConvertOrGain {
        target,
        req,
        from: Some(from),
        to,
        tags: vec![],
        exc: TM::NONE,
        pct_slot: 0,
        is_gain: false,
    }
}

fn register_conversions(reg: &mut BindingRegistry) -> Result<(), String> {
    reg.register_single(
        "non_skill_physical_damage_%_to_convert_to_fire_with_bear_skills",
        vec![convert(T::Player, TM::BEAR, D::Physical, D::Fire)],
    )?;
    #[rustfmt::skip]
    let nearby = [
        ("enemies_in_presence_non_skill_base_all_damage_%_to_gain_as_chaos", None, D::Chaos),
        ("enemies_in_presence_physical_damage_%_to_gain_as_fire", Some(D::Physical), D::Fire),
    ];
    for (id, from, to) in nearby {
        reg.register_single(
            id,
            vec![gain(
                T::Enemy,
                TM::NONE,
                from,
                to,
                vec![Tag::Cond(C::EnemyInPresence, false)],
            )],
        )?;
    }
    for (dest, to) in types() {
        for (src, from) in types() {
            if from == to {
                continue;
            }
            let suffix = format!("{src}_damage_%_to_convert_to_{dest}");
            for (target, prefixes) in [
                (
                    T::SupportedSkill,
                    ["active_skill_base_", "active_skill_", "skill_"],
                ),
                (T::Player, ["base_", "non_skill_base_", "non_skill_"]),
            ] {
                for prefix in prefixes {
                    reg.register_single(
                        format!("{prefix}{suffix}"),
                        vec![convert(target, TM::NONE, from, to)],
                    )?;
                }
            }
            if from != D::Chaos && to != D::Physical {
                reg.register_single(
                    format!("non_skill_base_{src}_damage_%_to_gain_as_{dest}"),
                    vec![gain(T::Player, TM::NONE, Some(from), to, vec![])],
                )?;
            }
        }
        let all = format!("non_skill_base_all_damage_%_to_gain_as_{dest}");
        for (suffix, req, tags) in [
            ("", TM::NONE, vec![]),
            ("_with_attacks", TM::ATTACK, vec![]),
            (
                "_with_empowered_attacks",
                TM::ATTACK,
                vec![Tag::Cond(C::EmpoweredAttack, false)],
            ),
        ] {
            reg.register_single(
                format!("{all}{suffix}"),
                vec![gain(T::Player, req, None, to, tags)],
            )?;
        }
        if to == D::Physical {
            continue;
        }
        #[rustfmt::skip]
        let gains = [
            (format!("{all}_with_spells"), T::Player, TM::SPELL, None, vec![]),
            (format!("active_skill_base_all_damage_%_to_gain_as_{dest}"), T::SupportedSkill, TM::NONE, None, vec![]),
            (format!("active_skill_base_physical_damage_%_to_gain_as_{dest}"), T::SupportedSkill, TM::NONE, Some(D::Physical), vec![]),
            (format!("companion_%_damage_as_{dest}"), T::Minion, TM::NONE, None, vec![]),
            (format!("allies_in_presence_non_skill_base_all_damage_%_to_gain_as_{dest}"), T::AlliesInPresence, TM::NONE, None, vec![]),
        ];
        for (id, target, req, from, tags) in gains {
            reg.register_single(id, vec![gain(target, req, from, to, tags)])?;
        }
        reg.register_single(
            format!("non_skill_base_elemental_damage_%_to_gain_as_{dest}"),
            ELEMENTS
                .map(|from| gain(T::Player, TM::NONE, Some(from), to, vec![]))
                .into(),
        )?;
    }
    // A random element contributes one third to each expected hit channel.
    // The three-element grant gives the full amount to each channel.
    #[rustfmt::skip]
    let elemental = [
        ("cold_fire_lightning", TM::NONE, vec![]),
        ("random_element", TM::NONE, vec![Tag::Scale(1. / 3.)]),
        ("random_element_with_attacks", TM::ATTACK, vec![Tag::Scale(1. / 3.)]),
        ("random_element_per_socketed_rune", TM::NONE, vec![Tag::per_var(V::SocketedRunes, 1.), Tag::Scale(1. / 3.)]),
    ];
    for (suffix, scope, tags) in elemental {
        reg.register_single(
            format!("non_skill_base_all_damage_%_to_gain_as_{suffix}"),
            ELEMENTS
                .map(|to| gain(T::Player, scope, None, to, tags.clone()))
                .into(),
        )?;
    }
    reg.register_single(
        "non_skill_lightning_damage_%_to_convert_to_chaos_with_attacks",
        vec![convert(T::Player, TM::ATTACK, D::Lightning, D::Chaos)],
    )?;
    reg.register_single(
        "non_skill_base_physical_damage_%_to_gain_as_cold_vs_dazed_enemies",
        vec![gain(
            T::Player,
            TM::NONE,
            Some(D::Physical),
            D::Cold,
            vec![Tag::Cond(C::EnemyDazed, false)],
        )],
    )?;
    reg.register_single(
        "non_skill_physical_damage_%_to_gain_as_fire_per_rage",
        vec![gain(
            T::Player,
            TM::NONE,
            Some(D::Physical),
            D::Fire,
            vec![Tag::PerVar {
                var: V::Rage,
                div: 1.,
                cap: None,
            }],
        )],
    )
}
