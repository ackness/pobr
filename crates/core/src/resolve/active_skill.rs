//! Resolve the socketed level first, then apply the selected damage part and its costs.
use super::{
    AREA_HIT, BaseRange, COMBO_COST, Cadigan, DamageRow, IGNITE_BASIS, MELEE_HIT, NOT_MELEE,
    ResolveCtx, SECONDARY_DAMAGE, SPELL_DOT, UnsupLog, WARCRY_DAMAGE, counts_instances, curses,
    damage_row, dot_tags, gems, global_slot, has_ci, has_dot, is_no_dmg_set, part_flag,
    projects_buff, rate_from_ms, skill_slots, skill_stats, stat_of, sync_projected_buff,
};
use crate::calc::{
    DualWieldMode, PKT_ACTIVE, PKT_PLAYER, PKT_SKILL_SRC, SkillCosts, SpellSpec, WeaponSpec,
    is_pos_finite,
};
use crate::{
    BuildSpec, DamageType, SkillStatSetRecord as Skill, SlotKind, StatSlot, TagMask,
    UnsupportedEntry,
};

const ATTACK_MS: &str = "main_hand_base_weapon_attack_duration_ms";
const GAS: &str = "display_fake_attack_hit_gas_poison";
const BURST: &str = "display_fake_attack_hit_poison";
const ACTIVE: Option<u8> = Some(PKT_PLAYER | PKT_SKILL_SRC | PKT_ACTIVE);

impl<'a> ResolveCtx<'a> {
    pub(super) fn resolve_skill_level(
        &mut self,
        eid: &str,
        level: u16,
        bonus: gems::Bonus,
        shot: Option<&'a Skill>,
    ) -> bool {
        let (out, pack, u) = (&mut *self.out, self.pack, &mut *self.unsup);
        let err = |u: &mut Vec<UnsupportedEntry>, lv, v, reason| {
            u.log(
                format!("skill:{eid}:{lv}"),
                format!("skill_level:{eid}:{lv}"),
                v,
                reason,
            );
        };
        let owner = pack.primary_skill_set(eid);
        if owner.is_some_and(|s| s.is_support) {
            err(u, level, level.into(), "support_as_active_skill");
            return false;
        }
        let index = out.skill_set_index;
        let base = if shot.is_some() { 0 } else { index };
        let row = if out.skill_parent.is_some() {
            let copied = match owner.map_or(0, |s| s.socket_level_cap) {
                0 => Some(1),
                cap => bonus.socket_level(pack, out).map(|lv| lv.min(cap)),
            };
            copied.and_then(|lv| pack.find_skill_level(eid, index, lv))
        } else {
            bonus.record(pack, eid, base, level)
        };
        let Some(mut row) = row else {
            out.deals_no_damage = true;
            let reason = if base > 0 {
                "unknown_skill_set_index"
            } else {
                "unknown_skill_level"
            };
            err(u, level, base.into(), reason);
            return false;
        };
        let quality = bonus.quality(out.skill_quality);
        if out.is_main_meta_child() {
            out.deals_no_damage = true;
            sync_projected_buff(out, eid, row.level, quality);
            return false;
        }
        // The socketed ammunition owns reload stats and level diagnostics, even for the shot.
        let ammo = shot.and(owner).map(|set| (set, row));
        if let Some(attack) = shot {
            let id = &attack.effect_id;
            let Some(shot) = pack.find_skill_level(id, index, row.level) else {
                out.deals_no_damage = true;
                if index > 0 && pack.skill_level_slice(id, index).is_empty() {
                    err(u, level, index.into(), "unknown_skill_set_index");
                } else {
                    err(u, row.level, row.level.into(), "unknown_skill_level");
                }
                return false;
            };
            row = shot;
        }
        let mut hit = damage_row(pack, row, quality.into());
        let owner = shot.or(owner);
        out.skill_hit_tags = owner.map(|s| hit.hit_tags(s, pack));
        let detonates = owner.is_some_and(|s| hit.detonates(s, pack));

        let rec = hit.level;
        let effect_only = owner.is_some_and(|s| hit.effect_only(s));
        let source = format!("active_skill:{}:{level}", rec.effect_id);

        let set = hit.set;
        let emits = |id| set.is_some_and(|s| has_ci(&s.implicit_stats, id));
        let gas = emits(GAS);
        let fake_poison = gas || emits(BURST);
        // Spreading an existing poison supplies no independent damage roll.
        let spread = gas
            && rec.base_multiplier == Some(0)
            && set.is_some_and(|s| has_ci(&s.ignored_stats, "cannot_poison"))
            && owner.is_some_and(|s| has_ci(&s.implicit_stats, "cannot_poison"));
        let zero = rec.base_multiplier.unwrap_or(0) == 0;
        let event_only = hit.range.is_none() && emits(SECONDARY_DAMAGE) && zero;
        for (id, applies) in [
            (GAS, spread),
            (IGNITE_BASIS, emits(IGNITE_BASIS)),
            (SECONDARY_DAMAGE, event_only),
        ] {
            if applies {
                u.log(&source, id, 1., "complex_mechanic");
            }
        }
        let is_ballista = |s: &Skill| {
            has_ci(&s.implicit_stats, "base_skill_is_ballistified")
                || has_ci(&s.implicit_stats, "base_skill_summons_ballista_totems")
        };
        let parent = out
            .skill_parent
            .as_deref()
            .and_then(|id| pack.primary_skill_set(id));
        if set.is_some_and(is_ballista)
            || parent
                .is_some_and(|s| has_ci(&s.skill_types, "TotemsAreBallistae") || is_ballista(s))
        {
            out.skill_tags |= TagMask::BALLISTA;
        }
        // A zero multiplier means 100% only on attacks. A Hit tag alone supplies no base.
        let no_attack = zero && !has_ci(&out.active_skill_types, "Attack");
        let no_damage = is_no_dmg_set(set);
        if let Some(base) = hit.range {
            out.skill_tags |= base.source;
            if effect_only {
                out.deals_no_damage = true;
                // The Chill basis is fixed. Repeated Ignites need application history.
                let cold = DamageType::Cold.idx();
                out.chill_basis = (base.min[cold] + base.max[cold]) * 0.5;
            }
            hit.stats.retain(|id, v| {
                let Some((_, i, upper)) = BaseRange::channel(id) else {
                    return true;
                };
                if effect_only && upper && i == DamageType::Fire.idx() && *v > 0. {
                    u.log(&source, *id, *v, "complex_mechanic");
                }
                false
            });
            out.spell_base = Some(SpellSpec {
                base_min: Some(base.min),
                base_max: Some(base.max),
                base_cast_rate: rate_from_ms(rec.cast_time_ms),
                base_crit_pct: rec.spell_crit_pct(pack),
                ..Default::default()
            });
        } else if spread
            || event_only
            || effect_only
            || ((no_attack || no_damage) && !fake_poison)
            || hit.stats.keys().any(|k| BaseRange::channel(k).is_some())
        {
            if no_attack
                && has_ci(&out.active_skill_types, "Hit")
                && !event_only
                && !effect_only
                && !no_damage
            {
                u.log0(&source, &rec.effect_id, "missing_intrinsic_hit_base");
            }
            out.deals_no_damage = true;
        } else {
            out.deals_no_hit_damage = fake_poison;
            if let Some(mult) = hit.attack_multiplier {
                out.skill_base_multiplier = Some(mult);
            } else {
                out.deals_no_damage = true;
                err(
                    u,
                    level,
                    level.into(),
                    "missing_primary_skill_base_multiplier",
                );
            }
            hit.apply_attack(out, owner, u, &source);
        }

        if out.deals_no_damage && rec.cast_time_ms > 0 {
            out.skill_base_cast_rate = Some(rate_from_ms(rec.cast_time_ms));
        }
        out.skill_attack_speed_multiplier =
            Some((1.0 + f64::from(rec.attack_speed_multiplier) / 100.0).max(0.0));
        out.skill_added_attack_time_ms =
            (rec.added_attack_time_ms > 0).then(|| f64::from(rec.added_attack_time_ms));
        if rec.cooldown_ms > 0 || out.skill_cooldown_ms.is_none() {
            out.skill_stored_uses = rec.stored_uses;
            out.skill_cooldown_ms = (rec.cooldown_ms > 0).then(|| f64::from(rec.cooldown_ms));
        }

        if let Some(set) = set {
            let native = |id| part_flag(set, owner, id);
            if native("display_skill_hits_with_both_weapons_when_dual_wielding")
                || native("sand_disks_use_both_hands_while_dual_wielding")
            {
                out.dual_wield_mode = DualWieldMode::Simultaneous;
            }
            if native("skill_can_fire_arrows") {
                out.skill_tags |= TagMask::ARROW;
            }
            out.is_sand_disk |= native("is_sand_disk_stat_set");
            out.is_parry_skill |= native("base_skill_applies_parry")
                || has_ci(&out.active_skill_types, "AppliesParried");

            if owner.is_some_and(projects_buff) && !out.is_detached_from_meta() {
                out.deals_no_damage = true;
                if !self.superseded_main_banner {
                    sync_projected_buff(out, &rec.effect_id, rec.level, quality);
                }
                return false;
            }

            let mut slots = hit.action_slots(self, set, owner, quality, effect_only, &source);
            let out = &mut *self.out;
            consume_delivery(out, &mut slots, set, owner);
            // The Squire's equipment requirements use its own attributes, never the player's.
            if set
                .implicit_stats
                .iter()
                .any(|s| s == "mercenary_companion_equipment_and_skill_restriction")
            {
                slots.retain(|s| s.stat_id != "additional_all_attributes");
            }
            // A burst can accompany an arrow. A gas cloud has its own damage row.
            let poison = if fake_poison {
                (!spread).then_some(set)
            } else if index == 0 {
                pack.skill_set(&rec.effect_id, 1)
                    .filter(|s| has_ci(&s.implicit_stats, BURST))
            } else {
                None
            };
            if let Some(psec) = poison {
                out.skill_can_poison = true;
                slots.push(global_slot("base_chance_to_poison_on_hit_%", 100.0));
                let duration = "poison_duration_is_skill_duration";
                if has_ci(&psec.implicit_stats, duration) {
                    slots.push(global_slot(duration, 1.));
                }
            }

            let before = slots.len();
            let total = |id: &str| {
                slots
                    .iter()
                    .filter(|s| s.stat_id == id)
                    .map(|s| s.value)
                    .sum()
            };
            if let Some(effect) = crate::calc::buffs::debuff(set, total) {
                slots.retain(|s| !effect.owns_stat(&s.stat_id));
                out.skill_debuff = Some(effect);
            }
            let mut costs = SkillCosts::from(rec);
            costs.infusion = owner.and_then(|ss| gems::infusion_part(pack, ss, set, &mut slots));
            out.resolved_slots += before - slots.len();
            slots.retain(|s| !costs.bind(&s.stat_id, s.value));
            out.skill_costs = Some(costs);
            // A detached curse keeps its costs and links. Blasphemy owns its debuffs.
            if out.is_detached_from_meta()
                && (has_ci(&set.skill_types, "AppliesCurse")
                    || owner.is_some_and(|s| has_ci(&s.skill_types, "AppliesCurse")))
            {
                let before = slots.len();
                slots.retain(|s| !curses::owns_stat(&s.stat_id));
                out.resolved_slots += before - slots.len();
            }

            self.emit_skill(source, set, slots, ACTIVE);
        }
        if let Some((set, row)) = ammo {
            let stats = skill_stats(set, Some(row), quality.into());
            let slots = skill_slots(set, Some(row), stats);
            self.emit_skill(format!("active_skill:{eid}:{level}"), set, slots, ACTIVE);
        }
        detonates
    }
}

impl<'a> DamageRow<'a> {
    fn apply_attack(
        &self,
        out: &mut BuildSpec,
        owner: Option<&Skill>,
        u: &mut Vec<UnsupportedEntry>,
        source: &str,
    ) {
        let rec = self.level;
        let hand = self
            .stats
            .keys()
            .find_map(|s| crate::rules_damage::intrinsic_attack(s).map(|p| p.0));
        let slot = match hand {
            Some(SlotKind::Shield) if !out.has_shield() => {
                u.log0(source, "shield", "missing_shield");
                return out.attack_with(None);
            }
            Some(slot) => slot,
            None if has_ci(&out.active_skill_types, "NonWeaponAttack")
                && !owner.is_some_and(projects_buff) =>
            {
                u.log0(source, &rec.effect_id, "missing_intrinsic_attack_base");
                return out.attack_with(None);
            }
            None => return,
        };
        // Range pairs bind like flat damage. The skill owns the timing and crit.
        let time = match self.stats.get(ATTACK_MS) {
            Some(&ms) if ms > 0. => ms,
            _ if rec.attack_time_ms > 0 => f64::from(rec.attack_time_ms),
            _ => f64::from(rec.cast_time_ms),
        };
        out.attack_with(Some(WeaponSpec {
            slot,
            base_aps: rate_from_ms(time),
            base_crit_pct: self.intrinsic_crit(),
            ..Default::default()
        }));
    }

    fn action_slots(
        mut self,
        ctx: &mut ResolveCtx<'_>,
        set: &Skill,
        owner: Option<&'a Skill>,
        quality: u16,
        effect_only: bool,
        source: &str,
    ) -> Vec<StatSlot> {
        use crate::ModKey::{CooldownRecovery, Speed};
        use crate::plugins::CORPSES;
        const EMBER_CAP: &str = "blazing_cluster_maximum_number_of_projectiles_allowed";
        const MINIMUM: &str = "skill_minimum_use_time_ms";

        let rec = self.level;
        let eid = rec.effect_id.as_str();
        let q = i64::from(quality);
        let (out, stats) = (&mut *ctx.out, &mut self.stats);
        let native_dot = has_dot(stats);
        let before = stats.len();
        if out.attack_base.is_some() && stats.get(ATTACK_MS).is_some_and(|&ms| ms > 0.) {
            stats.remove(ATTACK_MS);
        }
        if stats.get(MINIMUM).is_some_and(|&ms| is_pos_finite(ms)) {
            out.skill_minimum_use_time_ms = stats.remove(MINIMUM);
        }
        out.resolved_slots += before - stats.len();
        // The action can own costs and timing omitted by the selected part.
        let corpse_use = has_ci(&out.active_skill_types, "TargetsDestructibleCorpses")
            && self
                .primary
                .is_some_and(|row| stat_of(row, owner, CORPSES) > 0.);
        if let Some((row, parent)) = self.primary.zip(owner) {
            if corpse_use
                || has_ci(&parent.skill_types, "Limit")
                || has_ci(&parent.skill_types, "ComboStacking")
            {
                for (id, value) in skill_stats(parent, Some(row), q) {
                    if id == COMBO_COST || counts_instances(id) || id == CORPSES && corpse_use {
                        stats.insert(id, value);
                    }
                }
            }
            if stats.contains_key("ember_fusillade_damage_+%_final_per_ember_fired")
                && let cap = stat_of(row, owner, EMBER_CAP)
                && cap > 0.
            {
                stats.insert(EMBER_CAP, cap);
            }
            for (id, value) in parent.quality(q) {
                if !set.quality_stats.iter().any(|(key, _)| key == id)
                    && !has_ci(&set.ignored_stats, id)
                    && matches!(
                        ctx.registry.single_ops(id).as_deref(),
                        Some([crate::EffectOp::Mod {
                            key: CooldownRecovery | Speed,
                            ..
                        }])
                    )
                {
                    *stats.entry(id).or_default() += value;
                }
            }
        }
        if !corpse_use
            && stat_of(self.level, Some(set), CORPSES) == 0.
            && let Some(value) = stats.remove(CORPSES)
        {
            ctx.unsup
                .log(source, CORPSES, value, "missing_primary_skill_parameters");
        }
        let pack = ctx.pack;
        let mut slots = skill_slots(set, Some(rec), self.stats);
        if let Some(grant) = ctx.forge.filter(|grant| grant.skill == eid) {
            slots.retain(|s| s.stat_id != Cadigan::MARKER);
            slots.push(global_slot(
                "base_ward_cost_efficiency_+%",
                grant.ward_efficiency,
            ));
        }
        gems::combo_part(pack, out, set, &mut slots);
        // Some spells pair a primary hit with a separate debuff on the same target.
        if native_dot {
            out.skill_dot_tags = dot_tags(set, owner);
            // A skill can create ground on a different part. Keep its hit radius independent.
            if out.skill_dot_tags.contains(TagMask::BLOOD_GROUND)
                || (effect_only && has_ci(&out.active_skill_types, "CreatesGroundEffect"))
            {
                out.skill_tags |= TagMask::GROUND;
            }
        } else if rec.set_index == 0
            && out.spell_base.is_some()
            && !effect_only
            && has_ci(&set.skill_types, "DamageOverTime")
            && let Some(dot) = pack.skill_set(eid, 1)
            && has_ci(&dot.implicit_stats, SPELL_DOT)
            && let Some(lv) = pack.find_skill_level(eid, 1, rec.level)
            && let rates = skill_stats(dot, Some(lv), q)
            && has_dot(&rates)
        {
            out.skill_dot_tags = dot_tags(dot, owner);
            slots.extend(skill_slots(dot, Some(lv), rates));
        }

        slots
    }
}

fn consume_delivery(
    out: &mut BuildSpec,
    slots: &mut Vec<StatSlot>,
    set: &Skill,
    owner: Option<&Skill>,
) {
    let before = slots.len();
    let mut trigger = out.fixed_trigger_rate.as_mut();
    // Only intervals of the selected hit set control its pulse rate.
    // A secondary explosion timer on a trap never replaces its primary hit rate.
    const HIT_INTERVAL_MS_STATS: &[&str] = &[
        "twister_hit_interval_ms",
        "ball_lightning_base_hit_frequency_ms",
        "rain_of_arrows_delay_per_arrow",
        "solaris_spear_pulse_delay_ms",
        "overcharged_spear_base_frequency_ms",
        "lightning_storm_hit_frequency_ms",
        "volcano_fires_projectiles_every_x_ms",
        "tornado_base_damage_interval_ms",
        "fire_storm_fireball_delay_ms",
        "base_galvanic_field_beam_delay_ms",
        "solar_orb_base_pulse_frequency_ms",
        "sand_disk_hit_frequency_ms",
        "voltaic_barrier_damage_interval_ms",
        "active_skill_damage_tick_interval_ms",
        "archon_of_chayula_tornado_attack_interval_ms",
        "blade_pillar_beam_frequency_ms",
        "cyclone_blood_coating_wave_frequency_ms",
        "perforate_drill_hit_frequency_ms",
        "world_cutter_sand_hit_frequency_ms",
        "spinning_throw_hit_frequency_ms",
        "batwing_brume_batstorm_hit_interval_ms",
        "orb_of_storms_base_bolt_frequency_ms",
    ];

    let mut interval = None;
    slots.retain(|s| {
        let id = s.stat_id.as_str();
        let native = || s.value == 1. && part_flag(set, owner, id);
        match id {
            "triggered_by_chaos_frog_explosion_chance_%" if let Some(rate) = trigger.take() => {
                *rate *= (s.value / 100.).clamp(0., 1.);
                false
            }
            MELEE_HIT | NOT_MELEE | WARCRY_DAMAGE | "is_warcry" => out.deals_no_damage || !native(),
            AREA_HIT => out.deals_no_damage || s.value != -1. || !part_flag(set, owner, id),
            "is_sand_disk_stat_set"
            | "sand_disks_use_both_hands_while_dual_wielding"
            | "is_triggered_sand_disk_blood_ground"
            | "is_blood_ground_effect_dot" => !native(),
            "number_of_projectiles_cannot_be_modified"
            | "base_modifiers_to_projectile_count_do_not_apply"
                if s.value == 1. =>
            {
                out.skill_tags |= TagMask::FIXED_PROJECTILES;
                false
            }
            _ if interval.is_none()
                && (id != "sand_disk_hit_frequency_ms" || out.is_sand_disk)
                && is_pos_finite(s.value)
                && HIT_INTERVAL_MS_STATS.contains(&id) =>
            {
                interval = Some(s.value);
                false
            }
            _ => true,
        }
    });
    if let Some(ms) = interval {
        out.hit_rate_override = Some(rate_from_ms(ms));
    }
    out.resolved_slots += before - slots.len();
}
