//! Build-code events without a game GrantedEffects row or a sustained use rate.

use pobr_data::constants::DamageType;
use pobr_data::modifier::{ModFlags, ModType};
use pobr_rules::{session::CompletedCalculationSession, skill_env::ActiveEffect};
use serde::Serialize;

use super::selection_memo::SelectionMemo;
use super::skill::resolve::{MainSelection, resolve_main_selection};
use crate::{Build, BuildData, build::SocketGroup};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub enum BuildEventKind {
    Thorns,
    EnemyExplode,
}

impl BuildEventKind {
    pub(crate) fn from_export(source: Option<&str>, skill_id: &str) -> Option<Self> {
        match (source, skill_id) {
            (Some("Thorns"), "ThornsPlayer") => Some(Self::Thorns),
            (Some("Explode"), "EnemyExplode") => Some(Self::EnemyExplode),
            _ => None,
        }
    }

    pub(super) fn for_effect(group: &SocketGroup, effect: &ActiveEffect<'_>) -> Option<Self> {
        let gem = group.gem_skills.get(effect.gem_index)?;
        if group.slot.is_some()
            || !group.gem_ids.is_empty()
            || gem.base_gem_id.is_some()
            || gem.skill_id != effect.skill_id
        {
            return None;
        }
        Self::from_export(group.source.as_deref(), effect.skill_id)
    }

    pub(super) fn measure(
        self,
        session: &CompletedCalculationSession,
        group: &SocketGroup,
    ) -> BuildEvent {
        let mut event = BuildEvent {
            kind: self,
            average_hit: None,
            chance_percent: None,
        };
        let db = session.mod_db();
        match self {
            Self::Thorns => {
                let mut cfg = session.config().clone().with_flags(ModFlags::THORNS);
                let average = [
                    DamageType::Physical,
                    DamageType::Fire,
                    DamageType::Cold,
                    DamageType::Lightning,
                    DamageType::Chaos,
                ]
                .into_iter()
                .filter_map(|damage_type| {
                    cfg.damage_type = Some(damage_type);
                    let prefix = damage_type.as_str();
                    let typed_damage = format!("{prefix}Damage");
                    // Mods.datc64's thorns_minimum/maximum_base_*_damage supply
                    // the event's range. Text ranges use the DamageMin/Max
                    // names; skill stat maps also use the shorter Min/Max.
                    let range_end = |end| {
                        db.sum_where(
                            ModType::Base,
                            &cfg,
                            &[format!("{prefix}{end}"), format!("{typed_damage}{end}")],
                            |modifier| modifier.flags.intersects(ModFlags::THORNS),
                        )
                    };
                    let base = f64::midpoint(range_end("Min"), range_end("Max"));
                    if base <= 0.0 {
                        return None;
                    }
                    let names = ["Damage", typed_damage.as_str(), "ElementalDamage"];
                    let names = if damage_type.is_elemental() {
                        &names[..]
                    } else {
                        &names[..2]
                    };
                    let inc = db.sum_by_name(ModType::Inc, &cfg, names);
                    Some((base * (1.0 + inc / 100.0) * db.more_by_name(&cfg, names)).max(0.0))
                })
                .reduce(|total, damage| total + damage);
                event.average_hit = average.filter(|damage| damage.is_finite());
            }
            Self::EnemyExplode if group.gem_skills.len() == 1 => {
                // The export has no per-row source key. A single known chance
                // is usable without assuming how multiple sources combine.
                let cfg = session.config();
                let mut chances = db
                    .contributions(ModType::Base, cfg, &["EnemyExplodeChance".into()])
                    .into_iter()
                    .map(|row| row.value)
                    .chain(
                        db.list_nested(cfg, "ExplodeMod")
                            .into_iter()
                            .filter(|modifier| modifier.name.as_str() == "EnemyExplodeChance")
                            .filter_map(|modifier| modifier.effective_number(cfg)),
                    )
                    .filter(|chance| chance.is_finite() && *chance > 0.0);
                if let Some(chance) = chances.next()
                    && chances.next().is_none()
                {
                    event.chance_percent = Some(chance.min(100.0));
                }
            }
            Self::EnemyExplode => {}
        }
        event
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct BuildEvent {
    pub kind: BuildEventKind,
    /// Modelled non-critical Thorns hit before enemy mitigation.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-rs", ts(optional))]
    pub average_hit: Option<f64>,
    /// Percentage for a qualifying kill, when the source can be determined.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-rs", ts(optional))]
    pub chance_percent: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct MainBuildEvent {
    pub group_index: usize,
    pub active_skill_index: usize,
    pub skill_id: String,
    pub event: BuildEvent,
}

pub(crate) fn main_event_in_view(
    prepared: &Build,
    data: &BuildData,
    session: &CompletedCalculationSession,
) -> Option<MainBuildEvent> {
    let memo = SelectionMemo::new(data);
    let MainSelection::Event {
        group_index,
        effect,
        kind,
    } = resolve_main_selection(memo.scoped_to(prepared))?
    else {
        return None;
    };
    Some(MainBuildEvent {
        group_index,
        active_skill_index: effect.active_skill_index,
        skill_id: effect.skill_id.to_owned(),
        event: kind.measure(session, &prepared.socket_groups[group_index]),
    })
}

pub(super) const EVENT_RATE_LIMIT: &str = "Combat event rate is not modelled";
