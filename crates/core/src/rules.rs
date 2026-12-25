//! Orthogonal semantic rule engine:
//! `SourcePacket` -> `BindingRegistry` -> typed `EffectOp` (`ModKey` + `TagMask(u64)` + `ModTag`)
//! + explicit `Unsupported` / `NoCombatEffect` reporting (zero silent drops).

use std::collections::BTreeMap;
use std::ops::{BitAnd, BitOr, BitOrAssign};

use serde::{Deserialize, Serialize};

use crate::types::{DamageType, SourceInstanceId, SourcePacket, StatSlot};

/// 128-bit orthogonal tag mask for skills, weapons, elements, ailments, and armour slots.
/// Matching is strictly `(ctx & req) == req && (ctx & exc) == 0`.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
pub struct TagMask(pub u128);

impl TagMask {
    pub const NONE: Self = Self(0);
    // Action / skill categories (bits 0..23)
    pub const ATTACK: Self = Self(1 << 0);
    pub const SPELL: Self = Self(1 << 1);
    pub const MELEE: Self = Self(1 << 2);
    pub const PROJECTILE: Self = Self(1 << 3);
    pub const AREA: Self = Self(1 << 4);
    pub const DOT: Self = Self(1 << 5);
    pub const CHANNEL: Self = Self(1 << 6);
    pub const TRIGGERED: Self = Self(1 << 7);
    pub const MINION: Self = Self(1 << 8);
    pub const TOTEM: Self = Self(1 << 9);
    pub const TRAP: Self = Self(1 << 10);
    pub const GRENADE: Self = Self(1 << 11);
    pub const WARCRY: Self = Self(1 << 12);
    pub const CURSE: Self = Self(1 << 13);
    pub const MARK: Self = Self(1 << 14);
    pub const AURA: Self = Self(1 << 15);
    pub const BANNER: Self = Self(1 << 16);
    pub const OFFERING: Self = Self(1 << 17);
    pub const FLASK: Self = Self(1 << 18);
    pub const CHARM: Self = Self(1 << 19);
    pub const THORNS: Self = Self(1 << 20);
    pub const SLAM: Self = Self(1 << 21);
    pub const SHAPESHIFT: Self = Self(1 << 23);
    // Weapon & armour slot qualifiers (bits 24..37)
    pub const BOW: Self = Self(1 << 24);
    pub const CROSSBOW: Self = Self(1 << 25);
    pub const SWORD: Self = Self(1 << 26);
    pub const MACE: Self = Self(1 << 27);
    pub const DAGGER: Self = Self(1 << 28);
    pub const STAFF: Self = Self(1 << 29);
    pub const QUARTERSTAFF: Self = Self(1 << 30);
    pub const SHIELD: Self = Self(1 << 31);
    pub const ONE_HAND: Self = Self(1 << 32);
    pub const TWO_HAND: Self = Self(1 << 33);
    pub const HAND_WRAPS: Self = Self(1 << 34);
    pub const BODY_ARMOUR: Self = Self(1 << 35);
    pub const FOCUS: Self = Self(1 << 37);
    // Damage elements & ailments (bits 39..52)
    pub const PHYS: Self = Self(1 << 39);
    pub const FIRE: Self = Self(1 << 40);
    pub const COLD: Self = Self(1 << 41);
    pub const LIGHTNING: Self = Self(1 << 42);
    pub const CHAOS: Self = Self(1 << 43);
    pub const ELEM: Self = Self(1 << 44);
    pub const AILMENT: Self = Self(1 << 45);
    pub const DAMAGING_AILMENT: Self = Self(1 << 46);
    pub const IGNITE: Self = Self(1 << 47);
    pub const BLEED: Self = Self(1 << 48);
    pub const POISON: Self = Self(1 << 49);
    pub const SHOCK: Self = Self(1 << 50);
    pub const FREEZE: Self = Self(1 << 51);
    pub const CHILL: Self = Self(1 << 52);
    // Utility & secondary qualifiers (bits 53..63)
    pub const MOVE: Self = Self(1 << 53);
    pub const SPRINT: Self = Self(1 << 54);
    pub const ARCHON: Self = Self(1 << 55);
    pub const ARCANE_SURGE: Self = Self(1 << 56);
    pub const CRUSH: Self = Self(1 << 57);
    pub const BLIND: Self = Self(1 << 58);
    pub const DAZE: Self = Self(1 << 59);
    pub const ONSLAUGHT: Self = Self(1 << 60);
    pub const LIFE: Self = Self(1 << 61);
    pub const MANA: Self = Self(1 << 62);
    pub const ES: Self = Self(1 << 63);
    // Extended PoE2 weapon classes (bits 64..69)
    pub const SPEAR: Self = Self(1 << 64);
    pub const FLAIL: Self = Self(1 << 65);
    pub const CLAW: Self = Self(1 << 66);
    pub const AXE: Self = Self(1 << 67);
    pub const WAND: Self = Self(1 << 68);
    pub const MARTIAL_WEAPON: Self = Self(1 << 69);

    /// Tags with no `calc/` consumer; any modifier requiring them fails closed as unexecuted.
    /// Contiguous ranges: Offering..Thorns (17..=20), Freeze..Archon (51..=55), Crush..Onslaught (57..=60).
    pub const UNMODELED_TAGS: Self =
        Self((0b1111u128 << 17) | (0b1_1111u128 << 51) | (0b1111u128 << 57));

    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    pub const fn matches(self, req: Self, exc: Self) -> bool {
        (self.0 & req.0) == req.0 && (self.0 & exc.0) == 0
    }

    /// Single-element requirement bit (without `ELEM`).
    pub const fn element_req(dt: DamageType) -> Self {
        [
            Self::PHYS,
            Self::FIRE,
            Self::COLD,
            Self::LIGHTNING,
            Self::CHAOS,
        ][dt.idx()]
    }

    /// Context mask for a specific `DamageType`; elemental types also set `ELEM`.
    pub const fn damage_ctx(dt: DamageType) -> Self {
        let base = Self::element_req(dt);
        if matches!(
            dt,
            DamageType::Fire | DamageType::Cold | DamageType::Lightning
        ) {
            base.union(Self::ELEM)
        } else {
            base
        }
    }
}

impl BitOr for TagMask {
    type Output = Self;
    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

impl BitOrAssign for TagMask {
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

impl BitAnd for TagMask {
    type Output = Self;
    fn bitand(self, rhs: Self) -> Self {
        Self(self.0 & rhs.0)
    }
}

/// Logical recipient actor/object of an effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetSel {
    SelfItem,
    Player,
    Enemy,
    Minion,
    AlliesInPresence,
    SupportedSkill,
}

/// Typed scenario/combat conditions shared between bindings and build patches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConditionKey {
    Always,
    DuringFlask,
    DuringManaFlask,
    OnLowLife,
    OnFullLife,
    OnLowMana,
    WhileLeeching,
    WhileMissingWard,
    NotHitRecently,
    BeenHitRecently,
    BlockedRecently,
    AffectedByHerald,
    AffectedByHeraldAsh,
    AffectedByHeraldIce,
    AffectedByHeraldThunder,
    WhileMoving,
    MeleeHitRecently,
    CritRecently,
    EnemyMarked,
    EnemyImmobilised,
    EnemyFrozen,
    EnemyDazed,
    EnemyRareOrUnique,
    EnemyCursed,
    WhileFrozen,
    WhileShocked,
    OnElementalGround,
    WhileSurrounded,
    EmpoweredAttack,
    InfusionCollected(DamageType),
    EffectiveMode,
    BannerPlanted,
    ArcaneSurge,
    UsedWarcryRecently,
    DualWielding,
    HasRage,
    WeaponSetOne,
    WeaponSetTwo,
    Above90PctMana,
    EnemyLowLife,
    EnemyIsolated,
    HaveMomentum,
    HasIceBite,
    BuffLifetap,
    EnemyBleeding,
    ImpaledRecently,
}

/// Named numeric scenario variables referenced by scaling/threshold tags.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScenarioVar {
    PowerCharges,
    FrenzyCharges,
    EnduranceCharges,
    PoisonStacksOnEnemy,
    CursesOnEnemy,
    Rage,
    WindDancerStacks,
    ScavengedPlatingStacks,
    TrinityResonance,
    EnemyElementalAilments,
    FreezeConsumed,
    PlayerLevel,
    PlayerInt,
    PlayerMaxLife,
    PlayerMaxMana,
    CommandSkillsUsedRecently,
    BannerValour,
    WitheredStacks,
    CriticalWeaknessStacks,
    SocketedRunes,
    NearbyEnemies,
}

/// Aggregation semantics for numeric modifiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AggMode {
    Base,
    Inc,
    More,
    /// Additive sum within the same group ID before applying as a single `More` multiplier.
    GroupedMore(u16),
    Override,
    Flag,
    Cap,
}

/// Explicit unit scaling applied at binding time so formulas never guess scale factors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnitKind {
    Flat,
    PercentPoints,
    Permyriad,
    PerMinute,
    Milliseconds,
    NegatedPercent,
}

impl UnitKind {
    pub const fn normalize(self, raw: f64) -> f64 {
        match self {
            Self::Flat | Self::PercentPoints => raw,
            Self::Permyriad => raw / 100.0,
            Self::PerMinute => raw / 60.0,
            Self::Milliseconds => raw / 1000.0,
            Self::NegatedPercent => -raw,
        }
    }
}

/// Comparison operator for generic threshold tags.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CmpOp {
    Ge,
    Gt,
    Le,
    Lt,
}

impl CmpOp {
    pub fn test(self, lhs: f64, rhs: f64) -> bool {
        match self {
            Self::Ge => lhs >= rhs,
            Self::Gt => lhs > rhs,
            Self::Le => lhs <= rhs,
            Self::Lt => lhs < rhs,
        }
    }
}

/// Snapshot stat references readable by `PerStat` / `InvPerStat` / `PercentStat` / `StatThresh`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StatRef {
    Level,
    Strength,
    Dexterity,
    Intelligence,
    MaxLife,
    MaxMana,
    MaxEs,
    Armour,
    Evasion,
    BlockChance,
    HelmetArmour,
    HelmetEs,
    BodyArmour,
    BodyEvasion,
    ShieldArmour,
    ShieldEvasion,
    ShieldArmourOrEvasion,
    FocusEs,
}

/// Composable modifier tags (PoB2 ModStore-style; zero per-stat engine branches).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ModTag {
    Cond(ConditionKey, bool),
    VarThresh {
        var: ScenarioVar,
        op: CmpOp,
        val: f64,
    },
    StatThresh {
        stat: StatRef,
        op: CmpOp,
        val: f64,
    },
    PerVar {
        var: ScenarioVar,
        div: f64,
        cap: Option<f64>,
    },
    PerStat {
        stat: StatRef,
        div: f64,
        cap: Option<f64>,
    },
    /// Scales as `floor(stat / raw_slot_value)` (e.g. `+1 ES per X Body Armour Evasion`).
    InvPerStat {
        stat: StatRef,
    },
    PercentStat {
        stat: StatRef,
        cap: Option<f64>,
    },
    Scale(f64),
    DistanceRamp {
        near: f64,
        far: f64,
        near_mult: f64,
        far_mult: f64,
    },
}

/// Boolean engine flags (carried via `ModKey::Flag(FlagId)`); every variant is executed in `calc/`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FlagId {
    ChaosInoculation,
    EldritchBattery,
    IronReflexes,
    BloodMagic,
    MindOverMatter,
    LocalWeaponNoPhys,
    AlwaysHit,
    ProjSpeedToDamage,
    ArrowSpeedToBowDamage,
    GainAllAsColdInstead,
    ChaosResistDoubled,
    BleedBecomesPoison,
    PoisonBecomesBleed,
    LightningCanIgnite,
    AllDamageCanPoison,
    PoisonOnCrit,
    LuckyDamage,
    CullingStrike,
    IgnoreEnemyRes,
    InvertEnemyRes,
    CannotCrit,
    DealNoElementalDamage,
    DealNoChaosDamage,
    CannotIgnite,
    CannotShock,
    CannotBleed,
    CrossbowNoAmmo,
}

/// Compact orthogonal physical modifier keys (~58 executed primitives + `Unmodeled`).
/// Every non-`Unmodeled` variant is consumed in `calc/`; `Unmodeled` preserves schema
/// classification while failing closed (`CoverageGate::unsupported`) during evaluation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModKey {
    // Pools & attributes
    Life,
    Mana,
    EnergyShield,
    Strength,
    Dexterity,
    Intelligence,
    AllAttributes,
    // Defences & mitigation (slot/element qualifiers in TagMask)
    Armour,
    Evasion,
    BlockChance,
    Resist,
    MaxResist,
    PhysDamageReduction,
    DamageTaken,
    PhysTakenAs,
    ArmourAppliesToElem,
    DeflectionFromEvasion,
    DeflectedDamagePct,
    ManaBeforeLife,
    LifeToEsPct,
    SlotArmourPct,
    SlotEvasionPct,
    SlotEsPct,
    // Recovery
    LifeRegen,
    LifeRegenPct,
    ManaRegen,
    // Offence (weapon/attack/spell/element/minion qualifiers in TagMask & TargetSel)
    Damage,
    DamageMax,
    Speed,
    ReloadSpeed,
    CrossbowBolts,
    CritChance,
    BaseCritChance,
    CritMult,
    Accuracy,
    Penetration,
    EnemyDamageTaken,
    // Ailments, cooldowns, buffs, utility
    AilmentChance,
    AilmentEffect,
    AilmentDuration,
    AilmentFaster,
    CritAilmentEffect,
    PoisonStackLimit,
    AggravateBleedChance,
    WitheredEffect,
    ExposureEffect,
    CooldownRecovery,
    BuffEffect,
    ProjectileSpeed,
    SurroundedOffset,
    // Item-local weapon stats settled before actor aggregation
    LocalWeaponPhysPct,
    LocalWeaponAttackSpeedPct,
    LocalWeaponCritFlat,
    LocalWeaponCritPct,
    LocalWeaponCritMult,
    LocalWeaponAccuracy,
    LocalBleedChance,
    // Boolean flags (all executed)
    Flag(FlagId),
    /// Recognized combat stat whose mechanic is not yet executed in `calc/` (always fails closed).
    Unmodeled,
}

impl ModKey {
    pub const fn is_executed_on(self, target: TargetSel, mode: AggMode, req: TagMask) -> bool {
        if matches!(self, Self::Unmodeled)
            || matches!(mode, AggMode::Cap)
            || (req.0 & TagMask::UNMODELED_TAGS.0) != 0
            || (matches!(mode, AggMode::Flag) != matches!(self, Self::Flag(_)))
            || (matches!(mode, AggMode::Override) && !matches!(self, Self::CrossbowBolts))
            || (matches!(self, Self::BuffEffect)
                && !(matches!(mode, AggMode::Inc) && req.0 == TagMask::ARCANE_SURGE.0))
            || (matches!(self, Self::AilmentEffect) && matches!(mode, AggMode::Base))
            || (matches!(self, Self::AilmentDuration)
                && (req.0 & (TagMask::IGNITE.0 | TagMask::BLEED.0 | TagMask::SHOCK.0)) != 0)
            || (matches!(self, Self::ProjectileSpeed) && !matches!(mode, AggMode::Inc))
        {
            return false;
        }
        match target {
            TargetSel::Enemy => matches!(self, Self::EnemyDamageTaken),
            TargetSel::Minion | TargetSel::AlliesInPresence => {
                matches!(
                    self,
                    Self::Damage
                        | Self::Speed
                        | Self::Life
                        | Self::CritChance
                        | Self::CritMult
                        | Self::Flag(
                            FlagId::DealNoElementalDamage
                                | FlagId::DealNoChaosDamage
                                | FlagId::CannotCrit
                        )
                ) || (matches!(self, Self::Resist) && (req.0 & TagMask::CHAOS.0) == 0)
            }
            _ => true,
        }
    }
}

/// Restricted value expression (no loops, no recursion, no arbitrary string eval).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ValueExpr {
    Slot(usize),
    Const(f64),
    Scale {
        slot: usize,
        factor: f64,
    },
    /// Linear combination `a + b * scenario` (e.g. Frostfire grouped More).
    BasePlusPerVar {
        base_slot: usize,
        per_slot: usize,
        var: ScenarioVar,
    },
}

impl ValueExpr {
    pub fn eval(&self, slots: &[StatSlot], lookup_var: impl Fn(ScenarioVar) -> f64) -> f64 {
        match *self {
            Self::Slot(i) => slots.get(i).map_or(0.0, |s| s.value),
            Self::Const(c) => c,
            Self::Scale { slot, factor } => slots.get(slot).map_or(0.0, |s| s.value * factor),
            Self::BasePlusPerVar {
                base_slot,
                per_slot,
                var,
            } => {
                let a = slots.get(base_slot).map_or(0.0, |s| s.value);
                let b = slots.get(per_slot).map_or(0.0, |s| s.value);
                a + b * lookup_var(var).floor().max(0.0)
            }
        }
    }
}

/// Stage identifier for bounded pure-function `<5%` plugins.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StageId {
    PostHit,
    PostRates,
    PostPools,
}

/// Explicit registry ID for `<5%` entity-specific pure-function plugins (hard cap <= 10).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginId {
    DarkEffigyTargetCount,
}

/// Strongly-typed effect emitted by a compiled binding.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum EffectOp {
    Mod {
        target: TargetSel,
        key: ModKey,
        mode: AggMode,
        unit: UnitKind,
        #[serde(default)]
        req: TagMask,
        #[serde(default)]
        exc: TagMask,
        expr: ValueExpr,
        #[serde(default)]
        tags: Vec<ModTag>,
    },
    AddDamageRange {
        target: TargetSel,
        #[serde(default)]
        req: TagMask,
        #[serde(default)]
        exc: TagMask,
        element: DamageType,
        min_slot: usize,
        max_slot: usize,
        #[serde(default)]
        tags: Vec<ModTag>,
    },
    ConvertOrGain {
        target: TargetSel,
        #[serde(default)]
        req: TagMask,
        #[serde(default)]
        exc: TagMask,
        from: Option<DamageType>,
        to: DamageType,
        pct_slot: usize,
        is_gain: bool,
        #[serde(default)]
        tags: Vec<ModTag>,
    },
    CrossActorSnapshot {
        from_target: TargetSel,
        to_target: TargetSel,
        ratio_slot: usize,
        #[serde(default)]
        tags: Vec<ModTag>,
    },
    Plugin {
        id: PluginId,
        stage: StageId,
    },
    /// Explicitly audited non-combat / display-only stat (S0).
    NoCombatEffect,
}

/// Bound effect ready for the immutable calc stages, retaining source provenance.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoundEffect {
    pub instance_id: SourceInstanceId,
    pub op: EffectOp,
    pub slot_values: Vec<StatSlot>,
}

/// Explicit unmodeled / unconsumed slot surfaced through `CoverageGate`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UnsupportedEntry {
    pub instance_id: SourceInstanceId,
    pub stat_id: String,
    pub value: f64,
    pub reason: String,
}

impl UnsupportedEntry {
    pub fn new(
        inst: impl Into<String>,
        stat_id: impl Into<String>,
        value: f64,
        reason: impl Into<String>,
    ) -> Self {
        Self {
            instance_id: SourceInstanceId(inst.into()),
            stat_id: stat_id.into(),
            value,
            reason: reason.into(),
        }
    }
}

/// Honest coverage report propagated through core, WASM, planner, and CLI.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CoverageGate {
    pub modeled_slots: usize,
    pub no_combat_slots: usize,
    pub unsupported: Vec<UnsupportedEntry>,
    pub ambiguous: Vec<String>,
}

impl CoverageGate {
    pub fn is_complete(&self) -> bool {
        self.unsupported.is_empty() && self.ambiguous.is_empty()
    }

    pub fn merge(&mut self, other: Self) {
        self.modeled_slots += other.modeled_slots;
        self.no_combat_slots += other.no_combat_slots;
        self.unsupported.extend(other.unsupported);
        self.ambiguous.extend(other.ambiguous);
    }
}

/// Compile-time validated exact binding index (single slots + ordered multi-slot tuples).
#[derive(Debug, Clone, Default)]
pub struct BindingRegistry {
    single: BTreeMap<String, Vec<EffectOp>>,
    multi: BTreeMap<Vec<String>, Vec<EffectOp>>,
}

impl BindingRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register_single(
        &mut self,
        stat_id: impl Into<String>,
        ops: Vec<EffectOp>,
    ) -> Result<(), String> {
        let key = stat_id.into();
        (!ops.is_empty()).ok_or_else(|| format!("empty effect list for `{key}`"))?;
        self.single
            .insert(key.clone(), ops)
            .is_none()
            .ok_or_else(|| format!("duplicate single binding for `{key}`"))
    }

    pub fn register_multi(
        &mut self,
        stat_ids: Vec<String>,
        ops: Vec<EffectOp>,
    ) -> Result<(), String> {
        (stat_ids.len() >= 2).ok_or("multi binding requires at least 2 stat ids")?;
        (!ops.is_empty()).ok_or_else(|| format!("empty effect list for `{stat_ids:?}`"))?;
        self.multi
            .insert(stat_ids.clone(), ops)
            .is_none()
            .ok_or_else(|| format!("duplicate multi binding for `{stat_ids:?}`"))
    }

    pub fn single_count(&self) -> usize {
        self.single.len()
    }

    pub fn multi_count(&self) -> usize {
        self.multi.len()
    }

    /// Binds a `SourcePacket`: matches coupled multi-slot tuples first (non-overlapping),
    /// then single slots. Any unconsumed slot lands in `CoverageGate::unsupported`.
    pub fn bind_packet(&self, packet: &SourcePacket) -> (Vec<BoundEffect>, CoverageGate) {
        let n = packet.slots.len();
        let mut consumed = vec![false; n];
        let (mut effects, mut gate) = (Vec::new(), CoverageGate::default());
        let id = &packet.instance_id;
        let u = &mut gate.unsupported;
        if n == 0 {
            crate::resolve::push_unsup(u, id.0.clone(), "", 0.0, "empty_packet");
            return (effects, gate);
        }

        for (idx, slot) in packet.slots.iter().enumerate() {
            if !slot.value.is_finite() {
                consumed[idx] = true;
                crate::resolve::push_unsup(
                    u,
                    id.0.clone(),
                    slot.stat_id.clone(),
                    0.0,
                    "non_finite_value",
                );
            }
        }

        for (pattern, ops) in &self.multi {
            let mut matched = Vec::with_capacity(pattern.len());
            for want in pattern {
                let Some(pos) = packet
                    .slots
                    .iter()
                    .enumerate()
                    .position(|(i, s)| !consumed[i] && s.stat_id == *want)
                else {
                    matched.clear();
                    break;
                };
                matched.push(pos);
            }
            if matched.len() == pattern.len() {
                let slots = matched
                    .into_iter()
                    .map(|i| {
                        consumed[i] = true;
                        packet.slots[i].clone()
                    })
                    .collect();
                emit_rule(id, ops, slots, &mut effects, &mut gate);
            }
        }
        for (idx, slot) in packet.slots.iter().enumerate() {
            if consumed[idx] {
                continue;
            }
            if let Some(ops) = self.single.get(&slot.stat_id) {
                consumed[idx] = true;
                emit_rule(id, ops, vec![slot.clone()], &mut effects, &mut gate);
            } else {
                crate::resolve::push_unsup(
                    &mut gate.unsupported,
                    id.0.clone(),
                    slot.stat_id.clone(),
                    slot.value,
                    "unmapped_stat_id",
                );
            }
        }
        (effects, gate)
    }
}

fn emit_rule(
    instance_id: &SourceInstanceId,
    ops: &[EffectOp],
    slot_values: Vec<StatSlot>,
    effects: &mut Vec<BoundEffect>,
    gate: &mut CoverageGate,
) {
    if ops.len() == 1 && matches!(ops[0], EffectOp::NoCombatEffect) {
        gate.no_combat_slots += slot_values.len();
        return;
    }
    gate.modeled_slots += slot_values.len();
    for op in ops {
        effects.push(BoundEffect {
            instance_id: instance_id.clone(),
            op: op.clone(),
            slot_values: slot_values.clone(),
        });
    }
}
