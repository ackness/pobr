use std::collections::{BTreeMap, BTreeSet};

use pobr_core::{
    ArmourProps, BaseItemRecord, FlaskProps, MonsterLevelRecord, MonsterVarietyRecord,
    PassiveNodeRecord, SkillLevelRecord, WeaponProps,
};
use serde::Deserialize;

use crate::{GrantedEffectRow, TableDoc, TypeIdRow};

type ClassOverrides = BTreeMap<String, BTreeMap<u32, u32>>;

pub(crate) struct CompiledDomains {
    pub class_overrides: ClassOverrides,
    pub passives: Vec<PassiveNodeRecord>,
    pub passive_rows: BTreeMap<usize, PassiveSkillRow>,
    pub base_items: Vec<BaseItemRecord>,
    pub skill_levels: Vec<SkillLevelRecord>,
    pub monster_levels: Vec<MonsterLevelRecord>,
    pub monster_varieties: Vec<MonsterVarietyRecord>,
    pub minion_level_scaling: Vec<(u16, u16)>,
}

pub(super) fn parse_member<T: for<'de> Deserialize<'de>>(
    members: &BTreeMap<&str, Vec<u8>>,
    path: &str,
) -> Result<T, String> {
    let bytes = members
        .get(path)
        .ok_or_else(|| format!("missing verified member: {path}"))?;
    serde_json::from_slice(bytes).map_err(|e| format!("parse {path}: {e}"))
}

mod augments;
mod buffs;
pub(crate) use augments::base_inputs;
pub(crate) use buffs::player_buffs;

pub(crate) fn compile_domains(
    members: &BTreeMap<&str, Vec<u8>>,
    mod_ids_by_row: &BTreeMap<usize, String>,
    effects: &BTreeMap<usize, GrantedEffectRow>,
    stat_by_row: &BTreeMap<usize, (String, bool)>,
) -> Result<CompiledDomains, String> {
    let rows: TableDoc<PassiveSkillRow> = parse_member(members, "facts/tables/PassiveSkills.json")?;
    let passive_rows = rows.index(|v| v);
    let (passives, class_overrides) = compile_passives(&passive_rows, members)?;
    let base_items = compile_base_items(members, mod_ids_by_row)?;
    let skill_levels = compile_skill_levels(members, effects, stat_by_row)?;
    let monster_levels = compile_monster_levels(members)?;
    let monster_varieties = compile_monster_varieties(members, effects)?;
    let minion_level_scaling = compile_minion_level_scaling(members)?;
    Ok(CompiledDomains {
        class_overrides,
        passive_rows,
        passives,
        base_items,
        skill_levels,
        monster_levels,
        monster_varieties,
        minion_level_scaling,
    })
}

fn compile_passives(
    ps_by_row: &BTreeMap<usize, PassiveSkillRow>,
    members: &BTreeMap<&str, Vec<u8>>,
) -> Result<(Vec<PassiveNodeRecord>, ClassOverrides), String> {
    let dt_doc: DisplayAscendancyDoc = parse_member(members, "display-tables/default/tables.json")?;
    let asc_by_row: BTreeMap<usize, String> = dt_doc.ascendancy.index(|v| v.id);

    let passives_doc: PassivesJson = parse_member(members, "facts/passives.json")?;
    let mut stats_by_def_row: BTreeMap<usize, Vec<(String, i32)>> = BTreeMap::new();
    for def in passives_doc.definitions {
        let stats = def
            .stats
            .into_iter()
            .filter_map(|s| s.value.map(|v| (s.stat.id, v)))
            .collect();
        stats_by_def_row.insert(def.definition.row, stats);
    }

    let node_positions: BTreeMap<u32, (i32, i32)> = members
        .get("passive-tree/tree-reference/official-tree.json")
        .map(|bytes| -> Result<BTreeMap<u32, (i32, i32)>, String> {
            let doc: OfficialTreeDoc = serde_json::from_slice(bytes)
                .map_err(|e| format!("failed to parse official-tree.json: {e}"))?;
            let mut m = BTreeMap::new();
            for (k, node) in doc.nodes {
                if let (Ok(gid), Some(x), Some(y)) = (k.parse::<u32>(), node.x, node.y) {
                    m.insert(gid, (x.round() as i32, y.round() as i32));
                }
            }
            Ok(m)
        })
        .transpose()?
        .unwrap_or_default();

    let mut out = Vec::with_capacity(passives_doc.default_graph_instances.len());
    let mut graph_ids = BTreeSet::new();
    let mut push = |gid, row, connections| -> Result<(), String> {
        let ps = ps_by_row
            .get(&row)
            .ok_or_else(|| format!("unknown definition for passive {gid}"))?;
        let ascendancy = ps
            .ascendancy
            .map(|r| {
                asc_by_row
                    .get(&r)
                    .cloned()
                    .ok_or_else(|| format!("Ascendancy missing row {r} for passive {}", ps.id))
            })
            .transpose()?;
        out.push(PassiveNodeRecord {
            graph_id: gid,
            id: ps.id.clone(),
            name: ps.name.clone(),
            is_keystone: ps.is_keystone,
            is_notable: ps.is_notable,
            is_jewel_socket: ps.is_jewel_socket,
            ascendancy,
            connections,
            stats: stats_by_def_row.get(&row).cloned().unwrap_or_default(),
            pos: node_positions.get(&gid).copied(),
        });
        Ok(())
    };
    for inst in passives_doc.default_graph_instances {
        graph_ids.insert(inst.graph_id).ok_or_else(|| {
            format!(
                "duplicate passive graph_id {} in passives.json",
                inst.graph_id
            )
        })?;
        push(inst.graph_id, inst.definition.row, inst.connections)?;
    }
    for (&row, ps) in ps_by_row {
        let Some(gid) = ps.graph_id.filter(|&g| g > 0) else {
            continue;
        };
        if ps.atlas_sub_tree.is_some()
            || ps.is_root_of_atlas_tree
            || ps.brequel_tree.is_some()
            || ps.id.to_ascii_lowercase().starts_with("atlas")
            || ps.name.starts_with("[DNT")
            || (stats_by_def_row.get(&row).is_none_or(Vec::is_empty)
                && ps.ascendancy.is_none()
                && !(ps.quest_flag.is_some() && ps.granted_skill.is_none()))
            || !graph_ids.insert(gid)
        {
            continue;
        }
        push(gid, row, Vec::new())?;
    }
    for node in &out {
        for &target in &node.connections {
            graph_ids.contains(&target).ok_or_else(|| {
                format!(
                    "dangling passive edge: graph_id {} -> unknown graph_id {target}",
                    node.graph_id
                )
            })?;
        }
    }
    let characters: TableDoc<Character> = parse_member(members, "facts/tables/Characters.json")?;
    let names: BTreeMap<_, _> = characters.index(|v| v.name);
    let mut overrides = ClassOverrides::new();
    for row in passives_doc.class_overrides {
        let name = names
            .get(&row.character.row)
            .ok_or("unknown passive class")?;
        let (base, effect) = (row.base_graph_id, row.replacement_graph_id);
        (graph_ids.contains(&base)
            && graph_ids.contains(&effect)
            && overrides
                .entry(name.clone())
                .or_default()
                .insert(base, effect)
                .is_none())
        .ok_or_else(|| format!("invalid {name} passive replacement {base}/{effect}"))?;
    }
    Ok((out, overrides))
}

fn compile_base_items(
    members: &BTreeMap<&str, Vec<u8>>,
    mod_ids_by_row: &BTreeMap<usize, String>,
) -> Result<Vec<BaseItemRecord>, String> {
    let base_doc: TableDoc<BaseItemRow> = parse_member(members, "facts/tables/BaseItemTypes.json")?;
    let weapon_doc: TableDoc<WeaponTypeRow> =
        parse_member(members, "facts/tables/WeaponTypes.json")?;
    let armour_doc: TableDoc<ArmourTypeRow> =
        parse_member(members, "facts/tables/ArmourTypes.json")?;
    let sh_doc: TableDoc<ShieldTypeRow> = parse_member(members, "facts/tables/ShieldTypes.json")?;
    let mut shield_blocks: BTreeMap<usize, i32> = BTreeMap::new();
    for r in sh_doc.rows {
        let Some(bt) = r.values.base_item_type else {
            return Err(format!(
                "ShieldTypes.json row {} missing BaseItemType",
                r.row
            ));
        };
        shield_blocks.insert(bt, r.values.block);
    }

    let mut weapons: BTreeMap<usize, WeaponProps> = BTreeMap::new();
    for r in weapon_doc.rows {
        let v = r.values;
        if let Some(bt) = v.base_item_type {
            weapons.insert(
                bt,
                WeaponProps {
                    damage_min: v.damage_min,
                    damage_max: v.damage_max,
                    crit_chance: v.crit_chance,
                    speed_ms: v.speed,
                    range_max: v.range_max,
                    weapon_class: v.weapon_class.unwrap_or(0),
                    reload_time_ms: v.reload_time,
                },
            );
        }
    }

    let mut armours: BTreeMap<usize, ArmourProps> = BTreeMap::new();
    for r in armour_doc.rows {
        let v = r.values;
        if let Some(bt) = v.base_item_type {
            armours.insert(
                bt,
                ArmourProps {
                    armour: v.armour,
                    evasion: v.evasion,
                    energy_shield: v.energy_shield,
                    ward: v.ward,
                    movement_speed_bp: v.movement_speed_bp,
                    block: shield_blocks.get(&bt).copied().unwrap_or(0),
                },
            );
        }
    }

    let mut req_strs: BTreeMap<usize, u16> = BTreeMap::new();
    if members.contains_key("facts/tables/AttributeRequirements.json") {
        let req_doc: TableDoc<AttrReqRow> =
            parse_member(members, "facts/tables/AttributeRequirements.json")?;
        for r in req_doc.rows {
            if let Some(bt) = r.values.base_item_type
                && r.values.req_str > 0
            {
                req_strs.insert(bt, r.values.req_str);
            }
        }
    }

    let flasks = compile_flasks(members, &base_doc)?;
    let mut out = Vec::with_capacity(base_doc.rows.len());
    for r in base_doc.rows {
        let v = r.values;
        if v.id.is_empty() {
            continue;
        }
        let mut implicit_mods = Vec::with_capacity(v.implicit_mods.len());
        for m in v.implicit_mods {
            let mod_id = mod_ids_by_row.get(&m).ok_or_else(|| {
                format!(
                    "BaseItemTypes.json row {} ({}) references unknown Mods row {m}",
                    r.row, v.id
                )
            })?;
            implicit_mods.push(mod_id.clone());
        }
        out.push(BaseItemRecord {
            id: v.id,
            name: v.name,
            item_class: v.item_class.unwrap_or(0),
            drop_level: v.drop_level.unwrap_or(0),
            implicit_mods,
            weapon: weapons.get(&r.row).copied(),
            armour: armours.get(&r.row).copied(),
            flask: flasks.get(&r.row).copied(),
            req_str: req_strs.get(&r.row).copied().unwrap_or(0),
        });
    }
    Ok(out)
}

fn compile_flasks(
    members: &BTreeMap<&str, Vec<u8>>,
    bases: &TableDoc<BaseItemRow>,
) -> Result<BTreeMap<usize, FlaskProps>, String> {
    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Charges {
        base_item_types_key: String,
        max_charges: u16,
        per_charge: u16,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Flask {
        base_item_type: usize,
        recovery_time: u16,
        life_per_use: u16,
        mana_per_use: u16,
    }
    let charges: TableDoc<Charges> = parse_member(members, "facts/tables/ComponentCharges.json")?;
    let flasks: TableDoc<Flask> = parse_member(members, "facts/tables/Flasks.json")?;
    let mut by_id = BTreeMap::new();
    for row in charges.rows {
        let c = row.values;
        if c.max_charges == 0
            || c.per_charge == 0
            || by_id
                .insert(c.base_item_types_key, (c.max_charges, c.per_charge))
                .is_some()
        {
            return Err(format!(
                "invalid or duplicate ComponentCharges row {}",
                row.row
            ));
        }
    }
    let mut out = BTreeMap::new();
    for row in flasks.rows {
        let f = row.values;
        let base = bases
            .rows
            .iter()
            .find(|r| r.row == f.base_item_type)
            .ok_or_else(|| format!("unknown base in Flasks row {}", row.row))?;
        let (max_charges, charges_used) = by_id
            .remove(&base.values.id)
            .ok_or_else(|| format!("missing or duplicate charges for {}", base.values.id))?;
        if f.recovery_time == 0 {
            return Err(format!("invalid duration for {}", base.values.id));
        }
        out.insert(
            base.row,
            FlaskProps {
                max_charges,
                charges_used,
                duration_ms: u32::from(f.recovery_time) * 100,
                life: f.life_per_use,
                mana: f.mana_per_use,
            },
        );
    }
    Ok(out)
}

type SsplEntry = (i32, i32, i32, Vec<(String, i32)>);

fn compile_skill_levels(
    members: &BTreeMap<&str, Vec<u8>>,
    effects: &BTreeMap<usize, GrantedEffectRow>,
    stat_by_row: &BTreeMap<usize, (String, bool)>,
) -> Result<Vec<SkillLevelRecord>, String> {
    let types: TableDoc<TypeIdRow> = parse_member(members, "facts/tables/CostTypes.json")?;
    let costs: BTreeMap<_, _> = types.index(|v| v.id);
    let gepl_doc: TableDoc<GeplRow> =
        parse_member(members, "facts/tables/GrantedEffectsPerLevel.json")?;
    let sspl_doc: TableDoc<SsplRow> =
        parse_member(members, "facts/tables/GrantedEffectStatSetsPerLevel.json")?;

    // Index stat-set-per-level scaling by (stat_set_row, effect_row, gem_level)
    // so each effect joins strictly to its primary & additional GrantedEffects.StatSets.
    let mut sspl_map: BTreeMap<(usize, usize, u16), SsplEntry> = BTreeMap::new();
    for r in sspl_doc.rows {
        let v = r.values;
        if v.float_stats.len() != v.base_resolved_values.len() {
            return Err(format!(
                "GrantedEffectStatSetsPerLevel.json row {} has mismatched FloatStats ({}) vs BaseResolvedValues ({})",
                r.row,
                v.float_stats.len(),
                v.base_resolved_values.len()
            ));
        }
        let mut level_stats: Vec<(String, i32)> = Vec::new();
        for (&stat_fk, &val) in v.float_stats.iter().zip(&v.base_resolved_values) {
            let (sid, _) = stat_by_row.get(&stat_fk).ok_or_else(|| {
                format!(
                    "GrantedEffectStatSetsPerLevel.json row {} references unknown FloatStats row {stat_fk}",
                    r.row
                )
            })?;
            level_stats.push((sid.clone(), val));
        }
        if v.additional_stats.len() != v.additional_stats_values.len() {
            return Err(format!(
                "GrantedEffectStatSetsPerLevel.json row {} has mismatched AdditionalStats ({}) vs AdditionalStatsValues ({})",
                r.row,
                v.additional_stats.len(),
                v.additional_stats_values.len()
            ));
        }
        for (&stat_fk, &val) in v.additional_stats.iter().zip(&v.additional_stats_values) {
            let (sid, _) = stat_by_row.get(&stat_fk).ok_or_else(|| {
                format!(
                    "GrantedEffectStatSetsPerLevel.json row {} references unknown AdditionalStats row {stat_fk}",
                    r.row
                )
            })?;
            level_stats.push((sid.clone(), val));
        }
        let stat_set = v.stat_set.ok_or_else(|| {
            format!(
                "GrantedEffectStatSetsPerLevel.json row {} is missing StatSet",
                r.row
            )
        })?;
        let level = v.gem_level.ok_or_else(|| {
            format!(
                "GrantedEffectStatSetsPerLevel.json row {} is missing GemLevel",
                r.row
            )
        })?;
        for ge_row in v.granted_effects {
            let prev = sspl_map.insert(
                (stat_set, ge_row, level),
                (
                    v.base_multiplier,
                    v.attack_crit_chance,
                    v.spell_crit_chance,
                    level_stats.clone(),
                ),
            );
            prev.is_none().ok_or_else(|| {
                format!(
                    "duplicate GrantedEffectStatSetsPerLevel key (StatSet={stat_set}, GrantedEffect={ge_row}, GemLevel={level})"
                )
            })?;
        }
    }

    let mut seen_keys = BTreeSet::new();
    let mut out = Vec::new();
    for r in gepl_doc.rows {
        let v = r.values;
        let (Some(ge_row), Some(level)) = (v.granted_effect, v.level) else {
            return Err(format!(
                "GrantedEffectsPerLevel.json row {} missing GrantedEffect or Level",
                r.row
            ));
        };
        let effect = effects.get(&ge_row).ok_or_else(|| {
            format!(
                "GrantedEffectsPerLevel.json row {} references unknown GrantedEffect row {ge_row}",
                r.row
            )
        })?;
        let effect_id = &effect.id;
        if effect.cost_types.len() != v.cost_amounts.len() {
            return Err(format!(
                "CostTypes and CostAmounts differ for {effect_id} level {level}"
            ));
        }
        let mut base_mana_cost = 0;
        let mut other_costs = Vec::new();
        for (ty, amount) in effect.cost_types.iter().zip(v.cost_amounts) {
            let id = costs
                .get(ty)
                .ok_or_else(|| format!("{effect_id} references unknown CostTypes row {ty}"))?;
            if id == "Mana" {
                base_mana_cost = amount;
            } else if amount != 0 {
                other_costs.push((id.clone(), amount));
            }
        }
        // Every level has a primary row. Additional sets require their own level stats.
        for (set_index, sr) in effect.sets() {
            let vals = sr.and_then(|sr| sspl_map.get(&(sr, ge_row, level)));
            if set_index != 0 && vals.is_none() {
                continue;
            }
            if !seen_keys.insert((effect_id, set_index, level)) {
                return Err(format!(
                    "duplicate skill_level ({effect_id}, set={set_index}, {level})"
                ));
            }
            out.push(SkillLevelRecord {
                effect_id: effect_id.clone(),
                set_index,
                level,
                attack_speed_multiplier: v.attack_speed_multiplier,
                attack_time_ms: v.attack_time,
                added_attack_time_ms: v.unknown6,
                cast_time_ms: effect.cast_time,
                cooldown_ms: v.cooldown,
                stored_uses: v.stored_uses,
                cost_multiplier: v.cost_multiplier,
                base_mana_cost,
                other_costs: other_costs.clone(),
                spirit_reservation: v.reservation,
                reservation_multiplier: v.reservation_multiplier,
                base_multiplier: vals.map(|t| t.0),
                attack_crit_chance: vals.map(|t| t.1),
                spell_crit_chance: vals.map(|t| t.2),
                level_stats: vals.map_or_else(Vec::new, |t| t.3.clone()),
            });
        }
    }
    Ok(out)
}

fn compile_monster_levels(
    members: &BTreeMap<&str, Vec<u8>>,
) -> Result<Vec<MonsterLevelRecord>, String> {
    let doc: TableDoc<MonsterStatRow> =
        parse_member(members, "facts/tables/DefaultMonsterStats.json")?;
    let mut seen_levels = BTreeSet::new();
    let mut out = Vec::with_capacity(doc.rows.len());
    for r in doc.rows {
        let v = r.values;
        let level = v.display_level.parse::<u16>().map_err(|_| {
            format!(
                "DefaultMonsterStats.json row {} has invalid DisplayLevel '{}'",
                r.row, v.display_level
            )
        })?;
        seen_levels.insert(level).ok_or_else(|| {
            format!("duplicate monster level {level} in DefaultMonsterStats.json")
        })?;
        let leech_resistance = [v.leech_resistance, v.rare_unique_leech_resistance];
        if leech_resistance.iter().any(|&bp| bp > 10000) {
            return Err(format!(
                "invalid leech resistance for monster level {level}"
            ));
        }
        out.push(MonsterLevelRecord {
            level,
            leech_resistance,
            life: v.monster_life,
            ally_life: v.ally_life,
            armour: v.armour,
            evasion: v.evasion,
            accuracy: v.accuracy,
            damage: v.damage,
            minion_damage: v.minion_damage,
            ailment_threshold: v.ailment_threshold,
        });
    }
    out.sort_by_key(|m| m.level);
    Ok(out)
}

fn compile_monster_varieties(
    members: &BTreeMap<&str, Vec<u8>>,
    effects: &BTreeMap<usize, GrantedEffectRow>,
) -> Result<Vec<MonsterVarietyRecord>, String> {
    let res_doc: TableDoc<MonsterResRow> =
        parse_member(members, "facts/tables/MonsterResistances.json")?;
    let res_by_row: BTreeMap<usize, [i32; 4]> = res_doc
        .rows
        .into_iter()
        .map(|r| {
            let v = r.values;
            (
                r.row,
                [
                    v.fire1.first().copied().unwrap_or(0),
                    v.cold1.first().copied().unwrap_or(0),
                    v.lightning1.first().copied().unwrap_or(0),
                    v.chaos1.first().copied().unwrap_or(0),
                ],
            )
        })
        .collect();
    let type_doc: TableDoc<MonsterTypeRow> =
        parse_member(members, "facts/tables/MonsterTypes.json")?;
    let mut by_type = BTreeMap::new();
    for row in type_doc.rows {
        let mut resists = [0i32; 4];
        for id in row.values.monster_resistances {
            let grants = res_by_row
                .get(&id)
                .ok_or_else(|| format!("unknown MonsterResistances row {id}"))?;
            for (res, bonus) in resists.iter_mut().zip(grants) {
                *res = res
                    .checked_add(*bonus)
                    .ok_or("monster resistance overflow")?;
            }
        }
        by_type.insert(
            row.row,
            (resists, row.values.base_damage_ignores_attack_speed),
        );
    }
    let var_doc: TableDoc<MonsterVarietyRow> =
        parse_member(members, "facts/tables/MonsterVarieties.json")?;
    let mut out = Vec::with_capacity(var_doc.rows.len());
    for r in var_doc.rows {
        let v = r.values;
        if v.id.is_empty() {
            continue;
        }
        let mut granted_effects = Vec::with_capacity(v.granted_effects.len());
        for ge in v.granted_effects {
            let effect = effects.get(&ge).ok_or_else(|| {
                format!(
                    "MonsterVarieties.json row {} ({}) references unknown GrantedEffect row {ge}",
                    r.row, v.id
                )
            })?;
            granted_effects.push(effect.id.clone());
        }
        let &(resists, base_damage_ignores_attack_speed) = v
            .monster_type
            .and_then(|id| by_type.get(&id))
            .ok_or_else(|| format!("unknown MonsterType for {}", v.id))?;
        out.push(MonsterVarietyRecord {
            id: v.id,
            name: v.name,
            damage_mult: v.damage_multiplier,
            life_mult: v.life_multiplier,
            attack_speed_ms: v.attack_speed,
            base_damage_ignores_attack_speed,
            attack_crit_bp: (v.attack_crit * 10_000.0).round() as i32,
            granted_effects,
            resists,
        });
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(out)
}

fn compile_minion_level_scaling(
    members: &BTreeMap<&str, Vec<u8>>,
) -> Result<Vec<(u16, u16)>, String> {
    let doc: TableDoc<MinionScalingRow> =
        parse_member(members, "facts/tables/MinionGemLevelScaling.json")?;
    let mut out: Vec<(u16, u16)> = doc
        .rows
        .into_iter()
        .map(|r| (r.values.gem_level, r.values.minion_level))
        .collect();
    out.sort_by_key(|&(g, _)| g);
    Ok(out)
}

#[derive(Deserialize)]
struct ClassOverride {
    character: RowRef,
    base_graph_id: u32,
    replacement_graph_id: u32,
}

#[derive(Deserialize)]
struct Character {
    #[serde(rename = "Name")]
    name: String,
}

#[derive(Deserialize)]
struct PassivesJson {
    class_overrides: Vec<ClassOverride>,
    default_graph_instances: Vec<PassiveGraphInstance>,
    definitions: Vec<PassiveDefinitionEntry>,
}

#[derive(Deserialize)]
struct PassiveGraphInstance {
    graph_id: u32,
    definition: RowRef,
    #[serde(default)]
    connections: Vec<u32>,
}

#[derive(Deserialize)]
struct PassiveDefinitionEntry {
    definition: RowRef,
    #[serde(default)]
    stats: Vec<PassiveStatEntry>,
}

#[derive(Deserialize)]
struct RowRef {
    row: usize,
}

#[derive(Deserialize)]
struct PassiveStatEntry {
    stat: StatIdRef,
    value: Option<i32>,
}

#[derive(Deserialize)]
struct StatIdRef {
    id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct PassiveSkillRow {
    #[serde(rename = "Icon_DDSFile", default)]
    pub icon_dds: String,
    #[serde(default)]
    pub is_attribute: bool,
    pub id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    pub is_keystone: bool,
    #[serde(default)]
    pub is_notable: bool,
    #[serde(default)]
    pub is_jewel_socket: bool,
    ascendancy: Option<usize>,
    #[serde(rename = "PassiveSkillGraphId")]
    pub graph_id: Option<u32>,
    atlas_sub_tree: Option<usize>,
    #[serde(default)]
    is_root_of_atlas_tree: bool,
    brequel_tree: Option<serde_json::Value>,
    quest_flag: Option<usize>,
    pub granted_skill: Option<usize>,
}

#[derive(Deserialize)]
struct DisplayAscendancyDoc {
    #[serde(rename = "Ascendancy")]
    ascendancy: TableDoc<AscendancyRow>,
}

#[derive(Deserialize)]
struct AscendancyRow {
    #[serde(rename = "Id")]
    id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct BaseItemRow {
    id: String,
    #[serde(default)]
    name: String,
    item_class: Option<u16>,
    drop_level: Option<u16>,
    #[serde(rename = "Implicit_Mods", default)]
    implicit_mods: Vec<usize>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct WeaponTypeRow {
    base_item_type: Option<usize>,
    damage_min: i32,
    damage_max: i32,
    crit_chance: i32,
    speed: i32,
    range_max: i32,
    reload_time: i32,
    weapon_class: Option<u16>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct ShieldTypeRow {
    base_item_type: Option<usize>,
    block: i32,
}

#[derive(Deserialize)]
struct OfficialTreeDoc {
    #[serde(default)]
    nodes: BTreeMap<String, OfficialTreeNode>,
}

#[derive(Deserialize)]
struct OfficialTreeNode {
    #[serde(default)]
    x: Option<f64>,
    #[serde(default)]
    y: Option<f64>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct AttrReqRow {
    base_item_type: Option<usize>,
    req_str: u16,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct ArmourTypeRow {
    base_item_type: Option<usize>,
    armour: i32,
    evasion: i32,
    energy_shield: i32,
    ward: i32,
    #[serde(rename = "IncreasedMovementSpeed")]
    movement_speed_bp: i32,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct GeplRow {
    granted_effect: Option<usize>,
    level: Option<u16>,
    attack_speed_multiplier: i32,
    attack_time: i32,
    unknown6: i32,
    cooldown: i32,
    stored_uses: u16,
    cost_multiplier: i32,
    cost_amounts: Vec<i32>,
    reservation: i32,
    reservation_multiplier: i32,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct SsplRow {
    stat_set: Option<usize>,
    granted_effects: Vec<usize>,
    gem_level: Option<u16>,
    base_multiplier: i32,
    attack_crit_chance: i32,
    spell_crit_chance: i32,
    float_stats: Vec<usize>,
    base_resolved_values: Vec<i32>,
    additional_stats: Vec<usize>,
    additional_stats_values: Vec<i32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct MonsterStatRow {
    display_level: String,
    leech_resistance: u16,
    rare_unique_leech_resistance: u16,
    monster_life: i32,
    ally_life: i32,
    armour: i32,
    evasion: i32,
    accuracy: i32,
    damage: f64,
    minion_damage: f64,
    ailment_threshold: i32,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct MonsterResRow {
    fire1: Vec<i32>,
    cold1: Vec<i32>,
    lightning1: Vec<i32>,
    chaos1: Vec<i32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct MonsterTypeRow {
    base_damage_ignores_attack_speed: bool,
    #[serde(default)]
    monster_resistances: Vec<usize>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct MonsterVarietyRow {
    id: String,
    name: String,
    monster_type: Option<usize>,
    damage_multiplier: i32,
    life_multiplier: i32,
    attack_speed: i32,
    attack_crit: f64,
    granted_effects: Vec<usize>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct MinionScalingRow {
    gem_level: u16,
    minion_level: u16,
}
