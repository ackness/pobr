//! Native socket grants shared by item import and passive changes.
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::pack::GamePack;
use crate::resolve::{UnsupLog, equipment, global_slot, strip_stat_sum};
use crate::{BuildSpec, ConditionKey, LineDecode, UnsupportedEntry};

const SCALE: &str = "local_socketed_items_effect_+%";
const AS_IF: &str = "local_item_benefit_socketable_as_if_";
const BONDED: &str = "ascendancy_shaman_gain_additional_socketable_mods";

/// One set per equipped item. Ordinary rolls and Bonded grants share the same socket scaling.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Augments {
    pub names: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    as_if: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    effects: BTreeMap<String, f64>,
}

impl Augments {
    pub(crate) fn new(names: Vec<String>) -> Self {
        Self {
            names,
            ..Self::default()
        }
    }

    fn grants<'a>(
        &self,
        pack: &'a GamePack,
        class: u16,
        bonded: bool,
    ) -> Option<BTreeMap<&'a str, (f64, f64)>> {
        let mut totals = BTreeMap::new();
        let effect = |stat: &str| self.effects.get(stat).copied().unwrap_or_default();
        for name in &self.names {
            let grants = pack.socket_grants.get(name)?;
            let mut matched = false;
            for g in grants.iter().filter(|g| {
                g.category == "all"
                    || self.as_if.as_ref().map_or_else(
                        || g.classes.contains(&class),
                        |s| s == &g.category || g.category == "armour",
                    )
            }) {
                matched = true;
                let pct = effect(SCALE) + g.effect_stat.as_deref().map_or(0., effect);
                if !pct.is_finite() || pct <= -100. {
                    return None;
                }
                for (id, value, scalable) in if bonded { &g.bonded } else { &g.stats } {
                    let v = f64::from(*value);
                    let id = if bonded {
                        id.as_str()
                    } else {
                        crate::clipboard::canonical_stat(id)
                    };
                    let (raw, scaled) = totals.entry(id).or_insert((0., 0.));
                    *raw += v;
                    *scaled += if *scalable {
                        (v * (100. + pct) / 100.).trunc()
                    } else {
                        v
                    };
                }
            }
            if !matched {
                return None;
            }
        }
        Some(totals)
    }

    // Accept raw OR final values for the whole item. Never scale an unverified subset.
    pub(crate) fn normalize(
        mut self,
        lines: &mut [LineDecode],
        n: usize,
        class: u16,
        pack: &GamePack,
    ) -> Option<Box<Self>> {
        let (runes, mods) = lines.split_at_mut_checked(n)?;
        let mut consumed = Vec::new();
        for (i, line) in mods.iter().enumerate() {
            let LineDecode::Resolved(c) = line else {
                continue;
            };
            let [stat] = c.slots.as_slice() else { continue };
            let id = stat.stat_id.as_str();
            if let Some(target) = id.strip_prefix(AS_IF) {
                if !matches!(
                    target,
                    "helmet" | "gloves" | "body_armour" | "boots" | "shield"
                ) || stat.value != 1.
                    || self.as_if.replace(target.to_owned()).is_some()
                {
                    return None;
                }
            } else if matches!(
                id,
                SCALE | "local_rune_effect_+%" | "local_soul_core_effect_+%"
            ) {
                *self.effects.entry(id.to_owned()).or_default() += stat.value;
            } else {
                continue;
            }
            consumed.push(i);
        }
        if consumed.is_empty() {
            return Some(Box::new(self));
        }
        let mut expected = self.grants(pack, class, false)?;
        let (mut raw, mut scaled) = (true, true);
        let mut updates = Vec::new();
        for line in runes {
            let LineDecode::Resolved(c) = line else {
                return None;
            };
            // A multi-stat description may omit implicit slots. Only scale displayed values.
            if c.slots.len() > 1 && c.template.matches('{').count() != c.slots.len() {
                return None;
            }
            for s in &mut c.slots {
                let (base, result) =
                    expected.remove(crate::clipboard::canonical_stat(&s.stat_id))?;
                if c.template.contains('{') {
                    raw &= (s.value - base).abs() < 1e-7;
                    scaled &= (s.value - result).abs() < 1e-7;
                    updates.push((s, result));
                } else if s.value != base || result != base {
                    return None;
                }
            }
        }
        if !expected.is_empty() || updates.is_empty() || (!raw && !scaled) {
            return None;
        }
        for (s, value) in updates {
            s.value = value;
        }
        for i in consumed {
            if let LineDecode::Resolved(c) = &mut mods[i] {
                c.slots.clear();
            }
        }
        Some(Box::new(self))
    }
}

// Bonded grants follow the current passive allocation, including temporary planner patches.
// Resolve them before gem levels and equipment multipliers.
pub(crate) fn apply(build: &mut BuildSpec, pack: &GamePack, issues: &mut Vec<UnsupportedEntry>) {
    use crate::ScenarioVar::{SocketedIdols, SocketedRunes};
    let unlocked = strip_stat_sum(&mut build.packets, BONDED) > 0.;
    build.resolved_slots += usize::from(unlocked);
    if unlocked {
        build.scenario.conditions.insert(ConditionKey::Bonded);
    }
    let bonded = unlocked || build.scenario.conditions.contains(&ConditionKey::Bonded);
    let (mut runes, mut idols) = (0., 0.);
    for p in &mut build.packets {
        let item = &p.provenance;
        let Some(sockets) = &item.augments else {
            continue;
        };
        if p.instance_id.is_squire() {
            continue;
        }
        let base = pack.base_item(&item.entity_id).filter(|b| {
            build
                .equipped_bases
                .iter()
                .any(|(slot, id)| id == &b.id && equipment::mod_slot(b, *slot) == p.domain.slot())
        });
        let Some(base) = base else {
            issues.log0(&p.instance_id.0, &item.entity_id, "orphan_socket_grants");
            continue;
        };
        for name in &sockets.names {
            let kind = pack
                .socket_grants
                .get(name)
                .and_then(|v| v.first())
                .map(|g| g.kind.as_str());
            match kind {
                Some("Rune") => runes += 1.,
                Some("Idol") => idols += 1.,
                // A code can list a skill gem in a socket. It is not an augment.
                None if !bonded
                    && !pack
                        .base_items
                        .iter()
                        .any(|b| b.name == *name && b.id.contains("/Gems/")) =>
                {
                    issues.log0(&p.instance_id.0, name, "unknown_socket_grants");
                }
                _ => {}
            }
        }
        if bonded {
            match sockets.grants(pack, base.item_class, true) {
                Some(stats) => p
                    .slots
                    .extend(stats.into_iter().map(|(id, (_, v))| global_slot(id, v))),
                None => issues.log0(&p.instance_id.0, BONDED, "unknown_socket_grants"),
            }
        }
    }
    for (var, n) in [(SocketedRunes, runes), (SocketedIdols, idols)] {
        build.scenario.vars.entry(var).or_insert(n);
    }
}
