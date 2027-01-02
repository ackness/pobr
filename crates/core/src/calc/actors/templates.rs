//! Route player buff templates from charms and Tactician auras.
use std::collections::{BTreeMap, BTreeSet};

use super::{
    ActorRouter, BuildSpec, ConditionKey, EffectOp, ModKey, ModTag, ResolvedBuild, SlotKind,
    StatSnapshot, TargetSel, ValueExpr,
};
use crate::calc::{flasks, mod_store::ModEntry, trunc_scaled};
use crate::resolve::UnsupLog;
use crate::{BindingRegistry, GamePack, StatRef};

impl ActorRouter {
    fn inject_template_stat(
        &mut self,
        registry: &BindingRegistry,
        conditions: &mut BTreeSet<ConditionKey>,
        source: &str,
        stat: &str,
        raw: f64,
        charm: bool,
    ) -> bool {
        let mut reject = |reason| self.gate.unsupported.log(source, stat, raw, reason);
        let Some(ops) = registry.single_ops(stat) else {
            reject("unmapped_stat_id");
            return false;
        };
        let mut injected = false;
        for mut op in ops.iter().cloned() {
            let (expr, tags, scalable) = match &mut op {
                EffectOp::NoCombatEffect => continue,
                EffectOp::Mod {
                    target: TargetSel::Player,
                    key,
                    mode,
                    req,
                    expr,
                    tags,
                    ..
                } if key.is_executed_on(TargetSel::Player, *mode, *req) => (
                    expr,
                    tags,
                    !matches!(key, ModKey::Flag(_) | ModKey::SelfImmunity),
                ),
                EffectOp::ConvertOrGain {
                    target: TargetSel::Player,
                    expr,
                    tags,
                    window_ms: None,
                    ..
                } => (expr, tags, true),
                _ => {
                    reject("unexecuted_mod_key");
                    continue;
                }
            };
            let roll = match expr {
                ValueExpr::Slot(0) => raw,
                ValueExpr::Const(v) => *v,
                _ => {
                    reject("unexecuted_mod_key");
                    continue;
                }
            };
            for tag in tags.iter() {
                if let ModTag::Cond(c, _) = *tag {
                    conditions.insert(c);
                }
            }
            if charm {
                tags.push(ModTag::Cond(ConditionKey::CharmActive, false));
                if scalable && matches!(expr, ValueExpr::Slot(0)) {
                    tags.push(ModTag::BuffGrant(StatRef::CharmEffect));
                }
            }
            if let EffectOp::Mod {
                key,
                mode,
                unit,
                req,
                exc,
                tags,
                ..
            } = op
            {
                self.mods.add(
                    TargetSel::Player,
                    key,
                    ModEntry {
                        skill_only: false,
                        mode,
                        val: unit.normalize(roll),
                        req,
                        exc,
                        tags,
                    },
                );
            } else {
                self.mods
                    .add_conversion(TargetSel::Player, &op, roll, false);
            }
            injected = true;
        }
        injected
    }

    pub(super) fn inject_tactician_aura(
        &mut self,
        aura_eff: f64,
        pack: Option<&GamePack>,
        registry: &BindingRegistry,
        conditions: &mut BTreeSet<ConditionKey>,
    ) {
        let Some(id) = self.tactician_buff.take() else {
            return;
        };
        let Some(template) = pack.and_then(|p| p.buff_templates.get(&id)) else {
            return;
        };
        let source = format!("tactician_aura:{id}");
        let mult = (1.0 + aura_eff / 100.0).max(0.0);
        for (stat, raw) in &template.stats {
            let scaled = trunc_scaled(f64::from(*raw) * mult);
            self.inject_template_stat(registry, conditions, &source, stat, scaled, false);
        }
    }

    pub(super) fn inject_charm_buffs(
        &mut self,
        build: &BuildSpec,
        pack: Option<&GamePack>,
        registry: &BindingRegistry,
        flasks: &[flasks::Equipped<'_>],
        init_snap: &StatSnapshot,
        resolved: &mut ResolvedBuild,
    ) -> bool {
        let Some(pack) = pack else {
            return false;
        };
        let cap = resolved.charm_slots.clamp(0., 6.).floor() as usize;
        if cap == 0 {
            return false;
        }
        // Preserve packet slot positions for rejected/ambiguous charms so they still occupy their
        // real belt slots fail-closed instead of losing sort order to higher slots.
        let mut fallback_slots = BTreeMap::<&str, (Vec<u8>, Option<u8>)>::new();
        for p in &build.packets {
            if p.domain.slot() == SlotKind::Charm
                && let Some(c) = p.provenance.charm
                && (1..=6).contains(&c.slot)
            {
                let (slots, min_slot) = fallback_slots
                    .entry(p.provenance.entity_id.as_str())
                    .or_default();
                if !slots.contains(&c.slot) {
                    slots.push(c.slot);
                }
                *min_slot = Some(min_slot.map_or(c.slot, |prev| prev.min(c.slot)));
            }
        }
        for (slots, _) in fallback_slots.values_mut() {
            slots.sort_unstable();
            slots.reverse();
        }
        let mut equipped: Vec<_> = build
            .equipped_bases
            .iter()
            .enumerate()
            .filter_map(|(index, (slot, id))| {
                if *slot != SlotKind::Charm {
                    return None;
                }
                let base = pack
                    .base_item(id)
                    .filter(|b| crate::resolve::base_fits_slot(SlotKind::Charm, b))?;
                let validated = flasks
                    .iter()
                    .find(|f| f.slot == SlotKind::Charm && f.index == index);
                let slot_order = match validated {
                    Some(f) => f.charm.map(|c| c.slot),
                    None => fallback_slots
                        .get_mut(id.as_str())
                        .and_then(|(slots, first)| slots.pop().or(*first)),
                };
                Some((slot_order, index, validated.map(|f| (base, f))))
            })
            .collect();
        equipped
            .sort_unstable_by_key(|&(slot_order, index, _)| (slot_order.unwrap_or(u8::MAX), index));

        let mut seen_bases = BTreeSet::new();
        let mut any_combat = false;
        for (_, index, maybe_entry) in equipped.into_iter().take(cap) {
            let Some((base, flask)) = maybe_entry else {
                continue;
            };
            if !flask.is_usable_charm(self.mods.view(TargetSel::Player, init_snap)) {
                continue;
            }
            if !seen_bases.insert(base.id.as_str()) {
                continue;
            }
            let source = format!("base:{index}:{}", base.id);
            for (stat_id, raw_val) in &base.flask_buff_stats {
                any_combat |= self.inject_template_stat(
                    registry,
                    &mut resolved.buff_conds,
                    &source,
                    stat_id,
                    f64::from(*raw_val),
                    true,
                );
            }
        }
        any_combat
    }
}
