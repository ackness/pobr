//! One-hit resource snapshot. The chaos example and the enemy hit are independent.

use crate::calc::StatSnapshot;
use crate::resolve::UnsupLog;
use crate::{ConditionKey, CoverageGate, ScenarioVar as V};

/// The current hit cannot provide its own Guard. Only a prior block can protect it.
pub(super) fn guard_from_block(snap: &mut StatSnapshot, pct: f64, gate: &mut CoverageGate) -> f64 {
    if pct <= 0. {
        return 0.;
    }
    let active = snap.has_cond(ConditionKey::BlockedRecently);
    snap.skill_use.insert("guard_per_100_blocked".into(), pct);
    let damage = snap.vars.get(&V::DamageBlocked).copied();
    if damage.is_some_and(|n| !n.is_finite() || n < 0.)
        || snap
            .vars
            .get(&V::SecondsSinceBlock)
            .is_some_and(|n| !n.is_finite() || *n < 0.)
    {
        gate.unsupported
            .log0("scenario", "damage_blocked", "invalid_event_input");
        return 0.;
    }
    let Some(blocked) = damage else {
        if active {
            gate.unsupported
                .log0("scenario", "damage_blocked", V::DamageBlocked.missing());
        }
        return 0.;
    };
    let guard = blocked * pct / 100.;
    snap.skill_use.insert("guard_on_block".into(), guard);
    if active { guard } else { 0. }
}

pub(super) struct HitPools {
    pub life: f64,
    pub ward: f64,
    pub guard: f64,
    pub nightguard: f64,
    /// Hit damage covered by ES, normal and chaos respectively.
    pub es: [f64; 2],
    pub mana: f64,
    pub mana_fraction: f64,
    pub companion: (f64, f64),
}

impl HitPools {
    pub fn redirect(&self, hit: f64) -> f64 {
        (hit * self.companion.0).min(self.companion.1)
    }

    fn after_guard(&self, hit: f64) -> f64 {
        (hit - self.redirect(hit) - self.guard).max(0.)
    }

    pub fn reserve(&self, hit: f64) -> f64 {
        self.after_guard(hit).min(self.nightguard)
    }

    pub fn capacity(&self, immediate: f64) -> [f64; 2] {
        // Ward protects only against lethal damage. Delayed loss applies to life alone.
        let protected = (self.life + self.ward) / immediate;
        let f = self.mana_fraction;
        let mana = if f >= 1. {
            self.mana
        } else {
            (protected * f / (1. - f)).min(self.mana)
        };
        self.es.map(|es| {
            let own = (protected + es + mana + self.guard + self.nightguard).max(0.);
            own + self.redirect(own / (1. - self.companion.0))
        })
    }

    /// Returns damage absorbed by ES, immediate life loss and deferred life loss.
    pub fn chaos_hit(&self, hit: f64, delayed: f64) -> (f64, f64, f64) {
        let damage = (self.after_guard(hit) - self.nightguard).max(0.);
        let absorbed = damage.min(self.es[1]);
        let after_es = damage - absorbed;
        let mana_taken = (after_es * self.mana_fraction).min(self.mana);
        let life = (after_es - mana_taken).max(0.);
        let loss = life * (1. - delayed);
        let protected = if loss >= self.life {
            (loss - (self.life - 1.).max(0.)).min(self.ward)
        } else {
            0.
        };
        (absorbed, loss - protected, life * delayed)
    }
}
