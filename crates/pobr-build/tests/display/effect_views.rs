//! Reported on-hit effect views and character limit views (`calc::effect_views`).
//! Game numbers: KeywordPopups Armour Break ("Players Break 3 times Armour
//! against Normal Monsters"), Daze 8 s, Maim 4 s, Blind 4 s, Elemental
//! Infusions (3 of each), Surrounded (3 metres).

use pobr_build::SessionDetailExt;
use pobr_build::display_value;
use pobr_calc::calc::MinimalInput;
use pobr_calc::{CalcConfig, Modifier};
use pobr_data::monster::EnemyTier;
use pobr_data::prelude::*;
use pobr_rules::session::CalculationSession;

fn session(cfg: CalcConfig, lines: &[&str]) -> CalculationSession {
    let mut session = super::support::session(MinimalInput {
        base_life: 1000.0,
        base_mana: 500.0,
        base_hit_min: 100.0,
        base_hit_max: 100.0,
        base_action_rate: 1.0,
        ..Default::default()
    })
    .with_config(crate::support::with_game_tables(cfg));
    session.add_modifier_texts(lines).unwrap();
    assert!(
        session.unsupported_modifier_texts().is_empty(),
        "{:?}",
        session.unsupported_modifier_texts()
    );
    session
}

fn input(session: &CalculationSession, stat: &str, id: &str) -> f64 {
    let detail = session.derived_detail(stat).unwrap();
    detail
        .inputs
        .iter()
        .find(|(name, _)| name == id)
        .unwrap_or_else(|| panic!("{stat} has no {id}: {:?}", detail.inputs))
        .1
}

fn close(actual: f64, expected: f64) {
    assert!((actual - expected).abs() < 1e-9, "{actual} != {expected}");
}

#[test]
fn impale_magnitude_scales_stored_damage_and_the_separate_spectral_explosion() {
    use pobr_rules::rules::skill_stats::skill_modifiers;

    for spectral in [false, true] {
        let mut lines = vec![
            "15% increased [Impale] [BuffMagnitude|Magnitude]",
            "You can apply +5 Maximum [Impale|Impales] on targets",
        ];
        if spectral {
            lines.push("• [Impale|Impales] inflicted are [SpectralImpale|Spectral]");
        }
        let mut s = session(CalcConfig::attack(), &lines);
        // Ethereal Knives' standard stat set inflicts one and has 100% more magnitude.
        s.add_modifiers(skill_modifiers("inflict_impale_X_times_on_hit", 1.0).unwrap());
        s.add_modifiers(skill_modifiers("active_skill_impale_magnitude_+%_final", 100.0).unwrap());
        s.add_enemy_modifiers([Modifier::number(
            "Multiplier:ImpaleStacks",
            ModType::Base,
            20.0,
        )]);
        s.perform_minimal().unwrap();
        let out = s.output();
        close(display_value(out, "MaximumImpales"), 25.0);
        close(
            display_value(out, "ImpaleDamagePerStack"),
            100.0 * 0.30 * 1.15 * 2.0,
        );
        close(
            display_value(out, "SpectralImpaleExplosionDamagePerStack"),
            if spectral { 41.4 } else { 0.0 },
        );
        close(display_value(out, "ImpalesExtractedPerHit"), 0.0);
        close(out.average_damage, 100.0);
    }

    let mut plain = session(CalcConfig::attack(), &["8% increased Impale Magnitude"]);
    plain.perform_minimal().unwrap();
    close(display_value(plain.output(), "ImpaleDamagePerStack"), 0.0);
}

#[test]
fn impale_extraction_uses_existing_stacks_and_surpassing_chance() {
    use pobr_rules::rules::skill_stats::skill_modifiers;

    for (available, attack, expected) in [
        (0.0, true, 0.0),
        (1.0, true, 1.0),
        (4.0, true, 4.0),
        (5.0, true, 4.15),
        (5.0, false, 0.0),
    ] {
        let cfg = if attack {
            CalcConfig::attack()
        } else {
            CalcConfig::spell()
        };
        let mut s = session(
            cfg,
            &["215% [Surpassing] chance to extract an additional [Impale]"],
        );
        s.add_modifiers(
            skill_modifiers("extract_up_to_X_additional_impale_stacks_on_hit", 1.0).unwrap(),
        );
        s.add_enemy_modifiers([Modifier::number(
            "Multiplier:ImpaleStacks",
            ModType::Base,
            available,
        )]);
        s.perform_minimal().unwrap();
        close(
            display_value(s.output(), "ImpalesExtractedPerHit"),
            expected,
        );
    }
}

#[test]
fn impale_weapon_lines_affect_only_their_own_hand() {
    use pobr_calc::calc::hand_pass::{HandSource, WeaponBase};
    use pobr_data::item::{EquipmentSlot, Item, ItemRarity};

    let weapon = Item {
        base: "Glass Shank".into(),
        rarity: ItemRarity::Rare,
        quality: 0,
        corrupted: false,
        implicit_texts: vec![],
        modifier_texts: vec![
            "Extracts an additional Impale on Hit".into(),
            "Hits with this Weapon Impale Frozen Enemies 5 times".into(),
            "Treat Cold Damage as though it was Physical for determining Impale Magnitude".into(),
        ],
        enchant_texts: vec![],
        rolled_defence: Default::default(),
        socketed: vec![],
        parsed_stats: vec![],
        mod_line_meta: Vec::new(),
    };
    for (frozen, hand, stored, extracted, lightning) in [
        (false, EquipmentSlot::Weapon1, 0.0, 1.5, 0.0),
        (true, EquipmentSlot::Weapon1, 45.0, 0.5, 45.0 * 0.4),
        (true, EquipmentSlot::Weapon2, 45.0, 0.5, 0.0),
    ] {
        let mut s = session(
            CalcConfig::attack().with_condition("EnemyFrozen", frozen),
            &[],
        );
        s.add_weapon_item(EquipmentSlot::Weapon1, &weapon).unwrap();
        let dagger = Item {
            base: "Storm Dagger".into(),
            implicit_texts: vec!["Impales inflicted with this Weapon are Electrified".into()],
            modifier_texts: vec![],
            ..weapon.clone()
        };
        s.add_weapon_item(hand, &dagger).unwrap();
        assert!(
            s.unsupported_modifier_texts().is_empty(),
            "{:?}",
            s.unsupported_modifier_texts()
        );
        s.set_hand_sources(
            vec![
                HandSource::main_hand(WeaponBase::default()),
                HandSource::off_hand(WeaponBase::default()),
            ],
            false,
        );
        s.add_modifiers([
            Modifier::number("ColdDamageMin", ModType::Base, 50.0),
            Modifier::number("ColdDamageMax", ModType::Base, 50.0),
        ]);
        s.add_enemy_modifiers([Modifier::number(
            "Multiplier:ImpaleStacks",
            ModType::Base,
            5.0,
        )]);
        s.perform_minimal().unwrap();
        close(display_value(s.output(), "ImpaleDamagePerStack"), stored);
        // Storm Dagger's local_impales_are_electrified confers no Impale by
        // itself. GameConstants.ElectrifiedImpaleAoEDamagePercentage = 40.
        close(
            display_value(s.output(), "ElectrifiedImpaleExplosionDamagePerStack"),
            lightning,
        );
        close(
            display_value(s.output(), "SpectralImpaleExplosionDamagePerStack"),
            0.0,
        );
        close(
            display_value(s.output(), "ImpalesExtractedPerHit"),
            extracted,
        );
    }
}

#[test]
fn recent_extractions_and_ignited_enemies_scale_separate_attack_stats_up_to_ten() {
    use pobr_build::{DataOrchestratorOptions, calculate_with_data_session, parse_build};
    let calculate = |skill: &str, extracted: u32, ignited: u32| {
        let xml = format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Tree activeSpec="1"><Spec treeVersion="1_0" nodes="18357,2814"/></Tree>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Makeshift Crossbow
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
<Skills activeSkillSet="1"><SkillSet id="1"><Skill enabled="true">
  <Gem skillId="{skill}" level="20" enabled="true"/>
</Skill></SkillSet></Skills>
<Config>
  <Input name="multiplierImpalesOnEnemy" number="12"/>
  <Input name="multiplierImpalesExtractedPast8Seconds" number="{extracted}"/>
  <Input name="multiplierEnemiesIgnitedPast8Seconds" number="{ignited}"/>
</Config></PathOfBuilding2>"#
        );
        let result = calculate_with_data_session(
            &parse_build(&xml).unwrap(),
            super::support::build_data(),
            &DataOrchestratorOptions::against_reference_enemy(),
        )
        .unwrap();
        let area = result
            .mod_db()
            .sum_by_name(ModType::Inc, result.config(), &["AreaOfEffect"]);
        (display_value(result.output(), "ImpaleDamagePerStack"), area)
    };
    let attack = "GravenStakesPlayer";
    let (base, area) = calculate(attack, 0, 0);
    assert!(base > 0.0);
    for (count, factor) in [(3, 1.12), (10, 1.40), (15, 1.40)] {
        let (stored, unchanged) = calculate(attack, count, 0);
        close(stored, base * factor);
        close(unchanged, area);
        let (unchanged, expanded) = calculate(attack, 0, count);
        close(unchanged, base);
        close(expanded, area + 100.0 * (factor - 1.0));
    }
    assert_eq!(
        calculate("FireballPlayer", 0, 10),
        calculate("FireballPlayer", 0, 0)
    );
}

#[test]
fn impale_graven_stakes_explosion_scales_with_the_configured_count_and_passive_limit() {
    use pobr_build::{DataOrchestratorOptions, calculate_with_data_session, parse_build};

    let calculate = |set, count, nodes| {
        let xml = format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Tree activeSpec="1"><Spec treeVersion="1_0" nodes="{nodes}"/></Tree>
<Items activeItemSet="1">
  <Item id="1">Rarity: NORMAL
Makeshift Crossbow
</Item>
  <ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet>
</Items>
<Skills activeSkillSet="1"><SkillSet id="1"><Skill enabled="true">
  <Gem skillId="GravenStakesPlayer" level="20" enabled="true" statSetIndex="{set}"/>
</Skill></SkillSet></Skills>
<Config><Input name="multiplierImpalesOnEnemy" number="{count}"/></Config>
</PathOfBuilding2>"#
        );
        calculate_with_data_session(
            &parse_build(&xml).unwrap(),
            super::support::build_data(),
            &DataOrchestratorOptions::against_reference_enemy(),
        )
        .unwrap()
    };
    let impact = calculate(1, 0, "");
    close(
        calculate(1, 22, "18286").output().average_damage,
        impact.output().average_damage,
    );
    let explosion = calculate(2, 0, "");
    assert!(explosion.output().average_damage > 0.0);
    close(
        calculate(2, 30, "").output().average_damage / explosion.output().average_damage,
        1.0 + 0.15 * 20.0,
    );
    let with_limit = calculate(2, 30, "18286");
    close(display_value(with_limit.output(), "MaximumImpales"), 22.0);
    close(
        with_limit.output().average_damage / explosion.output().average_damage,
        1.0 + 0.15 * 22.0,
    );
}

#[test]
fn crippling_toxins_maim_requires_a_poisoned_enemy_and_an_attack() {
    // Crippling Toxins (43677), maim_on_hit_%_vs_poisoned_enemies.
    let text = "25% chance for Attacks to Maim on Hit against Poisoned Enemies";
    for (attack, poisoned, expected) in [(true, true, 25.0), (true, false, 0.0), (false, true, 0.0)]
    {
        let cfg = if attack {
            CalcConfig::attack()
        } else {
            CalcConfig::spell()
        }
        .with_condition("EnemyPoisoned", poisoned);
        let mut s = session(cfg, &[text]);
        s.perform_minimal().unwrap();
        close(input(&s, "MaimUptime", "DebuffChance"), expected);
        assert!(
            !s.config().condition("EnemyMaimed"),
            "a chance must not enable the enemy state"
        );
    }
}

#[test]
fn pin_application_uses_primed_thresholds_without_granting_buildup() {
    for (rarity, threshold) in [
        (None, 40.0),
        (Some("Magic"), 50.0),
        (Some("Rare"), 60.0),
        (Some("Unique"), 70.0),
    ] {
        let mut s = session(
            CalcConfig::spell(),
            &["Pin Enemies which are Primed for Pinning"],
        );
        if let Some(rarity) = rarity {
            s.add_enemy_modifiers([Modifier::flag(format!("Condition:{rarity}"))]);
        }
        s.perform_minimal().unwrap();
        assert_eq!(display_value(s.output(), "PinBuildupRequired"), threshold);
        assert_eq!(display_value(s.output(), "PinBuildupAvg"), 0.0);
        assert_eq!(display_value(s.output(), "PinDuration"), 3.0);
        assert_eq!(
            input(&s, "PinBuildupRequired", "PrimedPinThreshold"),
            threshold
        );
        assert_eq!(input(&s, "PinBuildupRequired", "PinsPrimedEnemies"), 1.0);
    }

    let mut regular = session(CalcConfig::spell(), &["Physical Damage is Pinning"]);
    regular.perform_minimal().unwrap();
    assert!(display_value(regular.output(), "PinBuildupAvg") > 0.0);
    assert_eq!(display_value(regular.output(), "PinBuildupRequired"), 100.0);

    for block in [None, Some("CannotPin")] {
        let lines = if block.is_some() {
            vec!["Pin Enemies which are Primed for Pinning"]
        } else {
            vec![]
        };
        let mut s = session(CalcConfig::spell(), &lines);
        if let Some(flag) = block {
            s.add_modifiers([Modifier::flag(flag)]);
        }
        s.perform_minimal().unwrap();
        assert_eq!(display_value(s.output(), "PinBuildupRequired"), 0.0);
        assert_eq!(display_value(s.output(), "PinDuration"), 0.0);
    }
}

#[test]
fn release_freeze_and_pin_show_consumptions_without_extending_their_durations() {
    for (rarity, uses) in [
        ("Normal", 1.0),
        ("Magic", 1.0),
        ("Rare", 2.0),
        ("Unique", 3.0),
    ] {
        for modern in [false, true] {
            let mut cfg = CalcConfig::spell()
                .with_damage_type(DamageType::Cold)
                .with_mode_effective(true);
            std::sync::Arc::make_mut(&mut cfg.constants).poe_1_0_enemy_rules = modern;
            let mut s = session(cfg, &["Pin Enemies which are Primed for Pinning"]);
            s.add_modifiers([Modifier::number(
                "PhysicalDamageConvertToCold",
                ModType::Base,
                100.0,
            )]);
            s.add_enemy_modifiers([Modifier::flag(format!("Condition:{rarity}"))]);
            s.perform_minimal().unwrap();
            for (stat, duration) in [("PinDuration", 3.0), ("FreezeDuration", 4.0)] {
                assert_eq!(display_value(s.output(), stat), duration);
                let detail = s.derived_detail(stat).unwrap();
                assert_eq!(
                    detail
                        .context
                        .iter()
                        .find(|(k, _)| k == "BaseImmobilisationConsumptions")
                        .map(|row| row.1),
                    modern.then_some(uses)
                );
            }
        }
    }
}

#[test]
fn pin_duration_uses_runtime_base_modifiers_and_enemy_expiry() {
    let mut cfg = CalcConfig::spell().with_mode_effective(true);
    std::sync::Arc::make_mut(&mut cfg.constants)
        .game_constants
        .game
        .pin_base_duration = 5.0;
    let mut s = session(
        cfg,
        &[
            "Pin Enemies which are Primed for Pinning",
            "50% increased Pin duration",
            "25% reduced Pin duration",
        ],
    );
    s.add_modifiers([Modifier::number("EnemyPinDuration", ModType::More, 20.0)]);
    s.add_enemy_modifiers([Modifier::number("BuffExpireFaster", ModType::Inc, -50.0)]);
    s.perform_minimal().unwrap();
    close(
        display_value(s.output(), "PinDuration"),
        5.0 * 1.25 * 1.2 * 2.0,
    );
    close(input(&s, "PinDuration", "BasePinDuration"), 5.0);
    close(input(&s, "PinDuration", "PinDurationIncreased"), 25.0);
    close(input(&s, "PinDuration", "PinDurationMore"), 1.2);
    close(input(&s, "PinDuration", "EnemyDebuffDuration"), 2.0);
}

#[test]
fn pin_gem_stats_share_the_application_model() {
    let mut s = session(CalcConfig::spell(), &[]);
    for (stat, value) in [
        ("pin_almost_pinned_enemies", 1.0),
        ("pin_duration_+%", 25.0),
        ("support_pin_pin_duration_+%_final", 50.0),
    ] {
        let modifiers = pobr_rules::rules::skill_stats::skill_modifiers(stat, value).unwrap();
        s.add_modifiers(modifiers);
    }
    s.perform_minimal().unwrap();
    assert_eq!(display_value(s.output(), "PinBuildupRequired"), 40.0);
    close(display_value(s.output(), "PinDuration"), 3.0 * 1.25 * 1.5);
    assert_eq!(display_value(s.output(), "PinBuildupAvg"), 0.0);
}

#[test]
fn incision_stacks_need_build_infliction_instead_of_a_skill_or_player_buff_grant() {
    use pobr_rules::rules::skill_stats::{self, BuffSkill};

    for can_inflict in [false, true] {
        let mut s = session(CalcConfig::attack().with_mode_effective(true), &[]);
        let stat = "apply_X_incision_on_hit";
        s.add_modifiers(skill_stats::skill_modifiers(stat, 1.0).unwrap());
        s.add_modifiers(
            skill_stats::player_buff_modifiers(stat, 1.0, BuffSkill::default()).unwrap(),
        );
        if can_inflict {
            s.add_modifiers([Modifier::flag("Condition:CanInflictIncision")]);
        }
        s.add_enemy_modifiers([Modifier::number(
            "Multiplier:IncisionStack",
            ModType::Base,
            10.0,
        )]);
        s.perform_minimal().unwrap();
        assert_eq!(
            display_value(s.output(), "BleedChance"),
            if can_inflict { 100.0 } else { 0.0 }
        );
    }
}

#[test]
fn primed_pin_cannot_apply_without_hits_or_to_an_immune_enemy() {
    for immune in [false, true] {
        let cfg = if immune {
            CalcConfig::spell()
        } else {
            CalcConfig::spell()
                .with_flags(ModFlags::SPELL)
                .with_skill_name(Some("Non-hitting skill".into()))
        };
        let mut s = session(cfg, &["Pin Enemies which are Primed for Pinning"]);
        if immune {
            s.add_enemy_modifiers([Modifier::flag("PinImmune")]);
        }
        s.perform_minimal().unwrap();
        assert_eq!(display_value(s.output(), "PinBuildupRequired"), 0.0);
        assert_eq!(display_value(s.output(), "PinDuration"), 0.0);
    }
}

fn armour_session(tier: EnemyTier, cfg: CalcConfig, lines: &[&str]) -> CalculationSession {
    let mut session = session(cfg.with_mode_effective(true), lines);
    session.setup_enemy(10, tier);
    session.add_enemy_modifiers([Modifier::number("Armour", ModType::Override, 1000.0)]);
    session.perform_minimal().unwrap();
    session
}

#[test]
fn shattering_blow_breaks_a_share_of_armour_only_on_a_heavy_stunning_hit() {
    // Shattering Blow (53527), armour_break_%_of_armour_on_heavy_stunning.
    let text = "Break 50% of Armour on Heavy Stunning an Enemy";
    let lines = [text, "Hits Break 50 Armour", "Break 20% increased Armour"];
    let already = armour_session(
        EnemyTier::Boss,
        CalcConfig::attack().with_condition("EnemyHeavyStunned", true),
        &lines,
    );
    close(display_value(already.output(), "ArmourBreakPerHit"), 60.0);
    let cfg = CalcConfig::attack().with_condition("AlwaysHeavyStunning", true);
    let active = armour_session(EnemyTier::Boss, cfg.clone(), &lines);
    close(
        display_value(active.output(), "ArmourBreakPerHit"),
        (50.0 + 500.0) * 1.2,
    );
    close(
        input(
            &active,
            "ArmourBreakPerHit",
            "ArmourBreakOnHeavyStunPercent",
        ),
        50.0,
    );
    close(input(&active, "ArmourBreakPerHit", "EnemyArmour"), 1000.0);
    close(
        display_value(active.output(), "HitsToFullyBreakArmour"),
        2.0,
    );
    assert!(!active.config().condition("EnemyArmourFullyBroken"));
    let mut blocked = session(cfg, &[text]);
    blocked.add_modifiers([Modifier::flag("CannotHeavyStun")]);
    blocked.add_enemy_modifiers([Modifier::number("Armour", ModType::Override, 1000.0)]);
    blocked.perform_minimal().unwrap();
    close(display_value(blocked.output(), "ArmourBreakPerHit"), 0.0);
}

#[test]
fn armour_break_per_hit_counts_flat_damage_increase_and_rarity() {
    let lines = [
        "Hits Break 50 Armour",
        "Break 50% increased Armour",
        "Hits Break 30% increased Armour on targets with Ailments",
        "Break Armour equal to 10% of Hit Damage dealt",
    ];
    let normal = armour_session(EnemyTier::None, CalcConfig::spell(), &lines);
    let out = normal.output();
    // The hit's dealt damage after the enemy's 1000 Armour.
    let dealt = input(&normal, "ArmourBreakPerHit", "HitDamageAsArmourBreakDamage");
    assert!(dealt > 0.0 && dealt < 100.0, "{dealt}");
    // Normal monster: (50 + 10% of dealt) * 1.5 * 3. The ailment line needs
    // an ailmented enemy.
    let per_hit = (50.0 + dealt * 0.1) * 1.5 * 3.0;
    close(display_value(out, "ArmourBreakPerHit"), per_hit);
    close(
        input(&normal, "ArmourBreakPerHit", "ArmourBreakRarityMultiplier"),
        3.0,
    );
    let hits = (1000.0 / per_hit).ceil();
    assert_eq!(display_value(out, "HitsToFullyBreakArmour"), hits);
    // One landed hit per second.
    close(display_value(out, "TimeToFullyBreakArmour"), hits);
    close(
        input(&normal, "TimeToFullyBreakArmour", "EnemyArmour"),
        1000.0,
    );

    // Ailmented target: 50% + 30% increased.
    let ignited = armour_session(
        EnemyTier::None,
        CalcConfig::spell().with_condition("EnemyIgnited", true),
        &lines,
    );
    let dealt = input(
        &ignited,
        "ArmourBreakPerHit",
        "HitDamageAsArmourBreakDamage",
    );
    close(
        display_value(ignited.output(), "ArmourBreakPerHit"),
        (50.0 + dealt * 0.1) * 1.8 * 3.0,
    );

    // A boss counts as Rare or Unique: no multiplier.
    let boss = armour_session(EnemyTier::Boss, CalcConfig::spell(), &lines);
    close(
        input(&boss, "ArmourBreakPerHit", "ArmourBreakRarityMultiplier"),
        1.0,
    );

    // Explicit Magic (2x) and Rare (1x) enemy conditions match KeywordPopups.
    let mut magic = session(CalcConfig::spell().with_mode_effective(true), &lines);
    magic.setup_enemy(10, EnemyTier::None);
    magic.add_enemy_modifiers([
        Modifier::number("Armour", ModType::Override, 1000.0),
        Modifier::flag("Condition:Magic"),
    ]);
    magic.perform_minimal().unwrap();
    close(
        input(&magic, "ArmourBreakPerHit", "ArmourBreakRarityMultiplier"),
        2.0,
    );

    let mut rare = session(CalcConfig::spell().with_mode_effective(true), &lines);
    rare.setup_enemy(10, EnemyTier::None);
    rare.add_enemy_modifiers([
        Modifier::number("Armour", ModType::Override, 1000.0),
        Modifier::flag("Condition:Rare"),
    ]);
    rare.perform_minimal().unwrap();
    close(
        input(&rare, "ArmourBreakPerHit", "ArmourBreakRarityMultiplier"),
        1.0,
    );

    // Reported only: damage is unchanged by the per-hit lines.
    let plain = armour_session(EnemyTier::None, CalcConfig::spell(), &[]);
    close(plain.output().dps, out.dps);
    assert_eq!(display_value(plain.output(), "ArmourBreakPerHit"), 0.0);
    assert_eq!(display_value(plain.output(), "HitsToFullyBreakArmour"), 0.0);
}

#[test]
fn critical_spell_armour_break_uses_the_critical_share_of_physical_damage() {
    let lines = [
        "Break Armour on Critical Hit with Spells equal to 10% of Physical Damage dealt",
        "+20% to Critical Hit Chance",
    ];
    let s = armour_session(EnemyTier::Boss, CalcConfig::spell(), &lines);
    let out = s.output();
    let c = out.crit_chance;
    let m = out.crit_multiplier;
    assert!(c > 0.0 && m > 1.0, "{c} {m}");
    let crit_physical = input(
        &s,
        "ArmourBreakPerHit",
        "PhysicalCritDamageAsArmourBreakDamage",
    );
    assert!(crit_physical > 0.0);
    // Boss (Rare/Unique): no rarity multiplier; 10% of the critical part.
    close(display_value(out, "ArmourBreakPerHit"), crit_physical * 0.1);
    let increased = armour_session(
        EnemyTier::Boss,
        CalcConfig::spell(),
        &[
            lines[0],
            lines[1],
            "Critical Hits Break 25% increased Armour",
            "Break 50% increased Armour",
            "Hits Break 100 Armour",
        ],
    );
    close(
        display_value(increased.output(), "ArmourBreakPerHit"),
        100.0 * (1.5 + 0.25 * c) + crit_physical * 0.1 * 1.75,
    );
    // A spell that never crits breaks nothing.
    let mut no_crit = session(
        CalcConfig::spell().with_mode_effective(true),
        &["Break Armour on Critical Hit with Spells equal to 10% of Physical Damage dealt"],
    );
    no_crit.setup_enemy(10, EnemyTier::Boss);
    no_crit.add_enemy_modifiers([Modifier::number("Armour", ModType::Override, 1000.0)]);
    no_crit.add_modifiers([Modifier::flag("NeverCrit")]);
    no_crit.perform_minimal().unwrap();
    assert_eq!(display_value(no_crit.output(), "ArmourBreakPerHit"), 0.0);
}

#[test]
fn debuff_uptimes_use_keyword_durations_and_evenly_spaced_hits() {
    // Spell, one hit per second. Daze: 10% chance, 8 s * 1.25 = 10 hits per
    // window, 1 - 0.9^10.
    let daze = {
        let mut s = session(
            CalcConfig::spell(),
            &["10% chance to Daze on Hit", "25% increased Daze Duration"],
        );
        s.perform_minimal().unwrap();
        s
    };
    close(
        display_value(daze.output(), "DazeUptime"),
        100.0 * (1.0 - 0.9f64.powi(10)),
    );
    close(input(&daze, "DazeUptime", "DebuffBaseDuration"), 8.0);

    // Attacks: Maim 25% over 4 hits; Blind 10% + 10% over 4 s * 1.5 = 6 hits.
    let lines = [
        "Attacks have 25% chance to Maim on Hit",
        "10% chance to Blind Enemies on Hit with Attacks",
        "10% Global chance to Blind Enemies on Hit",
        "50% increased Blind duration",
    ];
    let mut attack = session(CalcConfig::attack(), &lines);
    attack.perform_minimal().unwrap();
    let hit_rate = input(&attack, "MaimUptime", "LandedHitsPerSecond");
    assert!(hit_rate > 0.0);
    let uptime = |p: f64, n: f64| {
        let k = n.floor();
        let f = n - k;
        100.0 * (f * (1.0 - (1.0 - p).powf(k + 1.0)) + (1.0 - f) * (1.0 - (1.0 - p).powf(k)))
    };
    close(
        display_value(attack.output(), "MaimUptime"),
        uptime(0.25, hit_rate * 4.0),
    );
    close(
        display_value(attack.output(), "BlindUptime"),
        uptime(0.2, hit_rate * 6.0),
    );
    // A spell does not carry the attack-only chances.
    let mut spell = session(CalcConfig::spell(), &lines);
    spell.perform_minimal().unwrap();
    assert_eq!(display_value(spell.output(), "MaimUptime"), 0.0);
    close(
        display_value(spell.output(), "BlindUptime"),
        100.0 * (1.0 - 0.9f64.powi(6)),
    );
    // A Blind-immune enemy cannot be Blinded.
    let mut immune = session(CalcConfig::spell(), &lines);
    immune.add_enemy_modifiers([Modifier::flag("BlindImmune")]);
    immune.perform_minimal().unwrap();
    assert_eq!(display_value(immune.output(), "BlindUptime"), 0.0);
}

#[test]
fn infusion_surrounded_curse_delay_and_remnant_views() {
    let curse = SkillTypes::APPLIES_CURSE;
    let remnants = SkillTypes::GENERATES_REMNANTS;
    let lines = [
        "+1 to maximum Fire Infusions",
        "+1 to maximum number of Elemental Infusions",
        "50% increased Surrounded Area of Effect",
        "Double Activation Delay of Curses",
        "10% slower Curse Activation",
        "17% chance to create an additional Remnant",
    ];
    let mut s = session(
        CalcConfig::spell().with_skill_types(curse | remnants),
        &lines,
    );
    // The curse's own `curse_delay_duration_ms` = 1000.
    s.add_modifiers([Modifier::number("CurseDelayBase", ModType::Base, 1.0)]);
    s.perform_minimal().unwrap();
    let out = s.output();
    assert_eq!(display_value(out, "MaximumFireInfusions"), 5.0);
    assert_eq!(display_value(out, "MaximumColdInfusions"), 4.0);
    assert_eq!(display_value(out, "MaximumLightningInfusions"), 4.0);
    // 3 m: floor(30 * floor(100 * sqrt(1.5)) / 100) = 36 tenths.
    close(display_value(out, "SurroundedRadiusMetres"), 3.6);
    // 1 s * (1 + 10%) * 2.
    close(display_value(out, "CurseActivationDelay"), 2.2);
    close(display_value(out, "RemnantsPerUse"), 1.17);
    for stat in [
        "MaximumFireInfusions",
        "SurroundedRadiusMetres",
        "CurseActivationDelay",
        "RemnantsPerUse",
    ] {
        assert!(s.derived_detail(stat).is_some(), "{stat}");
    }

    let mut plain = session(CalcConfig::spell(), &[]);
    plain.perform_minimal().unwrap();
    let out = plain.output();
    assert_eq!(display_value(out, "MaximumColdInfusions"), 3.0);
    close(display_value(out, "SurroundedRadiusMetres"), 3.0);
    // Not a curse, and creates no Remnants.
    assert_eq!(display_value(out, "CurseActivationDelay"), 0.0);
    assert_eq!(display_value(out, "RemnantsPerUse"), 0.0);
}

#[test]
fn standalone_chaos_immunity_and_charm_recharge_start() {
    let mut immune = session(
        CalcConfig::spell().with_mode_effective(true),
        &["Immune to Chaos Damage"],
    );
    immune.setup_enemy(70, EnemyTier::None);
    immune.perform_minimal().unwrap();
    assert_eq!(display_value(immune.output(), "ChaosTakenDotMult"), 0.0);
    let mut plain = session(CalcConfig::spell().with_mode_effective(true), &[]);
    plain.setup_enemy(70, EnemyTier::None);
    plain.perform_minimal().unwrap();
    assert!(display_value(plain.output(), "ChaosTakenDotMult") > 0.0);

    // Thawing Charm, enabled: Energy Shield Recharge starts immediately.
    let lines = [
        "+100 to maximum Energy Shield",
        "Energy Shield Recharge starts on use",
    ];
    let mut charm = session(
        CalcConfig::spell().with_condition("UsingCharm", true),
        &lines,
    );
    charm.perform_minimal().unwrap();
    assert_eq!(display_value(charm.output(), "EsRechargeDelay"), 0.0);
    let mut unused = session(CalcConfig::spell(), &lines);
    unused.perform_minimal().unwrap();
    assert_eq!(display_value(unused.output(), "EsRechargeDelay"), 4.0);
}

#[test]
fn stat_threshold_mods_evaluate_attributes_and_reservations_in_session() {
    let lines = [
        "100% increased Spell Damage while Dexterity is below 100",
        "50% increased Spell Damage while you have at least 200 Dexterity",
        "25% increased Spell Damage if you have reserved Life and Mana",
    ];

    let base_damage = |dex: f64, reserve_life: f64, reserve_mana: f64| {
        let mut cfg = CalcConfig::spell();
        cfg.stats.insert("Dexterity".into(), dex);
        let mut s = session(cfg, &lines);
        if reserve_life > 0.0 {
            s.add_modifiers([Modifier::number(
                "LifeReserved",
                ModType::Base,
                reserve_life,
            )]);
        }
        if reserve_mana > 0.0 {
            s.add_modifiers([Modifier::number(
                "ManaReserved",
                ModType::Base,
                reserve_mana,
            )]);
        }
        s.perform_minimal().unwrap();
        s.output().dps
    };

    // Baseline Spell hit is 100 (neither threshold held at Dex=150 with no reservation).
    close(base_damage(150.0, 0.0, 0.0), 100.0);
    // Strict `< 100` boundary: 99 applies (+100%), 100 does not.
    close(base_damage(99.0, 0.0, 0.0), 200.0);
    close(base_damage(100.0, 0.0, 0.0), 100.0);
    // `>= 200` Dexterity (+50%).
    close(base_damage(200.0, 0.0, 0.0), 150.0);
    // Requires BOTH Life and Mana reserved (+25%).
    close(base_damage(150.0, 10.0, 0.0), 100.0);
    close(base_damage(150.0, 0.0, 10.0), 100.0);
    close(base_damage(150.0, 10.0, 10.0), 125.0);
}

#[test]
fn self_ignite_on_hit_and_armour_break_on_crit_compute_expected_values() {
    // 1. Self Immolation: ReflectIgniteToSelf reports reflected self-ignite chance
    //    respecting player Ignite immunity and avoidance.
    let base_fire = |extra: &[&str]| {
        let mut s = session(CalcConfig::spell().with_mode_effective(true), extra);
        s.add_modifiers([
            Modifier::number("FireDamageMin", ModType::Base, 500.0),
            Modifier::number("FireDamageMax", ModType::Base, 500.0),
            Modifier::number("EnemyIgniteChance", ModType::Base, 80.0),
        ]);
        s.setup_enemy(70, EnemyTier::None);
        s.perform_minimal().unwrap();
        s
    };
    let plain = base_fire(&[]);
    assert_eq!(display_value(plain.output(), "SelfIgniteChanceOnHit"), 0.0);

    let reflected = base_fire(&["Ignites you cause are reflected back to you"]);
    let ignite_chance = display_value(reflected.output(), "IgniteChancePerHit");
    assert!(ignite_chance > 0.0);
    close(
        display_value(reflected.output(), "SelfIgniteChanceOnHit"),
        ignite_chance,
    );
    assert!(!reflected.detail_sources("SelfIgniteChanceOnHit").is_empty());

    let avoided = base_fire(&[
        "Ignites you cause are reflected back to you",
        "50% chance to Avoid being Ignited",
    ]);
    close(
        display_value(avoided.output(), "SelfIgniteChanceOnHit"),
        ignite_chance * 0.5,
    );

    let immune = base_fire(&[
        "Ignites you cause are reflected back to you",
        "Immune to Ignite",
    ]);
    assert_eq!(display_value(immune.output(), "SelfIgniteChanceOnHit"), 0.0);

    // 2. Critical Hits Break # Armour: contributes flat Armour Break scaled by crit chance.
    let mut crit_break = session(
        CalcConfig::attack().with_mode_effective(true),
        &[
            "Critical Hits Break 400 Armour",
            "+50% to Critical Hit Chance",
        ],
    );
    crit_break.add_modifiers([Modifier::flag("AlwaysHit")]);
    crit_break.setup_enemy(70, EnemyTier::Boss);
    crit_break.perform_minimal().unwrap();
    // Base crit (0% in MinimalInput default + 50% flat = 50%): 400 * crit_chance average break.
    let c = crit_break.output().crit_chance;
    assert!(c > 0.0);
    close(
        display_value(crit_break.output(), "ArmourBreakPerHit"),
        400.0 * c,
    );
}
