//! Skill-local modifiers evaluated for both the selected skill and other linked groups.
use super::{ModKey as K, ModView, TagMask};

#[derive(Debug, Clone, Copy)]
pub(crate) struct Cooldown {
    pub uses: f64,
    pub recovery: f64,
    pub seconds: Option<f64>,
}

impl ModView<'_> {
    // Acceleration and movement lock govern the rest of the animation.
    pub(super) fn opening_speed(self, ctx: TagMask, speed: f64, change: f64) -> f64 {
        let penalty = self.mult(K::MovementPenalty, ctx);
        speed * (1. + change.min(0.) * penalty / 100.).max(0.)
    }

    /// Stored uses permit a burst but do not accelerate the next recharge.
    pub(super) fn cooldown(
        self,
        ctx: TagMask,
        base_ms: Option<f64>,
        stored: u16,
        extra_recovery: f64,
    ) -> Cooldown {
        let added = self.base(K::CooldownTime, ctx);
        let seconds = base_ms.unwrap_or_default() / 1000. + added;
        let recovery = self.mult_with_inc(K::CooldownRecovery, ctx, extra_recovery);
        let uses = if stored == 0 && added == 0. {
            0.
        } else if ctx.matches(TagMask::INSTANT, TagMask::NONE) {
            f64::from(stored.max(1))
        } else {
            self.eval(K::CooldownUses, ctx, f64::from(stored.max(1)))
                .max(1.)
        };
        Cooldown {
            uses,
            recovery,
            seconds: (seconds > 0. && recovery > 0.).then(|| seconds / recovery),
        }
    }
}
