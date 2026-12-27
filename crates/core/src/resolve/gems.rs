//! Gem levels and quality use the socketed gem's tags, independently of support compatibility.
use std::collections::BTreeMap;

use super::{ResolveCtx, UnsupLog, eval_actor_rpn, has_ci};
use crate::calc::{PKT_MINION, PKT_PLAYER};
use crate::{
    BindingRegistry, BuildSpec, EffectOp, GamePack, SkillLevelRecord, SkillStatSetRecord as Skill,
    SourcePacket, UnsupportedEntry,
};

/// A support can apply to the gem that owns the sockets, its granted hit, or both.
pub(super) fn route_grant(
    pack: &GamePack,
    b: &mut BuildSpec,
    links: &[&Skill],
    issues: &mut Vec<UnsupportedEntry>,
) -> Vec<bool> {
    let granted = has_ci(&b.active_skill_types, "SkillGrantedBySupport");
    if !granted && b.skill_parent.is_none() {
        return Vec::new();
    }
    let grant = || {
        let host = b.skill_parent.as_ref()?;
        let (id, level) = b.skill_level.as_ref()?;
        let owner = pack.primary_skill_set(host)?;
        if !granted || owner.is_support {
            return None;
        }
        pack.find_skill_level(host, 0, *level)?;
        let (applies, _) = eval_actor_rpn(&owner.skill_types, links, false);
        let i = links
            .iter()
            .enumerate()
            .position(|(i, s)| applies[i] && s.additional_granted_effects.contains(id))?;
        Some((host, links[i], applies))
    };
    let Some((host, source, applies)) = grant() else {
        issues.log0(
            "skill_parent",
            b.skill_parent.take().unwrap_or_default(),
            "invalid_skill_grant",
        );
        return Vec::new();
    };
    b.fixed_trigger_rate = source.curse_ground().and_then(|g| g.spawn_rate());
    if !b.active_buffs.iter().any(|(bf, _)| bf == host) {
        return Vec::new();
    }
    b.active_buff_supports.retain(|(bf, _)| bf != host);
    for (&s, &include) in links.iter().zip(&applies) {
        if include {
            b.active_buff_supports
                .push((host.clone(), s.effect_id.clone()));
        }
    }
    applies
}

#[derive(Default, Clone, Copy)]
pub(super) struct Bonus {
    pub level: i32,
    quality: i32,
}

impl Bonus {
    pub fn merge(&mut self, other: Self) {
        self.level = self.level.saturating_add(other.level);
        self.quality = self.quality.saturating_add(other.quality);
    }

    pub fn quality(self, base: u16) -> u16 {
        i32::from(base)
            .saturating_add(self.quality)
            .clamp(0, u16::MAX.into()) as u16
    }

    pub fn socket_level(self, pack: &GamePack, build: &BuildSpec) -> Option<u16> {
        let (id, level) = build.skill_level.as_ref()?;
        let owner = build.skill_parent.as_ref().unwrap_or(id);
        Some(self.record(pack, owner, 0, *level)?.level)
    }

    pub fn record<'a>(
        self,
        pack: &'a GamePack,
        id: &str,
        index: u8,
        level: u16,
    ) -> Option<&'a SkillLevelRecord> {
        let base = pack.find_skill_level(id, index, level)?;
        if self.level == 0 {
            return Some(base);
        }
        let target = i32::from(level).checked_add(self.level)?;
        if target <= 0 {
            return None;
        }
        let rows = pack.skill_level_slice(id, index);
        let clamped = target.clamp(rows.first()?.level.into(), rows.last()?.level.into());
        pack.find_skill_level(id, index, clamped as u16)
    }

    pub fn add(&mut self, kind: &str, amount: i32, skill: &Skill, corrupted: bool) {
        if kind == "quality" {
            self.quality = self.quality.saturating_add(amount);
        } else if matches(kind, skill, corrupted) {
            self.level = self.level.saturating_add(amount);
        }
    }
}

fn matches(kind: &str, skill: &Skill, corrupted: bool) -> bool {
    let has = |tag: &str| {
        if skill.gem_tags.is_empty() || matches!(tag, "bow" | "crossbow") {
            has_ci(&skill.skill_types, tag)
        } else {
            has_ci(&skill.gem_tags, tag)
        }
    };
    match kind {
        "all" | "active" => true,
        "corrupted" => corrupted,
        "elemental" => ["fire", "cold", "lightning"].into_iter().any(has),
        _ if let Some(element) = kind.strip_suffix("_spell") => has("spell") && has(element),
        _ => has(kind),
    }
}

// These are native gem tags. Skill type expressions and item-local sockets are separate.
pub(crate) fn register(reg: &mut BindingRegistry) -> Result<(), String> {
    let mut add = |id, kind: &str| reg.register_single(id, vec![EffectOp::GemBonus(kind.into())]);
    for id in [
        "all_skill_gem_quality_+",
        "supported_active_skill_gem_quality_%",
    ] {
        add(id.into(), "quality")?;
    }
    const TAGS: &str = "all attack aura bow corrupted crossbow curse dexterity elemental \
        grenade hazard herald intelligence link mark melee minion nova plant projectile \
        slam spell storm strength strike sword totem trap vaal warcry wind";
    for kind in TAGS.split_whitespace().chain(crate::DamageType::NAMES) {
        add(format!("{kind}_skill_gem_level_+"), kind)?;
    }
    for element in crate::DamageType::NAMES {
        let kind = format!("{element}_spell");
        add(format!("{kind}_skill_gem_level_+"), &kind)?;
    }
    for kind in ["active", "aura", "curse", "elemental", "minion", "strike"]
        .into_iter()
        .chain(crate::DamageType::NAMES)
    {
        add(format!("supported_{kind}_skill_gem_level_+"), kind)?;
    }
    Ok(())
}

impl BindingRegistry {
    pub(super) fn gem_selector(&self, stat: &str) -> Option<&str> {
        if stat.contains("_skill_gem_")
            && let [EffectOp::GemBonus(kind)] = self.single_ops(stat)?
        {
            Some(kind)
        } else {
            None
        }
    }
}

#[derive(Default)]
pub(super) struct Bonuses<'a> {
    pub active: Bonus,
    pub minion: i32,
    other: BTreeMap<&'a str, (&'a Skill, Bonus)>,
}

impl Bonuses<'_> {
    pub fn for_group(&self, id: &str) -> Bonus {
        self.other.get(id).map(|p| p.1).unwrap_or_default()
    }
}

impl<'a> ResolveCtx<'a> {
    pub(super) fn gem_bonuses(&mut self) -> Bonuses<'a> {
        let (b, pack) = (&mut *self.out, self.pack);
        let active = b
            .skill_parent
            .as_ref()
            .or_else(|| b.skill_level.as_ref().map(|g| &g.0))
            .and_then(|id| pack.primary_skill_set(id))
            .filter(|s| !s.is_support);
        let minion = b.active_minion.is_some() && b.minion.is_none();
        let summoner = active.filter(|s| matches("minion", s, false));
        let other = b
            .active_buffs
            .iter()
            .map(|g| &g.0)
            .chain(b.life_reserved_groups.iter().map(|g| &g.0))
            .filter_map(|id| pack.primary_skill_set(id))
            .map(|set| (set.effect_id.as_str(), (set, Bonus::default())))
            .collect();
        let mut bonuses = Bonuses {
            other,
            ..Default::default()
        };
        if active.is_none() && !minion && bonuses.other.is_empty() {
            return bonuses;
        }
        let mut apply = |packet: &mut SourcePacket, link: bool| {
            let id = &packet.instance_id.0;
            let target = b.packet_targets.get(id).copied().unwrap_or_default();
            let empty = packet.slots.is_empty();
            packet.slots.retain(|slot| {
                let Some(kind) = self.registry.gem_selector(&slot.stat_id) else {
                    return true;
                };
                let global = !link && target == 0 && !slot.stat_id.starts_with("supported_");
                if !global && active.is_none() && !minion {
                    return true;
                }
                if kind == "quality" && active.is_none() && bonuses.other.is_empty() {
                    return true;
                }
                let v = slot.value;
                if !v.is_finite() || v.fract() != 0. || v.abs() > 100. {
                    self.unsup
                        .log(id, &slot.stat_id, v, "invalid_skill_level_bonus");
                    return false;
                }
                let delta = v as i32;
                let player = target == 0 || target & PKT_PLAYER != 0;
                if let Some(set) = active
                    && player
                {
                    bonuses.active.add(kind, delta, set, b.skill_corrupted);
                }
                if minion
                    && (target == 0 || target & PKT_MINION != 0 || player && summoner.is_some())
                {
                    let matched = match summoner {
                        Some(s) => matches(kind, s, b.skill_corrupted),
                        None => {
                            matches!(kind, "all" | "minion")
                                || has_ci(&b.active_minion_skill_types, kind)
                        }
                    };
                    if matched {
                        bonuses.minion = bonuses.minion.saturating_add(delta);
                    }
                }
                if global {
                    for (id, (set, bonus)) in &mut bonuses.other {
                        let corrupted = if active.is_some_and(|s| s.effect_id == *id) {
                            b.skill_corrupted
                        } else {
                            b.corrupted_buffs.contains(*id)
                        };
                        bonus.add(kind, delta, set, corrupted);
                    }
                }
                b.resolved_slots += 1;
                false
            });
            empty || !packet.slots.is_empty()
        };
        b.packets.retain_mut(|p| apply(p, false));
        b.supports.retain_mut(|s| apply(&mut s.packet, true));
        bonuses
    }
}
