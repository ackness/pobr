use super::*;

pub fn gem_catalog_names_survive_shared_base_names() {
    // Herald of Ice shares its base name with the unique-granted copy; the
    // ordinary gem must still get its name instead of its metadata id.
    let game = pobr_gamedata::GameData::new(pobr_gamedata::current_data_dir());
    let mut data = pobr_build::BuildData::load(&game).unwrap();
    let zh_names = game.base_item_names("zh-TW").unwrap();
    let cn_names = game.base_item_names("zh-CN").unwrap();
    let entries = gem_catalog_entries(&data, &zh_names, &cn_names);
    let raw: Vec<_> = entries
        .iter()
        .filter(|row| row.name.starts_with("Metadata/"))
        .map(|row| (&row.skill_id, &row.name))
        .collect();
    assert!(raw.is_empty(), "gem names fell back to ids: {raw:?}");
    for (skill_id, gem_id, name) in [
        (
            "HeraldOfIcePlayer",
            "Metadata/Items/Gems/SkillGemHeraldOfIce",
            "Herald of Ice",
        ),
        (
            "UniqueHeraldOfIcePlayer",
            "Metadata/Items/Gems/UniqueSkillGemHeraldOfIce",
            "Herald of Ice",
        ),
        (
            "SupportUnleashPlayer",
            "Metadata/Items/Gems/SupportGemUnleash",
            "Unleash",
        ),
    ] {
        let row = entries.iter().find(|row| row.skill_id == skill_id).unwrap();
        assert_eq!(row.name, name, "{skill_id}");
        assert_eq!(row.name_zh_cn.as_ref(), cn_names.get(gem_id), "{skill_id}");
    }
    // The public staff Unleash (Intelligence) beats the ascendancy copy,
    // which grants the same effect but requires no attributes.
    let unleash = entries
        .iter()
        .find(|row| row.skill_id == "UnleashPlayer")
        .unwrap();
    assert_eq!(unleash.colour, Some("int"));

    // A named base beats an unnamed one that would win on id.
    data.base_item_names
        .remove("Metadata/Items/Gems/SupportGemColdPenetration");
    let entries = gem_catalog_entries(&data, &zh_names, &cn_names);
    let pen = entries
        .iter()
        .find(|row| row.skill_id == "SupportElementalPenetrationPlayer")
        .unwrap();
    assert_eq!(pen.name, "Elemental Penetration");
}

pub fn gem_catalog_canonical_rows_ignore_insertion_order() {
    let game = pobr_gamedata::GameData::new(pobr_gamedata::current_data_dir());
    let mut data = pobr_build::BuildData::load(&game).unwrap();
    let zh_names = game.base_item_names("zh-TW").unwrap();
    let cn_names = game.base_item_names("zh-CN").unwrap();
    let all_gems = std::mem::take(&mut data.skill_gems);
    let duplicate_families = all_gems
        .values()
        .filter(|gem| {
            matches!(
                gem.granted_effect_id.as_deref(),
                Some(
                    "SupportEmpoweredSparksPlayer"
                        | "DoLiterallyNothingPlayer"
                        | "SummonSkeletalSnipersPlayer"
                        | "UnleashPlayer"
                )
            )
        })
        .cloned()
        .collect::<Vec<_>>();
    const PUBLIC_UNLEASH: &str = "Metadata/items/Gems/SkillGemStaffUnleash";
    // Two bases with identical data (both "Skeletal Sniper"); the stable id
    // decides, and either gives the same row.
    const PUBLIC_SNIPER: &str = "Metadata/Items/Gems/SkillGemSkeletalSniper";
    // These real-data pairs tie on level. Raise only the public Unleash's
    // requirement in this fixture: the lower-level ascendancy copy, which
    // requires no attributes, must still lose, with the entire public gem
    // row preserved.
    let named_candidates = duplicate_families
        .iter()
        .filter(|gem| {
            matches!(
                gem.granted_effect_id.as_deref(),
                Some("SummonSkeletalSnipersPlayer" | "UnleashPlayer")
            )
        })
        .cloned()
        .map(|mut gem| {
            if gem.id == PUBLIC_UNLEASH {
                gem.min_level_req = 20;
            }
            gem
        })
        .collect::<Vec<_>>();
    // Unknown11 sorts before Unknown4 but requires level 32 instead of 7.
    // Unknown5 ties Unknown4's level, but has a later id and another colour.
    let level_candidates = [
        "Metadata/Items/Gems/SkillGemUnknown11",
        "Metadata/Items/Gems/SkillGemUnknown4",
        "Metadata/Items/Gems/SkillGemUnknown5",
    ]
    .map(|id| all_gems[id].clone())
    .to_vec();
    for (mut candidates, canonical_ids) in [
        (
            duplicate_families,
            vec![
                "Metadata/Items/Gems/SupportGemEmpoweredSparks",
                "Metadata/Items/Gems/ReservationSkillGemUnknown1",
                PUBLIC_SNIPER,
                PUBLIC_UNLEASH,
            ],
        ),
        (named_candidates, vec![PUBLIC_SNIPER, PUBLIC_UNLEASH]),
        (
            level_candidates,
            vec!["Metadata/Items/Gems/SkillGemUnknown4"],
        ),
    ] {
        // The expected full rows come from only the known canonical bases,
        // preserving real effect forms, aliases and localization sidecars.
        data.skill_gems = canonical_ids
            .iter()
            .map(|id| ((*id).to_owned(), all_gems[*id].clone()))
            .collect();
        let expected = gem_catalog_entries(&data, &zh_names, &cn_names);
        assert_eq!(expected.len(), canonical_ids.len());
        for id in &canonical_ids {
            let gem = &all_gems[*id];
            let row = expected
                .iter()
                .find(|row| Some(&row.skill_id) == gem.granted_effect_id.as_ref())
                .unwrap();
            assert_eq!(row.name_zh_tw.as_ref(), zh_names.get(*id));
            assert_eq!(row.name_zh_cn.as_ref(), cn_names.get(*id));
            match *id {
                PUBLIC_UNLEASH => {
                    assert_eq!(row.name, "Unleash");
                    assert_eq!(row.colour, Some("int"));
                }
                PUBLIC_SNIPER => assert_eq!(row.name, "Skeletal Sniper"),
                _ => {}
            }
        }
        let expected = serde_json::to_value(expected).unwrap();
        candidates.sort_by(|a, b| a.id.cmp(&b.id));
        // Rebuild the HashMap in every rotation of both insertion orders;
        // repeated reads of one map would not expose first-entry selection.
        for reverse in [false, true] {
            if reverse {
                candidates.reverse();
            }
            for offset in 0..candidates.len() {
                data.skill_gems = candidates[offset..]
                    .iter()
                    .chain(&candidates[..offset])
                    .map(|gem| (gem.id.clone(), gem.clone()))
                    .collect();
                let actual = gem_catalog_entries(&data, &zh_names, &cn_names);
                assert_eq!(
                    serde_json::to_value(actual).unwrap(),
                    expected,
                    "reverse={reverse}, offset={offset}"
                );
            }
        }
    }
}
