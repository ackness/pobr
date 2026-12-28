//! Regression tests for PoB2 import isolation, passive attachments, skill level bounds,
//! clipboard crit scaling, and PoE2 defence Keystones (CI / EB / IR / MoM).

pub mod common;
use MetricId::*;
use common::{
    approx, approx_eps, assert_complete, assert_reason, assert_rejected, assert_rejected_stat,
    assert_values, complete_metrics, eval_build, eval_pack, item_pkt, level_20, main_hand,
    nonlocal_pkt, passive_build, passive_pkt, physical, skill_pkt, spell,
};
use std::sync::Arc;

use pobr_core::{
    BuildDocument, BuildPatch, BuildSpec, ClipboardDecoder, ConditionKey, EvalReport, GamePack,
    ImportedBuild, MetricId, ScenarioInput, ScenarioVar, Session, SlotKind, SourceDomain,
    SourceInstanceId, SourcePacket, export_build_code, import_build_code,
};

fn encode_pob_xml(xml: &str) -> String {
    pobr_core::build_export::encode_pob_xml(xml).unwrap()
}

#[track_caller]
fn import_xml(xml: &str, pack: &GamePack, decoder: &ClipboardDecoder) -> ImportedBuild {
    import_build_code(&encode_pob_xml(xml), Some(pack), Some(decoder)).unwrap()
}

#[track_caller]
fn import_without_pack(xml: &str) -> ImportedBuild {
    import_build_code(&encode_pob_xml(xml), None, None).unwrap()
}

#[track_caller]
fn round_trip(
    code: &str,
    pack: &GamePack,
    decoder: &ClipboardDecoder,
) -> (BuildSpec, ImportedBuild) {
    let import = |code: &str| import_build_code(code, Some(pack), Some(decoder)).unwrap();
    let input = import(code);
    let build = input.build;
    let document = BuildDocument {
        build: build.clone(),
        meta: input.meta.unwrap(),
    };
    let exported = export_build_code(document, pack, None, decoder).unwrap();
    (build, import(&exported))
}

fn has_import_issue(build: &BuildSpec, reason: &str) -> bool {
    build.import_unsupported.iter().any(|u| u.reason == reason)
}

#[track_caller]
fn assert_no_unsupported_stat(report: &EvalReport, stat_id: &str) {
    let unsupported = &report.coverage_gate.unsupported;
    assert!(
        !unsupported.iter().any(|u| u.stat_id == stat_id),
        "{unsupported:?}"
    );
}

fn load_pack() -> Option<(Arc<GamePack>, Arc<ClipboardDecoder>)> {
    static DECODER: std::sync::OnceLock<Arc<ClipboardDecoder>> = std::sync::OnceLock::new();
    let pack = common::load_pack()?;
    let decoder = DECODER.get_or_init(|| Arc::new(ClipboardDecoder::from_pack(&pack)));
    Some((pack, decoder.clone()))
}

fn skill_at_20(id: &str) -> BuildSpec {
    BuildSpec {
        skill_level: Some(level_20(id)),
        ..Default::default()
    }
}

fn lightning_bolt<const N: usize>(buffs: [&str; N]) -> BuildSpec {
    BuildSpec {
        active_buffs: buffs.map(level_20).into(),
        ..skill_at_20("LightningBoltPlayer")
    }
}

fn buff_links(links: &[(&str, &str)]) -> Vec<(String, String)> {
    links
        .iter()
        .map(|&(buff, support)| (buff.into(), support.into()))
        .collect()
}

#[track_caller]
fn assert_buff_stats(report: &EvalReport, expected: &[(&str, &str, f64)]) {
    for &(skill, key, value) in expected {
        approx(report.buff_stats[skill][key], value);
    }
}

fn add_stat(build: &mut BuildSpec, id: &str, stat: &str, value: f64) {
    build.packets.push(passive_pkt(id, &[(stat, value)]));
}

fn link_main_support(build: &mut BuildSpec, support: &str) {
    build.linked_supports.push(support.into());
}

fn set_var(build: &mut BuildSpec, var: ScenarioVar, value: f64) {
    build.scenario.vars.insert(var, value);
}

fn activate(build: &mut BuildSpec, condition: ConditionKey) {
    build.scenario.conditions.insert(condition);
}

fn enable_condition(condition: ConditionKey) -> BuildPatch {
    BuildPatch::SetCondition {
        condition,
        active: true,
    }
}

fn stat_sources<'a>(
    build: &'a BuildSpec,
    stat: &str,
) -> impl Iterator<Item = (&'a SourceInstanceId, f64)> {
    build.packets.iter().flat_map(move |packet| {
        packet
            .slots
            .iter()
            .filter(move |s| s.stat_id == stat)
            .map(|s| (&packet.instance_id, s.value))
    })
}

#[track_caller]
fn assert_item_stat(build: &BuildSpec, id: u8, stat: &str, expected: f64) {
    let prefix = format!("import_item_{id}_");
    let total = stat_sources(build, stat)
        .filter_map(|(source, value)| source.0.starts_with(&prefix).then_some(value))
        .sum();
    approx(total, expected);
}

#[test]
fn keystones_ci_eb_ir_mom_and_zero_flag_semantics() {
    let mut hit = BuildSpec {
        base_life: 500.0,
        ..Default::default()
    };
    // Flag value 0 must NOT activate Chaos Inoculation.
    let ci_zero = BuildSpec {
        packets: vec![passive_pkt("z", &[("keystone_chaos_inoculation", 0.0)])],
        ..hit.clone()
    };
    let r0 = eval_build(ci_zero, &[MaxLife]);
    approx(r0.metrics[&MaxLife], 500.0);

    // CI active: MaxLife = 1, ChaosRes = 100, chaos hit deals 0 ES/life loss.
    hit.scenario.incoming_chaos_hit = 100.0;
    let ci = BuildSpec {
        base_es: 200.0,
        packets: vec![passive_pkt("ci", &[("keystone_chaos_inoculation", 1.0)])],
        ..hit.clone()
    };
    let r_ci = eval_build(ci, &[MaxLife, ChaosRes, ChaosEsAbsorbed, ChaosLifeTaken]);
    approx(r_ci.metrics[&MaxLife], 1.0);
    approx(r_ci.metrics[&ChaosRes], 100.0);
    approx(r_ci.metrics[&ChaosEsAbsorbed], 0.0);
    approx(r_ci.metrics[&ChaosLifeTaken], 0.0);

    // EB includes flat ES mods; IR includes flat Evasion mods; MoM halves mana regen and absorbs hit.
    let conv = BuildSpec {
        base_mana: 300.0,
        base_es: 100.0,
        base_evasion: 100.0,
        packets: vec![passive_pkt(
            "ks",
            &[
                ("keystone_eldritch_battery", 1.0),
                ("base_maximum_energy_shield", 60.0),
                ("keystone_iron_reflexes", 1.0),
                ("base_evasion_rating", 60.0),
                ("keystone_mana_shield", 1.0),
            ],
        )],
        ..hit
    };
    let rc = eval_build(
        conv,
        &[MaxEs, MaxMana, Armour, Evasion, ManaRegen, ChaosLifeTaken],
    );
    approx(rc.metrics[&MaxEs], 0.0);
    approx(rc.metrics[&MaxMana], 460.0);
    approx(rc.metrics[&Armour], 160.0);
    approx(rc.metrics[&Evasion], 0.0);
    // MoM: 460 * 0.04 * 0.5 = 9.2
    approx(rc.metrics[&ManaRegen], 9.2);
    approx(rc.metrics[&ChaosLifeTaken], 0.0);
}

#[test]
fn import_respects_active_sets_no_double_implicit_and_unequip_unallocate_cleanup() {
    let Some((pack, dec)) = load_pack() else {
        return;
    };
    let id = "Metadata/Items/Weapons/TwoHandWeapons/TwoHandSwords/FourTwoHandSwordVerisium3c";
    let import = |key| {
        let header = format!("Base Type Id: {key}");
        let roll = item_roll(
            "UNIQUE",
            &["Test", "Runemastered Vampiric Longsword", &header],
            &[],
        );
        let gear = equipped_item("Weapon 1", &roll);
        import_xml(&build_xml(90, "Warrior", &[&gear]), &pack, &dec).build
    };
    assert_eq!(
        import(id).equipped_bases,
        [(SlotKind::WeaponMain, id.into())]
    );
    assert!(has_import_issue(&import("unknown"), "unknown_base_item"));
    // Only set 2 is active. Set 1 supplies both a stronger ring and a quest reward.
    let xml = r#"<PathOfBuilding2>
      <Build level="1" className="Witch" mainSocketGroup="1"/>
      <Tree activeSpec="1">
        <Spec nodes="1433">
          <Sockets/>
          <Overrides><AttributeOverride strNodes="1433" dexNodes="" intNodes=""/></Overrides>
        </Spec>
      </Tree>
      <Items activeItemSet="2" weaponSet="1">
        <Item id="1">Rarity: RARE
Leaked Ring
Ruby Ring
Implicits: 1
+40% to Fire Resistance</Item>
        <Item id="2">Rarity: RARE
Active Ring
Ruby Ring
Implicits: 1
{range:0.4}+(20-30)% to Fire Resistance</Item>
        <ItemSet id="1"><Slot name="Ring 1" itemId="1"/></ItemSet>
        <ItemSet id="2"><Slot name="Ring 1" itemId="2"/></ItemSet>
      </Items>
      <Config activeConfigSet="2">
        <ConfigSet id="1"><Input name="questA" string="+25% to Fire Resistance"/></ConfigSet>
        <ConfigSet id="2"></ConfigSet>
      </Config>
      <Skills activeSkillSet="1"><SkillSet id="1"/></Skills>
    </PathOfBuilding2>"#;

    let imp = import_xml(xml, &pack, &dec);
    let mut sess = Session::open_with_pack(imp.build, pack).unwrap();
    let r = sess.eval(&[FireRes, MaxLife]);
    // Count the rolled implicit once, with no extra resistance from the base item.
    approx(r.metrics[&FireRes], -36.0);
    let life_with_str = r.metrics[&MaxLife];

    // Removing the +5 Strength override costs 10 Life.
    sess.apply_patch(&BuildPatch::DeallocatePassive { graph_id: 1433 });
    let r_after = sess.eval(&[MaxLife]);
    approx(r_after.metrics[&MaxLife], life_with_str - 10.0);
}

#[test]
fn life_to_es_conversion_scales_with_es_and_purity_targets_player_and_catalyst_rules() {
    // 1200 base life, 5% Life->ES (= 60 base ES), +25% inc ES -> 1140 Life, 75 ES.
    let conv = BuildSpec {
        base_life: 1200.0,
        base_es: 0.0,
        ..passive_build(
            "l2e",
            &[
                ("maximum_life_%_to_convert_to_maximum_energy_shield", 5.0),
                ("maximum_energy_shield_+%", 25.0),
            ],
        )
    };
    assert_values(conv, [(MaxLife, 1140.0, 1e-6), (MaxEs, 75.0, 1e-6)]);

    let Some((pack, dec)) = load_pack() else {
        return;
    };
    let mut b_aura = BuildSpec {
        base_life: 1000.0,
        active_buffs: vec![level_20("PurityOfFirePlayer")],
        ..Default::default()
    };
    let ra = eval_pack(&pack, b_aura.clone(), &[FireRes]);
    assert_complete(&ra);
    assert!(
        ra.metrics[&FireRes] > 0.0,
        "PurityOfFire must raise player FireRes, got {}",
        ra.metrics[&FireRes]
    );

    b_aura.active_buffs = vec![("NonExistentBuffPlayer".into(), 1)];
    let ru = eval_pack(&pack, b_aura, &[FireRes]);
    assert!(!ru.complete, "unknown active_buff must fail closed");

    let ring = r#"<Items activeItemSet="1" weaponSet="1">
        <Item id="1">Rarity: RARE
Test Ring
Iron Ring
Catalyst: Xoph's
CatalystQuality: 20
Implicits: 0
{tags:fire,resistance}+40% to Fire Resistance
{tags:fire,resistance}{unscalable}+10% to Fire Resistance</Item>
        <ItemSet id="1"><Slot name="Ring 1" itemId="1"/></ItemSet>
      </Items>"#;
    let spark = r#"<Gem enabled="true" level="20" corruptLevel="-1" nameSpec="Spark" skillId="SparkPlayer"/>"#;
    let skills = skill_set_xml(1, &[spark]);
    let xml_cat = build_xml(1, "Witch", &[EMPTY_TREE, ring, NO_PENALTY, &skills]);
    let imp = import_xml(&xml_cat, &pack, &dec);
    assert_eq!(imp.build.skill_level, Some(("SparkPlayer".into(), 19)));
    let rc = eval_pack(&pack, imp.build, &[FireRes]);
    // 40 * 1.20 = 48 (scaled by Xoph's) + 10 ({unscalable}) = 58.
    approx(rc.metrics[&FireRes], 58.0);
    let scale = "{tags:physical}{suffix}15% increased Explicit Physical Modifier magnitudes";
    let flat = "{tags:physical_damage,physical}{prefix}{fractured}Adds 29 to 42 Physical Damage";
    for [first, second] in [[scale, flat], [flat, scale]] {
        let bow = item_roll(
            "RARE",
            &["Test", "Fanatic Bow"],
            &[
                first,
                second,
                "{tags:physical}{prefix}+150 to Accuracy Rating",
                "{tags:physical}{prefix}{unscalable}40% increased Physical Damage",
                "{tags:physical}{rune}20% increased Physical Damage",
                "{implicit}{tags:physical}10% increased Physical Damage",
                "30% increased Physical Damage",
            ],
        );
        let gear = equipped_item("Weapon 1", &bow);
        let b = import_xml(&build_xml(90, "Ranger", &[&gear]), &pack, &dec).build;
        for (stat, value) in [
            ("local_minimum_added_physical_damage", 33.),
            ("local_maximum_added_physical_damage", 48.),
            ("local_accuracy_rating", 172.),
            ("local_physical_damage_+%", 100.),
        ] {
            assert_item_stat(&b, 1, stat, value);
        }
    }
    let ring = ring
        .replace("{tags:fire,resistance}", "{tags:fire,resistance}{suffix}")
        .replace(
            "Implicits: 0",
            "Implicits: 0\n{prefix}29% increased Explicit Resistance Modifier magnitudes",
        );
    let b = import_xml(&build_xml(90, "Witch", &[&ring, NO_PENALTY]), &pack, &dec).build;
    assert_item_stat(&b, 1, "base_fire_damage_resistance_%", 69.);
}

#[test]
fn audit_p0_meta_stat_pruning_crit_weakness_arcane_surge_withered_and_yoke() {
    use pobr_core::{DamageType, SpellSpec};

    // Critical Weakness adds one percentage point per stack after increased critical chance.
    let mut cw_build = BuildSpec {
        weapons: vec![main_hand(100., 1.0, 5.0)],
        ..passive_build("crit", &[("critical_strike_chance_+%", 100.0)])
    };
    set_var(&mut cw_build, ScenarioVar::CriticalWeaknessStacks, 15.0); // clamps to 10
    assert_values(cw_build, [(CritChance, 0.20, 1e-9)]);

    // Doubling Arcane Surge scales both its cast speed and mana regeneration.
    let mut as_build = BuildSpec {
        base_mana: 1000.0,
        spell_base: Some(SpellSpec {
            base_crit_pct: 5.0,
            ..spell(&[DamageType::Lightning], 100.0)
        }),
        ..passive_build("as_eff", &[("arcane_surge_effect_on_self_+%", 100.0)])
    };
    activate(&mut as_build, ConditionKey::ArcaneSurge);
    // 1.0 * (1 + 0.15 * 2.0) = 1.30 cast/s; 40/s * (1 + 0.20 * 2.0) = 56/s mana regen.
    assert_values(
        as_build,
        [(CombinedAps, 1.30, 1e-9), (ManaRegen, 56.0, 1e-9)],
    );

    // Withered initially affects only the damage over time.
    let mut w_build = BuildSpec {
        packets: vec![passive_pkt(
            "poi",
            &[
                ("non_skill_base_physical_damage_%_to_gain_as_chaos", 100.0),
                ("base_chance_to_poison_on_hit_%", 100.0),
                ("withered_magnitude_+%", 20.0),
            ],
        )],
        ..physical(100.)
    };
    let damage = &[MainHandAvgHit, PoisonDps];
    let r_w0 = eval_build(w_build.clone(), damage);
    set_var(&mut w_build, ScenarioVar::WitheredStacks, 10.0);
    let r_w10 = eval_build(w_build.clone(), damage);
    assert!(r_w0.complete && r_w10.complete);
    let (before, after) = (r_w0.metrics, r_w10.metrics);
    approx_eps(after[&MainHandAvgHit], before[&MainHandAvgHit], 1e-9);
    // 10 stacks * floor(5 * 1.2) = +60% poison DPS taken -> 1.60x.
    approx_eps(after[&PoisonDps], before[&PoisonDps] * 1.60, 1e-9);

    w_build.base_ignite_dps = 10.;
    w_build.base_chaos_dot_dps = 20.;
    w_build.minion = Some(pobr_core::MinionSpec {
        base_damage: 100.,
        base_aps: 1.,
        damage_type: Some(DamageType::Chaos),
        ..Default::default()
    });
    let metrics = &[MainHandAvgHit, PoisonDps, IgniteDps, CombinedDps, MinionDps];
    let dots = eval_build(w_build.clone(), metrics);
    approx(dots.metrics[&IgniteDps], 16.);
    add_stat(
        &mut w_build,
        "disintegrate",
        "keystone_withering_disintegration",
        1.,
    );
    let hits = eval_build(w_build.clone(), metrics);
    assert_complete(&hits);
    approx(hits.metrics[&MainHandAvgHit], 260.);
    approx(hits.metrics[&MinionDps], 160.);
    approx(hits.metrics[&PoisonDps], 0.);
    approx(hits.metrics[&IgniteDps], 0.);
    approx(hits.metrics[&CombinedDps], 260.);
    w_build.packets.push(passive_pkt("entry", &[
        ("inflict_withered_for_x_seconds_on_unwithered_enemies_when_they_enter_your_presence", 8.),
        ("withered_effect_on_self_+%", -50.),
    ]));
    for (n, time, hit) in [
        (0., 0., 206.),
        (2., 4., 212.),
        (0., 8., 200.),
        (20., 8., 260.),
    ] {
        w_build.scenario.vars.extend([
            (ScenarioVar::WitheredStacks, n),
            (ScenarioVar::SecondsSinceEnemyEnteredPresence, time),
        ]);
        let r = eval_build(w_build.clone(), metrics);
        assert_complete(&r);
        approx(r.metrics[&MainHandAvgHit], hit);
        approx(r.self_effects["withered"]["effect_mult"], 50.);
    }

    // Pruning a lone banner or quiver modifier must leave no empty packet.
    let Some((pack, dec)) = load_pack() else {
        return;
    };
    let meta_build = BuildSpec {
        base_life: 1000.0,
        packets: vec![
            passive_pkt("b_only", &[("banner_aura_effect_+%", 20.0)]),
            passive_pkt("q_only", &[("quiver_mod_effect_+%", 15.0)]),
        ],
        ..Default::default()
    };
    let r_meta = eval_pack(&pack, meta_build, &[MaxLife]);
    assert_complete(&r_meta);

    // The clipboard decoder must recognize the wrapped modifier as one line.
    let yoke = r#"<Items activeItemSet="1" weaponSet="1">
        <Item id="1">Rarity: UNIQUE
Yoke of Suffering
Bloodstone Amulet
Implicits: 0
Enemies take 20% increased Damage for each Elemental Ailment type among
your Ailments on them</Item>
        <ItemSet id="1"><Slot name="Amulet" itemId="1"/></ItemSet>
      </Items>"#;
    let ailments = r#"<Config activeConfigSet="1"><ConfigSet id="1">
        <Input name="conditionEnemyIgnited" boolean="true"/>
        <Input name="conditionEnemyChilled" boolean="true"/>
      </ConfigSet></Config>"#;
    let skills = skill_set_xml(1, &[SPARK_GEM]);
    let xml_yoke = build_xml(1, "Witch", &[EMPTY_TREE, yoke, ailments, &skills]);
    let yoke = import_xml(&xml_yoke, &pack, &dec).build;
    let stat = "elemental_ailment_types_apply_damage_taken_+%";
    assert!(
        stat_sources(&yoke, stat).next().is_some(),
        "Yoke wrapped two-line mod must decode via CSD newline normalization"
    );
}

#[test]
fn wrapped_rolls_preserve_rune_tags_affix_scaling_and_incomplete_lines() {
    let Some((pack, decoder)) = load_pack() else {
        return;
    };
    let roll = item_roll(
        "RARE",
        &["Test", "Iron Ring"],
        &[
            "{enchant}{rune}Gain 1% of Damage as Extra Damage of a random Element per",
            "{enchant}{rune}Rune Socketed in Equipped Items",
            "{tags:defences}Allies in your Presence gain 25% of the total Armour on your equipped Armour Items",
            "Allies in your Presence gain 25% of the total Evasion on your equipped Armour Items",
            "{tags:resource,life}{prefix}+20 to maximum Life",
            "50% increased Effect of Prefixes",
            "grant 100% increased Flask Charges",
        ],
    );
    let xml = build_xml(80, "Witch", &[EMPTY_TREE, &equipped_item("Ring 1", &roll)]);
    let doc = import_xml(&xml, &pack, &decoder);
    assert_eq!(doc.summary.unmatched_item_lines, 1);
    let b = &doc.build;
    assert_item_stat(
        b,
        1,
        "non_skill_base_all_damage_%_to_gain_as_random_element_per_socketed_rune",
        1.,
    );
    assert_item_stat(b, 1, "base_maximum_life", 30.);
    let life = b
        .packets
        .iter()
        .find(|p| p.slots.iter().any(|s| s.stat_id == "base_maximum_life"))
        .unwrap();
    assert_eq!(life.provenance.mod_tags.as_deref(), Some("resource,life"));
    let split = xml.replace(
        "Allies in your Presence gain 25% of the total Evasion",
        "--------\nAllies in your Presence gain 25% of the total Evasion",
    );
    assert_eq!(
        import_xml(&split, &pack, &decoder)
            .summary
            .unmatched_item_lines,
        3
    );
}

#[test]
fn voices_follows_the_parent_socket_and_native_slot_order() {
    let Some((pack, dec)) = load_pack() else {
        return;
    };
    let tree = socket_tree(344, &[1]);
    let voices = item_roll(
        "UNIQUE",
        &["Voices", "Sapphire", "Selected Variant: 1"],
        &[
            "{variant:1}Allocates 2 Sinister Jewel sockets",
            "{variant:2}Allocates 3 Sinister Jewel sockets",
            "{variant:3}Allocates 4 Sinister Jewel sockets",
        ],
    );
    // Slot order differs from graph ID order. Zarokh's Gift is independent.
    let items = item_set_xml(
        &[
            &voices,
            &item_roll("RARE", &["One", "Ruby"], &["{tags:life}+1 to maximum Life"]),
            &life_roll("Two", "Ruby", 2),
            &life_roll("Three", "Ruby", 4),
            &life_roll("Four", "Ruby", 8),
            &life_roll("Five", "Ruby", 16),
            &life_roll("Gift", "Ruby", 32),
        ],
        &equipped_slots(&[
            ("Jewel 62152", 2),
            ("Jewel 26178", 3),
            ("Jewel 23960", 4),
            ("Jewel 39087", 5),
            ("Jewel 3367", 6),
            ("Jewel 11184", 7),
        ]),
    );
    let xml = build_xml(50, "Witch", &[&tree, &items]);
    let import = |xml: &str| import_xml(xml, &pack, &dec).build;
    let build = import(&xml);
    assert_eq!(build.allocated_passives, [344]);
    let grant = &build.socketed_jewels[0].1[0].slots[0];
    assert_eq!(grant.stat_id, "unique_jewel_grants_x_voices_jewel_sockets");
    approx(grant.value, 2.);
    let mut session = Session::open_with_pack(build.clone(), pack.clone()).unwrap();
    let life = |report| complete_metrics(report)[&MaxLife] - 630.;
    approx(life(session.eval(&[MaxLife])), 3.);
    let remove = BuildPatch::RemoveJewel { graph_id: 344 };
    approx(life(session.eval_patched(&[remove], &[MaxLife])), 0.);
    session.apply_patch(&BuildPatch::DeallocatePassive { graph_id: 344 });
    approx(life(session.eval(&[MaxLife])), 0.);
    session.apply_patch(&BuildPatch::AllocatePassive { graph_id: 344 });
    approx(life(session.eval(&[MaxLife])), 3.);
    for (variant, bonus) in [(2, 7.), (3, 15.)] {
        let other = xml.replace(
            "Selected Variant: 1",
            &format!("Selected Variant: {variant}"),
        );
        approx(life(eval_pack(&pack, import(&other), &[MaxLife])), bonus);
    }
    let mut reordered = pack.clone();
    Arc::make_mut(&mut reordered).jewel_slots.reverse();
    approx(life(eval_pack(&reordered, build.clone(), &[MaxLife])), 24.);

    let mut explicit = build.clone();
    explicit
        .allocated_passives
        .extend([62152, 23960, 11184, 7218]);
    explicit.passive_variant_overrides.push((62152, 17788));
    explicit
        .radius_jewel_grants
        .push((62152, u16::MAX, false, "base_maximum_life".into(), 100.));
    // Only the two children, Zarokh's Gift and 8 Strength from 7218 contribute.
    approx(life(eval_pack(&pack, explicit, &[MaxLife])), 3. + 32. + 16.);

    let reject = |b, reason, bonus| {
        let report = eval_pack(&pack, b, &[MaxLife]);
        assert_reason(&report, reason);
        approx(report.metrics[&MaxLife] - 630., bonus);
    };
    let unique = xml.replacen("Rarity: RARE", "Rarity: UNIQUE", 1);
    reject(import(&unique), "invalid_sinister_jewel", 2.);
    let anoint = unique.replace("{tags:life}+1 to maximum Life", "Allocates Cooked");
    reject(import(&anoint), "invalid_sinister_jewel", 2.);
    let duplicate = import(&xml.replace("Jewel 62152", "Jewel 344"));
    reject(duplicate, "duplicate_jewel_socket", 0.);
    let repeated = xml.replace(&slot_xml("Jewel 62152", 2), &slot_xml("Jewel 2491", 1));
    reject(import(&repeated), "duplicate_item_ref", 0.);
    for value in [0., 1., 2.5, 5., f64::NAN] {
        let mut bad = build.clone();
        bad.socketed_jewels[0].1[0].slots[0].value = value;
        reject(bad, "invalid_voices_jewel_sockets", 0.);
    }
    // A conflicting grant must not consume sibling combat stats.
    let mut duplicate = build.clone();
    let strength = item_pkt("strength", SlotKind::Jewel, &[("base_strength", 4., false)]);
    let slots = &mut duplicate.socketed_jewels[0].1[0].slots;
    slots.extend(strength.slots);
    slots.push(grant.clone());
    reject(duplicate, "invalid_voices_jewel_sockets", 8.);
    let recursive = xml.replace("{tags:life}", "Allocates 4 Sinister Jewel sockets\n");
    reject(import(&recursive), "invalid_sinister_jewel", 2.);
}

#[test]
fn mageblood_affinities_prism_megalomaniac_and_shield_wall_isolation() {
    let Some((pack, dec)) = load_pack() else {
        return;
    };

    // A duplicate Legacy scales the Diamond bonus to floor(75 * 1.45).
    let jewel_sock = pack
        .passives
        .iter()
        .find(|n| n.is_jewel_socket)
        .expect("jewel socket node")
        .graph_id;
    let tree = socket_tree(jewel_sock, &[2]);
    let items = r#"<Items activeItemSet="1" weaponSet="1">
        <Item id="1">Rarity: UNIQUE
Mageblood
Utility Belt
Implicits: 0
{range:0.8}All Mage&apos;s Legacies have (25-50)% increased effect per duplicate Mage&apos;s Legacy you have
Legacy of Quicksilver
Legacy of Quicksilver
Legacy of Diamond</Item>
        <Item id="2">Rarity: UNIQUE
Test Diamond
Diamond
Implicits: 0
Grants Lesser Defiance Affinity
+2 to Level of all Spark Skills
Allocates Cooked</Item>
        <ItemSet id="1"><Slot name="Belt" itemId="1"/></ItemSet>
      </Items>"#;
    let skills = skill_set_xml(1, &[SPARK_GEM]);
    let xml = build_xml(1, "Witch", &[&tree, items, NO_PENALTY, &skills]);
    let import = |xml: &str| import_xml(xml, &pack, &dec).build;
    let mut sess = Session::open_with_pack(import(&xml), pack.clone()).unwrap();
    let r1 = sess.eval(&[
        CritChance,
        CritMult,
        FireRes,
        CombinedDps,
        AilmentThreshold,
        MovementSpeed,
    ]);
    // Spark starts at 9% critical chance. The belt has no resistance modifiers.
    approx(r1.metrics[&CritChance], 0.09 * 2.08);
    approx(r1.metrics[&FireRes], 0.);
    approx(r1.metrics[&CritMult], 2.50);
    approx(r1.metrics[&MovementSpeed], 143.);
    let twice = xml.replace("Legacy of Diamond", "Legacy of Diamond\nLegacy of Diamond");
    let r = eval_pack(&pack, import(&twice), &[MovementSpeed, CritChance]);
    approx(r.metrics[&MovementSpeed], 157.);
    approx(r.metrics[&CritChance], 0.09 * 2.42);

    // Each ring has two matching lines. The second ring unlocks only the second tier.
    let ring = item_roll(
        "RARE",
        &["Test Ring", "Iron Ring"],
        &[
            "+12% to Lightning Resistance",
            "{tags:cold,resistance}+16% to Cold Resistance",
        ],
    );
    let rings = format!(r#"<Item id="3">{ring}</Item><Item id="4">{ring}</Item>"#);
    let slots = [slot_xml("Ring 1", 3), slot_xml("Ring 2", 4)].concat();
    let with_rings = xml
        .replace("<ItemSet ", &format!("{rings}<ItemSet "))
        .replace("</ItemSet>", &format!("{slots}</ItemSet>"));
    let mut s = Session::open_with_pack(import(&with_rings), pack.clone()).unwrap();
    for (n, res, factor) in [(2, 8., 1.14), (1, 8., 1.), (0, 0., 1.)] {
        let r = s.eval(&[FireRes, AilmentThreshold, ChaosRes]);
        assert_eq!(r.coverage_gate.added_since(&r1.coverage_gate), 0);
        approx(r.metrics[&FireRes], res);
        approx(
            r.metrics[&AilmentThreshold],
            r1.metrics[&AilmentThreshold] * factor,
        );
        approx(r.metrics[&ChaosRes], 0.);
        if n > 0 {
            s.apply_patch(&BuildPatch::UnequipBaseAt { index: n });
        }
    }
    let raw = with_rings.replace("{tags:cold,resistance}", "");
    let normal = eval_pack(&pack, import(&raw), &[FireRes]);
    approx(normal.metrics[&FireRes], 8.);
    let unique = raw.replace("Rarity: RARE", "Rarity: UNIQUE");
    let unknown = eval_pack(&pack, import(&unique), &[FireRes]);
    approx(unknown.metrics[&FireRes], 0.);
    assert!(
        unknown
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.reason == "ambiguous_affinity_tags")
    );

    // The jewel already grants Cooked, so allocating it again adds nothing.
    let cooked_gid = pack
        .passives
        .iter()
        .find(|n| n.is_notable && n.name == "Cooked")
        .expect("Cooked notable")
        .graph_id;
    sess.apply_patch(&BuildPatch::AllocatePassive {
        graph_id: cooked_gid,
    });
    let r_dup = sess.eval(&[CritMult]);
    approx(r_dup.metrics[&CritMult], 2.50);

    // Remove both sources of Cooked and the jewel affinity.
    for graph_id in [cooked_gid, jewel_sock] {
        sess.apply_patch(&BuildPatch::DeallocatePassive { graph_id });
    }
    let r_off = sess.eval(&[CritMult, FireRes]);
    approx(r_off.metrics[&CritMult], 2.00);
    approx(r_off.metrics[&FireRes], 0.0);

    // Shield Wall requires a shield and ignores local damage on the main weapon.
    let shield_dps = |build| eval_pack(&pack, build, &[CombinedDps]).metrics[&CombinedDps];
    let mut shield_wall = skill_at_20("ShieldWallPlayer");
    approx_eps(shield_dps(shield_wall.clone()), 0.0, 1e-9);

    let shield_id = pack
        .base_items
        .iter()
        .find(|b| b.id.contains("/Shields/") && b.armour.is_some_and(|a| a.armour >= 150))
        .expect("armour shield base")
        .id
        .clone();
    let sword_id = pack
        .base_items
        .iter()
        .find(|b| b.id.contains("/OneHandWeapons/") && b.weapon.is_some())
        .expect("1h weapon base")
        .id
        .clone();
    shield_wall
        .equipped_bases
        .push((SlotKind::WeaponOff, shield_id));
    let shield_only = shield_dps(shield_wall.clone());
    shield_wall
        .equipped_bases
        .push((SlotKind::WeaponMain, sword_id));
    shield_wall.packets.push(SourcePacket {
        domain: SourceDomain::Item {
            slot: SlotKind::WeaponMain,
            is_local_section: true,
        },
        ..item_pkt(
            "mh_local",
            SlotKind::WeaponMain,
            &[("local_physical_damage_+%", 300.0, true)],
        )
    });
    let with_sword = shield_dps(shield_wall);
    assert!(shield_only > 0.0);
    approx(with_sword, shield_only);
}

#[test]
fn imports_pob2_code_and_evaluates_defence_and_dps_metrics() {
    let synthetic_xml = r#"<PathOfBuilding>
  <Build level="89" className="Warrior" ascendClassName="Smith of Kitava" mainSocketGroup="1"/>
  <Tree activeSpec="1">
    <Spec nodes="101,102,103"/>
  </Tree>
  <Skills>
    <Skill enabled="true">
      <Gem nameSpec="Infernal Step" enabled="true"/>
    </Skill>
  </Skills>
  <Items>
    <Item id="1">
Rarity: RARE
Doom Cleaver
Iron Greatsword
--------
+50 to maximum Life
+25% to Fire Resistance
    </Item>
    <ItemSet id="1">
      <Slot name="Weapon 1" itemId="1"/>
      <Slot name="Weapon 1 Swap" itemId="1"/>
    </ItemSet>
  </Items>
</PathOfBuilding>"#;

    let code = match std::env::var("POBR_POB2_SAMPLE_CODE") {
        Ok(val) if std::path::Path::new(&val).is_file() => {
            std::fs::read_to_string(&val).expect("read POBR_POB2_SAMPLE_CODE file")
        }
        Ok(val) => val,
        Err(_) => encode_pob_xml(synthetic_xml),
    };
    let (pack, decoder) = load_pack().unzip();

    let imported =
        import_build_code(&code, pack.as_deref(), decoder.as_deref()).expect("import succeeds");
    assert!((1..=100).contains(&imported.summary.level));
    assert!(!imported.summary.class_name.is_empty());
    assert_eq!(imported.build.level, imported.summary.level);
    assert_eq!(
        imported.build.allocated_passives.len(),
        imported.summary.passive_count
    );
    assert_eq!(imported.build.scenario.base_resistance_penalty, -60.0);
    assert!(imported.build.scenario.apply_crit_average);
    if std::env::var("POBR_POB2_SAMPLE_CODE").is_ok() && pack.is_some() {
        let (eff_id, lvl) = imported
            .build
            .skill_level
            .as_ref()
            .expect("real PoB2 build must resolve Gem@skillId into build.skill_level");
        assert!(!eff_id.is_empty() && *lvl >= 1);
    }

    if std::env::var("POBR_POB2_SAMPLE_CODE").is_err() {
        assert_eq!(imported.summary.level, 89);
        assert_eq!(imported.summary.class_name, "Warrior");
        assert_eq!(imported.summary.ascendancy_name, "Smith of Kitava");
        assert_eq!(imported.summary.main_skill, "Infernal Step");
        assert_eq!(imported.summary.passive_count, 3);
    }

    let session = match pack {
        Some(p) => Session::open_with_pack(imported.build, p).expect("open session with pack"),
        None => Session::open(imported.build).expect("open session"),
    };
    let metrics = [CombinedDps, MaxLife, Armour, FireRes, PhysMaxHit];
    let report = session.eval(&metrics);
    for metric in metrics {
        assert!(report.metrics.contains_key(&metric), "missing {metric:?}");
    }
}

const EMPTY_TREE: &str = r#"<Tree activeSpec="1"><Spec nodes=""><Sockets/></Spec></Tree>"#;
const EMPTY_ITEMS: &str = r#"<Items activeItemSet="1"><ItemSet id="1"/></Items>"#;
const NO_PENALTY: &str = r#"<Config activeConfigSet="1"><ConfigSet id="1"><Input name="resistancePenalty" number="0"/></ConfigSet></Config>"#;
const SPARK_GEM: &str = r#"<Gem enabled="true" level="1" nameSpec="Spark" skillId="SparkPlayer"/>"#;

fn build_xml(level: u8, class: &str, sections: &[&str]) -> String {
    let body = sections.join("\n      ");
    format!(
        r#"<PathOfBuilding2>
      <Build level="{level}" className="{class}" mainSocketGroup="1"/>
      {body}
    </PathOfBuilding2>"#
    )
}

fn gem_xml(id: &str, level: u16) -> String {
    format!(r#"<Gem skillId="{id}" level="{level}" enabled="true"/>"#)
}

fn named_gem(name: &str, id: &str, level: u16) -> String {
    format!(r#"<Gem nameSpec="{name}" skillId="{id}" level="{level}" enabled="true"/>"#)
}

fn supported_gems(skill: &str, quality: Option<u16>, support: &str) -> String {
    let quality = quality.map_or_default(|q| format!(r#" quality="{q}""#));
    let support = gem_xml(support, 1);
    format!(
        r#"<Gem skillId="{skill}" level="20"{quality} enabled="true"/>
          {support}"#
    )
}

fn skill_set_xml(main: u8, groups: &[&str]) -> String {
    let skills: String = groups
        .iter()
        .map(|gems| {
            format!(
                r#"
        <Skill enabled="true" mainActiveSkill="{main}">
          {gems}
        </Skill>"#
            )
        })
        .collect();
    format!(
        r#"<Skills activeSkillSet="1"><SkillSet id="1">{skills}
      </SkillSet></Skills>"#
    )
}

fn socket_tree(node: u32, item_ids: &[u16]) -> String {
    let sockets: String = item_ids
        .iter()
        .map(|id| format!("\n        <Socket nodeId=\"{node}\" itemId=\"{id}\"/>"))
        .collect();
    format!(
        r#"<Tree activeSpec="1"><Spec nodes="{node}"><Sockets>{sockets}
      </Sockets></Spec></Tree>"#
    )
}

fn slot_xml(name: &str, item_id: u16) -> String {
    format!(r#"<Slot name="{name}" itemId="{item_id}"/>"#)
}

fn equipped_slots(slots: &[(&str, u16)]) -> String {
    let mut set = String::from(r#"<ItemSet id="1">"#);
    for &(name, id) in slots {
        set.push_str("\n          ");
        set.push_str(&slot_xml(name, id));
    }
    set.push_str("\n        </ItemSet>");
    set
}

fn single_slot(name: &str, item_id: u16) -> String {
    let slot = slot_xml(name, item_id);
    format!(r#"<ItemSet id="1">{slot}</ItemSet>"#)
}

fn raw_items_xml(children: &[impl std::borrow::Borrow<str>]) -> String {
    let items = children.join("\n        ");
    format!(
        r#"<Items activeItemSet="1">
        {items}
      </Items>"#
    )
}

fn item_set_xml(rolls: &[&str], set: &str) -> String {
    let mut items = Vec::new();
    for (index, roll) in rolls.iter().enumerate() {
        let id = index + 1;
        items.push(format!(
            r#"<Item id="{id}">
{roll}
        </Item>"#
        ));
    }
    items.push(set.to_owned());
    raw_items_xml(&items)
}

fn equipped_item(slot: &str, roll: &str) -> String {
    item_set_xml(&[roll], &single_slot(slot, 1))
}

fn item_roll(rarity: &str, header: &[&str], mods: &[&str]) -> String {
    let body = [header, &["Implicits: 0"], mods].concat().join("\n");
    format!("Rarity: {rarity}\n{body}")
}

fn life_roll(name: &str, base: &str, life: u16) -> String {
    item_roll(
        "RARE",
        &[name, base],
        &[&format!("+{life} to maximum Life")],
    )
}

#[test]
fn codex_import_fail_closed_regressions() {
    const BOLT_GEM: &str = r#"<Gem skillId="LightningBoltPlayer" level="20"/>"#;
    const CHAOS_GEM: &str = r#"<Gem skillId="SupportAddedChaosDamagePlayer"/>"#;
    const BOLT_DPS: f64 = 385.0;

    let Some((pack, dec)) = load_pack() else {
        return;
    };
    let import = |xml: &str| import_xml(xml, &pack, &dec).build;
    let reject_xml = |xml: &str| {
        let result = import_build_code(&encode_pob_xml(xml), Some(&pack), Some(&dec));
        assert!(result.is_err(), "expected XML import to fail for {xml:?}");
    };
    let eval_xml = |xml: &str, metrics: &[MetricId]| eval_pack(&pack, import(xml), metrics);
    let eval_dps = |build| eval_pack(&pack, build, &[CombinedDps]);
    let check_metric = |xml: &str, metric, expected| {
        let metrics = complete_metrics(eval_xml(xml, &[metric]));
        approx(metrics[&metric], expected);
    };
    let check_base_bolt = |xml: &str| check_metric(xml, CombinedDps, BOLT_DPS);
    let reject_metric = |xml: &str, metric, expected, reason: &str| {
        let rep = eval_xml(xml, &[metric]);
        approx(rep.metrics[&metric], expected);
        assert_reason(&rep, reason);
    };
    let reject_life =
        |xml: &str, expected, reason: &str| reject_metric(xml, MaxLife, expected, reason);
    let reject_damage = |build, metric, reason: &str| {
        let rep = eval_pack(&pack, build, &[metric]);
        approx_eps(rep.metrics[&metric], 0.0, 1e-9);
        assert_reason(&rep, reason);
    };

    let witch_xml = |sections: &[&str]| build_xml(50, "Witch", sections);
    let witch_skills =
        |groups: &[&str]| witch_xml(&[EMPTY_TREE, &skill_set_xml(1, groups), EMPTY_ITEMS]);
    let bolt = gem_xml("LightningBoltPlayer", 20);
    let witch_gear =
        |tree: &str, gems: &str, items: &str| witch_xml(&[tree, &skill_set_xml(1, &[gems]), items]);
    let bolt_items =
        |tree: &str, items: &[&str], set: &str| witch_gear(tree, &bolt, &item_set_xml(items, set));
    let bolt_with = |extra: &str| witch_skills(&[&format!("{bolt}\n          {extra}")]);

    // #11 Preserve both errors through import and evaluation.
    let missing_support = named_gem("Missing", "SupportMissingPlayer", 1);
    let with_missing = |name: &str| {
        let skill = named_gem(name, &format!("{name}Player"), 10);
        format!("{skill}\n          {missing_support}")
    };
    let ring = life_roll("Test Ring", "Iron Ring", 20);
    let unmatched = format!("{ring}\nGrants +999 Imaginary Unicorn Power");
    let unmatched_xml = witch_gear(
        EMPTY_TREE,
        &with_missing("Spark"),
        &equipped_item("Ring 1", &unmatched),
    );
    let build = import(&unmatched_xml);
    assert_eq!(build.linked_supports, ["SupportMissingPlayer"]);
    assert!(
        build
            .import_unsupported
            .iter()
            .any(|u| u.reason == "unmatched_item_line"
                && u.stat_id.contains("Imaginary Unicorn Power")),
        "expected unmatched_item_line in import_unsupported, got {:?}",
        build.import_unsupported
    );
    let rep = eval_pack(&pack, build, &[CombinedDps, MaxLife]);
    assert_rejected_stat(&rep, "unknown_linked_support", "SupportMissingPlayer");
    assert_reason(&rep, "unmatched_item_line");

    // Secondary skills and supports retain their error provenance.
    let default_attack = named_gem("Default Attack", "MeleePlayer", 1);
    for (secondary, reason, stat_id) in [
        (
            named_gem("Missing", "MissingPlayer", 1),
            "unknown_secondary_skill",
            "MissingPlayer",
        ),
        (
            with_missing("Flammability"),
            "unknown_linked_support",
            "SupportMissingPlayer",
        ),
    ] {
        let skills = skill_set_xml(1, &[&default_attack, &secondary]);
        let xml = build_xml(50, "Warrior", &[EMPTY_TREE, &skills, EMPTY_ITEMS]);
        let rep = eval_xml(&xml, &[CombinedDps]);
        assert_rejected_stat(&rep, reason, stat_id);
    }

    let attack = skill_set_xml(1, &[&default_attack]);
    let warrior_items = |items: &str| build_xml(50, "Warrior", &[EMPTY_TREE, &attack, items]);
    let xml_missing_item = warrior_items(&item_set_xml(&[], &single_slot("Ring 1", 999)));
    let rep = eval_xml(&xml_missing_item, &[MaxLife]);
    assert_rejected_stat(&rep, "missing_item_ref", "item_id:999");

    // The same item also fails without a clipboard decoder.
    let without_pack = import_without_pack(&unmatched_xml).build;
    assert!(
        has_import_issue(&without_pack, "missing_clipboard_decoder"),
        "expected missing_clipboard_decoder, got {:?}",
        without_pack.import_unsupported
    );
    assert!(!eval_build(without_pack, &[MaxLife]).complete);

    // A bad weapon and anoint must leave the valid magic flask intact.
    let xml_bad_base = warrior_items(&item_set_xml(
        &[
            &item_roll("NORMAL", &["Imaginary Crossbow"], &[]),
            "Rarity: RARE
Test Amulet
Amber Amulet
Implicits: 1
Allocates MissingNotable",
            &item_roll(
                "MAGIC",
                &["Seething Ultimate Life Flask of the Abundant"],
                &[],
            ),
        ],
        &equipped_slots(&[("Weapon 1", 1), ("Amulet", 2), ("Flask 1", 3)]),
    ));
    let bad_base = import(&xml_bad_base);
    assert!(bad_base.weapons.is_empty());
    assert!(
        bad_base
            .equipped_bases
            .iter()
            .any(|(s, id)| *s == SlotKind::Flask && id.contains("Life")),
        "MAGIC flask base must resolve cleanly: {:?}",
        bad_base.equipped_bases
    );
    let rep = eval_dps(bad_base);
    assert!(!rep.complete);
    approx_eps(rep.metrics[&CombinedDps], 0.0, 1e-9);
    assert_rejected_stat(&rep, "unknown_base_item", "Imaginary Crossbow");
    assert_rejected_stat(&rep, "unknown_anoint_notable", "MissingNotable");

    // Keep persistent buffs even when their effects cannot be evaluated.
    let named_bolt = named_gem("Lightning Bolt", "LightningBoltPlayer", 20);
    let conflux_id = "ElementalConfluxPlayer";
    let xml_conflux = witch_skills(&[&named_bolt, &named_gem("Elemental Conflux", conflux_id, 20)]);
    let conflux = import(&xml_conflux);
    assert!(conflux.active_buffs.contains(&level_20(conflux_id)));
    let rep = eval_dps(conflux.clone());
    assert_rejected_stat(
        &rep,
        "missing_scenario_input:conflux_element",
        "skill_elemental_conflux_active_element_damage_+%_final",
    );
    let mut invalid = conflux;
    set_var(&mut invalid, ScenarioVar::ConfluxElement, 5.);
    assert_rejected_stat(
        &eval_dps(invalid),
        "invalid_event_input",
        "skill_elemental_conflux_active_element_damage_+%_final",
    );

    let baseline = rep.metrics[&CombinedDps];
    assert!(baseline > 0.);
    for (choice, bonus) in [(1, 59. / 3.), (2, 59.), (3, 0.), (4, 0.)] {
        let config = format!(
            r#"<Config><Input name="elementalConfluxElement" number="{choice}"/></Config>"#
        );
        let xml = xml_conflux.replace(EMPTY_ITEMS, &config);
        check_metric(&xml, CombinedDps, baseline * (1. + bonus / 100.));
    }

    // Indent markup and multiline attributes, leaving item text in column zero.
    let indent_xml = |xml: String| xml.replace("\n    ", "\n        ");
    let indented_skills = |groups: &[&str]| indent_xml(witch_skills(groups));
    let transience_aps = |q: u16| {
        let xml = indented_skills(&[
            &named_gem("Frost Bomb", "FrostBombPlayer", 20),
            &format!(
                r#"<Gem nameSpec="Temporal Rift" skillId="TransiencePlayer" level="20" quality="{q}" enabled="true"/>"#
            ),
        ]);
        let build = import(&xml);
        if q > 0 {
            assert_eq!(
                build.active_buff_qualities,
                vec![("TransiencePlayer".into(), q)]
            );
        }
        eval_pack(&pack, build, &[CombinedAps]).metrics[&CombinedAps]
    };
    let q0 = transience_aps(0);
    let q20 = transience_aps(20);
    assert!(
        q20 > q0,
        "imported Transience Q20 must yield faster CDR APS than Q0: q0={q0}, q20={q20}"
    );

    // Report both the unknown jewel and the missing skill ID.
    let jewel_tree = socket_tree(344, &[1]);
    let jewel_build = |gems: &str, jewel: &str| {
        let items = item_set_xml(&[jewel], r#"<ItemSet id="1"/>"#);
        witch_gear(&jewel_tree, gems, &items)
    };
    let xml_jewel_and_nosid = jewel_build(
        &format!(
            r#"{named_bolt}
          <Gem nameSpec="SupportMissing" enabled="true"/>"#
        ),
        &item_roll("NORMAL", &["Imaginary Jewel"], &[]),
    );
    let rep = eval_xml(&xml_jewel_and_nosid, &[CombinedDps]);
    assert_rejected_stat(&rep, "unknown_base_item", "Imaginary Jewel");
    assert_rejected_stat(&rep, "missing_gem_skill_id", "SupportMissing");

    // Persistent minion buffs follow the same coverage rule.
    for buff_id in ["SacrificePlayer", "GrimFeastPlayer"] {
        let xml = indented_skills(&[&bolt, &gem_xml(buff_id, 20)]);
        let build = import(&xml);
        assert!(
            build.active_buffs.iter().any(|(id, _)| id == buff_id),
            "{buff_id} must be imported into active_buffs"
        );
        let rep = eval_dps(build);
        assert_reason(&rep, "unmodeled_buff_stat");
    }

    // Valid XML whitespace (`\n`, `\t`) inside `<Gem\n ...>` must never skip gems.
    let xml_nl_missing = bolt_with("<Gem\n\tnameSpec=\"SupportMissing\" enabled=\"true\"/>");
    let rep = eval_xml(&xml_nl_missing, &[CombinedDps]);
    assert_rejected_stat(&rep, "missing_gem_skill_id", "SupportMissing");

    let xml_nl_sup = bolt_with("<Gem\n  skillId=\"SupportAddedChaosDamagePlayer\" level=\"1\"/>");
    let with_support = import(&xml_nl_sup);
    assert_eq!(
        with_support.linked_supports,
        ["SupportAddedChaosDamagePlayer"]
    );
    let supported = complete_metrics(eval_dps(with_support));
    approx(supported[&CombinedDps], 462.0);

    // Conflicting copies must never combine the higher level and quality.
    let xml_dup_buff = witch_skills(&[
        &gem_xml("ElementalStormPlayer", 20),
        r#"<Gem skillId="TransiencePlayer" level="20" quality="0" enabled="true"/>"#,
        r#"<Gem skillId="TransiencePlayer" level="1" quality="20" enabled="true"/>"#,
    ]);
    let duplicate = import(&xml_dup_buff);
    assert!(duplicate.active_buff_qualities.is_empty());
    let rep = eval_pack(&pack, duplicate, &[CombinedAps]);
    assert_rejected_stat(&rep, "conflicting_duplicate_buff", "TransiencePlayer");
    // Level 20 with zero quality gives 17% cooldown recovery.
    approx_eps(rep.metrics[&CombinedAps], 1.0 / 2.574, 1e-5);

    // Preserve invalid levels for the minion diagnostic.
    const ARCHER: &str = "Metadata/Monsters/Skeletons/PlayerSummoned/SkeletonArcherPlayerSummoned";
    let minion_gem = |level_attr: &str, skill| {
        format!(
            r#"<Gem skillId="VerisiumManifestationPlayer" {level_attr}
               skillMinion="{ARCHER}"
               skillMinionSkill="{skill}" enabled="true"/>"#
        )
    };
    for raw_lv in [0u16, 999] {
        let gem = minion_gem(&format!(r#"level="{raw_lv}""#), 1);
        let xml = indented_skills(&[&gem]);
        let build = import(&xml);
        assert_eq!(build.skill_level.as_ref().map(|(_, l)| *l), Some(raw_lv));
        reject_damage(build, MinionDps, "unknown_minion_level_scaling");
    }

    let ruby = |name: &str| life_roll(name, "Ruby", 20);

    // Reject the mismatched armour and the jewel on a Strength node independently.
    let xml_bad_slots = bolt_items(
        &socket_tree(7218, &[2]),
        &[
            &item_roll("NORMAL", &["Iron Greaves", "Armour: 57"], &[]),
            &ruby("Test Jewel"),
        ],
        &equipped_slots(&[("Helmet", 1)]),
    );
    // Level 50 Witch, 7 Strength. The level-one pools already include one increment.
    let witch_life = 630.;
    let mut grow = import(&witch_xml(&[EMPTY_TREE, EMPTY_ITEMS]));
    for (level, life, mana) in [(1, 42., 64.), (50, witch_life, 260.), (51, 642., 264.)] {
        grow.level = level;
        let r = eval_pack(&pack, grow.clone(), &[MaxLife, MaxMana]);
        approx(r.metrics[&MaxLife], life);
        approx(r.metrics[&MaxMana], mana);
    }
    // The attribute choice uses a fixed +5 even when the display parameter is 2.
    grow.allocated_passives.push(3251);
    grow.passive_attribute_choices.push((3251, "int".into()));
    approx(eval_pack(&pack, grow, &[MaxMana]).metrics[&MaxMana], 274.);
    let rep = eval_xml(&xml_bad_slots, &[Armour, MaxLife]);
    assert!(!rep.complete);
    approx_eps(rep.metrics[&Armour], 0.0, 1e-9);
    // Only node 7218 contributes to the level 50 Witch baseline.
    approx(rep.metrics[&MaxLife], witch_life + 16.);
    assert_reason(&rep, "slot_mismatch");
    assert_reason(&rep, "non_jewel_socket_node");

    // Spaces around the equals sign are valid XML.
    let xml_ws_dis =
        bolt_with(r#"<Gem skillId="SupportAddedChaosDamagePlayer" level="1" enabled = "false"/>"#);
    let disabled = import(&xml_ws_dis);
    assert!(disabled.linked_supports.is_empty());
    let unlinked = complete_metrics(eval_dps(disabled));
    approx(unlinked[&CombinedDps], BOLT_DPS);

    let xml_ws_lv = witch_skills(&[&minion_gem(r#"level = "999""#, 1)]);
    let rep = eval_xml(&xml_ws_lv, &[MinionDps]);
    assert!(!rep.complete);
    approx_eps(rep.metrics[&MinionDps], 0.0, 1e-9);

    // Overflowing `skillMinionSkill="999"` must fail closed, never fall back to 1.
    let xml_ms999 = witch_skills(&[&minion_gem(r#"level="20""#, 999)]);
    reject_damage(import(&xml_ms999), MinionDps, "invalid_minion_skill_index");

    // Invalid supports leave the unmodified damage intact.
    for bad_slv in [0u16, 999] {
        let support =
            format!(r#"<Gem skillId="SupportAddedChaosDamagePlayer" level="{bad_slv}"/>"#);
        let xml = indent_xml(bolt_with(&support));
        reject_metric(&xml, CombinedDps, BOLT_DPS, "unknown_support_level");
    }

    // Check the slot, node type and socket identity separately.
    let charm = item_roll("NORMAL", &["Charm Bounty"], &["+20 to maximum Life"]);
    let xml_charm_gem = witch_gear(EMPTY_TREE, &bolt, &equipped_item("Charm 1", &charm));
    reject_life(&xml_charm_gem, witch_life, "slot_mismatch");

    let xml_slot_jewel = bolt_items(
        r#"<Tree activeSpec="1"><Spec nodes="7218"><Sockets/></Spec></Tree>"#,
        &[&ruby("Test Jewel")],
        &single_slot("Jewel 7218", 1),
    );
    reject_life(&xml_slot_jewel, witch_life + 16., "non_jewel_socket_node");

    let xml_dup_sock = bolt_items(
        &socket_tree(344, &[1, 2]),
        &[&ruby("First Jewel"), &ruby("Second Jewel")],
        r#"<ItemSet id="1"/>"#,
    );
    reject_life(&xml_dup_sock, witch_life + 20., "duplicate_jewel_socket");

    for (disabled, bad_level) in [
        // Ignore markup inside quoted attributes and comments.
        (
            r#"<Gem skillId="SupportAddedChaosDamagePlayer" level="1" nameSpec="a > b" enabled="false"/>
          <!-- <Gem skillId="SupportAddedChaosDamagePlayer" level="1" enabled="true"/> -->"#,
            r#"<Gem skillId="SupportAddedChaosDamagePlayer" nameSpec="a > b" level="999" enabled="true"/>"#,
        ),
        // Decode entities only after finding the end of the attribute.
        (
            r#"<Gem skillId="SupportAddedChaosDamagePlayer" level="1" nameSpec='Bob&apos;s > gem' enabled='false'/>"#,
            r#"<Gem skillId="SupportAddedChaosDamagePlayer" nameSpec='Bob&apos;s > gem' level='999'/>"#,
        ),
    ] {
        check_base_bolt(&bolt_with(disabled));
        let xml = bolt_with(bad_level);
        reject_metric(&xml, CombinedDps, BOLT_DPS, "unknown_support_level");
    }

    // Overflowing `statSetIndex` (`256`, `999`) must fail closed, while `"nil"` succeeds.
    let indexed_bolt = |index: &str| {
        format!(
            r#"<Gem skillId="LightningBoltPlayer" level="20" statSetIndex="{index}" enabled="true"/>"#
        )
    };
    for bad_ssi in ["256", "999"] {
        let xml = indented_skills(&[&indexed_bolt(bad_ssi)]);
        reject_damage(import(&xml), CombinedDps, "invalid_skill_set_index");
    }
    check_base_bolt(&witch_skills(&[&indexed_bolt("nil")]));

    // One jewel can appear in both XML sections only if they name the same node.
    let shared_jewel = ruby("Shared Jewel");
    let jewel_xml = |extra_socket: &str, slots: &str| {
        let tree = format!(
            r#"<Tree activeSpec="1"><Spec nodes="344,2491"><Sockets><Socket nodeId="344" itemId="1"/>{extra_socket}</Sockets></Spec></Tree>"#
        );
        let set = format!(r#"<ItemSet id="1">{slots}</ItemSet>"#);
        indent_xml(bolt_items(&tree, &[&shared_jewel], &set))
    };
    for (socket, slot) in [
        (r#"<Socket nodeId="2491" itemId="1"/>"#, ""),
        ("", &slot_xml("Jewel 2491", 1)),
    ] {
        let xml = jewel_xml(socket, slot);
        reject_life(&xml, witch_life + 20., "duplicate_item_ref");
    }
    let same_node = jewel_xml("", &slot_xml("Jewel 344", 1));
    check_metric(&same_node, MaxLife, witch_life + 20.);

    // Comments, CDATA and processing instructions cannot inject gems or modifiers.
    let hidden = r#"<Gem skillId="SupportAddedChaosDamagePlayer" level="1"/>"#;
    let xml_comment_cdata = jewel_build(
        &format!(
            "{bolt}
          <![CDATA[other > {hidden}]]>
          <?pi {hidden} ?>"
        ),
        "Rarity: RARE
Commented Jewel
Ruby
Implicits: 0<!--
+40 to maximum Life
Implicits: 0--><?pi +50 to maximum Life ?>
+20 to maximum Life",
    );
    let rep = eval_xml(&xml_comment_cdata, &[CombinedDps, MaxLife]);
    assert_complete(&rep);
    approx(rep.metrics[&CombinedDps], BOLT_DPS);
    approx(rep.metrics[&MaxLife], witch_life + 20.);

    let unequipped = |skills: &str| witch_xml(&[skills, EMPTY_ITEMS]);
    let one_skill = |gems: &str| format!("<Skills><Skill>{gems}</Skill></Skills>");
    let bare_gems = |gems: &str| unequipped(&one_skill(gems));
    let bolt_skills = one_skill(BOLT_GEM);
    // Closing tag whitespace must keep the next disabled group isolated.
    for close_tag in ["</Skill >", "</Skill\n>"] {
        let xml_close_ws = unequipped(&format!(
            r#"<Skills>
        <Skill>
          {BOLT_GEM}
        {close_tag}
        <Skill enabled="false">
          {CHAOS_GEM}
        </Skill>
      </Skills>"#
        ));
        check_base_bolt(&xml_close_ws);
    }

    // Self-closing `<Item id="1"/>` must NOT steal `<Item id="2">` content.
    let jewel = ruby("Jewel");
    let items = raw_items_xml(&[
        r#"<Item id="1"/>"#,
        &format!("<Item id=\"2\">{jewel}\n        </Item>"),
        r#"<ItemSet id="1"/>"#,
    ]);
    let xml_self_close_item = witch_xml(&[&jewel_tree, &bolt_skills, &items]);
    reject_life(&xml_self_close_item, witch_life, "missing_item_ref");

    // Unclosed XML comments, CDATA, and PIs inside `<Skill>` must return Err.
    for opener in ["<!--", "<![CDATA[", "<?pi "] {
        let gems = format!("{BOLT_GEM}{opener}{CHAOS_GEM}");
        reject_xml(&bare_gems(&gems));
    }

    // The active item set determines the weapon set in either document order.
    let both_orders = |a: &str, b: &str| [format!("{a}{b}"), format!("{b}{a}")];
    for sets in both_orders(
        r#"<ItemSet id="1" weaponSet="1"/>"#,
        r#"<ItemSet id="2" weaponSet="2"/>"#,
    ) {
        let xml_ws = witch_xml(&[
            &format!(
                r#"<Skills>
        <Skill enabled="true">{BOLT_GEM}</Skill>
        <Skill enabled="true" set1="false" set2="true">
          <Gem skillId="ElementalWeaknessPlayer" level="20"/>
        </Skill>
      </Skills>"#
            ),
            &format!(r#"<Items activeItemSet="2">{sets}</Items>"#),
        ]);
        check_metric(&xml_ws, CombinedDps, 612.15);
    }

    // Decode item IDs before detecting duplicates. Neither item may apply.
    let inline_item = |id: &str, name: &str, base: &str, life| {
        let roll = life_roll(name, base, life);
        format!(r#"<Item id="{id}">{roll}</Item>"#)
    };
    for (id_a, life_a, id_b, life_b) in [("1", 20, "&#49;", 40), ("&#49;", 40, "1", 20)] {
        let jewel_a = inline_item(id_a, "Jewel A", "Ruby", life_a);
        let jewel_b = inline_item(id_b, "Jewel B", "Ruby", life_b);
        let gear = raw_items_xml(&[jewel_a.as_str(), &jewel_b, r#"<ItemSet id="1"/>"#]);
        let xml_dup_id = witch_xml(&[&jewel_tree, &bolt_skills, &gear]);
        reject_life(&xml_dup_id, witch_life, "duplicate_item_id");
    }

    // Accept padded numeric references and reject undefined or illegal entities.
    for dis in ["&#000000000000102;alse", "&#x0000000000066;alse"] {
        let xml_ent = unequipped(&format!(
            r#"<Skills><Skill>
        {BOLT_GEM}
        <Gem skillId="SupportAddedChaosDamagePlayer" enabled="{dis}"/>
      </Skill></Skills>"#
        ));
        check_base_bolt(&xml_ent);
    }
    for bad_ent in ["&bogus;", "&#0;"] {
        let gem = format!(r#"<Gem skillId="LightningBoltPlayer" nameSpec="{bad_ent}"/>"#);
        reject_xml(&bare_gems(&gem));
    }

    // Conflicting attribute overrides cancel in either order.
    for ovs in both_orders(
        r#"<AttributeOverride strNodes="168"/>"#,
        r#"<AttributeOverride intNodes="168"/>"#,
    ) {
        let tree = format!(
            r#"<Tree activeSpec="1"><Spec nodes="168"><Overrides>{ovs}</Overrides></Spec></Tree>"#
        );
        let xml_mo = witch_xml(&[&tree, &bolt_skills, EMPTY_ITEMS]);
        let rep = eval_xml(&xml_mo, &[MaxLife, MaxMana]);
        assert!(!rep.complete);
        approx(rep.metrics[&MaxLife], witch_life);
        approx(rep.metrics[&MaxMana], 260.);
        assert_reason(&rep, "conflicting_attribute_override");
    }

    // An explicit selector must identify exactly one set or spec.
    for items in [
        r#"<Items activeItemSet="9"><ItemSet id="1"/><ItemSet id="2"/></Items>"#,
        r#"<Items activeItemSet="1"><ItemSet id="1"/><ItemSet id="1"/></Items>"#,
    ] {
        reject_xml(&witch_xml(&[items]));
    }
    for section in [
        r#"<Skills activeSkillSet="9"><SkillSet id="1"/><SkillSet id="2"/></Skills>"#,
        r#"<Config activeConfigSet="9"><ConfigSet id="1"/></Config>"#,
        r#"<Tree activeSpec="9"><Spec nodes="7218"/><Spec nodes="6287"/></Tree>"#,
        r#"<Tree><Spec nodes="7218"/><Spec nodes="6287"/></Tree>"#,
    ] {
        reject_xml(&witch_xml(&[&format!("{section}{EMPTY_ITEMS}")]));
    }

    // Skip a main group disabled in every weapon set.
    let xml_all_sets_off = unequipped(&format!(
        r#"<Skills>
        <Skill set1="false" set2="false" set3="false">
          {BOLT_GEM}
          {CHAOS_GEM}
        </Skill>
        <Skill>
          {BOLT_GEM}
        </Skill>
      </Skills>"#,
    ));
    check_base_bolt(&xml_all_sets_off);

    // Normalize attribute whitespace and standalone carriage returns before matching slots.
    let carriage_returns = ring.replace('\n', "\r");
    for (slot_attr, item_body) in [
        ("Ring\t1", &ring),
        ("Ring\n1", &ring),
        ("Ring 1", &carriage_returns),
    ] {
        let set = single_slot(slot_attr, 1);
        let xml_ws = format!(
            "<PathOfBuilding2><Build level=\"50\" className=\"Witch\" mainSocketGroup=\"1\"/>\
             {bolt_skills}\
             <Items activeItemSet=\"1\"><Item id=\"1\">{item_body}</Item>{set}</Items></PathOfBuilding2>"
        );
        check_metric(&xml_ws, MaxLife, witch_life + 20.);
    }
    let equipped = |children: &[&str]| witch_xml(&[&bolt_skills, &raw_items_xml(children)]);
    let ring_a = inline_item("1", "Ring A", "Iron Ring", 20);
    let ring_b = inline_item("2", "Ring B", "Iron Ring", 40);
    for pair in both_orders(&slot_xml("Ring 1", 1), &slot_xml("Ring\t1", 2)) {
        let set = format!(r#"<ItemSet id="1">{pair}</ItemSet>"#);
        let xml_dup_slot = equipped(&[&ring_a, &ring_b, &set]);
        reject_life(&xml_dup_slot, witch_life, "duplicate_equip_slot");
    }
    let xml_unk_slot = equipped(&[&ring_a, &single_slot("Imaginary Slot", 1)]);
    let unknown_slot = import(&xml_unk_slot);
    assert!(has_import_issue(&unknown_slot, "unknown_equip_slot"));

    // Check XML 1.0 declarations, markup, character ranges and UTF-8 names.
    let minimal = r#"<Build level="50"/>"#;
    let document = |body: &str| format!("<PathOfBuilding2>{body}</PathOfBuilding2>");
    for declaration in [
        r#" <?xml version="1.0"?>"#,
        "<?xml?>",
        r#"<?xml version="1.0"?><?xml version="1.0"?>"#,
        r#"<?xml version="1.0" encoding="UTF-16"?>"#,
        r#"<?xml version="1.0" encoding="badEncoding"?>"#,
    ] {
        reject_xml(&format!("{declaration}{}", document(minimal)));
    }
    for markup in ["<!--a--->", "<??>", "<?1?>"] {
        reject_xml(&document(&format!("{markup}{minimal}")));
    }
    for notes in ["a]]>b", "\u{0001}", "\u{FFFE}", "<ª/>", "<µ/>", "<a²/>"] {
        reject_xml(&document(&format!("{minimal}<Notes>{notes}</Notes>")));
    }
    let witch_without_main =
        |body: &str| document(&format!(r#"<Build level="50" className="Witch"/>{body}"#));
    for (declaration, notes) in [
        ("", "<Notes><测试/></Notes>"),
        (
            r#"<?xml version="1.0" encoding="UTF-8"?>"#,
            "<Notes><a·b/><A\u{0301}/></Notes>",
        ),
        (r#"<?xml version="1.0" encoding="utf-8"?>"#, ""),
    ] {
        let doc = witch_without_main(&format!("{notes}{bolt_skills}{EMPTY_ITEMS}"));
        check_base_bolt(&format!("{declaration}{doc}"));
    }

    // Malformed gem attributes and zero indices must leave diagnostics.
    for (attribute, reason) in [
        (r#"quality="abc""#, "invalid_gem_quality"),
        (r#"quality="-1""#, "invalid_gem_quality"),
        (r#"quality="65536""#, "invalid_gem_quality"),
        (r#"corruptLevel="abc""#, "invalid_gem_corrupt_level"),
        (r#"corrupted="abc""#, "invalid_gem_corruption"),
    ] {
        let bolt = format!(r#"<Gem skillId="LightningBoltPlayer" level="20" {attribute}/>"#);
        let rep = eval_xml(&bare_gems(&bolt), &[CombinedDps]);
        assert_reason(&rep, reason);
    }
    let bad_support = format!(
        r#"{BOLT_GEM}<Gem skillId="SupportAddedChaosDamagePlayer" level="1" enabled="bogus"/>"#
    );
    let rep = eval_xml(&bare_gems(&bad_support), &[CombinedDps]);
    assert_reason(&rep, "invalid_gem_enabled");
    approx(rep.metrics[&CombinedDps], BOLT_DPS);

    let xml_zero_idx = format!(
        r#"<PathOfBuilding2>
      <Build level="50" className="Witch" mainSocketGroup="0"/>
      <Skills><Skill mainActiveSkill="0">{BOLT_GEM}</Skill></Skills>
      {EMPTY_ITEMS}
    </PathOfBuilding2>"#
    );
    let zero_indices = import(&xml_zero_idx);
    assert!(
        has_import_issue(&zero_indices, "invalid_main_socket_group")
            && has_import_issue(&zero_indices, "invalid_main_active_skill")
    );

    // Reject ambiguous sets and selectors on empty sections.
    let indented_body =
        |sections: &[&str]| format!("\n          {}", sections.join("\n          "));
    let two_skills = format!(
        r#"<Skills><SkillSet id="1"><Skill>{BOLT_GEM}</Skill></SkillSet>
                  <SkillSet id="2"><Skill>{BOLT_GEM}</Skill></SkillSet></Skills>"#
    );
    let two_configs = r#"<Config><ConfigSet id="1"/><ConfigSet id="2"/></Config>"#;
    let two_items = r#"<Items><ItemSet id="1"/><ItemSet id="2"/></Items>"#;
    for body in [
        &indented_body(&[&two_skills, EMPTY_ITEMS]),
        &indented_body(&[&bolt_skills, two_configs, EMPTY_ITEMS]),
        &indented_body(&[&bolt_skills, two_items]),
        r#"<Items activeItemSet="9"/>"#,
        r#"<Skills activeSkillSet="9"/>"#,
        r#"<Config activeConfigSet="9"/>"#,
    ] {
        reject_xml(&witch_without_main(body));
    }

    // Resolve set 3 explicitly, keep empty sets empty and ignore inactive duplicates.
    let sword_a = inline_item("1", "Sword A", "Golden Blade", 20);
    let sword_b = inline_item("2", "Sword B", "Golden Blade", 40);
    let primary = slot_xml("Weapon 1", 1);
    let third = slot_xml("Weapon 1 Set 3", 2);
    let swaps = [slot_xml("Weapon 1 Swap", 1), slot_xml("Weapon 1 Swap", 2)].concat();
    for (ws, slots, exp_life) in [
        (3, &format!("{primary}{third}"), witch_life + 40.),
        (3, &third, witch_life + 40.),
        (2, &primary, witch_life),
        (1, &format!("{primary}{swaps}"), witch_life + 20.),
    ] {
        let set = format!(r#"<ItemSet id="1" weaponSet="{ws}">{slots}</ItemSet>"#);
        let xml = equipped(&[&sword_a, &sword_b, &set]);
        check_metric(&xml, MaxLife, exp_life);
    }

    // Neither out-of-range index may select a fallback skill.
    let invalid_main = format!(
        r#"<Skills><Skill mainActiveSkill="9">
                {BOLT_GEM}
                {CHAOS_GEM}
              </Skill></Skills>"#
    );
    for (group, skills, reason) in [
        (9, &bolt_skills, "invalid_main_socket_group"),
        (1, &invalid_main, "invalid_main_active_skill"),
    ] {
        let xml = format!(
            r#"<PathOfBuilding2><Build level="50" className="Witch" mainSocketGroup="{group}"/>
              {skills}
              {EMPTY_ITEMS}</PathOfBuilding2>"#
        );
        let rep = eval_xml(&xml, &[CombinedDps]);
        assert_reason(&rep, reason);
        approx_eps(rep.metrics[&CombinedDps], 0.0, 1e-9);
    }

    let flask = inline_item("1", "Test Flask", "Lesser Life Flask", 20);
    for (slot_tag, reason) in [
        (slot_xml("FlaskFoo", 1), "unknown_equip_slot"),
        (slot_xml("Flask 999", 1), "unknown_equip_slot"),
        (r#"<Slot itemId="1"/>"#.into(), "missing_equip_slot_name"),
    ] {
        let set = format!(r#"<ItemSet id="1">{slot_tag}</ItemSet>"#);
        let items = indent_xml(raw_items_xml(&[flask.as_str(), &set]));
        let xml = witch_without_main(&indented_body(&[&bolt_skills, &items]));
        reject_life(&xml, witch_life, reason);
    }

    // Duplicate or invalid resistance inputs must leave damage unchanged.
    for (values, reason) in [
        (&["10", "50"][..], "duplicate_config_input"),
        (&["50", "10"][..], "duplicate_config_input"),
        (&["bogus"][..], "invalid_config_input"),
        (&["NaN"][..], "invalid_config_input"),
    ] {
        let inputs: String = values
            .iter()
            .map(|value| format!(r#"<Input name="enemyLightningResist" number="{value}"/>"#))
            .collect();
        let config = format!("<Config>{inputs}</Config>");
        let xml = witch_without_main(&indented_body(&[&bolt_skills, &config, EMPTY_ITEMS]));
        reject_metric(&xml, CombinedDps, BOLT_DPS, reason);
    }

    // Both supports belong to the curse group.
    let weakness = "ElementalWeaknessPlayer";
    let mut curse_build = BuildSpec {
        level: 50,
        active_buffs: vec![(weakness.into(), 18)],
        scenario: ScenarioInput {
            enemy_level: Some(82),
            enemy_resists: [0.0, 50.0, 50.0, 50.0, 0.0],
            ..Default::default()
        },
        ..skill_at_20("LightningBoltPlayer")
    };
    let metrics = &[CombinedDps, LifeRegen];
    let base = eval_pack(&pack, curse_build.clone(), metrics);
    curse_build.active_buff_supports = buff_links(&[
        (weakness, "SupportVitalityPlayerTwo"),
        (weakness, "SupportCurseEffectPlayer"),
    ]);
    let supported = eval_pack(&pack, curse_build, metrics);
    for (metric, support) in [
        (CombinedDps, "Heightened Curse"),
        (LifeRegen, "Vitality II"),
    ] {
        let before = base.metrics[&metric];
        let after = supported.metrics[&metric];
        assert!(
            after > before,
            "{support} on active_buff_supports must increase {metric:?}: base={before}, sup={after}"
        );
    }

    let with_passive = |id| BuildSpec {
        allocated_passives: vec![id],
        ..Default::default()
    };

    // Unknown thorns and hazard qualifiers cannot grant global damage.
    for pid in [20195_u32, 11015] {
        let rep = eval_dps(with_passive(pid));
        approx(rep.metrics[&CombinedDps], 225.0);
        assert!(!rep.complete, "passive {pid} must fail closed");
    }

    // Blind and support colours gate their bonuses independently.
    for (blinded, dps) in [(false, 225.0), (true, 258.75)] {
        let mut build = with_passive(4467);
        if blinded {
            activate(&mut build, ConditionKey::EnemyBlinded);
        }
        let rep = eval_dps(build);
        approx(rep.metrics[&CombinedDps], dps);
        assert_complete(&rep);
    }

    let gem_metrics = &[MaxLife, MaxMana, MovementSpeed];
    let mut gems = with_passive(32976);
    let off = eval_pack(&pack, gems.clone(), gem_metrics);
    assert_complete(&off);
    set_var(&mut gems, ScenarioVar::RedSupportsSocketed, 10.0);
    let on = eval_pack(&pack, gems, gem_metrics);
    for (rep, life) in [(off, 1000.0), (on, 1050.0)] {
        approx(rep.metrics[&MaxLife], life);
        approx(rep.metrics[&MaxMana], 300.0);
        approx(rep.metrics[&MovementSpeed], 100.0);
    }

    let red = "SupportAddedFireDamagePlayer".to_owned();
    let blue = "SupportAddedChaosDamagePlayer".to_owned();
    let mut group = lightning_bolt([]);
    group.allocated_passives = vec![32976, 5332, 30996];
    group.linked_supports.push(blue.clone());
    group.socketed_supports = vec![red.clone(); 10];
    group.socketed_supports.extend(vec![blue; 10]);
    for (extra, immunity) in [(0, 0.), (1, 1.)] {
        group.socketed_supports.extend(vec![red.clone(); extra]);
        let r = eval_pack(
            &pack,
            group.clone(),
            &[MaxLife, MaxMana, CritDamageReduction, SelfImmunityCount],
        );
        assert_complete(&r);
        approx(r.metrics[&MaxLife], 1050.);
        approx(r.metrics[&MaxMana], 315.);
        approx(r.metrics[&CritDamageReduction], 100.);
        approx(r.metrics[&SelfImmunityCount], immunity);
    }
    let metrics = &[MainHandAvgHit, CritChance];
    let before = eval_pack(&pack, group.clone(), metrics).metrics;
    group.allocated_passives.push(57819);
    let linked = complete_metrics(eval_pack(&pack, group, metrics));
    approx(linked[&MainHandAvgHit], before[&MainHandAvgHit]);
    approx(linked[&CritChance], before[&CritChance] * 1.2);
    // Distinguish unsupported passives from bonuses that leave damage unchanged.
    let rep_21453 = eval_dps(with_passive(21453));
    assert!(
        !rep_21453.complete,
        "unmodeled passive 21453 must stay incomplete"
    );
    let passive_metric = |id, metric| {
        let report = eval_pack(&pack, with_passive(id), &[CombinedDps, metric]);
        let metrics = complete_metrics(report);
        approx(metrics[&CombinedDps], 225.0);
        metrics[&metric]
    };
    approx(passive_metric(5663, MaxEnduranceCharges), 4.0);
    assert!(passive_metric(59596, EsOnBlock) > 0.0);

    // Disabling charms must override an active charm event.
    let mut charm = BuildSpec {
        base_armour: 1000.0,
        ..passive_build(
            "w3_charm",
            &[
                ("charm_defend_with_double_armour_during_effect", 1.0),
                ("charm_gain_onslaught_during_effect", 1.0),
                ("life_recovery_from_flasks_also_recovers_energy_shield", 1.0),
            ],
        )
    };
    assert_values(
        charm.clone(),
        [
            (Armour, 1000.0, 1e-6),
            (MovementSpeed, 100.0, 1e-6),
            (FlaskEsRecoveryMult, 100.0, 1e-6),
        ],
    );
    activate(&mut charm, ConditionKey::CharmActive);
    assert_values(
        charm.clone(),
        [(Armour, 2000.0, 1e-6), (MovementSpeed, 110.0, 1e-6)],
    );
    add_stat(&mut charm, "disabled", "cannot_use_charms", 1.);
    assert_values(charm, [(Armour, 1000., 1e-6), (MovementSpeed, 100., 1e-6)]);

    let xml_pfx = bolt_items(
        &jewel_tree,
        &[
            &item_roll(
                "RARE",
                &["Test Jewel", "Ruby"],
                &[
                    "{tags:resource,life}{prefix}+20 to maximum Life",
                    "{suffix}{crafted}50% increased Effect of Prefixes",
                ],
            ),
            &item_roll("NORMAL", &["Exceptional Ornate Plate", "Armour: 500"], &[]),
        ],
        &equipped_slots(&[("Body Armour", 2)]),
    );
    let rep = eval_xml(&xml_pfx, &[MaxLife, Armour]);
    assert_complete(&rep);
    approx(rep.metrics[&MaxLife], witch_life + 20. * 1.5);
    approx(rep.metrics[&Armour], 500.0);

    // Remnant and parry modifiers must leave the Rage multiplier unchanged.
    for (pid, metric) in [(21121_u32, RemnantEffectMult), (20414_u32, ParryDebuffMult)] {
        let mut b = with_passive(pid);
        set_var(&mut b, ScenarioVar::Rage, 30.0);
        let rep = eval_pack(&pack, b, &[CombinedDps, metric]);
        approx(rep.metrics[&CombinedDps], 292.5);
        assert!(
            rep.metrics[&metric] > 100.0,
            "passive {pid} must scale its dedicated metric {metric:?}: got {}",
            rep.metrics[&metric]
        );
        assert_complete(&rep);
    }

    // Squire equipment cannot grant Life to a skeleton.
    let mut skeleton = BuildSpec {
        has_squire: true,
        active_minion: Some((ARCHER.into(), 20, 1)),
        ..Default::default()
    };
    let minion_life = |build| eval_pack(&pack, build, &[MinionMaxLife]);
    let base_life = minion_life(skeleton.clone()).metrics[&MinionMaxLife];
    skeleton.packets.push(item_pkt(
        "import_squire_3_0",
        SlotKind::Armour,
        &[("base_maximum_life", 100.0, false)],
    ));
    let with_squire = minion_life(skeleton);
    approx(with_squire.metrics[&MinionMaxLife], base_life);
    assert!(!with_squire.complete);

    // A native link preview cannot claim missing group reservation inputs or arbitrary stats.
    let herald = "HeraldOfIcePlayer";
    let ice = BuildSpec {
        active_buffs: vec![level_20(herald)],
        ..Default::default()
    };
    let session = Session::open_with_pack(ice, pack.clone()).unwrap();
    for (gem, reason) in [
        ("LightningBoltPlayer", "non_support_linked_skill"),
        ("SupportAtzirisCommunionPlayer", "unmodeled_buff_support"),
        ("SupportAddedChaosDamagePlayer", "unmodeled_buff_support"),
    ] {
        let report = session.eval_patched(
            &[BuildPatch::LinkSupport {
                id: gem.into(),
                buffs: vec![herald.into()],
            }],
            &[MaxLife],
        );
        assert_rejected(&report, |u| {
            u.reason == reason && u.instance_id.0.ends_with(gem)
        });
        assert!(session.build().active_buff_supports.is_empty());
    }

    // Vitality II needs an active parent buff to grant regeneration.
    let orphan = BuildSpec {
        active_buff_supports: buff_links(&[("HeraldOfAshPlayer", "SupportVitalityPlayerTwo")]),
        ..Default::default()
    };
    let report = eval_pack(&pack, orphan, &[LifeRegen]);
    approx(report.metrics[&LifeRegen], 0.0);
    assert_reason(&report, "orphan_buff_support");
}

#[test]
fn gem_tags_and_corruption_follow_the_owner_and_level_only_once() {
    let Some((pack, dec)) = load_pack() else {
        return;
    };
    let xml = r#"<PathOfBuilding2><Build level="80" className="Witch" mainSocketGroup="1"/><Skills>
        <Skill><Gem skillId="LightningBoltPlayer" level="16" corruptLevel="1"/>
          <Gem skillId="SupportDiallasDesirePlayer" level="1"/></Skill>
        <Skill><Gem skillId="PurityOfLightningPlayer" level="16" corrupted="true" corruptLevel="0"/></Skill>
        <Skill><Gem skillId="ManaRemnantsPlayer" level="18"/></Skill>
    </Skills></PathOfBuilding2>"#;
    let (original, copy) = round_trip(&encode_pob_xml(xml), &pack, &dec);
    let mut b = copy.build;
    assert!(b.skill_corrupted && b.corrupted_buffs.contains("PurityOfLightningPlayer"));
    assert_eq!(b.skill_level, original.skill_level);
    b.scenario.apply_crit_average = false;
    b.scenario.base_resistance_penalty = 0.;
    b.packets.push(passive_pkt(
        "levels",
        &[
            ("all_skill_gem_level_+", 1.),
            ("aura_skill_gem_level_+", 1.),
            ("strength_skill_gem_level_+", 1.),
            ("corrupted_skill_gem_level_+", 1.),
            ("all_skill_gem_quality_+", 5.),
        ],
    ));
    let r = eval_pack(&pack, b, &[MainHandAvgHit, LightningRes, ManaRemnantGain]);
    assert_complete(&r);
    approx(r.metrics[&MainHandAvgHit], 297.5); // level 20 (17 + support + global + corruption)
    approx(r.metrics[&LightningRes], 43.); // level 20, 5 quality without the other group’s support
    approx(r.metrics[&ManaRemnantGain], 281.); // level 19, 5 quality
}

#[test]
fn ambiguous_config_does_not_grant_maximum_charges_or_full_mana() {
    let bad = r#"<PathOfBuilding2><Build level="80" className="Witch"/><Config>
        <Input name="conditionLowMana" boolean="true"/>
        <Input name="multiplierCurrentManaPercentage" number="101"/>
        <Input name="usePowerCharges" boolean="true"/>
        <Input name="overridePowerCharges" number="1"/><Input name="overridePowerCharges" number="2"/>
        <Input name="useFrenzyCharges" boolean="false"/><Input name="overrideFrenzyCharges" number="3"/>
    </Config></PathOfBuilding2>"#;
    let b = import_without_pack(bad).build;
    assert!(
        has_import_issue(&b, "invalid_config_input")
            && has_import_issue(&b, "duplicate_config_input")
    );
    assert!(b.scenario.conditions.contains(&ConditionKey::OnLowMana));
    assert_eq!(b.use_max_charges, [false; 3]);
    for v in [
        ScenarioVar::MissingManaPct,
        ScenarioVar::PowerCharges,
        ScenarioVar::FrenzyCharges,
    ] {
        assert!(!b.scenario.vars.contains_key(&v));
    }
}

#[test]
fn export_reimports_active_stage_and_evaluates_equivalently() {
    use pobr_core::{BuildMeta, decode_build_code};
    let Some((pack, dec)) = load_pack() else {
        return;
    };
    let xml = r#"<PathOfBuilding2>
    <Build level="90" className="Witch" ascendClassName="Witch1" mainSocketGroup="1"/>
    <Tree activeSpec="1"><Spec nodes="1433,344"><Overrides>
    <AttributeOverride strNodes="1433"/><VariantOverride nodeId="9" effectId="2"/>
    </Overrides><Sockets><Socket nodeId="344" itemId="2"/></Sockets></Spec></Tree>
    <Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Withered Wand
Quality: 18</Item><Item id="3">Rarity: NORMAL
Ruby Ring</Item><Item id="2">Rarity: RARE
A &amp; B
Ruby
Implicits: 0
+10 to Strength</Item><ItemSet id="1" weaponSet="2"><Slot name="Weapon 1 Swap" itemId="1"/><Slot name="Ring 2" itemId="3"/></ItemSet></Items>
    <Skills><Skill><Gem skillId="FireballPlayer" level="20" quality="13"/>
    <Gem skillId="SupportAcrimonyPlayer" level="2"/></Skill>
    <Skill><Gem skillId="HeraldOfAshPlayer" level="16" quality="7"/></Skill></Skills>
    <Config><Input name="enemyArmour" number="3000"/><Input name="conditionMoving" boolean="true"/>
    <Input name="conditionTriggeredSkillRecently" boolean="true"/>
    <Input name="conditionBlockedAttackRecently" boolean="true"/>
    <Input name="conditionEnemyArmourBroken" boolean="true"/><Input name="multiplierArmourBreak" number="75"/>
    <Input name="overridePowerCharges" number="2"/><Input name="usePowerCharges" boolean="true"/>
    <Input name="useFrenzyCharges" boolean="true"/><Input name="overrideFrenzyCharges" number="0"/>
    <Input name="useEnduranceCharges" boolean="true"/><Input name="multiplierCurrentManaPercentage" number="63.5"/>
    <Input name="reservedNightguard" number="120"/>
    <Input name="multiplierRage" number="12"/></Config></PathOfBuilding2>"#;
    let unknown = xml.replace("+10 to Strength", "+999 Imaginary Unicorn Power");
    let (unknown, copy) = round_trip(&encode_pob_xml(&unknown), &pack, &dec);
    assert_eq!(unknown.import_unsupported.len(), 1);
    assert_eq!(copy.build.import_unsupported, unknown.import_unsupported);
    let original = encode_pob_xml(xml);
    let (mut build, reimported) = round_trip(&original, &pack, &dec);
    let direct_meta = reimported.meta.unwrap();
    let sc = &reimported.build.scenario;
    assert!(sc.conditions.contains(&ConditionKey::EnemyArmourBroken));
    assert!(sc.conditions.contains(&ConditionKey::BlockedRecently));
    assert_eq!(sc.vars[&ScenarioVar::EnemyArmourRemoved], 75.);
    for b in [&build, &reimported.build] {
        assert!(
            b.scenario
                .conditions
                .contains(&ConditionKey::TriggeredSkillRecently)
        );
        assert_eq!(b.use_max_charges, [false, false, true]);
        for (k, v) in [
            (ScenarioVar::MissingManaPct, 36.5),
            (ScenarioVar::ReservedNightguard, 120.),
            (ScenarioVar::PowerCharges, 2.),
            (ScenarioVar::FrenzyCharges, 0.),
            (ScenarioVar::EnduranceCharges, 3.),
        ] {
            approx(b.scenario.vars[&k], v);
        }
    }
    assert_eq!(direct_meta.active_weapon_set, 2);
    assert_eq!(direct_meta.slot_item_ids.len(), 3);
    assert_eq!(direct_meta.slot_item_ids["Jewel 344"], "2");
    assert!(
        direct_meta.vault_items[&direct_meta.slot_item_ids["Weapon 1 Swap"]]
            .contains("Withered Wand")
    );
    assert_eq!(
        reimported.build.allocated_passives,
        build.allocated_passives
    );
    let raw = decode_build_code(&original).unwrap().raw_items;
    build.base_life += 77.0;
    build.scenario.enemy_accuracy = Some(1377.0);
    set_var(&mut build, ScenarioVar::PowerCharges, 5.0);
    activate(&mut build, ConditionKey::OnFullEs);
    let notes = "中文 & <英文> \"quotes\"\nsecond line";
    let meta = BuildMeta {
        ascendancy_name: "Witch1".into(),
        notes: notes.into(),
        items: vec![
            ("Jewel 344".into(), raw[2].clone()),
            ("Ring 2".into(), raw[1].clone()),
        ],
        weapon_set_nodes: [vec![4], vec![1433], vec![9]],
        ..Default::default()
    };
    let document = BuildDocument {
        build: build.clone(),
        meta,
    };
    let code = export_build_code(document, &pack, None, &dec).unwrap();
    assert!(
        code.bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
    );
    let decoded = decode_build_code(&code).unwrap();
    assert_eq!(decoded.notes, notes);
    assert_eq!(decoded.passive_nodes, [1433, 344, 4, 9]);
    assert_eq!(decoded.ascendancy_name, "Witch1");
    assert_eq!(decoded.raw_items.len(), 3);
    assert!(decoded.raw_items.contains(&raw[2]));
    let copy = import_build_code(&code, Some(&pack), Some(&dec))
        .unwrap()
        .build;
    assert_eq!(copy, build);
    let metrics = [MaxLife, MaxMana, CombinedDps, FireRes];
    let eval = |b| eval_pack(&pack, b, &metrics).metrics;
    let expected = eval(build);
    assert!(expected[&CombinedDps] > 0.0);
    assert_eq!(eval(copy), expected);
}

#[test]
fn wave4_stat_set_index_child_support_granted_skill_and_fake_hit_poison() {
    let Some((pack, dec)) = load_pack() else {
        return;
    };

    let select_skill = |class: &str, main, gems: &str, items: &str| {
        let skills = skill_set_xml(main, &[gems]);
        let xml = build_xml(90, class, &[EMPTY_TREE, &skills, items]);
        import_xml(&xml, &pack, &dec)
    };
    // The second stat set borrows the first set's multiplier for poison without a hit.
    let bow = item_roll("NORMAL", &["Obliterator Bow"], &[]);
    let arrow = r#"<Gem skillId="PoisonBurstArrowPlayer" level="20" quality="20" enabled="true" statSetIndex="nil">
            <StatSetIndex grantedEffect="PoisonBurstArrowPlayer" index="2"/>
          </Gem>"#;
    let gear = equipped_item("Weapon 1", &bow);
    let poison = select_skill("Ranger", 1, arrow, &gear).build;
    assert_eq!(poison.skill_level, Some(level_20("PoisonBurstArrowPlayer")));
    assert_eq!(poison.skill_set_index, 1);
    let rep_pba = eval_pack(
        &pack,
        poison.clone(),
        &[MainHandAvgHit, PoisonDps, CombinedDps],
    );
    approx_eps(rep_pba.metrics[&MainHandAvgHit], 0.0, 1e-9);
    // Expected poison damage is about 70 * 2.74 * 1.05 * 0.20 * 1.1.
    assert!(
        rep_pba.metrics[&PoisonDps] > 40.0,
        "PoisonBurstArrow Set 2 must deal poison DPS via Set 0 base_multiplier, got {}",
        rep_pba.metrics[&PoisonDps]
    );
    approx(rep_pba.metrics[&CombinedDps], rep_pba.metrics[&PoisonDps]);
    assert_no_unsupported_stat(&rep_pba, "poison_duration_+%");
    let mut evasive = poison.clone();
    evasive.scenario.enemy_evasion = Some(50_000.);
    let cloud = eval_pack(&pack, evasive, &[MainHandAvgHit, PoisonDps]);
    approx(cloud.metrics[&PoisonDps], rep_pba.metrics[&PoisonDps]);
    approx(cloud.metrics[&MainHandAvgHit], 0.);
    let mut extended = poison;
    extended.packets.push(passive_pkt(
        "duration",
        &[
            ("poison_duration_+%_per_poison_applied_recently", 10.),
            ("skill_effect_duration_+%", 20.),
        ],
    ));
    set_var(&mut extended, ScenarioVar::PoisonsAppliedRecently, 12.);
    link_main_support(&mut extended, "SupportSwiftAfflictionPlayerTwo");
    let r = eval_pack(&pack, extended, &[PoisonDps]);
    approx(r.skill_use["poison_duration_seconds"], 4. * 2.2 * 0.9);

    // Despair stays active while its granted explosion triggers twice per 250 ms.
    let despair = |main, support: &str| {
        let gems = supported_gems("DespairPlayer", Some(20), support);
        select_skill("Witch", main, &gems, EMPTY_ITEMS).build
    };
    let triggered = despair(2, "SupportDoedresUndoingPlayer");
    assert_eq!(
        triggered.skill_level,
        Some(level_20("ChaosFrogExplosionPlayer"))
    );
    assert!(
        triggered
            .active_buffs
            .iter()
            .any(|(id, _)| id == "DespairPlayer")
    );
    let run = |b| eval_pack(&pack, b, &[CombinedAps, MainHandAvgHit, CombinedDps]);
    let rep_d = run(triggered.clone());
    let curse = &rep_d.buff_stats["DespairPlayer"];
    approx(curse["spawn_limit"], 8.);
    approx(curse["spawn_interval_seconds"], 0.25);
    approx(rep_d.metrics[&CombinedAps], 8.0);
    assert_eq!(triggered.skill_quality, 0);
    let base_hit = rep_d.metrics[&MainHandAvgHit];
    assert!(base_hit > 200.0);
    approx(rep_d.metrics[&CombinedDps], base_hit * 8.0);

    let mut boosted = triggered.clone();
    add_stat(&mut boosted, "level", "curse_skill_gem_level_+", 1.);
    let mut higher = triggered.clone();
    higher.skill_level.as_mut().unwrap().1 += 1;
    higher.active_buffs[0].1 += 1;
    let hit = run(boosted).metrics[&MainHandAvgHit];
    assert!(hit > base_hit);
    approx(hit, run(higher).metrics[&MainHandAvgHit]);
    let mut sibling = triggered.clone();
    sibling.skill_level = Some(level_20("DoomBlastPlayerTwo"));
    link_main_support(&mut sibling, "SupportImpendingDoomTwoPlayer");
    let other = run(sibling);
    assert_ne!(other.metrics[&CombinedAps], 8.);
    approx(other.buff_stats["DespairPlayer"]["duration_mult"], 40.);
    let mut detached = triggered;
    detached.linked_supports.clear();
    assert_reason(&run(detached), "invalid_skill_grant");

    for (support, expected) in [
        (
            "SupportManaFlarePlayer",
            Some("TriggeredManaFlareAttackPlayer"),
        ),
        ("SupportDoedresUndoingPlayer", None),
    ] {
        let build = despair(3, support);
        assert_eq!(
            build.skill_level.as_ref().map(|(id, _)| id.as_str()),
            expected
        );
        assert_eq!(
            has_import_issue(&build, "invalid_main_active_skill"),
            expected.is_none()
        );
    }
    let invalid = despair(2, "SupportExecutePlayerThree");
    assert!(invalid.skill_level.is_none());
    assert!(has_import_issue(&invalid, "invalid_main_active_skill"));

    // Spellslinger counts the meta gem when selecting the main skill.
    let gems = [
        gem_xml("MetaSpellslingerPlayer", 1),
        gem_xml("FrostBombPlayer", 20),
        gem_xml("ArcPlayer", 20),
    ]
    .join("\n          ");
    let spellslinger = |main| select_skill("Sorceress", main, &gems, EMPTY_ITEMS);
    let imp_m = spellslinger(3);
    assert_eq!(imp_m.build.skill_level, Some(level_20("ArcPlayer")));
    let fallback = spellslinger(1);
    assert_eq!(
        fallback.build.skill_level,
        Some(level_20("FrostBombPlayer"))
    );
    assert_eq!(fallback.meta.unwrap().skill_groups[0].main_active_skill, 2);
}

#[test]
fn wave4_atziri_low_life_demon_form_breach_ingenuity_radius_jewels_and_tri_color() {
    let Some((pack, dec)) = load_pack() else {
        return;
    };

    // Reserve Life with four buffs and equip a mirrored ring plus three jewel colours.
    let communion = |buff| supported_gems(buff, None, "SupportAtzirisCommunionPlayer");
    let tree = r#"<Tree activeSpec="1"><Spec nodes="32763,52216,32683,19955">
        <Sockets>
          <Socket nodeId="32763" itemId="5"/>
          <Socket nodeId="52216" itemId="6"/>
        </Sockets>
      </Spec></Tree>"#;
    let skills = skill_set_xml(
        1,
        &[
            &supported_gems("IceShotPlayer", Some(20), "SupportExecutePlayerThree"),
            &communion("HeraldOfIcePlayer"),
            &communion("HeraldOfThunderPlayer"),
            &communion("GhostDancePlayer"),
            &communion("WindDancerPlayer"),
            &gem_xml("IntoTheBreachPlayer", 20),
        ],
    );
    let items = item_set_xml(
        &[
            &item_roll(
                "RARE",
                &["Test Bow", "Warmonger Bow", "Quality: 20"],
                &["Adds 100 to 100 Physical Damage"],
            ),
            &life_roll("Test Ring", "Ruby Ring", 100),
            &item_roll(
                "UNIQUE",
                &["Kalandra's Touch", "Ring"],
                &["Reflects opposite Ring"],
            ),
            &item_roll(
                "UNIQUE",
                &["Ingenuity", "Utility Belt"],
                &[
                    "25% increased bonuses gained from left Equipped Ring",
                    "50% increased bonuses gained from right Equipped Ring",
                ],
            ),
            &item_roll(
                "UNIQUE",
                &["Against the Darkness", "Time-Lost Diamond", "Radius: Small"],
                &[
                    "Notable Passive Skills in Radius also grant Gain 4% of Damage as Extra Fire Damage",
                ],
            ),
            &item_roll(
                "UNIQUE",
                &["From Nothing", "Diamond"],
                &[
                    "Passives in Radius of Chaos Inoculation can be Allocated",
                    "without being connected to your tree",
                ],
            ),
            &life_roll("Red Gem", "Ruby", 10),
            &life_roll("Green Gem", "Emerald", 10),
            &life_roll("Blue Gem", "Sapphire", 10),
            &item_roll("MAGIC", &["Abundant Ultimate Life Flask"], &[]),
        ],
        r#"<ItemSet id="1">
          <Slot name="Weapon 1" itemId="1"/>
          <Slot name="Ring 1" itemId="2"/>
          <Slot name="Ring 2" itemId="3"/>
          <Slot name="Belt" itemId="4"/>
          <Slot name="Flask 1" itemId="10" active="true"/>
          <Slot name="Body Armour Jewel Socket 1" itemId="7"/>
          <Slot name="Body Armour Jewel Socket 2" itemId="8"/>
          <Slot name="Body Armour Jewel Socket 3" itemId="9"/>
        </ItemSet>"#,
    );
    let xml = build_xml(90, "Ranger", &[tree, &skills, &items]);
    let import = |xml: &str| import_xml(xml, &pack, &dec).build;
    let build = import(&xml);
    // From Nothing is structural. Only Against the Darkness adds a radius grant.
    assert!(
        !has_import_issue(&build, "unmatched_item_line"),
        "unexpected unmatched_item_line: {:?}",
        build.import_unsupported
    );
    assert_eq!(build.radius_jewel_grants.len(), 1);
    let radius = "Radius: Small\nImplicits: 0";
    let upgrade = format!(
        "{radius}
Upgrades Radius to Medium
22% increased Effect of Notable Passive Skills in Radius"
    );
    let upgraded = xml.replace(radius, &upgrade);
    let jewel = import(&upgraded);
    let implicit = import(&upgraded.replace("Radius: Small\n", ""));
    assert_eq!(implicit.radius_jewel_grants, jewel.radius_jewel_grants);
    assert_eq!(jewel.radius_jewel_grants.len(), 2);
    assert!(jewel.radius_jewel_grants.iter().all(|g| g.1 == 966));
    let upgraded = eval_pack(&pack, jewel, &[MainHandAvgHit]);
    assert_no_unsupported_stat(&upgraded, "local_jewel_display_radius_change");
    let notable_effect = "local_jewel_notable_passive_in_radius_effect_+%";
    assert_no_unsupported_stat(&upgraded, notable_effect);
    for condition in [
        ConditionKey::DuringFlask,
        ConditionKey::UsedLifeFlaskRecently,
        ConditionKey::HasRubyEmerald,
        ConditionKey::HasEmeraldSapphire,
        ConditionKey::HasRubySapphire,
    ] {
        assert!(
            build.scenario.conditions.contains(&condition),
            "missing {condition:?}"
        );
    }
    // Ingenuity scales the original (+125) and mirrored (+150) rings separately.
    assert_item_stat(&build, 2, "base_maximum_life", 275.0);
    assert_eq!(
        build
            .equipped_bases
            .iter()
            .filter(|(_, id)| id.contains("/Rings/"))
            .count(),
        2
    );
    let (marker, src) = build
        .packets
        .iter()
        .find_map(|p| p.provenance.reflection.as_deref())
        .unwrap();
    let session = Session::open_with_pack(build.clone(), pack.clone()).unwrap();
    let both = session.eval(&[MaxLife]);
    let reflection = "local_ring_duplicate_other_ring";
    assert_no_unsupported_stat(&both, reflection);
    let life_lost = |report: &EvalReport| both.metrics[&MaxLife] - report.metrics[&MaxLife];
    let without = |id: &SourceInstanceId| {
        session.eval_patched(
            &[BuildPatch::RemovePacket {
                instance_id: id.clone(),
            }],
            &[MaxLife],
        )
    };
    for (ring, bonus) in [
        ("equipped_ring1_effect_of_bonuses_+%", 25.),
        ("equipped_ring2_effect_of_bonuses_+%", 50.),
    ] {
        let (source, _) = stat_sources(&build, ring).next().unwrap();
        approx(life_lost(&without(source)), bonus);
    }
    let no_mirror = without(marker);
    let no_source = without(src);
    assert_rejected(&no_source, |u| u.stat_id == reflection);
    approx(life_lost(&no_mirror), 150.0);
    approx(life_lost(&no_source), 275.0);

    // These comparisons require reservation costs and tree coordinates.
    let has_v4_pack = pack
        .find_skill_level("HeraldOfIcePlayer", 0, 20)
        .is_some_and(|l| l.spirit_reservation > 0)
        && pack
            .passives
            .iter()
            .any(|n| n.graph_id == 32763 && n.pos.is_some());
    if has_v4_pack {
        let mut no_atziri = build.clone();
        no_atziri.life_reserved_groups.clear();
        let mut no_atd = build.clone();
        no_atd.radius_jewel_grants.clear();
        let eval_hit = |b| eval_pack(&pack, b, &[MainHandAvgHit]).metrics[&MainHandAvgHit];
        let batch = session
            .eval_batch(
                &[vec![BuildPatch::RemoveJewel { graph_id: 32763 }]],
                &[MainHandAvgHit],
            )
            .unwrap();
        for gid in [32763, 19955] {
            let mut partial = (*pack).clone();
            partial
                .passives
                .iter_mut()
                .find(|n| n.graph_id == gid)
                .unwrap()
                .pos = None;
            let mut missing_positions = build.clone();
            missing_positions.radius_jewel_grants.push((
                32763,
                840,
                true,
                notable_effect.into(),
                10.0,
            ));
            let report = eval_pack(&Arc::new(partial), missing_positions, &[MainHandAvgHit]);
            assert!(!report.complete);
            assert_eq!(
                report
                    .coverage_gate
                    .unsupported
                    .iter()
                    .filter(|u| u.reason == "missing_passive_positions")
                    .count(),
                2
            );
        }
        let [hit_full, hit_no_ll, hit_no_atd] = [build, no_atziri, no_atd].map(eval_hit);
        approx(batch.metric(0, 0), hit_no_atd);
        // Execute III grants 30% more damage on low Life.
        approx_eps(hit_full / hit_no_ll, 1.30, 1e-3);
        // Endless Blizzard (19955) lies within 840 units of socket 32763.
        assert!(
            hit_full > hit_no_atd,
            "Against the Darkness must boost hit: {hit_no_atd} -> {hit_full}"
        );
    }

    // Demon Form defaults to ten stacks unless Chaos Inoculation blocks it.
    let make_df = |in_df: bool, ci: bool, stacks: Option<f64>| {
        let mut b = skill_at_20("ArcPlayer");
        if in_df {
            b.active_buffs.push(level_20("DemonFormPlayer"));
        }
        if let Some(n) = stacks {
            set_var(&mut b, ScenarioVar::DemonFlameStacks, n);
            add_stat(&mut b, "cap", "max_demon_form_stacks", 10.);
        }
        if ci {
            add_stat(&mut b, "ci", "keystone_chaos_inoculation", 1.0);
        }
        eval_pack(&pack, b, &[MainHandAvgHit, CombinedAps])
    };
    let without_form = make_df(false, false, None).metrics;
    let with_form = make_df(true, false, None).metrics;
    let with_ci = make_df(true, true, None).metrics;
    assert!(with_form[&MainHandAvgHit] > without_form[&MainHandAvgHit] * 1.25);
    assert!(with_form[&CombinedAps] > without_form[&CombinedAps] * 1.20);
    approx(with_ci[&MainHandAvgHit], without_form[&MainHandAvgHit]);

    let capped = make_df(true, false, Some(15.));
    assert_eq!(capped.metrics, with_form);
    let form = &capped.buff_stats["DemonFormPlayer"];
    approx(form["cooldown_after_form_seconds"], 15.);
    approx(form["life_loss_per_second"], 1112. / 6.);
    approx(form["net_life_per_second"], -1112. / 6.);
    assert_no_unsupported_stat(&capped, "max_demon_form_stacks");
    assert_eq!(
        make_df(true, false, Some(0.)).metrics[&MainHandAvgHit],
        without_form[&MainHandAvgHit]
    );

    // Twister hits once per 0.66 seconds independently of attack speed.
    let tw = eval_pack(
        &pack,
        BuildSpec {
            weapons: vec![main_hand(100., 2.0, 5.0)],
            ..skill_at_20("TwisterPlayer")
        },
        &[MainHandAvgHit, CombinedAps, CombinedDps],
    );
    let eff_rate = tw.metrics[&CombinedDps] / tw.metrics[&MainHandAvgHit];
    assert!(
        (eff_rate - tw.metrics[&CombinedAps]).abs() > 0.1,
        "Twister hit_rate_override must decouple hit_dps rate ({eff_rate}) from cast APS ({})",
        tw.metrics[&CombinedAps]
    );
}

#[test]
fn wave4_mystic_attunement_arcane_archery_phylactery_and_timelost_radius_effect() {
    let Some((pack, dec)) = load_pack() else {
        return;
    };
    let passive_with = |stat: &str| {
        pack.passives
            .iter()
            .find(|n| n.stats.iter().any(|(s, _)| s == stat))
            .map(|n| n.graph_id)
    };
    let mystic = "equipped_jewellery_effect_of_bonuses_+%";
    let archery = "keystone_arcane_archery";
    let (Some(mystic_id), Some(aa_id)) = (passive_with(mystic), passive_with(archery)) else {
        return;
    };
    let tree = format!(r#"<Tree activeSpec="1"><Spec nodes="{mystic_id},{aa_id}"/></Tree>"#);
    let skills = skill_set_xml(1, &[&gem_xml("ArcPlayer", 20)]);
    let config = r#"<Config activeConfigSet="1"><ConfigSet id="1">
        <Input name="multiplierTailwind" number="8"/>
      </ConfigSet></Config>"#;
    let items = item_set_xml(
        &[
            &item_roll("RARE", &["Test Bow", "Warmonger Bow"], &[]),
            &item_roll(
                "RARE",
                &["Test Wand", "Withered Wand"],
                &["+100 to maximum Mana"],
            ),
            &life_roll("Test Amulet", "Jade Amulet", 100),
        ],
        &equipped_slots(&[("Weapon 1", 1), ("Weapon 2", 2), ("Amulet", 3)]),
    );
    let xml = build_xml(90, "Ranger", &[&tree, &skills, config, &items]);
    let build = import_xml(&xml, &pack, &dec).build;
    // Mystic Attunement adds 25% to the amulet. Arcane Archery halves the wand's bonus.
    assert_item_stat(&build, 3, "base_maximum_life", 125.0);
    assert_item_stat(&build, 2, "base_maximum_mana", 50.0);
    let session = Session::open_with_pack(build.clone(), pack).unwrap();
    let metrics = &[MaxLife, MaxMana];
    let both = session.eval(metrics);
    for (graph_id, stat, metric, delta) in [
        (mystic_id, mystic, MaxLife, 25.),
        (aa_id, archery, MaxMana, -50.),
    ] {
        let without = session.eval_patched(&[BuildPatch::DeallocatePassive { graph_id }], metrics);
        approx(both.metrics[&metric] - without.metrics[&metric], delta);
        assert_no_unsupported_stat(&both, stat);
    }
    let tailwind = build.scenario.vars.get(&ScenarioVar::TailwindStacks);
    approx(tailwind.copied().unwrap_or(0.0), 8.0);
}

#[test]
fn import_metadata_follows_effective_skill_set_and_keeps_vault_bindings() {
    let xml = r#"<PathOfBuilding2><Build level="80" mainSocketGroup="1" className="Warrior"/>
    <Skills activeSkillSet="2"><SkillSet id="1"/><SkillSet id="2">
      <Skill enabled="false"><Gem skillId="Inactive"/></Skill>
      <Skill set1="false" set2="false" set3="true" includeInFullDPS="true" label="A &amp; B" slot="Weapon 1" source="Item">
        <Gem skillId="Disabled" enabled="false" level="7"/>
        <Gem skillId="First" level="19" corruptLevel="1" quality="17" statSetIndex="nil">
          <StatSetIndex grantedEffect="Unrelated" index="4"/>
          <StatSetIndex grantedEffect="First" index="2"/>
        </Gem><Gem skillId="SupportTest" level="3"/>
      </Skill>
    </SkillSet></Skills>
    <Tree activeSpec="2"><Spec/><Spec nodes="11,22,33">
      <WeaponSet1 nodes="11"/><WeaponSet2 nodes="22"/><WeaponSet3 nodes="33"/>
      <Sockets><Socket nodeId="344" itemId="6"/></Sockets>
    </Spec></Tree>
    <Items activeItemSet="2">
      <Item id="1">Axe</Item><Item id="2">Bow</Item><Item id="3">Wand</Item>
      <Item id="4">Shield</Item><Item id="5">Unused</Item><Item id="6">Ruby</Item>
      <ItemSet id="1"><Slot name="Helmet" itemId="5"/></ItemSet>
      <ItemSet id="2" weaponSet="1"><Slot name="Weapon 1" itemId="1"/>
        <Slot name="Weapon 1 Swap" itemId="2"/><Slot name="Weapon 1 Set 3" itemId="3"/>
        <Slot name="Weapon 2 Set 3" itemId="4"/>
      </ItemSet>
    </Items><Notes>One &amp; two</Notes></PathOfBuilding2>"#;
    let imported = import_without_pack(xml);
    assert_eq!(imported.build.allocated_passives, [33]);
    assert_eq!(imported.build.skill_level, Some(("First".into(), 20)));
    assert_eq!(imported.build.skill_set_index, 1);
    assert_eq!(
        imported.build.linked_support_levels,
        [("SupportTest".into(), 3)]
    );
    let meta = serde_json::to_value(imported.meta.unwrap()).unwrap();
    assert_eq!(meta["activeWeaponSet"], 3);
    assert_eq!(meta["mainSocketGroup"], 2);
    assert_eq!(meta["notes"], "One & two");
    assert_eq!(
        meta["weaponSetNodes"],
        serde_json::json!([[11], [22], [33]])
    );
    assert_eq!(meta["vaultItems"]["5"], "Unused");
    assert_eq!(
        meta["slotItemIds"],
        serde_json::json!({
            "Weapon 1": "1", "Weapon 1 Swap": "2", "Weapon 1 Set 3": "3",
            "Weapon 2 Set 3": "4", "Jewel 344": "6"
        })
    );
    let group = &meta["skillGroups"][1];
    assert_eq!(group["label"], "A & B");
    assert_eq!(group["includeInFullDps"], true);
    assert_eq!(group["sets"], serde_json::json!([false, false, true]));
    assert_eq!(group["gems"][0]["enabled"], false);
    assert_eq!(group["gems"][1]["statSetIndex"], 1);
    assert_eq!(group["gems"][1]["quality"], 17);
    assert_eq!(group["gems"][2]["isSupport"], true);

    let bare = r#"<PathOfBuilding2><Build/><Items useSecondWeaponSet="true">
      <Item id="1">Wand</Item><Slot name="Weapon 1 Swap" itemId="1"/>
      <Slot name="Weapon 2 Swap" itemId="1"/>
    </Items></PathOfBuilding2>"#;
    let imported = import_without_pack(bare);
    let meta = imported.meta.unwrap();
    assert_eq!(meta.active_weapon_set, 2);
    assert_eq!(meta.slot_item_ids.len(), 1);
    assert_eq!(meta.slot_item_ids["Weapon 1 Swap"], "1");
    assert!(has_import_issue(&imported.build, "duplicate_item_ref"));
}

#[test]
fn campaign_inputs_preserve_graph_native_and_incomplete_builds() {
    let import = |nodes: &str, config: &str, extra: &str| {
        let xml = format!(
            r#"<PathOfBuilding2><Build targetVersion="0_1"/><Tree><Spec nodes="{nodes}"/></Tree>
            <Config>{config}</Config>{extra}</PathOfBuilding2>"#
        );
        import_without_pack(&xml)
    };
    let defaults = import("", "", "");
    assert_eq!(defaults.summary.passive_count, 9);
    use ConditionKey::{EnemyRare, EnemyRareOrUnique, EnemyUnique};
    assert!(defaults.build.scenario.conditions.contains(&EnemyUnique));
    for name in ["None", "Pinnacle", "Boss", "Uber"] {
        let cfg = format!(
            r#"<Input name="enemyIsBoss" string="{name}"/><Input name="multiplierNearbyRareOrUniqueEnemies" number="2"/>"#
        );
        let sc = import("", &cfg, "").build.scenario;
        assert_eq!(sc.conditions.contains(&EnemyUnique), name != "None");
        assert!(!sc.conditions.contains(&EnemyRareOrUnique));
        approx(sc.vars[&ScenarioVar::NearbyRareOrUniqueEnemies], 2.);
    }
    let rare = import(
        "",
        r#"<Input name="enemyIsBoss" string="None"/><Input name="conditionEnemyRareOrUnique" boolean="true"/>"#,
        "",
    );
    assert!(rare.build.scenario.conditions.contains(&EnemyRare));
    let bad = import("", r#"<Input name="enemyIsBoss" string="bogus"/>"#, "");
    assert!(
        has_import_issue(&bad.build, "invalid_config_input")
            && !bad.build.scenario.conditions.contains(&EnemyUnique)
    );
    assert_eq!(
        import("44745,34570", "", "").build.allocated_passives,
        [44745, 34570]
    );
    let off = r#"<Input name="questAct 1ClearfellBeira" boolean="false"/>"#;
    assert_eq!(
        import("44745,34570", off, "").build.allocated_passives,
        [44745]
    );
    let all_off: String = [
        "questAct 1ClearfellBeira",
        "questAct 1FreythornKing In The Mists",
        "questAct 1Ogham ManorCandlemass",
        "questAct 2Spires of DesharSisters of Garukhan Shrine",
        "questAct 3Azak BogIgnagduk",
        "questAct 3Jiquani's MachinariumBlackjaw",
        "questAct 4Eye of HinekoraSilent Hall",
        "questInterlude 2Khari CrossingMolten Shrine",
        "questInterlude 3Kriar VillageLythara",
    ]
    .iter()
    .map(|name| format!(r#"<Input name="{name}" boolean="false"/>"#))
    .collect();
    assert!(import("", &all_off, "").build.allocated_passives.is_empty());
    let duplicate = import("", &off.repeat(2), "");
    assert_eq!(duplicate.summary.passive_count, 8);
    assert!(!duplicate.build.allocated_passives.contains(&34570));
    assert_eq!(
        duplicate.build.import_unsupported[0].reason,
        "duplicate_config_input"
    );
    let native = import("34570", off, r#"<PoBR>{"base_life":321}</PoBR>"#);
    assert!(native.meta.unwrap().has_native_inputs);
    assert_eq!(native.build.base_life, 321.0);
    assert_eq!(native.build.allocated_passives, [34570]);
    for (config, armour) in [
        ("", None),
        ("<Config/>", None),
        (
            r#"<Config><Input name="enemyArmour" number="0"/></Config>"#,
            Some(0.0),
        ),
        (
            r#"<Config><Input name="enemyArmour" number="3000"/></Config>"#,
            Some(3000.0),
        ),
    ] {
        let xml = format!("<PathOfBuilding2><Build/>{config}</PathOfBuilding2>");
        let imported = import_without_pack(&xml);
        assert_eq!(imported.summary.passive_count, 0);
        assert_eq!(imported.build.scenario.enemy_armour, armour);
    }
}

#[test]
fn corrupted_equipment_excludes_socketed_jewels_and_the_inactive_set() {
    let Some((pack, dec)) = load_pack() else {
        return;
    };
    let gear = "Rarity: NORMAL\nJade Amulet\nImplicits: 0\nTwice Corrupted";
    let jewel = "Rarity: NORMAL\nRuby\nImplicits: 0\nCorrupted";
    let other = "Rarity: NORMAL\nWithered Wand\nImplicits: 0\nCorrupted";
    let items = item_set_xml(
        &[gear, jewel, jewel, other],
        &equipped_slots(&[
            ("Amulet", 1),
            ("Body Armour Jewel Socket 1", 2),
            ("Weapon 1 Swap", 4),
        ]),
    );
    let xml = build_xml(80, "Witch", &[&socket_tree(41263, &[3]), &items]);
    let mut b = import_xml(&xml, &pack, &dec).build;
    assert_eq!(b.scenario.vars[&ScenarioVar::CorruptedItems], 1.);
    b.packets.push(passive_pkt(
        "equipped",
        &[
            ("base_spirit", 100.),
            ("spirit_+%_per_equipped_corrupted_item", 1.),
            (
                "base_chaos_damage_resistance_%_per_equipped_corrupted_item",
                2.,
            ),
        ],
    ));
    let r = eval_pack(&pack, b, &[Spirit, ChaosRes]);
    assert_complete(&r);
    approx(r.metrics[&Spirit], 101.);
    approx(r.metrics[&ChaosRes], 2.);
}

#[test]
fn campaign_rewards_do_not_count_as_small_passives_or_radius_targets() {
    let Some(pack) = common::load_pack() else {
        return;
    };
    let mut b = BuildSpec {
        // Three Spirit rewards, Candlemass, Flame Core and a small resistance passive.
        allocated_passives: vec![14354, 46213, 55625, 17386, 49123, 53123, 41263],
        ..Default::default()
    };
    let check = |b: &BuildSpec, res, life| {
        let r = eval_pack(&pack, b.clone(), &[Spirit, FireRes, ColdRes, MaxLife]);
        assert_complete(&r);
        approx(r.metrics[&Spirit], 100.);
        approx(r.metrics[&FireRes], 10. + res);
        approx(r.metrics[&ColdRes], res);
        approx(r.metrics[&MaxLife], 1020. + life);
    };
    check(&b, 3., 0.);
    b.allocated_passives.push(30115);
    check(&b, 4., 0.);
    b.radius_jewel_grants.extend([
        (
            41263,
            u16::MAX,
            false,
            "local_jewel_small_passive_in_radius_effect_+%".into(),
            50.,
        ),
        (41263, u16::MAX, false, "base_maximum_life".into(), 5.),
    ]);
    check(&b, 6., 5.);
}

#[test]
fn campaign_choices_only_replace_matched_lines_and_preserve_diagnostics() {
    let Some((pack, dec)) = load_pack() else {
        return;
    };
    let xml = r#"<PathOfBuilding2><Build level="70" className="Witch"/>
      <Config activeConfigSet="2"><ConfigSet id="1"><Input name="questFuture" string="+50 to Strength"/></ConfigSet>
      <ConfigSet id="2">
        <Input name="questAct 1ClearfellBeira" boolean="false"/>
        <Input name="questFuture" string="+3 to Intelligence"/>
        <Input name="questAct 2Valley of the TitansMedallion" string="30% increased Charm Charges Gained  +1 Charm Slot"/>
        <Input name="questAct 4Halls Of The DeadNgamahu's Test" string="+5% to Fire Resistance"/>
        <Input name="questUnknown" string="Unrecognized reward"/>
        <Input name="questAct 4Halls Of The DeadTasalio's Test" string="+5 to Intelligence"/>
        <Input name="questAct 4Halls Of The DeadTasalio's Test" string="+5% to Cold Resistance"/>
      </ConfigSet></Config>
      <Items><Item id="4">Rarity: NORMAL
Ruby Ring
Implicits: 0
+5 to Strength</Item><ItemSet id="1"><Slot name="Ring 1" itemId="4"/></ItemSet></Items>
    </PathOfBuilding2>"#;
    let imported = import_xml(xml, &pack, &dec);
    let b = &imported.build;
    assert_eq!(imported.summary.passive_count, 10);
    assert!(!b.allocated_passives.contains(&34570));
    assert!(b.allocated_passives.contains(&17386));
    assert!(!b.allocated_passives.contains(&61559));
    assert_eq!(b.passive_variant_overrides, [(22820, 59392), (7855, 47471)]);
    assert_eq!(b.packets.len(), 2);
    assert!(b.packets[0].instance_id.0.starts_with("import_item_4_"));
    assert!(b.packets[1].instance_id.0.starts_with("config_quest_"));
    assert_eq!(b.packets[1].slots[0].value, 3.0);
    assert_eq!(imported.summary.decoded_item_packets, 2);
    assert_eq!(imported.summary.unmatched_item_lines, 1);
    assert_eq!(b.import_unsupported.len(), 2);
    assert_eq!(b.import_unsupported[0].reason, "duplicate_config_input");
    assert_eq!(b.import_unsupported[1].reason, "unmatched_quest_reward");
}

#[test]
fn bounty_pays_each_item_once_for_the_skill_that_killed() {
    let Some((pack, dec)) = load_pack() else {
        return;
    };
    let charm = "Rarity: NORMAL\nThawing Charm\nImplicits: 1\nUsed when you become Frozen";
    let life = item_roll("NORMAL", &["Ultimate Life Flask"], &[]);
    let mana = item_roll("NORMAL", &["Ultimate Mana Flask"], &[]);
    let second = format!("{charm}\n20% increased Charges gained");
    let items = item_set_xml(
        &[&life, &mana, charm, &second],
        &equipped_slots(&[
            ("Flask 1", 1),
            ("Flask 2", 2),
            ("Charm 1", 3),
            ("Charm 2", 4),
        ]),
    );
    let mut b = import_xml(&build_xml(80, "Witch", &[EMPTY_TREE, &items]), &pack, &dec).build;
    let (main, linked, other) = (
        "LightningBoltPlayer",
        "HeraldOfBloodPlayer",
        "HeraldOfChayulaPlayer",
    );
    let support = "SupportBountyPlayer";
    b.skill_level = Some(level_20(main));
    b.active_buffs = [linked, other].map(level_20).into();
    b.active_buff_supports = buff_links(&[(linked, support)]);
    b.packets.push(passive_pkt(
        "gain",
        &[
            ("life_flask_charges_gained_+%", 20.),
            ("charm_charges_gained_+%", 30.),
        ],
    ));
    let eval = |b: &BuildSpec| eval_pack(&pack, b.clone(), &[CombinedDps]);
    let missing = eval(&b);
    assert_reason(&missing, "missing_scenario_input:enemy_blood_loss");
    approx(missing.buff_stats[linked]["base_charges_on_kill"], 5.);
    assert!(!missing.skill_use.contains_key("base_charges_on_kill"));
    assert!(!missing.buff_stats[other].contains_key("base_charges_on_kill"));
    set_var(&mut b, ScenarioVar::EnemyBloodLoss, 80.);
    set_var(&mut b, ScenarioVar::ConsumedDecay, 50.);
    let report = eval(&b);
    assert_complete(&report);
    assert_eq!(report.flasks.len(), 4);
    for (f, gain) in report.flasks.iter().zip([1.2, 1., 1.3, 1.5]) {
        let [now, later] = f.kill_charges[linked];
        approx(now, 5. * gain);
        approx(later, 10. * gain);
        assert_eq!(f.kill_charges.len(), 1);
        approx(f.charges_per_minute, 0.);
    }
    b.active_buff_supports.clear();
    link_main_support(&mut b, support);
    add_stat(&mut b, "cap", "charm_charges_gained_+%", 500.);
    let direct = eval(&b);
    assert_complete(&direct);
    approx(direct.metrics[&CombinedDps], report.metrics[&CombinedDps]);
    approx(direct.skill_use["base_charges_after_4s"], 10.);
    for f in &direct.flasks {
        assert!(!f.kill_charges.contains_key(linked));
        if f.charm_slot.is_some() {
            let [now, later] = f.kill_charges[main];
            approx(now + later, f64::from(f.max_charges));
        }
    }
}

#[test]
fn expended_charms_check_mana_only_on_the_selected_slots_trigger() {
    use pobr_core::{CharmEvent, ScenarioVar as V};
    let Some((pack, dec)) = load_pack() else {
        return;
    };
    let roll = "Rarity: NORMAL\nThawing Charm\nImplicits: 1\nUsed when you become Frozen";
    let items = item_set_xml(
        &[roll, roll],
        &equipped_slots(&[("Charm 1", 1), ("Charm 6", 2)]),
    );
    let mut b = import_xml(&build_xml(80, "Witch", &[EMPTY_TREE, &items]), &pack, &dec).build;
    let eval = |b: &BuildSpec| eval_pack(&pack, b.clone(), &[MaxMana]);
    b.scenario.charm_event = Some(CharmEvent::Freeze);
    set_var(&mut b, V::ExpendedCharmSlot, 6.);
    let normal = eval(&b);
    assert_complete(&normal);
    assert!(normal.flasks[0].triggered && !normal.flasks[1].triggered);
    let full = normal.flasks[1].uses_from_full;
    assert!(full > 0);

    b.allocated_passives.push(18280);
    let unknown = eval(&b);
    let cost = unknown.metrics[&MaxMana] * 0.2;
    assert_reason(&unknown, "missing_scenario_input:missing_mana_pct");
    assert!(!unknown.flasks[1].triggered);
    let mut blood = b.clone();
    add_stat(&mut blood, "blood", "keystone_blood_magic", 1.);
    let empty = eval(&blood);
    assert_complete(&empty);
    assert_eq!(empty.metrics[&MaxMana], 0.);
    assert!(!empty.flasks[1].triggered);
    b.scenario.charm_event = Some(CharmEvent::Ignite);
    let other = eval(&b);
    assert_complete(&other);
    assert!(other.flasks.iter().all(|f| !f.triggered));
    b.scenario.charm_event = Some(CharmEvent::Freeze);
    for (missing, paid) in [(0., true), (80., true), (81., false)] {
        set_var(&mut b, V::MissingManaPct, missing);
        let report = eval(&b);
        assert_complete(&report);
        let [first, last] = report.flasks.as_slice() else {
            panic!()
        };
        assert!(first.triggered && !first.on_use.contains_key("mana_spent"));
        assert_eq!((last.triggered, last.uses_from_full), (paid, full));
        approx(last.on_use["mana_if_expended"], cost);
        if paid {
            approx(last.on_use["mana_spent"], cost);
        } else {
            approx(last.on_use["mana_shortfall"], cost * 0.05);
            assert!(!last.on_use.contains_key("mana_spent"));
        }
    }
    for slot in [2., 6.5, 7.] {
        set_var(&mut b, V::ExpendedCharmSlot, slot);
        assert_reason(&eval(&b), "invalid_event_input");
    }
    set_var(&mut b, V::ExpendedCharmSlot, 6.);
    set_var(&mut b, V::MissingManaPct, 0.);
    add_stat(&mut b, "disabled", "cannot_use_charms", 1.);
    let blocked = eval(&b);
    assert_complete(&blocked);
    assert!(
        blocked
            .flasks
            .iter()
            .all(|f| !f.triggered && f.on_use.is_empty())
    );
}

#[test]
fn local_flask_rolls_and_charm_events_follow_their_own_items() {
    use pobr_core::CharmEvent;
    let Some((pack, dec)) = load_pack() else {
        return;
    };
    let rolls = [
        "Rarity: RARE
First
Ultimate Life Flask
Quality: 20
Implicits: 0
20% increased Amount Recovered
20% increased maximum Charges
50% increased Recovery rate
20% reduced Charges per use",
        &item_roll(
            "RARE",
            &["Second", "Ultimate Mana Flask"],
            &["10% increased Amount Recovered"],
        ),
        "Rarity: RARE
Third
Thawing Charm
Implicits: 1
Used when you become Frozen
20% increased Duration",
    ];
    let flask_xml = |extra: &str, slot: &str| {
        let set = format!(
            r#"{extra}<ItemSet id="1">
          <Slot name="Flask 1" itemId="1"/>
          <Slot name="Flask 2" itemId="2"/>
          <Slot name="Charm 1" itemId="3"/>
        {slot}</ItemSet>"#
        );
        let items = item_set_xml(&rolls, &set);
        format!(
            r#"<PathOfBuilding2><Build level="80" className="Witch"/>
      <Tree activeSpec="1"><Spec nodes=""/></Tree>
      {items}</PathOfBuilding2>"#
        )
    };
    let import = |xml: &str| import_xml(xml, &pack, &dec).build;
    let mut b = import(&flask_xml("", ""));
    let eval = |b: &BuildSpec| eval_pack(&pack, b.clone(), &[FlaskRecoveryMult]);
    let r = eval(&b);
    assert_complete(&r);
    assert_eq!(r.flasks.len(), 3);
    let life = r.flasks.iter().find(|f| f.life > 0.0).unwrap();
    approx(life.life, 920.0 * 1.2 * 1.2);
    approx(life.duration_seconds, 2.0);
    assert_eq!(
        (life.max_charges, life.charges_used, life.uses_from_full),
        (90, 8, 11)
    );
    let mana = r.flasks.iter().find(|f| f.mana > 0.0).unwrap();
    approx(mana.mana, 341.0);
    approx(mana.duration_seconds, 3.0);
    approx(r.metrics[&FlaskRecoveryMult], 100.0);
    let charm = r.flasks.iter().find(|f| f.trigger.is_some()).unwrap();
    approx(charm.duration_seconds, 3.6);
    assert!(!charm.triggered);

    // Two physical slots can have the same base but different local rolls.
    let extra = r#"<Item id="4">Rarity: NORMAL
Thawing Charm
Quality: 10
Implicits: 1
Used when you become Frozen</Item>"#;
    let two = flask_xml(extra, &slot_xml("Charm 6", 4));
    let pair = eval(&import(&two));
    assert_complete(&pair);
    let durations: Vec<_> = pair
        .flasks
        .iter()
        .filter(|f| f.base_id == charm.base_id)
        .map(|f| (f.charm_slot, f.duration_seconds))
        .collect();
    assert_eq!(durations, [(Some(1), 3.6), (Some(6), 3.3)]);

    let cross = two.replace(
        "20% increased Duration",
        "20% increased Duration
Recover Life equal to 40% of Mana Flask's Recovery Amount when used
Recover Mana equal to 20% of Life Flask's Recovery Amount when used
Grants a Frenzy Charge on use",
    );
    let mut linked = import(&cross);
    linked.packets.push(passive_pkt(
        "uses",
        &[
            ("charm_effect_+%", 20.),
            (
                "charms_%_chance_on_use_to_use_another_charm_without_consuming_charges",
                15.,
            ),
            ("rage_gained_on_life_flask_use", 8.),
            ("mana_recovery_from_flasks_also_recovers_life_%", 25.),
        ],
    ));
    set_var(&mut linked, ScenarioVar::Rage, 28.);
    let projected = eval_pack(
        &pack,
        linked.clone(),
        &[CharmLifeRecovery, CharmManaRecovery],
    );
    assert_complete(&projected);
    let [slot1, slot6] = [1, 6].map(|slot| {
        projected
            .flasks
            .iter()
            .find(|f| f.charm_slot == Some(slot))
            .unwrap()
    });
    approx(projected.flasks[life.base_index].on_use["rage_on_use"], 2.);
    approx(slot1.life, mana.mana * 0.4 * 1.2);
    approx(slot1.mana, life.life * 0.2 * 1.2);
    approx(slot1.on_use["frenzy_charges_per_trigger"], 1.);
    for slot in [slot1, slot6] {
        approx(slot.on_use["free_charm_chance_pct"], 15.);
        assert!(slot.charges_used > 0);
    }
    assert_eq!((slot6.life, slot6.mana), (0., 0.));
    approx(projected.metrics[&CharmLifeRecovery], slot1.life);
    approx(projected.metrics[&CharmManaRecovery], slot1.mana);
    linked.equipped_bases.retain(|(_, id)| id != &mana.base_id);
    assert_rejected_stat(
        &eval(&linked),
        "missing_flask_source",
        "charm_recover_life_equal_to_x%_of_mana_flask_recovery_amount",
    );

    let mut empowered = import(&two);
    empowered.packets.push(item_pkt(
        "chest",
        SlotKind::Armour,
        &[
            ("gain_wildwood_empowerment_bonus_per_charm", 1., false),
            ("cannot_use_charms", 1., false),
        ],
    ));
    let check_freeze = |build: &BuildSpec| {
        let report = eval(build);
        assert_complete(&report);
        approx(report.self_effects["freeze"]["duration_mult"], 25.);
        report
    };
    let r = check_freeze(&empowered);
    assert!(
        r.flasks
            .iter()
            .filter(|f| f.charm_slot.is_some())
            .all(|f| f.uses_from_full == 0)
    );
    // The unique version grants recharge chance instead of a second freeze modifier.
    for p in &mut empowered.packets {
        if let Some(c) = &mut p.provenance.charm
            && c.slot == 6
        {
            c.unique = Some(true);
        }
    }
    let unique = check_freeze(&empowered);
    approx(unique.skill_use["recharge_on_kill_pct"], 10.);
    b.scenario.charm_event = Some(CharmEvent::Freeze);
    assert!(eval(&b).flasks.iter().any(|f| f.triggered));
    b.scenario.charm_event = Some(CharmEvent::Ignite);
    assert!(!eval(&b).flasks.iter().any(|f| f.triggered));
    b.scenario.charm_event = Some(CharmEvent::Freeze);
    let source = b
        .packets
        .iter()
        .find(|p| p.provenance.entity_id == life.base_id)
        .unwrap();
    b.packets.push(SourcePacket {
        domain: source.domain.clone(),
        provenance: source.provenance.clone(),
        ..item_pkt(
            "extra",
            SlotKind::Flask,
            &[
                ("local_charges_added_+%", 20., true),
                ("local_flask_gain_X_charges_every_minute", 10., true),
                ("local_flask_recovers_instantly", 1., true),
            ],
        )
    });
    add_stat(&mut b, "disabled", "cannot_use_charms", 1.);
    let updated = eval(&b);
    assert_complete(&updated);
    for f in &updated.flasks {
        if f.life > 0. {
            assert_eq!(
                (f.charges_per_minute, f.instant_pct, f.duration_seconds),
                (12., 100., 0.)
            );
        } else {
            assert_eq!((f.charges_per_minute, f.instant_pct), (0., 0.));
        }
        if f.trigger.is_some() {
            assert_eq!(f.uses_from_full, 0);
            assert!(!f.triggered);
        }
    }
    let mut use_flask = b.clone();
    use_flask.skill_level = Some(level_20("AlchemistsBoonPlayer"));
    use_flask.packets.push(passive_pkt(
        "on_use",
        &[
            ("flasks_%_chance_to_not_consume_charges", 20.),
            ("mana_recovery_from_flasks_also_recovers_life_%", 10.),
            ("life_recovery_from_flasks_also_recovers_ward_%", 15.),
            (
                "using_mana_flask_grants_%_recovery_amount_as_guard_for_4s",
                100.,
            ),
        ],
    ));
    for (time, guard, share) in [(0., 341., 0.), (4., 0., 0.34)] {
        set_var(&mut use_flask, ScenarioVar::SecondsSinceManaFlaskUse, time);
        if time > 0. {
            activate(&mut use_flask, ConditionKey::HasAllyInPresence);
        }
        let r = eval_pack(&pack, use_flask.clone(), &[GuardPool, CombinedDps]);
        assert_complete(&r);
        let f = r.flasks.iter().find(|f| f.base_id == mana.base_id).unwrap();
        approx(f.life, 34.1);
        assert_eq!(r.metrics[&CombinedDps], 0.);
        approx(f.on_use["ally_mana"], f.mana * share);
        approx(f.on_use["ally_life"], f.life * share);
        let lf = r.flasks.iter().find(|f| f.base_id == life.base_id).unwrap();
        approx(lf.on_use["ward_recovered"], 0.15 * lf.life);
        approx(
            f.on_use["expected_uses_from_full"],
            f64::from(f.uses_from_full) * 1.25,
        );
        approx(r.metrics[&GuardPool], guard);
    }
    b.equipped_bases
        .push((SlotKind::Flask, life.base_id.clone()));
    let duplicate = eval(&b);
    assert!(duplicate.flasks.iter().all(|f| f.base_id != life.base_id));
    assert_rejected(&duplicate, |u| u.stat_id == "local_max_charges_+%");
}

#[test]
fn reverie_uses_header_rarity_and_never_treats_recovery_as_a_flask_use() {
    let Some((pack, dec)) = load_pack() else {
        return;
    };
    let life_id = "Metadata/Items/Flasks/FourFlaskLife9";
    let mana = item_roll("NORMAL", &["Ultimate Mana Flask"], &[]);
    let import =
        |life: &str| {
            let items = item_set_xml(
                &[life, &mana],
                &equipped_slots(&[("Flask 1", 1), ("Flask 2", 2)]),
            );
            let mut b =
                import_xml(&build_xml(80, "Witch", &[EMPTY_TREE, &items]), &pack, &dec).build;
            b.packets.push(passive_pkt("reverie", &[
            ("non_unique_life_flasks_always_applied_with_no_instant_recovery_only_to_you", 1.),
            ("unique_body_armour_life_flask_life_recovery_+%_final", -50.),
            ("chaos_resistance_+_while_using_flask", 20.),
            ("recovery_from_flasks_applies_to_allies_in_presence_%", 50.),
            ("life_recovery_from_flasks_also_recovers_mana_%", 25.),
            ("remove_bleed_on_life_flask_use", 1.),
            ("gain_%_of_total_life_recovery_as_guard_for_4_seconds_on_life_flask_use", 100.),
        ]));
            b.scenario.base_resistance_penalty = 0.;
            activate(&mut b, ConditionKey::HasAllyInPresence);
            set_var(&mut b, ScenarioVar::SecondsSinceLifeFlaskUse, 0.);
            b
        };
    let white = item_roll("NORMAL", &["Ultimate Life Flask"], &[]);
    let unique = item_roll("UNIQUE", &["Test", "Ultimate Life Flask"], &[]);
    let magic = item_roll(
        "MAGIC",
        &["Ultimate Life Flask"],
        &["{tags:flask}20% increased Amount Recovered"],
    );
    let run = |b| eval_pack(&pack, b, &[GuardPool, ChaosRes, LifeRegen]);
    // A native build may have the equipped base and rarity without the original clipboard text.
    for rarity in [Some(false), Some(true), None] {
        let mut native = import(&white);
        if let Some(unique) = rarity {
            native.flask_unique.insert(life_id.into(), unique);
        } else {
            native.flask_unique.clear();
        }
        let code = export_build_code(
            BuildDocument {
                build: native.clone(),
                meta: Default::default(),
            },
            &pack,
            None,
            &dec,
        )
        .unwrap();
        if rarity == Some(true) {
            let raw = pobr_core::decode_build_code(&code).unwrap().raw_items;
            assert!(
                raw.iter()
                    .any(|s| s.contains(life_id) && s.contains("Rarity: UNIQUE"))
            );
        }
        let restored = import_build_code(&code, Some(&pack), Some(&dec))
            .unwrap()
            .build;
        assert_eq!(restored.flask_unique, native.flask_unique);
        let r = run(restored);
        if rarity.is_none() {
            assert_reason(&r, "missing_flask_rarity");
        } else {
            assert_complete(&r);
        }
        assert_eq!(r.flasks, run(native).flasks);
    }
    for (item, mult) in [(&white, 1.), (&magic, 1.2), (&unique, 0.)] {
        let mut b = import(item);
        assert_eq!(b.flask_unique[life_id], mult == 0.);
        let mut rolls = item_pkt(
            "instant",
            SlotKind::Flask,
            &[
                ("local_flask_recovers_instantly", 1., true),
                (
                    "local_flask_removes_%_of_life_recovery_from_mana_on_use",
                    15.,
                    true,
                ),
            ],
        );
        rolls.provenance.entity_id = life_id.into();
        b.packets.push(rolls);
        let r = run(b);
        assert_complete(&r);
        approx(r.metrics[&GuardPool], 0.);
        approx(r.metrics[&ChaosRes], if mult > 0. { 20. } else { 0. });
        let life = r.flasks.iter().find(|f| f.base_id == life_id).unwrap();
        assert_eq!(life.uses_from_full, 0);
        assert_eq!((life.instant_pct, life.life, life.mana), (0., 0., 0.));
        assert!(life.on_use.is_empty());
        if mult > 0. {
            let rate = 920. * mult * 0.5 / 3.;
            approx(life.continuous["flask_life_per_second"], rate);
            approx(life.continuous["flask_mana_per_second"], rate * 0.25);
        } else {
            assert!(life.continuous.is_empty());
        }
        let mana = r.flasks.iter().find(|f| f.mana > 0.).unwrap();
        approx(mana.mana, 310.);
        approx(mana.on_use["ally_mana"], 155.);
        assert!(mana.uses_from_full > 0);
        assert!(mana.continuous.is_empty());
    }

    let mut unknown = import(&white);
    let mut conflicting = unknown.clone();
    let mut packet = item_pkt(
        "conflict",
        SlotKind::Flask,
        &[("local_max_charges_+%", 20., true)],
    );
    packet.provenance.entity_id = life_id.into();
    packet.provenance.unique = Some(true);
    conflicting.packets.push(packet);
    let r = run(conflicting);
    assert_reason(&r, "conflicting_flask_rarity");
    approx(r.metrics[&ChaosRes], 0.);
    assert!(r.flasks.iter().all(|f| f.continuous.is_empty()));
    unknown.flask_unique.clear();
    let r = run(unknown);
    assert_reason(&r, "missing_flask_rarity");
    approx(r.metrics[&ChaosRes], 0.);
    assert!(r.flasks.iter().all(|f| f.continuous.is_empty()));

    let mut b = import(&unique);
    activate(&mut b, ConditionKey::UsedManaFlaskRecently);
    activate(&mut b, ConditionKey::DuringFlask);
    approx(run(b).metrics[&ChaosRes], 20.);

    let mut session = Session::open_with_pack(import(&white), pack.clone()).unwrap();
    let index = session
        .build()
        .equipped_bases
        .iter()
        .position(|(_, id)| id == life_id)
        .unwrap();
    session.apply_patch(&BuildPatch::UnequipBaseAt { index });
    assert!(!session.build().flask_unique.contains_key(life_id));
}

#[test]
fn flask_cleanses_and_expiry_rewards_stay_on_the_matching_resource() {
    let Some((pack, dec)) = load_pack() else {
        return;
    };
    let life = item_roll(
        "UNIQUE",
        &["Test", "Ultimate Life Flask"],
        &[
            "Effect is not removed when Unreserved Life is Filled",
            "Cannot be Used manually",
            "Used when you release a skill with Perfect Timing",
            "Skills have 110% longer Perfect Timing window during effect",
        ],
    );
    let mana = item_roll("NORMAL", &["Ultimate Mana Flask"], &[]);
    let items = item_set_xml(
        &[&life, &mana],
        &equipped_slots(&[("Flask 1", 1), ("Flask 2", 2)]),
    );
    let mut b = import_xml(&build_xml(80, "Witch", &[EMPTY_TREE, &items]), &pack, &dec).build;
    b.class_name.clear();
    b.packets.push(passive_pkt(
        "cleanse",
        &[
            ("remove_bleed_on_life_flask_use", 1.),
            ("remove_corrupted_blood_on_life_flask_use", 1.),
            ("remove_poison_on_life_flask_use", 1.),
            ("remove_chill_on_mana_flask_use", 1.),
            ("remove_shock_on_mana_flask_use", 1.),
            ("remove_ignite_on_mana_flask_use", 1.),
            ("remove_curse_on_mana_flask_use", 1.),
            ("life_flask_effects_are_not_removed_at_full_life", 1.),
            (
                "gain_x_rage_on_life_flask_effect_ended_if_at_least_200_strength",
                21.,
            ),
        ],
    ));
    set_var(&mut b, ScenarioVar::Rage, 20.);
    for strength in [199., 200.] {
        let mut build = b.clone();
        add_stat(&mut build, "str", "additional_strength", strength);
        let r = eval_pack(&pack, build, &[SelfImmunityCount]);
        assert_complete(&r);
        approx(r.metrics[&SelfImmunityCount], 0.);
        let life = &r.flasks.iter().find(|f| f.life > 0.).unwrap().on_use;
        let mana = &r.flasks.iter().find(|f| f.mana > 0.).unwrap().on_use;
        for key in [
            "removes_bleed",
            "removes_corrupted_blood",
            "removes_poison",
            "persists_at_full_life",
            "does_not_queue",
            "cannot_use_manually",
            "used_on_perfect_timing",
        ] {
            approx(life[key], 1.);
            assert!(!mana.contains_key(key));
        }
        for key in [
            "removes_chill",
            "removes_shock",
            "removes_ignite",
            "removes_curse",
        ] {
            approx(mana[key], 1.);
            assert!(!life.contains_key(key));
        }
        approx(life["perfect_timing_window_mult"], 210.);
        assert_eq!(
            life.get("rage_on_expiry"),
            (strength == 200.).then_some(&10.)
        );
    }
}

#[test]
fn olroth_exchanges_observed_ward_at_expiry_only() {
    use ScenarioVar::{
        MissingWardPct, SecondsSinceLifeFlaskEnd, SecondsSinceLifeFlaskUse, WardAtFlaskExpiry,
    };
    let Some((pack, dec)) = load_pack() else {
        return;
    };
    let item = item_roll(
        "UNIQUE",
        &["Olroth's Resolve", "Ultimate Life Flask"],
        &[
            "Lose 50% of current Runic Ward when Effect ends to gain",
            "200% of that amount as Guard for 10 seconds",
        ],
    );
    let xml = build_xml(80, "Witch", &[EMPTY_TREE, &equipped_item("Flask 1", &item)]);
    let mut b = import_xml(&xml, &pack, &dec).build;
    add_stat(&mut b, "ward", "base_maximum_ward", 800.);
    set_var(&mut b, MissingWardPct, 25.);
    set_var(&mut b, SecondsSinceLifeFlaskUse, 4.);
    let run = |b: &BuildSpec| eval_pack(&pack, b.clone(), &[GuardPool, MaxWard]);
    let preview = run(&b);
    assert_complete(&preview);
    approx(preview.metrics[&GuardPool], 0.);
    let row = &preview.flasks[0].on_use;
    approx(row["ward_loss_on_expiry"], 300.);
    approx(row["guard_on_expiry"], 600.);
    approx(row["guard_duration_seconds"], 10.);
    set_var(&mut b, SecondsSinceLifeFlaskEnd, 0.);
    assert_reason(&run(&b), "missing_scenario_input:ward_at_flask_expiry");
    set_var(&mut b, WardAtFlaskExpiry, 500.);
    for (time, guard) in [(0., 500.), (9.99, 500.), (10., 0.)] {
        set_var(&mut b, SecondsSinceLifeFlaskEnd, time);
        let r = run(&b);
        assert_complete(&r);
        approx(r.metrics[&GuardPool], guard);
        approx(r.skill_use["ward_before_hit"], 600.);
    }
    b.packets
        .iter_mut()
        .find(|p| p.slots.len() == 3)
        .unwrap()
        .slots
        .pop();
    let partial = run(&b);
    assert_reason(&partial, "unmapped_stat_id");
    assert!(!partial.flasks[0].on_use.contains_key("guard_on_expiry"));
}

#[test]
fn bloodwell_consumes_the_flask_and_only_applies_during_the_buff() {
    use pobr_core::ScenarioVar::{SecondsSinceManaFlaskUse, SkillLifeCost};
    let Some(pack) = common::load_pack() else {
        return;
    };
    let id = "Metadata/Items/Flasks/FourFlaskManaUnique1";
    let mut item = nonlocal_pkt(
        "bloodwell",
        SourceDomain::Item {
            slot: SlotKind::Flask,
            is_local_section: true,
        },
        &[
            (
                "unique_local_flask_consumes_all_charges_on_use_to_grant_bloodwell_for_x_seconds",
                8.,
            ),
            (
                "unique_local_flask_gain_x_charges_for_each_%_of_maximum_life_spent_on_upfront_skill_costs",
                3.,
            ),
            ("unique_local_flask_recovers_no_mana", 1.),
            ("local_max_charges_+%", 200.),
        ],
    );
    item.provenance.entity_id = id.into();
    let mut b = BuildSpec {
        equipped_bases: vec![(SlotKind::Flask, id.into())],
        packets: vec![item],
        ..Default::default()
    };
    set_var(&mut b, SkillLifeCost, 59.);
    for (time, bonus) in [(None, 1.), (Some(0.), 1.15), (Some(8.), 1.)] {
        if let Some(t) = time {
            set_var(&mut b, SecondsSinceManaFlaskUse, t);
        }
        let r = eval_pack(&pack, b.clone(), &[CombinedDps]);
        assert_complete(&r);
        let f = &r.flasks[0];
        assert_eq!(
            (f.charges_used, f.mana, f.on_use["charges_from_skill"]),
            (150, 0., 15.)
        );
        approx(r.metrics[&CombinedDps], 225. * bonus);
    }
}

#[test]
fn remnant_generation_is_not_an_attack_or_a_pickup() {
    let Some(pack) = common::load_pack() else {
        return;
    };
    let id = "MetaRemnantsOfKalguurPlayer";
    let mut b = BuildSpec {
        skill_quality: 20,
        linked_supports: vec!["SupportAdditionalRemnantTwoPlayer".into()],
        allocated_passives: vec![46124, 63739, 20677, 49189],
        ..skill_at_20(id)
    };
    for (age, life, mana) in [(0., 20., 18.), (4., 0., 12.)] {
        set_var(&mut b, ScenarioVar::SecondsSinceRemnantPickup, age);
        let r = eval_pack(&pack, b.clone(), &[CombinedDps, LifeRegen, ManaRegen]);
        assert_eq!(r.metrics[&CombinedDps], 0.);
        assert_complete(&r);
        approx(r.metrics[&LifeRegen], life);
        approx(r.metrics[&ManaRegen], mana);
        let ward = &r.buff_stats[id];
        approx(ward["remnants_per_kill"], 0.30 * 1.35);
        approx(ward["remnants_per_immobilise"], 0.55 * 1.35);
        assert_eq!(ward["immobilise_interval_seconds"], 3.);
        approx(ward["ward_per_remnant"], 205. * 1.2);
        assert_eq!(r.skill_use["stealth_pickup_radius_m"], 4.);
        assert_eq!(r.skill_use["remnant_reappears_once_seconds"], 3.);
    }
}

#[test]
fn tree_grants_follow_the_selected_variant_and_refund() {
    let Some((pack, decoder)) = load_pack() else {
        return;
    };
    let tree = r#"<Tree><Spec nodes="15622"><Overrides><VariantOverride nodeId="15622" effectId="53147"/></Overrides></Spec></Tree>"#;
    let skills = r#"<Skills><Skill><Gem skillId="LightningBoltPlayer" level="20"/></Skill>
        <Skill source="Tree:15622"><Gem skillId="LeylinesPlayer" level="20"/></Skill></Skills>"#;
    let xml = build_xml(90, "Shadow", &[tree, skills]);
    let (b, imported) = round_trip(&encode_pob_xml(&xml), &pack, &decoder);
    let id = "AscendancyLeylinesPlayer";
    assert!(b.active_buffs.contains(&level_20(id)));
    assert_eq!(b.active_buffs, imported.build.active_buffs);
    let run = |b| eval_pack(&pack, b, &[CombinedDps]);
    let active = run(b.clone());
    assert_complete(&active);
    assert_buff_stats(&active, &[(id, "base_spirit_reservation", 0.)]);
    let mut switched = b.clone();
    switched.passive_variant_overrides[0].1 = 51605;
    let stale = run(switched);
    assert_reason(&stale, "invalid_skill_grant");
    assert!(!stale.buff_stats.contains_key(id));
    let mut refunded = imported.build;
    refunded.allocated_passives.clear();
    assert!(!run(refunded).buff_stats.contains_key(id));
}

#[test]
fn cadigan_affects_only_the_chosen_skills_base_reservation_and_ward_cost() {
    let Some((pack, _)) = load_pack() else { return };
    let chosen = "AscendancyLeylinesPlayer";
    let normal = "LeylinesPlayer";
    let convert = "SupportAtzirisCommunionPlayer";
    let clarity = "SupportClarityPlayer";
    for (skill, extra, life) in [
        (chosen, false, 1000.),
        (chosen, true, 934.),
        (normal, true, 736.),
    ] {
        let links = if extra {
            vec![convert, clarity]
        } else {
            vec![convert]
        };
        let b = BuildSpec {
            allocated_passives: vec![15622],
            passive_variant_overrides: vec![(15622, 53147)],
            active_buffs: vec![level_20(chosen), level_20(normal)],
            active_buff_supports: links.iter().map(|&s| (skill.into(), s.into())).collect(),
            life_reserved_groups: vec![(
                skill.into(),
                20,
                links.into_iter().map(String::from).collect(),
            )],
            ..Default::default()
        };
        let r = eval_pack(&pack, b, &[LifeBeforeHit]);
        assert_complete(&r);
        approx(r.metrics[&LifeBeforeHit], life);
        let added = if extra && skill == chosen { 10. } else { 0. };
        assert_buff_stats(&r, &[(chosen, "support_spirit_reservation", added)]);
    }
    for (variant, skill, cost) in [
        (9043, "AscendancyConductiveRunesPlayer", 27.),
        (53928, "AscendancyFragmentsOfThePastPlayer", 20.),
        (53147, "BitterDeadPlayer", 30.),
    ] {
        let b = BuildSpec {
            allocated_passives: vec![15622],
            passive_variant_overrides: vec![(15622, variant)],
            active_buffs: vec![level_20("CurseOfRepulsionPlayer")],
            packets: vec![passive_pkt(
                "ward",
                &[("base_ward_cost_efficiency_+%", 100.)],
            )],
            ..skill_at_20(skill)
        };
        let r = eval_pack(&pack, b, &[MaxLife]);
        approx(r.skill_use["ward_cost"], cost);
        assert_buff_stats(&r, &[("CurseOfRepulsionPlayer", "ward_cost", 16.)]);
    }
}

#[test]
fn mote_capacity_counts_enabled_active_gems_but_never_assumes_full_stacks() {
    use ScenarioVar::{DexterityMotes, IntelligenceMotes, StrengthMotes};
    let Some((pack, decoder)) = load_pack() else {
        return;
    };
    let xml = build_xml(
        90,
        "Mercenary",
        &[r#"<Skills><Skill>
        <Gem skillId="SunderPlayer" level="20"/><Gem skillId="SupportAddedFireDamagePlayer"/>
        </Skill><Skill><Gem skillId="GhostDancePlayer" level="20"/>
        <Gem skillId="ArcticArmourPlayer" level="20" enabled="false"/></Skill>
        <Skill source="Item:1"><Gem skillId="IceShotPlayer" level="20"/></Skill></Skills>"#],
    );
    let gems = import_xml(&xml, &pack, &decoder).build.socketed_skills;
    assert_eq!(gems, ["SunderPlayer", "GhostDancePlayer"]);
    let id = "VirtuousBarrierPlayer";
    let mut b = BuildSpec {
        base_es: 100.,
        base_armour: 200.,
        socketed_skills: gems,
        allocated_passives: vec![11641],
        active_buffs: vec![level_20(id)],
        ..Default::default()
    };
    let metrics = &[MaxLife, MaxEs, Armour, ManaRegen, EsRechargeDelay];
    let run = |b| eval_pack(&pack, b, metrics);
    let empty = run(b.clone());
    assert_reason(&empty, "missing_scenario_input:strength_motes");
    b.scenario.vars.extend([
        (StrengthMotes, 9.),
        (DexterityMotes, 9.),
        (IntelligenceMotes, 0.),
    ]);
    let full = run(b.clone());
    assert_complete(&full);
    for (key, value) in [(MaxLife, 1100.), (MaxEs, 120.), (Armour, 240.)] {
        approx(full.metrics[&key], value);
    }
    for key in [ManaRegen, EsRechargeDelay] {
        assert_eq!(empty.metrics[&key], full.metrics[&key]);
    }
    b.socketed_skills.push("SupportKnockbackPlayer".into());
    assert_reason(&run(b), "unknown_secondary_skill");
    approx(full.buff_stats[id]["stack_interval_seconds"], 1.525);
}

#[test]
fn sceptre_spirit_includes_local_rolls_once_on_either_hand() {
    let Some((pack, dec)) = load_pack() else {
        return;
    };
    for (hand, spirit, roll) in [
        ("Weapon 1", 150., "50% increased Spirit"),
        ("Weapon 2", 150., "50% increased Spirit"),
        ("Weapon 2", 0., "100% reduced Spirit"),
        ("Weapon 1", 100., ""),
    ] {
        let sceptre =
            format!("Rarity: RARE\nTest\nOmen Sceptre\nSpirit: {spirit}\nImplicits: 0\n{roll}");
        let items = equipped_item(hand, &sceptre);
        let mut b = import_xml(&build_xml(80, "Witch", &[EMPTY_TREE, &items]), &pack, &dec).build;
        b.packets.push(passive_pkt(
            "other",
            &[("base_spirit", 100.), ("spirit_+%", 20.)],
        ));
        let r = eval_pack(&pack, b, &[Spirit]);
        assert_complete(&r);
        approx(r.metrics[&Spirit], (100. + spirit) * 1.2);
    }
    let items = equipped_item(
        "Weapon 2",
        "Rarity: NORMAL\nOmen Sceptre\nImplicits: 0\n50% increased Spirit",
    );
    let mut b = import_xml(&build_xml(80, "Witch", &[EMPTY_TREE, &items]), &pack, &dec).build;
    add_stat(&mut b, "other", "base_spirit", 100.);
    let r = eval_pack(&pack, b.clone(), &[Spirit]);
    assert_reason(&r, "missing_sceptre_spirit");
    approx(r.metrics[&Spirit], 100.);
    let p = &mut b.packets[0];
    for value in [115., 150.] {
        p.slots.push(pobr_core::StatSlot {
            stat_id: "base_spirit".into(),
            value,
            is_local: false,
        });
    }
    let r = eval_pack(&pack, b, &[Spirit]);
    assert_reason(&r, "invalid_sceptre_spirit");
    approx(r.metrics[&Spirit], 100.);
}

#[test]
fn lord_of_the_wilds_checks_the_sceptre_and_reduces_only_non_minion_efficiency() {
    let Some((pack, dec)) = load_pack() else {
        return;
    };
    let talisman = item_roll("NORMAL", &["Ashbark Talisman"], &[]);
    let sceptre =
        "Rarity: RARE\nTest\nOmen Sceptre\nSpirit: 151\nImplicits: 0\n51% increased Spirit";
    let items = item_set_xml(
        &[&talisman, sceptre],
        &equipped_slots(&[("Weapon 1", 1), ("Weapon 2", 2)]),
    );
    let mut b = import_xml(&build_xml(80, "Druid", &[EMPTY_TREE, &items]), &pack, &dec).build;
    b.class_name.clear();
    b.base_pool_level = None;
    b.base_life = 1000.;
    add_stat(&mut b, "other", "base_spirit", 100.);
    let run = |b: &BuildSpec| {
        eval_pack(
            &pack,
            b.clone(),
            &[Spirit, ReservationEfficiency, LifeBeforeHit],
        )
    };
    assert_reason(&run(&b), "requires_lord_of_the_wilds");
    b.allocated_passives.push(61942);
    b.life_reserved_groups = ["GhostDancePlayer", "GrimFeastPlayer"]
        .map(|id| {
            (
                id.to_owned(),
                20,
                vec!["SupportAtzirisCommunionPlayer".into()],
            )
        })
        .into();
    let lord = run(&b);
    assert_complete(&lord);
    approx(lord.metrics[&Spirit], 125.5);
    approx(lord.metrics[&ReservationEfficiency], 50.);
    approx(lord.metrics[&LifeBeforeHit], 1000. - 396. - 198.);
    b.allocated_passives.push(15044);
    let both = run(&b);
    assert_complete(&both);
    approx(both.metrics[&LifeBeforeHit], 1000. - 198. - 99.);
    b.active_skill_types.push("Minion".into());
    approx(run(&b).metrics[&ReservationEfficiency], 100.);
    for (unique, reason) in [
        (Some(true), "unique_sceptre_with_talisman"),
        (None, "missing_sceptre_rarity"),
    ] {
        for p in &mut b.packets {
            if p.provenance.entity_id.contains("/Sceptres/") {
                p.provenance.unique = unique;
            }
        }
        assert_reason(&run(&b), reason);
    }
}

#[test]
fn selected_reservation_efficiency_uses_only_the_owners_skill_types() {
    let mut b = passive_build(
        "groups",
        &[
            ("reservation_efficiency_+%_of_non_minion_skills", 10.),
            ("reservation_efficiency_+%_of_minion_skills", 20.),
            ("reservation_efficiency_+%_of_aura_skills", 30.),
            ("reservation_efficiency_+%_of_herald_skills", 40.),
            ("reservation_efficiency_+%_of_companion_skills", 50.),
            ("reservation_efficiency_+%_of_meta_skills", 60.),
        ],
    );
    for (types, efficiency) in [
        ("Minion", 120.),
        ("Companion Minion", 170.),
        ("Herald", 150.),
        ("Aura Meta", 200.),
        ("Triggered", 110.),
        ("Aura Minion", 150.),
    ] {
        b.active_skill_types = types.split_whitespace().map(str::to_owned).collect();
        assert_values(b.clone(), [(ReservationEfficiency, efficiency, 1e-6)]);
    }
}

#[test]
fn persistent_buff_reservation_is_separate_from_efficiency_and_rounds_per_group() {
    let Some(pack) = common::load_pack() else {
        return;
    };
    let id = "GhostDancePlayer";
    let mut b = BuildSpec {
        base_life: 1001.,
        active_buffs: vec![level_20(id)],
        life_reserved_groups: vec![(id.into(), 20, vec!["SupportAtzirisCommunionPlayer".into()])],
        ..passive_build(
            "non-minion",
            &[("reservation_efficiency_+%_of_non_minion_skills", 10.)],
        )
    };
    let run = |b: &BuildSpec| {
        let r = eval_pack(&pack, b.clone(), &[LifeBeforeHit, ReservationEfficiency]);
        assert_complete(&r);
        r
    };
    for (quality, available) in [(0, 820.), (20, 847.)] {
        b.base_life = 1000.;
        b.active_buff_qualities = vec![(id.into(), quality)];
        let r = run(&b);
        assert_eq!(r.metrics[&LifeBeforeHit], available);
        approx(r.metrics[&ReservationEfficiency], 110.);
    }
    b.base_life = 1001.;
    b.active_buff_qualities.clear();
    approx(run(&b).metrics[&LifeBeforeHit], 820.);
    for (stat, efficiency, available) in [
        (
            "reservation_efficiency_+%_of_skills_per_socketed_idol",
            130.,
            848.,
        ),
        ("base_spirit_reservation_efficiency_+%", 120., 820.),
        ("base_life_reservation_efficiency_+%", 110., 835.),
    ] {
        let mut group = b.clone();
        set_var(&mut group, ScenarioVar::SocketedIdols, 2.);
        add_stat(&mut group, "bonus", stat, 10.);
        let r = run(&group);
        approx(r.metrics[&ReservationEfficiency], efficiency);
        approx(r.metrics[&LifeBeforeHit], available);
    }
    b.allocated_passives.push(15044);
    let plan = run(&b);
    approx(plan.metrics[&ReservationEfficiency], 110.);
    approx(plan.metrics[&LifeBeforeHit], 910.);
    approx(plan.buff_stats[id]["reservation_efficiency_mult"], 110.);
    approx(plan.buff_stats[id]["reservation_amount_mult"], 50.);
    b.life_reserved_groups.push((
        "GrimFeastPlayer".into(),
        20,
        vec!["SupportAtzirisCommunionPlayer".into()],
    ));
    // Both are persistent buffs, but only Ghost Dance receives non-minion efficiency.
    approx(run(&b).metrics[&LifeBeforeHit], 810.);
    add_stat(
        &mut b,
        "invalid",
        "reservation_efficiency_+%_of_minion_skills",
        -100.,
    );
    let partial = eval_pack(&pack, b, &[LifeBeforeHit]);
    assert_rejected_stat(
        &partial,
        "invalid_life_reservation_group",
        "GrimFeastPlayer",
    );
    approx(partial.metrics[&LifeBeforeHit], 910.);
}

#[test]
fn buff_supports_settle_per_skill_without_changing_the_main_skill() {
    let Some(pack) = common::load_pack() else {
        return;
    };
    let curse = "TemporalChainsPlayer";
    let plating = "ScavengedPlatingPlayer";
    let ghost = "GhostDancePlayer";
    let mana = "ManaRemnantsPlayer";
    let ice = "HeraldOfIcePlayer";
    let area = "SupportMagnifiedAreaPlayerTwo";
    let mut b = BuildSpec {
        base_evasion: 500.,
        packets: vec![passive_pkt(
            "global",
            &[
                ("remnant_effect_+%", 20.0),
                ("curse_delay_+%", -10.0),
                ("base_curse_duration_+%", 10.0),
            ],
        )],
        ..lightning_bolt([curse, plating, ghost, mana, ice])
    };
    let session = |build: &BuildSpec| Session::open_with_pack(build.clone(), pack.clone()).unwrap();
    activate(&mut b, ConditionKey::BeenHitRecently);
    assert_eq!(session(&b).eval(&[EsRegen]).metrics[&EsRegen], 0.);
    activate(&mut b, ConditionKey::LostGhostShroudRecently);
    let metrics = &[
        EsRegen,
        Evasion,
        AreaOfEffect,
        SkillDuration,
        CombinedDps,
        ManaRemnantGain,
        RemnantEffectMult,
    ];
    let eval = |build: &BuildSpec| session(build).eval(metrics);
    let base = eval(&b);
    let base_dps = base.metrics[&CombinedDps];
    let mut delayed = b.clone();
    add_stat(&mut delayed, "curse", "curse_effect_+%", 20.);
    delayed.active_buff_supports = buff_links(&[
        (mana, "SupportInterludePlayerTwo"),
        (curse, "SupportSlowPotencyPlayer"),
        (curse, "SupportRapidCastingPlayerTwo"),
    ]);
    for (age, mult) in [(0., 0.), (4.99, 0.), (5., 1.6), (8., 1.6)] {
        set_var(&mut delayed, ScenarioVar::SecondsSinceRemnantPickup, age);
        let r = eval(&delayed);
        assert_complete(&r);
        approx(r.metrics[&ManaRemnantGain], 281. * mult);
        approx(r.buff_stats[curse]["cast_time_seconds"], 0.7 / 1.2);
        approx(r.buff_stats[curse]["slow_magnitude_pct"], 79.);
        approx(r.buff_stats[curse]["slower_expiry_pct"], 30.);
        assert_eq!(r.metrics[&CombinedDps], base_dps);
    }
    let into = "IntoTheBreachPlayer";
    let mut flames = BuildSpec {
        active_buffs: vec![level_20(into)],
        ..passive_build(
            "colour",
            &[("can_only_spawn_purple_flame_of_chayula_remnants", 1.)],
        )
    };
    for (time, count, bonus) in [(0., 0., 0.), (7.99, 2., 20.), (8., 2., 0.), (0., 15., 100.)] {
        use pobr_core::ScenarioVar::{PurpleFlames, SecondsSinceRemnantPickup};
        flames
            .scenario
            .vars
            .extend([(SecondsSinceRemnantPickup, time), (PurpleFlames, count)]);
        let r = eval(&flames);
        assert_complete(&r);
        assert!(!r.buff_stats[into].contains_key("red_flame_life"));
        approx(r.metrics[&CombinedDps], 225. * (1. + bonus / 100.));
    }
    let mut solo = b.clone();
    link_main_support(&mut solo, "SupportUhtredExodusPlayer");
    let higher = eval(&solo);
    assert!(higher.complete && higher.metrics[&CombinedDps] > base_dps);
    link_main_support(&mut solo, "SupportRapidCastingPlayerTwo");
    approx(eval(&solo).metrics[&CombinedDps], base_dps * 1.2);
    b.active_buff_supports = buff_links(&[
        (curse, area),
        (curse, "SupportRitualisticCursePlayer"),
        (plating, "ProlongedDurationSupportPlayerTwo"),
        (ghost, "SupportCooldownRecoveryPlayerTwo"),
        (mana, "SupportInterludePlayer"),
        (mana, "SupportAdditionalRemnantTwoPlayer"),
        (mana, "SupportFleetingRemnantsPlayerTwo"),
        (ice, area),
    ]);
    let linked = session(&b);
    let r = linked.eval(metrics);
    assert_complete(&r);
    assert_eq!(
        r.coverage_gate.modeled_slots,
        base.coverage_gate.modeled_slots + 9
    );
    for m in [AreaOfEffect, SkillDuration, CombinedDps, RemnantEffectMult] {
        assert_eq!(r.metrics[&m], base.metrics[&m]);
    }
    assert_buff_stats(
        &r,
        &[
            (curse, "area_mult", 195.),
            (curse, "curse_delay_seconds", 1.5 * 0.9 * 1.3),
            (curse, "duration_seconds", 9.9),
            (plating, "duration_seconds", 10.8),
            (ghost, "interval_seconds", 10.1 / 1.4),
            (ghost, "time_to_max_stacks_seconds", 3. * 10.1 / 1.4),
            (mana, "additional_remnant_chance_pct", 35.),
            (mana, "remnants_per_ailment_kill", 0.25 * 1.35),
            (mana, "ailment_crit_interval_seconds", 2.),
            (mana, "remnant_pickup_range_mult", 160.),
            (mana, "mana_per_remnant", 281. * 1.45),
            (ice, "radius_m", 1.9),
        ],
    );
    approx(r.metrics[&EsRegen], r.metrics[&Evasion] * 0.02);
    approx(r.metrics[&ManaRemnantGain], 281. * 1.45);
    let primary = linked.eval_patched(
        &[BuildPatch::AddSupport {
            support: pobr_core::SupportSpec {
                id: "main".into(),
                packet: skill_pkt("main", "main", &[("base_skill_area_of_effect_+%", 35.)]),
            },
        }],
        metrics,
    );
    assert_eq!(primary.buff_stats, r.buff_stats);
    approx(
        primary.metrics[&AreaOfEffect],
        r.metrics[&AreaOfEffect] + 35.,
    );
    let removed = linked.eval_patched(&[BuildPatch::RemoveBuff { id: mana.into() }], metrics);
    assert!(removed.complete && !removed.buff_stats.contains_key(mana));
    assert_eq!(removed.metrics[&ManaRemnantGain], 0.);
    b.active_buff_supports.extend(buff_links(&[
        (ice, "SupportElementalArmamentPlayerTwo"),
        (ice, "SupportElementalFocusPlayer"),
        (ice, "SupportExecutePlayerThree"),
    ]));
    let supported = eval(&b);
    assert_complete(&supported);
    assert_eq!(r.metrics, supported.metrics);
    let hit = "supported_elemental_hit_mult";
    approx(supported.buff_stats[ice][hit], 156.25);
    assert_eq!(supported.buff_stats[ice]["prevent_elemental_ailments"], 1.0);
    activate(&mut b, ConditionKey::EnemyLowLife);
    approx(eval(&b).buff_stats[ice][hit], 156.25 * 1.3);
    b.active_buff_supports
        .push((ice.into(), "SupportFarCombatPlayer".into()));
    assert!(!eval(&b).complete);
    b.scenario.enemy_distance = Some(70.);
    let ranged = eval(&b);
    assert_complete(&ranged);
    approx(ranged.buff_stats[ice][hit], 156.25 * 1.3 * 1.25);
    b.active_buff_supports.push((ghost.into(), area.into()));
    let invalid = eval(&b);
    assert_rejected(&invalid, |u| u.stat_id == "base_skill_area_of_effect_+%");
    assert!(!invalid.buff_stats[ghost].contains_key("area_mult"));
}

#[test]
fn trinity_uses_whole_affinity_steps_and_a_separate_quality_threshold() {
    let Some(pack) = common::load_pack() else {
        return;
    };
    let trinity = "TrinityPlayer";
    let mut b = lightning_bolt([trinity]);
    b.active_buff_qualities.push(level_20(trinity));
    for (affinity, steps) in [
        (0, 0),
        (29, 0),
        (30, 1),
        (49, 1),
        (50, 1),
        (249, 8),
        (250, 8),
        (300, 10),
        (310, 10),
    ] {
        set_var(&mut b, ScenarioVar::TrinityResonance, f64::from(affinity));
        let r = eval_pack(&pack, b.clone(), &[MainHandAvgHit, CombinedAps]);
        assert_complete(&r);
        approx(
            r.metrics[&MainHandAvgHit],
            297.5 * (1. + 0.06 * f64::from(steps)),
        );
        approx(
            r.metrics[&CombinedAps],
            if affinity >= 250 { 1.15 } else { 1. } / 0.85,
        );
    }
}

#[test]
fn trigger_hosts_keep_the_child_hit_separate_from_cast_speed() {
    let Some((pack, dec)) = load_pack() else {
        return;
    };
    let comet = gem_xml("CometPlayer", 20);
    let load = |host, extra: &str| {
        let group = gem_xml(host, 20) + &comet + extra;
        let xml = build_xml(90, "Witch", &[&skill_set_xml(2, &[&group])]);
        let (mut b, copy) = round_trip(&encode_pob_xml(&xml), &pack, &dec);
        assert_eq!(b.trigger_group, copy.build.trigger_group);
        b.scenario.apply_crit_average = false;
        b
    };
    let metrics = [
        MainHandAvgHit,
        CombinedAps,
        HitDps,
        TotalTriggerRate,
        MetaEnergyGenMult,
    ];
    let run = |b| eval_pack(&pack, b, &metrics);
    let mut b = load(
        "MetaCastOnElementalAilmentPlayer",
        &gem_xml("SupportBoundlessEnergyPlayerTwo", 1),
    );
    let r = run(b.clone());
    approx(r.metrics[&MainHandAvgHit], 984.);
    approx(r.metrics[&HitDps], 0.);
    assert_reason(&r, "missing_scenario_input:trigger_rate");
    approx(r.metrics[&MetaEnergyGenMult], 202.);
    approx(r.skill_use["max_trigger_energy"], 240.);
    set_var(&mut b, ScenarioVar::TriggerEventsPerSecond, 3.);
    for (energy, rate) in [(50., 1.), (120., 3.), (520., 3.)] {
        set_var(&mut b, ScenarioVar::TriggerEnergyPerEvent, energy);
        let r = run(b.clone());
        approx(r.metrics[&HitDps], 984. * rate);
        approx(r.metrics[&TotalTriggerRate], rate);
        approx(r.trigger_rates["CometPlayer"], rate);
    }
    let mut two = load("MetaCastOnCritPlayer", &gem_xml("ArcPlayer", 20));
    set_var(&mut two, ScenarioVar::TriggerRate, 0.);
    let r = run(two);
    approx(r.skill_use["max_trigger_energy"], 350.);
    approx(r.metrics[&HitDps], 0.);
    assert_no_unsupported_stat(&r, "trigger_rate");
    for (id, factor) in [
        ("MetaCastOnCritPlayer", 0.8),
        ("MetaSpellslingerPlayer", 1.5 * 1.23),
    ] {
        let mut b = load(id, "");
        add_stat(&mut b, "passive", "damage_+%_with_invocated_spells", 50.);
        add_stat(
            &mut b,
            "abyss",
            "abyss_mod_damage_+%_final_with_invocated_spells",
            23.,
        );
        set_var(&mut b, ScenarioVar::TriggerRate, 2.);
        let r = run(b);
        approx(r.metrics[&CombinedAps], 2.);
        approx(r.metrics[&HitDps], 984. * factor * 2.);
    }
}

#[test]
fn socketed_curse_owns_its_quality_links_and_aura_penalty() {
    let Some((pack, dec)) = load_pack() else {
        return;
    };
    let weak = "ElementalWeaknessPlayer";
    let bolt = gem_xml("LightningBoltPlayer", 20);
    let quality = format!(r#"<Gem skillId="{weak}" level="20" quality="20"/>"#);
    let manual = supported_gems(weak, None, "SupportCurseEffectPlayer");
    let aura = gem_xml("BlasphemyPlayer", 19) + &quality;
    for (groups, res, radius) in [
        (&[bolt.as_str(), &quality][..], 65., 3.1),
        (&[bolt.as_str(), &aura, &manual][..], 38., 4.1),
        (&[bolt.as_str(), &manual, &aura][..], 38., 4.1),
    ] {
        let xml = build_xml(90, "Witch", &[&skill_set_xml(1, groups)]);
        let mut b = import_xml(&xml, &pack, &dec).build;
        b.scenario.apply_crit_average = false;
        assert!(b.active_buff_supports.is_empty());
        let r = eval_pack(&pack, b, &[MainHandAvgHit]);
        assert_complete(&r);
        approx(r.metrics[&MainHandAvgHit], 297.5 * (1. + res / 100.));
        approx(r.buff_stats[weak]["radius_m"], radius);
        assert_eq!(r.buff_stats[weak].contains_key("mana_cost"), radius == 3.1);
    }
}

#[test]
fn cursed_ground_occupies_one_curse_only_while_the_enemy_is_inside() {
    let Some(pack) = common::load_pack() else {
        return;
    };
    let weak = "ElementalWeaknessPlayer";
    let mut b = BuildSpec {
        active_buff_supports: buff_links(&[(weak, "SupportCursedGroundPlayer")]),
        packets: vec![passive_pkt(
            "curses",
            &[
                ("damage_vs_cursed_enemies_per_enemy_curse_+%", 10.),
                ("enemies_damage_taken_+%_while_cursed", 20.),
                ("enemies_you_curse_have_15%_hinder", 1.),
                ("base_debuff_slow_magnitude_+%", 20.),
                ("hinder_duration_+%", 50.),
                ("spells_chance_to_hinder_on_hit_%", 25.),
            ],
        )],
        ..lightning_bolt([weak])
    };
    let check = |b: &BuildSpec, mult, hinder: Option<f64>| {
        let r = eval_pack(&pack, b.clone(), &[CombinedDps, SlowPotency]);
        assert_complete(&r);
        approx(r.metrics[&SlowPotency], 120.);
        approx(r.skill_use["hinder_duration_seconds"], 6.);
        approx(r.skill_use["hinder_on_hit_pct"], 25.);
        if let Some(slow) = hinder {
            approx(r.skill_use["hinder_slow_pct"], slow);
        } else {
            assert!(!r.skill_use.contains_key("hinder_slow_pct"));
        }
        approx(r.buff_stats[weak]["curse_zone_limit"], 2.);
        approx(r.metrics[&CombinedDps], (30. + 565.) / 2. / 0.85 * mult);
    };
    check(&b, 1.59 * 1.1 * 1.2, Some(18.));
    use ConditionKey::{EnemyMagic, EnemyRare, EnemyUnique};
    for (rarity, damage, slow) in [
        (EnemyMagic, 1.50, 15.3),
        (EnemyRare, 1.41, 12.6),
        (EnemyUnique, 1.30, 9.),
    ] {
        activate(&mut b, rarity);
        check(&b, damage * 1.1 * 1.2, Some(slow));
        b.scenario.conditions.remove(&rarity);
    }
    activate(&mut b, ConditionKey::EnemyOutsideCursedGround);
    check(&b, 1., None);
    b.active_buffs.push(level_20("TemporalChainsPlayer"));
    check(&b, 1.1 * 1.2, Some(18.));
    b.scenario.conditions.clear();
    check(&b, 1.59 * 1.1 * 1.2, Some(18.));
    add_stat(&mut b, "second", "number_of_additional_curses_allowed", 1.);
    check(&b, 1.59 * 1.2 * 1.2, Some(18.));
}

#[test]
fn secondary_hits_use_their_own_conversion_damage_and_ailment_sources() {
    let Some(pack) = common::load_pack() else {
        return;
    };
    let (ice, storm, frost) = (
        "HeraldOfIcePlayer",
        "HeraldOfThunderPlayer",
        "ArcticArmourPlayer",
    );
    let mut b = BuildSpec {
        equipped_bases: vec![(
            SlotKind::WeaponMain,
            "Metadata/Items/Weapons/TwoHandWeapons/Bows/FourBow1".into(),
        )],
        skip_base_implicits: true,
        active_buff_qualities: [storm, frost].map(level_20).into(),
        ..lightning_bolt([ice, storm, frost, "WitheringPresencePlayer"])
    };
    b.scenario.enemy_resists[2] = 20.;
    b.scenario.enemy_evasion = Some(1_000_000.);
    let run = |b| eval_pack(&pack, b, &[MainHandAvgHit, FreezeBuildup, FreezeDuration]);
    let first = run(b.clone());
    b.active_buff_supports = buff_links(&[
        (ice, "SupportAddedChaosDamagePlayer"),
        (ice, "SupportEmbitterPlayer"),
        (ice, "SupportFreezePlayer"),
        (storm, "SupportAddedColdDamagePlayer"),
        (storm, "SupportElectrocutePlayer"),
        (frost, "SupportAddedColdDamagePlayer"),
        (frost, "SupportLastingFrostPlayer"),
    ]);
    let r = run(b.clone());
    assert_complete(&r);
    assert_eq!(r.metrics, first.metrics);
    link_main_support(&mut b, "SupportAddedFireDamagePlayer");
    let main = run(b);
    assert_complete(&main);
    assert_ne!(main.metrics, r.metrics);
    assert_eq!(main.buff_stats, r.buff_stats);
    approx(r.metrics[&FreezeBuildup], 100.);
    let hit = "main_hand_avg_hit";
    approx(first.buff_stats[ice][hit], 7.5 * 2.86 * 0.8);
    assert_buff_stats(
        &r,
        &[
            (ice, hit, 7.5 * 2.86 * 1.2 * 0.8),
            (storm, hit, 7.5 * 1.22 * (0.5 + 0.25 * 0.8)),
            (frost, hit, 205. * 1.25 * 0.8),
            (frost, "freeze_buildup_hit", 205. * 1.25 * 3.),
            (frost, "freeze_duration_seconds", 6.),
            (frost, "time_to_max_stacks_seconds", 6. * 0.725),
            (storm, "storm_hits", 5.),
            (storm, "electrocute_buildup_hit", 7.5 * 1.22 * 0.5),
        ],
    );
    assert!(!r.skill_use.contains_key("electrocute_buildup_hit"));
    assert_eq!(
        r.buff_stats["WitheringPresencePlayer"]["peak_withered_stacks"],
        5.
    );
    approx(r.buff_stats[frost]["freeze_buildup"], 300.);
    approx(r.buff_stats[ice]["freeze_buildup"], 0.);
    assert!(!r.buff_stats[ice].contains_key("freeze_buildup_hit"));
    approx(r.metrics[&FreezeDuration], 4.);
}

#[test]
fn charges_keep_their_type_source_and_recipient() {
    let Some(pack) = common::load_pack() else {
        return;
    };
    let (frenzy, drain) = ("CombatFrenzyPlayer", "ChargeRegulationPlayer");
    let mut b = BuildSpec {
        active_buffs: [frenzy, drain, "MagmaBarrierPlayer"].map(level_20).into(),
        active_buff_qualities: [frenzy, drain].map(level_20).into(),
        active_buff_supports: buff_links(&[(frenzy, "SupportChargeProfusionPlayerTwo")]),
        ..passive_build(
            "charges",
            &[
                ("chance_to_gain_1_more_frenzy_charge_%", 20.),
                ("chance_to_gain_1_more_charge_%", 5.),
                ("power_charge_duration_+%", 20.),
                ("charge_skip_consume_chance_%", 10.),
                ("add_power_charge_on_critical_strike_%", 40.),
                ("chance_to_grant_power_charge_to_nearby_allies_on_hit_%", 8.),
                (
                    "gain_a_power_charge_when_you_consume_an_elemental_infusion",
                    1.,
                ),
            ],
        )
    };
    set_var(&mut b, ScenarioVar::PowerCharges, 3.);
    let eval = |b| eval_pack(&pack, b, &[ChargeGenChance, SkillDuration]);
    let r = eval(b.clone());
    assert_complete(&r);
    approx(r.metrics[&ChargeGenChance], 5.);
    approx(r.metrics[&SkillDuration], 100.);
    approx(r.skill_use["power_on_crit_pct"], 40.);
    approx(r.skill_use["power_charges_per_infusion"], 1.05);
    approx(r.skill_use["power_charge_seconds"], 18.);
    assert_buff_stats(
        &r,
        &[
            (frenzy, "frenzy_charges_per_trigger", 1.65),
            (frenzy, "random_charges_per_trigger", 0.15),
            ("MagmaBarrierPlayer", "endurance_charges_per_trigger", 1.05),
            (drain, "charge_drain_seconds", 12.4),
            (drain, "expected_charge_drain", 0.9),
        ],
    );
    b.allocated_passives.push(33979);
    for ally in [0., 1.] {
        let r = eval(b.clone());
        assert_complete(&r);
        assert!(!r.buff_stats[frenzy].contains_key("frenzy_charges_per_trigger"));
        assert!(!r.skill_use.contains_key("power_on_crit_pct"));
        approx(
            r.buff_stats[frenzy]["ally_frenzy_charges_per_trigger"],
            1.65 * ally,
        );
        approx(r.skill_use["ally_power_on_hit_pct"], 8. * ally);
        approx(r.skill_use["ally_power_on_crit_pct"], 40. * ally);
        activate(&mut b, ConditionKey::HasAllyInPresence);
    }

    // Resonance changes the result after the original charge's extra roll,
    // before Conduit redirects it. Explicitly granted ally charges stay as written.
    b.allocated_passives.push(25520);
    b.skill_level = Some(level_20("ProfaneRitualPlayer"));
    let cycle = eval(b);
    assert_complete(&cycle);
    approx(cycle.skill_use["ally_endurance_on_crit_pct"], 40.);
    approx(cycle.skill_use["ally_endurance_charges_per_infusion"], 1.05);
    approx(cycle.skill_use["ally_endurance_charges_per_ritual"], 1.05);
    approx(cycle.skill_use["ally_power_on_hit_pct"], 8.);
    approx(cycle.skill_use["power_charge_seconds"], 18.);
    assert!(!cycle.skill_use.contains_key("ally_power_on_crit_pct"));
    assert_buff_stats(
        &cycle,
        &[
            (frenzy, "ally_power_charges_per_trigger", 1.65),
            (frenzy, "ally_random_charges_per_trigger", 0.15),
            (
                "MagmaBarrierPlayer",
                "ally_frenzy_charges_per_trigger",
                1.05,
            ),
            (drain, "expected_charge_drain", 0.9),
        ],
    );
}

#[test]
fn only_our_active_curse_prevents_enemy_shield_recharge() {
    let Some(pack) = common::load_pack() else {
        return;
    };
    let mut b = physical(100.);
    b.allocated_passives.push(59214);
    activate(&mut b, ConditionKey::EnemyCursed);
    let run = |b| eval_pack(&pack, b, &[EsRechargeRateMult, CombinedDps]);
    let other = run(b.clone());
    assert_complete(&other);
    assert!(!other.skill_use.contains_key("enemy_es_recharge_mult"));
    b.active_buffs.push(level_20("TemporalChainsPlayer"));
    let ours = run(b);
    assert_complete(&ours);
    approx(ours.skill_use["enemy_es_recharge_mult"], 0.);
    assert_eq!(ours.metrics, other.metrics);
}

#[test]
fn granted_skills_and_persistent_supports_keep_their_own_conditions() {
    let Some(pack) = common::load_pack() else {
        return;
    };
    let ghost = "GhostDancePlayer";
    let reservation = "BlinkReservationPlayer";
    let dancer = "WindDancerPlayer";
    let banner = "WarBannerPlayer";
    let mut b = BuildSpec {
        active_buffs: [ghost, reservation, dancer, banner].map(level_20).into(),
        active_buff_qualities: vec![level_20(reservation)],
        active_buff_supports: buff_links(&[
            (ghost, "ArbitersReachWardPlayer"),
            (ghost, "SupportDirestrikePlayerTwo"),
            (ghost, "SupportCoolheadedPlayer"),
            (reservation, "SupportCooldownRecoveryPlayerTwo"),
            (reservation, "SupportRapidCastingPlayerTwo"),
            (reservation, "SupportSecondWindPlayerTwo"),
            (dancer, "SupportMagnifiedAreaPlayerTwo"),
            (dancer, "SupportBlindPlayer"),
            (dancer, "SupportMaimPlayer"),
            (banner, "SupportDaressosPassionPlayer"),
        ]),
        ..passive_build(
            "presence",
            &[
                ("presence_area_+%", 20.),
                ("unique_double_presence_radius", 1.),
                ("self_elemental_status_duration_-%", 20.),
                ("base_avoid_chill_%", 35.),
                ("chill_effectiveness_on_self_+%", -25.),
            ],
        )
    };
    activate(&mut b, ConditionKey::BannerPlanted);
    set_var(&mut b, ScenarioVar::WindDancerStacks, 2.);
    let mut linked = b.clone();
    linked
        .active_buff_supports
        .push((dancer.into(), "SupportKnockbackPlayer".into()));
    let knockback = eval_pack(&pack, linked, &[KnockbackChance]);
    assert_complete(&knockback);
    let gale = &knockback.buff_stats["TriggeredWindDancerPlayer"];
    approx(gale["knockback_distance_limit_m"], 3.);
    approx(gale["knockback_distance_mult"], 210.);
    assert!(
        !knockback
            .skill_use
            .contains_key("knockback_distance_limit_m")
    );
    approx(knockback.metrics[&KnockbackChance], 0.);
    let session = Session::open_with_pack(b, pack).unwrap();
    let metrics = &[
        CombinedDps,
        PresenceAreaMult,
        MaimChance,
        BlindChance,
        SlowPotency,
    ];
    let r = session.eval(metrics);
    assert_complete(&r);
    let ally = session.eval_patched(
        &[enable_condition(ConditionKey::HasAllyInPresence)],
        &[MaxLife, GuardPool],
    );
    approx(ally.metrics[&GuardPool], 0.);
    approx(r.buff_stats[ghost]["ally_guard"], 0.);
    assert_buff_stats(
        &ally,
        &[
            (ghost, "ally_guard", ally.metrics[&MaxLife] / 10.),
            (ghost, "ally_guard_seconds", 6.),
            (ghost, "ally_guard_interval_seconds", 6.),
        ],
    );
    approx(r.metrics[&PresenceAreaMult], 480.);
    let blink = &r.buff_stats["BlinkPlayer"];
    approx(blink["cooldown_uses"], 2.);
    approx(blink["cast_time_seconds"], 0.7 / 1.2);
    approx(blink["interval_seconds"], 3.5 / (1.5 * 0.6));
    approx(
        r.buff_stats[dancer]["time_to_max_stacks_seconds"],
        3. * 1.12,
    );
    let wind = "TriggeredWindDancerPlayer";
    let row = &r.buff_stats[wind];
    approx(row["area_mult"], 435.);
    approx(r.buff_stats[banner]["required_glory"], 50.);
    assert_eq!(
        (
            row["maim_chance"],
            row["blind_chance"],
            row["knockback_distance_mult"]
        ),
        (1., 0., 150.)
    );
    let full = session.eval_patched(&[enable_condition(ConditionKey::EnemyFullLife)], metrics);
    assert_eq!(full.buff_stats[wind]["blind_chance"], 1.);
    assert_eq!(
        (
            full.metrics[&MaimChance],
            full.metrics[&BlindChance],
            full.metrics[&SlowPotency]
        ),
        (0., 0., 100.)
    );
    let low = enable_condition(ConditionKey::OnLowLife);
    let boosted = session.eval_patched(std::slice::from_ref(&low), metrics);
    let removed =
        session.eval_patched(&[low, BuildPatch::RemoveBuff { id: ghost.into() }], metrics);
    assert_eq!(r.self_effects["ignite"]["duration_mult"], 40.);
    assert_eq!(r.self_effects["chill"]["duration_mult"], 80.);
    assert_eq!(r.self_effects["chill"]["effect_mult"], 75.);
    assert_eq!(r.self_effects["chill"]["avoidance_pct"], 35.);
    assert!(!r.self_effects.contains_key("poison"));
    assert_eq!(removed.self_effects["ignite"]["duration_mult"], 80.);
    assert!(boosted.metrics[&CombinedDps] > r.metrics[&CombinedDps]);
    approx(removed.metrics[&CombinedDps], r.metrics[&CombinedDps]);
}

#[test]
fn timed_buffs_require_their_own_events_and_do_not_stack_with_forced_conditions() {
    use ScenarioVar::{KhatalStacks, SecondsSinceEnemyEnteredPresence};
    let Some(pack) = common::load_pack() else {
        return;
    };
    let ghost = "GhostDancePlayer";
    let mana = "ManaRemnantsPlayer";
    let mut b = BuildSpec {
        active_buff_supports: buff_links(&[
            (ghost, "SupportHerDeclarationPlayer"),
            (mana, "SupportKhatalsRejuvenationPlayer"),
        ]),
        ..lightning_bolt([ghost, mana])
    };
    b.scenario.enemy_hit_damage = Some([500., 0., 0., 0., 0.]);
    b.scenario.enemy_accuracy = Some(100.);
    let session = Session::open_with_pack(b, pack).unwrap();
    let eval = |changes: &[BuildPatch]| session.eval_patched(changes, &[MainHandAvgHit, Ehp]);
    let var = |var, value| BuildPatch::SetScenarioVar { var, value };
    let base = eval(&[]);
    assert_complete(&base);
    let at = var(SecondsSinceEnemyEnteredPresence, 0.);
    let active = eval(&[at.clone(), var(KhatalStacks, 9.)]);
    approx(
        active.metrics[&MainHandAvgHit],
        base.metrics[&MainHandAvgHit] * 1.1,
    );
    approx(active.metrics[&Ehp], base.metrics[&Ehp] / 0.9);
    assert_eq!(active.buff_stats[ghost]["cooldown_recovery_mult"], 140.);
    assert_eq!(
        eval(&[at, enable_condition(ConditionKey::EnemyIntimidated)]).metrics,
        active.metrics
    );
    assert_eq!(
        eval(&[var(SecondsSinceEnemyEnteredPresence, 4.)]).metrics,
        base.metrics
    );
}

#[test]
fn marks_separate_the_target_debuff_from_the_activation_buff() {
    use ScenarioVar::{
        SecondsSinceFreezingMarkActivated as Freeze, SecondsSinceVoltaicMarkActivated as Shock,
    };
    let Some(pack) = common::load_pack() else {
        return;
    };
    let (ice, volt) = ("FreezingMarkPlayer", "VoltaicMarkPlayer");
    let run = |b| eval_pack(&pack, b, &[MainHandAvgHit, ArmourBreakAmount]);
    let mut b = common::physical(100.);
    set_var(&mut b, Freeze, 0.);
    assert_reason(&run(b.clone()), "missing_mark_source");
    b.active_buffs = [ice, volt].map(level_20).into();
    b.active_buff_qualities.push(level_20(ice));
    b.active_buff_supports = buff_links(&[
        (ice, "SupportMarkOfSiphoningPlayerTwo"),
        (ice, "SupportMarkForDeathPlayerTwo"),
        (ice, "ProlongedDurationSupportPlayerTwo"),
        (ice, "SupportChargedMarkPlayer"),
    ]);
    set_var(&mut b, Shock, 0.);
    for (age, hit) in [(0., 160.), (10., 130.), (13.5, 100.)] {
        set_var(&mut b, Freeze, age);
        set_var(&mut b, Shock, age);
        let r = run(b.clone());
        assert_complete(&r);
        approx(r.metrics[&MainHandAvgHit], hit);
        approx(r.metrics[&ArmourBreakAmount], 100.);
        assert!(!r.skill_use.contains_key("unresisted_life_leech"));
    }
    b.scenario.active_mark = Some(ice.into());
    set_var(&mut b, Freeze, 0.);
    approx(run(b.clone()).metrics[&MainHandAvgHit], 100.);
    b.active_buff_supports
        .push((ice.into(), "SupportEternalMarkPlayer".into()));
    let r = run(b);
    assert_complete(&r);
    approx(r.metrics[&MainHandAvgHit], 130.);
    approx(r.metrics[&ArmourBreakAmount], 140.);
    approx(r.skill_use["unresisted_life_leech"], 8.);
    assert_buff_stats(
        &r,
        &[
            (ice, "mark_activations", 2.),
            (ice, "mark_buildup_pct", 55.),
            (ice, "mark_buff_seconds", 13.5),
            (ice, "shocked_ground_radius_m", 2.3),
            (ice, "shocked_ground_seconds", 8.1),
        ],
    );
}

#[test]
fn predator_mark_counts_the_targets_enemies_only_without_a_socketed_mark() {
    let Some((pack, dec)) = load_pack() else {
        return;
    };
    let wolf = "WolfPouncePlayer";
    let project = |other: &str| {
        let group = supported_gems(wolf, Some(20), "SupportEternalMarkPlayer") + other;
        let skills = skill_set_xml(1, &[SPARK_GEM, &group]);
        import_xml(&build_xml(80, "Druid", &[&skills]), &pack, &dec).build
    };
    let b = project("");
    assert_eq!(b.active_buffs, [level_20(wolf)]);
    assert_eq!(
        project(&gem_xml("FreezingMarkPlayer", 20)).active_buffs,
        [level_20("FreezingMarkPlayer")]
    );
    let run = |b| eval_pack(&pack, b, &[MainHandAvgHit]);
    let mut shot = common::physical(100.);
    shot.active_buffs = b.active_buffs;
    shot.active_buff_qualities = b.active_buff_qualities;
    shot.active_buff_supports = b.active_buff_supports;
    set_var(&mut shot, ScenarioVar::NearbyEnemies, 15.);
    approx(run(shot.clone()).metrics[&MainHandAvgHit], 100.);
    shot.scenario.active_mark = Some("WolfPounceMarkPlayer".into());
    assert_reason(
        &run(shot.clone()),
        "missing_scenario_input:marked_target_enemies",
    );
    for (count, hit) in [(0., 100.), (8., 132.), (16., 160.)] {
        set_var(&mut shot, ScenarioVar::MarkedTargetEnemies, count);
        let r = run(shot.clone());
        assert_complete(&r);
        approx(r.metrics[&MainHandAvgHit], hit);
    }
}

#[test]
fn socket_grants_are_scaled_once_and_only_with_a_verified_origin() {
    let Some((pack, dec)) = load_pack() else {
        return;
    };
    let item = |rune: &str, line: &str| {
        let xml = format!(
            r#"<PathOfBuilding2><Build level="80"/><Items><Item id="1">
Rarity: RARE
Test
Gold Gloves
Rune: {rune}
Implicits: 1
{line} to maximum Life
+14 to maximum Life
60% increased effect of Socketed Augment Items
</Item><ItemSet id="1"><Slot name="Gloves" itemId="1"/></ItemSet></Items></PathOfBuilding2>"#
        );
        import_xml(&xml, &pack, &dec).build
    };
    for (rune, line, expected, supported) in [
        ("Perfect Body Rune", "{rune}+90", 144., true),
        ("Perfect Body Rune", "{rune}+144", 144., true),
        ("Perfect Body Rune", "{rune}+105", 105., false),
        ("Perfect Body Rune", "+90", 90., false),
        ("Unknown Rune", "{rune}+90", 90., false),
    ] {
        let b = item(rune, line);
        let life: Vec<_> = stat_sources(&b, "base_maximum_life")
            .map(|(_, value)| value)
            .collect();
        assert_eq!(life, [expected, 14.]);
        let r = eval_pack(&pack, b, &[]);
        assert_eq!(
            r.complete, supported,
            "{line} {:?}",
            r.coverage_gate.unsupported
        );
    }
    let mut session =
        Session::open_with_pack(item("Perfect Body Rune", "{rune}+144"), pack).unwrap();
    let metrics = &[MaxLife, MaxMana];
    let base = session.eval(metrics);
    session.apply_patch(&BuildPatch::AllocatePassive { graph_id: 42253 });
    let enabled = session.eval(metrics);
    assert_complete(&enabled);
    for id in metrics {
        approx(enabled.metrics[id] - base.metrics[id], 32.);
    }
    session.apply_patch(&BuildPatch::DeallocatePassive { graph_id: 42253 });
    assert_eq!(session.eval(metrics).metrics, base.metrics);
}
