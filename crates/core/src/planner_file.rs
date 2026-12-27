//! Game Build Planner v1. Inventory entries and level ranges are recommendations only.
use std::collections::{BTreeMap, BTreeSet};

use crate::build_code::{MAX_DECODED_BYTES, import_build_xml};
use crate::build_document::Gem;
use crate::build_export::write_skills;
use crate::{BuildDocument, BuildMeta, GamePack, ImportedBuild, LocalePack};
use serde::{Deserialize, Serialize};

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Planner {
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    author: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    link: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    ascendancy: Option<String>,
    passives: Vec<Entry>,
    skills: Vec<Entry>,
    #[serde(default)]
    inventory_slots: Vec<Hint>,
}

#[derive(Deserialize, Serialize)]
#[serde(untagged)]
enum Interval {
    Level(u32),
    Range([u32; 2]),
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Hint {
    inventory_id: String,
    #[serde(default)]
    slot_x: u32,
    #[serde(default)]
    slot_y: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    unique_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    additional_text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    level_interval: Option<Interval>,
}

#[derive(Deserialize, Serialize)]
#[serde(untagged)]
enum Entry {
    Id(String),
    Detail(Detail),
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Detail {
    id: String,
    #[serde(default)]
    weapon_set: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    additional_text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    level_interval: Option<Interval>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    support_skills: Vec<Entry>,
}

impl Entry {
    fn detail(self) -> Detail {
        match self {
            Self::Id(id) => Detail {
                id,
                ..Default::default()
            },
            Self::Detail(d) => d,
        }
    }
}

fn parse(raw: &str) -> Result<Planner, String> {
    (raw.len() <= MAX_DECODED_BYTES).ok_or("planner file too large")?;
    let p: Planner = serde_json::from_str(raw.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("invalid planner .build: {e}"))?;
    fn valid(interval: &Option<Interval>) -> bool {
        !matches!(interval, Some(Interval::Range([a, b])) if a > b)
    }
    fn check(e: &Entry, skill: bool) -> bool {
        match e {
            Entry::Id(id) => !id.trim().is_empty(),
            Entry::Detail(d) => {
                !d.id.trim().is_empty()
                    && d.weapon_set <= 3
                    && valid(&d.level_interval)
                    && (d.support_skills.is_empty()
                        || skill && d.support_skills.iter().all(|s| check(s, false)))
            }
        }
    }
    (p.skills.len() <= 512
        && p.skills
            .iter()
            .all(|e| !matches!(e, Entry::Detail(d) if d.support_skills.len() >= 64)))
    .ok_or("too many skills or supports")?;
    (!p.name.trim().is_empty()
        && p.passives.iter().all(|e| check(e, false))
        && p.skills.iter().all(|e| check(e, true))
        && p.inventory_slots
            .iter()
            .all(|h| !h.inventory_id.trim().is_empty() && valid(&h.level_interval)))
    .ok_or("invalid planner name, entry, weapon set or level interval")?;
    Ok(p)
}

fn alternate_gem_id(id: &str) -> String {
    if id.contains("/Gems/") {
        id.replace("/Gems/", "/Gem/")
    } else {
        id.replace("/Gem/", "/Gems/")
    }
}

fn gem_hint(text: &str) -> Option<(u16, u16)> {
    let s = text.strip_prefix("Level ")?;
    let (level, q) = match s.split_once(", ") {
        Some((l, q)) => (l, q.strip_suffix("% Quality")?.parse().ok()?),
        None => (s, 0),
    };
    Some((level.parse().ok().filter(|l| *l > 0)?, q))
}

#[derive(Serialize)]
pub struct PlannerImport {
    #[serde(flatten)]
    pub imported: ImportedBuild,
    pub meta: BuildMeta,
}

pub fn import_planner_file(
    raw: &str,
    pack: &GamePack,
    en: Option<&LocalePack>,
) -> Result<PlannerImport, String> {
    let file = parse(raw)?;
    let mut m = BuildMeta {
        name: file.name,
        notes: file.description.unwrap_or_default(),
        active_weapon_set: 1,
        main_socket_group: 1,
        planner_source: Some(raw.to_owned()),
        ..Default::default()
    };
    let mut class = String::new();
    if let Some(id) = file.ascendancy.filter(|s| !s.is_empty()) {
        let name = en.and_then(|l| l.ascendancies.get(&id));
        (pack
            .passives
            .iter()
            .any(|p| p.ascendancy.as_ref() == Some(&id))
            || name.is_some())
        .ok_or("unknown planner ascendancy")?;
        class = crate::wegame::infer_class_from_asc_id(&id).into();
        m.ascendancy_name = name.cloned().unwrap_or(id);
    }
    let mut nodes = BTreeMap::new();
    for n in &pack.passives {
        nodes
            .entry(&n.id)
            .and_modify(|v: &mut u32| *v = (*v).min(n.graph_id))
            .or_insert(n.graph_id);
    }
    // Planner files can name the class-specific effect instead of the graph node.
    for (&id, &target) in pack.class_overrides.get(&class).into_iter().flatten() {
        if let Some(node) = pack.passive(target) {
            nodes.insert(&node.id, id);
        }
    }
    let mut allocated = Vec::new();
    let mut choices = Vec::new();
    let mut seen = BTreeSet::new();
    for e in file.passives.into_iter().map(Entry::detail) {
        let id = *nodes
            .get(&e.id)
            .ok_or_else(|| format!("unknown planner passive {}", e.id))?;
        seen.insert(id).ok_or("duplicate planner passive")?;
        if e.weapon_set > 0 {
            m.weapon_set_nodes[usize::from(e.weapon_set - 1)].push(id);
        }
        if e.weapon_set == 0 {
            allocated.push(id)
        }
        if let Some(c) = e
            .additional_text
            .as_deref()
            .and_then(|s| s.strip_prefix("Attribute: "))
            .filter(|&v| matches!(v, "str" | "dex" | "int"))
        {
            choices.push((id, c.to_owned()));
        }
    }
    let gems: BTreeMap<_, _> = pack
        .gem_effects
        .iter()
        .filter(|(id, _)| id.starts_with("Metadata/Items/Gem"))
        .map(|(k, v)| (k.as_str(), v))
        .collect();
    let resolve = |d: &Detail, support| -> Result<Gem, String> {
        let (&id, sid) = gems
            .get_key_value(d.id.as_str())
            .or_else(|| gems.get_key_value(alternate_gem_id(&d.id).as_str()))
            .ok_or_else(|| format!("unknown planner gem {}", d.id))?;
        pack.primary_skill_set(sid)
            .is_some_and(|s| s.is_support == support)
            .ok_or("invalid planner support or active gem")?;
        let (l, q) = d
            .additional_text
            .as_deref()
            .and_then(gem_hint)
            .unwrap_or((1, 0));
        let mut g = Gem::new(sid, l, q, support);
        g.gem_id = Some(id.into());
        g.resolve(pack);
        Ok(g)
    };
    for d in file.skills.into_iter().map(Entry::detail) {
        let g = m.add_group(resolve(&d, false)?);
        if d.weapon_set > 0 {
            g.sets = Some([1, 2, 3].map(|i| i == d.weapon_set));
        }
        for s in d.support_skills {
            g.gems.push(resolve(&s.detail(), true)?);
        }
    }
    if let Some(index) = m
        .skill_groups
        .iter()
        .position(|g| g.sets.is_none_or(|s| s[0]))
    {
        m.main_socket_group = index + 1;
    } else if let Some(mask) = m.skill_groups.first().and_then(|g| g.sets) {
        m.active_weapon_set = if mask[1] { 2 } else { 3 };
    }
    allocated.extend(&m.weapon_set_nodes[usize::from(m.active_weapon_set - 1)]);
    // Use the same main-skill, support, buff and weapon-set selection as the PoB importer.
    let mut xml = String::from("<PathOfBuilding2><Build level=\"1\"/>");
    write_skills(&mut xml, &m);
    xml.push_str("</PathOfBuilding2>");
    let mut imported = import_build_xml(&xml, Some(pack), None)?;
    imported.meta = None; // PlannerImport carries the original planner metadata.
    imported.build.class_name = class.clone();
    imported.summary.class_name = class;
    imported.summary.ascendancy_name = m.ascendancy_name.clone();
    imported.summary.passive_count = allocated.len();
    imported.build.allocated_passives = allocated;
    imported.build.passive_attribute_choices = choices;
    Ok(PlannerImport { imported, meta: m })
}

fn inventory(slot: &str) -> Option<(&'static str, u32)> {
    let id = match slot {
        "Weapon 1" => "Weapon1",
        "Weapon 1 Swap" => "Weapon2",
        "Weapon 1 Set 3" => "Weapon3",
        "Weapon 2" => "Offhand1",
        "Weapon 2 Swap" => "Offhand2",
        "Weapon 2 Set 3" => "Offhand3",
        "Helmet" => "Helm1",
        "Body Armour" => "BodyArmour1",
        "Gloves" => "Gloves1",
        "Boots" => "Boots1",
        "Belt" => "Belt1",
        "Amulet" => "Amulet1",
        "Ring 1" => "Ring1",
        "Ring 2" => "Ring2",
        "Ring 3" => "Ring3",
        _ => {
            return ["Flask 1", "Flask 2", "Charm 1", "Charm 2", "Charm 3"]
                .iter()
                .position(|&s| s == slot)
                .map(|i| ("Flask1", i as u32));
        }
    };
    Some((id, 0))
}

#[derive(Serialize)]
pub struct PlannerExport {
    pub json: String,
    pub warnings: Vec<String>,
}

fn prior(entries: Vec<Entry>) -> BTreeMap<String, Detail> {
    entries
        .into_iter()
        .map(Entry::detail)
        .map(|d| (d.id.clone(), d))
        .collect()
}

fn gem_entry(g: &Gem, previous: &mut BTreeMap<String, Detail>) -> Detail {
    let id = g.gem_id.as_ref().unwrap();
    let mut d = previous
        .remove(id)
        .or_else(|| previous.remove(&alternate_gem_id(id)))
        .unwrap_or_default();
    d.id.clone_from(id);
    if d.additional_text
        .as_deref()
        .is_none_or(|t| gem_hint(t).is_some())
    {
        d.additional_text = Some(format!("Level {}, {}% Quality", g.level, g.quality));
    }
    d
}

pub fn export_planner_file(
    mut doc: BuildDocument,
    pack: &GamePack,
    en: Option<&LocalePack>,
) -> Result<PlannerExport, String> {
    let (b, m) = (&doc.build, &mut doc.meta);
    m.prepare(b, pack)?;
    let mut p = match m.planner_source.as_deref() {
        Some(raw) => parse(raw)?,
        None => Planner::default(),
    };
    p.name = if m.name.trim().is_empty() {
        "PoBR".into()
    } else {
        m.name.clone()
    };
    p.description = (!m.notes.is_empty()).then(|| m.notes.clone());
    let asc = m.ascendancy_id(pack, en)?;
    p.ascendancy = (!asc.is_empty()).then(|| asc.to_owned());
    let mut warnings = Vec::new();
    for (node, effect) in &b.passive_variant_overrides {
        warnings.push(format!("Variant {node}/{effect}"));
    }
    let mut old = prior(std::mem::take(&mut p.passives));
    let mut native_ids = BTreeSet::new();
    let mut seen = BTreeSet::new();
    for &id in b
        .allocated_passives
        .iter()
        .chain(m.weapon_set_nodes.iter().flatten())
    {
        if !seen.insert(id) {
            continue;
        }
        let Some(n) = pack.passive(id) else {
            warnings.push(format!("Passive {id}"));
            continue;
        };
        if !native_ids.insert(&n.id) || n.id.trim().is_empty() {
            warnings.push(format!("Passive {id}"));
            continue;
        }
        let alias = pack
            .class_overrides
            .get(&b.class_name)
            .and_then(|m| pack.passive(*m.get(&id)?));
        let mut d = old
            .remove(&n.id)
            .or_else(|| old.remove(&alias?.id))
            .unwrap_or_else(|| Detail {
                id: n.id.clone(),
                ..Default::default()
            });
        d.weapon_set = m
            .weapon_set_nodes
            .iter()
            .position(|v| v.contains(&id))
            .map_or(0, |i| i as u8 + 1);
        if let Some((_, attr)) = b.passive_attribute_choices.iter().find(|(k, _)| *k == id) {
            d.additional_text = Some(format!("Attribute: {attr}"));
        } else if matches!(
            d.additional_text.as_deref(),
            Some("Attribute: str" | "Attribute: dex" | "Attribute: int")
        ) {
            d.additional_text = None;
        }
        p.passives.push(Entry::Detail(d));
    }
    let mut old = prior(std::mem::take(&mut p.skills));
    for group in m.skill_groups.iter().filter(|g| g.enabled) {
        let mut gems = Vec::new();
        for g in group.gems.iter().filter(|g| g.enabled) {
            if g.corrupted {
                warnings.push(format!("Gem corruption {}", g.skill_id));
            }
            if g.gem_id.is_some()
                && pack.primary_skill_set(&g.skill_id).is_some_and(|s| {
                    s.is_support == g.is_support && !crate::resolve::has_ci(&s.skill_types, "Meta")
                })
            {
                gems.push(g);
            } else {
                warnings.push(g.skill_id.clone());
            }
        }
        for g in gems.iter().filter(|g| !g.is_support) {
            let mut d = gem_entry(g, &mut old);
            let mask = group.sets.unwrap_or([true; 3]);
            d.weapon_set = match mask.iter().filter(|&&b| b).count() {
                1 => mask.iter().position(|&b| b).unwrap() as u8 + 1,
                3 => 0,
                _ => {
                    warnings.push(format!("Weapon mask {}", g.skill_id));
                    0
                }
            };
            let mut supports = prior(std::mem::take(&mut d.support_skills));
            d.support_skills = gems
                .iter()
                .filter(|g| g.is_support)
                .map(|s| Entry::Detail(gem_entry(s, &mut supports)))
                .collect();
            p.skills.push(Entry::Detail(d));
        }
    }
    for (slot, text) in &m.items {
        let Some((id, x)) = inventory(slot) else {
            warnings.push(slot.clone());
            continue;
        };
        p.inventory_slots
            .retain(|h| !(h.inventory_id == id && h.slot_x == x && h.slot_y == 0));
        p.inventory_slots.push(Hint {
            inventory_id: id.into(),
            slot_x: x,
            additional_text: Some(text.replace(['{', '}'], "")),
            ..Default::default()
        });
    }
    let json = serde_json::to_string_pretty(&p).map_err(|e| e.to_string())?;
    (json.len() <= MAX_DECODED_BYTES).ok_or("planner file too large")?;
    Ok(PlannerExport { json, warnings })
}
