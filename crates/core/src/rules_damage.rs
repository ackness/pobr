//! Closed families shared by items, passives, active skills and supports.

use crate::rules::dsl::{
    FLAG, FLAT, INC, MORE, PER_MINUTE, PERCENT, m, mflag, modifier, mt, per, reg_all,
};
use crate::rules::{
    BindingRegistry, BuffWindow, ConditionKey as C, EffectOp, FlagId as F, ModKey as K,
    ModTag as Tag, ScenarioVar as V, StatRef as SR, TagMask as TM, TargetSel as T, ValueExpr,
};
use crate::types::{DamageType as D, SlotKind};

pub(crate) fn types() -> impl Iterator<Item = (&'static str, D)> {
    D::NAMES.into_iter().zip(D::ALL)
}

pub(crate) const ELEMENTS: [D; 3] = [D::Fire, D::Cold, D::Lightning];

pub(crate) fn flat_taken(id: &str) -> Option<TM> {
    let stem = id.strip_suffix("_damage_taken_+")?.trim_prefix("skill_");
    let (element, scope) = stem.split_once('_').unwrap_or((stem, ""));
    let tags = match scope {
        "" => TM::NONE,
        "attack" => TM::ATTACK,
        "ranged_attack" => TM::PROJECTILE | TM::ATTACK,
        _ => return None,
    };
    Some(TM::element_req(D::from_name(element)?) | tags)
}

/// A prohibition targets the ailment itself. A source exclusion only filters hit damage.
pub(crate) fn contribution(id: &str) -> Option<Vec<EffectOp>> {
    if let Some(list) = id.trim_prefix("active_skill_").strip_prefix("never_") {
        return ailment_flags(list, F::CannotBuild, TM::NONE);
    }
    let (source, rule) = id.split_once("_damage_")?;
    let req = match source.trim_prefix("base_") {
        "all" => TM::NONE,
        "elemental" => TM::ELEM,
        "all_attack" => TM::ATTACK,
        "all_projectile" => TM::PROJECTILE,
        "all_spell" => TM::SPELL,
        name => TM::element_req(D::from_name(name)?),
    };
    let (flag, list) = if let Some(list) = rule.strip_prefix("cannot_") {
        (F::CannotContribute, list)
    } else {
        let list = rule
            .strip_prefix("can_")
            .or_else(|| rule.strip_prefix("from_hits_also_contributes_to_"))
            .or_else(|| {
                rule.strip_prefix("also_contributes_to_flammability_")
                    .filter(|s| s.starts_with("ignite_"))
            })?;
        (F::Contributes, list)
    };
    ailment_flags(list, flag, req)
}

fn ailment_flags(list: &str, flag: F, req: TM) -> Option<Vec<EffectOp>> {
    let list = match list {
        "inflict_bleeding" => "bleed",
        _ => list,
    };
    // "Cannot Freeze or Chill" blocks both. An alternative grant is ambiguous.
    let joiner = if flag == F::CannotBuild {
        "_or_"
    } else {
        "_and_"
    };
    let (head, end) = list
        .rsplit_once(joiner)
        .map_or((list, None), |(a, b)| (a, Some(b)));
    head.split('_')
        .chain(end)
        .map(|name| Some(mflag(T::Player, flag, req | TM::ailment_or_pin(name)?)))
        .collect()
}

pub(crate) fn register(reg: &mut BindingRegistry) -> Result<(), String> {
    register_ranges(reg)?;
    register_conversions(reg)?;
    for (prefix, scope, target) in [("", "global", T::Player), ("local_", "local", T::SelfItem)] {
        for (name, dt) in types() {
            reg.register_single(
                format!("{prefix}{name}_damage_roll_always_min_or_max"),
                vec![mflag(target, F::MinOrMaxDamage, TM::element_req(dt))],
            )?;
        }
        #[rustfmt::skip]
        reg_all(reg, target, &[
            (&format!("{prefix}damage_roll_always_min_or_max"), K::Flag(F::MinOrMaxDamage), FLAG, TM::NONE),
            (&format!("{prefix}apply_X_armour_break_on_hit"), K::ArmourBreakAmount, FLAT, TM::NONE),
            (&format!("{scope}_apply_X_armour_break_on_crit"), K::ArmourBreakAmount, FLAT, TM::CRITICAL),
            (&format!("{prefix}armour_break_damage_%_dealt_as_armour_break"), K::ArmourBreakFromDamage, PERCENT, TM::NONE),
        ])?;
    }
    // Speed changes the recovery window, never the fraction of a hit recovered.
    #[rustfmt::skip]
    reg_all(reg, T::Player, &[
        ("recoup_speed_+%", K::RecoupSpeed, INC, TM::NONE),
        ("damage_taken_goes_to_mana_%", K::ManaRecoup, PERCENT, TM::NONE),
        ("damage_taken_goes_to_life_%", K::LifeRecoup, PERCENT, TM::NONE),
        ("damage_taken_goes_to_life_over_4_seconds_%", K::LifeRecoup, PERCENT, TM::NONE),
        ("physical_damage_taken_recouped_as_life_%", K::LifeRecoup, PERCENT, TM::PHYS),
        ("elemental_damage_taken_%_recouped_as_life", K::LifeRecoup, PERCENT, TM::ELEM),
        ("x%_of_damage_taken_while_channelling_recouped_as_life", K::LifeRecoup, PERCENT, TM::CHANNEL),
        ("deflected_hit_damage_taken_%_recouped_as_life", K::DeflectedRecoup, PERCENT, TM::LIFE),
        ("recoup_%_elemental_damage_as_energy_shield", K::EsRecoup, PERCENT, TM::ELEM),
    ])?;
    reg.register_single(
        "damage_taken_goes_to_life_mana_es_over_4_seconds_%",
        [K::LifeRecoup, K::ManaRecoup, K::EsRecoup]
            .map(|k| m(T::Player, k, PERCENT, TM::NONE))
            .into(),
    )?;
    reg.register_single(
        "x%_of_chaos_damage_from_hits_prevented_recouped_as_life_and_mana",
        [TM::LIFE, TM::MANA]
            .map(|pool| m(T::Player, K::PreventedRecoup, PERCENT, TM::CHAOS | pool))
            .into(),
    )?;
    let broken = |tag| mflag(T::Player, F::BrokenArmourHits, tag);
    let prefix = "fully_broken_armour_and_sundered_armour_you_inflict_also_applies_to";
    reg.register_single(
        format!("{prefix}_cold_and_lightning_damage"),
        [TM::COLD, TM::LIGHTNING].map(broken).into(),
    )?;
    for (name, dt) in types() {
        let req = TM::element_req(dt);
        #[rustfmt::skip]
        reg_all(reg, T::Player, &[
            (&format!("armour_break_{name}_damage_%_dealt_as_armour_break"), K::ArmourBreakFromDamage, PERCENT, req),
            (&format!("{name}_damage_%_dealt_as_armour_break"), K::ArmourBreakFromDamage, PERCENT, req),
            (&format!("recoup_%_{name}_damage_as_energy_shield"), K::EsRecoup, PERCENT, req),
            (&format!("{name}_damage_prevented_recouped_as_life_%"), K::PreventedRecoup, PERCENT, req | TM::LIFE),
        ])?;
        reg.register_single(
            format!("base_{name}_damage_to_deal_per_minute"),
            vec![m(T::SupportedSkill, K::Damage, PER_MINUTE, TM::DOT | req)],
        )?;
        if dt != D::Lightning {
            reg.register_single(
                format!("{name}_dot_multiplier_+"),
                vec![m(T::Player, K::Unmodeled, PERCENT, req)],
            )?;
        }
        if dt == D::Physical {
            continue;
        }
        let split = format!("local_weapon_implicit_hidden_%_base_damage_is_{name}");
        let op = m(T::SelfItem, K::LocalBaseSplit(dt), PERCENT, TM::ATTACK);
        reg.register_single(split, vec![op])?;
        #[rustfmt::skip]
        reg_all(reg, T::Player, &[
            (&format!("base_{name}_damage_resistance_%"), K::Resist, PERCENT, req),
            (&format!("base_maximum_{name}_damage_resistance_%"), K::MaxResist, PERCENT, req),
            (&format!("hits_ignore_enemy_{name}_resistance"), K::Flag(F::IgnoreEnemyRes), FLAG, req),
            (&format!("base_armour_%_applies_to_{name}_damage"), K::ArmourAppliesToElem, PERCENT, req),
            (&format!("charm_empowerment_{name}_damage_taken_+%_final"), K::DamageTaken, MORE, req),
        ])?;
        if ELEMENTS.contains(&dt) {
            reg.register_single(
                format!("cannot_consume_{name}_infusions"),
                vec![mflag(T::SupportedSkill, F::CannotConsumeInfusion, req)],
            )?;
            #[rustfmt::skip]
            reg_all(reg, T::Minion, &[
                (&format!("minion_{name}_damage_resistance_%"), K::Resist, PERCENT, TM::MINION | req),
                (&format!("minion_base_maximum_{name}_damage_resistance_%"), K::MaxResist, PERCENT, TM::MINION | req),
            ])?;
            #[rustfmt::skip]
            reg_all(reg, T::Player, &[
                (&format!("maximum_{name}_infusion_stacks"), K::MaxInfusions, FLAT, req),
                (&format!("maximum_{name}_damage_resistance_+%"), K::MaxResist, PERCENT, req),
                (&format!("base_reduce_enemy_{name}_resistance_%"), K::Penetration, PERCENT, req),
                (&format!("{name}_damage_taken_goes_to_life_over_4_seconds_%"), K::LifeRecoup, PERCENT, req),
                (&format!("life_leech_also_recovers_based_on_{name}_damage"), K::Flag(F::Contributes), FLAG, TM::LIFE | req),
            ])?;
            // The cold-only stat belongs to Brittle Armour, unlike the global dual-element grant.
            let effect = if dt == D::Cold {
                mt(
                    T::BuffOwner,
                    K::Flag(F::BrokenArmourHits),
                    FLAG,
                    req,
                    vec![C::EnemyArmourBrokenByBrittleArmour.into()],
                )
            } else {
                broken(req)
            };
            reg.register_single(format!("{prefix}_{name}_damage"), vec![effect])?;
            reg.register_single(
                format!("{name}_and_chaos_damage_resistance_%"),
                [req, TM::CHAOS]
                    .map(|mask| m(T::Player, K::Resist, PERCENT, mask))
                    .into(),
            )?;
        }
    }
    Ok(())
}

/// The hand comes from the damage source, even on skills with the same ShieldSkill tag.
pub(crate) fn intrinsic_attack(id: &str) -> Option<(SlotKind, String, EffectOp)> {
    let (hand, roll) = id.split_once("_hand_")?;
    let (slot, req) = match hand {
        "main" => (SlotKind::WeaponMain, TM::ATTACK),
        "off" => (SlotKind::Shield, TM::ATTACK | TM::SHIELD_SKILL | TM::SHIELD),
        _ => return None,
    };
    let (kind, tags) = if let Some(kind) = roll.strip_circumfix("weapon_minimum_", "_damage") {
        (kind, vec![])
    } else {
        let (stem, tag) = crate::rules_patterns::step_suffix(roll)?;
        let (
            SlotKind::Shield,
            Tag::PerStat {
                stat: SR::ShieldArmour | SR::ShieldEvasion | SR::ShieldArmourOrEvasion,
                ..
            },
        ) = (slot, &tag)
        else {
            return None;
        };
        (
            stem.strip_circumfix("minimum_added_", "_damage")?,
            vec![tag],
        )
    };
    Some((
        slot,
        id.replace("_minimum_", "_maximum_"),
        range(T::SupportedSkill, req, D::from_name(kind)?, tags, None),
    ))
}

fn range(
    target: T,
    req: TM,
    element: D,
    tags: Vec<Tag>,
    window_ms: Option<BuffWindow>,
) -> EffectOp {
    EffectOp::AddDamageRange {
        target,
        req,
        element,
        tags,
        exc: TM::NONE,
        min_slot: 0,
        max_slot: 1,
        window_ms,
    }
}

fn register_ranges(reg: &mut BindingRegistry) -> Result<(), String> {
    reg.register_multi(
        vec![
            "support_fiery_demise_buff_grant_minimum_added_fire_damage".into(),
            "support_fiery_demise_buff_grant_maximum_added_fire_damage".into(),
            "support_fiery_demise_base_buff_duration".into(),
        ],
        vec![range(
            T::BuffOwner,
            TM::ATTACK,
            D::Fire,
            vec![],
            Some(BuffWindow {
                events: vec![V::SecondsSinceCombustionKill],
                duration_slot: 2,
                more: None,
                fallback: None,
            }),
        )],
    )?;
    let mut pair = |prefix: &str, suffix: &str, target, req, element, tags| {
        let ids = ["minimum", "maximum"].map(|bound| format!("{prefix}{bound}_{suffix}"));
        reg.register_multi(ids.into(), vec![range(target, req, element, tags, None)])
    };
    for (name, dt) in types() {
        let suffix = format!("added_{name}_damage");
        pair(
            "thorns_",
            &format!("base_{name}_damage"),
            T::Player,
            TM::THORNS,
            dt,
            vec![],
        )?;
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
        ("scavenged_plating_thorns_", "physical_damage", T::Player, TM::THORNS, D::Physical, vec![Tag::per_var(V::ScavengedPlatingStacks, 1.)]),
        ("thorns_", "fire_damage_per_100_life", T::Player, TM::THORNS, D::Fire, vec![per(SR::MaxLife, 100.)]),
        ("", "added_cold_damage_per_frenzy_charge", T::Player, TM::NONE, D::Cold, vec![Tag::per_var(V::FrenzyCharges, 1.)]),
        ("", "added_fire_damage_to_attacks_per_25_strength", T::Player, TM::ATTACK, D::Fire, vec![per(SR::Strength, 25.)]),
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

fn taken_as(source: TM, to: D, exc: TM) -> EffectOp {
    modifier(
        T::Player,
        K::TakenAs(to),
        PERCENT,
        source,
        exc,
        ValueExpr::Slot(0),
        vec![],
    )
}

/// Incoming shifts describe the original type, before the destination mitigates it.
pub(crate) fn damage_taken_as(id: &str) -> Option<Vec<EffectOp>> {
    let (source, dest, exc) =
        if let Some((from, to)) = id.split_once("_hit_and_dot_damage_%_taken_as_") {
            (from, to, TM::NONE)
        } else {
            match id.split_once("_damage_taken_%_as_")? {
                ("all", to) => ("all", to.strip_suffix("_damage")?, TM::NONE),
                (from, to) => (from.trim_prefix("base_").trim_suffix("_hit"), to, TM::DOT),
            }
        };
    let to = D::from_name(dest)?;
    let mut seen = TM::element_req(to);
    match source {
        "all" => Some(vec![taken_as(TM::NONE, to, exc | seen)]),
        "elemental" => Some(vec![taken_as(TM::ELEM, to, exc | seen)]),
        _ => source
            .split("_and_")
            .map(|name| {
                let from = TM::element_req(D::from_name(name)?);
                if seen.matches(from, TM::NONE) {
                    return None;
                }
                seen |= from;
                Some(taken_as(from, to, exc))
            })
            .collect(),
    }
}

/// Keep inherent skill transfers distinct from global conversion and gain.
pub(crate) fn damage_transfer(id: &str, req: TM) -> Option<Vec<EffectOp>> {
    let (source, action) = id.split_once("_damage_%_to_")?;
    let (target, source) = [
        ("non_skill_base_", T::Player),
        ("non_skill_", T::Player),
        ("base_", T::Player),
        ("active_skill_base_", T::SupportedSkill),
        ("active_skill_", T::SupportedSkill),
        ("skill_", T::SupportedSkill),
    ]
    .into_iter()
    .find_map(|(prefix, target)| Some((target, source.strip_prefix(prefix)?)))?;
    let (op, dest) = action.rsplit_once('_')?;
    let is_gain = match op {
        "gain_as" => true,
        "convert_to" => false,
        _ => return None,
    };
    let to = D::from_name(dest)?;
    let effect = |from| transfer(target, req, from, to, is_gain, vec![], None);
    let sources: &[D] = match source {
        "all" if is_gain => return Some(vec![effect(None)]),
        "non_chaos" if is_gain => &D::ALL[..D::Chaos.idx()],
        "elemental" => &ELEMENTS,
        _ => &[D::from_name(source)?],
    };
    let ops: Vec<_> = sources
        .iter()
        .copied()
        .filter(|&from| is_gain || from != to)
        .map(|from| effect(Some(from)))
        .collect();
    (!ops.is_empty()).then_some(ops)
}

fn register_conversions(reg: &mut BindingRegistry) -> Result<(), String> {
    for (name, to) in types().filter(|&(_, d)| d != D::Physical) {
        for (prefix, target, req) in [
            ("companion_%_damage_as_", T::Minion, TM::COMPANION),
            (
                "allies_in_presence_non_skill_base_all_damage_%_to_gain_as_",
                T::AlliesInPresence,
                TM::NONE,
            ),
        ] {
            reg.register_single(
                format!("{prefix}{name}"),
                vec![gain(target, req, None, to, vec![])],
            )?;
        }
    }
    reg.register_single(
        "non_skill_base_all_damage_%_to_gain_as_cold_fire_lightning",
        ELEMENTS
            .map(|to| gain(T::Player, TM::NONE, None, to, vec![]))
            .into(),
    )?;
    register_named_gains(reg)
}

fn register_named_gains(reg: &mut BindingRegistry) -> Result<(), String> {
    // One observed outcome applies to this gain. Independent incoming shifts remain unresolved.
    let random = "non_skill_base_all_damage_%_to_gain_as_random_element";
    reg.require_input(random, V::RandomGainElement);
    reg.register_single(
        random,
        ELEMENTS
            .map(|to| {
                let selected = Tag::VarThresh {
                    var: V::RandomGainElement,
                    op: crate::rules::CmpOp::Eq,
                    val: to.idx() as f64,
                };
                gain(T::Player, TM::NONE, None, to, vec![selected])
            })
            .into(),
    )?;
    #[rustfmt::skip]
    let buffs = [
        (D::Lightning, TM::NONE, vec![V::SecondsSinceSupportedShock, V::SecondsSinceSupportedElectrocute], None, None,
         vec!["support_innervate_buff_grant_%_added_lightning_attack_damage", "support_innervate_buff_base_duration_ms"]),
        (D::Cold, TM::NONE, vec![V::SecondsSinceSupportedFreeze], Some((C::EnemyUnique, 2)), Some(C::HasIceBite),
         vec!["support_ice_bite_buff_grant_%_added_cold_attack_damage", "support_ice_bite_base_buff_duration", "support_ice_bite_vs_unique_buff_duration_+%_final"]),
        (D::Fire, TM::ATTACK, vec![V::SecondsSinceSupportedCrit], None, None,
         vec!["support_blazing_crits_gain_%_fire_damage_with_attacks_on_critical_hit", "support_blazing_crits_base_duration_ms"]),
    ];
    for (to, req, events, more, fallback, ids) in buffs {
        let window = BuffWindow {
            events,
            duration_slot: 1,
            more,
            fallback,
        };
        let effect = transfer(T::BuffOwner, req, None, to, true, vec![], Some(window));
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
        reg.register_single(
            id,
            vec![mt(
                target,
                K::Flag(F::GrantUnholyMight),
                FLAG,
                TM::NONE,
                tags,
            )],
        )?;
    }
    #[rustfmt::skip]
    let gains = [
        ("enemies_in_presence_non_skill_base_all_damage_%_to_gain_as_chaos", T::Enemy, TM::NONE, None, D::Chaos, when(C::EnemyInPresence)),
        ("enemies_in_presence_physical_damage_%_to_gain_as_fire", T::Enemy, TM::NONE, Some(D::Physical), D::Fire, when(C::EnemyInPresence)),
        ("minion_physical_damage_%_to_gain_as_lightning", T::Minion, TM::MINION, Some(D::Physical), D::Lightning, vec![]),
        ("allies_in_presence_damage_%_to_gain_as_fire", T::AlliesInPresence, TM::NONE, None, D::Fire, vec![]),
        ("minions_deal_%_of_physical_damage_as_additional_chaos_damage", T::Minion, TM::MINION, Some(D::Physical), D::Chaos, vec![]),
        ("non_skill_base_all_damage_%_to_gain_as_fire_while_on_ground_fire_burn", T::Player, TM::NONE, None, D::Fire, when(C::OnIgnitedGround)),
        ("non_skill_base_all_damage_%_to_gain_as_fire_with_attacks_vs_burning_enemies", T::Player, TM::ATTACK, None, D::Fire, when(C::EnemyIgnited)),
        ("physical_damage_%_to_gain_as_fire_vs_heavy_stunned", T::Player, TM::NONE, Some(D::Physical), D::Fire, when(C::EnemyHeavyStunned)),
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
