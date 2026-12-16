use pobr_item::calculation::{ItemTextError, parse_item_text};
use pobr_item::{DisplayLineKind, ItemDraft, LineBucket, ParsedItem, classify_display_lines};

#[test]
fn one_source_keeps_edit_templates_and_resolves_the_calculation_view() {
    let raw = concat!(
        "\r\nRarity: RARE\r\nFixture\r\nShortsword\r\n--------\r\n",
        "Variant: Left\r\nVariant: Right\r\nSelected Variant: 2\r\n",
        "Note: keep this note\r\nImplicits: 2\r\n--------\r\n",
        "{variant:1}+30 to Dexterity\r\n\r\n",
        "  {range:0.25} {rune}{future:preserve,this:value}+(10-30) to Strength\r\n",
        "--------\r\n",
        "Unknown effect: leave intact\r\n{crafted}+10 to Intelligence\r\n",
    );
    let parsed = ParsedItem::parse(raw);
    assert_eq!(parsed.original_text().as_bytes(), raw.as_bytes());

    let draft = parsed.draft().unwrap();
    assert_eq!(draft.metadata_lines, ["Note: keep this note"]);
    assert_eq!(draft.lines.len(), 4);
    assert_eq!(draft.lines[0].bucket, LineBucket::Implicit);
    assert_eq!(draft.lines[0].annotations.variants, Some(vec![1]));
    assert_eq!(draft.lines[1].bucket, LineBucket::Rune);
    assert_eq!(draft.lines[1].text, "+(10-30) to Strength");
    assert_eq!(draft.lines[1].annotations.range, Some(0.25));
    assert_eq!(draft.lines[2].bucket, LineBucket::Explicit);
    assert_eq!(draft.lines[3].bucket, LineBucket::Explicit);
    assert!(draft.lines[3].annotations.crafted);
    let rebuilt = draft.build_raw();
    assert!(
        rebuilt.contains("{future:preserve,this:value}"),
        "{rebuilt}"
    );
    assert!(
        rebuilt.contains("Unknown effect: leave intact"),
        "{rebuilt}"
    );
    let rebuilt_draft = ItemDraft::parse(&rebuilt).unwrap();
    assert_eq!(rebuilt_draft.lines[0], draft.lines[1]); // BuildRaw writes runes first.

    let display = classify_display_lines(raw);
    let rune = display
        .iter()
        .find(|line| line.kind == DisplayLineKind::Rune)
        .unwrap();
    assert!(
        raw.lines()
            .nth(rune.source_line)
            .unwrap()
            .contains("{rune}")
    );

    let calculation = parsed.calculation().unwrap();
    assert!(calculation.implicit_texts.is_empty());
    assert_eq!(calculation.modifier_texts, ["Unknown effect: leave intact"]);
    assert_eq!(
        calculation.enchant_texts,
        ["+15 to Strength", "+10 to Intelligence"]
    );
}

#[test]
fn exported_base_type_id_round_trips_as_metadata_outside_the_implicit_count() {
    let id = "Base Type Id: Metadata/Items/Weapons/OneHandWeapons/Sceptres/FourSceptre6b";
    let raw = format!(
        "Rarity: UNIQUE\nFixture\nOmen Sceptre\n{id}\nImplicits: 1\n+10 to Strength\n+15 to Intelligence"
    );
    let parsed = ParsedItem::parse(&raw);
    let draft = parsed.draft().unwrap();
    assert_eq!(draft.metadata_lines, [id]);
    assert!(draft.build_raw().lines().any(|line| line == id));
    let item = parsed.calculation().unwrap();
    assert_eq!(item.implicit_texts, ["+10 to Strength"]);
    assert_eq!(item.modifier_texts, ["+15 to Intelligence"]);
}

#[test]
fn editor_and_calculation_keep_their_legacy_metadata_boundaries() {
    let raw = "Rarity: NORMAL\nShortsword\nShortsword\nArmour: 5\n+10 to Strength\nArmour: 7\nImplicits: 1\n+10 to Intelligence";
    let parsed = ParsedItem::parse(raw);
    let draft = parsed.draft().unwrap();
    assert_eq!(draft.header.armour, Some(7.0));
    assert_eq!(draft.lines[0].text, "Shortsword");
    assert_eq!(draft.lines[1].bucket, LineBucket::Explicit);
    assert_eq!(draft.lines[2].bucket, LineBucket::Implicit);

    let calculation = parsed.calculation().unwrap();
    assert_eq!(calculation.rolled_defence.armour, Some(12.0));
    assert_eq!(calculation.implicit_texts, ["+10 to Strength"]);
    assert_eq!(calculation.modifier_texts, ["+10 to Intelligence"]);
    // The original clipboard-only API did not infer a body without separators.
    let clipboard_only = parse_item_text(raw).unwrap();
    assert!(clipboard_only.implicit_texts.is_empty());
    assert!(clipboard_only.modifier_texts.is_empty());

    let no_rarity = ParsedItem::parse("Shortsword");
    assert_eq!(no_rarity.draft().unwrap().header.base_name, "Shortsword");
    assert!(matches!(
        no_rarity.calculation(),
        Err(ItemTextError::MissingRarity)
    ));
}

#[test]
fn explicit_resistance_magnitude_only_scales_raw_tagged_affixes() {
    // AlloyEffectOfResistanceMods1 targets resistance-tagged explicits only.
    // Mods.FireResist8 caps at 45. An imported +46 is already a finished roll.
    for (quality, expected) in [(20, 48), (29, 51)] {
        let raw = format!(
            r#"Rarity: RARE
Blood Nail
Prismatic Ring
Implicits: 1
{tags}+(10-12)% to all Elemental Resistances
{{range:1}}{tags}+(36-40)% to Fire Resistance
{{unscalable}}{tags}+(36-40)% to Fire Resistance
{{tags:elemental}}+(36-40)% to Fire Resistance
{{rune}}{tags}+(16-18)% to Fire Resistance
{tags}+46(41-45)% to Fire Resistance
+19% to all Elemental Resistances
+36% to Lightning Resistance
{{crafted}}{quality}% increased Explicit Resistance Modifier magnitudes"#,
            tags = "{tags:elemental,resistance}"
        );
        let parsed = ParsedItem::parse(&raw);
        let item = parsed.calculation().unwrap();
        assert_eq!(item.implicit_texts, ["+12% to all Elemental Resistances"]);
        assert_eq!(item.enchant_texts[0], "+18% to Fire Resistance");
        assert_eq!(
            item.modifier_texts[0],
            format!("+{expected}% to Fire Resistance")
        );
        assert_eq!(
            item.modifier_texts[1..],
            [
                "+40% to Fire Resistance",
                "+40% to Fire Resistance",
                "+46% to Fire Resistance",
                "+19% to all Elemental Resistances",
                "+36% to Lightning Resistance"
            ]
        );
        assert_eq!(parsed.original_text(), raw);
    }
    // Range-rolled Verisium alloy prefix (`{range:0.5}(20-30)%` -> 25%) scales raw tagged affixes.
    let ranged = r#"Rarity: RARE
Blood Nail
Prismatic Ring
Implicits: 0
{range:1}{tags:elemental,resistance}+(36-40)% to Fire Resistance
{range:0.5}{crafted}(20-30)% increased Explicit Resistance Modifier magnitudes"#;
    let item = ParsedItem::parse(ranged).calculation().unwrap();
    assert_eq!(item.modifier_texts, ["+50% to Fire Resistance"]);
}

#[test]
fn explicit_resistance_magnitude_updates_matching_meta_index_when_unscalable_comes_first() {
    let raw = "\
Rarity: RARE
Blood Nail
Prismatic Ring
Implicits: 0
{unscalable}{tags:elemental,resistance}+(36-40)% to Fire Resistance
{range:1}{tags:elemental,resistance}+(36-40)% to Fire Resistance
{crafted}20% increased Explicit Resistance Modifier magnitudes";
    let item = ParsedItem::parse(raw).calculation().unwrap();
    assert_eq!(
        item.modifier_texts,
        ["+40% to Fire Resistance", "+48% to Fire Resistance"]
    );
    let explicit_meta: Vec<&str> = item
        .mod_line_meta
        .iter()
        .filter(|meta| meta.section == pobr_data::item::ItemModSectionKind::Explicit)
        .map(|meta| meta.text.as_str())
        .collect();
    assert_eq!(
        explicit_meta,
        ["+40% to Fire Resistance", "+48% to Fire Resistance"]
    );
}

#[test]
fn explicit_resistance_magnitude_saturates_extreme_u32_sum() {
    let raw = "\
Rarity: RARE
Blood Nail
Prismatic Ring
Implicits: 0
{range:1}{tags:elemental,resistance}+(36-40)% to Fire Resistance
{crafted}3000000000% increased Explicit Resistance Modifier magnitudes
{crafted}3000000000% increased Explicit Resistance Modifier magnitudes";
    let item = ParsedItem::parse(raw).calculation().unwrap();
    assert_eq!(item.modifier_texts.len(), 1);
    assert!(item.modifier_texts[0].ends_with("% to Fire Resistance"));
}

#[test]
fn soul_core_and_idol_socket_lines_parse_in_draft_display_and_calculation() {
    let raw = "\
Rarity: RARE
Socket Test
Grand Regalia
Sockets: S S S
Rune: Greater Body Rune
Soul Core: Soul Core of Tacati
Idol: Fox Idol
Implicits: 1
{enchant}{rune}+60 to maximum Life
+14 to Spirit per Socket filled";
    let parsed = ParsedItem::parse(raw);

    let draft = parsed.draft().unwrap();
    assert_eq!(
        draft.header.runes,
        ["Greater Body Rune", "Soul Core of Tacati", "Fox Idol"]
    );
    assert_eq!(draft.lines.len(), 2);
    assert_eq!(draft.lines[0].bucket, LineBucket::Rune);
    assert_eq!(draft.lines[1].bucket, LineBucket::Explicit);
    assert_eq!(draft.lines[1].text, "+14 to Spirit per Socket filled");

    let display = classify_display_lines(raw);
    for key in ["Rune:", "Soul Core:", "Idol:"] {
        let line = display
            .iter()
            .find(|l| l.text.starts_with(key))
            .unwrap_or_else(|| panic!("missing {key} display line"));
        assert_eq!(line.kind, DisplayLineKind::Struct, "{}", line.text);
    }

    let calc = parsed.calculation().unwrap();
    assert_eq!(
        calc.socketed,
        ["Greater Body Rune", "Soul Core of Tacati", "Fox Idol"]
    );
    assert!(calc.implicit_texts.is_empty());
    assert_eq!(calc.enchant_texts, ["+60 to maximum Life"]);
    assert_eq!(calc.modifier_texts, ["+14 to Spirit per Socket filled"]);

    // Idol: / Soul Core: directly after base name ends header scanning cleanly.
    let minimal =
        "Rarity: NORMAL\nGrand Regalia\nIdol: Fox Idol\nIdol: None\nImplicits: 0\n+10 to Strength";
    let calc_min = ParsedItem::parse(minimal).calculation().unwrap();
    assert_eq!(
        calc_min.base,
        pobr_data::item::ItemBaseId::from("Grand Regalia")
    );
    assert_eq!(calc_min.socketed, ["Fox Idol"]);
    assert_eq!(calc_min.modifier_texts, ["+10 to Strength"]);
}

#[test]
fn selected_variant_without_variant_declarations_roundtrips_in_build_raw() {
    let raw = "\
Rarity: UNIQUE
Synthetic
Diamond
Selected Variant: 2
Has Alt Variant: true
Selected Alt Variant: 3
Implicits: 0
{variant:2}+20 to Strength";
    let draft = ItemDraft::parse(raw).unwrap();
    assert_eq!(draft.variant.selected, Some(2));
    assert_eq!(draft.variant.alts[0], Some(3));
    let rebuilt = draft.build_raw();
    assert!(rebuilt.contains("Selected Variant: 2"), "{rebuilt}");
    assert!(rebuilt.contains("Has Alt Variant: true"), "{rebuilt}");
    assert!(rebuilt.contains("Selected Alt Variant: 3"), "{rebuilt}");
    let reparsed = ItemDraft::parse(&rebuilt).unwrap();
    assert_eq!(reparsed.variant.selected, Some(2));
    assert_eq!(reparsed.variant.alts[0], Some(3));
}
