//! Regression tests for PoB2 import isolation, passive attachments, skill level bounds,
//! clipboard crit scaling, and PoE2 defence Keystones (CI / EB / IR / MoM).

pub mod common;
use MetricId::*;
use common::{
    activate, add_passives, add_stat, approx, approx_eps, assert_complete,
    assert_no_unsupported_stat, assert_only_reason, assert_pack, assert_pack_values, assert_reason,
    assert_rejected, assert_rejected_stat, assert_values, assert_values_eps, checked,
    complete_metrics, entity_item_pkt, eval_build, eval_pack, item_pkt, level_20, link_buff,
    link_main_support, load_decoder, load_pack, local_roll, main_hand, nonlocal_pkt, pack_eval,
    passive_build, passive_pkt, physical, set_var, skill, skill_pkt, spell, with_condition,
    with_support,
};
use std::sync::{Arc, LazyLock};

use pobr_core::{
    BuildDocument, BuildPatch, BuildSpec, ClipboardDecoder, ConditionKey, EvalReport, FlaskReport,
    GamePack, ImportedBuild, MetricId, ScenarioInput, ScenarioVar, Session, SlotKind, SourceDomain,
    SourceInstanceId, SourcePacket, export_build_code, import_build_code,
};

fn encode_pob_xml(xml: &str) -> String {
    pobr_core::build_export::encode_pob_xml(xml).unwrap()
}

#[track_caller]
fn import_without_pack(xml: &str) -> ImportedBuild {
    import_build_code(&encode_pob_xml(xml), None, None).unwrap()
}

fn has_import_issue(build: &BuildSpec, reason: &str) -> bool {
    build.import_unsupported.iter().any(|u| u.reason == reason)
}

struct Imports {
    pack: Arc<GamePack>,
    decoder: &'static ClipboardDecoder,
}

fn imports() -> &'static Imports {
    static DATA: LazyLock<Imports> = LazyLock::new(|| Imports {
        pack: load_pack(),
        decoder: load_decoder(),
    });
    &DATA
}

impl Imports {
    #[track_caller]
    fn code(&self, code: &str) -> ImportedBuild {
        import_build_code(code, Some(&self.pack), Some(self.decoder)).unwrap()
    }

    #[track_caller]
    fn xml(&self, xml: &str) -> ImportedBuild {
        self.code(&encode_pob_xml(xml))
    }

    #[track_caller]
    fn build(&self, xml: &str) -> BuildSpec {
        self.xml(xml).build
    }

    #[track_caller]
    fn gear_import(&self, items: &[(&str, &str)]) -> ImportedBuild {
        self.xml(&build_xml(80, "Witch", &[EMPTY_TREE, &gear_xml(items)]))
    }

    #[track_caller]
    fn gear(&self, items: &[(&str, &str)]) -> BuildSpec {
        self.gear_import(items).build
    }

    #[track_caller]
    fn export(&self, document: BuildDocument) -> String {
        export_build_code(document, &self.pack, None, self.decoder).unwrap()
    }

    #[track_caller]
    fn round_trip(&self, code: &str) -> (BuildSpec, ImportedBuild) {
        let input = self.code(code);
        let document = BuildDocument {
            build: input.build.clone(),
            meta: input.meta.unwrap(),
        };
        let exported = self.export(document);
        (input.build, self.code(&exported))
    }

    #[track_caller]
    fn session(&self, build: BuildSpec) -> Session {
        Session::open_with_pack(build, self.pack.clone()).unwrap()
    }

    #[track_caller]
    fn eval(&self, build: BuildSpec, metrics: &[MetricId]) -> EvalReport {
        self.session(build).eval(metrics)
    }
}

fn lightning_bolt<const N: usize>(buffs: [&str; N]) -> BuildSpec {
    BuildSpec {
        active_buffs: buffs.map(level_20).into(),
        ..skill("LightningBoltPlayer", 20)
    }
}

const COMMUNION: &str = "SupportAtzirisCommunionPlayer";

fn communion_group(buff: &str) -> (String, u16, Vec<String>) {
    (buff.into(), 20, vec![COMMUNION.into()])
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
    assert_values(ci_zero, [(MaxLife, 500.0), (SelfImmunityCount, 0.)]);

    // CI active: MaxLife = 1, ChaosRes = 100, chaos hit deals 0 ES/life loss.
    hit.scenario.incoming_chaos_hit = 100.0;
    let ci = BuildSpec {
        base_es: 200.0,
        packets: vec![passive_pkt(
            "ci",
            &[
                ("keystone_chaos_inoculation", 1.0),
                ("maximum_life_+%", 20.),
            ],
        )],
        ..hit.clone()
    };
    let expected = [
        (MaxLife, 1.0),
        (StunThreshold, 600.),
        (AilmentThreshold, 300.),
        (ChaosRes, 100.0),
        (ChaosEsAbsorbed, 0.0),
        (ChaosLifeTaken, 0.0),
    ];
    let r_ci = assert_values(ci, expected);
    approx(r_ci.self_effects["bleed"]["immune"], 1.);

    // EB includes flat ES mods; IR includes flat Evasion mods; MoM halves mana regen and absorbs hit.
    let mut conv = BuildSpec {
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
        conv.clone(),
        &[MaxEs, MaxMana, Armour, Evasion, ManaRegen, ChaosLifeTaken],
    );
    approx(rc.metrics[&MaxEs], 0.0);
    approx(rc.metrics[&MaxMana], 460.0);
    approx(rc.metrics[&Armour], 160.0);
    approx(rc.metrics[&Evasion], 0.0);
    // MoM: 460 * 0.04 * 0.5 = 9.2
    approx(rc.metrics[&ManaRegen], 9.2);
    approx(rc.metrics[&ChaosLifeTaken], 0.0);
    let totals = [
        ("base_total_evasion_+", 30.),
        ("base_total_armour_+", 20.),
        ("physical_damage_reduction_rating_+%", 50.),
    ];
    add_passives(&mut conv, "totals", &totals);
    assert_values(conv, [(Armour, 160. * 1.5 + 50.), (Evasion, 0.)]);
}

#[test]
fn name_only_armour_uses_local_rolls_before_filling_missing_defences() {
    let data = imports();
    let roll = item_roll(
        "RARE",
        &[
            "Test",
            "Runeforged Sacrificial Regalia",
            "Quality: +20%",
            "Evasion: 979",
            "Energy Shield: 303",
        ],
        &[
            "+150 to Evasion Rating",
            "+47 to maximum Energy Shield",
            "105% increased Armour, Evasion and Energy Shield",
        ],
    );
    let gear = gear_xml(&[("Body Armour", &roll)]);
    let b = data.build(&build_xml(90, "Warrior", &[&gear]));
    assert!(
        b.equipped_bases[0]
            .1
            .ends_with("FourBodyStrDexInt2Verisium3")
    );
    let r = data.eval(b, &[Armour, MaxEs]);
    approx(r.metrics[&Armour], 0.);
    approx(r.metrics[&MaxEs], 303.);
}

#[test]
fn import_respects_active_sets_no_double_implicit_and_unequip_unallocate_cleanup() {
    let data = imports();
    let id = "Metadata/Items/Weapons/TwoHandWeapons/TwoHandSwords/FourTwoHandSwordVerisium3c";
    let import = |key| {
        let header = format!("Base Type Id: {key}");
        let roll = item_roll(
            "UNIQUE",
            &["Test", "Runemastered Vampiric Longsword", &header],
            &[],
        );
        let gear = gear_xml(&[("Weapon 1", &roll)]);
        data.build(&build_xml(90, "Warrior", &[&gear]))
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

    let imp = data.xml(xml);
    let mut sess = data.session(imp.build);
    let r = sess.eval(&[FireRes, MaxLife, Evasion]);
    approx(r.metrics[&Evasion], 7.);
    // Count the rolled implicit once, with no extra resistance from the base item.
    approx(r.metrics[&FireRes], -36.0);
    let life_with_str = r.metrics[&MaxLife];

    // Removing the +5 Strength override costs 10 Life.
    sess.apply_patch(&BuildPatch::DeallocatePassive { graph_id: 1433 });
    let r_after = sess.eval(&[MaxLife]);
    approx(r_after.metrics[&MaxLife], life_with_str - 10.0);
}

#[test]
fn conversions_and_gains_draw_once_from_the_original_pools() {
    // 1200 base life, 5% Life->ES (= 60 base ES), +25% inc ES -> 1140 Life, 75 ES.
    let life_to_es = [
        ("maximum_life_%_to_convert_to_maximum_energy_shield", 5.0),
        ("maximum_energy_shield_+%", 25.0),
    ];
    let mut conv = BuildSpec {
        base_life: 1200.0,
        base_es: 0.0,
        ..passive_build("l2e", &life_to_es)
    };
    assert_values(conv.clone(), [(MaxLife, 1140.0), (MaxEs, 75.0)]);
    let gains = [
        ("base_maximum_energy_shield", 100.),
        ("maximum_mana_+%", 20.),
        ("maximum_life_+%", 50.),
        ("mana_%_to_gain_as_energy_shield", 10.),
        ("base_maximum_life_%_to_gain_as_maximum_ward", 10.),
    ];
    add_passives(&mut conv, "gains", &gains);
    // Battery can convert the original 100 ES. The 60 from Life and 30 from Mana stay as ES.
    for (battery, blocked, mana, es, aura_mana, aura_es) in [
        (0., 0., 360., 237.5, 360., 697.5),
        (1., 0., 480., 112.5, 940., 112.5),
        (1., 1., 360., 237.5, 360., 697.5),
    ] {
        let mut b = conv.clone();
        add_stat(&mut b, "battery", "keystone_eldritch_battery", battery);
        add_stat(&mut b, "lock", "energy_shield_cannot_be_converted", blocked);
        let expected = [
            (MaxLife, 1710.),
            (MaxWard, 120.),
            (MaxMana, mana),
            (MaxEs, es),
        ];
        assert_values(b.clone(), expected);
        // 400 * 115 / 100 is exactly 460. Multiplying by 1.15 first would truncate to 459.
        b.active_buffs.push(("DisciplinePlayer".into(), 22));
        b.active_buff_qualities.push(level_20("DisciplinePlayer"));
        add_stat(&mut b, "aura", "aura_effect_+%", 15.);
        let totals = [
            (MaxMana, aura_mana),
            (MaxEs, aura_es),
            (EsRechargeRateMult, 123.),
        ];
        assert_pack(b, totals);
    }
}

#[test]
fn purity_targets_player_and_catalyst_rules() {
    let data = imports();
    let mut b_aura = BuildSpec {
        base_life: 1000.0,
        active_buffs: vec![level_20("PurityOfFirePlayer")],
        ..Default::default()
    };
    let ra = checked(data.eval(b_aura.clone(), &[FireRes]));
    assert!(
        ra.metrics[&FireRes] > 0.0,
        "PurityOfFire must raise player FireRes, got {}",
        ra.metrics[&FireRes]
    );

    b_aura.active_buffs = vec![("NonExistentBuffPlayer".into(), 1)];
    let ru = data.eval(b_aura, &[FireRes]);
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
    let imp = data.xml(&xml_cat);
    assert_eq!(imp.build.skill_level, Some(("SparkPlayer".into(), 19)));
    let rc = data.eval(imp.build, &[FireRes]);
    // 40 * 1.20 = 48 (scaled by Xoph's) + 10 ({unscalable}) = 58.
    approx(rc.metrics[&FireRes], 58.0);
    for (quality, tag, expected) in [
        (33, "minion,gem", 3.),
        (34, "minion,gem", 4.),
        (40, "gem", 3.),
    ] {
        let amulet = item_roll(
            "RARE",
            &[
                "Test",
                "Solar Amulet",
                "Catalyst: Necrotic",
                &format!("CatalystQuality: {quality}"),
            ],
            &[&format!(
                "{{tags:{tag}}}{{suffix}}+3 to Level of all Minion Skills"
            )],
        );
        let build = data.gear(&[("Amulet", &amulet)]);
        let level = build
            .packets
            .iter()
            .flat_map(|p| &p.slots)
            .find(|s| s.stat_id == "minion_skill_gem_level_+")
            .unwrap();
        approx(level.value, expected);
    }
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
        let gear = gear_xml(&[("Weapon 1", &bow)]);
        let b = data.build(&build_xml(90, "Ranger", &[&gear]));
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
    let b = data.build(&build_xml(90, "Witch", &[&ring, NO_PENALTY]));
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
    assert_values_eps(cw_build, [(CritChance, 0.20, 1e-9)]);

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
    assert_values_eps(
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
    let hits = checked(eval_build(w_build.clone(), metrics));
    approx(hits.metrics[&MainHandAvgHit], 260.);
    approx(hits.metrics[&MinionDps], 160.);
    approx(hits.metrics[&PoisonDps], 0.);
    approx(hits.metrics[&IgniteDps], 0.);
    approx(hits.metrics[&CombinedDps], 260.);
    let entry = [
        (
            "inflict_withered_for_x_seconds_on_unwithered_enemies_when_they_enter_your_presence",
            8.,
        ),
        ("withered_effect_on_self_+%", -50.),
    ];
    add_passives(&mut w_build, "entry", &entry);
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
        let r = checked(eval_build(w_build.clone(), metrics));
        approx(r.metrics[&MainHandAvgHit], hit);
        approx(r.self_effects["withered"]["effect_mult"], 50.);
    }

    // Pruning a lone banner or quiver modifier must leave no empty packet.
    let data = imports();
    let meta_build = BuildSpec {
        base_life: 1000.0,
        packets: vec![
            passive_pkt("b_only", &[("banner_aura_effect_+%", 20.0)]),
            passive_pkt("q_only", &[("quiver_mod_effect_+%", 15.0)]),
        ],
        ..Default::default()
    };
    checked(data.eval(meta_build, &[MaxLife]));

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
    let yoke = data.build(&xml_yoke);
    let stat = "elemental_ailment_types_apply_damage_taken_+%";
    assert!(
        stat_sources(&yoke, stat).next().is_some(),
        "Yoke wrapped two-line mod must decode via CSD newline normalization"
    );
}

#[test]
fn wrapped_rolls_preserve_rune_tags_affix_scaling_and_incomplete_lines() {
    let data = imports();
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
    let xml = build_xml(80, "Witch", &[EMPTY_TREE, &gear_xml(&[("Ring 1", &roll)])]);
    let doc = data.xml(&xml);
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
    assert_eq!(data.xml(&split).summary.unmatched_item_lines, 3);

    // Export sorting can place independently tagged rolls between the two native lines.
    let tail = "grant 100% increased Flask Charges";
    let first = "Enemies you kill while they are affected by Abyssal Wasting";
    let sorted = |middle: &str| data.xml(&xml.replace(tail, &format!("{first}\n{middle}\n{tail}")));
    let tagged = "{tags:resource}+17 to maximum Mana";
    let joined = sorted(tagged);
    assert_eq!(joined.summary.unmatched_item_lines, 0);
    assert_item_stat(&joined.build, 1, "base_maximum_mana", 17.);
    assert_item_stat(&joined.build, 1, WASTING_CHARGES, 100.);
    for middle in [
        "+17 to maximum Mana",
        "--------\n{tags:resource}+17 to maximum Mana",
    ] {
        assert_eq!(sorted(middle).summary.unmatched_item_lines, 2);
    }
}

#[test]
fn pob_item_braced_tags_are_matched_case_insensitively() {
    let data = imports();
    let ring = [
        "Rarity: RARE",
        "Case Ring",
        "Sapphire Ring",
        "Catalyst: Flesh",
        "CatalystQuality: 20",
        "Variant: One",
        "Variant: Two",
        "Selected Variant: 1",
        "Implicits: 1",
        "{Implicit}{Prefix}{ range : 0 }+(20-30)% to Cold Resistance",
        "{Tags:Resource,Life}{Prefix}{Range: 1}+(50-70) to maximum Life",
        "{Suffix}+20% to Fire Resistance",
        "{Variant:2}+(100-200) to maximum Mana",
        "{Variant:1}{Range:1}{Range:0}+(10-20) to Strength",
        "{Prefix}{Unscalable}+40 to Dexterity",
        "50% increased Effect of Prefixes",
        "50% increased Effect of Suffixes",
    ]
    .join("\n");
    let doc = data.gear_import(&[("Ring 1", &ring)]);
    assert_eq!(doc.summary.unmatched_item_lines, 0);
    let b = &doc.build;

    // { range : 0 } resolves to 20 (not midpoint 25), and {Implicit} suppresses {Prefix} scaling.
    assert_item_stat(b, 1, "base_cold_damage_resistance_%", 20.);
    // {Range: 1} resolves to 70, scaled by Flesh Catalyst (+20%) + Prefix Effect (+50%) = +70% -> 119.
    assert_item_stat(b, 1, "base_maximum_life", 119.);
    let life = b
        .packets
        .iter()
        .find(|p| p.slots.iter().any(|s| s.stat_id == "base_maximum_life"))
        .unwrap();
    assert_eq!(life.provenance.mod_tags.as_deref(), Some("resource,life"));
    // {Suffix} scales by +50% Suffix Effect -> 30.
    assert_item_stat(b, 1, "base_fire_damage_resistance_%", 30.);
    // {Variant:2} is filtered out when Selected Variant is 1.
    assert!(
        stat_sources(b, "base_maximum_mana").next().is_none(),
        "unselected {{Variant:2}} line must be excluded"
    );
    // {Variant:1} is kept and duplicate {Range:1}{Range:0} takes the last range (0 -> 10).
    assert_item_stat(b, 1, "additional_strength", 10.);
    // {Unscalable} prevents Prefix Effect from scaling +40 Dexterity.
    assert_item_stat(b, 1, "additional_dexterity", 40.);
}

#[test]
fn voices_follows_the_parent_socket_and_native_slot_order() {
    let data = imports();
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
    let build = data.build(&xml);
    assert_eq!(build.allocated_passives, [344]);
    // The Ruby in the granted socket has no allocation of its own.
    assert!(
        build
            .scenario
            .conditions
            .contains(&ConditionKey::HasRubySapphire)
    );
    let grant = &build.socketed_jewels[0].1[0].slots[0];
    assert_eq!(grant.stat_id, "unique_jewel_grants_x_voices_jewel_sockets");
    approx(grant.value, 2.);
    let mut session = data.session(build.clone());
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
        approx(life(data.eval(data.build(&other), &[MaxLife])), bonus);
    }
    let mut reordered = data.pack.clone();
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
    approx(life(data.eval(explicit, &[MaxLife])), 3. + 32. + 16.);

    let reject = |b, reason, bonus| {
        let report = data.eval(b, &[MaxLife]);
        assert_reason(&report, reason);
        approx(report.metrics[&MaxLife] - 630., bonus);
    };
    let unique = xml.replacen("Rarity: RARE", "Rarity: UNIQUE", 1);
    reject(data.build(&unique), "invalid_sinister_jewel", 2.);
    let anoint = unique.replace("{tags:life}+1 to maximum Life", "Allocates Cooked");
    reject(data.build(&anoint), "invalid_sinister_jewel", 2.);
    let mut radius_only = build.clone();
    radius_only.allocated_passives.push(11184);
    radius_only.socketed_jewels.retain(|(gid, _)| *gid != 11184);
    radius_only.radius_jewel_grants.push((
        11184,
        u16::MAX,
        false,
        "base_maximum_life".into(),
        100.,
    ));
    reject(radius_only, "invalid_sinister_jewel", 3.);
    let duplicate = data.build(&xml.replace("Jewel 62152", "Jewel 344"));
    reject(duplicate, "duplicate_jewel_socket", 0.);
    let repeated = xml.replace(&slot_xml("Jewel 62152", 2), &slot_xml("Jewel 2491", 1));
    reject(data.build(&repeated), "duplicate_item_ref", 0.);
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
    reject(data.build(&recursive), "invalid_sinister_jewel", 2.);
}

#[test]
fn mageblood_affinities_prism_megalomaniac_and_shield_wall_isolation() {
    let data = imports();

    // A duplicate Legacy scales the Diamond bonus to floor(75 * 1.45).
    let jewel_sock = data
        .pack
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
    let mut sess = data.session(data.build(&xml));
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
    let r = data.eval(data.build(&twice), &[MovementSpeed, CritChance]);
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
    let mut s = data.session(data.build(&with_rings));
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
    let normal = data.eval(data.build(&raw), &[FireRes]);
    approx(normal.metrics[&FireRes], 8.);
    // Rev-8 `affinities.unique_mods` disambiguates untagged unique cold/lightning resistances
    // when their zero-tag immunity companion stats (`Cannot be Chilled/Shocked`) are absent,
    // while keeping genuine unique mod collisions fail-closed.
    let unique = raw.replace("Rarity: RARE", "Rarity: UNIQUE");
    let disambiguated_unique = data.eval(data.build(&unique), &[FireRes]);
    approx(disambiguated_unique.metrics[&FireRes], 8.);
    assert!(
        disambiguated_unique
            .coverage_gate
            .unsupported
            .iter()
            .all(|u| u.reason != "ambiguous_affinity_tags")
    );
    let colliding_unique = unique.replace(
        "+12% to Lightning Resistance\n+16% to Cold Resistance",
        "+12% to Lightning Resistance\nCannot be Shocked\n+16% to Cold Resistance\nCannot be Chilled",
    );
    let unknown = data.eval(data.build(&colliding_unique), &[FireRes]);
    approx(unknown.metrics[&FireRes], 0.);
    assert!(
        unknown
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.reason == "ambiguous_affinity_tags")
    );

    // The jewel already grants Cooked, so allocating it again adds nothing.
    let cooked_gid = data
        .pack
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
    let shield_dps = |build| data.eval(build, &[CombinedDps]).metrics[&CombinedDps];
    let mut shield_wall = skill("ShieldWallPlayer", 20);
    approx_eps(shield_dps(shield_wall.clone()), 0.0, 1e-9);

    let shield_id = data
        .pack
        .base_items
        .iter()
        .find(|b| b.id.contains("/Shields/") && b.armour.is_some_and(|a| a.armour >= 150))
        .expect("armour shield base")
        .id
        .clone();
    let sword_id = data
        .pack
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
    shield_wall.packets.push(local_roll(
        "mh_local",
        SlotKind::WeaponMain,
        "local_physical_damage_+%",
        300.0,
    ));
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
    let data = imports();
    let pack = data.pack.clone();
    let imported =
        import_build_code(&code, Some(&pack), Some(data.decoder)).expect("import succeeds");
    assert!((1..=100).contains(&imported.summary.level));
    assert!(!imported.summary.class_name.is_empty());
    assert_eq!(imported.build.level, imported.summary.level);
    assert_eq!(
        imported.build.allocated_passives.len(),
        imported.summary.passive_count
    );
    assert_eq!(imported.build.scenario.base_resistance_penalty, -60.0);
    assert!(imported.build.scenario.apply_crit_average);
    if std::env::var("POBR_POB2_SAMPLE_CODE").is_ok() {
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

    let session = Session::open_with_pack(imported.build, pack).expect("open session with pack");
    let metrics = [CombinedDps, MaxLife, Armour, FireRes, PhysMaxHit];
    let report = session.eval(&metrics);
    for metric in metrics {
        assert!(report.metrics.contains_key(&metric), "missing {metric:?}");
    }
}

const WASTING_CHARGES: &str =
    "enemies_killed_while_afflicted_by_abyssal_wasting_grant_+%_flask_charges";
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

fn gear_xml(items: &[(&str, &str)]) -> String {
    let (slots, rolls): (Vec<_>, Vec<_>) = items
        .iter()
        .zip(1..)
        .map(|(&(name, roll), id)| ((name, id), roll))
        .unzip();
    item_set_xml(&rolls, &equipped_slots(&slots))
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

    let data = imports();
    let reject_xml = |xml: &str| {
        let result = import_build_code(&encode_pob_xml(xml), Some(&data.pack), Some(data.decoder));
        assert!(result.is_err(), "expected XML import to fail for {xml:?}");
    };
    let eval_xml = |xml: &str, metrics: &[MetricId]| data.eval(data.build(xml), metrics);
    let eval_dps = |build| data.eval(build, &[CombinedDps]);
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
        let rep = data.eval(build, &[metric]);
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
        &gear_xml(&[("Ring 1", &unmatched)]),
    );
    let build = data.build(&unmatched_xml);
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
    let rep = data.eval(build, &[CombinedDps, MaxLife]);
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
    let xml_missing_item = warrior_items(&item_set_xml(&[], &equipped_slots(&[("Ring 1", 999)])));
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
    let crossbow = item_roll("NORMAL", &["Imaginary Crossbow"], &[]);
    let amulet = "Rarity: RARE
Test Amulet
Amber Amulet
Implicits: 1
Allocates MissingNotable";
    let flask = item_roll(
        "MAGIC",
        &["Seething Ultimate Life Flask of the Abundant"],
        &[],
    );
    let xml_bad_base = warrior_items(&gear_xml(&[
        ("Weapon 1", &crossbow),
        ("Amulet", amulet),
        ("Flask 1", &flask),
    ]));
    let bad_base = data.build(&xml_bad_base);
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
    let conflux = data.build(&xml_conflux);
    assert!(conflux.active_buffs.contains(&level_20(conflux_id)));
    let conflux_stat = "skill_elemental_conflux_active_element_damage_+%_final";
    let rep = eval_dps(conflux.clone());
    assert_rejected_stat(&rep, "missing_scenario_input:conflux_element", conflux_stat);
    assert_eq!(
        rep.scenario_sources[&ScenarioVar::ConfluxElement],
        pobr_core::ScenarioSource::Missing
    );
    let mut invalid = conflux;
    set_var(&mut invalid, ScenarioVar::ConfluxElement, 5.);
    assert_rejected_stat(&eval_dps(invalid), "invalid_event_input", conflux_stat);

    let baseline = rep.metrics[&CombinedDps];
    assert!(baseline > 0.);
    for (choice, bonus) in [(1, 59. / 3.), (2, 59.), (3, 0.), (4, 0.)] {
        let config = format!(
            r#"<Config><Input name="elementalConfluxElement" number="{choice}"/></Config>"#
        );
        let xml = xml_conflux.replace(EMPTY_ITEMS, &config);
        check_metric(&xml, CombinedDps, baseline * (1. + bonus / 100.));
        assert_eq!(
            eval_dps(data.build(&xml)).scenario_sources[&ScenarioVar::ConfluxElement],
            pobr_core::ScenarioSource::Explicit
        );
    }

    // A placeholder alone is not evidence that the player is standing inside a sigil.
    let sigil = witch_skills(&[
        &named_bolt,
        &named_gem("Sigil of Power", "SigilOfPowerPlayer", 20),
    ]);
    for (input, expected) in [("", None), ("0", Some(0.)), ("2", Some(2.)), ("1.5", None)] {
        let field = if input.is_empty() {
            String::new()
        } else {
            format!(r#"<Input name="sigilOfPowerStages" number="{input}"/>"#)
        };
        let config = format!(
            r#"<Config><Placeholder name="sigilOfPowerStages" number="1"/>{field}</Config>"#
        );
        let xml = sigil.replace(EMPTY_ITEMS, &config);
        let b = data.build(&xml);
        assert_eq!(
            b.scenario.vars.get(&ScenarioVar::SigilStages).copied(),
            expected
        );
        if input == "1.5" {
            assert_reason(&eval_dps(b), "invalid_config_input");
        } else {
            let r = eval_dps(b);
            approx(
                r.metrics[&CombinedDps],
                baseline * (1. + 0.14 * expected.unwrap_or(0.)),
            );
        }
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
        let build = data.build(&xml);
        if q > 0 {
            assert_eq!(
                build.active_buff_qualities,
                vec![("TransiencePlayer".into(), q)]
            );
        }
        data.eval(build, &[CombinedAps]).metrics[&CombinedAps]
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

    // Persistent minion buffs import into `active_buffs`: Sacrifice fails closed without a
    // reviving minion, while Grim Feast settles its native remnant parameters.
    let sac_xml = indented_skills(&[&bolt, &gem_xml("SacrificePlayer", 20)]);
    let sac_build = data.build(&sac_xml);
    assert!(
        sac_build
            .active_buffs
            .iter()
            .any(|(id, _)| id == "SacrificePlayer"),
        "SacrificePlayer must be imported into active_buffs"
    );
    assert_rejected_stat(
        &eval_dps(sac_build),
        "unexecuted_mod_key",
        "harvester_minion_resummon_speed_+%_final",
    );

    let spectre = indented_skills(&[
        &bolt,
        &gem_xml("SacrificePlayer", 20),
        &gem_xml("SummonSpectrePlayer", 20),
    ]);
    let timer = checked(eval_dps(data.build(&spectre)));
    approx(timer.skill_use["minion_first_revive"], 8. / 0.6);
    approx(timer.metrics[&CombinedDps], BOLT_DPS);

    let grim_xml = indented_skills(&[&bolt, &gem_xml("GrimFeastPlayer", 20)]);
    let grim_build = data.build(&grim_xml);
    assert!(
        grim_build
            .active_buffs
            .iter()
            .any(|(id, _)| id == "GrimFeastPlayer"),
        "GrimFeastPlayer must be imported into active_buffs"
    );
    let grim_rep = checked(eval_dps(grim_build));
    approx(
        grim_rep.buff_stats["GrimFeastPlayer"]["grim_remnant_life_stored_pct"],
        35.0,
    );
    approx(
        grim_rep.buff_stats["GrimFeastPlayer"]["grim_remnant_max_life_stored"],
        66124.0,
    );

    // Valid XML whitespace (`\n`, `\t`) inside `<Gem\n ...>` must never skip gems.
    let xml_nl_missing = bolt_with("<Gem\n\tnameSpec=\"SupportMissing\" enabled=\"true\"/>");
    let rep = eval_xml(&xml_nl_missing, &[CombinedDps]);
    assert_rejected_stat(&rep, "missing_gem_skill_id", "SupportMissing");

    let xml_nl_sup = bolt_with("<Gem\n  skillId=\"SupportAddedChaosDamagePlayer\" level=\"1\"/>");
    let with_support = data.build(&xml_nl_sup);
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
    let mut duplicate = data.build(&xml_dup_buff);
    assert!(duplicate.active_buff_qualities.is_empty());
    // Elemental Storm needs enough triggering events to reach its cooldown cap.
    set_var(&mut duplicate, ScenarioVar::TriggerRate, 1.);
    let rep = data.eval(duplicate, &[CombinedAps]);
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
        let build = data.build(&xml);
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
    let mut grow = data.build(&witch_xml(&[EMPTY_TREE, EMPTY_ITEMS]));
    for (level, life, mana) in [(1, 42., 64.), (50, witch_life, 260.), (51, 642., 264.)] {
        grow.level = level;
        let r = data.eval(grow.clone(), &[MaxLife, MaxMana]);
        approx(r.metrics[&MaxLife], life);
        approx(r.metrics[&MaxMana], mana);
    }
    // The attribute choice uses a fixed +5 even when the display parameter is 2.
    grow.allocated_passives.push(3251);
    grow.passive_attribute_choices.push((3251, "int".into()));
    approx(data.eval(grow, &[MaxMana]).metrics[&MaxMana], 274.);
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
    let disabled = data.build(&xml_ws_dis);
    assert!(disabled.linked_supports.is_empty());
    let unlinked = complete_metrics(eval_dps(disabled));
    approx(unlinked[&CombinedDps], BOLT_DPS);

    let xml_ws_lv = witch_skills(&[&minion_gem(r#"level = "999""#, 1)]);
    let rep = eval_xml(&xml_ws_lv, &[MinionDps]);
    assert!(!rep.complete);
    approx_eps(rep.metrics[&MinionDps], 0.0, 1e-9);

    // Overflowing `skillMinionSkill="999"` must fail closed, never fall back to 1.
    let xml_ms999 = witch_skills(&[&minion_gem(r#"level="20""#, 999)]);
    reject_damage(
        data.build(&xml_ms999),
        MinionDps,
        "invalid_minion_skill_index",
    );

    // Invalid supports leave the unmodified damage intact.
    for bad_slv in [0u16, 999] {
        let support =
            format!(r#"<Gem skillId="SupportAddedChaosDamagePlayer" level="{bad_slv}"/>"#);
        let xml = indent_xml(bolt_with(&support));
        reject_metric(&xml, CombinedDps, BOLT_DPS, "unknown_support_level");
    }

    // Check the slot, node type and socket identity separately.
    let charm = item_roll("NORMAL", &["Charm Bounty"], &["+20 to maximum Life"]);
    let xml_charm_gem = witch_gear(EMPTY_TREE, &bolt, &gear_xml(&[("Charm 1", &charm)]));
    reject_life(&xml_charm_gem, witch_life, "slot_mismatch");

    let xml_slot_jewel = bolt_items(
        r#"<Tree activeSpec="1"><Spec nodes="7218"><Sockets/></Spec></Tree>"#,
        &[&ruby("Test Jewel")],
        &equipped_slots(&[("Jewel 7218", 1)]),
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
        reject_damage(data.build(&xml), CombinedDps, "invalid_skill_set_index");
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
    let rep = checked(eval_xml(&xml_comment_cdata, &[CombinedDps, MaxLife]));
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
        let set = equipped_slots(&[(slot_attr, 1)]);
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
    let xml_unk_slot = equipped(&[&ring_a, &equipped_slots(&[("Imaginary Slot", 1)])]);
    let unknown_slot = data.build(&xml_unk_slot);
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
    let zero_indices = data.build(&xml_zero_idx);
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

    // The curse accepts Heightened Curse. Only its persistent host accepts Vitality.
    let weakness = "ElementalWeaknessPlayer";
    let mut curse_build = BuildSpec {
        level: 50,
        active_buffs: vec![(weakness.into(), 18)],
        scenario: ScenarioInput {
            enemy_level: Some(82),
            enemy_resists: [0.0, 50.0, 50.0, 50.0, 0.0],
            ..Default::default()
        },
        ..skill("LightningBoltPlayer", 20)
    };
    let metrics = &[CombinedDps, LifeRegen];
    let manual = data.eval(curse_build.clone(), metrics);
    curse_build.active_buff_supports = buff_links(&[
        (weakness, "SupportVitalityPlayerTwo"),
        (weakness, "SupportCurseEffectPlayer"),
    ]);
    let direct = data.eval(curse_build.clone(), metrics);
    assert_reason(&direct, "unmodeled_buff_support");
    approx(direct.metrics[&LifeRegen], manual.metrics[&LifeRegen]);
    assert!(direct.metrics[&CombinedDps] > manual.metrics[&CombinedDps]);
    curse_build
        .meta_links
        .insert(weakness.into(), level_20("BlasphemyPlayer"));
    let mut unlinked = curse_build.clone();
    unlinked.active_buff_supports.clear();
    let base = data.eval(unlinked, metrics);
    let supported = data.eval(curse_build, metrics);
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

    let hazard = eval_dps(with_passive(11015));
    approx(hazard.metrics[&CombinedDps], 225.);
    assert_rejected_stat(&hazard, "unmapped_stat_id", "hazard_damage_+%");

    // Spiked Plates has no effect on ordinary hits, even with no chest.
    let bare = checked(eval_dps(with_passive(20195)));
    approx(bare.metrics[&CombinedDps], 225.);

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
    let off = checked(data.eval(gems.clone(), gem_metrics));
    set_var(&mut gems, ScenarioVar::RedSupportsSocketed, 10.0);
    let on = data.eval(gems, gem_metrics);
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
        let expected = [
            (MaxLife, 1050.),
            (MaxMana, 315.),
            (CritDamageReduction, 100.),
            (SelfImmunityCount, immunity),
        ];
        assert_pack_values(&data.pack, group.clone(), expected);
    }
    let metrics = &[MainHandAvgHit, CritChance];
    let before = data.eval(group.clone(), metrics).metrics;
    group.allocated_passives.push(57819);
    let linked = complete_metrics(data.eval(group, metrics));
    approx(linked[&MainHandAvgHit], before[&MainHandAvgHit]);
    approx(linked[&CritChance], before[&CritChance] * 1.2);
    // Distinguish unsupported passives from bonuses that leave damage unchanged.
    let rep_21453 = eval_dps(with_passive(21453));
    assert!(
        !rep_21453.complete,
        "unmodeled passive 21453 must stay incomplete"
    );
    let passive_metric = |id, metric| {
        let report = data.eval(with_passive(id), &[CombinedDps, metric]);
        let metrics = complete_metrics(report);
        approx(metrics[&CombinedDps], 225.0);
        metrics[&metric]
    };
    approx(passive_metric(5663, MaxEnduranceCharges), 4.0);
    assert!(passive_metric(59596, EsOnBlock) > 0.0);

    // Disabling charms must override an active charm event.
    let charm_mods = [
        ("charm_defend_with_double_armour_during_effect", 1.0),
        ("charm_gain_onslaught_during_effect", 1.0),
        ("life_recovery_from_flasks_also_recovers_energy_shield", 1.0),
    ];
    let mut charm = BuildSpec {
        base_armour: 1000.0,
        ..passive_build("w3_charm", &charm_mods)
    };
    let expected = [
        (Armour, 1000.0),
        (MovementSpeed, 100.0),
        (FlaskEsRecoveryMult, 100.0),
    ];
    assert_values(charm.clone(), expected);
    activate(&mut charm, ConditionKey::CharmActive);
    assert_values(charm.clone(), [(Armour, 2000.0), (MovementSpeed, 110.0)]);
    add_stat(&mut charm, "disabled", "cannot_use_charms", 1.);
    assert_values(charm, [(Armour, 1000.), (MovementSpeed, 100.)]);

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
    let rep = checked(eval_xml(&xml_pfx, &[MaxLife, Armour]));
    approx(rep.metrics[&MaxLife], witch_life + 20. * 1.5);
    approx(rep.metrics[&Armour], 500.0);

    // Remnant and parry modifiers must leave the Rage multiplier unchanged.
    for (pid, metric) in [(21121_u32, RemnantEffectMult), (20414_u32, ParryDebuffMult)] {
        let mut b = with_passive(pid);
        set_var(&mut b, ScenarioVar::Rage, 30.0);
        let rep = data.eval(b, &[CombinedDps, metric]);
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
    let minion_life = |build| data.eval(build, &[MinionMaxLife]);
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
    let session = data.session(ice);
    for (gem, reason) in [
        ("LightningBoltPlayer", "non_support_linked_skill"),
        (COMMUNION, "unmodeled_buff_support"),
        ("SupportAddedChaosDamagePlayer", "unmodeled_buff_support"),
        ("SupportVoranasSiege", "unmodeled_buff_support"),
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
    let report = data.eval(orphan, &[LifeRegen]);
    approx(report.metrics[&LifeRegen], 0.0);
    assert_reason(&report, "orphan_buff_support");
}

#[test]
fn gem_tags_and_corruption_follow_the_owner_and_level_only_once() {
    let data = imports();
    let xml = r#"<PathOfBuilding2><Build level="80" className="Witch" mainSocketGroup="1"/><Skills>
        <Skill><Gem skillId="LightningBoltPlayer" level="16" corruptLevel="1"/>
          <Gem skillId="SupportDiallasDesirePlayer" level="1"/></Skill>
        <Skill><Gem skillId="PurityOfLightningPlayer" level="16" corrupted="true" corruptLevel="0"/></Skill>
        <Skill><Gem skillId="ManaRemnantsPlayer" level="18"/></Skill>
    </Skills></PathOfBuilding2>"#;
    let (original, copy) = data.round_trip(&encode_pob_xml(xml));
    let mut b = copy.build;
    assert!(b.skill_corrupted && b.corrupted_buffs.contains("PurityOfLightningPlayer"));
    assert_eq!(b.skill_level, original.skill_level);
    b.scenario.apply_crit_average = false;
    b.scenario.base_resistance_penalty = 0.;
    let gem_levels = [
        ("all_skill_gem_level_+", 1.),
        ("aura_skill_gem_level_+", 1.),
        ("strength_skill_gem_level_+", 1.),
        ("corrupted_skill_gem_level_+", 1.),
        ("all_skill_gem_quality_+", 5.),
    ];
    add_passives(&mut b, "levels", &gem_levels);
    let r = checked(data.eval(b, &[MainHandAvgHit, LightningRes, ManaRemnantGain]));
    approx(r.metrics[&MainHandAvgHit], 297.5); // level 20 (17 + support + global + corruption)
    approx(r.metrics[&LightningRes], 43.); // level 20, 5 quality without the other group’s support
    approx(r.metrics[&ManaRemnantGain], 281.); // level 19, 5 quality
}

#[test]
fn observed_random_element_round_trips_without_selecting_an_unobserved_roll() {
    let data = imports();
    let var = ScenarioVar::RandomGainElement;
    let xml = |config: &str| build_xml(90, "Witch", &[EMPTY_TREE, EMPTY_ITEMS, config]);
    for (key, value) in [("FIRE", 1.), ("COLD", 2.), ("LIGHTNING", 3.)] {
        let config = format!(r#"<Config><Input name="physMode" string="{key}"/></Config>"#);
        let (original, restored) = data.round_trip(&encode_pob_xml(&xml(&config)));
        assert_eq!(original.scenario.vars[&var], value);
        assert_eq!(restored.build.scenario.vars[&var], value);
    }
    for input in [
        r#"<Placeholder name="physMode" string="FIRE"/>"#,
        r#"<Input name="physMode" string="AVERAGE"/>"#,
        r#"<Input name="physMode" string="INVALID"/>"#,
    ] {
        let b = data.build(&xml(&format!("<Config>{input}</Config>")));
        assert!(!b.scenario.vars.contains_key(&var));
        assert_eq!(
            b.import_unsupported
                .iter()
                .any(|e| e.reason == "invalid_config_input"),
            input.contains("INVALID")
        );
    }
}

#[test]
fn target_weakness_and_presence_speed_are_independent_config_inputs() {
    for (open, nearby, hit, aps) in [
        (false, true, 100., 1.4),
        (true, false, 150., 1.),
        (true, true, 150., 1.4),
    ] {
        let xml = format!(
            r#"<PathOfBuilding2><Build level="80" className="Witch"/><Config>
            <Input name="enemyIsBoss" string="Pinnacle"/>
            <Input name="conditionEnemyHasOpenWeakness" boolean="{open}"/>
            <Input name="conditionOpenWeaknessEnemyPresence" boolean="{nearby}"/>
        </Config></PathOfBuilding2>"#
        );
        let mut b = physical(100.);
        b.scenario = import_without_pack(&xml).build.scenario;
        add_passives(
            &mut b,
            "weakness",
            &[
                ("bloodlust_reveal_weakness", 1.),
                ("damage_+%_final_against_bloodlusting_enemies", 25.),
                ("movement_speed_+%_against_bloodlusting_enemies", 20.),
                ("skill_speed_+%_against_bloodlusting_enemies", 40.),
            ],
        );
        assert_values(
            b.clone(),
            [
                (MainHandAvgHit, hit),
                (CombinedAps, aps),
                (MovementSpeed, if nearby { 120. } else { 100. }),
            ],
        );
        b.scenario.conditions.remove(&ConditionKey::EnemyUnique);
        assert_values(b, [(MainHandAvgHit, hit)]);
    }
    let mut inflicted = physical(100.);
    activate(&mut inflicted, ConditionKey::EnemyHasOpenWeakness);
    assert_values(inflicted, [(MainHandAvgHit, 120.)]);
    let mut armoured = physical(100.);
    armoured.scenario.enemy_armour = Some(1000.);
    armoured.minion = Some(pobr_core::MinionSpec {
        base_damage: 100.,
        base_aps: 1.,
        damage_type: Some(pobr_core::DamageType::Physical),
        ..Default::default()
    });
    activate(&mut armoured, ConditionKey::EnemyHasOpenWeakness);
    // Enemy armour halves both hits first. Only the player's hit gets the 20% bonus.
    let session = pobr_core::Session::open(armoured.clone()).unwrap();
    let report = session.eval_with_sources(&[MainHandAvgHit]);
    let [hit] = report.hit_breakdown.as_slice() else {
        panic!("expected one player hit")
    };
    approx(hit.before_mitigation[0], 100.);
    approx(hit.after_mitigation[0], 60.);
    assert_values(armoured, [(MainHandAvgHit, 60.), (MinionAvgHit, 50.)]);
    let mut reveal = physical(100.);
    add_stat(&mut reveal, "reveal", "bloodlust_reveal_weakness", 1.);
    for rare in [false, true] {
        if rare {
            activate(&mut reveal, ConditionKey::EnemyRare);
        }
        let r = assert_values(reveal.clone(), [(MainHandAvgHit, 100.)]);
        assert_eq!(
            r.relevant_conditions
                .contains(&ConditionKey::EnemyHasOpenWeakness),
            rare
        );
    }
}

#[test]
fn ambiguous_config_does_not_grant_maximum_charges_or_full_mana() {
    let bad = r#"<PathOfBuilding2><Build level="80" className="Witch"/><Config>
        <Input name="conditionLowMana" boolean="true"/>
        <Input name="multiplierCurrentManaPercentage" number="101"/>
        <Input name="enemyColdPen" number="-1"/><Placeholder name="enemyColdPen" number="3"/>
        <Input name="conditionHighMana" boolean="true"/>
        <Input name="purpleFlameStacks" number="3.5"/>
        <Input name="usePowerCharges" boolean="true"/>
        <Input name="overridePowerCharges" number="1"/><Input name="overridePowerCharges" number="2"/>
        <Input name="useFrenzyCharges" boolean="false"/><Input name="overrideFrenzyCharges" number="3"/>
        <Input name="risingTempestFire" boolean="true"/><Input name="risingTempestCold" boolean="bad"/>
    </Config></PathOfBuilding2>"#;
    let b = import_without_pack(bad).build;
    assert!(
        has_import_issue(&b, "invalid_config_input")
            && has_import_issue(&b, "duplicate_config_input")
    );
    assert!(b.scenario.conditions.contains(&ConditionKey::OnLowMana));
    assert!(
        !b.scenario
            .vars
            .contains_key(&ScenarioVar::EnemyColdPenetration)
    );
    assert_eq!(b.use_max_charges, [false; 3]);
    assert!(!b.scenario.conditions.contains(&ConditionKey::HighMana));
    assert!(!b.scenario.vars.contains_key(&ScenarioVar::PurpleFlames));
    for v in [
        ScenarioVar::MissingManaPct,
        ScenarioVar::PowerCharges,
        ScenarioVar::FrenzyCharges,
        ScenarioVar::ElementalSkillsUsedLastEightSeconds,
    ] {
        assert!(!b.scenario.vars.contains_key(&v));
    }
}

#[test]
fn current_mana_round_trips_without_promoting_a_placeholder_or_clamping_overflow() {
    use ScenarioVar::{CurrentMana, MissingManaPct};
    let data = imports();
    let code = |field: &str| {
        format!(
            r#"<PathOfBuilding2><Build level="80" className="Witch"/>
        <Config><Placeholder name="multiplierCurrentManaPercentage" number="100"/>{field}</Config>
        </PathOfBuilding2>"#
        )
    };
    for (field, missing) in [
        ("", None),
        (
            r#"<Input name="conditionFullMana" boolean="true"/>"#,
            Some(0.),
        ),
        (r#"<Input name="conditionHighMana" boolean="true"/>"#, None),
        (
            r#"<Input name="multiplierCurrentManaPercentage" number="0"/>"#,
            Some(100.),
        ),
        (
            r#"<Input name="multiplierCurrentManaPercentage" number="65"/>"#,
            Some(35.),
        ),
    ] {
        let (_, imported) = data.round_trip(&encode_pob_xml(&code(field)));
        assert_eq!(
            imported.build.scenario.vars.get(&MissingManaPct).copied(),
            missing
        );
    }
    let bad = code(
        r#"<Input name="conditionFullMana" boolean="true"/>
        <Input name="multiplierCurrentManaPercentage" number="40"/>
        <Input name="multiplierCurrentManaPercentage" number="60"/>"#,
    );
    let b = data.build(&bad);
    assert!(has_import_issue(&b, "duplicate_config_input"));
    assert!(!b.scenario.vars.contains_key(&MissingManaPct));
    for points in [0., 1350.] {
        let imported = data.xml(&code(""));
        let mut build = imported.build;
        build.base_mana = 1000.;
        set_var(&mut build, CurrentMana, points);
        let saved = data.export(BuildDocument {
            build,
            meta: imported.meta.unwrap(),
        });
        let b = data.code(&saved).build;
        assert_eq!(b.scenario.vars[&CurrentMana], points);
        assert!(!b.scenario.vars.contains_key(&MissingManaPct));
        approx(data.eval(b, &[MaxMana]).skill_use["current_mana"], points);
    }
}

#[test]
fn legacy_automatic_charge_counts_do_not_create_native_overrides() {
    let data = imports();
    let xml = build_xml(
        90,
        "Witch",
        &[
            EMPTY_TREE,
            r#"<Config><Input name="useFrenzyCharges" boolean="true"/>
        <Input name="usePowerCharges" boolean="true"/><Input name="overridePowerCharges" number="0"/></Config>"#,
        ],
    );
    let input = data.xml(&xml);
    let mut doc = BuildDocument {
        build: input.build,
        meta: input.meta.unwrap(),
    };
    let expected = data.export(doc.clone());
    set_var(&mut doc.build, ScenarioVar::FrenzyCharges, 3.);
    let exported = data.export(doc);
    assert_eq!(exported, expected);
    let b = data.code(&exported).build;
    assert_eq!(b.use_max_charges, [false, true, false]);
    assert!(!b.scenario.vars.contains_key(&ScenarioVar::FrenzyCharges));
    approx(b.scenario.vars[&ScenarioVar::PowerCharges], 0.);
}

#[test]
fn export_reimports_active_stage_and_evaluates_equivalently() {
    use pobr_core::{BuildMeta, decode_build_code};
    let data = imports();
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
    <Placeholder name="enemyFirePen" number="3"/><Input name="enemyColdPen" number="5"/>
    <Input name="conditionBeenHitRecently" boolean="false"/>
    <Placeholder name="enemyColdPen" number="3"/><Input name="enemyLightningPen" number="0"/>
    <Input name="conditionTriggeredSkillRecently" boolean="true"/>
    <Input name="conditionBlockedAttackRecently" boolean="true"/>
    <Input name="conditionEnemyArmourBroken" boolean="true"/><Input name="multiplierArmourBreak" number="75"/>
    <Input name="overridePowerCharges" number="2"/><Input name="usePowerCharges" boolean="true"/>
    <Input name="useFrenzyCharges" boolean="true"/><Input name="overrideFrenzyCharges" number="0"/>
    <Input name="useEnduranceCharges" boolean="true"/><Input name="multiplierCurrentManaPercentage" number="63.5"/>
    <Input name="reservedNightguard" number="120"/><Input name="multiplierCombo" number="0"/>
    <Input name="conditionUsedTravelSkillRecently" boolean="true"/>
    <Input name="conditionNoLifeFlaskUsesLeft" boolean="true"/>
    <Input name="conditionCastSpellRecently" boolean="true"/>
    <Input name="conditionEnemyOnChilledGround" boolean="true"/>
    <Input name="conditionEnemyOnShockedGround" boolean="true"/>
    <Input name="conditionEnemyCoveredInAsh" boolean="true"/>
    <Input name="risingTempestFire" boolean="true"/>
    <Input name="risingTempestCold" boolean="false"/>
    <Input name="risingTempestLightning" boolean="true"/>
    <Input name="multiplierChannelling" number="1.5"/><Input name="stoicismSeconds" number="0"/>
    <Input name="companionInPresence" boolean="true"/>
    <Input name="purpleFlameStacks" number="0"/>
    <Input name="conditionEnemyHasOpenWeakness" boolean="true"/>
    <Input name="conditionOpenWeaknessEnemyPresence" boolean="true"/>
    <Input name="multiplierRage" number="12"/></Config></PathOfBuilding2>"#;
    let unknown = xml.replace("+10 to Strength", "+999 Imaginary Unicorn Power");
    let (unknown, copy) = data.round_trip(&encode_pob_xml(&unknown));
    assert_eq!(unknown.import_unsupported.len(), 1);
    assert_eq!(copy.build.import_unsupported, unknown.import_unsupported);
    let original = encode_pob_xml(xml);
    let (mut build, reimported) = data.round_trip(&original);
    let direct_meta = reimported.meta.unwrap();
    let sc = &reimported.build.scenario;
    assert!(sc.conditions.contains(&ConditionKey::EnemyArmourBroken));
    assert!(sc.conditions.contains(&ConditionKey::BlockedRecently));
    assert!(sc.conditions.contains(&ConditionKey::NotHitRecently));
    assert_eq!(sc.vars[&ScenarioVar::EnemyArmourRemoved], 75.);
    for b in [&build, &reimported.build] {
        approx(b.base_evasion, 7.);
        for flag in [
            ConditionKey::TriggeredSkillRecently,
            ConditionKey::UsedTravelSkillRecently,
            ConditionKey::NoLifeFlaskUses,
            ConditionKey::CastSpellRecently,
            ConditionKey::EnemyOnChilledGround,
            ConditionKey::EnemyOnShockedGround,
            ConditionKey::EnemyCoveredInAsh,
        ] {
            assert!(b.scenario.conditions.contains(&flag));
        }
        assert!(
            b.scenario
                .conditions
                .contains(&ConditionKey::EnemyHasOpenWeakness)
        );
        assert!(
            b.scenario
                .conditions
                .contains(&ConditionKey::OpenWeaknessInPresence)
        );
        assert_eq!(b.use_max_charges, [false, false, true]);
        assert!(!b.scenario.vars.contains_key(&ScenarioVar::EnduranceCharges));
        assert!(
            b.scenario
                .conditions
                .contains(&ConditionKey::CompanionInPresence)
        );
        for (k, v) in [
            (ScenarioVar::MissingManaPct, 36.5),
            (ScenarioVar::EnemyFirePenetration, 3.),
            (ScenarioVar::EnemyColdPenetration, 5.),
            (ScenarioVar::EnemyLightningPenetration, 0.),
            (ScenarioVar::PurpleFlames, 0.),
            (ScenarioVar::ReservedNightguard, 120.),
            (ScenarioVar::Combo, 0.),
            (ScenarioVar::ChannellingSeconds, 1.5),
            (ScenarioVar::StoicismSeconds, 0.),
            (ScenarioVar::PowerCharges, 2.),
            (ScenarioVar::FrenzyCharges, 0.),
            (ScenarioVar::ElementalSkillsUsedLastEightSeconds, 2.),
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
    let code = data.export(document);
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
    let copy = data.code(&code).build;
    assert_eq!(copy, build);
    let mut b_false = data.build(
        r#"<PathOfBuilding2><Build level="90" className="Witch"/><Config activeConfigSet="1"><ConfigSet id="1">
            <Input name="conditionBeenHitRecently" boolean="false"/>
            <Input name="conditionCritRecently" boolean="false"/>
            <Input name="conditionCastSpellRecently" boolean="false"/>
            <Input name="conditionDodgeRolledRecently" boolean="false"/>
        </ConfigSet></Config></PathOfBuilding2>"#,
    );
    for (pos, neg) in [
        (ConditionKey::BeenHitRecently, ConditionKey::NotHitRecently),
        (ConditionKey::CritRecently, ConditionKey::NotCritRecently),
        (
            ConditionKey::CastSpellRecently,
            ConditionKey::NotCastSpellRecently,
        ),
        (
            ConditionKey::DodgeRolledRecently,
            ConditionKey::NotDodgeRolledRecently,
        ),
    ] {
        assert!(b_false.scenario.conditions.contains(&neg));
        assert!(!b_false.scenario.conditions.contains(&pos));
    }
    let rt_false = data.code(&data.export(BuildDocument {
        build: b_false.clone(),
        meta: Default::default(),
    }));
    assert!(!rt_false.meta.expect("meta").has_native_inputs);
    assert!(rt_false.build.import_unsupported.is_empty());
    assert_eq!(
        rt_false.build.scenario.conditions,
        b_false.scenario.conditions
    );

    // Absent keys stay unset; positive + negative conflict exports boolean="true" cleanly without duplicates.
    let absent = data.build(
        r#"<PathOfBuilding2><Build level="90" className="Witch"/><Config activeConfigSet="1"><ConfigSet id="1"/></Config></PathOfBuilding2>"#,
    );
    for c in [
        ConditionKey::NotHitRecently,
        ConditionKey::BeenHitRecently,
        ConditionKey::NotCritRecently,
        ConditionKey::CritRecently,
        ConditionKey::NotCastSpellRecently,
        ConditionKey::CastSpellRecently,
        ConditionKey::NotDodgeRolledRecently,
        ConditionKey::DodgeRolledRecently,
    ] {
        assert!(!absent.scenario.conditions.contains(&c));
    }
    b_false.scenario.conditions.extend([
        ConditionKey::BeenHitRecently,
        ConditionKey::CritRecently,
        ConditionKey::CastSpellRecently,
        ConditionKey::DodgeRolledRecently,
    ]);
    let conflict_code = data.export(BuildDocument {
        build: b_false,
        meta: Default::default(),
    });
    let conflict_rt = data.code(&conflict_code);
    assert!(conflict_rt.build.import_unsupported.is_empty());

    let metrics = [MaxLife, MaxMana, CombinedDps, FireRes];
    let eval = |b| data.eval(b, &metrics).metrics;
    let expected = eval(build);
    assert!(expected[&CombinedDps] > 0.0);
    assert_eq!(eval(copy), expected);
}

#[test]
fn wave4_stat_set_index_child_support_granted_skill_and_fake_hit_poison() {
    let data = imports();

    let select_skill = |class: &str, main, gems: &str, items: &str| {
        let skills = skill_set_xml(main, &[gems]);
        let xml = build_xml(90, class, &[EMPTY_TREE, &skills, items]);
        data.xml(&xml)
    };
    // The second stat set borrows the first set's multiplier for poison without a hit.
    let bow = item_roll("NORMAL", &["Obliterator Bow"], &[]);
    let arrow = r#"<Gem skillId="PoisonBurstArrowPlayer" level="20" quality="20" enabled="true" statSetIndex="nil">
            <StatSetIndex grantedEffect="PoisonBurstArrowPlayer" index="2"/>
          </Gem>"#;
    let gear = gear_xml(&[("Weapon 1", &bow)]);
    let poison = select_skill("Ranger", 1, arrow, &gear).build;
    assert_eq!(poison.skill_level, Some(level_20("PoisonBurstArrowPlayer")));
    assert_eq!(poison.skill_set_index, 1);
    let rep_pba = data.eval(poison.clone(), &[MainHandAvgHit, PoisonDps, CombinedDps]);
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
    evasive.scenario.enemy_ailment_threshold = Some(100.);
    let on_hit = [
        ("all_damage_can_shock", 1.),
        ("all_damage_can_ignite", 1.),
        ("bleed_on_hit_with_attacks_%", 100.),
    ];
    add_passives(&mut evasive, "on_hit", &on_hit);
    let cloud = data.eval(
        evasive,
        &[MainHandAvgHit, PoisonDps, IgniteDps, ShockChance, BleedDps],
    );
    approx(cloud.metrics[&PoisonDps], rep_pba.metrics[&PoisonDps]);
    for id in [MainHandAvgHit, IgniteDps, ShockChance, BleedDps] {
        approx(cloud.metrics[&id], 0.);
    }
    let mut extended = poison;
    let duration_mods = [
        ("poison_duration_+%_per_poison_applied_recently", 10.),
        ("skill_effect_duration_+%", 20.),
    ];
    add_passives(&mut extended, "duration", &duration_mods);
    set_var(&mut extended, ScenarioVar::PoisonsAppliedRecently, 12.);
    link_main_support(&mut extended, "SupportSwiftAfflictionPlayerTwo");
    let r = data.eval(extended, &[PoisonDps]);
    approx(r.skill_use["poison_duration_seconds"], 4. * 2.2 * 0.9);

    // Crossbow ammo gems store stat set selection on their granted attack effect.
    let xbow = item_roll("NORMAL", &["Makeshift Crossbow"], &[]);
    let xbow_gear = gear_xml(&[("Weapon 1", &xbow)]);
    let ammo_xml = |children: &str| {
        format!(
            r#"<Gem skillId="FragmentationRoundsAmmoPlayer" level="20" quality="20" enabled="true" statSetIndex="nil">{children}</Gem>"#
        )
    };
    let ammo_set1 = select_skill(
        "Mercenary",
        1,
        &ammo_xml(
            r#"<StatSetIndex grantedEffect="FragmentationRoundsAmmoPlayer" index="1"/>
               <StatSetIndex grantedEffect="FragmentationRoundsPlayer" index="2"/>"#,
        ),
        &xbow_gear,
    )
    .build;
    assert_eq!(
        ammo_set1.skill_level,
        Some(level_20("FragmentationRoundsAmmoPlayer"))
    );
    assert_eq!(ammo_set1.skill_set_index, 1);
    let ammo_set0 = select_skill(
        "Mercenary",
        1,
        &ammo_xml(r#"<StatSetIndex grantedEffect="Unrelated" index="2"/>"#),
        &xbow_gear,
    )
    .build;
    assert_eq!(ammo_set0.skill_set_index, 0);
    let shot_only = select_skill(
        "Mercenary",
        1,
        &ammo_xml(r#"<StatSetIndex grantedEffect="FragmentationRoundsPlayer" index="2"/>"#),
        &xbow_gear,
    )
    .build;
    assert_eq!(shot_only.skill_set_index, 1);
    let rep_set1 = data.eval(ammo_set1, &[MainHandAvgHit, CombinedDps]);
    let rep_set0 = data.eval(ammo_set0, &[MainHandAvgHit, CombinedDps]);
    assert!(rep_set1.metrics[&MainHandAvgHit] > rep_set0.metrics[&MainHandAvgHit] * 10.);
    approx(
        rep_set1.skill_use["mana_cost"],
        rep_set0.skill_use["mana_cost"],
    );
    let bad_set = select_skill(
        "Mercenary",
        1,
        &ammo_xml(r#"<StatSetIndex grantedEffect="FragmentationRoundsPlayer" index="9"/>"#),
        &xbow_gear,
    )
    .build;
    assert_eq!(bad_set.skill_set_index, 8);
    let rep_bad = data.eval(bad_set, &[MainHandAvgHit, CombinedDps]);
    assert_reason(&rep_bad, "unknown_skill_set_index");
    approx(rep_bad.metrics[&CombinedDps], 0.);
    let invalid_set = select_skill(
        "Mercenary",
        1,
        &ammo_xml(r#"<StatSetIndex grantedEffect="FragmentationRoundsPlayer" index="0"/>"#),
        &xbow_gear,
    )
    .build;
    let rep_invalid = data.eval(invalid_set, &[MainHandAvgHit, CombinedDps]);
    assert_reason(&rep_invalid, "invalid_skill_set_index");
    approx(rep_invalid.metrics[&CombinedDps], 0.);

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
    let run = |b| {
        data.eval(
            b,
            &[CombinedAps, MainHandAvgHit, CombinedDps, TotalTriggerRate],
        )
    };
    let rep_d = run(triggered.clone());
    let curse = &rep_d.buff_stats["DespairPlayer"];
    approx(curse["spawn_limit"], 8.);
    approx(curse["spawn_interval_seconds"], 0.25);
    approx(rep_d.metrics[&CombinedAps], 8.0);
    approx(rep_d.metrics[&TotalTriggerRate], 8.);
    let mut observed = triggered.clone();
    set_var(&mut observed, ScenarioVar::TriggerRate, 3.);
    approx(run(observed).metrics[&CombinedAps], 3.);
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
    let mut shared_hit = triggered.clone();
    link_main_support(&mut shared_hit, "SupportImpendingDoomTwoPlayer");
    link_main_support(&mut shared_hit, "SupportWitheringTouchPlayer");
    shared_hit.scenario.enemy_ailment_threshold = Some(1000.);
    let hits = run(shared_hit);
    assert_rejected_stat(
        &hits,
        "complex_mechanic",
        "trigger_doom_blast_when_curse_is_removed",
    );
    assert!(
        hits.coverage_gate.unsupported.is_empty(),
        "{:?}",
        hits.coverage_gate
    );
    approx(hits.skill_use["wither_duration_seconds"], 4.);
    approx(
        hits.skill_use["expected_wither_per_hit"],
        base_hit * 1.75 / 1000.,
    );
    approx(hits.buff_stats["DespairPlayer"]["duration_mult"], 40.);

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
fn jewel_exposure_tracks_the_last_active_ruby_across_edits() {
    let data = imports();
    let emerald = item_roll(
        "RARE",
        &["Green", "Emerald"],
        &[
            "Inflict Elemental Exposure on Hit while you have a Ruby and an Emerald socketed in your tree",
        ],
    );
    let items = item_set_xml(
        &[
            &emerald,
            &life_roll("Red", "Ruby", 10),
            &item_roll("NORMAL", &["Time-Lost Ruby"], &[]),
        ],
        &equipped_slots(&[]),
    );
    let build = |rubies: &str| {
        let tree = format!(
            r#"<Tree activeSpec="1"><Spec nodes="2491,32763,344"><Sockets>
            <Socket nodeId="2491" itemId="1"/>{rubies}</Sockets></Spec></Tree>"#
        );
        let mut b = data.build(&build_xml(90, "Witch", &[&tree, &items]));
        b.spell_base = Some(spell(&[pobr_core::DamageType::Fire], 100.));
        b.scenario.enemy_resists[1] = 20.;
        set_var(&mut b, ScenarioVar::SecondsSinceHitOnTarget, 0.);
        b
    };
    let red = r#"<Socket nodeId="32763" itemId="2"/>"#;
    let extra = r#"<Socket nodeId="344" itemId="3"/>"#;
    let metrics = [MainHandAvgHit, MaxLife];
    let fresh = data.session(build(""));
    let expected = checked(fresh.eval(&metrics)).metrics;
    approx(expected[&MainHandAvgHit], 80.);
    let remove = BuildPatch::RemoveJewel { graph_id: 32763 };
    let refund = BuildPatch::DeallocatePassive { graph_id: 32763 };
    let mut session = data.session(build(red));
    let batch = session
        .eval_batch(
            &[vec![], vec![remove.clone()], vec![refund.clone()]],
            &metrics,
        )
        .unwrap();
    assert_eq!(batch.complete, [true; 3]);
    let life = expected[&MaxLife];
    approx(batch.values[0], 110.);
    assert_eq!(batch.values[1..], [life + 10., 80., life, 80., life]);
    session.apply_patch(&refund);
    session.apply_patch(&BuildPatch::AllocatePassive { graph_id: 32763 });
    approx(
        checked(session.eval(&metrics)).metrics[&MainHandAvgHit],
        110.,
    );
    session.apply_patch(&remove);
    assert_eq!(
        session.build().scenario.conditions,
        fresh.build().scenario.conditions
    );
    assert_eq!(checked(session.eval(&metrics)).metrics, expected);

    let two = data.session(build(&format!("{red}{extra}")));
    let one = checked(two.eval_patched(&[remove], &metrics));
    approx(one.metrics[&MainHandAvgHit], 110.);
    approx(one.metrics[&MaxLife], life);
}

#[test]
fn wave4_atziri_low_life_demon_form_breach_ingenuity_radius_jewels_and_tri_color() {
    let data = imports();

    // Reserve Life with four buffs and equip a mirrored ring plus three jewel colours.
    let communion = |buff| supported_gems(buff, None, COMMUNION);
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
    let build = data.build(&xml);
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
    let jewel = data.build(&upgraded);
    let implicit = data.build(&upgraded.replace("Radius: Small\n", ""));
    assert_eq!(implicit.radius_jewel_grants, jewel.radius_jewel_grants);
    assert_eq!(jewel.radius_jewel_grants.len(), 2);
    assert!(jewel.radius_jewel_grants.iter().all(|g| g.1 == 966));
    let upgraded = data.eval(jewel, &[MainHandAvgHit]);
    assert_no_unsupported_stat(&upgraded, "local_jewel_display_radius_change");
    let notable_effect = "local_jewel_notable_passive_in_radius_effect_+%";
    assert_no_unsupported_stat(&upgraded, notable_effect);
    // An upgraded Time-Lost jewel with zero radius-grant lines still strips the display marker.
    let plain_upgrade = xml.replace(radius, &format!("{radius}\nUpgrades Radius to Medium"));
    let plain_jewel = data.eval(data.build(&plain_upgrade), &[MainHandAvgHit]);
    assert_no_unsupported_stat(&plain_jewel, "local_jewel_display_radius_change");
    // Unrecognized or conflicting display radius values must remain fail-closed.
    let mut invalid_radius = data.build(&xml);
    add_stat(
        &mut invalid_radius,
        "jewel",
        "local_jewel_display_radius_change",
        4.,
    );
    let r_invalid = data.eval(invalid_radius, &[MainHandAvgHit]);
    assert!(
        r_invalid
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.stat_id == "local_jewel_display_radius_change" && u.value == 4.),
        "expected unrecognized local_jewel_display_radius_change=4 to fail closed: {:?}",
        r_invalid.coverage_gate.unsupported
    );
    let dup_upgrade = xml.replace(
        radius,
        &format!("{radius}\nUpgrades Radius to Medium\nUpgrades Radius to Large"),
    );
    let r_dup = data.eval(data.build(&dup_upgrade), &[MainHandAvgHit]);
    assert!(
        r_dup
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.stat_id == "local_jewel_display_radius_change"),
        "expected duplicate radius upgrade to fail closed: {:?}",
        r_dup.coverage_gate.unsupported
    );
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
    let session = data.session(build.clone());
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
    let has_v4_pack = data
        .pack
        .find_skill_level("HeraldOfIcePlayer", 0, 20)
        .is_some_and(|l| l.spirit_reservation > 0)
        && data
            .pack
            .passives
            .iter()
            .any(|n| n.graph_id == 32763 && n.pos.is_some());
    if has_v4_pack {
        let mut no_atziri = build.clone();
        no_atziri.life_reserved_groups.clear();
        for group in no_atziri.reservation_groups.iter_mut().flatten() {
            group.gems.retain(|gem| gem.skill_id != COMMUNION);
        }
        let mut no_atd = build.clone();
        no_atd.radius_jewel_grants.clear();
        let eval_hit = |b| data.eval(b, &[MainHandAvgHit]).metrics[&MainHandAvgHit];
        let batch = session
            .eval_batch(
                &[vec![BuildPatch::RemoveJewel { graph_id: 32763 }]],
                &[MainHandAvgHit],
            )
            .unwrap();
        for gid in [32763, 19955] {
            let mut partial = (*data.pack).clone();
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
        let mut b = skill("ArcPlayer", 20);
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
        data.eval(b, &[MainHandAvgHit, CombinedAps])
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

    // Twister's native hit interval is independent of attack speed.
    let tw = data.eval(
        BuildSpec {
            weapons: vec![main_hand(100., 2.0, 5.0)],
            ..skill("TwisterPlayer", 20)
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
    let data = imports();
    let passive_with = |stat: &str| {
        data.pack
            .passives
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
    let bow = item_roll("RARE", &["Test Bow", "Warmonger Bow"], &[]);
    let wand = item_roll(
        "RARE",
        &["Test Wand", "Withered Wand"],
        &["+100 to maximum Mana"],
    );
    let items = gear_xml(&[
        ("Weapon 1", &bow),
        ("Weapon 2", &wand),
        ("Amulet", &life_roll("Test Amulet", "Jade Amulet", 100)),
    ]);
    let xml = build_xml(90, "Ranger", &[&tree, &skills, config, &items]);
    let build = data.build(&xml);
    // Mystic Attunement adds 25% to the amulet. Arcane Archery halves the wand's bonus.
    assert_item_stat(&build, 3, "base_maximum_life", 125.0);
    assert_item_stat(&build, 2, "base_maximum_mana", 50.0);
    let session = data.session(build.clone());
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
fn item_grant_masks_follow_allocated_jewel_sockets_and_exclude_squire_slots() {
    let xml = r#"<PathOfBuilding2><Build level="80" mainSocketGroup="1" className="Warrior"/>
    <Skills>
      <Skill><Gem skillId="Main"/></Skill>
      <Skill source="Item:1:Unallocated"><Gem skillId="Unused"/></Skill>
      <Skill source="Item:2:Swap"><Gem skillId="Swap"/></Skill>
      <Skill source="Item:3:Shared"><Gem skillId="Shared"/></Skill>
      <Skill source="Item:4:Squire"><Gem skillId="SquireOnly"/></Skill>
      <Skill set2="false" source="Item:5:Third"><Gem skillId="Third"/></Skill>
    </Skills>
    <Tree><Spec nodes="22,33,44"><WeaponSet2 nodes="22"/><WeaponSet3 nodes="33"/>
      <Sockets><Socket nodeId="11" itemId="1"/><Socket nodeId="22" itemId="2"/></Sockets>
    </Spec></Tree>
    <Items activeItemSet="1">
      <Item id="1">Ruby</Item><Item id="2">Ruby</Item><Item id="3">Ruby</Item>
      <Item id="4">Sword</Item><Item id="5">Ruby</Item>
      <ItemSet id="1">
        <Slot name="Jewel 44" itemId="3"/><Slot name="Squire Weapon 1" itemId="4"/>
        <Slot name="Jewel 33" itemId="5"/>
      </ItemSet>
    </Items></PathOfBuilding2>"#;
    let groups = import_without_pack(xml).meta.unwrap().skill_groups;
    assert_eq!(groups[1].sets, Some([false; 3]));
    assert_eq!(groups[2].sets, Some([false, true, false]));
    assert_eq!(groups[3].sets, Some([true; 3]));
    assert_eq!(groups[4].sets, Some([false; 3]));
    assert_eq!(groups[5].sets, Some([false; 3]));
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
fn granted_slots_follow_passive_changes_and_survive_export() {
    use BuildPatch::{AllocatePassive as Add, DeallocatePassive as Remove};
    let data = imports();
    let coin = "Prospero's Coin";
    let items = gear_xml(&[
        (
            "Ring 3",
            &format!("{}\nCorrupted", life_roll("Ring", "Gold Ring", 20)),
        ),
        ("Prospero's Coin 1", &life_roll("One", coin, 7)),
        ("Prospero's Coin 2", &life_roll("Two", coin, 9)),
    ]);
    let xml = build_xml(80, "Shadow", &[EMPTY_TREE, &items]);
    let (b, restored) = data.round_trip(&encode_pob_xml(&xml));
    assert_eq!(restored.meta.unwrap().slot_item_ids.len(), 3);
    for mut build in [b, restored.build] {
        let count = "all_resistances_%_per_equipped_corrupted_item";
        add_stat(&mut build, "count", count, 3.);
        let mut session = data.session(build);
        let run = |s: &Session| complete_metrics(s.eval(&[MaxLife, FireRes, ChaosRes]));
        let base = run(&session);
        for (patch, bonus, resistance) in [
            (Add { graph_id: 1053 }, 16., 0.),
            (Add { graph_id: 34785 }, 36., 3.),
            (Remove { graph_id: 1053 }, 20., 3.),
            (Remove { graph_id: 34785 }, 0., 0.),
        ] {
            session.apply_patch(&patch);
            let m = run(&session);
            approx(m[&MaxLife], base[&MaxLife] + bonus);
            for id in [FireRes, ChaosRes] {
                approx(m[&id], base[&id] + resistance);
            }
        }
    }
}

#[test]
fn corrupted_equipment_excludes_socketed_jewels_and_the_inactive_set() {
    let data = imports();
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
    let mut b = data.build(&xml);
    assert_eq!(b.scenario.vars[&ScenarioVar::CorruptedItems], 1.);
    let gear_mods = [
        ("base_spirit", 100.),
        ("spirit_+%_per_equipped_corrupted_item", 1.),
        (
            "base_chaos_damage_resistance_%_per_equipped_corrupted_item",
            2.,
        ),
    ];
    add_passives(&mut b, "equipped", &gear_mods);
    assert_pack_values(&data.pack, b, [(Spirit, 101.), (ChaosRes, 2.)]);
}

#[test]
fn campaign_rewards_do_not_count_as_small_passives_or_radius_targets() {
    let mut b = BuildSpec {
        // Three Spirit rewards, Candlemass, Flame Core and a small resistance passive.
        allocated_passives: vec![14354, 46213, 55625, 17386, 49123, 53123, 41263],
        ..Default::default()
    };
    let check = |b: &BuildSpec, res, life| {
        let expected = [
            (Spirit, 100.),
            (FireRes, 10. + res),
            (ColdRes, res),
            (MaxLife, 1020. + life),
        ];
        assert_pack(b.clone(), expected);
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
    let data = imports();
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
    let imported = data.xml(xml);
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

const THAWING: &str = "Rarity: NORMAL\nThawing Charm\nImplicits: 1\nUsed when you become Frozen";
const LIFE_FLASK: &str = "Rarity: NORMAL\nUltimate Life Flask\nImplicits: 0";
const MANA_FLASK: &str = "Rarity: NORMAL\nUltimate Mana Flask\nImplicits: 0";

#[track_caller]
fn expect_flask(report: &EvalReport, matches: impl Fn(&FlaskReport) -> bool) -> &FlaskReport {
    report.flasks.iter().find(|f| matches(f)).unwrap()
}

#[test]
fn bounty_pays_each_item_once_for_the_skill_that_killed() {
    let data = imports();
    let second = format!("{THAWING}\n20% increased Charges gained");
    let items = [
        ("Flask 1", LIFE_FLASK),
        ("Flask 2", MANA_FLASK),
        ("Charm 1", THAWING),
        ("Charm 2", &second),
    ];
    let mut b = data.gear(&items);
    let (main, linked, other) = (
        "LightningBoltPlayer",
        "HeraldOfBloodPlayer",
        "HeraldOfChayulaPlayer",
    );
    let support = "SupportBountyPlayer";
    b.skill_level = Some(level_20(main));
    b.active_buffs = [linked, other].map(level_20).into();
    b.active_buff_supports = buff_links(&[(linked, support)]);
    let charge_gain = [
        ("life_flask_charges_gained_+%", 20.),
        ("charm_charges_gained_+%", 30.),
    ];
    add_passives(&mut b, "gain", &charge_gain);
    let eval = |b: &BuildSpec| data.eval(b.clone(), &[CombinedDps]);
    let missing = eval(&b);
    assert_reason(&missing, "missing_scenario_input:enemy_blood_loss");
    approx(missing.buff_stats[linked]["base_charges_on_kill"], 5.);
    assert!(!missing.skill_use.contains_key("base_charges_on_kill"));
    assert!(!missing.buff_stats[other].contains_key("base_charges_on_kill"));
    set_var(&mut b, ScenarioVar::EnemyBloodLoss, 80.);
    set_var(&mut b, ScenarioVar::ConsumedDecay, 50.);
    let report = checked(eval(&b));
    assert_eq!(report.flasks.len(), 4);
    let mut wasting = b.clone();
    add_stat(&mut wasting, "wasting", "abyssal_wasting_on_hit", 1.);
    add_stat(&mut wasting, "reward", WASTING_CHARGES, 100.);
    let reward = "enemy_flask_charge_bonus_pct";
    for (age, bonus) in [(0., Some(100.)), (6., None)] {
        set_var(&mut wasting, ScenarioVar::SecondsSinceHitOnTarget, age);
        let r = checked(eval(&wasting));
        assert_eq!(r.skill_use.get(reward).copied(), bonus);
        assert_eq!(r.flasks, report.flasks);
    }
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
    let direct = checked(eval(&b));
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
fn local_flask_rolls_and_charm_events_follow_their_own_items() {
    use pobr_core::CharmEvent;
    let data = imports();
    let life_roll = item_roll(
        "RARE",
        &["First", "Ultimate Life Flask", "Quality: 20"],
        &[
            "20% increased Amount Recovered",
            "20% increased maximum Charges",
            "50% increased Recovery rate",
            "20% reduced Charges per use",
        ],
    );
    let mana_roll = item_roll(
        "RARE",
        &["Second", "Ultimate Mana Flask"],
        &["10% increased Amount Recovered"],
    );
    let first = "Rarity: RARE\nThird\nThawing Charm\nImplicits: 1\nUsed when you become Frozen\n20% increased Duration";
    let import = |charm: &str, extra: Option<&str>| {
        let mut items = vec![
            ("Flask 1", life_roll.as_str()),
            ("Flask 2", &mana_roll),
            ("Charm 1", charm),
        ];
        if let Some(roll) = extra {
            items.push(("Charm 6", roll));
        }
        data.gear(&items)
    };
    let mut b = import(first, None);
    let eval = |b: &BuildSpec| data.eval(b.clone(), &[FlaskRecoveryMult]);
    let r = checked(eval(&b));
    assert_eq!(r.flasks.len(), 3);
    let life = expect_flask(&r, |f| f.life > 0.0);
    approx(life.life, 920.0 * 1.2 * 1.2);
    approx(life.duration_seconds, 2.0);
    assert_eq!(
        (life.max_charges, life.charges_used, life.uses_from_full),
        (90, 8, 11)
    );
    let mana = expect_flask(&r, |f| f.mana > 0.0);
    approx(mana.mana, 341.0);
    approx(mana.duration_seconds, 3.0);
    approx(r.metrics[&FlaskRecoveryMult], 100.0);
    let charm = expect_flask(&r, |f| f.trigger.is_some());
    approx(charm.duration_seconds, 3.6);
    assert!(!charm.triggered);

    // Two physical slots can have the same base but different local rolls.
    let extra = THAWING.replace("Implicits:", "Quality: 10\nImplicits:");
    let mut empowered = import(first, Some(&extra));
    let pair = checked(eval(&empowered));
    let durations: Vec<_> = pair
        .flasks
        .iter()
        .filter(|f| f.base_id == charm.base_id)
        .map(|f| (f.charm_slot, f.duration_seconds))
        .collect();
    assert_eq!(durations, [(Some(1), 3.6), (Some(6), 3.3)]);

    let cross = format!(
        "{first}
Recover Life equal to 40% of Mana Flask's Recovery Amount when used
Recover Mana equal to 20% of Life Flask's Recovery Amount when used
50% of Chaos damage you prevent when Hit Recouped as Life and Mana during effect
Grants a Frenzy Charge on use"
    );
    let mut linked = import(&cross, Some(&extra));
    let charm_mods = [
        ("charm_effect_+%", 20.),
        (
            "charms_%_chance_on_use_to_use_another_charm_without_consuming_charges",
            15.,
        ),
        ("rage_gained_on_life_flask_use", 8.),
        ("mana_recovery_from_flasks_also_recovers_life_%", 25.),
    ];
    add_passives(&mut linked, "uses", &charm_mods);
    set_var(&mut linked, ScenarioVar::Rage, 28.);
    let projected = checked(data.eval(linked.clone(), &[CharmLifeRecovery, CharmManaRecovery]));
    let [slot1, slot6] =
        [1, 6].map(|slot| expect_flask(&projected, |f| f.charm_slot == Some(slot)));
    approx(projected.flasks[life.base_index].on_use["rage_on_use"], 2.);
    approx(slot1.life, mana.mana * 0.4 * 1.2);
    approx(slot1.mana, life.life * 0.2 * 1.2);
    approx(slot1.on_use["frenzy_charges_per_trigger"], 1.);
    approx(slot1.on_use["chaos_recoup_pct"], 60.);
    assert!(!slot6.on_use.contains_key("chaos_recoup_pct"));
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

    empowered.packets.push(item_pkt(
        "chest",
        SlotKind::Armour,
        &[
            ("gain_wildwood_empowerment_bonus_per_charm", 1., false),
            ("cannot_use_charms", 1., false),
        ],
    ));
    let check_freeze = |build: &BuildSpec| {
        let report = checked(eval(build));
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
    let updated = checked(eval(&b));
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
    let on_use = [
        ("flasks_%_chance_to_not_consume_charges", 20.),
        ("mana_recovery_from_flasks_also_recovers_life_%", 10.),
        ("life_recovery_from_flasks_also_recovers_ward_%", 15.),
        (
            "using_mana_flask_grants_%_recovery_amount_as_guard_for_4s",
            100.,
        ),
    ];
    add_passives(&mut use_flask, "on_use", &on_use);
    for (time, guard, share) in [(0., 341., 0.), (4., 0., 0.34)] {
        set_var(&mut use_flask, ScenarioVar::SecondsSinceManaFlaskUse, time);
        if time > 0. {
            activate(&mut use_flask, ConditionKey::HasAllyInPresence);
        }
        let r = checked(data.eval(use_flask.clone(), &[GuardPool, CombinedDps]));
        let f = expect_flask(&r, |f| f.base_id == mana.base_id);
        approx(f.life, 34.1);
        assert_eq!(r.metrics[&CombinedDps], 0.);
        approx(f.on_use["ally_mana"], f.mana * share);
        approx(f.on_use["ally_life"], f.life * share);
        let lf = expect_flask(&r, |f| f.base_id == life.base_id);
        approx(lf.on_use["ward_recovered"], 0.15 * lf.life);
        approx(
            f.on_use["expected_uses_from_full"],
            f64::from(f.uses_from_full) * 1.25,
        );
        approx(r.metrics[&GuardPool], guard);
    }
    // Explicit expired clock (`4s >= 4s`) must NOT falsely activate flask guard even with `GuardActive = true`.
    let mut expired_with_toggle = use_flask.clone();
    activate(&mut expired_with_toggle, ConditionKey::GuardActive);
    approx(
        checked(data.eval(expired_with_toggle, &[GuardPool])).metrics[&GuardPool],
        0.,
    );
    // `GuardActive` toggle activates the 4s flask guard when no explicit clock is set.
    let mut guard_toggle = use_flask.clone();
    guard_toggle
        .scenario
        .vars
        .remove(&ScenarioVar::SecondsSinceManaFlaskUse);
    approx(
        checked(data.eval(guard_toggle.clone(), &[GuardPool])).metrics[&GuardPool],
        0.,
    );
    activate(&mut guard_toggle, ConditionKey::GuardActive);
    let r_guard_toggle = checked(data.eval(guard_toggle.clone(), &[GuardPool]));
    approx(r_guard_toggle.metrics[&GuardPool], 341.);
    assert!(
        r_guard_toggle
            .relevant_vars
            .contains(&ScenarioVar::SecondsSinceManaFlaskUse)
    );
    // Independent `GuardPool` sources (`gain_X_guard_on_stun`) take the maximum rather than summing.
    for (stun_guard, expected) in [(200., 341.), (500., 500.)] {
        let mut combined_guard = guard_toggle.clone();
        activate(&mut combined_guard, ConditionKey::StunnedEnemyRecently);
        add_stat(
            &mut combined_guard,
            "stun_guard",
            "gain_X_guard_on_stun",
            stun_guard,
        );
        approx(
            checked(data.eval(combined_guard, &[GuardPool])).metrics[&GuardPool],
            expected,
        );
    }
    // 0 mana flasks (e.g. Karui Artefacts on a Blood Magic build): modeled cleanly with 0 Guard.
    let no_mana_flask = passive_build(
        "karui_artefacts",
        &[(
            "using_mana_flask_grants_%_recovery_amount_as_guard_for_4s",
            100.,
        )],
    );
    approx(
        checked(data.eval(no_mana_flask, &[GuardPool])).metrics[&GuardPool],
        0.,
    );
    // 2 distinct mana flasks: fails closed with `ambiguous_flask_base` and rolls back 1 slot.
    let mut multi_mana = guard_toggle.clone();
    multi_mana.equipped_bases.push((
        SlotKind::Flask,
        "Metadata/Items/Flasks/FourFlaskMana1".into(),
    ));
    let r_multi_mana = data.eval(multi_mana, &[GuardPool]);
    assert_rejected_stat(
        &r_multi_mana,
        "ambiguous_flask_base",
        "using_mana_flask_grants_%_recovery_amount_as_guard_for_4s",
    );
    assert_eq!(r_multi_mana.metrics[&GuardPool], 0.);
    assert_eq!(
        r_multi_mana.coverage_gate.modeled_slots + 1,
        r_guard_toggle.coverage_gate.modeled_slots
    );
    // Life flask Guard: 1 life flask grants 50% of life recovery; 2 distinct life flasks fail closed with `ambiguous_flask_base`.
    let mut single_life_guard = b.clone();
    activate(&mut single_life_guard, ConditionKey::GuardActive);
    add_stat(
        &mut single_life_guard,
        "life_guard",
        "gain_%_of_total_life_recovery_as_guard_for_4_seconds_on_life_flask_use",
        50.,
    );
    let r_single_life = checked(data.eval(single_life_guard.clone(), &[GuardPool]));
    let expected_life_guard =
        0.50 * expect_flask(&r_single_life, |f| f.base_id == life.base_id).life;
    assert!(expected_life_guard > 0.);
    approx(r_single_life.metrics[&GuardPool], expected_life_guard);
    let extra_life_base = if life.base_id.ends_with('1') {
        "Metadata/Items/Flasks/FourFlaskLife2"
    } else {
        "Metadata/Items/Flasks/FourFlaskLife1"
    };
    single_life_guard
        .equipped_bases
        .push((SlotKind::Flask, extra_life_base.into()));
    let r_multi_life = data.eval(single_life_guard, &[GuardPool]);
    assert_rejected_stat(
        &r_multi_life,
        "ambiguous_flask_base",
        "gain_%_of_total_life_recovery_as_guard_for_4_seconds_on_life_flask_use",
    );
    assert_eq!(r_multi_life.metrics[&GuardPool], 0.);
    assert_eq!(
        r_multi_life.coverage_gate.modeled_slots + 1,
        r_single_life.coverage_gate.modeled_slots
    );
    b.equipped_bases
        .push((SlotKind::Flask, life.base_id.clone()));
    let duplicate = eval(&b);
    assert!(duplicate.flasks.iter().all(|f| f.base_id != life.base_id));
    assert_rejected(&duplicate, |u| u.stat_id == "local_max_charges_+%");
}

#[test]
fn reverie_uses_header_rarity_and_never_treats_recovery_as_a_flask_use() {
    let data = imports();
    let life_id = "Metadata/Items/Flasks/FourFlaskLife9";
    let stats = [
        (
            "non_unique_life_flasks_always_applied_with_no_instant_recovery_only_to_you",
            1.,
        ),
        ("unique_body_armour_life_flask_life_recovery_+%_final", -50.),
        ("chaos_resistance_+_while_using_flask", 20.),
        ("recovery_from_flasks_applies_to_allies_in_presence_%", 50.),
        ("life_recovery_from_flasks_also_recovers_mana_%", 25.),
        ("remove_bleed_on_life_flask_use", 1.),
        (
            "gain_%_of_total_life_recovery_as_guard_for_4_seconds_on_life_flask_use",
            100.,
        ),
    ];
    let import = |life: &str| {
        let mut b = data.gear(&[("Flask 1", life), ("Flask 2", MANA_FLASK)]);
        add_passives(&mut b, "reverie", &stats);
        b.scenario.base_resistance_penalty = 0.;
        activate(&mut b, ConditionKey::HasAllyInPresence);
        set_var(&mut b, ScenarioVar::SecondsSinceLifeFlaskUse, 0.);
        b
    };
    let unique = item_roll("UNIQUE", &["Test", "Ultimate Life Flask"], &[]);
    let magic = item_roll(
        "MAGIC",
        &["Ultimate Life Flask"],
        &["{tags:flask}20% increased Amount Recovered"],
    );
    let run = |b| data.eval(b, &[GuardPool, ChaosRes, LifeRegen]);
    // A native build may have the equipped base and rarity without the original clipboard text.
    for rarity in [Some(false), Some(true), None] {
        let mut native = import(LIFE_FLASK);
        if let Some(unique) = rarity {
            native.flask_unique.insert(life_id.into(), unique);
        } else {
            native.flask_unique.clear();
        }
        let code = data.export(BuildDocument {
            build: native.clone(),
            meta: Default::default(),
        });
        if rarity == Some(true) {
            let raw = pobr_core::decode_build_code(&code).unwrap().raw_items;
            assert!(
                raw.iter()
                    .any(|s| s.contains(life_id) && s.contains("Rarity: UNIQUE"))
            );
        }
        let restored = data.code(&code).build;
        assert_eq!(restored.flask_unique, native.flask_unique);
        let r = run(restored);
        if rarity.is_none() {
            assert_reason(&r, "missing_flask_rarity");
        } else {
            assert_complete(&r);
        }
        assert_eq!(r.flasks, run(native).flasks);
    }
    for (item, mult) in [(LIFE_FLASK, 1.), (&magic, 1.2), (&unique, 0.)] {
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
        let r = checked(run(b));
        approx(r.metrics[&GuardPool], 0.);
        approx(r.metrics[&ChaosRes], if mult > 0. { 20. } else { 0. });
        let life = expect_flask(&r, |f| f.base_id == life_id);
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
        let mana = expect_flask(&r, |f| f.mana > 0.);
        approx(mana.mana, 310.);
        approx(mana.on_use["ally_mana"], 155.);
        assert!(mana.uses_from_full > 0);
        assert!(mana.continuous.is_empty());
    }

    for (conflict, reason) in [
        (true, "conflicting_flask_rarity"),
        (false, "missing_flask_rarity"),
    ] {
        let mut b = import(LIFE_FLASK);
        if conflict {
            let mut packet = item_pkt(
                "conflict",
                SlotKind::Flask,
                &[("local_max_charges_+%", 20., true)],
            );
            packet.provenance.entity_id = life_id.into();
            packet.provenance.unique = Some(true);
            b.packets.push(packet);
        } else {
            b.flask_unique.clear();
        }
        let r = run(b);
        assert_reason(&r, reason);
        approx(r.metrics[&ChaosRes], 0.);
        assert!(r.flasks.iter().all(|f| f.continuous.is_empty()));
    }

    let mut b = import(&unique);
    activate(&mut b, ConditionKey::UsedManaFlaskRecently);
    activate(&mut b, ConditionKey::DuringFlask);
    approx(run(b).metrics[&ChaosRes], 20.);

    let mut session = data.session(import(LIFE_FLASK));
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
    let data = imports();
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
    let mut b = data.gear(&[("Flask 1", &life), ("Flask 2", MANA_FLASK)]);
    b.class_name.clear();
    let cleanses: [(&str, &[&str]); 2] = [
        ("life", &["bleed", "corrupted_blood", "poison"]),
        ("mana", &["chill", "shock", "ignite", "curse"]),
    ];
    for (resource, effects) in cleanses {
        for effect in effects {
            let key = format!("remove_{effect}_on_{resource}_flask_use");
            add_stat(&mut b, effect, &key, 1.);
        }
    }
    let expiry_mods = [
        ("life_flask_effects_are_not_removed_at_full_life", 1.),
        (
            "gain_x_rage_on_life_flask_effect_ended_if_at_least_200_strength",
            21.,
        ),
    ];
    add_passives(&mut b, "expiry", &expiry_mods);
    set_var(&mut b, ScenarioVar::Rage, 20.);
    for strength in [199., 200.] {
        let mut build = b.clone();
        add_stat(&mut build, "str", "additional_strength", strength);
        let r = assert_pack_values(&data.pack, build, [(SelfImmunityCount, 0.)]);
        let life = &expect_flask(&r, |f| f.life > 0.).on_use;
        let mana = &expect_flask(&r, |f| f.mana > 0.).on_use;
        for ((_, effects), (target, other)) in
            cleanses.into_iter().zip([(life, mana), (mana, life)])
        {
            for effect in effects {
                let key = format!("removes_{effect}");
                approx(target[&key], 1.);
                assert!(!other.contains_key(&key));
            }
        }
        for key in [
            "persists_at_full_life",
            "does_not_queue",
            "cannot_use_manually",
            "used_on_perfect_timing",
        ] {
            approx(life[key], 1.);
            assert!(!mana.contains_key(key));
        }
        approx(life["perfect_timing_window_mult"], 210.);
        assert_eq!(
            life.get("rage_on_expiry"),
            (strength == 200.).then_some(&10.)
        );
    }
    for (id, value, reason) in [
        ("remove_chill_on_life_flask_use", 1., "unmapped_stat_id"),
        (
            "remove_random_ailment_on_mana_flask_use",
            1.,
            "in_game_random_effect",
        ),
        ("remove_bleed_on_life_flask_use", 2., "unmapped_stat_id"),
    ] {
        let mut bad = b.clone();
        add_stat(&mut bad, "invalid", id, value);
        assert_rejected_stat(&data.eval(bad, &[]), reason, id);
    }
}

#[test]
fn flask_expiry_and_expended_charms_do_not_change_full_charge_previews() {
    use pobr_core::CharmEvent;
    let data = imports();
    let item = item_roll(
        "UNIQUE",
        &["Olroth's Resolve", "Ultimate Life Flask"],
        &[
            "Lose 50% of current Runic Ward when Effect ends to gain",
            "200% of that amount as Guard for 10 seconds",
        ],
    );
    let mut b = data.gear(&[("Flask 1", &item), ("Charm 6", THAWING)]);
    b.allocated_passives.push(18280);
    add_stat(&mut b, "ward", "base_maximum_ward", 800.);
    set_var(&mut b, ScenarioVar::MissingWardPct, 25.);
    set_var(&mut b, ScenarioVar::SecondsSinceLifeFlaskUse, 4.);
    let index = b.packets.iter().position(|p| p.slots.len() == 3).unwrap();
    let last = b.packets[index].slots.pop().unwrap();
    b.scenario.charm_event = Some(CharmEvent::Freeze);
    for count in 2..=4 {
        let r = data.eval(b.clone(), &[GuardPool, MaxWard, MaxMana]);
        approx(r.metrics[&MaxWard], 800.);
        approx(
            r.skill_use["ward_before_hit"],
            if count == 2 { 600. } else { 300. },
        );
        let [flask, charm] = r.flasks.as_slice() else {
            panic!()
        };
        assert!(flask.life > 0.);
        assert!(charm.uses_from_full > 0 && charm.triggered);
        approx(
            charm.on_use["expended_mana_cost"],
            r.metrics[&MaxMana] * 0.20,
        );
        match count {
            2 => {
                assert!(!r.complete);
                assert_only_reason(&r, "invalid_flask_parameters", 2);
                approx(r.metrics[&GuardPool], 0.);
                assert!(!flask.on_use.contains_key("guard_on_expiry"));
            }
            3 => {
                assert!(r.complete, "{:?}", r.coverage_gate.unsupported);
                approx(r.metrics[&GuardPool], 600.);
                approx(flask.on_use["ward_lost_on_expiry"], 300.);
                approx(flask.on_use["guard_on_expiry"], 600.);
                approx(flask.on_use["guard_duration_seconds"], 10.);
            }
            _ => {
                assert!(!r.complete);
                assert_only_reason(&r, "complex_mechanic", 1);
                approx(r.metrics[&GuardPool], 600.);
            }
        }
        b.packets[index].slots.push(last.clone());
    }
}

#[test]
fn bloodwell_consumes_the_flask_and_only_applies_during_the_buff() {
    use pobr_core::ScenarioVar::{SecondsSinceManaFlaskUse, SkillLifeCost};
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
        let mut b = b.clone();
        if let Some(t) = time {
            set_var(&mut b, SecondsSinceManaFlaskUse, t);
        }
        let r = assert_pack(b, [(CombinedDps, 225. * bonus)]);
        let f = &r.flasks[0];
        assert_eq!(
            (f.charges_used, f.mana, f.on_use["charges_from_skill"]),
            (150, 0., 15.)
        );
    }
}

#[test]
fn remnant_generation_is_not_an_attack_or_a_pickup() {
    let id = "MetaRemnantsOfKalguurPlayer";
    let mut b = BuildSpec {
        skill_quality: 20,
        linked_supports: vec!["SupportAdditionalRemnantTwoPlayer".into()],
        allocated_passives: vec![46124, 63739, 20677, 49189],
        ..skill(id, 20)
    };
    for (age, life, mana) in [(0., 20., 18.), (4., 0., 12.)] {
        set_var(&mut b, ScenarioVar::SecondsSinceRemnantPickup, age);
        let r = pack_eval(b.clone(), &[CombinedDps, LifeRegen, ManaRegen]);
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
    let data = imports();
    let tree = r#"<Tree><Spec nodes="15622"><Overrides><VariantOverride nodeId="15622" effectId="53147"/></Overrides></Spec></Tree>"#;
    let skills = r#"<Skills><Skill><Gem skillId="LightningBoltPlayer" level="20"/></Skill>
        <Skill source="Tree:15622"><Gem skillId="LeylinesPlayer" level="20"/></Skill></Skills>"#;
    let xml = build_xml(90, "Shadow", &[tree, skills]);
    let (b, imported) = data.round_trip(&encode_pob_xml(&xml));
    let id = "AscendancyLeylinesPlayer";
    assert!(b.active_buffs.contains(&level_20(id)));
    assert_eq!(b.active_buffs, imported.build.active_buffs);
    let run = |b| data.eval(b, &[CombinedDps]);
    let active = checked(run(b.clone()));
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
    let chosen = "AscendancyLeylinesPlayer";
    let normal = "LeylinesPlayer";
    for (skill, extra, life) in [
        (chosen, false, 1000.),
        (chosen, true, 934.),
        (normal, true, 736.),
    ] {
        let mut group = communion_group(skill);
        let links = &mut group.2;
        if extra {
            links.push("SupportClarityPlayer".into());
        }
        let b = BuildSpec {
            allocated_passives: vec![15622],
            passive_variant_overrides: vec![(15622, 53147)],
            active_buffs: vec![level_20(chosen), level_20(normal)],
            active_buff_supports: links.iter().map(|s| (skill.into(), s.clone())).collect(),
            life_reserved_groups: vec![group],
            ..Default::default()
        };
        let r = assert_pack(b, [(LifeBeforeHit, life)]);
        let added = if extra && skill == chosen { 10. } else { 0. };
        assert_buff_stats(&r, &[(chosen, "support_spirit_reservation", added)]);
    }
    for (variant, id, cost) in [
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
            ..skill(id, 20)
        };
        let r = pack_eval(b, &[MaxLife]);
        approx(r.skill_use["ward_cost"], cost);
        assert_buff_stats(&r, &[("CurseOfRepulsionPlayer", "ward_cost", 16.)]);
    }
}

#[test]
fn buff_capacity_and_peak_overlap_are_independent_of_observed_stacks() {
    let (edge, aura) = ("JaggedEdgePlayer", "MalicePlayer");
    let mut b = physical(100.);
    b.active_buffs = [edge, aura].map(level_20).into();
    let run = |b| checked(pack_eval(b, &[MainHandAvgHit, CritChance]));
    let peak = "peak_critical_weakness_stacks";
    let r = run(b.clone());
    assert_buff_stats(&r, &[(edge, "max_stacks", 21.), (aura, peak, 8.)]);
    approx(r.metrics[&MainHandAvgHit], 100.);
    approx(r.metrics[&CritChance], 0.);

    b.active_buff_qualities = b.active_buffs.clone();
    add_stat(&mut b, "duration", "skill_effect_duration_+%", 25.);
    set_var(&mut b, ScenarioVar::JaggedEdges, 99.);
    set_var(&mut b, ScenarioVar::CriticalWeaknessStacks, 4.9);
    let r = run(b);
    assert_buff_stats(
        &r,
        &[
            (edge, "max_stacks", 23.),
            (edge, "duration_seconds", 10.),
            (aura, "stack_interval_seconds", 0.51),
            (aura, peak, 10.),
        ],
    );
    approx(r.metrics[&MainHandAvgHit], 100. + 23. * 3.5);
    approx(r.metrics[&CritChance], 0.04);
}

#[test]
fn mote_capacity_counts_enabled_active_gems_but_never_assumes_full_stacks() {
    use ScenarioVar::{DexterityMotes, IntelligenceMotes, StrengthMotes};
    let data = imports();
    let xml = build_xml(
        90,
        "Mercenary",
        &[r#"<Skills><Skill>
        <Gem skillId="SunderPlayer" level="20"/><Gem skillId="SupportAddedFireDamagePlayer"/>
        </Skill><Skill><Gem skillId="GhostDancePlayer" level="20"/>
        <Gem skillId="ArcticArmourPlayer" level="20" enabled="false"/></Skill>
        <Skill source="Item:1"><Gem skillId="IceShotPlayer" level="20"/></Skill></Skills>"#],
    );
    let gems = data.build(&xml).socketed_skills;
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
    let run = |b| data.eval(b, metrics);
    let empty = run(b.clone());
    assert_reason(&empty, "missing_scenario_input:strength_motes");
    b.scenario.vars.extend([
        (StrengthMotes, 9.),
        (DexterityMotes, 9.),
        (IntelligenceMotes, 0.),
    ]);
    let full = checked(run(b.clone()));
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
    let data = imports();
    let global = [("base_spirit", 100.), ("spirit_+%", 20.)];
    for (hand, spirit, roll) in [
        ("Weapon 1", 150., "50% increased Spirit"),
        ("Weapon 2", 150., "50% increased Spirit"),
        ("Weapon 2", 0., "100% reduced Spirit"),
        ("Weapon 1", 100., ""),
    ] {
        let sceptre =
            format!("Rarity: RARE\nTest\nOmen Sceptre\nSpirit: {spirit}\nImplicits: 0\n{roll}");
        let mut b = data.gear(&[(hand, &sceptre)]);
        add_passives(&mut b, "other", &global);
        assert_pack_values(&data.pack, b, [(Spirit, (100. + spirit) * 1.2)]);
    }
    let raw = "Rarity: NORMAL\nOmen Sceptre\nImplicits: 0\n50% increased Spirit";
    let check = |mut b: BuildSpec, reason| {
        add_stat(&mut b, "other", "base_spirit", 100.);
        b.reservation_groups = Some(vec![]);
        let r = data.eval(b, &[Spirit]);
        assert_reason(&r, reason);
        approx(r.metrics[&Spirit], 100.);
        let budget = r.spirit_budget.unwrap();
        assert_eq!(budget.total, None);
        assert_eq!(budget.remaining, None);
        assert_eq!(budget.reserved, Some(0.));
    };
    let mut b = data.gear(&[("Weapon 2", raw)]);
    let trace = data.session(b.clone()).eval_with_sources(&[Spirit]);
    assert_eq!(
        trace.source_routes[&b.packets[0].instance_id.0],
        [pobr_core::SourceRoute::MissingSpirit]
    );
    check(b.clone(), "missing_sceptre_spirit");
    let zero = raw.replace("50% increased", "100% reduced");
    let mut zero_header = data.gear(&[("Weapon 1", &zero)]);
    add_passives(&mut zero_header, "other", &global);
    assert_pack_values(&data.pack, zero_header, [(Spirit, 120.)]);
    let values = [("base_spirit", 115.), ("base_spirit", 150.)];
    b.packets[0]
        .slots
        .extend(passive_pkt("duplicates", &values).slots);
    check(b, "invalid_sceptre_spirit");
    let duplicate = raw.replace("Implicits:", "Spirit: 115\nSpirit: 150\nImplicits:");
    check(
        data.gear(&[("Weapon 2", &duplicate)]),
        "invalid_sceptre_spirit",
    );
}

#[test]
fn lord_of_the_wilds_checks_the_sceptre_and_reduces_only_non_minion_efficiency() {
    let data = imports();
    let talisman = item_roll("NORMAL", &["Ashbark Talisman"], &[]);
    let sceptre =
        "Rarity: RARE\nTest\nOmen Sceptre\nSpirit: 151\nImplicits: 0\n51% increased Spirit";
    let items = gear_xml(&[("Weapon 1", &talisman), ("Weapon 2", sceptre)]);
    let mut b = data.build(&build_xml(80, "Druid", &[EMPTY_TREE, &items]));
    b.class_name.clear();
    b.base_pool_level = None;
    b.base_life = 1000.;
    add_stat(&mut b, "other", "base_spirit", 100.);
    let run = |b: &BuildSpec| data.eval(b.clone(), &[Spirit, ReservationEfficiency, LifeBeforeHit]);
    assert_reason(&run(&b), "requires_lord_of_the_wilds");
    b.allocated_passives.push(61942);
    b.life_reserved_groups = ["GhostDancePlayer", "GrimFeastPlayer"]
        .map(communion_group)
        .into();
    let lord = checked(run(&b));
    approx(lord.metrics[&Spirit], 125.5);
    approx(lord.metrics[&ReservationEfficiency], 50.);
    approx(lord.metrics[&LifeBeforeHit], 1000. - 396. - 198.);
    b.allocated_passives.push(15044);
    let both = checked(run(&b));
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
fn two_handed_weapon_and_offhand_combinations_require_their_keystones() {
    let data = imports();
    let eval = |b: BuildSpec| data.eval(b, &[MaxLife, MaxMana, MaxEs]);
    let pair = |main: Option<&str>, off_slot: SlotKind, off: &str, passives: &[u32]| {
        let mut equipped_bases = Vec::new();
        if let Some(m) = main {
            equipped_bases.push((SlotKind::WeaponMain, m.into()));
        }
        equipped_bases.push((off_slot, off.into()));
        BuildSpec {
            equipped_bases,
            skip_base_implicits: true,
            allocated_passives: passives.to_vec(),
            ..Default::default()
        }
    };

    const STAFF: &str = "Metadata/Items/Weapons/TwoHandWeapons/Staves/FourStaff1";
    const QUARTERSTAFF: &str = "Metadata/Items/Weapons/TwoHandWeapons/Staves/FourQuarterstaff1";
    const BOW: &str = "Metadata/Items/Weapons/TwoHandWeapons/Bows/FourBow1";
    const CROSSBOW: &str = "Metadata/Items/Weapons/TwoHandWeapons/Crossbows/FourCrossbow1";
    const TALISMAN: &str = "Metadata/Items/Weapons/TwoHandWeapons/Talismans/Talisman1";
    const TWO_HAND_MACE: &str =
        "Metadata/Items/Weapons/TwoHandWeapons/TwoHandMaces/FourTwoHandMace1";
    const TWO_HAND_SWORD: &str =
        "Metadata/Items/Weapons/TwoHandWeapons/TwoHandSwords/FourTwoHandSword1";
    const ONE_HAND_SWORD: &str =
        "Metadata/Items/Weapons/OneHandWeapons/OneHandSwords/FourOneHandSword1";
    const WAND: &str = "Metadata/Items/Weapons/OneHandWeapons/Wands/FourWand1";
    const FOCUS: &str = "Metadata/Items/Armours/Focii/FourFocus1";
    const SHIELD: &str = "Metadata/Items/Armours/Shields/FourShieldStr1";
    const QUIVER: &str = "Metadata/Items/Quivers/FourQuiver1";

    for (main, slot, off, passives) in [
        (Some(STAFF), SlotKind::WeaponOff, FOCUS, &[20701][..]),
        (Some(BOW), SlotKind::WeaponOff, QUIVER, &[]),
        (Some(BOW), SlotKind::Quiver, QUIVER, &[]),
        (Some(BOW), SlotKind::WeaponOff, WAND, &[55208]),
        (Some(TWO_HAND_MACE), SlotKind::WeaponOff, SHIELD, &[32349]),
        (
            Some(TWO_HAND_MACE),
            SlotKind::WeaponOff,
            TWO_HAND_SWORD,
            &[32349],
        ),
        (None, SlotKind::WeaponOff, FOCUS, &[]),
        (None, SlotKind::WeaponOff, SHIELD, &[]),
    ] {
        checked(eval(pair(main, slot, off, passives)));
    }

    for (main, slot, off, passives, reason) in [
        (
            Some(STAFF),
            SlotKind::WeaponOff,
            FOCUS,
            &[][..],
            "requires_instruments_of_power",
        ),
        (
            Some(STAFF),
            SlotKind::Armour,
            FOCUS,
            &[],
            "requires_instruments_of_power",
        ),
        (
            Some(QUARTERSTAFF),
            SlotKind::WeaponOff,
            FOCUS,
            &[20701],
            "two_handed_weapon_offhand",
        ),
        (
            Some(STAFF),
            SlotKind::WeaponOff,
            SHIELD,
            &[20701],
            "two_handed_weapon_offhand",
        ),
        (
            Some(BOW),
            SlotKind::WeaponOff,
            WAND,
            &[],
            "requires_arcane_archery",
        ),
        (
            Some(BOW),
            SlotKind::WeaponOff,
            SHIELD,
            &[55208],
            "two_handed_weapon_offhand",
        ),
        (
            Some(BOW),
            SlotKind::WeaponOff,
            TWO_HAND_SWORD,
            &[32349],
            "two_handed_weapon_offhand",
        ),
        (
            Some(ONE_HAND_SWORD),
            SlotKind::WeaponOff,
            QUIVER,
            &[],
            "quiver_requires_bow",
        ),
        (
            Some(TWO_HAND_MACE),
            SlotKind::Quiver,
            QUIVER,
            &[32349],
            "quiver_requires_bow",
        ),
        (
            None,
            SlotKind::WeaponOff,
            QUIVER,
            &[],
            "quiver_requires_bow",
        ),
        (None, SlotKind::Quiver, QUIVER, &[], "quiver_requires_bow"),
        (
            Some(TWO_HAND_MACE),
            SlotKind::WeaponOff,
            SHIELD,
            &[],
            "requires_giants_blood",
        ),
        (
            Some(TWO_HAND_MACE),
            SlotKind::Shield,
            SHIELD,
            &[],
            "requires_giants_blood",
        ),
        (
            Some(ONE_HAND_SWORD),
            SlotKind::WeaponOff,
            TWO_HAND_SWORD,
            &[],
            "requires_giants_blood",
        ),
        (
            None,
            SlotKind::WeaponOff,
            TWO_HAND_MACE,
            &[],
            "requires_giants_blood",
        ),
        (
            Some(CROSSBOW),
            SlotKind::WeaponOff,
            SHIELD,
            &[],
            "two_handed_weapon_offhand",
        ),
        (
            Some(TALISMAN),
            SlotKind::WeaponOff,
            FOCUS,
            &[61942],
            "two_handed_weapon_offhand",
        ),
        (
            None,
            SlotKind::WeaponOff,
            CROSSBOW,
            &[],
            "two_handed_weapon_in_off_hand",
        ),
        (
            None,
            SlotKind::WeaponOff,
            BOW,
            &[],
            "two_handed_weapon_in_off_hand",
        ),
    ] {
        assert_reason(&eval(pair(main, slot, off, passives)), reason);
    }

    // Dual 2H melee without Giant's Blood reports a single requires_giants_blood entry.
    let dual_2h = eval(pair(
        Some(TWO_HAND_MACE),
        SlotKind::WeaponOff,
        TWO_HAND_SWORD,
        &[],
    ));
    assert_eq!(
        dual_2h
            .coverage_gate
            .unsupported
            .iter()
            .filter(|u| u.reason == "requires_giants_blood")
            .count(),
        1
    );

    // Talisman + off-hand Sceptre stays delegated to `resolve_sceptres` (no duplicate error).
    let talisman_sceptre = eval(pair(
        Some(TALISMAN),
        SlotKind::WeaponOff,
        "Metadata/Items/Weapons/OneHandWeapons/Sceptres/FourSceptre1",
        &[],
    ));
    assert!(
        talisman_sceptre
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.reason == "requires_lord_of_the_wilds")
            && !talisman_sceptre
                .coverage_gate
                .unsupported
                .iter()
                .any(|u| u.reason == "two_handed_weapon_offhand"),
        "{:?}",
        talisman_sceptre.coverage_gate.unsupported
    );

    // Simultaneous off-hand aliases (`WeaponOff` + `Armour(Focus)` / `Shield` / `Quiver`) fail closed.
    for (bases, passives) in [
        (
            vec![
                (SlotKind::WeaponMain, STAFF.into()),
                (SlotKind::WeaponOff, FOCUS.into()),
                (SlotKind::Armour, FOCUS.into()),
            ],
            vec![20701],
        ),
        (
            vec![
                (SlotKind::WeaponMain, BOW.into()),
                (SlotKind::Quiver, QUIVER.into()),
                (SlotKind::WeaponOff, WAND.into()),
            ],
            vec![55208],
        ),
        (
            vec![
                (SlotKind::WeaponMain, ONE_HAND_SWORD.into()),
                (SlotKind::Shield, SHIELD.into()),
                (SlotKind::WeaponOff, SHIELD.into()),
            ],
            vec![],
        ),
    ] {
        assert_reason(
            &eval(BuildSpec {
                equipped_bases: bases,
                skip_base_implicits: true,
                allocated_passives: passives,
                ..Default::default()
            }),
            "duplicate_weapon_slot",
        );
    }

    // EquipBase replaces off-hand slot aliases (`Shield`/`Quiver`) instead of stacking a second
    // off-hand, drops displaced Clipboard/Item off-hand packets on cross-category swaps, preserves
    // main-hand packets when dual-wielding identical weapon bases, and keeps mods on same-category swaps.
    let bow_xml = item_roll("NORMAL", &["Crude Bow"], &[]);
    let quiver_xml = item_roll(
        "RARE",
        &["Test Quiver", "Broadhead Quiver"],
        &["20% increased Attack Speed"],
    );
    let tree = r#"<Tree activeSpec="1"><Spec nodes="55208"/></Tree>"#;
    let imported = data.build(&build_xml(
        80,
        "Ranger",
        &[
            tree,
            &gear_xml(&[("Weapon 1", &bow_xml), ("Quiver", &quiver_xml)]),
        ],
    ));
    let session = data.session(imported.clone());
    let with_quiver = checked(session.eval(&[HitDps]));
    let swapped = checked(session.eval_patched(
        &[BuildPatch::EquipBase {
            slot: SlotKind::WeaponOff,
            base_id: WAND.into(),
        }],
        &[HitDps],
    ));
    let mut wand_expected = imported.clone();
    wand_expected.equipped_bases = vec![
        (SlotKind::WeaponMain, BOW.into()),
        (SlotKind::WeaponOff, WAND.into()),
    ];
    wand_expected.packets.clear();
    let wand_only = checked(data.eval(wand_expected, &[HitDps]));
    assert!(with_quiver.metrics[&HitDps] > wand_only.metrics[&HitDps]);
    approx(swapped.metrics[&HitDps], wand_only.metrics[&HitDps]);

    // Same-category alias swap (`Quiver` -> `WeaponOff(Quiver)`) preserves existing quiver mods.
    const QUIVER2: &str = "Metadata/Items/Quivers/FourQuiver2";
    let same_cat = checked(session.eval_patched(
        &[BuildPatch::EquipBase {
            slot: SlotKind::WeaponOff,
            base_id: QUIVER2.into(),
        }],
        &[HitDps],
    ));
    approx(same_cat.metrics[&HitDps], with_quiver.metrics[&HitDps]);

    // Dual-wielding identical weapon bases + off-hand swap preserves WeaponMain packets.
    let mut dual_same = pair(
        Some(ONE_HAND_SWORD),
        SlotKind::WeaponOff,
        ONE_HAND_SWORD,
        &[],
    );
    let mut mh_pkt = item_pkt(
        "mh_str",
        SlotKind::WeaponMain,
        &[("additional_strength", 20.0, false)],
    );
    mh_pkt.provenance.entity_id = ONE_HAND_SWORD.into();
    let mut oh_pkt = item_pkt(
        "oh_str",
        SlotKind::WeaponOff,
        &[("additional_strength", 10.0, false)],
    );
    oh_pkt.provenance.entity_id = ONE_HAND_SWORD.into();
    dual_same.packets.extend([mh_pkt, oh_pkt]);
    let dual_sess = data.session(dual_same);
    let before_swap = checked(dual_sess.eval(&[MaxLife]));
    let after_swap = checked(dual_sess.eval_patched(
        &[BuildPatch::EquipBase {
            slot: SlotKind::WeaponOff,
            base_id: SHIELD.into(),
        }],
        &[MaxLife],
    ));
    // Dropping +10 Str (-20 Life) keeps main-hand +20 Str (+40 Life).
    approx(
        before_swap.metrics[&MaxLife] - after_swap.metrics[&MaxLife],
        20.0,
    );

    // `(SlotKind::Armour, Focus)` matches `(SlotKind::WeaponOff, Focus)` for Focus ES scaling & export.
    let focus_off = checked(data.eval(
        pair(Some(STAFF), SlotKind::WeaponOff, FOCUS, &[20701, 10881]),
        &[MaxEs],
    ));
    let mut focus_armour_spec = pair(Some(STAFF), SlotKind::Armour, FOCUS, &[20701, 10881]);
    focus_armour_spec.class_name = "Sorceress".into();
    let focus_armour = checked(data.eval(focus_armour_spec.clone(), &[MaxEs]));
    approx(focus_armour.metrics[&MaxEs], focus_off.metrics[&MaxEs]);
    let exported = data.export(BuildDocument {
        build: focus_armour_spec,
        meta: Default::default(),
    });
    let reimported = data.code(&exported);
    assert!(reimported.build.import_unsupported.is_empty());

    // `UnequipBase { slot: WeaponOff }` clears off-hand slot aliases (`Quiver` / `Armour(Focus)`).
    let unequipped = checked(
        data.session(pair(Some(STAFF), SlotKind::Armour, FOCUS, &[]))
            .eval_patched(
                &[BuildPatch::UnequipBase {
                    slot: SlotKind::WeaponOff,
                }],
                &[MaxLife],
            ),
    );
    assert!(unequipped.complete);
}

#[test]
fn off_hand_alias_changes_keep_displayed_defences_until_the_item_is_removed() {
    use SlotKind::WeaponOff;
    let sword = BuildPatch::EquipBase {
        slot: WeaponOff,
        base_id: "Metadata/Items/Weapons/OneHandWeapons/OneHandSwords/FourOneHandSword1".into(),
    };
    for (alias, id, metric, shown) in [
        (
            SlotKind::Armour,
            "Metadata/Items/Armours/Focii/FourFocus1",
            MaxEs,
            [0., 0., 200., 0.],
        ),
        (
            SlotKind::Shield,
            "Metadata/Items/Armours/Shields/FourShieldStr1",
            Armour,
            [200., 0., 0., 0.],
        ),
    ] {
        let mut build = BuildSpec {
            base_life: 1000.,
            skip_base_implicits: true,
            ..Default::default()
        };
        common::equip_armour(&mut build, WeaponOff, id, shown);
        build.packets.push(entity_item_pkt(
            "off_life",
            alias,
            id,
            false,
            &[("base_maximum_life", 50., false)],
        ));
        let mut session = imports().session(build);
        session.apply_patch(&BuildPatch::EquipBase {
            slot: alias,
            base_id: id.into(),
        });
        let kept = checked(session.eval(&[metric, MaxLife]));
        approx(kept.metrics[&metric], 200.);
        approx(kept.metrics[&MaxLife], 1050.);

        for slot in [WeaponOff, alias] {
            let replaced = checked(session.eval_patched(
                &[BuildPatch::UnequipBase { slot }, sword.clone()],
                &[MaxLife],
            ));
            approx(replaced.metrics[&MaxLife], 1000.);
        }
    }
}

#[test]
fn selected_reservation_efficiency_uses_only_the_owners_skill_types() {
    let reservation_mods = [
        ("reservation_efficiency_+%_of_non_minion_skills", 10.),
        ("reservation_efficiency_+%_of_minion_skills", 20.),
        ("reservation_efficiency_+%_of_aura_skills", 30.),
        ("reservation_efficiency_+%_of_herald_skills", 40.),
        ("reservation_efficiency_+%_of_companion_skills", 50.),
        ("reservation_efficiency_+%_of_meta_skills", 60.),
        ("totem_reservation_efficiency_+%", 15.),
        ("curse_aura_skills_reservation_efficiency_+%", 25.),
    ];
    let mut b = passive_build("groups", &reservation_mods);
    for (types, efficiency) in [
        ("Minion", 120.),
        ("Companion Minion", 170.),
        ("Herald", 150.),
        ("Aura Meta", 200.),
        ("Triggered", 110.),
        ("Aura Minion", 150.),
        ("SummonsTotem", 125.),
        ("Totemable", 110.),
        ("AppliesCurse Aura", 165.),
        ("AppliesCurse", 110.),
    ] {
        b.active_skill_types = types.split_whitespace().map(str::to_owned).collect();
        assert_values(b.clone(), [(ReservationEfficiency, efficiency)]);
    }
}

#[test]
fn projected_reservations_control_life_and_meta_curse_removal() {
    let data = imports();
    let group = |gems: &str| {
        data.build(&build_xml(
            80,
            "Witch",
            &[EMPTY_TREE, &skill_set_xml(1, &[gems])],
        ))
    };
    let mut ghost = BuildSpec {
        base_life: 1000.,
        reservation_groups: group(&supported_gems("GhostDancePlayer", None, COMMUNION))
            .reservation_groups,
        ..Default::default()
    };
    let report = checked(data.eval(ghost.clone(), &[LifeBeforeHit, Spirit]));
    approx(report.metrics[&LifeBeforeHit], 802.);
    assert_eq!(report.spirit_budget.unwrap().reserved, Some(0.));
    ghost
        .life_reserved_groups
        .push(("GhostDancePlayer".into(), 20, vec![COMMUNION.into()]));
    approx(
        checked(data.eval(ghost.clone(), &[LifeBeforeHit])).metrics[&LifeBeforeHit],
        802.,
    );
    let mut ci = ghost.clone();
    add_stat(&mut ci, "ci", "keystone_chaos_inoculation", 1.);
    let r = data.eval(ci.clone(), &[LifeBeforeHit]);
    assert!(
        r.coverage_gate
            .unsupported
            .iter()
            .any(|e| e.reason == "insufficient_life_to_reserve")
    );
    assert_eq!(r.metrics[&LifeBeforeHit], 1.);
    let g = &mut ci.reservation_groups.as_mut().unwrap()[0];
    g.gems.push(g.gems[1].clone());
    let invalid = data.eval(ci, &[LifeBeforeHit]);
    assert_eq!(invalid.spirit_budget.unwrap().reserved, None);
    assert!(
        invalid
            .coverage_gate
            .unsupported
            .iter()
            .any(|e| e.reason == "invalid_life_reservation_group")
    );
    ghost.reservation_groups.as_mut().unwrap()[0].enabled = false;
    approx(
        checked(data.eval(ghost, &[LifeBeforeHit])).metrics[&LifeBeforeHit],
        1000.,
    );

    let one = gem_xml("BlasphemyPlayer", 20)
        + &gem_xml("TemporalChainsPlayer", 20)
        + &gem_xml(COMMUNION, 1);
    let both = group(&(one.clone() + &gem_xml("EnfeeblePlayer", 20)));
    let expected = checked(data.eval(group(&one), &[LifeBeforeHit])).metrics[&LifeBeforeHit];
    for legacy in [false, true] {
        let mut b = both.clone();
        if legacy {
            b.reservation_groups = None;
        }
        let mut session = data.session(b);
        assert!(checked(session.eval(&[LifeBeforeHit])).metrics[&LifeBeforeHit] < expected);
        session.apply_patch(&BuildPatch::RemoveBuff {
            id: "EnfeeblePlayer".into(),
        });
        approx(
            checked(session.eval(&[LifeBeforeHit])).metrics[&LifeBeforeHit],
            expected,
        );
    }
}

#[test]
fn legacy_xml_display_groups_do_not_establish_a_reservation_inventory() {
    let data = imports();
    let mut build = BuildSpec {
        level: 80,
        class_name: "Witch".into(),
        skill_level: Some(level_20("GhostDancePlayer")),
        active_buffs: vec![level_20("GhostDancePlayer")],
        ..Default::default()
    };
    add_stat(&mut build, "pool", "base_spirit", 30.);
    for projected in [None, Some(vec![])] {
        build.reservation_groups = projected;
        let code = data.export(BuildDocument {
            build: build.clone(),
            meta: Default::default(),
        });
        let after = data.code(&code);
        assert_eq!(after.build.reservation_groups, build.reservation_groups);
        assert_eq!(
            data.eval(after.build, &[Spirit]).spirit_budget,
            data.eval(build.clone(), &[Spirit]).spirit_budget
        );
    }
}

#[test]
fn removing_a_granting_amulet_releases_only_its_skill_group() {
    let data = imports();
    let xml = r#"<PathOfBuilding2><Build className="Witch" level="80" mainSocketGroup="1"/>
        <Items><Item id="1">Rarity: NORMAL
Lament Amulet
Implicits: 0</Item><Slot name="Amulet" itemId="1"/></Items>
        <Skills><Skill><Gem skillId="IceShotPlayer" level="20"/></Skill>
        <Skill source="Item:1" slot="Amulet"><Gem skillId="GhostDancePlayer" level="20"/></Skill></Skills></PathOfBuilding2>"#;
    let build = data.build(xml);
    assert_eq!(build.active_buffs, [level_20("GhostDancePlayer")]);
    let slot = build.equipped_bases[0].0;
    for patch in [
        BuildPatch::UnequipBaseAt { index: 0 },
        BuildPatch::UnequipBase { slot },
        BuildPatch::EquipBase {
            slot,
            base_id: "Metadata/Items/Amulets/FourAmuletB1b".into(),
        },
    ] {
        let mut session = data.session(build.clone());
        session.apply_patch(&patch);
        assert!(session.build().active_buffs.is_empty());
        assert_eq!(
            session.eval(&[Spirit]).spirit_budget.unwrap().reserved,
            Some(0.)
        );
    }
    let main = xml.replace(r#"mainSocketGroup="1""#, r#"mainSocketGroup="2""#);
    let mut selected = data.session(data.build(&main));
    selected.apply_patch(&BuildPatch::UnequipBaseAt { index: 0 });
    assert!(selected.build().skill_level.is_none());
    let copy = xml.replace(
        "</Skills>",
        r#"<Skill><Gem skillId="GhostDancePlayer" level="20"/></Skill></Skills>"#,
    );
    let mut session = data.session(data.build(&copy));
    session.apply_patch(&BuildPatch::UnequipBaseAt { index: 0 });
    assert_eq!(session.build().active_buffs, [level_20("GhostDancePlayer")]);
    assert_eq!(
        session.eval(&[Spirit]).spirit_budget.unwrap().reserved,
        Some(30.)
    );
}

#[test]
fn bound_monster_reservations_follow_the_socket_and_round_the_pool_once() {
    let data = imports();
    let plague = "Metadata/Monsters/PlagueBringer/PlagueBringer";
    let spider = "Metadata/Monsters/DemonSpiders/SpiderSabre";
    let gem = |skill: &str, monster: &str, n: u16| {
        format!(r#"<Gem skillId="{skill}" level="20" count="{n}" skillMinion="{monster}"/>"#)
    };
    let beast = gem("SummonBeastPlayer", plague, 1);
    let second = gem("SummonBeastPlayer", spider, 1);
    let ghost = gem_xml("GhostDancePlayer", 20);
    let xml = |groups: &[&str]| build_xml(80, "Witch", &[EMPTY_TREE, &skill_set_xml(1, groups)]);
    let price = |mut b: BuildSpec, pool: f64| {
        add_stat(&mut b, "pool", "base_spirit", pool);
        data.eval(b, &[Spirit]).spirit_budget.unwrap()
    };
    // Two independent percentages of 101. Rounding each would cost 43 + 29.
    let (b, rt) = data.round_trip(&encode_pob_xml(&xml(&[&beast, &second, &ghost])));
    let cost = price(b.clone(), 101.);
    assert_eq!(cost, price(rt.build, 101.));
    assert_eq!(cost.reserved, Some(102.));
    assert_eq!(
        (cost.known_percent, cost.percent_cost, cost.known_reserved),
        (70.5, Some(72.), 102.)
    );
    assert_eq!(cost.remaining, Some(-1.));
    assert_eq!(
        cost.groups
            .iter()
            .filter_map(|g| g.percent)
            .collect::<Vec<_>>(),
        [42.3, 28.2]
    );
    assert_eq!(price(b.clone(), 200.).reserved, Some(171.));
    let mut efficient = b;
    add_stat(
        &mut efficient,
        "eff",
        "reservation_efficiency_+%_of_companion_skills",
        50.,
    );
    assert_eq!(price(efficient, 100.).reserved, Some(77.));
    let quality = beast.replace("level=", r#"quality="20" level="#);
    assert_eq!(
        price(data.build(&xml(&[&quality])), 100.).groups[0].percent,
        Some(38.45)
    );

    // The same monster on a different reservation owner uses a flat cost per instance.
    let inactive = data.build(&xml(&[&gem("SummonSpectrePlayer", plague, 0)]));
    let idle = data
        .session(inactive)
        .eval_with_sources(&[Spirit])
        .spirit_budget
        .unwrap();
    assert_eq!(idle.reserved, Some(0.));
    assert_eq!(idle.breakdown[0].monster.as_deref(), Some(plague));
    assert_eq!(
        idle.breakdown[0].monster_name.as_deref(),
        Some("Plague Harvester")
    );
    let spectre = gem("SummonSpectrePlayer", plague, 2);
    let mut flat = data.build(&xml(&[&spectre, &gem("SummonSpectrePlayer", spider, 1)]));
    assert_eq!(price(flat.clone(), 100.).reserved, Some(214.));
    add_stat(
        &mut flat,
        "eff",
        "reservation_efficiency_+%_of_minion_skills",
        50.,
    );
    assert_eq!(price(flat, 100.).reserved, Some(143.));
    for missing in [
        gem("SummonBeastPlayer", "Unknown", 1),
        gem("SoulCrystalPlayer", plague, 1),
        gem("SummonSpectrePlayer", "PlagueBringerE", 1),
    ] {
        let cost = price(data.build(&xml(&[&missing])), 200.);
        assert_eq!(cost.reserved, None);
        assert_eq!(cost.unknown_groups, ["grp_1"]);
    }

    let mut b = data.build(&xml(&[&beast]));
    add_stat(&mut b, "pool", "base_spirit", 100.);
    let session = data.session(b);
    let patch = |monster: &str| BuildPatch::SetSkillGroup {
        skill_level: level_20("SummonBeastPlayer"),
        skill_parent: None,
        trigger_group: None,
        skill_quality: 0,
        skill_corrupted: false,
        skill_detached_from_meta: false,
        skill_set_index: 0,
        linked_supports: vec![],
        linked_support_levels: vec![],
        linked_group_actives: vec![],
        linked_group_active_gems: vec![],
        edit_active_group: true,
        active_minion: Some((monster.into(), 20, 1)),
        has_squire: false,
    };
    assert_eq!(
        session
            .eval_patched(&[patch(spider)], &[Spirit])
            .spirit_budget
            .unwrap()
            .reserved,
        Some(29.)
    );
    assert_eq!(
        session.eval(&[Spirit]).spirit_budget.unwrap().reserved,
        Some(43.)
    );
}

#[test]
fn spirit_budget_uses_native_costs_and_per_socket_gem_bonuses() {
    let data = imports();
    let counted = |id: &str, count| format!(r#"<Gem skillId="{id}" level="20" count="{count}"/>"#);
    let groups = |gems: &[&str]| {
        data.build(&build_xml(
            80,
            "Witch",
            &[EMPTY_TREE, &skill_set_xml(1, gems)],
        ))
    };
    let reserve = |b| data.eval(b, &[Spirit]).spirit_budget.unwrap().reserved;
    for id in [
        "SummonBeastPlayer",
        "SoulCrystalPlayer",
        "SummonSpectrePlayer",
    ] {
        assert_eq!(reserve(groups(&[&counted(id, 2)])), None, "{id}");
    }
    assert_eq!(
        reserve(groups(&[&counted("SummonSpectrePlayer", 0)])),
        Some(0.)
    );
    assert_eq!(
        reserve(groups(&[&counted("SummonAncestralWarriorPlayer", 2)])),
        Some(120.)
    );
    let archer = counted("SummonSkeletalSnipersPlayer", 10);
    let corrupted = archer.replace("count=", r#"corrupted="true" count="#);
    let mut both = groups(&[&gem_xml("BoneCagePlayer", 20), &archer, &corrupted]);
    add_stat(&mut both, "corruption", "corrupted_skill_gem_level_+", 1.);
    assert_eq!(reserve(both), Some(300. + 290.));
    let family =
        archer + &gem_xml("SupportClarityPlayer", 1) + &gem_xml("SupportClarityPlayerTwo", 1);
    assert_eq!(reserve(groups(&[&family])), None);
    let meta = gem_xml("MetaCastOnCritPlayer", 20)
        + &gem_xml("UnearthPlayer", 20)
        + &gem_xml("SupportMeleePhysicalDamagePlayer", 1);
    assert_eq!(reserve(groups(&[&meta])), Some(100.));
}

#[test]
fn minion_supports_count_towards_the_reserving_gems_level_condition() {
    use pobr_core::ReservationLink;

    let data = imports();
    let owner = "SummonSkeletalSnipersPlayer";
    let single = format!(r#"<Gem skillId="{owner}" level="20" count="1"/>"#)
        + &gem_xml("SupportUhtredExodusPlayer", 1);
    let linked = single.clone() + &gem_xml("SupportHeftPlayer", 1);
    // Cadence excludes the minion half even though its action is an attack.
    let ignored = single.clone() + &gem_xml("SupportCadencePlayer", 1);
    let invalid = data.build(&build_xml(
        80,
        "Witch",
        &[EMPTY_TREE, &skill_set_xml(1, &[&ignored])],
    ));
    let budget = data.eval(invalid, &[Spirit]).spirit_budget.unwrap();
    assert!(matches!(
        &budget.issues[0].problem,
        pobr_core::ReservationProblem::InapplicableSupport { link_id }
            if link_id == "SupportCadencePlayer"
    ));
    for (gems, level, spirit, links) in [(single, 23, 29., 1), (linked, 20, 30., 2)] {
        let build = data.build(&build_xml(
            80,
            "Witch",
            &[EMPTY_TREE, &skill_set_xml(1, &[&gems])],
        ));
        let session = data.session(build);
        let budget = session.eval_with_sources(&[Spirit]).spirit_budget.unwrap();
        assert_eq!(budget.reserved, Some(spirit));
        assert_eq!(
            session.eval(&[Spirit]).spirit_budget.unwrap().reserved,
            Some(spirit)
        );
        let row = &budget.breakdown[0];
        assert_eq!(row.level, level);
        assert_eq!(row.links.len(), links);
        assert!(row.links.iter().all(|link| matches!(
            link, ReservationLink::Support { owner_eligible: true, claims, .. }
                if claims.iter().any(|id| id == owner)
        )));
    }
}

#[test]
fn reservation_edits_keep_actor_identity_and_do_not_create_coverage_gaps() {
    let data = imports();
    let groups = |main, gems: &[&str]| {
        data.build(&build_xml(
            80,
            "Witch",
            &[EMPTY_TREE, &skill_set_xml(main, gems)],
        ))
    };
    let main_link = |id: &str| BuildPatch::LinkSupport {
        id: id.into(),
        buffs: vec![],
    };
    let ice = gem_xml("IceShotPlayer", 20);
    let duplicate = data.session(groups(1, &[&ice, &ice]));
    let r = duplicate.eval_patched(&[main_link("SupportPiercePlayer")], &[Spirit]);
    assert_eq!(r.spirit_budget.unwrap().reserved, Some(0.));
    assert!(
        !r.coverage_gate
            .unsupported
            .iter()
            .any(|e| e.instance_id.0.starts_with("grp_"))
    );
    let ghost = gem_xml("GhostDancePlayer", 20);
    let duplicate = data.session(groups(1, &[&ghost, &ghost]));
    let r = duplicate.eval_patched(
        &[BuildPatch::LinkSupport {
            id: "SupportClarityPlayer".into(),
            buffs: vec!["GhostDancePlayer".into()],
        }],
        &[Spirit],
    );
    assert_eq!(r.spirit_budget.unwrap().unknown_groups, ["grp_1", "grp_2"]);
    assert!(
        !r.coverage_gate
            .unsupported
            .iter()
            .any(|e| e.instance_id.0.starts_with("grp_"))
    );

    let arc = gem_xml("ArcPlayer", 20);
    let meta = gem_xml("MetaCastOnCritPlayer", 20) + &arc + &gem_xml("SupportVitalityPlayer", 1);
    let mut build = groups(2, &[&meta, &arc]);
    build.trigger_group = Some(pobr_core::TriggerGroup {
        owner: level_20("MetaCastOnCritPlayer"),
        quality: 0,
        others: vec![],
    });
    let mut session = data.session(build);
    let before = session.eval(&[Spirit]).spirit_budget.unwrap();
    assert!(before.reserved.unwrap() > 100.);
    let edit = |id: &str| BuildPatch::SetSkillGroup {
        skill_level: level_20(id),
        skill_parent: None,
        trigger_group: session.build().trigger_group.clone(),
        skill_quality: 10,
        skill_corrupted: false,
        skill_detached_from_meta: false,
        skill_set_index: 0,
        linked_supports: vec![],
        linked_support_levels: vec![],
        linked_group_actives: vec![],
        linked_group_active_gems: vec![],
        edit_active_group: true,
        active_minion: None,
        has_squire: false,
    };
    let change = edit("SparkPlayer");
    session.apply_patch(&change);
    assert_eq!(session.eval(&[Spirit]).spirit_budget.unwrap(), before);
    let projected = session.build().reservation_groups.as_ref().unwrap();
    assert_eq!(projected[0].gems[1].skill_id, "SparkPlayer");
    assert_eq!(projected[1].gems[0].skill_id, "ArcPlayer");
    let mut second = data.session(groups(2, &[&meta, &arc]));
    second.apply_patch(&main_link("SupportClarityPlayer"));
    let projected = second.build().reservation_groups.as_ref().unwrap();
    assert_eq!(projected[1].gems.len(), 1);
    assert!(
        projected[0]
            .gems
            .iter()
            .any(|g| g.skill_id == "SupportClarityPlayer")
    );
}

#[test]
fn reservation_export_realigns_web_ids_and_masks_with_xml() {
    let data = imports();
    let xml = build_xml(
        80,
        "Witch",
        &[
            EMPTY_TREE,
            &skill_set_xml(1, &[&gem_xml("GhostDancePlayer", 20)]),
        ],
    );
    let imported = data.xml(&xml);
    let mut doc = BuildDocument {
        build: imported.build,
        meta: imported.meta.unwrap(),
    };
    for group in [
        &mut doc.meta.skill_groups[0],
        &mut doc.build.reservation_groups.as_mut().unwrap()[0],
    ] {
        group.id = "web-group".into();
        group.sets = None;
    }
    doc.build.scenario.conditions.extend([
        ConditionKey::NotHitRecently,
        ConditionKey::NotCritRecently,
        ConditionKey::NotDodgeRolledRecently,
    ]);
    let exported = data.export(doc);
    let after = data.code(&exported);
    let id = &after.meta.as_ref().unwrap().skill_groups[0].id;
    let budget = data.eval(after.build, &[Spirit]).spirit_budget.unwrap();
    assert_eq!(&budget.groups[0].group_id, id);
    assert!(!after.meta.unwrap().has_native_inputs);
}

#[test]
fn spirit_budget_explains_partial_totals_without_allowing_unknown_groups() {
    use pobr_core::{ReservationProblem as Why, SpiritStatus};
    let data = imports();
    let skills = skill_set_xml(
        1,
        &[
            &supported_gems("GhostDancePlayer", None, "SupportClarityPlayer"),
            r#"<Gem skillId="SummonSpectrePlayer" level="20" count="1"/>"#,
            &gem_xml("SummonSkeletalSnipersPlayer", 20),
            &format!(
                "{}{}{}",
                gem_xml("MetaCastOnElementalAilmentPlayer", 20),
                gem_xml("ContagionPlayer", 20),
                gem_xml("ContagionPlayer", 20)
            ),
            &supported_gems("GhostDancePlayer", None, "SupportOpeningMovePlayer"),
        ],
    );
    let mut b = data.build(&build_xml(80, "Witch", &[EMPTY_TREE, &skills]));
    add_stat(&mut b, "pool", "base_spirit", 18.);
    let session = data.session(b);
    let mut full = session.eval_with_sources(&[Spirit]).spirit_budget.unwrap();
    let light = session.eval(&[Spirit]).spirit_budget.unwrap();
    assert_eq!(full.status, SpiritStatus::Unknown);
    assert_eq!(full.remaining, None);
    assert_eq!(full.reserved, None);
    assert_eq!(
        (full.known_reserved, full.minimum_shortfall),
        (40., Some(22.))
    );
    assert_eq!(full.unknown_groups, ["grp_2", "grp_3", "grp_4", "grp_5"]);
    assert_eq!(full.issues[0].problem, Why::MissingMonster);
    assert_eq!(full.issues[1].problem, Why::MissingCount);
    assert_eq!(
        full.issues[2].problem,
        Why::DuplicateLink {
            link_id: "ContagionPlayer".into()
        }
    );
    assert_eq!(
        full.issues[3].problem,
        Why::InapplicableSupport {
            link_id: "SupportOpeningMovePlayer".into()
        }
    );
    let json = serde_json::to_value(&full).unwrap();
    assert_eq!(json["issues"][0]["reason"], "missing_monster");
    assert_eq!(
        serde_json::from_value::<pobr_core::SpiritBudget>(json).unwrap(),
        full
    );
    assert_eq!(full.breakdown.len(), 1);
    full.breakdown.clear();
    assert_eq!(full, light);
}

#[test]
fn reservation_breakdown_keeps_one_payer_for_grants_and_converted_groups() {
    use pobr_core::{ReservationLink, ReservationResource};
    let data = imports();
    let skills = skill_set_xml(
        1,
        &[
            &supported_gems("WindDancerPlayer", None, "SupportAmbushPlayer"),
            &supported_gems("GhostDancePlayer", None, COMMUNION),
            &format!(
                "{}{}{}",
                gem_xml("BlasphemyPlayer", 20),
                gem_xml("EnfeeblePlayer", 20),
                gem_xml("TemporalChainsPlayer", 20)
            ),
        ],
    );
    let mut b = BuildSpec {
        base_life: 1000.,
        reservation_groups: data
            .build(&build_xml(80, "Witch", &[EMPTY_TREE, &skills]))
            .reservation_groups,
        ..Default::default()
    };
    add_stat(&mut b, "eff", "base_spirit_reservation_efficiency_+%", 10.);
    let r = data.session(b).eval_with_sources(&[Spirit, LifeBeforeHit]);
    let budget = r.spirit_budget.unwrap();
    assert_eq!(budget.reserved, Some(143.)); // 36 / 1.1 and 120 / 1.1, rounded per group.
    let row = |id: &str| {
        budget
            .breakdown
            .iter()
            .find(|row| row.skill_id == id)
            .unwrap()
    };
    let wind = row("WindDancerPlayer");
    assert_eq!(
        (wind.base_spirit, wind.added_spirit, wind.fixed),
        (30., 0., 33.)
    );
    approx(wind.unrounded_per_paid, 36. / 1.1);
    approx(wind.support_multiplier, 1.2);
    approx(wind.efficiency_multiplier, 1.1);
    assert!(matches!(
        &wind.links[..],
        [ReservationLink::Support { owner_eligible: false, claims, .. }]
            if claims.iter().any(|id| id == "TriggeredWindDancerPlayer")
    ));
    let curses = row("BlasphemyPlayer");
    assert_eq!(curses.links.len(), 2);
    assert_eq!((curses.added_spirit, curses.fixed), (120., 110.));
    let life = row("GhostDancePlayer");
    assert_eq!(life.resource, ReservationResource::Life);
    approx(life.fixed, 198.);
    approx(life.fixed + r.metrics[&LifeBeforeHit], 1000.);
}

#[test]
fn spirit_budget_uses_active_group_owners_and_distinguishes_missing_inputs() {
    use pobr_core::SpiritStatus::*;
    let data = imports();
    let ghost = "GhostDancePlayer";
    let groups = |gems: &[&str]| {
        data.build(&build_xml(
            80,
            "Witch",
            &[EMPTY_TREE, &skill_set_xml(1, gems)],
        ))
    };
    let budget = |mut b: BuildSpec, total| {
        add_stat(&mut b, "pool", "base_spirit", total);
        data.eval(b, &[Spirit]).spirit_budget.unwrap()
    };
    let single = groups(&[&gem_xml(ghost, 20)]);
    let fits = budget(single.clone(), 30.);
    assert_eq!(fits.status, WithinBudget);
    assert_eq!(fits.remaining, Some(0.));
    let mut fractional = single.clone();
    add_stat(&mut fractional, "penalty", "spirit_+%", -50.);
    let edge = budget(fractional, 59.);
    assert_eq!(edge.total, Some(29.));
    assert_eq!(edge.status, OverBudget);
    let short = budget(single.clone(), 29.);
    assert_eq!(short.status, OverBudget);
    assert_eq!(short.remaining, Some(-1.));
    let mut legacy = single.clone();
    legacy.reservation_groups = None;
    assert!(data.eval(legacy, &[Spirit]).spirit_budget.is_none());
    let mut duplicate = groups(&[&gem_xml(ghost, 20), &gem_xml(ghost, 20)]);
    add_stat(
        &mut duplicate,
        "eff",
        "base_spirit_reservation_efficiency_+%",
        50.,
    );
    let two = budget(duplicate, 40.);
    assert_eq!(two.groups.len(), 2);
    assert_ne!(two.groups[0].group_id, two.groups[1].group_id);
    assert_eq!(two.reserved, Some(40.));

    let mut manual = single.clone();
    manual.active_buffs.push(level_20("WindDancerPlayer"));
    assert_eq!(budget(manual, 100.).status, Unknown);

    let mut invalid = groups(&[&supported_gems(ghost, None, "SupportClarityPlayer")]);
    invalid.reservation_groups.as_mut().unwrap()[0].gems[1].skill_id = "MissingSkill".into();
    let unknown = budget(invalid, 100.);
    assert_eq!(unknown.status, Unknown);
    assert_eq!(unknown.total, Some(100.));
    assert_eq!(unknown.reserved, None);
    assert_eq!(unknown.remaining, None);
    assert_eq!(unknown.unknown_groups, ["grp_1"]);

    let curse = format!(
        "{}{}{}",
        gem_xml("BlasphemyPlayer", 20),
        gem_xml("EnfeeblePlayer", 20),
        gem_xml("TemporalChainsPlayer", 20)
    );
    let meta = budget(groups(&[&curse]), 120.);
    assert_eq!(meta.groups.len(), 1);
    assert_eq!(meta.reserved, Some(120.));
    let converted = groups(&[&supported_gems(ghost, None, COMMUNION)]);
    let life = data.eval(converted, &[MaxLife, LifeBeforeHit]);
    assert!(life.metrics[&LifeBeforeHit] < life.metrics[&MaxLife]);
    assert_eq!(life.spirit_budget.unwrap().reserved, Some(0.));

    let mut free = groups(&[&supported_gems(
        "AscendancyLeylinesPlayer",
        None,
        "SupportClarityPlayer",
    )]);
    free.allocated_passives.push(15622);
    free.passive_variant_overrides.push((15622, 53147));
    assert_eq!(budget(free, 10.).reserved, Some(10.));
    let mut item = groups(&[&supported_gems(ghost, None, "SupportClarityPlayer")]);
    item.equipped_bases.push((
        SlotKind::Jewellery,
        "Metadata/Items/Amulets/FourAmuletB1a".into(),
    ));
    assert_eq!(budget(item.clone(), 50.).reserved, Some(40.));
    let granted = &mut item.reservation_groups.as_mut().unwrap()[0];
    granted.slot = Some("Amulet".into());
    granted.source = Some("Item:1".into());
    let detail = data
        .session(item.clone())
        .eval_with_sources(&[Spirit])
        .spirit_budget
        .unwrap();
    let granted = &detail.breakdown[0];
    assert_eq!(granted.waiver, Some(pobr_core::ReservationWaiver::Item));
    assert_eq!(
        (
            granted.paid_count,
            granted.unrounded_per_free,
            granted.fixed
        ),
        (0., 10., 10.)
    );
    assert_eq!(budget(item, 50.).reserved, Some(10.));

    let session = data.session(single);
    let linked = session.eval_patched(
        &[BuildPatch::LinkSupport {
            id: "SupportClarityPlayer".into(),
            buffs: vec![ghost.into()],
        }],
        &[Spirit],
    );
    assert_eq!(linked.spirit_budget.unwrap().reserved, Some(40.));
    assert_eq!(
        session.eval(&[Spirit]).spirit_budget.unwrap().reserved,
        Some(30.)
    );
    let removed = session.eval_patched(&[BuildPatch::RemoveBuff { id: ghost.into() }], &[Spirit]);
    assert_eq!(removed.spirit_budget.unwrap().reserved, Some(0.));
}

#[test]
fn cross_set_reservations_do_not_activate_the_skill_or_its_links() {
    use pobr_core::WeaponSetSelection;
    let data = imports();
    let skills = r#"<Skills>
      <Skill set1="false" set2="true" set3="false"><Gem skillId="SparkPlayer" level="20"/></Skill>
      <Skill set1="true" set2="false" set3="false"><Gem skillId="ConvalescencePlayer" level="20"/>
        <Gem skillId="SupportClarityPlayer" level="1"/></Skill>
      <Skill set1="true" set2="false" set3="false"><Gem skillId="GhostDancePlayer" level="20"/></Skill>
      <Skill set1="true" set2="false" set3="false" source="Item:2"><Gem skillId="BlinkReservationPlayer" level="20"/></Skill>
      <Skill set1="false" set2="false" set3="false"><Gem skillId="EternalRagePlayer" level="20"/></Skill>
      <Skill enabled="false"><Gem skillId="SacrificePlayer" level="20"/></Skill>
    </Skills>"#;
    let xml = build_xml(
        80,
        "Witch",
        &[EMPTY_TREE, r#"<Items weaponSet="3"/>"#, skills],
    );
    let (b, after) = data.round_trip(&encode_pob_xml(&xml));
    let sets = Some(WeaponSetSelection {
        saved: 3,
        effective: 2,
    });
    assert_eq!(b.reservation_sets, sets);
    assert_eq!(after.meta.unwrap().active_weapon_set, 2);
    assert_eq!(after.build.reservation_sets, sets);
    assert_eq!(b.socketed_skills, ["SparkPlayer"]);
    assert!(b.socketed_supports.is_empty());
    assert!(b.active_buffs.is_empty());
    assert_eq!(b.reservation_groups.as_ref().unwrap().len(), 2);
    let mut session = data.session(b);
    let budget = session.eval_with_sources(&[Spirit]).spirit_budget.unwrap();
    assert_eq!(budget.weapon_sets, sets);
    assert_eq!(budget.reserved, Some(40.));
    assert_eq!(budget.breakdown[0].sets, Some([true, false, false]));
    assert!(budget.breakdown[0].all_weapon_sets);
    assert_eq!(
        budget,
        data.session(after.build)
            .eval_with_sources(&[Spirit])
            .spirit_budget
            .unwrap()
    );
    session.apply_patch(&BuildPatch::RemoveBuff {
        id: "ConvalescencePlayer".into(),
    });
    assert_eq!(
        session.eval(&[Spirit]).spirit_budget.unwrap().reserved,
        Some(40.)
    );
}

#[test]
fn exporting_a_set_with_no_available_action_does_not_restore_another_sets_main() {
    use pobr_core::WeaponSetSelection;
    let data = imports();
    let xml = build_xml(
        80,
        "Witch",
        &[
            EMPTY_TREE,
            r#"<Skills><Skill set1="true" set2="false" set3="false"><Gem skillId="SparkPlayer" level="20"/></Skill></Skills>"#,
        ],
    );
    let input = data.xml(&xml);
    let mut meta = input.meta.unwrap();
    meta.active_weapon_set = 3;
    meta.main_socket_group = 0;
    let selection = Some(WeaponSetSelection {
        saved: 1,
        effective: 3,
    });
    let code = data.export(BuildDocument {
        meta,
        build: BuildSpec {
            level: 80,
            class_name: "Witch".into(),
            reservation_groups: Some(vec![]),
            reservation_sets: selection,
            ..Default::default()
        },
    });
    let after = data.code(&code);
    assert_eq!(after.build.reservation_sets, selection);
    assert_eq!(after.meta.unwrap().active_weapon_set, 3);
    assert!(after.build.skill_level.is_none());
    assert!(after.build.socketed_skills.is_empty());
    assert_eq!(after.build.reservation_groups, Some(vec![]));
}

#[test]
fn spirit_budget_preserves_counts_sets_and_support_multipliers_through_export() {
    let data = imports();
    let xml = |count: &str, set: u8| {
        let skills = format!(
            r#"<Skills><Skill set1="true" set2="false">
            <Gem skillId="SummonSkeletalSnipersPlayer" level="20" {count}/>
            <Gem skillId="SupportHulkingMinionsPlayer" level="1"/>
            <Gem skillId="SupportClarityPlayer" level="1" enabled="false"/>
            </Skill><Skill set1="false" set2="true">
            <Gem skillId="SummonSkeletalWarriorsPlayer" level="20" count="3"/>
            </Skill><Skill enabled="false"><Gem skillId="GhostDancePlayer" level="20"/></Skill></Skills>"#
        );
        build_xml(80, "Witch", &[EMPTY_TREE, &skills]).replace(
            "mainSocketGroup=\"1\"",
            &format!("mainSocketGroup=\"{set}\""),
        )
    };
    let budget = |b| data.eval(b, &[Spirit]).spirit_budget.unwrap();
    for (set, amount) in [(1, 117.), (2, 20.)] {
        let (before, after) = data.round_trip(&encode_pob_xml(&xml(r#"count="3""#, set)));
        let v = budget(before);
        assert_eq!(v.groups.len(), 1);
        assert_eq!(v.groups[0].count, 3);
        assert_eq!(v.reserved, Some(amount));
        assert_eq!(v, budget(after.build));
        assert_eq!(after.meta.unwrap().skill_groups[0].gems[0].count, Some(3));
    }
    let unknown = budget(data.build(&xml("", 1)));
    assert_eq!(unknown.reserved, None);
    assert_eq!(unknown.unknown_groups, ["grp_1"]);
    assert_eq!(
        budget(data.build(&xml(r#"count="0""#, 1))).reserved,
        Some(0.)
    );
}

#[test]
fn persistent_buff_reservation_is_separate_from_efficiency_and_rounds_per_group() {
    let mut b = BuildSpec {
        base_life: 1001.,
        life_reservations: vec![10., 10.],
        ..passive_build(
            "non-minion",
            &[("reservation_efficiency_+%_of_non_minion_skills", 10.)],
        )
    };
    assert_values(b.clone(), [(LifeBeforeHit, 799.)]);
    // Pack-backed groups replace precomputed percentages.
    let id = "GhostDancePlayer";
    b.active_buffs.push(level_20(id));
    b.life_reserved_groups.push(communion_group(id));
    let metrics = [LifeBeforeHit, ReservationEfficiency];
    let run = |b: &BuildSpec| checked(pack_eval(b.clone(), &metrics));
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
    let mana = "base_mana_reservation_efficiency_+%";
    let mut group = b.clone();
    add_stat(&mut group, "mana", mana, 10.);
    let r = pack_eval(group, &[LifeBeforeHit, ReservationEfficiency]);
    assert_rejected_stat(&r, "unexecuted_mod_key", mana);
    approx(r.metrics[&ReservationEfficiency], 110.);
    approx(r.metrics[&LifeBeforeHit], 820.);
    b.allocated_passives.push(15044);
    let plan = run(&b);
    approx(plan.metrics[&ReservationEfficiency], 110.);
    approx(plan.metrics[&LifeBeforeHit], 910.);
    approx(plan.buff_stats[id]["reservation_efficiency_mult"], 110.);
    approx(plan.buff_stats[id]["reservation_amount_mult"], 50.);
    b.life_reserved_groups
        .push(communion_group("GrimFeastPlayer"));
    // Both are persistent buffs, but only Ghost Dance receives non-minion efficiency.
    approx(run(&b).metrics[&LifeBeforeHit], 810.);
    add_stat(
        &mut b,
        "invalid",
        "reservation_efficiency_+%_of_minion_skills",
        -100.,
    );
    let partial = pack_eval(b, &[LifeBeforeHit]);
    assert_rejected_stat(
        &partial,
        "invalid_life_reservation_group",
        "GrimFeastPlayer",
    );
    approx(partial.metrics[&LifeBeforeHit], 910.);
}

#[test]
fn buff_supports_settle_per_skill_without_changing_the_main_skill() {
    let pack = load_pack();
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
        let r = checked(eval(&delayed));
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
    assert_eq!(
        eval(&flames).scenario_sources[&ScenarioVar::PurpleFlames],
        pobr_core::ScenarioSource::Assumed
    );
    for (time, count, bonus) in [(0., 0., 0.), (7.99, 2., 20.), (8., 2., 0.), (0., 15., 100.)] {
        use pobr_core::ScenarioVar::{PurpleFlames, SecondsSinceRemnantPickup};
        flames
            .scenario
            .vars
            .extend([(SecondsSinceRemnantPickup, time), (PurpleFlames, count)]);
        let r = checked(eval(&flames));
        assert_eq!(
            r.scenario_sources[&PurpleFlames],
            pobr_core::ScenarioSource::Explicit
        );
        assert!(!r.buff_stats[into].contains_key("red_flame_life"));
        approx(r.metrics[&CombinedDps], 225. * (1. + bonus / 100.));
    }
    let mut solo = with_support(b.clone(), "SupportUhtredExodusPlayer");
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
    let r = checked(linked.eval(metrics));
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
    // A hit-only support needs a martial weapon for the Herald's secondary attack.
    let unarmed = eval(&b);
    assert_reason(&unarmed, "unmodeled_buff_support");
    common::equip_bow(&mut b);
    let supported = checked(eval(&b));
    assert_eq!(r.metrics, supported.metrics);
    let hit = "supported_elemental_hit_mult";
    approx(unarmed.buff_stats[ice][hit], 156.25);
    approx(supported.buff_stats[ice][hit], 156.25);
    assert_eq!(supported.buff_stats[ice]["prevent_elemental_ailments"], 1.0);
    activate(&mut b, ConditionKey::EnemyLowLife);
    approx(eval(&b).buff_stats[ice][hit], 156.25 * 1.3);
    link_buff(&mut b, ice, "SupportFarCombatPlayer");
    assert!(!eval(&b).complete);
    b.scenario.enemy_distance = Some(70.);
    let ranged = checked(eval(&b));
    approx(ranged.buff_stats[ice][hit], 156.25 * 1.3 * 1.25);
    link_buff(&mut b, ghost, area);
    let invalid = eval(&b);
    assert_rejected(&invalid, |u| u.stat_id == "base_skill_area_of_effect_+%");
    assert!(!invalid.buff_stats[ghost].contains_key("area_mult"));
}

#[test]
fn trinity_uses_whole_affinity_steps_and_a_separate_quality_threshold() {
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
        let expected = [
            (MainHandAvgHit, 297.5 * (1. + 0.06 * f64::from(steps))),
            (CombinedAps, if affinity >= 250 { 1.15 } else { 1. } / 0.85),
        ];
        assert_pack(b.clone(), expected);
    }
}

#[test]
fn socket_rules_do_not_depend_on_effect_names_or_grant_order() {
    let mut pack = (*imports().pack).clone();
    let host = "UnrelatedContainer";
    let rule = "EmbeddedRule";
    let action = "MetaNamedOrdinaryAttack";
    let spawn = "IndependentActor";
    let rename = |id: &mut String| {
        let new = match id.as_str() {
            "MetaMirageArcherPlayer" => host,
            "SupportMirageArcherPlayer" => rule,
            "MirageArcherSpawnPlayer" => spawn,
            "IceShotPlayer" => action,
            _ => return,
        };
        *id = new.into();
    };
    for set in &mut pack.skill_sets {
        rename(&mut set.effect_id);
        for id in &mut set.additional_granted_effects {
            rename(id);
        }
        if set.effect_id == host {
            set.additional_granted_effects.reverse();
        }
    }
    for level in &mut pack.skill_levels {
        rename(&mut level.effect_id);
    }
    pack.skill_sets
        .sort_by(|a, b| a.effect_id.cmp(&b.effect_id));
    pack.skill_levels
        .sort_by(|a, b| a.effect_id.cmp(&b.effect_id));
    let gems =
        gem_xml(host, 20) + &gem_xml(action, 20) + &gem_xml("SupportCooldownRecoveryPlayerTwo", 1);
    let load = |pack: &GamePack, main| {
        let xml = build_xml(90, "Ranger", &[EMPTY_TREE, &skill_set_xml(main, &[&gems])]);
        import_build_code(&encode_pob_xml(&xml), Some(pack), Some(imports().decoder))
            .unwrap()
            .build
    };
    let mut pack = Arc::new(pack);
    let b = load(&pack, 1);
    assert_eq!(b.skill_level, Some(level_20(action)));
    let report = eval_pack(&pack, b, &[Spirit]);
    assert_eq!(report.skill_executor, Some(pobr_core::SkillExecutor::Clone));
    assert_eq!(report.spirit_budget.unwrap().reserved, Some(60.));
    let owner = Arc::make_mut(&mut pack)
        .skill_sets
        .iter_mut()
        .find(|s| s.effect_id == host)
        .unwrap();
    owner
        .additional_granted_effects
        .push("SupportRapidAttacksPlayerTwo".into());
    let report = eval_pack(&pack, load(&pack, 2), &[Spirit]);
    assert_eq!(report.spirit_budget.unwrap().reserved, None);
}

fn socket_group_input(main: u8, ids: &[&str]) -> BuildSpec {
    let data = imports();
    let group: String = ids
        .iter()
        .map(|id| {
            gem_xml(
                id,
                if data.pack.primary_skill_set(id).unwrap().is_support {
                    1
                } else {
                    20
                },
            )
        })
        .collect();
    data.build(&build_xml(
        90,
        "Ranger",
        &[EMPTY_TREE, &skill_set_xml(main, &[&group])],
    ))
}

#[test]
fn reservation_efficiency_follows_the_socket_owner_across_delivery_modes() {
    let data = imports();
    for (host, child, stat) in [
        ("MetaMirageArcherPlayer", "IceShotPlayer", "meta"),
        ("MetaCastOnCritPlayer", "CometPlayer", "meta"),
        ("DemonMagusPlayer", "FrostBombPlayer", "companion"),
        ("BlasphemyPlayer", "EnfeeblePlayer", "aura"),
    ] {
        let run = |mut b: BuildSpec| {
            add_stat(
                &mut b,
                "efficiency",
                &format!("reservation_efficiency_+%_of_{stat}_skills"),
                50.,
            );
            data.session(b)
                .eval_with_sources(&[Spirit, ReservationEfficiency])
        };
        let report = run(socket_group_input(2, &[host, child]));
        assert_eq!(report.reservation_owner.as_deref(), Some(host));
        let budget = report.spirit_budget.as_ref().unwrap();
        let row = budget
            .breakdown
            .iter()
            .find(|r| r.skill_id == host)
            .unwrap();
        approx(row.efficiency_multiplier, 1.5);
        assert_eq!(
            report.metrics[&ReservationEfficiency], 150.,
            "{host} → {child}"
        );
        let single = run(socket_group_input(1, &[child]));
        assert_eq!(single.reservation_owner, None);
        assert_eq!(
            single.metrics[&ReservationEfficiency], 100.,
            "standalone {child}"
        );
    }
}

#[test]
fn execution_types_follow_ammo_and_support_grants() {
    let data = imports();
    let archer = "MetaMirageArcherPlayer";
    let ice = "IceShotPlayer";
    let volt = "SupportVoltPlayer";
    let ammo = "ExplosiveShotAmmoPlayer";
    let shot = data.eval(socket_group_input(2, &[archer, ammo, volt]), &[Spirit]);
    assert_rejected_stat(&shot, "inapplicable_support", volt);
    assert_eq!(shot.spirit_budget.unwrap().reserved, None);

    let grant = "SupportBoneShrapnelPlayer";
    let b = socket_group_input(3, &[archer, ice, grant]);
    assert_eq!(b.skill_parent.as_deref(), Some(ice));
    assert_eq!(b.linked_group_actives, [archer, ice]);
    let mut web = b.clone();
    web.skill_parent = Some(archer.into());
    web.linked_group_active_gems = vec![(archer.into(), 20, false), (ice.into(), 20, false)];
    for input in [b, web] {
        let r = data.eval(input, &[CombinedDps, MainHandAvgHit]);
        assert_eq!(r.skill_executor, Some(pobr_core::SkillExecutor::Clone));
        assert_eq!(
            r.unavailable_metrics[&CombinedDps],
            "unmodeled_proxy_damage"
        );
        assert!(
            !r.coverage_gate
                .unsupported
                .iter()
                .any(|e| e.reason == "invalid_skill_grant")
        );
    }
    let mut rejected = socket_group_input(3, &[archer, ice, "SupportDismemberPlayer"]);
    rejected.skill_parent = Some(ice.into());
    assert_reason(&data.eval(rejected, &[CombinedDps]), "invalid_skill_grant");
}

#[test]
fn hosted_curse_keeps_its_support_exclusions_when_another_group_is_selected() {
    let data = imports();
    let surge = "SupportArcaneSurgePlayer";
    let group = gem_xml("DemonMagusPlayer", 20)
        + &gem_xml("ElementalWeaknessPlayer", 20)
        + &gem_xml(surge, 1);
    let spark = gem_xml("SparkPlayer", 20);
    let xml = build_xml(
        90,
        "Witch",
        &[EMPTY_TREE, &skill_set_xml(1, &[&spark, &group])],
    );
    let b = data.build(&xml);
    let mut plain = b.clone();
    plain.active_buff_supports.clear();
    let bg = data.eval(b, &[CombinedDps]);
    assert_reason(&bg, "inapplicable_support");
    approx(
        bg.metrics[&CombinedDps],
        data.eval(plain, &[CombinedDps]).metrics[&CombinedDps],
    );
    let selected = socket_group_input(2, &["DemonMagusPlayer", "ElementalWeaknessPlayer", surge]);
    assert_reason(&data.eval(selected, &[CombinedDps]), "inapplicable_support");
}

#[test]
fn socket_rules_do_not_require_a_cast_time_trigger_or_override_a_usable_host() {
    let data = imports();
    let marks = "MetaDeadeyeMarksPlayer";
    for candidate in [false, true] {
        let mut b = socket_group_input(1, &[marks, "CometPlayer"]);
        if candidate {
            b.trigger_group = Some(pobr_core::TriggerGroup {
                owner: level_20(marks),
                quality: 0,
                others: vec![],
            });
        }
        let r = data.eval(b, &[CombinedDps, MainHandAvgHit]);
        assert_reason(&r, "invalid_trigger_group");
        approx(r.metrics[&CombinedDps], 0.);
        approx(r.metrics[&MainHandAvgHit], 0.);
    }
    for host in ["MetaArcaneArcheryPlayer", "MetaRangedAttackOnShockPlayer"] {
        let mut b = socket_group_input(2, &[host, "IceShotPlayer"]);
        b.weapons = vec![main_hand(100., 1., 0.)];
        let r = data.eval(b, &[CombinedDps, MainHandAvgHit]);
        assert_eq!(r.skill_executor, Some(pobr_core::SkillExecutor::Trigger));
        assert_eq!(r.trigger_status, Some(pobr_core::TriggerStatus::Missing));
        assert!(r.metrics[&MainHandAvgHit] > 0.);
        assert!(r.unavailable_metrics.contains_key(&CombinedDps));
    }
    let roar = "FerociousRoarMetaPlayer";
    let gems = gem_xml(roar, 20) + &gem_xml("InfernalCryPlayer", 20);
    let xml = build_xml(90, "Witch", &[EMPTY_TREE, &skill_set_xml(1, &[&gems])]);
    let (b, copy) = data.round_trip(&encode_pob_xml(&xml));
    assert_eq!(b.skill_level, Some(level_20(roar)));
    assert_eq!(copy.build.skill_level, b.skill_level);
}

#[test]
fn proxy_groups_reserve_once_and_keep_supports_on_their_actors() {
    let data = imports();
    let load = socket_group_input;
    let archer = "MetaMirageArcherPlayer";
    let ice = "IceShotPlayer";
    let recovery = "SupportCooldownRecoveryPlayerTwo";
    let attacks = "SupportRapidAttacksPlayerTwo";
    let ids = [archer, ice, recovery, attacks];
    // Switching to a standalone copy must not retain the hosted selection.
    let hosted = gem_xml(archer, 20) + &gem_xml(ice, 20);
    let groups = skill_set_xml(2, &[&hosted]).replace(
        "</SkillSet>",
        &format!("<Skill>{}</Skill></SkillSet>", gem_xml(ice, 20)),
    );
    let xml = build_xml(90, "Ranger", &[EMPTY_TREE, &groups]);
    let (mut dual, copy) = data.round_trip(&encode_pob_xml(&xml));
    assert_eq!(
        data.eval(copy.build, &[CombinedDps]).skill_executor,
        Some(pobr_core::SkillExecutor::Clone)
    );
    dual.weapons = vec![main_hand(100., 1., 0.)];
    let direct = BuildPatch::SetSkillGroup {
        skill_level: level_20(ice),
        skill_parent: None,
        trigger_group: None,
        skill_quality: 0,
        skill_corrupted: false,
        skill_detached_from_meta: false,
        skill_set_index: 0,
        linked_supports: vec![],
        linked_support_levels: vec![],
        linked_group_actives: vec![],
        linked_group_active_gems: vec![],
        edit_active_group: false,
        active_minion: None,
        has_squire: false,
    };
    let mut session = data.session(dual);
    let batch = session
        .eval_batch(&[vec![], vec![direct.clone()], vec![]], &[MainHandAvgHit])
        .unwrap();
    assert_eq!(batch.unavailable_indices, [0, 2]);
    assert!(batch.values[1] > 0.);
    session.apply_patch(&direct);
    let player = session.eval(&[MainHandAvgHit, CritChance, CritMult, CooldownUses]);
    assert!(player.unavailable_metrics.is_empty());
    assert_eq!(player.reservation_owner, None);
    assert_eq!(player.skill_executor, None);
    assert_eq!(player.spirit_budget.unwrap().reserved, Some(60.));
    for main in [1, 2] {
        let b = load(main, &ids);
        assert!(b.trigger_group.is_none());
        let session = data.session(b);
        let budget = session.eval(&[Spirit]).spirit_budget.unwrap();
        assert_eq!(budget.reserved, Some(60.));
        assert_eq!(budget.groups.len(), 1);
        assert_eq!(budget.groups[0].skill_id, archer);
        // The XML importer selects the embedded attack when the Meta gem is selected.
        assert_eq!(session.build().skill_level, Some(level_20(ice)));
        assert_eq!(session.build().linked_supports, [attacks]);
        let report = session.eval_with_sources(&[
            CombinedDps,
            MainHandAvgHit,
            CritChance,
            CritMult,
            CooldownUses,
            IgniteChance,
            LifeGainOnHit,
            RageOnHit,
            MaxLife,
        ]);
        assert_eq!(report.skill_executor, Some(pobr_core::SkillExecutor::Clone));
        assert_eq!(report.reservation_owner.as_deref(), Some(archer));
        for id in [
            CritChance,
            CritMult,
            CooldownUses,
            IgniteChance,
            LifeGainOnHit,
            RageOnHit,
        ] {
            assert_eq!(report.unavailable_metrics[&id], "unmodeled_proxy_damage");
        }
        assert!(!report.unavailable_metrics.contains_key(&MaxLife));
        assert_eq!(
            report.unavailable_metrics[&CombinedDps],
            "unmodeled_proxy_damage"
        );
        assert!(report.hit_breakdown.is_empty());
        assert!(report.trigger_status.is_none());
        assert!(!report.skill_use.contains_key("mana_cost"));
        let edited = session.eval_patched(
            &[BuildPatch::RemoveLinkedSupport { id: attacks.into() }],
            &[Spirit],
        );
        assert_eq!(edited.spirit_budget.unwrap().reserved, Some(60.));
    }
    let reserve = |ids: &[&str]| {
        data.eval(load(1, ids), &[Spirit])
            .spirit_budget
            .unwrap()
            .reserved
    };
    assert_eq!(
        reserve(&["MetaMirageDeadeyePlayer", ice, recovery, attacks]),
        Some(0.)
    );
    assert_eq!(
        reserve(&[
            archer,
            "ExplosiveShotAmmoPlayer",
            recovery,
            "ProlongedDurationSupportPlayerTwo"
        ]),
        Some(60.)
    );
    assert_eq!(
        reserve(&[
            "SquireCompanionPlayer",
            "WhirlingAssaultPlayer",
            "AncestralCryPlayer",
            attacks
        ]),
        Some(0.)
    );
    assert_eq!(
        reserve(&[
            "DemonMagusPlayer",
            "FrostBombPlayer",
            "ElementalWeaknessPlayer",
            "SupportPotentExposurePlayer"
        ]),
        Some(0.)
    );
    assert_eq!(
        reserve(&[
            "SpiritVesselPlayer",
            "WolfLunarBlessingPlayer",
            "WalkingCalamityPlayer"
        ]),
        Some(0.)
    );
    let invalid = data.eval(load(2, &[archer, "SparkPlayer"]), &[MainHandAvgHit, Spirit]);
    assert_reason(&invalid, "invalid_proxy_skill");
    assert_eq!(invalid.spirit_budget.unwrap().reserved, None);
    assert!(invalid.unavailable_metrics.contains_key(&MainHandAvgHit));
    let wall = data.eval(
        load(2, &["DemonMagusPlayer", "FlameWallPlayer"]),
        &[CombinedDps, CombinedAps],
    );
    assert!(!wall.skill_use.contains_key("fire_dot_dps"));
    assert_eq!(wall.metrics[&CombinedAps], 0.);
    assert_eq!(
        wall.unavailable_metrics[&CombinedAps],
        "unmodeled_proxy_damage"
    );

    // A native socket rule can validate a child without scheduling energy.
    let marks = "MetaDeadeyeMarksPlayer";
    let mut mark = load(2, &[marks, "SnipersMarkPlayer"]);
    mark.trigger_group = Some(pobr_core::TriggerGroup {
        owner: level_20(marks),
        quality: 0,
        others: vec![],
    });
    let mark = data.session(mark);
    assert!(mark.build().trigger_group.is_none());
    let report = mark.eval(&[Spirit]);
    assert!(report.spirit_budget.unwrap().reserved.is_some());
    assert!(report.trigger_status.is_none());
    assert_eq!(
        reserve(&[
            "SquireCompanionPlayer",
            "EngagePlayer",
            "SnipersMarkPlayer",
            "SupportOpeningMovePlayer"
        ]),
        None
    );
    assert_eq!(reserve(&[archer, ice, "SupportMeatShieldPlayerTwo"]), None);
}

#[test]
fn trigger_hosts_keep_the_child_hit_separate_from_cast_speed() {
    let data = imports();
    let comet = gem_xml("CometPlayer", 20);
    let load = |host, extra: &str| {
        let group = gem_xml(host, 20) + &comet + extra;
        let xml = build_xml(90, "Witch", &[&skill_set_xml(2, &[&group])]);
        let (mut b, copy) = data.round_trip(&encode_pob_xml(&xml));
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
    let run = |b| data.eval(b, &metrics);
    let mut b = load(
        "MetaCastOnElementalAilmentPlayer",
        &gem_xml("SupportBoundlessEnergyPlayerTwo", 1),
    );
    let r = run(b.clone());
    assert_eq!(r.skill_executor, Some(pobr_core::SkillExecutor::Trigger));
    approx(r.metrics[&MainHandAvgHit], 984.);
    approx(r.metrics[&HitDps], 0.);
    for key in ["chill_magnitude_hit", "freeze_buildup_hit"] {
        approx(r.skill_use[key], 984.);
    }
    assert_reason(&r, "missing_scenario_input:trigger_rate");
    assert_eq!(
        r.scenario_sources[&ScenarioVar::TriggerRate],
        pobr_core::ScenarioSource::Missing
    );
    assert!(!r.unavailable_metrics.contains_key(&MainHandAvgHit));
    for metric in [HitDps, CombinedAps, TotalTriggerRate] {
        assert_eq!(
            r.unavailable_metrics[&metric],
            "missing_scenario_input:trigger_rate"
        );
    }
    approx(r.metrics[&MetaEnergyGenMult], 202.);
    approx(r.skill_use["max_trigger_energy"], 240.);
    let batch = data
        .session(b.clone())
        .eval_batch(
            &[
                vec![],
                vec![pobr_core::BuildPatch::SetScenarioVar {
                    var: ScenarioVar::TriggerRate,
                    value: 0.,
                }],
            ],
            &metrics,
        )
        .unwrap();
    assert_eq!(batch.unavailable_indices, [1, 2, 3]);
    set_var(&mut b, ScenarioVar::TriggerEventsPerSecond, 3.);
    for (energy, rate) in [(50., 1.), (120., 3.), (520., 3.)] {
        set_var(&mut b, ScenarioVar::TriggerEnergyPerEvent, energy);
        let r = run(b.clone());
        approx(r.metrics[&HitDps], 984. * rate);
        approx(r.metrics[&TotalTriggerRate], rate);
        approx(r.trigger_rates["CometPlayer"], rate);
        assert_eq!(r.trigger_status, Some(pobr_core::TriggerStatus::Energy));
        assert_eq!(
            r.scenario_sources[&ScenarioVar::TriggerRate],
            pobr_core::ScenarioSource::Derived
        );
        assert!(
            r.relevant_vars
                .contains(&ScenarioVar::TriggerEventsPerSecond)
        );
        assert!(
            r.relevant_vars
                .contains(&ScenarioVar::TriggerEnergyPerEvent)
        );
    }
    // An observed zero supersedes even a calculable energy rate.
    set_var(&mut b, ScenarioVar::TriggerRate, 0.);
    let observed = run(b);
    assert_eq!(
        observed.trigger_status,
        Some(pobr_core::TriggerStatus::Observed)
    );
    assert_eq!(
        observed.scenario_sources[&ScenarioVar::TriggerRate],
        pobr_core::ScenarioSource::Explicit
    );
    assert!(observed.unavailable_metrics.is_empty());
    approx(observed.metrics[&HitDps], 0.);
    approx(observed.metrics[&MainHandAvgHit], 984.);
    let mut two = load("MetaCastOnCritPlayer", &gem_xml("ArcPlayer", 20));
    set_var(&mut two, ScenarioVar::TriggerRate, 0.);
    let r = run(two);
    approx(r.skill_use["max_trigger_energy"], 350.);
    approx(r.metrics[&HitDps], 0.);
    approx(
        r.skill_use["freeze_buildup_hit"],
        r.metrics[&MainHandAvgHit],
    );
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
fn trigger_groups_preserve_cooldowns_energy_caps_selection_and_inhibited_state() {
    let data = imports();
    let metrics = [
        MainHandAvgHit,
        CombinedAps,
        HitDps,
        TotalTriggerRate,
        MetaEnergyGenMult,
    ];
    let load = |gems: &str| {
        let xml = build_xml(90, "Witch", &[&skill_set_xml(2, &[gems])]);
        let mut b = data.build(&xml);
        b.scenario.apply_crit_average = false;
        b
    };

    // Non-Meta `TriggersOtherSkill` first in a multi-active group must not hijack selection.
    let non_meta = load(&(gem_xml("AncestralCryPlayer", 20) + &gem_xml("CometPlayer", 20)));
    assert!(non_meta.trigger_group.is_none());
    let r = data.eval(non_meta, &metrics);
    approx(r.metrics[&MainHandAvgHit], 984.);
    assert_no_unsupported_stat(&r, "trigger_rate");
    assert!(
        !r.coverage_gate
            .unsupported
            .iter()
            .any(|u| u.reason == "invalid_trigger_group")
    );

    // A trigger link's shorter cooldown (200ms) must not overwrite a spell's longer cooldown (6000ms).
    let mut frost =
        load(&(gem_xml("MetaCastOnMeleeKillPlayer", 8) + &gem_xml("FrostBombPlayer", 20)));
    set_var(&mut frost, ScenarioVar::TriggerRate, 10.);
    let rf = data.eval(frost, &metrics);
    approx(rf.skill_use["interval_seconds"], 6.);
    let frost_rate = 1. / (182. * 0.033);
    approx(rf.metrics[&CombinedAps], frost_rate);
    approx(rf.metrics[&TotalTriggerRate], frost_rate);

    let mut comet_mk =
        load(&(gem_xml("MetaCastOnMeleeKillPlayer", 8) + &gem_xml("CometPlayer", 20)));
    set_var(&mut comet_mk, ScenarioVar::TriggerRate, 10.);
    let rc = data.eval(comet_mk, &metrics);
    approx(rc.skill_use["interval_seconds"], 0.2);
    approx(rc.metrics[&CombinedAps], 1. / (7. * 0.033));

    // Unknown trigger host level clears trigger_energy and leaves rate at 0 without asking for trigger_rate.
    let mut bad_lv = load(&(gem_xml("MetaCastOnCritPlayer", 99) + &gem_xml("CometPlayer", 20)));
    set_var(&mut bad_lv, ScenarioVar::TriggerRate, 2.);
    let rb = data.eval(bad_lv, &metrics);
    assert_reason(&rb, "unknown_trigger_level");
    assert_no_unsupported_stat(&rb, "trigger_rate");
    assert!(!rb.skill_use.contains_key("max_trigger_energy"));
    approx(rb.metrics[&MainHandAvgHit], 0.);
    approx(rb.metrics[&CombinedAps], 0.);
    approx(rb.metrics[&TotalTriggerRate], 0.);

    // Inhibited triggered spell does not emit a spurious missing trigger_rate.
    let mut inhibited = load(
        &(gem_xml("MetaCastOnCritPlayer", 20)
            + &gem_xml("CometPlayer", 20)
            + &gem_xml("SupportBloodMagicPlayer", 1)),
    );
    inhibited.base_es = 100.;
    add_stat(
        &mut inhibited,
        "keystone",
        "your_life_cannot_change_while_you_have_energy_shield",
        1.,
    );
    let ri = data.eval(inhibited, &metrics);
    assert_reason(&ri, "inhibited_life_cost");
    assert_eq!(ri.trigger_status, Some(pobr_core::TriggerStatus::Inhibited));
    assert_no_unsupported_stat(&ri, "trigger_rate");
    approx(ri.metrics[&CombinedAps], 0.);
    approx(ri.metrics[&TotalTriggerRate], 0.);

    // SupportEnergyCapacitor scales Invocation max energy; capacity below cost blocks triggering.
    let inv_cap = load(
        &(gem_xml("MetaElementalInvocationPlayer", 20)
            + &gem_xml("CometPlayer", 20)
            + &gem_xml("SupportEnergyCapacitorPlayer", 1)),
    );
    let rcap = data.eval(inv_cap, &metrics);
    assert_no_unsupported_stat(&rcap, "skill_maximum_energy_+%");
    approx(rcap.skill_use["max_trigger_energy"], 900.);

    let mut inv_low =
        load(&(gem_xml("MetaElementalInvocationPlayer", 20) + &gem_xml("CometPlayer", 20)));
    add_stat(
        &mut inv_low,
        "debuff",
        "invocation_skill_maximum_energy_+%",
        -60.,
    );
    let rlow_idle = data.eval(inv_low.clone(), &metrics);
    approx(rlow_idle.skill_use["max_trigger_energy"], 200.);
    assert_eq!(
        rlow_idle.trigger_status,
        Some(pobr_core::TriggerStatus::InsufficientCapacity)
    );
    approx(rlow_idle.skill_use["trigger_energy_cost"], 240.);
    assert_no_unsupported_stat(&rlow_idle, "trigger_rate");
    approx(rlow_idle.metrics[&CombinedAps], 0.);

    set_var(&mut inv_low, ScenarioVar::TriggerRate, 2.);
    let rlow = data.eval(inv_low.clone(), &metrics);
    assert_eq!(
        rlow.trigger_status,
        Some(pobr_core::TriggerStatus::InsufficientCapacity)
    );
    assert!(rlow.unavailable_metrics.is_empty());
    approx(rlow.metrics[&MainHandAvgHit], 984.);
    approx(rlow.metrics[&CombinedAps], 0.);
    approx(rlow.metrics[&HitDps], 0.);
    // Ritual Cadence halves cost to 120 <= 200, allowing the Invocation to trigger again.
    inv_low.allocated_passives.push(11230);
    let rlow_rc = data.eval(inv_low, &metrics);
    approx(rlow_rc.skill_use["trigger_energy_cost"], 120.);
    approx(rlow_rc.metrics[&CombinedAps], 2.);

    // The Soul Springs Eternal (`ascendancy_energy_generated_+%_final`) scales Meta energy multiplicatively.
    let mut soul =
        load(&(gem_xml("MetaCastOnElementalAilmentPlayer", 20) + &gem_xml("CometPlayer", 20)));
    soul.allocated_passives.push(63236);
    set_var(&mut soul, ScenarioVar::TriggerEventsPerSecond, 3.);
    set_var(&mut soul, ScenarioVar::TriggerEnergyPerEvent, 50.);
    let rs = data.eval(soul, &metrics);
    assert_no_unsupported_stat(&rs, "ascendancy_energy_generated_+%_final");
    approx(rs.metrics[&MetaEnergyGenMult], 157. * 1.35);
    approx(rs.skill_use["trigger_energy_gain"], 50. * 1.57 * 1.35);
    approx(rs.metrics[&TotalTriggerRate], 1.);
}

#[test]
fn socketed_curse_owns_its_quality_links_and_aura_penalty() {
    let data = imports();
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
        let mut b = data.build(&xml);
        b.scenario.apply_crit_average = false;
        assert!(b.active_buff_supports.is_empty());
        let r = assert_pack_values(&data.pack, b, [(MainHandAvgHit, 297.5 * (1. + res / 100.))]);
        approx(r.buff_stats[weak]["radius_m"], radius);
        assert_eq!(r.buff_stats[weak].contains_key("mana_cost"), radius == 3.1);
        assert!(r.derived_conditions.contains(&ConditionKey::EnemyCursed));
    }

    let other = "TemporalChainsPlayer";
    let mut b = lightning_bolt([weak, other]);
    b.base_life = 1000.;
    for curse in [weak, other] {
        b.meta_links
            .insert(curse.into(), level_20("BlasphemyPlayer"));
        link_buff(&mut b, curse, "SupportVitalityPlayerTwo");
    }
    let run = |b| data.eval(b, &[LifeRegen]);
    let shared = checked(run(b.clone()));
    approx(shared.metrics[&LifeRegen], 20.);
    for support in [
        "SupportEfficiencyPlayer",
        "SupportRapidCastingPlayer",
        "SupportMobilityPlayer",
        "SupportSpellEchoPlayer",
    ] {
        let mut linked = b.clone();
        link_buff(&mut linked, weak, support);
        let r = run(linked);
        assert_rejected(&r, |u| {
            u.instance_id.0.ends_with(support) && u.reason == "unmodeled_buff_support"
        });
        assert_eq!(r.buff_stats, shared.buff_stats);
    }
    b.meta_links.clear();
    b.meta_links
        .insert(weak.into(), level_20("TimeOfNeedPlayer"));
    let r = run(b);
    assert_reason(&r, "invalid_meta_link");
    approx(r.metrics[&LifeRegen], 0.);
}

#[test]
fn enduring_legacy_sustains_socketed_banners_with_reduced_aura_effect_and_area() {
    let imp = imports();
    let pack = &imp.pack;
    let strike = gem_xml("IceStrikePlayer", 20);
    let war = gem_xml("WarBannerReservationPlayer", 20);
    let herald = gem_xml("HeraldOfAshPlayer", 20);
    let defiance = gem_xml("DefianceBannerReservationPlayer", 20);
    let legacy = gem_xml("EnduringLegacyReservationPlayer", 20) + &war + &herald;
    let xml = build_xml(
        90,
        "Duelist",
        &[&skill_set_xml(1, &[&strike, &legacy, &defiance])],
    );
    let mut b = imp.build(&xml);
    b.scenario.apply_crit_average = false;
    b.weapons = vec![main_hand(100., 1.5, 5.)];
    assert_eq!(
        b.meta_links.get("WarBannerReservationPlayer"),
        Some(&("EnduringLegacyReservationPlayer".into(), 20))
    );
    assert!(!b.meta_links.contains_key("HeraldOfAshPlayer"));
    assert!(!b.meta_links.contains_key("DefianceBannerReservationPlayer"));
    // +40% increased Banner Aura Effect, Inspiring Leader (+25% all res), Banner Life Regen (60%/min = 1%/s),
    // and +1 to all Skill Gems (raises Enduring Legacy Lv20 -> Lv21: -49% aura effect, -40% area).
    b.packets.push(passive_pkt(
        "banner_passives",
        &[
            ("banner_aura_effect_+%", 40.),
            ("base_banner_resist_all_elements_%_to_apply", 25.),
            (
                "base_banner_life_regeneration_rate_per_minute_%_to_apply",
                60.,
            ),
            ("all_skill_gem_level_+", 1.),
        ],
    ));
    let mut plain = b.clone();
    plain.meta_links.clear();
    let r_off = eval_pack(
        pack,
        plain,
        &[FireRes, CombinedDps, MovementSpeed, LifeRegen],
    );
    let r = eval_pack(
        pack,
        b.clone(),
        &[
            FireRes,
            CombinedDps,
            MovementSpeed,
            LifeRegen,
            MaxLife,
            LifeBeforeHit,
        ],
    );
    assert_complete(&r);
    assert!(r.derived_conditions.contains(&ConditionKey::BannerPlanted));
    assert!(
        !r_off
            .derived_conditions
            .contains(&ConditionKey::BannerPlanted)
    );
    // buff_scale = 1.40 * (1 - 0.49) = 0.714; Inspiring Leader = floor(25 * 0.714) = 17% all res.
    approx(r.metrics[&FireRes] - r_off.metrics[&FireRes], 17.);
    // Defiance Banner is not socketed in Enduring Legacy and banner_planted is off, so movement speed stays unchanged.
    approx(r.metrics[&MovementSpeed], r_off.metrics[&MovementSpeed]);
    // War Banner gives floor(25 * 0.714) = 17% more attack damage & 17% increased attack speed.
    assert!(r.metrics[&CombinedDps] > r_off.metrics[&CombinedDps] * 1.25);
    // Banner life regen scaled by 0.714: floor(60 * 0.714) = 42%/min = 0.7%/s.
    assert!(r.metrics[&LifeRegen] > r_off.metrics[&LifeRegen]);
    // Area of Effect reflects -40% final at Lv21 Enduring Legacy.
    approx(r.buff_stats["WarBannerPlayer"]["area_mult"], 60.);

    // Linking a life-reservation support to Enduring Legacy reserves life for its socketed banner's 60 Spirit.
    let mut reserved = b.clone();
    let converted = supported_gems("EnduringLegacyReservationPlayer", None, COMMUNION) + &war;
    reserved.reservation_groups = imp
        .build(&xml.replace(&legacy, &converted))
        .reservation_groups;
    let r_res = eval_pack(pack, reserved, &[MaxLife, LifeBeforeHit]);
    assert_complete(&r_res);
    assert!(
        r_res.metrics[&LifeBeforeHit] < r.metrics[&LifeBeforeHit],
        "expected banner spirit reservation to convert to life reservation: {} vs {}",
        r_res.metrics[&LifeBeforeHit],
        r.metrics[&LifeBeforeHit]
    );

    // Distinct active banners each grant their own floored Inspiring Leader resistance & life regen,
    // while a standalone copy of an Enduring Legacy banner supersedes the reduced aura penalty when planted.
    let dread = gem_xml("DreadBannerReservationPlayer", 20);
    let legacy_three = gem_xml("EnduringLegacyReservationPlayer", 20) + &war + &dread + &defiance;
    let xml_dual = build_xml(
        90,
        "Duelist",
        &[&skill_set_xml(1, &[&strike, &legacy_three, &war])],
    );
    let mut dual = imp.build(&xml_dual);
    assert_eq!(
        dual.standalone_banners.get("WarBannerReservationPlayer"),
        Some(&pobr_core::StandaloneBanner::new(20, 0, false, vec![]))
    );
    dual.packets.push(passive_pkt(
        "banner_passives",
        &[
            ("banner_aura_effect_+%", 40.),
            ("base_banner_resist_all_elements_%_to_apply", 25.),
            (
                "base_banner_life_regeneration_rate_per_minute_%_to_apply",
                60.,
            ),
        ],
    ));
    dual.scenario.base_resistance_penalty = -60.;
    // BannerPlanted OFF: 3 Enduring Legacy banners at 140% * 0.50 = 70% -> 3 * floor(25 * 0.70) = 51% all res.
    let r_dual_off = eval_pack(pack, dual.clone(), &[FireRes, LifeRegen]);
    assert_complete(&r_dual_off);
    approx(r_dual_off.metrics[&FireRes], -9.);
    approx(r_dual_off.buff_stats["WarBannerPlayer"]["area_mult"], 59.);
    // BannerPlanted ON: standalone War Banner supersedes Enduring Legacy (140% -> floor(25 * 1.40) = 35%),
    // while Dread + Defiance stay at 70% (17% each): 35 + 17 + 17 = 69% -> -60 + 69 = +9% fire res.
    dual.scenario.conditions.insert(ConditionKey::BannerPlanted);
    let r_dual_on = eval_pack(pack, dual, &[FireRes, LifeRegen]);
    assert_complete(&r_dual_on);
    approx(r_dual_on.metrics[&FireRes], 9.);
    approx(r_dual_on.buff_stats["WarBannerPlayer"]["area_mult"], 100.);
    assert!(r_dual_on.metrics[&LifeRegen] > r_dual_off.metrics[&LifeRegen]);
}

#[test]
fn meta_banner_levels_count_only_supports_that_modify_the_host() {
    let imp = imports();
    let strike = gem_xml("IceStrikePlayer", 20);
    let group = gem_xml("EnduringLegacyReservationPlayer", 18)
        + &gem_xml("DreadBannerReservationPlayer", 19)
        + &gem_xml("WarBannerReservationPlayer", 19)
        + &gem_xml("DefianceBannerReservationPlayer", 19)
        + &gem_xml("SupportUhtredOmenPlayer", 1);
    // A level 18 host retains 57% area, level 20 retains 59%. Expanse
    // doubles the banners' area but cannot support the persistent host.
    let clarity = gem_xml("SupportClarityPlayer", 1);
    let expanse = gem_xml("SupportExpansePlayer", 1);
    let vitality = gem_xml("SupportVitalityPlayer", 1);
    for (links, area) in [
        (String::new(), 57.),
        (expanse.clone(), 114.),
        (clarity.clone(), 59.),
        (clarity.clone() + &expanse, 118.),
        (clarity + &vitality, 57.),
    ] {
        let xml = build_xml(
            90,
            "Duelist",
            &[&skill_set_xml(1, &[&strike, &(group.clone() + &links)])],
        );
        let r = checked(imp.eval(imp.build(&xml), &[FireRes]));
        for banner in [
            "DreadBannerPlayer",
            "DefianceBannerPlayer",
            "WarBannerPlayer",
        ] {
            approx(r.buff_stats[banner]["area_mult"], area);
        }
    }
}

#[test]
fn banner_passives_require_an_active_banner_even_if_planted_is_checked() {
    let mut b = passive_build(
        "banner",
        &[
            (
                "base_banner_life_regeneration_rate_per_minute_%_to_apply",
                60.,
            ),
            ("base_banner_resist_all_elements_%_to_apply", 25.),
        ],
    );
    activate(&mut b, ConditionKey::BannerPlanted);
    assert_pack(b, [(FireRes, 0.), (LifeRegen, 0.)]);
}

#[test]
fn standalone_banner_switch_preserves_source_and_session_state() {
    use pobr_core::StandaloneBanner;

    let imp = imports();
    let war = "WarBannerReservationPlayer";
    let prep = |b: &mut BuildSpec| {
        b.base_armour = 2000.;
        b.base_evasion = 1000.;
        b.scenario.enemy_accuracy = Some(1000.);
        b.scenario.enemy_hit_damage = Some([0., 2000., 0., 0., 0.]);
        b.scenario.base_resistance_penalty = 0.;
        b.packets.push(passive_pkt(
            "corrupted_gem_bonus",
            &[("corrupted_skill_gem_level_+", 1.)],
        ));
    };

    let strike = gem_xml("IceStrikePlayer", 20);
    let legacy_host = gem_xml("EnduringLegacyReservationPlayer", 20)
        + r#"<Gem skillId="WarBannerReservationPlayer" level="18" quality="10" enabled="true"/>"#
        + &gem_xml("SupportRefractionPlayerTwo", 1);
    let standalone_war = String::from(
        r#"<Gem skillId="WarBannerReservationPlayer" level="21" quality="20" enabled="true" corrupted="true"/>"#,
    ) + &gem_xml("SupportRefractionPlayer", 1)
        + &gem_xml("SupportMagnifiedAreaPlayer", 1);
    let xml = build_xml(
        90,
        "Duelist",
        &[&skill_set_xml(1, &[&strike, &legacy_host, &standalone_war])],
    );
    let mut b = imp.build(&xml);
    let standalone = StandaloneBanner::new(
        21,
        20,
        true,
        vec![
            "SupportRefractionPlayer".into(),
            "SupportMagnifiedAreaPlayer".into(),
        ],
    );
    assert_eq!(b.standalone_banners.get(war), Some(&standalone));
    assert!(!b.corrupted_buffs.contains(war));
    assert_eq!(b.active_buff_qualities, vec![(war.into(), 10)]);
    prep(&mut b);

    let reference = |group: &str, planted| {
        let xml = build_xml(90, "Duelist", &[&skill_set_xml(1, &[&strike, group])]);
        let mut single = imp.build(&xml);
        prep(&mut single);
        if planted {
            activate(&mut single, ConditionKey::BannerPlanted);
        }
        checked(imp.eval(single, &[FireMaxHit, Ehp]))
    };
    let r_pure_standalone = reference(&standalone_war, true);
    let r_pure_host = reference(&legacy_host, false);

    // A session toggle must be reversible.
    let mut sess = imp.session(b);
    let r_off = sess.eval(&[FireMaxHit, Ehp]);
    assert_complete(&r_off);
    approx(r_off.metrics[&FireMaxHit], r_pure_host.metrics[&FireMaxHit]);
    approx(r_off.metrics[&Ehp], r_pure_host.metrics[&Ehp]);
    assert_eq!(
        r_off.buff_stats["WarBannerPlayer"],
        r_pure_host.buff_stats["WarBannerPlayer"]
    );
    // Lv18 base radius = 5.9m, Enduring Legacy area_mult = 59% -> 5.9 * sqrt(0.59).
    approx(r_off.buff_stats["WarBannerPlayer"]["area_mult"], 59.);

    sess.apply_patch(&BuildPatch::SetCondition {
        condition: ConditionKey::BannerPlanted,
        active: true,
    });
    let r_on = sess.eval(&[FireMaxHit, Ehp]);
    assert_complete(&r_on);
    // Host Refraction II must NOT leak onto planted standalone War Banner (drops to Tier I).
    assert!(r_on.metrics[&FireMaxHit] < r_off.metrics[&FireMaxHit]);
    approx(
        r_on.metrics[&FireMaxHit],
        r_pure_standalone.metrics[&FireMaxHit],
    );
    approx(r_on.metrics[&Ehp], r_pure_standalone.metrics[&Ehp]);
    // Lv21 + 1 (corrupted) = Lv22 base radius = 6.3m, Magnified Area = 135% area_mult.
    assert_eq!(
        r_on.buff_stats["WarBannerPlayer"],
        r_pure_standalone.buff_stats["WarBannerPlayer"]
    );
    approx(r_on.buff_stats["WarBannerPlayer"]["area_mult"], 135.);
    approx(r_on.buff_stats["WarBannerPlayer"]["radius_m"], 7.3);

    // Toggling BannerPlanted back OFF restores the exact Enduring Legacy host copy.
    sess.apply_patch(&BuildPatch::SetCondition {
        condition: ConditionKey::BannerPlanted,
        active: false,
    });
    let r_restored = sess.eval(&[FireMaxHit, Ehp]);
    assert_complete(&r_restored);
    assert_eq!(r_restored.metrics, r_off.metrics);
    assert_eq!(r_restored.buff_stats, r_off.buff_stats);
    // Selecting the hosted gem must preserve its level while switching buff sources.
    let xml_main_host = format!(
        r#"<PathOfBuilding2><Build level="90" className="Duelist" mainSocketGroup="1"/>
<Skills activeSkillSet="1"><SkillSet id="1">
  <Skill enabled="true" mainActiveSkill="2">{legacy_host}</Skill>
  <Skill enabled="true" mainActiveSkill="1">{standalone_war}</Skill>
</SkillSet></Skills></PathOfBuilding2>"#
    );
    let mut main_host_b = imp.build(&xml_main_host);
    assert!(!main_host_b.skill_detached_from_meta);
    assert_eq!(
        main_host_b.skill_level,
        Some(("WarBannerReservationPlayer".into(), 18))
    );
    prep(&mut main_host_b);
    let r_main_host_off = checked(imp.eval(main_host_b.clone(), &[FireMaxHit, Ehp]));
    approx(
        r_main_host_off.metrics[&FireMaxHit],
        r_pure_host.metrics[&FireMaxHit],
    );
    main_host_b
        .scenario
        .conditions
        .insert(ConditionKey::BannerPlanted);
    let r_main_host_on = checked(imp.eval(main_host_b, &[FireMaxHit, Ehp]));
    assert_eq!(
        r_main_host_on.skill_level,
        Some(("WarBannerReservationPlayer".into(), 18))
    );
    approx(
        r_main_host_on.metrics[&FireMaxHit],
        r_pure_standalone.metrics[&FireMaxHit],
    );
    assert_eq!(
        r_main_host_on.buff_stats["WarBannerPlayer"],
        r_pure_standalone.buff_stats["WarBannerPlayer"]
    );
    // A sibling's support must disappear when the Web group is normalized.
    let imported = imp.xml(&xml);
    let mut web_doc = BuildDocument {
        build: imported.build,
        meta: imported.meta.unwrap(),
    };
    web_doc.build.scenario.conditions.extend([
        ConditionKey::NotHitRecently,
        ConditionKey::NotCritRecently,
        ConditionKey::NotDodgeRolledRecently,
    ]);
    let spec = web_doc.build.standalone_banners.get_mut(war).unwrap();
    spec.group_actives = vec![war.into(), "SparkPlayer".into()];
    spec.supports.insert(0, "SupportArcaneSurgePlayer".into());
    let sess_web = imp.session(web_doc.build.clone());
    assert_eq!(
        sess_web.build().standalone_banners.get(war),
        Some(&standalone)
    );
    let exported = imp.export(web_doc.clone());
    let reimported = imp.code(&exported);
    assert!(
        !reimported.meta.as_ref().unwrap().has_native_inputs,
        "normalized standalone_banners matching XML groups should not emit <PoBR> delta"
    );
    assert_eq!(
        reimported.build.standalone_banners.get(war),
        Some(&standalone)
    );
    // Explicitly suppressing standalone_banners over XML groups must stay empty after round-trip.
    let mut cleared_doc = web_doc;
    cleared_doc.build.standalone_banners.clear();
    let cleared_code = imp.export(cleared_doc);
    let cleared_reimported = imp.code(&cleared_code);
    assert!(cleared_reimported.build.standalone_banners.is_empty());
    // Conflicting duplicate standalone banners and malformed non-legacy entries fail closed.
    let standalone_dup_conflict = gem_xml("WarBannerReservationPlayer", 19);
    let dup_b = imp.build(&build_xml(
        90,
        "Duelist",
        &[&skill_set_xml(
            1,
            &[
                &strike,
                &legacy_host,
                &standalone_war,
                &standalone_dup_conflict,
            ],
        )],
    ));
    assert!(
        dup_b
            .import_unsupported
            .iter()
            .any(|u| u.reason == "conflicting_duplicate_buff"
                && u.stat_id == "WarBannerReservationPlayer")
    );
    let mut malformed = imp.build(&xml);
    malformed.standalone_banners.insert(
        "WarBannerReservationPlayer".into(),
        StandaloneBanner {
            level: None,
            supports: vec!["SupportRefractionPlayer".into()],
            ..Default::default()
        },
    );
    let r_malformed = imp.eval(malformed, &[FireRes]);
    assert!(!r_malformed.complete);
    assert!(
        r_malformed
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.reason == "invalid_standalone_banner")
    );
}

#[test]
fn hosted_banner_level_bonus_stays_with_the_remaining_banners() {
    let imp = imports();
    let strike = gem_xml("IceStrikePlayer", 20);
    // Host-only Uhtred's Exodus (+3 levels) must NOT apply to planted standalone War Banner,
    //    and partial override with a second banner in Enduring Legacy keeps Dread Banner hosted.
    let legacy_uhtred = gem_xml("EnduringLegacyReservationPlayer", 20)
        + &gem_xml("WarBannerReservationPlayer", 18)
        + &gem_xml("DreadBannerReservationPlayer", 18)
        + &gem_xml("SupportUhtredExodusPlayer", 1);
    let standalone_plain =
        gem_xml("WarBannerReservationPlayer", 15) + &gem_xml("SupportMagnifiedAreaPlayer", 1);
    let xml_partial = build_xml(
        90,
        "Duelist",
        &[&skill_set_xml(
            1,
            &[&strike, &legacy_uhtred, &standalone_plain],
        )],
    );
    let mut partial = imp.build(&xml_partial);
    let r_partial_off = checked(imp.eval(partial.clone(), &[FireRes]));
    // Exodus raises both the level 18 child and the level 20 host (+3).
    approx(
        r_partial_off.buff_stats["WarBannerPlayer"]["area_mult"],
        62.,
    );
    approx(r_partial_off.buff_stats["WarBannerPlayer"]["radius_m"], 4.8);
    partial
        .scenario
        .conditions
        .insert(ConditionKey::BannerPlanted);
    let r_partial_on = checked(imp.eval(partial, &[FireRes]));
    // Planted standalone War Banner uses Lv15 (56 units, NO Uhtred's Exodus!) at 135% area_mult.
    approx(r_partial_on.buff_stats["WarBannerPlayer"]["radius_m"], 6.4);
    // Dread Banner remains hosted by Enduring Legacy with Uhtred's Exodus (Lv21, 62% area_mult).
    approx(
        r_partial_on.buff_stats["DreadBannerPlayer"]["radius_m"],
        4.8,
    );
}

#[test]
fn standalone_banner_quality_applies_to_its_own_reservation() {
    let imp = imports();
    let strike = gem_xml("IceStrikePlayer", 20);
    // Dual life reservations: both Enduring Legacy (60 Spirit) and standalone War Banner (30 Spirit, q=20)
    //    linked with Atziri's Communion stay active and complete across BannerPlanted OFF and ON,
    //    and standalone quality (+10% reservation efficiency) applies even while BannerPlanted is OFF.
    let legacy_life = gem_xml("EnduringLegacyReservationPlayer", 20)
        + &gem_xml("WarBannerReservationPlayer", 18)
        + &gem_xml("SupportAtzirisCommunionPlayer", 1);
    let reserved = |quality| {
        let banner = supported_gems("WarBannerReservationPlayer", quality, COMMUNION);
        imp.build(&build_xml(
            90,
            "Duelist",
            &[&skill_set_xml(1, &[&strike, &legacy_life, &banner])],
        ))
    };
    let b_res_q0 = reserved(None);
    let mut b_res_q20 = reserved(Some(20));
    assert_eq!(b_res_q20.life_reserved_groups.len(), 2);
    let r_res_q0_off = imp.eval(b_res_q0, &[MaxLife, LifeBeforeHit]);
    let r_res_q20_off = imp.eval(b_res_q20.clone(), &[MaxLife, LifeBeforeHit]);
    assert_complete(&r_res_q0_off);
    assert_complete(&r_res_q20_off);
    assert!(
        r_res_q20_off.metrics[&LifeBeforeHit] > r_res_q0_off.metrics[&LifeBeforeHit],
        "standalone q=20 reservation efficiency should reserve less life even when BannerPlanted is OFF"
    );
    b_res_q20
        .scenario
        .conditions
        .insert(ConditionKey::BannerPlanted);
    let r_res_q20_on = checked(imp.eval(b_res_q20, &[MaxLife, LifeBeforeHit]));
    approx(
        r_res_q20_on.metrics[&LifeBeforeHit],
        r_res_q20_off.metrics[&LifeBeforeHit],
    );
}

#[test]
fn legacy_banner_ids_round_trip_and_keep_shared_supports() {
    let imp = imports();
    let strike = gem_xml("IceStrikePlayer", 20);
    use pobr_core::StandaloneBanner;
    // Legacy serialized `standalone_banners: ["WarBannerReservationPlayer"]` array round-trips
    //    and lifts Enduring Legacy penalty without false `duplicate_global_support` alongside
    //    another banner sharing Vitality on Enduring Legacy.
    let legacy_vit = gem_xml("EnduringLegacyReservationPlayer", 20)
        + &gem_xml("WarBannerReservationPlayer", 20)
        + &gem_xml("DreadBannerReservationPlayer", 20)
        + &gem_xml("SupportVitalityPlayer", 1);
    let mut legacy_json_val = serde_json::to_value(imp.build(&build_xml(
        90,
        "Duelist",
        &[&skill_set_xml(1, &[&strike, &legacy_vit])],
    )))
    .unwrap();
    for invalid in [
        r#"{"War":{}}"#,
        r#"{"War":{"level":0}}"#,
        r#"{"War":{"level":1},"War":{"level":2}}"#,
    ] {
        let json = format!(r#"{{"standalone_banners":{invalid}}}"#);
        assert!(serde_json::from_str::<BuildSpec>(&json).is_err());
    }
    legacy_json_val["standalone_banners"] = serde_json::json!(["WarBannerReservationPlayer"]);
    let mut legacy_b: BuildSpec = serde_json::from_value(legacy_json_val).unwrap();
    assert!(
        legacy_b
            .standalone_banners
            .get("WarBannerReservationPlayer")
            .is_some_and(StandaloneBanner::is_legacy)
    );
    assert_eq!(
        serde_json::to_value(&legacy_b).unwrap()["standalone_banners"],
        serde_json::json!(["WarBannerReservationPlayer"])
    );
    legacy_b
        .scenario
        .conditions
        .insert(ConditionKey::BannerPlanted);
    let r_legacy = checked(imp.eval(legacy_b, &[LifeRegen]));
    approx(r_legacy.buff_stats["WarBannerPlayer"]["area_mult"], 100.);
    approx(r_legacy.buff_stats["DreadBannerPlayer"]["area_mult"], 59.);
}

#[test]
fn ezomyte_standard_curses_without_radius_bonus_and_all_attacks_exerted_derives_empowered() {
    let imp = imports();
    let pack = &imp.pack;
    let weak = "ElementalWeaknessPlayer";
    let strike = gem_xml("IceStrikePlayer", 20);
    let ezomyte = gem_xml("CulturalBannerEzomytePlayer", 20) + &gem_xml(weak, 20);
    let xml = build_xml(90, "Duelist", &[&skill_set_xml(1, &[&strike, &ezomyte])]);
    let mut b = imp.build(&xml);
    b.packets.push(passive_pkt(
        "exerted_unique",
        &[
            ("all_attacks_count_as_exerted", 1.),
            ("empowered_attack_damage_+%", 50.),
        ],
    ));
    let r = eval_pack(pack, b, &[MainHandAvgHit]);
    assert_complete(&r);
    assert!(r.derived_conditions.contains(&ConditionKey::EnemyCursed));
    assert!(
        r.derived_conditions
            .contains(&ConditionKey::EmpoweredAttack)
    );

    // Heightened Curse (`SupportCurseEffectPlayer`, `allowed = [AppliesCurse, IsBlasphemy]`)
    // routes solely to the socketed curse in an Ezomyte Standard group, and fails closed without one.
    let ezomyte_curse_eff = gem_xml("CulturalBannerEzomytePlayer", 20)
        + &gem_xml(weak, 20)
        + &gem_xml("SupportCurseEffectPlayer", 1);
    let xml_eff = build_xml(
        90,
        "Duelist",
        &[&skill_set_xml(1, &[&strike, &ezomyte_curse_eff])],
    );
    let b_eff = imp.build(&xml_eff);
    assert!(
        !b_eff.active_buff_supports.contains(&(
            "CulturalBannerEzomytePlayer".into(),
            "SupportCurseEffectPlayer".into(),
        )),
        "Heightened Curse must route away from Ezomyte Standard to its socketed curse: {:?}",
        b_eff.active_buff_supports
    );
    assert!(
        b_eff
            .active_buff_supports
            .contains(&(weak.into(), "SupportCurseEffectPlayer".into(),))
    );
    assert_complete(&eval_pack(pack, b_eff, &[MainHandAvgHit]));

    let ezomyte_no_curse =
        gem_xml("CulturalBannerEzomytePlayer", 20) + &gem_xml("SupportCurseEffectPlayer", 1);
    let xml_no_curse = build_xml(
        90,
        "Duelist",
        &[&skill_set_xml(1, &[&strike, &ezomyte_no_curse])],
    );
    assert_rejected_stat(
        &eval_pack(pack, imp.build(&xml_no_curse), &[MainHandAvgHit]),
        "unmodeled_buff_support",
        "curse_effect_+%",
    );
}

#[test]
fn relevant_inputs_surface_referenced_conditions_and_vars_without_auto_enabling() {
    use {ConditionKey as C, ScenarioVar as V};
    let assert_relevant =
        |r: &pobr_core::EvalReport, has_c: &[C], no_c: &[C], has_v: &[V], no_v: &[V]| {
            for c in has_c {
                assert!(
                    r.relevant_conditions.contains(c),
                    "missing {c:?} in {:?}",
                    r.relevant_conditions
                );
            }
            for c in no_c {
                assert!(
                    !r.relevant_conditions.contains(c),
                    "unexpected {c:?} in {:?}",
                    r.relevant_conditions
                );
            }
            for v in has_v {
                assert!(
                    r.relevant_vars.contains(v),
                    "missing {v:?} in {:?}",
                    r.relevant_vars
                );
            }
            for v in no_v {
                assert!(
                    !r.relevant_vars.contains(v),
                    "unexpected {v:?} in {:?}",
                    r.relevant_vars
                );
            }
        };
    let imp = imports();
    let xml = build_xml(
        90,
        "Duelist",
        &[&skill_set_xml(
            1,
            &[
                &gem_xml("IceStrikePlayer", 20),
                &gem_xml("WarBannerReservationPlayer", 20),
            ],
        )],
    );
    let mut b = imp.build(&xml);
    b.weapons = vec![main_hand(100., 1.5, 5.)];
    let r_plain = checked(imp.eval(b.clone(), &[MainHandAvgHit]));
    assert_relevant(&r_plain, &[C::BannerPlanted], &[C::EnemyShocked], &[], &[]);
    assert!(r_plain.relevant_vars.is_empty());

    add_passives(
        &mut b,
        "conditional_passives",
        &[
            ("damage_vs_shocked_enemies_+%", 40.),
            ("surrounded_area_of_effect_+%", 25.),
            ("projectile_damage_+%_per_power_charge", 10.),
        ],
    );
    let r_off = checked(imp.eval(b.clone(), &[MainHandAvgHit]));
    assert_relevant(
        &r_off,
        &[C::BannerPlanted, C::EnemyShocked, C::WhileSurrounded],
        &[],
        &[V::PowerCharges],
        &[],
    );
    // Referenced combat assumptions stay OFF until toggled by the user.
    for c in [C::EnemyShocked, C::WhileSurrounded] {
        assert!(!r_off.derived_conditions.contains(&c));
    }
    approx(
        r_off.metrics[&MainHandAvgHit],
        r_plain.metrics[&MainHandAvgHit],
    );
    assert!(serde_json::to_string(&r_off).is_ok());

    // Enabling EnemyShocked surfaces EnemyShockEffect and activates the bonus damage.
    activate(&mut b, C::EnemyShocked);
    let r_on = checked(imp.eval(b, &[MainHandAvgHit]));
    assert_relevant(&r_on, &[], &[], &[V::EnemyShockEffect], &[]);
    assert!(r_on.metrics[&MainHandAvgHit] > r_off.metrics[&MainHandAvgHit]);

    // Verify action inputs, banner exposure range, electrocution scaling, StatRef ES thresholds,
    // exact predicate clocks, and persistent required inputs after entry.
    let banner_refract =
        gem_xml("WarBannerReservationPlayer", 20) + &gem_xml("SupportRefractionPlayerThree", 20);
    let xml2 = build_xml(
        90,
        "Duelist",
        &[&skill_set_xml(
            1,
            &[&gem_xml("EvisceratePlayer", 20), &banner_refract],
        )],
    );
    let mut b2 = imp.build(&xml2);
    add_passives(
        &mut b2,
        "extra_relevant_checks",
        &[
            ("enemies_chaos_resistance_%_while_cursed", -10.),
            ("armour_+%_if_hit_enemy_with_melee_attack_recently", 30.),
            ("movement_speed_+%_if_used_a_mark_recently", 10.),
            ("damage_+%_vs_enemies_affected_by_status_ailments", 20.),
            ("lich_mana_cost_+%_final_if_you_have_no_energy_shield", -20.),
            ("missing_life_%_gained_as_life_before_hit", 10.),
        ],
    );
    let r2_missing = imp.eval(b2.clone(), &[MainHandAvgHit]);
    assert_relevant(
        &r2_missing,
        &[
            C::BannerPlanted,
            C::EnemyInBanner,
            C::EnemyIgnited,
            C::EnemyShocked,
            C::EnemyFrozen,
            C::EnemyElectrocuted,
        ],
        &[C::EnemyCursed, C::MeleeHitRecently],
        &[
            V::SecondsSinceMeleeHit,
            V::FrenzyCharges,
            V::NormalKillsDuringSkill,
            V::MagicKillsDuringSkill,
            V::RareOrUniqueKillsDuringSkill,
            V::MissingEnergyShieldPct,
            V::MissingLifePct,
        ],
        &[V::SecondsSinceMarkActivation],
    );
    // Providing MissingLifePct clears the missing-input diagnostic while keeping MissingLifePct relevant.
    set_var(&mut b2, V::MissingLifePct, 25.);
    assert_relevant(
        &imp.eval(b2, &[MainHandAvgHit]),
        &[],
        &[],
        &[V::MissingLifePct],
        &[],
    );

    // Vile Wounds (`EnemyAffectedByAilment`) surfaces bleed inputs, and Wardbound Minions surfaces MissingWardPct.
    let mut b3 = skill("WardboundMinionsPlayer", 20);
    add_stat(
        &mut b3,
        "vile_wounds",
        "hit_damage_+%_vs_enemies_affected_by_ailments",
        33.,
    );
    assert_relevant(
        &imp.eval(b3, &[MinionDps]),
        &[
            C::EnemyBleeding,
            C::BleedAggravated,
            C::EnemyElectrocutedByYou,
        ],
        &[],
        &[V::PoisonStacksOnEnemy, V::EnemyBleedAge, V::MissingWardPct],
        &[],
    );

    // Dead DuringFlask/HasRage are omitted; StoneSkin/Archon/RunicInflux/Nightguard/PackOrder/BuffInput surface.
    let rel_stats = [
        ("skill_speed_+%_while_at_maximum_rage", 10.),
        ("damage_+%_if_used_flask_in_past_5_seconds", 15.),
        ("stone_skin_grants_stun_threshold_+%_final", 20.),
        (
            "gain_archon_elemental_after_spending_100%_of_your_maximum_mana",
            1.,
        ),
        (
            "gain_archon_elemental_when_energy_shield_recharge_starts",
            1.,
        ),
        ("has_alternating_damage_taken_+%_final", 1.),
        ("keystone_darkness", 1.),
    ];
    let rel_b = BuildSpec {
        active_buffs: ["DemonFormPlayer", "WindDancerPlayer", "WolfPackPlayer"]
            .map(level_20)
            .into(),
        packets: vec![
            passive_pkt("rel", &rel_stats),
            item_pkt(
                "packleader",
                SlotKind::Armour,
                &[("you_have_packleader_buff", 1., false)],
            ),
        ],
        ..Default::default()
    };
    assert_relevant(
        &imp.eval(rel_b, &[MaxLife]),
        &[C::PackCommanded],
        &[C::DuringFlask, C::HasRage],
        &[
            V::Rage,
            V::SecondsSinceLifeFlaskUse,
            V::SecondsSinceManaFlaskUse,
            V::MountainTeachings,
            V::SecondsSinceMountainTeaching,
            V::SecondsSinceSpendingMaxMana,
            V::SecondsSinceEsRechargeStart,
            V::SecondsSinceArchonLost,
            V::SecondsSinceRunicInflux,
            V::ReservedNightguard,
            V::MeleeAttacksUsedRecently,
            V::PriorMeleeAttacks,
            V::DemonFlameStacks,
            V::WindDancerStacks,
        ],
        &[],
    );

    // SprintedRecently and EnemyOnIgnitedGround surface both direct toggles and derived clocks.
    let sprint_ground = BuildSpec {
        packets: vec![passive_pkt(
            "sprint_ground",
            &[
                ("skill_area_of_effect_+%_final_if_sprinted_recently", 25.),
                ("enemies_in_ignited_ground_take_+%_cold_damage", 20.),
            ],
        )],
        ..Default::default()
    };
    assert_relevant(
        &eval_build(sprint_ground, &[MaxLife]),
        &[C::SprintedRecently, C::Sprinting, C::EnemyOnIgnitedGround],
        &[],
        &[
            V::SecondsSinceLongSprint,
            V::SecondsSinceIgnitedGroundDropped,
        ],
        &[],
    );

    // UI_DERIVED_CONDS includes CritRecently and KilledRecently.
    let mut derived_b = BuildSpec::default();
    set_var(&mut derived_b, V::SecondsSinceCrit, 1.);
    set_var(&mut derived_b, V::SecondsSinceKill, 2.);
    let r_der = eval_build(derived_b, &[MaxLife]);
    for c in [C::CritRecently, C::KilledRecently] {
        assert!(r_der.derived_conditions.contains(&c));
    }
}

#[test]
fn cursed_ground_occupies_one_curse_only_while_the_enemy_is_inside() {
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
        let r = checked(pack_eval(b.clone(), &[CombinedDps, SlowPotency]));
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
    set_var(&mut b, ScenarioVar::CursesOnEnemy, 1.);
    check(&b, 1.1, None); // An ally's curse counts, but cannot apply our debuffs.
    b.active_buffs.push(level_20("TemporalChainsPlayer"));
    check(&b, 1.1 * 1.2, Some(18.));
    b.scenario.conditions.clear();
    check(&b, 1.59 * 1.1 * 1.2, Some(18.));
    add_stat(&mut b, "second", "number_of_additional_curses_allowed", 1.);
    check(&b, 1.59 * 1.2 * 1.2, Some(18.));
}

#[test]
fn secondary_hits_use_their_own_conversion_damage_and_ailment_sources() {
    let (ice, storm, frost) = (
        "HeraldOfIcePlayer",
        "HeraldOfThunderPlayer",
        "ArcticArmourPlayer",
    );
    let mut b = BuildSpec {
        active_buff_qualities: [storm, frost].map(level_20).into(),
        ..lightning_bolt([ice, storm, frost, "WitheringPresencePlayer"])
    };
    common::equip_bow(&mut b);
    b.scenario.enemy_resists[2] = 20.;
    b.scenario.enemy_evasion = Some(1_000_000.);
    let run = |b| pack_eval(b, &[MainHandAvgHit, FreezeBuildup, FreezeDuration]);
    let first = run(b.clone());
    let mut counter = b.clone();
    counter.scenario.apply_crit_average = true;
    counter.scenario.enemy_resists[1] = 60.;
    let base = checked(run(counter.clone()));
    for link in [
        "SupportPinpointCriticalPlayer",
        "SupportIncreasedCriticalDamagePlayer",
        "SupportAddedFireDamagePlayer",
        "SupportFirePenetrationPlayerTwo",
    ] {
        link_buff(&mut counter, frost, link);
    }
    let boosted = checked(run(counter));
    assert_eq!(boosted.metrics, base.metrics);
    assert_eq!(boosted.buff_stats[ice], base.buff_stats[ice]);
    // Cold is halved then resisted. Only the extra fire ignores resistance.
    let crit = 1. + 0.11 * 1.6 * 0.8 * 1.75 * 0.7;
    approx(
        boosted.buff_stats[frost]["main_hand_avg_hit"],
        205. * (0.5 * 0.8 + 0.25) * crit,
    );
    b.active_buff_supports = buff_links(&[
        (ice, "SupportAddedChaosDamagePlayer"),
        (ice, "SupportEmbitterPlayer"),
        (ice, "SupportFreezePlayer"),
        (storm, "SupportAddedColdDamagePlayer"),
        (storm, "SupportElectrocutePlayer"),
        (storm, "SupportVoranasSiege"),
        (frost, "SupportAddedColdDamagePlayer"),
        (frost, "SupportLastingFrostPlayer"),
    ]);
    let r = checked(run(b.clone()));
    assert_eq!(r.metrics, first.metrics);
    let mult = "supported_elemental_hit_mult";
    let hit = "main_hand_avg_hit";
    approx(r.buff_stats[storm][mult], 50.);
    let isolated = checked(run(with_condition(&b, ConditionKey::EnemyIsolated, true)));
    let row = &isolated.buff_stats[storm];
    approx(row[mult], 62.5);
    approx(row[hit], r.buff_stats[storm][hit] * 1.25);
    assert_eq!(isolated.buff_stats[ice], r.buff_stats[ice]);
    assert_eq!(isolated.metrics, r.metrics);
    link_main_support(&mut b, "SupportAddedFireDamagePlayer");
    let main = checked(run(b));
    assert_ne!(main.metrics, r.metrics);
    assert_eq!(main.buff_stats, r.buff_stats);
    approx(r.metrics[&FreezeBuildup], 100.);
    approx(first.buff_stats[ice][hit], 7.5 * 2.86 * 0.8);
    assert_buff_stats(
        &r,
        &[
            (ice, hit, 7.5 * 2.86 * 1.2 * 0.8),
            (storm, hit, 7.5 * 1.22 * (0.5 + 0.25 * 0.8)),
            (frost, hit, 205. * 1.25 * 0.8),
            (frost, "freeze_buildup_hit", 205. * 1.25 * 0.8 * 3.),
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
    let (frenzy, drain) = ("CombatFrenzyPlayer", "ChargeRegulationPlayer");
    let barrier = "MagmaBarrierPlayer";
    let charge_mods = [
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
    ];
    let mut b = BuildSpec {
        active_buffs: [frenzy, drain, barrier].map(level_20).into(),
        active_buff_qualities: [frenzy, drain].map(level_20).into(),
        active_buff_supports: buff_links(&[(frenzy, "SupportChargeProfusionPlayerTwo")]),
        ..passive_build("charges", &charge_mods)
    };
    set_var(&mut b, ScenarioVar::PowerCharges, 3.);
    let eval = |b| pack_eval(b, &[ChargeGenChance, SkillDuration]);
    let r = checked(eval(b.clone()));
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
            (barrier, "endurance_charges_per_trigger", 1.05),
            (drain, "charge_drain_seconds", 12.4),
            (drain, "expected_charge_drain", 0.9),
        ],
    );
    b.allocated_passives.push(33979);
    for ally in [0., 1.] {
        let r = checked(eval(b.clone()));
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
    let cycle = checked(eval(b));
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
            (barrier, "ally_frenzy_charges_per_trigger", 1.05),
            (drain, "expected_charge_drain", 0.9),
        ],
    );
}

#[test]
fn only_our_active_curse_prevents_enemy_shield_recharge() {
    let mut b = physical(100.);
    b.allocated_passives.push(59214);
    activate(&mut b, ConditionKey::EnemyCursed);
    let run = |b| pack_eval(b, &[EsRechargeRateMult, CombinedDps]);
    let other = checked(run(b.clone()));
    assert!(!other.skill_use.contains_key("enemy_es_recharge_mult"));
    b.active_buffs.push(level_20("TemporalChainsPlayer"));
    let ours = checked(run(b));
    approx(ours.skill_use["enemy_es_recharge_mult"], 0.);
    assert_eq!(ours.metrics, other.metrics);
}

#[test]
fn granted_skills_and_persistent_supports_keep_their_own_conditions() {
    let pack = load_pack();
    let ghost = "GhostDancePlayer";
    let reservation = "BlinkReservationPlayer";
    let plague = "HeraldOfPlaguePlayer";
    let plain = checked(pack_eval(
        BuildSpec {
            active_buffs: [reservation, plague].map(level_20).into(),
            ..Default::default()
        },
        &[],
    ));
    assert_buff_stats(
        &plain,
        &[
            ("BlinkPlayer", "interval_seconds", 3.5),
            (plague, "poison_spread_base_radius_m", 1.8),
            (plague, "poison_spread_targets", 5.),
            (plague, "poison_spread_hinder_pct", 29.),
        ],
    );
    let dancer = "WindDancerPlayer";
    let banner = "WarBannerPlayer";
    let presence_mods = [
        ("presence_area_+%", 20.),
        ("unique_double_presence_radius", 1.),
        ("self_elemental_status_duration_-%", 20.),
        ("base_avoid_chill_%", 35.),
        ("chill_effectiveness_on_self_+%", -25.),
    ];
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
        ..passive_build("presence", &presence_mods)
    };
    activate(&mut b, ConditionKey::BannerPlanted);
    set_var(&mut b, ScenarioVar::WindDancerStacks, 2.);
    let mut linked = b.clone();
    link_buff(&mut linked, dancer, "SupportKnockbackPlayer");
    let knockback = checked(eval_pack(&pack, linked, &[KnockbackChance]));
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
    let r = checked(session.eval(metrics));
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
    let pack = load_pack();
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
    let base = checked(eval(&[]));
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
fn mark_activation_is_a_timed_event_separate_from_casting_and_target_state() {
    use ScenarioVar::{
        SecondsSinceFreezingMarkActivated as Freeze, SecondsSinceMarkActivation as Any,
    };
    let ice = "FreezingMarkPlayer";
    let mut b = physical(100.);
    b.active_buffs.push(level_20(ice));
    add_passives(
        &mut b,
        "marks",
        &[
            ("gain_onslaught_for_x_seconds_when_your_marks_activate", 4.),
            ("physical_damage_+%_if_mark_activated_recently", 20.),
            ("movement_speed_+%_if_used_a_mark_recently", 4.),
        ],
    );
    let run = |b| pack_eval(b, &[MainHandAvgHit, CombinedAps, MovementSpeed]);
    let xml = r#"<PathOfBuilding2><Build level="80" className="Witch"/><Config>
        <Input name="conditionCastMarkRecently" boolean="true"/></Config></PathOfBuilding2>"#;
    let (_, imported) = imports().round_trip(&encode_pob_xml(xml));
    let mut cast = b.clone();
    cast.scenario = imported.build.scenario;
    activate(&mut cast, ConditionKey::EnemyFrozen);
    let cast = checked(run(cast));
    assert!(
        cast.relevant_conditions
            .contains(&ConditionKey::UsedMarkRecently)
    );
    approx(cast.metrics[&MovementSpeed], 104.);
    approx(cast.metrics[&MainHandAvgHit], 100.);
    let mut generic = b.clone();
    set_var(&mut generic, Any, 0.);
    let r = checked(run(generic));
    approx(r.metrics[&CombinedAps], 1.2);
    approx(r.metrics[&MainHandAvgHit], 120.);
    set_var(&mut b, Any, 12.);
    for (age, hit, aps, left) in [
        (0., 150., 1.2, 10.),
        (4., 130., 1., 6.),
        (10., 100., 1., 0.),
    ] {
        set_var(&mut b, Freeze, age);
        let r = checked(run(b.clone()));
        assert_eq!(r.scenario_sources[&Any], pobr_core::ScenarioSource::Derived);
        approx(r.metrics[&CombinedAps], aps);
        approx(r.metrics[&MainHandAvgHit], hit);
        approx(r.buff_stats[ice]["mark_buff_remaining_seconds"], left);
    }
    let mut extended = b.clone();
    add_stat(&mut extended, "duration", "skill_effect_duration_+%", 4.);
    link_buff(&mut extended, ice, "ProlongedDurationSupportPlayerTwo");
    for (age, hit) in [(14.039999, 130.), (14.04, 100.)] {
        set_var(&mut extended, Freeze, age);
        let r = checked(run(extended.clone()));
        approx(r.buff_stats[ice]["mark_buff_seconds"], 14.04);
        approx(r.metrics[&MainHandAvgHit], hit);
    }
    set_var(&mut b, Freeze, -1.);
    let r = run(b.clone());
    assert_reason(&r, "invalid_event_input");
    approx(r.metrics[&MainHandAvgHit], 100.);
    set_var(&mut b, Freeze, 0.);
    b.active_buffs.clear();
    let orphan = run(b);
    assert_reason(&orphan, "missing_mark_source");
    approx(orphan.metrics[&CombinedAps], 1.);
}

#[test]
fn purple_flame_batches_start_after_delivery_and_ignore_unrelated_later_pickups() {
    use ScenarioVar::{
        PurpleFlames, SecondsSincePurpleFlamePickup as Age, SecondsSinceRemnantPickup as Recent,
    };
    let id = "IntoTheBreachPlayer";
    let mut b = physical(100.);
    let run = |b| pack_eval(b, &[MainHandAvgHit]);
    set_var(&mut b, PurpleFlames, 2.);
    assert_reason(&run(b.clone()), "missing_buff_source");
    b.active_buffs.push(level_20(id));
    link_buff(&mut b, id, "SupportInterludePlayerTwo");
    let missing = run(b.clone());
    assert_reason(
        &missing,
        "missing_scenario_input:seconds_since_purple_flame_pickup",
    );
    approx(missing.metrics[&MainHandAvgHit], 100.);
    for (age, count, left) in [(4.99, 0., 0.), (5., 2., 8.), (12., 2., 1.), (13., 0., 0.)] {
        set_var(&mut b, Age, age);
        let r = checked(run(b.clone()));
        // 7% per stack with 50% from the skill and 40% from Interlude II.
        approx(r.metrics[&MainHandAvgHit], 100. + 13. * count);
        assert_buff_stats(
            &r,
            &[
                (id, "purple_flame_stacks", count),
                (id, "purple_flame_delay_seconds", 5.),
                (id, "purple_flame_per_stack_pct", 13.),
                (id, "purple_flame_remaining_seconds", left),
            ],
        );
        assert_eq!(
            r.scenario_sources[&Recent],
            pobr_core::ScenarioSource::Derived
        );
    }
    set_var(&mut b, Recent, 5.);
    approx(checked(run(b.clone())).metrics[&MainHandAvgHit], 100.);
    set_var(&mut b, Age, 5.);
    let mut unknown = b.clone();
    unknown.scenario.vars.remove(&PurpleFlames);
    assert_reason(&run(unknown), "missing_scenario_input:purple_flames");
    let mut mixed = b.clone();
    mixed.scenario.vars.remove(&Recent);
    mixed.active_buffs.push(level_20("ManaRemnantsPlayer"));
    link_buff(
        &mut mixed,
        "ManaRemnantsPlayer",
        "SupportInterludePlayerTwo",
    );
    let mixed = checked(pack_eval(mixed, &[MainHandAvgHit, ManaRemnantGain]));
    approx(mixed.metrics[&MainHandAvgHit], 126.);
    approx(mixed.metrics[&ManaRemnantGain], 0.);
    for count in [-1., 1.5] {
        set_var(&mut b, PurpleFlames, count);
        let bad = run(b.clone());
        assert_reason(&bad, "invalid_event_input");
        approx(bad.metrics[&MainHandAvgHit], 100.);
    }
    // An invalid general pickup age must neither inflate wait time nor poison a valid purple pickup.
    let mut bad_recent = b.clone();
    set_var(&mut bad_recent, PurpleFlames, 2.);
    set_var(&mut bad_recent, Recent, -5.);
    set_var(&mut bad_recent, Age, 5.);
    let bad_recent = run(bad_recent);
    assert_reason(&bad_recent, "invalid_event_input");
    approx(bad_recent.buff_stats[id]["remnant_wait_seconds"], 5.);
    approx(bad_recent.metrics[&MainHandAvgHit], 126.);
    let mut bad_age = b.clone();
    bad_age.scenario.vars.remove(&Recent);
    set_var(&mut bad_age, PurpleFlames, 2.);
    set_var(&mut bad_age, Age, -2.);
    let bad_age = run(bad_age);
    assert_reason(&bad_age, "invalid_event_input");
    approx(bad_age.buff_stats[id]["remnant_wait_seconds"], 5.);
    approx(bad_age.metrics[&MainHandAvgHit], 100.);
    set_var(&mut b, PurpleFlames, 10.);
    link_buff(&mut b, id, "SupportSelflessRemnantsPlayer");
    let shared = run(b);
    approx(shared.metrics[&MainHandAvgHit], 100.);
    approx(shared.buff_stats[id]["purple_flame_stacks"], 0.);
    assert!(!shared.buff_stats[id].contains_key("purple_flame_delay_seconds"));
}

#[test]
fn conflux_scales_only_final_elemental_damage_including_mark_gains() {
    use ScenarioVar::{ConfluxElement as Choice, PurpleFlames, SecondsSinceFreezingMarkActivated};
    let id = "ElementalConfluxPlayer";
    let mut b = physical(100.);
    let run = |b| pack_eval(b, &[MainHandAvgHit]);
    set_var(&mut b, Choice, 3.);
    assert_reason(&run(b.clone()), "missing_buff_source");
    b.active_buffs = [id, "FreezingMarkPlayer", "IntoTheBreachPlayer"]
        .map(level_20)
        .into();
    b.active_buff_qualities.push(level_20(id));
    set_var(&mut b, SecondsSinceFreezingMarkActivated, 0.);
    set_var(&mut b, PurpleFlames, 1.);
    // At 20 quality the selected element gets 69% more. Physical and Chaos stay unchanged.
    for (choice, expected) in [(1., 146.9), (2., 140.), (3., 160.7), (4., 140.)] {
        set_var(&mut b, Choice, choice);
        let r = checked(run(b.clone()));
        assert!(r.relevant_vars.contains(&Choice));
        approx(r.buff_stats[id]["conflux_more_pct"], 69.);
        approx(r.metrics[&MainHandAvgHit], expected);
    }
}

#[test]
fn marks_separate_the_target_debuff_from_the_activation_buff() {
    use ScenarioVar::{
        SecondsSinceFreezingMarkActivated as Freeze, SecondsSinceVoltaicMarkActivated as Shock,
    };
    let (ice, volt) = ("FreezingMarkPlayer", "VoltaicMarkPlayer");
    let run = |b| pack_eval(b, &[MainHandAvgHit, ArmourBreakAmount]);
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
    let r = run(b.clone());
    assert_eq!(
        r.scenario_sources[&Freeze],
        pobr_core::ScenarioSource::Explicit
    );
    assert_eq!(
        r.scenario_sources[&Shock],
        pobr_core::ScenarioSource::Assumed
    );
    set_var(&mut b, Shock, 0.);
    for (age, hit) in [(0., 160.), (10., 130.), (13.5, 100.)] {
        set_var(&mut b, Freeze, age);
        set_var(&mut b, Shock, age);
        let r = checked(run(b.clone()));
        approx(r.metrics[&MainHandAvgHit], hit);
        approx(r.metrics[&ArmourBreakAmount], 100.);
        assert!(!r.skill_use.contains_key("unresisted_life_leech"));
    }
    b.scenario.active_mark = Some(ice.into());
    set_var(&mut b, Freeze, 0.);
    approx(run(b.clone()).metrics[&MainHandAvgHit], 100.);
    link_buff(&mut b, ice, "SupportEternalMarkPlayer");
    let r = checked(run(b));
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
    let data = imports();
    let wolf = "WolfPouncePlayer";
    let project = |other: &str| {
        let group = supported_gems(wolf, Some(20), "SupportEternalMarkPlayer") + other;
        let skills = skill_set_xml(1, &[SPARK_GEM, &group]);
        data.build(&build_xml(80, "Druid", &[&skills]))
    };
    let b = project("");
    assert_eq!(b.active_buffs, [level_20(wolf)]);
    assert_eq!(
        project(&gem_xml("FreezingMarkPlayer", 20)).active_buffs,
        [level_20("FreezingMarkPlayer")]
    );
    let run = |b| data.eval(b, &[MainHandAvgHit]);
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
        let r = checked(run(shot.clone()));
        approx(r.metrics[&MainHandAvgHit], hit);
    }
}

#[test]
fn tattooed_runes_follow_the_active_set_and_the_passive() {
    let data = imports();
    let items = r#"<Items activeItemSet="2">
        <ItemSet id="1"><RuneSlot slotName="Helmet Rune #1" runeName="Perfect Body Rune"/></ItemSet>
        <ItemSet id="2">
          <RuneSlot slotName="Body Armour Rune #1" runeName="Greater Robust Rune"/>
          <RuneSlot slotName="Body Armour Rune #2" runeName="Greater Robust Rune"/>
          <RuneSlot slotName="Gloves Rune #1" runeName="None"/>
          <RuneSlot slotName="Helmet Rune #1" runeName="Perfect Storm Rune"/>
        </ItemSet></Items>"#;
    let xml = build_xml(80, "Monk", &[EMPTY_TREE, items, NO_PENALTY]);
    let (mut b, restored) = data.round_trip(&encode_pob_xml(&xml));
    assert_eq!(b.rune_slots, restored.build.rune_slots);
    add_stat(
        &mut b,
        "runes",
        "resist_all_elements_%_per_socketed_rune",
        1.,
    );
    let metrics = &[MaxLife, LightningRes];
    let mut s = data.session(b);
    let base = complete_metrics(s.eval(metrics));
    s.apply_patch(&BuildPatch::AllocatePassive { graph_id: 39552 });
    let active = complete_metrics(s.eval(metrics));
    approx(active[&MaxLife] - base[&MaxLife], 48.);
    approx(active[&LightningRes] - base[&LightningRes], 25.);
    s.apply_patch(&BuildPatch::DeallocatePassive { graph_id: 39552 });
    assert_eq!(s.eval(metrics).metrics, base);
    let mut invalid = restored.build;
    invalid.allocated_passives.push(39552);
    for (slot, name) in [
        ("Helmet Rune #1", "Perfect Storm Rune"),
        ("Gloves Rune #1", "Soul Core of Atmohua"),
        ("Boots Rune #1", "Legacy of Briarpatch"),
        ("Body Armour Rune #3", "Perfect Body Rune"),
    ] {
        invalid.rune_slots.push((slot.into(), name.into()));
    }
    let r = data.eval(invalid, metrics);
    assert_eq!(r.coverage_gate.unsupported.len(), 4);
    assert_reason(&r, "unknown_socket_grants");
    approx(r.metrics[&LightningRes], 0.);
    approx(r.metrics[&MaxLife] - base[&MaxLife], 48.);
}

#[test]
fn elemental_resistance_modifiers_count_items_not_lines_or_unrelated_tags() {
    let imp = imports();
    for (element, pair, source, first, second) in [
        ("Fire", "Cold and Lightning", FireRes, ColdRes, LightningRes),
        ("Cold", "Fire and Lightning", ColdRes, FireRes, LightningRes),
        ("Lightning", "Fire and Cold", LightningRes, FireRes, ColdRes),
    ] {
        let ring = item_roll(
            "UNIQUE",
            &["Test", "Iron Ring"],
            &[&format!(
                "+10% to {pair} Resistances per Equipped Item with a {element} Resistance Modifier"
            )],
        );
        let roll = format!("+8% to {element} Resistance");
        let gloves = item_roll("RARE", &["Test", "Gold Gloves"], &[&roll, &roll]);
        let helm = item_roll(
            "RARE",
            &["Test", "Iron Crown"],
            &[
                &format!("{{tags:{}}}+5 to Strength", element.to_lowercase()),
                "{tags:resistance}+5 to Dexterity",
            ],
        );
        let blank = imp.gear(&[("Gloves", &gloves), ("Helmet", &helm)]);
        let gear = imp.gear(&[("Ring 1", &ring), ("Gloves", &gloves), ("Helmet", &helm)]);
        let metrics = &[source, first, second];
        let before = checked(imp.eval(blank, metrics));
        let after = checked(imp.eval(gear, metrics));
        approx(after.metrics[&source], before.metrics[&source]);
        for key in [first, second] {
            approx(after.metrics[&key], before.metrics[&key] + 10.);
        }
        // A standalone rare Chaos roll has no elemental companion stat; a unique max-res roll
        // can belong to an all-elemental unique modifier and must stay fail-closed.
        let standalone_chaos = item_roll(
            "RARE",
            &["Test", "Iron Crown"],
            &["+8% to Chaos Resistance"],
        );
        let resolved_chaos = checked(imp.eval(
            imp.gear(&[("Ring 1", &ring), ("Helmet", &standalone_chaos)]),
            metrics,
        ));
        approx(resolved_chaos.metrics[&first], before.metrics[&first]);

        let other_elem = if element == "Fire" { "Cold" } else { "Fire" };
        let uncertain = item_roll(
            "UNIQUE",
            &["Test", "Iron Crown"],
            &[&format!("+2% to maximum {other_elem} Resistance")],
        );
        let ambiguous = imp.gear(&[("Ring 1", &ring), ("Helmet", &uncertain)]);
        let result = imp.eval(ambiguous, metrics);
        assert_reason(&result, "ambiguous_affinity_tags");
        approx(result.metrics[&first], before.metrics[&first]);
    }
}

#[test]
fn filled_socket_modifiers_use_only_their_own_verified_item() {
    let imp = imports();
    let chest = "Rarity: UNIQUE\nTest\nSacrificial Regalia\nArmour: 100\nEvasion: 100\nEnergy Shield: 100\nSockets: S S S S\nRune: Perfect Body Rune\nRune: Rabbit Idol\nRune: Atziri's Soul Core of Vitality\nImplicits: 0";
    let gloves = "Rarity: RARE\nTest\nGold Gloves\nRune: Perfect Body Rune\nImplicits: 0";
    let gear = |body: &str| imp.gear(&[("Body Armour", body), ("Gloves", gloves)]);
    let rolls = "+12 to maximum Life per Socket filled\n+5 to Spirit per Socket filled\n+4% to all Elemental Resistances per Socket filled\n+2% to Chaos Resistance per Socket filled\n10% increased Global Armour, Evasion and Energy Shield per Socket filled";
    let build = gear(&format!("{chest}\n{rolls}"));
    let keys = [MaxLife, Spirit, FireRes, ChaosRes, Armour, Evasion, MaxEs];
    let base = checked(imp.eval(gear(chest), &keys));
    let r = checked(imp.eval(build.clone(), &keys));
    for (key, delta) in [
        (MaxLife, 36.),
        (Spirit, 15.),
        (FireRes, 12.),
        (ChaosRes, 6.),
    ] {
        approx(r.metrics[&key] - base.metrics[&key], delta);
    }
    let mut reference = gear(chest);
    add_stat(
        &mut reference,
        "global",
        "global_armour_evasion_energy_shield_+%",
        30.,
    );
    let expected = checked(imp.eval(reference, &keys));
    for key in [Armour, Evasion, MaxEs] {
        approx(r.metrics[&key], expected.metrics[&key]);
    }
    // Idolatry counts two equipment runes and a Soul Core, but not the Rabbit Idol.
    let mut idolatry = gear(chest);
    idolatry.allocated_passives.push(56489);
    let resist = checked(imp.eval(idolatry, &[FireRes, ChaosRes]));
    approx(resist.metrics[&FireRes], base.metrics[&FireRes] - 12.);
    approx(resist.metrics[&ChaosRes], base.metrics[&ChaosRes]);
    let mut invalid = build;
    for p in &mut invalid.packets {
        if let Some(aug) = &mut p.provenance.augments {
            aug.names.push("Unknown Augment".into());
        }
    }
    let r = imp.eval(invalid, &keys);
    assert_reason(&r, "unknown_socket_grants");
    approx(r.metrics[&MaxLife], base.metrics[&MaxLife]);
}

#[test]
fn socket_grants_are_scaled_once_and_only_with_a_verified_origin() {
    let data = imports();
    // A non-socketable slot must not consume a forged control as a verified empty socket.
    let flask = format!("{LIFE_FLASK}\n60% increased effect of Socketed Augment Items");
    let invalid = data.gear(&[("Flask 1", &flask)]);
    assert_rejected_stat(
        &data.eval(invalid, &[MaxLife]),
        "unmapped_stat_id",
        "local_socketed_items_effect_+%",
    );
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
        data.build(&xml)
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
        let r = data.eval(b, &[]);
        assert_eq!(
            r.complete, supported,
            "{line} {:?}",
            r.coverage_gate.unsupported
        );
    }
    let mut session = data.session(item("Perfect Body Rune", "{rune}+144"));
    let metrics = &[MaxLife, MaxMana];
    let base = session.eval(metrics);
    session.apply_patch(&BuildPatch::AllocatePassive { graph_id: 42253 });
    let enabled = checked(session.eval(metrics));
    for id in metrics {
        approx(enabled.metrics[id] - base.metrics[id], 32.);
    }
    session.apply_patch(&BuildPatch::DeallocatePassive { graph_id: 42253 });
    assert_eq!(session.eval(metrics).metrics, base.metrics);
}

#[test]
fn review_regressions_import_reservation_coverage_mana_and_meta() {
    let data = imports();
    let pack = &data.pack;

    // Chinese grantedSkills before Implicits exports & re-imports with zero import_unsupported.
    let cn_lp = common::locale(pobr_core::LocaleCode::ZhCn);
    let cn_dec = ClipboardDecoder::from_pack_with_locales(pack, &[cn_lp]).unwrap();
    let cn_unique = "Rarity: UNIQUE\n溃灭之阵\n层叠锁甲\nBase Type Id: Metadata/Items/Armours/BodyArmours/FourBodyStrDex9\n获得技能: 等级 20 不灭传承\nImplicits: 0\n+60 精魂";
    let cn_code = encode_pob_xml(&build_xml(
        90,
        "Duelist",
        &[EMPTY_TREE, &gear_xml(&[("Body Armour", cn_unique)])],
    ));
    let cn_imp = import_build_code(&cn_code, Some(pack), Some(&cn_dec)).unwrap();
    assert!(
        cn_imp.build.import_unsupported.is_empty(),
        "{:?}",
        cn_imp.build.import_unsupported
    );
    let doc = pobr_core::BuildDocument {
        build: cn_imp.build.clone(),
        meta: cn_imp.meta.clone().unwrap(),
    };
    let exported = pobr_core::export_build_code(doc, pack, Some(cn_lp), &cn_dec).unwrap();
    let reimp = import_build_code(&exported, Some(pack), Some(&cn_dec)).unwrap();
    assert!(
        reimp.build.import_unsupported.is_empty(),
        "{:?}",
        reimp.build.import_unsupported
    );

    // EnduringLegacyReservationPlayer must NOT meta-link non-Buff MountedChargePlayer.
    let group =
        gem_xml("EnduringLegacyReservationPlayer", 20) + &gem_xml("MountedChargePlayer", 20);
    let mut mounted = data.build(&build_xml(90, "Duelist", &[&skill_set_xml(1, &[&group])]));
    assert!(!mounted.meta_links.contains_key("MountedChargePlayer"));
    mounted.active_buffs.push(level_20("MountedChargePlayer"));
    mounted.meta_links.insert(
        "MountedChargePlayer".into(),
        level_20("EnduringLegacyReservationPlayer"),
    );
    assert_reason(&data.eval(mounted, &[MaxLife]), "invalid_meta_link");

    // life_reservation rejects support-as-owner, duplicates, invalid meta links, and RPN mismatches.
    let bad_groups: &[(&str, &[&str])] = &[
        ("SummonSkeletalWarriorsPlayer", &[COMMUNION]),
        (
            "GhostDancePlayer",
            &[COMMUNION, "SupportBrutalityPlayerThree"],
        ),
        ("GhostDancePlayer", &[COMMUNION, COMMUNION]),
        (COMMUNION, &["GhostDancePlayer"]),
        (
            "EnduringLegacyReservationPlayer",
            &[COMMUNION, "MountedChargePlayer"],
        ),
        ("MetaCastOnCritPlayer", &[COMMUNION, "GhostDancePlayer"]),
    ];
    for &(owner, links) in bad_groups {
        let mut b = BuildSpec {
            base_life: 1000.,
            life_reserved_groups: vec![(
                owner.into(),
                20,
                links.iter().map(|&s| s.into()).collect(),
            )],
            ..Default::default()
        };
        if owner == "GhostDancePlayer" {
            b.active_buffs.push(level_20("GhostDancePlayer"));
        }
        let r = data.eval(b, &[LifeBeforeHit]);
        assert_reason(&r, "invalid_life_reservation_group");
        approx(r.metrics[&LifeBeforeHit], 1000.);
    }
    let blas = BuildSpec {
        base_life: 1000.,
        active_buffs: vec![level_20("DespairPlayer")],
        meta_links: [("DespairPlayer".into(), level_20("BlasphemyPlayer"))].into(),
        life_reserved_groups: vec![(
            "BlasphemyPlayer".into(),
            20,
            vec![COMMUNION.into(), "DespairPlayer".into()],
        )],
        ..Default::default()
    };
    assert!(checked(data.eval(blas, &[LifeBeforeHit])).metrics[&LifeBeforeHit] < 1000.);

    // Atziri's Communion converts a trigger meta host's Spirit reservation even with socketed spells.
    let coc_group = [
        gem_xml("MetaCastOnCritPlayer", 20),
        gem_xml("CometPlayer", 20),
        gem_xml(COMMUNION, 20),
    ]
    .join("\n");
    let arc_group = gem_xml("ArcPlayer", 20);
    let coc_xml = build_xml(
        90,
        "Shadow",
        &[EMPTY_TREE, &skill_set_xml(1, &[&arc_group, &coc_group])],
    );
    let mut coc = data.code(&encode_pob_xml(&coc_xml)).build;
    coc.base_life = 1000.;
    let coc_r = checked(data.eval(coc, &[MaxLife, LifeBeforeHit]));
    assert!(
        coc_r.metrics[&LifeBeforeHit] < coc_r.metrics[&MaxLife],
        "expected Cast on Critical + Comet + Atziri's Communion to reserve life: {:?}",
        coc_r.metrics
    );

    // Coverage-gate fail-closed on BuffEffect(CURSE|AURA) and unexecuted TargetSel::Minion keys.
    for stat in [
        "curse_effect_+%_while_moving",
        "minion_base_damaging_ailment_effect_+%",
        "base_minion_duration_+%",
        "feeding_frenzy_minion_damage_taken_+%_final",
    ] {
        let b = BuildSpec {
            active_buffs: vec![level_20("DespairPlayer")],
            ..passive_build("leak", &[(stat, 25.)])
        };
        assert_rejected_stat(&data.eval(b, &[MaxLife]), "unexecuted_mod_key", stat);
    }

    // FullManaOnLowMana triggers HighMana; OnLowMana/HighMana stay false at max_mana == 0.
    let mut fm = BuildSpec {
        base_mana: 1000.,
        active_buffs: vec![level_20("PyromanticPactPlayer")],
        packets: vec![passive_pkt(
            "fm",
            &[("you_count_as_full_mana_while_on_low_mana", 1.)],
        )],
        ..skill("CometPlayer", 20)
    };
    set_var(&mut fm, ScenarioVar::MissingManaPct, 70.);
    let r_fm = checked(data.eval(fm, &[MainHandAvgHit]));
    approx(r_fm.skill_use["mana_cost"], 295.);
    approx(r_fm.metrics[&MainHandAvgHit], 984. * 1.24);

    let mut zero_mana = BuildSpec {
        base_mana: 0.,
        weapons: vec![main_hand(100., 1., 0.)],
        ..passive_build(
            "low_mana_test",
            &[
                ("keystone_blood_magic", 1.),
                ("you_count_as_full_mana_while_on_low_mana", 1.),
                ("hand_wraps_attack_damage_+%_final_on_low_mana", 50.),
            ],
        )
    };
    activate(&mut zero_mana, ConditionKey::OnLowMana);
    assert_values(zero_mana, [(MaxMana, 0.), (MainHandAvgHit, 100.)]);

    // Sceptre spirit_packet before augments/corruption, packless spirit preservation, and Ring 3 gating.
    let sceptre_raw = "Rarity: RARE\nSpirit Sceptre\nOmen Sceptre\nSpirit: 160\nRune: Rabbit Idol\nImplicits: 0\n60% increased Spirit\nCorrupted";
    let ring3_raw = "Rarity: NORMAL\nGold Ring\nImplicits: 0\nCorrupted";
    let code_14 = encode_pob_xml(&build_xml(
        90,
        "Shadow",
        &[
            EMPTY_TREE,
            &gear_xml(&[("Weapon 1", sceptre_raw), ("Ring 3", ring3_raw)]),
        ],
    ));
    let imp_14 = data.code(&code_14);
    assert!(
        !imp_14
            .build
            .scenario
            .vars
            .contains_key(&ScenarioVar::CorruptedItems)
    );
    assert!(
        imp_14.build.packets.iter().any(|p| {
            p.instance_id.0 == "import_item_2_corrupted"
                && p.provenance.ring == Some(3)
                && p.provenance.counts_corrupted_item
        }),
        "roll-less corrupted Ring 3 must use the imported item source ID: {:?}",
        imp_14
            .build
            .packets
            .iter()
            .map(|p| &p.instance_id.0)
            .collect::<Vec<_>>()
    );
    assert!(
        imp_14
            .build
            .packets
            .iter()
            .any(|p| p.provenance.augments.is_some() && p.provenance.counts_corrupted_item)
    );
    let mut b14 = imp_14.build;
    add_stat(
        &mut b14,
        "corr",
        "all_resistances_%_per_equipped_corrupted_item",
        5.,
    );
    let s14 = data.session(b14);
    let base14 = checked(s14.eval(&[Spirit, FireRes]));
    approx(base14.metrics[&Spirit], 160.);
    let r3_on = checked(s14.eval_patched(
        &[BuildPatch::AllocatePassive { graph_id: 34785 }],
        &[Spirit, FireRes],
    ));
    approx(r3_on.metrics[&FireRes] - base14.metrics[&FireRes], 5.);

    let packless = import_build_code(&code_14, None, Some(data.decoder)).unwrap();
    assert!(
        packless
            .build
            .packets
            .iter()
            .flat_map(|p| &p.slots)
            .any(|s| {
                matches!(s.stat_id.as_str(), "local_spirit_+%" | "spirit_+%")
                    && (s.value - 60.).abs() < 1e-6
            })
    );

    // Multi-line Bat Idol {rune}Bonded: mod in Build Code + socket scaling + second idol.
    let bat_raw = "Rarity: RARE\nBat Sceptre\nOmen Sceptre\nSpirit: 100\nRune: Bat Idol\nRune: Panther Idol\nImplicits: 4\n{rune}Minions Leech 8% of Physical Attack Damage as Life\n{rune}Bonded: Minions Leeching Life from their Hits also causes\n{rune}you to Leech 25% of that much Life\n{rune}Minions have +20% to Chaos Resistance\n{rune}Bonded: Minions have +20% additional Physical Damage Reduction\n60% increased effect of Socketed Augment Items";
    let bat_imp = data.code(&encode_pob_xml(&build_xml(
        90,
        "Witch",
        &[EMPTY_TREE, &gear_xml(&[("Weapon 1", bat_raw)])],
    )));
    assert_eq!(
        bat_imp.summary.unmatched_item_lines, 0,
        "{:?}",
        bat_imp.build.import_unsupported
    );
    assert!(
        bat_imp
            .build
            .packets
            .iter()
            .any(|p| p.provenance.augments.is_some())
    );
    assert!(
        stat_sources(&bat_imp.build, "minion_chaos_resistance_%")
            .any(|(_, v)| (v - 32.).abs() < 1e-6)
    );

    // Orphan meta_links fails closed and never strips aura_effect_+%.
    for buffs in [vec![], vec![level_20("GhostDancePlayer")]] {
        let orphan = BuildSpec {
            active_buffs: buffs,
            meta_links: [("DespairPlayer".into(), level_20("BlasphemyPlayer"))].into(),
            ..passive_build("aura", &[("aura_effect_+%", 20.)])
        };
        let r = data.eval(orphan, &[MaxLife]);
        assert_reason(&r, "orphan_meta_link");
        assert_rejected_stat(&r, "unexecuted_mod_key", "aura_effect_+%");
    }
}

#[test]
fn track1c_charms_blood_of_the_warrior_and_ambrosia() {
    let data = imports();

    // 1. Magnum Opus empty charm slots, charm charge retention, and mana recovery on charm use.
    let charm_id = "Metadata/Items/Flasks/FourCharm1";
    let belt_id = "Metadata/Items/Belts/FourBelt1";
    let mut charm_b = BuildSpec {
        base_mana: 1000.,
        equipped_bases: vec![(SlotKind::Charm, charm_id.into())],
        packets: vec![
            entity_item_pkt(
                "belt",
                SlotKind::Jewellery,
                belt_id,
                false,
                &[("local_charm_slots", 2., true)],
            ),
            passive_pkt(
                "charms",
                &[
                    ("num_charm_slots", 2.),
                    ("charm_effect_+%_per_empty_charm_slot", 100.),
                    ("charms_%_chance_to_not_consume_charges", 20.),
                    ("recover_%_maximum_mana_on_charm_use", 5.),
                ],
            ),
        ],
        ..Default::default()
    };
    let cr = checked(data.eval(charm_b.clone(), &[CharmUtilityMult]));
    // 4 total slots - 1 equipped charm = 3 empty -> +300% -> 400% utility mult.
    approx(cr.metrics[&CharmUtilityMult], 400.);
    approx(cr.skill_use["mana_on_charm_use"], 50.);
    let c_rep = &cr.flasks[0];
    approx(
        c_rep.on_use["expected_uses_from_full"],
        f64::from(c_rep.uses_from_full) / 0.8,
    );
    // Ineligible: CannotUseCharms suppresses mana_on_charm_use.
    add_stat(&mut charm_b, "oasis", "keystone_oasis", 1.);
    let blocked = checked(data.eval(charm_b, &[CharmUtilityMult]));
    assert!(!blocked.skill_use.contains_key("mana_on_charm_use"));

    // Belt with local_charm_slots: 1 + local_additional_charm_slots: 2 (non-belt rejected).
    let charm_belt = BuildSpec {
        equipped_bases: vec![(SlotKind::Charm, charm_id.into())],
        packets: vec![
            entity_item_pkt(
                "belt_extra",
                SlotKind::Jewellery,
                belt_id,
                false,
                &[
                    ("local_charm_slots", 1., true),
                    ("local_additional_charm_slots", 2., true),
                ],
            ),
            entity_item_pkt(
                "ring_non_belt",
                SlotKind::Jewellery,
                "Metadata/Items/Rings/FourRing1",
                false,
                &[("local_additional_charm_slots", 3., true)],
            ),
            passive_pkt("magnum", &[("charm_effect_+%_per_empty_charm_slot", 100.)]),
        ],
        ..Default::default()
    };
    let cb_r = data.eval(charm_belt, &[CharmUtilityMult]);
    // Belt contributes 1 + 2 = 3 charm slots (Ring's 3 rejected); 3 - 1 equipped = 2 empty -> 300%.
    assert_rejected_stat(&cb_r, "unmapped_stat_id", "local_additional_charm_slots");
    approx(cb_r.metrics[&CharmUtilityMult], 300.);

    // Web custom belt (`entity_id == "belt"`) is also recognized for EmptyCharmSlots.
    let web_belt = BuildSpec {
        equipped_bases: vec![(SlotKind::Charm, charm_id.into())],
        packets: vec![
            SourcePacket {
                domain: SourceDomain::Clipboard {
                    locale: pobr_core::LocaleCode::En,
                    slot: SlotKind::Jewellery,
                },
                ..entity_item_pkt(
                    "ui_slot:belt",
                    SlotKind::Jewellery,
                    "belt",
                    false,
                    &[
                        ("local_charm_slots", 1., true),
                        ("local_additional_charm_slots", 2., true),
                    ],
                )
            },
            passive_pkt("magnum", &[("charm_effect_+%_per_empty_charm_slot", 100.)]),
        ],
        ..Default::default()
    };
    approx(
        checked(data.eval(web_belt, &[CharmUtilityMult])).metrics[&CharmUtilityMult],
        300.,
    );

    // 2. Local Blood of the Warrior flask mods + companion life flask sharing (strictly on owning flask).
    let life_flask = "Metadata/Items/Flasks/FourFlaskLife7";
    let mut war_flask = BuildSpec {
        equipped_bases: vec![(SlotKind::Flask, life_flask.into())],
        packets: vec![
            entity_item_pkt(
                "botw",
                SlotKind::Flask,
                life_flask,
                true,
                &[
                    ("local_flask_duration_+%", 50., true),
                    (
                        "local_flask_damage_taken_goes_to_life_over_4_seconds_%_during_effect",
                        24.,
                        true,
                    ),
                    ("local_flask_gain_x_rage_when_hit_during_effect", 4., true),
                    ("local_flask_no_inherent_rage_loss_during_effect", 1., true),
                ],
            ),
            passive_pkt(
                "comp_flask",
                &[("life_recovery_from_flasks_applies_to_companions", 1.)],
            ),
        ],
        ..Default::default()
    };
    let fr = checked(data.eval(war_flask.clone(), &[MaxLife]));
    let f0 = &fr.flasks[0];
    approx(f0.duration_seconds, 7.5);
    approx(f0.on_use["life_recoup_pct"], 24.);
    approx(f0.on_use["rage_when_hit"], 4.);
    approx(f0.on_use["no_inherent_rage_loss"], 1.);
    approx(f0.on_use["companion_life"], f0.life);
    // Ineligible: local flask duration on passive fails closed.
    war_flask.packets.push(passive_pkt(
        "bad_local",
        &[("local_flask_duration_+%", 20.)],
    ));
    assert_rejected_stat(
        &data.eval(war_flask, &[MaxLife]),
        "unmapped_stat_id",
        "local_flask_duration_+%",
    );

    // 3. Ambrosia II coupled pair with Anemic Flask (200 max charges * 35% = 70 consumed -> +70% extra lightning).
    let anemic = "Metadata/Items/Flasks/FourFlaskManaUnique1";
    let mut amb = BuildSpec {
        weapons: vec![main_hand(100., 1., 0.)],
        equipped_bases: vec![(SlotKind::Flask, anemic.into())],
        packets: vec![entity_item_pkt(
            "anemic",
            SlotKind::Flask,
            anemic,
            true,
            &[("local_max_charges_+%", 300., true)],
        )],
        ..skill("SunderPlayer", 20)
    };
    let amb_base = checked(data.eval(amb.clone(), &[MainHandAvgHit])).metrics[&MainHandAvgHit];
    link_main_support(&mut amb, "SupportAmbrosiaPlayerTwo");
    let amb_on = checked(data.eval(amb.clone(), &[MainHandAvgHit]));
    approx(amb_on.skill_use["ambrosia_charges_consumed"], 70.);
    approx(amb_on.skill_use["ambrosia_extra_lightning_pct"], 70.);
    approx(amb_on.metrics[&MainHandAvgHit], amb_base * 1.70);
    // Ineligible/empty mana flask -> 0% extra lightning, still complete.
    let mut amb_none = amb.clone();
    amb_none.equipped_bases.clear();
    amb_none.packets.clear();
    let amb_zero = checked(data.eval(amb_none, &[MainHandAvgHit]));
    approx(amb_zero.metrics[&MainHandAvgHit], amb_base);

    // Ambrosia multi-mana-flask rolls back modeled_slots and rejects non-Hit/Triggered skills.
    let mut amb_multi = amb.clone();
    amb_multi.equipped_bases.push((
        SlotKind::Flask,
        "Metadata/Items/Flasks/FourFlaskMana7".into(),
    ));
    let amb_multi_r = data.eval(amb_multi, &[MainHandAvgHit]);
    assert_reason(&amb_multi_r, "ambiguous_flask_base");
    assert_eq!(
        amb_multi_r.coverage_gate.modeled_slots,
        amb_on.coverage_gate.modeled_slots - 2
    );
    let mut amb_triggered = amb;
    amb_triggered.trigger_group = Some(pobr_core::TriggerGroup {
        owner: level_20("MetaCastOnCriticalPlayer"),
        quality: 0,
        others: vec![],
    });
    assert_reason(
        &data.eval(amb_triggered, &[MainHandAvgHit]),
        "invalid_skill_parameters",
    );
}

#[test]
fn track1c_equipment_hand_wraps_disabled_chest_focus_and_bgh_req() {
    use pobr_core::StatSlot;
    let data = imports();

    // 1. Way of the Stonefist (`ascendancy_hand_wraps`): resolves for Fists of Stone, rejects normal gloves.
    let hw_ok = BuildSpec {
        equipped_bases: vec![(
            SlotKind::Armour,
            "Metadata/Items/Armours/Gloves/FourGlovesDexIntAscendancy".into(),
        )],
        skip_base_implicits: true,
        ..passive_build("hw", &[("ascendancy_hand_wraps", 1.)])
    };
    checked(data.eval(hw_ok, &[MaxLife]));
    let hw_bad = BuildSpec {
        equipped_bases: vec![(
            SlotKind::Armour,
            "Metadata/Items/Armours/Gloves/FourGlovesInt7".into(),
        )],
        skip_base_implicits: true,
        ..passive_build("hw", &[("ascendancy_hand_wraps", 1.)])
    };
    assert_rejected_stat(
        &data.eval(hw_bad, &[MaxLife]),
        "unmapped_stat_id",
        "ascendancy_hand_wraps",
    );

    // 2. disable_chest_slot (The Bringer of Rain): passes with empty chest, fails closed with chest.
    let bor_ok = passive_build("bor", &[("disable_chest_slot", 1.)]);
    let bor_ok_r = checked(data.eval(bor_ok, &[MaxLife]));
    assert_eq!(bor_ok_r.coverage_gate.modeled_slots, 1);
    let bor_bad = BuildSpec {
        equipped_bases: vec![(
            SlotKind::Armour,
            "Metadata/Items/Armours/BodyArmours/FourBodyStrDex1".into(),
        )],
        skip_base_implicits: true,
        ..passive_build("bor", &[("disable_chest_slot", 1.)])
    };
    assert_rejected_stat(
        &data.eval(bor_bad, &[MaxLife]),
        "unmapped_stat_id",
        "disable_chest_slot",
    );

    // 3. focus_mod_effect_+% (-50% / +50%) scales Focus explicit bonuses without altering Focus base ES.
    let focus_raw = "Rarity: RARE\nTest Barrier\nTasalian Focus\nEnergy Shield: 300\nImplicits: 0\n20% more Spell Damage\n+40 to maximum Life";
    let mut focus_b = data.gear(&[("Weapon 2", focus_raw)]);
    focus_b.skill_level = Some(level_20("ArcPlayer"));
    focus_b.base_life = 1000.;
    let f_base = checked(data.eval(focus_b.clone(), &[MaxLife, MaxEs, MainHandAvgHit]));
    add_stat(&mut focus_b, "f_mod", "focus_mod_effect_+%", -50.);
    let f_half = checked(data.eval(focus_b, &[MaxLife, MaxEs, MainHandAvgHit]));
    approx(f_base.metrics[&MaxEs], f_half.metrics[&MaxEs]);
    approx(f_base.metrics[&MaxLife] - f_half.metrics[&MaxLife], 20.);
    approx(
        f_half.metrics[&MainHandAvgHit] / f_base.metrics[&MainHandAvgHit],
        1.10 / 1.20,
    );

    // 4. local_strength_requirement_+% scales BootsGlovesHelmetReqStr; conversion fails closed if used on BGH.
    let boots_id = "Metadata/Items/Armours/Boots/FourBootsStr5"; // req_str = 45
    let mut req_b = BuildSpec {
        equipped_bases: vec![(SlotKind::Armour, boots_id.into())],
        skip_base_implicits: true,
        packets: vec![
            entity_item_pkt(
                "boots_req",
                SlotKind::Armour,
                boots_id,
                true,
                &[("local_strength_requirement_+%", 50., true)],
            ),
            passive_pkt(
                "bgh",
                &[(
                    "armour_+_from_%_strength_requirements_from_boots_gloves_helmets",
                    100.,
                )],
            ),
        ],
        ..Default::default()
    };
    let req_r = checked(data.eval(req_b.clone(), &[Armour]));
    // 133 base armour + floor(45 * 1.5) = 133 + 67 = 200.
    approx(req_r.metrics[&Armour], 200.);
    // Adding local_requirements_%_to_convert_to_strength on BGH while BGH scaling is active fails closed.
    req_b.packets[0].slots.push(StatSlot {
        stat_id: "local_requirements_%_to_convert_to_strength".into(),
        value: 40.,
        is_local: true,
    });
    assert_rejected_stat(
        &data.eval(req_b, &[Armour]),
        "unmapped_stat_id",
        "local_requirements_%_to_convert_to_strength",
    );
}

#[test]
fn track1c_socketed_augments_fox_idol_and_affinity_isolation() {
    use pobr_core::Provenance;
    let data = imports();

    // 1. Augments: Serle's Triumph hidden stat + Atziri's Splendour Soul Core as-well + Fox Idol non-Fox Bonded.
    let boots_raw = "Rarity: RARE\nTest Slippers\nLuxurious Slippers\nEnergy Shield: 200\nSockets: S S\nRune: Serle's Triumph\nRune: Tecrod's Gaze\nImplicits: 2\n{enchant}{rune}+1 Suffix Modifier allowed\n{enchant}{rune}16% increased Movement Speed when on Low Life\n60% increased effect of Socketed Augment Items";
    let spl_raw = "Rarity: UNIQUE\nAtziri's Splendour\nSacrificial Regalia\nArmour: 300\nEvasion: 300\nEnergy Shield: 700\nSockets: S S\nRune: Soul Core of Azcapa\nRune: Soul Core of Azcapa\nImplicits: 1\n{enchant}{rune}20% increased Quantity of Gold Dropped by Slain Enemies\nThis item gains bonuses from Socketed Soul Cores as though it was also Gloves";
    let fox_raw = "Rarity: RARE\nFox Robe\nVile Robe\nEnergy Shield: 500\nSockets: S S\nRune: Fox Idol\nRune: Rabbit Idol\nImplicits: 4\n{enchant}{rune}12% increased Rarity of Items found\n{enchant}{rune}Bonded: +5% to Quality of all Skills\n{enchant}{rune}Bonded: 10% increased Quantity of Gold Dropped by Slain Enemies\n{enchant}{rune}Other Idols socketed in this item gain the benefits of their Bonded modifiers";
    for (slot, raw) in [
        ("Boots", boots_raw),
        ("Body Armour", spl_raw),
        ("Body Armour", fox_raw),
    ] {
        let imp = data.gear_import(&[(slot, raw)]);
        assert_eq!(imp.summary.unmatched_item_lines, 0);
        checked(data.eval(imp.build, &[MaxEs, MovementSpeed]));
    }

    // 2. Empty-socket Atziri's Splendour, unverified socket lines, no-`{` Soul Core, and Buckler + Idol of Silk.
    let spl_empty = "Rarity: UNIQUE\nAtziri's Splendour\nSacrificial Regalia\nArmour: 300\nEvasion: 300\nEnergy Shield: 700\nImplicits: 0\nThis item gains bonuses from Socketed Soul Cores as though it was also Gloves";
    let spl_empty_imp = data.gear_import(&[("Body Armour", spl_empty)]);
    assert!(spl_empty_imp.build.import_unsupported.is_empty());
    checked(data.eval(spl_empty_imp.build, &[MaxEs]));

    // Socketed Atziri's Splendour with unverified socket lines must NOT silently pass.
    let spl_bad_sock = "Rarity: UNIQUE\nAtziri's Splendour\nSacrificial Regalia\nArmour: 300\nEvasion: 300\nEnergy Shield: 700\nSockets: S\nRune: Soul Core of Azcapa\nImplicits: 0\nThis item gains bonuses from Socketed Soul Cores as though it was also Gloves";
    let spl_bad_r = data.eval(data.gear(&[("Body Armour", spl_bad_sock)]), &[MaxEs]);
    assert_reason(&spl_bad_r, "unverified_socket_grants");
    assert!(
        spl_bad_r
            .coverage_gate
            .unsupported
            .iter()
            .filter(|u| u.reason == "unverified_socket_grants")
            .all(|u| u.instance_id.0 == "import_item_1_augments")
    );

    // Atziri's Splendour with a pure no-`{` Soul Core (`Jiquani's Thesis` as though also Boots —
    // zero placeholder updates, only exact match) must normalize cleanly.
    let spl_no_brace = "Rarity: UNIQUE\nAtziri's Splendour\nSacrificial Regalia\nArmour: 300\nEvasion: 300\nEnergy Shield: 700\nSockets: S\nRune: Jiquani's Thesis\nImplicits: 2\n{enchant}{rune}Increases and Reductions to Movement Speed also\n{enchant}{rune}apply to Energy Shield Recharge Rate\nThis item gains bonuses from Socketed Soul Cores as though it was also Boots";
    let spl_nb_imp = data.gear_import(&[("Body Armour", spl_no_brace)]);
    assert!(
        spl_nb_imp.build.import_unsupported.is_empty(),
        "{:?}",
        spl_nb_imp.build.import_unsupported
    );
    assert!(
        spl_nb_imp
            .build
            .packets
            .iter()
            .any(|p| p.provenance.augments.is_some())
    );
    let spl_nb_r = data.eval(spl_nb_imp.build, &[MaxEs]);
    assert_no_unsupported_stat(
        &spl_nb_r,
        "local_soul_core_gain_benefits_from_boots_as_well",
    );

    // Buckler + 60% socketed effect + Idol of Silk must NOT silently drop companions_gain_onslaught_when_you_parry.
    let buckler_raw = "Rarity: RARE\nTest Buckler\nLeather Buckler\nEvasion: 100\nSockets: S\nRune: Idol of Silk\nImplicits: 1\n{enchant}{rune}15% increased Block chance while your Companion is in your Presence\n60% increased effect of Socketed Augment Items";
    let buckler_r = data.eval(data.gear(&[("Weapon 2", buckler_raw)]), &[BlockChance]);
    assert!(!buckler_r.complete);
    assert_rejected_stat(
        &buckler_r,
        "unverified_socket_grants",
        "companions_gain_onslaught_when_you_parry",
    );
    assert!(buckler_r.coverage_gate.unsupported.iter().any(|u| {
        u.reason == "unverified_socket_grants"
            && u.stat_id == "companions_gain_onslaught_when_you_parry"
            && u.instance_id.0 == "import_item_1_augments"
    }));

    // 3. 2x Fox Idol on a +60% socketed effect chest normalizes cleanly, preserves augment
    //    provenance even when every line is consumed, counts both Idols, and applies Shaman Bonded.
    let double_fox = "Rarity: RARE\nTwin Fox Robe\nVile Robe\nEnergy Shield: 500\nSockets: S S\nRune: Fox Idol\nRune: Fox Idol\nImplicits: 2\n{enchant}{rune}Other Idols socketed in this item gain the benefits of their Bonded modifiers\n{enchant}{rune}Other Idols socketed in this item gain the benefits of their Bonded modifiers\n60% increased effect of Socketed Augment Items";
    let df_imp = data.gear_import(&[("Body Armour", double_fox)]);
    assert!(
        df_imp.build.import_unsupported.is_empty(),
        "{:?}",
        df_imp.build.import_unsupported
    );
    assert!(
        df_imp
            .build
            .packets
            .iter()
            .any(|p| p.provenance.augments.is_some())
    );
    let df_no_pack = Session::open(df_imp.build.clone()).unwrap().eval(&[MaxEs]);
    assert!(
        !df_no_pack
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.reason == "empty_packet"),
        "{:?}",
        df_no_pack.coverage_gate.unsupported
    );
    let mut df_spirit = df_imp.build.clone();
    add_stat(
        &mut df_spirit,
        "idol_spirit",
        "base_spirit_per_socketed_idol",
        10.,
    );
    let df_spirit_r = checked(data.eval(df_spirit, &[Spirit, MaxEs]));
    approx(df_spirit_r.metrics[&Spirit], 20.);
    let mut df_arc = df_imp.build.clone();
    df_arc.skill_level = Some(level_20("ArcPlayer"));
    let df_non_shaman = checked(data.eval(df_arc.clone(), &[MainHandAvgHit]));
    let mut df_shaman = df_arc.clone();
    add_stat(
        &mut df_shaman,
        "shaman",
        "ascendancy_shaman_gain_additional_socketable_mods",
        1.,
    );
    let df_shaman_r = checked(data.eval(df_shaman, &[MainHandAvgHit]));
    assert_eq!(
        df_shaman_r.coverage_gate.modeled_slots,
        df_non_shaman.coverage_gate.modeled_slots + 2
    );
    let mut df_q16 = df_arc;
    df_q16.skill_quality = 16;
    let q16_hit = checked(data.eval(df_q16, &[MainHandAvgHit])).metrics[&MainHandAvgHit];
    approx(df_shaman_r.metrics[&MainHandAvgHit], q16_hit);

    // Shaman (Bonded) + Fox Idol + Rabbit Idol: Bonded is NOT doubled and modeled_slots counts Fox Idol.
    let fox_build = data.gear(&[("Body Armour", fox_raw)]);
    let mut shaman_fox = fox_build.clone();
    shaman_fox.skill_level = Some(level_20("ArcPlayer"));
    let non_shaman_r = checked(data.eval(shaman_fox.clone(), &[MainHandAvgHit]));
    add_stat(
        &mut shaman_fox,
        "shaman",
        "ascendancy_shaman_gain_additional_socketable_mods",
        1.,
    );
    let shaman_r = checked(data.eval(shaman_fox, &[MainHandAvgHit]));
    // Shaman adds: 1 slot for ascendancy_shaman_gain_additional_socketable_mods + 1 slot for Fox Idol's
    // own Bonded (+5% to Quality of all Skills), while keeping Rabbit Idol's Bonded once (not doubled).
    assert_eq!(
        shaman_r.coverage_gate.modeled_slots,
        non_shaman_r.coverage_gate.modeled_slots + 2
    );
    // Fox Idol's Bonded (+5% quality on ArcPlayer) must apply once, matching quality=5.
    let mut arc_q5 = fox_build;
    arc_q5.skill_level = Some(level_20("ArcPlayer"));
    arc_q5.skill_quality = 5;
    let q5_hit = checked(data.eval(arc_q5, &[MainHandAvgHit])).metrics[&MainHandAvgHit];
    approx(shaman_r.metrics[&MainHandAvgHit], q5_hit);

    // 4. Socketed Bonded grants must NEVER pollute Affinity modifier tag inference (neither on an
    //    empty augment marker packet like `double_fox` nor on a `mod_tags: None` native item packet).
    let attack_tag = data.pack.affinities.tags["attack"];
    let assault_key =
        data.pack.affinities.choices["unique_jewel_conquerors_demand_lesser_affinity_selection"]
            .iter()
            .find(|(_, grant)| grant.tag == attack_tag)
            .map(|(&key, _)| f64::from(key))
            .expect("Lesser Assault Affinity");
    let add_aff_jewel = |build: &mut BuildSpec| {
        build.packets.push(item_pkt(
            "jewel_aff",
            SlotKind::Jewel,
            &[(
                "unique_jewel_conquerors_demand_lesser_affinity_selection",
                assault_key,
                false,
            )],
        ));
    };
    let mut df_aff = df_imp.build.clone();
    df_aff.skill_level = Some(level_20("ArcPlayer"));
    add_stat(
        &mut df_aff,
        "shaman",
        "ascendancy_shaman_gain_additional_socketable_mods",
        1.,
    );
    add_aff_jewel(&mut df_aff);
    let df_aff_r = checked(data.eval(df_aff, &[MainHandAvgHit]));
    approx(df_aff_r.metrics[&MainHandAvgHit], q16_hit);

    // Plain untagged native ES mod (`mod_tags: None`) + Fox Idol: Bonded `all_skill_gem_quality_+`
    // is emitted on a separate `mod_tags: Some("")` packet so it never triggers `ambiguous_affinity_tags`.
    let raw_fox = "Rarity: RARE\nPlain Fox Robe\nVile Robe\nEnergy Shield: 500\nSockets: S\nRune: Fox Idol\nImplicits: 2\n{enchant}{rune}Bonded: +5% to Quality of all Skills\n{enchant}{rune}Other Idols socketed in this item gain the benefits of their Bonded modifiers\n+50 to maximum Energy Shield";
    let mut raw_aff = data.gear(&[("Body Armour", raw_fox)]);
    raw_aff.skill_level = Some(level_20("ArcPlayer"));
    add_stat(
        &mut raw_aff,
        "shaman",
        "ascendancy_shaman_gain_additional_socketable_mods",
        1.,
    );
    add_aff_jewel(&mut raw_aff);
    let raw_aff_r = checked(data.eval(raw_aff, &[MainHandAvgHit, MaxEs]));
    approx(raw_aff_r.metrics[&MainHandAvgHit], q5_hit);

    // Web/What-If `Clipboard` (`ui_slot:*` + `ui_slot:*_rune`) Fox Idol + Hawk Idol + socketed effect +
    // Conqueror's Demand normalizes cleanly through `augments::apply` with zero affinity ambiguity.
    let vile_robe = "Metadata/Items/Armours/BodyArmours/FourBodyInt3Endgame";
    let mut ui_aug = pobr_core::Augments::default();
    ui_aug.names = vec!["Fox Idol".into(), "Hawk Idol".into()];
    let mut ui_fox = BuildSpec {
        equipped_bases: vec![(SlotKind::Armour, vile_robe.into())],
        skip_base_implicits: true,
        packets: vec![
            SourcePacket {
                domain: SourceDomain::Clipboard {
                    locale: pobr_core::LocaleCode::En,
                    slot: SlotKind::Armour,
                },
                provenance: Provenance {
                    entity_id: vile_robe.into(),
                    augments: Some(Box::new(ui_aug)),
                    ..Default::default()
                },
                ..item_pkt(
                    "ui_slot:bodyarmour",
                    SlotKind::Armour,
                    &[
                        ("base_maximum_energy_shield", 50., false),
                        ("local_socketed_items_effect_+%", 60., true),
                    ],
                )
            },
            SourcePacket {
                domain: SourceDomain::Clipboard {
                    locale: pobr_core::LocaleCode::En,
                    slot: SlotKind::Armour,
                },
                provenance: Provenance {
                    entity_id: vile_robe.into(),
                    mod_tags: Some("".into()),
                    ..Default::default()
                },
                ..item_pkt(
                    "ui_slot:bodyarmour_rune",
                    SlotKind::Armour,
                    &[
                        (
                            "local_non_fox_idols_gain_additional_socketable_mods",
                            1.,
                            true,
                        ),
                        ("deflection_rating_+%", 10., false),
                    ],
                )
            },
        ],
        ..Default::default()
    };
    add_aff_jewel(&mut ui_fox);
    let ui_fox_r = checked(data.eval(ui_fox, &[ColdRes, MaxEs]));
    // Hawk Idol Bonded (+12% Cold Res) scaled by +60% socketed effect -> trunc(12 * 1.6) = 19%.
    approx(ui_fox_r.metrics[&ColdRes], 19.);

    // `pack: None` import of an item with `Rune:` + `Bonded:` retains `provenance.augments`
    // so `Session::open` without a pack fails closed with `missing_game_pack`.
    let no_pack_code = encode_pob_xml(&build_xml(
        90,
        "Witch",
        &[EMPTY_TREE, &gear_xml(&[("Body Armour", raw_fox)])],
    ));
    let no_pack_imp = pobr_core::import_build_code(&no_pack_code, None, Some(data.decoder))
        .expect("import no pack");
    assert!(
        no_pack_imp
            .build
            .packets
            .iter()
            .any(|p| p.provenance.augments.is_some()),
        "pack: None import must preserve provenance.augments"
    );
    let no_pack_r = Session::open(no_pack_imp.build).unwrap().eval(&[MaxEs]);
    assert!(!no_pack_r.complete);
    assert_reason(&no_pack_r, "missing_game_pack");
    assert!(
        !no_pack_r
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.reason == "empty_packet"),
        "{:?}",
        no_pack_r.coverage_gate.unsupported
    );
}

#[test]
fn track1c_charge_double_effect_cloud_fork_and_squire_curse_gates() {
    let data = imports();

    // 1. Spiral Volley Frenzy charge doubling & ChargeDoubleEffect host gates.
    let mut sv = BuildSpec {
        weapons: vec![main_hand(100., 1., 0.)],
        ..skill("SpiralVolleyPlayer", 20)
    };
    set_var(&mut sv, ScenarioVar::FrenzyCharges, 2.);
    let sv_base = data.eval(sv.clone(), &[MainHandAvgHit]).metrics[&MainHandAvgHit];
    link_main_support(&mut sv, "SupportHeightenedChargesPlayer");
    add_stat(
        &mut sv,
        "de",
        "chance_%_to_double_effect_of_removing_frenzy_charges",
        50.,
    );
    let sv_dbl = data.eval(sv, &[MainHandAvgHit]);
    assert_no_unsupported_stat(&sv_dbl, "chance_%_to_double_effect_of_removing_charges");
    assert_no_unsupported_stat(
        &sv_dbl,
        "chance_%_to_double_effect_of_removing_frenzy_charges",
    );
    // Normal: (1 + 1.0) * (1 + 1.2) = 4.4; 75% double: (1 + 1.75) * (1 + 2.1) = 8.525.
    approx(sv_dbl.metrics[&MainHandAvgHit] / sv_base, 8.525 / 4.4);

    // ChargeDoubleEffect rejects unmodeled Frenzy-consuming SpearThrowPlayer / StormLancePlayer,
    // while SpiralVolleyPlayer and EvisceratePlayer succeed.
    for unmodeled_skill in ["SpearThrowPlayer", "StormLancePlayer"] {
        let mut b = BuildSpec {
            weapons: vec![main_hand(100., 1., 0.)],
            ..skill(unmodeled_skill, 20)
        };
        set_var(&mut b, ScenarioVar::FrenzyCharges, 2.);
        link_main_support(&mut b, "SupportHeightenedChargesPlayer");
        let r = data.eval(b, &[MainHandAvgHit]);
        assert_rejected_stat(
            &r,
            "unexecuted_mod_key",
            "chance_%_to_double_effect_of_removing_charges",
        );
    }
    let mut evis = BuildSpec {
        weapons: vec![main_hand(100., 1., 0.)],
        ..skill("EvisceratePlayer", 20)
    };
    set_var(&mut evis, ScenarioVar::FrenzyCharges, 2.);
    link_main_support(&mut evis, "SupportHeightenedChargesPlayer");
    let evis_r = data.eval(evis, &[MainHandAvgHit]);
    assert_no_unsupported_stat(&evis_r, "chance_%_to_double_effect_of_removing_charges");

    // 2. Poisonburst Arrow cloud projectiles + SupportForkPlayer.
    let mut pba = BuildSpec {
        weapons: vec![main_hand(100., 1., 0.)],
        skill_set_index: 1,
        ..skill("PoisonBurstArrowPlayer", 20)
    };
    link_main_support(&mut pba, "SupportForkPlayer");
    let pba_missing = data.eval(pba.clone(), &[PoisonDps]);
    assert_no_unsupported_stat(&pba_missing, "projectiles_fork");
    assert_rejected_stat(
        &pba_missing,
        "missing_scenario_input:projectile",
        "support_fork_forked_projectile_damage_+%_final",
    );
    pba.scenario.projectile = Some(pobr_core::ProjectilePath {
        forked: false,
        ..Default::default()
    });
    let pba_plain_r = data.eval(pba.clone(), &[PoisonDps]);
    assert_no_unsupported_stat(&pba_plain_r, "projectiles_fork");
    assert_no_unsupported_stat(
        &pba_plain_r,
        "support_fork_forked_projectile_damage_+%_final",
    );
    let pba_plain = pba_plain_r.metrics[&PoisonDps];
    pba.scenario.projectile = Some(pobr_core::ProjectilePath {
        forked: true,
        ..Default::default()
    });
    let pba_forked_r = data.eval(pba, &[PoisonDps]);
    assert_no_unsupported_stat(&pba_forked_r, "projectiles_fork");
    assert_no_unsupported_stat(
        &pba_forked_r,
        "support_fork_forked_projectile_damage_+%_final",
    );
    approx(pba_forked_r.metrics[&PoisonDps], pba_plain * 0.70);

    // 3. Idle curse_effect_+% resolves cleanly, while Squire packets, orphan meta_links, and unknown
    //    active_buffs fail closed.
    let idle_curse = passive_build("idle_c", &[("curse_effect_+%", 15.)]);
    let idle_r = checked(data.eval(idle_curse, &[MaxLife]));
    assert_eq!(idle_r.coverage_gate.modeled_slots, 1);

    let mut squire_curse = BuildSpec {
        has_squire: true,
        ..Default::default()
    };
    squire_curse.packets.push(item_pkt(
        "import_squire_ring",
        SlotKind::Jewellery,
        &[("curse_effect_+%", 20., false)],
    ));
    assert_rejected_stat(
        &data.eval(squire_curse, &[MaxLife]),
        "unexecuted_mod_key",
        "curse_effect_+%",
    );
    for (buffs, reason) in [
        (vec![], "orphan_meta_link"),
        (vec![level_20("GhostDancePlayer")], "orphan_meta_link"),
    ] {
        let orphan_curse = BuildSpec {
            active_buffs: buffs,
            meta_links: [("DespairPlayer".into(), level_20("BlasphemyPlayer"))].into(),
            ..passive_build("curse", &[("curse_effect_+%", 20.)])
        };
        let r = data.eval(orphan_curse, &[MaxLife]);
        assert_reason(&r, reason);
        assert_rejected_stat(&r, "unexecuted_mod_key", "curse_effect_+%");
    }
    let bad_buff_curse = BuildSpec {
        active_buffs: vec![level_20("UnknownNonexistentBuff")],
        ..passive_build("curse", &[("curse_effect_+%", 20.)])
    };
    let bad_buff_r = data.eval(bad_buff_curse, &[MaxLife]);
    assert_reason(&bad_buff_r, "unknown_active_buff");
    assert_rejected_stat(&bad_buff_r, "unexecuted_mod_key", "curse_effect_+%");
}

#[test]
fn wave2b_ritual_cadence_and_baryanic_leylines() {
    let data = imports();
    let select_skill = |class: &str, main, gems: &str, items: &str| {
        let skills = skill_set_xml(main, &[gems]);
        let xml = build_xml(90, class, &[EMPTY_TREE, &skills, items]);
        data.xml(&xml)
    };

    // 1. Ritual Cadence (`11230`, `keystone_auto_invocation`):
    // halves Invocation energy cost and emits 2s auto-invocation interval; leaves non-Invocation meta untouched.
    let inv_gems = [
        gem_xml("MetaElementalInvocationPlayer", 20),
        gem_xml("ArcPlayer", 20),
    ]
    .join("\n          ");
    let inv_base = select_skill("Sorceress", 2, &inv_gems, EMPTY_ITEMS).build;
    let r_inv_base = data.eval(inv_base.clone(), &[MainHandAvgHit, TotalTriggerRate]);
    assert!(
        !r_inv_base
            .skill_use
            .contains_key("auto_invocation_interval_seconds")
    );
    let base_cost = r_inv_base.skill_use["trigger_energy_cost"];
    assert!(base_cost > 0.);

    let mut inv_rc = inv_base;
    inv_rc.allocated_passives.push(11230);
    let r_inv_rc = data.eval(inv_rc, &[MainHandAvgHit, TotalTriggerRate]);
    assert_no_unsupported_stat(&r_inv_rc, "keystone_auto_invocation");
    approx(r_inv_rc.skill_use["auto_invocation_interval_seconds"], 2.0);
    approx(r_inv_rc.skill_use["trigger_energy_cost"], base_cost * 0.5);

    let coc_gems = [
        gem_xml("MetaCastOnCritPlayer", 20),
        gem_xml("ArcPlayer", 20),
    ]
    .join("\n          ");
    let coc_base = select_skill("Sorceress", 2, &coc_gems, EMPTY_ITEMS).build;
    let coc_cost = data.eval(coc_base.clone(), &[MainHandAvgHit]).skill_use["trigger_energy_cost"];
    let mut coc_rc = coc_base;
    coc_rc.allocated_passives.push(11230);
    let r_coc_rc = data.eval(coc_rc, &[MainHandAvgHit]);
    assert_no_unsupported_stat(&r_coc_rc, "keystone_auto_invocation");
    approx(r_coc_rc.skill_use["trigger_energy_cost"], coc_cost);
    assert!(
        !r_coc_rc
            .skill_use
            .contains_key("auto_invocation_interval_seconds")
    );

    // 2. Baryanic Leylines (`36891`, `ascendancy_non_unique_jewel_radius_+% = 40`):
    // Around socket 32763: notable 19955 is at dist 338.8 (<= 840 Small),
    // while notable 11366 is at dist 1106.9 (in (840, 1176], captured ONLY at +40% radius).
    let make_xml = |nodes: &str, jewel_item: &str| {
        let tree = format!(
            r#"<Tree activeSpec="1"><Spec nodes="{nodes}">
        <Sockets>
          <Socket nodeId="32763" itemId="1"/>
        </Sockets>
      </Spec></Tree>"#
        );
        let skills = skill_set_xml(1, &[&gem_xml("FireballPlayer", 20)]);
        let items = item_set_xml(&[jewel_item], r#"<ItemSet id="1"></ItemSet>"#);
        build_xml(90, "Sorceress", &[&tree, &skills, &items])
    };

    let rare_timelost = item_roll(
        "RARE",
        &["Test Time-Lost", "Time-Lost Ruby", "Radius: Small"],
        &["Notable Passive Skills in Radius also grant 10% increased Fire Damage"],
    );
    let rare_no_bl = data.build(&make_xml("32763,19955,11366", &rare_timelost));
    let rare_with_bl = data.build(&make_xml("32763,19955,11366,36891", &rare_timelost));
    assert!(rare_no_bl.unique_radius_jewel_sockets.is_empty());
    assert!(rare_with_bl.unique_radius_jewel_sockets.is_empty());

    let r_rare_no_bl = data.eval(rare_no_bl, &[MainHandAvgHit]);
    let r_rare_with_bl = data.eval(rare_with_bl, &[MainHandAvgHit]);
    assert_no_unsupported_stat(&r_rare_with_bl, "ascendancy_non_unique_jewel_radius_+%");
    // Capturing the second notable (11366) adds an extra +10% increased Fire Damage.
    assert!(
        r_rare_with_bl.metrics[&MainHandAvgHit] > r_rare_no_bl.metrics[&MainHandAvgHit],
        "Baryanic Leylines must expand non-unique Time-Lost jewel radius to capture notable 11366"
    );

    // Unique Time-Lost jewel (Against the Darkness) must NOT have its radius expanded by Baryanic Leylines.
    let uniq_timelost = item_roll(
        "UNIQUE",
        &["Against the Darkness", "Time-Lost Diamond", "Radius: Small"],
        &["Notable Passive Skills in Radius also grant Gain 4% of Damage as Extra Fire Damage"],
    );
    let uniq_xml_no_bl = make_xml("32763,19955,11366", &uniq_timelost);
    let uniq_xml_bl = make_xml("32763,19955,11366,36891", &uniq_timelost);
    let uniq_no_bl = data.build(&uniq_xml_no_bl);
    let uniq_bl = data.build(&uniq_xml_bl);
    assert!(uniq_bl.unique_radius_jewel_sockets.contains(&32763));

    let r_uniq_no_bl = data.eval(uniq_no_bl, &[MainHandAvgHit]);
    let r_uniq_bl = data.eval(uniq_bl, &[MainHandAvgHit]);
    assert_no_unsupported_stat(&r_uniq_bl, "ascendancy_non_unique_jewel_radius_+%");
    approx(
        r_uniq_bl.metrics[&MainHandAvgHit],
        r_uniq_no_bl.metrics[&MainHandAvgHit],
    );

    // Export/import round-trip preserves unique_radius_jewel_sockets and identical damage.
    let (_, rt_uniq) = data.round_trip(&encode_pob_xml(&uniq_xml_bl));
    assert!(rt_uniq.build.unique_radius_jewel_sockets.contains(&32763));
    approx(
        data.eval(rt_uniq.build.clone(), &[MainHandAvgHit]).metrics[&MainHandAvgHit],
        r_uniq_bl.metrics[&MainHandAvgHit],
    );

    // Emptying unique_radius_jewel_sockets while XML still holds a UNIQUE jewel must export `[]`
    // (never `null`) so re-import succeeds and preserves the emptied set.
    let mut cleared = rt_uniq.build;
    cleared.unique_radius_jewel_sockets.clear();
    let cleared_code = export_build_code(
        BuildDocument {
            build: cleared,
            meta: rt_uniq.meta.unwrap(),
        },
        &data.pack,
        None,
        data.decoder,
    )
    .expect("export with cleared unique_radius_jewel_sockets must succeed");
    let reimported_cleared = import_build_code(&cleared_code, Some(&data.pack), Some(data.decoder))
        .expect("reimport with cleared unique_radius_jewel_sockets must not fail on null");
    assert!(
        reimported_cleared
            .build
            .unique_radius_jewel_sockets
            .is_empty()
    );
}

#[test]
fn multi_active_skill_group_routes_rpn_exclusive_supports_and_roundtrips_half_expired_curse_config()
{
    let imp = imports();
    let spark = gem_xml("SparkPlayer", 20);
    let magus_group = gem_xml("DemonMagusPlayer", 20)
        + &gem_xml("WerewolfPackPlayer", 20)
        + &gem_xml("ElementalWeaknessPlayer", 20)
        + &gem_xml("SupportMeatShieldPlayerTwo", 1)
        + &gem_xml("SupportHexBloomPlayer", 1);
    let xml = build_xml(
        90,
        "Witch",
        &[
            &skill_set_xml(1, &[&spark, &magus_group]),
            r#"<Config activeConfigSet="1"><ConfigSet id="1"><Input name="conditionCurseHalfExpired" boolean="true"/><Input name="corpsesConsumedOnUse" number="4"/></ConfigSet></Config>"#,
        ],
    );
    let b = imp.build(&xml);
    assert!(b.active_buff_supports.contains(&(
        "WerewolfPackPlayer".into(),
        "SupportMeatShieldPlayerTwo".into()
    )));
    assert!(
        !b.active_buff_supports
            .contains(&("WerewolfPackPlayer".into(), "SupportHexBloomPlayer".into()))
    );
    assert!(b.active_buff_supports.contains(&(
        "ElementalWeaknessPlayer".into(),
        "SupportHexBloomPlayer".into()
    )));
    assert!(
        !b.active_buff_supports.contains(&(
            "ElementalWeaknessPlayer".into(),
            "SupportMeatShieldPlayerTwo".into()
        )),
        "minion-only Meat Shield II in a multi-active group must not attach to sibling curse"
    );
    assert!(
        b.scenario
            .conditions
            .contains(&ConditionKey::CurseHalfExpired)
    );
    assert_eq!(
        b.scenario.vars.get(&ScenarioVar::CorpsesConsumedOnUse),
        Some(&4.)
    );

    // Full `export_build_code -> import_build_code` round-trip preserves both scenario inputs and RPN routing.
    let (_, rt) = imp.round_trip(&encode_pob_xml(&xml));
    assert!(
        rt.build
            .scenario
            .conditions
            .contains(&ConditionKey::CurseHalfExpired)
    );
    assert_eq!(
        rt.build
            .scenario
            .vars
            .get(&ScenarioVar::CorpsesConsumedOnUse),
        Some(&4.)
    );
    assert!(rt.build.active_buff_supports.contains(&(
        "WerewolfPackPlayer".into(),
        "SupportMeatShieldPlayerTwo".into()
    )));
    assert!(!rt.build.active_buff_supports.contains(&(
        "ElementalWeaknessPlayer".into(),
        "SupportMeatShieldPlayerTwo".into()
    )));

    // Multi-grant active skills: `WolfPouncePlayer` grants 3 effects (including `WolfPounceSummonWolfPlayer`),
    // claiming `SupportMeatShieldPlayerTwo` so it does not leak onto sibling `ElementalWeaknessPlayer`.
    let wolf_group = gem_xml("WolfPouncePlayer", 20)
        + &gem_xml("ElementalWeaknessPlayer", 20)
        + &gem_xml("SupportMeatShieldPlayerTwo", 1);
    let b_wolf = imp.build(&build_xml(
        90,
        "Witch",
        &[&skill_set_xml(1, &[&spark, &wolf_group])],
    ));
    assert!(
        !b_wolf.active_buff_supports.contains(&(
            "ElementalWeaknessPlayer".into(),
            "SupportMeatShieldPlayerTwo".into()
        )),
        "multi-grant WolfPouncePlayer must claim Meat Shield II away from sibling curse"
    );

    // Multi-grant active warcry (`AncestralCryPlayer`, 2 Hit grants, parent lacks Hit) claims
    // `SupportAddedFireDamagePlayer` away from sibling `ElementalWeaknessPlayer`; and multi-grant
    // persistent buff (`ShadowIllusionPlayer`, 2 grants including Hit `ExplodeShadowIllusionPlayer`)
    // retains `SupportAddedFireDamagePlayer` alongside `HeraldOfAshPlayer`.
    let cry_group = gem_xml("AncestralCryPlayer", 20)
        + &gem_xml("ElementalWeaknessPlayer", 20)
        + &gem_xml("SupportAddedFireDamagePlayer", 1);
    let b_cry = imp.build(&build_xml(
        90,
        "Witch",
        &[&skill_set_xml(1, &[&spark, &cry_group])],
    ));
    assert!(
        !b_cry.active_buff_supports.contains(&(
            "ElementalWeaknessPlayer".into(),
            "SupportAddedFireDamagePlayer".into()
        )),
        "multi-grant AncestralCryPlayer must claim Hit support away from sibling curse"
    );
    let illusion_group = gem_xml("ShadowIllusionPlayer", 20)
        + &gem_xml("HeraldOfAshPlayer", 20)
        + &gem_xml("SupportAddedFireDamagePlayer", 1);
    let b_illusion = imp.build(&build_xml(
        90,
        "Witch",
        &[&skill_set_xml(1, &[&spark, &illusion_group])],
    ));
    assert!(
        b_illusion.active_buff_supports.contains(&(
            "ShadowIllusionPlayer".into(),
            "SupportAddedFireDamagePlayer".into()
        )),
        "multi-grant ShadowIllusionPlayer must retain Hit support via ExplodeShadowIllusionPlayer"
    );

    // RPN conflicts (`matched = false, conflict = true`) must NOT be silently stripped by a sibling
    // that matches the second support without activating the conflicting first support.
    let conflict_group = gem_xml("ElementalWeaknessPlayer", 20)
        + &gem_xml("ArcPlayer", 20)
        + &gem_xml("ProlongedDurationSupportPlayerThree", 1)
        + &gem_xml("SupportUnleashPlayer", 1);
    let b_conflict = imp.build(&build_xml(
        90,
        "Witch",
        &[&skill_set_xml(1, &[&spark, &conflict_group])],
    ));
    assert!(
        b_conflict.active_buff_supports.contains(&(
            "ElementalWeaknessPlayer".into(),
            "SupportUnleashPlayer".into()
        )),
        "RPN-conflicting support on ElementalWeaknessPlayer must not be stripped by sibling ArcPlayer"
    );

    // An active skill with empty `skill_types` must not act as a wildcard claiming incompatible supports.
    let empty_types_group = gem_xml("DoLiterallyNothingPlayer", 1)
        + &gem_xml("ElementalWeaknessPlayer", 20)
        + &gem_xml("SupportMeatShieldPlayerTwo", 1);
    let b_empty_types = imp.build(&build_xml(
        90,
        "Witch",
        &[&skill_set_xml(1, &[&spark, &empty_types_group])],
    ));
    assert!(
        b_empty_types.active_buff_supports.contains(&(
            "ElementalWeaknessPlayer".into(),
            "SupportMeatShieldPlayerTwo".into()
        )),
        "empty-skill_types sibling must not wildcard-claim incompatible supports away from curse"
    );

    // A single-active-gem curse group with Meat Shield II still retains the link so calc fails closed.
    let solo_curse =
        gem_xml("ElementalWeaknessPlayer", 20) + &gem_xml("SupportMeatShieldPlayerTwo", 1);
    let b_solo = imp.build(&build_xml(
        90,
        "Witch",
        &[&skill_set_xml(1, &[&spark, &solo_curse])],
    ));
    assert!(b_solo.active_buff_supports.contains(&(
        "ElementalWeaknessPlayer".into(),
        "SupportMeatShieldPlayerTwo".into()
    )));

    // GA2 #1: selecting a multi-active group as `mainSocketGroup` (including switching
    // `mainActiveSkill`) must preserve RPN routing, numeric outputs, and `coverage_gate`,
    // while keeping truly inapplicable supports fail-closed.
    let xml_main = |main_group: usize, groups: &[(u8, &str)]| -> String {
        let skills: String = groups
            .iter()
            .map(|(main, gems)| {
                format!(r#"<Skill enabled="true" mainActiveSkill="{main}">{gems}</Skill>"#)
            })
            .collect();
        format!(
            r#"<PathOfBuilding2><Build level="90" class="Witch" mainSocketGroup="{main_group}"/><Skills activeSkillSet="1"><SkillSet id="1">{skills}</SkillSet></Skills></PathOfBuilding2>"#
        )
    };
    let eval_group = |xml: &str| {
        let mut b = imp.build(xml);
        b.base_life = 1000.;
        b.scenario.apply_crit_average = false;
        b.scenario.enemy_level = Some(82);
        b.scenario.enemy_resists = [0., 50., 50., 50., 0.];
        eval_pack(
            &imp.pack,
            b,
            &[CombinedDps, LifeRegen, FireRes, MaxLife, MinionDps],
        )
    };

    // 1. `magus_group`: mainSocketGroup=1 (Spark) vs mainSocketGroup=2 (WerewolfPack, mainActiveSkill=2).
    let r_magus_other = checked(eval_group(&xml_main(1, &[(1, &spark), (1, &magus_group)])));
    let r_magus_wolf = checked(eval_group(&xml_main(2, &[(1, &spark), (2, &magus_group)])));
    assert_eq!(
        r_magus_wolf.buff_stats["WerewolfPackPlayer"],
        r_magus_other.buff_stats["WerewolfPackPlayer"]
    );
    assert_eq!(
        r_magus_wolf.buff_stats["ElementalWeaknessPlayer"],
        r_magus_other.buff_stats["ElementalWeaknessPlayer"]
    );
    assert_eq!(
        r_magus_wolf.coverage_gate.unsupported,
        r_magus_other.coverage_gate.unsupported
    );
    let b_magus_host = imp.build(&xml_main(2, &[(1, &spark), (1, &magus_group)]));
    assert_eq!(
        b_magus_host.linked_supports,
        vec!["SupportMeatShieldPlayerTwo".to_owned()]
    );
    assert!(b_magus_host.active_buff_supports.contains(&(
        "ElementalWeaknessPlayer".into(),
        "SupportHexBloomPlayer".into()
    )));
    let b_magus_curse = imp.build(&xml_main(2, &[(1, &spark), (3, &magus_group)]));
    assert_eq!(
        b_magus_curse.linked_supports,
        vec!["SupportHexBloomPlayer".to_owned()]
    );
    assert!(b_magus_curse.active_buff_supports.contains(&(
        "WerewolfPackPlayer".into(),
        "SupportMeatShieldPlayerTwo".into()
    )));

    // 2. `[WerewolfPackPlayer, ElementalWeaknessPlayer, SupportMeatShieldPlayerTwo, SupportHexBloomPlayer]`:
    //    `projects_buff() == true` main skill must not leak sibling Hex Bloom (with or without `active_minion`),
    //    and an unclaimed support (`SupportVitalityPlayerTwo`) still fails closed.
    let pack_curse = gem_xml("WerewolfPackPlayer", 20)
        + &gem_xml("ElementalWeaknessPlayer", 20)
        + &gem_xml("SupportMeatShieldPlayerTwo", 1)
        + &gem_xml("SupportHexBloomPlayer", 1);
    let r_pc_other = checked(eval_group(&xml_main(1, &[(1, &spark), (1, &pack_curse)])));
    let r_pc_main = checked(eval_group(&xml_main(2, &[(1, &spark), (1, &pack_curse)])));
    assert_eq!(
        r_pc_main.buff_stats["WerewolfPackPlayer"],
        r_pc_other.buff_stats["WerewolfPackPlayer"]
    );
    assert_eq!(
        r_pc_main.buff_stats["ElementalWeaknessPlayer"],
        r_pc_other.buff_stats["ElementalWeaknessPlayer"]
    );
    assert_eq!(
        r_pc_main.coverage_gate.unsupported,
        r_pc_other.coverage_gate.unsupported
    );
    let mut b_pc_minion = imp.build(&xml_main(2, &[(1, &spark), (1, &pack_curse)]));
    b_pc_minion.active_minion = Some((
        "Metadata/Monsters/Werewolves/WerewolfCompanionPlayerSummoned".into(),
        20,
        1,
    ));
    let r_pc_minion = checked(eval_pack(&imp.pack, b_pc_minion, &[MinionDps]));
    assert_eq!(
        r_pc_minion.buff_stats["WerewolfPackPlayer"],
        r_pc_other.buff_stats["WerewolfPackPlayer"]
    );
    assert_eq!(
        r_pc_minion.buff_stats["ElementalWeaknessPlayer"],
        r_pc_other.buff_stats["ElementalWeaknessPlayer"]
    );
    let pack_curse_bad = pack_curse + &gem_xml("SupportVitalityPlayerTwo", 1);
    let r_pc_bad = eval_group(&xml_main(2, &[(1, &spark), (1, &pack_curse_bad)]));
    assert!(!r_pc_bad.complete);

    // 3. BD 42 shape: Enduring Legacy + 3 Banners + Expanse + Vitality II.
    //    Selecting group 2 with `mainActiveSkill` on host (1) or any banner (2..=4) must agree
    //    with group 1 on all metrics, buff_stats, and coverage_gate (Vitality II counted once).
    let bd42 = gem_xml("EnduringLegacyReservationPlayer", 20)
        + &gem_xml("DreadBannerReservationPlayer", 20)
        + &gem_xml("WarBannerReservationPlayer", 20)
        + &gem_xml("DefianceBannerReservationPlayer", 20)
        + &gem_xml("SupportExpansePlayer", 1)
        + &gem_xml("SupportVitalityPlayerTwo", 1);
    let r_bd42_other = checked(eval_group(&xml_main(1, &[(1, &spark), (1, &bd42)])));
    approx(r_bd42_other.metrics[&LifeRegen], 20.);
    for banner in [
        "DreadBannerPlayer",
        "WarBannerPlayer",
        "DefianceBannerPlayer",
    ] {
        assert!(
            r_bd42_other.buff_stats[banner]["area_mult"] > 100.,
            "Expanse must apply to {banner}"
        );
    }
    for active_idx in [1u8, 2, 3, 4] {
        let r_bd42_main = checked(eval_group(&xml_main(
            2,
            &[(1, &spark), (active_idx, &bd42)],
        )));
        approx(
            r_bd42_main.metrics[&LifeRegen],
            r_bd42_other.metrics[&LifeRegen],
        );
        approx(
            r_bd42_main.metrics[&FireRes],
            r_bd42_other.metrics[&FireRes],
        );
        assert_eq!(r_bd42_main.buff_stats, r_bd42_other.buff_stats);
        assert_eq!(
            r_bd42_main.coverage_gate.unsupported,
            r_bd42_other.coverage_gate.unsupported
        );
    }
    // Truly inapplicable support in BD 42 group still fails closed on the selected host.
    let bd42_bad = bd42.clone() + &gem_xml("SupportMeatShieldPlayerTwo", 1);
    let r_bd42_bad = eval_group(&xml_main(2, &[(1, &spark), (1, &bd42_bad)]));
    assert_reason(&r_bd42_bad, "inapplicable_support");

    // 4. BD 50 shape: Blasphemy + Enfeeble + Temporal Chains + Magnified Area II + Ritualistic Curse.
    let bd50 = gem_xml("BlasphemyPlayer", 20)
        + &gem_xml("EnfeeblePlayer", 20)
        + &gem_xml("TemporalChainsPlayer", 20)
        + &gem_xml("SupportMagnifiedAreaPlayerTwo", 1)
        + &gem_xml("SupportRitualisticCursePlayer", 1);
    let r_bd50_other = checked(eval_group(&xml_main(1, &[(1, &spark), (1, &bd50)])));
    let r_bd50_host = checked(eval_group(&xml_main(2, &[(1, &spark), (1, &bd50)])));
    assert_eq!(r_bd50_host.buff_stats, r_bd50_other.buff_stats);
    assert_eq!(
        r_bd50_host.coverage_gate.unsupported,
        r_bd50_other.coverage_gate.unsupported
    );
    assert!(r_bd50_host.buff_stats["EnfeeblePlayer"]["area_mult"] > 100.);
    assert!(r_bd50_host.buff_stats["TemporalChainsPlayer"]["curse_delay_mult"] > 100.);
    // Switching `mainActiveSkill` to Enfeeble (2) retains both curses in `active_buffs` (no `orphan_meta_link`),
    // and keeps Vitality II off Enfeeble's `linked_supports` while applying it once via Blasphemy.
    let bd50_vit = bd50.clone() + &gem_xml("SupportVitalityPlayerTwo", 1);
    let b_bd50_enfeeble = imp.build(&xml_main(2, &[(1, &spark), (2, &bd50_vit)]));
    assert!(
        b_bd50_enfeeble
            .active_buffs
            .iter()
            .any(|(id, _)| id == "EnfeeblePlayer")
    );
    assert!(
        b_bd50_enfeeble.linked_supports.is_empty(),
        "meta-linked curse child must not duplicate buff supports into linked_supports: {:?}",
        b_bd50_enfeeble.linked_supports
    );
    let r_bd50_enfeeble = eval_group(&xml_main(2, &[(1, &spark), (2, &bd50_vit)]));
    assert!(!r_bd50_enfeeble.coverage_gate.unsupported.iter().any(|u| {
        matches!(
            u.reason.as_str(),
            "orphan_meta_link" | "inapplicable_support" | "duplicate_global_support"
        )
    }));
    approx(r_bd50_enfeeble.metrics[&LifeRegen], 20.);
    // Finding #3: selecting a Blasphemy-sustained curse child must never double-apply curse
    // effects, emit active casting mana cost / unmapped action stats, or bypass curse order/limit.
    let eval_blasphemy = |xml: &str, extra_spell_levels: f64| {
        let mut b = imp.build(xml);
        b.base_life = 1000.;
        b.scenario.enemy_level = Some(82);
        if extra_spell_levels > 0. {
            b.packets.push(passive_pkt(
                "bonus_spell_lv",
                &[("spell_skill_gem_level_+", extra_spell_levels)],
            ));
        }
        eval_pack(&imp.pack, b, &[FreezeDuration, ShockDuration, LifeRegen])
    };
    let blasp_tc = gem_xml("BlasphemyPlayer", 20) + &gem_xml("TemporalChainsPlayer", 20);
    for extra_lv in [0., 2.] {
        let r_host = checked(eval_blasphemy(
            &xml_main(2, &[(1, &spark), (1, &blasp_tc)]),
            extra_lv,
        ));
        let r_child = checked(eval_blasphemy(
            &xml_main(2, &[(1, &spark), (2, &blasp_tc)]),
            extra_lv,
        ));
        approx(
            r_child.metrics[&FreezeDuration],
            r_host.metrics[&FreezeDuration],
        );
        approx(
            r_child.metrics[&ShockDuration],
            r_host.metrics[&ShockDuration],
        );
        assert!(r_host.metrics[&FreezeDuration] > 4.5 && r_host.metrics[&FreezeDuration] < 5.5);
        assert!(r_host.metrics[&ShockDuration] > 9.0 && r_host.metrics[&ShockDuration] < 11.0);
        assert_eq!(r_child.skill_use.get("mana_cost"), None);
        assert_eq!(
            r_child.skill_use.get("mana_cost"),
            r_host.skill_use.get("mana_cost")
        );
        assert_eq!(r_child.buff_stats, r_host.buff_stats);
        assert_eq!(
            r_child.coverage_gate.unsupported,
            r_host.coverage_gate.unsupported
        );
    }
    // Enfeeble occupies the default curse limit (1); selecting Temporal Chains (index 3) must
    // preserve buff order so Temporal Chains stays capped and does not extend freeze/shock.
    let blasp_two = gem_xml("BlasphemyPlayer", 20)
        + &gem_xml("EnfeeblePlayer", 20)
        + &gem_xml("TemporalChainsPlayer", 20);
    let r_two_host = checked(eval_blasphemy(
        &xml_main(2, &[(1, &spark), (1, &blasp_two)]),
        0.,
    ));
    for active_idx in [2u8, 3] {
        let r_two_child = checked(eval_blasphemy(
            &xml_main(2, &[(1, &spark), (active_idx, &blasp_two)]),
            0.,
        ));
        approx(r_two_child.metrics[&FreezeDuration], 4.0);
        approx(r_two_child.metrics[&ShockDuration], 8.0);
        approx(
            r_two_child.metrics[&FreezeDuration],
            r_two_host.metrics[&FreezeDuration],
        );
        approx(
            r_two_child.metrics[&ShockDuration],
            r_two_host.metrics[&ShockDuration],
        );
        assert_eq!(r_two_child.skill_use.get("mana_cost"), None);
        assert_eq!(r_two_child.buff_stats, r_two_host.buff_stats);
        assert_eq!(
            r_two_child.coverage_gate.unsupported,
            r_two_host.coverage_gate.unsupported
        );
    }
    let bd50_bad = bd50 + &gem_xml("SupportMeatShieldPlayerTwo", 1);
    let r_bd50_bad = eval_group(&xml_main(2, &[(1, &spark), (1, &bd50_bad)]));
    assert_reason(&r_bd50_bad, "inapplicable_support");
    let r_bd50_bad_child = eval_group(&xml_main(2, &[(1, &spark), (3, &bd50_bad)]));
    assert!(!r_bd50_bad_child.complete);

    // 5. Unknown support in a selected multi-active group is reported by `resolve_linked_supports`
    //    without a duplicate `secondary_support:*` entry from `attach_group_buff_supports`.
    let bd42_unk = bd42 + &gem_xml("SupportNonexistentFooPlayer", 1);
    let r_bd42_unk_sel = eval_group(&xml_main(2, &[(1, &spark), (1, &bd42_unk)]));
    assert!(r_bd42_unk_sel.coverage_gate.unsupported.iter().any(|u| {
        u.instance_id.0.starts_with("linked_support:")
            && u.stat_id == "SupportNonexistentFooPlayer"
            && u.reason == "unknown_linked_support"
    }));
    assert!(!r_bd42_unk_sel.coverage_gate.unsupported.iter().any(|u| {
        u.instance_id.0.starts_with("secondary_support:")
            && u.stat_id == "SupportNonexistentFooPlayer"
    }));
    let r_bd42_unk_other = eval_group(&xml_main(1, &[(1, &spark), (1, &bd42_unk)]));
    assert!(r_bd42_unk_other.coverage_gate.unsupported.iter().any(|u| {
        u.instance_id.0.starts_with("secondary_support:")
            && u.stat_id == "SupportNonexistentFooPlayer"
            && u.reason == "unknown_linked_support"
    }));

    // 6. Manual `BuildSpec` attaching the same `grants_player_buff` support on both `linked_supports`
    //    and `active_buff_supports` deduplicates via shared `global_supports` (never doubles LifeRegen).
    let mut manual_same_host = BuildSpec {
        base_life: 1000.,
        skill_level: Some(level_20("EnduringLegacyReservationPlayer")),
        linked_supports: vec!["SupportVitalityPlayerTwo".into()],
        active_buffs: vec![level_20("DreadBannerReservationPlayer")],
        meta_links: [(
            "DreadBannerReservationPlayer".into(),
            level_20("EnduringLegacyReservationPlayer"),
        )]
        .into(),
        ..Default::default()
    };
    link_buff(
        &mut manual_same_host,
        "DreadBannerReservationPlayer",
        "SupportVitalityPlayerTwo",
    );
    let r_same = checked(eval_pack(&imp.pack, manual_same_host, &[LifeRegen]));
    approx(r_same.metrics[&LifeRegen], 20.);

    let mut manual_diff_host = BuildSpec {
        base_life: 1000.,
        skill_level: Some(level_20("EnduringLegacyReservationPlayer")),
        linked_supports: vec!["SupportVitalityPlayerTwo".into()],
        active_buffs: vec![level_20("WindDancerPlayer")],
        ..Default::default()
    };
    link_buff(
        &mut manual_diff_host,
        "WindDancerPlayer",
        "SupportVitalityPlayerTwo",
    );
    let r_diff = eval_pack(&imp.pack, manual_diff_host, &[LifeRegen]);
    approx(r_diff.metrics[&LifeRegen], 20.);
    assert_reason(&r_diff, "duplicate_global_support");
}

#[test]
fn multi_active_web_group_normalization_matches_core_rpn_and_preserves_candidate_checks() {
    let imp = imports();
    let spark = gem_xml("SparkPlayer", 20);
    let xml_main = |main_group: usize, groups: &[(u8, &str)]| -> String {
        let skills: String = groups
            .iter()
            .map(|(main, gems)| {
                format!(r#"<Skill enabled="true" mainActiveSkill="{main}">{gems}</Skill>"#)
            })
            .collect();
        format!(
            r#"<PathOfBuilding2><Build level="90" className="Witch" mainSocketGroup="{main_group}"/><Skills activeSkillSet="1"><SkillSet id="1">{skills}</SkillSet></Skills></PathOfBuilding2>"#
        )
    };

    // Counterexample 1: Arc + Spark + Arcane Surge + Prolonged Duration (`seconds_since_supported_mana_threshold = 9`).
    // Arcane Surge adds `Duration` in RPN round 2 so Prolonged Duration stays active on Arc.
    let arc_spark = gem_xml("ArcPlayer", 20)
        + &gem_xml("SparkPlayer", 20)
        + &gem_xml("SupportArcaneSurgePlayer", 1)
        + &gem_xml("ProlongedDurationSupportPlayer", 1);
    let mut xml_arc = imp.build(&xml_main(1, &[(1, &arc_spark)]));
    xml_arc.scenario.apply_crit_average = false;
    xml_arc
        .scenario
        .vars
        .insert(ScenarioVar::SecondsSinceSupportedManaThreshold, 9.0);
    let r_xml_arc = checked(imp.eval(xml_arc.clone(), &[CombinedDps]));

    let mut arc_no_prolonged = xml_arc.clone();
    arc_no_prolonged
        .linked_supports
        .retain(|s| s != "ProlongedDurationSupportPlayer");
    arc_no_prolonged
        .linked_support_levels
        .retain(|(s, _)| s != "ProlongedDurationSupportPlayer");
    let r_arc_no_prolonged = checked(imp.eval(arc_no_prolonged, &[CombinedDps]));
    assert!(
        r_xml_arc.metrics[&CombinedDps] > r_arc_no_prolonged.metrics[&CombinedDps] + 20.0,
        "ProlongedDuration must keep Arcane Surge active at t=9s: with={} without={}",
        r_xml_arc.metrics[&CombinedDps],
        r_arc_no_prolonged.metrics[&CombinedDps]
    );

    // Simulated Web re-selection carries full group supports + `linked_group_actives`.
    let mut web_arc = xml_arc.clone();
    web_arc.linked_supports = vec![
        "SupportArcaneSurgePlayer".into(),
        "ProlongedDurationSupportPlayer".into(),
    ];
    web_arc.linked_support_levels.clear();
    web_arc.linked_group_actives = vec!["ArcPlayer".into(), "SparkPlayer".into()];
    let sess_web_arc = imp.session(web_arc.clone());
    assert_eq!(
        sess_web_arc.build().linked_supports,
        xml_arc.linked_supports
    );
    assert!(sess_web_arc.build().linked_group_actives.is_empty());
    let r_web_arc = checked(sess_web_arc.eval(&[CombinedDps]));
    approx(
        r_web_arc.metrics[&CombinedDps],
        r_xml_arc.metrics[&CombinedDps],
    );
    assert_eq!(r_web_arc.coverage_gate, r_xml_arc.coverage_gate);

    // `eval_batch([SetSkillGroup])` from another baseline group must match 100%.
    let mut base_spark = imp.build(&xml_main(2, &[(1, &arc_spark), (1, &spark)]));
    base_spark.scenario.apply_crit_average = false;
    base_spark
        .scenario
        .vars
        .insert(ScenarioVar::SecondsSinceSupportedManaThreshold, 9.0);
    let sess_base = imp.session(base_spark);
    let patch_arc = BuildPatch::SetSkillGroup {
        skill_level: level_20("ArcPlayer"),
        skill_parent: None,
        trigger_group: None,
        skill_quality: 0,
        skill_corrupted: false,
        skill_detached_from_meta: false,
        skill_set_index: 0,
        linked_supports: vec![
            "SupportArcaneSurgePlayer".into(),
            "ProlongedDurationSupportPlayer".into(),
        ],
        linked_support_levels: vec![],
        linked_group_actives: vec!["ArcPlayer".into(), "SparkPlayer".into()],
        linked_group_active_gems: vec![],
        edit_active_group: false,
        active_minion: None,
        has_squire: false,
    };
    let batch_arc = sess_base
        .eval_batch(&[vec![patch_arc]], &[CombinedDps])
        .unwrap();
    assert_eq!(batch_arc.complete, [true]);
    assert_eq!(batch_arc.unsupported_counts, [0]);
    approx(batch_arc.metric(0, 0), r_xml_arc.metrics[&CombinedDps]);

    // Session::init already cleared `linked_group_actives`, so testing inapplicable candidates via
    // `LinkSupport` must fail closed instead of silently filtering them out.
    let r_cand_bad = sess_web_arc.eval_patched(
        &[BuildPatch::LinkSupport {
            id: "SupportAncestralAidPlayer".into(),
            buffs: vec![],
        }],
        &[CombinedDps],
    );
    assert_reason(&r_cand_bad, "inapplicable_support");

    // Counterexample 2: Arc + Raise Zombie + SupportAncestralAidPlayer (`ignore_minion_types = true`).
    // Neither Arc nor Raise Zombie claims Ancestral Aid, so Core keeps it fail-closed everywhere.
    let arc_zombie = gem_xml("ArcPlayer", 20)
        + &gem_xml("RaiseZombiePlayer", 20)
        + &gem_xml("SupportAncestralAidPlayer", 1);
    let mut xml_az = imp.build(&xml_main(1, &[(1, &arc_zombie)]));
    xml_az.scenario.apply_crit_average = false;
    let r_xml_az = imp.eval(xml_az.clone(), &[CombinedDps]);
    assert_reason(&r_xml_az, "inapplicable_support");

    let mut web_az = xml_az.clone();
    web_az.linked_supports = vec!["SupportAncestralAidPlayer".into()];
    web_az.linked_support_levels.clear();
    web_az.linked_group_actives = vec!["ArcPlayer".into(), "RaiseZombiePlayer".into()];
    let sess_web_az = imp.session(web_az);
    assert_eq!(sess_web_az.build().linked_supports, xml_az.linked_supports);
    let r_web_az = sess_web_az.eval(&[CombinedDps]);
    assert!(!r_web_az.complete);
    approx(
        r_web_az.metrics[&CombinedDps],
        r_xml_az.metrics[&CombinedDps],
    );
    assert_eq!(
        r_web_az.coverage_gate.unsupported,
        r_xml_az.coverage_gate.unsupported
    );

    let patch_az = BuildPatch::SetSkillGroup {
        skill_level: level_20("ArcPlayer"),
        skill_parent: None,
        trigger_group: None,
        skill_quality: 0,
        skill_corrupted: false,
        skill_detached_from_meta: false,
        skill_set_index: 0,
        linked_supports: vec!["SupportAncestralAidPlayer".into()],
        linked_support_levels: vec![],
        linked_group_actives: vec!["ArcPlayer".into(), "RaiseZombiePlayer".into()],
        linked_group_active_gems: vec![],
        edit_active_group: false,
        active_minion: None,
        has_squire: false,
    };
    let batch_az = sess_base
        .eval_batch(&[vec![patch_az]], &[CombinedDps])
        .unwrap();
    assert_eq!(batch_az.complete, [false]);
    assert_eq!(
        batch_az.unsupported_counts,
        [r_xml_az.coverage_gate.unsupported.len() + r_xml_az.coverage_gate.ambiguous.len()]
    );
    assert_eq!(
        batch_az.excluded_counts,
        [r_xml_az.coverage_gate.excluded.len()]
    );
    approx(batch_az.metric(0, 0), r_xml_az.metrics[&CombinedDps]);

    // Buff group normalization (`buff_group_actives`) + `export_build_code` hygiene:
    // Web sends unfiltered supports + `buff_group_actives`; Core normalizes identically to XML
    // import and never leaks `linked_group_actives` or `buff_group_actives` into `<PoBR>`.
    let wolf_curse = gem_xml("WerewolfPackPlayer", 20)
        + &gem_xml("ElementalWeaknessPlayer", 20)
        + &gem_xml("SupportMeatShieldPlayerTwo", 1)
        + &gem_xml("SupportHexBloomPlayer", 1);
    let imported = imp.xml(&xml_main(1, &[(1, &arc_spark), (1, &wolf_curse)]));
    let mut web_doc_build = imported.build.clone();
    web_doc_build.linked_supports = vec![
        "SupportArcaneSurgePlayer".into(),
        "ProlongedDurationSupportPlayer".into(),
    ];
    web_doc_build.linked_group_actives = vec!["ArcPlayer".into(), "SparkPlayer".into()];
    web_doc_build.active_buff_supports = vec![
        (
            "WerewolfPackPlayer".into(),
            "SupportMeatShieldPlayerTwo".into(),
        ),
        ("WerewolfPackPlayer".into(), "SupportHexBloomPlayer".into()),
        (
            "ElementalWeaknessPlayer".into(),
            "SupportMeatShieldPlayerTwo".into(),
        ),
        (
            "ElementalWeaknessPlayer".into(),
            "SupportHexBloomPlayer".into(),
        ),
    ];
    web_doc_build.buff_group_actives = [
        (
            "WerewolfPackPlayer".into(),
            vec![
                "WerewolfPackPlayer".into(),
                "ElementalWeaknessPlayer".into(),
            ],
        ),
        (
            "ElementalWeaknessPlayer".into(),
            vec![
                "WerewolfPackPlayer".into(),
                "ElementalWeaknessPlayer".into(),
            ],
        ),
    ]
    .into();
    // The minion alone claims Meat Shield. The duplicate curse has the same effective support.
    let mixed = imported.meta.as_ref().unwrap().skill_groups[1].clone();
    let mut solo = mixed.clone();
    solo.gems.retain(|gem| {
        matches!(
            gem.skill_id.as_str(),
            "ElementalWeaknessPlayer" | "SupportHexBloomPlayer"
        )
    });
    web_doc_build.duplicate_buff_groups.insert(
        "ElementalWeaknessPlayer".into(),
        vec![(1, mixed), (2, solo)],
    );
    let mut different = web_doc_build.clone();
    different
        .duplicate_buff_groups
        .get_mut("ElementalWeaknessPlayer")
        .unwrap()[1]
        .1
        .gems
        .pop();
    assert_rejected_stat(
        &imp.session(different).eval(&[CombinedDps]),
        "conflicting_duplicate_buff",
        "ElementalWeaknessPlayer",
    );
    let sess_buff = imp.session(web_doc_build.clone());
    assert!(sess_buff.build().duplicate_buff_groups.is_empty());
    assert_eq!(
        sess_buff.build().import_unsupported,
        imported.build.import_unsupported
    );
    assert_eq!(
        sess_buff.build().active_buff_supports,
        imported.build.active_buff_supports
    );
    assert!(sess_buff.build().buff_group_actives.is_empty());
    assert!(sess_buff.build().linked_group_actives.is_empty());
    assert!(sess_buff.build().linked_group_supports.is_empty());

    let mut export_doc_build = web_doc_build.clone();
    export_doc_build.scenario.conditions.extend([
        ConditionKey::NotHitRecently,
        ConditionKey::NotCritRecently,
        ConditionKey::NotDodgeRolledRecently,
    ]);
    let exported = imp.export(BuildDocument {
        build: export_doc_build,
        meta: imported.meta.clone().unwrap(),
    });
    let reimported = imp.code(&exported);
    assert!(
        !reimported.meta.as_ref().unwrap().has_native_inputs,
        "export_build_code must normalize multi-active links before diffing so no <PoBR> override is emitted"
    );
    assert_eq!(
        reimported.build.linked_supports,
        imported.build.linked_supports
    );
    assert_eq!(
        reimported.build.active_buff_supports,
        imported.build.active_buff_supports
    );
    assert_eq!(
        reimported.build.linked_group_actives,
        imported.build.linked_group_actives
    );
    assert_eq!(
        reimported.build.linked_group_supports,
        imported.build.linked_group_supports
    );
    assert!(reimported.build.buff_group_actives.is_empty());
    let sess_reimp = imp.session(reimported.build);
    assert!(sess_reimp.build().linked_group_actives.is_empty());
    assert!(sess_reimp.build().linked_group_supports.is_empty());

    // Exporting a single-active synthetic BuildDocument carrying stale `linked_group_supports`
    // must normalize and never leak `linked_group_supports` into `<PoBR>` or re-imported BuildSpec.
    let mut single_doc_build = web_doc_build;
    single_doc_build.base_life = 777.;
    single_doc_build.linked_group_supports = vec![
        ("SupportArcaneSurgePlayer".into(), 1),
        ("ProlongedDurationSupportPlayer".into(), 1),
    ];
    let exported_synth = imp.export(BuildDocument {
        build: single_doc_build,
        meta: pobr_core::BuildMeta::default(),
    });
    let reimported_synth = imp.code(&exported_synth);
    assert!(reimported_synth.meta.as_ref().unwrap().has_native_inputs);
    assert!(reimported_synth.build.linked_group_actives.is_empty());
    assert!(reimported_synth.build.linked_group_supports.is_empty());

    // Incremental `LinkSupport` / `RemoveLinkedSupport` on multi-active groups must preserve and
    // recompute `GroupRpn` context while keeping newly added inapplicable candidates fail-closed.
    let arc_spark_prolonged = gem_xml("ArcPlayer", 20)
        + &gem_xml("SparkPlayer", 20)
        + &gem_xml("ProlongedDurationSupportPlayer", 1);
    let mut xml_prolonged = imp.build(&xml_main(1, &[(1, &arc_spark_prolonged)]));
    xml_prolonged.scenario.apply_crit_average = false;
    xml_prolonged
        .scenario
        .vars
        .insert(ScenarioVar::SecondsSinceSupportedManaThreshold, 9.0);
    assert!(xml_prolonged.linked_supports.is_empty());
    assert_eq!(
        xml_prolonged.linked_group_actives,
        vec!["ArcPlayer", "SparkPlayer"]
    );
    assert_eq!(
        xml_prolonged.linked_group_supports,
        vec![("ProlongedDurationSupportPlayer".into(), 1)]
    );
    let mut sess_prolonged = imp.session(xml_prolonged);
    assert!(sess_prolonged.build().linked_supports.is_empty());
    assert!(sess_prolonged.build().linked_group_actives.is_empty());
    assert!(sess_prolonged.build().linked_group_supports.is_empty());
    let r_base_prolonged = checked(sess_prolonged.eval(&[CombinedDps]));
    approx(
        r_base_prolonged.metrics[&CombinedDps],
        r_arc_no_prolonged.metrics[&CombinedDps],
    );

    let link_surge = BuildPatch::LinkSupport {
        id: "SupportArcaneSurgePlayer".into(),
        buffs: vec![],
    };
    let r_patched_surge =
        checked(sess_prolonged.eval_patched(std::slice::from_ref(&link_surge), &[CombinedDps]));
    approx(
        r_patched_surge.metrics[&CombinedDps],
        r_xml_arc.metrics[&CombinedDps],
    );
    let batch_surge = sess_prolonged
        .eval_batch(&[vec![link_surge.clone()]], &[CombinedDps])
        .unwrap();
    assert_eq!(batch_surge.complete, [true]);
    assert_eq!(batch_surge.unsupported_counts, [0]);
    approx(batch_surge.metric(0, 0), r_xml_arc.metrics[&CombinedDps]);

    // Fail-closed candidate guard on `Arc + Spark + ProlongedDuration` and `Arc + ElementalWeakness`.
    let r_bad_ancestral = sess_prolonged.eval_patched(
        &[BuildPatch::LinkSupport {
            id: "SupportAncestralAidPlayer".into(),
            buffs: vec![],
        }],
        &[CombinedDps],
    );
    assert_reason(&r_bad_ancestral, "inapplicable_support");

    let arc_ew = gem_xml("ArcPlayer", 20) + &gem_xml("ElementalWeaknessPlayer", 20);
    let mut b_arc_ew = imp.build(&xml_main(1, &[(1, &arc_ew)]));
    b_arc_ew.scenario.apply_crit_average = false;
    let sess_arc_ew = imp.session(b_arc_ew);
    let r_bad_hex = sess_arc_ew.eval_patched(
        &[BuildPatch::LinkSupport {
            id: "SupportHexBloomPlayer".into(),
            buffs: vec![],
        }],
        &[CombinedDps],
    );
    assert_reason(&r_bad_hex, "inapplicable_support");

    // Even when `SupportHexBloomPlayer` is already socketed for sibling `ElementalWeaknessPlayer`,
    // explicitly testing `LinkSupport("SupportHexBloomPlayer")` on `ArcPlayer` must fail closed.
    let arc_ew_hex = arc_ew + &gem_xml("SupportHexBloomPlayer", 1);
    let mut b_arc_ew_hex = imp.build(&xml_main(1, &[(1, &arc_ew_hex)]));
    b_arc_ew_hex.scenario.apply_crit_average = false;
    let sess_arc_ew_hex = imp.session(b_arc_ew_hex);
    assert!(sess_arc_ew_hex.build().linked_supports.is_empty());
    let r_bad_hex_existing = sess_arc_ew_hex.eval_patched(
        &[BuildPatch::LinkSupport {
            id: "SupportHexBloomPlayer".into(),
            buffs: vec![],
        }],
        &[CombinedDps],
    );
    assert_reason(&r_bad_hex_existing, "inapplicable_support");

    // Stateful `apply_patch(LinkSupport)` followed by reverse `RemoveLinkedSupport`:
    // unlocking ProlongedDuration gives full 322 DPS; removing ArcaneSurge routes ProlongedDuration
    // back to sibling SparkPlayer with zero spurious `inapplicable_support`.
    sess_prolonged.apply_patch(&link_surge);
    let r_stateful_surge = checked(sess_prolonged.eval(&[CombinedDps]));
    approx(
        r_stateful_surge.metrics[&CombinedDps],
        r_xml_arc.metrics[&CombinedDps],
    );
    let rm_surge = BuildPatch::RemoveLinkedSupport {
        id: "SupportArcaneSurgePlayer".into(),
    };
    let batch_rm = sess_prolonged
        .eval_batch(&[vec![rm_surge.clone()]], &[CombinedDps])
        .unwrap();
    assert_eq!(batch_rm.complete, [true]);
    assert_eq!(batch_rm.unsupported_counts, [0]);
    approx(
        batch_rm.metric(0, 0),
        r_arc_no_prolonged.metrics[&CombinedDps],
    );
    sess_prolonged.apply_patch(&rm_surge);
    assert!(sess_prolonged.build().linked_supports.is_empty());
    let r_after_rm = checked(sess_prolonged.eval(&[CombinedDps]));
    approx(
        r_after_rm.metrics[&CombinedDps],
        r_arc_no_prolonged.metrics[&CombinedDps],
    );

    // Removing a sibling-only support in `group_ctx.supports` clears `socketed_supports` in lockstep,
    // and re-linking it restores exactly one `socketed_supports` entry while failing closed on Arc.
    assert_eq!(
        sess_prolonged.build().socketed_supports,
        vec!["ProlongedDurationSupportPlayer"]
    );
    sess_prolonged.apply_patch(&BuildPatch::RemoveLinkedSupport {
        id: "ProlongedDurationSupportPlayer".into(),
    });
    assert!(sess_prolonged.build().socketed_supports.is_empty());
    assert!(sess_prolonged.build().linked_supports.is_empty());
    sess_prolonged.apply_patch(&BuildPatch::LinkSupport {
        id: "ProlongedDurationSupportPlayer".into(),
        buffs: vec![],
    });
    assert_eq!(
        sess_prolonged.build().socketed_supports,
        vec!["ProlongedDurationSupportPlayer"]
    );
    assert_eq!(
        sess_prolonged.build().linked_supports,
        vec!["ProlongedDurationSupportPlayer"]
    );
    assert_reason(&sess_prolonged.eval(&[CombinedDps]), "inapplicable_support");

    // Reverse directly from XML-imported `Arc + Spark + ArcaneSurge + ProlongedDuration`.
    let mut sess_xml_arc = imp.session(xml_arc);
    let r_xml_rm =
        checked(sess_xml_arc.eval_patched(std::slice::from_ref(&rm_surge), &[CombinedDps]));
    approx(
        r_xml_rm.metrics[&CombinedDps],
        r_arc_no_prolonged.metrics[&CombinedDps],
    );
    sess_xml_arc.apply_patch(&rm_surge);
    assert!(sess_xml_arc.build().linked_supports.is_empty());
    let r_xml_rm_stateful = checked(sess_xml_arc.eval(&[CombinedDps]));
    approx(
        r_xml_rm_stateful.metrics[&CombinedDps],
        r_arc_no_prolonged.metrics[&CombinedDps],
    );

    // Safety guard: stale `linked_group_actives` not containing the active skill must not filter.
    let mut stale = imp.build(&xml_main(1, &[(1, &gem_xml("ArcPlayer", 20))]));
    stale.linked_supports = vec!["SupportHexBloomPlayer".into()];
    stale.linked_group_actives = vec!["SparkPlayer".into(), "ElementalWeaknessPlayer".into()];
    let r_stale = imp.eval(stale, &[CombinedDps]);
    assert_reason(&r_stale, "inapplicable_support");
}

#[test]
fn remove_linked_support_and_set_skill_group_clear_pack_minion_last_support() {
    let imp = imports();
    const WOLF_COMPANION: &str = "Metadata/Monsters/Wolves/WolfCompanionPlayerSummoned";
    let wolf_gem = format!(
        r#"<Gem skillId="WolfPackPlayer" level="20" skillMinion="{WOLF_COMPANION}" skillMinionSkill="1" enabled="true"/>"#
    );
    let sibling_pack =
        gem_xml("WerewolfPackPlayer", 20) + &gem_xml("SupportMinionMasteryPlayer", 1);
    let build_wolf_xml = |supports: &[&str]| -> String {
        let sups: String = supports.iter().map(|s| gem_xml(s, 1)).collect();
        let wolf_group = format!("{wolf_gem}{sups}");
        build_xml(
            90,
            "Witch",
            &[&skill_set_xml(1, &[&wolf_group, &sibling_pack])],
        )
    };

    // Single-support WolfPackPlayer + sibling WerewolfPackPlayer sharing SupportMinionMasteryPlayer.
    let b_one = imp.build(&build_wolf_xml(&["SupportMinionMasteryPlayer"]));
    let b_zero = imp.build(&build_wolf_xml(&[]));
    let r_one = checked(imp.eval(b_one.clone(), &[MinionMaxLife, MinionDps]));
    let r_zero = checked(imp.eval(b_zero, &[MinionMaxLife, MinionDps]));
    assert!(r_one.metrics[&MinionMaxLife] > r_zero.metrics[&MinionMaxLife] + 100.0);
    assert!(r_one.metrics[&MinionDps] > r_zero.metrics[&MinionDps] + 10.0);

    let rm_mastery = BuildPatch::RemoveLinkedSupport {
        id: "SupportMinionMasteryPlayer".into(),
    };
    let mut sess = imp.session(b_one.clone());
    let batch = sess
        .eval_batch(&[vec![rm_mastery.clone()]], &[MinionMaxLife, MinionDps])
        .unwrap();
    assert_eq!(batch.complete, [true]);
    approx(batch.metric(0, 0), r_zero.metrics[&MinionMaxLife]);
    approx(batch.metric(0, 1), r_zero.metrics[&MinionDps]);

    sess.apply_patch(&rm_mastery);
    assert!(sess.build().linked_supports.is_empty());
    assert!(
        sess.build().active_buff_supports.contains(&(
            "WerewolfPackPlayer".into(),
            "SupportMinionMasteryPlayer".into()
        )),
        "removing main skill support must preserve sibling group's same-named support"
    );
    let r_after = checked(sess.eval(&[MinionMaxLife, MinionDps]));
    approx(
        r_after.metrics[&MinionMaxLife],
        r_zero.metrics[&MinionMaxLife],
    );
    approx(r_after.metrics[&MinionDps], r_zero.metrics[&MinionDps]);
    approx(
        r_after.buff_stats["WerewolfPackPlayer"]["minion_max_life"],
        r_one.buff_stats["WerewolfPackPlayer"]["minion_max_life"],
    );

    // Explicit empty `SetSkillGroup` on WolfPackPlayer must also clear its supports instead of
    // resurrecting them from `active_buff_supports`.
    let sess_set = imp.session(b_one);
    let r_set_empty = checked(sess_set.eval_patched(
        &[BuildPatch::SetSkillGroup {
            skill_level: level_20("WolfPackPlayer"),
            skill_parent: None,
            trigger_group: None,
            skill_quality: 0,
            skill_corrupted: false,
            skill_detached_from_meta: false,
            skill_set_index: 0,
            linked_supports: vec![],
            linked_support_levels: vec![],
            linked_group_actives: vec![],
            linked_group_active_gems: vec![],
            edit_active_group: true,
            active_minion: Some((WOLF_COMPANION.into(), 20, 1)),
            has_squire: false,
        }],
        &[MinionMaxLife, MinionDps],
    ));
    approx(
        r_set_empty.metrics[&MinionMaxLife],
        r_zero.metrics[&MinionMaxLife],
    );
    approx(r_set_empty.metrics[&MinionDps], r_zero.metrics[&MinionDps]);
    approx(
        r_set_empty.buff_stats["WerewolfPackPlayer"]["minion_max_life"],
        r_one.buff_stats["WerewolfPackPlayer"]["minion_max_life"],
    );

    // Multi-support WolfPackPlayer: removing one support, then removing the final support, both
    // match fresh XML imports identically.
    let b_two = imp.build(&build_wolf_xml(&[
        "SupportMinionMasteryPlayer",
        "SupportAddedFireDamagePlayer",
    ]));
    let b_fire_only = imp.build(&build_wolf_xml(&["SupportAddedFireDamagePlayer"]));
    let r_fire_only = checked(imp.eval(b_fire_only, &[MinionMaxLife, MinionDps]));
    let mut sess_two = imp.session(b_two);
    sess_two.apply_patch(&rm_mastery);
    let r_step1 = checked(sess_two.eval(&[MinionMaxLife, MinionDps]));
    approx(
        r_step1.metrics[&MinionMaxLife],
        r_fire_only.metrics[&MinionMaxLife],
    );
    approx(r_step1.metrics[&MinionDps], r_fire_only.metrics[&MinionDps]);

    sess_two.apply_patch(&BuildPatch::RemoveLinkedSupport {
        id: "SupportAddedFireDamagePlayer".into(),
    });
    let r_step2 = checked(sess_two.eval(&[MinionMaxLife, MinionDps]));
    approx(
        r_step2.metrics[&MinionMaxLife],
        r_zero.metrics[&MinionMaxLife],
    );
    approx(r_step2.metrics[&MinionDps], r_zero.metrics[&MinionDps]);
}

#[test]
fn set_skill_group_preserves_buff_supports_reports_normalized_links_and_isolates_standalone_curses()
{
    let imp = imports();
    let xml_main = |class: &str, main_group: usize, groups: &[(u8, &str)]| -> String {
        let skills: String = groups
            .iter()
            .map(|(main, gems)| {
                format!(r#"<Skill enabled="true" mainActiveSkill="{main}">{gems}</Skill>"#)
            })
            .collect();
        format!(
            r#"<PathOfBuilding2><Build level="90" className="{class}" mainSocketGroup="{main_group}"/><Skills activeSkillSet="1"><SkillSet id="1">{skills}</SkillSet></Skills></PathOfBuilding2>"#
        )
    };
    let set_group = |skill_id: &str,
                     level: u16,
                     quality: u16,
                     supports: &[&str],
                     actives: &[&str],
                     active_minion: Option<(&str, u16, u8)>,
                     detached: bool| BuildPatch::SetSkillGroup {
        skill_level: (skill_id.into(), level),
        skill_parent: None,
        trigger_group: None,
        skill_quality: quality,
        skill_corrupted: false,
        skill_detached_from_meta: detached,
        skill_set_index: 0,
        linked_supports: supports.iter().map(|&s| s.into()).collect(),
        linked_support_levels: vec![],
        linked_group_actives: actives.iter().map(|&s| s.into()).collect(),
        linked_group_active_gems: vec![],
        edit_active_group: false,
        active_minion: active_minion.map(|(id, lv, idx)| (id.into(), lv, idx)),
        has_squire: false,
    };

    // 1a. `projects_buff() == false` secondary-effect skill (`WolfPouncePlayer` + `SupportMarkForDeathPlayer`):
    //     `eval_batch([SetSkillGroup(WolfPouncePlayer)])` from `WolfShredPlayer` matches XML `mainSocketGroup=2`.
    let shred = gem_xml("WolfShredPlayer", 20);
    let pounce = gem_xml("WolfPouncePlayer", 20) + &gem_xml("SupportMarkForDeathPlayer", 1);
    let prep_pounce = |main_group: usize| {
        let mut b = imp.build(&xml_main("Druid", main_group, &[(1, &shred), (1, &pounce)]));
        b.weapons = vec![main_hand(100., 1.5, 5.)];
        b.scenario.apply_crit_average = false;
        b.scenario.active_mark = Some("WolfPounceMarkPlayer".into());
        set_var(&mut b, ScenarioVar::MarkedTargetEnemies, 8.);
        b
    };
    let r_pounce_xml = imp.eval(prep_pounce(2), &[MainHandAvgHit, ArmourBreakAmount]);
    approx(r_pounce_xml.metrics[&ArmourBreakAmount], 130.);
    let sess_shred = imp.session(prep_pounce(1));
    let patch_pounce = set_group(
        "WolfPouncePlayer",
        20,
        0,
        &["SupportMarkForDeathPlayer"],
        &[],
        None,
        false,
    );
    let batch_pounce = sess_shred
        .eval_batch(
            &[vec![patch_pounce.clone()]],
            &[MainHandAvgHit, ArmourBreakAmount],
        )
        .unwrap();
    approx(
        batch_pounce.metric(0, 0),
        r_pounce_xml.metrics[&MainHandAvgHit],
    );
    approx(
        batch_pounce.metric(0, 1),
        r_pounce_xml.metrics[&ArmourBreakAmount],
    );
    assert_eq!(
        batch_pounce.unsupported_counts,
        [
            r_pounce_xml.coverage_gate.unsupported.len()
                + r_pounce_xml.coverage_gate.ambiguous.len()
        ]
    );
    assert_eq!(
        batch_pounce.excluded_counts,
        [r_pounce_xml.coverage_gate.excluded.len()]
    );
    let r_pounce_patch =
        sess_shred.eval_patched(&[patch_pounce], &[MainHandAvgHit, ArmourBreakAmount]);
    approx(r_pounce_patch.metrics[&ArmourBreakAmount], 130.);
    assert_eq!(r_pounce_patch.buff_stats, r_pounce_xml.buff_stats);
    assert_eq!(r_pounce_patch.coverage_gate, r_pounce_xml.coverage_gate);

    // 1b. `projects_buff() == false` self-cast curse (`DespairPlayer` + `SupportRitualisticCursePlayer`):
    //     `eval_batch` / `eval_patched` with `SetSkillGroup(DespairPlayer)` must keep its buff supports.
    let arc = gem_xml("ArcPlayer", 20);
    let despair = gem_xml("DespairPlayer", 20) + &gem_xml("SupportRitualisticCursePlayer", 1);
    let b_arc_despair = imp.build(&xml_main("Witch", 1, &[(1, &arc), (1, &despair)]));
    let sess_arc = imp.session(b_arc_despair);
    let r_arc_base = checked(sess_arc.eval(&[CombinedDps]));
    assert!(r_arc_base.buff_stats["DespairPlayer"]["area_mult"] > 100.);
    assert!(r_arc_base.buff_stats["DespairPlayer"]["curse_delay_mult"] > 100.);
    let patch_despair = set_group(
        "DespairPlayer",
        20,
        0,
        &["SupportRitualisticCursePlayer"],
        &[],
        None,
        false,
    );
    let batch_despair = sess_arc
        .eval_batch(&[vec![patch_despair.clone()]], &[CombinedDps])
        .unwrap();
    let r_despair_patch = sess_arc.eval_patched(&[patch_despair], &[CombinedDps]);
    approx(
        batch_despair.metric(0, 0),
        r_despair_patch.metrics[&CombinedDps],
    );
    assert_eq!(
        r_despair_patch.buff_stats["DespairPlayer"],
        r_arc_base.buff_stats["DespairPlayer"]
    );

    // 1c. Stateful `Session`: `SetSkillGroup` on `projects_buff()` writes normalized supports back
    //     into `active_buff_supports` (surviving later switches) and explicit empty clears them.
    let wind = gem_xml("WindDancerPlayer", 20);
    let mut b_stateful = imp.build(&xml_main("Witch", 1, &[(1, &arc), (1, &wind)]));
    b_stateful.class_name.clear();
    b_stateful.base_life = 1000.;
    let edit_group =
        |skill_id: &str, level: u16, supports: &[&str], active_minion: Option<(&str, u16, u8)>| {
            let mut patch = set_group(skill_id, level, 0, supports, &[], active_minion, false);
            if let BuildPatch::SetSkillGroup {
                edit_active_group, ..
            } = &mut patch
            {
                *edit_active_group = true;
            }
            patch
        };
    let mut sess_stateful = imp.session(b_stateful);
    sess_stateful.apply_patch(&edit_group(
        "WindDancerPlayer",
        20,
        &["SupportVitalityPlayerTwo"],
        None,
    ));
    approx(
        checked(sess_stateful.eval(&[LifeRegen])).metrics[&LifeRegen],
        20.,
    );
    sess_stateful.apply_patch(&set_group("ArcPlayer", 20, 0, &[], &[], None, false));
    approx(
        checked(sess_stateful.eval(&[LifeRegen])).metrics[&LifeRegen],
        20.,
    );
    sess_stateful.apply_patch(&edit_group("WindDancerPlayer", 20, &[], None));
    approx(
        checked(sess_stateful.eval(&[LifeRegen])).metrics[&LifeRegen],
        0.,
    );
    sess_stateful.apply_patch(&set_group("ArcPlayer", 20, 0, &[], &[], None, false));
    approx(
        checked(sess_stateful.eval(&[LifeRegen])).metrics[&LifeRegen],
        0.,
    );

    // Also verify `WolfPackPlayer` (pack minion `projects_buff() == true`) preserves and clears cleanly.
    const WOLF_COMPANION: &str = "Metadata/Monsters/Wolves/WolfCompanionPlayerSummoned";
    let wolf_pack = format!(
        r#"<Gem skillId="WolfPackPlayer" level="20" skillMinion="{WOLF_COMPANION}" skillMinionSkill="1" enabled="true"/>"#
    );
    let mut sess_wolf =
        imp.session(imp.build(&xml_main("Witch", 1, &[(1, &arc), (1, &wolf_pack)])));
    let base_wolf_life =
        checked(sess_wolf.eval(&[CombinedDps])).buff_stats["WolfPackPlayer"]["minion_max_life"];
    sess_wolf.apply_patch(&edit_group(
        "WolfPackPlayer",
        20,
        &["SupportMinionMasteryPlayer"],
        Some((WOLF_COMPANION, 20, 1)),
    ));
    sess_wolf.apply_patch(&set_group("ArcPlayer", 20, 0, &[], &[], None, false));
    let boosted_wolf_life =
        checked(sess_wolf.eval(&[CombinedDps])).buff_stats["WolfPackPlayer"]["minion_max_life"];
    assert!(
        boosted_wolf_life > base_wolf_life + 100.,
        "WolfPackPlayer buff support must survive switching to Arc: base={base_wolf_life} boosted={boosted_wolf_life}"
    );
    sess_wolf.apply_patch(&edit_group(
        "WolfPackPlayer",
        20,
        &[],
        Some((WOLF_COMPANION, 20, 1)),
    ));
    approx(
        checked(sess_wolf.eval(&[MinionMaxLife])).metrics[&MinionMaxLife],
        base_wolf_life,
    );

    // `LinkSupport` on unlinked `WolfPackPlayer` must also sync into `active_buff_supports` so
    // switching away to `CometPlayer` preserves the exact boosted life of a fresh import.
    let comet = gem_xml("CometPlayer", 20);
    let wolf_with_mastery = wolf_pack.clone() + &gem_xml("SupportMinionMasteryPlayer", 1);
    let r_wolf_fresh = checked(imp.eval(
        imp.build(&xml_main(
            "Witch",
            2,
            &[(1, &wolf_with_mastery), (1, &comet)],
        )),
        &[CombinedDps],
    ));
    let expected_wolf_life = r_wolf_fresh.buff_stats["WolfPackPlayer"]["minion_max_life"];
    let mut sess_wolf_link =
        imp.session(imp.build(&xml_main("Witch", 1, &[(1, &wolf_pack), (1, &comet)])));
    let r_wolf_before = checked(sess_wolf_link.eval(&[MinionMaxLife]));
    assert!(expected_wolf_life > r_wolf_before.metrics[&MinionMaxLife] + 100.);
    sess_wolf_link.apply_patch(&BuildPatch::LinkSupport {
        id: "SupportMinionMasteryPlayer".into(),
        buffs: vec![],
    });
    let r_wolf_linked = checked(sess_wolf_link.eval(&[MinionMaxLife]));
    approx(r_wolf_linked.metrics[&MinionMaxLife], expected_wolf_life);
    sess_wolf_link.apply_patch(&set_group("CometPlayer", 20, 0, &[], &[], None, false));
    let r_comet_after = checked(sess_wolf_link.eval(&[CombinedDps]));
    approx(
        r_comet_after.buff_stats["WolfPackPlayer"]["minion_max_life"],
        expected_wolf_life,
    );

    // `LinkSupport { id, buffs: [main_id, ...] }` targeting an active `projects_buff()` main skill
    // must sync `linked_supports`, run `GroupRpn` / `sync_projected_buff_supports`, preserve other
    // buff targets, fail closed on inapplicable candidates, and avoid duplicating `socketed_supports`.
    let link_buff = |id: &str, buffs: &[&str]| BuildPatch::LinkSupport {
        id: id.into(),
        buffs: buffs.iter().map(|&b| b.into()).collect(),
    };

    // Single-active `WindDancerPlayer`: valid support works and persists after switching away,
    // additional non-main buff targets stay recorded, and invalid candidates fail closed.
    let herald = gem_xml("HeraldOfIcePlayer", 20);
    let arc_surge = gem_xml("ArcPlayer", 20) + &gem_xml("SupportArcaneSurgePlayer", 1);
    let mut b_wind_buff = imp.build(&xml_main(
        "Witch",
        1,
        &[(1, &wind), (1, &herald), (1, &arc_surge)],
    ));
    b_wind_buff.class_name.clear();
    b_wind_buff.base_life = 1000.;
    let mut sess_wind_buff = imp.session(b_wind_buff);
    for bad in ["SupportAncestralAidPlayer", "SupportHexBloomPlayer"] {
        let rep =
            sess_wind_buff.eval_patched(&[link_buff(bad, &["WindDancerPlayer"])], &[LifeRegen]);
        let rep_empty = sess_wind_buff.eval_patched(&[link_buff(bad, &[])], &[LifeRegen]);
        assert!(!rep.complete);
        assert_reason(&rep, "unmodeled_buff_support");
        assert_eq!(
            rep.coverage_gate.unsupported,
            rep_empty.coverage_gate.unsupported
        );
    }
    sess_wind_buff.apply_patch(&link_buff(
        "SupportVitalityPlayerTwo",
        &["WindDancerPlayer"],
    ));
    assert_eq!(
        sess_wind_buff.build().linked_supports,
        vec!["SupportVitalityPlayerTwo"]
    );
    assert_eq!(
        sess_wind_buff.build().socketed_supports,
        vec!["SupportArcaneSurgePlayer", "SupportVitalityPlayerTwo"]
    );
    sess_wind_buff.apply_patch(&link_buff(
        "SupportVitalityPlayerTwo",
        &["WindDancerPlayer"],
    ));
    assert_eq!(
        sess_wind_buff.build().socketed_supports,
        vec!["SupportArcaneSurgePlayer", "SupportVitalityPlayerTwo"]
    );
    sess_wind_buff.apply_patch(&link_buff(
        "SupportMagnifiedAreaPlayerTwo",
        &["WindDancerPlayer", "HeraldOfIcePlayer"],
    ));
    assert_eq!(
        sess_wind_buff.build().linked_supports,
        vec!["SupportVitalityPlayerTwo", "SupportMagnifiedAreaPlayerTwo"]
    );
    assert!(sess_wind_buff.build().active_buff_supports.contains(&(
        "HeraldOfIcePlayer".into(),
        "SupportMagnifiedAreaPlayerTwo".into()
    )));
    let r_wind_linked = checked(sess_wind_buff.eval(&[LifeRegen]));
    approx(r_wind_linked.metrics[&LifeRegen], 20.);
    assert!(r_wind_linked.buff_stats["HeraldOfIcePlayer"]["area_mult"] > 100.);
    sess_wind_buff.apply_patch(&set_group("ArcPlayer", 20, 0, &[], &[], None, false));
    let r_wind_after = checked(sess_wind_buff.eval(&[LifeRegen]));
    approx(r_wind_after.metrics[&LifeRegen], 20.);
    assert!(r_wind_after.buff_stats["HeraldOfIcePlayer"]["area_mult"] > 100.);

    // Multi-active `WerewolfPackPlayer + ElementalWeaknessPlayer + SupportHexBloomPlayer`:
    // explicit `buffs: ["WerewolfPackPlayer"]` routes via `GroupRpn`, guards `socketed_supports`
    // against duplicates, fails closed on sibling/inapplicable supports, and persists valid links.
    const WEREWOLF_COMPANION: &str = "Metadata/Monsters/Werewolves/WerewolfCompanionPlayerSummoned";
    let ww_gem = format!(
        r#"<Gem skillId="WerewolfPackPlayer" level="20" skillMinion="{WEREWOLF_COMPANION}" skillMinionSkill="1" enabled="true"/>"#
    );
    let ww_hex =
        ww_gem + &gem_xml("ElementalWeaknessPlayer", 20) + &gem_xml("SupportHexBloomPlayer", 1);
    let mut sess_ww = imp.session(imp.build(&xml_main("Witch", 1, &[(1, &ww_hex), (1, &arc)])));
    assert!(sess_ww.build().linked_supports.is_empty());
    assert_eq!(
        sess_ww.build().socketed_supports,
        vec!["SupportHexBloomPlayer"]
    );
    let base_ww_life = checked(sess_ww.eval(&[MinionMaxLife])).metrics[&MinionMaxLife];
    for bad in ["SupportAncestralAidPlayer", "SupportHexBloomPlayer"] {
        let rep =
            sess_ww.eval_patched(&[link_buff(bad, &["WerewolfPackPlayer"])], &[MinionMaxLife]);
        assert!(!rep.complete);
        assert_reason(&rep, "inapplicable_support");
    }
    let mut sess_ww_dup = sess_ww.clone();
    sess_ww_dup.apply_patch(&link_buff("SupportHexBloomPlayer", &["WerewolfPackPlayer"]));
    assert_eq!(
        sess_ww_dup.build().socketed_supports,
        vec!["SupportHexBloomPlayer"]
    );
    assert_eq!(
        sess_ww_dup.build().linked_supports,
        vec!["SupportHexBloomPlayer"]
    );
    assert_reason(&sess_ww_dup.eval(&[MinionMaxLife]), "inapplicable_support");
    sess_ww.apply_patch(&link_buff(
        "SupportMinionMasteryPlayer",
        &["WerewolfPackPlayer"],
    ));
    assert_eq!(
        sess_ww.build().linked_supports,
        vec!["SupportMinionMasteryPlayer"]
    );
    assert_eq!(
        sess_ww.build().socketed_supports,
        vec!["SupportHexBloomPlayer", "SupportMinionMasteryPlayer"]
    );
    let boosted_ww_life = checked(sess_ww.eval(&[MinionMaxLife])).metrics[&MinionMaxLife];
    assert!(boosted_ww_life > base_ww_life + 100.);
    sess_ww.apply_patch(&set_group("ArcPlayer", 20, 0, &[], &[], None, false));
    approx(
        checked(sess_ww.eval(&[CombinedDps])).buff_stats["WerewolfPackPlayer"]["minion_max_life"],
        boosted_ww_life,
    );

    // Without `active_minion`, `WerewolfPackPlayer` drains to `active_buff_supports` and still
    // fails closed identically to `buffs: []` without duplicating `socketed_supports`.
    let ww_hex_plain = gem_xml("WerewolfPackPlayer", 20)
        + &gem_xml("ElementalWeaknessPlayer", 20)
        + &gem_xml("SupportHexBloomPlayer", 1);
    let sess_ww_plain = imp.session(imp.build(&xml_main("Witch", 1, &[(1, &ww_hex_plain)])));
    for bad in ["SupportAncestralAidPlayer", "SupportHexBloomPlayer"] {
        let rep =
            sess_ww_plain.eval_patched(&[link_buff(bad, &["WerewolfPackPlayer"])], &[CombinedDps]);
        let rep_empty = sess_ww_plain.eval_patched(&[link_buff(bad, &[])], &[CombinedDps]);
        assert!(!rep.complete);
        assert_reason(&rep, "unmodeled_buff_support");
        assert_eq!(
            rep.coverage_gate.unsupported,
            rep_empty.coverage_gate.unsupported
        );
    }

    // Already-1-support `WolfPackPlayer`: `buffs: ["WolfPackPlayer"]` appends to `linked_supports`
    // without losing existing supports, fails closed on invalid supports, and survives group swap.
    let wolf_fire = wolf_pack.clone() + &gem_xml("SupportAddedFireDamagePlayer", 1);
    let wolf_two = wolf_fire.clone() + &gem_xml("SupportMinionMasteryPlayer", 1);
    let expected_wolf_two_life = checked(imp.eval(
        imp.build(&xml_main("Witch", 2, &[(1, &wolf_two), (1, &comet)])),
        &[CombinedDps],
    ))
    .buff_stats["WolfPackPlayer"]["minion_max_life"];
    let mut sess_wolf_one =
        imp.session(imp.build(&xml_main("Witch", 1, &[(1, &wolf_fire), (1, &comet)])));
    assert_eq!(
        sess_wolf_one.build().linked_supports,
        vec!["SupportAddedFireDamagePlayer"]
    );
    assert_eq!(
        sess_wolf_one.build().socketed_supports,
        vec!["SupportAddedFireDamagePlayer"]
    );
    for bad in ["SupportAncestralAidPlayer", "SupportHexBloomPlayer"] {
        let rep =
            sess_wolf_one.eval_patched(&[link_buff(bad, &["WolfPackPlayer"])], &[MinionMaxLife]);
        assert!(!rep.complete);
        assert_reason(&rep, "inapplicable_support");
    }
    sess_wolf_one.apply_patch(&link_buff(
        "SupportAddedFireDamagePlayer",
        &["WolfPackPlayer"],
    ));
    assert_eq!(
        sess_wolf_one.build().socketed_supports,
        vec!["SupportAddedFireDamagePlayer"]
    );
    sess_wolf_one.apply_patch(&link_buff(
        "SupportMinionMasteryPlayer",
        &["WolfPackPlayer"],
    ));
    assert_eq!(
        sess_wolf_one.build().linked_supports,
        vec!["SupportAddedFireDamagePlayer", "SupportMinionMasteryPlayer"]
    );
    assert_eq!(
        sess_wolf_one.build().socketed_supports,
        vec!["SupportAddedFireDamagePlayer", "SupportMinionMasteryPlayer"]
    );
    approx(
        checked(sess_wolf_one.eval(&[MinionMaxLife])).metrics[&MinionMaxLife],
        expected_wolf_two_life,
    );
    sess_wolf_one.apply_patch(&set_group("CometPlayer", 20, 0, &[], &[], None, false));
    approx(
        checked(sess_wolf_one.eval(&[CombinedDps])).buff_stats["WolfPackPlayer"]["minion_max_life"],
        expected_wolf_two_life,
    );

    // 2. `EvalReport.linked_supports` always serializes Core-normalized active-group supports
    //    (captured before `projects_buff` drains them, and emitting `[]` when empty).
    let wolf_curse = gem_xml("WerewolfPackPlayer", 20)
        + &gem_xml("ElementalWeaknessPlayer", 20)
        + &gem_xml("SupportMeatShieldPlayerTwo", 1)
        + &gem_xml("SupportHexBloomPlayer", 1);
    let mut b_wc = imp.build(&xml_main("Witch", 1, &[(1, &wolf_curse)]));
    b_wc.linked_supports = vec![
        "SupportMeatShieldPlayerTwo".into(),
        "SupportHexBloomPlayer".into(),
    ];
    b_wc.linked_group_actives = vec![
        "WerewolfPackPlayer".into(),
        "ElementalWeaknessPlayer".into(),
    ];
    let r_wc = checked(imp.eval(b_wc, &[CombinedDps]));
    assert_eq!(r_wc.linked_supports, vec!["SupportMeatShieldPlayerTwo"]);

    let bd50 = gem_xml("BlasphemyPlayer", 20)
        + &gem_xml("EnfeeblePlayer", 20)
        + &gem_xml("SupportMagnifiedAreaPlayerTwo", 1)
        + &gem_xml("SupportVitalityPlayerTwo", 1);
    let mut b_meta_child = imp.build(&xml_main("Witch", 1, &[(2, &bd50)]));
    b_meta_child.base_life = 1000.;
    b_meta_child.scenario.enemy_level = Some(82);
    b_meta_child.scenario.enemy_hit_damage = Some([1000., 0., 0., 0., 0.]);
    b_meta_child.linked_supports = vec![
        "SupportMagnifiedAreaPlayerTwo".into(),
        "SupportVitalityPlayerTwo".into(),
    ];
    b_meta_child.linked_group_actives = vec!["BlasphemyPlayer".into(), "EnfeeblePlayer".into()];
    let r_meta_child = checked(imp.eval(b_meta_child, &[LifeRegen]));
    assert!(r_meta_child.linked_supports.is_empty());
    let json_meta_child = serde_json::to_value(&r_meta_child).unwrap();
    assert_eq!(json_meta_child["linked_supports"], serde_json::json!([]));

    let mut b_meta_host = imp.build(&xml_main("Witch", 1, &[(1, &bd50)]));
    b_meta_host.base_life = 1000.;
    b_meta_host.scenario.enemy_level = Some(82);
    b_meta_host.scenario.enemy_hit_damage = Some([1000., 0., 0., 0., 0.]);
    b_meta_host.linked_supports = vec![
        "SupportMagnifiedAreaPlayerTwo".into(),
        "SupportVitalityPlayerTwo".into(),
    ];
    b_meta_host.linked_group_actives = vec!["BlasphemyPlayer".into(), "EnfeeblePlayer".into()];
    let r_meta_host = checked(imp.eval(b_meta_host, &[LifeRegen]));
    assert!(r_meta_host.linked_supports.is_empty());
    assert_eq!(
        serde_json::to_value(&r_meta_host).unwrap()["linked_supports"],
        serde_json::json!([])
    );

    // 3. Separate standalone self-cast curse group sharing an ID with a Blasphemy meta child:
    //    selecting Group 2 must NEVER pollute Group 1's Blasphemy aura with Lv20/quality/supports.
    let spark = gem_xml("SparkPlayer", 20);
    let blasp_tc15 = gem_xml("BlasphemyPlayer", 19)
        + &gem_xml("TemporalChainsPlayer", 15)
        + &gem_xml("SupportMagnifiedAreaPlayerTwo", 1);
    let standalone_tc20 =
        r#"<Gem skillId="TemporalChainsPlayer" level="20" quality="20" enabled="true"/>"#
            .to_owned()
            + &gem_xml("SupportRitualisticCursePlayer", 1);
    let eval_dual = |main_group: usize, main_active_g1: u8, extra_spell_lv: f64| {
        let mut b = imp.build(&xml_main(
            "Witch",
            main_group,
            &[
                (main_active_g1, &blasp_tc15),
                (1, &standalone_tc20),
                (1, &spark),
            ],
        ));
        b.scenario.enemy_level = Some(70);
        if extra_spell_lv > 0. {
            b.packets.push(passive_pkt(
                "bonus_spell_lv",
                &[("spell_skill_gem_level_+", extra_spell_lv)],
            ));
        }
        let report = imp.eval(b.clone(), &[FreezeDuration, ShockDuration]);
        (b, report)
    };
    for extra_lv in [0., 2.] {
        let (_, r_spark_base) = eval_dual(3, 1, extra_lv);
        let r_spark_base = checked(r_spark_base);
        let (b_standalone, r_standalone) = eval_dual(2, 1, extra_lv);
        let r_standalone = checked(r_standalone);
        assert!(b_standalone.skill_detached_from_meta);
        assert_eq!(
            b_standalone.linked_supports,
            vec!["SupportRitualisticCursePlayer"]
        );
        assert_eq!(
            r_standalone.linked_supports,
            vec!["SupportRitualisticCursePlayer"]
        );
        let mana_cost = r_standalone
            .skill_use
            .get("mana_cost")
            .copied()
            .expect("standalone self-cast TemporalChains must preserve active cast mana cost");
        if extra_lv == 0. {
            approx(mana_cost, 178.);
            approx(r_standalone.metrics[&FreezeDuration], 4. / 0.85);
        } else {
            assert!(
                mana_cost > 178.,
                "expected scaled lv22 mana cost, got {mana_cost}"
            );
        }
        approx(
            r_standalone.metrics[&FreezeDuration],
            r_spark_base.metrics[&FreezeDuration],
        );
        approx(
            r_standalone.metrics[&ShockDuration],
            r_spark_base.metrics[&ShockDuration],
        );
        assert_eq!(
            r_standalone.buff_stats["TemporalChainsPlayer"],
            r_spark_base.buff_stats["TemporalChainsPlayer"],
            "standalone self-cast TemporalChains must not pollute Blasphemy aura (extra_lv={extra_lv})"
        );
        approx(
            r_standalone.buff_stats["TemporalChainsPlayer"]["curse_delay_mult"],
            100.,
        );
        approx(
            r_standalone.buff_stats["TemporalChainsPlayer"]["area_mult"],
            145.,
        );
        let (b_child, r_child) = eval_dual(1, 2, extra_lv);
        let r_child = checked(r_child);
        assert!(!b_child.skill_detached_from_meta);
        assert!(b_child.linked_supports.is_empty());
        assert!(r_child.linked_supports.is_empty());
        assert_eq!(r_child.skill_use.get("mana_cost"), None);
        assert_eq!(
            r_child.buff_stats["TemporalChainsPlayer"],
            r_spark_base.buff_stats["TemporalChainsPlayer"]
        );
    }
    // Preceding Enfeeble occupying the 1-curse cap: selecting standalone TemporalChains must NOT
    // bypass the curse limit (FreezeDuration stays 4.0s, never 5.333s) while keeping cast cost.
    let enfeeble = gem_xml("EnfeeblePlayer", 20);
    let eval_capped = |main_group: usize| {
        let mut b = imp.build(&xml_main(
            "Witch",
            main_group,
            &[
                (1, &enfeeble),
                (1, &blasp_tc15),
                (1, &standalone_tc20),
                (1, &spark),
            ],
        ));
        b.scenario.enemy_level = Some(70);
        checked(imp.eval(b, &[FreezeDuration, ShockDuration]))
    };
    let r_capped_spark = eval_capped(4);
    let r_capped_standalone = eval_capped(3);
    approx(r_capped_spark.metrics[&FreezeDuration], 4.0);
    approx(r_capped_standalone.metrics[&FreezeDuration], 4.0);
    approx(
        r_capped_standalone.metrics[&ShockDuration],
        r_capped_spark.metrics[&ShockDuration],
    );
    approx(r_capped_standalone.skill_use["mana_cost"], 178.);

    // Inapplicable linked support on standalone Group 2 still fails closed honestly.
    let standalone_tc_bad = standalone_tc20.clone() + &gem_xml("SupportAncestralAidPlayer", 1);
    let mut b_standalone_bad = imp.build(&xml_main(
        "Witch",
        2,
        &[(1, &blasp_tc15), (1, &standalone_tc_bad), (1, &spark)],
    ));
    b_standalone_bad.scenario.enemy_level = Some(70);
    assert_reason(
        &imp.eval(b_standalone_bad, &[FreezeDuration]),
        "inapplicable_support",
    );

    // Selecting standalone Group 2 via `SetSkillGroup` with `skill_detached_from_meta = true` matches XML.
    let (b_spark_dual, r_spark_dual) = eval_dual(3, 1, 0.);
    let r_spark_dual = checked(r_spark_dual);
    let sess_dual = imp.session(b_spark_dual);
    let r_patch_standalone = checked(sess_dual.eval_patched(
        &[set_group(
            "TemporalChainsPlayer",
            20,
            20,
            &["SupportRitualisticCursePlayer"],
            &[],
            None,
            true,
        )],
        &[FreezeDuration, ShockDuration],
    ));
    approx(r_patch_standalone.skill_use["mana_cost"], 178.);
    approx(
        r_patch_standalone.metrics[&FreezeDuration],
        r_spark_dual.metrics[&FreezeDuration],
    );
    approx(
        r_patch_standalone.metrics[&ShockDuration],
        r_spark_dual.metrics[&ShockDuration],
    );
    assert_eq!(
        r_patch_standalone.buff_stats["TemporalChainsPlayer"],
        r_spark_dual.buff_stats["TemporalChainsPlayer"]
    );
    // Direct manual `BuildSpec` with `meta_links` and default `skill_detached_from_meta == false`
    // retains meta-child behavior unchanged.
    let manual_meta_child = BuildSpec {
        skill_level: Some(level_20("TemporalChainsPlayer")),
        active_buffs: vec![level_20("TemporalChainsPlayer")],
        meta_links: [("TemporalChainsPlayer".into(), level_20("BlasphemyPlayer"))].into(),
        scenario: ScenarioInput {
            enemy_level: Some(82),
            ..Default::default()
        },
        ..Default::default()
    };
    let r_manual = checked(imp.eval(manual_meta_child, &[FreezeDuration]));
    assert_eq!(r_manual.skill_use.get("mana_cost"), None);
    assert!(r_manual.metrics[&FreezeDuration] > 4.5);

    // Stale `skill_detached_from_meta: true` with empty `meta_links` must never break
    // `projects_buff()` resolution (`WindDancerPlayer`) or `RemoveLinkedSupport` ablation.
    let mut stale_wind = BuildSpec {
        base_life: 1000.,
        base_evasion: 1000.,
        skill_level: Some(level_20("WindDancerPlayer")),
        skill_quality: 20,
        skill_detached_from_meta: true,
        linked_supports: vec!["SupportVitalityPlayerTwo".into()],
        active_buffs: vec![("WindDancerPlayer".into(), 1)],
        active_buff_supports: buff_links(&[("WindDancerPlayer", "SupportVitalityPlayerTwo")]),
        packets: vec![passive_pkt(
            "bonus_wind_lv",
            &[("all_skill_gem_level_+", 2.)],
        )],
        ..Default::default()
    };
    set_var(&mut stale_wind, ScenarioVar::WindDancerStacks, 3.);
    let mut clean_wind = stale_wind.clone();
    clean_wind.skill_detached_from_meta = false;
    let r_clean_wind = checked(imp.eval(clean_wind, &[Evasion, LifeRegen]));
    let r_stale_wind = checked(imp.eval(stale_wind.clone(), &[Evasion, LifeRegen]));
    assert_eq!(r_stale_wind.metrics, r_clean_wind.metrics);
    assert_eq!(r_stale_wind.buff_stats, r_clean_wind.buff_stats);
    assert!(r_stale_wind.metrics[&Evasion] > 1000.);
    approx(r_stale_wind.metrics[&LifeRegen], 20.);
    let sess_stale_wind = imp.session(stale_wind);
    let r_ablated = checked(sess_stale_wind.eval_patched(
        &[BuildPatch::RemoveLinkedSupport {
            id: "SupportVitalityPlayerTwo".into(),
        }],
        &[Evasion, LifeRegen],
    ));
    approx(r_ablated.metrics[&LifeRegen], 0.);
    approx(r_ablated.metrics[&Evasion], r_clean_wind.metrics[&Evasion]);

    // 4. `export_planner_file` normalizes multi-active group links before `BuildMeta::prepare`.
    let planner_build = BuildSpec {
        class_name: "Witch".into(),
        skill_level: Some(level_20("ArcPlayer")),
        linked_supports: vec![
            "SupportArcaneSurgePlayer".into(),
            "SupportHexBloomPlayer".into(),
        ],
        linked_group_actives: vec!["ArcPlayer".into(), "ElementalWeaknessPlayer".into()],
        linked_group_supports: vec![
            ("SupportArcaneSurgePlayer".into(), 1),
            ("SupportHexBloomPlayer".into(), 1),
        ],
        active_buffs: vec![
            level_20("WerewolfPackPlayer"),
            level_20("ElementalWeaknessPlayer"),
        ],
        active_buff_supports: buff_links(&[
            ("WerewolfPackPlayer", "SupportMeatShieldPlayerTwo"),
            ("WerewolfPackPlayer", "SupportHexBloomPlayer"),
            ("ElementalWeaknessPlayer", "SupportMeatShieldPlayerTwo"),
            ("ElementalWeaknessPlayer", "SupportHexBloomPlayer"),
        ]),
        buff_group_actives: [
            (
                "WerewolfPackPlayer".into(),
                vec![
                    "WerewolfPackPlayer".into(),
                    "ElementalWeaknessPlayer".into(),
                ],
            ),
            (
                "ElementalWeaknessPlayer".into(),
                vec![
                    "WerewolfPackPlayer".into(),
                    "ElementalWeaknessPlayer".into(),
                ],
            ),
        ]
        .into(),
        ..Default::default()
    };
    let exported = pobr_core::export_planner_file(
        BuildDocument {
            build: planner_build,
            meta: pobr_core::BuildMeta::default(),
        },
        &imp.pack,
        None,
    )
    .unwrap();
    assert!(!exported.json.contains("linked_group_supports"));
    let reimported = pobr_core::import_planner_file(&exported.json, &imp.pack, None).unwrap();
    assert!(reimported.imported.build.linked_group_supports.is_empty());
    assert_eq!(
        reimported.imported.build.linked_supports,
        vec!["SupportArcaneSurgePlayer"]
    );
    assert_eq!(
        reimported.imported.build.active_buff_supports,
        buff_links(&[
            ("WerewolfPackPlayer", "SupportMeatShieldPlayerTwo"),
            ("ElementalWeaknessPlayer", "SupportHexBloomPlayer"),
        ])
    );
}

#[test]
fn multi_active_sibling_buff_removal_wolfpack_fallback_and_stale_group_supports() {
    let imp = imports();
    let xml_main = |main_group: usize, groups: &[(u8, &str)]| -> String {
        let skills: String = groups
            .iter()
            .map(|(main, gems)| {
                format!(r#"<Skill enabled="true" mainActiveSkill="{main}">{gems}</Skill>"#)
            })
            .collect();
        format!(
            r#"<PathOfBuilding2><Build level="90" className="Witch" mainSocketGroup="{main_group}"/><Skills activeSkillSet="1"><SkillSet id="1">{skills}</SkillSet></Skills></PathOfBuilding2>"#
        )
    };
    const WOLF_COMPANION: &str = "Metadata/Monsters/Wolves/WolfCompanionPlayerSummoned";

    // Finding #1a: `Arc + Wind Dancer + Vitality II` — removing Vitality II clears both
    // `socketed_supports` and sibling `active_buff_supports`, dropping LifeRegen to 0 across
    // `eval_patched`, `eval_batch`, persistent `Session`, and `SetSkillGroup`, while preserving
    // an independent support linked to `WindDancerPlayer` (and another buff group's Vitality II).
    let arc_wind_vit = gem_xml("ArcPlayer", 20)
        + &gem_xml("WindDancerPlayer", 20)
        + &gem_xml("SupportVitalityPlayerTwo", 1);
    let arc_wind_bare = gem_xml("ArcPlayer", 20) + &gem_xml("WindDancerPlayer", 20);
    let prep_regen = |xml: &str| {
        let mut b = imp.build(xml);
        b.class_name.clear();
        b.base_life = 1000.;
        b
    };
    let b_awv = prep_regen(&xml_main(1, &[(1, &arc_wind_vit)]));
    let r_aw_bare = checked(imp.eval(
        prep_regen(&xml_main(1, &[(1, &arc_wind_bare)])),
        &[LifeRegen],
    ));
    approx(r_aw_bare.metrics[&LifeRegen], 0.);
    let rm_vit = BuildPatch::RemoveLinkedSupport {
        id: "SupportVitalityPlayerTwo".into(),
    };
    let mut sess_awv = imp.session(b_awv.clone());
    approx(
        checked(sess_awv.eval(&[LifeRegen])).metrics[&LifeRegen],
        20.,
    );
    let r_awv_patch = checked(sess_awv.eval_patched(std::slice::from_ref(&rm_vit), &[LifeRegen]));
    approx(r_awv_patch.metrics[&LifeRegen], 0.);
    let batch_awv = sess_awv
        .eval_batch(&[vec![rm_vit.clone()]], &[LifeRegen])
        .unwrap();
    assert_eq!(batch_awv.complete, [true]);
    approx(batch_awv.metric(0, 0), 0.);
    sess_awv.apply_patch(&rm_vit);
    assert!(sess_awv.build().socketed_supports.is_empty());
    assert!(sess_awv.build().active_buff_supports.is_empty());
    approx(checked(sess_awv.eval(&[LifeRegen])).metrics[&LifeRegen], 0.);

    // Same group edited via `SetSkillGroup` with empty supports also clears sibling Vitality II
    // AND updates `socketed_supports` by multiset diff (dropping 10-red-support MaxLife bonus),
    // while keeping another group's copy intact and preserving `socketed_supports` on group switch.
    let mut b_awv_red = b_awv.clone();
    b_awv_red
        .socketed_supports
        .extend(std::iter::repeat_n("RuthlessSupportPlayer".to_owned(), 9));
    b_awv_red.packets.push(common::jewellery(
        "red_life_10",
        &[("maximum_life_+%_if_10_red_supports_socketed", 10.)],
    ));
    let mut sess_awv_rm_red = imp.session(b_awv_red.clone());
    let r_red_base = checked(sess_awv_rm_red.eval(&[MaxLife, LifeRegen]));
    approx(r_red_base.metrics[&MaxLife], 1100.);
    approx(r_red_base.metrics[&LifeRegen], 22.);
    sess_awv_rm_red.apply_patch(&rm_vit);
    let r_red_rm = checked(sess_awv_rm_red.eval(&[MaxLife, LifeRegen]));
    approx(r_red_rm.metrics[&MaxLife], 1000.);
    approx(r_red_rm.metrics[&LifeRegen], 0.);

    let clear_arc_wind = BuildPatch::SetSkillGroup {
        skill_level: level_20("ArcPlayer"),
        skill_parent: None,
        trigger_group: None,
        skill_quality: 0,
        skill_corrupted: false,
        skill_detached_from_meta: false,
        skill_set_index: 0,
        linked_supports: vec![],
        linked_support_levels: vec![],
        linked_group_actives: vec!["ArcPlayer".into(), "WindDancerPlayer".into()],
        linked_group_active_gems: vec![],
        edit_active_group: true,
        active_minion: None,
        has_squire: false,
    };
    let mut sess_awv_set = imp.session(b_awv_red.clone());
    sess_awv_set.apply_patch(&clear_arc_wind);
    assert_eq!(sess_awv_set.build().socketed_supports.len(), 9);
    assert!(
        !sess_awv_set
            .build()
            .socketed_supports
            .iter()
            .any(|s| s == "SupportVitalityPlayerTwo")
    );
    let r_red_set = checked(sess_awv_set.eval(&[MaxLife, LifeRegen]));
    approx(r_red_set.metrics[&MaxLife], 1000.);
    approx(r_red_set.metrics[&LifeRegen], 0.);

    // Switching to a different skill group (`SparkPlayer`) via `SetSkillGroup` (`edit_active_group: false`)
    // preserves `socketed_supports` (both groups remain socketed in gear -> MaxLife stays 1100).
    let mut sess_awv_switch = imp.session(b_awv_red);
    sess_awv_switch.apply_patch(&BuildPatch::SetSkillGroup {
        skill_level: level_20("SparkPlayer"),
        skill_parent: None,
        trigger_group: None,
        skill_quality: 0,
        skill_corrupted: false,
        skill_detached_from_meta: false,
        skill_set_index: 0,
        linked_supports: vec![],
        linked_support_levels: vec![],
        linked_group_actives: vec![],
        linked_group_active_gems: vec![],
        edit_active_group: false,
        active_minion: None,
        has_squire: false,
    });
    assert_eq!(sess_awv_switch.build().socketed_supports.len(), 10);
    let r_red_switch = checked(sess_awv_switch.eval(&[MaxLife, LifeRegen]));
    approx(r_red_switch.metrics[&MaxLife], 1100.);
    approx(r_red_switch.metrics[&LifeRegen], 22.);

    // Switching between two distinct groups that share the SAME skill (`Arc Lv20 + Brutality`
    // vs `Arc Lv15` with no supports, plus 9 other red supports) via `SetSkillGroup`
    // (`edit_active_group: false`) must NOT subtract Brutality from `socketed_supports` (MaxLife stays 1100).
    let arc20_red = gem_xml("ArcPlayer", 20) + &gem_xml("SupportBrutalityPlayer", 1);
    let arc15_plain = gem_xml("ArcPlayer", 15);
    let mut b_two_arcs = prep_regen(&xml_main(1, &[(1, &arc20_red), (1, &arc15_plain)]));
    b_two_arcs
        .socketed_supports
        .extend(std::iter::repeat_n("RuthlessSupportPlayer".to_string(), 9));
    b_two_arcs.packets.push(common::jewellery(
        "red_ten_two_arcs",
        &[("maximum_life_+%_if_10_red_supports_socketed", 10.)],
    ));
    let mut sess_two_arcs = imp.session(b_two_arcs);
    approx(
        checked(sess_two_arcs.eval(&[MaxLife])).metrics[&MaxLife],
        1100.,
    );
    sess_two_arcs.apply_patch(&BuildPatch::SetSkillGroup {
        skill_level: ("ArcPlayer".into(), 15),
        skill_parent: None,
        trigger_group: None,
        skill_quality: 0,
        skill_corrupted: false,
        skill_detached_from_meta: false,
        skill_set_index: 0,
        linked_supports: vec![],
        linked_support_levels: vec![],
        linked_group_actives: vec![],
        linked_group_active_gems: vec![],
        edit_active_group: false,
        active_minion: None,
        has_squire: false,
    });
    assert_eq!(sess_two_arcs.build().socketed_supports.len(), 10);
    approx(
        checked(sess_two_arcs.eval(&[MaxLife])).metrics[&MaxLife],
        1100.,
    );

    // Independent support (`SupportClarityPlayer`) on `WindDancerPlayer` (added outside Group 1)
    // survives removing Group 1's Vitality II, dropping LifeRegen to 0 while keeping ManaRegen.
    let mut b_indep = prep_regen(&xml_main(1, &[(1, &arc_wind_vit)]));
    b_indep.base_mana = 1000.;
    let r_no_clarity = checked(imp.eval(b_indep.clone(), &[ManaRegen]));
    b_indep
        .active_buff_supports
        .push(("WindDancerPlayer".into(), "SupportClarityPlayer".into()));
    let mut sess_indep = imp.session(b_indep);
    let r_with_clarity = checked(sess_indep.eval(&[LifeRegen, ManaRegen]));
    approx(r_with_clarity.metrics[&LifeRegen], 20.);
    assert!(r_with_clarity.metrics[&ManaRegen] > r_no_clarity.metrics[&ManaRegen] + 5.);
    sess_indep.apply_patch(&rm_vit);
    assert!(sess_indep.build().socketed_supports.is_empty());
    assert_eq!(
        sess_indep.build().active_buff_supports,
        buff_links(&[("WindDancerPlayer", "SupportClarityPlayer")])
    );
    let r_indep = checked(sess_indep.eval(&[LifeRegen, ManaRegen]));
    approx(r_indep.metrics[&LifeRegen], 0.);
    approx(
        r_indep.metrics[&ManaRegen],
        r_with_clarity.metrics[&ManaRegen],
    );

    // Separate `HeraldOfIcePlayer` group carrying the same support (`SupportVitalityPlayerTwo`)
    // also keeps its own link and socketed copy intact when Group 1's copy is removed via either
    // `RemoveLinkedSupport` or `SetSkillGroup`.
    let herald_vit = gem_xml("HeraldOfIcePlayer", 20) + &gem_xml("SupportVitalityPlayerTwo", 1);
    let b_two_vit = prep_regen(&xml_main(1, &[(1, &arc_wind_vit), (1, &herald_vit)]));
    let mut sess_two_vit = imp.session(b_two_vit.clone());
    sess_two_vit.apply_patch(&rm_vit);
    assert_eq!(
        sess_two_vit.build().socketed_supports,
        vec!["SupportVitalityPlayerTwo"]
    );
    assert_eq!(
        sess_two_vit.build().active_buff_supports,
        buff_links(&[("HeraldOfIcePlayer", "SupportVitalityPlayerTwo")])
    );
    approx(
        checked(sess_two_vit.eval(&[LifeRegen])).metrics[&LifeRegen],
        20.,
    );
    let mut sess_two_vit_set = imp.session(b_two_vit);
    sess_two_vit_set.apply_patch(&clear_arc_wind);
    assert_eq!(
        sess_two_vit_set.build().socketed_supports,
        vec!["SupportVitalityPlayerTwo"]
    );
    assert_eq!(
        sess_two_vit_set.build().active_buff_supports,
        buff_links(&[("HeraldOfIcePlayer", "SupportVitalityPlayerTwo")])
    );
    approx(
        checked(sess_two_vit_set.eval(&[LifeRegen])).metrics[&LifeRegen],
        20.,
    );

    // Finding #1b: `Blasphemy + Enfeeble + Vitality II + Magnified Area II` (both main = Blasphemy
    // and main = Enfeeble): removing Vitality II drops LifeRegen to 0 while preserving Magnified Area.
    let blasp_enf_both = gem_xml("BlasphemyPlayer", 20)
        + &gem_xml("EnfeeblePlayer", 20)
        + &gem_xml("SupportMagnifiedAreaPlayerTwo", 1)
        + &gem_xml("SupportVitalityPlayerTwo", 1);
    let blasp_enf_area = gem_xml("BlasphemyPlayer", 20)
        + &gem_xml("EnfeeblePlayer", 20)
        + &gem_xml("SupportMagnifiedAreaPlayerTwo", 1);
    let prep_enfeeble = |xml: &str| {
        let mut b = prep_regen(xml);
        b.scenario.enemy_level = Some(82);
        b.scenario.enemy_hit_damage = Some([1000., 0., 0., 0., 0.]);
        b
    };
    let r_be_area = checked(imp.eval(
        prep_enfeeble(&xml_main(1, &[(1, &blasp_enf_area)])),
        &[LifeRegen],
    ));
    approx(r_be_area.metrics[&LifeRegen], 0.);
    approx(r_be_area.buff_stats["EnfeeblePlayer"]["area_mult"], 145.);
    for main_active in [1u8, 2u8] {
        let mut sess_be = imp.session(prep_enfeeble(&xml_main(
            1,
            &[(main_active, &blasp_enf_both)],
        )));
        approx(checked(sess_be.eval(&[LifeRegen])).metrics[&LifeRegen], 20.);
        let batch_be = sess_be
            .eval_batch(&[vec![rm_vit.clone()]], &[LifeRegen])
            .unwrap();
        assert_eq!(batch_be.complete, [true]);
        approx(batch_be.metric(0, 0), 0.);
        sess_be.apply_patch(&rm_vit);
        let r_be_after = checked(sess_be.eval(&[LifeRegen]));
        approx(r_be_after.metrics[&LifeRegen], 0.);
        approx(r_be_after.buff_stats["EnfeeblePlayer"]["area_mult"], 145.);
        assert_eq!(
            sess_be.build().socketed_supports,
            vec!["SupportMagnifiedAreaPlayerTwo"]
        );
        // Re-linking Vitality II restores single-counted 20 LifeRegen cleanly.
        sess_be.apply_patch(&BuildPatch::LinkSupport {
            id: "SupportVitalityPlayerTwo".into(),
            buffs: vec![],
        });
        approx(checked(sess_be.eval(&[LifeRegen])).metrics[&LifeRegen], 20.);
    }

    // Finding #1c: `Arc + WolfPack + Minion Mastery` — removing Minion Mastery drops wolf life
    // to exact unlinked wolf life (2978.8 -> 2739) while preserving another group's WerewolfPack.
    let wolf_gem = format!(
        r#"<Gem skillId="WolfPackPlayer" level="20" skillMinion="{WOLF_COMPANION}" skillMinionSkill="1" enabled="true"/>"#
    );
    let arc_wolf_mm =
        gem_xml("ArcPlayer", 20) + &wolf_gem + &gem_xml("SupportMinionMasteryPlayer", 1);
    let arc_wolf_bare = gem_xml("ArcPlayer", 20) + &wolf_gem;
    let ww_other = gem_xml("WerewolfPackPlayer", 20) + &gem_xml("SupportMinionMasteryPlayer", 1);
    let r_wolf_bare = checked(imp.eval(
        imp.build(&xml_main(1, &[(1, &arc_wolf_bare), (1, &ww_other)])),
        &[CombinedDps],
    ));
    let expected_bare_life = r_wolf_bare.buff_stats["WolfPackPlayer"]["minion_max_life"];
    let expected_ww_life = r_wolf_bare.buff_stats["WerewolfPackPlayer"]["minion_max_life"];
    let rm_mm = BuildPatch::RemoveLinkedSupport {
        id: "SupportMinionMasteryPlayer".into(),
    };
    let mut sess_aw = imp.session(imp.build(&xml_main(1, &[(1, &arc_wolf_mm), (1, &ww_other)])));
    let before_wolf_life =
        checked(sess_aw.eval(&[CombinedDps])).buff_stats["WolfPackPlayer"]["minion_max_life"];
    assert!(before_wolf_life > expected_bare_life + 200.);
    let r_aw_patch = checked(sess_aw.eval_patched(std::slice::from_ref(&rm_mm), &[CombinedDps]));
    approx(
        r_aw_patch.buff_stats["WolfPackPlayer"]["minion_max_life"],
        expected_bare_life,
    );
    approx(
        r_aw_patch.buff_stats["WerewolfPackPlayer"]["minion_max_life"],
        expected_ww_life,
    );
    sess_aw.apply_patch(&rm_mm);
    let r_aw_after = checked(sess_aw.eval(&[CombinedDps]));
    approx(
        r_aw_after.buff_stats["WolfPackPlayer"]["minion_max_life"],
        expected_bare_life,
    );
    approx(
        r_aw_after.buff_stats["WerewolfPackPlayer"]["minion_max_life"],
        expected_ww_life,
    );

    // Finding #2: `WolfPackPlayer` main skill + `active_minion` with supports provided ONLY via
    // `active_buff_supports["WolfPackPlayer"]` (`linked_supports = []`):
    // (a) removing absent `SupportHexBloomPlayer` is a no-op (preserves wolf life & DPS),
    // (b) removing `SupportMinionMasteryPlayer` keeps `SupportAddedFireDamagePlayer`,
    // (c) re-linking an already-present support preserves both supports.
    let wolf_fallback = BuildSpec {
        skill_level: Some(level_20("WolfPackPlayer")),
        active_minion: Some((WOLF_COMPANION.into(), 20, 1)),
        linked_supports: vec![],
        active_buffs: vec![level_20("WolfPackPlayer")],
        active_buff_supports: buff_links(&[
            ("WolfPackPlayer", "SupportMinionMasteryPlayer"),
            ("WolfPackPlayer", "SupportAddedFireDamagePlayer"),
        ]),
        ..Default::default()
    };
    let wolf_fire_only = BuildSpec {
        linked_supports: vec!["SupportAddedFireDamagePlayer".into()],
        active_buff_supports: buff_links(&[("WolfPackPlayer", "SupportAddedFireDamagePlayer")]),
        ..wolf_fallback.clone()
    };
    let r_fire_only = checked(imp.eval(wolf_fire_only, &[MinionMaxLife, MinionDps]));
    let sess_wf = imp.session(wolf_fallback);
    let r_wf_base = checked(sess_wf.eval(&[MinionMaxLife, MinionDps]));
    assert!(r_wf_base.metrics[&MinionMaxLife] > r_fire_only.metrics[&MinionMaxLife] + 200.);
    assert!(r_wf_base.metrics[&MinionDps] > r_fire_only.metrics[&MinionDps] + 20.);

    let rm_hex = BuildPatch::RemoveLinkedSupport {
        id: "SupportHexBloomPlayer".into(),
    };
    let r_wf_noop =
        checked(sess_wf.eval_patched(std::slice::from_ref(&rm_hex), &[MinionMaxLife, MinionDps]));
    approx(
        r_wf_noop.metrics[&MinionMaxLife],
        r_wf_base.metrics[&MinionMaxLife],
    );
    approx(r_wf_noop.metrics[&MinionDps], r_wf_base.metrics[&MinionDps]);
    let batch_wf_noop = sess_wf
        .eval_batch(&[vec![rm_hex.clone()]], &[MinionMaxLife, MinionDps])
        .unwrap();
    assert_eq!(batch_wf_noop.complete, [true]);
    approx(
        batch_wf_noop.metric(0, 0),
        r_wf_base.metrics[&MinionMaxLife],
    );
    approx(batch_wf_noop.metric(0, 1), r_wf_base.metrics[&MinionDps]);

    let r_wf_rm_one =
        checked(sess_wf.eval_patched(std::slice::from_ref(&rm_mm), &[MinionMaxLife, MinionDps]));
    approx(
        r_wf_rm_one.metrics[&MinionMaxLife],
        r_fire_only.metrics[&MinionMaxLife],
    );
    approx(
        r_wf_rm_one.metrics[&MinionDps],
        r_fire_only.metrics[&MinionDps],
    );

    for buffs in [vec![], vec!["WolfPackPlayer".into()]] {
        let mut sess_relink = sess_wf.clone();
        sess_relink.apply_patch(&BuildPatch::LinkSupport {
            id: "SupportMinionMasteryPlayer".into(),
            buffs,
        });
        let r_relink = checked(sess_relink.eval(&[MinionMaxLife, MinionDps]));
        approx(
            r_relink.metrics[&MinionMaxLife],
            r_wf_base.metrics[&MinionMaxLife],
        );
        approx(r_relink.metrics[&MinionDps], r_wf_base.metrics[&MinionDps]);
    }

    // Finding #7a: stale `linked_group_supports` missing `SupportArcaneSurgePlayer` while
    // `linked_supports` and `socketed_supports` hold both `Arcane Surge` and `Prolonged Duration`:
    // removing unlinked `SupportHexBloomPlayer` must keep full DPS (322), and removing
    // `SupportArcaneSurgePlayer` still routes `ProlongedDurationSupportPlayer` cleanly.
    let mut b_stale = BuildSpec {
        skill_level: Some(level_20("ArcPlayer")),
        linked_supports: vec![
            "SupportArcaneSurgePlayer".into(),
            "ProlongedDurationSupportPlayer".into(),
        ],
        socketed_supports: vec![
            "SupportArcaneSurgePlayer".into(),
            "ProlongedDurationSupportPlayer".into(),
        ],
        linked_group_actives: vec!["ArcPlayer".into(), "SparkPlayer".into()],
        linked_group_supports: vec![("ProlongedDurationSupportPlayer".into(), 1)],
        ..Default::default()
    };
    b_stale.scenario.apply_crit_average = false;
    b_stale
        .scenario
        .vars
        .insert(ScenarioVar::SecondsSinceSupportedManaThreshold, 9.0);
    let mut b_bare_arc = BuildSpec {
        skill_level: Some(level_20("ArcPlayer")),
        ..Default::default()
    };
    b_bare_arc.scenario = b_stale.scenario.clone();
    let r_bare_arc = checked(imp.eval(b_bare_arc, &[CombinedDps]));
    let mut sess_stale = imp.session(b_stale);
    let r_stale_base = checked(sess_stale.eval(&[CombinedDps]));
    assert!(r_stale_base.metrics[&CombinedDps] > r_bare_arc.metrics[&CombinedDps] + 20.);
    let batch_stale = sess_stale
        .eval_batch(&[vec![rm_hex.clone()]], &[CombinedDps])
        .unwrap();
    assert_eq!(batch_stale.complete, [true]);
    approx(batch_stale.metric(0, 0), r_stale_base.metrics[&CombinedDps]);
    sess_stale.apply_patch(&rm_hex);
    approx(
        checked(sess_stale.eval(&[CombinedDps])).metrics[&CombinedDps],
        r_stale_base.metrics[&CombinedDps],
    );
    let r_stale_rm_surge = checked(sess_stale.eval_patched(
        &[BuildPatch::RemoveLinkedSupport {
            id: "SupportArcaneSurgePlayer".into(),
        }],
        &[CombinedDps],
    ));
    approx(
        r_stale_rm_surge.metrics[&CombinedDps],
        r_bare_arc.metrics[&CombinedDps],
    );

    // Finding #7b: an unrelated removal (whether absent or another linked support) must NEVER
    // silently erase an existing `inapplicable_support` even when `linked_group_supports` is stale.
    let b_stale_inapp = BuildSpec {
        skill_level: Some(level_20("ArcPlayer")),
        linked_supports: vec![
            "SupportArcaneSurgePlayer".into(),
            "SupportAncestralAidPlayer".into(),
        ],
        linked_group_actives: vec!["ArcPlayer".into(), "SparkPlayer".into()],
        linked_group_supports: vec![("ProlongedDurationSupportPlayer".into(), 1)],
        ..Default::default()
    };
    let sess_inapp = imp.session(b_stale_inapp);
    assert_reason(&sess_inapp.eval(&[CombinedDps]), "inapplicable_support");
    for patch in [
        rm_hex,
        BuildPatch::RemoveLinkedSupport {
            id: "ProlongedDurationSupportPlayer".into(),
        },
        BuildPatch::RemoveLinkedSupport {
            id: "SupportArcaneSurgePlayer".into(),
        },
    ] {
        let rep = sess_inapp.eval_patched(std::slice::from_ref(&patch), &[CombinedDps]);
        assert_reason(&rep, "inapplicable_support");
    }
}

#[test]
fn granted_child_supports_resolve_when_parent_skill_is_selected_and_fail_closed_otherwise() {
    let imp = imports();
    let shield_id = imp
        .pack
        .base_items
        .iter()
        .find(|b| b.id.contains("/Shields/") && b.armour.is_some_and(|a| a.armour >= 150))
        .expect("armour shield base")
        .id
        .clone();
    let sword_id = imp
        .pack
        .base_items
        .iter()
        .find(|b| b.id.contains("/OneHandWeapons/OneHandSwords/") && b.weapon.is_some())
        .expect("1h sword base")
        .id
        .clone();

    // 1. BD#4: ShieldWallPlayer + SupportSkitteringStonePlayerTwo (grants TriggeredSkitteringStonePlayerTwo
    //    with CreatesMinion) claims SupportMinionInstabilityPlayer without inapplicable_support,
    //    preserves RGB support counts (Blue = 1 ties Red = 1), and does not alter ShieldWallPlayer DPS.
    let mut sw_base = skill("ShieldWallPlayer", 20);
    sw_base
        .equipped_bases
        .push((SlotKind::WeaponOff, shield_id.clone()));
    link_main_support(&mut sw_base, "SupportSkitteringStonePlayerTwo");
    let r_sw_base = imp.eval(sw_base.clone(), &[CombinedDps]);
    assert!(
        !r_sw_base
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.reason == "inapplicable_support"),
        "{:?}",
        r_sw_base.coverage_gate.unsupported
    );
    let mut sw_child = sw_base.clone();
    link_main_support(&mut sw_child, "SupportMinionInstabilityPlayer");
    let r_sw_child = imp.eval(sw_child.clone(), &[CombinedDps]);
    assert!(
        !r_sw_child
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.reason == "inapplicable_support"),
        "{:?}",
        r_sw_child.coverage_gate.unsupported
    );
    approx(
        r_sw_child.metrics[&CombinedDps],
        r_sw_base.metrics[&CombinedDps],
    );
    // Verify SupportMinionInstabilityPlayer (Blue) still counts toward socketed RGB supports:
    // adding a majority-red passive boosts 1-Red ShieldWall, but adding Blue breaks Red majority.
    add_stat(
        &mut sw_base,
        "red_maj",
        "damage_+%_if_majority_red_supports_socketed",
        50.,
    );
    add_stat(
        &mut sw_child,
        "red_maj",
        "damage_+%_if_majority_red_supports_socketed",
        50.,
    );
    assert!(
        imp.eval(sw_base, &[CombinedDps]).metrics[&CombinedDps]
            > imp.eval(sw_child, &[CombinedDps]).metrics[&CombinedDps] * 1.4
    );
    // Manual `pack_sups` entry (`BuildSpec.supports`) follows the same child-claim rule.
    let mut sw_pack_sup = skill("ShieldWallPlayer", 20);
    sw_pack_sup
        .equipped_bases
        .push((SlotKind::WeaponOff, shield_id.clone()));
    link_main_support(&mut sw_pack_sup, "SupportSkitteringStonePlayerTwo");
    sw_pack_sup.supports.push(pobr_core::SupportSpec {
        id: "SupportMinionInstabilityPlayer".into(),
        packet: skill_pkt(
            "manual_mi",
            "SupportMinionInstabilityPlayer",
            &[("explode_on_low_life_%_maximum_life_to_deal", 15.)],
        ),
    });
    let r_sw_pack_sup = imp.eval(sw_pack_sup, &[CombinedDps]);
    assert!(
        !r_sw_pack_sup
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.reason == "inapplicable_support"),
        "{:?}",
        r_sw_pack_sup.coverage_gate.unsupported
    );
    approx(
        r_sw_pack_sup.metrics[&CombinedDps],
        r_sw_base.metrics[&CombinedDps],
    );

    // Negative: ShieldWallPlayer WITHOUT SupportSkitteringStonePlayerTwo rejects SupportMinionInstabilityPlayer.
    let mut sw_missing_grant = skill("ShieldWallPlayer", 20);
    sw_missing_grant
        .equipped_bases
        .push((SlotKind::WeaponOff, shield_id.clone()));
    link_main_support(&mut sw_missing_grant, "SupportMinionInstabilityPlayer");
    assert_reason(
        &imp.eval(sw_missing_grant, &[CombinedDps]),
        "inapplicable_support",
    );

    // Conflict on a granted child: SupportBrutusBrainPlayer adds MinionsAreUndamagable to
    // TriggeredSkitteringStonePlayerTwo, conflicting with SupportMinionInstabilityPlayer.
    let mut sw_child_conflict = skill("ShieldWallPlayer", 20);
    sw_child_conflict
        .equipped_bases
        .push((SlotKind::WeaponOff, shield_id.clone()));
    link_main_support(&mut sw_child_conflict, "SupportSkitteringStonePlayerTwo");
    link_main_support(&mut sw_child_conflict, "SupportBrutusBrainPlayer");
    link_main_support(&mut sw_child_conflict, "SupportMinionInstabilityPlayer");
    assert_rejected_stat(
        &imp.eval(sw_child_conflict, &[CombinedDps]),
        "conflicting_support_types",
        "SupportMinionInstabilityPlayer",
    );

    // 2. BD#43: RainOfSteelPlayer natively grants TriggeredBladePillarPlayerHighLimit (Duration),
    //    so ProlongedDurationSupportPlayerTwo (Red) is claimed cleanly, contributes to RGB count,
    //    and leaves RainOfSteelPlayer DPS untouched.
    let mut rain_base = skill("RainOfSteelPlayer", 20);
    rain_base
        .equipped_bases
        .push((SlotKind::WeaponMain, sword_id));
    let r_rain_base = checked(imp.eval(rain_base.clone(), &[CombinedDps]));
    let mut rain_dur = rain_base.clone();
    link_main_support(&mut rain_dur, "ProlongedDurationSupportPlayerTwo");
    let r_rain_dur = checked(imp.eval(rain_dur.clone(), &[CombinedDps]));
    approx(
        r_rain_dur.metrics[&CombinedDps],
        r_rain_base.metrics[&CombinedDps],
    );
    add_stat(
        &mut rain_dur,
        "red_maj",
        "damage_+%_if_majority_red_supports_socketed",
        50.,
    );
    let r_rain_red = checked(imp.eval(rain_dur, &[CombinedDps]));
    approx(
        r_rain_red.metrics[&CombinedDps],
        r_rain_base.metrics[&CombinedDps] * 1.5,
    );

    // 3. Negative fail-closed counterexamples:
    //    - Inapplicable granting support (SupportSkitteringStonePlayerTwo on MeleeQuarterstaffPlayer)
    //      MUST NOT grant its child to SupportMinionInstabilityPlayer.
    //    - ProlongedDurationSupportPlayerTwo & SupportPerpetualChargePlayer on MeleeQuarterstaffPlayer
    //      and SupportParryArmourBreakPlayer on ShieldBlockPlayer (Tower Shield Raise Shield)
    //      MUST still fail closed with `inapplicable_support`.
    let mut qs_inapp_grant = skill("MeleeQuarterstaffPlayer", 20);
    qs_inapp_grant.weapons.push(main_hand(100., 1.5, 0.05));
    link_main_support(&mut qs_inapp_grant, "SupportSkitteringStonePlayerTwo");
    link_main_support(&mut qs_inapp_grant, "SupportMinionInstabilityPlayer");
    let r_qs_grant = imp.eval(qs_inapp_grant, &[CombinedDps]);
    let inapp_ids: Vec<_> = r_qs_grant
        .coverage_gate
        .unsupported
        .iter()
        .filter(|u| u.reason == "inapplicable_support")
        .map(|u| u.stat_id.as_str())
        .collect();
    assert_eq!(
        inapp_ids,
        [
            "SupportSkitteringStonePlayerTwo",
            "SupportMinionInstabilityPlayer"
        ]
    );

    for (skill_id, sup_id, needs_shield) in [
        (
            "MeleeQuarterstaffPlayer",
            "ProlongedDurationSupportPlayerTwo",
            false,
        ),
        (
            "MeleeQuarterstaffPlayer",
            "SupportPerpetualChargePlayer",
            false,
        ),
        ("ShieldBlockPlayer", "SupportParryArmourBreakPlayer", true),
    ] {
        let mut bad = skill(skill_id, 20);
        if needs_shield {
            bad.equipped_bases
                .push((SlotKind::WeaponOff, shield_id.clone()));
        } else {
            bad.weapons.push(main_hand(100., 1.5, 0.05));
        }
        link_main_support(&mut bad, sup_id);
        assert_reason(&imp.eval(bad, &[CombinedDps]), "inapplicable_support");
    }
}

#[test]
fn singular_gem_socket_names_are_stripped_while_unknown_runes_and_unverified_lines_fail_closed() {
    let imp = imports();
    const BONE_WAND: &str = "Metadata/Items/Weapons/OneHandWeapons/Wands/FourWand2";

    // 1. BD#67: Bone Wand with `Rune: Bone Blast` (singular `/Gem/SkillGemBoneBlast`):
    //    both non-Shaman and Shaman (`Bonded`) resolve with zero `unknown_socket_grants`
    //    and zero socketed runes.
    let wand_raw = "Rarity: RARE\nRapture Branch\nBone Wand\nSockets: S\nRune: Bone Blast\nLevelReq: 0\nImplicits: 2\nGrants Skill: Level 18 Bone Blast\nGrants Skill: Level 18 Elemental Discharge\n+25% to Cold Resistance";
    let wand_imp = imp.gear_import(&[("Weapon 1", wand_raw)]);
    assert!(
        wand_imp.build.import_unsupported.is_empty(),
        "{:?}",
        wand_imp.build.import_unsupported
    );
    assert!(
        wand_imp
            .build
            .packets
            .iter()
            .all(|p| p.provenance.augments.is_none()),
        "skill-gem-only Rune header must not attach provenance.augments"
    );
    let mut wand = wand_imp.build;
    add_stat(
        &mut wand,
        "r",
        "resist_all_elements_%_per_socketed_rune",
        5.,
    );
    let r_plain = checked(imp.eval(wand.clone(), &[ColdRes, FireRes]));
    approx(r_plain.metrics[&ColdRes], -60. + 25.);
    approx(r_plain.metrics[&FireRes], -60.);
    let mut wand_shaman = wand;
    add_stat(
        &mut wand_shaman,
        "shaman",
        "ascendancy_shaman_gain_additional_socketable_mods",
        1.,
    );
    let r_shaman = checked(imp.eval(wand_shaman, &[ColdRes, FireRes]));
    approx(r_shaman.metrics[&ColdRes], -60. + 25.);
    approx(r_shaman.metrics[&FireRes], -60.);

    // 2. Normal Bone Wand with ONLY `Grants Skill:` implicits + `Rune: Bone Blast` (no explicit mods)
    //    emits zero packets and zero `provenance.augments` at import time, and evaluates cleanly.
    let bare_wand_raw = "Rarity: NORMAL\nBone Wand\nSockets: S\nRune: Bone Blast\nImplicits: 1\nGrants Skill: Level 18 Bone Blast";
    let bare_wand_imp = imp.gear_import(&[("Weapon 1", bare_wand_raw)]);
    assert!(
        bare_wand_imp.build.import_unsupported.is_empty(),
        "{:?}",
        bare_wand_imp.build.import_unsupported
    );
    assert!(
        bare_wand_imp
            .build
            .packets
            .iter()
            .all(|p| p.provenance.augments.is_none()),
        "skill-gem-only bare item must not attach provenance.augments"
    );
    assert!(
        bare_wand_imp.build.packets.is_empty(),
        "skill-gem-only bare item must not emit empty augments marker packet: {:?}",
        bare_wand_imp.build.packets
    );
    let mut bare_wand = bare_wand_imp.build;
    checked(imp.eval(bare_wand.clone(), &[MaxLife]));
    add_stat(
        &mut bare_wand,
        "shaman",
        "ascendancy_shaman_gain_additional_socketable_mods",
        1.,
    );
    checked(imp.eval(bare_wand, &[MaxLife]));

    // 3. Mixed skill gem + real augment (`Rune: Bone Blast` + `Rune: Perfect Body Rune`):
    //    skill gem is ignored, Perfect Body Rune scales (+90 -> +144), counts as 1 rune,
    //    and Shaman `Bonded` applies cleanly (+32 Life/Mana).
    let mixed_raw = "Rarity: RARE\nTest\nGold Gloves\nSockets: S S\nRune: Bone Blast\nRune: Perfect Body Rune\nImplicits: 1\n{enchant}{rune}+90 to maximum Life\n60% increased effect of Socketed Augment Items";
    let mixed_imp = imp.gear_import(&[("Gloves", mixed_raw)]);
    assert!(
        mixed_imp.build.import_unsupported.is_empty(),
        "{:?}",
        mixed_imp.build.import_unsupported
    );
    let mut mixed = mixed_imp.build;
    add_stat(
        &mut mixed,
        "r",
        "resist_all_elements_%_per_socketed_rune",
        5.,
    );
    let r_mixed = checked(imp.eval(mixed.clone(), &[MaxLife, FireRes]));
    approx(r_mixed.metrics[&FireRes], -60. + 5.);
    let mixed_life: Vec<_> = stat_sources(&mixed, "base_maximum_life")
        .map(|(_, v)| v)
        .collect();
    assert_eq!(mixed_life, [144.]);
    add_stat(
        &mut mixed,
        "shaman",
        "ascendancy_shaman_gain_additional_socketable_mods",
        1.,
    );
    let r_mixed_shaman = checked(imp.eval(mixed, &[MaxLife, FireRes]));
    approx(
        r_mixed_shaman.metrics[&MaxLife] - r_mixed.metrics[&MaxLife],
        32.,
    );

    // 4. Direct `BuildSpec` / `ui_slot:*` callers: skill gem stripped cleanly when no `_rune` sibling,
    //    but unverified `_rune` sibling (with or without control stat) and pre-set `effects`/`as_if`
    //    configurations all fail closed with `unverified_socket_grants`.
    let mut direct_aug = pobr_core::Augments::default();
    direct_aug.names = vec!["Bone Blast".into()];
    let direct_clean = BuildSpec {
        equipped_bases: vec![(SlotKind::WeaponMain, BONE_WAND.into())],
        skip_base_implicits: true,
        packets: vec![
            SourcePacket {
                domain: SourceDomain::Clipboard {
                    locale: pobr_core::LocaleCode::En,
                    slot: SlotKind::WeaponMain,
                },
                provenance: pobr_core::Provenance {
                    entity_id: BONE_WAND.into(),
                    augments: Some(Box::new(direct_aug.clone())),
                    ..Default::default()
                },
                ..item_pkt(
                    "ui_slot:weapon1",
                    SlotKind::WeaponMain,
                    &[("base_cold_damage_resistance_%", 15., false)],
                )
            },
            passive_pkt(
                "shaman",
                &[("ascendancy_shaman_gain_additional_socketable_mods", 1.)],
            ),
        ],
        ..Default::default()
    };
    let r_direct = checked(imp.eval(direct_clean, &[ColdRes]));
    approx(r_direct.metrics[&ColdRes], 15.);

    for owner_slots in [
        &[("local_socketed_items_effect_+%", 60., true)][..],
        &[("base_cold_damage_resistance_%", 15., false)][..],
    ] {
        let direct_unverified = BuildSpec {
            equipped_bases: vec![(SlotKind::WeaponMain, BONE_WAND.into())],
            skip_base_implicits: true,
            packets: vec![
                SourcePacket {
                    domain: SourceDomain::Clipboard {
                        locale: pobr_core::LocaleCode::En,
                        slot: SlotKind::WeaponMain,
                    },
                    provenance: pobr_core::Provenance {
                        entity_id: BONE_WAND.into(),
                        augments: Some(Box::new(direct_aug.clone())),
                        ..Default::default()
                    },
                    ..item_pkt("ui_slot:weapon1", SlotKind::WeaponMain, owner_slots)
                },
                SourcePacket {
                    domain: SourceDomain::Clipboard {
                        locale: pobr_core::LocaleCode::En,
                        slot: SlotKind::WeaponMain,
                    },
                    provenance: pobr_core::Provenance {
                        entity_id: BONE_WAND.into(),
                        mod_tags: Some("".into()),
                        ..Default::default()
                    },
                    ..item_pkt(
                        "ui_slot:weapon1_rune",
                        SlotKind::WeaponMain,
                        &[("base_maximum_life", 90., false)],
                    )
                },
            ],
            ..Default::default()
        };
        assert_reason(
            &imp.eval(direct_unverified, &[MaxLife]),
            "unverified_socket_grants",
        );
    }

    // Direct `BuildSpec` with pre-set `effects` or `Darkness Enthroned` pre-set `as_if`
    // plus skill-gem-only `names` must fail closed without needing a control stat slot.
    const FINE_BELT: &str = "Metadata/Items/Belts/FourBelt11";
    for (slot, id, base_id, unique, aug_json) in [
        (
            SlotKind::WeaponMain,
            "ui_slot:weapon1",
            BONE_WAND,
            None,
            r#"{"names":["Bone Blast"],"effects":{"local_socketed_items_effect_+%":60.0}}"#,
        ),
        (
            SlotKind::Jewellery,
            "ui_slot:belt",
            FINE_BELT,
            Some(true),
            r#"{"names":["Bone Blast"],"as_if":"helmet"}"#,
        ),
    ] {
        let preset_aug: pobr_core::Augments = serde_json::from_str(aug_json).unwrap();
        let preset_build = BuildSpec {
            equipped_bases: vec![(slot, base_id.into())],
            skip_base_implicits: true,
            packets: vec![SourcePacket {
                domain: SourceDomain::Clipboard {
                    locale: pobr_core::LocaleCode::En,
                    slot,
                },
                provenance: pobr_core::Provenance {
                    entity_id: base_id.into(),
                    unique,
                    augments: Some(Box::new(preset_aug)),
                    ..Default::default()
                },
                ..item_pkt(id, slot, &[("base_cold_damage_resistance_%", 15., false)])
            }],
            ..Default::default()
        };
        assert_reason(
            &imp.eval(preset_build, &[ColdRes]),
            "unverified_socket_grants",
        );
    }

    // PoB2 XML with skill-gem-only `Rune:` + unverified `{rune}` line (with or without control stat)
    // fails closed without discarding or scaling the `{rune}` line.
    for unverified_xml in [
        "Rarity: RARE\nBad Wand\nBone Wand\nSockets: S\nRune: Bone Blast\nImplicits: 1\n{enchant}{rune}+90 to maximum Life\n60% increased effect of Socketed Augment Items",
        "Rarity: RARE\nBad Wand\nBone Wand\nSockets: S\nRune: Bone Blast\nImplicits: 1\n{enchant}{rune}+90 to maximum Life",
    ] {
        let unverified_imp = imp.gear_import(&[("Weapon 1", unverified_xml)]);
        assert!(has_import_issue(
            &unverified_imp.build,
            "unverified_socket_grants"
        ));
        let life_vals: Vec<_> = stat_sources(&unverified_imp.build, "base_maximum_life")
            .map(|(_, v)| v)
            .collect();
        assert_eq!(life_vals, [90.]);
        assert_reason(
            &imp.eval(unverified_imp.build, &[MaxLife]),
            "unverified_socket_grants",
        );
    }

    // Skill-gem-only `Rune:` + `{enchant}{rune}Bonded:` must NOT strip the bonded line or fail
    // open (both standalone and paired with normal mods + Shaman), and must grant zero Life.
    let base_life = checked(imp.eval(imp.gear(&[]), &[MaxLife])).metrics[&MaxLife];
    for bonded_xml in [
        "Rarity: RARE\nBad Bonded Wand\nBone Wand\nSockets: S\nRune: Bone Blast\nImplicits: 1\n{enchant}{rune}Bonded: +32 to maximum Life",
        "Rarity: RARE\nBad Bonded Wand\nBone Wand\nSockets: S\nRune: Bone Blast\nImplicits: 1\n{enchant}{rune}Bonded: +32 to maximum Life\n+25% to Cold Resistance",
    ] {
        let bad_bonded_imp = imp.gear_import(&[("Weapon 1", bonded_xml)]);
        assert!(
            stat_sources(&bad_bonded_imp.build, "base_maximum_life")
                .next()
                .is_none(),
            "unverified Bonded line must not emit base_maximum_life"
        );
        assert!(
            bad_bonded_imp
                .build
                .packets
                .iter()
                .all(|p| p.provenance.augments.is_none()),
            "skill-gem-only item must not attach provenance.augments"
        );
        let r_plain = imp.eval(bad_bonded_imp.build.clone(), &[MaxLife]);
        assert!(!r_plain.complete);
        assert_reason(&r_plain, "unverified_socket_grants");
        assert_reason(&r_plain, "unmatched_item_line");
        approx(r_plain.metrics[&MaxLife], base_life);
        let mut with_shaman = bad_bonded_imp.build;
        add_stat(
            &mut with_shaman,
            "shaman",
            "ascendancy_shaman_gain_additional_socketable_mods",
            1.,
        );
        let r_shaman = imp.eval(with_shaman, &[MaxLife]);
        assert!(!r_shaman.complete);
        assert_reason(&r_shaman, "unverified_socket_grants");
        assert_reason(&r_shaman, "unmatched_item_line");
        approx(r_shaman.metrics[&MaxLife], base_life);
    }

    // `" per Socket filled"` must count only real filled augment sockets, ignoring stripped skill gems.
    let per_socket_gem_only = "Rarity: RARE\nSocket Scale Wand\nBone Wand\nSockets: S\nRune: Bone Blast\nImplicits: 0\n+30 to maximum Life per Socket filled";
    let per_socket_gem_imp = imp.gear_import(&[("Weapon 1", per_socket_gem_only)]);
    assert!(
        per_socket_gem_imp.build.import_unsupported.is_empty(),
        "{:?}",
        per_socket_gem_imp.build.import_unsupported
    );
    assert!(
        stat_sources(&per_socket_gem_imp.build, "base_maximum_life")
            .next()
            .is_none()
    );
    let r_gem_only = checked(imp.eval(per_socket_gem_imp.build, &[MaxLife]));
    approx(r_gem_only.metrics[&MaxLife], base_life);

    let per_socket_mixed = "Rarity: RARE\nSocket Scale Wand\nBone Wand\nSockets: S S\nRune: Bone Blast\nRune: Iron Rune\nImplicits: 1\n{enchant}{rune}40% increased Spell Damage\n+30 to maximum Life per Socket filled";
    let per_socket_mixed_imp = imp.gear_import(&[("Weapon 1", per_socket_mixed)]);
    assert!(
        per_socket_mixed_imp.build.import_unsupported.is_empty(),
        "{:?}",
        per_socket_mixed_imp.build.import_unsupported
    );
    // Retain the native roll until the resolver has verified the socket owner.
    let mixed_socket_life: Vec<_> = stat_sources(
        &per_socket_mixed_imp.build,
        "local_base_maximum_life_+_per_rune_or_soul_core",
    )
    .map(|(_, v)| v)
    .collect();
    assert_eq!(mixed_socket_life, [30.]);
    let mixed_spell: Vec<_> = stat_sources(&per_socket_mixed_imp.build, "spell_damage_+%")
        .map(|(_, v)| v)
        .collect();
    assert_eq!(mixed_spell, [40.]);
    let r_mixed_socket = checked(imp.eval(per_socket_mixed_imp.build, &[MaxLife]));
    approx(r_mixed_socket.metrics[&MaxLife] - base_life, 30.);

    // 5. Negative: genuinely unknown rune names MUST still fail closed with `unknown_socket_grants`
    //    for both non-Shaman and Shaman builds.
    let unknown_raw = "Rarity: RARE\nUnknown Wand\nBone Wand\nSockets: S\nRune: Unknown Rune\nImplicits: 0\n+25% to Cold Resistance";
    let mut unknown = imp.gear(&[("Weapon 1", unknown_raw)]);
    assert_reason(
        &imp.eval(unknown.clone(), &[ColdRes]),
        "unknown_socket_grants",
    );
    add_stat(
        &mut unknown,
        "shaman",
        "ascendancy_shaman_gain_additional_socketable_mods",
        1.,
    );
    assert_reason(&imp.eval(unknown, &[ColdRes]), "unknown_socket_grants");
}

#[test]
fn crafted_zero_tag_affixes_disambiguate_affinity_while_raw_and_custom_stay_fail_closed() {
    let imp = imports();
    let eval_life_affinity = |boots_raw: &str| {
        let ring_raw = "Rarity: RARE\nLife Ring\nIron Ring\nImplicits: 0\n{tags:life}{prefix}+50 to maximum Life";
        let mut b = imp.gear(&[("Boots", boots_raw), ("Ring 1", ring_raw)]);
        b.packets.push(SourcePacket {
            instance_id: SourceInstanceId("conquerors_demand".into()),
            domain: SourceDomain::Item {
                slot: SlotKind::Jewel,
                is_local_section: false,
            },
            slots: vec![pobr_core::StatSlot {
                stat_id: "unique_jewel_conquerors_demand_greater_affinity_selection".into(),
                value: 7.,
                is_local: false,
            }],
            provenance: Default::default(),
        });
        imp.eval(b, &[MaxLife])
    };
    let baseline = {
        let ring_raw = "Rarity: RARE\nLife Ring\nIron Ring\nImplicits: 0\n{tags:life}{prefix}+50 to maximum Life";
        checked(imp.eval(imp.gear(&[("Ring 1", ring_raw)]), &[MaxLife])).metrics[&MaxLife]
    };

    // 1. BD#7: `Crafted: true` Vaal Greaves with zero-tag `LocalArmourAndStunThreshold5`
    //    (`{prefix}(33-38)% increased Armour` without `{tags:...}`) resolves cleanly to 1 Life
    //    item (+60 Life tier 1) with zero `ambiguous_affinity_tags`.
    let crafted_boots = "\
Rarity: RARE
Foe Span
Vaal Greaves
Crafted: true
Prefix: {range:0.8,0.266667}LocalArmourAndStunThreshold5
Prefix: {fractured}{range:0.091}LocalIncreasedPhysicalDamageReductionRatingPercent5
Suffix: {fractured}{range:0.75}ColdResist8
Suffix: None
Implicits: 0
{tags:defences,armour}{prefix}{fractured}{range:0.090909}(68-79)% increased Armour
{prefix}{range:0.8}(33-38)% increased Armour
{prefix}{range:0.266667}+(64-94) to Stun Threshold
{tags:elemental,cold,resistance}{suffix}{fractured}{range:0.75}+(31-35)% to Cold Resistance";
    let r_crafted = checked(eval_life_affinity(crafted_boots));
    approx(r_crafted.metrics[&MaxLife] - baseline, 60.);

    // 2. Affix-header (`Prefix:` without `Crafted: true`) behaves identically.
    let header_only_boots = crafted_boots.replace("Crafted: true\n", "");
    let r_header = checked(eval_life_affinity(&header_only_boots));
    approx(r_header.metrics[&MaxLife] - baseline, 60.);

    // 3. With `pack.mods` companion-stat pruning, a standalone `37% increased Armour` without
    //    `+Life` resolves cleanly for Life affinity, whereas `37% increased Armour` paired with
    //    `+80 to Stun Threshold` remains genuinely ambiguous for Armour affinity (`LocalArmourAndStunThreshold5`
    //    has zero tags vs `LocalIncreasedPhysicalDamageReductionRatingPercent2` + `StunThreshold2` with `armour`)
    //    whenever `zero_tag_affix` is NOT proven (raw clipboard, `{custom}`, or `{implicit}`).
    let eval_armour_affinity = |boots_raw: &str| {
        let mut b = imp.gear(&[("Boots", boots_raw)]);
        b.packets.push(SourcePacket {
            instance_id: SourceInstanceId("conquerors_demand".into()),
            domain: SourceDomain::Item {
                slot: SlotKind::Jewel,
                is_local_section: false,
            },
            slots: vec![pobr_core::StatSlot {
                stat_id: "unique_jewel_conquerors_demand_greater_affinity_selection".into(),
                value: 9.,
                is_local: false,
            }],
            provenance: Default::default(),
        });
        imp.eval(b, &[Armour])
    };
    let standalone_armour =
        "Rarity: RARE\nPlain Boots\nVaal Greaves\nImplicits: 0\n37% increased Armour";
    approx(
        checked(eval_life_affinity(standalone_armour)).metrics[&MaxLife] - baseline,
        60.,
    );
    let crafted_zero_tag_only = "\
Rarity: RARE
Foe Span
Vaal Greaves
Crafted: true
Prefix: {range:0.8,0.266667}LocalArmourAndStunThreshold5
Implicits: 0
{prefix}{range:0.8}(33-38)% increased Armour
{prefix}{range:0.266667}+(64-94) to Stun Threshold";
    checked(eval_armour_affinity(crafted_zero_tag_only));

    let raw_boots = "\
Rarity: RARE
Plain Boots
Vaal Greaves
Implicits: 0
37% increased Armour
+80 to Stun Threshold";
    let custom_boots = "\
Rarity: RARE
Custom Boots
Vaal Greaves
Crafted: true
Prefix: {range:0.8,0.266667}LocalArmourAndStunThreshold5
Implicits: 0
{custom}{prefix}37% increased Armour
{prefix}+80 to Stun Threshold";
    let implicit_boots = "\
Rarity: RARE
Implicit Boots
Vaal Greaves
Crafted: true
Prefix: {range:0.8,0.266667}LocalArmourAndStunThreshold5
Implicits: 1
{implicit}37% increased Armour
{prefix}+80 to Stun Threshold";
    for bad in [raw_boots, custom_boots, implicit_boots] {
        assert_reason(&eval_armour_affinity(bad), "ambiguous_affinity_tags");
    }
}

#[test]
fn wave3a1_multi_active_semantic_routing_and_support_granted_children() {
    let imp = imports();
    let spark = gem_xml("SparkPlayer", 20);
    let xml_main = |main_group: usize, groups: &[(u8, &str)]| -> String {
        let skills: String = groups
            .iter()
            .map(|(main, gems)| {
                format!(r#"<Skill enabled="true" mainActiveSkill="{main}">{gems}</Skill>"#)
            })
            .collect();
        format!(
            r#"<PathOfBuilding2><Build level="90" className="Witch" mainSocketGroup="{main_group}"/><Skills activeSkillSet="1"><SkillSet id="1">{skills}</SkillSet></Skills></PathOfBuilding2>"#
        )
    };

    // 1. Multi-active Blasphemy + non-slowing curse + Temporal Chains + Slow Potency (BDs #52, #77, #78):
    //    Slow Potency routes exclusively to TemporalChainsPlayer, scaling slow_magnitude_pct by 1.15x.
    for sibling_curse in ["ElementalWeaknessPlayer", "EnfeeblePlayer", "DespairPlayer"] {
        let base_grp = gem_xml("BlasphemyPlayer", 20)
            + &gem_xml(sibling_curse, 20)
            + &gem_xml("TemporalChainsPlayer", 20);
        let slow_grp = base_grp.clone() + &gem_xml("SupportSlowPotencyPlayer", 1);
        let mut b_base = imp.build(&xml_main(1, &[(1, &spark), (1, &base_grp)]));
        let mut b_slow = imp.build(&xml_main(1, &[(1, &spark), (1, &slow_grp)]));
        b_base.scenario.enemy_hit_damage = Some([100., 0., 0., 0., 0.]);
        b_slow.scenario.enemy_hit_damage = Some([100., 0., 0., 0., 0.]);
        assert!(
            !b_slow
                .active_buff_supports
                .contains(&(sibling_curse.into(), "SupportSlowPotencyPlayer".into()))
        );
        assert!(b_slow.active_buff_supports.contains(&(
            "TemporalChainsPlayer".into(),
            "SupportSlowPotencyPlayer".into()
        )));
        let r_base = checked(imp.eval(b_base, &[CombinedDps]));
        let r_slow = checked(imp.eval(b_slow, &[CombinedDps]));
        // L20 Temporal Chains (49% base) * Blasphemy L20 (0.71x): floor(49 * 0.71) = 34% vs floor(49 * 1.15 * 0.71) = 40%.
        approx(
            r_base.buff_stats["TemporalChainsPlayer"]["slow_magnitude_pct"],
            34.,
        );
        approx(
            r_slow.buff_stats["TemporalChainsPlayer"]["slow_magnitude_pct"],
            40.,
        );
    }

    // 2. Multi-active DemonMagus + FrostBomb + ElementalWeakness + PotentExposure (BDs #36, #76):
    //    PotentExposure routes only to FrostBombPlayer, leaving ElementalWeaknessPlayer clean.
    let magus_grp = gem_xml("DemonMagusPlayer", 20)
        + &gem_xml("FrostBombPlayer", 20)
        + &gem_xml("ElementalWeaknessPlayer", 20)
        + &gem_xml("SupportPotentExposurePlayer", 1);
    let b_magus = imp.build(&xml_main(1, &[(1, &spark), (2, &magus_grp)]));
    assert!(!b_magus.active_buff_supports.contains(&(
        "ElementalWeaknessPlayer".into(),
        "SupportPotentExposurePlayer".into()
    )));
    let r_magus = checked(imp.eval(b_magus, &[CombinedDps]));
    assert_no_unsupported_stat(&r_magus, "exposure_effect_+%");

    let mut b_magus_fb = imp.build(&xml_main(2, &[(1, &spark), (2, &magus_grp)]));
    assert_eq!(
        b_magus_fb.linked_supports,
        vec!["SupportPotentExposurePlayer"]
    );
    b_magus_fb.scenario.enemy_level = Some(70);
    set_var(&mut b_magus_fb, ScenarioVar::FrostBombPulses, 0.);
    let r_magus_fb = imp.eval(b_magus_fb, &[CombinedDps]);
    assert!(r_magus_fb.coverage_gate.is_complete());
    assert_eq!(
        r_magus_fb.skill_executor,
        Some(pobr_core::SkillExecutor::Companion)
    );
    assert_eq!(
        r_magus_fb.unavailable_metrics[&CombinedDps],
        "unmodeled_proxy_damage"
    );
    approx(r_magus_fb.skill_use["pulse_exposure_pct"], 30.);

    // 3. Ineligible fail-closed controls:
    //    - Multi-active Blasphemy + Enfeeble + Despair + SlowPotency (no slowing sibling) -> fail-closed!
    //    - Standalone ElementalWeakness + PotentExposure -> fail-closed!
    //    - Multi-active Blasphemy + Enfeeble + ElementalWeakness + PotentExposure (no exposing sibling) -> fail-closed!
    let no_slow_grp = gem_xml("BlasphemyPlayer", 20)
        + &gem_xml("EnfeeblePlayer", 20)
        + &gem_xml("DespairPlayer", 20)
        + &gem_xml("SupportSlowPotencyPlayer", 1);
    let mut b_no_slow = imp.build(&xml_main(1, &[(1, &spark), (1, &no_slow_grp)]));
    b_no_slow.scenario.enemy_hit_damage = Some([100., 0., 0., 0., 0.]);
    assert_rejected_stat(
        &imp.eval(b_no_slow, &[CombinedDps]),
        "unmodeled_buff_support",
        "base_debuff_slow_magnitude_+%",
    );

    let solo_exp_grp =
        gem_xml("ElementalWeaknessPlayer", 20) + &gem_xml("SupportPotentExposurePlayer", 1);
    let b_solo_exp = imp.build(&xml_main(1, &[(1, &spark), (1, &solo_exp_grp)]));
    assert_rejected_stat(
        &imp.eval(b_solo_exp, &[CombinedDps]),
        "unmodeled_buff_support",
        "exposure_effect_+%",
    );

    let no_exp_grp = gem_xml("BlasphemyPlayer", 20)
        + &gem_xml("EnfeeblePlayer", 20)
        + &gem_xml("ElementalWeaknessPlayer", 20)
        + &gem_xml("SupportPotentExposurePlayer", 1);
    let mut b_no_exp = imp.build(&xml_main(1, &[(1, &spark), (1, &no_exp_grp)]));
    b_no_exp.scenario.enemy_hit_damage = Some([100., 0., 0., 0., 0.]);
    assert_rejected_stat(
        &imp.eval(b_no_exp, &[CombinedDps]),
        "unmodeled_buff_support",
        "exposure_effect_+%",
    );

    // 4. Support-granted child expansion in `GroupRpn` (`merge_rpn_set_and_grants`):
    //    `[ShieldWallPlayer, UnearthPlayer] + [SupportSkitteringStonePlayerTwo, SupportMinionInstabilityPlayer]`
    //    retains `SupportMinionInstabilityPlayer` on `ShieldWallPlayer` via `TriggeredSkitteringStonePlayerTwo`,
    //    and preserves `conflicting_support_types` when `SupportBrutusBrainPlayer` is also socketed.
    let sw_unearth = gem_xml("ShieldWallPlayer", 20)
        + &gem_xml("UnearthPlayer", 20)
        + &gem_xml("SupportSkitteringStonePlayerTwo", 1)
        + &gem_xml("SupportMinionInstabilityPlayer", 1);
    let b_sw = imp.build(&xml_main(1, &[(1, &sw_unearth)]));
    assert_eq!(
        b_sw.linked_supports,
        vec![
            "SupportSkitteringStonePlayerTwo",
            "SupportMinionInstabilityPlayer",
        ]
    );
    let sess_sw = imp.session(b_sw);
    assert!(
        sess_sw
            .eval_with_sources(&[])
            .source_routes
            .iter()
            .any(
                |(key, routes)| key.ends_with(":SupportMinionInstabilityPlayer")
                    && routes == &[pobr_core::SourceRoute::GrantedOnly]
            )
    );
    assert_eq!(
        sess_sw.build().linked_supports,
        vec![
            "SupportSkitteringStonePlayerTwo",
            "SupportMinionInstabilityPlayer",
        ]
    );

    let sw_conflict = sw_unearth + &gem_xml("SupportBrutusBrainPlayer", 1);
    let b_sw_conflict = imp.build(&xml_main(1, &[(1, &sw_conflict)]));
    assert_eq!(
        b_sw_conflict.linked_supports,
        vec![
            "SupportSkitteringStonePlayerTwo",
            "SupportMinionInstabilityPlayer",
            "SupportBrutusBrainPlayer",
        ]
    );
    let sess_sw_conflict = imp.session(b_sw_conflict);
    assert_eq!(
        sess_sw_conflict.build().linked_supports,
        vec![
            "SupportSkitteringStonePlayerTwo",
            "SupportMinionInstabilityPlayer",
            "SupportBrutusBrainPlayer",
        ]
    );
    // Selecting the support-granted child (`mainActiveSkill=3`, `TriggeredSkitteringStonePlayerTwo`)
    // in the multi-active group also retains both supports and triggers `conflicting_support_types`.
    let b_sw_granted_conflict = imp.build(&xml_main(1, &[(3, &sw_conflict)]));
    assert_reason(
        &imp.eval(b_sw_granted_conflict, &[CombinedDps]),
        "conflicting_support_types",
    );
}

#[test]
fn wave3a1_banner_refractive_plating_max_tier_deduplication() {
    let imp = imports();
    let spark = gem_xml("SparkPlayer", 20);
    let xml_main = |main_group: usize, groups: &[(u8, &str)]| -> String {
        let skills: String = groups
            .iter()
            .map(|(main, gems)| {
                format!(r#"<Skill enabled="true" mainActiveSkill="{main}">{gems}</Skill>"#)
            })
            .collect();
        format!(
            r#"<PathOfBuilding2><Build level="90" className="Mercenary" mainSocketGroup="{main_group}"/><Skills activeSkillSet="1"><SkillSet id="1">{skills}</SkillSet></Skills></PathOfBuilding2>"#
        )
    };

    let prep_defence = |mut b: BuildSpec, armour: f64, planted: bool| -> BuildSpec {
        b.base_life = 1000.;
        b.base_armour = armour;
        b.base_evasion = 1000.;
        b.scenario.enemy_resists = [0.; 5];
        b.scenario.enemy_hit_damage = Some([0., 1000., 0., 0., 0.]);
        b.scenario.enemy_accuracy = Some(1000.);
        if planted {
            activate(&mut b, ConditionKey::BannerPlanted);
        }
        b
    };

    // Baseline single Dread Banner + Refraction II (`30%` armour-to-elem, `20%` deflection-from-evasion)
    // vs War Banner without Refraction (same two banner auras active, so banner aura bonuses match!).
    let dread_r2 =
        gem_xml("DreadBannerReservationPlayer", 20) + &gem_xml("SupportRefractionPlayerTwo", 1);
    let war_plain = gem_xml("WarBannerReservationPlayer", 20);
    let war_r2 =
        gem_xml("WarBannerReservationPlayer", 20) + &gem_xml("SupportRefractionPlayerTwo", 1);
    let war_r1 = gem_xml("WarBannerReservationPlayer", 20) + &gem_xml("SupportRefractionPlayer", 1);
    let dread_r1 =
        gem_xml("DreadBannerReservationPlayer", 20) + &gem_xml("SupportRefractionPlayer", 1);

    let metrics = &[FireMaxHit, Ehp, MaxLife];
    let b_single_r2 = prep_defence(
        imp.build(&xml_main(
            1,
            &[(1, &spark), (1, &dread_r2), (1, &war_plain)],
        )),
        2000.,
        true,
    );
    let r_single_r2 = checked(imp.eval(b_single_r2, metrics));
    let r_single_r2_deflect = checked(imp.eval(
        prep_defence(
            imp.build(&xml_main(
                1,
                &[(1, &spark), (1, &dread_r2), (1, &war_plain)],
            )),
            0.,
            true,
        ),
        &[Ehp],
    ));

    let b_no_refract = prep_defence(
        imp.build(&xml_main(
            1,
            &[
                (1, &gem_xml("DreadBannerReservationPlayer", 20)),
                (1, &war_plain),
            ],
        )),
        2000.,
        true,
    );
    let r_no_refract = checked(imp.eval(b_no_refract, metrics));
    let r_no_refract_deflect = checked(imp.eval(
        prep_defence(
            imp.build(&xml_main(
                1,
                &[
                    (1, &gem_xml("DreadBannerReservationPlayer", 20)),
                    (1, &war_plain),
                ],
            )),
            0.,
            true,
        ),
        &[Ehp],
    ));
    assert!(
        r_single_r2.metrics[&FireMaxHit] > r_no_refract.metrics[&FireMaxHit],
        "Refraction II must increase FireMaxHit via 30% Armour to Elemental"
    );
    assert!(
        r_single_r2_deflect.metrics[&Ehp] > r_no_refract_deflect.metrics[&Ehp],
        "Refraction II must increase Ehp at 0 Armour via 20% of Evasion as Deflection Rating"
    );

    // 1. BD #12 shape: two secondary planted Banners both linked to Refraction II -> `checked`,
    //    exact Tier II (`30% / 20%`, never double-stacked `60% / 40%`), redundant 2 slots credited!
    let b_dual_r2 = prep_defence(
        imp.build(&xml_main(1, &[(1, &spark), (1, &dread_r2), (1, &war_r2)])),
        2000.,
        true,
    );
    let mut unplanted = b_dual_r2.clone();
    unplanted
        .scenario
        .conditions
        .remove(&ConditionKey::BannerPlanted);
    let resting = checked(imp.session(unplanted).eval_with_sources(metrics));
    let r_dual_r2 = checked(imp.session(b_dual_r2).eval_with_sources(metrics));
    for host in ["DreadBannerReservationPlayer", "WarBannerReservationPlayer"] {
        assert_eq!(
            resting.source_routes[&format!("buff_support:{host}:SupportRefractionPlayerTwo")],
            [pobr_core::SourceRoute::UnplantedBanner]
        );
        assert_eq!(
            r_dual_r2.source_routes[&format!("buff_support:{host}:SupportRefractionPlayerTwo")],
            [pobr_core::SourceRoute::BannerMaximum]
        );
    }
    approx(
        r_dual_r2.metrics[&FireMaxHit],
        r_single_r2.metrics[&FireMaxHit],
    );
    approx(r_dual_r2.metrics[&Ehp], r_single_r2.metrics[&Ehp]);
    assert_eq!(
        r_dual_r2.coverage_gate.modeled_slots,
        r_single_r2.coverage_gate.modeled_slots + 2
    );

    // 2. BD #11 shape: main skill `skill_level` IS a planted Banner (`mainSocketGroup=1` Dread Banner + Refraction II)
    //    alongside a second planted Banner (`DefianceBanner` / `WarBanner` + Refraction II) -> `checked`, exact Tier II!
    let b_main_banner = prep_defence(
        imp.build(&xml_main(1, &[(1, &dread_r2), (1, &war_r2)])),
        2000.,
        true,
    );
    let r_main_banner = checked(imp.eval(b_main_banner, metrics));
    approx(
        r_main_banner.metrics[&FireMaxHit],
        r_single_r2.metrics[&FireMaxHit],
    );
    approx(r_main_banner.metrics[&Ehp], r_single_r2.metrics[&Ehp]);

    // 3. Mixed tiers (Tier I + Tier II in both orders) take max tier (`30% / 20%`, never `50% / 35%` or `20% / 15%`).
    for groups in [
        [(1, dread_r1.as_str()), (1, war_r2.as_str())],
        [(1, dread_r2.as_str()), (1, war_r1.as_str())],
    ] {
        let b_mix = prep_defence(imp.build(&xml_main(1, &groups)), 2000., true);
        let r_mix = checked(imp.eval(b_mix, metrics));
        approx(r_mix.metrics[&FireMaxHit], r_single_r2.metrics[&FireMaxHit]);
        approx(r_mix.metrics[&Ehp], r_single_r2.metrics[&Ehp]);
    }

    // 4. Both Banners still preserve their full `+10` Spirit reservation per Banner (30 + 10 = 40 Spirit each).
    let mut g_dread = communion_group("DreadBannerReservationPlayer");
    g_dread.2.push("SupportRefractionPlayerTwo".into());
    let mut g_war = communion_group("WarBannerReservationPlayer");
    g_war.2.push("SupportRefractionPlayerTwo".into());
    let mut b_res = BuildSpec {
        base_life: 1000.,
        active_buffs: vec![
            level_20("DreadBannerReservationPlayer"),
            level_20("WarBannerReservationPlayer"),
        ],
        active_buff_supports: g_dread
            .2
            .iter()
            .map(|s| ("DreadBannerReservationPlayer".into(), s.clone()))
            .chain(
                g_war
                    .2
                    .iter()
                    .map(|s| ("WarBannerReservationPlayer".into(), s.clone())),
            )
            .collect(),
        life_reserved_groups: vec![g_dread, g_war],
        ..Default::default()
    };
    activate(&mut b_res, ConditionKey::BannerPlanted);
    // Each Banner reserves (30 + 10) * 0.66% = 26.4% of 1000 = 264 Life -> 1000 - 528 = 472 LifeBeforeHit.
    let r_res = checked(imp.eval(b_res, &[LifeBeforeHit]));
    approx(r_res.metrics[&LifeBeforeHit], 472.);

    // 5. Unplanted Banners grant 0% Refractive Plating (`FireMaxHit` and 0-Armour `Ehp` match unplanted baseline).
    let b_unplanted = prep_defence(
        imp.build(&xml_main(1, &[(1, &spark), (1, &dread_r2), (1, &war_r2)])),
        2000.,
        false,
    );
    let r_unplanted = checked(imp.eval(b_unplanted, metrics));
    let r_unplanted_plain = checked(imp.eval(
        prep_defence(imp.build(&xml_main(1, &[(1, &spark)])), 2000., false),
        metrics,
    ));
    approx(
        r_unplanted.metrics[&FireMaxHit],
        r_unplanted_plain.metrics[&FireMaxHit],
    );
    approx(r_unplanted.metrics[&Ehp], r_unplanted_plain.metrics[&Ehp]);

    // 6. `BannerPlanted` OFF + `EnduringLegacy` hosting Banner A with Tier I Refraction (20% / 15%)
    //    alongside unplanted Banner B with Tier II Refraction (30% / 20%) must ONLY apply Tier I,
    //    both via ordinary `active_buffs` and via `take_main_banner_refractive`!
    let legacy_war_r1 = gem_xml("EnduringLegacyReservationPlayer", 20) + &war_r1;
    let legacy_dread_r1 = gem_xml("EnduringLegacyReservationPlayer", 20) + &dread_r1;
    let r_legacy_war_r1 = checked(imp.eval(
        prep_defence(
            imp.build(&xml_main(1, &[(1, &spark), (1, &legacy_war_r1)])),
            2000.,
            false,
        ),
        metrics,
    ));
    let r_legacy_war_r1_deflect = checked(imp.eval(
        prep_defence(
            imp.build(&xml_main(1, &[(1, &spark), (1, &legacy_war_r1)])),
            0.,
            false,
        ),
        &[Ehp],
    ));
    assert!(r_legacy_war_r1.metrics[&FireMaxHit] > r_unplanted_plain.metrics[&FireMaxHit]);
    assert!(r_legacy_war_r1.metrics[&FireMaxHit] < r_single_r2.metrics[&FireMaxHit]);
    assert!(r_legacy_war_r1_deflect.metrics[&Ehp] > r_no_refract_deflect.metrics[&Ehp]);
    assert!(r_legacy_war_r1_deflect.metrics[&Ehp] < r_single_r2_deflect.metrics[&Ehp]);

    // 6a. Ordinary `active_buffs` unplanted T2 Dread Banner alongside EnduringLegacy T1 War Banner.
    let r_buf_t1_vs_unplanted_t2 = checked(imp.eval(
        prep_defence(
            imp.build(&xml_main(
                1,
                &[(1, &spark), (1, &legacy_war_r1), (1, &dread_r2)],
            )),
            2000.,
            false,
        ),
        metrics,
    ));
    approx(
        r_buf_t1_vs_unplanted_t2.metrics[&FireMaxHit],
        r_legacy_war_r1.metrics[&FireMaxHit],
    );
    let r_buf_t1_vs_unplanted_t2_deflect = checked(imp.eval(
        prep_defence(
            imp.build(&xml_main(
                1,
                &[(1, &spark), (1, &legacy_war_r1), (1, &dread_r2)],
            )),
            0.,
            false,
        ),
        &[Ehp],
    ));
    approx(
        r_buf_t1_vs_unplanted_t2_deflect.metrics[&Ehp],
        r_legacy_war_r1_deflect.metrics[&Ehp],
    );

    // 6b. Direct exercise of `take_main_banner_refractive` non-empty `linked_supports` packet path:
    //     detached main Dread Banner + Refraction II (`skill_detached_from_meta == true`) coexisting
    //     with EnduringLegacy + Dread Banner + Refraction I.
    let r_legacy_dread_r1 = checked(imp.eval(
        prep_defence(
            imp.build(&xml_main(1, &[(1, &spark), (1, &legacy_dread_r1)])),
            2000.,
            false,
        ),
        metrics,
    ));
    let r_legacy_dread_r1_deflect = checked(imp.eval(
        prep_defence(
            imp.build(&xml_main(1, &[(1, &spark), (1, &legacy_dread_r1)])),
            0.,
            false,
        ),
        &[Ehp],
    ));
    let b_detached_raw = imp.build(&xml_main(1, &[(1, &dread_r2), (1, &legacy_dread_r1)]));
    assert!(b_detached_raw.skill_detached_from_meta);
    assert_eq!(
        b_detached_raw.linked_supports,
        vec!["SupportRefractionPlayerTwo"]
    );

    let r_detached_off =
        checked(imp.eval(prep_defence(b_detached_raw.clone(), 2000., false), metrics));
    approx(
        r_detached_off.metrics[&FireMaxHit],
        r_legacy_dread_r1.metrics[&FireMaxHit],
    );
    assert_eq!(
        r_detached_off.buff_stats["DreadBannerPlayer"],
        r_legacy_dread_r1.buff_stats["DreadBannerPlayer"]
    );
    let r_detached_off_deflect =
        checked(imp.eval(prep_defence(b_detached_raw.clone(), 0., false), &[Ehp]));
    approx(
        r_detached_off_deflect.metrics[&Ehp],
        r_legacy_dread_r1_deflect.metrics[&Ehp],
    );

    // Turning `BannerPlanted` ON switches Dread Banner to the detached standalone copy:
    // Enduring Legacy's Refraction I (-2 slots) and area penalty (-1 slot) are dropped,
    // while standalone Refraction II (+2 slots) activates, restoring 100% area_mult and
    // matching the pure standalone `r_single_r2` result.
    let r_detached_on =
        checked(imp.eval(prep_defence(b_detached_raw.clone(), 2000., true), metrics));
    assert!(r_detached_on.metrics[&FireMaxHit] > r_detached_off.metrics[&FireMaxHit]);
    approx(
        r_detached_on.metrics[&FireMaxHit],
        r_single_r2.metrics[&FireMaxHit],
    );
    approx(
        r_detached_on.buff_stats["DreadBannerPlayer"]["area_mult"],
        100.,
    );
    assert_eq!(
        r_detached_on.coverage_gate.modeled_slots,
        r_detached_off.coverage_gate.modeled_slots - 1
    );
    let r_detached_on_deflect = checked(imp.eval(prep_defence(b_detached_raw, 0., true), &[Ehp]));
    assert!(r_detached_on_deflect.metrics[&Ehp] > r_detached_off_deflect.metrics[&Ehp]);
    approx(
        r_detached_on_deflect.metrics[&Ehp],
        r_single_r2_deflect.metrics[&Ehp],
    );

    // 6c. Direct exercise of `take_main_banner_refractive` `SupportSpec` (`out.supports`) path:
    //     - non-meta unplanted main Dread Banner + T2 `SupportSpec` alongside EnduringLegacy War Banner T1
    //       stays at T1 when `BannerPlanted` is OFF and upgrades to T2 (+2 modeled slots) when ON;
    //     - `is_main_meta_child()` main Dread Banner + T2 `SupportSpec` cleans `main_host` (`EnduringLegacy`)
    //       and activates T2 via `main_legacy_active` even when `BannerPlanted` is OFF.
    let refract_two_spec = || pobr_core::SupportSpec {
        id: "SupportRefractionPlayerTwo".into(),
        packet: skill_pkt(
            "custom_refract_two",
            "SupportRefractionPlayerTwo",
            &[
                (
                    "support_tempered_valour_%_armour_to_apply_to_elemental_damage",
                    30.,
                ),
                (
                    "support_tempered_valour_deflection_rating_%_of_evasion_rating",
                    20.,
                ),
            ],
        ),
    };
    let dread_plain = gem_xml("DreadBannerReservationPlayer", 20);
    let b_spec_base = imp.build(&xml_main(1, &[(1, &dread_plain), (1, &legacy_war_r1)]));
    let r_spec_base_off =
        checked(imp.eval(prep_defence(b_spec_base.clone(), 2000., false), metrics));
    let r_spec_base_on = checked(imp.eval(prep_defence(b_spec_base, 2000., true), metrics));
    let mut b_spec_vs_legacy = imp.build(&xml_main(1, &[(1, &dread_plain), (1, &legacy_war_r1)]));
    b_spec_vs_legacy.supports.push(refract_two_spec());
    let r_spec_off = checked(imp.eval(
        prep_defence(b_spec_vs_legacy.clone(), 2000., false),
        metrics,
    ));
    approx(
        r_spec_off.metrics[&FireMaxHit],
        r_legacy_war_r1.metrics[&FireMaxHit],
    );
    assert_eq!(
        r_spec_off.coverage_gate.modeled_slots,
        r_spec_base_off.coverage_gate.modeled_slots
    );
    let r_spec_on = checked(imp.eval(prep_defence(b_spec_vs_legacy, 2000., true), metrics));
    assert!(r_spec_on.metrics[&FireMaxHit] > r_spec_off.metrics[&FireMaxHit]);
    assert!(r_spec_on.buff_stats.contains_key("DreadBannerPlayer"));
    assert_eq!(
        r_spec_on.coverage_gate.modeled_slots,
        r_spec_base_on.coverage_gate.modeled_slots + 2
    );

    let legacy_dread_plain = gem_xml("EnduringLegacyReservationPlayer", 20) + &dread_plain;
    let mut b_meta_child_spec = imp.build(&xml_main(1, &[(2, &legacy_dread_plain)]));
    b_meta_child_spec.supports.push(refract_two_spec());
    let r_meta_child_spec =
        checked(imp.eval(prep_defence(b_meta_child_spec, 2000., false), metrics));
    assert!(
        r_meta_child_spec
            .buff_stats
            .contains_key("DreadBannerPlayer")
    );
    assert!(r_meta_child_spec.metrics[&FireMaxHit] > r_legacy_dread_r1.metrics[&FireMaxHit]);
}

#[test]
fn wave3_polish_grant_closure_host_matching_and_session_init() {
    let imp = imports();
    let xml_main = |main_group: usize, groups: &[(u8, &str)]| -> String {
        let skills: String = groups
            .iter()
            .map(|(main, gems)| {
                format!(r#"<Skill enabled="true" mainActiveSkill="{main}">{gems}</Skill>"#)
            })
            .collect();
        format!(
            r#"<PathOfBuilding2><Build level="90" className="Witch" mainSocketGroup="{main_group}"/><Skills activeSkillSet="1"><SkillSet id="1">{skills}</SkillSet></Skills></PathOfBuilding2>"#
        )
    };

    // 1. Fixed-point grant closure in `GroupRpn`: native grant `ConvalescencePlayer ->
    //    ConvalescenceActivePlayer` claims `SupportSoulbreakerPlayer`, which grants
    //    `TriggeredSoulbreakerPlayer` (`Area`), so `SupportConcentratedAreaPlayer` must NOT be
    //    stripped from `ConvalescencePlayer` -> fails closed with `unmodeled_buff_support`.
    let fb_convalescence = gem_xml("FireballPlayer", 20)
        + &gem_xml("ConvalescencePlayer", 20)
        + &gem_xml("SupportSoulbreakerPlayer", 1)
        + &gem_xml("SupportConcentratedAreaPlayer", 1);
    let b_fb_conv = imp.build(&xml_main(1, &[(1, &fb_convalescence)]));
    assert!(
        b_fb_conv.active_buff_supports.iter().any(|(bf, sup)| {
            bf == "ConvalescencePlayer" && sup == "SupportConcentratedAreaPlayer"
        }),
        "ConvalescencePlayer must retain SupportConcentratedAreaPlayer via TriggeredSoulbreakerPlayer: {:?}",
        b_fb_conv.active_buff_supports
    );
    let r_fb_conv = imp.eval(b_fb_conv, &[CombinedDps]);
    assert!(!r_fb_conv.complete);
    assert_reason(&r_fb_conv, "unmodeled_buff_support");

    // 2. `route_grant` expands native grants (`ConvalescencePlayer`, `ScapegoatPlayer`,
    //    `AncestralCryPlayer`) instead of falsely reporting `invalid_skill_grant`.
    for (owner, support, granted) in [
        (
            "ConvalescencePlayer",
            "SupportSoulbreakerPlayer",
            "TriggeredSoulbreakerPlayer",
        ),
        (
            "ScapegoatPlayer",
            "SupportVolatileShadesPlayer",
            "TriggeredVolatileShadesExplosionPlayer",
        ),
        (
            "AncestralCryPlayer",
            "SupportBrambleslamPlayer",
            "TriggeredBrambleslamPlayer",
        ),
    ] {
        let grp = gem_xml(owner, 20) + &gem_xml(support, 1);
        let b_grant = imp.build(&xml_main(1, &[(2, &grp)]));
        assert_eq!(b_grant.skill_parent.as_deref(), Some(owner));
        assert_eq!(b_grant.skill_level, Some((granted.into(), 20)));
        let r_grant = imp.eval(b_grant, &[CombinedDps]);
        assert!(
            !r_grant
                .coverage_gate
                .unsupported
                .iter()
                .any(|u| u.reason == "invalid_skill_grant"),
            "{owner} + {support} -> {granted} must not report invalid_skill_grant: {:?}",
            r_grant.coverage_gate.unsupported
        );
    }

    // 3. 2-hop grant closure: `ShockwaveTotemPlayer -> SupportTotemicAegisPlayer ->
    //    TriggeredSupportTotemicAegisPlayer [CanCreateStoneElementals] ->
    //    SupportSkitteringStonePlayer -> TriggeredSkitteringStonePlayer [CreatesMinion] ->
    //    SupportMinionInstabilityPlayer` (zero `inapplicable_support`).
    let mut b_2hop = skill("ShockwaveTotemPlayer", 20);
    link_main_support(&mut b_2hop, "SupportTotemicAegisPlayer");
    link_main_support(&mut b_2hop, "SupportSkitteringStonePlayer");
    link_main_support(&mut b_2hop, "SupportMinionInstabilityPlayer");
    let r_2hop = imp.eval(b_2hop, &[CombinedDps]);
    assert!(
        !r_2hop
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.reason == "inapplicable_support"),
        "2-hop grant chain must claim SupportMinionInstabilityPlayer cleanly: {:?}",
        r_2hop.coverage_gate.unsupported
    );

    // 4a. Multi-active non-first grant host: `[BlasphemyPlayer (Lv14), DespairPlayer (Lv20),
    //     SupportDoedresUndoingPlayer, SupportVitalityPlayer]` selecting `ChaosFrogExplosionPlayer`
    //     picks `DespairPlayer` (Lv20) as `skill_parent` and preserves meta-forwarded
    //     `SupportVitalityPlayer` through `route_grant`.
    let blasp_despair = gem_xml("BlasphemyPlayer", 14)
        + &gem_xml("DespairPlayer", 20)
        + &gem_xml("SupportDoedresUndoingPlayer", 1)
        + &gem_xml("SupportVitalityPlayer", 1);
    let mut b_blasp_frog = imp.build(&xml_main(1, &[(3, &blasp_despair)]));
    assert_eq!(b_blasp_frog.skill_parent.as_deref(), Some("DespairPlayer"));
    assert_eq!(
        b_blasp_frog.skill_level,
        Some(level_20("ChaosFrogExplosionPlayer"))
    );
    assert!(
        b_blasp_frog
            .active_buff_supports
            .iter()
            .any(|(bf, sup)| bf == "DespairPlayer" && sup == "SupportVitalityPlayer")
    );
    b_blasp_frog.base_life = 1000.;
    let r_blasp_frog = checked(imp.eval(b_blasp_frog.clone(), &[CombinedDps, LifeRegen]));
    assert!(r_blasp_frog.metrics[&CombinedDps] > 0.);
    assert!(
        r_blasp_frog.metrics[&LifeRegen] >= 10.,
        "DespairPlayer must retain meta-forwarded SupportVitalityPlayer regen: {:?}",
        r_blasp_frog.metrics
    );
    // Also verify `route_grant` preserves an existing meta-forwarded `active_buff_supports` entry
    // even when `linked_supports` only carries `SupportDoedresUndoingPlayer`.
    let mut b_manual_meta = b_blasp_frog.clone();
    b_manual_meta.linked_supports = vec!["SupportDoedresUndoingPlayer".into()];
    b_manual_meta
        .linked_support_levels
        .retain(|(s, _)| s == "SupportDoedresUndoingPlayer");
    let r_manual_meta = checked(imp.eval(b_manual_meta, &[CombinedDps, LifeRegen]));
    approx(
        r_manual_meta.metrics[&LifeRegen],
        r_blasp_frog.metrics[&LifeRegen],
    );
    // Removing `SupportVitalityPlayer` via `RemoveLinkedSupport` or `SetSkillGroup` must clear
    // its stale `active_buff_supports` entry and drop `LifeRegen` back to 0.
    let sess_bf = imp.session(b_blasp_frog.clone());
    let r_rm_vit = checked(sess_bf.eval_patched(
        &[BuildPatch::RemoveLinkedSupport {
            id: "SupportVitalityPlayer".into(),
        }],
        &[CombinedDps, LifeRegen],
    ));
    approx(r_rm_vit.metrics[&LifeRegen], 0.);
    let r_set_vit = checked(sess_bf.eval_patched(
        &[BuildPatch::SetSkillGroup {
            skill_level: level_20("ChaosFrogExplosionPlayer"),
            skill_parent: Some("DespairPlayer".into()),
            trigger_group: None,
            skill_quality: 0,
            skill_corrupted: false,
            skill_detached_from_meta: false,
            skill_set_index: 0,
            linked_supports: vec!["SupportDoedresUndoingPlayer".into()],
            linked_support_levels: Vec::new(),
            linked_group_actives: vec!["BlasphemyPlayer".into(), "DespairPlayer".into()],
            linked_group_active_gems: Vec::new(),
            edit_active_group: true,
            active_minion: None,
            has_squire: false,
        }],
        &[CombinedDps, LifeRegen],
    ));
    approx(r_set_vit.metrics[&LifeRegen], 0.);

    // Non-meta host: removing an unmodeled buff support from `ChaosFrogExplosionPlayer` clears
    // the stale `("DespairPlayer", "SupportSwiftAfflictionPlayerTwo")` link cleanly.
    let despair_swift = gem_xml("DespairPlayer", 20)
        + &gem_xml("SupportDoedresUndoingPlayer", 1)
        + &gem_xml("SupportSwiftAfflictionPlayerTwo", 1);
    let b_despair_swift = imp.build(&xml_main(1, &[(2, &despair_swift)]));
    let sess_ds = imp.session(b_despair_swift);
    let r_ds_removed = checked(sess_ds.eval_patched(
        &[BuildPatch::RemoveLinkedSupport {
            id: "SupportSwiftAfflictionPlayerTwo".into(),
        }],
        &[CombinedDps],
    ));
    assert!(r_ds_removed.metrics[&CombinedDps] > 0.);

    // Independent second group `[Despair (Lv20), DoedresUndoing, Vitality]` alongside
    // Group 1 `[Blasphemy (Lv14), Despair (Lv15)]` must mark `skill_detached_from_meta = true`,
    // keep `LifeRegen == 0.`, and fail closed on `SupportVitalityPlayer` as `inapplicable_support`.
    let blasp_only = gem_xml("BlasphemyPlayer", 14) + &gem_xml("DespairPlayer", 15);
    let standalone_frog = gem_xml("DespairPlayer", 20)
        + &gem_xml("SupportDoedresUndoingPlayer", 1)
        + &gem_xml("SupportVitalityPlayer", 1);
    let mut b_detached_frog = imp.build(&xml_main(2, &[(1, &blasp_only), (2, &standalone_frog)]));
    b_detached_frog.base_life = 1000.;
    assert!(b_detached_frog.skill_detached_from_meta);
    let r_detached_frog = imp.eval(b_detached_frog, &[CombinedDps, LifeRegen]);
    approx(r_detached_frog.metrics[&LifeRegen], 0.);
    assert_rejected_stat(
        &r_detached_frog,
        "inapplicable_support",
        "SupportVitalityPlayer",
    );

    // 4b. Multi-active non-first grant host: `[UnearthPlayer (Lv10), ShieldWallPlayer (Lv20),
    //     SupportSkitteringStonePlayer]` selecting `TriggeredSkitteringStonePlayer` picks
    //     `ShieldWallPlayer` (Lv20, corrupted) as `skill_parent`, NOT `UnearthPlayer` (Lv10).
    let unearth_sw = gem_xml("UnearthPlayer", 10)
        + r#"<Gem skillId="ShieldWallPlayer" level="20" quality="0" corrupted="true" enabled="true"/>"#
        + r#"<Gem skillId="SupportSkitteringStonePlayer" level="1" skillMinion="SkitteringStone" skillMinionSkill="1"/>"#;
    let b_unearth_sw = imp.build(&xml_main(1, &[(3, &unearth_sw)]));
    assert_eq!(
        b_unearth_sw.skill_parent.as_deref(),
        Some("ShieldWallPlayer")
    );
    assert_eq!(
        b_unearth_sw.skill_level,
        Some(level_20("TriggeredSkitteringStonePlayer"))
    );
    assert!(b_unearth_sw.skill_corrupted);
    let actor = "Metadata/Monsters/Bugbot/BugbotRockyNoEmergePlayerSummoned";
    assert_eq!(b_unearth_sw.active_minion, Some((actor.into(), 20, 1)));
    let stone = gem_xml("EarthshatterPlayer", 20)
        + r#"<Gem skillId="SupportSkitteringStonePlayerTwo" level="1" skillMinion="SkitteringStone" skillMinionSkill="1"/>"#;
    assert_eq!(
        imp.build(&xml_main(1, &[(2, &stone)])).active_minion,
        b_unearth_sw.active_minion
    );
    assert_eq!(imp.build(&xml_main(1, &[(1, &stone)])).active_minion, None);
    let web = BuildSpec {
        skill_parent: Some("UnearthPlayer".into()),
        skill_level: Some(("TriggeredSkitteringStonePlayer".into(), 10)),
        linked_group_active_gems: vec![
            ("UnearthPlayer".into(), 10, false),
            ("ShieldWallPlayer".into(), 20, true),
        ],
        linked_supports: vec!["SupportSkitteringStonePlayer".into()],
        active_minion: Some((actor.into(), 10, 1)),
        ..Default::default()
    };
    assert_eq!(
        imp.session(web).build().active_minion,
        b_unearth_sw.active_minion
    );

    // 5. `Session::init` syncs `projects_buff()` main skill supports into `active_buff_supports`
    //    so a subsequent `SetSkillGroup` to `SparkPlayer` preserves `ManaTempestPlayer` duration
    //    scaling even when `active_buff_supports` started empty.
    let mut mt_init = BuildSpec {
        skill_level: Some(level_20("ManaTempestPlayer")),
        active_buffs: vec![level_20("ManaTempestPlayer")],
        linked_supports: vec![
            "SupportUhtredsRitePlayer".into(),
            "ProlongedDurationSupportPlayerTwo".into(),
        ],
        active_buff_supports: Vec::new(),
        ..Default::default()
    };
    activate(&mut mt_init, ConditionKey::OverflowingChalice);
    let mut sess_mt = imp.session(mt_init);
    let r_mt_before = checked(sess_mt.eval(&[CombinedDps]));
    approx(
        r_mt_before.buff_stats["ManaTempestPlayer"]["duration_mult"],
        135.,
    );
    approx(
        r_mt_before.buff_stats["ManaTempestPlayer"]["overflowing_chalice_duration_seconds"],
        1.35,
    );
    sess_mt.apply_patch(&BuildPatch::SetSkillGroup {
        skill_level: level_20("SparkPlayer"),
        skill_parent: None,
        trigger_group: None,
        skill_quality: 0,
        skill_corrupted: false,
        skill_detached_from_meta: false,
        skill_set_index: 0,
        linked_supports: Vec::new(),
        linked_support_levels: Vec::new(),
        linked_group_actives: Vec::new(),
        linked_group_active_gems: Vec::new(),
        edit_active_group: false,
        active_minion: None,
        has_squire: false,
    });
    let r_mt_after = checked(sess_mt.eval(&[CombinedDps]));
    approx(
        r_mt_after.buff_stats["ManaTempestPlayer"]["duration_mult"],
        135.,
    );
    approx(
        r_mt_after.buff_stats["ManaTempestPlayer"]["overflowing_chalice_duration_seconds"],
        1.35,
    );

    // 6. Shared authoritative multi-active grant host resolution via `linked_group_active_gems`:
    //    `WolfPackPlayer Lv10 + ArcPlayer Lv20 + SupportBoneShrapnelPlayer` (`mainActiveSkill=3`)
    //    gives `WolfPackPlayer` `Hit` via `minion_skill_types`, so Core resolves host to
    //    `WolfPackPlayer` Lv10 (NOT `ArcPlayer` Lv20) across XML, Web `BuildSpec`, and `SetSkillGroup`.
    let wolf_arc_bone = gem_xml("WolfPackPlayer", 10)
        + &gem_xml("ArcPlayer", 20)
        + &gem_xml("SupportBoneShrapnelPlayer", 1);
    let b_xml_bone = imp.build(&xml_main(1, &[(3, &wolf_arc_bone)]));
    assert_eq!(b_xml_bone.skill_parent.as_deref(), Some("WolfPackPlayer"));
    assert_eq!(
        b_xml_bone.skill_level,
        Some(("TriggeredBoneShrapnelPlayer".into(), 10))
    );
    let r_xml_bone = imp.eval(b_xml_bone.clone(), &[CombinedDps]);
    assert!(
        !r_xml_bone
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.reason == "invalid_skill_grant"),
        "WolfPackPlayer + SupportBoneShrapnelPlayer must not fail grant validation: {:?}",
        r_xml_bone.coverage_gate.unsupported
    );
    assert!(
        r_xml_bone
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.instance_id.0 == "active_skill:TriggeredBoneShrapnelPlayer:10")
    );

    // Web-shaped `BuildSpec` with wrong placeholder host (`ArcPlayer` Lv20) + `linked_group_active_gems`.
    let mut b_web_bone = b_xml_bone.clone();
    b_web_bone.skill_parent = Some("ArcPlayer".into());
    b_web_bone.skill_level = Some(level_20("TriggeredBoneShrapnelPlayer"));
    b_web_bone.linked_group_actives = vec!["WolfPackPlayer".into(), "ArcPlayer".into()];
    b_web_bone.linked_group_active_gems = vec![
        ("WolfPackPlayer".into(), 10, false),
        ("ArcPlayer".into(), 20, false),
    ];
    let sess_web_bone = imp.session(b_web_bone);
    assert!(sess_web_bone.build().linked_group_active_gems.is_empty());
    assert_eq!(
        sess_web_bone.build().skill_parent.as_deref(),
        Some("WolfPackPlayer")
    );
    assert_eq!(
        sess_web_bone.build().skill_level,
        Some(("TriggeredBoneShrapnelPlayer".into(), 10))
    );
    let r_web_bone = sess_web_bone.eval(&[CombinedDps]);
    approx(
        r_web_bone.metrics[&CombinedDps],
        r_xml_bone.metrics[&CombinedDps],
    );
    assert_eq!(r_web_bone.coverage_gate, r_xml_bone.coverage_gate);

    // `SetSkillGroup` patch from a different active skill with placeholder `ArcPlayer` Lv20.
    let sess_bone_patch = imp.session(imp.build(&xml_main(1, &[(2, &wolf_arc_bone)])));
    let r_patch_bone = sess_bone_patch.eval_patched(
        &[BuildPatch::SetSkillGroup {
            skill_level: level_20("TriggeredBoneShrapnelPlayer"),
            skill_parent: Some("ArcPlayer".into()),
            trigger_group: None,
            skill_quality: 0,
            skill_corrupted: false,
            skill_detached_from_meta: false,
            skill_set_index: 0,
            linked_supports: vec!["SupportBoneShrapnelPlayer".into()],
            linked_support_levels: Vec::new(),
            linked_group_actives: vec!["WolfPackPlayer".into(), "ArcPlayer".into()],
            linked_group_active_gems: vec![
                ("WolfPackPlayer".into(), 10, false),
                ("ArcPlayer".into(), 20, false),
            ],
            edit_active_group: false,
            active_minion: None,
            has_squire: false,
        }],
        &[CombinedDps],
    );
    assert_eq!(
        r_patch_bone.skill_level,
        Some(("TriggeredBoneShrapnelPlayer".into(), 10))
    );
    approx(
        r_patch_bone.metrics[&CombinedDps],
        r_xml_bone.metrics[&CombinedDps],
    );
    assert_eq!(r_patch_bone.coverage_gate, r_xml_bone.coverage_gate);

    // `[BlasphemyPlayer Lv14, DespairPlayer Lv20 (corrupted=true), SupportDoedresUndoingPlayer]`
    // via `SetSkillGroup` with placeholder `BlasphemyPlayer` Lv14 resolves to `DespairPlayer` Lv20
    // (corrupted=true, detached=false), strictly exceeds Lv14 DPS, and matches XML (`complete = true`).
    let blasp_despair_corr = gem_xml("BlasphemyPlayer", 14)
        + r#"<Gem skillId="DespairPlayer" level="20" quality="0" corrupted="true" enabled="true"/>"#
        + &gem_xml("SupportDoedresUndoingPlayer", 1);
    let b_xml_bdc = imp.build(&xml_main(1, &[(3, &blasp_despair_corr)]));
    let r_xml_bdc = checked(imp.eval(b_xml_bdc.clone(), &[CombinedDps]));
    let mut b_lv14_bdc = b_xml_bdc;
    b_lv14_bdc.skill_level = Some(("ChaosFrogExplosionPlayer".into(), 14));
    let r_lv14_bdc = checked(imp.eval(b_lv14_bdc, &[CombinedDps]));
    assert!(
        r_xml_bdc.metrics[&CombinedDps] > r_lv14_bdc.metrics[&CombinedDps] * 1.5,
        "Lv20 ChaosFrogExplosionPlayer ({}) must exceed Lv14 ({})",
        r_xml_bdc.metrics[&CombinedDps],
        r_lv14_bdc.metrics[&CombinedDps]
    );
    let mut sess_bdc = imp.session(imp.build(&xml_main(1, &[(1, &blasp_despair_corr)])));
    sess_bdc.apply_patch(&BuildPatch::SetSkillGroup {
        skill_level: ("ChaosFrogExplosionPlayer".into(), 14),
        skill_parent: Some("BlasphemyPlayer".into()),
        trigger_group: None,
        skill_quality: 0,
        skill_corrupted: false,
        skill_detached_from_meta: true,
        skill_set_index: 0,
        linked_supports: vec!["SupportDoedresUndoingPlayer".into()],
        linked_support_levels: Vec::new(),
        linked_group_actives: vec!["BlasphemyPlayer".into(), "DespairPlayer".into()],
        linked_group_active_gems: vec![
            ("BlasphemyPlayer".into(), 14, false),
            ("DespairPlayer".into(), 20, true),
        ],
        edit_active_group: false,
        active_minion: None,
        has_squire: false,
    });
    assert!(sess_bdc.build().linked_group_active_gems.is_empty());
    assert_eq!(
        sess_bdc.build().skill_parent.as_deref(),
        Some("DespairPlayer")
    );
    assert_eq!(
        sess_bdc.build().skill_level,
        Some(level_20("ChaosFrogExplosionPlayer"))
    );
    assert!(sess_bdc.build().skill_corrupted);
    assert!(!sess_bdc.build().skill_detached_from_meta);
    let r_set_bdc = checked(sess_bdc.eval(&[CombinedDps]));
    assert_eq!(
        r_set_bdc.skill_level,
        Some(level_20("ChaosFrogExplosionPlayer"))
    );
    approx(
        r_set_bdc.metrics[&CombinedDps],
        r_xml_bdc.metrics[&CombinedDps],
    );
}

#[test]
fn passive_grant_stub_preserves_links_selection_and_full_dps() {
    let data = imports();
    let banner_tree = r#"<Tree><Spec nodes="36189"><Overrides><VariantOverride nodeId="36189" effectId="44073"/></Overrides></Spec></Tree>"#;

    // 1. Passive-only `CulturalBannerVaalPlayer` (`Bannerlord` Tree:36189) split across a supported
    //    untagged socket group and an unlinked `Tree:36189` stub coalesces cleanly in either order,
    //    preserves `mainSocketGroup` after removal, excludes the passive grant from `socketed_skills`,
    //    round-trips without `<PoBR>` delta, and deactivates when node 36189 is refunded.
    for reversed in [false, true] {
        let supported = format!(
            r#"<Skill{}><Gem skillId="CulturalBannerVaalPlayer" level="20" quality="0"/>
               <Gem skillId="SupportIncreaseLimitPlayerTwo" level="1"/>
               <Gem skillId="ProlongedDurationSupportPlayerTwo" level="1"/>
               <Gem skillId="SupportMagnifiedAreaPlayerTwo" level="1"/></Skill>"#,
            if reversed {
                r#" source="Tree:36189""#
            } else {
                ""
            }
        );
        let stub = format!(
            r#"<Skill{} includeInFullDPS="true"><Gem skillId="CulturalBannerVaalPlayer" level="20" quality="0" corrupted="false"/></Skill>"#,
            if reversed {
                ""
            } else {
                r#" source="Tree:36189""#
            }
        );
        let xml = format!(
            r#"<PathOfBuilding2><Build level="90" className="Duelist" ascendClassName="Duelist2" mainSocketGroup="3"/>
            {banner_tree}
            <Skills>{supported}{stub}<Skill><Gem skillId="SunderPlayer" level="20"/></Skill></Skills>
            {EMPTY_ITEMS}</PathOfBuilding2>"#
        );
        let code = encode_pob_xml(&xml);
        let (b, reimported) = data.round_trip(&code);
        assert_eq!(b.skill_level, Some(level_20("SunderPlayer")));
        assert_eq!(b.socketed_skills, ["SunderPlayer"]);
        assert_eq!(b.skill_nodes.get("CulturalBannerVaalPlayer"), Some(&36189));
        assert_eq!(b.active_buffs, [level_20("CulturalBannerVaalPlayer")]);
        assert!(
            !b.import_unsupported
                .iter()
                .any(|u| u.reason == "conflicting_duplicate_buff"),
            "provably redundant passive-only grant stub must not fail closed: {:?}",
            b.import_unsupported
        );
        let meta = reimported.meta.as_ref().unwrap();
        assert_eq!(meta.skill_groups.len(), 2);
        assert_eq!(meta.main_socket_group, 2);
        assert_eq!(meta.skill_groups[0].source.as_deref(), Some("Tree:36189"));
        assert_eq!(b.reservation_groups, reimported.build.reservation_groups);
        assert_eq!(b.reservation_groups.as_ref().unwrap()[1].id, "grp_2");
        assert!(meta.skill_groups[0].include_in_full_dps);
        assert_eq!(reimported.build.socketed_skills, ["SunderPlayer"]);
        assert_eq!(reimported.build.import_unsupported, b.import_unsupported);

        let active_rep = checked(data.eval(b, &[CombinedDps]));
        assert!(
            active_rep
                .buff_stats
                .contains_key("CulturalBannerVaalPlayer")
        );
        let mut refunded = reimported.build;
        refunded.allocated_passives.clear();
        let refunded_rep = checked(data.eval(refunded, &[CombinedDps]));
        assert!(
            !refunded_rep
                .buff_stats
                .contains_key("CulturalBannerVaalPlayer")
        );
    }

    // Counterexample 1a: Passive-only copies that differ in level or both carry distinct supports
    // are NOT redundant and must stay fail-closed with exact source evidence.
    let xml_passive_conflict = format!(
        r#"<PathOfBuilding2><Build level="90" className="Duelist" ascendClassName="Duelist2" mainSocketGroup="1"/>
        {banner_tree}
        <Skills>
          <Skill><Gem skillId="SunderPlayer" level="20"/></Skill>
          <Skill><Gem skillId="CulturalBannerVaalPlayer" level="20" quality="0"/>
            <Gem skillId="ProlongedDurationSupportPlayerTwo" level="1"/></Skill>
          <Skill source="Tree:36189"><Gem skillId="CulturalBannerVaalPlayer" level="18" quality="0"/></Skill>
        </Skills>{EMPTY_ITEMS}</PathOfBuilding2>"#
    );
    let rep_passive_conflict = data.eval(data.build(&xml_passive_conflict), &[CombinedDps]);
    assert_rejected_stat(
        &rep_passive_conflict,
        "conflicting_duplicate_buff",
        "CulturalBannerVaalPlayer",
    );
    assert!(
        rep_passive_conflict.coverage_gate.unsupported.iter().any(|u| {
            u.reason == "conflicting_duplicate_buff"
                && u.instance_id.0
                    == "duplicate_buff:CulturalBannerVaalPlayer:#2[socket lv=20 q=0 sup=ProlongedDurationSupportPlayerTwo] vs #3[Tree:36189 lv=18 q=0 sup=none]"
        }),
        "unexpected duplicate diagnostic: {:?}",
        rep_passive_conflict.coverage_gate.unsupported
    );
}

#[test]
fn duplicate_buffs_preserve_conflict_sources_across_weapon_sets_and_export() {
    let data = imports();
    // Unlinked item-granted buff stubs dominated on every gem property by a supported/stronger
    // active copy resolve cleanly in either XML group order without emitting `<PoBR>` delta.
    let amulet_raw = "Rarity: RARE\nOblivion Collar\nLament Amulet\nImplicits: 1\nGrants Skill: Level 18 Herald of Ash";
    let socket_herald = r#"<Skill set1="true" set2="false" set3="false">
            <Gem skillId="HeraldOfAshPlayer" level="18" quality="0" statSetIndex="2"/>
            <Gem skillId="SupportFireMasteryPlayer" level="1"/>
            <Gem skillId="SupportMagnifiedAreaPlayerTwo" level="1"/>
          </Skill>"#;
    let amulet_herald = |lvl: u16| {
        format!(
            r#"<Skill set1="true" set2="false" set3="false" slot="Amulet" source="Item:18:Oblivion Collar, Lament Amulet">
            <Gem skillId="HeraldOfAshPlayer" level="{lvl}" quality="0" corrupted="false"/>
          </Skill>"#
        )
    };
    for (first, second) in [
        (socket_herald.to_owned(), amulet_herald(18)),
        (amulet_herald(14), socket_herald.to_owned()),
    ] {
        let xml_dom = format!(
            r#"<PathOfBuilding2><Build level="90" className="Duelist" mainSocketGroup="1"/>
            {EMPTY_TREE}
            <Skills>
              <Skill set1="true" set2="false" set3="false"><Gem skillId="SunderPlayer" level="20"/></Skill>
              {first}
              {second}
            </Skills>
            <Items activeItemSet="1" weaponSet="2">
              <Item id="18">{amulet_raw}</Item>
              <ItemSet id="1" weaponSet="2"><Slot name="Amulet" itemId="18"/></ItemSet>
            </Items></PathOfBuilding2>"#
        );
        let (b_dom, reimp_dom) = data.round_trip(&encode_pob_xml(&xml_dom));
        assert!(
            !b_dom
                .import_unsupported
                .iter()
                .any(|u| u.reason == "conflicting_duplicate_buff"),
            "dominated unlinked item stub should resolve cleanly: {:?}",
            b_dom.import_unsupported
        );
        assert_eq!(b_dom.active_buffs, vec![("HeraldOfAshPlayer".into(), 18)]);
        assert_eq!(b_dom.active_buff_supports.len(), 2);
        assert_eq!(reimp_dom.build.import_unsupported, b_dom.import_unsupported);
        let rep_dom = checked(data.eval(b_dom, &[CombinedDps]));
        assert!(rep_dom.buff_stats.contains_key("HeraldOfAshPlayer"));
    }

    // Counterexample: a higher-level unlinked item grant vs lower-level linked socket gem is NOT
    // dominated and must fail closed with exact slot/item provenance.
    let xml_ambig_item = format!(
        r#"<PathOfBuilding2><Build level="90" className="Duelist" mainSocketGroup="1"/>
        {EMPTY_TREE}
        <Skills>
          <Skill set1="true" set2="false" set3="false"><Gem skillId="SunderPlayer" level="20"/></Skill>
          {socket_herald}
          {}
        </Skills>
        <Items activeItemSet="1" weaponSet="2">
          <Item id="18">{amulet_raw}</Item>
          <ItemSet id="1" weaponSet="2"><Slot name="Amulet" itemId="18"/></ItemSet>
        </Items></PathOfBuilding2>"#,
        amulet_herald(20),
    );
    let code_ambig = encode_pob_xml(&xml_ambig_item);
    let (b_ambig, reimp_ambig) = data.round_trip(&code_ambig);
    let expected_inst = "duplicate_buff:HeraldOfAshPlayer:#2[socket lv=18 q=0 sup=SupportFireMasteryPlayer+SupportMagnifiedAreaPlayerTwo] vs #3[Amulet(Item:18:Oblivion Collar, Lament Amulet) lv=20 q=0 sup=none]";
    assert!(
        b_ambig
            .import_unsupported
            .iter()
            .any(|u| u.reason == "conflicting_duplicate_buff" && u.instance_id.0 == expected_inst),
        "expected exact item-grant conflict evidence, got {:?}",
        b_ambig.import_unsupported
    );
    assert_eq!(
        reimp_ambig.build.import_unsupported,
        b_ambig.import_unsupported
    );
    let rep_ambig = data.eval(b_ambig, &[CombinedDps]);
    assert_rejected_stat(
        &rep_ambig,
        "conflicting_duplicate_buff",
        "HeraldOfAshPlayer",
    );

    // Dual weapon grants: an unlinked lower-level off-hand copy is dominated by the linked
    // main-hand copy, whereas two linked weapon copies fail closed with exact weapon-slot evidence.
    let sword_19 = "Rarity: UNIQUE\nSable Edge\nCovetous Blade\nImplicits: 1\nGrants Skill: Level 19 Feasting Blade";
    let sword_18 = "Rarity: UNIQUE\nSable Edge\nCovetous Blade\nImplicits: 1\nGrants Skill: Level 18 Feasting Blade";
    let dual_xml = |w2_sup: &str| {
        format!(
            r#"<PathOfBuilding2><Build level="90" className="Duelist" mainSocketGroup="1"/>
        {EMPTY_TREE}
        <Skills>
          <Skill set1="true" set2="false" set3="false"><Gem skillId="SunderPlayer" level="20"/></Skill>
          <Skill set1="true" set2="false" set3="false" slot="Weapon 1" source="Item:7:Sable Edge, Covetous Blade">
            <Gem skillId="BloodHarvestReservationPlayer" level="19" quality="0" corrupted="false"/>
            <Gem skillId="ProlongedDurationSupportPlayerTwo" level="1"/>
          </Skill>
          <Skill set1="true" set2="false" set3="false" slot="Weapon 2" source="Item:11:Sable Edge, Covetous Blade">
            <Gem skillId="BloodHarvestReservationPlayer" level="18" quality="0" corrupted="false"/>
            {w2_sup}
          </Skill>
        </Skills>
        <Items activeItemSet="1" weaponSet="1">
          <Item id="7">{sword_19}</Item>
          <Item id="11">{sword_18}</Item>
          <ItemSet id="1" weaponSet="1">
            <Slot name="Weapon 1" itemId="7"/>
            <Slot name="Weapon 2" itemId="11"/>
          </ItemSet>
        </Items></PathOfBuilding2>"#
        )
    };
    let b_dual_dom = data.build(&dual_xml(""));
    assert!(
        !b_dual_dom
            .import_unsupported
            .iter()
            .any(|u| u.reason == "conflicting_duplicate_buff"),
        "unlinked lower-level dual-weapon stub should resolve cleanly: {:?}",
        b_dual_dom.import_unsupported
    );
    assert_eq!(
        b_dual_dom.active_buffs,
        vec![("BloodHarvestReservationPlayer".into(), 19)]
    );
    let mut sess_dual = data.session(data.build(&dual_xml(
        r#"<Gem skillId="SupportMagnifiedAreaPlayerTwo" level="1"/>"#,
    )));
    let rep_dual = sess_dual.eval(&[CombinedDps]);
    assert!(
        rep_dual.coverage_gate.unsupported.iter().any(|u| {
            u.reason == "conflicting_duplicate_buff"
                && u.stat_id == "BloodHarvestReservationPlayer"
                && u.instance_id.0
                    == "duplicate_buff:BloodHarvestReservationPlayer:#2[Weapon 1(Item:7:Sable Edge, Covetous Blade) lv=19 q=0 sup=ProlongedDurationSupportPlayerTwo] vs #3[Weapon 2(Item:11:Sable Edge, Covetous Blade) lv=18 q=0 sup=SupportMagnifiedAreaPlayerTwo]"
        }),
        "unexpected dual-weapon conflict diagnostic: {:?}",
        rep_dual.coverage_gate.unsupported
    );
    // `RemoveBuff` clears the group duplicate-buff diagnostic for that buff.
    sess_dual.apply_patch(&BuildPatch::RemoveBuff {
        id: "BloodHarvestReservationPlayer".into(),
    });
    assert!(
        !sess_dual
            .eval(&[CombinedDps])
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.reason == "conflicting_duplicate_buff")
    );

    // Two socketed gems with non-dominated level/quality (`lv20 q0` vs `lv19 q20`) must fail closed.
    let xml_two_sockets = format!(
        r#"<PathOfBuilding2><Build level="90" className="Duelist" mainSocketGroup="1"/>
        {EMPTY_TREE}
        <Skills>
          <Skill><Gem skillId="SunderPlayer" level="20"/></Skill>
          <Skill><Gem skillId="HeraldOfAshPlayer" level="20" quality="0"/>
            <Gem skillId="SupportFireMasteryPlayer" level="1"/></Skill>
          <Skill><Gem skillId="HeraldOfAshPlayer" level="19" quality="20"/>
            <Gem skillId="SupportFireMasteryPlayer" level="1"/></Skill>
        </Skills>{EMPTY_ITEMS}</PathOfBuilding2>"#
    );
    assert_rejected_stat(
        &data.eval(data.build(&xml_two_sockets), &[CombinedDps]),
        "conflicting_duplicate_buff",
        "HeraldOfAshPlayer",
    );

    let xml_inactive_sources = format!(
        r#"<PathOfBuilding2><Build level="90" className="Duelist" mainSocketGroup="1"/>
        {EMPTY_TREE}
        <Skills>
          <Skill><Gem skillId="SunderPlayer" level="20"/></Skill>
          <Skill><Gem skillId="HeraldOfAshPlayer" level="18" quality="0"/>
            <Gem skillId="SupportFireMasteryPlayer" level="1"/>
            <Gem skillId="SupportMagnifiedAreaPlayerTwo" level="1"/>
            <Gem skillId="SupportAtzirisCommunionPlayer" level="1"/>
          </Skill>
          <Skill><Gem skillId="HeraldOfAshPlayer" level="18" quality="0" nameSpec="火焰之捷"/>
            <Gem skillId="SupportAtzirisCommunionPlayer" level="1"/>
            <Gem skillId="SupportMagnifiedAreaPlayerTwo" level="1"/>
            <Gem skillId="SupportFireMasteryPlayer" level="1"/>
          </Skill>
          <Skill source="Item:2:Swap Sword"><Gem skillId="HeraldOfAshPlayer" level="12" quality="0"/></Skill>
          <Skill source="Item:5:Vault Amulet"><Gem skillId="HeraldOfAshPlayer" level="10" quality="0"/></Skill>
          <Skill enabled="false" source="Tree:notanumber"><Gem skillId="HeraldOfAshPlayer" level="18"/></Skill>
          <Skill set1="false" set2="true" set3="false" source="Tree:15622"><Gem skillId="HeraldOfAshPlayer" level="18"/></Skill>
        </Skills>
        <Items activeItemSet="1" weaponSet="1">
          <Item id="2">{amulet_raw}</Item>
          <Item id="5">{amulet_raw}</Item>
          <ItemSet id="1" weaponSet="1"><Slot name="Weapon 1 Swap" itemId="2"/></ItemSet>
        </Items></PathOfBuilding2>"#
    );
    let differing_part =
        xml_inactive_sources.replace(r#"nameSpec="火焰之捷""#, r#"statSetIndex="2""#);
    assert_rejected_stat(
        &eval_pack(&data.pack, data.build(&differing_part), &[CombinedDps]),
        "conflicting_duplicate_buff",
        "HeraldOfAshPlayer",
    );
    let differing_link = xml_inactive_sources.replacen(
        r#"skillId="SupportFireMasteryPlayer" level="1""#,
        r#"skillId="SupportFireMasteryPlayer" level="2""#,
        1,
    );
    let differing = data.build(&differing_link);
    assert!(differing.import_unsupported.iter().any(|entry| {
        entry.reason == "conflicting_duplicate_buff"
            && entry
                .instance_id
                .0
                .contains("SupportFireMasteryPlayer(lv=2")
    }));
    let b_clean = data.build(&xml_inactive_sources);
    assert!(
        b_clean.skill_nodes.is_empty(),
        "inactive Tree: groups must not populate skill_nodes: {:?}",
        b_clean.skill_nodes
    );
    assert_eq!(
        b_clean.life_reserved_groups.len(),
        1,
        "identical duplicate buff groups must not double-reserve life: {:?}",
        b_clean.life_reserved_groups
    );
    let rep_clean = checked(data.eval(b_clean, &[CombinedDps, MaxLife]));
    assert!(rep_clean.buff_stats.contains_key("HeraldOfAshPlayer"));
}

#[test]
fn decorative_mastery_markers_cannot_be_allocated_or_counted_by_radius_jewels() {
    let data = imports();
    const SOCKET: u32 = 50864;
    const CURSE_MASTERY: u32 = 50540;
    const REAL_SMALL: u32 = 18856;
    const WITCH_START: u32 = 54447;
    const QUEST_REWARD: u32 = 7855;
    const ESTEEMED_MENTOR: u32 = 52006;
    const CHAYULA_TEACHINGS: u32 = 41076;

    // Baseline: socket 50864 with a full-tree radius jewel granting +5 Life per small passive.
    let make = |passives: Vec<u32>| BuildSpec {
        base_life: 1000.0,
        allocated_passives: passives,
        radius_jewel_grants: vec![(SOCKET, u16::MAX, false, "base_maximum_life".into(), 5.0)],
        ..Default::default()
    };
    let baseline = checked(data.eval(make(vec![SOCKET]), &[MaxLife]));
    // Positive control: a real allocated small passive inside the radius adds +5 Life.
    let with_real_small = checked(data.eval(make(vec![SOCKET, REAL_SMALL]), &[MaxLife]));
    approx(
        with_real_small.metrics[&MaxLife] - baseline.metrics[&MaxLife],
        5.0,
    );

    // Allocating a decorative mastery marker (even duplicated) fails closed once and
    // must never increment radius-jewel small-passive grants.
    let with_mastery = data.eval(make(vec![SOCKET, CURSE_MASTERY, CURSE_MASTERY]), &[MaxLife]);
    assert_reason(&with_mastery, "unallocatable_passive");
    assert_eq!(
        with_mastery
            .coverage_gate
            .unsupported
            .iter()
            .filter(|u| u.reason == "unallocatable_passive")
            .count(),
        1
    );
    approx(with_mastery.metrics[&MaxLife], baseline.metrics[&MaxLife]);

    // Decorative mastery markers in jewel anoints or variant overrides (source or target) fail closed.
    let mut bad_anoint = make(vec![SOCKET]);
    bad_anoint
        .socketed_jewel_anoints
        .push((SOCKET, vec![CURSE_MASTERY]));
    assert_reason(&data.eval(bad_anoint, &[MaxLife]), "unallocatable_passive");

    let mut bad_target_override = make(vec![SOCKET, REAL_SMALL]);
    bad_target_override
        .passive_variant_overrides
        .push((REAL_SMALL, CURSE_MASTERY));
    assert_reason(
        &data.eval(bad_target_override, &[MaxLife]),
        "unallocatable_passive",
    );

    // Forged variant override on a decorative source node must not grant its target's tree skill.
    let mut bad_skill_override = make(vec![SOCKET, CURSE_MASTERY]);
    bad_skill_override
        .passive_variant_overrides
        .push((CURSE_MASTERY, CHAYULA_TEACHINGS));
    bad_skill_override.skill_level = Some(level_20("ChayulaCloneBodySwapPlayer"));
    bad_skill_override
        .skill_nodes
        .insert("ChayulaCloneBodySwapPlayer".into(), CURSE_MASTERY);
    let skill_rep = data.eval(bad_skill_override, &[CombinedDps]);
    assert_reason(&skill_rep, "unallocatable_passive");
    assert_reason(&skill_rep, "invalid_skill_grant");
    approx(skill_rep.metrics[&CombinedDps], 0.0);

    // Real statless nodes (class start, quest reward, skill-granting ascendancy notable,
    // jewel socket) stay legal, and class starts never count as radius-jewel small passives.
    let legal = checked(data.eval(
        make(vec![SOCKET, WITCH_START, QUEST_REWARD, ESTEEMED_MENTOR]),
        &[MaxLife],
    ));
    approx(legal.metrics[&MaxLife], baseline.metrics[&MaxLife]);
}

#[test]
fn pob2_omitted_defaults_and_wrapper_skill_alignment() {
    use ConditionKey::{
        BeenHitRecently, CompanionInPresence, CritRecently, DodgeRolledRecently,
        NotCastSpellRecently, NotCritRecently, NotDodgeRolledRecently, NotHitRecently,
        TakenSavageHitRecently,
    };
    let data = imports();
    let companion_xml = |ver: &str, cfg: &str, extra: &str, skill: &str| {
        format!(
            r#"<PathOfBuilding2><Build {ver} level="90" className="Huntress" mainSocketGroup="1"/>
            {EMPTY_TREE}
            <Skills activeSkillSet="1"><SkillSet id="1">
              <Skill enabled="true" set1="true" set2="true" mainActiveSkill="1">
                <Gem skillId="{skill}" level="20" quality="0" enabled="true"/>
              </Skill>
            </SkillSet></Skills>
            <Config activeConfigSet="1"><ConfigSet id="1">{cfg}</ConfigSet></Config>{extra}</PathOfBuilding2>"#
        )
    };

    // 1. Versioned non-native PoB2 XML applies PoB2 omitted defaults (`companionInPresence` when a
    // `CreatesCompanion` skill is active, and unchecked `NotHitRecently`/`NotCritRecently`/
    // `NotDodgeRolledRecently` while leaving `NotCastSpellRecently` unset).
    let pob_comp = data.build(&companion_xml(
        r#"targetVersion="0_1""#,
        "",
        "",
        "SummonBeastPlayer",
    ));
    for c in [
        CompanionInPresence,
        NotHitRecently,
        NotCritRecently,
        NotDodgeRolledRecently,
    ] {
        assert!(pob_comp.scenario.conditions.contains(&c), "missing {c:?}");
    }
    assert!(!pob_comp.scenario.conditions.contains(&NotCastSpellRecently));

    // Without a companion skill, `companionInPresence` is never defaulted.
    let pob_no_comp = data.build(&companion_xml(
        r#"targetVersion="0_1""#,
        "",
        "",
        "ArcPlayer",
    ));
    assert!(
        !pob_no_comp
            .scenario
            .conditions
            .contains(&CompanionInPresence)
    );
    assert!(pob_no_comp.scenario.conditions.contains(&NotHitRecently));

    // Explicit `companionInPresence="false"` and conflicting hit-taken states suppress defaults.
    let pob_explicit_off = data.build(&companion_xml(
        r#"targetVersion="0_1""#,
        r#"<Input name="companionInPresence" boolean="false"/>
           <Input name="conditionBeenSavageHitRecently" boolean="true"/>
           <Input name="conditionCritRecently" boolean="true"/>
           <Input name="conditionDodgeRolledRecently" boolean="true"/>"#,
        "",
        "SummonBeastPlayer",
    ));
    assert!(
        !pob_explicit_off
            .scenario
            .conditions
            .contains(&CompanionInPresence)
    );
    assert!(
        pob_explicit_off
            .scenario
            .conditions
            .contains(&TakenSavageHitRecently)
    );
    assert!(
        !pob_explicit_off
            .scenario
            .conditions
            .contains(&NotHitRecently)
    );
    assert!(pob_explicit_off.scenario.conditions.contains(&CritRecently));
    assert!(
        !pob_explicit_off
            .scenario
            .conditions
            .contains(&NotCritRecently)
    );
    assert!(
        pob_explicit_off
            .scenario
            .conditions
            .contains(&DodgeRolledRecently)
    );
    assert!(
        !pob_explicit_off
            .scenario
            .conditions
            .contains(&NotDodgeRolledRecently)
    );
    // Exporting explicit `companionInPresence="false"` round-trips without `<PoBR>` delta.
    let (_, rt_off) = data.round_trip(&encode_pob_xml(&companion_xml(
        r#"targetVersion="0_1""#,
        r#"<Input name="companionInPresence" boolean="false"/>"#,
        "",
        "SummonBeastPlayer",
    )));
    assert!(!rt_off.meta.as_ref().unwrap().has_native_inputs);
    assert!(
        !rt_off
            .build
            .scenario
            .conditions
            .contains(&CompanionInPresence)
    );

    // 2. Native PoBR (`<PoBR>`), unversioned XML, fresh `BuildSpec`, and exported fail-closed
    // builds MUST stay strictly fail-closed.
    let native_pobr = data.build(&companion_xml(
        r#"targetVersion="0_1""#,
        "",
        "<PoBR>{}</PoBR>",
        "SummonBeastPlayer",
    ));
    let unversioned = data.build(&companion_xml("", "", "", "SummonBeastPlayer"));
    let fresh = BuildSpec {
        level: 90,
        class_name: "Huntress".into(),
        skill_level: Some(("SummonBeastPlayer".into(), 20)),
        ..Default::default()
    };
    let exported_fail_closed = data.code(&data.export(BuildDocument {
        build: fresh.clone(),
        meta: pobr_core::BuildMeta::default(),
    }));
    for b in [
        &native_pobr,
        &unversioned,
        &fresh,
        &exported_fail_closed.build,
    ] {
        for c in [
            CompanionInPresence,
            NotHitRecently,
            BeenHitRecently,
            NotCritRecently,
            NotDodgeRolledRecently,
        ] {
            assert!(!b.scenario.conditions.contains(&c), "unexpected {c:?}");
        }
    }

    // 3. Wrapper skills report their resolved active effect via `active_skill_effect` while
    // keeping `skill_level` on the socketed gem ID.
    let eval_effect = |skill: &str| {
        let b = BuildSpec {
            level: 90,
            class_name: "Mercenary".into(),
            skill_level: Some((skill.into(), 19)),
            ..Default::default()
        };
        let rep = data.eval(b, &[MaxLife]);
        (rep.skill_level, rep.active_skill_effect)
    };
    for (gem, expected) in [
        ("DreadBannerReservationPlayer", Some("DreadBannerPlayer")),
        ("WarBannerReservationPlayer", Some("WarBannerPlayer")),
        (
            "DefianceBannerReservationPlayer",
            Some("DefianceBannerPlayer"),
        ),
        ("GalvanicRoundsAmmoPlayer", Some("GalvanicRoundsPlayer")),
        ("RapidShotAmmoPlayer", Some("RapidShotPlayer")),
        ("EnduringLegacyReservationPlayer", None),
        ("ArcPlayer", None),
    ] {
        let (sl, eff) = eval_effect(gem);
        assert_eq!(sl, Some((gem.to_owned(), 19)));
        assert_eq!(eff.as_deref(), expected, "mismatch for {gem}");
    }

    // 4. Dominated Item: buff stub edge cases (audit regressions):
    //    (a) Selected non-`projects_buff()` curse (`DespairPlayer`) does NOT dominate an unlinked
    //        `Item:` copy of `DespairPlayer` (so the item buff is preserved rather than dropped).
    let selected_curse = data.build(
        r#"<PathOfBuilding2><Build level="90" className="Witch" mainSocketGroup="1"/>
<Skills activeSkillSet="1"><SkillSet id="1">
  <Skill enabled="true"><Gem skillId="DespairPlayer" level="20" enabled="true"/></Skill>
  <Skill enabled="true" source="Item:1:Ring"><Gem skillId="DespairPlayer" level="14" enabled="true"/></Skill>
</SkillSet></Skills></PathOfBuilding2>"#,
    );
    assert!(
        selected_curse
            .active_buffs
            .iter()
            .any(|(id, lv)| id == "DespairPlayer" && *lv == 14),
        "expected item-granted DespairPlayer to stay active: {:?}",
        selected_curse.active_buffs
    );
    assert!(selected_curse.import_unsupported.is_empty());

    //    (b) Same-group multi-gem `Item:` group (lv14 dominated + lv20 conflicting) alongside a
    //        socketed lv18 copy MUST still emit `conflicting_duplicate_buff`.
    let multi_gem_item = data.build(
        r#"<PathOfBuilding2><Build level="90" className="Witch" mainSocketGroup="1"/>
<Skills activeSkillSet="1"><SkillSet id="1">
  <Skill enabled="true"><Gem skillId="ArcPlayer" level="20" enabled="true"/></Skill>
  <Skill enabled="true"><Gem skillId="HeraldOfAshPlayer" level="18" enabled="true"/></Skill>
  <Skill enabled="true" source="Item:1:Amulet">
    <Gem skillId="HeraldOfAshPlayer" level="14" enabled="true"/>
    <Gem skillId="HeraldOfAshPlayer" level="20" enabled="true"/>
  </Skill>
</SkillSet></Skills></PathOfBuilding2>"#,
    );
    assert!(
        multi_gem_item
            .import_unsupported
            .iter()
            .any(|u| u.reason == "conflicting_duplicate_buff" && u.stat_id == "HeraldOfAshPlayer"),
        "expected lv20 item gem to conflict with lv18 socketed gem: {:?}",
        multi_gem_item.import_unsupported
    );

    //    (c) Standalone banner pool with `EnduringLegacyReservationPlayer`: lower-level unlinked
    //        `Item:` banner stub is dominated by the linked standalone copy without conflict.
    let standalone_banner = data.build(
        r#"<PathOfBuilding2><Build level="90" className="Mercenary" mainSocketGroup="1"/>
<Skills activeSkillSet="1"><SkillSet id="1">
  <Skill enabled="true"><Gem skillId="ArcPlayer" level="20" enabled="true"/></Skill>
  <Skill enabled="true">
    <Gem skillId="EnduringLegacyReservationPlayer" level="20" enabled="true"/>
    <Gem skillId="WarBannerReservationPlayer" level="20" enabled="true"/>
  </Skill>
  <Skill enabled="true">
    <Gem skillId="WarBannerReservationPlayer" level="18" enabled="true"/>
    <Gem skillId="SupportMagnifiedAreaPlayerTwo" level="1" enabled="true"/>
  </Skill>
  <Skill enabled="true" source="Item:1:Body">
    <Gem skillId="WarBannerReservationPlayer" level="14" enabled="true"/>
  </Skill>
</SkillSet></Skills></PathOfBuilding2>"#,
    );
    assert!(
        !standalone_banner
            .import_unsupported
            .iter()
            .any(|u| u.reason == "conflicting_duplicate_buff"),
        "expected dominated standalone banner stub to suppress cleanly: {:?}",
        standalone_banner.import_unsupported
    );
    assert_eq!(
        standalone_banner
            .standalone_banners
            .get("WarBannerReservationPlayer")
            .and_then(|b| b.level),
        Some(18)
    );

    // 5. `export_build_code` uses effective weapon-set fallback when `active_weapon_set == 1`
    //    while the selected main group & companion live on weapon set 2 (no `<PoBR>` delta).
    let ws2_xml = r#"<PathOfBuilding2><Build level="90" className="Huntress" targetVersion="0_1" mainSocketGroup="1"/>
<Items activeItemSet="1"><ItemSet id="1" useSecondWeaponSet="false"/></Items>
<Skills activeSkillSet="1"><SkillSet id="1">
  <Skill enabled="true" set1="false" set2="true"><Gem skillId="SummonBeastPlayer" level="20" enabled="true"/></Skill>
</SkillSet></Skills>
<Config activeConfigSet="1"><ConfigSet id="1">
  <Input name="companionInPresence" boolean="false"/>
</ConfigSet></Config></PathOfBuilding2>"#;
    let doc_ws2 = data.code(&encode_pob_xml(ws2_xml));
    let mut meta_pre_fallback = doc_ws2.meta.clone().unwrap();
    meta_pre_fallback.active_weapon_set = 1;
    let reexported = data.export(BuildDocument {
        build: doc_ws2.build.clone(),
        meta: meta_pre_fallback,
    });
    let round_tripped = data.code(&reexported);
    assert!(!round_tripped.meta.as_ref().unwrap().has_native_inputs);
    assert!(
        !round_tripped
            .build
            .scenario
            .conditions
            .contains(&CompanionInPresence)
    );
}
