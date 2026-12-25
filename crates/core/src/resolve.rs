//! Pack-backed domain resolution: resolves `BuildSpec` references (`allocated_passives`,
//! `equipped_bases`, `skill_level`, `scenario.enemy_level`) against an immutable `GamePack v3`.
//! Any unknown ID, duplicate weapon slot, or missing primary scaling row is recorded explicitly
//! as an `UnsupportedEntry` (fail-closed).

use std::collections::{BTreeMap, BTreeSet};

use crate::calc::{BuildSpec, WeaponSpec};
use crate::pack::{BaseItemRecord, GamePack, ModRecord, MonsterLevelRecord, PassiveNodeRecord};
use crate::rules::UnsupportedEntry;
use crate::types::{
    Provenance, SlotKind, SourceDomain, SourceInstanceId, SourcePacket, StatOrigin, StatSlot,
};

const OFF_HAND_SHIELD_STATS: [&str; 6] = [
    "off_hand_weapon_minimum_physical_damage",
    "off_hand_weapon_maximum_physical_damage",
    "off_hand_minimum_added_physical_damage_per_15_shield_armour",
    "off_hand_maximum_added_physical_damage_per_15_shield_armour",
    "off_hand_minimum_added_physical_damage_per_5_shield_armour",
    "off_hand_maximum_added_physical_damage_per_5_shield_armour",
];

fn global_slot(stat_id: impl Into<String>, value: f64) -> StatSlot {
    StatSlot {
        stat_id: stat_id.into(),
        value,
        is_local: false,
    }
}

fn push_skill_pkt(
    packets: &mut Vec<SourcePacket>,
    instance_id: String,
    effect_id: String,
    set_id: String,
    entity_id: String,
    slots: Vec<StatSlot>,
) {
    if slots.is_empty() {
        return;
    }
    packets.push(SourcePacket {
        instance_id: SourceInstanceId(instance_id),
        domain: SourceDomain::Skill { effect_id, set_id },
        slots,
        provenance: Provenance {
            entity_id,
            raw_text: None,
            origin: StatOrigin::Authored,
        },
    });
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

    if !build.allocated_passives.is_empty()
        || !build.passive_attribute_choices.is_empty()
        || !build.socketed_jewels.is_empty()
    {
        let by_id: BTreeMap<u32, &PassiveNodeRecord> =
            pack.passives.iter().map(|n| (n.graph_id, n)).collect();
        if !build.allocated_passives.is_empty() {
            resolve_passives(&mut out, &by_id, &mut unsupported);
        }
        if !build.passive_attribute_choices.is_empty() || !build.socketed_jewels.is_empty() {
            resolve_passive_attachments(&mut out, &by_id, &mut unsupported);
        }
    }
    if !build.equipped_bases.is_empty() {
        resolve_equipped_bases(&mut out, pack, &mut unsupported);
    }
    apply_quiver_mod_effect(&mut out);
    if let Some((effect_id, _)) = &build.skill_level
        && let Some(set) = pack.primary_skill_set(effect_id)
    {
        out.active_skill_types = set.skill_types.clone();
    }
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

fn resolve_passives(
    out: &mut BuildSpec,
    by_graph_id: &BTreeMap<u32, &PassiveNodeRecord>,
    unsupported: &mut Vec<UnsupportedEntry>,
) {
    let overrides: BTreeMap<u32, u32> = out.passive_variant_overrides.iter().copied().collect();
    let allocated_set: BTreeSet<u32> = out.allocated_passives.iter().copied().collect();
    let mut effective_allocated: Vec<u32> = out.allocated_passives.clone();
    for (sock_gid, anoint_gids) in &out.socketed_jewel_anoints {
        if allocated_set.contains(sock_gid) {
            effective_allocated.extend(anoint_gids.iter().copied());
        }
    }
    let small_mult = small_passive_multiplier(&effective_allocated, by_graph_id, &overrides);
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
        let mult = if !is_overridden
            && !node.is_keystone
            && !node.is_notable
            && !node.is_jewel_socket
            && node.ascendancy.is_none()
            && !node
                .stats
                .iter()
                .any(|(k, _)| k == "display_passive_attribute_text")
        {
            small_mult
        } else {
            1.0
        };
        let slots: Vec<StatSlot> = node
            .stats
            .iter()
            .filter(|(k, _)| k != "small_passives_effect_+%")
            .map(|(k, v)| {
                let raw = f64::from(*v);
                global_slot(
                    k.clone(),
                    if mult != 1.0 {
                        (raw * mult).floor()
                    } else {
                        raw
                    },
                )
            })
            .collect();
        if !slots.is_empty() {
            out.packets.push(SourcePacket {
                instance_id: SourceInstanceId(format!("passive:{gid}:{}", node.id)),
                domain: SourceDomain::Passive,
                slots,
                provenance: Provenance::default(),
            });
        }
    }
}

fn resolve_passive_attachments(
    out: &mut BuildSpec,
    by_id: &BTreeMap<u32, &PassiveNodeRecord>,
    unsupported: &mut Vec<UnsupportedEntry>,
) {
    let allocated: BTreeSet<u32> = out.allocated_passives.iter().copied().collect();
    let mut attr_slots = Vec::new();
    for &(gid, ref choice) in &out.passive_attribute_choices {
        if !allocated.contains(&gid) {
            continue;
        }
        let mut fail_attr = |reason: &str| {
            push_unsup(
                unsupported,
                format!("attr_override:{gid}"),
                format!("passive_attribute_override:{gid}"),
                f64::from(gid),
                reason,
            );
        };
        let Some(node) = by_id.get(&gid) else {
            fail_attr("unknown_passive_graph_id");
            continue;
        };
        let Some(&(_, weight)) = node
            .stats
            .iter()
            .find(|(k, _)| k == "display_passive_attribute_text")
        else {
            fail_attr("non_attribute_passive_override");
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
                fail_attr("invalid_attribute_override");
                continue;
            }
        };
        attr_slots.push(global_slot(stat_id, 5.0 * f64::from(weight.max(1))));
    }
    if !attr_slots.is_empty() {
        out.packets.push(SourcePacket {
            instance_id: SourceInstanceId("tree_attribute_overrides".into()),
            domain: SourceDomain::Passive,
            slots: attr_slots,
            provenance: Provenance::default(),
        });
    }
    for (gid, pkts) in out.socketed_jewels.clone() {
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
        let has_any = |ks: &[&str]| ks.iter().any(|k| id.contains(k));
        let is_charm = has_any(&["/Charms/", "Charm"]);
        let slot_compatible = match slot {
            SlotKind::WeaponMain => {
                base.weapon.is_some() || has_any(&["/Sceptres/", "/Wands/", "/Staves/"])
            }
            SlotKind::WeaponOff => {
                base.weapon.is_some()
                    || has_any(&[
                        "/Shields/",
                        "/Quivers/",
                        "/Foci/",
                        "/Focii/",
                        "/Sceptres/",
                        "/Wands/",
                    ])
            }
            SlotKind::Shield => base.armour.is_some() && id.contains("/Shields/"),
            SlotKind::Armour => base.armour.is_some() && !id.contains("/Shields/"),
            SlotKind::Jewellery => {
                base.weapon.is_none()
                    && base.armour.is_none()
                    && has_any(&["/Rings/", "/Amulets/", "/Belts/"])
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

        let mut def = base.armour.map_or([0.0; 4], |a| {
            [a.armour, a.evasion, a.energy_shield, a.block].map(|v| f64::from(v.max(0)))
        });
        let ov_opt = out
            .item_armour_overrides
            .iter()
            .find(|(s, oid, _)| *s == slot && oid == &base.id)
            .map(|(_, _, v)| *v);
        if let Some(ov) = ov_opt {
            for (d, v) in def.iter_mut().zip(ov) {
                if v > 0.0 {
                    *d = v;
                }
            }
        }
        let [eff_arm, eff_eva, eff_es, eff_blk] = def;
        if eff_arm > 0.0 || eff_eva > 0.0 || eff_es > 0.0 {
            out.base_armour += eff_arm;
            out.base_evasion += eff_eva;
            out.base_es += eff_es;
            out.resolved_slot_defences
                .push((slot, base.id.clone(), [eff_arm, eff_eva, eff_es]));
        }
        if eff_blk > 0.0 && matches!(slot, SlotKind::Shield | SlotKind::WeaponOff) {
            let final_blk = if ov_opt.is_some_and(|v| v[3] > 0.0) {
                eff_blk
            } else {
                let (mut local_flat, mut local_inc) = (0.0_f64, 0.0_f64);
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
            let spec = WeaponSpec {
                slot,
                base_phys_min: f64::from(wp.damage_min),
                base_phys_max: f64::from(wp.damage_max),
                base_aps: if wp.speed_ms > 0 {
                    1000.0 / f64::from(wp.speed_ms)
                } else {
                    1.0
                },
                base_crit_pct: f64::from(wp.crit_chance) / 100.0,
                ignore_poison_cap: false,
                base_poison_dps: 0.0,
            };
            if let Some(ex) = out.weapons.iter_mut().find(|w| w.slot == slot) {
                *ex = WeaponSpec {
                    ignore_poison_cap: ex.ignore_poison_cap,
                    base_poison_dps: ex.base_poison_dps,
                    ..spec
                };
            } else {
                out.weapons.push(spec);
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
            let slots: Vec<StatSlot> = m
                .stats
                .iter()
                .map(|s| StatSlot {
                    stat_id: s.stat_id.clone(),
                    value: f64::from(s.max),
                    is_local: s.is_local,
                })
                .collect();
            if !slots.is_empty() {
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
}

fn resolve_skill_level(
    out: &mut BuildSpec,
    pack: &GamePack,
    effect_id: &str,
    level: u16,
    unsupported: &mut Vec<UnsupportedEntry>,
) {
    let eff_set_index = if out.skill_set_index > 0
        && pack
            .find_skill_level(effect_id, out.skill_set_index, level)
            .is_some()
    {
        out.skill_set_index
    } else {
        0
    };
    let Some(base_rec) = pack.find_skill_level(effect_id, eff_set_index, level) else {
        push_unsup(
            unsupported,
            format!("skill:{effect_id}:{level}"),
            format!("skill_level:{effect_id}:{level}"),
            f64::from(level),
            "unknown_skill_level",
        );
        return;
    };

    // Primary set supplies official ActiveSkillTypes; selected set supplies authored/quality stats.
    let primary_set = pack.primary_skill_set(effect_id);
    let selected_set = pack.skill_set(effect_id, eff_set_index);
    if let Some(set) = primary_set
        && out.active_skill_types.is_empty()
    {
        out.active_skill_types = set.skill_types.clone();
    }
    let skill_types = out.active_skill_types.as_slice();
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
    let mut bonus_quality: i32 = 0;
    for pkt in &mut out.packets {
        let inst = pkt.instance_id.clone();
        pkt.slots.retain(|slot| {
            if slot.stat_id == "all_skill_gem_quality_+" {
                if slot.value.is_finite() {
                    bonus_quality = bonus_quality.saturating_add(slot.value.round() as i32);
                }
                return true;
            }
            let Some(stem) = slot.stat_id.strip_suffix("_skill_gem_level_+") else {
                return true;
            };
            let applies = match stem {
                "all" | "global" | "supported_active" => true,
                "spell" | "attack" | "melee" | "projectile" | "minion" | "bow" | "slam"
                | "fire" | "cold" | "lightning" | "chaos" | "physical" => is_type(stem),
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
    let rec = if target_i32 <= 0 {
        push_unsup(
            unsupported,
            format!("skill:{effect_id}:{level}"),
            format!("skill_level:{effect_id}:{level}"),
            f64::from(target_i32),
            "unknown_skill_level",
        );
        return;
    } else if target_i32 != i32::from(level) {
        let slice = pack.skill_level_slice(effect_id, eff_set_index);
        let clamped = target_i32.clamp(
            i32::from(slice.first().map_or(level, |r| r.level)),
            i32::from(slice.last().map_or(level, |r| r.level)),
        ) as u16;
        let Ok(idx) = slice.binary_search_by_key(&clamped, |r| r.level) else {
            push_unsup(
                unsupported,
                format!("skill:{effect_id}:{clamped}"),
                format!("skill_level:{effect_id}:{clamped}"),
                f64::from(clamped),
                "unknown_skill_level",
            );
            return;
        };
        &slice[idx]
    } else {
        base_rec
    };

    let skill_stat = |id: &str| {
        rec.level_stats
            .iter()
            .find(|(k, _)| k == id)
            .map(|(_, v)| f64::from(*v))
            .or_else(|| {
                selected_set.and_then(|s| {
                    s.constant_stats
                        .iter()
                        .find(|(k, _)| k == id)
                        .map(|(_, v)| *v)
                })
            })
            .unwrap_or(0.0)
    };
    let [
        spell_phys,
        spell_fire,
        spell_cold,
        spell_lightning,
        spell_chaos,
    ] = ["physical", "fire", "cold", "lightning", "chaos"].map(|e| {
        let mn = skill_stat(&format!("spell_minimum_base_{e}_damage"));
        let mx = skill_stat(&format!("spell_maximum_base_{e}_damage")).max(mn);
        (mn + mx) * 0.5
    });
    let has_spell_dmg =
        (spell_phys + spell_fire + spell_cold + spell_lightning + spell_chaos) > 0.0;

    let is_no_damage = selected_set.is_some_and(|s| {
        s.implicit_stats
            .iter()
            .any(|k| k == "base_deal_no_damage" || k == "display_statset_no_hit_damage")
    });
    if has_spell_dmg {
        out.spell_base = Some(crate::calc::SpellSpec {
            base_phys: spell_phys,
            base_fire: spell_fire,
            base_cold: spell_cold,
            base_lightning: spell_lightning,
            base_chaos: spell_chaos,
            base_cast_rate: if rec.cast_time_ms > 0 {
                1000.0 / f64::from(rec.cast_time_ms)
            } else {
                1.0
            },
            base_crit_pct: rec
                .spell_crit_chance
                .map_or(0.0, |bp| f64::from(bp) / 100.0),
        });
    } else if is_no_damage && rec.base_multiplier.is_none() {
        out.deals_no_damage = true;
    } else {
        match rec.base_multiplier {
            Some(bm) => out.skill_base_multiplier = Some((1.0 + f64::from(bm) / 10_000.0).max(0.0)),
            None => push_unsup(
                unsupported,
                format!("skill:{effect_id}:{level}"),
                format!("skill_level:{effect_id}:{level}"),
                f64::from(level),
                "missing_primary_skill_base_multiplier",
            ),
        }
        // Data-driven off-hand shield attack base damage (Shield Wall, Shield Charge, Shield Block):
        // reads `off_hand_*` + `per_15`/`per_5_shield_armour` from both level_stats and constant_stats.
        let [oh_min, oh_max, sh15_min, sh15_max, sh5_min, sh5_max] =
            OFF_HAND_SHIELD_STATS.map(skill_stat);
        let (oh_max, sh15_max, sh5_max) = (
            oh_max.max(oh_min),
            sh15_max.max(sh15_min),
            sh5_max.max(sh5_min),
        );
        if oh_max > 0.0 || sh15_max > 0.0 || sh5_max > 0.0 {
            let is_shield = |s: SlotKind, id: &str| {
                matches!(s, SlotKind::Shield | SlotKind::WeaponOff) && id.contains("/Shields/")
            };
            if !out.equipped_bases.iter().any(|(s, id)| is_shield(*s, id)) {
                out.weapons.clear();
            } else {
                let mut shield_armour = 0.0_f64;
                let mut has_ov = false;
                for (s, id, d) in &out.resolved_slot_defences {
                    if is_shield(*s, id) {
                        shield_armour += d[0];
                        has_ov |= out
                            .item_armour_overrides
                            .iter()
                            .any(|(os, oid, od)| os == s && oid == id && od[0] > 0.0);
                    }
                }
                if !has_ov {
                    let (mut lf, mut li) = (0.0_f64, 0.0_f64);
                    for sl in shield_local_slots(&out.packets) {
                        match sl.stat_id.as_str() {
                            "local_base_physical_damage_reduction_rating" | "local_base_armour" => {
                                lf += sl.value;
                            }
                            "local_physical_damage_reduction_rating_+%"
                            | "local_armour_and_evasion_+%"
                            | "local_armour_and_energy_shield_+%"
                            | "local_armour_evasion_and_energy_shield_+%" => li += sl.value,
                            _ => {}
                        }
                    }
                    shield_armour = ((shield_armour + lf) * (1.0 + li / 100.0)).max(0.0);
                }
                let (steps15, steps5) = (
                    (shield_armour / 15.0).floor().max(0.0),
                    (shield_armour / 5.0).floor().max(0.0),
                );
                out.weapons = vec![WeaponSpec {
                    slot: SlotKind::Shield,
                    base_phys_min: oh_min + sh15_min * steps15 + sh5_min * steps5,
                    base_phys_max: oh_max + sh15_max * steps15 + sh5_max * steps5,
                    base_aps: if rec.attack_time_ms > 0 {
                        1000.0 / f64::from(rec.attack_time_ms)
                    } else {
                        1.0
                    },
                    base_crit_pct: rec
                        .attack_crit_chance
                        .map_or(5.0, |bp| f64::from(bp) / 100.0),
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
    out.skill_cooldown_ms = (rec.cooldown_ms > 0).then(|| f64::from(rec.cooldown_ms));

    // Inject active skill's selected skill-set constant, level, and quality stats into `SourceDomain::Skill`.
    if let Some(set) = selected_set {
        if set
            .implicit_stats
            .iter()
            .any(|s| s == "display_skill_hits_with_both_weapons_when_dual_wielding")
        {
            out.dual_wield_mode = crate::calc::DualWieldMode::Simultaneous;
        }
        let mut slots: Vec<StatSlot> = Vec::new();
        let all_skill_stats = set
            .constant_stats
            .iter()
            .map(|(k, v)| (k.as_str(), *v))
            .chain(
                rec.level_stats
                    .iter()
                    .map(|(k, v)| (k.as_str(), f64::from(*v))),
            );
        for (sid, val) in all_skill_stats {
            if sid == "main_hand_base_reload_time" {
                out.skill_reload_time_ms = Some(val);
            } else if !sid.starts_with("spell_minimum_base_")
                && !sid.starts_with("spell_maximum_base_")
                && !OFF_HAND_SHIELD_STATS.contains(&sid)
            {
                slots.push(global_slot(sid, val));
            }
        }
        let total_quality = i32::from(out.skill_quality)
            .saturating_add(bonus_quality)
            .max(0);
        if total_quality > 0 {
            for (sid, permille) in &set.quality_stats {
                let qval = (i64::from(total_quality) * i64::from(*permille) / 1000) as f64;
                if qval != 0.0 {
                    slots.push(global_slot(sid.clone(), qval));
                }
            }
        }
        push_skill_pkt(
            &mut out.packets,
            format!("active_skill:{effect_id}:{level}"),
            set.effect_id.clone(),
            set.set_id.clone(),
            effect_id.to_owned(),
            slots,
        );
    }
}

fn eval_skill_type_rpn(types: &BTreeSet<&str>, tokens: &[String], empty_val: bool) -> bool {
    if tokens.is_empty() {
        return empty_val;
    }
    let mut stack: Vec<bool> = Vec::with_capacity(tokens.len());
    for tok in tokens {
        match tok.as_str() {
            "NOT" => {
                if let Some(a) = stack.pop() {
                    stack.push(!a);
                }
            }
            "AND" | "OR" => {
                if let (Some(b), Some(a)) = (stack.pop(), stack.pop()) {
                    stack.push(if tok == "AND" { a && b } else { a || b });
                }
            }
            other => stack.push(types.contains(other)),
        }
    }
    stack.last().copied().unwrap_or(empty_val)
}

fn resolve_linked_supports(
    out: &mut BuildSpec,
    pack: &GamePack,
    unsupported: &mut Vec<UnsupportedEntry>,
) {
    let mut resolved_sets = Vec::new();
    let mut seen = BTreeSet::new();
    for (idx, sup_id) in out.linked_supports.clone().into_iter().enumerate() {
        if !seen.insert(sup_id.clone()) {
            continue;
        }
        let Some(set) = pack.primary_skill_set(&sup_id) else {
            push_unsup(
                unsupported,
                format!("linked_support:{idx}:{sup_id}"),
                sup_id,
                0.0,
                "unknown_linked_support",
            );
            continue;
        };
        resolved_sets.push((idx, sup_id, set));
    }

    // Extend active skill types with any `added_skill_types` granted by linked supports before
    // checking support compatibility (`allowed_skill_types` / `excluded_skill_types`).
    let mut eff_types: BTreeSet<&str> = out.active_skill_types.iter().map(String::as_str).collect();
    if !eff_types.is_empty() {
        for (_, _, set) in &resolved_sets {
            for t in &set.added_skill_types {
                eff_types.insert(t.as_str());
            }
        }
    }

    for (idx, sup_id, set) in resolved_sets {
        if !eff_types.is_empty() {
            let allowed = eval_skill_type_rpn(&eff_types, &set.allowed_skill_types, true);
            let excluded = eval_skill_type_rpn(&eff_types, &set.excluded_skill_types, false);
            if !allowed || excluded {
                continue;
            }
        }
        let mut slots: Vec<StatSlot> = set
            .constant_stats
            .iter()
            .map(|(sid, val)| global_slot(sid.clone(), *val))
            .collect();
        for imp in &set.implicit_stats {
            if imp == "all_damage_gained_as_cold_instead" {
                slots.push(global_slot(imp.clone(), 1.0));
            }
        }
        push_skill_pkt(
            &mut out.packets,
            format!("linked_support:{idx}:{sup_id}"),
            set.effect_id.clone(),
            set.set_id.clone(),
            sup_id,
            slots,
        );
    }
}

fn strip_stat_sum(packets: &mut Vec<SourcePacket>, key: &str) -> f64 {
    let mut sum = 0.0_f64;
    for pkt in packets.iter_mut() {
        pkt.slots.retain(|s| {
            if s.stat_id == key {
                sum += s.value;
                false
            } else {
                true
            }
        });
    }
    packets.retain(|p| !p.slots.is_empty());
    sum
}

/// Extracts and strips banner meta-stats unconditionally so they never appear as unmapped.
fn extract_banner_meta(out: &mut BuildSpec) -> [f64; 5] {
    [
        "banner_aura_effect_+%",
        "defiance_banner_aura_effect_+%",
        "war_banner_aura_effect_+%",
        "dread_banner_aura_effect_+%",
        "base_banner_resist_all_elements_%_to_apply",
    ]
    .map(|k| strip_stat_sum(&mut out.packets, k))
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
        let Some(ss) = pack.primary_skill_set(&eff) else {
            push_unsup(
                unsupported,
                format!("active_buff:{eff}:{lvl}"),
                format!("active_buff:{eff}"),
                f64::from(lvl),
                "unknown_active_buff",
            );
            continue;
        };
        let Some(lv_rec) = pack.find_skill_level(&eff, 0, lvl) else {
            push_unsup(
                unsupported,
                format!("active_buff:{eff}:{lvl}"),
                format!("active_buff:{eff}:{lvl}"),
                f64::from(lvl),
                "unknown_skill_level",
            );
            continue;
        };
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
            for (ty, ck) in [
                ("Fire", C::AffectedByHeraldAsh),
                ("Cold", C::AffectedByHeraldIce),
                ("Lightning", C::AffectedByHeraldThunder),
            ] {
                if has_type(ty) {
                    out.scenario.conditions.insert(ck);
                }
            }
        }

        let buff_scale = if is_banner {
            let specific = [
                ("DefianceBanner", defiance_banner_eff),
                ("WarBanner", war_banner_eff),
                ("DreadBanner", dread_banner_eff),
            ]
            .into_iter()
            .find_map(|(p, v)| eff.starts_with(p).then_some(v))
            .unwrap_or(0.0);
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
            let var = match sid.as_str() {
                "wind_dancer_maximum_number_of_stages" => Some(V::WindDancerStacks),
                "scavenged_plating_maximum_stacks_display" => Some(V::ScavengedPlatingStacks),
                _ => None,
            };
            if let Some(v) = var.and_then(|k| out.scenario.vars.get_mut(&k)) {
                *v = v.clamp(0.0, val.max(0.0));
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
                let sc = if (buff_scale - 1.0).abs() > 1e-9 {
                    (val * buff_scale).floor()
                } else {
                    val
                };
                match body {
                    "fire_damage_resistance_%"
                    | "cold_damage_resistance_%"
                    | "lightning_damage_resistance_%"
                    | "chaos_damage_resistance_%" => {
                        slots.push(global_slot(format!("base_{body}"), sc))
                    }
                    "all_elements_resistance_%" => {
                        slots.push(global_slot("base_resist_all_elements_%", sc))
                    }
                    "armour_evasion_+%_final" => {
                        slots.push(global_slot("physical_damage_reduction_rating_+%_final", sc));
                        slots.push(global_slot("evasion_rating_+%_final", sc));
                    }
                    "attack_damage_+%_final" => {
                        slots.push(global_slot("support_attack_damage_+%_final", sc))
                    }
                    "banner_attack_speed_+%" => slots.push(global_slot("attack_speed_+%", sc)),
                    "additional_maximum_all_elemental_resistances_%" => {
                        slots.push(global_slot(body, sc))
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
        push_skill_pkt(
            &mut out.packets,
            format!("active_buff:{eff}:{lvl}"),
            ss.effect_id.clone(),
            ss.set_id.clone(),
            eff,
            slots,
        );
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
        push_skill_pkt(
            &mut out.packets,
            "active_buff:banner_resist_all".into(),
            "BannerResistAll".into(),
            "primary".into(),
            "BannerResistAll".into(),
            vec![global_slot(
                "base_resist_all_elements_%",
                (banner_resist_all * max_mult).floor(),
            )],
        );
    }
}

/// Scales equipped quiver packets (including base implicits and `WeaponOff` quivers) by total
/// `quiver_mod_effect_+%` from passives/gear, then strips the consumed meta-stat so it does not
/// need a dummy rule binding.
fn apply_quiver_mod_effect(out: &mut BuildSpec) {
    let pct = strip_stat_sum(&mut out.packets, "quiver_mod_effect_+%");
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
        out.scenario.enemy_hit_damage = Some([m.damage * 1.5, 0.0, 0.0, 0.0, 0.0]);
    }
    if out.scenario.enemy_ailment_threshold.is_none() && m.ailment_threshold > 0 {
        out.scenario.enemy_ailment_threshold = Some(f64::from(m.ailment_threshold));
    }
}
