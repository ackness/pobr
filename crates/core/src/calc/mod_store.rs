//! PoB2-inspired orthogonal `ModStore` with `TagMask(u64)` filtering and composable `ModTag`
//! evaluation against an immutable `StatSnapshot`. Zero string lookups; zero per-stat branches.

use std::collections::{BTreeMap, BTreeSet};

use crate::calc::BuildSpec;
use crate::rules::{
    AggMode, ConditionKey, FlagId, ModKey, ModTag, ScenarioVar, StatRef, TagMask, TargetSel,
};

/// Immutable snapshot of character attributes, pools, defences, and scenario state.
/// Defence pass populates the settled stat fields so offence, exposure, and minion passes can
/// evaluate `PerStat` / `InvPerStat` / `PercentStat` / `StatThresh` cleanly in one pass.
#[derive(Debug, Clone, Default)]
pub(crate) struct StatSnapshot {
    pub level: f64,
    pub strength: f64,
    pub dexterity: f64,
    pub intelligence: f64,
    pub max_life: f64,
    pub max_mana: f64,
    pub max_es: f64,
    pub armour: f64,
    pub evasion: f64,
    pub block_chance: f64,
    pub helmet_es: f64,
    pub body_armour: f64,
    pub body_evasion: f64,
    pub shield_armour: f64,
    pub shield_evasion: f64,
    pub focus_es: f64,
    pub dual_wielding: bool,
    pub conditions: BTreeSet<ConditionKey>,
    pub vars: BTreeMap<ScenarioVar, f64>,
    pub enemy_distance: Option<f64>,
}

impl StatSnapshot {
    pub(crate) fn from_build(build: &BuildSpec) -> Self {
        Self {
            level: f64::from(build.level),
            max_life: build.base_life,
            max_mana: build.base_mana,
            max_es: build.base_es,
            armour: build.base_armour,
            evasion: build.base_evasion,
            block_chance: build.base_block_chance,
            dual_wielding: build.weapons.len() >= 2,
            conditions: build.scenario.conditions.clone(),
            vars: build.scenario.vars.clone(),
            enemy_distance: None,
            ..Default::default()
        }
    }

    pub(crate) fn stat(&self, stat: StatRef) -> f64 {
        match stat {
            StatRef::Level => self.level,
            StatRef::Strength => self.strength,
            StatRef::Dexterity => self.dexterity,
            StatRef::Intelligence => self.intelligence,
            StatRef::MaxLife => self.max_life,
            StatRef::MaxMana => self.max_mana,
            StatRef::MaxEs => self.max_es,
            StatRef::Armour => self.armour,
            StatRef::Evasion => self.evasion,
            StatRef::BlockChance => self.block_chance,
            StatRef::HelmetEs => self.helmet_es,
            StatRef::BodyArmour => self.body_armour,
            StatRef::BodyEvasion => self.body_evasion,
            StatRef::ShieldArmour => self.shield_armour,
            StatRef::ShieldEvasion => self.shield_evasion,
            StatRef::ShieldArmourOrEvasion => self.shield_armour + self.shield_evasion,
            StatRef::FocusEs => self.focus_es,
        }
    }

    pub(crate) fn var(&self, var: ScenarioVar) -> f64 {
        match var {
            ScenarioVar::PlayerLevel => self.level,
            ScenarioVar::PlayerInt => self.intelligence,
            ScenarioVar::PlayerMaxLife => self.max_life,
            ScenarioVar::PlayerMaxMana => self.max_mana,
            other => self.vars.get(&other).copied().unwrap_or(0.0),
        }
    }

    pub(crate) fn has_cond(&self, cond: ConditionKey) -> bool {
        match cond {
            ConditionKey::Always => true,
            ConditionKey::DualWielding => self.dual_wielding,
            ConditionKey::HasRage => self.vars.get(&ScenarioVar::Rage).map_or_else(
                || self.conditions.contains(&ConditionKey::HasRage),
                |&r| r >= 10.0,
            ),
            other => self.conditions.contains(&other),
        }
    }
}

/// Evaluates a composable tag chain against a modifier value and immutable snapshot.
/// Returns `None` if any gating predicate fails.
pub(crate) fn eval_tags(mut val: f64, tags: &[ModTag], snap: &StatSnapshot) -> Option<f64> {
    for tag in tags {
        match tag {
            ModTag::Cond(c, neg) => {
                let holds = snap.has_cond(*c);
                if holds == *neg {
                    return None;
                }
            }
            ModTag::VarThresh { var, op, val: thr } => {
                if !op.test(snap.var(*var), *thr) {
                    return None;
                }
            }
            ModTag::StatThresh { stat, op, val: thr } => {
                if !op.test(snap.stat(*stat), *thr) {
                    return None;
                }
            }
            ModTag::PerVar { var, div, cap } => {
                if *div <= 0.0 {
                    return None;
                }
                let steps = (snap.var(*var) / *div).floor().max(0.0);
                val *= steps;
                if let Some(c) = cap {
                    val = val.min(*c);
                }
            }
            ModTag::PerStat { stat, div, cap } => {
                if *div <= 0.0 {
                    return None;
                }
                let steps = (snap.stat(*stat) / *div).floor().max(0.0);
                val *= steps;
                if let Some(c) = cap {
                    val = val.min(*c);
                }
            }
            ModTag::InvPerStat { stat } => {
                if val <= 0.0 {
                    return None;
                }
                val = (snap.stat(*stat) / val).floor().max(0.0);
            }
            ModTag::PercentStat { stat, cap } => {
                let raw = snap.stat(*stat) * (val / 100.0);
                val = cap.map_or(raw, |c| raw.min(c));
            }
            ModTag::DistanceRamp {
                near,
                far,
                near_mult,
                far_mult,
            } => {
                let dist = snap.enemy_distance?;
                let factor = if dist <= *near {
                    *near_mult
                } else if dist >= *far {
                    *far_mult
                } else {
                    let t = (dist - *near) / (*far - *near);
                    *near_mult + (*far_mult - *near_mult) * t
                };
                val *= factor;
            }
        }
    }
    Some(val)
}

#[derive(Debug, Clone)]
pub(crate) struct ModEntry {
    pub mode: AggMode,
    pub val: f64,
    pub req: TagMask,
    pub exc: TagMask,
    pub tags: Vec<ModTag>,
}

/// Private modifier store indexed strictly by `(TargetSel, ModKey)`.
#[derive(Debug, Default, Clone)]
pub(crate) struct ModStore {
    entries: BTreeMap<(TargetSel, ModKey), Vec<ModEntry>>,
}

impl ModStore {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn add(
        &mut self,
        target: TargetSel,
        key: ModKey,
        mode: AggMode,
        val: f64,
        req: TagMask,
        exc: TagMask,
        tags: Vec<ModTag>,
    ) {
        self.entries
            .entry((target, key))
            .or_default()
            .push(ModEntry {
                mode,
                val,
                req,
                exc,
                tags,
            });
    }

    pub(crate) fn eval(
        &self,
        target: TargetSel,
        key: ModKey,
        ctx: TagMask,
        snap: &StatSnapshot,
        base_default: f64,
    ) -> f64 {
        let Some(list) = self.entries.get(&(target, key)) else {
            return base_default;
        };
        let mut base = 0.0_f64;
        let mut inc = 0.0_f64;
        let mut more = 1.0_f64;
        let mut grouped: BTreeMap<u16, f64> = BTreeMap::new();
        let mut override_val: Option<f64> = None;

        for e in list {
            if !ctx.matches(e.req, e.exc) {
                continue;
            }
            let Some(v) = eval_tags(e.val, &e.tags, snap) else {
                continue;
            };
            match e.mode {
                AggMode::Base | AggMode::Cap => base += v,
                AggMode::Inc => inc += v,
                AggMode::More => more *= 1.0 + v / 100.0,
                AggMode::GroupedMore(g) => *grouped.entry(g).or_insert(0.0) += v,
                AggMode::Override => override_val = Some(v),
                AggMode::Flag => {}
            }
        }
        if let Some(ov) = override_val {
            return ov;
        }
        for &g in grouped.values() {
            more *= 1.0 + g / 100.0;
        }
        (base_default + base) * (1.0 + inc / 100.0) * more
    }

    pub(crate) fn base_sum(
        &self,
        target: TargetSel,
        key: ModKey,
        ctx: TagMask,
        snap: &StatSnapshot,
    ) -> f64 {
        let Some(list) = self.entries.get(&(target, key)) else {
            return 0.0;
        };
        list.iter()
            .filter(|e| matches!(e.mode, AggMode::Base | AggMode::Cap) && ctx.matches(e.req, e.exc))
            .filter_map(|e| eval_tags(e.val, &e.tags, snap))
            .sum()
    }

    pub(crate) fn inc_sum(
        &self,
        target: TargetSel,
        key: ModKey,
        ctx: TagMask,
        snap: &StatSnapshot,
    ) -> f64 {
        let Some(list) = self.entries.get(&(target, key)) else {
            return 0.0;
        };
        list.iter()
            .filter(|e| e.mode == AggMode::Inc && ctx.matches(e.req, e.exc))
            .filter_map(|e| eval_tags(e.val, &e.tags, snap))
            .sum()
    }

    pub(crate) fn more_mult(
        &self,
        target: TargetSel,
        key: ModKey,
        ctx: TagMask,
        snap: &StatSnapshot,
    ) -> f64 {
        let Some(list) = self.entries.get(&(target, key)) else {
            return 1.0;
        };
        let mut more = 1.0_f64;
        let mut grouped: BTreeMap<u16, f64> = BTreeMap::new();
        for e in list {
            if !ctx.matches(e.req, e.exc) {
                continue;
            }
            match e.mode {
                AggMode::More => {
                    if let Some(v) = eval_tags(e.val, &e.tags, snap) {
                        more *= 1.0 + v / 100.0;
                    }
                }
                AggMode::GroupedMore(g) => {
                    if let Some(v) = eval_tags(e.val, &e.tags, snap) {
                        *grouped.entry(g).or_insert(0.0) += v;
                    }
                }
                _ => {}
            }
        }
        for &g in grouped.values() {
            more *= 1.0 + g / 100.0;
        }
        more
    }

    pub(crate) fn has_flag(
        &self,
        target: TargetSel,
        flag: FlagId,
        ctx: TagMask,
        snap: &StatSnapshot,
    ) -> bool {
        let Some(list) = self.entries.get(&(target, ModKey::Flag(flag))) else {
            return false;
        };
        list.iter().any(|e| {
            ctx.matches(e.req, e.exc) && eval_tags(e.val, &e.tags, snap).is_some_and(|v| v != 0.0)
        })
    }

    pub(crate) fn view<'a>(&'a self, target: TargetSel, snap: &'a StatSnapshot) -> ModView<'a> {
        ModView {
            store: self,
            target,
            snap,
        }
    }
}

/// Ergonomic read-only projection of `ModStore` bound to a fixed `(TargetSel, &StatSnapshot)`.
#[derive(Clone, Copy)]
pub(crate) struct ModView<'a> {
    store: &'a ModStore,
    target: TargetSel,
    snap: &'a StatSnapshot,
}

impl ModView<'_> {
    pub(crate) fn eval(self, key: ModKey, ctx: TagMask, base: f64) -> f64 {
        self.store.eval(self.target, key, ctx, self.snap, base)
    }
    pub(crate) fn base(self, key: ModKey, ctx: TagMask) -> f64 {
        self.store.base_sum(self.target, key, ctx, self.snap)
    }
    pub(crate) fn inc(self, key: ModKey, ctx: TagMask) -> f64 {
        self.store.inc_sum(self.target, key, ctx, self.snap)
    }
    pub(crate) fn more(self, key: ModKey, ctx: TagMask) -> f64 {
        self.store.more_mult(self.target, key, ctx, self.snap)
    }
    pub(crate) fn flag(self, flag: FlagId, ctx: TagMask) -> bool {
        self.store.has_flag(self.target, flag, ctx, self.snap)
    }
}
