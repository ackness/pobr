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
    if !build.equipped_bases.is_empty() {
        resolve_equipped_bases(&mut out, pack, &mut unsupported);
    }
    if let Some((effect_id, level)) = &build.skill_level {
        resolve_skill_level(&mut out, pack, effect_id, *level, &mut unsupported);
    }
    if !build.linked_supports.is_empty() {
        resolve_linked_supports(&mut out, pack, &mut unsupported);
    }
    if let Some(enemy_level) = build.scenario.enemy_level {
        resolve_monster_level(&mut out, pack, enemy_level, &mut unsupported);
    }

    (out, unsupported)
}

fn resolve_passives(out: &mut BuildSpec, pack: &GamePack, unsupported: &mut Vec<UnsupportedEntry>) {
    let by_graph_id: BTreeMap<u32, &PassiveNodeRecord> =
        pack.passives.iter().map(|n| (n.graph_id, n)).collect();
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
        let slots = node
            .stats
            .iter()
            .map(|(stat_id, val)| StatSlot {
                stat_id: stat_id.clone(),
                value: f64::from(*val),
                is_local: false,
            })
            .collect();
        out.packets.push(SourcePacket {
            instance_id: SourceInstanceId(format!("passive:{gid}:{}", node.id)),
            domain: SourceDomain::Passive,
            slots,
            provenance: Provenance::default(),
        });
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
        let slot_compatible = match slot {
            SlotKind::WeaponMain => base.weapon.is_some(),
            SlotKind::WeaponOff => {
                base.weapon.is_some()
                    || id.contains("/Shields/")
                    || id.contains("/Quivers/")
                    || id.contains("/Foci/")
                    || id.contains("/Sceptres/")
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
            SlotKind::Flask => id.contains("/Flasks/"),
            SlotKind::Charm => id.contains("/Charms/"),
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

        if let Some(arm) = base.armour {
            if arm.energy_shield > 0 {
                out.base_es += f64::from(arm.energy_shield);
            }
            if arm.armour > 0 {
                out.base_armour += f64::from(arm.armour);
            }
            if arm.evasion > 0 {
                out.base_evasion += f64::from(arm.evasion);
            }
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
    let Ok(idx) = pack.skill_levels.binary_search_by(|r| {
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
    let rec = &pack.skill_levels[idx];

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
