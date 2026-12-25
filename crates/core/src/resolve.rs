//! Pack-backed domain resolution: resolves `BuildSpec` references (`allocated_passives`,
//! `equipped_bases`, `skill_level`, `scenario.enemy_level`) against an immutable `GamePack v2`.
//! Any unknown ID, duplicate weapon slot, or missing primary scaling row is recorded explicitly
//! as an `UnsupportedEntry` (fail-closed).

use std::collections::{BTreeMap, BTreeSet};

use crate::calc::{BuildSpec, WeaponSpec};
use crate::pack::{BaseItemRecord, GamePack, ModRecord, MonsterLevelRecord, PassiveNodeRecord};
use crate::rules::UnsupportedEntry;
use crate::types::{Provenance, SlotKind, SourceDomain, SourceInstanceId, SourcePacket, StatSlot};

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
    if let Some((effect_id, level)) = &build.skill_level {
        resolve_skill_level(&mut out, pack, effect_id, *level, &mut unsupported);
    }
    if !build.linked_supports.is_empty() {
        resolve_linked_supports(&mut out, pack, &mut unsupported);
    }
    if !build.active_buffs.is_empty() {
        resolve_active_buffs(&mut out, pack, &mut unsupported);
    }
    if let Some(enemy_level) = build.scenario.enemy_level {
        resolve_monster_level(&mut out, pack, enemy_level, &mut unsupported);
    }

    (out, unsupported)
}

fn small_passive_multiplier(allocated: &[u32], by_id: &BTreeMap<u32, &PassiveNodeRecord>) -> f64 {
    let mut seen = BTreeSet::new();
    let bonus_pct: f64 = allocated
        .iter()
        .filter(|&&id| seen.insert(id))
        .filter_map(|id| by_id.get(id))
        .flat_map(|n| n.stats.iter())
        .filter(|(k, _)| k == "small_passives_effect_+%")
        .map(|(_, v)| f64::from(*v))
        .sum();
    (1.0 + bonus_pct / 100.0).max(0.0)
}

fn resolve_passives(out: &mut BuildSpec, pack: &GamePack, unsupported: &mut Vec<UnsupportedEntry>) {
    let by_graph_id: BTreeMap<u32, &PassiveNodeRecord> =
        pack.passives.iter().map(|n| (n.graph_id, n)).collect();
    let small_mult = small_passive_multiplier(&out.allocated_passives, &by_graph_id);
    let mut seen = BTreeSet::new();

    for &gid in &out.allocated_passives {
        if !seen.insert(gid) {
            continue;
        }
        let Some(node) = by_graph_id.get(&gid) else {
            unsupported.push(UnsupportedEntry {
                instance_id: SourceInstanceId(format!("passive:{gid}")),
                stat_id: format!("passive_graph_id:{gid}"),
                value: f64::from(gid),
                reason: "unknown_passive_graph_id".into(),
            });
            continue;
        };
        if node.stats.is_empty() {
            continue;
        }
        // PoE2 Hulking Form scales regular main-tree small passives only — never keystones,
        // notables, jewel sockets, ascendancy small nodes, or travel attribute selection nodes.
        let is_attr_travel = node
            .stats
            .iter()
            .any(|(k, _)| k == "display_passive_attribute_text");
        let is_small = !node.is_keystone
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
            unsupported.push(UnsupportedEntry {
                instance_id: SourceInstanceId(format!("attr_override:{gid}")),
                stat_id: format!("passive_attribute_override:{gid}"),
                value: f64::from(gid),
                reason: "unknown_passive_graph_id".into(),
            });
            continue;
        };
        let Some(&(_, weight)) = node
            .stats
            .iter()
            .find(|(k, _)| k == "display_passive_attribute_text")
        else {
            unsupported.push(UnsupportedEntry {
                instance_id: SourceInstanceId(format!("attr_override:{gid}")),
                stat_id: format!("passive_attribute_override:{gid}"),
                value: f64::from(gid),
                reason: "non_attribute_passive_override".into(),
            });
            continue;
        };
        let stat_id = match choice.as_str() {
            "str" => "base_strength",
            "dex" => "base_dexterity",
            "int" => "base_intelligence",
            _ => {
                unsupported.push(UnsupportedEntry {
                    instance_id: SourceInstanceId(format!("attr_override:{gid}")),
                    stat_id: format!("passive_attribute_override:{gid}"),
                    value: f64::from(gid),
                    reason: "invalid_attribute_override".into(),
                });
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
            unsupported.push(UnsupportedEntry {
                instance_id: SourceInstanceId(format!("socket_jewel:{gid}")),
                stat_id: format!("socket_jewel:{gid}"),
                value: f64::from(gid),
                reason: "unknown_passive_graph_id".into(),
            });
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
            unsupported.push(UnsupportedEntry {
                instance_id: SourceInstanceId(format!("base:{idx}:{base_id}")),
                stat_id: base_id,
                value: 0.0,
                reason: "unknown_base_item_id".into(),
            });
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
            unsupported.push(UnsupportedEntry {
                instance_id: SourceInstanceId(format!("base:{idx}:{base_id}")),
                stat_id: base_id,
                value: 0.0,
                reason: "slot_mismatch".into(),
            });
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
                for pkt in &out.packets {
                    let is_shield_pkt = matches!(
                        pkt.domain,
                        SourceDomain::Clipboard {
                            slot: SlotKind::Shield | SlotKind::WeaponOff,
                            ..
                        } | SourceDomain::Item {
                            slot: SlotKind::Shield | SlotKind::WeaponOff,
                            ..
                        }
                    );
                    if is_shield_pkt {
                        for s in &pkt.slots {
                            if s.stat_id == "local_additional_block_chance_%" {
                                local_flat += s.value;
                            } else if s.stat_id == "local_block_chance_+%" {
                                local_inc += s.value;
                            }
                        }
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
                unsupported.push(UnsupportedEntry {
                    instance_id: SourceInstanceId(format!("base:{idx}:{base_id}")),
                    stat_id: base_id.clone(),
                    value: 0.0,
                    reason: "duplicate_weapon_slot".into(),
                });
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
                unsupported.push(UnsupportedEntry {
                    instance_id: SourceInstanceId(format!("implicit:{idx}:{base_id}:{mod_id}")),
                    stat_id: mod_id.clone(),
                    value: 0.0,
                    reason: "unknown_implicit_mod_id".into(),
                });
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
        unsupported.push(UnsupportedEntry {
            instance_id: SourceInstanceId(format!("skill:{effect_id}:{level}")),
            stat_id: format!("skill_level:{effect_id}:{level}"),
            value: f64::from(level),
            reason: "unknown_skill_level".into(),
        });
        return;
    };
    let base_rec = &pack.skill_levels[base_idx];

    // Apply `+Level to Skills` bonuses from gear/passives before resolving level-scaled damage.
    let is_spell_skill = base_rec
        .level_stats
        .iter()
        .any(|(k, _)| k.starts_with("spell_minimum_base_") || k.starts_with("spell_maximum_base_"));
    let has_elem = |e: &str| {
        base_rec
            .level_stats
            .iter()
            .any(|(k, _)| k.contains(&format!("_{e}_damage")))
            || effect_id.to_ascii_lowercase().contains(e)
    };
    let is_bow = out.equipped_bases.iter().any(|(s, id)| {
        *s == SlotKind::WeaponMain && (id.contains("/Bows/") || id.contains("/Crossbows/"))
    });
    let eff_low = effect_id.to_ascii_lowercase();
    let is_projectile = is_bow
        || eff_low.contains("spark")
        || eff_low.contains("fireball")
        || eff_low.contains("arrow")
        || eff_low.contains("shot")
        || eff_low.contains("volley")
        || eff_low.contains("spear")
        || eff_low.contains("projectile");
    let mut bonus_levels: i32 = 0;
    for pkt in &out.packets {
        for slot in &pkt.slots {
            let add = match slot.stat_id.as_str() {
                "all_skill_gem_level_+" | "global_skill_gem_level_+" => true,
                "spell_skill_gem_level_+" => is_spell_skill,
                "attack_skill_gem_level_+" => !is_spell_skill,
                "melee_skill_gem_level_+" => !is_spell_skill && !is_bow,
                "projectile_skill_gem_level_+" => is_projectile,
                "fire_spell_skill_gem_level_+" => is_spell_skill && has_elem("fire"),
                "cold_spell_skill_gem_level_+" => is_spell_skill && has_elem("cold"),
                "lightning_spell_skill_gem_level_+" => is_spell_skill && has_elem("lightning"),
                "chaos_spell_skill_gem_level_+" => is_spell_skill && has_elem("chaos"),
                "physical_spell_skill_gem_level_+" => is_spell_skill && has_elem("physical"),
                _ => false,
            };
            if add {
                if !slot.value.is_finite()
                    || (slot.value - slot.value.round()).abs() > 1e-9
                    || slot.value.abs() > 100.0
                {
                    unsupported.push(UnsupportedEntry {
                        instance_id: pkt.instance_id.clone(),
                        stat_id: slot.stat_id.clone(),
                        value: slot.value,
                        reason: "invalid_skill_level_bonus".into(),
                    });
                    continue;
                }
                bonus_levels = bonus_levels.saturating_add(slot.value.round() as i32);
            }
        }
    }
    let Some(target_i32) = i32::from(level).checked_add(bonus_levels) else {
        unsupported.push(UnsupportedEntry {
            instance_id: SourceInstanceId(format!("skill:{effect_id}:{level}")),
            stat_id: format!("skill_level:{effect_id}:{level}"),
            value: f64::from(bonus_levels),
            reason: "invalid_skill_level_bonus".into(),
        });
        return;
    };
    let Ok(target_level) = u16::try_from(target_i32) else {
        unsupported.push(UnsupportedEntry {
            instance_id: SourceInstanceId(format!("skill:{effect_id}:{level}")),
            stat_id: format!("skill_level:{effect_id}:{level}"),
            value: f64::from(target_i32),
            reason: "unknown_skill_level".into(),
        });
        return;
    };
    let rec = if target_level != level {
        match pack.skill_levels.binary_search_by(|r| {
            r.effect_id
                .as_str()
                .cmp(effect_id)
                .then(r.level.cmp(&target_level))
        }) {
            Ok(idx) => &pack.skill_levels[idx],
            Err(_) => {
                unsupported.push(UnsupportedEntry {
                    instance_id: SourceInstanceId(format!("skill:{effect_id}:{target_level}")),
                    stat_id: format!("skill_level:{effect_id}:{target_level}"),
                    value: f64::from(target_level),
                    reason: "unknown_skill_level".into(),
                });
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
    let spell_phys = avg_pair(
        "spell_minimum_base_physical_damage",
        "spell_maximum_base_physical_damage",
    );
    let spell_fire = avg_pair(
        "spell_minimum_base_fire_damage",
        "spell_maximum_base_fire_damage",
    );
    let spell_cold = avg_pair(
        "spell_minimum_base_cold_damage",
        "spell_maximum_base_cold_damage",
    );
    let spell_lightning = avg_pair(
        "spell_minimum_base_lightning_damage",
        "spell_maximum_base_lightning_damage",
    );
    let spell_chaos = avg_pair(
        "spell_minimum_base_chaos_damage",
        "spell_maximum_base_chaos_damage",
    );
    let has_spell_dmg =
        (spell_phys + spell_fire + spell_cold + spell_lightning + spell_chaos) > 0.0;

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
    } else {
        match rec.base_multiplier {
            Some(bm) => {
                let mult = (1.0 + f64::from(bm) / 10_000.0).max(0.0);
                out.skill_base_multiplier = Some(mult);
            }
            None => {
                unsupported.push(UnsupportedEntry {
                    instance_id: SourceInstanceId(format!("skill:{effect_id}:{level}")),
                    stat_id: format!("skill_level:{effect_id}:{level}"),
                    value: f64::from(level),
                    reason: "missing_primary_skill_base_multiplier".into(),
                });
            }
        }
    }
    // AttackSpeedMultiplier in PoE2 GrantedEffectsPerLevel is a percentage delta (e.g. -25 => 0.75x, +40 => 1.40x, 0 => 1.0x).
    let aps_mult = (1.0 + f64::from(rec.attack_speed_multiplier) / 100.0).max(0.0);
    out.skill_attack_speed_multiplier = Some(aps_mult);

    // Inject active skill's primary skill-set `constant_stats` (e.g. skill-phase conversions like
    // `active_skill_base_physical_damage_%_to_convert_to_lightning`) into `SourceDomain::Skill`.
    if let Some(set) = pack
        .skill_sets
        .iter()
        .find(|s| s.effect_id == effect_id && s.is_primary)
    {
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
            if !sid.starts_with("spell_minimum_base_") && !sid.starts_with("spell_maximum_base_") {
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
            unsupported.push(UnsupportedEntry {
                instance_id: SourceInstanceId(format!("linked_support:{idx}:{sup_id}")),
                stat_id: sup_id,
                value: 0.0,
                reason: "unknown_linked_support".into(),
            });
            continue;
        };
        if set.constant_stats.is_empty() {
            continue;
        }
        let slots = set
            .constant_stats
            .iter()
            .map(|(sid, val)| StatSlot {
                stat_id: sid.clone(),
                value: *val,
                is_local: false,
            })
            .collect();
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

/// Resolves enabled secondary buffs, reservation skills, and curses strictly from `GamePack` data.
/// Validates skill existence & level, separates friendly auras from enemy curses, and preserves
/// per-skill provenance while surfacing missing/unknown buffs in `unsupported`.
fn resolve_active_buffs(
    out: &mut BuildSpec,
    pack: &GamePack,
    unsupported: &mut Vec<UnsupportedEntry>,
) {
    use crate::rules::{ConditionKey as C, ScenarioVar as V};

    let mut seen = BTreeSet::new();
    let has_frenzy = out
        .scenario
        .vars
        .get(&V::FrenzyCharges)
        .copied()
        .unwrap_or(0.0)
        > 0.0;
    let has_power = out
        .scenario
        .vars
        .get(&V::PowerCharges)
        .copied()
        .unwrap_or(0.0)
        > 0.0;
    let has_endurance = out
        .scenario
        .vars
        .get(&V::EnduranceCharges)
        .copied()
        .unwrap_or(0.0)
        > 0.0;
    let wd_stacks_raw = out
        .scenario
        .vars
        .get(&V::WindDancerStacks)
        .copied()
        .unwrap_or(0.0);
    let sp_stacks = out
        .scenario
        .vars
        .get(&V::ScavengedPlatingStacks)
        .copied()
        .unwrap_or(0.0);
    let trinity_res = out
        .scenario
        .vars
        .get(&V::TrinityResonance)
        .copied()
        .unwrap_or(0.0);

    for (eff, lvl) in out.active_buffs.clone() {
        if !seen.insert(eff.clone()) {
            continue;
        }
        let Some(ss) = pack
            .skill_sets
            .iter()
            .find(|s| s.effect_id == eff && s.is_primary)
        else {
            unsupported.push(UnsupportedEntry {
                instance_id: SourceInstanceId(format!("active_buff:{eff}:{lvl}")),
                stat_id: format!("active_buff:{eff}"),
                value: f64::from(lvl),
                reason: "unknown_active_buff".into(),
            });
            continue;
        };
        let Ok(lv_idx) = pack.skill_levels.binary_search_by(|r| {
            r.effect_id
                .as_str()
                .cmp(eff.as_str())
                .then(r.level.cmp(&lvl))
        }) else {
            unsupported.push(UnsupportedEntry {
                instance_id: SourceInstanceId(format!("active_buff:{eff}:{lvl}")),
                stat_id: format!("active_buff:{eff}:{lvl}"),
                value: f64::from(lvl),
                reason: "unknown_skill_level".into(),
            });
            continue;
        };
        let lv_rec = &pack.skill_levels[lv_idx];

        match eff.as_str() {
            "HeraldOfAshPlayer" => {
                out.scenario.conditions.insert(C::AffectedByHerald);
                out.scenario.conditions.insert(C::AffectedByHeraldAsh);
            }
            "HeraldOfIcePlayer" => {
                out.scenario.conditions.insert(C::AffectedByHerald);
                out.scenario.conditions.insert(C::AffectedByHeraldIce);
            }
            "HeraldOfThunderPlayer" => {
                out.scenario.conditions.insert(C::AffectedByHerald);
                out.scenario.conditions.insert(C::AffectedByHeraldThunder);
            }
            _ => {}
        }

        let is_enemy_curse = matches!(
            eff.as_str(),
            "ElementalWeaknessPlayer"
                | "DespairPlayer"
                | "FlammabilityPlayer"
                | "ConductivityPlayer"
                | "HypothermiaPlayer"
                | "VulnerabilityPlayer"
        );
        let is_friendly_aura = matches!(
            eff.as_str(),
            "PurityOfFirePlayer" | "PurityOfIcePlayer" | "PurityOfLightningPlayer"
        );
        let max_wd_stages = ss
            .constant_stats
            .iter()
            .find(|(k, _)| k == "wind_dancer_maximum_number_of_stages")
            .map_or(3.0, |(_, v)| v.max(0.0));
        let max_sp_stacks = ss
            .constant_stats
            .iter()
            .find(|(k, _)| k == "scavenged_plating_maximum_stacks_display")
            .map_or(10.0, |(_, v)| v.max(0.0));

        let mut slots: Vec<StatSlot> = Vec::new();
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
            match sid {
                "base_skill_buff_all_elements_resistance_%_to_apply" if is_enemy_curse => {
                    for r in &mut out.scenario.enemy_resists[1..=3] {
                        *r += val;
                    }
                }
                "base_skill_buff_fire_damage_resistance_%_to_apply" if is_enemy_curse => {
                    out.scenario.enemy_resists[1] += val;
                }
                "base_skill_buff_cold_damage_resistance_%_to_apply" if is_enemy_curse => {
                    out.scenario.enemy_resists[2] += val;
                }
                "base_skill_buff_lightning_damage_resistance_%_to_apply" if is_enemy_curse => {
                    out.scenario.enemy_resists[3] += val;
                }
                "base_skill_buff_chaos_damage_resistance_%_to_apply" if is_enemy_curse => {
                    out.scenario.enemy_resists[4] += val;
                }
                "base_skill_buff_fire_damage_resistance_%_to_apply" if is_friendly_aura => {
                    slots.push(StatSlot {
                        stat_id: "base_fire_damage_resistance_%".into(),
                        value: val,
                        is_local: false,
                    });
                }
                "base_skill_buff_cold_damage_resistance_%_to_apply" if is_friendly_aura => {
                    slots.push(StatSlot {
                        stat_id: "base_cold_damage_resistance_%".into(),
                        value: val,
                        is_local: false,
                    });
                }
                "base_skill_buff_lightning_damage_resistance_%_to_apply" if is_friendly_aura => {
                    slots.push(StatSlot {
                        stat_id: "base_lightning_damage_resistance_%".into(),
                        value: val,
                        is_local: false,
                    });
                }
                "wind_dancer_evasion_rating_+%_final_per_stage" if wd_stacks_raw > 0.0 => {
                    let stacks = wd_stacks_raw.clamp(0.0, max_wd_stages);
                    slots.push(StatSlot {
                        stat_id: "evasion_rating_+%_final".into(),
                        value: val * stacks,
                        is_local: false,
                    });
                }
                "scavenged_plating_armour_+%_final_per_stack" if sp_stacks > 0.0 => {
                    let stacks = sp_stacks.clamp(0.0, max_sp_stacks);
                    slots.push(StatSlot {
                        stat_id: "physical_damage_reduction_rating_+%_final".into(),
                        value: val * stacks,
                        is_local: false,
                    });
                }
                "archmage_all_damage_%_to_gain_as_lightning_to_grant_to_non_channelling_spells_per_100_max_mana" =>
                {
                    slots.push(StatSlot {
                        stat_id: sid.into(),
                        value: val,
                        is_local: false,
                    });
                }
                "charge_mastery_skill_speed_+%_with_frenzy_charges" if has_frenzy => {
                    slots.push(StatSlot {
                        stat_id: sid.into(),
                        value: val,
                        is_local: false,
                    });
                }
                "charge_mastery_crit_chance_+%_with_power_charges" if has_power => {
                    slots.push(StatSlot {
                        stat_id: sid.into(),
                        value: val,
                        is_local: false,
                    });
                }
                "charge_mastery_armour_evasion_energy_shield_+%_final_with_endurance_charges"
                    if has_endurance =>
                {
                    for dst in [
                        "physical_damage_reduction_rating_+%_final",
                        "evasion_rating_+%_final",
                        "maximum_energy_shield_+%_final",
                    ] {
                        slots.push(StatSlot {
                            stat_id: dst.into(),
                            value: val,
                            is_local: false,
                        });
                    }
                }
                "trinity_damage_+%_final_to_grant_per_50_resonance" if trinity_res >= 50.0 => {
                    let steps = (trinity_res.clamp(0.0, 300.0) / 50.0).floor();
                    slots.push(StatSlot {
                        stat_id: "elemental_damage_+%_final".into(),
                        value: val * steps,
                        is_local: false,
                    });
                }
                _ => {}
            }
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
        unsupported.push(UnsupportedEntry {
            instance_id: SourceInstanceId(format!("monster:{level}")),
            stat_id: format!("monster_level:{level}"),
            value: f64::from(level),
            reason: "unknown_monster_level".into(),
        });
        return;
    };
    if out.scenario.enemy_armour == 0.0 {
        out.scenario.enemy_armour = f64::from(m.armour.max(0));
    }
    if out.scenario.enemy_accuracy.is_none() {
        out.scenario.enemy_accuracy = Some(f64::from(m.accuracy.max(0)));
    }
    if out.scenario.enemy_ailment_threshold.is_none() && m.ailment_threshold > 0 {
        out.scenario.enemy_ailment_threshold = Some(f64::from(m.ailment_threshold));
    }
}
