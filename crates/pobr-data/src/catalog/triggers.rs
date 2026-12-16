//! Trigger config domain schema (PoBR-owned PoE2 meta trigger rules + optional
//! `overlay/trigger_configs.json` override schema).

use serde::{Deserialize, Serialize};

/// A trigger config's match key (vendor `CalcTriggers.lua:1452-1455`'s
/// four-level lookup: skill name → triggeredBy name → normalized awakened
/// name → unique item name, all lowercase).
///
/// `kind` marks which source category this key belongs to in vendor (used
/// by the consumer to pick the right join path); the normalized awakened
/// form (`gsub("^awakened ", "")`) shares a name with `triggered_by` and
/// isn't listed separately.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TriggerKeyDef {
    /// Key category: `skill` (matches the main skill's name) /
    /// `triggered_by` (matches the name of the triggering support/meta gem)
    /// / `unique_item` (matches a unique item's trigger name).
    pub kind: String,
    /// The literal key from vendor's configTable (lowercase).
    pub name: String,
}

/// A restricted skill predicate (**capped at three fields**, field
/// references plus any/all/not, no free-form expressions; extending its
/// capability requires ≥20 entries to benefit — doc 20 §5's gate, otherwise
/// the entry falls back to `handler_id`).
///
/// Semantics, compared against the vendor closures:
/// - `any_skill_types`: `skill.skillTypes[A] or skill.skillTypes[B]` (any match);
/// - `all_mod_flags`: a transcription of the **intent** behind vendor's
///   multi-flag pattern `band(flags, bor(Mace, Weapon1H)) > 0`, which is
///   literally an any-of — but a 1H weapon attack's skillCfg.flags carries
///   both a "weapon class" bit and a "grip" bit at once, so all-of better
///   matches the entry's intent (e.g. Mjolner requires a **one-handed**
///   mace specifically); for single-flag entries the two semantics are
///   equivalent;
/// - `not_skill_types`: `not skill.skillTypes[X]` (excluded if any match).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TriggerSkillCondDef {
    /// Passes if any of these skill types match (e.g. `["Melee", "Attack"]`).
    /// Empty means unconstrained.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub any_skill_types: Vec<String>,
    /// The skill's cfg flags must include all of these bit names (e.g.
    /// `["Claw"]` / `["Bow"]`). Empty means unconstrained.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub all_mod_flags: Vec<String>,
    /// Excluded if any of these skill types match (e.g. `["SummonsTotem"]`).
    /// Empty means nothing excluded.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_skill_types: Vec<String>,
}

impl TriggerSkillCondDef {
    /// Whether the predicate is empty (constrains nothing).
    pub fn is_empty(&self) -> bool {
        self.any_skill_types.is_empty()
            && self.all_mod_flags.is_empty()
            && self.not_skill_types.is_empty()
    }
}

/// A single trigger config used by the trigger recognition stage.
///
/// PoBR owns the active PoE2 meta trigger definitions in
/// `pobr_gamedata::domains::trigger_configs::owned_trigger_configs()`; this
/// struct also remains compatible with optional legacy or user-patched
/// `overlay/trigger_configs.json` files.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TriggerConfigDef {
    /// Match key (the literal key from the four-level lookup, plus its category).
    pub key: TriggerKeyDef,
    /// Trigger display-name override (vendor `triggerName`, e.g.
    /// Limbsplit's "Gore Shockwave").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger_name: Option<String>,
    /// The source rate uses use/cast-triggered accounting (vendor
    /// `triggerOnUse`: the source triggers on every **use**, not folded
    /// through hit/crit chance).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub trigger_on_use: bool,
    /// The source rate uses the cast rate (vendor `useCastRate`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub use_cast_rate: bool,
    /// Predicate on the **triggering source skill** (a restricted
    /// transcription of vendor's `triggerSkillCond`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_skill_cond: Option<TriggerSkillCondDef>,
    /// Predicate on the **triggered skill** (a restricted transcription of
    /// vendor's `triggeredSkillCond`; vendor's inherent `triggeredBy*`
    /// skillData flag plus the same-socket-group requirement are this
    /// predicate's default semantics and aren't re-encoded here).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub triggered_skill_cond: Option<TriggerSkillCondDef>,
    /// The source skill matched by **exact granted-effect name** (vendor's
    /// closure does `skill.activeEffect.grantedEffect.name == X`, e.g.
    /// Automation/Spellslinger).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_skill_name: Option<String>,
    /// This entry only applies when the main skill's name equals this value
    /// (vendor gates the entry with `env.player.mainSkill...name == X`,
    /// e.g. The Rippling Thoughts).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requires_main_skill_name: Option<String>,
    /// Stat name for the trigger chance (vendor
    /// `triggerChance = modDB:Sum("BASE", nil, X)` / a skillData field name,
    /// e.g. Kitava's `KitavaTriggerChance`, Cast when Stunned's
    /// `chanceToTriggerOnStun`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger_chance_stat: Option<String>,
    /// Stat name for the trigger's source rate (vendor
    /// `trigRate = modDB:Sum("BASE", nil, X)`, e.g. Intuitive Link's
    /// `IntuitiveLinkSourceRate`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_rate_stat: Option<String>,
    /// Cooldown override (seconds; vendor overrides
    /// `skillData.cooldown = N` in place, e.g. Lioneye's Paws).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cooldown_override_s: Option<f64>,
    /// Trigger rate cap override (uses/second; vendor
    /// `skillData.triggerRateCapOverride`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger_rate_cap_override: Option<f64>,
    /// Global trigger (vendor `skillFlags.globalTrigger`: doesn't depend on
    /// the source skill's rate — EffectiveSourceRate takes the
    /// TriggerRateCap instead).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub global_trigger: bool,
    /// The source is the triggered skill itself (vendor
    /// `return {source = env.player.mainSkill}`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub source_is_self: bool,
    /// The source rate isn't folded through any further accounting (vendor
    /// `skillData.sourceRateIsFinal`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub source_rate_is_final: bool,
    /// The trigger isn't rounded to the server tick rate (vendor
    /// `skillData.ignoresTickRate`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ignores_tick_rate: bool,
    /// Assumes "every hit kills" (vendor `assumingEveryHitKills`, for
    /// on-kill triggers).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub assuming_every_hit_kills: bool,
    /// Ignores the source-rate gate (vendor `ignoreSourceRate`, Avenging Flame).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ignore_source_rate: bool,
    /// The trigger chance is folded into the **source's crit chance**
    /// (vendor `skillData.triggerOnCrit`, the CoC path; sourced from
    /// SkillStatMap's fixed flag for triggeredByCoc skills, transcribed
    /// here as a plain fact).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub trigger_on_crit: bool,
    /// A precondition that must hold for this to apply (vendor
    /// `modDB:Flag(nil, "Condition:X")` gate, e.g. The Hidden Blade's
    /// `Phasing`, Cast on Melee Kill's `KilledRecently`); vendor disables
    /// the trigger, or falls back to self-cast, when unmet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requires_condition: Option<String>,
    /// PoBR-side join key: the PoE2 granted-effect id this entry
    /// corresponds to (`GrantedEffects.Id`, e.g. `MetaCastOnCritPlayer`).
    /// The vendor key is a PoB display name (PoBR's data model has no
    /// display name), so wiring identification matches by this field
    /// against gems in a socket group / the main skill; empty means not
    /// mapped yet (mostly PoE1 uniques with no PoE2 counterpart).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub match_effect_ids: Vec<String>,
    /// Stable handler id for entries with real logic (`trigger:` prefix;
    /// count-monitored <100, doc 20 §5).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handler_id: Option<String>,
    /// Transcription note (vendor details the restricted predicate can't
    /// express / was deliberately omitted; an anchor for manual
    /// cross-checking).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// Optional provenance anchor for legacy/patched overlay entries.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub vendor_ref: String,
    /// Whether this entry has been verified as PoBR-owned behavior.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub verified: bool,
}

/// Top level of `trigger_configs` (both PoBR-owned rules and optional
/// `overlay/trigger_configs.json` overrides; `_meta` is ignored).
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct TriggerConfigsDef {
    /// Config list, sorted ascending by `key.name`.
    pub configs: Vec<TriggerConfigDef>,
}
