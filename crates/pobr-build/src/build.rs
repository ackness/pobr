//! `Build`: in-memory state of a PoB Build.
//!
//! Aggregates all the calculable inputs of a build: character basics (level / class /
//! ascendancy), passive tree ([`PassiveTreeSpec`]), equipment ([`Item`] keyed by
//! [`EquipmentSlot`]), skill gem groups ([`SocketGroup`]), Build-level config
//! ([`BuildConfig`]), and the current view ([`ViewMode`]).
//!
//! Types are always the REAL authoritative definitions (`pobr_data`'s `PassiveTreeSpec` /
//! `Item` / `ViewMode`). `SocketGroup` is this crate's simplified equivalent (no
//! dependency on SANDBOX-only types), carrying the stable id and enabled state of an
//! "active skill + support gems" group.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

use pobr_data::build_config::ViewMode;
use pobr_data::item::{EquipmentSlot, Item, LimbSlot, SquireSlot};
use pobr_data::passive_tree::PassiveTreeSpec;

use crate::build_config::BuildConfig;

/// A granted-effect reference for one gem (`<Gem skillId>` + `<Gem level>` +
/// `<Gem quality>` + `<Gem statSetIndex>`), active or support. Classified by the calc
/// side using the data table (`is_support`).
///
/// Contract C4 scope: `quality` is the T1 share (default 0 = no quality),
/// `stat_set_index` is the T5 share (form selection).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GemSkillRef {
    /// Disabled gems remain editable but supply no effects to calculations.
    pub enabled: bool,
    /// Number of simultaneous instances (`Gem.count`) used by Full DPS and
    /// `MultipleReservation` Spirit reservation; omitted uses the skill default.
    pub count: Option<f64>,
    /// Saved primary/secondary global-effect switches, preserved on export.
    pub enable_global_1: Option<bool>,
    pub enable_global_2: Option<bool>,
    /// Granted effect id (PoB `<Gem skillId>`, e.g. `SupportAddedLightningDamagePlayer`).
    pub skill_id: String,
    /// Gem level (PoB `<Gem level>`).
    pub gem_level: u32,
    /// Prepared alternate-weapon-set global levels; never part of the imported gem.
    pub global_level_bonus: Option<u32>,
    /// Gem quality (PoB `<Gem quality>`, 0-23; 0 = no quality). The consumer applies the
    /// quality stat as `trunc(per_quality_rate × quality)` (see `BuildData::effect_stats`,
    /// matching PoB2 CalcTools.lua `buildSkillInstanceStats`).
    pub quality: u32,
    /// statSet form selection (PoB `<Gem statSetIndex>`, **1-based**, indexes the
    /// statSets list exported by PoB2 = `StatSetDef::vendor_set_index` semantics; vendor
    /// SkillsTab.lua:354 reads / :489 writes). `None` = unspecified (defaults to the
    /// primary set; PoB2 serializes the default state as the literal `"nil"`, which
    /// parsing normalizes to `None`). `statSetIndexCalcs` (a separate selection on the
    /// calcs page) is not handled and is ignored by the parser.
    pub stat_set_index: Option<u32>,
    /// Per-grantedEffect statSet selections (`PoB <StatSetIndex grantedEffect="X" index="N"/>`,
    /// **1-based**). Empty when omitted; takes priority over `stat_set_index` for exact effect ids.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub stat_set_indexes: std::collections::BTreeMap<String, u32>,
    /// PoB `<Gem gemId>` for unresolved gems or to disambiguate event entries.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_gem_id: Option<String>,
    /// PoB `<Gem nameSpec>` used to resolve a slot without a known effect or gem id,
    /// such as a lineage support recorded by display name only.
    pub name_spec: Option<String>,
    /// Whether the gem is corrupted (PoB `<Gem corrupted>`). What corruption did
    /// to its level is already in `gem_level`; this is the state that "all
    /// Corrupted Skill Gems" modifiers test.
    pub corrupted: bool,
    /// The monster a minion gem summons, when the player chooses it (PoB `<Gem
    /// skillMinion>`, a monster variety id such as
    /// `Metadata/Monsters/Quadrilla/Quadrilla`). A Companion's beast and a
    /// Spectre's monster set the Spirit the gem reserves.
    pub minion: Option<String>,
    /// Which of its monster's skills the minion uses (PoB `<Gem
    /// skillMinionSkill>`, counting from 1); `None` is the first.
    pub minion_skill: Option<u32>,
}

impl GemSkillRef {
    /// Resolves the stat-set index only for an explicit `<StatSetIndex>` entry
    /// or an exact primary-effect `skill_id` match.
    pub fn stat_set_index_for_exact(&self, effect_id: &str) -> Option<u32> {
        pobr_rules::skill_env::resolve_gem_stat_set_index(
            &self.skill_id,
            self.stat_set_index,
            Some(&self.stat_set_indexes),
            effect_id,
            false,
        )
    }
}

impl Default for GemSkillRef {
    fn default() -> Self {
        Self {
            enabled: true,
            count: None,
            enable_global_1: None,
            enable_global_2: None,
            skill_id: String::new(),
            gem_level: 0,
            global_level_bonus: None,
            quality: 0,
            stat_set_index: None,
            stat_set_indexes: std::collections::BTreeMap::new(),
            base_gem_id: None,
            name_spec: None,
            corrupted: false,
            minion: None,
            minion_skill: None,
        }
    }
}

/// A group of skill gems in the same socket (active skill + its supports). A simplified
/// equivalent represented by stable gem ids.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SocketGroup {
    /// Include all enabled active effects in the optional Full DPS calculation.
    pub include_in_full_dps: bool,
    /// Overrides each gem's instance count (`Skill.groupCount`).
    pub group_count: Option<f64>,
    /// Exclusive weapon-set binding (1/2/3); None follows the active item set
    /// (unless `weapon_set_mask` restricts to a subset of sets).
    /// A skill a weapon grants is bound to that weapon's set.
    pub weapon_set: Option<u8>,
    /// Multi-set availability mask `[set1, set2, set3]` when a group is enabled
    /// in a non-trivial subset of sets (e.g. Set 1 and Set 3, or none).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weapon_set_mask: Option<[bool; 3]>,
    /// PoB `<Skill source>` (item-granted skills use `Item:<id>:<name>`). `None` means a
    /// regular skill group the user created manually; the orchestrator uses this to tell
    /// manual groups apart from granted ones in the same slot with the same skill.
    pub source: Option<String>,
    /// Which slot it's socketed in (e.g. `"weapon1"`). `None` means unspecified / a
    /// slotless source such as a soul core.
    pub slot: Option<String>,
    /// Whether this group participates in the calculation (PoB lets each group be
    /// enabled/disabled individually).
    pub enabled: bool,
    /// Stable gem ids for this group (active skill first, then support gems; matches
    /// PoB's Gem list order).
    pub gem_ids: Vec<String>,
    /// The active skill's granted effect id (PoB `<Gem skillId>`, e.g.
    /// `ExplosiveGrenadePlayer`), used to look up this skill's per-level parameters
    /// (cast/attack time, cost, cooldown). `None` = unknown.
    pub active_skill_id: Option<String>,
    /// The active skill gem's level (PoB `<Gem level>`), used to index the per-level
    /// parameter arrays.
    pub active_gem_level: Option<u32>,
    /// The active skill gem's quality (PoB `<Gem quality>`), kept in sync with
    /// [`GemSkillRef::quality`] (T1.4: the data-fetch side actually looks up quality via
    /// `gem_skills`; this field exists to keep the builder/snapshot views consistent).
    pub active_gem_quality: Option<u32>,
    /// Granted-effect references for **every gem** in this group (in PoB Gem
    /// list order, active and support included); used to resolve support gems' per-level
    /// stats (multipliers/added damage) and inject them into the supported skill.
    pub gem_skills: Vec<GemSkillRef>,
    /// Gem levels before corruption or another weapon set adjusts skill levels.
    /// Added skill levels do not raise the gems' attribute requirements.
    pub gem_requirement_levels: Vec<u32>,
    /// PoB `<Skill mainActiveSkill="N">` (**1-based**): indexes each gem's non-support
    /// effects in granted-effect display order, preserving the group’s gem order.
    /// Effects granted by support gems also count. `None` selects the first effect;
    /// an invalid explicit ordinal is not clamped or replaced with another skill.
    pub main_active_skill: Option<usize>,
    /// The skill of this group that an item grants without reservation: the
    /// Lament, Portent and Absent Amulets waive the Spirit their granted skill
    /// reserves as a gem. A build does not state this; the calculation works
    /// it out from the items when it prepares the build
    /// (`calc_orchestrator::granted_skills`).
    pub reservation_free_skill: Option<String>,
    /// The level an item grants this group's first skill at (`Grants Skill:
    /// Level N X`): the skill is used at the highest level up to it whose
    /// character level and attribute requirements the character meets. A
    /// build does not state this either; the calculation works it out from
    /// the items when it prepares the build
    /// (`calc_orchestrator::granted_skills`).
    pub granted_level: Option<u32>,
}

impl SocketGroup {
    /// Whether the group can be used with this equipment/passive context.
    /// Independent of user enablement: persistent effects may span weapon sets.
    pub fn active_in_weapon_set(&self, set: WeaponSet) -> bool {
        if let Some(number) = self.weapon_set {
            return number == set.number();
        }
        if let Some(mask) = self.weapon_set_mask {
            return mask[set.index()];
        }
        true
    }

    /// Availability across `[set1, set2, set3]` for calculation-time weapon set
    /// evaluation (`weapon_set` takes precedence when a `selected != held`
    /// projection retains the XML-declared `weapon_set_mask` for export).
    pub fn weapon_set_availability(&self) -> [bool; 3] {
        if let Some(number) = self.weapon_set {
            return [1, 2, 3].map(|set| set == number);
        }
        if let Some(mask) = self.weapon_set_mask {
            return mask;
        }
        [true, true, true]
    }

    /// Whether the active skills are socketed gems rather than granted by equipment.
    pub fn from_gem(&self) -> bool {
        self.source.as_deref().is_none_or(str::is_empty)
    }

    /// The `GemInput` view of this group's gem list (the engine-semantics adapter:
    /// every pobr-build caller that feeds a group into `pobr_rules::skill_env`
    /// functions builds this list; collecting it into a Vec keeps the borrow local).
    pub fn gem_inputs(&self) -> Vec<pobr_rules::skill_env::GemInput> {
        self.gem_skills
            .iter()
            .map(|g| pobr_rules::skill_env::GemInput {
                skill_id: g.skill_id.clone(),
                gem_level: g.gem_level,
                global_level_bonus: g.global_level_bonus,
                quality: g.quality,
                stat_set_index: g.stat_set_index,
                stat_set_indexes: g.stat_set_indexes.clone(),
                corrupted: g.corrupted,
                minion: g.minion.clone(),
                minion_skill: g.minion_skill,
                count: self.group_count.filter(|c| c.is_finite()).or(g.count),
            })
            .collect()
    }

    /// The `EnabledGroup` view (pairs with [`Self::gem_inputs`]'s Vec; the borrow
    /// lives as long as that Vec is alive).
    pub fn enabled_group<'a>(
        &'a self,
        gems: &'a [pobr_rules::skill_env::GemInput],
    ) -> pobr_rules::skill_env::EnabledGroup<'a> {
        pobr_rules::skill_env::EnabledGroup {
            gems,
            equipped_weapon_classes: None,
            active_in_weapon_set: true,
            from_gem: self.from_gem(),
            slot: self.slot.as_deref(),
            active_skill_id: self.active_skill_id.as_deref(),
            active_gem_level: self.active_gem_level.unwrap_or(1),
            reservation_free_skill: self.reservation_free_skill.as_deref(),
        }
    }

    /// Whether `skill_id` in this group is delegated to Summon Squire (`SquireCompanionSupport`).
    pub(crate) fn is_used_by_squire(
        &self,
        data: &(impl pobr_rules::skill_env::EffectLookup + ?Sized),
        skill_id: &str,
    ) -> bool {
        let gems = self.gem_inputs();
        pobr_rules::skill_env::is_used_by_squire(&self.enabled_group(&gems), data, skill_id)
    }

    pub fn new() -> Self {
        Self {
            include_in_full_dps: false,
            group_count: None,
            weapon_set: None,
            weapon_set_mask: None,
            source: None,
            slot: None,
            enabled: true,
            gem_ids: Vec::new(),
            active_skill_id: None,
            active_gem_level: None,
            active_gem_quality: None,
            gem_skills: Vec::new(),
            gem_requirement_levels: Vec::new(),
            main_active_skill: None,
            reservation_free_skill: None,
            granted_level: None,
        }
    }

    pub fn with_slot(mut self, slot: impl Into<String>) -> Self {
        self.slot = Some(slot.into());
        self
    }

    pub fn with_source(mut self, source: impl Into<String>) -> Self {
        self.source = Some(source.into());
        self
    }

    pub fn with_gem(mut self, gem_id: impl Into<String>) -> Self {
        self.gem_ids.push(gem_id.into());
        self
    }

    pub fn with_enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Sets the active skill's granted effect id + gem level (the key for looking up
    /// per-level parameters).
    pub fn with_active_skill(mut self, skill_id: impl Into<String>, gem_level: u32) -> Self {
        self.active_skill_id = Some(skill_id.into());
        self.active_gem_level = Some(gem_level);
        self
    }

    /// Appends a granted-effect reference for a gem (active or support; in PoB Gem list
    /// order). Quality defaults to 0 (no quality); use
    /// [`Self::with_gem_skill_quality`] to set it.
    pub fn with_gem_skill(self, skill_id: impl Into<String>, gem_level: u32) -> Self {
        self.with_gem_skill_quality(skill_id, gem_level, 0)
    }

    /// Appends a granted-effect reference for a gem with quality (T1.4, contract C4).
    pub fn with_gem_skill_quality(
        mut self,
        skill_id: impl Into<String>,
        gem_level: u32,
        quality: u32,
    ) -> Self {
        self.gem_skills.push(GemSkillRef {
            skill_id: skill_id.into(),
            gem_level,
            quality,
            stat_set_index: None,
            stat_set_indexes: std::collections::BTreeMap::new(),
            name_spec: None,
            corrupted: false,
            minion: None,
            minion_skill: None,
            ..Default::default()
        });
        self
    }

    /// Appends a granted-effect reference for a gem with a statSet form selection (T5.4, contract C4).
    pub fn with_gem_skill_stat_set(
        mut self,
        skill_id: impl Into<String>,
        gem_level: u32,
        stat_set_index: u32,
    ) -> Self {
        self.gem_skills.push(GemSkillRef {
            skill_id: skill_id.into(),
            gem_level,
            quality: 0,
            stat_set_index: Some(stat_set_index),
            name_spec: None,
            corrupted: false,
            minion: None,
            minion_skill: None,
            ..Default::default()
        });
        self
    }

    /// Sets PoB `mainActiveSkill` (1-based, including each gem's additional active effects).
    pub fn with_main_active_skill(mut self, n: usize) -> Self {
        self.main_active_skill = Some(n);
        self
    }
}

/// Character identity (a subset of the header fields in PoB Build XML's `<Build>`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CharacterIdentity {
    pub level: u32,
    pub class_name: String,
    pub ascendancy_name: String,
}

/// Geometric expansion input for a radius jewel.
///
/// PoB2's `... Passive Skills in Radius also grant <mod>` mods need to inject a global
/// mod scaled by the count of matching **allocated** nodes within the jewel socket's
/// radius times the granted value. This struct carries the minimum info that geometry
/// needs: the tree node id the socket sits on, the radius tier text (`Radius:` line),
/// and the `also grant` lines (raw text, expanded line by line downstream).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RadiusJewel {
    /// The `skill` id of the tree socket the jewel sits in (`<Socket nodeId>`).
    pub socket_node: u32,
    /// Radius tier from the upgrade, explicit radius or known base/affinity.
    /// Unknown radii keep the existing Large fallback.
    pub radius_label: Option<String>,
    /// `... Passive Skills in Radius also grant <mod>` lines (raw text, including the
    /// node-type prefix).
    pub grant_lines: Vec<String>,
    /// Signed effect of Notable Passive Skills in Radius. The last increase
    /// and last reduction on a jewel combine before scaling the node.
    pub notable_effect_inc: i32,
    /// Signed local small-passive effect, additive with global small-passive effect.
    pub small_effect_inc: i32,
    /// Normalized active modifier lines for allocation and conquest consumers.
    pub tree_texts: Vec<String>,
    /// Observed alternate passive IDs by original notable skill, bound to this jewel.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub timeless_choices: BTreeMap<u32, String>,
    /// The jewel's rarity and corruption, and the kind of socket it sits in:
    /// what an effect on "Jewel Socket Passive Skills containing Corrupted
    /// Rare Jewels" asks of a jewel before it scales what the jewel grants.
    pub rarity: pobr_data::item::ItemRarity,
    pub corrupted: bool,
    pub socket: JewelSocket,
}

/// Where a jewel is socketed. Effects on "Jewel Socket Passive Skills" (The
/// Adorned) reach only the tree's own sockets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JewelSocket {
    /// One of the passive tree's own jewel sockets, allocated.
    Tree,
    /// The socket of the allocated passive with this id. The selected tree
    /// says what it is: a jewel socket, as [`JewelSocket::Tree`], or a passive
    /// skill that holds a socket, as the Lich's Crystalline Phylactery ("Can
    /// Socket a non-Unique Basic Jewel into the Phylactery"), which is not a
    /// "Jewel Socket Passive Skill" and scales the jewel by its own "increased
    /// Effect of bonuses gained from Socketed Jewel"
    /// (`calc_orchestrator::collect::jewel_socket_increase`).
    Node(u32),
    /// A socket an item or another jewel grants: a Sinister socket, or a
    /// notable that holds a socket.
    Granted,
    /// Outside the tree: an equipment jewel socket.
    Equipment,
}

/// Which of the character's weapon sets (1, 2, or 3 with Manifold Master) is in use.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum WeaponSet {
    #[default]
    First,
    Second,
    Third,
}

impl WeaponSet {
    /// Every weapon set, in 1-based order.
    pub const ALL: [Self; 3] = [Self::First, Self::Second, Self::Third];

    /// The set's 1-based number: 1, 2, or 3 (PoB's `set1`/`set2`/`set3`, `weaponSet`).
    pub fn number(self) -> u8 {
        match self {
            Self::First => 1,
            Self::Second => 2,
            Self::Third => 3,
        }
    }

    /// Zero-based index: 0, 1, or 2.
    pub fn index(self) -> usize {
        usize::from(self.number() - 1)
    }

    /// The set numbered `number` (1, 2, or 3).
    pub fn from_number(number: u8) -> Option<Self> {
        match number {
            1 => Some(Self::First),
            2 => Some(Self::Second),
            3 => Some(Self::Third),
            _ => None,
        }
    }

    /// The two inactive weapon sets in ascending order:
    /// First -> [Second, Third], Second -> [First, Third], Third -> [First, Second].
    pub fn others(self) -> [Self; 2] {
        match self {
            Self::First => [Self::Second, Self::Third],
            Self::Second => [Self::First, Self::Third],
            Self::Third => [Self::First, Self::Second],
        }
    }
}

/// In-memory state of a PoB Build.
///
/// Immutable updates: every `with_*` method returns a new copy; `set_item` /
/// `add_socket_group` etc. keep the same "construct a new value" semantics (following
/// the builder pattern to avoid in-place shared mutable state).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Build {
    /// Character identity.
    pub character: CharacterIdentity,
    /// Current view (PoB UI state, compatible with Build XML's `viewMode`).
    pub view_mode: ViewMode,
    /// Allocated passive tree.
    pub tree: PassiveTreeSpec,
    /// Explicit passive tree label. A missing label uses the current tree.
    pub tree_version: Option<String>,
    /// Equipment, indexed by [`EquipmentSlot`]. Iterated in `slot.id()` lexical order for
    /// determinism (`EquipmentSlot` only implements `Hash`, not `Ord`, and we can't
    /// change the REAL type).
    pub items: HashMap<EquipmentSlot, Item>,
    /// Active jewels with where each sits (no fixed [`EquipmentSlot`]). Their mods are
    /// injected as global. Radius directives are consumed separately below,
    /// using the selected tree's geometry and allocated nodes.
    pub jewels: Vec<(JewelSocket, Item)>,
    /// Jewels in sockets not explicitly allocated by the imported tree. Their
    /// activation depends on item grants and the selected tree data, so XML parsing
    /// preserves them until calculation instead of pinning numeric node IDs.
    pub granted_socket_jewels: Vec<(u32, Item, Option<RadiusJewel>)>,
    /// Geometric expansion input for radius jewels (`... in Radius also grant <mod>`).
    /// Coexists with `jewels`: `jewels` injects the jewel's **own** global mods, while
    /// this list additionally expands `also grant` lines by radius geometry into global
    /// mods scaled by "count of allocated nodes of the matching type within radius ×
    /// grant" (see `calc_orchestrator`).
    pub radius_jewels: Vec<RadiusJewel>,
    /// **Active** flask/charm slot-name + item pairs:
    /// `("Flask 1"|"Charm 1..6", Item)`, in XML document order, only slots with
    /// `active="true"` are included (matches vendor CalcSetup.lua:1014-1028's
    /// `slot.active` gate). The slot name feeds the flask/charm structured pipeline's
    /// `SourceId(Flask, "flask.<slot>")` attribution and flask/charm classification, and
    /// enters the calculation via `ingest_flask_charm` → env_finalize stage 3
    /// `merge_flasks_charms`.
    pub utility_slots: Vec<(String, Item)>,
    /// Equipped utility items whose active effects are unticked. Their local
    /// properties still participate in per-item flask/charm figures.
    pub inactive_utility_slots: Vec<(String, Item)>,
    /// The Transcendent limbs, by slot: a set of their own beside the
    /// equipment. Their lines are global modifiers, attributed to the slot.
    pub limbs: BTreeMap<LimbSlot, Item>,
    /// Equipment worn by the Knight ascendancy's Summon Squire companion
    /// (`Weapon 1`, `Weapon 2`, `Helmet`, `Body Armour`, `Gloves`, `Boots`).
    #[serde(default)]
    pub squire_items: BTreeMap<SquireSlot, Item>,
    /// Tattooed Rune slots from Runic Meridians (`<RuneSlot slotName="..." runeName="..."/>`
    /// in the active `<ItemSet>`), excluding empty/`"None"` entries.
    #[serde(default)]
    pub tattoo_runes: BTreeMap<String, String>,
    /// Captured beast companion monster variety id (`<BeastCompanion id="..."/>`).
    #[serde(default)]
    pub beast_companion: Option<String>,
    /// The weapon set in use; its weapons are the ones in `items`. Modifiers
    /// "while using Weapon Set 1/2/3" apply to it.
    pub weapon_set: WeaponSet,
    /// Inactive weapon sets' weapons (`Weapon1` / `Weapon2`), keyed by set.
    /// A group bound to an inactive set ([`SocketGroup::weapon_set`]), such as
    /// a skill one of those weapons grants, swaps to that set to use them.
    #[serde(default)]
    pub inactive_weapons: BTreeMap<WeaponSet, HashMap<EquipmentSlot, Item>>,
    /// Passive allocations with each inactive weapon set active, before equipment grants.
    #[serde(default)]
    pub inactive_weapon_set_nodes: BTreeMap<WeaponSet, Vec<pobr_data::passive_tree::NodeId>>,
    /// Skill gem groups.
    pub socket_groups: Vec<SocketGroup>,
    /// Main skill group index (PoB `<Build mainSocketGroup>`, **1-based**, indexes
    /// `socket_groups`). `None` = unspecified (falls back to a heuristic pick of the
    /// first damaging skill).
    pub main_socket_group: Option<usize>,
    /// Build-level config.
    pub config: BuildConfig,
    pub party: crate::party::Party,
}

impl Build {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_character(mut self, character: CharacterIdentity) -> Self {
        self.character = character;
        self
    }

    pub fn with_view_mode(mut self, view_mode: ViewMode) -> Self {
        self.view_mode = view_mode;
        self
    }

    /// Sets the main skill group index (PoB `mainSocketGroup`, 1-based).
    pub fn with_main_socket_group(mut self, group: usize) -> Self {
        self.main_socket_group = Some(group);
        self
    }

    pub fn with_tree(mut self, tree: PassiveTreeSpec) -> Self {
        self.tree = tree;
        self
    }

    /// Sets this build's PoB passive tree version annotation (`<Spec treeVersion>`), returns a new copy.
    pub fn with_tree_version(mut self, version: Option<String>) -> Self {
        self.tree_version = version;
        self
    }

    pub fn with_config(mut self, config: BuildConfig) -> Self {
        self.config = config;
        self
    }

    /// Sets the item in a slot, returns a new copy.
    pub fn set_item(mut self, slot: EquipmentSlot, item: Item) -> Self {
        self.items.insert(slot, item);
        self
    }

    /// Sets the jewel list to `jewels` in the tree's own sockets, returns a new copy.
    pub fn with_jewels(mut self, jewels: Vec<Item>) -> Self {
        self.jewels = jewels
            .into_iter()
            .map(|jewel| (JewelSocket::Tree, jewel))
            .collect();
        self
    }

    /// Every active jewel, wherever it sits.
    pub fn jewel_items(&self) -> impl Iterator<Item = &Item> {
        self.jewels.iter().map(|(_, jewel)| jewel)
    }

    /// Sets the radius jewel geometric expansion list, returns a new copy.
    pub fn with_radius_jewels(mut self, radius_jewels: Vec<RadiusJewel>) -> Self {
        self.radius_jewels = radius_jewels;
        self
    }

    /// Sets the limb in a slot, returns a new copy.
    pub fn set_limb(mut self, slot: LimbSlot, item: Item) -> Self {
        self.limbs.insert(slot, item);
        self
    }

    /// Sets the Summon Squire item in a slot, returns a new copy.
    pub fn set_squire_item(mut self, slot: SquireSlot, item: Item) -> Self {
        self.squire_items.insert(slot, item);
        self
    }

    /// Sets the active flask/charm slot-name list (see [`Self::utility_slots`]), returns a new copy.
    pub fn with_utility_slots(mut self, slots: Vec<(String, Item)>) -> Self {
        self.utility_slots = slots;
        self
    }

    /// Appends a skill gem group, returns a new copy.
    pub fn add_socket_group(mut self, group: SocketGroup) -> Self {
        self.socket_groups.push(group);
        self
    }

    /// Iterates equipped items (slot + item) in deterministic `slot.id()` lexical order.
    pub fn equipped_items(&self) -> Vec<(EquipmentSlot, &Item)> {
        let mut entries: Vec<(EquipmentSlot, &Item)> = self
            .items
            .iter()
            .map(|(slot, item)| (*slot, item))
            .collect();
        entries.sort_unstable_by_key(|(slot, _)| slot.id());
        entries
    }

    /// Enabled skill gem groups.
    pub fn enabled_socket_groups(&self) -> impl Iterator<Item = &SocketGroup> {
        self.socket_groups.iter().filter(|g| g.enabled)
    }

    /// Inserts a weapon (`Weapon1`/`Weapon2`) into an inactive weapon set.
    pub fn set_inactive_weapon(&mut self, set: WeaponSet, slot: EquipmentSlot, item: Item) {
        debug_assert_ne!(set, self.weapon_set);
        self.inactive_weapons
            .entry(set)
            .or_default()
            .insert(slot, item);
    }

    /// The weapons (`Weapon1`/`Weapon2`) equipped in `set` (active or inactive).
    pub fn weapons_for_set(&self, set: WeaponSet) -> Option<&HashMap<EquipmentSlot, Item>> {
        if set == self.weapon_set {
            Some(&self.items)
        } else {
            self.inactive_weapons.get(&set)
        }
    }

    /// Returns a copy of this build switched to `target` weapon set, swapping
    /// `Weapon1`/`Weapon2`, passive allocations and socketed tree jewels.
    pub fn with_weapon_set(&self, target: WeaponSet) -> Self {
        if target == self.weapon_set {
            return self.clone();
        }
        let mut swapped = self.clone();
        let previous = self.weapon_set;
        let mut moved_out = HashMap::new();
        for slot in [EquipmentSlot::Weapon1, EquipmentSlot::Weapon2] {
            if let Some(item) = swapped.items.remove(&slot) {
                moved_out.insert(slot, item);
            }
        }
        if moved_out.is_empty() {
            swapped.inactive_weapons.remove(&previous);
        } else {
            swapped.inactive_weapons.insert(previous, moved_out);
        }
        if let Some(incoming) = swapped.inactive_weapons.remove(&target) {
            for slot in [EquipmentSlot::Weapon1, EquipmentSlot::Weapon2] {
                if let Some(item) = incoming.get(&slot) {
                    swapped.items.insert(slot, item.clone());
                }
            }
        }
        swapped.weapon_set = target;
        if let Some(nodes) = swapped.inactive_weapon_set_nodes.remove(&target) {
            let previous_nodes =
                std::mem::replace(&mut swapped.tree.allocated_nodes, nodes.clone());
            swapped
                .inactive_weapon_set_nodes
                .insert(previous, previous_nodes);
            // Socketed jewels follow allocation too. Retain their raw records so
            // the normal preparation step can resolve sockets granted by items/passives.
            let removed_jewels: Vec<_> = swapped
                .jewels
                .extract_if(.., |(socket, _)| {
                    matches!(socket, JewelSocket::Node(node) if !nodes.iter().any(|id| id.0 == *node))
                })
                .collect();
            for (socket, item) in removed_jewels {
                if let JewelSocket::Node(node) = socket {
                    let radius = swapped
                        .radius_jewels
                        .extract_if(.., |r| r.socket_node == node)
                        .next();
                    swapped.granted_socket_jewels.push((node, item, radius));
                }
            }
            swapped
                .radius_jewels
                .retain(|radius| nodes.iter().any(|id| id.0 == radius.socket_node));
            for (node, item, radius) in swapped
                .granted_socket_jewels
                .extract_if(.., |(node, _, _)| nodes.iter().any(|id| id.0 == *node))
            {
                swapped.jewels.push((JewelSocket::Node(node), item));
                if let Some(radius) = radius {
                    swapped.radius_jewels.push(radius);
                }
            }
        }
        swapped
    }
}

impl pobr_rules::skill_env::EquipmentView for Build {
    fn item(&self, slot: pobr_data::item::EquipmentSlot) -> Option<&pobr_data::item::Item> {
        self.items.get(&slot)
    }

    fn player_level(&self) -> u32 {
        self.character.level
    }

    fn beast_companion(&self) -> Option<&str> {
        self.beast_companion.as_deref()
    }

    fn squire_item(&self, slot: pobr_data::item::SquireSlot) -> Option<&pobr_data::item::Item> {
        self.squire_items.get(&slot)
    }
}

impl pobr_rules::skill_env::SocketGroupView for Build {
    fn for_each_enabled_group(&self, f: &mut dyn FnMut(pobr_rules::skill_env::EnabledGroup<'_>)) {
        for group in self.enabled_socket_groups() {
            let gems = group.gem_inputs();
            let mut enabled = group.enabled_group(&gems);
            enabled.active_in_weapon_set = group.active_in_weapon_set(self.weapon_set);
            f(enabled);
        }
    }
}

impl pobr_rules::skill_env::GemPropertyScanView for Build {
    fn for_each_scanned_text(&self, f: &mut dyn FnMut(&str)) {
        for (slot, item) in self.equipped_items() {
            // Kalandra's Touch mirrors the opposite ring's mods (including "+N to
            // Level of all <X> Skills"), matching the primary injection path's
            // semantics (vendor CalcSetup.lua:1221-1243 copies the whole modList).
            let item =
                crate::calc_orchestrator::item::mirror::kalandra_reflected_ring(self, slot, item)
                    .unwrap_or(item);
            for text in item
                .implicit_texts
                .iter()
                .chain(&item.modifier_texts)
                .chain(&item.enchant_texts)
            {
                f(text);
            }
        }
        // Jewels and limbs: their lines are global as an equipped item's.
        for item in self.jewel_items().chain(self.limbs.values()) {
            for text in item
                .implicit_texts
                .iter()
                .chain(&item.modifier_texts)
                .chain(&item.enchant_texts)
            {
                f(text);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pobr_data::item::{ItemBaseId, ItemRarity, RolledDefence};

    fn sample_item() -> Item {
        Item {
            base: ItemBaseId::from("Iron Ring"),
            rarity: ItemRarity::Rare,
            quality: 0,
            corrupted: false,
            implicit_texts: vec![],
            modifier_texts: vec!["+10 to maximum Life".into()],
            enchant_texts: vec![],
            rolled_defence: RolledDefence::default(),
            socketed: Vec::new(),
            parsed_stats: vec![],
            mod_line_meta: Vec::new(),
        }
    }

    #[test]
    fn build_accumulates_items_deterministically() {
        let build = Build::new()
            .set_item(EquipmentSlot::Ring1, sample_item())
            .set_item(EquipmentSlot::Amulet, sample_item());
        let slots: Vec<_> = build.equipped_items().into_iter().map(|(s, _)| s).collect();
        assert_eq!(slots.len(), 2);
        assert!(slots.contains(&EquipmentSlot::Ring1));
        assert!(slots.contains(&EquipmentSlot::Amulet));
    }

    #[test]
    fn enabled_socket_groups_filters_disabled() {
        let build = Build::new()
            .add_socket_group(SocketGroup::new().with_gem("a").with_enabled(true))
            .add_socket_group(SocketGroup::new().with_gem("b").with_enabled(false));
        let enabled: Vec<_> = build.enabled_socket_groups().collect();
        assert_eq!(enabled.len(), 1);
        assert_eq!(enabled[0].gem_ids, vec!["a".to_string()]);
    }
}
