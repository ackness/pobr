use super::DataOrchestratorOptions;
use super::StatMapMode;
use super::collect::granted_passive_defs;
use super::context::CalculationContext;
use super::skill::buffs::{
    buff_skill_specs, herald_skill_names, self_buff_offensive_modifiers, support_buff_specs,
};
use super::skill::mods::{main_skill_modifiers, unselected_set_global_modifiers};
use super::skill::resolve::{GemPropertyBonus, GemPropertyKind};
use super::skill::triggers::{trigger_modifiers, trigger_source_stats};
use super::*;
use super::{calculate_with_data, calculate_with_data_report, calculate_with_data_session};
use crate::build::{Build, CharacterIdentity, SocketGroup};
use crate::build_data::{BuildData, ResolvedSkillLevel};
use pobr_calc::Modifier;
use pobr_calc::calc::BuffKind;
use pobr_calc::calc::MinimalInput;
use pobr_data::item::{EquipmentSlot, Item, ItemBaseId, ItemRarity, RolledDefence};
use pobr_data::modifier::ModType;
use pobr_data::monster::EnemyTier;
use pobr_data::passive_tree::{NodeId, PassiveTreeSpec};
use pobr_data::source::SourceKind;
use pobr_gamedata::{GameData, repo_data_root};
use pobr_rules::rules::stat_map_engine::StatMapCatalog;
use pobr_rules::session::CalculationSession;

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

fn test_context(data: &BuildData) -> CalculationContext {
    CalculationContext::new(data, &DataOrchestratorOptions::default())
}

pub fn selected_tree_controls_gem_properties_and_equipment_effects() {
    let mut data = repo_data();
    let mut build = Build::new().with_tree(PassiveTreeSpec {
        allocated_nodes: vec![NodeId(11641)],
        ..Default::default()
    });
    let current = Build {
        tree_version: None,
        ..build.clone()
    };
    assert!(
        !SelectionMemo::new(&data)
            .scoped_to(&current)
            .gem_property_bonuses()
            .iter()
            .any(|b| b.kind == GemPropertyKind::Quality)
    );

    // A current notable can affect equipment, gem properties and anointments together.
    let mut notable = data.passive_nodes[&11641].clone();
    notable.skill = 900_001;
    notable.name = Some("Current Test Notable".into());
    notable.stats = vec![
        "+1 Ring Slot".into(),
        "+2 to Level of all Skills".into(),
        "50% increased bonuses gained from Equipped Rings".into(),
    ];
    data.passive_nodes.insert(notable.skill, notable);
    build.tree.allocated_nodes = vec![NodeId(900_001)];
    assert!(diagnose_tree_version(&build, &data).is_clean());
    assert!(skill::resolve::additional_ring_slot_allocated(
        &build, &data
    ));
    assert!(
        SelectionMemo::new(&data)
            .scoped_to(&build)
            .gem_property_bonuses()
            .iter()
            .any(|b| b.kind == GemPropertyKind::Level && b.value == 2)
    );
    assert!(
        SelectionMemo::new(&data)
            .scoped_to(&build)
            .slot_bonus_scales()
            .contains(&(EquipmentSlot::Ring1, 0.5))
    );

    let mut amulet = life_item("0");
    amulet.enchant_texts = vec!["Allocates Current Test Notable".into()];
    let granted = Build::new().set_item(EquipmentSlot::Amulet, amulet);
    assert_eq!(
        granted_passive_defs(&granted, &data)
            .iter()
            .map(|n| n.skill)
            .collect::<Vec<_>>(),
        vec![900_001]
    );
}

/// Anointed notables feed into the GemProperty scan (vendor: a granted node's
/// modList joins the global modDB just like an allocated node,
/// CalcSetup.lua:1322-1331 + applyGemMods): an amulet enchant "Allocates
/// Paragon" → the anoint-pool node 20686 (from the imported tree data) whose
/// `+5% to Quality of all Skills` should produce a Quality +5 catch-all mod.
pub fn granted_anoint_notable_feeds_gem_property_scan() {
    let data = repo_data();
    let amulet = Item {
        base: ItemBaseId::from("Solar Amulet"),
        rarity: ItemRarity::Rare,
        quality: 0,
        corrupted: false,
        implicit_texts: vec![],
        modifier_texts: vec![],
        enchant_texts: vec!["Allocates Paragon".into()],
        rolled_defence: RolledDefence::default(),
        socketed: Vec::new(),
        parsed_stats: vec![],
        mod_line_meta: Vec::new(),
    };
    let build = Build::new().set_item(EquipmentSlot::Amulet, amulet);

    // Name resolution: Paragon = anoint-pool node 20686 (not on the main tree, reachable only via a grant).
    let defs = granted_passive_defs(&build, &data);
    assert_eq!(
        defs.iter().map(|d| d.skill).collect::<Vec<_>>(),
        vec![20686],
        "Allocates Paragon should resolve to anoint-pool node 20686"
    );

    // GemProperty scan: +5% Quality (bare "all Skills", no attribute requirement).
    let memo = SelectionMemo::new(&data);
    let bonuses = memo.scoped_to(&build).gem_property_bonuses();
    assert!(
        bonuses.contains(&GemPropertyBonus {
            value: 5,
            kind: GemPropertyKind::Quality,
            category: String::new(),
            corrupted_only: false,
            attr_req: None,
        }),
        "granting Paragon should produce a catch-all Quality +5 mod, got {bonuses:?}"
    );

    // Idempotency: allocating the same node on the tree must not double-count it.
    let allocated = Build::new()
        .set_item(EquipmentSlot::Amulet, {
            let mut a = build.items[&EquipmentSlot::Amulet].clone();
            a.enchant_texts = vec!["Allocates Paragon".into()];
            a
        })
        .with_tree(PassiveTreeSpec {
            allocated_nodes: vec![NodeId(20686)],
            ..Default::default()
        });
    let quality_count = SelectionMemo::new(&data)
        .scoped_to(&allocated)
        .gem_property_bonuses()
        .iter()
        .filter(|b| b.kind == GemPropertyKind::Quality && b.value == 5)
        .count();
    assert_eq!(
        quality_count, 1,
        "allocated + granted should only count once"
    );

    // Duplicate names are deterministic even when tree definitions share a
    // display name. Case differences and repeated grants must not add copies.
    let mut data = data;
    let mut same_name = data.passive_nodes[&20686].clone();
    same_name.skill = 1;
    data.passive_nodes.insert(1, same_name.clone());
    same_name.skill = 0;
    same_name.kind = pobr_data::catalog::PassiveNodeKind::Normal;
    data.passive_nodes.insert(0, same_name);
    // The tree was edited after the lookups above used it.
    data.reset_derived_indexes();
    let mut build = build;
    build
        .items
        .get_mut(&EquipmentSlot::Amulet)
        .unwrap()
        .enchant_texts = vec![
        "Allocates PARAGON".into(),
        "Allocates Paragon".into(),
        "Allocates Unknown Notable".into(),
    ];
    assert_eq!(
        granted_passive_defs(&build, &data)
            .iter()
            .map(|node| node.skill)
            .collect::<Vec<_>>(),
        vec![1]
    );
}

fn repo_data() -> BuildData {
    let data = GameData::new(repo_data_root().join(pobr_gamedata::data_version()));
    BuildData::load(&data).expect("load repo build data")
}

pub fn boss_rarity_damage_requires_effective_mode_in_full_build() {
    let data = repo_data();
    let build = Build::new()
        .add_socket_group(SocketGroup::new().with_gem_skill("SparkPlayer", 10))
        .with_main_socket_group(1);
    for mode_effective in [false, true] {
        for tier in [
            EnemyTier::None,
            EnemyTier::Boss,
            EnemyTier::Pinnacle,
            EnemyTier::Uber,
        ] {
            // Exercise both the option fallback and the explicit build override.
            for explicit_tier in [false, true] {
                let mut build = build.clone();
                if explicit_tier {
                    build.config.enemy_tier = Some(tier);
                }
                let mut options = DataOrchestratorOptions {
                    mode_effective,
                    enemy_tier: if explicit_tier {
                        if tier.is_boss() {
                            EnemyTier::None
                        } else {
                            EnemyTier::Pinnacle
                        }
                    } else {
                        tier
                    },
                    ..Default::default()
                };
                let baseline = calculate_with_data(&build, &data, &options).unwrap();
                options.extra_modifier_texts = vec!["50% increased Damage".into()];
                let unconditional = calculate_with_data(&build, &data, &options).unwrap();
                assert!(unconditional.dps > baseline.dps && baseline.dps > 0.0);
                for condition in ["Rare or Unique", "Unique"] {
                    options.extra_modifier_texts =
                        vec![format!("50% increased Damage against {condition} Enemies")];
                    let actual = calculate_with_data(&build, &data, &options).unwrap();
                    let expected = if mode_effective && tier.is_boss() {
                        unconditional.dps
                    } else {
                        baseline.dps
                    };
                    assert!(
                        (actual.dps - expected).abs() < 1e-9,
                        "{condition}: effective={mode_effective}, tier={tier:?}, explicit={explicit_tier}: DPS {} != {expected}",
                        actual.dps
                    );
                }
            }
        }
    }
}

pub fn mark_gem_injects_offensive_gain_as_buff() {
    // Data-driven: an enabled Freezing Mark (grants the player a 30%
    // gain-as-cold buff on freeze hits) should produce one DamageGainAsCold
    // BASE=30 modifier; a build without the Mark produces none. Never
    // hardcoded against the gem's name.
    let data = repo_data();
    // Precondition: Freezing Mark is not an aura (it's a Mark/Buff, no Aura tag), and its stat-set contains the target buff stat.
    assert!(
        !data.is_aura("FreezingMarkPlayer"),
        "Freezing Mark is not an aura (it's a Mark/Buff)"
    );

    let build = Build::new()
        .with_character(CharacterIdentity {
            level: 90,
            class_name: "Ranger".into(),
            ascendancy_name: String::new(),
        })
        .add_socket_group(SocketGroup::new().with_gem_skill("FreezingMarkPlayer", 20));

    let mods = self_buff_offensive_modifiers(&build, &data);
    let cold: f64 = mods
        .iter()
        .filter(|m| m.name.as_str() == "DamageGainAsCold")
        .filter_map(|m| m.value.as_number())
        .sum();
    assert_eq!(
        cold, 30.0,
        "Freezing Mark should give 30% gain-as-cold, got {cold}"
    );

    // A build without a Mark produces no offensive self-buff.
    let bare = Build::new().with_character(CharacterIdentity {
        level: 90,
        class_name: "Ranger".into(),
        ascendancy_name: String::new(),
    });
    assert!(
        self_buff_offensive_modifiers(&bare, &data).is_empty(),
        "a build without a Mark should not produce a gain-as buff"
    );
}

// Inspect quality-bearing totals through the complete selected-skill path.
fn main_skill_quality_modifiers(
    context: &mut CalculationContext,
    group: &SocketGroup,
    data: &BuildData,
    skill_id: &str,
    use_alt_quality: bool,
) -> Vec<Modifier> {
    let selected = super::skill::resolve::selected_group_effect(data, group).unwrap();
    let skill = data
        .resolve_skill_level_with_set(skill_id, selected.gem_level, selected.stat_set_index)
        .unwrap();
    main_skill_modifiers(
        context,
        &skill,
        group,
        data,
        skill_id,
        selected.stat_set_index,
        super::skill::mods::SkillModifierOptions {
            use_alt_quality,
            ..Default::default()
        },
    )
    .into_iter()
    .filter(|modifier| {
        modifier
            .origin
            .as_ref()
            .is_some_and(|origin| origin.source_id.kind == SourceKind::GemQuality)
    })
    .collect()
}

/// T1.7: the main skill's quality tier is injected via the stat-map, with
/// trunc truncation + `SourceKind::GemQuality` attribution (id prefix
/// `gem.<effect id>.q<Q>`). Uses a synthetic quality entry (damage_+% is
/// mappable), so it doesn't depend on whether any real gem's quality stat is already mapped.
pub fn main_skill_quality_modifiers_truncate_and_attribute_gem_quality() {
    use pobr_data::catalog::QualityStat;
    let mut data = repo_data();
    data.gem_quality_stats.insert(
        "FireballPlayer".into(),
        vec![QualityStat {
            stat: "damage_+%".into(),
            per_quality_rate: 0.55,
            alt: false,
        }],
    );
    // q19: trunc(0.55 × 19) = trunc(10.45) = 10 (math.modf semantics, not round).
    let group = SocketGroup::new().with_gem_skill_quality("FireballPlayer", 20, 19);
    let mods = main_skill_quality_modifiers(
        &mut test_context(&data),
        &group,
        &data,
        "FireballPlayer",
        false,
    );
    assert_eq!(mods.len(), 1, "damage_+% should map to a single Damage INC");
    let m = &mods[0];
    assert_eq!(m.name.as_str(), "Damage");
    assert_eq!(m.mod_type, ModType::Inc);
    assert_eq!(m.value.as_number(), Some(10.0), "trunc(0.55×19)=10");
    let origin = m.origin.as_ref().expect("has attribution");
    assert_eq!(origin.source_id.kind, SourceKind::GemQuality);
    assert!(
        origin.source_id.id.starts_with("gem.FireballPlayer.q19"),
        "attribution id prefix gem.<id>.q<Q>, got {}",
        origin.source_id.id
    );

    // Quality 0: no quality modifier produced.
    let group0 = SocketGroup::new().with_gem_skill("FireballPlayer", 20);
    assert!(
        main_skill_quality_modifiers(
            &mut test_context(&data),
            &group0,
            &data,
            "FireballPlayer",
            false
        )
        .is_empty()
    );
}

pub fn additional_effect_preserves_selected_gem_quality_and_level_provenance() {
    use pobr_data::catalog::QualityStat;
    let mut data = repo_data();
    data.gem_quality_stats.insert(
        "DoomBlastPlayer".into(),
        vec![QualityStat {
            stat: "damage_+%".into(),
            per_quality_rate: 0.55,
            alt: false,
        }],
    );
    let group = SocketGroup::new()
        .with_gem_skill_quality("ViciousHexSupportPlayer", 1, 3)
        .with_gem_skill_quality("ViciousHexSupportPlayer", 2, 19)
        .with_main_active_skill(2);
    let mods = main_skill_quality_modifiers(
        &mut test_context(&data),
        &group,
        &data,
        "DoomBlastPlayer",
        false,
    );
    assert_eq!(mods.len(), 1);
    assert_eq!(mods[0].value.as_number(), Some(10.0));
    let mut build = Build::new()
        .add_socket_group(group)
        .with_main_socket_group(1);
    let baseline =
        super::skill::resolve::resolve_main_skill(SelectionMemo::new(&data).scoped_to(&build))
            .unwrap()
            .0;
    let mut item = life_item("0");
    item.modifier_texts = vec!["+2 to Level of all Spell Skills".into()];
    build.items.insert(EquipmentSlot::Ring1, item);
    let boosted =
        super::skill::resolve::resolve_main_skill(SelectionMemo::new(&data).scoped_to(&build))
            .unwrap()
            .0;
    // The selected spell is granted by a support gem: spell-gem levels do not
    // change that originating support's level.
    assert_eq!(boosted, baseline);
}

/// A support gem has no levels. The active effect it grants runs at the
/// level of the skill the support is applied to, bonuses included; it used to
/// run at the support's own level 1, which put a level-1 skill on an endgame
/// character.
pub fn support_granted_effect_takes_the_level_of_the_supported_skill() {
    let data = repo_data();
    // Doedre's Undoing grants Dark Consequences (`ChaosFrogExplosionPlayer`).
    let group = SocketGroup::new()
        .with_gem_skill("ElementalWeaknessPlayer", 17)
        .with_gem_skill("SupportDoedresUndoingPlayer", 1)
        .with_main_active_skill(2);
    let mut build = Build::new()
        .add_socket_group(group)
        .with_main_socket_group(1);
    let at = |level| {
        pobr_rules::skill_env::resolve_skill_level(&data, "ChaosFrogExplosionPlayer", level, None)
            .expect("level row")
    };
    assert_ne!(at(1), at(17), "the effect scales with level");

    let summary = super::skill::resolve::main_skill_summary(
        super::SelectionMemo::new(&data).scoped_to(&build),
    )
    .unwrap();
    assert_eq!(summary.skill_id, "ChaosFrogExplosionPlayer");
    assert_eq!(summary.gem_id, "ElementalWeaknessPlayer");
    assert_eq!((summary.gem_level, summary.bonus_levels), (17, 0));
    let resolved =
        super::skill::resolve::resolve_main_skill(SelectionMemo::new(&data).scoped_to(&build))
            .unwrap()
            .0;
    assert_eq!(resolved, at(17));

    // A level the supported skill gains is a level the granted effect gains.
    let mut item = life_item("0");
    item.modifier_texts = vec!["+2 to Level of all Spell Skills".into()];
    build.items.insert(EquipmentSlot::Ring1, item);
    let summary = super::skill::resolve::main_skill_summary(
        super::SelectionMemo::new(&data).scoped_to(&build),
    )
    .unwrap();
    assert_eq!((summary.gem_level, summary.bonus_levels), (17, 2));
    let boosted =
        super::skill::resolve::resolve_main_skill(SelectionMemo::new(&data).scoped_to(&build))
            .unwrap()
            .0;
    assert_eq!(boosted, at(19));
}

pub fn builder_additional_effect_keeps_primary_gem_level_bonus_provenance() {
    let mut data = repo_data();
    // Make level selection observable even when real Doom Blast level rows have
    // identical timing. Keep the real support-to-active-effect relationship.
    for row in data
        .granted_effect_levels
        .get_mut("DoomBlastPlayer")
        .unwrap()
    {
        row.attack_time_ms = Some(row.level * 100);
    }
    let mut gem_build = Build::new()
        .add_socket_group(SocketGroup::new().with_gem_skill("ViciousHexSupportPlayer", 2))
        .with_main_socket_group(1);
    let mut item = life_item("0");
    item.modifier_texts = vec!["+2 to Level of all Spell Skills".into()];
    gem_build.items.insert(EquipmentSlot::Ring1, item);
    let mut builder_build = gem_build.clone();
    builder_build.socket_groups[0] =
        SocketGroup::new().with_active_skill("ViciousHexSupportPlayer", 2);
    let gem_memo = SelectionMemo::new(&data);
    let builder_memo = SelectionMemo::new(&data);
    let gem_skill =
        super::skill::resolve::resolve_main_skill(gem_memo.scoped_to(&gem_build)).unwrap();
    let builder_skill =
        super::skill::resolve::resolve_main_skill(builder_memo.scoped_to(&builder_build)).unwrap();
    assert_eq!(gem_skill.2, "DoomBlastPlayer");
    assert_eq!(builder_skill.2, "DoomBlastPlayer");
    assert_eq!(gem_skill.0.use_time_s, Some(0.2));
    assert_eq!(builder_skill.0, gem_skill.0);
    let options = DataOrchestratorOptions::default();
    let gem_report = calculate_skill_metrics(&gem_build, &data, &options).unwrap();
    let builder_report = calculate_skill_metrics(&builder_build, &data, &options).unwrap();
    assert_eq!(gem_report.skills.len(), 1);
    assert_eq!(builder_report.skills.len(), 1);
    assert!(gem_report.skills[0].output.is_some());
    assert_eq!(builder_report.skills[0].output, gem_report.skills[0].output);
}

/// The per-set override key of the selected statSet threads through to the
/// engine's set_key — with statSetIndex=2, the same stat routes to set "2"'s
/// override entry (a synthetic catalog); by default it routes to set "1"/global.
/// Global-only merge for the main skill's unselected statSet — the full path
/// is reachable with real data (FlameWall as the multi-set carrier). Flame
/// Wall's projectile buff uses its explicit config-gated buff path; neither
/// its wall damage nor lingering ignite enters through this generic merge.
pub fn unselected_set_global_merge_does_not_inject_flame_wall_payloads() {
    let data = repo_data();
    // Precondition: FlameWall really is multi-set (vendor export has ≥2), and its unselected-set snapshot is non-empty.
    let unsel = data.unselected_set_stats("FlameWallPlayer", 20, 0, None);
    assert!(
        !unsel.is_empty(),
        "FlameWallPlayer should have an unselected set (set 2 = projectile buff form)"
    );
    let group = SocketGroup::new().with_gem_skill("FlameWallPlayer", 20);
    let mods = unselected_set_global_modifiers(
        &mut test_context(&data),
        &group,
        &data,
        "FlameWallPlayer",
        None,
        false,
    );
    assert!(
        mods.is_empty(),
        "Flame Wall must use its scoped buff path, got generic mods {mods:?}"
    );
    // Builder path (no gem_skills): no statSet context → empty.
    let empty_group = SocketGroup::new();
    assert!(
        unselected_set_global_modifiers(
            &mut test_context(&data),
            &empty_group,
            &data,
            "FlameWallPlayer",
            None,
            false,
        )
        .is_empty()
    );
}

pub fn unselected_global_additional_quality_reaches_mapper_and_deduplicates() {
    use pobr_data::catalog::{QualityStat, QualityStatSetScopes};
    let mut data = repo_data().clone();
    data.gem_quality_stats.insert(
        "GasArrowPlayer".into(),
        vec![QualityStat {
            stat: "synthetic_quality_global".into(),
            per_quality_rate: 1.0,
            alt: true,
        }],
    );
    data.stat_map_catalog = Some(std::sync::Arc::new(StatMapCatalog::new(
        serde_json::from_str(
            r#"{
        "global": { "synthetic_quality_global": { "mods": [{
            "kind": "mod", "name": "Damage", "mod_type": "INC",
            "tags": [{ "type": "GlobalEffect", "effectType": "Buff" }]
        }] } }
    }"#,
        )
        .unwrap(),
    )));
    for selected_also in [false, true] {
        data.gem_quality_metadata.unapplied_stat_set_scopes.insert(
            "GasArrowPlayer".into(),
            QualityStatSetScopes {
                main: Some(vec![]),
                alt: Some(if selected_also { vec![0, 2] } else { vec![2] }),
            },
        );
        for quality in [0, 20] {
            let group = SocketGroup::new().with_gem_skill_quality("GasArrowPlayer", 20, quality);
            for alt in [false, true] {
                let mut context = test_context(&data);
                context.mode = StatMapMode::Compare;
                let mods = unselected_set_global_modifiers(
                    &mut context,
                    &group,
                    &data,
                    "GasArrowPlayer",
                    None,
                    alt,
                );
                assert!(
                    mods.is_empty(),
                    "GlobalEffect translation remains unsupported"
                );
                let observations: Vec<_> = context
                    .compare_records
                    .iter()
                    .filter(|row| row.stat == "synthetic_quality_global")
                    .collect();
                let expected = usize::from(quality > 0 && alt && !selected_also);
                assert_eq!(observations.len(), expected);
                if expected == 1 {
                    assert_eq!(observations[0].classification, "unsupported");
                    assert!(observations[0].label.ends_with("set3.unselected-global"));
                    assert!(observations[0].detail.contains("GlobalEffect"));
                }
            }
        }
    }
}

pub fn aura_gem_injects_defensive_buff() {
    // Data-driven: an enabled Discipline (ES aura) + Purity of Fire (fire
    // resist aura) should each raise EnergyShield / FireResist respectively; a
    // build without auras (no stats) is unaffected. Never hardcoded against gem names.
    let data = repo_data();
    // Precondition check: both are actually auras (skill_types contains Aura), and their per-level stats are non-empty (data is present).
    assert!(
        data.is_aura("DisciplinePlayer"),
        "Discipline should be recognized as an aura"
    );
    assert!(
        data.is_aura("PurityOfFirePlayer"),
        "Purity of Fire should be recognized as an aura"
    );

    let base_build = Build::new().with_character(CharacterIdentity {
        level: 90,
        class_name: "Witch".into(),
        ascendancy_name: String::new(),
    });
    let aura_build = base_build.clone().add_socket_group(
        SocketGroup::new()
            .with_gem_skill("DisciplinePlayer", 20)
            .with_gem_skill("PurityOfFirePlayer", 20),
    );

    let opts = DataOrchestratorOptions {
        inject_character_base: true,
        ..Default::default()
    };
    let base = calculate_with_data(&base_build, &data, &opts).expect("base calc");
    let aura = calculate_with_data(&aura_build, &data, &opts).expect("aura calc");

    assert!(
        aura.energy_shield > base.energy_shield,
        "Discipline should raise ES: base={} aura={}",
        base.energy_shield,
        aura.energy_shield,
    );
    assert!(
        aura.fire_resistance > base.fire_resistance,
        "Purity of Fire should raise fire resistance: base={} aura={}",
        base.fire_resistance,
        aura.fire_resistance,
    );
    // A non-fire-resist aura shouldn't leak into cold/lightning resist (Purity of Fire only grants fire resist).
    assert_eq!(aura.cold_resistance, base.cold_resistance);
    assert_eq!(aura.lightning_resistance, base.lightning_resistance);
}

pub fn all_elemental_aura_modifiers_retain_expansion_scope() {
    use pobr_calc::model::modifier::ModExpansion;

    let mut data = repo_data();
    // Current game auras grant individual resistances. Exercise the existing
    // all-elemental mapping with the same aura assembly and source attribution.
    for level in &mut data
        .skill_stat_sets
        .get_mut("PurityOfFirePlayer")
        .unwrap()
        .sets[0]
        .levels
    {
        for stat in &mut level.stats {
            if stat.stat == "base_skill_buff_fire_damage_resistance_%_to_apply" {
                stat.stat = "base_skill_buff_all_elements_resistance_%_to_apply".into();
            }
        }
    }
    let build =
        Build::new().add_socket_group(SocketGroup::new().with_gem_skill("PurityOfFirePlayer", 20));
    let specs = buff_skill_specs(
        &mut test_context(&data),
        SelectionMemo::new(&data).scoped_to(&build),
    );
    let aura = specs
        .iter()
        .find(|spec| spec.kind == BuffKind::Aura)
        .unwrap();
    assert_eq!(aura.mods.len(), 3);
    for (modifier, name) in
        aura.mods
            .iter()
            .zip(["FireResistance", "ColdResistance", "LightningResistance"])
    {
        assert_eq!(modifier.name.as_str(), name);
        assert_eq!(
            modifier.expanded_from,
            Some(ModExpansion::AllElementalResistance)
        );
        assert_eq!(
            modifier.origin.as_ref().unwrap().source_id.kind,
            SourceKind::SkillGem
        );
    }
}

// BuffSpec extraction (aura/curse classification + double-count guard)

/// Aura/curse skill → BuffSpec classification: an `Aura` token → Aura kind
/// (mods = defensive buffs at the same level as aura_buff_modifiers);
/// `Mark`/`AppliesCurse` token → Curse kind (is_mark follows the Mark token);
/// slot/socket_index pass through as-is. Precision II support in a Persistent
/// Buff host group → BuffSpec(kind=Buff, Accuracy INC 50,
/// sup_dex.lua:4216-4250 constantStats); an incompatible host
/// (require_skill_types=Persistent+Buff+AND four-way check rejects it, e.g.
/// Fireball) → not injected.
pub fn support_buff_specs_maps_precision_accuracy_inc() {
    let data = repo_data();
    let host = |skill: &str| {
        Build::new().add_socket_group(
            SocketGroup::new()
                .with_gem_skill(skill, 20)
                .with_gem_skill("SupportPrecisionPlayerTwo", 1),
        )
    };

    let specs = support_buff_specs(
        &mut test_context(&data),
        super::SelectionMemo::new(&data).scoped_to(&host("HeraldOfAshPlayer")),
    );
    assert_eq!(
        specs.len(),
        1,
        "Persistent Buff host: injects one support buff"
    );
    let spec = &specs[0];
    assert_eq!(spec.kind, BuffKind::Buff);
    assert_eq!(spec.skill_id, "SupportPrecisionPlayerTwo");
    assert_eq!(spec.mods.len(), 1);
    let m = &spec.mods[0];
    assert_eq!(m.name.as_str(), "Accuracy");
    assert_eq!(m.mod_type, ModType::Inc);
    assert_eq!(m.value.as_number(), Some(50.0));

    assert!(
        support_buff_specs(
            &mut test_context(&data),
            super::SelectionMemo::new(&data).scoped_to(&host("FireballPlayer"))
        )
        .is_empty(),
        "non-Persistent-Buff host: require check rejects it, nothing injected"
    );
}

/// Fire Exposure's ignite trigger makes its supported skill eligible for a
/// configured Fire Exposure. Compare/debug retains Potent Exposure's full mapping.
pub fn exposure_support_modifiers_detects_support_granted_inflict() {
    let data = repo_data();
    let aux = SocketGroup::new()
        .with_gem_skill("ElementalStormPlayer", 20)
        .with_gem_skill("SupportFireExposurePlayer", 1)
        .with_gem_skill("SupportPotentExposurePlayer", 1);
    let build = Build::new().add_socket_group(aux);
    let mut context = test_context(&data);
    let sources =
        pobr_rules::skill_env::skill_exposures(&mut context.stat_map_ctx(), &build, &data, None);
    assert!(
        sources
            .iter()
            .any(|source| source.inflicts == [true, false, false])
    );
    let mods: Vec<_> = sources
        .into_iter()
        .flat_map(|source| source.modifiers)
        .collect();
    let names: Vec<&str> = mods.iter().map(|m| m.name.as_str()).collect();
    for el in ["Fire", "Cold", "Lightning"] {
        let name = format!("{el}ExposureEffect");
        let m = mods
            .iter()
            .find(|m| m.name.as_str() == name)
            .unwrap_or_else(|| panic!("{name} should be retained for its source (got {names:?})"));
        assert_eq!(m.mod_type, ModType::Inc);
        assert_eq!(m.value.as_number(), Some(30.0), "Potent Exposure lv1 = 30");
    }
    // A group with no exposure ability (pure casting) gets no injection.
    let plain = Build::new().add_socket_group(
        SocketGroup::new()
            .with_gem_skill("SparkPlayer", 20)
            .with_gem_skill("SupportPotentExposurePlayer", 1),
    );
    assert!(
        pobr_rules::skill_env::skill_exposures(&mut context.stat_map_ctx(), &plain, &data, None)
            .is_empty(),
        "host with no exposure source: the Potent effect mod has no Exposure application"
    );
}

/// A compatible support's granted quality (Dialla's Desire's
/// `supported_active_skill_gem_quality_%` 5, vendor SkillStatMap.lua:3097) is added
/// to the active skill it supports, not to the support itself.
pub fn support_granted_quality_applies_to_supported_active_skill() {
    let data = repo_data();
    let build = Build::new().add_socket_group(
        SocketGroup::new()
            .with_gem_skill("TrinityPlayer", 19)
            .with_gem_skill("SupportDiallasDesirePlayer", 1),
    );

    let adjusted = super::skill::resolve::apply_gem_quality_bonuses(
        &build,
        &data,
        true,
        &super::affinity::AffinityStacksOverride::Equipped,
    )
    .expect("the support grants quality");
    let quality: Vec<u32> = adjusted.socket_groups[0]
        .gem_skills
        .iter()
        .map(|gem| gem.quality)
        .collect();
    assert_eq!(quality, [5, 0]);

    let alone =
        Build::new().add_socket_group(SocketGroup::new().with_gem_skill("TrinityPlayer", 19));
    assert!(
        super::skill::resolve::apply_gem_quality_bonuses(
            &alone,
            &data,
            true,
            &super::affinity::AffinityStacksOverride::Equipped,
        )
        .is_none()
    );
}

/// The main skill's quality segment also carries alt quality stats on a Gemling
/// build (vendor CalcTools.lua:169-174): Flash Grenade's
/// `active_skill_base_all_damage_%_to_gain_as_lightning` 0.5 per quality.
pub fn main_skill_quality_includes_alt_quality_stats() {
    let data = repo_data();
    let group = SocketGroup::new().with_gem_skill_quality("FlashGrenadePlayer", 19, 20);
    let gain = |use_alt_quality: bool| -> Vec<f64> {
        main_skill_quality_modifiers(
            &mut test_context(&data),
            &group,
            &data,
            "FlashGrenadePlayer",
            use_alt_quality,
        )
        .iter()
        .filter(|m| m.name.as_str().ends_with("DamageGainAsLightning"))
        .filter_map(|m| m.value.as_number())
        .collect()
    };
    assert!(gain(false).is_empty());
    assert_eq!(gain(true), [10.0]);
}

/// On a Gemling build ("Gem Quality grants Socketed Skills an additional effect",
/// vendor CalcTools.lua:169-174) a buff skill's alt quality stats apply too:
/// Trinity's 1 per quality `PhysicalDamageConvertToRandom`.
pub fn buff_skill_specs_apply_alt_quality_stats() {
    let data = repo_data();
    let mut group = SocketGroup::new().with_gem_skill("TrinityPlayer", 19);
    group.gem_skills[0].quality = 20;
    let build = Build::new().add_socket_group(group);
    let memo = SelectionMemo::new(&data);
    let bonuses = memo.scoped_to(&build).gem_property_bonuses();
    let convert = |use_alt_quality: bool| -> f64 {
        let mut context = test_context(&data);
        let mut ctx = context.stat_map_ctx();
        pobr_rules::skill_env::buff_skill_specs(&mut ctx, &build, &data, bonuses, use_alt_quality)
            .iter()
            .flat_map(|spec| &spec.mods)
            .filter(|m| m.name.as_str() == "PhysicalDamageConvertToRandom")
            .filter_map(|m| m.value.as_number())
            .sum()
    };
    assert_eq!(convert(false), 0.0);
    assert_eq!(convert(true), 20.0);
}

/// The statmap buff-domain supplementary channel for Aura-kind buff skills:
/// War Banner's `base_skill_buff_banner_accuracy_+%_to_apply` (GlobalEffect
/// Aura + Condition BannerPlanted) → spec.mods carries Accuracy INC (the
/// condition tag is preserved as a literal translation), value = the raw
/// statset value at that gem level (verified independently of the mapping data).
pub fn buff_skill_specs_maps_banner_accuracy_from_statmap() {
    let data = repo_data();
    let build =
        Build::new().add_socket_group(SocketGroup::new().with_gem_skill("WarBannerPlayer", 10));

    let specs = buff_skill_specs(
        &mut test_context(&data),
        SelectionMemo::new(&data).scoped_to(&build),
    );
    let banner = specs
        .iter()
        .find(|s| s.skill_id == "WarBannerPlayer")
        .expect("War Banner spec (Aura kind)");
    assert_eq!(banner.kind, BuffKind::Aura);

    let expected: f64 = data
        .effect_stats("WarBannerPlayer", 10, 0, None)
        .all()
        .into_iter()
        .find(|ds| ds.stat == "base_skill_buff_banner_accuracy_+%_to_apply")
        .map(|ds| ds.value)
        .expect("banner accuracy stat should be in the statset data");
    let acc = banner
        .mods
        .iter()
        .find(|m| m.name.as_str() == "Accuracy")
        .expect("Accuracy INC should reach spec.mods via the statmap buff domain");
    assert_eq!(acc.mod_type, ModType::Inc);
    assert_eq!(acc.value.as_number(), Some(expected));
    assert!(
        acc.tags
            .contains(&pobr_calc::ModTag::condition("BannerPlanted", false)),
        "Condition:BannerPlanted is preserved as a literal translation, got {:?}",
        acc.tags
    );
}

/// Pinnacle of Power (granted by the Adonia's Ego weapon, other.lua:12503, a
/// fromItem buff skill) → BuffSpec(kind=Buff): the statmap buff-domain flag
/// channel produces six `<El>Can<Ailment>` FLAGs (GlobalEffect/Buff payload);
/// the entry's leading scalar `Damage MORE` is unrelated and not swept in
/// (each element handled independently, zero numeric injection).
/// This is the stormweaver-comet IgniteDPS cross-type gateway.
pub fn buff_skill_specs_emits_buff_kind_for_pinnacle_of_power_flags() {
    let data = repo_data();
    let build = Build::new()
        .add_socket_group(SocketGroup::new().with_gem_skill("PinnacleOfPowerPlayer", 20));

    let specs = buff_skill_specs(
        &mut test_context(&data),
        SelectionMemo::new(&data).scoped_to(&build),
    );
    let pinnacle = specs
        .iter()
        .find(|s| s.skill_id == "PinnacleOfPowerPlayer")
        .expect("Pinnacle of Power spec (Buff kind)");
    assert_eq!(pinnacle.kind, BuffKind::Buff);

    let flags: Vec<&str> = pinnacle
        .mods
        .iter()
        .filter(|m| m.mod_type == ModType::Flag)
        .map(|m| m.name.as_str())
        .collect();
    for expected in [
        "ColdCanIgnite",
        "ColdCanShock",
        "FireCanFreeze",
        "FireCanShock",
        "LightningCanFreeze",
        "LightningCanIgnite",
    ] {
        assert!(
            flags.contains(&expected),
            "missing {expected} flag, got {flags:?}"
        );
    }
}

/// Collecting the names of active heralds (vendor CalcPerform.lua:1792-1805
/// heraldList + buff-branch naming `gsub(" ","")` — the connector "of" stays
/// lowercase, matching the oracle's condVars form `AffectedByHeraldofPlague`).
/// Deduplicated by name; supports/non-heralds don't count.
pub fn herald_skill_names_collects_and_normalizes_of() {
    let data = repo_data();
    let build = Build::new().add_socket_group(
        SocketGroup::new()
            .with_gem_skill("HeraldOfPlaguePlayer", 10)
            .with_gem_skill("HeraldOfIcePlayer", 10)
            .with_gem_skill("FireballPlayer", 10),
    );
    let names = herald_skill_names(&build, &data);
    assert_eq!(
        names,
        vec!["Herald of Ice".to_string(), "Herald of Plague".to_string()],
        "deduplicated + lowercase 'of' (concatenated AffectedBy = AffectedByHeraldofIce/Plague)"
    );
    assert!(herald_skill_names(&Build::new(), &data).is_empty());
}

pub fn buff_skill_specs_classifies_aura_and_curse() {
    let data = repo_data();
    let build = Build::new()
        .with_character(CharacterIdentity {
            level: 90,
            class_name: "Witch".into(),
            ascendancy_name: String::new(),
        })
        .add_socket_group(
            SocketGroup::new()
                .with_slot("Body Armour")
                .with_gem_skill("DisciplinePlayer", 20)
                .with_gem_skill("TemporalChainsPlayer", 20)
                .with_gem_skill("FreezingMarkPlayer", 20),
        );

    let specs = buff_skill_specs(
        &mut test_context(&data),
        SelectionMemo::new(&data).scoped_to(&build),
    );
    assert_eq!(specs.len(), 4, "aura, hex, mark and the mark's self buff");

    let aura = specs
        .iter()
        .find(|s| s.skill_id == "DisciplinePlayer")
        .expect("Discipline spec");
    assert_eq!(aura.kind, BuffKind::Aura);
    assert_eq!(aura.name, "Discipline");
    assert_eq!(aura.slot.as_deref(), Some("Body Armour"));
    assert_eq!(aura.socket_index, 1, "in-group gem order is 1-based");
    assert!(!aura.is_mark);
    // mods value convention: the per-level buff stat (verified independently —
    // the raw ES apply-stat value from effect_stats, not routed back through
    // the mapping function to self-validate).
    let expected_es: f64 = data
        .effect_stats("DisciplinePlayer", 20, 0, None)
        .all()
        .filter(|ds| ds.stat == "base_skill_buff_total_maximum_energy_shield_+_to_apply")
        .map(|ds| ds.value)
        .sum();
    let spec_es: f64 = aura
        .mods
        .iter()
        .filter(|m| m.name.as_str() == "EnergyShieldTotal")
        .filter_map(|m| m.value.as_number())
        .sum();
    assert!(spec_es > 0.0, "Discipline should carry an ES buff mod");
    assert_eq!(
        spec_es, expected_es,
        "BuffSpec mods = raw per-level buff stat value"
    );

    let hex = specs
        .iter()
        .find(|s| s.skill_id == "TemporalChainsPlayer")
        .expect("Temporal Chains spec");
    assert_eq!(hex.kind, BuffKind::Curse);
    assert!(!hex.is_mark, "AppliesCurse (not Mark) → hex");
    assert_eq!(
        hex.name, "Temporal Chains",
        "name derived from active_skill's snake_case (curse_base lookup key)"
    );
    assert_eq!(hex.socket_index, 2);

    let mark = specs
        .iter()
        .find(|s| s.skill_id == "FreezingMarkPlayer" && s.kind == BuffKind::Curse)
        .expect("Freezing Mark spec");
    assert_eq!(mark.kind, BuffKind::Curse);
    assert!(mark.is_mark, "Mark token → is_mark");
    assert_eq!(mark.socket_index, 3);
    let buff = specs
        .iter()
        .find(|s| s.skill_id == "FreezingMarkPlayer" && s.kind == BuffKind::CurseBuff)
        .expect("Freezing Mark self buff");
    assert!(buff.is_mark);
    assert_eq!(buff.mods.len(), 1);
    assert_eq!(buff.mods[0].name.as_str(), "DamageGainAsCold");
    assert_eq!(buff.mods[0].value.as_number(), Some(30.0));

    // Active skills that aren't aura/curse, and supports, produce no spec.
    let bare = Build::new()
        .with_character(CharacterIdentity {
            level: 90,
            class_name: "Witch".into(),
            ascendancy_name: String::new(),
        })
        .add_socket_group(SocketGroup::new().with_gem_skill("FireballPlayer", 20));
    assert!(
        buff_skill_specs(
            &mut test_context(&data),
            SelectionMemo::new(&data).scoped_to(&bare)
        )
        .is_empty()
    );
}

/// Precondition for vendor curse registration: a curse skill with no
/// GlobalEffect Curse payload in the statMap at all (Repulsion — its per-set
/// statMap is entirely empty, so buffList is always empty,
/// CalcActiveSkill.lua:976-1041) produces no BuffSpec — it doesn't occupy a
/// curse slot and doesn't count toward `Multiplier:CurseOnEnemy`
/// (CalcPerform.lua:2969 `#curseSlots`); a curse with a payload but outside
/// the allow-list (Temporal Chains) still registers (vendor also slots it in).
pub fn buff_skill_specs_skips_curse_without_payload() {
    let data = repo_data();
    let build = Build::new()
        .with_character(CharacterIdentity {
            level: 90,
            class_name: "Witch".into(),
            ascendancy_name: String::new(),
        })
        .add_socket_group(
            SocketGroup::new()
                .with_gem_skill("CurseOfRepulsionPlayer", 20)
                .with_gem_skill("TemporalChainsPlayer", 20),
        );

    let specs = buff_skill_specs(
        &mut test_context(&data),
        SelectionMemo::new(&data).scoped_to(&build),
    );
    assert!(
        data.granted_effects.contains_key("CurseOfRepulsionPlayer"),
        "precondition: the Repulsion effect should be in the data pack (otherwise this test degenerates)"
    );
    assert!(
        !specs.iter().any(|s| s.skill_id == "CurseOfRepulsionPlayer"),
        "Repulsion has no curse payload → not registered (vendor buffList is empty)"
    );
    let hex = specs
        .iter()
        .find(|s| s.skill_id == "TemporalChainsPlayer")
        .expect("Temporal Chains has a payload (counts even outside the allow-list) → registered");
    assert_eq!(hex.kind, BuffKind::Curse);

    // Native `has_curse_payload` enforces the same gate even without a catalog.
    let mut no_catalog = data.clone();
    no_catalog.stat_map_catalog = None;
    let specs_no_catalog = buff_skill_specs(
        &mut test_context(&no_catalog),
        SelectionMemo::new(&no_catalog).scoped_to(&build),
    );
    assert!(
        !specs_no_catalog
            .iter()
            .any(|s| s.skill_id == "CurseOfRepulsionPlayer"),
        "Repulsion must still be skipped when catalog is None"
    );
    assert!(
        specs_no_catalog
            .iter()
            .any(|s| s.skill_id == "TemporalChainsPlayer" && s.kind == BuffKind::Curse),
        "Temporal Chains must still register natively when catalog is None"
    );
}

/// Debuff classification: Frost Bomb (an active skill that's neither
/// aura nor curse) has `active_skill_all_elemental_exposure_magnitude`
/// (GlobalEffect Debuff, SkillStatMap.lua:1721-1725) → BuffSpec(kind=Debuff),
/// mods = the three elemental `<El>Exposure BASE 20` (raw statset constants).
/// vendor applies this to the entire activeSkillList (CalcPerform.lua:2219-2285)
/// — a non-main skill group still produces it.
pub fn buff_skill_specs_classifies_frost_bomb_debuff() {
    let data = repo_data();
    let build = Build::new()
        .with_character(CharacterIdentity {
            level: 90,
            class_name: "Druid".into(),
            ascendancy_name: String::new(),
        })
        .add_socket_group(SocketGroup::new().with_gem_skill("FrostBombPlayer", 18));

    let specs = buff_skill_specs(
        &mut test_context(&data),
        SelectionMemo::new(&data).scoped_to(&build),
    );
    let bomb = specs
        .iter()
        .find(|s| s.skill_id == "FrostBombPlayer")
        .expect("Frost Bomb debuff spec");
    assert_eq!(bomb.kind, BuffKind::Debuff);
    assert!(!bomb.is_mark);
}

/// Single-channel invariant (after the C5-3 legacy-code removal): the
/// orchestrator pipeline's (BuffSpec → buff_pass multiplier zone) aura ES
/// contribution == a manual session using only the buff_pass channel —
/// proving the orchestrator has no leftover second aura-injection path (the
/// old static direct-inject was removed; at mult = 1.0, ScaleAddMod returns
/// the raw value, i.e. the value equals the raw buff stat).
pub fn buff_spec_injection_does_not_double_count_auras() {
    let data = repo_data();
    let build = Build::new()
        .with_character(CharacterIdentity {
            level: 90,
            class_name: "Witch".into(),
            ascendancy_name: String::new(),
        })
        .add_socket_group(
            SocketGroup::new()
                .with_gem_skill("DisciplinePlayer", 20)
                .with_gem_skill("TemporalChainsPlayer", 20),
        );
    let opts = DataOrchestratorOptions {
        inject_character_base: true,
        ..Default::default()
    };
    let through_orchestrator =
        calculate_with_data(&build, &data, &opts).expect("orchestrator calc");
    // Manual session: only the BuffSpec → buff_pass channel (same mode_buffs convention as the orchestrator).
    let mut manual = CalculationSession::new(MinimalInput::default())
        .with_config(CalcConfig::attack().with_mode_buffs(true));
    for spec in buff_skill_specs(
        &mut test_context(&data),
        SelectionMemo::new(&data).scoped_to(&build),
    ) {
        manual.add_buff_skill(spec);
    }
    let manual_es = {
        manual.perform_minimal().expect("perform");
        manual.output().energy_shield
    };
    assert!(
        manual_es > 0.0,
        "Discipline should have a non-zero ES contribution via buff_pass"
    );
    assert_eq!(
        through_orchestrator.energy_shield, manual_es,
        "aura mods count only once via the single buff_pass channel (no leftover static direct-inject)"
    );
}

/// New-path end to end: buff_skill_specs → add_buff_skill → buff_pass aura
/// multiplier zone (mode_buffs set — the orchestrator entry point has set it
/// unconditionally since C5-2; here the manual session sets it explicitly).
pub fn buff_spec_aura_path_end_to_end_with_mode_buffs() {
    let data = repo_data();
    let build = Build::new()
        .with_character(CharacterIdentity {
            level: 90,
            class_name: "Witch".into(),
            ascendancy_name: String::new(),
        })
        .add_socket_group(SocketGroup::new().with_gem_skill("DisciplinePlayer", 20));

    let es_with_aura_effect = |aura_effect_inc: f64| {
        let mut session = CalculationSession::new(MinimalInput::default())
            .with_config(CalcConfig::attack().with_mode_buffs(true));
        if aura_effect_inc != 0.0 {
            session.add_modifiers([Modifier::number(
                "AuraEffect",
                ModType::Inc,
                aura_effect_inc,
            )]);
        }
        for spec in buff_skill_specs(
            &mut test_context(&data),
            SelectionMemo::new(&data).scoped_to(&build),
        ) {
            session.add_buff_skill(spec);
        }
        session.perform_minimal().expect("perform");
        session.output().energy_shield
    };

    let base = es_with_aura_effect(0.0);
    assert!(
        base > 0.0,
        "on the new path, Discipline raises ES via buff_pass"
    );
    let boosted = es_with_aura_effect(20.0);
    assert!(
        boosted > base,
        "20% inc AuraEffect amplifies the aura buff: base={base} boosted={boosted}"
    );
}

// Curse effect stat→mod mapping (the statmap curse domain)

/// A curse spec's mods are filled from the statmap curse domain: Despair →
/// enemy-side `ChaosResist` BASE (a negative resist-reducer, SkillGem
/// attribution); Sniper's Mark → `SelfCritMultiplier` BASE; Temporal Chains
/// (its payload name has no pobr consumer) → empty mods (falls into the
/// Unsupported report, not silently injected).
pub fn buff_skill_specs_fill_curse_mods_from_statmap() {
    let data = repo_data();
    let build = Build::new()
        .with_character(CharacterIdentity {
            level: 90,
            class_name: "Witch".into(),
            ascendancy_name: String::new(),
        })
        .add_socket_group(
            SocketGroup::new()
                .with_slot("Body Armour")
                .with_gem_skill("DespairPlayer", 20)
                .with_gem_skill("SnipersMarkPlayer", 20)
                .with_gem_skill("TemporalChainsPlayer", 20),
        );
    let specs = buff_skill_specs(
        &mut test_context(&data),
        SelectionMemo::new(&data).scoped_to(&build),
    );

    let despair = specs
        .iter()
        .find(|s| s.skill_id == "DespairPlayer")
        .expect("Despair spec");
    // Verified independently: the raw per-level buff stat (not routed back through the mapping function to self-validate).
    let expected_res: f64 = data
        .effect_stats("DespairPlayer", 20, 0, None)
        .all()
        .filter(|ds| ds.stat == "base_skill_buff_chaos_damage_resistance_%_to_apply")
        .map(|ds| ds.value)
        .sum();
    assert!(
        expected_res < 0.0,
        "Despair's resist-reduction stat should be negative"
    );
    let chaos_res: Vec<&Modifier> = despair
        .mods
        .iter()
        .filter(|m| m.name.as_str() == "ChaosResist")
        .collect();
    assert_eq!(
        chaos_res.len(),
        1,
        "Despair → a single enemy-side ChaosResist"
    );
    assert_eq!(chaos_res[0].mod_type, ModType::Base);
    assert_eq!(chaos_res[0].value.as_number(), Some(expected_res));
    let origin = chaos_res[0].origin.as_ref().expect("SkillGem attribution");
    assert_eq!(origin.source_id.kind, SourceKind::SkillGem);
    assert!(origin.source_id.id.starts_with("curse.DespairPlayer."));

    let mark = specs
        .iter()
        .find(|s| s.skill_id == "SnipersMarkPlayer")
        .expect("Sniper's Mark spec");
    assert!(
        mark.mods
            .iter()
            .any(|m| m.name.as_str() == "SelfCritMultiplier" && m.mod_type == ModType::Base),
        "Sniper's Mark → enemy-side SelfCritMultiplier BASE"
    );

    let chains = specs
        .iter()
        .find(|s| s.skill_id == "TemporalChainsPlayer")
        .expect("Temporal Chains spec");
    assert!(
        !chains
            .mods
            .iter()
            .any(|m| m.name.as_str() == "TemporalChainsActionSpeed"),
        "no pobr consumer for the payload name (TemporalChainsActionSpeed) → not injected (falls into the Compare report)"
    );
    // BuffExpireFaster is allow-listed (consumer = ailment::debuff_duration_mult,
    // CalcOffence.lua:1833-1835 / :5040) → a negative enemy-side MORE goes into spec.mods.
    let expire = chains
        .mods
        .iter()
        .find(|m| m.name.as_str() == "BuffExpireFaster")
        .expect("Temporal Chains → enemy-side BuffExpireFaster MORE");
    assert_eq!(expire.mod_type, ModType::More);
    assert!(
        expire.value.as_number().is_some_and(|v| v < 0.0),
        "expire slower = a negative MORE value, got {:?}",
        expire.value
    );
}

/// Visibility, not silence: in Compare mode, every mapped / unsupported stat
/// in a curse payload lands in a [`StatMapCompareRecord`] (label = `curse.<skill_id>`).
pub fn curse_unmapped_stats_land_in_compare_report() {
    let data = repo_data();
    let build = Build::new()
        .with_character(CharacterIdentity {
            level: 90,
            class_name: "Witch".into(),
            ascendancy_name: String::new(),
        })
        .add_socket_group(
            SocketGroup::new()
                .with_gem_skill("DespairPlayer", 20)
                .with_gem_skill("TemporalChainsPlayer", 20),
        );
    let mut context = CalculationContext::new(
        &data,
        &DataOrchestratorOptions {
            stat_map_mode: StatMapMode::Compare,
            ..Default::default()
        },
    );
    let _ = buff_skill_specs(&mut context, SelectionMemo::new(&data).scoped_to(&build));
    let records = context.compare_records;
    assert!(
        records.iter().any(|r| r.label == "curse.DespairPlayer"
            && r.classification == "mapped"
            && r.detail.contains("ChaosResist")),
        "Despair's successfully mapped row lands in the report: {records:?}"
    );
    assert!(
        records
            .iter()
            .any(|r| r.label == "curse.TemporalChainsPlayer"
                && r.classification == "unsupported"
                && r.detail.contains("unknown_mod_name")),
        "Temporal Chains' unmapped payload reports unknown_mod_name: {records:?}"
    );
}

/// End to end (effective mode): CurseEffect inc amplifies the mapped result;
/// when limit=1 truncates, the loser (Despair, lower priority by socket order)'s mods have no DPS effect.
pub fn curse_effect_amplifies_and_limit_truncates_end_to_end() {
    let data = repo_data();
    // Main damage: a manually injected chaos hit (affected by enemy
    // ChaosResist); the Despair spec is obtained through buff_skill_specs's real mapping.
    let despair_only = Build::new()
        .with_character(CharacterIdentity {
            level: 90,
            class_name: "Witch".into(),
            ascendancy_name: String::new(),
        })
        .add_socket_group(SocketGroup::new().with_gem_skill("DespairPlayer", 20));
    // Despair(socket 1, priority 8+100) vs Enfeeble(socket 2, priority 2+200)
    // → Enfeeble takes the slot, Despair is truncated.
    let both_hexes = Build::new()
        .with_character(CharacterIdentity {
            level: 90,
            class_name: "Witch".into(),
            ascendancy_name: String::new(),
        })
        .add_socket_group(
            SocketGroup::new()
                .with_gem_skill("DespairPlayer", 20)
                .with_gem_skill("EnfeeblePlayer", 20),
        );
    let dps = |build: Option<&Build>, curse_effect_inc: f64| {
        let mut session = CalculationSession::new(MinimalInput {
            base_accuracy: 1_000_000.0,
            base_action_rate: 1.0,
            ..Default::default()
        })
        .with_config(
            CalcConfig::attack()
                .with_mode_buffs(true)
                .with_mode_effective(true),
        );
        session.set_constants(data.constants.clone());
        if let Some(priority) = data.curse_priority.clone() {
            session.set_curse_priority(priority);
        }
        session.add_modifiers([
            Modifier::number("ChaosDamageMin", ModType::Base, 100.0),
            Modifier::number("ChaosDamageMax", ModType::Base, 100.0),
        ]);
        if curse_effect_inc != 0.0 {
            session.add_modifiers([Modifier::number(
                "CurseEffect",
                ModType::Inc,
                curse_effect_inc,
            )]);
        }
        if let Some(build) = build {
            for spec in buff_skill_specs(
                &mut test_context(&data),
                SelectionMemo::new(&data).scoped_to(build),
            ) {
                session.add_buff_skill(spec);
            }
        }
        session.setup_enemy(80, EnemyTier::Pinnacle);
        session.perform_minimal().expect("perform");
        (session.output().dps, session.output().curse_slots.clone())
    };

    let (dps_bare, slots_bare) = dps(None, 0.0);
    let (dps_despair, slots_despair) = dps(Some(&despair_only), 0.0);
    let (dps_amplified, _) = dps(Some(&despair_only), 20.0);
    let (dps_truncated, slots_truncated) = dps(Some(&both_hexes), 0.0);

    assert!(slots_bare.is_empty());
    assert_eq!(slots_despair, vec!["Despair".to_string()]);
    assert!(
        dps_despair > dps_bare,
        "Despair lowering enemy chaos resist → DPS rises: bare={dps_bare} despair={dps_despair}"
    );
    assert!(
        dps_amplified > dps_despair,
        "20% inc CurseEffect amplifies the resist reduction: despair={dps_despair} amplified={dps_amplified}"
    );
    // limit=1 truncation: Enfeeble (higher priority) takes the slot alone,
    // Despair's mods never enter the enemy db — Enfeeble's payload (enemy
    // Damage MORE) doesn't affect player DPS → equals the bare baseline value for value.
    assert_eq!(slots_truncated, vec!["Enfeeble".to_string()]);
    assert_eq!(
        dps_truncated, dps_bare,
        "the losing Despair mods have no DPS effect (Enfeeble's payload is DPS-neutral)"
    );
}

// mode_combat automatic combat-condition setting

/// A Fireball in a Cast on Critical, and `source_skill` listed in the same
/// group. The gem does not trigger an attack, so the character uses it itself
/// and its critical hits fill the gem.
fn trigger_boundary_build(source_skill: &str) -> Build {
    Build::new()
        .with_character(CharacterIdentity {
            level: 80,
            class_name: "Ranger".into(),
            ascendancy_name: String::new(),
        })
        .add_socket_group(
            SocketGroup::new()
                .with_gem_skill(source_skill, 10)
                .with_gem_skill("MetaCastOnCritPlayer", 10)
                .with_gem_skill("FireballPlayer", 10)
                .with_main_active_skill(3),
        )
        .with_main_socket_group(1)
}

/// What the calculation holds of the one skill that fills the meta gem: its
/// uses per second, chance to hit and chance to hit critically.
fn trigger_source_values(session: &CalculationSession) -> [f64; 3] {
    use pobr_calc::calc::energy;
    let sources = session.mods_named(energy::ENERGY_SOURCE);
    let [source] = sources.as_slice() else {
        panic!("one Energy source, got {}", sources.len());
    };
    assert_eq!(source.source, session.output().energy_trigger_source);
    let origin = source.origin.as_ref().expect("trigger source attribution");
    assert_eq!(origin.source_id.kind, SourceKind::SkillGem);
    assert_eq!(
        origin.source_id.id,
        format!("trigger.{}", energy::ENERGY_SOURCE)
    );
    let pobr_calc::ModValue::NestedMods(stats) = &source.value else {
        panic!("an Energy source lists its skill's numbers");
    };
    [
        energy::SOURCE_RATE,
        energy::SOURCE_HIT_CHANCE,
        energy::SOURCE_CRIT_CHANCE,
    ]
    .map(|name| {
        stats
            .iter()
            .filter(|stat| stat.name.as_str() == name)
            .map(|stat| stat.value.as_number().expect("numeric source stat"))
            .sum()
    })
}

fn assert_trigger_source_matches_direct(
    build: &Build,
    data: &BuildData,
    triggered: &CalculationSession,
) {
    let mut direct = build.clone();
    let group_index = direct.main_socket_group.unwrap() - 1;
    direct.socket_groups[group_index].main_active_skill = Some(1);
    let source = calculate_with_data(&direct, data, &DataOrchestratorOptions::default())
        .expect("direct source calculation");
    let rate = if source.effective_action_rate > 0.0 {
        source.effective_action_rate
    } else {
        source.action_rate
    };
    assert_eq!(
        trigger_source_values(triggered),
        [rate, source.hit_chance, source.crit_chance],
        "trigger source stats must match selecting the source directly"
    );
}

pub fn trigger_subcalc_counts_support_granted_effects_before_source() {
    let data = repo_data();
    let options = DataOrchestratorOptions::default();
    let build = Build::new()
        .add_socket_group(
            SocketGroup::new()
                .with_gem_skill("ViciousHexSupportPlayer", 1)
                .with_gem_skill("ArmourBreakerPlayer", 10)
                .with_gem_skill("MetaCastOnCritPlayer", 10)
                .with_gem_skill("FireballPlayer", 10)
                .with_main_active_skill(4),
        )
        .with_main_socket_group(1);
    let group = &build.socket_groups[0];
    let stats = trigger_source_stats(
        &mut test_context(&data),
        SelectionMemo::new(&data).scoped_to(&build),
        &options,
        group,
        &group.gem_skills[1],
        "FireballPlayer",
    )
    .expect("source after a support-granted effect");
    let mut direct = build.clone();
    direct.socket_groups[0].main_active_skill = Some(2);
    let output = calculate_with_data(&direct, &data, &options).unwrap();
    let rate = if output.effective_action_rate > 0.0 {
        output.effective_action_rate
    } else {
        output.action_rate
    };
    assert_eq!(stats.action_rate, rate);
    assert_eq!(stats.hit_chance, output.hit_chance);
    assert_eq!(stats.crit_chance, output.crit_chance);
}

pub fn trigger_subcalc_preserves_disabled_group_positions() {
    let data = repo_data();
    let options = DataOrchestratorOptions::default();
    let mut build = trigger_boundary_build("ArmourBreakerPlayer");
    // An enabled prefix makes the engine index nonzero before disabled entries
    // are inserted on both sides of it.
    build.socket_groups.insert(0, SocketGroup::new());
    build.main_socket_group = Some(2);
    let baseline = calculate_with_data_session(&build, &data, &options).unwrap();
    assert!(baseline.output().skill_trigger_rate > 0.0);
    assert_trigger_source_matches_direct(&build, &data, &baseline);

    let mut disabled = SocketGroup::new().with_gem_skill("SparkPlayer", 10);
    disabled.enabled = false;
    build.socket_groups.insert(0, disabled.clone());
    build.socket_groups.insert(2, disabled);
    build.main_socket_group = Some(4);
    let shifted = calculate_with_data_session(&build, &data, &options).unwrap();
    assert_eq!(
        trigger_source_values(&shifted),
        trigger_source_values(&baseline)
    );
    assert_eq!(shifted.output(), baseline.output());
    assert_trigger_source_matches_direct(&build, &data, &shifted);
}

pub fn trigger_subcalc_resolves_named_gems_before_scoped_quality() {
    let mut data = repo_data();
    let quality_node = 11641;
    data.passive_nodes
        .get_mut(&quality_node)
        .unwrap()
        .native_stats = None;
    let mut build = trigger_boundary_build("BoneshatterPlayer");
    build.tree.allocated_nodes = vec![NodeId(quality_node)];
    let mut named = build.clone();
    named.socket_groups[0].gem_skills[0].skill_id.clear();
    named.socket_groups[0].gem_skills[0].name_spec = Some("Boneshatter".into());
    for modifier in [
        "+2% to Quality of all Attack Skills",
        "+2% to Quality of all Skills with a Strength requirement",
    ] {
        data.passive_nodes.get_mut(&quality_node).unwrap().stats = vec![modifier.into()];
        let options = DataOrchestratorOptions::default();
        let explicit = calculate_with_data_session(&build, &data, &options).unwrap();
        let resolved = calculate_with_data_session(&named, &data, &options).unwrap();
        assert_eq!(
            trigger_source_values(&resolved),
            trigger_source_values(&explicit)
        );
        assert_eq!(resolved.output(), explicit.output());
        assert_trigger_source_matches_direct(&named, &data, &resolved);
    }
}

pub fn trigger_subcalc_applies_quality_bonuses_once() {
    let mut data = repo_data();
    let options = DataOrchestratorOptions::default();
    let quality_node = data.passive_nodes.get_mut(&11641).unwrap();
    quality_node.native_stats = None;
    quality_node.stats = vec!["+2% to Quality of all Skills".into()];
    let mut build = trigger_boundary_build("IceStrikePlayer");
    build.tree.allocated_nodes = vec![NodeId(quality_node.skill)];
    let bonus = calculate_with_data_session(&build, &data, &options).unwrap();
    assert_trigger_source_matches_direct(&build, &data, &bonus);

    let mut explicit = build.clone();
    explicit.tree.allocated_nodes.clear();
    for gem in &mut explicit.socket_groups[0].gem_skills {
        gem.quality = 2;
    }
    let q2 = calculate_with_data_session(&explicit, &data, &options).unwrap();
    assert_eq!(trigger_source_values(&bonus), trigger_source_values(&q2));
    assert_eq!(
        bonus.output().skill_trigger_rate,
        q2.output().skill_trigger_rate
    );
    assert_trigger_source_matches_direct(&explicit, &data, &q2);

    // Ice Strike quality changes attack speed, making a second application
    // observable rather than merely checking an unchanged quality-insensitive skill.
    for gem in &mut explicit.socket_groups[0].gem_skills {
        gem.quality = 4;
    }
    let q4 = calculate_with_data_session(&explicit, &data, &options).unwrap();
    assert_ne!(trigger_source_values(&q2)[0], trigger_source_values(&q4)[0]);

    let mut cache = crate::calc_cache::DataCalcCache::new(&data, &options, 4);
    assert_eq!(cache.get_or_compute(&build).unwrap(), *bonus.output());
    assert_eq!(cache.get_or_compute(&explicit).unwrap(), *q4.output());
}

/// A Fireball in a Cast on Critical, with an attack listed in the same group:
/// the gem triggers the spell, the attack's critical hits fill the gem, and
/// the spell happens less often than the attack is used.
pub fn coc_group_recognized_and_trigger_rate_filled() {
    let data = repo_data();
    let build = Build::new()
        .with_character(CharacterIdentity {
            level: 80,
            class_name: "Sorceress".into(),
            ascendancy_name: String::new(),
        })
        .add_socket_group(
            SocketGroup::new()
                .with_gem_skill("ArmourBreakerPlayer", 10)
                .with_gem_skill("MetaCastOnCritPlayer", 10)
                .with_gem_skill("FireballPlayer", 10)
                .with_main_active_skill(3),
        )
        .with_main_socket_group(1);
    let out =
        calculate_with_data(&build, &data, &DataOrchestratorOptions::default()).expect("coc calc");

    assert!(
        out.skill_trigger_rate > 0.0,
        "the gem's spell is triggered, got a rate of {}",
        out.skill_trigger_rate
    );
    assert_eq!(
        out.energy_trigger_source.as_deref(),
        Some("ArmourBreakerPlayer")
    );
    // Only critical hits give Energy, and the attack's chance of one is far below 100%.
    let source_stats = trigger_source_stats(
        &mut test_context(&data),
        SelectionMemo::new(&data).scoped_to(&build),
        &DataOrchestratorOptions::default(),
        &build.socket_groups[0],
        &build.socket_groups[0].gem_skills[0],
        "FireballPlayer",
    )
    .expect("source sub-calc");
    assert!(
        out.skill_trigger_rate < source_stats.action_rate,
        "the trigger rate {} should be below the source's rate of use {}",
        out.skill_trigger_rate,
        source_stats.action_rate
    );
}

pub fn trigger_subcalc_preserves_outer_exposure_supports() {
    let data = repo_data();
    let build = Build::new()
        .with_character(CharacterIdentity {
            level: 80,
            class_name: "Sorceress".into(),
            ascendancy_name: String::new(),
        })
        .add_socket_group(
            SocketGroup::new()
                .with_gem_skill("ArmourBreakerPlayer", 10)
                .with_gem_skill("MetaCastOnCritPlayer", 10)
                .with_gem_skill("FireballPlayer", 10)
                .with_main_active_skill(3),
        )
        .add_socket_group(
            SocketGroup::new()
                .with_gem_skill("ElementalStormPlayer", 20)
                .with_gem_skill("SupportFireExposurePlayer", 1)
                .with_gem_skill("SupportPotentExposurePlayer", 1),
        )
        .with_main_socket_group(1);
    let session = calculate_with_data_session(&build, &data, &DataOrchestratorOptions::default())
        .expect("trigger calculation");
    assert!(session.output().skill_trigger_rate > 0.0);
    for element in ["Fire", "Cold", "Lightning"] {
        assert!(
            session
                .mods_named(&format!("{element}ExposureEffect"))
                .iter()
                .any(|m| { m.mod_type == ModType::Inc && m.value.as_number() == Some(30.0) }),
            "trigger source calculation must preserve the outer exposure support mapping: {element}"
        );
    }
    let compare_options = DataOrchestratorOptions {
        stat_map_mode: StatMapMode::Compare,
        ..Default::default()
    };
    let report = calculate_with_data_report(&build, &data, &compare_options).unwrap();
    assert_eq!(report.session.output(), session.output());
    assert_eq!(
        report
            .stat_map_records
            .iter()
            .filter(|r| {
                r.label == "SupportPotentExposurePlayer" && r.stat == "exposure_effect_+%"
            })
            .count(),
        2,
        "both the trigger source and the outer calculation must record exposure mapping"
    );

    // Native exposure rules now keep FireExposureEffect working even with an
    // explicit empty catalog, while catalog-backed per_stat_set mappings
    // (such as Precision II's Accuracy buff on a Persistent host) must still
    // obey the empty override in the outer calculation after the trigger
    // source completes.
    let build_with_catalog_buff = build.clone().add_socket_group(
        SocketGroup::new()
            .with_gem_skill("HeraldOfAshPlayer", 1)
            .with_gem_skill("SupportPrecisionPlayerTwo", 1),
    );
    let has_precision_accuracy = |report: &CalculationReport| {
        report.session.mods_named("Accuracy").iter().any(|m| {
            m.mod_type == ModType::Inc
                && m.origin
                    .as_ref()
                    .is_some_and(|o| o.source_id.id.contains("SupportPrecisionPlayerTwo"))
        })
    };
    let with_default_catalog = calculate_with_data_report(
        &build_with_catalog_buff,
        &data,
        &DataOrchestratorOptions::default(),
    )
    .unwrap();
    assert!(
        has_precision_accuracy(&with_default_catalog),
        "default catalog should map SupportPrecisionPlayerTwo's Accuracy buff"
    );
    let override_options = DataOrchestratorOptions {
        stat_map_catalog: Some(std::sync::Arc::new(StatMapCatalog::new(
            serde_json::from_str(r#"{"global":{}}"#).unwrap(),
        ))),
        ..Default::default()
    };
    let overridden =
        calculate_with_data_report(&build_with_catalog_buff, &data, &override_options).unwrap();
    assert!(overridden.stat_map_records.is_empty());
    assert!(
        !overridden
            .session
            .mods_named("FireExposureEffect")
            .is_empty(),
        "native Exposure inflict and Potent Exposure work without catalog global entries"
    );
    assert!(
        !has_precision_accuracy(&overridden),
        "explicit empty catalog must override BuildData for catalog-backed outer mappings"
    );

    // Keeping an earlier report alive requires no take/clear protocol. A later
    // calculation starts with fresh diagnostics and the original data catalog.
    let repeated = calculate_with_data_report(&build, &data, &compare_options).unwrap();
    assert_eq!(repeated.stat_map_records, report.stat_map_records);
    assert_eq!(repeated.session.output(), report.session.output());
}

/// Recursion guards: ① a cycle (source == the triggered skill itself) → None
/// (falls back to the base convention); ② a trigger-source context rejects a nested
/// sub-calculation; ③ that context strips the whole trigger relationship.
pub fn trigger_subcalc_recursion_guards() {
    let data = repo_data();
    let build = Build::new()
        .with_character(CharacterIdentity {
            level: 80,
            class_name: "Sorceress".into(),
            ascendancy_name: String::new(),
        })
        .add_socket_group(
            SocketGroup::new()
                .with_gem_skill("ArmourBreakerPlayer", 10)
                .with_gem_skill("FireballPlayer", 10),
        )
        .with_main_socket_group(1);
    let opts = DataOrchestratorOptions::default();
    let mut context = test_context(&data);
    let group = &build.socket_groups[0];

    // ① Cycle detection: source gem id == the triggered main skill's id.
    assert!(
        trigger_source_stats(
            &mut context,
            SelectionMemo::new(&data).scoped_to(&build),
            &opts,
            group,
            &group.gem_skills[0],
            "ArmourBreakerPlayer"
        )
        .is_none(),
        "source == the triggered skill itself should fall back to None (base use_time convention)"
    );

    // ② A trigger-source context cannot expand another sub-calculation.
    {
        let mut child = context.trigger_source();
        assert!(
            trigger_source_stats(
                &mut child,
                SelectionMemo::new(&data).scoped_to(&build),
                &opts,
                group,
                &group.gem_skills[0],
                "FireballPlayer"
            )
            .is_none(),
            "depth ≥1 should reject expanding another sub-calc"
        );
        // ③ The trigger-source context strips trigger relationships entirely.
        let resolved = ResolvedSkillLevel {
            cooldown_s: Some(0.5),
            ..ResolvedSkillLevel::default()
        };
        assert!(
            trigger_modifiers(
                &mut child,
                SelectionMemo::new(&data).scoped_to(&build),
                &opts,
                &build.config,
                &resolved,
                group,
                "ElementalStormPlayer"
            )
            .is_empty(),
            "the trigger relationship should be stripped in the sub-calc env"
        );
    }
    // The parent context remains usable after the child context is dropped.
    assert!(
        trigger_source_stats(
            &mut context,
            SelectionMemo::new(&data).scoped_to(&build),
            &opts,
            group,
            &group.gem_skills[0],
            "FireballPlayer"
        )
        .is_some(),
        "the parent calculation should still be able to expand a trigger source"
    );
}

pub mod imported_condition_edits {
    use super::*;
    use pobr_rules::rules::config_interpreter::ConfigInputValue;

    const CASES: &[(&str, &str)] = &[
        ("usePowerCharges", "Fireball"),
        ("useFrenzyCharges", "Fireball"),
        ("useEnduranceCharges", "Fireball"),
        ("conditionEnemyFireExposure", "Fireball"),
        ("conditionEnemyColdExposure", "Comet"),
        ("conditionEnemyLightningExposure", "Spark"),
    ];

    fn imported(key: &str, value: Option<bool>, skill: &str) -> Build {
        // Synthetic XML input; parsing, skill data and the completed session are real.
        let input = value
            .map(|value| format!(r#"<Input name="{key}" boolean="{value}"/>"#))
            .unwrap_or_default();
        crate::xml_build::parse_build(&format!(
            r#"<PathOfBuilding2>
              <Build level="85" className="Sorceress" ascendClassName="None" mainSocketGroup="1"/>
              <Tree activeSpec="1"><Spec nodes="" treeVersion="1_0"/></Tree>
              <Skills activeSkillSet="1"><SkillSet id="1"><Skill enabled="true">
                <Gem skillId="{skill}Player" gemId="Metadata/Items/Gems/SkillGem{skill}" level="16" quality="0" enabled="true"/>
              </Skill></SkillSet></Skills>
              <Items activeItemSet="1"><ItemSet id="1"/></Items>
              <Config>{input}
                <Input name="syntheticFalse" boolean="false"/>
                <Input name="syntheticZero" number="0"/>
                <Input name="syntheticNumber" number="7.5"/>
                <Input name="syntheticString" string="0042 &amp; raw"/>
                <Input name="enemyFireResist" string="23"/>
                <Placeholder name="enemyDistance" number="17"/>
              </Config>
            </PathOfBuilding2>"#
        ))
        .expect("parse synthetic condition build")
    }

    fn output(build: &Build, data: &BuildData) -> pobr_calc::calc::OutputTable {
        calculate_with_data_session(
            build,
            data,
            &DataOrchestratorOptions {
                enemy_tier: EnemyTier::None,
                mode_effective: true,
                // The character inflicts each Exposure, which the configured one needs.
                extra_modifier_texts: ["Fire", "Cold", "Lightning"]
                    .map(|element| format!("Inflict {element} Exposure on Hit"))
                    .into(),
                ..Default::default()
            },
        )
        .expect("complete real build session")
        .output()
        .clone()
    }

    pub fn raw_edits_in_both_directions_match_independently_imported_final_state() {
        let data = repo_data();
        for &(key, skill) in CASES {
            let off = output(&imported(key, Some(false), skill), &data);
            let on = output(&imported(key, Some(true), skill), &data);
            match key {
                "usePowerCharges" => {
                    assert_eq!(off.charge_power_current, 0.0);
                    assert_eq!(on.charge_power_current, f64::from(on.charge_power_maximum));
                    assert!(on.charge_power_current > 0.0);
                }
                "useFrenzyCharges" => {
                    assert_eq!(off.charge_frenzy_current, 0.0);
                    assert_eq!(
                        on.charge_frenzy_current,
                        f64::from(on.charge_frenzy_maximum)
                    );
                    assert!(on.charge_frenzy_current > 0.0);
                }
                "useEnduranceCharges" => {
                    assert_eq!(off.charge_endurance_current, 0.0);
                    assert_eq!(
                        on.charge_endurance_current,
                        f64::from(on.charge_endurance_maximum)
                    );
                    assert!(on.charge_endurance_current > 0.0);
                }
                _ => assert!(on.dps > off.dps && off.dps > 0.0, "{key} exposure consumer"),
            }
            for initial in [false, true] {
                let mut edited = imported(key, Some(initial), skill);
                let original_raw = edited.config.raw_inputs.clone();
                for final_value in [!initial, initial] {
                    edited
                        .config
                        .raw_inputs
                        .values
                        .insert(key.into(), ConfigInputValue::Bool(final_value));
                    let control = imported(key, Some(final_value), skill);
                    assert_eq!(
                        output(&edited, &data),
                        output(&control, &data),
                        "{key}: imported {initial}, current {final_value}"
                    );
                    assert_eq!(edited.config.raw_inputs, control.config.raw_inputs);
                }
                edited.config.raw_inputs = original_raw;
                assert_eq!(
                    output(&edited, &data),
                    output(&imported(key, Some(initial), skill), &data),
                    "{key}: restoring the imported raw state"
                );
            }
        }
    }

    pub fn absence_no_raw_and_missing_catalog_preserve_legacy_state() {
        let data = repo_data();
        let mut legacy_data = repo_data();
        legacy_data.config_catalog = None;
        for &(key, skill) in CASES {
            let absent = imported(key, None, skill);
            assert_eq!(
                output(&absent, &data),
                output(&imported(key, Some(false), skill), &data),
                "{key}: an absent assumption is not enabled"
            );
            for enabled in [false, true] {
                let mut edited_absent = absent.clone();
                edited_absent
                    .config
                    .raw_inputs
                    .values
                    .insert(key.into(), ConfigInputValue::Bool(enabled));
                for current_data in [&data, &legacy_data] {
                    assert_eq!(
                        output(&edited_absent, current_data),
                        output(&imported(key, Some(enabled), skill), current_data),
                        "{key}: explicit {enabled} on absent imported state"
                    );
                }
            }
            for initial in [false, true] {
                let original = imported(key, Some(initial), skill);
                let expected = output(&original, &data);
                let mut without_key = original.clone();
                without_key.config.raw_inputs.values.remove(key);
                assert_eq!(
                    output(&without_key, &data),
                    expected,
                    "{key}: legacy fallback"
                );
                let mut without_raw = original.clone();
                without_raw.config.raw_inputs = Default::default();
                assert_eq!(
                    output(&without_raw, &data),
                    expected,
                    "{key}: no raw inputs"
                );
                let legacy_expected = output(&original, &legacy_data);
                assert_eq!(output(&without_raw, &legacy_data), legacy_expected);
                let mut raw_edit = original;
                raw_edit
                    .config
                    .raw_inputs
                    .values
                    .insert(key.into(), ConfigInputValue::Bool(!initial));
                assert_eq!(
                    output(&raw_edit, &legacy_data),
                    output(&imported(key, Some(!initial), skill), &legacy_data),
                    "{key}: explicit raw Bool is authoritative even without a catalog"
                );
            }
        }
    }
}

/// The Gemling's Attribute Motes count each skill the character has from a
/// gem by the gem's attributes: Twister (Dexterity only) +2, Eonyr's
/// Thunder, a support that grants a skill, +2, Brutality, a support that
/// grants none, nothing; a group an item grants is the same skill as the
/// group supporting it and is not counted again.
pub fn virtuous_motes_count_each_skill_gem_once() {
    let data = repo_data();
    let build = Build::new()
        .add_socket_group(
            SocketGroup::new()
                .with_gem("Metadata/Items/Gem/SkillGemTwister")
                .with_gem("Metadata/Items/Gems/SupportGemEonyrsThunder")
                .with_gem("Metadata/Items/Gems/SupportGemBrutality"),
        )
        .add_socket_group(
            SocketGroup::new()
                .with_source("Item:1:Test Item")
                .with_gem("Metadata/Items/Gem/SkillGemTwister"),
        );
    assert_eq!(
        super::inject::virtuous_mote_counts(&build, &data),
        (3.0, 7.0, 3.0)
    );
}

/// "25% increased bonuses gained from Equipped Rings and Amulets" (the
/// Ritualist's Mystic Attunement) scales an amulet's "+4 to Level of all
/// Spell Skills" to 5, a whole level rounded down; a body armour's line is
/// not scaled.
pub fn ring_and_amulet_bonuses_scale_their_gem_levels() {
    let data = repo_data();
    let mut amulet = life_item("0");
    amulet.modifier_texts = vec!["+4 to Level of all Spell Skills".into()];
    let mut armour = life_item("0");
    armour.modifier_texts = vec!["+3 to Level of all Spell Skills".into()];
    let build = Build::new()
        .with_tree(PassiveTreeSpec {
            allocated_nodes: vec![NodeId(7068)],
            ..Default::default()
        })
        .set_item(EquipmentSlot::Amulet, amulet)
        .set_item(EquipmentSlot::BodyArmour, armour);
    let mut levels: Vec<u32> = SelectionMemo::new(&data)
        .scoped_to(&build)
        .gem_property_bonuses()
        .iter()
        .filter(|b| b.kind == GemPropertyKind::Level)
        .map(|b| b.value)
        .collect();
    levels.sort_unstable();
    assert_eq!(levels, vec![3, 5]);
}

/// Instruments of Power's "50% reduced bonuses gained from Equipped Focus"
/// halves a focus's "+2 to Level of all Spell Skills" to 1, and leaves its
/// "+1 to Level of all Minion Skills" at 1: a level bonus it reduces does not
/// round down below 1.
pub fn a_reduced_focus_level_bonus_stays_at_least_one() {
    let data = repo_data();
    let mut focus = life_item("0");
    focus.base = ItemBaseId::from("Twig Focus");
    focus.modifier_texts = vec![
        "+2 to Level of all Spell Skills".into(),
        "+1 to Level of all Minion Skills".into(),
    ];
    let build = Build::new()
        .with_tree(PassiveTreeSpec {
            allocated_nodes: vec![NodeId(20701)],
            ..Default::default()
        })
        .set_item(EquipmentSlot::Weapon2, focus);
    let levels: Vec<u32> = SelectionMemo::new(&data)
        .scoped_to(&build)
        .gem_property_bonuses()
        .iter()
        .filter(|b| b.kind == GemPropertyKind::Level)
        .map(|b| b.value)
        .collect();
    assert_eq!(levels, vec![1, 1]);
}

/// The text-only path injects the imported runtime constants: the monster-level
/// ailment and poise tables have no Rust copy, so without them the enemy's
/// thresholds are 0 and threshold-scaled ailments vanish. The text path's enemy
/// is level 1, whose `base/monster_scaling.json` ailment threshold is 15.
pub fn text_path_reads_the_imported_monster_tables() {
    let options = OrchestratorOptions {
        base_input: MinimalInput {
            base_hit_min: 100.0,
            base_hit_max: 200.0,
            base_action_rate: 1.0,
            ..MinimalInput::default()
        },
        extra_modifier_texts: vec![
            "Adds 100 to 200 Cold Damage".into(),
            "Adds 100 to 200 Fire Damage".into(),
            "100% chance to Ignite".into(),
        ],
    };
    let mut session = super::text_session(&Build::new(), &options).expect("text session");
    session.perform_minimal().expect("perform");
    let out = session.output();
    assert_eq!(out.enemy_ailment_threshold, 15.0);
    assert!(out.ignite_dps > 0.0, "ignite_dps={}", out.ignite_dps);
    assert!(
        out.freeze_buildup_pct > 0.0,
        "freeze_buildup_pct={}",
        out.freeze_buildup_pct
    );
}

pub fn trigger_subcalculation_populates_the_parents_selection_memo() {
    let data = repo_data();
    let options = DataOrchestratorOptions::default();
    let build = trigger_boundary_build("ArmourBreakerPlayer");
    let prepared = prepared_build_view(&build, &data, &options);
    let memo = SelectionMemo::new(&data);
    let group = &prepared.socket_groups[0];
    let stats = trigger_source_stats(
        &mut test_context(&data),
        memo.scoped_to(&prepared),
        &options,
        group,
        &group.gem_skills[0],
        "FireballPlayer",
    )
    .expect("the real trigger-source pipeline calculates the attack");
    assert!(stats.action_rate > 0.0);
    assert!(memo.is_populated());
}
