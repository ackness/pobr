use std::collections::BTreeMap;
use std::sync::Arc;

use pobr_data::catalog::buffs::BuffDef;
use pobr_data::catalog::curse_priority::CursePriorityDef;
use pobr_data::prelude::*;

use crate::{CalcConfig, HighPrecisionRules};

use super::buff_expander::MiscBuffExpander;
use super::buff_pass::CursePassOutput;
use super::session::BuffSpec;
use super::{Actor, ActorBaseStats, MinionIdentity};

#[derive(Debug, Clone)]
pub struct Env {
    /// Derived modifiers are appended during perform, so an environment is single-use.
    pub(crate) performed: bool,
    /// Guard so `bridge_count_multipliers` runs once and preserves the
    /// distinction between an explicit `MinionPresenceCount` input and the
    /// inferred summon snapshot written by `bridge_minion_presence`.
    pub(crate) minion_counts_bridged: bool,
    pub player: Actor,
    pub utility_items: Vec<super::utility::UtilityItemSpec>,
    pub utility_details: BTreeMap<String, super::utility::UtilityTerms>,
    pub enemy: Actor,
    pub cfg: CalcConfig,
    /// Player minions (Lane4). Each minion is its own `Actor`, reusing the
    /// player's offence/defence pipeline. Empty when there are no minions
    /// (backward compatible: behaves the same as when this field didn't exist).
    pub minions: Vec<Actor>,
    /// The player's buff skill specs (written by `session::add_buff_skill`).
    pub buff_skills: Vec<BuffSpec>,
    /// Buff skills owned by a minion (index in `minions`), not the summoner.
    pub minion_buff_skills: Vec<(usize, BuffSpec)>,
    pub party_buff_skills: Vec<super::session::PartyBuffSpec>,
    /// The player's warcry skill specs (backlog item #9; written by
    /// `session::add_warcry_skill`, consumed by `perform` before the hand
    /// pass via [`super::warcry::apply_warcry_uptime`] — the uptime-scaled
    /// warcry offensive effect (Infernal's `DamageGainAsFire`) is injected
    /// into the player db).
    pub warcry_skills: Vec<super::warcry::WarcrySpec>,
    /// Whether the warcry uptime gain has already been injected (idempotency
    /// guard, same role as vendor's `InfernalActive` flag, CalcPerform.lua:1365).
    pub warcry_gain_injected: bool,
    /// Keystone name → modifier list (written by `session::set_keystone_mods`,
    /// consumed by T5 `merge_keystones` (env_finalize stages 1/5)).
    /// **Zero consumption this pass**.
    pub keystone_mods: BTreeMap<String, Vec<crate::Modifier>>,
    /// Built-in buff definition table (injected from
    /// `overlay/buff_definitions.json` via `session::set_buff_definitions`,
    /// consumed by env_finalize stage 6's `expand_misc_buffs`). `cfg.mode_combat`
    /// defaults to false → every output value is unchanged whether this is
    /// injected or not (turning on B4 is a separate behavior commit).
    pub buff_definitions: Vec<BuffDef>,
    /// Pluggable built-in buff expander (injected by `pobr-rules` via
    /// `CalculationSession::set_buff_expander`). `None` conservatively expands
    /// no built-in buffs.
    pub buff_expander: Option<Arc<dyn MiscBuffExpander>>,
    /// Curse priority data table (loaded from `overlay/curse_priority.json`
    /// via pobr-gamedata, injected by `session::set_curse_priority` —
    /// following the `buff_definitions` precedent). Consumed by
    /// env_finalize stage 4's `buff_pass` curse priority calculation;
    /// `None` (table missing / not injected) falls back to
    /// [`CursePriorityDef::default`] with all weights 0 (tolerant of a missing table).
    pub curse_priority: Option<CursePriorityDef>,
    /// Bridge for curse panel output (written by `buff_pass`; `perform`
    /// copies it back into [`super::OutputTable`]'s `enemy_curse_limit`/
    /// `curse_slots` at the end — env_finalize runs before `OutputTable::from`'s
    /// whole-table overwrite, so it has to go through this field as a relay).
    /// `None` means `buff_pass` didn't run (mode_buffs off / no spec), and
    /// the output fields stay at their Default 0.
    pub curse_pass_output: Option<CursePassOutput>,
    /// The selected hit's Heavy Stun buildup inputs, retained for its derived view.
    pub heavy_stun_terms: Option<super::ailment::HeavyStunTerms>,
    /// Chill and Shock maximums and applied magnitudes from the enemy-ailment
    /// stage, retained for the Calcs `Maximum*` and `Current*` views.
    pub applied_ailments: super::ailment_apply::AppliedAilments,
    pub pin_terms: Option<super::ailment::PinTerms>,
    /// The enemy's Armour before the configured Armour Break, for the per-hit view.
    pub unbroken_enemy_armour: Option<f64>,
    /// Shock / Chill duration and magnitude-modifier inputs of the selected
    /// hit, retained for their derived views.
    pub non_damaging_terms: Vec<(AilmentType, super::ailment::NonDamagingAilmentTerms)>,
    pub freeze_buildup_terms: Option<super::ailment::FreezeBuildupTerms>,
    /// The crossbow reload cycle `perform` scaled the rate and DPS by
    /// (`None` when the stage changed nothing).
    pub crossbow_reload: Option<super::CrossbowReload>,
    /// The earlier single-hit estimate, retained for its optional legacy view.
    pub legacy_ehp_terms: Option<super::ehp::EhpResult>,
    /// Normal leech, instant leech and on-hit recovery by resource, for optional details.
    pub leech_gain_terms: [[[f64; 3]; 3]; 2],
    /// MH/OH hand pass input (contract 1; written by the orchestration
    /// layer's weapon section via `session::set_hand_sources`). Empty means a
    /// non-attack skill / legacy entry point, and `perform` takes the
    /// single-pipeline path identical to the historical behavior (fallback
    /// state, output unchanged value-for-value).
    pub hand_sources: Vec<super::hand_pass::HandSource>,
    /// The damage ranges of the character's main hand weapon, after
    /// its own modifiers, whatever skill is calculated: what a minion that
    /// gains added damage equal to a share of it adds.
    pub main_hand_weapon_damage: Vec<(DamageType, f64, f64)>,
    /// The selected skill's gem level as `(the gem's own level, levels items,
    /// passives and supports add)`, written by the orchestration layer;
    /// `None` when no skill is selected. The effect runs at their sum.
    pub main_skill_level: Option<(u32, u32)>,
    /// Skill data's `doubleHitsWhenDualWielding` (flips the combineStat
    /// DPS/CRIT mode, vendor CalcOffence.lua:2459-2545). The data channel is
    /// the skill_overrides extraction; always false until the orchestration
    /// layer wires it up.
    pub double_hits_when_dual_wielding: bool,
    /// Rounding precision rules (exceptions; loaded from
    /// `overlay/high_precision_mods.json` via pobr-gamedata's `RuleSet`,
    /// injected by `session::set_high_precision_rules` — following the
    /// `curse_priority` precedent). Consumed by buff_pass /
    /// merge_flasks_charms's ScaleAddMod value scaling (the same rule set
    /// used by the T1 write primitive [`crate::ModDb::scale_add_mod`]). Not
    /// injected = [`HighPrecisionRules::default`] (no exception table,
    /// default `round(·,2)` for integers / 1 decimal floor for fractions).
    pub high_precision: HighPrecisionRules,
}

impl Env {
    pub fn new(player: Actor) -> Self {
        Self {
            performed: false,
            minion_counts_bridged: false,
            utility_items: Vec::new(),
            utility_details: BTreeMap::new(),
            player,
            enemy: Actor::new(1, ActorBaseStats::default()),
            cfg: CalcConfig::attack().with_damage_type(DamageType::Physical),
            minions: Vec::new(),
            buff_skills: Vec::new(),
            minion_buff_skills: Vec::new(),
            party_buff_skills: Vec::new(),
            warcry_skills: Vec::new(),
            warcry_gain_injected: false,
            keystone_mods: BTreeMap::new(),
            buff_definitions: Vec::new(),
            buff_expander: None,
            curse_priority: None,
            curse_pass_output: None,
            heavy_stun_terms: None,
            applied_ailments: super::ailment_apply::AppliedAilments::default(),
            pin_terms: None,
            unbroken_enemy_armour: None,
            non_damaging_terms: Vec::new(),
            freeze_buildup_terms: None,
            crossbow_reload: None,
            legacy_ehp_terms: None,
            leech_gain_terms: [[[0.0; 3]; 3]; 2],
            hand_sources: Vec::new(),
            main_hand_weapon_damage: Vec::new(),
            main_skill_level: None,
            double_hits_when_dual_wielding: false,
            high_precision: HighPrecisionRules::default(),
        }
    }

    /// Turns a [`super::MinionContext`] into a minion `Actor` and attaches it to `Env.minions`.
    ///
    /// The minion's base stats map to [`ActorBaseStats`] (life/armour/evasion/
    /// energy_shield/resists, plus virtual weapon damage/attack rate feeding
    /// the attack damage pipeline); `mod_db` carries the three-channel
    /// injection result. Once this entry point is called during integration,
    /// `perform` runs the same offence/defence pipeline for every minion.
    pub fn add_minion(&mut self, ctx: super::MinionContext) -> &mut Self {
        let actor = minion_actor_from_context(&ctx);
        self.minions.push(actor);
        self
    }

    /// Convenience entry point: attaches a minion directly from a real
    /// [`MinionDef`](super::MinionDef) base, the summoning gem's level, and
    /// the minion count limit, and also writes that limit to the player as
    /// `Multiplier:SummonedMinion` / `Multiplier:MinionPresenceCount` (for
    /// "per Minion / per Minion in Presence" mods to reference).
    ///
    /// This is the Lane A end-to-end entry point: it uses
    /// [`build_minion_context_from_def`](super::build_minion_context_from_def)
    /// to derive `MinionDef`'s normalized multipliers (monster table ×
    /// multiplier-derived base), attaches the minion to `Env.minions` after
    /// three-channel injection, and also calls
    /// [`write_summoned_minion_multipliers`](super::write_summoned_minion_multipliers)
    /// to write `limit` into the player's `mod_db` (PoB2 CalcPerform.lua's
    /// Limit→Multiplier section).
    ///
    /// `limit` is normally derived from the player skill's
    /// `skillModList:Sum(limitName)` (supplied by the caller at this stage).
    /// It's still written when `limit == 0` (multiplier=0, equivalent to no
    /// minion count contribution, for backward compatibility).
    ///
    /// `origin` retains Companion membership and damageability separately:
    /// only damageable Companions contribute to `TotalCompanionLife`.
    #[expect(
        clippy::too_many_arguments,
        reason = "public constructor mirroring minion definition and summon context fields"
    )]
    pub fn add_minion_from_def(
        &mut self,
        def: &super::MinionDef,
        gem_level: u32,
        limit: u32,
        minion_modifiers: Vec<super::MinionModifierEntry>,
        ally_buff_mods: Vec<crate::Modifier>,
        infusion: super::AttributeInfusion,
        origin: super::MinionOrigin,
    ) -> &mut Self {
        let ctx = super::minion::picked_minion_context(
            def,
            gem_level,
            minion_modifiers,
            ally_buff_mods,
            infusion,
            &origin,
            &self.cfg.constants.monster_scaling,
        );
        super::write_summoned_minion_multipliers(&mut self.player.mod_db, limit, &def.id);
        if origin.is_companion {
            self.player.mod_db.add_mod(
                crate::Modifier::number(
                    "Multiplier:CompanionPresenceCount",
                    ModType::Base,
                    f64::from(limit),
                )
                .with_origin(ModifierSource::new(SourceId::new(
                    SourceKind::GameConstant,
                    format!("minion.limit.{}", def.id),
                ))),
            );
        }
        let kind_count = def.limit.to_pob2_str();
        if !kind_count.is_empty() {
            self.player.mod_db.add_mod(
                crate::Modifier::number(
                    format!("Multiplier:{kind_count}"),
                    ModType::Base,
                    f64::from(limit),
                )
                .with_origin(ModifierSource::new(SourceId::new(
                    SourceKind::GameConstant,
                    format!("minion.limit.{}", def.id),
                ))),
            );
        }
        let mut actor = minion_actor_from_context(&ctx);
        // A minion created while the calculation notes its reads is noted too.
        if self.player.mod_db.tracks_reads() {
            actor.mod_db.track_reads();
        }
        let infused_strength = if infusion.strength_added {
            super::round(infusion.player_strength)
        } else if infusion.half_strength_added {
            super::round(infusion.player_strength * 0.5)
        } else {
            0.0
        };
        let mut hand_sources = Vec::new();
        if origin.skill.uses_weapon() {
            if origin.incompatible_weapon {
                actor.base.hit_min = 0.0;
                actor.base.hit_max = 0.0;
                actor.base.action_rate = 0.0;
            } else if !origin.hand_weapons.is_empty() {
                actor.base.hit_min = 0.0;
                actor.base.hit_max = 0.0;
                actor.base.action_rate = 0.0;
                let mut hands = origin.hand_weapons;
                if let Some(multiplier) = origin.skill.damage_multiplier {
                    for hand in &mut hands {
                        hand.weapon.hit_min *= multiplier;
                        hand.weapon.hit_max *= multiplier;
                    }
                    actor.mod_db.add_mod(crate::Modifier::number(
                        "AddedDamage",
                        pobr_data::modifier::ModType::More,
                        (multiplier - 1.0) * 100.0,
                    ));
                }
                for hand in &hands {
                    let off_hand = hand.label == crate::HandTag::OffHand;
                    let slot = if off_hand {
                        "squire_weapon2"
                    } else {
                        "squire_weapon1"
                    };
                    let origin =
                        pobr_data::source::ModifierSource::new(pobr_data::source::SourceId::new(
                            pobr_data::source::SourceKind::Item,
                            format!("{slot}.base"),
                        ))
                        .with_slot(slot)
                        .with_raw_text(format!("weapon base crit {}%", hand.weapon.crit_chance));
                    actor.mod_db.add_mod(
                        crate::Modifier::number(
                            "SkillBaseCritChance",
                            pobr_data::modifier::ModType::Base,
                            hand.weapon.crit_chance,
                        )
                        .with_tag(crate::ModTag::condition("OffHandAttack", !off_hand))
                        .with_origin(origin.clone()),
                    );
                    if hand.weapon.flags.intersects(ModFlags::WEAPON) {
                        actor.mod_db.add_mod(
                            crate::Modifier::flag("UsesWeaponBaseCritChance")
                                .with_tag(crate::ModTag::condition("OffHandAttack", !off_hand))
                                .with_origin(origin),
                        );
                    }
                }
                hand_sources = hands;
            } else {
                if let Some(weapon) = origin.copied_weapon {
                    actor.base.hit_min = weapon.hit_min;
                    actor.base.hit_max = weapon.hit_max;
                    actor.base.action_rate = weapon.attack_rate.unwrap_or(0.0);
                }
                // MonsterVarieties.DamageMultiplier applies to added attack damage
                // as well as the monster's base damage. Picked beasts/spectres and
                // copied weapons keep their own damage bases.
                if !origin.picked_monster && origin.copied_weapon.is_none() && def.damage != 1.0 {
                    actor.mod_db.add_mod(
                        crate::Modifier::number(
                            "AddedDamage",
                            ModType::More,
                            (def.damage - 1.0) * 100.0,
                        )
                        .with_flags(ModFlags::ATTACK),
                    );
                }
                // An attack's damage_multiplier scales its weapon and added damage.
                if let Some(multiplier) = origin.skill.damage_multiplier {
                    actor.base.hit_min *= multiplier;
                    actor.base.hit_max *= multiplier;
                    actor.mod_db.add_mod(crate::Modifier::number(
                        "AddedDamage",
                        pobr_data::modifier::ModType::More,
                        (multiplier - 1.0) * 100.0,
                    ));
                }
                // A monster's attack crits at its weapon's chance.
                actor.mod_db.add_mod(
                    crate::Modifier::number(
                        "CriticalStrikeChance",
                        pobr_data::modifier::ModType::Base,
                        origin
                            .copied_weapon
                            .map_or(ctx.base.weapon.crit_chance, |weapon| weapon.crit_chance),
                    )
                    .with_origin(pobr_data::source::ModifierSource::new(
                        pobr_data::source::SourceId::new(
                            pobr_data::source::SourceKind::GameConstant,
                            format!("minion.{}.crit_chance", def.id),
                        ),
                    )),
                );
            }
        } else {
            // A spell deals its own damage (added as the skill's stats) and
            // is cast once per cast time.
            actor.base.hit_min = 0.0;
            actor.base.hit_max = 0.0;
            actor.base.action_rate = if origin.skill.cast_time > 0.0 {
                1.0 / origin.skill.cast_time
            } else {
                0.0
            };
        }
        if !origin.summoned_by.is_empty() {
            self.player.mod_db.add_mod(
                crate::Modifier::number("SelectedMinionLimit", ModType::Base, f64::from(limit))
                    .with_tag(crate::ModTag::SkillName {
                        names: vec![crate::calc::skill_flags::skill_name_from_id(
                            &origin.summoned_by,
                        )],
                    }),
            );
        }
        actor.is_companion = origin.is_companion;
        actor.is_reviving = origin.is_reviving;
        actor.is_undamageable = origin.is_undamageable;
        actor.minion = Some(Box::new(MinionIdentity {
            summoner: origin.summoner,
            minion_id: def.id.clone(),
            summoned_by: origin.summoned_by,
            skill: origin.skill,
            hand_sources,
            has_own_attributes: origin.has_own_attributes,
            infused_strength,
            is_dual_wielding: origin.is_dual_wielding,
            using_shield: origin.using_shield,
            weapon_type_conditions: origin.weapon_type_conditions,
        }));
        self.minions.push(actor);
        self
    }

    pub fn with_config(mut self, cfg: CalcConfig) -> Self {
        self.cfg = cfg;
        self
    }
}

/// Converts a minion's [`super::MinionContext`] into an `Actor` that can run
/// the offence/defence pipeline.
///
/// Mapping strategy (avoids double-counting / missed values):
/// - **Life / virtual weapon damage**: written to
///   [`ActorBaseStats`]'s scalar base fields — because the player pipeline's
///   pool query uses `MaximumLife`, which differs from the minion `ModDb`'s intrinsic
///   `Life` BASE name, so it can't be read from the db and
///   must be supplied via the scalar base instead.
/// - **Armour / evasion / ES / resistances**: scalar base left at 0, driven instead by the
///   minion `ModDb`'s intrinsic BASE modifiers. Resistance queries read both
///   `FireResistance` and `FireResist` (and likewise for other types),
///   avoiding double-counting the monster base.
/// - `mod_db` carries the three-channel injection result as-is.
fn minion_actor_from_context(ctx: &super::MinionContext) -> Actor {
    let base = ActorBaseStats {
        life: ctx.base.life,
        mana: 0.0,
        // Armour/evasion/ES are driven by mod_db BASE (the defence pipeline
        // reads the same-named mods); scalar left at 0 to avoid double-counting.
        armour: 0.0,
        evasion: 0.0,
        energy_shield: 0.0,
        accuracy: 0.0,
        fire_resistance: 0.0,
        cold_resistance: 0.0,
        lightning_resistance: 0.0,
        // An attacking minion's virtual weapon damage feeds the attack damage pipeline.
        hit_min: ctx.base.weapon.physical_min,
        hit_max: ctx.base.weapon.physical_max,
        action_rate: ctx.base.weapon.attack_rate,
    };
    let mut actor = Actor::new(ctx.base.level as u8, base);
    actor.mod_db = ctx.mod_db.clone();
    actor
}
