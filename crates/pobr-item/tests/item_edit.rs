//! Unit tests for the sunk item-editing domain logic (rune socket editing,
//! unique draft generation, crafting projections). Synthetic catalog records
//! only — no game data snapshot needed.

use std::collections::{BTreeMap, HashMap};

use pobr_data::catalog::base_item_overrides::{BaseItemOverrideEntry, BaseItemOverridesDef};
use pobr_data::catalog::{
    ArmourBaseStats, BaseItemDef, ModDef, ModStat, RuneDef, RuneSlotDef, RunesDef, SpawnWeight,
    UniqueDef,
};
use pobr_item::augments::{
    AugmentAnalysisInput, analyze_item_augments, matching_slots, normalize_item_header,
    reforge_runes, rune_catalog_entries, slot_types,
};
use pobr_item::crafting::{CraftBase, CraftMod, validate_item_draft};
use pobr_item::uniques::{UniqueSelection, draft_unique_item, unique_base_lines};
use pobr_item::{ItemDraft, ItemEditError, LineBucket};

fn armour_base(name: &str) -> BaseItemDef {
    BaseItemDef {
        id: format!("Metadata/Items/Armours/{name}"),
        name: name.to_string(),
        item_class: "Body Armour".to_string(),
        drop_level: 1,
        width: 2,
        height: 3,
        tags: vec!["body_armour".to_string(), "armour".to_string()],
        implicits: vec![],
        mod_domain: 1,
        weapon: None,
        armour: Some(ArmourBaseStats {
            armour: 100,
            evasion: 0,
            energy_shield: 0,
            ward: 0,
            block_chance: None,
            movement_penalty: None,
        }),
        spirit: None,
        charm_buff: vec![],
        utility: None,
        req_str: 0,
        req_dex: 0,
        req_int: 0,
    }
}

fn base_map(bases: Vec<BaseItemDef>) -> HashMap<String, BaseItemDef> {
    bases
        .into_iter()
        .map(|base| (base.name.clone(), base))
        .collect()
}

fn rune_slot(kind: &str, lines: &[&str]) -> RuneSlotDef {
    RuneSlotDef {
        kind: kind.to_string(),
        required_level: None,
        limit: None,
        limit_id: None,
        socket_bound: false,
        can_socket_in_unique_items: false,
        can_socket_in_jewellery: false,
        can_socket_in_corrupted_sanctified: false,
        lines: lines.iter().map(|line| line.to_string()).collect(),
        rank: vec![],
        stat_order: vec![],
    }
}

fn iron_rune() -> RuneDef {
    let mut armour = rune_slot("Rune", &["20% increased Armour"]);
    armour.required_level = Some(15);
    RuneDef {
        name: "Iron Rune".to_string(),
        slots: BTreeMap::from([
            ("armour".to_string(), armour),
            (
                "weapon".to_string(),
                rune_slot("Rune", &["20% increased Physical Damage"]),
            ),
        ]),
    }
}

fn limited_soul_core() -> RuneDef {
    let mut slot = rune_slot("SoulCore", &["+10 to Strength"]);
    slot.limit = Some(1);
    slot.limit_id = Some("bounded".to_string());
    RuneDef {
        name: "Bounded Core".to_string(),
        slots: BTreeMap::from([("armour".to_string(), slot)]),
    }
}

const ARMOUR_TEXT: &str = "\
Rarity: RARE
Dread Mantle
Iron Mail
Item Level: 82
Sockets: S S
Rune: Iron Rune
Implicits: 1
{rune}20% increased Armour
+167 to Armour";

struct TestData {
    bases: HashMap<String, BaseItemDef>,
    overrides: BaseItemOverridesDef,
    runes: RunesDef,
}

impl TestData {
    fn new() -> Self {
        let base = armour_base("Iron Mail");
        let override_entry: BaseItemOverrideEntry = serde_json::from_str(
            &serde_json::json!({ "name": base.name, "socket_limit": 2 }).to_string(),
        )
        .unwrap();
        Self {
            bases: base_map(vec![base]),
            overrides: BaseItemOverridesDef {
                overrides: vec![override_entry],
            },
            runes: RunesDef {
                runes: vec![iron_rune(), limited_soul_core()],
            },
        }
    }

    fn with_input<T>(
        &self,
        zh_tw: &BTreeMap<String, String>,
        zh_cn: &BTreeMap<String, String>,
        run: impl FnOnce(&AugmentAnalysisInput<'_>) -> T,
    ) -> T {
        run(&AugmentAnalysisInput {
            base_items: &self.bases,
            zh_tw_names: zh_tw,
            zh_cn_names: zh_cn,
            overrides: &|| Ok(Some(self.overrides.clone())),
            runes: &|| Ok(Some(self.runes.clone())),
        })
    }
}

#[test]
fn header_normalization_resolves_localized_base_names() {
    let data = TestData::new();
    let translations = [BTreeMap::from([(
        data.bases["Iron Mail"].id.clone(),
        "铁甲".to_string(),
    )])];
    let normalized = normalize_item_header(
        "Rarity: rare\n恐皮护甲\n铁甲\nSockets: S S\nRune: Unknown Rune Name\n--------\n",
        &data.bases,
        &translations,
    )
    .unwrap();
    assert!(normalized.starts_with("Rarity: RARE\n"));
    assert!(normalized.contains("\nIron Mail\n"));
    // An unknown rune name is kept verbatim under the canonical `Rune:` key.
    assert!(normalized.contains("Rune: Unknown Rune Name"));
    // Missing rarity header is rejected.
    assert_eq!(
        normalize_item_header("Iron Mail\n+1 to Life", &data.bases, &[]),
        Err(ItemEditError::InvalidItem)
    );
}

#[test]
fn header_normalization_tie_breaks_colliding_localized_base_names_deterministically() {
    let mut base_a = armour_base("Alpha Mail");
    base_a.id = "Metadata/Items/Armours/AlphaMail".into();
    let mut base_b = armour_base("Beta Mail");
    base_b.id = "Metadata/Items/Armours/BetaMail".into();
    let translations = [BTreeMap::from([
        (base_a.id.clone(), "铁甲".to_string()),
        (base_b.id.clone(), "铁甲".to_string()),
    ])];

    for order in [
        vec![("Alpha Mail", &base_a), ("Beta Mail", &base_b)],
        vec![("Beta Mail", &base_b), ("Alpha Mail", &base_a)],
    ] {
        let bases: HashMap<String, BaseItemDef> = order
            .into_iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect();
        // Exact localized alias collision always picks lexicographically smallest (name, id).
        let exact = normalize_item_header(
            "Rarity: RARE\n恐皮护甲\n铁甲\n--------\n",
            &bases,
            &translations,
        )
        .unwrap();
        assert!(exact.contains("\nAlpha Mail\n"), "{exact}");

        // Affixed localized alias collision with equal length also tie-breaks deterministically.
        let affixed = normalize_item_header(
            "Rarity: MAGIC\n卓越的铁甲\n--------\n",
            &bases,
            &translations,
        )
        .unwrap();
        assert!(affixed.contains("\nAlpha Mail\n"), "{affixed}");
    }
}

#[test]
fn slot_types_classify_armour_and_casters() {
    let armour = armour_base("Iron Mail");
    assert_eq!(
        slot_types(&armour, None),
        Some(("armour", "body armour".into()))
    );
    let mut shield = armour_base("Kite Shield");
    shield.item_class = "Shield".into();
    shield.armour = None;
    assert_eq!(slot_types(&shield, Some("Evasion")), None); // no weapon/armour stats
    let mut staff = armour_base("Long Staff");
    staff.item_class = "Staff".into();
    staff.armour = None;
    assert_eq!(slot_types(&staff, None), Some(("caster", "staff".into())));
}

#[test]
fn split_shield_classes_match_shield_and_buckler_rune_slots() {
    let rune = RuneDef {
        name: "Test Shield Rune".into(),
        slots: BTreeMap::from([
            (
                "armour".into(),
                rune_slot("Rune", &["10% increased Armour"]),
            ),
            (
                "shield".into(),
                rune_slot("Rune", &["+15% to Fire Resistance"]),
            ),
            (
                "buckler".into(),
                rune_slot("Rune", &["+15% to Cold Resistance"]),
            ),
            (
                "tower shield".into(),
                rune_slot("Rune", &["+20 to maximum Life"]),
            ),
        ]),
    };

    for (item_class, expected_specific, expect_shield, expect_buckler, expect_tower) in [
        ("Shield", "shield", true, false, false),
        ("Shields", "shield", true, false, false),
        ("Tower Shield", "tower shield", true, false, true),
        ("Tower Shields", "tower shield", true, false, true),
        ("TowerShield", "tower shield", true, false, true),
        ("Crest Shield", "crest shield", true, false, false),
        ("Crest Shields", "crest shield", true, false, false),
        ("CrestShield", "crest shield", true, false, false),
        ("Targe", "targe", true, false, false),
        ("Targes", "targe", true, false, false),
        ("Buckler", "buckler", false, true, false),
        ("Bucklers", "buckler", false, true, false),
    ] {
        let mut base = armour_base(item_class);
        base.item_class = item_class.into();
        let (broad, specific) = slot_types(&base, Some("Armour")).unwrap();
        assert_eq!(broad, "armour", "{item_class}");
        assert_eq!(specific, expected_specific, "{item_class}");

        let matched = matching_slots(&rune, broad, &specific);
        let lines: Vec<&str> = matched
            .iter()
            .flat_map(|slot| slot.lines.iter().map(String::as_str))
            .collect();
        assert!(lines.contains(&"10% increased Armour"), "{item_class}");
        assert_eq!(
            lines.contains(&"+15% to Fire Resistance"),
            expect_shield,
            "{item_class}"
        );
        assert_eq!(
            lines.contains(&"+15% to Cold Resistance"),
            expect_buckler,
            "{item_class}"
        );
        assert_eq!(
            lines.contains(&"+20 to maximum Life"),
            expect_tower,
            "{item_class}"
        );
    }

    // Legacy Shield with Evasion subtype still maps to buckler, not shield.
    let mut legacy_buckler = armour_base("Legacy Buckler");
    legacy_buckler.item_class = "Shield".into();
    let (broad, specific) = slot_types(&legacy_buckler, Some("Evasion")).unwrap();
    assert_eq!(specific, "buckler");
    let matched = matching_slots(&rune, broad, &specific);
    assert!(
        matched
            .iter()
            .any(|s| s.lines == ["+15% to Cold Resistance"])
    );
    assert!(
        !matched
            .iter()
            .any(|s| s.lines == ["+15% to Fire Resistance"])
    );
}

#[test]
fn analysis_reports_capacity_options_and_editability() {
    let data = TestData::new();
    let empty = BTreeMap::new();
    let analysis = data.with_input(&empty, &empty, |input| {
        analyze_item_augments(ARMOUR_TEXT, input).unwrap()
    });
    assert_eq!(analysis.info.sockets, 2);
    assert_eq!(analysis.info.max_sockets, 2);
    assert!(analysis.info.editable);
    assert_eq!(analysis.info.runes, ["Iron Rune", ""]);
    let iron = analysis
        .info
        .options
        .iter()
        .find(|option| option.name == "Iron Rune")
        .unwrap();
    assert_eq!(iron.lines, ["20% increased Armour"]);
    // The weapon slot's line never appears for an armour item.
    assert!(!iron.lines.iter().any(|line| line.contains("Physical")));
}

#[test]
fn analysis_rejects_unknown_base_without_loading_catalogs() {
    let data = TestData::new();
    let empty = BTreeMap::new();
    let input = AugmentAnalysisInput {
        base_items: &data.bases,
        zh_tw_names: &empty,
        zh_cn_names: &empty,
        overrides: &|| panic!("overrides must not load for an unknown base"),
        runes: &|| panic!("runes must not load for an unknown base"),
    };
    let analysis =
        analyze_item_augments("Rarity: NORMAL\nUnknown Base\nItem Level: 10", &input).unwrap();
    assert!(!analysis.info.editable);
    assert_eq!(analysis.info.reason, Some("unknown_base"));
}

#[test]
fn data_load_failure_surfaces_with_the_loader_message() {
    let data = TestData::new();
    let empty = BTreeMap::new();
    let input = AugmentAnalysisInput {
        base_items: &data.bases,
        zh_tw_names: &empty,
        zh_cn_names: &empty,
        overrides: &|| Err("overlay read failed".to_string()),
        runes: &|| Ok(Some(data.runes.clone())),
    };
    let error = analyze_item_augments(ARMOUR_TEXT, &input).unwrap_err();
    assert_eq!(error.message(), "overlay read failed");
}

#[test]
fn reforge_replaces_runes_and_clears_stale_defences() {
    let data = TestData::new();
    let empty = BTreeMap::new();
    let text = format!("{ARMOUR_TEXT}\nArmour: 250");
    let analysis = data.with_input(&empty, &empty, |input| {
        analyze_item_augments(&text, input).unwrap()
    });
    assert_eq!(analysis.draft.header.armour, Some(250.0));
    let draft = reforge_runes(analysis, &["Bounded Core".to_string()], Some(2)).unwrap();
    assert_eq!(draft.header.runes, ["Bounded Core", "None"]);
    assert_eq!(draft.header.socket_count, 2);
    assert!(draft.header.armour.is_none());
    assert!(
        draft
            .lines
            .iter()
            .any(|line| line.text == "+10 to Strength" && line.annotations.rune)
    );
    assert!(
        !draft
            .lines
            .iter()
            .any(|line| line.text == "20% increased Armour")
    );
}

#[test]
fn reforge_enforces_capacity_limits_and_compatibility() {
    let data = TestData::new();
    let empty = BTreeMap::new();
    let analysis = || {
        data.with_input(&empty, &empty, |input| {
            analyze_item_augments(ARMOUR_TEXT, input).unwrap()
        })
    };
    assert_eq!(
        reforge_runes(analysis(), &["Iron Rune".into()], Some(3)).unwrap_err(),
        ItemEditError::SocketCapacity
    );
    assert_eq!(
        reforge_runes(analysis(), &["Not A Rune".into()], None).unwrap_err(),
        ItemEditError::IncompatibleAugment
    );
    // Two copies of the limited core exceed its whole-build limit of 1.
    assert_eq!(
        reforge_runes(
            analysis(),
            &["Bounded Core".into(), "Bounded Core".into()],
            None
        )
        .unwrap_err(),
        ItemEditError::AugmentLimit
    );
}

#[test]
fn context_free_catalog_keeps_every_rune_with_empty_lines() {
    let data = TestData::new();
    let names = [BTreeMap::new(), BTreeMap::new()];
    let entries = rune_catalog_entries(&data.runes, &data.bases, &[&names[0], &names[1]], None);
    assert_eq!(entries.len(), 2);
    assert!(entries.iter().all(|entry| entry.lines.is_empty()));
    // Limits live in the context-free catalog too.
    let core = entries.iter().find(|e| e.name == "Bounded Core").unwrap();
    assert_eq!(core.limit, Some(1));
    assert_eq!(core.limit_id.as_deref(), Some("bounded"));
}

#[test]
fn unique_draft_resolves_variant_and_freezes_rolls() {
    let mut base = armour_base("Iron Mail");
    base.armour = None;
    base.item_class = "Amulet".into();
    base.id = "Metadata/Items/Amulets/IronAmulet".into();
    let bases = base_map(vec![base]);
    let unique = UniqueDef {
        name: "Test Unique".to_string(),
        base: "Iron Mail".to_string(),
        item_type: "amulet".to_string(),
        raw: "Test Unique\nIron Mail\nVariant: Old\nVariant: Current\nImplicits: 1\n{variant:1}+(5-7) to all Attributes\n{variant:2}+(50-100) to all Attributes\n".to_string(),
        variants: vec!["Old".into(), "Current".into()],
        league: None,
        source: None,
        upgrade: None,
    };
    let catalog_bases = unique_base_lines(&unique.raw, &bases);
    assert_eq!(catalog_bases.len(), 1);
    assert_eq!(catalog_bases[0].name, "Iron Mail");
    // Default selection picks "Current" (variant 2).
    let draft = draft_unique_item(&unique, &UniqueSelection::default(), &bases).unwrap();
    assert_eq!(draft.base, "Iron Mail");
    let text = draft.draft.build_raw();
    assert!(text.contains("Selected Variant: 2"));
    assert!(text.contains("+75 to all Attributes"), "{text}");
    // An out-of-range variant is rejected with the stable token.
    let selection = UniqueSelection {
        variant: Some(9),
        ..Default::default()
    };
    assert_eq!(
        draft_unique_item(&unique, &selection, &bases).unwrap_err(),
        ItemEditError::InvalidVariant
    );
    // A roll outside 0..=1 is rejected.
    let selection = UniqueSelection {
        rolls: BTreeMap::from([(4, 2.0)]),
        ..Default::default()
    };
    assert_eq!(
        draft_unique_item(&unique, &selection, &bases).unwrap_err(),
        ItemEditError::InvalidRoll
    );
}

fn mod_def(id: &str, generation_type: Option<u32>, group: Option<&str>) -> ModDef {
    ModDef {
        id: id.to_string(),
        name: None,
        mod_type: None,
        domain: 1,
        generation_type,
        level: 1,
        stats: Vec::<ModStat>::new(),
        tags: vec![],
        implicit_tags: vec![],
        group: group.map(str::to_string),
        families: None,
        spawn_weights: vec![SpawnWeight {
            tag: "default".to_string(),
            weight: 100,
        }],
    }
}

#[test]
fn crafting_projection_keeps_only_spawnable_mods() {
    let prefix = mod_def("Life1", Some(1), Some("IncreasedLife"));
    let implicit = mod_def("Implicit1", Some(3), Some("IncreasedLife"));
    let groupless = mod_def("Groupless", Some(1), None);
    assert_eq!(CraftMod::from_game(prefix).unwrap().kind, "prefix");
    assert!(CraftMod::from_game(implicit).is_none());
    assert!(CraftMod::from_game(groupless).is_none());
    let base = CraftBase::from_game(armour_base("Iron Mail"));
    assert_eq!(base.tags, ["body_armour", "armour"]);
}

#[test]
fn draft_validation_enforces_plausibility_bounds() {
    let bases = base_map(vec![armour_base("Iron Mail")]);
    let valid =
        ItemDraft::parse("Rarity: RARE\nDraft\nIron Mail\nItem Level: 85\nQuality: 20").unwrap();
    assert!(validate_item_draft(&valid, &bases).is_ok());
    let too_high = ItemDraft::parse("Rarity: RARE\nDraft\nIron Mail\nItem Level: 101").unwrap();
    assert_eq!(
        validate_item_draft(&too_high, &bases).unwrap_err(),
        ItemEditError::InvalidItem
    );
    let unknown = ItemDraft::parse("Rarity: NORMAL\nUnknown Base\nItem Level: 10").unwrap();
    assert_eq!(
        validate_item_draft(&unknown, &bases).unwrap_err(),
        ItemEditError::InvalidItem
    );
}

#[test]
fn default_socket_limit_applies_to_1_0_bases_without_legacy_override() {
    let mut trap = armour_base("Lead Trap");
    trap.item_class = "TrapTool".into();
    trap.armour = None;
    trap.weapon = Some(pobr_data::catalog::WeaponBaseStats {
        physical_min: 10,
        physical_max: 20,
        speed_ms: 600,
        crit_chance: 1000,
        range: 120,
        reload_time_ms: None,
    });
    let bases = base_map(vec![trap]);
    let runes = RunesDef {
        runes: vec![RuneDef {
            name: "Ancient Rune of Mechanism".into(),
            slots: BTreeMap::from([(
                "trap".into(),
                RuneSlotDef {
                    kind: "Rune".into(),
                    required_level: Some(1),
                    limit: None,
                    limit_id: None,
                    socket_bound: false,
                    can_socket_in_unique_items: true,
                    can_socket_in_jewellery: false,
                    can_socket_in_corrupted_sanctified: true,
                    lines: vec!["Traps have 15% Surpassing Chance to Rearm".into()],
                    rank: vec![],
                    stat_order: vec![],
                },
            )]),
        }],
    };
    let empty_names = BTreeMap::new();
    let input = AugmentAnalysisInput {
        base_items: &bases,
        overrides: &|| Ok(None),
        runes: &|| Ok(Some(runes.clone())),
        zh_tw_names: &empty_names,
        zh_cn_names: &empty_names,
    };
    let analysis = analyze_item_augments(
        "Rarity: RARE\nTest Trap\nLead Trap\n--------\nSockets: S\nItem Level: 80",
        &input,
    )
    .unwrap();
    assert!(analysis.info.editable, "reason={:?}", analysis.info.reason);
    assert_eq!(analysis.info.max_sockets, 4);
    assert_eq!(analysis.info.options.len(), 1);
}

#[test]
fn augments_rejects_version_base_variant_and_group_headers_and_reforge_clears_ward() {
    let data = TestData::new();
    let empty = BTreeMap::new();
    for header in [
        "Version: 0.1\nVersion: Current\nSelected Version: 2",
        "Base Variant: Regular\nBase Variant: Runemastered\nSelected Base Variant: 1",
        "Selected Variant Group: 1=2",
    ] {
        let text = format!(
            "Rarity: RARE\nDread Mantle\nIron Mail\n{header}\nSockets: S\nImplicits: 0\n+10 to Armour"
        );
        let analysis = data.with_input(&empty, &empty, |input| {
            analyze_item_augments(&text, input).unwrap()
        });
        assert!(!analysis.info.editable, "{header}");
        assert_eq!(
            analysis.info.reason,
            Some("special_augment_rules"),
            "{header}"
        );
    }

    // Non-Ward base preserves fallback Ward header on reforge.
    let ward_text = format!("{ARMOUR_TEXT}\nWard: 120");
    let analysis = data.with_input(&empty, &empty, |input| {
        analyze_item_augments(&ward_text, input).unwrap()
    });
    assert_eq!(analysis.draft.header.ward, Some(120.0));
    let reforged = reforge_runes(analysis, &["Iron Rune".to_string()], Some(2)).unwrap();
    assert_eq!(reforged.header.ward, Some(120.0));

    // Runic Ward base clears stale Ward header on reforge so calc recomputes from the base.
    let mut ward_base = armour_base("Runic Vest");
    ward_base.armour.as_mut().unwrap().ward = 50;
    let ward_bases = base_map(vec![ward_base]);
    let ward_input = AugmentAnalysisInput {
        base_items: &ward_bases,
        zh_tw_names: &empty,
        zh_cn_names: &empty,
        overrides: &|| Ok(None),
        runes: &|| Ok(Some(data.runes.clone())),
    };
    let runic_text = "\
Rarity: RARE
Ward Mantle
Runic Vest
Item Level: 82
Ward: 120
Sockets: S S
Rune: Iron Rune
Implicits: 1
{rune}20% increased Armour";
    let ward_analysis = analyze_item_augments(runic_text, &ward_input).unwrap();
    assert_eq!(ward_analysis.draft.header.ward, Some(120.0));
    let ward_reforged = reforge_runes(ward_analysis, &["Iron Rune".to_string()], Some(2)).unwrap();
    assert!(ward_reforged.header.ward.is_none());
}

#[test]
fn augments_saturates_extreme_socketed_effect_sum() {
    let mut belt = armour_base("Heavy Belt");
    belt.item_class = "Belt".into();
    belt.armour = None;
    let bases = base_map(vec![belt]);
    let mut rune = iron_rune();
    rune.slots
        .get_mut("armour")
        .unwrap()
        .can_socket_in_jewellery = true;
    rune.slots
        .get_mut("armour")
        .unwrap()
        .can_socket_in_unique_items = true;
    let runes = RunesDef { runes: vec![rune] };
    let empty = BTreeMap::new();
    let input = AugmentAnalysisInput {
        base_items: &bases,
        zh_tw_names: &empty,
        zh_cn_names: &empty,
        overrides: &|| Ok(None),
        runes: &|| Ok(Some(runes.clone())),
    };
    let text = "\
Rarity: UNIQUE
Darkness Enthroned
Heavy Belt
Sockets: S
Implicits: 0
This item gains bonuses from Socketed Items as though it was a Body Armour
3000000000% increased effect of Socketed Augment Items
3000000000% increased effect of Socketed Augment Items";
    let analysis = analyze_item_augments(text, &input).unwrap();
    assert!(analysis.info.editable);
    assert_eq!(analysis.info.options.len(), 1);
}

#[test]
fn draft_unique_item_preserves_enchant_marker_across_build_raw_roundtrip() {
    let base = armour_base("Iron Mail");
    let bases = base_map(vec![base]);
    let unique = UniqueDef {
        name: "Enchanted Unique".to_string(),
        base: "Iron Mail".to_string(),
        item_type: "body_armour".to_string(),
        raw: "Enchanted Unique\nIron Mail\nImplicits: 2\n{enchant}+20 to maximum Life\n+10% to Fire Resistance\n+50 to Armour\n".to_string(),
        variants: vec![],
        league: None,
        source: None,
        upgrade: None,
    };
    let drafted = draft_unique_item(&unique, &UniqueSelection::default(), &bases).unwrap();
    let enchant_line = drafted
        .draft
        .lines
        .iter()
        .find(|line| line.text == "+20 to maximum Life")
        .expect("enchant line present");
    assert_eq!(enchant_line.bucket, LineBucket::Enchant);
    assert!(enchant_line.annotations.enchant);

    let rebuilt = drafted.draft.build_raw();
    assert!(
        rebuilt.contains("{enchant}+20 to maximum Life"),
        "{rebuilt}"
    );
    let reparsed = ItemDraft::parse(&rebuilt).unwrap();
    let reparsed_enchant = reparsed
        .lines
        .iter()
        .find(|line| line.text == "+20 to maximum Life")
        .expect("reparsed enchant line");
    assert_eq!(reparsed_enchant.bucket, LineBucket::Enchant);
    assert!(reparsed_enchant.annotations.enchant);
    let calc = pobr_item::ParsedItem::parse(&rebuilt)
        .calculation()
        .unwrap();
    assert_eq!(calc.enchant_texts, ["+20 to maximum Life"]);
    assert_eq!(calc.implicit_texts, ["+10% to Fire Resistance"]);
}
