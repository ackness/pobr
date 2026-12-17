use crate::ModDb;

use super::{BreakdownTable, OutputTable};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ActorBaseStats {
    pub life: f64,
    pub mana: f64,
    pub armour: f64,
    pub evasion: f64,
    pub energy_shield: f64,
    pub accuracy: f64,
    pub fire_resistance: f64,
    pub cold_resistance: f64,
    pub lightning_resistance: f64,
    pub hit_min: f64,
    pub hit_max: f64,
    pub action_rate: f64,
}

impl Default for ActorBaseStats {
    fn default() -> Self {
        Self {
            life: 0.0,
            mana: 0.0,
            armour: 0.0,
            evasion: 0.0,
            energy_shield: 0.0,
            accuracy: 0.0,
            fire_resistance: 0.0,
            cold_resistance: 0.0,
            lightning_resistance: 0.0,
            hit_min: 0.0,
            hit_max: 0.0,
            action_rate: 0.0,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Actor {
    pub mod_db: ModDb,
    pub level: u8,
    pub base: ActorBaseStats,
    pub output: OutputTable,
    pub breakdown: BreakdownTable,
    /// Whether the summoning skill has `SkillType.Companion`.
    pub is_companion: bool,
    /// Whether the summoning skill is a persistent reviving minion (`Minion` + `Persistent`).
    pub is_reviving: bool,
    /// The summoning skill's `MinionsAreUndamagable` flag. These minions
    /// cannot contribute to the life pool provided by Loyalty.
    pub is_undamageable: bool,
    /// A minion's catalog id, skill, and optional Squire equipment/attribute state;
    /// `None` for the player and the enemy. Boxed to keep `Actor` compact on the stack.
    pub minion: Option<Box<MinionIdentity>>,
}

/// Which minion an actor is.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MinionIdentity {
    /// Enabled-group ordinal and gem index (both 0-based) of this summoner.
    pub summoner: Option<(usize, usize)>,
    /// The minion's catalog id (`MinionDef::id`).
    pub minion_id: String,
    /// The id of the skill that summoned it; empty when no skill did.
    pub summoned_by: String,
    /// The skill the minion uses.
    pub skill: super::MinionSkill,
    /// Per-hand weapon sources for an equipped minion (Summon Squire).
    pub hand_sources: Vec<super::HandSource>,
    /// Whether this minion resolves its own Strength/Dexterity/Intelligence
    /// into its calculation config (Summon Squire).
    pub has_own_attributes: bool,
    /// Strength already converted into Maximum Life by attribute infusion.
    pub infused_strength: f64,
    /// Whether this minion is dual wielding two one-handed weapons.
    pub is_dual_wielding: bool,
    /// Whether this minion is holding a shield in its off-hand.
    pub using_shield: bool,
    /// Equipment/weapon grip conditions for this minion (`UsingMace`, …).
    pub weapon_type_conditions: Vec<String>,
}

impl Actor {
    pub fn new(level: u8, base: ActorBaseStats) -> Self {
        Self {
            mod_db: ModDb::new(),
            level,
            base,
            output: OutputTable::default(),
            breakdown: BreakdownTable::default(),
            is_companion: false,
            is_reviving: false,
            is_undamageable: false,
            minion: None,
        }
    }

    pub fn has_own_attributes(&self) -> bool {
        self.minion.as_deref().is_some_and(|m| m.has_own_attributes)
    }

    pub fn hand_sources(&self) -> &[super::HandSource] {
        self.minion
            .as_deref()
            .map_or(&[], |m| m.hand_sources.as_slice())
    }
}
