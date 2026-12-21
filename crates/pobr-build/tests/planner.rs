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
fn optimize_supports_excludes_unmodelled_resource_loss_on_trap_payload() {
    let data = shared_data();
    let xml = r#"<PathOfBuilding2>
<Build level="80" className="Shadow" ascendClassName="Infiltrator" mainSocketGroup="1"/>
<Skills><Skill enabled="true" mainActiveSkill="1"><Gem skillId="PoisonTrapThrowPlayer" level="1" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Basket Trap
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
<Tree activeSpec="1"><Spec treeVersion="1_0" nodes=""/></Tree>
</PathOfBuilding2>"#;
    let req = PlanRequest::OptimizeSupports {
        request: CalculateBuildRequest {
            pob_code: pobr_build::encode_pob_code(xml).unwrap(),
            ..Default::default()
        },
        group_index: None,
        capacity: Some(1),
        objective: None,
        objective_preset: None,
        include_lineage: true,
        excluded_skill_ids: Vec::new(),
        catalog: None,
    };
    let PlanResponse::OptimizeSupports(result) =
        plan_with_game(&data.build, Some(&data.game), &req, str::to_owned).unwrap()
    else {
        panic!("unexpected response variant");
    };
    let support = "SupportAtzirisImpatiencePlayer";
    assert!(
        result
            .plans
            .iter()
            .all(|plan| plan.supports.iter().all(|gem| gem.skill_id != support))
    );
    assert!(result.excluded.iter().any(|row| {
        row.supports.iter().any(|gem| gem.skill_id == support)
            && row
                .unsupported
                .iter()
                .any(|line| line.contains("lose_%_of_life_es_and_mana_when_skill_is_used"))
    }));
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

#[test]
fn planner_utf8_bounds_and_overflow_safety_regressions() {
    use pobr_build::planner::equipment::{charm_slot_cap, utility_slots_for};
    use pobr_build::planner::item_text::is_fractured_line;
    use pobr_build::planner::trade::{
        TradeStatTemplate, WeightedStat, line_value, score_equipment,
    };

    // #1: UTF-8 multi-byte chars must never panic on char boundary slicing.
    assert_eq!(line_value("+10% 火焰抗性"), Some(10.0));
    assert_eq!(line_value("Adds 5 to 15 火焰伤害"), Some(10.0));
    assert!(!is_fractured_line(None, "+20 最大生命"));
    assert!(is_fractured_line(None, "+20 最大生命 (已分裂)"));
    assert!(is_fractured_line(None, "+20 最大生命 (已分裂）"));
    assert!(is_fractured_line(None, "{fractured}+20 最大生命"));

    // #2: Out-of-bounds value_indices on zero-value stat lines must not panic.
    let template = TradeStatTemplate {
        id: "explicit.stat_cannot_freeze".into(),
        line: "Cannot be Frozen".into(),
        value: 1.0,
        value_indices: Some(vec![0, 5]),
        ..Default::default()
    };
    let item = "Rarity: RARE\nSafe Ring\nRuby Ring\nItem Level: 80\nImplicits: 0\nCannot be Frozen";
    let scored = score_equipment(
        item,
        &[WeightedStat {
            template: template.clone(),
            weight: 2.5,
        }],
        &[template],
    );
    assert!(scored.score.is_finite());

    // #3: Extreme or non-finite CharmSlotCap values must not overflow or wrap around.
    assert_eq!(charm_slot_cap(&[("CharmSlotCap".into(), Some(1e30))]), 8);
    assert_eq!(
        charm_slot_cap(&[("CharmSlotCap".into(), Some(f64::NAN))]),
        3
    );
    assert_eq!(
        charm_slot_cap(&[("CharmSlotCap".into(), Some(f64::INFINITY))]),
        3
    );
    assert_eq!(charm_slot_cap(&[("CharmSlotCap".into(), Some(-5.0))]), 0);
    assert_eq!(utility_slots_for(usize::MAX, &[]).len(), 8);

    // #17: Metadata flag stripping must not swallow real mod lines starting with "Corrupted",
    // while still ignoring the standalone "Corrupted" flag line itself.
    let cb_template = TradeStatTemplate {
        id: "implicit.stat_cb".into(),
        line: "Corrupted Blood cannot be inflicted on you".into(),
        value: 1.0,
        value_indices: Some(vec![]),
        ..Default::default()
    };
    let corrupted_item = "Rarity: RARE\nCorrupted Ring\nRuby Ring\nItem Level: 80\nImplicits: 1\nCorrupted Blood cannot be inflicted on you\nCorrupted";
    let cb_scored = score_equipment(
        corrupted_item,
        &[WeightedStat {
            template: cb_template.clone(),
            weight: 3.0,
        }],
        &[cb_template],
    );
    assert!(
        cb_scored.score > 0.0 && cb_scored.total_lines == 1 && cb_scored.matched_lines == 1,
        "Corrupted Blood mod line must score and standalone Corrupted flag must be ignored: {cb_scored:?}"
    );
}

#[test]
fn planner_trade_priority_scoping_and_catalog_synthesis_regressions() {
    let data = shared_data();

    // #12: Synthesized trade catalog maps PoE2 Shield/Flask/Charm bases and clears gems: None.
    let synth = pobr_build::planner::synthesize_trade_catalog(&data.build);
    assert!(
        synth.gems.is_none(),
        "synthesized catalog must leave gems: None so support family metadata is preserved"
    );
    let categories: std::collections::BTreeSet<&str> =
        synth.bases.iter().map(|b| b.category.as_str()).collect();
    for expected in [
        "armour.shield",
        "flask.life",
        "flask.mana",
        "flask.charm",
        "jewel",
    ] {
        assert!(
            categories.contains(expected),
            "synthesized catalog missing category {expected}; got {:?}",
            categories
        );
    }

    // #10: ScoreTradeItems without explicit templates scopes to the item's category so
    // global ring Evasion Rating (`explicit.stat_2144192055`) is not shadowed by local armour
    // Evasion Rating (`explicit.stat_53045048`).
    let catalog = pobr_build::planner::load_trade_catalog(&data.build, Some(&data.game), None)
        .expect("load real trade catalog");
    let ring_ev = pobr_build::planner::trade::category_affix_tiers(
        &catalog,
        "accessory.ring",
        u32::MAX,
        None,
    )
    .into_iter()
    .flat_map(|m| m.stats)
    .find(|t| t.line.ends_with("to Evasion Rating"))
    .expect("ring evasion rating template");
    let ring_item =
        "Rarity: RARE\nSwift Band\nRuby Ring\nItem Level: 80\nImplicits: 0\n+100 to Evasion Rating";
    let PlanResponse::ScoreTradeItems { scores } = plan_with_game(
        &data.build,
        Some(&data.game),
        &PlanRequest::ScoreTradeItems {
            items: vec![ring_item.into()],
            weighted: vec![WeightedStat {
                template: ring_ev,
                weight: 10.0,
            }],
            templates: None,
            catalog: None,
        },
        str::to_owned,
    )
    .expect("score_trade_items") else {
        panic!("unexpected response variant");
    };
    assert!(
        scores[0].score > 0.0,
        "ring Evasion Rating must score > 0 with category-scoped templates, got {:?}",
        scores[0]
    );

    // Newer PoE2 bases present in BuildData::base_items but absent from trade_catalog.bases
    // (such as `Chronal Sceptre`) must infer their exact weapon category instead of falling back
    // to the first weapon entry in trade_catalog (`weapon.flail`).
    let chronal_sceptre = "Rarity: RARE\nGlory Crusher\nChronal Sceptre\nItem Level: 67\nImplicits: 0\n+2 to Level of all Minion Skills";
    assert_eq!(
        pobr_build::api::planner::infer_slot_trade_category(&data.build, &catalog, chronal_sceptre),
        Some("weapon.sceptre")
    );

    // #9: TradePriority in live mode must run combinations so equipment slots appear in positions.
    let PlanResponse::TradePriority { positions, .. } = plan_with_game(
        &data.build,
        Some(&data.game),
        &PlanRequest::TradePriority {
            results: None,
            request: Some(ref_request(ICE_SHOT)),
            slots: vec!["ring1".into(), "gems".into()],
            objective: Some(Objective::default()),
            objective_preset: None,
            damage_stat: None,
            max_evaluations_per_slot: Some(48),
            catalog: None,
        },
        str::to_owned,
    )
    .expect("live trade_priority") else {
        panic!("unexpected response variant");
    };
    assert!(
        positions.iter().any(|p| p.slot == "ring1"),
        "live trade_priority must include ring1 position, got {:?}",
        positions.iter().map(|p| &p.slot).collect::<Vec<_>>()
    );
}

#[test]
fn planner_hydration_objective_config_and_validation_regressions() {
    use pobr_build::api::request::CharacterOverride;

    let data = shared_data();

    // #11: Custom objective stats (e.g. EnergyShield / Armour) must be collected during evaluation.
    let es_ring = "Rarity: RARE\nAegis Loop\nRuby Ring\nItem Level: 80\nImplicits: 0\n+120 to maximum Energy Shield";
    let PlanResponse::PlanEquipment(eq) = plan_with_game(
        &data.build,
        Some(&data.game),
        &PlanRequest::PlanEquipment {
            request: ref_request(ICE_SHOT),
            candidates: vec![EquipmentCandidate {
                id: "es-ring".into(),
                item_id: "es-ring".into(),
                slot: "ring1".into(),
                label: "Aegis Loop".into(),
                text: es_ring.into(),
            }],
            max_replacements: Some(1),
            objective: Some(Objective {
                stat: "EnergyShield".into(),
                ..Default::default()
            }),
            objective_preset: None,
            catalog: None,
        },
        str::to_owned,
    )
    .expect("plan_equipment EnergyShield") else {
        panic!("unexpected response variant");
    };
    assert!(
        eq.plans
            .iter()
            .any(|p| p.stats.get("EnergyShield").copied().unwrap_or(0.0) > 0.0),
        "EnergyShield must be collected in planner evaluation: {:?}",
        eq.plans
    );

    // #13: Partial CharacterOverride with pob_code must preserve the build's real level.
    let mut partial_char_req = ref_request(ICE_SHOT);
    partial_char_req.character = Some(CharacterOverride {
        level: None,
        class_name: None,
        ascendancy_name: Some("Deadeye".into()),
    });
    let PlanResponse::PlanPassives(passives) = plan_with_game(
        &data.build,
        Some(&data.game),
        &PlanRequest::PlanPassives {
            request: partial_char_req,
            points: 1,
            mode: PassivePlanMode::Allocate,
            objective: Some(Objective::default()),
            objective_preset: None,
            exclusive_nodes: None,
            tree_effects: None,
        },
        str::to_owned,
    )
    .expect("plan_passives with partial CharacterOverride") else {
        panic!("unexpected response variant");
    };
    assert!(
        passives.baseline.get("Life").copied().unwrap_or(0.0) > 500.0,
        "partial CharacterOverride must preserve build level instead of dropping to Lv1: {:?}",
        passives.baseline
    );

    // #14: CompareBuilds with ConfigBasis::A must isolate B's XML config & keep structural diff.
    let PlanResponse::CompareBuilds(cmp_ab) = plan_with_game(
        &data.build,
        Some(&data.game),
        &PlanRequest::CompareBuilds(Box::new(CompareBuildsRequest {
            a: ref_request(ICE_SHOT),
            b: ref_request(FROST_BOMB),
            basis: ConfigBasis::A,
            include_structural_diff: true,
        })),
        str::to_owned,
    )
    .expect("compare_builds ICE_SHOT vs FROST_BOMB basis A") else {
        panic!("unexpected response variant");
    };
    assert!(
        cmp_ab.structural.is_some(),
        "structural diff must still be reported under ConfigBasis::A"
    );

    // #15: ResolveConfig on bare pob_code keeps XML config and does not hide ActiveBrands on
    // unaudited future versions.
    let PlanResponse::ResolveConfig(future_cfg) = plan_with_game(
        &data.build,
        Some(&data.game),
        &PlanRequest::ResolveConfig(Box::new(ResolveConfigRequest {
            request: Some(ref_request(FROST_BOMB)),
            data_version: Some("1.0.99.0".into()),
            all_options: true,
            ..Default::default()
        })),
        str::to_owned,
    )
    .expect("resolve_config unaudited version") else {
        panic!("unexpected response variant");
    };
    if let Some(brand) = future_cfg.options.iter().find(|o| o.var == "ActiveBrands") {
        assert!(
            brand.exists_in_game,
            "ActiveBrands exclusion must only apply to the audited data version"
        );
    }

    // #16: CompareSupports skips unusable level == 0 supports on low-level characters.
    let mut lv1_req = ref_request(ICE_SHOT);
    lv1_req.character = Some(CharacterOverride {
        level: Some(1),
        class_name: None,
        ascendancy_name: None,
    });
    let high_lvl_support = data
        .build
        .skill_gems
        .values()
        .filter(|g| g.is_support && g.min_level_req > 30)
        .find_map(|g| {
            g.granted_effect_id
                .as_deref()
                .filter(|id| !id.is_empty())
                .map(str::to_owned)
        });
    if let Some(sup_id) = high_lvl_support {
        let PlanResponse::CompareSupports(cmp_lv1) = plan_with_game(
            &data.build,
            Some(&data.game),
            &PlanRequest::CompareSupports {
                request: lv1_req,
                group_index: None,
                skill_ids: vec![sup_id],
                candidate_gems: None,
                damage_stat: None,
                baseline: None,
                catalog: None,
            },
            str::to_owned,
        )
        .expect("compare_supports lv1") else {
            panic!("unexpected response variant");
        };
        assert!(
            cmp_lv1.results.is_empty(),
            "level 0 support candidate must be filtered out for Lv1 character"
        );
    }

    // #30: Out-of-range passive points must fail with bad_request instead of silently clamping.
    for invalid_points in [0usize, 99] {
        let err = plan_with_game(
            &data.build,
            Some(&data.game),
            &PlanRequest::PlanPassives {
                request: ref_request(ICE_SHOT),
                points: invalid_points,
                mode: PassivePlanMode::Allocate,
                objective: Some(Objective::default()),
                objective_preset: None,
                exclusive_nodes: None,
                tree_effects: None,
            },
            str::to_owned,
        )
        .expect_err("out-of-range passive points must return bad_request");
        assert_eq!(err.code, "bad_request");
    }

    // #17: Invalid slots must return a clean bad_request error (not silently succeed).
    for invalid_slot in ["Charm 99", "squire_ring1", "Jewel@bad"] {
        let err = plan_with_game(
            &data.build,
            Some(&data.game),
            &PlanRequest::TradeWeights {
                request: ref_request(ICE_SHOT),
                slot: invalid_slot.into(),
                category: None,
                item_level: Some(80),
                objective: Some(Objective::default()),
                objective_preset: None,
                max_evaluations: Some(16),
                catalog: None,
            },
            str::to_owned,
        )
        .expect_err("invalid trade slot must fail");
        assert_eq!(
            err.code, "bad_request",
            "expected bad_request for slot {invalid_slot}, got {err:?}"
        );
    }
}

#[test]
fn minion_sub_skill_supports_pass_group_gate_and_support_optimizer_real_data() {
    use pobr_build::api::request::{CharacterOverride, GemInput, SocketGroupInput};
    use pobr_build::planner::load_trade_catalog;
    use pobr_build::planner::support::{build_support_catalog, eligible_supports_with_data};
    use pobr_build::support::support_group_compatible;

    let data = shared_data();
    let check_group = |active: &str, minion: Option<&str>, support: &str| {
        let mut group = pobr_build::SocketGroup::new()
            .with_gem_skill(active, 20)
            .with_gem_skill(support, 20);
        group.gem_skills[0].minion = minion.map(str::to_owned);
        support_group_compatible(&group, &data.build)
    };

    for support in [
        "SupportAddedFireDamagePlayer",
        "SupportRapidAttacksPlayer",
        "SupportMultishotPlayer",
        "SupportPiercePlayer",
    ] {
        assert!(
            check_group("SummonSkeletalSnipersPlayer", None, support),
            "SummonSkeletalSnipersPlayer should accept {support}"
        );
    }
    for support in ["SupportBurstingPlaguePlayer", "SupportClashPlayer"] {
        assert!(
            !check_group("SummonSkeletalSnipersPlayer", None, support),
            "SummonSkeletalSnipersPlayer must reject {support}"
        );
    }
    for support in ["SupportAddedFireDamagePlayer", "SupportRapidAttacksPlayer"] {
        assert!(
            check_group("WildProtectorPlayer", None, support),
            "WildProtectorPlayer should accept {support}"
        );
        assert!(
            check_group(
                "SummonBeastPlayer",
                Some("Metadata/Monsters/Quadrilla/Quadrilla"),
                support
            ),
            "SummonBeastPlayer (Quadrilla) should accept {support}"
        );
        assert!(
            check_group(
                "SummonSpectrePlayer",
                Some("Metadata/Monsters/Quadrilla/Quadrilla"),
                support
            ),
            "SummonSpectrePlayer (Quadrilla) should accept {support}"
        );
        assert!(
            !check_group("SummonBeastPlayer", None, support),
            "SummonBeastPlayer without chosen monster must reject {support}"
        );
    }
    // BindSpectrePlayer lacks CreatesMinion and does not apply minion-only supports.
    assert!(
        !check_group(
            "BindSpectrePlayer",
            Some("Metadata/Monsters/Quadrilla/Quadrilla"),
            "SupportFeedingFrenzyPlayer"
        ),
        "BindSpectrePlayer must not accept SupportFeedingFrenzyPlayer"
    );
    assert!(
        check_group(
            "SummonSpectrePlayer",
            Some("Metadata/Monsters/Quadrilla/Quadrilla"),
            "SupportFeedingFrenzyPlayer"
        ),
        "SummonSpectrePlayer should accept SupportFeedingFrenzyPlayer"
    );

    let trade_catalog =
        load_trade_catalog(&data.build, Some(&data.game), None).expect("load trade_catalog");
    let catalog = build_support_catalog(&data.build, trade_catalog.gems.as_deref().unwrap_or(&[]));

    // Exhaustive superset check: eligible_supports_with_data must never drop any single
    // support accepted by support_group_compatible, including parent summon supports on
    // skills with `compatibility_known: false` in trade_catalog and Strike/command supports.
    let usable_supports: Vec<&str> = catalog
        .iter()
        .filter(|g| {
            g.is_support
                && g.compatibility_known
                && pobr_build::planner::support::usable_support_level(g, 90) > 0
        })
        .map(|g| g.skill_id.as_str())
        .collect();
    for (label, group) in [
        (
            "SummonSkeletalSnipersPlayer",
            SocketGroupInput {
                enabled: true,
                gems: vec![GemInput {
                    skill_id: "SummonSkeletalSnipersPlayer".into(),
                    level: 20,
                    ..Default::default()
                }],
                ..Default::default()
            },
        ),
        (
            "WildProtectorPlayer",
            SocketGroupInput {
                enabled: true,
                gems: vec![GemInput {
                    skill_id: "WildProtectorPlayer".into(),
                    level: 20,
                    ..Default::default()
                }],
                ..Default::default()
            },
        ),
        (
            "SummonBeastPlayer(Quadrilla)",
            SocketGroupInput {
                enabled: true,
                gems: vec![GemInput {
                    skill_id: "SummonBeastPlayer".into(),
                    level: 20,
                    minion: Some("Metadata/Monsters/Quadrilla/Quadrilla".into()),
                    ..Default::default()
                }],
                ..Default::default()
            },
        ),
        (
            "SummonSpectrePlayer(Quadrilla)",
            SocketGroupInput {
                enabled: true,
                gems: vec![GemInput {
                    skill_id: "SummonSpectrePlayer".into(),
                    level: 20,
                    minion: Some("Metadata/Monsters/Quadrilla/Quadrilla".into()),
                    ..Default::default()
                }],
                ..Default::default()
            },
        ),
        (
            "DemonMagusPlayer+FireballPlayer",
            SocketGroupInput {
                enabled: true,
                gems: vec![
                    GemInput {
                        skill_id: "DemonMagusPlayer".into(),
                        level: 20,
                        ..Default::default()
                    },
                    GemInput {
                        skill_id: "FireballPlayer".into(),
                        level: 20,
                        ..Default::default()
                    },
                ],
                ..Default::default()
            },
        ),
        (
            "SummonFireDjinnPlayer",
            SocketGroupInput {
                enabled: true,
                gems: vec![GemInput {
                    skill_id: "SummonFireDjinnPlayer".into(),
                    level: 20,
                    ..Default::default()
                }],
                ..Default::default()
            },
        ),
        (
            "FireballPlayer+SupportLivingLightningPlayer",
            SocketGroupInput {
                enabled: true,
                gems: vec![
                    GemInput {
                        skill_id: "FireballPlayer".into(),
                        level: 20,
                        ..Default::default()
                    },
                    GemInput {
                        skill_id: "SupportLivingLightningPlayer".into(),
                        level: 20,
                        ..Default::default()
                    },
                ],
                ..Default::default()
            },
        ),
    ] {
        let pool: std::collections::BTreeSet<String> =
            eligible_supports_with_data(&group, &catalog, &data.build, 90, true)
                .gems
                .into_iter()
                .map(|g| g.skill_id)
                .collect();
        let mut missed = Vec::new();
        for &sup in &usable_supports {
            if group.gems.iter().any(|g| g.skill_id == sup) {
                continue;
            }
            let mut probe = group.clone();
            probe.gems.push(GemInput {
                skill_id: sup.into(),
                level: 20,
                ..Default::default()
            });
            let resolved = pobr_build::api::request::socket_group_from_input(&probe, &data.build);
            if support_group_compatible(&resolved, &data.build) && !pool.contains(sup) {
                missed.push(sup);
            }
        }
        assert!(
            missed.is_empty(),
            "{label}: eligible_supports_with_data missed compatible supports: {missed:?}"
        );
    }

    let sniper_group = SocketGroupInput {
        enabled: true,
        gems: vec![GemInput {
            skill_id: "SummonSkeletalSnipersPlayer".into(),
            level: 20,
            ..Default::default()
        }],
        ..Default::default()
    };
    let sniper_pool: std::collections::BTreeSet<String> =
        eligible_supports_with_data(&sniper_group, &catalog, &data.build, 90, true)
            .gems
            .into_iter()
            .map(|g| g.skill_id)
            .collect();
    for expected in [
        "SupportAddedFireDamagePlayer",
        "SupportRapidAttacksPlayer",
        "SupportMultishotPlayer",
        "SupportPiercePlayer",
    ] {
        assert!(
            sniper_pool.contains(expected),
            "eligible_supports_with_data should include {expected}"
        );
    }
    assert!(
        !sniper_pool.contains("SupportClashPlayer"),
        "eligible_supports_with_data must exclude SupportClashPlayer"
    );

    let protector_group = SocketGroupInput {
        enabled: true,
        gems: vec![GemInput {
            skill_id: "WildProtectorPlayer".into(),
            level: 20,
            ..Default::default()
        }],
        ..Default::default()
    };
    let protector_pool: std::collections::BTreeSet<String> =
        eligible_supports_with_data(&protector_group, &catalog, &data.build, 90, true)
            .gems
            .into_iter()
            .map(|g| g.skill_id)
            .collect();
    for expected in [
        "SupportAddedFireDamagePlayer",
        "SupportRapidAttacksPlayer",
        "SupportHulkingMinionsPlayer",
        "SupportMinionMasteryPlayer",
        "SupportMinionMeleeSplashPlayer",
    ] {
        assert!(
            protector_pool.contains(expected),
            "WildProtectorPlayer pool should include {expected}"
        );
    }
    assert!(!protector_pool.contains("SupportClashPlayer"));

    let req = PlanRequest::OptimizeSupports {
        request: CalculateBuildRequest {
            character: Some(CharacterOverride {
                class_name: Some("Witch".into()),
                level: Some(90),
                ..Default::default()
            }),
            socket_groups: Some(vec![sniper_group]),
            main_socket_group: Some(0),
            ..Default::default()
        },
        group_index: Some(0),
        capacity: Some(1),
        objective: Some(Objective {
            stat: "MainMinionDPS".into(),
            ..Objective::default()
        }),
        objective_preset: None,
        include_lineage: false,
        excluded_skill_ids: Vec::new(),
        catalog: None,
    };
    let PlanResponse::OptimizeSupports(result) =
        plan_with_game(&data.build, Some(&data.game), &req, str::to_owned)
            .expect("optimize_supports on SummonSkeletalSnipersPlayer")
    else {
        panic!("unexpected response variant");
    };
    let baseline = result.baseline.get("MainMinionDPS").copied().unwrap_or(0.0);
    assert!(baseline > 0.0, "expected positive baseline MainMinionDPS");
    let fire_attunement = result
        .plans
        .iter()
        .find(|p| {
            p.supports
                .iter()
                .any(|g| g.skill_id == "SupportAddedFireDamagePlayer")
        })
        .expect("optimize_supports should include SupportAddedFireDamagePlayer for Snipers");
    assert!(
        fire_attunement
            .stats
            .get("MainMinionDPS")
            .copied()
            .unwrap_or(0.0)
            > baseline,
        "Fire Attunement should raise Sniper MainMinionDPS"
    );

    // Duplicate summon gems in one group must resolve support-granted gem levels
    // per gem_index in both gem orders: Quadrilla stays unboosted while Twilight
    // Order Sorcerer receives the Fire Mastery level bonus, and FullDPS/Spirit
    // match across both orders.
    let quadrilla_id = "Metadata/Monsters/Quadrilla/Quadrilla";
    let twilight_id = "Metadata/Monsters/TwilightOrderSorceror/TwilightOrderSorcerer";
    let run_dual_spectres =
        |first: &str, second: &str, main_active_skill: usize, with_fire_mastery: bool| {
            let mut group = pobr_build::SocketGroup::new()
                .with_gem_skill("SummonSpectrePlayer", 20)
                .with_gem_skill("SummonSpectrePlayer", 20);
            group.include_in_full_dps = true;
            group.main_active_skill = Some(main_active_skill);
            group.gem_skills[0].minion = Some(first.into());
            group.gem_skills[1].minion = Some(second.into());
            if with_fire_mastery {
                group = group.with_gem_skill("SupportFireMasteryPlayer", 20);
            }
            let build = pobr_build::Build::new()
                .with_character(pobr_build::CharacterIdentity {
                    class_name: "Witch".into(),
                    level: 90,
                    ..Default::default()
                })
                .add_socket_group(group);
            let opts = pobr_build::DataOrchestratorOptions {
                full_dps: true,
                ..Default::default()
            };
            let session = pobr_build::calculate_with_data_session(&build, &data.build, &opts)
                .expect("calculate dual spectres");
            let output = session.output();
            let quad = output
                .minions
                .iter()
                .find(|m| m.minion_id == quadrilla_id)
                .expect("Quadrilla minion output");
            let twilight = output
                .minions
                .iter()
                .find(|m| m.minion_id == twilight_id)
                .expect("Twilight Order Sorcerer minion output");
            let full_dps = output.full_dps.as_ref().expect("full_dps output").dps;
            (
                output.gem_level,
                quad.level,
                quad.dps,
                twilight.level,
                twilight.dps,
                full_dps,
                output.spirit_reserved,
            )
        };
    let (_, q_lvl_base, q_dps_base, t_lvl_base, t_dps_base, _, _) =
        run_dual_spectres(quadrilla_id, twilight_id, 1, false);
    let (qt_gem1, q_lvl_qt, q_dps_qt, t_lvl_qt, t_dps_qt, full_qt, spirit_qt) =
        run_dual_spectres(quadrilla_id, twilight_id, 1, true);
    let (qt_gem2, _, _, _, _, _, _) = run_dual_spectres(quadrilla_id, twilight_id, 2, true);
    let (tq_gem1, q_lvl_tq, q_dps_tq, t_lvl_tq, t_dps_tq, full_tq, spirit_tq) =
        run_dual_spectres(twilight_id, quadrilla_id, 1, true);
    let (tq_gem2, _, _, _, _, _, _) = run_dual_spectres(twilight_id, quadrilla_id, 2, true);
    assert_eq!(
        qt_gem1, 20.0,
        "Quadrilla selected first must stay gem level 20"
    );
    assert_eq!(
        qt_gem2, 21.0,
        "Twilight selected second must get gem level 21"
    );
    assert_eq!(
        tq_gem1, 21.0,
        "Twilight selected first must get gem level 21"
    );
    assert_eq!(
        tq_gem2, 20.0,
        "Quadrilla selected second must stay gem level 20"
    );
    assert!(q_dps_base > 0.0 && t_dps_base > 0.0);
    assert_eq!(
        q_lvl_qt, q_lvl_base,
        "Quadrilla level must not change (Q,T)"
    );
    assert_eq!(
        q_lvl_tq, q_lvl_base,
        "Quadrilla level must not change (T,Q)"
    );
    assert!(
        (q_dps_qt - q_dps_base).abs() < 1e-6 && (q_dps_tq - q_dps_base).abs() < 1e-6,
        "Quadrilla DPS must stay unchanged in both orders: base={q_dps_base}, qt={q_dps_qt}, tq={q_dps_tq}"
    );
    assert!(
        t_lvl_qt > t_lvl_base && t_lvl_tq == t_lvl_qt,
        "Twilight must receive Fire Mastery gem levels in both orders: base={t_lvl_base}, qt={t_lvl_qt}, tq={t_lvl_tq}"
    );
    assert!(
        t_dps_qt > t_dps_base && (t_dps_tq - t_dps_qt).abs() < 1e-6,
        "Twilight DPS must rise identically in both orders: base={t_dps_base}, qt={t_dps_qt}, tq={t_dps_tq}"
    );
    assert!(
        (full_qt - full_tq).abs() < 1e-6,
        "FullDPS must match across both gem orders: qt={full_qt}, tq={full_tq}"
    );
    assert!(
        (spirit_qt - spirit_tq).abs() < 1e-6,
        "Spirit reserved must match across both gem orders: qt={spirit_qt}, tq={spirit_tq}"
    );
}

#[test]
fn planners_rank_and_compare_by_full_dps_real_data() {
    use pobr_build::api::request::{CharacterOverride, GemInput, SocketGroupInput};

    let data = shared_data();
    let request = CalculateBuildRequest {
        character: Some(CharacterOverride {
            class_name: Some("Witch".into()),
            level: Some(90),
            ..Default::default()
        }),
        allocated_nodes: Some(vec![54447]),
        full_dps: true,
        socket_groups: Some(vec![
            SocketGroupInput {
                enabled: true,
                include_in_full_dps: true,
                gems: vec![GemInput {
                    skill_id: "SummonSkeletalSnipersPlayer".into(),
                    level: 20,
                    count: Some(5.0),
                    ..Default::default()
                }],
                ..Default::default()
            },
            SocketGroupInput {
                enabled: true,
                include_in_full_dps: true,
                gems: vec![GemInput {
                    skill_id: "FireballPlayer".into(),
                    level: 20,
                    ..Default::default()
                }],
                ..Default::default()
            },
        ]),
        main_socket_group: Some(0),
        ..Default::default()
    };
    let full_dps_obj = Objective {
        stat: "FullDPS".into(),
        ..Objective::default()
    };

    // 1. PlanPassives with FullDPS objective.
    let PlanResponse::PlanPassives(passives) = plan_with_game(
        &data.build,
        Some(&data.game),
        &PlanRequest::PlanPassives {
            request: request.clone(),
            points: 1,
            mode: PassivePlanMode::Allocate,
            objective: Some(full_dps_obj.clone()),
            objective_preset: None,
            exclusive_nodes: None,
            tree_effects: None,
        },
        str::to_owned,
    )
    .expect("plan_passives with FullDPS") else {
        panic!("unexpected response variant");
    };
    let base_full = passives.baseline.get("FullDPS").copied().unwrap_or(0.0);
    assert!(base_full > 0.0, "expected positive baseline FullDPS");
    assert!(
        passives
            .plans
            .iter()
            .any(|p| p.stats.get("FullDPS").copied().unwrap_or(0.0) > base_full),
        "expected a passive plan increasing FullDPS"
    );

    // 2. OptimizeSupports on Fireball group with FullDPS objective.
    let PlanResponse::OptimizeSupports(supports) = plan_with_game(
        &data.build,
        Some(&data.game),
        &PlanRequest::OptimizeSupports {
            request: request.clone(),
            group_index: Some(1),
            capacity: Some(1),
            objective: Some(full_dps_obj.clone()),
            objective_preset: None,
            include_lineage: false,
            excluded_skill_ids: Vec::new(),
            catalog: None,
        },
        str::to_owned,
    )
    .expect("optimize_supports with FullDPS") else {
        panic!("unexpected response variant");
    };
    assert!(supports.baseline.get("FullDPS").copied().unwrap_or(0.0) > 0.0);
    assert!(
        supports
            .plans
            .iter()
            .any(|p| p.stats.get("FullDPS").copied().unwrap_or(0.0) > base_full),
        "expected a support plan increasing FullDPS"
    );

    // 3. CompareSupports with damage_stat = FullDPS.
    let PlanResponse::CompareSupports(cmp) = plan_with_game(
        &data.build,
        Some(&data.game),
        &PlanRequest::CompareSupports {
            request: request.clone(),
            group_index: Some(1),
            skill_ids: vec!["SupportRapidCastingPlayer".into()],
            candidate_gems: None,
            damage_stat: Some("FullDPS".into()),
            baseline: None,
            catalog: None,
        },
        str::to_owned,
    )
    .expect("compare_supports with FullDPS") else {
        panic!("unexpected response variant");
    };
    assert!(
        cmp.results
            .get("SupportRapidCastingPlayer")
            .and_then(|row| row.delta)
            .is_some_and(|delta| delta > 0.0),
        "expected positive FullDPS delta in compare_supports: {cmp:?}"
    );

    // 4. PlanGemUpgrades with FullDPS objective (verifies objective_collect_stats forwarding).
    let PlanResponse::PlanGemUpgrades { plans: gem_plans } = plan_with_game(
        &data.build,
        Some(&data.game),
        &PlanRequest::PlanGemUpgrades {
            request,
            group_index: Some(1),
            objective: Some(full_dps_obj),
            objective_preset: None,
            catalog: None,
        },
        str::to_owned,
    )
    .expect("plan_gem_upgrades with FullDPS") else {
        panic!("unexpected response variant");
    };
    assert!(
        gem_plans
            .iter()
            .any(|plan| plan.gain.is_some_and(|gain| gain > 0.0)),
        "expected at least one gem upgrade with positive FullDPS gain"
    );
}

#[test]
fn planners_full_dps_edge_cases_without_request_flag() {
    use pobr_build::api::request::{
        CharacterOverride, GemInput, SocketGroupInput, WeaponSwapInput,
    };
    use pobr_build::planner::equipment::FitStatValue;

    let data = shared_data();
    let full_dps_obj = Objective {
        stat: "FullDPS".into(),
        ..Objective::default()
    };

    // 1. PlanPassives on an inactive weapon-set FullDPS skill when request.full_dps is false.
    let swap_req = CalculateBuildRequest {
        character: Some(CharacterOverride {
            class_name: Some("Witch".into()),
            level: Some(90),
            ..Default::default()
        }),
        allocated_nodes: Some(vec![54447]),
        full_dps: false,
        weapon_swap: Some(WeaponSwapInput {
            active: 1,
            alternate_items: Vec::new(),
            third_items: None,
            exclusive_nodes: [Vec::new(), Vec::new()],
            third_exclusive_nodes: None,
        }),
        socket_groups: Some(vec![SocketGroupInput {
            enabled: true,
            weapon_set: Some(2),
            include_in_full_dps: true,
            gems: vec![GemInput {
                skill_id: "FireballPlayer".into(),
                level: 20,
                ..Default::default()
            }],
            ..Default::default()
        }]),
        ..Default::default()
    };
    let PlanResponse::PlanPassives(swap_passives) = plan_with_game(
        &data.build,
        Some(&data.game),
        &PlanRequest::PlanPassives {
            request: swap_req,
            points: 1,
            mode: PassivePlanMode::Allocate,
            objective: Some(full_dps_obj.clone()),
            objective_preset: None,
            exclusive_nodes: None,
            tree_effects: None,
        },
        str::to_owned,
    )
    .expect("plan_passives on weapon-swap FullDPS") else {
        panic!("unexpected response variant");
    };
    let swap_base = swap_passives
        .baseline
        .get("FullDPS")
        .copied()
        .unwrap_or(0.0);
    assert!(swap_base > 0.0);
    assert!(
        swap_passives
            .plans
            .iter()
            .any(|p| p.stats.get("FullDPS").copied().unwrap_or(0.0) > swap_base),
        "expected passive plan raising inactive weapon-set FullDPS"
    );

    // 2. Targeting a non-main socket group with FullDPS objective / damage_stat must keep
    // main_socket_group intact even when request.full_dps is false (e.g. primary-only Boosted).
    let mut boosted_false = CalculateBuildRequest {
        character: Some(CharacterOverride {
            class_name: Some("Sorceress".into()),
            level: Some(71),
            ..Default::default()
        }),
        full_dps: false,
        main_socket_group: Some(0),
        extra_modifiers: vec!["Boosted Skills deal 100% increased Damage".into()],
        socket_groups: Some(vec![
            SocketGroupInput {
                enabled: true,
                include_in_full_dps: true,
                gems: vec![GemInput {
                    skill_id: "FireballPlayer".into(),
                    level: 20,
                    ..Default::default()
                }],
                ..Default::default()
            },
            SocketGroupInput {
                enabled: true,
                include_in_full_dps: true,
                gems: vec![GemInput {
                    skill_id: "SparkPlayer".into(),
                    level: 20,
                    ..Default::default()
                }],
                ..Default::default()
            },
        ]),
        ..Default::default()
    };
    boosted_false
        .config_inputs
        .insert("conditionSkillIsBoosted".into(), serde_json::json!(true));
    let mut boosted_true = boosted_false.clone();
    boosted_true.full_dps = true;

    let run_compare = |req: CalculateBuildRequest| {
        let PlanResponse::CompareSupports(cmp) = plan_with_game(
            &data.build,
            Some(&data.game),
            &PlanRequest::CompareSupports {
                request: req,
                group_index: Some(1),
                skill_ids: vec!["SupportRapidCastingPlayer".into()],
                candidate_gems: None,
                damage_stat: Some("FullDPS".into()),
                baseline: None,
                catalog: None,
            },
            str::to_owned,
        )
        .expect("compare_supports") else {
            panic!("unexpected response variant");
        };
        (
            cmp.baseline.stats["FullDPS"],
            cmp.results["SupportRapidCastingPlayer"].delta.unwrap(),
        )
    };
    let (cmp_base_false, cmp_delta_false) = run_compare(boosted_false.clone());
    let (cmp_base_true, cmp_delta_true) = run_compare(boosted_true.clone());
    assert!((cmp_base_false - cmp_base_true).abs() < 1e-6);
    assert!((cmp_delta_false - cmp_delta_true).abs() < 1e-6);

    let run_opt = |req: CalculateBuildRequest| {
        let PlanResponse::OptimizeSupports(opt) = plan_with_game(
            &data.build,
            Some(&data.game),
            &PlanRequest::OptimizeSupports {
                request: req,
                group_index: Some(1),
                capacity: Some(1),
                objective: Some(full_dps_obj.clone()),
                objective_preset: None,
                include_lineage: false,
                excluded_skill_ids: Vec::new(),
                catalog: None,
            },
            str::to_owned,
        )
        .expect("optimize_supports") else {
            panic!("unexpected response variant");
        };
        opt.baseline["FullDPS"]
    };
    assert!((run_opt(boosted_false.clone()) - run_opt(boosted_true.clone())).abs() < 1e-6);

    let run_gems = |req: CalculateBuildRequest| {
        let PlanResponse::PlanGemUpgrades { plans } = plan_with_game(
            &data.build,
            Some(&data.game),
            &PlanRequest::PlanGemUpgrades {
                request: req,
                group_index: Some(1),
                objective: Some(full_dps_obj.clone()),
                objective_preset: None,
                catalog: None,
            },
            str::to_owned,
        )
        .expect("plan_gem_upgrades") else {
            panic!("unexpected response variant");
        };
        plans[0].baseline.as_ref().unwrap()["FullDPS"]
    };
    assert!((run_gems(boosted_false.clone()) - run_gems(boosted_true)).abs() < 1e-6);

    // 3. PlanJewelPassives with FullDPS objective and request.full_dps == false.
    let multi_req = CalculateBuildRequest {
        character: Some(CharacterOverride {
            class_name: Some("Witch".into()),
            level: Some(90),
            ..Default::default()
        }),
        allocated_nodes: Some(vec![54447]),
        full_dps: false,
        main_socket_group: Some(0),
        socket_groups: Some(vec![
            SocketGroupInput {
                enabled: true,
                include_in_full_dps: true,
                gems: vec![GemInput {
                    skill_id: "FireballPlayer".into(),
                    level: 20,
                    ..Default::default()
                }],
                ..Default::default()
            },
            SocketGroupInput {
                enabled: true,
                include_in_full_dps: true,
                gems: vec![GemInput {
                    skill_id: "SparkPlayer".into(),
                    level: 20,
                    ..Default::default()
                }],
                ..Default::default()
            },
        ]),
        ..Default::default()
    };
    let PlanResponse::PlanJewelPassives(jp) = plan_with_game(
        &data.build,
        Some(&data.game),
        &PlanRequest::PlanJewelPassives {
            request: multi_req.clone(),
            candidates: Vec::new(),
            points: 1,
            mode: PassivePlanMode::Allocate,
            objective: Some(full_dps_obj),
            objective_preset: None,
            exclusive_nodes: None,
            catalog: None,
        },
        str::to_owned,
    )
    .expect("plan_jewel_passives with FullDPS and full_dps=false") else {
        panic!("unexpected response variant");
    };
    let jp_base = jp.baseline.get("FullDPS").copied().unwrap_or(0.0);
    assert!(
        jp_base > 0.0,
        "expected positive jewel-passive FullDPS baseline"
    );
    assert!(
        jp.plans
            .iter()
            .any(|p| p.stats.get("FullDPS").copied().unwrap_or(0.0) > jp_base),
        "expected at least one jewel-passive plan raising FullDPS"
    );

    // 4. TradePriority with objective.stat = TotalDPS and separate damage_stat = FullDPS.
    let PlanResponse::TradePriority { positions, .. } = plan_with_game(
        &data.build,
        Some(&data.game),
        &PlanRequest::TradePriority {
            results: None,
            request: Some(multi_req.clone()),
            slots: vec!["gems".into()],
            objective: Some(Objective {
                stat: "TotalDPS".into(),
                ..Objective::default()
            }),
            objective_preset: None,
            damage_stat: Some("FullDPS".into()),
            max_evaluations_per_slot: Some(64),
            catalog: None,
        },
        str::to_owned,
    )
    .expect("trade_priority with separate FullDPS damage_stat") else {
        panic!("unexpected response variant");
    };
    assert_eq!(positions.len(), 1);
    assert!(
        positions[0].dps_delta > 0.0 && positions[0].dps_percent.is_some_and(|pct| pct > 0.0),
        "expected positive FullDPS dps_delta in trade_priority: {:?}",
        positions[0]
    );

    // 5. FitEquipment on a limb preserves explicit FullDPS / FullDotDPS in `after` even when
    // request.full_dps is false.
    let limb_text = "Rarity: Rare\nTest Limb\nGuarding Arm\n--------\n20% increased Spell Damage";
    let PlanResponse::FitEquipment(fit) = plan_with_game(
        &data.build,
        Some(&data.game),
        &PlanRequest::FitEquipment {
            request: multi_req,
            raw: limb_text.into(),
            slots: vec!["arm1".into()],
            before: Some(vec![
                FitStatValue {
                    id: "FullDPS".into(),
                    value: Some(jp_base),
                },
                FitStatValue {
                    id: "FullDotDPS".into(),
                    value: Some(0.0),
                },
            ]),
            catalog: None,
        },
        str::to_owned,
    )
    .expect("fit_equipment on limb with explicit FullDPS") else {
        panic!("unexpected response variant");
    };
    let arm = fit
        .positions
        .first()
        .expect("expected fitted limb position");
    assert!(
        arm.after
            .iter()
            .any(|s| s.id == "FullDPS" && s.value.is_some_and(|v| v > jp_base)),
        "expected fitted limb `after` to contain raised FullDPS: {:?}",
        arm.after
    );
    assert!(
        arm.after.iter().any(|s| s.id == "FullDotDPS"),
        "expected fitted limb `after` to retain FullDotDPS"
    );
}

fn fireball_and_spark() -> CalculateBuildRequest {
    serde_json::from_value(json!({
        "character": {"class_name":"Witch","level":90},
        "main_socket_group": 0,
        "socket_groups": [
            {"include_in_full_dps":true, "gems":[{"skill_id":"FireballPlayer","level":20}]},
            {"include_in_full_dps":true, "gems":[{"skill_id":"SparkPlayer","level":20}]}
        ]
    }))
    .unwrap()
}

fn optimize_spark(
    request: CalculateBuildRequest,
    objective: Objective,
) -> pobr_build::planner::support::SupportOptimizationResult {
    let data = shared_data();
    let PlanResponse::OptimizeSupports(result) = plan_with_game(
        &data.build,
        Some(&data.game),
        &PlanRequest::OptimizeSupports {
            request,
            group_index: Some(1),
            capacity: Some(1),
            objective: Some(objective),
            objective_preset: None,
            include_lineage: true,
            excluded_skill_ids: vec![],
            catalog: None,
        },
        str::to_owned,
    )
    .unwrap() else {
        panic!("unexpected plan response")
    };
    result
}

#[test]
fn full_dps_constraint_keeps_spark_as_local_target() {
    let request = fireball_and_spark();
    let plain = optimize_spark(request.clone(), Objective::default());
    let constrained = optimize_spark(
        request,
        Objective {
            constraints: vec![StatConstraint {
                stat: "FullDPS".into(),
                min: Some(1.0),
                max: None,
            }],
            ..Default::default()
        },
    );
    assert!(
        (plain.baseline["TotalDPS"] - 88.37).abs() < 0.01,
        "{:?}",
        plain.baseline
    );
    assert_eq!(constrained.baseline["TotalDPS"], plain.baseline["TotalDPS"]);
    assert!(constrained.baseline["FullDPS"] > plain.baseline["TotalDPS"]);
    assert!(!plain.plans.is_empty());
    assert_eq!(constrained.plans.len(), plain.plans.len());
}

#[test]
fn full_dps_supports_report_secondary_costs_and_refresh_incomplete_baseline() {
    let data = shared_data();
    let request = fireball_and_spark();
    let extraction = "SupportExtractionPlayer";
    let PlanResponse::CompareSupports(cmp) = plan_with_game(
        &data.build,
        Some(&data.game),
        &PlanRequest::CompareSupports {
            request: request.clone(),
            group_index: Some(1),
            skill_ids: vec![extraction.into(), "SupportRapidCastingPlayer".into()],
            candidate_gems: None,
            damage_stat: Some("FullDPS".into()),
            baseline: Some(Default::default()),
            catalog: None,
        },
        str::to_owned,
    )
    .unwrap() else {
        panic!("unexpected plan response")
    };
    let cost = &cmp.results[extraction].new_unsupported;
    assert!(
        cost.iter()
            .any(|line| line.contains("sacrifice_%_life_on_skill_use:value=10:host=SparkPlayer")),
        "{cost:?}"
    );
    assert!(cmp.results["SupportRapidCastingPlayer"].delta.unwrap() > 0.0);
    let ratio = optimize_spark(
        request.clone(),
        Objective {
            stat: "FullDPS".into(),
            per: Some("ManaCost".into()),
            ..Default::default()
        },
    );
    assert!((ratio.baseline["TotalDPS"] - 148.24).abs() < 0.01);
    assert_eq!(ratio.baseline["ManaCost"], cmp.baseline.stats["ManaCost"]);
    let opt = optimize_spark(
        request,
        Objective {
            stat: "FullDPS".into(),
            ..Default::default()
        },
    );
    assert_eq!(cmp.baseline.stats["FullDPS"], opt.baseline["FullDPS"]);
    assert_eq!(ratio.baseline["FullDPS"], opt.baseline["FullDPS"]);
    assert!(opt.excluded.iter().any(
        |row| row.supports.iter().any(|gem| gem.skill_id == extraction) && &row.unsupported == cost
    ));
    assert!(
        opt.plans
            .iter()
            .all(|plan| plan.supports.iter().all(|gem| gem.skill_id != extraction))
    );
}

#[test]
fn full_dps_supports_can_upgrade_an_inactive_weapon_set() {
    let mut request = fireball_and_spark();
    request.socket_groups.as_mut().unwrap()[1].weapon_set = Some(2);
    for legacy in [false, true] {
        let spark = &mut request.socket_groups.as_mut().unwrap()[1];
        spark.enabled = !legacy;
        spark.full_dps_enabled = legacy.then_some(true);
        let opt = optimize_spark(
            request.clone(),
            Objective {
                stat: "FullDPS".into(),
                ..Default::default()
            },
        );
        assert!(
            opt.plans
                .iter()
                .any(|plan| plan.stats["FullDPS"] > opt.baseline["FullDPS"])
        );
    }
}
