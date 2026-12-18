//! Integration and parity tests for the shared Rust planner engine (`pobr_build::planner`
//! and `pobr_build::api::planner`) against real PoE2 game data and reference builds.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::OnceLock;

use pobr_build::BuildData;
use pobr_build::api::planner::{PlanRequest, PlanResponse, plan, plan_json, plan_with_game};
use pobr_build::api::request::{CalculateBuildRequest, JewelInput};
use pobr_build::planner::compare::{CompareBuildsRequest, ConfigBasis};
use pobr_build::planner::config::ResolveConfigRequest;
use pobr_build::planner::equipment::EquipmentCandidate;
use pobr_build::planner::jewel_passive::JewelPassiveCandidate;
use pobr_build::planner::objective::{Objective, SoftMinimum, StatConstraint};
use pobr_build::planner::passive::PassivePlanMode;
use pobr_build::planner::trade::{
    GemTradeFilter, PositionAnalysis, TradeOptimizationResult, TradeQueryOptions, TradeRealm,
    TradeStatTemplate, WeightedStat,
};
use pobr_gamedata::{GameData, current_data_dir};
use serde_json::{Value, json};

const ICE_SHOT: &str = "user-2026-12-14-shadow-assassin-ice-shot-0ddd08bf0789";
const FROST_BOMB: &str = "user-2026-12-14-duelist-knight-frost-bomb-19843ddc0937";

struct SharedData {
    game: GameData,
    build: BuildData,
}

fn shared_data() -> &'static SharedData {
    static DATA: OnceLock<SharedData> = OnceLock::new();
    DATA.get_or_init(|| {
        let game = GameData::new(current_data_dir());
        let build = BuildData::load(&game)
            .expect("load active game data (run `mise run data:prepare` first)");
        SharedData { game, build }
    })
}

fn ref_build_code(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/reference-builds/current/builds")
        .join(name)
        .join("code.txt");
    std::fs::read_to_string(&path)
        .unwrap_or_else(|err| panic!("{}: {err}", path.display()))
        .trim()
        .to_owned()
}

fn ref_request(name: &str) -> CalculateBuildRequest {
    CalculateBuildRequest {
        pob_code: ref_build_code(name),
        ..Default::default()
    }
}

#[test]
fn plan_optimize_supports_and_compare_supports_real_data_deterministic() {
    let data = shared_data();
    let req = PlanRequest::OptimizeSupports {
        request: ref_request(ICE_SHOT),
        group_index: None,
        capacity: Some(3),
        objective: Some(Objective::default()),
        objective_preset: None,
        include_lineage: true,
        excluded_skill_ids: Vec::new(),
        catalog: None,
    };
    let first = plan_with_game(&data.build, Some(&data.game), &req, str::to_owned)
        .expect("optimize_supports first run");
    let second = plan_with_game(&data.build, Some(&data.game), &req, str::to_owned)
        .expect("optimize_supports second run");

    let (PlanResponse::OptimizeSupports(r1), PlanResponse::OptimizeSupports(r2)) = (first, second)
    else {
        panic!("unexpected response variant");
    };
    assert_eq!(
        r1.plans, r2.plans,
        "support optimization must be deterministic"
    );
    assert!(!r1.plans.is_empty(), "expected non-empty support plans");
    assert!(r1.evaluated > 0);
    for plan_row in &r1.plans {
        assert!(plan_row.supports.len() <= 3);
        let unique: std::collections::BTreeSet<&str> = plan_row
            .supports
            .iter()
            .map(|gem| gem.skill_id.as_str())
            .collect();
        assert_eq!(
            unique.len(),
            plan_row.supports.len(),
            "no duplicate supports"
        );
    }

    // Exercise compare_supports on the first 3 discovered support skill IDs.
    let skill_ids: Vec<String> = r1.plans[0]
        .supports
        .iter()
        .take(3)
        .map(|gem| gem.skill_id.clone())
        .collect();
    if !skill_ids.is_empty() {
        let cmp_req = PlanRequest::CompareSupports {
            request: ref_request(ICE_SHOT),
            group_index: None,
            skill_ids: skill_ids.clone(),
            candidate_gems: None,
            damage_stat: None,
            baseline: None,
            catalog: None,
        };
        let PlanResponse::CompareSupports(cmp) =
            plan_with_game(&data.build, Some(&data.game), &cmp_req, str::to_owned)
                .expect("compare_supports")
        else {
            panic!("unexpected response variant");
        };
        assert_eq!(cmp.results.len(), skill_ids.len());
        assert!(cmp.baseline.stats.values().all(|value| value.is_finite()));
    }
}

#[test]
fn plan_passives_allocate_and_reallocate_real_data_deterministic() {
    let data = shared_data();
    let alloc_req = PlanRequest::PlanPassives {
        request: ref_request(ICE_SHOT),
        points: 2,
        mode: PassivePlanMode::Allocate,
        objective: Some(Objective::default()),
        objective_preset: None,
        exclusive_nodes: None,
        tree_effects: None,
    };
    let PlanResponse::PlanPassives(alloc1) =
        plan_with_game(&data.build, Some(&data.game), &alloc_req, str::to_owned)
            .expect("plan_passives allocate 1")
    else {
        panic!("unexpected variant");
    };
    let PlanResponse::PlanPassives(alloc2) =
        plan_with_game(&data.build, Some(&data.game), &alloc_req, str::to_owned)
            .expect("plan_passives allocate 2")
    else {
        panic!("unexpected variant");
    };
    assert_eq!(
        alloc1.plans, alloc2.plans,
        "passive allocation must be deterministic"
    );
    assert!(!alloc1.plans.is_empty(), "expected passive upgrade plans");
    assert!(alloc1.evaluated > 0);
    for row in &alloc1.plans {
        assert!(!row.allocate.is_empty() && row.allocate.len() <= 2);
        assert!(row.deallocate.is_empty());
    }

    // ICE_SHOT carries weapon-set exclusive passives, so Reallocate safely refuses refunds
    // while clearing exclusive_nodes exercises full refundable branch search on real data.
    let realloc_req = PlanRequest::PlanPassives {
        request: ref_request(ICE_SHOT),
        points: 2,
        mode: PassivePlanMode::Reallocate,
        objective: Some(Objective::default()),
        objective_preset: None,
        exclusive_nodes: Some(Vec::new()),
        tree_effects: None,
    };
    let PlanResponse::PlanPassives(realloc) =
        plan_with_game(&data.build, Some(&data.game), &realloc_req, str::to_owned)
            .expect("plan_passives reallocate")
    else {
        panic!("unexpected variant");
    };
    assert!(
        realloc.evaluated > 0,
        "expected refundable branches evaluated"
    );
    for row in &realloc.plans {
        assert!(row.allocate.len() <= 2);
        assert!(!row.deallocate.is_empty() && row.deallocate.len() <= 2);
    }
}

#[test]
fn plan_jewel_passives_socket_routing_and_diagnostics_real_data() {
    let data = shared_data();
    let base_req = ref_request(ICE_SHOT);

    // Find a jewel socket already allocated on the build's tree.
    let state = pobr_build::planner::compare::materialize_compare_state(&base_req, &data.build)
        .expect("materialize");
    let target_socket = state
        .jewels
        .first()
        .map(|j| j.socket_node)
        .or_else(|| {
            state.allocated_nodes.iter().copied().find(|id| {
                data.build
                    .passive_nodes
                    .get(id)
                    .is_some_and(|n| n.kind == pobr_data::catalog::PassiveNodeKind::JewelSocket)
            })
        })
        .expect("reference build should have an allocated jewel socket");

    let candidate_jewel = "Rarity: RARE\nTest Emerald\nEmerald\nItem Level: 80\nImplicits: 0\n15% increased Attack Damage\n10% increased Critical Hit Chance";
    let candidates = vec![
        JewelPassiveCandidate {
            id: "valid-emerald".into(),
            label: "Test Emerald".into(),
            jewel: JewelInput {
                socket_node: target_socket,
                text: candidate_jewel.into(),
                timeless_choices: BTreeMap::new(),
            },
        },
        JewelPassiveCandidate {
            id: "bad-socket".into(),
            label: "Invalid Socket".into(),
            jewel: JewelInput {
                socket_node: 999_999,
                text: candidate_jewel.into(),
                timeless_choices: BTreeMap::new(),
            },
        },
    ];

    // Confirm weapon-exclusive passives on ICE_SHOT are explicitly rejected unless absent.
    let blocked_req = PlanRequest::PlanJewelPassives {
        request: base_req.clone(),
        candidates: candidates.clone(),
        points: 1,
        mode: PassivePlanMode::Allocate,
        objective: Some(Objective::default()),
        objective_preset: None,
        exclusive_nodes: None,
        catalog: None,
    };
    let blocked_err = plan_with_game(&data.build, Some(&data.game), &blocked_req, str::to_owned)
        .expect_err("weapon-exclusive passives must be rejected by joint jewel planner");
    assert_eq!(blocked_err.code, "bad_request");

    let req = PlanRequest::PlanJewelPassives {
        request: base_req,
        candidates,
        points: 1,
        mode: PassivePlanMode::Allocate,
        objective: Some(Objective::default()),
        objective_preset: None,
        exclusive_nodes: Some(Vec::new()),
        catalog: None,
    };

    let PlanResponse::PlanJewelPassives(r1) =
        plan_with_game(&data.build, Some(&data.game), &req, str::to_owned)
            .expect("plan_jewel_passives 1")
    else {
        panic!("unexpected variant");
    };
    let PlanResponse::PlanJewelPassives(r2) =
        plan_with_game(&data.build, Some(&data.game), &req, str::to_owned)
            .expect("plan_jewel_passives 2")
    else {
        panic!("unexpected variant");
    };
    assert_eq!(
        r1.plans, r2.plans,
        "jewel passive planning must be deterministic"
    );
    assert!(
        !r1.plans.is_empty(),
        "expected at least one jewel passive plan"
    );
    assert!(
        r1.diagnostics.iter().any(|d| d.contains("Invalid Socket")),
        "expected diagnostic for unreachable/invalid socket: {:?}",
        r1.diagnostics
    );
}

#[test]
fn plan_equipment_and_fit_equipment_real_data() {
    let data = shared_data();
    let ring_a = "Rarity: RARE\nDoom Loop\nRuby Ring\nItem Level: 80\nImplicits: 1\n+30% to Fire Resistance\n+85 to maximum Life\n+40% to Cold Resistance\n+35% to Lightning Resistance";
    let amulet_b = "Rarity: RARE\nSolar Pendant\nSolar Amulet\nItem Level: 80\nImplicits: 1\n+15 to Spirit\n+90 to maximum Life\n+25 to all Attributes";

    let fit_req = PlanRequest::FitEquipment {
        request: ref_request(ICE_SHOT),
        raw: ring_a.into(),
        slots: vec!["ring1".into(), "ring2".into(), "helmet".into()],
        before: None,
        catalog: None,
    };
    let PlanResponse::FitEquipment(fit) =
        plan_with_game(&data.build, Some(&data.game), &fit_req, str::to_owned)
            .expect("fit_equipment")
    else {
        panic!("unexpected variant");
    };
    assert_eq!(fit.positions.len(), 2, "ring fits ring1 and ring2 only");
    assert!(
        fit.positions
            .iter()
            .all(|p| p.slot == "ring1" || p.slot == "ring2"),
        "helmet is excluded as non-ring slot"
    );

    let wrong_slot_err = plan_with_game(
        &data.build,
        Some(&data.game),
        &PlanRequest::FitEquipment {
            request: ref_request(ICE_SHOT),
            raw: ring_a.into(),
            slots: vec!["helmet".into()],
            before: None,
            catalog: None,
        },
        str::to_owned,
    )
    .expect_err("ring must fail when only helmet slot is requested");
    assert_eq!(wrong_slot_err.code, "bad_request");

    // Weapon-pair guard rejects equipping a Shield into weapon2 alongside ICE_SHOT's Bow.
    let shield_text = "Rarity: RARE\nTest Buckler\nWooden Buckler\nItem Level: 80\nImplicits: 0\n+50 to maximum Life";
    let pair_err = plan_with_game(
        &data.build,
        Some(&data.game),
        &PlanRequest::FitEquipment {
            request: ref_request(ICE_SHOT),
            raw: shield_text.into(),
            slots: vec!["weapon2".into()],
            before: None,
            catalog: None,
        },
        str::to_owned,
    )
    .expect_err("buckler cannot pair with a bow in weapon2");
    assert_eq!(pair_err.code, "bad_request");

    let plan_req = PlanRequest::PlanEquipment {
        request: ref_request(ICE_SHOT),
        candidates: vec![
            EquipmentCandidate {
                id: "cand-ring".into(),
                item_id: "item-ring".into(),
                slot: "ring1".into(),
                label: "Doom Loop".into(),
                text: ring_a.into(),
            },
            EquipmentCandidate {
                id: "cand-amulet".into(),
                item_id: "item-amulet".into(),
                slot: "amulet".into(),
                label: "Solar Pendant".into(),
                text: amulet_b.into(),
            },
        ],
        max_replacements: Some(2),
        objective: Some(Objective {
            stat: "Life".into(),
            ..Default::default()
        }),
        objective_preset: None,
        catalog: None,
    };
    let PlanResponse::PlanEquipment(eq1) =
        plan_with_game(&data.build, Some(&data.game), &plan_req, str::to_owned)
            .expect("plan_equipment 1")
    else {
        panic!("unexpected variant");
    };
    let PlanResponse::PlanEquipment(eq2) =
        plan_with_game(&data.build, Some(&data.game), &plan_req, str::to_owned)
            .expect("plan_equipment 2")
    else {
        panic!("unexpected variant");
    };
    assert_eq!(
        eq1.plans, eq2.plans,
        "equipment planner must be deterministic"
    );
    assert!(!eq1.plans.is_empty());
    assert!(eq1.evaluated > 0);
}

#[test]
fn plan_trade_weights_affixes_score_priority_gems_and_urls_real_data() {
    let data = shared_data();
    let weights_req = PlanRequest::TradeWeights {
        request: ref_request(ICE_SHOT),
        slot: "ring1".into(),
        category: None,
        item_level: Some(80),
        objective: Some(Objective::default()),
        objective_preset: None,
        max_evaluations: Some(96),
        catalog: None,
    };
    let PlanResponse::TradeWeights(w1) =
        plan_with_game(&data.build, Some(&data.game), &weights_req, str::to_owned)
            .expect("trade_weights 1")
    else {
        panic!("unexpected variant");
    };
    let PlanResponse::TradeWeights(w2) =
        plan_with_game(&data.build, Some(&data.game), &weights_req, str::to_owned)
            .expect("trade_weights 2")
    else {
        panic!("unexpected variant");
    };
    assert_eq!(
        w1.weighted, w2.weighted,
        "trade weights must be deterministic"
    );
    assert!(
        !w1.weighted.is_empty(),
        "expected non-empty affix weights on ring1"
    );
    assert!(
        w1.combinations.is_empty(),
        "trade_weights should not run combination search"
    );

    let opt_req = PlanRequest::OptimizeTradeAffixes {
        request: ref_request(ICE_SHOT),
        slot: "ring1".into(),
        category: None,
        item_level: Some(80),
        objective: Some(Objective::default()),
        objective_preset: None,
        max_evaluations: Some(512),
        beam_width: Some(4),
        combinations: true,
        catalog: None,
    };
    let PlanResponse::OptimizeTradeAffixes(opt) =
        plan_with_game(&data.build, Some(&data.game), &opt_req, str::to_owned)
            .expect("optimize_trade_affixes")
    else {
        panic!("unexpected variant");
    };
    assert!(
        !opt.combinations.is_empty(),
        "expected reference combinations"
    );

    // Score two candidate rings against the computed weights.
    let top_weighted: Vec<WeightedStat> = w1
        .weighted
        .iter()
        .take(8)
        .map(|row| row.weighted.clone())
        .collect();
    let weak_ring =
        "Rarity: RARE\nWeak Ring\nRuby Ring\nItem Level: 80\nImplicits: 0\n+5 to maximum Life";
    let strong_ring = format!(
        "Rarity: RARE\nStrong Ring\nRuby Ring\nItem Level: 80\nImplicits: 0\n{}",
        top_weighted[0].template.line
    );
    let score_req = PlanRequest::ScoreTradeItems {
        items: vec![weak_ring.into(), strong_ring],
        weighted: top_weighted.clone(),
        templates: None,
        catalog: None,
    };
    let PlanResponse::ScoreTradeItems { scores } =
        plan_with_game(&data.build, Some(&data.game), &score_req, str::to_owned)
            .expect("score_trade_items")
    else {
        panic!("unexpected variant");
    };
    assert_eq!(scores.len(), 2);
    assert!(
        scores[1].score >= scores[0].score,
        "ring with top weighted affix should score >= weak ring: {:?} vs {:?}",
        scores[1].score,
        scores[0].score
    );

    // Build trade URLs (equipment + gem).
    let url_req = PlanRequest::BuildTradeUrl {
        league: "Dawn of the Hunt".into(),
        weighted: vec![WeightedStat {
            template: TradeStatTemplate {
                id: "explicit.stat_3299347043".into(),
                line: "+80 to maximum Life".into(),
                value: 80.0,
                ..Default::default()
            },
            weight: 1.5,
        }],
        options: TradeQueryOptions {
            realm: TradeRealm::Intl,
            category: "accessory.ring".into(),
            ..Default::default()
        },
    };
    let PlanResponse::BuildTradeUrl { url, query } =
        plan(&data.build, &url_req).expect("build_trade_url")
    else {
        panic!("unexpected variant");
    };
    assert!(
        url.starts_with("https://www.pathofexile.com/trade2/search/poe2/Dawn%20of%20the%20Hunt?q=")
    );
    assert_eq!(
        query["query"]["filters"]["type_filters"]["filters"]["category"]["option"],
        "accessory.ring"
    );

    let gem_url_req = PlanRequest::BuildGemTradeUrl {
        league: "Standard".into(),
        gem: GemTradeFilter {
            name: "Ice Shot".into(),
            level: 20,
            quality: 20,
        },
        options: TradeQueryOptions {
            category: "gem.activegem".into(),
            realm: TradeRealm::Cn,
            ..Default::default()
        },
    };
    let PlanResponse::BuildGemTradeUrl { url: gem_url } =
        plan(&data.build, &gem_url_req).expect("build_gem_trade_url")
    else {
        panic!("unexpected variant");
    };
    assert!(gem_url.starts_with("https://poe.game.qq.com/trade2/search/poe2/Standard?q="));
    assert_eq!(
        plan(
            &data.build,
            &PlanRequest::BuildGemTradeUrl {
                league: "Standard".into(),
                gem: GemTradeFilter {
                    name: "Ice Shot".into(),
                    level: 20,
                    quality: 20,
                },
                options: TradeQueryOptions::default(),
            }
        )
        .expect_err("missing category must fail")
        .code,
        "bad_request"
    );

    // Trade priority ranking (soft minimum beats raw DPS gain).
    let mut analyses = BTreeMap::new();
    analyses.insert(
        "amulet".into(),
        PositionAnalysis {
            category: Some("accessory.amulet".into()),
            weights: Some(TradeOptimizationResult {
                baseline: BTreeMap::from([("TotalDPS".into(), 100.0), ("FireResist".into(), 50.0)]),
                combinations: vec![pobr_build::planner::trade::TradeCombination {
                    mods: Vec::new(),
                    text: String::new(),
                    stats: BTreeMap::from([
                        ("TotalDPS".into(), 500.0),
                        ("FireResist".into(), 50.0),
                    ]),
                    score: 500.0,
                }],
                ..Default::default()
            }),
            ..Default::default()
        },
    );
    analyses.insert(
        "ring1".into(),
        PositionAnalysis {
            category: Some("accessory.ring".into()),
            weights: Some(TradeOptimizationResult {
                baseline: BTreeMap::from([("TotalDPS".into(), 100.0), ("FireResist".into(), 50.0)]),
                combinations: vec![pobr_build::planner::trade::TradeCombination {
                    mods: Vec::new(),
                    text: String::new(),
                    stats: BTreeMap::from([
                        ("TotalDPS".into(), 120.0),
                        ("FireResist".into(), 75.0),
                    ]),
                    score: 120.0,
                }],
                ..Default::default()
            }),
            ..Default::default()
        },
    );
    let prio_req = PlanRequest::TradePriority {
        results: Some(analyses),
        request: None,
        slots: Vec::new(),
        objective: Some(Objective {
            stat: "TotalDPS".into(),
            soft_minimums: vec![SoftMinimum {
                stat: "FireResist".into(),
                min: 75.0,
            }],
            constraints: vec![StatConstraint {
                stat: "TotalDPS".into(),
                min: Some(100.0),
                max: None,
            }],
            ..Default::default()
        }),
        objective_preset: None,
        damage_stat: None,
        max_evaluations_per_slot: None,
        catalog: None,
    };
    let PlanResponse::TradePriority { positions, .. } =
        plan(&data.build, &prio_req).expect("trade_priority")
    else {
        panic!("unexpected variant");
    };
    assert_eq!(
        positions[0].slot, "ring1",
        "soft minimum resolution outranks raw DPS gain"
    );
    assert_eq!(positions[0].deficit, 0.0);
}

#[test]
fn plan_gem_upgrades_real_data() {
    let data = shared_data();
    // Gem upgrade planning on real build.
    let gem_req = PlanRequest::PlanGemUpgrades {
        request: ref_request(ICE_SHOT),
        group_index: None,
        objective: Some(Objective::default()),
        objective_preset: None,
        catalog: None,
    };
    let PlanResponse::PlanGemUpgrades { plans } =
        plan_with_game(&data.build, Some(&data.game), &gem_req, str::to_owned)
            .expect("plan_gem_upgrades")
    else {
        panic!("unexpected variant");
    };
    assert!(
        !plans.is_empty(),
        "expected gem upgrade plans on real build"
    );
}

#[test]
fn plan_compare_builds_own_vs_a_basis_and_structural_diff_real_data() {
    let data = shared_data();
    let req_a = CalculateBuildRequest {
        enemy_tier: Some("boss".into()),
        ..ref_request(ICE_SHOT)
    };
    let req_b = CalculateBuildRequest {
        enemy_tier: Some("uber".into()),
        config_inputs: BTreeMap::from([("conditionEnemyShocked".into(), json!(true))]),
        extra_modifiers: vec!["+250 to maximum Life".into()],
        ..ref_request(ICE_SHOT)
    };

    let own_req = PlanRequest::CompareBuilds(Box::new(CompareBuildsRequest {
        a: req_a.clone(),
        b: req_b.clone(),
        basis: ConfigBasis::Own,
        include_structural_diff: true,
    }));
    let PlanResponse::CompareBuilds(own) =
        plan_with_game(&data.build, Some(&data.game), &own_req, str::to_owned)
            .expect("compare_builds own")
    else {
        panic!("unexpected variant");
    };
    let own_life = own.stats.iter().find(|s| s.id == "Life").unwrap();
    assert!(
        own_life.delta.unwrap() > 200.0,
        "extra +250 Life applies under own basis"
    );
    let structural = own.structural.as_ref().expect("structural diff");
    assert!(
        structural
            .config
            .iter()
            .any(|d| d.key == "conditionEnemyShocked"),
        "config diff should detect conditionEnemyShocked"
    );

    let basis_a_req = PlanRequest::CompareBuilds(Box::new(CompareBuildsRequest {
        a: req_a,
        b: req_b,
        basis: ConfigBasis::A,
        include_structural_diff: true,
    }));
    let PlanResponse::CompareBuilds(shared) =
        plan_with_game(&data.build, Some(&data.game), &basis_a_req, str::to_owned)
            .expect("compare_builds basis a")
    else {
        panic!("unexpected variant");
    };
    let shared_life = shared.stats.iter().find(|s| s.id == "Life").unwrap();
    assert_eq!(
        shared_life.delta,
        Some(0.0),
        "basis A overrides B's extra_modifiers/config/enemy_tier with A's"
    );
    assert!(!shared_life.changed);
}

#[test]
fn plan_craft_base_text_and_edit_item_lines_real_data() {
    let data = shared_data();
    let craft_req = PlanRequest::CraftBaseText {
        base: None,
        base_name: Some("Ruby Ring".into()),
        rarity: "RARE".into(),
        item_level: 82,
        quality: 0,
        catalog: None,
    };
    let PlanResponse::CraftBaseText { text } =
        plan_with_game(&data.build, Some(&data.game), &craft_req, str::to_owned)
            .expect("craft_base_text")
    else {
        panic!("unexpected variant");
    };
    assert!(text.starts_with("Rarity: RARE\nRuby Ring\nRuby Ring\nItem Level: 82\n"));

    let item_text = "Rarity: RARE\r\nRuby Ring\r\nRuby Ring\r\nItem Level: 82\r\nImplicits: 1\r\n+25% to Fire Resistance\r\n{crafted}+60 to maximum Life\r\n+30% to Cold Resistance";
    let edit_req = PlanRequest::EditItemLines {
        text: item_text.into(),
        rows: None,
        edits: BTreeMap::from([(6, Some("+80 to maximum Life".into())), (7, None)]),
        added: vec!["+35% to Lightning Resistance".into()],
    };
    let PlanResponse::EditItemLines { text: edited, rows } =
        plan(&data.build, &edit_req).expect("edit_item_lines")
    else {
        panic!("unexpected variant");
    };
    assert!(edited.contains("{crafted}+80 to maximum Life\r\n"));
    assert!(!edited.contains("Cold Resistance"));
    assert!(edited.ends_with("+35% to Lightning Resistance"));
    assert!(!rows.is_empty());
}

#[test]
fn plan_resolve_config_visibility_and_enemy_presets_real_data() {
    let data = shared_data();
    let req = PlanRequest::ResolveConfig(Box::new(ResolveConfigRequest {
        request: Some(ref_request(FROST_BOMB)),
        all_options: false,
        ..Default::default()
    }));
    let PlanResponse::ResolveConfig(res) =
        plan_with_game(&data.build, Some(&data.game), &req, str::to_owned).expect("resolve_config")
    else {
        panic!("unexpected variant");
    };
    assert_eq!(res.enemy_tier, "pinnacle");
    assert_eq!(
        res.inherited_enemy_values.get("enemyFireResist"),
        Some(&50.0)
    );
    assert!(res.config_context.is_some());
    assert!(!res.options.is_empty());

    // Excluded game-relevance control is hidden on audited data version.
    if let Some(brand) = res.options.iter().find(|o| o.var == "ActiveBrands") {
        assert!(!brand.exists_in_game);
        assert!(!brand.visible);
    }

    // Different data version keeps audited exclusions visible.
    let other_ver = PlanRequest::ResolveConfig(Box::new(ResolveConfigRequest {
        request: Some(ref_request(FROST_BOMB)),
        data_version: Some("0.99.0".into()),
        all_options: true,
        ..Default::default()
    }));
    let PlanResponse::ResolveConfig(res_other) =
        plan_with_game(&data.build, Some(&data.game), &other_ver, str::to_owned)
            .expect("resolve_config other version")
    else {
        panic!("unexpected variant");
    };
    if let Some(brand) = res_other.options.iter().find(|o| o.var == "ActiveBrands") {
        assert!(brand.exists_in_game);
        assert!(brand.visible);
    }
}

#[test]
fn plan_json_direct_and_error_envelopes() {
    let data = shared_data();
    let bad: Value =
        serde_json::from_str(&plan_json(&data.build, "{bad json")).expect("error json");
    assert_eq!(bad["code"], "bad_request");

    let unknown_kind: Value =
        serde_json::from_str(&plan_json(&data.build, r#"{"kind":"nonexistent"}"#))
            .expect("unknown kind error json");
    assert_eq!(unknown_kind["code"], "bad_request");

    // Works directly on BuildData without GameData via plan_json!
    let craft_json = plan_json(
        &data.build,
        &serde_json::to_string(&json!({
            "kind": "craft_base_text",
            "base_name": "Ruby Ring",
            "rarity": "RARE",
            "item_level": 80,
            "quality": 0
        }))
        .unwrap(),
    );
    let crafted: Value = serde_json::from_str(&craft_json).expect("crafted json");
    assert_eq!(crafted["kind"], "craft_base_text");
    assert!(
        crafted["text"]
            .as_str()
            .unwrap()
            .contains("Rarity: RARE\nRuby Ring\nRuby Ring")
    );
}
