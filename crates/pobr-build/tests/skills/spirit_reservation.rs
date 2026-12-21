//! Spirit reservation aggregation for persistent-reservation effects
//! (`OutputTable::spirit_reserved`).
//!
//! Matches PoB2's `CalcDefence.lua:192-249` Reservation section (Spirit subset):
//! `reserved = max(round(flat_total × floor4(Π(1 + reservation_multiplier/100))), 0)`,
//! where flat/multiplier include contributions from same-group supports
//! (`CalcActiveSkill.lua:692-700` / `:754-756`). This test only exercises the
//! skill-side aggregation — the `Reserved`/`ReservationEfficiency` mod family
//! and the Spirit pool's own value/unreserved amount belong elsewhere;
//! over-reservation is only reported, never blocked.

use pobr_build::{
    Build, BuildData, CharacterIdentity, DataOrchestratorOptions, SocketGroup, calculate_with_data,
};
use pobr_data::catalog::{GrantedEffectDef, SkillLevelDef};
use serde_json::json;

use crate::test_data as repo_data;

/// Builds a synthetic [`BuildData`]: a persistent-reservation aura (Spirit 60,
/// optionally with its own reservation multiplier) plus a support (optionally
/// with a spirit flat / reservation multiplier). Built through serde to avoid
/// coupling to schema fields added by parallel tracks (serde default absorbs
/// new fields).
fn synthetic_data(
    aura_reservation_multiplier: Option<f64>,
    support_spirit_flat: Option<f64>,
    support_reservation_multiplier: Option<f64>,
) -> BuildData {
    let mut data = crate::empty_data_with_monster_scaling();
    let aura: GrantedEffectDef = serde_json::from_value(json!({
        "id": "TestAura",
        "is_support": false,
        "active_skill": "test_aura",
        "cast_time": null,
        "skill_types": ["HasReservation", "Buff", "Persistent", "Aura"],
    }))
    .unwrap();
    let support: GrantedEffectDef = serde_json::from_value(json!({
        "id": "TestSupport",
        "is_support": true,
        "active_skill": null,
        "cast_time": null,
    }))
    .unwrap();
    let aura_row: SkillLevelDef = serde_json::from_value(json!({
        "level": 1,
        "spirit_reservation_flat": 60.0,
        "reservation_multiplier": aura_reservation_multiplier,
    }))
    .unwrap();
    let support_row: SkillLevelDef = serde_json::from_value(json!({
        "level": 1,
        "spirit_reservation_flat": support_spirit_flat,
        "reservation_multiplier": support_reservation_multiplier,
    }))
    .unwrap();
    data.granted_effects.insert("TestAura".into(), aura);
    data.granted_effects.insert("TestSupport".into(), support);
    data.granted_effect_levels
        .insert("TestAura".into(), vec![aura_row]);
    data.granted_effect_levels
        .insert("TestSupport".into(), vec![support_row]);
    data
}

fn build_with_group(group: SocketGroup) -> Build {
    Build::new()
        .with_character(CharacterIdentity {
            level: 80,
            class_name: "Witch".into(),
            ascendancy_name: String::new(),
        })
        .add_socket_group(group)
}

fn calc(build: &Build, data: &BuildData) -> f64 {
    let opts = DataOrchestratorOptions::default();
    calculate_with_data(build, data, &opts)
        .expect("calc")
        .spirit_reserved
}

/// Real data: Alchemist's Boon (HasReservation, spiritReservationFlat 30, no
/// multiplier) -> spirit_reserved = 30.
#[test]
fn real_aura_reserves_flat_spirit() {
    let data = repo_data();
    let build = build_with_group(SocketGroup::new().with_gem_skill("AlchemistsBoonPlayer", 1));
    assert_eq!(calc(&build, &data), 30.0);
}

/// A non-reservation skill (an ordinary active skill) produces no Spirit reservation.
#[test]
fn non_reserving_skill_reserves_nothing() {
    let data = repo_data();
    let build = build_with_group(SocketGroup::new().with_gem_skill("FireballPlayer", 20));
    assert_eq!(calc(&build, &data), 0.0);
}

/// Bare flat: 60 × 1.0 = 60.
#[test]
fn flat_only_reservation() {
    let data = synthetic_data(None, None, None);
    let build = build_with_group(SocketGroup::new().with_gem_skill("TestAura", 1));
    assert_eq!(calc(&build, &data), 60.0);
}

/// The game rows give Eternal Rage 100 Spirit and Blasphemy 60 per curse;
/// Blasphemy's 20 quality grants 10% efficiency, rounding 60 / 1.1 to 55.
/// PoBR reports all 155 requested Spirit even with only 100 available, keeping
/// the deficit visible instead of disabling skills or capping the total.
#[test]
fn over_reservation_reports_the_skill_total_and_negative_remainder() {
    let data = repo_data();
    let build = build_with_group(SocketGroup::new().with_gem_skill("EternalRagePlayer", 20))
        .add_socket_group(
            SocketGroup::new()
                .with_gem_skill_quality("BlasphemyPlayer", 20, 20)
                .with_gem_skill("TemporalChainsPlayer", 20),
        );
    let opts = DataOrchestratorOptions {
        extra_modifier_texts: vec!["+100 to Spirit".into()],
        ..Default::default()
    };
    let output = calculate_with_data(&build, &data, &opts).expect("calc");
    assert_eq!(output.spirit, 100.0);
    assert_eq!(output.spirit_reserved, 155.0);
    assert_eq!(output.spirit_unreserved, -55.0);
}

/// Own negative reservation multiplier (e.g. -50): 60 × 0.5 = 30.
#[test]
fn own_negative_reservation_multiplier_halves() {
    let data = synthetic_data(Some(-50.0), None, None);
    let build = build_with_group(SocketGroup::new().with_gem_skill("TestAura", 1));
    assert_eq!(calc(&build, &data), 30.0);
}

/// Same-group support positive multiplier +20% (PoB2 `ReservationMultiplier`
/// MORE): 60 × 1.2 = 72; support spirit flat (ExtraSpirit) +10 folded into
/// base: (60+10) × 1.2 = 84.
#[test]
fn support_multiplier_and_flat_apply() {
    let data = synthetic_data(None, None, Some(20.0));
    let build = build_with_group(
        SocketGroup::new()
            .with_gem_skill("TestAura", 1)
            .with_gem_skill("TestSupport", 1),
    );
    assert_eq!(calc(&build, &data), 72.0);

    let data = synthetic_data(None, Some(10.0), Some(20.0));
    let build = build_with_group(
        SocketGroup::new()
            .with_gem_skill("TestAura", 1)
            .with_gem_skill("TestSupport", 1),
    );
    assert_eq!(calc(&build, &data), 84.0);
}

/// Multiplier stacking + truncation to 4 decimal places + round: own -50% ×
/// support +33% -> floor4(0.5 × 1.33) = 0.665 -> round(60 × 0.665) = round(39.9) = 40.
#[test]
fn multiplier_product_truncates_to_four_decimals_then_rounds() {
    let data = synthetic_data(Some(-50.0), None, Some(33.0));
    let build = build_with_group(
        SocketGroup::new()
            .with_gem_skill("TestAura", 1)
            .with_gem_skill("TestSupport", 1),
    );
    assert_eq!(calc(&build, &data), 40.0);
}

/// -100% reservation multiplier (e.g. Impurity-style zero reservation) -> reservation of 0.
#[test]
fn full_negative_multiplier_zeroes_reservation() {
    let data = synthetic_data(Some(-100.0), None, None);
    let build = build_with_group(SocketGroup::new().with_gem_skill("TestAura", 1));
    assert_eq!(calc(&build, &data), 0.0);
}

/// The same effect appearing in multiple groups is deduplicated by id (counted once); disabled groups don't participate.
#[test]
fn dedupes_across_groups_and_skips_disabled() {
    let data = synthetic_data(None, None, None);
    let build = build_with_group(SocketGroup::new().with_gem_skill("TestAura", 1))
        .add_socket_group(SocketGroup::new().with_gem_skill("TestAura", 1));
    assert_eq!(
        calc(&build, &data),
        60.0,
        "duplicate groups are deduplicated"
    );

    let mut disabled = SocketGroup::new().with_gem_skill("TestAura", 1);
    disabled.enabled = false;
    let build = Build::new()
        .with_character(CharacterIdentity {
            level: 80,
            class_name: "Witch".into(),
            ascendancy_name: String::new(),
        })
        .add_socket_group(disabled);
    assert_eq!(calc(&build, &data), 0.0, "a disabled group doesn't reserve");
}

/// Cast on Block has no base reservation; Direstrike II adds 40 and Herbalism
/// II adds 30 with its shield's weapon set. Blink's 60 Spirit persists in both
/// sets (`display_skill_reserves_in_all_weapon_sets`).
#[test]
fn reservation_follows_the_skills_weapon_set_unless_the_game_says_all_sets() {
    let data = repo_data();
    let mut block = SocketGroup::new()
        .with_gem_skill("MetaCastOnBlockPlayer", 18)
        .with_gem_skill("SupportDirestrikePlayerTwo", 1)
        .with_gem_skill("SupportHerbalismPlayerTwo", 1);
    block.weapon_set = Some(2);
    let mut blink = SocketGroup::new().with_gem_skill("BlinkReservationPlayer", 20);
    blink.weapon_set = Some(2);
    let mut build = build_with_group(block.clone()).add_socket_group(blink);
    assert_eq!(calc(&build, &data), 60.0, "only Blink reserves in set 1");
    build.weapon_set = pobr_build::WeaponSet::Second;
    assert_eq!(calc(&build, &data), 130.0, "both skills reserve in set 2");

    // An earlier inactive copy must not consume the effect's deduplication key.
    build.weapon_set = pobr_build::WeaponSet::First;
    block.weapon_set = Some(1);
    build = build.add_socket_group(block);
    assert_eq!(calc(&build, &data), 130.0);
}

/// Blasphemy per-curse reservation (vendor CalcDefence.lua:229-239): the
/// `IsBlasphemy` effect adds `blasphemy_base_spirit_reservation_per_socketed_curse`
/// (constant stat 60) once per same-group AppliesCurse active skill,
/// **folded into baseFlat first**, then scaled and rounded once as a whole
/// (:236-238). Quality efficiency (q20 Blasphemy = 20×0.5 = 10%) divides the
/// total: round(120/1.1) = 109 (not the old per-instance
/// round(60/1.1)=55×2=110; the essence-drain oracle pin uses the same
/// convention, 164).
#[test]
fn blasphemy_reserves_per_socketed_curse_with_quality_efficiency() {
    let data = repo_data();
    // q20 Blasphemy + 2 curses -> round(120/1.1) = 109 (curses themselves reserve 0).
    let build = build_with_group(
        SocketGroup::new()
            .with_gem_skill_quality("BlasphemyPlayer", 19, 20)
            .with_gem_skill("TemporalChainsPlayer", 19)
            .with_gem_skill("EnfeeblePlayer", 19),
    );
    assert_eq!(calc(&build, &data), 109.0);

    // q0 Blasphemy + 1 curse -> 60 (no efficiency scaling).
    let build = build_with_group(
        SocketGroup::new()
            .with_gem_skill("BlasphemyPlayer", 19)
            .with_gem_skill("TemporalChainsPlayer", 19),
    );
    assert_eq!(calc(&build, &data), 60.0);

    // Bare Blasphemy with no curse -> 0 (no per-curse instances, own flat is empty).
    let build = build_with_group(SocketGroup::new().with_gem_skill("BlasphemyPlayer", 19));
    assert_eq!(calc(&build, &data), 0.0);
}

/// Gem quality reservation efficiency also applies to ordinary reservation
/// skills (vendor :251 computes efficiency per-skill via skillCfg; the data
/// source here is the `base_reservation_efficiency_+%` slope in
/// overlay/gem_quality_stats.json). Herald of Thunder q20 = 20×0.5 = 10% ->
/// round(30/1.1) = 27.
#[test]
fn gem_quality_reservation_efficiency_scales_flat() {
    let data = repo_data();
    // Self-verifying data precondition: only assert scaling if HeraldOfThunderPlayer actually has a quality efficiency slope.
    let has_quality_eff = data
        .gem_quality_stats
        .get("HeraldOfThunderPlayer")
        .is_some_and(|rows| {
            rows.iter()
                .any(|q| q.stat == "base_reservation_efficiency_+%")
        });
    let build =
        build_with_group(SocketGroup::new().with_gem_skill_quality("HeraldOfThunderPlayer", 1, 20));
    if has_quality_eff {
        assert_eq!(calc(&build, &data), 27.0);
    } else {
        assert_eq!(calc(&build, &data), 30.0);
    }
}

#[test]
fn reservation_reads_extra_modifiers_after_all_sources_are_injected() {
    let data = repo_data();
    let build = build_with_group(SocketGroup::new().with_gem_skill("AlchemistsBoonPlayer", 1));
    let opts = DataOrchestratorOptions {
        extra_modifier_texts: vec!["100% increased Spirit Reservation Efficiency".into()],
        ..Default::default()
    };
    assert_eq!(calc(&build, &data), 30.0);
    let session = pobr_build::calculate_with_data_session(&build, &data, &opts).unwrap();
    assert!(session.unsupported_modifier_texts().is_empty());
    assert_eq!(session.output().spirit_reserved, 15.0);
}

/// Skeletal Warriors reserve for each minion (`MultipleReservation`) and keep
/// two (`skill_desired_initial_amount` = 2), and "First {0} minions summoned
/// have no base spirit reservation" (`first_X_minions_have_0_base_spirit_reservation`
/// = 2) exempts both: the gem's 20 Spirit at level 20 is never reserved.
#[test]
fn the_first_two_skeletal_warriors_reserve_no_spirit() {
    let data = repo_data();
    let build =
        build_with_group(SocketGroup::new().with_gem_skill("SummonSkeletalWarriorsPlayer", 20));
    assert_eq!(calc(&build, &data), 0.0);
}

/// Skeletal Clerics reserve for each minion too, keep one and exempt none:
/// the gem's 20 Spirit at level 20.
#[test]
fn a_minion_skill_without_exempt_minions_reserves_for_its_minion() {
    let data = repo_data();
    let build =
        build_with_group(SocketGroup::new().with_gem_skill("SummonSkeletalClericsPlayer", 20));
    assert_eq!(calc(&build, &data), 20.0);
}

#[test]
fn atziris_communion_scales_life_reservation_efficiency_once() {
    let data = repo_data();
    let build = build_with_group(
        SocketGroup::new()
            .with_gem_skill("AlchemistsBoonPlayer", 1)
            .with_gem_skill("SupportAtzirisCommunionPlayer", 1),
    );
    let plain = calculate_with_data(&build, &data, &DataOrchestratorOptions::default()).unwrap();
    let with_eff = calculate_with_data(
        &build,
        &data,
        &DataOrchestratorOptions {
            extra_modifier_texts: vec!["100% increased Reservation Efficiency".into()],
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(plain.spirit_reserved, 0.0);
    // Alchemist's Boon = 30 Spirit * 66% = 19.80% Life at baseline; with +100% Reservation Efficiency,
    // efficiency divides only once (19.80 / 2 = 9.90%), not twice (4.95%).
    assert!((plain.life_reserved - (plain.life * 0.198).round()).abs() <= 1.0);
    assert!((with_eff.life_reserved - (with_eff.life * 0.099).round()).abs() <= 1.0);
    assert!(
        (with_eff.life_reserved / plain.life_reserved - 0.5).abs() < 0.03,
        "reserved life should halve once with 100% reservation efficiency: plain={} with_eff={}",
        plain.life_reserved,
        with_eff.life_reserved
    );
}

#[test]
fn multiple_reservation_scales_spirit_by_gem_and_group_count() {
    let data = repo_data();

    // Skeletal Snipers lv20: 30 Spirit each; count=10 -> 300, count=0 -> 0.
    let mut snipers = SocketGroup::new().with_gem_skill("SummonSkeletalSnipersPlayer", 20);
    assert_eq!(calc(&build_with_group(snipers.clone()), &data), 30.0);
    snipers.gem_skills[0].count = Some(10.0);
    assert_eq!(calc(&build_with_group(snipers.clone()), &data), 300.0);

    // Per-minion rounding under +10% efficiency: round(30 / 1.1) * 10 = 270.
    let eff_opts = DataOrchestratorOptions {
        extra_modifier_texts: vec!["10% increased Spirit Reservation Efficiency".into()],
        ..Default::default()
    };
    let eff_out =
        calculate_with_data(&build_with_group(snipers.clone()), &data, &eff_opts).expect("calc");
    assert_eq!(eff_out.spirit_reserved, 270.0);

    // group_count overrides gem.count; non-finite group_count falls back to gem.count.
    let mut overridden = snipers.clone();
    overridden.gem_skills[0].count = Some(2.0);
    overridden.group_count = Some(6.0);
    assert_eq!(calc(&build_with_group(overridden), &data), 180.0);
    let mut nan_group_count = snipers.clone();
    nan_group_count.gem_skills[0].count = Some(5.0);
    nan_group_count.group_count = Some(f64::NAN);
    assert_eq!(calc(&build_with_group(nan_group_count), &data), 150.0);

    // count=0 reserves nothing.
    snipers.gem_skills[0].count = Some(0.0);
    assert_eq!(calc(&build_with_group(snipers.clone()), &data), 0.0);

    // Multiple groups of the same MultipleReservation skill each reserve for
    // their own paid instances, regardless of order or leading zero-count group.
    let mut snipers_five = SocketGroup::new().with_gem_skill("SummonSkeletalSnipersPlayer", 20);
    snipers_five.gem_skills[0].count = Some(5.0);
    let mut snipers_two = SocketGroup::new().with_gem_skill("SummonSkeletalSnipersPlayer", 20);
    snipers_two.gem_skills[0].count = Some(2.0);
    assert_eq!(
        calc(
            &build_with_group(snipers.clone()).add_socket_group(snipers_five.clone()),
            &data,
        ),
        150.0
    );
    assert_eq!(
        calc(
            &build_with_group(snipers_five.clone()).add_socket_group(snipers),
            &data,
        ),
        150.0
    );
    assert_eq!(
        calc(
            &build_with_group(snipers_two).add_socket_group(snipers_five),
            &data,
        ),
        210.0
    );

    // Skeletal Warriors lv20: first 2 free, 20 Spirit each beyond 2.
    let mut warriors = SocketGroup::new().with_gem_skill("SummonSkeletalWarriorsPlayer", 20);
    warriors.gem_skills[0].count = Some(2.0);
    assert_eq!(calc(&build_with_group(warriors.clone()), &data), 0.0);
    warriors.gem_skills[0].count = Some(5.0);
    assert_eq!(calc(&build_with_group(warriors), &data), 60.0);

    // Rattling Sceptre's free lv20 Warriors (2 free -> 0 Spirit) must not hide
    // a separate lv19 Warriors gem reserving for 5 minions (3 paid * 20 = 60 Spirit).
    let sceptre_xml = |gem_first: bool| {
        let granted = r#"<Skill enabled="true" source="Item:1:Test Sceptre, Rattling Sceptre" slot="Weapon 1"><Gem skillId="SummonSkeletalWarriorsPlayer" level="20" quality="0" enabled="true"/></Skill>"#;
        let separate = r#"<Skill enabled="true"><Gem skillId="SummonSkeletalWarriorsPlayer" level="19" quality="0" count="5" enabled="true"/></Skill>"#;
        let skills = if gem_first {
            format!("{separate}{granted}")
        } else {
            format!("{granted}{separate}")
        };
        format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Witch" ascendClassName="None"/>
<Skills defaultGemLevel="20" activeSkillSet="1"><SkillSet id="1">{skills}</SkillSet></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: RARE
Test Sceptre
Rattling Sceptre
Implicits: 1
Grants Skill: Level 20 Skeletal Warrior Minion
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
</PathOfBuilding2>"#
        )
    };
    for gem_first in [false, true] {
        let build = pobr_build::parse_build(&sceptre_xml(gem_first)).expect("parse sceptre build");
        assert_eq!(calc(&build, &data), 60.0, "gem_first={gem_first}");
    }

    // Spectre (Porcupine Crab = 38 Spirit each): count=4 -> 152.
    let mut spectre = SocketGroup::new().with_gem_skill("SummonSpectrePlayer", 20);
    spectre.gem_skills[0].minion = Some("Metadata/Monsters/QuillCrab/QuillCrab".into());
    spectre.gem_skills[0].count = Some(4.0);
    assert_eq!(calc(&build_with_group(spectre), &data), 152.0);

    // Ordinary non-MultipleReservation aura still reserves once when count > 1.
    let mut aura = SocketGroup::new().with_gem_skill("AlchemistsBoonPlayer", 1);
    aura.gem_skills[0].count = Some(5.0);
    assert_eq!(calc(&build_with_group(aura), &data), 30.0);
}

#[test]
fn multiple_reservation_counts_each_gem_in_one_group() {
    const SNIPERS: &str = "SummonSkeletalSnipersPlayer";
    const SPECTRE: &str = "SummonSpectrePlayer";
    const CRAB: &str = "Metadata/Monsters/QuillCrab/QuillCrab";
    const QUADRILLA: &str = "Metadata/Monsters/Quadrilla/Quadrilla";
    let data = repo_data();
    for (skill, minions, counts, expected) in [
        (SNIPERS, [None, None], [2.0, 5.0], 210.0),
        (SNIPERS, [None, None], [5.0, 2.0], 210.0),
        (SPECTRE, [Some(CRAB), Some(CRAB)], [2.0, 3.0], 190.0),
        (SPECTRE, [Some(QUADRILLA), Some(CRAB)], [2.0, 3.0], 282.0),
    ] {
        let mut group = SocketGroup::new()
            .with_gem_skill(skill, 20)
            .with_gem_skill(skill, 20);
        for (i, gem) in group.gem_skills.iter_mut().enumerate() {
            gem.count = Some(counts[i]);
            gem.minion = minions[i].map(str::to_owned);
        }
        assert_eq!(
            calc(&build_with_group(group), &data),
            expected,
            "{skill} {minions:?} {counts:?}"
        );
    }
}

#[test]
fn fractional_minion_counts_preserve_the_full_reservation_and_deficit() {
    let data = repo_data();
    let opts = DataOrchestratorOptions {
        extra_modifier_texts: vec!["+100 to Spirit".into()],
        ..Default::default()
    };
    for (skill, count, support, expected) in [
        ("SummonSkeletalArsonistsPlayer", 2.5, None, 97.5),
        ("SummonSkeletalSnipersPlayer", 3.35, None, 100.5),
        (
            "SummonSkeletalSnipersPlayer",
            2.8,
            Some("SupportAmbushPlayer"),
            100.8,
        ),
    ] {
        let mut group = SocketGroup::new().with_gem_skill(skill, 20);
        group.gem_skills[0].count = Some(count);
        if let Some(id) = support {
            group = group.with_gem_skill(id, 1);
        }
        let output = calculate_with_data(&build_with_group(group), &data, &opts).expect("calc");
        assert_eq!(output.spirit, 100.0);
        assert_eq!(output.spirit_reserved, expected, "{skill} × {count}");
        assert_eq!(output.spirit_unreserved, 100.0 - expected);
    }
}
