//! Regression tests for PoB2 import isolation, passive attachments, skill level bounds,
//! clipboard crit scaling, and PoE2 defence Keystones (CI / EB / IR / MoM).

pub mod common;
use MetricId::*;
use common::{
    approx, approx_eps, assert_complete, assert_reason, assert_rejected, assert_rejected_stat,
    assert_values, eval_build, eval_pack, item_pkt, level_20, main_hand, nonlocal_pkt, passive_pkt,
};
use std::sync::Arc;

use pobr_core::{
    BuildPatch, BuildSpec, ClipboardDecoder, ConditionKey, EvalReport, GamePack, ImportedBuild,
    MetricId, Provenance, ScenarioInput, ScenarioVar, Session, SlotKind, SourceDomain,
    SourceInstanceId, SourcePacket, StatSlot, import_build_code,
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

fn buff_links(links: &[(&str, &str)]) -> Vec<(String, String)> {
    links
        .iter()
        .map(|&(buff, support)| (buff.into(), support.into()))
        .collect()
}

fn enable_condition(condition: ConditionKey) -> BuildPatch {
    BuildPatch::SetCondition {
        condition,
        active: true,
    }
}

fn item_stat(build: &BuildSpec, source_prefix: &str, stat_id: &str) -> f64 {
    build
        .packets
        .iter()
        .filter(|p| p.instance_id.0.starts_with(source_prefix))
        .flat_map(|p| &p.slots)
        .filter(|s| s.stat_id == stat_id)
        .map(|s| s.value)
        .sum()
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
    // Active ItemSet 2 has one Ruby Ring with actual +24% fire res; inactive ItemSet 1 has a +40% ring
    // that must NOT leak; active ConfigSet 2 has no quest reward while ConfigSet 1 does.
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
    // Base -60 + 24 (single actual implicit roll, NOT doubled by base implicit max 30, NOT leaked from set 1) = -36.
    approx(r.metrics[&FireRes], -36.0);
    let life_with_str = r.metrics[&MaxLife];

    // Unallocating node 1433 must drop its +5 Str (+10 Life) attribute override.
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
        packets: vec![passive_pkt(
            "l2e",
            &[
                ("maximum_life_%_to_convert_to_maximum_energy_shield", 5.0),
                ("maximum_energy_shield_+%", 25.0),
            ],
        )],
        ..Default::default()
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
    let skills = skill_set_xml(&[(1, spark)]);
    let xml_cat = build_xml(1, "Witch", &[EMPTY_TREE, ring, NO_PENALTY, &skills]);
    let imp = import_xml(&xml_cat, &pack, &dec);
    assert_eq!(imp.build.skill_level, Some(("SparkPlayer".into(), 19)));
    let rc = eval_pack(&pack, imp.build, &[FireRes]);
    // 40 * 1.20 = 48 (scaled by Xoph's) + 10 ({unscalable}) = 58.
    approx(rc.metrics[&FireRes], 58.0);
}

#[test]
fn audit_p0_meta_stat_pruning_crit_weakness_arcane_surge_withered_and_yoke() {
    use pobr_core::SpellSpec;

    // 1. CriticalWeakness adds +1%/stack (cap 10) to TOTAL crit (unscaled by crit_inc).
    let mut cw_build = BuildSpec {
        weapons: vec![main_hand(100., 1.0, 5.0)],
        packets: vec![passive_pkt("crit", &[("critical_strike_chance_+%", 100.0)])],
        ..Default::default()
    };
    cw_build
        .scenario
        .vars
        .insert(ScenarioVar::CriticalWeaknessStacks, 15.0); // clamps to 10
    // (5% * 2.0) + 10% = 20% = 0.20 (NOT (5% + 10%) * 2.0 = 30%).
    assert_values(cw_build, [(CritChance, 0.20, 1e-9)]);

    // 2. ArcaneSurge: +15% INC cast speed + 20% MORE mana regen, both scaled by ArcaneSurgeEffect.
    let mut as_build = BuildSpec {
        base_mana: 1000.0,
        spell_base: Some(SpellSpec {
            base_lightning: 100.0,
            base_cast_rate: 1.0,
            base_crit_pct: 5.0,
            ..Default::default()
        }),
        packets: vec![passive_pkt(
            "as_eff",
            &[("arcane_surge_effect_on_self_+%", 100.0)],
        )],
        ..Default::default()
    };
    as_build
        .scenario
        .conditions
        .insert(ConditionKey::ArcaneSurge);
    // 1.0 * (1 + 0.15 * 2.0) = 1.30 cast/s; 40/s * (1 + 0.20 * 2.0) = 56/s mana regen.
    assert_values(
        as_build,
        [(CombinedAps, 1.30, 1e-9), (ManaRegen, 56.0, 1e-9)],
    );

    // 3. WitheredStacks scales Poison DPS (with WitheredEffect) and NOT Chaos Hit damage.
    let mut w_build = BuildSpec {
        weapons: vec![main_hand(100., 1.0, 0.0)],
        packets: vec![passive_pkt(
            "poi",
            &[
                ("non_skill_base_physical_damage_%_to_gain_as_chaos", 100.0),
                ("base_chance_to_poison_on_hit_%", 100.0),
                ("withered_magnitude_+%", 20.0),
            ],
        )],
        ..Default::default()
    };
    let r_w0 = eval_build(w_build.clone(), &[MainHandAvgHit, PoisonDps]);
    w_build
        .scenario
        .vars
        .insert(ScenarioVar::WitheredStacks, 10.0);
    let r_w10 = eval_build(w_build.clone(), &[MainHandAvgHit, PoisonDps]);
    assert!(r_w0.complete && r_w10.complete);
    approx_eps(
        r_w10.metrics[&MainHandAvgHit],
        r_w0.metrics[&MainHandAvgHit],
        1e-9,
    );
    // 10 stacks * floor(5 * 1.2) = +60% poison DPS taken -> 1.60x.
    approx_eps(
        r_w10.metrics[&PoisonDps],
        r_w0.metrics[&PoisonDps] * 1.60,
        1e-9,
    );

    w_build.base_ignite_dps = 10.;
    w_build.base_chaos_dot_dps = 20.;
    w_build.minion = Some(pobr_core::MinionSpec {
        base_damage: 100.,
        base_aps: 1.,
        damage_type: Some(pobr_core::DamageType::Chaos),
        ..Default::default()
    });
    let metrics = &[MainHandAvgHit, PoisonDps, IgniteDps, CombinedDps, MinionDps];
    let dots = eval_build(w_build.clone(), metrics);
    approx(dots.metrics[&IgniteDps], 16.);
    w_build.packets.push(passive_pkt(
        "disintegrate",
        &[("keystone_withering_disintegration", 1.)],
    ));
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

    // 4. Pack-backed: single-slot banner/quiver meta-stat packets prune cleanly without empty_packet;
    //    multi-line CSD (Yoke of Suffering) decodes and applies EnemyDamageTaken.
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

    // Yoke of Suffering two-line wrapped mod decodes via CSD newline normalization.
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
    let skills = skill_set_xml(&[(1, SPARK_GEM)]);
    let xml_yoke = build_xml(1, "Witch", &[EMPTY_TREE, yoke, ailments, &skills]);
    let imp_yoke = import_xml(&xml_yoke, &pack, &dec);
    assert!(
        imp_yoke.build.packets.iter().any(|p| p
            .slots
            .iter()
            .any(|s| s.stat_id == "elemental_ailment_types_apply_damage_taken_+%")),
        "Yoke wrapped two-line mod must decode via CSD newline normalization"
    );
}

#[test]
fn mageblood_affinities_prism_megalomaniac_and_shield_wall_isolation() {
    let Some((pack, dec)) = load_pack() else {
        return;
    };

    // 1. Mageblood (&apos; XML entity + duplicate scaling: 75 * 1.45 = 108% crit),
    //    Pale Sovereign's Demand Affinity, Prism of Belief (+2 Spark levels),
    //    and Megalomaniac socketed anoint (dedups with tree & cleans up on socket deallocation).
    let jewel_sock = pack
        .passives
        .iter()
        .find(|n| n.is_jewel_socket)
        .expect("jewel socket node")
        .graph_id;
    let tree = format!(
        r#"<Tree activeSpec="1"><Spec nodes="{jewel_sock}"><Sockets>
        <Socket nodeId="{jewel_sock}" itemId="2"/>
      </Sockets></Spec></Tree>"#
    );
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
    let skills = skill_set_xml(&[(1, SPARK_GEM)]);
    let xml = build_xml(1, "Witch", &[&tree, items, NO_PENALTY, &skills]);
    let imp = import_xml(&xml, &pack, &dec);
    let mut sess = Session::open_with_pack(imp.build, Arc::clone(&pack)).unwrap();
    let r1 = sess.eval(&[CritChance, CritMult, FireRes, CombinedDps]);
    // Spark base crit 9% * (1 + 1.08) = 18.72%; Lesser Defiance Affinity = +8% FireRes;
    // Cooked notable (+50% crit mult) -> 2.50x crit mult.
    approx(r1.metrics[&CritChance], 0.09 * 2.08);
    approx(r1.metrics[&FireRes], 8.0);
    approx(r1.metrics[&CritMult], 2.50);

    // Allocating Cooked directly on the tree must NOT double-stack its +50% crit mult.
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

    // Deallocating both Cooked and the jewel socket removes both the Megalomaniac anoint and Affinity.
    sess.apply_patch(&BuildPatch::DeallocatePassive {
        graph_id: cooked_gid,
    });
    sess.apply_patch(&BuildPatch::DeallocatePassive {
        graph_id: jewel_sock,
    });
    let r_off = sess.eval(&[CritMult, FireRes]);
    approx(r_off.metrics[&CritMult], 2.00);
    approx(r_off.metrics[&FireRes], 0.0);

    // 2. ShieldWall without an equipped shield produces 0 DPS (no phantom weapon),
    //    and with a shield ignores main-hand local weapon mods.
    let mut shield_wall = BuildSpec {
        skill_level: Some(level_20("ShieldWallPlayer")),
        ..Default::default()
    };
    let r_ns = eval_pack(&pack, shield_wall.clone(), &[CombinedDps]);
    approx_eps(r_ns.metrics[&CombinedDps], 0.0, 1e-9);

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
    let shield_only = eval_pack(&pack, shield_wall.clone(), &[CombinedDps]);
    shield_wall
        .equipped_bases
        .push((SlotKind::WeaponMain, sword_id));
    shield_wall.packets.push(SourcePacket {
        instance_id: SourceInstanceId("mh_local".into()),
        domain: SourceDomain::Item {
            slot: SlotKind::WeaponMain,
            is_local_section: true,
        },
        slots: vec![StatSlot {
            stat_id: "local_physical_damage_+%".into(),
            value: 300.0,
            is_local: true,
        }],
        provenance: Provenance::default(),
    });
    let with_sword = eval_pack(&pack, shield_wall, &[CombinedDps]);
    assert!(shield_only.metrics[&CombinedDps] > 0.0);
    approx(
        with_sword.metrics[&CombinedDps],
        shield_only.metrics[&CombinedDps],
    );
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
    let (pack, decoder) = match load_pack() {
        Some((p, d)) => (Some(p), Some(d)),
        None => (None, None),
    };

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

fn skill_set_xml(groups: &[(u8, &str)]) -> String {
    let skills: String = groups
        .iter()
        .map(|(main, gems)| {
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

fn item_set_xml(items: &[&str], set: &str) -> String {
    let items = items.join("\n        ");
    format!(
        r#"<Items activeItemSet="1">
        {items}
        {set}
      </Items>"#
    )
}

fn life_roll(name: &str, base: &str, life: u16) -> String {
    format!(
        "Rarity: RARE
{name}
{base}
Implicits: 0
+{life} to maximum Life"
    )
}

fn life_item_xml(id: u8, name: &str, base: &str, life: u16) -> String {
    let roll = life_roll(name, base, life);
    format!(
        r#"<Item id="{id}">
{roll}
        </Item>"#
    )
}

#[test]
fn codex_import_fail_closed_regressions() {
    const JEWEL_TREE: &str = r#"<Tree activeSpec="1"><Spec nodes="344"><Sockets>
        <Socket nodeId="344" itemId="1"/>
      </Sockets></Spec></Tree>"#;
    const LIGHTNING_BOLT: &str =
        r#"<Gem skillId="LightningBoltPlayer" level="20" enabled="true"/>"#;
    const DEFAULT_ATTACK: &str =
        r#"<Gem nameSpec="Default Attack" skillId="MeleePlayer" level="1" enabled="true"/>"#;
    const BOLT_SKILLS: &str =
        r#"<Skills><Skill><Gem skillId="LightningBoltPlayer" level="20"/></Skill></Skills>"#;

    let Some((pack, dec)) = load_pack() else {
        return;
    };
    let import = |xml: &str| import_xml(xml, &pack, &dec).build;
    let invalid_xml =
        |xml: &str| import_build_code(&encode_pob_xml(xml), Some(&pack), Some(&dec)).is_err();
    let eval_xml = |xml: &str, metrics: &[MetricId]| eval_pack(&pack, import(xml), metrics);
    let eval_dps = |build| eval_pack(&pack, build, &[CombinedDps]);
    let check_metric = |xml: &str, metric, expected| {
        let rep = eval_xml(xml, &[metric]);
        assert_complete(&rep);
        approx(rep.metrics[&metric], expected);
    };
    let reject_metric = |xml: &str, metric, expected, reason: &str| {
        let rep = eval_xml(xml, &[metric]);
        approx(rep.metrics[&metric], expected);
        assert_reason(&rep, reason);
    };

    let witch_xml = |sections: &[&str]| build_xml(50, "Witch", sections);
    let witch_skills = |groups: &[&str]| {
        let groups: Vec<_> = groups.iter().map(|&gems| (1, gems)).collect();
        witch_xml(&[EMPTY_TREE, &skill_set_xml(&groups), EMPTY_ITEMS])
    };
    let bolt_group = skill_set_xml(&[(1, LIGHTNING_BOLT)]);
    let bolt_items = |tree: &str, items: &[&str], set: &str| {
        witch_xml(&[tree, &bolt_group, &item_set_xml(items, set)])
    };
    let bolt_with = |extra: &str| witch_skills(&[&format!("{LIGHTNING_BOLT}\n          {extra}")]);

    // #11 Build Code import must retain unknown supports AND surface unmatched item lines
    //     in `import_unsupported` so Session::eval fails closed (`complete == false`).
    let unmatched_xml = witch_xml(&[
        EMPTY_TREE,
        &skill_set_xml(&[(
            1,
            r#"<Gem nameSpec="Spark" skillId="SparkPlayer" level="10" enabled="true"/>
          <Gem nameSpec="Missing" skillId="SupportMissingPlayer" level="1" enabled="true"/>"#,
        )]),
        r#"<Items activeItemSet="1">
        <Item id="1">
Rarity: RARE
Test Ring
Iron Ring
Implicits: 0
+20 to maximum Life
Grants +999 Imaginary Unicorn Power
        </Item>
        <ItemSet id="1"><Slot name="Ring 1" itemId="1"/></ItemSet>
      </Items>"#,
    ]);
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
    for (secondary, reason, stat_id) in [
        // (a) Secondary skill group with unknown skill -> unknown_secondary_skill.
        (
            r#"<Gem nameSpec="Missing" skillId="MissingPlayer" level="1" enabled="true"/>"#,
            "unknown_secondary_skill",
            "MissingPlayer",
        ),
        // (b) Secondary skill group with valid curse + unknown support -> unknown_linked_support.
        (
            r#"<Gem nameSpec="Flammability" skillId="FlammabilityPlayer" level="10" enabled="true"/>
          <Gem nameSpec="Missing" skillId="SupportMissingPlayer" level="1" enabled="true"/>"#,
            "unknown_linked_support",
            "SupportMissingPlayer",
        ),
    ] {
        let skills = skill_set_xml(&[(1, DEFAULT_ATTACK), (1, secondary)]);
        let xml = build_xml(50, "Warrior", &[EMPTY_TREE, &skills, EMPTY_ITEMS]);
        let rep = eval_xml(&xml, &[CombinedDps]);
        assert_rejected_stat(&rep, reason, stat_id);
    }

    // (c) Equipped slot referencing missing itemId="999" -> missing_item_ref.
    let attack = skill_set_xml(&[(1, DEFAULT_ATTACK)]);
    let warrior_items = |items: &str| build_xml(50, "Warrior", &[EMPTY_TREE, &attack, items]);
    let xml_missing_item = warrior_items(
        r#"<Items activeItemSet="1">
        <ItemSet id="1"><Slot name="Ring 1" itemId="999"/></ItemSet>
      </Items>"#,
    );
    let rep = eval_xml(&xml_missing_item, &[MaxLife]);
    assert_rejected_stat(&rep, "missing_item_ref", "item_id:999");

    // (d) Decoder-less / packless import of item mods -> missing_clipboard_decoder.
    let without_pack = import_without_pack(&unmatched_xml).build;
    assert!(
        has_import_issue(&without_pack, "missing_clipboard_decoder"),
        "expected missing_clipboard_decoder, got {:?}",
        without_pack.import_unsupported
    );
    assert!(!eval_build(without_pack, &[MaxLife]).complete);

    // Unknown equipped base item (`Imaginary Crossbow`) and unknown `Allocates`
    // fail closed (and never inherit synthetic default weapons); real MAGIC flasks resolve cleanly.
    let xml_bad_base = warrior_items(
        r#"<Items activeItemSet="1">
        <Item id="1">
Rarity: NORMAL
Imaginary Crossbow
Implicits: 0
        </Item>
        <Item id="2">
Rarity: RARE
Test Amulet
Amber Amulet
Implicits: 1
Allocates MissingNotable
        </Item>
        <Item id="3">
Rarity: MAGIC
Seething Ultimate Life Flask of the Abundant
Implicits: 0
        </Item>
        <ItemSet id="1">
          <Slot name="Weapon 1" itemId="1"/>
          <Slot name="Amulet" itemId="2"/>
          <Slot name="Flask 1" itemId="3"/>
        </ItemSet>
      </Items>"#,
    );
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

    // Build Code imports persistent buffs (ElementalConfluxPlayer -> fail closed
    // with unmodeled_buff_stat) AND preserves buff quality (Transience Q20 > Q0 CDR).
    let xml_conflux = witch_skills(&[
        r#"<Gem nameSpec="Lightning Bolt" skillId="LightningBoltPlayer" level="20" enabled="true"/>"#,
        r#"<Gem nameSpec="Elemental Conflux" skillId="ElementalConfluxPlayer" level="20" enabled="true"/>"#,
    ]);
    let conflux = import(&xml_conflux);
    assert!(
        conflux
            .active_buffs
            .contains(&level_20("ElementalConfluxPlayer"))
    );
    let rep = eval_dps(conflux);
    assert_rejected_stat(
        &rep,
        "unmodeled_buff_stat",
        "skill_elemental_conflux_active_element_damage_+%_final",
    );

    // Indent markup and multiline attributes, leaving item text in column zero.
    let indent_xml = |xml: String| xml.replace("\n    ", "\n        ");
    let indented_skills = |groups: &[&str]| indent_xml(witch_skills(groups));
    let transience_aps = |q: u16| {
        let xml = indented_skills(&[
            r#"<Gem nameSpec="Frost Bomb" skillId="FrostBombPlayer" level="20" enabled="true"/>"#,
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

    // Unknown socketed jewel base (`Imaginary Jewel`) & enabled gem missing `skillId`
    // (`SupportMissing`) must BOTH fail closed during Build Code import.
    let xml_jewel_and_nosid = witch_xml(&[
        JEWEL_TREE,
        &skill_set_xml(&[(
            1,
            r#"<Gem nameSpec="Lightning Bolt" skillId="LightningBoltPlayer" level="20" enabled="true"/>
          <Gem nameSpec="SupportMissing" enabled="true"/>"#,
        )]),
        r#"<Items activeItemSet="1">
        <Item id="1">
Rarity: NORMAL
Imaginary Jewel
Implicits: 0
        </Item>
        <ItemSet id="1"/>
      </Items>"#,
    ]);
    let rep = eval_xml(&xml_jewel_and_nosid, &[CombinedDps]);
    assert_rejected_stat(&rep, "unknown_base_item", "Imaginary Jewel");
    assert_rejected_stat(&rep, "missing_gem_skill_id", "SupportMissing");

    // Persistent minion buffs (`SacrificePlayer`, `GrimFeastPlayer`) must be
    // imported into active_buffs and fail closed with unmodeled_buff_stat.
    for buff_id in ["SacrificePlayer", "GrimFeastPlayer"] {
        let xml = indented_skills(&[
            LIGHTNING_BOLT,
            &format!(r#"<Gem skillId="{buff_id}" level="20" enabled="true"/>"#),
        ]);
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
    let rep = eval_dps(with_support);
    assert_complete(&rep);
    approx(rep.metrics[&CombinedDps], 462.0);

    // Conflicting duplicate buff groups (Lv20 Q0 + Lv1 Q20) must fail closed
    // and NEVER splice Q20 onto Lv20.
    let xml_dup_buff = witch_skills(&[
        r#"<Gem skillId="ElementalStormPlayer" level="20" enabled="true"/>"#,
        r#"<Gem skillId="TransiencePlayer" level="20" quality="0" enabled="true"/>"#,
        r#"<Gem skillId="TransiencePlayer" level="1" quality="20" enabled="true"/>"#,
    ]);
    let duplicate = import(&xml_dup_buff);
    assert!(duplicate.active_buff_qualities.is_empty());
    let rep = eval_pack(&pack, duplicate, &[CombinedAps]);
    assert_rejected_stat(&rep, "conflicting_duplicate_buff", "TransiencePlayer");
    // Lv20 Q0 = 17% CDR -> 0.388500 APS (NOT spliced Lv20 Q20 = 0.404040).
    approx_eps(rep.metrics[&CombinedAps], 1.0 / 2.574, 1e-5);

    // Out-of-range gem levels (`0`, `999`) in Build Code XML must not be clamped.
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
        let rep = eval_pack(&pack, build, &[MinionDps]);
        approx_eps(rep.metrics[&MinionDps], 0.0, 1e-9);
        assert_reason(&rep, "unknown_minion_level_scaling");
    }

    let ruby = |id, name: &str| life_item_xml(id, name, "Ruby", 20);

    // Wrong equipment sub-slot (`Iron Greaves` in `Helmet`) and non-jewel
    // passive socket (`Ruby` in Strength node `7218`) must BOTH fail closed.
    let xml_bad_slots = bolt_items(
        r#"<Tree activeSpec="1"><Spec nodes="7218"><Sockets>
        <Socket nodeId="7218" itemId="2"/>
      </Sockets></Spec></Tree>"#,
        &[
            r#"<Item id="1">
Rarity: NORMAL
Iron Greaves
Armour: 57
Implicits: 0
        </Item>"#,
            &ruby(2, "Test Jewel"),
        ],
        r#"<ItemSet id="1">
          <Slot name="Helmet" itemId="1"/>
        </ItemSet>"#,
    );
    let rep = eval_xml(&xml_bad_slots, &[Armour, MaxLife]);
    assert!(!rep.complete);
    approx_eps(rep.metrics[&Armour], 0.0, 1e-9);
    // Lv50 Witch + node 7218 baseline is 658 (NOT 678 with Ruby!).
    approx(rep.metrics[&MaxLife], 658.0);
    assert_reason(&rep, "slot_mismatch");
    assert_reason(&rep, "non_jewel_socket_node");

    // Valid XML whitespace around `=` (`enabled = "false"`, `level = "999"`).
    let xml_ws_dis =
        bolt_with(r#"<Gem skillId="SupportAddedChaosDamagePlayer" level="1" enabled = "false"/>"#);
    let disabled = import(&xml_ws_dis);
    assert!(disabled.linked_supports.is_empty());
    let rep = eval_dps(disabled);
    assert_complete(&rep);
    approx(rep.metrics[&CombinedDps], 385.0);

    let xml_ws_lv = witch_skills(&[&minion_gem(r#"level = "999""#, 1)]);
    let rep = eval_xml(&xml_ws_lv, &[MinionDps]);
    assert!(!rep.complete);
    approx_eps(rep.metrics[&MinionDps], 0.0, 1e-9);

    // Overflowing `skillMinionSkill="999"` must fail closed, never fall back to 1.
    let xml_ms999 = witch_skills(&[&minion_gem(r#"level="20""#, 999)]);
    let rep = eval_xml(&xml_ms999, &[MinionDps]);
    approx_eps(rep.metrics[&MinionDps], 0.0, 1e-9);
    assert_reason(&rep, "invalid_minion_skill_index");

    // Out-of-range support gem levels (`0`, `999`) must fail closed and contribute 0 DPS.
    for bad_slv in [0u16, 999] {
        let xml = indented_skills(&[&format!(
            r#"{LIGHTNING_BOLT}
          <Gem skillId="SupportAddedChaosDamagePlayer" level="{bad_slv}"/>"#
        )]);
        reject_metric(&xml, CombinedDps, 385.0, "unknown_support_level");
    }

    // Gem in `Charm 1`, `<Slot name="Jewel 7218"/>` non-jewel node,
    // and duplicate `<Socket nodeId="344"/>` must ALL fail closed.
    let xml_charm_gem = bolt_items(
        EMPTY_TREE,
        &[r#"<Item id="1">
Rarity: NORMAL
Charm Bounty
Implicits: 0
+20 to maximum Life
        </Item>"#],
        r#"<ItemSet id="1"><Slot name="Charm 1" itemId="1"/></ItemSet>"#,
    );
    reject_metric(&xml_charm_gem, MaxLife, 642.0, "slot_mismatch");

    let xml_slot_jewel = bolt_items(
        r#"<Tree activeSpec="1"><Spec nodes="7218"><Sockets/></Spec></Tree>"#,
        &[&ruby(1, "Test Jewel")],
        r#"<ItemSet id="1"><Slot name="Jewel 7218" itemId="1"/></ItemSet>"#,
    );
    reject_metric(&xml_slot_jewel, MaxLife, 658.0, "non_jewel_socket_node");

    let xml_dup_sock = bolt_items(
        r#"<Tree activeSpec="1"><Spec nodes="344"><Sockets>
        <Socket nodeId="344" itemId="1"/>
        <Socket nodeId="344" itemId="2"/>
      </Sockets></Spec></Tree>"#,
        &[&ruby(1, "First Jewel"), &ruby(2, "Second Jewel")],
        r#"<ItemSet id="1"/>"#,
    );
    reject_metric(&xml_dup_sock, MaxLife, 662.0, "duplicate_jewel_socket");

    for (disabled, bad_level) in [
        // Quoted `>` inside XML attributes & XML comments must be parsed faithfully.
        (
            r#"<Gem skillId="SupportAddedChaosDamagePlayer" level="1" nameSpec="a > b" enabled="false"/>
          <!-- <Gem skillId="SupportAddedChaosDamagePlayer" level="1" enabled="true"/> -->"#,
            r#"<Gem skillId="SupportAddedChaosDamagePlayer" nameSpec="a > b" level="999" enabled="true"/>"#,
        ),
        // Single-quoted XML attributes with `&apos;` + `>` must decode entities
        // ONLY after attribute boundaries are isolated.
        (
            r#"<Gem skillId="SupportAddedChaosDamagePlayer" level="1" nameSpec='Bob&apos;s > gem' enabled='false'/>"#,
            r#"<Gem skillId="SupportAddedChaosDamagePlayer" nameSpec='Bob&apos;s > gem' level='999'/>"#,
        ),
    ] {
        check_metric(&bolt_with(disabled), CombinedDps, 385.0);
        let xml = bolt_with(bad_level);
        reject_metric(&xml, CombinedDps, 385.0, "unknown_support_level");
    }

    // Overflowing `statSetIndex` (`256`, `999`) must fail closed, while `"nil"` succeeds.
    for bad_ssi in ["256", "999"] {
        let xml = indented_skills(&[&format!(
            r#"<Gem skillId="LightningBoltPlayer" level="20" statSetIndex="{bad_ssi}" enabled="true"/>"#
        )]);
        let rep = eval_xml(&xml, &[CombinedDps]);
        approx_eps(rep.metrics[&CombinedDps], 0.0, 1e-9);
        assert_reason(&rep, "invalid_skill_set_index");
    }
    let xml_nil_ssi = witch_skills(&[
        r#"<Gem skillId="LightningBoltPlayer" level="20" statSetIndex="nil" enabled="true"/>"#,
    ]);
    check_metric(&xml_nil_ssi, CombinedDps, 385.0);

    // Same `itemId` referenced across two jewel sockets (Socket+Socket or
    // Socket+Slot) must fail closed & count once, while same (node, itemId)
    // duplicated across `<Socket>` and `<Slot name="Jewel ...">` succeeds cleanly.
    let shared_jewel = ruby(1, "Shared Jewel");
    let jewel_xml = |sockets: &str, slots: &str| {
        let tree = format!(
            r#"<Tree activeSpec="1"><Spec nodes="344,2491"><Sockets>{sockets}</Sockets></Spec></Tree>"#
        );
        let set = format!(r#"<ItemSet id="1">{slots}</ItemSet>"#);
        indent_xml(bolt_items(&tree, &[&shared_jewel], &set))
    };
    for (socks, slots) in [
        (
            r#"<Socket nodeId="344" itemId="1"/><Socket nodeId="2491" itemId="1"/>"#,
            "",
        ),
        (
            r#"<Socket nodeId="344" itemId="1"/>"#,
            r#"<Slot name="Jewel 2491" itemId="1"/>"#,
        ),
    ] {
        let xml = jewel_xml(socks, slots);
        reject_metric(&xml, MaxLife, 662.0, "duplicate_item_ref");
    }
    check_metric(
        &jewel_xml(
            r#"<Socket nodeId="344" itemId="1"/>"#,
            r#"<Slot name="Jewel 344" itemId="1"/>"#,
        ),
        MaxLife,
        662.0,
    );

    // XML comments & PIs inside `<Item>` text must NOT inject mods, and
    // `<![CDATA[...]]>` / `<?...?>` inside `<Skill>` must NOT inject `<Gem>`.
    let xml_comment_cdata = witch_xml(&[
        JEWEL_TREE,
        &skill_set_xml(&[(
            1,
            r#"<Gem skillId="LightningBoltPlayer" level="20" enabled="true"/>
          <![CDATA[other > <Gem skillId="SupportAddedChaosDamagePlayer" level="1"/>]]>
          <?pi <Gem skillId="SupportAddedChaosDamagePlayer" level="1"/> ?>"#,
        )]),
        r#"<Items activeItemSet="1">
        <Item id="1">
Rarity: RARE
Commented Jewel
Ruby
Implicits: 0<!--
+40 to maximum Life
Implicits: 0--><?pi +50 to maximum Life ?>
+20 to maximum Life
        </Item>
        <ItemSet id="1"/>
      </Items>"#,
    ]);
    let rep = eval_xml(&xml_comment_cdata, &[CombinedDps, MaxLife]);
    assert_complete(&rep);
    approx(rep.metrics[&CombinedDps], 385.0);
    approx(rep.metrics[&MaxLife], 662.0);

    let unequipped = |skills: &str| witch_xml(&[skills, EMPTY_ITEMS]);
    // Valid XML whitespace in closing tags (`</Skill >`, `</Skill\n>`) must not
    // leak gems from a following disabled `<Skill>` group.
    for close_tag in ["</Skill >", "</Skill\n>"] {
        let xml_close_ws = unequipped(&format!(
            r#"<Skills>
        <Skill>
          <Gem skillId="LightningBoltPlayer" level="20"/>
        {close_tag}
        <Skill enabled="false">
          <Gem skillId="SupportAddedChaosDamagePlayer"/>
        </Skill>
      </Skills>"#
        ));
        check_metric(&xml_close_ws, CombinedDps, 385.0);
    }

    // Self-closing `<Item id="1"/>` must NOT steal `<Item id="2">` content.
    let jewel = life_roll("Jewel", "Ruby", 20);
    let items = item_set_xml(
        &[
            r#"<Item id="1"/>"#,
            &format!("<Item id=\"2\">{jewel}\n        </Item>"),
        ],
        r#"<ItemSet id="1"/>"#,
    );
    let xml_self_close_item = witch_xml(&[JEWEL_TREE, BOLT_SKILLS, &items]);
    reject_metric(&xml_self_close_item, MaxLife, 642.0, "missing_item_ref");

    // Unclosed XML comments, CDATA, and PIs inside `<Skill>` must return Err.
    for unclosed in [
        r#"<!--<Gem skillId="SupportAddedChaosDamagePlayer"/>"#,
        r#"<![CDATA[<Gem skillId="SupportAddedChaosDamagePlayer"/>"#,
        r#"<?pi <Gem skillId="SupportAddedChaosDamagePlayer"/>"#,
    ] {
        let xml_bad = unequipped(&format!(
            r#"<Skills><Skill><Gem skillId="LightningBoltPlayer" level="20"/>{unclosed}</Skill></Skills>"#
        ));
        assert!(
            invalid_xml(&xml_bad),
            "expected Err for unclosed XML construct: {unclosed}"
        );
    }

    // Active `ItemSet` `weaponSet` must follow `activeItemSet`, not XML order.
    for sets in [
        r#"<ItemSet id="1" weaponSet="1"/><ItemSet id="2" weaponSet="2"/>"#,
        r#"<ItemSet id="2" weaponSet="2"/><ItemSet id="1" weaponSet="1"/>"#,
    ] {
        let xml_ws = witch_xml(&[
            r#"<Skills>
        <Skill enabled="true"><Gem skillId="LightningBoltPlayer" level="20"/></Skill>
        <Skill enabled="true" set1="false" set2="true">
          <Gem skillId="ElementalWeaknessPlayer" level="20"/>
        </Skill>
      </Skills>"#,
            &format!(r#"<Items activeItemSet="2">{sets}</Items>"#),
        ]);
        check_metric(&xml_ws, CombinedDps, 612.15);
    }

    // Duplicate `<Item id="...">` (including entity-decoded `&#49;` == `1`)
    // must fail closed (`duplicate_item_id`) and apply neither item in either order.
    let inline_item = |id: &str, name: &str, base: &str, life| {
        let roll = life_roll(name, base, life);
        format!(r#"<Item id="{id}">{roll}</Item>"#)
    };
    for (id_a, life_a, id_b, life_b) in [("1", 20, "&#49;", 40), ("&#49;", 40, "1", 20)] {
        let jewel_a = inline_item(id_a, "Jewel A", "Ruby", life_a);
        let jewel_b = inline_item(id_b, "Jewel B", "Ruby", life_b);
        let gear = item_set_xml(&[&jewel_a, &jewel_b], r#"<ItemSet id="1"/>"#);
        let xml_dup_id = witch_xml(&[JEWEL_TREE, BOLT_SKILLS, &gear]);
        reject_metric(&xml_dup_id, MaxLife, 642.0, "duplicate_item_id");
    }

    // Long leading-zero decimal/hex numeric entities must decode properly, and
    // invalid entities (`&bogus;`, `&#0;`) must return Err.
    for dis in ["&#000000000000102;alse", "&#x0000000000066;alse"] {
        let xml_ent = unequipped(&format!(
            r#"<Skills><Skill>
        <Gem skillId="LightningBoltPlayer" level="20"/>
        <Gem skillId="SupportAddedChaosDamagePlayer" enabled="{dis}"/>
      </Skill></Skills>"#
        ));
        check_metric(&xml_ent, CombinedDps, 385.0);
    }
    for bad_ent in ["&bogus;", "&#0;"] {
        let xml_bad_ent = unequipped(&format!(
            r#"<Skills><Skill><Gem skillId="LightningBoltPlayer" nameSpec="{bad_ent}"/></Skill></Skills>"#
        ));
        assert!(invalid_xml(&xml_bad_ent));
    }

    // Multiple `<AttributeOverride>` siblings must all participate in conflict detection.
    for ovs in [
        r#"<AttributeOverride strNodes="168"/><AttributeOverride intNodes="168"/>"#,
        r#"<AttributeOverride intNodes="168"/><AttributeOverride strNodes="168"/>"#,
    ] {
        let tree = format!(
            r#"<Tree activeSpec="1"><Spec nodes="168"><Overrides>{ovs}</Overrides></Spec></Tree>"#
        );
        let xml_mo = witch_xml(&[&tree, BOLT_SKILLS, EMPTY_ITEMS]);
        let rep = eval_xml(&xml_mo, &[MaxLife, MaxMana]);
        assert!(!rep.complete);
        approx(rep.metrics[&MaxLife], 642.0);
        approx(rep.metrics[&MaxMana], 264.0);
        assert_reason(&rep, "conflicting_attribute_override");
    }

    // Missing or duplicate active set / spec selectors must return Err.
    for bad_sel in [
        r#"<Items activeItemSet="9"><ItemSet id="1"/><ItemSet id="2"/></Items>"#,
        r#"<Items activeItemSet="1"><ItemSet id="1"/><ItemSet id="1"/></Items>"#,
        r#"<Skills activeSkillSet="9"><SkillSet id="1"/><SkillSet id="2"/></Skills><Items activeItemSet="1"><ItemSet id="1"/></Items>"#,
        r#"<Config activeConfigSet="9"><ConfigSet id="1"/></Config><Items activeItemSet="1"><ItemSet id="1"/></Items>"#,
        r#"<Tree activeSpec="9"><Spec nodes="7218"/><Spec nodes="6287"/></Tree><Items activeItemSet="1"><ItemSet id="1"/></Items>"#,
        r#"<Tree><Spec nodes="7218"/><Spec nodes="6287"/></Tree><Items activeItemSet="1"><ItemSet id="1"/></Items>"#,
    ] {
        let xml_sel = witch_xml(&[bad_sel]);
        assert!(
            invalid_xml(&xml_sel),
            "expected Err for bad selector: {bad_sel}"
        );
    }

    // Main `<Skill set1="false" set2="false" set3="false">` must NOT execute.
    let xml_all_sets_off = unequipped(
        r#"<Skills>
        <Skill set1="false" set2="false" set3="false">
          <Gem skillId="LightningBoltPlayer" level="20"/>
          <Gem skillId="SupportAddedChaosDamagePlayer"/>
        </Skill>
        <Skill>
          <Gem skillId="LightningBoltPlayer" level="20"/>
        </Skill>
      </Skills>"#,
    );
    check_metric(&xml_all_sets_off, CombinedDps, 385.0);

    // XML attribute whitespace normalization (`\t`/`\n`), pure `\r` item EOL,
    // order-independent duplicate `<Slot name>`, and unknown `<Slot name>`.
    for (slot_attr, cr) in [("Ring\t1", false), ("Ring\n1", false), ("Ring 1", true)] {
        let mut item_body = life_roll("Test Ring", "Iron Ring", 20);
        if cr {
            item_body = item_body.replace('\n', "\r");
        }
        let xml_ws = format!(
            "<PathOfBuilding2><Build level=\"50\" className=\"Witch\" mainSocketGroup=\"1\"/>\
             {BOLT_SKILLS}\
             <Items activeItemSet=\"1\"><Item id=\"1\">{item_body}</Item>\
             <ItemSet id=\"1\"><Slot name=\"{slot_attr}\" itemId=\"1\"/></ItemSet></Items></PathOfBuilding2>"
        );
        check_metric(&xml_ws, MaxLife, 662.0);
    }
    let equipped = |items: &[&str], set: &str| witch_xml(&[BOLT_SKILLS, &item_set_xml(items, set)]);
    let ring_a = inline_item("1", "Ring A", "Iron Ring", 20);
    let ring_b = inline_item("2", "Ring B", "Iron Ring", 40);
    for pair in [
        r#"<Slot name="Ring 1" itemId="1"/><Slot name="Ring	1" itemId="2"/>"#,
        r#"<Slot name="Ring	1" itemId="2"/><Slot name="Ring 1" itemId="1"/>"#,
    ] {
        let set = format!(r#"<ItemSet id="1">{pair}</ItemSet>"#);
        let xml_dup_slot = equipped(&[&ring_a, &ring_b], &set);
        reject_metric(&xml_dup_slot, MaxLife, 642.0, "duplicate_equip_slot");
    }
    let xml_unk_slot = equipped(
        &[&ring_a],
        r#"<ItemSet id="1"><Slot name="Imaginary Slot" itemId="1"/></ItemSet>"#,
    );
    let unknown_slot = import(&xml_unk_slot);
    assert!(has_import_issue(&unknown_slot, "unknown_equip_slot"));

    // Strict XML 1.0 edge cases (illegal comments, `]]>`, control chars,
    // invalid PI targets, misplaced/empty XMLDecl) & valid Unicode tags (`<测试/>`).
    // Strict XML 1.0 NameStartChar/NameChar and UTF-8 encoding validation.
    let reject_xml = |xml: &str| {
        assert!(
            invalid_xml(xml),
            "expected Err for invalid XML 1.0: {xml:?}"
        );
    };
    for declaration in [
        r#" <?xml version="1.0"?>"#,
        "<?xml?>",
        r#"<?xml version="1.0"?><?xml version="1.0"?>"#,
        r#"<?xml version="1.0" encoding="UTF-16"?>"#,
        r#"<?xml version="1.0" encoding="badEncoding"?>"#,
    ] {
        reject_xml(&format!(
            r#"{declaration}<PathOfBuilding2><Build level="50"/></PathOfBuilding2>"#
        ));
    }
    for markup in ["<!--a--->", "<??>", "<?1?>"] {
        reject_xml(&format!(
            r#"<PathOfBuilding2>{markup}<Build level="50"/></PathOfBuilding2>"#
        ));
    }
    for notes in ["a]]>b", "\u{0001}", "\u{FFFE}", "<ª/>", "<µ/>", "<a²/>"] {
        reject_xml(&format!(
            r#"<PathOfBuilding2><Build level="50"/><Notes>{notes}</Notes></PathOfBuilding2>"#
        ));
    }
    let witch_without_main = |body: &str| {
        format!(r#"<PathOfBuilding2><Build level="50" className="Witch"/>{body}</PathOfBuilding2>"#)
    };
    for (declaration, notes) in [
        ("", "<Notes><测试/></Notes>"),
        (
            r#"<?xml version="1.0" encoding="UTF-8"?>"#,
            "<Notes><a·b/><A\u{0301}/></Notes>",
        ),
        (r#"<?xml version="1.0" encoding="utf-8"?>"#, ""),
    ] {
        let doc = witch_without_main(&format!("{notes}{BOLT_SKILLS}{EMPTY_ITEMS}"));
        check_metric(&format!("{declaration}{doc}"), CombinedDps, 385.0);
    }

    // Invalid gem `quality`, `corruptLevel`, `enabled`, and `0` indices fail closed.
    for (attribute, expected_reason) in [
        (r#"quality="abc""#, "invalid_gem_quality"),
        (r#"quality="-1""#, "invalid_gem_quality"),
        (r#"quality="65536""#, "invalid_gem_quality"),
        (r#"corruptLevel="abc""#, "invalid_gem_corrupt_level"),
        (r#"corrupted="abc""#, "invalid_gem_corruption"),
        (r#"enabled="bogus""#, "invalid_gem_enabled"),
    ] {
        let support = expected_reason == "invalid_gem_enabled";
        let gems = if support {
            format!(
                r#"<Gem skillId="LightningBoltPlayer" level="20"/><Gem skillId="SupportAddedChaosDamagePlayer" level="1" {attribute}/>"#
            )
        } else {
            format!(r#"<Gem skillId="LightningBoltPlayer" level="20" {attribute}/>"#)
        };
        let xml = unequipped(&format!("<Skills><Skill>{gems}</Skill></Skills>"));
        let rep = eval_xml(&xml, &[CombinedDps]);
        assert_reason(&rep, expected_reason);
        if support {
            approx(rep.metrics[&CombinedDps], 385.0);
        }
    }
    let xml_zero_idx = r#"<PathOfBuilding2>
      <Build level="50" className="Witch" mainSocketGroup="0"/>
      <Skills><Skill mainActiveSkill="0"><Gem skillId="LightningBoltPlayer" level="20"/></Skill></Skills>
      <Items activeItemSet="1"><ItemSet id="1"/></Items>
    </PathOfBuilding2>"#;
    let zero_indices = import(xml_zero_idx);
    assert!(
        has_import_issue(&zero_indices, "invalid_main_socket_group")
            && has_import_issue(&zero_indices, "invalid_main_active_skill")
    );

    // Omitted active selector with multiple sets & explicit selector on empty set must Err.
    for body in [
        r#"
          <Skills><SkillSet id="1"><Skill><Gem skillId="LightningBoltPlayer" level="20"/></Skill></SkillSet>
                  <SkillSet id="2"><Skill><Gem skillId="LightningBoltPlayer" level="20"/></Skill></SkillSet></Skills>
          <Items activeItemSet="1"><ItemSet id="1"/></Items>"#,
        r#"
          <Skills><Skill><Gem skillId="LightningBoltPlayer" level="20"/></Skill></Skills>
          <Config><ConfigSet id="1"/><ConfigSet id="2"/></Config>
          <Items activeItemSet="1"><ItemSet id="1"/></Items>"#,
        r#"
          <Skills><Skill><Gem skillId="LightningBoltPlayer" level="20"/></Skill></Skills>
          <Items><ItemSet id="1"/><ItemSet id="2"/></Items>"#,
        r#"<Items activeItemSet="9"/>"#,
        r#"<Skills activeSkillSet="9"/>"#,
        r#"<Config activeConfigSet="9"/>"#,
    ] {
        let bad_sel = witch_without_main(body);
        assert!(
            invalid_xml(&bad_sel),
            "expected Err for ambiguous/empty selector: {bad_sel}"
        );
    }

    // Weapon set 3 uses `Weapon 1/2 Set 3`, empty set 2 never falls back to set 1,
    // and duplicate inactive weapon slots do NOT false-positive.
    let sword_a = inline_item("1", "Sword A", "Golden Blade", 20);
    let sword_b = inline_item("2", "Sword B", "Golden Blade", 40);
    for (ws, slots, exp_life) in [
        (
            "3",
            r#"<Slot name="Weapon 1" itemId="1"/><Slot name="Weapon 1 Set 3" itemId="2"/>"#,
            682.0,
        ),
        ("3", r#"<Slot name="Weapon 1 Set 3" itemId="2"/>"#, 682.0),
        ("2", r#"<Slot name="Weapon 1" itemId="1"/>"#, 642.0),
        (
            "1",
            r#"<Slot name="Weapon 1" itemId="1"/><Slot name="Weapon 1 Swap" itemId="1"/><Slot name="Weapon 1 Swap" itemId="2"/>"#,
            662.0,
        ),
    ] {
        let set = format!(r#"<ItemSet id="1" weaponSet="{ws}">{slots}</ItemSet>"#);
        let xml = equipped(&[&sword_a, &sword_b], &set);
        check_metric(&xml, MaxLife, exp_life);
    }

    // Positive out-of-bounds `mainSocketGroup="9"` and `mainActiveSkill="9"` fail closed.
    for (xml, reason) in [
        (
            r#"<PathOfBuilding2><Build level="50" className="Witch" mainSocketGroup="9"/>
              <Skills><Skill><Gem skillId="LightningBoltPlayer" level="20"/></Skill></Skills>
              <Items activeItemSet="1"><ItemSet id="1"/></Items></PathOfBuilding2>"#,
            "invalid_main_socket_group",
        ),
        (
            r#"<PathOfBuilding2><Build level="50" className="Witch" mainSocketGroup="1"/>
              <Skills><Skill mainActiveSkill="9">
                <Gem skillId="LightningBoltPlayer" level="20"/>
                <Gem skillId="SupportAddedChaosDamagePlayer"/>
              </Skill></Skills>
              <Items activeItemSet="1"><ItemSet id="1"/></Items></PathOfBuilding2>"#,
            "invalid_main_active_skill",
        ),
    ] {
        let rep = eval_xml(xml, &[CombinedDps]);
        assert_reason(&rep, reason);
        approx_eps(rep.metrics[&CombinedDps], 0.0, 1e-9);
    }

    // Invalid Flask slot names (`FlaskFoo`, `Flask 999`) & unnamed `<Slot itemId="1"/>` fail closed.
    let flask = inline_item("1", "Test Flask", "Lesser Life Flask", 20);
    for (slot_tag, reason) in [
        (
            r#"<Slot name="FlaskFoo" itemId="1"/>"#,
            "unknown_equip_slot",
        ),
        (
            r#"<Slot name="Flask 999" itemId="1"/>"#,
            "unknown_equip_slot",
        ),
        (r#"<Slot itemId="1"/>"#, "missing_equip_slot_name"),
    ] {
        let xml = witch_without_main(&format!(
            r#"
          {BOLT_SKILLS}
          <Items activeItemSet="1">
            {flask}
            <ItemSet id="1">{slot_tag}</ItemSet>
          </Items>"#
        ));
        reject_metric(&xml, MaxLife, 642.0, reason);
    }

    // Duplicate or invalid `<Config>` `<Input>` fails closed order-independently.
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
        let xml = witch_without_main(&format!(
            r#"
          {BOLT_SKILLS}
          <Config>{inputs}</Config>
          {EMPTY_ITEMS}"#
        ));
        reject_metric(&xml, CombinedDps, 385.0, reason);
    }

    // Active buff supports: persistent player buffs (Vitality II), Curse Effect (+25%), & Chaos Mastery (+1 Lv).
    let weakness = "ElementalWeaknessPlayer";
    let b_base = BuildSpec {
        level: 50,
        skill_level: Some(level_20("LightningBoltPlayer")),
        active_buffs: vec![(weakness.into(), 18)],
        scenario: ScenarioInput {
            enemy_level: Some(82),
            enemy_resists: [0.0, 50.0, 50.0, 50.0, 0.0],
            ..Default::default()
        },
        ..Default::default()
    };
    let mut b_sup = b_base.clone();
    b_sup.active_buff_supports = buff_links(&[
        (weakness, "SupportVitalityPlayerTwo"),
        (weakness, "SupportCurseEffectPlayer"),
    ]);
    let metrics = &[CombinedDps, LifeRegen];
    let base = eval_pack(&pack, b_base, metrics);
    let supported = eval_pack(&pack, b_sup, metrics);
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

    // Unknown damage qualifiers (`body_armour_grants_thorns_damage_+%`, `hazard_damage_+%`)
    // MUST NOT fall through to global player damage.
    for pid in [20195_u32, 11015] {
        let rep = eval_dps(with_passive(pid));
        approx(rep.metrics[&CombinedDps], 225.0);
        assert!(!rep.complete, "passive {pid} must fail closed");
    }

    // Unfulfilled conditions (`_vs_blinded_enemies`, `_if_10_red/green/blue_supports_socketed`)
    // MUST NOT bind to ConditionKey::Always.
    for (blinded, dps) in [(false, 225.0), (true, 258.75)] {
        let mut build = with_passive(4467);
        if blinded {
            build.scenario.conditions.insert(ConditionKey::EnemyBlinded);
        }
        let rep = eval_dps(build);
        approx(rep.metrics[&CombinedDps], dps);
        assert_complete(&rep);
    }

    let gem_metrics = &[MaxLife, MaxMana, MovementSpeed];
    let mut gems = with_passive(32976);
    let off = eval_pack(&pack, gems.clone(), gem_metrics);
    assert_complete(&off);
    gems.scenario
        .vars
        .insert(ScenarioVar::RedSupportsSocketed, 10.0);
    let on = eval_pack(&pack, gems, gem_metrics);
    for (rep, life) in [(off, 1000.0), (on, 1050.0)] {
        approx(rep.metrics[&MaxLife], life);
        approx(rep.metrics[&MaxMana], 300.0);
        approx(rep.metrics[&MovementSpeed], 100.0);
    }

    // Still-unmodeled passive 21453 must fail closed; newly modeled 5663
    // (`MaxEnduranceCharges`: 3 -> 4) & 59596 (`EsOnBlock`: 0 -> >0) execute on dedicated metrics.
    let rep_21453 = eval_dps(with_passive(21453));
    assert!(
        !rep_21453.complete,
        "unmodeled passive 21453 must stay incomplete"
    );
    let rep_5663 = eval_pack(
        &pack,
        with_passive(5663),
        &[CombinedDps, MaxEnduranceCharges],
    );
    assert_complete(&rep_5663);
    approx(rep_5663.metrics[&CombinedDps], 225.0);
    approx(rep_5663.metrics[&MaxEnduranceCharges], 4.0);
    let rep_59596 = eval_pack(&pack, with_passive(59596), &[CombinedDps, EsOnBlock]);
    assert_complete(&rep_59596);
    approx(rep_59596.metrics[&CombinedDps], 225.0);
    assert!(rep_59596.metrics[&EsOnBlock] > 0.0);

    // Wave 3 Batch 2: CharmActive gating, EnemyLowestElemRes, LifeFlaskRecoversEs, and crafted
    // `{suffix}X% increased Effect of Prefixes` jewel scaling + `Exceptional Ornate Plate` base.
    let mut charm = BuildSpec {
        base_armour: 1000.0,
        packets: vec![passive_pkt(
            "w3_charm",
            &[
                ("charm_defend_with_double_armour_during_effect", 1.0),
                ("charm_gain_onslaught_during_effect", 1.0),
                ("life_recovery_from_flasks_also_recovers_energy_shield", 1.0),
            ],
        )],
        ..Default::default()
    };
    assert_values(
        charm.clone(),
        [
            (Armour, 1000.0, 1e-6),
            (MovementSpeed, 100.0, 1e-6),
            (FlaskEsRecoveryMult, 100.0, 1e-6),
        ],
    );
    charm.scenario.conditions.insert(ConditionKey::CharmActive);
    assert_values(
        charm.clone(),
        [(Armour, 2000.0, 1e-6), (MovementSpeed, 110.0, 1e-6)],
    );
    charm
        .packets
        .push(passive_pkt("disabled", &[("cannot_use_charms", 1.)]));
    assert_values(charm, [(Armour, 1000., 1e-6), (MovementSpeed, 100., 1e-6)]);

    let xml_pfx = bolt_items(
        JEWEL_TREE,
        &[
            r#"<Item id="1">
Rarity: RARE
Test Jewel
Ruby
Implicits: 0
{tags:resource,life}{prefix}+20 to maximum Life
{suffix}{crafted}50% increased Effect of Prefixes
        </Item>"#,
            r#"<Item id="2">
Rarity: NORMAL
Exceptional Ornate Plate
Armour: 500
Implicits: 0
        </Item>"#,
        ],
        r#"<ItemSet id="1">
          <Slot name="Body Armour" itemId="2"/>
        </ItemSet>"#,
    );
    let rep = eval_xml(&xml_pfx, &[MaxLife, Armour]);
    assert_complete(&rep);
    // Base Lv50 Witch Life is 642; +20 * 1.5 = +30 -> 672!
    approx(rep.metrics[&MaxLife], 672.0);
    approx(rep.metrics[&Armour], 500.0);

    // `remnant_effect_+%` & `parried_magnitude_+%` MUST NOT pollute Rage,
    // and instead scale their own dedicated metrics (`RemnantEffectMult`, `ParryDebuffMult`).
    for (pid, metric) in [(21121_u32, RemnantEffectMult), (20414_u32, ParryDebuffMult)] {
        let mut b = with_passive(pid);
        b.scenario.vars.insert(ScenarioVar::Rage, 30.0);
        let rep = eval_pack(&pack, b, &[CombinedDps, metric]);
        approx(rep.metrics[&CombinedDps], 292.5);
        assert!(
            rep.metrics[&metric] > 100.0,
            "passive {pid} must scale its dedicated metric {metric:?}: got {}",
            rep.metrics[&metric]
        );
        assert_complete(&rep);
    }

    // Squire equipment packets MUST NOT add Life to non-Squire minions.
    let mut b_sq_conflict = BuildSpec {
        has_squire: true,
        active_minion: Some((ARCHER.into(), 20, 1)),
        ..Default::default()
    };
    let r_sk_base = eval_pack(&pack, b_sq_conflict.clone(), &[MinionMaxLife]);
    b_sq_conflict.packets.push(item_pkt(
        "import_squire_3_0",
        SlotKind::Armour,
        &[("base_maximum_life", 100.0, false)],
    ));
    let r_sk_with_sq = eval_pack(&pack, b_sq_conflict, &[MinionMaxLife]);
    approx(
        r_sk_with_sq.metrics[&MinionMaxLife],
        r_sk_base.metrics[&MinionMaxLife],
    );
    assert!(!r_sk_with_sq.complete);

    // A native link preview cannot claim missing group reservation inputs or arbitrary stats.
    let herald = "HeraldOfIcePlayer";
    let session = Session::open_with_pack(
        BuildSpec {
            active_buffs: vec![level_20(herald)],
            ..Default::default()
        },
        Arc::clone(&pack),
    )
    .unwrap();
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

    // Orphan `active_buff_supports` MUST NOT emit Vitality II life regen.
    let r_orphan_bs = eval_pack(
        &pack,
        BuildSpec {
            active_buff_supports: buff_links(&[("HeraldOfAshPlayer", "SupportVitalityPlayerTwo")]),
            ..Default::default()
        },
        &[LifeRegen],
    );
    approx(r_orphan_bs.metrics[&LifeRegen], 0.0);
    assert_reason(&r_orphan_bs, "orphan_buff_support");
}

#[test]
fn gem_tags_and_corruption_follow_the_owner_and_level_only_once() {
    use pobr_core::{BuildDocument, export_build_code};
    let Some((pack, dec)) = load_pack() else {
        return;
    };
    let xml = r#"<PathOfBuilding2><Build level="80" className="Witch" mainSocketGroup="1"/><Skills>
        <Skill><Gem skillId="LightningBoltPlayer" level="16" corruptLevel="1"/>
          <Gem skillId="SupportDiallasDesirePlayer" level="1"/></Skill>
        <Skill><Gem skillId="PurityOfLightningPlayer" level="16" corrupted="true" corruptLevel="0"/></Skill>
        <Skill><Gem skillId="ManaRemnantsPlayer" level="18"/></Skill>
    </Skills></PathOfBuilding2>"#;
    let input = import_xml(xml, &pack, &dec);
    let code = export_build_code(
        BuildDocument {
            build: input.build.clone(),
            meta: input.meta.unwrap(),
        },
        &pack,
        None,
        &dec,
    )
    .unwrap();
    let mut b = import_build_code(&code, Some(&pack), Some(&dec))
        .unwrap()
        .build;
    assert!(b.skill_corrupted && b.corrupted_buffs.contains("PurityOfLightningPlayer"));
    assert_eq!(b.skill_level, input.build.skill_level);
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
    use pobr_core::{BuildDocument, BuildMeta, decode_build_code, export_build_code};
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
    <Input name="conditionEnemyArmourBroken" boolean="true"/><Input name="multiplierArmourBreak" number="75"/>
    <Input name="overridePowerCharges" number="2"/><Input name="usePowerCharges" boolean="true"/>
    <Input name="useFrenzyCharges" boolean="true"/><Input name="overrideFrenzyCharges" number="0"/>
    <Input name="useEnduranceCharges" boolean="true"/><Input name="multiplierCurrentManaPercentage" number="63.5"/>
    <Input name="multiplierRage" number="12"/></Config></PathOfBuilding2>"#;
    let import = |code: &str| import_build_code(code, Some(&pack), Some(&dec)).unwrap();
    let export =
        |build, meta| export_build_code(BuildDocument { build, meta }, &pack, None, &dec).unwrap();
    let unknown = import(&encode_pob_xml(
        &xml.replace("+10 to Strength", "+999 Imaginary Unicorn Power"),
    ));
    let copy = import(&export(unknown.build.clone(), unknown.meta.unwrap()));
    assert_eq!(unknown.build.import_unsupported.len(), 1);
    assert_eq!(
        copy.build.import_unsupported,
        unknown.build.import_unsupported
    );
    let original = encode_pob_xml(xml);
    let imported = import(&original);
    let mut build = imported.build;
    let direct = export(build.clone(), imported.meta.unwrap());
    let reimported = import(&direct);
    let direct_meta = reimported.meta.unwrap();
    let sc = &reimported.build.scenario;
    assert!(sc.conditions.contains(&ConditionKey::EnemyArmourBroken));
    assert_eq!(sc.vars[&ScenarioVar::EnemyArmourRemoved], 75.);
    for b in [&build, &reimported.build] {
        assert_eq!(b.use_max_charges, [false, false, true]);
        for (k, v) in [
            (ScenarioVar::MissingManaPct, 36.5),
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
    build.scenario.vars.insert(ScenarioVar::PowerCharges, 5.0);
    build.scenario.conditions.insert(ConditionKey::OnFullEs);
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
    let code = export(build.clone(), meta);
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
    let copy = import(&code).build;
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
        let skills = skill_set_xml(&[(main, gems)]);
        let xml = build_xml(90, class, &[EMPTY_TREE, &skills, items]);
        import_xml(&xml, &pack, &dec)
    };
    // 1. `<Gem statSetIndex="nil"><StatSetIndex grantedEffect="PoisonBurstArrowPlayer" index="2"/></Gem>`
    //    selects set_index=1 (fake-attack-hit poison): MainHandAvgHit == 0, PoisonDps > 0, no unmapped `poison_duration_+%`.
    let poison = select_skill(
        "Ranger",
        1,
        r#"<Gem skillId="PoisonBurstArrowPlayer" level="20" quality="20" enabled="true" statSetIndex="nil">
            <StatSetIndex grantedEffect="PoisonBurstArrowPlayer" index="2"/>
          </Gem>"#,
        r#"<Items activeItemSet="1">
        <Item id="1">
Rarity: NORMAL
Obliterator Bow
Implicits: 0
        </Item>
        <ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet>
      </Items>"#,
    ).build;
    assert_eq!(poison.skill_level, Some(level_20("PoisonBurstArrowPlayer")));
    assert_eq!(poison.skill_set_index, 1);
    let rep_pba = eval_pack(
        &pack,
        poison.clone(),
        &[MainHandAvgHit, PoisonDps, CombinedDps],
    );
    approx_eps(rep_pba.metrics[&MainHandAvgHit], 0.0, 1e-9);
    // Obliterator Bow avg 70 * 2.74 (Set 0 lv20 bm) * 1.05 (5% crit) * 0.20 (poison) * 1.1 (dex/acc) -> ~44.31
    assert!(
        rep_pba.metrics[&PoisonDps] > 40.0,
        "PoisonBurstArrow Set 2 must deal poison DPS via Set 0 base_multiplier, got {}",
        rep_pba.metrics[&PoisonDps]
    );
    approx(rep_pba.metrics[&CombinedDps], rep_pba.metrics[&PoisonDps]);
    assert_no_unsupported_stat(&rep_pba, "poison_duration_+%");
    let mut extended = poison;
    extended.packets.push(passive_pkt(
        "duration",
        &[
            ("poison_duration_+%_per_poison_applied_recently", 10.),
            ("skill_effect_duration_+%", 20.),
        ],
    ));
    extended
        .scenario
        .vars
        .insert(ScenarioVar::PoisonsAppliedRecently, 12.);
    extended
        .linked_supports
        .push("SupportSwiftAfflictionPlayerTwo".into());
    let r = eval_pack(&pack, extended, &[PoisonDps]);
    approx(r.skill_use["poison_duration_seconds"], 4. * 2.2 * 0.9);

    // 2. `mainActiveSkill="2"` on Despair + SupportDoedresUndoingPlayer selects ChaosFrogExplosionPlayer
    //    with fixed trigger cadence 2 zones / 250ms = 8.0/s, while keeping Despair as active curse debuff.
    let despair = |main, support: &str| {
        let gems = format!(
            r#"<Gem skillId="DespairPlayer" level="20" quality="20" enabled="true"/>
          <Gem skillId="{support}" level="1" enabled="true"/>"#
        );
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
    assert!(rep_d.metrics[&MainHandAvgHit] > 200.0);
    approx(
        rep_d.metrics[&CombinedDps],
        rep_d.metrics[&MainHandAvgHit] * 8.0,
    );

    let mut boosted = triggered.clone();
    boosted
        .packets
        .push(passive_pkt("level", &[("curse_skill_gem_level_+", 1.)]));
    let mut higher = triggered.clone();
    higher.skill_level.as_mut().unwrap().1 += 1;
    higher.active_buffs[0].1 += 1;
    let hit = run(boosted).metrics[&MainHandAvgHit];
    assert!(hit > rep_d.metrics[&MainHandAvgHit]);
    approx(hit, run(higher).metrics[&MainHandAvgHit]);
    let mut sibling = triggered.clone();
    sibling.skill_level = Some(level_20("DoomBlastPlayerTwo"));
    sibling
        .linked_supports
        .push("SupportImpendingDoomTwoPlayer".into());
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

    // 3. `mainActiveSkill="3"` inside a MetaSpellslinger group selects the 3rd gem (`ArcPlayer`).
    let spellslinger = |main| {
        let gems = r#"<Gem skillId="MetaSpellslingerPlayer" level="1" enabled="true"/>
          <Gem skillId="FrostBombPlayer" level="20" enabled="true"/>
          <Gem skillId="ArcPlayer" level="20" enabled="true"/>"#;
        select_skill("Sorceress", main, gems, EMPTY_ITEMS)
    };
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

    // 1. Atziri's Communion reserves Life -> auto OnLowLife, Ingenuity scales Ring 1 & mirrored
    //    Ring 2 (Kalandra's Touch), active Flask enables DuringFlask/UsedLifeFlaskRecently,
    //    From Nothing is structural, Against the Darkness expands over Euclidean Small radius,
    //    and Ruby+Emerald+Sapphire jewels set tri-color conditions.
    let communion = |buff: &str| {
        format!(
            r#"<Gem skillId="{buff}" level="20" enabled="true"/>
          <Gem skillId="SupportAtzirisCommunionPlayer" level="1" enabled="true"/>"#
        )
    };
    let tree = r#"<Tree activeSpec="1"><Spec nodes="32763,52216,32683,19955">
        <Sockets>
          <Socket nodeId="32763" itemId="5"/>
          <Socket nodeId="52216" itemId="6"/>
        </Sockets>
      </Spec></Tree>"#;
    let skills = skill_set_xml(&[
        (
            1,
            r#"<Gem skillId="IceShotPlayer" level="20" quality="20" enabled="true"/>
          <Gem skillId="SupportExecutePlayerThree" level="1" enabled="true"/>"#,
        ),
        (1, &communion("HeraldOfIcePlayer")),
        (1, &communion("HeraldOfThunderPlayer")),
        (1, &communion("GhostDancePlayer")),
        (1, &communion("WindDancerPlayer")),
        (
            1,
            r#"<Gem skillId="IntoTheBreachPlayer" level="20" enabled="true"/>"#,
        ),
    ]);
    let items = item_set_xml(
        &[
            r#"<Item id="1">
Rarity: RARE
Test Bow
Warmonger Bow
Quality: 20
Implicits: 0
Adds 100 to 100 Physical Damage
        </Item>"#,
            &life_item_xml(2, "Test Ring", "Ruby Ring", 100),
            r#"<Item id="3">
Rarity: UNIQUE
Kalandra's Touch
Ring
Implicits: 0
Reflects opposite Ring
        </Item>"#,
            r#"<Item id="4">
Rarity: UNIQUE
Ingenuity
Utility Belt
Implicits: 0
25% increased bonuses gained from left Equipped Ring
50% increased bonuses gained from right Equipped Ring
        </Item>"#,
            r#"<Item id="5">
Rarity: UNIQUE
Against the Darkness
Time-Lost Diamond
Radius: Small
Implicits: 0
Notable Passive Skills in Radius also grant Gain 4% of Damage as Extra Fire Damage
        </Item>"#,
            r#"<Item id="6">
Rarity: UNIQUE
From Nothing
Diamond
Implicits: 0
Passives in Radius of Chaos Inoculation can be Allocated
without being connected to your tree
        </Item>"#,
            &life_item_xml(7, "Red Gem", "Ruby", 10),
            &life_item_xml(8, "Green Gem", "Emerald", 10),
            &life_item_xml(9, "Blue Gem", "Sapphire", 10),
            r#"<Item id="10">
Rarity: MAGIC
Abundant Ultimate Life Flask
Implicits: 0
        </Item>"#,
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
    let imp = import_xml(&xml, &pack, &dec);
    // From Nothing must produce zero unmatched_item_line; Against the Darkness is parsed into radius_jewel_grants.
    assert!(
        !has_import_issue(&imp.build, "unmatched_item_line"),
        "unexpected unmatched_item_line: {:?}",
        imp.build.import_unsupported
    );
    assert_eq!(imp.build.radius_jewel_grants.len(), 1);
    let upgraded = xml.replace("Radius: Small\nImplicits: 0",
        "Radius: Small\nImplicits: 0\nUpgrades Radius to Medium\n22% increased Effect of Notable Passive Skills in Radius");
    let jewel = import_xml(&upgraded, &pack, &dec).build;
    let implicit = import_xml(&upgraded.replace("Radius: Small\n", ""), &pack, &dec);
    assert_eq!(
        implicit.build.radius_jewel_grants,
        jewel.radius_jewel_grants
    );
    assert_eq!(jewel.radius_jewel_grants.len(), 2);
    assert!(jewel.radius_jewel_grants.iter().all(|g| g.1 == 966));
    let upgraded = eval_pack(&pack, jewel, &[MainHandAvgHit]);
    assert_no_unsupported_stat(&upgraded, "local_jewel_display_radius_change");
    assert_no_unsupported_stat(&upgraded, "local_jewel_notable_passive_in_radius_effect_+%");
    for condition in [
        ConditionKey::DuringFlask,
        ConditionKey::UsedLifeFlaskRecently,
        ConditionKey::HasRubyEmerald,
        ConditionKey::HasEmeraldSapphire,
        ConditionKey::HasRubySapphire,
    ] {
        assert!(
            imp.build.scenario.conditions.contains(&condition),
            "missing {condition:?}"
        );
    }
    // Ingenuity scaled Ring 1 (+100 -> +125) and mirrored Ring 2 (+100 -> +150) = +275 total life from rings.
    let ring_life = item_stat(&imp.build, "import_item_2_", "base_maximum_life");
    approx(ring_life, 275.0);
    let b = &imp.build;
    assert_eq!(
        b.equipped_bases
            .iter()
            .filter(|(_, id)| id.contains("/Rings/"))
            .count(),
        2
    );
    let (marker, src) = b
        .packets
        .iter()
        .find_map(|p| p.provenance.reflection.as_ref())
        .unwrap();
    let session = Session::open_with_pack(b.clone(), pack.clone()).unwrap();
    let metric = MaxLife;
    let both = session.eval(&[metric]);
    assert_no_unsupported_stat(&both, "local_ring_duplicate_other_ring");
    let without = |id: &SourceInstanceId| {
        session.eval_patched(
            &[BuildPatch::RemovePacket {
                instance_id: id.clone(),
            }],
            &[metric],
        )
    };
    for (ring, bonus) in [
        ("equipped_ring1_effect_of_bonuses_+%", 25.),
        ("equipped_ring2_effect_of_bonuses_+%", 50.),
    ] {
        let packet = b
            .packets
            .iter()
            .find(|p| p.slots.iter().any(|s| s.stat_id == ring))
            .unwrap();
        approx(
            both.metrics[&metric] - without(&packet.instance_id).metrics[&metric],
            bonus,
        );
    }
    let no_mirror = without(marker);
    let no_source = without(src);
    assert_rejected(&no_source, |u| {
        u.stat_id == "local_ring_duplicate_other_ring"
    });
    approx(both.metrics[&metric] - no_mirror.metrics[&metric], 150.0);
    approx(both.metrics[&metric] - no_source.metrics[&metric], 275.0);

    // When pack has spirit_reservation & passive pos, verify Atziri OnLowLife and Against the Darkness DPS boost.
    let has_v4_pack = pack
        .find_skill_level("HeraldOfIcePlayer", 0, 20)
        .is_some_and(|l| l.spirit_reservation > 0)
        && pack
            .passives
            .iter()
            .any(|n| n.graph_id == 32763 && n.pos.is_some());
    if has_v4_pack {
        let mut no_atziri = imp.build.clone();
        no_atziri.life_reserved_groups.clear();
        let mut no_atd = imp.build.clone();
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
            let mut build = imp.build.clone();
            build.radius_jewel_grants.push((
                32763,
                840,
                true,
                "local_jewel_notable_passive_in_radius_effect_+%".into(),
                10.0,
            ));
            let report = eval_pack(&Arc::new(partial), build, &[MainHandAvgHit]);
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
        let hit_full = eval_hit(imp.build);
        let hit_no_ll = eval_hit(no_atziri);
        let hit_no_atd = eval_hit(no_atd);
        approx(batch.metric(0, 0), hit_no_atd);
        // Execute III gives +30% more on Low Life -> hit_full / hit_no_ll == 1.30.
        approx_eps(hit_full / hit_no_ll, 1.30, 1e-3);
        // Endless Blizzard (19955) is within Small radius (840) of socket 32763 -> Against the Darkness boosts hit.
        assert!(
            hit_full > hit_no_atd,
            "Against the Darkness must boost hit: {hit_no_atd} -> {hit_full}"
        );
    }

    // 2. DemonFormPlayer default 10 stacks boosts spell damage & cast speed, respects inDemonForm=false,
    //    and skips when Chaos Inoculation is allocated; TwisterPlayer uses periodic hit_rate_override.
    let make_df = |in_df: bool, ci: bool, stacks: Option<f64>| {
        let mut b = BuildSpec {
            skill_level: Some(level_20("ArcPlayer")),
            active_buffs: if in_df {
                vec![level_20("DemonFormPlayer")]
            } else {
                vec![]
            },
            ..Default::default()
        };
        if let Some(n) = stacks {
            b.scenario.vars.insert(ScenarioVar::DemonFlameStacks, n);
            b.packets
                .push(passive_pkt("cap", &[("max_demon_form_stacks", 10.)]));
        }
        if ci {
            b.packets
                .push(passive_pkt("ci", &[("keystone_chaos_inoculation", 1.0)]));
        }
        eval_pack(&pack, b, &[MainHandAvgHit, CombinedAps])
    };
    let df_off = make_df(false, false, None);
    let df_on = make_df(true, false, None);
    let df_ci = make_df(true, true, None);
    assert!(df_on.metrics[&MainHandAvgHit] > df_off.metrics[&MainHandAvgHit] * 1.25);
    assert!(df_on.metrics[&CombinedAps] > df_off.metrics[&CombinedAps] * 1.20);
    approx(
        df_ci.metrics[&MainHandAvgHit],
        df_off.metrics[&MainHandAvgHit],
    );

    let capped = make_df(true, false, Some(15.));
    assert_eq!(capped.metrics, df_on.metrics);
    let form = &capped.buff_stats["DemonFormPlayer"];
    approx(form["cooldown_after_form_seconds"], 15.);
    approx(form["life_loss_per_second"], 1112. / 6.);
    approx(form["net_life_per_second"], -1112. / 6.);
    assert_no_unsupported_stat(&capped, "max_demon_form_stacks");
    assert_eq!(
        make_df(true, false, Some(0.)).metrics[&MainHandAvgHit],
        df_off.metrics[&MainHandAvgHit]
    );

    // TwisterPlayer periodic hit_rate_override (~1/0.66s = 1.515/s) differs from attack APS.
    let tw = eval_pack(
        &pack,
        BuildSpec {
            weapons: vec![main_hand(100., 2.0, 5.0)],
            skill_level: Some(level_20("TwisterPlayer")),
            ..Default::default()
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
    let (Some(mystic_id), Some(aa_id)) = (
        passive_with("equipped_jewellery_effect_of_bonuses_+%"),
        passive_with("keystone_arcane_archery"),
    ) else {
        return;
    };
    let tree = format!(r#"<Tree activeSpec="1"><Spec nodes="{mystic_id},{aa_id}"/></Tree>"#);
    let skills = skill_set_xml(&[(1, r#"<Gem skillId="ArcPlayer" level="20" enabled="true"/>"#)]);
    let config = r#"<Config activeConfigSet="1"><ConfigSet id="1">
        <Input name="multiplierTailwind" number="8"/>
      </ConfigSet></Config>"#;
    let items = item_set_xml(
        &[
            r#"<Item id="1">
Rarity: RARE
Test Bow
Warmonger Bow
Implicits: 0
        </Item>"#,
            r#"<Item id="2">
Rarity: RARE
Test Wand
Withered Wand
Implicits: 0
+100 to maximum Mana
        </Item>"#,
            &life_item_xml(3, "Test Amulet", "Jade Amulet", 100),
        ],
        r#"<ItemSet id="1">
          <Slot name="Weapon 1" itemId="1"/>
          <Slot name="Weapon 2" itemId="2"/>
          <Slot name="Amulet" itemId="3"/>
        </ItemSet>"#,
    );
    let xml = build_xml(90, "Ranger", &[&tree, &skills, config, &items]);
    let imp = import_xml(&xml, &pack, &dec);
    // Mystic Attunement (+25%) scaled Amulet's +100 Life -> +125 Life.
    let amu_life = item_stat(&imp.build, "import_item_3_", "base_maximum_life");
    approx(amu_life, 125.0);
    // Arcane Archery (50% less bonuses from equipped Wand while wielding a Bow) scaled +100 Mana -> +50 Mana.
    let wand_mana = item_stat(&imp.build, "import_item_2_", "base_maximum_mana");
    approx(wand_mana, 50.0);
    let session = Session::open_with_pack(imp.build.clone(), pack.clone()).unwrap();
    let metrics = &[MaxLife, MaxMana];
    let both = session.eval(metrics);
    for (graph_id, stat, metric, delta) in [
        (
            mystic_id,
            "equipped_jewellery_effect_of_bonuses_+%",
            MaxLife,
            25.,
        ),
        (aa_id, "keystone_arcane_archery", MaxMana, -50.),
    ] {
        let without = session.eval_patched(&[BuildPatch::DeallocatePassive { graph_id }], metrics);
        approx(both.metrics[&metric] - without.metrics[&metric], delta);
        assert_no_unsupported_stat(&both, stat);
    }
    // Config multiplierTailwind=8 parsed into ScenarioVar::TailwindStacks.
    approx(
        imp.build
            .scenario
            .vars
            .get(&ScenarioVar::TailwindStacks)
            .copied()
            .unwrap_or(0.0),
        8.0,
    );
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
fn local_flask_rolls_and_charm_events_follow_their_own_items() {
    use pobr_core::CharmEvent;
    let Some((pack, dec)) = load_pack() else {
        return;
    };
    let xml = r#"<PathOfBuilding2><Build level="80" className="Witch"/>
      <Tree activeSpec="1"><Spec nodes=""/></Tree>
      <Items activeItemSet="1">
        <Item id="1">
Rarity: RARE
First
Ultimate Life Flask
Quality: 20
Implicits: 0
20% increased Amount Recovered
20% increased maximum Charges
50% increased Recovery rate
20% reduced Charges per use
        </Item>
        <Item id="2">
Rarity: RARE
Second
Ultimate Mana Flask
Implicits: 0
10% increased Amount Recovered
        </Item>
        <Item id="3">
Rarity: RARE
Third
Thawing Charm
Implicits: 1
Used when you become Frozen
20% increased Duration
        </Item>
        <ItemSet id="1">
          <Slot name="Flask 1" itemId="1"/>
          <Slot name="Flask 2" itemId="2"/>
          <Slot name="Charm 1" itemId="3"/>
        </ItemSet>
      </Items></PathOfBuilding2>"#;
    let mut b = import_xml(xml, &pack, &dec).build;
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
    let two = xml.replace("<ItemSet id=",
        "<Item id=\"4\">Rarity: NORMAL\nThawing Charm\nQuality: 10\nImplicits: 1\nUsed when you become Frozen</Item><ItemSet id=")
        .replace("</ItemSet>", r#"<Slot name="Charm 6" itemId="4"/></ItemSet>"#);
    let pair = eval(&import_xml(&two, &pack, &dec).build);
    assert_complete(&pair);
    let durations: Vec<_> = pair
        .flasks
        .iter()
        .filter(|f| f.base_id == charm.base_id)
        .map(|f| (f.charm_slot, f.duration_seconds))
        .collect();
    assert_eq!(durations, [(Some(1), 3.6), (Some(6), 3.3)]);

    let mut empowered = import_xml(&two, &pack, &dec).build;
    empowered.packets.push(item_pkt(
        "chest",
        SlotKind::Armour,
        &[
            ("gain_wildwood_empowerment_bonus_per_charm", 1., false),
            ("cannot_use_charms", 1., false),
        ],
    ));
    let r = eval(&empowered);
    assert_complete(&r);
    approx(r.self_effects["freeze"]["duration_mult"], 25.);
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
    let r = eval(&empowered);
    assert_complete(&r);
    approx(r.self_effects["freeze"]["duration_mult"], 25.);
    approx(r.skill_use["recharge_on_kill_pct"], 10.);
    b.scenario.charm_event = Some(CharmEvent::Freeze);
    assert!(eval(&b).flasks.iter().any(|f| f.triggered));
    b.scenario.charm_event = Some(CharmEvent::Ignite);
    assert!(!eval(&b).flasks.iter().any(|f| f.triggered));
    b.scenario.charm_event = Some(CharmEvent::Freeze);
    let mut local = b
        .packets
        .iter()
        .find(|p| p.provenance.entity_id == life.base_id)
        .unwrap()
        .clone();
    local.instance_id = SourceInstanceId("extra".into());
    local.slots = [
        ("local_charges_added_+%", 20.),
        ("local_flask_gain_X_charges_every_minute", 10.),
        ("local_flask_recovers_instantly", 1.),
    ]
    .map(|(k, value)| StatSlot {
        stat_id: k.into(),
        value,
        is_local: true,
    })
    .into();
    b.packets.push(local);
    b.packets
        .push(passive_pkt("disabled", &[("cannot_use_charms", 1.)]));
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
    for (time, guard) in [(0., 341.), (4., 0.)] {
        use_flask
            .scenario
            .vars
            .insert(ScenarioVar::SecondsSinceManaFlaskUse, time);
        if time > 0. {
            use_flask
                .scenario
                .conditions
                .insert(ConditionKey::HasAllyInPresence);
        }
        let r = eval_pack(&pack, use_flask.clone(), &[GuardPool, CombinedDps]);
        assert_complete(&r);
        let f = r.flasks.iter().find(|f| f.base_id == mana.base_id).unwrap();
        approx(f.life, 34.1);
        assert_eq!(r.metrics[&CombinedDps], 0.);
        let share = if time > 0. { 0.34 } else { 0. };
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
    b.scenario.vars.insert(SkillLifeCost, 59.);
    for (time, bonus) in [(None, 1.), (Some(0.), 1.15), (Some(8.), 1.)] {
        if let Some(t) = time {
            b.scenario.vars.insert(SecondsSinceManaFlaskUse, t);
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
        skill_level: Some(level_20(id)),
        skill_quality: 20,
        linked_supports: vec!["SupportAdditionalRemnantTwoPlayer".into()],
        allocated_passives: vec![46124, 63739, 20677, 49189],
        ..Default::default()
    };
    for (age, life, mana) in [(0., 20., 18.), (4., 0., 12.)] {
        b.scenario
            .vars
            .insert(ScenarioVar::SecondsSinceRemnantPickup, age);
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
    let counts = [
        (StrengthMotes, 9.),
        (DexterityMotes, 9.),
        (IntelligenceMotes, 0.),
    ];
    b.scenario.vars.extend(counts);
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
        skill_level: Some(level_20("LightningBoltPlayer")),
        active_buffs: [curse, plating, ghost, mana, ice].map(level_20).into(),
        packets: vec![passive_pkt(
            "global",
            &[
                ("remnant_effect_+%", 20.0),
                ("curse_delay_+%", -10.0),
                ("base_curse_duration_+%", 10.0),
            ],
        )],
        ..Default::default()
    };
    let session = |b: &BuildSpec| Session::open_with_pack(b.clone(), pack.clone()).unwrap();
    b.base_evasion = 500.;
    b.scenario.conditions.insert(ConditionKey::BeenHitRecently);
    assert_eq!(session(&b).eval(&[EsRegen]).metrics[&EsRegen], 0.);
    b.scenario
        .conditions
        .insert(ConditionKey::LostGhostShroudRecently);
    let metrics = &[
        EsRegen,
        Evasion,
        AreaOfEffect,
        SkillDuration,
        CombinedDps,
        ManaRemnantGain,
        RemnantEffectMult,
    ];
    let eval = |b: &BuildSpec| session(b).eval(metrics);
    let base = eval(&b);
    let mut reserved = BuildSpec {
        active_buffs: vec![level_20(ghost)],
        active_buff_qualities: vec![level_20(ghost)],
        life_reserved_groups: vec![(
            ghost.into(),
            20,
            vec!["SupportAtzirisCommunionPlayer".into()],
        )],
        packets: vec![passive_pkt(
            "non-minion",
            &[("reservation_efficiency_+%_of_non_minion_skills", 10.)],
        )],
        ..Default::default()
    };
    for (quality, available) in [(20, 847.), (0, 820.)] {
        reserved.active_buff_qualities[0].1 = quality;
        let r = session(&reserved).eval(&[LifeBeforeHit, ReservationEfficiency]);
        assert_complete(&r);
        assert_eq!(r.metrics[&LifeBeforeHit], available);
        approx(r.metrics[&ReservationEfficiency], 110.);
    }
    let mut delayed = b.clone();
    delayed
        .packets
        .push(passive_pkt("curse", &[("curse_effect_+%", 20.)]));
    delayed.active_buff_supports = buff_links(&[
        (mana, "SupportInterludePlayerTwo"),
        (curse, "SupportSlowPotencyPlayer"),
        (curse, "SupportRapidCastingPlayerTwo"),
    ]);
    for (age, mult) in [(0., 0.), (4.99, 0.), (5., 1.6), (8., 1.6)] {
        delayed
            .scenario
            .vars
            .insert(ScenarioVar::SecondsSinceRemnantPickup, age);
        let r = eval(&delayed);
        assert_complete(&r);
        approx(r.metrics[&ManaRemnantGain], 281. * mult);
        approx(r.buff_stats[curse]["cast_time_seconds"], 0.7 / 1.2);
        approx(r.buff_stats[curse]["slow_magnitude_pct"], 79.);
        approx(r.buff_stats[curse]["slower_expiry_pct"], 30.);
        assert_eq!(r.metrics[&CombinedDps], base.metrics[&CombinedDps]);
    }
    let into = "IntoTheBreachPlayer";
    let mut flames = BuildSpec {
        active_buffs: vec![level_20(into)],
        packets: vec![passive_pkt(
            "colour",
            &[("can_only_spawn_purple_flame_of_chayula_remnants", 1.)],
        )],
        ..Default::default()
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
    solo.linked_supports
        .push("SupportUhtredExodusPlayer".into());
    let higher = eval(&solo);
    assert!(higher.complete && higher.metrics[&CombinedDps] > base.metrics[&CombinedDps]);
    solo.linked_supports
        .push("SupportRapidCastingPlayerTwo".into());
    approx(
        eval(&solo).metrics[&CombinedDps],
        base.metrics[&CombinedDps] * 1.2,
    );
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
    for (skill, key, value) in [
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
    ] {
        approx(r.buff_stats[skill][key], value);
    }
    approx(r.metrics[&EsRegen], r.metrics[&Evasion] * 0.02);
    approx(r.metrics[&ManaRemnantGain], 281. * 1.45);
    let primary = linked.eval_patched(
        &[BuildPatch::AddSupport {
            support: pobr_core::SupportSpec {
                id: "main".into(),
                packet: nonlocal_pkt(
                    "main",
                    SourceDomain::Skill {
                        effect_id: "main".into(),
                        set_id: "main".into(),
                    },
                    &[("base_skill_area_of_effect_+%", 35.)],
                ),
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
    b.scenario.conditions.insert(ConditionKey::EnemyLowLife);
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
fn cursed_ground_occupies_one_curse_only_while_the_enemy_is_inside() {
    let Some(pack) = common::load_pack() else {
        return;
    };
    let weak = "ElementalWeaknessPlayer";
    let mut b = BuildSpec {
        skill_level: Some(level_20("LightningBoltPlayer")),
        active_buffs: vec![level_20(weak)],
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
        ..Default::default()
    };
    let check = |b: &BuildSpec, mult, hinder| {
        let r = eval_pack(&pack, b.clone(), &[CombinedDps, SlowPotency]);
        assert_complete(&r);
        approx(r.metrics[&SlowPotency], 120.);
        approx(r.skill_use["hinder_duration_seconds"], 6.);
        approx(r.skill_use["hinder_on_hit_pct"], 25.);
        assert_eq!(r.skill_use.get("hinder_slow_pct").copied(), hinder);
        approx(r.buff_stats[weak]["curse_zone_limit"], 2.);
        approx(r.metrics[&CombinedDps], (30. + 565.) / 2. / 0.85 * mult);
    };
    check(&b, 1.59 * 1.1 * 1.2, Some(18.));
    b.scenario
        .conditions
        .insert(ConditionKey::EnemyOutsideCursedGround);
    check(&b, 1., None);
    b.active_buffs.push(level_20("TemporalChainsPlayer"));
    check(&b, 1.1 * 1.2, Some(18.));
    b.scenario.conditions.clear();
    check(&b, 1.59 * 1.1 * 1.2, Some(18.));
    b.packets.push(passive_pkt(
        "second",
        &[("number_of_additional_curses_allowed", 1.)],
    ));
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
        skill_level: Some(level_20("LightningBoltPlayer")),
        equipped_bases: vec![(
            SlotKind::WeaponMain,
            "Metadata/Items/Weapons/TwoHandWeapons/Bows/FourBow1".into(),
        )],
        skip_base_implicits: true,
        active_buffs: [ice, storm, frost, "WitheringPresencePlayer"]
            .map(level_20)
            .into(),
        active_buff_qualities: [storm, frost].map(level_20).into(),
        ..Default::default()
    };
    b.scenario.enemy_resists[2] = 20.;
    b.scenario.enemy_evasion = Some(1_000_000.);
    let run = |b| eval_pack(&pack, b, &[MainHandAvgHit, FreezeBuildup]);
    let first = run(b.clone());
    b.active_buff_supports = buff_links(&[
        (ice, "SupportAddedChaosDamagePlayer"),
        (ice, "SupportEmbitterPlayer"),
        (ice, "SupportFreezePlayer"),
        (storm, "SupportAddedColdDamagePlayer"),
        (storm, "SupportElectrocutePlayer"),
        (frost, "SupportAddedColdDamagePlayer"),
    ]);
    let r = run(b.clone());
    assert_complete(&r);
    assert_eq!(r.metrics, first.metrics);
    b.linked_supports
        .push("SupportAddedFireDamagePlayer".into());
    let main = run(b);
    assert_complete(&main);
    assert_ne!(main.metrics, r.metrics);
    assert_eq!(main.buff_stats, r.buff_stats);
    approx(r.metrics[&FreezeBuildup], 100.);
    let hit = "main_hand_avg_hit";
    approx(first.buff_stats[ice][hit], 7.5 * 2.86 * 0.8);
    approx(r.buff_stats[ice][hit], 7.5 * 2.86 * 1.2 * 0.8);
    approx(r.buff_stats[storm][hit], 7.5 * 1.22 * (0.5 + 0.25 * 0.8));
    approx(r.buff_stats[frost][hit], 205. * 1.25 * 0.8);
    approx(
        r.buff_stats[frost]["time_to_max_stacks_seconds"],
        6. * 0.725,
    );
    approx(r.buff_stats[storm]["storm_hits"], 5.);
    approx(
        r.buff_stats[storm]["electrocute_buildup_hit"],
        7.5 * 1.22 * 0.5,
    );
    assert!(!r.skill_use.contains_key("electrocute_buildup_hit"));
    assert_eq!(
        r.buff_stats["WitheringPresencePlayer"]["peak_withered_stacks"],
        5.
    );
    approx(r.buff_stats[frost]["freeze_buildup"], 300.);
    approx(r.buff_stats[ice]["freeze_buildup"], 0.);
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
        packets: vec![passive_pkt(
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
        )],
        ..Default::default()
    };
    b.scenario.vars.insert(ScenarioVar::PowerCharges, 3.);
    let eval = |b| eval_pack(&pack, b, &[ChargeGenChance, SkillDuration]);
    let r = eval(b.clone());
    assert_complete(&r);
    approx(r.metrics[&ChargeGenChance], 5.);
    approx(r.metrics[&SkillDuration], 100.);
    approx(r.skill_use["power_on_crit_pct"], 40.);
    approx(r.skill_use["power_charges_per_infusion"], 1.05);
    approx(r.skill_use["power_charge_seconds"], 18.);
    approx(r.buff_stats[frenzy]["frenzy_charges_per_trigger"], 1.65);
    approx(r.buff_stats[frenzy]["random_charges_per_trigger"], 0.15);
    approx(
        r.buff_stats["MagmaBarrierPlayer"]["endurance_charges_per_trigger"],
        1.05,
    );
    approx(r.buff_stats[drain]["charge_drain_seconds"], 12.4);
    approx(r.buff_stats[drain]["expected_charge_drain"], 0.9);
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
        b.scenario
            .conditions
            .insert(ConditionKey::HasAllyInPresence);
    }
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
        packets: vec![passive_pkt(
            "presence",
            &[
                ("presence_area_+%", 20.),
                ("unique_double_presence_radius", 1.),
                ("self_elemental_status_duration_-%", 20.),
                ("base_avoid_chill_%", 35.),
                ("chill_effectiveness_on_self_+%", -25.),
            ],
        )],
        ..Default::default()
    };
    b.scenario.conditions.insert(ConditionKey::BannerPlanted);
    b.scenario.vars.insert(ScenarioVar::WindDancerStacks, 2.);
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
        skill_level: Some(level_20("LightningBoltPlayer")),
        active_buffs: [ghost, mana].map(level_20).into(),
        active_buff_supports: buff_links(&[
            (ghost, "SupportHerDeclarationPlayer"),
            (mana, "SupportKhatalsRejuvenationPlayer"),
        ]),
        ..Default::default()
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
fn socket_grants_are_scaled_once_and_only_with_a_verified_origin() {
    let Some((pack, dec)) = load_pack() else {
        return;
    };
    for (rune, line, expected, supported) in [
        ("Perfect Body Rune", "{rune}+90", 144., true),
        ("Perfect Body Rune", "{rune}+144", 144., true),
        ("Perfect Body Rune", "{rune}+105", 105., false),
        ("Perfect Body Rune", "+90", 90., false),
        ("Unknown Rune", "{rune}+90", 90., false),
    ] {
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
        let b = import_xml(&xml, &pack, &dec).build;
        let life: Vec<_> = b
            .packets
            .iter()
            .flat_map(|p| &p.slots)
            .filter(|s| s.stat_id == "base_maximum_life")
            .map(|s| s.value)
            .collect();
        assert_eq!(life, [expected, 14.]);
        let r = eval_pack(&pack, b, &[]);
        assert_eq!(
            r.complete, supported,
            "{line} {:?}",
            r.coverage_gate.unsupported
        );
    }
}
