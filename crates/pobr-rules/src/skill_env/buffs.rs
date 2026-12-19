//! Buff/spirit semantics (engine-semantics layer): herald name enumeration, buff name
//! derivation, Mark self-offensive buffs, and Spirit reservation aggregation.
//!
//! Moved from `pobr-build`'s `skill/buffs.rs`. The context-dependent spec builders
//! (`buff_skill_specs`/`support_buff_specs`/`warcry_skill_specs`) stay in the
//! orchestrator for now because they emit `Compare`-mode observation records through
//! `CalculationContext`.

use pobr_data::modifier::ModType;
use pobr_data::source::{ModifierSource, SourceId, SourceKind};

use crate::Modifier;
use crate::skill_env::buff_stat_map::map_self_buff_offensive_stat;
use crate::skill_env::lookup::{EffectLookup, MinionLookup, SocketGroupView, StatSetLookup};
use crate::skill_env::mods::GemPropertyBonus;
use crate::skill_env::resolve::GemPropertyLookup;

/// The buff display names of all **herald active skills** among the enabled groups
/// (deduplicated by name, deterministically sorted).
///
/// Matches vendor (CalcPerform.lua:1792-1805): walks activeSkillList, and for every
/// `skillTypes[SkillType.Herald]` skill whose skillName hasn't been counted yet, records
/// its name into heraldList. The display name is derived from [`buff_skill_name`]'s
/// snake_case form, with connector words (of/the) kept lowercase to match vendor's
/// `buff.name:gsub(" ","")` condition naming ("Herald of Plague" →
/// `AffectedByHeraldofPlague`, matching the shape of oracle condVars).
pub fn herald_skill_names(groups: &dyn SocketGroupView, data: &dyn EffectLookup) -> Vec<String> {
    use std::collections::BTreeSet;
    let mut names: BTreeSet<String> = BTreeSet::new();
    groups.for_each_enabled_group(&mut |group| {
        for gem in group.gems {
            let Some(effect) = data.effect(&gem.skill_id) else {
                continue;
            };
            if effect.is_support || !effect.skill_types.iter().any(|t| t == "Herald") {
                continue;
            }
            let name = buff_skill_name(data, &gem.skill_id)
                .split(' ')
                .map(|w| {
                    if w.eq_ignore_ascii_case("of") || w.eq_ignore_ascii_case("the") {
                        w.to_ascii_lowercase()
                    } else {
                        w.to_string()
                    }
                })
                .collect::<Vec<_>>()
                .join(" ");
            names.insert(name);
        }
    });
    names.into_iter().collect()
}

/// The name of the buff the skill `skill_id` gives: the name the game shows
/// for it (`displayed_name`, "Sniper's Mark"; used for the `AffectedBy<name
/// with spaces stripped>` condition and the curse priority `curse_base`
/// lookup key). A name with a placeholder (a Companion's "Companion: {0}"),
/// or a snapshot without displayed names, falls back to the `active_skill`'s
/// snake_case name (`temporal_chains` → `Temporal Chains`), and that to the
/// granted effect id.
pub fn buff_skill_name(data: &dyn EffectLookup, skill_id: &str) -> String {
    let effect = data.effect(skill_id);
    if let Some(name) = effect
        .and_then(|e| e.displayed_name.as_deref())
        .filter(|name| !name.contains('{'))
    {
        return name.to_string();
    }
    let snake = effect.and_then(|e| e.active_skill.as_deref());
    let Some(snake) = snake else {
        return skill_id.to_string();
    };
    snake
        .split('_')
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut chars = w.chars();
            match chars.next() {
                Some(first) => first.to_ascii_uppercase().to_string() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Maps the **self offensive buff** every **enabled gem** grants the player (the
/// gain-as-extra on a Mark trigger), via [`map_self_buff_offensive_stat`], into
/// SkillGem-attributed `DamageGainAs<Type>` BASE modifiers.
///
/// Matches PoB2's `mod("DamageGainAs<Type>","BASE",{type="GlobalEffect",effectType="Buff"})`:
/// a buff triggered by a Mark hit applies to self, and under default config is folded
/// unconditionally into the main skill's gain matrix. Data-driven, zero hardcoding by
/// gem name — the buff's identity is determined by the stat name's semantics
/// (`*_damage_buff_damage_%_to_gain_as_<type>`). This buff is a **global** self-effect,
/// so it iterates every enabled socket group's gems, deduplicated by id to avoid
/// double injection.
pub fn self_buff_offensive_modifiers(
    groups: &dyn SocketGroupView,
    data: &dyn StatSetLookup,
) -> Vec<Modifier> {
    use std::collections::HashSet;
    let mut mods = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    groups.for_each_enabled_group(&mut |group| {
        for gem in group.gems {
            if !seen.insert(gem.skill_id.clone()) {
                continue;
            }
            // The quality segment is folded into the value (matching the aura path's semantics); finer-grained GemQuality attribution is deferred.
            let es = data.effect_stats(
                &gem.skill_id,
                gem.gem_level,
                gem.quality,
                gem.stat_set_index,
            );
            mods.extend(mark_self_buff_modifiers(&gem.skill_id, &es));
        }
    });
    mods
}

pub(super) fn mark_self_buff_modifiers(
    skill_id: &str,
    stats: &crate::skill_env::EffectStats,
) -> Vec<Modifier> {
    stats
        .all()
        .filter(|stat| stat.value != 0.0)
        .filter_map(|stat| {
            let mapped = map_self_buff_offensive_stat(&stat.stat)?;
            let origin = ModifierSource::new(SourceId::new(
                SourceKind::SkillGem,
                format!("buff.{skill_id}.{}", stat.stat),
            ))
            .with_raw_text(format!("buff {skill_id} {} ({})", stat.stat, stat.value));
            Some(
                Modifier::number(mapped.mod_name.as_str(), mapped.mod_type, stat.value)
                    .with_origin(origin),
            )
        })
        .collect()
}

/// The read-only `ModDb` surface [`spirit_reservation_modifiers`] aggregates over:
/// flag lookup + inc/more/base sums under a per-gem cfg.
///
/// `crate::ModDb` implements this; the trait exists so the reservation semantics
/// don't depend on the concrete session type.
pub trait ReservationDb {
    /// Whether `flag` is set (vendor `modDB:Flag(nil, "Condition:X")`).
    fn flag(&self, cfg: &crate::CalcConfig, name: &str) -> bool;
    /// `Sum("INC"/"BASE", cfg, names…)` under the per-gem cfg.
    fn sum(
        &self,
        mod_type: ModType,
        cfg: &crate::CalcConfig,
        names: &[pobr_data::prelude::ModName],
    ) -> f64;
    /// `More(cfg, names…)` product under the per-gem cfg.
    fn more(&self, cfg: &crate::CalcConfig, names: &[pobr_data::prelude::ModName]) -> f64;
}

impl ReservationDb for crate::ModDb {
    fn flag(&self, cfg: &crate::CalcConfig, name: &str) -> bool {
        crate::ModDb::flag(self, cfg, name)
    }

    fn sum(
        &self,
        mod_type: ModType,
        cfg: &crate::CalcConfig,
        names: &[pobr_data::prelude::ModName],
    ) -> f64 {
        crate::ModDb::sum(self, mod_type, cfg, names)
    }

    fn more(&self, cfg: &crate::CalcConfig, names: &[pobr_data::prelude::ModName]) -> f64 {
        crate::ModDb::more(self, cfg, names)
    }
}

/// Aggregates the Spirit reservation of every **enabled persistent-reservation effect**
/// into a `SkillSpiritReservationBase` BASE modifier (one per effect, SkillGem
/// attributed), summed by perform's `fill_skill_mechanics` into
/// [`crate::OutputTable`]'s `spirit_reserved`. Overload is only **reported, not
/// blocked**: the requested total is not capped at the Spirit pool. PoB2 caps
/// its displayed `SpiritReserved`, while retaining the uncapped skill rows
/// and a negative `SpiritUnreserved`.
///
/// Semantics (matching PoB2's `CalcDefence.lua:192-249` Reservation section):
/// - Selected = `skill_types` includes `HasReservation` and excludes
///   `ReservationBecomesCost` (`CalcDefence.lua:194`; the latter covers cases like
///   Divine Blessing's "reservation becomes cost");
/// - `flat_total` = the effect's own per-level `spirit_reservation_flat` + the same
///   group's supports' `spirit_reservation_flat` (PoB2's support side injects
///   `ExtraSpirit` BASE, `CalcActiveSkill.lua:698-700`; `CalcDefence.lua:213-214` folds
///   it into baseFlat);
/// - Multiplier = Π(1 + reservation_multiplier/100), covering both the effect's own
///   (`CalcActiveSkill.lua:754-756`) and the same group's supports' (`:692-694`)
///   `ReservationMultiplier` MORE, with the product **truncated to 4 decimal places**
///   (`CalcDefence.lua:197`'s `floor(More("ReservationMultiplier"), 4)`);
/// - Per effect: `reserved = max(round(flat_total × multiplier), 0)` (a subset of
///   `CalcDefence.lua:246-249` — the `Reserved`/`ReservationEfficiency` inc/more mod
///   family and the Spirit pool's own value/unreserved are handled elsewhere, decided
///   §4-12).
///
/// The same effect appearing in multiple groups is deduplicated by id (matching
/// `aura_buff_modifiers`'s semantics). A group's
/// [`crate::skill_env::EnabledGroup::reservation_free_skill`] is left out before that: it reserves
/// nothing, and a gem of the same skill in another group still reserves. Support
/// contributions are currently taken in
/// full per group (to be tightened along with `support_modifiers`'s semantics once the
/// T3.6 compatible-list merge lands).
/// The lookup surface [`spirit_reservation_modifiers`] needs.
pub trait ReservationLookup:
    StatSetLookup + EffectLookup + GemPropertyLookup + MinionLookup
{
}
impl<T: StatSetLookup + EffectLookup + GemPropertyLookup + MinionLookup> ReservationLookup for T {}

///
/// `character` holds the character's conditions, multipliers and stats, under
/// which each gem's lines are read ("2% increased Reservation Efficiency of
/// Skills per Idol in your Equipment").
pub fn spirit_reservation_modifiers(
    groups: &dyn SocketGroupView,
    data: &dyn ReservationLookup,
    db: &dyn ReservationDb,
    character: &crate::CalcConfig,
    use_alt_quality: bool,
    gem_level_bonuses: &[GemPropertyBonus],
) -> Vec<Modifier> {
    use std::collections::HashSet;
    let mut mods = Vec::new();
    // A skill reserves once however many groups hold it. A Companion or a
    // Spectre reserves once per group and monster: each group's summons its
    // own (`spawn_minions`).
    let mut seen: HashSet<(String, Option<String>, Option<usize>)> = HashSet::new();
    let mut group_ordinal = 0usize;
    // Ancestral Bond (tree node 45202, "Totems reserve N Spirit each", produces an
    // `AncestralBond` FLAG): SummonsTotem skills are pulled into the reservation loop
    // because of it (vendor CalcDefence.lua:197's `isTotemAndAncestralBond`). The flag
    // carries no tag, so any cfg can look it up.
    let ancestral_bond = db.flag(&crate::CalcConfig::new(), "AncestralBond");
    groups.for_each_enabled_group(&mut |group| {
        group_ordinal += 1;
        for (gem_index, gem) in group.gems.iter().enumerate() {
            let Some(effect) = data.effect(&gem.skill_id) else {
                continue;
            };
            let has = |t: &str| effect.skill_types.iter().any(|x| x == t);
            let totem_under_bond = ancestral_bond && has("SummonsTotem");
            let picks_a_monster = matches!(
                effect.active_skill.as_deref(),
                Some("summon_beast" | "summon_spectre")
            );
            // A skill an item grants without reservation reserves nothing, and
            // does not stand for a gem of the same skill: that one reserves.
            if group.reservation_free_skill == Some(gem.skill_id.as_str()) {
                continue;
            }
            if effect.is_support
                || !(has("HasReservation") || totem_under_bond)
                || has("ReservationBecomesCost")
            {
                continue;
            }
            let chosen = gem.minion.as_deref().and_then(|id| data.minion_def(id));
            if picks_a_monster && chosen.is_none() {
                continue;
            }
            // The level the skill is used at: "+N to Level of all Minion
            // Skills" lowers what a minion skill reserves.
            let judgements =
                super::buff_specs::gem_judgements_for_gem(&group, data, &gem.skill_id, gem_index);
            let level = gem.gem_level
                + gem.global_levels(gem_level_bonuses, data)
                + super::resolve::support_granted_gem_levels(&judgements, group.gems, data);
            let es = data.effect_stats(&gem.skill_id, level, gem.quality, gem.stat_set_index);
            // Reservation belongs to each effect, regardless of the main skill.
            if es.all().any(|stat| {
                stat.stat == "skill_is_infilitrator_stolen_kalguuran_skill" && stat.value != 0.0
            }) && db.flag(character, "StolenKalguuranSkillNoReservation")
            {
                continue;
            }
            // Only skills explicitly marked by the game keep reserving when
            // their weapon set is inactive (Blink, Convalescence, etc.). Do
            // this before deduplication so an inactive copy cannot hide one
            // in the current set.
            if !group.active_in_weapon_set
                && !es.all().any(|s| {
                    s.stat == "display_skill_reserves_in_all_weapon_sets" && s.value != 0.0
                })
            {
                continue;
            }
            if !seen.insert((
                gem.skill_id.clone(),
                gem.minion.clone(),
                picks_a_monster.then_some(group_ordinal),
            )) {
                continue;
            }
            let own = data.effect_level_row(&gem.skill_id, level);
            let mut flat = own.and_then(|r| r.spirit_reservation_flat).unwrap_or(0.0);
            // The monster a Spectre or a tamed beast's gem summons sets what
            // it reserves: a Spectre that monster's Spirit, a tamed Companion
            // a share of the Spirit pool that grows with the beast's
            // experience multiplier (`companion_reservation`). Other minion
            // skills reserve what their level does, whichever minion they name.
            let mut percent = 0.0;
            match (chosen, effect.active_skill.as_deref()) {
                (Some(monster), Some("summon_beast")) => percent = monster.companion_reservation,
                (Some(monster), Some("summon_spectre")) => flat = monster.spectre_reservation,
                _ => {}
            }
            let mut mult = 1.0 + own.and_then(|r| r.reservation_multiplier).unwrap_or(0.0) / 100.0;
            // Spirit→Life reservation conversion (vendor CalcDefence.lua:248-254, added
            // in 0.5.4b; Atziri's Communion support's constant stat
            // `skill_reserves_X_life_permyriad_per_spirit_instead_of_spirit` = 66,
            // SkillStatMap div=100 → every point of Spirit reserved becomes 0.66% Life
            // reserved). When present, this skill's entire Spirit reservation converts
            // to a Life percentage reservation (Spirit set to 0).
            let mut spirit_to_life = 0.0;
            // Supports that can modify the minion gem contribute their reservation changes.
            for (index, sup) in group.gems.iter().enumerate() {
                if data.effect(&sup.skill_id).is_none_or(|e| !e.is_support) {
                    continue;
                }
                if has("Minion")
                    && !judgements.iter().any(|judgement| {
                        judgement.compatible.iter().any(|support| {
                            support.gem_index == index && support.effect_id == sup.skill_id
                        })
                    })
                {
                    continue;
                }
                if let Some(row) = data.effect_level_row(&sup.skill_id, sup.gem_level) {
                    flat += row.spirit_reservation_flat.unwrap_or(0.0);
                    mult *= 1.0 + row.reservation_multiplier.unwrap_or(0.0) / 100.0;
                }
                spirit_to_life += data
                    .effect_stats(
                        &sup.skill_id,
                        sup.gem_level,
                        sup.quality,
                        sup.stat_set_index,
                    )
                    .all()
                    .filter(|s| {
                        s.stat == "skill_reserves_X_life_permyriad_per_spirit_instead_of_spirit"
                    })
                    .map(|s| s.value / 100.0)
                    .sum::<f64>();
            }
            // Blasphemy's per-curse reservation (vendor CalcDefence.lua:229-239): an
            // `IsBlasphemy` effect adds `blasphemy_base_spirit_reservation_per_socketed_curse`
            // (constant stat = 60) once **per supported curse** (vendor's
            // `supportEffect.isSupporting` count ≙ the same group's AppliesCurse active
            // skill count). 0.5.4b vendor semantics = **first fold into baseFlat, then
            // round once as a whole** (:236-238's
            // `values.baseFlat += flat × instances`; essence-drain gives
            // round(180/1.1)=164, not the old per-instance round(60/1.1)=55×3=165 —
            // pinned at 164 by oracle spiritReservedBreakdown). The supported curse's
            // own reservation is 0 (its levels have no flat, matching vendor — no extra
            // exclusion needed).
            if has("IsBlasphemy") {
                let per_curse: f64 = es
                    .all()
                    .filter(|s| s.stat == "blasphemy_base_spirit_reservation_per_socketed_curse")
                    .map(|s| s.value)
                    .sum();
                let curse_count = group
                    .gems
                    .iter()
                    .filter(|g| {
                        data.effect(&g.skill_id).is_some_and(|e| {
                            !e.is_support && e.skill_types.iter().any(|t| t == "AppliesCurse")
                        })
                    })
                    .count();
                flat += per_curse * curse_count as f64;
            }
            // Reservation efficiency (vendor :240-243/:251's `/(1 + efficiency/100)`,
            // clamped ≥ −100):
            // - the gem's own quality stats `base_reservation_efficiency_+%` /
            //   `base_spirit_reservation_efficiency_+%` (q20 Blasphemy=10%; the latter
            //   is Spirit-pool-scoped, mapped by statmap → SpiritReservationEfficiency,
            //   and both names feed the same `/(1+eff/100)` for Spirit reservation);
            // - a GemlingQuality build additionally stacks the same-named stat from
            //   altQualityStats (Mirage Archer ×2 / Eternal Rage ×0.75, pinned at
            //   oracle gemling 62/23);
            // - tree/item mod families (`Spirit`/bare `ReservationEfficiency` INC,
            //   domain-scoped via `ModTag::SkillTypes` matching — the per-gem cfg
            //   carries this effect's type bits, matching vendor's skillCfg Sum
            //   semantics; "Meta Skills have N% increased Reservation Efficiency" (tree
            //   nodes 42245/63236) applies to Meta effects like Blasphemy/Archmage).
            const EFFICIENCY_STATS: [&str; 2] = [
                "base_reservation_efficiency_+%",
                "base_spirit_reservation_efficiency_+%",
            ];
            let alt_quality = if use_alt_quality {
                data.alt_quality_stats_for_set(&gem.skill_id, gem.quality, gem.stat_set_index)
            } else {
                Vec::new()
            };
            let quality_eff: f64 = es
                .all()
                .chain(alt_quality.iter())
                .filter(|s| EFFICIENCY_STATS.contains(&s.stat.as_str()))
                .map(|s| s.value)
                .sum();
            let mut gem_cfg = crate::CalcConfig::new()
                .with_skill_type_table(data.skill_type_table().clone())
                .with_skill_types(effect.skill_type_bits(data.skill_type_table()));
            gem_cfg.conditions.clone_from(&character.conditions);
            gem_cfg.multipliers.clone_from(&character.multipliers);
            gem_cfg.stats.clone_from(&character.stats);
            let eff_names = [
                pobr_data::prelude::ModName::from("SpiritReservationEfficiency"),
                pobr_data::prelude::ModName::from("ReservationEfficiency"),
            ];
            let mod_eff = db.sum(ModType::Inc, &gem_cfg, &eff_names);
            let eff_more = db.more(&gem_cfg, &eff_names);
            let eff_divisor = reservation_efficiency_divisor(quality_eff + mod_eff, eff_more);
            // The reservation amount's inc/more bucket (matching vendor
            // :240-241/:252's `Sum("INC"/More, skillCfg, "SpiritReserved", "Reserved")`;
            // the Tactician ascendancy's "Persistent Buffs have 50% less Reservation"
            // hits this bucket via its Persistent+Buff dual tag).
            // vendor's gate: more ≤ 0 or inc ≤ −100 → reservation is 0.
            let reserved_names = [
                pobr_data::prelude::ModName::from("SpiritReserved"),
                pobr_data::prelude::ModName::from("Reserved"),
            ];
            let res_inc = db.sum(ModType::Inc, &gem_cfg, &reserved_names);
            let res_more = db.more(&gem_cfg, &reserved_names);
            let res_factor = if res_more > 0.0 && res_inc > -100.0 {
                (100.0 + res_inc) / 100.0 * res_more
            } else {
                0.0
            };
            // Mod-side ExtraSpirit (vendor :217's per-skill Sum, folded into baseFlat;
            // e.g. Ancestral Bond's `ExtraSpirit 75 + SkillType(SummonsTotem)` only
            // hits totem skills). A support's data-side flat goes through the
            // level_row path above (the two don't overlap).
            flat += db.sum(
                ModType::Base,
                &gem_cfg,
                &[pobr_data::prelude::ModName::from("ExtraSpirit")],
            );
            // A skill whose minions each reserve (`MultipleReservation`)
            // reserves its base amount once per minion it keeps:
            // `skill_desired_initial_amount` of them, one when the skill does
            // not say. "First {0} minions summoned have no base spirit
            // reservation" (`first_X_minions_have_0_base_spirit_reservation`)
            // takes that many out: Skeletal Warriors keep two and exempt two,
            // so they reserve nothing. The Spirit that supports add is taken
            // as part of the base.
            if has("MultipleReservation") {
                let stat =
                    |id: &str| -> f64 { es.all().filter(|s| s.stat == id).map(|s| s.value).sum() };
                let minions = stat("skill_desired_initial_amount").max(1.0);
                let exempt = stat("first_X_minions_have_0_base_spirit_reservation");
                flat *= (minions - exempt).max(0.0);
            }
            // PoB2 truncates the reservation multiplier product to 4 decimal places before multiplying by base (floor(x, 4)).
            let mult = (mult * 10000.0).floor() / 10000.0;
            // Spirit→Life conversion branch (vendor CalcDefence.lua:248-254 + the
            // per-pool loop's name="Life"): Life.basePercent = Spirit.baseFlat × the
            // per-point conversion rate; the factor switches to the Life pool's names
            // (LifeReserved/Reserved, LifeReservationEfficiency/ReservationEfficiency;
            // the gem quality efficiency term still applies regardless of pool);
            // percentage rounded to 2 places (vendor :312). Produces a
            // `SkillLifeReservedPercent` BASE already scaled for that skill and
            // consumed unscaled by perform's reservation stage
            // (ritualist example: Eternal Rage 155×0.66×0.9 = 92.07% → LifeReserved
            // 270 / LifeUnreserved 23, matching golden).
            if spirit_to_life > 0.0 {
                let life_reserved_names = [
                    pobr_data::prelude::ModName::from("LifeReserved"),
                    pobr_data::prelude::ModName::from("Reserved"),
                ];
                let l_inc = db.sum(ModType::Inc, &gem_cfg, &life_reserved_names);
                let l_more = db.more(&gem_cfg, &life_reserved_names);
                let l_factor = if l_more > 0.0 && l_inc > -100.0 {
                    (100.0 + l_inc) / 100.0 * l_more
                } else {
                    0.0
                };
                let l_eff_names = [
                    pobr_data::prelude::ModName::from("LifeReservationEfficiency"),
                    pobr_data::prelude::ModName::from("ReservationEfficiency"),
                ];
                let l_eff = quality_eff + db.sum(ModType::Inc, &gem_cfg, &l_eff_names);
                let l_eff_more = db.more(&gem_cfg, &l_eff_names);
                let l_eff_divisor = reservation_efficiency_divisor(l_eff, l_eff_more);
                let percent = (flat * spirit_to_life * mult * l_factor / l_eff_divisor * 100.0)
                    .round()
                    / 100.0;
                if percent.is_finite() && percent > 0.0 {
                    let origin = ModifierSource::new(SourceId::new(
                        SourceKind::SkillGem,
                        format!("spirit.{}", gem.skill_id),
                    ))
                    .with_raw_text(format!(
                        "life reservation from spirit {} ({flat} × {spirit_to_life}%)",
                        gem.skill_id
                    ));
                    mods.push(
                        Modifier::number("SkillLifeReservedPercent", ModType::Base, percent)
                            .with_origin(origin),
                    );
                }
                continue;
            }
            // A share of the pool, to two places; the shares of all skills
            // add up before the pool's reserved amount is taken.
            let share = (percent * mult * res_factor / eff_divisor * 100.0).round() / 100.0;
            if share.is_finite() && share > 0.0 {
                let origin = ModifierSource::new(SourceId::new(
                    SourceKind::SkillGem,
                    format!("spirit.{}", gem.skill_id),
                ))
                .with_raw_text(format!(
                    "spirit reservation {} ({percent}% × {mult})",
                    gem.skill_id
                ));
                mods.push(
                    Modifier::number("SkillSpiritReservationPercent", ModType::Base, share)
                        .with_origin(origin),
                );
            }
            let reserved = (flat * mult * res_factor / eff_divisor).round().max(0.0);
            if !reserved.is_finite() || reserved <= 0.0 {
                continue;
            }
            let origin = ModifierSource::new(SourceId::new(
                SourceKind::SkillGem,
                format!("spirit.{}", gem.skill_id),
            ))
            .with_raw_text(format!(
                "spirit reservation {} ({flat} × {mult})",
                gem.skill_id
            ));
            mods.push(
                Modifier::number("SkillSpiritReservationBase", ModType::Base, reserved)
                    .with_origin(origin),
            );
        }
    });
    mods
}

/// Combined reservation-efficiency divisor `(1 + inc/100) * more`, floored at
/// `1e-12` (matching `pobr_calc::calc::perform::pool_reservations`) so `-100%`
/// efficiency or `<= 0` more efficiency yields a finite positive reservation
/// instead of `INFINITY`, `NaN`, or a negative number silently dropped to 0.
fn reservation_efficiency_divisor(efficiency_inc: f64, efficiency_more: f64) -> f64 {
    ((1.0 + efficiency_inc.max(-100.0) / 100.0) * efficiency_more).max(1e-12)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use pobr_data::catalog::{
        DotFlags, GrantedEffectDef, SkillDamageStat, SkillGemDef, SkillLevelDef,
    };
    use pobr_data::minion::MinionDef;
    use pobr_data::modifier::ModType;
    use pobr_data::skill::SkillTypeTable;

    use super::{ReservationDb, spirit_reservation_modifiers};
    use crate::skill_env::lookup::{
        EffectLookup, EnabledGroup, GemDefLookup, MinionLookup, SocketGroupView, StatSetLookup,
    };
    use crate::skill_env::{EffectStats, GemInput};
    use crate::{CalcConfig, ModDb, Modifier};

    struct TestGroups(Vec<Vec<GemInput>>);

    impl SocketGroupView for TestGroups {
        fn for_each_enabled_group(&self, f: &mut dyn FnMut(EnabledGroup<'_>)) {
            for gems in &self.0 {
                f(EnabledGroup {
                    gems,
                    equipped_weapon_classes: None,
                    active_in_weapon_set: true,
                    from_gem: true,
                    slot: None,
                    active_skill_id: None,
                    active_gem_level: 1,
                    reservation_free_skill: None,
                });
            }
        }
    }

    struct TestLookup {
        effects: BTreeMap<String, GrantedEffectDef>,
        levels: BTreeMap<String, SkillLevelDef>,
        stats: BTreeMap<String, Vec<SkillDamageStat>>,
        minions: BTreeMap<String, MinionDef>,
        skill_types: SkillTypeTable,
    }

    impl EffectLookup for TestLookup {
        fn effect(&self, id: &str) -> Option<&GrantedEffectDef> {
            self.effects.get(id)
        }
        fn additional_effects(&self, _id: &str) -> &[String] {
            &[]
        }
        fn skill_type_table(&self) -> &SkillTypeTable {
            &self.skill_types
        }
    }

    impl StatSetLookup for TestLookup {
        fn effect_stats(
            &self,
            id: &str,
            _level: u32,
            _quality: u32,
            _set_index: Option<u32>,
        ) -> EffectStats {
            EffectStats {
                base: self.stats.get(id).cloned().unwrap_or_default(),
                quality: Vec::new(),
            }
        }
        fn selected_set_key(&self, _effect_id: &str, _set_index: Option<u32>) -> Option<String> {
            None
        }
        fn selected_set_dot_flags(&self, _effect_id: &str, _set_index: Option<u32>) -> DotFlags {
            DotFlags::default()
        }
        fn selected_set_explode_corpse(&self, _effect_id: &str, _set_index: Option<u32>) -> bool {
            false
        }
        fn effect_level_row(&self, id: &str, _level: u32) -> Option<&SkillLevelDef> {
            self.levels.get(id)
        }
        fn quality_stats(&self, _effect_id: &str, _quality: u32) -> Vec<SkillDamageStat> {
            Vec::new()
        }
    }

    impl GemDefLookup for TestLookup {
        fn gem_def_for_effect(&self, _id: &str) -> Option<&SkillGemDef> {
            None
        }
    }

    impl MinionLookup for TestLookup {
        fn minion_def(&self, id: &str) -> Option<&MinionDef> {
            self.minions.get(id)
        }
        fn effect_minion_list(&self, _effect_id: &str) -> &[String] {
            &[]
        }
    }

    fn aura_effect(id: &str, active_skill: Option<&str>, is_support: bool) -> GrantedEffectDef {
        serde_json::from_value(serde_json::json!({
            "id": id,
            "is_support": is_support,
            "active_skill": active_skill,
            "cast_time": null,
            "skill_types": if is_support { serde_json::json!([]) } else { serde_json::json!(["HasReservation"]) }
        }))
        .unwrap()
    }

    fn level_row(flat: Option<f64>) -> SkillLevelDef {
        serde_json::from_value(serde_json::json!({
            "level": 1,
            "spirit_reservation_flat": flat
        }))
        .unwrap()
    }

    fn gem(skill_id: &str, minion: Option<&str>) -> GemInput {
        GemInput {
            skill_id: skill_id.into(),
            gem_level: 1,
            quality: 0,
            corrupted: false,
            stat_set_index: None,
            stat_set_indexes: BTreeMap::new(),
            minion: minion.map(str::to_owned),
            minion_skill: None,
            global_level_bonus: None,
        }
    }

    fn setup_lookup() -> TestLookup {
        let mut effects = BTreeMap::new();
        effects.insert("AuraFlat".into(), aura_effect("AuraFlat", None, false));
        effects.insert(
            "Companion".into(),
            aura_effect("Companion", Some("summon_beast"), false),
        );
        effects.insert("ToLifeSup".into(), aura_effect("ToLifeSup", None, true));

        let mut levels = BTreeMap::new();
        levels.insert("AuraFlat".into(), level_row(Some(60.0)));
        levels.insert("Companion".into(), level_row(None));

        let mut stats = BTreeMap::new();
        stats.insert(
            "ToLifeSup".into(),
            vec![SkillDamageStat {
                stat: "skill_reserves_X_life_permyriad_per_spirit_instead_of_spirit".into(),
                value: 66.0,
            }],
        );

        let mut minions = BTreeMap::new();
        minions.insert(
            "Beast".into(),
            serde_json::from_value(serde_json::json!({
                "id": "Beast",
                "name": "Beast",
                "companion_reservation": 25.0
            }))
            .unwrap(),
        );

        TestLookup {
            effects,
            levels,
            stats,
            minions,
            skill_types: SkillTypeTable::default(),
        }
    }

    #[test]
    fn reservation_efficiency_guards_zero_and_negative_divisors() {
        let lookup = setup_lookup();
        let cfg = CalcConfig::new();

        for (label, eff_mods) in [
            (
                "efficiency <= -100%",
                vec![Modifier::number(
                    "ReservationEfficiency",
                    ModType::Inc,
                    -100.0,
                )],
            ),
            (
                "eff_more == 0",
                vec![Modifier::number(
                    "ReservationEfficiency",
                    ModType::More,
                    -100.0,
                )],
            ),
            (
                "eff_more < 0",
                vec![Modifier::number(
                    "ReservationEfficiency",
                    ModType::More,
                    -150.0,
                )],
            ),
        ] {
            let mut db = ModDb::new();
            db.add_list(eff_mods);

            // Flat Spirit reservation stays finite and positive (never Inf/NaN/0).
            let flat_mods = spirit_reservation_modifiers(
                &TestGroups(vec![vec![gem("AuraFlat", None)]]),
                &lookup,
                &db as &dyn ReservationDb,
                &cfg,
                false,
                &[],
            );
            assert_eq!(flat_mods.len(), 1, "{label}: {flat_mods:?}");
            let v = flat_mods[0].value.as_number().unwrap();
            assert!(
                v.is_finite() && v > 60.0,
                "{label}: expected large finite flat reservation, got {v}"
            );

            // Percent Spirit reservation (Companion) stays finite and positive.
            let pct_mods = spirit_reservation_modifiers(
                &TestGroups(vec![vec![gem("Companion", Some("Beast"))]]),
                &lookup,
                &db as &dyn ReservationDb,
                &cfg,
                false,
                &[],
            );
            assert_eq!(pct_mods.len(), 1, "{label}: {pct_mods:?}");
            let v = pct_mods[0].value.as_number().unwrap();
            assert!(
                v.is_finite() && v > 25.0,
                "{label}: expected large finite percent reservation, got {v}"
            );

            // Spirit -> Life conversion stays finite and positive (never Inf/NaN/0).
            let life_mods = spirit_reservation_modifiers(
                &TestGroups(vec![vec![gem("AuraFlat", None), gem("ToLifeSup", None)]]),
                &lookup,
                &db as &dyn ReservationDb,
                &cfg,
                false,
                &[],
            );
            assert_eq!(life_mods.len(), 1, "{label}: {life_mods:?}");
            assert_eq!(life_mods[0].name.as_str(), "SkillLifeReservedPercent");
            let v = life_mods[0].value.as_number().unwrap();
            assert!(
                v.is_finite() && v > 100.0,
                "{label}: expected large finite life reservation %, got {v}"
            );
        }

        // Zero base reservation with -100% efficiency must not produce NaN.
        let mut db = ModDb::new();
        db.add_list(vec![
            Modifier::number("ReservationEfficiency", ModType::Inc, -100.0),
            Modifier::number("SpiritReserved", ModType::More, -100.0),
        ]);
        let zero_mods = spirit_reservation_modifiers(
            &TestGroups(vec![vec![gem("AuraFlat", None)]]),
            &lookup,
            &db as &dyn ReservationDb,
            &cfg,
            false,
            &[],
        );
        assert!(zero_mods.is_empty(), "expected no mods, got {zero_mods:?}");
    }
}
