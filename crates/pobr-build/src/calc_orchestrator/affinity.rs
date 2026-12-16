//! Affinity jewel bonus resolution (`Pale Sovereign's Demand` /
//! `Grants <Tier> <Name> Affinity`).
//!
//! Game rules (`Affinities`, `AffinityStats`, `AffinityTiers`, `AffinityTypes`,
//! `KeywordPopups.{AffinityModifier, Equipped}`, `Mods.ImplicitTags`):
//! - Each equipped item (`Weapon1`, `Weapon2`, `Helmet`, `BodyArmour`,
//!   `Gloves`, `Boots`, `Amulet`, `Ring1`, `Ring2`, `Ring3` when unlocked,
//!   `Belt`; excluding flasks, charms, jewels, limbs, Prospero's Coins, and
//!   inactive weapon sets) counts at most once per Affinity modifier tag.
//! - Kalandra's Touch reflects the opposite ring's modifiers onto itself.
//! - Modifier tags come from `Mods.ImplicitTags` in the game data (`base/mods.json`).
//!   Socketed Runes/Soul Cores/Idols (`{rune}`) and Anoints (`{enchant}` without
//!   `{crafted}`) do not come from `Mods` with Affinity `ImplicitTags` and are
//!   excluded; `{crafted}` explicit affixes (routed into `enchant_texts` at
//!   import for legacy compatibility) are included.
//! - If `N` equipped items carry at least one modifier with the affinity's
//!   required tag, bonuses `1..=min(N, bonus_count)` are granted cumulatively
//!   in slot order.

use std::borrow::Cow;
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::sync::{Arc, OnceLock};

use pobr_data::catalog::jewel_tables::{AffinityBonusDef, AffinityEntryDef, AffinityTablesDef};
use pobr_data::catalog::stat_descriptions::{
    ScopeDescriptions, StatCondition, StatDescriptionsDef, StatDescriptor, StatValueFormat,
};
use pobr_data::catalog::{BaseItemDef, ModDef, ModStat, SpawnWeight};
use pobr_data::item::{EquipmentSlot, Item, ItemModLineMeta, ItemModSectionKind, ItemRarity};
use pobr_gamedata::GameData;

use crate::build::Build;
use crate::build_data::BuildData;

const DOMAIN_ITEM: u32 = 1;
const DOMAIN_CRAFTED: u32 = 10;
const DOMAIN_ABYSS: u32 = 28;
const DOMAIN_CONQUEROR: u32 = 30;

const GEN_PREFIX: u32 = 1;
const GEN_SUFFIX: u32 = 2;
const GEN_UNIQUE: u32 = 3;
const GEN_CORRUPTED: u32 = 5;

const MAX_BOXES: usize = 4096;

/// Bitmask over Affinity modifier tags (19 tags in PoE2 1.0, up to 64 supported).
type TagMask = u64;

#[derive(Debug, Clone, PartialEq)]
enum Slot {
    Value { index: usize, negated: bool },
    Literal(f64),
}

#[derive(Debug, Clone)]
struct TemplateEntry {
    stat_ids: Vec<String>,
    /// Indices into `stat_ids` that must be present on a matching `ModDef`.
    required_members: Vec<usize>,
    slots: Vec<Slot>,
    descriptor: Option<(Arc<StatDescriptor>, usize)>,
    lookup_key: Option<(usize, i64)>,
}

#[derive(Debug, Clone)]
struct IndexedMod {
    domain: u32,
    generation_type: u32,
    stats: Vec<ModStat>,
    spawn_weights: Vec<SpawnWeight>,
    tag_mask: TagMask,
}

/// Lazy holder for [`AffinityModIndex`].
///
/// Cold startup (`BuildData::load`, including WASM boot) must not eagerly
/// deserialize the 14 MB `overlay/stat_descriptions.json` unless a build
/// actually sockets an Affinity jewel (`Pale Sovereign's Demand`).
#[derive(Debug, Default)]
pub struct LazyAffinityModIndex {
    source: Option<(GameData, Vec<String>)>,
    built: OnceLock<AffinityModIndex>,
}

impl LazyAffinityModIndex {
    pub(crate) fn from_game_data(data: GameData, tables: &AffinityTablesDef) -> Self {
        let mut tag_set: BTreeSet<String> = BTreeSet::new();
        for ty in &tables.types {
            tag_set.insert(ty.tag.clone());
        }
        for entry in &tables.entries {
            tag_set.insert(entry.tag.clone());
        }
        debug_assert!(
            tag_set.len() <= 64,
            "affinity tag bitmap only fits 64 tags, got {}",
            tag_set.len()
        );
        let tags: Vec<String> = tag_set.into_iter().take(64).collect();
        if tags.is_empty() {
            return Self::default();
        }
        Self {
            source: Some((data, tags)),
            built: OnceLock::new(),
        }
    }

    pub fn is_initialized(&self) -> bool {
        self.built.get().is_some()
    }

    pub fn get(&self) -> &AffinityModIndex {
        self.built.get_or_init(|| {
            let Some((data, tags)) = &self.source else {
                return AffinityModIndex::default();
            };
            let mods = data.mods().unwrap_or_default();
            let descriptions = data.stat_descriptions().ok().flatten();
            AffinityModIndex::build_for_tags(&mods, descriptions.as_ref(), tags)
        })
    }
}

/// Pre-built reverse-lookup index mapping equipped item modifier text and base
/// implicits to game `Mods.ImplicitTags` filtered to Affinity tag names.
#[derive(Debug, Default)]
pub struct AffinityModIndex {
    tag_names: Vec<String>,
    tag_index: BTreeMap<String, usize>,
    /// Skeleton text -> candidate CSD templates.
    templates: HashMap<String, Vec<TemplateEntry>>,
    /// Stat IDs that are required/rendered by at least one template.
    renderable_stats: HashSet<String>,
    /// Equipment mods (domains 1, 10, 28, 30; generation types 1, 2, 3, 5).
    mods: Vec<IndexedMod>,
    /// Stat ID -> indices into `mods`.
    mods_by_stat: HashMap<String, Vec<usize>>,
    /// `ModDef.id` -> index into `mods` (for direct `BaseItemDef.implicits` lookup).
    mod_by_id: HashMap<String, usize>,
}

/// One active bonus unlocked by a [`ResolvedAffinityGrant`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ResolvedAffinityBonus {
    pub ordinal: usize,
    pub stat_id: String,
    pub value: i32,
    pub text: Option<String>,
}

/// One resolved `"Grants <Affinity>"` line on a socketed jewel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ResolvedAffinityGrant {
    pub jewel_index: usize,
    pub raw_line: String,
    pub affinity_id: String,
    pub tag: String,
    pub certain_count: usize,
    pub possible_count: usize,
    pub total_bonuses: usize,
    /// Active bonuses `1..=min(certain_count, total_bonuses)`.
    pub active_bonuses: Vec<ResolvedAffinityBonus>,
    /// `true` when some equipped item's tag ambiguity could unlock additional bonuses.
    pub ambiguous: bool,
    pub ambiguous_slots: Vec<String>,
}

/// All Affinity jewel resolutions for a prepared build view.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct AffinityResolution {
    pub tag_counts: BTreeMap<String, (usize, usize)>,
    pub grants: Vec<ResolvedAffinityGrant>,
    /// Subsequent Affinity jewels ignored due to `Pale Sovereign's Demand`'s `Limited to: 1`.
    pub duplicate_jewels: BTreeSet<usize>,
}

impl AffinityResolution {
    /// Active affinity bonus lines that adjust gem level/quality, fed into
    /// `skill::resolve::gem_property_bonuses`.
    pub(crate) fn gem_bonus_lines(&self) -> Vec<String> {
        self.grants
            .iter()
            .flat_map(|grant| grant.active_bonuses.iter())
            .filter_map(|bonus| bonus.text.as_deref())
            .filter(|text| super::skill::resolve::parse_gem_property_bonus(text).is_some())
            .map(str::to_owned)
            .collect()
    }
}

/// Parses a jewel modifier line into a known Affinity definition from `base/jewel_tables.json`.
pub(crate) fn parse_affinity_line<'d>(
    line: &str,
    data: &'d BuildData,
) -> Option<&'d AffinityEntryDef> {
    if data.affinities.is_empty() {
        return None;
    }
    let clean = pobr_data::text::strip_display_markup(line);
    let trimmed = clean.trim();
    let name = trimmed.strip_prefix("Grants ")?;
    if let Some(entry) = data.affinities.get(name) {
        return Some(entry);
    }
    data.affinities
        .iter()
        .find(|(id, _)| id.eq_ignore_ascii_case(name))
        .map(|(_, entry)| entry)
}

/// Canonical English modifier line for an Affinity bonus slot from `pobr-pack`
/// CSD rendering (`None` when the stat has no item/passive CSD entry, in which
/// case `inject.rs` falls back to `skill_stats` / `skill_stat_map`).
pub(crate) fn bonus_text(bonus: &AffinityBonusDef) -> Option<&str> {
    bonus
        .text
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
}

/// Whether `slot` counts as an Equipped Item under `KeywordPopups.Equipped`
/// (Weapons, Armour, Belt, Jewellery; excludes Prospero's Coins).
fn is_affinity_equipment_slot(slot: EquipmentSlot) -> bool {
    matches!(
        slot,
        EquipmentSlot::Weapon1
            | EquipmentSlot::Weapon2
            | EquipmentSlot::Helmet
            | EquipmentSlot::BodyArmour
            | EquipmentSlot::Gloves
            | EquipmentSlot::Boots
            | EquipmentSlot::Amulet
            | EquipmentSlot::Ring1
            | EquipmentSlot::Ring2
            | EquipmentSlot::Ring3
            | EquipmentSlot::Belt
    )
}

impl AffinityModIndex {
    pub fn build(
        mods: &[ModDef],
        descriptions: Option<&StatDescriptionsDef>,
        tables: &AffinityTablesDef,
    ) -> Self {
        let mut tag_set: BTreeSet<String> = BTreeSet::new();
        for ty in &tables.types {
            tag_set.insert(ty.tag.clone());
        }
        for entry in &tables.entries {
            tag_set.insert(entry.tag.clone());
        }
        debug_assert!(
            tag_set.len() <= 64,
            "affinity tag bitmap only fits 64 tags, got {}",
            tag_set.len()
        );
        let tags: Vec<String> = tag_set.into_iter().take(64).collect();
        Self::build_for_tags(mods, descriptions, &tags)
    }

    pub(crate) fn build_for_tags(
        mods: &[ModDef],
        descriptions: Option<&StatDescriptionsDef>,
        tags: &[String],
    ) -> Self {
        debug_assert!(
            tags.len() <= 64,
            "affinity tag bitmap only fits 64 tags, got {}",
            tags.len()
        );
        let mut index = Self::default();
        for (bit, tag) in tags.iter().take(64).enumerate() {
            index.tag_names.push(tag.clone());
            index.tag_index.insert(tag.clone(), bit);
        }
        if index.tag_names.is_empty() {
            return index;
        }

        for m in mods {
            let mask = index.mask_for_tags(&m.implicit_tags);
            let generation_type = m.generation_type.unwrap_or(0);
            if !matches!(
                m.domain,
                DOMAIN_ITEM | DOMAIN_CRAFTED | DOMAIN_ABYSS | DOMAIN_CONQUEROR
            ) || !matches!(
                generation_type,
                GEN_PREFIX | GEN_SUFFIX | GEN_UNIQUE | GEN_CORRUPTED
            ) || m.stats.is_empty()
            {
                continue;
            }
            let idx = index.mods.len();
            index.mods.push(IndexedMod {
                domain: m.domain,
                generation_type,
                stats: m.stats.clone(),
                spawn_weights: m.spawn_weights.clone(),
                tag_mask: mask,
            });
            index.mod_by_id.insert(m.id.clone(), idx);
            for stat in &m.stats {
                index
                    .mods_by_stat
                    .entry(stat.stat_id.clone())
                    .or_default()
                    .push(idx);
            }
        }

        if let Some(descriptions) = descriptions {
            let mut owned_stats: HashSet<String> = HashSet::new();
            for scope_name in ["stat_descriptions", "passive_skill_stat_descriptions"] {
                if let Some(scope) = descriptions.scopes.get(scope_name) {
                    index.index_scope(scope, &mut owned_stats);
                }
            }
        }

        index
    }

    fn index_scope(&mut self, scope: &ScopeDescriptions, owned_stats: &mut HashSet<String>) {
        let mut scope_owned: HashSet<&str> = HashSet::new();
        for descriptor in scope.descriptors.values() {
            if !valid_descriptor(descriptor) {
                continue;
            }
            // Only keep descriptors that can match at least one indexed equipment mod;
            // skips ~74% of stat_descriptions templates (gem/monster/passive-only stats).
            if !descriptor
                .member_stats
                .iter()
                .any(|s| self.mods_by_stat.contains_key(s))
            {
                continue;
            }
            if descriptor
                .member_stats
                .iter()
                .all(|s| owned_stats.contains(s))
            {
                continue;
            }
            for s in &descriptor.member_stats {
                scope_owned.insert(s.as_str());
            }
            let mut descriptor_arc: Option<Arc<StatDescriptor>> = None;
            for (branch_idx, branch) in descriptor.branches.iter().enumerate() {
                let lookup = branch
                    .lookups
                    .iter()
                    .enumerate()
                    .find_map(|(i, l)| l.as_ref().map(|name| (i, name)));
                let templates = if let Some((member, handler)) = lookup {
                    let Some(mapping) = scope.lookup_values.get(handler) else {
                        continue;
                    };
                    let Some(pool) = self.mods_by_stat.get(&descriptor.member_stats[member]) else {
                        continue;
                    };
                    let mut keys = BTreeSet::new();
                    for &mod_index in pool {
                        if let Some(stat) = self.mods[mod_index]
                            .stats
                            .iter()
                            .find(|s| s.stat_id == descriptor.member_stats[member])
                        {
                            if stat.min > stat.max {
                                continue;
                            }
                            for (&key, _) in mapping.range(stat.min..=stat.max) {
                                if condition_allows(&branch.conditions[member], key) {
                                    keys.insert(key);
                                }
                            }
                        }
                    }
                    keys.into_iter()
                        .filter_map(|key| {
                            literal_template(&branch.template, member, &mapping[&key])
                                .map(|text| (text, Some((member, key))))
                        })
                        .collect::<Vec<_>>()
                } else {
                    vec![(branch.template.clone(), None)]
                };

                for (template, lookup_key) in templates {
                    let Some((skeleton, slots)) = compound_template_slots(&template) else {
                        continue;
                    };
                    if slots.iter().any(|s| {
                        matches!(s, Slot::Value { index, .. } if *index >= descriptor.member_stats.len())
                    }) {
                        continue;
                    }
                    let required_members = required_branch_members(
                        descriptor,
                        branch_idx,
                        &slots,
                        lookup_key.map(|(m, _)| m),
                    );
                    if !required_members
                        .iter()
                        .all(|&m| self.mods_by_stat.contains_key(&descriptor.member_stats[m]))
                    {
                        continue;
                    }
                    let arc = Arc::clone(
                        descriptor_arc.get_or_insert_with(|| Arc::new(descriptor.clone())),
                    );
                    for &m in &required_members {
                        self.renderable_stats
                            .insert(descriptor.member_stats[m].clone());
                    }
                    self.templates
                        .entry(skeleton)
                        .or_default()
                        .push(TemplateEntry {
                            stat_ids: descriptor.member_stats.clone(),
                            required_members,
                            slots,
                            descriptor: Some((arc, branch_idx)),
                            lookup_key,
                        });
                }
            }
        }

        for (stat_id, lines) in &scope.single {
            if !self.mods_by_stat.contains_key(stat_id)
                || scope_owned.contains(stat_id.as_str())
                || owned_stats.contains(stat_id)
            {
                continue;
            }
            for line in lines {
                if let Some((skeleton, slots)) = single_template_slots(line) {
                    self.renderable_stats.insert(stat_id.clone());
                    self.templates
                        .entry(skeleton)
                        .or_default()
                        .push(TemplateEntry {
                            stat_ids: vec![stat_id.clone()],
                            required_members: vec![0],
                            slots,
                            descriptor: None,
                            lookup_key: None,
                        });
                }
            }
        }

        for compound in scope.compound.values() {
            if !compound
                .member_stats
                .iter()
                .all(|s| self.mods_by_stat.contains_key(s))
                || compound
                    .member_stats
                    .iter()
                    .any(|s| scope_owned.contains(s.as_str()) || owned_stats.contains(s))
            {
                continue;
            }
            if let Some((skeleton, slots)) = compound_template_slots(&compound.template) {
                let required_members: Vec<usize> = (0..compound.member_stats.len()).collect();
                for s in &compound.member_stats {
                    self.renderable_stats.insert(s.clone());
                }
                self.templates
                    .entry(skeleton)
                    .or_default()
                    .push(TemplateEntry {
                        stat_ids: compound.member_stats.clone(),
                        required_members,
                        slots,
                        descriptor: None,
                        lookup_key: None,
                    });
            }
        }

        for s in scope_owned {
            owned_stats.insert(s.to_owned());
        }
        for s in scope.single.keys() {
            if self.mods_by_stat.contains_key(s) {
                owned_stats.insert(s.clone());
            }
        }
        for c in scope.compound.values() {
            if c.member_stats
                .iter()
                .all(|s| self.mods_by_stat.contains_key(s))
            {
                for s in &c.member_stats {
                    owned_stats.insert(s.clone());
                }
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.tag_names.is_empty()
    }

    /// Number of skeleton entries indexed (reflects equipment-mod descriptor filtering).
    pub fn template_skeleton_count(&self) -> usize {
        self.templates.len()
    }

    fn tag_bit(&self, tag: &str) -> Option<TagMask> {
        self.tag_index.get(tag).map(|&bit| 1u64 << bit)
    }

    fn mask_for_tags(&self, tags: &[String]) -> TagMask {
        let mut mask = 0u64;
        for tag in tags {
            if let Some(bit) = self.tag_bit(tag) {
                mask |= bit;
            }
        }
        mask
    }

    /// Evaluates `(certain_mask, possible_mask)` of Affinity modifier tags for one equipped item.
    pub fn evaluate_item_tags(
        &self,
        item: &Item,
        base: Option<&BaseItemDef>,
    ) -> (TagMask, TagMask) {
        self.evaluate_item_tags_with_extra_implicits(item, base, &[])
    }

    fn evaluate_item_tags_with_extra_implicits(
        &self,
        item: &Item,
        base: Option<&BaseItemDef>,
        extra_base_implicits: &[&str],
    ) -> (TagMask, TagMask) {
        if self.is_empty() {
            return (0, 0);
        }

        let mut meta_map = build_meta_map(&item.mod_line_meta);
        let base_tags: BTreeSet<&str> = base
            .map(|b| b.tags.iter().map(String::as_str).collect())
            .unwrap_or_default();

        let mut certain: TagMask = 0;
        let mut possible: TagMask = 0;

        // 1. Implicit lines (excluding runes/enchants).
        let mut base_implicit_indices: Vec<usize> = base
            .map(|b| {
                b.implicits
                    .iter()
                    .filter_map(|id| self.mod_by_id.get(id).copied())
                    .collect()
            })
            .unwrap_or_default();
        for id in extra_base_implicits {
            if let Some(&idx) = self.mod_by_id.get(*id)
                && !base_implicit_indices.contains(&idx)
            {
                base_implicit_indices.push(idx);
            }
        }
        let implicit_lines = collect_section_lines(
            &item.implicit_texts,
            ItemModSectionKind::Implicit,
            &mut meta_map,
            false,
        );
        let implicit_parsed: Vec<_> = implicit_lines
            .iter()
            .map(|(line, meta)| (line, *meta, self.parse_line_templates(line)))
            .collect();
        let implicit_visible: HashSet<&str> = implicit_parsed
            .iter()
            .flat_map(|(_, _, matches)| matches.iter())
            .flat_map(|m| m.required_stat_ids())
            .collect();

        for (line, meta, parsed) in &implicit_parsed {
            let matched = self.match_implicit_line(
                parsed,
                &base_implicit_indices,
                &base_tags,
                &implicit_visible,
            );
            let (line_certain, line_possible) = if let Some(pair) = matched {
                pair
            } else if let Some(tags) = meta.filter(|m| !m.tags.is_empty()).map(|m| &m.tags) {
                let mask = self.mask_for_tags(tags);
                (mask, mask)
            } else {
                // If an implicit line couldn't reverse-match its template but the
                // base has a single non-empty implicit and this is the only implicit
                // line, keep conservative (0, 0) unless matched directly above.
                let _ = line;
                (0, 0)
            };
            certain |= line_certain;
            possible |= line_possible;
        }

        // 2. Explicit lines + `{crafted}` lines routed into `enchant_texts` at import.
        let mut explicit_lines = collect_section_lines(
            &item.modifier_texts,
            ItemModSectionKind::Explicit,
            &mut meta_map,
            false,
        );
        explicit_lines.extend(collect_section_lines(
            &item.enchant_texts,
            ItemModSectionKind::Enchant,
            &mut meta_map,
            true,
        ));

        let explicit_parsed: Vec<_> = explicit_lines
            .iter()
            .map(|(line, meta)| (line, *meta, self.parse_line_templates(line)))
            .collect();
        let explicit_visible: HashSet<&str> = explicit_parsed
            .iter()
            .flat_map(|(_, _, matches)| matches.iter())
            .flat_map(|m| m.required_stat_ids())
            .collect();

        for (_, meta, parsed) in &explicit_parsed {
            let matched =
                self.match_explicit_line(parsed, item.rarity, *meta, &base_tags, &explicit_visible);
            let (line_certain, line_possible) = if let Some(pair) = matched {
                pair
            } else if let Some(tags) = meta.filter(|m| !m.tags.is_empty()).map(|m| &m.tags) {
                let mask = self.mask_for_tags(tags);
                (mask, mask)
            } else {
                (0, 0)
            };
            certain |= line_certain;
            possible |= line_possible;
        }

        (certain, possible)
    }

    fn parse_line_templates<'a>(&'a self, line: &'a str) -> Vec<ParsedTemplateMatch<'a>> {
        let clean = pobr_data::text::strip_display_markup(line);
        let trimmed = clean.trim();
        let (skeleton, exact_captures) = tokenize(trimmed);
        let Some(entries) = self.templates.get(&skeleton) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for entry in entries {
            if exact_captures.len() != entry.slots.len() {
                continue;
            }
            if entry.descriptor.is_some() {
                if let Some(decimals) = bind_decimal_captures(entry, &exact_captures) {
                    out.push(ParsedTemplateMatch {
                        entry,
                        decimals: Some(decimals),
                        floats: None,
                    });
                }
            } else if let Some(floats) = bind_float_captures(entry, &exact_captures) {
                out.push(ParsedTemplateMatch {
                    entry,
                    decimals: None,
                    floats: Some(floats),
                });
            }
        }
        out
    }

    fn match_implicit_line(
        &self,
        parsed: &[ParsedTemplateMatch<'_>],
        base_implicit_indices: &[usize],
        base_tags: &BTreeSet<&str>,
        visible_stats: &HashSet<&str>,
    ) -> Option<(TagMask, TagMask)> {
        if parsed.is_empty() {
            return None;
        }
        // 1. Exact base implicits (strict range, then relaxed for catalysed/modified rolls).
        if !base_implicit_indices.is_empty() {
            for strict in [true, false] {
                let mut masks = Vec::new();
                for m in parsed {
                    for &idx in base_implicit_indices {
                        if self.mod_matches_template(idx, m, strict, None) {
                            masks.push(self.mods[idx].tag_mask);
                        }
                    }
                }
                if !masks.is_empty() {
                    return Some(combine_masks(&masks));
                }
            }
        }
        // 2. Corrupted implicits (dom=1, gen=5), strict then relaxed.
        if let Some(pair) = self.match_pool(
            parsed,
            visible_stats,
            |im| im.domain == DOMAIN_ITEM && im.generation_type == GEN_CORRUPTED,
            |im| spawn_weight_positive(&im.spawn_weights, base_tags),
        ) {
            return Some(pair);
        }
        // 3. Unique / special implicits (dom=1, gen=3).
        if let Some(pair) = self.match_pool(
            parsed,
            visible_stats,
            |im| im.domain == DOMAIN_ITEM && im.generation_type == GEN_UNIQUE,
            |_| true,
        ) {
            return Some(pair);
        }
        // 4. Fallback to general item affixes (some corruptions/synthesised lines reuse affix pools).
        self.match_pool(
            parsed,
            visible_stats,
            |im| {
                matches!(
                    im.domain,
                    DOMAIN_ITEM | DOMAIN_CRAFTED | DOMAIN_ABYSS | DOMAIN_CONQUEROR
                ) && matches!(im.generation_type, GEN_PREFIX | GEN_SUFFIX)
            },
            |im| spawn_weight_positive(&im.spawn_weights, base_tags),
        )
    }

    fn match_explicit_line(
        &self,
        parsed: &[ParsedTemplateMatch<'_>],
        rarity: ItemRarity,
        meta: Option<&ItemModLineMeta>,
        base_tags: &BTreeSet<&str>,
        visible_stats: &HashSet<&str>,
    ) -> Option<(TagMask, TagMask)> {
        if parsed.is_empty() {
            return None;
        }

        // PoE2 Desecrated modifiers (including on Unique items) can roll either
        // an Abyss-domain mod (dom=28) or a normal/unique affix. Check eligible
        // Abyss mods with all companion stats visible first; otherwise fall through.
        if meta.is_some_and(|m| m.desecrated)
            && let Some(pair) = self.match_pool_visible(
                parsed,
                visible_stats,
                |im| {
                    im.domain == DOMAIN_ABYSS
                        && matches!(im.generation_type, GEN_PREFIX | GEN_SUFFIX | GEN_UNIQUE)
                        && spawn_weight_positive(&im.spawn_weights, base_tags)
                },
                |_| true,
            )
        {
            return Some(pair);
        }

        if rarity == ItemRarity::Unique
            && let Some(pair) = self.match_pool(
                parsed,
                visible_stats,
                |im| im.domain == DOMAIN_ITEM && im.generation_type == GEN_UNIQUE,
                |_| true,
            )
        {
            return Some(pair);
        }

        // Crafted / Essence / Forgemark lines can match standard item affixes
        // or zero-spawn-weight essence/crafted mods.
        if meta.is_some_and(|m| m.crafted)
            && let Some(pair) = self.match_pool(
                parsed,
                visible_stats,
                |im| {
                    matches!(
                        im.domain,
                        DOMAIN_ITEM | DOMAIN_CRAFTED | DOMAIN_ABYSS | DOMAIN_CONQUEROR
                    ) && matches!(im.generation_type, GEN_PREFIX | GEN_SUFFIX | GEN_UNIQUE)
                },
                |im| {
                    im.domain == DOMAIN_CRAFTED
                        || (im.domain == DOMAIN_ITEM
                            && matches!(im.generation_type, GEN_PREFIX | GEN_SUFFIX)
                            && spawn_weight_positive(&im.spawn_weights, base_tags))
                },
            )
        {
            return Some(pair);
        }

        // Standard non-unique explicit/fractured lines:
        // Prefer natural positive-spawn-weight affixes (dom=1, gen=1/2) on this base first
        // (both strict and relaxed for summed hybrid / catalysed rolls), then fall back to
        // non-natural equipment pools (Essence, Alloy, Abyss, Conqueror, Crafted).
        if let Some(pair) = self.match_pool(
            parsed,
            visible_stats,
            |im| {
                im.domain == DOMAIN_ITEM
                    && matches!(im.generation_type, GEN_PREFIX | GEN_SUFFIX)
                    && spawn_weight_positive(&im.spawn_weights, base_tags)
            },
            |_| true,
        ) {
            return Some(pair);
        }

        self.match_pool(
            parsed,
            visible_stats,
            |im| {
                matches!(
                    im.domain,
                    DOMAIN_ITEM | DOMAIN_CRAFTED | DOMAIN_ABYSS | DOMAIN_CONQUEROR
                ) && matches!(im.generation_type, GEN_PREFIX | GEN_SUFFIX)
            },
            |im| spawn_weight_positive(&im.spawn_weights, base_tags),
        )
    }

    /// Like [`Self::match_pool`], but only accepts passes where every renderable
    /// companion stat of the candidate mod is visible on the item.
    fn match_pool_visible(
        &self,
        parsed: &[ParsedTemplateMatch<'_>],
        visible_stats: &HashSet<&str>,
        pool_filter: impl Fn(&IndexedMod) -> bool,
        preferred_filter: impl Fn(&IndexedMod) -> bool,
    ) -> Option<(TagMask, TagMask)> {
        self.match_pool_passes(
            parsed,
            visible_stats,
            &[(true, true), (false, true)],
            pool_filter,
            preferred_filter,
        )
    }

    /// Queries candidate mods matching `pool_filter` in descending specificity:
    /// 1. preferred + strict range + all renderable companion stats present on item
    /// 2. all pool + strict range + all renderable companion stats present on item
    /// 3. preferred + relaxed range + all renderable companion stats present on item
    /// 4. all pool + relaxed range + all renderable companion stats present on item
    /// 5. preferred/all + relaxed range without requiring companion stats (fallback for
    ///    unparsed/hidden companion stats on unique/special multi-stat mods).
    fn match_pool(
        &self,
        parsed: &[ParsedTemplateMatch<'_>],
        visible_stats: &HashSet<&str>,
        pool_filter: impl Fn(&IndexedMod) -> bool,
        preferred_filter: impl Fn(&IndexedMod) -> bool,
    ) -> Option<(TagMask, TagMask)> {
        self.match_pool_passes(
            parsed,
            visible_stats,
            &[(true, true), (false, true), (false, false)],
            pool_filter,
            preferred_filter,
        )
    }

    fn match_pool_passes(
        &self,
        parsed: &[ParsedTemplateMatch<'_>],
        visible_stats: &HashSet<&str>,
        passes: &[(bool, bool)],
        pool_filter: impl Fn(&IndexedMod) -> bool,
        preferred_filter: impl Fn(&IndexedMod) -> bool,
    ) -> Option<(TagMask, TagMask)> {
        let candidates_per_match: Vec<(&ParsedTemplateMatch<'_>, Cow<'_, [usize]>)> = parsed
            .iter()
            .filter_map(|m| {
                self.candidate_mods_for_template(m.entry)
                    .map(|candidates| (m, candidates))
            })
            .collect();
        if candidates_per_match.is_empty() {
            return None;
        }
        for &(strict, require_visible) in passes {
            let mut preferred_masks = Vec::new();
            let mut fallback_masks = Vec::new();
            let visible_check = require_visible.then_some(visible_stats);
            for (m, candidates) in &candidates_per_match {
                for &idx in candidates.as_ref() {
                    let im = &self.mods[idx];
                    if !pool_filter(im) {
                        continue;
                    }
                    if !self.mod_matches_template(idx, m, strict, visible_check) {
                        continue;
                    }
                    if preferred_filter(im) {
                        preferred_masks.push(im.tag_mask);
                    } else {
                        fallback_masks.push(im.tag_mask);
                    }
                }
            }
            if !preferred_masks.is_empty() {
                return Some(combine_masks(&preferred_masks));
            }
            if !fallback_masks.is_empty() {
                return Some(combine_masks(&fallback_masks));
            }
        }
        None
    }

    fn candidate_mods_for_template(&self, entry: &TemplateEntry) -> Option<Cow<'_, [usize]>> {
        let mut iter = entry.required_members.iter();
        let first_idx = *iter.next()?;
        let first_list = self.mods_by_stat.get(&entry.stat_ids[first_idx])?;
        let rest_lists: Vec<&Vec<usize>> = iter
            .map(|&m| self.mods_by_stat.get(&entry.stat_ids[m]))
            .collect::<Option<Vec<_>>>()?;
        if rest_lists.is_empty() {
            return Some(Cow::Borrowed(first_list.as_slice()));
        }
        let mut out = Vec::new();
        for &mod_idx in first_list {
            if rest_lists
                .iter()
                .all(|list| list.binary_search(&mod_idx).is_ok())
            {
                out.push(mod_idx);
            }
        }
        (!out.is_empty()).then_some(Cow::Owned(out))
    }

    fn mod_matches_template(
        &self,
        mod_idx: usize,
        m: &ParsedTemplateMatch<'_>,
        strict: bool,
        visible_stats: Option<&HashSet<&str>>,
    ) -> bool {
        let im = &self.mods[mod_idx];
        // Every required member of the matched template branch must exist on the mod.
        for &req in &m.entry.required_members {
            let sid = &m.entry.stat_ids[req];
            if !im.stats.iter().any(|s| s.stat_id == *sid) {
                return false;
            }
        }
        // Every renderable stat on the mod must appear somewhere on the item
        // (filters out multi-stat hybrids whose companion stat isn't on the item).
        if let Some(visible) = visible_stats {
            for stat in &im.stats {
                if self.renderable_stats.contains(&stat.stat_id)
                    && !visible.contains(stat.stat_id.as_str())
                {
                    return false;
                }
            }
        }
        if let Some((descriptor, branch)) = &m.entry.descriptor {
            let Some(decimals) = m.decimals.as_deref() else {
                return false;
            };
            matches_descriptor_branch(&im.stats, m.entry, descriptor, *branch, decimals, strict)
        } else {
            let Some(floats) = m.floats.as_deref() else {
                return false;
            };
            matches_legacy_template(&im.stats, &m.entry.stat_ids, floats, strict)
        }
    }
}

/// Resolves all `"Grants <Affinity>"` lines across `build.jewels` using the
/// build's equipped items and `data.affinity_mod_index`.
pub(crate) fn resolve_build_affinities(build: &Build, data: &BuildData) -> AffinityResolution {
    if data.affinities.is_empty() || build.jewels.is_empty() {
        return AffinityResolution::default();
    }

    // Fast path: collect any affinity grants on socketed jewels before scanning equipment.
    // Pale Sovereign's Demand is `Limited to: 1`: keep all grants on the first
    // Affinity jewel and record subsequent Affinity jewels as duplicates.
    let mut raw_grants: Vec<(usize, String, &AffinityEntryDef)> = Vec::new();
    let mut first_affinity_jewel: Option<usize> = None;
    let mut duplicate_jewels: BTreeSet<usize> = BTreeSet::new();
    for (jewel_index, (_, jewel)) in build.jewels.iter().enumerate() {
        let mut jewel_grants = Vec::new();
        for text in jewel
            .implicit_texts
            .iter()
            .chain(&jewel.modifier_texts)
            .chain(&jewel.enchant_texts)
        {
            if let Some(entry) = parse_affinity_line(text, data) {
                jewel_grants.push((text.clone(), entry));
            }
        }
        if jewel_grants.is_empty() {
            continue;
        }
        if first_affinity_jewel.is_none() {
            first_affinity_jewel = Some(jewel_index);
            for (text, entry) in jewel_grants {
                raw_grants.push((jewel_index, text, entry));
            }
        } else {
            duplicate_jewels.insert(jewel_index);
        }
    }
    if raw_grants.is_empty() {
        return AffinityResolution::default();
    }

    let index = data.affinity_mod_index.get();
    let mut certain_counts = vec![0usize; index.tag_names.len()];
    let mut possible_counts = vec![0usize; index.tag_names.len()];
    let mut ambiguous_slots_by_tag: Vec<Vec<String>> = vec![Vec::new(); index.tag_names.len()];

    for (slot, item) in build.equipped_items() {
        if !is_affinity_equipment_slot(slot) {
            continue;
        }
        let effective =
            super::item::mirror::kalandra_reflected_ring(build, slot, item).unwrap_or(item);
        let base = data.base_item_with_defence_hint(effective);
        let has_defence_hint = effective.rolled_defence.armour.is_some()
            || effective.rolled_defence.evasion.is_some()
            || effective.rolled_defence.energy_shield.is_some();
        let extra_implicits: Vec<&str> = if !has_defence_hint {
            base.and_then(|b| data.alternative_armour_bases.get(&b.name))
                .into_iter()
                .flatten()
                .flat_map(|alt| alt.implicits.iter().map(String::as_str))
                .collect()
        } else {
            Vec::new()
        };
        let (certain_mask, possible_mask) =
            index.evaluate_item_tags_with_extra_implicits(effective, base, &extra_implicits);
        for bit in 0..index.tag_names.len() {
            let flag = 1u64 << bit;
            let has_certain = (certain_mask & flag) != 0;
            let has_possible = (possible_mask & flag) != 0;
            if has_certain {
                certain_counts[bit] += 1;
            }
            if has_possible {
                possible_counts[bit] += 1;
                if !has_certain {
                    ambiguous_slots_by_tag[bit].push(slot.id().to_string());
                }
            }
        }
    }

    let mut tag_counts = BTreeMap::new();
    for (bit, tag) in index.tag_names.iter().enumerate() {
        tag_counts.insert(tag.clone(), (certain_counts[bit], possible_counts[bit]));
    }

    let mut grants = Vec::with_capacity(raw_grants.len());
    for (jewel_index, raw_line, entry) in raw_grants {
        let (certain_count, possible_count, ambiguous_slots) =
            if let Some(&bit) = index.tag_index.get(&entry.tag) {
                (
                    certain_counts[bit],
                    possible_counts[bit],
                    ambiguous_slots_by_tag[bit].clone(),
                )
            } else {
                (0, 0, Vec::new())
            };
        let total_bonuses = entry.bonuses.len();
        let active_count = certain_count.min(total_bonuses);
        let max_possible = possible_count.min(total_bonuses);
        let active_bonuses: Vec<ResolvedAffinityBonus> = entry
            .bonuses
            .iter()
            .take(active_count)
            .enumerate()
            .map(|(i, bonus)| ResolvedAffinityBonus {
                ordinal: i + 1,
                stat_id: bonus.stat_id.clone(),
                value: bonus.value,
                text: bonus_text(bonus).map(str::to_owned),
            })
            .collect();
        grants.push(ResolvedAffinityGrant {
            jewel_index,
            raw_line,
            affinity_id: entry.id.clone(),
            tag: entry.tag.clone(),
            certain_count,
            possible_count,
            total_bonuses,
            active_bonuses,
            ambiguous: active_count < max_possible,
            ambiguous_slots,
        });
    }

    AffinityResolution {
        tag_counts,
        grants,
        duplicate_jewels,
    }
}

struct ParsedTemplateMatch<'a> {
    entry: &'a TemplateEntry,
    decimals: Option<Vec<Option<Decimal>>>,
    floats: Option<Vec<Option<f64>>>,
}

impl<'a> ParsedTemplateMatch<'a> {
    fn required_stat_ids(&self) -> impl Iterator<Item = &'a str> + '_ {
        self.entry
            .required_members
            .iter()
            .map(|&i| self.entry.stat_ids[i].as_str())
    }
}

fn combine_masks(masks: &[TagMask]) -> (TagMask, TagMask) {
    let mut certain = u64::MAX;
    let mut possible = 0u64;
    for &mask in masks {
        certain &= mask;
        possible |= mask;
    }
    if masks.is_empty() {
        (0, 0)
    } else {
        (certain, possible)
    }
}

type MetaMap<'a> = HashMap<ItemModSectionKind, HashMap<&'a str, VecDeque<&'a ItemModLineMeta>>>;

fn build_meta_map(meta: &[ItemModLineMeta]) -> MetaMap<'_> {
    let mut map: MetaMap<'_> = HashMap::new();
    for entry in meta {
        map.entry(entry.section)
            .or_default()
            .entry(entry.text.as_str())
            .or_default()
            .push_back(entry);
    }
    map
}

fn pop_line_meta<'a>(
    meta_map: &mut MetaMap<'a>,
    section: ItemModSectionKind,
    line: &str,
) -> Option<&'a ItemModLineMeta> {
    let section_map = meta_map.get_mut(&section)?;
    if let Some(entry) = section_map.get_mut(line).and_then(VecDeque::pop_front) {
        return Some(entry);
    }
    if line.contains('\n') {
        let mut first = None;
        for part in line.split('\n') {
            if let Some(entry) = section_map.get_mut(part).and_then(VecDeque::pop_front)
                && first.is_none()
            {
                first = Some(entry);
            }
        }
        return first;
    }
    None
}

fn collect_section_lines<'a>(
    texts: &'a [String],
    section: ItemModSectionKind,
    meta_map: &mut MetaMap<'a>,
    crafted_only: bool,
) -> Vec<(String, Option<&'a ItemModLineMeta>)> {
    let joined = pobr_rules::ingest::item::join_known_wrapped_modifiers(texts);
    let mut out = Vec::new();
    for line in joined {
        let meta = pop_line_meta(meta_map, section, line.as_ref());
        if meta.is_some_and(|m| m.rune) {
            continue;
        }
        if crafted_only {
            if !meta.is_some_and(|m| m.crafted) {
                continue;
            }
        } else if section == ItemModSectionKind::Implicit
            && meta.is_some_and(|m| m.enchant && !m.crafted)
        {
            continue;
        }
        out.push((line.into_owned(), meta));
    }
    out
}

fn spawn_weight_positive(weights: &[SpawnWeight], base_tags: &BTreeSet<&str>) -> bool {
    for w in weights {
        if w.tag == "default" || base_tags.contains(w.tag.as_str()) {
            return w.weight > 0;
        }
    }
    false
}

fn condition_allows(c: &StatCondition, value: i64) -> bool {
    c.min.is_none_or(|m| value >= m) && c.max.is_none_or(|m| value <= m) && c.not != Some(value)
}

fn required_branch_members(
    descriptor: &StatDescriptor,
    branch_idx: usize,
    slots: &[Slot],
    lookup_member: Option<usize>,
) -> Vec<usize> {
    if descriptor.member_stats.len() == 1 {
        return vec![0];
    }
    let branch = &descriptor.branches[branch_idx];
    let mut referenced = vec![false; descriptor.member_stats.len()];
    for slot in slots {
        if let Slot::Value { index, .. } = slot
            && *index < referenced.len()
        {
            referenced[*index] = true;
        }
    }
    if let Some(m) = lookup_member
        && m < referenced.len()
    {
        referenced[m] = true;
    }
    let mut req = Vec::new();
    for (i, cond) in branch.conditions.iter().enumerate() {
        if referenced[i] || !condition_allows(cond, 0) {
            req.push(i);
        }
    }
    if req.is_empty() {
        req.push(0);
    }
    req
}

fn valid_descriptor(d: &StatDescriptor) -> bool {
    !d.member_stats.is_empty()
        && d.member_stats.iter().collect::<BTreeSet<_>>().len() == d.member_stats.len()
        && !d.branches.is_empty()
        && d.branches.iter().all(|b| {
            b.conditions.len() == d.member_stats.len()
                && b.formats.len() == d.member_stats.len()
                && (b.lookups.is_empty() || b.lookups.len() == d.member_stats.len())
                && b.lookups.iter().filter(|l| l.is_some()).count() <= 1
                && b.lookups
                    .iter()
                    .zip(&b.formats)
                    .all(|(l, f)| l.is_none() || *f == Default::default())
                && b.conditions
                    .iter()
                    .all(|c| c.min.zip(c.max).is_none_or(|(a, b)| a <= b))
                && b.formats.iter().all(|f| {
                    f.multiplier != 0 && f.divisor > 0 && f.precision.is_none_or(|p| p <= 12)
                })
        })
}

// --- Exact decimal & CSD branch interval matching (mirroring `pobr-item/src/tier/branches.rs`) ---

type Range = (i64, i64);
type BoxRanges = Vec<Range>;

#[derive(Clone, Copy, Debug)]
struct Decimal(i128, i128);

impl Decimal {
    fn parse(text: &str) -> Option<Self> {
        let (text, exp) = text
            .split_once(['e', 'E'])
            .map_or(Some((text, 0)), |(a, b)| Some((a, b.parse::<i32>().ok()?)))?;
        let negative = text.starts_with('-');
        let text = text.trim_start_matches(['+', '-']);
        let (whole, frac) = text.split_once('.').unwrap_or((text, ""));
        if whole.is_empty()
            || !whole
                .bytes()
                .chain(frac.bytes())
                .all(|c| c.is_ascii_digit())
        {
            return None;
        }
        let digits = format!("{whole}{frac}").parse::<i128>().ok()?;
        let power = i32::try_from(frac.len()).ok()?.checked_sub(exp)?;
        let (num, den) = if power >= 0 {
            (digits, 10i128.checked_pow(power as u32)?)
        } else {
            (
                digits.checked_mul(10i128.checked_pow(power.unsigned_abs())?)?,
                1,
            )
        };
        Some(Self(if negative { num.checked_neg()? } else { num }, den))
    }

    fn cmp(self, other: Self) -> Option<Ordering> {
        Some(
            self.0
                .checked_mul(other.1)?
                .cmp(&other.0.checked_mul(self.1)?),
        )
    }
}

fn image_range(format: &StatValueFormat, capture: Decimal, range: Range) -> Option<Range> {
    let compare = |raw: i64| -> Option<Ordering> {
        let order = Decimal::parse(&format.display(raw, false)?)?.cmp(capture)?;
        Some(if format.multiplier < 0 {
            order.reverse()
        } else {
            order
        })
    };
    let lower = |strict: bool| -> Option<i128> {
        let mut lo = i128::from(range.0);
        let mut hi = i128::from(range.1) + 1;
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            let order = compare(i64::try_from(mid).ok()?)?;
            if order == Ordering::Less || (strict && order == Ordering::Equal) {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        Some(lo)
    };
    let lo = lower(false)?;
    let hi = lower(true)?.checked_sub(1)?;
    if lo > hi || lo > i128::from(range.1) {
        return None;
    }
    Some((i64::try_from(lo).ok()?, i64::try_from(hi).ok()?))
}

fn intersect(a: Range, b: Range) -> Option<Range> {
    let out = (a.0.max(b.0), a.1.min(b.1));
    (out.0 <= out.1).then_some(out)
}

fn condition_ranges(c: &StatCondition, range: Range) -> Vec<Range> {
    let Some((lo, hi)) = intersect(
        range,
        (c.min.unwrap_or(i64::MIN), c.max.unwrap_or(i64::MAX)),
    ) else {
        return vec![];
    };
    match c.not {
        Some(n) if lo <= n && n <= hi => {
            let mut out = Vec::new();
            if lo < n {
                out.push((lo, n - 1));
            }
            if n < hi {
                out.push((n + 1, hi));
            }
            out
        }
        _ => vec![(lo, hi)],
    }
}

fn product(ranges: &[Vec<Range>]) -> Option<Vec<BoxRanges>> {
    let mut boxes = vec![vec![]];
    for choices in ranges {
        let mut next = Vec::new();
        for b in boxes {
            for &r in choices {
                let mut b = b.clone();
                b.push(r);
                next.push(b);
                if next.len() > MAX_BOXES {
                    return None;
                }
            }
        }
        boxes = next;
    }
    Some(boxes)
}

fn subtract(mut b: BoxRanges, cut: &[Range]) -> Vec<BoxRanges> {
    let Some(overlap) = b
        .iter()
        .zip(cut)
        .map(|(&a, &c)| intersect(a, c))
        .collect::<Option<Vec<_>>>()
    else {
        return vec![b];
    };
    let mut out = Vec::new();
    for (i, &(lo, hi)) in overlap.iter().enumerate() {
        if b[i].0 < lo {
            let mut piece = b.clone();
            piece[i].1 = lo - 1;
            out.push(piece);
            b[i].0 = lo;
        }
        if hi < b[i].1 {
            let mut piece = b.clone();
            piece[i].0 = hi + 1;
            out.push(piece);
            b[i].1 = hi;
        }
    }
    out
}

fn matches_descriptor_branch(
    stats: &[ModStat],
    entry: &TemplateEntry,
    d: &StatDescriptor,
    branch: usize,
    values: &[Option<Decimal>],
    strict: bool,
) -> bool {
    matches_descriptor_branch_inner(stats, entry, d, branch, values, strict).unwrap_or(false)
}

fn matches_descriptor_branch_inner(
    stats: &[ModStat],
    entry: &TemplateEntry,
    d: &StatDescriptor,
    branch: usize,
    values: &[Option<Decimal>],
    strict: bool,
) -> Option<bool> {
    let current = d.branches.get(branch)?;
    let mut ranges = Vec::new();
    for (i, id) in d.member_stats.iter().enumerate() {
        let stat_range = if let Some(stat) = stats.iter().find(|s| s.stat_id == *id) {
            if stat.min > stat.max {
                return Some(false);
            }
            (stat.min, stat.max)
        } else if !entry.required_members.contains(&i) {
            // Unreferenced optional stat defaults to 0 when absent from the ModDef.
            (0, 0)
        } else {
            return Some(false);
        };

        let range = if let Some((member, key)) = entry.lookup_key {
            if member == i {
                intersect(stat_range, (key, key))?
            } else {
                stat_range
            }
        } else {
            stat_range
        };

        let mut parts = Vec::new();
        for cond_range in condition_ranges(&current.conditions[i], range) {
            if let Some(value) = values[i] {
                if strict {
                    if let Some(img) = image_range(&current.formats[i], value, cond_range) {
                        parts.push(img);
                    }
                } else {
                    // Relaxed check (for summed hybrid / catalysed rolls): verify the mod's
                    // raw range overlaps this branch's condition AND the captured value can
                    // be produced by some raw integer in this branch's condition range.
                    let wide = (
                        current.conditions[i]
                            .min
                            .unwrap_or(-1_000_000)
                            .max(-1_000_000),
                        current.conditions[i]
                            .max
                            .unwrap_or(1_000_000)
                            .min(1_000_000),
                    );
                    if wide.0 <= wide.1 && image_range(&current.formats[i], value, wide).is_some() {
                        parts.push(cond_range);
                    }
                }
            } else {
                parts.push(cond_range);
            }
        }
        if parts.is_empty() {
            return Some(false);
        }
        ranges.push(parts);
    }

    if !strict {
        return Some(true);
    }

    let mut boxes = product(&ranges)?;
    for earlier in d.branches.iter().take(branch) {
        let cuts = product(
            &earlier
                .conditions
                .iter()
                .map(|c| condition_ranges(c, (i64::MIN, i64::MAX)))
                .collect::<Vec<_>>(),
        )?;
        for cut in cuts {
            boxes = boxes.into_iter().flat_map(|b| subtract(b, &cut)).collect();
            if boxes.len() > MAX_BOXES {
                return None;
            }
            if boxes.is_empty() {
                return Some(false);
            }
        }
    }
    Some(!boxes.is_empty())
}

fn matches_legacy_template(
    stats: &[ModStat],
    stat_ids: &[String],
    values: &[Option<f64>],
    strict: bool,
) -> bool {
    for (k, id) in stat_ids.iter().enumerate() {
        let Some(stat) = stats.iter().find(|s| s.stat_id == *id) else {
            return false;
        };
        let Some(Some(v)) = values.get(k) else {
            continue;
        };
        if strict {
            let (min, max) = (stat.min as f64, stat.max as f64);
            let hit = (*v >= min && *v <= max) || (-*v >= min && -*v <= max);
            if !hit {
                return false;
            }
        }
    }
    true
}

fn bind_decimal_captures(entry: &TemplateEntry, captures: &[&str]) -> Option<Vec<Option<Decimal>>> {
    let mut values = vec![None; entry.stat_ids.len()];
    for (capture, slot) in captures.iter().zip(&entry.slots) {
        match slot {
            Slot::Literal(v) => {
                let capture = Decimal::parse(capture)?;
                if capture.cmp(Decimal::parse(&v.to_string())?)? != Ordering::Equal {
                    return None;
                }
            }
            Slot::Value { index, negated } => {
                let mut capture = Decimal::parse(capture)?;
                if *negated {
                    capture = Decimal(capture.0.checked_neg()?, capture.1);
                }
                let slot = values.get_mut(*index)?;
                if slot.is_some_and(|prev: Decimal| prev.cmp(capture) != Some(Ordering::Equal)) {
                    return None;
                }
                *slot = Some(capture);
            }
        }
    }
    Some(values)
}

fn bind_float_captures(entry: &TemplateEntry, captures: &[&str]) -> Option<Vec<Option<f64>>> {
    let mut values: Vec<Option<f64>> = vec![None; entry.stat_ids.len()];
    for (capture, slot) in captures.iter().zip(&entry.slots) {
        let cap: f64 = capture.parse().ok()?;
        match slot {
            Slot::Literal(v) => {
                if (cap - v).abs() > 1e-9 {
                    return None;
                }
            }
            Slot::Value { index, negated } => {
                let cap = if *negated { -cap } else { cap };
                match values.get(*index) {
                    Some(None) => values[*index] = Some(cap),
                    Some(Some(prev)) if (prev - cap).abs() < 1e-9 => {}
                    _ => return None,
                }
            }
        }
    }
    Some(values)
}

fn literal_template(template: &str, index: usize, literal: &str) -> Option<String> {
    if literal.trim().is_empty() || literal.contains(['{', '}']) {
        return None;
    }
    let mut rest = template;
    let mut out = String::new();
    while let Some((before, after)) = rest.split_once('{') {
        let (token, tail) = after.split_once('}')?;
        let (key, format) = token.split_once(':').unwrap_or((token, ""));
        let key = key.parse::<usize>().ok()?;
        out.push_str(before);
        if key == index {
            if !format.is_empty() {
                return None;
            }
            out.push_str(literal);
        } else {
            out.push('{');
            out.push_str(token);
            out.push('}');
        }
        rest = tail;
    }
    out.push_str(rest);
    Some(out)
}

fn skeletonize(text: &str) -> (String, Vec<f64>) {
    let (skeleton, tokens) = tokenize(text);
    (
        skeleton,
        tokens.into_iter().filter_map(|s| s.parse().ok()).collect(),
    )
}

fn tokenize(text: &str) -> (String, Vec<&str>) {
    let mut skeleton = String::with_capacity(text.len());
    let mut captures = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        let signed = (c == b'+' || c == b'-') && bytes.get(i + 1).is_some_and(u8::is_ascii_digit);
        if c.is_ascii_digit() || signed {
            let start = i;
            if signed {
                i += 1;
            }
            while bytes.get(i).is_some_and(u8::is_ascii_digit) {
                i += 1;
            }
            if bytes.get(i) == Some(&b'.') && bytes.get(i + 1).is_some_and(u8::is_ascii_digit) {
                i += 1;
                while bytes.get(i).is_some_and(u8::is_ascii_digit) {
                    i += 1;
                }
            }
            if text[start..i].parse::<f64>().is_ok() {
                captures.push(&text[start..i]);
                skeleton.push('#');
                continue;
            }
            skeleton.push_str(&text[start..i]);
            continue;
        }
        let ch_len = utf8_len(c);
        skeleton.push_str(&text[i..i + ch_len]);
        i += ch_len;
    }
    (skeleton, captures)
}

fn utf8_len(first_byte: u8) -> usize {
    match first_byte {
        b if b >= 0xF0 => 4,
        b if b >= 0xE0 => 3,
        b if b >= 0xC0 => 2,
        _ => 1,
    }
}

fn single_template_slots(template: &str) -> Option<(String, Vec<Slot>)> {
    let (skeleton, values) = skeletonize(template);
    let mut slots = Vec::with_capacity(values.len());
    let mut has_value_slot = false;
    for v in values {
        if (v - 1.0).abs() < f64::EPSILON {
            slots.push(Slot::Value {
                index: 0,
                negated: false,
            });
            has_value_slot = true;
        } else {
            slots.push(Slot::Literal(v));
        }
    }
    if !slots.is_empty() && !has_value_slot {
        return None;
    }
    Some((skeleton, slots))
}

fn compound_template_slots(template: &str) -> Option<(String, Vec<Slot>)> {
    let mut rendered = String::with_capacity(template.len());
    let mut placeholder_order: Vec<(usize, bool)> = Vec::new();
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        let close = rest[open..].find('}')? + open;
        let inner = &rest[open + 1..close];
        let key = inner.split(':').next().unwrap_or(inner);
        let k: usize = key.parse().ok()?;
        let text = &rest[..open];
        let (prefix, negated) = if let Some(stripped) = text.strip_suffix('-') {
            (stripped, true)
        } else if let Some(stripped) = text.strip_suffix('+') {
            (stripped, false)
        } else {
            (text, false)
        };
        rendered.push_str(prefix);
        rendered.push('\u{1}');
        placeholder_order.push((k, negated));
        rest = &rest[close + 1..];
    }
    rendered.push_str(rest);

    let mut slots = Vec::new();
    let mut ph = placeholder_order.into_iter();
    let mut skeleton = String::with_capacity(rendered.len());
    for piece in split_keep_sentinel(&rendered) {
        match piece {
            Piece::Sentinel => {
                let (index, negated) = ph.next()?;
                slots.push(Slot::Value { index, negated });
                skeleton.push('#');
            }
            Piece::Text(t) => {
                let (skel, values) = skeletonize(t);
                skeleton.push_str(&skel);
                slots.extend(values.into_iter().map(Slot::Literal));
            }
        }
    }
    Some((skeleton, slots))
}

enum Piece<'a> {
    Sentinel,
    Text(&'a str),
}

fn split_keep_sentinel(s: &str) -> impl Iterator<Item = Piece<'_>> {
    s.split_inclusive('\u{1}').flat_map(|chunk| {
        if let Some(text) = chunk.strip_suffix('\u{1}') {
            vec![Piece::Text(text), Piece::Sentinel]
        } else {
            vec![Piece::Text(chunk)]
        }
    })
}
