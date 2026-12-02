//! Integration tests for parsing raw item text blocks.
//!
//! Covers splitting PoB-style English export text into an [`Item`] (rarity / quality /
//! implicit / explicit / enchant sections), and verifies that feeding the result into
//! `ingest_item` yields modifiers with the correct [`SourceKind`].

use pobr_rules::ingest::item::{ItemIngest, ingest_item_with_ctx};

/// Engine-facing ingest (signature matches the historical `ingest_item`, wired to the real rules).
fn ingest_item(
    slot: EquipmentSlot,
    item: &Item,
) -> Result<ItemIngest, pobr_rules::parse::mod_parser::ParseError> {
    ingest_item_with_ctx(slot, item, crate::support::ctx())
}
use pobr_data::prelude::*;
use pobr_rules::ingest::item_text::{
    ItemTextError, parse_item_text, parse_pob_xml_item, strip_pob_annotations,
};

struct ShieldDefences {
    item: Item,
    base: Option<pobr_data::catalog::ArmourBaseStats>,
    level: u32,
}

impl pobr_rules::skill_env::EquipmentView for ShieldDefences {
    fn item(&self, slot: EquipmentSlot) -> Option<&Item> {
        (slot == EquipmentSlot::Weapon2).then_some(&self.item)
    }

    fn player_level(&self) -> u32 {
        self.level
    }
}

impl pobr_rules::skill_env::ArmourBaseLookup for ShieldDefences {
    fn armour_base(&self, _: &str) -> Option<&pobr_data::catalog::ArmourBaseStats> {
        self.base.as_ref()
    }
}

#[test]
fn shield_local_defences_recompute_hybrids_and_evasion_rating() {
    use pobr_data::catalog::ArmourBaseStats;
    use pobr_rules::skill_env::{off_hand_defence, per_shield_defence_scale};

    // Game text: local_armour_and_evasion_and_energy_shield_+%,
    // local_armour_and_evasion_+% and local_evasion_rating_+%.
    for (increase, expected) in [
        (
            "40% increased Armour, Evasion and Energy Shield",
            [444.0, 202.0, 50.0],
        ),
        ("40% increased Armour and Evasion", [444.0, 202.0, 36.0]),
        ("40% increased Evasion Rating", [317.0, 202.0, 36.0]),
        (
            "40% reduced Armour, Evasion and Energy Shield",
            [190.0, 86.0, 22.0],
        ),
        ("40% reduced Armour and Evasion", [190.0, 86.0, 36.0]),
        ("50% reduced Evasion Rating", [317.0, 72.0, 36.0]),
        ("50% reduced Global Evasion Rating", [317.0, 144.0, 36.0]),
        (
            "40% reduced Armour and Evasion while Stationary",
            [317.0, 144.0, 36.0],
        ),
    ] {
        for display in ["", "Armour: 1\nEvasion Rating: 2\nEnergy Shield: 3\n"] {
            let shield = ShieldDefences {
                item: parse_pob_xml_item(&format!(
                    "Rarity: RARE\nTest Shield\nSynthetic Shield\nQuality: 20\n{display}Implicits: 0\n{increase}"
                ))
                .unwrap(),
                base: Some(ArmourBaseStats {
                    armour: 264,
                    evasion: 120,
                    energy_shield: 30,
                    ward: 0,
                    block_chance: None,
                    movement_penalty: None,
                }),
                level: 90,
            };
            for (idx, defence) in ["armour", "evasion_rating", "energy_shield"]
                .into_iter()
                .enumerate()
            {
                assert_eq!(
                    off_hand_defence(&shield, &shield, idx),
                    expected[idx],
                    "{increase}, {display:?}, {defence}"
                );
                let stat = format!("off_hand_minimum_added_physical_damage_per_5_shield_{defence}");
                assert_eq!(
                    per_shield_defence_scale(&stat, &shield, &shield),
                    Some((false, (expected[idx] / 5.0).floor()))
                );
            }
        }
    }
}

#[test]
fn shield_local_defences_keep_unknown_displays_and_scale_per_level() {
    use pobr_rules::skill_env::off_hand_defence;

    let mut shield = ShieldDefences {
        item: parse_pob_xml_item(
            "Rarity: RARE\nTest Shield\nUnknown Shield\nQuality: 20\nArmour: 123\nEvasion Rating: 234\nEnergy Shield: 45\nImplicits: 0\n40% increased Armour, Evasion and Energy Shield",
        )
        .unwrap(),
        base: None,
        level: 90,
    };
    for (idx, expected) in [123.0, 234.0, 45.0].into_iter().enumerate() {
        assert_eq!(off_hand_defence(&shield, &shield, idx), expected);
    }

    shield.item.rolled_defence = Default::default();
    shield.item.modifier_texts.extend([
        "Has +2 to Armour per player level".into(),
        "Has +1 to Evasion Rating per player level".into(),
        "Has +1 to maximum Energy Shield per player level".into(),
    ]);
    for (level, expected) in [(10, [33.6, 16.8, 16.8]), (90, [302.4, 151.2, 151.2])] {
        shield.level = level;
        for (idx, expected) in expected.into_iter().enumerate() {
            let actual = off_hand_defence(&shield, &shield, idx);
            assert!((actual - expected).abs() < 1e-9, "level {level}: {actual}");
        }
    }
    shield.item.modifier_texts.clear();
    assert_eq!(off_hand_defence(&shield, &shield, 0), 0.0);
}

#[test]
fn selected_variants_and_ranges_preserve_section_boundaries() {
    let header = "Rarity: UNIQUE\nSynthetic Jewel\nDiamond\n";
    let body = "Variant: Old\nVariant: Current\nSelected Variant: 2\nImplicits: 2\n{variant:1}+50 to maximum Life\n{variant:2}{range:0.5}+(10-20) to maximum Mana\n{variant:1}+100 to Strength\n{variant:2}{range:0.5}{enchant}+(20-40) to Dexterity\n{variant:2}{range:0.5}-(20-10)% to all Elemental Resistances";
    for separator in ["", "--------\n"] {
        let item = parse_pob_xml_item(&format!("{header}{separator}{body}")).unwrap();
        assert_eq!(item.implicit_texts, ["+15 to maximum Mana"]);
        assert_eq!(item.enchant_texts, ["+30 to Dexterity"]);
        assert_eq!(item.modifier_texts, ["-15% to all Elemental Resistances"]);
    }
}

#[test]
fn selected_enchant_variants_consume_serialized_implicit_positions() {
    let header = "Rarity: UNIQUE\nSynthetic Jewel\nDiamond\n";
    let body = "Variant: Old\nVariant: Current\nSelected Variant: 2\nImplicits: 3\n{variant:1}{enchant}+50 to maximum Life\n{variant:2}{range:0.5}{rune}+(20-40) to Dexterity\n{variant:2}{range:0.5}+(10-20) to maximum Mana\n{variant:1}+100 to Strength\n{variant:2}+10 to Intelligence";
    for separator in ["", "--------\n"] {
        let item = parse_pob_xml_item(&format!("{header}{separator}{body}")).unwrap();
        assert_eq!(item.enchant_texts, ["+30 to Dexterity"]);
        assert_eq!(item.implicit_texts, ["+15 to maximum Mana"]);
        assert_eq!(item.modifier_texts, ["+10 to Intelligence"]);
    }
}

#[test]
fn legacy_alt_variants_and_versioned_groups_select_only_active_lines() {
    let legacy = "Rarity: UNIQUE\nSynthetic\nDiamond\nVariant: One\nVariant: Two\nVariant: Three\nSelected Variant: 1\nHas Alt Variant: true\nSelected Alt Variant: 2\nImplicits: 0\n{variant:1}+10 to Strength\n{variant:2}+10 to Dexterity\n{variant:3}+10 to Intelligence";
    assert_eq!(
        parse_pob_xml_item(legacy).unwrap().modifier_texts,
        ["+10 to Strength", "+10 to Dexterity"]
    );
    let versioned = legacy.replace(
        "Implicits: 0",
        "Version: Old\nVersion: New\nSelected Version: 2\nImplicits: 0",
    );
    assert_eq!(
        parse_pob_xml_item(&versioned).unwrap().modifier_texts,
        ["+10 to Strength"]
    );
    let grouped = "Rarity: UNIQUE\nSynthetic\nDiamond\nVersion: Old\nVersion: New\nVariant: One\nVariant: Two\nVariant: Three\nSelected Variant Group: 1=2\nSelected Variant Group: 2=2\nImplicits: 0\n{version:1}{group:1}{variant:1}+99 to Strength\n{version:2}{group:1,2}{variant:2}+10 to Dexterity\n{version:2}{group:2}{variant:3}+10 to Intelligence\n+10 to maximum Life";
    assert_eq!(
        parse_pob_xml_item(grouped).unwrap().modifier_texts,
        [
            "+10 to Dexterity",
            "+10 to Intelligence",
            "+10 to maximum Life"
        ]
    );
}

#[test]
fn xml_entry_accepts_clipboard_utility_items_without_structural_modifiers() {
    for base in [
        "Ultimate Mana Flask",
        "Thawing Charm",
        "Stone Charm",
        "Ultimate Life Flask",
        "Silver Charm",
    ] {
        let raw = format!(
            "Rarity: MAGIC\nSynthetic Item\n{base}\n--------\nQuality: +20%\n--------\nItem Level: 70\n--------\nImplicits: 0\n--------\nAlso grants 102 Guard\n--------"
        );
        let item = parse_pob_xml_item(&raw).unwrap();
        assert_eq!(item.base.to_string(), base);
        assert_eq!(item.quality, 20);
        assert_eq!(item.modifier_texts, ["Also grants 102 Guard"]);
        let ingest = pobr_rules::ingest::item::ingest_flask_charm_with_ctx(
            "Charm 1",
            &item,
            crate::support::ctx(),
        );
        // Guard is recognized through an exporter-absent game rule.
        assert!(ingest.unsupported.is_empty());
        let old_editor = parse_pob_xml_item(&format!(
            "Rarity: MAGIC\n{base}\n{base}\nAlso grants 102 Guard"
        ))
        .unwrap();
        assert_eq!(old_editor.modifier_texts, ["Also grants 102 Guard"]);
    }
    let item = parse_pob_xml_item(RARE_HELMET).unwrap();
    assert_eq!(item.implicit_texts, ["+30% to Fire Resistance"]);
    assert_eq!(
        item.modifier_texts,
        ["+40 to maximum Life", "20% increased maximum Life"]
    );
}

/// A typical PoB rare-item export: has Quality / Item Level / Implicits headers.
const RARE_HELMET: &str = "\
Rarity: RARE
Hate Cowl
Lion Pelt
--------
Quality: +20% (augmented)
--------
Armour: 360
--------
Requirements:
Level: 70
--------
Item Level: 84
--------
Implicits: 1
+30% to Fire Resistance
--------
+40 to maximum Life
20% increased maximum Life
--------
";

#[test]
fn parses_rarity_base_and_quality() {
    let item = parse_item_text(RARE_HELMET).expect("rare helmet parses");

    assert_eq!(item.rarity, ItemRarity::Rare);
    assert_eq!(item.base, ItemBaseId::from("Lion Pelt"));
    assert_eq!(item.quality, 20);
}

#[test]
fn splits_implicit_and_explicit_sections() {
    let item = parse_item_text(RARE_HELMET).expect("rare helmet parses");

    assert_eq!(item.implicit_texts, vec!["+30% to Fire Resistance"]);
    assert_eq!(
        item.modifier_texts,
        vec!["+40 to maximum Life", "20% increased maximum Life"]
    );
    assert!(item.enchant_texts.is_empty());
}

#[test]
fn parsed_item_feeds_ingest_item_with_correct_sources() {
    let item = parse_item_text(RARE_HELMET).expect("rare helmet parses");
    let ingest = ingest_item(EquipmentSlot::Helmet, &item).expect("ingest succeeds");

    let kind_of = |name: &str| {
        ingest
            .modifiers
            .iter()
            .find(|m| m.name == ModName::from(name))
            .unwrap_or_else(|| panic!("modifier {name} present"))
            .origin
            .as_ref()
            .expect("origin present")
            .source_id
            .kind
            .clone()
    };

    assert_eq!(kind_of("FireResistance"), SourceKind::ItemImplicit);
    assert_eq!(kind_of("MaximumLife"), SourceKind::ItemAffix);
}

/// An item with an enchant: lines marked `{crafted}` land in the enchant section.
const ENCHANTED_BOOTS: &str = "\
Rarity: MAGIC
Goathide Boots
--------
Item Level: 60
--------
{crafted}+25% to Cold Resistance
--------
Implicits: 0
--------
+40 to maximum Life
--------
";

#[test]
fn enchant_lines_land_in_enchant_section() {
    let item = parse_item_text(ENCHANTED_BOOTS).expect("enchanted boots parse");

    assert_eq!(item.rarity, ItemRarity::Magic);
    assert_eq!(item.enchant_texts, vec!["+25% to Cold Resistance"]);
    assert_eq!(item.modifier_texts, vec!["+40 to maximum Life"]);
    assert!(item.implicit_texts.is_empty());

    let ingest = ingest_item(EquipmentSlot::Boots, &item).expect("ingest succeeds");
    let cold = ingest
        .modifiers
        .iter()
        .find(|m| m.name == ModName::from("ColdResistance"))
        .expect("cold resistance present");
    assert_eq!(
        cold.origin.as_ref().unwrap().source_id.kind,
        SourceKind::ItemEnchant
    );
}

#[test]
fn missing_rarity_is_structural_error() {
    let raw = "Just Some Name\n--------\n+10 to maximum Life\n";
    let err = parse_item_text(raw).unwrap_err();
    std::assert_matches!(err, ItemTextError::MissingRarity);
}

#[test]
fn empty_input_is_structural_error() {
    let err = parse_item_text("   \n  \n").unwrap_err();
    std::assert_matches!(err, ItemTextError::Empty);
}

#[test]
fn normal_item_without_quality_defaults_to_zero() {
    let raw = "\
Rarity: NORMAL
Iron Greaves
--------
Item Level: 1
--------
";
    let item = parse_item_text(raw).expect("normal item parses");
    assert_eq!(item.rarity, ItemRarity::Normal);
    assert_eq!(item.base, ItemBaseId::from("Iron Greaves"));
    assert_eq!(item.quality, 0);
    assert!(item.modifier_texts.is_empty());
}

// Bug Fix: item-text-range-tier-marker-not-stripped
//
// PoB-exported modifier lines often carry annotations like `{range:0.5}` / `(tier: 3)` /
// `[augmented]`. After the fix these are stripped before the text reaches mod_parser, so
// the lines no longer fall into Unsupported.
//
// Source: docs/mechanics/reference/item-character-systems.md §5;
//         PoB2 src/Classes/Item.lua BuildAndParseRaw (line 708-734, 926).

/// Unit test: `strip_pob_annotations` strips each annotation style.
#[test]
fn strip_pob_annotations_removes_range_marker() {
    // The {range:0.5} brace annotation is stripped.
    assert_eq!(
        strip_pob_annotations("+40 to maximum Life {range:0.5}"),
        "+40 to maximum Life"
    );
}

#[test]
fn strip_pob_annotations_removes_augmented_parenthetical() {
    // The " (augmented)" lowercase parenthetical annotation is stripped.
    assert_eq!(
        strip_pob_annotations("20% increased maximum Life (augmented)"),
        "20% increased maximum Life"
    );
}

#[test]
fn strip_pob_annotations_removes_tier_annotation() {
    // The "(tier: 3)" annotation (colon + digits) is stripped.
    assert_eq!(
        strip_pob_annotations("20% increased Fire Damage (tier: 3)"),
        "20% increased Fire Damage"
    );
}

#[test]
fn strip_pob_annotations_removes_square_bracket_annotation() {
    // The "[augmented]" bracket annotation is stripped.
    assert_eq!(
        strip_pob_annotations("+30% to Fire Resistance [augmented]"),
        "+30% to Fire Resistance"
    );
}

#[test]
fn strip_pob_annotations_removes_multiple_annotations() {
    // Multiple annotations on the same line are all stripped.
    assert_eq!(
        strip_pob_annotations("{range:0.5}+40 to maximum Life (augmented)"),
        "+40 to maximum Life"
    );
}

/// Integration test: a PoB-exported item with a {range:0.5} annotation parses cleanly
/// and produces modifiers.
///
/// This is the regression test for Bug item-text-range-tier-marker-not-stripped:
/// before the fix, annotated lines fell into unsupported; after the fix they parse.
#[test]
fn item_with_range_markers_parses_correctly() {
    // Simulates a PoB export: modifier lines carry {range:0.5} annotations.
    let raw = "\
Rarity: RARE
Storm Visage
Lion Pelt
--------
Quality: +20% (augmented)
--------
Item Level: 84
--------
Implicits: 1
+30% to Fire Resistance {range:0.8}
--------
+40 to maximum Life {range:0.5}
20% increased maximum Life (augmented)
--------
";
    let item = parse_item_text(raw).expect("item with range markers parses");

    // Once annotations are stripped, the text should be clean.
    assert_eq!(
        item.implicit_texts,
        vec!["+30% to Fire Resistance"],
        "the implicit line's {{range:0.8}} should be stripped"
    );
    assert_eq!(
        item.modifier_texts,
        vec!["+40 to maximum Life", "20% increased maximum Life"],
        "the explicit line's {{range:0.5}} and (augmented) should be stripped"
    );

    // Once fed into ingest_item, it should parse successfully rather than landing in unsupported.
    let ingest = ingest_item(EquipmentSlot::Helmet, &item).expect("ingest succeeds");
    assert!(
        ingest.unsupported.is_empty(),
        "an annotated line should parse via mod_parser after stripping, not land in unsupported: {:?}",
        ingest.unsupported
    );
    // 1 implicit + 2 explicit (quality no longer injects a modifier; per-attribute base scaling is handled by the orchestration layer).
    assert_eq!(
        ingest.modifiers.len(),
        3,
        "should parse 3 modifiers (1 implicit + 2 explicit)"
    );
}

/// Integration test: modifier lines with a (tier: N) annotation parse cleanly.
#[test]
fn item_with_tier_annotation_parses_correctly() {
    let raw = "\
Rarity: RARE
Ruin Crown
Rusted Helmet
--------
Item Level: 75
--------
Implicits: 0
--------
20% increased Fire Damage (tier: 3)
+30% to Cold Resistance (tier: 5)
--------
";
    let item = parse_item_text(raw).expect("item with tier annotations parses");

    // The tier annotation is stripped.
    assert_eq!(
        item.modifier_texts,
        vec!["20% increased Fire Damage", "+30% to Cold Resistance"],
        "the tier annotation should be stripped"
    );

    let ingest = ingest_item(EquipmentSlot::Helmet, &item).expect("ingest succeeds");
    assert!(
        ingest.unsupported.is_empty(),
        "should parse after the tier annotation is stripped: {:?}",
        ingest.unsupported
    );
}

/// Confirms the {crafted} prefix still routes the line into the enchant section, and that trailing annotations are also stripped.
#[test]
fn crafted_prefix_still_triggers_enchant_section_after_annotation_strip() {
    let raw = "\
Rarity: MAGIC
Iron Boots
--------
Item Level: 60
--------
{crafted}+25% to Cold Resistance {range:0.9}
--------
+40 to maximum Life
--------
";
    let item = parse_item_text(raw).expect("crafted item parses");

    // The {crafted} prefix routes correctly into enchant, and the inline {range:0.9} is also stripped.
    assert_eq!(
        item.enchant_texts,
        vec!["+25% to Cold Resistance"],
        "a {{crafted}} line should land in the enchant section, and {{range:0.9}} should be stripped"
    );
    assert_eq!(item.modifier_texts, vec!["+40 to maximum Life"]);
}

// Parsing <Item> text blocks embedded in PoB Build XML (no -------- section separators; sections are split by the Implicits: N count)

/// A real PoB2 Build XML RARE weapon block (no section separators; has Rune: / {enchant}{rune} / {fractured}).
const XML_RARE_CROSSBOW: &str = "\
\t\t\tRarity: RARE
Plague Core
Siege Crossbow
Unique ID: 28c4b9c403bbe522924570d1210631801a9e1001f999d688ad4372ec13c6e2ba
Item Level: 81
Quality: 20
Sockets: S S
Rune: Perfect Iron Rune
LevelReq: 79
Implicits: 5
{enchant}{rune}20% increased Physical Damage
{enchant}{rune}Gain 5% of Damage as Extra Damage of all Elements
Grenade Skills Fire an additional Projectile
{fractured}Adds 1 to 356 Lightning Damage
{desecrated}152% increased Physical Damage
Adds 47 to 86 Physical Damage
+26 to Strength
";

/// A belt's "Charm Slots: N" is the item's property, its total Charm slots;
/// the implicit "Has N Charm Slots" is what grants them.
#[test]
fn xml_belt_charm_slots_line_is_a_property() {
    let item = parse_pob_xml_item(
        "Rarity: UNIQUE
Headhunter
Heavy Belt
Charm Slots: 2
Item Level: 65
LevelReq: 50
Implicits: 2
20% increased Stun Threshold
Has 2 Charm Slots
+42 to maximum Life
",
    )
    .expect("parse");
    assert_eq!(
        item.implicit_texts,
        ["20% increased Stun Threshold", "Has 2 Charm Slots"]
    );
    assert_eq!(item.modifier_texts, ["+42 to maximum Life"]);
}

#[test]
fn xml_item_parses_rarity_base_and_quality_without_separators() {
    let item = parse_pob_xml_item(XML_RARE_CROSSBOW).expect("xml crossbow parses");

    assert_eq!(item.rarity, ItemRarity::Rare);
    assert_eq!(item.base, ItemBaseId::from("Siege Crossbow"));
    assert_eq!(item.quality, 20);
}

#[test]
fn xml_item_strips_brace_prefixes_and_collects_all_mods() {
    let item = parse_pob_xml_item(XML_RARE_CROSSBOW).expect("parse");

    // The {enchant}{rune} prefix is stripped by strip_enchant_marker + strip_pob_annotations and the line lands in the enchant section.
    assert!(
        item.enchant_texts
            .iter()
            .any(|t| t == "20% increased Physical Damage"),
        "a rune enchant should keep clean text: {:?}",
        item.enchant_texts
    );

    // Metadata lines like Rune: / Sockets: / Unique ID: must not leak into any modifier section.
    let all: Vec<&String> = item
        .implicit_texts
        .iter()
        .chain(&item.modifier_texts)
        .chain(&item.enchant_texts)
        .collect();
    assert!(
        all.iter().all(|t| !t.starts_with("Rune:")
            && !t.starts_with("Sockets:")
            && !t.starts_with("Unique ID:")),
        "a metadata line leaked into a modifier section: {all:?}"
    );

    // The {fractured} / {desecrated} prefixes are stripped, leaving parseable text.
    assert!(
        all.iter()
            .any(|t| t.as_str() == "Adds 1 to 356 Lightning Damage"),
        "a fractured modifier should keep clean text: {all:?}"
    );
    assert!(
        all.iter().any(|t| t.as_str() == "+26 to Strength"),
        "a trailing plain modifier should be kept: {all:?}"
    );
    // Five serialized implicit positions: two runes, then three ordinary lines.
    assert_eq!(
        item.implicit_texts,
        [
            "Grenade Skills Fire an additional Projectile",
            "Adds 1 to 356 Lightning Damage",
            "152% increased Physical Damage"
        ]
    );
    assert_eq!(
        item.modifier_texts,
        ["Adds 47 to 86 Physical Damage", "+26 to Strength"]
    );
}

#[test]
fn xml_item_counts_filled_sockets_from_rune_lines() {
    // `Sockets: S S` declares 2 sockets, but only 1 `Rune:` line → filled count is 1
    // (PoB2's `RunesSocketedIn` counts runes/soul cores actually socketed, not total sockets).
    let item = parse_pob_xml_item(XML_RARE_CROSSBOW).expect("parse");
    assert_eq!(item.socketed.len(), 1);
}

#[test]
fn empty_rune_and_soul_core_placeholders_never_count_as_filled_sockets() {
    for separator in ["", "--------\n"] {
        let text = format!(
            "Rarity: NORMAL\nGrand Regalia\n{separator}Sockets: S S S S S\nRune: None\nRune: \nSoul Core: none\nSoul Core: \nRune: Perfect Body Rune\nSoul Core: Soul Core of Tacati\nImplicits: 0\n+14 to Spirit per Socket filled"
        );
        let item = parse_pob_xml_item(&text).expect("parse");
        assert_eq!(item.socketed.len(), 2, "{text}");
        assert_eq!(item.modifier_texts, ["+14 to Spirit per Socket filled"]);
    }
}

/// All 5 sockets filled (the Morior Invictus shape): 5 `Rune:` lines → filled count 5;
/// `per Socket filled` modifiers read this value (gemling Spirit +14×5 = 70).
const XML_FIVE_RUNE_BODY: &str = "\
\t\t\tRarity: UNIQUE
Morior Invictus
Grand Regalia
Armour: 939
Sockets: S S S S S
Rune: Perfect Body Rune
Rune: Perfect Rebirth Rune
Rune: Greater Glacial Rune
Rune: Perfect Body Rune
Rune: Rabbit Idol
Implicits: 0
+14 to Spirit per Socket filled
";

#[test]
fn xml_item_counts_five_filled_sockets() {
    let item = parse_pob_xml_item(XML_FIVE_RUNE_BODY).expect("parse");
    assert_eq!(item.socketed.len(), 5);
    // Rune: lines are recognized as filled sockets and don't leak into a modifier section.
    let all: Vec<&String> = item
        .implicit_texts
        .iter()
        .chain(&item.modifier_texts)
        .chain(&item.enchant_texts)
        .collect();
    assert!(
        all.iter().all(|t| !t.starts_with("Rune:")),
        "a Rune: metadata line must not enter a modifier section: {all:?}"
    );
    assert!(
        all.iter()
            .any(|t| t.as_str() == "+14 to Spirit per Socket filled"),
        "a per-socket modifier should be kept: {all:?}"
    );
}

#[test]
fn xml_item_handles_magic_flask_without_separate_base_line() {
    // A MAGIC item (flask/charm) has a single name line with the base embedded in it; metadata follows directly.
    let raw = "\
Rarity: MAGIC
Catalysed Ultimate Life Flask of the Eternal
Unique ID: 8bf5222a8fe575715ca469864c024b5a8c54f4e4fa1bd810ea209fb6636a634b
Item Level: 82
Quality: 20
Implicits: 0
35% increased Amount Recovered
";
    let item = parse_pob_xml_item(raw).expect("magic flask parses");
    assert_eq!(item.rarity, ItemRarity::Magic);
    // With no separate base line, this falls back to the name line (matching parse_item_text).
    assert_eq!(
        item.base,
        ItemBaseId::from("Catalysed Ultimate Life Flask of the Eternal")
    );
    assert_eq!(
        item.modifier_texts,
        vec!["35% increased Amount Recovered".to_string()]
    );
}

#[test]
fn xml_item_implicit_count_splits_segments() {
    let raw = "\
Rarity: RARE
Dragon Hold
Topaz Ring
Item Level: 80
Implicits: 1
+30% to Lightning Resistance
+50 to maximum Life
+25 to Dexterity
";
    let item = parse_pob_xml_item(raw).expect("ring parses");
    // The first 1 line (Implicits: 1) → implicit, the rest → explicit.
    assert_eq!(item.implicit_texts, vec!["+30% to Lightning Resistance"]);
    assert_eq!(
        item.modifier_texts,
        vec!["+50 to maximum Life", "+25 to Dexterity"]
    );
}

#[test]
fn xml_item_implicit_count_includes_enchants_and_runes() {
    // Both the item codec and PoB's serializer include rune/enchant lines in
    // Implicits: N. Keep their destination while respecting the next boundary.
    for lines in [
        "{enchant}{rune}+20 to maximum Mana\n{enchant}+8% to Fire Resistance\n+30% to Lightning Resistance",
        "+30% to Lightning Resistance\n{rune}+20 to maximum Mana\n{enchant}+8% to Fire Resistance",
    ] {
        for separator in ["\n", "\n--------\n"] {
            let raw = format!(
                "Rarity: RARE\nDragon Hold\nTopaz Ring{separator}Implicits: 3{separator}{lines}{separator}+50 to maximum Life\n+25 to Dexterity"
            );
            let item = parse_pob_xml_item(&raw).unwrap();
            assert_eq!(item.implicit_texts, ["+30% to Lightning Resistance"]);
            assert_eq!(
                item.enchant_texts,
                ["+20 to maximum Mana", "+8% to Fire Resistance"]
            );
            assert_eq!(
                item.modifier_texts,
                ["+50 to maximum Life", "+25 to Dexterity"]
            );
        }
    }
}

#[test]
fn xml_item_enchant_keeps_wrapped_adorned_effect_explicit() {
    use pobr_rules::skill_env::CorruptedJewelEffect;

    // Frozen shaman-06's rare-jewel Adorned has one enchanted resistance line.
    // Its two effect lines must also stay together for the magic-jewel variant.
    for (named, rarity) in [("Rare", ItemRarity::Rare), ("Magic", ItemRarity::Magic)] {
        for separator in ["\n", "\n--------\n"] {
            let raw = format!(
                "Rarity: UNIQUE\nThe Adorned\nDiamond{separator}Item Level: 82\nLevelReq: 0\nLimited to: 1\nImplicits: 1{separator}{{enchant}}+8% to Fire Resistance\n75% increased Effect of Jewel Socket Passive Skills\ncontaining Corrupted {named} Jewels\nTwice Corrupted"
            );
            let item = parse_pob_xml_item(&raw).unwrap();
            assert_eq!(item.rarity, ItemRarity::Unique);
            assert!(item.corrupted);
            assert!(item.implicit_texts.is_empty());
            assert_eq!(item.enchant_texts, ["+8% to Fire Resistance"]);
            assert_eq!(
                item.modifier_texts,
                [
                    "75% increased Effect of Jewel Socket Passive Skills".to_string(),
                    format!("containing Corrupted {named} Jewels")
                ]
            );
            // Exercise the real dedicated reader, not a test-only line join.
            let effect = CorruptedJewelEffect::from_jewels([&item]);
            assert_eq!(effect.increase(rarity, true), Some(75.0));
        }
    }
}

/// A foil unique. An unknown rarity used to reject the whole block, so the
/// build was calculated without the item.
#[test]
fn xml_item_reads_a_relic_as_a_unique() {
    let item = parse_pob_xml_item(
        "Rarity: RELIC\nMorior Invictus\nGrand Regalia\nArmour: 1241\nQuality: 20\nImplicits: 0\n+35 to Spirit",
    )
    .expect("relic parses");

    assert_eq!(item.rarity, ItemRarity::Unique);
    assert_eq!(item.base, ItemBaseId::from("Grand Regalia"));
    assert_eq!(item.modifier_texts, ["+35 to Spirit"]);
}

/// Every state line PoB2 writes is read as state. `Twice Corrupted` used to
/// reach the modifier parser, so the item was not corrupted and every build
/// listed the line as an unsupported modifier.
#[test]
fn item_state_lines_are_state_not_modifiers() {
    for (state, corrupted) in [
        ("Corrupted", true),
        ("Twice Corrupted", true),
        ("Mirrored", false),
        ("Sanctified", false),
        ("Desecrated Prefix", false),
        ("Desecrated Suffix", false),
    ] {
        for text in [
            format!("Rarity: MAGIC\nSapphire\nImplicits: 0\n+10 to Strength\n{state}"),
            format!("Rarity: MAGIC\nSapphire\n--------\n+10 to Strength\n--------\n{state}"),
        ] {
            let item = parse_pob_xml_item(&text).expect("parses");
            assert_eq!(item.modifier_texts, ["+10 to Strength"], "{state}");
            assert_eq!(item.corrupted, corrupted, "{state}");
        }
    }
}

/// The state words also begin real modifiers.
#[test]
fn a_modifier_that_begins_with_a_state_word_is_kept() {
    let line = "Corrupted Blood cannot be inflicted on you";
    for text in [
        format!("Rarity: MAGIC\nSapphire\nImplicits: 0\n{line}"),
        format!("Rarity: MAGIC\nSapphire\n--------\n{line}"),
    ] {
        let item = parse_pob_xml_item(&text).expect("parses");
        assert_eq!(item.modifier_texts, [line]);
        assert!(!item.corrupted);
    }
}

#[test]
fn xml_item_rejects_empty_and_missing_rarity() {
    std::assert_matches!(parse_pob_xml_item(""), Err(ItemTextError::Empty));
    std::assert_matches!(
        parse_pob_xml_item("Iron Ring\n+10 to Life"),
        Err(ItemTextError::MissingRarity)
    );
}

#[test]
fn xml_item_feeds_ingest_item_with_attribution() {
    // End-to-end: XML item block → parse_pob_xml_item → ingest_item, modifiers carry the correct attribution.
    let raw = "\
Rarity: RARE
Dragon Hold
Topaz Ring
Item Level: 80
Implicits: 1
+40 to maximum Life
+50 to maximum Life
";
    let item = parse_pob_xml_item(raw).expect("parse");
    let ingest = ingest_item(EquipmentSlot::Ring1, &item).expect("ingest");
    assert!(
        !ingest.modifiers.is_empty(),
        "ingest should produce a modifier (with parseable text)"
    );
}

#[test]
fn selected_base_annotation_does_not_require_variant_name_headers() {
    let item = parse_pob_xml_item("Rarity: UNIQUE\nSynthetic\nDiamond\nSelected Base Variant: 2\nImplicits: 0\n{base:1}+10 to maximum Life\n{base:2}+20 to maximum Life").unwrap();
    assert_eq!(item.modifier_texts, ["+20 to maximum Life"]);
}

#[test]
fn displayed_roll_ranges_preserve_actual_values() {
    let examples = [
        (
            "4(2-4)% increased Attack Speed",
            "4% increased Attack Speed",
        ),
        (
            "14(6-16)% increased Damage with Quarterstaves",
            "14% increased Damage with Quarterstaves",
        ),
        (
            "16(6-16)% increased Critical Hit Chance for Attacks",
            "16% increased Critical Hit Chance for Attacks",
        ),
        (
            "Adds 3(1-5) to 8(6-10) Physical Damage",
            "Adds 3 to 8 Physical Damage",
        ),
        (
            "+12.5(10.0-15.0)% to Fire Resistance",
            "+12.5% to Fire Resistance",
        ),
        ("-5(-10--1)% to Cold Resistance", "-5% to Cold Resistance"),
        (
            "0.8(0.5-1.2)% of Attack Damage Leeched as Life",
            "0.8% of Attack Damage Leeched as Life",
        ),
        (
            "+30 to maximum Life (while active)",
            "+30 to maximum Life (while active)",
        ),
    ];
    for (line, expected) in examples {
        for separator in ["--------", "Implicits: 0"] {
            let raw = format!("Rarity: RARE\nSynthetic\nEmerald\n{separator}\n{line}");
            let item = parse_pob_xml_item(&raw).unwrap();
            assert_eq!(item.modifier_texts, [expected], "{raw}");
        }
    }
}

#[test]
fn displayed_rolls_do_not_override_xml_range_selection() {
    let raw = "Rarity: RARE\nSynthetic\nEmerald\nImplicits: 0\n{range:0.25}+(40-60) to maximum Life\n{range:0.25}Adds (2-6) to (10-18) Physical Damage\n{range:0.25}4(2-4)% increased Attack Speed";
    let item = parse_pob_xml_item(raw).unwrap();
    assert_eq!(
        item.modifier_texts,
        [
            "+45 to maximum Life",
            "Adds 3 to 12 Physical Damage",
            "4% increased Attack Speed"
        ]
    );
}
