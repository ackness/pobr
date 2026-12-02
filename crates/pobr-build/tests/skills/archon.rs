//! Archon shared bonuses are opt-in via config.
use pobr_build::display_value;
use pobr_build::{DataOrchestratorOptions, calculate_with_data_session, parse_build};

#[test]
fn archon_config_applies_shared_bonuses() {
    let data = crate::test_data();
    let base_build = parse_build(
        r#"<PathOfBuilding2>
<Build level="80" className="Witch"/>
<Config><Input name="conditionAffectedByArchon" boolean="false"/></Config>
</PathOfBuilding2>"#,
    )
    .unwrap();
    let plain =
        calculate_with_data_session(&base_build, &data, &DataOrchestratorOptions::default())
            .unwrap();
    let options = DataOrchestratorOptions {
        extra_modifier_texts: [
            "Archon Buffs also grant 10% increased Movement Speed",
            "Archon Buffs also grant +20% to all Elemental Resistances",
            "10% increased effect of Archon Buffs on you",
            "30% increased Archon Buff duration",
            "Archon recovery period expires 10% faster",
        ]
        .into_iter()
        .map(str::to_string)
        .collect(),
        ..Default::default()
    };
    for active in [false, true] {
        let build = parse_build(&format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Witch"/>
<Config><Input name="conditionAffectedByArchon" boolean="{active}"/></Config>
</PathOfBuilding2>"#
        ))
        .unwrap();
        let game = calculate_with_data_session(&build, &data, &options).unwrap();
        assert!(game.unsupported_modifier_texts().is_empty());
        let expected_movement = if active { 1.11 } else { 1.0 };
        assert!(
            (display_value(game.output(), "EffectiveMovementSpeedMod") - expected_movement).abs()
                < 1e-9
        );
        assert_eq!(display_value(game.output(), "ArchonDuration"), 13.0);
        for stat in ["FireResist", "ColdResist", "LightningResist"] {
            let bonus = display_value(game.output(), stat) - display_value(plain.output(), stat);
            assert_eq!(bonus, if active { 22.0 } else { 0.0 });
        }
    }
}
