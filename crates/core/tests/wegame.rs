pub mod common;
use std::sync::{Arc, LazyLock};

use pobr_core::{
    ClipboardDecoder, GamePack, LocaleCode, LocalePack, MetricId::*, Session, import_wegame_json,
};

type Fixture = (Arc<GamePack>, &'static LocalePack, ClipboardDecoder);
static DATA: LazyLock<Fixture> = LazyLock::new(|| {
    let pack = common::load_pack();
    let zh = common::locale(LocaleCode::ZhCn);
    let dec = ClipboardDecoder::from_pack_with_locales(&pack, &[zh]).unwrap();
    (pack, zh, dec)
});

#[test]
fn transformed_gems_use_their_own_localized_template() {
    let (pack, zh, dec) = &*DATA;
    let share = serde_json::json!({"format":"wegame","version":1,"role":{"level":80},
        "skills":[{"baseType":"伙伴：甲"},{"baseType":"灵体: 乙"},{"baseType":"灵魂水晶：丙"}]});
    let doc = import_wegame_json(&share.to_string(), pack, Some(zh), dec).unwrap();
    let groups = doc.build.reservation_groups.unwrap();
    assert_eq!(
        groups
            .iter()
            .map(|g| g.gems[0].skill_id.as_str())
            .collect::<Vec<_>>(),
        [
            "SummonBeastPlayer",
            "SummonSpectrePlayer",
            "SoulCrystalPlayer"
        ]
    );
}

#[test]
fn wegame_ascendancies_resolve_to_exportable_base_classes() {
    let (pack, zh, dec) = &*DATA;
    for (name, class) in [("Spirit Walker", "Huntress"), ("Assassin", "Shadow")] {
        let json = serde_json::json!({"format": "wegame", "version": 1, "role": {"level": 90, "class_name": name}});
        let imported = import_wegame_json(&json.to_string(), pack, Some(zh), dec).unwrap();
        assert_eq!(imported.summary.class_name, class);
        assert_eq!(imported.summary.ascendancy_name, name);
    }
}

#[test]
fn wegame_unique_arm_survives_export_and_cannot_fill_a_leg_slot() {
    let (pack, cn, decoder) = &*DATA;
    let import = |slot| {
        let input = serde_json::json!({"format": "wegame", "version": 1,
            "role": {"level": 90, "class_name": "Witch"},
            "equipments": [{"inventoryId": slot, "baseType": "马雷格罗的完美", "frameType": 3}]});
        import_wegame_json(&input.to_string(), pack, Some(cn), decoder).unwrap()
    };
    let arm = import("IncursionArmLeft");
    let bases = arm.build.equipped_bases.clone();
    assert_eq!(
        bases,
        [(
            pobr_core::SlotKind::Jewellery,
            "Metadata/Items/MaligarosPerfectionArm".into()
        )]
    );
    let doc = pobr_core::BuildDocument {
        build: arm.build,
        meta: arm.meta.unwrap(),
    };
    let code = pobr_core::export_build_code(doc, pack, None, decoder).unwrap();
    let round_trip = pobr_core::import_build_code(&code, Some(pack), Some(decoder)).unwrap();
    assert_eq!(round_trip.build.equipped_bases, bases);
    assert!(round_trip.meta.unwrap().slot_item_ids.contains_key("Arm 1"));
    let leg = import("IncursionLegLeft");
    assert!(leg.build.equipped_bases.is_empty());
    assert_eq!(leg.build.import_unsupported[0].reason, "unknown_base_item");
}

#[test]
fn wegame_radius_grants_require_a_recognized_socket_base_and_stay_scoped() {
    let (pack, zh, dec) = &*DATA;
    let import = |base: &str, rarity: u8, extra: &str| {
        let json = serde_json::json!({
            "format": "wegame", "version": 1, "role": {"level": 90, "class_name": "Witch"},
            "talent_tree": {"hashes": [41263]},
            "jewel_data": [{"socket_id": "PassiveJewel_3", "jewel": {
                "name": base, "rarity": rarity,
                "mod_descriptions": [{"values": [
                    "范围内的核心天赋同时提供 +2 [Spirit|精魂]", extra
                ]}]
            }}]
        });
        import_wegame_json(&json.to_string(), pack, Some(zh), dec)
            .unwrap()
            .build
    };
    let unique = import("失落的宝钻", 3, "将范围升级为中型");
    assert_eq!(
        unique.radius_jewel_grants,
        [(41263, 966, true, "base_spirit".into(), 2.)]
    );
    assert!(unique.unique_radius_jewel_sockets.contains(&41263));
    assert!(unique.socketed_jewels.is_empty());
    let rare = import("失落的蓝玉", 2, "范围内的核心天赋效果提高 10%");
    assert_eq!(rare.radius_jewel_grants.len(), 2);
    assert!(
        rare.radius_jewel_grants
            .iter()
            .all(|g| g.0 == 41263 && g.1 == 840 && g.2)
    );
    assert!(rare.unique_radius_jewel_sockets.is_empty());
    let session = Session::open_with_pack(rare, pack.clone()).unwrap();
    let trace = session.eval_with_sources(&[Spirit]);
    assert_eq!(
        trace.source_routes["socket_jewel:41263"],
        [pobr_core::SourceRoute::JewelRadius]
    );
    // Foil and Runic Unique use the same unique radius policy.
    for rarity in [9, 14] {
        let special = import("失落的蓝玉", rarity, "");
        assert!(special.unique_radius_jewel_sockets.contains(&41263));
    }
    for (base, rarity) in [("宝钻", 3), ("unknown", 2), ("失落的蓝玉", 255)] {
        let invalid = import(base, rarity, "");
        assert!(invalid.radius_jewel_grants.is_empty());
        assert!(
            invalid
                .import_unsupported
                .iter()
                .any(|e| e.reason == "unmatched_item_line")
        );
    }
}

#[test]
fn wegame_imports_poe2_1_0_object_mods_choice_quests_jewel_slots_and_ws2_auto_select() {
    let (pack, zh, dec) = &*DATA;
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

    let imp = import_wegame_json(sample, pack, Some(zh), dec).expect("import wegame json");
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
    assert_eq!(imp.build.base_evasion, 7.);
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

    let metrics = [
        Spirit,
        FireRes,
        ColdRes,
        LightningRes,
        BlockChance,
        CombinedDps,
    ];
    let rep = common::eval_pack(pack, imp.build, &metrics);
    // Count the sceptre's Spirit once. Fire combines -60 penalty, 38 shield and 5 tattoo.
    for (metric, value) in [
        (Spirit, 160.),
        (FireRes, -17.),
        (ColdRes, -36.),
        (LightningRes, -38.),
    ] {
        common::approx(rep.metrics[&metric], value);
    }
    assert!(rep.metrics[&BlockChance] >= 28.0);
    assert!(rep.metrics[&CombinedDps] > 0.0);
    let mut duplicate: serde_json::Value = serde_json::from_str(sample).unwrap();
    let props = duplicate["equipments"][0]["properties"]
        .as_array_mut()
        .unwrap();
    props.push(props[1].clone());
    let imp = import_wegame_json(&duplicate.to_string(), pack, Some(zh), dec).unwrap();
    let r = common::eval_pack(pack, imp.build, &[Spirit]);
    common::assert_reason(&r, "invalid_sceptre_spirit");
    assert_eq!(r.metrics[&Spirit], 0.);
}

#[test]
fn wegame_rejects_bad_format_and_oversized_payloads() {
    let pack = common::empty_pack();
    let dec = ClipboardDecoder::default();
    let import = |raw: &str| import_wegame_json(raw, &pack, None, &dec);
    let oversized = " ".repeat(pobr_core::wegame::MAX_WEGAME_BYTES + 1);
    assert!(import(&oversized).is_err_and(|e| e.contains("payload exceeds")));
    let too_many = vec!["x"; pobr_core::clipboard::MAX_CLIPBOARD_LINES + 1];
    for filler in ["x", "插槽绑定\n", "你\n好"] {
        let too_many = vec![filler; pobr_core::clipboard::MAX_CLIPBOARD_LINES + 1];
        let lines = serde_json::json!({
            "format": "wegame", "version": 1, "role": {"level": 1},
            "equipments": [{"inventoryId": "Ring", "explicitMods": too_many}]
        });
        assert!(
            import(&lines.to_string()).is_err_and(|e| e.contains("clipboard input exceeds")),
            "expected immediate Err for {filler:?}"
        );
    }
    let _ = too_many;
    assert!(import(r#"{"format":"other","version":1,"role":{"level":1}}"#).is_err());
    assert!(import(r#"{"format":"wegame","version":99,"role":{"level":1}}"#).is_err());
}

#[test]
fn wegame_uses_active_grants_and_keeps_mixed_mod_lines_aligned() {
    let (pack, zh, dec) = &*DATA;
    let sample = r#"{"format":"wegame","version":1,"role":{"level":90},
      "equipments":[
        {"inventoryId":"Offhand3","grantedSkills":[{"values":[["等级 3 架盾",25]]}]},
        {"inventoryId":"Offhand2","baseType":"精巧纹章盾","frameTypeId":9,
         "grantedSkills":[{"values":[["等级 16 [Shield|架盾]",25]]}],
         "properties":[{"type":6,"values":[]},{"type":6,"values":[["+15%",1]]}],
         "explicitMods":["火焰抗性 +38%","--------","+17 to maximum Life",
                         "unknown roll","Cannot be Knocked Back"]}
      ],"skills":[{"baseType":"架盾"}]}"#;
    let imp = import_wegame_json(sample, pack, Some(zh), dec).unwrap();
    assert_eq!(
        imp.build.skill_level,
        Some(("ShieldBlockPlayer".into(), 16))
    );
    assert_eq!(imp.build.weapon_quality, [0., 15.]);
    assert_eq!(imp.summary.unmatched_item_lines, 2);
    assert_eq!(imp.build.import_unsupported[0].stat_id, "unknown roll");
    assert_eq!(
        imp.build.import_unsupported[1].reason,
        "ambiguous_item_line"
    );
    let packet = &imp.build.packets[0];
    assert_eq!(packet.provenance.unique, Some(true));
    assert!(
        packet
            .slots
            .iter()
            .any(|s| s.stat_id == "base_maximum_life" && s.value == 17.)
    );
}

#[test]
fn wegame_amulet_waiver_belongs_to_the_matching_socket_only() {
    let (pack, zh, dec) = &*DATA;
    let input = r#"{"format":"wegame","version":1,"role":{"level":90},
        "equipments":[{"inventoryId":"Amulet","baseType":"Lament Amulet","socketedItems":[
            {"frameType":4,"baseType":"Ghost Dance"}]}],
        "skills":[{"frameType":4,"baseType":"Ghost Dance"},{"frameType":4,"baseType":"Ghost Dance"}]}"#;
    let imported = import_wegame_json(input, pack, Some(zh), dec).unwrap();
    let groups = imported.build.reservation_groups.as_ref().unwrap();
    assert_eq!(groups[0].slot.as_deref(), Some("Amulet"));
    assert!(groups[1].source.is_none());
    let report = common::pack_eval(imported.build, &[pobr_core::MetricId::Spirit]);
    assert_eq!(report.spirit_budget.unwrap().reserved, Some(30.));
}

#[test]
fn wegame_filters_only_matching_inactive_weapon_grants() {
    let (pack, zh, dec) = &*DATA;
    let input = r#"{"format":"wegame","version":1,"role":{"level":90},
      "equipments":[
        {"inventoryId":"Weapon","socketedItems":[{"frameType":4,"baseType":"Discipline"}]},
        {"inventoryId":"Weapon2","socketedItems":[
          {"frameType":4,"baseType":"Discipline"},
          {"frameTypeId":"Gem","x":null,"inventoryId":null,"baseType":"Spark","properties":[{"type":5,"values":[["15",0]]}]}]}
      ],"skills":[
        {"inventoryId":null,"x":null,"y":null,"frameType":4,"baseType":"Discipline"},
        {"frameType":4,"baseType":"Discipline"},
        {"inventoryId":"SkillSlots","frameTypeId":"Gem","baseType":"Spark","properties":[{"type":5,"values":[["15",0]]}]},
        {"frameTypeId":"Gem","baseType":"Spark","properties":[{"type":5,"values":[["17",0]]}]},
        {"inventoryId":null,"frameTypeId":"Gem","baseType":"Spark","properties":[{"type":5,"values":[["15",0]]}]}
      ]}"#;
    let imp = import_wegame_json(input, pack, Some(zh), dec).unwrap();
    let groups = imp.meta.unwrap().skill_groups;
    assert_eq!(groups.len(), 3);
    assert_eq!(groups[0].gems[0].skill_id, "DisciplinePlayer");
    assert_eq!(groups[1].gems[0].level, 15);
    assert_eq!(groups[2].gems[0].level, 17);
}

#[test]
fn wegame_keeps_keyword_evidence_for_negative_resistances() {
    let (pack, zh, dec) = &*DATA;
    let input = r#"{"format":"wegame","version":1,"role":{"level":90},
        "equipments":[{"inventoryId":"Offhand","baseType":"精巧纹章盾",
        "explicitMods":["[Resistances|火焰抗性] -10%","火焰抗性 -9%","[Other|火焰抗性] -12%"]}]}"#;
    let imp = import_wegame_json(input, pack, Some(zh), dec).unwrap();
    let slots = &imp.build.packets[0].slots;
    assert_eq!(slots.len(), 1);
    assert_eq!(slots[0].stat_id, "base_fire_damage_resistance_%");
    assert_eq!(slots[0].value, -10.);
    assert_eq!(imp.summary.unmatched_item_lines, 2);
    assert!(
        imp.build
            .import_unsupported
            .iter()
            .all(|u| u.reason == "ambiguous_item_line")
    );
}

#[test]
fn wegame_variant_headers_distinguish_ward_block_and_catalysts() {
    let (pack, zh, dec) = &*DATA;
    for (slot, name, headers, suffix) in [
        (
            "Offhand",
            "符文师匠熔铸塔盾",
            [(15, 26), (54, 250)],
            "FourShieldStr9VerisiumUnique1",
        ),
        (
            "Offhand",
            "庄严护卫",
            [(16, 107), (17, 97)],
            "FourShieldStrDexUnique1",
        ),
        (
            "BodyArmour",
            "符文贪婪锁甲",
            [(16, 232), (17, 211)],
            "FourBodyStrDexInt3Verisium1",
        ),
    ] {
        let mut props =
            vec![serde_json::json!({"type":6,"name":"品质（生命词缀）","values":[["+20%",1]]})];
        props.extend(
            headers.map(|(kind, n)| serde_json::json!({"type":kind,"values":[[n.to_string(),0]]})),
        );
        if name == "庄严护卫" {
            props.push(serde_json::json!({"type":15,"values":[["28%",0]]}));
        }
        let input = serde_json::json!({"format":"wegame","version":1,"role":{"level":90},
            "equipments":[{"inventoryId":slot,"baseType":name,"properties":props}]});
        let imp = import_wegame_json(&input.to_string(), pack, Some(zh), dec).unwrap();
        assert!(imp.build.equipped_bases[0].1.ends_with(suffix), "{name}");
        assert_eq!(imp.build.item_armour_overrides[0].4, 0.);
    }
}

#[test]
fn wegame_disambiguates_armour_by_local_rolls_and_quality() {
    let (pack, zh, dec) = &*DATA;
    let import = |evasion, sockets: &[serde_json::Value]| {
        let input = serde_json::json!({"format":"wegame","version":1,"role":{"level":90},
            "equipments":[{"inventoryId":"BodyArmour","baseType":"符文献祭盛装",
            "socketedItems": sockets,
            "properties":[{"type":6,"values":[["+20%",1]]},{"type":17,"values":[[evasion,1]]},
                          {"type":18,"values":[["303",1]]}],
            "explicitMods":["+150 点闪避值","+47 能量护盾上限","护甲、闪避和能量护盾提高 105%"]}]});
        import_wegame_json(&input.to_string(), pack, Some(zh), dec).unwrap()
    };
    let imp = import("979", &[]);
    let id = &imp.build.equipped_bases[0].1;
    assert!(id.ends_with("FourBodyStrDexInt2Verisium3"));
    assert!(
        imp.build
            .packets
            .iter()
            .all(|p| &p.provenance.entity_id == id)
    );
    // Discard the whole item, including a jewel that only contributes its base.
    let bad = import("900", &[serde_json::json!({"baseType":"Ruby"})]);
    assert_eq!(bad.summary.decoded_item_packets, 0);
    assert!(bad.build.equipped_bases.is_empty());
    assert!(bad.build.packets.is_empty());
    assert_eq!(
        bad.build.import_unsupported[0].reason,
        "ambiguous_base_item"
    );
}

#[test]
fn wegame_jewel_pairs_follow_native_types_and_localized_bases() {
    let (pack, zh, dec) = &*DATA;
    let share = serde_json::json!({
        "format": "wegame", "version": 1, "role": {"level": 90},
        "talent_tree": {"hashes": [41263, 28475, 32763], "jewel_data": {"3": {"type": "JewelRadiusInt"}}},
        "jewel_data": [
            {"socket_id": "PassiveJewel_3", "jewel": {"rarity": 2}},
            {"socket_id": "PassiveJewel_7", "jewel": {"name": "红玉", "explicitMods": [
                "Blind Enemies on Hit while you have a Ruby and a Sapphire socketed in your tree"
            ]}},
            {"socket_id": "PassiveJewel_17", "jewel": {"name": "翡翠", "explicitMods": [
                "Debilitate Enemies on Hit while you have an Emerald and a Sapphire socketed in your tree"
            ]}}
        ]
    });
    let mut b = import_wegame_json(&share.to_string(), pack, Some(zh), dec)
        .unwrap()
        .build;
    b.spell_base = Some(common::spell(&[pobr_core::DamageType::Fire], 100.));
    common::set_var(&mut b, pobr_core::ScenarioVar::SecondsSinceHitOnTarget, 0.);
    let session = Session::open_with_pack(b, pack.clone()).unwrap();
    let metrics = [BlindChance, PhysMaxHit];
    let both = common::checked(session.eval(&metrics));
    let remove = |graph_id| {
        common::checked(
            session.eval_patched(&[pobr_core::BuildPatch::RemoveJewel { graph_id }], &metrics),
        )
    };
    let no_blue = remove(41263);
    common::approx(both.metrics[&BlindChance], 1.);
    common::approx(no_blue.metrics[&BlindChance], 0.);
    common::approx(
        both.metrics[&PhysMaxHit],
        no_blue.metrics[&PhysMaxHit] / 0.9,
    );
    common::approx(remove(32763).metrics[&BlindChance], 1.);
}

#[test]
fn wegame_tree_jewels_keep_localized_gem_selectors_and_unknown_sockets() {
    let (pack, cn, tw) = (
        common::load_pack(),
        common::locale(LocaleCode::ZhCn),
        common::locale(LocaleCode::ZhTw),
    );
    let decoder = ClipboardDecoder::from_pack_with_locales(&pack, &[cn, tw]).unwrap();
    let input = r#"{"format":"wegame","version":1,"role":{"level":90},"jewel_data":[
      {"socket_id":"PassiveJewel_3","jewel":{"explicitMods":[
        "+2 to Level of all Spark Skills","所有电球技能等级 +2","全部電球技能+2等級",
        "[passive_keystone_heartstopper|凝心者]范围内的天赋可以在\n未连结至天赋树的情况下配置"]}},
      {"socket_id":"invalid","jewel":{}},
      {"socket_id":"PassiveJewel_3","jewel":{"explicitMods":["+10 to Strength"]}}
    ]}"#;
    let imp = import_wegame_json(input, &pack, Some(cn), &decoder).unwrap();
    assert_eq!(imp.summary.unmatched_item_lines, 0);
    let reasons: Vec<_> = imp
        .build
        .import_unsupported
        .iter()
        .map(|u| u.reason.as_str())
        .collect();
    assert_eq!(reasons, ["unknown_jewel_socket", "duplicate_jewel_socket"]);
    assert_eq!(imp.summary.decoded_item_packets, 1);
    let slots = &imp.build.socketed_jewels[0].1[0].slots;
    assert!(!slots.is_empty());
    let n = slots.len() / 3;
    assert_eq!(&slots[..n], &slots[n..2 * n]);
    assert_eq!(&slots[..n], &slots[2 * n..]);
}

#[test]
fn wegame_inline_level_bonus_is_applied_once_without_removing_corruption_or_quality() {
    let (pack, zh, dec) = &*DATA;
    let input = r#"{"format":"wegame","version":1,"role":{"level":90,"class_name":"Witch"},
    "equipments":[],"talent_tree":{"hashes":[]},"skills":[{
        "baseType":"Spark","corrupted":true,"properties":[
            {"type":5,"values":[["24",1]]},
            {"name":"","values":[["技能石等级（最大） 20",0]]},
            {"name":"","values":[["由腐化 +1 等级",1]]},
            {"type":6,"values":[["+20%",1]]},
            {"name":"","values":[["由辅助宝石增加 5% 品质",1]]},
            {"name":"","values":[["由辅助宝石增加 3 等级",1]]}],
        "socketedItems":[{"baseType":"Uhtred's Exodus","support":true}]}]}"#;
    let imp = import_wegame_json(input, pack, Some(zh), dec).unwrap();
    let gem = &imp.meta.as_ref().unwrap().skill_groups[0].gems[0];
    assert_eq!((gem.level, gem.quality, gem.corrupted), (21, 20, true));
    assert_eq!(imp.build.linked_supports, ["SupportUhtredExodusPlayer"]);
    let mut plain = imp.build.clone();
    plain.skill_level = Some(("SparkPlayer".into(), 24));
    plain.linked_supports.clear();
    plain.linked_support_levels.clear();
    let hit = |build| common::eval_pack(pack, build, &[MainHandAvgHit]).metrics[&MainHandAvgHit];
    let expected = hit(plain);
    assert!(expected > 0.);
    common::approx(hit(imp.build), expected);
}

#[test]
fn wegame_charge_wording_uses_local_flask_rolls_only() {
    use pobr_core::{LineDecode, SlotKind};
    let (pack, zh, dec) = &*DATA;
    let sample = r#"{"format":"wegame","version":1,"role":{"level":90,"class_name":"Knight"},
    "equipments":[{"inventoryId":"Flask","baseType":"Ultimate Life Flask",
    "explicitMods":["充能上限提高 40%","击败敌人时有 25% 的几率获得一点充能"]}],
    "talent_tree":{"hashes":[]},"skills":[]}"#;
    let imp = import_wegame_json(sample, pack, Some(zh), dec).unwrap();
    assert_eq!(imp.summary.unmatched_item_lines, 0);
    let r = common::checked(common::eval_pack(pack, imp.build, &[]));
    assert_eq!(r.flasks[0].max_charges, 105);
    common::approx(r.flasks[0].on_use["charge_on_kill_pct"], 25.);
    for (line, id, value) in [
        ("充能上限降低 20%", "local_max_charges_+%", -20.),
        ("无法回复魔力", "unique_local_flask_recovers_no_mana", 1.),
        (
            "使用技能时，该技能的预支花费每占生命上限 1%，获得 3 点充能",
            "unique_local_flask_gain_x_charges_for_each_%_of_maximum_life_spent_on_upfront_skill_costs",
            3.,
        ),
        (
            "使用时消耗全部充能，获得血井，持续 8 秒",
            "unique_local_flask_consumes_all_charges_on_use_to_grant_bloodwell_for_x_seconds",
            8.,
        ),
        ("使用时无需充能", "unique_local_flask_uses_no_charges", 1.),
    ] {
        let LineDecode::Resolved(c) = dec.decode_line(line, None, SlotKind::Flask) else {
            panic!("{line}")
        };
        assert_eq!(c.stat_ids, [id]);
        common::approx(c.slots[0].value, value);
    }
    // Native China CSD now decodes 充能上限 identically to 能量球上限, and placing a local flask
    // charge stat on Armour still fails closed instead of mutating actor charges.
    let LineDecode::Resolved(armour_line) =
        dec.decode_line("充能上限提高 40%", None, SlotKind::Armour)
    else {
        panic!("expected native zh-CN local_max_charges_+% decode")
    };
    assert_eq!(armour_line.stat_ids, ["local_max_charges_+%"]);
    let armour_sample = r#"{"format":"wegame","version":1,"role":{"level":90,"class_name":"Knight"},
    "equipments":[{"inventoryId":"BodyArmour","baseType":"Vile Robe",
    "explicitMods":["充能上限提高 40%"]}],
    "talent_tree":{"hashes":[]},"skills":[]}"#;
    let armour_imp = import_wegame_json(armour_sample, pack, Some(zh), dec).unwrap();
    let armour_rep = common::eval_pack(pack, armour_imp.build, &[]);
    assert!(!armour_rep.complete);
    assert!(
        armour_rep
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.stat_id == "local_max_charges_+%"),
        "{:?}",
        armour_rep.coverage_gate.unsupported
    );
}

#[test]
fn wegame_keeps_flask_quality_without_mod_lines() {
    let (pack, zh, dec) = &*DATA;
    let sample = r#"{"format":"wegame","version":1,"role":{"level":90,"class_name":"Knight"},
    "equipments":[{"inventoryId":"Flask","baseType":"Ultimate Life Flask","properties":[
      {"type":6,"values":[["+20%",1]]}
    ]}],"skills":[],"talent_tree":{"hashes":[]}}"#;
    let imp = import_wegame_json(sample, pack, Some(zh), dec).unwrap();
    let report = common::eval_pack(pack, imp.build, &[]);
    assert_eq!(
        report.flasks.len(),
        1,
        "{:?}",
        report.coverage_gate.unsupported
    );
    common::approx(report.flasks[0].life, 1104.);
}

#[test]
fn bonded_socket_bonus_follows_the_passive_and_not_the_class_name() {
    let (pack, zh, decoder) = &*DATA;
    let input = r#"{"format":"wegame","version":1,"role":{"level":90,"class_name":"Shaman"},
    "equipments":[{"inventoryId":"Gloves","baseType":"Gold Gloves",
    "socketedItems":[{"baseType":"完美身躯符文"}],
    "runeMods":["+90 to maximum Life","纽带：+20 to maximum Life"]}],
    "talent_tree":{"hashes":[]},"skills":[]}"#;
    let build = import_wegame_json(input, pack, Some(zh), decoder)
        .unwrap()
        .build;
    let s = Session::open_with_pack(build, pack.clone()).unwrap();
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
    assert!(
        b.derived_conditions
            .contains(&pobr_core::ConditionKey::Bonded)
    );
}

#[test]
fn wegame_uses_the_gem_owner_for_same_name_granted_actions() {
    let (pack, zh, dec) = &*DATA;
    let input = r#"{"format":"wegame","version":1,"role":{"level":90,"class_name":"Mercenary"},
      "talent_tree":{"hashes":[11641]},
      "skills":[{"baseType":"美德壁垒"},{"baseType":"战旗"},{"baseType":"抗争战旗"}]}"#;
    let imp = import_wegame_json(input, pack, Some(zh), dec).unwrap();
    assert_eq!(
        imp.build.socketed_skills,
        [
            "VirtuousBarrierPlayer",
            "WarBannerReservationPlayer",
            "DefianceBannerReservationPlayer"
        ]
    );
    let r = common::eval_pack(pack, imp.build, &[MaxEs]);
    let barrier = &r.buff_stats["VirtuousBarrierPlayer"];
    assert_eq!(barrier["max_dexterity_motes"], 5.);
    assert_eq!(barrier["max_strength_motes"], 5.);
    assert_eq!(barrier["max_intelligence_motes"], 3.);
    common::assert_reason(&r, "missing_scenario_input:dexterity_motes");
}

#[test]
fn wegame_fallen_formation_enduring_legacy_activates_socketed_banner() {
    let (pack, zh, decoder) = &*DATA;
    let input = r#"{
      "format": "wegame",
      "version": 1,
      "role": { "level": 90, "class_name": "骑士" },
      "equipments": [
        {
          "inventoryId": "BodyArmour",
          "name": "溃灭之阵",
          "baseType": "层叠锁甲",
          "typeLine": "层叠锁甲",
          "frameType": 3,
          "grantedSkills": [{ "values": [["等级 20 不灭传承", 25]] }],
          "explicitMods": [
            { "description": "[Armour|护甲]与[Evasion|闪避]提高 108%" },
            { "description": "+60 [Spirit|精魂]" },
            { "description": "[Presence|在场]的[Allies|友军]的[Attack|攻击]附加相当于\n你的主手武器伤害 15% 的伤害" }
          ]
        }
      ],
      "talent_tree": { "hashes": [] },
      "skills": [
        {
          "baseType": "电弧",
          "properties": [{ "type": 5, "values": [["20", 0]] }],
          "socketedItems": []
        },
        {
          "baseType": "不灭传承",
          "properties": [],
          "socketedItems": [
            { "baseType": "抗争战旗", "properties": [{ "type": 5, "values": [["20", 0]] }] }
          ]
        }
      ]
    }"#;
    let imp = import_wegame_json(input, pack, Some(zh), decoder).unwrap();
    assert_eq!(imp.summary.unmatched_item_lines, 0);
    assert_eq!(
        imp.build.meta_links.get("DefianceBannerReservationPlayer"),
        Some(&("EnduringLegacyReservationPlayer".into(), 20))
    );
    let rep = Session::open_with_pack(imp.build, pack.clone())
        .unwrap()
        .eval(&[MovementSpeed, Spirit]);
    common::assert_complete(&rep);
    assert!(
        rep.derived_conditions
            .contains(&pobr_core::ConditionKey::BannerPlanted)
    );
    // Defiance Banner Lv20 (+30% MS) scaled by Lv20 Enduring Legacy (-50%) -> +15% MS,
    // combined with Lamellar Mail's -4% body armour movement penalty: 115 * 0.96 = 110.4.
    common::approx(rep.metrics[&MovementSpeed], 110.4);
    common::approx(rep.metrics[&Spirit], 60.);

    // An unrecognized socketed gem with omitted `support` flag must still report `unknown_linked_support`.
    let bad = input.replace(
        r#"{ "baseType": "抗争战旗", "properties": [{ "type": 5, "values": [["20", 0]] }] }"#,
        r#"{ "baseType": "不存在的辅助宝石", "properties": [] }"#,
    );
    let bad_imp = import_wegame_json(&bad, pack, Some(zh), decoder).unwrap();
    assert!(
        bad_imp
            .build
            .import_unsupported
            .iter()
            .any(|e| e.reason == "unknown_linked_support"),
        "expected unknown_linked_support, got: {:?}",
        bad_imp.build.import_unsupported
    );
}

#[test]
fn wegame_sceptre_augments_corrupted_ring3_and_multiline_bonded_entry() {
    use pobr_core::{BuildPatch, ScenarioVar};
    let (pack, zh, decoder) = &*DATA;
    // 1. Sceptre whose only mod is local spirit still keeps augments and corruption on spirit_packet,
    //    and a multi-line Chinese Bonded entry is skipped cleanly before splitting on '\n'.
    // 2. Roll-less corrupted Ring3 follows enable_ring_slot_3 instead of writing unconditional CorruptedItems.
    let clean = r#"{
      "format": "wegame",
      "version": 1,
      "role": { "level": 90, "class_name": "骑士" },
      "equipments": [
        {
          "inventoryId": "Weapon",
          "baseType": "预兆权杖",
          "frameType": 2,
          "corrupted": true,
          "properties": [{ "type": 25, "values": [["160", 1]] }],
          "socketedItems": [{ "baseType": "蝠影雕像" }],
          "runeMods": [
            "纽带：召唤生物通过击中偷取生命时，\n你也会偷取相当于其偷取量 25% 的生命"
          ],
          "explicitMods": [{ "description": "该装备[Spirit|精魂]提高 60%" }]
        },
        {
          "inventoryId": "Ring3",
          "baseType": "金光戒指",
          "frameType": 0,
          "corrupted": true,
          "explicitMods": []
        }
      ],
      "talent_tree": { "hashes": [] },
      "skills": []
    }"#;
    let mut imp = import_wegame_json(clean, pack, Some(zh), decoder).unwrap();
    assert_eq!(
        imp.summary.unmatched_item_lines, 0,
        "{:?}",
        imp.build.import_unsupported
    );
    assert!(
        !imp.build
            .scenario
            .vars
            .contains_key(&ScenarioVar::CorruptedItems),
        "roll-less corrupted Ring3 must not write unconditional CorruptedItems"
    );
    assert!(
        imp.build.packets.iter().any(|p| {
            p.instance_id.0 == "wg_item:1:Ring3:corrupted"
                && p.provenance.ring == Some(3)
                && p.provenance.counts_corrupted_item
        }),
        "roll-less corrupted Ring3 must use the WeGame item source ID: {:?}",
        imp.build
            .packets
            .iter()
            .map(|p| &p.instance_id.0)
            .collect::<Vec<_>>()
    );
    assert!(
        imp.build
            .packets
            .iter()
            .any(|p| p.provenance.augments.is_some() && p.provenance.counts_corrupted_item),
        "spirit-only sceptre must retain both augments and corruption marker"
    );
    common::add_stat(
        &mut imp.build,
        "corr",
        "all_resistances_%_per_equipped_corrupted_item",
        5.,
    );
    let s = Session::open_with_pack(imp.build, pack.clone()).unwrap();
    let without_r3 = common::checked(s.eval(&[Spirit, FireRes]));
    common::approx(without_r3.metrics[&Spirit], 160.);
    let with_r3 = common::checked(s.eval_patched(
        &[BuildPatch::AllocatePassive { graph_id: 34785 }],
        &[Spirit, FireRes],
    ));
    common::approx(with_r3.metrics[&FireRes] - without_r3.metrics[&FireRes], 5.);

    // 3. WeGame JSON import of Fox Idol + Hawk Idol + socketed effect + Conqueror's Demand
    //    normalizes augments, grants Hawk Idol's scaled Bonded Cold Res, and avoids affinity ambiguity.
    let fox_wg = r#"{
      "format": "wegame",
      "version": 1,
      "role": { "level": 90, "class_name": "女巫" },
      "equipments": [
        {
          "inventoryId": "BodyArmour",
          "baseType": "邪恶束衣",
          "frameType": 2,
          "properties": [{ "type": 18, "values": [["500", 1]] }],
          "socketedItems": [
            { "baseType": "狐狸雕像" },
            { "baseType": "鹰隼雕像" }
          ],
          "runeMods": [
            "[Deflect|偏转值]提高 16%",
            "纽带：所有技能宝石品质 +5%",
            "纽带：冰霜抗性 +12%",
            "镶嵌在该物品上的其他[Idol|雕像]获得其自身的[ShamanOnlyMods|绑定]词缀的强化效果"
          ],
          "explicitMods": [
            { "description": "+50 [Life|生命]上限" },
            { "description": "镶嵌的[Augment|增幅器]物品效果提高 60%" }
          ]
        }
      ],
      "talent_tree": { "hashes": [] },
      "skills": []
    }"#;
    let mut fox_imp = import_wegame_json(fox_wg, pack, Some(zh), decoder).unwrap();
    assert_eq!(
        fox_imp.summary.unmatched_item_lines, 0,
        "{:?}",
        fox_imp.build.import_unsupported
    );
    let attack_tag = pack.affinities.tags["attack"];
    let assault_key =
        pack.affinities.choices["unique_jewel_conquerors_demand_lesser_affinity_selection"]
            .iter()
            .find(|(_, grant)| grant.tag == attack_tag)
            .map(|(&key, _)| f64::from(key))
            .expect("Lesser Assault Affinity");
    fox_imp.build.packets.push(pobr_core::SourcePacket {
        instance_id: pobr_core::SourceInstanceId("jewel_aff".into()),
        domain: pobr_core::SourceDomain::Item {
            slot: pobr_core::SlotKind::Jewel,
            is_local_section: false,
        },
        slots: vec![pobr_core::StatSlot {
            stat_id: "unique_jewel_conquerors_demand_lesser_affinity_selection".into(),
            value: assault_key,
            is_local: false,
        }],
        provenance: Default::default(),
    });
    let fox_rep = common::checked(
        Session::open_with_pack(fox_imp.build, pack.clone())
            .unwrap()
            .eval(&[ColdRes, MaxEs]),
    );
    // Hawk Idol Bonded (+12% Cold Res) scaled by +60% socketed augment effect -> trunc(12 * 1.6) = +19%
    // on top of the imported -60% elemental resistance penalty.
    common::approx(fox_rep.metrics[&ColdRes], -60. + 19.);
}

#[test]
fn wegame_sceptre_rabbit_idol_scaled_augment_keeps_spirit() {
    let (pack, zh, decoder) = &*DATA;
    // Rabbit Idol ("狡兔雕像" in zh-CN) grants +15% local Spirit on sceptres;
    // scaled by +60% augment effect -> +24%. Must normalize before stripping local_spirit_+%!
    let sample = r#"{
      "format": "wegame",
      "version": 1,
      "role": { "level": 90, "class_name": "骑士" },
      "equipments": [
        {
          "inventoryId": "Weapon",
          "baseType": "预兆权杖",
          "frameType": 2,
          "properties": [{ "type": 25, "values": [["184", 1]] }],
          "socketedItems": [{ "baseType": "狡兔雕像" }],
          "runeMods": ["该装备[Spirit|精魂]提高 24%"],
          "explicitMods": ["镶嵌的[Augment|增幅器]物品效果提高 60%"]
        }
      ],
      "talent_tree": { "hashes": [] },
      "skills": []
    }"#;
    let imp = import_wegame_json(sample, pack, Some(zh), decoder).unwrap();
    assert_eq!(
        imp.summary.unmatched_item_lines, 0,
        "{:?}",
        imp.build.import_unsupported
    );
    assert!(
        imp.build
            .packets
            .iter()
            .any(|p| p.provenance.augments.is_some()),
        "scaled Rabbit Idol sceptre must retain normalized augments"
    );
    let rep = common::checked(common::eval_pack(pack, imp.build, &[Spirit]));
    common::approx(rep.metrics[&Spirit], 184.);
}

#[test]
fn wegame_fox_idol_unscaled_validation_roundtrip_and_forged_provenance_rejection() {
    let (pack, zh, decoder) = &*DATA;

    // 1. Valid unscaled Fox Idol + Hawk Idol normalizes cleanly, grants +12% ColdRes,
    //    and survives JSON round-trip identically.
    let valid_wg = r#"{
      "format": "wegame",
      "version": 1,
      "role": { "level": 90, "class_name": "女巫" },
      "equipments": [
        {
          "inventoryId": "BodyArmour",
          "baseType": "邪恶束衣",
          "frameType": 2,
          "properties": [{ "type": 18, "values": [["500", 1]] }],
          "socketedItems": [
            { "baseType": "狐狸雕像" },
            { "baseType": "鹰隼雕像" }
          ],
          "runeMods": [
            "[Deflect|偏转值]提高 10%",
            "纽带：所有技能宝石品质 +5%",
            "纽带：冰霜抗性 +12%",
            "镶嵌在该物品上的其他[Idol|雕像]获得其自身的[ShamanOnlyMods|绑定]词缀的强化效果"
          ],
          "explicitMods": [{ "description": "+50 [Life|生命]上限" }]
        }
      ],
      "talent_tree": { "hashes": [] },
      "skills": []
    }"#;
    let imp = import_wegame_json(valid_wg, pack, Some(zh), decoder).unwrap();
    assert_eq!(imp.summary.unmatched_item_lines, 0);
    let r1 = common::checked(common::eval_pack(pack, imp.build.clone(), &[ColdRes]));
    common::approx(r1.metrics[&ColdRes], -60. + 12.);
    let roundtrip: pobr_core::BuildSpec =
        serde_json::from_str(&serde_json::to_string(&imp.build).unwrap()).unwrap();
    let r2 = common::checked(common::eval_pack(pack, roundtrip, &[ColdRes]));
    common::approx(r2.metrics[&ColdRes], -60. + 12.);

    // 2. Unscaled 1x Fox Idol with 2x NON_FOX_IDOLS markers must fail closed with unverified_socket_grants.
    let dup_marker_wg = r#"{
      "format": "wegame",
      "version": 1,
      "role": { "level": 90, "class_name": "女巫" },
      "equipments": [
        {
          "inventoryId": "BodyArmour",
          "baseType": "邪恶束衣",
          "frameType": 2,
          "properties": [{ "type": 18, "values": [["500", 1]] }],
          "socketedItems": [{ "baseType": "狐狸雕像" }],
          "runeMods": [
            "镶嵌在该物品上的其他[Idol|雕像]获得其自身的[ShamanOnlyMods|绑定]词缀的强化效果",
            "镶嵌在该物品上的其他[Idol|雕像]获得其自身的[ShamanOnlyMods|绑定]词缀的强化效果"
          ],
          "explicitMods": [{ "description": "+50 [Life|生命]上限" }]
        }
      ],
      "talent_tree": { "hashes": [] },
      "skills": []
    }"#;
    let dup_imp = import_wegame_json(dup_marker_wg, pack, Some(zh), decoder).unwrap();
    let dup_r = common::eval_pack(pack, dup_imp.build, &[ColdRes]);
    common::assert_reason(&dup_r, "unverified_socket_grants");

    // 3. Forged serialized `idol_bonded: true` on a Hawk-Idol-only robe fails closed with zero ColdRes bonus.
    let hawk_only_wg = r#"{
      "format": "wegame",
      "version": 1,
      "role": { "level": 90, "class_name": "女巫" },
      "equipments": [
        {
          "inventoryId": "BodyArmour",
          "baseType": "邪恶束衣",
          "frameType": 2,
          "properties": [{ "type": 18, "values": [["500", 1]] }],
          "socketedItems": [{ "baseType": "鹰隼雕像" }],
          "runeMods": [
            "[Deflect|偏转值]提高 10%",
            "纽带：冰霜抗性 +12%"
          ],
          "explicitMods": [{ "description": "+50 [Life|生命]上限" }]
        }
      ],
      "talent_tree": { "hashes": [] },
      "skills": []
    }"#;
    let hawk_imp = import_wegame_json(hawk_only_wg, pack, Some(zh), decoder).unwrap();
    let mut raw_json: serde_json::Value = serde_json::to_value(&hawk_imp.build).unwrap();
    for pkt in raw_json["packets"].as_array_mut().unwrap() {
        if let Some(aug) = pkt["provenance"]["augments"].as_object_mut() {
            aug.insert("idol_bonded".into(), serde_json::Value::Bool(true));
        }
    }
    let forged_build: pobr_core::BuildSpec = serde_json::from_value(raw_json).unwrap();
    let forged_r = common::eval_pack(pack, forged_build, &[ColdRes]);
    common::assert_reason(&forged_r, "unverified_socket_grants");
    common::approx(forged_r.metrics[&ColdRes], -60.);

    // 4. Forged same-item_class redirect on rare Vile Robe fails closed at import time before
    //    mutating socketed rune values.
    let forged_redirect_wg = r#"{
      "format": "wegame",
      "version": 1,
      "role": { "level": 90, "class_name": "女巫" },
      "equipments": [
        {
          "inventoryId": "BodyArmour",
          "baseType": "邪恶束衣",
          "frameType": 2,
          "properties": [{ "type": 18, "values": [["500", 1]] }],
          "socketedItems": [{ "baseType": "阿兹卡帕的灵核" }],
          "runeMods": ["被击败的敌人掉落的金币数量提高 10%"],
          "explicitMods": [
            { "description": "镶嵌的[SoulCore|灵核]效果提高 100%" },
            { "description": "该物品如同手部装备一样从镶嵌的[SoulCore|灵核]中获得加成" }
          ]
        }
      ],
      "talent_tree": { "hashes": [] },
      "skills": []
    }"#;
    let redirect_imp = import_wegame_json(forged_redirect_wg, pack, Some(zh), decoder).unwrap();
    assert!(
        redirect_imp
            .build
            .import_unsupported
            .iter()
            .any(|u| u.reason == "unverified_socket_grants"),
        "{:?}",
        redirect_imp.build.import_unsupported
    );
    let gold_slot = redirect_imp
        .build
        .packets
        .iter()
        .flat_map(|p| &p.slots)
        .find(|s| s.stat_id == "gold_+%_from_enemies")
        .expect("forged WeGame rune slot preserved unmutated");
    common::approx(gold_slot.value, 10.);

    // 5. Mixing WeGame chest (`wg_item:*`) and UI chest (`ui_slot:bodyarmour`) augment packets on
    //    the same physical Body Armour slot fails closed without granting or doubling Fox + Hawk ColdRes.
    let mut mixed_wg_ui = imp.build.clone();
    let ui_fox_hawk: pobr_core::Augments =
        serde_json::from_str(r#"{"names":["Fox Idol","Hawk Idol"],"idol_bonded":true}"#).unwrap();
    mixed_wg_ui.packets.push(pobr_core::SourcePacket {
        domain: pobr_core::SourceDomain::Clipboard {
            locale: pobr_core::LocaleCode::En,
            slot: pobr_core::SlotKind::Armour,
        },
        provenance: pobr_core::Provenance {
            entity_id: "Metadata/Items/Armours/BodyArmours/FourBodyInt3Endgame".into(),
            augments: Some(Box::new(ui_fox_hawk)),
            mod_tags: Some("".into()),
            ..Default::default()
        },
        ..common::item_pkt("ui_slot:bodyarmour", pobr_core::SlotKind::Armour, &[])
    });
    let r_mixed_wg_ui = common::eval_pack(pack, mixed_wg_ui, &[ColdRes]);
    assert!(!r_mixed_wg_ui.complete);
    common::assert_reason(&r_mixed_wg_ui, "unverified_socket_grants");
    common::approx(r_mixed_wg_ui.metrics[&ColdRes], -60.);

    // 6. `献祭盛装` (`Sacrificial Regalia`) with missing `frameType` (`unique: None`) rejects
    //    Atziri's Splendour redirect and preserves `10%` gold unmutated, whereas explicit
    //    `frameType: 3` (`unique: Some(true)`) scales `10% -> 20%` and evaluates `complete == true`
    //    across JSON round-trip.
    let make_regalia_wg = |frame_field: &str| {
        format!(
            r#"{{
              "format": "wegame",
              "version": 1,
              "role": {{ "level": 90, "class_name": "女巫" }},
              "equipments": [
                {{
                  "inventoryId": "BodyArmour",
                  "baseType": "献祭盛装"{frame_field},
                  "properties": [{{ "type": 18, "values": [["700", 1]] }}],
                  "socketedItems": [{{ "baseType": "阿兹卡帕的灵核" }}],
                  "runeMods": ["被击败的敌人掉落的金币数量提高 10%"],
                  "explicitMods": [
                    {{ "description": "镶嵌的[SoulCore|灵核]效果提高 100%" }},
                    {{ "description": "该物品如同手部装备一样从镶嵌的[SoulCore|灵核]中获得加成" }}
                  ]
                }}
              ],
              "talent_tree": {{ "hashes": [] }},
              "skills": []
            }}"#
        )
    };
    let missing_ft_imp = import_wegame_json(&make_regalia_wg(""), pack, Some(zh), decoder).unwrap();
    assert!(
        missing_ft_imp
            .build
            .import_unsupported
            .iter()
            .any(|u| u.reason == "unverified_socket_grants"),
        "{:?}",
        missing_ft_imp.build.import_unsupported
    );
    let unmutated_gold = missing_ft_imp
        .build
        .packets
        .iter()
        .flat_map(|p| &p.slots)
        .find(|s| s.stat_id == "gold_+%_from_enemies")
        .expect("missing-frameType rune slot preserved unmutated");
    common::approx(unmutated_gold.value, 10.);
    let r_missing_ft = common::eval_pack(pack, missing_ft_imp.build, &[MaxEs]);
    assert!(!r_missing_ft.complete);
    common::assert_reason(&r_missing_ft, "unverified_socket_grants");

    let unique_ft_imp = import_wegame_json(
        &make_regalia_wg(r#", "frameType": 3"#),
        pack,
        Some(zh),
        decoder,
    )
    .unwrap();
    assert!(
        unique_ft_imp.build.import_unsupported.is_empty(),
        "{:?}",
        unique_ft_imp.build.import_unsupported
    );
    let scaled_gold = unique_ft_imp
        .build
        .packets
        .iter()
        .flat_map(|p| &p.slots)
        .find(|s| s.stat_id == "gold_+%_from_enemies")
        .expect("unique Atziri's Splendour scaled gold slot");
    common::approx(scaled_gold.value, 20.);
    let unique_ft_rt: pobr_core::BuildSpec =
        serde_json::from_str(&serde_json::to_string(&unique_ft_imp.build).unwrap()).unwrap();
    common::checked(common::eval_pack(pack, unique_ft_rt, &[MaxEs]));

    // 7. All-consumed unique `华饰之盔` (`The Bringer of Rain`, `frameType: 3`) preserves
    //    `unique: Some(true)` on its empty augment marker packet, while missing `frameType` rejects.
    let make_bor_wg = |frame_field: &str| {
        format!(
            r#"{{
              "format": "wegame",
              "version": 1,
              "role": {{ "level": 90, "class_name": "战士" }},
              "equipments": [
                {{
                  "inventoryId": "Helm",
                  "baseType": "华饰之盔"{frame_field},
                  "properties": [{{ "type": 16, "values": [["600", 1]] }}],
                  "socketedItems": [
                    {{ "baseType": "狐狸雕像" }},
                    {{ "baseType": "鹰隼雕像" }}
                  ],
                  "runeMods": [
                    "[Deflect|偏转值]提高 10%",
                    "纽带：所有技能宝石品质 +5%",
                    "纽带：冰霜抗性 +12%",
                    "镶嵌在该物品上的其他[Idol|雕像]获得其自身的[ShamanOnlyMods|绑定]词缀的强化效果"
                  ],
                  "explicitMods": [
                    {{ "description": "此物品可作为胸甲获得镶嵌物的加成" }}
                  ]
                }}
              ],
              "talent_tree": {{ "hashes": [] }},
              "skills": []
            }}"#
        )
    };
    let bor_none_wg = import_wegame_json(&make_bor_wg(""), pack, Some(zh), decoder).unwrap();
    assert!(
        bor_none_wg
            .build
            .import_unsupported
            .iter()
            .any(|u| u.reason == "unverified_socket_grants"),
        "{:?}",
        bor_none_wg.build.import_unsupported
    );
    let r_bor_none = common::eval_pack(pack, bor_none_wg.build, &[ColdRes]);
    assert!(!r_bor_none.complete);
    common::assert_reason(&r_bor_none, "unverified_socket_grants");
    common::approx(r_bor_none.metrics[&ColdRes], -60.);

    let bor_unique_wg =
        import_wegame_json(&make_bor_wg(r#", "frameType": 3"#), pack, Some(zh), decoder).unwrap();
    assert!(
        bor_unique_wg.build.import_unsupported.is_empty(),
        "{:?}",
        bor_unique_wg.build.import_unsupported
    );
    let r_bor_unique = common::checked(common::eval_pack(pack, bor_unique_wg.build, &[ColdRes]));
    common::approx(r_bor_unique.metrics[&ColdRes], -60. + 12.);

    // With Fox-Idol-only all-consumed lines, the empty marker packet preserves `unique: Some(true)`.
    let bor_fox_only_wg = r#"{
      "format": "wegame",
      "version": 1,
      "role": { "level": 90, "class_name": "战士" },
      "equipments": [
        {
          "inventoryId": "Helm",
          "baseType": "华饰之盔",
          "frameType": 3,
          "properties": [{ "type": 16, "values": [["600", 1]] }],
          "socketedItems": [{ "baseType": "狐狸雕像" }],
          "runeMods": [
            "纽带：所有技能宝石品质 +5%",
            "镶嵌在该物品上的其他[Idol|雕像]获得其自身的[ShamanOnlyMods|绑定]词缀的强化效果"
          ],
          "explicitMods": [
            { "description": "此物品可作为胸甲获得镶嵌物的加成" }
          ]
        }
      ],
      "talent_tree": { "hashes": [] },
      "skills": []
    }"#;
    let bor_empty_wg = import_wegame_json(bor_fox_only_wg, pack, Some(zh), decoder).unwrap();
    assert!(
        bor_empty_wg.build.import_unsupported.is_empty(),
        "{:?}",
        bor_empty_wg.build.import_unsupported
    );
    let wg_marker = bor_empty_wg
        .build
        .packets
        .iter()
        .find(|p| p.provenance.augments.is_some())
        .expect("WeGame empty augment marker preserved");
    assert!(wg_marker.slots.is_empty());
    assert_eq!(wg_marker.provenance.unique, Some(true));
    let bor_empty_wg_rt: pobr_core::BuildSpec =
        serde_json::from_str(&serde_json::to_string(&bor_empty_wg.build).unwrap()).unwrap();
    common::checked(common::eval_pack(pack, bor_empty_wg_rt, &[ColdRes]));
}

#[test]
fn wegame_non_sceptre_weapon_spirit_and_soul_core_scaling() {
    let (pack, zh, decoder) = &*DATA;

    // 1. Striking Spear implicit `+20 [Spirit|精魂]` resolves globally on WeGame import.
    let spear = r#"{
      "format": "wegame",
      "version": 1,
      "role": { "level": 90, "class_name": "骑士" },
      "equipments": [
        {
          "inventoryId": "Weapon",
          "baseType": "精标长矛",
          "frameType": 2,
          "implicitMods": ["+20 [Spirit|精魂]"],
          "explicitMods": []
        }
      ],
      "talent_tree": { "hashes": [] },
      "skills": []
    }"#;
    let spear_imp = import_wegame_json(spear, pack, Some(zh), decoder).unwrap();
    assert_eq!(
        spear_imp.summary.unmatched_item_lines, 0,
        "{:?}",
        spear_imp.build.import_unsupported
    );
    let spear_rep = common::checked(common::eval_pack(pack, spear_imp.build, &[Spirit]));
    common::approx(spear_rep.metrics[&Spirit], 20.);

    // 2. Giant Maul + Soul Core of Azcapa: unscaled yields 15, scaled (+100% Soul Core effect)
    //    yields 30 for both raw (`+15`) and pre-scaled (`+30`) displayed rune lines.
    for (explicit, rune, expected) in [
        ("", "+15 [Spirit|精魂]", 15.),
        (
            r#""镶嵌的[SoulCore|灵核]效果提高 100%""#,
            "+15 [Spirit|精魂]",
            30.,
        ),
        (
            r#""镶嵌的[SoulCore|灵核]效果提高 100%""#,
            "+30 [Spirit|精魂]",
            30.,
        ),
    ] {
        let maul = format!(
            r#"{{
              "format": "wegame",
              "version": 1,
              "role": {{ "level": 90, "class_name": "骑士" }},
              "equipments": [
                {{
                  "inventoryId": "Weapon",
                  "baseType": "伟岸巨锤",
                  "frameType": 2,
                  "socketedItems": [{{ "baseType": "阿兹卡帕的灵核" }}],
                  "runeMods": ["{rune}"],
                  "explicitMods": [{explicit}]
                }}
              ],
              "talent_tree": {{ "hashes": [] }},
              "skills": []
            }}"#
        );
        let imp = import_wegame_json(&maul, pack, Some(zh), decoder).unwrap();
        assert_eq!(
            imp.summary.unmatched_item_lines, 0,
            "{:?}",
            imp.build.import_unsupported
        );
        let rep = common::checked(common::eval_pack(pack, imp.build, &[Spirit]));
        common::approx(rep.metrics[&Spirit], expected);
    }
}

#[test]
fn wegame_runeseekers_call_legacy_and_empty_socket_effect_controls() {
    use pobr_core::ConditionKey;

    let (pack, zh, decoder) = &*DATA;

    // 1. Live-client Runeseeker's Call (`符文猎手的呼唤`) with explicit +100% rune effect,
    //    `符文猎手的呼唤之遗产` (+65% unscalable in runeMods), 2x Perfect Desert Rune (94%),
    //    Perfect Iron Rune (159%), Assandra's Rune of Wisdom (+2), and socketed skill gem `群星召唤`.
    let weapon_wg = r#"{
      "format": "wegame",
      "version": 1,
      "role": { "level": 90, "class_name": "德鲁伊" },
      "equipments": [
        {
          "inventoryId": "Weapon",
          "name": "符文猎手的呼唤",
          "baseType": "符文师匠符文之叉",
          "frameType": 3,
          "socketedItems": [
            { "baseType": "女巫阿桑德拉的智慧符文" },
            { "baseType": "完美沙漠符文" },
            { "baseType": "完美钢铁符文" },
            { "baseType": "完美沙漠符文" },
            { "baseType": "符文猎手的呼唤之遗产" },
            { "baseType": "群星召唤" }
          ],
          "explicitMods": [
            { "description": "该物品仅能镶嵌[Rune|符文]" },
            { "description": "镶嵌的[Rune|符文]效果提高 100%" }
          ],
          "runeMods": [
            "镶嵌的[Rune|符文]效果提高 65%",
            "[Gain|获得]等同于94%伤害的额外[Fire|火焰]伤害",
            "[Spell|法术]伤害提高 159%",
            "所有[Spell|法术]技能等级 +2",
            "[ShamanOnlyMods|羁绊]： +265 魔力上限",
            "[ShamanOnlyMods|羁绊]： [Ignite|点燃][BuffMagnitude|强度]提高 158%",
            "[ShamanOnlyMods|羁绊]： [Archon|执政官]间隔期的消减速度加快 79%",
            "[ShamanOnlyMods|羁绊]： [Immobilised|不可移动]积蓄提高 39%"
          ]
        }
      ],
      "talent_tree": { "hashes": [] },
      "skills": []
    }"#;
    let mut imp = import_wegame_json(weapon_wg, pack, Some(zh), decoder).unwrap();
    assert!(
        imp.build.import_unsupported.is_empty(),
        "{:?}",
        imp.build.import_unsupported
    );
    let aug = imp
        .build
        .packets
        .iter()
        .find_map(|p| p.provenance.augments.as_ref())
        .expect("Runeseeker's Call must preserve augment provenance");
    assert_eq!(aug.names.len(), 5);
    assert!(
        !imp.build
            .packets
            .iter()
            .flat_map(|p| &p.slots)
            .any(|s| s.stat_id == "local_rune_effect_+%")
    );
    imp.build.skill_level = Some(common::level_20("SparkPlayer"));
    let base_r = common::checked(common::eval_pack(pack, imp.build.clone(), &[MaxMana]));
    // JSON round-trip with Bonded enabled must add exact +265 Mana once (never double-adding +65%).
    let mut bonded_rt: pobr_core::BuildSpec =
        serde_json::from_str(&serde_json::to_string(&imp.build).unwrap()).unwrap();
    bonded_rt.scenario.conditions.insert(ConditionKey::Bonded);
    let bonded_r = common::checked(common::eval_pack(pack, bonded_rt, &[MaxMana]));
    common::approx(bonded_r.metrics[&MaxMana] - base_r.metrics[&MaxMana], 265.);

    // 2. Empty-socket Darkness Enthroned (`夜临`) strips both +75% augment effect and as-if redirect.
    let empty_belt_wg = r#"{
      "format": "wegame",
      "version": 1,
      "role": { "level": 90, "class_name": "女巫" },
      "equipments": [
        {
          "inventoryId": "Belt",
          "name": "夜临",
          "baseType": "精致腰带",
          "frameType": 3,
          "socketedItems": [],
          "explicitMods": [
            { "description": "镶嵌的[Augment|增幅器]物品效果提高 75%" },
            { "description": "此物品可作为手套获得镶嵌物的加成" }
          ]
        }
      ],
      "talent_tree": { "hashes": [] },
      "skills": []
    }"#;
    let belt_imp = import_wegame_json(empty_belt_wg, pack, Some(zh), decoder).unwrap();
    assert!(belt_imp.build.import_unsupported.is_empty());
    common::checked(common::eval_pack(pack, belt_imp.build, &[MaxLife]));

    // 3. Wrongly scaled +130% in runeMods for 1x Legacy fails closed with unverified_socket_grants.
    let bad_wg = weapon_wg.replace(
        "镶嵌的[Rune|符文]效果提高 65%",
        "镶嵌的[Rune|符文]效果提高 130%",
    );
    let bad_imp = import_wegame_json(&bad_wg, pack, Some(zh), decoder).unwrap();
    let bad_r = common::eval_pack(pack, bad_imp.build, &[MaxMana]);
    common::assert_reason(&bad_r, "unverified_socket_grants");
}

#[test]
fn wegame_1_0_ascendancies_slots_runic_ward_chakra_and_mages_legacy() {
    let (pack, zh, decoder) = &*DATA;

    // 1. Spirit Walker (Huntress) and Assassin (Shadow) resolve in both EN and zh-CN.
    for (raw_name, exp_class, exp_asc) in [
        ("Spirit Walker", "Huntress", "Spirit Walker"),
        ("灵魂行者", "Huntress", "Spirit Walker"),
        ("Assassin", "Shadow", "Assassin"),
        ("刺客", "Shadow", "Assassin"),
    ] {
        let json = serde_json::json!({
            "format": "wegame",
            "version": 1,
            "role": { "level": 90, "class_name": raw_name },
            "equipments": [],
            "talent_tree": { "hashes": [] },
            "skills": []
        });
        let imp = import_wegame_json(&json.to_string(), pack, Some(zh), decoder).unwrap();
        assert_eq!(imp.summary.class_name, exp_class);
        assert_eq!(imp.summary.ascendancy_name, exp_asc);
    }

    // 2. Vaal Limbs (IncursionArm/Leg), AssassinCoins (gated on Prospero's Blade 1053),
    //    Chakra runes (gated on Runic Meridians 39552), RunicRare/RunicUnique (frameType 13/14),
    //    Ward (properties.type == 54), and Mage's Legacy duplicate scaling.
    let make_build = |hashes: &[u32]| {
        serde_json::json!({
            "format": "wegame",
            "version": 1,
            "role": { "level": 90, "class_name": "Assassin" },
            "equipments": [
                {
                    "inventoryId": "Helm",
                    "baseType": "符文隐秘之冠",
                    "frameType": 14,
                    "frameTypeId": "RunicUnique",
                    "rarity": "Unique",
                    "properties": [{ "type": 54, "name": "[Ward|符文结界]", "values": [["390", 1]] }],
                    "explicitMods": [{ "description": "[Resistances|冰霜抗性] +20%" }]
                },
                {
                    "inventoryId": "Boots",
                    "baseType": "符文捷足便鞋",
                    "frameType": 13,
                    "frameTypeId": "RunicRare",
                    "rarity": "Rare",
                    "properties": [{ "type": 54, "name": "[Ward|符文结界]", "values": [["210", 1]] }],
                    "explicitMods": [{ "description": "[Resistances|闪电抗性] +15%" }]
                },
                {
                    "inventoryId": "Belt",
                    "baseType": "重革腰带",
                    "frameType": 3,
                    "explicitMods": [
                        { "description": "[LegacyOfQuicksilver|水银] 继承" },
                        { "description": "[LegacyOfQuicksilver|水银] 继承" },
                        { "description": "[LegacyOfRuby|红玉] 继承" },
                        { "description": "你每拥有一个重复的[MagesLegacy|法师遗产]，所有[MagesLegacy|法师遗产]效果提高 50%" }
                    ]
                },
                {
                    "inventoryId": "IncursionArmLeft",
                    "baseType": "强袭之臂",
                    "frameType": 0,
                    "implicitMods": [{ "description": "[Attack|攻击]速度提高 9%" }]
                },
                {
                    "inventoryId": "IncursionLegLeft",
                    "baseType": "闪避之腿",
                    "frameType": 0,
                    "implicitMods": [{ "description": "[Evasion|闪避值]提高 27%" }]
                },
                {
                    "inventoryId": "AssassinCoins",
                    "x": 0,
                    "baseType": "普洛斯彼罗的硬币",
                    "frameType": 1,
                    "explicitMods": [{ "description": "[Resistances|火焰抗性] +12%" }]
                },
                {
                    "inventoryId": "Chakra",
                    "x": 4,
                    "baseType": "法瑞尔的追逐符文",
                    "frameType": 5,
                    "frameTypeId": "Currency",
                    "explicitMods": ["鞋子: 移动速度提高 5%"]
                }
            ],
            "talent_tree": { "hashes": hashes },
            "skills": []
        })
        .to_string()
    };

    // Without passive gates: Chakra & AssassinCoins stay inactive, 0 unmatched lines.
    let gated = import_wegame_json(&make_build(&[]), pack, Some(zh), decoder).unwrap();
    assert_eq!(
        gated.summary.unmatched_item_lines, 0,
        "{:?}",
        gated.build.import_unsupported
    );
    assert_eq!(
        gated.build.rune_slots,
        vec![("Boots Rune #1".into(), "Farrul's Rune of the Chase".into())]
    );
    let helm_pkt = gated
        .build
        .packets
        .iter()
        .find(|p| p.instance_id.0.contains(":Helm:"))
        .expect("RunicUnique helm packet");
    assert_eq!(helm_pkt.provenance.unique, Some(true));
    let boots_pkt = gated
        .build
        .packets
        .iter()
        .find(|p| p.instance_id.0.contains(":Boots:"))
        .expect("RunicRare boots packet");
    assert_eq!(boots_pkt.provenance.unique, Some(false));

    let rep_gated = common::checked(common::eval_pack(
        pack,
        gated.build,
        &[
            MaxWard,
            FireRes,
            ColdRes,
            LightningRes,
            MovementSpeed,
            Evasion,
        ],
    ));
    // 390 (RunicUnique helm) + 210 (RunicRare boots) = 600 Ward.
    common::approx(rep_gated.metrics[&MaxWard], 600.);
    // Legacy of Ruby scaled 1.5x -> +90% FireRes (cap 75+7=82, -60 penalty -> 30).
    common::approx(rep_gated.metrics[&FireRes], 30.);
    common::approx(rep_gated.metrics[&ColdRes], -40.);
    common::approx(rep_gated.metrics[&LightningRes], -45.);
    // Legacy of Quicksilver scaled 1.5x -> +45% MoveSpeed (no Chakra +5% yet).
    common::approx(rep_gated.metrics[&MovementSpeed], 145.);
    // IncursionLegLeft (+27% Evasion) on Shadow base evasion (7).
    assert!(rep_gated.metrics[&Evasion] > 7.);

    // With Prospero's Blade (1053) + Runic Meridians (39552): Coin (+12 FireRes) and Chakra (+5% MS) activate.
    let unlocked =
        import_wegame_json(&make_build(&[1053, 39552]), pack, Some(zh), decoder).unwrap();
    assert_eq!(
        unlocked.summary.unmatched_item_lines, 0,
        "{:?}",
        unlocked.build.import_unsupported
    );
    let rep_unlocked = common::checked(common::eval_pack(
        pack,
        unlocked.build,
        &[FireRes, MovementSpeed],
    ));
    common::approx(rep_unlocked.metrics[&FireRes], 42.);
    common::approx(rep_unlocked.metrics[&MovementSpeed], 150.);
}

#[test]
fn wegame_1_0_tree_jewel_sinister_rarity_radius_grants_and_noncombat_lines() {
    let (pack, zh, decoder) = &*DATA;

    // 1. Voices in PassiveJewel_3 (41263) unlocks Sinister sockets PassiveJewel_25 (62152) and
    //    PassiveJewel_26 (26178): rare jewel (rarity: 2) succeeds, unique jewel (rarity: 3) fails closed.
    let make_sinister = |sinister_rarity: u32| {
        serde_json::json!({
            "format": "wegame",
            "version": 1,
            "role": { "level": 90, "class_name": "战士" },
            "equipments": [],
            "talent_tree": { "hashes": [41263] },
            "jewel_data": [
                {
                    "socket_id": "PassiveJewel_3",
                    "jewel": {
                        "name": "蓝宝石",
                        "display_name": "天神之音",
                        "rarity": 3,
                        "mod_descriptions": [
                            { "type": 0, "values": ["配置 2 个[SinisterJewelSockets|恶劣之][Jewel|珠宝]插槽"] }
                        ]
                    }
                },
                {
                    "socket_id": "PassiveJewel_25",
                    "jewel": {
                        "name": "红玉",
                        "display_name": "测试红玉",
                        "rarity": sinister_rarity,
                        "mod_descriptions": [
                            { "type": 0, "values": ["[Resistances|火焰抗性] +10%"] }
                        ]
                    }
                }
            ],
            "skills": []
        })
        .to_string()
    };
    let rare_sinister = import_wegame_json(&make_sinister(2), pack, Some(zh), decoder).unwrap();
    let rep_rare = common::checked(common::eval_pack(pack, rare_sinister.build, &[FireRes]));
    common::approx(rep_rare.metrics[&FireRes], -50.);

    let unique_sinister = import_wegame_json(&make_sinister(3), pack, Some(zh), decoder).unwrap();
    let rep_unique = common::eval_pack(pack, unique_sinister.build, &[FireRes]);
    assert!(!rep_unique.complete);
    common::assert_reason(&rep_unique, "invalid_sinister_jewel");
    common::approx(rep_unique.metrics[&FireRes], -60.);

    // 2. Radius jewel grants from `talent_tree.jewel_data` (Small=840 hits 42103 only;
    //    upgrading to Medium=966 hits both 42103 and 22817), plus multiline From Nothing
    //    and Controlled Metamorphosis ring exclusion.
    let baseline = serde_json::json!({
        "format": "wegame",
        "version": 1,
        "role": { "level": 90, "class_name": "游侠" },
        "equipments": [],
        "talent_tree": { "hashes": [41263, 42103, 22817] },
        "jewel_data": [],
        "skills": []
    });
    let base_imp = import_wegame_json(&baseline.to_string(), pack, Some(zh), decoder).unwrap();
    let base_life =
        common::checked(common::eval_pack(pack, base_imp.build, &[MaxLife])).metrics[&MaxLife];

    let make_radius = |radius: u32, extra_mod: Option<&str>| {
        let mut mods = vec!["范围内的核心天赋同时提供 +10 [Strength|力量]"];
        if let Some(m) = extra_mod {
            mods.push(m);
        }
        serde_json::json!({
            "format": "wegame",
            "version": 1,
            "role": { "level": 90, "class_name": "游侠" },
            "equipments": [],
            "talent_tree": {
                "hashes": [41263, 42103, 22817],
                "jewel_data": {
                    "3": { "radius": radius, "type": "JewelRadiusDiamond" }
                }
            },
            "jewel_data": [{
                "socket_id": "PassiveJewel_3",
                "jewel": {
                    "name": "宝钻",
                    "display_name": "抗衡黑暗",
                    "rarity": 3,
                    "mod_descriptions": [{ "type": 0, "values": mods }]
                }
            }],
            "skills": []
        })
        .to_string()
    };

    // Small radius (840): 1 notable in radius (42103) -> +10 Str -> +20 MaxLife.
    let small_imp = import_wegame_json(&make_radius(840, None), pack, Some(zh), decoder).unwrap();
    assert_eq!(
        small_imp.summary.unmatched_item_lines, 0,
        "{:?}",
        small_imp.build.import_unsupported
    );
    assert!(small_imp.build.unique_radius_jewel_sockets.contains(&41263));
    let small_life =
        common::checked(common::eval_pack(pack, small_imp.build, &[MaxLife])).metrics[&MaxLife];
    common::approx(small_life - base_life, 20.);

    // Upgraded to Medium (966): 2 notables in radius (42103 + 22817) -> +20 Str -> +40 MaxLife.
    let med_imp = import_wegame_json(
        &make_radius(840, Some("将范围升级为中型")),
        pack,
        Some(zh),
        decoder,
    )
    .unwrap();
    assert_eq!(
        med_imp.summary.unmatched_item_lines, 0,
        "{:?}",
        med_imp.build.import_unsupported
    );
    let med_life =
        common::checked(common::eval_pack(pack, med_imp.build, &[MaxLife])).metrics[&MaxLife];
    common::approx(med_life - base_life, 40.);

    // 3. Multiline From Nothing and Controlled Metamorphosis allocation lines skip cleanly,
    //    and ring jewels (`radiusMin` present) do not emit radius grants.
    let noncombat = serde_json::json!({
        "format": "wegame",
        "version": 1,
        "role": { "level": 90, "class_name": "游侠" },
        "equipments": [],
        "talent_tree": {
            "hashes": [41263],
            "jewel_data": {
                "3": { "radius": 1302, "radiusMin": 1050, "type": "JewelDiamond" }
            }
        },
        "jewel_data": [{
            "socket_id": "PassiveJewel_3",
            "jewel": {
                "name": "宝钻",
                "display_name": "测试珠宝",
                "rarity": 3,
                "mod_descriptions": [{
                    "type": 0,
                    "values": [
                        "[passive_keystone_heartstopper|凝心者]范围内的天赋可以在\n未连结至天赋树的情况下配置",
                        "未连结至天赋树的技能，仍然可以在范围内配置"
                    ]
                }]
            }
        }],
        "skills": []
    });
    let nc_imp = import_wegame_json(&noncombat.to_string(), pack, Some(zh), decoder).unwrap();
    assert_eq!(
        nc_imp.summary.unmatched_item_lines, 0,
        "{:?}",
        nc_imp.build.import_unsupported
    );
    assert!(nc_imp.build.radius_jewel_grants.is_empty());

    // Each allocated Grand Spectrum counts once regardless of the localized display name.
    let jewel = |slot: u32, name: &str, line: &str| {
        serde_json::json!({
            "socket_id": format!("PassiveJewel_{slot}"),
            "jewel": {"name": name, "display_name": "聚光之石", "rarity": 3,
                      "mod_descriptions": [{"type": 0, "values": [line]}]},
        })
    };
    let ruby = "每块聚光之石使生命上限提高 2%";
    let spectrum_and_charms = serde_json::json!({
        "format": "wegame", "version": 1,
        "role": { "level": 90, "class_name": "游侠" },
        "equipments": [
            {"inventoryId": "Helm", "typeLine": "猎者兜帽", "frameType": 3,
             "explicitMods": [{"description": "每有一个[Charm|咒符]，+46 生命上限"}]},
            {"inventoryId": "Amulet", "typeLine": "日曜项链", "frameType": 2,
             "implicitMods": [{"description": "+50 [Spirit|精魂]"}]},
            {"inventoryId": "Flask", "typeLine": "真银咒符", "frameType": 1, "x": 2},
            {"inventoryId": "Flask", "typeLine": "抗毒咒符", "frameType": 1, "x": 3},
            {"inventoryId": "Flask", "typeLine": "终极生命药剂", "frameType": 1, "x": 0}
        ],
        "talent_tree": {"hashes": [41263, 28475]},
        "jewel_data": [
            jewel(3, "红玉", ruby),
            jewel(7, "绿宝石", "每个镶嵌的聚光之石使[Spirit|精魂]提高 2%"),
            jewel(0, "红玉", ruby)
        ]
    });
    let gs_imp =
        import_wegame_json(&spectrum_and_charms.to_string(), pack, Some(zh), decoder).unwrap();
    assert_eq!(
        gs_imp.summary.unmatched_item_lines, 0,
        "{:?}",
        gs_imp.build.import_unsupported
    );
    let mut sess = Session::open_with_pack(gs_imp.build, pack.clone()).unwrap();
    let rep2 = common::checked(sess.eval(&[MaxLife, Spirit]));
    // 2 equipped charms -> +92 flat life; 2 active Grand Spectrums (unallocated PassiveJewel_0 excluded) -> +4% life and +4% spirit.
    common::approx(rep2.metrics[&MaxLife], (base_life + 92.) * 1.04);
    common::approx(rep2.metrics[&Spirit], 50. * 1.04);

    // Removing the Emerald Grand Spectrum in PassiveJewel_7 (28475) drops count from 2 -> 1 (+2% life, +0% spirit).
    sess.apply_patch(&pobr_core::BuildPatch::RemoveJewel { graph_id: 28475 });
    let rep1 = common::checked(sess.eval(&[MaxLife, Spirit]));
    common::approx(rep1.metrics[&MaxLife], (base_life + 92.) * 1.02);
    common::approx(rep1.metrics[&Spirit], 50.);

    // A WeGame skill_override targeting a decorative mastery node must fail closed
    // instead of falling back to text-decoding bonus stats.
    let mastery_ov = serde_json::json!({
        "format": "wegame",
        "version": 1,
        "role": { "level": 90, "class_name": "游侠" },
        "equipments": [],
        "talent_tree": {
            "hashes": [],
            "skill_overrides": {
                "50540": {
                    "name": "Curse Mastery",
                    "stats": ["+50 生命上限"]
                }
            }
        },
        "skills": []
    });
    let mov_imp = import_wegame_json(&mastery_ov.to_string(), pack, Some(zh), decoder).unwrap();
    assert!(
        mov_imp
            .build
            .import_unsupported
            .iter()
            .any(|u| u.reason == "unallocatable_passive"),
        "{:?}",
        mov_imp.build.import_unsupported
    );
    assert!(
        mov_imp.build.packets.is_empty(),
        "decorative mastery skill_override must not emit fallback packets: {:?}",
        mov_imp.build.packets
    );
}

#[test]
fn wegame_tree_jewel_overrides_preserve_independent_rolls_and_keyword_identity() {
    let (pack, cn, _) = &*DATA;
    let decoder =
        ClipboardDecoder::from_pack_with_locales(pack, &[cn, common::locale(LocaleCode::ZhTw)])
            .unwrap();
    let import = |base: &str, lines: &[&str]| {
        let input = serde_json::json!({
            "format": "wegame", "version": 1,
            "role": { "level": 90, "class_name": "游侠" },
            "talent_tree": { "hashes": [41263] },
            "jewel_data": [{
                "socket_id": "PassiveJewel_3",
                "jewel": { "name": base, "rarity": 3, "mod_descriptions": [{ "values": lines }] }
            }]
        });
        import_wegame_json(&input.to_string(), pack, Some(cn), &decoder).unwrap()
    };
    let eval = |lines: &[&str]| {
        let imp = import("宝钻", lines);
        assert!(imp.build.import_unsupported.is_empty());
        common::checked(common::eval_pack(pack, imp.build, &[MaxLife])).metrics[&MaxLife]
    };
    let base_life = eval(&[]);
    let first = "一个被抑制的核心天赋技能变为 [AbyssJewelHistoricOverrideNotable_T_T_21|守魂者]";
    let second = "一个被抑制的核心天赋技能变为 [AbyssJewelHistoricOverrideNotable_T_T_16|强化暗影]";
    let third = "一个被抑制的核心天赋技能变为 [AbyssJewelHistoricOverrideNotable_T_T_24|弑君者]";
    let fourth = "一个被抑制的核心天赋技能变为 [AbyssJewelHistoricOverrideNotable_T_T_25|重创之血]";
    for (lines, expected) in [
        ([first, second], [46501., 58943.]),
        ([third, fourth], [64435., 12628.]),
        (
            [
                "一个被抑制的核心天赋技能变为 守魂者",
                "One Conquered Notable Passive Skill becomes Twice Bled",
            ],
            [46501., 12628.],
        ),
    ] {
        let imp = import(
            "永恒珠宝",
            &["[Historic|史实]", lines[0], lines[1], "+10 [Strength|力量]"],
        );
        assert_eq!(imp.summary.unmatched_item_lines, 0);
        let rep = common::eval_pack(pack, imp.build, &[MaxLife]);
        assert!(!rep.complete);
        assert!(rep.coverage_gate.unsupported.is_empty());
        assert_eq!(rep.coverage_gate.excluded.len(), 2);
        for (i, entry) in rep.coverage_gate.excluded.iter().enumerate() {
            assert_eq!(entry.reason, "unmodeled_alternate_tree");
            assert_eq!(entry.instance_id.0, "wg_tree_jewel:41263:local");
            assert_eq!(
                entry.stat_id,
                format!(
                    "local_historic_jewel_override_1_conquored_notable_to_passive_hash_{}",
                    i + 1
                )
            );
            common::approx(entry.value, expected[i]);
        }
        common::approx(rep.metrics[&MaxLife], base_life + 20.);
    }
    assert_eq!(
        import("永恒珠宝", &[first, second, third])
            .summary
            .unmatched_item_lines,
        1
    );
    let ring = serde_json::json!({"format":"wegame","version":1,"role":{"level":90,"class_name":"游侠"},
        "equipments":[{"inventoryId":"Ring","baseType":"金光戒指","frameType":2,"explicitMods":[first]}]});
    let ring = import_wegame_json(&ring.to_string(), pack, Some(cn), &decoder).unwrap();
    assert_eq!(ring.summary.unmatched_item_lines, 1);

    let flesh = ["生命上限总降 18%", "[WitheringDisintegration|凋零崩解]"];
    assert_eq!(
        import("宝钻", &flesh).build.socketed_jewel_anoints,
        [(41263, vec![59451])]
    );
    common::approx(eval(&flesh), base_life * 0.82);
    for line in [
        "所有召唤灵体技能等级 +3",
        "+3 to Level of all Summon Spectre Skills",
        "全部召喚幽魂技能+3等級",
    ] {
        let imp = import("宝钻", &[line, "+10 [Strength|力量]"]);
        assert_eq!(imp.summary.unmatched_item_lines, 0);
        let slots = &imp.build.socketed_jewels[0].1[0].slots;
        assert_eq!(slots.len(), 3);
        assert_eq!(
            slots[0].stat_id,
            "unique_jewel_specific_skill_level_+_level"
        );
        common::approx(slots[0].value, 3.);
        assert_eq!(
            slots[1].stat_id,
            "unique_jewel_specific_skill_level_+_skill"
        );
        assert_eq!(
            pack.specific_gems[&(slots[1].value as u16)],
            "Metadata/Items/Gems/SkillGemSummonSpectre"
        );
        let mut unrelated = imp.build.clone();
        unrelated.skill_level = Some(("ArcPlayer".into(), 10));
        let r = common::checked(common::eval_pack(
            pack,
            unrelated,
            &[MaxLife, MainHandAvgHit],
        ));
        common::approx(r.metrics[&MaxLife], base_life + 20.);
        let mut reference = import("宝钻", &["+10 [Strength|力量]"]).build;
        reference.skill_level = Some(("ArcPlayer".into(), 10));
        let arc = common::checked(common::eval_pack(
            pack,
            reference.clone(),
            &[MainHandAvgHit],
        ));
        common::approx(r.metrics[&MainHandAvgHit], arc.metrics[&MainHandAvgHit]);
        let spectre = |mut b: pobr_core::BuildSpec, level| {
            b.skill_level = Some(("SummonSpectrePlayer".into(), level));
            b.active_minion = Some(("Metadata/Monsters/Act2/ForsakenSon".into(), level, 1));
            common::checked(common::eval_pack(pack, b, &[MinionDps])).metrics[&MinionDps]
        };
        let expected = spectre(reference.clone(), 13);
        assert!(expected > spectre(reference, 10));
        common::approx(spectre(imp.build, 10), expected);
    }
    for line in [
        "一个被抑制的核心天赋技能变为 不存在的核心",
        "一个被抑制的核心天赋技能变为 灭世之语",
        "一个被抑制的核心天赋技能变为 [AbyssJewelHistoricOverrideNotable_T_T_21|弑君者]",
        "一个被抑制的核心天赋技能变为 [FakeId|守魂者]",
        "[FakeKeystone|凋零崩解]",
        "[WitheringDisintegration|守魂者]",
        "[WitheringDisintegration|凋零崩解] 额外",
        "所有不存在技能技能等级 +3",
    ] {
        let imp = import("宝钻", &[line]);
        assert_eq!(imp.summary.unmatched_item_lines, 1, "{line}");
        let rep = common::eval_pack(pack, imp.build, &[MaxLife]);
        common::assert_reason(&rep, "unmatched_item_line");
        assert!(rep.coverage_gate.excluded.is_empty());
    }
}

#[test]
fn jewel_limits_enforce_unique_name_and_shared_historic_caps_fail_closed() {
    use pobr_core::{
        BuildSpec, Provenance, SlotKind, SourceDomain, SourceInstanceId, SourcePacket, StatSlot,
    };

    let (pack, zh, decoder) = &*DATA;
    // Pick 4 real jewel sockets from the pack's jewel_slots table.
    let sockets: Vec<u32> = pack
        .jewel_slots
        .iter()
        .map(|&(_, gid)| gid)
        .filter(|&gid| {
            pack.passive(gid)
                .is_some_and(|n| n.is_jewel_socket && !n.is_blighted)
        })
        .take(4)
        .collect();
    assert_eq!(sockets.len(), 4);

    let jewel_pkt =
        |id: &str, entity_id: &str, unique_name: Option<&str>, slots: Vec<StatSlot>| SourcePacket {
            instance_id: SourceInstanceId(id.into()),
            domain: SourceDomain::Item {
                slot: SlotKind::Jewel,
                is_local_section: false,
            },
            slots,
            provenance: Provenance {
                entity_id: entity_id.into(),
                unique: Some(true),
                unique_name: unique_name.map(Into::into),
                ..Default::default()
            },
        };
    let slot = |stat_id: &str, value| StatSlot {
        stat_id: stat_id.into(),
        value,
        is_local: false,
    };

    // 1. Per-unique-name cap: Prism of Belief (limit 1) -> second socket fails closed.
    let prism = |id| {
        jewel_pkt(
            id,
            "Metadata/Items/Jewels/JewelDiamond",
            Some("Prism of Belief"),
            vec![slot("base_maximum_life", 10.0)],
        )
    };
    let mut b_prism = BuildSpec {
        allocated_passives: vec![sockets[0], sockets[1]],
        socketed_jewels: vec![(sockets[0], vec![prism("p1")])],
        ..Default::default()
    };
    let one_life =
        common::checked(common::eval_pack(pack, b_prism.clone(), &[MaxLife])).metrics[&MaxLife];
    b_prism
        .socketed_jewels
        .push((sockets[1], vec![prism("p2")]));
    let two_prism = common::eval_pack(pack, b_prism, &[MaxLife]);
    common::assert_reason(&two_prism, "jewel_limit_exceeded");
    common::approx(two_prism.metrics[&MaxLife], one_life);

    // 2. Per-unique-name cap: Grand Spectrum (limit 3) -> 3 allowed, 4th fails closed.
    let spectrum = |id| {
        jewel_pkt(
            id,
            "Metadata/Items/Jewels/JewelStr",
            None,
            vec![slot("maximum_life_+%_per_stackable_unique_jewel", 2.0)],
        )
    };
    let mut b_gs = BuildSpec {
        base_life: 1000.0,
        allocated_passives: sockets.clone(),
        socketed_jewels: vec![
            (sockets[0], vec![spectrum("gs1")]),
            (sockets[1], vec![spectrum("gs2")]),
            (sockets[2], vec![spectrum("gs3")]),
        ],
        ..Default::default()
    };
    b_gs.weapons.push(common::main_hand(100., 1., 0.));
    common::add_stat(
        &mut b_gs,
        "blind",
        "apply_blind_on_hit_while_ruby_sapphire_socketed",
        1.,
    );
    let three_gs = common::checked(common::eval_pack(pack, b_gs.clone(), &[MaxLife]));
    // The fourth jewel must not contribute its colour until a slot frees up.
    let mut sapphire = spectrum("gs4");
    sapphire.provenance.entity_id = "Metadata/Items/Jewels/JewelInt".into();
    b_gs.socketed_jewels.push((sockets[3], vec![sapphire]));
    let session = Session::open_with_pack(b_gs, pack.clone()).unwrap();
    let four_gs = session.eval(&[MaxLife, BlindChance]);
    common::assert_rejected_stat(&four_gs, "jewel_limit_exceeded", "Grand Spectrum");
    common::approx(four_gs.metrics[&MaxLife], three_gs.metrics[&MaxLife]);
    common::approx(four_gs.metrics[&BlindChance], 0.);
    let freed = session.eval_patched(
        &[pobr_core::BuildPatch::RemoveJewel {
            graph_id: sockets[0],
        }],
        &[BlindChance],
    );
    common::approx(common::checked(freed).metrics[&BlindChance], 1.);

    // 3. Shared Historic cap (limit 1): single Timeless Jewel carrying BOTH base ID and
    //    `local_is_alternate_tree_jewel` counts once, while Heroic Tragedy + Undying Hate fails closed.
    let heroic = jewel_pkt(
        "ht",
        "Metadata/Items/Jewels/JewelTimeless",
        Some("Heroic Tragedy"),
        vec![
            slot("local_is_alternate_tree_jewel", 1.0),
            slot("base_maximum_life", 25.0),
        ],
    );
    let undying_base_only = jewel_pkt(
        "uh",
        "Metadata/Items/Jewels/JewelTimeless",
        Some("Undying Hate"),
        vec![slot("base_maximum_life", 30.0)],
    );
    let mut b_hist = BuildSpec {
        allocated_passives: vec![sockets[0], sockets[1]],
        socketed_jewels: vec![(sockets[0], vec![heroic])],
        ..Default::default()
    };
    let one_hist = common::checked(common::eval_pack(pack, b_hist.clone(), &[MaxLife]));
    b_hist
        .socketed_jewels
        .push((sockets[1], vec![undying_base_only]));
    let two_hist = common::eval_pack(pack, b_hist, &[MaxLife]);
    common::assert_reason(&two_hist, "jewel_limit_exceeded");
    assert!(
        two_hist
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.reason == "jewel_limit_exceeded" && u.stat_id == "Historic")
    );
    common::approx(two_hist.metrics[&MaxLife], one_hist.metrics[&MaxLife]);

    // 4. WeGame import stacking two Timeless Jewels without `"Limited to: 1 Historic"` line.
    let wg = serde_json::json!({
        "format": "wegame", "version": 1,
        "role": { "level": 90, "class_name": "游侠" },
        "equipments": [],
        "talent_tree": {"hashes": [41263, 28475]},
        "jewel_data": [
            {
                "socket_id": "PassiveJewel_3",
                "jewel": {
                    "name": "永恒珠宝", "display_name": "英勇悲剧", "rarity": 3,
                    "mod_descriptions": [{"type": 0, "values": ["+10 [Strength|力量]"]}]
                }
            },
            {
                "socket_id": "PassiveJewel_7",
                "jewel": {
                    "name": "永恒珠宝", "display_name": "不朽怨恨", "rarity": 3,
                    "mod_descriptions": [{"type": 0, "values": ["+10 [Strength|力量]"]}]
                }
            }
        ]
    });
    let imp = import_wegame_json(&wg.to_string(), pack, Some(zh), decoder).unwrap();
    assert_eq!(imp.summary.unmatched_item_lines, 0);
    let rep = common::eval_pack(pack, imp.build, &[MaxLife]);
    common::assert_reason(&rep, "jewel_limit_exceeded");

    // 5. Anoint-only unique jewel (Megalomaniac, limit 1) via PoB XML import:
    //    second socket fails closed and its anoint must NOT apply.
    let life_notables: Vec<&pobr_core::PassiveNodeRecord> = pack
        .passives
        .iter()
        .filter(|n| {
            n.is_notable
                && n.ascendancy.is_none()
                && !n.name.is_empty()
                && n.stats
                    .iter()
                    .any(|(s, v)| (s == "base_maximum_life" || s == "base_strength") && *v > 0)
        })
        .take(2)
        .collect();
    assert_eq!(life_notables.len(), 2);
    let pob_mega_xml = |two: bool| {
        let mut sockets_xml = format!(r#"<Socket nodeId="{}" itemId="1"/>"#, sockets[0]);
        let mut items_xml = format!(
            r#"<Item id="1">Rarity: UNIQUE
Megalomaniac
Diamond
Allocates {}
</Item>"#,
            life_notables[0].name
        );
        if two {
            sockets_xml.push_str(&format!(r#"<Socket nodeId="{}" itemId="2"/>"#, sockets[1]));
            items_xml.push_str(&format!(
                r#"<Item id="2">Rarity: UNIQUE
Megalomaniac
Diamond
Allocates {}
</Item>"#,
                life_notables[1].name
            ));
        }
        format!(
            r#"<PathOfBuilding2>
<Build level="90" className="Witch"/>
<Tree><Spec nodes="{},{}"><Sockets>{sockets_xml}</Sockets></Spec></Tree>
<Items>{items_xml}</Items>
</PathOfBuilding2>"#,
            sockets[0], sockets[1]
        )
    };
    let import_xml = |xml: &str| {
        let code = pobr_core::build_export::encode_pob_xml(xml).unwrap();
        pobr_core::import_build_code(&code, Some(pack), Some(decoder)).unwrap()
    };
    let one_mega = import_xml(&pob_mega_xml(false));
    let two_mega = import_xml(&pob_mega_xml(true));
    let one_mega_rep = common::checked(common::eval_pack(pack, one_mega.build, &[MaxLife]));
    let two_mega_rep = common::eval_pack(pack, two_mega.build, &[MaxLife]);
    common::assert_reason(&two_mega_rep, "jewel_limit_exceeded");
    common::approx(
        two_mega_rep.metrics[&MaxLife],
        one_mega_rep.metrics[&MaxLife],
    );

    // 6. Radius-grant-only unique jewel (Against the Darkness, limit 1) via PoB XML import:
    //    second socket fails closed and its radius grant must NOT apply.
    let small_near = |sock_gid: u32| -> u32 {
        let (sx, sy) = pack.passive(sock_gid).and_then(|n| n.pos).unwrap();
        let r = i64::from(pack.jewel_radii["Small"][0]);
        pack.passives
            .iter()
            .find(|n| {
                n.graph_id != sock_gid
                    && !n.is_notable
                    && !n.is_keystone
                    && !n.is_jewel_socket
                    && n.ascendancy.is_none()
                    && !n.stats.is_empty()
                    && n.pos.is_some_and(|(nx, ny)| {
                        let (dx, dy) = (i64::from(nx.abs_diff(sx)), i64::from(ny.abs_diff(sy)));
                        dx * dx + dy * dy <= r * r
                    })
            })
            .expect("small passive within Small radius")
            .graph_id
    };
    let near0 = small_near(sockets[0]);
    let near1 = small_near(sockets[1]);
    let pob_atd_xml = |two: bool| {
        let mut sockets_xml = format!(r#"<Socket nodeId="{}" itemId="1"/>"#, sockets[0]);
        let mut items_xml = r#"<Item id="1">Rarity: UNIQUE
Against the Darkness
Time-Lost Diamond
Radius: Small
Small Passive Skills in Radius also grant +20 to maximum Life
</Item>"#
            .to_owned();
        if two {
            sockets_xml.push_str(&format!(r#"<Socket nodeId="{}" itemId="2"/>"#, sockets[1]));
            items_xml.push_str(
                r#"<Item id="2">Rarity: UNIQUE
Against the Darkness
Time-Lost Diamond
Radius: Small
Small Passive Skills in Radius also grant +50 to maximum Life
</Item>"#,
            );
        }
        format!(
            r#"<PathOfBuilding2>
<Build level="90" className="Witch"/>
<Tree><Spec nodes="{},{},{},{}"><Sockets>{sockets_xml}</Sockets></Spec></Tree>
<Items>{items_xml}</Items>
</PathOfBuilding2>"#,
            sockets[0], sockets[1], near0, near1
        )
    };
    let one_atd = import_xml(&pob_atd_xml(false));
    let two_atd = import_xml(&pob_atd_xml(true));
    let one_atd_rep = common::checked(common::eval_pack(pack, one_atd.build, &[MaxLife]));
    let two_atd_rep = common::eval_pack(pack, two_atd.build, &[MaxLife]);
    common::assert_reason(&two_atd_rep, "jewel_limit_exceeded");
    common::approx(two_atd_rep.metrics[&MaxLife], one_atd_rep.metrics[&MaxLife]);

    // 7. Mixed stat + anoint unique jewel: exceeded socket drops BOTH its packet and its anoint.
    let mixed = |id| {
        jewel_pkt(
            id,
            "Metadata/Items/Jewels/JewelDiamond",
            Some("Flesh Crucible"),
            vec![slot("base_maximum_life", 15.0)],
        )
    };
    let one_fc = BuildSpec {
        allocated_passives: vec![sockets[0], sockets[1]],
        socketed_jewels: vec![(sockets[0], vec![mixed("fc1")])],
        socketed_jewel_anoints: vec![(sockets[0], vec![life_notables[0].graph_id])],
        ..Default::default()
    };
    let one_fc_life =
        common::checked(common::eval_pack(pack, one_fc.clone(), &[MaxLife])).metrics[&MaxLife];
    let mut two_fc = one_fc;
    two_fc
        .socketed_jewels
        .push((sockets[1], vec![mixed("fc2")]));
    two_fc
        .socketed_jewel_anoints
        .push((sockets[1], vec![life_notables[1].graph_id]));
    let two_fc_rep = common::eval_pack(pack, two_fc, &[MaxLife]);
    common::assert_reason(&two_fc_rep, "jewel_limit_exceeded");
    common::approx(two_fc_rep.metrics[&MaxLife], one_fc_life);

    // 8. Gear-socketed jewel + tree-socketed jewel share one jewel_limits pool (limit 1).
    let gear_plus_tree = BuildSpec {
        allocated_passives: vec![sockets[0]],
        packets: vec![prism("import_item_10_0")],
        socketed_jewels: vec![(sockets[0], vec![prism("p_tree")])],
        ..Default::default()
    };
    let gear_only = BuildSpec {
        allocated_passives: vec![sockets[0]],
        packets: vec![prism("import_item_10_0")],
        ..Default::default()
    };
    let gear_only_life =
        common::checked(common::eval_pack(pack, gear_only, &[MaxLife])).metrics[&MaxLife];
    let gear_plus_tree_rep = common::eval_pack(pack, gear_plus_tree, &[MaxLife]);
    common::assert_reason(&gear_plus_tree_rep, "jewel_limit_exceeded");
    common::approx(gear_plus_tree_rep.metrics[&MaxLife], gear_only_life);

    // 9. Single WeGame gear-socketed limit-1 jewel emitting BOTH `:local` and `:global` packets
    //    must group under one owner and NOT false-trigger `jewel_limit_exceeded`.
    let single_wg_dual_pkt = BuildSpec {
        packets: vec![
            prism("wg_gear_jewel:0:0:local"),
            prism("wg_gear_jewel:0:0:global"),
        ],
        ..Default::default()
    };
    let single_wg_rep = common::checked(common::eval_pack(pack, single_wg_dual_pkt, &[MaxLife]));
    common::approx(single_wg_rep.metrics[&MaxLife], gear_only_life + 10.0);
}

#[test]
fn track1_wegame_affinity_disambiguation_item_lines_and_preapplied_magnitudes() {
    let (pack, cn, decoder) = &*DATA;
    let run_wg = |val: serde_json::Value| {
        import_wegame_json(&val.to_string(), pack, Some(cn), decoder).unwrap()
    };

    // 1. Affinity disambiguation on untagged WeGame items:
    //    - Standalone armour% + standalone chaos res + heist physical mod effect on Rare gear
    //      disambiguate Life (0 items), Armour (1 item), Physical (1 item), and Fire res count (0 items).
    //    - Corrupted Unique belt (`懦夫之遗`) `:enchant` `护甲提高 21%` resolves via gt=5 (`armour` tag).
    let base_wg = run_wg(serde_json::json!({
        "format": "wegame",
        "version": 1,
        "role": { "level": 90, "class_name": "战士" },
        "talent_tree": { "hashes": [41263] }
    }));
    let base_metrics = common::checked(common::eval_pack(
        pack,
        base_wg.build,
        &[MaxLife, FireRes, ColdRes, LightningRes],
    ))
    .metrics;

    let resolved_wg = run_wg(serde_json::json!({
        "format": "wegame",
        "version": 1,
        "role": { "level": 90, "class_name": "战士" },
        "talent_tree": {
            "hashes": [41263],
            "jewel_data": { "3": { "type": "JewelStr" } }
        },
        "jewel_data": [{
            "socket_id": "PassiveJewel_3",
            "jewel": {
                "baseType": "红玉",
                "frameType": 2,
                "explicitMods": [
                    "前缀效果提高 51%",
                    "后缀效果提高 45%",
                    "生命上限提高 7%"
                ]
            }
        }],
        "equipments": [
            {
                "inventoryId": "Boots",
                "baseType": "镶边胫甲",
                "frameType": 2,
                "explicitMods": [
                    "护甲提高 37%",
                    "混沌抗性 +8%",
                    "外延物理词缀增幅提高 15%"
                ]
            },
            {
                "inventoryId": "Ring",
                "baseType": "青金戒指",
                "frameType": 2,
                "explicitMods": [
                    "火焰抗性 +54%",
                    "外延抗性词缀增幅提高 27%"
                ]
            },
            {
                "inventoryId": "Ring2",
                "baseType": "锻铁戒指",
                "frameType": 3,
                "explicitMods": [
                    "每件有火焰抗性词缀的装备物品，使冰霜与闪电抗性 +10%"
                ]
            },
            {
                "inventoryId": "Belt",
                "baseType": "重革腰带",
                "frameType": 3,
                "corrupted": true,
                "enchantMods": ["[Armour|护甲]提高 21%"],
                "explicitMods": ["+25 [Strength|力量]"]
            }
        ]
    }));
    assert_eq!(resolved_wg.summary.unmatched_item_lines, 0);
    assert!(
        resolved_wg.build.import_unsupported.is_empty(),
        "{:?}",
        resolved_wg.build.import_unsupported
    );

    // Attach Conqueror's Demand selections for Life (7 -> 0 items), Armour (9 -> 2 items: Boots + Belt enchant),
    // and Physical (5 -> 1 item: Boots heist physical enchant before consumption).
    let eval_choice = |choice: f64| {
        let mut b = resolved_wg.build.clone();
        b.packets.push(pobr_core::SourcePacket {
            instance_id: pobr_core::SourceInstanceId("conq_test".into()),
            domain: pobr_core::SourceDomain::Item {
                slot: pobr_core::SlotKind::Jewel,
                is_local_section: false,
            },
            slots: vec![pobr_core::StatSlot {
                stat_id: "unique_jewel_conquerors_demand_greater_affinity_selection".into(),
                value: choice,
                is_local: false,
            }],
            provenance: Default::default(),
        });
        common::eval_pack(pack, b, &[MaxLife, FireRes, ColdRes, LightningRes])
    };
    let rep_life = common::checked(eval_choice(7.0));
    let rep_armour = common::checked(eval_choice(9.0));
    let rep_phys = common::checked(eval_choice(5.0));
    // Pre-scaled Ring (+54% Fire Res with 27% heist resistance enchant) is NOT double-scaled,
    // and Ring 2 counts only Ring 1 (not Boots' standalone Chaos Res) as a Fire Resistance item (+10% Cold/Lightning).
    common::approx(rep_life.metrics[&FireRes] - base_metrics[&FireRes], 54.0);
    common::approx(rep_life.metrics[&ColdRes] - base_metrics[&ColdRes], 10.0);
    common::approx(
        rep_life.metrics[&LightningRes] - base_metrics[&LightningRes],
        10.0,
    );
    // Pre-scaled Jewel (+7% Max Life with 51% prefix / 45% suffix magnitude lines) applies +7% once,
    // and Life affinity sees 0 Life-tagged gear items (+0 flat Life from choice 7).
    let expected_life = (base_metrics[&MaxLife] + 50.0) * 1.07;
    common::approx(rep_life.metrics[&MaxLife], expected_life);
    common::approx(rep_armour.metrics[&MaxLife], expected_life);
    common::approx(rep_phys.metrics[&MaxLife], expected_life);

    // Genuinely ambiguous Rare boots (`护甲提高 37%` + `+80 晕眩阈值`) and boots with an unmatched line
    // both stay fail-closed with `ambiguous_affinity_tags`.
    for (mods, choice) in [
        (vec!["护甲提高 37%", "+80 晕眩阈值"], 9.0),
        (vec!["护甲提高 37%", "未知合成词缀测试行"], 7.0),
    ] {
        let mut b = run_wg(serde_json::json!({
            "format": "wegame",
            "version": 1,
            "role": { "level": 90, "class_name": "战士" },
            "equipments": [{
                "inventoryId": "Boots",
                "baseType": "镶边胫甲",
                "frameType": 2,
                "explicitMods": mods
            }]
        }))
        .build;
        b.packets.push(pobr_core::SourcePacket {
            instance_id: pobr_core::SourceInstanceId("conq_amb".into()),
            domain: pobr_core::SourceDomain::Item {
                slot: pobr_core::SlotKind::Jewel,
                is_local_section: false,
            },
            slots: vec![pobr_core::StatSlot {
                stat_id: "unique_jewel_conquerors_demand_greater_affinity_selection".into(),
                value: choice,
                is_local: false,
            }],
            provenance: Default::default(),
        });
        common::assert_reason(
            &common::eval_pack(pack, b, &[MaxLife]),
            "ambiguous_affinity_tags",
        );
    }

    // Synthetic or Unique packets carrying magnitude enchants MUST fail closed (never globally silenced).
    for (id, unique, stat_id) in [
        (
            "synthetic_pkt",
            Some(false),
            "local_non_unique_item_explicit_suffix_mod_magnitudes_+%",
        ),
        (
            "wg_item:0:Ring:local",
            Some(true),
            "heist_enchantment_resistance_mod_effect_+%",
        ),
    ] {
        let mut b = pobr_core::BuildSpec::default();
        b.packets.push(pobr_core::SourcePacket {
            instance_id: pobr_core::SourceInstanceId(id.into()),
            domain: pobr_core::SourceDomain::Item {
                slot: pobr_core::SlotKind::Jewellery,
                is_local_section: true,
            },
            slots: vec![pobr_core::StatSlot {
                stat_id: stat_id.into(),
                value: 25.0,
                is_local: true,
            }],
            provenance: pobr_core::Provenance {
                unique,
                ..Default::default()
            },
        });
        let r = common::eval_pack(pack, b, &[MaxLife]);
        assert!(!r.complete);
        assert!(
            r.coverage_gate
                .unsupported
                .iter()
                .any(|u| u.stat_id == stat_id),
            "expected {stat_id} to fail closed: {:?}",
            r.coverage_gate.unsupported
        );
    }

    // 2. Headhunter string-parameterized corruption mods, Passion of Aldur crafting marker, and
    //    unique body/gloves item-rarity-only synonym.
    let hh_and_aldur = run_wg(serde_json::json!({
        "format": "wegame",
        "version": 1,
        "role": { "level": 90, "class_name": "战士" },
        "equipments": [
            {
                "inventoryId": "Belt",
                "baseType": "重革腰带",
                "frameType": 3,
                "corrupted": true,
                "enchantMods": [
                    "偷取 [MonsterFireResistance1|火焰抗性] 时改为获得一个随机[Shrine|神龛]增益，持续 20 秒",
                    "偷取 必定流血 时改为获得一个随机稀有怪物词缀，持续 20 秒"
                ]
            },
            {
                "inventoryId": "Gloves",
                "baseType": "增固护手",
                "frameType": 3,
                "explicitMods": [
                    "[ItemRarity|物品稀有度]提高 20%\n你的其他 [ItemRarity|物品稀有度]词缀均不生效"
                ]
            },
            {
                "inventoryId": "Weapon",
                "baseType": "锯刃长剑",
                "frameType": 2,
                "socketedItems": [{
                    "frameType": 5,
                    "baseType": "奥杜尔之热情",
                    "typeLine": "奥杜尔之热情"
                }],
                "runeMods": [
                    "由奥杜尔之热情铸造",
                    "[ShamanOnlyMods|羁绊]： [Fire|火焰]伤害提高 25%"
                ],
                "explicitMods": [
                    "镶嵌的符文效果提高 50%"
                ]
            }
        ]
    }));
    assert_eq!(hh_and_aldur.summary.unmatched_item_lines, 0);
    assert!(
        hh_and_aldur.build.import_unsupported.is_empty(),
        "{:?}",
        hh_and_aldur.build.import_unsupported
    );
    let rep_hh = common::eval_pack(pack, hh_and_aldur.build, &[MaxLife]);
    assert!(
        rep_hh.coverage_gate.unsupported.is_empty(),
        "{:?}",
        rep_hh.coverage_gate.unsupported
    );
    assert_eq!(
        rep_hh
            .coverage_gate
            .excluded
            .iter()
            .filter(|e| e.reason == "in_game_random_effect")
            .count(),
        2
    );

    // 3. Fail-closed affinity counterexamples: untagged Rare Wand (`法术伤害总增` + `+魔力上限`,
    //    overlapping zero-tag `MoreSpellDamageAndManaOnWeapon*`) and untagged Rare Sword
    //    (`+命中值` + `暴击率提高`, overlapping zero-tag `AlloyAccuracyCritChanceHybrid1`) MUST
    //    stay `ambiguous_affinity_tags` rather than failing open.
    for (base_type, mods, choice) in [
        ("凋零法杖", vec!["法术伤害总增 17%", "+30 魔力上限"], 8.0),
        ("阔剑", vec!["+350 命中值", "暴击率提高 7%"], 12.0),
        ("阔剑", vec!["+350 命中值", "暴击率提高 7%"], 15.0),
    ] {
        let mut doc = run_wg(serde_json::json!({
            "format": "wegame",
            "version": 1,
            "role": { "level": 90, "class_name": "战士" },
            "equipments": [{
                "inventoryId": "Weapon",
                "baseType": base_type,
                "frameType": 2,
                "explicitMods": mods
            }]
        }));
        assert_eq!(doc.summary.unmatched_item_lines, 0);
        doc.build.packets.push(pobr_core::SourcePacket {
            instance_id: pobr_core::SourceInstanceId("conq_counterexample".into()),
            domain: pobr_core::SourceDomain::Item {
                slot: pobr_core::SlotKind::Jewel,
                is_local_section: false,
            },
            slots: vec![pobr_core::StatSlot {
                stat_id: "unique_jewel_conquerors_demand_greater_affinity_selection".into(),
                value: choice,
                is_local: false,
            }],
            provenance: Default::default(),
        });
        let rep = common::eval_pack(pack, doc.build, &[MaxLife]);
        assert!(!rep.complete);
        common::assert_reason(&rep, "ambiguous_affinity_tags");
    }

    // 4. Jewel `runeMods` magnitude modifiers must preserve `:rune` provenance and remain
    //    fail-closed (never silently consumed) on both gear-socketed and tree-socketed jewels.
    let gear_jewel_rune = run_wg(serde_json::json!({
        "format": "wegame",
        "version": 1,
        "role": { "level": 90, "class_name": "Warrior" },
        "equipments": [{
            "inventoryId": "BodyArmour",
            "baseType": "Vile Robe",
            "frameType": 2,
            "socketedItems": [{
                "baseType": "Ruby",
                "typeLine": "Ruby",
                "frameType": 2,
                "runeMods": ["51% increased Effect of Prefixes"]
            }]
        }]
    }));
    assert_eq!(gear_jewel_rune.summary.unmatched_item_lines, 0);
    let rep_gj = common::eval_pack(pack, gear_jewel_rune.build, &[MaxLife]);
    assert!(!rep_gj.complete);
    common::assert_reason(&rep_gj, "unexecuted_mod_key");

    let (slot_idx, slot_gid) = pack.jewel_slots[0];
    let tree_jewel_rune = run_wg(serde_json::json!({
        "format": "wegame",
        "version": 1,
        "role": { "level": 90, "class_name": "Warrior" },
        "talent_tree": { "hashes": [slot_gid] },
        "jewel_data": [{
            "socket_id": format!("PassiveJewel_{slot_idx}"),
            "jewel": {
                "baseType": "Ruby",
                "typeLine": "Ruby",
                "frameType": 2,
                "runeMods": ["51% increased Effect of Prefixes"]
            }
        }]
    }));
    assert_eq!(tree_jewel_rune.summary.unmatched_item_lines, 0);
    let rep_tj = common::eval_pack(pack, tree_jewel_rune.build, &[MaxLife]);
    assert!(!rep_tj.complete);
    common::assert_reason(&rep_tj, "unexecuted_mod_key");

    // 5. Historic notable override validation & 2-slot jewel cap must hold across multiline entries
    //    and across explicit/enchant sections (preserving raw `[Key|Display]` link validation).
    let historic_multiline_cap = run_wg(serde_json::json!({
        "format": "wegame",
        "version": 1,
        "role": { "level": 90, "class_name": "Warrior" },
        "talent_tree": { "hashes": [slot_gid] },
        "jewel_data": [{
            "socket_id": format!("PassiveJewel_{slot_idx}"),
            "jewel": {
                "baseType": "Timeless Jewel",
                "typeLine": "Timeless Jewel",
                "frameType": 3,
                "explicitMods": [
                    "One Conquered Notable Passive Skill becomes Kingslayer\n",
                    "One Conquered Notable Passive Skill becomes Kingslayer",
                    "One Conquered Notable Passive Skill becomes Kingslayer"
                ]
            }
        }]
    }));
    let historic_slots: Vec<&str> = historic_multiline_cap
        .build
        .socketed_jewels
        .iter()
        .flat_map(|(_, pkts)| pkts.iter())
        .flat_map(|p| p.slots.iter())
        .map(|s| s.stat_id.as_str())
        .collect();
    assert_eq!(
        historic_slots,
        vec![
            "local_historic_jewel_override_1_conquored_notable_to_passive_hash_1",
            "local_historic_jewel_override_1_conquored_notable_to_passive_hash_2",
        ]
    );
    assert_eq!(
        historic_multiline_cap.summary.unmatched_item_lines, 1,
        "3rd historic override must fail closed even when 1st has trailing newline: {:?}",
        historic_multiline_cap.build.import_unsupported
    );

    let historic_cross_section = run_wg(serde_json::json!({
        "format": "wegame",
        "version": 1,
        "role": { "level": 90, "class_name": "Warrior" },
        "talent_tree": { "hashes": [slot_gid] },
        "jewel_data": [{
            "socket_id": format!("PassiveJewel_{slot_idx}"),
            "jewel": {
                "baseType": "Timeless Jewel",
                "typeLine": "Timeless Jewel",
                "frameType": 3,
                "explicitMods": [
                    "One Conquered Notable Passive Skill becomes Kingslayer",
                    "One Conquered Notable Passive Skill becomes Kingslayer"
                ],
                "enchantMods": [
                    "One Conquered Notable Passive Skill becomes Kingslayer"
                ]
            }
        }]
    }));
    assert_eq!(
        historic_cross_section.summary.unmatched_item_lines, 1,
        "3rd historic override across explicit+enchant sections must fail closed: {:?}",
        historic_cross_section.build.import_unsupported
    );

    let historic_bad_link = run_wg(serde_json::json!({
        "format": "wegame",
        "version": 1,
        "role": { "level": 90, "class_name": "Warrior" },
        "talent_tree": { "hashes": [slot_gid] },
        "jewel_data": [{
            "socket_id": format!("PassiveJewel_{slot_idx}"),
            "jewel": {
                "baseType": "Timeless Jewel",
                "typeLine": "Timeless Jewel",
                "frameType": 3,
                "explicitMods": [
                    "One Conquered Notable Passive Skill becomes [bad|Kingslayer]\n"
                ]
            }
        }]
    }));
    assert_eq!(
        historic_bad_link.summary.unmatched_item_lines, 1,
        "mismatched [bad|Kingslayer] link with trailing newline must fail closed: {:?}",
        historic_bad_link.build.import_unsupported
    );
}

#[test]
fn rev8_unique_affinity_disambiguation_and_localized_jewel_limits() {
    let (pack, zh, dec) = &*DATA;
    assert!(
        !pack.affinities.unique_mods.is_empty(),
        "expected rev-8 pack with affinities.unique_mods"
    );
    assert!(
        zh.unique_jewel_names
            .get("Controlled Metamorphosis")
            .map(String::as_str)
            == Some("可控变形"),
        "expected rev-8 zh-CN unique_jewel_names"
    );
    let run_wg = |val: serde_json::Value| {
        import_wegame_json(&val.to_string(), pack, Some(zh), dec).expect("import wegame")
    };

    // 1. Untagged unique gloves with +45% Cold Resistance (intentionally above raw unique max to
    //    verify Catalyst/Sanctified rolls are not hard-rejected) and NO `Cannot be Chilled`
    //    disambiguate cleanly to `cold | resistance`, while adding `Cannot be Chilled` reintroduces
    //    the zero-tag 2-stat unique mod and stays fail-closed `ambiguous_affinity_tags`.
    let cold_choice = *pack
        .affinities
        .choices
        .get("unique_jewel_conquerors_demand_greater_affinity_selection")
        .and_then(|m| {
            let cold = *pack.affinities.tags.get("cold")?;
            m.iter().find_map(|(k, g)| (g.tag == cold).then_some(k))
        })
        .expect("cold greater affinity choice");
    let eval_unique_gloves = |mods: Vec<&str>| {
        let mut doc = run_wg(serde_json::json!({
            "format": "wegame",
            "version": 1,
            "role": { "level": 90, "class_name": "战士" },
            "equipments": [{
                "inventoryId": "Gloves",
                "baseType": "海灵鳞缀手套",
                "frameType": 3,
                "explicitMods": mods
            }]
        }));
        assert_eq!(doc.summary.unmatched_item_lines, 0);
        doc.build.packets.push(pobr_core::SourcePacket {
            instance_id: pobr_core::SourceInstanceId("rev8_unique_affinity_probe".into()),
            domain: pobr_core::SourceDomain::Item {
                slot: pobr_core::SlotKind::Jewel,
                is_local_section: false,
            },
            slots: vec![pobr_core::StatSlot {
                stat_id: "unique_jewel_conquerors_demand_greater_affinity_selection".into(),
                value: f64::from(cold_choice),
                is_local: false,
            }],
            provenance: Default::default(),
        });
        common::eval_pack(pack, doc.build, &[MaxLife, ColdRes])
    };
    let clean = eval_unique_gloves(vec!["[Resistances|冰霜抗性] +45%"]);
    assert!(
        clean
            .coverage_gate
            .unsupported
            .iter()
            .all(|u| u.reason != "ambiguous_affinity_tags"),
        "expected unique cold res without cannot-be-chilled to disambiguate: {:?}",
        clean.coverage_gate.unsupported
    );
    let colliding = eval_unique_gloves(vec!["[Resistances|冰霜抗性] +35%", "无法被[Chill|冰缓]"]);
    assert!(!colliding.complete);
    common::assert_reason(&colliding, "ambiguous_affinity_tags");

    // 1b. Base implicit packets emitted from `pack.mods` (e.g. Charged Dirk's hidden lightning
    //     conversion implicit with `affinity_tags = 0`) carry exact `mod_tags` instead of
    //     falling back to the cross-base ambiguous bounds of `local_weapon_implicit_hidden_*`.
    let lightning_choice = *pack
        .affinities
        .choices
        .get("unique_jewel_conquerors_demand_greater_affinity_selection")
        .and_then(|m| {
            let lightning = *pack.affinities.tags.get("lightning")?;
            m.iter()
                .find_map(|(k, g)| (g.tag == lightning).then_some(k))
        })
        .expect("lightning greater affinity choice");
    let mut dirk = run_wg(serde_json::json!({
        "format": "wegame",
        "version": 1,
        "role": { "level": 90, "class_name": "战士" },
        "equipments": [{
            "inventoryId": "Weapon",
            "baseType": "充能短剑",
            "frameType": 2,
            "implicitMods": ["使用此[MartialWeapon|武器]施加的[Impale|穿刺]为[ElectrifiedImpale|电化]穿刺"]
        }]
    }));
    dirk.build.packets.push(pobr_core::SourcePacket {
        instance_id: pobr_core::SourceInstanceId("rev8_dirk_affinity_probe".into()),
        domain: pobr_core::SourceDomain::Item {
            slot: pobr_core::SlotKind::Jewel,
            is_local_section: false,
        },
        slots: vec![pobr_core::StatSlot {
            stat_id: "unique_jewel_conquerors_demand_greater_affinity_selection".into(),
            value: f64::from(lightning_choice),
            is_local: false,
        }],
        provenance: Default::default(),
    });
    let dirk_rep = common::eval_pack(pack, dirk.build, &[MaxLife]);
    assert!(
        dirk_rep
            .coverage_gate
            .unsupported
            .iter()
            .all(|u| u.reason != "ambiguous_affinity_tags"),
        "expected Charged Dirk hidden base implicit to resolve exact affinity_tags: {:?}",
        dirk_rep.coverage_gate.unsupported
    );

    // 2. Chinese WeGame localized unique jewel names (`可控变形` -> `Controlled Metamorphosis`)
    //    enforce `pack.jewel_limits` both via `decoder` and via direct `zh_cn` fallback.
    let (slot0, gid0) = pack.jewel_slots[0];
    let (slot1, gid1) = pack.jewel_slots[1];
    let dup_cn_jewels = serde_json::json!({
        "format": "wegame",
        "version": 1,
        "role": { "level": 90, "class_name": "战士" },
        "talent_tree": { "hashes": [gid0, gid1] },
        "jewel_data": [
            {
                "socket_id": format!("PassiveJewel_{slot0}"),
                "jewel": {
                    "display_name": "可控变形",
                    "name": "宝钻",
                    "rarity": 3,
                    "mod_descriptions": []
                }
            },
            {
                "socket_id": format!("PassiveJewel_{slot1}"),
                "jewel": {
                    "display_name": "可控变形",
                    "name": "宝钻",
                    "rarity": 3,
                    "mod_descriptions": []
                }
            }
        ]
    })
    .to_string();
    let en_only_dec = pobr_core::ClipboardDecoder::from_pack(pack);
    for decoder in [dec, &en_only_dec] {
        let imp = import_wegame_json(&dup_cn_jewels, pack, Some(zh), decoder).unwrap();
        let rep = common::eval_pack(pack, imp.build, &[MaxLife]);
        assert!(!rep.complete);
        common::assert_reason(&rep, "jewel_limit_exceeded");
    }

    // 3. PoB2 XML / clipboard localized unique jewels also canonicalize through `ClipboardDecoder`.
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<PathOfBuilding2><Build level="90" className="Warrior"/>
<Tree activeSpec="1"><Spec nodes="{gid0},{gid1}"><Sockets>
<Socket nodeId="{gid0}" itemId="1"/><Socket nodeId="{gid1}" itemId="2"/>
</Sockets></Spec></Tree>
<Items activeItemSet="1">
<Item id="1">Rarity: UNIQUE
可控变形
Diamond</Item>
<Item id="2">Rarity: UNIQUE
受控的蛻變
Diamond</Item>
<ItemSet id="1"/>
</Items></PathOfBuilding2>"#
    );
    let tw = common::locale(pobr_core::LocaleCode::ZhTw);
    let multi_dec = pobr_core::ClipboardDecoder::from_pack_with_locales(pack, &[zh, tw]).unwrap();
    let code = pobr_core::build_export::encode_pob_xml(&xml).unwrap();
    let imp_xml = pobr_core::import_build_code(&code, Some(pack), Some(&multi_dec)).unwrap();
    let rep_xml = common::eval_pack(pack, imp_xml.build, &[MaxLife]);
    assert!(!rep_xml.complete);
    common::assert_reason(&rep_xml, "jewel_limit_exceeded");
}

#[test]
fn wave3_zh_charm_slot_disambiguation_inevitable_crit_and_uses_no_charges() {
    use pobr_core::{BuildSpec, SlotKind};
    let (pack, zh, dec) = &*DATA;
    let add_slot = |build: &mut BuildSpec, id: &str, slot: SlotKind, stat: &str, value: f64| {
        build.packets.push(pobr_core::SourcePacket {
            instance_id: pobr_core::SourceInstanceId(id.into()),
            domain: pobr_core::SourceDomain::Item {
                slot,
                is_local_section: false,
            },
            provenance: pobr_core::Provenance::default(),
            slots: vec![pobr_core::StatSlot {
                stat_id: stat.into(),
                value,
                is_local: false,
            }],
        });
    };

    // 1. zh-CN `[Charm|咒符]栏 +1` resolves to global `num_charm_slots` across weapon/armour/jewellery
    //    (never belt-only `local_additional_charm_slots` on Weapons/Armour), while English Belt text
    //    `Has +1 Charm Slot` still resolves `local_additional_charm_slots`.
    for (line, locale, slot, expected) in [
        (
            "[Charm|咒符]栏 +1",
            pobr_core::LocaleCode::ZhCn,
            SlotKind::WeaponMain,
            "num_charm_slots",
        ),
        (
            "[Charm|咒符]栏 +1",
            pobr_core::LocaleCode::ZhCn,
            SlotKind::WeaponOff,
            "num_charm_slots",
        ),
        (
            "[Charm|咒符]栏 +1",
            pobr_core::LocaleCode::ZhCn,
            SlotKind::Armour,
            "num_charm_slots",
        ),
        (
            "[Charm|咒符]栏 +1",
            pobr_core::LocaleCode::ZhCn,
            SlotKind::Shield,
            "num_charm_slots",
        ),
        (
            "[Charm|咒符]栏 +1",
            pobr_core::LocaleCode::ZhCn,
            SlotKind::Jewellery,
            "num_charm_slots",
        ),
        (
            "Has +1 Charm Slot",
            pobr_core::LocaleCode::En,
            SlotKind::Jewellery,
            "local_additional_charm_slots",
        ),
    ] {
        let pobr_core::LineDecode::Resolved(cand) = dec.decode_line(line, locale, slot) else {
            panic!("charm slot line should decode for {slot:?}: {line}");
        };
        assert_eq!(cand.slots.len(), 1);
        assert_eq!(cand.slots[0].stat_id, expected, "slot={slot:?}");
        common::approx(cand.slots[0].value, 1.0);
    }

    // 2. Inevitable [Attack] Critical Hits decoded from clipboard/WeGame (marker `v0 == 1.0`)
    //    resolves its native -50% per-reroll penalty on Attacks, ignores Spells, and fails closed on v0 == 2.0.
    let crit_stat =
        "attack_hits_eventually_crit_with_critical_strike_multiplier_+%_final_per_failed_roll";
    let pobr_core::LineDecode::Resolved(decoded_crit) = dec.decode_line(
        "Inevitable Attack Critical Hits",
        pobr_core::LocaleCode::En,
        SlotKind::Jewellery,
    ) else {
        panic!("inevitable attack crit line should decode");
    };
    assert_eq!(decoded_crit.slots[0].stat_id, crit_stat);
    common::approx(decoded_crit.slots[0].value, 1.0);

    let mut atk = common::physical(100.);
    atk.weapons[0].base_crit_pct = 50.0;
    atk.scenario.apply_crit_average = true;
    add_slot(&mut atk, "amulet_crit", SlotKind::Jewellery, crit_stat, 1.0);
    let r_atk = common::checked(common::eval_pack(
        pack,
        atk.clone(),
        &[pobr_core::MetricId::MainHandAvgHit],
    ));
    let mut atk_native = common::physical(100.);
    atk_native.weapons[0].base_crit_pct = 50.0;
    atk_native.scenario.apply_crit_average = true;
    add_slot(
        &mut atk_native,
        "amulet_crit_native",
        SlotKind::Jewellery,
        crit_stat,
        -50.0,
    );
    let r_native = common::checked(common::eval_pack(
        pack,
        atk_native,
        &[pobr_core::MetricId::MainHandAvgHit],
    ));
    // Marker `1.0` matches native `-50.0` penalty exactly (50% crit -> 162.5 avg hit).
    common::approx(
        r_atk.metrics[&pobr_core::MetricId::MainHandAvgHit],
        r_native.metrics[&pobr_core::MetricId::MainHandAvgHit],
    );
    common::approx(r_atk.metrics[&pobr_core::MetricId::MainHandAvgHit], 162.5);

    // Malformed non-marker value (`v0 == 2.0`) stays fail-closed.
    let mut bad_crit = common::physical(100.);
    bad_crit.weapons[0].base_crit_pct = 50.0;
    add_slot(
        &mut bad_crit,
        "bad_crit",
        SlotKind::Jewellery,
        crit_stat,
        2.0,
    );
    let r_bad = common::eval_pack(pack, bad_crit, &[pobr_core::MetricId::MainHandAvgHit]);
    common::assert_rejected_stat(&r_bad, "unexecuted_mod_key", crit_stat);

    // Spells do not gain Attack inevitable crits.
    let mut sp = common::spell(&[pobr_core::DamageType::Fire], 100.);
    sp.base_crit_pct = 50.0;
    let mut spell_b = BuildSpec {
        spell_base: Some(sp),
        ..Default::default()
    };
    spell_b.scenario.apply_crit_average = true;
    add_slot(
        &mut spell_b,
        "amulet_spell",
        SlotKind::Jewellery,
        crit_stat,
        1.0,
    );
    let r_spell = common::checked(common::eval_pack(
        pack,
        spell_b,
        &[pobr_core::MetricId::MainHandAvgHit],
    ));
    // Standard 50% crit with +100% crit bonus -> 150 avg hit.
    common::approx(r_spell.metrics[&pobr_core::MetricId::MainHandAvgHit], 150.);

    // 3. `unique_local_flask_uses_no_charges`: works for Bloodwell & standalone flasks,
    //    and fails closed on Charms or invalid marker values (`v != 1.0`).
    let life_flask = "Metadata/Items/Flasks/FourFlaskLife7";
    let mut no_charge = BuildSpec {
        equipped_bases: vec![(SlotKind::Flask, life_flask.into())],
        packets: vec![pobr_core::SourcePacket {
            instance_id: pobr_core::SourceInstanceId("flask:no_charge".into()),
            domain: pobr_core::SourceDomain::Item {
                slot: SlotKind::Flask,
                is_local_section: true,
            },
            provenance: pobr_core::Provenance {
                entity_id: life_flask.into(),
                unique: Some(true),
                ..Default::default()
            },
            slots: vec![pobr_core::StatSlot {
                stat_id: "unique_local_flask_uses_no_charges".into(),
                value: 1.0,
                is_local: true,
            }],
        }],
        ..Default::default()
    };
    let r_fl = common::checked(common::eval_pack(pack, no_charge.clone(), &[MaxLife]));
    assert_eq!(r_fl.flasks.len(), 1);
    assert_eq!(r_fl.flasks[0].charges_used, 0);
    common::approx(r_fl.flasks[0].on_use["uses_no_charges"], 1.0);
    common::approx(r_fl.flasks[0].on_use["cooldown_seconds"], 1.0);

    // Invalid marker value `2.0` fails closed.
    no_charge.packets[0].slots[0].value = 2.0;
    let r_fl_bad = common::eval_pack(pack, no_charge, &[MaxLife]);
    common::assert_rejected_stat(
        &r_fl_bad,
        "unmapped_stat_id",
        "unique_local_flask_uses_no_charges",
    );

    // WeGame import of `使用时无需充能` on a Life Flask settles cleanly with 0 unmatched lines.
    let wg_flask = serde_json::json!({
        "format": "wegame",
        "version": 1,
        "role": { "level": 90, "class_name": "战士" },
        "equipments": [{
            "inventoryId": "Flask",
            "typeLine": "终极生命药剂",
            "name": "测试药剂",
            "frameType": 3,
            "x": 0,
            "explicitMods": ["使用时无需充能"]
        }]
    })
    .to_string();
    let imp_fl = import_wegame_json(&wg_flask, pack, Some(zh), dec).unwrap();
    assert_eq!(imp_fl.summary.unmatched_item_lines, 0);
    let rep_fl = common::checked(common::eval_pack(pack, imp_fl.build, &[MaxLife]));
    assert_eq!(rep_fl.flasks[0].charges_used, 0);
    common::approx(rep_fl.flasks[0].on_use["uses_no_charges"], 1.0);
}
