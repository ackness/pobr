//! Rune / soul-core socket editing: catalog construction, per-item augment
//! analysis and re-socketing, driven purely by `pobr-data` catalog records.
//!
//! The analysis answers which augments an item accepts, its safe socket
//! capacity and why it may be uneditable; [`reforge_runes`] rewrites the
//! draft's socketed runes. Capacity and augment restrictions come from the
//! pinned game data (base socket limits live in the base-item overrides,
//! slot compatibility in `overlay/runes.json`).
//!
//! Input item text must already be canonicalized English (callers serving
//! localized input run their locale translation first).

use std::collections::{BTreeMap, HashMap, HashSet};

use pobr_data::catalog::base_item_overrides::BaseItemOverridesDef;
use pobr_data::catalog::{BaseItemDef, RuneDef, RuneSlotDef, RunesDef};
use serde::Serialize;

use crate::edit::ItemEditError;
use crate::{ItemDraft, LineBucket, ModLineDraft};

// Input/resource bounds, not game socket limits. Validate before any resize/allocation.
pub const MAX_ITEM_BYTES: usize = 131_072;
pub const MAX_INPUT_SOCKETS: u32 = 64;

/// One rune catalog entry as the item-editing API reports it.
///
/// Serde field order is part of the serialized output contract (this struct
/// is serialized directly, not through a sorting map) — do not reorder.
#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct RuneCatalogEntry {
    pub name: String,
    pub name_zh_tw: Option<String>,
    pub name_zh_cn: Option<String>,
    pub is_soul_core: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-rs", ts(optional, type = "'Rune' | 'SoulCore' | 'Idol'"))]
    pub kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-rs", ts(optional))]
    pub required_level: Option<u32>,
    pub lines: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-rs", ts(optional))]
    pub limit: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-rs", ts(optional))]
    pub limit_id: Option<String>,
    #[serde(skip)]
    pub socket_bound: bool,
}

/// The augment analysis result for one item: capacity, current sockets,
/// editability (with a stable rejection reason token) and applicable options.
///
/// Serde field order is part of the serialized output contract — do not reorder.
#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct ItemAugmentInfo {
    pub sockets: u32,
    pub max_sockets: u32,
    pub runes: Vec<String>,
    pub editable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-rs", ts(optional))]
    pub reason: Option<&'static str>,
    pub options: Vec<RuneCatalogEntry>,
}

impl ItemAugmentInfo {
    fn reject(&mut self, reason: &'static str) {
        self.editable = false;
        self.reason.get_or_insert(reason);
    }
}

/// A parsed item draft together with its augment analysis.
#[derive(Debug)]
pub struct ItemAugmentAnalysis {
    pub draft: ItemDraft,
    pub info: ItemAugmentInfo,
    has_base_ward: bool,
}

/// The data the augment analysis reads. Loaders are closures so a data
/// snapshot's load errors surface at the same point in the analysis as a
/// lazy loader would surface them, and domains unused by an early rejection
/// are never loaded.
pub struct AugmentAnalysisInput<'a> {
    /// English base-name → base definition (the calculation base map).
    pub base_items: &'a HashMap<String, BaseItemDef>,
    /// `zh-TW` base-name aliases for the catalog name sidecar.
    pub zh_tw_names: &'a BTreeMap<String, String>,
    /// `zh-CN` base-name aliases for the catalog name sidecar.
    pub zh_cn_names: &'a BTreeMap<String, String>,
    /// Loader for `overlay/base_item_overrides.json` (socket limits / subtypes).
    pub overrides: &'a dyn Fn() -> Result<Option<BaseItemOverridesDef>, String>,
    /// Loader for `overlay/runes.json` (the whole augment catalog).
    pub runes: &'a dyn Fn() -> Result<Option<RunesDef>, String>,
}

/// A base name in a magic item's title must match whole words in a spaced script.
pub fn matches_base_alias(name: &str, alias: &str, unspaced: impl Fn(&str) -> bool) -> bool {
    name.match_indices(alias).any(|(at, found)| {
        unspaced(found)
            || ((at == 0 || name[..at].ends_with(' '))
                && (at + found.len() == name.len() || name[at + found.len()..].starts_with(' ')))
    })
}

/// Canonicalizes an item text's header: trims lines, drops anything before
/// `Rarity:`, uppercases the rarity, and resolves a localized or affixed
/// base/run name line against the known bases (multi-language clipboard
/// normalization). A resolved localized base keeps the original spelling in
/// a `Note:` line for rare-or-lower items.
///
/// The input is expected to be pre-translated to English templates where a
/// locale parser recognized it; this function only resolves base and rune
/// **names** across languages.
pub fn normalize_item_header(
    text: &str,
    base_items: &HashMap<String, BaseItemDef>,
    translations: &[BTreeMap<String, String>],
) -> Result<String, ItemEditError> {
    let mut lines: Vec<String> = text.lines().map(|line| line.trim().to_string()).collect();
    let start = lines
        .iter()
        .position(|line| line.starts_with("Rarity:"))
        .ok_or(ItemEditError::InvalidItem)?;
    lines.drain(..start);
    lines.retain(|line| !line.is_empty());
    let rarity = lines[0]
        .trim_start_matches("Rarity:")
        .trim()
        .to_ascii_uppercase();
    lines[0] = format!("Rarity: {rarity}");
    let rare = matches!(rarity.as_str(), "RARE" | "UNIQUE" | "RELIC");
    let base_index = if rare { 2 } else { 1 };
    let name = lines
        .get(base_index)
        .ok_or(ItemEditError::InvalidItem)?
        .clone();
    // A localized alias spelled with characters no English base name uses
    // (an ideographic script, say) has no English word boundaries to check.
    let english_chars = std::cell::OnceCell::new();
    let unspaced = |alias: &str| {
        let english: &HashSet<char> =
            english_chars.get_or_init(|| base_items.keys().flat_map(|name| name.chars()).collect());
        alias.chars().any(|c| !english.contains(&c))
    };
    let resolve = |name: &str, allow_affixed: bool| -> Option<String> {
        if base_items.contains_key(name) {
            return Some(name.to_string());
        }
        if let Some(base) = base_items
            .values()
            .filter(|base| {
                translations
                    .iter()
                    .any(|map| map.get(&base.id).is_some_and(|alias| alias == name))
            })
            .min_by_key(|base| (base.name.as_str(), base.id.as_str()))
        {
            return Some(base.name.clone());
        }
        if !allow_affixed {
            return None;
        }
        base_items
            .values()
            .filter_map(|base| {
                let aliases = std::iter::once(base.name.as_str()).chain(
                    translations
                        .iter()
                        .filter_map(|map| map.get(&base.id).map(String::as_str)),
                );
                aliases
                    .filter(|alias| matches_base_alias(name, alias, unspaced))
                    .map(str::len)
                    .max()
                    .map(|length| (length, base))
            })
            .max_by_key(|(length, base)| {
                (
                    *length,
                    std::cmp::Reverse((base.name.as_str(), base.id.as_str())),
                )
            })
            .map(|(_, base)| base.name.clone())
    };
    // Game clipboard magic items can provide both their affixed name and a base line.
    let separate_base = !rare
        && lines
            .get(2)
            .is_some_and(|line| base_items.contains_key(line));
    let canonical = if separate_base {
        lines[2].clone()
    } else {
        resolve(&name, !rare).unwrap_or(name.clone())
    };
    lines[base_index] = canonical.clone();
    if separate_base {
        lines.remove(2);
    }
    if !rare && canonical != name {
        lines.insert(base_index + 1, format!("Note: {name}"));
    }
    // Header values can contain localized names even when the key is English.
    for line in &mut lines {
        for prefix in ["Rune:", "Soul Core:", "Idol:"] {
            if let Some(name) = line.strip_prefix(prefix) {
                let name = name.trim();
                *line = format!(
                    "Rune: {}",
                    resolve(name, false).unwrap_or_else(|| name.to_string())
                );
                break;
            }
        }
    }
    Ok(lines.join("\n"))
}

/// Classifies a base into the broad (`weapon` / `armour` / `caster`) and
/// specific slot keys that `runes.json`'s slot table uses.
pub fn slot_types(base: &BaseItemDef, subtype: Option<&str>) -> Option<(&'static str, String)> {
    let specific = match (base.item_class.as_str(), subtype) {
        ("Warstaff", _) | (_, Some("Warstaff")) => "quarterstaff".into(),
        ("Shield", Some("Evasion")) | ("Buckler" | "Bucklers", _) => "buckler".into(),
        ("TowerShield", _) => "tower shield".into(),
        ("CrestShield", _) => "crest shield".into(),
        ("TrapTool", _) => "trap".into(),
        (name, _) if pobr_data::item::is_shield_item_class(name) => {
            name.trim_end_matches('s').to_ascii_lowercase()
        }
        (name, _) => name.to_ascii_lowercase(),
    };
    let broad = if base.weapon.is_some() {
        "weapon"
    } else if base.armour.is_some() {
        "armour"
    } else if matches!(base.item_class.as_str(), "Wand" | "Staff" | "Sceptre") {
        "caster"
    } else {
        return None;
    };
    Some((broad, specific))
}

/// Default PoE2 socket limit by item class for new bases absent from the legacy
/// `base_item_overrides.json` snapshot (e.g. 1.0 `TrapTool`, new swords/daggers/armours).
fn default_socket_limit(base: &BaseItemDef) -> Option<u32> {
    match base.item_class.as_str() {
        "Body Armour" | "Bow" | "Crossbow" | "FishingRod" | "Staff" | "Talisman" | "TrapTool"
        | "Two Hand Axe" | "Two Hand Mace" | "Two Hand Sword" | "Warstaff" => Some(4),
        "Boots" | "Claw" | "Dagger" | "Flail" | "Focus" | "Gloves" | "Helmet" | "One Hand Axe"
        | "One Hand Mace" | "One Hand Sword" | "Sceptre" | "Spear" | "Wand" => Some(3),
        name if pobr_data::item::is_shield_item_class(name) => Some(3),
        _ => None,
    }
}

/// The slot entries of `rune` keyed by either the broad or the specific slot.
pub fn matching_slots<'a>(rune: &'a RuneDef, broad: &str, specific: &str) -> Vec<&'a RuneSlotDef> {
    let shield_fallback = matches!(specific, "tower shield" | "crest shield" | "targe");
    rune.slots
        .iter()
        .filter(|(key, _)| {
            key.as_str() == broad
                || key.as_str() == specific
                || (shield_fallback && key.as_str() == "shield")
        })
        .map(|(_, slot)| slot)
        .collect()
}

/// Builds one catalog entry for `rune` from its applicable `slots` (empty for
/// the context-free full catalog: the entry then lists no effect lines).
/// `names` is `[zh-TW aliases, zh-CN aliases]` keyed by base id.
pub fn rune_catalog_entry(
    rune: &RuneDef,
    slots: &[&RuneSlotDef],
    base_items: &HashMap<String, BaseItemDef>,
    names: &[&BTreeMap<String, String>; 2],
) -> RuneCatalogEntry {
    let id = base_items.get(&rune.name).map(|base| base.id.as_str());
    RuneCatalogEntry {
        name: rune.name.clone(),
        name_zh_tw: id.and_then(|id| names[0].get(id).cloned()),
        name_zh_cn: id.and_then(|id| names[1].get(id).cloned()),
        is_soul_core: rune.slots.values().any(|slot| slot.kind == "SoulCore"),
        kind: slots
            .first()
            .map(|slot| slot.kind.clone())
            .or_else(|| rune.slots.values().next().map(|slot| slot.kind.clone())),
        required_level: slots.iter().filter_map(|slot| slot.required_level).max(),
        lines: slots
            .iter()
            .flat_map(|slot| slot.lines.iter().cloned())
            .collect(),
        // Limits apply to the entire active loadout, independent of the queried slot.
        // Keep them in the context-free catalog used to identify other equipped augments.
        limit: rune.slots.values().filter_map(|slot| slot.limit).min(),
        limit_id: rune.slots.values().find_map(|slot| slot.limit_id.clone()),
        socket_bound: slots.iter().any(|slot| slot.socket_bound),
    }
}

/// Mods.local_item_benefit_socketable_as_if_{body_armour,helmet,gloves,boots,shield}.
/// Only the augment class changes. Armour defences and socket capacity do not.
pub fn armour_override(text: &str) -> Option<&'static str> {
    match text.strip_prefix("This item gains bonuses from Socketed Items as though it was ")? {
        "a Body Armour" => Some("body armour"),
        "a Helmet" => Some("helmet"),
        "Gloves" => Some("gloves"),
        "Boots" => Some("boots"),
        "a Shield" => Some("shield"),
        _ => None,
    }
}

/// Mods.local_socketed_items_effect_+% on Darkness Enthroned.
pub fn augment_effect(text: &str) -> Option<u32> {
    text.strip_suffix("% increased effect of Socketed Augment Items")?
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite() && *value >= 0.0)
        .map(|value| value.round() as u32)
}

/// Resolve the same raw slot bonuses for editing and for name-only imports.
pub fn armour_augment_lines(rune: &RuneDef, slot: &str, effect: u32) -> Vec<String> {
    matching_slots(rune, "armour", slot)
        .into_iter()
        .filter(|entry| entry.can_socket_in_jewellery)
        .flat_map(|entry| &entry.lines)
        .map(|line| crate::local::scale_magnitude(line, effect))
        .collect()
}

/// Resolve Rune-only armour slot lines for Runic Meridians body tattoos,
/// returning each matching slot's lines plus its optional per-rune limit.
/// Resolve a tattoo Rune's lines, per-build `limit`, and optional shared
/// `limit_id` for a body-tattoo armour slot (`helmet` / `body armour` /
/// `gloves` / `boots`). Only `kind == "Rune"` entries are accepted.
pub fn tattoo_rune_slot(
    rune: &RuneDef,
    slot: &str,
) -> Option<(Vec<String>, Option<u32>, Option<String>)> {
    let entries: Vec<_> = matching_slots(rune, "armour", slot)
        .into_iter()
        .filter(|entry| entry.kind.eq_ignore_ascii_case("Rune"))
        .collect();
    if entries.is_empty() {
        return None;
    }
    let limit = entries.iter().filter_map(|entry| entry.limit).min();
    let limit_id = entries
        .iter()
        .find_map(|entry| entry.limit_id.as_deref())
        .filter(|id| !id.is_empty())
        .map(str::to_string);
    let lines = entries
        .into_iter()
        .flat_map(|entry| entry.lines.iter().cloned())
        .collect();
    Some((lines, limit, limit_id))
}

/// Whether a line describes a socket interaction the engine does not model
/// (socketed-augment scaling, jewel sockets, augmentation rules changes).
pub fn unsupported_socket_mechanic(text: &str) -> bool {
    let line = text.to_ascii_lowercase();
    [
        "effect of socketed runes",
        "effect of socketed soul cores",
        "effect of socketed augment items",
        "upgrades a socketed rune",
        "socketed runes have",
        "socketed soul cores have",
        "socketed augments",
        "socketed idols",
        "jewel socket",
        "chakra",
        "augment sockets are",
        "runes are treated",
        "soul cores are treated",
        "augment items are treated",
        "this item gains bonuses from socketed",
    ]
    .iter()
    .any(|term| line.contains(term))
}

/// Whether a `Bonded:` line is an unmodeled unconditional local defence bonus.
pub fn unmodeled_bonded_local(text: &str) -> bool {
    let Some(body) = text.strip_prefix("Bonded: ") else {
        return false;
    };
    let lower = body.to_ascii_lowercase();
    !lower.contains("global")
        && !lower.contains(" if ")
        && !lower.contains(" while ")
        && (lower.starts_with('+')
            && [
                " to armour",
                " to evasion rating",
                " to maximum energy shield",
            ]
            .iter()
            .any(|tail| lower.ends_with(tail))
            || lower.contains("% increased ")
                && [
                    "increased armour",
                    "increased evasion rating",
                    "increased energy shield",
                ]
                .iter()
                .any(|tail| lower.ends_with(tail)))
}

/// Parses the **normalized** item text and analyzes its augment sockets:
/// capacity, current runes, editability (with rejection reasons) and the
/// applicable augment options.
///
/// Rejections degrade to `editable: false` with a stable reason token in the
/// info rather than an error; errors are reserved for unparseable input and
/// data-load failures.
pub fn analyze_item_augments(
    normalized: &str,
    input: &AugmentAnalysisInput,
) -> Result<ItemAugmentAnalysis, ItemEditError> {
    let mut draft = ItemDraft::parse(normalized).map_err(|_| ItemEditError::InvalidItem)?;
    // Clipboard suffix annotations do not occupy separate lines in the implicit window.
    for line in &mut draft.lines {
        for (suffix, bucket) in [
            (" (implicit)", LineBucket::Implicit),
            (" (enchant)", LineBucket::Enchant),
            (" (rune)", LineBucket::Rune),
        ] {
            if let Some(body) = line.text.strip_suffix(suffix) {
                line.text = body.to_string();
                line.bucket = bucket;
                line.annotations.rune = bucket == LineBucket::Rune;
                line.annotations.enchant = bucket == LineBucket::Enchant;
                break;
            }
        }
    }
    let mut info = ItemAugmentInfo {
        sockets: draft.header.socket_count.min(MAX_INPUT_SOCKETS),
        max_sockets: 0,
        runes: draft
            .header
            .runes
            .iter()
            .take(MAX_INPUT_SOCKETS as usize)
            .map(|name| {
                if name == "None" {
                    String::new()
                } else {
                    name.clone()
                }
            })
            .collect(),
        editable: true,
        reason: None,
        options: vec![],
    };
    if normalized
        .lines()
        .filter_map(|line| line.strip_prefix("Sockets:"))
        .any(|value| {
            value
                .split_whitespace()
                .any(|socket| socket != "S" && socket != "J")
        })
        || draft.header.socket_count > MAX_INPUT_SOCKETS
        || draft.header.runes.len() > info.sockets as usize
    {
        info.reject("invalid_sockets");
    }
    info.runes.resize(info.sockets as usize, String::new());
    info.max_sockets = info.sockets;
    if draft.header.jewel_socket_count > 0 {
        info.reject("jewel_sockets");
    }
    let Some(base) = input.base_items.get(&draft.header.base_name) else {
        info.reject("unknown_base");
        return Ok(ItemAugmentAnalysis {
            draft,
            info,
            has_base_ward: false,
        });
    };
    let has_base_ward = base.armour.as_ref().is_some_and(|a| a.ward > 0);
    let overrides = (input.overrides)().map_err(ItemEditError::DataLoad)?;
    let base_override = overrides
        .as_ref()
        .and_then(|all| all.overrides.iter().find(|entry| entry.name == base.name));
    let limit = base_override
        .and_then(|entry| entry.socket_limit)
        .or_else(|| default_socket_limit(base));
    let subtype = base_override.and_then(|entry| entry.sub_type.as_deref());
    let armour_slot = draft
        .lines
        .iter()
        .find_map(|line| armour_override(&line.text))
        .filter(|_| matches!(base.item_class.as_str(), "Belt" | "Ring" | "Amulet"));
    let effect: u32 = draft
        .lines
        .iter()
        .filter_map(|line| augment_effect(&line.text))
        .fold(0u32, u32::saturating_add);
    let limit = if armour_slot.is_some() {
        Some(info.sockets)
    } else {
        limit
    };
    let Some((broad, specific)) = armour_slot
        .map(|slot| ("armour", slot.to_string()))
        .or_else(|| slot_types(base, subtype))
    else {
        info.reject("unsupported_item_type");
        return Ok(ItemAugmentAnalysis {
            draft,
            info,
            has_base_ward,
        });
    };
    match limit {
        Some(limit) if limit <= MAX_INPUT_SOCKETS => {
            if !draft.states.corrupted && !draft.states.mirrored && !draft.states.sanctified {
                info.max_sockets = info.sockets.max(limit);
            }
            if limit == 0 && info.sockets == 0 {
                info.reject("no_augment_sockets");
            }
        }
        _ => info.reject("unknown_socket_limit"),
    }
    if draft.lines.iter().any(|line| {
        unsupported_socket_mechanic(&line.text)
            && !(armour_slot.is_some()
                && (armour_override(&line.text).is_some() || augment_effect(&line.text).is_some()))
    }) || draft.variant.has_selection_headers()
    {
        info.reject("special_augment_rules");
    }
    if draft
        .lines
        .iter()
        .any(|line| line.bucket == LineBucket::Rune)
        && !info.runes.iter().any(|name| !name.is_empty())
    {
        info.reject("unknown_augments");
    }
    let runes = (input.runes)()
        .map_err(ItemEditError::DataLoad)?
        .ok_or(ItemEditError::MissingAugmentData)?;
    let names = [input.zh_tw_names, input.zh_cn_names];
    let unique = matches!(draft.header.rarity.as_str(), "UNIQUE" | "RELIC");
    let restricted_kind = if draft.lines.iter().any(|line| {
        line.text
            .eq_ignore_ascii_case("Only Soul Cores can be Socketed in this Item")
    }) {
        Some("SoulCore")
    } else if draft.lines.iter().any(|line| {
        line.text
            .eq_ignore_ascii_case("Only Runes can be Socketed in this Item")
    }) {
        Some("Rune")
    } else {
        None
    };
    for rune in &runes.runes {
        let slots: Vec<_> = matching_slots(rune, broad, &specific)
            .into_iter()
            .filter(|slot| {
                (armour_slot.is_none() || slot.can_socket_in_jewellery)
                    && (!unique || slot.can_socket_in_unique_items)
                    && (!draft.states.corrupted && !draft.states.sanctified
                        || slot.can_socket_in_corrupted_sanctified)
                    && restricted_kind.is_none_or(|kind| kind == slot.kind)
                    && !slot.socket_bound
                    && !slot.lines.iter().any(|line| {
                        unsupported_socket_mechanic(line)
                            || broad == "armour" && unmodeled_bonded_local(line)
                            || line.contains("maximum Runic Ward")
                            || draft.header.spirit.is_some()
                                && line.to_ascii_lowercase().ends_with(" spirit")
                    })
            })
            .collect();
        if !slots.is_empty() {
            let mut entry = rune_catalog_entry(rune, &slots, input.base_items, &names);
            if armour_slot.is_some() {
                for line in &mut entry.lines {
                    *line = crate::local::scale_magnitude(line, effect);
                }
            }
            info.options.push(entry);
        }
    }
    for name in info.runes.clone().iter().filter(|name| !name.is_empty()) {
        if !info.options.iter().any(|option| &option.name == name) {
            info.reject("unknown_augments");
        }
    }
    Ok(ItemAugmentAnalysis {
        draft,
        info,
        has_base_ward,
    })
}

/// The context-free rune catalog: one entry per rune in the data, lines
/// empty unless a per-item analysis supplies the applicable ones. Entries
/// keep catalog order; an item analysis only refills `lines` /
/// `required_level` of matching entries, never reorders or drops any.
pub fn rune_catalog_entries(
    runes: &RunesDef,
    base_items: &HashMap<String, BaseItemDef>,
    names: &[&BTreeMap<String, String>; 2],
    context: Option<&ItemAugmentInfo>,
) -> Vec<RuneCatalogEntry> {
    runes
        .runes
        .iter()
        .map(|rune| {
            let mut result = rune_catalog_entry(rune, &[], base_items, names);
            if let Some(option) =
                context.and_then(|info| info.options.iter().find(|option| option.name == rune.name))
            {
                result.lines = option.lines.clone();
                result.required_level = option.required_level;
            }
            result
        })
        .collect()
}

/// Rewrites the draft's socketed runes: validates capacity, per-build limits
/// and per-item compatibility, then replaces every rune-named and `{rune}`
/// mod line, raises the level requirement to the strictest socketed rune and
/// clears the imported defence bases (the calc layer recomputes them from the
/// new runes; stale import values must never become new bases).
pub fn reforge_runes(
    analysis: ItemAugmentAnalysis,
    runes: &[String],
    sockets: Option<u32>,
) -> Result<ItemDraft, ItemEditError> {
    let ItemAugmentAnalysis {
        mut draft,
        info,
        has_base_ward,
    } = analysis;
    if !info.editable {
        return Err(ItemEditError::NotEditable(
            info.reason.unwrap_or("unsupported_augments"),
        ));
    }
    let capacity = sockets.unwrap_or(info.sockets);
    if capacity > info.max_sockets || runes.len() > capacity as usize {
        return Err(ItemEditError::SocketCapacity);
    }
    let mut counts: BTreeMap<&str, (u32, Option<u32>)> = BTreeMap::new();
    let mut new_lines = Vec::new();
    let mut names = Vec::new();
    let mut required_level = draft.header.level_req.unwrap_or(0);
    for name in runes {
        if name.is_empty() || name == "None" {
            names.push("None".to_string());
            continue;
        }
        let option = info
            .options
            .iter()
            .find(|option| option.name == *name)
            .ok_or(ItemEditError::IncompatibleAugment)?;
        let key = option.limit_id.as_deref().unwrap_or(name);
        let (count, limit) = counts.entry(key).or_default();
        *count += 1;
        if let Some(next_limit) = option.limit {
            *limit = Some(limit.map_or(next_limit, |previous| previous.min(next_limit)));
        }
        if limit.is_some_and(|limit| *count > limit) || option.socket_bound {
            return Err(ItemEditError::AugmentLimit);
        }
        names.push(name.clone());
        required_level = required_level.max(option.required_level.unwrap_or(0));
        for line in &option.lines {
            new_lines.push(ModLineDraft {
                text: line.clone(),
                annotations: crate::annotations::ModLineAnnotations {
                    rune: true,
                    ..Default::default()
                },
                bucket: LineBucket::Rune,
            });
        }
    }
    names.resize(capacity as usize, "None".into());
    draft.header.socket_count = capacity;
    draft.header.runes = names;
    if required_level > 0 {
        draft.header.level_req = Some(required_level);
    }
    draft.lines.retain(|line| line.bucket != LineBucket::Rune);
    draft.lines.extend(new_lines);
    // Displayed item defences already contain the previous runes. Known bases are
    // recomputed by the calc layer; stale import values must never become new bases.
    // Only clear Ward when the base itself carries Runic Ward; non-Ward bases keep
    // any fallback `Ward:` line (matching `item_local_ward` and `rune_reforge`).
    draft.header.armour = None;
    draft.header.evasion = None;
    draft.header.energy_shield = None;
    if has_base_ward {
        draft.header.ward = None;
    }
    Ok(draft)
}
