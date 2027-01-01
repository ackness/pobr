//! One reservation per enabled group on the selected weapon set.
use super::{ModKey, ModView, TagMask};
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
    pub spirit: f64,
    pub count: u16,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpiritBudget {
    pub status: SpiritStatus,
    pub total: Option<f64>,
    pub reserved: Option<f64>,
    pub remaining: Option<f64>,
    pub groups: Vec<SpiritCost>,
    pub unknown_groups: Vec<String>,
}

impl ModView<'_> {
    pub(super) fn reservation_factor(self, r: &Reservation) -> Option<f64> {
        let global = self.global();
        let efficiency = global.mult_with_inc(ModKey::ReservationEfficiency, r.tags, r.efficiency);
        let multiplier = global.mult(ModKey::ReservationAmount, r.tags);
        (super::is_pos_finite(efficiency) && multiplier.is_finite() && multiplier >= 0.)
            .then(|| multiplier / efficiency)
    }

    pub(super) fn spirit_budget(
        self,
        total: Option<f64>,
        inputs: &[ReservationGroup],
    ) -> SpiritBudget {
        let mut groups = Vec::new();
        let mut unknown_groups = Vec::new();
        let mut sum = 0.;
        for group in inputs {
            let Some((r, factor)) = group
                .reservation
                .as_ref()
                .and_then(|r| Some((r, self.reservation_factor(r)?)))
            else {
                unknown_groups.push(group.id.clone());
                continue;
            };
            if r.tags.matches(TagMask::LIFE, TagMask::NONE) {
                continue;
            }
            let spirit = r.whole_units(factor);
            if !spirit.is_finite() {
                unknown_groups.push(group.id.clone());
            } else if spirit > 0. {
                sum += spirit;
                groups.push(SpiritCost {
                    group_id: group.id.clone(),
                    skill_id: group.skill.clone(),
                    spirit,
                    count: r.count,
                });
            }
        }
        groups.sort_by(|a, b| {
            b.spirit
                .total_cmp(&a.spirit)
                .then(a.group_id.cmp(&b.group_id))
        });
        let reserved = (unknown_groups.is_empty() && sum.is_finite()).then_some(sum);
        let remaining = total.zip(reserved).map(|(pool, cost)| pool - cost);
        let status = match remaining {
            Some(v) if v < 0. => SpiritStatus::OverBudget,
            Some(_) => SpiritStatus::WithinBudget,
            None => SpiritStatus::Unknown,
        };
        SpiritBudget {
            status,
            total,
            reserved,
            remaining,
            groups,
            unknown_groups,
        }
    }
}
