use super::localize_input_text;

pub fn input_text_is_parsed_only_where_a_locale_wrote_it() {
    let dir = pobr_gamedata::current_data_dir();
    crate::init_data_from_dir(&dir.to_string_lossy()).unwrap();
    // English text, curly quotes and full-width punctuation included, loads no
    // locale and keeps its bytes.
    let english = "Rarity: Unique\r\nSapphire Ring\r\n+50 to maximum Life\r\n“Bow before me”，she said：why？\r\n";
    assert_eq!(localize_input_text(english), english);
    assert_eq!(crate::locales::cached(), (vec![], vec![]));
    // A localized line that no template recognizes changes nothing either.
    let unknown = "Rarity: Rare\r\n不认识的词条\r\n";
    assert_eq!(localize_input_text(unknown), unknown);
    assert_eq!(
        localize_input_text("Rarity: Rare\r\n蓝玉戒指\r\n+50 生命上限\r\n“Bow”"),
        "Rarity: Rare\nSapphire Ring\n+50 to maximum Life\n“Bow”"
    );
}

pub fn input_text_translates_passive_node_names_via_parser_tables() {
    let dir = pobr_gamedata::current_data_dir();
    crate::init_data_from_dir(&dir.to_string_lossy()).unwrap();
    assert_eq!(
        localize_input_text("配置 深渊之怒"),
        "Allocates Abyssal Ire"
    );
}

pub fn input_text_reads_a_description_written_on_two_lines_together() {
    let dir = pobr_gamedata::current_data_dir();
    crate::init_data_from_dir(&dir.to_string_lossy()).unwrap();
    // Mind Over Matter's two lines: alone, the second reads as another line
    // ("50% less Mana Regeneration Rate").
    assert_eq!(
        localize_input_text(
            "Rarity: Unique\r\n受到的所有伤害在扣除生命前优先从魔力扣除\r\n魔力回复速度总降 50%\r\n+50 生命上限"
        ),
        "Rarity: Unique\nAll Damage is taken from Mana before Life\n50% less Mana Recovery Rate\n+50 to maximum Life"
    );
    // Two localized lines read as one English line.
    assert_eq!(
        localize_input_text("Rarity: Rare\n力量的固有加成改为\n每 1 点力量 +5 命中值"),
        "Rarity: Rare\nInherent bonus of Strength grants +5 to Accuracy Rating per Strength instead"
    );
    // Lines whose repeated value differs are not one description.
    assert_eq!(
        localize_input_text("附加 5 - 10 冰霜伤害\n玩家及其召唤生物附加 3 - 4 冰霜伤害"),
        "Adds 5 to 10 Cold Damage\n玩家及其召唤生物附加 3 - 4 冰霜伤害"
    );
}
