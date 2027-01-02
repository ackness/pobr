use std::assert_matches;
use std::collections::BTreeSet;
use std::fs;

use pobr_core::{
    BuildSpec, ClipboardDecoder, GamePack, LineDecode, LocaleCode, LocalePack, MetricId, SlotKind,
    SourceDomain,
};

pub mod common;

const TW_ATTACK_SPEED: &str = "增加20%攻擊速度";

fn input_bytes(id: &str) -> Vec<u8> {
    let file = match id {
        "POBR_NEXT_PACK" => "game-pack.json",
        "POBR_NEXT_LOCALE_EN" => "locale-en.json",
        "POBR_NEXT_LOCALE_CN" => "locale-zh-CN.json",
        "POBR_NEXT_LOCALE_TW" => "locale-zh-TW.json",
        other => panic!("unknown data env var {other}"),
    };
    fs::read(common::data_path(id, file)).expect(id)
}

#[test]
fn pack_lookups_are_independent_of_input_order() {
    let mut pack = (*common::load_pack()).clone();
    let node = pack.passives[0].clone();
    let item = pack.base_items[0].clone();
    let modifier = pack.mods[0].clone();
    let skill = pack
        .skill_sets
        .iter()
        .find(|s| s.is_primary)
        .unwrap()
        .clone();
    let level = pack.skill_levels[0].clone();
    pack.skill_levels.reverse();
    pack.passives.reverse();
    pack.base_items.reverse();
    pack.mods.reverse();
    pack.skill_sets.reverse();
    pack.sort_for_lookup();
    assert_eq!(
        pack.find_skill_level(&level.effect_id, level.set_index, level.level),
        Some(&level)
    );
    assert_eq!(pack.passive(node.graph_id), Some(&node));
    assert_eq!(pack.base_item(&item.id), Some(&item));
    assert_eq!(pack.item_mod(&modifier.id), Some(&modifier));
    assert_eq!(pack.primary_skill_set(&skill.effect_id), Some(&skill));
    assert!(pack.skill_set("nonexistent-effect", 0).is_none());
    assert!(pack.skill_set(&skill.effect_id, u8::MAX).is_none());
}

#[test]
fn m1_full_domains_and_referential_integrity() {
    let pack = common::load_pack();
    assert_eq!(pack.meta.schema_version, 18);
    for (id, colour) in [
        ("SupportAddedFireDamagePlayer", 1),
        ("SupportAddedLightningDamagePlayer", 2),
        ("SupportAddedChaosDamagePlayer", 3),
        ("SupportArbitersCallingPlayer", 4),
    ] {
        assert_eq!(pack.primary_skill_set(id).unwrap().support_colour, colour);
    }
    assert_eq!(pack.constants, Default::default());
    assert_eq!(pack.jewel_radii["Medium"], [966, 924, 1176]);
    for (id, cap) in [
        ("SupportCombustionPlayer", 40),
        ("ChaosFrogExplosionPlayer", 40),
        ("SupportAddedChaosDamagePlayer", 0),
        ("TriggeredManaFlarePlayer", 0),
    ] {
        assert_eq!(pack.primary_skill_set(id).unwrap().socket_level_cap, cap);
    }
    assert_eq!(pack.meta.realm, "international");

    // GamePack CSD must contain ONLY canonical English (lang = None).
    assert!(!pack.csd.is_empty());
    assert!(
        pack.csd.iter().all(|c| c.lang.is_none()),
        "GamePack.csd must not carry non-English translations"
    );

    // Passive tree graph: >5000 nodes, all connections closed.
    assert!(pack.passives.len() > 5_000);
    let graph_ids: BTreeSet<u32> = pack.passives.iter().map(|n| n.graph_id).collect();
    assert_eq!(graph_ids.len(), pack.passives.len());
    for node in &pack.passives {
        for &target in &node.connections {
            assert!(graph_ids.contains(&target), "dangling edge -> {target}");
        }
    }

    // Base items: 100% of implicit_mods resolve to compiled pack.mods.
    assert!(pack.base_items.len() > 5_000);
    let mod_ids: BTreeSet<&str> = pack.mods.iter().map(|m| m.id.as_str()).collect();
    let mut implicit_refs = 0usize;
    for b in &pack.base_items {
        for m in &b.implicit_mods {
            implicit_refs += 1;
            assert!(mod_ids.contains(m.as_str()), "dangling implicit mod {m}");
        }
    }
    assert!(implicit_refs > 900, "expected >900 resolved implicit refs");

    // Primary StatSet join regression checks (VolatileDeadPlayer L1 & CrushingFearPlayer L1).
    let vd = pack
        .find_skill_level("VolatileDeadPlayer", 0, 1)
        .expect("VolatileDeadPlayer level 1");
    assert_eq!(vd.spell_crit_chance, Some(700));

    let cf = pack
        .find_skill_level("CrushingFearPlayer", 0, 1)
        .expect("CrushingFearPlayer level 1");
    assert_eq!(cf.base_multiplier, Some(1000));

    assert!(pack.skill_sets.iter().any(|s| !s.quality_stats.is_empty()));
    assert!(pack.skill_levels.iter().any(|s| s.set_index > 0));
    assert!(
        pack.skill_sets
            .iter()
            .any(|s| s.is_support && !s.allowed_skill_types.is_empty())
    );
    assert_eq!(pack.monster_levels.len(), 100);
    assert_eq!(pack.monster_level(82).unwrap().leech_resistance, [9316; 2]);
    assert_eq!(pack.constants.effective_max_damage_for_leech, 40000.);
    assert!(pack.monster_levels[81].ally_life > 0);
    assert!(pack.monster_levels[81].minion_damage > 0.0);
    assert!(pack.monster_varieties.len() > 1_000);
    assert!(
        pack.monster_varieties
            .iter()
            .any(|m| !m.base_damage_ignores_attack_speed)
    );
    assert!(pack.minion_level_scaling.len() >= 30);
}

#[test]
fn m1_locale_pack_decoupled_from_calc_and_drives_decoding() {
    let pack = common::load_pack();
    let [en, tw, cn] = [LocaleCode::En, LocaleCode::ZhTw, LocaleCode::ZhCn].map(common::locale);

    // Honest realm metadata: international facts must never be mislabeled as china.
    for locale in [en, tw, cn] {
        assert_eq!(locale.meta.schema_version, 2);
        assert_eq!(locale.meta.realm, "international");
        locale.validate_against(&pack).expect("locale matches pack");
    }

    let decode_weapon = |decoder: &ClipboardDecoder, text, loc| {
        let rows = decoder
            .decode_block(text, loc, SlotKind::WeaponMain)
            .unwrap();
        let [line] = rows.try_into().unwrap();
        line
    };
    let resolved_slots = |line| match line {
        LineDecode::Resolved(c) => c.slots,
        other => panic!("expected resolved line, got {other:?}"),
    };

    // Without LocalePacks, GamePack decodes English but NOT Traditional Chinese.
    let en_only = ClipboardDecoder::from_pack(&pack);
    let en_line = decode_weapon(&en_only, "20% increased Attack Speed", LocaleCode::En);
    let en_slots = resolved_slots(en_line);
    let tw_without_loc = decode_weapon(&en_only, TW_ATTACK_SPEED, LocaleCode::ZhTw);
    assert_matches!(tw_without_loc, LineDecode::Unmatched { .. });

    // With LocalePacks attached, zh-TW/zh-CN decoding is driven by LocalePack.
    let with_loc = ClipboardDecoder::from_pack_with_locales(&pack, &[tw, cn]).expect("locales");
    let tw_slots = resolved_slots(decode_weapon(&with_loc, TW_ATTACK_SPEED, LocaleCode::ZhTw));
    assert_eq!(en_slots, tw_slots);

    // The shared native roll must apply to the weapon without a locale or game pack.
    let mut b = common::physical(100.);
    b.packets.push(common::item_with_slots(
        "weapon",
        SlotKind::WeaponMain,
        tw_slots,
    ));
    common::assert_values(b, [(MetricId::MainHandAps, 1.2)]);

    check_mixed_import(&pack, &en_only, &with_loc);

    let ward = [
        ("Lose 50% of current Runic Ward when Effect ends to gain\n200% of that amount as Guard for 10 seconds", LocaleCode::En),
        ("效果结束时，失去当前 50% 的符文结界，\n并获得等同于其 200% 的防卫，持续 10 秒", LocaleCode::ZhCn),
        ("當效果結束時，失去等同於當前符文保護的50%，\n以獲得等同於該數值200%的守護，持續10秒", LocaleCode::ZhTw),
    ].map(|(text, loc)| {
        let decode = |lang| with_loc.decode_block(text, lang, SlotKind::Flask).unwrap();
        let mut rows = decode(Some(loc));
        assert_eq!(rows.len(), 1);
        let slots = resolved_slots(rows.remove(0));
        assert_matches!(decode(None).as_slice(), [LineDecode::Resolved(c)]
            if c.source_locale == Some(loc) && c.source_lines == Some(2) && c.slots == slots);
        slots
    });
    assert_eq!(ward[0], ward[1]);
    assert_eq!(ward[0], ward[2]);
    assert_eq!(
        ward[0].iter().map(|s| s.value).collect::<Vec<_>>(),
        [50., 200., 10000.]
    );

    // Native jewel selectors follow the gem across edits and locales.
    let read = |text, loc| resolved_slots(with_loc.decode_line(text, loc, SlotKind::Jewel));
    let mut jewel = common::item_pkt("prism", SlotKind::Jewel, &[]);
    jewel.slots = read("+2 to Level of all Spark Skills", LocaleCode::En);
    assert_eq!(jewel.slots, read("所有电球技能等级 +2", LocaleCode::ZhCn));
    assert_eq!(jewel.slots, read("全部電球技能+2等級", LocaleCode::ZhTw));
    let affinity = read("Grants Greater Fulmination Affinity", LocaleCode::En);
    for label in ["獲得高階雷霆親和", "獲得高階雷鳴親和"] {
        assert_eq!(affinity, read(label, LocaleCode::ZhTw));
    }
    let metric = MetricId::MainHandAvgHit;
    let eval = |id, n, packets| {
        let b = BuildSpec {
            skill_level: Some((String::from(id), n)),
            packets,
            ..Default::default()
        };
        common::eval_pack(&pack, b, &[metric])
    };
    for (id, level) in [("SparkPlayer", 3), ("ArcPlayer", 1)] {
        let r = eval(id, 1, vec![jewel.clone()]);
        assert!(r.metrics[&metric] > 0.);
        assert_eq!(r.metrics, eval(id, level, vec![]).metrics);
    }
    jewel.slots.pop();
    common::assert_reason(&eval("SparkPlayer", 1, vec![jewel]), "unmapped_stat_id");

    let mut bad = tw.clone();
    bad.meta.game_patch = "0.0.0".into();
    assert!(bad.validate_against(&pack).is_err());
}

fn check_mixed_import(pack: &GamePack, en_only: &ClipboardDecoder, with_loc: &ClipboardDecoder) {
    use LocaleCode::*;
    let mixed = r#"<PathOfBuilding2><Build level="75" className="Witch"/>
    <Items><Item id="1">Rarity: RARE
Mixed
Iron Ring
Implicits: 0
+17 to maximum Life
{tags:life}+50 生命上限
+31最大生命
Unknown future modifier</Item>
    <ItemSet id="1"><Slot name="Ring 1" itemId="1"/></ItemSet></Items></PathOfBuilding2>"#;
    let code = pobr_core::build_export::encode_pob_xml(mixed).unwrap();
    let import = |dec| pobr_core::import_build_code(&code, Some(pack), Some(dec)).unwrap();
    assert_eq!(import(en_only).summary.unmatched_item_lines, 3);
    let imported = import(with_loc);
    assert_eq!(imported.summary.unmatched_item_lines, 1);
    let packets = &imported.build.packets;
    assert_eq!(packets.len(), 3);
    let expected = [(En, 17.), (ZhCn, 50.), (ZhTw, 31.)];
    let slot = SlotKind::Jewellery;
    for (packet, (locale, value)) in packets.iter().zip(expected) {
        assert_eq!(packet.domain, SourceDomain::Clipboard { locale, slot });
        assert_eq!(packet.slots[0].stat_id, "base_maximum_life");
        assert_eq!(packet.slots[0].value, value);
    }
    assert_eq!(packets[1].provenance.mod_tags.as_deref(), Some("life"));

    // Cross-locale synonym: "免疫流血" resolves cleanly to immune_to_bleeding (not Ambiguous).
    let bleed = with_loc.decode_line("免疫流血", None, SlotKind::Jewellery);
    assert_matches!(
        bleed,
        LineDecode::Resolved(c) if c.stat_ids == ["immune_to_bleeding"]
    );

    // Unsigned zh-CN resistance override ("火焰抗性 17%") prefers non-`:+` over signed bonus,
    // signed bonus ("火焰抗性 +17%") resolves to base_*_resistance_%, and negative stays Ambiguous.
    for (line, expected) in [
        ("火焰抗性 17%", "fire_damage_resistance_is_%"),
        ("冰霜抗性 0%", "cold_damage_resistance_is_%"),
        ("闪电抗性 30%", "lightning_damage_resistance_is_%"),
        ("火焰抗性 +17%", "base_fire_damage_resistance_%"),
    ] {
        let got = with_loc.decode_line(line, LocaleCode::ZhCn, SlotKind::Jewellery);
        assert_matches!(got, LineDecode::Resolved(c) if c.stat_ids == [expected], "{line}");
    }
    assert_matches!(
        with_loc.decode_line("火焰抗性 -17%", LocaleCode::ZhCn, SlotKind::Jewellery),
        LineDecode::Ambiguous { .. }
    );

    // zh-TW unclosed bracket in official keystone_auto_invocation template still decodes cleanly,
    // and exact semantic synonyms resolve without ambiguity.
    let auto_inv = "祈願技能改為每2秒觸發法術\n\
        祈願技能在觸發法術期間無法獲得能量\n\
        祈求法術消耗50%更少能量";
    let auto_rows = with_loc
        .decode_block(auto_inv, LocaleCode::ZhTw, SlotKind::Jewellery)
        .unwrap();
    assert_matches!(
        auto_rows.as_slice(),
        [LineDecode::Resolved(c)] if c.stat_ids == ["keystone_auto_invocation"] && c.source_lines == Some(3)
    );
    for (line, expected, val) in [
        (
            "在任何藥劑效果期間，增加17%攻擊和施法速度",
            "attack_and_cast_speed_+%_during_flask_effect",
            17.,
        ),
        (
            "對帶有印記的敵人增加17%暴擊率",
            "critical_strike_chance_+%_vs_marked_enemies",
            17.,
        ),
        (
            "盟友有10%機率擊中時造成中毒",
            "companion_chance_to_poison_on_hit_%",
            10.,
        ),
    ] {
        let got = with_loc.decode_line(line, LocaleCode::ZhTw, SlotKind::Jewellery);
        assert_matches!(
            got,
            LineDecode::Resolved(c) if c.stat_ids == [expected] && c.slots[0].value == val,
            "{line}"
        );
    }
    let cn_marked = with_loc.decode_line(
        "对抗标记的敌人时，暴击率提高 17%",
        LocaleCode::ZhCn,
        SlotKind::Jewellery,
    );
    assert_matches!(
        cn_marked,
        LineDecode::Resolved(c)
            if c.stat_ids == ["critical_strike_chance_+%_against_enemies_marked_by_you"]
                && c.slots[0].value == 17.
    );

    // `\n\n` templates also decode cleanly in zh-CN and zh-TW (both raw and blank-stripped).
    let cn_overgrown = "你的近战图腾可以蔓生\n\n\
        蔓生图腾使用的技能具有：\n\
        •裂缝额外分叉一次\n\
        •打击造成溅射伤害\n\
        •猛击有 20% 的几率额外造成一次余震";
    for text in [cn_overgrown.to_owned(), cn_overgrown.replace("\n\n", "\n")] {
        let rows = with_loc
            .decode_block(&text, LocaleCode::ZhCn, SlotKind::Jewellery)
            .unwrap();
        assert_matches!(
            rows.as_slice(),
            [LineDecode::Resolved(c)] if c.stat_ids == ["melee_totems_are_overgrown"]
        );
    }
}

#[test]
fn resolve_equipped_bases_rejects_duplicate_non_weapon_hand_items() {
    let pack = common::load_pack();
    let sword = pack
        .base_items
        .iter()
        .find(|b| b.id.contains("/OneHandSwords/"))
        .unwrap()
        .id
        .clone();
    let shield = pack
        .base_items
        .iter()
        .find(|b| b.id.contains("/Shields/"))
        .unwrap()
        .id
        .clone();
    let sceptre = pack
        .base_items
        .iter()
        .find(|b| b.id.contains("/Sceptres/"))
        .unwrap()
        .id
        .clone();
    for pair in [
        vec![
            (SlotKind::WeaponOff, shield.clone()),
            (SlotKind::WeaponOff, sword),
        ],
        vec![
            (SlotKind::WeaponOff, sceptre.clone()),
            (SlotKind::WeaponOff, sceptre),
        ],
    ] {
        let build = BuildSpec {
            equipped_bases: pair,
            skip_base_implicits: true,
            ..Default::default()
        };
        let r = common::eval_pack(&pack, build, &[MetricId::Armour]);
        common::assert_reason(&r, "duplicate_weapon_slot");
    }
}

#[test]
fn shared_wording_never_selects_a_stat_or_unit_by_pack_order() {
    use LocaleCode::*;
    let cn = common::locale(LocaleCode::ZhCn);
    let life = cn
        .csd
        .iter()
        .find(|r| r.ids == ["base_maximum_life"])
        .unwrap();
    let mut mana = life.clone();
    mana.ids[0] = "base_maximum_mana".into();
    let mut scaled = life.clone();
    scaled.branches[0].units = vec![[10., 0.]];
    for other in [&mana, &scaled] {
        let pair = [(ZhCn, life), (ZhTw, other)];
        for records in [pair, [pair[1], pair[0]]] {
            let mut decoder = ClipboardDecoder::default();
            for (lang, r) in records {
                decoder.add_locale_templates(lang, std::slice::from_ref(r), &Default::default());
            }
            let read = |loc| decoder.decode_line("+50 生命上限", loc, SlotKind::Jewellery);
            assert_matches!(read(None), LineDecode::Ambiguous { candidates, .. } if candidates.len() == 2);
            assert_matches!(read(Some(ZhCn)), LineDecode::Resolved(c) if c.slots[0].value == 50.);
        }
    }
}

#[test]
fn planner_preserves_multiple_reservation_counts() {
    use pobr_core::{BuildDocument, export_planner_file, import_planner_file};
    let pack = common::load_pack();
    let source = r#"{"name":"Minions","passives":[],"skills":[{"id":"Metadata/Items/Gems/SkillGemSkeletalSniper","additional_text":"Level 20, 0% Quality"}]}"#;
    for count in [None, Some(0), Some(3), Some(u16::MAX)] {
        let mut first = import_planner_file(source, &pack, None).unwrap();
        first.meta.skill_groups[0].gems[0].count = count;
        first.imported.build.reservation_groups.as_mut().unwrap()[0].gems[0].count = count;
        let out = export_planner_file(
            BuildDocument {
                build: first.imported.build,
                meta: first.meta,
            },
            &pack,
            None,
        )
        .unwrap();
        let after = import_planner_file(&out.json, &pack, None).unwrap();
        let gem = &after.imported.build.reservation_groups.unwrap()[0].gems[0];
        assert_eq!((gem.level, gem.count), (20, count));
    }
    let monster = "Metadata/Monsters/PlagueBringer/PlagueBringer";
    let bound = source
        .replace("SkillGemSkeletalSniper", "SkillGemSummonSpectre")
        .replace(
            "0% Quality",
            &format!("0% Quality, Count 2, Monster {monster}"),
        );
    let first = import_planner_file(&bound, &pack, None).unwrap();
    let out = export_planner_file(
        BuildDocument {
            build: first.imported.build,
            meta: first.meta,
        },
        &pack,
        None,
    )
    .unwrap();
    let after = import_planner_file(&out.json, &pack, None).unwrap();
    let gem = &after.imported.build.reservation_groups.unwrap()[0].gems[0];
    assert_eq!(
        (gem.count, gem.skill_minion.as_deref()),
        (Some(2), Some(monster))
    );
    assert!(import_planner_file(&bound.replace(monster, "unknown"), &pack, None).is_err());
    let note = source.replace("Level 20, 0% Quality", "Keep this note");
    let mut first = import_planner_file(&note, &pack, None).unwrap();
    let gem = &mut first.imported.build.reservation_groups.as_mut().unwrap()[0].gems[0];
    gem.count = Some(3);
    gem.level = 20;
    first.meta.skill_groups.clear();
    let out = export_planner_file(
        BuildDocument {
            build: first.imported.build,
            meta: first.meta,
        },
        &pack,
        None,
    )
    .unwrap();
    assert!(out.json.contains("Keep this note"));
    let after = import_planner_file(&out.json, &pack, None).unwrap();
    let session = pobr_core::Session::open_with_pack(after.imported.build, pack).unwrap();
    let budget = session
        .eval(&[pobr_core::MetricId::Spirit])
        .spirit_budget
        .unwrap();
    assert_eq!(budget.reserved, Some(90.));
}

#[test]
fn planner_v1_ids_hints_and_invalid_files() {
    use pobr_core::{BuildDocument, export_planner_file, import_planner_file};
    use serde_json::json;
    let pack = common::load_pack();
    let en = common::locale(LocaleCode::En);
    let source = json!({
        "name":"Test","author":"A","link":"https://example.org","description":"笔记","ascendancy":"Witch1",
        "passives":["lightning14",{"id":"duelist_class_start14_","weapon_set":2,"additional_text":"Attribute: dex","level_interval":[2,9]}],
        "skills":[{"id":"Metadata/Items/Gems/SkillGemFireball","additional_text":"Level 18, 12% Quality","level_interval":[2,18],
                    "support_skills":[{"id":"Metadata/Items/Gem/SupportGemAcrimony","additional_text":"Level 2"}]},
                  "Metadata/Items/Gems/SkillGemHeraldOfAsh"],
        "inventory_slots":[{"inventory_id":"Helm1","additional_text":"A suggestion","level_interval":4}]
    });
    let import = |s: &str| import_planner_file(s, &pack, Some(en));
    let export = |build, meta| {
        let out = export_planner_file(BuildDocument { build, meta }, &pack, Some(en)).unwrap();
        let data: serde_json::Value = serde_json::from_str(&out.json).unwrap();
        (out, data)
    };
    let first = import(&source.to_string()).unwrap();
    let b = &first.imported.build;
    assert_eq!(
        (
            b.level,
            b.class_name.as_str(),
            first.meta.ascendancy_name.as_str()
        ),
        (1, "Witch", "Infernalist")
    );
    assert_eq!(b.allocated_passives, [4]);
    assert_eq!(first.meta.weapon_set_nodes[1], [9]);
    assert_eq!(b.passive_attribute_choices, [(9, "dex".into())]);
    assert_eq!(b.skill_level, Some(("FireballPlayer".into(), 18)));
    assert_eq!(b.skill_quality, 12);
    assert_eq!(
        b.linked_support_levels,
        [("SupportAcrimonyPlayer".into(), 2)]
    );
    assert_eq!(b.active_buffs, [("HeraldOfAshPlayer".into(), 1)]);
    assert!(b.equipped_bases.is_empty());
    let (out, data) = export(b.clone(), first.meta);
    assert!(out.warnings.is_empty());
    for k in ["name", "author", "link", "description", "ascendancy"] {
        assert_eq!(data[k], source[k]);
    }
    assert_eq!(
        data["inventory_slots"][0]["additional_text"],
        "A suggestion"
    );
    assert_eq!(data["passives"][1]["level_interval"], json!([2, 9]));
    assert_eq!(data["skills"][0]["level_interval"], json!([2, 18]));
    assert_eq!(import(&out.json).unwrap().imported, first.imported);
    let mut variant = source.clone();
    variant["passives"] =
        json!([{"id":"spell_and_minion_damage1","weapon_set":0,"level_interval":[2,9]}]);
    let v = import(&variant.to_string()).unwrap();
    assert_eq!(v.imported.build.allocated_passives, [4739]);
    let (_, data) = export(v.imported.build, v.meta);
    assert_eq!(data["passives"], variant["passives"]);

    let mut swapped = source.clone();
    swapped["skills"][0]["weapon_set"] = json!(2);
    swapped["skills"].as_array_mut().unwrap().truncate(1);
    let mut second = import(&swapped.to_string()).unwrap();
    assert_eq!(second.meta.active_weapon_set, 2);
    assert_eq!(second.imported.build.allocated_passives, [4, 9]);
    second.imported.build.passive_variant_overrides.push((9, 2));
    second.meta.items.extend([
        ("Weapon 1 Swap".into(), "Rarity: NORMAL\nBone Wand".into()),
        ("Jewel 344".into(), "Ruby".into()),
    ]);
    let (saved, data) = export(second.imported.build, second.meta);
    assert_eq!(saved.warnings.len(), 2);
    assert_eq!(data["inventory_slots"][1]["inventory_id"], "Weapon2");
    assert!(
        import(&saved.json)
            .unwrap()
            .imported
            .build
            .equipped_bases
            .is_empty()
    );
    assert!(import(r#"{"name":"Empty","passives":[],"skills":[],"inventory_slots":[]}"#).is_ok());
    for bad in [
        "{",
        "[]",
        "{}",
        r#"{"name":"Only"}"#,
        r#"{"name":"a","name":"b","skills":[],"passives":[]}"#,
    ] {
        assert!(import(bad).is_err());
    }
    for (key, value) in [
        ("items", json!([])),
        ("format", json!("unknown")),
        ("passives", json!(null)),
        ("skills", json!({})),
        ("inventory_slots", json!([{}])),
        ("passives", json!([{"id":"lightning14","weapon_set":4}])),
        (
            "passives",
            json!(["lightning14",{"id":"lightning14","weapon_set":2}]),
        ),
        ("skills", json!([{"id":"bad","level_interval":[10,2]}])),
        ("skills", json!(["UnknownGem"])),
        ("ascendancy", json!("Unknown")),
    ] {
        let mut bad = source.clone();
        bad[key] = value;
        assert!(import(&bad.to_string()).is_err(), "accepted {key}");
    }
}

#[test]
fn shared_store_pins_sessions_and_replaces_locale_templates_atomically() {
    let mut store = pobr_core::SessionStore::default();
    let tw = input_bytes("POBR_NEXT_LOCALE_TW");
    assert!(store.load_locale(&tw).is_err());
    store.load_pack(&input_bytes("POBR_NEXT_PACK")).unwrap();
    let id = store.open(BuildSpec::default()).unwrap();
    let original = store.get(id).unwrap().pack().unwrap().clone();
    store.load_locale(&tw).unwrap();
    let decode = |store: &pobr_core::SessionStore| {
        store.decoder().unwrap().decode_line(
            TW_ATTACK_SPEED,
            LocaleCode::ZhTw,
            SlotKind::WeaponMain,
        )
    };
    let mut replacement = LocalePack {
        meta: store.locale("zh-TW").unwrap().meta.clone(),
        ..Default::default()
    };
    let valid = serde_json::to_vec(&replacement).unwrap();
    replacement.meta.game_patch = "mismatch".into();
    assert!(
        store
            .load_locale(&serde_json::to_vec(&replacement).unwrap())
            .is_err()
    );
    assert_matches!(decode(&store), LineDecode::Resolved(_));
    store.load_locale(&valid).unwrap();
    assert_matches!(decode(&store), LineDecode::Unmatched { .. });
    store
        .load_pack(&serde_json::to_vec(&common::empty_pack()).unwrap())
        .unwrap();
    assert!(store.locale("zh-TW").is_none());
    assert!(std::sync::Arc::ptr_eq(
        &original,
        store.get(id).unwrap().pack().unwrap()
    ));
    assert!(!std::ptr::eq(original.as_ref(), store.pack().unwrap()));
    assert!(store.close(id));
    assert!(store.get(id).is_err());
    assert!(!store.close(id));
}
