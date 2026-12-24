//! The nine-way buff dispatch.
//!
//! Mirrors PoB2 `Modules/CalcPerform.lua` (verified against vendor commit `2df5a74`):
//! - **The aura self path** `:2085-2120` (`buff.type == "Aura"`, the self factor `:2102-2105`);
//! - **The debuff path** `:2219-2285` (`buff.type == "Debuff"`, the DebuffEffect factor `:2274-2278`);
//! - **The curse path** `:2286-2337` (curse table entry construction + the CurseEffect factor);
//! - **Curse priority** `:454-485` (`determineCursePriority`, data table =
//!   `overlay/curse_priority.json`, schema [`CursePriorityDef`]);
//! - **Curse limit + slot assignment** `:2829-2920` (`output.EnemyCurseLimit`
//!   `:2830`, slot filling `:2853-2876`, `ignoreCurseLimit` appending beyond
//!   slots `:2882-2896`, enemy-side application `:2969-2984`);
//! - **ScaleAddList rounding** `Classes/ModStore.lua:45-79` (`ScaleAddMod`,
//!   see [`scale_value`]) + `Modules/Data.lua:413-530`
//!   (`defaultHighPrecision` / `highPrecisionMods`);
//! - **mergeBuff same-name strongest-wins** `Modules/CalcPerform.lua:41-63`.
//!
//! Gating (D5): the whole section is gated on `cfg.mode_buffs` (pobr-build's
//! orchestration entry point always sets this true for the MAIN view,
//! matching vendor's non-CALCS-mode buffMode always being `"EFFECTIVE"`,
//! CalcSetup.lua:583-597; still defaults to false -- every existing caller
//! that doesn't explicitly set it is unaffected value-for-value); the
//! curse/debuff sections are additionally gated on `cfg.mode_effective`, matching vendor.
//!
//! After the C5 switchover (every value across the 18-build display was
//! unchanged), this path is the sole channel for aura -- the orchestration
//! layer's static direct-injection of `aura_buff_modifiers` and the
//! `buff-pass-aura` feature gate have both been removed; the fallback
//! channel would be to revert the switchover/deletion commit.
//!
//! ## Semantic simplification checklist
//!
//! - (a) `skill_db` = `player.mod_db`'s global aggregate (pobr has no
//!   per-skill modlist layering). The gap: an "AuraEffect that only applies
//!   to a specific aura" mod (rare, fix per-build when it comes up).
//! - Party effects share the same strongest-copy and curse-limit selection as local buffs.
//! - (c) `auraCannotAffectSelf` (`:2102`): the granted_effect data column
//!   isn't landed, always treated as false.
//! - (d) The `ExtraAuraEffect` extra mod list (`:2089-2101`) isn't migrated
//!   -- pobr's parse layer doesn't produce this ModName yet, add per the C5
//!   diff report when it comes up.
//! - (e) `highPrecisionMods` (Data.lua:415-530): after deduplication, this
//!   is **data-driven** -- [`scale_value`] delegates directly to
//!   [`crate::HighPrecisionRules::scale_number`], with precision exceptions
//!   looked up via `Env::high_precision` (injected from
//!   `overlay/high_precision_mods.json` by the orchestration layer; not
//!   injected = falls back to no exception table). `Modifier.unscalable`
//!   (ModStore.lua:46-52) is honored recursively across top-level and nested
//!   payloads so exempt modifiers store their unscaled values.
//! - (f) Debuff's `stackVar`/`stackLimit` (`:2221-2230`): the `BuffSpec`
//!   contract (frozen at T0) has no stack field, treated as `stackCount = 1`
//!   (vendor's `skillData.stackCount or 1` default).
//! - (g) Curse priority's source weight: `CurseSourceWeight::Aura` is passed
//!   for aura-delivered curses (Blasphemy); equipment-implicit curse sources
//!   (`CurseSourceWeight::Equipment`) are not modeled and pass `None`.
//! - (h) The `SelfCast<name>` condition (`:2288`), `socketedCursesHexLimit`
//!   (`:2294`/`:2899-2914`), and `CurseBuff`'s buffModList secondary scaling
//!   (`:2318-2330`) are absent -- `CurseBuff` and every other unconsumed kind
//!   take the "inject raw value directly" compatibility path.
//! - (i) The buff name table: curse names are the names the game shows for
//!   the skills (`ActiveSkills.DisplayedName`, `Sniper's Mark`); a name
//!   `curse_base` doesn't have gets base value 0 (matching vendor's
//!   `data.cursePriority[curseName] or 0` fallback semantics).
//! - (j) Curse effect mods (the original "mods always empty" simplification
//!   **has since been implemented**): the orchestration layer's
//!   `buff_skill_specs` maps statset stats to enemy-side modifiers into
//!   `spec.mods` via the statmap curse domain
//!   (`stat_map_engine::map_curse_stat`, mirroring each curse statSet's
//!   `GlobalEffect effectType=Curse` entries in vendor); this path applies
//!   the CurseEffect factor (`:2295-2305`) plus `Condition:Effective`, and
//!   then writes the slotted curse into the enemy db (`:2969-2984`).
//!   **Remaining gap**: the enemy-side ModName allowlist = pobr's existing
//!   consumers (`<Type>Resist` / `Damage` / `SelfCritMultiplier` /
//!   `BuffExpireFaster`; `ElementalResist` expands into equal-value fire/cold/
//!   lightning entries), and names with no consumer
//!   (`TemporalChainsActionSpeed` / `FreezeBuildup` / `ElectrocuteBuildup` /
//!   `IgnoreArmour` / `Dummy`) are recorded as whole-line Unsupported in the
//!   Compare visibility report and not injected; `GlobalEffect` entries
//!   carrying extra gating keys like `effectCond`/`modCond` are likewise skipped from reporting.
//!
//! Attribution: aura/curse/debuff scaled output preserves its original
//! `origin` (never dropped from the trace); a mod with no origin falls back
//! to `(SourceKind::Buff, "aura.<skill_id>" / "curse.<skill_id>" /
//! "buff.<skill_id>")`; the scaling multiplier is recorded in `raw_text`.

use std::collections::{BTreeMap, BTreeSet};

use pobr_data::catalog::curse_priority::CursePriorityDef;
use pobr_data::prelude::*;
use pobr_data::source::SourceKind;

use crate::{HighPrecisionRules, ModDb, ModTag, ModValue, Modifier};

use super::Env;
use super::session::BuffKind;
use super::survivability::{ChargeKind, charge_maximum};

/// Player's inherent curse limit baseline (vendor `CalcSetup.lua:648`'s
/// `NewMod("EnemyCurseLimit","BASE",1,"Base")`; data mirror =
/// `base/base_player_mods.json::enemy_curse_limit`, value-for-value tested
/// in `pobr-gamedata/tests/load_base_player_mods.rs`).
pub const DEFAULT_ENEMY_CURSE_LIMIT: f64 = 1.0;

/// Player's inherent mark limit baseline (vendor `CalcSetup.lua:649`; data mirror = `base_player_mods.json::enemy_mark_limit`).
pub const DEFAULT_ENEMY_MARK_LIMIT: f64 = 1.0;

/// The player's own curse limit: the maximum Power Charges with
/// `CurseLimitIsMaximumPowerCharges`, otherwise the baseline plus the
/// `EnemyCurseLimit` bonuses. Minion and party casters have their own limits.
pub(crate) fn player_curse_limit(db: &ModDb, cfg: &crate::CalcConfig) -> f64 {
    if db.flag(cfg, "CurseLimitIsMaximumPowerCharges") {
        f64::from(charge_maximum(db, cfg, ChargeKind::Power))
    } else {
        DEFAULT_ENEMY_CURSE_LIMIT + db.sum_by_name(ModType::Base, cfg, &["EnemyCurseLimit"])
    }
}

/// The player's own mark limit: the baseline plus the `EnemyMarkLimit` bonuses.
pub(crate) fn player_mark_limit(db: &ModDb, cfg: &crate::CalcConfig) -> f64 {
    DEFAULT_ENEMY_MARK_LIMIT + db.sum_by_name(ModType::Base, cfg, &["EnemyMarkLimit"])
}

/// The ceiling on socket order entering priority (vendor `CalcPerform.lua:465`'s
/// `m_min(k, 8)` -- avoids colliding with the `CurseFromEquipment` weight range).
const SOCKET_INDEX_CAP: u32 = 8;

/// The ModName set aggregated for the aura self factor (vendor
/// `CalcPerform.lua:2103-2104`, INC/MORE share the same name set).
const AURA_SELF_EFFECT_NAMES: [&str; 6] = [
    "AuraEffect",
    "BuffEffect",
    "BuffEffectOnSelf",
    "AuraEffectOnSelf",
    "AuraBuffEffect",
    "SkillAuraEffectOnSelf",
];

/// Curse priority's source weight dimension (vendor
/// `determineCursePriority` `:473-478`: an aura source → `CurseFromAura`, an
/// equipment source → `CurseFromEquipment`). The orchestration layer doesn't
/// model either source, always passing [`Self::None`] (simplification (g));
/// the dimension is kept so table-driven tests can cover it with vendor's numeric samples.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CurseSourceWeight {
    /// Cast by an ordinary gem (vendor `source == ""` and not an aura, weight 0).
    None,
    /// Applied by an aura (the Blasphemy family, always the highest weight tier).
    Aura,
    /// Equipment implicit curse (Ring 2/3 slot weight folds back to Ring 1, `:480-483`).
    Equipment,
}

/// Curse panel output (produced by `buff_pass`, copied back into
/// [`super::OutputTable`]'s `enemy_curse_limit` / `curse_slots` at the end
/// of `perform` via [`Env::curse_pass_output`]; "not extending
/// display_catalog, only OutputTable fields").
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CursePassOutput {
    /// `output.EnemyCurseLimit` (vendor `:2830`).
    pub enemy_curse_limit: f64,
    /// Curse slot occupancy list (order = vendor `curseSlots`'s merge order:
    /// hex slots → mark slots → `ignoreCurseLimit` appended beyond slots, `:2878-2896`).
    pub curse_slots: Vec<String>,
    /// Hexes from the player, eligible for on-death spread.
    pub player_hexes: usize,
}

/// A curse candidate that has passed the gate (pobr's equivalent of vendor `:2290-2298`'s `curse` table entry).
#[derive(Debug, Clone)]
struct CurseEntry {
    owner: usize,
    name: String,
    priority: i64,
    is_mark: bool,
    ignore_curse_limit: bool,
    mods: Vec<Modifier>,
}

fn curse_strength(curse: &CurseEntry) -> f64 {
    curse
        .mods
        .iter()
        .filter_map(|modifier| modifier.value.as_number())
        .map(f64::abs)
        .sum()
}

/// Priority calculation (vendor `determineCursePriority`, CalcPerform.lua:454-485):
/// `base + min(socket_index, 8) × SocketPriorityBase + slot_weight + source_weight`.
///
/// - `slot` has its `" (Swap)"` / `" Swap"` suffix stripped before the table
///   lookup (vendor `:471`'s `slot:gsub(" (Swap)","")`; the parentheses in
///   the Lua pattern are a capture group, so it actually matches the literal
///   `" Swap"` -- both spellings are stripped for compatibility); a failed lookup = 0.
/// - `socket_index` is 1-based (vendor's `ipairs` order, defaults to 1); clamped to `[1, 8]`.
/// - When the source is equipment and the slot weight is Ring 2/Ring 3, it
///   folds back to Ring 1 (`:480-483`, equipment implicit curses don't distinguish rings).
/// - A failed `curse_base` lookup = 0 (vendor `data.cursePriority[curseName] or 0`).
pub fn determine_curse_priority(
    data: &CursePriorityDef,
    curse_name: &str,
    slot: Option<&str>,
    socket_index: u32,
    source: CurseSourceWeight,
) -> i64 {
    let base = data.curse_base.get(curse_name).copied().unwrap_or(0);
    let socket = i64::from(socket_index.clamp(1, SOCKET_INDEX_CAP)) * data.socket_priority_base;
    let slot_key = slot.map_or_default(|s| {
        s.trim_end_matches(" (Swap)")
            .trim_end_matches(" Swap")
            .to_string()
    });
    let mut slot_weight = data.slot_weights.get(&slot_key).copied().unwrap_or(0);
    if source == CurseSourceWeight::Equipment {
        let ring = |name: &str| data.slot_weights.get(name).copied();
        if Some(slot_weight) == ring("Ring 2") || Some(slot_weight) == ring("Ring 3") {
            slot_weight = ring("Ring 1").unwrap_or(slot_weight);
        }
    }
    let source_weight = match source {
        CurseSourceWeight::None => 0,
        CurseSourceWeight::Aura => data.curse_from_aura,
        CurseSourceWeight::Equipment => data.curse_from_equipment,
    };
    base + socket + slot_weight + source_weight
}

/// Applies the high-precision scaling rounding of [`HighPrecisionRules::scale_number`]
/// (`ModStore.lua:69-77`). `rules` = `overlay/high_precision_mods.json`'s
/// data-driven exception table (injected via [`Env::high_precision`]).
pub fn scale_value(
    rules: &HighPrecisionRules,
    name: &str,
    mod_type: ModType,
    value: f64,
    scale: f64,
) -> f64 {
    rules.scale_number(name, mod_type, value, scale)
}

fn scale_buff_value(rules: &HighPrecisionRules, modifier: &mut Modifier, mult: f64) {
    if modifier.unscalable {
        return;
    }
    match &mut modifier.value {
        ModValue::Number(v) => {
            *v = scale_value(rules, modifier.name.as_str(), modifier.mod_type, *v, mult);
        }
        // What a buff grants others (an aura only allies have) is scaled
        // with it, except leaves marked unscalable.
        ModValue::NestedMods(nested) => {
            for inner in nested.iter_mut() {
                scale_buff_value(rules, inner, mult);
            }
        }
        _ => {}
    }
}

/// Applies the effect factor (equivalent to ScaleAddMod) to a buff mod and
/// sorts out its attribution: preserves the original `origin` (never dropped
/// from the trace), falling back to `(SourceKind::Buff, fallback_source_id)`
/// when there's no origin; the scaling multiplier is recorded in `raw_text`.
/// Modifiers marked `unscalable` (top-level or nested) keep their raw values;
/// flags and text pass through unchanged.
fn scale_buff_mod(
    rules: &HighPrecisionRules,
    modifier: &Modifier,
    mult: f64,
    fallback_source_id: &str,
) -> Modifier {
    let mut out = modifier.clone();
    let effective_mult = if out.unscalable { 1.0 } else { mult };
    if effective_mult != 1.0 {
        scale_buff_value(rules, &mut out, effective_mult);
    }
    let scale_note = format!("buff effect ×{effective_mult:.4}");
    match out.origin.as_mut() {
        Some(origin) => {
            if effective_mult != 1.0 && !origin.source_id.id.starts_with("party.") {
                origin.raw_text = Some(match origin.raw_text.take() {
                    Some(text) => format!("{text} ({scale_note})"),
                    None => scale_note,
                });
            }
        }
        None => {
            out.origin = Some(
                ModifierSource::new(SourceId::new(
                    SourceKind::Buff,
                    fallback_source_id.to_string(),
                ))
                .with_raw_text(scale_note),
            );
        }
    }
    out
}

/// mergeBuff's same-name strongest-wins merge (vendor `CalcPerform.lua:41-63`):
/// within the same buff-name bucket, when "the mod's params match"
/// (name/type/flags/keyword_flags/tags) and both are numeric, takes the
/// larger. ExtraAura carries the buff's ally modifiers, which use the same
/// comparison after effect scaling; other LIST payloads remain append-only.
fn tags_match(a: &[ModTag], b: &[ModTag], ignore_banner_planted: bool) -> bool {
    if !ignore_banner_planted {
        return a == b;
    }
    let is_planted = |t: &ModTag| matches!(t, ModTag::Condition { var, negated: false, .. } if var == "BannerPlanted");
    a.iter()
        .filter(|t| !is_planted(t))
        .eq(b.iter().filter(|t| !is_planted(t)))
}

fn merge_buff(dest: &mut Vec<Modifier>, src: Vec<Modifier>) {
    merge_buff_with(dest, src, false);
}

fn merge_buff_with(dest: &mut Vec<Modifier>, src: Vec<Modifier>, ignore_banner_planted: bool) {
    let same_params = |a: &Modifier, b: &Modifier| {
        a.name == b.name
            && a.mod_type == b.mod_type
            && a.flags == b.flags
            && a.keyword_flags == b.keyword_flags
            && tags_match(&a.tags, &b.tags, ignore_banner_planted)
    };
    for mut incoming in src {
        let extra_aura = incoming.mod_type == ModType::List
            && incoming.name.as_str() == "ExtraAura"
            && incoming.value.as_nested_mods().is_some();
        if extra_aura && let ModValue::NestedMods(nested) = &mut incoming.value {
            // Each leaf must retain its own source when differently sourced
            // payloads share one wrapper. Minion forwarding otherwise inherits
            // only the first wrapper's origin after the merge.
            for inner in nested {
                if inner.source.is_none() {
                    inner.source = incoming.source.clone();
                }
                if inner.origin.is_none() {
                    inner.origin = incoming.origin.clone();
                }
            }
        }
        if extra_aura {
            // Keep each source-bearing wrapper for the line ledger. Only its
            // displaced leaves are removed; surviving leaves retain the wrapper's
            // gates and are forwarded exactly once to the minion.
            for existing in dest.iter_mut() {
                if !same_params(existing, &incoming) {
                    continue;
                }
                if let (ModValue::NestedMods(old), ModValue::NestedMods(new)) =
                    (&mut existing.value, &mut incoming.value)
                {
                    old.retain(|leaf| {
                        let Some(index) = new.iter().position(|candidate| {
                            candidate.mod_type != ModType::List && same_params(leaf, candidate)
                        }) else {
                            return true;
                        };
                        if let (Some(old), Some(new)) =
                            (leaf.value.as_number(), new[index].value.as_number())
                            && new > old
                        {
                            return false;
                        }
                        new.remove(index);
                        true
                    });
                }
            }
            dest.retain(|modifier| {
                !(same_params(modifier, &incoming)
                    && modifier.value.as_nested_mods().is_some_and(<[_]>::is_empty))
            });
            if incoming.value.as_nested_mods().is_some_and(<[_]>::is_empty) {
                continue;
            }
        } else if incoming.mod_type != ModType::List
            && let Some(existing) = dest.iter_mut().find(|m| same_params(m, &incoming))
        {
            if let (Some(old), Some(new)) = (existing.value.as_number(), incoming.value.as_number())
            {
                let prefer_more_negative = existing.name.as_str() == "DamageTaken"
                    && existing.mod_type == ModType::More
                    && old < 0.0
                    && new < 0.0;
                let incoming_wins = if prefer_more_negative {
                    new < old
                } else {
                    new > old
                };
                if incoming_wins {
                    *existing = incoming;
                }
            }
            continue;
        }
        dest.push(incoming);
    }
}

/// Inspiring Leader adds resistance to each planted Banner's aura. Keep the
/// strongest copy of each Banner and scale each contributing line separately.
fn record_banner_resistance(
    banners: &mut BTreeMap<String, f64>,
    spec: &super::session::BuffSpec,
    cfg: &crate::CalcConfig,
    effect: f64,
) {
    if (cfg.condition("BannerPlanted") || spec.always_active_banner)
        && cfg.skill_types_contain(SkillTypes::BANNER)
    {
        let strongest = banners.entry(spec.name.clone()).or_default();
        *strongest = strongest.max(effect);
    }
}

fn banner_resistance_mods(
    player: &ModDb,
    cfg: &crate::CalcConfig,
    rules: &HighPrecisionRules,
    banners: BTreeMap<String, f64>,
) -> Vec<Modifier> {
    if banners.is_empty() {
        return Vec::new();
    }
    // Every recorded banner is active (either `BannerPlanted` is enabled or
    // the banner is permanently active via Enduring Legacy), so passive
    // additions gated on `Condition:BannerPlanted` (e.g. Inspiring Leader)
    // apply to each recorded banner.
    let active_cfg;
    let eval_cfg = if cfg.condition("BannerPlanted") {
        cfg
    } else {
        active_cfg = cfg.clone().with_condition("BannerPlanted", true);
        &active_cfg
    };
    let mut mods = Vec::new();
    for (name, effect) in banners {
        let source = format!("aura.{name}");
        for (input_name, output_name) in [
            ("BannerElementalResistance", "ElementalResist"),
            ("BannerLifeRegenPercent", "LifeRegenPercent"),
        ] {
            for grant in player.named(input_name) {
                if grant.mod_type != ModType::Base || !grant.matches(eval_cfg) {
                    continue;
                }
                let Some(value) = grant.effective_number(eval_cfg) else {
                    continue;
                };
                let mut granted = grant.clone();
                granted.name = output_name.into();
                granted.value = ModValue::Number(value);
                granted.tags.clear();
                mods.push(scale_buff_mod(rules, &granted, effect, &source));
            }
        }
    }
    mods
}

pub(super) fn can_share_auras(env: &Env) -> bool {
    ![
        "SelfAurasCannotAffectAllies",
        "SelfAurasOnlyAffectYou",
        "SelfAuraSkillsCannotAffectAllies",
    ]
    .iter()
    .any(|flag| env.player.mod_db.flag(&env.cfg, flag))
}

pub(super) enum PresenceRegeneration {
    MaximumLife,
    MaximumMana,
    BaseLifeRegen,
}

impl PresenceRegeneration {
    /// Resolve the wearer's resource or base regeneration before applying the
    /// recipient's regeneration rate and aura effect.
    pub(super) fn grants(self, env: &Env) -> Vec<Modifier> {
        let player = &env.player.mod_db;
        let cfg = &env.cfg;
        let (input, output) = match self {
            Self::MaximumLife => ("AllyLifeRegenFromMaximumLife", "LifeRegen"),
            Self::MaximumMana => ("AllyManaRegenFromMaximumMana", "ManaRegen"),
            Self::BaseLifeRegen => ("AllyLifeRegenFromBaseLifeRegen", "LifeRegen"),
        };
        let mut basis = None;
        player
            .named(input)
            .filter(|grant| grant.mod_type == ModType::Base && grant.matches(cfg))
            .filter_map(|grant| {
                let percent = grant.effective_number(cfg)?;
                let base = *basis.get_or_insert_with(|| match self {
                    Self::MaximumLife => cfg.stat("Life"),
                    Self::MaximumMana => cfg.stat("Mana"),
                    Self::BaseLifeRegen => {
                        player.sum_by_name(ModType::Base, cfg, &["LifeRegen"])
                            + cfg.stat("Life")
                                * player.sum_by_name(ModType::Base, cfg, &["LifeRegenPercent"])
                                / 100.0
                    }
                });
                let mut regen = grant.clone();
                regen.name = output.into();
                regen.value = ModValue::Number(base * percent / 100.0);
                regen.tags.clear();
                Some(regen)
            })
            .collect()
    }
}

/// Resolve "Rallies for N% of Weapon Damage" (`RallyWeaponDamage`) on the
/// wearer before crossing actors into an ally's Attack damage pass.
pub(super) fn rally_weapon_damage_grants(env: &Env) -> Vec<Modifier> {
    const TYPES: [&str; 5] = ["Physical", "Fire", "Cold", "Lightning", "Chaos"];
    let player = &env.player.mod_db;
    let cfg = &env.cfg;
    let mut out = Vec::new();
    for grant in player
        .named("RallyWeaponDamage")
        .filter(|m| m.mod_type == ModType::Base && m.matches(cfg))
    {
        let Some(percent) = grant.effective_number(cfg) else {
            continue;
        };
        if percent == 0.0 {
            continue;
        }
        let slot = grant
            .origin
            .as_ref()
            .and_then(|o| o.slot.as_deref())
            .unwrap_or("weapon1");
        for kind in TYPES {
            for bound in ["Min", "Max"] {
                let mult_key = format!("Weapon{kind}{bound}On{slot}");
                let base_damage = cfg.multiplier(&mult_key);
                let amount = base_damage * percent / 100.0;
                if amount == 0.0 {
                    continue;
                }
                let stat_name = format!("{kind}Damage{bound}");
                let mut added = grant.clone();
                added.name = stat_name.clone().into();
                added.flags |= pobr_data::prelude::ModFlags::ATTACK;
                added.value = ModValue::Number(amount);
                added.tags.clear();
                if let Some(origin) = &mut added.origin {
                    origin.stat_id = Some(stat_name.into());
                    origin.mod_type = Some(ModType::Base);
                }
                out.push(added);
            }
        }
    }
    out
}

/// The character's auras on one of its minions: an aura affects "you and
/// Allies in your Presence" (Discipline: "Emit an Aura that grants you and
/// Allies in your Presence additional Total Energy Shield"). Each aura's
/// modifiers are scaled by the character's increased and more aura and buff
/// effect, added to the minion's own increased and more effect of buffs and
/// auras on itself, and the aura's magnitude; same-named auras keep the
/// strongest of each modifier. Returns the modifiers and the conditions they
/// set on the minion. Also shares configured Flame Wall projectile damage and
/// imported party buffs. Aura restrictions and scaling only apply to auras.
/// Nothing when buffs are off.
pub(crate) fn auras_on_minion(
    env: &Env,
    minion_db: &ModDb,
    minion_cfg: &crate::CalcConfig,
    in_presence: bool,
) -> (Vec<Modifier>, Vec<String>) {
    let player = &env.player.mod_db;
    if !env.cfg.mode_buffs {
        return (Vec::new(), Vec::new());
    }
    let can_share = can_share_auras(env);
    let effect = ["AuraEffect", "BuffEffect"];
    let on_self = ["BuffEffectOnSelf", "AuraEffectOnSelf"];
    let magnitude = ["Magnitude"];
    let minion_inc = minion_db.sum_by_name(ModType::Inc, minion_cfg, &on_self);
    let minion_more = minion_db.more_by_name(minion_cfg, &on_self);
    let mut buffs: BTreeMap<String, Vec<Modifier>> = BTreeMap::new();
    let mut banners = BTreeMap::new();
    let mut conditions = Vec::new();
    for spec in env
        .buff_skills
        .iter()
        .filter(|spec| spec.kind == BuffKind::Aura && can_share)
    {
        let aura_cfg = env
            .cfg
            .clone()
            .with_skill_types(spec.skill_types.clone())
            .with_keyword_flags(crate::calc::skill_flags::skill_keyword_flags(
                &spec.skill_types,
                &env.cfg.skill_type_table,
            ));
        if aura_cfg.skill_types_contain(SkillTypes::BANNER) && !in_presence {
            continue;
        }
        let inc = player.sum_by_name(ModType::Inc, &aura_cfg, &effect)
            + spec.local_effect_inc
            + minion_inc;
        let more = player.more_by_name(&aura_cfg, &effect)
            * spec.local_effect_more
            * minion_more
            * spec.magnitude;
        let mag_mult = (1.0 + player.sum_by_name(ModType::Inc, &aura_cfg, &magnitude) / 100.0)
            * player.more_by_name(&aura_cfg, &magnitude);
        let mult = (1.0 + inc / 100.0) * more * mag_mult;
        let source_id = format!("aura.{}", spec.skill_id);
        let scaled = spec
            .mods
            .iter()
            .map(|m| scale_buff_mod(&env.high_precision, m, mult, &source_id))
            .collect();
        merge_buff_with(
            buffs.entry(spec.name.clone()).or_default(),
            scaled,
            env.cfg.condition("BannerPlanted"),
        );
        if in_presence {
            record_banner_resistance(&mut banners, spec, &aura_cfg, mult);
        }
        conditions.push(affected_by_condition(&spec.name));
    }
    let mut has_aura = !conditions.is_empty();
    // Flame Wall explicitly adds damage to allied projectiles. The existing
    // passage config selects that snapshot for projectile recipients; neither
    // aura Presence nor a previous cast/weapon swap establishes passage.
    if env.cfg.condition("FlameWallAddedDamage")
        && minion_cfg.flags.intersects(ModFlags::PROJECTILE)
    {
        for spec in env
            .buff_skills
            .iter()
            .filter(|spec| spec.kind == BuffKind::Buff && spec.skill_id == "FlameWallPlayer")
        {
            let buff_cfg = env
                .cfg
                .clone()
                .with_skill_types(spec.skill_types.clone())
                .with_keyword_flags(crate::calc::skill_flags::skill_keyword_flags(
                    &spec.skill_types,
                    &env.cfg.skill_type_table,
                ));
            let effect = ["BuffEffect"];
            let received = ["BuffEffectOnSelf"];
            let inc = player.sum_by_name(ModType::Inc, &buff_cfg, &effect)
                + minion_db.sum_by_name(ModType::Inc, minion_cfg, &received)
                + spec.local_effect_inc;
            let more = player.more_by_name(&buff_cfg, &effect)
                * minion_db.more_by_name(minion_cfg, &received)
                * spec.local_effect_more
                * spec.magnitude;
            let source_id = format!("buff.{}", spec.skill_id);
            let mods = spec
                .mods
                .iter()
                .map(|m| {
                    scale_buff_mod(
                        &env.high_precision,
                        m,
                        (1.0 + inc / 100.0) * more,
                        &source_id,
                    )
                })
                .collect();
            merge_buff(buffs.entry(spec.name.clone()).or_default(), mods);
            conditions.push(affected_by_condition(&spec.name));
        }
    }
    for party in &env.party_buff_skills {
        let spec = &party.spec;
        if !matches!(
            spec.kind,
            BuffKind::Aura | BuffKind::Buff | BuffKind::Warcry | BuffKind::Link
        ) {
            continue;
        }
        has_aura |= spec.kind == BuffKind::Aura;
        let mult =
            received_effect(minion_db, minion_cfg, spec.kind == BuffKind::Aura) * spec.magnitude;
        let mods = spec
            .mods
            .iter()
            .map(|m| scale_buff_mod(&env.high_precision, m, mult, &spec.skill_id))
            .collect();
        merge_buff(buffs.entry(spec.name.clone()).or_default(), mods);
        conditions.push(affected_by_condition(&spec.name));
    }
    if has_aura {
        conditions.push("AffectedByAura".to_string());
    }
    let mods = buffs
        .into_values()
        .flatten()
        .chain(banner_resistance_mods(
            player,
            &env.cfg,
            &env.high_precision,
            banners,
        ))
        .collect();
    (mods, conditions)
}

/// Player-owned Link skills targeting a damageable minion (e.g. Holyflame Link:
/// adds flat Fire attack damage plus a share of the player's finalized maximum
/// Life, and reduces the minion's damage taken). Undamageable and hidden
/// minions cannot be linked.
pub(crate) fn link_buffs_on_minion(
    env: &Env,
    minion: &super::Actor,
    minion_cfg: &crate::CalcConfig,
) -> (Vec<Modifier>, Vec<String>) {
    if !env.cfg.mode_buffs
        || minion.is_undamageable
        || minion.mod_db.flag(minion_cfg, "HiddenMonster")
    {
        return (Vec::new(), Vec::new());
    }
    let player = &env.player.mod_db;
    let effect = ["BuffEffect"];
    let received = ["BuffEffectOnSelf"];
    let minion_inc = minion
        .mod_db
        .sum_by_name(ModType::Inc, minion_cfg, &received);
    let minion_more = minion.mod_db.more_by_name(minion_cfg, &received);
    let mut buffs: BTreeMap<String, Vec<Modifier>> = BTreeMap::new();
    let mut conditions = Vec::new();

    for spec in env
        .buff_skills
        .iter()
        .filter(|spec| spec.kind == BuffKind::Link)
    {
        let buff_cfg = env
            .cfg
            .clone()
            .with_skill_types(spec.skill_types.clone())
            .with_keyword_flags(crate::calc::skill_flags::skill_keyword_flags(
                &spec.skill_types,
                &env.cfg.skill_type_table,
            ));
        let inc = player.sum_by_name(ModType::Inc, &buff_cfg, &effect)
            + minion_inc
            + spec.local_effect_inc;
        let more = player.more_by_name(&buff_cfg, &effect)
            * minion_more
            * spec.local_effect_more
            * spec.magnitude;
        let mult = (1.0 + inc / 100.0) * more;
        let source_id = format!("buff.{}", spec.skill_id);

        let mut fire_min = 0.0;
        let mut fire_max = 0.0;
        let mut life_pct = 0.0;
        let mut taken_more = 0.0;
        let mut fire_min_origin = None;
        let mut fire_max_origin = None;
        let mut taken_origin = None;
        let mut passthrough_mods = Vec::new();

        for m in &spec.mods {
            let value = m.value.as_number().unwrap_or(0.0);
            match m.name.as_str() {
                "HolyflameLinkFireDamageMin" => {
                    fire_min += value;
                    if fire_min_origin.is_none() {
                        fire_min_origin = m.origin.clone();
                    }
                }
                "HolyflameLinkFireDamageMax" => {
                    fire_max += value;
                    if fire_max_origin.is_none() {
                        fire_max_origin = m.origin.clone();
                    }
                }
                "HolyflameLinkFireFromPlayerLifePercent" => {
                    life_pct += value;
                    if fire_min_origin.is_none() {
                        fire_min_origin = m.origin.clone();
                    }
                    if fire_max_origin.is_none() {
                        fire_max_origin = m.origin.clone();
                    }
                }
                "HolyflameLinkMinionDamageTakenMore" => {
                    taken_more += value;
                    if taken_origin.is_none() {
                        taken_origin = m.origin.clone();
                    }
                }
                _ => passthrough_mods.push(m.clone()),
            }
        }

        let life_fire = env.player.output.life * (life_pct / 100.0);
        let mut resolved = Vec::new();
        let mut push_scaled = |mut m: Modifier, origin: Option<ModifierSource>| {
            if let Some(origin) = origin {
                m = m.with_origin(origin);
            }
            resolved.push(scale_buff_mod(&env.high_precision, &m, mult, &source_id));
        };
        if fire_min + life_fire > 0.0 {
            push_scaled(
                Modifier::number("FireDamageMin", ModType::Base, fire_min + life_fire)
                    .with_flags(ModFlags::ATTACK),
                fire_min_origin,
            );
        }
        if fire_max + life_fire > 0.0 {
            push_scaled(
                Modifier::number("FireDamageMax", ModType::Base, fire_max + life_fire)
                    .with_flags(ModFlags::ATTACK),
                fire_max_origin,
            );
        }
        if taken_more != 0.0 {
            push_scaled(
                Modifier::number("DamageTaken", ModType::More, taken_more),
                taken_origin,
            );
        }
        for m in passthrough_mods {
            resolved.push(scale_buff_mod(&env.high_precision, &m, mult, &source_id));
        }
        if !resolved.is_empty() {
            merge_buff(buffs.entry(spec.name.clone()).or_default(), resolved);
            conditions.push(affected_by_condition(&spec.name));
        }
    }

    (buffs.into_values().flatten().collect(), conditions)
}

/// Ensures a mod carries the `Condition:Effective` tag.
fn ensure_effective_tag(modifier: &mut Modifier) {
    let already = modifier.tags.iter().any(|tag| {
        matches!(tag, ModTag::Condition { var, negated: false, actor: None } if var == "Effective")
    });
    if !already {
        modifier.tags.push(ModTag::condition("Effective", false));
    }
}

/// Buff name → `AffectedBy<name with spaces stripped>` condition name (vendor `:2110`'s `buff.name:gsub(" ","")`).
fn affected_by_condition(name: &str) -> String {
    format!("AffectedBy{}", name.replace(' ', ""))
}

/// env_finalize stage 4 implementation body: `Env::buff_skills`'s nine-way dispatch.
///
/// Consumes the Aura / Curse / Debuff kinds; the remaining kinds take the
/// "inject raw value directly" compatibility path (no mod scaling, no
/// condition set). A no-op for the whole section (every value unchanged)
/// when `cfg.mode_buffs == false` (default) or there's no spec.
pub fn buff_pass(env: &mut Env) {
    if !env.cfg.mode_buffs
        || (env.buff_skills.is_empty()
            && env.minion_buff_skills.is_empty()
            && env.party_buff_skills.is_empty())
    {
        return;
    }
    let specs: Vec<_> = env
        .buff_skills
        .iter()
        .map(|spec| (None, None, spec.clone()))
        .chain(
            env.minion_buff_skills
                .iter()
                .map(|(index, spec)| (Some(*index), None, spec.clone())),
        )
        .chain(
            env.party_buff_skills
                .iter()
                .map(|party| (None, Some(party), party.spec.clone())),
        )
        .collect();
    let priority_data = env.curse_priority.clone().unwrap_or_default();
    // Rounding precision rules (the ScaleAddMod primitive's exception table, injected by the orchestration layer; not injected = default).
    let rules = env.high_precision.clone();

    // Collection stage (read-only env)
    // Player-side buffs (aura, etc.) bucketed by buff name (mergeBuff's same-name strongest-wins); BTreeMap keeps a deterministic order.
    let mut player_buffs: BTreeMap<String, Vec<Modifier>> = BTreeMap::new();
    let mut banners = BTreeMap::new();
    // Enemy-side debuffs bucketed by buff name (vendor's `debuffs` table).
    let mut enemy_debuffs: BTreeMap<String, Vec<Modifier>> = BTreeMap::new();
    // The "inject raw value directly" compatibility path for unconsumed kinds.
    let mut passthrough: Vec<Modifier> = Vec::new();
    let mut curses: Vec<CurseEntry> = Vec::new();
    let mut conditions: Vec<String> = Vec::new();

    for (owner, party, spec) in &specs {
        let caster = owner.map_or(&env.player, |index| &env.minions[index]);
        let caster_cfg = match owner {
            Some(_) => super::perform::minion_cfg(env, caster)
                .with_skill_types(spec.skill_types.clone())
                .with_keyword_flags(crate::calc::skill_flags::skill_keyword_flags(
                    &spec.skill_types,
                    &env.cfg.skill_type_table,
                ))
                .with_skill_name(Some(spec.name.to_lowercase())),
            None => env.cfg.clone(),
        };
        match spec.kind {
            BuffKind::Aura => {
                // vendor :2204-2205: the self factor (simplification (a):
                // skill_db = player.mod_db's global aggregate;
                // (b) ally-strongest-wins is always empty;
                // (c) auraCannotAffectSelf is always false).
                // Per-skill cfg: the spec carries the source effect's skill
                // type bits (vendor's skillCfg), so scoped mods (e.g.
                // "Banner Skills have N% increased Aura Magnitudes"'s
                // SkillTypes(Banner) tag) only match the corresponding aura.
                let aura_cfg = env
                    .cfg
                    .clone()
                    .with_skill_types(spec.skill_types.clone())
                    .with_keyword_flags(crate::calc::skill_flags::skill_keyword_flags(
                        &spec.skill_types,
                        &env.cfg.skill_type_table,
                    ));
                let mag_names = ["Magnitude"];
                let mult = if party.is_some() {
                    received_effect(&env.player.mod_db, &aura_cfg, true) * spec.magnitude
                } else if owner.is_some() {
                    let caster_names = ["AuraEffect", "BuffEffect"];
                    let on_self = ["BuffEffectOnSelf", "AuraEffectOnSelf"];
                    let inc = caster
                        .mod_db
                        .sum_by_name(ModType::Inc, &caster_cfg, &caster_names)
                        + spec.local_effect_inc
                        + env
                            .player
                            .mod_db
                            .sum_by_name(ModType::Inc, &env.cfg, &on_self);
                    let more = caster.mod_db.more_by_name(&caster_cfg, &caster_names)
                        * spec.local_effect_more
                        * env.player.mod_db.more_by_name(&env.cfg, &on_self)
                        * spec.magnitude;
                    let mag_mult = (1.0
                        + caster
                            .mod_db
                            .sum_by_name(ModType::Inc, &caster_cfg, &mag_names)
                            / 100.0)
                        * caster.mod_db.more_by_name(&caster_cfg, &mag_names);
                    (1.0 + inc / 100.0) * more * mag_mult
                } else {
                    let inc = env.player.mod_db.sum_by_name(
                        ModType::Inc,
                        &aura_cfg,
                        &AURA_SELF_EFFECT_NAMES,
                    ) + spec.local_effect_inc;
                    let more = env
                        .player
                        .mod_db
                        .more_by_name(&aura_cfg, &AURA_SELF_EFFECT_NAMES)
                        * spec.local_effect_more
                        * spec.magnitude;
                    // `Magnitude` is an independent factor (vendor `:2205`'s
                    // trailing `× calcLib.mod(skillCfg, "Magnitude")` -- kept in
                    // its own bucket separate from the AuraEffect name set, each
                    // forming `(1+Σinc/100)×Πmore` and then **multiplied
                    // together**, not summed into the same bucket. E.g. the mod
                    // "Aura Skills have N% increased Magnitudes" → Magnitude INC + a SkillTypes(Aura) tag).
                    let mag_mult = (1.0
                        + env
                            .player
                            .mod_db
                            .sum_by_name(ModType::Inc, &aura_cfg, &mag_names)
                            / 100.0)
                        * env.player.mod_db.more_by_name(&aura_cfg, &mag_names);
                    (1.0 + inc / 100.0) * more * mag_mult
                };
                // vendor :2107-2110: sets the conditions.
                conditions.push("AffectedByAura".to_string());
                conditions.push(affected_by_condition(&spec.name));
                let source_id = format!("aura.{}", spec.skill_id);
                let scaled = spec
                    .mods
                    .iter()
                    .map(|m| scale_buff_mod(&rules, m, mult, &source_id))
                    .collect();
                merge_buff_with(
                    player_buffs.entry(spec.name.clone()).or_default(),
                    scaled,
                    env.cfg.condition("BannerPlanted"),
                );
                if owner.is_none() && party.is_none() {
                    record_banner_resistance(&mut banners, spec, &aura_cfg, mult);
                }
            }
            BuffKind::Buff | BuffKind::Warcry | BuffKind::Link
                if party.is_some() || spec.kind == BuffKind::Buff =>
            {
                // vendor :1949-1962: a player self-buff (e.g. the Precision
                // family of supports) enters the player db through the
                // BuffEffect factor, plus an AffectedBy condition.
                // Simplification (same semantics as Aura's (a)): modStore =
                // player.mod_db's global aggregate;
                // `skillModList:Sum(INC, <name>Effect)` (`:1957`'s dedicated
                // per-buff-name factor, e.g. `PrecisionIIEffect`) has no
                // corresponding ModName produced by pobr's parse layer, not implemented;
                // `applyNotPlayer` / the totem gate (`:1950-1953`) isn't
                // modeled, always treated as applying to the player.
                let inc_names = ["BuffEffect", "BuffEffectOnSelf", "BuffEffectOnPlayer"];
                let more_names = ["BuffEffect", "BuffEffectOnSelf"];
                // The skill's own and its supports' increase of its buff
                // (Sacrificial Offering's "Supported Offering Skills have
                // 30% increased Buff effect") adds to the character's. The
                // buff of a skill's Remnants (Into the Breach's Flames of
                // Chayula) has what raises the Remnants the character
                // creates too ("Remnants you create have 15% increased
                // effect").
                // "increased Warcry Effect" is a Buff effect of warcries:
                // the buff's own skill says which keywords it has.
                let buff_cfg = env
                    .cfg
                    .clone()
                    .with_skill_types(spec.skill_types.clone())
                    .with_keyword_flags(crate::calc::skill_flags::skill_keyword_flags(
                        &spec.skill_types,
                        &env.cfg.skill_type_table,
                    ));
                let mut inc = env
                    .player
                    .mod_db
                    .sum_by_name(ModType::Inc, &buff_cfg, &inc_names)
                    + spec.local_effect_inc;
                let mut more = env.player.mod_db.more_by_name(&buff_cfg, &more_names)
                    * spec.magnitude
                    * spec.local_effect_more;
                // The persistent Mana Remnants buff is not a pickup effect.
                if spec.skill_id != "ManaRemnantsPlayer"
                    && env
                        .cfg
                        .skill_type_table
                        .contains(&spec.skill_types, SkillTypes::GENERATES_REMNANTS)
                {
                    let names = ["RemnantEffect"];
                    inc += env
                        .player
                        .mod_db
                        .sum_by_name(ModType::Inc, &env.cfg, &names);
                    more *= env.player.mod_db.more_by_name(&env.cfg, &names);
                }
                let mult = if party.is_some() {
                    received_effect(&env.player.mod_db, &buff_cfg, false) * spec.magnitude
                } else {
                    (1.0 + inc / 100.0) * more
                };
                // vendor :1955: `modDB.conditions["AffectedBy"..buff.name] = true`.
                conditions.push(affected_by_condition(&spec.name));
                let source_id = format!("buff.{}", spec.skill_id);
                let scaled = spec
                    .mods
                    .iter()
                    .map(|m| scale_buff_mod(&rules, m, mult, &source_id))
                    .collect();
                merge_buff(player_buffs.entry(spec.name.clone()).or_default(), scaled);
            }
            BuffKind::CurseBuff if spec.is_mark => {
                // Freezing/Voltaic Mark grant a self buff when the mark activates.
                // The existing active-buff assumption is unchanged; Mark Effect
                // scales the mark skill's numerical benefit, not its trigger rate.
                let names = ["MarkEffect"];
                let mult = (1.0
                    + caster.mod_db.sum_by_name(ModType::Inc, &caster_cfg, &names) / 100.0)
                    * caster.mod_db.more_by_name(&caster_cfg, &names);
                let source_id = format!("buff.{}", spec.skill_id);
                let scaled = spec
                    .mods
                    .iter()
                    .map(|modifier| scale_buff_mod(&rules, modifier, mult, &source_id))
                    .collect();
                merge_buff(player_buffs.entry(spec.name.clone()).or_default(), scaled);
            }
            BuffKind::Curse => {
                let is_aura = env
                    .cfg
                    .skill_type_table
                    .contains(&spec.skill_types, SkillTypes::AURA);
                if party.is_none()
                    && is_aura
                    && caster.mod_db.flag(&caster_cfg, "SelfAurasOnlyAffectYou")
                {
                    continue;
                }
                let mut curse_cfg = caster_cfg
                    .clone()
                    .with_skill_types(spec.skill_types.clone())
                    .with_keyword_flags(crate::calc::skill_flags::skill_keyword_flags(
                        &spec.skill_types,
                        &env.cfg.skill_type_table,
                    ));
                // Curse gate: effective mode required for hexes unless Hexproof is ignored; Marks always apply.
                let hexproof = env.enemy.mod_db.flag(&env.cfg, "Hexproof");
                let ignores_hexproof = (party.is_none()
                    && caster.mod_db.flag(&curse_cfg, "CursesIgnoreHexproof"))
                    || spec.ignore_curse_limit;
                if !((env.cfg.mode_effective && (!hexproof || ignores_hexproof)) || spec.is_mark) {
                    continue;
                }
                if party.is_none() {
                    let duration = super::skill_mechanics::curse_duration_state(
                        &caster.mod_db,
                        &env.enemy.mod_db,
                        &curse_cfg,
                    );
                    if duration == super::skill_mechanics::CurseDurationState::Expired {
                        continue;
                    }
                    duration.apply(&mut curse_cfg);
                }
                let curse_effect: &[&str] = if spec.is_mark {
                    &["CurseEffect", "MarkEffect"]
                } else {
                    &["CurseEffect"]
                };
                let curse_effect_on_self = ["CurseEffectOnSelf"];
                let mut inc = caster
                    .mod_db
                    .sum_by_name(ModType::Inc, &curse_cfg, curse_effect)
                    + spec.local_effect_inc
                    + env
                        .enemy
                        .mod_db
                        .sum_by_name(ModType::Inc, &env.cfg, &curse_effect_on_self);
                if is_aura {
                    // Aura-delivered curses (e.g. Blasphemy) also benefit from AuraEffect INC.
                    inc += caster
                        .mod_db
                        .sum_by_name(ModType::Inc, &curse_cfg, &["AuraEffect"]);
                }
                let mag_names = ["Magnitude"];
                let mag_mult = (1.0
                    + caster
                        .mod_db
                        .sum_by_name(ModType::Inc, &curse_cfg, &mag_names)
                        / 100.0)
                    * caster.mod_db.more_by_name(&curse_cfg, &mag_names);
                let mut more = caster.mod_db.more_by_name(&curse_cfg, curse_effect)
                    * spec.local_effect_more
                    * mag_mult
                    * spec.magnitude;
                if !spec.is_mark {
                    more *= env
                        .enemy
                        .mod_db
                        .more_by_name(&env.cfg, &curse_effect_on_self);
                }
                let mult = if party.is_some() {
                    let inc =
                        env.enemy
                            .mod_db
                            .sum_by_name(ModType::Inc, &env.cfg, &curse_effect_on_self);
                    let more = if spec.is_mark {
                        1.0
                    } else {
                        env.enemy
                            .mod_db
                            .more_by_name(&env.cfg, &curse_effect_on_self)
                    };
                    (1.0 + inc / 100.0) * more * spec.magnitude
                } else {
                    (1.0 + inc / 100.0) * more
                };
                if dbg_env!("POBR_DBG_CURSE").is_some() {
                    eprintln!(
                        "[POBR_CURSE] entry name={} is_aura={is_aura} inc={inc:.2} (local_inc={:.2}) more={more:.4} (local_more={:.4} magnitude={:.4}) mult={mult:.4} mods={:?}",
                        spec.name,
                        spec.local_effect_inc,
                        spec.local_effect_more,
                        spec.magnitude,
                        spec.mods
                            .iter()
                            .map(|m| (&m.name, &m.value))
                            .collect::<Vec<_>>(),
                    );
                }
                let source_id = format!("curse.{}", spec.skill_id);
                let mods = spec
                    .mods
                    .iter()
                    .map(|m| {
                        let mut scaled = scale_buff_mod(&rules, m, mult, &source_id);
                        // Enemy-side writes are gated on Condition:Effective (matching the existing enemy-side semantics).
                        ensure_effective_tag(&mut scaled);
                        scaled
                    })
                    .collect();
                let ignore_curse_limit = ((party.is_none()
                    && caster.mod_db.flag(&curse_cfg, "CursesIgnoreCurseLimit"))
                    || spec.ignore_curse_limit)
                    && !spec.is_mark;
                curses.push(CurseEntry {
                    owner: party.map_or_else(
                        || owner.map_or_default(|index| index + 1),
                        |p| 1 + env.minions.len() + p.member,
                    ),
                    name: spec.name.clone(),
                    priority: determine_curse_priority(
                        &priority_data,
                        &spec.name,
                        spec.slot.as_deref(),
                        spec.socket_index,
                        if is_aura {
                            CurseSourceWeight::Aura
                        } else {
                            CurseSourceWeight::None
                        },
                    ),
                    is_mark: spec.is_mark,
                    ignore_curse_limit,
                    mods,
                });
            }
            BuffKind::Debuff => {
                // vendor :2219-2285 (the Debuff branch): gated on
                // mode_effective + the DebuffEffect factor; stackCount = 1 (simplification (f)).
                if !env.cfg.mode_effective {
                    continue;
                }
                let mult = if party.is_some() {
                    spec.magnitude
                } else {
                    let debuff_cfg = caster_cfg
                        .clone()
                        .with_skill_types(spec.skill_types.clone())
                        .with_keyword_flags(crate::calc::skill_flags::skill_keyword_flags(
                            &spec.skill_types,
                            &env.cfg.skill_type_table,
                        ));
                    let names = ["DebuffEffect"];
                    let inc = caster.mod_db.sum_by_name(ModType::Inc, &debuff_cfg, &names)
                        + spec.local_effect_inc;
                    let more = caster.mod_db.more_by_name(&debuff_cfg, &names)
                        * spec.local_effect_more
                        * spec.magnitude;
                    (1.0 + inc / 100.0) * more
                };
                conditions.push(affected_by_condition(&spec.name));
                let source_id = format!("buff.{}", spec.skill_id);
                let scaled = spec
                    .mods
                    .iter()
                    .map(|m| scale_buff_mod(&rules, m, mult, &source_id))
                    .collect();
                merge_buff(enemy_debuffs.entry(spec.name.clone()).or_default(), scaled);
            }
            // Player-owned Link skills apply to linked minions/allies, never to the player.
            BuffKind::Link if party.is_none() => {}
            // Every other kind (Guard/Warcry/AuraDebuff/CurseBuff):
            // takes the framework's "inject raw value directly"
            // compatibility path (no scaling, no condition set; the
            // orchestration layer doesn't currently construct these kinds,
            // so behavior matches the current state).
            _ => {
                let source_id = format!("buff.{}", spec.skill_id);
                passthrough.extend(
                    spec.mods
                        .iter()
                        .map(|m| scale_buff_mod(&rules, m, 1.0, &source_id)),
                );
            }
        }
    }

    // Curse limit + slot assignment (vendor :2829-2896)
    // limit: override(CurseLimitIsMaximumPowerCharges → PowerChargesMax) else
    // baseline 1 (CalcSetup.lua:648, mirrored in base_player_mods.json) + Σ BASE.
    let mut curse_limit = player_curse_limit(&env.player.mod_db, &env.cfg);
    let mut mark_limit = player_mark_limit(&env.player.mod_db, &env.cfg);

    if !env.minion_buff_skills.is_empty() || !env.party_buff_skills.is_empty() {
        // Every caster has its own limit. A monster's EnemyCurseLimit is
        // its total (Ribrattle's definition is 3), not a bonus to the player.
        let mut limits = BTreeMap::from([(0, (curse_limit, mark_limit))]);
        for curse in &curses {
            if curse.owner == 0 {
                continue;
            }
            if curse.owner > env.minions.len() {
                if let Some(party) = env
                    .party_buff_skills
                    .iter()
                    .find(|p| p.member + 1 + env.minions.len() == curse.owner)
                {
                    limits.insert(curse.owner, (party.curse_limit, 1.0));
                    curse_limit = curse_limit.max(party.curse_limit);
                }
                continue;
            }
            let actor = &env.minions[curse.owner - 1];
            let cfg = super::perform::minion_cfg(env, actor);
            let limit = actor
                .mod_db
                .sum_by_name(ModType::Base, &cfg, &["EnemyCurseLimit"])
                .max(1.0);
            let marks = actor
                .mod_db
                .sum_by_name(ModType::Base, &cfg, &["EnemyMarkLimit"])
                .max(1.0);
            limits.insert(curse.owner, (limit, marks));
            curse_limit = curse_limit.max(limit);
            mark_limit = mark_limit.max(marks);
        }
        // Select each caster's strongest copy of a named curse, then its
        // highest-priority distinct curses up to that caster's limit.
        let mut selected = Vec::new();
        for (owner, (hexes, marks)) in limits {
            let mut own: Vec<CurseEntry> = Vec::new();
            for curse in curses.iter().filter(|curse| curse.owner == owner) {
                match own.iter_mut().find(|other| other.name == curse.name) {
                    Some(other) if curse_strength(curse) > curse_strength(other) => {
                        *other = curse.clone()
                    }
                    Some(_) => {}
                    None => own.push(curse.clone()),
                }
            }
            own.sort_by_key(|curse| std::cmp::Reverse(curse.priority));
            let mut count = [0usize; 2];
            for curse in own {
                let kind = usize::from(curse.is_mark);
                let limit = if curse.is_mark { marks } else { hexes };
                if curse.ignore_curse_limit || count[kind] < limit.max(0.0) as usize {
                    if !curse.ignore_curse_limit {
                        count[kind] += 1;
                    }
                    selected.push(curse);
                }
            }
        }
        // Compare fully scaled copies: the minion and player do not share
        // CurseEffect bonuses. The same curse never stacks across owners.
        curses.clear();
        for curse in selected {
            match curses.iter_mut().find(|other| other.name == curse.name) {
                Some(other) if curse_strength(&curse) > curse_strength(other) => *other = curse,
                Some(_) => {}
                None => curses.push(curse),
            }
        }
    }

    // Slot filling (vendor :2845-2876): curse/mark slots are **separate**;
    // same-name higher priority replaces, lower is skipped; a different name
    // replaces "the last lower-priority slot found while scanning" (a literal mirror of vendor's loop semantics).
    let mut curse_slots: Vec<Option<CurseEntry>> = vec![None; curse_limit.max(0.0) as usize];
    let mut mark_slots: Vec<Option<CurseEntry>> = vec![None; mark_limit.max(0.0) as usize];
    for curse in curses.iter().filter(|c| !c.ignore_curse_limit) {
        let slots = if curse.is_mark {
            &mut mark_slots
        } else {
            &mut curse_slots
        };
        let mut target: Option<usize> = None;
        for (i, slot) in slots.iter().enumerate() {
            match slot {
                None => {
                    target = Some(i);
                    break;
                }
                Some(existing) if existing.name == curse.name => {
                    target = (existing.priority < curse.priority).then_some(i);
                    break;
                }
                Some(existing) => {
                    if existing.priority < curse.priority {
                        target = Some(i);
                    }
                }
            }
        }
        if let Some(i) = target {
            slots[i] = Some(curse.clone());
        }
    }
    // Merge (vendor `:2879`'s `tableConcat(curseSlots, markSlots)`).
    let mut occupied: Vec<CurseEntry> = curse_slots
        .into_iter()
        .chain(mark_slots)
        .flatten()
        .collect();
    // Appended beyond the slots for `ignoreCurseLimit` (vendor :2882-2896: same-name higher replaces, else skipped; a different name is appended).
    for curse in curses.iter().filter(|c| c.ignore_curse_limit) {
        match occupied.iter_mut().find(|c| c.name == curse.name) {
            Some(existing) => {
                if existing.priority < curse.priority {
                    *existing = curse.clone();
                }
            }
            None => occupied.push(curse.clone()),
        }
    }

    // Write stage (only writes player/enemy mod_db + cfg.conditions/multipliers + the output bridge)
    let banner_resistances = banner_resistance_mods(&env.player.mod_db, &env.cfg, &rules, banners);
    env.player.mod_db.add_list(banner_resistances);
    let buff_on_self = player_buffs.len() as f64;
    for (_, mods) in player_buffs {
        env.player.mod_db.add_list(mods);
    }
    if buff_on_self > 0.0 {
        // vendor :2949-2951: each effective buff counts toward multipliers["BuffOnSelf"].
        *env.cfg
            .multipliers
            .entry("BuffOnSelf".to_string())
            .or_insert(0.0) += buff_on_self;
    }
    env.player.mod_db.add_list(passthrough);
    for (_, mods) in enemy_debuffs {
        env.enemy.mod_db.add_list(mods);
    }
    // Curse slot application (vendor :2969-2984): enemy-side conditions + modList injection + the CurseOnEnemy multiplier.
    env.cfg
        .multipliers
        .insert("CurseOnEnemy".to_string(), occupied.len() as f64);
    if dbg_env!("POBR_DBG_CURSE").is_some() {
        eprintln!(
            "[POBR_CURSE] occupied={} limit={curse_limit} names={:?}",
            occupied.len(),
            occupied.iter().map(|s| s.name.clone()).collect::<Vec<_>>()
        );
    }
    let player_hexes = occupied
        .iter()
        .filter(|slot| slot.owner == 0 && !slot.is_mark)
        .count();
    let mut slot_names = Vec::with_capacity(occupied.len());
    for slot in occupied {
        conditions.push("EnemyCursed".to_string());
        if slot.is_mark {
            conditions.push("EnemyMarked".to_string());
        }
        env.enemy.mod_db.add_list(slot.mods);
        slot_names.push(slot.name);
    }
    for condition in conditions {
        env.cfg.conditions.insert(condition, true);
    }
    env.curse_pass_output = Some(CursePassOutput {
        enemy_curse_limit: curse_limit,
        curse_slots: slot_names,
        player_hexes,
    });
}

/// Party exports carry the caster's factor; only the recipient's modifiers apply here.
fn received_effect(db: &ModDb, cfg: &crate::CalcConfig, aura: bool) -> f64 {
    let names: &[&str] = if aura {
        &["BuffEffectOnSelf", "AuraEffectOnSelf"]
    } else {
        &["BuffEffectOnSelf"]
    };
    (1.0 + db.sum_by_name(ModType::Inc, cfg, names) / 100.0) * db.more_by_name(cfg, names)
}

pub(super) fn party_exports(env: &Env) -> (Vec<super::session::BuffSpec>, BTreeSet<String>) {
    let mut result = Vec::new();
    let mut expired_curses = BTreeSet::new();
    let can_share = can_share_auras(env);
    for spec in &env.buff_skills {
        if !matches!(spec.kind, BuffKind::Aura | BuffKind::Curse) {
            continue;
        }
        let is_curse_aura = spec.kind == BuffKind::Curse
            && env
                .cfg
                .skill_type_table
                .contains(&spec.skill_types, SkillTypes::AURA);
        if spec.kind == BuffKind::Aura && !can_share {
            continue;
        }
        if is_curse_aura && env.player.mod_db.flag(&env.cfg, "SelfAurasOnlyAffectYou") {
            continue;
        }
        let mut cfg = env
            .cfg
            .clone()
            .with_skill_types(spec.skill_types.clone())
            .with_keyword_flags(crate::calc::skill_flags::skill_keyword_flags(
                &spec.skill_types,
                &env.cfg.skill_type_table,
            ));
        if spec.kind == BuffKind::Curse {
            // The outgoing curse reflects the caster's stated enemy state,
            // even when the session was built for the character panel.
            let duration = super::skill_mechanics::curse_duration_state(
                &env.player.mod_db,
                &env.enemy.mod_db,
                &cfg.clone().with_mode_effective(true),
            );
            if duration == super::skill_mechanics::CurseDurationState::Expired {
                expired_curses.insert(spec.name.clone());
                continue;
            }
            duration.apply(&mut cfg);
        }
        let names: &[&str] = if spec.kind == BuffKind::Aura {
            &["AuraEffect", "BuffEffect"]
        } else if spec.is_mark {
            &["CurseEffect", "MarkEffect"]
        } else {
            &["CurseEffect"]
        };
        let mut exported = spec.clone();
        let mut inc =
            env.player.mod_db.sum_by_name(ModType::Inc, &cfg, names) + spec.local_effect_inc;
        if is_curse_aura {
            inc += env
                .player
                .mod_db
                .sum_by_name(ModType::Inc, &cfg, &["AuraEffect"]);
        }
        exported.magnitude *= (1.0 + inc / 100.0)
            * env.player.mod_db.more_by_name(&cfg, names)
            * spec.local_effect_more;
        let mag_names = ["Magnitude"];
        exported.magnitude *= (1.0
            + env
                .player
                .mod_db
                .sum_by_name(ModType::Inc, &cfg, &mag_names)
                / 100.0)
            * env.player.mod_db.more_by_name(&cfg, &mag_names);
        exported.local_effect_inc = 0.0;
        exported.local_effect_more = 1.0;
        result.push(exported);
    }
    if env.cfg.mode_buffs && can_share {
        for (name, id, mods) in [
            (
                "The Fallen Formation",
                "presence.fallen_formation",
                PresenceRegeneration::MaximumLife
                    .grants(env)
                    .into_iter()
                    .chain(PresenceRegeneration::MaximumMana.grants(env))
                    .collect(),
            ),
            (
                "Guiding Palm",
                "presence.guiding_palm",
                PresenceRegeneration::BaseLifeRegen.grants(env),
            ),
            (
                "Rally Aura",
                "presence.rally_weapon_damage",
                rally_weapon_damage_grants(env),
            ),
        ] {
            if mods.is_empty() {
                continue;
            }
            result.push(super::session::BuffSpec {
                name: name.into(),
                kind: BuffKind::Aura,
                skill_id: id.into(),
                mods,
                magnitude: 1.0,
                slot: None,
                socket_index: 0,
                is_mark: false,
                ignore_curse_limit: false,
                always_active_banner: false,
                local_effect_inc: 0.0,
                local_effect_more: 1.0,
                skill_types: SkillTypes::NONE,
            });
        }
    }
    for spec in &result {
        if spec.kind == BuffKind::Curse {
            expired_curses.remove(&spec.name);
        }
    }
    (result, expired_curses)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::CalcConfig;
    use crate::calc::{Actor, ActorBaseStats, BuffSpec};

    /// A numeric mirror of vendor `Modules/Data.lua:274`'s `data.cursePriority`
    /// (value-for-value matching `overlay/curse_priority.json`; pobr-core is zero-I/O, so the test builds this inline).
    fn vendor_priority_data() -> CursePriorityDef {
        CursePriorityDef {
            curse_base: BTreeMap::from(
                [
                    ("Temporal Chains", 1),
                    ("Enfeeble", 2),
                    ("Vulnerability", 3),
                    ("Elemental Weakness", 4),
                    ("Flammability", 5),
                    ("Frostbite", 6),
                    ("Conductivity", 7),
                    ("Despair", 8),
                    ("Punishment", 9),
                    ("Warlord's Mark", 10),
                    ("Assassin's Mark", 11),
                    ("Sniper's Mark", 12),
                    ("Poacher's Mark", 13),
                ]
                .map(|(k, v)| (k.to_string(), v)),
            ),
            socket_priority_base: 100,
            slot_weights: BTreeMap::from(
                [
                    ("Weapon 1", 1000),
                    ("Amulet", 2000),
                    ("Helmet", 3000),
                    ("Weapon 2", 4000),
                    ("Body Armour", 5000),
                    ("Gloves", 6000),
                    ("Boots", 7000),
                    ("Ring 1", 8000),
                    ("Ring 2", 9000),
                    ("Ring 3", 10000),
                ]
                .map(|(k, v)| (k.to_string(), v)),
            ),
            curse_from_equipment: 11000,
            curse_from_aura: 20000,
        }
    }

    fn buffed_env() -> Env {
        let mut env = Env::new(Actor::new(1, ActorBaseStats::default()));
        env.cfg = CalcConfig::attack()
            .with_mode_buffs(true)
            .with_mode_effective(true);
        env.curse_priority = Some(vendor_priority_data());
        env
    }

    fn curse_spec(
        name: &str,
        slot: &str,
        socket_index: u32,
        taken_inc: f64,
        is_mark: bool,
        ignore_curse_limit: bool,
    ) -> BuffSpec {
        BuffSpec {
            name: name.to_string(),
            kind: BuffKind::Curse,
            skill_id: format!("{}Player", name.replace([' ', '\''], "")),
            mods: vec![Modifier::number("DamageTaken", ModType::Inc, taken_inc)],
            magnitude: 1.0,
            slot: Some(slot.to_string()),
            socket_index,
            is_mark,
            ignore_curse_limit,
            always_active_banner: false,
            local_effect_inc: 0.0,
            local_effect_more: 1.0,
            skill_types: pobr_data::skill::SkillTypes::NONE,
        }
    }

    #[test]
    fn minion_curses_use_their_caster_and_do_not_borrow_another_casters_slots() {
        let mut env = buffed_env();
        env.player
            .mod_db
            .add_mod(Modifier::number("CurseEffect", ModType::Inc, 100.0));
        let mut minion = Actor::new(80, ActorBaseStats::default());
        minion
            .mod_db
            .add_mod(Modifier::number("CurseEffect", ModType::Inc, 50.0));
        minion
            .mod_db
            .add_mod(Modifier::number("EnemyCurseLimit", ModType::Base, 3.0));
        env.minions.push(minion);
        env.buff_skills
            .push(curse_spec("Despair", "", 1, 10.0, false, false));
        env.buff_skills
            .push(curse_spec("Vulnerability", "", 1, 50.0, false, false));
        env.minion_buff_skills
            .push((0, curse_spec("Despair", "", 1, 20.0, false, false)));
        env.minion_buff_skills
            .push((0, curse_spec("Enfeeble", "", 1, 5.0, false, false)));
        buff_pass(&mut env);
        let output = env.curse_pass_output.as_ref().unwrap();
        assert_eq!(output.enemy_curse_limit, 3.0);
        assert_eq!(output.curse_slots.len(), 2);
        assert!(
            !output
                .curse_slots
                .iter()
                .any(|name| name == "Vulnerability")
        );
        // Player Despair is 20; minion Despair is 30, plus Enfeeble 7
        // (the normal buff rounding rule). A limit of three on the minion
        // does not let the player apply its second curse.
        assert_eq!(
            env.enemy
                .mod_db
                .sum_by_name(ModType::Inc, &env.cfg, &["DamageTaken"]),
            37.0
        );
    }

    fn aura_spec(name: &str, es: f64) -> BuffSpec {
        BuffSpec {
            name: name.to_string(),
            kind: BuffKind::Aura,
            skill_id: format!("{}Player", name.replace(' ', "")),
            mods: vec![Modifier::number("EnergyShield", ModType::Base, es)],
            magnitude: 1.0,
            slot: Some("Body Armour".to_string()),
            socket_index: 1,
            is_mark: false,
            ignore_curse_limit: false,
            always_active_banner: false,
            local_effect_inc: 0.0,
            local_effect_more: 1.0,
            skill_types: pobr_data::skill::SkillTypes::NONE,
        }
    }

    // ScaleAddMod rounding semantics (vendor ModStore.lua:45-79, reused via the T1 primitive)

    /// Builds a rule table matching `overlay/high_precision_mods.json`'s
    /// relevant entries value-for-value (an excerpt of Data.lua:415-530: only the names this test touches).
    fn vendor_precision_rules() -> HighPrecisionRules {
        use pobr_data::catalog::high_precision_mods::HighPrecisionModsDef;
        let entry = |ty: &str, p: u32| BTreeMap::from([(ty.to_string(), p)]);
        HighPrecisionRules::from_def(HighPrecisionModsDef {
            default_high_precision: 1,
            more_default_round_decimals: 2,
            mods: BTreeMap::from([
                ("CriticalStrikeChance".to_string(), entry("BASE", 2)),
                ("LifeRegen".to_string(), entry("BASE", 1)),
                ("LifeRegenPercent".to_string(), entry("BASE", 2)),
                ("PhysicalDamageLifeLeech".to_string(), entry("BASE", 2)),
                ("SupportManaMultiplier".to_string(), entry("MORE", 4)),
            ]),
        })
    }

    /// Integer raw values take `m_modf(round(x, 2))` (truncated toward
    /// zero); high-precision entries take floor truncation. Expected values
    /// match the pre-deduplication hardcoded mirror table value-for-value (a migration invariant anchor).
    #[test]
    fn scale_value_matches_vendor_rounding() {
        let rules = vendor_precision_rules();
        // scale == 1 → returns the raw value directly (including non-integers, :54).
        assert_eq!(
            scale_value(&rules, "EnergyShield", ModType::Base, 1.5, 1.0),
            1.5
        );
        // Integer raw value: 100 × 1.2 = 120 (exact); 33 × 1.1 = 36.3 → round(…,2) → trunc 36.
        assert_eq!(
            scale_value(&rules, "EnergyShield", ModType::Base, 100.0, 1.2),
            120.0
        );
        assert_eq!(scale_value(&rules, "Damage", ModType::Inc, 33.0, 1.1), 36.0);
        // Negative values truncate toward zero (m_modf semantics): -33 × 1.1 = -36.3 → -36.
        assert_eq!(
            scale_value(&rules, "ActionSpeed", ModType::Inc, -33.0, 1.1),
            -36.0
        );
        // Non-integer raw value → defaultHighPrecision = 1 (Data.lua:413): 1.5 × 1.3 = 1.95 → 1.9.
        assert_eq!(scale_value(&rules, "Damage", ModType::Inc, 1.5, 1.3), 1.9);
        // Critical Hit Chance BASE → precision 2: 5 × 1.234 = 6.17.
        assert_eq!(
            scale_value(&rules, "CriticalStrikeChance", ModType::Base, 5.0, 1.234),
            6.17
        );
        // LifeRegen BASE → precision 1: 7 × 1.15 = 8.05 → 8.0 (floor truncation).
        assert_eq!(
            scale_value(&rules, "LifeRegen", ModType::Base, 7.0, 1.15),
            8.0
        );
        // LifeRegenPercent BASE → precision 2.
        assert_eq!(
            scale_value(&rules, "LifeRegenPercent", ModType::Base, 1.0, 1.155),
            1.15
        );
        // The Damage*Leech family BASE → precision 2 (Data.lua:460-523).
        assert_eq!(
            scale_value(&rules, "PhysicalDamageLifeLeech", ModType::Base, 2.0, 1.333),
            2.66
        );
        // MORE SupportManaMultiplier → precision 4 (Data.lua:524-526).
        assert_eq!(
            scale_value(
                &rules,
                "SupportManaMultiplier",
                ModType::More,
                130.0,
                1.11111
            ),
            144.4443
        );
    }

    /// Without injected rules (`HighPrecisionRules::default`, no exception
    /// table): the default branch and non-integer raw value fallback are
    /// unchanged; exception entries fall back to the default `round(·,2)` truncation.
    #[test]
    fn scale_value_default_rules_fallback() {
        let rules = HighPrecisionRules::default();
        // Default branch: integer raw value round-trunc.
        assert_eq!(scale_value(&rules, "Damage", ModType::Inc, 33.0, 1.1), 36.0);
        // Non-integer raw values still take default_high_precision = 1 (independent of the exception table).
        assert_eq!(scale_value(&rules, "Damage", ModType::Inc, 1.5, 1.3), 1.9);
        // No exception table → Critical Hit Chance's integer raw value falls to the default branch (5 × 1.234 = 6.17 → trunc 6).
        assert_eq!(
            scale_value(&rules, "CriticalStrikeChance", ModType::Base, 5.0, 1.234),
            6.0
        );
    }

    // Curse priority (vendor determineCursePriority :454-485, table-driven)

    /// Vendor's numeric samples: `base + min(socket,8)×100 + slot_weight + source_weight`.
    #[test]
    fn curse_priority_matches_vendor_samples() {
        let data = vendor_priority_data();
        // Temporal Chains (1), Ring 1 (8000), socket 2: 1 + 200 + 8000.
        assert_eq!(
            determine_curse_priority(
                &data,
                "Temporal Chains",
                Some("Ring 1"),
                2,
                CurseSourceWeight::None
            ),
            8201
        );
        // Despair (8), "Weapon 1 Swap" with the suffix stripped → Weapon 1 (1000), an aura source (20000).
        assert_eq!(
            determine_curse_priority(
                &data,
                "Despair",
                Some("Weapon 1 Swap"),
                1,
                CurseSourceWeight::Aura
            ),
            8 + 100 + 1000 + 20000
        );
        // An equipment implicit source + Ring 2 → slot weight folds back to Ring 1 (:480-483).
        assert_eq!(
            determine_curse_priority(
                &data,
                "Enfeeble",
                Some("Ring 2"),
                1,
                CurseSourceWeight::Equipment
            ),
            2 + 100 + 8000 + 11000
        );
        // Socket order clamps to 8 (:465); an unknown slot / unknown curse name → falls back to 0.
        assert_eq!(
            determine_curse_priority(&data, "Vulnerability", None, 12, CurseSourceWeight::None),
            3 + 800
        );
        assert_eq!(
            determine_curse_priority(
                &data,
                "Unknown Hex",
                Some("Flask 1"),
                1,
                CurseSourceWeight::None
            ),
            100
        );
    }

    // Gating invariant (D5 / this pass's anchor)

    /// `mode_buffs == false` (default) → the whole section is a no-op even
    /// with a spec present: both dbs / conditions / the output bridge are unchanged value-for-value.
    #[test]
    fn mode_buffs_off_is_value_identical_noop() {
        let mut env = Env::new(Actor::new(1, ActorBaseStats::default()));
        env.cfg = CalcConfig::attack().with_mode_effective(true); // mode_buffs defaults to false
        env.curse_priority = Some(vendor_priority_data());
        env.buff_skills.push(aura_spec("Discipline", 100.0));
        env.buff_skills.push(curse_spec(
            "Temporal Chains",
            "Ring 1",
            1,
            10.0,
            false,
            false,
        ));
        let conditions_before = env.cfg.conditions.clone();

        buff_pass(&mut env);

        assert_eq!(env.player.mod_db.iter_mods().count(), 0);
        assert_eq!(env.enemy.mod_db.iter_mods().count(), 0);
        assert_eq!(env.cfg.conditions, conditions_before);
        assert_eq!(env.curse_pass_output, None);
    }

    // Curse limit / slot assignment (vendor :2829-2896)

    /// 3 hexes into a 1-slot limit → the highest priority takes the slot exclusively; losing mods don't enter the enemy db.
    #[test]
    fn curse_limit_keeps_highest_priority() {
        let mut env = buffed_env();
        // priority: Despair(Boots,socket1)=8+100+7000 < Enfeeble(Ring 1)=2+100+8000
        // < Temporal Chains(Ring 1, socket 3)=1+300+8000.
        env.buff_skills
            .push(curse_spec("Despair", "Boots", 1, 5.0, false, false));
        env.buff_skills
            .push(curse_spec("Enfeeble", "Ring 1", 1, 7.0, false, false));
        env.buff_skills.push(curse_spec(
            "Temporal Chains",
            "Ring 1",
            3,
            11.0,
            false,
            false,
        ));

        buff_pass(&mut env);

        let out = env
            .curse_pass_output
            .as_ref()
            .expect("buff_pass should have run");
        assert_eq!(
            out.enemy_curse_limit, 1.0,
            "baseline limit = 1 (CalcSetup.lua:648)"
        );
        assert_eq!(out.curse_slots, vec!["Temporal Chains".to_string()]);
        assert_eq!(
            env.enemy
                .mod_db
                .sum_by_name(ModType::Inc, &env.cfg, &["DamageTaken"]),
            11.0,
            "only the highest-priority mod enters the enemy db"
        );
        assert_eq!(env.cfg.multiplier("CurseOnEnemy"), 1.0);
        assert!(env.cfg.condition("EnemyCursed"));
        assert!(!env.cfg.condition("EnemyMarked"));
    }

    /// A `+1 EnemyCurseLimit` BASE mod extends the slot count: both hexes coexist.
    #[test]
    fn curse_limit_extends_with_base_mods() {
        let mut env = buffed_env();
        env.player
            .mod_db
            .add_mod(Modifier::number("EnemyCurseLimit", ModType::Base, 1.0));
        env.buff_skills
            .push(curse_spec("Despair", "Boots", 1, 5.0, false, false));
        env.buff_skills
            .push(curse_spec("Enfeeble", "Ring 1", 1, 7.0, false, false));

        buff_pass(&mut env);

        let out = env.curse_pass_output.as_ref().unwrap();
        assert_eq!(out.enemy_curse_limit, 2.0);
        assert_eq!(out.curse_slots.len(), 2);
        assert_eq!(
            env.enemy
                .mod_db
                .sum_by_name(ModType::Inc, &env.cfg, &["DamageTaken"]),
            12.0
        );
    }

    /// `CurseLimitIsMaximumPowerCharges` override: limit = PowerChargesMax (vendor :2830).
    #[test]
    fn curse_limit_override_uses_power_charges_max() {
        let mut env = buffed_env();
        env.player
            .mod_db
            .add_mod(Modifier::flag("CurseLimitIsMaximumPowerCharges"));
        env.buff_skills
            .push(curse_spec("Despair", "Boots", 1, 5.0, false, false));

        buff_pass(&mut env);

        assert_eq!(
            env.curse_pass_output.as_ref().unwrap().enemy_curse_limit,
            3.0,
            "default max charges 3 (survivability::DEFAULT_MAX_CHARGES)"
        );
    }

    /// Marks and hexes use separate slots (vendor :2835/:2852-2853): each has its own limit, neither crowds out the other.
    #[test]
    fn marks_and_hexes_use_separate_slots() {
        let mut env = buffed_env();
        env.buff_skills.push(curse_spec(
            "Temporal Chains",
            "Ring 1",
            1,
            10.0,
            false,
            false,
        ));
        env.buff_skills
            .push(curse_spec("Sniper's Mark", "Gloves", 1, 6.0, true, false));

        buff_pass(&mut env);

        let out = env.curse_pass_output.as_ref().unwrap();
        // Merge order = hex slots → mark slots (vendor's tableConcat :2879).
        assert_eq!(
            out.curse_slots,
            vec!["Temporal Chains".to_string(), "Sniper's Mark".to_string()]
        );
        assert_eq!(
            env.enemy
                .mod_db
                .sum_by_name(ModType::Inc, &env.cfg, &["DamageTaken"]),
            16.0
        );
        assert!(env.cfg.condition("EnemyMarked"));
        assert_eq!(env.cfg.multiplier("CurseOnEnemy"), 2.0);
    }

    /// `ignore_curse_limit` appends beyond the slots (vendor :2882-2896): still appended even after a limit-1 slot is full.
    #[test]
    fn ignore_curse_limit_appends_beyond_slots() {
        let mut env = buffed_env();
        env.buff_skills
            .push(curse_spec("Enfeeble", "Ring 1", 1, 7.0, false, false));
        env.buff_skills
            .push(curse_spec("Despair", "Boots", 1, 5.0, false, true));

        buff_pass(&mut env);

        let out = env.curse_pass_output.as_ref().unwrap();
        assert_eq!(
            out.curse_slots,
            vec!["Enfeeble".to_string(), "Despair".to_string()]
        );
        assert_eq!(
            env.enemy
                .mod_db
                .sum_by_name(ModType::Inc, &env.cfg, &["DamageTaken"]),
            12.0
        );
    }

    // The CurseEffect factor + Condition:Effective semantics (vendor :2295-2316)

    /// 20% inc CurseEffect → hex mods ×1.2; the enemy-side CurseEffectOnSelf
    /// MORE only applies to hexes, not marks; player-side incoming curse
    /// modifiers never affect either. Output is gated on Condition:Effective.
    #[test]
    fn curse_effect_scales_hex_not_mark() {
        let mut env = buffed_env();
        env.player.mod_db.add_list([
            Modifier::number("CurseEffectOnSelf", ModType::Inc, -30.0),
            Modifier::number("CurseEffectOnSelf", ModType::More, -50.0),
        ]);
        env.player
            .mod_db
            .add_mod(Modifier::number("CurseEffect", ModType::Inc, 20.0));
        env.enemy
            .mod_db
            .add_mod(Modifier::number("CurseEffectOnSelf", ModType::More, -50.0));
        env.buff_skills
            .push(curse_spec("Enfeeble", "Ring 1", 1, 10.0, false, false));
        env.buff_skills
            .push(curse_spec("Sniper's Mark", "Gloves", 1, 10.0, true, false));

        buff_pass(&mut env);

        let contributions =
            env.enemy
                .mod_db
                .contributions_by_name(ModType::Inc, &env.cfg, &["DamageTaken"]);
        let mut values: Vec<f64> = contributions.iter().map(|c| c.value).collect();
        values.sort_by(f64::total_cmp);
        // hex: 10 × (1.2 × 0.5) = 6; mark: 10 × 1.2 = 12.
        assert_eq!(values, vec![6.0, 12.0]);
        // The panel view (mode_effective=false) doesn't match (gated on Condition:Effective).
        let panel_cfg = CalcConfig::attack().with_mode_buffs(true);
        assert_eq!(
            env.enemy
                .mod_db
                .sum_by_name(ModType::Inc, &panel_cfg, &["DamageTaken"]),
            0.0
        );
        // Attribution: a curse mod with no origin falls back to (Buff, "curse.<skill_id>").
        let origin = contributions[0]
            .origin
            .as_ref()
            .expect("fallback attribution should be attached");
        assert_eq!(origin.source_id.kind, pobr_data::source::SourceKind::Buff);
        assert!(origin.source_id.id.starts_with("curse."));
    }

    /// Enemy Hexproof: the whole hex is skipped (vendor :2289's gate), marks are unaffected.
    #[test]
    fn hexproof_blocks_hex_but_not_mark() {
        let mut env = buffed_env();
        env.enemy.mod_db.add_mod(Modifier::flag("Hexproof"));
        env.buff_skills
            .push(curse_spec("Enfeeble", "Ring 1", 1, 10.0, false, false));
        env.buff_skills
            .push(curse_spec("Sniper's Mark", "Gloves", 1, 6.0, true, false));

        buff_pass(&mut env);

        assert_eq!(
            env.curse_pass_output.as_ref().unwrap().curse_slots,
            vec!["Sniper's Mark".to_string()]
        );
    }

    // BuffSpec compatibility path / double-count guard (§6.1)

    /// The Buff branch: BuffEffect factor scaling + an AffectedBy condition.
    /// 50% inc BuffEffect + a buff giving 20% INC → 30% INC.
    #[test]
    fn buff_kind_scales_with_buff_effect_and_sets_condition() {
        let mut env = buffed_env();
        env.player
            .mod_db
            .add_mod(Modifier::number("BuffEffect", ModType::Inc, 50.0));
        env.buff_skills.push(BuffSpec {
            name: "Onslaught".to_string(),
            kind: BuffKind::Buff,
            skill_id: "OnslaughtPlayer".to_string(),
            mods: vec![Modifier::number("ActionSpeed", ModType::Inc, 20.0)],
            magnitude: 1.0,
            slot: None,
            socket_index: 1,
            is_mark: false,
            ignore_curse_limit: false,
            always_active_banner: false,
            local_effect_inc: 0.0,
            local_effect_more: 1.0,
            skill_types: pobr_data::skill::SkillTypes::NONE,
        });

        buff_pass(&mut env);

        assert_eq!(
            env.player
                .mod_db
                .sum_by_name(ModType::Inc, &env.cfg, &["ActionSpeed"]),
            30.0,
            "vendor :1957-1959：mult = 1 + ΣINC(BuffEffect…)/100"
        );
        assert!(env.cfg.condition("AffectedByOnslaught"), "vendor :1955");
    }

    /// An unconsumed kind (e.g. Guard) takes the inject-raw-value path: mods aren't scaled, no condition is set (behavior matches the current state).
    #[test]
    fn unconsumed_kinds_pass_through_unscaled() {
        let mut env = buffed_env();
        env.player
            .mod_db
            .add_mod(Modifier::number("BuffEffect", ModType::Inc, 50.0));
        env.buff_skills.push(BuffSpec {
            name: "Steelskin".to_string(),
            kind: BuffKind::Guard,
            skill_id: "SteelskinPlayer".to_string(),
            mods: vec![Modifier::number("ActionSpeed", ModType::Inc, 20.0)],
            magnitude: 1.0,
            slot: None,
            socket_index: 1,
            is_mark: false,
            ignore_curse_limit: false,
            always_active_banner: false,
            local_effect_inc: 0.0,
            local_effect_more: 1.0,
            skill_types: pobr_data::skill::SkillTypes::NONE,
        });

        buff_pass(&mut env);

        assert_eq!(
            env.player
                .mod_db
                .sum_by_name(ModType::Inc, &env.cfg, &["ActionSpeed"]),
            20.0,
            "raw value injected directly: the BuffEffect multiplier zone doesn't apply"
        );
        assert!(!env.cfg.condition("AffectedBySteelskin"));
    }

    // The aura factor (vendor :2102-2110)

    /// 20% inc AuraEffect + an aura giving 100 ES → 120.
    #[test]
    fn aura_effect_scales_buff_mods() {
        let mut env = buffed_env();
        env.player
            .mod_db
            .add_mod(Modifier::number("AuraEffect", ModType::Inc, 20.0));
        env.buff_skills.push(aura_spec("Discipline", 100.0));

        buff_pass(&mut env);

        assert_eq!(
            env.player
                .mod_db
                .sum_by_name(ModType::Base, &env.cfg, &["EnergyShield"]),
            120.0
        );
        assert!(env.cfg.condition("AffectedByAura"));
        assert!(env.cfg.condition("AffectedByDiscipline"));
        assert_eq!(env.cfg.multiplier("BuffOnSelf"), 1.0);
    }

    /// An aura affects the character's minions too: the character's 20%
    /// increased Aura effect adds to the minion's own 10% increased effect
    /// of buffs on itself, and the minion's "on self" increase does not
    /// reach the character: 100 x 1.3 = 130.
    #[test]
    fn auras_reach_minions_with_their_own_effect_on_self() {
        let mut env = buffed_env();
        env.player
            .mod_db
            .add_mod(Modifier::number("AuraEffect", ModType::Inc, 20.0));
        env.buff_skills.push(aura_spec("Discipline", 100.0));
        let mut minion_db = ModDb::new();
        minion_db.add_mod(Modifier::number("BuffEffectOnSelf", ModType::Inc, 10.0));

        let (mods, conditions) = auras_on_minion(&env, &minion_db, &env.cfg, true);

        let es: f64 = mods
            .iter()
            .filter(|m| m.name.as_str() == "EnergyShield")
            .filter_map(|m| m.value.as_number())
            .sum();
        assert_eq!(es, 130.0);
        assert!(conditions.contains(&"AffectedByDiscipline".to_string()));
        assert!(conditions.contains(&"AffectedByAura".to_string()));

        env.player
            .mod_db
            .add_mod(Modifier::flag("SelfAurasCannotAffectAllies"));
        assert!(
            auras_on_minion(&env, &minion_db, &env.cfg, true)
                .0
                .is_empty()
        );
    }

    #[test]
    fn party_buffs_reach_minions_without_inheriting_the_players_aura_restriction() {
        let mut env = buffed_env();
        env.player
            .mod_db
            .add_mod(Modifier::flag("SelfAurasCannotAffectAllies"));
        let mut spec = aura_spec("Shared warcry", 100.0);
        spec.kind = BuffKind::Warcry;
        env.party_buff_skills
            .push(super::super::session::PartyBuffSpec {
                member: 0,
                curse_limit: 1.0,
                spec,
            });
        let (mods, conditions) = auras_on_minion(&env, &ModDb::new(), &env.cfg, true);
        assert_eq!(mods[0].value.as_number(), Some(100.0));
        assert!(!conditions.contains(&"AffectedByAura".to_string()));
        env.party_buff_skills[0].spec.kind = BuffKind::Aura;
        let (mods, conditions) = auras_on_minion(&env, &ModDb::new(), &env.cfg, true);
        assert_eq!(mods[0].value.as_number(), Some(100.0));
        assert!(conditions.contains(&"AffectedByAura".to_string()));
    }

    /// Same fixture, end-to-end: CalculationSession → perform → the defence output's ES = 120.
    #[test]
    fn aura_fixture_end_to_end_session() {
        use crate::calc::{CalculationSession, MinimalInput};

        let mut session = CalculationSession::new(MinimalInput {
            base_life: 100.0,
            ..Default::default()
        })
        .with_config(CalcConfig::attack().with_mode_buffs(true));
        session.add_modifiers([Modifier::number("AuraEffect", ModType::Inc, 20.0)]);
        session.add_buff_skill(aura_spec("Discipline", 100.0));

        session.perform_minimal().expect("perform");

        assert_eq!(session.output().energy_shield, 120.0);
    }

    /// The MORE factor and magnitude both enter mult (vendor :2104's `More(...) × calcLib.mod Magnitude`).
    #[test]
    fn aura_more_and_magnitude_multiply() {
        let mut env = buffed_env();
        env.player
            .mod_db
            .add_mod(Modifier::number("AuraBuffEffect", ModType::More, 50.0));
        let mut spec = aura_spec("Grace", 100.0);
        spec.magnitude = 1.1;
        env.buff_skills.push(spec);

        buff_pass(&mut env);

        // mult = 1.5 × 1.1 = 1.65 → 100 × 1.65 = 165.
        assert_eq!(
            env.player
                .mod_db
                .sum_by_name(ModType::Base, &env.cfg, &["EnergyShield"]),
            165.0
        );
    }

    #[test]
    fn ordinary_buff_copies_extra_aura_keeps_partial_sources_and_matching_params() {
        use pobr_data::modifier::{KeywordFlags, ModFlags};

        let aura = |source: &str, damage, speed| {
            Modifier::new(
                "ExtraAura",
                ModType::List,
                ModValue::NestedMods(vec![
                    Modifier::number("Damage", ModType::Inc, damage),
                    Modifier::number("AttackSpeed", ModType::Inc, speed),
                ]),
            )
            .with_origin(ModifierSource::new(SourceId::new(
                SourceKind::SkillGem,
                source,
            )))
        };
        for reverse in [false, true] {
            let mut copies = vec![aura("first", 10.0, 40.0), aura("second", 20.0, 30.0)];
            if reverse {
                copies.reverse();
            }
            let mut merged = Vec::new();
            merge_buff(&mut merged, copies);
            assert_eq!(merged.len(), 2, "both wrappers keep their winning leaf");
            for (stat, value, source) in
                [("Damage", 20.0, "second"), ("AttackSpeed", 40.0, "first")]
            {
                let wrapper = merged
                    .iter()
                    .find(|m| m.origin.as_ref().unwrap().source_id.id == source)
                    .unwrap();
                let leaves = wrapper.value.as_nested_mods().unwrap();
                assert_eq!(leaves.len(), 1);
                assert_eq!(leaves[0].name.as_str(), stat);
                assert_eq!(leaves[0].value.as_number(), Some(value));
                assert_eq!(leaves[0].origin, wrapper.origin);
            }
            merge_buff(&mut merged, vec![aura("strongest", 30.0, 50.0)]);
            assert_eq!(merged.len(), 1, "fully displaced wrappers are removed");
            assert_eq!(merged[0].origin.as_ref().unwrap().source_id.id, "strongest");

            let mut distinct = aura("distinct", 100.0, 100.0);
            distinct.value = ModValue::NestedMods(vec![
                Modifier::number("Damage", ModType::Inc, 100.0).with_flags(ModFlags::ATTACK),
                Modifier::number("Damage", ModType::Inc, 100.0)
                    .with_keyword_flags(KeywordFlags::HIT),
                Modifier::number("Damage", ModType::Inc, 100.0)
                    .with_tag(ModTag::condition("ConditionalLeaf", false)),
            ]);
            merge_buff(&mut merged, vec![distinct]);
            assert_eq!(merged.len(), 2, "different leaf parameters remain separate");
            assert_eq!(merged[0].value.as_nested_mods().unwrap().len(), 2);
            assert_eq!(merged[1].value.as_nested_mods().unwrap().len(), 3);
            let gated = aura("gated", 1000.0, 1000.0)
                .with_tag(ModTag::condition("ConditionalWrapper", false));
            merge_buff(&mut merged, vec![gated]);
            assert_eq!(merged.len(), 3, "different wrapper gates remain separate");

            let mut unrelated = aura("unrelated", 1.0, 1.0);
            unrelated.name = "MinionModifier".into();
            merge_buff(&mut merged, vec![unrelated.clone(), unrelated]);
            assert_eq!(merged.len(), 5, "other LIST kinds still append");
        }
    }

    /// mergeBuff's same-name strongest-wins (vendor :41-63): two specs for the same-named aura don't stack, the larger value is taken.
    #[test]
    fn same_name_auras_merge_take_strongest() {
        let mut env = buffed_env();
        env.buff_skills.push(aura_spec("Discipline", 80.0));
        env.buff_skills.push(aura_spec("Discipline", 100.0));

        buff_pass(&mut env);

        assert_eq!(
            env.player
                .mod_db
                .sum_by_name(ModType::Base, &env.cfg, &["EnergyShield"]),
            100.0,
            "same-name buff, same-parameter mods take the strongest, not stacked"
        );
    }

    #[test]
    fn aura_honors_local_effect_inc_and_more_on_player_and_minions() {
        let mut env = buffed_env();
        env.player
            .mod_db
            .add_mod(Modifier::number("AuraEffect", ModType::Inc, 20.0));
        let mut spec = aura_spec("Discipline", 100.0);
        spec.local_effect_inc = 30.0;
        spec.local_effect_more = 1.5;
        env.buff_skills.push(spec);

        let mut minion_db = ModDb::new();
        minion_db.add_mod(Modifier::number("AuraEffectOnSelf", ModType::Inc, 10.0));
        let (minion_mods, _) = auras_on_minion(&env, &minion_db, &env.cfg, true);
        let minion_es: f64 = minion_mods
            .iter()
            .filter(|m| m.name.as_str() == "EnergyShield")
            .filter_map(|m| m.value.as_number())
            .sum();
        // (1 + (20 + 30 + 10)/100) * 1.5 = 2.4 -> 100 * 2.4 = 240.
        assert_eq!(minion_es, 240.0);

        buff_pass(&mut env);
        // (1 + (20 + 30)/100) * 1.5 = 2.25 -> 100 * 2.25 = 225.
        assert_eq!(
            env.player
                .mod_db
                .sum_by_name(ModType::Base, &env.cfg, &["EnergyShield"]),
            225.0
        );
    }

    #[test]
    fn minion_aura_uses_caster_effect_and_recipient_on_self() {
        let mut env = buffed_env();
        // Player's own caster-side AuraEffect must not scale a minion's aura;
        // recipient-side AuraEffectOnSelf / BuffEffectOnSelf must apply.
        env.player
            .mod_db
            .add_mod(Modifier::number("AuraEffect", ModType::Inc, 100.0));
        env.player
            .mod_db
            .add_mod(Modifier::number("AuraEffectOnSelf", ModType::Inc, 20.0));
        env.player
            .mod_db
            .add_mod(Modifier::number("BuffEffectOnSelf", ModType::More, 50.0));

        let mut minion = Actor::new(80, ActorBaseStats::default());
        minion
            .mod_db
            .add_mod(Modifier::number("AuraEffect", ModType::Inc, 30.0));
        minion
            .mod_db
            .add_mod(Modifier::number("BuffEffect", ModType::More, 20.0));
        env.minions.push(minion);

        let mut spec = aura_spec("MinionDiscipline", 100.0);
        spec.local_effect_inc = 10.0;
        spec.local_effect_more = 1.25;
        env.minion_buff_skills.push((0, spec));

        buff_pass(&mut env);

        // inc = 30 (caster) + 10 (local) + 20 (player on-self) = 60 -> 1.6;
        // more = 1.2 (caster) * 1.25 (local) * 1.5 (player on-self) = 2.25;
        // mult = 1.6 * 2.25 = 3.6 -> 100 * 3.6 = 360.
        assert_eq!(
            env.player
                .mod_db
                .sum_by_name(ModType::Base, &env.cfg, &["EnergyShield"]),
            360.0
        );
    }

    #[test]
    fn debuff_honors_local_effect_skill_types_caster_and_party() {
        let debuff_spec = |name: &str, amount: f64, skill_types: SkillTypes| BuffSpec {
            name: name.to_string(),
            kind: BuffKind::Debuff,
            skill_id: format!("{name}Player"),
            mods: vec![Modifier::number("DamageTaken", ModType::Inc, amount)],
            magnitude: 1.0,
            slot: None,
            socket_index: 1,
            is_mark: false,
            ignore_curse_limit: false,
            always_active_banner: false,
            local_effect_inc: 0.0,
            local_effect_more: 1.0,
            skill_types,
        };

        // Player debuff honors local_effect_inc/more and spec.skill_types.
        let mut player_env = buffed_env();
        player_env.player.mod_db.add_mod(
            Modifier::number("DebuffEffect", ModType::Inc, 20.0)
                .with_tag(ModTag::SkillTypes(SkillTypes::WARCRY)),
        );
        player_env.player.mod_db.add_mod(
            Modifier::number("DebuffEffect", ModType::Inc, 500.0)
                .with_tag(ModTag::SkillTypes(SkillTypes::BANNER)),
        );
        let mut spec = debuff_spec("WarcryDebuff", 20.0, SkillTypes::WARCRY);
        spec.local_effect_inc = 30.0;
        spec.local_effect_more = 1.5;
        player_env.buff_skills.push(spec);
        buff_pass(&mut player_env);
        // (1 + (20 + 30)/100) * 1.5 = 2.25 -> 20 * 2.25 = 45.
        assert_eq!(
            player_env
                .enemy
                .mod_db
                .sum_by_name(ModType::Inc, &player_env.cfg, &["DamageTaken"]),
            45.0
        );

        // Minion debuff queries caster (minion), not player's DebuffEffect.
        let mut minion_env = buffed_env();
        minion_env
            .player
            .mod_db
            .add_mod(Modifier::number("DebuffEffect", ModType::Inc, 200.0));
        let mut minion = Actor::new(80, ActorBaseStats::default());
        minion
            .mod_db
            .add_mod(Modifier::number("DebuffEffect", ModType::Inc, 50.0));
        minion_env.minions.push(minion);
        let mut minion_spec = debuff_spec("MinionDebuff", 20.0, SkillTypes::NONE);
        minion_spec.local_effect_inc = 10.0;
        minion_spec.local_effect_more = 1.5;
        minion_env.minion_buff_skills.push((0, minion_spec));
        buff_pass(&mut minion_env);
        // (1 + (50 + 10)/100) * 1.5 = 2.4 -> 20 * 2.4 = 48.
        assert_eq!(
            minion_env
                .enemy
                .mod_db
                .sum_by_name(ModType::Inc, &minion_env.cfg, &["DamageTaken"]),
            48.0
        );

        // Party debuff uses only spec.magnitude and is not scaled by player's DebuffEffect.
        let mut party_env = buffed_env();
        party_env
            .player
            .mod_db
            .add_mod(Modifier::number("DebuffEffect", ModType::Inc, 200.0));
        let mut party_spec = debuff_spec("PartyDebuff", 20.0, SkillTypes::NONE);
        party_spec.magnitude = 1.5;
        party_env
            .party_buff_skills
            .push(super::super::session::PartyBuffSpec {
                member: 0,
                curse_limit: 1.0,
                spec: party_spec,
            });
        buff_pass(&mut party_env);
        // 20 * 1.5 = 30.
        assert_eq!(
            party_env
                .enemy
                .mod_db
                .sum_by_name(ModType::Inc, &party_env.cfg, &["DamageTaken"]),
            30.0
        );
    }

    #[test]
    fn unscalable_buff_modifiers_are_exempt_from_buff_effect_scaling() {
        let mut env = buffed_env();
        env.player
            .mod_db
            .add_mod(Modifier::number("BuffEffect", ModType::Inc, 100.0));
        env.buff_skills.push(BuffSpec {
            name: "SigilAndLoyalty".to_string(),
            kind: BuffKind::Buff,
            skill_id: "SigilOfPowerPlayer".to_string(),
            mods: vec![
                Modifier::number("Multiplier:SigilOfPowerMaxStages", ModType::Base, 4.0)
                    .with_unscalable(true),
                Modifier::number("TakenFromCompanionBeforeYou", ModType::Base, 10.0)
                    .with_unscalable(true),
                Modifier::number("Damage", ModType::More, 20.0),
                Modifier::new(
                    "ExtraAura",
                    ModType::List,
                    ModValue::NestedMods(vec![
                        Modifier::number("Armour", ModType::Base, 50.0),
                        Modifier::number("TakenFromCompanionBeforeYou", ModType::Base, 10.0)
                            .with_unscalable(true),
                    ]),
                ),
            ],
            magnitude: 1.0,
            slot: None,
            socket_index: 1,
            is_mark: false,
            ignore_curse_limit: false,
            always_active_banner: false,
            local_effect_inc: 0.0,
            local_effect_more: 1.0,
            skill_types: SkillTypes::NONE,
        });

        buff_pass(&mut env);

        assert_eq!(
            env.player.mod_db.sum_by_name(
                ModType::Base,
                &env.cfg,
                &["Multiplier:SigilOfPowerMaxStages"]
            ),
            4.0,
            "unscalable stage cap must not double under +100% BuffEffect"
        );
        assert_eq!(
            env.player.mod_db.sum_by_name(
                ModType::Base,
                &env.cfg,
                &["TakenFromCompanionBeforeYou"]
            ),
            10.0,
            "unscalable companion share must not double under +100% BuffEffect"
        );
        assert!(
            (env.player.mod_db.more_by_name(&env.cfg, &["Damage"]) - 1.4).abs() < 1e-9,
            "scalable sibling Damage MORE 20 must double to 40 under +100% BuffEffect"
        );
        let extra = env
            .player
            .mod_db
            .named("ExtraAura")
            .next()
            .expect("ExtraAura stored");
        let nested = extra.value.as_nested_mods().expect("nested mods");
        assert_eq!(nested[0].value.as_number(), Some(100.0));
        assert_eq!(nested[1].value.as_number(), Some(10.0));
    }

    #[test]
    fn aura_curse_scales_with_aura_effect_and_magnitude_independently() {
        let mut env = buffed_env();
        env.player.mod_db.add_list([
            Modifier::number("CurseEffect", ModType::Inc, 30.0),
            Modifier::number("AuraEffect", ModType::Inc, 20.0),
            Modifier::number("CurseEffect", ModType::More, 25.0),
            Modifier::number("Magnitude", ModType::Inc, 50.0)
                .with_tag(ModTag::SkillTypes(SkillTypes::AURA)),
        ]);

        let mut aura_curse = curse_spec("Despair", "Body Armour", 1, 10.0, false, false);
        aura_curse.skill_types = SkillTypes::APPLIES_CURSE | SkillTypes::AURA;
        env.buff_skills.push(aura_curse);

        buff_pass(&mut env);

        // INC bucket: 1 + (30 CurseEffect + 20 AuraEffect) / 100 = 1.5
        // MORE * Magnitude bucket: 1.25 * (1 + 50/100) = 1.875
        // Total = 10.0 * 1.5 * 1.875 = 28.125 (truncated/rounded per normal scaling).
        let got = env
            .enemy
            .mod_db
            .sum_by_name(ModType::Inc, &env.cfg, &["DamageTaken"]);
        assert!(
            (got - 28.0).abs() < 1e-6 || (got - 28.125).abs() < 1e-6,
            "expected ~28.125 (or floor/rounded 28), got {got}"
        );
    }

    #[test]
    fn non_aura_curse_ignores_aura_effect_and_aura_tagged_magnitude() {
        let mut env = buffed_env();
        env.player.mod_db.add_list([
            Modifier::number("CurseEffect", ModType::Inc, 30.0),
            Modifier::number("AuraEffect", ModType::Inc, 20.0),
            Modifier::number("Magnitude", ModType::Inc, 50.0)
                .with_tag(ModTag::SkillTypes(SkillTypes::AURA)),
        ]);

        let mut hex = curse_spec("Despair", "Body Armour", 1, 10.0, false, false);
        hex.skill_types = SkillTypes::APPLIES_CURSE;
        env.buff_skills.push(hex);

        buff_pass(&mut env);

        let got = env
            .enemy
            .mod_db
            .sum_by_name(ModType::Inc, &env.cfg, &["DamageTaken"]);
        assert!(
            (got - 13.0).abs() < 1e-6,
            "non-aura hex should only get +30% CurseEffect (10 * 1.3 = 13), got {got}"
        );
    }

    #[test]
    fn self_auras_only_affect_you_blocks_aura_curse_only() {
        let mut env = buffed_env();
        env.player
            .mod_db
            .add_mod(Modifier::flag("SelfAurasOnlyAffectYou"));
        env.player
            .mod_db
            .add_mod(Modifier::number("EnemyCurseLimit", ModType::Base, 1.0));

        let mut aura_curse = curse_spec("Despair", "Body Armour", 1, 10.0, false, false);
        aura_curse.skill_types = SkillTypes::APPLIES_CURSE | SkillTypes::AURA;
        let mut self_curse = curse_spec("Enfeeble", "Gloves", 1, 12.0, false, false);
        self_curse.skill_types = SkillTypes::APPLIES_CURSE;

        env.buff_skills.push(aura_curse);
        env.buff_skills.push(self_curse);

        buff_pass(&mut env);

        assert_eq!(
            env.curse_pass_output.as_ref().unwrap().curse_slots,
            vec!["Enfeeble".to_string()]
        );
    }

    #[test]
    fn aura_curse_wins_priority_over_self_cast_curse() {
        let mut env = buffed_env();
        let mut aura_curse = curse_spec("Vulnerability", "Body Armour", 1, 10.0, false, false);
        aura_curse.skill_types = SkillTypes::APPLIES_CURSE | SkillTypes::AURA;
        let mut self_curse = curse_spec("Despair", "Gloves", 6, 10.0, false, false);
        self_curse.skill_types = SkillTypes::APPLIES_CURSE;

        env.buff_skills.push(self_curse);
        env.buff_skills.push(aura_curse);

        buff_pass(&mut env);

        assert_eq!(
            env.curse_pass_output.as_ref().unwrap().curse_slots,
            vec!["Vulnerability".to_string()]
        );
    }

    #[test]
    fn duplicate_holyflame_links_keep_stronger_damage_taken_reduction_in_either_order() {
        for order in [[-12.0, -18.0], [-18.0, -12.0]] {
            let mut env = buffed_env();
            env.player.output.life = 2000.0;
            for (idx, reduction) in order.into_iter().enumerate() {
                let spec = BuffSpec {
                    name: "Holyflame Link".to_string(),
                    kind: BuffKind::Link,
                    skill_id: "HolyflameLinkPlayer".to_string(),
                    mods: vec![
                        Modifier::number(
                            "HolyflameLinkFireDamageMin",
                            ModType::Base,
                            10.0 + idx as f64,
                        ),
                        Modifier::number(
                            "HolyflameLinkFireDamageMax",
                            ModType::Base,
                            20.0 + idx as f64,
                        ),
                        Modifier::number(
                            "HolyflameLinkMinionDamageTakenMore",
                            ModType::Base,
                            reduction,
                        ),
                    ],
                    magnitude: 1.0,
                    slot: None,
                    socket_index: 0,
                    is_mark: false,
                    ignore_curse_limit: false,
                    always_active_banner: false,
                    local_effect_inc: 0.0,
                    local_effect_more: 1.0,
                    skill_types: SkillTypes::BUFF,
                };
                env.buff_skills.push(spec);
            }
            let minion = Actor::new(80, ActorBaseStats::default());
            let minion_cfg = env.cfg.clone();
            let (mods, _) = link_buffs_on_minion(&env, &minion, &minion_cfg);
            let mut db = ModDb::new();
            db.add_list(mods);
            let taken = db.more_by_name(&minion_cfg, &["DamageTaken"]);
            assert!(
                (taken - 0.82).abs() < 1e-6,
                "order {order:?}: expected stronger -18% reduction (0.82), got {taken}"
            );
        }
    }
}
