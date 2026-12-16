//! Unique-item draft generation from the catalogue's raw text blocks.
//!
//! The catalogue (a selection of vendor-shaped raw blocks in
//! `overlay/uniques.json`) is parsed by the same item-text machinery used
//! for build calculation: variant/version/group selection and roll values
//! are validated against the raw block's annotations, the chosen lines are
//! frozen into a fresh [`ItemDraft`] whose inactive variants stay in the
//! catalogue instead of the item.

use std::collections::{BTreeMap, HashMap};

use pobr_data::catalog::{BaseItemDef, UniqueDef};
use serde::Serialize;

use crate::annotations::parse_mod_line;
use crate::apply_range::apply_range;
use crate::edit::ItemEditError;
use crate::{ItemDraft, LineBucket, ModLineDraft};

/// One base of a unique-catalog entry.
///
/// Serde field order is part of the serialized output contract — do not reorder.
#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct UniqueBase {
    pub item_class: String,
    pub name: String,
}

/// The base-name lines of a unique's raw block that resolve against the
/// known base map (`skip(1)` drops the unique's own name line). Catalogue
/// index columns can precede the base or carry variant annotations, so
/// resolution goes through the base map, never positional guessing.
pub fn unique_base_lines(raw: &str, base_items: &HashMap<String, BaseItemDef>) -> Vec<UniqueBase> {
    raw.lines()
        .skip(1)
        .filter_map(|line| {
            let (_, name) = parse_mod_line(line);
            base_items.get(&name).map(|base| UniqueBase {
                item_class: base.item_class.clone(),
                name,
            })
        })
        .collect()
}

/// The caller's selection for a unique draft: variant/version/alt picks,
/// variant-group assignments and per-line roll values (0..=1, keyed by the
/// raw block's trimmed line index).
#[derive(Debug, Default)]
pub struct UniqueSelection {
    pub variant: Option<u32>,
    pub alts: Vec<u32>,
    pub version: Option<u32>,
    pub groups: BTreeMap<u32, u32>,
    pub rolls: BTreeMap<usize, f64>,
}

/// The generated unique draft, plus the resolved base and level requirement
/// the caller usually displays alongside.
#[derive(Debug)]
pub struct UniqueDraft {
    pub draft: ItemDraft,
    pub base: String,
    pub required_level: Option<u32>,
}

/// One unique-catalogue entry as the item-editing API reports it.
///
/// Serde field order is part of the serialized output contract — do not reorder.
#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-rs", ts(rename = "UniqueEntry"))]
pub struct UniqueCatalogEntry {
    pub bases: Vec<UniqueBase>,
    pub id: usize,
    pub item_type: String,
    pub name: String,
    pub raw: String,
}

/// Builds the unique catalogue: one entry per unique, with the base-name
/// lines resolved against the known base map.
pub fn unique_catalog_entries(
    uniques: &pobr_data::catalog::UniquesDef,
    base_items: &HashMap<String, BaseItemDef>,
) -> Vec<UniqueCatalogEntry> {
    uniques
        .uniques
        .iter()
        .enumerate()
        .map(|(id, unique)| UniqueCatalogEntry {
            bases: unique_base_lines(&unique.raw, base_items),
            id,
            item_type: unique.item_type.clone(),
            name: unique.name.clone(),
            raw: unique.raw.clone(),
        })
        .collect()
}

pub(crate) const ALT_SUFFIXES: [&str; 5] = ["", " Two", " Three", " Four", " Five"];

/// Builds the frozen item draft for one unique catalogue entry.
///
/// Validation is strict and ordered exactly like the catalogue interaction
/// contract: variant/version resolution first, then alt-variant count and
/// values, then roll indices and ranges, then base availability, then
/// variant-group consistency (a group value may be chosen once across all
/// groups).
pub fn draft_unique_item(
    unique: &UniqueDef,
    selection: &UniqueSelection,
    base_items: &HashMap<String, BaseItemDef>,
) -> Result<UniqueDraft, ItemEditError> {
    let raw: Vec<_> = unique.raw.lines().map(str::trim).collect();
    let names = |key: &str| {
        raw.iter()
            .filter_map(|line| line.strip_prefix(key))
            .map(str::trim)
            .collect::<Vec<_>>()
    };
    let variants = names("Variant:");
    let versions = names("Version:");
    let selected = |requested: Option<u32>,
                    key: &str,
                    values: &[&str]|
     -> Result<Option<u32>, ItemEditError> {
        let explicit = raw.iter().find_map(|line| {
            line.strip_prefix(key)
                .and_then(|value| value.trim().parse().ok())
        });
        let default = values
            .iter()
            .rposition(|name| *name == "Current")
            .map_or(values.len() as u32, |i| i as u32 + 1);
        let value = requested.or(explicit).unwrap_or(default);
        if values.is_empty() && requested.is_none() {
            return Ok(None);
        }
        if value == 0 || value as usize > values.len() {
            return Err(ItemEditError::InvalidVariant);
        }
        Ok(Some(value))
    };
    let variant = selected(selection.variant, "Selected Variant:", &variants)?;
    let version = selected(selection.version, "Selected Version:", &versions)?;
    let alt_count = ALT_SUFFIXES
        .iter()
        .filter(|suffix| {
            raw.iter()
                .any(|line| *line == format!("Has Alt Variant{suffix}: true"))
        })
        .count();
    if selection.alts.len() != alt_count
        || selection
            .alts
            .iter()
            .any(|value| *value == 0 || *value as usize > variants.len())
    {
        return Err(ItemEditError::InvalidVariant);
    }
    if selection.rolls.iter().any(|(index, value)| {
        *index >= raw.len() || !value.is_finite() || !(0.0..=1.0).contains(value)
    }) {
        return Err(ItemEditError::InvalidRoll);
    }
    // Catalogue index columns can precede the base or contain a variant annotation.
    // Resolve actual base-name lines against the engine's base map, never guess from prose.
    let base_lines: Vec<_> = raw
        .iter()
        .enumerate()
        .skip(1)
        .filter_map(|(index, line)| {
            let (annotations, name) = parse_mod_line(line);
            base_items
                .contains_key(&name)
                .then_some((index, annotations, name))
        })
        .collect();
    let base = base_lines
        .iter()
        .find(|(_, annotations, _)| {
            annotations
                .variants
                .as_ref()
                .is_none_or(|ids| variant.is_some_and(|value| ids.contains(&value)))
        })
        .ok_or(ItemEditError::UniqueBaseUnavailable)?;
    let mut seed = vec![
        "Rarity: UNIQUE".to_string(),
        unique.name.clone(),
        base.2.clone(),
    ];
    for (index, line) in raw.iter().enumerate().skip(1) {
        if base_lines
            .iter()
            .any(|(base_index, _, _)| *base_index == index)
            || line.starts_with("Source:")
            || line.starts_with("Selected Variant:")
            || line.starts_with("Selected Alt Variant")
            || line.starts_with("Selected Version:")
            || line.starts_with("Selected Variant Group:")
        {
            continue;
        }
        // Only effect ranges get annotations; headers stay visible to both parsers.
        let has_range = apply_range(line, 0.0, None, 1.0) != apply_range(line, 1.0, None, 1.0);
        seed.push(if has_range {
            format!(
                "{{range:{}}}{line}",
                selection.rolls.get(&index).copied().unwrap_or(0.5)
            )
        } else {
            line.to_string()
        });
    }
    if let Some(value) = variant {
        seed.push(format!("Selected Variant: {value}"));
    }
    if let Some(value) = version {
        seed.push(format!("Selected Version: {value}"));
    }
    for (i, value) in selection.alts.iter().enumerate() {
        seed.push(format!("Selected Alt Variant{}: {value}", ALT_SUFFIXES[i]));
    }
    let annotation_ids = |line: &str, key: &str| -> Option<Vec<u32>> {
        line.split_once(&format!("{{{key}:"))?
            .1
            .split_once('}')
            .map(|(values, _)| {
                values
                    .split(',')
                    .filter_map(|value| value.parse().ok())
                    .collect()
            })
    };
    let mut used = std::collections::BTreeSet::new();
    for (group, value) in &selection.groups {
        let valid = raw.iter().any(|line| {
            annotation_ids(line, "group").is_some_and(|ids| ids.contains(group))
                && annotation_ids(line, "variant").is_some_and(|ids| ids.contains(value))
                && annotation_ids(line, "version")
                    .is_none_or(|ids| version.is_some_and(|v| ids.contains(&v)))
        });
        if !valid || !used.insert(*value) {
            return Err(ItemEditError::InvalidVariant);
        }
        seed.push(format!("Selected Variant Group: {group}={value}"));
    }
    let seed = seed.join("\n");
    // One scan feeds both projections: the calculation view resolves the
    // chosen variants and rolls, the edit view keeps the draft structure.
    let parsed = crate::ParsedItem::parse(&seed);
    let item = parsed
        .calculation()
        .map_err(|_| ItemEditError::InvalidItem)?;
    let mut draft = parsed.draft().map_err(|_| ItemEditError::InvalidItem)?;
    // New catalogue items freeze the chosen version and roll values. Other versions
    // remain in the catalogue, not as inactive effects in the saved item's display.
    draft.variant.versions.clear();
    draft.variant.selected_version = None;
    draft.variant.base_variants.clear();
    draft.variant.selected_base_variant = None;
    draft.variant.variant_groups.clear();
    draft.variant.base_lines.clear();
    draft.lines = [
        (LineBucket::Implicit, item.implicit_texts),
        (LineBucket::Enchant, item.enchant_texts),
        (LineBucket::Explicit, item.modifier_texts),
    ]
    .into_iter()
    .flat_map(|(bucket, lines)| {
        lines.into_iter().map(move |text| ModLineDraft {
            text,
            annotations: crate::annotations::ModLineAnnotations {
                enchant: bucket == LineBucket::Enchant,
                ..Default::default()
            },
            bucket,
        })
    })
    .collect();
    if let Some(value) = version {
        draft
            .metadata_lines
            .push(format!("Note: {}", versions[value as usize - 1]));
    }
    if !selection.groups.is_empty() {
        let mut choices = selection.groups.values().copied();
        draft.variant.selected = choices.next();
        draft.variant.alts = [None; 5];
        for (slot, value) in draft.variant.alts.iter_mut().zip(choices) {
            *slot = Some(value);
        }
    }
    draft.implicit_count = None;
    Ok(UniqueDraft {
        required_level: draft.header.level_req,
        base: base.2.clone(),
        draft,
    })
}
