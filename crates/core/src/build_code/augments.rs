//! Reconcile tagged PoB socket lines against the equipped item's native grants.
use std::collections::BTreeMap;

use super::{GamePack, ItemHeaderInfo, LineDecode};

const SCALE: &str = "local_socketed_items_effect_+%";
const AS_IF: &str = "local_item_benefit_socketable_as_if_";

// Accept raw OR final values for the whole item. Never scale an unverified subset.
pub(super) fn normalize(
    lines: &mut [LineDecode],
    rune_count: usize,
    header: &ItemHeaderInfo,
    bonded: bool,
    pack: &GamePack,
) {
    let Some((runes, mods)) = lines.split_at_mut_checked(rune_count) else {
        return;
    };
    let Some(class) = header.socket_class else {
        return;
    };
    let mut effects = BTreeMap::<&str, f64>::new();
    let mut as_if = None;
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
            ) || stat.value != 1.0
                || as_if.replace(target).is_some()
            {
                return;
            }
        } else if matches!(
            id,
            SCALE | "local_rune_effect_+%" | "local_soul_core_effect_+%"
        ) {
            *effects.entry(id).or_default() += stat.value;
        } else {
            continue;
        }
        consumed.push(i);
    }
    if consumed.is_empty() {
        return;
    }

    let mut expected = BTreeMap::<&str, (f64, f64)>::new();
    for name in &header.runes {
        let Some(grants) = pack.socket_grants.get(name) else {
            return;
        };
        let applies = |g: &&crate::pack::SocketGrant| {
            g.category == "all"
                || as_if.map_or_else(
                    || g.classes.contains(&class),
                    |s| s == g.category || g.category == "armour",
                )
        };
        let mut matched = false;
        for g in grants.iter().filter(applies) {
            matched = true;
            let pct = effects.get(SCALE).copied().unwrap_or_default()
                + g.effect_stat
                    .as_ref()
                    .and_then(|id| effects.get(id.as_str()))
                    .copied()
                    .unwrap_or_default();
            if !pct.is_finite() || pct <= -100.0 {
                return;
            }
            for (id, value, scalable) in g.stats.iter().chain(g.bonded.iter().filter(|_| bonded)) {
                let v = f64::from(*value);
                let (raw, scaled) = expected.entry(id).or_default();
                *raw += v;
                *scaled += if *scalable {
                    (v * (100. + pct) / 100.).trunc()
                } else {
                    v
                };
            }
        }
        if !matched {
            return;
        }
    }
    let (mut raw, mut scaled) = (true, true);
    let mut updates = Vec::new();
    for line in runes {
        let LineDecode::Resolved(c) = line else {
            return;
        };
        // A multi-stat description may omit implicit slots. Only scale displayed values.
        if c.slots.len() > 1 && c.template.matches('{').count() != c.slots.len() {
            return;
        }
        for s in &mut c.slots {
            let Some((base, result)) = expected.remove(s.stat_id.as_str()) else {
                return;
            };
            if c.template.contains('{') {
                raw &= (s.value - base).abs() < 1e-7;
                scaled &= (s.value - result).abs() < 1e-7;
                updates.push((s, result));
            } else if s.value != base || result != base {
                return;
            }
        }
    }
    if !expected.is_empty() || updates.is_empty() || (!raw && !scaled) {
        return;
    }
    for (s, value) in updates {
        s.value = value;
    }
    for i in consumed {
        if let LineDecode::Resolved(c) = &mut mods[i] {
            c.slots.clear();
        }
    }
}
