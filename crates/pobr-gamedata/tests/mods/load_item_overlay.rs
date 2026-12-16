//! Load tests for the data prerequisites: `overlay/mod_scalability.json` /
//! `overlay/catalysts.json` / `overlay/runes.json` / `overlay/uniques.json`
//! (spot checks, vendor line numbers noted as the source, commit `2df5a74`).

use pobr_gamedata::{GameData, repo_data_root};

fn version() -> String {
    pobr_gamedata::data_version()
}

fn game_data() -> GameData {
    GameData::new(repo_data_root().join(version()))
}

/// mod_scalability: entry-count order of magnitude, strictly ascending
/// templates, and spot checks against `Stats.IsScalable` +
/// `stat_descriptions.csd` projections.
#[test]
fn mod_scalability_samples() {
    let def = game_data()
        .mod_scalability()
        .unwrap()
        .expect("mod_scalability.json should be present");
    assert!(
        def.entries.len() >= 15000,
        "stat_descriptions.csd yields ~15800 templates (got {})",
        def.entries.len()
    );
    assert!(
        def.entries
            .array_windows()
            .all(|[a, b]| a.template < b.template),
        "templates should be strictly ascending (unique key)"
    );
    let find = |t: &str| {
        def.entries
            .iter()
            .find(|e| e.template == t)
            .unwrap_or_else(|| panic!("template {t:?} missing"))
    };
    let armour = find("# Armour per 2 Strength");
    assert_eq!(armour.slots.len(), 1);
    assert!(armour.slots[0].is_scalable);
    assert!(armour.slots[0].formats.is_empty());
    let keystone = find("#");
    assert_eq!(keystone.slots[0].formats, ["passive_keystone_index"]);
    // `armour_while_you_do_not_have_avatar_of_fire` has Stats.IsScalable = false.
    let unscalable = find("# Armour while you do not have Avatar of Fire");
    assert!(!unscalable.slots[0].is_scalable);
    // In 1.0 facts, `local_soul_core_effect_+%` has Stats.IsScalable = false
    // (confirming this overlay comes from current facts rather than the frozen 0.5 seed).
    let soul_core_effect = find("#% increased effect of Socketed Soul Cores");
    assert_eq!(soul_core_effect.slots.len(), 1);
    assert!(!soul_core_effect.slots[0].is_scalable);
}

/// Target catalyst facts retain the thirteen historical codec identities;
/// tags come from AlternateQualityTypes rather than expanded vendor aliases.
#[test]
fn catalysts_thirteen_entries() {
    let def = game_data()
        .catalysts()
        .unwrap()
        .expect("catalysts.json should be present");
    assert_eq!(def.catalysts.len(), 13);
    for (i, c) in def.catalysts.iter().enumerate() {
        assert_eq!(c.id as usize, i + 1, "id should be 1-based and contiguous");
    }
    let third = &def.catalysts[2];
    assert_eq!(third.name, "Carapace");
    assert_eq!(third.descriptor, "Defence");
    assert_eq!(third.tags, ["defences"]);
    // A spot check on the first/last entries (Item.lua:14-15)
    assert_eq!(def.catalysts[0].name, "Flesh");
    assert_eq!(def.catalysts[0].descriptor, "Life");
    assert_eq!(def.catalysts[12].name, "Necrotic");
    assert_eq!(def.catalysts[12].descriptor, "Minion");
}

/// Facts-projected `overlay/base_item_overrides.json` carries all 13 PoE2 charm
/// buffs (including 1.0 Cleansing Charm) plus class-derived socket limits and
/// subtypes without legacy numeric/tag overrides.
#[test]
fn base_item_overrides_project_charms_and_sockets() {
    let def = game_data()
        .base_item_overrides()
        .unwrap()
        .expect("base_item_overrides.json should be present");
    let find = |name: &str| {
        def.overrides
            .iter()
            .find(|e| e.name == name)
            .unwrap_or_else(|| panic!("base_item_override {name:?} missing"))
    };
    let charm_count = def
        .overrides
        .iter()
        .filter(|e| e.charm_buff.is_some())
        .count();
    assert_eq!(charm_count, 13, "expected all 13 UtilityFlask charms");
    assert_eq!(
        find("Ruby Charm").charm_buff.as_deref(),
        Some(&["+25% to Fire Resistance".to_string()][..])
    );
    assert_eq!(
        find("Amethyst Charm").charm_buff.as_deref(),
        Some(&["+18% to Chaos Resistance".to_string()][..])
    );
    assert_eq!(
        find("Thawing Charm").charm_buff.as_deref(),
        Some(&["Immune to Freeze".to_string()][..])
    );
    assert_eq!(
        find("Silver Charm").charm_buff.as_deref(),
        Some(&["Your speed is unaffected by Slows".to_string()][..])
    );
    assert_eq!(
        find("Cleansing Charm").charm_buff.as_deref(),
        Some(&["Immune to Curses".to_string()][..])
    );
    // Legacy numeric/tag overrides are owned by base/base_items.json.
    assert!(def.overrides.iter().all(|e| {
        e.block_chance.is_none()
            && e.spirit.is_none()
            && e.reload_time_ms.is_none()
            && e.tags.is_none()
            && e.req_str.is_none()
            && e.req_dex.is_none()
            && e.req_int.is_none()
    }));
}

/// Rune spot checks against PoB2 ce566eac (0.5.5): the rank field was
/// removed, and nested bonded bonuses retain their conditional raw syntax.
#[test]
fn runes_samples() {
    let def = game_data()
        .runes()
        .unwrap()
        .expect("runes.json should be present");
    assert!(
        def.runes.len() >= 250,
        "rune entry count order of magnitude (measured 283)"
    );
    let find = |name: &str| {
        def.runes
            .iter()
            .find(|r| r.name == name)
            .unwrap_or_else(|| panic!("rune {name:?} missing"))
    };
    let hayoxi = find("Hayoxi's Soul Core of Heatproofing");
    let helmet = &hayoxi.slots["helmet"];
    assert_eq!(helmet.kind, "SoulCore");
    assert_eq!(helmet.lines, ["+40% of Armour also applies to Cold Damage"]);
    assert!(helmet.rank.is_empty());
    let desert = find("Desert Rune");
    let weapon = &desert.slots["weapon"];
    assert_eq!(weapon.kind, "Rune");
    assert_eq!(
        weapon.lines,
        [
            "Adds 7 to 11 Fire Damage",
            "Bonded: 30% increased Ignite Magnitude"
        ]
    );
    // Target-rendered CSD keeps packet/line order, not vendor display ordinals.
    assert!(weapon.stat_order.is_empty());
    // All socketables (including Fox Idol, Idol of Silk, Serle's Triumph, and
    // the ASCII import alias) are projected directly from facts + CSD.
    let fox = find("Fox Idol");
    assert_eq!(
        fox.slots["body armour"].lines,
        [
            "Other Idols socketed in this item gain the benefits of their Bonded modifiers",
            "Bonded: +5% to Quality of all Skills",
        ]
    );
    assert!(fox.slots["body armour"].rank.is_empty());
    assert!(fox.slots["body armour"].stat_order.is_empty());
    let silk = find("Idol of Silk");
    assert_eq!(
        silk.slots["buckler"].lines,
        ["Bonded: 30% increased Parry Range"]
    );
    assert!(silk.slots["buckler"].rank.is_empty());
    let serle = find("Serle's Triumph");
    assert_eq!(serle.slots["armour"].lines, ["+1 Suffix Modifier allowed"]);
    assert!(serle.slots["armour"].rank.is_empty());
    let alias = find("Legacy of Mjolner");
    let canonical = find("Legacy of Mjölner");
    assert_eq!(alias.slots, canonical.slots);
}

/// uniques: two layers — The Anvil's (Data/Uniques/amulet.lua:5-15) raw
/// block kept byte-for-byte + the pre-parsed index (name/base/variants).
#[test]
fn uniques_double_layer() {
    let def = game_data()
        .uniques()
        .unwrap()
        .expect("uniques.json should be present");
    assert!(
        def.uniques.len() >= 350,
        "unique entry count order of magnitude (measured 392)"
    );
    let anvil = def
        .uniques
        .iter()
        .find(|u| u.name == "The Anvil")
        .expect("The Anvil should be present");
    assert_eq!(anvil.base, "Bloodstone Amulet");
    assert_eq!(anvil.item_type, "amulet");
    assert_eq!(anvil.variants, ["Pre 0.2.0", "Pre 0.4.0", "Current"]);
    // The raw layer keeps vendor's annotations byte-for-byte ({tags:...}
    // and (min-max) range shapes)
    assert!(anvil.raw.contains("{tags:life}+(30-40) to maximum Life"));
    assert!(anvil.raw.contains("Variant: Pre 0.2.0"));
    // The index layer is minimal: League/Source lines (stored when present)
    assert!(
        def.uniques.iter().any(|u| u.league.is_some()),
        "League line pre-parsing should be present"
    );
    assert!(
        def.uniques.iter().any(|u| u.source.is_some()),
        "Source line pre-parsing should be present"
    );
    // item_type covers vendor's main itemTypes domains
    for ty in ["amulet", "body", "helmet", "ring", "bow", "flask", "jewel"] {
        assert!(
            def.uniques.iter().any(|u| u.item_type == ty),
            "item_type {ty} missing"
        );
    }
    assert!(
        def.uniques
            .array_windows()
            .all(|[a, b]| (&a.item_type, &a.name) <= (&b.item_type, &b.name)),
        "uniques should be sorted ascending by (item_type, name)"
    );
}

/// The three lookup-table Diamond jewels are projected directly from target
/// facts (`PassiveKeystoneList`, `Affinities`, `SkillGemsForUniqueStat`,
/// `UniqueJewelLimits`, `Mods`, and `stat_descriptions.csd`).
#[test]
fn uniques_include_facts_projected_lookup_diamonds() {
    let def = game_data()
        .uniques()
        .unwrap()
        .expect("uniques.json should be present");
    let find = |name: &str| {
        def.uniques
            .iter()
            .find(|u| u.name == name)
            .unwrap_or_else(|| panic!("unique {name:?} missing"))
    };

    let from_nothing = find("From Nothing");
    assert_eq!(from_nothing.base, "Diamond");
    assert_eq!(from_nothing.item_type, "jewel");
    assert_eq!(from_nothing.variants.len(), 38);
    assert!(from_nothing.variants.iter().any(|v| v == "Avatar of Fire"));
    assert!(
        from_nothing
            .variants
            .iter()
            .any(|v| v == "Trarthan Ingenuity")
    );
    assert!(from_nothing.raw.contains("Radius: Small\n"));
    assert!(from_nothing.raw.contains("Limited to: 1\n"));
    assert!(from_nothing.raw.contains(
        "Passives in Radius of Avatar of Fire can be Allocated without being connected to your tree"
    ));

    let pale = find("Pale Sovereign's Demand");
    assert_eq!(pale.base, "Diamond");
    assert_eq!(pale.item_type, "jewel");
    assert_eq!(pale.variants.len(), 97);
    assert!(pale.raw.contains("Version: Lesser + Moderate\n"));
    assert!(pale.raw.contains("Version: Lesser + Moderate + Greater\n"));
    assert!(pale.raw.contains("Limited to: 1\n"));
    assert!(pale.raw.contains("{group:1}Grants Lesser "));
    assert!(pale.raw.contains("{group:2}Grants Moderate "));
    assert!(pale.raw.contains("{group:3}{version:2}Grants Greater "));

    let prism = find("Prism of Belief");
    assert_eq!(prism.base, "Diamond");
    assert_eq!(prism.item_type, "jewel");
    assert!(
        prism.variants.len() >= 250,
        "SkillGemsForUniqueStat yields ~298 distinct skills (got {})",
        prism.variants.len()
    );
    for skill in ["Earthshatter", "Summon Spectre", "Tamed Companion"] {
        assert!(
            prism.variants.iter().any(|v| v == skill),
            "Prism of Belief missing {skill:?}"
        );
    }
    assert!(prism.raw.contains("Limited to: 1\n"));
    assert!(
        prism
            .raw
            .contains("+(1-3) to Level of all Earthshatter Skills")
    );
}

/// The 10 curated 1.0/Abyssal uniques (`rules/policies/uniques.json`) are
/// projected from target `facts` (`BaseItemTypes`, `Mods`, `ModGrantedSkills`,
/// `UniqueJewelLimits`, `Tags`) and global `stat_descriptions.csd`.
#[test]
fn uniques_include_curated_1_0_and_abyssal_uniques() {
    let def = game_data()
        .uniques()
        .unwrap()
        .expect("uniques.json should be present");
    let find = |name: &str| {
        def.uniques
            .iter()
            .find(|u| u.name == name)
            .unwrap_or_else(|| panic!("unique {name:?} missing"))
    };

    for (name, base, item_type, snippet) in [
        (
            "Aegis Aurora",
            "Deified Crest Shield",
            "shield",
            "Recover Energy Shield equal to 2% of Armour over 4 seconds when you Block",
        ),
        (
            "The Hallowed Monarch",
            "Lavish Crown",
            "helmet",
            "Grants Skill: Level (1-20) Holyflame Link",
        ),
        (
            "Duskblight",
            "Bold Sabatons",
            "boots",
            "Grants Skill: Level (1-20) Impurity",
        ),
        (
            "Kaom's Roots",
            "Monument Greaves",
            "boots",
            "Grants Skill: Level (1-20) Mountain's Wake",
        ),
        (
            "Molten Tenet",
            "Plate Belt",
            "belt",
            "10% of Fire Damage prevented Recouped as Life",
        ),
        (
            "Riptide",
            "Seaglass Spear",
            "spear",
            "Grants Skill: Level (1-20) Tasalio's Charge",
        ),
        (
            "The Flame of Hope",
            "Tribal Bow",
            "bow",
            "Grants Skill: Level (1-20) Blazing Vortex",
        ),
        (
            "Winter's Bite",
            "Glass Shank",
            "dagger",
            "No Physical Damage",
        ),
    ] {
        let entry = find(name);
        assert_eq!(entry.base, base, "{name}");
        assert_eq!(entry.item_type, item_type, "{name}");
        assert!(entry.raw.contains(snippet), "{name}: {}", entry.raw);
    }

    let heart = find("Heart of the Well");
    assert_eq!(heart.base, "Diamond");
    assert_eq!(heart.item_type, "jewel");
    assert_eq!(heart.variants.len(), 68);
    assert!(heart.raw.contains("Limited to: 1\n"));
    assert!(heart.raw.contains("{group:1,2}{desecrated}"));
    assert!(heart.raw.contains("{group:3,4}{desecrated}"));

    let grip = find("Grip of Kulemak");
    assert_eq!(grip.base, "Abyssal Signet");
    assert_eq!(grip.item_type, "ring");
    assert_eq!(grip.variants.len(), 92);
    assert!(grip.raw.contains("Inflict Abyssal Wasting on Hit\n"));
    assert!(
        grip.raw
            .contains("(20-30)% reduced Presence Area of Effect\n")
    );
    assert!(grip.raw.contains("{group:1,2,3,4}{desecrated}"));
}

/// Missing-table tolerance: in an empty directory, all four new domains
/// return Ok(None), no panic.
#[test]
fn missing_overlay_files_yield_none() {
    let dir = std::env::temp_dir().join(format!("pobr-pre-m5c-missing-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let data = GameData::new(&dir);
    assert!(data.mod_scalability().unwrap().is_none());
    assert!(data.catalysts().unwrap().is_none());
    assert!(data.runes().unwrap().is_none());
    assert!(data.uniques().unwrap().is_none());
}
