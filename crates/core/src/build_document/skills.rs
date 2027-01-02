//! Project enabled groups once. Importers only decode their file format and select a preferred group.
use super::{BuildMeta, Gem, SkillGroup};
use crate::resolve::UnsupLog;
use crate::{BuildSpec, ConditionKey, GamePack};
use std::collections::{BTreeMap, BTreeSet};

impl SkillGroup {
    pub(crate) fn active_on(&self, ws: usize) -> bool {
        self.enabled && self.sets.is_none_or(|s| s[ws])
    }

    pub(crate) fn enabled(&self, support: bool) -> impl Iterator<Item = &Gem> + Clone {
        self.gems
            .iter()
            .filter(move |g| g.enabled && g.is_support == support)
    }

    // PoB numbers effects granted by supports after the active gems.
    pub(super) fn granted<'a>(
        &'a self,
        pack: Option<&'a GamePack>,
    ) -> impl Iterator<Item = (usize, &'a String)> {
        self.gems
            .iter()
            .enumerate()
            .filter(|(_, g)| g.enabled && g.is_support)
            .filter_map(move |(i, g)| Some((i, pack?.primary_skill_set(&g.skill_id)?)))
            .flat_map(|(i, s)| s.additional_granted_effects.iter().map(move |id| (i, id)))
    }

    fn grant_owner<'a>(&'a self, pack: Option<&'a GamePack>, grant_id: &str) -> Option<&'a Gem> {
        let actives: Vec<&Gem> = self.enabled(false).collect();
        let first = *actives.first()?;
        let Some(pack) = pack else {
            return Some(first);
        };
        if actives.len() <= 1 {
            return Some(first);
        }
        let active_ids: Vec<&str> = actives.iter().map(|g| g.skill_id.as_str()).collect();
        let sup_sets: Vec<_> = self
            .enabled(true)
            .filter_map(|s| pack.primary_skill_set(&s.skill_id).filter(|s| s.is_support))
            .collect();
        crate::resolve::gems::resolve_grant_host_index(pack, &active_ids, &sup_sets, grant_id)
            .map(|i| actives[i])
            .or(Some(first))
    }

    fn main<'a>(
        &'a self,
        pack: Option<&'a GamePack>,
    ) -> Option<(&'a Gem, &'a Gem, Option<&'a String>)> {
        let i = self.main_active_skill.checked_sub(1)?;
        if let Some(gem) = self.enabled(false).nth(i) {
            return Some((gem, gem, None));
        }
        let grant_idx = i - self.enabled(false).count();
        let (source, id) = self.granted(pack).nth(grant_idx)?;
        Some((self.grant_owner(pack, id)?, &self.gems[source], Some(id)))
    }

    fn normalize_selection(&mut self, pack: &GamePack) {
        // Trigger, clone and totem containers display their socketed action. Companion
        // owners remain selectable for their own stats and equipment.
        if self.main_active_skill != 1 {
            return;
        }
        let Some(host) = self
            .enabled(false)
            .next()
            .and_then(|g| pack.primary_skill_set(&g.skill_id))
        else {
            return;
        };
        let selects_action = crate::resolve::gems::execution_rule(pack, host).is_some_and(|link| {
            match link.executor {
                crate::SkillExecutor::Clone => true,
                crate::SkillExecutor::Trigger => {
                    crate::resolve::has_ci(&host.skill_types, "TriggersOtherSkill")
                }
                crate::SkillExecutor::Companion => false,
            }
        }) || (crate::resolve::has_ci(&host.skill_types, "SummonsTotem")
            && crate::resolve::gems::meta_support(pack, host).is_some_and(|link| {
                crate::resolve::has_ci(&link.added_skill_types, "UsedByTotem")
            }));
        if !selects_action {
            return;
        }
        let first = self.enabled(false).skip(1).position(|g| {
            pack.primary_skill_set(&g.skill_id)
                .is_some_and(|s| !s.is_support && !crate::resolve::has_ci(&s.skill_types, "Meta"))
        });
        if let Some(index) = first {
            self.main_active_skill = index + 2;
        }
    }
}

impl BuildSpec {
    pub(crate) fn tree_skill<'a>(
        &self,
        pack: &'a GamePack,
        node: u32,
    ) -> Option<&'a (String, Option<String>)> {
        if pack
            .passive(node)
            .is_some_and(crate::is_decorative_mastery_passive)
        {
            return None;
        }
        let mut variants = self
            .passive_variant_overrides
            .iter()
            .filter(|v| v.0 == node);
        let id = variants
            .next()
            .map(|v| v.1)
            .or_else(|| {
                pack.class_overrides
                    .get(&self.class_name)?
                    .get(&node)
                    .copied()
            })
            .unwrap_or(node);
        if variants.next().is_some() {
            return None;
        }
        pack.passive_skills.get(&id)
    }

    // Only retire grants confirmed on the previous equipment. Imported item
    // modifiers without a matching base grant have independent provenance.
    pub(crate) fn drop_lost_grants(&mut self, pack: &GamePack, indices: Vec<usize>) -> bool {
        let Some(mut groups) = self.reservation_groups.take() else {
            return false;
        };
        let mut affected = BTreeSet::new();
        for index in indices.into_iter().rev() {
            if groups[index].waived_item_grant(pack, &self.equipped_bases) {
                continue;
            }
            let lost = groups.remove(index);
            self.ambiguous_reservations.remove(&lost.id);
            for support in lost.enabled(true) {
                if let Some(i) = self
                    .socketed_supports
                    .iter()
                    .position(|s| *s == support.skill_id)
                {
                    self.socketed_supports.remove(i);
                }
            }
            affected.extend(lost.enabled(false).map(|g| g.skill_id.clone()));
        }
        let lost_main = self
            .skill_parent
            .as_ref()
            .or_else(|| self.skill_level.as_ref().map(|g| &g.0))
            .is_some_and(|s| affected.contains(s));
        for id in &affected {
            let was_active = self.active_buffs.iter().any(|(s, _)| s == id);
            self.remove_buff(id);
            if !was_active {
                continue;
            }
            if let Some((i, group, gem)) = groups
                .iter()
                .enumerate()
                .filter(|(_, g)| g.enabled)
                .find_map(|(i, g)| {
                    g.enabled(false)
                        .find(|gem| gem.skill_id == *id)
                        .map(|gem| (i, g, gem))
                })
            {
                self.active_buffs.push((id.clone(), gem.level));
                if gem.corrupted {
                    self.corrupted_buffs.insert(id.clone());
                }
                if gem.quality > 0 {
                    self.active_buff_qualities.push((id.clone(), gem.quality));
                }
                let rpn = GroupRpn::new(pack, &self.meta_links, group);
                attach_group_buff_supports(self, i, group, &[id], &rpn, false);
            }
        }
        if lost_main {
            let previous = self.skill_level.take();
            self.skill_parent = None;
            self.trigger_group = None;
            self.active_minion = None;
            self.skill_quality = 0;
            self.skill_set_index = 0;
            self.skill_corrupted = false;
            self.skill_detached_from_meta = false;
            self.linked_supports.clear();
            self.linked_support_levels.clear();
            self.linked_group_actives.clear();
            self.linked_group_active_gems.clear();
            self.linked_group_supports.clear();
            self.meta_totem_host = None;
            self.skill_executor = None;
            if let Some((i, group)) = groups.iter().enumerate().find(|(_, g)| {
                g.enabled
                    && g.main(Some(pack)).is_some_and(|(gem, _, grant)| {
                        previous
                            .as_ref()
                            .is_some_and(|(id, _)| id == grant.unwrap_or(&gem.skill_id))
                    })
            }) {
                let rpn = GroupRpn::new(pack, &self.meta_links, group);
                project_main_group(self, Some(pack), i, group, Some(&rpn), &mut String::new());
            }
        }
        self.reservation_groups = Some(groups);
        lost_main
    }

    pub(crate) fn remove_buff(&mut self, id: &str) {
        for group in self.reservation_groups.iter_mut().flatten() {
            for gem in &mut group.gems {
                if !gem.is_support && gem.skill_id == id {
                    gem.enabled = false;
                }
            }
        }
        self.meta_links.remove(id);
        self.standalone_banners.remove(id);
        self.active_buffs.retain(|(s, _)| s != id);
        self.active_buff_qualities.retain(|(s, _)| s != id);
        self.active_buff_supports.retain(|(s, _)| s != id);
        self.buff_group_actives.remove(id);
        self.duplicate_buff_groups.remove(id);
        self.life_reserved_groups.retain(|(s, ..)| s != id);
        for (_, _, links) in &mut self.life_reserved_groups {
            links.retain(|s| s != id);
        }
        self.corrupted_buffs.remove(id);
        self.import_unsupported.retain(|u| {
            !(u.reason == "conflicting_duplicate_buff"
                && u.stat_id == id
                && u.instance_id.0.starts_with("duplicate_buff:"))
        });
    }

    /// Filter multi-active buff-group supports using Core `GroupRpn` and clear the hint.
    pub(crate) fn normalize_buff_group_links(&mut self, pack: &GamePack) {
        for (id, groups) in std::mem::take(&mut self.duplicate_buff_groups) {
            if !self.active_buffs.iter().any(|(buff, _)| *buff == id) {
                continue;
            }
            let rpns: Vec<_> = groups
                .iter()
                .map(|(_, group)| GroupRpn::new(pack, &self.meta_links, group))
                .collect();
            let mut entries = Vec::new();
            for ((index, group), rpn) in groups.iter().zip(&rpns) {
                let mut found = false;
                for (gem_idx, gem) in group.gems.iter().enumerate() {
                    if !gem.enabled || gem.is_support || gem.skill_id != id {
                        continue;
                    }
                    found = true;
                    entries.push(SeenBuff {
                        index: *index as usize,
                        gem_idx,
                        group,
                        gem,
                        supports: effective_buff_supports(group, Some(rpn), &id),
                    });
                }
                if !found {
                    self.import_unsupported
                        .log0(&group.id, &id, "unknown_active_buff");
                }
            }
            let dominated = dominated_item_keys(&entries, None);
            let mut first = None;
            for entry in entries {
                if dominated.contains(&(entry.index, entry.gem_idx)) {
                    continue;
                }
                if let Some(previous) = &first {
                    entry.check_duplicate(previous, self);
                } else {
                    first = Some(entry);
                }
            }
        }
        let buff_groups = std::mem::take(&mut self.buff_group_actives);
        normalize_buff_groups(self, pack, buff_groups);
        normalize_standalone_banners(self, pack);
    }

    /// Resolve multi-active grant host, filter multi-active main-group supports using Core
    /// `GroupRpn`, and clear the hints.
    pub(crate) fn normalize_linked_group_links(&mut self, pack: &GamePack) {
        crate::resolve::gems::normalize_socket_host(self, pack);
        let linked_actives = std::mem::take(&mut self.linked_group_actives);
        if !linked_actives.is_empty() {
            self.meta_totem_host = if self.skill_parent.is_none()
                && self.trigger_group.is_none()
                && let Some((main_id, _)) = &self.skill_level
                && let Some(main_set) = pack.primary_skill_set(main_id)
            {
                linked_actives
                    .iter()
                    .find(|id| {
                        id.as_str() != main_id.as_str()
                            && pack.primary_skill_set(id).is_some_and(|owner| {
                                !owner.is_support
                                    && owner.tactician_buff.is_some()
                                    && crate::resolve::gems::meta_link(pack, owner, main_set)
                                        .is_some()
                            })
                    })
                    .cloned()
            } else {
                None
            };
        }
        self.linked_group_supports.clear();
        normalize_linked_group(self, pack, &linked_actives);
        self.skill_executor = None;
        if self.trigger_group.is_none()
            && let Some(host) = linked_actives.first()
            && let Some(main) = self
                .skill_parent
                .as_ref()
                .or_else(|| self.skill_level.as_ref().map(|g| &g.0))
            && linked_actives.contains(main)
            && let Some(target) = pack.primary_skill_set(main)
            && let Some(link) = crate::resolve::gems::embedded_rule(pack, host, target)
        {
            self.skill_executor = Some(link.executor);
            self.linked_group_actives = linked_actives;
        }
    }

    /// Filter multi-active group supports using Core `GroupRpn` and clear the group hints.
    pub(crate) fn normalize_group_links(&mut self, pack: &GamePack) {
        self.normalize_buff_group_links(pack);
        self.normalize_linked_group_links(pack);
    }

    fn project_main_group_supports(
        &self,
        pack: &GamePack,
        actives: &[String],
        supports: &[(String, u16)],
        pinned: &BTreeSet<String>,
    ) -> Option<Vec<(String, u16)>> {
        if self.skill_parent.is_some() || self.trigger_group.is_some() {
            return None;
        }
        let (main_id, _) = self.skill_level.as_ref()?;
        let active_ids = filter_active_ids(actives.iter().map(String::as_str));
        if active_ids.len() <= 1 || !active_ids.contains(&main_id.as_str()) {
            return None;
        }
        let rpn = GroupRpn::from_parts(
            pack,
            &self.meta_links,
            active_ids,
            supports.iter().map(|(s, _)| s),
        );
        let is_meta_host = self.meta_links.values().any(|(h, _)| h == main_id);
        let is_meta_child = !self.is_detached_from_meta()
            && self
                .meta_links
                .get(main_id)
                .is_some_and(|(h, _)| rpn.active_ids.first() == Some(&h.as_str()));
        let mut kept = Vec::with_capacity(supports.len());
        for (link_idx, (sid, lv)) in supports.iter().enumerate() {
            let meta_owned = is_meta_host
                && rpn.link_to_valid[link_idx].is_some_and(|si| {
                    rpn.claimed_by_active_meta_child(
                        &self.meta_links,
                        main_id,
                        si,
                        &self.active_buffs,
                    )
                });
            let skip = meta_owned
                || (!pinned.contains(sid)
                    && should_skip_group_support(
                        self,
                        &rpn,
                        main_id,
                        is_meta_host,
                        is_meta_child,
                        None,
                        None,
                        link_idx,
                        sid,
                    ));
            if !skip {
                kept.push((sid.clone(), *lv));
            }
        }
        Some(kept)
    }

    /// True when `linked_group_supports` agrees with `current` (`linked_supports` + levels) and
    /// produces the same normalized main-skill links via `GroupRpn`.
    pub(crate) fn linked_group_supports_consistent(
        &self,
        pack: &GamePack,
        actives: &[String],
        current: &[(String, u16)],
    ) -> bool {
        if self.linked_group_supports.is_empty() {
            return false;
        }
        let mut hint_counts = BTreeMap::<(&str, u16), usize>::new();
        for (sid, lv) in &self.linked_group_supports {
            *hint_counts.entry((sid.as_str(), *lv)).or_default() += 1;
        }
        for (sid, lv) in current {
            let Some(count) = hint_counts.get_mut(&(sid.as_str(), *lv)) else {
                return false;
            };
            if *count == 0 {
                return false;
            }
            *count -= 1;
        }
        let empty = BTreeSet::new();
        let Some(mut from_hint) =
            self.project_main_group_supports(pack, actives, &self.linked_group_supports, &empty)
        else {
            return false;
        };
        let Some(mut from_current) =
            self.project_main_group_supports(pack, actives, current, &empty)
        else {
            return false;
        };
        from_hint.sort();
        from_current.sort();
        from_hint == from_current
    }

    /// Recompute active-group `linked_supports` and `linked_support_levels` from full group
    /// context via Core `GroupRpn`, never stripping explicitly `pinned` candidate IDs.
    pub(crate) fn recompute_group_links(
        &mut self,
        pack: &GamePack,
        actives: &[String],
        supports: &[(String, u16)],
        pinned: &BTreeSet<String>,
    ) {
        let Some(kept) = self.project_main_group_supports(pack, actives, supports, pinned) else {
            return;
        };
        let group_ids: BTreeSet<&str> = supports.iter().map(|(s, _)| s.as_str()).collect();
        let mut kept_levels: Vec<(String, u16)> = self
            .linked_support_levels
            .iter()
            .filter(|(s, _)| !group_ids.contains(s.as_str()))
            .cloned()
            .collect();
        let mut linked = Vec::with_capacity(kept.len());
        for (sid, lv) in kept {
            if lv != 1 {
                kept_levels.push((sid.clone(), lv));
            }
            linked.push(sid);
        }
        self.linked_supports = linked;
        self.linked_support_levels = kept_levels;
    }

    /// Project group-derived `active_buff_supports` for active buffs owned by this multi-active
    /// socket group (excluding `projects_buff()` main skills owned by `sync_projected_buff_supports`).
    pub(crate) fn project_group_buff_supports(
        &self,
        pack: &GamePack,
        actives: &[String],
        supports: &[(String, u16)],
        pinned: &BTreeSet<String>,
        sibling_excluded: &BTreeSet<String>,
    ) -> Vec<(String, String)> {
        if self.skill_parent.is_some() || self.trigger_group.is_some() || supports.is_empty() {
            return Vec::new();
        }
        let Some((main_id, _)) = self.skill_level.as_ref() else {
            return Vec::new();
        };
        let active_ids = filter_active_ids(actives.iter().map(String::as_str));
        if active_ids.len() <= 1 || !active_ids.contains(&main_id.as_str()) {
            return Vec::new();
        }
        let main_projects_buff = !self.is_detached_from_meta()
            && !self.meta_links.contains_key(main_id)
            && pack
                .primary_skill_set(main_id)
                .is_some_and(crate::resolve::projects_buff);
        let main_is_meta_child = self.is_main_meta_child();
        let targets: Vec<&str> = active_ids
            .iter()
            .copied()
            .filter(|&act_id| {
                if !self.active_buffs.iter().any(|(bf, _)| bf == act_id) {
                    return false;
                }
                if act_id == main_id && (main_projects_buff || !main_is_meta_child) {
                    return false;
                }
                self.meta_links
                    .get(act_id)
                    .is_none_or(|(host, _)| active_ids.first() == Some(&host.as_str()))
            })
            .collect();
        if targets.is_empty() {
            return Vec::new();
        }
        let rpn = GroupRpn::from_parts(
            pack,
            &self.meta_links,
            active_ids,
            supports.iter().map(|(s, _)| s),
        );
        let mut links = Vec::new();
        for (si, (sup_id, _)) in rpn.valid_sups.iter().enumerate() {
            let is_pinned = pinned.contains(sup_id.as_str());
            let excluded = sibling_excluded.contains(sup_id.as_str());
            for &bf in &targets {
                let skip = if excluded && bf != main_id {
                    true
                } else if is_pinned {
                    !rpn.claims(bf, si)
                } else {
                    rpn.claimed_only_by_sibling(bf, si)
                };
                if !skip {
                    links.push((bf.to_owned(), (*sup_id).clone()));
                }
            }
        }
        links
    }
}

impl BuildMeta {
    /// Effective 0-based weapon set after applying the selected main skill group's weapon-set fallback.
    pub(crate) fn effective_weapon_set(&self) -> usize {
        let raw = usize::from(self.active_weapon_set.saturating_sub(1));
        let groups = &self.skill_groups;
        let available = |g: &SkillGroup| {
            g.enabled
                && g.sets.is_none_or(|s| s.contains(&true))
                && (g.main_active_skill != 1
                    || g.enabled(false)
                        .next()
                        .is_some_and(|gem| !gem.skill_id.is_empty() || !gem.name_spec.is_empty()))
        };
        let requested = (self.main_socket_group > 0).then_some(self.main_socket_group);
        let selected = match requested {
            Some(0) => None,
            Some(i) if i > groups.len() => None,
            Some(i) if available(&groups[i - 1]) => Some(i - 1),
            _ => groups
                .iter()
                .position(|g| g.active_on(raw) && available(g))
                .or_else(|| groups.iter().position(available)),
        };
        selected
            .and_then(|i| groups[i].sets)
            .filter(|sets| !sets[raw])
            .and_then(|sets| sets.iter().position(|&b| b))
            .unwrap_or(raw)
    }

    pub(crate) fn has_active_companion_skill(&self, pack: &GamePack, ws: usize) -> bool {
        self.skill_groups
            .iter()
            .filter(|g| g.active_on(ws))
            .flat_map(|g| g.enabled(false))
            .any(|gem| {
                pack.primary_skill_set(&gem.skill_id)
                    .is_some_and(|s| crate::resolve::has_ci(&s.skill_types, "CreatesCompanion"))
            })
    }

    pub(crate) fn project_skills(
        &mut self,
        b: &mut BuildSpec,
        pack: Option<&GamePack>,
        requested: Option<usize>,
        in_demon_form: bool,
    ) -> (String, usize) {
        let raw = usize::from(self.active_weapon_set - 1);
        let groups = &mut self.skill_groups;
        for g in groups.iter_mut() {
            if let Some(pack) = pack {
                g.normalize_selection(pack);
            }
            if let Some(pack) = pack
                && let Some(Ok(node)) = g
                    .source
                    .as_deref()
                    .and_then(|s| s.strip_prefix("Tree:"))
                    .map(str::parse::<u32>)
                && let Some(gem) = g.gems.first_mut()
                && !gem.is_support
                && let Some((id, alias)) = b.tree_skill(pack, node)
                && alias.as_ref() == Some(&gem.skill_id)
            {
                gem.skill_id.clone_from(id);
                gem.resolve(pack);
            }
            for gem in &mut g.gems {
                if let Some(key) = gem.skill_minion.as_deref()
                    && let Some(id) = pack.and_then(|p| pob_minion_id(p, &gem.skill_id, key))
                {
                    gem.pob_minion_key = gem.skill_minion.replace(id.to_owned());
                }
            }
            for gem in &mut g.gems {
                if let Some(key) = gem.skill_minion.as_deref()
                    && let Some(id) = pack.and_then(|p| pob_minion_id(p, &gem.skill_id, key))
                {
                    gem.pob_minion_key = gem.skill_minion.replace(id.to_owned());
                }
            }
        }
        let requested = if let Some(pack) = pack {
            coalesce_redundant_passive_grants(groups, b, pack, requested)
        } else {
            requested
        };
        let available = |g: &SkillGroup| {
            g.enabled
                && g.sets.is_none_or(|s| s.contains(&true))
                && (g.main_active_skill != 1
                    || g.enabled(false)
                        .next()
                        .is_some_and(|gem| !gem.skill_id.is_empty() || !gem.name_spec.is_empty()))
        };
        let issues = &mut b.import_unsupported;
        let selected = match requested {
            Some(0) => None,
            Some(i) if i > groups.len() => {
                issues.log0(
                    "build:mainSocketGroup",
                    i.to_string(),
                    "invalid_main_socket_group",
                );
                None
            }
            Some(i) if available(&groups[i - 1]) => Some(i - 1),
            _ => groups
                .iter()
                .position(|g| g.active_on(raw) && available(g))
                .or_else(|| groups.iter().position(available)),
        };
        self.main_socket_group = selected.map_or(0, |i| i + 1);
        let ws = selected
            .and_then(|i| groups[i].sets)
            .filter(|sets| !sets[raw])
            .and_then(|sets| sets.iter().position(|&b| b))
            .unwrap_or(raw);
        self.active_weapon_set = (ws + 1) as u8;
        if let Some(&key) = [ConditionKey::WeaponSetOne, ConditionKey::WeaponSetTwo].get(ws) {
            b.scenario.conditions.insert(key);
        }
        // A curse or banner sustained by a meta aura owns its links even if a manual copy appears first.
        let enabled = || groups.iter().enumerate().filter(|(_, g)| g.active_on(ws));
        b.reservation_groups = (!groups.is_empty()).then(|| {
            enabled()
                .map(|(_, g)| {
                    let mut group = g.clone();
                    group.normalize_reservation();
                    group
                })
                .collect()
        });
        for (_, g) in enabled() {
            if let Some(raw_node) = g.source.as_deref().and_then(|s| s.strip_prefix("Tree:"))
                && let Some(gem) = g.gems.first()
                && !gem.is_support
                && gem.enabled
            {
                let Ok(node) = raw_node.parse() else {
                    b.import_unsupported
                        .log0(&g.id, &gem.skill_id, "invalid_skill_grant");
                    continue;
                };
                b.skill_nodes.insert(gem.skill_id.clone(), node);
            }
        }
        if let Some(pack) = pack {
            for (_, group) in enabled() {
                record_group_meta_links(b, pack, group);
            }
        }
        let rpns: Vec<_> = enabled()
            .map(|(i, group)| (i, pack.map(|p| GroupRpn::new(p, &b.meta_links, group))))
            .collect();
        let dominated_item_buffs =
            find_dominated_item_buffs(groups, &rpns, pack, &b.meta_links, selected, in_demon_form);
        let mut seen = BTreeMap::<_, SeenBuff<'_>>::new();
        let mut seen_standalone = BTreeMap::<_, SeenBuff<'_>>::new();
        let mut main_name = String::new();
        for ((i, group), (_, rpn)) in enabled().zip(&rpns) {
            b.socketed_supports
                .extend(group.enabled(true).map(|g| g.skill_id.clone()));
            let mut skip = None;
            if selected == Some(i) {
                let Some(selected_skip) =
                    project_main_group(b, pack, i, group, rpn.as_ref(), &mut main_name)
                else {
                    continue;
                };
                skip = selected_skip;
            }

            // A meta gem can own a reservation even when its socketed curses own the buffs.
            let active = || group.enabled(false).filter(|g| !g.skill_id.is_empty());
            if group.source.as_deref().is_none_or(str::is_empty) {
                b.socketed_skills
                    .extend(active().map(|g| g.skill_id.clone()));
            }
            let reservation = pack.and_then(|p| group.life_reservation(p));
            let owner = reservation.as_ref().and_then(|_| active().next());

            // A socketed skill replaces a meta gem's default secondary effect.
            let secondary = group_has_secondary_effect(pack, group);
            let (buffs, owner_accepted) = collect_group_buffs(
                b,
                pack,
                i,
                group,
                rpn.as_ref(),
                skip,
                secondary,
                in_demon_form,
                owner,
                &dominated_item_buffs,
                &mut seen,
                &mut seen_standalone,
            );
            if owner_accepted && let Some(reservation) = reservation {
                b.life_reserved_groups.push(reservation);
            }
            if (skip.is_none() || secondary || !buffs.is_empty())
                && let Some(rpn) = rpn.as_ref()
            {
                attach_group_buff_supports(b, i, group, &buffs, rpn, selected != Some(i));
            }
        }
        (main_name, ws)
    }
}

fn record_group_meta_links(b: &mut BuildSpec, pack: &GamePack, group: &SkillGroup) {
    let mut active = group.enabled(false);
    let Some(host) = active.next() else {
        return;
    };
    for gem in active {
        if crate::resolve::is_meta_aura_link(pack, &host.skill_id, &gem.skill_id) {
            b.meta_links
                .insert(gem.skill_id.clone(), (host.skill_id.clone(), host.level));
        }
    }
}

// Only bind an interchange key for its owning gem and a verified client actor.
fn pob_minion_id<'a>(pack: &'a GamePack, skill_id: &str, raw: &str) -> Option<&'a str> {
    let pack_member = pack
        .primary_skill_set(skill_id)
        .and_then(|s| s.pack_member.as_deref());
    let candidate = match (skill_id, raw) {
        ("WolfPackPlayer", "WolfMinion")
        | ("WerewolfPackPlayer", "WerewolfMinion")
        | ("HyenaCacklePlayer", "HyenaMinion") => pack_member,
        ("WildProtectorPlayer", "BearCompanion") => {
            Some("Metadata/Monsters/CompanionBear/CompanionBearPlayerSummoned")
        }
        ("RaiseZombiePlayer", "RaisedZombie") => {
            Some("Metadata/Monsters/Zombies/PlayerSummoned/PlayerSummonedZombie_")
        }
        ("UnearthPlayer", "UnearthBoneConstruct") => {
            Some("Metadata/Monsters/SkeletalConstruct/BoneConstructPlayerSummoned")
        }
        ("SummonSkeletalWarriorsPlayer", "RaisedSkeletonWarriors") => {
            Some("Metadata/Monsters/Skeletons/PlayerSummoned/SkeletonWarriorPlayerSummoned")
        }
        ("SummonSkeletalReaversPlayer", "RaisedSkeletonReaver") => {
            Some("Metadata/Monsters/Skeletons/PlayerSummoned/SkeletonReaverPlayerSummoned")
        }
        ("SummonSkeletalSnipersPlayer", "RaisedSkeletonSniper") => {
            Some("Metadata/Monsters/Skeletons/PlayerSummoned/SkeletonArcherPlayerSummoned")
        }
        ("SummonSkeletalClericsPlayer", "RaisedSkeletonCleric") => {
            Some("Metadata/Monsters/Skeletons/PlayerSummoned/SkeletonClericPlayerSummoned_")
        }
        ("RhoaMountPlayer", "SummonedRhoa") => {
            Some("Metadata/Monsters/RhoaPlayerSummoned/RhoaPlayerSummoned")
        }
        ("ManifestWeaponPlayer", "ManifestWeapon") => {
            Some("Metadata/Monsters/AnimatedItem/AnimatedWeaponPlayerSummoned")
        }
        ("SummonSkeletalArsonistsPlayer", "RaisedSkeletonArsonist") => {
            Some("Metadata/Monsters/Skeletons/PlayerSummoned/SkeletonArsonistPlayerSummoned")
        }
        ("SummonSkeletalBrutesPlayer", "RaisedSkeletonBrute") => {
            Some("Metadata/Monsters/Skeletons/PlayerSummoned/SkeletonBrutePlayerSummoned_")
        }
        ("SummonSkeletalFrostMagesPlayer", "RaisedSkeletonFrostMage") => {
            Some("Metadata/Monsters/Skeletons/PlayerSummoned/SkeletonFrostMagePlayerSummoned")
        }
        ("SummonSkeletalStormMagesPlayer", "RaisedSkeletonStormMage") => {
            Some("Metadata/Monsters/Skeletons/PlayerSummoned/SkeletonStormMagePlayerSummoned_")
        }
        ("RagingSpiritsPlayer", "SummonedRagingSpirit") => {
            Some("Metadata/Monsters/RagingSpirit/RagingSpiritPlayerSummoned")
        }
        ("SummonInfernalHoundPlayer", "SummonedHellhound") => {
            Some("Metadata/Monsters/Hellhound/HellhoundPlayerSummoned")
        }
        ("SummonAzmerianWolfPlayer", "AzmerianWolf") => {
            Some("Metadata/Monsters/UniqueItemMonsters/AzmerianPackleader/PackleaderWolfMinion")
        }
        ("AncestralSpiritsPlayer", "AncestralSpiritTurtle") => {
            Some("Metadata/Monsters/LeagueAncestral/AncestralTurtleTotemSpirit")
        }
        ("AncestralSpiritsPlayer", "AncestralSpiritHulk") => {
            Some("Metadata/Monsters/LeagueAncestral/AncestralJadeHulkTotemSpirit")
        }
        ("AncestralSpiritsPlayer", "AncestralSpiritWarhorn") => {
            Some("Metadata/Monsters/LeagueAncestral/AncestralKaruiHornTotemSpirit")
        }
        ("SupportingFirePlayer", "TacticianMinion") => {
            Some("Metadata/Monsters/Daemon/ArtilleryPlayer/SummonArtilleryDaemon")
        }
        ("SupportSkitteringStonePlayer" | "SupportSkitteringStonePlayerTwo", "SkitteringStone") => {
            Some("Metadata/Monsters/Bugbot/BugbotRockyNoEmergePlayerSummoned")
        }
        _ => None,
    };
    candidate.filter(|id| pack.monster_varieties.iter().any(|v| v.id == *id))
}

impl Gem {
    pub(crate) fn export_minion(&self, pack: &GamePack) -> Option<&str> {
        let id = self.skill_minion.as_deref()?;
        Some(
            self.pob_minion_key
                .as_deref()
                .filter(|key| pob_minion_id(pack, &self.skill_id, key) == Some(id))
                .unwrap_or(id),
        )
    }
}

fn project_main_group<'a>(
    b: &mut BuildSpec,
    pack: Option<&'a GamePack>,
    group_idx: usize,
    group: &'a SkillGroup,
    rpn: Option<&GroupRpn<'a>>,
    main_name: &mut String,
) -> Option<Option<&'a String>> {
    let Some((gem, source, granted)) = group.main(pack) else {
        if group.main_active_skill > 0 {
            b.import_unsupported.log0(
                format!("skill_main:{group_idx}"),
                group.main_active_skill.to_string(),
                "invalid_main_active_skill",
            );
        }
        return None;
    };
    main_name.clone_from(granted.unwrap_or(&gem.name_spec));
    b.skill_parent = granted.map(|_| gem.skill_id.clone());
    let id = granted.unwrap_or(&gem.skill_id);
    if !id.is_empty() {
        b.has_squire |= id == "SquireCompanionPlayer";
        b.skill_level = Some((id.clone(), gem.level));
    }
    b.skill_corrupted = gem.corrupted;
    let host_id = &gem.skill_id;
    let in_meta_host_group = rpn.is_some_and(|r| {
        b.meta_links
            .get(host_id)
            .is_some_and(|(h, _)| r.active_ids.first() == Some(&h.as_str()))
    });
    let is_meta_child = granted.is_none() && in_meta_host_group;
    b.skill_detached_from_meta = b.meta_links.contains_key(host_id) && !in_meta_host_group;
    let mut skip = None;
    if granted.is_none() {
        let mut active = group.enabled(false);
        if let Some(host) = active.next()
            && group.main_active_skill > 1
            && pack.is_some_and(|p| crate::resolve::gems::is_meta_trigger_host(p, &host.skill_id))
        {
            let pair = |g: &Gem| (g.skill_id.clone(), g.level);
            b.trigger_group = Some(crate::TriggerGroup {
                owner: pair(host),
                quality: host.quality,
                others: active
                    .enumerate()
                    .filter(|(j, g)| j + 2 != group.main_active_skill && !g.skill_id.is_empty())
                    .map(|(_, g)| pair(g))
                    .collect(),
            });
        }
        let projects_buff = pack
            .and_then(|p| p.primary_skill_set(id))
            .is_some_and(crate::resolve::projects_buff);
        if !projects_buff && !is_meta_child {
            skip = Some(id);
        }
        b.skill_quality = gem.quality;
        b.skill_set_index = gem.stat_set_index;
    }
    // A granted minion belongs to the granting support but scales with the host.
    if granted.is_none()
        || pack
            .and_then(|p| p.primary_skill_set(id))
            .is_some_and(|s| s.skill_types.iter().any(|t| t == "CreatesMinion"))
    {
        b.active_minion = source.skill_minion.as_ref().map(|key| {
            (
                key.clone(),
                gem.level,
                source.skill_minion_skill.unwrap_or(1),
            )
        });
    }
    let is_meta_host = granted.is_none() && b.meta_links.values().any(|(h, _)| h == id);
    let trigger_host = b.trigger_group.as_ref().map(|tg| tg.owner.0.as_str());
    let group_actives = filter_active_ids(group.enabled(false).map(|g| g.skill_id.as_str()));
    if group_actives.len() > 1 && b.trigger_group.is_none() {
        b.linked_group_actives = group_actives.into_iter().map(str::to_owned).collect();
        b.linked_group_supports = group
            .enabled(true)
            .map(|g| (g.skill_id.clone(), g.level))
            .collect();
    }
    let granted_claims = granted
        .zip(pack)
        .zip(rpn)
        .and_then(|((gid, p), r)| r.granted_claims(p, &b.meta_links, gid, &gem.skill_id));
    for (link_idx, link) in group.enabled(true).enumerate() {
        if let Some(r) = rpn
            && let Some(si) = r.link_to_valid[link_idx]
            && (is_meta_child
                || skip_main_support(
                    r,
                    &b.meta_links,
                    gem.skill_id.as_str(),
                    is_meta_host,
                    trigger_host,
                    granted_claims.as_deref(),
                    si,
                ))
        {
            continue;
        }
        b.linked_supports.push(link.skill_id.clone());
        b.linked_support_levels
            .push((link.skill_id.clone(), link.level));
    }
    Some(skip)
}

fn is_passive_only_skill(pack: &GamePack, skill_id: &str) -> bool {
    // The calling site has already verified the passive node and its variant.
    let Some(set) = pack.primary_skill_set(skill_id) else {
        return false;
    };
    let in_specific_gems = pack
        .specific_gems
        .values()
        .any(|gid| pack.gem_effects.get(gid).is_some_and(|id| id == skill_id));
    let has_attr_tag = set
        .gem_tags
        .iter()
        .any(|t| matches!(t.as_str(), "strength" | "dexterity" | "intelligence"));
    !in_specific_gems && !has_attr_tag
}

fn sole_active_gem(g: &SkillGroup) -> Option<&Gem> {
    let mut non_sups = g.gems.iter().filter(|gem| !gem.is_support);
    let first = non_sups
        .next()
        .filter(|gem| gem.enabled && !gem.skill_id.is_empty())?;
    non_sups.next().is_none().then_some(first)
}

fn same_active_gem_props(a: &Gem, b: &Gem) -> bool {
    a.skill_id == b.skill_id
        && a.level == b.level
        && a.quality == b.quality
        && a.corrupted == b.corrupted
        && a.stat_set_index == b.stat_set_index
        && a.skill_minion == b.skill_minion
        && a.skill_minion_skill == b.skill_minion_skill
}

/// Coalesces a passive-only skill (`pack.passive_skills`, non-cuttable) when character export
/// splits the single grant into one `source: None` group and one unlinked `Tree:<node>` stub
/// with identical gem properties and weapon-set mask.
fn coalesce_redundant_passive_grants(
    groups: &mut Vec<SkillGroup>,
    b: &BuildSpec,
    pack: &GamePack,
    mut requested: Option<usize>,
) -> Option<usize> {
    let mut mentions = BTreeMap::<String, Vec<usize>>::new();
    for (idx, g) in groups.iter().enumerate() {
        for gem in g
            .gems
            .iter()
            .filter(|gem| !gem.is_support && !gem.skill_id.is_empty())
        {
            let list = mentions.entry(gem.skill_id.clone()).or_default();
            if list.last() != Some(&idx) {
                list.push(idx);
            }
        }
    }
    let mut transfer = Vec::<(usize, String)>::new();
    let mut dropped = BTreeMap::<usize, usize>::new();
    for (skill_id, indices) in mentions {
        let [first, second] = indices.as_slice() else {
            continue;
        };
        let (g1, g2) = (&groups[*first], &groups[*second]);
        if !g1.enabled
            || !g2.enabled
            || g1.main_active_skill != 1
            || g2.main_active_skill != 1
            || g1.slot.is_some()
            || g2.slot.is_some()
            || g1.sets != g2.sets
        {
            continue;
        }
        let (Some(gem1), Some(gem2)) = (sole_active_gem(g1), sole_active_gem(g2)) else {
            continue;
        };
        if !same_active_gem_props(gem1, gem2) {
            continue;
        }
        let ((tree_idx, tree_grp), (bare_idx, bare_grp)) = match (&g1.source, &g2.source) {
            (Some(s), None) if s.starts_with("Tree:") => ((*first, g1), (*second, g2)),
            (None, Some(s)) if s.starts_with("Tree:") => ((*second, g2), (*first, g1)),
            _ => continue,
        };
        let Some(Ok(node)) = tree_grp
            .source
            .as_deref()
            .and_then(|s| s.strip_prefix("Tree:"))
            .map(str::parse::<u32>)
        else {
            continue;
        };
        if !b
            .tree_skill(pack, node)
            .is_some_and(|(id, _)| id == &skill_id)
            || !is_passive_only_skill(pack, &skill_id)
        {
            continue;
        }
        if tree_grp.gems.len() == 1 {
            transfer.push((bare_idx, format!("Tree:{node}")));
            dropped.insert(tree_idx, bare_idx);
        } else if bare_grp.gems.len() == 1 {
            dropped.insert(bare_idx, tree_idx);
        }
    }
    if dropped.is_empty() {
        return requested;
    }
    for (dst, src) in transfer {
        groups[dst].source = Some(src);
    }
    for (&src, &dst) in &dropped {
        groups[dst].include_in_full_dps |= groups[src].include_in_full_dps;
    }
    if let Some(req) = requested
        && req >= 1
        && req <= groups.len()
    {
        let target_old = dropped.get(&(req - 1)).copied().unwrap_or(req - 1);
        let removed_before = dropped.keys().filter(|&&k| k < target_old).count();
        requested = Some(target_old + 1 - removed_before);
    }
    let mut idx = 0usize;
    groups.retain(|_| {
        let keep = !dropped.contains_key(&idx);
        idx += 1;
        keep
    });
    requested
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct BuffLink<'a> {
    id: &'a str,
    level: u16,
    quality: u16,
    corrupted: bool,
    part: u8,
}

struct SeenBuff<'a> {
    index: usize,
    gem_idx: usize,
    group: &'a SkillGroup,
    gem: &'a Gem,
    supports: Vec<BuffLink<'a>>,
}

fn effective_buff_supports<'a>(
    group: &'a SkillGroup,
    rpn: Option<&GroupRpn<'a>>,
    buff_id: &str,
) -> Vec<BuffLink<'a>> {
    let mut links = Vec::new();
    for (index, link) in group.enabled(true).enumerate() {
        if let Some(rpn) = rpn
            && let Some(support) = rpn.link_to_valid[index]
            && rpn.claimed_only_by_sibling(buff_id, support)
        {
            continue;
        }
        links.push(BuffLink {
            id: &link.skill_id,
            level: link.level,
            quality: link.quality,
            corrupted: link.corrupted,
            part: link.stat_set_index,
        });
    }
    links.sort_unstable();
    links
}

impl SeenBuff<'_> {
    fn check_duplicate(&self, first: &Self, build: &mut BuildSpec) {
        if same_active_gem_props(first.gem, self.gem) && first.supports == self.supports {
            return;
        }
        let id = &self.gem.skill_id;
        build.import_unsupported.log(
            format!(
                "duplicate_buff:{id}:{} vs {}",
                first.describe(),
                self.describe()
            ),
            id,
            f64::from(self.gem.level),
            "conflicting_duplicate_buff",
        );
    }

    fn describe(&self) -> String {
        let Self {
            index,
            gem_idx: _,
            group,
            gem,
            supports: sups,
        } = self;
        let (level, quality, corrupted) = (gem.level, gem.quality, gem.corrupted);
        let slot = group.slot.as_deref().filter(|s| !s.is_empty());
        let src = group.source.as_deref().filter(|s| !s.is_empty());
        let origin = match (slot, src) {
            (Some(sl), Some(sr)) => format!("{sl}({sr})"),
            (Some(sl), None) => sl.to_owned(),
            (None, Some(sr)) => sr.to_owned(),
            (None, None) => "socket".to_owned(),
        };
        let corrupt_tag = if corrupted { " corrupted" } else { "" };
        let sup_tag = if sups.is_empty() {
            "none".to_owned()
        } else {
            sups.iter()
                .map(|link| {
                    let BuffLink {
                        id,
                        level,
                        quality,
                        corrupted,
                        part,
                    } = *link;
                    if (level, quality, corrupted, part) == (1, 0, false, 0) {
                        id.to_owned()
                    } else {
                        format!("{id}(lv={level} q={quality} corrupted={corrupted} part={part})")
                    }
                })
                .collect::<Vec<_>>()
                .join("+")
        };
        format!(
            "#{}[{origin} lv={level} q={quality}{corrupt_tag} sup={sup_tag}]",
            index.saturating_add(1)
        )
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BuffRegistration {
    Registered,
    Standalone,
    Skipped,
}

fn group_has_secondary_effect(pack: Option<&GamePack>, group: &SkillGroup) -> bool {
    let mut active = group.enabled(false).filter(|g| !g.skill_id.is_empty());
    let Some(gem) = active.next() else {
        return false;
    };
    active.next().is_none()
        && pack.is_some_and(|p| {
            p.primary_skill_set(&gem.skill_id)
                .and_then(|set| p.secondary_effect(set))
                .is_some()
        })
}

/// True when `cand` is an unlinked item-granted stub (`source: Item:...`, no effective supports)
/// dominated or matched on every gem property by `other` for the same persistent buff skill.
fn is_dominated_item_stub(cand: &SeenBuff<'_>, other: &SeenBuff<'_>) -> bool {
    cand.group
        .source
        .as_deref()
        .is_some_and(|s| s.starts_with("Item:"))
        && cand.supports.is_empty()
        && other.gem.level >= cand.gem.level
        && other.gem.quality >= cand.gem.quality
        && (!cand.gem.corrupted || other.gem.corrupted)
        && (cand.gem.stat_set_index == 0 || other.gem.stat_set_index == cand.gem.stat_set_index)
        && (cand.gem.skill_minion.is_none() || cand.gem.skill_minion == other.gem.skill_minion)
        && (cand.gem.skill_minion.is_none()
            || cand.gem.skill_minion_skill == other.gem.skill_minion_skill)
}

fn dominated_item_keys(
    entries: &[SeenBuff<'_>],
    selected: Option<usize>,
) -> BTreeSet<(usize, usize)> {
    let mut dominated = BTreeSet::new();
    if entries.len() < 2 {
        return dominated;
    }
    for cand in entries {
        if selected == Some(cand.index) {
            continue;
        }
        let cand_key = (cand.index, cand.gem_idx);
        let is_dom = entries.iter().any(|other| {
            let other_key = (other.index, other.gem_idx);
            other_key != cand_key
                && is_dominated_item_stub(cand, other)
                && !(is_dominated_item_stub(other, cand) && other_key > cand_key)
        });
        if is_dom {
            dominated.insert(cand_key);
        }
    }
    dominated
}

fn find_dominated_item_buffs<'a>(
    groups: &'a [SkillGroup],
    rpns: &[(usize, Option<GroupRpn<'a>>)],
    pack: Option<&GamePack>,
    meta_links: &BTreeMap<String, (String, u16)>,
    selected: Option<usize>,
    in_demon_form: bool,
) -> BTreeSet<(usize, usize)> {
    let mut by_pool = BTreeMap::<(bool, &'a str), Vec<SeenBuff<'a>>>::new();
    for (i, rpn) in rpns {
        let group = &groups[*i];
        let secondary = group_has_secondary_effect(pack, group);
        let mut skip: Option<&str> = None;
        if selected == Some(*i) {
            let Some((gem, _, granted)) = group.main(pack) else {
                continue;
            };
            if granted.is_none() {
                let in_meta_host_group = rpn.as_ref().is_some_and(|r| {
                    meta_links
                        .get(&gem.skill_id)
                        .is_some_and(|(h, _)| r.active_ids.first() == Some(&h.as_str()))
                });
                let projects_buff = pack
                    .and_then(|p| p.primary_skill_set(&gem.skill_id))
                    .is_some_and(crate::resolve::projects_buff);
                if !projects_buff && !in_meta_host_group {
                    skip = Some(gem.skill_id.as_str());
                }
            }
        }
        let first_active = group.enabled(false).find(|g| !g.skill_id.is_empty());
        for (gem_idx, gem) in group.gems.iter().enumerate() {
            if !gem.enabled || gem.is_support || gem.skill_id.is_empty() {
                continue;
            }
            let id = gem.skill_id.as_str();
            if skip == Some(id) && !secondary {
                continue;
            }
            if matches!(id, "ThornsPlayer" | "EnemyExplode") {
                continue;
            }
            let Some(set) = pack.and_then(|p| p.primary_skill_set(id)) else {
                continue;
            };
            let level = pack.and_then(|p| p.find_skill_level(id, 0, gem.level));
            if !(secondary || set.is_buff(level, in_demon_form)) {
                continue;
            }
            let is_standalone = if let Some((host, _)) = meta_links.get(id)
                && first_active.is_none_or(|g| g.skill_id != *host)
            {
                if !pack
                    .and_then(|p| p.buff_set(id))
                    .is_some_and(|(_, ss)| crate::resolve::has_ci(&ss.skill_types, "Banner"))
                {
                    continue;
                }
                true
            } else {
                false
            };
            by_pool
                .entry((is_standalone, id))
                .or_default()
                .push(SeenBuff {
                    index: *i,
                    gem_idx,
                    group,
                    gem,
                    supports: effective_buff_supports(group, rpn.as_ref(), id),
                });
        }
    }
    let mut out = BTreeSet::new();
    for entries in by_pool.into_values() {
        out.extend(dominated_item_keys(&entries, selected));
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn collect_group_buffs<'a>(
    b: &mut BuildSpec,
    pack: Option<&GamePack>,
    group_idx: usize,
    group: &'a SkillGroup,
    rpn: Option<&GroupRpn<'a>>,
    skip: Option<&String>,
    secondary: bool,
    in_demon_form: bool,
    owner: Option<&Gem>,
    dominated_item_buffs: &BTreeSet<(usize, usize)>,
    seen: &mut BTreeMap<&'a String, SeenBuff<'a>>,
    seen_standalone: &mut BTreeMap<&'a String, SeenBuff<'a>>,
) -> (Vec<&'a String>, bool) {
    let mut buffs = Vec::new();
    let mut owner_accepted = false;
    for (gem_idx, gem) in group.gems.iter().enumerate() {
        if !gem.enabled || gem.is_support || gem.skill_id.is_empty() {
            continue;
        }
        let id = &gem.skill_id;
        let is_owner = owner.is_some_and(|g| g.skill_id == *id);
        if skip == Some(id) && !secondary {
            owner_accepted |= is_owner;
            continue;
        }
        if matches!(id.as_str(), "ThornsPlayer" | "EnemyExplode") {
            continue;
        }
        if dominated_item_buffs.contains(&(group_idx, gem_idx)) {
            continue;
        }
        b.has_squire |= id == "SquireCompanionPlayer";
        let Some(set) = pack.and_then(|p| p.primary_skill_set(id)) else {
            let why = if pack.is_none() {
                "missing_game_pack"
            } else {
                "unknown_secondary_skill"
            };
            b.import_unsupported.log(
                format!("secondary_skill:{group_idx}:{id}"),
                id,
                f64::from(gem.level),
                why,
            );
            continue;
        };
        let level = pack.and_then(|p| p.find_skill_level(id, 0, gem.level));
        if secondary || set.is_buff(level, in_demon_form) {
            match register_group_buff(
                b,
                pack,
                (group_idx, gem_idx, group),
                rpn,
                gem,
                &mut buffs,
                seen,
                seen_standalone,
            ) {
                BuffRegistration::Registered => {}
                BuffRegistration::Standalone => {
                    owner_accepted |= is_owner;
                    continue;
                }
                BuffRegistration::Skipped => continue,
            }
        } else if !is_owner {
            continue;
        }
        owner_accepted |= is_owner;
        if gem.corrupted {
            b.corrupted_buffs.insert(id.clone());
        }
        if gem.quality > 0 {
            b.active_buff_qualities.push((id.clone(), gem.quality));
        }
    }
    (buffs, owner_accepted)
}

#[allow(clippy::too_many_arguments)]
fn register_group_buff<'a>(
    b: &mut BuildSpec,
    pack: Option<&GamePack>,
    (group_idx, gem_idx, group): (usize, usize, &'a SkillGroup),
    rpn: Option<&GroupRpn<'a>>,
    gem: &'a Gem,
    buffs: &mut Vec<&'a String>,
    seen: &mut BTreeMap<&'a String, SeenBuff<'a>>,
    seen_standalone: &mut BTreeMap<&'a String, SeenBuff<'a>>,
) -> BuffRegistration {
    let id = &gem.skill_id;
    let first_active = group.enabled(false).find(|g| !g.skill_id.is_empty());
    if let Some((host, _)) = b.meta_links.get(id)
        && first_active.is_none_or(|g| g.skill_id != *host)
    {
        // A standalone copy of an Enduring Legacy banner preserves its own gem stats and links.
        if pack
            .and_then(|p| p.buff_set(id))
            .is_some_and(|(_, ss)| crate::resolve::has_ci(&ss.skill_types, "Banner"))
        {
            return register_standalone_banner(
                b,
                (group_idx, gem_idx, group),
                rpn,
                gem,
                seen_standalone,
            );
        }
        return BuffRegistration::Skipped;
    }
    let current = SeenBuff {
        index: group_idx,
        gem_idx,
        group,
        gem,
        supports: effective_buff_supports(group, rpn, id),
    };
    if let Some(first) = seen.get(id) {
        current.check_duplicate(first, b);
        return BuffRegistration::Skipped;
    }
    buffs.push(id);
    seen.insert(id, current);
    b.active_buffs.push((id.clone(), gem.level));
    BuffRegistration::Registered
}

fn register_standalone_banner<'a>(
    b: &mut BuildSpec,
    (group_idx, gem_idx, group): (usize, usize, &'a SkillGroup),
    rpn: Option<&GroupRpn<'a>>,
    gem: &'a Gem,
    seen_standalone: &mut BTreeMap<&'a String, SeenBuff<'a>>,
) -> BuffRegistration {
    let id = &gem.skill_id;
    let current = SeenBuff {
        index: group_idx,
        gem_idx,
        group,
        gem,
        supports: effective_buff_supports(group, rpn, id),
    };
    if let Some(first) = seen_standalone.get(id) {
        current.check_duplicate(first, b);
        return BuffRegistration::Skipped;
    }
    seen_standalone.insert(id, current);
    let supports = rpn.map_or_else(
        || group.enabled(true).map(|g| g.skill_id.clone()).collect(),
        |rpn| {
            rpn.valid_sups
                .iter()
                .enumerate()
                .filter(|&(si, _)| !rpn.claimed_only_by_sibling(id, si))
                .map(|(_, (sid, _))| (*sid).clone())
                .collect()
        },
    );
    b.standalone_banners.insert(
        id.clone(),
        crate::StandaloneBanner::new(gem.level, gem.quality, gem.corrupted, supports),
    );
    BuffRegistration::Standalone
}

fn single_support_stat<'a>(
    pack: &GamePack,
    sup_set: &'a crate::SkillStatSetRecord,
) -> Option<&'a str> {
    if !sup_set.implicit_stats.is_empty()
        || !sup_set.additional_granted_effects.is_empty()
        || pack
            .skill_level_slice(&sup_set.effect_id, 0)
            .first()
            .is_some_and(|lv| !lv.level_stats.is_empty())
    {
        return None;
    }
    let [(id, val)] = sup_set.constant_stats.as_slice() else {
        return None;
    };
    (*val != 0.).then_some(id.as_str())
}

fn semantic_support_applies(
    pack: &GamePack,
    actor_set: &crate::SkillStatSetRecord,
    types: &[String],
    sup_set: &crate::SkillStatSetRecord,
) -> bool {
    const MOVE_SLOW: &str = "active_skill_base_slow_debuff_movement_speed_+%_final";
    const SLOW: &str = "base_skill_debuff_action_speed_+%_final_to_inflict";
    let has = |ty: &str| crate::resolve::has_ci(types, ty);
    match single_support_stat(pack, sup_set) {
        Some("base_debuff_slow_magnitude_+%") => {
            has("Hit")
                || has("DamageOverTime")
                || actor_set.constant(MOVE_SLOW) < 0.
                || pack
                    .skill_level_slice(&actor_set.effect_id, 0)
                    .first()
                    .is_some_and(|lv| lv.level_stats.iter().any(|(id, _)| id == SLOW))
        }
        Some("exposure_effect_+%") => {
            has("Hit")
                || actor_set.target_effect() == Some(pobr_data_model::skills::FROST_BOMB)
                || has("Banner")
        }
        Some("curse_effect_+%") => has("AppliesCurse"),
        _ => true,
    }
}

fn mark_rpn_claims(
    pack: &GamePack,
    ok: &mut [bool],
    sup_sets: &[&crate::SkillStatSetRecord],
    actor_set: &crate::SkillStatSetRecord,
    types: &[String],
    (matched, conflict): (&[bool], &[bool]),
    multi: bool,
) {
    for (i, (&m, &c)) in matched.iter().zip(conflict).enumerate() {
        if (m || c) && (!multi || semantic_support_applies(pack, actor_set, types, sup_sets[i])) {
            ok[i] = true;
        }
    }
}

fn merge_rpn_set(
    pack: &GamePack,
    ok: &mut [bool],
    sup_sets: &[&crate::SkillStatSetRecord],
    set: &crate::SkillStatSetRecord,
    multi: bool,
) {
    if !set.skill_types.is_empty() {
        let (pm, pc) = crate::resolve::eval_actor_rpn(&set.skill_types, sup_sets, false);
        mark_rpn_claims(pack, ok, sup_sets, set, &set.skill_types, (&pm, &pc), multi);
    }
    if !set.minion_skill_types.is_empty() {
        let minion_types =
            crate::resolve::minion_rpn_types(&set.skill_types, &set.minion_skill_types);
        let (mm, mc) = crate::resolve::eval_actor_rpn(&minion_types, sup_sets, true);
        mark_rpn_claims(pack, ok, sup_sets, set, &minion_types, (&mm, &mc), multi);
    }
}

fn merge_rpn_set_and_grants(
    pack: &GamePack,
    ok: &mut [bool],
    sup_sets: &[&crate::SkillStatSetRecord],
    set: &crate::SkillStatSetRecord,
    multi: bool,
    delivery: crate::resolve::gems::Delivery<'_>,
) {
    crate::resolve::gems::expand_grant_closure_with(
        pack,
        set,
        sup_sets,
        delivery,
        |actor_set, types, matched, conflict| {
            mark_rpn_claims(
                pack,
                ok,
                sup_sets,
                actor_set,
                types,
                (matched, conflict),
                multi,
            );
        },
    );
}

fn filter_active_ids<'a>(ids: impl IntoIterator<Item = &'a str>) -> Vec<&'a str> {
    ids.into_iter()
        .filter(|id| !id.is_empty() && !matches!(*id, "ThornsPlayer" | "EnemyExplode"))
        .collect()
}

fn actor_rpn_claims(
    pack: &GamePack,
    meta_links: &BTreeMap<String, (String, u16)>,
    group_actives: &[&str],
    act_id: &str,
    socket_id: &str,
    sup_sets: &[&crate::SkillStatSetRecord],
) -> Vec<bool> {
    let mut ok = vec![false; sup_sets.len()];
    let Some(primary) = pack.primary_skill_set(act_id) else {
        return ok;
    };
    let multi = group_actives.len() > 1;
    let delivery = pack.primary_skill_set(socket_id).map_or_default(|socket| {
        crate::resolve::gems::Delivery::for_child(pack, group_actives.first().copied(), socket)
    });
    merge_rpn_set_and_grants(pack, &mut ok, sup_sets, primary, multi, delivery);
    if let Some((_, ss)) = pack.buff_set(act_id)
        && ss.effect_id != primary.effect_id
    {
        merge_rpn_set_and_grants(pack, &mut ok, sup_sets, ss, multi, delivery);
    }
    if let Some((host, _)) = meta_links.get(act_id)
        && group_actives.first() == Some(&host.as_str())
        && let Some(h) = pack.primary_skill_set(host)
    {
        merge_rpn_set(pack, &mut ok, sup_sets, h, multi);
    }
    ok
}

struct GroupRpn<'a> {
    active_ids: Vec<&'a str>,
    valid_sups: Vec<(&'a String, &'a crate::SkillStatSetRecord)>,
    link_to_valid: Vec<Option<usize>>,
    multi_rpn: Option<BTreeMap<&'a str, Vec<bool>>>,
}

impl<'a> GroupRpn<'a> {
    fn from_parts(
        pack: &'a GamePack,
        meta_links: &BTreeMap<String, (String, u16)>,
        active_ids: Vec<&'a str>,
        support_ids: impl IntoIterator<Item = &'a String>,
    ) -> Self {
        let mut valid_sups = Vec::new();
        let mut link_to_valid = Vec::new();
        for sid in support_ids {
            if let Some(set) = pack.primary_skill_set(sid) {
                link_to_valid.push(Some(valid_sups.len()));
                valid_sups.push((sid, set));
            } else {
                link_to_valid.push(None);
            }
        }
        let multi_rpn = (active_ids.len() > 1 && !valid_sups.is_empty()).then(|| {
            let sup_sets: Vec<_> = valid_sups.iter().map(|(_, s)| *s).collect();
            active_ids
                .iter()
                .map(|&id| {
                    (
                        id,
                        actor_rpn_claims(pack, meta_links, &active_ids, id, id, &sup_sets),
                    )
                })
                .collect()
        });
        Self {
            active_ids,
            valid_sups,
            link_to_valid,
            multi_rpn,
        }
    }

    fn new(
        pack: &'a GamePack,
        meta_links: &BTreeMap<String, (String, u16)>,
        group: &'a SkillGroup,
    ) -> Self {
        let active_ids = filter_active_ids(group.enabled(false).map(|g| g.skill_id.as_str()));
        Self::from_parts(
            pack,
            meta_links,
            active_ids,
            group.enabled(true).map(|g| &g.skill_id),
        )
    }

    fn granted_claims(
        &self,
        pack: &GamePack,
        meta_links: &BTreeMap<String, (String, u16)>,
        gid: &str,
        socket_id: &str,
    ) -> Option<Vec<bool>> {
        self.multi_rpn.as_ref()?;
        let sup_sets: Vec<_> = self.valid_sups.iter().map(|(_, s)| *s).collect();
        Some(actor_rpn_claims(
            pack,
            meta_links,
            &self.active_ids,
            gid,
            socket_id,
            &sup_sets,
        ))
    }

    fn claims(&self, id: &str, sup_idx: usize) -> bool {
        self.multi_rpn
            .as_ref()
            .and_then(|rpn| rpn.get(id))
            .is_some_and(|v| v[sup_idx])
    }

    fn claimed_only_by_sibling(&self, actor_id: &str, sup_idx: usize) -> bool {
        self.multi_rpn.is_some()
            && !self.claims(actor_id, sup_idx)
            && self
                .active_ids
                .iter()
                .any(|&other| other != actor_id && self.claims(other, sup_idx))
    }

    fn claimed_by_meta_child(
        &self,
        meta_links: &BTreeMap<String, (String, u16)>,
        host_id: &str,
        sup_idx: usize,
    ) -> bool {
        self.multi_rpn.is_some()
            && self.active_ids.iter().any(|&other| {
                other != host_id
                    && meta_links.get(other).is_some_and(|(h, _)| h == host_id)
                    && self.claims(other, sup_idx)
            })
    }

    fn claimed_by_active_meta_child(
        &self,
        meta_links: &BTreeMap<String, (String, u16)>,
        host_id: &str,
        sup_idx: usize,
        active_buffs: &[(String, u16)],
    ) -> bool {
        self.multi_rpn.is_some()
            && self.active_ids.iter().any(|&other| {
                other != host_id
                    && meta_links.get(other).is_some_and(|(h, _)| h == host_id)
                    && active_buffs.iter().any(|(bf, _)| bf == other)
                    && self.claims(other, sup_idx)
            })
    }
}

fn skip_main_support(
    rpn: &GroupRpn<'_>,
    meta_links: &BTreeMap<String, (String, u16)>,
    main_id: &str,
    is_meta_host: bool,
    trigger_host: Option<&str>,
    granted_claims: Option<&[bool]>,
    sup_idx: usize,
) -> bool {
    if rpn.multi_rpn.is_none() {
        return false;
    }
    if is_meta_host && rpn.claimed_by_meta_child(meta_links, main_id, sup_idx) {
        return true;
    }
    let main_claims = rpn.claims(main_id, sup_idx)
        || granted_claims.is_some_and(|v| v[sup_idx])
        || trigger_host.is_some_and(|h| rpn.claims(h, sup_idx));
    !main_claims
        && rpn.active_ids.iter().any(|&other| {
            other != main_id && Some(other) != trigger_host && rpn.claims(other, sup_idx)
        })
}

fn normalize_buff_groups(
    build: &mut BuildSpec,
    pack: &GamePack,
    buff_groups: BTreeMap<String, Vec<String>>,
) {
    if buff_groups.is_empty() || build.active_buff_supports.is_empty() {
        return;
    }
    for (buff_id, actives) in buff_groups {
        let active_ids = filter_active_ids(actives.iter().map(String::as_str));
        if active_ids.len() <= 1 || !active_ids.contains(&buff_id.as_str()) {
            continue;
        }
        let sup_ids: Vec<String> = build
            .active_buff_supports
            .iter()
            .filter(|(bf, _)| bf == &buff_id)
            .map(|(_, s)| s.clone())
            .collect();
        if sup_ids.is_empty() {
            continue;
        }
        let rpn = GroupRpn::from_parts(pack, &build.meta_links, active_ids, &sup_ids);
        let mut idx = 0usize;
        build.active_buff_supports.retain(|(bf, _)| {
            if bf != &buff_id {
                return true;
            }
            let keep =
                !rpn.link_to_valid[idx].is_some_and(|si| rpn.claimed_only_by_sibling(&buff_id, si));
            idx += 1;
            keep
        });
    }
}

fn normalize_standalone_banners(build: &mut BuildSpec, pack: &GamePack) {
    let meta_links = &build.meta_links;
    for (banner_id, spec) in &mut build.standalone_banners {
        let actives = std::mem::take(&mut spec.group_actives);
        if actives.is_empty() || spec.supports.is_empty() {
            continue;
        }
        let active_ids = filter_active_ids(actives.iter().map(String::as_str));
        if active_ids.len() <= 1 || !active_ids.contains(&banner_id.as_str()) {
            continue;
        }
        let sup_ids = std::mem::take(&mut spec.supports);
        let rpn = GroupRpn::from_parts(pack, meta_links, active_ids, &sup_ids);
        spec.supports = sup_ids
            .iter()
            .enumerate()
            .filter(|&(idx, _)| {
                !rpn.link_to_valid[idx].is_some_and(|si| rpn.claimed_only_by_sibling(banner_id, si))
            })
            .map(|(_, s)| s.clone())
            .collect();
    }
}

#[allow(clippy::too_many_arguments)]
fn should_skip_group_support(
    build: &BuildSpec,
    rpn: &GroupRpn<'_>,
    target_id: &str,
    is_meta_host: bool,
    is_meta_child: bool,
    trigger_host: Option<&str>,
    granted_claims: Option<&[bool]>,
    link_idx: usize,
    sid: &str,
) -> bool {
    let already_routed = is_meta_child
        && build
            .active_buff_supports
            .iter()
            .any(|(bf, s)| bf == target_id && s == sid);
    rpn.link_to_valid[link_idx].is_some_and(|si| {
        already_routed
            || skip_main_support(
                rpn,
                &build.meta_links,
                target_id,
                is_meta_host,
                trigger_host,
                granted_claims,
                si,
            )
    })
}

fn normalize_linked_group(build: &mut BuildSpec, pack: &GamePack, actives: &[String]) {
    let Some((main_id, _)) = build.skill_level.as_ref() else {
        return;
    };
    if build.linked_supports.is_empty() || actives.len() <= 1 {
        return;
    }
    let active_ids = filter_active_ids(actives.iter().map(String::as_str));
    if active_ids.len() <= 1 {
        return;
    }
    let target_id = build.skill_parent.as_deref().unwrap_or(main_id.as_str());
    if !active_ids.contains(&target_id) {
        return;
    }
    let granted = build.skill_parent.as_deref().map(|_| main_id.as_str());
    let trigger_host = build.trigger_group.as_ref().map(|tg| tg.owner.0.as_str());
    if granted.is_some() && trigger_host.is_some() {
        return;
    }
    if let Some(host) = trigger_host {
        let valid_trigger =
            active_ids.contains(&host) && crate::resolve::gems::is_meta_trigger_host(pack, host);
        if !valid_trigger {
            return;
        }
    }
    if let Some(gid) = granted {
        let valid_grant = build.linked_supports.iter().any(|sid| {
            pack.primary_skill_set(sid).is_some_and(|s| {
                s.is_support && s.additional_granted_effects.iter().any(|g| g == gid)
            })
        });
        if !valid_grant {
            return;
        }
    }
    let rpn = GroupRpn::from_parts(pack, &build.meta_links, active_ids, &build.linked_supports);
    let is_meta_host = granted.is_none() && build.meta_links.values().any(|(h, _)| h == target_id);
    let is_meta_child = granted.is_none()
        && !build.is_detached_from_meta()
        && build
            .meta_links
            .get(target_id)
            .is_some_and(|(h, _)| rpn.active_ids.first() == Some(&h.as_str()));
    let granted_claims =
        granted.and_then(|gid| rpn.granted_claims(pack, &build.meta_links, gid, target_id));
    let mut kept = Vec::with_capacity(build.linked_supports.len());
    let mut removed = BTreeSet::new();
    for (link_idx, sid) in build.linked_supports.iter().enumerate() {
        let skip = should_skip_group_support(
            build,
            &rpn,
            target_id,
            is_meta_host,
            is_meta_child,
            trigger_host,
            granted_claims.as_deref(),
            link_idx,
            sid,
        );
        if skip {
            removed.insert(sid.clone());
        } else {
            kept.push(sid.clone());
        }
    }
    build.linked_supports = kept;
    if !removed.is_empty() {
        build
            .linked_support_levels
            .retain(|(s, _)| !removed.contains(s) || build.linked_supports.contains(s));
    }
}

fn attach_group_buff_supports(
    b: &mut BuildSpec,
    group_idx: usize,
    group: &SkillGroup,
    buffs: &[&String],
    rpn: &GroupRpn<'_>,
    log_unknown: bool,
) {
    if log_unknown {
        for (si, link) in group.enabled(true).enumerate() {
            if rpn.link_to_valid[si].is_none() {
                b.import_unsupported.log0(
                    format!("secondary_support:{group_idx}:{si}:{}", link.skill_id),
                    &link.skill_id,
                    "unknown_linked_support",
                );
            }
        }
    }
    for (si, (id, _)) in rpn.valid_sups.iter().enumerate() {
        for &bf in buffs {
            if rpn.claimed_only_by_sibling(bf, si) {
                continue;
            }
            b.active_buff_supports.push((bf.clone(), (*id).clone()));
        }
    }
}
