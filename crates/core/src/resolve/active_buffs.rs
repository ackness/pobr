//! Resolve each active gem once, then apply its grants in build order.
use std::borrow::Cow;
use std::collections::BTreeMap;

use super::{
    BuffBonus, BuffInput, BuffLinks, CONFLUX_DAMAGE, DEMON_DAMAGE, GlobalSupports,
    RefractivePlating, ResolveCtx, SourceRoute, UnsupLog,
    buff_grants::{BannerEffects, BuffGrants},
    curses::Curses,
    gems::{self, AuraEffect},
    global_buff_source, global_slot, has_ci, packet_sum, projects_buff, skill_stats,
};
use crate::{ConditionKey as C, SkillLevelRecord, SkillStatSetRecord as Skill};

/// Modifiers shared across an active set and the effects already claimed by earlier gems.
struct ActiveBuffs<'a> {
    inputs: Vec<BuffInput>,
    aura: f64,
    offering: f64,
    nearby: bool,
    has_pack: bool,
    curses: Curses,
    banners: BannerEffects,
    planted: bool,
    legacy_active: bool,
    main_legacy_active: bool,
    refractive: RefractivePlating<'a>,
}

struct BuffGem<'a> {
    owner: &'a Skill,
    skill: Cow<'a, Skill>,
    level: &'a SkillLevelRecord,
    quality: i64,
    projected: bool,
    meta: Option<gems::MetaAura<'a>>,
    bonus: BuffBonus<'a>,
}

impl<'a> ResolveCtx<'a> {
    pub(super) fn resolve_active_buffs(
        &mut self,
        mut gems: gems::Bonuses<'a>,
        global_supports: &mut GlobalSupports<'a>,
        tactician_buff: Option<&str>,
    ) -> (Vec<BuffInput>, f64) {
        let banners = BannerEffects::take(self);
        let pack = self.pack;
        let has_tactician_aura = tactician_buff.is_some_and(|id| {
            pack.buff_templates
                .get(id)
                .is_some_and(|t| !t.stats.is_empty())
        }) && self.out.packets.iter().any(|p| {
            global_buff_source(p, &self.out.packet_targets, self.out.minion.as_ref())
                && p.slots.iter().any(|s| {
                    s.stat_id == "tactician_grants_aura_to_deployed_totems" && s.value == 1.
                })
        });
        let detached_main_refractive = self.take_main_banner_refractive(global_supports);
        if self.out.active_buffs.is_empty()
            && self.out.active_buff_qualities.is_empty()
            && self.out.active_buff_supports.is_empty()
            && self.out.meta_links.is_empty()
            && detached_main_refractive.is_empty()
        {
            self.strip_sum("curse_effect_+%");
            let aura_eff = if has_tactician_aura {
                self.strip_sum("aura_effect_+%")
            } else {
                0.0
            };
            return (Vec::new(), aura_eff);
        }
        let mut links = self.buff_links();
        self.apply_meta_supports(&mut gems, &links);
        let mut qual_map = BTreeMap::new();
        for (id, q) in &self.out.active_buff_qualities {
            if qual_map.insert(id.clone(), *q).is_some_and(|p| p != *q) {
                let k = format!("active_buff_q:{id}");
                self.unsup
                    .log(k, id, f64::from(*q), "conflicting_duplicate_buff");
            }
        }
        let mut active = self.active_buff_effects(banners, has_tactician_aura);
        let has_ci_buff = packet_sum(&self.out.packets, "keystone_chaos_inoculation") > 0.0;
        let mut seen = BTreeMap::new();
        for (eff, base_lvl) in self.out.active_buffs.clone() {
            if has_ci_buff
                && pack.primary_skill_set(&eff).is_some_and(|s| {
                    s.has_stat(pack.find_skill_level(&eff, 0, base_lvl), |k| {
                        k == DEMON_DAMAGE
                    })
                })
            {
                continue;
            }
            let inst = format!("active_buff:{eff}:{base_lvl}");
            if let Some(prev) = seen.insert(eff.clone(), base_lvl) {
                if prev != base_lvl {
                    self.unsup.log(
                        inst,
                        &eff,
                        f64::from(base_lvl),
                        "conflicting_duplicate_buff",
                    );
                }
                continue;
            }
            let quality = qual_map.get(&eff).copied().unwrap_or_default();
            if let Some(gem) =
                self.resolve_buff_gem(&gems, &mut links, &eff, &inst, base_lvl, quality)
            {
                self.apply_buff_gem(&mut active, global_supports, &eff, inst, gem);
            }
        }

        for (id, q) in qual_map {
            if !seen.contains_key(&id)
                && !self.out.life_reserved_groups.iter().any(|(s, ..)| s == &id)
            {
                let r = if pack.primary_skill_set(&id).is_none() {
                    "unknown_active_buff"
                } else {
                    "orphan_buff_quality"
                };
                self.unsup
                    .log(format!("active_buff_q:{id}"), &id, f64::from(q), r);
            }
        }
        for (target, (host, level)) in &self.out.meta_links {
            if !seen.contains_key(target) {
                self.unsup.log(
                    format!("meta_link:{target}"),
                    host,
                    f64::from(*level),
                    "orphan_meta_link",
                );
            }
        }
        if active.legacy_active {
            self.out.scenario.conditions.insert(C::BannerPlanted);
        }
        if active.planted || active.main_legacy_active {
            for (host_id, id, sup, slots) in detached_main_refractive {
                active
                    .refractive
                    .record(host_id, id, sup, &slots, self.trace);
            }
        } else {
            for (_, id, ..) in detached_main_refractive {
                self.trace.record(&id, || SourceRoute::UnplantedBanner);
            }
        }
        active.refractive.emit(self);
        (active.inputs, active.aura)
    }

    fn active_buff_effects(
        &mut self,
        banners: BannerEffects,
        has_tactician_aura: bool,
    ) -> ActiveBuffs<'a> {
        let pack = self.pack;
        let conditions = &self.out.scenario.conditions;
        let nearby = self.out.minion.is_some()
            && (conditions.contains(&C::HasAllyInPresence)
                || conditions.contains(&C::CompanionInPresence));
        let mut has_aura = has_tactician_aura;
        let mut has_offering = false;
        let mut has_pack_buff = false;
        let mut has_curse = false;
        for (id, _) in &self.out.active_buffs {
            has_aura |= self.out.meta_links.contains_key(id);
            has_offering |= BuffInput::is_offering(id);
            if let Some(set) = pack.primary_skill_set(id) {
                has_aura |= has_ci(&set.skill_types, "Aura") || has_ci(&set.skill_types, "Banner");
                has_curse |= has_ci(&set.skill_types, "AppliesCurse");
                has_pack_buff |= set.pack_member.is_some();
            }
        }
        let aura_eff = if has_aura {
            self.strip_sum("aura_effect_+%")
        } else {
            0.
        };
        let offering_eff = if has_offering {
            self.strip_sum("offering_spells_effect_+%")
        } else {
            0.
        };
        ActiveBuffs {
            inputs: Vec::new(),
            aura: aura_eff,
            offering: offering_eff,
            nearby,
            has_pack: has_pack_buff,
            curses: Curses::new(self, has_curse),
            banners,
            planted: self.out.scenario.conditions.contains(&C::BannerPlanted),
            legacy_active: false,
            main_legacy_active: false,
            refractive: RefractivePlating::default(),
        }
    }

    fn resolve_buff_gem(
        &mut self,
        gems: &gems::Bonuses<'a>,
        links: &mut BTreeMap<&'a str, BuffLinks<'a>>,
        eff: &str,
        inst: &str,
        base_lvl: u16,
        quality: u16,
    ) -> Option<BuffGem<'a>> {
        let pack = self.pack;
        let Some((owner, ss)) = pack.buff_set(eff) else {
            self.unsup.log(
                inst,
                format!("active_buff:{eff}"),
                f64::from(base_lvl),
                "unknown_active_buff",
            );
            return None;
        };
        // The selected attack uses its main links. Other attacks need an observed window.
        if let Some(var) = crate::calc::buffs::debuff_input(owner) {
            if self.out.selected_skill_id() == Some(&owner.effect_id) {
                return None;
            }
            if !self.out.scenario.vars.contains_key(&var) {
                self.trace.record(inst, || SourceRoute::NeedsInput { var });
                // A limit and the explosion can be measured before the first exposure pulse.
                if !has_ci(&owner.skill_types, "Limit") {
                    if self.trace.0.is_some()
                        && let Some(group) = links.get(eff)
                    {
                        for sup in group.keys() {
                            self.trace.record(&format!("buff_support:{eff}:{sup}"), || {
                                SourceRoute::NeedsInput { var }
                            });
                        }
                    }
                    return None;
                }
            }
        }
        let mut skill = std::borrow::Cow::Borrowed(ss);
        let meta = if let Some(link) = self.out.meta_links.get(eff) {
            let Some(meta) = gems.meta_aura(pack, link, &mut skill) else {
                self.unsup.log0(inst, &link.0, "invalid_meta_link");
                return None;
            };
            Some(meta)
        } else {
            None
        };
        let ss = skill.as_ref();
        let sups = links.remove(eff).unwrap_or_default();
        // Projected primary gems already carry their effective level and quality.
        let projected = !self.out.is_detached_from_meta()
            && !self.superseded_main_banner
            && self.out.skill_parent.is_none()
            && (projects_buff(owner) || self.out.meta_links.contains_key(eff))
            && self.out.selected_skill_id() == Some(eff);
        let group_gem = (!projected).then(|| gems.for_group(eff));
        let bonus = self.buff_bonus(owner, ss, base_lvl, group_gem, sups, meta);
        let mut gem = bonus.gem;
        if let Some(g) = group_gem {
            gem.merge(g);
        }
        let Some(lv_rec) = gem.record(pack, &ss.effect_id, 0, base_lvl) else {
            self.unsup
                .log(inst, inst, f64::from(base_lvl), "unknown_skill_level");
            return None;
        };
        let lvl = lv_rec.level;
        if ss.effect_id != eff
            && self
                .out
                .active_buffs
                .iter()
                .any(|(id, _)| id == &ss.effect_id)
        {
            self.unsup.log0(inst, eff, "duplicate_granted_buff");
            return None;
        }
        let quality = gem.quality(quality);
        self.trace.record(inst, || SourceRoute::BuffGem {
            target: ss.effect_id.clone(),
            level: lvl,
            quality,
        });
        Some(BuffGem {
            owner,
            skill,
            level: lv_rec,
            quality: i64::from(quality),
            projected,
            meta,
            bonus,
        })
    }

    fn apply_buff_gem(
        &mut self,
        active: &mut ActiveBuffs<'a>,
        global_supports: &mut GlobalSupports<'a>,
        eff: &str,
        inst: String,
        gem: BuffGem<'a>,
    ) {
        let pack = self.pack;
        let ss = gem.skill.as_ref();
        let (level, quality, reg) = (gem.level, gem.quality, self.registry);
        let mut stats = skill_stats(ss, Some(level), quality);
        let has = |kind| has_ci(&ss.skill_types, kind);
        let (banner, is_curse, herald) = (has("Banner"), has("AppliesCurse"), has("Herald"));
        if has("Shapeshift") {
            self.out.scenario.conditions.insert(C::Shapeshifted);
        }
        if herald {
            self.out.scenario.conditions.insert(C::AffectedByHerald);
            for (ty, condition) in [
                ("Fire", C::AffectedByHeraldAsh),
                ("Cold", C::AffectedByHeraldIce),
                ("Lightning", C::AffectedByHeraldThunder),
            ] {
                if has(ty) {
                    self.out.scenario.conditions.insert(condition);
                }
            }
        }

        let (aura_radius, legacy) = match gem.meta.map(|m| m.effect) {
            Some(AuraEffect::Curse { radius, .. }) => (Some(radius), None),
            Some(AuraEffect::Banner {
                multiplier,
                area_penalty,
            }) => {
                active.legacy_active = true;
                active.main_legacy_active |= gem.projected;
                (None, Some((multiplier, area_penalty)))
            }
            None => (None, None),
        };
        let inactive_banner = banner && !active.planted && legacy.is_none();
        // A planted standalone copy supersedes both Enduring Legacy penalties.
        let legacy = legacy.filter(|_| {
            !(active.planted
                && self
                    .out
                    .standalone_banners
                    .get(eff)
                    .is_some_and(crate::StandaloneBanner::is_legacy))
        });
        let is_aura = has("Aura")
            && !banner
            && !is_curse
            && !ss.implicit_stats.iter().any(|s| s == "curse_apply_as_aura");
        let bonus = gem.bonus;
        let mut eff_aura = active.aura + bonus.aura;
        if (is_aura || banner || aura_radius.is_some())
            && let Some(local) = stats.remove("aura_effect_+%")
        {
            eff_aura += local;
            self.out.resolved_slots += usize::from(local != 0.);
        }
        let pct = if banner && !inactive_banner {
            active
                .banners
                .magnitude(level, eff_aura, legacy.map_or(1., |(mult, _)| mult))
        } else if is_aura {
            (100. + eff_aura).max(0.)
        } else if herald {
            100. * bonus.herald_mult
        } else if BuffInput::is_offering(&ss.effect_id) {
            (100. + active.offering + bonus.offering).max(0.)
        } else {
            100.
        };
        // A planted banner can be distant. Presence locates allies relative to the caster.
        let mut grants = BuffGrants {
            pct,
            banner,
            aura: is_aura,
            shared: active.nearby && (legacy.is_some() || is_aura && has("AffectsPresence")),
            player: Vec::new(),
            nearby: Vec::new(),
        };
        // A single support may appear on every child of the same meta gem.
        let host = gem.meta.map_or(gem.owner, |m| m.host);
        if inactive_banner {
            for (id, ..) in &bonus.player {
                self.trace.record(id, || SourceRoute::UnplantedBanner);
            }
        } else {
            let player =
                active
                    .refractive
                    .extract(grants.banner, &host.effect_id, bonus.player, self.trace);
            self.emit_buff_player_supports(global_supports, &host.effect_id, level.level, player);
        }
        if let Some(grant) = bonus.granted {
            self.push_granted_buff(
                &mut active.inputs,
                &inst,
                level.level,
                quality,
                &mut stats,
                grant,
            );
        }
        let mut local = bonus.local;
        grants.bind_local(self, eff, gem.owner, ss, &mut stats, &mut local);
        if let Some((_, area_penalty)) = legacy {
            local.bind(
                &global_slot(
                    "enduring_legacy_banner_area_of_effect_+%_final",
                    area_penalty,
                ),
                ss,
                self.registry,
                pack,
                None,
            );
        }
        let curse = is_curse.then(|| {
            active.curses.prepare(
                &self.out.scenario,
                ss,
                &mut local,
                &mut stats,
                bonus.curse,
                aura_radius.map(|radius| (eff_aura, radius)),
            )
        });
        if let Some(&value) = stats.get(CONFLUX_DAMAGE) {
            local.conflux = Some(grants.scale(value));
        }
        if let Some(mut input) = BuffInput::new(ss, level, quality, &mut stats, local, pack, reg) {
            if eff != ss.effect_id {
                self.trace.record(&inst, || SourceRoute::GrantedBuff {
                    target: ss.effect_id.clone(),
                });
            }
            input.cap_stages(self.out, pack, self.unsup);
            active.inputs.push(input);
        }
        if inactive_banner {
            return;
        }
        if grants.banner {
            grants.add_banner(&active.banners);
        }
        if let Some(curse) = curse {
            if !active
                .curses
                .apply(self, &inst, curse, stats, &mut grants.player)
            {
                return;
            }
        } else {
            grants.apply(self, &inst, ss, stats, active.has_pack);
        }
        grants.emit(self, inst, ss);
    }
}
