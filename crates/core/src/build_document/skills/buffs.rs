//! Project enabled buffs, keeping standalone banners and item-granted copies distinct.
use super::{
    BuffSelection, Gem, GroupRpn, SkillGroup, multi_active_group, project_main_group,
    same_active_gem_props,
};
use crate::resolve::UnsupLog;
use crate::{BuildSpec, GamePack};
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn project<'a>(
    b: &mut BuildSpec,
    pack: Option<&'a GamePack>,
    enabled: impl Iterator<Item = (usize, &'a SkillGroup)>,
    selected: Option<usize>,
    in_demon_form: bool,
) -> String {
    let mut main_name = String::new();
    let mut active_groups = Vec::new();
    for (index, group) in enabled {
        b.socketed_supports
            .extend(group.enabled(true).map(|g| g.skill_id.clone()));
        let rpn = pack.map(|p| GroupRpn::new(p, &b.meta_links, group));
        let selection = if selected == Some(index) {
            project_main_group(b, pack, group, rpn.as_ref(), &mut main_name)
        } else {
            BuffSelection::All
        };
        active_groups.push(ActiveGroup {
            index,
            group,
            rpn,
            selection,
            secondary: group_has_secondary_effect(pack, group),
        });
    }
    let dominated = find_dominated_item_buffs(b, &active_groups, pack, selected, in_demon_form);
    let mut seen = BTreeMap::new();
    for active_group in active_groups {
        let group = active_group.group;
        let index = active_group.index;
        if matches!(active_group.selection, BuffSelection::InvalidMain) {
            // Keep invalid selections in group order alongside secondary skill issues.
            if group.main_active_skill > 0 {
                b.import_unsupported.log0(
                    format!("skill_main:{index}"),
                    group.main_active_skill.to_string(),
                    "invalid_main_active_skill",
                );
            }
            continue;
        }
        // A meta gem can own a reservation even when its socketed curses own the buffs.
        let active = || group.enabled(false).filter(|g| !g.skill_id.is_empty());
        if group.source.as_deref().is_none_or(str::is_empty) {
            b.socketed_skills
                .extend(active().map(|g| g.skill_id.clone()));
        }
        let reservation = pack.and_then(|p| group.life_reservation(p));
        let owner = reservation.as_ref().and_then(|_| active().next());

        let (buffs, owner_accepted) =
            active_group.collect_buffs(b, pack, in_demon_form, owner, &dominated, &mut seen);
        if owner_accepted && let Some(reservation) = reservation {
            b.life_reserved_groups.push(reservation);
        }
        if (active_group.skipped_skill().is_none() || !buffs.is_empty())
            && let Some(rpn) = &active_group.rpn
        {
            attach_group_buff_supports(b, index, group, &buffs, rpn, selected != Some(index));
        }
    }
    main_name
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

impl<'a> SeenBuff<'a> {
    fn new(index: usize, group: &'a SkillGroup, gem_idx: usize, rpn: &GroupRpn<'_>) -> Self {
        let gem = &group.gems[gem_idx];
        let mut supports: Vec<_> = group
            .enabled(true)
            .enumerate()
            .filter(|(index, _)| rpn.keeps_buff_link(&gem.skill_id, *index))
            .map(|(_, link)| BuffLink {
                id: &link.skill_id,
                level: link.level,
                quality: link.quality,
                corrupted: link.corrupted,
                part: link.stat_set_index,
            })
            .collect();
        supports.sort_unstable();
        Self {
            index,
            gem_idx,
            group,
            gem,
            supports,
        }
    }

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

// A standalone Enduring Legacy banner keeps its own gem stats and links.
// Other manual copies of effects owned by a meta skill are suppressed.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum BuffPool<'a> {
    Active(&'a str),
    Standalone(&'a str),
}

enum GroupEffect<'a, 'r> {
    Missing(&'static str),
    ReservationOnly,
    Suppressed,
    Buff(BuffPool<'a>, &'r GroupRpn<'a>),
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
    cand.group.granted_by_item()
        && cand.supports.is_empty()
        && other.gem.level >= cand.gem.level
        && other.gem.quality >= cand.gem.quality
        && (!cand.gem.corrupted || other.gem.corrupted)
        && (cand.gem.stat_set_index == 0 || other.gem.stat_set_index == cand.gem.stat_set_index)
        && (cand.gem.skill_minion.is_none()
            || (cand.gem.skill_minion == other.gem.skill_minion
                && cand.gem.skill_minion_skill == other.gem.skill_minion_skill))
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

struct ActiveGroup<'a> {
    index: usize,
    group: &'a SkillGroup,
    rpn: Option<GroupRpn<'a>>,
    selection: BuffSelection<'a>,
    secondary: bool,
}

impl<'a> ActiveGroup<'a> {
    fn gems(&self) -> impl Iterator<Item = (usize, &'a Gem)> {
        self.group
            .gems
            .iter()
            .enumerate()
            .filter(|(_, g)| g.enabled && !g.is_support && !g.skill_id.is_empty())
    }

    fn skipped_skill(&self) -> Option<&str> {
        match self.selection {
            BuffSelection::ExcludeMain(id) if !self.secondary => Some(id),
            _ => None,
        }
    }

    fn effect(
        &self,
        build: &BuildSpec,
        pack: Option<&GamePack>,
        gem: &'a Gem,
        in_demon_form: bool,
    ) -> GroupEffect<'a, '_> {
        let id = gem.skill_id.as_str();
        if matches!(id, "ThornsPlayer" | "EnemyExplode") {
            return GroupEffect::Suppressed;
        }
        let (Some(pack), Some(rpn)) = (pack, &self.rpn) else {
            return GroupEffect::Missing("missing_game_pack");
        };
        let Some(set) = pack.primary_skill_set(id) else {
            return GroupEffect::Missing("unknown_secondary_skill");
        };
        if !self.secondary && !set.is_buff(pack.find_skill_level(id, 0, gem.level), in_demon_form) {
            return GroupEffect::ReservationOnly;
        }
        if let Some((host, _)) = build.meta_links.get(id)
            && self
                .group
                .enabled(false)
                .find(|g| !g.skill_id.is_empty())
                .is_none_or(|g| g.skill_id != *host)
        {
            if pack
                .buff_set(id)
                .is_some_and(|(_, set)| crate::resolve::has_ci(&set.skill_types, "Banner"))
            {
                return GroupEffect::Buff(BuffPool::Standalone(id), rpn);
            }
            return GroupEffect::Suppressed;
        }
        GroupEffect::Buff(BuffPool::Active(id), rpn)
    }

    fn collect_buffs(
        &self,
        b: &mut BuildSpec,
        pack: Option<&GamePack>,
        in_demon_form: bool,
        owner: Option<&Gem>,
        dominated: &BTreeSet<(usize, usize)>,
        seen: &mut BTreeMap<BuffPool<'a>, SeenBuff<'a>>,
    ) -> (Vec<&'a String>, bool) {
        let mut buffs = Vec::new();
        let mut owner_accepted = false;
        for (gem_idx, gem) in self.gems() {
            let id = &gem.skill_id;
            let is_owner = owner.is_some_and(|g| g.skill_id == *id);
            if self.skipped_skill() == Some(id) {
                owner_accepted |= is_owner;
                continue;
            }
            if dominated.contains(&(self.index, gem_idx)) {
                continue;
            }
            b.has_squire |= id == "SquireCompanionPlayer";
            match self.effect(b, pack, gem, in_demon_form) {
                GroupEffect::Missing(why) => {
                    b.import_unsupported.log(
                        format!("secondary_skill:{}:{id}", self.index),
                        id,
                        f64::from(gem.level),
                        why,
                    );
                    continue;
                }
                GroupEffect::Suppressed => continue,
                GroupEffect::ReservationOnly if !is_owner => continue,
                GroupEffect::ReservationOnly => {}
                GroupEffect::Buff(pool, rpn) => {
                    let current = SeenBuff::new(self.index, self.group, gem_idx, rpn);
                    if let Some(first) = seen.get(&pool) {
                        current.check_duplicate(first, b);
                        continue;
                    }
                    seen.insert(pool, current);
                    if matches!(pool, BuffPool::Standalone(_)) {
                        b.standalone_banners
                            .insert(id.clone(), rpn.standalone_banner(gem));
                        owner_accepted |= is_owner;
                        continue;
                    }
                    buffs.push(id);
                    b.active_buffs.push((id.clone(), gem.level));
                }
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
}

fn find_dominated_item_buffs<'a>(
    build: &BuildSpec,
    groups: &[ActiveGroup<'a>],
    pack: Option<&GamePack>,
    selected: Option<usize>,
    in_demon_form: bool,
) -> BTreeSet<(usize, usize)> {
    if !groups.iter().any(|g| g.group.granted_by_item()) {
        return BTreeSet::new();
    }
    let mut by_pool = BTreeMap::<_, Vec<SeenBuff<'a>>>::new();
    for active in groups {
        if matches!(active.selection, BuffSelection::InvalidMain) {
            continue;
        }
        for (gem_idx, gem) in active.gems() {
            if active.skipped_skill() != Some(&gem.skill_id)
                && let GroupEffect::Buff(pool, rpn) = active.effect(build, pack, gem, in_demon_form)
            {
                by_pool.entry(pool).or_default().push(SeenBuff::new(
                    active.index,
                    active.group,
                    gem_idx,
                    rpn,
                ));
            }
        }
    }
    by_pool
        .into_values()
        .flat_map(|entries| dominated_item_keys(&entries, selected))
        .collect()
}

impl GroupRpn<'_> {
    fn standalone_banner(&self, gem: &Gem) -> crate::StandaloneBanner {
        let supports = self
            .valid_sups
            .iter()
            .enumerate()
            .filter(|&(si, _)| !self.claimed_only_by_sibling(&gem.skill_id, si))
            .map(|(_, (sid, _))| (*sid).clone())
            .collect();
        crate::StandaloneBanner::new(gem.level, gem.quality, gem.corrupted, supports)
    }

    fn keeps_buff_link(&self, id: &str, index: usize) -> bool {
        self.link_to_valid[index].is_none_or(|si| !self.claimed_only_by_sibling(id, si))
    }
}

impl BuildSpec {
    /// Filter multi-active buff-group supports using Core `GroupRpn` and clear the hint.
    pub(crate) fn normalize_buff_group_links(&mut self, pack: &GamePack) {
        for (id, groups) in std::mem::take(&mut self.duplicate_buff_groups) {
            if !self.active_buffs.iter().any(|(buff, _)| *buff == id) {
                continue;
            }
            let mut entries = Vec::new();
            for (index, group) in &groups {
                let rpn = GroupRpn::new(pack, &self.meta_links, group);
                let before = entries.len();
                for (gem_idx, gem) in group.gems.iter().enumerate() {
                    if gem.enabled && !gem.is_support && gem.skill_id == id {
                        entries.push(SeenBuff::new(*index as usize, group, gem_idx, &rpn));
                    }
                }
                if entries.len() == before {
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
        let Some(active_ids) = multi_active_group(&actives, &buff_id) else {
            continue;
        };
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
            let keep = rpn.keeps_buff_link(&buff_id, idx);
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
        let Some(active_ids) = multi_active_group(&actives, banner_id) else {
            continue;
        };
        let sup_ids = std::mem::take(&mut spec.supports);
        let rpn = GroupRpn::from_parts(pack, meta_links, active_ids, &sup_ids);
        spec.supports = sup_ids
            .iter()
            .enumerate()
            .filter(|&(idx, _)| rpn.keeps_buff_link(banner_id, idx))
            .map(|(_, s)| s.clone())
            .collect();
    }
}

pub(super) fn attach_group_buff_supports(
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
