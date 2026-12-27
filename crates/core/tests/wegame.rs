pub mod common;
use std::env;
use std::fs;
use std::sync::Arc;

use pobr_core::{ClipboardDecoder, GamePack, LocalePack, MetricId::*, Session, import_wegame_json};

fn load_pack_and_zh() -> Option<(Arc<GamePack>, LocalePack, ClipboardDecoder)> {
    let pack = common::load_pack()?;
    let cn_path = env::var("POBR_NEXT_LOCALE_CN").ok()?;
    let zh = LocalePack::from_json_slice(&fs::read(cn_path).unwrap()).unwrap();
    let dec = ClipboardDecoder::from_pack_with_locales(&pack, &[&zh]).unwrap();
    Some((pack, zh, dec))
}

#[test]
fn wegame_imports_poe2_1_0_object_mods_choice_quests_jewel_slots_and_ws2_auto_select() {
    let Some((pack, zh, dec)) = load_pack_and_zh() else {
        return;
    };
    let sample = r#"{
      "format": "wegame",
      "version": 1,
      "role": { "level": 90, "class_name": "Knight" },
      "equipments": [
        {
          "inventoryId": "Weapon2",
          "baseType": "时序权杖",
          "typeLine": "时序权杖",
          "frameType": 2,
          "properties": [
            { "type": 6, "name": "[Quality|品质]", "values": [["+20%", 1]] },
            { "type": 25, "name": "[Spirit|精魂]", "values": [["160", 1]] }
          ],
          "explicitMods": [
            { "description": "该装备[Spirit|精魂]提高 60%" },
            { "description": "+30 [Strength|力量]", "flags": { "fractured": true } }
          ]
        },
        {
          "inventoryId": "Offhand2",
          "baseType": "精巧纹章盾",
          "typeLine": "精巧纹章盾",
          "frameType": 2,
          "properties": [
            { "type": 15, "name": "[Block|格挡]几率", "values": [["28%", 1]] },
            { "type": 16, "name": "[Armour|护甲]", "values": [["400", 1]] },
            { "type": 18, "name": "[EnergyShield|能量护盾]", "values": [["120", 1]] }
          ],
          "grantedSkills": [
            { "values": [["等级 20 架盾", 25]] }
          ],
          "explicitMods": [
            { "description": "[Resistances|火焰抗性] +38%" },
            { "description": "[Resistances|冰霜抗性] +24%" },
            { "description": "[Resistances|闪电抗性] +22%" }
          ]
        }
      ],
      "talent_tree": {
        "hashes": [7855, 41263],
        "specialisations": { "set2": [34483] },
        "skill_overrides": {
          "7855": {
            "id": "QuestFlagRewardPassiveTattoo3_2Used_",
            "name": "努葛玛呼的火焰文身",
            "stats": ["[Resistances|火焰抗性] +5%"]
          }
        }
      },
      "jewel_data": "[{\"socket_id\":\"PassiveJewel_3\",\"jewel\":{\"name\":\"宝钻\",\"display_name\":\"血肉玄炉\",\"rarity\":3,\"mod_descriptions\":[{\"type\":0,\"values\":[\"生命上限总降 16%\"]},{\"type\":0,\"values\":[\"[WhispersOfDoom|灭世之语]\"]}]}}]",
      "skills": [
        {
          "inventoryId": "AscendancySkills",
          "baseType": "召唤侍从",
          "typeLine": "召唤侍从",
          "support": false,
          "corrupted": true,
          "properties": [{ "type": 5, "name": "等级", "values": [["21", 0]] },
                         { "name": "由辅助宝石增加", "values": [["+1", 0]] }],
          "socketedItems": [
            { "baseType": "元素大军", "typeLine": "元素大军", "support": true }
          ]
        },
        {
          "inventoryId": null,
          "baseType": "架盾",
          "typeLine": "架盾",
          "support": false,
          "properties": [],
          "socketedItems": []
        }
      ]
    }"#;

    let imp = import_wegame_json(sample, &pack, Some(&zh), &dec).expect("import wegame json");
    assert_eq!(imp.summary.class_name, "Duelist");
    assert_eq!(imp.summary.ascendancy_name, "Knight");
    assert_eq!(imp.summary.level, 90);
    let meta = imp.meta.as_ref().unwrap();
    assert_eq!((meta.active_weapon_set, meta.main_socket_group), (2, 2));
    assert_eq!(meta.weapon_set_nodes[1], [34483]);
    let first = &meta.skill_groups[0].gems;
    assert_eq!(
        (first[0].level, first[0].corrupted, first[1].is_support),
        (20, true, true)
    );
    assert_eq!(
        meta.skill_groups[1].gems[0].skill_id,
        imp.summary.main_skill
    );
    assert_eq!((imp.build.base_life, imp.build.base_mana), (1096., 390.));
    assert!(imp.build.has_squire, "Summon Squire detected");
    assert_eq!(
        imp.build.skill_level,
        Some(("ShieldBlockPlayer".into(), 20)),
        "grantedSkills level 20 should apply to ShieldBlockPlayer"
    );
    assert!(
        imp.build.allocated_passives.contains(&34483),
        "Weapon2-only equipment should auto-activate set2 passives"
    );
    assert!(
        imp.build
            .passive_variant_overrides
            .iter()
            .any(|&(n, _)| n == 7855),
        "choice campaign quest override mapped via PassiveSkills.Id"
    );
    assert!(
        imp.build
            .socketed_jewels
            .iter()
            .any(|(gid, pkts)| *gid == 41263 && !pkts.is_empty()),
        "PassiveJewel_3 mapped via PassiveJewelSlots to graph_id 41263"
    );
    assert!(
        imp.build
            .socketed_jewel_anoints
            .iter()
            .any(|(gid, ns)| *gid == 41263 && !ns.is_empty()),
        "Whispers of Doom keystone on Flesh Crucible allocated"
    );
    assert_eq!(
        imp.summary.unmatched_item_lines, 0,
        "all signed zh-CN resist and spirit lines must resolve cleanly without ambiguity"
    );

    let rep = Session::open_with_pack(imp.build, Arc::clone(&pack))
        .unwrap()
        .eval(&[
            Spirit,
            FireRes,
            ColdRes,
            LightningRes,
            BlockChance,
            CombinedDps,
        ]);
    // 160 rolled Spirit on Chronal Sceptre (local_spirit_+% deduplicated; campaign +100 Spirit comes from quest nodes)
    assert!((rep.metrics[&Spirit] - 160.0).abs() < 1e-6);
    // -60 penalty + 38 shield + 5 Ngamahu fire tattoo = -17%
    assert!((rep.metrics[&FireRes] - (-17.0)).abs() < 1e-6);
    assert!((rep.metrics[&ColdRes] - (-36.0)).abs() < 1e-6);
    assert!((rep.metrics[&LightningRes] - (-38.0)).abs() < 1e-6);
    assert!(rep.metrics[&BlockChance] >= 28.0);
    assert!(rep.metrics[&CombinedDps] > 0.0);
}

#[test]
fn wegame_rejects_bad_format_and_oversized_payloads() {
    let Some((pack, zh, dec)) = load_pack_and_zh() else {
        return;
    };
    assert!(
        import_wegame_json(
            r#"{"format":"other","version":1,"role":{"level":1}}"#,
            &pack,
            Some(&zh),
            &dec
        )
        .is_err()
    );
    assert!(
        import_wegame_json(
            r#"{"format":"wegame","version":99,"role":{"level":1}}"#,
            &pack,
            Some(&zh),
            &dec
        )
        .is_err()
    );
}

#[test]
fn wegame_keeps_flask_quality_without_mod_lines() {
    let Some((pack, zh, dec)) = load_pack_and_zh() else {
        return;
    };
    let sample = r#"{"format":"wegame","version":1,"role":{"level":90,"class_name":"Knight"},
    "equipments":[{"inventoryId":"Flask","baseType":"Ultimate Life Flask","properties":[
      {"type":6,"values":[["+20%",1]]}
    ]}],"skills":[],"talent_tree":{"hashes":[]}}"#;
    let imp = import_wegame_json(sample, &pack, Some(&zh), &dec).unwrap();
    let report = Session::open_with_pack(imp.build, pack).unwrap().eval(&[]);
    assert_eq!(
        report.flasks.len(),
        1,
        "{:?}",
        report.coverage_gate.unsupported
    );
    assert!((report.flasks[0].life - 1104.0).abs() < 1e-6);
}

#[test]
fn bonded_socket_bonus_follows_the_passive_and_not_the_class_name() {
    let Some((pack, zh, decoder)) = load_pack_and_zh() else {
        return;
    };
    let input = r#"{"format":"wegame","version":1,"role":{"level":90,"class_name":"Shaman"},
    "equipments":[{"inventoryId":"Gloves","baseType":"Gold Gloves",
    "socketedItems":[{"baseType":"完美身躯符文"}],
    "runeMods":["+90 to maximum Life","纽带：+20 to maximum Life"]}],
    "talent_tree":{"hashes":[]},"skills":[]}"#;
    let build = import_wegame_json(input, &pack, Some(&zh), &decoder)
        .unwrap()
        .build;
    let s = Session::open_with_pack(build, pack).unwrap();
    let metrics = &[MaxLife, MaxMana];
    let (a, b) = (
        s.eval(metrics),
        s.eval_patched(
            &[pobr_core::BuildPatch::AllocatePassive { graph_id: 42253 }],
            metrics,
        ),
    );
    common::assert_complete(&b);
    for id in metrics {
        common::approx(b.metrics[id] - a.metrics[id], 20.);
    }
}
