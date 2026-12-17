//! Charm slots.
//!
//! A belt grants them ("Has N Charm Slots", `local_charm_slots`), and so do
//! other modifiers and quest rewards ("+N Charm Slot", `num_charm_slots`), up
//! to the game version’s cap. "Charm Slots: N" on a belt is the item's total, not another
//! modifier. A charm in a slot fills it; "for each of your empty Charm slots"
//! counts the others.

use pobr_build::{BuildData, DataOrchestratorOptions, calculate_with_data, parse_build};

const PER_EMPTY_SLOT: &str = "+40 to Spirit for each of your empty Charm slots";

use crate::test_data as data;

/// The character's Spirit with a Heavy Belt carrying `belt` lines (header
/// lines first, then implicits), `charms` Golden Charms in the Charm slots
/// and `extra` modifiers from elsewhere.
fn spirit(data: &BuildData, belt: &[&str], implicits: usize, charms: usize, extra: &[&str]) -> f64 {
    let mut items = format!("<Item id=\"1\">Rarity: RARE\nTest Belt\nHeavy Belt\n");
    for (index, line) in belt.iter().enumerate() {
        if index == belt.len() - implicits {
            items.push_str(&format!("Implicits: {implicits}\n"));
        }
        items.push_str(line);
        items.push('\n');
    }
    items.push_str("</Item>");
    let mut slots = String::from(r#"<Slot name="Belt" itemId="1"/>"#);
    for charm in 0..charms {
        let id = charm + 2;
        items.push_str(&format!(
            "<Item id=\"{id}\">Rarity: NORMAL\nGolden Charm\nImplicits: 0\n</Item>"
        ));
        slots.push_str(&format!(
            r#"<Slot name="Charm {}" itemId="{id}" active="true"/>"#,
            charm + 1
        ));
    }
    let xml = format!(
        r#"<PathOfBuilding2>
<Build level="80" className="Druid" ascendClassName="None"/>
<Items activeItemSet="1">{items}<ItemSet id="1">{slots}</ItemSet></Items>
</PathOfBuilding2>"#
    );
    let build = parse_build(&xml).expect("parse synthetic build");
    let options = DataOrchestratorOptions {
        extra_modifier_texts: extra.iter().map(|text| (*text).to_string()).collect(),
        ..Default::default()
    };
    calculate_with_data(&build, data, &options)
        .expect("calculate")
        .spirit
}

/// The empty Charm slots "for each of your empty Charm slots" counts.
fn empty_slots(
    data: &BuildData,
    belt: &[&str],
    implicits: usize,
    charms: usize,
    extra: &[&str],
) -> f64 {
    let with: Vec<&str> = extra.iter().copied().chain([PER_EMPTY_SLOT]).collect();
    (spirit(data, belt, implicits, charms, &with) - spirit(data, belt, implicits, charms, extra))
        / 40.0
}

#[test]
fn a_charm_fills_a_slot() {
    let data = data();
    let belt = ["Has 2 Charm Slots"];
    assert_eq!(empty_slots(&data, &belt, 1, 0, &[]), 2.0);
    assert_eq!(empty_slots(&data, &belt, 1, 1, &[]), 1.0);
    assert_eq!(empty_slots(&data, &belt, 1, 2, &[]), 0.0);
}

#[test]
fn higher_charms_use_the_loaded_pack_and_still_require_a_budget() {
    let mut data = data().clone();
    let mut build = parse_build(r#"<PathOfBuilding2><Build level="80" className="Druid"/><Items><Item id="1">Rarity: NORMAL
Ruby Charm
Implicits: 0
</Item><ItemSet id="1"><Slot name="Charm 6" itemId="1" active="true"/></ItemSet></Items></PathOfBuilding2>"#).unwrap();
    let (_, ruby) = build.utility_slots.pop().unwrap();
    let calculate = |build: &_, data: &_, slots| {
        calculate_with_data(
            build,
            data,
            &DataOrchestratorOptions {
                extra_modifier_texts: vec![format!("+{slots} Charm Slots"), PER_EMPTY_SLOT.into()],
                ..Default::default()
            },
        )
        .unwrap()
    };
    for (slot, cap, budget, admitted) in [
        ("Charm 1", 3.0, 2, 1),
        ("Charm 6", 3.0, 6, 0),
        ("Charm 6", 6.0, 0, 0),
        ("Charm 6", 6.0, 6, 1),
    ] {
        std::sync::Arc::make_mut(&mut data.constants)
            .game_constants
            .game
            .charm_limit_cap = cap;
        build.inactive_utility_slots.clear();
        let empty = calculate(&build, &data, budget);
        build.utility_slots.push((slot.into(), ruby.clone()));
        let filled = calculate(&build, &data, budget);
        assert_eq!(filled.limit_views.charm_slot_cap, cap);
        assert_eq!(filled.limit_views.charm_limit, (budget as f64).min(cap));
        assert_eq!(
            filled.fire_resistance_total - empty.fire_resistance_total,
            f64::from(admitted) * 25.0
        );
        assert_eq!(empty.spirit - filled.spirit, f64::from(admitted) * 40.0);
        assert_eq!(
            filled.utility_stats.contains_key("Charm6Duration"),
            slot == "Charm 6" && cap == 6.0
        );
        build
            .inactive_utility_slots
            .append(&mut build.utility_slots);
        let unselected = calculate(&build, &data, budget);
        assert_eq!(
            unselected.spirit, filled.spirit,
            "unselecting {slot} does not empty it"
        );
        assert_eq!(
            unselected.fire_resistance_total,
            empty.fire_resistance_total
        );
    }
    let belt = ["Has 6 Charm Slots"];
    assert_eq!(empty_slots(&data, &belt, 1, 0, &[]), 6.0);
    assert_eq!(empty_slots(&data, &belt, 1, 6, &[]), 0.0);
}

#[test]
fn only_supported_charms_compete_for_the_character_budget() {
    let mut data = data().clone();
    let mut items = String::new();
    let mut slots = String::new();
    // Distinct bases stack. Give each a measurable payload and put slot 6 first.
    for (id, base) in [
        (6, "Ruby"),
        (1, "Sapphire"),
        (2, "Topaz"),
        (3, "Golden"),
        (4, "Stone"),
        (5, "Thawing"),
    ] {
        items.push_str(&format!("<Item id=\"{id}\">Rarity: NORMAL\n{base} Charm\nImplicits: 0\n+{id}% to Chaos Resistance during effect\n</Item>"));
        slots.push_str(&format!(
            r#"<Slot name="Charm {id}" itemId="{id}" active="true"/>"#
        ));
    }
    let xml = format!(
        r#"<PathOfBuilding2><Build level="80" className="Druid"/><Items>{items}<ItemSet id="1">{slots}</ItemSet></Items></PathOfBuilding2>"#
    );
    let build = parse_build(&xml).unwrap();
    let base_resist = calculate_with_data(&build, &data, &Default::default())
        .unwrap()
        .chaos_resistance_total;
    for (cap, budget, resist) in [(3.0, 1, 1.0), (6.0, 1, 6.0), (3.0, 6, 6.0), (6.0, 6, 21.0)] {
        std::sync::Arc::make_mut(&mut data.constants)
            .game_constants
            .game
            .charm_limit_cap = cap;
        let options = DataOrchestratorOptions {
            extra_modifier_texts: vec![format!("+{budget} Charm Slots")],
            ..Default::default()
        };
        assert_eq!(
            calculate_with_data(&build, &data, &options)
                .unwrap()
                .chaos_resistance_total
                - base_resist,
            resist,
            "cap {cap}, budget {budget}"
        );
    }
}

#[test]
fn the_belts_charm_slots_line_is_its_total() {
    let data = data();
    let belt = ["Charm Slots: 1", "Has 1 Charm Slot"];
    assert_eq!(empty_slots(&data, &belt, 1, 0, &[]), 1.0);
}

#[test]
fn charm_slots_add_up_to_six() {
    let data = data();
    let extra = ["+1 Charm Slot"];
    assert_eq!(empty_slots(&data, &["Has 1 Charm Slot"], 1, 0, &extra), 2.0);
    assert_eq!(
        empty_slots(&data, &["Has 3 Charm Slots"], 1, 0, &extra),
        4.0
    );
    assert_eq!(
        empty_slots(&data, &["Has 3 Charm Slots"], 1, 1, &extra),
        3.0
    );
    assert_eq!(
        empty_slots(
            &data,
            &["Has 3 Charm Slots"],
            1,
            0,
            &["+3 Charm Slots", "+1 Charm Slot"]
        ),
        6.0
    );
}
