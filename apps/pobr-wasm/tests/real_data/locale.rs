use pobr_wasm::build_api::{
    available_locales_json, game_name, parse_localized_lines_json, translate_lines_json,
};

#[test]
fn mod_lines_translate_by_locale_code() {
    let dir = pobr_gamedata::current_data_dir();
    pobr_wasm::init_data_from_dir(&dir.to_string_lossy()).unwrap();
    let english =
        r#"["+50 to maximum Life","33% increased maximum Energy Shield","An unknown mod line"]"#;
    let rendered: Vec<String> =
        serde_json::from_str(&translate_lines_json("zh-CN", english).unwrap()).unwrap();
    assert_eq!(
        rendered,
        [
            "+50 生命上限",
            "能量护盾上限提高 33%",
            "An unknown mod line"
        ]
    );
    // A locale with no templates, an unknown one and a malformed code pass through.
    for lang in ["zh-TW", "xx-XX", "../base"] {
        let out: Vec<String> =
            serde_json::from_str(&translate_lines_json(lang, english).unwrap()).unwrap();
        assert_eq!(
            out,
            [
                "+50 to maximum Life",
                "33% increased maximum Energy Shield",
                "An unknown mod line"
            ]
        );
    }

    let localized = serde_json::to_string(&[
        "+50 生命上限",
        "能量护盾上限提高 33%",
        "+50 to maximum Life",
        "不认识的词条",
    ])
    .unwrap();
    let parsed: Vec<String> =
        serde_json::from_str(&parse_localized_lines_json("zh-CN", &localized).unwrap()).unwrap();
    assert_eq!(
        parsed,
        [
            "+50 to maximum Life",
            "33% increased maximum Energy Shield",
            "+50 to maximum Life",
            "不认识的词条"
        ]
    );
    assert!(translate_lines_json("zh-CN", "{}").is_err());
}

/// Stat descriptions the game writes on several lines reach translation
/// one line per entry (item text, passive stats); the pack keys them as
/// whole descriptions.
#[test]
fn multi_line_descriptions_translate_across_entries() {
    let dir = pobr_gamedata::current_data_dir();
    pobr_wasm::init_data_from_dir(&dir.to_string_lossy()).unwrap();
    let english = serde_json::to_string(&[
        "+50 to maximum Life",
        // Mind Over Matter: the first line alone is a template too.
        "All Damage is taken from Mana before Life",
        "50% less Mana Recovery Rate",
        "Remembrancing 4512 songworthy deeds by the line of Olroth",
        "Passives in radius are Conquered by the Kalguur",
        // A rune: the description indents its second line; one line in zh-CN.
        "Energy Shield Recharge starts after spending a total of",
        "2000 Mana, no more than once every 2 seconds",
        // One entry holding the whole description.
        "Excess Life Recovery from Regeneration is applied to Energy Shield\nEnergy Shield does not Recharge",
    ])
    .unwrap();
    let rendered: Vec<String> =
        serde_json::from_str(&translate_lines_json("zh-CN", &english).unwrap()).unwrap();
    assert_eq!(
        rendered,
        [
            "+50 生命上限",
            "受到的所有伤害在扣除生命前优先从魔力扣除",
            "魔力回复速度总降 50%",
            "纪念 4512 件欧罗什世系值得传唱的事迹",
            "范围内的天赋被卡古兰抑制",
            "总共消耗 2000 点魔力后，能量护盾充能开始，每 2 秒最多触发一次",
            "",
            "再生的溢出生命回复会作用于能量护盾。\n能量护盾无法充能。",
        ]
    );
    let localized = serde_json::to_string(&rendered[..5]).unwrap();
    let parsed: Vec<String> =
        serde_json::from_str(&parse_localized_lines_json("zh-CN", &localized).unwrap()).unwrap();
    let expected: Vec<String> = serde_json::from_str(&english).unwrap();
    assert_eq!(parsed, expected[..5]);
}

#[test]
fn locales_and_names_come_from_the_data_pack() {
    let dir = pobr_gamedata::current_data_dir();
    pobr_wasm::init_data_from_dir(&dir.to_string_lossy()).unwrap();
    let locales: Vec<serde_json::Value> =
        serde_json::from_str(&available_locales_json().unwrap()).unwrap();
    let zh_cn = locales
        .iter()
        .find(|locale| locale["code"] == "zh-CN")
        .expect("the data pack declares zh-CN");
    assert_eq!(zh_cn["templates"], true);
    assert_eq!(zh_cn["chain"][0], "zh-CN");
    let zh_tw = locales
        .iter()
        .find(|locale| locale["code"] == "zh-TW")
        .expect("the data pack declares zh-TW");
    // The zh-TW pack publishes names but no mod-line templates.
    assert_eq!(zh_tw["templates"], false);
    // Every declared fallback is in the chain after the locale itself.
    for locale in &locales {
        let chain = locale["chain"].as_array().unwrap();
        assert_eq!(chain[0], locale["code"]);
        for fallback in locale["fallback"].as_array().unwrap() {
            assert!(chain.contains(fallback), "{locale}");
        }
    }

    let ring = "Metadata/Items/Rings/FourRing4";
    assert_eq!(
        game_name("zh-CN", "base_item", ring).unwrap().as_deref(),
        Some("蓝玉戒指")
    );
    assert_eq!(
        game_name("zh-TW", "base_item", ring).unwrap().as_deref(),
        Some("藍玉戒指")
    );
    assert_eq!(
        game_name("zh-CN", "word", "Abyssal Apparition")
            .unwrap()
            .as_deref(),
        Some("深渊幻象")
    );
    assert_eq!(
        game_name("zh-CN", "base_item", "No/Such/Base").unwrap(),
        None
    );
    assert_eq!(game_name("xx-XX", "base_item", ring).unwrap(), None);
    assert!(game_name("zh-CN", "base_items", ring).is_err());
}
