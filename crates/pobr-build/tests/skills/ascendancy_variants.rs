//! PassiveSkills 1.0.0.2.5. PoB records a choice separately from the allocated parent.
use pobr_build::{Build, DataOrchestratorOptions, SocketGroup, calculate_with_data, parse_build};
use pobr_calc::calc::OutputTable;
use serde_json::{Value, json};

fn build(class: &str, ascendancy: &str, parent: u32, choice: u32, inputs: &str) -> Build {
    parse_build(&format!(
        r#"<PathOfBuilding2>
    <Build level="95" className="{class}" ascendClassName="{ascendancy}" mainSocketGroup="1"/>
    <Tree activeSpec="1"><Spec treeVersion="1_0" nodes="{parent}"><Overrides>
        <VariantOverride nodeId="{parent}" effectId="{choice}"/>
    </Overrides></Spec></Tree>
    <Skills><Skill enabled="true"><Gem level="20" skillId="FireballPlayer"/></Skill></Skills>
    <Config>{inputs}</Config>
    </PathOfBuilding2>"#
    ))
    .unwrap()
}

fn calc(build: &Build) -> OutputTable {
    calculate_with_data(
        build,
        crate::test_data(),
        &DataOrchestratorOptions::against_reference_enemy(),
    )
    .unwrap()
}

#[test]
fn active_spec_identity_restores_implanted_gems_and_keeps_explicit_edits() {
    use pobr_build::api::decode::{
        decode_build_json_with_classes, decode_build_loadout_json_with_classes,
    };
    use pobr_build::api::encode::encode_build_json;
    use pobr_build::{encode_pob_code, import_build_from_code_with_classes};

    let xml = r#"<PathOfBuilding2>
    <Build level="95" className="Mercenary" ascendClassName="Witchhunter" mainSocketGroup="1"/>
    <Tree activeSpec="1">
        <Spec title="First" treeVersion="1_0" nodes="" classInternalId="9" ascendancyInternalId="Mercenary2"/>
        <Spec title="Second" treeVersion="1_0" nodes="60287" classId="9" ascendClassId="3" classInternalId="9" ascendancyInternalId="Mercenary3">
            <Overrides><VariantOverride nodeId="60287" effectId="37397"/></Overrides>
        </Spec>
    </Tree>
    <Skills><Skill enabled="true"><Gem level="20" skillId="FireballPlayer"/></Skill></Skills>
    </PathOfBuilding2>"#;
    let code = encode_pob_code(xml).unwrap();
    let data = crate::test_data();
    let classes = &data.passive_classes;
    let select = |code: &str, tree| -> Value {
        serde_json::from_str(
            &decode_build_loadout_json_with_classes(
                &json!({"code": code, "tree": tree}).to_string(),
                classes,
            )
            .unwrap(),
        )
        .unwrap()
    };
    let first = select(&code, 1);
    let second = select(&code, 2);
    assert_eq!(first["character"]["ascendancy_name"], "Witchhunter");
    assert_eq!(second["character"]["class_name"], "Mercenary");
    assert_eq!(
        second["character"]["ascendancy_name"],
        "Gemling Legionnaire"
    );
    assert_eq!(second["tree"]["variant_overrides"], json!({"60287": 37397}));
    let import = |code| {
        import_build_from_code_with_classes(code, classes)
            .unwrap()
            .build
    };
    let active_code = second["code"].as_str().unwrap();
    let first_build = import(first["code"].as_str().unwrap());
    let second_build = import(active_code);
    let base = calc(&first_build).dps;
    let mut lvl22 = first_build.clone();
    lvl22.socket_groups[0].gem_skills[0].gem_level = 22;
    lvl22.socket_groups[0].active_gem_level = Some(22);
    let expected = calc(&lvl22).dps;
    assert!(expected > base && base > 0.0);
    assert_eq!(calc(&second_build).dps, expected);

    let game = pobr_gamedata::GameData::new(pobr_gamedata::current_data_dir());
    let edited = encode_build_json(
        &json!({
            "base_code": active_code,
            "pob_code": active_code,
            "character": {"level": 95, "class_name": "Ranger", "ascendancy_name": "Deadeye"},
            "tree_version": "1_0",
            "allocated_nodes": [60287],
            "socket_groups": [{"enabled": true, "gems": [{"skill_id": "FireballPlayer", "level": 20}]}],
            "main_socket_group": 0
        }).to_string(),
        || Ok(data),
        || Ok(&game),
        str::to_owned,
    ).unwrap();
    let saved_xml = pobr_build::decode_pob_code(&edited).unwrap();
    assert!(saved_xml.contains(r#"classInternalId="2" ascendancyInternalId="Ranger1""#));
    assert!(!saved_xml.contains(r#"classId="9""#));
    assert!(!saved_xml.contains(r#"ascendClassId="3""#));
    let saved: Value =
        serde_json::from_str(&decode_build_json_with_classes(&edited, classes).unwrap()).unwrap();
    assert_eq!(saved["character"]["class_name"], "Ranger");
    assert_eq!(saved["character"]["ascendancy_name"], "Deadeye");
    assert_eq!(saved["tree"]["variant_overrides"], json!({"60287": 37397}));
    assert_eq!(select(&edited, 1)["character"], first["character"]);
    let standalone = encode_build_json(
        &json!({"character":{"level":50,"class_name":"Ranger","ascendancy_name":""},
            "tree_version":"1_0","allocated_nodes":[]})
        .to_string(),
        || Ok(data),
        || Ok(&game),
        str::to_owned,
    )
    .unwrap();
    let raw = pobr_build::decode_pob_code(&standalone).unwrap();
    assert!(raw.contains(r#"classInternalId="2" ascendancyInternalId="""#));
    let changed = xml.replace(
        r#"classInternalId="9" ascendancyInternalId="Mercenary3""#,
        r#"classInternalId="2" ascendancyInternalId="""#,
    );
    let plain = select(&encode_pob_code(&changed).unwrap(), 2);
    assert_eq!(plain["character"]["class_name"], "Ranger");
    assert_eq!(plain["character"]["ascendancy_name"], "");
}

#[test]
fn implanted_gems_only_increases_skills_requiring_the_selected_attribute() {
    let make = |choice| build("Mercenary", "Gemling Legionnaire", 60287, choice, "");
    let mut baseline = make(37397);
    baseline.tree.variant_overrides.clear();
    let original = calc(&baseline).dps;
    assert!(original > 0.0);
    let mut raised = baseline.clone();
    raised.socket_groups[0].gem_skills[0].gem_level = 22;
    raised.socket_groups[0].active_gem_level = Some(22);
    let expected = calc(&raised).dps;
    assert!(expected > original);
    assert_eq!(calc(&make(37397)).dps, expected);
    for choice in [32952, 63259, 48839] {
        assert_eq!(calc(&make(choice)).dps, original);
    }
    let mut unallocated = make(37397);
    unallocated.tree.allocated_nodes.clear();
    assert_eq!(calc(&unallocated).dps, original);
    let mut other = make(37397);
    other.character.ascendancy_name = "Witchhunter".into();
    assert_eq!(calc(&other).dps, original);
}

#[test]
fn dual_attribute_gems_receive_one_matching_bonus() {
    let run = |effect, level| {
        let mut b = build("Mercenary", "Gemling Legionnaire", 60287, effect, "");
        b.socket_groups[0] = SocketGroup::new().with_active_skill("ExplosiveGrenadePlayer", level);
        b.tree.allocated_nodes.push(b.tree.allocated_nodes[0]);
        calc(&b)
    };
    let base = run(0, 20);
    let raised = run(0, 22);
    assert!(raised.mana_cost > base.mana_cost);
    assert_eq!(run(63259, 20).mana_cost, raised.mana_cost);
    assert_eq!(run(32952, 20).mana_cost, raised.mana_cost);
    assert_eq!(run(37397, 20).mana_cost, base.mana_cost);
}

#[test]
fn crusade_variants_respect_exact_presence_counts_and_surrounded_state() {
    let run = |choice, count, surrounded| {
        calc(&build(
            "Duelist",
            "Knight",
            52121,
            choice,
            &format!(
                r#"<Input name="multiplierNearbyRareOrUniqueEnemies" number="{count}"/>
           <Input name="conditionSurrounded" boolean="{surrounded}"/>"#
            ),
        ))
    };
    let baseline = run(0, 1, false);
    let justice = run(48839, 1, false);
    assert!(justice.dps > baseline.dps * 1.14);
    for count in [0, 2] {
        assert_eq!(run(48839, count, false).dps, baseline.dps);
    }
    assert_eq!(run(996, 1, false).dps, baseline.dps);
    assert_eq!(run(996, 2, true).dps, justice.dps);
    assert!(run(48839, 2, true).total_ehp > baseline.total_ehp);
    assert!(run(996, 1, false).total_ehp > baseline.total_ehp);
}

#[test]
fn projectile_specialisation_applies_to_hits_at_opposite_ends_of_the_ramp() {
    let run = |choice, distance| {
        calc(&build(
            "Ranger",
            "Deadeye",
            42416,
            choice,
            &format!(r#"<Input name="enemyDistance" number="{distance}"/>"#),
        ))
    };
    let base = run(0, 35);
    assert_eq!(run(59542, 35).dps, base.dps);
    assert_eq!(run(41875, 70).dps, base.dps);
    let near = run(41875, 35);
    assert!(near.dps > base.dps * 1.19);
    assert_eq!(near.dps, run(59542, 70).dps);
    assert!(run(59542, 50).dps > base.dps && run(59542, 50).dps < near.dps);
    // At low coverage the larger pre-mitigation hit increases both
    // application chance and magnitude once. No separate DoT multiplier.
    assert!(base.ignite_active_stacks > 0.0 && near.ignite_active_stacks < 1.0);
    assert!((near.ignite_active_stacks / base.ignite_active_stacks - 1.2).abs() < 1e-5);
    assert!((near.ignite_dps / base.ignite_dps - 1.2 * 1.2).abs() < 1e-5);
}

#[test]
fn elusive_shade_guarantees_deflection_only_during_stealth() {
    let run = |choice, stealth| {
        calc(&build(
            "Shadow",
            "Assassin",
            11312,
            choice,
            &format!(r#"<Input name="conditionInStealth" boolean="{stealth}"/>"#),
        ))
    };
    let base = run(176, true);
    let active = run(7897, true);
    assert!(base.deflect_chance < 100.0);
    assert_eq!(run(7897, false).deflect_chance, base.deflect_chance);
    assert_eq!(active.deflect_chance, 100.0);
    assert!(active.total_ehp > base.total_ehp);
}

#[test]
fn restraint_scales_rage_effect_and_abundance_limits_only_full_life_leech() {
    let run = |effect, rage, full| {
        let mut b = build(
            "Duelist",
            "Master at Arms",
            57008,
            effect,
            &format!(
                r#"<Input name="multiplierRage" number="{rage}"/><Input name="conditionFullLife" boolean="{full}"/>"#
            ),
        );
        b.socket_groups[0] = SocketGroup::new().with_active_skill("Melee1HMacePlayer", 20);
        b.config.conditions.insert("CanGainRage".into(), true);
        let weapon = parse_build(
            r#"<PathOfBuilding2><Items activeItemSet="1"><Item id="1">Rarity: RARE
Test Mace
Wooden Club
Implicits: 0
Adds 100 to 200 Physical Damage
Leeches 5.9% of Physical Damage as Life
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items></PathOfBuilding2>"#,
        )
        .unwrap();
        b.items = weapon.items;
        calc(&b)
    };
    let base = run(0, 30, true);
    let reduced = run(60964, 30, true);
    assert_eq!(reduced.rage, 30.0);
    assert!(base.dps > reduced.dps);
    assert_eq!(reduced.dps, run(0, 21, true).dps);
    assert!(base.life_leech_gain_rate > 0.0);
    let ratio = run(14514, 30, true).life_leech_gain_rate / base.life_leech_gain_rate;
    assert!((ratio - 0.2).abs() < 0.0001, "{ratio}");
    assert_eq!(
        run(14514, 30, false).life_leech_gain_rate,
        run(0, 30, false).life_leech_gain_rate
    );
}

#[test]
fn choice_values_come_from_game_data_not_hardcoded_constants() {
    let mut mutated = crate::test_data().clone();

    // Mutate Lead the Crusade (52121 -> 48839) from 15% to 40% more Damage.
    for effect in &mut mutated
        .passive_nodes
        .get_mut(&52121)
        .unwrap()
        .variant_effects
    {
        if effect.effect == 48839 {
            for line in &mut effect.stats {
                *line = line.replace("15% more Damage", "40% more Damage");
            }
        }
    }
    // Mutate Implanted Gems (60287 -> 37397) from +2 to +5 skill levels.
    for effect in &mut mutated
        .passive_nodes
        .get_mut(&60287)
        .unwrap()
        .variant_effects
    {
        if effect.effect == 37397 {
            for line in &mut effect.stats {
                *line = line.replace("+2 to Level", "+5 to Level");
            }
        }
    }
    // Mutate Far Shot (42416 -> 59542) from 20% to 50% at 7 metres.
    for effect in &mut mutated
        .passive_nodes
        .get_mut(&42416)
        .unwrap()
        .variant_effects
    {
        if effect.effect == 59542 {
            for line in &mut effect.stats {
                *line = line.replace("reach 20% after 7 metres", "reach 50% after 7 metres");
            }
        }
    }

    let opts = DataOrchestratorOptions::against_reference_enemy();

    // Crusade of Justice: 40% more Damage instead of 15%.
    let mut base_crusade = build(
        "Duelist",
        "Knight",
        52121,
        48839,
        r#"<Input name="multiplierNearbyRareOrUniqueEnemies" number="1"/>"#,
    );
    let justice_40 = calculate_with_data(&base_crusade, &mutated, &opts)
        .unwrap()
        .dps;
    base_crusade.tree.variant_overrides.clear();
    let baseline_dps = calculate_with_data(&base_crusade, &mutated, &opts)
        .unwrap()
        .dps;
    assert!(
        (justice_40 / baseline_dps - 1.40).abs() < 1e-4,
        "mutated Crusade of Justice should scale by 1.40x, got {}",
        justice_40 / baseline_dps
    );

    // Neurological Implants: +5 levels (L25) instead of +2 (L22).
    let implant = build("Mercenary", "Gemling Legionnaire", 60287, 37397, "");
    let mut lvl25 = implant.clone();
    lvl25.tree.variant_overrides.clear();
    lvl25.socket_groups[0].gem_skills[0].gem_level = 25;
    lvl25.socket_groups[0].active_gem_level = Some(25);
    assert_eq!(
        calculate_with_data(&implant, &mutated, &opts).unwrap().dps,
        calculate_with_data(&lvl25, &mutated, &opts).unwrap().dps
    );

    // Far Shot: 50% more projectile hit damage at 7 m instead of 20%.
    let mut far = build(
        "Ranger",
        "Deadeye",
        42416,
        59542,
        r#"<Input name="enemyDistance" number="70"/>"#,
    );
    let far_50 = calculate_with_data(&far, &mutated, &opts).unwrap().dps;
    far.tree.variant_overrides.clear();
    let far_base = calculate_with_data(&far, &mutated, &opts).unwrap().dps;
    assert!(
        (far_50 / far_base - 1.50).abs() < 1e-4,
        "mutated Far Shot should scale by 1.50x at 7 m, got {}",
        far_50 / far_base
    );
}

#[test]
fn mismatched_allocated_variant_overrides_emit_diagnostics_while_unallocated_stay_silent() {
    use pobr_build::{calculate_with_data_session, diagnose};

    let data = crate::test_data();
    let opts = DataOrchestratorOptions::against_reference_enemy();

    // 1. Unknown effect ID on an allocated choice parent.
    let bad_effect = build("Mercenary", "Gemling Legionnaire", 60287, 999_999, "");
    let session = calculate_with_data_session(&bad_effect, data, &opts).unwrap();
    assert!(
        session
            .unsupported_modifier_texts()
            .iter()
            .any(|msg| msg.contains("VariantOverride(60287=999999)") && msg.contains("not found")),
        "expected diagnostic for unknown effect ID, got {:?}",
        session.unsupported_modifier_texts()
    );
    let diag = diagnose(&bad_effect, data, &opts).unwrap();
    assert!(
        diag.unparsed_lines
            .iter()
            .any(|line| line.contains("VariantOverride(60287=999999)")),
        "expected unparsed diagnostic line, got {:?}",
        diag.unparsed_lines
    );

    // 2. Unknown parent node ID.
    let bad_parent = build("Mercenary", "Gemling Legionnaire", 999_998, 12_345, "");
    let session = calculate_with_data_session(&bad_parent, data, &opts).unwrap();
    assert!(
        session
            .unsupported_modifier_texts()
            .iter()
            .any(|msg| msg.contains("VariantOverride(999998=12345)")
                && msg.contains("unknown passive node")),
        "expected diagnostic for unknown parent node, got {:?}",
        session.unsupported_modifier_texts()
    );

    // 3. Wrong character ascendancy for allocated ascendancy choice parent.
    let wrong_asc = build("Mercenary", "Witchhunter", 60287, 37397, "");
    let session = calculate_with_data_session(&wrong_asc, data, &opts).unwrap();
    assert!(
        session.unsupported_modifier_texts().iter().any(|msg| {
            msg.contains("VariantOverride(60287=37397)")
                && msg.contains("Gemling Legionnaire")
                && msg.contains("Witchhunter")
        }),
        "expected diagnostic for ascendancy mismatch, got {:?}",
        session.unsupported_modifier_texts()
    );

    // 4. Parent node has no variant_effects (simulates non-choice node or legacy data pack).
    let mut legacy_data = data.clone();
    legacy_data
        .passive_nodes
        .get_mut(&60287)
        .unwrap()
        .variant_effects
        .clear();
    let valid_build = build("Mercenary", "Gemling Legionnaire", 60287, 37397, "");
    let session = calculate_with_data_session(&valid_build, &legacy_data, &opts).unwrap();
    assert!(
        session.unsupported_modifier_texts().iter().any(|msg| {
            msg.contains("VariantOverride(60287=37397)") && msg.contains("no variant_effects")
        }),
        "expected diagnostic when node lacks variant_effects, got {:?}",
        session.unsupported_modifier_texts()
    );

    // 5. Unallocated node with a variant_override stays silent (PoB keeps stale overrides on respec).
    let mut unallocated = bad_effect.clone();
    unallocated.tree.allocated_nodes.clear();
    let session = calculate_with_data_session(&unallocated, data, &opts).unwrap();
    assert!(
        !session
            .unsupported_modifier_texts()
            .iter()
            .any(|msg| msg.contains("VariantOverride")),
        "unallocated override must not emit diagnostic, got {:?}",
        session.unsupported_modifier_texts()
    );
}

#[test]
fn threads_of_chaos_choices_work_directly_from_game_data() {
    use pobr_build::calculate_with_data_session;

    let data = crate::test_data();
    // PassiveSkills: parent 3781 (Threads of Chaos, Acolyte of Chayula):
    // - 63530 Weaving Fire (base_chaos_damage_can_ignite -> ChaosCanIgnite)
    // - 48096 Weaving Cold (chaos_damage_can_freeze -> ChaosCanFreeze)
    // - 53592 Weaving Lightning (chaos_damage_can_shock -> ChaosCanShock)
    let opts = DataOrchestratorOptions::against_reference_enemy();
    for (effect, flag) in [
        (63530, "ChaosCanIgnite"),
        (48096, "ChaosCanFreeze"),
        (53592, "ChaosCanShock"),
    ] {
        let b = build("Monk", "Acolyte of Chayula", 3781, effect, "");
        let session = calculate_with_data_session(&b, data, &opts).unwrap();
        assert!(
            session.has_flag(flag),
            "Threads of Chaos choice {effect} should grant {flag} from passive_tree.json variant_effects"
        );
    }
}

#[test]
fn mismatched_variant_override_includes_tree_prefix_and_ledger_node_source() {
    use pobr_build::{diagnose, usage::line_usage};

    let data = crate::test_data();
    let opts = DataOrchestratorOptions::against_reference_enemy();
    let bad = build("Mercenary", "Gemling Legionnaire", 60287, 999_999, "");
    let diag = diagnose(&bad, data, &opts).unwrap();
    assert!(
        diag.unparsed_lines
            .iter()
            .any(|line| line.starts_with("Tree:60287: ")
                && line.contains("VariantOverride(60287=999999)")),
        "expected Tree:60287: prefix, got {:?}",
        diag.unparsed_lines
    );
    let ledger = line_usage(&diag, &bad, data);
    let unparsed = ledger
        .unparsed
        .iter()
        .find(|entry| entry.text.contains("VariantOverride(60287=999999)"))
        .expect("unparsed ledger entry for mismatched variant override");
    assert!(
        unparsed.sources.iter().any(|src| src.kind == "PassiveNode"
            && src.id.as_deref() == Some("60287")
            && src.holder.is_some()),
        "expected resolved PassiveNode source with holder, got {:?}",
        unparsed.sources
    );
}

#[test]
fn optimize_variants_preserves_spec_class_identity_when_tree_socket_changes() {
    use pobr_build::api::analysis::optimize_variants_json;
    use pobr_build::encode_pob_code;
    use pobr_data::catalog::PassiveNodeKind;
    use serde_json::{Value, json};

    let data = crate::test_data();
    let socket = data
        .passive_nodes
        .values()
        .find(|n| n.kind == PassiveNodeKind::JewelSocket && n.ascendancy_id.is_none())
        .expect("jewel socket")
        .skill;
    // `<Build>` intentionally omits className/ascendClassName while `<Spec>`
    // supplies classInternalId="9" (Mercenary) and ascendancyInternalId="Mercenary3"
    // (Gemling Legionnaire), so losing `passive_classes` during socket-change
    // reparse would drop both class attributes and ascendancy choice matching.
    let xml = format!(
        r#"<PathOfBuilding2>
<Build level="80"/>
<Tree activeSpec="1">
  <Spec treeVersion="1_0" nodes="60287" classInternalId="9" ascendancyInternalId="Mercenary3">
    <Overrides><VariantOverride nodeId="60287" effectId="37397"/></Overrides>
  </Spec>
</Tree>
<Skills activeSkillSet="1"><SkillSet id="1">
  <Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill>
</SkillSet></Skills>
<Items activeItemSet="1"><ItemSet id="1"/></Items>
</PathOfBuilding2>"#
    );
    let code = encode_pob_code(&xml).unwrap();
    let req = json!({
        "request": {
            "pob_code": code,
            "breakdowns": []
        },
        "stats": ["TotalDPS", "Str", "Dex"],
        "variants": [
            {"label": "add_socket", "allocate_nodes": [socket]}
        ]
    });
    let raw = optimize_variants_json(&req.to_string(), || Ok(data), str::to_owned).unwrap();
    let out: Value = serde_json::from_str(&raw).unwrap();
    let baseline = &out["baseline"];
    let variant = &out["variants"][0]["stats"];
    // Adding an empty jewel socket must preserve the Mercenary / Gemling Legionnaire
    // identity resolved from Spec's classInternalId / ascendancyInternalId (so
    // Str/Dex and Implanted Gems' +1 Intelligence skill level stay intact).
    assert!(
        baseline["Str"].as_f64().unwrap() > 0.0,
        "baseline should resolve Mercenary class attributes: {out}"
    );
    assert!(
        out["variants"][0]["unsupported"]
            .as_array()
            .unwrap()
            .is_empty(),
        "socket-changing variant must keep Spec ascendancyInternalId without VariantOverride mismatch: {out}"
    );
    assert_eq!(
        variant["Str"], baseline["Str"],
        "socket-changing variant must keep Spec classInternalId: {out}"
    );
    assert_eq!(
        variant["TotalDPS"], baseline["TotalDPS"],
        "socket-changing variant must keep Implanted Gems DPS bonus: {out}"
    );
}
