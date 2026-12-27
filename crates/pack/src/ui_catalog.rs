//! Thin UI-only catalog compiled alongside `GamePack` from the same verified `facts.zip`.
//! Keeps passive tree coordinates, gem/support metadata, and base-item slot categories
//! out of the core calculation pack.

use std::collections::{BTreeMap, BTreeSet};

use pobr_core::GamePack;
use serde::{Deserialize, Serialize};

use crate::zip_read::SafeZip;
use crate::{RootManifest, TableDoc, verify_member};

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
pub struct UiSkillEntry {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_id: Option<String>,
    pub name: String,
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
        .ok_or("facts manifest missing official-tree reference JSON")?
        .clone();
    let ot_bytes = verify_member(zip, manifest, &ot_path)?;
    let ot: OfficialTree =
        serde_json::from_slice(&ot_bytes).map_err(|e| format!("parse {ot_path}: {e}"))?;

    let ps_bytes = verify_member(zip, manifest, "facts/tables/PassiveSkills.json")?;
    let ps_doc: TableDoc<PassiveUiRow> =
        serde_json::from_slice(&ps_bytes).map_err(|e| format!("parse PassiveSkills.json: {e}"))?;
    let mut ps_by_id: BTreeMap<String, PassiveUiRow> = BTreeMap::new();
    for r in ps_doc.rows {
        if !r.values.id.is_empty() {
            ps_by_id.insert(r.values.id.clone(), r.values);
        }
    }

    let dt_bytes = verify_member(zip, manifest, "display-tables/default/tables.json")?;
    let dt: DisplayTablesUi =
        serde_json::from_slice(&dt_bytes).map_err(|e| format!("parse display-tables: {e}"))?;
    let asc_names: BTreeMap<String, String> = dt
        .ascendancy
        .rows
        .into_iter()
        .map(|r| (r.values.id, r.values.name))
        .collect();
    let gem_ef_by_row: BTreeMap<usize, GemEffectRow> = dt
        .gem_effects
        .rows
        .into_iter()
        .map(|r| (r.row, r.values))
        .collect();

    let ge_bytes = verify_member(zip, manifest, "facts/tables/GrantedEffects.json")?;
    let ge_doc: TableDoc<GrantedEffectUiRow> =
        serde_json::from_slice(&ge_bytes).map_err(|e| format!("parse GrantedEffects.json: {e}"))?;
    let ge_by_row: BTreeMap<usize, GrantedEffectUiRow> =
        ge_doc.rows.into_iter().map(|r| (r.row, r.values)).collect();

    let as_bytes = verify_member(zip, manifest, "facts/tables/ActiveSkills.json")?;
    let as_doc: TableDoc<ActiveSkillUiRow> =
        serde_json::from_slice(&as_bytes).map_err(|e| format!("parse ActiveSkills.json: {e}"))?;
    let as_by_row: BTreeMap<usize, ActiveSkillUiRow> =
        as_doc.rows.into_iter().map(|r| (r.row, r.values)).collect();

    let sg_bytes = verify_member(zip, manifest, "facts/tables/SkillGems.json")?;
    let sg_doc: TableDoc<SkillGemUiRow> =
        serde_json::from_slice(&sg_bytes).map_err(|e| format!("parse SkillGems.json: {e}"))?;
    let bi_bytes = verify_member(zip, manifest, "facts/tables/BaseItemTypes.json")?;
    let bi_doc: TableDoc<BaseItemUiRow> =
        serde_json::from_slice(&bi_bytes).map_err(|e| format!("parse BaseItemTypes.json: {e}"))?;
    let bi_by_row: BTreeMap<usize, BaseItemUiRow> =
        bi_doc.rows.into_iter().map(|r| (r.row, r.values)).collect();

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

    let mut skills: Vec<UiSkillEntry> = Vec::new();
    let mut seen_skills = BTreeSet::new();
    for ss in pack.skill_sets.iter().filter(|s| s.is_primary) {
        if !seen_skills.insert(ss.effect_id.clone()) {
            continue;
        }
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
        let is_buff = !ss.is_support
            && (has_t("Herald")
                || has_t("Banner")
                || has_t("Aura")
                || (has_t("Buff") && has_t("Persistent")));
        let is_minion = !ss.is_support && (has_t("CreatesMinion") || has_t("Minion"));
        skills.push(UiSkillEntry {
            id: ss.effect_id.clone(),
            base_id: gm.and_then(|(b, ..)| b.clone()),
            active_id: am.map(|(a, _)| a.clone()),
            name,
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

#[derive(Deserialize)]
struct PassiveUiRow {
    #[serde(rename = "Id", default)]
    id: String,
    #[serde(rename = "Icon_DDSFile", default)]
    icon_dds: String,
    #[serde(rename = "IsKeystone", default)]
    is_keystone: bool,
    #[serde(rename = "IsNotable", default)]
    is_notable: bool,
    #[serde(rename = "IsJewelSocket", default)]
    is_jewel_socket: bool,
    #[serde(rename = "IsAttribute", default)]
    is_attribute: bool,
}

#[derive(Deserialize)]
struct DisplayTablesUi {
    #[serde(rename = "Ascendancy")]
    ascendancy: TableDoc<AscNameRow>,
    #[serde(rename = "GemEffects")]
    gem_effects: TableDoc<GemEffectRow>,
}

#[derive(Deserialize)]
struct AscNameRow {
    #[serde(rename = "Id", default)]
    id: String,
    #[serde(rename = "Name", default)]
    name: String,
}

#[derive(Deserialize)]
struct GemEffectRow {
    #[serde(rename = "Name", default)]
    name: String,
    #[serde(rename = "SupportText", default)]
    support_text: String,
    #[serde(rename = "GrantedEffect")]
    granted_effect: Option<usize>,
}

#[derive(Deserialize)]
struct GrantedEffectUiRow {
    #[serde(rename = "Id", default)]
    id: String,
    #[serde(rename = "ActiveSkill")]
    active_skill: Option<usize>,
}

#[derive(Deserialize)]
struct ActiveSkillUiRow {
    #[serde(rename = "Id", default)]
    id: String,
    #[serde(rename = "DisplayedName", default)]
    displayed_name: String,
}

#[derive(Deserialize)]
struct SkillGemUiRow {
    #[serde(rename = "BaseItemType")]
    base_item_type: Option<usize>,
    #[serde(rename = "GemEffects", default)]
    gem_effects: Vec<usize>,
    #[serde(rename = "GemColour")]
    gem_colour: Option<u8>,
}

#[derive(Deserialize)]
struct BaseItemUiRow {
    #[serde(rename = "Id", default)]
    id: String,
    #[serde(rename = "Name", default)]
    name: String,
}
