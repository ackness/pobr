//! Actor-derived snapshots and conditions shared by full-build calculation.
//!
//! The initial snapshot precedes buff expansion and resource conversion, preserving
//! PoB-compatible evaluation order. `perform` refreshes Life/Mana after conversion.
//! Both snapshots use the same core pool calculation; build only supplies source facts.

use super::*;
use pobr_data::constants::BASE_REQUIRED_ENEMIES_TO_BE_SURROUNDED;
use pobr_data::item::EquipmentSlot;
use pobr_data::source::{ModifierSource, SourceId, SourceKind};

pub(in crate::calc) fn life_mana_pools(env: &Env) -> (f64, f64) {
    let pool =
        |base, name| crate::calc::offence::scaled_pool(&env.player.mod_db, &env.cfg, base, name);
    (
        pool(env.player.base.life, "MaximumLife"),
        pool(env.player.base.mana, "MaximumMana"),
    )
}

impl CalculationSession {
    /// Settles a dual-wield equipment pair that requires Giant's Blood.
    /// Called after all sources arrive, before attribute/reservation reads.
    /// The candidate weapons keep their two-handed type and local modifiers;
    /// without the source, only the candidate off-hand attack is retired.
    pub fn prepare_giants_blood_dual_wielding(&mut self) {
        crate::calc::keystone_merge::merge_keystones(&mut self.env);
        let enabled = self.has_flag("GiantsBlood");
        self.set_condition("DualWielding", enabled);
        if !enabled && self.env.hand_sources.len() == 2 {
            self.env
                .hand_sources
                .retain(|source| source.label != crate::HandTag::OffHand);
        }
    }

    /// Derives attribute bonuses and captures the initial actor stat/multiplier values.
    /// Call once after source injection and the build's equipment facts (attributes can
    /// scale on them, as "per Socket filled" does), and before condition bridging.
    /// `class` contains the starting attributes already baked into CharacterBase mods;
    /// `None` disables attribute derivation for callers supplying their own base input.
    pub fn prepare_player_stats(&mut self, level: u32, class: Option<crate::CharacterBase>) {
        // A keystone an item grants (a jewel's "Giant's Blood") can change
        // what the attributes grant ("Inherent Life granted by Strength is
        // halved"), so it joins before they are derived; the merges of
        // `perform` skip the keystones already added.
        crate::calc::keystone_merge::merge_keystones(&mut self.env);
        // Resolve final Tribute (including % increased Tribute from Disciple of
        // Darkness) before attributes so "+N to Attribute per M Tribute" scales
        // consistently for both full-build and direct CalculationSession callers.
        let tribute = self.attribute_total("Tribute", 0.0);
        self.set_stat("Tribute", tribute);
        self.set_multiplier("Tribute", tribute);
        let bases = class.map_or([0.0; 3], |c| [c.strength, c.dexterity, c.intelligence]);
        let attributes = [
            self.attribute_total("Strength", bases[0]),
            self.attribute_total("Dexterity", bases[1]),
            self.attribute_total("Intelligence", bases[2]),
        ];
        if let Some(class) = class {
            self.derive_attribute_bonuses(class, attributes);
        }
        // Derived resources and per-attribute modifiers must read the same final
        // attributes, including class bases and INC/MORE scaling.
        let [str_total, dex_total, int_total] = attributes;
        self.set_multiplier("Strength", str_total);
        self.set_multiplier("Dexterity", dex_total);
        self.set_multiplier("Intelligence", int_total);
        self.set_stat("Strength", str_total);
        self.set_stat("Dexterity", dex_total);
        self.set_stat("Intelligence", int_total);
        // "per 5 of your lowest Attribute" (Jack of all Trades): the least of
        // the three final attributes.
        let lowest = str_total.min(dex_total).min(int_total);
        self.set_multiplier(PassMultiplier::LowestAttribute.as_str(), lowest);
        self.set_stat(PassMultiplier::LowestAttribute.as_str(), lowest);
        // Snapshot Life and Mana before Spirit so PerStat(Life/Mana -> Spirit) modifiers
        // see the pools first (matching PoB2 CalcDefence.lua:87 Life -> Mana -> Spirit order).
        let (life_total, mana_total) = life_mana_pools(&self.env);
        self.set_multiplier("Life", life_total);
        self.set_multiplier("Mana", mana_total);
        self.set_stat("Life", life_total);
        self.set_stat("Mana", mana_total);
        // (Pre-existing #7-4) The Spirit denominator = **the final pool value**
        // (calc_spirit_pool, including INC/MORE and conversion deductions) — vendor's
        // PerStat reads output.Spirit; BASE-only would under-count wolf-pack's Perfidy
        // "+2 Armour per 1 Spirit" by 72 base (Spirit 336 vs base 300).
        let spirit_total = self.spirit_total();
        self.set_multiplier("Spirit", spirit_total);
        self.set_multiplier("Level", f64::from(level));
        // cfg.stats snapshot backfill (a value-mirroring copy): the fetch channel for
        // PerStat/PercentStat (EvalContext::stat falls back to cfg.stats) and
        // StatThreshold (the matches gate), sharing the same key space as the multiplier
        // side (aligned after special_mod::normalize_stat_name normalization). Only
        // backfills the subset computable before perform; globals only computable inside
        // perform (Armour/ES etc.) stay 0 (see CalcConfig::stats's doc).
        self.set_stat("Spirit", spirit_total);
        // The main skill's Life cost snapshot (matching vendor's output.LifeCost): the
        // fetch source for per-life-cost mods (PerStat stat=LifeCost, e.g. Atalui's
        // Bloodletting's gain-as-physical). Cost is resolved before damage, matching
        // vendor's CalcOffence ordering.
        let life_cost = self.life_cost_snapshot();
        if life_cost > 0.0 {
            self.set_stat("LifeCost", life_cost);
            self.set_multiplier("LifeCost", life_cost);
        }
    }

    fn derive_attribute_bonuses(&mut self, class: crate::CharacterBase, attributes: [f64; 3]) {
        let cc = &self.env.cfg.constants.character_constants;
        let (cls_str, cls_dex, cls_int) = (class.strength, class.dexterity, class.intelligence);
        let [str_total, dex_total, int_total] = attributes;
        // (Pre-existing #7-4) The Giant's Blood keystone's "Inherent Life granted by
        // Strength is halved" (matching vendor CalcPerform.lua:500-505: the
        // HalvesLifeFromStrength flag → `Life BASE = Str × 1` instead of ×2).
        // CharacterBase already bakes in the class-starting segment
        // `cls_str × life_per_strength`; the delta here is injected as
        // "target total − baked-in segment", making the Str-derived life total =
        // str_total × the halved coefficient (confirmed against oracle's per-source Life values, wolf-pack: 802→401).
        let no_attributes = self.has_flag("NoAttributeBonuses");
        let life_per_str = if no_attributes
            || self.has_flag("NoStrBonusToLife")
            || self.has_flag("NoStrengthAttributeBonuses")
        {
            0.0
        } else if self.has_flag("HalvesLifeFromStrength") {
            cc.life_per_strength / 2.0
        } else {
            cc.life_per_strength
        };
        let mana_per_int = if no_attributes
            || self.has_flag("NoIntBonusToMana")
            || self.has_flag("NoIntelligenceAttributeBonuses")
        {
            0.0
        } else {
            cc.mana_per_intelligence
        };
        let accuracy_per_dex = if no_attributes
            || self.has_flag("NoDexBonusToAccuracy")
            || self.has_flag("NoDexterityAttributeBonuses")
        {
            0.0
        } else {
            cc.accuracy_per_dexterity
        };
        let mk = |stat: &str, value: f64| {
            let origin = ModifierSource::new(SourceId::new(
                SourceKind::CharacterBase,
                "base.attr_derived",
            ))
            .with_raw_text(format!("{stat} from attributes"));
            Modifier::number(stat, ModType::Base, value).with_origin(origin)
        };
        self.add_modifiers([
            mk(
                "MaximumLife",
                str_total * life_per_str - cls_str * cc.life_per_strength,
            ),
            mk(
                "MaximumMana",
                mana_per_int * int_total - cc.mana_per_intelligence * cls_int,
            ),
            mk(
                "Accuracy",
                accuracy_per_dex * dex_total - cc.accuracy_per_dexterity * cls_dex,
            ),
        ]);
    }

    /// Bridges source-granted flags, reservation-derived LowLife and Surrounded after
    /// all counters are present. Explicit LowLife or Surrounded configuration retains
    /// its existing precedence.
    pub fn bridge_player_conditions(&mut self) {
        // Leave No Trace (non_persistent_area_fire_skills_are_detonators).
        // The rule checks the final skill types, including those from supports.
        // Being a Detonator does not mean this skill was detonated by one.
        if self.has_flag("SkillIsDetonator")
            && let Some(kind) = self.env.cfg.skill_type_table.from_name("Detonator")
        {
            self.env.cfg.skill_types |= kind;
        }
        for (flag, condition) in [
            ("Condition:CanBeElusive", "CanBeElusive"),
            ("Condition:CanUseBondedModifiers", "CanUseBondedModifiers"),
            ("Condition:ArcaneSurge", "AffectedByArcaneSurge"),
            ("Condition:BallistaSkill", "BallistaSkill"),
            (
                "Condition:SandDiskStatSet",
                crate::calc::PassCondition::SandDiskStatSet.as_str(),
            ),
            // Counting as Low Life affects conditions, not the recoverable pool.
            ("Condition:LowLife", "LowLife"),
            ("ChaosInoculation", "FullLife"),
            // "Grants Skill: Sorcery Ward" and "Sorcery Ward's Barrier can
            // also take Physical and Chaos Damage from Hits": read by the
            // Barrier's modifiers.
            (
                "Condition:SorceryWard",
                crate::calc::constants::SORCERY_WARD,
            ),
            (
                "Condition:CeremonialAblution",
                crate::calc::constants::CEREMONIAL_ABLUTION,
            ),
            // Wind-ground "counts as boosted" (Berek's Grip/Pass/Respite, The
            // Taming): read by Twister's SkillDamageGainAs tags, like the
            // Twister config checkboxes.
            ("Condition:TwisterFire", "TwisterFire"),
            ("Condition:TwisterLightning", "TwisterLightning"),
            ("Condition:TwisterCold", "TwisterCold"),
            // Guiding Palm shrines and Quicksand Hourglass Sands of Time.
            (
                "Condition:HasShrineEffect",
                crate::calc::PassCondition::HasShrineEffect.as_str(),
            ),
            (
                "Condition:HasSandsOfTime",
                crate::calc::PassCondition::HasSandsOfTime.as_str(),
            ),
        ] {
            if self.has_flag(flag) {
                self.set_condition(condition, true);
            }
        }
        if self.env.cfg.skill_name.as_deref() == Some("twister") {
            for name in [
                "WindFireGroundChance",
                "WindLightningGroundChance",
                "WindColdGroundChance",
            ] {
                let chance = self.base_sum(name).clamp(0.0, 100.0);
                self.set_multiplier(name, chance);
            }
        }
        self.bridge_low_pool_conditions();
        for (flag, condition) in [
            ("Condition:FullLife", "FullLife"),
            ("Condition:FullMana", "FullMana"),
        ] {
            if self.has_flag(flag) {
                self.set_condition(condition, true);
            }
        }
        self.bridge_surrounded();
        bridge_culling_strike_threshold(&mut self.env);
    }

    /// Surrounded: as many enemies near the character as the game requires,
    /// [`BASE_REQUIRED_ENEMIES_TO_BE_SURROUNDED`] changed by the stat
    /// `required_enemies_to_be_considered_surrounded_offset` (`SurroundedMinimum`,
    /// "Require 4 fewer enemies to be Surrounded"). The calculation is against one
    /// enemy, taken to be near the character as it is for `EnemyInPresence`, so the
    /// character is Surrounded once a single enemy is enough. There is no distance
    /// model: the Surrounded radius and "increased Surrounded Area of Effect" are
    /// not compared with anything.
    fn bridge_surrounded(&mut self) {
        if self.env.cfg.conditions.contains_key("Surrounded") {
            return;
        }
        let required = BASE_REQUIRED_ENEMIES_TO_BE_SURROUNDED + self.base_sum("SurroundedMinimum");
        if required <= 1.0 {
            self.set_condition("Surrounded", true);
        }
    }

    /// Counts the empty Charm slots, for "for each of your empty Charm slots"
    /// (`EmptyCharms`): the character's Charm slots less the `charms` in
    /// them. Call after the sources are finished and before
    /// [`prepare_player_stats`](Self::prepare_player_stats): Spirit can scale
    /// on the count, as the Shaman's "+40 to Spirit for each of your empty
    /// Charm slots" does.
    pub fn set_empty_charm_slots(&mut self, charms: usize) {
        let slots = crate::calc::env_finalize::charm_slots(&self.env.player.mod_db, &self.env.cfg);
        let empty = (slots - charms as f64).max(0.0);
        self.set_multiplier("EmptyCharms", empty);
        self.set_stat("EmptyCharms", empty);
    }

    /// Resolve "per Minion" and "in your Presence" from the created minions or
    /// explicit configuration. Call after the last minion is created; player and
    /// minion calculations share the snapshot without adding its source again.
    pub fn bridge_minion_presence(&mut self) {
        if !self.env.minion_counts_bridged {
            super::super::minion::bridge_count_multipliers(
                &self.env.player.mod_db,
                &mut self.env.cfg,
            );
            self.env.minion_counts_bridged = true;
        }
    }
}

/// Snapshot total `CullPercent INC` into `IncreasedCullingStrikeThreshold`
/// so modifiers scaling per 5% increased Culling Strike Threshold observe
/// flasks, buffs, and post-finalize conditions (including direct `perform()`).
pub(in crate::calc) fn bridge_culling_strike_threshold(env: &mut Env) {
    let key = super::super::PassMultiplier::IncreasedCullingStrikeThreshold.as_str();
    let cull_inc = env
        .player
        .mod_db
        .sum_by_name(ModType::Inc, &env.cfg, &["CullPercent"])
        .max(0.0);
    if cull_inc > 0.0 {
        env.cfg.multipliers.insert(key.into(), cull_inc);
    } else if env.cfg.multipliers.contains_key(key) {
        env.cfg.multipliers.insert(key.into(), 0.0);
    }
}

/// Resolve one attack's Ancestral Boost after enabled buffs have been merged.
/// Explicit elapsed seconds describe the time since a periodic source last
/// boosted this skill. A snapshot or Max Hit can select an available use directly.
/// No attack rotation, Cry expiry, or repeat-use frequency is inferred.
pub(in crate::calc) fn bridge_ancestral_boost(env: &mut Env) {
    let db = &env.player.mod_db;
    let cfg = &env.cfg;
    let sum = |name| db.sum_by_name(ModType::Base, cfg, &[name]);
    let source = db.flag(cfg, "Condition:AncestrallyBoosted");
    let effect = 1.0 + sum("Multiplier:AncestralBoostEffect").max(0.0);
    let (active, targets) = if cfg.ancestral_boost_assume_supported {
        // Preserve the previously exported support snapshot, including its
        // Strike target count. New Slam/Cry effects are game-only below.
        (source, 2.0)
    } else {
        let has_type = |ty: SkillTypes| cfg.skill_types_contain(ty);
        let strike = has_type(SkillTypes::MELEE_SINGLE_TARGET);
        let slam = has_type(SkillTypes::SLAM);
        let special = has_type(SkillTypes::SPECIAL_ANCESTRAL_BOOST);
        // Native callers can select an attack through CalcConfig::attack()
        // while supplying only its Strike/Slam subtype.
        // Vendor also excludes OtherThingUsesSkill, which the game's
        // ActiveSkillType table does not have (no skill carries it).
        let self_used_attack = (cfg.flags.intersects(ModFlags::ATTACK)
            || has_type(SkillTypes::ATTACK))
            && !cfg.skill_types_intersect(
                SkillTypes::TRIGGERED
                    | SkillTypes::USED_BY_PROXY
                    | SkillTypes::USED_BY_TOTEM
                    | SkillTypes::SUMMONS_TOTEM
                    | SkillTypes::TRAPPED
                    | SkillTypes::REMOTE_MINED,
            );
        // Use the tracked accessor even when the input is absent: config
        // discovery needs to know this condition can select the snapshot.
        let requested_value = cfg.condition("AncestrallyBoosted");
        let requested = cfg
            .conditions
            .contains_key("AncestrallyBoosted")
            .then_some(requested_value);
        let snapshot = requested.unwrap_or_else(|| db.flag(cfg, "Condition:WarcryMaxHit"));
        let interval = if strike || special {
            sum("AncestralCallCooldown")
        } else if slam {
            sum("FistOfWarCooldown")
        } else {
            0.0
        };
        // The optional input must stay optional: an absent timer does not
        // mean that the support is ready, nor that an attack just consumed it.
        let elapsed = cfg.multiplier_if_set("AncestralBoostElapsedSeconds");
        let periodic_ready = |interval: f64| {
            interval > 0.0
                && interval.is_finite()
                && elapsed.map_or(snapshot, |seconds| {
                    seconds.is_finite() && seconds >= interval
                })
        };
        let skill_allows_boost = !cfg
            .skill_type_table
            .from_name("CannotSpiritStrike")
            .is_some_and(has_type);
        let primary_sources_ready = self_used_attack
            && skill_allows_boost
            && !cfg.skip_primary_ancestral_boost_sources
            && (sum("GuidedHandBoostWindow") > 0.0
                || (strike
                    && db.max_scaled_by_name(
                        ModType::Base,
                        cfg,
                        &["PeriodicStrikeBoostCooldown"],
                        |modifier, cooldown| {
                            // The identical implicit text is local to the weapon
                            // supplying the Strike. A passive has no weapon slot.
                            let slot = modifier.origin.as_ref().and_then(|o| o.slot.as_deref());
                            let local_hand = match slot {
                                Some(slot) if slot == EquipmentSlot::Weapon1.id() => {
                                    Some(crate::HandTag::MainHand)
                                }
                                Some(slot) if slot == EquipmentSlot::Weapon2.id() => {
                                    Some(crate::HandTag::OffHand)
                                }
                                _ => None,
                            };
                            let weapon_used = local_hand.is_none_or(|label| {
                                env.hand_sources.iter().any(|hand| {
                                    hand.label == label
                                        && hand.weapon.flags.intersects(ModFlags::WEAPON)
                                })
                            });
                            if weapon_used && periodic_ready(cooldown) {
                                cooldown
                            } else {
                                0.0
                            }
                        },
                    ) > 0.0));
        let cry_targets = sum("AncestralCryStrikeTargets");
        let cry_active = (strike || slam) && cry_targets > 0.0;
        let support_ready = source && elapsed.map_or(snapshot, |_| periodic_ready(interval));
        let skill_sources_ready = (strike || slam || special) && (cry_active || support_ready);
        (
            self_used_attack
                && requested != Some(false)
                && (primary_sources_ready || skill_sources_ready),
            if cry_active { cry_targets } else { 2.0 },
        )
    };
    env.cfg
        .conditions
        .insert("AncestrallyBoosted".into(), active);
    if active && env.cfg.conditions.get("Boosted") != Some(&false) {
        env.cfg.conditions.insert("Boosted".into(), true);
    }
    env.cfg.conditions.insert(
        "AncestralBoostSnapshot".into(),
        active && !env.cfg.ancestral_boost_assume_supported,
    );
    env.cfg.multipliers.insert(
        "AncestralBoostEffect".into(),
        if active { effect } else { 0.0 },
    );
    env.cfg
        .multipliers
        .insert("AncestralBoostStrikeTargets".into(), targets);
}
