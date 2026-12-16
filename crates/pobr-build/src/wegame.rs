//! Public WeGame share responses and GGG/WeGame trade item JSON -> the
//! editable [`DecodedBuild`] contract and canonical PoB item text.
//!
//! Wire fields follow WeGame's Profile endpoints and PoB2 `ImportTab.lua`.
//! No networking or global state lives here: callers supply the JSON payload,
//! lazy game-data accessors, and a `zh-CN` line translator.

use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;

use pobr_gamedata::GameData;
use pobr_item::ModLineAnnotations;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::build_data::BuildData;
use crate::build_file::{
    BuildFileError, DecodedBuild, DecodedCharacter, DecodedGem, DecodedImportWarning, DecodedItems,
    DecodedLoadout, DecodedNamedSet, DecodedSlotItem, DecodedSocketGroup, DecodedSocketJewel,
    DecodedTree, DecodedUtilitySlot, DecodedWeaponSwap, ImportWarningKind,
};
use crate::xml_build::default_quest_stat_reward_texts;

/// WeGame profiles come from the zh-CN (Tencent) client: their text is in that locale.
pub const WEGAME_LOCALE: &str = "zh-CN";

/// Whether a skill effect id belongs to a unique-item-only variant rather than
/// an ordinary skill gem.
pub fn is_unique_only_skill(skill_id: &str) -> bool {
    skill_id.starts_with("Unique")
}

#[derive(Deserialize)]
struct Share {
    format: String,
    version: u32,
    role: Role,
    equipments: Vec<Value>,
    talent_tree: TalentTree,
    jewel_data: String,
    skills: Vec<Value>,
}

#[derive(Deserialize)]
struct Role {
    level: u32,
    class_name: String,
}

#[derive(Deserialize)]
struct TalentTree {
    hashes: Vec<u32>,
    #[serde(default)]
    skill_overrides: BTreeMap<u32, Value>,
    #[serde(default)]
    specialisations: BTreeMap<String, Vec<u32>>,
    quest_stats: Vec<String>,
}

/// Per-item outcome returned by [`import_trade_items`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(untagged)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub enum TradeItemImportResult {
    Ok {
        text: String,
        warnings: BTreeSet<String>,
    },
    Err {
        error: String,
    },
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or("")
}

fn array<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value
        .get(key)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

/// GGG keyword markup is display text, not a PoB annotation. Jewel roll
/// ranges are informational: keep the actual rolled number before `(min-max)`.
pub fn clean_wegame_text(input: &str) -> String {
    let mut out = String::new();
    let mut rest = input;
    while let Some(start) = rest.find('[') {
        out.push_str(&rest[..start]);
        let Some(end) = rest[start..].find(']') else {
            out.push_str(&rest[start..]);
            return out;
        };
        let inner = &rest[start + 1..start + end];
        out.push_str(inner.rsplit('|').next().unwrap_or(inner));
        rest = &rest[start + end + 1..];
    }
    out.push_str(rest);
    let mut result = String::new();
    rest = &out;
    while let Some(start) = rest.find(" (") {
        result.push_str(&rest[..start]);
        let Some(end) = rest[start + 2..].find(')') else {
            result.push_str(&rest[start..]);
            return result;
        };
        let range = &rest[start + 2..start + 2 + end];
        if !range.contains('-')
            || !range
                .chars()
                .all(|c| c.is_ascii_digit() || matches!(c, '-' | '+' | '.'))
        {
            result.push_str(&rest[start..start + end + 3]);
        }
        rest = &rest[start + end + 3..];
    }
    result.push_str(rest);
    result
}

struct ItemContext<'a> {
    game_opt: &'a dyn Fn() -> Option<Rc<GameData>>,
    translate_line: &'a dyn Fn(&str) -> Option<String>,
    quality_labels: OnceCell<BTreeMap<String, Option<String>>>,
    profile_bases: HashMap<String, Option<String>>,
}

impl<'a> ItemContext<'a> {
    fn new(
        game_opt: &'a dyn Fn() -> Option<Rc<GameData>>,
        translate_line: &'a dyn Fn(&str) -> Option<String>,
    ) -> Self {
        Self {
            game_opt,
            translate_line,
            quality_labels: OnceCell::new(),
            profile_bases: HashMap::new(),
        }
    }

    fn canonical(&self, input: &str) -> String {
        let line = clean_wegame_text(input);
        (self.translate_line)(&line).unwrap_or(line)
    }

    fn catalyst_quality_labels(&self) -> &BTreeMap<String, Option<String>> {
        self.quality_labels
            .get_or_init(|| load_catalyst_quality_labels((self.game_opt)().as_deref()))
    }
}

fn property_number(raw: &str) -> Option<u32> {
    // The value may carry a trailing note ("20(最高等级)", "+20%"): the number leads.
    let raw = raw.trim_start_matches('+');
    let digits = raw.len() - raw.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    raw[..digits].parse().ok()
}

fn property(item: &Value, property_type: u64) -> Option<u32> {
    array(item, "properties").iter().find_map(|p| {
        if p["type"].as_u64() != Some(property_type) {
            return None;
        }
        property_number(p["values"][0][0].as_str()?)
    })
}

fn is_catalyst_quality(name: &str) -> bool {
    name.starts_with("Quality (") && name.ends_with(" Modifiers)")
}

fn load_catalyst_quality_labels(game: Option<&GameData>) -> BTreeMap<String, Option<String>> {
    #[derive(Deserialize)]
    struct DisplayTexts {
        entries: BTreeMap<String, Option<String>>,
    }

    // Reverse only exact, unambiguous catalyst labels from the installed locale.
    let mut labels = BTreeMap::new();
    if let Some(game) = game
        && let Ok(Some(catalog)) =
            game.locale_file::<DisplayTexts>(WEGAME_LOCALE, "display_texts.json")
    {
        for (en, localized) in catalog.entries {
            if let Some(localized) = localized {
                let label = is_catalyst_quality(&en).then_some(en);
                labels
                    .entry(localized)
                    .and_modify(|entry| *entry = None)
                    .or_insert(label);
            }
        }
        labels.retain(|_, en| en.is_some());
    }
    labels
}

fn quality_line(property: &Value, ctx: &ItemContext<'_>) -> Option<String> {
    let name = clean_wegame_text(text(property, "name"));
    let name = name.trim().trim_end_matches([':', '：']).trim_end();
    let raw = property["values"][0][0].as_str()?;
    if matches!(name, "" | "Quality" | "品质" | "品質") {
        let value = property_number(raw)?;
        return Some(format!("Quality: {value}"));
    }
    let catalyst = if is_catalyst_quality(name) {
        Some(name)
    } else if name.starts_with("品质") {
        ctx.catalyst_quality_labels()
            .get(name)
            .and_then(Option::as_deref)
    } else {
        None
    };
    // The listed modifiers already include catalyst quality in their rolls.
    // Retain the displayed value, using metadata for unidentified properties.
    Some(match catalyst {
        Some(name) => format!("{name}: {raw}"),
        None => format!("Note: {name}: {raw}"),
    })
}

fn rarity(value: u64) -> &'static str {
    match value {
        0 => "NORMAL",
        1 => "MAGIC",
        3 => "UNIQUE",
        _ => "RARE",
    }
}

const SPECIAL_MOD_FIELDS: [(&str, &str); 4] = [
    ("craftedMods", "crafted"),
    ("fracturedMods", "fractured"),
    ("desecratedMods", "desecrated"),
    ("mutatedMods", "mutated"),
];

struct ItemMod {
    lines: Vec<String>,
    flags: BTreeMap<&'static str, bool>,
}

impl ItemMod {
    fn render_lines(self, field: &str) -> impl Iterator<Item = String> {
        let prefix = ModLineAnnotations {
            enchant: field == "enchantMods",
            rune: field == "runeMods",
            crafted: self.flags.get("crafted") == Some(&true),
            fractured: self.flags.get("fractured") == Some(&true),
            desecrated: self.flags.get("desecrated") == Some(&true),
            mutated: self.flags.get("mutated") == Some(&true),
            ..Default::default()
        }
        .render_prefix();
        self.lines
            .into_iter()
            .map(move |line| format!("{prefix}{line}"))
    }
}

fn item_mods<'a>(
    item: &'a Value,
    field: &str,
    ctx: &'a ItemContext<'a>,
) -> impl Iterator<Item = ItemMod> + use<'a> {
    array(item, field).iter().filter_map(|entry| {
        let raw = entry.as_str().unwrap_or_else(|| text(entry, "description"));
        let lines: Vec<_> = raw
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(|line| ctx.canonical(line))
            .collect();
        if lines.is_empty() {
            return None;
        }
        let flags = entry
            .get("flags")
            .filter(|f| f.is_object())
            .unwrap_or(entry);
        let flags = SPECIAL_MOD_FIELDS
            .iter()
            .filter_map(|&(_, flag)| Some((flag, flags[flag].as_bool()?)))
            .collect();
        Some(ItemMod { lines, flags })
    })
}

fn explicit_mods(item: &Value, ctx: &ItemContext<'_>) -> Vec<ItemMod> {
    let mut mods: Vec<_> = item_mods(item, "explicitMods", ctx).collect();
    let explicit_count = mods.len();
    for (field, flag) in SPECIAL_MOD_FIELDS {
        let earlier_count = mods.len();
        let mut matched = BTreeSet::new();
        for mut entry in item_mods(item, field, ctx) {
            // Match whole descriptions one-to-one across lists. Different affixes
            // may legitimately share individual lines or recur in the same list.
            entry.flags.insert(flag, true);
            let matches = |(index, existing): &(usize, &ItemMod)| {
                !matched.contains(index)
                    && existing.lines == entry.lines
                    && entry.flags.iter().all(|(key, value)| {
                        existing.flags.get(key).is_none_or(|other| other == value)
                    })
            };
            let duplicate = mods[..earlier_count]
                .iter()
                .enumerate()
                .filter(matches)
                .find(|(_, existing)| {
                    entry
                        .flags
                        .iter()
                        .any(|(key, value)| *value && existing.flags.get(key) == Some(&true))
                })
                .or_else(|| {
                    mods[..explicit_count]
                        .iter()
                        .enumerate()
                        .filter(matches)
                        .find(|(_, existing)| !existing.flags.values().any(|&present| present))
                });
            if let Some((index, _)) = duplicate {
                matched.insert(index);
                mods[index].flags.extend(entry.flags);
            } else {
                mods.push(entry);
            }
        }
    }
    mods
}

/// Utility recovery/charge properties are tooltip metadata, not modifiers.
/// Keep their display values without injecting them into the active-effect model.
fn display_property(property: &Value) -> Option<String> {
    let values: Vec<_> = array(property, "values")
        .iter()
        .filter_map(|value| value[0].as_str())
        .map(clean_wegame_text)
        .collect();
    if values.is_empty() {
        return None;
    }
    let mut name = clean_wegame_text(text(property, "name"))
        .trim_end_matches([':', '：'])
        .to_string();
    if property["displayMode"].as_u64() == Some(3) {
        for (index, value) in values.iter().enumerate() {
            name = name.replace(&format!("{{{index}}}"), value);
        }
        Some(name)
    } else {
        Some(format!("{name}: {}", values.join(", ")))
    }
}

fn requirement_lines(item: &Value) -> Vec<String> {
    array(item, "requirements")
        .iter()
        .filter_map(|requirement| {
            let name = clean_wegame_text(text(requirement, "name"));
            let label = match name.trim_end_matches(':') {
                "Level" | "等级" | "等級" => "LevelReq",
                "Str" | "Strength" | "力量" => "Str",
                "Dex" | "Dexterity" | "敏捷" => "Dex",
                "Int" | "Intelligence" | "智慧" | "智力" => "Int",
                _ => {
                    return display_property(requirement)
                        .map(|line| format!("Note: Requirement - {line}"));
                }
            };
            let raw = requirement["values"][0][0].as_str()?;
            match raw.trim().parse::<u32>() {
                Ok(value) => Some(format!("{label}: {value}")),
                Err(_) => {
                    display_property(requirement).map(|line| format!("Note: Requirement - {line}"))
                }
            }
        })
        .collect()
}

fn skipped_item_warning(slot: impl Into<String>, reason: &str) -> DecodedImportWarning {
    let slot = slot.into();
    let message = format!("Skipped item in {slot}: {reason}");
    DecodedImportWarning::with_target(ImportWarningKind::SkippedItem, slot, message)
}

fn item_text_structured(
    item: &Value,
    warnings: &mut BTreeSet<DecodedImportWarning>,
    ctx: &ItemContext<'_>,
    report_equipment_jewels: bool,
) -> Result<String, String> {
    let base_type = text(item, "baseType").trim();
    let raw_base = clean_wegame_text(if base_type.is_empty() {
        text(item, "typeLine").trim()
    } else {
        base_type
    })
    .trim()
    .to_owned();
    let base = match ctx.profile_bases.get(&raw_base) {
        Some(Some(english)) => english.clone(),
        Some(None) => {
            warnings.insert(DecodedImportWarning::with_target(
                ImportWarningKind::AmbiguousItemBase,
                raw_base.clone(),
                format!("Ambiguous item base: {raw_base}"),
            ));
            raw_base
        }
        None => (ctx.translate_line)(&raw_base).unwrap_or(raw_base),
    }
    .trim()
    .to_owned();
    if base.is_empty() {
        return Err("WeGame item is missing its base type".into());
    }
    let rarity = rarity(item["frameType"].as_u64().unwrap_or(2));
    let mut lines = vec![format!("Rarity: {rarity}")];
    if matches!(rarity, "RARE" | "UNIQUE") {
        let name = ctx.canonical(text(item, "name"));
        lines.push(if name.is_empty() { base.clone() } else { name });
    }
    lines.extend([base.clone(), "--------".into()]);
    // PoB magic items have one name line. A fabricated title makes the UI
    // treat the real base as an affix. Keep the canonical base for exact calc
    // lookup and retain WeGame's prefixed/suffixed display name as metadata.
    if rarity == "MAGIC" {
        let original_name = clean_wegame_text(if text(item, "typeLine").is_empty() {
            text(item, "name")
        } else {
            text(item, "typeLine")
        });
        if !original_name.is_empty() && original_name != base {
            lines.push(format!("Note: {original_name}"));
        }
    }
    if let Some(level) = item["ilvl"].as_u64() {
        lines.push(format!("Item Level: {level}"));
    }
    lines.extend(requirement_lines(item));
    if let Some(line) = array(item, "properties")
        .iter()
        .filter(|p| p["type"].as_u64() == Some(6))
        .find_map(|p| quality_line(p, ctx))
    {
        lines.push(line);
    }
    if base.ends_with(" Flask") || base.ends_with(" Charm") {
        for property in array(item, "properties") {
            if property["type"].as_u64() != Some(6)
                && let Some(line) = display_property(property)
            {
                lines.push(format!("Note: {line}"));
            }
        }
    }
    let sockets = array(item, "sockets");
    if !sockets.is_empty() {
        let kinds: Vec<_> = sockets
            .iter()
            .map(|s| if text(s, "type") == "jewel" { "J" } else { "S" })
            .collect();
        lines.push(format!("Sockets: {}", kinds.join(" ")));
        for (index, socket) in sockets.iter().enumerate() {
            let socketed = array(item, "socketedItems")
                .iter()
                .find(|r| r["socket"].as_u64() == Some(index as u64));
            if text(socket, "type") == "jewel" {
                if report_equipment_jewels && socketed.is_some() {
                    warnings.insert(DecodedImportWarning::plain(
                        ImportWarningKind::EquipmentJewelsReview,
                        "Equipment-socketed jewels require manual review.",
                    ));
                }
                continue;
            }
            if let Some(rune) = socketed {
                let name = ctx.canonical(text(rune, "baseType"));
                if !name.is_empty() && !name.eq_ignore_ascii_case("None") {
                    lines.push(format!("Rune: {name}"));
                }
            }
        }
    }
    // Rolled defences are consumed by the existing item parser, which
    // prevents local modifiers from applying a second time.
    for p in array(item, "properties") {
        let label = match p["type"].as_u64() {
            Some(16) => "Armour",
            Some(17) => "Evasion Rating",
            Some(18) => "Energy Shield",
            _ => continue,
        };
        if let Some(value) = p["values"][0][0].as_str() {
            lines.push(format!("{label}: {value}"));
        }
    }
    if item["corrupted"].as_bool() == Some(true) {
        lines.push("Corrupted".into());
    }
    lines.push("--------".into());
    let implicit: Vec<_> = item_mods(item, "implicitMods", ctx)
        .flat_map(|entry| entry.render_lines("implicitMods"))
        .collect();
    lines.push(format!("Implicits: {}", implicit.len()));
    lines.extend(implicit);
    lines.push("--------".into());
    for (field, mods) in [
        ("enchantMods", item_mods(item, "enchantMods", ctx).collect()),
        ("runeMods", item_mods(item, "runeMods", ctx).collect()),
        ("explicitMods", explicit_mods(item, ctx)),
    ] {
        for mut entry in mods {
            entry.lines.retain(|line| {
                // Shaman bond lines require a separate class-only model.
                let bonded = line.starts_with("羁绊")
                    || line.starts_with("Bonded:")
                    || line.contains("ShamanOnlyMods");
                if bonded {
                    warnings.insert(DecodedImportWarning::plain(
                        ImportWarningKind::ShamanBondOmitted,
                        "Shaman-only rune bonuses were not applied.",
                    ));
                }
                !bonded
            });
            lines.extend(entry.render_lines(field));
        }
    }
    let rendered = lines.join("\n");
    if let Err(err) = pobr_item::calculation::parse_pob_xml_item(&rendered) {
        return Err(format!("WeGame item could not be parsed: {err}"));
    }
    Ok(rendered)
}

fn item_text(
    item: &Value,
    warnings: &mut BTreeSet<String>,
    ctx: &ItemContext<'_>,
) -> Result<String, String> {
    let mut structured = BTreeSet::new();
    let text = item_text_structured(item, &mut structured, ctx, true)?;
    warnings.extend(structured.into_iter().map(|warning| warning.message));
    Ok(text)
}

fn collect_equipment_jewels(
    item: &Value,
    pob_slot: &str,
    ctx: &ItemContext<'_>,
    equipment_jewels: &mut Vec<DecodedSlotItem>,
    seen_slots: &mut BTreeSet<String>,
    warnings: &mut BTreeSet<DecodedImportWarning>,
) {
    let sockets = array(item, "sockets");
    let socketed = array(item, "socketedItems");
    let mut jewel_index = 0usize;
    for (index, socket) in sockets.iter().enumerate() {
        if text(socket, "type") != "jewel" {
            continue;
        }
        jewel_index += 1;
        let Some(jewel) = socketed
            .iter()
            .find(|entry| entry["socket"].as_u64() == Some(index as u64))
        else {
            continue;
        };
        let jewel_slot = format!("{pob_slot} Jewel Socket {jewel_index}");
        if !seen_slots.insert(jewel_slot.clone()) {
            warnings.insert(skipped_item_warning(
                jewel_slot,
                "duplicate equipment jewel slot",
            ));
            continue;
        }
        let mut jewel_warnings = BTreeSet::new();
        match item_text_structured(jewel, &mut jewel_warnings, ctx, true) {
            Ok(text) => {
                warnings.extend(jewel_warnings);
                equipment_jewels.push(DecodedSlotItem {
                    slot: jewel_slot,
                    text,
                });
            }
            Err(reason) => {
                warnings.insert(skipped_item_warning(jewel_slot, &reason));
            }
        }
    }
}

/// Converts a single GGG/WeGame trade/profile item JSON object into canonical
/// PoB item text, collecting non-fatal import warnings.
pub fn item_to_text(
    item: &Value,
    warnings: &mut BTreeSet<String>,
    game: impl Fn() -> Option<Rc<GameData>>,
    translate_line: impl Fn(&str) -> Option<String>,
) -> Result<String, String> {
    let ctx = ItemContext::new(&game, &translate_line);
    item_text(item, warnings, &ctx)
}

/// Converts up to 100 GGG/WeGame trade/profile item JSON objects into
/// canonical PoB item texts while isolating per-item errors.
pub fn import_trade_items(
    items: &[Value],
    game: impl Fn() -> Option<Rc<GameData>>,
    translate_line: impl Fn(&str) -> Option<String>,
) -> Result<Vec<TradeItemImportResult>, String> {
    if items.len() > 100 {
        return Err("At most 100 trade items per import".into());
    }
    let ctx = ItemContext::new(&game, &translate_line);
    Ok(items
        .iter()
        .map(|item| {
            let mut warnings = BTreeSet::new();
            match item_text(item, &mut warnings, &ctx) {
                Ok(text) => TradeItemImportResult::Ok { text, warnings },
                Err(error) => TradeItemImportResult::Err { error },
            }
        })
        .collect())
}

/// JSON-in / JSON-out entry point for [`import_trade_items`].
pub fn import_trade_items_json(
    input: &str,
    game: impl Fn() -> Option<Rc<GameData>>,
    translate_line: impl Fn(&str) -> Option<String>,
) -> Result<String, String> {
    let items: Vec<Value> = serde_json::from_str(input).map_err(|e| e.to_string())?;
    let result = import_trade_items(&items, game, translate_line)?;
    serde_json::to_string(&result).map_err(|e| e.to_string())
}

enum EquipmentTarget {
    Equipped {
        slot: &'static str,
        pob_slot: &'static str,
    },
    Alternate {
        slot: &'static str,
        pob_slot: &'static str,
    },
    Third {
        slot: &'static str,
        pob_slot: &'static str,
    },
    Limb {
        slot: &'static str,
        pob_slot: &'static str,
    },
    Flask {
        slot: String,
    },
}

fn classify_equipment_slot(item: &Value) -> Option<EquipmentTarget> {
    Some(match text(item, "inventoryId") {
        "Weapon" => EquipmentTarget::Equipped {
            slot: "weapon1",
            pob_slot: "Weapon 1",
        },
        "Offhand" => EquipmentTarget::Equipped {
            slot: "weapon2",
            pob_slot: "Weapon 2",
        },
        "Weapon2" => EquipmentTarget::Alternate {
            slot: "weapon1",
            pob_slot: "Weapon 1 Swap",
        },
        "Offhand2" => EquipmentTarget::Alternate {
            slot: "weapon2",
            pob_slot: "Weapon 2 Swap",
        },
        "Weapon3" => EquipmentTarget::Third {
            slot: "weapon1",
            pob_slot: "Weapon 1 Set 3",
        },
        "Offhand3" => EquipmentTarget::Third {
            slot: "weapon2",
            pob_slot: "Weapon 2 Set 3",
        },
        "Helm" => EquipmentTarget::Equipped {
            slot: "helmet",
            pob_slot: "Helmet",
        },
        "BodyArmour" => EquipmentTarget::Equipped {
            slot: "bodyarmour",
            pob_slot: "Body Armour",
        },
        "Gloves" => EquipmentTarget::Equipped {
            slot: "gloves",
            pob_slot: "Gloves",
        },
        "Boots" => EquipmentTarget::Equipped {
            slot: "boots",
            pob_slot: "Boots",
        },
        "Amulet" => EquipmentTarget::Equipped {
            slot: "amulet",
            pob_slot: "Amulet",
        },
        "Ring" => EquipmentTarget::Equipped {
            slot: "ring1",
            pob_slot: "Ring 1",
        },
        "Ring2" => EquipmentTarget::Equipped {
            slot: "ring2",
            pob_slot: "Ring 2",
        },
        "Belt" => EquipmentTarget::Equipped {
            slot: "belt",
            pob_slot: "Belt",
        },
        // The character API names the limbs by side; the build's first
        // arm and leg are the right ones.
        "IncursionArmRight" => EquipmentTarget::Limb {
            slot: "arm1",
            pob_slot: "Arm 1",
        },
        "IncursionArmLeft" => EquipmentTarget::Limb {
            slot: "arm2",
            pob_slot: "Arm 2",
        },
        "IncursionLegRight" => EquipmentTarget::Limb {
            slot: "leg1",
            pob_slot: "Leg 1",
        },
        "IncursionLegLeft" => EquipmentTarget::Limb {
            slot: "leg2",
            pob_slot: "Leg 2",
        },
        "Flask" => {
            return item["x"].as_u64().filter(|x| *x <= 4).map(|x| {
                let slot = if x < 2 {
                    format!("Flask {}", x + 1)
                } else {
                    format!("Charm {}", x - 1)
                };
                EquipmentTarget::Flask { slot }
            });
        }
        _ => return None,
    })
}

type GemNames = HashMap<(String, bool), BTreeSet<String>>;

#[derive(Deserialize, Default)]
struct ProfileDisplayTexts {
    #[serde(default)]
    scopes: ProfileScopes,
}

#[derive(Deserialize, Default)]
struct ProfileScopes {
    #[serde(rename = "BaseItemTypes.Name", default)]
    bases: BTreeMap<String, [Option<String>; 2]>,
}

#[derive(Default)]
struct ProfileNames {
    gems: GemNames,
    bases: HashMap<String, Option<String>>,
}

/// Only current Simplified Chinese names are authoritative for a Tencent profile.
/// A base ID can be reused with a different English name between patches.
fn profile_names(data: &BuildData, scopes: ProfileScopes) -> ProfileNames {
    let mut names = ProfileNames::default();
    for (id, [source, localized]) in scopes.bases {
        let (Some(english), Some(localized)) = (source, localized) else {
            continue;
        };
        let localized = localized.trim();
        if localized.is_empty() || data.base_item_names.get(&id) != Some(&english) {
            continue;
        }
        if let Some(gem) = data.skill_gems.get(&id) {
            if let Some(effect) = &gem.granted_effect_id {
                names
                    .gems
                    .entry((localized.to_owned(), gem.is_support))
                    .or_default()
                    .insert(effect.clone());
            }
        } else {
            names
                .bases
                .entry(localized.to_owned())
                .and_modify(|name| {
                    if name.as_ref() != Some(&english) {
                        *name = None;
                    }
                })
                .or_insert(Some(english));
        }
    }
    // English imports must resolve to a current effect, too.
    for gem in data.skill_gems.values() {
        if let (Some(effect), Some(name)) =
            (&gem.granted_effect_id, data.base_item_names.get(&gem.id))
        {
            names
                .gems
                .entry((name.clone(), gem.is_support))
                .or_default()
                .insert(effect.clone());
        }
    }
    let item_only = |effect: &str| {
        is_unique_only_skill(effect)
            || data
                .item_granted_skill_variants
                .iter()
                .any(|variant| variant.granted_effect_id == effect)
    };
    for effects in names.gems.values_mut() {
        if effects.len() > 1 && effects.iter().any(|effect| !item_only(effect)) {
            effects.retain(|effect| !item_only(effect));
        }
    }
    names
}

fn gem(
    item: &Value,
    names: &GemNames,
    warnings: &mut BTreeSet<DecodedImportWarning>,
) -> Option<DecodedGem> {
    let base = text(item, "baseType").trim();
    let name = clean_wegame_text(if base.is_empty() {
        text(item, "typeLine").trim()
    } else {
        base
    });
    if name.is_empty() {
        warnings.insert(DecodedImportWarning::plain(
            ImportWarningKind::UnknownGem,
            "Unknown or ambiguous gem: ",
        ));
        return None;
    }
    let support = item["support"].as_bool() == Some(true);
    let id = names
        .get(&(name.clone(), support))
        .filter(|ids| ids.len() == 1)
        .and_then(|ids| ids.first());
    if id.is_none() {
        warnings.insert(DecodedImportWarning::with_target(
            ImportWarningKind::UnknownGem,
            name.clone(),
            format!("Unknown or ambiguous gem: {name}"),
        ));
    }
    let level = property(item, 5).unwrap_or_else(|| {
        if !support {
            warnings.insert(DecodedImportWarning::with_target(
                ImportWarningKind::MissingGemLevel,
                name.clone(),
                format!("Missing gem level; using level 1: {name}"),
            ));
        }
        1
    });
    Some(DecodedGem {
        count: None,
        enable_global_1: None,
        enable_global_2: None,
        // Keep the original label on an unresolved slot, just as a PoB
        // import does. An empty effect ID cannot contribute to calculation.
        skill_id: id.cloned().unwrap_or_default(),
        level,
        quality: property(item, 6).unwrap_or(0),
        enabled: true,
        stat_set_index: None,
        stat_set_indexes: std::collections::BTreeMap::new(),
        name_spec: id.is_none().then_some(name),
        // The same flag a corrupted piece of equipment carries.
        corrupted: item["corrupted"].as_bool() == Some(true),
        minion: None,
        minion_skill: None,
    })
}

/// Decodes a parsed WeGame share bundle JSON object into [`DecodedBuild`].
///
/// Format/version/level validation runs before consulting `data` or `game` so
/// invalid bundles fail with [`BuildFileError::Decode`] even before data is
/// initialized.
pub fn decode_wegame_share<E>(
    value: Value,
    data: impl Fn() -> Result<Rc<BuildData>, E>,
    game: impl Fn() -> Result<Rc<GameData>, E>,
    translate_line: impl Fn(&str) -> Option<String>,
) -> Result<DecodedBuild, BuildFileError<E>> {
    let file: Share = serde_json::from_value(value)
        .map_err(|e| BuildFileError::Decode(format!("invalid WeGame share: {e}")))?;
    if file.format != "wegame" || file.version != 1 || !(1..=100).contains(&file.role.level) {
        return Err(BuildFileError::Decode(
            "unsupported WeGame format, version, or character level".into(),
        ));
    }
    let data = data().map_err(BuildFileError::Host)?;
    let game = game().map_err(BuildFileError::Host)?;
    let meta = game
        .passive_tree_meta()
        .map_err(|e| BuildFileError::Internal(e.to_string()))?;
    let mut character = None;
    for class in &meta.classes {
        if class.name == file.role.class_name {
            character = Some(DecodedCharacter {
                level: file.role.level,
                class_name: class.name.clone(),
                ascendancy_name: String::new(),
            });
        }
        if let Some(asc) = class
            .ascendancies
            .iter()
            .find(|a| a.name == file.role.class_name)
        {
            character = Some(DecodedCharacter {
                level: file.role.level,
                class_name: class.name.clone(),
                ascendancy_name: asc.name.clone(),
            });
        }
    }
    let character = character.ok_or_else(|| {
        BuildFileError::Decode(format!("unknown WeGame class: {}", file.role.class_name))
    })?;
    let mut warnings: BTreeSet<DecodedImportWarning> = BTreeSet::new();
    let mut nodes: BTreeSet<u32> = file.talent_tree.hashes.into_iter().collect();
    let mut exclusive_nodes = [Vec::new(), Vec::new()];
    let mut third_exclusive_nodes = Vec::new();
    for (set, ids) in file.talent_tree.specialisations {
        match set.as_str() {
            "set1" => {
                nodes.extend(&ids);
                exclusive_nodes[0] = ids;
            }
            "set2" => {
                exclusive_nodes[1] = ids;
            }
            "set3" => {
                third_exclusive_nodes = ids;
            }
            _ if !ids.is_empty() => {
                warnings.insert(DecodedImportWarning::with_target(
                    ImportWarningKind::InactiveSpecialisationOmitted,
                    set.clone(),
                    format!("Inactive passive specialisation omitted: {set}"),
                ));
            }
            _ => {}
        }
    }
    for id in nodes
        .iter()
        .chain(&exclusive_nodes[1])
        .chain(&third_exclusive_nodes)
    {
        if !data.passive_nodes.contains_key(id) {
            warnings.insert(DecodedImportWarning::with_target(
                ImportWarningKind::UnknownPassiveNode,
                id.to_string(),
                format!("Unknown passive node: {id}"),
            ));
        }
    }
    let mut choices = BTreeMap::new();
    for (id, node) in file.talent_tree.skill_overrides {
        for (field, choice) in [
            ("grantedStrength", "str"),
            ("grantedDexterity", "dex"),
            ("grantedIntelligence", "int"),
        ] {
            if node[field].as_u64().is_some_and(|v| v > 0) {
                choices.insert(id, choice);
            }
        }
    }
    let game_opt = || Some(Rc::clone(&game));
    let display = game
        .locale_file::<ProfileDisplayTexts>(WEGAME_LOCALE, "display_texts.json")?
        .unwrap_or_default();
    let ProfileNames { gems: names, bases } = profile_names(&data, display.scopes);
    let ctx = ItemContext {
        profile_bases: bases,
        ..ItemContext::new(&game_opt, &translate_line)
    };
    let mut equipped = Vec::new();
    let mut equipment_jewels = Vec::new();
    let mut seen_equipment_jewel_slots = BTreeSet::new();
    let mut flasks = Vec::new();
    let mut limbs = Vec::new();
    let mut alternate_items = Vec::new();
    let mut third_items = Vec::new();
    for item in file.equipments {
        let Some(target) = classify_equipment_slot(&item) else {
            let inventory_id = text(&item, "inventoryId");
            warnings.insert(DecodedImportWarning::with_target(
                ImportWarningKind::EquipmentSlotOmitted,
                inventory_id.to_owned(),
                format!("Equipment slot omitted: {inventory_id}"),
            ));
            continue;
        };
        let import_equipment_jewels = matches!(
            target,
            EquipmentTarget::Equipped { .. } | EquipmentTarget::Limb { .. }
        );
        let mut item_warnings = BTreeSet::new();
        let text =
            match item_text_structured(&item, &mut item_warnings, &ctx, !import_equipment_jewels) {
                Ok(text) => {
                    warnings.extend(item_warnings);
                    text
                }
                Err(reason) => {
                    let slot_label = match &target {
                        EquipmentTarget::Equipped { pob_slot, .. }
                        | EquipmentTarget::Alternate { pob_slot, .. }
                        | EquipmentTarget::Third { pob_slot, .. }
                        | EquipmentTarget::Limb { pob_slot, .. } => (*pob_slot).to_owned(),
                        EquipmentTarget::Flask { slot } => slot.clone(),
                    };
                    warnings.insert(skipped_item_warning(slot_label, &reason));
                    continue;
                }
            };
        match target {
            EquipmentTarget::Equipped { slot, pob_slot } => {
                equipped.push(DecodedSlotItem {
                    slot: slot.into(),
                    text,
                });
                collect_equipment_jewels(
                    &item,
                    pob_slot,
                    &ctx,
                    &mut equipment_jewels,
                    &mut seen_equipment_jewel_slots,
                    &mut warnings,
                );
            }
            EquipmentTarget::Alternate { slot, .. } => {
                alternate_items.push(DecodedSlotItem {
                    slot: slot.into(),
                    text,
                });
            }
            EquipmentTarget::Third { slot, .. } => {
                third_items.push(DecodedSlotItem {
                    slot: slot.into(),
                    text,
                });
            }
            EquipmentTarget::Limb { slot, pob_slot } => {
                limbs.push(DecodedSlotItem {
                    slot: slot.into(),
                    text,
                });
                collect_equipment_jewels(
                    &item,
                    pob_slot,
                    &ctx,
                    &mut equipment_jewels,
                    &mut seen_equipment_jewel_slots,
                    &mut warnings,
                );
            }
            EquipmentTarget::Flask { slot } => {
                flasks.push(DecodedUtilitySlot {
                    slot,
                    text,
                    active: true,
                });
            }
        }
    }
    // WeGame returns an extra quote-escape layer without outer JSON quotes.
    // Try ordinary JSON first so escaped backslashes in valid JSON stay intact.
    let jewels: Vec<Value> = serde_json::from_str(&file.jewel_data)
        .or_else(|_| serde_json::from_str(&file.jewel_data.replace("\\\"", "\"")))
        .map_err(|e| BuildFileError::Decode(format!("invalid WeGame jewel data: {e}")))?;
    let jewel_slots = game.passive_jewel_slots().ok();
    let mut socket_jewels = Vec::new();
    for entry in jewels {
        let jewel = &entry["jewel"];
        if jewel.is_null() {
            continue;
        }
        let socket = text(&entry, "socket_id");
        // A share names a socket by its tree node id, or `PassiveJewel_<n>` for row n of the game's jewel slot table.
        let node_id = jewel_slots
            .as_ref()
            .and_then(|slots| slots.passive_id_for_wegame_socket(socket))
            .unwrap_or(socket);
        let Some(node) = data.passive_nodes.values().find(|n| n.id == node_id) else {
            warnings.insert(DecodedImportWarning::with_target(
                ImportWarningKind::UnknownJewelSocket,
                socket.to_owned(),
                format!("Unknown jewel socket: {socket}"),
            ));
            continue;
        };
        let base = data
            .base_item_names
            .get(text(jewel, "id"))
            .cloned()
            .unwrap_or_else(|| ctx.canonical(text(jewel, "name")));
        let mods: Vec<_> = array(jewel, "mod_descriptions")
            .iter()
            .flat_map(|group| array(group, "values").iter().cloned())
            .collect();
        let item = serde_json::json!({
            "baseType": base,
            "name": text(jewel, "display_name"),
            "frameType": jewel["rarity"],
            "explicitMods": mods,
        });
        let mut jewel_warnings = BTreeSet::new();
        match item_text_structured(&item, &mut jewel_warnings, &ctx, true) {
            Ok(text) => {
                warnings.extend(jewel_warnings);
                socket_jewels.push(DecodedSocketJewel {
                    socket_node: node.skill,
                    timeless_choices: BTreeMap::new(),
                    text,
                });
            }
            Err(reason) => {
                warnings.insert(skipped_item_warning(socket, &reason));
            }
        }
    }
    let mut groups = Vec::new();
    for skill in file.skills {
        let Some(active) = gem(&skill, &names, &mut warnings) else {
            continue;
        };
        let active_id = (!active.skill_id.is_empty()).then(|| active.skill_id.clone());
        let mut gems = vec![active];
        for support in array(&skill, "socketedItems") {
            if let Some(gem) = gem(support, &names, &mut warnings) {
                gems.push(gem);
            }
        }
        groups.push(DecodedSocketGroup {
            include_in_full_dps: false,
            group_count: None,
            main_active_skill: None,
            weapon_set: None,
            weapon_set_mask: None,
            slot: None,
            // A linked skill must not become the main skill when the
            // host cannot be identified. Keep the whole group editable.
            enabled: active_id.is_some(),
            source: None,
            active_skill_id: active_id,
            gems,
        });
    }
    // Actual quest rewards replace the default fully-completed campaign.
    let mut config_inputs = BTreeMap::new();
    default_quest_stat_reward_texts(|key| {
        config_inputs.insert(key.to_string(), Value::Bool(false));
        Some(false)
    });
    config_inputs.insert(
        "questWeGame".into(),
        Value::String(
            file.talent_tree
                .quest_stats
                .iter()
                .map(|s| ctx.canonical(s))
                .collect::<Vec<_>>()
                .join("\n"),
        ),
    );
    let has_third_set = !third_items.is_empty() || !third_exclusive_nodes.is_empty();
    warnings.insert(DecodedImportWarning::plain(
        ImportWarningKind::CheckSetup,
        "Check the main skill, combat configuration and resistance penalty before comparing upgrades.",
    ));
    if !alternate_items.is_empty() || !exclusive_nodes[1].is_empty() || has_third_set {
        warnings.insert(DecodedImportWarning::plain(
            ImportWarningKind::WeaponSetBindings,
            "WeGame does not provide skill weapon-set bindings. Assign them on the Skills page.",
        ));
    }
    let import_warnings: Vec<DecodedImportWarning> = warnings.into_iter().collect();
    let note_lines: BTreeSet<&str> = import_warnings.iter().map(|w| w.message.as_str()).collect();
    let notes = format!(
        "WeGame import\n{}",
        note_lines
            .into_iter()
            .map(|s| format!("[import] {s}"))
            .collect::<Vec<_>>()
            .join("\n")
    );
    Ok(DecodedBuild {
        party: Default::default(),
        config_sets: vec![DecodedNamedSet {
            id: 1,
            title: "Default".into(),
        }],
        active_config_set: 1,
        skill_sets: vec![DecodedNamedSet {
            id: 1,
            title: "Default".into(),
        }],
        active_skill_set: 1,
        weapon_swap: Some(DecodedWeaponSwap {
            active: 1,
            alternate_items,
            third_items: has_third_set.then_some(third_items),
            exclusive_nodes,
            third_exclusive_nodes: has_third_set.then_some(third_exclusive_nodes),
        }),
        character,
        tree: DecodedTree {
            allocated_nodes: nodes.into_iter().collect(),
            tree_version: None,
            attribute_choices: choices,
            variant_overrides: BTreeMap::new(),
        },
        items: DecodedItems {
            equipped,
            jewels: Vec::new(),
            socket_jewels,
            equipment_jewels,
            flasks,
            limbs,
            tattoo_runes: BTreeMap::new(),
        },
        socket_groups: groups,
        main_socket_group: None,
        config_inputs,
        custom_modifier_blocks: Vec::new(),
        notes: Some(notes),
        loadouts: vec![DecodedLoadout {
            name: "Default".into(),
            tree: 1,
            item: None,
            skill: None,
            config: None,
        }],
        active_loadout: Some(0),
        planner_source: None,
        beast_companion: None,
        import_warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn profile_joins_only_current_gems_and_keeps_ambiguous_names_unresolved() {
        let mut data = BuildData::empty();
        for (id, name, effect, support) in [
            ("sword", "Slash", "SlashPlayer", false),
            ("unique", "Slash", "UniqueSlashPlayer", false),
            ("support", "Support", "SupportPlayer", true),
            ("renamed", "New", "NewPlayer", false),
            ("other", "Other", "OtherPlayer", false),
        ] {
            data.base_item_names.insert(id.into(), name.into());
            data.skill_gems.insert(
                id.into(),
                serde_json::from_value(json!({
                    "id": id, "granted_effect_id": effect, "is_support": support,
                    "min_level_req": 1, "str_pct": 0, "dex_pct": 0, "int_pct": 0,
                }))
                .unwrap(),
            );
        }
        let scopes: ProfileScopes = serde_json::from_value(json!({"BaseItemTypes.Name": {
            "sword": ["Slash", "挥砍"], "unique": ["Slash", "挥砍"],
            "support": ["Support", "挥砍"], "renamed": ["Old", "过时"],
            "other": ["Other", null]
        }}))
        .unwrap();
        let names = profile_names(&data, scopes);
        for (name, support, effect) in [
            ("挥砍", false, "SlashPlayer"),
            ("挥砍", true, "SupportPlayer"),
            ("New", false, "NewPlayer"),
        ] {
            assert_eq!(
                names.gems[&(name.into(), support)],
                BTreeSet::from([effect.to_owned()])
            );
        }
        assert!(!names.gems.contains_key(&("过时".into(), false)));

        assert!(!names.gems.contains_key(&("旧译".into(), false)));

        let scopes = serde_json::from_value(json!({"BaseItemTypes.Name": {
            "sword": ["Slash", "重名"], "other": ["Other", "重名"]
        }}))
        .unwrap();
        let names = profile_names(&data, scopes);
        let mut warnings = BTreeSet::new();
        let unresolved = gem(&json!({"baseType":"重名"}), &names.gems, &mut warnings).unwrap();
        assert!(unresolved.skill_id.is_empty());
        assert_eq!(unresolved.name_spec.as_deref(), Some("重名"));
        assert!(warnings.contains(&DecodedImportWarning::with_target(
            ImportWarningKind::UnknownGem,
            "重名",
            "Unknown or ambiguous gem: 重名",
        )));
    }

    #[test]
    fn profile_weapon_names_resolve_only_unambiguous_current_bases() {
        let mut data = BuildData::empty();
        for (id, name) in [("a", "Longsword"), ("b", "Sword"), ("c", "Scimitar")] {
            data.base_item_names.insert(id.into(), name.into());
        }
        let scopes = serde_json::from_value(json!({"BaseItemTypes.Name": {
            "a": ["Longsword", "长剑"], "b": ["Sword", "剑"], "c": ["Scimitar", "剑"]
        }}))
        .unwrap();
        let ctx = ItemContext {
            profile_bases: profile_names(&data, scopes).bases,
            ..ItemContext::new(&|| None, &|_| Some("Legacy Sword".into()))
        };
        let mut warnings = BTreeSet::new();
        let mut weapon =
            |name| item_text(&json!({"baseType":name,"frameType":0}), &mut warnings, &ctx).unwrap();
        assert!(weapon("长剑").contains("\nLongsword\n"));
        assert!(weapon("旧剑").contains("\nLegacy Sword\n"));
        assert!(weapon("剑").contains("\n剑\n"));
        assert!(warnings.contains("Ambiguous item base: 剑"));
    }

    #[test]
    fn keyword_markup_and_roll_ranges_keep_actual_values() {
        assert_eq!(
            clean_wegame_text("[Attack|攻击]附加 4 - 9 [Physical|物理]伤害"),
            "攻击附加 4 - 9 物理伤害"
        );
        assert_eq!(
            clean_wegame_text("速度提高 4 (4-8)% (local)"),
            "速度提高 4% (local)"
        );
    }

    #[test]
    fn item_text_rejects_blank_or_unparseable_base_without_leaking_warnings() {
        let ctx = ItemContext::new(&|| None, &|_| None);
        for item in [
            json!({"frameType": 2}),
            json!({"baseType": "   ", "typeLine": "\t", "frameType": 0}),
            json!({
                "baseType": "--------",
                "frameType": 0,
                "runeMods": ["[ShamanOnlyMods|羁绊]： +20 生命上限"]
            }),
        ] {
            let mut warnings = BTreeSet::new();
            assert!(
                item_text(&item, &mut warnings, &ctx).is_err(),
                "expected error for {item}"
            );
            assert!(
                warnings.is_empty(),
                "failed item should not leak sub-warnings: {warnings:?}"
            );
        }
    }

    #[test]
    fn equipment_jewel_collector_indexes_only_jewel_sockets_and_isolates_bad_jewels() {
        let ctx = ItemContext::new(&|| None, &|_| None);
        let item = json!({
            "baseType": "Wrapped Gloves",
            "frameType": 2,
            "sockets": [
                {"type": "rune"},
                {"type": "jewel"},
                {"type": "jewel"},
                {"type": "jewel"}
            ],
            "socketedItems": [
                {"socket": 0, "baseType": "Perfect Body Rune"},
                {"socket": 1, "baseType": "Emerald", "name": "Test Jewel", "frameType": 2, "explicitMods": ["+10 to Dexterity"]},
                {"socket": 3, "frameType": 2}
            ]
        });
        let mut jewels = Vec::new();
        let mut seen = BTreeSet::new();
        let mut warnings = BTreeSet::new();
        collect_equipment_jewels(&item, "Gloves", &ctx, &mut jewels, &mut seen, &mut warnings);
        assert_eq!(jewels.len(), 1);
        assert_eq!(jewels[0].slot, "Gloves Jewel Socket 1");
        assert!(jewels[0].text.contains("Emerald"));
        assert!(jewels[0].text.contains("+10 to Dexterity"));
        assert_eq!(warnings.len(), 1);
        let warning = warnings.iter().next().unwrap();
        assert_eq!(warning.kind, ImportWarningKind::SkippedItem);
        assert_eq!(warning.target.as_deref(), Some("Gloves Jewel Socket 3"));

        // Re-collecting the same parent slot must skip the duplicate safely.
        collect_equipment_jewels(&item, "Gloves", &ctx, &mut jewels, &mut seen, &mut warnings);
        assert_eq!(jewels.len(), 1);
        assert!(warnings.iter().any(|w| {
            w.kind == ImportWarningKind::SkippedItem
                && w.target.as_deref() == Some("Gloves Jewel Socket 1")
                && w.message.contains("duplicate")
        }));
    }
}
