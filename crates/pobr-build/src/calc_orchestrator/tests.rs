use super::collect::combine_wrapped_then_filter;
use super::conditions::{combat_conditions, weapon_cfg_flags, weapon_type_conditions};
use super::skill::mods::skill_base_modifiers;
use super::skill::resolve::{GemPropertyKind, pick_group_main_skill};
use super::skill::triggers::trigger_modifiers;
use super::*;
use crate::build::{Build, CharacterIdentity, RadiusJewel, SocketGroup};
use crate::build_data::{BuildData, ClassBaseAttributes, ResolvedSkillLevel};
use pobr_calc::calc::MinimalInput;
use pobr_data::item::{EquipmentSlot, Item, ItemBaseId, ItemRarity, RolledDefence};
use pobr_data::modifier::ModFlags;
use pobr_data::monster::EnemyTier;
use pobr_data::passive_tree::{NodeId, PassiveTreeSpec};
use pobr_rules::CampaignProgress;
use pobr_rules::parse::mod_parser::ParseCtx;
use pobr_rules::session::CalculationSession;
use pobr_rules::skill_env::unarmed_contribution;
use std::collections::HashMap;

#[cfg(test)]
/// Shared engine rules for tests (synthetic data, reused across the whole test binary).
pub(crate) fn test_parser_rules()
-> std::sync::Arc<pobr_rules::parse::mod_parser::CompiledParserRules> {
    static RULES: std::sync::LazyLock<
        std::sync::Arc<pobr_rules::parse::mod_parser::CompiledParserRules>,
    > = std::sync::LazyLock::new(|| {
        std::sync::Arc::new(pobr_rules::parse::mod_parser::synthetic_compiled_rules())
    });
    RULES.clone()
}

#[cfg(test)]
mod ring3_tests {
    use super::*;
    use crate::build::Build;
    use crate::build_data::BuildData;
    use pobr_calc::calc::MinimalInput;
    use pobr_data::item::{EquipmentSlot, Item, ItemBaseId, ItemRarity, RolledDefence};
    use pobr_data::passive_tree::{NodeId, PassiveTreeSpec};
    use std::collections::HashMap;

    fn life_ring() -> Item {
        Item {
            base: ItemBaseId::from("Ring"),
            rarity: ItemRarity::Rare,
            quality: 0,
            corrupted: false,
            implicit_texts: vec![],
            modifier_texts: vec!["+30 to maximum Life".into()],
            enchant_texts: vec![],
            rolled_defence: RolledDefence::default(),
            socketed: Vec::new(),
            parsed_stats: vec![],
            mod_line_meta: Vec::new(),
        }
    }

    fn ring_slot_data() -> BuildData {
        // A "+1 Ring Slot" mod node (modelled after Ritualist's "Unfurled Finger").
        let node = pobr_data::catalog::PassiveNodeDef {
            native_stats: None,
            apply_to_armour: false,
            skill: 34785,
            id: "ascendancy_ritualist_unfurled_finger".into(),
            name: Some("Unfurled Finger".into()),
            kind: pobr_data::catalog::PassiveNodeKind::Notable,
            stats: vec!["+1 Ring Slot".into()],
            group: None,
            orbit: None,
            orbit_index: None,
            x: None,
            y: None,
            connections: vec![],
            ascendancy_id: Some("Huntress3".into()),
            unlock_constraint: None,
            variants: vec![],
            variant_effects: vec![],
            icon: None,
        };
        let mut passive_nodes = HashMap::new();
        passive_nodes.insert(34785u32, node);
        BuildData {
            passive_nodes,
            parser_rules: Some(test_parser_rules()),
            ..data_with_monster_scaling()
        }
    }

    fn base_opts() -> DataOrchestratorOptions {
        DataOrchestratorOptions {
            base_input: MinimalInput {
                base_life: 100.0,
                ..MinimalInput::default()
            },
            inject_character_base: false,
            ..Default::default()
        }
    }

    /// Without an allocated "+1 Ring Slot", the Ring 3 item is ignored entirely
    /// (same semantics as PoB2 CalcSetup.lua:821 "ignore item in Ring 3 if The
    /// Unseen Hand is not allocated").
    #[test]
    fn ring3_ignored_without_additional_ring_slot() {
        let build = Build::new().set_item(EquipmentSlot::Ring3, life_ring());
        let out = calculate_with_data(&build, &ring_slot_data(), &base_opts()).expect("calc");
        assert_eq!(
            out.life, 100.0,
            "Ring 3 is ignored when +1 Ring Slot has not been allocated"
        );
    }

    /// Ring 3 mods take effect once the "+1 Ring Slot" node is allocated.
    #[test]
    fn ring3_counts_with_additional_ring_slot() {
        let build = Build::new()
            .set_item(EquipmentSlot::Ring3, life_ring())
            .with_tree(PassiveTreeSpec {
                allocated_nodes: vec![NodeId(34785)],
                ..Default::default()
            });
        let out = calculate_with_data(&build, &ring_slot_data(), &base_opts()).expect("calc");
        assert_eq!(
            out.life, 130.0,
            "Ring 3 mods take effect once +1 Ring Slot is allocated"
        );
    }
}

/// Engine parse context for tests (synthetic rules, compiled once and shared across the process).
fn test_ctx() -> ParseCtx<'static> {
    use std::sync::LazyLock;
    static RULES: LazyLock<std::sync::Arc<pobr_rules::parse::mod_parser::CompiledParserRules>> =
        LazyLock::new(test_parser_rules);
    ParseCtx::with_engine(&RULES)
}

/// Wrapped tree-line merging (vendor PassiveTree.lua:445-462): when a single
/// line fails to parse, it's joined with the next line and retried; if that
/// also fails, the line is dropped and subsequent lines continue independently.
#[test]
fn combine_wrapped_then_filter_joins_wrapped_tree_lines() {
    // Demolitionist example: two lines = one mod (a `\n`-wrapped stat in the catalog).
    let joined = combine_wrapped_then_filter(
        vec![
            "Gain 4% of Damage as Extra Fire Damage for".into(),
            "every different Grenade fired in the past 8 seconds".into(),
        ],
        test_ctx(),
    );
    assert_eq!(
            joined,
            vec![
                "Gain 4% of Damage as Extra Fire Damage for every different Grenade fired in the past 8 seconds"
                    .to_string()
            ]
        );

    // Independently parseable lines are unaffected; lines that still fail after merging are dropped, as before.
    let mixed = combine_wrapped_then_filter(
        vec![
            "10% increased Damage".into(),
            "this line is not a known modifier".into(),
            "+50 to maximum Life".into(),
        ],
        test_ctx(),
    );
    assert_eq!(
        mixed,
        vec![
            "10% increased Damage".to_string(),
            "+50 to maximum Life".to_string()
        ]
    );
}

fn life_item(amount: &str) -> Item {
    Item {
        base: ItemBaseId::from("Iron Ring"),
        rarity: ItemRarity::Rare,
        quality: 0,
        corrupted: false,
        implicit_texts: vec![],
        modifier_texts: vec![format!("+{amount} to maximum Life")],
        enchant_texts: vec![],
        rolled_defence: RolledDefence::default(),
        socketed: Vec::new(),
        parsed_stats: vec![],
        mod_line_meta: Vec::new(),
    }
}

/// Use nonzero, synthetic per-level scales without loading unrelated game domains.
fn data_with_monster_scaling() -> BuildData {
    let mut data = BuildData::empty();
    data.skill_type_table = pobr_rules::parse::mod_parser::synthetic_skill_type_table();
    std::sync::Arc::make_mut(&mut data.constants).monster_scaling =
        pobr_rules::parse::mod_parser::synthetic_monster_scaling();
    data
}

/// An amulet whose only line is a gem level bonus, or the build without one.
fn with_level_bonus(build: &Build, bonus: u32) -> Build {
    use pobr_data::item::{EquipmentSlot, Item, ItemBaseId, ItemRarity, RolledDefence};
    let mut build = build.clone();
    build.items.insert(
        EquipmentSlot::Amulet,
        Item {
            base: ItemBaseId::from("Lunar Amulet"),
            rarity: ItemRarity::Rare,
            quality: 0,
            corrupted: false,
            implicit_texts: Vec::new(),
            modifier_texts: vec![format!("+{bonus} to Level of all Spell Skills")],
            enchant_texts: Vec::new(),
            rolled_defence: RolledDefence::default(),
            socketed: Vec::new(),
            parsed_stats: Vec::new(),
            mod_line_meta: Vec::new(),
        },
    );
    build
}

fn level_total(scope: SelectionScope<'_>) -> u32 {
    scope
        .gem_property_bonuses()
        .iter()
        .filter(|bonus| bonus.kind == GemPropertyKind::Level)
        .map(|bonus| bonus.value)
        .sum()
}

#[test]
fn selection_scope_keeps_nested_calculations_and_snapshots_isolated() {
    let data = data_with_monster_scaling();
    let options = DataOrchestratorOptions::default();
    let mut outer = with_level_bonus(&Build::new(), 2);
    let other = with_level_bonus(&outer, 5);
    {
        let outer_memo = SelectionMemo::new(&data);
        let outer_scope = outer_memo.scoped_to(&outer);
        let cached = outer_scope.gem_property_bonuses();
        assert_eq!(level_total(outer_scope), 2);

        let mut child = outer.clone();
        child.main_socket_group = Some(1);
        let child_scope = outer_scope.reselect(&child);
        assert!(std::ptr::eq(cached, child_scope.gem_property_bonuses()));

        // The fresh entry point re-enters the pipeline while the outer memo is live.
        calculate_with_data_session(&other, &data, &options).unwrap();
        let other_memo = SelectionMemo::new(&data);
        let other_scope = other_memo.scoped_to(&other);
        assert_eq!(level_total(other_scope), 5);
        assert!(std::ptr::eq(cached, outer_scope.gem_property_bonuses()));
    }

    // Mutate the same build and call again. A new memo cannot see the earlier result.
    outer.items = other.items;
    assert_eq!(level_total(SelectionMemo::new(&data).scoped_to(&outer)), 5);
}

// Text-only path (backward compatible, preserves the existing assertions)

#[test]
fn calculates_with_life_modifier() {
    let build = Build::new()
        .with_character(CharacterIdentity {
            level: 1,
            class_name: "Ranger".into(),
            ascendancy_name: String::new(),
        })
        .set_item(EquipmentSlot::Ring1, life_item("50"));

    let opts = OrchestratorOptions {
        base_input: MinimalInput {
            base_life: 100.0,
            ..MinimalInput::default()
        },
        extra_modifier_texts: vec![],
    };

    let out = synthetic_calculate(&build, &opts).expect("calc");
    assert_eq!(out.life, 150.0);
}

#[test]
fn empty_build_calculates_base() {
    let build = Build::new();
    let opts = OrchestratorOptions {
        base_input: MinimalInput {
            base_life: 80.0,
            ..MinimalInput::default()
        },
        extra_modifier_texts: vec![],
    };
    let out = synthetic_calculate(&build, &opts).expect("calc");
    assert_eq!(out.life, 80.0);
}

// End-to-end attribution path (calculate_with_data)

#[test]
fn data_path_item_life_matches_text_path() {
    // Equipment goes through the add_item attribution path; values should match the text-only path.
    let build = Build::new().set_item(EquipmentSlot::Ring1, life_item("50"));
    let data = BuildData {
        parser_rules: Some(test_parser_rules()),
        ..data_with_monster_scaling()
    };
    let opts = DataOrchestratorOptions {
        base_input: MinimalInput {
            base_life: 100.0,
            ..MinimalInput::default()
        },
        inject_character_base: false,
        ..Default::default()
    };
    let out = calculate_with_data(&build, &data, &opts).expect("calc");
    assert_eq!(out.life, 150.0);
}

#[test]
fn character_base_injects_life_from_class_and_level() {
    // Derive CharacterBase from the injected class-attributes table; life = 28 + 12*level + 2*str.
    let mut class_attributes = HashMap::new();
    class_attributes.insert(
        "Warrior".to_string(),
        ClassBaseAttributes {
            strength: 15,
            dexterity: 7,
            intelligence: 7,
        },
    );
    let data = BuildData {
        class_attributes,
        ..data_with_monster_scaling()
    };
    let build = Build::new().with_character(CharacterIdentity {
        level: 10,
        class_name: "Warrior".into(),
        ascendancy_name: String::new(),
    });

    let opts = DataOrchestratorOptions {
        inject_character_base: true,
        ..Default::default()
    };
    let out = calculate_with_data(&build, &data, &opts).expect("calc");
    // 12*10 + 16 + 2*15 = 166 (PoB2 `Life BASE 12 × Level + 16`).
    assert_eq!(out.life, 166.0);

    // Injection off → no CharacterBase life.
    let opts_off = DataOrchestratorOptions {
        inject_character_base: false,
        ..Default::default()
    };
    let out_off = calculate_with_data(&build, &data, &opts_off).expect("calc");
    assert_eq!(out_off.life, 0.0);
    assert!(
        out.life > out_off.life,
        "CharacterBase in effect raises life"
    );
}

#[test]
fn passive_node_contributes_attributed_life() {
    let data = crate::synthetic_build_data();
    let build = Build::new().with_tree(PassiveTreeSpec {
        allocated_nodes: vec![NodeId(3)],
        ..Default::default()
    });

    let opts = DataOrchestratorOptions {
        base_input: MinimalInput {
            base_life: 100.0,
            ..MinimalInput::default()
        },
        inject_character_base: false,
        ..Default::default()
    };
    let out = calculate_with_data(&build, &data, &opts).expect("calc");
    assert_eq!(
        out.life, 130.0,
        "node's +30 life takes effect via the node attribution path"
    );
}

/// Build a Normal node with coordinates (defaults to a +5 to maximum Life mod; overridable).
fn normal_node_at(
    skill: u32,
    x: f64,
    y: f64,
    stats: Vec<String>,
) -> pobr_data::catalog::PassiveNodeDef {
    pobr_data::catalog::PassiveNodeDef {
        native_stats: None,
        apply_to_armour: false,
        skill,
        id: format!("n{skill}"),
        name: None,
        kind: pobr_data::catalog::PassiveNodeKind::Normal,
        stats,
        group: None,
        orbit: None,
        orbit_index: None,
        x: Some(x),
        y: Some(y),
        connections: vec![],
        ascendancy_id: None,
        unlock_constraint: None,
        variants: vec![],
        variant_effects: vec![],
        icon: None,
    }
}

/// Dedicated unit test for the attribute-small-passive predicate.
#[test]
fn is_attribute_node_matches_any_attribute_choice() {
    let attr = normal_node_at(1, 0.0, 0.0, vec!["+5 to any Attribute".into()]);
    let attrs = normal_node_at(2, 0.0, 0.0, vec!["+5 to any Attributes".into()]);
    let life = normal_node_at(3, 0.0, 0.0, vec!["+5 to maximum Life".into()]);
    assert!(super::is_attribute_node(&attr));
    assert!(super::is_attribute_node(&attrs));
    assert!(!super::is_attribute_node(&life));
}

/// **Dedicated regression: radius-jewel attribute miscounting** (a named
/// roadmap acceptance item).
///
/// The Small count for `Small Passive Skills in Radius also grant <mod>` must
/// exclude attribute small passives (vendor ModParser.lua:6855-6857
/// `node.type=="Normal" and not node.isAttribute`). With 1 normal life small
/// passive + 1 attribute-choice small passive in radius, the grant count
/// should be 1 (not 2).
#[test]
fn radius_small_grant_excludes_attribute_nodes() {
    let socket = 100u32;
    // All three nodes sit near the socket (distance << any radius tier).
    let mut passive_nodes = HashMap::new();
    // The socket node itself (Normal; excluded from the geometry calc by definition).
    passive_nodes.insert(socket, normal_node_at(socket, 0.0, 0.0, vec![]));
    // A normal life small passive (should count toward Small).
    passive_nodes.insert(
        101,
        normal_node_at(101, 50.0, 0.0, vec!["+5 to maximum Life".into()]),
    );
    // An attribute-choice small passive (must be excluded).
    passive_nodes.insert(
        102,
        normal_node_at(102, 0.0, 50.0, vec!["+5 to any Attribute".into()]),
    );

    let data = BuildData {
        passive_nodes,
        parser_rules: Some(test_parser_rules()),
        ..data_with_monster_scaling()
    };

    let jewel = RadiusJewel {
        socket_node: socket,
        radius_label: Some("Large".into()),
        grant_lines: vec!["Small Passive Skills in Radius also grant +10 to maximum Mana".into()],
        notable_effect_inc: 0,
        small_effect_inc: 0,
        tree_texts: vec![],
        timeless_choices: Default::default(),
        rarity: pobr_data::item::ItemRarity::Rare,
        corrupted: false,
        socket: crate::build::JewelSocket::Tree,
    };
    let build = Build::new()
        .with_tree(PassiveTreeSpec {
            allocated_nodes: vec![NodeId(socket), NodeId(101), NodeId(102)],
            ..Default::default()
        })
        .with_radius_jewels(vec![jewel]);

    let memo = SelectionMemo::new(&data);
    let mods = memo.scoped_to(&build).radius_jewel_grants();
    // Only the non-attribute Small node receives the parsed mana grant.
    let count = mods
        .iter()
        .filter(|m| m.name.as_str() == "MaximumMana" && m.value.as_number() == Some(10.0))
        .count();
    assert_eq!(
        count, 1,
        "attribute-choice nodes should not count toward the Small grant tally, got {mods:?}"
    );
}

/// A Notable an item allocates ("Allocates <Notable>") shows as allocated on
/// the passive tree, so a jewel's "Notable Passive Skills in Radius" include
/// it. A Notable in the radius that nothing allocates stays out.
#[test]
fn radius_notable_grant_includes_notables_allocated_by_items() {
    let socket = 200u32;
    let notable = |skill: u32, name: &str, x: f64| pobr_data::catalog::PassiveNodeDef {
        name: Some(name.into()),
        kind: pobr_data::catalog::PassiveNodeKind::Notable,
        ..normal_node_at(skill, x, 0.0, vec!["+5 to maximum Life".into()])
    };
    // The fixture supplies the rule that reads "Allocates <Notable>"; the
    // nodes all sit near the socket (distance << any radius tier).
    let mut data = crate::synthetic_build_data();
    data.passive_nodes = HashMap::from([
        (socket, normal_node_at(socket, 0.0, 0.0, vec![])),
        (201, notable(201, "Item Allocated Test Notable", 50.0)),
        (202, notable(202, "Unallocated Test Notable", -50.0)),
    ]);

    let grant = "Notable Passive Skills in Radius also grant +10 to maximum Mana";
    let jewel = RadiusJewel {
        socket_node: socket,
        radius_label: Some("Large".into()),
        grant_lines: vec![grant.into()],
        notable_effect_inc: 0,
        small_effect_inc: 0,
        tree_texts: vec![],
        timeless_choices: Default::default(),
        rarity: pobr_data::item::ItemRarity::Rare,
        corrupted: false,
        socket: crate::build::JewelSocket::Tree,
    };
    let amulet = Item {
        base: ItemBaseId::from("Solar Amulet"),
        rarity: ItemRarity::Rare,
        quality: 0,
        corrupted: false,
        implicit_texts: vec![],
        modifier_texts: vec![],
        enchant_texts: vec!["Allocates Item Allocated Test Notable".into()],
        rolled_defence: RolledDefence::default(),
        socketed: Vec::new(),
        parsed_stats: vec![],
        mod_line_meta: Vec::new(),
    };
    // Only the jewel socket is allocated with a passive point.
    let build = Build::new()
        .set_item(EquipmentSlot::Amulet, amulet)
        .with_tree(PassiveTreeSpec {
            allocated_nodes: vec![NodeId(socket)],
            ..Default::default()
        })
        .with_radius_jewels(vec![jewel]);

    let memo = SelectionMemo::new(&data);
    let mods = memo.scoped_to(&build).radius_jewel_grants();
    let count = mods
        .iter()
        .filter(|m| m.name.as_str() == "MaximumMana" && m.value.as_number() == Some(10.0))
        .count();
    assert_eq!(
        count, 1,
        "only the Notable the amulet allocates should receive the grant, got {mods:?}"
    );
}

#[test]
fn unknown_passive_node_is_skipped() {
    // Allocating a node absent from the node table → skipped, no error, life stays at base.
    let data = data_with_monster_scaling();
    let build = Build::new().with_tree(PassiveTreeSpec {
        allocated_nodes: vec![NodeId(99999)],
        ..Default::default()
    });
    let opts = DataOrchestratorOptions {
        base_input: MinimalInput {
            base_life: 100.0,
            ..MinimalInput::default()
        },
        inject_character_base: false,
        ..Default::default()
    };
    let out = calculate_with_data(&build, &data, &opts).expect("calc");
    assert_eq!(out.life, 100.0);
}

#[test]
fn gems_classified_and_do_not_error() {
    // An enabled socket group (one active + one support); classification doesn't error, and these gems carry no mods → life is unchanged.
    let mut skill_gems = HashMap::new();
    skill_gems.insert(
        "ActiveGem".to_string(),
        pobr_data::catalog::SkillGemDef {
            id: "ActiveGem".into(),
            gem_type: Some(0),
            gem_colour: Some(1),
            min_level_req: 1,
            str_pct: 0,
            dex_pct: 0,
            int_pct: 0,
            is_support: false,
            gem_effect_id: None,
            granted_effect_id: None,
            additional_granted_effect_ids: Vec::new(),
            gem_tags: Vec::new(),
            level_requirements: Vec::new(),
        },
    );
    skill_gems.insert(
        "SupportGem".to_string(),
        pobr_data::catalog::SkillGemDef {
            id: "SupportGem".into(),
            gem_type: Some(1),
            gem_colour: Some(1),
            min_level_req: 1,
            str_pct: 0,
            dex_pct: 0,
            int_pct: 0,
            is_support: true,
            gem_effect_id: None,
            granted_effect_id: None,
            additional_granted_effect_ids: Vec::new(),
            gem_tags: Vec::new(),
            level_requirements: Vec::new(),
        },
    );
    let data = BuildData {
        skill_gems,
        ..data_with_monster_scaling()
    };
    let build = Build::new().add_socket_group(
        SocketGroup::new()
            .with_gem("ActiveGem")
            .with_gem("SupportGem"),
    );
    let opts = DataOrchestratorOptions {
        base_input: MinimalInput {
            base_life: 100.0,
            ..MinimalInput::default()
        },
        inject_character_base: false,
        ..Default::default()
    };
    let out = calculate_with_data(&build, &data, &opts).expect("calc");
    assert_eq!(out.life, 100.0);
}

#[test]
fn mode_effective_changes_hit_chance_vs_panel() {
    // (Semantics update) Non-attacks always hit: a build with no main skill (so
    // non-attack) skips the accuracy/evasion check, and both hit_chance readings
    // are 1 (vendor CalcOffence.lua:2611-2612
    // `if not isAttack then output.AccuracyHitChance = 100`).
    let data = data_with_monster_scaling();
    let build = Build::new();
    let base = MinimalInput {
        base_accuracy: 1000.0,
        base_hit_min: 100.0,
        base_hit_max: 100.0,
        base_action_rate: 1.0,
        ..MinimalInput::default()
    };

    for mode_effective in [false, true] {
        let out = calculate_with_data(
            &build,
            &data,
            &DataOrchestratorOptions {
                base_input: base,
                inject_character_base: false,
                mode_effective,
                enemy_level: 80,
                enemy_tier: EnemyTier::Pinnacle,
                ..Default::default()
            },
        )
        .expect("calc");
        assert_eq!(
            out.hit_chance, 1.0,
            "non-attacks always hit (vendor :2611): mode_effective={mode_effective}"
        );
    }

    // Attack context (CalcConfig::attack() sets SkillTypes::ATTACK): enemy
    // evasion enters the accuracy formula → hit_chance < 1 (PoE2 formula
    // acc*1.25/(acc+eva*0.3), CalcDefence.lua:32-38).
    let mut session =
        CalculationSession::new(base).with_config(CalcConfig::attack().with_mode_effective(true));
    session.set_constants(data.constants.clone());
    session.setup_enemy(80, EnemyTier::Pinnacle);
    let out = session.perform_minimal().expect("perform");
    assert!(
        out.hit_chance < 1.0,
        "attacks should run the accuracy/evasion check: hit_chance={}",
        out.hit_chance
    );
}

/// (Regression pin) main-skill type drives the accuracy check: a Spell main
/// skill always hits (hit_chance=1, vendor CalcOffence.lua:2611-2612), an
/// Attack main skill does the accuracy/evasion check (<1). Pins the fix for
/// "orchestration failed to fill cfg.skill_types → spells got pulled into the accuracy formula".
#[test]
fn spell_main_skill_skips_accuracy_check_attack_does_not() {
    let data = crate::synthetic_build_data();
    let base = MinimalInput {
        base_accuracy: 1000.0,
        base_hit_min: 100.0,
        base_hit_max: 100.0,
        base_action_rate: 1.0,
        ..MinimalInput::default()
    };
    let run = |skill: &str| {
        let build = Build::new()
            .add_socket_group(SocketGroup::new().with_gem_skill(skill, 10))
            .with_main_socket_group(1);
        calculate_with_data(
            &build,
            &data,
            &DataOrchestratorOptions {
                base_input: base,
                inject_character_base: false,
                mode_effective: true,
                enemy_level: 80,
                enemy_tier: EnemyTier::Pinnacle,
                ..Default::default()
            },
        )
        .expect("calc")
    };
    // MoonBolt: a synthetic projectile spell; PebbleStrike: a synthetic melee attack.
    assert_eq!(
        run("MoonBolt").hit_chance,
        1.0,
        "spells always hit (vendor :2611)"
    );
    assert!(
        run("PebbleStrike").hit_chance < 1.0,
        "attacks should run the accuracy/evasion check"
    );
}

/// Attribute-derived stats consume the **final** attribute value (PoB2
/// CalcPerform.lua:381-388 `round(calcLib.val(modDB, stat))` + :424-431 Life
/// from Str×2): `N% increased Strength` must scale the full BASE — including
/// the class starting value — before it feeds into derivation.
#[test]
fn attribute_increased_modifiers_scale_derived_life() {
    let data = crate::synthetic_build_data();
    let character = CharacterIdentity {
        level: 1,
        class_name: "Moonkeeper".into(),
        ascendancy_name: String::new(),
    };
    let run = |texts: Vec<String>| {
        let build = Build::new().with_character(character.clone());
        calculate_with_data(
            &build,
            &data,
            &DataOrchestratorOptions {
                extra_modifier_texts: texts,
                ..Default::default()
            },
        )
        .expect("calc")
    };

    let base = run(vec!["+100 to Strength".into()]);
    let inc = run(vec![
        "+100 to Strength".into(),
        "50% increased Strength".into(),
    ]);

    let cls_str = f64::from(
        data.class_attributes("Moonkeeper")
            .expect("warrior attrs")
            .strength,
    );
    // Δlife = life_per_strength × (round((cls+100)×1.5) − (cls+100)).
    let expected = 2.0 * (((cls_str + 100.0) * 1.5).round() - (cls_str + 100.0));
    assert_eq!(inc.life - base.life, expected);
}

#[test]
fn setup_enemy_session_method_is_exposed() {
    // setup_enemy is exposed via the session and usable standalone (minimal smoke test for the attribution path).
    let mut session = CalculationSession::new(MinimalInput {
        base_accuracy: 1000.0,
        base_hit_min: 50.0,
        base_hit_max: 50.0,
        base_action_rate: 1.0,
        ..MinimalInput::default()
    })
    .with_config(CalcConfig::attack().with_mode_effective(true));
    session.set_constants(data_with_monster_scaling().constants);
    session.setup_enemy(80, EnemyTier::Pinnacle);
    let out = session.perform_minimal().expect("perform");
    assert!(out.hit_chance <= 1.0);
}

#[test]
fn resistance_penalty_follows_campaign_progress() {
    // resistancePenalty wiring (19-G5): unconfigured → PoB2 defaults to Endgame
    // (-60); explicit Act1 → 0 penalty, all three elemental resistances 60 points
    // higher (chaos has no penalty, so it's unaffected either way).
    let data = crate::synthetic_build_data();
    let character = CharacterIdentity {
        level: 90,
        class_name: "Moonkeeper".into(),
        ascendancy_name: String::new(),
    };
    let opts = DataOrchestratorOptions::default();

    let build = Build::new().with_character(character.clone());
    let endgame = calculate_with_data(&build, &data, &opts).expect("endgame calc");

    let mut act1_build = Build::new().with_character(character);
    act1_build.config.campaign_progress = Some(CampaignProgress::Act1);
    let act1 = calculate_with_data(&act1_build, &data, &opts).expect("act1 calc");

    assert_eq!(act1.fire_resistance - endgame.fire_resistance, 60.0);
    assert_eq!(act1.cold_resistance - endgame.cold_resistance, 60.0);
    assert_eq!(
        act1.lightning_resistance - endgame.lightning_resistance,
        60.0
    );
}

#[test]
fn xml_enemy_tier_overrides_orchestrator_option() {
    // enemyIsBoss wiring (19-G3): an explicit None tier in the build XML config
    // should override the caller-supplied Pinnacle — a normal monster's
    // dps_mult (1/4.4) is far below Pinnacle's (8/4.4), so the EHP pipeline's
    // total incoming hit damage should be lower. (A build with no main skill is
    // non-attack and always hits, so hit_chance no longer distinguishes
    // tiers; physical damage reduction hits the same DR cap at both tiers, so
    // incoming enemy damage is used as the observation point instead.)
    let data = data_with_monster_scaling();
    let base = MinimalInput {
        base_accuracy: 1000.0,
        base_hit_min: 100.0,
        base_hit_max: 100.0,
        base_action_rate: 1.0,
        ..MinimalInput::default()
    };
    let opts = DataOrchestratorOptions {
        base_input: base,
        inject_character_base: false,
        mode_effective: true,
        enemy_level: 80,
        enemy_tier: EnemyTier::Pinnacle,
        ..Default::default()
    };

    // XML omits enemyIsBoss → falls back to the option's Pinnacle.
    let pinnacle_build = Build::new();
    let pinnacle = calculate_with_data(&pinnacle_build, &data, &opts).expect("pinnacle calc");

    // XML explicitly sets enemyIsBoss=None → overrides the option's tier.
    let mut none_build = Build::new();
    none_build.config.enemy_tier = Some(EnemyTier::None);
    let none = calculate_with_data(&none_build, &data, &opts).expect("none-tier calc");

    assert!(
        pinnacle.total_enemy_damage_in > none.total_enemy_damage_in,
        "Pinnacle-tier enemy damage (dps_mult 8/4.4) should exceed normal-tier (1/4.4): none={} pinnacle={}",
        none.total_enemy_damage_in,
        pinnacle.total_enemy_damage_in,
    );
}

/// A synthetic stat set (shared across tests): a single level row of `synth_stat_+%`.
fn synth_stat_set(set_id: &str, vendor_idx: Option<u32>) -> pobr_data::catalog::StatSetDef {
    pobr_data::catalog::StatSetDef {
        set_id: set_id.into(),
        label: None,
        vendor_set_index: vendor_idx,
        base_effectiveness: 0.0,
        user_level_scaling: None,
        constant_stats: Vec::new(),
        skill_attack_speed_more: None,
        dot_flags: Default::default(),
        explode_corpse: false,
        implicit_stats: Vec::new(),
        levels: vec![pobr_data::catalog::SkillStatSetLevel {
            gem_level: 1,
            damage_multiplier: 1.0,
            stats: vec![pobr_data::catalog::SkillDamageStat {
                stat: "synth_stat_+%".into(),
                value: 25.0,
            }],
            per_effectiveness: Vec::new(),
        }],
    }
}

#[test]
fn selected_set_key_threads_per_set_override() {
    use pobr_rules::rules::stat_map_engine::StatMapCatalog;
    let mut data = BuildData::empty();
    // A synthetic multi-set effect: primary set at vendor index 1, an additional set at index 2 (same stat).
    data.skill_stat_sets.insert(
        "SynthEff".to_string(),
        pobr_data::catalog::SkillStatSetDef {
            effect_id: "SynthEff".into(),
            sets: vec![
                synth_stat_set("SynthMain", Some(1)),
                synth_stat_set("SynthAlt", Some(2)),
            ],
        },
    );
    // Synthetic catalog: global → Damage INC; per-set "2" override → ColdDamage INC.
    let catalog: StatMapCatalog = StatMapCatalog::new(
        serde_json::from_str(
            r#"{
                  "global": { "synth_stat_+%": { "mods": [
                      { "kind": "mod", "name": "Damage", "mod_type": "INC" } ] } },
                  "per_stat_set": { "SynthEff": { "2": { "synth_stat_+%": { "mods": [
                      { "kind": "mod", "name": "ColdDamage", "mod_type": "INC" } ] } } } }
                }"#,
        )
        .expect("synthetic statmap is valid"),
    );
    data.stat_map_catalog = Some(std::sync::Arc::new(catalog));
    let skill = ResolvedSkillLevel {
        base_damage: vec![pobr_data::catalog::SkillDamageStat {
            stat: "synth_stat_+%".into(),
            value: 25.0,
        }],
        damage_multiplier: 1.0,
        ..Default::default()
    };
    // statSetIndex=2 → the per-set override hits (ColdDamage).
    let set_key = data.selected_set_key("SynthEff", Some(2));
    assert_eq!(set_key.as_deref(), Some("2"));
    let mods = skill_base_modifiers(
        &mut test_context(&data),
        &skill,
        "SynthEff",
        set_key.as_deref(),
        0,
        Vec::new(),
        0.0,
    );
    let mapped: Vec<&str> = mods
        .iter()
        .filter(|m| m.mod_type == ModType::Inc)
        .map(|m| m.name.as_str())
        .collect();
    assert_eq!(mapped, vec!["ColdDamage"], "set 2 override should hit");
    // Default (primary set, key "1", no override) → falls back to global (Damage).
    let set_key = data.selected_set_key("SynthEff", None);
    assert_eq!(set_key.as_deref(), Some("1"));
    let mods = skill_base_modifiers(
        &mut test_context(&data),
        &skill,
        "SynthEff",
        set_key.as_deref(),
        0,
        Vec::new(),
        0.0,
    );
    let mapped: Vec<&str> = mods
        .iter()
        .filter(|m| m.mod_type == ModType::Inc)
        .map(|m| m.name.as_str())
        .collect();
    assert_eq!(mapped, vec!["Damage"], "default should fall back to global");
}

/// Quiver-bonus effect (vendor `EffectOfBonusesFromQuiver`, ModParser.lua:4866;
/// consumed per CalcSetup.lua:1366-1373's Weapon 2 quiver special case): a
/// tree node's "N% increased bonuses gained from Equipped Quiver" → Weapon2
/// slot scale; not collected when the off-hand isn't a quiver.
#[test]
fn slot_bonus_effect_scales_covers_equipped_quiver() {
    use pobr_data::passive_tree::{NodeId, PassiveTreeSpec};
    let quiver_node = pobr_data::catalog::PassiveNodeDef {
        native_stats: None,
        apply_to_armour: false,
        skill: 30341,
        id: "bow_quiver_effect".into(),
        name: Some("Master Fletching".into()),
        kind: pobr_data::catalog::PassiveNodeKind::Notable,
        stats: vec!["20% increased bonuses gained from Equipped [Quiver]".into()],
        group: None,
        orbit: None,
        orbit_index: None,
        x: None,
        y: None,
        connections: vec![],
        ascendancy_id: None,
        unlock_constraint: None,
        variants: vec![],
        variant_effects: vec![],
        icon: None,
    };
    let mut passive_nodes = HashMap::new();
    passive_nodes.insert(30341u32, quiver_node);
    let mut base_items = HashMap::new();
    base_items.insert(
        "Visceral Quiver".to_string(),
        weapon_base_item("Visceral Quiver", "Quiver"),
    );
    let data = BuildData {
        passive_nodes,
        base_items,
        ..data_with_monster_scaling()
    };
    let quiver = Item {
        base: ItemBaseId::from("Visceral Quiver"),
        rarity: ItemRarity::Rare,
        quality: 0,
        corrupted: false,
        implicit_texts: vec![],
        modifier_texts: vec!["53% increased Damage with Bow Skills".into()],
        enchant_texts: vec![],
        rolled_defence: RolledDefence::default(),
        socketed: Vec::new(),
        parsed_stats: vec![],
        mod_line_meta: Vec::new(),
    };
    let tree = PassiveTreeSpec {
        allocated_nodes: vec![NodeId(30341)],
        ..Default::default()
    };
    let with_quiver = Build::new()
        .with_tree(tree.clone())
        .set_item(EquipmentSlot::Weapon2, quiver);
    let memo = SelectionMemo::new(&data);
    let scales = memo.scoped_to(&with_quiver).slot_bonus_scales();
    assert_eq!(
        scales,
        vec![(EquipmentSlot::Weapon2, 0.2)],
        "a quiver in the off-hand → Weapon2 slot scales by 0.20"
    );

    let without_quiver = Build::new().with_tree(tree);
    assert!(
        SelectionMemo::new(&data)
            .scoped_to(&without_quiver)
            .slot_bonus_scales()
            .is_empty(),
        "not collected when the off-hand isn't a quiver (vendor type == \"Quiver\" gate)"
    );
}

/// combat_conditions checked branch-by-branch against vendor
/// CalcPerform.lua:242-266: attack/spell are mutually exclusive,
/// Movement/Minion/Channel stack, Duration suppresses minion, and exemptions clear everything.
#[test]
fn combat_conditions_follow_vendor_branches() {
    let types = |ts: &[&str]| ts.iter().map(|t| t.to_string()).collect::<Vec<_>>();
    // attack takes priority over spell (vendor elseif).
    assert_eq!(
        combat_conditions(&types(&["Attack"]), ModFlags::ATTACK),
        vec!["AttackedRecently"]
    );
    assert_eq!(
        combat_conditions(&types(&["Spell"]), ModFlags::SPELL),
        vec!["CastSpellRecently"]
    );
    assert_eq!(
        combat_conditions(
            &types(&["Attack", "Spell"]),
            ModFlags::ATTACK | ModFlags::SPELL
        ),
        vec!["AttackedRecently"],
        "attack elseif spell (:249-253 are mutually exclusive)"
    );
    // Movement / Channel stack on top of attack/spell.
    assert_eq!(
        combat_conditions(&types(&["Attack", "Movement"]), ModFlags::ATTACK),
        vec!["AttackedRecently", "UsedMovementSkillRecently"]
    );
    assert_eq!(
        combat_conditions(&types(&["Spell", "Channel"]), ModFlags::SPELL),
        vec!["CastSpellRecently", "Channelling"]
    );
    // A skill that shapeshifts its user puts the character in the form it names
    // (Bear, Wolf, or Wyvern); non-shapeshift skills like marks keep the form off.
    assert_eq!(
        combat_conditions(&types(&["Attack", "Shapeshift", "Bear"]), ModFlags::ATTACK),
        vec!["AttackedRecently", "Shapeshifted", "BearForm"]
    );
    assert_eq!(
        combat_conditions(&types(&["Attack", "Shapeshift", "Wolf"]), ModFlags::ATTACK),
        vec!["AttackedRecently", "Shapeshifted", "WolfForm"]
    );
    assert_eq!(
        combat_conditions(
            &types(&["Attack", "Shapeshift", "Wyvern"]),
            ModFlags::ATTACK
        ),
        vec!["AttackedRecently", "Shapeshifted", "WyvernForm"]
    );
    assert_eq!(
        combat_conditions(&types(&["Mark", "Wolf"]), ModFlags::NONE),
        Vec::<&str>::new()
    );
    // minion and not duration (:257-259).
    assert_eq!(
        combat_conditions(&types(&["Spell", "Minion"]), ModFlags::SPELL),
        vec!["CastSpellRecently", "UsedMinionSkillRecently"]
    );
    assert_eq!(
        combat_conditions(&types(&["Spell", "Minion", "Duration"]), ModFlags::SPELL),
        vec!["CastSpellRecently"],
        "Duration suppresses UsedMinionSkillRecently"
    );
    // Exemptions (:248): triggered / mine clear the whole set.
    for exempt in ["Triggered", "InbuiltTrigger", "RemoteMined"] {
        assert!(
            combat_conditions(&types(&["Attack", exempt]), ModFlags::ATTACK).is_empty(),
            "{exempt} should be exempt from combat conditions"
        );
    }
    // A skill that hits: the character has hit an enemy recently, also when
    // the skill is triggered, but not with its mines.
    let hit = ModFlags::ATTACK | ModFlags::HIT;
    assert_eq!(
        combat_conditions(&types(&["Attack"]), hit),
        vec!["HitRecently", "AttackedRecently"]
    );
    let spell_hit = ModFlags::SPELL | ModFlags::HIT;
    assert_eq!(
        combat_conditions(&types(&["Spell", "Triggered"]), spell_hit),
        vec!["HitRecently", "HitSpellRecently"]
    );
    assert!(combat_conditions(&types(&["Spell", "RemoteMined"]), spell_hit).is_empty());
    // A totem uses the skill: the character neither attacks nor casts, and
    // has summoned the totem.
    for totem in ["SummonsTotem", "UsedByTotem"] {
        assert_eq!(
            combat_conditions(&types(&["Spell", totem]), spell_hit),
            vec!["HaveTotem", "SummonedTotemRecently"]
        );
    }
}

/// Composite effects occupy explicit ordinals; selecting a utility shell must not
/// silently switch the calculation to its damaging secondary effect.
#[test]
fn meta_gem_expands_additional_granted_effect_as_main_skill() {
    // This test module has no shared effect constructor, so build one inline.
    let mk_effect = |id: &str, skill_types: &[&str]| pobr_data::catalog::GrantedEffectDef {
        id: id.into(),
        is_support: false,
        active_skill: Some(id.to_string()),
        displayed_name: None,
        cast_time: Some(1000),
        require_skill_types: vec![],
        add_skill_types: vec![],
        exclude_skill_types: vec![],
        cannot_be_supported: false,
        support_gems_only: false,
        stat_set: None,
        additional_stat_set_ids: vec![],
        cost_types: vec![],
        minion_list: vec![],
        add_minion_list: vec![],
        minion_uses: vec![],
        minion_has_item_set: false,
        ignore_minion_types: false,
        weapon_restrictions: vec![],
        support_weapon_restrictions: vec![],
        skill_types: skill_types.iter().map(|s| s.to_string()).collect(),
    };
    let mut granted_effects = HashMap::new();
    // Host effect: a summon skill (neither attack nor spell), not a damage-skill candidate on its own.
    granted_effects.insert(
        "SummonShellPlayer".to_string(),
        mk_effect("SummonShellPlayer", &["Totem"]),
    );
    // Additional effect: the actual damage spell.
    granted_effects.insert(
        "ShellQuakePlayer".to_string(),
        mk_effect("ShellQuakePlayer", &["Spell", "Damage"]),
    );
    let mut gem_effects = HashMap::new();
    gem_effects.insert(
        "SummonShellPlayer".to_string(),
        pobr_data::catalog::GemEffectDef {
            gem_id: "Metadata/Items/Gems/SkillGemShell".into(),
            variant_id: "Shell".into(),
            granted_effect_id: "SummonShellPlayer".into(),
            additional_granted_effect_ids: vec!["ShellQuakePlayer".into()],
            granted_effect_display_order: Vec::new(),
            additional_stat_set_ids: vec![],
        },
    );
    let data = BuildData {
        granted_effects,
        gem_effects,
        ..data_with_monster_scaling()
    };
    let group = SocketGroup::new()
        .with_gem_skill("SummonShellPlayer", 12)
        .with_main_active_skill(2);
    let picked = pick_group_main_skill(&data, &group);
    assert_eq!(
        picked,
        Some(("ShellQuakePlayer", 12, None)),
        "an additional granted effect should be expanded into the main skill (level follows the host gem)"
    );

    // Missing foreign key makes ordinal 2 invalid, never clamped to the shell.
    let data_no_link = BuildData {
        granted_effects: data.granted_effects.clone(),
        ..data_with_monster_scaling()
    };
    assert_eq!(pick_group_main_skill(&data_no_link, &group), None);
    let shell = group.clone().with_main_active_skill(1);
    assert_eq!(
        pick_group_main_skill(&data, &shell),
        Some(("SummonShellPlayer", 12, None)),
    );
    assert_eq!(
        pick_group_main_skill(&data, &group.with_main_active_skill(0)),
        None
    );
}

/// A non-triggered main skill (an ordinary spell) → the orchestrator injects no
/// trigger mods → the trigger panel stays at its placeholder 0 (backward compatible).
#[test]
fn non_trigger_skill_leaves_trigger_panel_zero() {
    let data = crate::synthetic_build_data();
    // MoonBolt: an ordinary projectile spell, not Triggered/InbuiltTrigger.
    let build = Build::new()
        .with_character(CharacterIdentity {
            level: 80,
            class_name: "Sorceress".into(),
            ascendancy_name: String::new(),
        })
        .add_socket_group(SocketGroup::new().with_gem_skill("MoonBolt", 20))
        .with_main_socket_group(1);

    let opts = DataOrchestratorOptions::default();
    let out = calculate_with_data(&build, &data, &opts).expect("non-trigger calc");

    assert_eq!(
        out.trigger_rate_cap, 0.0,
        "a non-triggered skill's trigger_rate_cap should stay 0"
    );
    assert_eq!(
        out.skill_trigger_rate, 0.0,
        "a non-triggered skill's skill_trigger_rate should stay 0"
    );
}

/// `trigger_modifiers` unit test: a built-in trigger + a cooldown → injects
/// TriggeredSkillCooldown + TriggerCooldownBase; a non-triggered skill → empty (backward-compat gating).
#[test]
fn trigger_modifiers_gates_on_triggered_skill_type() {
    let mut granted_effects = HashMap::new();
    // A built-in triggered skill (has a cooldown).
    granted_effects.insert(
        "TrigSkill".to_string(),
        pobr_data::catalog::GrantedEffectDef {
            id: "TrigSkill".into(),
            is_support: false,
            active_skill: Some("TrigSkill".into()),
            displayed_name: None,
            cast_time: Some(1000),
            require_skill_types: vec![],
            add_skill_types: vec![],
            exclude_skill_types: vec![],
            cannot_be_supported: false,
            support_gems_only: false,
            stat_set: None,
            additional_stat_set_ids: vec![],
            cost_types: vec![],
            minion_list: vec![],
            add_minion_list: vec![],
            minion_uses: vec![],
            minion_has_item_set: false,
            ignore_minion_types: false,
            weapon_restrictions: vec![],
            support_weapon_restrictions: vec![],
            skill_types: vec!["Spell".into(), "Triggered".into(), "InbuiltTrigger".into()],
        },
    );
    // An ordinary (non-triggered) skill.
    granted_effects.insert(
        "NormalSkill".to_string(),
        pobr_data::catalog::GrantedEffectDef {
            id: "NormalSkill".into(),
            is_support: false,
            active_skill: Some("NormalSkill".into()),
            displayed_name: None,
            cast_time: Some(1000),
            require_skill_types: vec![],
            add_skill_types: vec![],
            exclude_skill_types: vec![],
            cannot_be_supported: false,
            support_gems_only: false,
            stat_set: None,
            additional_stat_set_ids: vec![],
            cost_types: vec![],
            minion_list: vec![],
            add_minion_list: vec![],
            minion_uses: vec![],
            minion_has_item_set: false,
            ignore_minion_types: false,
            weapon_restrictions: vec![],
            support_weapon_restrictions: vec![],
            skill_types: vec!["Spell".into()],
        },
    );
    let data = BuildData {
        granted_effects,
        ..data_with_monster_scaling()
    };
    let build = Build::new();
    let group = SocketGroup::new();

    // A triggered skill + a cooldown → injects both cooldown BASEs.
    let triggered = ResolvedSkillLevel {
        cooldown_s: Some(0.5),
        ..ResolvedSkillLevel::default()
    };
    let opts = DataOrchestratorOptions::default();
    let mods = trigger_modifiers(
        &mut test_context(&data),
        SelectionMemo::new(&data).scoped_to(&build),
        &opts,
        &build.config,
        &triggered,
        &group,
        "TrigSkill",
    );
    let names: Vec<&str> = mods.iter().map(|m| m.name.as_str()).collect();
    assert!(names.contains(&"TriggeredSkillCooldown"));
    assert!(names.contains(&"TriggerCooldownBase"));

    // A non-triggered skill → empty (no trigger mods injected).
    let normal = ResolvedSkillLevel {
        cooldown_s: Some(0.5),
        ..ResolvedSkillLevel::default()
    };
    let mods_none = trigger_modifiers(
        &mut test_context(&data),
        SelectionMemo::new(&data).scoped_to(&build),
        &opts,
        &build.config,
        &normal,
        &group,
        "NormalSkill",
    );
    assert!(
        mods_none.is_empty(),
        "a non-triggered skill should not inject trigger mods"
    );
}

// The calculation of the skill that fills a meta gem with Energy

/// requires_condition gating: a Hidden Blade-style entry requires Phasing —
/// recognition hits but injection is skipped when the condition isn't met
/// (vendor's disable semantics, panel stays at 0), and it doesn't fall into the built-in path.
#[test]
fn trigger_config_requires_condition_gates_injection() {
    let mut data = data_with_monster_scaling();
    data.granted_effects.insert(
        "UnseenStrikePlayer".to_string(),
        pobr_data::catalog::GrantedEffectDef {
            id: "UnseenStrikePlayer".into(),
            is_support: false,
            active_skill: Some("UnseenStrikePlayer".into()),
            displayed_name: None,
            cast_time: Some(1000),
            require_skill_types: vec![],
            add_skill_types: vec![],
            exclude_skill_types: vec![],
            cannot_be_supported: false,
            support_gems_only: false,
            stat_set: None,
            additional_stat_set_ids: vec![],
            cost_types: vec![],
            minion_list: vec![],
            add_minion_list: vec![],
            minion_uses: vec![],
            minion_has_item_set: false,
            ignore_minion_types: false,
            weapon_restrictions: vec![],
            support_weapon_restrictions: vec![],
            skill_types: vec!["Attack".into()],
        },
    );
    data.trigger_configs.insert(
        "UnseenStrikePlayer".to_string(),
        pobr_data::catalog::TriggerConfigDef {
            key: pobr_data::catalog::TriggerKeyDef {
                kind: "unique_item".into(),
                name: "the hidden blade".into(),
            },
            trigger_name: None,
            trigger_on_use: false,
            use_cast_rate: false,
            source_skill_cond: None,
            triggered_skill_cond: None,
            source_skill_name: None,
            requires_main_skill_name: None,
            trigger_chance_stat: None,
            source_rate_stat: None,
            cooldown_override_s: None,
            trigger_rate_cap_override: Some(2.0),
            global_trigger: true,
            source_is_self: true,
            source_rate_is_final: false,
            ignores_tick_rate: false,
            assuming_every_hit_kills: false,
            ignore_source_rate: false,
            trigger_on_crit: false,
            requires_condition: Some("Phasing".into()),
            match_effect_ids: vec!["UnseenStrikePlayer".into()],
            handler_id: None,
            note: None,
            vendor_ref: "Modules/CalcTriggers.lua:907-921".into(),
            verified: false,
        },
    );
    let group = SocketGroup::new().with_gem_skill("UnseenStrikePlayer", 10);
    let resolved = ResolvedSkillLevel::default();
    let opts = DataOrchestratorOptions::default();

    // Condition unmet (build config has no Phasing) → recognition hits but injection is empty.
    let build = Build::new();
    let mods = trigger_modifiers(
        &mut test_context(&data),
        SelectionMemo::new(&data).scoped_to(&build),
        &opts,
        &build.config,
        &resolved,
        &group,
        "UnseenStrikePlayer",
    );
    assert!(
        mods.is_empty(),
        "should not inject when Phasing isn't set (vendor disable)"
    );

    // Condition met → injects the cap override + the global marker.
    let mut build_phasing = Build::new();
    build_phasing
        .config
        .conditions
        .insert("Phasing".to_string(), true);
    let mods = trigger_modifiers(
        &mut test_context(&data),
        SelectionMemo::new(&data).scoped_to(&build_phasing),
        &opts,
        &build_phasing.config,
        &resolved,
        &group,
        "UnseenStrikePlayer",
    );
    let names: Vec<&str> = mods.iter().map(|m| m.name.as_str()).collect();
    assert!(names.contains(&"TriggerRateCapOverride"));
    assert!(names.contains(&"TriggerSourceGlobal"));
}

// Unarmed base / weapon-type table-lookup switchover (migration-invariant regression)

/// After switching the unarmed base to the injected table, values still
/// match the old hardcoded match arm-for-arm (`data_with_monster_scaling()` takes the
/// Default fallback, = the JSON values value-for-value; covers all 9 classes + the unknown-class fallback).
#[test]
fn unarmed_contribution_matches_legacy_hardcoded_values() {
    let data = data_with_monster_scaling();
    let legacy: &[(&str, f64)] = &[
        ("Warrior", 8.0),
        ("Scion", 6.0),
        ("Mercenary", 6.0),
        ("Druid", 6.0),
        ("Witch", 5.0),
        ("Ranger", 5.0),
        ("Sorceress", 5.0),
        ("Huntress", 5.0),
        ("Monk", 5.0),
        // Unknown class: the old match's else branch (generic fallback).
        ("NoSuchClass", 5.0),
    ];
    for &(class, phys_max) in legacy {
        let build = Build::new().with_character(CharacterIdentity {
            level: 1,
            class_name: class.into(),
            ascendancy_name: String::new(),
        });
        let c = unarmed_contribution(&data, &build.character.class_name);
        assert_eq!(c.phys_min, 2.0, "{class} phys_min");
        assert_eq!(c.phys_max, phys_max, "{class} phys_max");
        assert_eq!(c.attack_rate, 1.65, "{class} attack_rate");
        // Stored 0.05 fraction converts to 5 percentage points in the calc view.
        assert_eq!(c.crit_chance, 5.0, "{class} crit_chance");
    }
}

/// A weapon base item for tests (only item_class matters for hold/melee classification).
fn weapon_base_item(name: &str, item_class: &str) -> pobr_data::catalog::BaseItemDef {
    pobr_data::catalog::BaseItemDef {
        req_str: 0,
        req_dex: 0,
        req_int: 0,
        id: format!("Test/{name}"),
        name: name.to_string(),
        item_class: item_class.to_string(),
        drop_level: 1,
        width: 1,
        height: 1,
        tags: vec![],
        implicits: vec![],
        mod_domain: 1,
        weapon: None,
        armour: None,
        spirit: None,
        charm_buff: Vec::new(),
        utility: None,
    }
}

/// Weapon type and grip conditions match vendor weaponTypeInfo, including
/// non-martial entries and an unmapped caster Staff.
#[test]
fn weapon_type_conditions_match_vendor_type_info() {
    let mut data = data_with_monster_scaling();
    let cases: &[(&str, &[&str])] = &[
        // GGG `Warstaff` (quarterstaff) → table key `Staff` (label=Quarterstaff).
        (
            "Warstaff",
            &[
                "UsingQuarterstaff",
                "UsingStaff",
                "UsingMartialWeapon",
                "UsingMeleeWeapon",
                "UsingTwoHandedMelee",
            ],
        ),
        (
            "One Hand Mace",
            &[
                "UsingMace",
                "UsingMartialWeapon",
                "UsingMeleeWeapon",
                "UsingOneHandedMelee",
            ],
        ),
        (
            "Two Hand Mace",
            &[
                "UsingMace",
                "UsingMartialWeapon",
                "UsingMeleeWeapon",
                "UsingTwoHandedMelee",
            ],
        ),
        ("Bow", &["UsingBow", "UsingMartialWeapon"]),
        ("Crossbow", &["UsingCrossbow", "UsingMartialWeapon"]),
        (
            "Spear",
            &[
                "UsingSpear",
                "UsingMartialWeapon",
                "UsingMeleeWeapon",
                "UsingOneHandedMelee",
            ],
        ),
        (
            "Dagger",
            &[
                "UsingDagger",
                "UsingMartialWeapon",
                "UsingMeleeWeapon",
                "UsingOneHandedMelee",
            ],
        ),
        (
            "Claw",
            &[
                "UsingClaw",
                "UsingMartialWeapon",
                "UsingMeleeWeapon",
                "UsingOneHandedMelee",
            ],
        ),
        (
            "Flail",
            &[
                "UsingFlail",
                "UsingMartialWeapon",
                "UsingMeleeWeapon",
                "UsingOneHandedMelee",
            ],
        ),
        (
            "One Hand Sword",
            &[
                "UsingSword",
                "UsingMartialWeapon",
                "UsingMeleeWeapon",
                "UsingOneHandedMelee",
            ],
        ),
        (
            "Two Hand Sword",
            &[
                "UsingSword",
                "UsingMartialWeapon",
                "UsingMeleeWeapon",
                "UsingTwoHandedMelee",
            ],
        ),
        (
            "Two Hand Axe",
            &[
                "UsingAxe",
                "UsingMartialWeapon",
                "UsingMeleeWeapon",
                "UsingTwoHandedMelee",
            ],
        ),
        (
            "Talisman",
            &[
                "UsingTalisman",
                "UsingMartialWeapon",
                "UsingMeleeWeapon",
                "UsingTwoHandedMelee",
            ],
        ),
        (
            "FishingRod",
            &["UsingFishing", "UsingMeleeWeapon", "UsingTwoHandedMelee"],
        ),
        // GGG caster `Staff` has no matching vendor weapon type entry.
        ("Staff", &[]),
        ("Wand", &["UsingWand"]),
        ("Sceptre", &[]),
    ];
    for &(cls, expected) in cases {
        let base_name = format!("Test {cls}");
        data.base_items
            .insert(base_name.clone(), weapon_base_item(&base_name, cls));
        let build = Build::new().set_item(
            EquipmentSlot::Weapon1,
            Item {
                base: ItemBaseId::from(base_name.as_str()),
                rarity: ItemRarity::Normal,
                quality: 0,
                corrupted: false,
                implicit_texts: vec![],
                modifier_texts: vec![],
                enchant_texts: vec![],
                rolled_defence: RolledDefence::default(),
                socketed: Vec::new(),
                parsed_stats: vec![],
                mod_line_meta: Vec::new(),
            },
        );
        let vars = weapon_type_conditions(&build, &data);
        assert_eq!(&vars[..], expected, "item_class = {cls}");
    }
}

/// cfg weapon-slot flags: derived per vendor getWeaponFlags (same source and
/// gating as the Using* conditions).
#[test]
fn weapon_cfg_flags_dual_write_channel() {
    let mut data = data_with_monster_scaling();
    let base_name = "Test One Hand Mace".to_string();
    data.base_items.insert(
        base_name.clone(),
        weapon_base_item(&base_name, "One Hand Mace"),
    );
    let build = Build::new().set_item(
        EquipmentSlot::Weapon1,
        Item {
            base: ItemBaseId::from(base_name.as_str()),
            rarity: ItemRarity::Normal,
            quality: 0,
            corrupted: false,
            implicit_texts: vec![],
            modifier_texts: vec![],
            enchant_texts: vec![],
            rolled_defence: RolledDefence::default(),
            socketed: Vec::new(),
            parsed_stats: vec![],
            mod_line_meta: Vec::new(),
        },
    );
    let bits = weapon_cfg_flags(&build, &data);
    let unarmed = weapon_cfg_flags(&Build::new(), &data);
    assert_eq!(
        bits,
        ModFlags::MACE | ModFlags::WEAPON | ModFlags::WEAPON_1H | ModFlags::WEAPON_MELEE,
        "one-handed mace → vendor getWeaponFlags bitset"
    );
    assert_eq!(
        unarmed,
        ModFlags::UNARMED,
        "empty main hand → only the Unarmed bit"
    );
}
