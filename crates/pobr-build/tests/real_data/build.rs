use pobr_build::calc_orchestrator::*;
use pobr_build::{Build, BuildData, CharacterIdentity, SocketGroup};
use pobr_calc::calc::MinimalInput;
use pobr_data::item::{EquipmentSlot, Item, ItemBaseId, ItemRarity, RolledDefence};
use pobr_data::monster::EnemyTier;
use pobr_data::passive_tree::{NodeId, PassiveTreeSpec};

fn repo_data() -> BuildData {
    static DATA: std::sync::LazyLock<BuildData> = std::sync::LazyLock::new(super::load_build_data);
    DATA.clone()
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

#[test]
fn full_repo_data_end_to_end_smoke() {
    // End-to-end run with real repo data: a class + one item + a real node, must not panic and must produce a finite value.
    let data = repo_data();
    // Pick a real Normal node that has stats.
    let (skill, _) = data
        .passive_nodes
        .iter()
        .find(|(_, n)| n.kind == pobr_data::catalog::PassiveNodeKind::Normal && !n.stats.is_empty())
        .expect("a normal node with stats exists");
    let build = Build::new()
        .with_character(CharacterIdentity {
            level: 90,
            class_name: "Ranger".into(),
            ascendancy_name: String::new(),
        })
        .set_item(EquipmentSlot::Ring1, life_item("80"))
        .with_tree(PassiveTreeSpec {
            allocated_nodes: vec![NodeId(*skill)],
            ..Default::default()
        });
    let opts = DataOrchestratorOptions {
        base_input: MinimalInput {
            base_life: 50.0,
            ..MinimalInput::default()
        },
        inject_character_base: true,
        mode_effective: true,
        enemy_level: 80,
        enemy_tier: EnemyTier::Pinnacle,
        ..Default::default()
    };
    let out = calculate_with_data(&build, &data, &opts).expect("end-to-end calc");
    // CharacterBase (level 90 Ranger: 28 + 1080 + 2*7=14 = 1122) + ring 80 ≥ contribution from the equipment.
    assert!(out.life >= 1122.0 + 80.0, "life={}", out.life);
    assert!(out.life.is_finite());
}

/// End to end (effective mode): a build with Elemental Weakness lowers the
/// enemy's elemental resistance → fire main-skill DPS rises; a panel-mode
/// anchor (mode_effective=false, vendor :2289's hex gate doesn't pass)
/// verifies every value stays unchanged.
#[test]
fn curse_mods_raise_effective_dps_panel_unchanged() {
    let data = repo_data();
    let base_build = Build::new()
        .with_character(CharacterIdentity {
            level: 90,
            class_name: "Witch".into(),
            ascendancy_name: String::new(),
        })
        .add_socket_group(SocketGroup::new().with_gem_skill("FireballPlayer", 20));
    let cursed_build = base_build
        .clone()
        .add_socket_group(SocketGroup::new().with_gem_skill("ElementalWeaknessPlayer", 20));
    let calc = |build: &Build, effective: bool| {
        calculate_with_data(
            build,
            &data,
            &DataOrchestratorOptions {
                inject_character_base: true,
                mode_effective: effective,
                enemy_tier: EnemyTier::Pinnacle,
                ..Default::default()
            },
        )
        .expect("calc")
    };

    // Effective mode: enemy fire resist -59 (EW lv20) enters the enemy db through the CurseEffect multiplier zone → DPS rises.
    let eff_base = calc(&base_build, true);
    let eff_cursed = calc(&cursed_build, true);
    assert!(
        eff_base.dps > 0.0,
        "the fire main-skill baseline DPS should be non-zero"
    );
    assert!(
        eff_cursed.dps > eff_base.dps,
        "Elemental Weakness lowering enemy fire resist should raise effective DPS: base={} cursed={}",
        eff_base.dps,
        eff_cursed.dps,
    );
    assert_eq!(
        eff_cursed.curse_slots,
        vec!["Elemental Weakness".to_string()]
    );

    // Panel-mode anchor: the hex is skipped at :2289's gate
    // (mode_effective=false) → attaching a curse gem leaves every output value unchanged.
    let panel_base = calc(&base_build, false);
    let panel_cursed = calc(&cursed_build, false);
    assert_eq!(
        panel_cursed.dps, panel_base.dps,
        "panel-mode DPS is unchanged value-for-value"
    );
    assert_eq!(panel_cursed.life, panel_base.life);
    assert_eq!(panel_cursed.fire_resistance, panel_base.fire_resistance);
    assert!(
        panel_cursed.curse_slots.is_empty(),
        "in panel mode, hexes don't occupy a slot"
    );
}

/// B4 end to end (existing consumer = Channelling): a Channel main skill
/// (Bonestorm, cast 0.125s) + 5000% cast speed → the rate far exceeds the
/// server tick cap (~30.3/s), but B4 auto-sets Channelling based on
/// SkillType.Channel (vendor :264-266) → channelled skills are exempt from
/// the tick cap (same convention as offence::apply_server_tick_cap / skill_use_time).
/// Contrast against a non-Channel spell (Fireball, cast 1.2s) with the same cast speed, which does get capped.
#[test]
fn channel_main_skill_sets_channelling_condition() {
    let data = repo_data();
    let mk = |skill: &str| {
        Build::new()
            .with_character(CharacterIdentity {
                level: 90,
                class_name: "Witch".into(),
                ascendancy_name: String::new(),
            })
            .add_socket_group(SocketGroup::new().with_gem_skill(skill, 20))
            .with_main_socket_group(1)
    };
    let opts = DataOrchestratorOptions {
        inject_character_base: true,
        extra_modifier_texts: vec!["5000% increased Cast Speed".into()],
        ..Default::default()
    };
    let server_cap = 1.0 / 0.033; // ≈ 30.3/s (game_constants server_tick_seconds)

    let channel = calculate_with_data(&mk("BonestormPlayer"), &data, &opts).expect("calc");
    let channel_sut = channel.skill_use_time.expect("skill_use_time filled");
    assert!(
        !channel_sut.capped_by_server_tick && channel.effective_action_rate > server_cap,
        "a Channel main skill should auto-set Channelling (exempt from the tick cap): rate={} capped={}",
        channel.effective_action_rate,
        channel_sut.capped_by_server_tick
    );

    let spell = calculate_with_data(&mk("FireballPlayer"), &data, &opts).expect("calc");
    let spell_sut = spell.skill_use_time.expect("skill_use_time filled");
    assert!(
        spell_sut.capped_by_server_tick && spell.effective_action_rate <= server_cap + 1e-9,
        "a non-Channel spell doesn't set Channelling (the tick cap applies): rate={} capped={}",
        spell.effective_action_rate,
        spell_sut.capped_by_server_tick
    );
}

// Build-layer wiring for the trigger chain (findings 03-01/03-02/03-06)

/// A built-in triggered main skill (`ElementalStormPlayer`: Spell/Damage, cd
/// 3s, Triggered/InbuiltTrigger) → the orchestrator injects the trigger
/// cooldown → perform's fill_trigger writes a non-placeholder
/// trigger_rate_cap / skill_trigger_rate (cd 3s → cap ≈ 1/3.003 ≈ 0.333/s).
#[test]
fn inbuilt_trigger_skill_fills_trigger_rate_cap() {
    let data = repo_data();
    let build = Build::new()
        .with_character(CharacterIdentity {
            level: 80,
            class_name: "Sorceress".into(),
            ascendancy_name: String::new(),
        })
        .add_socket_group(SocketGroup::new().with_gem_skill("ElementalStormPlayer", 20))
        .with_main_socket_group(1);

    let opts = DataOrchestratorOptions {
        inject_character_base: true,
        ..Default::default()
    };
    let out = calculate_with_data(&build, &data, &opts).expect("trigger calc");

    // cd 3s → cap = 1/ceil_tick(3.0) ≈ 0.333/s.
    assert!(
        out.trigger_rate_cap > 0.0,
        "a built-in trigger should write a non-zero trigger_rate_cap, got {}",
        out.trigger_rate_cap
    );
    assert!(
        (out.trigger_rate_cap - 0.333).abs() < 0.05,
        "a 3s cd trigger cap should be ≈0.333/s, got {}",
        out.trigger_rate_cap
    );
    assert!(
        out.skill_trigger_rate > 0.0,
        "skill_trigger_rate should not be the placeholder 0, got {}",
        out.skill_trigger_rate
    );
}

/// The skill that fills the gem attacking twice as fast fills it twice as
/// often: the source's rate is its calculated one, not its base one.
#[test]
fn coc_directional_attack_speed_raises_trigger_rate() {
    let data = repo_data();
    let mk_build = || {
        Build::new()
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
            .with_main_socket_group(1)
    };
    let base_out = calculate_with_data(&mk_build(), &data, &DataOrchestratorOptions::default())
        .expect("coc base");
    let fast_opts = DataOrchestratorOptions {
        extra_modifier_texts: vec!["100% increased Attack Speed".to_string()],
        ..Default::default()
    };
    let fast_out = calculate_with_data(&mk_build(), &data, &fast_opts).expect("coc fast");
    assert!(
        fast_out.skill_trigger_rate > base_out.skill_trigger_rate * 1.5,
        "+100% attack speed should nearly double the trigger rate: {} → {}",
        base_out.skill_trigger_rate,
        fast_out.skill_trigger_rate
    );
}

#[test]
fn loads_repo_data_domains() {
    let bd = repo_data();
    assert!(bd.degraded.is_empty(), "{:?}", bd.degraded);
    assert!(!bd.passive_nodes.is_empty(), "passive nodes loaded");
    assert!(!bd.skill_gems.is_empty(), "skill gems loaded");
    assert!(!bd.class_attributes.is_empty(), "class attrs loaded");
}

#[test]
fn resolves_known_class_attributes() {
    let bd = repo_data();
    let ranger = bd.class_attributes("Ranger").expect("Ranger present");
    // Ranger starting attributes: 7 str / 15 dex / 7 int (passive_tree_meta).
    assert_eq!(ranger.dexterity, 15);
    assert!(bd.class_attributes("NoSuchClass").is_none());
}

/// Gem → effect links get merged into SkillGemDef via overlay/gem_effects.json,
/// and the meta-expansion index (gem_effects) is built keyed by primary effect id.
#[test]
fn gem_effect_links_loaded_from_overlay() {
    let bd = repo_data();
    let ice = bd
        .skill_gems
        .get("Metadata/Items/Gems/SkillGemIceNova")
        .expect("IceNova gem present");
    assert_eq!(ice.granted_effect_id.as_deref(), Some("IceNovaPlayer"));
    // The meta-expansion index is queryable by primary effect id (GemSkillRef.skill_id = the primary effect id).
    assert!(bd.gem_effects.contains_key("IceNovaPlayer"));
    // Additional granted-effect foreign key (18-G5): the Blasphemy gem's primary
    // effect BlasphemyPlayer carries SupportBlasphemyPlayer alongside it (vendor
    // Gems.lua's additionalGrantedEffectId1).
    let blasphemy = bd.gem_effects.get("BlasphemyPlayer").expect("Blasphemy");
    assert_eq!(
        blasphemy.additional_granted_effect_ids,
        ["SupportBlasphemyPlayer"]
    );
}
