//! Gem levels and quality use the socketed gem's tags, independently of support compatibility.
use std::collections::{BTreeMap, BTreeSet, VecDeque};

use super::{ResolveCtx, UnsupLog, eval_actor_rpn, has_ci, minion_rpn_types};
use crate::calc::{PKT_MINION, PKT_PLAYER};
use crate::{
    BindingRegistry, BuildSpec, EffectOp, GamePack, SkillLevelRecord, SkillStatSetRecord as Skill,
    SourcePacket, UnsupportedEntry,
};

pub(crate) const SPECIFIC_SKILL: &str = "unique_jewel_specific_skill_level_+_skill";
const SPECIFIC_LEVEL: &str = "unique_jewel_specific_skill_level_+_level";

fn named_skill<'a>(pack: &'a GamePack, packet: &SourcePacket) -> Option<&'a str> {
    let key = packet.unique_value(SPECIFIC_SKILL)?;
    packet.unique_value(SPECIFIC_LEVEL)?;
    if key != f64::from(key as u16) {
        return None;
    }
    let id = pack.specific_gems.get(&(key as u16))?;
    pack.gem_effects.get(id).map(String::as_str)
}

pub(super) fn parts<'a>(pack: &'a GamePack, owner: &'a Skill) -> impl Iterator<Item = &'a Skill> {
    (1..=u8::MAX).map_while(|i| pack.skill_set(&owner.effect_id, i))
}

/// A consumption flag on the parent describes eligibility. Only an explicitly
/// infused part spends it. A generic "Infused" role needs one declared element.
pub(super) fn infusion_part(
    pack: &GamePack,
    owner: &Skill,
    selected: &Skill,
    slots: &mut Vec<crate::StatSlot>,
) -> Option<crate::TagMask> {
    use crate::{DamageType as D, TagMask as T};
    let element =
        |id: &str| D::from_name(id.strip_circumfix("active_skill_consumes_a_", "_infusion")?);
    let declared: Vec<_> = owner
        .implicit_stats
        .iter()
        .filter_map(|s| element(s))
        .collect();
    if !has_ci(&owner.skill_types, "ConsumesInfusion") && declared.is_empty() {
        return None;
    }
    let prefix = owner.set_id.trim_suffix("Player");
    let mut use_tag = None;
    for part in parts(pack, owner) {
        let dt = if part.set_id == "EmberFusilladeBeamPlayer"
            && declared == [D::Lightning]
            && has_ci(
                &part.implicit_stats,
                "is_source_of_chaining_lightning_damage",
            ) {
            D::Lightning
        } else {
            let Some(role) = part.set_id.trim_suffix("Player").strip_prefix(prefix) else {
                continue;
            };
            let Some(name) = role
                .strip_suffix("Infusion")
                .or_else(|| role.split_once("Infused").map(|p| p.0))
            else {
                continue;
            };
            let Some(dt) = crate::rules_damage::ELEMENTS.into_iter().find(|&dt| {
                if name.is_empty() {
                    declared == [dt]
                } else {
                    name.eq_ignore_ascii_case(D::NAMES[dt.idx()])
                        && (declared.is_empty() || declared.contains(&dt))
                }
            }) else {
                continue;
            };
            dt
        };
        slots.retain(|s| s.value != 1. || element(&s.stat_id) != Some(dt));
        use_tag.get_or_insert(T::NONE);
        if part.set_index == selected.set_index {
            use_tag = Some(T::element_req(dt));
        }
    }
    use_tag
}

/// Only routed melee steps receive the normal or final strike tags.
pub(super) fn combo_part(
    pack: &GamePack,
    b: &mut BuildSpec,
    selected: &Skill,
    slots: &mut Vec<crate::StatSlot>,
) {
    use crate::TagMask as T;
    let id = &selected.effect_id;
    if !has_ci(&b.active_skill_types, "PerformsFinalStrike") {
        return;
    }
    let Some(base) = pack.primary_skill_set(id) else {
        return;
    };
    let route =
        |s: &str| s.starts_with("statset_index_for_") && s.ends_with("_animation_combo_index");
    let mut linked = selected.is_primary;
    for (_, n) in base.constant_stats.iter().filter(|(k, _)| route(k)) {
        let i = *n as u8;
        if i == 0 || f64::from(i) != *n || pack.skill_set(id, i).is_none() {
            return;
        }
        linked |= i == selected.set_index;
    }
    if !linked {
        return;
    }
    b.skill_tags |= if has_ci(&selected.implicit_stats, "is_final_strike") {
        T::FINAL_STRIKE
    } else {
        T::NORMAL_STRIKE
    };
    let before = slots.len();
    slots.retain(|s| !route(&s.stat_id) && s.stat_id != "is_final_strike");
    b.resolved_slots += before - slots.len();
}

/// A socketed skill contributes its own effects. Child-only queries start
/// after the owner has claimed its links and must never revisit it.
enum GrantRoot<'a> {
    Owner(&'a Skill),
    Children {
        owner: Option<&'a Skill>,
        claimed: Vec<bool>,
    },
}

/// Editors retain matching links even on conflict. Only applied links may
/// contribute to reservation costs, damage, or subsequent grants.
pub(crate) struct SupportClaim<'a> {
    pub effect: &'a Skill,
    pub types: &'a [String],
    pub index: usize,
    pub applied: bool,
}

fn walk_grants<'a>(
    pack: &'a GamePack,
    supports: &[&'a Skill],
    root: GrantRoot<'a>,
    skip: Option<&'a str>,
    delivery: Delivery<'_>,
    mut on_eval: impl FnMut(SupportClaim<'_>),
) -> (Vec<bool>, Vec<bool>) {
    let n = supports.len();
    if n == 0 {
        return (Vec::new(), Vec::new());
    }
    let mut seen: BTreeSet<_> = skip.into_iter().collect();
    let mut queue = VecDeque::new();
    let (parent, mut expanded) = match root {
        GrantRoot::Owner(owner) => {
            if seen.insert(owner.effect_id.as_str()) {
                queue.push_back(owner);
            }
            (None, vec![false; n])
        }
        GrantRoot::Children { owner, claimed } => {
            if let Some(owner) = owner {
                seen.insert(owner.effect_id.as_str());
            }
            (owner, claimed)
        }
    };
    let mut enqueue = |source: &Skill, queue: &mut VecDeque<&'a Skill>| {
        for id in &source.additional_granted_effects {
            if let Some(child) = pack.primary_skill_set(id).filter(|s| !s.is_support)
                && seen.insert(child.effect_id.as_str())
            {
                queue.push_back(child);
            }
        }
    };
    if let Some(parent) = parent {
        enqueue(parent, &mut queue);
    }
    for (&link, &active) in supports.iter().zip(&expanded) {
        if active {
            enqueue(link, &mut queue);
        }
    }

    let mut claimed = vec![false; n];
    let mut conflict = vec![false; n];
    while let Some(actor) = queue.pop_front() {
        enqueue(actor, &mut queue);
        let (applied, rejected) = actor_links(actor, supports, delivery, &mut on_eval);
        for i in 0..n {
            claimed[i] |= applied[i];
            conflict[i] |= rejected[i];
            if applied[i] && !expanded[i] {
                expanded[i] = true;
                enqueue(supports[i], &mut queue);
            }
        }
    }
    for (conflict, &applied) in conflict.iter_mut().zip(&claimed) {
        *conflict &= !applied;
    }
    (claimed, conflict)
}

pub(crate) fn actor_links(
    actor: &Skill,
    supports: &[&Skill],
    delivery: Delivery<'_>,
    mut visit: impl FnMut(SupportClaim<'_>),
) -> (Vec<bool>, Vec<bool>) {
    let types = delivery.types(actor);
    let (mut matched, mut conflict) = if types.is_empty() {
        (vec![false; supports.len()], vec![false; supports.len()])
    } else {
        eval_actor_rpn(&types, supports, false)
    };
    let minion = minion_rpn_types(&types, &actor.minion_skill_types);
    let (mm, mc) = eval_actor_rpn(&minion, supports, true);
    for i in 0..supports.len() {
        let player_match = matched[i] || conflict[i];
        let minion_match = mm[i] || mc[i];
        // A conflict on either half invalidates a claim on this effect.
        conflict[i] |= mc[i];
        matched[i] = (player_match || minion_match) && !conflict[i];
        for (candidate, types) in [
            (player_match, types.as_ref()),
            (minion_match, minion.as_slice()),
        ] {
            if candidate {
                visit(SupportClaim {
                    effect: actor,
                    types,
                    index: i,
                    applied: matched[i],
                });
            }
        }
    }
    (matched, conflict)
}

pub(crate) fn expand_grant_closure_with<'a>(
    pack: &'a GamePack,
    owner: &'a Skill,
    supports: &[&'a Skill],
    delivery: Delivery<'_>,
    on_eval: impl FnMut(SupportClaim<'_>),
) -> (Vec<bool>, Vec<bool>) {
    walk_grants(
        pack,
        supports,
        GrantRoot::Owner(owner),
        None,
        delivery,
        on_eval,
    )
}

/// Fixed-point support eligibility closure for `owner` against `supports`.
pub(crate) fn expand_grant_closure<'a>(
    pack: &'a GamePack,
    owner: &'a Skill,
    supports: &[&'a Skill],
    delivery: Delivery<'_>,
) -> (Vec<bool>, Vec<bool>) {
    expand_grant_closure_with(pack, owner, supports, delivery, |_| {})
}

/// Index of the owning active gem in `active_ids` for support-granted effect `grant_id`,
/// using full fixed-point support closure across `skill_types`, `minion_skill_types`, and conflicts.
pub(crate) fn resolve_grant_host_index(
    pack: &GamePack,
    active_ids: &[&str],
    supports: &[&Skill],
    grant_id: &str,
) -> Option<usize> {
    if active_ids.is_empty() {
        return None;
    }
    let has_grant = |s: &Skill| s.additional_granted_effects.iter().any(|g| g == grant_id);
    if !supports.iter().any(|s| has_grant(s)) {
        return None;
    }
    if active_ids.len() == 1 {
        return Some(0);
    }
    active_ids
        .iter()
        .position(|skill_id| {
            pack.primary_skill_set(skill_id)
                .filter(|s| !s.is_support)
                .is_some_and(|owner| {
                    let delivery = Delivery::for_child(pack, active_ids.first().copied(), owner);
                    let (claimed, _) = expand_grant_closure(pack, owner, supports, delivery);
                    supports
                        .iter()
                        .enumerate()
                        .any(|(i, s)| claimed[i] && has_grant(s))
                })
        })
        .or(Some(0))
}

/// Authoritative multi-active grant host resolution shared by importers and Web/session specs.
pub(crate) fn resolve_grant_host<'a>(
    pack: &GamePack,
    actives: &'a [(String, u8, bool)],
    supports: &[&Skill],
    grant_id: &str,
) -> Option<&'a (String, u8, bool)> {
    let ids: Vec<&str> = actives.iter().map(|(id, _, _)| id.as_str()).collect();
    resolve_grant_host_index(pack, &ids, supports, grant_id).map(|i| &actives[i])
}

/// The editor can see the host tags, but not the hidden granted support.
/// Replace a provisional cast-time trigger with the ordered group when its
/// grant lacks Triggered. The selected link is still validated at resolution.
pub(crate) fn normalize_socket_host(build: &mut BuildSpec, pack: &GamePack) {
    if let Some(group) = &build.trigger_group
        && build.linked_group_actives.first() == Some(&group.owner.0)
        && build
            .selected_skill_id()
            .is_some_and(|id| build.linked_group_actives.iter().skip(1).any(|s| s == id))
        && let Some(owner) = pack.primary_skill_set(&group.owner.0)
        && has_ci(&owner.skill_types, "TriggersOtherSkill")
        && let Some(rule) = meta_support(pack, owner)
        && !has_ci(&rule.added_skill_types, "Triggered")
    {
        build.trigger_group = None;
    }
    // A support grant can be claimed by a different active gem than the first.
    let active_gems = std::mem::take(&mut build.linked_group_active_gems);
    if build.skill_parent.is_none() || active_gems.len() <= 1 {
        return;
    }
    let Some((grant_id, _)) = build.skill_level.as_ref() else {
        return;
    };
    let grant_id = grant_id.clone();
    let mut seen_sups = BTreeSet::new();
    let support_sets: Vec<&Skill> = build
        .linked_supports
        .iter()
        .map(String::as_str)
        .chain(build.linked_group_supports.iter().map(|(s, _)| s.as_str()))
        .filter(|sid| seen_sups.insert(*sid))
        .filter_map(|sid| pack.primary_skill_set(sid).filter(|s| s.is_support))
        .collect();
    let Some((host_id, level, corrupted)) =
        resolve_grant_host(pack, &active_gems, &support_sets, &grant_id)
    else {
        return;
    };
    build.skill_parent = Some(host_id.clone());
    if let Some((_, actor_level, _)) = &mut build.active_minion
        && pack
            .primary_skill_set(&grant_id)
            .is_some_and(|s| has_ci(&s.skill_types, "CreatesMinion"))
    {
        *actor_level = u16::from(*level);
    }
    build.skill_level = Some((grant_id, u16::from(*level)));
    build.skill_corrupted = *corrupted;
    let first_active = build
        .linked_group_actives
        .iter()
        .map(String::as_str)
        .chain(active_gems.iter().map(|(id, _, _)| id.as_str()))
        .find(|id| !id.is_empty() && !matches!(*id, "ThornsPlayer" | "EnemyExplode"));
    let in_meta = build
        .meta_links
        .get(host_id)
        .is_some_and(|(h, _)| first_active == Some(h.as_str()));
    build.skill_detached_from_meta = build.meta_links.contains_key(host_id) && !in_meta;
    if build.linked_group_actives.is_empty() {
        build.linked_group_actives = active_gems.into_iter().map(|(id, _, _)| id).collect();
    }
}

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
    let delivery = Delivery::selected(pack, b);
    let grant = || {
        let host = b.skill_parent.as_ref()?;
        let (id, level) = b.skill_level.as_ref()?;
        let owner = pack.primary_skill_set(host)?;
        if !granted || owner.is_support {
            return None;
        }
        pack.find_skill_level(host, 0, *level)?;
        // Exclude the selected grant itself so main-skill-only supports stay off parent buffs.
        let (applies, _) = walk_grants(
            pack,
            links,
            GrantRoot::Owner(owner),
            Some(id),
            delivery,
            |_| {},
        );
        let i = links
            .iter()
            .enumerate()
            .position(|(i, s)| applies[i] && s.additional_granted_effects.contains(id))?;
        Some((host, owner, links[i], applies))
    };
    let Some((host, owner, source, mut applies)) = grant() else {
        issues.log0(
            "skill_parent",
            b.skill_parent.take().unwrap_or_default(),
            "invalid_skill_grant",
        );
        return Vec::new();
    };
    b.fixed_trigger_rate = crate::calc::buffs::curse_ground(source).and_then(|g| g.spawn_rate());
    if !b.active_buffs.iter().any(|(bf, _)| bf == host)
        || (b.skill_detached_from_meta && b.meta_links.contains_key(host))
    {
        return Vec::new();
    }
    let meta = b
        .meta_links
        .get(host)
        .and_then(|(meta_id, _)| pack.primary_skill_set(meta_id))
        .filter(|m| !m.skill_types.is_empty());
    let keep_meta_only = |sup_id: &str| {
        let Some(meta) = meta else {
            return false;
        };
        let Some(sup_set) = pack.primary_skill_set(sup_id).filter(|s| s.is_support) else {
            return false;
        };
        let (mm, mc) = eval_actor_rpn(&meta.skill_types, &[sup_set], false);
        if !(mm[0] && !mc[0]) {
            return false;
        }
        let (om, _) = expand_grant_closure(pack, owner, &[sup_set], delivery);
        !om[0]
    };
    b.active_buff_supports
        .retain(|(bf, sup)| bf != host || keep_meta_only(sup));
    // A second support-granted hit can also claim a main-hit link. Its eligibility
    // alone does not make that link a modifier of the non-hitting parent.
    if owner.additional_granted_effects.is_empty() && owner.minion_skill_types.is_empty() {
        let (direct, _) = actor_links(owner, links, delivery, |_| {});
        let (selected, conflict) = eval_actor_rpn(&b.active_skill_types, links, false);
        for (i, claim) in applies.iter_mut().enumerate() {
            if selected[i]
                && !conflict[i]
                && !direct[i]
                && links[i].additional_granted_effects.is_empty()
            {
                *claim = false;
            }
        }
    }
    if let Some(meta) = meta {
        let (mm, mc) = eval_actor_rpn(&meta.skill_types, links, false);
        for i in 0..links.len() {
            applies[i] |= mm[i] && !mc[i];
        }
    }
    for (&s, &include) in links.iter().zip(&applies) {
        if include
            && !b
                .active_buff_supports
                .iter()
                .any(|(bf, sup)| bf == host && sup == &s.effect_id)
        {
            b.active_buff_supports
                .push((host.clone(), s.effect_id.clone()));
        }
    }
    applies
}

/// A support linked to a parent skill may validly support a non-support child
/// granted by the parent skill or by an applicable linked support (transitively).
pub(super) fn granted_child_claims(
    pack: &GamePack,
    b: &BuildSpec,
    all_sets: &[&Skill],
    (pm, pc): (&[bool], &[bool]),
    (mm, mc): (&[bool], &[bool]),
) -> (Vec<bool>, Vec<bool>) {
    if all_sets.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let owner = b
        .selected_skill_id()
        .and_then(|id| pack.primary_skill_set(id))
        .filter(|s| !s.is_support);
    let claimed = (0..all_sets.len())
        .map(|i| (pm[i] || mm[i]) && !pc[i] && !mc[i])
        .collect();
    walk_grants(
        pack,
        all_sets,
        GrantRoot::Children { owner, claimed },
        None,
        Delivery::selected(pack, b),
        |_| {},
    )
}

/// A selected grant already owns its damage. Only other damaging children
/// can consume a companion damage modifier during buff projection.
pub(super) fn damaging_grant_links(
    pack: &GamePack,
    buff: &Skill,
    supports: &[&Skill],
    eligible: &[bool],
    selected: Option<&str>,
    delivery: Delivery<'_>,
) -> Vec<bool> {
    let mut damaging = vec![false; supports.len()];
    let root = GrantRoot::Children {
        owner: Some(buff),
        claimed: eligible.to_vec(),
    };
    walk_grants(pack, supports, root, selected, delivery, |claim| {
        if claim.applied && !damaging[claim.index] {
            damaging[claim.index] = !super::is_strictly_non_damaging_set(claim.effect)
                || super::has_damaging_part(pack, claim.effect);
        }
    });
    damaging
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

    pub(super) fn preview_support(
        &mut self,
        registry: &BindingRegistry,
        owner: &Skill,
        count: usize,
        require_match: bool,
        slots: &[crate::StatSlot],
    ) {
        for slot in slots {
            let (id, value) = (slot.stat_id.as_str(), slot.value);
            if value != 0. && !registry.grants_player_buff(id) {
                self.add_support_stat(registry, id, value, owner, count, require_match);
            }
        }
    }

    pub fn add_support_stat(
        &mut self,
        registry: &BindingRegistry,
        stat: &str,
        value: f64,
        skill: &Skill,
        support_count: usize,
        require_match: bool,
    ) -> bool {
        if let Some(required) = super::other_supports_required(stat) {
            if support_count == required + 1 {
                self.add("active", value as i32, skill, false);
            }
            return true;
        }
        let Some(kind) = registry.gem_selector(stat) else {
            return false;
        };
        if require_match && kind != "quality" && !matches(kind, skill, false) {
            return false;
        }
        self.add(kind, value as i32, skill, false);
        true
    }
}

fn matches_type(kind: &str, types: &[String]) -> bool {
    if kind == "crossbow" {
        has_ci(types, "CrossbowSkill") || has_ci(types, "CrossbowAmmoSkill")
    } else {
        has_ci(types, kind)
    }
}

fn matches(kind: &str, skill: &Skill, corrupted: bool) -> bool {
    let has = |tag: &str| {
        if skill.gem_tags.is_empty() || matches!(tag, "bow" | "crossbow") {
            matches_type(tag, &skill.skill_types)
        } else {
            has_ci(&skill.gem_tags, tag)
        }
    };
    match kind {
        "all" | "active" => true,
        _ if kind == skill.effect_id => true,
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

#[derive(Default)]
pub(super) struct Bonuses<'a> {
    pub active: Bonus,
    pub minion: i32,
    other: BTreeMap<&'a str, (&'a Skill, Bonus)>,
    // Corruption belongs to a socket, even when two groups use the same skill.
    reservation_bonus: BTreeMap<&'a str, [Bonus; 2]>,
}

pub(crate) fn meta_support<'a>(pack: &'a GamePack, owner: &Skill) -> Option<&'a Skill> {
    if !has_ci(&owner.skill_types, "Meta") {
        return None;
    }
    // A mirage grants both the socket rule and the actor that spawns it.
    // Keep active grants in the support closure, and require one unambiguous rule.
    let mut rule = None;
    for id in &owner.additional_granted_effects {
        let grant = pack.primary_skill_set(id)?;
        if grant.is_support && rule.replace(grant).is_some() {
            return None;
        }
    }
    rule
}

pub(crate) fn meta_link<'a>(
    pack: &'a GamePack,
    owner: &Skill,
    target: &Skill,
) -> Option<&'a Skill> {
    let link = meta_support(pack, owner)?;
    eval_actor_rpn(&target.skill_types, &[link], false).0[0].then_some(link)
}

pub(crate) fn is_meta_trigger_host(pack: &GamePack, id: &str) -> bool {
    let Some(owner) = pack.primary_skill_set(id) else {
        return false;
    };
    has_ci(&owner.skill_types, "TriggersOtherSkill")
        && meta_support(pack, owner)
            .is_some_and(|link| has_ci(&link.added_skill_types, "Triggered"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillExecutor {
    Trigger,
    Clone,
    Companion,
}

pub(crate) struct ExecutionLink<'a> {
    pub executor: SkillExecutor,
    pub rule: &'a Skill,
}

impl<'a> ExecutionLink<'a> {
    pub(crate) fn accepts(&self, target: &Skill) -> bool {
        !target.is_support && eval_actor_rpn(&target.skill_types, &[self.rule], false).0[0]
    }

    pub(crate) fn delivery(&self) -> Delivery<'a> {
        Delivery(&self.rule.added_skill_types)
    }
}

/// Host types follow one socketed action and all effects it grants. They do
/// not apply to the host's own sibling effects or to other socket groups.
#[derive(Clone, Copy, Default, PartialEq)]
pub(crate) struct Delivery<'a>(&'a [String]);

impl<'a> Delivery<'a> {
    pub(crate) fn for_child(pack: &'a GamePack, host: Option<&str>, target: &Skill) -> Self {
        let Some(host) = host
            .filter(|id| *id != target.effect_id)
            .and_then(|id| pack.primary_skill_set(id))
        else {
            return Self::default();
        };
        execution_link(pack, host, target).map_or_default(|link| link.delivery())
    }

    pub(crate) fn for_buff(pack: &'a GamePack, build: &BuildSpec, owner: &Skill) -> Option<Self> {
        let mut sources = build
            .reservation_groups
            .iter()
            .flatten()
            .filter(|g| g.active_in_projection(build.reservation_sets))
            .filter(|g| g.enabled(false).any(|gem| gem.skill_id == owner.effect_id))
            .map(|g| {
                Self::for_child(
                    pack,
                    g.enabled(false).next().map(|g| g.skill_id.as_str()),
                    owner,
                )
            });
        let first = sources.next().unwrap_or_default();
        sources.all(|other| other == first).then_some(first)
    }

    fn selected(pack: &'a GamePack, build: &BuildSpec) -> Self {
        let id = build.selected_gem_id();
        let Some(target) = id.and_then(|id| pack.primary_skill_set(id)) else {
            return Self::default();
        };
        Self::for_child(
            pack,
            build.linked_group_actives.first().map(String::as_str),
            target,
        )
    }

    pub(crate) fn types<'b>(self, skill: &'b Skill) -> std::borrow::Cow<'b, [String]> {
        let mut types = std::borrow::Cow::Borrowed(skill.skill_types.as_slice());
        if !self.0.is_empty() && !types.is_empty() {
            types.to_mut().extend_from_slice(self.0);
        }
        types
    }
}

pub(crate) fn execution_rule<'a>(pack: &'a GamePack, owner: &Skill) -> Option<ExecutionLink<'a>> {
    if owner.is_support || has_ci(&owner.skill_types, "IsBlasphemy") {
        return None;
    }
    let rule = meta_support(pack, owner)?;
    let has = |ty| has_ci(&owner.skill_types, ty);
    let adds = |ty| has_ci(&rule.added_skill_types, ty);
    let executor = if adds("Triggered") {
        SkillExecutor::Trigger
    } else if has("Persistent") && has("CreatesCompanion") {
        SkillExecutor::Companion
    } else if adds("UsedByClone") && adds("UsedByProxy") {
        SkillExecutor::Clone
    } else if has("TriggersOtherSkill") {
        // A host may trigger another skill without adding Triggered to the
        // socketed gem. That relationship alone cannot schedule the child.
        SkillExecutor::Trigger
    } else {
        return None;
    };
    Some(ExecutionLink { executor, rule })
}

// Evaluate eligibility on the native child before adding delivery types.
pub(crate) fn execution_link<'a>(
    pack: &'a GamePack,
    owner: &Skill,
    target: &Skill,
) -> Option<ExecutionLink<'a>> {
    let link = execution_rule(pack, owner)?;
    link.accepts(target).then_some(link)
}

pub(crate) fn embedded_rule<'a>(
    pack: &'a GamePack,
    host: &str,
    target: &Skill,
) -> Option<ExecutionLink<'a>> {
    if host == target.effect_id {
        return None;
    }
    let link = execution_rule(pack, pack.primary_skill_set(host)?)?;
    // A group can also project an independent buff. A rejected buff keeps
    // its own projection and is never a player attack by default.
    if link.executor != SkillExecutor::Trigger
        && super::projects_buff(target)
        && !link.accepts(target)
    {
        return None;
    }
    Some(link)
}

pub(crate) fn is_meta_aura_link(pack: &GamePack, host: &str, target: &str) -> bool {
    let Some(owner) = pack.primary_skill_set(host) else {
        return false;
    };
    let Some((_, buff)) = pack.buff_set(target) else {
        return false;
    };
    let Some(support) = meta_link(pack, owner, buff) else {
        return false;
    };
    if has_ci(&owner.skill_types, "IsBlasphemy") {
        has_ci(&buff.skill_types, "AppliesCurse")
    } else {
        has_ci(&owner.skill_types, "Persistent")
            && !has_ci(&owner.skill_types, "TriggersOtherSkill")
            && !has_ci(&owner.skill_types, "Minion")
            && !has_ci(&support.added_skill_types, "Triggered")
            && has_ci(&buff.skill_types, "Banner")
            && has_ci(&buff.skill_types, "Buff")
    }
}

const ENERGY_STEP: &str = "generic_ongoing_trigger_1_maximum_energy_per_Xms_total_cast_time";

impl crate::TriggerGroup {
    /// Resolve the host before checking ordinary links, including exclusions for triggered spells.
    pub(super) fn resolve<'a>(
        &self,
        pack: &'a GamePack,
        main: &(String, u16),
    ) -> Option<(&'a Skill, &'a Skill, (f64, f64))> {
        let owner = pack.primary_skill_set(&self.owner.0)?;
        let spell = pack.primary_skill_set(&main.0)?;
        let link = execution_link(pack, owner, spell)?.rule;
        let step = link.constant(ENERGY_STEP);
        let invoked = has_ci(&owner.skill_types, "Invocation");
        if !has_ci(&owner.skill_types, "TriggersOtherSkill")
            || !has_ci(&link.added_skill_types, "Triggered")
            || step <= 0.
        {
            return None;
        }
        let cost = |(id, level): &(String, u16)| {
            let time = pack.find_skill_level(id, 0, *level)?.cast_time_ms;
            (time > 0).then_some(f64::from(time) / step)
        };
        let energy = cost(main)?;
        let mut capacity = energy;
        for other in &self.others {
            meta_link(pack, owner, pack.primary_skill_set(&other.0)?)?;
            capacity += cost(other)?;
        }
        if invoked {
            capacity = owner.constant("generic_ongoing_trigger_maximum_energy");
        } else if !has_ci(
            &owner.implicit_stats,
            "generic_ongoing_trigger_maximum_energy_is_total_of_socketed_skills",
        ) {
            return None;
        }
        (capacity > 0.).then_some((owner, link, (energy, capacity)))
    }
}

#[derive(Clone, Copy)]
pub(super) struct MetaAura<'a> {
    pub host: &'a Skill,
    pub effect: AuraEffect,
}

#[derive(Clone, Copy)]
pub(super) enum AuraEffect {
    Curse { multiplier: f64, radius: f64 },
    Banner { multiplier: f64, area_penalty: f64 },
}

impl Bonuses<'_> {
    pub(super) fn meta_aura<'a>(
        &self,
        pack: &'a GamePack,
        (host, level): &(String, u16),
        target: &mut std::borrow::Cow<'_, Skill>,
    ) -> Option<MetaAura<'a>> {
        let owner = pack.primary_skill_set(host)?;
        let support = meta_link(pack, owner, target)?;
        let level = self.for_group(host).record(pack, host, 0, *level)?.level;
        let row = pack.find_skill_level(&support.effect_id, 0, level)?;
        let multiplier = |stat| Some((1. + row.stat(stat)? / 100.).max(0.));
        let effect = if has_ci(&target.skill_types, "Banner") && has_ci(&target.skill_types, "Buff")
        {
            AuraEffect::Banner {
                multiplier: multiplier("enduring_legacy_aura_effect_+%_final")?,
                area_penalty: row.stat("enduring_legacy_banner_area_of_effect_+%_final")?,
            }
        } else {
            let effect = AuraEffect::Curse {
                multiplier: multiplier("support_blasphemy_curse_effect_+%_final")?,
                radius: row
                    .stat("active_skill_base_area_of_effect_radius")
                    .unwrap_or_default(),
            };
            target
                .to_mut()
                .skill_types
                .extend_from_slice(&support.added_skill_types);
            effect
        };
        Some(MetaAura {
            host: owner,
            effect,
        })
    }

    pub fn for_reservation(&self, id: &str, corrupted: bool) -> Bonus {
        self.reservation_bonus
            .get(id)
            .map_or_else(|| self.for_group(id), |b| b[usize::from(corrupted)])
    }

    pub fn for_group(&self, id: &str) -> Bonus {
        self.other.get(id).map(|p| p.1).unwrap_or_default()
    }
}

impl<'a> ResolveCtx<'a> {
    pub(super) fn bind_trigger(&mut self, gems: &Bonuses<'_>, owner: &Skill, link: &Skill) {
        let Some(g) = &self.out.trigger_group else {
            return;
        };
        let bonus = gems.for_group(&owner.effect_id);
        let level = bonus.record(self.pack, &owner.effect_id, 0, g.owner.1);
        let Some((base, support)) =
            level.and_then(|r| Some((r, self.pack.find_skill_level(&link.effect_id, 0, r.level)?)))
        else {
            self.unsup
                .log0("trigger_group", &g.owner.0, "unknown_trigger_level");
            self.out.deals_no_damage = true;
            self.out.trigger_energy = None;
            return;
        };
        let mut slots = super::collect_skill_slots(link, Some(support));
        slots.retain(|s| {
            if s.stat_id == "no_cost" && s.value == 1. {
                self.out.skill_cost_multiplier = 0.;
                self.out.resolved_slots += 1;
                return false;
            }
            !matches!(
                s.stat_id.as_str(),
                ENERGY_STEP
                    | "triggered_by_generic_ongoing_trigger"
                    | "generic_ongoing_trigger_triggers_at_maximum_energy"
                    | "generic_ongoing_triggerer_is_invocation_skill"
            )
        });
        let stats = super::skill_stats(owner, Some(base), i64::from(bonus.quality(g.quality)));
        if let Some(&v) = stats.get("energy_generated_+%") {
            slots.push(super::global_slot("energy_generated_+%", v));
        }
        if let Some(&v) = stats.get("generic_ongoing_trigger_maximum_energy")
            && let Some((_, max)) = &mut self.out.trigger_energy
        {
            *max = v;
        }
        self.apply_link_level(link, support);
        self.emit_skill(
            format!("trigger:{}", owner.effect_id),
            link,
            slots,
            Some(PKT_PLAYER | super::PKT_SKILL_SRC),
        );
    }

    pub(super) fn support_colours(&mut self) {
        let b = &mut self.out;
        let ids = if b.socketed_supports.is_empty() {
            &b.linked_supports
        } else {
            &b.socketed_supports
        };
        let counts = Skill::support_counts(ids.iter().filter_map(|id| {
            let set = self
                .pack
                .primary_skill_set(id)
                .filter(|s| s.is_support && s.support_colour != 0);
            if set.is_none() && !b.socketed_supports.is_empty() {
                self.unsup
                    .log0("socketed_supports", id, "unknown_support_colour");
            }
            set
        }));
        for (var, count) in crate::ScenarioVar::SUPPORTS.into_iter().zip(counts) {
            if count > 0 {
                b.scenario.vars.entry(var).or_insert(f64::from(count));
            }
        }
    }

    // Imports repeat a meta group's links on its projections. Count each support
    // once, and only if it can modify the reserving skill itself.
    pub(super) fn apply_meta_supports(
        &self,
        bonuses: &mut Bonuses<'a>,
        links: &BTreeMap<&str, super::BuffLinks<'a>>,
    ) {
        let mut groups = BTreeMap::<_, super::BuffLinks>::new();
        for (child, (host, _)) in &self.out.meta_links {
            if let Some(supports) = links.get(child.as_str())
                && is_meta_aura_link(self.pack, host, child)
            {
                groups.entry(host.as_str()).or_default().extend(supports);
            }
        }
        for (host, supports) in groups {
            let Some((owner, bonus)) = bonuses.other.get_mut(host) else {
                continue;
            };
            let sets: Vec<_> = supports.into_values().collect();
            let (eligible, _) = eval_actor_rpn(&owner.skill_types, &sets, false);
            let count = eligible.iter().filter(|&&ok| ok).count();
            for (set, ok) in sets.into_iter().zip(eligible) {
                if ok {
                    bonus.preview_support(
                        self.registry,
                        owner,
                        count,
                        false,
                        &self.support_slots(set),
                    );
                }
            }
        }
    }

    pub(super) fn gem_bonuses(&mut self) -> Bonuses<'a> {
        let (b, pack) = (&mut *self.out, self.pack);
        let active = b
            .selected_gem_id()
            .and_then(|id| pack.primary_skill_set(id))
            .filter(|s| !s.is_support);
        let minion = b.active_minion.is_some() && b.minion.is_none();
        let summoner = active.filter(|s| matches("minion", s, false));
        let other = b
            .active_buffs
            .iter()
            .map(|g| &g.0)
            .chain(b.life_reserved_groups.iter().map(|g| &g.0))
            .chain(b.reservation_groups.iter().flatten().filter_map(|group| {
                let gem = group.enabled(false).next()?;
                let set = pack.primary_skill_set(&gem.skill_id)?;
                has_ci(&set.skill_types, "HasReservation").then_some(&gem.skill_id)
            }))
            .chain(b.meta_links.values().map(|g| &g.0))
            .chain(b.trigger_group.iter().map(|g| &g.owner.0))
            .filter_map(|id| pack.primary_skill_set(id))
            .map(|set| (set.effect_id.as_str(), (set, Bonus::default())))
            .collect();
        let reservation_bonus = b
            .reservation_groups
            .iter()
            .flatten()
            .filter_map(|g| pack.primary_skill_set(&g.enabled(false).next()?.skill_id))
            .filter(|s| has_ci(&s.skill_types, "HasReservation"))
            .map(|s| (s.effect_id.as_str(), [Bonus::default(); 2]))
            .collect();
        let mut bonuses = Bonuses {
            reservation_bonus,
            other,
            ..Default::default()
        };
        if active.is_none() && !minion && bonuses.other.is_empty() {
            return bonuses;
        }
        let active_owns_buff_corruption =
            !b.is_detached_from_meta() && !self.superseded_main_banner;
        let mut apply = |packet: &mut SourcePacket, link: bool| {
            let id = &packet.instance_id.0;
            let target = b.packet_targets.get(id).copied().unwrap_or_default();
            let empty = packet.slots.is_empty();
            let specific = named_skill(pack, packet);
            packet.slots.retain(|slot| {
                let kind = match slot.stat_id.as_str() {
                    SPECIFIC_SKILL if specific.is_some() => {
                        b.resolved_slots += 1;
                        return false;
                    }
                    SPECIFIC_LEVEL if let Some(id) = specific => id,
                    id => match self.registry.gem_selector(id) {
                        Some(tag) => tag,
                        None => return true,
                    },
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
                                || matches_type(kind, &b.active_minion_skill_types)
                        }
                    };
                    if matched {
                        bonuses.minion = bonuses.minion.saturating_add(delta);
                    }
                }
                if global {
                    for (id, (set, bonus)) in &mut bonuses.other {
                        if let Some([plain, corrupted]) = bonuses.reservation_bonus.get_mut(id) {
                            plain.add(kind, delta, set, false);
                            corrupted.add(kind, delta, set, true);
                        }
                        let corrupted = if active_owns_buff_corruption
                            && active.is_some_and(|s| s.effect_id == *id)
                        {
                            b.skill_corrupted
                        } else {
                            b.corrupted_buffs.contains(*id)
                        };
                        bonus.add(kind, delta, set, corrupted);
                    }
                }
                self.trace.record(id, || super::SourceRoute::GemBonus);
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
