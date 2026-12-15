//! Read-only Web catalog projections directly from staged [`GameData`] and
//! in-memory [`BuildData`].

use std::collections::{BTreeMap, BTreeSet};

use pobr_data::catalog::enemy_presets::EnemyPresetsTable;
use pobr_data::catalog::{
    PassiveNodeDef, PassiveNodeKind, PassiveTreeMeta, PassiveUnlockConstraint,
};
use pobr_gamedata::GameData;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::WebDataError;
use super::display::{LinkedName, NativeDisplayTexts, linked_name};
use crate::BuildData;

const ACTIVE_DESC_SCOPE: &str = "ActiveSkills.Description";
const SUPPORT_DESC_SCOPE: &str = "GemEffects.SupportText";

/// Authoritative jewel base projection for item/jewel planners.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct JewelBaseView {
    pub name: String,
    pub drop_level: u32,
    pub tags: Vec<String>,
    pub implicits: Vec<String>,
}

/// Passive node projection matching the Web frontend `PassiveNode` contract
/// (omits large calculation-only `native_stats` payloads).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PassiveNodeView {
    pub skill: u32,
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub kind: PassiveNodeKind,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub stats: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub orbit: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub orbit_index: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y: Option<f64>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub connections: Vec<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ascendancy_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unlock_constraint: Option<PassiveUnlockConstraint>,
}

impl From<&PassiveNodeDef> for PassiveNodeView {
    fn from(node: &PassiveNodeDef) -> Self {
        Self {
            skill: node.skill,
            id: node.id.clone(),
            name: node.name.clone(),
            kind: node.kind,
            stats: node.stats.clone(),
            group: node.group,
            orbit: node.orbit,
            orbit_index: node.orbit_index,
            x: node.x,
            y: node.y,
            connections: node.connections.clone(),
            ascendancy_id: node.ascendancy_id.clone(),
            unlock_constraint: node.unlock_constraint.clone(),
        }
    }
}

/// Per-locale source-bound class and ascendancy display names.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct LocaleClassNames {
    pub classes: BTreeMap<String, Option<String>>,
    pub ascendancies: BTreeMap<String, Option<String>>,
}

/// Class/ascendancy lookup (`i18n/zh-CN/classes.json` merged with native
/// `display_texts.json` `Characters.Name` and `Ascendancy.Name` scopes).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClassNamesView {
    #[serde(default)]
    pub classes: BTreeMap<String, String>,
    #[serde(default)]
    pub ascendancies: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none", skip_deserializing)]
    pub locales: Option<BTreeMap<String, LocaleClassNames>>,
}

/// Description scopes projected from a locale's `display_texts.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GemDescriptionCatalog {
    pub locale: String,
    pub scopes: BTreeMap<String, BTreeMap<String, [Option<String>; 2]>>,
}

/// Compact gem-description lookup index replacing JS-side `granted_effects.json`
/// parsing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GemDescriptionIndex {
    pub scopes: BTreeMap<String, BTreeMap<String, String>>,
    pub variants: BTreeMap<String, Vec<String>>,
    #[serde(rename = "activeSkills")]
    pub active_skills: BTreeMap<String, String>,
    pub requirements: BTreeMap<String, Option<Vec<&'static str>>>,
    pub catalogs: Vec<GemDescriptionCatalog>,
}

/// Returns the staged `overlay/trade_catalog.json` text verbatim (validated).
pub fn trade_catalog_json(game: &GameData) -> Result<String, WebDataError> {
    Ok(game.trade_catalog_json()?)
}

/// Returns all `Jewel` base items projected from `base/base_items.json`.
pub fn jewel_bases(game: &GameData) -> Result<Vec<JewelBaseView>, WebDataError> {
    let bases = game.base_items()?;
    Ok(bases
        .into_iter()
        .filter(|base| base.item_class == "Jewel")
        .map(|base| JewelBaseView {
            name: base.name,
            drop_level: base.drop_level,
            tags: base.tags,
            implicits: base.implicits,
        })
        .collect())
}

/// Projects the requested passive tree (`None` / `""` / `"Default"` / current
/// tree label -> current tree; otherwise historical `versioned_passive_nodes`).
///
/// Reads strictly from in-memory [`BuildData`], never re-reading files that
/// [`GameData::from_memory_releasing`] released during boot.
pub fn passive_tree(
    game: &GameData,
    build: &BuildData,
    tree_version: Option<&str>,
) -> Result<Vec<PassiveNodeView>, WebDataError> {
    let current = game.tree_version().ok();
    let requested = tree_version.map(str::trim).filter(|v| !v.is_empty());
    let table = match requested {
        None | Some("Default") => &build.passive_nodes,
        Some(v) if current == Some(v) => &build.passive_nodes,
        Some(v) => build
            .versioned_passive_nodes
            .get(v)
            .ok_or_else(|| WebDataError::TreeUnavailable(v.to_string()))?,
    };
    let mut nodes: Vec<PassiveNodeView> = table.values().map(PassiveNodeView::from).collect();
    nodes.sort_by_key(|node| node.skill);
    Ok(nodes)
}

/// Returns `base/passive_tree_meta.json`.
pub fn passive_tree_meta(game: &GameData) -> Result<PassiveTreeMeta, WebDataError> {
    Ok(game.passive_tree_meta()?)
}

/// Configuration options in pack order with the loaded patch's debuff rules.
pub fn config_options(game: &GameData) -> Result<Vec<Value>, WebDataError> {
    Ok(game.effective_config_rows()?)
}

/// Returns `base/enemy_presets.json` when present in the snapshot, or `None`.
pub fn enemy_presets(game: &GameData) -> Result<Option<EnemyPresetsTable>, WebDataError> {
    Ok(game.enemy_presets_optional()?)
}

/// Builds the merged class/ascendancy display table (`i18n/zh-CN/classes.json`
/// plus native `display_texts.json` `Characters.Name` and `Ascendancy.Name`).
pub fn class_names(
    game: &GameData,
    catalogs: &[NativeDisplayTexts],
) -> Result<ClassNamesView, WebDataError> {
    let mut legacy: ClassNamesView = game
        .locale_file("zh-CN", "classes.json")?
        .unwrap_or_default();
    if catalogs.is_empty() {
        return Ok(legacy);
    }
    let meta = match game.passive_tree_meta() {
        Ok(meta) => meta,
        Err(pobr_gamedata::LoadError::Io { ref source, .. })
            if source.kind() == std::io::ErrorKind::NotFound =>
        {
            return Ok(legacy);
        }
        Err(err) => return Err(err.into()),
    };
    legacy.locales = Some(native_class_names(&meta, catalogs));
    Ok(legacy)
}

fn native_class_names(
    meta: &PassiveTreeMeta,
    catalogs: &[NativeDisplayTexts],
) -> BTreeMap<String, LocaleClassNames> {
    let mut locales = BTreeMap::new();
    for catalog in catalogs {
        let mut classes: BTreeMap<String, Option<String>> = BTreeMap::new();
        let mut ascendancies: BTreeMap<String, Option<String>> = BTreeMap::new();
        let character_scope = catalog.scopes.get("Characters.Name");
        let ascendancy_scope = catalog.scopes.get("Ascendancy.Name");
        for character in &meta.classes {
            if let Some(scope) = character_scope {
                let matches: Vec<&[Option<String>; 2]> = scope
                    .values()
                    .filter(|pair| pair[0].as_deref() == Some(character.name.as_str()))
                    .collect();
                let entry_is_null = matches!(catalog.entries.get(&character.name), Some(None));
                let hidden = entry_is_null && scope.values().any(|pair| pair[0].is_none());
                if !matches.is_empty() || entry_is_null {
                    let resolved = if matches.len() == 1 && !hidden {
                        matches[0][1]
                            .as_ref()
                            .filter(|text| !text.trim().is_empty())
                            .cloned()
                    } else {
                        None
                    };
                    classes.insert(character.name.clone(), resolved);
                }
            }
            for ascendancy in &character.ascendancies {
                let Some(pair) = ascendancy_scope.and_then(|scope| scope.get(&ascendancy.id))
                else {
                    continue;
                };
                let name = if pair[0].as_deref() == Some(ascendancy.name.as_str()) {
                    pair[1].clone()
                } else {
                    None
                };
                match ascendancies.get(&ascendancy.name) {
                    Some(existing) if existing != &name => {
                        ascendancies.insert(ascendancy.name.clone(), None);
                    }
                    None => {
                        ascendancies.insert(ascendancy.name.clone(), name);
                    }
                    _ => {}
                }
            }
        }
        locales.insert(
            catalog.locale.clone(),
            LocaleClassNames {
                classes,
                ascendancies,
            },
        );
    }
    locales
}

fn validate_gem_description_scopes(
    value: &Value,
) -> Result<BTreeMap<String, BTreeMap<String, String>>, WebDataError> {
    let invalid = || WebDataError::InvalidSidecar("Invalid gem description shape".to_string());
    let scopes = value
        .as_object()
        .and_then(|obj| obj.get("scopes"))
        .and_then(Value::as_object)
        .ok_or_else(invalid)?;
    if scopes.len() != 2 {
        return Err(invalid());
    }
    let mut out = BTreeMap::new();
    for key in [ACTIVE_DESC_SCOPE, SUPPORT_DESC_SCOPE] {
        let scope = scopes
            .get(key)
            .and_then(Value::as_object)
            .ok_or_else(invalid)?;
        let mut map = BTreeMap::new();
        for (id, text) in scope {
            let text = text.as_str().ok_or_else(invalid)?;
            if text.trim().is_empty() {
                return Err(invalid());
            }
            map.insert(id.clone(), text.to_string());
        }
        out.insert(key.to_string(), map);
    }
    Ok(out)
}

/// Builds the compact [`GemDescriptionIndex`] from `overlay/gem_descriptions.json`,
/// in-memory [`BuildData`] (`granted_effects` + `skill_gems`), `overlay/gem_effects.json`,
/// and validated native display catalogs.
///
/// Returns `Ok(None)` without reading dependent files when
/// `overlay/gem_descriptions.json` is absent from the snapshot.
pub fn gem_descriptions(
    game: &GameData,
    build: &BuildData,
    catalogs: impl FnOnce() -> Result<Vec<NativeDisplayTexts>, WebDataError>,
) -> Result<Option<GemDescriptionIndex>, WebDataError> {
    let Some(raw) = game.gem_descriptions_raw()? else {
        return Ok(None);
    };
    let scopes = validate_gem_description_scopes(&raw)?;
    let active_scope = &scopes[ACTIVE_DESC_SCOPE];

    let active_skills: BTreeMap<String, String> = build
        .granted_effects
        .values()
        .filter_map(|effect| {
            let active = effect.active_skill.as_ref()?;
            active_scope
                .contains_key(active)
                .then(|| (effect.id.clone(), active.clone()))
        })
        .collect();

    let mut variants: BTreeMap<String, Vec<String>> = BTreeMap::new();
    if let Some(effects) = game.gem_effects()? {
        for link in effects.gems {
            let ids = variants.entry(link.granted_effect_id).or_default();
            if !ids.contains(&link.variant_id) {
                ids.push(link.variant_id);
            }
        }
    }

    // `BuildData.skill_gems` already reflects `overlay/gem_effects.json` overrides.
    let mut sorted_gems: Vec<_> = build.skill_gems.values().collect();
    sorted_gems.sort_by(|a, b| a.id.cmp(&b.id));
    let mut requirements: BTreeMap<String, Option<Vec<&'static str>>> = BTreeMap::new();
    for gem in sorted_gems {
        let Some(effect) = &gem.granted_effect_id else {
            continue;
        };
        let mut attrs = Vec::with_capacity(3);
        if gem.str_pct > 0 {
            attrs.push("str");
        }
        if gem.dex_pct > 0 {
            attrs.push("dex");
        }
        if gem.int_pct > 0 {
            attrs.push("int");
        }
        match requirements.get(effect) {
            None => {
                requirements.insert(effect.clone(), Some(attrs));
            }
            Some(Some(existing)) if existing != &attrs => {
                requirements.insert(effect.clone(), None);
            }
            _ => {}
        }
    }

    let catalogs = catalogs()?
        .into_iter()
        .map(|catalog| {
            let mut projected = BTreeMap::new();
            for key in [ACTIVE_DESC_SCOPE, SUPPORT_DESC_SCOPE] {
                projected.insert(
                    key.to_string(),
                    catalog.scopes.get(key).cloned().unwrap_or_default(),
                );
            }
            for key in [
                "PoBR.ActiveSkills.Description",
                "PoBR.GemEffects.SupportText",
                "PoBR.Command.ShortDescription",
            ] {
                if let Some(rows) = catalog.scopes.get(key).filter(|rows| !rows.is_empty()) {
                    projected.insert(key.to_string(), rows.clone());
                }
            }
            GemDescriptionCatalog {
                locale: catalog.locale,
                scopes: projected,
            }
        })
        .collect();

    Ok(Some(GemDescriptionIndex {
        scopes,
        variants,
        active_skills,
        requirements,
        catalogs,
    }))
}

/// Different gems can grant the same secondary effect. Resolve the name
/// through that effect's active skill, independently of catalog order.
fn localize_secondary_effects(
    entry: &mut serde_json::Map<String, Value>,
    primary: &str,
    gem_name: &str,
    build: &BuildData,
    catalogs: &[NativeDisplayTexts],
) {
    let Some(forms) = entry.get_mut("effect_forms").and_then(Value::as_array_mut) else {
        return;
    };
    for form in forms {
        let Some(id) = form.get("skill_id").and_then(Value::as_str) else {
            continue;
        };
        if id == primary {
            continue;
        }
        let Some(active) = build
            .granted_effects
            .get(id)
            .and_then(|effect| effect.active_skill.as_deref())
        else {
            continue;
        };
        for catalog in catalogs {
            let key = match catalog.locale.as_str() {
                "zh-CN" => "name_zh_cn",
                "zh-TW" => "name_zh_tw",
                _ => continue,
            };
            let Some([Some(english), Some(name)]) = catalog
                .scopes
                .get("ActiveSkills.DisplayedName")
                .and_then(|scope| scope.get(active))
            else {
                continue;
            };
            // Same-name effects keep the gem's region-specific label (e.g.
            // War Banner). Templates need context this catalog doesn't have.
            let english = english.trim();
            let name = name.trim();
            if !english.eq_ignore_ascii_case(gem_name)
                && !english.is_empty()
                && !name.is_empty()
                && name != english
                && !name.contains(['{', '}', '<', '>', '[', ']'])
            {
                form["effect_name"] = Value::String(english.to_owned());
                form[key] = Value::String(name.to_owned());
            }
        }
    }
}

pub type LegacyGemNames = BTreeMap<String, (String, Option<String>, Option<String>)>;

// A base ID can survive a redesign. Attach the frozen names to the catalog
// for display only, keeping the old ID out of active and additional effects.
fn legacy_names(
    build: &BuildData,
    catalogs: &[NativeDisplayTexts],
) -> BTreeMap<String, LegacyGemNames> {
    let mut names = BTreeMap::<String, LegacyGemNames>::new();
    for catalog in catalogs {
        let Some(scope) = catalog.scopes.get("PoBR.LegacyGem.Name") else {
            continue;
        };
        for (link, pair) in scope {
            let (Some((base, old)), [Some(english), Some(text)]) = (link.split_once('|'), pair)
            else {
                continue;
            };
            let Some(current) = build
                .skill_gems
                .get(base)
                .and_then(|gem| gem.granted_effect_id.as_ref())
            else {
                continue;
            };
            if old == current
                || old.is_empty()
                || english.trim().is_empty()
                || text.trim().is_empty()
            {
                continue;
            }
            let (source, cn, tw) = names
                .entry(current.clone())
                .or_default()
                .entry(old.to_owned())
                .or_insert_with(|| (english.clone(), None, None));
            if source != english {
                continue;
            }
            match catalog.locale.as_str() {
                "zh-CN" => *cn = Some(text.clone()),
                "zh-TW" => *tw = Some(text.clone()),
                _ => {}
            }
        }
    }
    names
}

/// Prefer linked gem bases. A triggered effect without its own translated
/// base may also be named by its exact ActiveSkills ID and current English.
pub fn apply_native_gem_names(
    entries: &mut [Value],
    build: &BuildData,
    catalogs: &[NativeDisplayTexts],
) {
    if catalogs.is_empty() || build.skill_gems.is_empty() {
        return;
    }
    let mut by_effect: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    let mut history = legacy_names(build, catalogs);
    for gem in build.skill_gems.values() {
        if let Some(effect) = gem.granted_effect_id.as_deref() {
            by_effect.entry(effect).or_default().insert(gem.id.as_str());
        }
    }
    for entry in entries {
        let Some(obj) = entry.as_object_mut() else {
            continue;
        };
        let Some(skill_id) = obj
            .get("skill_id")
            .and_then(Value::as_str)
            .map(str::to_owned)
        else {
            continue;
        };
        let Some(english) = obj.get("name").and_then(Value::as_str).map(str::to_owned) else {
            continue;
        };
        localize_secondary_effects(obj, &skill_id, &english, build, catalogs);
        if let Some(names) = history.remove(&skill_id) {
            obj.insert("legacy_names".into(), serde_json::json!(names));
        }
        let ids: Vec<&str> = by_effect
            .get(skill_id.as_str())
            .map(|set| set.iter().copied().collect())
            .unwrap_or_default();
        let mut verified_tw = None;
        for catalog in catalogs {
            let Some(scope) = catalog.scopes.get("BaseItemTypes.Name") else {
                continue;
            };
            let field = match catalog.locale.as_str() {
                "zh-CN" => "name_zh_cn",
                "zh-TW" => "name_zh_tw",
                _ => continue,
            };
            match linked_name(scope, &ids, &english) {
                LinkedName::Unowned => {}
                LinkedName::Resolved(text) if catalog.locale == "zh-TW" => verified_tw = Some(text),
                LinkedName::Resolved(text) => {
                    obj.insert(field.to_string(), Value::String(text.to_string()));
                }
                LinkedName::Unresolved => {
                    obj.insert(field.to_string(), Value::String(english.clone()));
                }
            }
        }
        let international = verified_tw.or_else(|| {
            let id = build
                .granted_effects
                .get(&skill_id)?
                .active_skill
                .as_deref()?;
            let catalog = catalogs.iter().find(|c| c.locale == "zh-TW")?;
            let [source, text] = catalog.scopes.get("ActiveSkills.DisplayedName")?.get(id)?;
            text.as_deref().filter(|s| {
                source.as_deref() == Some(&english) && !s.trim().is_empty() && *s != english
            })
        });
        if let Some(text) = international {
            obj.insert("name_zh_tw".into(), Value::String(text.to_owned()));
            // The English sentinel blocks old dictionary guesses. A verified
            // international name can safely replace it via script conversion.
            if obj.get("name_zh_cn").and_then(Value::as_str) == Some(&english) {
                obj.insert("name_zh_cn".into(), Value::Null);
            }
        }
        // Prefer either verified script over a display-only supplement.
        if ["name_zh_cn", "name_zh_tw"].iter().any(|key| {
            obj.get(*key)
                .and_then(Value::as_str)
                .is_some_and(|s| !s.trim().is_empty() && s != english)
        }) {
            continue;
        }
        for catalog in catalogs {
            let Some(scope) = catalog.scopes.get("PoBR.BaseItemTypes.Name") else {
                continue;
            };
            let field = match catalog.locale.as_str() {
                "zh-CN" => "name_zh_cn",
                "zh-TW" => "name_zh_tw",
                _ => continue,
            };
            if let LinkedName::Resolved(text) = linked_name(scope, &ids, &english) {
                obj.insert(field.to_owned(), Value::String(text.to_owned()));
                obj.insert("supplemented_name".into(), Value::Bool(true));
            }
        }
    }
}

/// Applies native `BaseItemTypes.Name` display names onto serialized item
/// crafting catalog `bases[]` entries (`display_names` map per locale).
pub fn apply_native_craft_base_names(catalog_json: &mut Value, catalogs: &[NativeDisplayTexts]) {
    if catalogs.is_empty() {
        return;
    }
    let Some(bases) = catalog_json.get_mut("bases").and_then(Value::as_array_mut) else {
        return;
    };
    for base in bases {
        let Some(obj) = base.as_object_mut() else {
            continue;
        };
        let Some(id) = obj.get("id").and_then(Value::as_str).map(str::to_owned) else {
            continue;
        };
        let Some(english) = obj.get("name").and_then(Value::as_str).map(str::to_owned) else {
            continue;
        };
        let mut display_names = obj
            .get("display_names")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        for catalog in catalogs {
            let Some(scope) = catalog.scopes.get("BaseItemTypes.Name") else {
                continue;
            };
            let Some(pair) = scope.get(&id) else {
                continue;
            };
            let shown = if pair[0].as_deref() == Some(english.as_str()) {
                pair[1]
                    .as_deref()
                    .filter(|text| !text.trim().is_empty())
                    .unwrap_or(english.as_str())
            } else {
                english.as_str()
            };
            display_names.insert(catalog.locale.clone(), Value::String(shown.to_string()));
        }
        if !display_names.is_empty() {
            obj.insert("display_names".to_string(), Value::Object(display_names));
        }
    }
}
