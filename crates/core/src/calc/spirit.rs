//! Settle each socket group at the point where its resource pool becomes known.
use super::{BuildSpec, ModKey, ModView, TagMask};
use crate::resolve::UnsupLog;
use crate::resolve::reservation::{Reservation, ReservationGroup};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpiritStatus {
    WithinBudget,
    OverBudget,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpiritCost {
    pub group_id: String,
    pub skill_id: String,
    /// Fixed points only. All percentage shares draw on the same pool.
    pub spirit: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub percent: Option<f64>,
    pub count: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "reason", rename_all = "snake_case")]
pub enum ReservationProblem {
    MissingGroup,
    AmbiguousGroup,
    TooManyGems,
    UnknownOwner,
    MissingLevel,
    MissingCount,
    MissingMonster,
    UnknownMonster,
    UnknownMonsterCost,
    InvalidConversion,
    InvalidModifier,
    InvalidGem { link_id: String },
    DuplicateLink { link_id: String },
    ConflictingSupport { link_id: String, other_id: String },
    InapplicableSupport { link_id: String },
    InapplicableSkill { link_id: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReservationIssue {
    pub group_id: String,
    pub skill_id: String,
    #[serde(flatten)]
    pub problem: ReservationProblem,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReservationWaiver {
    Item,
    Passive,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ReservationLink {
    Active {
        skill_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        executor: Option<crate::SkillExecutor>,
        added_spirit: f64,
    },
    Support {
        skill_id: String,
        /// The owner itself can use this support, independently of its children.
        owner_eligible: bool,
        /// Claiming effects, including granted actions. Repeated matches pay once.
        claims: Vec<String>,
        added_spirit: f64,
        multiplier: f64,
        life_percent_per_spirit: f64,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReservationResource {
    Spirit,
    Life,
}

/// The player pays the group cost once. Child actions have no separate debit.
/// Fixed amounts are in the selected resource after conversion, except for
/// base_spirit and added_spirit which describe the original gem inputs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReservationBreakdown {
    pub group_id: String,
    pub skill_id: String,
    pub resource: ReservationResource,
    pub level: u16,
    pub quality: u16,
    pub count: u16,
    pub paid_count: f64,
    pub base_spirit: f64,
    pub added_spirit: f64,
    pub base_percent: f64,
    pub support_multiplier: f64,
    pub amount_multiplier: f64,
    pub efficiency_multiplier: f64,
    pub life_percent_per_spirit: f64,
    pub unrounded_per_paid: f64,
    pub unrounded_per_free: f64,
    pub fixed: f64,
    pub unrounded_percent: f64,
    pub percent: f64,
    pub all_weapon_sets: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sets: Option<[bool; 3]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waiver: Option<ReservationWaiver>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub monster: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub monster_name: Option<String>,
    pub links: Vec<ReservationLink>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpiritBudget {
    pub status: SpiritStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weapon_sets: Option<crate::WeaponSetSelection>,
    pub total: Option<f64>,
    pub reserved: Option<f64>,
    pub remaining: Option<f64>,
    pub groups: Vec<SpiritCost>,
    pub unknown_groups: Vec<String>,
    /// Lower bound from resolved groups, including the pooled share when priced.
    #[serde(default)]
    pub known_reserved: f64,
    #[serde(default)]
    pub known_fixed: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minimum_shortfall: Option<f64>,
    #[serde(default)]
    pub known_percent: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub percent_cost: Option<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub issues: Vec<ReservationIssue>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub breakdown: Vec<ReservationBreakdown>,
}

#[derive(Default)]
pub(super) struct Reservations {
    issues: Vec<ReservationIssue>,
    breakdown: Vec<ReservationBreakdown>,
}

impl Reservations {
    fn settle(&mut self, player: ModView<'_>, group: &ReservationGroup) -> Option<(f64, f64, u16)> {
        let result = match &group.reservation {
            Ok(r) => self
                .price(player.global(), group, r)
                .map(|(amount, bp)| (amount, bp, r.count)),
            Err(issue) => Err(issue.clone()),
        };
        match result {
            Ok(cost) => Some(cost),
            Err(problem) => {
                self.issues.push(ReservationIssue {
                    group_id: group.id.clone(),
                    skill_id: group.skill.clone(),
                    problem,
                });
                None
            }
        }
    }

    fn price(
        &mut self,
        player: ModView<'_>,
        group: &ReservationGroup,
        r: &Reservation,
    ) -> Result<(f64, f64), ReservationProblem> {
        let efficiency = player.mult_with_inc(ModKey::ReservationEfficiency, r.tags, r.efficiency);
        let multiplier = player.mult(ModKey::ReservationAmount, r.tags);
        if !super::is_pos_finite(efficiency) || !multiplier.is_finite() || multiplier < 0. {
            return Err(ReservationProblem::InvalidModifier);
        }
        let factor = multiplier / efficiency;
        let (resource, scale, fixed_factor) = if group.life {
            (
                ReservationResource::Life,
                r.life_per_spirit,
                player.snap.max_life * factor / 100.,
            )
        } else {
            (ReservationResource::Spirit, 1., factor)
        };
        let base = r.base * scale * r.multiplier;
        let extra = r.extra * scale * r.multiplier;
        let paid = (base + extra) * fixed_factor;
        let free = extra * fixed_factor;
        // A waived base still pays the flat surcharge. Round per instance.
        let whole = |value: f64| (value - 1e-9).ceil().max(0.);
        let fixed = r.paid * whole(paid) + (f64::from(r.count) - r.paid) * whole(free);
        let raw_bp = r.percent_bp * r.paid * r.multiplier * factor;
        if ![paid, free, fixed, raw_bp].iter().all(|n| n.is_finite()) {
            return Err(ReservationProblem::InvalidModifier);
        }
        let bp = raw_bp.round();
        if let Some(t) = &r.trace {
            self.breakdown.push(ReservationBreakdown {
                group_id: group.id.clone(),
                skill_id: group.skill.clone(),
                resource,
                level: t.level,
                quality: t.quality,
                count: r.count,
                paid_count: r.paid,
                base_spirit: r.base,
                added_spirit: r.extra,
                base_percent: r.percent_bp / 100.,
                support_multiplier: r.multiplier,
                amount_multiplier: multiplier,
                efficiency_multiplier: efficiency,
                life_percent_per_spirit: r.life_per_spirit,
                unrounded_per_paid: paid,
                unrounded_per_free: free,
                fixed,
                unrounded_percent: raw_bp / 100.,
                percent: bp / 100.,
                all_weapon_sets: t.all_sets,
                sets: t.sets,
                waiver: t.waiver,
                monster: t.monster.clone(),
                monster_name: t.monster_name.clone(),
                links: t.links.clone(),
            });
        }
        Ok((fixed, bp))
    }

    pub(super) fn reserved_life(
        &mut self,
        player: ModView<'_>,
        build: &BuildSpec,
        ci: bool,
        resolved: &[ReservationGroup],
        gate: &mut crate::CoverageGate,
    ) -> f64 {
        let reservations = resolved.iter().filter(|g| g.life).filter_map(|group| {
            if let Some((cost, _, _)) = self.settle(player, group) {
                return Some(cost);
            }
            gate.unsupported.log(
                "reservation",
                &group.skill,
                f64::from(group.level),
                "invalid_life_reservation_group",
            );
            None
        });
        if ci {
            // CI overrides the pool. Still validate converted groups, including
            // malformed links, and reject payment that would take the last life.
            let cost: f64 = reservations.sum();
            if cost > 0. {
                gate.unsupported.log(
                    "reservation",
                    "reserved_life",
                    cost,
                    "insufficient_life_to_reserve",
                );
            }
            return 0.;
        }
        player
            .entries(ModKey::LifeReservedPct, TagMask::NONE)
            .filter_map(|e| player.entry_value(e))
            .chain(build.life_reservations.iter().copied())
            .map(|pct| (player.snap.max_life * pct / 100. - 1e-9).ceil().max(0.))
            .chain(reservations)
            .sum()
    }

    pub(super) fn spirit_budget(
        mut self,
        player: ModView<'_>,
        total: Option<f64>,
        weapon_sets: Option<crate::WeaponSetSelection>,
        inputs: &[ReservationGroup],
    ) -> SpiritBudget {
        let mut groups = Vec::new();
        let mut sum = 0.;
        let mut basis_points = 0.;
        for group in inputs.iter().filter(|g| !g.life) {
            let Some((spirit, bp, count)) = self.settle(player, group) else {
                continue;
            };
            if spirit > 0. || bp > 0. {
                sum += spirit;
                basis_points += bp;
                groups.push(SpiritCost {
                    group_id: group.id.clone(),
                    skill_id: group.skill.clone(),
                    spirit,
                    percent: (bp > 0.).then_some(bp / 100.),
                    count,
                });
            }
        }
        groups.sort_by(|a, b| {
            b.spirit
                .total_cmp(&a.spirit)
                .then(a.group_id.cmp(&b.group_id))
        });
        // Round all shares against the same pool exactly once. Unknown
        // groups cannot reduce the cost of the independently priced groups.
        let percent_cost = if basis_points == 0. {
            Some(0.)
        } else {
            total
                .map(|pool| (pool * basis_points / 10_000.).ceil())
                .filter(|n| n.is_finite())
        };
        let known_reserved = sum + percent_cost.unwrap_or_default();
        let reserved =
            (self.issues.is_empty() && percent_cost.is_some() && known_reserved.is_finite())
                .then_some(known_reserved);
        let remaining = total.zip(reserved).map(|(pool, cost)| pool - cost);
        let minimum_shortfall = total.map(|pool| known_reserved - pool).filter(|n| *n > 0.);
        let status = match remaining {
            Some(v) if v < 0. => SpiritStatus::OverBudget,
            Some(_) => SpiritStatus::WithinBudget,
            None => SpiritStatus::Unknown,
        };
        SpiritBudget {
            status,
            weapon_sets,
            total,
            reserved,
            remaining,
            groups,
            unknown_groups: self
                .issues
                .iter()
                .map(|issue| issue.group_id.clone())
                .collect(),
            known_reserved,
            known_fixed: sum,
            minimum_shortfall,
            known_percent: basis_points / 100.,
            percent_cost,
            issues: self.issues,
            breakdown: self.breakdown,
        }
    }
}
