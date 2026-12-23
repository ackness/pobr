//! Totem defences of the selected skill: resistances, Life and the duration
//! multiplier.
//!
//! Game sources:
//! - Resistances: the totem monster's base resistances (`base/monster_resistances.json`,
//!   0 for every totem variety in this patch) plus the totem skill's
//!   `totem_elemental_resistance_%` / `totem_chaos_resistance_%` (level 20
//!   gems: 75 / 35), "Totems gain +#% to all Elemental Resistances" and
//!   `totem_maximum_all_elemental_resistances_%`. The maximum starts from the
//!   monster `base_maximum_all_resistances_%` (75); truncation, the hard cap and
//!   the −200 floor are the player's ([`super::offence::resolve_totem_resistance`]).
//! - Life: `TotemLifeBase` is the orchestrator's `floor(DefaultMonsterStats.AllyLife[level]
//!   × MonsterVarieties.LifeMultiplier)`, level from `MinionGemLevelScaling` for the
//!   totem gem; then `totem_life_+%` (INC) and `totem_life_+%_final` (MORE).
//! - Duration multiplier: `totem_duration_+%` (INC) and its MORE.
//! - Armour / Evasion / Energy Shield: `TotemArmourBase` / `TotemEvasionBase`
//!   are the orchestrator's `floor(DefaultMonsterStats.Armour/Evasion[level] ×
//!   MonsterTypes.Armour/Evasion / 100)` (Armour 100 for the Spell, Ballista,
//!   Ancestral Warrior and Mortar Cannon totems, 0 for Shockwave and Dark
//!   Effigy; Evasion 0 for every totem type). Energy Shield is
//!   `MonsterTypes.EnergyShieldFromLife` (0 for every totem type) of TotemLife
//!   plus `totem_maximum_energy_shield`, scaled by `totem_energy_shield_+%`.
//!   No game table gives a totem Block chance, so none is reported.
//! - Auras: a totem is an Ally in the character's Presence, and an aura affects
//!   "you and Allies in your Presence" (Purity of Fire: "Aura grants +#% to Fire
//!   Resistance"), so the character's auras and ally-only auras (`ExtraAura`)
//!   add their resistances to the totem's ([`aura_resistances`]), scaled like
//!   on a minion with no effect-on-self modifiers of its own. Assumes the totem
//!   stands in the Presence; no in-game test.
//!
//! - Limit: `TotemLimitBase` is the totem gem's `base_number_of_totems_allowed`;
//!   `ActiveTotemLimit` BASE adds "+# to maximum number of Summoned Totems"
//!   (`number_of_additional_totems_allowed`, and the attack / spell / melee /
//!   ballista variants through their skill tags), MORE doubles it ("Your Totem
//!   Limit is doubled", `keystone_ancestral_bond`) and OVERRIDE fixes it
//!   (`non_modifiable_totem_limit`). Only reported: DPS still counts one totem.
//!
//! Nothing here changes DPS or the number of totems.

use pobr_data::prelude::*;

use crate::{CalcConfig, ModDb};

use super::{Env, offence::SharedResistance};

pub(crate) const ELEMENTS: [&str; 4] = ["Fire", "Cold", "Lightning", "Chaos"];

/// The terms of `TotemLife`: base × max((1 + INC/100) × MORE, 0), rounded.
pub(crate) struct TotemLifeTerms {
    pub(crate) base: f64,
    pub(crate) inc: f64,
    pub(crate) more: f64,
    pub(crate) value: f64,
}

pub(crate) fn life_terms(db: &ModDb, cfg: &CalcConfig) -> TotemLifeTerms {
    let base = db.sum_by_name(ModType::Base, cfg, &["TotemLifeBase"]);
    let names = ["TotemLife"];
    let inc = db.sum_by_name(ModType::Inc, cfg, &names);
    let more = db.more_by_name(cfg, &names);
    let value = (base * ((1.0 + inc / 100.0) * more).max(0.0)).round();
    TotemLifeTerms {
        base,
        inc,
        more,
        value,
    }
}

/// The terms of `TotemLifeRegen`: `max(0, TotemLife * TotemLifeRegenPercent / 100)`.
pub(crate) struct TotemLifeRegenTerms {
    pub(crate) life: f64,
    pub(crate) percent: f64,
    pub(crate) value: f64,
}

pub(crate) fn life_regen_terms(db: &ModDb, cfg: &CalcConfig, life: f64) -> TotemLifeRegenTerms {
    let percent = db.sum_by_name(ModType::Base, cfg, &["TotemLifeRegenPercent"]);
    let value = (life * percent / 100.0).max(0.0);
    TotemLifeRegenTerms {
        life,
        percent,
        value,
    }
}

/// A totem defence ([`defence_terms`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TotemDefence {
    Armour,
    Evasion,
    EnergyShield,
}

/// The terms of a totem defence: `round(base × max((1 + INC/100) × MORE, 0))`.
/// `from_life` is the Energy Shield share of TotemLife (0 for the others).
pub(crate) struct TotemDefenceTerms {
    pub(crate) base: f64,
    pub(crate) from_life: f64,
    pub(crate) from_ally: f64,
    pub(crate) inc: f64,
    pub(crate) more: f64,
    pub(crate) value: f64,
}

pub(crate) fn defence_terms(
    db: &ModDb,
    cfg: &CalcConfig,
    defence: TotemDefence,
    life: f64,
) -> TotemDefenceTerms {
    let (base_name, name) = match defence {
        TotemDefence::Armour => ("TotemArmourBase", "TotemArmour"),
        TotemDefence::Evasion => ("TotemEvasionBase", "TotemEvasion"),
        TotemDefence::EnergyShield => ("TotemEnergyShieldBase", "TotemEnergyShield"),
    };
    let names = [name];
    let from_life = if defence == TotemDefence::EnergyShield {
        let pct = db.sum_by_name(ModType::Base, cfg, &["TotemEnergyShieldFromLife"]);
        (life * pct / 100.0).round()
    } else {
        0.0
    };
    // As with Aura resistance calculations, the selected totem is taken to
    // be in the player's Presence when buffs are enabled.
    let from_ally = if defence == TotemDefence::Armour && cfg.mode_buffs && has_totem(db, cfg) {
        db.sum_by_name(ModType::Base, cfg, &["ArmourGrantedToAllies"])
    } else {
        0.0
    };
    let base = db.sum_by_name(ModType::Base, cfg, &[base_name])
        + db.sum_by_name(ModType::Base, cfg, &names)
        + from_life
        + from_ally;
    let inc = db.sum_by_name(ModType::Inc, cfg, &names);
    let more = db.more_by_name(cfg, &names);
    let value = (base * ((1.0 + inc / 100.0) * more).max(0.0)).round();
    TotemDefenceTerms {
        base,
        from_life,
        from_ally,
        inc,
        more,
        value,
    }
}

/// The terms of `ActiveTotemLimit`: `override` or
/// `max(floor((TotemLimitBase + additional) × MORE), 0)`; 0 without a totem.
pub(crate) struct TotemLimitTerms {
    pub(crate) base: f64,
    pub(crate) additional: f64,
    pub(crate) more: f64,
    pub(crate) override_value: Option<f64>,
    pub(crate) value: f64,
}

/// A Ballista's capacity belongs to the host even when its socketed attack
/// is selected. Retain the attack's types while exposing the host category
/// to capacity modifiers; this does not change support compatibility.
pub(crate) fn limit_cfg(cfg: &CalcConfig) -> CalcConfig {
    let mut cfg = cfg.clone();
    if cfg.condition("BallistaSkill") {
        cfg.skill_types |= SkillTypes::TOTEMS_ARE_BALLISTAE;
    }
    cfg
}

pub(crate) fn limit_terms(db: &ModDb, cfg: &CalcConfig) -> TotemLimitTerms {
    let cfg = &limit_cfg(cfg);
    let names = ["ActiveTotemLimit"];
    let base = db.sum_by_name(ModType::Base, cfg, &["TotemLimitBase"]);
    let additional = db.sum_by_name(ModType::Base, cfg, &names)
        + if cfg.condition("BallistaSkill") {
            db.sum_by_name(ModType::Base, cfg, &["ActiveBallistaLimit"])
        } else {
            0.0
        };
    let more = db.more_by_name(cfg, &names);
    let override_value = db.override_(cfg, "ActiveTotemLimit");
    let value = if has_totem(db, cfg) {
        override_value
            .unwrap_or_else(|| ((base + additional) * more).floor())
            .max(0.0)
    } else {
        0.0
    };
    TotemLimitTerms {
        base,
        additional,
        more,
        override_value,
        value,
    }
}

fn defence_stat(stat: &str) -> Option<TotemDefence> {
    Some(match stat {
        "TotemArmour" => TotemDefence::Armour,
        "TotemEvasion" => TotemDefence::Evasion,
        "TotemEnergyShield" => TotemDefence::EnergyShield,
        _ => return None,
    })
}

/// `(1 + INC/100) × MORE` of `TotemDuration`, at least 0.
pub(crate) fn duration_mod_terms(db: &ModDb, cfg: &CalcConfig) -> (f64, f64, f64) {
    let names = ["TotemDuration"];
    let inc = db.sum_by_name(ModType::Inc, cfg, &names);
    let more = db.more_by_name(cfg, &names);
    (inc, more, ((1.0 + inc / 100.0) * more).max(0.0))
}

/// Whether the selected skill places a totem (the orchestrator stores the
/// totem's base Life only then).
fn has_totem(db: &ModDb, cfg: &CalcConfig) -> bool {
    db.sum_by_name(ModType::Base, cfg, &["TotemLifeBase"]) > 0.0
}

/// What the character's auras add to each totem resistance (Fire, Cold,
/// Lightning, Chaos): the same aura modifiers a minion receives
/// ([`super::buff_pass::auras_on_minion`], plus the ally-only `ExtraAura`
/// lists), read with the player's resistance names. Zero without a totem.
pub(crate) fn aura_resistances(env: &Env) -> [SharedResistance; 4] {
    let mut out = [SharedResistance::default(); 4];
    if !has_totem(&env.player.mod_db, &env.cfg) {
        return out;
    }
    let empty = ModDb::new();
    let (mut mods, conditions) = super::buff_pass::auras_on_minion(env, &empty, &env.cfg, true);
    mods.extend(super::perform::extra_aura_mods(env));
    if mods.is_empty() {
        return out;
    }
    let mut aura_db = ModDb::new();
    aura_db.add_list(mods);
    let mut aura_cfg = env.cfg.clone();
    for condition in conditions {
        aura_cfg.conditions.insert(condition, true);
    }
    const ELEMENT_RESIST_NAMES: [(&[&str], &[&str]); 4] = [
        (
            &["FireResistance", "FireResist", "ElementalResist"],
            &[
                "MaximumFireResistance",
                "FireResistMax",
                "MaximumAllElementalResistances",
                "ElementalResistMax",
            ],
        ),
        (
            &["ColdResistance", "ColdResist", "ElementalResist"],
            &[
                "MaximumColdResistance",
                "ColdResistMax",
                "MaximumAllElementalResistances",
                "ElementalResistMax",
            ],
        ),
        (
            &["LightningResistance", "LightningResist", "ElementalResist"],
            &[
                "MaximumLightningResistance",
                "LightningResistMax",
                "MaximumAllElementalResistances",
                "ElementalResistMax",
            ],
        ),
        (
            &["ChaosResistance", "ChaosResist"],
            &["MaximumChaosResistance", "ChaosResistMax"],
        ),
    ];
    for (i, &(res, max)) in ELEMENT_RESIST_NAMES.iter().enumerate() {
        out[i] = SharedResistance {
            flat: aura_db.sum_by_name(ModType::Base, &aura_cfg, res),
            inc: aura_db.sum_by_name(ModType::Inc, &aura_cfg, res),
            max: aura_db.sum_by_name(ModType::Base, &aura_cfg, max),
        };
    }
    out
}

pub(super) fn calculate(env: &mut Env) {
    let auras = aura_resistances(env);
    let db = &env.player.mod_db;
    let cfg = &env.cfg;
    let mut resist = [0.0; 4];
    let mut total = [0.0; 4];
    let mut missing = [0.0; 4];
    for (i, element) in ELEMENTS.iter().enumerate() {
        let r = super::offence::resolve_totem_resistance(
            db,
            cfg,
            element,
            *element != "Chaos",
            auras[i],
        );
        resist[i] = r.final_value;
        total[i] = r.total;
        missing[i] = (r.max - r.final_value).max(0.0);
    }
    let life = life_terms(db, cfg).value;
    let life_regen = life_regen_terms(db, cfg, life).value;
    let duration = duration_mod_terms(db, cfg).2;
    let [armour, evasion, energy_shield] = [
        TotemDefence::Armour,
        TotemDefence::Evasion,
        TotemDefence::EnergyShield,
    ]
    .map(|defence| defence_terms(db, cfg, defence, life).value);
    let limit = limit_terms(db, cfg).value;
    let out = &mut env.player.output;
    out.active_totem_limit = limit;
    out.totem_armour = armour;
    out.totem_evasion = evasion;
    out.totem_energy_shield = energy_shield;
    out.totem_resist = resist;
    out.totem_resist_total = total;
    out.missing_totem_resist = missing;
    out.totem_life = life;
    out.totem_life_regen = life_regen;
    out.totem_duration_mod = duration;
}

/// The derived detail of a totem field, from the same terms as [`calculate`].
pub fn detail(env: &Env, stat: &str) -> Option<super::DerivedDetail> {
    let db = &env.player.mod_db;
    let cfg = &env.cfg;
    let (formula, inputs): (String, Vec<(&str, f64)>) = match stat {
        "TotemLife" => {
            let t = life_terms(db, cfg);
            (
                "round(TotemLifeBase * max((1 + TotemLifeInc / 100) * TotemLifeMore, 0), 0)".into(),
                vec![
                    ("TotemLifeBase", t.base),
                    ("TotemLifeInc", t.inc),
                    ("TotemLifeMore", t.more),
                ],
            )
        }
        "TotemLifeRegen" => {
            let t = life_regen_terms(db, cfg, life_terms(db, cfg).value);
            (
                "max(0, TotemLife * TotemLifeRegenPercent / 100)".into(),
                vec![("TotemLife", t.life), ("TotemLifeRegenPercent", t.percent)],
            )
        }
        stat if defence_stat(stat).is_some() => {
            let defence = defence_stat(stat)?;
            let t = defence_terms(db, cfg, defence, life_terms(db, cfg).value);
            let mut inputs = vec![
                ("TotemDefenceBase", t.base),
                ("TotemDefenceInc", t.inc),
                ("TotemDefenceMore", t.more),
            ];
            if defence == TotemDefence::EnergyShield {
                inputs.push(("TotemEnergyShieldFromLife", t.from_life));
            }
            if t.from_ally != 0.0 {
                inputs.push(("ArmourGrantedToAllies", t.from_ally));
            }
            return Some(super::DerivedDetail {
                formula:
                    "round(TotemDefenceBase * max((1 + TotemDefenceInc / 100) * TotemDefenceMore, 0), 0)"
                        .into(),
                inputs: inputs[..3]
                    .iter()
                    .map(|(id, value)| (id.to_string(), *value))
                    .collect(),
                context: inputs[3..]
                    .iter()
                    .map(|(id, value)| (id.to_string(), *value))
                    .collect(),
            });
        }
        "ActiveTotemLimit" => {
            let t = limit_terms(db, cfg);
            match t.override_value {
                Some(value) if has_totem(db, cfg) => (
                    "max(TotemLimitOverride, 0)".into(),
                    vec![("TotemLimitOverride", value)],
                ),
                _ => (
                    "HasTotem * max(floor((TotemLimitBase + AdditionalTotemLimit) * TotemLimitMore), 0)"
                        .into(),
                    vec![
                        ("HasTotem", f64::from(u8::from(has_totem(db, cfg)))),
                        ("TotemLimitBase", t.base),
                        ("AdditionalTotemLimit", t.additional),
                        ("TotemLimitMore", t.more),
                    ],
                ),
            }
        }
        "TotemDurationMod" => {
            let (inc, more, _) = duration_mod_terms(db, cfg);
            (
                "max((1 + TotemDurationInc / 100) * TotemDurationMore, 0)".into(),
                vec![("TotemDurationInc", inc), ("TotemDurationMore", more)],
            )
        }
        _ => {
            let (i, view) = resist_stat(stat)?;
            let element = ELEMENTS[i];
            let r = super::offence::resolve_totem_resistance(
                db,
                cfg,
                element,
                element != "Chaos",
                aura_resistances(env)[i],
            );
            match view {
                "total" => match r.override_total {
                    Some(_) => (
                        "TotemResistanceOverride".into(),
                        vec![("TotemResistanceOverride", r.total)],
                    ),
                    None => {
                        // Truncated toward zero, like the player's.
                        let round = if r.total < 0.0 { "ceil" } else { "floor" };
                        (
                            format!(
                                "{round}(TotemResistanceFlat * max((1 + TotemResistanceInc / 100) * TotemResistanceMore, 0))"
                            ),
                            vec![
                                ("TotemResistanceFlat", r.base + r.flat),
                                ("TotemResistanceInc", r.inc),
                                ("TotemResistanceMore", r.more),
                            ],
                        )
                    }
                },
                "final" => (
                    "max(min(TotemResistanceTotal, MaximumTotemResistance), ResistanceFloor)"
                        .into(),
                    vec![
                        ("TotemResistanceTotal", r.total),
                        ("MaximumTotemResistance", r.max),
                        ("ResistanceFloor", cfg.constants.game().resist_floor),
                    ],
                ),
                _ => (
                    "max(0, MaximumTotemResistance - TotemResistance)".into(),
                    vec![
                        ("MaximumTotemResistance", r.max),
                        ("TotemResistance", r.final_value),
                    ],
                ),
            }
        }
    };
    Some(super::DerivedDetail {
        formula,
        inputs: inputs
            .into_iter()
            .map(|(id, value)| (id.to_string(), value))
            .collect(),
        context: Vec::new(),
    })
}

/// `(element index, view)` of a totem resistance display id.
pub fn resist_stat(stat: &str) -> Option<(usize, &'static str)> {
    for (i, element) in ELEMENTS.iter().enumerate() {
        let rest = if let Some(rest) = stat.strip_prefix("MissingTotem") {
            rest.strip_prefix(element)
                .filter(|rest| *rest == "Resist")
                .map(|_| "missing")
        } else if let Some(rest) = stat.strip_prefix("Totem") {
            rest.strip_prefix(element).and_then(|rest| match rest {
                "Resist" => Some("final"),
                "ResistTotal" => Some("total"),
                _ => None,
            })
        } else {
            None
        };
        if let Some(view) = rest {
            return Some((i, view));
        }
    }
    None
}
