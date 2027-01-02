//! Session state for incremental edits to a selected group and its sibling buffs.
use super::{BuildPatch, BuildSpec, GamePack};
use std::collections::{BTreeMap, BTreeSet};

/// Preserved multi-active socket group context so incremental `LinkSupport` and
/// `RemoveLinkedSupport` patches can recompute `GroupRpn` routing faithfully.
#[derive(Debug, Clone)]
struct GroupLinkContext {
    actives: Vec<String>,
    supports: Vec<(String, u16)>,
    /// Supports added via explicit `LinkSupport` stay fail-closed and never route away.
    pinned: BTreeSet<String>,
    /// Supports newly introduced via explicit non-empty `buffs` must not spill to unlisted siblings.
    sibling_excluded: BTreeSet<String>,
}

fn linked_support_level(build: &BuildSpec, sid: &str) -> u16 {
    build
        .linked_support_levels
        .iter()
        .find(|(s, _)| s == sid)
        .map_or(1, |(_, lv)| *lv)
}

impl GroupLinkContext {
    fn capture(build: &BuildSpec, pack: &GamePack) -> Option<Self> {
        let (_, active_ids) = build.main_group(&build.linked_group_actives)?;
        let actives: Vec<_> = active_ids.into_iter().map(str::to_owned).collect();
        let current: Vec<(String, u16)> = build
            .linked_supports
            .iter()
            .map(|sid| (sid.clone(), linked_support_level(build, sid)))
            .collect();
        let supports = if build.linked_group_supports_consistent(pack, &actives, &current) {
            build.linked_group_supports.clone()
        } else {
            current
        };
        Some(Self {
            actives,
            supports,
            pinned: BTreeSet::new(),
            sibling_excluded: BTreeSet::new(),
        })
    }

    fn has_support(&self, id: &str) -> bool {
        self.supports.iter().any(|(s, _)| s == id)
    }

    fn link_support(&mut self, id: &str, scoped_to_buffs: bool) {
        if !self.has_support(id) {
            self.supports.push((id.to_owned(), 1));
            if scoped_to_buffs {
                self.sibling_excluded.insert(id.to_owned());
            }
        }
        self.pinned.insert(id.to_owned());
    }

    fn remove_support(&mut self, id: &str) {
        self.supports.retain(|(s, _)| s != id);
        self.pinned.remove(id);
        self.sibling_excluded.remove(id);
    }

    fn project_buff_supports(&self, build: &BuildSpec, pack: &GamePack) -> Vec<(String, String)> {
        build.project_group_buff_supports(
            pack,
            &self.actives,
            &self.supports,
            &self.pinned,
            &self.sibling_excluded,
        )
    }
}

fn hydrate_projected_pack_minion_links(build: &mut BuildSpec, pack: &GamePack) {
    let Some(main_id) = build.projected_buff_main_skill(pack).map(str::to_owned) else {
        return;
    };
    if let Some(set) = pack.primary_skill_set(&main_id) {
        crate::resolve::hydrate_pack_minion_links(build, set, &main_id);
    }
}

fn linked_buff_target(build: &BuildSpec) -> Option<&str> {
    let target = build
        .skill_parent
        .as_deref()
        .or_else(|| build.skill_level.as_ref().map(|(id, _)| id.as_str()))?;
    let detached = build.skill_detached_from_meta && build.meta_links.contains_key(target);
    (!detached).then_some(target)
}

fn remove_linked_support_has_target(
    build: &BuildSpec,
    group_ctx: Option<&GroupLinkContext>,
    id: &str,
) -> bool {
    build.linked_supports.iter().any(|s| s == id)
        || build.linked_support_levels.iter().any(|(s, _)| s == id)
        || group_ctx.is_some_and(|ctx| ctx.has_support(id))
        || linked_buff_target(build).is_some_and(|target| {
            build
                .active_buff_supports
                .iter()
                .any(|(bf, sup)| bf == target && sup == id)
        })
}

fn sync_projected_buff_supports(build: &mut BuildSpec, pack: &GamePack) {
    let Some(skill_id) = build.projected_buff_main_skill(pack).map(str::to_owned) else {
        return;
    };
    build.active_buff_supports.retain(|(bf, _)| bf != &skill_id);
    if !build.active_buffs.iter().any(|(bf, _)| bf == &skill_id) {
        return;
    }
    for sup in &build.linked_supports {
        let link = (skill_id.clone(), sup.clone());
        if !build.active_buff_supports.contains(&link) {
            build.active_buff_supports.push(link);
        }
    }
}

type GroupIdentity = (String, bool, Option<String>);
fn single_group_identity(build: &BuildSpec) -> Option<GroupIdentity> {
    let owner = build
        .skill_parent
        .as_deref()
        .or_else(|| build.skill_level.as_ref().map(|(id, _)| id.as_str()))?;
    let trigger_owner = build.trigger_group.as_ref().map(|tg| tg.owner.0.clone());
    Some((
        owner.to_owned(),
        build.skill_detached_from_meta,
        trigger_owner,
    ))
}

enum LinkKind {
    // Socket counts include all physical copies, even identical gems.
    Socket,
    // A particular support can be attached to a given buff only once.
    Buff,
}

fn update_links<T: Clone + Ord>(links: &mut Vec<T>, before: &[T], after: &[T], kind: LinkKind) {
    let mut delta = BTreeMap::<&T, isize>::new();
    for link in before {
        *delta.entry(link).or_default() -= 1;
    }
    for link in after {
        *delta.entry(link).or_default() += 1;
    }
    for (link, count) in delta {
        if count < 0 {
            let mut remaining = count.unsigned_abs();
            links.retain(|entry| {
                let remove = remaining > 0 && entry == link;
                remaining -= usize::from(remove);
                !remove
            });
        } else if count > 0 {
            match kind {
                LinkKind::Socket => links.extend(std::iter::repeat_n(link.clone(), count as usize)),
                LinkKind::Buff if !links.contains(link) => links.push(link.clone()),
                LinkKind::Buff => {}
            }
        }
    }
}

#[derive(Debug, Clone)]
pub(super) struct SkillLinks {
    group: Option<GroupLinkContext>,
    tracks_sockets: bool,
}

impl SkillLinks {
    pub(super) fn new(build: &mut BuildSpec, pack: Option<&GamePack>) -> Self {
        let tracks_sockets = !build.socketed_supports.is_empty();
        let group = pack.and_then(|pack| {
            crate::resolve::gems::normalize_socket_host(build, pack);
            build.normalize_buff_group_links(pack);
            hydrate_projected_pack_minion_links(build, pack);
            let ctx = GroupLinkContext::capture(build, pack);
            build.normalize_linked_group_links(pack);
            sync_projected_buff_supports(build, pack);
            ctx
        });
        Self {
            group,
            tracks_sockets,
        }
    }

    pub(super) fn recapture(&mut self, build: &mut BuildSpec, pack: &GamePack) {
        self.group = GroupLinkContext::capture(build, pack);
        build.normalize_linked_group_links(pack);
    }

    pub(super) fn apply(
        &mut self,
        build: &mut BuildSpec,
        patch: &BuildPatch,
        pack: Option<&GamePack>,
    ) {
        if let BuildPatch::RemoveLinkedSupport { id } = patch
            && !remove_linked_support_has_target(build, self.group.as_ref(), id)
        {
            return;
        }
        // Reservation groups still need the old selection and its original links.
        if let Some(pack) = pack
            && build.reservation_groups.is_some()
        {
            build.patch_reservations(
                pack,
                patch,
                self.group.as_ref().map(|g| g.actives.as_slice()),
            );
        }
        match patch {
            BuildPatch::LinkSupport { id, buffs } => {
                self.edit_support(build, pack, id, Some(buffs))
            }
            BuildPatch::RemoveLinkedSupport { id } => self.edit_support(build, pack, id, None),
            BuildPatch::SetSkillGroup {
                skill_level,
                skill_parent,
                trigger_group,
                skill_quality,
                skill_corrupted,
                skill_detached_from_meta,
                skill_set_index,
                linked_supports,
                linked_support_levels,
                linked_group_actives,
                linked_group_active_gems,
                edit_active_group,
                active_minion,
                has_squire,
            } => {
                let edit = *edit_active_group;
                let previous = (edit && self.tracks_sockets).then(|| {
                    let supports = match &self.group {
                        Some(group) => group.supports.iter().map(|(id, _)| id.clone()).collect(),
                        None => std::mem::take(&mut build.linked_supports),
                    };
                    (supports, single_group_identity(build))
                });
                build.skill_level = Some(skill_level.clone());
                build.skill_parent.clone_from(skill_parent);
                build.trigger_group.clone_from(trigger_group);
                build.skill_quality = *skill_quality;
                build.skill_corrupted = *skill_corrupted;
                build.skill_detached_from_meta = *skill_detached_from_meta;
                build.skill_set_index = *skill_set_index;
                build.linked_supports.clone_from(linked_supports);
                build
                    .linked_support_levels
                    .clone_from(linked_support_levels);
                build.linked_group_actives.clone_from(linked_group_actives);
                build
                    .linked_group_active_gems
                    .clone_from(linked_group_active_gems);
                build.linked_group_supports.clear();
                build.meta_totem_host = None;
                build.skill_executor = None;
                build.active_minion.clone_from(active_minion);
                build.has_squire = *has_squire;

                self.select(build, pack, edit, previous);
            }
            _ => unreachable!(),
        }
    }

    fn select(
        &mut self,
        build: &mut BuildSpec,
        pack: Option<&GamePack>,
        edit: bool,
        previous: Option<(Vec<String>, Option<GroupIdentity>)>,
    ) {
        if let Some(pack) = pack {
            crate::resolve::gems::normalize_socket_host(build, pack);
        }
        if edit
            && let Some(parent) = build.skill_parent.as_deref()
            && !(build.skill_detached_from_meta && build.meta_links.contains_key(parent))
        {
            build
                .active_buff_supports
                .retain(|(buff, _)| buff != parent);
        }

        let next = pack.and_then(|pack| GroupLinkContext::capture(build, pack));
        let same_multi = self
            .group
            .as_ref()
            .zip(next.as_ref())
            .filter(|(old, new)| old.actives == new.actives);
        if let Some((before, owner)) = previous {
            let same_single = self.group.is_none()
                && next.is_none()
                && (pack.is_some() || build.linked_group_actives.is_empty())
                && owner.is_some()
                && owner == single_group_identity(build);
            if same_single || same_multi.is_some() {
                update_links(
                    &mut build.socketed_supports,
                    &before,
                    &build.linked_supports,
                    LinkKind::Socket,
                );
            }
        }
        if let Some(pack) = pack {
            if edit && let Some((old, new)) = same_multi {
                let before = old.project_buff_supports(build, pack);
                let after = new.project_buff_supports(build, pack);
                update_links(
                    &mut build.active_buff_supports,
                    &before,
                    &after,
                    LinkKind::Buff,
                );
            }
            self.group = next;
            build.normalize_linked_group_links(pack);
            if edit {
                sync_projected_buff_supports(build, pack);
            }
        }
    }

    // Some(targets) links the support. An empty target list selects the main skill.
    fn edit_support(
        &mut self,
        build: &mut BuildSpec,
        pack: Option<&GamePack>,
        id: &str,
        targets: Option<&[String]>,
    ) {
        let linked = build.linked_supports.iter().any(|s| s == id);
        let in_group = self
            .group
            .as_ref()
            .is_some_and(|group| group.has_support(id));
        if let Some(buffs) = targets {
            let main = pack.and_then(|pack| build.projected_buff_main_skill(pack));
            let targets_main =
                buffs.is_empty() || main.is_some_and(|m| buffs.iter().any(|b| b == m));
            let already_socketed = targets_main
                && ((!linked && in_group)
                    || (linked && main.is_some_and(|m| buffs.iter().all(|b| b == m))));
            let mut added = buffs.is_empty() && !linked;
            for buff in buffs {
                let link = (buff.clone(), id.to_owned());
                if !build.active_buff_supports.contains(&link) {
                    build.active_buff_supports.push(link);
                    added = true;
                }
            }
            if self.tracks_sockets && added && !already_socketed {
                build.socketed_supports.push(id.to_owned());
            }
            if !targets_main {
                return;
            }
            if !linked {
                build.linked_supports.push(id.to_owned());
            }
        } else {
            if (linked || in_group)
                && let Some(i) = build.socketed_supports.iter().position(|v| v == id)
            {
                build.socketed_supports.remove(i);
            }
            build.linked_supports.retain(|s| s != id);
            build.linked_support_levels.retain(|(s, _)| s != id);
            if let Some(target) = linked_buff_target(build).map(str::to_owned) {
                build
                    .active_buff_supports
                    .retain(|(bf, sup)| bf != &target || sup != id);
            }
        }

        let Some(pack) = pack else { return };
        if let Some(group) = &mut self.group {
            let before = group.project_buff_supports(build, pack);
            match targets {
                Some(buffs) => group.link_support(id, !buffs.is_empty()),
                None => group.remove_support(id),
            }
            let after = group.project_buff_supports(build, pack);
            update_links(
                &mut build.active_buff_supports,
                &before,
                &after,
                LinkKind::Buff,
            );
            build.recompute_group_links(pack, &group.actives, &group.supports, &group.pinned);
        }
        sync_projected_buff_supports(build, pack);
    }
}
