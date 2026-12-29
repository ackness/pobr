//! A Shade belongs to its creating skill. Its life and resistances are independent
//! of both the player's defences and modifiers to Minions.
use crate::calc::ModView;
use crate::resolve::has_ci;
use crate::{GamePack, ModKey as K, SkillStatSetRecord, TagMask as T, TargetSel};

#[derive(Debug, Clone, Copy)]
pub(crate) struct Shade {
    life: f64,
    pub limited: bool,
}

impl Shade {
    pub const LIFE: &str = "skill_shade_base_maximum_life";

    pub fn new(types: &[String], life: f64) -> Option<Self> {
        (life > 0. && life.is_finite() && has_ci(types, "CreatesShades")).then(|| Self {
            life,
            limited: has_ci(types, "Limit"),
        })
    }

    pub fn source(set: &SkillStatSetRecord, pack: &GamePack) -> bool {
        has_ci(&set.skill_types, "CreatesShades")
            && pack
                .skill_level_slice(&set.effect_id, 0)
                .first()
                .and_then(|level| level.stat(Self::LIFE))
                .is_some_and(|v| v > 0.)
    }

    pub fn max_life(self, player: ModView<'_>) -> f64 {
        player
            .for_target(TargetSel::Shade)
            .eval(K::Life, T::NONE, self.life)
            .max(0.)
    }

    pub fn report(self, player: ModView<'_>, ctx: T, mut put: impl FnMut(&str, f64)) {
        let shade = player.for_target(TargetSel::Shade);
        let duration =
            player.mult_with_inc(K::SkillDuration, ctx, shade.inc(K::SkillDuration, T::NONE));
        let limit = 3. + shade.base(K::ExtraLimit, T::NONE);
        put(
            "shade_limit",
            if self.limited {
                player.skill_limit(ctx, limit)
            } else {
                limit.max(0.)
            },
        );
        put("shade_max_life", self.max_life(player));
        put("shade_duration_seconds", 6. * duration);
        let res = shade.base(K::Resist, T::ELEM);
        if res != 0. {
            put("shade_elemental_resist_bonus_pct", res);
        }
    }
}
