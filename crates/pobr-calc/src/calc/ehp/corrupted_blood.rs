//! 1.0 Corrupted Blood on the player for one configured incoming hit.
//! Life loss from consuming the debuff is not damage taken a second time.

use super::super::pool_damage::{PoolCtx, PoolState, TypedDamage, reduce_pools};
use crate::{CalcConfig, ModDb};
use pobr_data::modifier::ModType;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CorruptedBloodHit {
    pub stored_before_hit: f64,
    pub life_lost_to_damage: f64,
    pub extra_life_lost: f64,
    pub stored_after_hit: f64,
}

pub(super) fn configured_hit(
    db: &ModDb,
    cfg: &CalcConfig,
    pools: &PoolState,
    ctx: &PoolCtx,
    hit: &TypedDamage,
) -> Option<CorruptedBloodHit> {
    if !cfg.constants.poe_1_0_enemy_rules {
        return None;
    }
    let amount = |name| db.sum_by_name(ModType::Base, cfg, &[name]).max(0.0);
    let stored = amount("SelfCorruptedBloodStored");
    let applied = amount("IncomingCorruptedBloodApplied");
    if stored == 0.0 && applied == 0.0 {
        return None;
    }
    let cap = if db.flag(cfg, "CorruptedBloodImmune") {
        0.0
    } else {
        ctx.max_life * 0.5
    };
    let stored_before_hit = (stored.min(cap) - amount("SelfCorruptedBloodExcessRecovery")).max(0.0);
    let after = reduce_pools(pools, hit, ctx);
    // Reservation is not Life lost to damage, even if it lowers current Life.
    let life_lost_to_damage = if ctx.damage_instead_reserves_life {
        0.0
    } else {
        (pools.life - after.pools.life).max(0.0)
    };
    let consumed = if applied > 0.0 {
        0.0
    } else {
        stored_before_hit.min(life_lost_to_damage)
    };
    let loss_factor = (1.0
        + db.sum_by_name(ModType::Inc, cfg, &["CorruptedBloodAdditionalLifeLoss"]) / 100.0)
        .max(0.0);
    Some(CorruptedBloodHit {
        stored_before_hit,
        life_lost_to_damage,
        extra_life_lost: (consumed * loss_factor).min(after.pools.life),
        stored_after_hit: (stored_before_hit - consumed + applied).min(cap),
    })
}
