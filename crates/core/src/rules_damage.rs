//! Closed families shared by items, passives, active skills and supports.

use crate::rules::{
    AggMode as M, BindingRegistry, BuffWindow, ConditionKey as C, EffectOp, FlagId as F,
    ModKey as K, ModTag as Tag, ScenarioVar as V, StatRef as SR, TagMask as TM, TargetSel as T,
    UnitKind as U, ValueExpr,
};
use crate::rules_items::{FLAG, MORE, PERCENT, m, mflag, per, reg_all};
use crate::types::DamageType as D;

pub(crate) fn types() -> impl Iterator<Item = (&'static str, D)> {
    D::NAMES.into_iter().zip(D::ALL)
}

const ELEMENTS: [D; 3] = [D::Fire, D::Cold, D::Lightning];

pub(crate) fn register(reg: &mut BindingRegistry) -> Result<(), String> {
    register_ranges(reg)?;
    register_conversions(reg)?;
    let broken = |tag| mflag(T::Player, F::BrokenArmourHits, tag, vec![]);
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
        let split = format!("local_weapon_implicit_hidden_%_base_damage_is_{name}");
        let op = m(
            T::SelfItem,
            K::LocalBaseSplit(dt),
            M::Base,
            U::PercentPoints,
            TM::ATTACK,
        );
        reg.register_single(split, vec![op])?;
        #[rustfmt::skip]
        reg_all(reg, T::Player, &[
            (&format!("base_{name}_damage_resistance_%"), K::Resist, PERCENT, req),
            (&format!("base_maximum_{name}_damage_resistance_%"), K::MaxResist, PERCENT, req),
            (&format!("hits_ignore_enemy_{name}_resistance"), K::Flag(F::IgnoreEnemyRes), FLAG, req),
            (&format!("base_armour_%_applies_to_{name}_damage"), K::ArmourAppliesToElem, PERCENT, req),
            (&format!("physical_damage_taken_%_as_{name}"), K::PhysTakenAs, PERCENT, req),
            (&format!("physical_hit_and_dot_damage_%_taken_as_{name}"), K::PhysTakenAs, PERCENT, req),
            (&format!("charm_empowerment_{name}_damage_taken_+%_final"), K::DamageTaken, MORE, req),
        ])?;
        if ELEMENTS.contains(&dt) {
            #[rustfmt::skip]
            reg_all(reg, T::Minion, &[
                (&format!("minion_{name}_damage_resistance_%"), K::Resist, PERCENT, TM::MINION | req),
                (&format!("minion_base_maximum_{name}_damage_resistance_%"), K::MaxResist, PERCENT, TM::MINION | req),
            ])?;
            #[rustfmt::skip]
            reg_all(reg, T::Player, &[
                (&format!("maximum_{name}_damage_resistance_+%"), K::MaxResist, PERCENT, req),
                (&format!("base_reduce_enemy_{name}_resistance_%"), K::Penetration, PERCENT, req),
                (&format!("{name}_damage_taken_goes_to_life_over_4_seconds_%"), K::LifeRecoup, PERCENT, req),
                (&format!("life_leech_also_recovers_based_on_{name}_damage"), K::Flag(F::Contributes), FLAG, TM::LIFE | req),
            ])?;
            reg.register_single(format!("{prefix}_{name}_damage"), vec![broken(req)])?;
            reg.register_single(
                format!("{name}_and_chaos_damage_resistance_%"),
                [req, TM::CHAOS]
                    .map(|mask| m(T::Player, K::Resist, M::Base, U::PercentPoints, mask))
                    .into(),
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
            window_ms: Some(BuffWindow {
                events: vec![V::SecondsSinceCombustionKill],
                duration_slot: 2,
                more: None,
                fallback: None,
            }),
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
            vec![per(SR::Level, 1.)],
        )?;
        if matches!(dt, D::Lightning | D::Chaos) {
            pair(
                "local_weapon_implicit_hidden_added_",
                &format!("{name}_damage"),
                T::SelfItem,
                TM::ATTACK,
                dt,
                vec![],
            )?;
        }
        if ELEMENTS.contains(&dt) {
            pair("spell_", &suffix, T::Player, TM::SPELL, dt, vec![])?;
        }
    }
    #[rustfmt::skip]
    let ranges = [
        ("thorns_", "base_physical_damage", T::Player, TM::THORNS, D::Physical, vec![]),
        ("", "added_cold_damage_per_frenzy_charge", T::Player, TM::NONE, D::Cold, vec![Tag::per_var(V::FrenzyCharges, 1.)]),
        ("", "added_fire_damage_if_blocked_recently", T::Player, TM::NONE, D::Fire, vec![Tag::Cond(C::BlockedRecently, false)]),
        ("skill_buff_grants_jagged_edge_melee_attack_", "added_physical_damage", T::Player, TM::ATTACK | TM::MELEE, D::Physical, vec![Tag::per_var(V::JaggedEdges, 1.)]),
        ("local_display_socketed_gems_", "added_fire_damage", T::SelfItem, TM::NONE, D::Fire, vec![]),
    ];
    for (prefix, suffix, target, req, dt, tags) in ranges {
        pair(prefix, suffix, target, req, dt, tags)?;
    }
    Ok(())
}

fn transfer(
    target: T,
    req: TM,
    from: Option<D>,
    to: D,
    is_gain: bool,
    tags: Vec<Tag>,
    window_ms: Option<BuffWindow>,
) -> EffectOp {
    EffectOp::ConvertOrGain {
        target,
        req,
        from,
        to,
        tags,
        window_ms,
        is_gain,
        exc: TM::NONE,
        expr: ValueExpr::Slot(0),
    }
}

fn gain(target: T, req: TM, from: Option<D>, to: D, tags: Vec<Tag>) -> EffectOp {
    transfer(target, req, from, to, true, tags, None)
}

fn convert(target: T, req: TM, from: D, to: D) -> EffectOp {
    transfer(target, req, Some(from), to, false, vec![], None)
}

fn register_conversions(reg: &mut BindingRegistry) -> Result<(), String> {
    reg.register_single(
        "non_skill_base_elemental_damage_%_to_convert_to_chaos",
        ELEMENTS
            .map(|from| convert(T::Player, TM::NONE, from, D::Chaos))
            .into(),
    )?;
    reg.register_single(
        "non_skill_physical_damage_%_to_convert_to_fire_with_bear_skills",
        vec![convert(T::Player, TM::BEAR, D::Physical, D::Fire)],
    )?;
    reg.register_single(
        "non_skill_lightning_damage_%_to_convert_to_chaos_with_attacks",
        vec![convert(T::Player, TM::ATTACK, D::Lightning, D::Chaos)],
    )?;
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
                "_with_skills_that_have_consumed_frenzy_charges",
                TM::NONE,
                vec![Tag::at_least(V::FrenzyChargesOnUse, 1.)],
            ),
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
            (format!("{all}_with_spells"), T::Player, TM::SPELL, None),
            (format!("active_skill_base_all_damage_%_to_gain_as_{dest}"), T::SupportedSkill, TM::NONE, None),
            (format!("active_skill_base_physical_damage_%_to_gain_as_{dest}"), T::SupportedSkill, TM::NONE, Some(D::Physical)),
            (format!("companion_%_damage_as_{dest}"), T::Minion, TM::NONE, None),
            (format!("allies_in_presence_{all}"), T::AlliesInPresence, TM::NONE, None),
        ];
        for (id, target, req, from) in gains {
            reg.register_single(id, vec![gain(target, req, from, to, vec![])])?;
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
    register_named_gains(reg)
}

fn register_named_gains(reg: &mut BindingRegistry) -> Result<(), String> {
    #[rustfmt::skip]
    let buffs = [
        (D::Lightning, vec![V::SecondsSinceSupportedShock, V::SecondsSinceSupportedElectrocute], None, None,
         vec!["support_innervate_buff_grant_%_added_lightning_attack_damage", "support_innervate_buff_base_duration_ms"]),
        (D::Cold, vec![V::SecondsSinceSupportedFreeze], Some((C::EnemyUnique, 2)), Some(C::HasIceBite),
         vec!["support_ice_bite_buff_grant_%_added_cold_attack_damage", "support_ice_bite_base_buff_duration", "support_ice_bite_vs_unique_buff_duration_+%_final"]),
    ];
    for (to, events, more, fallback, ids) in buffs {
        let window = BuffWindow {
            events,
            duration_slot: 1,
            more,
            fallback,
        };
        let effect = transfer(T::BuffOwner, TM::NONE, None, to, true, vec![], Some(window));
        reg.register_multi(ids.into_iter().map(String::from).collect(), vec![effect])?;
    }
    let when = |cond| vec![Tag::Cond(cond, false)];
    #[rustfmt::skip]
    let grants = [
        ("grant_unholy_might_to_self_while_not_on_low_mana", T::Player, vec![Tag::Cond(C::OnLowMana, true)]),
        ("allies_in_presence_have_unholy_might_while_you_not_on_low_mana", T::AlliesInPresence, vec![Tag::Cond(C::OnLowMana, true)]),
        ("have_unholy_might", T::Player, vec![]),
        ("minions_have_unholy_might", T::Minion, vec![]),
    ];
    for (id, target, tags) in grants {
        reg.register_single(id, vec![mflag(target, F::GrantUnholyMight, TM::NONE, tags)])?;
    }
    #[rustfmt::skip]
    let gains = [
        ("enemies_in_presence_non_skill_base_all_damage_%_to_gain_as_chaos", T::Enemy, TM::NONE, None, D::Chaos, when(C::EnemyInPresence)),
        ("enemies_in_presence_physical_damage_%_to_gain_as_fire", T::Enemy, TM::NONE, Some(D::Physical), D::Fire, when(C::EnemyInPresence)),
        ("allies_in_presence_damage_%_to_gain_as_fire", T::AlliesInPresence, TM::NONE, None, D::Fire, vec![]),
        ("minions_deal_%_of_physical_damage_as_additional_chaos_damage", T::Minion, TM::MINION, Some(D::Physical), D::Chaos, vec![]),
        ("physical_damage_%_to_gain_as_fire_vs_heavy_stunned", T::Player, TM::NONE, Some(D::Physical), D::Fire, when(C::EnemyHeavyStunned)),
        ("non_skill_base_physical_damage_%_to_gain_as_cold_vs_dazed_enemies", T::Player, TM::NONE, Some(D::Physical), D::Cold, when(C::EnemyDazed)),
        ("non_skill_cold_damage_%_to_gain_as_fire_vs_frozen_enemies", T::Player, TM::NONE, Some(D::Cold), D::Fire, when(C::EnemyFrozen)),
        ("non_skill_physical_damage_%_to_gain_as_fire_per_rage", T::Player, TM::NONE, Some(D::Physical), D::Fire, vec![Tag::per_var(V::Rage, 1.)]),
        ("non_skill_base_all_damage_%_to_gain_as_fire_per_sacrificial_flame", T::Player, TM::NONE, None, D::Fire, vec![Tag::per_var(V::SacrificialFlames, 1.)]),
    ];
    for (id, target, req, from, to, tags) in gains {
        reg.register_single(id, vec![gain(target, req, from, to, tags)])?;
    }
    for div in [1, 2] {
        let tags = vec![per(SR::BlockChance, f64::from(div))];
        reg.register_single(
            format!("non_skill_all_damage_%_to_gain_as_fire_+_per_{div}%_attack_block_chance"),
            vec![gain(T::Player, TM::NONE, None, D::Fire, tags)],
        )?;
    }
    Ok(())
}
