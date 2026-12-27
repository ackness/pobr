use serde::{Deserialize, Serialize};

// The same fields are required from a verified client pack. Defaults serve
// standalone calculations (no pack), such as the small CLI/SDK examples.
macro_rules! game_constants {
    ($($name:ident = $default:expr,)+) => {
        #[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
        #[serde(rename_all = "PascalCase")]
        pub struct GameConstants {
            $(pub $name: f64,)+
        }
        impl Default for GameConstants {
            fn default() -> Self {
                Self { $($name: $default,)+ }
            }
        }
        impl GameConstants {
            pub fn validate(&self) -> Result<(), String> {
                $(if !(self.$name > 0. && self.$name.is_finite()) {
                    return Err(concat!("invalid game constant: ", stringify!($name)).into());
                })+
                (self.culling_strike_normal_threshold < 100. &&
                 self.culling_strike_magic_threshold < 100. &&
                 self.culling_strike_rare_threshold < 100. &&
                 self.culling_strike_unique_threshold < 100.)
                    .ok_or_else(|| "invalid culling thresholds".into())
            }
        }
    };
}

game_constants! {
    passive_tree_jewel_distance_multiplier = 0.84,
    base_maximum_rage = 30.,
    base_rage_loss_delay_ms = 4000.,
    base_rage_loss_per_minute = 300.,
    base_ward_regeneration_percent_per_minute = 300.,
    culling_strike_normal_threshold = 35.,
    culling_strike_magic_threshold = 20.,
    culling_strike_rare_threshold = 10.,
    culling_strike_unique_threshold = 5.,
    ignite_hit_damage_percent_per_minute = 1200.,
    ignite_chance_multiplier = 20.,
    base_ignite_duration = 5.,
    base_flammability_duration = 8.,
    shock_chance_multiplier = 25.,
    base_shock_magnitude = 20.,
    base_shock_duration = 8.,
    freeze_duration = 4.,
    pin_duration = 3.,
    // The client divisor for ElectrocuteDuration is one, with a value in milliseconds.
    electrocute_duration = 5000.,
    base_chill_duration = 8.,
    poison_hit_damage_percent_per_minute = 1200.,
    base_poison_duration = 4.,
    effective_max_damage_for_leech = 40000.,
    bleeding_hit_damage_percent_per_minute = 1800.,
    base_bleeding_duration = 8.,
}

/// Passive skill tree node compiled from `facts/passives.json` + `PassiveSkills.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PassiveNodeRecord {
    pub graph_id: u32,
    pub id: String,
    pub name: String,
    pub is_keystone: bool,
    pub is_notable: bool,
    pub is_jewel_socket: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ascendancy: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub connections: Vec<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stats: Vec<(String, i32)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pos: Option<(i32, i32)>,
}

/// Native weapon base properties from `WeaponTypes.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WeaponProps {
    pub damage_min: i32,
    pub damage_max: i32,
    pub crit_chance: i32,
    pub speed_ms: i32,
    pub range_max: i32,
    pub weapon_class: u16,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub reload_time_ms: i32,
}

/// Native armour base properties from `ArmourTypes.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ArmourProps {
    pub armour: i32,
    pub evasion: i32,
    pub energy_shield: i32,
    pub ward: i32,
    pub block: i32,
    #[serde(skip_serializing_if = "is_zero")]
    pub movement_speed_bp: i32,
}

/// Base item entry compiled from `BaseItemTypes.json` joined with weapon/armour tables.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BaseItemRecord {
    pub id: String,
    pub name: String,
    pub item_class: u16,
    pub drop_level: u16,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub implicit_mods: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weapon: Option<WeaponProps>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub armour: Option<ArmourProps>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flask: Option<FlaskProps>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub req_str: u16,
}

/// Flask and charm properties from Flasks and ComponentCharges.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlaskProps {
    pub max_charges: u16,
    pub charges_used: u16,
    pub duration_ms: u32,
    pub life: u16,
    pub mana: u16,
}

/// Per-level scaling row for a granted effect from `GrantedEffectsPerLevel` + primary `StatSetsPerLevel`.
/// `base_multiplier`, `attack_crit_chance`, and `spell_crit_chance` are `None` when no matching
/// primary stat-set-per-level row exists (never silently zeroed).
pub(crate) fn is_zero<T: PartialEq + Default>(v: &T) -> bool {
    *v == T::default()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillLevelRecord {
    pub effect_id: String,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub set_index: u8,
    pub level: u16,
    pub attack_speed_multiplier: i32,
    pub attack_time_ms: i32,
    #[serde(default)]
    pub added_attack_time_ms: i32,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub cast_time_ms: u32,
    pub cooldown_ms: i32,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub stored_uses: u16,
    pub cost_multiplier: i32,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub base_mana_cost: i32,
    /// Non-zero costs keyed by the native CostTypes ID, in the client's original units.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub other_costs: Vec<(String, i32)>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub spirit_reservation: i32,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub reservation_multiplier: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_multiplier: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attack_crit_chance: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spell_crit_chance: Option<i32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub level_stats: Vec<(String, i32)>,
}

/// Monster baseline stats by area/monster level from `DefaultMonsterStats.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct MonsterLevelRecord {
    pub level: u16,
    pub life: i32,
    pub ally_life: i32,
    pub armour: i32,
    pub evasion: i32,
    pub accuracy: i32,
    pub damage: f64,
    pub minion_damage: f64,
    pub ailment_threshold: i32,
    /// Basis points for normal/magic and rare/unique monsters.
    pub leech_resistance: [u16; 2],
}

/// Monster variety metadata compiled from `MonsterVarieties` + `MonsterTypes` + `MonsterResistances`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct MonsterVarietyRecord {
    pub id: String,
    pub name: String,
    pub damage_mult: i32,
    pub life_mult: i32,
    pub attack_speed_ms: i32,
    pub attack_crit_bp: i32,
    pub base_damage_ignores_attack_speed: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub granted_effects: Vec<String>,
    pub resists: [i32; 4],
}
