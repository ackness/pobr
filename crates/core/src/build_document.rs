//! Active stage shared by PoB2, WeGame and Build Planner exchange.
mod reservations;
mod skills;

use crate::build_code::{SLOTS, base_matches_pat};
use crate::{BuildSpec, ConditionKey as C, GamePack, LocalePack, SlotKind};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt::Write as _;

// Character integer IDs from the official passive tree, independent of display order.
pub(crate) const CLASSES: &[&str] = &[
    "Marauder",
    "Witch",
    "Ranger",
    "Duelist",
    "Shadow",
    "Templar",
    "Warrior",
    "Sorceress",
    "Huntress",
    "Mercenary",
    "Monk",
    "Druid",
];

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct BuildDocument {
    pub build: BuildSpec,
    #[serde(default)]
    pub meta: BuildMeta,
}

/// Original equipment selection and the set used to project the current skill.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
pub struct WeaponSetSelection {
    pub saved: u8,
    pub effective: u8,
}

impl WeaponSetSelection {
    pub(crate) fn valid(self) -> bool {
        (1..=3).contains(&self.saved) && (1..=3).contains(&self.effective)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct BuildMeta {
    pub name: String,
    pub ascendancy_name: String,
    pub notes: String,
    /// PoB slot name (including "Jewel <node>") and the original item text.
    pub items: Vec<(String, String)>,
    /// Original PoB item IDs keep vault entries and packet ownership stable across edits.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub vault_items: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub slot_item_ids: BTreeMap<String, String>,
    pub has_native_inputs: bool,
    pub skill_groups: Vec<SkillGroup>,
    pub main_socket_group: usize,
    pub active_weapon_set: u8,
    pub weapon_set_nodes: [Vec<u32>; 3],
    pub planner_source: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillGroup {
    pub id: String,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slot: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    pub enabled: bool,
    #[serde(default)]
    pub include_in_full_dps: bool,
    pub main_active_skill: usize,
    pub sets: Option<[bool; 3]>,
    pub gems: Vec<Gem>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Gem {
    pub skill_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gem_id: Option<String>,
    pub name_spec: String,
    pub level: u16,
    pub quality: u16,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub corrupted: bool,
    pub enabled: bool,
    pub stat_set_index: u8,
    pub is_support: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skill_minion: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pob_minion_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skill_minion_skill: Option<u8>,
    /// Explicit number of reserved minions for MultipleReservation gems.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<u16>,
}

impl Gem {
    pub(crate) fn new(id: &str, level: u16, quality: u16, is_support: bool) -> Self {
        Self {
            skill_id: id.into(),
            gem_id: None,
            name_spec: String::new(),
            level,
            quality,
            corrupted: false,
            enabled: true,
            stat_set_index: 0,
            is_support,
            skill_minion: None,
            pob_minion_key: None,
            skill_minion_skill: None,
            count: None,
        }
    }

    pub(crate) fn resolve(&mut self, pack: &GamePack) {
        if !self.gem_id.as_ref().is_some_and(|id| {
            id.starts_with("Metadata/Items/Gem") && pack.gem_effects.get(id) == Some(&self.skill_id)
        }) {
            self.gem_id = pack.gem_effects.iter().find_map(|(k, v)| {
                (v == &self.skill_id && k.starts_with("Metadata/Items/Gem")).then(|| k.clone())
            });
        }
        if self.name_spec.is_empty() || !self.name_spec.is_ascii() {
            self.name_spec = self
                .gem_id
                .as_ref()
                .and_then(|id| pack.base_item(id))
                .map_or_else(|| self.skill_id.clone(), |b| b.name.clone());
        }
    }
}

impl BuildSpec {
    /// Real characters have level-based pools and no example weapon. Gear supplies its own implicits.
    pub(crate) fn imported(level: u8, class_name: String) -> Self {
        // Characters.BaseMaxLife and BaseMaxMana are the pools before the first level.
        let (base_life, base_mana) = Self::grow_pools(16., 30., f64::from(level));
        Self {
            level,
            class_name,
            base_life,
            base_mana,
            base_pool_level: Some(level),
            base_evasion: 7.,
            weapons: Vec::new(),
            skip_base_implicits: true,
            scenario: crate::ScenarioInput {
                base_resistance_penalty: -60.0,
                apply_crit_average: true,
                ..Default::default()
            },
            ..Default::default()
        }
    }
}

impl BuildMeta {
    pub(crate) fn summary(
        &self,
        build: &BuildSpec,
        main_skill: String,
        counts: (usize, usize),
    ) -> crate::ImportSummary {
        crate::ImportSummary {
            decoded_item_packets: counts.0,
            unmatched_item_lines: counts.1,
            level: build.level,
            class_name: build.class_name.clone(),
            ascendancy_name: self.ascendancy_name.clone(),
            main_skill,
            passive_count: build.allocated_passives.len(),
            equipped_bases_count: build.equipped_bases.len(),
        }
    }

    pub(crate) fn add_group(&mut self, gem: Gem) -> &mut SkillGroup {
        self.skill_groups.push_mut(SkillGroup {
            id: format!("grp_{}", self.skill_groups.len() + 1),
            label: String::new(),
            slot: None,
            source: None,
            enabled: true,
            include_in_full_dps: false,
            main_active_skill: 1,
            sets: None,
            gems: vec![gem],
        })
    }

    pub(crate) fn ascendancy_id<'a>(
        &'a self,
        pack: &GamePack,
        en: Option<&'a LocalePack>,
    ) -> Result<&'a str, String> {
        let name = self.ascendancy_name.as_str();
        if matches!(name, "" | "None") {
            return Ok("");
        }
        if pack
            .passives
            .iter()
            .any(|n| n.ascendancy.as_deref() == Some(name))
        {
            return Ok(name);
        }
        en.and_then(|l| l.ascendancies.iter().find(|(_, v)| *v == name))
            .map(|(id, _)| id.as_str())
            .ok_or_else(|| format!("unknown ascendancy {name} (load locale-en for English names)"))
    }

    pub(crate) fn prepare(&mut self, b: &BuildSpec, pack: &GamePack) -> Result<(), String> {
        if let Some(sets) = b.reservation_sets {
            sets.valid().ok_or("invalid reservation weapon sets")?;
            if self.active_weapon_set == 0 {
                self.active_weapon_set = sets.effective;
            }
        }
        if self.active_weapon_set == 0 {
            self.active_weapon_set = if b.scenario.conditions.contains(&C::WeaponSetTwo) {
                2
            } else {
                1
            };
        }
        (self.active_weapon_set <= 3).ok_or("invalid weapon set")?;
        (self.items.len() <= 1024
            && self.slot_item_ids.len() <= 1024
            && self.skill_groups.len() <= 512
            && self.skill_groups.iter().all(|g| g.gems.len() <= 64))
        .ok_or("too many items or skills")?;
        // An imported document can also be exported directly, without a Web stage.
        if self.items.is_empty() {
            let mut remaining = crate::build_code::MAX_DECODED_BYTES;
            for (slot, id) in &self.slot_item_ids {
                let raw = self.vault_items.get(id).ok_or("missing vault item")?;
                remaining = remaining
                    .checked_sub(raw.len())
                    .ok_or("build XML too large")?;
                self.items.push((slot.clone(), raw.clone()));
            }
        }
        if b.skill_level.is_some() || b.reservation_groups.is_none() {
            self.main_socket_group = self.main_socket_group.max(1);
        }
        let lookup = |pairs: &[(String, u16)], id: &str, fallback| {
            pairs
                .iter()
                .find(|(k, _)| k == id)
                .map_or(fallback, |p| p.1)
        };
        if self.skill_groups.is_empty()
            && let Some((id, level)) = &b.skill_level
        {
            let host = b.skill_parent.as_ref().unwrap_or(id);
            let mut gem = Gem::new(host, *level, b.skill_quality, false);
            if b.skill_parent.is_some() {
                gem.quality = lookup(&b.active_buff_qualities, host, 0);
            }
            gem.stat_set_index = b.skill_set_index;
            gem.corrupted = b.skill_corrupted;
            let g = if let Some(trigger) = &b.trigger_group {
                let (id, level) = &trigger.owner;
                let group = self.add_group(Gem::new(id, *level, trigger.quality, false));
                group.main_active_skill = 2;
                group.gems.push(gem);
                group.gems.extend(
                    trigger
                        .others
                        .iter()
                        .map(|(id, lv)| Gem::new(id, *lv, 0, false)),
                );
                group
            } else {
                self.add_group(gem)
            };
            for s in &b.linked_supports {
                g.gems
                    .push(Gem::new(s, lookup(&b.linked_support_levels, s, 1), 0, true));
            }
            let source = if b.skill_parent.is_some() {
                let (offset, (i, _)) = g
                    .granted(Some(pack))
                    .enumerate()
                    .find(|(_, (_, k))| *k == id)
                    .ok_or("missing skill grant")?;
                g.main_active_skill = 2 + offset;
                i
            } else {
                g.main_active_skill - 1
            };
            if let Some((name, _, idx)) = &b.active_minion {
                g.gems[source].skill_minion = Some(name.clone());
                g.gems[source].skill_minion_skill = Some(*idx);
            }
        }
        for (id, level) in &b.active_buffs {
            if self
                .skill_groups
                .iter()
                .flat_map(|g| &g.gems)
                .any(|g| &g.skill_id == id)
            {
                continue;
            }
            let g = self.add_group(Gem::new(
                id,
                *level,
                lookup(&b.active_buff_qualities, id, 0),
                false,
            ));
            g.gems[0].corrupted = b.corrupted_buffs.contains(id);
            for (_, s) in b.active_buff_supports.iter().filter(|(k, _)| k == id) {
                g.gems.push(Gem::new(s, 1, 0, true));
            }
        }
        let mut assigned_tree: std::collections::BTreeSet<String> = self
            .skill_groups
            .iter()
            .filter(|g| g.source.as_deref().is_some_and(|s| s.starts_with("Tree:")))
            .filter_map(|g| g.gems.first().map(|gem| gem.skill_id.clone()))
            .collect();
        for group in &mut self.skill_groups {
            if group.source.is_none()
                && let Some(gem) = group.gems.first()
                && let Some(node) = b.skill_nodes.get(&gem.skill_id)
                && assigned_tree.insert(gem.skill_id.clone())
            {
                group.source = Some(format!("Tree:{node}"));
            }
            for gem in &mut group.gems {
                gem.resolve(pack);
            }
        }
        // A base selected in the editor may have no clipboard or vault text yet.
        let mut used = std::collections::BTreeSet::new();
        for (kind, id) in &b.equipped_bases {
            let base = pack
                .base_item(id)
                .ok_or_else(|| format!("unknown base {id}"))?;
            let export_kind = if *kind == SlotKind::Armour
                && crate::resolve::equipment::item_category(id)
                    == Some(crate::resolve::equipment::ItemCategory::Focus)
            {
                SlotKind::WeaponOff
            } else {
                *kind
            };
            let Some(slot) = SLOTS
                .iter()
                .filter(|&&(_, ws, k, pat)| {
                    k == export_kind
                        && ws.is_none_or(|i| i + 1 == usize::from(self.active_weapon_set))
                        && base_matches_pat(base, pat)
                })
                .flat_map(|(names, ..)| names.iter().copied())
                .filter(|s| !used.contains(s))
                // Match existing text first, e.g. a lone ring equipped in Ring 2.
                .min_by_key(|s| !self.items.iter().any(|(slot, _)| slot == s))
            else {
                return Err(format!("cannot assign {id} to {kind:?}"));
            };
            used.insert(slot);
            if self.items.iter().any(|(s, _)| s == slot) {
                continue;
            }
            let rarity = if *kind == SlotKind::Flask && b.flask_unique.get(id) == Some(&true) {
                "UNIQUE"
            } else {
                "NORMAL"
            };
            let mut raw = format!("Rarity: {rarity}\n{}\nBase Type Id: {id}", base.name);
            if let Some(i) = kind.weapon_index() {
                writeln!(raw, "\nQuality: {}", b.weapon_quality[i]).unwrap();
            }
            self.items.push((slot.into(), raw));
        }
        Ok(())
    }
}
