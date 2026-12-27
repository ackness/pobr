//! Thin UI-only catalog compiled alongside `GamePack` from the same verified `facts.zip`.
//! Keeps passive tree coordinates, gem/support metadata, and base-item slot categories
//! out of the core calculation pack.

use std::collections::{BTreeMap, BTreeSet};

use pobr_core::GamePack;
use serde::{Deserialize, Serialize};

use crate::zip_read::SafeZip;
use crate::{RootManifest, TableDoc, verified_json};

pub const UI_CATALOG_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize)]
pub struct UiCatalogMeta {
    pub schema_version: u32,
    pub game_patch: String,
    pub realm: String,
    pub facts_sha256: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct UiAscendancy {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct UiClass {
    pub name: String,
    pub base_str: i32,
    pub base_dex: i32,
    pub base_int: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_node: Option<u32>,
    pub ascendancies: Vec<UiAscendancy>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub overrides: BTreeMap<u32, UiPassiveEffect>,
}

#[derive(Debug, Clone, Serialize)]
pub struct UiPassiveNode {
    pub id: u32,
    /// One of: `normal`, `notable`, `keystone`, `jewel_socket`, `ascendancy_start`, `class_start`.
    pub kind: &'static str,
    #[serde(skip_serializing_if = "is_false")]
    pub is_attr: bool,
    #[serde(flatten)]
    pub effect: UiPassiveEffect,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asc: Option<String>,
    pub x: f64,
    pub y: f64,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub out: Vec<u32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct UiPassiveEffect {
    pub key: String,
    pub name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub icon: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub stats: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct UiStatSet {
    pub index: u8,
    pub set_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct UiSkillEntry {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_id: Option<String>,
    pub name: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub stat_sets: Vec<UiStatSet>,
    #[serde(skip_serializing_if = "is_false")]
    pub is_support: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub additional_granted_effects: Vec<String>,
    #[serde(skip_serializing_if = "is_false")]
    pub reserves_life: bool,
    pub color: u8,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub types: Vec<String>,
    #[serde(skip_serializing_if = "is_false")]
    pub is_buff: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub is_curse: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub is_minion: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub support_text: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub allowed: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub excluded: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct UiBaseItem {
    pub id: String,
    pub name: String,
    pub slot_group: &'static str,
    pub drop_level: u16,
    /// `[damage_min, damage_max, crit_bp, speed_ms]`
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weapon: Option<[i32; 4]>,
    /// `[armour, evasion, energy_shield, block]`
    #[serde(skip_serializing_if = "Option::is_none")]
    pub armour: Option<[i32; 4]>,
}

#[derive(Debug, Clone, Serialize)]
pub struct UiMinionEntry {
    pub id: String,
    pub name: String,
    pub skill_count: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct UiCatalog {
    pub meta: UiCatalogMeta,
    pub classes: Vec<UiClass>,
    pub passives: Vec<UiPassiveNode>,
    pub skills: Vec<UiSkillEntry>,
    pub bases: Vec<UiBaseItem>,
    pub minions: Vec<UiMinionEntry>,
    pub stolen_mods: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub jewel_slots: Vec<(u32, u32)>,
    pub jewel_radii: BTreeMap<String, [u16; 3]>,
}

fn is_false(v: &bool) -> bool {
    !*v
}

fn norm_icon_key(raw: &str) -> String {
    let lower = raw.trim().replace('\\', "/").to_ascii_lowercase();
    for ext in [".dds", ".png", ".webp"] {
        if let Some(stem) = lower.strip_suffix(ext) {
            return stem.to_owned();
        }
    }
    lower
}

fn base_slot_group(id: &str, has_weapon: bool) -> Option<&'static str> {
    if id.contains("/BodyArmours/") {
        Some("body")
    } else if id.contains("/Helmets/") {
        Some("helmet")
    } else if id.contains("/Gloves/") {
        Some("gloves")
    } else if id.contains("/Boots/") {
        Some("boots")
    } else if id.contains("/Shields/") {
        Some("shield")
    } else if id.contains("/Quivers/") {
        Some("quiver")
    } else if id.contains("/Foci/") || id.contains("/Focii/") {
        Some("focus")
    } else if id.contains("/Amulets/") {
        Some("amulet")
    } else if id.contains("/Rings/") {
        Some("ring")
    } else if id.contains("/Belts/") {
        Some("belt")
    } else if id.contains("/Flasks/FourCharm") || id.contains("/Charms/") {
        Some("charm")
    } else if id.contains("/Flasks/") {
        Some("flask")
    } else if id.contains("/Jewels/") {
        Some("jewel")
    } else if id.contains("/Incursion/Arm") {
        Some("arm")
    } else if id.contains("/Incursion/Leg") {
        Some("leg")
    } else if has_weapon
        || id.contains("/Sceptres/")
        || id.contains("/Wands/")
        || id.contains("/Staves/")
    {
        Some("weapon_main")
    } else {
        None
    }
}

pub(crate) fn compile_ui_catalog_from_zip(
    zip: &SafeZip,
    manifest: &RootManifest,
    actual_sha: &str,
    pack: &GamePack,
) -> Result<UiCatalog, String> {
    let ot_path = manifest
        .files
        .keys()
        .find(|k| {
            k.starts_with("passive-tree/tree-reference/official-tree-") && k.ends_with(".json")
        })
        .ok_or("facts manifest missing official-tree reference JSON")?;
    let ot: OfficialTree = verified_json(zip, manifest, ot_path)?;
    let ps_doc: TableDoc<PassiveUiRow> =
        verified_json(zip, manifest, "facts/tables/PassiveSkills.json")?;
    let mut ps_by_id: BTreeMap<String, PassiveUiRow> = BTreeMap::new();
    for r in ps_doc.rows {
        if !r.values.id.is_empty() {
            ps_by_id.insert(r.values.id.clone(), r.values);
        }
    }

    let dt: DisplayTablesUi = verified_json(zip, manifest, "display-tables/default/tables.json")?;
    let asc_names: BTreeMap<String, String> = dt
        .ascendancy
        .rows
        .into_iter()
        .map(|r| (r.values.id, r.values.name))
        .collect();
    let gem_ef_by_row: BTreeMap<usize, GemEffectRow> = dt.gem_effects.index(|v| v);

    let ge_doc: TableDoc<GrantedEffectUiRow> =
        verified_json(zip, manifest, "facts/tables/GrantedEffects.json")?;
    let ge_by_row: BTreeMap<usize, GrantedEffectUiRow> = ge_doc.index(|v| v);

    let as_doc: TableDoc<ActiveSkillUiRow> =
        verified_json(zip, manifest, "facts/tables/ActiveSkills.json")?;
    let as_by_row: BTreeMap<usize, ActiveSkillUiRow> = as_doc.index(|v| v);

    let sg_doc: TableDoc<SkillGemUiRow> =
        verified_json(zip, manifest, "facts/tables/SkillGems.json")?;
    let bi_doc: TableDoc<BaseItemUiRow> =
        verified_json(zip, manifest, "facts/tables/BaseItemTypes.json")?;
    let bi_by_row: BTreeMap<usize, BaseItemUiRow> = bi_doc.index(|v| v);

    // 1. Passive tree nodes + class start nodes
    let effect = |node: &OtNode| {
        let key = node.id.clone().unwrap_or_default();
        let ps = ps_by_id.get(&key);
        let icon_src = if !node.icon.is_empty() {
            node.icon.as_str()
        } else {
            ps.map_or("", |p| p.icon_dds.as_str())
        };
        UiPassiveEffect {
            key,
            name: node.name.clone(),

            icon: norm_icon_key(icon_src),
            stats: node.stats.clone(),
        }
    };
    let mut class_starts = BTreeMap::new();
    let mut passives: Vec<UiPassiveNode> = Vec::with_capacity(ot.nodes.len());
    let mut placed_ids: BTreeSet<u32> = BTreeSet::new();
    for (k, node) in &ot.nodes {
        if k == "root" {
            continue;
        }
        let Ok(gid) = k.parse::<u32>() else {
            continue;
        };
        let (Some(x), Some(y)) = (node.x, node.y) else {
            continue;
        };
        if !x.is_finite() || !y.is_finite() {
            continue;
        }
        for &i in &node.class_start_index {
            class_starts
                .insert(i, gid)
                .is_none()
                .ok_or("duplicate class start")?;
        }
        let mut out: Vec<u32> = node
            .out
            .iter()
            .chain(node.in_edges.iter())
            .filter_map(|s| s.parse::<u32>().ok())
            .filter(|&t| t != gid)
            .collect();
        out.sort_unstable();
        out.dedup();
        placed_ids.insert(gid);
        let effect = effect(node);
        let ps = ps_by_id.get(&effect.key);
        let kind = if !node.class_start_index.is_empty() {
            "class_start"
        } else if node.is_ascendancy_start {
            "ascendancy_start"
        } else if node.is_keystone || ps.is_some_and(|p| p.is_keystone) {
            "keystone"
        } else if node.is_notable || ps.is_some_and(|p| p.is_notable) {
            "notable"
        } else if node.is_jewel_socket || ps.is_some_and(|p| p.is_jewel_socket) {
            "jewel_socket"
        } else {
            "normal"
        };
        passives.push(UiPassiveNode {
            id: gid,
            kind,
            is_attr: ps.is_some_and(|p| p.is_attribute),
            effect,
            asc: node.ascendancy_id.clone(),
            x: (x * 10.0).round() / 10.0,
            y: (y * 10.0).round() / 10.0,
            out,
        });
    }
    for p in &mut passives {
        p.out.retain(|id| placed_ids.contains(id));
    }
    passives.sort_by_key(|p| p.id);

    let classes = ot
        .classes
        .into_iter()
        .enumerate()
        .filter(|(_, c)| !c.ascendancies.is_empty())
        .map(|(i, c)| {
            let start_node = class_starts.get(&i).copied();
            let overrides = pack
                .class_overrides
                .get(&c.name)
                .into_iter()
                .flatten()
                .map(|(&id, target)| {
                    let node = ot
                        .skill_overrides
                        .get(target)
                        .ok_or_else(|| format!("missing class passive {target}"))?;
                    Ok((id, effect(node)))
                })
                .collect::<Result<_, String>>()?;
            let ascendancies = c
                .ascendancies
                .into_iter()
                .filter_map(|a| {
                    let id = a.id?;
                    let name = asc_names
                        .get(&id)
                        .cloned()
                        .or(a.name)
                        .unwrap_or_else(|| id.clone());
                    (!name.starts_with("[DNT")).then_some(UiAscendancy { id, name })
                })
                .collect();
            Ok(UiClass {
                overrides,
                name: c.name,
                base_str: c.base_str,
                base_dex: c.base_dex,
                base_int: c.base_int,
                start_node,
                ascendancies,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;

    // 2. Player-usable skills & supports joined with SkillGems/GemEffects/ActiveSkills
    type GemMeta = (Option<String>, Option<String>, u8, Option<String>);
    let mut gem_meta_by_effect: BTreeMap<String, GemMeta> = BTreeMap::new();
    for sg in sg_doc.rows {
        let v = sg.values;
        let base = v.base_item_type.and_then(|r| bi_by_row.get(&r));
        for ef_row in v.gem_effects {
            let Some(ef) = gem_ef_by_row.get(&ef_row) else {
                continue;
            };
            let Some(ge_row) = ef.granted_effect else {
                continue;
            };
            let Some(ge) = ge_by_row.get(&ge_row) else {
                continue;
            };
            let name = base
                .map(|b| b.name.clone())
                .filter(|n| !n.is_empty())
                .or_else(|| (!ef.name.is_empty()).then(|| ef.name.clone()));
            let base_id = base.map(|b| b.id.clone());
            let sup_text = (!ef.support_text.is_empty()).then(|| ef.support_text.clone());
            gem_meta_by_effect.entry(ge.id.clone()).or_insert((
                base_id,
                name,
                v.gem_colour.unwrap_or(0),
                sup_text,
            ));
        }
    }
    let mut active_by_effect: BTreeMap<String, (String, String)> = BTreeMap::new();
    for ge in ge_by_row.values() {
        if let Some(ar) = ge.active_skill
            && let Some(act) = as_by_row.get(&ar)
            && !act.displayed_name.is_empty()
        {
            active_by_effect.insert(ge.id.clone(), (act.id.clone(), act.displayed_name.clone()));
        }
    }

    let labels: TableDoc<EffectLabel> =
        verified_json(zip, manifest, "facts/tables/GrantedEffectLabels.json")?;
    let labels = labels.index(|v| v);
    let sets: TableDoc<StatSetUiRow> =
        verified_json(zip, manifest, "facts/tables/GrantedEffectStatSets.json")?;
    let mut labels_by_set = BTreeMap::new();
    for row in sets.rows {
        if let Some(key) = row.values.label {
            let label = labels.get(&key).ok_or_else(|| {
                format!(
                    "GrantedEffectStatSets row {} references unknown label {key}",
                    row.row
                )
            })?;
            labels_by_set.insert(row.values.id, label);
        }
    }

    let mut skills = Vec::new();
    for sets in pack.skill_sets.chunk_by(|a, b| a.effect_id == b.effect_id) {
        let Some(ss) = sets.iter().find(|s| s.is_primary) else {
            continue;
        };
        let gm = gem_meta_by_effect.get(&ss.effect_id);
        let am = active_by_effect.get(&ss.effect_id);
        // Include only player-facing skills/supports (those backed by a SkillGem or ActiveSkill with a display name).
        let Some(name) = am
            .map(|(_, n)| n.clone())
            .or_else(|| gm.and_then(|(_, n, _, _)| n.clone()))
            .filter(|n| !n.is_empty() && !n.starts_with("[DNT"))
        else {
            continue;
        };
        let has_t = |k: &str| ss.skill_types.iter().any(|t| t.eq_ignore_ascii_case(k));
        let is_curse = has_t("AppliesCurse");
        let is_buff =
            !is_curse && ss.is_buff(pack.skill_level_slice(&ss.effect_id, 0).first(), true);
        let is_minion = !ss.is_support && (has_t("CreatesMinion") || has_t("Minion"));
        let mut stat_sets = Vec::new();
        if sets.len() > 1 && !ss.is_support {
            for set in sets {
                let label = labels_by_set.get(&set.set_id);
                if label.is_some_and(|l| !l.visible || l.text.starts_with("[DNT")) {
                    continue;
                }
                stat_sets.push(UiStatSet {
                    index: set.set_index,
                    set_id: set.set_id.clone(),
                    label: label.map(|l| l.text.clone()),
                });
            }
        }
        skills.push(UiSkillEntry {
            id: ss.effect_id.clone(),
            base_id: gm.and_then(|(b, ..)| b.clone()),
            active_id: am.map(|(a, _)| a.clone()),
            name,
            stat_sets,
            is_support: ss.is_support,
            additional_granted_effects: ss.additional_granted_effects.clone(),
            reserves_life: ss.life_reservation_per_spirit() > 0.0,
            color: gm.map_or(0, |(_, _, c, _)| *c),
            types: ss.skill_types.clone(),
            is_buff,
            is_curse,
            is_minion,
            support_text: gm.and_then(|(_, _, _, t)| t.clone()),
            allowed: ss.allowed_skill_types.clone(),
            excluded: ss.excluded_skill_types.clone(),
        });
    }
    skills.sort_by(|a, b| {
        a.is_support
            .cmp(&b.is_support)
            .then(a.name.cmp(&b.name))
            .then(a.id.cmp(&b.id))
    });

    // 3. Equippable base items
    let mut bases: Vec<UiBaseItem> = pack
        .base_items
        .iter()
        .filter(|b| !b.name.is_empty() && !b.name.starts_with("[DNT"))
        .filter_map(|b| {
            let slot_group = base_slot_group(&b.id, b.weapon.is_some())?;
            Some(UiBaseItem {
                id: b.id.clone(),
                name: b.name.clone(),
                slot_group,
                drop_level: b.drop_level,
                weapon: b
                    .weapon
                    .map(|w| [w.damage_min, w.damage_max, w.crit_chance, w.speed_ms]),
                armour: b
                    .armour
                    .map(|a| [a.armour, a.evasion, a.energy_shield, a.block]),
            })
        })
        .collect();
    bases.sort_by(|a, b| {
        a.slot_group
            .cmp(b.slot_group)
            .then(a.drop_level.cmp(&b.drop_level))
            .then(a.name.cmp(&b.name))
            .then(a.id.cmp(&b.id))
    });

    // 4. Player-summonable / notable minions
    let mut minions: Vec<UiMinionEntry> = pack
        .monster_varieties
        .iter()
        .filter(|m| {
            !m.name.is_empty() && (m.id.contains("PlayerSummoned") || m.id.contains("Minion"))
        })
        .map(|m| UiMinionEntry {
            id: m.id.clone(),
            name: m.name.clone(),
            skill_count: m.granted_effects.len().max(1),
        })
        .collect();
    minions.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));

    Ok(UiCatalog {
        meta: UiCatalogMeta {
            schema_version: UI_CATALOG_SCHEMA_VERSION,
            game_patch: manifest.target.game_patch.clone(),
            realm: manifest.target.realm.clone(),
            facts_sha256: actual_sha.to_owned(),
        },
        classes,
        passives,
        skills,
        bases,
        minions,
        stolen_mods: pack
            .mods
            .iter()
            .filter(|m| m.is_stolen_modifier())
            .map(|m| m.id.clone())
            .collect(),
        jewel_slots: pack.jewel_slots.clone(),
        jewel_radii: pack.jewel_radii.clone(),
    })
}

#[derive(Deserialize)]
struct OfficialTree {
    #[serde(rename = "skillOverrides")]
    skill_overrides: BTreeMap<u32, OtNode>,
    #[serde(default)]
    classes: Vec<OtClass>,
    #[serde(default)]
    nodes: BTreeMap<String, OtNode>,
}

#[derive(Deserialize)]
struct OtClass {
    name: String,
    #[serde(default)]
    base_str: i32,
    #[serde(default)]
    base_dex: i32,
    #[serde(default)]
    base_int: i32,
    #[serde(default)]
    ascendancies: Vec<OtAsc>,
}

#[derive(Deserialize)]
struct OtAsc {
    id: Option<String>,
    name: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct OtNode {
    id: Option<String>,
    name: String,
    icon: String,
    class_start_index: Vec<usize>,
    ascendancy_id: Option<String>,
    is_ascendancy_start: bool,
    is_keystone: bool,
    is_notable: bool,
    is_jewel_socket: bool,
    x: Option<f64>,
    y: Option<f64>,
    stats: Vec<String>,
    out: Vec<String>,
    #[serde(rename = "in")]
    in_edges: Vec<String>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct PassiveUiRow {
    id: String,
    #[serde(rename = "Icon_DDSFile")]
    icon_dds: String,
    is_keystone: bool,
    is_notable: bool,
    is_jewel_socket: bool,
    is_attribute: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct DisplayTablesUi {
    ascendancy: TableDoc<AscNameRow>,
    gem_effects: TableDoc<GemEffectRow>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct AscNameRow {
    id: String,
    name: String,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct GemEffectRow {
    name: String,
    support_text: String,
    granted_effect: Option<usize>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct GrantedEffectUiRow {
    id: String,
    active_skill: Option<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct StatSetUiRow {
    id: String,
    label: Option<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct EffectLabel {
    text: String,
    // Both Hidden and MinionInfoHidden clear this flag, independently of description visibility.
    #[serde(rename = "Flag0")]
    visible: bool,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct ActiveSkillUiRow {
    id: String,
    displayed_name: String,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct SkillGemUiRow {
    base_item_type: Option<usize>,
    gem_effects: Vec<usize>,
    gem_colour: Option<u8>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct BaseItemUiRow {
    id: String,
    name: String,
}
