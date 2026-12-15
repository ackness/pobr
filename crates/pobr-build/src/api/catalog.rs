//! Catalog/text-oriented read-only endpoints: display catalog, per-line item
//! coloring (`classify_item_lines_json`), the gem picker's catalog
//! (`gem_catalog_json`), mod-line translation (`translate_lines_json` /
//! `translate_lines_detailed_json` / `parse_localized_lines_json`),
//! names (`game_name`), declared locales (`available_locales_json`), and
//! the minion catalog (`minion_catalog_json`).

use std::collections::{BTreeMap, BTreeSet};

use pobr_data::display_stat::{DisplayStatCategory, DisplayStatId, StatValueType};
use pobr_gamedata::GameData;
use pobr_i18n::{LineParser, LineRenderer, NameKind};
use pobr_item::draft::ModifierSource;
use pobr_item::tier::{CatalystRoll, TierLine, unscale_catalyst_line};
use serde::Serialize;

use super::{ApiError, LocaleInfo};
use crate::BuildData;

pub type CatalystDisplayData = (
    pobr_data::catalog::CatalystsDef,
    pobr_data::catalog::ModScalabilityDef,
);

#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct DisplayCatalogEntry<'a> {
    #[cfg_attr(feature = "ts-rs", ts(as = "String"))]
    pub id: &'a DisplayStatId,
    pub category: &'a DisplayStatCategory,
    pub value_type: &'a StatValueType,
    pub higher_is_better: Option<bool>,
}

/// Static display metadata; no game data initialization is needed.
pub fn display_catalog_json() -> Result<String, ApiError> {
    let entries: Vec<_> = crate::display::catalog::display_catalog_ref()
        .iter()
        .map(|definition| DisplayCatalogEntry {
            id: &definition.id,
            category: &definition.category,
            value_type: &definition.value_type,
            higher_is_better: definition.higher_is_better,
        })
        .collect();
    serde_json::to_string(&entries).map_err(|e| ApiError::from(format!("serialize: {e}")))
}

// classify_item_lines_json (item text -> per-line categories, for Items panel coloring)

/// A single display line (`text` has annotations stripped; `kind` is used for frontend coloring).
#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct ItemLineJson {
    /// Half-open line range in the original item text.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-rs", ts(optional))]
    pub source_lines: Option<[usize; 2]>,
    pub text: String,
    /// `name` / `base` / `struct` / `implicit` / `explicit` / `enchant` / `rune` / `class_req`.
    #[cfg_attr(
        feature = "ts-rs",
        ts(
            type = "'name' | 'base' | 'struct' | 'implicit' | 'explicit' | 'enchant' | 'rune' | 'class_req'"
        )
    )]
    pub kind: &'static str,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(
        feature = "ts-rs",
        ts(
            type = "Array<'crafted' | 'fractured' | 'desecrated' | 'mutated' | 'custom'>",
            optional = nullable
        )
    )]
    pub modifier_sources: Vec<&'static str>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts-rs", ts(as = "Option<Vec<String>>", optional))]
    pub mod_tags: Vec<String>,
    /// The affix tier (1 = strongest in its pool; only given for rare/magic/normal explicit lines with a reverse-lookup hit).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-rs", ts(optional))]
    pub tier: Option<u32>,
    /// The total number of tiers rollable on this base within the pool (paired with `tier`).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-rs", ts(optional))]
    pub tier_total: Option<u32>,
    /// The verified affix kind: `prefix` / `suffix`, independent of tier availability.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-rs", ts(type = "'prefix' | 'suffix'", optional = nullable))]
    pub affix: Option<&'static str>,
}

fn display_line_kind_str(kind: pobr_item::DisplayLineKind) -> &'static str {
    use pobr_item::DisplayLineKind::*;
    match kind {
        Name => "name",
        Base => "base",
        Struct => "struct",
        Implicit => "implicit",
        Explicit => "explicit",
        Enchant => "enchant",
        Rune => "rune",
        ClassReq => "class_req",
    }
}

fn modifier_source_str(source: ModifierSource) -> &'static str {
    match source {
        ModifierSource::Crafted => "crafted",
        ModifierSource::Fractured => "fractured",
        ModifierSource::Desecrated => "desecrated",
        ModifierSource::Mutated => "mutated",
        ModifierSource::Custom => "custom",
    }
}

/// Splits a PoB item text block into ordered display lines plus categories
/// (the parsing itself doesn't need game data), with best-effort affix tier
/// reverse lookup when the caller provides tier/base/catalyst callbacks.
pub fn classify_item_lines_json<T, C>(
    text: &str,
    spans: Option<&[crate::item_input::NormalizedSpan]>,
    get_tier_index: impl FnOnce() -> Option<T>,
    get_base_item_tags: impl FnOnce(&str) -> Option<(Vec<String>, u32)>,
    get_special_affix_ids: impl FnOnce(&str) -> Result<BTreeMap<String, BTreeSet<String>>, String>,
    get_catalyst_display_data: impl FnOnce() -> Option<C>,
) -> Result<String, ApiError>
where
    T: std::ops::Deref<Target = pobr_item::TierIndex>,
    C: std::ops::Deref<Target = CatalystDisplayData>,
{
    if text.len() > pobr_item::augments::MAX_ITEM_BYTES {
        return Err(ApiError::bad_request("item_too_large"));
    }
    let tier_ctx = tier_context(text, get_tier_index, get_base_item_tags);
    let classified = pobr_item::classify_display_lines(text);
    let explicit = classified
        .iter()
        .filter(|line| line.kind == pobr_item::DisplayLineKind::Explicit);
    let mut inferred_tag = None;
    let tiers = if let Some((index, tags, domain, draft)) = tier_ctx {
        let allowed_sources =
            get_special_affix_ids(&draft.header.base_name).map_err(ApiError::from)?;
        let selection = pobr_rules::ingest::item_text::ItemSelection::new(text);
        let source_lines: Vec<_> = text.lines().collect();
        let catalyst = display_catalyst(&draft.catalyst, get_catalyst_display_data);
        inferred_tag = catalyst
            .as_ref()
            .and_then(|(_, tags, _)| match tags.as_slice() {
                [tag] => Some(tag.clone()),
                _ => None,
            });
        let has_catalyst_quality = draft.catalyst.descriptor.is_some()
            && draft.catalyst.quality.is_some_and(|quality| quality > 0);
        let rolls: Vec<_> = explicit
            .clone()
            .map(|line| {
                let absent = (String::new(), None);
                if line.modifier_sources.contains(&ModifierSource::Custom)
                    || !selection.accepts(source_lines[line.source_line])
                {
                    return absent;
                }
                let text = equipment_tier_line(&line.text);
                if !has_catalyst_quality || line.unscalable {
                    return (text, None);
                }
                let Some((quality, catalyst_tags, scalability)) = &catalyst else {
                    return absent;
                };
                if !line.mod_tags.is_empty() {
                    return if !line.mod_tags.iter().any(|tag| catalyst_tags.contains(tag)) {
                        (text, None)
                    } else if let CatalystRoll::Unscaled(unscaled) =
                        unscale_catalyst_line(&text, *quality, &scalability.1)
                    {
                        (unscaled, None)
                    } else {
                        absent
                    };
                }
                if line.modifier_sources.iter().any(|source| {
                    matches!(source, ModifierSource::Crafted | ModifierSource::Mutated)
                }) {
                    return absent;
                }
                // A source annotation is not a catalyst tag. Untagged Abyss
                // candidates may match the displayed value, but not a guessed reversal.
                if line.modifier_sources.contains(&ModifierSource::Desecrated) {
                    return (text, None);
                }
                match unscale_catalyst_line(&text, *quality, &scalability.1) {
                    CatalystRoll::Unscaled(unscaled) => (text, Some(unscaled)),
                    CatalystRoll::NoIntegralRoll => (text, None),
                    CatalystRoll::Unsupported => absent,
                }
            })
            .collect();
        let rolls = rolls
            .iter()
            .zip(explicit)
            .map(|((raw, unscaled), line)| {
                let desecrated = line.modifier_sources.contains(&ModifierSource::Desecrated);
                TierLine {
                    raw,
                    unscaled: unscaled.as_deref(),
                    desecrated,
                    require_desecrated: desecrated
                        && has_catalyst_quality
                        && !line.unscalable
                        && line.mod_tags.is_empty(),
                }
            })
            .collect::<Vec<_>>();
        index.lookup_line_rolls(
            &rolls,
            &tags,
            domain,
            &allowed_sources,
            draft.header.item_level,
        )
    } else {
        vec![None; explicit.count()]
    };
    let mut tiers = tiers.into_iter();
    let lines: Vec<ItemLineJson> = classified
        .into_iter()
        .map(|mut line| {
            let matched = (line.kind == pobr_item::DisplayLineKind::Explicit)
                .then(|| tiers.next().flatten())
                .flatten();
            if let Some(tag) = &inferred_tag
                && matched
                    .as_ref()
                    .is_some_and(|matched| matched.requires_catalyst)
            {
                line.mod_tags.push(tag.clone());
            }
            let tier = matched.as_ref().and_then(|matched| matched.tier.as_ref());
            ItemLineJson {
                source_lines: Some(
                    spans
                        .and_then(|spans| spans.get(line.source_line))
                        .map_or([line.source_line, line.source_line + 1], |span| {
                            [span.start, span.end]
                        }),
                ),
                text: line.text,
                kind: display_line_kind_str(line.kind),
                modifier_sources: line
                    .modifier_sources
                    .into_iter()
                    .map(modifier_source_str)
                    .collect(),
                mod_tags: line.mod_tags,
                tier: tier.map(|tier| tier.tier),
                tier_total: tier.map(|tier| tier.total),
                affix: matched.map(|matched| {
                    if matched.is_prefix {
                        "prefix"
                    } else {
                        "suffix"
                    }
                }),
            }
        })
        .collect();
    serde_json::to_string(&lines).map_err(|e| ApiError::from(format!("serialize: {e}")))
}

fn equipment_tier_line(line: &str) -> String {
    if let Some(value) = line
        .strip_prefix("Projectiles move at ")
        .and_then(|value| value.strip_suffix("% increased Speed"))
        .filter(|value| {
            !value.is_empty()
                && value
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || byte == b'.')
                && value.parse::<f64>().is_ok_and(|number| number.is_finite())
        })
    {
        format!("{value}% increased Projectile Speed")
    } else {
        line.to_string()
    }
}

/// The context needed for tier reverse lookup: (index, base tags, base mod_domain, draft).
fn tier_context<T>(
    text: &str,
    get_tier_index: impl FnOnce() -> Option<T>,
    get_base_item_tags: impl FnOnce(&str) -> Option<(Vec<String>, u32)>,
) -> Option<(T, Vec<String>, u32, pobr_item::ItemDraft)>
where
    T: std::ops::Deref<Target = pobr_item::TierIndex>,
{
    let draft = pobr_item::ItemDraft::parse(text).ok()?;
    if matches!(
        draft.header.rarity.to_ascii_uppercase().as_str(),
        "UNIQUE" | "RELIC"
    ) {
        return None;
    }
    let index = get_tier_index()?;
    let (tags, domain) = get_base_item_tags(&draft.header.base_name)?;
    Some((index, tags, domain, draft))
}

fn display_catalyst<C>(
    catalyst: &pobr_item::draft::CatalystState,
    get_catalyst_display_data: impl FnOnce() -> Option<C>,
) -> Option<(u32, Vec<String>, C)>
where
    C: std::ops::Deref<Target = CatalystDisplayData>,
{
    // The named quality property accompanies already scaled item text. PoB
    // {range} entries with Catalyst/CatalystQuality may still be raw rolls.
    let descriptor = catalyst.descriptor.as_deref()?;
    let quality = catalyst.quality.filter(|&quality| quality > 0)?;
    let data = get_catalyst_display_data()?;
    let def = data.0.catalysts.iter().find(|def| {
        def.descriptor == descriptor && catalyst.name.as_ref().is_none_or(|name| *name == def.name)
    })?;
    Some((quality, def.tags.clone(), data))
}

// gem_catalog_json (the gem picker's catalog for manual skill editing)

#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct GemCatalogEntry {
    /// The granted effect id (the key sent up as [`GemInput::skill_id`]).
    pub skill_id: String,
    /// Ordered active effects counted by the 1-based main_active_skill ordinal.
    /// Pure support gems have no active effects; stat-set aliases are excluded.
    pub active_effect_ids: Vec<String>,
    #[cfg_attr(feature = "ts-rs", ts(as = "Option<Vec<EffectForms>>", optional))]
    pub effect_forms: Vec<EffectForms>,
    /// Secondary effect/stat-set IDs used to localize calculated skill names.
    /// They are aliases of this gem, not additional gem-picker entries.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts-rs", ts(as = "Option<Vec<String>>", optional))]
    pub additional_skill_ids: Vec<String>,
    /// The display name (the gem base's canonical name by id; falls back to the gem id if missing).
    pub name: String,
    /// The Traditional Chinese name (the `i18n/zh-TW/base_items.json` sidecar; `null` if missing).
    pub name_zh_tw: Option<String>,
    /// The Simplified Chinese name (the `i18n/zh-CN/base_items.json`
    /// sidecar, transcribed from the China-server dictionary; `null` if missing).
    pub name_zh_cn: Option<String>,
    /// Name from a reviewed display supplement, never an import alias.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-rs", ts(optional))]
    pub supplemented_name: Option<bool>,
    /// Retired effect ID to historical names (English, zh-CN, zh-TW).
    /// Display only. These IDs do not grant any effect of the current gem.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-rs", ts(optional))]
    pub legacy_names: Option<crate::web_data::catalogs::LegacyGemNames>,
    /// The gem's colour (`"str"` red / `"dex"` green / `"int"` blue; `null`
    /// if unknown), used for category filtering.
    #[cfg_attr(
        feature = "ts-rs",
        ts(as = "Option<pobr_data::passive_tree::AttributeChoice>")
    )]
    pub colour: Option<&'static str>,
    pub is_support: bool,
    /// Whether this Lineage support has the native lineage tag or legacy base id.
    pub is_lineage: bool,
    /// Known minimum character level for using this support at gem level one.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-rs", ts(optional))]
    pub support_level_requirement: Option<u32>,
    /// Whether this unique-granted effect is hidden by the gem picker.
    pub is_unique_only: bool,
    /// Skill tags (sorted, deduplicated). For active gems, taken from the
    /// granted effect's `skill_types`; for support gems, taken from
    /// `require_skill_types` (i.e. "what it can support"), with logical
    /// connectives like `AND`/`OR`/`NOT` filtered out — those are gating-expression
    /// operators, not tags. The frontend picks readable entries to display via an allowlist.
    pub tags: Vec<String>,
}

#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct EffectForms {
    pub skill_id: String,
    pub stat_sets: Vec<SkillForm>,
    /// English source of the localized effect name, for matching section labels.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-rs", ts(optional))]
    pub effect_name: Option<String>,
    /// Localized active effect names when a secondary effect has no gem of its own.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-rs", ts(optional))]
    pub name_zh_cn: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-rs", ts(optional))]
    pub name_zh_tw: Option<String>,
}

#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct SkillForm {
    pub index: u32,
    pub id: String,
    pub label: Option<String>,
    pub stage: Option<StageControl>,
}

#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct StageControl {
    pub config_input: &'static str,
    pub min: u32,
    pub max: u32,
    pub default: u32,
}

fn effect_forms(data: &BuildData, skill_id: &str) -> EffectForms {
    let stat_sets = data
        .skill_stat_sets
        .get(skill_id)
        .into_iter()
        .flat_map(|def| &def.sets)
        .filter_map(|set| {
            let index = set.vendor_set_index?;
            let stats = data.effect_stats(skill_id, 20, 0, Some(index));
            // Only advertise stages consumed by the engine. A channel type alone
            // does not imply a configurable stage count (e.g. Raise Shield).
            let stage = [
                (
                    "flameblast_maximum_stages",
                    "skillFlameblastStages",
                    1,
                    false,
                ),
                ("channelled_slam_max_stages", "skillChannelStages", 1, true),
                (
                    "detonating_arrow_max_number_of_stages",
                    "skillChannelStages",
                    1,
                    true,
                ),
                (
                    "incinerate_maximum_stages",
                    "skillIncinerateStages",
                    0,
                    false,
                ),
            ]
            .into_iter()
            .find_map(|(stat, key, min, maximum_default)| {
                let max = stats
                    .all()
                    .filter(|value| value.stat == stat)
                    .map(|value| value.value)
                    .sum::<f64>();
                (max > 0.0).then_some(StageControl {
                    config_input: key,
                    min,
                    max: max as u32,
                    default: if maximum_default { max as u32 } else { min },
                })
            });
            Some(SkillForm {
                index,
                id: set.set_id.clone(),
                label: set.label.clone(),
                stage,
            })
        })
        .collect();
    EffectForms {
        effect_name: None,
        skill_id: skill_id.into(),
        stat_sets,
        name_zh_cn: None,
        name_zh_tw: None,
    }
}

/// The gem catalog JSON, sorted by name.
pub fn gem_catalog_json<D, G>(
    get_data: impl FnOnce() -> Result<D, ApiError>,
    get_game: impl FnOnce() -> Result<G, ApiError>,
) -> Result<String, ApiError>
where
    D: std::ops::Deref<Target = BuildData>,
    G: std::ops::Deref<Target = GameData>,
{
    let data = get_data()?;
    let game = get_game()?;
    let zh_names = game.base_item_names("zh-TW").unwrap_or_default();
    let cn_names = game.base_item_names("zh-CN").unwrap_or_default();
    let entries = gem_catalog_entries(&data, &zh_names, &cn_names);
    Ok(serde_json::to_string(&entries).map_err(|e| format!("serialize: {e}"))?)
}

pub fn is_unique_only_skill(skill_id: &str) -> bool {
    skill_id.starts_with("Unique")
}

pub fn gem_catalog_entries(
    data: &BuildData,
    zh_names: &BTreeMap<String, String>,
    cn_names: &BTreeMap<String, String>,
) -> Vec<GemCatalogEntry> {
    // Looked up by id: several gem bases share a name (an ordinary gem and the
    // one a unique grants), so a name-keyed table would lose all but one.
    let name_by_gem_id = &data.base_item_names;
    let has_display_name = |id: &str| {
        name_by_gem_id.get(id).is_some_and(|name| {
            !name.trim().is_empty() && name != "Coming Soon" && !name.starts_with("Metadata/")
        })
    };
    // Several gem bases can grant the same effect. Prefer a named base with an
    // attribute requirement (the public gem; the ascendancy, unique-granted and
    // internal copies require no attributes), then any named base, then native
    // minimum level and stable id.
    let rank = |gem: &pobr_data::catalog::SkillGemDef| {
        let has_attributes = gem.str_pct + gem.dex_pct + gem.int_pct > 0;
        match (has_display_name(&gem.id), has_attributes) {
            (true, true) => 0,
            (true, false) => 1,
            (false, _) => 2,
        }
    };
    let mut by_skill: BTreeMap<&str, &pobr_data::catalog::SkillGemDef> = BTreeMap::new();
    for gem in data.skill_gems.values() {
        let Some(skill_id) = gem.granted_effect_id.as_deref() else {
            continue;
        };
        by_skill
            .entry(skill_id)
            .and_modify(|current| {
                if (rank(gem), gem.min_level_req, &gem.id)
                    < (rank(current), current.min_level_req, &current.id)
                {
                    *current = gem;
                }
            })
            .or_insert(gem);
    }
    let mut entries = Vec::with_capacity(by_skill.len());
    for (skill_id, gem) in by_skill {
        let effect = data.granted_effects.get(skill_id);
        let support_level_requirement = gem
            .level_requirement(1)
            .filter(|_| {
                gem.is_support
                    && effect.is_some_and(|effect| effect.is_support)
                    && gem.gem_tags.iter().any(|tag| tag == "support")
                    && has_display_name(&gem.id)
            })
            .map(|level| level.max(gem.min_level_req))
            .filter(|level| *level > 0);
        let mut tags = effect
            .map(|effect| {
                if gem.is_support {
                    effect
                        .require_skill_types
                        .iter()
                        .filter(|tag| !matches!(tag.as_str(), "AND" | "OR" | "NOT"))
                        .cloned()
                        .collect::<Vec<_>>()
                } else {
                    effect.skill_types.clone()
                }
            })
            .unwrap_or_default();
        tags.sort();
        tags.dedup();
        let mut additional_skill_ids = data
            .gem_effects
            .get(skill_id)
            .map(|link| {
                link.additional_granted_effect_ids
                    .iter()
                    .chain(&link.additional_stat_set_ids)
                    .filter(|id| id.as_str() != skill_id)
                    .cloned()
                    .collect::<Vec<_>>()
            })
            .unwrap_or_else(|| gem.additional_granted_effect_ids.clone());
        additional_skill_ids.sort();
        additional_skill_ids.dedup();
        let active_effect_ids: Vec<String> = pobr_rules::skill_env::group_active_effects(
            std::iter::once((skill_id, 1, 0, None)),
            data,
        )
        .map(|effect| effect.skill_id.to_owned())
        .collect();
        entries.push(GemCatalogEntry {
            skill_id: skill_id.to_owned(),
            effect_forms: active_effect_ids
                .iter()
                .map(|id| effect_forms(data, id))
                .collect(),
            active_effect_ids,
            additional_skill_ids,
            name: name_by_gem_id
                .get(gem.id.as_str())
                .cloned()
                .unwrap_or_else(|| gem.id.clone()),
            name_zh_tw: zh_names.get(gem.id.as_str()).cloned(),
            name_zh_cn: cn_names.get(gem.id.as_str()).cloned(),
            supplemented_name: None,
            legacy_names: None,
            colour: match gem.gem_colour {
                Some(1) => Some("str"),
                Some(2) => Some("dex"),
                Some(3) => Some("int"),
                _ => None,
            },
            is_support: gem.is_support,
            is_lineage: gem.gem_tags.iter().any(|tag| tag == "lineage")
                || gem.id.contains("Lineage"),
            support_level_requirement,
            is_unique_only: is_unique_only_skill(skill_id),
            tags,
        });
    }
    entries.sort_by(|a, b| a.name.cmp(&b.name).then(a.skill_id.cmp(&b.skill_id)));
    entries
}

// Mod-line translation between English and a locale

/// Batch-translates English mod lines into localized display text.
pub fn translate_lines_json<R>(
    lines_json: &str,
    get_renderer: impl FnOnce() -> Option<R>,
) -> Result<String, ApiError>
where
    R: std::ops::Deref<Target = LineRenderer>,
{
    map_lines(lines_json, |lines| match get_renderer() {
        Some(renderer) => renderer.render_lines(lines),
        None => lines,
    })
}

/// One [`translate_lines_detailed_json`] output: the text `translate_lines_json`
/// gives, and who wrote it when it is not official.
#[derive(Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct DetailedLine {
    pub text: String,
    /// `agent` / `human` for the translation repository's own supplement
    /// text; `null` for official text and for a line kept as given.
    pub origin: Option<pobr_i18n::TextOrigin>,
}

/// [`translate_lines_json`] with each line's origin: a JSON array of
/// `{text, origin}`, one per input.
pub fn translate_lines_detailed_json<R>(
    lines_json: &str,
    get_renderer: impl FnOnce() -> Option<R>,
) -> Result<String, ApiError>
where
    R: std::ops::Deref<Target = LineRenderer>,
{
    map_lines(lines_json, |lines| match get_renderer() {
        Some(renderer) => renderer
            .render_lines_with_origins(lines)
            .into_iter()
            .map(|(text, origin)| DetailedLine { text, origin })
            .collect(),
        None => lines
            .into_iter()
            .map(|text| DetailedLine { text, origin: None })
            .collect(),
    })
}

/// Batch-parses localized mod lines into English canonical lines.
pub fn parse_localized_lines_json<P>(
    lines_json: &str,
    get_parser: impl FnOnce() -> Option<P>,
) -> Result<String, ApiError>
where
    P: std::ops::Deref<Target = LineParser>,
{
    map_lines(lines_json, |lines| match get_parser() {
        Some(parser) => parser
            .parse_lines(&lines)
            .into_iter()
            .zip(lines)
            .map(|(parsed, line)| parsed.unwrap_or(line))
            .collect(),
        None => lines,
    })
}

/// Serializes the declared locales with their fallback chains as JSON.
pub fn available_locales_json(locales: &[LocaleInfo]) -> Result<String, ApiError> {
    serde_json::to_string(locales).map_err(|e| ApiError::from(e.to_string()))
}

/// Validates `kind` and delegates lookup to `lookup`.
pub fn game_name(
    kind: &str,
    lookup: impl FnOnce(NameKind) -> Option<String>,
) -> Result<Option<String>, ApiError> {
    let kind = NameKind::from_id(kind)
        .ok_or_else(|| ApiError::bad_request(format!("unknown name kind: {kind}")))?;
    Ok(lookup(kind))
}

fn map_lines<T: Serialize>(
    lines_json: &str,
    map: impl FnOnce(Vec<String>) -> Vec<T>,
) -> Result<String, ApiError> {
    let lines: Vec<String> = serde_json::from_str(lines_json)
        .map_err(|e| ApiError::bad_request(format!("invalid lines json: {e}")))?;
    Ok(serde_json::to_string(&map(lines)).map_err(|e| format!("serialize: {e}"))?)
}

#[derive(Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct MinionSkill {
    pub index: usize,
    pub skill_id: String,
    pub name: Option<String>,
}

#[derive(Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct CatalogMinion {
    pub id: String,
    /// The game's `MonsterVarieties.Id` display names are keyed by.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-rs", ts(optional))]
    pub monster_variety_id: Option<String>,
    pub name: String,
    pub beast: bool,
    pub spectre: bool,
    pub skills: Vec<MinionSkill>,
}

#[derive(Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct MinionSummoner {
    pub skill_id: String,
    #[cfg_attr(feature = "ts-rs", ts(type = "'beast' | 'spectre' | null"))]
    pub choice: Option<&'static str>,
    pub minion_ids: Vec<String>,
}

#[derive(Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct MinionCatalog {
    pub monsters: Vec<CatalogMinion>,
    pub summoners: Vec<MinionSummoner>,
}

/// The engine's monster identities and the ordered skills it can resolve.
pub fn minion_catalog_json<D>(
    get_data: impl FnOnce() -> Result<D, ApiError>,
) -> Result<String, ApiError>
where
    D: std::ops::Deref<Target = BuildData>,
{
    let data = get_data()?;
    let mut monsters: Vec<_> = data
        .minions
        .values()
        .map(|minion| CatalogMinion {
            id: minion.id.clone(),
            monster_variety_id: minion.monster_variety_id.clone(),
            name: minion.name.clone(),
            beast: minion.monster_tags.iter().any(|tag| tag == "beast"),
            spectre: minion.id.starts_with("Metadata/Monsters/"),
            // skillMinionSkill counts only skills available to this evaluator.
            skills: minion
                .skill_list
                .iter()
                .filter_map(|id| data.granted_effects.get(id).map(|skill| (id, skill)))
                .enumerate()
                .map(|(index, (id, skill))| MinionSkill {
                    index: index + 1,
                    skill_id: id.clone(),
                    name: skill.displayed_name.clone(),
                })
                .collect(),
        })
        .collect();
    monsters.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
    let mut summoners: Vec<_> = data
        .granted_effects
        .values()
        .filter_map(|effect| {
            let choice = match effect.active_skill.as_deref() {
                Some("summon_beast") => Some("beast"),
                Some("summon_spectre") => Some("spectre"),
                _ => None,
            };
            (!effect.minion_list.is_empty() || choice.is_some()).then(|| MinionSummoner {
                skill_id: effect.id.clone(),
                choice,
                minion_ids: effect.minion_list.clone(),
            })
        })
        .collect();
    summoners.sort_by(|a, b| a.skill_id.cmp(&b.skill_id));
    serde_json::to_string(&MinionCatalog {
        monsters,
        summoners,
    })
    .map_err(|e| ApiError::from(format!("serialize minion catalog: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gem_catalog_only_projects_evidenced_support_levels() {
        let mut data = BuildData::empty();
        let gem: pobr_data::catalog::SkillGemDef = serde_json::from_value(serde_json::json!({
            "id": "SupportBase",
            "gem_type": 1,
            "is_support": true,
            "min_level_req": 65,
            "str_pct": 0, "dex_pct": 0, "int_pct": 0,
            "granted_effect_id": "SupportEffect",
            "gem_tags": ["support", "lineage"],
            "level_requirements": [0],
        }))
        .unwrap();
        let effect: pobr_data::catalog::GrantedEffectDef =
            serde_json::from_value(serde_json::json!({
                "id": "SupportEffect",
                "is_support": true,
            }))
            .unwrap();
        data.base_item_names
            .insert(gem.id.clone(), "Known Support".into());
        data.skill_gems.insert(gem.id.clone(), gem);
        let catalog =
            |data: &BuildData| gem_catalog_entries(data, &BTreeMap::new(), &BTreeMap::new());
        assert_eq!(catalog(&data)[0].support_level_requirement, None);
        data.granted_effects.insert(effect.id.clone(), effect);
        let entries = catalog(&data);
        assert!(entries[0].is_lineage);
        assert_eq!(entries[0].support_level_requirement, Some(65));
        data.skill_gems
            .get_mut("SupportBase")
            .unwrap()
            .level_requirements
            .clear();
        assert_eq!(catalog(&data)[0].support_level_requirement, None);
    }

    #[test]
    fn display_catalog_export_preserves_every_definition_once() {
        let entries: Vec<serde_json::Value> =
            serde_json::from_str(&display_catalog_json().unwrap()).unwrap();
        let ids: BTreeSet<_> = entries
            .iter()
            .map(|entry| entry["id"].as_str().unwrap())
            .collect();
        assert_eq!(ids.len(), entries.len(), "duplicate display stat id");
        let catalog = crate::display::catalog::display_catalog_ref();
        assert_eq!(entries.len(), catalog.len());
        for (entry, definition) in entries.iter().zip(catalog) {
            assert_eq!(
                *entry,
                serde_json::json!({
                    "id": definition.id,
                    "category": definition.category,
                    "value_type": definition.value_type,
                    "higher_is_better": definition.higher_is_better,
                })
            );
        }
    }

    #[test]
    fn classify_item_lines_json_kind_sequence() {
        let text = "\
Rarity: RARE
Apocalypse Pelt
Falconer's Jacket
Item Level: 81
Sockets: S
Implicits: 2
{enchant}60% increased Armour
{rune}Bonded: +60 to maximum Life
+190 to maximum Life
+34% to Cold Resistance";
        let json = classify_item_lines_json::<&pobr_item::TierIndex, &CatalystDisplayData>(
            text,
            None,
            || None,
            |_| None,
            |_| Ok(BTreeMap::new()),
            || None,
        )
        .expect("classify");
        let lines: Vec<serde_json::Value> = serde_json::from_str(&json).unwrap();
        let kinds: Vec<&str> = lines.iter().map(|l| l["kind"].as_str().unwrap()).collect();
        assert_eq!(
            kinds,
            vec![
                "name", "base", "struct", "struct", "struct", "enchant", "rune", "explicit",
                "explicit",
            ]
        );
        // Mod line text has had its annotation prefix stripped.
        assert_eq!(lines[5]["text"], "60% increased Armour");
        assert_eq!(lines[6]["text"], "Bonded: +60 to maximum Life");
    }

    #[test]
    fn classify_item_lines_json_empty_on_blank() {
        let oversized = "+1 to Strength\n".repeat(pobr_item::augments::MAX_ITEM_BYTES / 10);
        let error = classify_item_lines_json::<&pobr_item::TierIndex, &CatalystDisplayData>(
            &oversized,
            None,
            || None,
            |_| None,
            |_| Ok(BTreeMap::new()),
            || None,
        )
        .unwrap_err();
        assert!(error.into_json().contains("item_too_large"));
        assert_eq!(
            classify_item_lines_json::<&pobr_item::TierIndex, &CatalystDisplayData>(
                "  \n",
                None,
                || None,
                |_| None,
                |_| Ok(BTreeMap::new()),
                || None,
            )
            .unwrap(),
            "[]"
        );
    }
}
