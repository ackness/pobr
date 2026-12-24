//! Minion wiring semantics (engine-semantics layer): summoning-gem recognition and
//! minion assembly.
//!
//! Moved from `pobr-build`'s `skill/minions.rs`: collects `Minions deal/have …` mods
//! (equipment + extra), wraps them into `MinionModifierEntry`, and spawns each
//! summoned minion into the session's minion ModDb — driven by lookup traits +
//! `SocketGroupView` + a `MinionSession` write surface.

use pobr_data::item::{SquireSlot, is_shield_item_class};
use pobr_data::skill::SkillTypes;
use pobr_data::source::{ModifierSource, SourceId, SourceKind};

use crate::rules::skill_stats;
use crate::rules::umbral_souls::{self, Soul};
use crate::skill_env::lookup::{
    ArmourBaseLookup, EffectLookup, GemDefLookup, MinionLookup, ParserRulesLookup, SocketGroupView,
    StatMapLookup, StatSetLookup,
};
use crate::skill_env::resolve::{
    GemPropertyLookup, support_granted_gem_levels, support_stat_set_index,
};
use crate::skill_env::support::judge_group_supports;
use crate::skill_env::{GemInput, SupportCandidate};
use pobr_calc::calc::minion::{AttributeInfusion, MinionModifierEntry};

/// Granted effect id of the Knight ascendancy's Summon Squire skill.
pub const SQUIRE_SUMMON_ID: &str = "SquireCompanionPlayer";
/// Granted effect id of Summon Squire's companion support half (`used_by_squire`).
pub const SQUIRE_SUPPORT_ID: &str = "SquireCompanionSupport";

/// The session write surface [`spawn_minions`] needs: the minion quantity limit's
/// player-side BASE sum, the player's flags, the per-minion spawn sink and the
/// player sink for what replaces a minion.
///
/// `pobr_calc::calc::CalculationSession` implements this; the trait exists so minion
/// wiring doesn't depend on the concrete session type.
pub trait MinionSession {
    /// `Sum("BASE", nil, name)` over the player db (the minion limit stat source).
    fn base_sum(&self, name: &str) -> f64;

    /// Whether the player has the flag `name`.
    fn has_flag(&self, name: &str) -> bool;

    /// Whether the configured enemy has the flag `name` (including rarity).
    fn enemy_has_flag(&self, name: &str) -> bool;

    /// The character's final attribute `name` (`Strength`, `Dexterity`), as
    /// its attributes were prepared.
    fn attribute(&self, name: &str) -> f64;

    /// What the character grants the minions of a skill with `skill_types`
    /// (see [`pobr_calc::calc::CalculationSession::minion_modifiers_for`]).
    fn minion_modifiers_for(&self, skill_types: SkillTypes) -> Vec<MinionModifierEntry>;

    /// Gives the player modifiers granted instead of a minion.
    fn add_player_modifiers(&mut self, modifiers: Vec<crate::Modifier>);

    /// Registers a buff skill owned by the most recently spawned minion.
    fn add_last_minion_buff_skill(&mut self, spec: pobr_calc::calc::BuffSpec);

    /// Spawns one minion from its catalog definition (see
    /// [`pobr_calc::calc::CalculationSession::add_minion_from_def`]).
    #[expect(
        clippy::too_many_arguments,
        reason = "mirrors CalculationSession::add_minion_from_def spawn parameters"
    )]
    fn add_minion_from_def(
        &mut self,
        def: &pobr_data::minion::MinionDef,
        gem_level: u32,
        limit: u32,
        minion_modifiers: Vec<MinionModifierEntry>,
        ally_buff_mods: Vec<crate::Modifier>,
        infusion: AttributeInfusion,
        origin: pobr_calc::calc::MinionOrigin,
    );
}

impl MinionSession for crate::session::CalculationSession {
    fn base_sum(&self, name: &str) -> f64 {
        <pobr_calc::calc::CalculationSession as MinionSession>::base_sum(self, name)
    }

    fn has_flag(&self, name: &str) -> bool {
        <pobr_calc::calc::CalculationSession as MinionSession>::has_flag(self, name)
    }

    fn enemy_has_flag(&self, name: &str) -> bool {
        <pobr_calc::calc::CalculationSession as MinionSession>::enemy_has_flag(self, name)
    }

    fn attribute(&self, name: &str) -> f64 {
        <pobr_calc::calc::CalculationSession as MinionSession>::attribute(self, name)
    }

    fn add_player_modifiers(&mut self, modifiers: Vec<crate::Modifier>) {
        <pobr_calc::calc::CalculationSession as MinionSession>::add_player_modifiers(
            self, modifiers,
        );
    }

    fn add_last_minion_buff_skill(&mut self, spec: pobr_calc::calc::BuffSpec) {
        <pobr_calc::calc::CalculationSession as MinionSession>::add_last_minion_buff_skill(
            self, spec,
        );
    }

    fn minion_modifiers_for(&self, skill_types: SkillTypes) -> Vec<MinionModifierEntry> {
        <pobr_calc::calc::CalculationSession as MinionSession>::minion_modifiers_for(
            self,
            skill_types,
        )
    }

    fn add_minion_from_def(
        &mut self,
        def: &pobr_data::minion::MinionDef,
        gem_level: u32,
        limit: u32,
        minion_modifiers: Vec<MinionModifierEntry>,
        ally_buff_mods: Vec<crate::Modifier>,
        infusion: AttributeInfusion,
        origin: pobr_calc::calc::MinionOrigin,
    ) {
        <pobr_calc::calc::CalculationSession as MinionSession>::add_minion_from_def(
            self,
            def,
            gem_level,
            limit,
            minion_modifiers,
            ally_buff_mods,
            infusion,
            origin,
        );
    }
}

impl MinionSession for pobr_calc::calc::CalculationSession {
    fn base_sum(&self, name: &str) -> f64 {
        pobr_calc::calc::CalculationSession::base_sum(self, name)
    }

    fn has_flag(&self, name: &str) -> bool {
        pobr_calc::calc::CalculationSession::has_flag(self, name)
    }

    fn enemy_has_flag(&self, name: &str) -> bool {
        pobr_calc::calc::CalculationSession::enemy_has_flag(self, name)
    }

    fn attribute(&self, name: &str) -> f64 {
        self.config().stats.get(name).copied().unwrap_or(0.0)
    }

    fn add_player_modifiers(&mut self, modifiers: Vec<crate::Modifier>) {
        self.add_modifiers(modifiers);
    }

    fn add_last_minion_buff_skill(&mut self, spec: pobr_calc::calc::BuffSpec) {
        pobr_calc::calc::CalculationSession::add_last_minion_buff_skill(self, spec);
    }

    fn minion_modifiers_for(&self, skill_types: SkillTypes) -> Vec<MinionModifierEntry> {
        pobr_calc::calc::CalculationSession::minion_modifiers_for(self, skill_types)
    }

    fn add_minion_from_def(
        &mut self,
        def: &pobr_data::minion::MinionDef,
        gem_level: u32,
        limit: u32,
        minion_modifiers: Vec<MinionModifierEntry>,
        ally_buff_mods: Vec<crate::Modifier>,
        infusion: AttributeInfusion,
        origin: pobr_calc::calc::MinionOrigin,
    ) {
        pobr_calc::calc::CalculationSession::add_minion_from_def(
            self,
            def,
            gem_level,
            limit,
            minion_modifiers,
            ally_buff_mods,
            infusion,
            origin,
        );
    }
}

/// The lookup surface [`spawn_minions`] needs.
pub trait MinionEnv:
    MinionLookup
    + EffectLookup
    + StatSetLookup
    + StatMapLookup
    + ParserRulesLookup
    + GemPropertyLookup
    + GemDefLookup
    + ArmourBaseLookup
    + crate::skill_env::weapon::WeaponItemLookup
{
}
impl<T> MinionEnv for T where
    T: MinionLookup
        + EffectLookup
        + crate::skill_env::weapon::WeaponItemLookup
        + StatSetLookup
        + StatMapLookup
        + ParserRulesLookup
        + GemPropertyLookup
        + GemDefLookup
        + ArmourBaseLookup
{
}

/// Wires every summoned minion into the session (B3 + #12 companion/support payload).
///
/// - `item_texts` = every equipped item's enchant/implicit/explicit lines (the
///   `Minions deal/have …` scan surface; the caller collects them via
///   `collect_item_texts`), chained with `extra_texts`;
/// - `gem_level_bonuses` = the build's GemProperty Level bonuses (the
///   `additional_gem_levels` input, assembled once by the caller via
///   [`crate::skill_env::gem_property_bonuses`]);
/// - `main_skill` = the selected effect and its zero-based enabled-group index,
///   for summons that exist only when explicitly inspecting that effect.
///
/// Semantics: the mods don't participate in the player's own aggregation in the main
/// flow (the engine produces a `MinionModifier` LIST mod, and LIST doesn't participate
/// in sum/more/flag) — they only enter the minion ModDb here. Each line is run through
/// `parse_mod_engine`, and `extract_minion_modifier_entries` extracts the
/// `MinionModifier` wrapper from the output. Missing rules (an old data pack) = no
/// parser → produces no minion mods (matching the global "rules not injected →
/// everything Unsupported" semantics).
pub fn spawn_minions(
    session: &mut dyn MinionSession,
    groups: &dyn SocketGroupView,
    data: &dyn MinionEnv,
    gem_level_bonuses: &[crate::skill_env::GemPropertyBonus],
    equipment: &dyn crate::skill_env::EquipmentView,
    main_skill: Option<(usize, crate::skill_env::ActiveEffect<'_>)>,
    use_alt_quality: bool,
) {
    use std::collections::BTreeSet;

    // Every group's summoning skill creates its own minions, as each is a
    // skill of its own (a Companion's Life is taken before the character's
    // once per group). A kind of minion another group already summons does
    // not add to how many minions the character has.
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut companion_kinds: BTreeSet<String> = BTreeSet::new();
    // Umbral Well: Skeletal Minions become Souls on the character instead.
    let umbral_well = session.has_flag(umbral_souls::UMBRAL_WELL);
    let facts = skill_stats::SummonedMinions {
        reviving_kinds: reviving_minion_kinds(groups, data),
        player_strength: session.attribute("Strength"),
        player_dexterity: session.attribute("Dexterity"),
    };

    let mut enabled_group = 0;
    groups.for_each_enabled_group(&mut |group| {
        let group_index = enabled_group;
        enabled_group += 1;
        // This group's each **active skill** gem.
        // Prefers `gems` (the real import path, includes both active + support);
        // falls back to `active_skill_id` when empty (the builder/test path's
        // with_active_skill, the same fallback source as resolve_main_skill).
        let candidates: Vec<GemInput> = if group.gems.is_empty() {
            group
                .active_skill_id
                .map(|id| {
                    vec![GemInput {
                        skill_id: id.to_string(),
                        gem_level: group.active_gem_level,
                        ..Default::default()
                    }]
                })
                .unwrap_or_default()
        } else {
            group.gems.to_vec()
        };
        let mut candidates: Vec<_> = candidates.into_iter().enumerate().collect();
        let selected = main_skill
            .filter(|(index, _)| *index == group_index)
            .map(|(_, effect)| effect);
        // Selecting a gem's secondary summoning effect (e.g. Pounce's summon
        // wolf, Lightless Stalker's Foul Eye, Verisium Manifestation's
        // Manifest Rune) previews its minion with the same gem and support
        // provenance as the primary effect. Support-granted minions are
        // wired via `support_summons` below.
        if let Some(effect) = selected
            && !data.effect_minion_list(effect.skill_id).is_empty()
            && let Some((_, gem)) = candidates.get(effect.gem_index)
            && gem.skill_id != effect.skill_id
            && !data
                .effect(&gem.skill_id)
                .is_some_and(|gem_effect| gem_effect.is_support)
        {
            let mut summon = gem.clone();
            summon.skill_id = effect.skill_id.to_string();
            candidates.push((effect.gem_index, summon));
        }
        // Support-granted minions (e.g. SupportLivingLightningPlayer[Two] →
        // TriggeredLivingLightningPlayer[Two]) spawn only when the support
        // applies to a primary active skill in the same socket group.
        let mut support_summons = Vec::new();
        for (sup_index, sup_gem) in group.gems.iter().enumerate() {
            if !data
                .effect(&sup_gem.skill_id)
                .is_some_and(|effect| effect.is_support)
            {
                continue;
            }
            let mut granted_minions: Vec<(&str, Option<String>)> = data
                .additional_effects(&sup_gem.skill_id)
                .iter()
                .map(String::as_str)
                .filter(|extra_id| {
                    data.effect(extra_id)
                        .is_some_and(|effect| !effect.is_support)
                        && !summoned_minions(data, extra_id, None).is_empty()
                })
                .map(|extra_id| (extra_id, None))
                .collect();
            let sup_minions = summoned_minions(data, &sup_gem.skill_id, None);
            if granted_minions.is_empty() && sup_minions.is_empty() {
                continue;
            }
            let host = group.gems.iter().find(|host| {
                data.effect(&host.skill_id)
                    .is_some_and(|effect| !effect.is_support)
                    && group_judgement(&group, data, &host.skill_id)
                        .compatible
                        .iter()
                        .any(|sup| sup.gem_index == sup_index && sup.effect_id == sup_gem.skill_id)
            });
            let Some(host) = host else {
                continue;
            };
            if granted_minions.is_empty() {
                let host_is_attack = data
                    .effect(&host.skill_id)
                    .is_some_and(|effect| effect.is_attack());
                let triggered_id = data
                    .additional_effects(&sup_gem.skill_id)
                    .iter()
                    .map(String::as_str)
                    .filter(|extra_id| {
                        data.effect(extra_id).is_some_and(|effect| {
                            !effect.is_support
                                && effect.skill_types.iter().any(|t| t == "Triggered")
                        })
                    })
                    .find(|extra_id| {
                        if host_is_attack {
                            extra_id.contains("Attack")
                        } else {
                            extra_id.contains("Spell")
                        }
                    })
                    .or_else(|| {
                        data.additional_effects(&sup_gem.skill_id)
                            .iter()
                            .map(String::as_str)
                            .find(|extra_id| {
                                data.effect(extra_id)
                                    .is_some_and(|effect| !effect.is_support)
                            })
                    });
                if let Some(extra_id) = triggered_id {
                    granted_minions.push((extra_id, Some(sup_minions[0].clone())));
                }
            }
            for (extra_id, inherited_minion) in granted_minions {
                support_summons.push((
                    sup_index,
                    GemInput {
                        skill_id: extra_id.to_string(),
                        gem_level: host.gem_level,
                        global_level_bonus: host.global_level_bonus,
                        corrupted: host.corrupted,
                        minion: inherited_minion,
                        ..Default::default()
                    },
                ));
            }
        }
        candidates.extend(support_summons);
        for (
            gem_index,
            GemInput {
                skill_id,
                gem_level,
                global_level_bonus,
                quality,
                stat_set_index,
                corrupted,
                minion: chosen,
                minion_skill: chosen_skill,
                ..
            },
        ) in candidates
        {
            // These wolves appear on the marked enemy's death. They are
            // present only when explicitly inspecting the summon effect,
            // not while calculating Pounce, its Mark, or another skill.
            // An imported skillMinion on the parent gem is a display
            // choice for the summon effect, not a summon by the attack.
            if matches!(
                skill_id.as_str(),
                "WolfPouncePlayer" | "WolfPounceMarkPlayer"
            ) || (skill_id == "WolfPounceSummonWolfPlayer"
                && !selected.is_some_and(|effect| {
                    effect.gem_index == gem_index && effect.skill_id == skill_id
                }))
            {
                continue;
            }
            // A support itself doesn't summon — its addMinionList appends to the active
            // skill's minion_list, which is deferred; the first version only wires up
            // the active skill's minion_list.
            let is_support = data
                .effect(&skill_id)
                .map(|e| e.is_support)
                .unwrap_or(false);
            if is_support {
                continue;
            }
            let beast_fallback = (skill_id == "SummonBeastPlayer"
                && chosen.is_none()
                && session.has_flag("CanCaptureUniqueBeasts"))
            .then(|| equipment.beast_companion())
            .flatten();
            let minion_ids =
                summoned_minions(data, &skill_id, chosen.as_deref().or(beast_fallback));
            if minion_ids.is_empty() {
                continue;
            }
            // Manifest Weapon: "Manifest a copy of your main hand Melee
            // Martial Weapon". Without that weapon there is no minion.
            // Summon Squire uses its own equipment slots (`squire_items`), never
            // copying the player's weapon.
            let copies_weapon = skill_id == "ManifestWeaponPlayer";
            let is_squire = skill_id == SQUIRE_SUMMON_ID;
            let copied_item = copies_weapon
                .then(|| equipment.item(pobr_data::item::EquipmentSlot::Weapon1))
                .flatten();
            let copied_weapon = copied_item
                .and_then(|item| {
                    crate::skill_env::weapon_item_contribution(item, data.as_weapon_item_lookup())
                })
                .filter(|weapon| {
                    weapon
                        .flags
                        .intersects(pobr_data::modifier::ModFlags::WEAPON_MELEE)
                });
            if copies_weapon && copied_weapon.is_none() {
                continue;
            }
            if umbral_well
                && let Some(soul) = Soul::of_skill(&skill_id)
                && let Some(magnitude) = soul_magnitude(
                    data,
                    &skill_id,
                    gem_level,
                    quality,
                    stat_set_index,
                    use_alt_quality,
                )
            {
                for minion_id in minion_ids {
                    if !seen.insert(minion_id.clone()) {
                        continue;
                    }
                    let souls = data
                        .minion_def(minion_id)
                        .map_or(1, |def| minion_limit(&*session, def));
                    let origin = ModifierSource::new(SourceId::new(
                        SourceKind::Buff,
                        format!("buff.{}", soul.buff),
                    ))
                    .with_raw_text(format!("{souls} Umbral Soul ({skill_id})"));
                    session.add_player_modifiers(
                        soul.modifiers(magnitude, souls)
                            .into_iter()
                            .map(|modifier| modifier.with_origin(origin.clone()))
                            .collect(),
                    );
                }
                continue;
            }
            // Minion level uses the effective level of the originating gem,
            // including item/passive bonuses and levels granted by supports.
            // A support on any of the gem's effects grants the gem its levels.
            let gem_skill_id = group
                .gems
                .get(gem_index)
                .map_or(skill_id.as_str(), |gem| gem.skill_id.as_str());
            let judgements =
                super::buff_specs::gem_judgements_for_gem(&group, data, gem_skill_id, gem_index);
            let judgement = group_judgement(&group, data, &skill_id);
            let effective_gem_level = gem_level
                .saturating_add(global_level_bonus.unwrap_or_else(|| {
                    crate::skill_env::additional_gem_levels(
                        gem_level_bonuses,
                        data,
                        gem_skill_id,
                        corrupted,
                    )
                }))
                .saturating_add(support_granted_gem_levels(&judgements, group.gems, data));
            // A skill that says how many minions it summons ("Summons {0}
            // Hyenas") creates that many of each kind; any other creates as
            // many as the kind's limit.
            let own_count = own_minion_count(
                data,
                &skill_id,
                effective_gem_level,
                quality,
                stat_set_index,
                session,
                use_alt_quality,
            );
            // Manifest Weapon is a Companion despite being undamageable.
            // Only the companion life pool needs the damageability exclusion.
            let effect = data.effect(&skill_id);
            let is_companion =
                effect.is_some_and(|e| e.skill_types.iter().any(|t| t == "Companion"));
            let is_undamageable =
                effect.is_some_and(|e| e.skill_types.iter().any(|t| t == "MinionsAreUndamagable"));
            // `granted_effect_stat_sets` marks reviving persistent minions via the
            // `is_resummoning_minion` implicit stat, excluding persistent reservation
            // buffs that spawn temporary non-reviving minions (e.g. Raging Spirits,
            // Ravenous Swarm, Azmerian Swarm).
            let is_reviving = data.effect_has_implicit_stat(&skill_id, "is_resummoning_minion");
            // (#12) The minion-side payload of a compatible support in the same group
            // (vendor: a support statmap's `MinionModifier LIST` is merged into the
            // supported skill's skillModList → `addMinionModifiers` injects it into
            // **that skill's** minion modDB, in-group scope). Data channel =
            // `map_minion_life_stat` (the first batch only covers inner Life, e.g.
            // Loyalty's −30% more minion life).
            // What the character grants this skill's minions: every
            // `MinionModifier` from its items, tree, jewels and
            // configuration whose own tags hold for this skill.
            let skill_types = data.effect(&skill_id).map_or(SkillTypes::NONE, |e| {
                e.skill_type_bits(data.skill_type_table())
            });
            let mut group_minion_modifiers = session.minion_modifiers_for(skill_types.clone());
            if let Some(item) = copied_item {
                for (kind, min, max) in
                    super::weapon::copied_weapon_damage(item, data.as_weapon_item_lookup())
                {
                    for (bound, value) in [("Min", min), ("Max", max)] {
                        group_minion_modifiers.push(MinionModifierEntry {
                            inner: crate::Modifier::number(
                                format!("{kind:?}Damage{bound}"),
                                pobr_data::modifier::ModType::Base,
                                value,
                            )
                            .with_origin(stat_origin(
                                &skill_id,
                                SourceKind::SkillGem,
                                "copied_weapon",
                                value,
                            )),
                            minion_type: None,
                        });
                    }
                }
            }
            // What of the character's attributes this skill's minions gain:
            // "Minions gain your Strength", Sturdy Ally's "Companions gain
            // your Strength".
            let infusion = AttributeInfusion {
                player_strength: session.attribute("Strength"),
                player_dexterity: session.attribute("Dexterity"),
                strength_added: session.has_flag("StrengthAddedToMinions")
                    || (data
                        .effect(&skill_id)
                        .is_some_and(|e| e.skill_types.iter().any(|t| t == "Companion"))
                        && session.has_flag("StrengthAddedToCompanions")),
                half_strength_added: session.has_flag("HalfStrengthAddedToMinions"),
                dexterity_added: session.has_flag("DexterityAddedToMinions"),
            };
            // What the summoning skill's own stats, and those of the supports
            // that apply to it, grant its minions.
            let own_stats = data.effect_stats_with_quality(
                &skill_id,
                effective_gem_level,
                quality,
                stat_set_index,
                use_alt_quality,
            );
            let has_native_inherent_damage = own_stats
                .all()
                .any(|stat| stat.stat == skill_stats::HIDDEN_MINION_DAMAGE);
            group_minion_modifiers.extend(stat_minion_modifiers(
                &skill_id,
                SourceKind::SkillGem,
                &own_stats,
                quality,
                facts,
            ));
            for sup in &judgement.compatible {
                let sup_gem = &group.gems[sup.gem_index];
                let set_index = support_stat_set_index(sup, group.gems);
                let stats = data.effect_stats_with_quality(
                    &sup.effect_id,
                    sup_gem.gem_level,
                    sup_gem.quality,
                    set_index,
                    use_alt_quality,
                );
                group_minion_modifiers.extend(stat_minion_modifiers(
                    &sup.effect_id,
                    SourceKind::SupportGem,
                    &stats,
                    sup_gem.quality,
                    facts,
                ));
                let Some(catalog) = data.stat_map_catalog() else {
                    continue;
                };
                let set_key = data.selected_set_key(&sup.effect_id, set_index);
                for ds in stats.merged() {
                    if ds.value == 0.0 || skill_stats::is_minion_stat(&ds.stat) {
                        continue;
                    }
                    for inner in crate::rules::stat_map_engine::map_minion_life_stat(
                        catalog,
                        &sup.effect_id,
                        set_key.as_deref(),
                        &ds.stat,
                        ds.value,
                    ) {
                        group_minion_modifiers.push(MinionModifierEntry {
                            inner: inner.with_origin(minion_effect_stat_origin(
                                &sup.effect_id,
                                SourceKind::SupportGem,
                                &stats,
                                &ds,
                                sup_gem.quality,
                            )),
                            minion_type: None,
                        });
                    }
                }
            }
            let squire_level = if is_squire {
                Some(equipment.player_level().saturating_sub(1).max(1))
            } else {
                None
            };
            let minion_level = squire_level.unwrap_or_else(|| {
                pobr_calc::calc::minion_level_from_gem_level(effective_gem_level)
            });
            let squire_ctx = is_squire.then(|| {
                build_squire_context(SquireContextInput {
                    group: &group,
                    data,
                    equipment,
                    squire_own_stats: &own_stats,
                    gem_level_bonuses,
                    selected,
                    chosen_skill,
                    squire_level: minion_level,
                    use_alt_quality,
                })
            });
            for minion_id in minion_ids {
                let counted = seen.insert(minion_id.clone());
                let Some(def) = data.minion_def(minion_id) else {
                    // minion_list references a minion not in the catalog (the foreign
                    // key is verified to have zero dangling references — defensive
                    // skip, theoretically unreachable).
                    continue;
                };
                // The limit only affects `Multiplier:SummonedMinion` (per-minion mods +
                // DPS aggregation count), not a single minion's life/defence.
                let created_limit = {
                    let base = own_count.unwrap_or_else(|| minion_limit(&*session, def));
                    // temporary_minion_limit_+: a minion skill with a
                    // duration summons temporary minions, unlike a
                    // persistent reservation with no duration.
                    let extra = if data
                        .skill_type_table()
                        .contains(&skill_types, SkillTypes::DURATION)
                    {
                        session.base_sum("TemporaryMinionLimit").max(0.0) as u32
                    } else {
                        0
                    };
                    base.saturating_add(extra)
                };
                if is_companion && group.active_in_weapon_set && created_limit > 0 {
                    companion_kinds.insert(minion_id.clone());
                }
                let limit = if counted { created_limit } else { 0 };
                let def = def.clone();
                let mut minion_modifiers = group_minion_modifiers.clone();
                let (
                    skill,
                    hand_weapons,
                    is_dual_wielding,
                    using_shield,
                    weapon_type_conditions,
                    incompatible_weapon,
                ) = if let Some(squire) = &squire_ctx {
                    minion_modifiers.extend(squire.modifiers.iter().cloned());
                    (
                        squire.skill.clone(),
                        squire.hand_weapons.clone(),
                        squire.is_dual_wielding,
                        squire.using_shield,
                        squire.weapon_type_conditions.clone(),
                        squire.incompatible_weapon,
                    )
                } else {
                    let skill = minion_skill(data, &def, chosen_skill, minion_level);
                    minion_modifiers.extend(minion_skill_modifiers(
                        &group,
                        data,
                        &skill_id,
                        &skill,
                        minion_level,
                        use_alt_quality,
                    ));
                    (skill, Vec::new(), false, false, Vec::new(), false)
                };
                // `add_minion_from_def` internally maps gem level to monster level via
                // `minion_level_from_gem_level` (the default rule at
                // CalcActiveSkill.lua:948), so the effective gem level (including the
                // +N to Level bonus) is passed here and must not be pre-resolved
                // (otherwise the mapping would apply twice).
                session.add_minion_from_def(
                    &def,
                    effective_gem_level,
                    limit,
                    minion_modifiers,
                    Vec::new(),
                    infusion,
                    pobr_calc::calc::MinionOrigin {
                        summoner: Some((group_index, gem_index)),
                        summoned_by: skill_id.clone(),
                        is_companion,
                        is_undamageable,
                        is_reviving,
                        skill,
                        picked_monster: picks_a_monster(data, &skill_id),
                        has_native_inherent_damage,
                        copied_weapon: copied_weapon.map(|weapon| pobr_calc::calc::WeaponBase {
                            hit_min: weapon.phys_min,
                            hit_max: weapon.phys_max,
                            attack_rate: Some(weapon.attack_rate),
                            crit_chance: weapon.crit_chance,
                            flags: weapon.flags,
                            range: weapon.range,
                        }),
                        level_override: squire_level,
                        hand_weapons,
                        has_own_attributes: is_squire,
                        is_dual_wielding,
                        using_shield,
                        weapon_type_conditions,
                        incompatible_weapon,
                    },
                );
                let curses_enabled = if is_companion {
                    session.has_flag("CompanionCursesEnabled")
                } else if picks_a_monster(data, &skill_id) {
                    session.has_flag("SpectreCursesEnabled")
                } else {
                    false
                };
                if curses_enabled {
                    for spec in super::buff_specs::minion_curse_specs(
                        data,
                        &group,
                        &def,
                        minion_level,
                        use_alt_quality,
                    ) {
                        session.add_last_minion_buff_skill(spec);
                    }
                }
            }
        }
    });
    // Count identities, not the capacity of a pack or repeated copies of a
    // summoning skill. Presence exclusions are resolved with the other counts.
    session.add_player_modifiers(vec![
        crate::Modifier::number(
            "DifferentCompanions",
            pobr_data::modifier::ModType::Base,
            companion_kinds.len() as f64,
        )
        .with_origin(ModifierSource::new(SourceId::new(
            SourceKind::GameConstant,
            "minion.companion_kinds",
        ))),
    ]);
}

/// How many different kinds of Reviving Minion the character summons: the
/// distinct skills of the `Minion` and `Persistent` types among its enabled
/// groups.
fn reviving_minion_kinds(groups: &dyn SocketGroupView, data: &dyn MinionEnv) -> u32 {
    let mut kinds = std::collections::BTreeSet::new();
    groups.for_each_enabled_group(&mut |group| {
        for gem in group.gems {
            let Some(effect) = data.effect(&gem.skill_id) else {
                continue;
            };
            let has = |name: &str| effect.skill_types.iter().any(|t| t == name);
            if !effect.is_support && has("Minion") && has("Persistent") {
                kinds.insert(gem.skill_id.clone());
            }
        }
    });
    kinds.len() as u32
}

/// Where a stat of the skill `effect_id` came from.
fn stat_origin(effect_id: &str, kind: SourceKind, stat: &str, value: f64) -> ModifierSource {
    ModifierSource::new(SourceId::new(kind, format!("minion.{effect_id}.{stat}")))
        .with_raw_text(format!("minion {effect_id} {stat} ({value})"))
}

/// Keep minion-specific mappings' quality provenance as well as their raw total.
fn minion_effect_stat_origin(
    effect_id: &str,
    kind: SourceKind,
    stats: &crate::skill_env::EffectStats,
    stat: &pobr_data::catalog::SkillDamageStat,
    quality: u32,
) -> ModifierSource {
    let quality_value: f64 = stats
        .quality
        .iter()
        .filter(|row| row.stat == stat.stat)
        .map(|row| row.value)
        .sum();
    if quality_value == 0.0 {
        return stat_origin(effect_id, kind, &stat.stat, stat.value);
    }
    ModifierSource::new(SourceId::new(
        SourceKind::GemQuality,
        format!("gem.{effect_id}.q{quality}.{}", stat.stat),
    ))
    .with_parent(SourceId::new(
        kind,
        format!("minion.{effect_id}.{}", stat.stat),
    ))
    .with_raw_text(format!(
        "minion {effect_id} {} (base {} + quality {quality_value} = {})",
        stat.stat,
        stat.value - quality_value,
        stat.value
    ))
}

/// What the stats `stats` of the skill `effect_id` grant its minions
/// ([`skill_stats::minion_modifiers`]).
fn stat_minion_modifiers(
    effect_id: &str,
    kind: SourceKind,
    stats: &crate::skill_env::EffectStats,
    quality: u32,
    facts: skill_stats::SummonedMinions,
) -> Vec<MinionModifierEntry> {
    let mut entries = Vec::new();
    for ds in stats.merged() {
        if ds.value == 0.0 {
            continue;
        }
        let modifiers =
            if ds.stat == "non_skill_base_physical_damage_%_to_convert_to_random_element" {
                // On a summoning skill this is its minions' conversion (Azmerian Swarm).
                Some(vec![crate::Modifier::number(
                    "PhysicalDamageConvertToRandom",
                    pobr_data::modifier::ModType::Base,
                    ds.value,
                )])
            } else {
                skill_stats::minion_modifiers(&ds.stat, ds.value, facts)
            };
        let Some(modifiers) = modifiers else {
            continue;
        };
        for modifier in modifiers {
            entries.push(MinionModifierEntry {
                inner: modifier.with_origin(minion_effect_stat_origin(
                    effect_id,
                    kind.clone(),
                    stats,
                    &ds,
                    quality,
                )),
                minion_type: None,
            });
        }
    }
    entries
}

/// The skill a minion of `def` uses: the one the player chose (`chosen`,
/// counting from 1 among the monster's skills the data has, the last when
/// it is past them), else the first.
fn minion_skill(
    data: &dyn MinionEnv,
    def: &pobr_data::minion::MinionDef,
    chosen: Option<u32>,
    minion_level: u32,
) -> pobr_calc::calc::MinionSkill {
    let skills: Vec<(&String, &pobr_data::catalog::GrantedEffectDef)> = def
        .skill_list
        .iter()
        .filter_map(|id| data.effect(id).map(|effect| (id, effect)))
        .collect();
    let index = chosen.unwrap_or(1).clamp(1, skills.len().max(1) as u32) as usize - 1;
    skills
        .get(index)
        .map(|(id, effect)| {
            let stats = data.effect_stats(id, 1, 0, None);
            let has = |name| {
                stats
                    .all()
                    .any(|stat| stat.stat == name && stat.value != 0.0)
            };
            // A generic basic attack lists both Melee and Projectile types.
            // Its arrow/wand stats are capabilities; the equipped weapon
            // determines the hit. An explicitly projectile stat set wins,
            // and absent weapon metadata must not invent a melee weapon.
            let arrows = has("skill_can_fire_arrows");
            let wands = has("skill_can_fire_wand_projectiles");
            let projectile_hit = if effect.skill_types.iter().any(|kind| kind == "Attack")
                && (arrows || wands)
            {
                if has(super::STAT_IS_PROJECTILE) {
                    Some(true)
                } else {
                    def.weapon_type1
                        .as_deref()
                        .or(def.weapon_type2.as_deref())
                        .map(|weapon| (arrows && weapon == "Bow") || (wands && weapon == "Wand"))
                        .or_else(|| {
                            def.monster_tags
                                .iter()
                                .any(|tag| tag == "is_unarmed")
                                .then_some(false)
                        })
                }
            } else {
                None
            };
            pobr_calc::calc::MinionSkill {
                id: (*id).clone(),
                types: effect.skill_types.clone(),
                skill_types: effect.skill_type_bits(data.skill_type_table()),
                projectile_hit,
                cast_time: effect.cast_time.map_or_default(|ms| f64::from(ms) / 1000.0),
                damage_multiplier: {
                    let level = minion_skill_level(data, id, minion_level);
                    data.selected_set_level_row(id, level, None)
                        .map(|row| row.damage_multiplier)
                        .or_else(|| {
                            data.effect_level_row(id, level)
                                .and_then(|row| row.base_multiplier)
                        })
                },
                command: stats
                    .all()
                    .any(|stat| stat.stat == skill_stats::COMMAND_SKILL_STAT),
                hit_flags_override: None,
                skip_slam_aftershocks: false,
            }
        })
        .unwrap_or_default()
}

/// The level of the minion skill `skill_id` a minion of `minion_level`
/// uses: the highest whose level requirement it meets, the first when the
/// data gives no requirements.
pub(super) fn minion_skill_level(data: &dyn MinionEnv, skill_id: &str, minion_level: u32) -> u32 {
    let mut level = 1;
    for next in 2..=100 {
        match data.effect_level_row(skill_id, next) {
            Some(row)
                if row.level == next
                    && row.level_requirement.is_some_and(|req| req <= minion_level) =>
            {
                level = next;
            }
            _ => break,
        }
    }
    level
}

/// What a minion's own skill gets: the stats of that skill at the minion's
/// level, its cooldown and stored uses, a spell's critical hit chance, and
/// the stats of the supports in the summoning skill's group that can
/// support it. A support on a minion gem supports the skills its minions use
/// ("Supported Skills have 25% increased Attack Speed" is the minions'
/// attack speed), judged by the minion skill's types; the minion skill is
/// not a gem's, so a support for gems only does not apply.
fn minion_skill_modifiers(
    group: &crate::skill_env::EnabledGroup<'_>,
    data: &dyn MinionEnv,
    summon_skill_id: &str,
    skill: &pobr_calc::calc::MinionSkill,
    minion_level: u32,
    use_alt_quality: bool,
) -> Vec<MinionModifierEntry> {
    if !skill.is_known() {
        return Vec::new();
    }
    let mut ctx = crate::skill_env::StatMapCtx::data(data.stat_map_catalog());
    let level = minion_skill_level(data, &skill.id, minion_level);
    let own: Vec<_> = data
        .effect_stats_at_user_level(&skill.id, level, minion_level)
        .all()
        .cloned()
        .collect();
    let set_key = data.selected_set_key(&skill.id, None);
    // An attack crits at the monster's weapon's chance.
    let row = data.effect_level_row(&skill.id, level);
    let mut modifiers = crate::skill_env::skill_base_modifiers(
        &skill.id,
        row.and_then(|row| row.cooldown_ms)
            .map(|ms| f64::from(ms) / 1000.0),
        row.and_then(|row| row.stored_uses),
        None,
        row.and_then(|row| row.crit_chance)
            .filter(|_| !skill.uses_weapon()),
        data.selected_set_level_row(&skill.id, level, None)
            .and_then(|row| row.skill_attack_speed_more),
    );
    if skill.uses_weapon()
        && let Some(speed) = row.and_then(|row| row.attack_speed_multiplier)
    {
        modifiers.push(
            crate::Modifier::number("AttackSpeed", pobr_data::modifier::ModType::More, speed)
                .with_origin(stat_origin(
                    &skill.id,
                    SourceKind::SkillGem,
                    "attack_speed_multiplier",
                    speed,
                )),
        );
    }
    modifiers.extend(crate::skill_env::mapped_stat_modifiers(
        &mut ctx,
        &own,
        SourceKind::SkillGem,
        &skill.id,
        &skill.id,
        set_key.as_deref(),
    ));
    // Ruzhan's Brand has spell hit damage but no raw `Damage` skill type.
    // Derive support eligibility from this selected skill's intrinsic hit
    // payload, before supports add damage; a sibling's hit or `Spell` alone
    // does not make a non-damaging skill eligible.
    let has_hit_damage = !own
        .iter()
        .any(|stat| stat.stat == "base_deal_no_damage" && stat.value != 0.0)
        && own.iter().any(|stat| {
            stat.value > 0.0
                && matches!(
                    stat.stat.as_str(),
                    "spell_minimum_base_physical_damage"
                        | "spell_maximum_base_physical_damage"
                        | "spell_minimum_base_fire_damage"
                        | "spell_maximum_base_fire_damage"
                        | "spell_minimum_base_cold_damage"
                        | "spell_maximum_base_cold_damage"
                        | "spell_minimum_base_lightning_damage"
                        | "spell_maximum_base_lightning_damage"
                        | "spell_minimum_base_chaos_damage"
                        | "spell_maximum_base_chaos_damage"
                )
        });
    let judgement = group_judgement_with_hit(
        group,
        data,
        &skill.id,
        false,
        has_hit_damage,
        Some(summon_skill_id),
    );
    for sup in &judgement.compatible {
        let gem = &group.gems[sup.gem_index];
        let set_index = support_stat_set_index(sup, group.gems);
        let stats = data.effect_stats_with_quality(
            &sup.effect_id,
            gem.gem_level,
            gem.quality,
            set_index,
            use_alt_quality,
        );
        let set_key = data.selected_set_key(&sup.effect_id, set_index);
        modifiers.extend(crate::skill_env::mapped_effect_stat_modifiers(
            &mut ctx,
            &stats,
            SourceId::new(SourceKind::SupportGem, &sup.effect_id),
            &sup.effect_id,
            set_key.as_deref(),
            gem.quality,
        ));
    }
    modifiers
        .into_iter()
        .filter(|modifier| !matches!(modifier.name.as_str(), "MinionModifier" | "CurseEffect"))
        .map(|inner| MinionModifierEntry {
            inner,
            minion_type: None,
        })
        .collect()
}

/// Supports that apply to a summoned minion's skills also charge their cost
/// multiplier to the summoning skill. Keep their offensive payload off the
/// summoner. The CreatesMinion marker lets Minion Splash require both a minion
/// source and a melee strike; other skill types belong to the minion itself.
pub(super) fn minion_supports_for_cost(
    group: &crate::skill_env::EnabledGroup<'_>,
    data: &(impl MinionLookup + EffectLookup + ?Sized),
    skill_id: &str,
) -> Vec<crate::skill_env::CompatibleSupport> {
    let mut seen = std::collections::HashSet::new();
    minion_support_judgements(group, data, skill_id)
        .into_iter()
        .flat_map(|judgement| judgement.compatible)
        .filter(|support| seen.insert((support.gem_index, support.effect_id.clone())))
        .collect()
}

/// A support can modify a summoning gem through any of its minion's skills.
/// Keep the individual judgements for gem properties too: Uhtred's support
/// count includes Chain on a Skeletal Sniper's projectile attack.
pub(super) fn minion_support_judgements(
    group: &crate::skill_env::EnabledGroup<'_>,
    data: &(impl MinionLookup + EffectLookup + ?Sized),
    skill_id: &str,
) -> Vec<crate::skill_env::GroupSupportJudgement> {
    let chosen = group
        .gems
        .iter()
        .find(|gem| {
            gem.skill_id == skill_id
                || data
                    .additional_effects(&gem.skill_id)
                    .iter()
                    .any(|id| id == skill_id)
        })
        .and_then(|gem| gem.minion.as_deref());
    minion_support_judgements_for_chosen(group, data, skill_id, chosen)
}

/// [`minion_support_judgements`] scoped to a single originating gem's chosen
/// monster (`chosen`), so duplicate summon gems in one group never leak their
/// monsters into each other.
pub(super) fn minion_support_judgements_for_chosen(
    group: &crate::skill_env::EnabledGroup<'_>,
    data: &(impl MinionLookup + EffectLookup + ?Sized),
    skill_id: &str,
    chosen: Option<&str>,
) -> Vec<crate::skill_env::GroupSupportJudgement> {
    use std::collections::HashSet;

    let Some(summon) = data.effect(skill_id).filter(|effect| {
        !effect.cannot_be_supported && effect.skill_types.iter().any(|t| t == "CreatesMinion")
    }) else {
        return Vec::new();
    };
    let summon_types: HashSet<_> = summon.skill_types.iter().cloned().collect();
    let mut candidates: Vec<_> = group
        .gems
        .iter()
        .enumerate()
        .flat_map(|(gem_index, gem)| {
            std::iter::once(gem.skill_id.as_str())
                .chain(
                    data.additional_effects(&gem.skill_id)
                        .iter()
                        .map(String::as_str),
                )
                .filter_map(move |effect_id| {
                    data.effect(effect_id)
                        .filter(|effect| effect.is_support)
                        .map(|effect| SupportCandidate {
                            gem_index,
                            effect_id,
                            effect,
                            from_active_gem: data
                                .effect(&gem.skill_id)
                                .is_some_and(|e| !e.is_support),
                        })
                })
        })
        .collect();
    // Minion types cannot bypass the support's restriction on borrowing them
    // (Bursting Plague), explicit minion exclusion (Clash), or exclusions on
    // undamageable summons. Direct summoner compatibility is handled separately.
    candidates.retain(|support| can_borrow_minion_types(support, &summon_types));
    let mut judgements = Vec::new();
    for minion in summoned_minions(data, skill_id, chosen) {
        let Some(def) = data.minion_def(minion) else {
            continue;
        };
        for id in &def.skill_list {
            let Some(effect) = data.effect(id) else {
                continue;
            };
            let mut types: HashSet<_> = effect.skill_types.iter().cloned().collect();
            types.insert("CreatesMinion".into());
            judgements.push(judge_group_supports(
                &types,
                effect.cannot_be_supported,
                false,
                &effect.weapon_restrictions,
                &candidates,
            ));
        }
    }
    judgements
}

/// Borrowing a minion's skill types, including inferred hit capability, cannot
/// bypass exclusions on its summoning skill. Direct compatibility is separate.
fn can_borrow_minion_types(
    support: &SupportCandidate<'_>,
    summon_types: &std::collections::HashSet<String>,
) -> bool {
    !support.effect.ignore_minion_types
        && !crate::rules::skill_type_expr::matches(
            &support.effect.exclude_skill_types,
            summon_types,
        )
}

/// Whether the skill `skill_id` makes a monster the player picks its minion:
/// a Spectre, or a tamed beast.
fn picks_a_monster(data: &(impl EffectLookup + ?Sized), skill_id: &str) -> bool {
    data.effect(skill_id).is_some_and(|effect| {
        matches!(
            effect.active_skill.as_deref(),
            Some("summon_beast" | "summon_spectre")
        )
    })
}

/// The minions the skill `skill_id` summons. A Spectre's or a tamed beast's
/// gem summons the monster the player chose for it (`chosen`, PoB's `<Gem
/// skillMinion>`), as does a skill with no minions of its own. Pack skills
/// require a catalog mapping to their own actors.
pub fn summoned_minions<'a>(
    data: &'a (impl MinionLookup + EffectLookup + ?Sized),
    skill_id: &str,
    chosen: Option<&'a str>,
) -> Vec<&'a String> {
    let own = data.effect_minion_list(skill_id);
    let creates_pack = data.effect(skill_id).is_some_and(|effect| {
        effect
            .skill_types
            .iter()
            .any(|kind| kind == "CreatesPackCompanion")
    });
    if let Some(id) = chosen
        && (picks_a_monster(data, skill_id) || (own.is_empty() && !creates_pack))
        && let Some(def) = data.minion_def(id)
    {
        return vec![&def.id];
    }
    own.iter().collect()
}

/// How much one Umbral Soul of the minions of the skill `skill_id` grants,
/// when its minions can become Souls.
fn soul_magnitude(
    data: &dyn MinionEnv,
    skill_id: &str,
    level: u32,
    quality: u32,
    set_index: Option<u32>,
    use_alt_quality: bool,
) -> Option<f64> {
    let magnitude: f64 = data
        .effect_stats_with_quality(skill_id, level, quality, set_index, use_alt_quality)
        .all()
        .filter(|ds| ds.stat == umbral_souls::SOUL_MAGNITUDE)
        .map(|ds| ds.value)
        .sum();
    (magnitude > 0.0).then_some(magnitude)
}

/// How many minions of each kind the skill `skill_id` creates at `level`,
/// when one of its stats says ([`skill_stats::is_summoned_minion_count`]).
fn own_minion_count(
    data: &dyn MinionEnv,
    skill_id: &str,
    level: u32,
    quality: u32,
    set_index: Option<u32>,
    session: &dyn MinionSession,
    use_alt_quality: bool,
) -> Option<u32> {
    // The game's skill_cross_slash_triggered_summon_+_wolves stats add
    // wolves to the one summoned per activation: +0 for a Rare, +1 for
    // a Unique. number_of_wolves_allowed is the cap, not the spawn count.
    if skill_id == "WolfPounceSummonWolfPlayer" {
        let rarity_stat = if session.enemy_has_flag("Condition:Unique") {
            "skill_cross_slash_triggered_summon_+_wolves_if_unique"
        } else if session.enemy_has_flag("Condition:Rare")
            || session.enemy_has_flag("Condition:RareOrUnique")
        {
            "skill_cross_slash_triggered_summon_+_wolves_if_rare"
        } else {
            return Some(1);
        };
        let extra: f64 = data
            .effect_stats_with_quality(skill_id, level, quality, set_index, use_alt_quality)
            .all()
            .filter(|ds| ds.stat == rarity_stat)
            .map(|ds| ds.value)
            .sum();
        return Some((1.0 + extra).max(0.0) as u32);
    }
    let mut count = None;
    let mut limit_bonus = 0.0;
    for ds in data
        .effect_stats_with_quality(skill_id, level, quality, set_index, use_alt_quality)
        .all()
    {
        if skill_stats::is_summoned_minion_count(&ds.stat) {
            *count.get_or_insert(0.0) += ds.value;
            // This stat is a base cap, unlike a pack size or spawn count.
            // Add the completed player's named bonus once, even if both the
            // skill and its quality contribute to the native cap.
            if ds.stat == "base_number_of_zombies_allowed" {
                limit_bonus = session.base_sum("ActiveZombieLimit");
            } else if ds.stat == "base_number_of_living_lightning_allowed" {
                limit_bonus = session.base_sum("ActiveLivingLightningLimit");
            } else if ds.stat == "maximum_hatching_elementals_allowed" {
                limit_bonus = session.base_sum("ActiveSkitteringStoneLimit");
            }
        }
    }
    count.map(|total: f64| (total + limit_bonus).max(0.0) as u32)
}

/// How many of the minion `def` its skill creates: the player's BASE sum of
/// the minion's limit stat (e.g. `ActiveZombieLimit`), at least one.
fn minion_limit(session: &dyn MinionSession, def: &pobr_data::minion::MinionDef) -> u32 {
    let limit_stat = def.limit.to_pob2_str();
    if limit_stat.is_empty() {
        return 1;
    }
    let summed = session.base_sum(limit_stat);
    if summed >= 1.0 { summed as u32 } else { 1 }
}

/// Runs the group support judgement for `skill_id` over an [`EnabledGroup`] (the
/// engine-semantics counterpart of `pobr-build`'s `judge_group_supports` wrapper):
/// assembles candidates from the group's gems + additional granted effects.
fn group_judgement(
    group: &crate::skill_env::EnabledGroup<'_>,
    data: &dyn MinionEnv,
    skill_id: &str,
) -> crate::skill_env::GroupSupportJudgement {
    group_judgement_from(group, data, skill_id, group.from_gem)
}

/// [`group_judgement`] for a skill that does (`from_gem`) or does not come
/// from a gem.
pub(super) fn group_judgement_from(
    group: &crate::skill_env::EnabledGroup<'_>,
    data: &dyn MinionEnv,
    skill_id: &str,
    from_gem: bool,
) -> crate::skill_env::GroupSupportJudgement {
    group_judgement_with_hit(group, data, skill_id, from_gem, false, None)
}

fn group_judgement_with_hit(
    group: &crate::skill_env::EnabledGroup<'_>,
    data: &dyn MinionEnv,
    skill_id: &str,
    from_gem: bool,
    has_hit_damage: bool,
    summon_skill_id: Option<&str>,
) -> crate::skill_env::GroupSupportJudgement {
    use std::collections::HashSet;

    let mut active_skill_types: HashSet<String> = data
        .effect(skill_id)
        .map(|e| e.skill_types.iter().cloned().collect())
        .unwrap_or_default();
    if has_hit_damage {
        active_skill_types.insert("Damage".into());
        active_skill_types.insert("Hit".into());
    }
    let cannot_be_supported = data.effect(skill_id).is_some_and(|e| e.cannot_be_supported);

    let mut candidates: Vec<SupportCandidate<'_>> = group
        .gems
        .iter()
        .enumerate()
        .flat_map(|(i, g)| {
            std::iter::once(g.skill_id.as_str())
                .chain(
                    data.additional_effects(&g.skill_id)
                        .iter()
                        .map(String::as_str),
                )
                .filter_map(move |id| {
                    data.effect(id)
                        .filter(|e| e.is_support)
                        .map(|effect| SupportCandidate {
                            gem_index: i,
                            effect_id: id,
                            effect,
                            from_active_gem: data
                                .effect(&g.skill_id)
                                .is_some_and(|e| !e.is_support),
                        })
                })
        })
        .collect();
    if let Some(summon) = summon_skill_id.and_then(|id| data.effect(id)) {
        let summon_types = summon.skill_types.iter().cloned().collect();
        candidates.retain(|support| can_borrow_minion_types(support, &summon_types));
    }

    judge_group_supports(
        &active_skill_types,
        cannot_be_supported,
        from_gem,
        &[],
        &candidates,
    )
}

/// Whether `skill_id` in `group` is socketed into and used by Summon Squire
/// (`SquireCompanionSupport` is present and compatible with it, or `skill_id`
/// is an additional granted effect of a Squire-delegated gem such as
/// Shattering Palm's Freezing Explosion).
pub fn is_used_by_squire(
    group: &crate::skill_env::EnabledGroup<'_>,
    data: &(impl EffectLookup + ?Sized),
    skill_id: &str,
) -> bool {
    if skill_id == SQUIRE_SUMMON_ID || data.effect(skill_id).is_none_or(|e| e.is_support) {
        return false;
    }
    let has_squire_support = group.gems.iter().any(|g| {
        g.skill_id == SQUIRE_SUMMON_ID
            || data
                .additional_effects(&g.skill_id)
                .iter()
                .any(|id| id == SQUIRE_SUPPORT_ID)
    });
    if !has_squire_support {
        return false;
    }
    let directly_supported = |id: &str| {
        let scoped = crate::skill_env::EnabledGroup {
            from_gem: true,
            equipped_weapon_classes: None,
            ..*group
        };
        super::buff_specs::group_judgement_with_weapons(&scoped, data, id, None)
            .compatible
            .iter()
            .any(|sup| sup.effect_id == SQUIRE_SUPPORT_ID)
    };
    if directly_supported(skill_id) {
        return true;
    }
    group.gems.iter().any(|g| {
        g.skill_id != SQUIRE_SUMMON_ID
            && g.skill_id != skill_id
            && data
                .additional_effects(&g.skill_id)
                .iter()
                .any(|id| id == skill_id)
            && data.effect(&g.skill_id).is_some_and(|e| !e.is_support)
            && directly_supported(&g.skill_id)
    })
}

fn pick_socketed_squire_gem<'a>(
    socketed: &[(usize, &'a GemInput)],
    data: &(impl EffectLookup + ?Sized),
    chosen_skill: Option<u32>,
) -> Option<(usize, &'a GemInput)> {
    if socketed.is_empty() {
        return None;
    }
    let picked = match chosen_skill {
        Some(choice) => {
            let pos = (choice.max(1) as usize - 1).min(socketed.len() - 1);
            socketed[pos]
        }
        None => socketed
            .iter()
            .copied()
            .find(|(_, g)| data.effect(&g.skill_id).is_some_and(|e| e.is_attack()))
            .unwrap_or(socketed[0]),
    };
    Some(picked)
}

/// Picks the socketed active skill in `group` that Squire executes (matching
/// [`build_squire_context`]'s selection rule: explicit `minion_skill` choice,
/// otherwise the first socketed Attack skill, falling back to the first socketed skill).
pub fn squire_selected_socketed_skill<'a>(
    group: &'a crate::skill_env::EnabledGroup<'a>,
    data: &(impl EffectLookup + ?Sized),
    chosen_skill: Option<u32>,
) -> Option<&'a str> {
    let socketed: Vec<(usize, &GemInput)> = group
        .gems
        .iter()
        .enumerate()
        .filter(|(_, gem)| is_used_by_squire(group, data, &gem.skill_id))
        .collect();
    pick_socketed_squire_gem(&socketed, data, chosen_skill).map(|(_, gem)| gem.skill_id.as_str())
}

struct ResolvedSquireWeapons {
    main_hand: Option<(crate::skill_env::WeaponContribution, String, bool)>,
    off_hand: Option<(crate::skill_env::WeaponContribution, String)>,
    using_shield: bool,
    off_hand_valid: bool,
    weapon_classes: Vec<String>,
}

fn resolve_squire_weapons(
    equipment: &dyn crate::skill_env::EquipmentView,
    data: &(impl EffectLookup + crate::skill_env::weapon::WeaponItemLookup + ?Sized),
) -> ResolvedSquireWeapons {
    let allowed_weapons = data
        .effect(SQUIRE_SUPPORT_ID)
        .map(|e| e.support_weapon_restrictions.as_slice())
        .unwrap_or(&[]);
    let is_valid_squire_weapon = |item: &pobr_data::item::Item| -> Option<(
        crate::skill_env::WeaponContribution,
        String,
        bool,
    )> {
        let base_name = item.base.to_string();
        let base = data.base_item(&base_name)?;
        if base.item_class == "Talisman" {
            return None;
        }
        if !allowed_weapons.is_empty() && !allowed_weapons.contains(&base.item_class) {
            return None;
        }
        let contrib =
            crate::skill_env::weapon_item_contribution(item, data.as_weapon_item_lookup())?;
        let wt = data.weapon_type_info(&base.item_class)?;
        Some((contrib, base.item_class.clone(), wt.one_hand))
    };

    let main_hand = equipment
        .squire_item(SquireSlot::Weapon1)
        .and_then(is_valid_squire_weapon);
    let mh_is_two_hand = main_hand.as_ref().is_some_and(|(_, _, one_hand)| !one_hand);

    let mut using_shield = false;
    let mut off_hand = None;
    let mut off_hand_valid = false;
    let mut weapon_classes = Vec::new();

    if let Some((_, cls, _)) = &main_hand {
        weapon_classes.push(cls.clone());
    }

    if let Some(w2) = equipment.squire_item(SquireSlot::Weapon2) {
        let base_name = w2.base.to_string();
        if let Some(base) = data.base_item(&base_name)
            && is_shield_item_class(&base.item_class)
            && (allowed_weapons.is_empty() || allowed_weapons.contains(&base.item_class))
            && !mh_is_two_hand
        {
            using_shield = true;
            off_hand_valid = true;
            weapon_classes.push(base.item_class.clone());
        } else if let Some((contrib, cls, one_hand)) = is_valid_squire_weapon(w2)
            && one_hand
            && main_hand.as_ref().is_some_and(|(_, _, mh_1h)| *mh_1h)
        {
            off_hand = Some((contrib, cls.clone()));
            off_hand_valid = true;
            weapon_classes.push(cls);
        }
    }

    ResolvedSquireWeapons {
        main_hand,
        off_hand,
        using_shield,
        off_hand_valid,
        weapon_classes,
    }
}

/// Returns a warning if Summon Squire has no compatible weapon equipped for
/// `skill_id`'s weapon restrictions (either unarmed or incompatible class).
pub fn squire_incompatible_weapon_note(
    equipment: &dyn crate::skill_env::EquipmentView,
    data: &(impl EffectLookup + crate::skill_env::weapon::WeaponItemLookup + ?Sized),
    skill_id: &str,
) -> Option<String> {
    let effect = data.effect(skill_id)?;
    if !effect.is_attack() || effect.weapon_restrictions.is_empty() {
        return None;
    }
    let resolved = resolve_squire_weapons(equipment, data);
    if resolved.weapon_classes.is_empty() {
        return Some(format!(
            "Squire:{skill_id}: no compatible weapon equipped (requires [{}])",
            effect.weapon_restrictions.join(", ")
        ));
    }
    if resolved
        .weapon_classes
        .iter()
        .any(|cls| effect.weapon_restrictions.contains(cls))
    {
        return None;
    }
    Some(format!(
        "Squire:{skill_id}: equipped weapon [{}] is incompatible with skill weapon restrictions [{}]",
        resolved.weapon_classes.join(", "),
        effect.weapon_restrictions.join(", ")
    ))
}

struct SquireContext {
    skill: pobr_calc::calc::MinionSkill,
    modifiers: Vec<MinionModifierEntry>,
    hand_weapons: Vec<pobr_calc::calc::HandSource>,
    is_dual_wielding: bool,
    using_shield: bool,
    weapon_type_conditions: Vec<String>,
    incompatible_weapon: bool,
}

struct SquireEquipment {
    modifiers: Vec<MinionModifierEntry>,
    main_hand: Option<(crate::skill_env::WeaponContribution, String)>,
    off_hand: Option<(crate::skill_env::WeaponContribution, String)>,
    weapon_classes: Vec<String>,
    is_dual_wielding: bool,
    using_shield: bool,
    weapon_type_conditions: Vec<String>,
}

struct SquireContextInput<'a> {
    group: &'a crate::skill_env::EnabledGroup<'a>,
    data: &'a dyn MinionEnv,
    equipment: &'a dyn crate::skill_env::EquipmentView,
    squire_own_stats: &'a crate::skill_env::EffectStats,
    gem_level_bonuses: &'a [crate::skill_env::GemPropertyBonus],
    selected: Option<crate::skill_env::ActiveEffect<'a>>,
    chosen_skill: Option<u32>,
    squire_level: u32,
    use_alt_quality: bool,
}

fn build_squire_context(input: SquireContextInput<'_>) -> SquireContext {
    let SquireContextInput {
        group,
        data,
        equipment,
        squire_own_stats,
        gem_level_bonuses,
        selected,
        chosen_skill,
        squire_level,
        use_alt_quality,
    } = input;
    let mut modifiers = Vec::new();
    let eq = build_squire_equipment(equipment, data, squire_level);
    modifiers.extend(eq.modifiers);

    // Squire base attributes from Summon Squire gem level (`additional_all_attributes`).
    let base_all_attrs: f64 = squire_own_stats
        .merged()
        .into_iter()
        .filter(|s| s.stat == "additional_all_attributes")
        .map(|s| s.value)
        .sum();
    if base_all_attrs != 0.0 {
        for attr in ["Strength", "Dexterity", "Intelligence"] {
            modifiers.push(MinionModifierEntry {
                inner: crate::Modifier::number(
                    attr,
                    pobr_data::modifier::ModType::Base,
                    base_all_attrs,
                )
                .with_origin(stat_origin(
                    SQUIRE_SUMMON_ID,
                    SourceKind::SkillGem,
                    "additional_all_attributes",
                    base_all_attrs,
                )),
                minion_type: None,
            });
        }
    }

    // Collect every enabled active skill gem in the group that Squire can use.
    let socketed: Vec<(usize, &GemInput)> = group
        .gems
        .iter()
        .enumerate()
        .filter(|(_, gem)| is_used_by_squire(group, data, &gem.skill_id))
        .collect();

    // Squire gains +25 to each required attribute per socketed skill gem
    // (doubled to +50 for single-attribute skills like Sunder).
    let per_gem_attr: f64 = squire_own_stats
        .merged()
        .into_iter()
        .filter(|s| s.stat == "mercenary_companion_attributes_per_socketed_gem_of_attribute")
        .map(|s| s.value)
        .sum();
    if per_gem_attr != 0.0 {
        for (_, gem) in &socketed {
            let Some(def) = data.gem_def_for_effect(&gem.skill_id) else {
                continue;
            };
            let reqs = [
                ("Strength", def.str_pct > 0),
                ("Dexterity", def.dex_pct > 0),
                ("Intelligence", def.int_pct > 0),
            ];
            let count = reqs.iter().filter(|(_, req)| *req).count();
            if count == 0 {
                continue;
            }
            let bonus = if count == 1 {
                per_gem_attr * 2.0
            } else {
                per_gem_attr
            };
            for (attr, req) in reqs {
                if !req {
                    continue;
                }
                modifiers.push(MinionModifierEntry {
                    inner: crate::Modifier::number(attr, pobr_data::modifier::ModType::Base, bonus)
                        .with_origin(stat_origin(
                            SQUIRE_SUMMON_ID,
                            SourceKind::SkillGem,
                            "mercenary_companion_attributes_per_socketed_gem_of_attribute",
                            bonus,
                        )),
                    minion_type: None,
                });
            }
        }
    }

    // Select which socketed skill to calculate for the Squire.
    let picked: Option<(usize, &GemInput, &str, Option<u32>)> = selected
        .and_then(|effect| {
            socketed
                .iter()
                .find(|(idx, _)| *idx == effect.gem_index)
                .map(|&(idx, gem)| (idx, gem, effect.skill_id, effect.stat_set_index))
        })
        .or_else(|| {
            let (idx, gem) = pick_socketed_squire_gem(&socketed, data, chosen_skill)?;
            Some((
                idx,
                gem,
                gem.skill_id.as_str(),
                gem.stat_set_index_for_exact(&gem.skill_id),
            ))
        });

    let Some((_, gem, socketed_skill_id, stat_set_index)) = picked else {
        // No socketed skill yet: bare basic attack using Squire's equipped weapon(s) if any.
        let mut hand_weapons = Vec::new();
        if let Some((mh, _)) = eq.main_hand {
            hand_weapons.push(pobr_calc::calc::HandSource::main_hand(
                weapon_contribution_to_base(mh, 1.0),
            ));
        }
        if let Some((oh, _)) = eq.off_hand {
            hand_weapons.push(pobr_calc::calc::HandSource::off_hand(
                weapon_contribution_to_base(oh, 1.0),
            ));
        }
        return SquireContext {
            skill: pobr_calc::calc::MinionSkill::default(),
            modifiers,
            hand_weapons,
            is_dual_wielding: eq.is_dual_wielding,
            using_shield: eq.using_shield,
            weapon_type_conditions: eq.weapon_type_conditions,
            incompatible_weapon: false,
        };
    };

    // Effective level of the socketed skill gem, squished if Squire's level is insufficient.
    let squire_weapons_slice =
        (!eq.weapon_classes.is_empty()).then_some(eq.weapon_classes.as_slice());
    let scoped_group = crate::skill_env::EnabledGroup {
        from_gem: true,
        equipped_weapon_classes: squire_weapons_slice,
        ..*group
    };
    let socketed_judgement = super::buff_specs::group_judgement_with_weapons(
        &scoped_group,
        data,
        socketed_skill_id,
        squire_weapons_slice,
    );
    let raw_level = gem
        .gem_level
        .saturating_add(gem.global_level_bonus.unwrap_or_else(|| {
            crate::skill_env::additional_gem_levels(
                gem_level_bonuses,
                data,
                &gem.skill_id,
                gem.corrupted,
            )
        }))
        .saturating_add(support_granted_gem_levels(
            std::slice::from_ref(&socketed_judgement),
            group.gems,
            data,
        ));
    let effective_level = squish_gem_level_for_squire(data, &gem.skill_id, raw_level, squire_level);

    let Some(effect) = data.effect(socketed_skill_id) else {
        return SquireContext {
            skill: pobr_calc::calc::MinionSkill::default(),
            modifiers,
            hand_weapons: Vec::new(),
            is_dual_wielding: eq.is_dual_wielding,
            using_shield: eq.using_shield,
            weapon_type_conditions: eq.weapon_type_conditions,
            incompatible_weapon: false,
        };
    };

    let row = data.effect_level_row(socketed_skill_id, effective_level);
    let set_row = data.selected_set_level_row(socketed_skill_id, effective_level, stat_set_index);
    let damage_multiplier = set_row
        .map(|r| r.damage_multiplier)
        .filter(|m| *m > 0.0)
        .or_else(|| row.and_then(|r| r.base_multiplier).filter(|m| *m > 0.0));
    let asm = row
        .and_then(|r| r.attack_speed_multiplier)
        .map_or(1.0, |m| 1.0 + m / 100.0);

    let own_stats = data.effect_stats_with_quality(
        socketed_skill_id,
        effective_level,
        gem.quality,
        stat_set_index,
        use_alt_quality,
    );
    let final_skill_types: Vec<String> = {
        let mut types: Vec<String> = socketed_judgement
            .final_skill_types
            .iter()
            .cloned()
            .collect();
        types.sort_unstable();
        types
    };
    let hit_flags_override = data
        .selected_set_implicit_stats(socketed_skill_id, stat_set_index)
        .map(|implicit_stats| {
            crate::skill_env::stat_set_hit_flags(
                crate::skill_env::skill_type_flags(&final_skill_types),
                implicit_stats,
            )
        });
    let skip_slam_aftershocks = data
        .selected_set_id(socketed_skill_id, stat_set_index)
        .is_some_and(|set_id| crate::skill_env::set_skips_slam_aftershocks(&set_id));
    let skill = pobr_calc::calc::MinionSkill {
        id: socketed_skill_id.to_string(),
        skill_types: crate::skill_env::skill_type_bits(&final_skill_types, data.skill_type_table()),
        types: final_skill_types,
        projectile_hit: None,
        cast_time: effect.cast_time.map_or_default(|ms| f64::from(ms) / 1000.0),
        damage_multiplier,
        command: own_stats
            .all()
            .any(|s| s.stat == skill_stats::COMMAND_SKILL_STAT),
        hit_flags_override,
        skip_slam_aftershocks,
    };

    // Match Squire's equipped weapons against the socketed attack's weapon restrictions.
    // Additional effects (e.g. Shattering Palm's Freezing Explosion) inherit the
    // host gem's weapon restrictions when they declare none of their own.
    let weapon_restrictions: &[String] = if !effect.weapon_restrictions.is_empty() {
        &effect.weapon_restrictions
    } else if socketed_skill_id != gem.skill_id {
        data.effect(&gem.skill_id)
            .map(|host| host.weapon_restrictions.as_slice())
            .unwrap_or(&[])
    } else {
        &[]
    };
    let mut hand_weapons = Vec::new();
    let mut incompatible_weapon = false;
    if skill.uses_weapon() {
        let allows = |cls: &str| {
            weapon_restrictions.is_empty() || weapon_restrictions.iter().any(|r| r == cls)
        };
        if let Some((mh, mh_cls)) = &eq.main_hand
            && allows(mh_cls)
        {
            hand_weapons.push(pobr_calc::calc::HandSource::main_hand(
                weapon_contribution_to_base(*mh, asm),
            ));
        }
        if let Some((oh, oh_cls)) = &eq.off_hand
            && allows(oh_cls)
        {
            hand_weapons.push(pobr_calc::calc::HandSource::off_hand(
                weapon_contribution_to_base(*oh, asm),
            ));
        }
        if hand_weapons.is_empty() && (eq.main_hand.is_some() || !weapon_restrictions.is_empty()) {
            incompatible_weapon = true;
        }
    }

    // Map the socketed skill's own stats and its compatible supports onto Squire.
    let mut ctx = crate::skill_env::StatMapCtx::data(data.stat_map_catalog());
    ctx.poe_1_0_enemy_rules = data.poe_1_0_enemy_rules();
    let set_key = data.selected_set_key(socketed_skill_id, stat_set_index);
    let mut skill_mods = crate::skill_env::skill_base_modifiers(
        socketed_skill_id,
        row.and_then(|r| r.cooldown_ms)
            .map(|ms| f64::from(ms) / 1000.0),
        row.and_then(|r| r.stored_uses),
        None,
        row.and_then(|r| r.crit_chance)
            .filter(|_| !skill.uses_weapon()),
        set_row.and_then(|r| r.skill_attack_speed_more),
    );
    // When using the unarmed monster fallback (no equipped hand_weapons and no weapon
    // restriction), apply attack_speed_multiplier as AttackSpeed MORE; equipped
    // hand_weapons already fold it into hand.weapon.attack_rate before
    // additional_weapon_base_attack_time_ms.
    if hand_weapons.is_empty()
        && !incompatible_weapon
        && skill.uses_weapon()
        && let Some(speed) = row.and_then(|r| r.attack_speed_multiplier)
    {
        skill_mods.push(
            crate::Modifier::number("AttackSpeed", pobr_data::modifier::ModType::More, speed)
                .with_origin(stat_origin(
                    socketed_skill_id,
                    SourceKind::SkillGem,
                    "attack_speed_multiplier",
                    speed,
                )),
        );
    }
    let collect_actor_self_buffs =
        |stats: &crate::skill_env::EffectStats,
         effect_id: &str,
         kind: SourceKind,
         out: &mut Vec<crate::Modifier>| {
            for s in stats.merged() {
                if s.value == 0.0 {
                    continue;
                }
                let is_actor_self_stat = skill_stats::player_buff_effect_name(&s.stat).is_some()
                    || matches!(
                        s.stat.as_str(),
                        "support_fork_forked_projectile_damage_+%_final"
                            | "projectile_damage_+%_final_if_pierced_enemy"
                            | "support_pierce_projectile_damage_+%_final_if_pierced_enemy"
                            | "projectile_damage_+%_if_pierced_enemy"
                    );
                if !is_actor_self_stat {
                    continue;
                }
                if let Some(mods) = skill_stats::player_buff_modifiers(
                    &s.stat,
                    s.value,
                    skill_stats::BuffSkill::default(),
                ) {
                    let origin = stat_origin(effect_id, kind.clone(), &s.stat, s.value);
                    out.extend(mods.into_iter().map(|m| m.with_origin(origin.clone())));
                }
            }
        };
    skill_mods.extend(crate::skill_env::mapped_effect_stat_modifiers(
        &mut ctx,
        &own_stats,
        SourceId::new(SourceKind::SkillGem, socketed_skill_id),
        socketed_skill_id,
        set_key.as_deref(),
        gem.quality,
    ));
    collect_actor_self_buffs(
        &own_stats,
        socketed_skill_id,
        SourceKind::SkillGem,
        &mut skill_mods,
    );
    if let Some(catalog) = data.stat_map_catalog() {
        let unselected = data.unselected_set_stats(
            socketed_skill_id,
            effective_level,
            gem.quality,
            stat_set_index,
        );
        if !unselected.is_empty() {
            let selected_globals: std::collections::HashSet<&str> = own_stats
                .all()
                .filter(|ds| {
                    crate::rules::stat_map_engine::stat_has_global_mods(
                        catalog,
                        socketed_skill_id,
                        set_key.as_deref(),
                        &ds.stat,
                    )
                })
                .map(|ds| ds.stat.as_str())
                .collect();
            for set in &unselected {
                for ds in &set.stats {
                    if ds.value == 0.0 || selected_globals.contains(ds.stat.as_str()) {
                        continue;
                    }
                    if let crate::rules::stat_map_engine::MappedOutcome::Mapped(items) =
                        crate::rules::stat_map_engine::map_stat_global_only(
                            catalog,
                            socketed_skill_id,
                            Some(&set.set_key),
                            &ds.stat,
                            ds.value,
                        )
                    {
                        let origin = stat_origin(
                            socketed_skill_id,
                            SourceKind::SkillGem,
                            &ds.stat,
                            ds.value,
                        );
                        skill_mods.extend(items.into_iter().filter_map(|item| {
                            let crate::rules::stat_map_engine::MappedItem::Modifier(m) = item
                            else {
                                return None;
                            };
                            Some(m.with_origin(origin.clone()))
                        }));
                    }
                }
            }
        }
    }
    for sup in &socketed_judgement.compatible {
        if sup.effect_id == SQUIRE_SUPPORT_ID {
            continue;
        }
        let sup_gem = &group.gems[sup.gem_index];
        let sup_set_index = support_stat_set_index(sup, group.gems);
        let sup_stats = data.effect_stats_with_quality(
            &sup.effect_id,
            sup_gem.gem_level,
            sup_gem.quality,
            sup_set_index,
            use_alt_quality,
        );
        let sup_set_key = data.selected_set_key(&sup.effect_id, sup_set_index);
        skill_mods.extend(crate::skill_env::mapped_effect_stat_modifiers(
            &mut ctx,
            &sup_stats,
            SourceId::new(SourceKind::SupportGem, &sup.effect_id),
            &sup.effect_id,
            sup_set_key.as_deref(),
            sup_gem.quality,
        ));
        collect_actor_self_buffs(
            &sup_stats,
            &sup.effect_id,
            SourceKind::SupportGem,
            &mut skill_mods,
        );
    }
    modifiers.extend(
        skill_mods
            .into_iter()
            .filter(|m| !matches!(m.name.as_str(), "MinionModifier" | "CurseEffect"))
            .map(|inner| MinionModifierEntry {
                inner,
                minion_type: None,
            }),
    );

    let is_dual_wielding = eq.is_dual_wielding && hand_weapons.len() == 2;
    SquireContext {
        skill,
        modifiers,
        hand_weapons,
        is_dual_wielding,
        using_shield: eq.using_shield,
        weapon_type_conditions: eq.weapon_type_conditions,
        incompatible_weapon,
    }
}

fn weapon_contribution_to_base(
    w: crate::skill_env::WeaponContribution,
    asm: f64,
) -> pobr_calc::calc::WeaponBase {
    pobr_calc::calc::WeaponBase {
        hit_min: w.phys_min,
        hit_max: w.phys_max,
        attack_rate: (w.attack_rate > 0.0).then_some(w.attack_rate * asm),
        crit_chance: w.crit_chance,
        flags: w.flags,
        range: w.range,
    }
}

fn squish_gem_level_for_squire(
    data: &dyn MinionEnv,
    gem_skill_id: &str,
    raw_level: u32,
    squire_level: u32,
) -> u32 {
    let Some(def) = data.gem_def_for_effect(gem_skill_id) else {
        return raw_level.max(1);
    };
    if def.level_requirements.is_empty() {
        return raw_level.max(1);
    }
    let req_at = |lv: u32| -> u32 {
        let idx = (lv.max(1) as usize - 1).min(def.level_requirements.len() - 1);
        def.level_requirements[idx]
    };
    let mut lv = raw_level.max(1);
    while lv > 1 && req_at(lv) > squire_level {
        lv -= 1;
    }
    lv
}

fn is_grant_skill_line(text: &str) -> bool {
    let clean = crate::skill_env::clean_item_text(text);
    let trimmed = clean.trim();
    trimmed
        .get(..13)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("grants skill:"))
}

fn build_squire_equipment(
    equipment: &dyn crate::skill_env::EquipmentView,
    data: &dyn MinionEnv,
    squire_level: u32,
) -> SquireEquipment {
    let ResolvedSquireWeapons {
        main_hand: mh_resolved,
        off_hand,
        using_shield,
        off_hand_valid,
        weapon_classes,
    } = resolve_squire_weapons(equipment, data);

    let mut weapon_type_conditions = Vec::new();
    if let Some((_, cls, one_hand)) = &mh_resolved
        && let Some(wt) = data.weapon_type_info(cls)
    {
        crate::skill_env::push_weapon_type_conditions(wt, &mut weapon_type_conditions);
        if *one_hand && wt.melee {
            push_unique(&mut weapon_type_conditions, "UsingOneHandedWeapon");
        } else if !*one_hand {
            push_unique(&mut weapon_type_conditions, "UsingTwoHandedWeapon");
        }
    }
    if let Some((_, cls)) = &off_hand
        && let Some(wt) = data.weapon_type_info(cls)
    {
        crate::skill_env::push_weapon_type_conditions(wt, &mut weapon_type_conditions);
    }
    if equipment.squire_item(SquireSlot::Weapon2).is_none() {
        push_unique(&mut weapon_type_conditions, "OffHandIsEmpty");
    }

    let is_dual_wielding = mh_resolved.is_some() && off_hand.is_some();
    let main_hand = mh_resolved.map(|(c, cls, _)| (c, cls));

    let mut modifiers = Vec::new();
    let parse_ctx = data
        .parser_rules()
        .map(crate::parse::mod_parser::ParseCtx::with_engine)
        .unwrap_or_default();

    for slot in SquireSlot::ALL {
        let Some(item) = equipment.squire_item(slot) else {
            continue;
        };
        if slot == SquireSlot::Weapon1 && main_hand.is_none() {
            continue;
        }
        if slot == SquireSlot::Weapon2 && !off_hand_valid {
            continue;
        }
        let is_weapon = (slot == SquireSlot::Weapon1 && main_hand.is_some())
            || (slot == SquireSlot::Weapon2 && off_hand.is_some());
        let is_shield = slot == SquireSlot::Weapon2 && using_shield;

        // Local Armour / Evasion / Energy Shield for armour slots & shield.
        if !is_weapon
            && let Some([armour, evasion, es]) =
                crate::skill_env::item_local_defences(item, data, squire_level)
        {
            let slot_tag = pobr_calc::ModTag::SlotName(slot.equipment_slot().id().to_string());
            for (name, val) in [
                ("Armour", armour),
                ("Evasion", evasion),
                ("EnergyShield", es),
            ] {
                if val > 0.0 {
                    modifiers.push(MinionModifierEntry {
                        inner: crate::Modifier::number(
                            name,
                            pobr_data::modifier::ModType::Base,
                            val,
                        )
                        .with_tag(slot_tag.clone())
                        .with_origin(
                            ModifierSource::new(SourceId::new(
                                SourceKind::Item,
                                format!("item.{}.base.{name}", slot.id()),
                            ))
                            .with_slot(slot.id())
                            .with_raw_text(format!("{} base {name}", item.base)),
                        ),
                        minion_type: None,
                    });
                }
            }
        }

        // Shield local block chance.
        if is_shield && let Some(block) = crate::skill_env::item_local_block_chance(item, data) {
            modifiers.push(MinionModifierEntry {
                inner: crate::Modifier::number(
                    "ShieldBlockChance",
                    pobr_data::modifier::ModType::Base,
                    block,
                )
                .with_tag(pobr_calc::ModTag::SlotName(
                    slot.equipment_slot().id().to_string(),
                ))
                .with_origin(
                    ModifierSource::new(SourceId::new(
                        SourceKind::Item,
                        format!("item.{}.base.ShieldBlockChance", slot.id()),
                    ))
                    .with_slot(slot.id())
                    .with_raw_text(format!("{} base block chance", item.base)),
                ),
                minion_type: None,
            });
        }

        // Intrinsic non-physical weapon damage (e.g. elemental/chaos implicit base).
        if is_weapon {
            let hand_cond = if slot == SquireSlot::Weapon1 {
                "MainHandAttack"
            } else {
                "OffHandAttack"
            };
            if let Some(intrinsic) = data.intrinsic_damage(&item.base.to_string()) {
                for &(kind, min, max) in &intrinsic.other {
                    for (bound, val) in [("Min", min), ("Max", max)] {
                        if val > 0.0 {
                            modifiers.push(MinionModifierEntry {
                                inner: crate::Modifier::number(
                                    format!("{kind:?}Damage{bound}"),
                                    pobr_data::modifier::ModType::Base,
                                    val,
                                )
                                .with_tag(pobr_calc::ModTag::condition(hand_cond, false))
                                .with_origin(
                                    ModifierSource::new(SourceId::new(
                                        SourceKind::Item,
                                        format!("item.{}.intrinsic", slot.id()),
                                    ))
                                    .with_slot(slot.id()),
                                ),
                                minion_type: None,
                            });
                        }
                    }
                }
            }
        }

        // Strip local lines already folded into weapon/armour bases, plus Grants Skill lines
        // (`does_not_use_item_granted_skills_except_block_parry`).
        let mut filtered = item.clone();
        let is_armour_piece = !is_weapon
            && (data.armour_base(&item.base.to_string()).is_some()
                || item.rolled_defence.armour.is_some()
                || item.rolled_defence.evasion.is_some()
                || item.rolled_defence.energy_shield.is_some()
                || crate::skill_env::item_per_level_defence(item)
                    .iter()
                    .any(|&v| v > 0.0));
        let has_spirit_base = item.rolled_defence.spirit.is_some()
            || data
                .base_item(&item.base.to_string())
                .and_then(|b| b.spirit)
                .is_some();
        let weapon_local_rules = data.local_weapon_mods();
        for (is_enchant, texts) in [
            (false, &mut filtered.implicit_texts),
            (false, &mut filtered.modifier_texts),
            (true, &mut filtered.enchant_texts),
        ] {
            texts.retain(|text| {
                if is_grant_skill_line(text) {
                    return false;
                }
                let clean = crate::skill_env::clean_item_text(text);
                if is_weapon
                    && (weapon_local_rules
                        .is_some_and(|rules| crate::skill_env::is_weapon_local_mod(text, rules))
                        || crate::skill_env::parse_weapon_local_crit(text).is_some())
                {
                    return false;
                }
                if is_armour_piece
                    && (crate::skill_env::parse_local_defence_inc(&clean).is_some()
                        || crate::skill_env::parse_local_defence_flat(&clean).is_some()
                        || crate::skill_env::parse_has_per_level_defence(&clean).is_some()
                        || crate::skill_env::parse_local_ward_inc(&clean).is_some()
                        || (!is_enchant
                            && crate::skill_env::parse_local_ward_flat(&clean).is_some()))
                {
                    return false;
                }
                if is_shield && crate::skill_env::parse_local_block_chance(&clean).is_some() {
                    return false;
                }
                if has_spirit_base && crate::skill_env::is_local_spirit_mod(&clean) {
                    return false;
                }
                true
            });
        }

        if let Ok(mut ingest) =
            crate::ingest::item::ingest_squire_item_with_ctx(slot, &filtered, parse_ctx)
        {
            if is_weapon {
                crate::ingest::item::apply_weapon_hand_conditions(
                    &mut ingest.modifiers,
                    slot.equipment_slot(),
                );
            }
            for m in ingest.modifiers {
                if matches!(m.name.as_str(), "ExtraSkill" | "MinionModifier") {
                    continue;
                }
                modifiers.push(MinionModifierEntry {
                    inner: m,
                    minion_type: None,
                });
            }
        }

        if !item.socketed.is_empty() {
            modifiers.push(MinionModifierEntry {
                inner: crate::Modifier::number(
                    format!("Multiplier:RunesSocketedIn{}", slot.id()),
                    pobr_data::modifier::ModType::Base,
                    item.socketed.len() as f64,
                )
                .with_origin(
                    ModifierSource::new(SourceId::new(
                        SourceKind::Item,
                        format!("item.{}.runes", slot.id()),
                    ))
                    .with_slot(slot.id()),
                ),
                minion_type: None,
            });
        }
    }

    SquireEquipment {
        modifiers,
        main_hand,
        off_hand,
        weapon_classes,
        is_dual_wielding,
        using_shield,
        weapon_type_conditions,
    }
}

fn push_unique(list: &mut Vec<String>, item: &str) {
    if !list.iter().any(|existing| existing == item) {
        list.push(item.to_string());
    }
}
