//! A charm event checks the observed slot independently of its full-charge preview.
use super::{CoverageGate, FlagId, K, ModView, T, UnsupLog, Uses, V};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CharmEvent {
    Freeze,
    Bleed,
    Poison,
    Ignite,
    Shock,
    Stun,
    Slow,
    FireHit,
    ColdHit,
    LightningHit,
    ChaosHit,
    RareOrUniqueKill,
    Curse,
}

impl CharmEvent {
    pub(super) fn from_stat(id: &str) -> Option<Self> {
        Some(match id {
            "local_flask_use_on_affected_by_freeze" => Self::Freeze,
            "local_flask_use_on_affected_by_bleed" => Self::Bleed,
            "local_flask_use_on_affected_by_poison" => Self::Poison,
            "local_flask_use_on_affected_by_ignite" => Self::Ignite,
            "local_flask_use_on_affected_by_shock" => Self::Shock,
            "local_flask_use_on_stunned" => Self::Stun,
            "local_flask_use_on_affected_by_slow" => Self::Slow,
            "local_flask_use_on_fire_damage_taken" => Self::FireHit,
            "local_flask_use_on_cold_damage_taken" => Self::ColdHit,
            "local_flask_use_on_lightning_damage_taken" => Self::LightningHit,
            "local_flask_use_on_chaos_damage_taken" => Self::ChaosHit,
            "local_flask_use_on_killing_rare_or_unique_enemy" => Self::RareOrUniqueKill,
            "local_charm_trigger_when_cursed" => Self::Curse,
            _ => return None,
        })
    }
}

impl Uses {
    pub(in crate::calc) fn trigger_charms(
        &mut self,
        player: ModView<'_>,
        event: Option<CharmEvent>,
        gate: &mut CoverageGate,
    ) {
        let snap = player.snap;
        if player.flag(FlagId::CannotUseCharms, T::NONE) {
            return;
        }
        let spent = snap.var(V::ExpendedCharmSlot);
        if spent != 0.
            && !self
                .reports
                .iter()
                .any(|f| f.charm_slot.map(f64::from) == Some(spent))
        {
            gate.unsupported.log(
                "scenario",
                "expended_charm_slot",
                spent,
                "invalid_event_input",
            );
            return;
        }
        let pct = player.base(K::ExpendedCharmManaPct, T::CHARM);
        let cost = snap.max_mana * pct / 100.;
        for f in self.reports.iter_mut().filter(|f| f.trigger.is_some()) {
            if cost > 0. {
                f.on_use.insert("mana_if_expended".into(), cost);
            }
            if event != f.trigger {
                continue;
            }
            if f.uses_from_full > 0 && f.charm_slot.map(f64::from) != Some(spent) {
                f.triggered = true;
                continue;
            }
            if cost <= 0. {
                continue;
            }
            if !snap.vars.contains_key(&V::MissingManaPct) {
                gate.unsupported
                    .log0("scenario", "missing_mana_pct", V::MissingManaPct.missing());
                continue;
            }
            // Compare percentages so paying with exactly the remaining Mana succeeds.
            let available = 100. - snap.var(V::MissingManaPct);
            if available >= pct {
                f.triggered = true;
                f.on_use.insert("mana_spent".into(), cost);
            } else {
                f.on_use.insert(
                    "mana_shortfall".into(),
                    snap.max_mana * (pct - available) / 100.,
                );
            }
        }
    }
}
