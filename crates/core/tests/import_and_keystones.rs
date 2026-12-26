//! Regression tests for PoB2 import isolation, passive attachments, skill level bounds,
//! clipboard crit scaling, and PoE2 defence Keystones (CI / EB / IR / MoM).

use std::sync::Arc;

use pobr_core::{
    BuildPatch, BuildSpec, ClipboardDecoder, ConditionKey, GamePack, MetricId, Provenance,
    ScenarioInput, Session, SlotKind, SourceDomain, SourceInstanceId, SourcePacket, StatSlot,
    import_build_code,
};

fn encode_pob_xml(xml: &str) -> String {
    pobr_core::build_export::encode_pob_xml(xml).unwrap()
}

fn load_pack() -> Option<(Arc<GamePack>, ClipboardDecoder)> {
    let path = match std::env::var("POBR_NEXT_PACK") {
        Ok(p) => p,
        Err(std::env::VarError::NotPresent) => return None,
        Err(e) => panic!("failed to read POBR_NEXT_PACK env var: {e}"),
    };
    let bytes = std::fs::read(&path)
        .unwrap_or_else(|e| panic!("failed to read POBR_NEXT_PACK at {path}: {e}"));
    let pack = Arc::new(
        GamePack::from_json_slice(&bytes)
            .unwrap_or_else(|e| panic!("failed to parse POBR_NEXT_PACK at {path}: {e}")),
    );
    let dec = ClipboardDecoder::from_pack(&pack);
    Some((pack, dec))
}

fn approx(a: f64, b: f64, tol: f64) {
    assert!((a - b).abs() <= tol, "expected {b} ± {tol}, got {a}");
}

#[test]
fn keystones_ci_eb_ir_mom_and_zero_flag_semantics() {
    let pkt = |id: &str, stats: &[(&str, f64)]| SourcePacket {
        instance_id: SourceInstanceId(id.into()),
        domain: SourceDomain::Passive,
        slots: stats
            .iter()
            .map(|&(s, v)| StatSlot {
                stat_id: s.into(),
                value: v,
                is_local: false,
            })
            .collect(),
        provenance: Provenance::default(),
    };

    // Flag value 0 must NOT activate Chaos Inoculation.
    let ci_zero = BuildSpec {
        base_life: 500.0,
        packets: vec![pkt("z", &[("keystone_chaos_inoculation", 0.0)])],
        ..BuildSpec::default()
    };
    let r0 = Session::open(ci_zero).unwrap().eval(&[MetricId::MaxLife]);
    approx(r0.metrics[&MetricId::MaxLife], 500.0, 1e-6);

    // CI active: MaxLife = 1, ChaosRes = 100, chaos hit deals 0 ES/life loss.
    let ci = BuildSpec {
        base_life: 500.0,
        base_es: 200.0,
        packets: vec![pkt("ci", &[("keystone_chaos_inoculation", 1.0)])],
        scenario: ScenarioInput {
            incoming_chaos_hit: 100.0,
            ..Default::default()
        },
        ..BuildSpec::default()
    };
    let r_ci = Session::open(ci).unwrap().eval(&[
        MetricId::MaxLife,
        MetricId::ChaosRes,
        MetricId::ChaosEsAbsorbed,
        MetricId::ChaosLifeTaken,
    ]);
    approx(r_ci.metrics[&MetricId::MaxLife], 1.0, 1e-6);
    approx(r_ci.metrics[&MetricId::ChaosRes], 100.0, 1e-6);
    approx(r_ci.metrics[&MetricId::ChaosEsAbsorbed], 0.0, 1e-6);
    approx(r_ci.metrics[&MetricId::ChaosLifeTaken], 0.0, 1e-6);

    // EB includes flat ES mods; IR includes flat Evasion mods; MoM halves mana regen and absorbs hit.
    let conv = BuildSpec {
        base_life: 500.0,
        base_mana: 300.0,
        base_es: 100.0,
        base_evasion: 100.0,
        packets: vec![pkt(
            "ks",
            &[
                ("keystone_eldritch_battery", 1.0),
                ("base_maximum_energy_shield", 60.0),
                ("keystone_iron_reflexes", 1.0),
                ("base_evasion_rating", 60.0),
                ("keystone_mana_shield", 1.0),
            ],
        )],
        scenario: ScenarioInput {
            incoming_chaos_hit: 100.0,
            ..Default::default()
        },
        ..BuildSpec::default()
    };
    let rc = Session::open(conv).unwrap().eval(&[
        MetricId::MaxEs,
        MetricId::MaxMana,
        MetricId::Armour,
        MetricId::Evasion,
        MetricId::ManaRegen,
        MetricId::ChaosLifeTaken,
    ]);
    approx(rc.metrics[&MetricId::MaxEs], 0.0, 1e-6);
    approx(rc.metrics[&MetricId::MaxMana], 460.0, 1e-6);
    approx(rc.metrics[&MetricId::Armour], 160.0, 1e-6);
    approx(rc.metrics[&MetricId::Evasion], 0.0, 1e-6);
    // MoM: 460 * 0.04 * 0.5 = 9.2
    approx(rc.metrics[&MetricId::ManaRegen], 9.2, 1e-6);
    approx(rc.metrics[&MetricId::ChaosLifeTaken], 0.0, 1e-6);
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

    let imp = import_build_code(&encode_pob_xml(xml), Some(&pack), Some(&dec)).unwrap();
    let mut sess = Session::open_with_pack(imp.build, pack).unwrap();
    let r = sess.eval(&[MetricId::FireRes, MetricId::MaxLife]);
    // Base -60 + 24 (single actual implicit roll, NOT doubled by base implicit max 30, NOT leaked from set 1) = -36.
    approx(r.metrics[&MetricId::FireRes], -36.0, 1e-6);
    let life_with_str = r.metrics[&MetricId::MaxLife];

    // Unallocating node 1433 must drop its +5 Str (+10 Life) attribute override.
    sess.apply_patch(&BuildPatch::DeallocatePassive { graph_id: 1433 });
    let r_after = sess.eval(&[MetricId::MaxLife]);
    approx(
        r_after.metrics[&MetricId::MaxLife],
        life_with_str - 10.0,
        1e-6,
    );
}

#[test]
fn life_to_es_conversion_scales_with_es_and_purity_targets_player_and_catalyst_rules() {
    let pkt = |id: &str, stats: &[(&str, f64)]| SourcePacket {
        instance_id: SourceInstanceId(id.into()),
        domain: SourceDomain::Passive,
        slots: stats
            .iter()
            .map(|&(s, v)| StatSlot {
                stat_id: s.into(),
                value: v,
                is_local: false,
            })
            .collect(),
        provenance: Provenance::default(),
    };
    // 1200 base life, 5% Life->ES (= 60 base ES), +25% inc ES -> 1140 Life, 75 ES.
    let conv = BuildSpec {
        base_life: 1200.0,
        base_es: 0.0,
        packets: vec![pkt(
            "l2e",
            &[
                ("maximum_life_%_to_convert_to_maximum_energy_shield", 5.0),
                ("maximum_energy_shield_+%", 25.0),
            ],
        )],
        ..BuildSpec::default()
    };
    let r = Session::open(conv)
        .unwrap()
        .eval(&[MetricId::MaxLife, MetricId::MaxEs]);
    assert!(r.complete);
    approx(r.metrics[&MetricId::MaxLife], 1140.0, 1e-6);
    approx(r.metrics[&MetricId::MaxEs], 75.0, 1e-6);

    let Some((pack, dec)) = load_pack() else {
        return;
    };
    let mut b_aura = BuildSpec {
        base_life: 1000.0,
        active_buffs: vec![("PurityOfFirePlayer".into(), 20)],
        ..BuildSpec::default()
    };
    let ra = Session::open_with_pack(b_aura.clone(), Arc::clone(&pack))
        .unwrap()
        .eval(&[MetricId::FireRes]);
    assert!(ra.complete);
    assert!(
        ra.metrics[&MetricId::FireRes] > 0.0,
        "PurityOfFire must raise player FireRes, got {}",
        ra.metrics[&MetricId::FireRes]
    );

    b_aura.active_buffs = vec![("NonExistentBuffPlayer".into(), 1)];
    let ru = Session::open_with_pack(b_aura, Arc::clone(&pack))
        .unwrap()
        .eval(&[MetricId::FireRes]);
    assert!(!ru.complete, "unknown active_buff must fail closed");

    let xml_cat = r#"<PathOfBuilding2>
      <Build level="1" className="Witch" mainSocketGroup="1"/>
      <Tree activeSpec="1"><Spec nodes=""><Sockets/></Spec></Tree>
      <Items activeItemSet="1" weaponSet="1">
        <Item id="1">Rarity: RARE
Test Ring
Iron Ring
Catalyst: Xoph's
CatalystQuality: 20
Implicits: 0
{tags:fire,resistance}+40% to Fire Resistance
{tags:fire,resistance}{unscalable}+10% to Fire Resistance</Item>
        <ItemSet id="1"><Slot name="Ring 1" itemId="1"/></ItemSet>
      </Items>
      <Config activeConfigSet="1"><ConfigSet id="1"><Input name="resistancePenalty" number="0"/></ConfigSet></Config>
      <Skills activeSkillSet="1"><SkillSet id="1">
        <Skill enabled="true" mainActiveSkill="1">
          <Gem enabled="true" level="20" corruptLevel="-1" nameSpec="Spark" skillId="SparkPlayer"/>
        </Skill>
      </SkillSet></Skills>
    </PathOfBuilding2>"#;
    let imp = import_build_code(&encode_pob_xml(xml_cat), Some(&pack), Some(&dec)).unwrap();
    assert_eq!(imp.build.skill_level, Some(("SparkPlayer".into(), 19)));
    let rc = Session::open_with_pack(imp.build, pack)
        .unwrap()
        .eval(&[MetricId::FireRes]);
    // 40 * 1.20 = 48 (scaled by Xoph's) + 10 ({unscalable}) = 58.
    approx(rc.metrics[&MetricId::FireRes], 58.0, 1e-6);
}

#[test]
fn audit_p0_meta_stat_pruning_crit_weakness_arcane_surge_withered_and_yoke() {
    use pobr_core::{ConditionKey, ScenarioVar, SlotKind, SpellSpec, WeaponSpec};

    let pkt = |id: &str, stats: &[(&str, f64)]| SourcePacket {
        instance_id: SourceInstanceId(id.into()),
        domain: SourceDomain::Passive,
        slots: stats
            .iter()
            .map(|&(s, v)| StatSlot {
                stat_id: s.into(),
                value: v,
                is_local: false,
            })
            .collect(),
        provenance: Provenance::default(),
    };

    // 1. CriticalWeakness adds +1%/stack (cap 10) to TOTAL crit (unscaled by crit_inc).
    let mut cw_build = BuildSpec {
        weapons: vec![WeaponSpec {
            slot: SlotKind::WeaponMain,
            base_phys_min: 100.0,
            base_phys_max: 100.0,
            base_aps: 1.0,
            base_crit_pct: 5.0,
            ignore_poison_cap: false,
            base_poison_dps: 0.0,
        }],
        packets: vec![pkt("crit", &[("critical_strike_chance_+%", 100.0)])],
        ..BuildSpec::default()
    };
    cw_build
        .scenario
        .vars
        .insert(ScenarioVar::CriticalWeaknessStacks, 15.0); // clamps to 10
    let r_cw = Session::open(cw_build)
        .unwrap()
        .eval(&[MetricId::CritChance]);
    assert!(r_cw.complete);
    // (5% * 2.0) + 10% = 20% = 0.20 (NOT (5% + 10%) * 2.0 = 30%).
    approx(r_cw.metrics[&MetricId::CritChance], 0.20, 1e-9);

    // 2. ArcaneSurge: +15% INC cast speed + 20% MORE mana regen, both scaled by ArcaneSurgeEffect.
    let mut as_build = BuildSpec {
        base_mana: 1000.0,
        spell_base: Some(SpellSpec {
            base_lightning: 100.0,
            base_cast_rate: 1.0,
            base_crit_pct: 5.0,
            ..Default::default()
        }),
        packets: vec![pkt("as_eff", &[("arcane_surge_effect_on_self_+%", 100.0)])],
        ..BuildSpec::default()
    };
    as_build
        .scenario
        .conditions
        .insert(ConditionKey::ArcaneSurge);
    let r_as = Session::open(as_build)
        .unwrap()
        .eval(&[MetricId::CombinedAps, MetricId::ManaRegen]);
    assert!(r_as.complete);
    // 1.0 * (1 + 0.15 * 2.0) = 1.30 cast/s; 40/s * (1 + 0.20 * 2.0) = 56/s mana regen.
    approx(r_as.metrics[&MetricId::CombinedAps], 1.30, 1e-9);
    approx(r_as.metrics[&MetricId::ManaRegen], 56.0, 1e-9);

    // 3. WitheredStacks scales Poison DPS (with WitheredEffect) and NOT Chaos Hit damage.
    let mut w_build = BuildSpec {
        weapons: vec![WeaponSpec {
            slot: SlotKind::WeaponMain,
            base_phys_min: 100.0,
            base_phys_max: 100.0,
            base_aps: 1.0,
            base_crit_pct: 0.0,
            ignore_poison_cap: false,
            base_poison_dps: 0.0,
        }],
        packets: vec![pkt(
            "poi",
            &[
                ("non_skill_base_physical_damage_%_to_gain_as_chaos", 100.0),
                ("base_chance_to_poison_on_hit_%", 100.0),
                ("withered_magnitude_+%", 20.0),
            ],
        )],
        ..BuildSpec::default()
    };
    let r_w0 = Session::open(w_build.clone())
        .unwrap()
        .eval(&[MetricId::MainHandAvgHit, MetricId::PoisonDps]);
    w_build
        .scenario
        .vars
        .insert(ScenarioVar::WitheredStacks, 10.0);
    let r_w10 = Session::open(w_build)
        .unwrap()
        .eval(&[MetricId::MainHandAvgHit, MetricId::PoisonDps]);
    assert!(r_w0.complete && r_w10.complete);
    approx(
        r_w10.metrics[&MetricId::MainHandAvgHit],
        r_w0.metrics[&MetricId::MainHandAvgHit],
        1e-9,
    );
    // 10 stacks * floor(5 * 1.2) = +60% poison DPS taken -> 1.60x.
    approx(
        r_w10.metrics[&MetricId::PoisonDps],
        r_w0.metrics[&MetricId::PoisonDps] * 1.60,
        1e-9,
    );

    // 4. Pack-backed: single-slot banner/quiver meta-stat packets prune cleanly without empty_packet;
    //    multi-line CSD (Yoke of Suffering) decodes and applies EnemyDamageTaken.
    let Some((pack, dec)) = load_pack() else {
        return;
    };
    let meta_build = BuildSpec {
        base_life: 1000.0,
        packets: vec![
            pkt("b_only", &[("banner_aura_effect_+%", 20.0)]),
            pkt("q_only", &[("quiver_mod_effect_+%", 15.0)]),
        ],
        ..BuildSpec::default()
    };
    let r_meta = Session::open_with_pack(meta_build, Arc::clone(&pack))
        .unwrap()
        .eval(&[MetricId::MaxLife]);
    assert!(
        r_meta.complete,
        "single-slot meta-stat packets must prune cleanly: {:?}",
        r_meta.coverage_gate.unsupported
    );

    // Yoke of Suffering two-line wrapped mod decodes via CSD newline normalization.
    let xml_yoke = r#"<PathOfBuilding2>
      <Build level="1" className="Witch" mainSocketGroup="1"/>
      <Tree activeSpec="1"><Spec nodes=""><Sockets/></Spec></Tree>
      <Items activeItemSet="1" weaponSet="1">
        <Item id="1">Rarity: UNIQUE
Yoke of Suffering
Bloodstone Amulet
Implicits: 0
Enemies take 20% increased Damage for each Elemental Ailment type among
your Ailments on them</Item>
        <ItemSet id="1"><Slot name="Amulet" itemId="1"/></ItemSet>
      </Items>
      <Config activeConfigSet="1"><ConfigSet id="1">
        <Input name="conditionEnemyIgnited" boolean="true"/>
        <Input name="conditionEnemyChilled" boolean="true"/>
      </ConfigSet></Config>
      <Skills activeSkillSet="1"><SkillSet id="1">
        <Skill enabled="true" mainActiveSkill="1">
          <Gem enabled="true" level="1" nameSpec="Spark" skillId="SparkPlayer"/>
        </Skill>
      </SkillSet></Skills>
    </PathOfBuilding2>"#;
    let imp_yoke = import_build_code(&encode_pob_xml(xml_yoke), Some(&pack), Some(&dec)).unwrap();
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
    let xml = format!(
        r#"<PathOfBuilding2>
      <Build level="1" className="Witch" mainSocketGroup="1"/>
      <Tree activeSpec="1"><Spec nodes="{jewel_sock}"><Sockets>
        <Socket nodeId="{jewel_sock}" itemId="2"/>
      </Sockets></Spec></Tree>
      <Items activeItemSet="1" weaponSet="1">
        <Item id="1">Rarity: UNIQUE
Mageblood
Utility Belt
Implicits: 0
{{range:0.8}}All Mage&apos;s Legacies have (25-50)% increased effect per duplicate Mage&apos;s Legacy you have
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
      </Items>
      <Config activeConfigSet="1"><ConfigSet id="1"><Input name="resistancePenalty" number="0"/></ConfigSet></Config>
      <Skills activeSkillSet="1"><SkillSet id="1">
        <Skill enabled="true" mainActiveSkill="1">
          <Gem enabled="true" level="1" nameSpec="Spark" skillId="SparkPlayer"/>
        </Skill>
      </SkillSet></Skills>
    </PathOfBuilding2>"#
    );
    let imp = import_build_code(&encode_pob_xml(&xml), Some(&pack), Some(&dec)).unwrap();
    let mut sess = Session::open_with_pack(imp.build, Arc::clone(&pack)).unwrap();
    let r1 = sess.eval(&[
        MetricId::CritChance,
        MetricId::CritMult,
        MetricId::FireRes,
        MetricId::CombinedDps,
    ]);
    // Spark base crit 9% * (1 + 1.08) = 18.72%; Lesser Defiance Affinity = +8% FireRes;
    // Cooked notable (+50% crit mult) -> 2.50x crit mult.
    approx(r1.metrics[&MetricId::CritChance], 0.09 * 2.08, 1e-6);
    approx(r1.metrics[&MetricId::FireRes], 8.0, 1e-6);
    approx(r1.metrics[&MetricId::CritMult], 2.50, 1e-6);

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
    let r_dup = sess.eval(&[MetricId::CritMult]);
    approx(r_dup.metrics[&MetricId::CritMult], 2.50, 1e-6);

    // Deallocating both Cooked and the jewel socket removes both the Megalomaniac anoint and Affinity.
    sess.apply_patch(&BuildPatch::DeallocatePassive {
        graph_id: cooked_gid,
    });
    sess.apply_patch(&BuildPatch::DeallocatePassive {
        graph_id: jewel_sock,
    });
    let r_off = sess.eval(&[MetricId::CritMult, MetricId::FireRes]);
    approx(r_off.metrics[&MetricId::CritMult], 2.00, 1e-6);
    approx(r_off.metrics[&MetricId::FireRes], 0.0, 1e-6);

    // 2. ShieldWall without an equipped shield produces 0 DPS (no phantom weapon),
    //    and with a shield ignores main-hand local weapon mods.
    let no_shield = BuildSpec {
        skill_level: Some(("ShieldWallPlayer".into(), 20)),
        ..BuildSpec::default()
    };
    let r_ns = Session::open_with_pack(no_shield, Arc::clone(&pack))
        .unwrap()
        .eval(&[MetricId::CombinedDps]);
    approx(r_ns.metrics[&MetricId::CombinedDps], 0.0, 1e-9);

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
    let shield_only = BuildSpec {
        equipped_bases: vec![(pobr_core::SlotKind::WeaponOff, shield_id.clone())],
        skill_level: Some(("ShieldWallPlayer".into(), 20)),
        ..BuildSpec::default()
    };
    let mut shield_with_mh = shield_only.clone();
    shield_with_mh
        .equipped_bases
        .push((pobr_core::SlotKind::WeaponMain, sword_id));
    shield_with_mh.packets.push(SourcePacket {
        instance_id: SourceInstanceId("mh_local".into()),
        domain: SourceDomain::Item {
            slot: pobr_core::SlotKind::WeaponMain,
            is_local_section: true,
        },
        slots: vec![StatSlot {
            stat_id: "local_physical_damage_+%".into(),
            value: 300.0,
            is_local: true,
        }],
        provenance: Provenance::default(),
    });
    let r_sh1 = Session::open_with_pack(shield_only, Arc::clone(&pack))
        .unwrap()
        .eval(&[MetricId::CombinedDps]);
    let r_sh2 = Session::open_with_pack(shield_with_mh, pack)
        .unwrap()
        .eval(&[MetricId::CombinedDps]);
    assert!(r_sh1.metrics[&MetricId::CombinedDps] > 0.0);
    approx(
        r_sh2.metrics[&MetricId::CombinedDps],
        r_sh1.metrics[&MetricId::CombinedDps],
        1e-6,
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
        import_build_code(&code, pack.as_deref(), decoder.as_ref()).expect("import succeeds");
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
    let report = session.eval(&[
        MetricId::CombinedDps,
        MetricId::MaxLife,
        MetricId::Armour,
        MetricId::FireRes,
        MetricId::PhysMaxHit,
    ]);
    assert!(report.metrics.contains_key(&MetricId::CombinedDps));
    assert!(report.metrics.contains_key(&MetricId::MaxLife));
    assert!(report.metrics.contains_key(&MetricId::Armour));
    assert!(report.metrics.contains_key(&MetricId::FireRes));
    assert!(report.metrics.contains_key(&MetricId::PhysMaxHit));
}

#[test]
fn codex_import_fail_closed_regressions() {
    // #11 Build Code import must retain unknown supports AND surface unmatched item lines
    //     in `import_unsupported` so Session::eval fails closed (`complete == false`).
    let Some((pack, dec)) = load_pack() else {
        return;
    };
    let xml = r#"<PathOfBuilding2>
      <Build level="50" className="Witch" mainSocketGroup="1"/>
      <Tree activeSpec="1"><Spec nodes=""><Sockets/></Spec></Tree>
      <Skills activeSkillSet="1"><SkillSet id="1">
        <Skill enabled="true" mainActiveSkill="1">
          <Gem nameSpec="Spark" skillId="SparkPlayer" level="10" enabled="true"/>
          <Gem nameSpec="Missing" skillId="SupportMissingPlayer" level="1" enabled="true"/>
        </Skill>
      </SkillSet></Skills>
      <Items activeItemSet="1">
        <Item id="1">
Rarity: RARE
Test Ring
Iron Ring
Implicits: 0
+20 to maximum Life
Grants +999 Imaginary Unicorn Power
        </Item>
        <ItemSet id="1"><Slot name="Ring 1" itemId="1"/></ItemSet>
      </Items>
    </PathOfBuilding2>"#;
    let imported =
        import_build_code(&encode_pob_xml(xml), Some(&pack), Some(&dec)).expect("import");
    assert_eq!(
        imported.build.linked_supports,
        vec!["SupportMissingPlayer".to_owned()]
    );
    assert!(
        imported
            .build
            .import_unsupported
            .iter()
            .any(|u| u.reason == "unmatched_item_line"
                && u.stat_id.contains("Imaginary Unicorn Power")),
        "expected unmatched_item_line in import_unsupported, got {:?}",
        imported.build.import_unsupported
    );
    let rep = Session::open_with_pack(imported.build, Arc::clone(&pack))
        .unwrap()
        .eval(&[MetricId::CombinedDps, MetricId::MaxLife]);
    assert!(!rep.complete);
    assert!(
        rep.coverage_gate
            .unsupported
            .iter()
            .any(|u| u.reason == "unknown_linked_support" && u.stat_id == "SupportMissingPlayer")
    );
    assert!(
        rep.coverage_gate
            .unsupported
            .iter()
            .any(|u| u.reason == "unmatched_item_line")
    );

    // Codex re-check #7: all 4 additional build-code import error paths fail closed.
    // (a) Secondary skill group with unknown skill -> unknown_secondary_skill.
    let xml_sec_skill = r#"<PathOfBuilding2>
      <Build level="50" className="Warrior" mainSocketGroup="1"/>
      <Tree activeSpec="1"><Spec nodes=""><Sockets/></Spec></Tree>
      <Skills activeSkillSet="1"><SkillSet id="1">
        <Skill enabled="true" mainActiveSkill="1">
          <Gem nameSpec="Default Attack" skillId="MeleePlayer" level="1" enabled="true"/>
        </Skill>
        <Skill enabled="true" mainActiveSkill="1">
          <Gem nameSpec="Missing" skillId="MissingPlayer" level="1" enabled="true"/>
        </Skill>
      </SkillSet></Skills>
      <Items activeItemSet="1"><ItemSet id="1"/></Items>
    </PathOfBuilding2>"#;
    let imp_a = import_build_code(&encode_pob_xml(xml_sec_skill), Some(&pack), Some(&dec)).unwrap();
    let rep_a = Session::open_with_pack(imp_a.build, Arc::clone(&pack))
        .unwrap()
        .eval(&[MetricId::CombinedDps]);
    assert!(!rep_a.complete);
    assert!(
        rep_a
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.reason == "unknown_secondary_skill" && u.stat_id == "MissingPlayer")
    );

    // (b) Secondary skill group with valid curse + unknown support -> unknown_linked_support.
    let xml_sec_sup = r#"<PathOfBuilding2>
      <Build level="50" className="Warrior" mainSocketGroup="1"/>
      <Tree activeSpec="1"><Spec nodes=""><Sockets/></Spec></Tree>
      <Skills activeSkillSet="1"><SkillSet id="1">
        <Skill enabled="true" mainActiveSkill="1">
          <Gem nameSpec="Default Attack" skillId="MeleePlayer" level="1" enabled="true"/>
        </Skill>
        <Skill enabled="true" mainActiveSkill="1">
          <Gem nameSpec="Flammability" skillId="FlammabilityPlayer" level="10" enabled="true"/>
          <Gem nameSpec="Missing" skillId="SupportMissingPlayer" level="1" enabled="true"/>
        </Skill>
      </SkillSet></Skills>
      <Items activeItemSet="1"><ItemSet id="1"/></Items>
    </PathOfBuilding2>"#;
    let imp_b = import_build_code(&encode_pob_xml(xml_sec_sup), Some(&pack), Some(&dec)).unwrap();
    let rep_b = Session::open_with_pack(imp_b.build, Arc::clone(&pack))
        .unwrap()
        .eval(&[MetricId::CombinedDps]);
    assert!(!rep_b.complete);
    assert!(
        rep_b
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.reason == "unknown_linked_support" && u.stat_id == "SupportMissingPlayer")
    );

    // (c) Equipped slot referencing missing itemId="999" -> missing_item_ref.
    let xml_missing_item = r#"<PathOfBuilding2>
      <Build level="50" className="Warrior" mainSocketGroup="1"/>
      <Tree activeSpec="1"><Spec nodes=""><Sockets/></Spec></Tree>
      <Skills activeSkillSet="1"><SkillSet id="1">
        <Skill enabled="true" mainActiveSkill="1">
          <Gem nameSpec="Default Attack" skillId="MeleePlayer" level="1" enabled="true"/>
        </Skill>
      </SkillSet></Skills>
      <Items activeItemSet="1">
        <ItemSet id="1"><Slot name="Ring 1" itemId="999"/></ItemSet>
      </Items>
    </PathOfBuilding2>"#;
    let imp_c =
        import_build_code(&encode_pob_xml(xml_missing_item), Some(&pack), Some(&dec)).unwrap();
    let rep_c = Session::open_with_pack(imp_c.build, Arc::clone(&pack))
        .unwrap()
        .eval(&[MetricId::MaxLife]);
    assert!(!rep_c.complete);
    assert!(
        rep_c
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.reason == "missing_item_ref" && u.stat_id == "item_id:999")
    );

    // (d) Decoder-less / packless import of item mods -> missing_clipboard_decoder.
    let imp_d = import_build_code(&encode_pob_xml(xml), None, None).unwrap();
    assert!(
        imp_d
            .build
            .import_unsupported
            .iter()
            .any(|u| u.reason == "missing_clipboard_decoder"),
        "expected missing_clipboard_decoder, got {:?}",
        imp_d.build.import_unsupported
    );
    let rep_d = Session::open(imp_d.build)
        .unwrap()
        .eval(&[MetricId::MaxLife]);
    assert!(!rep_d.complete);

    // Codex 373c3d0a #4: Unknown equipped base item (`Imaginary Crossbow`) and unknown `Allocates`
    //                    fail closed (and never inherit synthetic default weapons); real MAGIC flasks resolve cleanly.
    let xml_bad_base = r#"<PathOfBuilding2>
      <Build level="50" className="Warrior" mainSocketGroup="1"/>
      <Tree activeSpec="1"><Spec nodes=""><Sockets/></Spec></Tree>
      <Skills activeSkillSet="1"><SkillSet id="1">
        <Skill enabled="true" mainActiveSkill="1">
          <Gem nameSpec="Default Attack" skillId="MeleePlayer" level="1" enabled="true"/>
        </Skill>
      </SkillSet></Skills>
      <Items activeItemSet="1">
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
      </Items>
    </PathOfBuilding2>"#;
    let imp_e = import_build_code(&encode_pob_xml(xml_bad_base), Some(&pack), Some(&dec)).unwrap();
    assert!(imp_e.build.weapons.is_empty());
    assert!(
        imp_e
            .build
            .equipped_bases
            .iter()
            .any(|(s, id)| *s == pobr_core::SlotKind::Flask && id.contains("Life")),
        "MAGIC flask base must resolve cleanly: {:?}",
        imp_e.build.equipped_bases
    );
    let rep_e = Session::open_with_pack(imp_e.build, Arc::clone(&pack))
        .unwrap()
        .eval(&[MetricId::CombinedDps]);
    assert!(!rep_e.complete);
    approx(rep_e.metrics[&MetricId::CombinedDps], 0.0, 1e-9);
    assert!(
        rep_e
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.reason == "unknown_base_item" && u.stat_id == "Imaginary Crossbow")
    );
    assert!(
        rep_e
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.reason == "unknown_anoint_notable" && u.stat_id == "MissingNotable")
    );

    // Codex 15200e9c #4: Build Code imports persistent buffs (ElementalConfluxPlayer -> fail closed
    //                    with unmodeled_buff_stat) AND preserves buff quality (Transience Q20 > Q0 CDR).
    let xml_conflux = r#"<PathOfBuilding2>
      <Build level="50" className="Witch" mainSocketGroup="1"/>
      <Tree activeSpec="1"><Spec nodes=""><Sockets/></Spec></Tree>
      <Skills activeSkillSet="1"><SkillSet id="1">
        <Skill enabled="true" mainActiveSkill="1">
          <Gem nameSpec="Lightning Bolt" skillId="LightningBoltPlayer" level="20" enabled="true"/>
        </Skill>
        <Skill enabled="true" mainActiveSkill="1">
          <Gem nameSpec="Elemental Conflux" skillId="ElementalConfluxPlayer" level="20" enabled="true"/>
        </Skill>
      </SkillSet></Skills>
      <Items activeItemSet="1"><ItemSet id="1"/></Items>
    </PathOfBuilding2>"#;
    let imp_cfx = import_build_code(&encode_pob_xml(xml_conflux), Some(&pack), Some(&dec)).unwrap();
    assert!(
        imp_cfx
            .build
            .active_buffs
            .iter()
            .any(|(id, lv)| id == "ElementalConfluxPlayer" && *lv == 20)
    );
    let rep_cfx = Session::open_with_pack(imp_cfx.build, Arc::clone(&pack))
        .unwrap()
        .eval(&[MetricId::CombinedDps]);
    assert!(!rep_cfx.complete);
    assert!(rep_cfx.coverage_gate.unsupported.iter().any(|u| {
        u.reason == "unmodeled_buff_stat"
            && u.stat_id == "skill_elemental_conflux_active_element_damage_+%_final"
    }));

    let import_trans = |q: u16| {
        let x = format!(
            r#"<PathOfBuilding2>
          <Build level="50" className="Witch" mainSocketGroup="1"/>
          <Tree activeSpec="1"><Spec nodes=""><Sockets/></Spec></Tree>
          <Skills activeSkillSet="1"><SkillSet id="1">
            <Skill enabled="true" mainActiveSkill="1">
              <Gem nameSpec="Frost Bomb" skillId="FrostBombPlayer" level="20" enabled="true"/>
            </Skill>
            <Skill enabled="true" mainActiveSkill="1">
              <Gem nameSpec="Temporal Rift" skillId="TransiencePlayer" level="20" quality="{q}" enabled="true"/>
            </Skill>
          </SkillSet></Skills>
          <Items activeItemSet="1"><ItemSet id="1"/></Items>
        </PathOfBuilding2>"#
        );
        let imp = import_build_code(&encode_pob_xml(&x), Some(&pack), Some(&dec)).unwrap();
        if q > 0 {
            assert_eq!(
                imp.build.active_buff_qualities,
                vec![("TransiencePlayer".into(), q)]
            );
        }
        Session::open_with_pack(imp.build, Arc::clone(&pack))
            .unwrap()
            .eval(&[MetricId::CombinedAps])
    };
    let r_tr0 = import_trans(0);
    let r_tr20 = import_trans(20);
    assert!(
        r_tr20.metrics[&MetricId::CombinedAps] > r_tr0.metrics[&MetricId::CombinedAps],
        "imported Transience Q20 must yield faster CDR APS than Q0: q0={}, q20={}",
        r_tr0.metrics[&MetricId::CombinedAps],
        r_tr20.metrics[&MetricId::CombinedAps]
    );

    // Codex 15200e9c #5: Unknown socketed jewel base (`Imaginary Jewel`) & enabled gem missing `skillId`
    //                    (`SupportMissing`) must BOTH fail closed during Build Code import.
    let xml_jewel_and_nosid = r#"<PathOfBuilding2>
      <Build level="50" className="Witch" mainSocketGroup="1"/>
      <Tree activeSpec="1"><Spec nodes="344"><Sockets>
        <Socket nodeId="344" itemId="1"/>
      </Sockets></Spec></Tree>
      <Skills activeSkillSet="1"><SkillSet id="1">
        <Skill enabled="true" mainActiveSkill="1">
          <Gem nameSpec="Lightning Bolt" skillId="LightningBoltPlayer" level="20" enabled="true"/>
          <Gem nameSpec="SupportMissing" enabled="true"/>
        </Skill>
      </SkillSet></Skills>
      <Items activeItemSet="1">
        <Item id="1">
Rarity: NORMAL
Imaginary Jewel
Implicits: 0
        </Item>
        <ItemSet id="1"/>
      </Items>
    </PathOfBuilding2>"#;
    let imp_jn = import_build_code(
        &encode_pob_xml(xml_jewel_and_nosid),
        Some(&pack),
        Some(&dec),
    )
    .unwrap();
    let rep_jn = Session::open_with_pack(imp_jn.build, Arc::clone(&pack))
        .unwrap()
        .eval(&[MetricId::CombinedDps]);
    assert!(!rep_jn.complete);
    assert!(
        rep_jn
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.reason == "unknown_base_item" && u.stat_id == "Imaginary Jewel")
    );
    assert!(
        rep_jn
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.reason == "missing_gem_skill_id" && u.stat_id == "SupportMissing")
    );

    // Codex 616a0603 #3: Persistent minion buffs (`SacrificePlayer`, `GrimFeastPlayer`) must be
    //                    imported into active_buffs and fail closed with unmodeled_buff_stat.
    for buff_id in ["SacrificePlayer", "GrimFeastPlayer"] {
        let x = format!(
            r#"<PathOfBuilding2>
          <Build level="50" className="Witch" mainSocketGroup="1"/>
          <Tree activeSpec="1"><Spec nodes=""><Sockets/></Spec></Tree>
          <Skills activeSkillSet="1"><SkillSet id="1">
            <Skill enabled="true" mainActiveSkill="1">
              <Gem skillId="LightningBoltPlayer" level="20" enabled="true"/>
            </Skill>
            <Skill enabled="true" mainActiveSkill="1">
              <Gem skillId="{buff_id}" level="20" enabled="true"/>
            </Skill>
          </SkillSet></Skills>
          <Items activeItemSet="1"><ItemSet id="1"/></Items>
        </PathOfBuilding2>"#
        );
        let imp = import_build_code(&encode_pob_xml(&x), Some(&pack), Some(&dec)).unwrap();
        assert!(
            imp.build.active_buffs.iter().any(|(id, _)| id == buff_id),
            "{buff_id} must be imported into active_buffs"
        );
        let rep = Session::open_with_pack(imp.build, Arc::clone(&pack))
            .unwrap()
            .eval(&[MetricId::CombinedDps]);
        assert!(!rep.complete, "{buff_id} must fail closed");
        assert!(
            rep.coverage_gate
                .unsupported
                .iter()
                .any(|u| u.reason == "unmodeled_buff_stat")
        );
    }

    // Codex 616a0603 #5: Valid XML whitespace (`\n`, `\t`) inside `<Gem\n ...>` must never skip gems.
    let xml_nl_missing = "<PathOfBuilding2>
      <Build level=\"50\" className=\"Witch\" mainSocketGroup=\"1\"/>
      <Tree activeSpec=\"1\"><Spec nodes=\"\"><Sockets/></Spec></Tree>
      <Skills activeSkillSet=\"1\"><SkillSet id=\"1\">
        <Skill enabled=\"true\" mainActiveSkill=\"1\">
          <Gem skillId=\"LightningBoltPlayer\" level=\"20\" enabled=\"true\"/>
          <Gem\n\tnameSpec=\"SupportMissing\" enabled=\"true\"/>
        </Skill>
      </SkillSet></Skills>
      <Items activeItemSet=\"1\"><ItemSet id=\"1\"/></Items>
    </PathOfBuilding2>";
    let imp_nl1 =
        import_build_code(&encode_pob_xml(xml_nl_missing), Some(&pack), Some(&dec)).unwrap();
    let rep_nl1 = Session::open_with_pack(imp_nl1.build, Arc::clone(&pack))
        .unwrap()
        .eval(&[MetricId::CombinedDps]);
    assert!(!rep_nl1.complete);
    assert!(
        rep_nl1
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.reason == "missing_gem_skill_id" && u.stat_id == "SupportMissing")
    );

    let xml_nl_sup = "<PathOfBuilding2>
      <Build level=\"50\" className=\"Witch\" mainSocketGroup=\"1\"/>
      <Tree activeSpec=\"1\"><Spec nodes=\"\"><Sockets/></Spec></Tree>
      <Skills activeSkillSet=\"1\"><SkillSet id=\"1\">
        <Skill enabled=\"true\" mainActiveSkill=\"1\">
          <Gem skillId=\"LightningBoltPlayer\" level=\"20\" enabled=\"true\"/>
          <Gem\n  skillId=\"SupportAddedChaosDamagePlayer\" level=\"1\"/>
        </Skill>
      </SkillSet></Skills>
      <Items activeItemSet=\"1\"><ItemSet id=\"1\"/></Items>
    </PathOfBuilding2>";
    let imp_nl2 = import_build_code(&encode_pob_xml(xml_nl_sup), Some(&pack), Some(&dec)).unwrap();
    assert_eq!(
        imp_nl2.build.linked_supports,
        vec!["SupportAddedChaosDamagePlayer"]
    );
    let rep_nl2 = Session::open_with_pack(imp_nl2.build, Arc::clone(&pack))
        .unwrap()
        .eval(&[MetricId::CombinedDps]);
    assert!(rep_nl2.complete);
    approx(rep_nl2.metrics[&MetricId::CombinedDps], 462.0, 1e-6);

    // Codex 616a0603 #6: Conflicting duplicate buff groups (Lv20 Q0 + Lv1 Q20) must fail closed
    //                    and NEVER splice Q20 onto Lv20.
    let xml_dup_buff = r#"<PathOfBuilding2>
      <Build level="50" className="Witch" mainSocketGroup="1"/>
      <Tree activeSpec="1"><Spec nodes=""><Sockets/></Spec></Tree>
      <Skills activeSkillSet="1"><SkillSet id="1">
        <Skill enabled="true" mainActiveSkill="1">
          <Gem skillId="ElementalStormPlayer" level="20" enabled="true"/>
        </Skill>
        <Skill enabled="true" mainActiveSkill="1">
          <Gem skillId="TransiencePlayer" level="20" quality="0" enabled="true"/>
        </Skill>
        <Skill enabled="true" mainActiveSkill="1">
          <Gem skillId="TransiencePlayer" level="1" quality="20" enabled="true"/>
        </Skill>
      </SkillSet></Skills>
      <Items activeItemSet="1"><ItemSet id="1"/></Items>
    </PathOfBuilding2>"#;
    let imp_dup =
        import_build_code(&encode_pob_xml(xml_dup_buff), Some(&pack), Some(&dec)).unwrap();
    assert!(imp_dup.build.active_buff_qualities.is_empty());
    let rep_dup = Session::open_with_pack(imp_dup.build, Arc::clone(&pack))
        .unwrap()
        .eval(&[MetricId::CombinedAps]);
    assert!(!rep_dup.complete);
    assert!(
        rep_dup
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.reason == "conflicting_duplicate_buff" && u.stat_id == "TransiencePlayer")
    );
    // Lv20 Q0 = 17% CDR -> 0.388500 APS (NOT spliced Lv20 Q20 = 0.404040).
    approx(rep_dup.metrics[&MetricId::CombinedAps], 1.0 / 2.574, 1e-5);

    // Codex 616a0603 #7: Out-of-range gem levels (`0`, `999`) in Build Code XML must not be clamped.
    for raw_lv in [0u16, 999] {
        let x = format!(
            r#"<PathOfBuilding2>
          <Build level="50" className="Witch" mainSocketGroup="1"/>
          <Tree activeSpec="1"><Spec nodes=""><Sockets/></Spec></Tree>
          <Skills activeSkillSet="1"><SkillSet id="1">
            <Skill enabled="true" mainActiveSkill="1">
              <Gem skillId="VerisiumManifestationPlayer" level="{raw_lv}"
                   skillMinion="Metadata/Monsters/Skeletons/PlayerSummoned/SkeletonArcherPlayerSummoned"
                   skillMinionSkill="1" enabled="true"/>
            </Skill>
          </SkillSet></Skills>
          <Items activeItemSet="1"><ItemSet id="1"/></Items>
        </PathOfBuilding2>"#
        );
        let imp = import_build_code(&encode_pob_xml(&x), Some(&pack), Some(&dec)).unwrap();
        assert_eq!(
            imp.build.skill_level.as_ref().map(|(_, l)| *l),
            Some(raw_lv)
        );
        let rep = Session::open_with_pack(imp.build, Arc::clone(&pack))
            .unwrap()
            .eval(&[MetricId::MinionDps]);
        assert!(!rep.complete, "XML level={raw_lv} must fail closed");
        approx(rep.metrics[&MetricId::MinionDps], 0.0, 1e-9);
        assert!(
            rep.coverage_gate
                .unsupported
                .iter()
                .any(|u| u.reason == "unknown_minion_level_scaling")
        );
    }

    // Codex 616a0603 #8: Wrong equipment sub-slot (`Iron Greaves` in `Helmet`) and non-jewel
    //                    passive socket (`Ruby` in Strength node `7218`) must BOTH fail closed.
    let xml_bad_slots = r#"<PathOfBuilding2>
      <Build level="50" className="Witch" mainSocketGroup="1"/>
      <Tree activeSpec="1"><Spec nodes="7218"><Sockets>
        <Socket nodeId="7218" itemId="2"/>
      </Sockets></Spec></Tree>
      <Skills activeSkillSet="1"><SkillSet id="1">
        <Skill enabled="true" mainActiveSkill="1">
          <Gem skillId="LightningBoltPlayer" level="20" enabled="true"/>
        </Skill>
      </SkillSet></Skills>
      <Items activeItemSet="1">
        <Item id="1">
Rarity: NORMAL
Iron Greaves
Armour: 57
Implicits: 0
        </Item>
        <Item id="2">
Rarity: RARE
Test Jewel
Ruby
Implicits: 0
+20 to maximum Life
        </Item>
        <ItemSet id="1">
          <Slot name="Helmet" itemId="1"/>
        </ItemSet>
      </Items>
    </PathOfBuilding2>"#;
    let imp_bs =
        import_build_code(&encode_pob_xml(xml_bad_slots), Some(&pack), Some(&dec)).unwrap();
    let rep_bs = Session::open_with_pack(imp_bs.build, Arc::clone(&pack))
        .unwrap()
        .eval(&[MetricId::Armour, MetricId::MaxLife]);
    assert!(!rep_bs.complete);
    approx(rep_bs.metrics[&MetricId::Armour], 0.0, 1e-9);
    // Lv50 Witch + node 7218 baseline is 658 (NOT 678 with Ruby!).
    approx(rep_bs.metrics[&MetricId::MaxLife], 658.0, 1e-6);
    assert!(
        rep_bs
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.reason == "slot_mismatch")
    );
    assert!(
        rep_bs
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.reason == "non_jewel_socket_node")
    );

    // Codex f150f322 #4: Valid XML whitespace around `=` (`enabled = "false"`, `level = "999"`).
    let xml_ws_dis = r#"<PathOfBuilding2>
      <Build level="50" className="Witch" mainSocketGroup="1"/>
      <Tree activeSpec="1"><Spec nodes=""><Sockets/></Spec></Tree>
      <Skills activeSkillSet="1"><SkillSet id="1">
        <Skill enabled="true" mainActiveSkill="1">
          <Gem skillId="LightningBoltPlayer" level="20" enabled="true"/>
          <Gem skillId="SupportAddedChaosDamagePlayer" level="1" enabled = "false"/>
        </Skill>
      </SkillSet></Skills>
      <Items activeItemSet="1"><ItemSet id="1"/></Items>
    </PathOfBuilding2>"#;
    let imp_wd = import_build_code(&encode_pob_xml(xml_ws_dis), Some(&pack), Some(&dec)).unwrap();
    assert!(imp_wd.build.linked_supports.is_empty());
    let rep_wd = Session::open_with_pack(imp_wd.build, Arc::clone(&pack))
        .unwrap()
        .eval(&[MetricId::CombinedDps]);
    assert!(rep_wd.complete);
    approx(rep_wd.metrics[&MetricId::CombinedDps], 385.0, 1e-6);

    let xml_ws_lv = r#"<PathOfBuilding2>
      <Build level="50" className="Witch" mainSocketGroup="1"/>
      <Tree activeSpec="1"><Spec nodes=""><Sockets/></Spec></Tree>
      <Skills activeSkillSet="1"><SkillSet id="1">
        <Skill enabled="true" mainActiveSkill="1">
          <Gem skillId="VerisiumManifestationPlayer" level = "999"
               skillMinion="Metadata/Monsters/Skeletons/PlayerSummoned/SkeletonArcherPlayerSummoned"
               skillMinionSkill="1" enabled="true"/>
        </Skill>
      </SkillSet></Skills>
      <Items activeItemSet="1"><ItemSet id="1"/></Items>
    </PathOfBuilding2>"#;
    let imp_wl = import_build_code(&encode_pob_xml(xml_ws_lv), Some(&pack), Some(&dec)).unwrap();
    let rep_wl = Session::open_with_pack(imp_wl.build, Arc::clone(&pack))
        .unwrap()
        .eval(&[MetricId::MinionDps]);
    assert!(!rep_wl.complete);
    approx(rep_wl.metrics[&MetricId::MinionDps], 0.0, 1e-9);

    // Codex f150f322 #5: Overflowing `skillMinionSkill="999"` must fail closed, never fall back to 1.
    let xml_ms999 = r#"<PathOfBuilding2>
      <Build level="50" className="Witch" mainSocketGroup="1"/>
      <Tree activeSpec="1"><Spec nodes=""><Sockets/></Spec></Tree>
      <Skills activeSkillSet="1"><SkillSet id="1">
        <Skill enabled="true" mainActiveSkill="1">
          <Gem skillId="VerisiumManifestationPlayer" level="20"
               skillMinion="Metadata/Monsters/Skeletons/PlayerSummoned/SkeletonArcherPlayerSummoned"
               skillMinionSkill="999" enabled="true"/>
        </Skill>
      </SkillSet></Skills>
      <Items activeItemSet="1"><ItemSet id="1"/></Items>
    </PathOfBuilding2>"#;
    let imp_ms = import_build_code(&encode_pob_xml(xml_ms999), Some(&pack), Some(&dec)).unwrap();
    let rep_ms = Session::open_with_pack(imp_ms.build, Arc::clone(&pack))
        .unwrap()
        .eval(&[MetricId::MinionDps]);
    assert!(!rep_ms.complete);
    approx(rep_ms.metrics[&MetricId::MinionDps], 0.0, 1e-9);
    assert!(
        rep_ms
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.reason == "invalid_minion_skill_index")
    );

    // Codex f150f322 #6: Out-of-range support gem levels (`0`, `999`) must fail closed and contribute 0 DPS.
    for bad_slv in [0u16, 999] {
        let x = format!(
            r#"<PathOfBuilding2>
          <Build level="50" className="Witch" mainSocketGroup="1"/>
          <Tree activeSpec="1"><Spec nodes=""><Sockets/></Spec></Tree>
          <Skills activeSkillSet="1"><SkillSet id="1">
            <Skill enabled="true" mainActiveSkill="1">
              <Gem skillId="LightningBoltPlayer" level="20" enabled="true"/>
              <Gem skillId="SupportAddedChaosDamagePlayer" level="{bad_slv}"/>
            </Skill>
          </SkillSet></Skills>
          <Items activeItemSet="1"><ItemSet id="1"/></Items>
        </PathOfBuilding2>"#
        );
        let imp = import_build_code(&encode_pob_xml(&x), Some(&pack), Some(&dec)).unwrap();
        let rep = Session::open_with_pack(imp.build, Arc::clone(&pack))
            .unwrap()
            .eval(&[MetricId::CombinedDps]);
        assert!(!rep.complete, "support level={bad_slv} must fail closed");
        approx(rep.metrics[&MetricId::CombinedDps], 385.0, 1e-6);
        assert!(
            rep.coverage_gate
                .unsupported
                .iter()
                .any(|u| u.reason == "unknown_support_level")
        );
    }

    // Codex f150f322 #7a/b/c: Gem in `Charm 1`, `<Slot name="Jewel 7218"/>` non-jewel node,
    //                         and duplicate `<Socket nodeId="344"/>` must ALL fail closed.
    let xml_charm_gem = r#"<PathOfBuilding2>
      <Build level="50" className="Witch" mainSocketGroup="1"/>
      <Tree activeSpec="1"><Spec nodes=""><Sockets/></Spec></Tree>
      <Skills activeSkillSet="1"><SkillSet id="1">
        <Skill enabled="true" mainActiveSkill="1">
          <Gem skillId="LightningBoltPlayer" level="20" enabled="true"/>
        </Skill>
      </SkillSet></Skills>
      <Items activeItemSet="1">
        <Item id="1">
Rarity: NORMAL
Charm Bounty
Implicits: 0
+20 to maximum Life
        </Item>
        <ItemSet id="1"><Slot name="Charm 1" itemId="1"/></ItemSet>
      </Items>
    </PathOfBuilding2>"#;
    let imp_cg =
        import_build_code(&encode_pob_xml(xml_charm_gem), Some(&pack), Some(&dec)).unwrap();
    let rep_cg = Session::open_with_pack(imp_cg.build, Arc::clone(&pack))
        .unwrap()
        .eval(&[MetricId::MaxLife]);
    assert!(!rep_cg.complete);
    approx(rep_cg.metrics[&MetricId::MaxLife], 642.0, 1e-6);
    assert!(
        rep_cg
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.reason == "slot_mismatch")
    );

    let xml_slot_jewel = r#"<PathOfBuilding2>
      <Build level="50" className="Witch" mainSocketGroup="1"/>
      <Tree activeSpec="1"><Spec nodes="7218"><Sockets/></Spec></Tree>
      <Skills activeSkillSet="1"><SkillSet id="1">
        <Skill enabled="true" mainActiveSkill="1">
          <Gem skillId="LightningBoltPlayer" level="20" enabled="true"/>
        </Skill>
      </SkillSet></Skills>
      <Items activeItemSet="1">
        <Item id="1">
Rarity: RARE
Test Jewel
Ruby
Implicits: 0
+20 to maximum Life
        </Item>
        <ItemSet id="1"><Slot name="Jewel 7218" itemId="1"/></ItemSet>
      </Items>
    </PathOfBuilding2>"#;
    let imp_sj =
        import_build_code(&encode_pob_xml(xml_slot_jewel), Some(&pack), Some(&dec)).unwrap();
    let rep_sj = Session::open_with_pack(imp_sj.build, Arc::clone(&pack))
        .unwrap()
        .eval(&[MetricId::MaxLife]);
    assert!(!rep_sj.complete);
    approx(rep_sj.metrics[&MetricId::MaxLife], 658.0, 1e-6);
    assert!(
        rep_sj
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.reason == "non_jewel_socket_node")
    );

    let xml_dup_sock = r#"<PathOfBuilding2>
      <Build level="50" className="Witch" mainSocketGroup="1"/>
      <Tree activeSpec="1"><Spec nodes="344"><Sockets>
        <Socket nodeId="344" itemId="1"/>
        <Socket nodeId="344" itemId="2"/>
      </Sockets></Spec></Tree>
      <Skills activeSkillSet="1"><SkillSet id="1">
        <Skill enabled="true" mainActiveSkill="1">
          <Gem skillId="LightningBoltPlayer" level="20" enabled="true"/>
        </Skill>
      </SkillSet></Skills>
      <Items activeItemSet="1">
        <Item id="1">
Rarity: RARE
First Jewel
Ruby
Implicits: 0
+20 to maximum Life
        </Item>
        <Item id="2">
Rarity: RARE
Second Jewel
Ruby
Implicits: 0
+20 to maximum Life
        </Item>
        <ItemSet id="1"/>
      </Items>
    </PathOfBuilding2>"#;
    let imp_ds = import_build_code(&encode_pob_xml(xml_dup_sock), Some(&pack), Some(&dec)).unwrap();
    let rep_ds = Session::open_with_pack(imp_ds.build, Arc::clone(&pack))
        .unwrap()
        .eval(&[MetricId::MaxLife]);
    assert!(!rep_ds.complete);
    approx(rep_ds.metrics[&MetricId::MaxLife], 662.0, 1e-6);
    assert!(
        rep_ds
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.reason == "duplicate_jewel_socket")
    );

    // Codex a77816b8 #5: Quoted `>` inside XML attributes & XML comments must be parsed faithfully.
    let xml_gt_disabled = r#"<PathOfBuilding2>
      <Build level="50" className="Witch" mainSocketGroup="1"/>
      <Tree activeSpec="1"><Spec nodes=""><Sockets/></Spec></Tree>
      <Skills activeSkillSet="1"><SkillSet id="1">
        <Skill enabled="true" mainActiveSkill="1">
          <Gem skillId="LightningBoltPlayer" level="20" enabled="true"/>
          <Gem skillId="SupportAddedChaosDamagePlayer" level="1" nameSpec="a > b" enabled="false"/>
          <!-- <Gem skillId="SupportAddedChaosDamagePlayer" level="1" enabled="true"/> -->
        </Skill>
      </SkillSet></Skills>
      <Items activeItemSet="1"><ItemSet id="1"/></Items>
    </PathOfBuilding2>"#;
    let imp_gt =
        import_build_code(&encode_pob_xml(xml_gt_disabled), Some(&pack), Some(&dec)).unwrap();
    let rep_gt = Session::open_with_pack(imp_gt.build, Arc::clone(&pack))
        .unwrap()
        .eval(&[MetricId::CombinedDps]);
    assert!(rep_gt.complete);
    approx(rep_gt.metrics[&MetricId::CombinedDps], 385.0, 1e-6);

    let xml_gt_lvl999 = r#"<PathOfBuilding2>
      <Build level="50" className="Witch" mainSocketGroup="1"/>
      <Tree activeSpec="1"><Spec nodes=""><Sockets/></Spec></Tree>
      <Skills activeSkillSet="1"><SkillSet id="1">
        <Skill enabled="true" mainActiveSkill="1">
          <Gem skillId="LightningBoltPlayer" level="20" enabled="true"/>
          <Gem skillId="SupportAddedChaosDamagePlayer" nameSpec="a > b" level="999" enabled="true"/>
        </Skill>
      </SkillSet></Skills>
      <Items activeItemSet="1"><ItemSet id="1"/></Items>
    </PathOfBuilding2>"#;
    let imp_gt9 =
        import_build_code(&encode_pob_xml(xml_gt_lvl999), Some(&pack), Some(&dec)).unwrap();
    let rep_gt9 = Session::open_with_pack(imp_gt9.build, Arc::clone(&pack))
        .unwrap()
        .eval(&[MetricId::CombinedDps]);
    assert!(!rep_gt9.complete);
    approx(rep_gt9.metrics[&MetricId::CombinedDps], 385.0, 1e-6);
    assert!(
        rep_gt9
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.reason == "unknown_support_level")
    );

    // Codex a77816b8 #6: Overflowing `statSetIndex` (`256`, `999`) must fail closed, while `"nil"` succeeds.
    for bad_ssi in ["256", "999"] {
        let x = format!(
            r#"<PathOfBuilding2>
          <Build level="50" className="Witch" mainSocketGroup="1"/>
          <Tree activeSpec="1"><Spec nodes=""><Sockets/></Spec></Tree>
          <Skills activeSkillSet="1"><SkillSet id="1">
            <Skill enabled="true" mainActiveSkill="1">
              <Gem skillId="LightningBoltPlayer" level="20" statSetIndex="{bad_ssi}" enabled="true"/>
            </Skill>
          </SkillSet></Skills>
          <Items activeItemSet="1"><ItemSet id="1"/></Items>
        </PathOfBuilding2>"#
        );
        let imp = import_build_code(&encode_pob_xml(&x), Some(&pack), Some(&dec)).unwrap();
        let rep = Session::open_with_pack(imp.build, Arc::clone(&pack))
            .unwrap()
            .eval(&[MetricId::CombinedDps]);
        assert!(!rep.complete, "statSetIndex={bad_ssi} must fail closed");
        approx(rep.metrics[&MetricId::CombinedDps], 0.0, 1e-9);
        assert!(
            rep.coverage_gate
                .unsupported
                .iter()
                .any(|u| u.reason == "invalid_skill_set_index")
        );
    }
    let xml_nil_ssi = r#"<PathOfBuilding2>
      <Build level="50" className="Witch" mainSocketGroup="1"/>
      <Tree activeSpec="1"><Spec nodes=""><Sockets/></Spec></Tree>
      <Skills activeSkillSet="1"><SkillSet id="1">
        <Skill enabled="true" mainActiveSkill="1">
          <Gem skillId="LightningBoltPlayer" level="20" statSetIndex="nil" enabled="true"/>
        </Skill>
      </SkillSet></Skills>
      <Items activeItemSet="1"><ItemSet id="1"/></Items>
    </PathOfBuilding2>"#;
    let imp_nil = import_build_code(&encode_pob_xml(xml_nil_ssi), Some(&pack), Some(&dec)).unwrap();
    let rep_nil = Session::open_with_pack(imp_nil.build, Arc::clone(&pack))
        .unwrap()
        .eval(&[MetricId::CombinedDps]);
    assert!(rep_nil.complete);
    approx(rep_nil.metrics[&MetricId::CombinedDps], 385.0, 1e-6);

    // Codex a77816b8 #7: Same `itemId` referenced across two jewel sockets (Socket+Socket or
    //                    Socket+Slot) must fail closed & count once, while same (node, itemId)
    //                    duplicated across `<Socket>` and `<Slot name="Jewel ...">` succeeds cleanly.
    let mk_jewel_xml = |sockets: &str, slots: &str| {
        format!(
            r#"<PathOfBuilding2>
          <Build level="50" className="Witch" mainSocketGroup="1"/>
          <Tree activeSpec="1"><Spec nodes="344,2491"><Sockets>{sockets}</Sockets></Spec></Tree>
          <Skills activeSkillSet="1"><SkillSet id="1">
            <Skill enabled="true" mainActiveSkill="1">
              <Gem skillId="LightningBoltPlayer" level="20" enabled="true"/>
            </Skill>
          </SkillSet></Skills>
          <Items activeItemSet="1">
            <Item id="1">
Rarity: RARE
Shared Jewel
Ruby
Implicits: 0
+20 to maximum Life
            </Item>
            <ItemSet id="1">{slots}</ItemSet>
          </Items>
        </PathOfBuilding2>"#
        )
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
        let imp = import_build_code(
            &encode_pob_xml(&mk_jewel_xml(socks, slots)),
            Some(&pack),
            Some(&dec),
        )
        .unwrap();
        let rep = Session::open_with_pack(imp.build, Arc::clone(&pack))
            .unwrap()
            .eval(&[MetricId::MaxLife]);
        assert!(!rep.complete);
        approx(rep.metrics[&MetricId::MaxLife], 662.0, 1e-6);
        assert!(
            rep.coverage_gate
                .unsupported
                .iter()
                .any(|u| u.reason == "duplicate_item_ref")
        );
    }
    let imp_same = import_build_code(
        &encode_pob_xml(&mk_jewel_xml(
            r#"<Socket nodeId="344" itemId="1"/>"#,
            r#"<Slot name="Jewel 344" itemId="1"/>"#,
        )),
        Some(&pack),
        Some(&dec),
    )
    .unwrap();
    let rep_same = Session::open_with_pack(imp_same.build, Arc::clone(&pack))
        .unwrap()
        .eval(&[MetricId::MaxLife]);
    assert!(rep_same.complete);
    approx(rep_same.metrics[&MetricId::MaxLife], 662.0, 1e-6);

    // Codex 12e80eee #3: Single-quoted XML attributes with `&apos;` + `>` must decode entities
    //                    ONLY after attribute boundaries are isolated.
    let xml_apos_dis = r#"<PathOfBuilding2>
      <Build level="50" className="Witch" mainSocketGroup="1"/>
      <Tree activeSpec="1"><Spec nodes=""><Sockets/></Spec></Tree>
      <Skills activeSkillSet="1"><SkillSet id="1">
        <Skill enabled="true" mainActiveSkill="1">
          <Gem skillId="LightningBoltPlayer" level="20" enabled="true"/>
          <Gem skillId="SupportAddedChaosDamagePlayer" level="1" nameSpec='Bob&apos;s > gem' enabled='false'/>
        </Skill>
      </SkillSet></Skills>
      <Items activeItemSet="1"><ItemSet id="1"/></Items>
    </PathOfBuilding2>"#;
    let imp_ad = import_build_code(&encode_pob_xml(xml_apos_dis), Some(&pack), Some(&dec)).unwrap();
    let rep_ad = Session::open_with_pack(imp_ad.build, Arc::clone(&pack))
        .unwrap()
        .eval(&[MetricId::CombinedDps]);
    assert!(rep_ad.complete);
    approx(rep_ad.metrics[&MetricId::CombinedDps], 385.0, 1e-6);

    let xml_apos_999 = r#"<PathOfBuilding2>
      <Build level="50" className="Witch" mainSocketGroup="1"/>
      <Tree activeSpec="1"><Spec nodes=""><Sockets/></Spec></Tree>
      <Skills activeSkillSet="1"><SkillSet id="1">
        <Skill enabled="true" mainActiveSkill="1">
          <Gem skillId="LightningBoltPlayer" level="20" enabled="true"/>
          <Gem skillId="SupportAddedChaosDamagePlayer" nameSpec='Bob&apos;s > gem' level='999'/>
        </Skill>
      </SkillSet></Skills>
      <Items activeItemSet="1"><ItemSet id="1"/></Items>
    </PathOfBuilding2>"#;
    let imp_a9 = import_build_code(&encode_pob_xml(xml_apos_999), Some(&pack), Some(&dec)).unwrap();
    let rep_a9 = Session::open_with_pack(imp_a9.build, Arc::clone(&pack))
        .unwrap()
        .eval(&[MetricId::CombinedDps]);
    assert!(!rep_a9.complete);
    approx(rep_a9.metrics[&MetricId::CombinedDps], 385.0, 1e-6);
    assert!(
        rep_a9
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.reason == "unknown_support_level")
    );

    // Codex 12e80eee #4: XML comments & PIs inside `<Item>` text must NOT inject mods, and
    //                    `<![CDATA[...]]>` / `<?...?>` inside `<Skill>` must NOT inject `<Gem>`.
    let xml_comment_cdata = r#"<PathOfBuilding2>
      <Build level="50" className="Witch" mainSocketGroup="1"/>
      <Tree activeSpec="1"><Spec nodes="344"><Sockets>
        <Socket nodeId="344" itemId="1"/>
      </Sockets></Spec></Tree>
      <Skills activeSkillSet="1"><SkillSet id="1">
        <Skill enabled="true" mainActiveSkill="1">
          <Gem skillId="LightningBoltPlayer" level="20" enabled="true"/>
          <![CDATA[other > <Gem skillId="SupportAddedChaosDamagePlayer" level="1"/>]]>
          <?pi <Gem skillId="SupportAddedChaosDamagePlayer" level="1"/> ?>
        </Skill>
      </SkillSet></Skills>
      <Items activeItemSet="1">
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
      </Items>
    </PathOfBuilding2>"#;
    let imp_cc =
        import_build_code(&encode_pob_xml(xml_comment_cdata), Some(&pack), Some(&dec)).unwrap();
    let rep_cc = Session::open_with_pack(imp_cc.build, Arc::clone(&pack))
        .unwrap()
        .eval(&[MetricId::CombinedDps, MetricId::MaxLife]);
    assert!(rep_cc.complete);
    approx(rep_cc.metrics[&MetricId::CombinedDps], 385.0, 1e-6);
    approx(rep_cc.metrics[&MetricId::MaxLife], 662.0, 1e-6);

    // Codex 9b569320 #2: Valid XML whitespace in closing tags (`</Skill >`, `</Skill\n>`) must not
    //                    leak gems from a following disabled `<Skill>` group.
    for close_tag in ["</Skill >", "</Skill\n>"] {
        let xml_close_ws = format!(
            r#"<PathOfBuilding2>
      <Build level="50" className="Witch" mainSocketGroup="1"/>
      <Skills>
        <Skill>
          <Gem skillId="LightningBoltPlayer" level="20"/>
        {close_tag}
        <Skill enabled="false">
          <Gem skillId="SupportAddedChaosDamagePlayer"/>
        </Skill>
      </Skills>
      <Items activeItemSet="1"><ItemSet id="1"/></Items>
    </PathOfBuilding2>"#
        );
        let imp =
            import_build_code(&encode_pob_xml(&xml_close_ws), Some(&pack), Some(&dec)).unwrap();
        let rep = Session::open_with_pack(imp.build, Arc::clone(&pack))
            .unwrap()
            .eval(&[MetricId::CombinedDps]);
        assert!(rep.complete);
        approx(rep.metrics[&MetricId::CombinedDps], 385.0, 1e-6);
    }

    // Codex 9b569320 #3: Self-closing `<Item id="1"/>` must NOT steal `<Item id="2">` content.
    let xml_self_close_item = r#"<PathOfBuilding2>
      <Build level="50" className="Witch" mainSocketGroup="1"/>
      <Tree activeSpec="1"><Spec nodes="344"><Sockets>
        <Socket nodeId="344" itemId="1"/>
      </Sockets></Spec></Tree>
      <Skills><Skill><Gem skillId="LightningBoltPlayer" level="20"/></Skill></Skills>
      <Items activeItemSet="1">
        <Item id="1"/>
        <Item id="2">Rarity: RARE
Jewel
Ruby
Implicits: 0
+20 to maximum Life
        </Item>
        <ItemSet id="1"/>
      </Items>
    </PathOfBuilding2>"#;
    let imp_sc = import_build_code(
        &encode_pob_xml(xml_self_close_item),
        Some(&pack),
        Some(&dec),
    )
    .unwrap();
    let rep_sc = Session::open_with_pack(imp_sc.build, Arc::clone(&pack))
        .unwrap()
        .eval(&[MetricId::MaxLife]);
    assert!(!rep_sc.complete);
    approx(rep_sc.metrics[&MetricId::MaxLife], 642.0, 1e-6);
    assert!(
        rep_sc
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.reason == "missing_item_ref")
    );

    // Codex 9b569320 #4: Unclosed XML comments, CDATA, and PIs inside `<Skill>` must return Err.
    for unclosed in [
        r#"<!--<Gem skillId="SupportAddedChaosDamagePlayer"/>"#,
        r#"<![CDATA[<Gem skillId="SupportAddedChaosDamagePlayer"/>"#,
        r#"<?pi <Gem skillId="SupportAddedChaosDamagePlayer"/>"#,
    ] {
        let xml_bad = format!(
            r#"<PathOfBuilding2>
      <Build level="50" className="Witch" mainSocketGroup="1"/>
      <Skills><Skill><Gem skillId="LightningBoltPlayer" level="20"/>{unclosed}</Skill></Skills>
      <Items activeItemSet="1"><ItemSet id="1"/></Items>
    </PathOfBuilding2>"#
        );
        assert!(
            import_build_code(&encode_pob_xml(&xml_bad), Some(&pack), Some(&dec)).is_err(),
            "expected Err for unclosed XML construct: {unclosed}"
        );
    }

    // Codex 9b569320 #5: Active `ItemSet` `weaponSet` must follow `activeItemSet`, not XML order.
    for sets in [
        r#"<ItemSet id="1" weaponSet="1"/><ItemSet id="2" weaponSet="2"/>"#,
        r#"<ItemSet id="2" weaponSet="2"/><ItemSet id="1" weaponSet="1"/>"#,
    ] {
        let xml_ws = format!(
            r#"<PathOfBuilding2>
      <Build level="50" className="Witch" mainSocketGroup="1"/>
      <Skills>
        <Skill enabled="true"><Gem skillId="LightningBoltPlayer" level="20"/></Skill>
        <Skill enabled="true" set1="false" set2="true">
          <Gem skillId="ElementalWeaknessPlayer" level="20"/>
        </Skill>
      </Skills>
      <Items activeItemSet="2">{sets}</Items>
    </PathOfBuilding2>"#
        );
        let imp = import_build_code(&encode_pob_xml(&xml_ws), Some(&pack), Some(&dec)).unwrap();
        let rep = Session::open_with_pack(imp.build, Arc::clone(&pack))
            .unwrap()
            .eval(&[MetricId::CombinedDps]);
        assert!(rep.complete);
        approx(rep.metrics[&MetricId::CombinedDps], 612.15, 1e-6);
    }

    // Codex 9b569320 #6: Duplicate `<Item id="...">` (including entity-decoded `&#49;` == `1`)
    //                    must fail closed (`duplicate_item_id`) and apply neither item in either order.
    for pair in [
        (r#"id="1""#, "+20", r#"id="&#49;""#, "+40"),
        (r#"id="&#49;""#, "+40", r#"id="1""#, "+20"),
    ] {
        let xml_dup_id = format!(
            r#"<PathOfBuilding2>
      <Build level="50" className="Witch" mainSocketGroup="1"/>
      <Tree activeSpec="1"><Spec nodes="344"><Sockets>
        <Socket nodeId="344" itemId="1"/>
      </Sockets></Spec></Tree>
      <Skills><Skill><Gem skillId="LightningBoltPlayer" level="20"/></Skill></Skills>
      <Items activeItemSet="1">
        <Item {0}>Rarity: RARE
Jewel A
Ruby
Implicits: 0
{1} to maximum Life</Item>
        <Item {2}>Rarity: RARE
Jewel B
Ruby
Implicits: 0
{3} to maximum Life</Item>
        <ItemSet id="1"/>
      </Items>
    </PathOfBuilding2>"#,
            pair.0, pair.1, pair.2, pair.3
        );
        let imp = import_build_code(&encode_pob_xml(&xml_dup_id), Some(&pack), Some(&dec)).unwrap();
        let rep = Session::open_with_pack(imp.build, Arc::clone(&pack))
            .unwrap()
            .eval(&[MetricId::MaxLife]);
        assert!(!rep.complete);
        approx(rep.metrics[&MetricId::MaxLife], 642.0, 1e-6);
        assert!(
            rep.coverage_gate
                .unsupported
                .iter()
                .any(|u| u.reason == "duplicate_item_id")
        );
    }

    // Codex 9b569320 #8: Long leading-zero decimal/hex numeric entities must decode properly, and
    //                    invalid entities (`&bogus;`, `&#0;`) must return Err.
    for dis in ["&#000000000000102;alse", "&#x0000000000066;alse"] {
        let xml_ent = format!(
            r#"<PathOfBuilding2>
      <Build level="50" className="Witch" mainSocketGroup="1"/>
      <Skills><Skill>
        <Gem skillId="LightningBoltPlayer" level="20"/>
        <Gem skillId="SupportAddedChaosDamagePlayer" enabled="{dis}"/>
      </Skill></Skills>
      <Items activeItemSet="1"><ItemSet id="1"/></Items>
    </PathOfBuilding2>"#
        );
        let imp = import_build_code(&encode_pob_xml(&xml_ent), Some(&pack), Some(&dec)).unwrap();
        let rep = Session::open_with_pack(imp.build, Arc::clone(&pack))
            .unwrap()
            .eval(&[MetricId::CombinedDps]);
        assert!(rep.complete);
        approx(rep.metrics[&MetricId::CombinedDps], 385.0, 1e-6);
    }
    for bad_ent in ["&bogus;", "&#0;"] {
        let xml_bad_ent = format!(
            r#"<PathOfBuilding2>
      <Build level="50" className="Witch" mainSocketGroup="1"/>
      <Skills><Skill><Gem skillId="LightningBoltPlayer" nameSpec="{bad_ent}"/></Skill></Skills>
      <Items activeItemSet="1"><ItemSet id="1"/></Items>
    </PathOfBuilding2>"#
        );
        assert!(import_build_code(&encode_pob_xml(&xml_bad_ent), Some(&pack), Some(&dec)).is_err());
    }

    // Codex f64ddece #2: Multiple `<AttributeOverride>` siblings must all participate in conflict detection.
    for ovs in [
        r#"<AttributeOverride strNodes="168"/><AttributeOverride intNodes="168"/>"#,
        r#"<AttributeOverride intNodes="168"/><AttributeOverride strNodes="168"/>"#,
    ] {
        let xml_mo = format!(
            r#"<PathOfBuilding2>
      <Build level="50" className="Witch" mainSocketGroup="1"/>
      <Tree activeSpec="1"><Spec nodes="168"><Overrides>{ovs}</Overrides></Spec></Tree>
      <Skills><Skill><Gem skillId="LightningBoltPlayer" level="20"/></Skill></Skills>
      <Items activeItemSet="1"><ItemSet id="1"/></Items>
    </PathOfBuilding2>"#
        );
        let imp = import_build_code(&encode_pob_xml(&xml_mo), Some(&pack), Some(&dec)).unwrap();
        let rep = Session::open_with_pack(imp.build, Arc::clone(&pack))
            .unwrap()
            .eval(&[MetricId::MaxLife, MetricId::MaxMana]);
        assert!(!rep.complete);
        approx(rep.metrics[&MetricId::MaxLife], 642.0, 1e-6);
        approx(rep.metrics[&MetricId::MaxMana], 264.0, 1e-6);
        assert!(
            rep.coverage_gate
                .unsupported
                .iter()
                .any(|u| u.reason == "conflicting_attribute_override")
        );
    }

    // Codex f64ddece #3: Missing or duplicate active set / spec selectors must return Err.
    for bad_sel in [
        r#"<Items activeItemSet="9"><ItemSet id="1"/><ItemSet id="2"/></Items>"#,
        r#"<Items activeItemSet="1"><ItemSet id="1"/><ItemSet id="1"/></Items>"#,
        r#"<Skills activeSkillSet="9"><SkillSet id="1"/><SkillSet id="2"/></Skills><Items activeItemSet="1"><ItemSet id="1"/></Items>"#,
        r#"<Config activeConfigSet="9"><ConfigSet id="1"/></Config><Items activeItemSet="1"><ItemSet id="1"/></Items>"#,
        r#"<Tree activeSpec="9"><Spec nodes="7218"/><Spec nodes="6287"/></Tree><Items activeItemSet="1"><ItemSet id="1"/></Items>"#,
        r#"<Tree><Spec nodes="7218"/><Spec nodes="6287"/></Tree><Items activeItemSet="1"><ItemSet id="1"/></Items>"#,
    ] {
        let xml_sel = format!(
            r#"<PathOfBuilding2>
      <Build level="50" className="Witch" mainSocketGroup="1"/>
      {bad_sel}
    </PathOfBuilding2>"#
        );
        assert!(
            import_build_code(&encode_pob_xml(&xml_sel), Some(&pack), Some(&dec)).is_err(),
            "expected Err for bad selector: {bad_sel}"
        );
    }

    // Codex f64ddece #4: Main `<Skill set1="false" set2="false" set3="false">` must NOT execute.
    let xml_all_sets_off = r#"<PathOfBuilding2>
      <Build level="50" className="Witch" mainSocketGroup="1"/>
      <Skills>
        <Skill set1="false" set2="false" set3="false">
          <Gem skillId="LightningBoltPlayer" level="20"/>
          <Gem skillId="SupportAddedChaosDamagePlayer"/>
        </Skill>
        <Skill>
          <Gem skillId="LightningBoltPlayer" level="20"/>
        </Skill>
      </Skills>
      <Items activeItemSet="1"><ItemSet id="1"/></Items>
    </PathOfBuilding2>"#;
    let imp_off =
        import_build_code(&encode_pob_xml(xml_all_sets_off), Some(&pack), Some(&dec)).unwrap();
    let rep_off = Session::open_with_pack(imp_off.build, Arc::clone(&pack))
        .unwrap()
        .eval(&[MetricId::CombinedDps]);
    assert!(rep_off.complete);
    approx(rep_off.metrics[&MetricId::CombinedDps], 385.0, 1e-6);

    // Codex f64ddece #5: XML attribute whitespace normalization (`\t`/`\n`), pure `\r` item EOL,
    //                    order-independent duplicate `<Slot name>`, and unknown `<Slot name>`.
    for (slot_attr, cr) in [("Ring\t1", false), ("Ring\n1", false), ("Ring 1", true)] {
        let item_body = if cr {
            "Rarity: RARE\rTest Ring\rIron Ring\rImplicits: 0\r+20 to maximum Life"
        } else {
            "Rarity: RARE\nTest Ring\nIron Ring\nImplicits: 0\n+20 to maximum Life"
        };
        let xml_ws = format!(
            "<PathOfBuilding2><Build level=\"50\" className=\"Witch\" mainSocketGroup=\"1\"/>\
             <Skills><Skill><Gem skillId=\"LightningBoltPlayer\" level=\"20\"/></Skill></Skills>\
             <Items activeItemSet=\"1\"><Item id=\"1\">{item_body}</Item>\
             <ItemSet id=\"1\"><Slot name=\"{slot_attr}\" itemId=\"1\"/></ItemSet></Items></PathOfBuilding2>"
        );
        let imp = import_build_code(&encode_pob_xml(&xml_ws), Some(&pack), Some(&dec)).unwrap();
        let rep = Session::open_with_pack(imp.build, Arc::clone(&pack))
            .unwrap()
            .eval(&[MetricId::MaxLife]);
        assert!(
            rep.complete,
            "slot={slot_attr:?} cr={cr} unsup={:?}",
            rep.coverage_gate.unsupported
        );
        approx(rep.metrics[&MetricId::MaxLife], 662.0, 1e-6);
    }
    for pair in [
        r#"<Slot name="Ring 1" itemId="1"/><Slot name="Ring	1" itemId="2"/>"#,
        r#"<Slot name="Ring	1" itemId="2"/><Slot name="Ring 1" itemId="1"/>"#,
    ] {
        let xml_dup_slot = format!(
            r#"<PathOfBuilding2>
      <Build level="50" className="Witch" mainSocketGroup="1"/>
      <Skills><Skill><Gem skillId="LightningBoltPlayer" level="20"/></Skill></Skills>
      <Items activeItemSet="1">
        <Item id="1">Rarity: RARE
Ring A
Iron Ring
Implicits: 0
+20 to maximum Life</Item>
        <Item id="2">Rarity: RARE
Ring B
Iron Ring
Implicits: 0
+40 to maximum Life</Item>
        <ItemSet id="1">{pair}</ItemSet>
      </Items>
    </PathOfBuilding2>"#
        );
        let imp =
            import_build_code(&encode_pob_xml(&xml_dup_slot), Some(&pack), Some(&dec)).unwrap();
        let rep = Session::open_with_pack(imp.build, Arc::clone(&pack))
            .unwrap()
            .eval(&[MetricId::MaxLife]);
        assert!(!rep.complete);
        approx(rep.metrics[&MetricId::MaxLife], 642.0, 1e-6);
        assert!(
            rep.coverage_gate
                .unsupported
                .iter()
                .any(|u| u.reason == "duplicate_equip_slot")
        );
    }
    let xml_unk_slot = r#"<PathOfBuilding2>
      <Build level="50" className="Witch" mainSocketGroup="1"/>
      <Skills><Skill><Gem skillId="LightningBoltPlayer" level="20"/></Skill></Skills>
      <Items activeItemSet="1">
        <Item id="1">Rarity: RARE
Ring A
Iron Ring
Implicits: 0
+20 to maximum Life</Item>
        <ItemSet id="1"><Slot name="Imaginary Slot" itemId="1"/></ItemSet>
      </Items>
    </PathOfBuilding2>"#;
    let imp_us = import_build_code(&encode_pob_xml(xml_unk_slot), Some(&pack), Some(&dec)).unwrap();
    assert!(
        imp_us
            .build
            .import_unsupported
            .iter()
            .any(|u| u.reason == "unknown_equip_slot")
    );

    // Codex f64ddece #6: Strict XML 1.0 edge cases (illegal comments, `]]>`, control chars,
    //                    invalid PI targets, misplaced/empty XMLDecl) & valid Unicode tags (`<测试/>`).
    for bad_xml in [
        " <?xml version=\"1.0\"?><PathOfBuilding2><Build level=\"50\"/></PathOfBuilding2>",
        "<?xml?><PathOfBuilding2><Build level=\"50\"/></PathOfBuilding2>",
        "<?xml version=\"1.0\"?><?xml version=\"1.0\"?><PathOfBuilding2><Build level=\"50\"/></PathOfBuilding2>",
        "<PathOfBuilding2><!--a---><Build level=\"50\"/></PathOfBuilding2>",
        "<PathOfBuilding2><Build level=\"50\"/><Notes>a]]>b</Notes></PathOfBuilding2>",
        "<PathOfBuilding2><Build level=\"50\"/><Notes>\u{0001}</Notes></PathOfBuilding2>",
        "<PathOfBuilding2><Build level=\"50\"/><Notes>\u{FFFE}</Notes></PathOfBuilding2>",
        "<PathOfBuilding2><??><Build level=\"50\"/></PathOfBuilding2>",
        "<PathOfBuilding2><?1?><Build level=\"50\"/></PathOfBuilding2>",
    ] {
        assert!(
            import_build_code(&encode_pob_xml(bad_xml), Some(&pack), Some(&dec)).is_err(),
            "expected Err for invalid XML 1.0: {bad_xml:?}"
        );
    }
    let xml_unicode = "<PathOfBuilding2><Build level=\"50\" className=\"Witch\"/><Notes><测试/></Notes>\
        <Skills><Skill><Gem skillId=\"LightningBoltPlayer\" level=\"20\"/></Skill></Skills>\
        <Items activeItemSet=\"1\"><ItemSet id=\"1\"/></Items></PathOfBuilding2>";
    let imp_uni = import_build_code(&encode_pob_xml(xml_unicode), Some(&pack), Some(&dec)).unwrap();
    let rep_uni = Session::open_with_pack(imp_uni.build, Arc::clone(&pack))
        .unwrap()
        .eval(&[MetricId::CombinedDps]);
    assert!(rep_uni.complete);
    approx(rep_uni.metrics[&MetricId::CombinedDps], 385.0, 1e-6);

    // Codex f64ddece #7 (XML attrs): Invalid gem `quality`, `corruptLevel`, `enabled`, and `0` indices fail closed.
    for (gem_attrs, expected_reason) in [
        (
            r#"skillId="LightningBoltPlayer" level="20" quality="abc""#,
            "invalid_gem_quality",
        ),
        (
            r#"skillId="LightningBoltPlayer" level="20" quality="-1""#,
            "invalid_gem_quality",
        ),
        (
            r#"skillId="LightningBoltPlayer" level="20" quality="65536""#,
            "invalid_gem_quality",
        ),
        (
            r#"skillId="LightningBoltPlayer" level="20" corruptLevel="abc""#,
            "invalid_gem_corrupt_level",
        ),
        (
            r#"skillId="SupportAddedChaosDamagePlayer" level="1" enabled="bogus""#,
            "invalid_gem_enabled",
        ),
    ] {
        let extra = if expected_reason == "invalid_gem_enabled" {
            r#"<Gem skillId="LightningBoltPlayer" level="20"/>"#
        } else {
            ""
        };
        let xml_ga = format!(
            r#"<PathOfBuilding2>
      <Build level="50" className="Witch" mainSocketGroup="1"/>
      <Skills><Skill>{extra}<Gem {gem_attrs}/></Skill></Skills>
      <Items activeItemSet="1"><ItemSet id="1"/></Items>
    </PathOfBuilding2>"#
        );
        let imp = import_build_code(&encode_pob_xml(&xml_ga), Some(&pack), Some(&dec)).unwrap();
        let rep = Session::open_with_pack(imp.build, Arc::clone(&pack))
            .unwrap()
            .eval(&[MetricId::CombinedDps]);
        assert!(!rep.complete, "expected incomplete for {gem_attrs}");
        assert!(
            rep.coverage_gate
                .unsupported
                .iter()
                .any(|u| u.reason == expected_reason),
            "expected {expected_reason}, got {:?}",
            rep.coverage_gate.unsupported
        );
        if expected_reason == "invalid_gem_enabled" {
            approx(rep.metrics[&MetricId::CombinedDps], 385.0, 1e-6);
        }
    }
    let xml_zero_idx = r#"<PathOfBuilding2>
      <Build level="50" className="Witch" mainSocketGroup="0"/>
      <Skills><Skill mainActiveSkill="0"><Gem skillId="LightningBoltPlayer" level="20"/></Skill></Skills>
      <Items activeItemSet="1"><ItemSet id="1"/></Items>
    </PathOfBuilding2>"#;
    let imp_zi = import_build_code(&encode_pob_xml(xml_zero_idx), Some(&pack), Some(&dec)).unwrap();
    assert!(
        imp_zi
            .build
            .import_unsupported
            .iter()
            .any(|u| u.reason == "invalid_main_socket_group")
            && imp_zi
                .build
                .import_unsupported
                .iter()
                .any(|u| u.reason == "invalid_main_active_skill")
    );

    // Codex 0f0597eb #1: Omitted active selector with multiple sets & explicit selector on empty set must Err.
    for bad_sel in [
        r#"<PathOfBuilding2><Build level="50" className="Witch"/>
          <Skills><SkillSet id="1"><Skill><Gem skillId="LightningBoltPlayer" level="20"/></Skill></SkillSet>
                  <SkillSet id="2"><Skill><Gem skillId="LightningBoltPlayer" level="20"/></Skill></SkillSet></Skills>
          <Items activeItemSet="1"><ItemSet id="1"/></Items></PathOfBuilding2>"#,
        r#"<PathOfBuilding2><Build level="50" className="Witch"/>
          <Skills><Skill><Gem skillId="LightningBoltPlayer" level="20"/></Skill></Skills>
          <Config><ConfigSet id="1"/><ConfigSet id="2"/></Config>
          <Items activeItemSet="1"><ItemSet id="1"/></Items></PathOfBuilding2>"#,
        r#"<PathOfBuilding2><Build level="50" className="Witch"/>
          <Skills><Skill><Gem skillId="LightningBoltPlayer" level="20"/></Skill></Skills>
          <Items><ItemSet id="1"/><ItemSet id="2"/></Items></PathOfBuilding2>"#,
        r#"<PathOfBuilding2><Build level="50" className="Witch"/><Items activeItemSet="9"/></PathOfBuilding2>"#,
        r#"<PathOfBuilding2><Build level="50" className="Witch"/><Skills activeSkillSet="9"/></PathOfBuilding2>"#,
        r#"<PathOfBuilding2><Build level="50" className="Witch"/><Config activeConfigSet="9"/></PathOfBuilding2>"#,
    ] {
        assert!(
            import_build_code(&encode_pob_xml(bad_sel), Some(&pack), Some(&dec)).is_err(),
            "expected Err for ambiguous/empty selector: {bad_sel}"
        );
    }

    // Codex 0f0597eb #2: Weapon set 3 uses `Weapon 1/2 Set 3`, empty set 2 never falls back to set 1,
    //                    and duplicate inactive weapon slots do NOT false-positive.
    let mk_ws_xml = |ws: &str, slots: &str| {
        format!(
            r#"<PathOfBuilding2>
      <Build level="50" className="Witch" mainSocketGroup="1"/>
      <Skills><Skill><Gem skillId="LightningBoltPlayer" level="20"/></Skill></Skills>
      <Items activeItemSet="1">
        <Item id="1">Rarity: RARE
Sword A
Golden Blade
Implicits: 0
+20 to maximum Life</Item>
        <Item id="2">Rarity: RARE
Sword B
Golden Blade
Implicits: 0
+40 to maximum Life</Item>
        <ItemSet id="1" weaponSet="{ws}">{slots}</ItemSet>
      </Items>
    </PathOfBuilding2>"#
        )
    };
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
        let imp = import_build_code(
            &encode_pob_xml(&mk_ws_xml(ws, slots)),
            Some(&pack),
            Some(&dec),
        )
        .unwrap();
        let rep = Session::open_with_pack(imp.build, Arc::clone(&pack))
            .unwrap()
            .eval(&[MetricId::MaxLife]);
        assert!(
            rep.complete,
            "ws={ws} slots={slots} unsup={:?}",
            rep.coverage_gate.unsupported
        );
        approx(rep.metrics[&MetricId::MaxLife], exp_life, 1e-6);
    }

    // Codex 0f0597eb #4: Positive out-of-bounds `mainSocketGroup="9"` and `mainActiveSkill="9"` fail closed.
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
        let imp = import_build_code(&encode_pob_xml(xml), Some(&pack), Some(&dec)).unwrap();
        let rep = Session::open_with_pack(imp.build, Arc::clone(&pack))
            .unwrap()
            .eval(&[MetricId::CombinedDps]);
        assert!(!rep.complete);
        approx(rep.metrics[&MetricId::CombinedDps], 0.0, 1e-9);
        assert!(
            rep.coverage_gate
                .unsupported
                .iter()
                .any(|u| u.reason == reason),
            "expected {reason}, got {:?}",
            rep.coverage_gate.unsupported
        );
    }

    // Codex 0f0597eb #5: Invalid Flask slot names (`FlaskFoo`, `Flask 999`) & unnamed `<Slot itemId="1"/>` fail closed.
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
        let xml = format!(
            r#"<PathOfBuilding2><Build level="50" className="Witch"/>
          <Skills><Skill><Gem skillId="LightningBoltPlayer" level="20"/></Skill></Skills>
          <Items activeItemSet="1">
            <Item id="1">Rarity: RARE
Test Flask
Lesser Life Flask
Implicits: 0
+20 to maximum Life</Item>
            <ItemSet id="1">{slot_tag}</ItemSet>
          </Items></PathOfBuilding2>"#
        );
        let imp = import_build_code(&encode_pob_xml(&xml), Some(&pack), Some(&dec)).unwrap();
        let rep = Session::open_with_pack(imp.build, Arc::clone(&pack))
            .unwrap()
            .eval(&[MetricId::MaxLife]);
        assert!(!rep.complete);
        approx(rep.metrics[&MetricId::MaxLife], 642.0, 1e-6);
        assert!(
            rep.coverage_gate
                .unsupported
                .iter()
                .any(|u| u.reason == reason)
        );
    }

    // Codex 0f0597eb #6: Duplicate or invalid `<Config>` `<Input>` fails closed order-independently.
    for (cfg_body, reason) in [
        (
            r#"<Input name="enemyLightningResist" number="10"/><Input name="enemyLightningResist" number="50"/>"#,
            "duplicate_config_input",
        ),
        (
            r#"<Input name="enemyLightningResist" number="50"/><Input name="enemyLightningResist" number="10"/>"#,
            "duplicate_config_input",
        ),
        (
            r#"<Input name="enemyLightningResist" number="bogus"/>"#,
            "invalid_config_input",
        ),
        (
            r#"<Input name="enemyLightningResist" number="NaN"/>"#,
            "invalid_config_input",
        ),
    ] {
        let xml = format!(
            r#"<PathOfBuilding2><Build level="50" className="Witch"/>
          <Skills><Skill><Gem skillId="LightningBoltPlayer" level="20"/></Skill></Skills>
          <Config>{cfg_body}</Config>
          <Items activeItemSet="1"><ItemSet id="1"/></Items></PathOfBuilding2>"#
        );
        let imp = import_build_code(&encode_pob_xml(&xml), Some(&pack), Some(&dec)).unwrap();
        let rep = Session::open_with_pack(imp.build, Arc::clone(&pack))
            .unwrap()
            .eval(&[MetricId::CombinedDps]);
        assert!(!rep.complete);
        approx(rep.metrics[&MetricId::CombinedDps], 385.0, 1e-6);
        assert!(
            rep.coverage_gate
                .unsupported
                .iter()
                .any(|u| u.reason == reason)
        );
    }

    // Codex 0f0597eb #8: Strict XML 1.0 NameStartChar/NameChar and UTF-8 encoding validation.
    for bad_xml in [
        "<PathOfBuilding2><Build level=\"50\"/><Notes><ª/></Notes></PathOfBuilding2>",
        "<PathOfBuilding2><Build level=\"50\"/><Notes><µ/></Notes></PathOfBuilding2>",
        "<PathOfBuilding2><Build level=\"50\"/><Notes><a²/></Notes></PathOfBuilding2>",
        "<?xml version=\"1.0\" encoding=\"UTF-16\"?><PathOfBuilding2><Build level=\"50\"/></PathOfBuilding2>",
        "<?xml version=\"1.0\" encoding=\"badEncoding\"?><PathOfBuilding2><Build level=\"50\"/></PathOfBuilding2>",
    ] {
        assert!(
            import_build_code(&encode_pob_xml(bad_xml), Some(&pack), Some(&dec)).is_err(),
            "expected Err for invalid XML 1.0 name/encoding: {bad_xml}"
        );
    }
    for ok_xml in [
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><PathOfBuilding2><Build level=\"50\" className=\"Witch\"/><Notes><a·b/><A\u{0301}/></Notes><Skills><Skill><Gem skillId=\"LightningBoltPlayer\" level=\"20\"/></Skill></Skills><Items activeItemSet=\"1\"><ItemSet id=\"1\"/></Items></PathOfBuilding2>",
        "<?xml version=\"1.0\" encoding=\"utf-8\"?><PathOfBuilding2><Build level=\"50\" className=\"Witch\"/><Skills><Skill><Gem skillId=\"LightningBoltPlayer\" level=\"20\"/></Skill></Skills><Items activeItemSet=\"1\"><ItemSet id=\"1\"/></Items></PathOfBuilding2>",
    ] {
        let imp = import_build_code(&encode_pob_xml(ok_xml), Some(&pack), Some(&dec)).unwrap();
        let rep = Session::open_with_pack(imp.build, Arc::clone(&pack))
            .unwrap()
            .eval(&[MetricId::CombinedDps]);
        assert!(rep.complete);
        approx(rep.metrics[&MetricId::CombinedDps], 385.0, 1e-6);
    }

    // Active buff supports: persistent player buffs (Vitality II), Curse Effect (+25%), & Chaos Mastery (+1 Lv).
    let mut b_base = BuildSpec {
        level: 50,
        skill_level: Some(("LightningBoltPlayer".into(), 20)),
        active_buffs: vec![("ElementalWeaknessPlayer".into(), 18)],
        scenario: pobr_core::ScenarioInput {
            enemy_level: Some(82),
            ..Default::default()
        },
        ..Default::default()
    };
    b_base.scenario.enemy_resists = [0.0, 50.0, 50.0, 50.0, 0.0];
    let mut b_sup = b_base.clone();
    b_sup.active_buff_supports = vec![
        (
            "ElementalWeaknessPlayer".into(),
            "SupportVitalityPlayerTwo".into(),
        ),
        (
            "ElementalWeaknessPlayer".into(),
            "SupportCurseEffectPlayer".into(),
        ),
    ];
    let r_base = Session::open_with_pack(b_base, Arc::clone(&pack))
        .unwrap()
        .eval(&[MetricId::CombinedDps, MetricId::LifeRegen]);
    let r_sup = Session::open_with_pack(b_sup, Arc::clone(&pack))
        .unwrap()
        .eval(&[MetricId::CombinedDps, MetricId::LifeRegen]);
    assert!(
        r_sup.metrics[&MetricId::CombinedDps] > r_base.metrics[&MetricId::CombinedDps],
        "Heightened Curse on active_buff_supports must increase DPS: base={}, sup={}",
        r_base.metrics[&MetricId::CombinedDps],
        r_sup.metrics[&MetricId::CombinedDps]
    );
    assert!(
        r_sup.metrics[&MetricId::LifeRegen] > r_base.metrics[&MetricId::LifeRegen],
        "Vitality II on active_buff_supports must increase life regen: base={}, sup={}",
        r_base.metrics[&MetricId::LifeRegen],
        r_sup.metrics[&MetricId::LifeRegen]
    );

    // Codex Wave-2 P1 #1: Unknown damage qualifiers (`body_armour_grants_thorns_damage_+%`, `hazard_damage_+%`)
    // MUST NOT fall through to global player damage.
    for pid in [20195_u32, 11015] {
        let rep = Session::open_with_pack(
            BuildSpec {
                allocated_passives: vec![pid],
                ..Default::default()
            },
            Arc::clone(&pack),
        )
        .unwrap()
        .eval(&[MetricId::CombinedDps]);
        approx(rep.metrics[&MetricId::CombinedDps], 225.0, 1e-6);
        assert!(!rep.complete, "passive {pid} must fail closed");
    }

    // Codex Wave-2 P1 #2: Unfulfilled conditions (`_vs_blinded_enemies`, `_if_10_red/green/blue_supports_socketed`)
    // MUST NOT bind to ConditionKey::Always.
    let r_blind_off = Session::open_with_pack(
        BuildSpec {
            allocated_passives: vec![4467],
            ..Default::default()
        },
        Arc::clone(&pack),
    )
    .unwrap()
    .eval(&[MetricId::CombinedDps]);
    approx(r_blind_off.metrics[&MetricId::CombinedDps], 225.0, 1e-6);
    assert!(r_blind_off.complete);
    let mut b_blind_on = BuildSpec {
        allocated_passives: vec![4467],
        ..Default::default()
    };
    b_blind_on
        .scenario
        .conditions
        .insert(pobr_core::ConditionKey::EnemyBlinded);
    let r_blind_on = Session::open_with_pack(b_blind_on, Arc::clone(&pack))
        .unwrap()
        .eval(&[MetricId::CombinedDps]);
    approx(r_blind_on.metrics[&MetricId::CombinedDps], 258.75, 1e-6);
    assert!(r_blind_on.complete);

    let r_gem_off = Session::open_with_pack(
        BuildSpec {
            allocated_passives: vec![32976],
            ..Default::default()
        },
        Arc::clone(&pack),
    )
    .unwrap()
    .eval(&[
        MetricId::MaxLife,
        MetricId::MaxMana,
        MetricId::MovementSpeed,
    ]);
    approx(r_gem_off.metrics[&MetricId::MaxLife], 1000.0, 1e-6);
    approx(r_gem_off.metrics[&MetricId::MaxMana], 300.0, 1e-6);
    approx(r_gem_off.metrics[&MetricId::MovementSpeed], 100.0, 1e-6);
    assert!(r_gem_off.complete);
    let mut b_gem_on = BuildSpec {
        allocated_passives: vec![32976],
        ..Default::default()
    };
    b_gem_on
        .scenario
        .vars
        .insert(pobr_core::ScenarioVar::RedSupportsSocketed, 10.0);
    let r_gem_on = Session::open_with_pack(b_gem_on, Arc::clone(&pack))
        .unwrap()
        .eval(&[
            MetricId::MaxLife,
            MetricId::MaxMana,
            MetricId::MovementSpeed,
        ]);
    approx(r_gem_on.metrics[&MetricId::MaxLife], 1050.0, 1e-6);
    approx(r_gem_on.metrics[&MetricId::MaxMana], 300.0, 1e-6);
    approx(r_gem_on.metrics[&MetricId::MovementSpeed], 100.0, 1e-6);

    // Codex Wave-2 P1 #3: Still-unmodeled passive 21453 must fail closed; newly modeled 5663
    // (`MaxEnduranceCharges`: 3 -> 4) & 59596 (`EsOnBlock`: 0 -> >0) execute on dedicated metrics.
    let rep_21453 = Session::open_with_pack(
        BuildSpec {
            allocated_passives: vec![21453],
            ..Default::default()
        },
        Arc::clone(&pack),
    )
    .unwrap()
    .eval(&[MetricId::CombinedDps]);
    assert!(
        !rep_21453.complete,
        "unmodeled passive 21453 must stay incomplete"
    );
    let rep_5663 = Session::open_with_pack(
        BuildSpec {
            allocated_passives: vec![5663],
            ..Default::default()
        },
        Arc::clone(&pack),
    )
    .unwrap()
    .eval(&[MetricId::CombinedDps, MetricId::MaxEnduranceCharges]);
    assert!(rep_5663.complete);
    approx(rep_5663.metrics[&MetricId::CombinedDps], 225.0, 1e-6);
    approx(rep_5663.metrics[&MetricId::MaxEnduranceCharges], 4.0, 1e-6);
    let rep_59596 = Session::open_with_pack(
        BuildSpec {
            allocated_passives: vec![59596],
            ..Default::default()
        },
        Arc::clone(&pack),
    )
    .unwrap()
    .eval(&[MetricId::CombinedDps, MetricId::EsOnBlock]);
    assert!(rep_59596.complete);
    approx(rep_59596.metrics[&MetricId::CombinedDps], 225.0, 1e-6);
    assert!(rep_59596.metrics[&MetricId::EsOnBlock] > 0.0);

    // Wave 3 Batch 2: CharmActive gating, EnemyLowestElemRes, LifeFlaskRecoversEs, and crafted
    // `{suffix}X% increased Effect of Prefixes` jewel scaling + `Exceptional Ornate Plate` base.
    let b_charm = BuildSpec {
        base_armour: 1000.0,
        packets: vec![pobr_core::SourcePacket {
            instance_id: pobr_core::SourceInstanceId("w3_charm".into()),
            domain: pobr_core::SourceDomain::Passive,
            slots: vec![
                pobr_core::StatSlot {
                    stat_id: "charm_defend_with_double_armour_during_effect".into(),
                    value: 1.0,
                    is_local: false,
                },
                pobr_core::StatSlot {
                    stat_id: "charm_gain_onslaught_during_effect".into(),
                    value: 1.0,
                    is_local: false,
                },
                pobr_core::StatSlot {
                    stat_id: "life_recovery_from_flasks_also_recovers_energy_shield".into(),
                    value: 1.0,
                    is_local: false,
                },
            ],
            provenance: Default::default(),
        }],
        ..Default::default()
    };
    let r_ch_off = Session::open(b_charm.clone()).unwrap().eval(&[
        MetricId::Armour,
        MetricId::MovementSpeed,
        MetricId::FlaskEsRecoveryMult,
    ]);
    assert!(r_ch_off.complete);
    approx(r_ch_off.metrics[&MetricId::Armour], 1000.0, 1e-6);
    approx(r_ch_off.metrics[&MetricId::MovementSpeed], 100.0, 1e-6);
    approx(
        r_ch_off.metrics[&MetricId::FlaskEsRecoveryMult],
        100.0,
        1e-6,
    );
    let mut b_charm_on = b_charm;
    b_charm_on
        .scenario
        .conditions
        .insert(pobr_core::ConditionKey::CharmActive);
    let r_ch_on = Session::open(b_charm_on)
        .unwrap()
        .eval(&[MetricId::Armour, MetricId::MovementSpeed]);
    assert!(r_ch_on.complete);
    approx(r_ch_on.metrics[&MetricId::Armour], 2000.0, 1e-6);
    approx(r_ch_on.metrics[&MetricId::MovementSpeed], 110.0, 1e-6);

    let xml_pfx = r#"<PathOfBuilding2>
      <Build level="50" className="Witch" mainSocketGroup="1"/>
      <Tree activeSpec="1"><Spec nodes="344"><Sockets>
        <Socket nodeId="344" itemId="1"/>
      </Sockets></Spec></Tree>
      <Skills activeSkillSet="1"><SkillSet id="1">
        <Skill enabled="true" mainActiveSkill="1">
          <Gem skillId="LightningBoltPlayer" level="20" enabled="true"/>
        </Skill>
      </SkillSet></Skills>
      <Items activeItemSet="1">
        <Item id="1">
Rarity: RARE
Test Jewel
Ruby
Implicits: 0
{tags:resource,life}{prefix}+20 to maximum Life
{suffix}{crafted}50% increased Effect of Prefixes
        </Item>
        <Item id="2">
Rarity: NORMAL
Exceptional Ornate Plate
Armour: 500
Implicits: 0
        </Item>
        <ItemSet id="1">
          <Slot name="Body Armour" itemId="2"/>
        </ItemSet>
      </Items>
    </PathOfBuilding2>"#;
    let imp_pfx = import_build_code(&encode_pob_xml(xml_pfx), Some(&pack), Some(&dec)).unwrap();
    let rep_pfx = Session::open_with_pack(imp_pfx.build, Arc::clone(&pack))
        .unwrap()
        .eval(&[MetricId::MaxLife, MetricId::Armour]);
    assert!(
        rep_pfx.complete,
        "crafted prefix-effect jewel + Exceptional Ornate Plate must be complete: {:?}",
        rep_pfx.coverage_gate.unsupported
    );
    // Base Lv50 Witch Life is 642; +20 * 1.5 = +30 -> 672!
    approx(rep_pfx.metrics[&MetricId::MaxLife], 672.0, 1e-6);
    approx(rep_pfx.metrics[&MetricId::Armour], 500.0, 1e-6);

    // Codex Wave-2 P1 #4: `remnant_effect_+%` & `parried_magnitude_+%` MUST NOT pollute Rage,
    // and instead scale their own dedicated metrics (`RemnantEffectMult`, `ParryDebuffMult`).
    for (pid, metric) in [
        (21121_u32, MetricId::RemnantEffectMult),
        (20414_u32, MetricId::ParryDebuffMult),
    ] {
        let mut b = BuildSpec {
            allocated_passives: vec![pid],
            ..Default::default()
        };
        b.scenario.vars.insert(pobr_core::ScenarioVar::Rage, 30.0);
        let rep = Session::open_with_pack(b, Arc::clone(&pack))
            .unwrap()
            .eval(&[MetricId::CombinedDps, metric]);
        approx(rep.metrics[&MetricId::CombinedDps], 292.5, 1e-6);
        assert!(
            rep.metrics[&metric] > 100.0,
            "passive {pid} must scale its dedicated metric {metric:?}: got {}",
            rep.metrics[&metric]
        );
        assert!(rep.complete);
    }

    // Codex Wave-2 P1 #5: Squire equipment packets MUST NOT add Life to non-Squire minions.
    let mut b_sq_conflict = BuildSpec {
        has_squire: true,
        active_minion: Some((
            "Metadata/Monsters/Skeletons/PlayerSummoned/SkeletonArcherPlayerSummoned".into(),
            20,
            1,
        )),
        ..Default::default()
    };
    let r_sk_base = Session::open_with_pack(b_sq_conflict.clone(), Arc::clone(&pack))
        .unwrap()
        .eval(&[MetricId::MinionMaxLife]);
    b_sq_conflict.packets.push(pobr_core::SourcePacket {
        instance_id: pobr_core::SourceInstanceId("import_squire_3_0".into()),
        domain: pobr_core::SourceDomain::Item {
            slot: pobr_core::SlotKind::Armour,
            is_local_section: false,
        },
        slots: vec![pobr_core::StatSlot {
            stat_id: "base_maximum_life".into(),
            value: 100.0,
            is_local: false,
        }],
        provenance: pobr_core::Provenance::default(),
    });
    let r_sk_with_sq = Session::open_with_pack(b_sq_conflict, Arc::clone(&pack))
        .unwrap()
        .eval(&[MetricId::MinionMaxLife]);
    approx(
        r_sk_with_sq.metrics[&MetricId::MinionMaxLife],
        r_sk_base.metrics[&MetricId::MinionMaxLife],
        1e-6,
    );
    assert!(!r_sk_with_sq.complete);

    // A native link preview cannot claim missing group reservation inputs or arbitrary stats.
    for (gem, reason) in [
        ("LightningBoltPlayer", "non_support_linked_skill"),
        ("SupportAtzirisCommunionPlayer", "unmodeled_buff_support"),
        ("SupportAddedChaosDamagePlayer", "unmodeled_buff_support"),
    ] {
        let session = Session::open_with_pack(
            BuildSpec {
                active_buffs: vec![("HeraldOfIcePlayer".into(), 20)],
                ..Default::default()
            },
            Arc::clone(&pack),
        )
        .unwrap();
        let report = session.eval_patched(
            &[BuildPatch::LinkSupport {
                id: gem.into(),
                buffs: vec!["HeraldOfIcePlayer".into()],
            }],
            &[MetricId::MaxLife],
        );
        assert!(!report.complete);
        assert!(
            report
                .coverage_gate
                .unsupported
                .iter()
                .any(|u| u.reason == reason && u.instance_id.0.ends_with(gem)),
            "{gem}"
        );
        assert!(session.build().active_buff_supports.is_empty());
    }

    // Codex Wave-2 P1 #6: Orphan `active_buff_supports` MUST NOT emit Vitality II life regen.
    let r_orphan_bs = Session::open_with_pack(
        BuildSpec {
            active_buff_supports: vec![(
                "HeraldOfAshPlayer".into(),
                "SupportVitalityPlayerTwo".into(),
            )],
            ..Default::default()
        },
        Arc::clone(&pack),
    )
    .unwrap()
    .eval(&[MetricId::LifeRegen]);
    approx(r_orphan_bs.metrics[&MetricId::LifeRegen], 0.0, 1e-6);
    assert!(!r_orphan_bs.complete);
    assert!(
        r_orphan_bs
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.reason == "orphan_buff_support")
    );
}

#[test]
fn export_reimports_active_stage_and_evaluates_equivalently() {
    use pobr_core::{
        BuildDocument, BuildMeta, ConditionKey, ScenarioVar, decode_build_code, export_build_code,
    };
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
    <Input name="multiplierRage" number="12"/></Config></PathOfBuilding2>"#;
    let original = encode_pob_xml(xml);
    let imported = import_build_code(&original, Some(&pack), Some(&dec)).unwrap();
    let mut build = imported.build;
    let direct = export_build_code(
        BuildDocument {
            build: build.clone(),
            meta: imported.meta.unwrap(),
        },
        &pack,
        None,
        &dec,
    )
    .unwrap();
    let reimported = import_build_code(&direct, Some(&pack), Some(&dec)).unwrap();
    let direct_meta = reimported.meta.unwrap();
    assert_eq!(direct_meta.active_weapon_set, 2);
    assert_eq!(direct_meta.slot_item_ids.len(), 3);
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
    let code = export_build_code(
        BuildDocument {
            build: build.clone(),
            meta,
        },
        &pack,
        None,
        &dec,
    )
    .unwrap();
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
    let metrics = [
        MetricId::MaxLife,
        MetricId::MaxMana,
        MetricId::CombinedDps,
        MetricId::FireRes,
    ];
    let eval = |b| {
        Session::open_with_pack(b, Arc::clone(&pack))
            .unwrap()
            .eval(&metrics)
            .metrics
    };
    let expected = eval(build);
    assert!(expected[&MetricId::CombinedDps] > 0.0);
    assert_eq!(eval(copy), expected);
}

#[test]
fn wave4_stat_set_index_child_support_granted_skill_and_fake_hit_poison() {
    let Some((pack, dec)) = load_pack() else {
        return;
    };

    // 1. `<Gem statSetIndex="nil"><StatSetIndex grantedEffect="PoisonBurstArrowPlayer" index="2"/></Gem>`
    //    selects set_index=1 (fake-attack-hit poison): MainHandAvgHit == 0, PoisonDps > 0, no unmapped `poison_duration_+%`.
    let xml_pba = r#"<PathOfBuilding2>
      <Build level="90" className="Ranger" mainSocketGroup="1"/>
      <Tree activeSpec="1"><Spec nodes=""><Sockets/></Spec></Tree>
      <Skills activeSkillSet="1"><SkillSet id="1">
        <Skill enabled="true" mainActiveSkill="1">
          <Gem skillId="PoisonBurstArrowPlayer" level="20" quality="20" enabled="true" statSetIndex="nil">
            <StatSetIndex grantedEffect="PoisonBurstArrowPlayer" index="2"/>
          </Gem>
        </Skill>
      </SkillSet></Skills>
      <Items activeItemSet="1">
        <Item id="1">
Rarity: NORMAL
Obliterator Bow
Implicits: 0
        </Item>
        <ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet>
      </Items>
    </PathOfBuilding2>"#;
    let imp_pba = import_build_code(&encode_pob_xml(xml_pba), Some(&pack), Some(&dec)).unwrap();
    assert_eq!(
        imp_pba.build.skill_level,
        Some(("PoisonBurstArrowPlayer".into(), 20))
    );
    assert_eq!(imp_pba.build.skill_set_index, 1);
    let rep_pba = Session::open_with_pack(imp_pba.build, Arc::clone(&pack))
        .unwrap()
        .eval(&[
            MetricId::MainHandAvgHit,
            MetricId::PoisonDps,
            MetricId::CombinedDps,
        ]);
    approx(rep_pba.metrics[&MetricId::MainHandAvgHit], 0.0, 1e-9);
    // Obliterator Bow avg 70 * 2.74 (Set 0 lv20 bm) * 1.05 (5% crit) * 0.20 (poison) * 1.1 (dex/acc) -> ~44.31
    assert!(
        rep_pba.metrics[&MetricId::PoisonDps] > 40.0,
        "PoisonBurstArrow Set 2 must deal poison DPS via Set 0 base_multiplier, got {}",
        rep_pba.metrics[&MetricId::PoisonDps]
    );
    approx(
        rep_pba.metrics[&MetricId::CombinedDps],
        rep_pba.metrics[&MetricId::PoisonDps],
        1e-6,
    );
    assert!(
        !rep_pba
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.stat_id == "poison_duration_+%")
    );

    // 2. `mainActiveSkill="2"` on Despair + SupportDoedresUndoingPlayer selects ChaosFrogExplosionPlayer
    //    with fixed trigger cadence 2 zones / 250ms = 8.0/s, while keeping Despair as active curse debuff.
    let xml_doedre = r#"<PathOfBuilding2>
      <Build level="90" className="Witch" mainSocketGroup="1"/>
      <Tree activeSpec="1"><Spec nodes=""><Sockets/></Spec></Tree>
      <Skills activeSkillSet="1"><SkillSet id="1">
        <Skill enabled="true" mainActiveSkill="2">
          <Gem skillId="DespairPlayer" level="20" quality="20" enabled="true"/>
          <Gem skillId="SupportDoedresUndoingPlayer" level="1" enabled="true"/>
        </Skill>
      </SkillSet></Skills>
      <Items activeItemSet="1"><ItemSet id="1"/></Items>
    </PathOfBuilding2>"#;
    let imp_d = import_build_code(&encode_pob_xml(xml_doedre), Some(&pack), Some(&dec)).unwrap();
    assert_eq!(
        imp_d.build.skill_level,
        Some(("ChaosFrogExplosionPlayer".into(), 20))
    );
    assert!(
        imp_d
            .build
            .active_buffs
            .iter()
            .any(|(id, _)| id == "DespairPlayer")
    );
    let rep_d = Session::open_with_pack(imp_d.build, Arc::clone(&pack))
        .unwrap()
        .eval(&[
            MetricId::CombinedAps,
            MetricId::MainHandAvgHit,
            MetricId::CombinedDps,
        ]);
    approx(rep_d.metrics[&MetricId::CombinedAps], 8.0, 1e-6);
    assert!(rep_d.metrics[&MetricId::MainHandAvgHit] > 200.0);
    approx(
        rep_d.metrics[&MetricId::CombinedDps],
        rep_d.metrics[&MetricId::MainHandAvgHit] * 8.0,
        1e-6,
    );

    for (support, expected) in [
        (
            "SupportManaFlarePlayer",
            Some("TriggeredManaFlareAttackPlayer"),
        ),
        ("SupportDoedresUndoingPlayer", None),
    ] {
        let xml = xml_doedre
            .replace("SupportDoedresUndoingPlayer", support)
            .replace("mainActiveSkill=\"2\"", "mainActiveSkill=\"3\"");
        let imported = import_build_code(&encode_pob_xml(&xml), Some(&pack), Some(&dec)).unwrap();
        assert_eq!(
            imported
                .build
                .skill_level
                .as_ref()
                .map(|(id, _)| id.as_str()),
            expected
        );
        assert_eq!(
            imported
                .build
                .import_unsupported
                .iter()
                .any(|u| u.reason == "invalid_main_active_skill"),
            expected.is_none()
        );
    }
    let xml = xml_doedre.replace("SupportDoedresUndoingPlayer", "SupportExecutePlayerThree");
    let invalid = import_build_code(&encode_pob_xml(&xml), Some(&pack), Some(&dec)).unwrap();
    assert!(invalid.build.skill_level.is_none());
    assert!(
        invalid
            .build
            .import_unsupported
            .iter()
            .any(|u| u.reason == "invalid_main_active_skill")
    );

    // 3. `mainActiveSkill="3"` inside a MetaSpellslinger group selects the 3rd gem (`ArcPlayer`).
    let xml_meta = r#"<PathOfBuilding2>
      <Build level="90" className="Sorceress" mainSocketGroup="1"/>
      <Tree activeSpec="1"><Spec nodes=""><Sockets/></Spec></Tree>
      <Skills activeSkillSet="1"><SkillSet id="1">
        <Skill enabled="true" mainActiveSkill="3">
          <Gem skillId="MetaSpellslingerPlayer" level="1" enabled="true"/>
          <Gem skillId="FrostBombPlayer" level="20" enabled="true"/>
          <Gem skillId="ArcPlayer" level="20" enabled="true"/>
        </Skill>
      </SkillSet></Skills>
      <Items activeItemSet="1"><ItemSet id="1"/></Items>
    </PathOfBuilding2>"#;
    let imp_m = import_build_code(&encode_pob_xml(xml_meta), Some(&pack), Some(&dec)).unwrap();
    assert_eq!(imp_m.build.skill_level, Some(("ArcPlayer".into(), 20)));
    let xml = xml_meta.replace(r#"mainActiveSkill="3""#, r#"mainActiveSkill="1""#);
    let fallback = import_build_code(&encode_pob_xml(&xml), Some(&pack), Some(&dec)).unwrap();
    assert_eq!(
        fallback.build.skill_level,
        Some(("FrostBombPlayer".into(), 20))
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
    let xml = r#"<PathOfBuilding2>
      <Build level="90" className="Ranger" mainSocketGroup="1"/>
      <Tree activeSpec="1"><Spec nodes="32763,52216,32683,19955">
        <Sockets>
          <Socket nodeId="32763" itemId="5"/>
          <Socket nodeId="52216" itemId="6"/>
        </Sockets>
      </Spec></Tree>
      <Skills activeSkillSet="1"><SkillSet id="1">
        <Skill enabled="true" mainActiveSkill="1">
          <Gem skillId="IceShotPlayer" level="20" quality="20" enabled="true"/>
          <Gem skillId="SupportExecutePlayerThree" level="1" enabled="true"/>
        </Skill>
        <Skill enabled="true" mainActiveSkill="1">
          <Gem skillId="HeraldOfIcePlayer" level="20" enabled="true"/>
          <Gem skillId="SupportAtzirisCommunionPlayer" level="1" enabled="true"/>
        </Skill>
        <Skill enabled="true" mainActiveSkill="1">
          <Gem skillId="HeraldOfThunderPlayer" level="20" enabled="true"/>
          <Gem skillId="SupportAtzirisCommunionPlayer" level="1" enabled="true"/>
        </Skill>
        <Skill enabled="true" mainActiveSkill="1">
          <Gem skillId="GhostDancePlayer" level="20" enabled="true"/>
          <Gem skillId="SupportAtzirisCommunionPlayer" level="1" enabled="true"/>
        </Skill>
        <Skill enabled="true" mainActiveSkill="1">
          <Gem skillId="WindDancerPlayer" level="20" enabled="true"/>
          <Gem skillId="SupportAtzirisCommunionPlayer" level="1" enabled="true"/>
        </Skill>
        <Skill enabled="true" mainActiveSkill="1">
          <Gem skillId="IntoTheBreachPlayer" level="20" enabled="true"/>
        </Skill>
      </SkillSet></Skills>
      <Items activeItemSet="1">
        <Item id="1">
Rarity: RARE
Test Bow
Warmonger Bow
Quality: 20
Implicits: 0
Adds 100 to 100 Physical Damage
        </Item>
        <Item id="2">
Rarity: RARE
Test Ring
Ruby Ring
Implicits: 0
+100 to maximum Life
        </Item>
        <Item id="3">
Rarity: UNIQUE
Kalandra's Touch
Ring
Implicits: 0
Reflects opposite Ring
        </Item>
        <Item id="4">
Rarity: UNIQUE
Ingenuity
Utility Belt
Implicits: 0
25% increased bonuses gained from left Equipped Ring
50% increased bonuses gained from right Equipped Ring
        </Item>
        <Item id="5">
Rarity: UNIQUE
Against the Darkness
Time-Lost Diamond
Radius: Small
Implicits: 0
Notable Passive Skills in Radius also grant Gain 4% of Damage as Extra Fire Damage
        </Item>
        <Item id="6">
Rarity: UNIQUE
From Nothing
Diamond
Implicits: 0
Passives in Radius of Chaos Inoculation can be Allocated
without being connected to your tree
        </Item>
        <Item id="7">
Rarity: RARE
Red Gem
Ruby
Implicits: 0
+10 to maximum Life
        </Item>
        <Item id="8">
Rarity: RARE
Green Gem
Emerald
Implicits: 0
+10 to maximum Life
        </Item>
        <Item id="9">
Rarity: RARE
Blue Gem
Sapphire
Implicits: 0
+10 to maximum Life
        </Item>
        <Item id="10">
Rarity: MAGIC
Abundant Ultimate Life Flask
Implicits: 0
        </Item>
        <ItemSet id="1">
          <Slot name="Weapon 1" itemId="1"/>
          <Slot name="Ring 1" itemId="2"/>
          <Slot name="Ring 2" itemId="3"/>
          <Slot name="Belt" itemId="4"/>
          <Slot name="Flask 1" itemId="10" active="true"/>
          <Slot name="Body Armour Jewel Socket 1" itemId="7"/>
          <Slot name="Body Armour Jewel Socket 2" itemId="8"/>
          <Slot name="Body Armour Jewel Socket 3" itemId="9"/>
        </ItemSet>
      </Items>
    </PathOfBuilding2>"#;
    let imp = import_build_code(&encode_pob_xml(xml), Some(&pack), Some(&dec)).unwrap();
    // From Nothing must produce zero unmatched_item_line; Against the Darkness is parsed into radius_jewel_grants.
    assert!(
        !imp.build
            .import_unsupported
            .iter()
            .any(|u| u.reason == "unmatched_item_line"),
        "unexpected unmatched_item_line: {:?}",
        imp.build.import_unsupported
    );
    assert_eq!(imp.build.radius_jewel_grants.len(), 1);
    assert!(
        imp.build
            .scenario
            .conditions
            .contains(&ConditionKey::DuringFlask)
    );
    assert!(
        imp.build
            .scenario
            .conditions
            .contains(&ConditionKey::UsedLifeFlaskRecently)
    );
    assert!(
        imp.build
            .scenario
            .conditions
            .contains(&ConditionKey::HasRubyEmerald)
    );
    assert!(
        imp.build
            .scenario
            .conditions
            .contains(&ConditionKey::HasEmeraldSapphire)
    );
    assert!(
        imp.build
            .scenario
            .conditions
            .contains(&ConditionKey::HasRubySapphire)
    );
    // Ingenuity scaled Ring 1 (+100 -> +125) and mirrored Ring 2 (+100 -> +150) = +275 total life from rings.
    let ring_life: f64 = imp
        .build
        .packets
        .iter()
        .filter(|p| p.instance_id.0.starts_with("import_item_2_"))
        .flat_map(|p| &p.slots)
        .filter(|s| s.stat_id == "base_maximum_life")
        .map(|s| s.value)
        .sum();
    approx(ring_life, 275.0, 1e-6);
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
    let metric = MetricId::MaxLife;
    let both = session.eval(&[metric]);
    assert!(
        !both
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.stat_id == "local_ring_duplicate_other_ring")
    );
    let without = |id: &SourceInstanceId| {
        session.eval_patched(
            &[BuildPatch::RemovePacket {
                instance_id: id.clone(),
            }],
            &[metric],
        )
    };
    let no_mirror = without(marker);
    let no_source = without(src);
    assert!(
        no_source
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.stat_id == "local_ring_duplicate_other_ring")
    );
    approx(
        both.metrics[&metric] - no_mirror.metrics[&metric],
        150.0,
        1e-6,
    );
    approx(
        both.metrics[&metric] - no_source.metrics[&metric],
        275.0,
        1e-6,
    );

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
        let eval_hit = |b| {
            Session::open_with_pack(b, Arc::clone(&pack))
                .unwrap()
                .eval(&[MetricId::MainHandAvgHit])
                .metrics[&MetricId::MainHandAvgHit]
        };
        let session = Session::open_with_pack(imp.build.clone(), Arc::clone(&pack)).unwrap();
        let batch = session
            .eval_batch(
                &[vec![BuildPatch::RemoveJewel { graph_id: 32763 }]],
                &[MetricId::MainHandAvgHit],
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
            let report = Session::open_with_pack(build, Arc::new(partial))
                .unwrap()
                .eval(&[MetricId::MainHandAvgHit]);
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
        approx(batch.metric(0, 0), hit_no_atd, 1e-6);
        // Execute III gives +30% more on Low Life -> hit_full / hit_no_ll == 1.30.
        approx(hit_full / hit_no_ll, 1.30, 1e-3);
        // Endless Blizzard (19955) is within Small radius (840) of socket 32763 -> Against the Darkness boosts hit.
        assert!(
            hit_full > hit_no_atd,
            "Against the Darkness must boost hit: {hit_no_atd} -> {hit_full}"
        );
    }

    // 2. DemonFormPlayer default 10 stacks boosts spell damage & cast speed, respects inDemonForm=false,
    //    and skips when Chaos Inoculation is allocated; TwisterPlayer uses periodic hit_rate_override.
    let make_df = |in_df: bool, ci: bool| {
        let mut b = BuildSpec {
            skill_level: Some(("ArcPlayer".into(), 20)),
            active_buffs: if in_df {
                vec![("DemonFormPlayer".into(), 20)]
            } else {
                vec![]
            },
            ..Default::default()
        };
        if ci {
            b.packets.push(SourcePacket {
                instance_id: SourceInstanceId("ci".into()),
                domain: SourceDomain::Passive,
                slots: vec![StatSlot {
                    stat_id: "keystone_chaos_inoculation".into(),
                    value: 1.0,
                    is_local: false,
                }],
                provenance: Provenance::default(),
            });
        }
        Session::open_with_pack(b, Arc::clone(&pack))
            .unwrap()
            .eval(&[MetricId::MainHandAvgHit, MetricId::CombinedAps])
    };
    let df_off = make_df(false, false);
    let df_on = make_df(true, false);
    let df_ci = make_df(true, true);
    assert!(
        df_on.metrics[&MetricId::MainHandAvgHit] > df_off.metrics[&MetricId::MainHandAvgHit] * 1.25
    );
    assert!(df_on.metrics[&MetricId::CombinedAps] > df_off.metrics[&MetricId::CombinedAps] * 1.20);
    approx(
        df_ci.metrics[&MetricId::MainHandAvgHit],
        df_off.metrics[&MetricId::MainHandAvgHit],
        1e-6,
    );

    // TwisterPlayer periodic hit_rate_override (~1/0.66s = 1.515/s) differs from attack APS.
    let tw = Session::open_with_pack(
        BuildSpec {
            weapons: vec![pobr_core::WeaponSpec {
                slot: SlotKind::WeaponMain,
                base_phys_min: 100.0,
                base_phys_max: 100.0,
                base_aps: 2.0,
                base_crit_pct: 5.0,
                ..Default::default()
            }],
            skill_level: Some(("TwisterPlayer".into(), 20)),
            ..Default::default()
        },
        Arc::clone(&pack),
    )
    .unwrap()
    .eval(&[
        MetricId::MainHandAvgHit,
        MetricId::CombinedAps,
        MetricId::CombinedDps,
    ]);
    let eff_rate = tw.metrics[&MetricId::CombinedDps] / tw.metrics[&MetricId::MainHandAvgHit];
    assert!(
        (eff_rate - tw.metrics[&MetricId::CombinedAps]).abs() > 0.1,
        "Twister hit_rate_override must decouple hit_dps rate ({eff_rate}) from cast APS ({})",
        tw.metrics[&MetricId::CombinedAps]
    );
}

#[test]
fn wave4_mystic_attunement_arcane_archery_phylactery_and_timelost_radius_effect() {
    let Some((pack, dec)) = load_pack() else {
        return;
    };
    let mystic = pack
        .passives
        .iter()
        .find(|n| {
            n.stats
                .iter()
                .any(|(s, _)| s == "equipped_jewellery_effect_of_bonuses_+%")
        })
        .map(|n| n.graph_id);
    let arcane_arch = pack
        .passives
        .iter()
        .find(|n| n.stats.iter().any(|(s, _)| s == "keystone_arcane_archery"))
        .map(|n| n.graph_id);
    let (Some(mystic_id), Some(aa_id)) = (mystic, arcane_arch) else {
        return;
    };
    let xml = format!(
        r#"<PathOfBuilding2>
      <Build level="90" className="Ranger" mainSocketGroup="1"/>
      <Tree activeSpec="1"><Spec nodes="{mystic_id},{aa_id}"/></Tree>
      <Skills activeSkillSet="1"><SkillSet id="1">
        <Skill enabled="true" mainActiveSkill="1">
          <Gem skillId="ArcPlayer" level="20" enabled="true"/>
        </Skill>
      </SkillSet></Skills>
      <Config activeConfigSet="1"><ConfigSet id="1">
        <Input name="multiplierTailwind" number="8"/>
      </ConfigSet></Config>
      <Items activeItemSet="1">
        <Item id="1">
Rarity: RARE
Test Bow
Warmonger Bow
Implicits: 0
        </Item>
        <Item id="2">
Rarity: RARE
Test Wand
Withered Wand
Implicits: 0
+100 to maximum Mana
        </Item>
        <Item id="3">
Rarity: RARE
Test Amulet
Jade Amulet
Implicits: 0
+100 to maximum Life
        </Item>
        <ItemSet id="1">
          <Slot name="Weapon 1" itemId="1"/>
          <Slot name="Weapon 2" itemId="2"/>
          <Slot name="Amulet" itemId="3"/>
        </ItemSet>
      </Items>
    </PathOfBuilding2>"#
    );
    let imp = import_build_code(&encode_pob_xml(&xml), Some(&pack), Some(&dec)).unwrap();
    // Mystic Attunement (+25%) scaled Amulet's +100 Life -> +125 Life.
    let amu_life: f64 = imp
        .build
        .packets
        .iter()
        .filter(|p| p.instance_id.0.starts_with("import_item_3_"))
        .flat_map(|p| &p.slots)
        .filter(|s| s.stat_id == "base_maximum_life")
        .map(|s| s.value)
        .sum();
    approx(amu_life, 125.0, 1e-6);
    // Arcane Archery (50% less bonuses from equipped Wand while wielding a Bow) scaled +100 Mana -> +50 Mana.
    let wand_mana: f64 = imp
        .build
        .packets
        .iter()
        .filter(|p| p.instance_id.0.starts_with("import_item_2_"))
        .flat_map(|p| &p.slots)
        .filter(|s| s.stat_id == "base_maximum_mana")
        .map(|s| s.value)
        .sum();
    approx(wand_mana, 50.0, 1e-6);
    // Config multiplierTailwind=8 parsed into ScenarioVar::TailwindStacks.
    approx(
        imp.build
            .scenario
            .vars
            .get(&pobr_core::ScenarioVar::TailwindStacks)
            .copied()
            .unwrap_or(0.0),
        8.0,
        1e-6,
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
    let imported = import_build_code(&encode_pob_xml(xml), None, None).unwrap();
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
    let imported = import_build_code(&encode_pob_xml(bare), None, None).unwrap();
    let meta = imported.meta.unwrap();
    assert_eq!(meta.active_weapon_set, 2);
    assert_eq!(meta.slot_item_ids.len(), 1);
    assert_eq!(meta.slot_item_ids["Weapon 1 Swap"], "1");
    assert!(
        imported
            .build
            .import_unsupported
            .iter()
            .any(|u| u.reason == "duplicate_item_ref")
    );
}

#[test]
fn campaign_inputs_preserve_graph_native_and_incomplete_builds() {
    let import = |nodes: &str, config: &str, extra: &str| {
        let xml = format!(
            r#"<PathOfBuilding2><Build targetVersion="0_1"/><Tree><Spec nodes="{nodes}"/></Tree>
            <Config>{config}</Config>{extra}</PathOfBuilding2>"#
        );
        import_build_code(&encode_pob_xml(&xml), None, None).unwrap()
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
    for config in [
        "",
        "<Config/>",
        r#"<Config><Input name="enemyArmour" number="3000"/></Config>"#,
    ] {
        let xml = format!("<PathOfBuilding2><Build/>{config}</PathOfBuilding2>");
        assert_eq!(
            import_build_code(&encode_pob_xml(&xml), None, None)
                .unwrap()
                .summary
                .passive_count,
            0
        );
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
    let imported = import_build_code(&encode_pob_xml(xml), Some(&pack), Some(&dec)).unwrap();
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
    let mut b = import_build_code(&encode_pob_xml(xml), Some(&pack), Some(&dec))
        .unwrap()
        .build;
    let eval = |b: &BuildSpec| {
        Session::open_with_pack(b.clone(), pack.clone())
            .unwrap()
            .eval(&[MetricId::FlaskRecoveryMult])
    };
    let r = eval(&b);
    assert!(r.complete, "{:?}", r.coverage_gate.unsupported);
    assert_eq!(r.flasks.len(), 3);
    let life = r.flasks.iter().find(|f| f.life > 0.0).unwrap();
    approx(life.life, 920.0 * 1.2 * 1.2, 1e-6);
    approx(life.duration_seconds, 2.0, 1e-6);
    assert_eq!(
        (life.max_charges, life.charges_used, life.uses_from_full),
        (90, 8, 11)
    );
    let mana = r.flasks.iter().find(|f| f.mana > 0.0).unwrap();
    approx(mana.mana, 341.0, 1e-6);
    approx(mana.duration_seconds, 3.0, 1e-6);
    approx(r.metrics[&MetricId::FlaskRecoveryMult], 100.0, 1e-6);
    let charm = r.flasks.iter().find(|f| f.trigger.is_some()).unwrap();
    approx(charm.duration_seconds, 3.6, 1e-6);
    assert!(!charm.triggered);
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
    b.packets.push(SourcePacket {
        instance_id: SourceInstanceId("disabled".into()),
        domain: SourceDomain::Passive,
        provenance: Provenance::default(),
        slots: vec![StatSlot {
            stat_id: "cannot_use_charms".into(),
            value: 1.,
            is_local: false,
        }],
    });
    let updated = eval(&b);
    assert!(updated.complete, "{:?}", updated.coverage_gate.unsupported);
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
    b.equipped_bases
        .push((SlotKind::Flask, life.base_id.clone()));
    let duplicate = eval(&b);
    assert!(duplicate.flasks.iter().all(|f| f.base_id != life.base_id));
    assert!(
        duplicate
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.stat_id == "local_max_charges_+%")
    );
}

#[test]
fn buff_supports_settle_per_skill_without_changing_the_main_skill() {
    use MetricId::*;
    let Some((pack, _)) = load_pack() else { return };
    let curse = "TemporalChainsPlayer";
    let plating = "ScavengedPlatingPlayer";
    let ghost = "GhostDancePlayer";
    let mana = "ManaRemnantsPlayer";
    let ice = "HeraldOfIcePlayer";
    let area = "SupportMagnifiedAreaPlayerTwo";
    let mut b = BuildSpec {
        skill_level: Some(("LightningBoltPlayer".into(), 20)),
        active_buffs: [curse, plating, ghost, mana, ice]
            .map(|id| (id.into(), 20))
            .into(),
        packets: vec![SourcePacket {
            instance_id: SourceInstanceId("global".into()),
            domain: SourceDomain::Passive,
            slots: [
                ("remnant_effect_+%", 20.0),
                ("curse_delay_+%", -10.0),
                ("base_curse_duration_+%", 10.0),
            ]
            .map(|(id, value)| StatSlot {
                stat_id: id.into(),
                value,
                is_local: false,
            })
            .into(),
            provenance: Provenance::default(),
        }],
        ..Default::default()
    };
    let session = |b: &BuildSpec| Session::open_with_pack(b.clone(), pack.clone()).unwrap();
    let metrics = &[
        AreaOfEffect,
        SkillDuration,
        CombinedDps,
        ManaRemnantGain,
        RemnantEffectMult,
    ];
    let base = session(&b).eval(metrics);
    let mut solo = b.clone();
    solo.linked_supports
        .push("SupportUhtredExodusPlayer".into());
    let higher = session(&solo).eval(metrics);
    assert!(higher.complete && higher.metrics[&CombinedDps] > base.metrics[&CombinedDps]);
    solo.linked_supports
        .push("SupportRapidCastingPlayerTwo".into());
    approx(
        session(&solo).eval(metrics).metrics[&CombinedDps],
        base.metrics[&CombinedDps] * 1.2,
        1e-6,
    );
    b.active_buff_supports = [
        (curse, area),
        (curse, "SupportRitualisticCursePlayer"),
        (plating, "ProlongedDurationSupportPlayerTwo"),
        (ghost, "SupportCooldownRecoveryPlayerTwo"),
        (mana, "SupportInterludePlayer"),
        (mana, "SupportAdditionalRemnantTwoPlayer"),
        (mana, "SupportFleetingRemnantsPlayerTwo"),
        (ice, area),
    ]
    .map(|(bf, sup)| (bf.into(), sup.into()))
    .into();
    let linked = session(&b);
    let r = linked.eval(metrics);
    assert!(r.complete, "{:?}", r.coverage_gate.unsupported);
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
        (mana, "additional_remnant_chance_pct", 35.),
        (mana, "remnant_pickup_range_mult", 160.),
        (mana, "mana_per_remnant", 281. * 1.45),
        (ice, "radius_m", 1.9),
    ] {
        approx(r.buff_stats[skill][key], value, 1e-6);
    }
    approx(r.metrics[&ManaRemnantGain], 281. * 1.45, 1e-6);
    let primary = linked.eval_patched(
        &[BuildPatch::AddSupport {
            support: pobr_core::SupportSpec {
                id: "main".into(),
                packet: SourcePacket {
                    instance_id: SourceInstanceId("main".into()),
                    domain: SourceDomain::Skill {
                        effect_id: "main".into(),
                        set_id: "main".into(),
                    },
                    slots: vec![StatSlot {
                        stat_id: "base_skill_area_of_effect_+%".into(),
                        value: 35.,
                        is_local: false,
                    }],
                    provenance: Provenance::default(),
                },
            },
        }],
        metrics,
    );
    assert_eq!(primary.buff_stats, r.buff_stats);
    approx(
        primary.metrics[&AreaOfEffect],
        r.metrics[&AreaOfEffect] + 35.,
        1e-6,
    );
    let removed = linked.eval_patched(&[BuildPatch::RemoveBuff { id: mana.into() }], metrics);
    assert!(removed.complete && !removed.buff_stats.contains_key(mana));
    assert_eq!(removed.metrics[&ManaRemnantGain], 0.);
    b.active_buff_supports.extend([
        (ice.into(), "SupportElementalArmamentPlayerTwo".into()),
        (ice.into(), "SupportElementalFocusPlayer".into()),
        (ice.into(), "SupportExecutePlayerThree".into()),
    ]);
    let supported = session(&b).eval(metrics);
    assert!(
        supported.complete,
        "{:?}",
        supported.coverage_gate.unsupported
    );
    assert_eq!(r.metrics, supported.metrics);
    let hit = "supported_elemental_hit_mult";
    approx(supported.buff_stats[ice][hit], 156.25, 1e-6);
    assert_eq!(supported.buff_stats[ice]["prevent_elemental_ailments"], 1.0);
    b.scenario.conditions.insert(ConditionKey::EnemyLowLife);
    approx(
        session(&b).eval(metrics).buff_stats[ice][hit],
        156.25 * 1.3,
        1e-6,
    );
    b.active_buff_supports
        .push((ice.into(), "SupportFarCombatPlayer".into()));
    assert!(!session(&b).eval(metrics).complete);
    b.scenario.enemy_distance = Some(70.);
    let ranged = session(&b).eval(metrics);
    assert!(ranged.complete);
    approx(ranged.buff_stats[ice][hit], 156.25 * 1.3 * 1.25, 1e-6);
    b.active_buff_supports.push((ghost.into(), area.into()));
    let invalid = session(&b).eval(metrics);
    assert!(
        invalid
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.stat_id == "base_skill_area_of_effect_+%")
    );
    assert!(!invalid.buff_stats[ghost].contains_key("area_mult"));
}

#[test]
fn granted_skills_and_persistent_supports_keep_their_own_conditions() {
    use MetricId::*;
    let Some((pack, _)) = load_pack() else { return };
    let mut b = BuildSpec {
        active_buffs: [
            "GhostDancePlayer",
            "BlinkReservationPlayer",
            "WindDancerPlayer",
            "WarBannerPlayer",
        ]
        .map(|s| (s.into(), 20))
        .into(),
        active_buff_qualities: vec![("BlinkReservationPlayer".into(), 20)],
        active_buff_supports: [
            ("GhostDancePlayer", "SupportDirestrikePlayerTwo"),
            ("GhostDancePlayer", "SupportCoolheadedPlayer"),
            ("BlinkReservationPlayer", "SupportCooldownRecoveryPlayerTwo"),
            ("BlinkReservationPlayer", "SupportSecondWindPlayerTwo"),
            ("WindDancerPlayer", "SupportMagnifiedAreaPlayerTwo"),
            ("WarBannerPlayer", "SupportDaressosPassionPlayer"),
        ]
        .map(|(id, s)| (id.into(), s.into()))
        .into(),
        packets: vec![SourcePacket {
            instance_id: SourceInstanceId("presence".into()),
            domain: SourceDomain::Passive,
            provenance: Provenance::default(),
            slots: [
                ("presence_area_+%", 20.),
                ("unique_double_presence_radius", 1.),
                ("self_elemental_status_duration_-%", 20.),
                ("base_avoid_chill_%", 35.),
                ("chill_effectiveness_on_self_+%", -25.),
            ]
            .map(|(id, value)| StatSlot {
                stat_id: id.into(),
                value,
                is_local: false,
            })
            .into(),
        }],
        ..Default::default()
    };
    b.scenario.conditions.insert(ConditionKey::BannerPlanted);
    b.scenario
        .vars
        .insert(pobr_core::ScenarioVar::WindDancerStacks, 2.);
    let session = Session::open_with_pack(b, pack).unwrap();
    let metrics = &[CombinedDps, PresenceAreaMult];
    let r = session.eval(metrics);
    assert!(r.complete, "{:?}", r.coverage_gate.unsupported);
    approx(r.metrics[&PresenceAreaMult], 480., 1e-6);
    approx(r.buff_stats["BlinkPlayer"]["cooldown_uses"], 2., 1e-6);
    approx(
        r.buff_stats["BlinkPlayer"]["interval_seconds"],
        3.5 / (1.5 * 0.6),
        1e-6,
    );
    approx(
        r.buff_stats["TriggeredWindDancerPlayer"]["area_mult"],
        435.,
        1e-6,
    );
    approx(r.buff_stats["WarBannerPlayer"]["required_glory"], 50., 1e-6);
    let low = BuildPatch::SetCondition {
        condition: ConditionKey::OnLowLife,
        active: true,
    };
    let boosted = session.eval_patched(std::slice::from_ref(&low), metrics);
    let removed = session.eval_patched(
        &[
            low,
            BuildPatch::RemoveBuff {
                id: "GhostDancePlayer".into(),
            },
        ],
        metrics,
    );
    assert_eq!(r.self_effects["ignite"]["duration_mult"], 40.);
    assert_eq!(r.self_effects["chill"]["duration_mult"], 80.);
    assert_eq!(r.self_effects["chill"]["effect_mult"], 75.);
    assert_eq!(r.self_effects["chill"]["avoidance_pct"], 35.);
    assert!(!r.self_effects.contains_key("poison"));
    assert_eq!(removed.self_effects["ignite"]["duration_mult"], 80.);
    assert!(boosted.metrics[&CombinedDps] > r.metrics[&CombinedDps]);
    approx(removed.metrics[&CombinedDps], r.metrics[&CombinedDps], 1e-6);
}

#[test]
fn timed_buffs_require_their_own_events_and_do_not_stack_with_forced_conditions() {
    use {MetricId::*, pobr_core::ScenarioVar::*};
    let Some((pack, _)) = load_pack() else { return };
    let mut b = BuildSpec {
        skill_level: Some(("LightningBoltPlayer".into(), 20)),
        active_buffs: [
            ("GhostDancePlayer".into(), 20),
            ("ManaRemnantsPlayer".into(), 20),
        ]
        .into(),
        active_buff_supports: [
            (
                "GhostDancePlayer".into(),
                "SupportHerDeclarationPlayer".into(),
            ),
            (
                "ManaRemnantsPlayer".into(),
                "SupportKhatalsRejuvenationPlayer".into(),
            ),
        ]
        .into(),
        ..Default::default()
    };
    b.scenario.enemy_hit_damage = Some([500., 0., 0., 0., 0.]);
    b.scenario.enemy_accuracy = Some(100.);
    let session = Session::open_with_pack(b, pack).unwrap();
    let eval = |changes: &[BuildPatch]| session.eval_patched(changes, &[MainHandAvgHit, Ehp]);
    let var = |var, value| BuildPatch::SetScenarioVar { var, value };
    let base = eval(&[]);
    assert!(base.complete, "{:?}", base.coverage_gate.unsupported);
    let at = var(SecondsSinceEnemyEnteredPresence, 0.);
    let active = eval(&[at.clone(), var(KhatalStacks, 9.)]);
    approx(
        active.metrics[&MainHandAvgHit],
        base.metrics[&MainHandAvgHit] * 1.1,
        1e-6,
    );
    approx(active.metrics[&Ehp], base.metrics[&Ehp] / 0.9, 1e-6);
    assert_eq!(
        active.buff_stats["GhostDancePlayer"]["cooldown_recovery_mult"],
        140.
    );
    assert_eq!(
        eval(&[
            at,
            BuildPatch::SetCondition {
                condition: ConditionKey::EnemyIntimidated,
                active: true
            }
        ])
        .metrics,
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
        let b = import_build_code(&encode_pob_xml(&xml), Some(&pack), Some(&dec))
            .unwrap()
            .build;
        let life: Vec<_> = b
            .packets
            .iter()
            .flat_map(|p| &p.slots)
            .filter(|s| s.stat_id == "base_maximum_life")
            .map(|s| s.value)
            .collect();
        assert_eq!(life, [expected, 14.]);
        let r = Session::open_with_pack(b, pack.clone()).unwrap().eval(&[]);
        assert_eq!(
            r.complete, supported,
            "{line} {:?}",
            r.coverage_gate.unsupported
        );
    }
}
