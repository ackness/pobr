//! Shared rule-construction helpers and cross-module binding tables.

use super::{
    AggMode as M, BindingRegistry, EffectOp, FlagId as F, Glory as G, ModKey as K, ModTag as Tag,
    StatRef as SR, TagMask as TM, TargetSel as T, UnitKind as U, ValueExpr,
};

pub(crate) fn modifier(
    target: T,
    key: K,
    (mode, unit): (M, U),
    req: TM,
    exc: TM,
    expr: ValueExpr,
    tags: Vec<Tag>,
) -> EffectOp {
    EffectOp::Mod {
        target,
        key,
        mode,
        unit,
        req,
        exc,
        expr,
        tags,
    }
}

pub(crate) fn m(target: T, key: K, kind: (M, U), req: TM) -> EffectOp {
    mt(target, key, kind, req, vec![])
}

pub(crate) fn mt(target: T, key: K, kind: (M, U), req: TM, tags: Vec<Tag>) -> EffectOp {
    modifier(target, key, kind, req, TM::NONE, ValueExpr::Slot(0), tags)
}

pub(crate) fn mflag(target: T, flag: F, req: TM) -> EffectOp {
    m(target, K::Flag(flag), FLAG, req)
}

pub(crate) fn per(stat: SR, div: f64) -> Tag {
    Tag::PerStat {
        stat,
        div,
        cap: None,
    }
}

pub(crate) fn percent(stat: SR) -> Tag {
    Tag::PercentStat { stat, cap: None }
}

// Pair aggregation with the usual native unit. Keep exceptional units explicit.
pub(crate) const INC: (M, U) = (M::Inc, U::PercentPoints);
pub(crate) const MORE: (M, U) = (M::More, U::PercentPoints);
pub(crate) const OVERRIDE_PCT: (M, U) = (M::Override, U::PercentPoints);
pub(crate) const PERCENT: (M, U) = (M::Base, U::PercentPoints);
pub(crate) const FLAT: (M, U) = (M::Base, U::Flat);
pub(crate) const FLAG: (M, U) = (M::Flag, U::Flat);
pub(crate) const PER_MINUTE: (M, U) = (M::Base, U::PerMinute);
pub(crate) const MILLISECONDS: (M, U) = (M::Base, U::Milliseconds);
pub(crate) const PERMYRIAD: (M, U) = (M::Base, U::Permyriad);

pub(crate) type Field<'a, Extra = Option<Tag>> = (&'a str, K, (M, U), TM, Extra);
pub(crate) type ModifierRule<'a> = (&'a str, K, (M, U), TM);

/// Bind interdependent parameters from a single source, even if the native order changes.
pub(crate) fn bundle<E: Clone + IntoIterator<Item = Tag>>(
    reg: &mut BindingRegistry,
    target: T,
    fields: &[Field<'_, E>],
) -> Result<(), String> {
    let (names, ops) = fields
        .iter()
        .enumerate()
        .map(|(i, &(name, key, kind, req, ref tag))| {
            let op = modifier(
                target,
                key,
                kind,
                req,
                TM::NONE,
                ValueExpr::Slot(i),
                tag.clone().into_iter().collect(),
            );
            (name.into(), op)
        })
        .unzip();
    reg.register_multi(names, ops)
}

pub(crate) fn reg_all(
    reg: &mut BindingRegistry,
    target: T,
    rows: &[ModifierRule<'_>],
) -> Result<(), String> {
    for &(id, key, kind, req) in rows {
        reg.register_single(id, vec![m(target, key, kind, req)])?;
    }
    Ok(())
}

pub(crate) fn reg_tagged<E: Clone + Into<Tag>>(
    reg: &mut BindingRegistry,
    target: T,
    rows: &[Field<'_, E>],
) -> Result<(), String> {
    for (id, key, kind, req, tag) in rows.iter().cloned() {
        reg.register_single(id, vec![mt(target, key, kind, req, vec![tag.into()])])?;
    }
    Ok(())
}

/// Only events sourced from monster power scale with the unique-monster penalty.
pub(crate) const POWER_EVENTS: &[(&str, G)] = &[
    ("attack_hit", G::AttackHit),
    ("heavy_stun", G::HeavyStun),
    ("ignite", G::Ignite),
    ("armour_break", G::ArmourBreak),
    ("freeze", G::Freeze),
    ("elemental_hit", G::ElementalHit),
    ("chaos_hit", G::ChaosHit),
];

/// Only on-hit chances with a minion report field count as executed.
pub(crate) const MINION_HIT_CHANCES: &[(TM, &str)] = &[
    (TM::WITHER, "minion_wither_on_hit_pct"),
    (TM::MAIM, "minion_maim_on_hit_pct"),
    (TM::BLIND, "minion_blind_on_hit_pct"),
    (TM::KNOCKBACK, "minion_knockback_on_hit_pct"),
];

// A single definition drives both binding and per-recipient projections.
pub(crate) type PresenceGrant = Field<'static, &'static str>;

#[rustfmt::skip]
pub(crate) const RECIPIENT_STATS: &[PresenceGrant] = &[
    ("movement_speed_+%", K::MovementSpeed, INC, TM::MOVE, "ally_movement_speed_mult"),
    ("damage_+%", K::Damage, INC, TM::NONE, "ally_damage_mult"),
    ("critical_strike_chance_+%", K::CritChance, INC, TM::NONE, "ally_crit_chance_mult"),
    ("critical_strike_multiplier_+", K::CritMult, INC, TM::NONE, "ally_crit_bonus_mult"),
    ("attack_speed_+%", K::Speed, INC, TM::ATTACK, "ally_attack_speed_mult"),
    ("cast_speed_+%", K::Speed, INC, TM::SPELL, "ally_cast_speed_mult"),
];

#[rustfmt::skip]
pub(crate) const PRESENCE: &[PresenceGrant] = &[
    ("accuracy_rating", K::Accuracy, FLAT, TM::NONE, "ally_accuracy_rating"),
    ("life_regeneration_rate_per_minute", K::LifeRegen, PER_MINUTE, TM::NONE, "ally_life_regen"),
    ("life_regeneration_rate_per_minute_equal_to_their_maximum_life_%", K::LifeRegenPct, PER_MINUTE, TM::NONE, "ally_life_regen_pct"),
    ("mana_regeneration_rate_+%", K::ManaRegen, INC, TM::NONE, "ally_mana_regen_mult"),
    ("resist_all_elements_%", K::Resist, PERCENT, TM::ELEM, "ally_elemental_resist_pct"),
    ("additional_maximum_all_elemental_resistances_%", K::MaxResist, PERCENT, TM::ELEM, "ally_max_elemental_resist_pct"),
    ("chaos_damage_resistance_%", K::Resist, PERCENT, TM::CHAOS, "ally_chaos_resist_pct"),
    ("glory_generation_+%", K::GloryGen, INC, TM::BANNER, "ally_glory_gen_mult"),
    ("all_ailment_duration_on_self_+%", K::SelfAilmentDuration, INC, TM::AILMENT, "ally_self_ailment_duration_mult"),
];

/// Only grant channels with a per-recipient result count as executed.
pub(crate) fn presence_fields() -> impl Iterator<Item = (K, M, TM, &'static str)> {
    PRESENCE
        .iter()
        .chain(RECIPIENT_STATS)
        .map(|&(_, key, (mode, _), tag, name)| (key, mode, tag, name))
        .chain([
            (K::Armour, M::Base, TM::NONE, "ally_armour"),
            (K::Evasion, M::Base, TM::NONE, "ally_evasion"),
            (K::ManaRegen, M::Base, TM::NONE, "ally_mana_regen"),
            (K::RageRegen, M::Base, TM::NONE, "ally_rage_per_second"),
            (
                K::StunThreshold,
                M::Inc,
                TM::NONE,
                "ally_stun_threshold_mult",
            ),
            (
                K::AilmentThreshold,
                M::Inc,
                TM::NONE,
                "ally_ailment_threshold_mult",
            ),
        ])
}

#[rustfmt::skip]
pub(crate) const SHADE_RULES: &[ModifierRule<'static>] = &[
    ("shade_maximum_life_+%", K::Life, INC, TM::NONE),
    ("shade_duration_+%", K::SkillDuration, INC, TM::NONE),
    ("base_number_of_shades_limit_+", K::ExtraLimit, FLAT, TM::NONE),
    ("support_shade_maximum_life_+%_final", K::Life, MORE, TM::NONE),
    ("support_shade_all_elemental_resistance_%", K::Resist, PERCENT, TM::ELEM),
    ("shade_takes_%_damage_before_you", K::HitDamageRedirect, PERCENT, TM::NONE),
];

/// Builds the compile-time checked default binding registry.
pub fn build_default_registry() -> Result<BindingRegistry, String> {
    let mut reg = BindingRegistry::new();
    crate::rules_damage::register(&mut reg)?;
    crate::resolve::gems::register(&mut reg)?;
    crate::rules_items::register_items(&mut reg)?;
    crate::rules_passives::register_passive_and_defence_rules(&mut reg)?;
    crate::rules_supports::register_supports(&mut reg)?;
    Ok(reg)
}
