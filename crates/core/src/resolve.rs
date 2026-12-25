//! Pack-backed domain resolution: resolves `BuildSpec` references (`allocated_passives`,
//! `equipped_bases`, `skill_level`, `scenario.enemy_level`) against an immutable `GamePack v2`.
//! Any unknown ID, duplicate weapon slot, or missing primary scaling row is recorded explicitly
//! as an `UnsupportedEntry` (fail-closed).

use std::collections::{BTreeMap, BTreeSet};

use crate::calc::{BuildSpec, WeaponSpec};
use crate::pack::{BaseItemRecord, GamePack, ModRecord, MonsterLevelRecord, PassiveNodeRecord};
use crate::rules::UnsupportedEntry;
use crate::types::{Provenance, SlotKind, SourceDomain, SourceInstanceId, SourcePacket, StatSlot};

fn global_slot(stat_id: impl Into<String>, value: f64) -> StatSlot {
    StatSlot {
        stat_id: stat_id.into(),
        value,
        is_local: false,
    }
}

fn push_unsup(
    out: &mut Vec<UnsupportedEntry>,
    inst: impl Into<String>,
    stat_id: impl Into<String>,
    value: f64,
    reason: &str,
) {
    out.push(UnsupportedEntry {
        instance_id: SourceInstanceId(inst.into()),
        stat_id: stat_id.into(),
        value,
        reason: reason.into(),
    });
}

fn shield_local_slots(packets: &[SourcePacket]) -> impl Iterator<Item = &StatSlot> {
    packets
        .iter()
        .filter(|p| {
            matches!(
                p.domain,
                SourceDomain::Item {
                    slot: SlotKind::Shield | SlotKind::WeaponOff,
                    ..
                } | SourceDomain::Clipboard {
                    slot: SlotKind::Shield | SlotKind::WeaponOff,
                    ..
                }
            )
        })
        .flat_map(|p| &p.slots)
}

pub(crate) fn has_unresolved_pack_refs(build: &BuildSpec) -> bool {
    !build.allocated_passives.is_empty()
        || !build.equipped_bases.is_empty()
        || build.skill_level.is_some()
        || !build.linked_supports.is_empty()
        || !build.active_buffs.is_empty()
        || build.scenario.enemy_level.is_some()
}

pub(crate) fn resolve_build_with_pack(
    build: &BuildSpec,
    pack: &GamePack,
) -> (BuildSpec, Vec<UnsupportedEntry>) {
    let mut out = build.clone();
    let mut unsupported = Vec::new();

    if !build.allocated_passives.is_empty() {
        resolve_passives(&mut out, pack, &mut unsupported);
    }
    if !build.passive_attribute_choices.is_empty() || !build.socketed_jewels.is_empty() {
        resolve_passive_attachments(&mut out, pack, &mut unsupported);
    }
    if !build.equipped_bases.is_empty() {
        resolve_equipped_bases(&mut out, pack, &mut unsupported);
    }
    apply_quiver_mod_effect(&mut out);
    if !build.linked_supports.is_empty() {
        resolve_linked_supports(&mut out, pack, &mut unsupported);
    }
    if let Some((effect_id, level)) = &build.skill_level {
        resolve_skill_level(&mut out, pack, effect_id, *level, &mut unsupported);
    }
    let banner_meta = extract_banner_meta(&mut out);
    if !build.active_buffs.is_empty() {
        resolve_active_buffs(&mut out, pack, banner_meta, &mut unsupported);
    }
    if let Some(enemy_level) = build.scenario.enemy_level {
        resolve_monster_level(&mut out, pack, enemy_level, &mut unsupported);
    }

    (out, unsupported)
}

fn small_passive_multiplier(
    allocated: &[u32],
    by_id: &BTreeMap<u32, &PassiveNodeRecord>,
    overrides: &BTreeMap<u32, u32>,
) -> f64 {
    let mut seen = BTreeSet::new();
    let bonus_pct: f64 = allocated
        .iter()
        .filter(|&&id| seen.insert(id))
        .filter_map(|id| {
            let eff_id = overrides.get(id).copied().unwrap_or(*id);
            by_id.get(&eff_id)
        })
        .flat_map(|n| n.stats.iter())
        .filter(|(k, _)| k == "small_passives_effect_+%")
        .map(|(_, v)| f64::from(*v))
        .sum();
    (1.0 + bonus_pct / 100.0).max(0.0)
}

fn resolve_passives(out: &mut BuildSpec, pack: &GamePack, unsupported: &mut Vec<UnsupportedEntry>) {
    let by_graph_id: BTreeMap<u32, &PassiveNodeRecord> =
        pack.passives.iter().map(|n| (n.graph_id, n)).collect();
    let overrides: BTreeMap<u32, u32> = out.passive_variant_overrides.iter().copied().collect();
    let allocated_set: BTreeSet<u32> = out.allocated_passives.iter().copied().collect();
    let mut effective_allocated: Vec<u32> = out.allocated_passives.clone();
    for (sock_gid, anoint_gids) in &out.socketed_jewel_anoints {
        if allocated_set.contains(sock_gid) {
            effective_allocated.extend(anoint_gids.iter().copied());
        }
    }
    let small_mult = small_passive_multiplier(&effective_allocated, &by_graph_id, &overrides);
    let mut seen = BTreeSet::new();

    for &gid in &effective_allocated {
        if !seen.insert(gid) {
            continue;
        }
        let (eff_id, is_overridden) = match overrides.get(&gid) {
            Some(&ov) => (ov, true),
            None => (gid, false),
        };
        let Some(node) = by_graph_id.get(&eff_id) else {
            push_unsup(
                unsupported,
                format!("passive:{gid}"),
                format!("passive_graph_id:{eff_id}"),
                f64::from(eff_id),
                "unknown_passive_graph_id",
            );
            continue;
        };
        if node.stats.is_empty() {
            continue;
        }
        // PoE2 Hulking Form scales regular main-tree small passives only — never keystones,
        // notables, jewel sockets, ascendancy small nodes, travel attribute selection nodes,
        // or variant-overridden nodes.
        let is_attr_travel = node
            .stats
            .iter()
            .any(|(k, _)| k == "display_passive_attribute_text");
        let is_small = !is_overridden
            && !node.is_keystone
            && !node.is_notable
            && !node.is_jewel_socket
            && node.ascendancy.is_none()
            && !is_attr_travel;
        let mult = if is_small { small_mult } else { 1.0 };
        let slots: Vec<StatSlot> = node
            .stats
            .iter()
            .filter(|(k, _)| k != "small_passives_effect_+%")
            .map(|(stat_id, val)| StatSlot {
                stat_id: stat_id.clone(),
                value: if mult != 1.0 {
                    (f64::from(*val) * mult).floor()
                } else {
                    f64::from(*val)
                },
                is_local: false,
            })
            .collect();
        if slots.is_empty() {
            continue;
        }
        out.packets.push(SourcePacket {
            instance_id: SourceInstanceId(format!("passive:{gid}:{}", node.id)),
            domain: SourceDomain::Passive,
            slots,
            provenance: Provenance::default(),
        });
    }
}

fn resolve_passive_attachments(
    out: &mut BuildSpec,
    pack: &GamePack,
    unsupported: &mut Vec<UnsupportedEntry>,
) {
    let allocated: BTreeSet<u32> = out.allocated_passives.iter().copied().collect();
    let by_id: BTreeMap<u32, &PassiveNodeRecord> =
        pack.passives.iter().map(|p| (p.graph_id, p)).collect();

    let mut attr_slots = Vec::new();
    for (gid, choice) in &out.passive_attribute_choices {
        let gid = *gid;
        if !allocated.contains(&gid) {
            continue;
        }
        let Some(node) = by_id.get(&gid) else {
            push_unsup(
                unsupported,
                format!("attr_override:{gid}"),
                format!("passive_attribute_override:{gid}"),
                f64::from(gid),
                "unknown_passive_graph_id",
            );
            continue;
        };
        let Some(&(_, weight)) = node
            .stats
            .iter()
            .find(|(k, _)| k == "display_passive_attribute_text")
        else {
            push_unsup(
                unsupported,
                format!("attr_override:{gid}"),
                format!("passive_attribute_override:{gid}"),
                f64::from(gid),
                "non_attribute_passive_override",
            );
            continue;
        };
        let stat_id = match choice.as_str() {
            "str" => "base_strength",
            "dex" => "base_dexterity",
            "int" => "base_intelligence",
            "defences" | "damage" | "cost_efficiency" if !allocated.contains(&46454) => continue,
            "defences" => "global_armour_evasion_energy_shield_+%",
            "damage" => "damage_+%",
            "cost_efficiency" => "base_mana_cost_efficiency_+%",
            _ => {
                push_unsup(
                    unsupported,
                    format!("attr_override:{gid}"),
                    format!("passive_attribute_override:{gid}"),
                    f64::from(gid),
                    "invalid_attribute_override",
                );
                continue;
            }
        };
        // Travel attribute nodes are not scaled by Hulking Form.
        attr_slots.push(StatSlot {
            stat_id: stat_id.into(),
            value: 5.0 * f64::from(weight.max(1)),
            is_local: false,
        });
    }
    if !attr_slots.is_empty() {
        out.packets.push(SourcePacket {
            instance_id: SourceInstanceId("tree_attribute_overrides".into()),
            domain: SourceDomain::Passive,
            slots: attr_slots,
            provenance: Provenance::default(),
        });
    }

    let jewels = out.socketed_jewels.clone();
    for (gid, pkts) in jewels {
        if !allocated.contains(&gid) {
            continue;
        }
        if !by_id.contains_key(&gid) {
            push_unsup(
                unsupported,
                format!("socket_jewel:{gid}"),
                format!("socket_jewel:{gid}"),
                f64::from(gid),
                "unknown_passive_graph_id",
            );
            continue;
        }
        out.packets.extend(pkts);
    }
}

fn resolve_equipped_bases(
    out: &mut BuildSpec,
    pack: &GamePack,
    unsupported: &mut Vec<UnsupportedEntry>,
) {
    let bases_by_id: BTreeMap<&str, &BaseItemRecord> =
        pack.base_items.iter().map(|b| (b.id.as_str(), b)).collect();
    let mods_by_id: BTreeMap<&str, &ModRecord> =
        pack.mods.iter().map(|m| (m.id.as_str(), m)).collect();

    let mut seen_weapon_slots = BTreeSet::new();
    let equipped = out.equipped_bases.clone();
    for (idx, (slot, base_id)) in equipped.into_iter().enumerate() {
        let Some(base) = bases_by_id.get(base_id.as_str()) else {
            push_unsup(
                unsupported,
                format!("base:{idx}:{base_id}"),
                base_id,
                0.0,
                "unknown_base_item_id",
            );
            continue;
        };

        let id = base.id.as_str();
        let is_charm = id.contains("/Charms/") || id.contains("Charm");
        let slot_compatible = match slot {
            SlotKind::WeaponMain => {
                base.weapon.is_some()
                    || id.contains("/Sceptres/")
                    || id.contains("/Wands/")
                    || id.contains("/Staves/")
            }
            SlotKind::WeaponOff => {
                base.weapon.is_some()
                    || id.contains("/Shields/")
                    || id.contains("/Quivers/")
                    || id.contains("/Foci/")
                    || id.contains("/Focii/")
                    || id.contains("/Sceptres/")
                    || id.contains("/Wands/")
            }
            SlotKind::Shield => base.armour.is_some() && id.contains("/Shields/"),
            SlotKind::Armour => base.armour.is_some() && !id.contains("/Shields/"),
            SlotKind::Jewellery => {
                base.weapon.is_none()
                    && base.armour.is_none()
                    && (id.contains("/Rings/")
                        || id.contains("/Amulets/")
                        || id.contains("/Belts/"))
            }
            SlotKind::Quiver => id.contains("/Quivers/"),
            SlotKind::Flask => id.contains("/Flasks/") && !is_charm,
            SlotKind::Charm => is_charm,
            SlotKind::Jewel => id.contains("/Jewels/"),
            SlotKind::Unknown => false,
        };
        if !slot_compatible {
            push_unsup(
                unsupported,
                format!("base:{idx}:{base_id}"),
                base_id,
                0.0,
                "slot_mismatch",
            );
            continue;
        }

        let (eff_arm, eff_eva, eff_es, eff_blk) = if let Some([ov_arm, ov_eva, ov_es, ov_blk]) = out
            .item_armour_overrides
            .iter()
            .find(|(s, id, _)| *s == slot && id == &base.id)
            .map(|(_, _, v)| *v)
        {
            let base_arm = base.armour.map_or(0.0, |a| f64::from(a.armour));
            let base_eva = base.armour.map_or(0.0, |a| f64::from(a.evasion));
            let base_es = base.armour.map_or(0.0, |a| f64::from(a.energy_shield));
            let base_blk = base.armour.map_or(0.0, |a| f64::from(a.block));
            (
                if ov_arm > 0.0 { ov_arm } else { base_arm },
                if ov_eva > 0.0 { ov_eva } else { base_eva },
                if ov_es > 0.0 { ov_es } else { base_es },
                if ov_blk > 0.0 { ov_blk } else { base_blk },
            )
        } else if let Some(arm) = base.armour {
            (
                f64::from(arm.armour.max(0)),
                f64::from(arm.evasion.max(0)),
                f64::from(arm.energy_shield.max(0)),
                f64::from(arm.block.max(0)),
            )
        } else {
            (0.0, 0.0, 0.0, 0.0)
        };
        if eff_arm > 0.0 || eff_eva > 0.0 || eff_es > 0.0 {
            out.base_armour += eff_arm;
            out.base_evasion += eff_eva;
            out.base_es += eff_es;
            out.resolved_slot_defences
                .push((slot, base.id.clone(), [eff_arm, eff_eva, eff_es]));
        }
        if eff_blk > 0.0 && matches!(slot, SlotKind::Shield | SlotKind::WeaponOff) {
            // If no header block override was provided, apply local shield block mods before global block %.
            let has_hdr_blk = out
                .item_armour_overrides
                .iter()
                .find(|(s, id, _)| *s == slot && id == &base.id)
                .is_some_and(|(_, _, v)| v[3] > 0.0);
            let final_blk = if has_hdr_blk {
                eff_blk
            } else {
                let mut local_flat = 0.0_f64;
                let mut local_inc = 0.0_f64;
                for s in shield_local_slots(&out.packets) {
                    if s.stat_id == "local_additional_block_chance_%" {
                        local_flat += s.value;
                    } else if s.stat_id == "local_block_chance_+%" {
                        local_inc += s.value;
                    }
                }
                ((eff_blk + local_flat) * (1.0 + local_inc / 100.0).max(0.0)).floor()
            };
            out.base_block_chance = out.base_block_chance.max(final_blk);
        }

        if let Some(wp) = base.weapon
            && matches!(slot, SlotKind::WeaponMain | SlotKind::WeaponOff)
        {
            if !seen_weapon_slots.insert(slot) {
                push_unsup(
                    unsupported,
                    format!("base:{idx}:{base_id}"),
                    base_id.clone(),
                    0.0,
                    "duplicate_weapon_slot",
                );
                continue;
            }
            let base_aps = if wp.speed_ms > 0 {
                1000.0 / f64::from(wp.speed_ms)
            } else {
                1.0
            };
            if let Some(existing) = out.weapons.iter_mut().find(|w| w.slot == slot) {
                existing.base_phys_min = f64::from(wp.damage_min);
                existing.base_phys_max = f64::from(wp.damage_max);
                existing.base_aps = base_aps;
                existing.base_crit_pct = f64::from(wp.crit_chance) / 100.0;
            } else {
                out.weapons.push(WeaponSpec {
                    slot,
                    base_phys_min: f64::from(wp.damage_min),
                    base_phys_max: f64::from(wp.damage_max),
                    base_aps,
                    base_crit_pct: f64::from(wp.crit_chance) / 100.0,
                    ignore_poison_cap: false,
                    base_poison_dps: 0.0,
                });
            }
        }

        if out.skip_base_implicits {
            continue;
        }
        for mod_id in &base.implicit_mods {
            let Some(m) = mods_by_id.get(mod_id.as_str()) else {
                push_unsup(
                    unsupported,
                    format!("implicit:{idx}:{base_id}:{mod_id}"),
                    mod_id.clone(),
                    0.0,
                    "unknown_implicit_mod_id",
                );
                continue;
            };
            if m.stats.is_empty() {
                continue;
            }
            let slots = m
                .stats
                .iter()
                .map(|s| StatSlot {
                    stat_id: s.stat_id.clone(),
                    value: f64::from(s.max),
                    is_local: s.is_local,
                })
                .collect();
            out.packets.push(SourcePacket {
                instance_id: SourceInstanceId(format!(
                    "implicit:{idx}:{slot:?}:{base_id}:{mod_id}"
                )),
                domain: SourceDomain::Item {
                    slot,
                    is_local_section: false,
                },
                slots,
                provenance: Provenance::default(),
            });
        }
    }
}

fn resolve_skill_level(
    out: &mut BuildSpec,
    pack: &GamePack,
    effect_id: &str,
    level: u16,
    unsupported: &mut Vec<UnsupportedEntry>,
) {
    let Ok(base_idx) = pack.skill_levels.binary_search_by(|r| {
        r.effect_id
            .as_str()
            .cmp(effect_id)
            .then(r.level.cmp(&level))
    }) else {
        push_unsup(
            unsupported,
            format!("skill:{effect_id}:{level}"),
            format!("skill_level:{effect_id}:{level}"),
            f64::from(level),
            "unknown_skill_level",
        );
        return;
    };
    let base_rec = &pack.skill_levels[base_idx];

    // Look up the primary SkillStatSetRecord before computing `+Level to Skills` bonuses so
    // classification uses official ActiveSkillTypes from GamePack.
    let primary_set = pack
        .skill_sets
        .iter()
        .find(|s| s.effect_id == effect_id && s.is_primary);
    if let Some(set) = primary_set {
        out.active_skill_types = set.skill_types.clone();
    }
    let skill_types = primary_set.map_or(&[][..], |s| s.skill_types.as_slice());
    let is_type = |t: &str| {
        if !skill_types.is_empty() {
            skill_types.iter().any(|st| st.eq_ignore_ascii_case(t))
        } else {
            let spell = base_rec.level_stats.iter().any(|(k, _)| {
                k.starts_with("spell_minimum_base_") || k.starts_with("spell_maximum_base_")
            });
            let ranged = out.equipped_bases.iter().any(|(s, id)| {
                *s == SlotKind::WeaponMain && (id.contains("/Bows/") || id.contains("/Crossbows/"))
            });
            match t {
                "Spell" => spell,
                "Attack" => !spell,
                "Melee" => !spell && !ranged,
                "Projectile" | "Bow" => ranged,
                _ => false,
            }
        }
    };
    let mut bonus_levels: i32 = 0;
    for pkt in &mut out.packets {
        let inst = pkt.instance_id.clone();
        pkt.slots.retain(|slot| {
            let Some(stem) = slot.stat_id.strip_suffix("_skill_gem_level_+") else {
                return true;
            };
            let applies = match stem {
                "all" | "global" | "supported_active" => true,
                "spell" | "attack" | "melee" | "projectile" | "minion" | "bow" => is_type(stem),
                _ if stem.ends_with("_spell") => {
                    is_type("Spell") && is_type(&stem[..stem.len() - 6])
                }
                _ => match stem
                    .strip_prefix("all_")
                    .or_else(|| stem.strip_prefix("supported_"))
                {
                    Some(elem @ ("fire" | "cold" | "lightning" | "chaos" | "physical")) => {
                        is_type(elem)
                    }
                    _ => return true,
                },
            };
            if applies {
                if !slot.value.is_finite()
                    || (slot.value - slot.value.round()).abs() > 1e-9
                    || slot.value.abs() > 100.0
                {
                    push_unsup(
                        unsupported,
                        inst.0.clone(),
                        slot.stat_id.clone(),
                        slot.value,
                        "invalid_skill_level_bonus",
                    );
                } else {
                    bonus_levels = bonus_levels.saturating_add(slot.value.round() as i32);
                }
            }
            false
        });
    }
    out.packets.retain(|p| !p.slots.is_empty());

    let Some(target_i32) = i32::from(level).checked_add(bonus_levels) else {
        push_unsup(
            unsupported,
            format!("skill:{effect_id}:{level}"),
            format!("skill_level:{effect_id}:{level}"),
            f64::from(bonus_levels),
            "invalid_skill_level_bonus",
        );
        return;
    };
    if target_i32 <= 0 {
        push_unsup(
            unsupported,
            format!("skill:{effect_id}:{level}"),
            format!("skill_level:{effect_id}:{level}"),
            f64::from(target_i32),
            "unknown_skill_level",
        );
        return;
    }
    let rec = if target_i32 != i32::from(level) {
        let start = pack
            .skill_levels
            .partition_point(|r| r.effect_id.as_str() < effect_id);
        let end = pack
            .skill_levels
            .partition_point(|r| r.effect_id.as_str() <= effect_id);
        let slice = &pack.skill_levels[start..end];
        let clamped = target_i32.clamp(
            i32::from(slice.first().map_or(level, |r| r.level)),
            i32::from(slice.last().map_or(level, |r| r.level)),
        ) as u16;
        match slice.binary_search_by_key(&clamped, |r| r.level) {
            Ok(idx) => &slice[idx],
            Err(_) => {
                push_unsup(
                    unsupported,
                    format!("skill:{effect_id}:{clamped}"),
                    format!("skill_level:{effect_id}:{clamped}"),
                    f64::from(clamped),
                    "unknown_skill_level",
                );
                return;
            }
        }
    } else {
        base_rec
    };

    // Check if the skill level carries universal spell base damage stats.
    let avg_pair = |min_id: &str, max_id: &str| -> f64 {
        let min_v = rec
            .level_stats
            .iter()
            .find(|(k, _)| k == min_id)
            .map_or(0.0, |(_, v)| f64::from(*v));
        let max_v = rec
            .level_stats
            .iter()
            .find(|(k, _)| k == max_id)
            .map_or(min_v, |(_, v)| f64::from(*v));
        (min_v + max_v) * 0.5
    };
    let [
        spell_phys,
        spell_fire,
        spell_cold,
        spell_lightning,
        spell_chaos,
    ] = [
        (
            "spell_minimum_base_physical_damage",
            "spell_maximum_base_physical_damage",
        ),
        (
            "spell_minimum_base_fire_damage",
            "spell_maximum_base_fire_damage",
        ),
        (
            "spell_minimum_base_cold_damage",
            "spell_maximum_base_cold_damage",
        ),
        (
            "spell_minimum_base_lightning_damage",
            "spell_maximum_base_lightning_damage",
        ),
        (
            "spell_minimum_base_chaos_damage",
            "spell_maximum_base_chaos_damage",
        ),
    ]
    .map(|(min_id, max_id)| avg_pair(min_id, max_id));
    let has_spell_dmg =
        (spell_phys + spell_fire + spell_cold + spell_lightning + spell_chaos) > 0.0;

    let is_no_damage = primary_set.is_some_and(|s| {
        s.implicit_stats
            .iter()
            .any(|k| k == "base_deal_no_damage" || k == "display_statset_no_hit_damage")
    });
    if has_spell_dmg {
        let cast_rate = if rec.cast_time_ms > 0 {
            1000.0 / f64::from(rec.cast_time_ms)
        } else {
            1.0
        };
        let base_crit_pct = rec
            .spell_crit_chance
            .map_or(0.0, |bp| f64::from(bp) / 100.0);
        out.spell_base = Some(crate::calc::SpellSpec {
            base_phys: spell_phys,
            base_fire: spell_fire,
            base_cold: spell_cold,
            base_lightning: spell_lightning,
            base_chaos: spell_chaos,
            base_cast_rate: cast_rate,
            base_crit_pct,
        });
    } else if is_no_damage && rec.base_multiplier.is_none() {
        out.deals_no_damage = true;
    } else {
        match rec.base_multiplier {
            Some(bm) => {
                let mult = (1.0 + f64::from(bm) / 10_000.0).max(0.0);
                out.skill_base_multiplier = Some(mult);
            }
            None => {
                push_unsup(
                    unsupported,
                    format!("skill:{effect_id}:{level}"),
                    format!("skill_level:{effect_id}:{level}"),
                    f64::from(level),
                    "missing_primary_skill_base_multiplier",
                );
            }
        }
        // Data-driven off-hand shield attack base damage (Shield Wall, Shield Charge, Shield Block):
        // uses skill level's native `off_hand_weapon_*` + `per_15`/`per_5_shield_armour` stats.
        let lv_stat = |id: &str| {
            rec.level_stats
                .iter()
                .find(|(k, _)| k == id)
                .map_or(0.0, |(_, v)| f64::from(*v))
        };
        let oh_min = lv_stat("off_hand_weapon_minimum_physical_damage");
        let oh_max = lv_stat("off_hand_weapon_maximum_physical_damage").max(oh_min);
        let sh15_min = lv_stat("off_hand_minimum_added_physical_damage_per_15_shield_armour");
        let sh15_max =
            lv_stat("off_hand_maximum_added_physical_damage_per_15_shield_armour").max(sh15_min);
        let sh5_min = lv_stat("off_hand_minimum_added_physical_damage_per_5_shield_armour");
        let sh5_max =
            lv_stat("off_hand_maximum_added_physical_damage_per_5_shield_armour").max(sh5_min);
        if oh_max > 0.0 || sh15_max > 0.0 || sh5_max > 0.0 {
            let has_shield = out.equipped_bases.iter().any(|(s, id)| {
                matches!(s, SlotKind::Shield | SlotKind::WeaponOff) && id.contains("/Shields/")
            });
            if !has_shield {
                out.weapons.clear();
            } else {
                let mut shield_armour = 0.0_f64;
                let mut has_armour_override = false;
                for (s, id, d) in &out.resolved_slot_defences {
                    if matches!(s, SlotKind::Shield | SlotKind::WeaponOff)
                        && id.contains("/Shields/")
                    {
                        shield_armour += d[0];
                        if out
                            .item_armour_overrides
                            .iter()
                            .any(|(os, oid, od)| os == s && oid == id && od[0] > 0.0)
                        {
                            has_armour_override = true;
                        }
                    }
                }
                if !has_armour_override {
                    let mut local_flat = 0.0_f64;
                    let mut local_inc = 0.0_f64;
                    for sl in shield_local_slots(&out.packets) {
                        match sl.stat_id.as_str() {
                            "local_base_physical_damage_reduction_rating" | "local_base_armour" => {
                                local_flat += sl.value;
                            }
                            "local_physical_damage_reduction_rating_+%"
                            | "local_armour_and_evasion_+%"
                            | "local_armour_and_energy_shield_+%"
                            | "local_armour_evasion_and_energy_shield_+%" => local_inc += sl.value,
                            _ => {}
                        }
                    }
                    shield_armour =
                        ((shield_armour + local_flat) * (1.0 + local_inc / 100.0)).max(0.0);
                }
                let steps15 = (shield_armour / 15.0).floor().max(0.0);
                let steps5 = (shield_armour / 5.0).floor().max(0.0);
                let base_aps = if rec.attack_time_ms > 0 {
                    1000.0 / f64::from(rec.attack_time_ms)
                } else {
                    1.0
                };
                let base_crit_pct = rec
                    .attack_crit_chance
                    .map_or(5.0, |bp| f64::from(bp) / 100.0);
                out.weapons = vec![WeaponSpec {
                    slot: SlotKind::Shield,
                    base_phys_min: oh_min + sh15_min * steps15 + sh5_min * steps5,
                    base_phys_max: oh_max + sh15_max * steps15 + sh5_max * steps5,
                    base_aps,
                    base_crit_pct,
                    ignore_poison_cap: false,
                    base_poison_dps: 0.0,
                }];
                out.weapon_quality = [0.0, 0.0];
            }
        }
    }
    // AttackSpeedMultiplier in PoE2 GrantedEffectsPerLevel is a percentage delta (e.g. -25 => 0.75x, +40 => 1.40x, 0 => 1.0x).
    let aps_mult = (1.0 + f64::from(rec.attack_speed_multiplier) / 100.0).max(0.0);
    out.skill_attack_speed_multiplier = Some(aps_mult);
    out.skill_added_attack_time_ms =
        (rec.added_attack_time_ms > 0).then(|| f64::from(rec.added_attack_time_ms));

    // Inject active skill's primary skill-set `constant_stats` (e.g. skill-phase conversions like
    // `active_skill_base_physical_damage_%_to_convert_to_lightning`) into `SourceDomain::Skill`.
    if let Some(set) = primary_set {
        if set
            .implicit_stats
            .iter()
            .any(|s| s == "display_skill_hits_with_both_weapons_when_dual_wielding")
        {
            out.dual_wield_mode = crate::calc::DualWieldMode::Simultaneous;
        }
        let mut slots: Vec<StatSlot> = set
            .constant_stats
            .iter()
            .map(|(sid, val)| StatSlot {
                stat_id: sid.clone(),
                value: *val,
                is_local: false,
            })
            .collect();
        for (sid, val) in &rec.level_stats {
            if !sid.starts_with("spell_minimum_base_")
                && !sid.starts_with("spell_maximum_base_")
                && !matches!(
                    sid.as_str(),
                    "off_hand_weapon_minimum_physical_damage"
                        | "off_hand_weapon_maximum_physical_damage"
                        | "off_hand_minimum_added_physical_damage_per_15_shield_armour"
                        | "off_hand_maximum_added_physical_damage_per_15_shield_armour"
                        | "off_hand_minimum_added_physical_damage_per_5_shield_armour"
                        | "off_hand_maximum_added_physical_damage_per_5_shield_armour"
                )
            {
                slots.push(StatSlot {
                    stat_id: sid.clone(),
                    value: f64::from(*val),
                    is_local: false,
                });
            }
        }
        if !slots.is_empty() {
            out.packets.push(SourcePacket {
                instance_id: SourceInstanceId(format!("active_skill:{effect_id}:{level}")),
                domain: SourceDomain::Skill {
                    effect_id: set.effect_id.clone(),
                    set_id: set.set_id.clone(),
                },
                slots,
                provenance: Provenance {
                    entity_id: effect_id.to_owned(),
                    raw_text: None,
                    origin: crate::types::StatOrigin::Authored,
                },
            });
        }
    }
}

fn resolve_linked_supports(
    out: &mut BuildSpec,
    pack: &GamePack,
    unsupported: &mut Vec<UnsupportedEntry>,
) {
    let mut seen = BTreeSet::new();
    for (idx, sup_id) in out.linked_supports.clone().into_iter().enumerate() {
        if !seen.insert(sup_id.clone()) {
            continue;
        }
        let Some(set) = pack
            .skill_sets
            .iter()
            .find(|s| s.effect_id == sup_id && s.is_primary)
        else {
            push_unsup(
                unsupported,
                format!("linked_support:{idx}:{sup_id}"),
                sup_id,
                0.0,
                "unknown_linked_support",
            );
            continue;
        };
        let mut slots: Vec<StatSlot> = set
            .constant_stats
            .iter()
            .map(|(sid, val)| StatSlot {
                stat_id: sid.clone(),
                value: *val,
                is_local: false,
            })
            .collect();
        for imp in &set.implicit_stats {
            if imp == "all_damage_gained_as_cold_instead" {
                slots.push(StatSlot {
                    stat_id: imp.clone(),
                    value: 1.0,
                    is_local: false,
                });
            }
        }
        if slots.is_empty() {
            continue;
        }
        out.packets.push(SourcePacket {
            instance_id: SourceInstanceId(format!("linked_support:{idx}:{sup_id}")),
            domain: SourceDomain::Skill {
                effect_id: set.effect_id.clone(),
                set_id: set.set_id.clone(),
            },
            slots,
            provenance: Provenance {
                entity_id: sup_id,
                raw_text: None,
                origin: crate::types::StatOrigin::Authored,
            },
        });
    }
}

/// Extracts and strips banner meta-stats unconditionally so they never appear as unmapped.
fn extract_banner_meta(out: &mut BuildSpec) -> [f64; 5] {
    const KEYS: [&str; 5] = [
        "banner_aura_effect_+%",
        "defiance_banner_aura_effect_+%",
        "war_banner_aura_effect_+%",
        "dread_banner_aura_effect_+%",
        "base_banner_resist_all_elements_%_to_apply",
    ];
    let mut m = [0.0_f64; 5];
    for pkt in &mut out.packets {
        pkt.slots.retain(|s| {
            if let Some(i) = KEYS.iter().position(|&k| k == s.stat_id) {
                m[i] += s.value;
                false
            } else {
                true
            }
        });
    }
    out.packets.retain(|p| !p.slots.is_empty());
    m
}

/// Resolves enabled secondary buffs, reservation skills, banners, auras, and curses strictly
/// from `GamePack` metadata (`skill_types` + `constant_stats` + `level_stats`).
/// Zero per-skill math branches: native buff stats pass directly into `ModStore`, while enemy
/// curses apply `CurseEffect` scaling and strongest-wins up to `CurseLimit`.
fn resolve_active_buffs(
    out: &mut BuildSpec,
    pack: &GamePack,
    banner_meta: [f64; 5],
    unsupported: &mut Vec<UnsupportedEntry>,
) {
    use crate::rules::{ConditionKey as C, ScenarioVar as V};

    let mut seen = BTreeSet::new();
    let banner_planted = out.scenario.conditions.contains(&C::BannerPlanted);
    let banner_valour = out
        .scenario
        .vars
        .get(&V::BannerValour)
        .copied()
        .unwrap_or(0.0)
        .clamp(0.0, 100.0);
    let [
        generic_banner_eff,
        defiance_banner_eff,
        war_banner_eff,
        dread_banner_eff,
        banner_resist_all,
    ] = banner_meta;

    let sum_stat = |id: &str| -> f64 {
        out.packets
            .iter()
            .flat_map(|p| &p.slots)
            .filter(|s| s.stat_id == id)
            .map(|s| s.value)
            .sum()
    };
    let aura_eff = sum_stat("aura_effect_+%");
    let aura_mult = (1.0 + aura_eff / 100.0).max(0.0);
    let curse_mult = (1.0 + sum_stat("curse_effect_+%") / 100.0).max(0.0);
    let curse_limit = (1.0 + sum_stat("number_of_additional_curses_allowed")).max(0.0) as usize;

    let mut max_banner_aura_mult: Option<f64> = None;
    let mut active_curses: Vec<[f64; 5]> = Vec::new();

    for (eff, lvl) in out.active_buffs.clone() {
        if !seen.insert(eff.clone()) {
            continue;
        }
        let Some(ss) = pack
            .skill_sets
            .iter()
            .find(|s| s.effect_id == eff && s.is_primary)
        else {
            push_unsup(
                unsupported,
                format!("active_buff:{eff}:{lvl}"),
                format!("active_buff:{eff}"),
                f64::from(lvl),
                "unknown_active_buff",
            );
            continue;
        };
        let Ok(lv_idx) = pack.skill_levels.binary_search_by(|r| {
            r.effect_id
                .as_str()
                .cmp(eff.as_str())
                .then(r.level.cmp(&lvl))
        }) else {
            push_unsup(
                unsupported,
                format!("active_buff:{eff}:{lvl}"),
                format!("active_buff:{eff}:{lvl}"),
                f64::from(lvl),
                "unknown_skill_level",
            );
            continue;
        };
        let lv_rec = &pack.skill_levels[lv_idx];
        let has_type = |t: &str| ss.skill_types.iter().any(|st| st.eq_ignore_ascii_case(t));

        let is_banner = has_type("Banner");
        if is_banner && !banner_planted {
            continue;
        }
        let is_curse = has_type("AppliesCurse");
        let is_aura = has_type("Aura")
            && !is_banner
            && !is_curse
            && !ss.implicit_stats.iter().any(|s| s == "curse_apply_as_aura");

        if eff.starts_with("HeraldOf") {
            out.scenario.conditions.insert(C::AffectedByHerald);
            if has_type("Fire") {
                out.scenario.conditions.insert(C::AffectedByHeraldAsh);
            }
            if has_type("Cold") {
                out.scenario.conditions.insert(C::AffectedByHeraldIce);
            }
            if has_type("Lightning") {
                out.scenario.conditions.insert(C::AffectedByHeraldThunder);
            }
        }

        let buff_scale = if is_banner {
            let specific = if eff.starts_with("DefianceBanner") {
                defiance_banner_eff
            } else if eff.starts_with("WarBanner") {
                war_banner_eff
            } else if eff.starts_with("DreadBanner") {
                dread_banner_eff
            } else {
                0.0
            };
            let mult = (1.0
                + (banner_valour * 2.0 + aura_eff + generic_banner_eff + specific) / 100.0)
                .max(0.0);
            max_banner_aura_mult = Some(max_banner_aura_mult.map_or(mult, |m| m.max(mult)));
            mult
        } else if is_aura {
            aura_mult
        } else {
            1.0
        };

        // Clamp scenario stack counters against the skill's own maximums from GamePack.
        for (sid, val) in &ss.constant_stats {
            match sid.as_str() {
                "wind_dancer_maximum_number_of_stages" => {
                    if let Some(v) = out.scenario.vars.get_mut(&V::WindDancerStacks) {
                        *v = v.clamp(0.0, val.max(0.0));
                    }
                }
                "scavenged_plating_maximum_stacks_display" => {
                    if let Some(v) = out.scenario.vars.get_mut(&V::ScavengedPlatingStacks) {
                        *v = v.clamp(0.0, val.max(0.0));
                    }
                }
                _ => {}
            }
        }

        let mut slots: Vec<StatSlot> = Vec::new();
        let mut curse_res = [0.0_f64; 5];
        let all_stats = ss
            .constant_stats
            .iter()
            .map(|(k, v)| (k.as_str(), *v))
            .chain(
                lv_rec
                    .level_stats
                    .iter()
                    .map(|(k, v)| (k.as_str(), f64::from(*v))),
            );

        for (sid, val) in all_stats {
            if is_curse {
                let scaled = val.signum() * (val.abs() * curse_mult).floor();
                if let Some(stem) = sid
                    .strip_prefix("base_skill_buff_")
                    .and_then(|s| s.strip_suffix("_resistance_%_to_apply"))
                {
                    match stem {
                        "all_elements" => curse_res[1..=3].iter_mut().for_each(|r| *r += scaled),
                        "fire_damage" => curse_res[1] += scaled,
                        "cold_damage" => curse_res[2] += scaled,
                        "lightning_damage" => curse_res[3] += scaled,
                        "chaos_damage" => curse_res[4] += scaled,
                        _ => {}
                    }
                }
                continue;
            }
            if let Some(body) = sid
                .strip_prefix("base_skill_buff_")
                .and_then(|s| s.strip_suffix("_to_apply"))
            {
                let scaled = if (buff_scale - 1.0).abs() > 1e-9 {
                    (val * buff_scale).floor()
                } else {
                    val
                };
                match body {
                    "fire_damage_resistance_%"
                    | "cold_damage_resistance_%"
                    | "lightning_damage_resistance_%"
                    | "chaos_damage_resistance_%" => {
                        slots.push(global_slot(format!("base_{body}"), scaled));
                    }
                    "all_elements_resistance_%" => {
                        slots.push(global_slot("base_resist_all_elements_%", scaled));
                    }
                    "armour_evasion_+%_final" => {
                        slots.push(global_slot(
                            "physical_damage_reduction_rating_+%_final",
                            scaled,
                        ));
                        slots.push(global_slot("evasion_rating_+%_final", scaled));
                    }
                    "attack_damage_+%_final" => {
                        slots.push(global_slot("support_attack_damage_+%_final", scaled));
                    }
                    "banner_attack_speed_+%" => slots.push(global_slot("attack_speed_+%", scaled)),
                    "additional_maximum_all_elemental_resistances_%" => {
                        slots.push(global_slot(body, scaled));
                    }
                    _ => {}
                }
            } else if matches!(
                sid,
                "archmage_all_damage_%_to_gain_as_lightning_to_grant_to_non_channelling_spells_per_100_max_mana"
                    | "charge_mastery_skill_speed_+%_with_frenzy_charges"
                    | "charge_mastery_crit_chance_+%_with_power_charges"
                    | "charge_mastery_armour_evasion_energy_shield_+%_final_with_endurance_charges"
                    | "wind_dancer_evasion_rating_+%_final_per_stage"
                    | "scavenged_plating_armour_+%_final_per_stack"
                    | "trinity_damage_+%_final_to_grant_per_50_resonance"
            ) {
                if sid == "trinity_damage_+%_final_to_grant_per_50_resonance"
                    && let Some(v) = out.scenario.vars.get_mut(&V::TrinityResonance)
                {
                    *v = v.clamp(0.0, 300.0);
                }
                slots.push(global_slot(sid, val));
            }
        }

        if is_curse && curse_res.iter().any(|&v| v != 0.0) {
            active_curses.push(curse_res);
        }
        if !slots.is_empty() {
            out.packets.push(SourcePacket {
                instance_id: SourceInstanceId(format!("active_buff:{eff}:{lvl}")),
                domain: SourceDomain::Skill {
                    effect_id: ss.effect_id.clone(),
                    set_id: ss.set_id.clone(),
                },
                slots,
                provenance: Provenance {
                    entity_id: eff,
                    raw_text: None,
                    origin: crate::types::StatOrigin::Authored,
                },
            });
        }
    }

    // Apply up to `curse_limit` strongest curses (highest total resistance reduction).
    active_curses.sort_by(|a, b| {
        let sa: f64 = a.iter().map(|v| v.abs()).sum();
        let sb: f64 = b.iter().map(|v| v.abs()).sum();
        sb.total_cmp(&sa)
    });
    for c in active_curses.into_iter().take(curse_limit) {
        for (dst, delta) in out.scenario.enemy_resists.iter_mut().zip(c) {
            *dst += delta;
        }
    }

    if let Some(max_mult) = max_banner_aura_mult
        && banner_resist_all > 0.0
    {
        out.packets.push(SourcePacket {
            instance_id: SourceInstanceId("active_buff:banner_resist_all".into()),
            domain: SourceDomain::Skill {
                effect_id: "BannerResistAll".into(),
                set_id: "primary".into(),
            },
            slots: vec![StatSlot {
                stat_id: "base_resist_all_elements_%".into(),
                value: (banner_resist_all * max_mult).floor(),
                is_local: false,
            }],
            provenance: Provenance {
                entity_id: "BannerResistAll".into(),
                raw_text: None,
                origin: crate::types::StatOrigin::Authored,
            },
        });
    }
}

/// Scales equipped quiver packets (including base implicits and `WeaponOff` quivers) by total
/// `quiver_mod_effect_+%` from passives/gear, then strips the consumed meta-stat so it does not
/// need a dummy rule binding.
fn apply_quiver_mod_effect(out: &mut BuildSpec) {
    let mut pct = 0.0_f64;
    for pkt in &mut out.packets {
        pkt.slots.retain(|s| {
            if s.stat_id == "quiver_mod_effect_+%" {
                pct += s.value;
                false
            } else {
                true
            }
        });
    }
    out.packets.retain(|p| !p.slots.is_empty());
    if pct <= 0.0 {
        return;
    }
    let offhand_is_quiver = out
        .equipped_bases
        .iter()
        .any(|(s, id)| *s == SlotKind::WeaponOff && id.contains("/Quivers/"));
    let mult = 1.0 + pct / 100.0;
    for pkt in &mut out.packets {
        let is_quiver = match pkt.domain {
            SourceDomain::Clipboard { slot, .. } | SourceDomain::Item { slot, .. } => {
                slot == SlotKind::Quiver || (offhand_is_quiver && slot == SlotKind::WeaponOff)
            }
            _ => false,
        };
        if is_quiver {
            for s in &mut pkt.slots {
                s.value = (s.value * mult + 1e-9).floor();
            }
        }
    }
}

fn resolve_monster_level(
    out: &mut BuildSpec,
    pack: &GamePack,
    level: u16,
    unsupported: &mut Vec<UnsupportedEntry>,
) {
    let found: Option<&MonsterLevelRecord> = pack
        .monster_levels
        .binary_search_by_key(&level, |m| m.level)
        .ok()
        .map(|i| &pack.monster_levels[i]);
    let Some(m) = found else {
        push_unsup(
            unsupported,
            format!("monster:{level}"),
            format!("monster_level:{level}"),
            f64::from(level),
            "unknown_monster_level",
        );
        return;
    };
    if out.scenario.enemy_armour == 0.0 {
        out.scenario.enemy_armour = f64::from(m.armour.max(0));
    }
    if out.scenario.enemy_accuracy.is_none() {
        out.scenario.enemy_accuracy = Some(f64::from(m.accuracy.max(0)));
    }
    if out.scenario.enemy_evasion.is_none() {
        out.scenario.enemy_evasion = Some(f64::from(m.evasion.max(0)));
    }
    if out.scenario.enemy_hit_damage.is_none() && m.damage > 0.0 {
        out.scenario.enemy_hit_damage = Some([m.damage, 0.0, 0.0, 0.0, 0.0]);
    }
    if out.scenario.enemy_ailment_threshold.is_none() && m.ailment_threshold > 0 {
        out.scenario.enemy_ailment_threshold = Some(f64::from(m.ailment_threshold));
    }
}
