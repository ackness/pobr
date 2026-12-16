//! Evergreen gem-effects display-order and shared-primary owner precedence policy.

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;

pub(super) const POLICY_SCHEMA: &str = "pobr-ordinary-gem-effects-policy/v2";
pub(super) const OWNER_PRECEDENCE: &str = "base-first-policy-owner-overlay-last/v2";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Policy {
    pub schema: String,
    pub owner_precedence: String,
    pub statement: String,
    #[serde(default)]
    pub display_orders: BTreeMap<String, Vec<usize>>,
    #[serde(default)]
    pub preferred_primary_owners: BTreeMap<String, String>,
}

impl Policy {
    pub fn validate(&self) -> Result<(), String> {
        if self.schema != POLICY_SCHEMA {
            return Err("unsupported gem-effects policy schema".into());
        }
        if self.owner_precedence != OWNER_PRECEDENCE {
            return Err("unsupported gem-effects owner precedence policy".into());
        }
        if self.statement.trim().is_empty() {
            return Err("gem-effects policy needs a statement".into());
        }
        for (gem_id, order) in &self.display_orders {
            if gem_id.trim().is_empty() || order.is_empty() {
                return Err(format!(
                    "gem-effects policy display_orders entry {gem_id:?} must be non-empty"
                ));
            }
            let mut seen = BTreeSet::new();
            for &pos in order {
                if !seen.insert(pos) {
                    return Err(format!(
                        "gem-effects policy display_orders {gem_id:?} has duplicate position {pos}"
                    ));
                }
            }
        }
        for (primary, owner) in &self.preferred_primary_owners {
            if primary.trim().is_empty() || owner.trim().is_empty() {
                return Err(
                    "gem-effects policy preferred_primary_owners requires non-empty primary and owner"
                        .into(),
                );
            }
        }
        Ok(())
    }
}
