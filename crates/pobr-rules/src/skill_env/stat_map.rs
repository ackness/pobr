//! Stat-map domain fetch points (engine-semantics layer): maps an effect's statSet
//! stats through the data engine's domain channels (primary / curse / debuff /
//! player-buff / global-only) into attributed `Modifier`s.
//!
//! Moved from `pobr-build`'s `stat_map.rs`: each function takes the catalog + an
//! optional Compare-mode record sink instead of `CalculationContext`, so the same
//! mapping can be reused without the orchestrator.

use pobr_data::catalog::SkillDamageStat;
use pobr_data::source::{ModifierSource, SourceId, SourceKind};

use crate::Modifier;
use crate::rules::skill_stats::{self, BuffSkill};
use crate::rules::stat_map_engine::{self, MappedItem, MappedOutcome, StatMapCatalog};
use crate::skill_env::EffectStats;

/// The statmap mapping channel.
///
/// A runtime enum rather than a cargo feature: a dual-run completes within a single
/// process, making reporting easy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StatMapMode {
    /// The data engine (`overlay/skill_stat_map.json` + `rules/stat_map_engine`).
    /// **Default**.
    #[default]
    Data,
    /// Observation comparison: the Data computation + recording a mapping outcome per
    /// stat (**output identical to Data**; pure observation that changes no computed
    /// result). Kept as a long-term comparison framework — config / parser dual-runs
    /// reuse the same pattern.
    Compare,
}

/// A single mapping-level outcome observation record produced by Compare mode (one per stat).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatMapCompareRecord {
    /// The stat's stable id.
    pub stat: String,
    /// The call site's label (skill / gem.<id>.qN / support id).
    pub label: String,
    /// Classification: `mapped` / `unsupported` / `unknown` (an observation of the data
    /// channel's outcome).
    pub classification: &'static str,
    /// Detail (the list of injected items / the Unsupported category).
    pub detail: String,
}

/// The Compare-mode record sink: `Some(&mut Vec)` collects observations, `None` = Data
/// mode (pure mapping, zero overhead). Bundled with the catalog so every fetch point
/// has a single context argument.
pub struct StatMapCtx<'a> {
    /// The stat-map catalog (`None` = old data pack; every channel misses entirely).
    pub catalog: Option<&'a StatMapCatalog>,
    /// The mapping channel mode.
    pub mode: StatMapMode,
    /// Whether the active data snapshot uses the 1.0 enemy rules.
    pub poe_1_0_enemy_rules: bool,
    /// Chance (%) to double consumed charge benefits for the currently mapped skill or supports.
    pub consumed_charge_benefit_double_chance: f64,
    /// The Compare-mode record sink (only written when `mode == Compare`).
    pub records: Option<&'a mut Vec<StatMapCompareRecord>>,
}

impl<'a> StatMapCtx<'a> {
    /// A data-mode context over an optional catalog (no observation records).
    pub fn data(catalog: Option<&'a StatMapCatalog>) -> Self {
        Self {
            catalog,
            mode: StatMapMode::Data,
            poe_1_0_enemy_rules: false,
            consumed_charge_benefit_double_chance: 0.0,
            records: None,
        }
    }

    /// Retain unresolved quality facts even when eligibility omits their payload.
    /// Multiple consumer channels can inspect the same effect; report each issue once.
    pub fn record_quality_issues(
        &mut self,
        effect_id: &str,
        quality: u32,
        issues: Vec<crate::skill_env::QualityApplicabilityIssue>,
    ) {
        if self.mode != StatMapMode::Compare {
            return;
        }
        let Some(records) = self.records.as_deref_mut() else {
            return;
        };
        for issue in issues {
            let record = StatMapCompareRecord {
                stat: issue.stat,
                label: format!("gem.{effect_id}.q{quality}"),
                classification: "unsupported",
                detail: format!("unsupported:quality-applicability: {}", issue.detail),
            };
            if !records.contains(&record) {
                records.push(record);
            }
        }
    }

    pub(super) fn record(
        &mut self,
        stat: &str,
        label: String,
        classification: &'static str,
        detail: String,
    ) {
        if self.mode != StatMapMode::Compare {
            return;
        }
        if let Some(records) = self.records.as_deref_mut() {
            records.push(StatMapCompareRecord {
                stat: stat.to_string(),
                label,
                classification,
                detail,
            });
        }
    }
}

/// Classifies one mapping outcome for Compare-mode recording (shared shape across the
/// domain fetch points): `mapped` (with the domain-prefixed injected list),
/// `unsupported:<category>`, or `None` (Mapped-empty / Unknown — not recorded).
fn classify_outcome(outcome: &MappedOutcome, domain: &str) -> Option<(&'static str, String)> {
    match outcome {
        MappedOutcome::Mapped(items) if !items.is_empty() => {
            let mut injected: Vec<(String, &'static str, f64)> = items
                .iter()
                .filter_map(|item| match item {
                    MappedItem::Modifier(m) => Some((
                        m.name.to_string(),
                        m.mod_type.as_trace_label(),
                        m.value.as_number().unwrap_or(0.0),
                    )),
                    MappedItem::SkillData { .. } => None,
                })
                .collect();
            injected.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            Some(("mapped", format!("{domain}={injected:?}")))
        }
        MappedOutcome::Unsupported(reason) => {
            Some(("unsupported", format!("unsupported:{}", reason.category())))
        }
        _ => None,
    }
}

/// Maps a set of resolved stats into modifiers attributed with `source_kind` — the
/// statmap channel's dispatch point: Data goes through
/// [`stat_map_engine::map_stat`]; Compare additionally records a mapping outcome
/// observation per stat (output identical to Data). Stats that can't be mapped
/// (Unsupported / Unknown) are silently skipped; zero values are skipped.
///
/// `effect_id`: the granted effect the stat belongs to, for per-statSet override
/// lookup. `set_key`: the decimal string of the **selected** statSet's vendor 1-based
/// export index; `None` = the engine automatically uses the default set "1" override.
pub fn mapped_stat_modifiers(
    ctx: &mut StatMapCtx<'_>,
    stats: &[pobr_data::catalog::SkillDamageStat],
    source_kind: SourceKind,
    label_prefix: &str,
    effect_id: &str,
    set_key: Option<&str>,
) -> Vec<Modifier> {
    mapped_stat_modifiers_observed(
        ctx,
        stats,
        source_kind,
        label_prefix,
        effect_id,
        set_key,
        |_, _| true,
    )
}

/// Map each effect stat once after adding its level and quality contributions.
/// A quality-bearing total keeps its gem-quality source and its base source as
/// parent; raw text records both values, rather than claiming an additive delta
/// for a MORE modifier whose tags may scale it later.
pub fn mapped_effect_stat_modifiers(
    ctx: &mut StatMapCtx<'_>,
    stats: &EffectStats,
    source: SourceId,
    effect_id: &str,
    set_key: Option<&str>,
    quality: u32,
) -> Vec<Modifier> {
    mapped_effect_stat_modifiers_observed(
        ctx,
        stats,
        source,
        effect_id,
        set_key,
        quality,
        |_, _| true,
    )
}

/// Observe each full mapping outcome before deciding whether its modifiers apply.
pub(super) fn mapped_effect_stat_modifiers_observed(
    ctx: &mut StatMapCtx<'_>,
    stats: &EffectStats,
    source: SourceId,
    effect_id: &str,
    set_key: Option<&str>,
    quality: u32,
    mut observe: impl FnMut(&SkillDamageStat, &MappedOutcome) -> bool,
) -> Vec<Modifier> {
    let mut mods = Vec::new();
    let quality_label = format!("gem.{effect_id}.q{quality}");
    let merged = stats.merged();
    for stat in &merged {
        let quality_value: f64 = stats
            .quality
            .iter()
            .filter(|row| row.stat == stat.stat)
            .map(|row| row.value)
            .sum();
        let (kind, label) = if quality_value != 0.0 {
            (SourceKind::GemQuality, quality_label.as_str())
        } else {
            (source.kind.clone(), source.id.as_str())
        };
        let mut mapped = mapped_stat_modifiers_with_siblings(
            ctx,
            std::slice::from_ref(stat),
            &merged,
            kind,
            label,
            effect_id,
            set_key,
            &mut observe,
        );
        if quality_value != 0.0 {
            let origin = ModifierSource::new(SourceId::new(
                SourceKind::GemQuality,
                format!("{quality_label}.{}", stat.stat),
            ))
            .with_parent(SourceId::new(
                source.kind.clone(),
                format!("{}.{}", source.id, stat.stat),
            ))
            .with_raw_text(format!(
                "{quality_label} {} (base {} + quality {quality_value} = {})",
                stat.stat,
                stat.value - quality_value,
                stat.value
            ));
            mapped = mapped
                .into_iter()
                .map(|modifier| modifier.with_origin(origin.clone()))
                .collect();
        }
        mods.extend(mapped);
    }
    mods
}

/// Shares the actual primary mapping outcome with a scoped payload observer.
/// Callers that only retain a subset of the mapped modifiers must not attach
/// whole-payload limits here (for example, non-main exposure support ingestion).
pub(super) fn mapped_stat_modifiers_observed(
    ctx: &mut StatMapCtx<'_>,
    stats: &[pobr_data::catalog::SkillDamageStat],
    source_kind: SourceKind,
    label_prefix: &str,
    effect_id: &str,
    set_key: Option<&str>,
    observe: impl FnMut(&pobr_data::catalog::SkillDamageStat, &MappedOutcome) -> bool,
) -> Vec<Modifier> {
    mapped_stat_modifiers_with_siblings(
        ctx,
        stats,
        stats,
        source_kind,
        label_prefix,
        effect_id,
        set_key,
        observe,
    )
}

#[allow(clippy::too_many_arguments)]
fn mapped_stat_modifiers_with_siblings(
    ctx: &mut StatMapCtx<'_>,
    stats: &[pobr_data::catalog::SkillDamageStat],
    siblings: &[pobr_data::catalog::SkillDamageStat],
    source_kind: SourceKind,
    label_prefix: &str,
    effect_id: &str,
    set_key: Option<&str>,
    mut observe: impl FnMut(&pobr_data::catalog::SkillDamageStat, &MappedOutcome) -> bool,
) -> Vec<Modifier> {
    let mut mods = Vec::new();
    for ds in stats {
        if ds.value == 0.0 {
            continue;
        }
        // The engine's own definition of a stat comes first; the extracted
        // stat map is consulted only for the stats it does not define.
        let native = match (effect_id, set_key, ds.stat.as_str()) {
            // The Life Flask skill repeats this stat on Blood Ground. Only
            // the first set consumes Life as the base of a physical hit.
            (
                "TriggeredBloodNovaFromLifeFlaskPlayer",
                None | Some("1"),
                "support_blood_nova_%_of_current_life_consumed",
            ) => Some(skill_stats::blood_nova_damage(ds.value)),
            (
                _,
                _,
                stat @ ("active_skill_requires_X_glory" | "support_glory_required_+%_final"),
            ) if ctx.poe_1_0_enemy_rules => {
                use pobr_data::modifier::ModType;
                let kind = if stat == "active_skill_requires_X_glory" {
                    ModType::Base
                } else {
                    ModType::More
                };
                Some(vec![Modifier::number("SkillGloryRequired", kind, ds.value)])
            }
            (
                "SupportFreshClipPlayer",
                Some("1"),
                "support_damage_+%_final_per_crossbow_bolt_reloaded_in_past_8_seconds",
            ) if ctx.poe_1_0_enemy_rules => Some(vec![
                Modifier::number("Damage", pobr_data::modifier::ModType::More, ds.value).with_tag(
                    crate::ModTag::multiplier("BoltsReloadedPastEightSeconds", 1.0, None),
                ),
            ]),
            (
                "SupportFreshClipPlayerTwo",
                Some("1"),
                "support_damage_+%_final_per_crossbow_bolt_reloaded_in_past_4_seconds",
            ) if ctx.poe_1_0_enemy_rules => Some(vec![
                Modifier::number("Damage", pobr_data::modifier::ModType::More, ds.value).with_tag(
                    crate::ModTag::multiplier("BoltsReloadedPastFourSeconds", 1.0, None),
                ),
            ]),
            (
                "GlacialCascadePlayer",
                Some("2"),
                "active_skill_consume_enemy_freeze_to_gain_damage_+%_final",
            ) if ctx.poe_1_0_enemy_rules => Some(vec![
                Modifier::number("Damage", pobr_data::modifier::ModType::More, ds.value)
                    .with_tag(crate::ModTag::condition("Effective", false))
                    .with_tag(crate::ModTag::condition("EnemyFrozen", false)),
            ]),
            // Frostfire (1.0): `ignite_effect_+%_final_against_frozen_enemies`
            // (25%) and `support_frostfire_ignite_effect_+%_final_per_freeze_consumption`
            // (25%) combine additively into one MORE multiplier via
            // `FrostfireIgniteBonusUnits = N + 1` (`prepare.rs`). Suppress the
            // paired equal base stat here so it neither applies at 0 consumed
            // Freezes nor multiplies separately.
            (_, _, "ignite_effect_+%_final_against_frozen_enemies")
                if ctx.poe_1_0_enemy_rules
                    && siblings.iter().any(|other| {
                        other.stat
                            == "support_frostfire_ignite_effect_+%_final_per_freeze_consumption"
                            && (other.value - ds.value).abs() < 1e-9
                    }) =>
            {
                Some(Vec::new())
            }
            // Skills that suppress `base_skill_show_average_damage_instead_of_dps`
            // so the panel reports DPS rather than average hit.
            (
                "CometPlayer" | "ShieldChargePlayer" | "SuperchargedSlamPlayer",
                None | Some("1" | "2"),
                "base_skill_show_average_damage_instead_of_dps",
            )
            | (
                "ExplosiveGrenadePlayer" | "FlickerStrikePlayer",
                None | Some("1"),
                "base_skill_show_average_damage_instead_of_dps",
            )
            | ("SpearfieldPlayer", Some("2"), "base_skill_show_average_damage_instead_of_dps") => {
                Some(Vec::new())
            }
            // Scoped radius overrides: secondary/tertiary radii act as the
            // primary radius on Acidic Concoction's cloud and Earthquake's
            // aftershock, while Blasphemy's radius is an extra-radius bonus.
            (
                "AcidicConcoctionPlayer",
                Some("2"),
                "active_skill_base_secondary_area_of_effect_radius",
            )
            | ("EarthquakePlayer", Some("2"), "active_skill_base_tertiary_area_of_effect_radius") => {
                Some(vec![Modifier::number(
                    "SkillAreaRadiusBase",
                    pobr_data::modifier::ModType::Base,
                    ds.value,
                )])
            }
            (
                "SupportBlasphemyPlayer",
                None | Some("1"),
                "active_skill_base_area_of_effect_radius",
            ) => Some(vec![Modifier::number(
                "SkillAreaRadiusExtra",
                pobr_data::modifier::ModType::Base,
                ds.value,
            )]),
            // Preserve per-stat-set override until W9-3c adopts it natively.
            (
                "SummonSpiralingConspiracyPlayer",
                None | Some("1"),
                "base_skill_area_of_effect_+%",
            ) => None,
            _ => crate::rules::spell_hits::modifiers(effect_id, set_key, &ds.stat, ds.value)
                .or_else(|| {
                    skill_stats::skill_modifiers_with_charge_benefit(
                        &ds.stat,
                        ds.value,
                        ctx.consumed_charge_benefit_double_chance,
                    )
                }),
        };
        let outcome = match (native, ctx.catalog) {
            (Some(modifiers), _) => MappedOutcome::Mapped(
                modifiers
                    .into_iter()
                    .map(|modifier| MappedItem::Modifier(Box::new(modifier)))
                    .collect(),
            ),
            (None, Some(catalog)) => {
                stat_map_engine::map_stat(catalog, effect_id, set_key, &ds.stat, ds.value)
            }
            (None, None) => MappedOutcome::Unknown,
        };
        let outcome = match outcome {
            MappedOutcome::Unknown if skill_stats::is_ignored_display_or_control_stat(&ds.stat) => {
                MappedOutcome::Mapped(Vec::new())
            }
            other => other,
        };
        if ctx.mode == StatMapMode::Compare && ctx.records.is_some() {
            let (classification, detail) = match &outcome {
                MappedOutcome::Mapped(items) if items.is_empty() => {
                    ("mapped", "data=[]".to_string())
                }
                MappedOutcome::Mapped(_) | MappedOutcome::Unsupported(_) => {
                    classify_outcome(&outcome, "data").expect("nonempty or unsupported outcome")
                }
                MappedOutcome::Unknown => ("unknown", String::new()),
            };
            ctx.record(&ds.stat, label_prefix.to_string(), classification, detail);
        }
        if !observe(ds, &outcome) {
            continue;
        }
        let MappedOutcome::Mapped(items) = outcome else {
            continue;
        };
        for item in items {
            let modifier = match item {
                MappedItem::Modifier(modifier) => *modifier,
                MappedItem::SkillData { key, value } => {
                    let name = match key.as_str() {
                        "duration" => "SkillDurationBase",
                        "durationSecondary" => "SkillDurationSecondaryBase",
                        "auraDuration" => "SkillAuraDurationBase",
                        "reserveDuration" => "SkillReserveDurationBase",
                        _ => continue,
                    };
                    Modifier::number(name, pobr_data::modifier::ModType::Base, value)
                }
            };
            let origin = ModifierSource::new(SourceId::new(
                source_kind.clone(),
                format!("{label_prefix}.{}", ds.stat),
            ))
            .with_raw_text(format!("{label_prefix} {} ({})", ds.stat, ds.value));
            mods.push(modifier.with_origin(origin));
        }
    }
    mods
}

pub(super) enum SupportStatLimit<'a> {
    Unmodeled(&'static str),
    Conditional {
        skipped: stat_map_engine::UnsupportedReason,
        primary: &'a stat_map_engine::UnsupportedReason,
    },
}

impl std::fmt::Display for SupportStatLimit<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unmodeled(reason) => f.write_str(reason),
            Self::Conditional { skipped, primary } => {
                write!(f, "conditional numerical effect not modeled ({skipped:?}")?;
                if skipped != *primary {
                    write!(f, "; primary mapping {primary:?}")?;
                }
                f.write_str(")")
            }
        }
    }
}

/// Only established missing mechanics qualify; Unknown also contains controls
/// and stats consumed outside the primary modifier mapping.
pub(super) fn support_stat_limit<'a>(
    catalog: Option<&StatMapCatalog>,
    effect_id: &str,
    set_key: Option<&str>,
    stat: &pobr_data::catalog::SkillDamageStat,
    outcome: &'a MappedOutcome,
) -> Option<SupportStatLimit<'a>> {
    // The engine's own definition of a stat counts as modelled, whatever the extracted map could not express: the
    // player-buff table applies it (Fork's damage once the projectile has forked), so there is no skipped number.
    if skill_stats::player_buff_modifiers(&stat.stat, stat.value, BuffSkill::default()).is_some() {
        return None;
    }
    match outcome {
        MappedOutcome::Unknown if stat.value.is_finite() && stat.value != 0.0 => {
            match stat.stat.as_str() {
                // Pinned gem_stat_descriptions.lua entry 618 specifies maximum
                // pools. No on-use loss consumer exists; this is not a skill cost.
                "lose_%_of_life_es_and_mana_when_skill_is_used" => {
                    Some(SupportStatLimit::Unmodeled(
                        "on-use loss of maximum Life, Mana and Energy Shield not modeled",
                    ))
                }
                // Entry 764 calls this Life sacrifice, not maximum-pool loss.
                "sacrifice_%_life_on_skill_use" => Some(SupportStatLimit::Unmodeled(
                    "on-use Life sacrifice not modeled",
                )),
                "support_chain_reaction_damage_+%_final_per_trap_in_stealth_trigger_sequence" => {
                    Some(SupportStatLimit::Unmodeled(
                        "support Chain Reaction stealth-sequence trap damage bonus not modeled",
                    ))
                }
                _ => None,
            }
        }
        MappedOutcome::Unsupported(primary) => {
            skipped_support_condition(catalog?, effect_id, set_key, stat)
                .map(|skipped| SupportStatLimit::Conditional { skipped, primary })
        }
        _ => None,
    }
}

/// Confirms a skipped primary conditional number, not an unknown/control stat.
/// GlobalEffect mods belong to curse/debuff/player-buff consumers; LIST payloads
/// include supported gem levels and minion Life, and skill_data/flags have their
/// own consumers. None of those shapes establish a primary numerical limit.
fn skipped_support_condition(
    catalog: &StatMapCatalog,
    effect_id: &str,
    set_key: Option<&str>,
    stat: &pobr_data::catalog::SkillDamageStat,
) -> Option<stat_map_engine::UnsupportedReason> {
    let entry = catalog.lookup(effect_id, set_key, &stat.stat)?;
    if entry.unextractable || entry.skill_flag.is_some() || !stat.value.is_finite() {
        return None;
    }
    let value = stat_map_engine::merged_stat_value(
        entry.div,
        entry.mult,
        entry.base,
        entry.value,
        stat.value,
    );
    entry.mods.iter().find_map(|element| {
        skipped_conditional_number(element, value, stat.value, &catalog.skill_type_table)
    })
}

fn skipped_conditional_number(
    element: &pobr_data::catalog::stat_map::StatMapMod,
    value: f64,
    stat_value: f64,
    skill_type_table: &pobr_data::skill::SkillTypeTable,
) -> Option<stat_map_engine::UnsupportedReason> {
    use pobr_data::catalog::stat_map::StatMapValue;

    if element.scalar.is_some() {
        return None;
    }
    if element.kind == "group" {
        let literal = match &element.value {
            Some(StatMapValue::Number(value)) => Some(*value),
            Some(_) => return None,
            None => None,
        };
        let value = stat_map_engine::merged_stat_value(
            element.div,
            element.mult,
            element.base,
            literal,
            stat_value,
        );
        return element.mods.iter().find_map(|nested| {
            skipped_conditional_number(nested, value, stat_value, skill_type_table)
        });
    }
    if element.kind != "mod"
        || !matches!(
            element.mod_type.as_deref(),
            Some("BASE" | "INC" | "MORE" | "OVERRIDE" | "CHANCE")
        )
        || value == 0.0
        || !value.is_finite()
        || stat_map_engine::is_global_effect(element)
    {
        return None;
    }
    let reason = element.tags.iter().find_map(|tag| {
        let Some(StatMapValue::Text(kind)) = tag.get("type") else {
            return None;
        };
        if !matches!(
            kind.as_str(),
            "Condition"
                | "ActorCondition"
                | "StatThreshold"
                | "MultiplierThreshold"
                | "SkillType"
                | "DistanceRamp"
                | "PerStat"
                | "Multiplier"
        ) {
            return None;
        }
        // The primary mapper stops at its first failure. Inspecting this tag
        // (not remapping the stat) prevents an unrelated routed sibling from
        // masking a later unsupported conditional number in the skipped entry.
        stat_map_engine::unsupported_tag_reason(tag, skill_type_table)
    })?;
    let name = element.name.as_deref()?;
    stat_map_engine::translated_mod_name_parts(name, &element.flags, &element.keyword_flags)
        .ok()
        .map(|_| reason)
}

/// The curse-effect mod fetch point: maps every stat in a curse skill's statset,
/// through [`stat_map_engine::map_curse_stat`] (the curse domain's data channel), into
/// a list of **enemy-side** modifiers (BuffSpec.mods payload, consumed by buff_pass's
/// curse path).
///
/// - Attribution: `(SkillGem, "curse.<skill_id>.<stat>")`, buff_pass scaling preserves origin;
/// - Visibility: Compare mode records each stat's curse payload as `mapped` /
///   `unsupported:<category>` (label = `curse.<skill_id>`); `Mapped(empty)` / `Unknown`
///   aren't recorded. Data mode silently skips.
///
/// Each stat is read with its quality added, as one value: a rule may also
/// read the skill's other stats (a maximum), which it sees as totals too.
/// The engine's own rules ([`skill_stats::curse_modifiers`]) come first; the
/// extracted map is consulted only for the stats they do not define, and
/// without a catalog (old data pack) those miss entirely.
pub fn curse_stat_modifiers(
    ctx: &mut StatMapCtx<'_>,
    stats: &EffectStats,
    skill_id: &str,
    set_key: Option<&str>,
) -> Vec<Modifier> {
    curse_stat_modifiers_owned(ctx, stats, skill_id, set_key, false)
}

pub(super) fn minion_curse_stat_modifiers(
    ctx: &mut StatMapCtx<'_>,
    stats: &EffectStats,
    skill_id: &str,
    set_key: Option<&str>,
) -> Vec<Modifier> {
    curse_stat_modifiers_owned(ctx, stats, skill_id, set_key, true)
}

fn curse_stat_modifiers_owned(
    ctx: &mut StatMapCtx<'_>,
    stats: &EffectStats,
    skill_id: &str,
    set_key: Option<&str>,
    minion: bool,
) -> Vec<Modifier> {
    let merged = stats.merged();
    let mut mods = Vec::new();
    for ds in &merged {
        if ds.value == 0.0 {
            continue;
        }
        let native = if minion {
            skill_stats::minion_curse_modifiers(&ds.stat, ds.value, &merged)
        } else {
            skill_stats::curse_modifiers(&ds.stat, ds.value, &merged)
        };
        let outcome = if let Some(modifiers) = native {
            MappedOutcome::Mapped(
                modifiers
                    .into_iter()
                    .map(|modifier| MappedItem::Modifier(Box::new(modifier)))
                    .collect(),
            )
        } else if let Some(name) = skill_stats::unmodeled_curse_payload_name(&ds.stat) {
            MappedOutcome::Unsupported(stat_map_engine::UnsupportedReason::UnknownModName(
                name.to_string(),
            ))
        } else if let Some(catalog) = ctx.catalog {
            stat_map_engine::map_curse_stat(catalog, skill_id, set_key, &ds.stat, ds.value)
        } else {
            MappedOutcome::Unknown
        };
        if let Some((classification, detail)) = classify_outcome(&outcome, "curse") {
            ctx.record(
                &ds.stat,
                format!("curse.{skill_id}"),
                classification,
                detail,
            );
        }
        let MappedOutcome::Mapped(items) = outcome else {
            continue;
        };
        for item in items {
            let MappedItem::Modifier(modifier) = item else {
                continue;
            };
            let origin = ModifierSource::new(SourceId::new(
                SourceKind::SkillGem,
                format!("curse.{skill_id}.{}", ds.stat),
            ))
            .with_raw_text(format!("curse {skill_id} {} ({})", ds.stat, ds.value));
            mods.push(modifier.with_origin(origin));
        }
    }
    mods
}

/// The debuff-effect mod fetch point: maps every stat in a debuff skill's statset,
/// through [`stat_map_engine::map_debuff_stat`] (the debuff domain's data channel),
/// into a list of **enemy-side** modifiers. Isomorphic to [`curse_stat_modifiers`].
pub fn debuff_stat_modifiers(
    ctx: &mut StatMapCtx<'_>,
    stats: &EffectStats,
    skill_id: &str,
    set_key: Option<&str>,
) -> Vec<Modifier> {
    let merged = stats.merged();
    let mut mods = Vec::new();
    for ds in &merged {
        if ds.value == 0.0 {
            continue;
        }
        let outcome = match (
            skill_stats::debuff_modifiers(&ds.stat, ds.value),
            ctx.catalog,
        ) {
            (Some(modifiers), _) => MappedOutcome::Mapped(
                modifiers
                    .into_iter()
                    .map(|modifier| MappedItem::Modifier(Box::new(modifier)))
                    .collect(),
            ),
            (None, Some(catalog)) => {
                stat_map_engine::map_debuff_stat(catalog, skill_id, set_key, &ds.stat, ds.value)
            }
            (None, None) => MappedOutcome::Unknown,
        };
        if let Some((classification, detail)) = classify_outcome(&outcome, "debuff") {
            ctx.record(
                &ds.stat,
                format!("debuff.{skill_id}"),
                classification,
                detail,
            );
        }
        let MappedOutcome::Mapped(items) = outcome else {
            continue;
        };
        for item in items {
            let MappedItem::Modifier(modifier) = item else {
                continue;
            };
            let origin = ModifierSource::new(SourceId::new(
                SourceKind::SkillGem,
                format!("debuff.{skill_id}.{}", ds.stat),
            ))
            .with_raw_text(format!("debuff {skill_id} {} ({})", ds.stat, ds.value));
            mods.push(modifier.with_origin(origin));
        }
    }
    mods
}

/// Whether a stat snapshot has a debuff exposure payload — purely read-only (doesn't
/// record into Compare; the same stat is already recorded by the Debuff branch).
pub fn has_debuff_payload(
    catalog: Option<&StatMapCatalog>,
    stats: &EffectStats,
    skill_id: &str,
    set_key: Option<&str>,
) -> bool {
    stats.merged().into_iter().any(|ds| {
        if ds.value == 0.0 {
            return false;
        }
        if let Some(modifiers) = skill_stats::debuff_modifiers(&ds.stat, ds.value) {
            return !modifiers.is_empty();
        }
        let Some(catalog) = catalog else {
            return false;
        };
        matches!(
            stat_map_engine::map_debuff_stat(catalog, skill_id, set_key, &ds.stat, ds.value),
            MappedOutcome::Mapped(items) if !items.is_empty()
        )
    })
}

/// Whether an effect's stat set can inflict Exposure of this element (any element
/// when unspecified). The configured enemy state supplies prior application.
pub fn has_exposure_inflict_stats(
    catalog: Option<&StatMapCatalog>,
    stats: &EffectStats,
    skill_id: &str,
    set_key: Option<&str>,
    element: Option<&str>,
) -> bool {
    stats.all().any(|ds| {
        ds.value != 0.0
            && (skill_stats::inflicts_exposure(&ds.stat, element)
                || stat_map_engine::has_exposure_inflict_payload(
                    catalog, skill_id, set_key, &ds.stat, element,
                ))
    })
}

/// The player-side buff mod fetch point: maps every stat in a buff granted effect's
/// (support / aura skill) statset, through
/// [`stat_map_engine::map_player_buff_stat`] (the buff domain's data channel), into a
/// list of **player-side** modifiers. Isomorphic to [`curse_stat_modifiers`].
///
/// Same-named stats are added together first (matching vendor CalcTools.lua:138-200's
/// `stats[stat] += value`: when the quality segment and level segment share a name,
/// they're unified before a mod is built). Without merging, two mods with the same
/// (name/type/flags/tags) would result, and buff_pass's merge_buff "same-name keeps
/// the stronger one" would drop the smaller — Elemental Conflux's q20 quality segment
/// +10 used to get silently swallowed this way.
pub fn player_buff_stat_modifiers(
    ctx: &mut StatMapCtx<'_>,
    stats: &EffectStats,
    skill_id: &str,
    set_key: Option<&str>,
    skill: BuffSkill,
) -> Vec<Modifier> {
    player_buff_stat_modifiers_by_stat(ctx, stats, skill_id, set_key, skill)
        .into_iter()
        .map(|(_, modifier)| modifier)
        .collect()
}

/// [`player_buff_stat_modifiers`], each modifier with the stat it came from.
pub fn player_buff_stat_modifiers_by_stat(
    ctx: &mut StatMapCtx<'_>,
    stats: &EffectStats,
    skill_id: &str,
    set_key: Option<&str>,
    skill: BuffSkill,
) -> Vec<(String, Modifier)> {
    let mut merged: Vec<(String, f64)> = Vec::new();
    for ds in stats.all() {
        match merged.iter_mut().find(|(stat, _)| *stat == ds.stat) {
            Some((_, value)) => *value += ds.value,
            None => merged.push((ds.stat.clone(), ds.value)),
        }
    }
    let mut mods = Vec::new();
    for (stat, value) in &merged {
        if *value == 0.0 {
            continue;
        }
        // The engine's own definition of a stat comes first; the extracted
        // stat map is consulted only for the stats it does not define.
        let native = skill_stats::player_buff_modifiers(stat, *value, skill);
        let catalog = if native.is_some() { None } else { ctx.catalog };
        let outcome = match (native, catalog) {
            (Some(modifiers), _) => MappedOutcome::Mapped(
                modifiers
                    .into_iter()
                    .map(|modifier| MappedItem::Modifier(Box::new(modifier)))
                    .collect(),
            ),
            (None, Some(catalog)) => {
                stat_map_engine::map_player_buff_stat(catalog, skill_id, set_key, stat, *value)
            }
            (None, None) => MappedOutcome::Unknown,
        };
        if let Some((classification, detail)) = classify_outcome(&outcome, "buff") {
            ctx.record(stat, format!("buff.{skill_id}"), classification, detail);
        }
        // An entry that maps in part reads as mapped; the rejected parts are
        // recorded too, so the half that was dropped is not invisible.
        if let Some(catalog) = catalog
            && ctx.mode == StatMapMode::Compare
        {
            for reason in stat_map_engine::player_buff_rejected_elements(
                catalog, skill_id, set_key, stat, *value,
            ) {
                ctx.record(
                    stat,
                    format!("buff.{skill_id}"),
                    "unsupported",
                    format!("unsupported:{} (part of the entry)", reason.category()),
                );
            }
        }
        let MappedOutcome::Mapped(items) = outcome else {
            continue;
        };
        for item in items {
            let MappedItem::Modifier(modifier) = item else {
                continue;
            };
            let origin = ModifierSource::new(SourceId::new(
                SourceKind::SkillGem,
                format!("buff.{skill_id}.{stat}"),
            ))
            .with_raw_text(format!("buff {skill_id} {stat} ({value})"));
            mods.push((stat.clone(), modifier.with_origin(origin)));
        }
    }
    mods
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CalcConfig, ModDb};
    use pobr_data::prelude::{ModName, ModType};

    fn stat(id: &str, value: f64) -> SkillDamageStat {
        SkillDamageStat {
            stat: id.into(),
            value,
        }
    }

    /// Predator's Mark at 20 quality: its quality adds 1 to the 3% per
    /// minion in Presence and 15 to the maximum of 45%. The mark reads the
    /// totals, as one modifier of 4% up to 60%.
    #[test]
    fn a_curse_reads_each_stat_with_its_quality_added() {
        const PER_MINION: &str = "skill_wolf_mark_damage_taken_+%_per_nearby_enemy";
        const MAXIMUM: &str = "skill_wolf_mark_damage_taken_+%_cap";
        let stats = EffectStats {
            base: vec![stat(PER_MINION, 3.0), stat(MAXIMUM, 45.0)],
            quality: vec![stat(PER_MINION, 1.0), stat(MAXIMUM, 15.0)],
        };
        let mods = curse_stat_modifiers(
            &mut StatMapCtx::data(None),
            &stats,
            "WolfPounceMarkPlayer",
            None,
        );
        assert_eq!(mods.len(), 1);
        assert_eq!(mods[0].value.as_number(), Some(4.0));
        let mut db = ModDb::new();
        db.add_list(mods);
        let taken = |count: f64| {
            let cfg = CalcConfig::new().with_multiplier("MinionPresenceCount", count);
            db.sum(ModType::Inc, &cfg, &[ModName::from("DamageTaken")])
        };
        assert_eq!(taken(7.0), 28.0);
        assert_eq!(taken(20.0), 60.0);
    }

    /// Oil Barrage at 20 quality: its Oil's 20 Exposure and the quality's 5
    /// are one debuff of 25 on each elemental Resistance (the strongest
    /// Exposure applies, so two modifiers would lose the quality).
    #[test]
    fn a_debuff_reads_each_stat_with_its_quality_added() {
        const OIL: &str = "skill_base_oil_exposure_-_to_total_elemental_resistance";
        let stats = EffectStats {
            base: vec![stat(OIL, 20.0)],
            quality: vec![stat(OIL, 5.0)],
        };
        let mods = debuff_stat_modifiers(
            &mut StatMapCtx::data(None),
            &stats,
            "OilBarragePlayer",
            None,
        );
        let exposures: Vec<_> = mods
            .iter()
            .map(|m| (m.name.as_str(), m.value.as_number()))
            .collect();
        assert_eq!(
            exposures,
            vec![
                ("FireExposure", Some(25.0)),
                ("ColdExposure", Some(25.0)),
                ("LightningExposure", Some(25.0)),
            ]
        );
        // The skill itself reads nothing from the stat.
        assert_eq!(skill_stats::skill_modifiers(OIL, 20.0), Some(Vec::new()));
        // Native skill_stats debuffs also report a debuff payload without a catalog.
        assert!(has_debuff_payload(None, &stats, "OilBarragePlayer", None));
        let cancelled = EffectStats {
            base: vec![stat(OIL, 20.0)],
            quality: vec![stat(OIL, -20.0)],
        };
        assert!(!has_debuff_payload(
            None,
            &cancelled,
            "OilBarragePlayer",
            None
        ));
        assert!(
            debuff_stat_modifiers(
                &mut StatMapCtx::data(None),
                &cancelled,
                "OilBarragePlayer",
                None
            )
            .is_empty()
        );
    }

    #[test]
    fn catalog_debuff_merges_base_and_quality_and_skips_zero_total() {
        const EXPOSURE: &str = "active_skill_fire_exposure_magnitude";
        let catalog = StatMapCatalog::new(
            serde_json::from_str(
                r#"{
              "global": {
                "active_skill_fire_exposure_magnitude": {
                  "mods": [
                    {
                      "kind": "mod",
                      "name": "FireExposure",
                      "mod_type": "BASE",
                      "tags": [{ "type": "GlobalEffect", "effectType": "Debuff" }]
                    }
                  ]
                }
              },
              "per_stat_set": {}
            }"#,
            )
            .expect("parse StatMapCatalog"),
        );

        // Base 20 + quality 5 must merge into ONE FireExposure BASE 25 modifier.
        let merged = EffectStats {
            base: vec![stat(EXPOSURE, 20.0)],
            quality: vec![stat(EXPOSURE, 5.0)],
        };
        assert!(has_debuff_payload(
            Some(&catalog),
            &merged,
            "FrostBombPlayer",
            None
        ));
        let mods = debuff_stat_modifiers(
            &mut StatMapCtx::data(Some(&catalog)),
            &merged,
            "FrostBombPlayer",
            None,
        );
        assert_eq!(mods.len(), 1);
        assert_eq!(mods[0].name.as_str(), "FireExposure");
        assert_eq!(mods[0].value.as_number(), Some(25.0));

        // Base 20 + quality -20 cancel to 0 -> no modifiers and has_debuff_payload == false.
        let cancelled = EffectStats {
            base: vec![stat(EXPOSURE, 20.0)],
            quality: vec![stat(EXPOSURE, -20.0)],
        };
        assert!(!has_debuff_payload(
            Some(&catalog),
            &cancelled,
            "FrostBombPlayer",
            None
        ));
        assert!(
            debuff_stat_modifiers(
                &mut StatMapCtx::data(Some(&catalog)),
                &cancelled,
                "FrostBombPlayer",
                None,
            )
            .is_empty()
        );
    }

    #[test]
    fn ignored_display_and_control_stats_classify_as_mapped_only_after_catalog_miss() {
        let catalog = StatMapCatalog::new(
            serde_json::from_str(
                r#"{
              "global": {},
              "per_stat_set": {
                "TriggeredLightningDetonateDeadPlayer": {
                  "1": {
                    "skill_specific_stat_description_mode": {
                      "div": 100.0,
                      "mods": [
                        {
                          "kind": "skill_data",
                          "name": "SkillData",
                          "mod_type": "LIST",
                          "value": { "key": "duration" }
                        }
                      ]
                    }
                  }
                }
              }
            }"#,
            )
            .expect("parse StatMapCatalog"),
        );

        let mut records = Vec::new();
        let mut ctx = StatMapCtx {
            catalog: Some(&catalog),
            mode: StatMapMode::Compare,
            poe_1_0_enemy_rules: true,
            consumed_charge_benefit_double_chance: 0.0,
            records: Some(&mut records),
        };
        let stats = [
            stat("quality_display_supercharged_slam_is_gem", 1.0),
            stat("cannot_gain_power_charges_during_skill", 1.0),
            stat("cast_speed_modifiers_apply_to_over_time_cost", 1.0),
            stat("skill_specific_stat_description_mode", 2.0),
            stat("support_hourglass_display_cooldown_time_ms", 10000.0),
            stat("lightning_burst_display", 1.0),
            stat("display_skill_poisons_without_hit", 1.0),
            stat("terrain_arrow_attachment_chance_reduction_+%", 50.0),
        ];
        let mods = mapped_stat_modifiers(
            &mut ctx,
            &stats,
            SourceKind::SkillGem,
            "skill",
            "FlameblastPlayer",
            Some("1"),
        );
        assert!(mods.is_empty());
        let status = |id: &str| {
            records
                .iter()
                .find(|r| r.stat == id)
                .map(|r| (r.classification, r.detail.as_str()))
        };
        for ignored in [
            "quality_display_supercharged_slam_is_gem",
            "cannot_gain_power_charges_during_skill",
            "cast_speed_modifiers_apply_to_over_time_cost",
            "skill_specific_stat_description_mode",
            "support_hourglass_display_cooldown_time_ms",
            "lightning_burst_display",
        ] {
            assert_eq!(status(ignored), Some(("mapped", "data=[]")), "{ignored}");
        }
        // Mechanical/unmodelled stats remain visible as unknown.
        assert_eq!(
            status("display_skill_poisons_without_hit"),
            Some(("unknown", ""))
        );
        assert_eq!(
            status("terrain_arrow_attachment_chance_reduction_+%"),
            Some(("unknown", ""))
        );

        // A skill-specific catalog override still wins over the ignored fallback.
        let mut override_records = Vec::new();
        let mut override_ctx = StatMapCtx {
            catalog: Some(&catalog),
            mode: StatMapMode::Compare,
            poe_1_0_enemy_rules: true,
            consumed_charge_benefit_double_chance: 0.0,
            records: Some(&mut override_records),
        };
        let override_mods = mapped_stat_modifiers(
            &mut override_ctx,
            &[stat("skill_specific_stat_description_mode", 250.0)],
            SourceKind::SkillGem,
            "skill",
            "TriggeredLightningDetonateDeadPlayer",
            Some("1"),
        );
        assert_eq!(override_mods.len(), 1);
        assert_eq!(override_mods[0].name.as_str(), "SkillDurationBase");
        assert_eq!(override_mods[0].value.as_number(), Some(2.5));
    }
}
