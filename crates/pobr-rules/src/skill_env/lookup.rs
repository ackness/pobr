//! Data lookup traits — the `BuildData` query surface abstracted for engine-semantics
//! functions. `BuildData` implements these; the orchestrator passes `&dyn Trait` into
//! the pure functions.

use pobr_data::catalog::DotFlags;
use pobr_data::catalog::{
    ArmourBaseStats, BaseItemDef, GrantedEffectDef, PassiveNodeDef, SkillDamageStat, SkillGemDef,
    SkillLevelDef, TriggerConfigDef, UnarmedWeaponDef, WeaponBaseStats, WeaponTypeDef,
};
use pobr_data::item::Item;
use pobr_data::minion::MinionDef;

use crate::skill_env::GemInput;

/// Granted-effect lookup (the `granted_effects` + `gem_effects` domains).
pub trait EffectLookup {
    /// Type names and indices of the same snapshot as the effects.
    fn skill_type_table(&self) -> &pobr_data::skill::SkillTypeTable;

    /// Returns the granted effect definition for `id`, or `None` if unknown.
    fn effect(&self, id: &str) -> Option<&GrantedEffectDef>;

    /// Returns the additional granted effect ids linked to `primary_id` via the
    /// `gem_effects` foreign key (empty when the domain is missing).
    fn additional_effects(&self, primary_id: &str) -> &[String];

    /// Zero-based primary/additional positions in the gem's display order.
    fn effect_display_order(&self, _primary_id: &str) -> &[usize] {
        &[]
    }
}

/// Per-level stat table lookup (the `granted_effect_levels` + `skill_stat_sets` +
/// `gem_quality_stats` domains).
pub trait StatSetLookup {
    /// Returns the resolved damage stats for `effect_id` at `(level, quality, set_index)`.
    fn effect_stats(
        &self,
        effect_id: &str,
        level: u32,
        quality: u32,
        set_index: Option<u32>,
    ) -> EffectStats;

    /// Resolve both quality channels with the same selected-set eligibility.
    /// The caller supplies the originating build's Advanced Thaumaturgy state.
    fn effect_stats_with_quality(
        &self,
        effect_id: &str,
        level: u32,
        quality: u32,
        set_index: Option<u32>,
        use_alt_quality: bool,
    ) -> EffectStats {
        let mut stats = self.effect_stats(effect_id, level, quality, set_index);
        if use_alt_quality {
            stats
                .quality
                .extend(self.alt_quality_stats_for_set(effect_id, quality, set_index));
        }
        stats
    }

    /// Returns the main set's stats for `effect_id` at `level`, used by an
    /// actor of `user_level`: a set resolved at its user's level (a minion's
    /// skill) has the stats that grow with effectiveness resolved at
    /// `user_level` ([`pobr_calc::calc::minion::stats_at_user_level`]).
    fn effect_stats_at_user_level(
        &self,
        effect_id: &str,
        level: u32,
        user_level: u32,
    ) -> EffectStats {
        let _ = user_level;
        self.effect_stats(effect_id, level, 0, None)
    }

    /// Returns the selected statSet's override key for `effect_id`.
    fn selected_set_key(&self, effect_id: &str, set_index: Option<u32>) -> Option<String>;

    /// Stable identity of the selected set, independent of its compatibility key.
    /// Older/partial environments may lack this ownership evidence.
    fn selected_set_id(&self, _effect_id: &str, _set_index: Option<u32>) -> Option<String> {
        None
    }

    /// Returns the selected statSet's dot flags for `effect_id`.
    fn selected_set_dot_flags(&self, effect_id: &str, set_index: Option<u32>) -> DotFlags;

    /// Returns the selected statSet's corpse-explosion gate for `effect_id`.
    fn selected_set_explode_corpse(&self, effect_id: &str, set_index: Option<u32>) -> bool;

    /// Returns the per-level parameter row for `effect_id` at `level` (last row ≤ level).
    fn effect_level_row(&self, effect_id: &str, level: u32) -> Option<&SkillLevelDef>;

    /// Returns the quality-stacking stats for `effect_id` at `quality` (non-alt rows only).
    fn quality_stats(&self, effect_id: &str, quality: u32) -> Vec<SkillDamageStat>;

    /// Returns the alt-quality-stacking stats for `effect_id` at `quality` (alt rows
    /// only; consumed under the GemlingQuality flag, matching vendor's
    /// `useAltGemQualityStats`).
    fn alt_quality_stats(&self, effect_id: &str, quality: u32) -> Vec<SkillDamageStat> {
        let _ = (effect_id, quality);
        Vec::new()
    }

    /// Additional quality eligible for the selected set. Legacy implementations
    /// without native scope metadata retain effect-wide behavior.
    fn alt_quality_stats_for_set(
        &self,
        effect_id: &str,
        quality: u32,
        set_index: Option<u32>,
    ) -> Vec<SkillDamageStat> {
        let _ = set_index;
        self.alt_quality_stats(effect_id, quality)
    }

    /// Unresolved native applicability or explicitly excluded quality data.
    fn quality_applicability_issues(
        &self,
        effect_id: &str,
        quality: u32,
        use_alt_quality: bool,
    ) -> Vec<QualityApplicabilityIssue> {
        let _ = (effect_id, quality, use_alt_quality);
        Vec::new()
    }

    /// Returns the unselected statSets' merged stat snapshots for `effect_id`
    /// (the data source for the global-only merge; empty when there's no stat-set data).
    fn unselected_set_stats(
        &self,
        effect_id: &str,
        level: u32,
        quality: u32,
        set_index: Option<u32>,
    ) -> Vec<UnselectedSetStats> {
        let _ = (effect_id, level, quality, set_index);
        Vec::new()
    }

    /// Returns the selected statSet's per-level row for `effect_id` at `level`
    /// (the selected set's `damage_multiplier` source; `None` = no stat-set data).
    fn selected_set_level_row(
        &self,
        effect_id: &str,
        level: u32,
        set_index: Option<u32>,
    ) -> Option<SelectedSetLevelRow> {
        let _ = (effect_id, level, set_index);
        None
    }

    /// Whether any stat set of `effect_id` carries `stat` in its `implicit_stats`
    /// (e.g. `is_resummoning_minion` for reviving persistent minions).
    fn effect_has_implicit_stat(&self, _effect_id: &str, _stat: &str) -> bool {
        false
    }

    /// Implicit hit-mark stats of the selected stat set when the snapshot marks
    /// hits on stat sets (`stat_sets_mark_hits`).
    fn selected_set_implicit_stats(
        &self,
        _effect_id: &str,
        _set_index: Option<u32>,
    ) -> Option<&[String]> {
        None
    }

    /// Whether PoE2 1.0 enemy/skill stat-map rules are active in this snapshot.
    fn poe_1_0_enemy_rules(&self) -> bool {
        false
    }
}

/// A quality fact that could not be assigned to a known runtime stat set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QualityApplicabilityIssue {
    /// Source stat identity, or `gem_quality` when the producer omitted its rows.
    pub stat: String,
    /// The unresolved source relationship, without claiming the stat is effectless.
    pub detail: String,
}

/// The selected statSet's per-level row projection (the fields `resolve_skill_level`
/// needs beyond `effect_stats`: damage multiplier + inherent attack-speed MORE).
#[derive(Debug, Clone, Copy, Default)]
pub struct SelectedSetLevelRow {
    /// Skill damage multiplier (PoB `baseMultiplier`; `1.0` = none).
    pub damage_multiplier: f64,
    /// statSet `baseMods`' inherent attack speed MORE (percentage points; `None` = none).
    pub skill_attack_speed_more: Option<f64>,
}

/// A resolved stat snapshot for one granted effect at a specific level/quality/set.
#[derive(Debug, Clone, Default)]
pub struct EffectStats {
    /// The statSet's base damage stats.
    pub base: Vec<SkillDamageStat>,
    /// The quality-stacking segment.
    pub quality: Vec<SkillDamageStat>,
}

impl EffectStats {
    /// Chain base and quality segments; use [`Self::merged`] before nonlinear mapping.
    pub fn all(&self) -> impl Iterator<Item = &SkillDamageStat> {
        self.base.iter().chain(self.quality.iter())
    }

    /// Add quality to each raw stat before mapping, preserving first-seen order.
    pub fn merged(&self) -> Vec<SkillDamageStat> {
        let mut merged: Vec<SkillDamageStat> = Vec::new();
        for stat in self.all() {
            match merged.iter_mut().find(|total| total.stat == stat.stat) {
                Some(total) => total.value += stat.value,
                None => merged.push(stat.clone()),
            }
        }
        merged
    }
}

/// A stat snapshot for one **unselected statSet** of a granted effect (the data source
/// for the global-only merge, see [`StatSetLookup::unselected_set_stats`]).
#[derive(Debug, Clone, PartialEq)]
pub struct UnselectedSetStats {
    /// statmap per-set override lookup key = the decimal string of vendor's 1-based
    /// export index (following the key convention of
    /// [`pobr_data::catalog::stat_map::SkillStatMapDef::per_stat_set`], fed directly as
    /// `stat_map_engine::map_stat_global_only`'s `set_key`).
    pub set_key: String,
    /// statSet's stable id (for attribution labels / debugging, e.g.
    /// `FlameWallProjectileBuffPlayer`).
    pub set_id: String,
    /// This set's stat table at (gem_level, quality) — same stats already merged
    /// additively, sorted by stat name (matching vendor's `buildSkillInstanceStats`
    /// table semantics, CalcTools.lua:138-200).
    pub stats: Vec<SkillDamageStat>,
}

/// Equipment view (the `Build.items` domain) — read-only access to equipped items.
pub trait EquipmentView {
    /// Returns the item in `slot`, or `None` if empty.
    fn item(&self, slot: pobr_data::item::EquipmentSlot) -> Option<&pobr_data::item::Item>;

    /// The player's level, used by equipped items' per-level defences.
    fn player_level(&self) -> u32;

    /// Captured beast companion id (`<BeastCompanion id="..."/>`), when present.
    fn beast_companion(&self) -> Option<&str> {
        None
    }

    /// Returns the item equipped on the Summon Squire companion in `slot`, or `None` if empty.
    fn squire_item(&self, _slot: pobr_data::item::SquireSlot) -> Option<&pobr_data::item::Item> {
        None
    }
}

/// Socket-group view (the `Build.socket_groups` domain) — read-only access to the
/// enabled gem groups' gem lists.
pub trait SocketGroupView {
    /// Calls `f` for every enabled socket group, in build order. The callback receives
    /// the group's gem list and the group's `from_gem` flag (whether the group is a
    /// real gem group vs an item/other source — vendor's `gemSource`/`fromItem` split).
    /// Returning an iterator of `&SocketGroup` would tie the trait to the build's
    /// concrete group type, so the callback shape is used instead.
    fn for_each_enabled_group(&self, f: &mut dyn FnMut(EnabledGroup<'_>));
}

/// One enabled socket group, as seen by engine-semantics functions.
#[derive(Debug, Clone, Copy)]
pub struct EnabledGroup<'a> {
    /// The group's gems (granted effect ids + level/quality/set selection).
    pub gems: &'a [GemInput],
    /// Actual weapon classes for this calculation. Structural lookups omit them.
    pub equipped_weapon_classes: Option<&'a [String]>,
    /// Whether this group is used with the weapon set being calculated.
    /// Buffs may persist from another set; reservation normally does not.
    pub active_in_weapon_set: bool,
    /// Whether the group comes from a real gem (vs an item-granted / other source:
    /// vendor's `source="Item:…"` groups don't pass the support-gems-only gate).
    pub from_gem: bool,
    /// The group's socket slot label (e.g. `"weapon1"`; `None` = slotless source).
    pub slot: Option<&'a str>,
    /// The builder-path fallback active skill (PoB `<Gem skillId>`) — only consulted
    /// when `gems` is empty (a `with_active_skill`-constructed group).
    pub active_skill_id: Option<&'a str>,
    /// The fallback active gem level paired with `active_skill_id`.
    pub active_gem_level: u32,
    /// The skill of this group that an item grants without reservation (the
    /// Lament, Portent and Absent Amulets waive the Spirit of the skill they
    /// grant). It is in effect like any other skill of the group.
    pub reservation_free_skill: Option<&'a str>,
}

/// Weapon base stats lookup (the `base_items` + `weapon_types` domains).
pub trait WeaponBaseLookup {
    /// Returns the weapon base stats for `base_name`, or `None` if not a weapon base.
    fn weapon_base(&self, base_name: &str) -> Option<&WeaponBaseStats>;

    /// Intrinsic damage ranges from a base's hidden implicit stats, before local rolls.
    fn intrinsic_damage(&self, _name: &str) -> Option<&super::WeaponDamage> {
        None
    }

    /// Weapon-local modifier template patterns (from `local_mods.json`), used to
    /// strip local weapon lines already folded into weapon base stats.
    fn local_weapon_mods(&self) -> Option<&pobr_data::catalog::local_mods::WeaponLocalModsDef> {
        None
    }
}

/// Armour base stats lookup (the `base_items` domain's armour segment).
pub trait ArmourBaseLookup {
    /// Returns the armour base stats for `base_name`, or `None` if not armour.
    fn armour_base(&self, base_name: &str) -> Option<&ArmourBaseStats>;

    fn armour_base_for_item(&self, item: &Item) -> Option<&ArmourBaseStats> {
        self.armour_base(&item.base.to_string())
    }
}

/// Base item definition lookup (the `base_items` domain).
pub trait BaseItemLookup {
    /// Returns the base item definition for `base_name`.
    fn base_item(&self, base_name: &str) -> Option<&BaseItemDef>;
}

/// Weapon type table lookup (`base/weapon_types.json`, the `data.weaponTypeInfo`
/// counterpart). The implementor owns the GGG `item_class` → table-key mapping
/// (e.g. `Warstaff` → `Staff`, plain `Staff` → unarmed `None`).
pub trait WeaponTypeLookup {
    /// Returns the weapon type info for a GGG `item_class` name.
    fn weapon_type_info(&self, item_class: &str) -> Option<&WeaponTypeDef>;
}

/// Per-class unarmed base table lookup (`base/unarmed_data.json`).
pub trait UnarmedDataLookup {
    /// Returns the unarmed base entry for an English class name.
    fn unarmed_for_class(&self, class_name: &str) -> Option<&UnarmedWeaponDef>;
}

/// Cost-type table lookup (the `CostTypes` domain: resource id + divisor + per-minute).
pub trait CostTypeLookup {
    /// Returns the cost type at `index` (`None` = out of range / no table).
    fn cost_type(&self, index: usize) -> Option<CostTypeRef<'_>>;
}

/// A resolved `CostTypes` row (resource id + divisor + per-minute flag).
#[derive(Debug, Clone, Copy)]
pub struct CostTypeRef<'a> {
    /// Resource id (`Mana` / `Life` / `ES` / `ManaPerMinute` …).
    pub id: &'a str,
    /// Value divisor (1 for instantaneous costs; 60 for per-minute resources).
    pub divisor: u32,
    /// Whether this is a resource consumed continuously over time.
    pub per_minute: bool,
}

/// Passive tree node lookup (the `passive_nodes` domain).
pub trait PassiveNodeLookup {
    /// Returns the passive node definition for `node_id`.
    fn passive_node(&self, node_id: u32) -> Option<&PassiveNodeDef>;

    /// Returns the Notable node whose name matches `name` case-insensitively
    /// (the `GrantedPassive` enchant resolution path; `None` = unknown name).
    fn notable_by_name(&self, name: &str) -> Option<&PassiveNodeDef>;
}

/// A selected tree table is a complete lookup view; its version is chosen by the
/// caller before entering skill translation, without copying the game's data.
impl PassiveNodeLookup for std::collections::HashMap<u32, PassiveNodeDef> {
    fn passive_node(&self, node_id: u32) -> Option<&PassiveNodeDef> {
        self.get(&node_id)
    }

    fn notable_by_name(&self, name: &str) -> Option<&PassiveNodeDef> {
        self.values()
            .filter(|def| def.kind == pobr_data::catalog::PassiveNodeKind::Notable)
            .filter(|def| {
                def.name
                    .as_ref()
                    .is_some_and(|n| n.eq_ignore_ascii_case(name))
            })
            .min_by_key(|def| def.skill)
    }
}

/// Gem base definition lookup (`gem_effects` FK → `skill_gems` domain), for the
/// `gemRequirements` attribute-weight check (vendor `effect.gemData[reqX] > 0`).
pub trait GemDefLookup {
    /// Returns the skill gem definition hosting `effect_id` (resolved via the
    /// `gem_effects` foreign key), or `None` when unresolvable.
    fn gem_def_for_effect(&self, effect_id: &str) -> Option<&SkillGemDef>;
}

/// Parser-rules lookup (the `parser_rules` domain — the compiled mod-parser engine).
pub trait ParserRulesLookup {
    /// Returns the compiled parser rules, or `None` when the domain is missing
    /// (an old data pack — every line parses to whole-line Unsupported).
    fn parser_rules(&self) -> Option<&crate::parse::mod_parser::CompiledParserRules>;
}

/// Stat-map catalog lookup (the `stat_map_catalog` domain).
pub trait StatMapLookup {
    /// Returns the stat-map catalog, or `None` when the overlay is missing.
    fn stat_map_catalog(&self) -> Option<&crate::rules::stat_map_engine::StatMapCatalog>;
}

/// Minion catalog lookup (the `minions` domain + the effect's `minion_list` FK).
pub trait MinionLookup {
    /// Returns the minion definition for `id`.
    fn minion_def(&self, id: &str) -> Option<&MinionDef>;

    /// Returns the list of minions `effect_id` summons (empty for a non-summon skill).
    fn effect_minion_list(&self, effect_id: &str) -> &[String];
}

/// Trigger-config table lookup (the `trigger_configs` domain, keyed by effect id).
pub trait TriggerConfigLookup {
    /// Returns the trigger config entry matching `effect_id`.
    fn trigger_config(&self, effect_id: &str) -> Option<&TriggerConfigDef>;
}
