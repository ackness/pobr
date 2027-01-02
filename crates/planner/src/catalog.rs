//! Offline read-only catalog queries and skill level progression over `GamePack` + `LocalePack`.

use std::collections::{BTreeMap, BTreeSet};

use pobr_core::pack::SkillStatSetRecord;
use pobr_core::pack_domains::UnlockConstraint;
use pobr_core::{GamePack, LocalePack, SlotKind};
use serde::{Deserialize, Serialize};

const DEFAULT_LIMIT: usize = 20;
const MAX_LIMIT: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CatalogKind {
    Skills,
    Supports,
    Passives,
    Bases,
    Monsters,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CatalogQuery {
    pub kind: Option<CatalogKind>,
    pub query: String,
    pub tags: Vec<String>,
    pub slot: Option<SlotKind>,
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CatalogItemDetail {
    Monster,
    Skill {
        #[serde(skip_serializing_if = "Option::is_none")]
        base_id: Option<String>,
        /// Native capture skill for a transformed gem, even when it has no active cost.
        #[serde(skip_serializing_if = "Option::is_none")]
        base_skill_effect: Option<String>,
        #[serde(default, skip_serializing_if = "is_zero")]
        colour: u8,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        allowed: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        gem_families: Vec<String>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        is_lineage: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        uncraftable_gem: bool,
    },
    Passive {
        graph_id: u32,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        stats: Vec<(String, i32)>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        unlock_constraint: Option<UnlockConstraint>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        is_blighted: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        is_free: bool,
        #[serde(default, skip_serializing_if = "is_zero")]
        granted_passive_points: i16,
        #[serde(default, skip_serializing_if = "is_zero")]
        weapon_passive_points: i16,
    },
    Base {
        drop_level: u16,
        #[serde(skip_serializing_if = "Option::is_none")]
        weapon_dps: Option<(i32, i32, i32, i32)>,
        #[serde(skip_serializing_if = "Option::is_none")]
        armour: Option<(i32, i32, i32, i32)>,
        #[serde(default, skip_serializing_if = "is_zero")]
        max_sockets: u8,
        #[serde(default, skip_serializing_if = "is_zero")]
        req_str: u16,
        #[serde(default, skip_serializing_if = "is_zero")]
        req_dex: u16,
        #[serde(default, skip_serializing_if = "is_zero")]
        req_int: u16,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        granted_skills: Vec<String>,
    },
}

fn is_zero<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CatalogItem {
    pub id: String,
    pub name: String,
    pub kind: CatalogKind,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    pub detail: CatalogItemDetail,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CatalogPage {
    pub kind: CatalogKind,
    pub total: usize,
    pub items: Vec<CatalogItem>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SkillLevelSummary {
    pub level: u16,
    pub base_mana_cost: i32,
    pub cost_multiplier: i32,
    pub reservation_multiplier: i32,
    pub spirit_reservation: i32,
    pub cast_time_ms: u32,
    pub attack_time_ms: i32,
    /// Normalized attack speed multiplier percentage (e.g. raw +20 -> 120, -20 -> 80, 0 -> 100).
    pub attack_speed_multiplier_pct: i32,
    pub cooldown_ms: i32,
    pub stored_uses: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attack_multiplier: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attack_crit_chance_pct: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spell_crit_chance_pct: Option<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub other_costs: Vec<(String, i32)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub level_stats: Vec<(String, i32)>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SkillDetailReport {
    pub effect_id: String,
    pub set_index: u8,
    pub available_sets: Vec<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_id: Option<String>,
    pub name: String,
    pub is_support: bool,
    pub support_colour: u8,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gem_families: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_lineage: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub uncraftable_gem: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gem_tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skill_types: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub allowed_skill_types: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub excluded_skill_types: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub added_skill_types: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub constant_stats: Vec<(String, f64)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub quality_stats: Vec<(String, i32)>,
    pub levels: Vec<SkillLevelSummary>,
}

pub(crate) struct SkillNameIndex<'a> {
    active_by_effect: BTreeMap<&'a str, &'a str>,
    gem_base_by_effect: BTreeMap<&'a str, &'a str>,
}

impl<'a> SkillNameIndex<'a> {
    pub fn build(pack: &'a GamePack) -> Self {
        let mut active_by_effect = BTreeMap::new();
        let mut gem_base_by_effect = BTreeMap::new();
        for (key, effect_id) in &pack.gem_effects {
            if key.starts_with("Metadata/Items/Gem") {
                gem_base_by_effect
                    .entry(effect_id.as_str())
                    .or_insert(key.as_str());
            } else {
                active_by_effect
                    .entry(effect_id.as_str())
                    .or_insert(key.as_str());
            }
        }
        Self {
            active_by_effect,
            gem_base_by_effect,
        }
    }

    pub fn active_id(&self, effect_id: &str) -> Option<&'a str> {
        self.active_by_effect.get(effect_id).copied()
    }

    pub fn base_id(&self, effect_id: &str) -> Option<&'a str> {
        self.gem_base_by_effect.get(effect_id).copied()
    }

    pub fn name(&self, pack: &GamePack, locale: Option<&LocalePack>, effect_id: &str) -> String {
        if let Some(active_id) = self.active_id(effect_id)
            && let Some(loc) = locale
            && let Some(name) = loc.active_skills.get(active_id)
            && !name.is_empty()
        {
            return name.clone();
        }
        if let Some(base_id) = self.base_id(effect_id) {
            if let Some(loc) = locale
                && let Some(name) = loc.base_items.get(base_id)
                && !name.is_empty()
            {
                return name.clone();
            }
            if let Some(base) = pack.base_item(base_id)
                && !base.name.is_empty()
            {
                return base.name.clone();
            }
        }
        effect_id.to_owned()
    }
}

pub fn resolve_skill_name(pack: &GamePack, locale: Option<&LocalePack>, effect_id: &str) -> String {
    SkillNameIndex::build(pack).name(pack, locale, effect_id)
}

fn matches_tokens(haystack: &str, tokens: &[String]) -> bool {
    let low = haystack.to_lowercase();
    tokens.iter().all(|tok| low.contains(tok))
}

fn matches_tags(item_tags: &[String], required: &[String]) -> bool {
    required
        .iter()
        .all(|req| item_tags.iter().any(|tag| tag.to_lowercase().contains(req)))
}

fn query_tokens(query: &str) -> Vec<String> {
    query
        .split_whitespace()
        .map(str::to_lowercase)
        .filter(|s| !s.is_empty())
        .collect()
}

fn tag_filters(tags: &[String]) -> Vec<String> {
    tags.iter()
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .collect()
}

fn skill_tags(set: &SkillStatSetRecord) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for tag in set.gem_tags.iter().chain(&set.skill_types) {
        if seen.insert(tag.to_ascii_lowercase()) {
            out.push(tag.clone());
        }
    }
    out
}

fn search_skills(
    pack: &GamePack,
    locale: Option<&LocalePack>,
    kind: CatalogKind,
    tokens: &[String],
    required_tags: &[String],
) -> Vec<CatalogItem> {
    let want_support = kind == CatalogKind::Supports;
    let names = SkillNameIndex::build(pack);
    let mut matched = Vec::new();
    for set in pack
        .skill_sets
        .iter()
        .filter(|s| s.is_primary && s.is_support == want_support)
    {
        let name = names.name(pack, locale, &set.effect_id);
        if name.starts_with("[DNT") {
            continue;
        }
        let tags = skill_tags(set);
        if !matches_tags(&tags, required_tags) {
            continue;
        }
        let blob = format!("{} {} {}", set.effect_id, name, tags.join(" "));
        if !matches_tokens(&blob, tokens) {
            continue;
        }
        matched.push(CatalogItem {
            id: set.effect_id.clone(),
            name,
            kind,
            tags,
            detail: CatalogItemDetail::Skill {
                base_id: names.base_id(&set.effect_id).map(str::to_owned),
                base_skill_effect: pack.base_skill_effects.get(&set.effect_id).cloned(),
                colour: set.support_colour,
                allowed: set.allowed_skill_types.clone(),
                gem_families: set.gem_families.clone(),
                is_lineage: set.is_lineage,
                uncraftable_gem: set.uncraftable_gem,
            },
        });
    }
    if let [key] = tokens
        && let Some(index) = matched.iter().position(|m| m.id.eq_ignore_ascii_case(key))
    {
        matched[..=index].rotate_right(1);
    }
    matched
}

fn search_passives(
    pack: &GamePack,
    locale: Option<&LocalePack>,
    tokens: &[String],
    required_tags: &[String],
) -> Vec<CatalogItem> {
    let positioned = pack.passives.iter().any(|n| n.pos.is_some());
    let mut matched = Vec::new();
    for node in &pack.passives {
        if (positioned && node.pos.is_none())
            || node.id.starts_with("QuestFlagRewardPassive")
            || node.name.trim().is_empty()
            || node.name.starts_with("[DNT")
            || pobr_core::is_class_start_passive(node)
            || pobr_core::is_decorative_mastery_passive(node)
        {
            continue;
        }
        let kind_tag = if node.is_keystone {
            "keystone"
        } else if node.is_notable {
            "notable"
        } else if node.is_jewel_socket {
            "jewel_socket"
        } else {
            "small"
        };
        let mut tags = vec![kind_tag.to_owned()];
        if let Some(asc) = &node.ascendancy {
            tags.push("ascendancy".into());
            tags.push(asc.clone());
        }
        if node.is_blighted {
            tags.push("anoint_only".into());
        }
        if node.is_free {
            tags.push("free".into());
        }
        if !matches_tags(&tags, required_tags) {
            continue;
        }
        let name = locale
            .map_or(node.name.as_str(), |l| {
                l.display_passive(&node.id, &node.name)
            })
            .to_owned();
        let stat_keys: Vec<_> = node.stats.iter().map(|(k, _)| k.as_str()).collect();
        let blob = format!(
            "{} {} {} {} {}",
            node.graph_id,
            node.id,
            node.name,
            name,
            stat_keys.join(" ")
        );
        if !matches_tokens(&blob, tokens) {
            continue;
        }
        matched.push(CatalogItem {
            id: node.graph_id.to_string(),
            name,
            kind: CatalogKind::Passives,
            tags,
            detail: CatalogItemDetail::Passive {
                graph_id: node.graph_id,
                stats: node.stats.clone(),
                unlock_constraint: node.unlock_constraint.clone(),
                is_blighted: node.is_blighted,
                is_free: node.is_free,
                granted_passive_points: node.granted_passive_points,
                weapon_passive_points: node.weapon_passive_points,
            },
        });
    }
    matched
}

fn search_bases(
    pack: &GamePack,
    locale: Option<&LocalePack>,
    slot: Option<SlotKind>,
    tokens: &[String],
    required_tags: &[String],
) -> Vec<CatalogItem> {
    let mut matched = Vec::new();
    for base in &pack.base_items {
        if base.hidden || base.name.trim().is_empty() || base.name.starts_with("[DNT") {
            continue;
        }
        if let Some(slot) = slot
            && !pobr_core::base_fits_slot(slot, base)
        {
            continue;
        }
        let mut tags = Vec::new();
        if base.weapon.is_some() {
            tags.push("weapon".into());
        }
        if base.armour.is_some() {
            tags.push("armour".into());
        }
        if base.flask.is_some() {
            tags.push("flask".into());
        }
        if !matches_tags(&tags, required_tags) {
            continue;
        }
        let name = locale
            .map_or(base.name.as_str(), |l| {
                l.display_base_item(&base.id, &base.name)
            })
            .to_owned();
        let blob = format!("{} {} {}", base.id, base.name, name);
        if !matches_tokens(&blob, tokens) {
            continue;
        }
        matched.push(CatalogItem {
            id: base.id.clone(),
            name,
            kind: CatalogKind::Bases,
            tags,
            detail: CatalogItemDetail::Base {
                drop_level: base.drop_level,
                weapon_dps: base
                    .weapon
                    .map(|w| (w.damage_min, w.damage_max, w.speed_ms, w.crit_chance)),
                armour: base
                    .armour
                    .map(|a| (a.armour, a.evasion, a.energy_shield, a.block)),
                max_sockets: base.max_sockets,
                req_str: base.req_str,
                req_dex: base.req_dex,
                req_int: base.req_int,
                granted_skills: base.granted_skills.clone(),
            },
        });
    }
    matched
}

// Native identities include many monsters without a modeled combat action.
// A matching identity alone says nothing about whether it can be captured.
fn search_monsters(pack: &GamePack, tokens: &[String], tags: &[String]) -> Vec<CatalogItem> {
    if !tags.is_empty() {
        return Vec::new();
    }
    let mut matched: Vec<_> = pack
        .monster_varieties
        .iter()
        .filter(|m| matches_tokens(&format!("{} {}", m.id, m.name), tokens))
        .map(|m| CatalogItem {
            id: m.id.clone(),
            name: m.name.clone(),
            kind: CatalogKind::Monsters,
            tags: vec![],
            detail: CatalogItemDetail::Monster,
        })
        .collect();
    // Prefer exact names and pasted IDs over incidental matches in a path.
    let key = tokens.join(" ");
    matched.sort_by_key(|m| {
        (
            !m.id.eq_ignore_ascii_case(&key),
            !m.name.eq_ignore_ascii_case(&key),
        )
    });
    matched
}

pub fn search_catalog(
    pack: &GamePack,
    locale: Option<&LocalePack>,
    kind: CatalogKind,
    req: &CatalogQuery,
) -> CatalogPage {
    let tokens = query_tokens(&req.query);
    let required_tags = tag_filters(&req.tags);
    let limit = req.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);

    let mut matched = match kind {
        CatalogKind::Skills | CatalogKind::Supports => {
            search_skills(pack, locale, kind, &tokens, &required_tags)
        }
        CatalogKind::Monsters => search_monsters(pack, &tokens, &required_tags),
        CatalogKind::Passives => search_passives(pack, locale, &tokens, &required_tags),
        CatalogKind::Bases => search_bases(pack, locale, req.slot, &tokens, &required_tags),
    };

    let total = matched.len();
    matched.truncate(limit);
    CatalogPage {
        kind,
        total,
        items: matched,
    }
}

pub fn skill_detail(
    pack: &GamePack,
    locale: Option<&LocalePack>,
    effect_or_gem_id: &str,
    set_index: u8,
    requested_levels: &[u16],
) -> Result<SkillDetailReport, String> {
    let effect_id = if pack.primary_skill_set(effect_or_gem_id).is_some() {
        effect_or_gem_id
    } else if let Some(mapped) = pack.gem_effects.get(effect_or_gem_id) {
        mapped.as_str()
    } else {
        return Err(format!("unknown skill `{effect_or_gem_id}`"));
    };

    let set = pack
        .skill_set(effect_id, set_index)
        .or_else(|| {
            (set_index == 0)
                .then(|| pack.primary_skill_set(effect_id))
                .flatten()
        })
        .ok_or_else(|| format!("unknown skill set `{effect_id}` index {set_index}"))?;

    let mut available_sets: Vec<u8> = pack
        .skill_sets
        .iter()
        .filter(|s| s.effect_id == effect_id)
        .map(|s| s.set_index)
        .collect();
    available_sets.sort_unstable();
    available_sets.dedup();

    let names = SkillNameIndex::build(pack);
    let rows = pack.skill_level_slice(effect_id, set.set_index);
    let wanted: BTreeSet<u16> = requested_levels.iter().copied().collect();
    let levels = rows
        .iter()
        .filter(|row| wanted.is_empty() || wanted.contains(&row.level))
        .map(|row| SkillLevelSummary {
            level: row.level,
            base_mana_cost: row.base_mana_cost,
            cost_multiplier: row.cost_multiplier,
            reservation_multiplier: row.reservation_multiplier,
            // The unbound template is not the price of a captured monster.
            spirit_reservation: if pack.base_skill_effects.contains_key(effect_id) {
                0
            } else {
                row.spirit_reservation
            },
            cast_time_ms: row.cast_time_ms,
            attack_time_ms: row.attack_time_ms,
            attack_speed_multiplier_pct: (100 + row.attack_speed_multiplier).max(0),
            cooldown_ms: row.cooldown_ms,
            stored_uses: row.stored_uses,
            attack_multiplier: row.attack_multiplier(),
            attack_crit_chance_pct: row
                .attack_crit_chance
                .filter(|&v| v != 0)
                .map(|v| f64::from(v) / 100.),
            spell_crit_chance_pct: (row.spell_crit_chance.is_some()
                || (row.set_index > 0
                    && pack
                        .find_skill_level(&row.effect_id, 0, row.level)
                        .and_then(|base| base.spell_crit_chance)
                        .is_some()))
            .then(|| row.spell_crit_pct(pack)),
            other_costs: row.other_costs.clone(),
            level_stats: row.level_stats.clone(),
        })
        .collect();

    Ok(SkillDetailReport {
        effect_id: effect_id.to_owned(),
        set_index: set.set_index,
        available_sets,
        active_id: names.active_id(effect_id).map(str::to_owned),
        base_id: names.base_id(effect_id).map(str::to_owned),
        name: names.name(pack, locale, effect_id),
        is_support: set.is_support,
        support_colour: set.support_colour,
        gem_families: set.gem_families.clone(),
        is_lineage: set.is_lineage,
        uncraftable_gem: set.uncraftable_gem,
        gem_tags: set.gem_tags.clone(),
        skill_types: set.skill_types.clone(),
        allowed_skill_types: set.allowed_skill_types.clone(),
        excluded_skill_types: set.excluded_skill_types.clone(),
        added_skill_types: set.added_skill_types.clone(),
        constant_stats: set.constant_stats.clone(),
        quality_stats: set.quality_stats.clone(),
        levels,
    })
}
