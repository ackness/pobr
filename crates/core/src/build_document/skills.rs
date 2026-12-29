//! Project enabled groups once. Importers only decode their file format and select a preferred group.
use super::{BuildMeta, Gem, SkillGroup};
use crate::resolve::UnsupLog;
use crate::{BuildSpec, ConditionKey, GamePack};
use std::collections::BTreeMap;

impl SkillGroup {
    pub(crate) fn active_on(&self, ws: usize) -> bool {
        self.enabled && self.sets.is_none_or(|s| s[ws])
    }

    fn enabled(&self, support: bool) -> impl Iterator<Item = &Gem> {
        self.gems
            .iter()
            .filter(move |g| g.enabled && g.is_support == support)
    }

    // PoB numbers effects granted by supports after the active gems.
    pub(super) fn granted<'a>(
        &'a self,
        pack: Option<&'a GamePack>,
    ) -> impl Iterator<Item = &'a String> {
        self.enabled(true)
            .filter_map(move |s| pack?.primary_skill_set(&s.skill_id))
            .flat_map(|s| &s.additional_granted_effects)
    }

    fn main<'a>(&'a self, pack: Option<&'a GamePack>) -> Option<(&'a Gem, Option<&'a String>)> {
        let i = self.main_active_skill.checked_sub(1)?;
        if let Some(gem) = self.enabled(false).nth(i) {
            return Some((gem, None));
        }
        let id = self.granted(pack).nth(i - self.enabled(false).count())?;
        Some((self.enabled(false).next()?, Some(id)))
    }

    fn normalize_selection(&mut self) {
        if self
            .enabled(false)
            .nth(self.main_active_skill.saturating_sub(1))
            .is_some_and(|g| g.skill_id.starts_with("Meta"))
            && self.main_active_skill > 0
        {
            let other = self
                .enabled(false)
                .position(|g| !g.skill_id.starts_with("Meta") && !g.skill_id.is_empty());
            if let Some(i) = other {
                self.main_active_skill = i + 1;
            }
        }
    }
}

impl BuildSpec {
    pub(crate) fn tree_skill<'a>(
        &self,
        pack: &'a GamePack,
        node: u32,
    ) -> Option<&'a (String, Option<String>)> {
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

    pub(crate) fn remove_buff(&mut self, id: &str) {
        self.meta_links.remove(id);
        self.active_buffs.retain(|(s, _)| s != id);
        self.active_buff_qualities.retain(|(s, _)| s != id);
        self.active_buff_supports.retain(|(s, _)| s != id);
        self.life_reserved_groups.retain(|(s, ..)| s != id);
        self.corrupted_buffs.remove(id);
    }
}

impl BuildMeta {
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
            g.normalize_selection();
            if let Some(node) = g.source.as_deref().and_then(|s| s.strip_prefix("Tree:"))
                && let Some(gem) = g.gems.first_mut()
                && !gem.is_support
            {
                let Ok(node) = node.parse() else {
                    b.import_unsupported
                        .log0(&g.id, &gem.skill_id, "invalid_skill_grant");
                    continue;
                };
                if let Some(pack) = pack
                    && let Some((id, alias)) = b.tree_skill(pack, node)
                    && alias.as_ref() == Some(&gem.skill_id)
                {
                    gem.skill_id.clone_from(id);
                    gem.resolve(pack);
                }
                b.skill_nodes.insert(gem.skill_id.clone(), node);
            }
        }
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
        for (_, group) in enabled() {
            let mut active = group.enabled(false);
            if let Some(host) = active.next()
                && let Some(pack) = pack
            {
                for gem in active {
                    if crate::resolve::is_meta_aura_link(pack, &host.skill_id, &gem.skill_id) {
                        b.meta_links
                            .insert(gem.skill_id.clone(), (host.skill_id.clone(), host.level));
                    }
                }
            }
        }
        let mut seen = BTreeMap::<_, (_, &SkillGroup)>::new();
        let mut main_name = String::new();
        for (i, group) in enabled() {
            b.socketed_supports
                .extend(group.enabled(true).map(|g| g.skill_id.clone()));
            let mut skip = None;
            if selected == Some(i) {
                let Some((gem, granted)) = group.main(pack) else {
                    if group.main_active_skill > 0 {
                        issues.log0(
                            format!("skill_main:{i}"),
                            group.main_active_skill.to_string(),
                            "invalid_main_active_skill",
                        );
                    }
                    continue;
                };
                main_name.clone_from(granted.unwrap_or(&gem.name_spec));
                b.skill_parent = granted.map(|_| gem.skill_id.clone());
                let id = granted.unwrap_or(&gem.skill_id);
                if !id.is_empty() {
                    b.has_squire |= id == "SquireCompanionPlayer";
                    b.skill_level = Some((id.clone(), gem.level));
                }
                b.skill_corrupted = gem.corrupted;
                if granted.is_none() {
                    let mut active = group.enabled(false);
                    if let Some(host) = active.next()
                        && group.main_active_skill > 1
                        && pack
                            .and_then(|p| p.primary_skill_set(&host.skill_id))
                            .is_some_and(|s| {
                                crate::resolve::has_ci(&s.skill_types, "TriggersOtherSkill")
                            })
                    {
                        let pair = |g: &Gem| (g.skill_id.clone(), g.level);
                        b.trigger_group = Some(crate::TriggerGroup {
                            owner: pair(host),
                            quality: host.quality,
                            others: active
                                .enumerate()
                                .filter(|(i, _)| i + 2 != group.main_active_skill)
                                .map(|(_, g)| pair(g))
                                .collect(),
                        });
                    }
                    if !pack
                        .and_then(|p| p.primary_skill_set(id))
                        .is_some_and(crate::SkillStatSetRecord::projects_buff)
                    {
                        skip = Some(id);
                    }
                    b.skill_quality = gem.quality;
                    b.skill_set_index = gem.stat_set_index;
                    b.active_minion = gem
                        .skill_minion
                        .clone()
                        .map(|m| (m, gem.level, gem.skill_minion_skill.unwrap_or(1)));
                }
                for link in group.enabled(true) {
                    b.linked_supports.push(link.skill_id.clone());
                    b.linked_support_levels
                        .push((link.skill_id.clone(), link.level));
                }
            }

            // A meta gem can own a reservation even when its socketed curses own the buffs.
            let active = || group.enabled(false).filter(|g| !g.skill_id.is_empty());
            if group.source.as_deref().is_none_or(str::is_empty) {
                b.socketed_skills
                    .extend(active().map(|g| g.skill_id.clone()));
            }
            let owner = active().next().filter(|_| {
                group.enabled(true).any(|s| {
                    pack.and_then(|p| p.primary_skill_set(&s.skill_id))
                        .is_some_and(|s| s.life_reservation_per_spirit() > 0.)
                })
            });
            if let Some(gem) = owner {
                let others = group
                    .enabled(true)
                    .chain(active().skip(1))
                    .map(|g| g.skill_id.clone())
                    .collect();
                b.life_reserved_groups
                    .push((gem.skill_id.clone(), gem.level, others));
            }

            // A socketed skill replaces a meta gem's default secondary effect.
            let secondary = active().nth(1).is_none()
                && active().next().is_some_and(|gem| {
                    pack.is_some_and(|p| {
                        p.primary_skill_set(&gem.skill_id)
                            .and_then(|set| p.secondary_effect(set))
                            .is_some()
                    })
                });
            let mut buffs = Vec::new();
            for gem in active() {
                let id = &gem.skill_id;
                if skip == Some(id) && !secondary
                    || matches!(id.as_str(), "ThornsPlayer" | "EnemyExplode")
                {
                    continue;
                }
                b.has_squire |= id == "SquireCompanionPlayer";
                let Some(set) = pack.and_then(|p| p.primary_skill_set(id)) else {
                    let why = if pack.is_none() {
                        "missing_game_pack"
                    } else {
                        "unknown_secondary_skill"
                    };
                    issues.log(
                        format!("secondary_skill:{i}:{id}"),
                        id,
                        f64::from(gem.level),
                        why,
                    );
                    continue;
                };
                let level = pack.and_then(|p| p.find_skill_level(id, 0, gem.level));
                if secondary || set.is_buff(level, in_demon_form) {
                    if let Some((host, _)) = b.meta_links.get(id)
                        && active().next().is_none_or(|g| g.skill_id != *host)
                    {
                        continue;
                    }
                    let props = (gem.level, gem.quality, gem.corrupted);
                    if let Some(&(prev, other)) = seen.get(id) {
                        if prev != props || group.enabled(true).ne(other.enabled(true)) {
                            issues.log(
                                format!("duplicate_buff:{i}:{id}"),
                                id,
                                f64::from(gem.level),
                                "conflicting_duplicate_buff",
                            );
                        }
                        continue;
                    }
                    buffs.push(id);
                    seen.insert(id, (props, group));
                    b.active_buffs.push((id.clone(), gem.level));
                } else if owner.is_none_or(|g| g.skill_id != *id) {
                    continue;
                }
                if gem.corrupted {
                    b.corrupted_buffs.insert(id.clone());
                }
                if gem.quality > 0 {
                    b.active_buff_qualities.push((id.clone(), gem.quality));
                }
            }
            if (skip.is_none() || secondary)
                && let Some(p) = pack
            {
                let mut valid_sups = Vec::new();
                for (si, link) in group.enabled(true).enumerate() {
                    let id = &link.skill_id;
                    if let Some(set) = p.primary_skill_set(id) {
                        valid_sups.push((id, set));
                    } else {
                        issues.log0(
                            format!("secondary_support:{i}:{si}:{id}"),
                            id,
                            "unknown_linked_support",
                        );
                    }
                }
                let sup_sets: Vec<_> = valid_sups.iter().map(|(_, s)| *s).collect();
                let active_ids: Vec<&str> = active()
                    .map(|g| g.skill_id.as_str())
                    .filter(|&id| !matches!(id, "ThornsPlayer" | "EnemyExplode"))
                    .collect();
                let rpn_for = |act_id: &str| -> Vec<bool> {
                    use crate::resolve::{eval_actor_rpn, minion_rpn_types, single_grant};
                    let mut ok = vec![false; sup_sets.len()];
                    let mut merge = |types: &[String], is_minion: bool| {
                        for (dst, m) in ok
                            .iter_mut()
                            .zip(eval_actor_rpn(types, &sup_sets, is_minion).0)
                        {
                            *dst |= m;
                        }
                    };
                    if let Some(set) = p.primary_skill_set(act_id) {
                        merge(&set.skill_types, false);
                        if !set.minion_skill_types.is_empty() {
                            merge(
                                &minion_rpn_types(&set.skill_types, &set.minion_skill_types),
                                true,
                            );
                        }
                    }
                    if let Some((owner, ss)) = p.buff_set(act_id) {
                        merge(&ss.skill_types, false);
                        if ss.pack_member.is_some() {
                            merge(
                                &minion_rpn_types(&ss.skill_types, &ss.minion_skill_types),
                                true,
                            );
                        }
                        if owner.effect_id != ss.effect_id && !ss.supported_mark() {
                            merge(&owner.skill_types, false);
                        }
                        if let Some(child) = single_grant(p, ss) {
                            merge(&child.skill_types, false);
                        }
                    }
                    if let Some((host, _)) = b.meta_links.get(act_id)
                        && let Some(h) = p.primary_skill_set(host)
                    {
                        merge(&h.skill_types, false);
                    }
                    ok
                };
                let multi_rpn: Option<BTreeMap<&str, Vec<bool>>> = (active_ids.len() > 1)
                    .then(|| active_ids.iter().map(|&id| (id, rpn_for(id))).collect());
                for (si, (id, _)) in valid_sups.into_iter().enumerate() {
                    for &bf in &buffs {
                        if let Some(rpn) = &multi_rpn
                            && !rpn.get(bf.as_str()).is_some_and(|v| v[si])
                            && active_ids
                                .iter()
                                .any(|&other| other != bf && rpn.get(other).is_some_and(|v| v[si]))
                        {
                            continue;
                        }
                        b.active_buff_supports.push((bf.clone(), id.clone()));
                    }
                }
            }
        }
        (main_name, ws)
    }
}
