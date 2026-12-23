//! [`BuildData`]: collapses [`GameData`]'s per-domain query results into the in-memory
//! indexes the orchestrator needs.
//!
//! [`crate::calc_orchestrator::calculate_with_data`] needs to resolve the stable ids
//! stored in a Build (passive node `skill` id, gem id, class name) into calculable
//! modifier sources. That resolution depends on game data, and file I/O is confined to
//! [`pobr_gamedata::GameData`]. This module, once the caller has **already loaded**
//! [`GameData`], projects the needed domains into in-memory indexes all at once (node
//! table / gem table / class base attributes), so the orchestrator can query them with
//! zero additional I/O.
//!
//! Design constraint: this crate holds no file I/O itself — [`GameData`] is constructed
//! and passed in by the caller; this module only reads its per-domain loaders and lands
//! the result as a deterministic in-memory structure.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, OnceLock};

use pobr_calc::HighPrecisionRules;
use pobr_data::catalog::buffs::BuffDef;
use pobr_data::catalog::curse_priority::CursePriorityDef;
use pobr_data::catalog::item_granted_skills::ItemGrantedSkillVariant;
use pobr_data::catalog::jewel_radii::JewelRadiiDef;
use pobr_data::catalog::jewel_tables::{AffinityEntryDef, AffinityTierDef, AffinityTypeDef};
use pobr_data::catalog::local_mods::LocalModsDef;
use pobr_data::catalog::tree::PassiveClass;
use pobr_data::catalog::{
    BaseItemDef, CostTypeDef, GemEffectDef, GemQualityMetadata, GrantedEffectDef, PassiveNodeDef,
    QualityStat, RuntimeConstants, SkillGemDef, SkillLevelDef, SkillStatSetDef, TriggerConfigDef,
};
use pobr_data::minion::MinionDef;
use pobr_gamedata::ruleset::ConfigCatalog;
use pobr_gamedata::{GameData, LoadError};
use pobr_rules::rules::stat_map_engine::StatMapCatalog;

mod equipment;
mod passives;
mod quality;
mod rules;
mod skills;

/// Class base attributes (PoE2 starting str/dex/int), used to derive [`pobr_calc::CharacterBase`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClassBaseAttributes {
    pub strength: i32,
    pub dexterity: i32,
    pub intelligence: i32,
}

/// Calc-relevant parameters resolved for an active skill at a given level (all time
/// units are seconds). Re-exported from `pobr-core::skill_env` (the engine-semantics
/// layer owns the resolution; `BuildData` implements its lookup traits).
pub use pobr_rules::skill_env::ResolvedSkillLevel;

/// A granted effect's mappable stats at a given (gem level, quality), split into
/// `base`/`quality` segments by source (contract C1). Re-exported from
/// `pobr-core::skill_env`.
pub use pobr_rules::skill_env::EffectStats;

/// A stat snapshot for one **unselected statSet** of a granted effect (the data
/// source for global-only merge). Re-exported from `pobr-core::skill_env`.
pub use pobr_rules::skill_env::UnselectedSetStats;

/// One resolved skill resource cost. Re-exported from `pobr-core::skill_env`.
pub use pobr_rules::skill_env::ResolvedCost;

/// In-memory indexes projected from [`GameData`] for the orchestrator's calculations.
///
/// The results of each domain's lazy resolution are **pre-resolved into in-memory
/// structures** here (the caller loads once and reuses many times):
/// - `passive_nodes`: `skill id -> node definition` (for [`pobr_tree::collect_allocated_mods`]);
/// - `skill_gems`: `gem id -> gem definition` (for active/support classification);
/// - `class_attributes`: `class name -> base attributes` (for deriving CharacterBase).
#[derive(Debug, Clone)]
pub struct BuildData {
    pub skill_type_table: pobr_data::skill::SkillTypeTable,
    /// Nonfatal package limitations, retained for callers to surface.
    pub degraded: Vec<String>,
    /// Snapshot version for binding optional native packets; absent in text-only data.
    pub native_data_version: Option<String>,
    /// Passive node table, keyed by the numeric `skill` id.
    pub passive_nodes: HashMap<u32, PassiveNodeDef>,
    /// Skill gem table, keyed by stable gem id (e.g. `Metadata/Items/Gem/...`).
    pub skill_gems: HashMap<String, SkillGemDef>,
    /// Class base attribute table, keyed by the English canonical class name (e.g. `Ranger`).
    pub class_attributes: HashMap<String, ClassBaseAttributes>,
    /// Stable ascendancy IDs and their names for PoB Spec import and export.
    pub passive_classes: Vec<PassiveClass>,
    /// Granted effect table, keyed by `GrantedEffects.Id` (e.g.
    /// `ExplosiveGrenadePlayer`) — the target that PoB's `<Gem skillId>` points to, used
    /// to resolve an active skill's cast/cost.
    pub granted_effects: HashMap<String, GrantedEffectDef>,
    /// Per-level parameter table for granted effects, keyed by `GrantedEffects.Id` (level array, ascending).
    pub granted_effect_levels: HashMap<String, Vec<SkillLevelDef>>,
    /// Per-level **damage stat sets** for granted effects, keyed by `GrantedEffects.Id`
    /// (resolved damage stats for each level).
    pub skill_stat_sets: HashMap<String, SkillStatSetDef>,
    /// Whether the stat sets list the game's valueless stats, so that a set
    /// says what its hits are (`base_is_projectile`, `is_area_damage`). False
    /// for a snapshot adapted before the adapter read them: there the types
    /// of the skill are all there is to go by.
    pub stat_sets_mark_hits: bool,
    /// Gem quality stat slopes (`overlay/gem_quality_stats.json`), keyed by
    /// `GrantedEffects.Id`. Empty when an old data pack lacks this overlay domain
    /// (quality produces no stats, backward compatible).
    pub gem_quality_stats: HashMap<String, Vec<QualityStat>>,
    /// Native quality stat-set eligibility and explicit producer exclusions.
    pub gem_quality_metadata: GemQualityMetadata,
    /// Gem → granted-effect links, keyed by the **primary effect id**
    /// (`granted_effect_id`) — used by meta/composite gem expansion (T5.6) to look up
    /// additional effects forward from a socket group's gem `skill_id` (= the primary
    /// effect id). Built from the gems' own links (the game's `GemEffects` table), with
    /// `overlay/gem_effects.json` overriding where it lists an effect; empty when a data
    /// pack has neither (no expansion, backward compatible).
    pub gem_effects: HashMap<String, GemEffectDef>,
    /// Cost resource type table (indexed by `CostTypes`, ascending; empty means an old
    /// data pack lacks this domain).
    pub cost_types: Vec<CostTypeDef>,
    /// Item base table, keyed by the English canonical name (used to resolve an
    /// equipped item's `Item.base` name to its weapon/armour base stats). Bases
    /// that share a name (an ordinary gem and the one a unique grants) keep only
    /// one entry here; look a name up by id with [`Self::base_item_names`].
    pub base_items: HashMap<String, BaseItemDef>,
    /// Fixed base damage from hidden implicit stats, keyed by unambiguous base ID.
    pub intrinsic_weapon_damage: HashMap<String, pobr_rules::skill_env::WeaponDamage>,
    /// Earlier armour rows sharing a canonical name with the primary row.
    pub alternative_armour_bases: HashMap<String, Vec<BaseItemDef>>,
    /// The English canonical name of every base item, keyed by its id. Unlike
    /// `base_items`, no base is lost when several share a name. Built from the
    /// same list at load; a caller that edits `base_items` updates this too.
    pub base_item_names: BTreeMap<String, String>,
    /// Runtime constants injected into calc (the injection pipeline): assembled by
    /// [`load_runtime_constants`] from the domains `GameData::load_ruleset()` has
    /// data-driven; optional domains with a missing file fall back to `Default`
    /// (value-for-value equal to the JSON), while `base/monster_scaling.json` is
    /// required (its `Default` is empty). Injected into pobr-core by
    /// `calculate_with_data` via `CalculationSession::set_constants`.
    pub constants: Arc<RuntimeConstants>,
    /// Radius jewel ring tier table (`base/jewel_radii.json`): distance multipliers +
    /// tier label→inner/outer. Consumed by this crate's tree geometry
    /// (`radius_jewel_grant_modifiers` → pobr-tree's
    /// `compute_radius_jewel_effect_with_radii`), doesn't flow into pobr-core through
    /// `RuntimeConstants`. Falls back to `Default` when data is missing (value-for-value
    /// equal to the JSON).
    pub jewel_radii: JewelRadiiDef,
    pub passive_jewels: pobr_data::catalog::passive_jewels::PassiveJewelData,
    /// Resolved Affinity jewel definitions (`base/jewel_tables.json` -> `affinities`),
    /// keyed by canonical Affinity ID (e.g. `"Lesser Impact Affinity"`).
    pub affinities: BTreeMap<String, AffinityEntryDef>,
    /// Affinity tier metadata (`Lesser`, `Medium`, `Greater`) retained for catalog queries.
    pub affinity_tiers: Vec<AffinityTierDef>,
    /// Affinity modifier tag metadata (19 tags) retained for catalog and tag-count queries.
    pub affinity_types: Vec<AffinityTypeDef>,
    /// Reverse-lookup index from equipped item modifier text and base implicits
    /// to game `Mods.ImplicitTags` filtered to Affinity tag names (built lazily
    /// on the first build that equips an Affinity jewel).
    pub affinity_mod_index: Arc<crate::calc_orchestrator::affinity::LazyAffinityModIndex>,
    /// Local mod allowlist (`overlay/local_mods.json`).
    /// Falls back to the built-in [`LocalModsDef::default`] when a data pack lacks this
    /// overlay file (a mirror that matches the JSON value-for-value, no behavior change).
    pub local_mods: LocalModsDef,
    /// Names of the base items whose granted skills reserve no Spirit
    /// (`overlay/item_granted_skills.json`): the Lament, Portent and Absent
    /// Amulets. Empty when a data pack lacks the file.
    pub reservation_free_grant_bases: HashSet<String>,
    /// Proven item-specific effect identities and their exported aliases.
    pub item_granted_skill_variants: Vec<ItemGrantedSkillVariant>,
    /// statmap data catalog (`overlay/skill_stat_map.json` → [`StatMapCatalog`], the data
    /// source for the [`crate::StatMapMode::Data`] channel once switched to default).
    /// `calculate_with_data` falls back to this when the orchestrator options don't
    /// explicitly inject a catalog; `None` when the overlay file is missing (old data
    /// pack) — the data channel misses entirely and injects no mapping.
    pub stat_map_catalog: Option<Arc<StatMapCatalog>>,
    /// Built-in buff definition table (`overlay/buff_definitions.json`).
    /// Injected by `calculate_with_data` via `CalculationSession::set_buff_definitions`,
    /// consumed at env_finalize stage 6 (the doActorMisc equivalent) — the whole stage is
    /// gated by `cfg.mode_combat` (default false), so the injection itself is a zero
    /// behavior change. Empty when the overlay file is missing (old data pack) — no
    /// built-in buff expansion, backward compatible.
    pub buff_definitions: Vec<BuffDef>,
    /// Curse priority data table (`overlay/curse_priority.json`).
    /// Injected by `calculate_with_data` via `CalculationSession::set_curse_priority`,
    /// consumed by env_finalize stage 4 (buff_pass)'s curse priority/limit logic — the
    /// whole stage is gated by `cfg.mode_buffs` (default false), so the injection itself
    /// is a zero behavior change. `None` when the overlay file is missing (old data
    /// pack) — the consumer falls back to all weights being 0 (tolerant of a missing table).
    pub curse_priority: Option<CursePriorityDef>,
    /// config option catalog (`overlay/config_options.json`).
    /// When absent, calculation interprets PoBR's bundled options and keeps the
    /// imported `BuildConfig` fallback for the remaining options.
    pub config_catalog: Option<Arc<ConfigCatalog>>,
    /// Trigger config recognition index: granted effect id (from `match_effect_ids`) →
    /// trigger rule entry. Seeded from PoBR-owned PoE2 meta trigger rules
    /// (`pobr_gamedata::domains::trigger_configs::owned_trigger_configs`) with any
    /// optional legacy or user-patched `overlay/trigger_configs.json` layered on top.
    /// The orchestrator's trigger stage looks up this table by a socket group's gem /
    /// main skill id to recognize trigger relationships.
    pub trigger_configs: HashMap<String, TriggerConfigDef>,
    /// Rounding-precision rules (`overlay/high_precision_mods.json` → `RuleSet` →
    /// pobr-core's [`HighPrecisionRules`], deduplicated wiring). Injected by
    /// `calculate_with_data` via `CalculationSession::set_high_precision_rules`,
    /// consumed by buff_pass / merge_flasks_charms's ScaleAddMod scaling (T1's write
    /// primitive uses the same rule set). Falls back to
    /// [`HighPrecisionRules::default`] when the overlay file is missing (old data pack)
    /// (no exception table).
    pub high_precision: HighPrecisionRules,
    /// Minion / spectre definition table, keyed by minion id. `minions.json` takes
    /// priority, falling back to `spectres.json` on a miss (spectre key = full metadata
    /// path). Empty when the overlay file is missing (old data pack) — no minions,
    /// backward compatible. Only queried by consumers through [`Self::minion_def`].
    pub minions: HashMap<String, MinionDef>,
    /// What can be put in an item's sockets (Runes, Idols, Soul Cores), keyed
    /// by name (`overlay/runes.json`): its kind and the lines it gives each
    /// class of item. The calculation reads an item's modifiers from the item's
    /// own text; this table says which of them belong to an Idol
    /// (`calc_orchestrator::item::bonded`). Empty when the overlay file is
    /// missing: no line is attributed to an Idol.
    pub augments: HashMap<String, pobr_data::catalog::RuneDef>,
    /// Data-driven ModParser engine rules (the sole parser): `overlay/mod_parser_rules.json`
    /// compiled via [`CompiledParserRules::compile_with_special`] (the special channel
    /// reuses `special_mods` + `special_derived`, concatenated). Injected by
    /// `calculate_with_data` via [`CalculationSession::set_parser_rules`]; every ingested
    /// mod is parsed through the data-driven scan engine. `None` when the
    /// `mod_parser_rules` domain is missing (old data pack) — no parser: every mod is
    /// collected wholesale as Unsupported.
    ///
    /// [`CompiledParserRules::compile_with_special`]: pobr_rules::parse::mod_parser::CompiledParserRules::compile_with_special
    /// [`CalculationSession::set_parser_rules`]: pobr_calc::calc::CalculationSession::set_parser_rules
    pub parser_rules: Option<Arc<pobr_rules::parse::mod_parser::CompiledParserRules>>,
    /// The monster each totem-summoning skill places, keyed by its
    /// `GrantedEffects.Id` (`overlay-common/totem_varieties.json`, curated from
    /// the game's `ActiveSkills` / `SkillTotemVariations` / `MonsterVarieties`),
    /// with its base resistances from `base/monster_resistances.json`.
    pub totems: HashMap<String, TotemDef>,
    /// Lookup tables derived from the fields above, built on first use. See
    /// [`DerivedIndexes`].
    pub derived: DerivedIndexes,
}

/// Lookup tables that are pure functions of domains fixed once the data is loaded,
/// but that one calculation needs several times (each build of one walks every
/// base item or granted effect). Built on first use and kept for the life of the
/// [`BuildData`]. Loaded data is not edited, so they never go stale; a caller that
/// does edit `passive_nodes`, `granted_effects`, `gem_effects`, `base_items` or
/// `item_granted_skill_variants` after a calculation has used the data must call
/// [`BuildData::reset_derived_indexes`] (a value built with `..BuildData::empty()`
/// starts with none).
#[derive(Debug, Clone, Default)]
pub struct DerivedIndexes {
    skill_id_by_gem_name: OnceLock<HashMap<String, String>>,
    effect_id_by_normalized_name: OnceLock<HashMap<String, String>>,
    notable_skill_by_name: OnceLock<HashMap<String, u32>>,
    class_start_nodes: OnceLock<std::collections::BTreeMap<String, u32>>,
}

/// A name as `nameSpec` lookups compare it: lowercase letters and digits only.
pub(crate) fn normalize_gem_name(name: &str) -> String {
    name.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// Loads the [`RuntimeConstants`] a calculation injects with
/// `CalculationSession::set_constants`, as [`BuildData::load`] assembles them:
/// for paths that calculate without a full `BuildData` (the text-only
/// `calculate`, the CLI's `calculate`).
///
/// `base/monster_scaling.json` is required: the per-level monster table has no
/// Rust copy (its `Default` is empty), so a snapshot without it (missing file
/// or absent from the schema-3 inventory) is a load error rather than a
/// calculation with every enemy and minion stat at 0.
pub fn load_runtime_constants(data: &GameData) -> Result<RuntimeConstants, LoadError> {
    runtime_constants_from(data, &mut data.load_ruleset()?)
}

/// Takes the data-driven domains out of `ruleset` and fills missing optional
/// domains with compatibility defaults for the loaded patch.
fn runtime_constants_from(
    data: &GameData,
    ruleset: &mut pobr_gamedata::RuleSet,
) -> Result<RuntimeConstants, LoadError> {
    let mut constants = RuntimeConstants {
        poe_1_0_enemy_rules: data.uses_1_0_enemy_rules()?,
        ..Default::default()
    };
    if let Some(game_constants) = ruleset.game_constants.take() {
        constants.game_constants = game_constants;
    } else if constants.poe_1_0_enemy_rules {
        // 1.0 patch notes give Poison/Ignite base durations and Bleed rate when the pack has no constants table.
        constants.game_constants.game.poison_base_duration = 4.0;
        constants.game_constants.game.ignite_base_duration = 5.0;
        constants.game_constants.game.bleed_base_fraction = 0.30;
    }
    if let Some(character_constants) = ruleset.character_constants.take() {
        constants.character_constants = character_constants;
    }
    constants.monster_scaling = match ruleset.monster_scaling.take() {
        Some(monster_scaling) => monster_scaling,
        // Reload to return the loader's own error (path, NotFound / not in inventory).
        None => data.monster_scaling()?,
    };
    if let Some(enemy_presets) = ruleset.enemy_presets.take() {
        constants.enemy_presets = enemy_presets;
    }
    // Curated game rows until the adapter exports MonsterVarieties.PoiseThreshold.
    // Old packs retain the game-sourced defaults; malformed files still fail loading.
    match data.boss_poise_thresholds() {
        Ok(def) => constants.boss_poise_thresholds = def,
        Err(LoadError::Io { ref source, .. }) if source.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    if let Some(unarmed_data) = ruleset.unarmed_data.take() {
        constants.unarmed_data = unarmed_data;
    }
    if let Some(weapon_types) = ruleset.weapon_types.take() {
        constants.weapon_types = weapon_types;
    }
    Ok(constants)
}

impl BuildData {
    /// Forgets the lookup tables derived from the domains, so the next use rebuilds
    /// them. Only needed after editing a domain they are built from (see
    /// [`DerivedIndexes`]).
    pub fn reset_derived_indexes(&mut self) {
        self.derived = DerivedIndexes::default();
    }

    /// Gem display name (lowercase) to primary effect id (the name-keyed base
    /// items joined with the gem effects' gem id link; item-granted variants
    /// decide a name shared by several effects).
    pub fn skill_id_by_gem_name(&self) -> &HashMap<String, String> {
        self.derived.skill_id_by_gem_name.get_or_init(|| {
            let gem_to_skill: HashMap<&str, &str> = self
                .gem_effects
                .iter()
                .map(|(skill_id, def)| (def.gem_id.as_str(), skill_id.as_str()))
                .collect();
            let mut by_name: HashMap<String, String> = self
                .base_items
                .iter()
                .filter_map(|(name, def)| {
                    gem_to_skill
                        .get(def.id.as_str())
                        .map(|skill_id| (name.to_lowercase(), (*skill_id).to_string()))
                })
                .collect();
            // Duplicate gem base names (e.g. "Withering Presence" shared by ordinary
            // and unique gem rows) can overwrite the single `base_items` entry with a
            // secondary gem id missing from `gem_effects`. Recover those names via
            // `base_item_names`, preferring non-support, non-unique effects deterministically.
            let mut by_id: Vec<(&str, &str, &str)> = self
                .gem_effects
                .iter()
                .filter_map(|(skill_id, def)| {
                    let name = self.base_item_names.get(&def.gem_id)?;
                    Some((name.as_str(), def.gem_id.as_str(), skill_id.as_str()))
                })
                .collect();
            by_id.sort_unstable_by(|a, b| {
                let rank = |gem_id: &str, skill_id: &str| {
                    let is_support = self.skill_gems.get(gem_id).is_some_and(|g| g.is_support);
                    let is_unique =
                        skill_id.starts_with("Unique") || gem_id.contains("UniqueSkillGem");
                    (is_support, is_unique)
                };
                rank(a.1, a.2)
                    .cmp(&rank(b.1, b.2))
                    .then_with(|| a.2.cmp(b.2))
            });
            for (name, _, skill_id) in by_id {
                by_name
                    .entry(name.to_lowercase())
                    .or_insert_with(|| skill_id.to_string());
            }
            // The base-item name index collapses ordinary and unique skill gems.
            // Without an item attachment, a shared name means the ordinary effect.
            for variant in &self.item_granted_skill_variants {
                if self.gem_effects.contains_key(&variant.exported_effect_id) {
                    by_name.insert(
                        variant.skill_name.to_lowercase(),
                        variant.exported_effect_id.clone(),
                    );
                }
            }
            by_name
        })
    }

    /// The first current starting node for each class.
    pub(crate) fn passive_class_starts(&self) -> &std::collections::BTreeMap<String, u32> {
        let nodes = &self.passive_nodes;
        let find = || {
            let mut starts = std::collections::BTreeMap::new();
            for (class, id) in &self.passive_jewels.class_starts {
                if let Some(node) = nodes
                    .values()
                    .filter(|n| &n.id == id)
                    .min_by_key(|n| n.skill)
                {
                    starts.insert(class.clone(), node.skill);
                }
            }
            starts
        };
        self.derived.class_start_nodes.get_or_init(find)
    }

    /// The lowest current node ID wins if multiple notables share the same name.
    pub(crate) fn notable_named(&self, name: &str) -> Option<&PassiveNodeDef> {
        use pobr_data::catalog::PassiveNodeKind;
        let nodes = &self.passive_nodes;
        let index = self.derived.notable_skill_by_name.get_or_init(|| {
            let mut index: HashMap<String, u32> = HashMap::new();
            for def in nodes.values() {
                if def.kind != PassiveNodeKind::Notable {
                    continue;
                }
                if let Some(name) = &def.name {
                    index
                        .entry(name.to_ascii_lowercase())
                        .and_modify(|skill| *skill = (*skill).min(def.skill))
                        .or_insert(def.skill);
                }
            }
            index
        });
        index
            .get(&name.to_ascii_lowercase())
            .and_then(|skill| nodes.get(skill))
    }

    /// Granted effect id by [`normalize_gem_name`] of its display stem: the `Player`
    /// suffix and a `Support` prefix are dropped, so `SupportAtzirisCommunionPlayer`
    /// answers to "atziriscommunion", the normal form of "Atziri's Communion".
    ///
    /// Some stems name two effects (`Unleash` is both an active gem and a support gem,
    /// `UnleashPlayer` and `SupportUnleashPlayer`; 86 stems do). The name alone cannot
    /// say which a gem entry means, so the choice is fixed by [`outranks_for_name`]
    /// rather than left to the order the map happens to iterate in, which differs from
    /// one process to the next.
    pub(crate) fn effect_id_by_normalized_name(&self) -> &HashMap<String, String> {
        self.derived.effect_id_by_normalized_name.get_or_init(|| {
            let mut lookup: HashMap<String, String> = HashMap::new();
            for id in self.granted_effects.keys() {
                let stem = id.trim_suffix("Player");
                let stem = stem.trim_prefix("Support");
                match lookup.entry(normalize_gem_name(stem)) {
                    std::collections::hash_map::Entry::Occupied(mut held) => {
                        if outranks_for_name(id, held.get()) {
                            held.insert(id.clone());
                        }
                    }
                    std::collections::hash_map::Entry::Vacant(slot) => {
                        slot.insert(id.clone());
                    }
                }
            }
            // Unambiguous live active gem display names override unlinked/secondary
            // effect stems (e.g. "Fire Trap" -> FireTrapThrowPlayer rather than
            // FireTrapPlayer), while ambiguous live active names keep the
            // deterministic stem fallback.
            let mut active_by_name: std::collections::BTreeMap<
                String,
                std::collections::BTreeSet<&str>,
            > = std::collections::BTreeMap::new();
            for gem in self.skill_gems.values() {
                if gem.is_support {
                    continue;
                }
                let Some(effect_id) = gem.granted_effect_id.as_deref() else {
                    continue;
                };
                if !self.granted_effects.contains_key(effect_id) {
                    continue;
                }
                let Some(name) = self.base_item_names.get(&gem.id) else {
                    continue;
                };
                if name.trim().is_empty() || name == "Coming Soon" || name.starts_with("Metadata/")
                {
                    continue;
                }
                active_by_name
                    .entry(normalize_gem_name(name))
                    .or_default()
                    .insert(effect_id);
            }
            for (norm_name, effect_ids) in active_by_name {
                if effect_ids.len() == 1
                    && let Some(effect_id) = effect_ids.into_iter().next()
                {
                    lookup.insert(norm_name, effect_id.to_owned());
                }
            }
            // Live support gem display names (sorted by gem id for determinism)
            // take precedence over both stems and active display names (e.g.
            // SupportGemBlind "Surprise Attack" -> SupportBlindPlayer, and shared
            // Unleash/Crater/Bone Shrapnel/Accelerated Growth/Elemental Discharge
            // names -> support), while keeping legacy stem aliases (e.g. "Blind" ->
            // SupportBlindPlayer).
            let mut supports: Vec<&SkillGemDef> = self
                .skill_gems
                .values()
                .filter(|gem| {
                    gem.is_support
                        && gem
                            .granted_effect_id
                            .as_deref()
                            .is_some_and(|id| self.granted_effects.contains_key(id))
                })
                .collect();
            supports.sort_unstable_by(|a, b| a.id.cmp(&b.id));
            for gem in supports {
                let Some(effect_id) = gem.granted_effect_id.as_deref() else {
                    continue;
                };
                let Some(name) = self.base_item_names.get(&gem.id) else {
                    continue;
                };
                if name.trim().is_empty() || name == "Coming Soon" || name.starts_with("Metadata/")
                {
                    continue;
                }
                lookup.insert(normalize_gem_name(name), effect_id.to_owned());
            }
            lookup
        })
    }
}

/// Whether effect id `candidate` is the better reading of a gem name than `held`, when
/// both normalize to it: a support effect first (a socket group has many supports and
/// one active skill, and the entries that name a gem without its effect id are the
/// ones the importer could not look up), then the smaller id.
pub(crate) fn outranks_for_name(candidate: &str, held: &str) -> bool {
    let key = |id: &str| (id.starts_with("Support"), std::cmp::Reverse(id.to_owned()));
    key(candidate) > key(held)
}

/// A totem monster's game base stats ([`BuildData::totems`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TotemDef {
    /// `MonsterVarieties.LifeMultiplier` as a factor (1.2 for the Ancestral Warrior's Slam Totem).
    pub life_multiplier: f64,
    /// Base Fire, Cold, Lightning and Chaos resistances of the variety's monster type.
    pub resistances: [f64; 4],
    /// `MonsterTypes.Armour` / `Evasion` as factors of the level's
    /// `DefaultMonsterStats.Armour` / `Evasion` (1 for the Spell Totem's armour).
    pub armour: f64,
    pub evasion: f64,
    /// `MonsterTypes.EnergyShieldFromLife` in percent of maximum Life.
    pub energy_shield_from_life: f64,
}

fn totem_defs(
    def: pobr_data::catalog::totem_varieties::TotemVarietiesDef,
    resistances: &pobr_data::catalog::MonsterResistancesDef,
) -> HashMap<String, TotemDef> {
    def.totems
        .into_iter()
        .map(|row| {
            let res = resistances
                .monsters
                .get(&row.monster_variety)
                .map_or([0.0; 4], |b| {
                    [b.fire, b.cold, b.lightning, b.chaos].map(f64::from)
                });
            (
                row.granted_effect,
                TotemDef {
                    life_multiplier: f64::from(row.life_multiplier) / 100.0,
                    resistances: res,
                    armour: f64::from(row.armour) / 100.0,
                    evasion: f64::from(row.evasion) / 100.0,
                    energy_shield_from_life: f64::from(row.energy_shield_from_life),
                },
            )
        })
        .collect()
}

/// One `stats` entry per text line. The tree export packs a node's lines into
/// a single newline-joined entry for some nodes (most keystones, some notables)
/// and writes one entry per line for the rest; every reader of `stats` parses
/// an entry as one modifier line, so a packed entry parsed as nothing.
/// Drops a node's native stat packet when this engine does not map every
/// stat in it ([`pobr_rules::ingest::passive::native_packet_known`]). Such a packet is
/// never used (the node is parsed from its text either way), so keeping it
/// would only hold dead data for the life of the [`BuildData`].
fn without_unmapped_native_packet(mut node: PassiveNodeDef) -> PassiveNodeDef {
    if node
        .native_stats
        .as_ref()
        .is_some_and(|packet| !pobr_rules::ingest::passive::native_packet_known(packet))
    {
        node.native_stats = None;
    }
    node
}

fn one_stat_per_line(mut node: PassiveNodeDef) -> PassiveNodeDef {
    if node.stats.iter().any(|stat| stat.contains('\n')) {
        node.stats = node
            .stats
            .iter()
            .flat_map(|stat| stat.lines())
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(String::from)
            .collect();
    }
    node
}

impl BuildData {
    /// Loads and projects every domain the orchestrator needs from an already-constructed [`GameData`].
    ///
    /// This is the only entry point that triggers [`GameData`] I/O; returns
    /// [`LoadError`] on failure (missing file / parse error). Callers should cache the
    /// return value rather than reloading the same version directory repeatedly.
    pub fn load(data: &GameData) -> Result<Self, LoadError> {
        data.validate_manifest()?;
        data.tree_version()?;
        // Pin report provenance alongside the immutable data used by this build.
        data.identity()?;
        let skill_type_table = data.skill_type_table()?.clone();
        let degraded = skill_type_table.diagnostics().to_vec();
        // A domain's file is released as soon as it is parsed (a data pack staged in memory to
        // release them; any other keeps its files): its bytes are not resident beside what
        // was parsed from them. Only files nothing reads after this load are released here.
        let passive_nodes = data
            .passive_nodes()?
            .into_iter()
            .map(|node| {
                (
                    node.skill,
                    one_stat_per_line(without_unmapped_native_packet(node)),
                )
            })
            .collect();
        data.release_domain("passive_tree.json");

        let skill_gems: HashMap<String, SkillGemDef> = data
            .skill_gems()?
            .into_iter()
            .map(|gem| (gem.id.clone(), gem))
            .collect();
        data.release_domain("skill_gems.json");

        let passive_classes = data.passive_tree_meta()?.classes;
        let class_attributes = passive_classes
            .iter()
            .map(|class| {
                (
                    class.name.clone(),
                    ClassBaseAttributes {
                        strength: class.base_str,
                        dexterity: class.base_dex,
                        intelligence: class.base_int,
                    },
                )
            })
            .collect();

        let granted_effects = data
            .granted_effects()?
            .into_iter()
            .map(|effect| (effect.id.clone(), effect))
            .collect();
        data.release_domain("granted_effects.json");

        let granted_effect_levels = data.granted_effect_levels()?.into_iter().collect();
        data.release_domain("granted_effect_levels.json");

        let skill_stat_sets: HashMap<String, SkillStatSetDef> = data
            .skill_stat_sets()?
            .into_iter()
            .map(|set| (set.effect_id.clone(), set))
            .collect();
        data.release_domain("granted_effect_stat_sets.json");
        let stat_sets_mark_hits = skill_stat_sets
            .values()
            .flat_map(|def| &def.sets)
            .any(|set| {
                set.implicit_stats
                    .iter()
                    .any(|stat| stat == pobr_rules::skill_env::STAT_IS_PROJECTILE)
            });

        // Quality stat slopes (overlay domain): missing file = empty table (quality produces no stats, backward compatible).
        let (gem_quality_stats, gem_quality_metadata) = data
            .gem_quality_stats()?
            .map(|def| {
                let stats = def
                    .effects
                    .into_iter()
                    .map(|e| (e.effect_id, e.stats))
                    .collect();
                (stats, def.metadata)
            })
            .unwrap_or_default();

        // Gem → effect links, indexed by primary effect id (the forward lookup key for meta
        // expansion). A gem comes with the game's link; an effect several gems grant is
        // indexed under the first of them. `overlay/gem_effects.json` holds the links of a
        // snapshot adapted before the adapter joined the game's `GemEffects` table, and
        // where it lists an effect its gem stands for it.
        let mut linked_gems: Vec<&SkillGemDef> = skill_gems.values().collect();
        linked_gems.sort_unstable_by(|a, b| a.id.cmp(&b.id));
        let mut gem_effects: HashMap<String, GemEffectDef> = HashMap::new();
        for gem in linked_gems {
            let Some(effect_id) = &gem.granted_effect_id else {
                continue;
            };
            gem_effects
                .entry(effect_id.clone())
                .or_insert_with(|| GemEffectDef {
                    gem_id: gem.id.clone(),
                    variant_id: gem.gem_effect_id.clone().unwrap_or_default(),
                    granted_effect_id: effect_id.clone(),
                    additional_granted_effect_ids: gem.additional_granted_effect_ids.clone(),
                    granted_effect_display_order: Vec::new(),
                    additional_stat_set_ids: Vec::new(),
                });
        }
        if let Some(def) = data.gem_effects()? {
            for link in def.gems {
                gem_effects.insert(link.granted_effect_id.clone(), link);
            }
        }

        let cost_types = data.cost_types()?;

        let all_bases = data.base_items()?;
        let mods = match data.mods() {
            Ok(mods) => mods,
            Err(LoadError::Io { source, .. }) if source.kind() == std::io::ErrorKind::NotFound => {
                Vec::new()
            }
            Err(error) => return Err(error),
        };
        let intrinsic_weapon_damage =
            equipment::intrinsic_weapon_damage_from_mods(&mods, &all_bases);
        let (affinities, affinity_tiers, affinity_types, affinity_mod_index) =
            match data.jewel_tables()? {
                Some(tables) if tables.affinities.is_some() => {
                    let affinity_tables = tables.affinities.expect("checked Some");
                    let index =
                        crate::calc_orchestrator::affinity::LazyAffinityModIndex::from_game_data(
                            data.clone(),
                            &affinity_tables,
                        );
                    let tiers = affinity_tables.tiers;
                    let types = affinity_tables.types;
                    let map = affinity_tables
                        .entries
                        .into_iter()
                        .map(|entry| (entry.id.clone(), entry))
                        .collect();
                    (map, tiers, types, Arc::new(index))
                }
                _ => (BTreeMap::new(), Vec::new(), Vec::new(), Arc::default()),
            };
        data.release_domain("jewel_tables.json");
        drop(mods);
        let base_item_names = all_bases
            .iter()
            .map(|b| (b.id.clone(), b.name.clone()))
            .collect();
        let mut base_items = HashMap::new();
        let mut alternative_armour_bases: HashMap<String, Vec<BaseItemDef>> = HashMap::new();
        for base in all_bases {
            let name = base.name.clone();
            if let Some(previous) = base_items.insert(name.clone(), base)
                && previous.armour.is_some()
            {
                alternative_armour_bases
                    .entry(name)
                    .or_default()
                    .push(previous);
            }
        }

        let mut ruleset = data.load_ruleset()?;
        let constants = runtime_constants_from(data, &mut ruleset)?;
        // Radius jewel tier table: overridden when the data-driven domain is Some, falls back to Default when None (equal to the JSON value-for-value).
        let jewel_radii = ruleset.jewel_radii.unwrap_or_default();
        // Rounding-precision exception table: missing overlay file = Default (no exception table).
        let high_precision = ruleset
            .high_precision_mods
            .map_or_default(HighPrecisionRules::from_def);

        // Local mod allowlist: degrades to the built-in fallback (matches the JSON
        // value-for-value) when the overlay file is missing (old data pack); every other
        // load/parse error still propagates as normal, never silenced.
        let local_mods = match data.local_mods() {
            Ok(def) => def,
            Err(LoadError::Io { ref source, .. })
                if source.kind() == std::io::ErrorKind::NotFound =>
            {
                LocalModsDef::default()
            }
            Err(e) => return Err(e),
        };

        // The same tolerance for the rules of item-granted skills: a data pack
        // without the file knows no base whose granted skills reserve nothing.
        let item_granted_skills = match data.item_granted_skills() {
            Ok(def) => def,
            Err(LoadError::Io { ref source, .. })
                if source.kind() == std::io::ErrorKind::NotFound =>
            {
                Default::default()
            }
            Err(e) => return Err(e),
        };
        let reservation_free_grant_bases = item_granted_skills
            .reservation_free_bases
            .into_iter()
            .collect();
        let item_granted_skill_variants = item_granted_skills.variants;

        // statmap data catalog (the data source for the default Data channel). `None`
        // when the overlay file is missing (old data pack) — the data channel misses
        // entirely; every other load/parse error still propagates as normal.
        let stat_map_catalog = data.skill_stat_map()?.map(|def| {
            Arc::new(StatMapCatalog::new(def).with_skill_type_table(skill_type_table.clone()))
        });

        // Built-in buff definitions: missing file = empty table (no built-in buff
        // expansion, backward compatible); every other load/parse error still propagates as normal.
        let buff_definitions = data.buff_definitions()?.map_or_default(|def| def.buffs);

        // Curse priority table: missing file = None (the consumer falls back to all
        // weights being 0); every other load/parse error still propagates as normal.
        let curse_priority = data.curse_priority()?;

        // config option catalog: missing file = `None` (the consumer falls back to the
        // fields populated on `BuildConfig` at import time); every other
        // load/parse error still propagates as normal.
        let config_catalog = ruleset.config_catalog.map(Arc::new);

        // Trigger config recognition index: seeded from PoBR-owned PoE2 meta rules,
        // with any optional legacy/user-patch `overlay/trigger_configs.json` layered on top.
        let mut trigger_configs: HashMap<String, TriggerConfigDef> =
            pobr_gamedata::domains::trigger_configs::owned_trigger_configs()
                .configs
                .into_iter()
                .flat_map(|config| {
                    config
                        .match_effect_ids
                        .clone()
                        .into_iter()
                        .map(move |id| (id, config.clone()))
                        .collect::<Vec<_>>()
                })
                .collect();
        if let Some(overlay) = data.trigger_configs()? {
            for config in overlay.configs {
                for id in &config.match_effect_ids {
                    trigger_configs.insert(id.clone(), config.clone());
                }
            }
        }

        // Minion / spectre definitions: minions get priority in the index, spectres fill
        // in the gaps (spectre key = metadata path, doesn't collide with minion id).
        // Missing file = empty table (no minions, backward compatible); every other
        // load/parse error still propagates as normal.
        let mut minions: HashMap<String, MinionDef> = HashMap::new();
        let resistances = data.monster_resistances()?;
        // Curated game rows until the adapter exports the totem tables; a data
        // pack without the file keeps the same rows (`TotemVarietiesDef::default`).
        let totems = totem_defs(
            match data.totem_varieties() {
                Ok(def) => def,
                Err(LoadError::Io { ref source, .. })
                    if source.kind() == std::io::ErrorKind::NotFound =>
                {
                    Default::default()
                }
                Err(e) => return Err(e),
            },
            &resistances,
        );
        let minion_def = |entry: &pobr_data::catalog::actors::MinionEntryDef| {
            let mut def = MinionDef::from_entry(entry);
            let variety = entry.monster_variety_id.as_deref().unwrap_or(&entry.id);
            if let Some(base) = resistances.monsters.get(variety) {
                def.fire_resist = f64::from(base.fire);
                def.cold_resist = f64::from(base.cold);
                def.lightning_resist = f64::from(base.lightning);
                def.chaos_resist = f64::from(base.chaos);
            }
            def
        };
        if let Some(spectres) = data.spectres()? {
            for entry in &spectres.minions {
                minions.insert(entry.id.clone(), minion_def(entry));
            }
        }
        if let Some(minion_defs) = data.minions()? {
            // minions overrides spectres on a shared id (they don't actually overlap in
            // practice; the override just guarantees minions-takes-priority semantics).
            for entry in &minion_defs.minions {
                minions.insert(entry.id.clone(), minion_def(entry));
            }
        }
        let augments = data
            .runes()?
            .map(|table| {
                table
                    .runes
                    .into_iter()
                    .map(|augment| (augment.name.clone(), augment))
                    .collect()
            })
            .unwrap_or_default();
        // The special entry slices (curated/derived/patched primary vs unmodified vendor fallback).
        let special_entries = ruleset.special_mods.unwrap_or_default();
        let (special_primary, special_vendor) =
            special_entries.split_at(ruleset.special_vendor_start.min(special_entries.len()));

        // Compiles the data-driven ModParser engine rules (the sole parser).
        // gamedata only loads the `mod_parser_rules.json` doc; compilation happens in
        // core (the I/O boundary). Missing doc (old data pack) = None (no parser: mods
        // are collected wholesale as Unsupported); compile failure still propagates as normal.
        let parser_rules = match data.mod_parser_rules()? {
            Some(doc) => Some(Arc::new(
                pobr_rules::parse::mod_parser::CompiledParserRules::compile_for_tables_with_vendor(
                    &doc,
                    special_primary,
                    special_vendor,
                    &constants.weapon_types,
                    skill_type_table.clone(),
                )
                .map_err(|e| LoadError::Overlay {
                    path: "overlay/mod_parser_rules.json".into(),
                    message: format!("parser rule compilation failed: {e}"),
                })?,
            )),
            None => None,
        };

        Ok(Self {
            skill_type_table,
            degraded,
            native_data_version: data.identity()?.data_version.clone(),
            passive_nodes,
            skill_gems,
            class_attributes,
            passive_classes,
            granted_effects,
            granted_effect_levels,
            skill_stat_sets,
            stat_sets_mark_hits,
            gem_quality_stats,
            gem_quality_metadata,
            gem_effects,
            cost_types,
            base_items,
            intrinsic_weapon_damage,
            alternative_armour_bases,
            base_item_names,
            constants: Arc::new(constants),
            jewel_radii,
            passive_jewels: data.passive_jewels()?.unwrap_or_default(),
            affinities,
            affinity_tiers,
            affinity_types,
            affinity_mod_index,
            local_mods,
            reservation_free_grant_bases,
            item_granted_skill_variants,
            stat_map_catalog,
            buff_definitions,
            curse_priority,
            config_catalog,
            trigger_configs,
            high_precision,
            minions,
            augments,
            parser_rules,
            totems,
            derived: DerivedIndexes::default(),
        })
    }

    /// Constructs an empty [`BuildData`] (no domain data at all; the local mod
    /// allowlist uses the built-in fallback — it's a classification rule rather than
    /// content data, and an empty table would break weapon-local stripping). Used for
    /// tests or the text-only path fallback.
    pub fn empty() -> Self {
        Self {
            skill_type_table: Default::default(),
            degraded: Vec::new(),
            native_data_version: None,
            passive_nodes: HashMap::new(),
            skill_gems: HashMap::new(),
            class_attributes: HashMap::new(),
            passive_classes: Vec::new(),
            granted_effects: HashMap::new(),
            granted_effect_levels: HashMap::new(),
            skill_stat_sets: HashMap::new(),
            stat_sets_mark_hits: false,
            gem_quality_stats: HashMap::new(),
            gem_quality_metadata: GemQualityMetadata::default(),
            gem_effects: HashMap::new(),
            cost_types: Vec::new(),
            base_items: HashMap::new(),
            intrinsic_weapon_damage: HashMap::new(),
            alternative_armour_bases: HashMap::new(),
            base_item_names: BTreeMap::new(),
            constants: Arc::default(),
            jewel_radii: JewelRadiiDef::default(),
            passive_jewels: Default::default(),
            affinities: BTreeMap::new(),
            affinity_tiers: Vec::new(),
            affinity_types: Vec::new(),
            affinity_mod_index: Arc::default(),
            local_mods: LocalModsDef::default(),
            reservation_free_grant_bases: HashSet::new(),
            item_granted_skill_variants: Vec::new(),
            stat_map_catalog: None,
            buff_definitions: Vec::new(),
            curse_priority: None,
            config_catalog: None,
            trigger_configs: HashMap::new(),
            high_precision: HighPrecisionRules::default(),
            minions: HashMap::new(),
            augments: HashMap::new(),
            parser_rules: None,
            totems: HashMap::new(),
            derived: DerivedIndexes::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn effect(id: &str, is_support: bool) -> pobr_data::catalog::GrantedEffectDef {
        pobr_data::catalog::GrantedEffectDef {
            id: id.into(),
            is_support,
            active_skill: None,
            displayed_name: None,
            cast_time: None,
            require_skill_types: vec![],
            add_skill_types: vec![],
            exclude_skill_types: vec![],
            cannot_be_supported: false,
            support_gems_only: false,
            stat_set: None,
            additional_stat_set_ids: vec![],
            cost_types: vec![],
            minion_list: vec![],
            add_minion_list: vec![],
            minion_uses: vec![],
            minion_has_item_set: false,
            ignore_minion_types: false,
            weapon_restrictions: vec![],
            support_weapon_restrictions: vec![],
            skill_types: vec![],
        }
    }

    /// `Unleash` names two effects. The pick must not depend on the order a map
    /// iterates in, which differs between processes: build the table from many
    /// differently seeded maps and require one answer.
    #[test]
    fn a_name_two_effects_share_resolves_the_same_way_every_time() {
        let ids = [
            ("UnleashPlayer", false),
            ("SupportUnleashPlayer", true),
            ("BlasphemyPlayer", false),
            ("SupportBlasphemyPlayer", true),
            ("DoLiterallyNothing", false),
            ("DoLiterallyNothingPlayer", false),
            ("FirebolPlayer", false),
        ];
        for _ in 0..40 {
            let mut data = BuildData::empty();
            for (id, support) in ids {
                data.granted_effects.insert(id.into(), effect(id, support));
            }
            let lookup = data.effect_id_by_normalized_name();
            assert_eq!(lookup["unleash"], "SupportUnleashPlayer");
            assert_eq!(lookup["blasphemy"], "SupportBlasphemyPlayer");
            assert_eq!(lookup["doliterallynothing"], "DoLiterallyNothing");
            assert_eq!(lookup["firebol"], "FirebolPlayer");
        }
    }

    #[test]
    fn live_support_display_name_overrides_non_live_stem_while_keeping_legacy_stem() {
        let mut data = BuildData::empty();
        data.granted_effects.insert(
            "SupportBlindPlayer".into(),
            effect("SupportBlindPlayer", true),
        );
        data.granted_effects.insert(
            "SupportSurpriseAttackPlayer".into(),
            effect("SupportSurpriseAttackPlayer", true),
        );
        data.base_item_names.insert(
            "Metadata/Items/Gems/SupportGemBlind".into(),
            "Surprise Attack".into(),
        );
        data.skill_gems.insert(
            "Metadata/Items/Gems/SupportGemBlind".into(),
            SkillGemDef {
                id: "Metadata/Items/Gems/SupportGemBlind".into(),
                gem_type: Some(1),
                gem_colour: Some(2),
                min_level_req: 1,
                str_pct: 0,
                dex_pct: 100,
                int_pct: 0,
                is_support: true,
                gem_effect_id: Some("BlindSupport".into()),
                granted_effect_id: Some("SupportBlindPlayer".into()),
                additional_granted_effect_ids: vec![],
                gem_tags: vec!["support".into()],
                level_requirements: vec![],
            },
        );
        let lookup = data.effect_id_by_normalized_name();
        assert_eq!(lookup["surpriseattack"], "SupportBlindPlayer");
        assert_eq!(lookup["blind"], "SupportBlindPlayer");
    }

    #[test]
    fn live_active_gem_display_name_overrides_secondary_stem_while_ambiguous_keeps_stem() {
        let mut data = BuildData::empty();
        for (id, sup) in [
            ("FireTrapPlayer", false),
            ("FireTrapThrowPlayer", false),
            ("SparkPlayer", false),
            ("UniqueEarthboundTriggeredSparkPlayer", false),
            ("UnleashPlayer", false),
            ("SupportUnleashPlayer", true),
        ] {
            data.granted_effects.insert(id.into(), effect(id, sup));
        }
        let gem = |id: &str, sup: bool, ge: &str| SkillGemDef {
            id: id.into(),
            gem_type: Some(1),
            gem_colour: Some(2),
            min_level_req: 1,
            str_pct: 0,
            dex_pct: 50,
            int_pct: 50,
            is_support: sup,
            gem_effect_id: None,
            granted_effect_id: Some(ge.into()),
            additional_granted_effect_ids: vec![],
            gem_tags: vec![],
            level_requirements: vec![],
        };
        data.base_item_names.insert(
            "Metadata/Items/Gems/SkillGemFireTrap".into(),
            "Fire Trap".into(),
        );
        data.skill_gems.insert(
            "Metadata/Items/Gems/SkillGemFireTrap".into(),
            gem(
                "Metadata/Items/Gems/SkillGemFireTrap",
                false,
                "FireTrapThrowPlayer",
            ),
        );
        data.base_item_names
            .insert("Metadata/Items/Gems/SkillGemSpark".into(), "Spark".into());
        data.skill_gems.insert(
            "Metadata/Items/Gems/SkillGemSpark".into(),
            gem("Metadata/Items/Gems/SkillGemSpark", false, "SparkPlayer"),
        );
        data.base_item_names.insert(
            "Metadata/Items/Gem/SkillGemUniqueEarthboundTriggeredSpark".into(),
            "Spark".into(),
        );
        data.skill_gems.insert(
            "Metadata/Items/Gem/SkillGemUniqueEarthboundTriggeredSpark".into(),
            gem(
                "Metadata/Items/Gem/SkillGemUniqueEarthboundTriggeredSpark",
                false,
                "UniqueEarthboundTriggeredSparkPlayer",
            ),
        );
        data.base_item_names.insert(
            "Metadata/Items/Gem/SkillGemAscendancyUnleash".into(),
            "Unleash".into(),
        );
        data.skill_gems.insert(
            "Metadata/Items/Gem/SkillGemAscendancyUnleash".into(),
            gem(
                "Metadata/Items/Gem/SkillGemAscendancyUnleash",
                false,
                "UnleashPlayer",
            ),
        );
        data.base_item_names.insert(
            "Metadata/Items/Gems/SupportGemUnleash".into(),
            "Unleash".into(),
        );
        data.skill_gems.insert(
            "Metadata/Items/Gems/SupportGemUnleash".into(),
            gem(
                "Metadata/Items/Gems/SupportGemUnleash",
                true,
                "SupportUnleashPlayer",
            ),
        );
        let lookup = data.effect_id_by_normalized_name();
        assert_eq!(lookup["firetrap"], "FireTrapThrowPlayer");
        assert_eq!(lookup["spark"], "SparkPlayer");
        assert_eq!(lookup["unleash"], "SupportUnleashPlayer");
    }

    #[test]
    fn build_data_compiles_skill_types_per_package() {
        use pobr_calc::{CalcConfig, ModTag};
        use pobr_data::skill::SkillTypes;
        use pobr_rules::parse::mod_parser::parse_mod_engine;

        let root = pobr_rules::parse::mod_parser::synthetic_pack_dir();
        let source = GameData::new(&root);
        let mut manifest = source.manifest().unwrap();
        let mut files: BTreeMap<String, Vec<u8>> = manifest
            .files
            .keys()
            .filter(|name| !name.starts_with("i18n/"))
            .map(|name| (name.clone(), std::fs::read(root.join(name)).unwrap()))
            .collect();
        let rules_path = "overlay/mod_parser_rules.json";
        let mut doc: serde_json::Value = serde_json::from_slice(&files[rules_path]).unwrap();
        doc["tag_phrases"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({
                "pattern": "for echo skills",
                "tags": [{"type": "SkillType", "skill_type": "SyntheticEcho"}]
            }));
        files.insert(rules_path.into(), serde_json::to_vec(&doc).unwrap());

        let mut rows = source.active_skill_types().unwrap();
        let mut complete_files = files.clone();
        rows.retain(|row| row.id != "Companion");
        for (i, row) in rows.iter_mut().enumerate() {
            row.index = i as u32 + 1;
        }
        files.insert(
            "base/active_skill_types.json".into(),
            serde_json::to_vec(&rows).unwrap(),
        );
        // This synthetic package exercises loading, independently of snapshot seals.
        manifest.schema_version = 2;
        manifest.files.clear();
        files.insert(
            "manifest.json".into(),
            serde_json::to_vec(&manifest).unwrap(),
        );
        complete_files.insert("manifest.json".into(), files["manifest.json"].clone());
        let complete = BuildData::load(&GameData::from_memory(complete_files)).unwrap();
        let degraded = BuildData::load(&GameData::from_memory(files)).unwrap();
        assert!(complete.degraded.is_empty());
        assert_eq!(
            degraded.degraded,
            ["active_skill_types: missing engine type \"Companion\"; it matches no installed type"]
        );
        let companion = |data: &BuildData| {
            CalcConfig::new()
                .with_skill_type_table(data.skill_type_table.clone())
                .with_skill_types(SkillTypes::COMPANION)
                .skill_types_intersect(SkillTypes::COMPANION)
        };
        assert!(companion(&complete));
        assert!(!companion(&degraded));

        let echo_rule = |data: &BuildData| {
            let rules = data.parser_rules.as_deref().unwrap();
            let outcome = parse_mod_engine("10% increased Damage for Echo Skills", rules);
            assert!(outcome.is_complete(), "{outcome:?}");
            let echo = data.skill_type_table.from_name("SyntheticEcho").unwrap();
            assert_eq!(outcome.mods[0].tags, [ModTag::SkillTypes(echo.clone())]);
            echo
        };
        let complete_echo = echo_rule(&complete);
        assert_ne!(complete_echo, echo_rule(&degraded));
        assert_eq!(complete_echo, echo_rule(&complete));
    }

    /// T5.5 (final contract C1): statSet form selection — `set_index` selects a set by
    /// vendor's export index; None / a miss falls back to the primary set (conservative).
    #[test]
    fn effect_stats_selects_stat_set_by_vendor_index() {
        use pobr_data::catalog::{SkillDamageStat, SkillStatSetLevel, StatSetDef};
        fn set(set_id: &str, vendor_idx: Option<u32>, stat: &str, value: f64) -> StatSetDef {
            StatSetDef {
                set_id: set_id.into(),
                label: None,
                vendor_set_index: vendor_idx,
                base_effectiveness: 0.0,
                user_level_scaling: None,
                constant_stats: Vec::new(),
                skill_attack_speed_more: None,
                dot_flags: Default::default(),
                explode_corpse: false,
                implicit_stats: Vec::new(),
                levels: vec![SkillStatSetLevel {
                    gem_level: 1,
                    damage_multiplier: 1.0,
                    stats: vec![SkillDamageStat {
                        stat: stat.into(),
                        value,
                    }],
                    per_effectiveness: Vec::new(),
                }],
            }
        }
        let mut skill_stat_sets = HashMap::new();
        skill_stat_sets.insert(
            "Synth".to_string(),
            pobr_data::catalog::SkillStatSetDef {
                effect_id: "Synth".into(),
                sets: vec![
                    set("SynthMain", Some(1), "spell_minimum_base_fire_damage", 10.0),
                    set("SynthAlt", Some(2), "spell_minimum_base_cold_damage", 99.0),
                ],
            },
        );
        let bd = BuildData {
            skill_stat_sets,
            ..BuildData::empty()
        };
        // Default (None) → the primary set.
        let main = bd.effect_stats("Synth", 1, 0, None);
        assert_eq!(main.base[0].stat, "spell_minimum_base_fire_damage");
        // statSetIndex=2 → the secondary set at vendor index 2 (XML parse → consume round trip).
        let alt = bd.effect_stats("Synth", 1, 0, Some(2));
        assert_eq!(alt.base[0].stat, "spell_minimum_base_cold_damage");
        assert_eq!(alt.base[0].value, 99.0);
        // Index miss (not exported by vendor / out of range) → falls back to the primary set, no wrong pick.
        let miss = bd.effect_stats("Synth", 1, 0, Some(7));
        assert_eq!(miss.base[0].stat, "spell_minimum_base_fire_damage");
        // Same semantics through the resolve chain: Synth isn't in the granted_effects
        // table (resolve returns None); the select path is already covered by
        // effect_stats — this just anchors that the signature is usable.
        assert!(
            bd.resolve_skill_level_with_set("Synth", 1, Some(2))
                .is_none()
        );
    }

    /// The unselected-set snapshot — the selection determination matches effect_stats;
    /// vendor-unexported sets are excluded; the quality segment is stacked per set
    /// (truncated); same stats add together, deterministic lexical order.
    #[test]
    fn unselected_set_stats_snapshot_semantics() {
        use pobr_data::catalog::{QualityStat, SkillDamageStat, SkillStatSetLevel, StatSetDef};
        fn set(
            set_id: &str,
            vendor_idx: Option<u32>,
            level_stats: Vec<(&str, f64)>,
            constant_stats: Vec<(&str, f64)>,
        ) -> StatSetDef {
            let ds = |v: Vec<(&str, f64)>| {
                v.into_iter()
                    .map(|(stat, value)| SkillDamageStat {
                        stat: stat.into(),
                        value,
                    })
                    .collect::<Vec<_>>()
            };
            StatSetDef {
                set_id: set_id.into(),
                label: None,
                vendor_set_index: vendor_idx,
                base_effectiveness: 0.0,
                user_level_scaling: None,
                constant_stats: ds(constant_stats),
                skill_attack_speed_more: None,
                dot_flags: Default::default(),
                explode_corpse: false,
                implicit_stats: Vec::new(),
                levels: vec![SkillStatSetLevel {
                    gem_level: 1,
                    damage_multiplier: 1.0,
                    stats: ds(level_stats),
                    per_effectiveness: Vec::new(),
                }],
            }
        }
        let mut bd = BuildData::empty();
        bd.skill_stat_sets.insert(
            "Synth".to_string(),
            pobr_data::catalog::SkillStatSetDef {
                effect_id: "Synth".into(),
                sets: vec![
                    set("SynthMain", Some(1), vec![("alpha", 10.0)], vec![]),
                    // The per-level row and the constant share a stat (beta) → added together to 5+2=7.
                    set(
                        "SynthAlt",
                        Some(2),
                        vec![("beta", 5.0)],
                        vec![("beta", 2.0), ("gamma", 1.0)],
                    ),
                    // Not exported by vendor (skipped by template curation) → excluded from global merge.
                    set("SynthHidden", None, vec![("hidden", 99.0)], vec![]),
                ],
            },
        );
        // The quality table is shared per effect: it's stacked first for unselected sets too (trunc(0.55×19)=10).
        bd.gem_quality_stats.insert(
            "Synth".into(),
            vec![QualityStat {
                stat: "beta".into(),
                per_quality_rate: 0.55,
                alt: false,
            }],
        );

        // Default (None) → the primary set is selected, unselected = only SynthAlt (Hidden excluded).
        let unsel = bd.unselected_set_stats("Synth", 1, 19, None);
        assert_eq!(unsel.len(), 1);
        assert_eq!(unsel[0].set_key, "2");
        assert_eq!(unsel[0].set_id, "SynthAlt");
        // beta = quality 10 + per-level 5 + constant 2 = 17; gamma = 1; lexical order.
        assert_eq!(
            unsel[0]
                .stats
                .iter()
                .map(|s| (s.stat.as_str(), s.value))
                .collect::<Vec<_>>(),
            vec![("beta", 17.0), ("gamma", 1.0)]
        );

        // Explicitly selecting set 2 → unselected = the primary set (quality is stacked into its snapshot too).
        let unsel = bd.unselected_set_stats("Synth", 1, 0, Some(2));
        assert_eq!(unsel.len(), 1);
        assert_eq!(unsel[0].set_key, "1");
        assert_eq!(unsel[0].set_id, "SynthMain");
        assert_eq!(
            unsel[0]
                .stats
                .iter()
                .map(|s| (s.stat.as_str(), s.value))
                .collect::<Vec<_>>(),
            vec![("alpha", 10.0)]
        );

        // Index miss (out of range) → selection falls back to the primary set, unselected matches the default case; unknown effect → empty.
        assert_eq!(
            bd.unselected_set_stats("Synth", 1, 19, Some(7)),
            bd.unselected_set_stats("Synth", 1, 19, None)
        );
        assert!(bd.unselected_set_stats("NoSuch", 1, 20, None).is_empty());
    }

    #[test]
    fn synthetic_pack_links_skills_equipment_and_tree() {
        let data = crate::synthetic_build_data();
        assert!(data.degraded.is_empty(), "{:?}", data.degraded);
        assert_eq!(data.passive_nodes.len(), 20);
        assert_eq!(data.passive_nodes[&3].connections, [2, 4]);
        assert_eq!(
            data.base_items
                .values()
                .filter(|base| base.mod_domain == 1)
                .count(),
            5
        );
        assert_eq!(data.weapon_base("Pebble Maul").unwrap().physical_max, 19);
        assert_eq!(data.armour_base("Moonglass Cap").unwrap().armour, 37);
        assert_eq!(data.armour_base("Stardust Coat").unwrap().evasion, 42);
        assert_eq!(
            data.gem_effects["MoonBolt"].gem_id,
            "Synthetic/Gems/MoonBolt"
        );
        for (skill, expected) in [("MoonBolt", true), ("PebbleStrike", false)] {
            let group = crate::SocketGroup::new()
                .with_gem_skill(skill, 1)
                .with_gem_skill("EchoLesson", 1);
            let result = crate::support::judge_group_supports(&group, &data, skill, true);
            assert_eq!(
                result
                    .compatible
                    .iter()
                    .any(|support| support.effect_id == "EchoLesson"),
                expected
            );
        }
    }

    #[test]
    fn classifies_support_gem() {
        let bd = crate::synthetic_build_data();
        // Pick any known support gem and any active gem to assert classification.
        assert_eq!(bd.is_support_gem("Synthetic/Gems/EchoLesson"), Some(true));
        assert_eq!(bd.is_support_gem("Synthetic/Gems/MoonBolt"), Some(false));
        assert_eq!(bd.is_support_gem("Metadata/Items/Gem/DoesNotExist"), None);
    }
}
