//! The environment-finalize stage dispatch framework.
//!
//! PoB2's model is "the first half of perform keeps writing to modDB, the
//! second half's defence→offence only reads and aggregates" (the
//! CalcPerform.lua stage tree). This module provides a fixed 7-stage
//! dispatch at the start of `perform`, before offence/defence: mechanics
//! like buff/aura/curse/enemy ailments are implemented in their own
//! dedicated modules by their owning track and hooked into the corresponding
//! stage slot; this file is only responsible for the **ordering**.
//!
//! Framework constraints (D1):
//! - Each stage is a local, pure `pub fn xxx(env: &mut Env)` procedure
//!   (only writes `env.player.mod_db` / `env.enemy.mod_db` /
//!   `env.cfg.conditions`), introducing no shared mutable state; every
//!   written modifier carries `SourceId` attribution (see SourceKind's
//!   `ConfigOption`/`Buff`/`Flask`/`GrantedKeystone` in pobr-data's source.rs).
//! - Each stage defaults to **no-op safe**: with no buff spec / no flask /
//!   no EnemyModifier, every output value is unchanged (a migration invariant anchor).
//! - The offence/defence order is not being adjusted here; all new
//!   mechanics happen before both of them.
//!
//! At T0, every stage was a no-op stub; each track rewrites its call body once its own module is implemented.

use std::collections::HashMap;

use pobr_data::prelude::*;

use crate::Modifier;

use super::Env;

/// Threads of Chaos ("Grants Unravelling"): while affected by Unravelling,
/// Chaos Damage also contributes to Freeze, Ignite, or Shock per the selected
/// `conditionUnravelling` choice (`ColdUnravel` / `FireUnravel` / `LightningUnravel`).
fn apply_unravelling(env: &mut Env) {
    let global = super::sidebar::character_scope(&env.cfg);
    if !env.player.mod_db.flag(&global, "Unravelling") {
        return;
    }
    let origin = env
        .player
        .mod_db
        .flag_source(&global, "Unravelling")
        .cloned();
    for (cond, flag_name) in [
        ("ColdUnravel", "ChaosCanFreeze"),
        ("FireUnravel", "ChaosCanIgnite"),
        ("LightningUnravel", "ChaosCanShock"),
    ] {
        let cond_flag = format!("Condition:{cond}");
        if (env.cfg.condition(cond) || env.player.mod_db.flag(&global, &cond_flag))
            && !env
                .player
                .mod_db
                .named(flag_name)
                .any(|m| m.source.as_deref() == Some("Unravelling"))
        {
            let modifier = Modifier::flag(flag_name).with_source("Unravelling");
            env.player.mod_db.add_mod(match &origin {
                Some(o) => modifier
                    .with_origin(o.clone().with_stat(flag_name).with_mod_type(ModType::Flag)),
                None => modifier,
            });
        }
    }
}

fn enforce_cannot_sprint(env: &mut Env) {
    if env.cfg.condition("Sprinting") && env.player.mod_db.flag(&env.cfg, "Condition:CannotSprint")
    {
        env.cfg
            .set_pass_condition(super::PassCondition::Sprinting, false);
    }
}

/// The environment-finalize dispatch entry point (the sole call site, at the
/// start of `perform`). Stage order mirrors PoB2's perform stage tree
/// (omitting the unimplemented Banner/Warcry/party stages); **must not be reordered**.
pub fn env_finalize(env: &mut Env) {
    enforce_cannot_sprint(env);
    // Stage 1 (T5): merges mod-granted keystones (including flask/buff grants, idempotent deduplication).
    merge_keystones(env);
    // Stage 2 (T3): forwards the player(+minion) db's EnemyModifier LIST into the enemy db.
    forward_enemy_modifiers(env);
    // Stage 2.5: expands Mageblood legacies (vendor CalcPerform.lua:1502-1528,
    // located before the flask effect section `:1531`). Aggregates the
    // `LegacyOf*` BASE + `MagebloodEquipped` flag marker mods into real
    // armour/evasion/resistance etc. mods; a no-op without Mageblood.
    super::mageblood::apply_mageblood_legacies(env);
    // Stage 3 (T4): merges flask/charm mods per the active configuration (gated by mode_combat).
    merge_flasks_charms(env);
    super::charm_spirits::apply(env);
    // Stage 4 (T3): the nine-way buff dispatch (aura factor / curse priority+limit / debuff→enemy).
    buff_pass(env);
    // Resolve the target against the same global radius as the panel before
    // forwarding conditional debuffs. Keep an explicitly supplied state.
    if let Some(distance) = env.cfg.skill_distance
        && !env.cfg.conditions.contains_key("EnemyInPresence")
    {
        let global = super::sidebar::character_scope(&env.cfg);
        let radius = super::sidebar::presence_radius(&env.player.mod_db, &global);
        env.cfg
            .set_pass_condition(super::PassCondition::EnemyInPresence, distance <= radius);
    }
    // Applying a mark/curse can satisfy an outer EnemyModifier condition.
    // Forward newly eligible entries now; the existing multiset dedup keeps
    // entries already forwarded before buffs from being added a second time.
    forward_enemy_modifiers(env);
    // Stage 5 (T5): a second keystone merge pass (for keystones granted by buffs/flasks).
    merge_keystones(env);
    enforce_cannot_sprint(env);
    // Evaluate Abyssal Wasting before Stage 6 misc buffs so Onslaught/Rage/Wither
    // riders gated on `EnemyAbyssalWasted` are active in Stage 6 & 6.5.
    super::combat_effects::apply_abyssal_wasting(env);
    // Stage 6 (T2): equivalent to doActorMisc (flag → buff_definitions → mods).
    expand_misc_buffs(env);
    apply_tailwind(env);
    apply_druidic_prowess(env);
    apply_unravelling(env);
    apply_sands_of_time(env);
    // Stage 5 keystones granted by flasks/buffs and Stage 6 misc buffs can add
    // or activate EnemyModifier entries; forward newly eligible ones idempotently.
    forward_enemy_modifiers(env);
    super::combat_effects::apply_abyssal_wasting(env);
    // Stage 6.5: Rage, after the buffs that change its maximum and effect.
    super::rage::apply_rage(env);
    // Stage 6.6: modifiers to something else that also apply to the player.
    super::shared_modifiers::apply_companion_damage_to_player(env);
    super::shared_modifiers::apply_shared_increases(env);
    // Stage 6.7: the Withered the enemy is stated to hold, once the skills,
    // items and buffs that can inflict it are all in.
    super::withered::apply_withered(env);
    // Stage 6.8: pre-Stage-7 enemy Blind condition sources (configured Shock
    // and Unsight) so Stage 7 ailment modifiers gated on `EnemyBlinded` see it.
    super::blind::apply_blind_sources(env);
    super::consecrated_ground::apply(&mut env.player.mod_db, &mut env.cfg);
    super::resource_generation::apply_power_charge_shock(env);
    super::player_debuffs::apply(env);
    super::armour_break::apply_armour_break(env);
    super::armour_break::apply_fully_broken_effect(env);
    super::combat_effects::apply_maim_on_armour_break(env);
    super::combat_effects::apply_maim_after_unpinned(env);
    super::combat_effects::apply_covered_in_ash(env);
    super::combat_effects::apply_neurotoxin(env);
    super::combat_effects::apply_crushing_blow(env);
    super::crit::apply_inexorable_critical(env);
    super::configured_damage::apply(env);
    super::cadiro_arrows::apply(env);
    // Stage 6.9: what animal shapeshift forms give a character the main skill puts in them.
    super::bear_form::apply_bear_form(env);
    super::bear_form::apply_wolf_form(env);
    super::bear_form::apply_wyvern_form(env);
    // Stage 7 (T4): applies non-damaging ailments (Chill/Shock → enemy db).
    apply_nondamaging_ailments(env);
    // Stage 7.2: apply Blind (including BlindOnShock triggered by Stage 7
    // ShockOverride/ShockVal, Stolen Sight, and Blind accuracy/evasion debuffs).
    super::blind::apply_blind(env);
    super::setup_env::apply_player_intimidate(env);
    // Stage 7.5: bridges enemy-side condition flags → cfg conditions (vendor
    // ModStore's GetCondition semantics: a condition's truth value = the
    // conditions table **or** the aggregated modDB `Condition:<X>` FLAG --
    // a condition state applied to the enemy by a mod (e.g. body armour's
    // "Enemies in your Presence are Intimidated" → the enemy db's
    // `Condition:Intimidated` flag) is equivalent to a config checkbox.
    // pobr routes all condition consumption through `cfg.conditions`, so
    // this copies the flag aggregation result back after every enemy-side
    // injection source (item EnemyModifier forwarding / buff_pass / ailments) has landed.
    // Bridge the enemy flags consumed by base modifiers and conditional player
    // damage. Other conditions retain their own config/ailment paths.
    bridge_enemy_condition_flags(env);
    // Exposure is reduced in `perform` once the character's defences are
    // known (`setup_env::reduce_enemy_exposure`): a banner's exposure can be
    // "per 1000 Armour".
}

/// Stages 1/5 (T5 implementation): injects keystones granted by
/// `Env::keystone_mods` into the player modDB (mirrors CalcPerform.lua:66-76's
/// mergeKeystones, matching `env.keystonesAdded`'s dedup semantics).
/// Implementation lives in [`super::keystone_merge`]; zero writes with an
/// empty map / no granting mod.
pub fn merge_keystones(env: &mut Env) {
    super::keystone_merge::merge_keystones(env);
}

/// Stage 2 (T3-C4-3): forwards the player(+minions) db's `EnemyModifier` LIST into the enemy db.
///
/// Mirrors vendor `CalcPerform.lua:486-500 applyEnemyModifiers` (verified against commit `2df5a74`):
/// - `:491`'s `actor.modDB:Tabulate(nil, nil, "EnemyModifier")` takes each
///   `value.mod` (inner); pobr's equivalent = filters outer entries matching
///   `name == "EnemyModifier" && mod_type == List && matches(cfg)` and
///   unwraps the [`crate::ModValue::NestedMods`] payload (this goes through
///   `iter_mods` directly, rather than [`crate::ModDb::list_nested`]'s
///   pass-through semantics, in order to keep the outer context for the source fallback below).
/// - `:495`'s `local source = mod.source or value.mod.source`: when inner
///   lacks a source, it falls back to the **outer** entry's `source`/`origin`
///   -- the parse layer only attaches `SourceId` attribution to the outer
///   entry (item/passive/gem ingest), so after forwarding, inner can still
///   be traced back to the original source (attribution passes through).
/// - `:487-498`'s `actor.appliedEnemyModifiers` instance cache (triggered
///   multiple times at call sites `:762` / `:1107-1111`; an already-forwarded
///   mod isn't re-injected, but distinct instances with equal values are
///   each kept). pobr's stateless equivalent within a single perform: the
///   enemy db's existing modifier identities form a **multiset** -- a
///   candidate first deducts against an existing entry with the same
///   identity, and only what's left over gets injected; repeated calls are
///   idempotent and don't swallow multiple equal-valued sources. Identity =
///   full-field equality of inner after the source fallback ([`DedupSeed`]'s
///   semantic-scalar bucketing plus the bucket's `Modifier`-derived
///   `PartialEq` for the final call, covering name/type/value/tags/flags/
///   source/origin; colliding with a native enemy db injection would
///   require every field to match, and setup_env's source strings like
///   `enemy <id>` can never collide with a mod's raw text).
///
/// No-op safe: writes no state without any `EnemyModifier` entry (a D1
/// migration invariant anchor). inner always carries `Condition:Effective`
/// (attached by the parse layer), so it doesn't match under the panel view
/// (`mode_effective == false`) aggregation -- forwarding by itself never changes existing output.
pub fn forward_enemy_modifiers(env: &mut Env) {
    // The enemy db's existing "bucket key → (representative mod, remaining
    // count)" multiset (the base for idempotent deduction). Bucket key =
    // semantic scalars (see [`DedupSeed`]); the final identity within a
    // bucket is decided by `Modifier`'s derived `PartialEq` (covering every
    // field including tags/origin), equivalent to the old full-field Debug
    // fingerprint but without coupling to Debug text.
    let mut existing: HashMap<DedupSeed, Vec<(Modifier, usize)>> = HashMap::new();
    for m in env.enemy.mod_db.iter_mods() {
        let bucket = existing.entry(dedup_seed(m)).or_default();
        match bucket.iter_mut().find(|(rep, _)| *rep == *m) {
            Some(entry) => entry.1 += 1,
            None => bucket.push((m.clone(), 1)),
        }
    }

    // Collects read-only first (player + minions), then writes to enemy all
    // at once (separating borrows + a deterministic order).
    let mut forwarded: Vec<Modifier> = Vec::new();
    let source_dbs =
        std::iter::once(&env.player.mod_db).chain(env.minions.iter().map(|m| &m.mod_db));
    for db in source_dbs {
        for outer in db.named("EnemyModifier") {
            if outer.mod_type != ModType::List || !outer.matches(&env.cfg) {
                continue;
            }
            let Some(nested) = outer.value.as_nested_mods() else {
                continue;
            };
            for inner in nested {
                let mut fwd = inner.clone();
                // vendor :495 source fallback: inner inherits the outer entry's source/origin when it lacks its own.
                if fwd.source.is_none() {
                    fwd.source = outer.source.clone();
                }
                if fwd.origin.is_none() {
                    fwd.origin = outer.origin.clone();
                }
                // Idempotent deduction: when a representative with the same
                // identity (PartialEq) and remaining count exists in the
                // bucket → deducts, no re-injection; otherwise forwarded as a new entry.
                let abated = existing
                    .get_mut(&dedup_seed(&fwd))
                    .and_then(|bucket| {
                        bucket
                            .iter_mut()
                            .find(|(rep, count)| *count > 0 && *rep == fwd)
                    })
                    .map(|entry| entry.1 -= 1)
                    .is_some();
                if !abated {
                    forwarded.push(fwd);
                }
            }
        }
    }
    for m in forwarded {
        env.enemy.mod_db.add_mod(m);
    }
}

/// The "bucket key" used for forwarding dedup (see [`forward_enemy_modifiers`]'s docs).
///
/// Replaces the old `format!("{m:?}")`: the old implementation coupled dedup
/// behavior to `Modifier`'s **non-contractual** `Debug` text, and heap-
/// allocated a full Debug String per mod on the forwarding hot path.
/// This instead builds a `Hash+Eq` bucket key from semantic scalar fields;
/// the final identity within a bucket is decided by `Modifier`'s own derived
/// `PartialEq` (covering every field including tags/origin) -- this avoids
/// laying a global `Hash/Eq` over `Modifier` (f64 plus semantics too broad
/// for that), while staying robust to future field additions (identity
/// resolution always goes through the derived `PartialEq`, so it can never
/// silently mismatch due to a hand-written mirror missing a field).
/// `name`/`mod_type`/`value` (f64→bits)/`source`/`flags`/`keyword_flags` are
/// only used for bucketing; collisions are resolved by `PartialEq` within the bucket.
#[derive(PartialEq, Eq, Hash)]
struct DedupSeed {
    name: ModName,
    mod_type: ModType,
    value: ValueSeed,
    source: Option<String>,
    flags: u64,
    keyword_flags: u64,
}

/// [`DedupSeed`]'s value bucketing projection: f64 uses `to_bits` (exact
/// bucketing, working around f64 not being `Eq`); nested payloads don't
/// enter the key (they almost never appear on the forwarding path), and all fall into the same bucket for `PartialEq` to resolve.
#[derive(PartialEq, Eq, Hash)]
enum ValueSeed {
    Number(u64),
    Bool(bool),
    Text(String),
    Nested,
}

fn dedup_seed(m: &Modifier) -> DedupSeed {
    let value = match &m.value {
        crate::ModValue::Number(n) => ValueSeed::Number(n.to_bits()),
        crate::ModValue::Bool(b) => ValueSeed::Bool(*b),
        crate::ModValue::Text(t) => ValueSeed::Text(t.clone()),
        crate::ModValue::NestedMods(_) => ValueSeed::Nested,
    };
    DedupSeed {
        name: m.name.clone(),
        mod_type: m.mod_type,
        value,
        source: m.source.clone(),
        flags: m.flags.bits(),
        keyword_flags: m.keyword_flags.bits(),
    }
}

/// Stage 3: merges flask/charm mods -- the carrier List mod's nested mods
/// are scaled by the effect factor and merged into the player db (mirrors
/// vendor `CalcPerform.lua:1429-1663` mergeFlasks/mergeCharms; line numbers verified against source).
///
/// Selected slots supply `FlaskBuff`/`CharmBuff` payloads. Unselected flasks
/// retain an `InactiveFlaskBuff` payload, admitted only when the equipped
/// base and rarity satisfy Reverie's explicit constant-effect rule. A Life
/// flask that cannot be used needs that constant effect even when selected.
///
/// Vendor mirror (line numbers):
/// - `:1656-1663` gates the whole section on `env.mode_combat` →
///   `cfg.mode_combat` (D5, default false = zero behavior);
/// - `:1405`/`:1495` flask effect = `Σ INC FlaskEffect +
///   item.flaskData.effectInc` (the local share is the payload's
///   `LocalUtilityEffect`); `:1587`/`:1602` mirror this for charms (`CharmEffect`);
/// - `:1589`'s `charmLimit = min(Override(CharmLimit) or Σ BASE CharmLimit, 3)`,
///   with the cap injected via `cfg.constants.game().charm_limit_cap` (no
///   new magic numbers allowed); `:1640-1643` charms over the limit aren't
///   merged (deducted by payload insertion order -- vendor's `pairs()`
///   order is itself undefined, so a deterministic order is used here instead);
/// - `:1493-1530`'s `ScaleAddList(modList, effectMod)`: numeric mod scaling
///   goes through [`super::buff_pass::scale_value`] (deduplicated: reuses
///   the same rounding kernel as the T1 write primitive
///   `ModDb::scale_add_mod` -- precision exceptions are looked up via
///   `Env::high_precision`, non-integer raw values follow
///   `defaultHighPrecision`'s floor, default `m_modf(round(v×scale, 2))` truncation, ModStore.lua:69-76); flags aren't scaled;
/// - `:41-63`'s `mergeBuff`: mods with the same params within the same group
///   (same base) take the **max** value rather than stacking;
/// - `:1535-1542`/`:1646-1647` conditions: `UsingFlask`/`UsingCharm` +
///   `Using<base name with spaces stripped>` + `UsingLifeFlask` (base name
///   contains "Life Flask" and lacks `CannotRecoverLifeOutsideLeech`) / `UsingManaFlask`;
/// - `:1561`'s `FlasksDoNotApplyToPlayer` → the flask's buff and conditions
///   don't land on the player at all.
///
/// Per-item duration, charges and recovery are calculated by `calc::utility`.
/// Mageblood, `MagicUtilityFlaskEffect`/`MagicCharmEffect` and non-player
/// flask recipients remain unmodelled. The build layer includes a charm
/// base's inherent buff in its payload before merging.
///
/// Attribution: both the carrier and its inner mods carry
/// `SourceId(SourceKind::Flask, "flask.<slot>")` (attached during ingest),
/// so every mod remains traceable after being merged and injected.
/// Idempotent: skipped when a non-List Flask-sourced mod already exists in
/// the player db (repeated perform within the same Env doesn't re-merge).
/// No-op safe: writes no state without any payload / when `mode_combat == false` (a D1 migration invariant anchor).
/// The character's Charm slots: "Has N Charm Slots" on the belt and "+N Charm
/// Slot" from elsewhere (`CharmLimit`), capped by the active game data; "Cannot use Charms"
/// leaves none.
pub fn charm_slots(db: &crate::ModDb, cfg: &crate::CalcConfig) -> f64 {
    db.override_(cfg, "CharmLimit")
        .unwrap_or_else(|| db.sum_by_name(ModType::Base, cfg, &["CharmLimit"]))
        .min(cfg.constants.game().charm_limit_cap)
}

pub fn merge_flasks_charms(env: &mut Env) {
    use std::collections::BTreeMap;

    use crate::ModValue;
    use crate::calc::constants::{
        CHARM_BUFF_LIST_NAME, FLASK_BUFF_LIST_NAME, INACTIVE_FLASK_BUFF_LIST_NAME,
        LOCAL_UTILITY_EFFECT_NAME,
    };

    /// Vendor's mergeBuff (CalcPerform.lua:41-63): when an entry with the
    /// same params (name/type/flags/keywordFlags/tags) already exists, takes
    /// the max value rather than stacking; otherwise appends.
    fn merge_buff_max(group: &mut Vec<Modifier>, candidate: Modifier) {
        let same_params = |a: &Modifier, b: &Modifier| {
            a.name == b.name
                && a.mod_type == b.mod_type
                && a.flags == b.flags
                && a.keyword_flags == b.keyword_flags
                && a.tags == b.tags
        };
        if candidate.mod_type != ModType::List
            && let Some(existing) = group.iter_mut().find(|m| same_params(m, &candidate))
        {
            if let (Some(new), Some(old)) =
                (candidate.value.as_number(), existing.value.as_number())
                && new > old
            {
                *existing = candidate;
            }
            return;
        }
        group.push(candidate);
    }

    if !env.cfg.mode_combat {
        return;
    }
    // Idempotency guard: an existing non-List Flask-sourced mod means this Env has already merged them in.
    let already_merged = env.player.mod_db.iter_mods().any(|m| {
        m.mod_type != ModType::List
            && !m.name.as_str().starts_with("LocalUtility:")
            && m.origin
                .as_ref()
                .is_some_and(|o| o.source_id.kind == SourceKind::Flask)
    });
    if already_merged {
        return;
    }

    let carriers: Vec<Modifier> = env
        .player
        .mod_db
        .named(FLASK_BUFF_LIST_NAME)
        .chain(env.player.mod_db.named(INACTIVE_FLASK_BUFF_LIST_NAME))
        .chain(env.player.mod_db.named(CHARM_BUFF_LIST_NAME))
        .filter(|m| {
            m.mod_type == ModType::List && m.matches(&env.cfg) && m.value.as_nested_mods().is_some()
        })
        .cloned()
        .collect();
    if carriers.is_empty() {
        return;
    }
    // Determinism note: when charms exceed `charm_limit`, "which one gets
    // dropped" follows payload insertion order -- every charm payload shares
    // the single `CHARM_BUFF_LIST_NAME` ModName, landing in one Vec bucket in the
    // ModDb, laid out consecutively in ingest slot order (not scattered
    // across HashMap buckets), so the deduction order is deterministic. See
    // the `charm_limit_caps_number_of_active_charms` test for this pinned insertion-order semantics.
    let db = &env.player.mod_db;
    let cfg = &env.cfg;
    // Rounding precision rules (deduplicated: the ScaleAddMod primitive's
    // exception table; vendor's ScaleAddList → ScaleAddMod already looks up
    // highPrecisionMods per mod, ModStore.lua:69).
    let rules = &env.high_precision;
    let flask_effect_inc = db.sum_by_name(ModType::Inc, cfg, &["FlaskEffect"]);
    let charm_effect_inc = db.sum_by_name(ModType::Inc, cfg, &["CharmEffect"]);
    let mut charm_budget = charm_slots(db, cfg);
    let flasks_do_not_apply = db.flag(cfg, "FlasksDoNotApplyToPlayer");
    let cannot_recover_life = db.flag(cfg, "CannotRecoverLifeOutsideLeech");

    // mergeBuff grouping: `(is_charm, base name)` → same group, same params take the max (BTreeMap for a deterministic order).
    let mut groups: BTreeMap<(bool, String), Vec<Modifier>> = BTreeMap::new();
    let mut conditions: Vec<String> = Vec::new();
    for carrier in &carriers {
        let is_charm = carrier.name.as_str() == CHARM_BUFF_LIST_NAME;
        let spec = env.utility_items.iter().find(|item| {
            carrier.origin.as_ref().is_some_and(|origin| {
                origin.source_id == crate::calc::constants::flask_charm_source(&item.slot)
            })
        });
        let constant = spec.is_some_and(|item| item.has_constant_life_effect(db, cfg));
        if carrier.name.as_str() == INACTIVE_FLASK_BUFF_LIST_NAME && !constant {
            continue;
        }
        let base_name = carrier.source.clone().unwrap_or_default();
        let is_life_flask = !is_charm
            && spec.map_or_else(
                || base_name.contains("Life Flask"),
                |item| item.base.life > 0.0,
            );
        if is_life_flask && db.flag(cfg, "CannotUseLifeFlasks") && !constant {
            continue;
        }
        let is_mana_flask = !is_charm
            && spec.map_or_else(
                || base_name.contains("Mana Flask"),
                |item| item.base.mana > 0.0,
            );
        let slot_cannot_be_used = !is_charm
            && spec.is_some_and(|item| {
                db.flag(
                    cfg,
                    &crate::calc::utility::local_name(&item.slot, "UtilityCannotBeUsed"),
                )
            });
        // Record past-8s flask use before the player-recipient check: flags like
        // FlasksDoNotApplyToPlayer suppress flask buffs and active-use conditions,
        // while usable flasks that can be activated still count as used.
        if !is_charm
            && carrier.name.as_str() == FLASK_BUFF_LIST_NAME
            && !slot_cannot_be_used
            && !(is_life_flask && db.flag(cfg, "CannotUseLifeFlasks"))
        {
            conditions.push("UsedFlaskPast8Seconds".to_string());
            if is_life_flask {
                conditions.push("UsedLifeFlaskPast8Seconds".to_string());
            }
            if is_mana_flask {
                conditions.push("UsedManaFlaskPast8Seconds".to_string());
            }
        }
        if is_charm {
            if charm_budget < 1.0 {
                continue; // :1640-1643 over the charm limit.
            }
            charm_budget -= 1.0;
        } else if flasks_do_not_apply {
            continue; // :1561 (buff and conditions share this gate).
        }
        // `named()` enumerates rejected carriers too. The ledger needs the
        // actual admission decision, not an inference from that enumeration.
        db.note_used(carrier);
        let nested = carrier.value.as_nested_mods().unwrap_or(&[]);
        let local_inc: f64 = nested
            .iter()
            .filter(|m| m.name.as_str() == LOCAL_UTILITY_EFFECT_NAME)
            .filter_map(|m| m.value.as_number())
            .sum();
        let global_inc = if is_charm {
            charm_effect_inc
        } else {
            flask_effect_inc
        };
        let effect_mod = 1.0 + (global_inc + local_inc) / 100.0;

        conditions.push(if is_charm { "UsingCharm" } else { "UsingFlask" }.to_string());
        if !base_name.is_empty() {
            let compact: String = base_name.chars().filter(|c| !c.is_whitespace()).collect();
            conditions.push(format!("Using{compact}"));
        }
        if !is_charm {
            if is_life_flask && !cannot_recover_life {
                conditions.push("UsingLifeFlask".to_string());
            }
            if is_mana_flask {
                conditions.push("UsingManaFlask".to_string());
            }
        }

        let group = groups.entry((is_charm, base_name)).or_default();
        for inner in nested
            .iter()
            .filter(|m| m.name.as_str() != LOCAL_UTILITY_EFFECT_NAME)
        {
            let mut scaled = inner.clone();
            if let Some(value) = scaled.value.as_number() {
                scaled.value = ModValue::Number(super::buff_pass::scale_value(
                    rules,
                    scaled.name.as_str(),
                    scaled.mod_type,
                    value,
                    effect_mod,
                ));
            }
            merge_buff_max(group, scaled);
        }
    }

    for group in groups.into_values() {
        for modifier in group {
            env.player.mod_db.add_mod(modifier);
        }
    }
    for condition in conditions {
        env.cfg.conditions.insert(condition, true);
    }
    apply_past_8s_condition_implications(&mut env.cfg);
}

/// Derives PoE2 1.0 past-8-second charge consumption and flask-use conditions
/// from explicit shorter-window consumption or typed 8s flask use inputs without
/// conflating held removable charges or constant/active-effect-only states with use.
pub fn apply_past_8s_condition_implications(cfg: &mut crate::CalcConfig) {
    if cfg.multiplier("EnduranceChargesConsumedRecently") > 0.0
        || cfg.condition("ConsumedEnduranceChargeRecently")
    {
        cfg.conditions
            .insert("ConsumedEnduranceChargePast8Seconds".to_string(), true);
    }
    if cfg.condition("ConsumedFrenzyChargeRecently") {
        cfg.conditions
            .insert("ConsumedFrenzyChargePast8Seconds".to_string(), true);
    }
    if cfg.condition("ConsumedPowerChargeRecently") {
        cfg.conditions
            .insert("ConsumedPowerChargePast8Seconds".to_string(), true);
    }
    if cfg.condition("UsedLifeFlaskRecently") {
        cfg.conditions
            .insert("UsedLifeFlaskPast8Seconds".to_string(), true);
    }
    if cfg.condition("JustUsedManaFlask") {
        cfg.conditions
            .insert("UsedManaFlaskPast8Seconds".to_string(), true);
    }
    if cfg.condition("UsedLifeFlaskPast8Seconds") || cfg.condition("UsedManaFlaskPast8Seconds") {
        cfg.conditions
            .insert("UsedFlaskPast8Seconds".to_string(), true);
    }
    if cfg.condition("FrozenEnemyRecently") {
        cfg.conditions
            .insert("FrozenEnemyPast8Seconds".to_string(), true);
    }
}

/// Stage 4 (T3 implementation): the nine-way dispatch for `Env::buff_skills`
/// (mirrors CalcPerform.lua:1831-2984; aura factor `:2102-2105` / curse
/// priority `:454-485` + limit `:2829-2833`), the whole section gated on
/// `cfg.mode_buffs`. Implementation in [`super::buff_pass`]; a no-op (every
/// value unchanged) when `mode_buffs == false` (the default) or there's no buff spec.
pub fn buff_pass(env: &mut Env) {
    super::buff_pass::buff_pass(env);
}

/// Stage 6: the character's built-in buffs -- flags are expanded via
/// `Env::buff_definitions` (injected from `overlay/buff_definitions.json`)
/// into mods written back to `env.player.mod_db`, with accompanying
/// conditions written to `env.cfg.conditions`, only in combat
/// (`cfg.mode_combat`). Each minion runs the same expansion on itself
/// (`perform_minions`), see [`expand_actor_misc_buffs`].
///
/// Attribution: `(SourceKind::Buff, "buff.<id>")`; a def whose id has
/// already been expanded (a repeated `perform` within the same Env) is skipped, guaranteeing idempotency with no double-counting.
pub fn expand_misc_buffs(env: &mut Env) {
    let enemy_mods = expand_actor_misc_buffs(
        &mut env.player.mod_db,
        &mut env.cfg,
        &env.enemy.mod_db,
        &env.buff_definitions,
        env.buff_expander.as_deref(),
    );
    env.enemy.mod_db.add_list(enemy_mods);
}

/// The Tailwind keyword (https://poe2db.tw/us/Tailwind) gives one shared
/// buff, even with multiple gain sources. The input describes active stacks,
/// independently of entering Stealth or being hit.
fn apply_tailwind(env: &mut Env) {
    let db = &mut env.player.mod_db;
    let cfg = &mut env.cfg;
    if !cfg.mode_combat || !db.flag(cfg, "Condition:CanHaveTailwind") {
        return;
    }
    if db.named("MovementSpeed").any(|m| {
        m.origin
            .as_ref()
            .is_some_and(|o| o.source_id.id == "buff.Tailwind")
    }) {
        return;
    }
    let raw = cfg.multiplier("Tailwind");
    let stacks = if raw.is_finite() && raw >= 1.0 {
        raw.floor().min(10.0)
    } else {
        0.0
    };
    if stacks <= 0.0 {
        if cfg.multipliers.contains_key("Tailwind") {
            cfg.multipliers.insert("Tailwind".into(), 0.0);
        }
        return;
    }
    cfg.multipliers.insert("Tailwind".into(), stacks);
    let origin = ModifierSource::new(SourceId::new(SourceKind::Buff, "buff.Tailwind"));
    for (name, kind, per_stack) in [
        ("MovementSpeed", ModType::Inc, 1.0),
        ("SkillSpeed", ModType::Inc, 2.0),
        ("WarcrySpeed", ModType::Inc, 2.0),
        ("TotemPlacementSpeed", ModType::Inc, 2.0),
        ("Evasion", ModType::Inc, 10.0),
        ("DeflectEffect", ModType::Base, 1.0),
    ] {
        db.add_mod(Modifier::number(name, kind, per_stack * stacks).with_origin(origin.clone()));
    }
}

/// Druidic Prowess (Amor Mandragora, `gain_druidic_prowess_per_X_rage_spent`):
/// `BuffTemplates.DruidicProwess` (`Buff_StatValues: [3, 10]`, duration `10.0`)
/// and `BuffDefinitions.druidic_prowess` (`BuffLimit: 3`, stats
/// `gain_x_rage_on_spell_hit` and `skill_speed_+%`) grant 10% increased Skill
/// Speed and +3 Rage on Spell Damage Hit per stack, up to 3 stacks. Active
/// stacks are stated explicitly via `multiplierDruidicProwess`.
fn apply_druidic_prowess(env: &mut Env) {
    let db = &mut env.player.mod_db;
    let cfg = &mut env.cfg;
    if !cfg.mode_combat || !db.flag(cfg, "Condition:CanHaveDruidicProwess") {
        return;
    }
    if db.named("RageOnSpellHit").any(|m| {
        m.origin
            .as_ref()
            .is_some_and(|o| o.source_id.id == "buff.DruidicProwess")
    }) {
        return;
    }
    let raw = cfg.multiplier("DruidicProwess");
    let stacks = if raw.is_finite() && raw >= 1.0 {
        raw.floor().min(3.0)
    } else {
        0.0
    };
    if stacks <= 0.0 {
        return;
    }
    cfg.multipliers.insert("DruidicProwess".into(), stacks);
    let origin = ModifierSource::new(SourceId::new(SourceKind::Buff, "buff.DruidicProwess"));
    for name in ["SkillSpeed", "WarcrySpeed", "TotemPlacementSpeed"] {
        db.add_mod(Modifier::number(name, ModType::Inc, 10.0 * stacks).with_origin(origin.clone()));
    }
    db.add_mod(
        Modifier::number("RageOnSpellHit", ModType::Base, 3.0 * stacks).with_origin(origin.clone()),
    );
    db.add_mod(Modifier::flag("Condition:CanGainRage").with_origin(origin));
}

/// Expands the built-in buffs one actor (the character or a minion) has,
/// from its own modifiers and calculation context, into its own ModDb and
/// context. Returns the modifiers the buffs give the enemy, for the caller
/// to place. Out of combat nothing is expanded.
pub(crate) fn expand_actor_misc_buffs(
    db: &mut crate::ModDb,
    cfg: &mut crate::CalcConfig,
    enemy_db: &crate::ModDb,
    definitions: &[pobr_data::catalog::buffs::BuffDef],
    expander: Option<&dyn super::buff_expander::MiscBuffExpander>,
) -> Vec<Modifier> {
    use pobr_data::source::SourceKind;

    if !cfg.mode_combat {
        return Vec::new();
    }
    let Some(expander) = expander else {
        return Vec::new();
    };

    // Idempotency guard: excludes defs already expanded for this actor
    // (decided by attribution id `buff.<id>`), including a buff an ally
    // grant has already expanded with its caster's magnitude.
    let expanded_ids: std::collections::BTreeSet<&str> = db
        .iter_mods()
        .filter_map(|m| m.origin.as_ref())
        .filter(|o| o.source_id.kind == SourceKind::Buff)
        .map(|o| o.source_id.id.as_str())
        .collect();
    let pending: Vec<_> = definitions
        .iter()
        .filter(|def| !expanded_ids.contains(format!("buff.{}", def.id).as_str()))
        .cloned()
        .collect();

    let expansion = expander.expand_misc_buffs(db, Some(enemy_db), cfg, &pending);
    // A buff's own multiplier (Unholy Might's magnitude, 100, that its "Gain
    // 30% of Damage as Extra Chaos Damage" is counted per) joins the
    // multiplier table, which was filled before the buffs expanded.
    for modifier in &expansion.mods {
        if modifier.mod_type == ModType::Base
            && modifier.tags.is_empty()
            && let Some(var) = modifier.name.as_str().strip_prefix("Multiplier:")
            && let Some(value) = modifier.value.as_number()
        {
            *cfg.multipliers.entry(var.to_string()).or_insert(0.0) += value;
        }
    }
    db.add_list(expansion.mods);
    for condition in expansion.conditions_set {
        cfg.conditions.insert(condition, true);
    }
    // Handler scalars add to the actor's multipliers (Fortify adds one
    // `BuffOnSelf`; see the registry::HandlerOutcome docs).
    for (var, value) in expansion.multipliers {
        *cfg.multipliers.entry(var).or_insert(0.0) += value;
    }
    expansion.enemy_mods
}

/// The definition installs the base magnitude before final Mana is available.
/// Resolve the caster's granted magnitude once that resource snapshot is ready.
/// Blackened Heart (`unholy_might_granted_magnitude_+%_per_100_maximum_mana`)
/// is separate from the recipient's effect of buffs on itself.
pub(super) fn resolve_unholy_might_magnitude(env: &mut Env) {
    if !env.cfg.multipliers.contains_key("UnholyMightMagnitude") {
        return;
    }
    let inc =
        env.player
            .mod_db
            .sum_by_name(ModType::Inc, &env.cfg, &["UnholyMightGrantedMagnitude"]);
    if let Some(magnitude) = env.cfg.multipliers.get_mut("UnholyMightMagnitude") {
        // Add magnitude points before the definition's multiplier tag rounds
        // them: 100 + 16 must not become 115.999... through 100 * 1.16.
        *magnitude = (*magnitude + *magnitude * inc / 100.0).max(0.0);
    }
}

/// Quicksand Hourglass (`AscendancySorceress2Notable8`): grants the oscillating
/// Sands of Time buffs (`BuffDefinitions.chronomancer_cast_speed` ->
/// `skill_speed_+%` and `BuffDefinitions.chronomancer_area_of_effect` ->
/// `base_skill_area_of_effect_+%`). Because peak values and oscillation phase
/// are absent from exported game data, apply only the user-configured values.
fn apply_sands_of_time(env: &mut Env) {
    let has_sands = env.cfg.condition("HasSandsOfTime")
        || env.player.mod_db.flag(&env.cfg, "Condition:HasSandsOfTime");
    if !has_sands {
        return;
    }
    let already_applied = env
        .player
        .mod_db
        .iter_mods()
        .any(|m| m.source.as_deref() == Some("Sands of Time"));
    if already_applied {
        return;
    }
    let origin = env
        .player
        .mod_db
        .flag_source(&env.cfg, "Condition:HasSandsOfTime")
        .cloned();
    let mut added = Vec::new();
    let speed = env.cfg.multiplier("SandsOfTimeSkillSpeed");
    if speed.is_finite() && speed != 0.0 {
        for name in ["SkillSpeed", "WarcrySpeed", "TotemPlacementSpeed"] {
            let mut m = Modifier::number(name, ModType::Inc, speed).with_source("Sands of Time");
            if let Some(ref src) = origin {
                m = m.with_origin(src.clone().with_stat(name).with_mod_type(ModType::Inc));
            }
            added.push(m);
        }
    }
    let aoe = env.cfg.multiplier("SandsOfTimeAreaOfEffect");
    if aoe.is_finite() && aoe != 0.0 {
        let mut m =
            Modifier::number("AreaOfEffect", ModType::Inc, aoe).with_source("Sands of Time");
        if let Some(ref src) = origin {
            m = m.with_origin(
                src.clone()
                    .with_stat("AreaOfEffect")
                    .with_mod_type(ModType::Inc),
            );
        }
        added.push(m);
    }
    if !added.is_empty() {
        env.player.mod_db.add_list(added);
    }
}

/// Stage 7 (T4 implementation): applies non-damaging ailments -- folds
/// Chill/Shock's Val/Base/Override and writes the result to the enemy db
/// (mirrors CalcPerform.lua:3076-3180). Implementation in
/// [`super::ailment_apply`]; a no-op without any source mod (the no-op-safe invariant holds).
pub fn apply_nondamaging_ailments(env: &mut Env) {
    super::ailment_apply::apply_nondamaging_ailments(env);
}

/// Stage 7.5: bridges enemy-side `Condition:<X>` FLAGs → `cfg.conditions["Enemy<X>"]`.
///
/// Vendor semantics (ModStore.lua's `GetCondition`): a condition's truth
/// value = the conditions table **or** the aggregated modDB
/// `Condition:<X>` FLAG -- a condition state applied to the enemy by a mod
/// (e.g. body armour's "Enemies in your Presence are Intimidated" → the
/// enemy db's `Condition:Intimidated` flag) is equivalent to a config
/// checkbox. pobr routes all condition consumption through `cfg.conditions`,
/// so this copies the aggregated flag result back
/// (`matches(cfg)` already includes gates like the Effective/EnemyInPresence tags).
fn bridge_enemy_condition_flags(env: &mut Env) {
    // The flags retain their own gates: Zone of Control only hinders a cursed
    // enemy, and Daze's configured state is gated on the Effective view.
    const BRIDGED: &[(&str, &str)] = &[
        ("Condition:Intimidated", "EnemyIntimidated"),
        ("Condition:Crushed", "EnemyCrushed"),
        ("Condition:Dazed", "EnemyDazed"),
        ("Condition:Hindered", "EnemyHindered"),
        ("Condition:Debilitated", "EnemyDebilitated"),
        ("Condition:BleedAggravated", "EnemyBleedAggravated"),
        ("Condition:Moving", "EnemyMoving"),
        ("Condition:Immobilised", "EnemyImmobilised"),
    ];
    for &(flag, enemy_cond) in BRIDGED {
        if env.enemy.mod_db.flag(&env.cfg, flag) {
            env.cfg.conditions.insert(enemy_cond.to_string(), true);
        }
    }
    if env.enemy.mod_db.flag(&env.cfg, super::blind::BLINDED)
        && !env.enemy.mod_db.flag(&env.cfg, "BlindImmune")
        && !env.enemy.mod_db.flag(&env.cfg, "Condition:CannotBeBlinded")
    {
        env.cfg.conditions.insert("EnemyBlinded".to_string(), true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calc::{Actor, ActorBaseStats};

    /// No-op-safe invariant (originally a full T0 no-op assertion; once
    /// stage 2 landed, its semantics upgraded to "every output value is
    /// unchanged without EnemyModifier / a buff spec / a flask", a D1 anchor).
    #[test]
    fn env_finalize_is_noop_in_t0() {
        let mut env = Env::new(Actor::new(1, ActorBaseStats::default()));
        let player_mods_before = env.player.mod_db.iter_mods().count();
        let enemy_mods_before = env.enemy.mod_db.iter_mods().count();
        let conditions_before = env.cfg.conditions.clone();

        env_finalize(&mut env);

        assert_eq!(env.player.mod_db.iter_mods().count(), player_mods_before);
        assert_eq!(env.enemy.mod_db.iter_mods().count(), enemy_mods_before);
        assert_eq!(env.cfg.conditions, conditions_before);
    }

    #[test]
    fn apply_druidic_prowess_is_idempotent_across_repeated_env_finalize() {
        let mut env = Env::new(Actor::new(80, ActorBaseStats::default()));
        env.cfg.mode_combat = true;
        env.cfg.multipliers.insert("DruidicProwess".into(), 2.0);
        env.player
            .mod_db
            .add_mod(Modifier::flag("Condition:CanHaveDruidicProwess"));

        env_finalize(&mut env);
        let mods_after_first = env.player.mod_db.iter_mods().count();
        assert_eq!(
            env.player
                .mod_db
                .sum_by_name(ModType::Inc, &env.cfg, &["SkillSpeed"]),
            20.0
        );
        assert_eq!(
            env.player
                .mod_db
                .sum_by_name(ModType::Base, &env.cfg, &["RageOnSpellHit"]),
            6.0
        );

        env_finalize(&mut env);
        assert_eq!(env.player.mod_db.iter_mods().count(), mods_after_first);
        assert_eq!(
            env.player
                .mod_db
                .sum_by_name(ModType::Inc, &env.cfg, &["SkillSpeed"]),
            20.0
        );
        assert_eq!(
            env.player
                .mod_db
                .sum_by_name(ModType::Base, &env.cfg, &["RageOnSpellHit"]),
            6.0
        );
    }

    #[test]
    fn apply_tailwind_guards_nan_floors_stacks_and_is_idempotent() {
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -2.0, 0.5] {
            let mut env = Env::new(Actor::new(80, ActorBaseStats::default()));
            env.cfg.mode_combat = true;
            env.cfg.multipliers.insert("Tailwind".into(), bad);
            env.player
                .mod_db
                .add_mod(Modifier::flag("Condition:CanHaveTailwind"));
            env_finalize(&mut env);
            assert_eq!(env.cfg.multiplier("Tailwind"), 0.0, "bad={bad:?}");
            for name in [
                "MovementSpeed",
                "SkillSpeed",
                "WarcrySpeed",
                "TotemPlacementSpeed",
                "Evasion",
            ] {
                let value = env
                    .player
                    .mod_db
                    .sum_by_name(ModType::Inc, &env.cfg, &[name]);
                assert!(value.is_finite() && value == 0.0, "{name} for {bad:?}");
            }
            assert_eq!(
                env.player
                    .mod_db
                    .sum_by_name(ModType::Base, &env.cfg, &["DeflectEffect"]),
                0.0
            );
        }

        let mut env = Env::new(Actor::new(80, ActorBaseStats::default()));
        env.cfg.mode_combat = true;
        env.cfg.multipliers.insert("Tailwind".into(), 3.9);
        env.player
            .mod_db
            .add_mod(Modifier::flag("Condition:CanHaveTailwind"));
        env_finalize(&mut env);
        let mods_after_first = env.player.mod_db.iter_mods().count();
        assert_eq!(env.cfg.multiplier("Tailwind"), 3.0);
        assert_eq!(
            env.player
                .mod_db
                .sum_by_name(ModType::Inc, &env.cfg, &["MovementSpeed"]),
            3.0
        );
        assert_eq!(
            env.player
                .mod_db
                .sum_by_name(ModType::Inc, &env.cfg, &["SkillSpeed"]),
            6.0
        );
        assert_eq!(
            env.player
                .mod_db
                .sum_by_name(ModType::Inc, &env.cfg, &["Evasion"]),
            30.0
        );
        assert_eq!(
            env.player
                .mod_db
                .sum_by_name(ModType::Base, &env.cfg, &["DeflectEffect"]),
            3.0
        );

        // Second finalize must be completely idempotent (no doubling).
        env_finalize(&mut env);
        assert_eq!(env.player.mod_db.iter_mods().count(), mods_after_first);
        assert_eq!(
            env.player
                .mod_db
                .sum_by_name(ModType::Inc, &env.cfg, &["Evasion"]),
            30.0
        );
    }

    #[test]
    fn apply_unravelling_is_idempotent_across_repeated_env_finalize() {
        let mut env = Env::new(Actor::new(80, ActorBaseStats::default()));
        env.cfg.conditions.insert("ColdUnravel".into(), true);
        env.cfg.conditions.insert("LightningUnravel".into(), true);
        env.player.mod_db.add_mod(Modifier::flag("Unravelling"));

        env_finalize(&mut env);
        let count_after_first = env.player.mod_db.iter_mods().count();
        assert!(env.player.mod_db.flag(&env.cfg, "ChaosCanFreeze"));
        assert!(env.player.mod_db.flag(&env.cfg, "ChaosCanShock"));
        assert!(!env.player.mod_db.flag(&env.cfg, "ChaosCanIgnite"));

        env_finalize(&mut env);
        assert_eq!(env.player.mod_db.iter_mods().count(), count_after_first);
    }

    #[test]
    fn resolve_unholy_might_magnitude_clamps_negative_scaling_to_zero() {
        let mut positive = Env::new(Actor::new(80, ActorBaseStats::default()));
        positive
            .cfg
            .multipliers
            .insert("UnholyMightMagnitude".into(), 100.0);
        positive.player.mod_db.add_mod(Modifier::number(
            "UnholyMightGrantedMagnitude",
            ModType::Inc,
            16.0,
        ));
        resolve_unholy_might_magnitude(&mut positive);
        assert_eq!(positive.cfg.multiplier("UnholyMightMagnitude"), 116.0);

        let mut negative = Env::new(Actor::new(80, ActorBaseStats::default()));
        negative
            .cfg
            .multipliers
            .insert("UnholyMightMagnitude".into(), 100.0);
        negative.player.mod_db.add_mod(Modifier::number(
            "UnholyMightGrantedMagnitude",
            ModType::Inc,
            -150.0,
        ));
        resolve_unholy_might_magnitude(&mut negative);
        assert_eq!(negative.cfg.multiplier("UnholyMightMagnitude"), 0.0);
    }

    #[test]
    fn stage7_shock_override_triggers_blind_on_shock_stolen_sight_and_blind_debuff() {
        use crate::calc::setup_env::{enemy_accuracy, enemy_evasion};

        let mut env = Env::new(Actor::new(80, ActorBaseStats::default()));
        env.cfg = crate::CalcConfig::attack().with_mode_effective(true);
        env.enemy.base.accuracy = 1000.0;
        env.enemy.base.evasion = 2000.0;
        // Shocked Ground / skill-granted ShockOverride (no ShockedConfig checkbox).
        env.player.mod_db.add_list([
            Modifier::number("ShockOverride", ModType::Base, 20.0),
            Modifier::flag("BlindOnShock"),
            Modifier::flag("StolenSight"),
        ]);

        env_finalize(&mut env);
        assert!(env.cfg.condition("EnemyShocked"));
        assert!(env.cfg.condition("EnemyBlinded"));
        assert!(
            env.enemy
                .mod_db
                .flag(&env.cfg, super::super::blind::BLINDED)
        );
        assert_eq!(enemy_accuracy(&env.enemy, &env.cfg), 800.0);
        assert_eq!(enemy_evasion(&env.enemy, &env.cfg), 1600.0);
        assert_eq!(env.player.mod_db.more_by_name(&env.cfg, &["Accuracy"]), 1.2);
        assert_eq!(env.player.mod_db.more_by_name(&env.cfg, &["Evasion"]), 1.2);
        assert_eq!(
            env.player
                .mod_db
                .sum_by_name(ModType::Inc, &env.cfg, &["CriticalStrikeChance"]),
            30.0
        );

        // Repeated finalize remains idempotent.
        let mods_after_first = env.player.mod_db.iter_mods().count();
        env_finalize(&mut env);
        assert_eq!(env.player.mod_db.iter_mods().count(), mods_after_first);
        assert_eq!(enemy_evasion(&env.enemy, &env.cfg), 1600.0);
    }

    #[test]
    fn configured_shock_blind_on_shock_sets_enemy_blinded_before_stage7_ailment_scaling() {
        let mut env = Env::new(Actor::new(80, ActorBaseStats::default()));
        env.cfg = crate::CalcConfig::attack().with_mode_effective(true);
        env.enemy
            .mod_db
            .add_mod(Modifier::flag("Condition:ShockedConfig"));
        env.player.mod_db.add_list([
            Modifier::flag("BlindOnShock"),
            Modifier::number("EnemyShockMagnitude", ModType::Inc, 50.0)
                .with_tag(crate::ModTag::condition("EnemyBlinded", false)),
        ]);

        env_finalize(&mut env);
        assert!(env.cfg.condition("EnemyBlinded"));
        // Default 20% Shock * 1.50 (EnemyShockMagnitude vs Blinded) = 30%.
        assert_eq!(env.applied_ailments.shock.current, 30.0);
    }
}

/// Stage 2 `forward_enemy_modifiers` (T3-C4-3): forwarding / attribution pass-through / idempotent dedup / end-to-end.
#[cfg(test)]
mod forward_enemy_modifiers_tests {
    use super::*;
    use crate::calc::{Actor, ActorBaseStats};
    use crate::{CalcConfig, ModTag, ModValue};

    fn condition_tag(var: &str) -> ModTag {
        ModTag::condition(var, false)
    }

    /// An outer EnemyModifier (with Item source attribution) plus an inner mod (no origin, simulating the parse layer's output).
    fn curse_take_outer() -> Modifier {
        let inner = Modifier::number("DamageTaken", ModType::Inc, 6.0)
            .with_source("Enemies you Curse take 6% increased Damage")
            .with_tag(condition_tag("EnemyCursed"))
            .with_tag(condition_tag("Effective"));
        Modifier::new(
            "EnemyModifier",
            ModType::List,
            ModValue::NestedMods(vec![inner]),
        )
        .with_source("Enemies you Curse take 6% increased Damage")
        .with_origin(ModifierSource::new(SourceId::new(
            SourceKind::ItemEnchant,
            "item.helmet.enchant",
        )))
    }

    /// An effective-view cfg (enemy cursed + effective).
    fn effective_cursed_cfg() -> CalcConfig {
        CalcConfig::new()
            .with_condition("EnemyCursed", true)
            .with_mode_effective(true)
    }

    /// Forwarding baseline: the player db's EnemyModifier inner mod lands in
    /// the enemy db, and enemy-side aggregation matches under both
    /// conditions; the panel view (mode_effective=false) doesn't match
    /// (a micro-anchor for the ninja_parity invariant).
    #[test]
    fn forwards_nested_mods_to_enemy_db() {
        let mut env = Env::new(Actor::new(1, ActorBaseStats::default()));
        env.player.mod_db.add_mod(curse_take_outer());

        forward_enemy_modifiers(&mut env);

        let names = ["DamageTaken"];
        assert_eq!(
            env.enemy
                .mod_db
                .sum_by_name(ModType::Inc, &effective_cursed_cfg(), &names),
            6.0,
            "EnemyCursed + Effective -> enemy-side damage-taken chain matches"
        );
        let panel_cfg = CalcConfig::new().with_condition("EnemyCursed", true);
        assert_eq!(
            env.enemy
                .mod_db
                .sum_by_name(ModType::Inc, &panel_cfg, &names),
            0.0,
            "panel scope (no Effective) -> doesn't match"
        );
    }

    /// Attribution pass-through: inner has no origin → falls back to the
    /// outer SourceId when forwarded (vendor `:495`'s source fallback), and
    /// the enemy db's aggregated contribution can still be traced back to the original Item source.
    #[test]
    fn forwarding_preserves_source_id_attribution() {
        let mut env = Env::new(Actor::new(1, ActorBaseStats::default()));
        env.player.mod_db.add_mod(curse_take_outer());

        forward_enemy_modifiers(&mut env);

        let contributions = env.enemy.mod_db.contributions_by_name(
            ModType::Inc,
            &effective_cursed_cfg(),
            &["DamageTaken"],
        );
        assert_eq!(contributions.len(), 1);
        let origin = contributions[0]
            .origin
            .as_ref()
            .expect("origin should fall back to the outer entry");
        assert_eq!(
            origin.source_id,
            SourceId::new(SourceKind::ItemEnchant, "item.helmet.enchant")
        );
        // inner isn't overwritten when it has its own origin: adds another outer entry whose inner has an independent origin.
        let own_origin = ModifierSource::new(SourceId::new(SourceKind::PassiveNode, "node.123"));
        let inner = Modifier::number("ActionSpeed", ModType::Inc, -20.0)
            .with_origin(own_origin.clone())
            .with_tag(condition_tag("Effective"));
        env.player.mod_db.add_mod(
            Modifier::new(
                "EnemyModifier",
                ModType::List,
                ModValue::NestedMods(vec![inner]),
            )
            .with_origin(ModifierSource::new(SourceId::new(
                SourceKind::Item,
                "item.boots.explicit",
            ))),
        );
        forward_enemy_modifiers(&mut env);
        let contributions = env.enemy.mod_db.contributions_by_name(
            ModType::Inc,
            &CalcConfig::new().with_mode_effective(true),
            &["ActionSpeed"],
        );
        assert_eq!(
            contributions[0].origin.as_ref().unwrap().source_id,
            own_origin.source_id,
            "inner's own origin takes priority (vendor's `mod.source or ...` short-circuit semantics)"
        );
    }

    /// Idempotent dedup (vendor's instance-cache semantics, `:487-498`):
    /// repeated calls don't re-inject; multiple equal-valued source entries (within the same perform) are each kept.
    #[test]
    fn forwarding_is_idempotent_and_keeps_equal_value_duplicates() {
        let mut env = Env::new(Actor::new(1, ActorBaseStats::default()));
        // Two identical source entries within the same build (e.g. two runes with the same mod).
        env.player.mod_db.add_mod(curse_take_outer());
        env.player.mod_db.add_mod(curse_take_outer());

        forward_enemy_modifiers(&mut env);
        let names = ["DamageTaken"];
        let cfg = effective_cursed_cfg();
        assert_eq!(
            env.enemy.mod_db.sum_by_name(ModType::Inc, &cfg, &names),
            12.0,
            "two equal-valued source entries are each kept (vendor caches by instance, not merged by value)"
        );

        // Repeated calls (vendor's applyEnemyModifiers triggers at multiple points within perform) → no re-injection.
        forward_enemy_modifiers(&mut env);
        forward_enemy_modifiers(&mut env);
        assert_eq!(
            env.enemy.mod_db.sum_by_name(ModType::Inc, &cfg, &names),
            12.0,
            "idempotent: already-forwarded entries are deducted by a fingerprint multiset"
        );
        assert_eq!(env.enemy.mod_db.iter_mods().count(), 2);
    }

    /// A minion db's EnemyModifier is forwarded the same way (vendor `:1109`'s `applyEnemyModifiers(env.minion)`).
    #[test]
    fn forwards_from_minion_db() {
        let mut env = Env::new(Actor::new(1, ActorBaseStats::default()));
        let mut minion = Actor::new(1, ActorBaseStats::default());
        minion.mod_db.add_mod(curse_take_outer());
        env.minions.push(minion);

        forward_enemy_modifiers(&mut env);

        assert_eq!(
            env.enemy
                .mod_db
                .sum_by_name(ModType::Inc, &effective_cursed_cfg(), &["DamageTaken"]),
            6.0
        );
    }
}
