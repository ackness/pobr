//! Manual crafting over a live data snapshot: the crafting catalogue and
//! hand-crafted draft normalization. The domain projections and validation
//! live in [`pobr_item::crafting`]; this module binds them to [`GameData`]
//! and [`BuildData`].

use pobr_gamedata::GameData;
use pobr_item::augments::MAX_ITEM_BYTES;
use pobr_item::crafting::{CraftBase, CraftCatalog, CraftMod};
use pobr_item::{ItemDraft, ItemEditError};

use crate::BuildData;

mod render;

/// The crafting catalogue: bases with inherited class tags (the shared
/// loader supplies tags absent from leaf base records) and spawnable mods.
pub fn crafting_catalog(game: &GameData) -> Result<CraftCatalog, ItemEditError> {
    let descriptions = game
        .stat_descriptions()
        .map_err(|e| ItemEditError::DataLoad(e.to_string()))?;
    let renderer = descriptions.as_ref().and_then(render::Renderer::new);
    let pool = game
        .mods()
        .map_err(|e| ItemEditError::DataLoad(e.to_string()))?;
    // Implicit references use stable mod IDs, not the displayed base name.
    let by_id: std::collections::HashMap<_, _> = pool.iter().map(|m| (m.id.as_str(), m)).collect();
    let bases = game
        .base_items()
        .map_err(|e| ItemEditError::DataLoad(e.to_string()))?
        .into_iter()
        .map(|mut base| {
            let ids = std::mem::take(&mut base.implicits);
            let mut projected = CraftBase::from_game(base);
            if projected.drop_level.is_some() {
                let mut lines = Vec::new();
                let mut missing = 0;
                for id in ids {
                    let (rendered, incomplete) = match (by_id.get(id.as_str()), &renderer) {
                        (Some(value), Some(renderer)) => renderer.implicit_lines(value),
                        _ => (Vec::new(), true),
                    };
                    lines.extend(rendered);
                    missing += u32::from(incomplete);
                }
                projected.implicits = Some(lines);
                projected.missing_implicits = (missing > 0).then_some(missing);
            }
            projected
        })
        .collect();
    let mods = pool
        .into_iter()
        .filter_map(|value| {
            if !matches!(value.generation_type, Some(1 | 2)) || value.group.is_none() {
                return None;
            }
            let rendered = renderer
                .as_ref()
                .and_then(|renderer| renderer.render_lines(&value, false));
            let mut projected = CraftMod::from_game(value)?;
            if let Some(lines) = rendered {
                projected.lines = Some(lines.text);
                projected.roll_lines = Some(lines.ranges);
                if lines.steps.iter().any(|s| !s.is_empty()) {
                    projected.roll_steps = Some(lines.steps);
                }
            }
            Some(projected)
        })
        .collect();
    Ok(CraftCatalog { bases, mods })
}

/// Parses and validates a hand-crafted item draft, returning it for the
/// lossless writer. Canonical text for preview, library storage and export
/// uses the same draft writer.
pub fn normalize_item_draft(text: &str, data: &BuildData) -> Result<ItemDraft, ItemEditError> {
    if text.len() > MAX_ITEM_BYTES {
        return Err(ItemEditError::ItemTooLarge);
    }
    let draft = ItemDraft::parse(text).map_err(|_| ItemEditError::InvalidItem)?;
    validate_item_draft(&draft, data)?;
    Ok(draft)
}

/// Validates a parsed hand-crafted item draft against the base map and the
/// plausibility bounds (see [`validate_item_draft`] in `pobr_item::crafting`).
pub fn validate_item_draft(draft: &ItemDraft, data: &BuildData) -> Result<(), ItemEditError> {
    validate_item_draft_impl(draft, &data.base_items)
}

use pobr_item::crafting::validate_item_draft as validate_item_draft_impl;
