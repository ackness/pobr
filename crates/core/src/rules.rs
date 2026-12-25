//! 4-layer semantic rule engine:
//! `SourcePacket` -> `BindingRegistry` (exact + finite family expansion) -> typed `EffectOp`
//! + explicit `Unsupported` / `NoCombatEffect` reporting (zero silent drops).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::types::{DamageType, SourceInstanceId, SourcePacket, StatSlot};

/// Scope qualifier on damage, crit, speed, or gem level stats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    All,
    Attack,
    Spell,
    Melee,
    TwoHandMelee,
    OneHand,
    WhileShield,
    Sword,
    Dagger,
    Quarterstaff,
    Bow,
    AttackArea,
    Projectile,
    Warcry,
    Grenade,
    Trap,
    Mark,
    Minion,
    Totem,
    Thorns,
    Ailment,
    DamagingAilment,
    Bleed,
    Ignite,
    Poison,
    Shock,
    Freeze,
    Chill,
    Curse,
    Aura,
    Offering,
    Flask,
    Charm,
    HandWraps,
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

/// Typed scenario/combat conditions shared between bindings and config generation.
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
    CannotConsumeCharges,
    EffectiveMode,
    BannerPlanted,
    ArcaneSurge,
    UsedWarcryRecently,
    DualWielding,
    HasRage,
    WeaponSetOne,
    WeaponSetTwo,
    Above90PctMana,
}

/// Named numeric scenario variables referenced by scaling expressions.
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
}

/// Aggregation semantics for numeric modifiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AggMode {
    Base,
    Inc,
    More,
    /// Additive sum within the same group ID before applying as a single `More` multiplier
    /// (e.g. Frostfire: two 25% slots -> 1 + 0.50 = 1.50, not 1.25 * 1.25 = 1.5625).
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

/// Canonical strongly-typed stat keys consumed by the immutable calc stages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StatKey {
    // Pools & resources
    MaxLife,
    MaxMana,
    MaxEnergyShield,
    MaxWard,
    MaxSpirit,
    MaxRage,
    MaxDarkness,
    // Attributes
    Strength,
    Dexterity,
    Intelligence,
    AllAttributes,
    // Global defences & mitigation
    Armour,
    Evasion,
    BlockChance,
    ProjectileBlockChance,
    Resist(DamageType),
    MaxResist(DamageType),
    AllElemResist,
    MaxAllElemResist,
    PhysDamageReduction,
    DamageTaken,
    ArmourAppliesToElem,
    KeystoneChaosInoculation,
    KeystoneEldritchBattery,
    KeystoneIronReflexes,
    KeystoneBloodMagic,
    KeystoneMindOverMatter,
    SpellDmgPer100MaxMana,
    ArchmageGainLightningPer100Mana,
    EvasionPerHelmetEs,
    EsPerXBodyEvasion,
    BodyArmourDefPct,
    BodyArmourEvasionPct,
    FocusEsPct,
    ShieldDefPct,
    LifeToEsPct,
    EvasionWhileEs,
    DeflectionFromEvasion,
    DeflectedDamagePct,
    DamageTakenToMana,
    ManaBeforeLife,
    DamageTakenOverTime(DamageType),
    DamageTakenToAllPoolsRecoup,
    RecoupLife(DamageType),
    SelfCritMultReduction,
    StunThreshold,
    AilmentThreshold,
    AvoidAilment(Scope),
    SelfAilmentDuration(Scope),
    CannotBePoisoned,
    CurseEffectOnSelf,
    ReflectTaken,
    SpectreDamageShift,
    // Recovery & flasks/charms
    LifeRegen,
    LifeRegenPct,
    ManaRegen,
    EsRechargeRate,
    EsRechargeDelay,
    WardRegen,
    LifeLeechFromPhys,
    ManaLeechFromPhys,
    LifeLeechRate,
    ManaLeechRate,
    LifeLeechAmount,
    LifeLeechNoStopFull,
    LifeLeechOvercap,
    LifeOnKill,
    ManaOnKill,
    LifeOnKillPct,
    ManaOnKillPct,
    LifeOnHit,
    ManaOnHit,
    LifeOnBlock,
    ManaOnBlock,
    ManaPctOnBlock,
    WardOnBlock,
    WardOnCharm,
    LifeOnWarcry,
    ManaOnSkillUsePct,
    FlaskLifeRecoveryRate,
    FlaskManaRecoveryRate,
    FlaskChargesGained,
    FlaskChargesUsed,
    FlaskChargeGenPerSec,
    CharmChargesGained,
    CharmChargesUsed,
    CharmDuration,
    CharmSlots,
    // Offence scaling
    Damage(Scope),
    ElementDamage(DamageType),
    SpellPhysDamage,
    ElemDamage,
    ElemAttackDamage,
    ElemAttackDamageByType(DamageType),
    AttackSpeed,
    CastSpeed,
    SkillSpeed(Scope),
    CritChance(Scope),
    CritMult(Scope),
    BaseCritChance(Scope),
    Accuracy,
    Penetration(DamageType),
    AllElemPenetration,
    EnemyDamageTaken(Scope),
    ProjSpeedAppliesToDamage,
    // Skill utility, ailments, curses, projectiles
    GemLevel(Scope),
    GemLevelElement(DamageType),
    AllGemQuality,
    AilmentChance(Scope),
    AilmentEffect(Scope),
    AilmentDuration(Scope),
    AilmentFaster(Scope),
    DotMult(DamageType),
    CritAilmentEffect,
    WitheredEffect,
    ExposureEffect,
    CurseEffect,
    CurseDuration,
    CurseLimit,
    CurseDelay,
    MarkEffect,
    MarkDuration,
    MarkSpeed,
    MarkSpreadChance,
    CooldownRecovery(Scope),
    CooldownCharges(Scope),
    CostEfficiency(Scope),
    ManaCostFlat,
    ReservationEfficiency(Scope),
    AreaOfEffect(Scope),
    SkillDuration(Scope),
    AuraEffect,
    PresenceArea,
    ProjectileSpeed,
    ProjectileCount(Scope),
    PierceChance,
    PierceTargets,
    ChainChance,
    ForkChance,
    AftershockChance,
    ArmourBreakAmount,
    ArmourBreakEffect,
    ArmourBreakDuration,
    StunDuration,
    StunMultiplier,
    ImmobiliseMultiplier,
    AggravateBleedChance,
    BleedBecomesPoison,
    PoisonBecomesBleed,
    LightningCanIgnite,
    PoisonOnCrit,
    CrushOnHitChance,
    BlindOnHitChance,
    DazeOnHitChance,
    OnslaughtOnHitChance,
    ChargeGenChance,
    ChargeSkipConsumeChance,
    ComboGainChance,
    GloryGain,
    GloryGenRate,
    RageOnHit,
    RageLossDelay,
    SealMax,
    SealGainFreq,
    CrossbowBolts,
    WarcryPower,
    WarcryEmpowers,
    TotemLimit,
    TrapLimit,
    TrapTriggerRadius,
    FissureChance,
    ExplodeOnKill,
    ShapeshiftEffect,
    ArchonDuration,
    ArchonEffect,
    ArcaneSurgeEffect,
    SlowPotency,
    DebuffExpireRate,
    RemnantDuplicateChance,
    RemnantPickupRange,
    InfusionMaxStacks,
    PuppeteerStacks,
    MovementSpeed,
    SprintSpeed,
    ActionMovePenalty,
    InvocationMaxEnergy,
    MinionLife,
    MinionDamage,
    MinionSpeed,
    MinionMoveSpeed,
    MinionCritChance,
    MinionCritMult,
    MinionElemResist,
    MinionResummonSpeed,
    MinionLimit,
    MinionDuration,
    MinionSplash,
    MinionArmourBreak,
    // Item-local stats settled before contributing to actor
    LocalWeaponPhysPct,
    LocalWeaponNoPhys,
    LocalWeaponAttackSpeedPct,
    LocalWeaponCritFlat,
    LocalWeaponCritPct,
    LocalWeaponCritMult,
    LocalWeaponAccuracy,
    LocalWeaponRange,
    LocalAlwaysHit,
    LocalArmourFlat,
    LocalArmourPct,
    LocalEvasionFlat,
    LocalEvasionPct,
    LocalEsFlat,
    LocalEsPct,
    LocalWardPct,
    LocalBlockFlat,
    LocalBlockPct,
    LocalSpiritPct,
    LocalAttrReqPct,
    LocalHandWrapsEvPer2Lvl,
    LocalHandWrapsEsPer2Lvl,
    LocalSocketedEffectPct,
    LocalMaxQuality,
    LocalBleedChance,
    LocalChaosPen,
    LocalChainChance,
    LocalLifeOnHit,
    LocalLifeLeechPhys,
    LocalManaLeechPhys,
    LocalStunDuration,
    LocalStunMult,
    LocalSocketedSpeedMore,
    LocalSocketedDmgMore,
    LocalSocketedCritFlat,
    LocalSocketedIgniteChance,
    LocalSocketedAuraEffect,
    LocalSocketedAuraLevel,
    LocalSocketedSupportLevel,
    LocalExplicitElemEffect,
    LocalAlchemistGenius,
    ChaosResistDoubled,
    ArrowSpeedAppliesToBowDamage,
    GainAllAsColdInstead,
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
    PerScenario {
        slot: usize,
        var: ScenarioVar,
        divisor: f64,
        cap: Option<f64>,
    },
    /// Linear combination `a + b * scenario` (e.g. Frostfire grouped More).
    BasePlusPerScenario {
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
            Self::PerScenario {
                slot,
                var,
                divisor,
                cap,
            } => {
                let raw = slots.get(slot).map_or(0.0, |s| s.value);
                let count = (lookup_var(var) / divisor).floor().max(0.0);
                let val = raw * count;
                cap.map_or(val, |c| val.min(c))
            }
            Self::BasePlusPerScenario {
                base_slot,
                per_slot,
                var,
            } => {
                let a = slots.get(base_slot).map_or(0.0, |s| s.value);
                let b = slots.get(per_slot).map_or(0.0, |s| s.value);
                let n = lookup_var(var).floor().max(0.0);
                a + b * n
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

/// Explicit registry ID for `<5%` entity-specific pure-function plugins.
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
        stat: StatKey,
        mode: AggMode,
        unit: UnitKind,
        expr: ValueExpr,
        condition: ConditionKey,
    },
    AddDamageRange {
        target: TargetSel,
        scope: Scope,
        element: DamageType,
        min_slot: usize,
        max_slot: usize,
        condition: ConditionKey,
        per_scenario: Option<ScenarioVar>,
    },
    ConvertOrGain {
        target: TargetSel,
        scope: Scope,
        from: Option<DamageType>,
        to: DamageType,
        pct_slot: usize,
        is_gain: bool,
        condition: ConditionKey,
        per_scenario: Option<ScenarioVar>,
    },
    CrossActorSnapshot {
        from_target: TargetSel,
        to_target: TargetSel,
        source_stat: StatKey,
        target_stat: StatKey,
        ratio_slot: usize,
        condition: ConditionKey,
    },
    Plugin {
        id: PluginId,
        stage: StageId,
    },
    /// Explicitly audited non-combat / display-only stat (S0). Tracked separately
    /// and never counted as modeled combat coverage.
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

#[derive(Debug, Clone)]
struct BindingRule {
    ops: Vec<EffectOp>,
}

/// Compile-time validated exact binding index (single slots + ordered multi-slot tuples).
#[derive(Debug, Clone, Default)]
pub struct BindingRegistry {
    single: BTreeMap<String, BindingRule>,
    multi: BTreeMap<Vec<String>, BindingRule>,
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
        let prev = self.single.insert(key.clone(), BindingRule { ops });
        prev.is_none()
            .ok_or_else(|| format!("duplicate single binding for `{key}`"))
    }

    pub fn register_multi(
        &mut self,
        stat_ids: Vec<String>,
        ops: Vec<EffectOp>,
    ) -> Result<(), String> {
        (stat_ids.len() >= 2).ok_or("multi binding requires at least 2 stat ids")?;
        (!ops.is_empty()).ok_or_else(|| format!("empty effect list for `{stat_ids:?}`"))?;
        let prev = self.multi.insert(stat_ids.clone(), BindingRule { ops });
        prev.is_none()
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
        let mut effects = Vec::new();
        let mut gate = CoverageGate::default();
        if n == 0 {
            gate.unsupported.push(UnsupportedEntry {
                instance_id: packet.instance_id.clone(),
                stat_id: String::new(),
                value: 0.0,
                reason: "empty_packet".into(),
            });
            return (effects, gate);
        }

        // 0. Reject non-finite slot values fail-closed so NaN/Inf never poison downstream math.
        for (idx, slot) in packet.slots.iter().enumerate() {
            if !slot.value.is_finite() {
                consumed[idx] = true;
                gate.unsupported.push(UnsupportedEntry {
                    instance_id: packet.instance_id.clone(),
                    stat_id: slot.stat_id.clone(),
                    value: 0.0,
                    reason: "non_finite_value".into(),
                });
            }
        }

        // 1. Greedy non-overlapping multi-slot tuple matching (order-preserving, contiguous or paired).
        for (pattern, rule) in &self.multi {
            let mut matched_indices = Vec::with_capacity(pattern.len());
            for want in pattern {
                if let Some(pos) = packet
                    .slots
                    .iter()
                    .enumerate()
                    .position(|(i, s)| !consumed[i] && s.stat_id == *want)
                {
                    matched_indices.push(pos);
                } else {
                    matched_indices.clear();
                    break;
                }
            }
            if matched_indices.len() == pattern.len() {
                let mut local_slots = Vec::with_capacity(matched_indices.len());
                for idx in matched_indices {
                    consumed[idx] = true;
                    local_slots.push(packet.slots[idx].clone());
                }
                emit_rule(
                    &packet.instance_id,
                    rule,
                    local_slots,
                    &mut effects,
                    &mut gate,
                );
            }
        }

        // 2. Bind remaining single slots.
        for (idx, slot) in packet.slots.iter().enumerate() {
            if consumed[idx] {
                continue;
            }
            if let Some(rule) = self.single.get(&slot.stat_id) {
                consumed[idx] = true;
                emit_rule(
                    &packet.instance_id,
                    rule,
                    vec![slot.clone()],
                    &mut effects,
                    &mut gate,
                );
            } else {
                gate.unsupported.push(UnsupportedEntry {
                    instance_id: packet.instance_id.clone(),
                    stat_id: slot.stat_id.clone(),
                    value: slot.value,
                    reason: "unmapped_stat_id".into(),
                });
            }
        }

        (effects, gate)
    }
}

fn emit_rule(
    instance_id: &SourceInstanceId,
    rule: &BindingRule,
    slot_values: Vec<StatSlot>,
    effects: &mut Vec<BoundEffect>,
    gate: &mut CoverageGate,
) {
    let slot_count = slot_values.len();
    let is_no_combat = rule.ops.len() == 1 && matches!(rule.ops[0], EffectOp::NoCombatEffect);
    if is_no_combat {
        gate.no_combat_slots += slot_count;
        return;
    }
    gate.modeled_slots += slot_count;
    for op in &rule.ops {
        effects.push(BoundEffect {
            instance_id: instance_id.clone(),
            op: op.clone(),
            slot_values: slot_values.clone(),
        });
    }
}
