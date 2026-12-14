//! Rune socket editing over a live data snapshot: the rune catalogue with
//! its Chinese name sidecars, per-item augment analysis and re-socketing.
//!
//! The domain logic lives in [`pobr_item::augments`]; this module binds it
//! to [`GameData`] and [`BuildData`].

use std::collections::BTreeMap;

use pobr_gamedata::GameData;
use pobr_item::augments::{
    AugmentAnalysisInput, ItemAugmentAnalysis, ItemAugmentInfo, MAX_ITEM_BYTES, RuneCatalogEntry,
    analyze_item_augments, normalize_item_header, reforge_runes as reforge, rune_catalog_entries,
};
use pobr_item::calculation::parse_pob_xml_item;
use pobr_item::{ItemDraft, ItemEditError};
use pobr_rules::skill_env::item_local_defences_from_base;

use crate::BuildData;

/// The declared locales whose packs load, in declaration order (the same
/// validity filter the input-translation path applies).
fn declared_locale_codes(game: &GameData) -> Vec<String> {
    game.languages()
        .into_iter()
        .filter(|code| pobr_i18n::LocalePack::new(code).is_ok())
        .collect()
}

/// The size bound applies to the **original** input, before localization:
/// `localize` runs only after the bound passes, so a localized expansion or
/// contraction never changes which inputs are accepted.
fn analysis(
    text: &str,
    localize: &dyn Fn(&str) -> String,
    data: &BuildData,
    game: &GameData,
) -> Result<ItemAugmentAnalysis, ItemEditError> {
    if text.len() > MAX_ITEM_BYTES {
        return Err(ItemEditError::ItemTooLarge);
    }
    let localized = localize(text);
    let translations: Vec<BTreeMap<String, String>> = declared_locale_codes(game)
        .iter()
        .map(|lang| game.base_item_names(lang).unwrap_or_default())
        .collect();
    let normalized = normalize_item_header(&localized, &data.base_items, &translations)?;
    let zh_tw = game.base_item_names("zh-TW").unwrap_or_default();
    let zh_cn = game.base_item_names("zh-CN").unwrap_or_default();
    analyze_item_augments(
        &normalized,
        &AugmentAnalysisInput {
            base_items: &data.base_items,
            zh_tw_names: &zh_tw,
            zh_cn_names: &zh_cn,
            overrides: &|| game.base_item_overrides().map_err(|e| e.to_string()),
            runes: &|| game.runes().map_err(|e| e.to_string()),
        },
    )
}

/// Analyzes one item's augment sockets and applicable options. `text` is the
/// original clipboard text; `localize` performs the caller's template-level
/// locale translation (identity when the caller has none) and runs after the
/// input size bound, exactly like the web contract's preprocessing.
pub fn item_augment_info(
    text: &str,
    localize: impl Fn(&str) -> String,
    data: &BuildData,
    game: &GameData,
) -> Result<ItemAugmentInfo, ItemEditError> {
    Ok(analysis(text, &localize, data, game)?.info)
}

/// The complete rune catalogue. An empty `text` yields the context-free
/// catalogue (no effect lines); a non-empty item text refills the applicable
/// lines and required levels — an unparseable, oversized or uneditable item
/// degrades to the context-free catalogue, while catalogue load failures
/// still error. `localize` is the caller's template-level locale translation.
pub fn rune_catalog(
    text: &str,
    localize: impl Fn(&str) -> String,
    data: &BuildData,
    game: &GameData,
) -> Result<Vec<RuneCatalogEntry>, ItemEditError> {
    let runes = game
        .runes()
        .map_err(|e| ItemEditError::DataLoad(e.to_string()))?
        .ok_or(ItemEditError::MissingAugmentData)?;
    let names = [
        game.base_item_names("zh-TW").unwrap_or_default(),
        game.base_item_names("zh-CN").unwrap_or_default(),
    ];
    let context = (!text.is_empty())
        .then(|| analysis(text, &localize, data, game).ok())
        .flatten();
    Ok(rune_catalog_entries(
        &runes,
        &data.base_items,
        &[&names[0], &names[1]],
        context.as_ref().map(|ctx| &ctx.info),
    ))
}

/// Re-sockets an item's runes and returns the rewritten lossless draft.
/// `localize` is the caller's template-level locale translation.
pub fn reforge_runes(
    text: &str,
    runes: &[String],
    sockets: Option<u32>,
    localize: impl Fn(&str) -> String,
    data: &BuildData,
    game: &GameData,
) -> Result<ItemDraft, ItemEditError> {
    let analysis = analysis(text, &localize, data, game)?;
    let alternative_armour = parse_pob_xml_item(&analysis.draft.build_raw())
        .ok()
        .and_then(|item| {
            let primary = data.base_item(&analysis.draft.header.base_name)?;
            let selected = data.base_item_with_defence_hint(&item)?;
            (selected.id != primary.id).then_some(selected.armour.as_ref()?)
        });
    let mut draft = reforge(analysis, runes, sockets)?;
    if let Some(base) = alternative_armour {
        // A reforge clears old defence values. Recalculate the display hint
        // used to distinguish this variant when the edited item is imported.
        let item =
            parse_pob_xml_item(&draft.build_raw()).map_err(|_| ItemEditError::InvalidItem)?;
        if let Some([armour, evasion, energy_shield]) =
            item_local_defences_from_base(&item, Some(base), 0)
        {
            draft.header.armour = (armour > 0.0).then_some(armour);
            draft.header.evasion = (evasion > 0.0).then_some(evasion);
            draft.header.energy_shield = (energy_shield > 0.0).then_some(energy_shield);
        }
    }
    Ok(draft)
}
