//! What became of every line a build gave the calculation.
//!
//! [`line_usage`] is a ledger of one build's inputs, for finding the lines a
//! result does not reflect. Every line of the build's items, limbs, flasks,
//! jewels, allocated nodes and config, and every other stored player
//! modifier, is listed with what became of it. A stored modifier says whether
//! the calculation counted it (`applied`), read its name and left it out
//! (`inactive`, with the requirement it did not meet), did not reach a
//! registered state-dependent reader (`inactive`, with `read_gate`), never asked for its
//! name (`unread`), or consumes it outside the modifier database (`outside`);
//! an applied one names the breakdown stats whose lines list it. A line that
//! left no modifier says why: taken before any modifier is stored and read
//! some other way (the item's own defences, gem levels, a jewel's radius) or
//! left out of this calculation; recognised as changing nothing a calculation
//! reports; or not parsed. Beside them: the lines no rule parses with the
//! sources that hold them, the gem stats the stat map could not apply, and the
//! conditions and multipliers modifiers wait for that nothing set.
//!
//! It reads a [`Diagnosis`]: what was counted comes from the read log its
//! calculation kept ([`pobr_calc::ReadSnapshot`]). A query that reads a name in
//! another context than the main skill's (one hand, an ailment, a damage
//! type) is judged by that query, so a modifier it counted is applied however
//! the main skill's context sees it. Reasons for hit-keyword modifiers reuse
//! the hit context when the skill produces hits; other reasons use the main
//! skill's context. The CLI (`calculate-build --usage`) and the web
//! contract (`line_usage_json`) return it as JSON.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use pobr_calc::calc::CalculationSession;
use pobr_calc::{EvalContext, ModEvaluation, ModValue, Modifier, ReadSnapshot, ReadVariables};
use pobr_data::catalog::PassiveNodeDef;
use pobr_data::item::Item;
use pobr_data::modifier::{KeywordFlags, ModName, ModType};
use pobr_data::source::SourceKind;
use pobr_rules::skill_env::StatSetLookup;
use serde::Serialize;

use crate::breakdown::BREAKDOWN_STATS;
use crate::calc_orchestrator::{
    ReadGate, condition_set_from_build, config_option_setting, engine_ctx,
    multiplier_option_setting, read_from_build_structure, read_outside_the_database,
    read_under_a_state,
};
use crate::{Build, BuildData, Diagnosis, LineFate, ModifierRef};

/// One build's input lines and what the calculation did with each. See the
/// module docs.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct LineUsage {
    /// Counts of what is below.
    pub summary: UsageSummary,
    /// The effect that was calculated: the main skill whose base or hit
    /// context explains the reasons below. `null` when no skill resolves.
    pub main_skill: Option<String>,
    /// Every line of the build the calculation received, and every other
    /// stored player modifier grouped by the line or source it came from; by
    /// source kind, source id and text.
    pub lines: Vec<UsageLine>,
    /// The lines no rule parses, in the order the calculation met them. Those
    /// of the build's items, nodes and config are also among [`Self::lines`],
    /// with their exact source; this list also has what the calculation notes
    /// as text, such as a limit of the engine.
    pub unparsed: Vec<UnparsedLine>,
    /// Gem stats the engine could not turn into modifiers: by owner, then stat.
    pub gem_stats: Vec<GemStatUsage>,
    /// Conditions modifiers wait for that the calculation never set: those
    /// nothing sets first, then those a config option the build leaves off sets.
    pub conditions: Vec<ConditionUsage>,
    /// Config setters for referenced conditions, including states already set
    /// (even to false) or normally derived by a pass, absent from `conditions`.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    #[cfg_attr(
        feature = "ts-rs",
        ts(as = "Option<BTreeMap<String, String>>", optional)
    )]
    pub condition_configs: BTreeMap<String, String>,
    /// Referenced conditions set from the build or derived by a calc pass,
    /// including ones this build does not meet.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    #[cfg_attr(feature = "ts-rs", ts(as = "Option<BTreeSet<String>>", optional))]
    pub condition_states: BTreeSet<String>,
    /// Multipliers modifiers scale by, or are gated on, that nothing provided.
    pub multipliers: Vec<MultiplierUsage>,
    /// Every active effect of the enabled groups, at the level and quality
    /// it runs at.
    pub skills: Vec<SkillLevel>,
    /// Per stored name the calculation read, the queries that read it
    /// ([`ReadSnapshot::sites`]): the kind of query and the names it asked
    /// for together, such as `INC Damage+FireDamage+ElementalDamage`.
    pub reads: BTreeMap<String, Vec<String>>,
    /// Variables queried by calculation passes, including absent inputs.
    pub condition_reads: BTreeSet<String>,
    pub multiplier_reads: BTreeSet<String>,
    /// Variables referenced by stored modifier tags (conditions or multipliers).
    pub referenced_variables: BTreeSet<String>,
}

/// An active effect and the level and quality it runs at.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct SkillLevel {
    pub skill_id: String,
    /// The effect's actual data level after gem bonuses and row selection.
    /// Single-row effects retain that row's level; ordinary skills clamp at
    /// the highest level present in the game's table.
    pub level: u32,
    pub quality: u32,
}

/// Counts of a [`LineUsage`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct UsageSummary {
    /// Every line, and the lines by [`LineStatus`].
    pub lines: usize,
    pub lines_applied: usize,
    pub lines_partial: usize,
    pub lines_inactive: usize,
    pub lines_unread: usize,
    pub lines_outside: usize,
    pub lines_no_effect: usize,
    pub lines_unmodelled: usize,
    pub lines_unparsed: usize,
    pub lines_no_modifier: usize,
    /// Every stored modifier, and the modifiers by [`ModifierStatus`].
    pub modifiers: usize,
    pub modifiers_applied: usize,
    pub modifiers_inactive: usize,
    pub modifiers_unread: usize,
    pub modifiers_outside: usize,
    /// Distinct unparsed lines ([`LineUsage::unparsed`]).
    pub unparsed: usize,
    pub unmapped_gem_stats: usize,
    pub unknown_gem_stats: usize,
    pub unset_conditions: usize,
    pub unprovided_multipliers: usize,
}

/// What became of a line. With modifiers stored, from theirs: `applied` when
/// every one is applied or used outside the database, `partial` when some
/// are, `inactive` when none is and some name was read or has a registered
/// reader gated by state, `unread` when no name
/// was. Without: one of the others, or `inactive` with the reason it was left
/// out of this calculation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub enum LineStatus {
    Applied,
    Partial,
    Inactive,
    Unread,
    /// Taken before any modifier was stored, and read by what `reason` names:
    /// the item's own defences or damage, gem levels, a jewel's radius.
    Outside,
    /// Recognised, and registered as changing nothing a calculation reports
    /// (such as experience gain).
    NoEffect,
    /// A rule recognises it and stores nothing, and it is not registered as
    /// changing nothing: what the line does is not modelled. Most such rules
    /// came from PoB2's list of lines it recognises.
    Unmodelled,
    /// No rule parses it whole; it is not applied in part.
    Unparsed,
    /// Parsed, yet no modifier of it was stored: what dropped it is not
    /// recorded, which this ledger should learn.
    NoModifier,
}

/// What became of a stored modifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub enum ModifierStatus {
    /// A query counted it with an effect. Or every reader of its name
    /// inspects the modifiers itself (`NAMED`) or lists them (`EVAL`), and it
    /// would count in the main skill's context.
    Applied,
    /// Its name was read and no query counted it, or its registered reader
    /// needs another state; `reason` says what it lacks.
    Inactive,
    /// No query asked for its name.
    Unread,
    /// Consumed outside the modifier database, by what `reason` names.
    Outside,
}

/// One line and the modifiers parsed from it.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct UsageLine {
    /// The attribution source category (`SourceKind`'s name: `ItemAffix`,
    /// `PassiveNode`, `SkillGem` …). `null` for modifiers that carry no
    /// source, such as a jewel's lines, parsed as text.
    pub source_kind: Option<String>,
    /// The source's stable id (`item.helmet.explicit`, `node.12345`, a gem id).
    pub source_id: Option<String>,
    /// The item slot, for an item's line.
    pub slot: Option<String>,
    /// What holds the line, by name: the passive node, the item's base type.
    pub holder: Option<String>,
    /// The line as written; `null` for modifiers not parsed from a line,
    /// such as a gem's stats.
    pub text: Option<String>,
    pub status: LineStatus,
    /// For a line that stored no modifier: what read it, why it was left
    /// out, or what became of its modifiers.
    pub reason: Option<String>,
    /// The breakdown stats any of its modifiers reaches ([`UsageModifier::used_in`]).
    pub used_in: Vec<&'static str>,
    /// By name, then type.
    pub modifiers: Vec<UsageModifier>,
}

/// One stored modifier and what became of it.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct UsageModifier {
    pub name: String,
    /// `BASE` / `INC` / `MORE` / `FLAG` / `OVERRIDE` / `LIST`.
    #[cfg_attr(
        feature = "ts-rs",
        ts(type = "'BASE' | 'INC' | 'MORE' | 'FLAG' | 'OVERRIDE' | 'LIST'")
    )]
    pub mod_type: &'static str,
    /// The value as stored: a number, `true` / `false`, a text, or `[nested N]`.
    pub value: UsageValue,
    /// An applied number's value in the main skill's context (or its hit
    /// context for hit-keyword modifiers), scaling tags applied (caps shared
    /// with other modifiers are not). `null` for a modifier that is not an
    /// applied number or does not match that context.
    pub applied: Option<f64>,
    pub status: ModifierStatus,
    /// `inactive`: the requirement it did not meet; `outside`: what consumes
    /// it. `null` otherwise.
    pub reason: Option<String>,
    /// A registered reader whose state this calculation did not reach.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-rs", ts(optional))]
    pub read_gate: Option<ReadGate>,
    /// The breakdown stats ([`BREAKDOWN_STATS`]) whose lines list it as
    /// applied, active and not 0.
    pub used_in: Vec<&'static str>,
}

/// A stored value.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub enum UsageValue {
    Number(f64),
    Bool(bool),
    Text(String),
}

/// A line no rule parses.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct UnparsedLine {
    /// The line, without the `Tree:<node>:` or `Config:` the calculation
    /// records it under.
    pub text: String,
    /// How many times the calculation met it from these sources.
    pub count: usize,
    /// What holds it: the node or the config it is recorded under, or the
    /// items with a line that contains it, failing that a line of the same
    /// words with other numbers (a value rolled from a range). Empty when no
    /// item has one: a limit of the engine noted as text, or a line
    /// rewritten before it was parsed.
    pub sources: Vec<LineSource>,
}

/// Where an unparsed line came from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct LineSource {
    /// `PassiveNode`, `Config`, `Item` (an equipped item), `Limb` (a
    /// Transcendent limb), `Flask` (a flask or charm), `Jewel`.
    #[cfg_attr(
        feature = "ts-rs",
        ts(type = "'PassiveNode' | 'Config' | 'Item' | 'Limb' | 'Flask' | 'Jewel'")
    )]
    pub kind: &'static str,
    /// The node id; the equipment or limb slot id; the flask or charm slot;
    /// for a jewel its socket's kind and position among the build's jewels,
    /// or the tree socket that grants it. `null` for the config.
    pub id: Option<String>,
    /// What holds it, by name: the passive node, the item's base type.
    pub holder: Option<String>,
}

/// A gem stat the engine could not apply.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct GemStatUsage {
    pub stat: String,
    /// The gem or support it belongs to.
    pub owner: String,
    /// `unmapped`: the stat map has an entry the engine rejected, for
    /// `reason`. `unknown`: no entry at all; most are display or animation
    /// data, so this is where a missing mechanic of the skill in use shows,
    /// not a list of gaps.
    #[cfg_attr(feature = "ts-rs", ts(type = "'unmapped' | 'unknown'"))]
    pub status: &'static str,
    pub reason: Option<String>,
}

/// A condition modifiers wait for that the calculation never set.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct ConditionUsage {
    pub condition: String,
    /// The config option that sets it, which the build leaves off. `null`:
    /// nothing in the engine or the config sets it.
    pub config_option: Option<String>,
    /// A stored `Condition:<condition>` flag says it holds, and nothing
    /// copies that flag into the calculation's conditions.
    pub flagged: bool,
    pub modifiers: Vec<UsageRef>,
}

/// A multiplier modifiers scale by, or are gated on, that nothing provided.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct MultiplierUsage {
    pub multiplier: String,
    pub modifiers: Vec<UsageRef>,
}

/// A stored modifier as a diagnostic names it ([`ModifierRef`]).
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct UsageRef {
    pub name: String,
    #[cfg_attr(
        feature = "ts-rs",
        ts(type = "'BASE' | 'INC' | 'MORE' | 'FLAG' | 'OVERRIDE' | 'LIST'")
    )]
    pub mod_type: &'static str,
    pub value: String,
    /// Source kind and id, and the line: `ItemAffix:item.ring1.explicit | <line>`.
    pub source: String,
}

impl From<&ModifierRef> for UsageRef {
    fn from(modifier: &ModifierRef) -> Self {
        Self {
            name: modifier.name.clone(),
            mod_type: modifier.mod_type.as_trace_label(),
            value: modifier.value.clone(),
            source: modifier.source.clone(),
        }
    }
}

/// The ledger of `diagnosis`, the calculation of `build` against `data`.
/// See the module docs.
pub fn line_usage(diagnosis: &Diagnosis, build: &Build, data: &BuildData) -> LineUsage {
    let session = &diagnosis.session;
    let nodes = &data.passive_nodes;
    let main = EvalContext::new(session.config());
    // `offence::hit_pass` adds Hit for damage aggregation; the base skill
    // config deliberately lacks it because ailments use their own keywords.
    // Only reuse that context when this skill actually produces a hit.
    let hit_cfg = session
        .config()
        .clone()
        .with_keyword_flags(main.cfg.keyword_flags | KeywordFlags::HIT);
    let hit = (session.output().total_hit_avg > 0.0).then(|| EvalContext::new(&hit_cfg));
    let variables = Variables {
        referenced: session.referenced_variables(),
        asked: &diagnosis.variables,
    };
    let condition_states = variables
        .referenced
        .iter()
        .flat_map(|name| [name.to_string(), format!("Enemy{name}")])
        .filter(|name| condition_set_from_build(name, data))
        .collect();
    let condition_configs = variables
        .referenced
        .iter()
        .flat_map(|name| [name.to_string(), format!("Enemy{name}")])
        .filter_map(|name| {
            let option = config_option_setting(data.config_catalog.as_deref()?, &name)?;
            Some((name, option))
        })
        .collect();
    let minions = MinionReads {
        created: session.minion_count(),
        read: session.minion_read_names(),
    };
    let uses = breakdown_uses(session);
    let slot_bases = slot_defence_bases(session);
    let global_cfg = pobr_calc::calc::sidebar::character_scope(session.config());
    let movement_speed_allowed = session
        .mod_db()
        .flag(&global_cfg, "MovementSpeedExclusive")
        .then(|| pobr_calc::calc::sidebar::movement_speed_filter(session.mod_db(), &global_cfg));
    let loot_rarity_allowed = session
        .mod_db()
        .flag(&global_cfg, "LootRarityExclusive")
        .then(|| pobr_calc::calc::sidebar::loot_rarity_filter(session.mod_db(), &global_cfg));
    let exclusive = ExclusiveFilters {
        movement_speed: movement_speed_allowed
            .as_ref()
            .map(|f| f as &dyn Fn(&Modifier) -> bool),
        loot_rarity: loot_rarity_allowed
            .as_ref()
            .map(|f| f as &dyn Fn(&Modifier) -> bool),
    };

    // The stored modifiers by the line they came from. Whole-db iteration
    // has no order across names; the map and the sort below give one.
    type LineKey = (Option<SourceKind>, Option<String>, Option<String>);
    let mut groups: BTreeMap<LineKey, Vec<&Modifier>> = BTreeMap::new();
    for modifier in session.mod_db().iter_mods() {
        let key = (
            modifier
                .origin
                .as_ref()
                .map(|origin| origin.source_id.kind.clone()),
            modifier
                .origin
                .as_ref()
                .map(|origin| origin.source_id.id.clone()),
            line_text(modifier),
        );
        groups.entry(key).or_default().push(modifier);
    }

    let mut lines = Vec::with_capacity(groups.len());
    for ((kind, source_id, text), mut modifiers) in groups {
        modifiers.sort_by(|a, b| {
            (a.name.as_str(), a.mod_type.as_trace_label())
                .cmp(&(b.name.as_str(), b.mod_type.as_trace_label()))
        });
        let origin = modifiers
            .iter()
            .copied()
            .find_map(|modifier| modifier.origin.as_ref());
        let stored = modifiers;
        let modifiers: Vec<UsageModifier> = stored
            .iter()
            .copied()
            .map(|modifier| {
                let base_context = if modifier.keyword_flags.intersects(KeywordFlags::HIT) {
                    hit.as_ref().unwrap_or(&main)
                } else {
                    &main
                };
                // Damage-typed queries (e.g. `FireDamage` in `offence::aggregate_inc_more`)
                // run with `cfg.damage_type = Some(dt)`. When that stat was actually queried,
                // evaluate its modifier under the matching damage type so a real unmet tag
                // (such as `Multiplier RageEffect is 0`) is not masked by `damage_type: None`.
                let typed_cfg = base_context
                    .cfg
                    .damage_type
                    .is_none()
                    .then(|| {
                        diagnosis
                            .reads
                            .sites
                            .contains_key(modifier.name.as_str())
                            .then(|| damage_type_for_read_name(modifier.name.as_str()))
                            .flatten()
                            .filter(|dt| {
                                modifier
                                    .tags
                                    .iter()
                                    .any(|tag| matches!(tag, pobr_calc::ModTag::DamageType(t) if t == dt))
                            })
                            .map(|dt| base_context.cfg.clone().with_damage_type(dt))
                    })
                    .flatten();
                let typed_context = typed_cfg.as_ref().map(EvalContext::new);
                let context = typed_context.as_ref().unwrap_or(base_context);
                let (status, reason) =
                    if let Some(reader) = read_from_build_structure(modifier, build, data) {
                        (ModifierStatus::Outside, Some(reader.into()))
                    } else {
                        judge(
                            modifier,
                            &diagnosis.reads,
                            context,
                            &variables,
                            &minions,
                            &slot_bases,
                            &exclusive,
                        )
                    };
                UsageModifier {
                    name: modifier.name.as_str().to_string(),
                    mod_type: modifier.mod_type.as_trace_label(),
                    value: stored_value(&modifier.value),
                    applied: (status == ModifierStatus::Applied
                        && matches!(modifier.value, ModValue::Number(_))
                        && modifier.matches(context.cfg))
                    .then(|| {
                        if pobr_calc::calc::stun::uses_mana_for_threshold_es_addition(
                            session.mod_db(),
                            context.cfg,
                            modifier,
                        ) {
                            let cfg_mana = pobr_calc::calc::stun::threshold_mana_cfg(
                                context.cfg,
                                session.output().mana,
                            );
                            modifier.effective_number(&cfg_mana)
                        } else {
                            modifier.effective_number(*context)
                        }
                    })
                    .flatten(),
                    read_gate: (status == ModifierStatus::Inactive)
                        .then(|| {
                            enemy_distance_gate(modifier, context.cfg)
                                .or_else(|| utility_carrier_gate(modifier))
                                .or_else(|| source_slot_gate(modifier))
                                .or_else(|| missing_slot_base_gate(modifier, &slot_bases))
                                .or_else(|| {
                                    modifier
                                        .matches(context.cfg)
                                        .then(|| exclusive_modifier_gate(modifier, &exclusive))
                                        .flatten()
                                })
                                .or_else(|| {
                                    diagnosis
                                        .reads
                                        .sites
                                        .get(modifier.name.as_str())
                                        .and_then(|sites| {
                                            outranked_gate(
                                                modifier,
                                                sites,
                                                session,
                                                &diagnosis.reads,
                                            )
                                        })
                                })
                                .or_else(|| {
                                    (!diagnosis.reads.sites.contains_key(modifier.name.as_str()))
                                        .then(|| read_under_a_state(modifier.name.as_str()))
                                        .flatten()
                                })
                                .or_else(|| multiplier_zero_gate(modifier, context, data))
                                .or_else(|| {
                                    diagnosis
                                        .reads
                                        .sites
                                        .contains_key(modifier.name.as_str())
                                        .then(|| {
                                            multiplier_threshold_gate(modifier, context.cfg, data)
                                                .or_else(|| {
                                                    skill_name_gate(modifier, context.cfg, |name| {
                                                        data.granted_effects.keys().any(|id| {
                                                            pobr_rules::skill_env::skill_name_from_id(id)
                                                                .eq_ignore_ascii_case(name)
                                                        })
                                                    })
                                                })
                                        })
                                        .flatten()
                                })
                        })
                        .flatten(),
                    status,
                    reason,
                    // A generic breakdown can list a slot-scoped modifier even
                    // when that slot has no base to scale. The actual read log,
                    // not this display enumeration, decides whether it counted.
                    used_in: if matches!(status, ModifierStatus::Applied | ModifierStatus::Outside)
                    {
                        uses.get(&std::ptr::from_ref(modifier))
                            .cloned()
                            .unwrap_or_default()
                    } else {
                        Vec::new()
                    },
                }
            })
            .collect();
        let slot = origin.and_then(|origin| origin.slot.clone());
        let holder = source_id
            .as_deref()
            .and_then(|id| holder_name(id, slot.as_deref(), diagnosis, build, nodes));
        // A config option is the user's setting, not a line of the build: a
        // condition or multiplier it sets that nothing in this build asks for
        // has no effect here rather than a missing reader.
        let config_option = kind == Some(SourceKind::Config)
            && source_id
                .as_deref()
                .is_some_and(|id| id.starts_with("config."));
        let (status, reason) = if let Some(reason) = no_output_reason(&modifiers) {
            (LineStatus::NoEffect, Some(reason))
        } else if !config_option {
            (line_status(&modifiers), None)
        } else if stored
            .iter()
            .zip(&modifiers)
            .all(|(stored, modifier)| is_unasked_variable(stored, modifier))
        {
            (
                LineStatus::NoEffect,
                Some("a config option nothing in this build asks for".to_string()),
            )
        } else {
            let asked = stored
                .iter()
                .zip(&modifiers)
                .filter(|(stored, modifier)| !is_unasked_variable(stored, modifier))
                .map(|(_, modifier)| modifier);
            (line_status(asked), None)
        };
        lines.push(UsageLine {
            source_kind: kind.map(|kind| format!("{kind:?}")),
            source_id,
            slot,
            holder,
            text,
            status,
            reason,
            used_in: stats_reached(&modifiers),
            modifiers,
        });
    }
    lines.extend(unpacked_utility_carrier_lines(
        diagnosis, session, &variables, build, data, &lines,
    ));
    lines.extend(lines_without_modifiers(diagnosis, build, data, &lines));
    lines.sort_by(|a, b| {
        (&a.source_kind, &a.source_id, &a.text).cmp(&(&b.source_kind, &b.source_id, &b.text))
    });

    let unparsed = unparsed_lines(&diagnosis.unparsed_lines, build, nodes);
    let mut gem_stats: Vec<GemStatUsage> = diagnosis
        .unmapped_stats
        .iter()
        .map(|stat| GemStatUsage {
            stat: stat.stat.clone(),
            owner: stat.owner.clone(),
            status: "unmapped",
            reason: Some(stat.reason.clone()),
        })
        .collect();
    gem_stats.extend(
        diagnosis
            .unknown_stats
            .iter()
            .map(|(owner, stat)| GemStatUsage {
                stat: stat.clone(),
                owner: owner.clone(),
                status: "unknown",
                reason: None,
            }),
    );
    gem_stats.sort_unstable_by(|a, b| {
        (&a.owner, &a.stat, a.status, &a.reason).cmp(&(&b.owner, &b.stat, b.status, &b.reason))
    });
    let conditions: Vec<ConditionUsage> = diagnosis
        .unset_conditions
        .iter()
        .map(|unset| ConditionUsage {
            condition: unset.condition.clone(),
            config_option: unset.config_option.clone(),
            flagged: unset.flagged,
            modifiers: unset.modifiers.iter().map(UsageRef::from).collect(),
        })
        .collect();
    // Ordered by variable, so a variable's modifiers arrive together.
    let mut multipliers: Vec<MultiplierUsage> = Vec::new();
    for (variable, modifier) in &diagnosis.unprovided_multipliers {
        match multipliers.last_mut() {
            Some(last) if last.multiplier == *variable => last.modifiers.push(modifier.into()),
            _ => multipliers.push(MultiplierUsage {
                multiplier: variable.clone(),
                modifiers: vec![modifier.into()],
            }),
        }
    }

    let count_lines =
        |status: LineStatus| lines.iter().filter(|line| line.status == status).count();
    let all_modifiers = || lines.iter().flat_map(|line| &line.modifiers);
    let count_modifiers = |status: ModifierStatus| {
        all_modifiers()
            .filter(|modifier| modifier.status == status)
            .count()
    };
    let summary = UsageSummary {
        lines: lines.len(),
        lines_applied: count_lines(LineStatus::Applied),
        lines_partial: count_lines(LineStatus::Partial),
        lines_inactive: count_lines(LineStatus::Inactive),
        lines_unread: count_lines(LineStatus::Unread),
        lines_outside: count_lines(LineStatus::Outside),
        lines_no_effect: count_lines(LineStatus::NoEffect),
        lines_unmodelled: count_lines(LineStatus::Unmodelled),
        lines_unparsed: count_lines(LineStatus::Unparsed),
        lines_no_modifier: count_lines(LineStatus::NoModifier),
        modifiers: all_modifiers().count(),
        modifiers_applied: count_modifiers(ModifierStatus::Applied),
        modifiers_inactive: count_modifiers(ModifierStatus::Inactive),
        modifiers_unread: count_modifiers(ModifierStatus::Unread),
        modifiers_outside: count_modifiers(ModifierStatus::Outside),
        unparsed: unparsed.len(),
        unmapped_gem_stats: diagnosis.unmapped_stats.len(),
        unknown_gem_stats: diagnosis.unknown_stats.len(),
        unset_conditions: conditions.len(),
        unprovided_multipliers: multipliers.len(),
    };

    LineUsage {
        summary,
        main_skill: diagnosis
            .main_skill
            .as_ref()
            .map(|skill| skill.skill_id.clone()),
        lines,
        unparsed,
        gem_stats,
        conditions,
        condition_configs,
        condition_states,
        multipliers,
        skills: diagnosis
            .skills
            .iter()
            .map(|skill| SkillLevel {
                skill_id: skill.skill_id.clone(),
                level: data
                    .effect_level_row(
                        &skill.skill_id,
                        skill.gem_level.saturating_add(skill.bonus_levels),
                    )
                    .map_or_else(
                        || skill.gem_level.saturating_add(skill.bonus_levels),
                        |row| row.level,
                    ),
                quality: skill.quality,
            })
            .collect(),
        reads: diagnosis
            .reads
            .sites
            .iter()
            .map(|(name, sites)| (name.as_str().to_string(), sites.clone()))
            .collect(),
        condition_reads: diagnosis.variables.conditions.clone(),
        multiplier_reads: diagnosis.variables.multipliers.clone(),
        referenced_variables: variables
            .referenced
            .iter()
            .map(|name| (*name).to_string())
            .collect(),
    }
}

/// The line `modifier` was parsed from, as written.
fn line_text(modifier: &Modifier) -> Option<String> {
    modifier
        .origin
        .as_ref()
        .and_then(|origin| origin.raw_text.clone())
        .or_else(|| modifier.source.clone())
}

fn stored_value(value: &ModValue) -> UsageValue {
    match value {
        ModValue::Number(number) => UsageValue::Number(*number),
        ModValue::Bool(flag) => UsageValue::Bool(*flag),
        ModValue::Text(text) => UsageValue::Text(text.clone()),
        ModValue::NestedMods(nested) => UsageValue::Text(format!("[nested {}]", nested.len())),
    }
}

/// The condition and multiplier variables of a calculation. A
/// `Condition:<X>` or `Multiplier:<X>` modifier is consumed through the
/// config's own maps, not by a query of the database: it is used when a
/// stored modifier waits for or scales by `<X>`, or a calculation stage asks
/// for `<X>` by name.
struct Variables<'a> {
    /// What the tags of stored modifiers refer to.
    referenced: BTreeSet<&'a str>,
    /// What the calculation asked of the config.
    asked: &'a ReadVariables,
}

impl Variables<'_> {
    /// What became of a `Condition:` or `Multiplier:` modifier named `name`;
    /// `None` for any other name.
    fn judge(&self, name: &str) -> Option<(ModifierStatus, Option<String>)> {
        let (variable, asked, maps, waits) = match name.strip_prefix("Condition:") {
            Some(variable) => (variable, &self.asked.conditions, "conditions", "wait for"),
            None => (
                name.strip_prefix("Multiplier:")?,
                &self.asked.multipliers,
                "multipliers",
                "scale by",
            ),
        };
        Some(if self.referenced.contains(variable) {
            (
                ModifierStatus::Outside,
                Some(format!(
                    "the calculation's {maps}, for the modifiers that {waits} {variable}"
                )),
            )
        } else if asked.contains(variable) {
            (
                ModifierStatus::Outside,
                Some(format!(
                    "the calculation's {maps}: a calculation stage asks for {variable}"
                )),
            )
        } else {
            (
                ModifierStatus::Unread,
                Some(format!(
                    "no modifier {waits} {variable} and no calculation stage asks for it"
                )),
            )
        })
    }
}

/// The minions a calculation created and the modifier names their own
/// calculations read. A `MinionModifier` line is given to the minions: it is
/// used when their calculations read what it gives them.
struct MinionReads {
    created: usize,
    read: BTreeSet<ModName>,
}

impl MinionReads {
    fn judge(&self, modifier: &Modifier) -> (ModifierStatus, Option<String>) {
        if self.created == 0 {
            return (
                ModifierStatus::Unread,
                Some("the build creates no minion to give it to".to_string()),
            );
        }
        let given: Vec<&str> = modifier
            .value
            .as_nested_mods()
            .into_iter()
            .flatten()
            .map(|inner| inner.name.as_str())
            .collect();
        let unread: Vec<&str> = given
            .iter()
            .copied()
            .filter(|name| !self.read.contains(&ModName::from(*name)))
            .collect();
        if unread.is_empty() {
            return (
                ModifierStatus::Applied,
                Some("given to the minions, whose calculation reads it".to_string()),
            );
        }
        let reason = format!(
            "given to the minions; no minion's calculation reads {}",
            unread.join(", ")
        );
        if unread.len() < given.len() {
            (ModifierStatus::Applied, Some(reason))
        } else {
            (ModifierStatus::Unread, Some(reason))
        }
    }
}

/// The per-slot defence bases present in the calculation: `(slot, defence)` for
/// every `BASE Armour/Evasion/EnergyShield` with a `SlotName` that matches the
/// session config. The defence stage's per-slot query (`sum_for_slot` /
/// `more_for_slot`) only runs for slots with such a base, so a slot-scoped
/// `INC`/`MORE` whose `(slot, defence)` is absent here was never queried,
/// however its name was read globally.
fn slot_defence_bases(session: &CalculationSession) -> BTreeSet<(String, String)> {
    let cfg = session.config();
    session
        .mod_db()
        .iter_mods()
        .filter(|modifier| {
            modifier.mod_type == ModType::Base
                && matches!(
                    modifier.name.as_str(),
                    "Armour" | "Evasion" | "EnergyShield"
                )
                && modifier.slot_name().is_some()
                && modifier.matches(cfg)
        })
        .filter_map(|modifier| {
            Some((
                modifier.slot_name()?.to_string(),
                modifier.name.as_str().to_string(),
            ))
        })
        .collect()
}

/// Distance thresholds use a configured multiplier, not an unknown condition.
/// Only attach this gate when the distance is the missing requirement; a
/// different weapon or skill must keep its own mismatch classification.
fn enemy_distance_gate(modifier: &Modifier, cfg: &pobr_calc::CalcConfig) -> Option<ReadGate> {
    let distance_tag = |tag: &pobr_calc::ModTag| matches!(tag, pobr_calc::ModTag::MultiplierThreshold { var, .. } if var == "enemyDistance");
    if !modifier.tags.iter().any(distance_tag) || modifier.matches(cfg) {
        return None;
    }
    let mut without_distance = modifier.clone();
    without_distance.tags.retain(|tag| !distance_tag(tag));
    without_distance.matches(cfg).then_some(ReadGate {
        state: Cow::Borrowed("enemy distance satisfies the modifier's threshold"),
        config_option: Some(Cow::Borrowed("enemyDistance")),
    })
}

/// An item modifier that requires its own item to occupy a particular slot.
fn source_slot_gate(modifier: &Modifier) -> Option<ReadGate> {
    let actual = modifier
        .origin
        .as_ref()
        .and_then(|origin| origin.slot.as_deref());
    modifier.tags.iter().find_map(|tag| match tag {
        pobr_calc::ModTag::SourceSlot(slot) if actual != Some(slot.id()) => Some(ReadGate {
            state: Cow::Owned(format!("the source item is equipped in {}", slot.id())),
            config_option: None,
        }),
        _ => None,
    })
}

/// A slot-scoped defence increase with no base to scale: the slot-local
/// query for that defence never runs when the equipped item in that slot has
/// no base of it (the per-slot loop iterates the slot bases). Reports as
/// inactive with a state gate so the gap queue files it as state-gated, not
/// dropped. Applied conversions are judged by the read log before reaching
/// this fallback.
fn missing_slot_base_gate(
    modifier: &Modifier,
    bases: &BTreeSet<(String, String)>,
) -> Option<ReadGate> {
    if !matches!(modifier.mod_type, ModType::Inc | ModType::More) {
        return None;
    }
    let slot = modifier.slot_name()?;
    let name = modifier.name.as_str();
    let state: Cow<'static, str> = match (slot, name) {
        ("weapon2", "Armour") => Cow::Borrowed("the equipped shield has no base Armour"),
        ("weapon2", "Evasion") => Cow::Borrowed("the equipped shield has no base Evasion"),
        ("weapon2", "EnergyShield") => {
            Cow::Borrowed("the equipped shield has no base Energy Shield")
        }
        ("bodyarmour", "Armour") => Cow::Borrowed("the equipped body armour has no base Armour"),
        ("bodyarmour", "Evasion") => Cow::Borrowed("the equipped body armour has no base Evasion"),
        ("bodyarmour", "EnergyShield") => {
            Cow::Borrowed("the equipped body armour has no base Energy Shield")
        }
        ("helmet", "Armour") => Cow::Borrowed("the equipped helmet has no base Armour"),
        ("helmet", "Evasion") => Cow::Borrowed("the equipped helmet has no base Evasion"),
        ("helmet", "EnergyShield") => {
            Cow::Borrowed("the equipped helmet has no base Energy Shield")
        }
        ("gloves", "Armour") => Cow::Borrowed("the equipped gloves have no base Armour"),
        ("gloves", "Evasion") => Cow::Borrowed("the equipped gloves have no base Evasion"),
        ("gloves", "EnergyShield") => {
            Cow::Borrowed("the equipped gloves have no base Energy Shield")
        }
        ("boots", "Armour") => Cow::Borrowed("the equipped boots have no base Armour"),
        ("boots", "Evasion") => Cow::Borrowed("the equipped boots have no base Evasion"),
        ("boots", "EnergyShield") => Cow::Borrowed("the equipped boots have no base Energy Shield"),
        _ => return None,
    };
    if bases.contains(&(slot.to_string(), name.to_string())) {
        return None;
    }
    Some(ReadGate {
        state,
        config_option: None,
    })
}

/// A flask/charm payload is explicitly counted by the effect merge only after
/// selection, constant-effect eligibility and player/slot gates pass.
fn utility_carrier_gate(modifier: &Modifier) -> Option<ReadGate> {
    use pobr_rules::ingest::item::{
        CHARM_BUFF_LIST_NAME, FLASK_BUFF_LIST_NAME, INACTIVE_FLASK_BUFF_LIST_NAME,
    };
    (modifier.mod_type == ModType::List
        && modifier.value.as_nested_mods().is_some()
        && matches!(
            modifier.name.as_str(),
            FLASK_BUFF_LIST_NAME | INACTIVE_FLASK_BUFF_LIST_NAME | CHARM_BUFF_LIST_NAME
        ))
    .then_some(ReadGate {
        state: Cow::Borrowed("its flask or charm effect is admitted in the selected combat state"),
        config_option: None,
    })
}

/// A modifier the calculation read and correctly discarded: a `MAX` query's
/// loser, a beaten `OVERRIDE`, or a `BASE`/`INC`/`MORE` bypassed because an
/// active counted `OVERRIDE` of the same name replaced scaling (e.g.
/// `EnergyShield OVERRIDE 0` on Revered Vestments). The stronger value won, so
/// the ledger files it as state-gated rather than dropped.
fn outranked_gate(
    modifier: &Modifier,
    sites: &[String],
    session: &CalculationSession,
    reads: &ReadSnapshot,
) -> Option<ReadGate> {
    match modifier.value {
        ModValue::Number(0.0) | ModValue::Bool(false) => return None,
        _ => {}
    }
    let kind = modifier.mod_type.as_trace_label();
    let mut kinds: Vec<&str> = sites.iter().filter_map(|site| query_kind(site)).collect();
    kinds.sort_unstable();
    kinds.dedup();
    if !kinds.contains(&kind) {
        if matches!(
            modifier.mod_type,
            ModType::Base | ModType::Inc | ModType::More
        ) && kinds.contains(&"OVERRIDE")
            && session
                .mod_db()
                .named(modifier.name.as_str())
                .any(|other| other.mod_type == ModType::Override && reads.counted(other))
        {
            return Some(ReadGate {
                state: Cow::Borrowed("an active OVERRIDE of the same name replaces scaling"),
                config_option: None,
            });
        }
        return None;
    }
    // Static states: the reason names the modifier already.
    let state: Cow<'static, str> = if modifier.mod_type == ModType::Override {
        Cow::Borrowed("another OVERRIDE of the same name wins")
    } else if sites.iter().any(|site| site.starts_with("MAX ")) {
        Cow::Borrowed("a stronger modifier of the same name applies")
    } else {
        return None;
    };
    Some(ReadGate {
        state,
        config_option: None,
    })
}

fn damage_type_for_read_name(name: &str) -> Option<pobr_data::prelude::DamageType> {
    use pobr_data::prelude::DamageType;
    match name {
        "PhysicalDamage" | "PhysicalMin" | "PhysicalMax" | "PhysicalDamageMin"
        | "PhysicalDamageMax" => Some(DamageType::Physical),
        "FireDamage" | "FireMin" | "FireMax" | "FireDamageMin" | "FireDamageMax" => {
            Some(DamageType::Fire)
        }
        "ColdDamage" | "ColdMin" | "ColdMax" | "ColdDamageMin" | "ColdDamageMax" => {
            Some(DamageType::Cold)
        }
        "LightningDamage" | "LightningMin" | "LightningMax" | "LightningDamageMin"
        | "LightningDamageMax" => Some(DamageType::Lightning),
        "ChaosDamage" | "ChaosMin" | "ChaosMax" | "ChaosDamageMin" | "ChaosDamageMax" => {
            Some(DamageType::Chaos)
        }
        _ => None,
    }
}

/// A modifier whose sole unmet requirement is a `SkillName` tag naming a
/// granted effect that actually exists in `data.granted_effects`: gated on the
/// selected main skill rather than dropped, while typos or bogus skill names
/// (e.g. a skill type mistagged as `SkillName`) still surface as dropped.
fn skill_name_gate(
    modifier: &Modifier,
    cfg: &pobr_calc::CalcConfig,
    has_skill: impl Fn(&str) -> bool,
) -> Option<ReadGate> {
    if modifier.matches(cfg) {
        return None;
    }
    let names = modifier.tags.iter().find_map(|tag| match tag {
        pobr_calc::ModTag::SkillName { names } => Some(names.as_slice()),
        _ => None,
    })?;
    let valid_match = names.iter().any(|name| {
        has_skill(name) && modifier.matches(&cfg.clone().with_skill_name(Some(name.clone())))
    });
    valid_match.then(|| ReadGate {
        state: Cow::Owned(format!("the main skill is {}", names.join(" or "))),
        config_option: None,
    })
}

/// Active exclusive-modifier filters (`MovementSpeedExclusive`,
/// `LootRarityExclusive`) evaluated in the global character scope.
struct ExclusiveFilters<'a> {
    movement_speed: Option<&'a dyn Fn(&Modifier) -> bool>,
    loot_rarity: Option<&'a dyn Fn(&Modifier) -> bool>,
}

/// A modifier excluded because an active exclusive modifier (Amanamu's Gaze /
/// Queen of the Forest for Movement Speed, or Loreweave for Rarity of Items
/// Found) overrides all other modifiers of that stat.
fn exclusive_modifier_gate(
    modifier: &Modifier,
    exclusive: &ExclusiveFilters<'_>,
) -> Option<ReadGate> {
    match modifier.name.as_str() {
        "MovementSpeed" => exclusive
            .movement_speed
            .filter(|allowed| !allowed(modifier))
            .map(|_| ReadGate {
                state: Cow::Borrowed("no exclusive Movement Speed modifier overrides it"),
                config_option: None,
            }),
        "ArmourMovementPenalty" => exclusive.movement_speed.map(|_| ReadGate {
            state: Cow::Borrowed("no exclusive Movement Speed modifier overrides it"),
            config_option: None,
        }),
        "LootRarity" => exclusive
            .loot_rarity
            .filter(|allowed| !allowed(modifier))
            .map(|_| ReadGate {
                state: Cow::Borrowed("no exclusive Rarity of Items Found modifier overrides it"),
                config_option: None,
            }),
        _ => None,
    }
}

fn is_equipment_slot_id(id: &str) -> bool {
    pobr_data::item::EquipmentSlot::ALL
        .iter()
        .any(|slot| slot.id() == id)
}

/// Keys populated into both `cfg.multipliers` and `cfg.stats` by
/// `calc_orchestrator::item::defence::per_slot_defence_multipliers`.
fn is_per_slot_defence_key(name: &str) -> bool {
    if matches!(
        name,
        "ArmourOnAllArmourItems"
            | "EvasionOnAllArmourItems"
            | "EnergyShieldOnAllArmourItems"
            | "WardOnAllArmourItems"
    ) {
        return true;
    }
    for prefix in [
        "ArmourOn",
        "EvasionOn",
        "EnergyShieldOn",
        "LowestOfArmourAndEvasionOn",
    ] {
        if let Some(rest) = name.strip_prefix(prefix) {
            return is_equipment_slot_id(rest);
        }
    }
    false
}

/// Keys populated into both `cfg.multipliers` and `cfg.stats` by
/// `calc_orchestrator::item::weapon::weapon_accuracy_multipliers`.
fn is_weapon_accuracy_key(name: &str) -> bool {
    matches!(name, "AccuracyOnweapon1" | "AccuracyOnweapon2")
}

/// Keys populated into `cfg.multipliers` by
/// `calc_orchestrator::item::weapon::weapon_damage_multipliers`.
fn is_weapon_damage_key(name: &str) -> bool {
    for prefix in [
        "WeaponPhysicalMinOn",
        "WeaponPhysicalMaxOn",
        "WeaponFireMinOn",
        "WeaponFireMaxOn",
        "WeaponColdMinOn",
        "WeaponColdMaxOn",
        "WeaponLightningMinOn",
        "WeaponLightningMaxOn",
        "WeaponChaosMinOn",
        "WeaponChaosMaxOn",
    ] {
        if let Some(rest) = name.strip_prefix(prefix) {
            return matches!(rest, "weapon1" | "weapon2");
        }
    }
    false
}

/// Keys populated into `cfg.stats` by `per_slot_attribute_requirements` and
/// `requirements::requirement_snapshots`.
fn is_attribute_requirement_stat_key(name: &str) -> bool {
    for prefix in [
        "StrRequirementsOn",
        "DexRequirementsOn",
        "IntRequirementsOn",
    ] {
        if let Some(rest) = name.strip_prefix(prefix) {
            return is_equipment_slot_id(rest);
        }
    }
    for prefix in [
        "ItemRequirement",
        "WeaponRequirement",
        "MeleeWeaponRequirement",
        "GemRequirement",
        "MeleeGemRequirement",
        "SupportRequirement",
    ] {
        if let Some(rest) = name.strip_prefix(prefix) {
            return matches!(rest, "Str" | "Dex" | "Int");
        }
    }
    false
}

/// Whether `name` is a known multiplier actually populated into `cfg.multipliers`
/// by the build/engine itself (not a user config input, and not an unprovided
/// missing variable).
fn is_build_derived_multiplier(name: &str) -> bool {
    use crate::calc_orchestrator::inject::{
        MULT_CORRUPTED_ITEM, MULT_EQUIPPED_ITEMS_WITH_COLD_RESISTANCE,
        MULT_EQUIPPED_ITEMS_WITH_FIRE_RESISTANCE, MULT_EQUIPPED_ITEMS_WITH_LIGHTNING_RESISTANCE,
        MULT_GRAND_SPECTRUM, MULT_HERALD, MULT_NON_CORRUPTED_ITEM,
    };

    if pobr_calc::calc::PassMultiplier::contains(name)
        || matches!(
            name,
            "RedSupportGems"
                | "GreenSupportGems"
                | "BlueSupportGems"
                | "ConnectedRedSupportGems"
                | "ConnectedGreenSupportGems"
                | "ConnectedBlueSupportGems"
                | "GrenadeTypes"
                | "AmmoTypes"
                | "EnemyElementalAilmentCount"
                | "AllocatedConnectedNotable"
                | "RunesInEquipment"
                | "IdolsInEquipment"
                | "NonIdolAugmentsInEquipment"
                | "StrengthMoteSkillCount"
                | "DexterityMoteSkillCount"
                | "IntelligenceMoteSkillCount"
                | MULT_CORRUPTED_ITEM
                | MULT_NON_CORRUPTED_ITEM
                | MULT_HERALD
                | MULT_GRAND_SPECTRUM
                | MULT_EQUIPPED_ITEMS_WITH_FIRE_RESISTANCE
                | MULT_EQUIPPED_ITEMS_WITH_COLD_RESISTANCE
                | MULT_EQUIPPED_ITEMS_WITH_LIGHTNING_RESISTANCE
                | "LifeCost"
                | "Life"
                | "Mana"
                | "Spirit"
                | "LifeUnreserved"
                | "ManaUnreserved"
                | "LifeReserved"
                | "ManaReserved"
                | "BlockChance"
                | "SpellBlockChance"
                | "Strength"
                | "Dexterity"
                | "Intelligence"
                | "LowestAttribute"
                | "Tribute"
                | "EmptyCharms"
                | "Level"
                | "IncreasedCullingStrikeThreshold"
        )
    {
        return true;
    }
    if let Some(rest) = name.strip_prefix("RunesSocketedIn") {
        return is_equipment_slot_id(rest) || pobr_data::item::SquireSlot::from_id(rest).is_some();
    }
    is_per_slot_defence_key(name) || is_weapon_accuracy_key(name) || is_weapon_damage_key(name)
}

/// Whether `name` is a known calculated stat actually populated into `cfg.stats`
/// by the build/engine itself (separate namespace from `cfg.multipliers`).
fn is_build_derived_stat(name: &str) -> bool {
    if matches!(
        name,
        "LifeCost"
            | "Armour"
            | "Evasion"
            | "EnergyShield"
            | "MaximumEnergyShield"
            | "LowestOfArmourAndEvasion"
            | "BlockChance"
            | "SpellBlockChance"
            | "Life"
            | "Mana"
            | "Spirit"
            | "LifeUnreserved"
            | "ManaUnreserved"
            | "LifeReserved"
            | "ManaReserved"
            | "Strength"
            | "Dexterity"
            | "Intelligence"
            | "LowestAttribute"
            | "Tribute"
            | "EmptyCharms"
            | "SelfDespairChaosResistance"
    ) {
        return true;
    }
    is_per_slot_defence_key(name)
        || is_weapon_accuracy_key(name)
        || is_attribute_requirement_stat_key(name)
}

/// Config option supplying an enemy-actor ailment effect multiplier.
fn enemy_multiplier_option_setting(var: &str) -> Option<&'static str> {
    match var {
        "ChillEffect" => Some("conditionEnemyChilledEffect"),
        "ShockEffect" => Some("conditionShockEffect"),
        _ => None,
    }
}

/// An inactive line scaled to 0 by a multiplier or stat with a config input or
/// known build/engine producer: gated on that count/stat so the gap queue files
/// it as config-gated or state-gated rather than dropped.
/// The zero-scaling tags are read off the modifier itself (mirroring
/// `zero_scaling`'s count), never parsed back out of the reason text.
fn multiplier_zero_gate(
    modifier: &Modifier,
    ctx: &EvalContext<'_>,
    data: &BuildData,
) -> Option<ReadGate> {
    use pobr_calc::ModTag;

    // A missing condition, skill mismatch or stored zero is not a zero count
    // gate, even if this modifier also carries a multiplier tag.
    if !modifier.matches(ctx.cfg)
        || !matches!(modifier.value, ModValue::Number(value) if value != 0.0)
        || modifier.effective_number(*ctx) != Some(0.0)
    {
        return None;
    }
    let catalog = data.config_catalog.as_deref();
    let cfg = ctx.cfg;
    let format_zero = |name: &str, base: f64, div: f64| {
        if div == 1.0 {
            format!("{name} is {base}")
        } else {
            format!("{name} is {base}, per {div}")
        }
    };
    let mut build_fallback: Option<ReadGate> = None;
    for tag in &modifier.tags {
        match tag {
            ModTag::Multiplier {
                var,
                div,
                limit_var,
                actor: None,
                ..
            } => {
                let base: f64 = var.split('|').map(|part| cfg.multiplier(part)).sum();
                if (base / div.max(f64::EPSILON) + 0.0001).floor() == 0.0 {
                    if let Some(catalog) = catalog {
                        for part in var.split('|') {
                            if let Some(option) = multiplier_option_setting(catalog, part) {
                                return Some(ReadGate {
                                    state: Cow::Owned(format_zero(var, base, *div)),
                                    config_option: Some(Cow::Owned(option)),
                                });
                            }
                        }
                    }
                    for part in var.split('|') {
                        if let Some(option) = enemy_multiplier_option_setting(part) {
                            return Some(ReadGate {
                                state: Cow::Owned(format_zero(var, base, *div)),
                                config_option: Some(Cow::Borrowed(option)),
                            });
                        }
                    }
                    if build_fallback.is_none() && var.split('|').all(is_build_derived_multiplier) {
                        build_fallback = Some(ReadGate {
                            state: Cow::Owned(format_zero(var, base, *div)),
                            config_option: None,
                        });
                    }
                }
                if let Some(limit_name) = limit_var {
                    let limit_val = cfg.multiplier(limit_name);
                    if limit_val <= 0.0 {
                        if let Some(option) =
                            catalog.and_then(|c| multiplier_option_setting(c, limit_name))
                        {
                            return Some(ReadGate {
                                state: Cow::Owned(format!("{limit_name} limit is {limit_val}")),
                                config_option: Some(Cow::Owned(option)),
                            });
                        }
                        if build_fallback.is_none() && is_build_derived_multiplier(limit_name) {
                            build_fallback = Some(ReadGate {
                                state: Cow::Owned(format!("{limit_name} limit is {limit_val}")),
                                config_option: None,
                            });
                        }
                    }
                }
            }
            ModTag::PerStat {
                stat,
                div,
                actor: None,
                ..
            } => {
                let base: f64 = stat.split('|').map(|part| ctx.stat(part)).sum();
                if (base / div.max(f64::EPSILON) + 0.0001).floor() != 0.0 {
                    continue;
                }
                if build_fallback.is_none() && stat.split('|').all(is_build_derived_stat) {
                    build_fallback = Some(ReadGate {
                        state: Cow::Owned(if *div == 1.0 {
                            format!("Stat {stat} is {base}")
                        } else {
                            format!("Stat {stat} is {base}, per {div}")
                        }),
                        config_option: None,
                    });
                }
            }
            ModTag::PercentStat { stat, .. } => {
                let base: f64 = stat.split('|').map(|part| ctx.stat(part)).sum();
                if base != 0.0 {
                    continue;
                }
                if build_fallback.is_none() && stat.split('|').all(is_build_derived_stat) {
                    build_fallback = Some(ReadGate {
                        state: Cow::Owned(format!("Stat {stat} is {base}")),
                        config_option: None,
                    });
                }
            }
            _ => continue,
        }
    }
    build_fallback
}

/// A real reader waiting only for a threshold whose variable has a catalog
/// config setter or a known build-derived producer. Probe one boundary without
/// changing the calculation: all other conditions, flags and thresholds must
/// also match there. Unknown or conflicting requirements therefore keep their
/// original classification.
fn multiplier_threshold_gate(
    modifier: &Modifier,
    cfg: &pobr_calc::CalcConfig,
    data: &BuildData,
) -> Option<ReadGate> {
    use pobr_calc::ModTag;

    if matches!(
        modifier.value,
        ModValue::Number(0.0) | ModValue::Bool(false)
    ) || modifier.matches(cfg)
    {
        return None;
    }
    let catalog = data.config_catalog.as_deref();
    for tag in &modifier.tags {
        let ModTag::MultiplierThreshold {
            var,
            threshold,
            upper,
        } = tag
        else {
            continue;
        };
        let current = cfg.multiplier(var);
        if !current.is_finite()
            || !threshold.is_finite()
            || if *upper {
                current <= *threshold
            } else {
                current >= *threshold
            }
        {
            continue;
        }
        let option = catalog.and_then(|c| multiplier_option_setting(c, var));
        if option.is_none() && !is_build_derived_multiplier(var) {
            continue;
        }
        let probe = cfg.clone().with_multiplier(var, *threshold);
        if modifier.matches(&probe) {
            return Some(ReadGate {
                state: Cow::Owned(format!(
                    "{var} is {current}, needs {} {threshold}",
                    if *upper { "at most" } else { "at least" }
                )),
                config_option: option.map(Cow::Owned),
            });
        }
    }
    None
}

/// What became of `modifier`, and why when it is not applied.
fn judge(
    modifier: &Modifier,
    reads: &ReadSnapshot,
    main: &EvalContext<'_>,
    variables: &Variables<'_>,
    minions: &MinionReads,
    slot_bases: &BTreeSet<(String, String)>,
    exclusive: &ExclusiveFilters<'_>,
) -> (ModifierStatus, Option<String>) {
    let name = modifier.name.as_str();
    if name == "MinionModifier" {
        return minions.judge(modifier);
    }
    if let Some(consumer) = read_outside_the_database(name) {
        return (ModifierStatus::Outside, Some(consumer.to_string()));
    }
    if reads.counted(modifier) {
        return (ModifierStatus::Applied, None);
    }
    if let Some(gate) = utility_carrier_gate(modifier) {
        return (ModifierStatus::Inactive, Some(gate.reason()));
    }
    if let Some(judged) = variables.judge(name)
        && (judged.0 == ModifierStatus::Outside || !reads.sites.contains_key(name))
    {
        return judged;
    }
    let Some(sites) = reads.sites.get(name) else {
        if let Some(gate) = exclusive_modifier_gate(modifier, exclusive) {
            return (ModifierStatus::Inactive, Some(gate.reason()));
        }
        if let Some(gate) = read_under_a_state(name) {
            return (ModifierStatus::Inactive, Some(gate.reason()));
        }
        return (ModifierStatus::Unread, None);
    };
    if let Some(reason) = modifier.unmet_requirement(main) {
        return (ModifierStatus::Inactive, Some(reason));
    }
    if let Some(gate) = missing_slot_base_gate(modifier, slot_bases) {
        return (ModifierStatus::Inactive, Some(gate.state.into_owned()));
    }
    if let Some(gate) = exclusive_modifier_gate(modifier, exclusive) {
        return (ModifierStatus::Inactive, Some(gate.reason()));
    }
    // It would count in the main skill's context. A consumer that inspects
    // the modifiers itself is taken to use one that does.
    if sites.iter().all(|site| query_kind(site).is_none()) {
        return (ModifierStatus::Applied, None);
    }
    // An outranked loser keeps its reason; only the attached `read_gate`
    // (see above) files it as state-gated rather than dropped.
    (
        ModifierStatus::Inactive,
        Some(uncounted_reason(modifier, sites)),
    )
}

/// The type a query asks for (`BASE`, `INC` …), from its label in
/// [`ReadSnapshot::sites`]; `None` for a consumer that inspects the
/// modifiers itself (`NAMED`) and for a listing (`EVAL`).
fn query_kind(site: &str) -> Option<&str> {
    let mut words = site.split_whitespace();
    match words.next()? {
        "NAMED" | "EVAL" => None,
        "MAX" => words.next(),
        kind => Some(kind),
    }
}

/// Why a modifier that would count in the main skill's context was counted
/// by none of the queries of its name (`sites`).
fn uncounted_reason(modifier: &Modifier, sites: &[String]) -> String {
    match modifier.value {
        ModValue::Number(0.0) => return "its value is 0".to_string(),
        ModValue::Bool(false) => return "it is stored as false".to_string(),
        _ => {}
    }
    let name = modifier.name.as_str();
    let kind = modifier.mod_type.as_trace_label();
    let mut kinds: Vec<&str> = sites.iter().filter_map(|site| query_kind(site)).collect();
    kinds.sort_unstable();
    kinds.dedup();
    if !kinds.contains(&kind) {
        return format!("{name} is read as {} only, not as {kind}", kinds.join(", "));
    }
    if modifier.mod_type == ModType::Override {
        return format!("another OVERRIDE of {name} wins");
    }
    if sites.iter().any(|site| site.starts_with("MAX ")) {
        return format!("only the strongest {name} counts, and another is stronger");
    }
    format!(
        "no query counted it: the {} of {name} ask in another context than the main skill's",
        if sites.len() == 1 { "query" } else { "queries" }
    )
}

/// A `Condition:` or `Multiplier:` modifier nothing asks for.
fn is_unasked_variable(stored: &Modifier, modifier: &UsageModifier) -> bool {
    let variable = |name: &str| name.starts_with("Condition:") || name.starts_with("Multiplier:");
    // The same setting given to the minions (`MinionModifier`) that no
    // minion asks for, or with no minion to give it to.
    let minion_variables = || {
        stored.name.as_str() == "MinionModifier"
            && stored.value.as_nested_mods().is_some_and(|nested| {
                !nested.is_empty() && nested.iter().all(|inner| variable(inner.name.as_str()))
            })
    };
    modifier.status == ModifierStatus::Unread && (variable(&modifier.name) || minion_variables())
}

/// Stored modifiers that change nothing a calculation reports, with the
/// reason their line is registered under: drop-side or positional effects that
/// change no stat the calculation reports.
const NO_OUTPUT_NAMES: &[(&str, &str)] = &[
    (
        "LootQuantity",
        "item quantity changes drops, not a calculated stat",
    ),
    (
        "KnockbackImmune",
        "knockback displacement is not a reported output",
    ),
];

/// The reason a line whose every modifier is [`NO_OUTPUT_NAMES`] shows when no
/// query read any of them ([`LineStatus::NoEffect`]); `None` when the line
/// holds anything else or nothing at all.
fn no_output_reason(modifiers: &[UsageModifier]) -> Option<String> {
    let mut reasons: Vec<&str> = Vec::new();
    for modifier in modifiers {
        if modifier.status != ModifierStatus::Unread {
            return None;
        }
        let (_, reason) = *NO_OUTPUT_NAMES
            .iter()
            .find(|(name, _)| *name == modifier.name.as_str())?;
        if !reasons.contains(&reason) {
            reasons.push(reason);
        }
    }
    (!reasons.is_empty()).then(|| {
        format!(
            "registered as changing nothing a calculation reports ({})",
            reasons.join("; ")
        )
    })
}

fn line_status<'a>(modifiers: impl IntoIterator<Item = &'a UsageModifier>) -> LineStatus {
    let (mut all, mut used, mut inactive) = (0, 0, false);
    for modifier in modifiers {
        all += 1;
        match modifier.status {
            ModifierStatus::Applied | ModifierStatus::Outside => used += 1,
            ModifierStatus::Inactive => inactive = true,
            ModifierStatus::Unread => {}
        }
    }
    if used == all {
        LineStatus::Applied
    } else if used > 0 {
        LineStatus::Partial
    } else if inactive {
        LineStatus::Inactive
    } else {
        LineStatus::Unread
    }
}

/// What holds the lines of source `id`, by name: an allocated node's name,
/// or the base type of the item in its slot (equipment, limb, flask or
/// charm, jewel). `slot` is the item slot the source names, when it does.
fn holder_name(
    id: &str,
    slot: Option<&str>,
    diagnosis: &Diagnosis,
    build: &Build,
    nodes: &HashMap<u32, PassiveNodeDef>,
) -> Option<String> {
    if let Some(node) = id
        .strip_prefix("node.")
        .and_then(|node| node.parse::<u32>().ok())
    {
        return nodes.get(&node).and_then(|def| def.name.clone());
    }
    if id.starts_with("flask.") {
        return build
            .utility_slots
            .iter()
            .chain(&build.inactive_utility_slots)
            .find(|(name, _)| pobr_rules::ingest::item::flask_charm_source(name).id == id)
            .map(|(_, item)| item.base.to_string());
    }
    if let Some(index) = id
        .strip_prefix("jewel.")
        .and_then(|index| index.parse::<usize>().ok())
        .and_then(|index| index.checked_sub(1))
    {
        if let Some(holder) = diagnosis.jewel_holders.get(index) {
            return Some(holder.clone());
        }
        return build
            .jewels
            .iter()
            .map(|(_, item)| item)
            .chain(build.granted_socket_jewels.iter().map(|(_, item, _)| item))
            .nth(index)
            .map(|item| item.base.to_string());
    }
    let slot = slot.or_else(|| item_slot(id))?;
    build
        .items
        .iter()
        .find(|(equipment, _)| equipment.id() == slot)
        .map(|(_, item)| item.base.to_string())
        .or_else(|| {
            build
                .limbs
                .iter()
                .find(|(limb, _)| limb.id() == slot)
                .map(|(_, item)| item.base.to_string())
        })
        .or_else(|| {
            build
                .squire_items
                .iter()
                .find(|(squire, _)| squire.id() == slot)
                .map(|(_, item)| item.base.to_string())
        })
}

/// The slot of an item source id, `item.<slot>.<section>`.
fn item_slot(id: &str) -> Option<&str> {
    id.strip_prefix("item.")?.split('.').next()
}

/// Breakdown stats tracked by both [`breakdown_uses`] and [`stats_reached`].
fn usage_breakdown_stats() -> impl Iterator<Item = &'static str> {
    BREAKDOWN_STATS
        .iter()
        .copied()
        .chain(["DecayInflictedPerSecond"])
}

/// The breakdown stats any of `modifiers` reaches, in [`usage_breakdown_stats`] order.
fn stats_reached(modifiers: &[UsageModifier]) -> Vec<&'static str> {
    usage_breakdown_stats()
        .filter(|stat| {
            modifiers
                .iter()
                .any(|modifier| modifier.used_in.contains(stat))
        })
        .collect()
}

/// What a gem level or quality line does in this build: the skills of the
/// enabled groups whose gems are of the kind it names (plus item/tree-granted
/// active skills in `diagnosis.skills`), or `Unread` when no gem is. `None`
/// for a line that is no such bonus.
fn gem_bonus_reach(
    text: &str,
    diagnosis: &Diagnosis,
    build: &Build,
    data: &BuildData,
) -> Option<(LineStatus, String)> {
    use pobr_rules::skill_env::{
        EffectLookup, GemPropertyKind, gem_property_applies, parse_gem_property_bonus,
    };
    let bonus = parse_gem_property_bonus(text)?;
    let what = match bonus.kind {
        GemPropertyKind::Level => "level",
        GemPropertyKind::Quality => "quality",
    };
    let mut raised: Vec<&str> = Vec::new();
    for gem in build
        .enabled_socket_groups()
        .flat_map(|group| &group.gem_skills)
        .filter(|gem| gem.enabled)
    {
        // Support gems have no skill levels of their own, while quality bonuses
        // (`apply_gem_quality_bonuses`) apply to both active and support gems.
        let Some(effect) = data
            .effect(&gem.skill_id)
            .filter(|effect| bonus.kind == GemPropertyKind::Quality || !effect.is_support)
        else {
            continue;
        };
        if !raised.contains(&gem.skill_id.as_str())
            && gem_property_applies(
                &bonus,
                data,
                &effect.skill_types,
                &gem.skill_id,
                gem.corrupted,
            )
        {
            raised.push(&gem.skill_id);
        }
    }
    // Include enabled skills synthesized in the prepared view (such as item-
    // and tree-granted skills) that do not appear in the raw build's groups.
    for skill in &diagnosis.skills {
        if raised.contains(&skill.skill_id.as_str()) {
            continue;
        }
        let Some(effect) = data
            .effect(&skill.skill_id)
            .filter(|effect| bonus.kind == GemPropertyKind::Quality || !effect.is_support)
        else {
            continue;
        };
        if gem_property_applies(&bonus, data, &effect.skill_types, &skill.skill_id, false) {
            raised.push(&skill.skill_id);
        }
    }
    Some(if raised.is_empty() {
        (
            LineStatus::Unread,
            format!("raises the {what} of no gem in this build"),
        )
    } else {
        (
            LineStatus::Outside,
            format!("raises the {what} of {}", raised.join(", ")),
        )
    })
}

/// Surfaces parsed lines carried inside a flask/charm utility carrier that
/// never entered the top-level modifier database (over-budget charm, inactive
/// or blocked flask, or a duplicate base-type modifier outranked by
/// `merge_buff_max`). Only inner modifiers whose names have a real consumer are
/// marked `Inactive` with a `read_gate`; unknown names stay `Unread`.
fn unpacked_utility_carrier_lines(
    diagnosis: &Diagnosis,
    session: &CalculationSession,
    variables: &Variables<'_>,
    build: &Build,
    data: &BuildData,
    stored: &[UsageLine],
) -> Vec<UsageLine> {
    use pobr_rules::ingest::item::LOCAL_UTILITY_EFFECT_NAME;

    let nodes = &data.passive_nodes;
    let existing: BTreeSet<(String, &str, &str)> = stored
        .iter()
        .filter_map(|line| {
            Some((
                line.source_kind.clone()?,
                line.source_id.as_deref()?,
                line.text.as_deref()?,
            ))
        })
        .collect();

    type CarrierKey = (String, String, String);
    type CarrierGroup<'a> = (Option<String>, ReadGate, Vec<&'a Modifier>);
    let mut groups: BTreeMap<CarrierKey, CarrierGroup<'_>> = BTreeMap::new();
    for carrier in session.mod_db().iter_mods() {
        let Some(carrier_gate) = utility_carrier_gate(carrier) else {
            continue;
        };
        let admitted = diagnosis.reads.counted(carrier);
        let gate = if admitted {
            ReadGate {
                state: Cow::Borrowed(
                    "a stronger or earlier modifier from the same flask or charm base applies",
                ),
                config_option: None,
            }
        } else {
            carrier_gate
        };
        let Some(nested) = carrier.value.as_nested_mods() else {
            continue;
        };
        for inner in nested {
            let Some(origin) = inner.origin.as_ref() else {
                continue;
            };
            let Some(text) = origin.raw_text.as_deref() else {
                continue;
            };
            let kind = format!("{:?}", origin.source_id.kind);
            let id = origin.source_id.id.as_str();
            if existing.contains(&(kind.clone(), id, text)) {
                continue;
            }
            groups
                .entry((kind, id.to_string(), text.to_string()))
                .or_insert_with(|| (origin.slot.clone(), gate.clone(), Vec::new()))
                .2
                .push(inner);
        }
    }

    let mut lines = Vec::new();
    for ((kind, id, text), (slot, gate, inners)) in groups {
        let mut modifiers: Vec<UsageModifier> = inners
            .into_iter()
            .map(|inner| {
                let inner_name = inner.name.as_str();
                // Leave NO_OUTPUT_NAMES as Unread so `no_output_reason(&modifiers)`
                // classifies lines whose modifiers have no calculated output as
                // `LineStatus::NoEffect` rather than `Inactive`.
                let is_no_output = NO_OUTPUT_NAMES.iter().any(|(name, _)| *name == inner_name);
                let has_consumer = !is_no_output
                    && (inner_name == LOCAL_UTILITY_EFFECT_NAME
                        || diagnosis.reads.was_queried(inner_name)
                        || read_under_a_state(inner_name).is_some()
                        || read_outside_the_database(inner_name).is_some()
                        || variables.judge(inner_name).is_some());
                let (status, reason, read_gate) = if has_consumer {
                    (
                        ModifierStatus::Inactive,
                        Some(gate.clone().reason()),
                        Some(gate.clone()),
                    )
                } else {
                    (ModifierStatus::Unread, None, None)
                };
                UsageModifier {
                    name: inner_name.to_string(),
                    mod_type: inner.mod_type.as_trace_label(),
                    value: stored_value(&inner.value),
                    applied: None,
                    status,
                    reason,
                    read_gate,
                    used_in: Vec::new(),
                }
            })
            .collect();
        modifiers.sort_by(|a, b| (&a.name, a.mod_type).cmp(&(&b.name, b.mod_type)));
        let (status, reason) = if let Some(reason) = no_output_reason(&modifiers) {
            (LineStatus::NoEffect, Some(reason))
        } else {
            (line_status(&modifiers), None)
        };
        let holder = holder_name(&id, slot.as_deref(), diagnosis, build, nodes);
        lines.push(UsageLine {
            source_kind: Some(kind),
            source_id: Some(id),
            slot,
            holder,
            text: Some(text),
            status,
            reason,
            used_in: Vec::new(),
            modifiers,
        });
    }
    lines
}

/// The lines the calculation received ([`Diagnosis::received_lines`]) that
/// are not among `stored`, the lines with modifiers stored, each once: taken
/// and read some other way, left out, not parsed, or parsed and leaving no
/// modifier, which the parser tells apart.
fn lines_without_modifiers(
    diagnosis: &Diagnosis,
    build: &Build,
    data: &BuildData,
    stored: &[UsageLine],
) -> Vec<UsageLine> {
    let nodes = &data.passive_nodes;
    let with_modifiers: BTreeSet<(String, &str, &str)> = stored
        .iter()
        .filter_map(|line| {
            Some((
                line.source_kind.clone()?,
                line.source_id.as_deref()?,
                line.text.as_deref()?,
            ))
        })
        .collect();
    let parse = engine_ctx(data);
    let mut seen = BTreeSet::new();
    let mut lines = Vec::new();
    for received in &diagnosis.received_lines {
        let kind = format!("{:?}", received.source.kind);
        let id = received.source.id.as_str();
        let text = received.text.as_str();
        if with_modifiers.contains(&(kind.clone(), id, text))
            || !seen.insert((kind.clone(), id, text))
        {
            continue;
        }
        let (status, reason) = match received.fate {
            LineFate::ReadBy(reader) => match gem_bonus_reach(text, diagnosis, build, data) {
                Some((status, reach)) => (status, Some(format!("{reader}: {reach}"))),
                None => (LineStatus::Outside, Some(reader.to_string())),
            },
            LineFate::LeftOut(reason) => (LineStatus::Inactive, Some(reason.to_string())),
            LineFate::Unparsed => (LineStatus::Unparsed, None),
            LineFate::Parsed => match parse.parse(text) {
                Ok(outcome) if outcome.is_complete() => {
                    if outcome.mods.is_empty() {
                        match outcome.special_meta {
                            Some(meta) if meta.no_effect => (
                                LineStatus::NoEffect,
                                Some(format!(
                                    "registered as changing nothing a calculation reports ({})",
                                    meta.entry_id
                                )),
                            ),
                            Some(meta) => (
                                LineStatus::Unmodelled,
                                Some(format!(
                                    "rule {} recognises it and stores nothing",
                                    meta.entry_id
                                )),
                            ),
                            None => (
                                LineStatus::Unmodelled,
                                Some("a rule recognises it and stores nothing".to_string()),
                            ),
                        }
                    } else {
                        (
                            LineStatus::NoModifier,
                            Some(format!(
                                "parsed into {} modifier(s), none stored under this source",
                                outcome.mods.len()
                            )),
                        )
                    }
                }
                _ => (LineStatus::Unparsed, None),
            },
        };
        let slot = item_slot(id).map(str::to_string);
        lines.push(UsageLine {
            source_kind: Some(kind),
            source_id: Some(id.to_string()),
            holder: holder_name(id, slot.as_deref(), diagnosis, build, nodes),
            slot,
            text: Some(text.to_string()),
            status,
            reason,
            used_in: Vec::new(),
            modifiers: Vec::new(),
        });
    }
    lines
}

/// The modifiers each breakdown stat's lines list as applied (active, and
/// not 0), by the address of the modifier in the session's database, which
/// the evaluations borrow. The lines are the ones `breakdown::stat_breakdown`
/// lists: each stat's own, and with two weapon passes each hand's for the
/// stats split by hand; the average hit's per damage type and per source
/// type; the skill's damage over time per type; a damaging ailment's, when
/// the skill applies it.
fn breakdown_uses(session: &CalculationSession) -> HashMap<*const Modifier, Vec<&'static str>> {
    let mut uses: HashMap<*const Modifier, Vec<&'static str>> = HashMap::new();
    let output = session.output();
    let passes = session.combined_hands().len().max(1);
    for stat in usage_breakdown_stats() {
        let contribution = match stat {
            "IgniteDPS" => Some(output.ignite_dps),
            "BleedDPS" => Some(output.bleed_dps),
            "PoisonDPS" => Some(output.poison_dps),
            "DecayInflictedPerSecond" => Some(output.decay_inflicted_per_second),
            _ => None,
        };
        // A debuff the skill does not apply has no lines in use.
        if contribution == Some(0.0) {
            continue;
        }
        let by_hand = matches!(
            stat,
            "ActionRate"
                | "HitChance"
                | "CritChance"
                | "CritMultiplier"
                | "TotalHitAvg"
                | "TotalDPS"
        );
        let stat_passes = if by_hand { passes } else { 1 };
        for pass in 0..stat_passes {
            note_uses(&mut uses, stat, &session.hand_stat_mods(stat, pass));
        }
        if contribution.is_some()
            && let Some(lines) = session.ailment_lines(stat)
        {
            for rows in [&lines.chance, &lines.duration, &lines.effect, &lines.rate] {
                note_uses(&mut uses, stat, rows);
            }
        }
    }
    for pass in 0..passes {
        let Some(terms) = session.hit_damage_terms(pass) else {
            continue;
        };
        let types: Vec<_> = terms
            .parts
            .iter()
            .filter(|part| part.base_max != 0.0 || part.max != 0.0)
            .map(|part| part.damage_type)
            .collect();
        let lines = session.hit_damage_mods(pass, &types);
        note_uses(&mut uses, "TotalHitAvg", &lines.shared);
        for (_, rows) in &lines.by_type {
            note_uses(&mut uses, "TotalHitAvg", rows);
        }
        for (min_rows, max_rows) in &lines.range_more {
            note_uses(&mut uses, "TotalHitAvg", min_rows);
            note_uses(&mut uses, "TotalHitAvg", max_rows);
        }
        let source_types: Vec<_> = terms
            .sources
            .iter()
            .filter(|source| source.min != 0.0 || source.max != 0.0)
            .map(|source| source.damage_type)
            .collect();
        for lines in session.hit_source_mods(pass, &source_types) {
            for rows in [
                &lines.added_min,
                &lines.added_max,
                &lines.added_effect,
                &lines.convert,
                &lines.gain,
            ] {
                note_uses(&mut uses, "TotalHitAvg", rows);
            }
        }
    }
    if let Some(parts) = session.skill_dot_parts()
        && !parts.is_empty()
    {
        let types: Vec<_> = parts.iter().map(|part| part.damage_type).collect();
        let dot = session.skill_dot_mods(&types);
        for (_, rows) in &dot.by_type {
            note_uses(&mut uses, "TotalDotDPS", rows);
        }
    }
    uses
}

fn note_uses(
    uses: &mut HashMap<*const Modifier, Vec<&'static str>>,
    stat: &'static str,
    rows: &[ModEvaluation<'_>],
) {
    for row in rows
        .iter()
        .filter(|row| row.active && row.value != Some(0.0))
    {
        let stats = uses.entry(std::ptr::from_ref(row.modifier)).or_default();
        if !stats.contains(&stat) {
            stats.push(stat);
        }
    }
}

/// `unparsed` (as the calculation records them) each once with its sources:
/// an allocated node's line (`Tree:<node>: …`), a config line (`Config: …`),
/// or the items, limbs, flasks, charms and jewels whose lines contain it.
fn unparsed_lines(
    unparsed: &[String],
    build: &Build,
    nodes: &HashMap<u32, PassiveNodeDef>,
) -> Vec<UnparsedLine> {
    let holders = line_holders(build);
    let mut out: Vec<UnparsedLine> = Vec::new();
    for entry in unparsed {
        let (text, sources) = if let Some((node, line)) = entry
            .strip_prefix("Tree:")
            .and_then(|rest| rest.split_once(": "))
        {
            let holder = node
                .parse::<u32>()
                .ok()
                .and_then(|id| nodes.get(&id))
                .and_then(|def| def.name.clone());
            let source = LineSource {
                kind: "PassiveNode",
                id: Some(node.to_string()),
                holder,
            };
            (line.to_string(), vec![source])
        } else if let Some(line) = entry.strip_prefix("Config: ") {
            let source = LineSource {
                kind: "Config",
                id: None,
                holder: None,
            };
            (line.to_string(), vec![source])
        } else {
            let wanted = plain(entry);
            let mut sources = if wanted.is_empty() {
                Vec::new()
            } else {
                holding(&holders, |line| line.contains(&wanted))
            };
            // A line whose numbers were resolved from a range, or rewritten,
            // is found by its words.
            if sources.is_empty() && wanted.chars().any(char::is_alphabetic) {
                let wanted = shape(&wanted);
                sources = holding(&holders, |line| shape(line).contains(&wanted));
            }
            (entry.clone(), sources)
        };
        match out
            .iter()
            .position(|line| line.text == text && line.sources == sources)
        {
            Some(index) => out[index].count += 1,
            None => out.push(UnparsedLine {
                text,
                count: 1,
                sources,
            }),
        }
    }
    out
}

/// The sources among `holders` with a line that `holds`.
fn holding(holders: &[(LineSource, Vec<String>)], holds: impl Fn(&str) -> bool) -> Vec<LineSource> {
    holders
        .iter()
        .filter(|(_, lines)| lines.iter().any(|line| holds(line.as_str())))
        .map(|(source, _)| source.clone())
        .collect()
}

/// Every item of `build` that holds modifier lines, with those lines as
/// [`plain`] reads them: equipment by slot id, limbs, flasks and charms, jewels.
fn line_holders(build: &Build) -> Vec<(LineSource, Vec<String>)> {
    let holder = |kind: &'static str, id: String, item: &Item| {
        let lines: Vec<String> = item
            .implicit_texts
            .iter()
            .chain(&item.modifier_texts)
            .chain(&item.enchant_texts)
            .map(|line| plain(line))
            .collect();
        let source = LineSource {
            kind,
            id: Some(id),
            holder: Some(item.base.to_string()),
        };
        (source, lines)
    };
    let mut equipped: Vec<_> = build.items.iter().collect();
    equipped.sort_unstable_by_key(|(slot, _)| slot.id());
    let mut holders: Vec<(LineSource, Vec<String>)> = equipped
        .into_iter()
        .map(|(slot, item)| holder("Item", slot.id().to_string(), item))
        .collect();
    holders.extend(
        build
            .limbs
            .iter()
            .map(|(slot, item)| holder("Limb", slot.id().to_string(), item)),
    );
    holders.extend(
        build
            .squire_items
            .iter()
            .map(|(slot, item)| holder("Item", slot.id().to_string(), item)),
    );
    holders.extend(
        build
            .utility_slots
            .iter()
            .map(|(slot, item)| holder("Flask", slot.clone(), item)),
    );
    holders.extend(
        build
            .jewels
            .iter()
            .enumerate()
            .map(|(index, (socket, item))| {
                holder("Jewel", format!("{socket:?} {}", index + 1), item)
            }),
    );
    holders.extend(
        build
            .granted_socket_jewels
            .iter()
            .map(|(node, item, _)| holder("Jewel", format!("socket {node}"), item)),
    );
    holders
}

/// A line as the parser compares it, for finding what holds an unparsed one:
/// a display link `[Hit|Hits]` shows its last part, a run of whitespace is
/// one space, case does not matter.
fn plain(text: &str) -> String {
    let mut shown = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '[' {
            let link: String = chars.by_ref().take_while(|&inner| inner != ']').collect();
            shown.push_str(link.rsplit('|').next().unwrap_or(&link));
        } else {
            shown.push(c);
        }
    }
    shown
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// A [`plain`] line with each number or range of numbers (`15`, `(10-20)`,
/// `1.5`) as `#`: the words of a line, which a line whose numbers were
/// resolved from a range shares with the line it came from.
fn shape(plain: &str) -> String {
    let mut shaped = String::with_capacity(plain.len());
    let mut run = String::new();
    // A trailing space ends the last run; it is removed below.
    for c in plain.chars().chain(std::iter::once(' ')) {
        if c.is_ascii_digit() || matches!(c, '.' | '(' | ')' | '-') {
            run.push(c);
            continue;
        }
        if run.chars().any(|c| c.is_ascii_digit()) {
            shaped.push('#');
        } else {
            shaped.push_str(&run);
        }
        run.clear();
        shaped.push(c);
    }
    shaped.pop();
    shaped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_reads_links_spacing_and_case_as_the_parser_does() {
        assert_eq!(
            plain("Adds 3 to 5 [Fire|Fire  Damage] to [Attack|Attacks]"),
            "adds 3 to 5 fire damage to attacks"
        );
        assert_eq!(plain("  +10 to   maximum Life "), "+10 to maximum life");
    }

    #[test]
    fn a_shape_keeps_the_words_of_a_line_and_drops_its_numbers() {
        assert_eq!(shape("+(10-20) to maximum life"), "+# to maximum life");
        assert_eq!(shape("+15 to maximum life"), "+# to maximum life");
        assert_eq!(shape("adds 1.5 to 3 damage."), "adds # to # damage.");
        assert_eq!(shape("non-critical (hits)"), "non-critical (hits)");
    }

    #[test]
    fn a_query_kind_is_the_type_it_asks_for() {
        assert_eq!(query_kind("INC Damage+FireDamage"), Some("INC"));
        assert_eq!(query_kind("MAX BASE FireExposure"), Some("BASE"));
        assert_eq!(query_kind("BASE Armour [slot helmet]"), Some("BASE"));
        assert_eq!(query_kind("NAMED Damage"), None);
        assert_eq!(query_kind("EVAL Life"), None);
    }

    #[test]
    fn numeric_multiplier_threshold_gates_preserve_other_requirements() {
        use pobr_calc::{CalcConfig, ModTag};
        use pobr_data::modifier::ModFlags;
        use pobr_gamedata::ruleset::ConfigCatalog;

        let option = serde_json::from_value(serde_json::json!({
            "var": "cadiroArrow", "input_type": "list", "section": "Skill Options",
            "effects": [{"target": "player", "name": "Multiplier:CadiroArrow",
                "mod_type": "BASE", "value": {"kind": "input"}}]
        }))
        .unwrap();
        let mut data = BuildData::empty();
        data.config_catalog = Some(std::sync::Arc::new(ConfigCatalog::new(vec![option])));
        let threshold = |var: &str, value, upper| ModTag::MultiplierThreshold {
            var: var.into(),
            threshold: value,
            upper,
        };
        let source = Modifier::flag("CadiroArrows")
            .with_flags(ModFlags::ATTACK | ModFlags::BOW)
            .with_keyword_flags(KeywordFlags::ARROW)
            .with_tag(threshold("CadiroArrow", 1.0, false));
        let cfg = CalcConfig::attack()
            .with_flags(ModFlags::ATTACK | ModFlags::BOW)
            .with_keyword_flags(KeywordFlags::ARROW);
        let gate = multiplier_threshold_gate(&source, &cfg, &data).unwrap();
        assert_eq!(gate.config_option.as_deref(), Some("cadiroArrow"));
        assert_eq!(gate.state, "CadiroArrow is 0, needs at least 1");
        assert_eq!(cfg.multiplier("CadiroArrow"), 0.0);
        assert!(
            multiplier_threshold_gate(
                &source,
                &cfg.clone().with_multiplier("CadiroArrow", 1.0),
                &data
            )
            .is_none()
        );

        // A config setter cannot excuse an unrelated skill/condition gate,
        // an unknown multiplier, conflicting bounds or a stored false value.
        for blocked in [
            source.clone().with_tag(ModTag::condition("Missing", false)),
            source.clone().with_tag(threshold("Unknown", 1.0, false)),
            source
                .clone()
                .with_tag(threshold("CadiroArrow", -1.0, true)),
            Modifier {
                value: ModValue::Bool(false),
                ..source.clone()
            },
        ] {
            assert!(multiplier_threshold_gate(&blocked, &cfg, &data).is_none());
        }
        assert!(multiplier_threshold_gate(&source, &CalcConfig::spell(), &data).is_none());
        assert!(multiplier_threshold_gate(&source, &cfg, &BuildData::empty()).is_none());
        assert!(
            multiplier_threshold_gate(
                &source,
                &cfg.clone().with_multiplier("CadiroArrow", f64::NAN),
                &data
            )
            .is_none()
        );
        let upper = Modifier::flag("Upper").with_tag(threshold("CadiroArrow", 4.0, true));
        let high = cfg.with_multiplier("CadiroArrow", 6.0);
        let gate = multiplier_threshold_gate(&upper, &high, &data).unwrap();
        assert_eq!(gate.state, "CadiroArrow is 6, needs at most 4");
    }

    #[test]
    fn multiplier_gates_follow_zero_scaling_tags() {
        use pobr_calc::{CalcConfig, ModTag};
        use pobr_gamedata::ruleset::ConfigCatalog;

        let option = serde_json::from_value(serde_json::json!({
            "var": "multiplierCursesOnSelf",
            "input_type": "count",
            "section": "When In Combat",
            "effects": [{
                "target": "player",
                "name": "Multiplier:CurseOnSelf",
                "mod_type": "BASE",
                "value": {"kind": "input"}
            }]
        }))
        .unwrap();
        let mut data = BuildData::empty();
        data.config_catalog = Some(std::sync::Arc::new(ConfigCatalog::new(vec![option])));
        let cfg = CalcConfig::new();
        let ctx = EvalContext::new(&cfg);
        let damage = Modifier::number("Damage", ModType::Inc, 30.0)
            // The first zero tag has no config setter. Continue to the next
            // tag and inspect each component of its summed multiplier.
            .with_tag(ModTag::multiplier("Unconfigured", 1.0, None))
            .with_tag(ModTag::multiplier("Other|CurseOnSelf", 2.0, None));
        let gate = multiplier_zero_gate(&damage, &ctx, &data).unwrap();
        assert_eq!(
            gate.config_option.as_deref(),
            Some("multiplierCursesOnSelf")
        );
        assert_eq!(gate.state, "Other|CurseOnSelf is 0, per 2");

        // A positive count below the divisor also scales to zero. Once the
        // sum reaches the divisor, only Unconfigured is zero, with no setter.
        for (other, expected_gate) in [(1.0, true), (2.0, false)] {
            let cfg = CalcConfig::new().with_multiplier("Other", other);
            let gate = multiplier_zero_gate(&damage, &EvalContext::new(&cfg), &data);
            assert_eq!(gate.is_some(), expected_gate);
            if let Some(gate) = gate {
                assert_eq!(gate.state, "Other|CurseOnSelf is 1, per 2");
            }
        }

        let mut stored_zero = damage.clone();
        stored_zero.value = ModValue::Number(0.0);
        assert!(multiplier_zero_gate(&stored_zero, &ctx, &data).is_none());
        let conditional = damage.with_tag(ModTag::Condition {
            var: "Missing".to_string(),
            negated: false,
            actor: None,
        });
        assert!(multiplier_zero_gate(&conditional, &ctx, &data).is_none());

        // A limit can zero a nonzero count; changing the count does not lift
        // that cap and must not be suggested as its gate.
        let capped = Modifier::number("Damage", ModType::Inc, 30.0).with_tag(ModTag::multiplier(
            "CurseOnSelf",
            1.0,
            Some(0.0),
        ));
        let cfg = CalcConfig::new().with_multiplier("CurseOnSelf", 2.0);
        assert!(multiplier_zero_gate(&capped, &EvalContext::new(&cfg), &data).is_none());

        // M17.1: Build-derived multipliers and requirement stats are recognized
        // as state gates at zero, while retired non-existent keys are rejected.
        for mult in [
            "CorruptedItem",
            "NonCorruptedItem",
            "Herald",
            "GrandSpectrum",
            "EquippedItemsWithLightningResistance",
            "AccuracyOnweapon1",
            "AccuracyOnweapon2",
        ] {
            let m = Modifier::number("Damage", ModType::Inc, 10.0)
                .with_tag(ModTag::multiplier(mult, 1.0, None));
            let gate = multiplier_zero_gate(&m, &ctx, &data)
                .unwrap_or_else(|| panic!("expected state gate for build multiplier {mult}"));
            assert!(gate.config_option.is_none(), "{mult}: {gate:?}");
        }
        for dead in [
            "EmptyCharmSlots",
            "EquippedUniqueItems",
            "EquippedCorruptedItems",
        ] {
            assert!(
                !is_build_derived_multiplier(dead),
                "dead key {dead} must not remain in is_build_derived_multiplier"
            );
        }
        for stat in [
            "AccuracyOnweapon1",
            "AccuracyOnweapon2",
            "StrRequirementsOnboots",
            "DexRequirementsOngloves",
            "IntRequirementsOnhelmet",
            "ItemRequirementStr",
            "WeaponRequirementDex",
            "GemRequirementInt",
            "SupportRequirementStr",
        ] {
            let m =
                Modifier::number("Armour", ModType::Base, 100.0).with_tag(ModTag::PercentStat {
                    stat: stat.to_string(),
                    percent: Some(100.0),
                });
            let gate = multiplier_zero_gate(&m, &ctx, &data)
                .unwrap_or_else(|| panic!("expected state gate for build stat {stat}"));
            assert!(gate.config_option.is_none(), "{stat}: {gate:?}");
        }
    }

    #[test]
    fn a_line_is_as_used_as_its_modifiers() {
        let modifier = |status| UsageModifier {
            name: "Life".to_string(),
            mod_type: "BASE",
            value: UsageValue::Number(10.0),
            applied: None,
            status,
            reason: None,
            read_gate: None,
            used_in: Vec::new(),
        };
        let status = |statuses: &[ModifierStatus]| {
            line_status(&statuses.iter().map(|s| modifier(*s)).collect::<Vec<_>>())
        };
        use ModifierStatus::*;
        assert_eq!(status(&[Applied, Outside]), LineStatus::Applied);
        assert_eq!(status(&[Applied, Inactive]), LineStatus::Partial);
        assert_eq!(status(&[Inactive, Unread]), LineStatus::Inactive);
        assert_eq!(status(&[Unread]), LineStatus::Unread);
    }

    #[test]
    fn a_modifier_read_in_no_query_of_its_type_says_so() {
        let modifier = Modifier::number("Life", ModType::Base, 10.0);
        let sites = vec!["INC Life".to_string(), "MORE Life".to_string()];
        assert_eq!(
            uncounted_reason(&modifier, &sites),
            "Life is read as INC, MORE only, not as BASE"
        );
        let zero = Modifier::number("Life", ModType::Base, 0.0);
        assert_eq!(uncounted_reason(&zero, &sites), "its value is 0");
    }

    #[test]
    fn missing_slot_base_gate_covers_all_armour_slots() {
        use pobr_calc::ModTag;

        let empty = BTreeSet::new();
        for (slot, stat, expected) in [
            (
                "weapon2",
                "Armour",
                "the equipped shield has no base Armour",
            ),
            (
                "weapon2",
                "Evasion",
                "the equipped shield has no base Evasion",
            ),
            (
                "weapon2",
                "EnergyShield",
                "the equipped shield has no base Energy Shield",
            ),
            (
                "bodyarmour",
                "Armour",
                "the equipped body armour has no base Armour",
            ),
            (
                "bodyarmour",
                "Evasion",
                "the equipped body armour has no base Evasion",
            ),
            (
                "bodyarmour",
                "EnergyShield",
                "the equipped body armour has no base Energy Shield",
            ),
            ("helmet", "Armour", "the equipped helmet has no base Armour"),
            (
                "helmet",
                "Evasion",
                "the equipped helmet has no base Evasion",
            ),
            (
                "helmet",
                "EnergyShield",
                "the equipped helmet has no base Energy Shield",
            ),
            (
                "gloves",
                "Armour",
                "the equipped gloves have no base Armour",
            ),
            (
                "gloves",
                "Evasion",
                "the equipped gloves have no base Evasion",
            ),
            (
                "gloves",
                "EnergyShield",
                "the equipped gloves have no base Energy Shield",
            ),
            ("boots", "Armour", "the equipped boots have no base Armour"),
            (
                "boots",
                "Evasion",
                "the equipped boots have no base Evasion",
            ),
            (
                "boots",
                "EnergyShield",
                "the equipped boots have no base Energy Shield",
            ),
        ] {
            for mod_type in [ModType::Inc, ModType::More] {
                let modifier = Modifier::number(stat, mod_type, 50.0)
                    .with_tag(ModTag::SlotName(slot.to_string()));
                let gate = missing_slot_base_gate(&modifier, &empty)
                    .unwrap_or_else(|| panic!("expected gate for {slot} {stat} {mod_type:?}"));
                assert_eq!(&*gate.state, expected);
                assert!(gate.config_option.is_none());

                let present = BTreeSet::from([(slot.to_string(), stat.to_string())]);
                assert!(missing_slot_base_gate(&modifier, &present).is_none());
            }
            let base_mod = Modifier::number(stat, ModType::Base, 50.0)
                .with_tag(ModTag::SlotName(slot.to_string()));
            assert!(missing_slot_base_gate(&base_mod, &empty).is_none());
        }

        let ring = Modifier::number("Armour", ModType::Inc, 50.0)
            .with_tag(ModTag::SlotName("ring1".to_string()));
        assert!(missing_slot_base_gate(&ring, &empty).is_none());
    }

    #[test]
    fn hit_keyword_modifier_reports_applied_value_and_skill_level_saturates() {
        use pobr_calc::CalcConfig;
        use pobr_calc::calc::MinimalInput;
        use pobr_rules::session::CalculationSession;

        let mut session = CalculationSession::new(MinimalInput {
            base_hit_min: 10.0,
            base_hit_max: 20.0,
            base_action_rate: 1.0,
            ..MinimalInput::default()
        })
        .with_config(CalcConfig::spell());
        session.add_modifiers([Modifier::number("Damage", ModType::Inc, 25.0)
            .with_keyword_flags(KeywordFlags::HIT)
            .with_source("25% increased Damage with Hits")]);
        session.track_modifier_reads();
        let session = session.finish().unwrap();
        assert!(session.output().total_hit_avg > 0.0);
        let reads = session.modifier_reads();
        let variables = session.read_variables();
        let diagnosis = Diagnosis {
            session,
            main_skill: None,
            main_event: None,
            skills: vec![crate::MainSkillSummary {
                skill_id: "MissingSkill".into(),
                gem_id: String::new(),
                gem_level: u32::MAX,
                bonus_levels: 5,
                quality: 20,
                stat_set_index: None,
            }],
            unparsed_lines: Vec::new(),
            unmapped_stats: Vec::new(),
            unknown_stats: Vec::new(),
            unread_modifiers: Vec::new(),
            read_names: Vec::new(),
            unprovided_multipliers: Vec::new(),
            unset_conditions: Vec::new(),
            reads,
            variables,
            received_lines: Vec::new(),
            jewel_holders: Vec::new(),
        };
        let ledger = line_usage(&diagnosis, &Build::new(), &BuildData::empty());
        let row = ledger
            .lines
            .iter()
            .find(|line| line.text.as_deref() == Some("25% increased Damage with Hits"))
            .expect("hit modifier line");
        assert_eq!(row.status, LineStatus::Applied);
        assert_eq!(row.modifiers.len(), 1);
        assert_eq!(row.modifiers[0].status, ModifierStatus::Applied);
        assert_eq!(row.modifiers[0].applied, Some(25.0));
        assert_eq!(
            ledger.skills,
            vec![SkillLevel {
                skill_id: "MissingSkill".into(),
                level: u32::MAX,
                quality: 20,
            }]
        );
    }

    #[test]
    fn build_derived_multiplier_and_stat_namespaces_exclude_unpopulated_keys() {
        // Unpopulated variables must never be whitelisted in either namespace.
        for unpopulated in [
            "WhiteSupportGems",
            "SupportGems",
            "ManaCost",
            "Ward",
            "WardOnboots",
            "WardOnbodyarmour",
            "LowestOfArmourAndEvasionOnAllArmourItems",
            "RunesSocketedInNotASlot",
            "ArmourOnNotASlot",
        ] {
            assert!(
                !is_build_derived_multiplier(unpopulated),
                "multiplier must reject {unpopulated}"
            );
            assert!(
                !is_build_derived_stat(unpopulated),
                "stat must reject {unpopulated}"
            );
        }

        // Populated only in cfg.stats (never cfg.multipliers).
        for stat_only in [
            "Armour",
            "Evasion",
            "EnergyShield",
            "MaximumEnergyShield",
            "LowestOfArmourAndEvasion",
        ] {
            assert!(
                is_build_derived_stat(stat_only),
                "stat should allow {stat_only}"
            );
            assert!(
                !is_build_derived_multiplier(stat_only),
                "multiplier must not allow stat-only {stat_only}"
            );
        }

        // Populated only in cfg.multipliers (never cfg.stats).
        for mult_only in [
            "Level",
            "RedSupportGems",
            "GreenSupportGems",
            "BlueSupportGems",
            "AmmoTypes",
            "GrenadeTypes",
            "RunesSocketedInbodyarmour",
        ] {
            assert!(
                is_build_derived_multiplier(mult_only),
                "multiplier should allow {mult_only}"
            );
            assert!(
                !is_build_derived_stat(mult_only),
                "stat must not allow multiplier-only {mult_only}"
            );
        }

        // Populated in both namespaces.
        for both in [
            "LifeCost",
            "EnergyShieldOnbodyarmour",
            "LowestOfArmourAndEvasionOnboots",
            "WardOnAllArmourItems",
        ] {
            assert!(is_build_derived_multiplier(both), "{both}");
            assert!(is_build_derived_stat(both), "{both}");
        }
    }

    #[test]
    fn skill_name_gate_requires_known_skill_and_no_other_unmet_tag() {
        use pobr_calc::ModTag;

        let cfg = pobr_calc::CalcConfig::new().with_skill_name(Some("ice shot".into()));
        let known = |name: &str| {
            ["ReleaseDartsPlayer", "TriggeredMountainsWakePlayer"]
                .iter()
                .any(|id| pobr_rules::skill_env::skill_name_from_id(id).eq_ignore_ascii_case(name))
        };

        // Known granted effect as sole unmet tag → state-gated.
        let dart = Modifier::flag("SkillIsTriggered").with_tag(ModTag::SkillName {
            names: vec!["release darts".into()],
        });
        let gate = skill_name_gate(&dart, &cfg, known).expect("known skill should gate");
        assert_eq!(&*gate.state, "the main skill is release darts");
        assert!(gate.config_option.is_none());

        // Bogus/typo skill name → no gate (remains dropped).
        let typo = Modifier::flag("SkillIsTriggered").with_tag(ModTag::SkillName {
            names: vec!["grenade".into()],
        });
        assert!(skill_name_gate(&typo, &cfg, known).is_none());

        // Mixed with an unknown condition → no gate (does not hide missing condition).
        let mixed = dart.clone().with_tag(ModTag::Condition {
            var: "NothingSetsThis".into(),
            negated: false,
            actor: None,
        });
        assert!(skill_name_gate(&mixed, &cfg, known).is_none());

        // Already matching main skill → no gate.
        let matching_cfg =
            pobr_calc::CalcConfig::new().with_skill_name(Some("release darts".into()));
        assert!(skill_name_gate(&dart, &matching_cfg, known).is_none());
    }
}
