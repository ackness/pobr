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
    pub base_life: f64,
    pub base_crit_pct: f64,
    pub base_elem_resist: f64,
    pub damage_type: Option<DamageType>,
    pub is_spell: bool,
    pub skill_types: Vec<String>,
    pub deals_no_damage: bool,
}

impl Default for MinionSpec {
    fn default() -> Self {
        Self {
            base_damage: 0.0,
            base_damages: None,
            base_aps: 0.0,
            cooldown_ms: None,
            base_life: 0.0,
            base_crit_pct: 5.0,
            base_elem_resist: 0.0,
            damage_type: None,
            is_spell: false,
            skill_types: Vec::new(),
            deals_no_damage: false,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub(crate) struct MinionSummary {
    pub dps: f64,
    pub max_life: f64,
    pub aps: f64,
    pub elem_resist: f64,
}

pub(super) fn evaluate_minion(
    build: &BuildSpec,
    actors: &ActorInputs,
    snap: &StatSnapshot,
) -> MinionSummary {
    let Some(m) = &build.minion else {
        return MinionSummary::default();
    };
    let (mv, ev) = (
        actors.mods.view(TargetSel::Minion, snap),
        actors.mods.view(TargetSel::Enemy, snap),
    );
    let style = if !m.skill_types.is_empty() {
        let mut mask = super::skill_types_to_mask(&m.skill_types);
        if (mask & (TagMask::ATTACK | TagMask::SPELL)).0 == 0 {
            mask |= if m.is_spell {
                TagMask::SPELL
            } else {
                TagMask::ATTACK
            };
        }
        mask
    } else if m.is_spell {
        TagMask::SPELL | TagMask::AREA
    } else {
        TagMask::ATTACK | TagMask::MELEE
    };
    let base_ctx = TagMask::MINION | style;
    let crit_chance = if mv.flag(FlagId::CannotCrit, base_ctx) {
        0.0
    } else {
        ((m.base_crit_pct.max(0.0)
            * (1.0 + mv.inc(ModKey::CritChance, base_ctx) / 100.0).max(0.0)
            * mv.more(ModKey::CritChance, base_ctx))
            / 100.0)
            .clamp(0.0, 1.0)
    };
    let crit_mult = (1.0 + mv.eval(ModKey::CritMult, base_ctx, 100.0) / 100.0).max(1.0);
    let crit_factor = if build.scenario.apply_crit_average && crit_chance > 0.0 {
        1.0 + crit_chance * (crit_mult - 1.0)
    } else {
        1.0
    };
    let elem_dmgs = m.base_damages.unwrap_or_else(|| {
        let mut a = [0.0; 5];
        a[m.damage_type.unwrap_or(DamageType::Physical).idx()] = m.base_damage.max(0.0);
        a
    });
    let no_mit = m.base_damages.is_none() && m.damage_type.is_none();
    let mut avg_hit = 0.0_f64;
    for dt in DamageType::ALL {
        let base = if m.deals_no_damage {
            0.0
        } else {
            elem_dmgs[dt.idx()].max(0.0)
        };
        let ctx = base_ctx | TagMask::damage_ctx(dt);
        let is_elem = matches!(
            dt,
            DamageType::Fire | DamageType::Cold | DamageType::Lightning
        );
        if base <= 0.0
            || (is_elem && mv.flag(FlagId::DealNoElementalDamage, ctx))
            || (dt == DamageType::Chaos && mv.flag(FlagId::DealNoChaosDamage, ctx))
        {
            continue;
        }
        let pre_mit = (base
            * (1.0 + mv.inc(ModKey::Damage, ctx) / 100.0).max(0.0)
            * mv.more(ModKey::Damage, ctx))
        .max(0.0)
            * crit_factor;
        let mit = if no_mit {
            1.0
        } else if dt == DamageType::Physical {
            let arm = build.scenario.enemy_armour.max(0.0);
            let pdr = if arm > 0.0 && pre_mit > 0.0 {
                (arm / (arm + 10.0 * pre_mit)).min(0.90)
            } else {
                0.0
            };
            (1.0 - pdr) * (1.0 - build.scenario.enemy_resists[0].clamp(-200.0, 90.0) / 100.0)
        } else {
            let eff_res = (build.scenario.enemy_resists[dt.idx()]
                + build.scenario.enemy_exposures[dt.idx()])
            .clamp(-200.0, 90.0);
            (1.0 - eff_res / 100.0).max(0.0)
        };
        let dt_taken = (1.0 + ev.inc(ModKey::EnemyDamageTaken, ctx) / 100.0).max(0.0)
            * ev.more(ModKey::EnemyDamageTaken, ctx);
        avg_hit += (pre_mit * mit * dt_taken).max(0.0);
    }

    let mut aps = (m.base_aps.max(0.0)
        * (1.0 + mv.inc(ModKey::Speed, base_ctx) / 100.0).max(0.0)
        * mv.more(ModKey::Speed, base_ctx))
    .max(0.0);
    if aps > 0.0
        && let Some(cd_ms) = m.cooldown_ms.filter(|&c| c > 0.0)
    {
        let eff_cd = ((cd_ms / 1000.0) / super::SERVER_TICK_S).ceil() * super::SERVER_TICK_S;
        aps = aps.min(1.0 / eff_cd);
    }
    let max_life = mv
        .eval(ModKey::Life, base_ctx, m.base_life.max(0.0))
        .max(0.0);
    let elem_resist = mv
        .eval(
            ModKey::Resist,
            TagMask::MINION | TagMask::damage_ctx(DamageType::Fire),
            m.base_elem_resist,
        )
        .min(75.0);

    MinionSummary {
        dps: avg_hit * aps,
        max_life,
        aps,
        elem_resist,
    }
}
