use std::io::Write;
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};

const UNMAPPED: &str = r#"{"packets":[{"instance_id":"probe","domain":{"kind":"passive"},"slots":[{"stat_id":"unmapped","value":2}]}]}"#;

fn run(args: &[&str], input: &[u8], code: i32) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_pobr"))
        .env_remove("POBR_BUILD")
        .env_remove("POBR_PACK")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(code), "{args:?} {out:?}");
    out
}

fn stdout(args: &[&str]) -> String {
    String::from_utf8(run(args, &[], 0).stdout).unwrap()
}

fn rejected(args: &[&str], code: i32) -> Vec<u8> {
    let out = run(args, &[], code);
    assert!(out.stdout.is_empty(), "{args:?}");
    out.stderr
}

fn parse(bytes: impl AsRef<[u8]>) -> Value {
    serde_json::from_slice(bytes.as_ref()).unwrap()
}

fn session(input: &[u8]) -> Vec<Value> {
    let out = run(&["serve", "--stdio"], input, 0);
    let text = str::from_utf8(&out.stdout).unwrap();
    text.lines().map(parse).collect()
}

#[test]
fn rejects_bad_arguments_before_loading_inputs_or_running_commands() {
    for args in [
        ["calc", "-b", "@private-dir/missing"],
        ["doctor", "--pack", "private-dir/missing"],
    ] {
        let err = rejected(&args, 4);
        assert!(!str::from_utf8(&err).unwrap().contains("private-dir"));
    }
    for args in [
        &["calc", "--buid", "missing.json"][..],
        &["calc", "--build", "--metrics", "max_life"],
        &["calc", "--metric", "max_life"],
        &["calc", "--metrics", "max_life,"],
        &["calc", "--build", "{}", "-b", "{}"],
        &["calc", "--fields", "metrics..max_life"],
        &["calc", "--format", "invalid"],
        &["what-if", "--patch", "@absent", "--typo"],
        &["what-if", "-b", "-", "--patch", "-"],
        &["plan", "passives", "-b", "-", "--candidates", "-"],
        &["verify", "--patch", "[]", "--fail-on-mismach"],
        &["ablate", "extra"],
        &["plan", "supports", "--candidates", "[]", "--top", "0"],
        &["plan", "passives", "--slot", "shield", "--candidates", "[]"],
        &["doctor", "--build", "{}"],
        &["decode-item", "--text", "-", "--lang", "invalid"],
        &["decode-code", "-", "extra"],
        &["import-code"],
        &["serve", "--stdio", "--typo"],
        &["serve", "--stdio", "--fields", "metrics"],
        &["--skill", "calc", "--typo"],
    ] {
        let err = parse(rejected(&[args, &["--compact"]].concat(), 2));
        assert_eq!(err["error"]["kind"], "bad_request", "{args:?}");
        if args.contains(&"--buid") {
            assert!(err["error"]["message"].as_str().unwrap().contains("--buid"));
        }
    }
}

#[test]
fn rejects_documents_and_typos_instead_of_calculating_default_values() {
    for build in [
        r#"{"base_lfie":1234}"#,
        r#"{"name":"plan","passives":[]}"#,
        "-3",
    ] {
        let err = parse(rejected(&["calc", "--compact", "--build", build], 3));
        assert_eq!(err["error"]["kind"], "decode");
    }
}

#[test]
fn evaluates_partial_build_with_global_options_before_or_after_command() {
    for args in [
        ["--compact", "calc", "--build", r#"{"base_life":1234}"#],
        ["-b", r#"{"base_life":1234}"#, "calc", "--json"],
    ] {
        let report = parse(stdout(&[&args[..], &["--metrics", "max_life"]].concat()));
        assert_eq!(report["metrics"], json!({"max_life":1234.0}));
        assert_eq!(report["complete"], true);
    }
}

#[test]
fn discovers_help_and_bounds_machine_output() {
    let doctor = parse(stdout(&["doctor", "--json"]));
    assert_eq!(doctor["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(
        stdout(&["--version"]).trim(),
        format!("pobr {}", env!("CARGO_PKG_VERSION"))
    );
    let list = parse(stdout(&["--json", "--skill", "list", "--compact"]));
    for topic in ["verify", "plan", "decode-item", "import-code", "serve"] {
        assert!(list["topics"].as_array().unwrap().contains(&json!(topic)));
        let help = parse(stdout(&[topic, "--help", "--json"]));
        assert_eq!(help["topic"], topic);
        let text = stdout(&["help", topic]);
        assert_eq!(text, help["text"].as_str().unwrap());
    }
    let args = ["--skill", "--fields", "text", "--max-output-bytes", "1"];
    assert_eq!(parse(rejected(&args, 2))["error"]["kind"], "output_limit");
}

#[test]
fn import_code_pipes_build_and_diagnostics_into_calc() {
    let code = pobr_core::build_export::encode_pob_xml(
        r#"<PathOfBuilding><Build level="18" className="Witch"/>
        <Items><Item id="1">Ring
        --------
        +50 to maximum Life</Item><Slot name="Ring 1" itemId="1"/></Items></PathOfBuilding>"#,
    )
    .unwrap();
    let decoded = parse(stdout(&["decode-code", &code, "--json"]));
    assert_eq!(decoded["raw_items"].as_array().unwrap().len(), 1);
    let out = run(&["import-code", "-", "--compact"], code.as_bytes(), 0);
    assert_eq!(
        parse(&out.stderr),
        json!({"unmatched_item_lines":1, "import_unsupported_count":1})
    );
    let build = parse(&out.stdout);
    assert_eq!(build["level"], 18);
    let projected = parse(stdout(&["import-code", &code, "--fields", "level"]));
    assert_eq!(projected["import_unsupported"], build["import_unsupported"]);
    let report = parse(run(&["calc", "-b", "-", "--json"], &out.stdout, 0).stdout);
    assert_eq!(report["complete"], false);
    assert_eq!(
        report["coverage_gate"]["unsupported"],
        build["import_unsupported"]
    );
}

#[test]
fn calc_csv_reports_coverage_per_metric() {
    let metric = ["calc", "--metrics", "ehp"];
    assert!(stdout(&metric).contains("ehp: unavailable (missing_enemy_hit_damage)"));
    let csv = stdout(&[&metric[..], &["--csv"]].concat());
    assert!(csv.ends_with("ehp,,false,1,0,0,0\n"));
    for (stat, reason, excluded) in [
        (
            "randomly_possessed_every_x_ms",
            "in_game_random_effect",
            true,
        ),
        (
            "gain_rare_monster_mods_on_kill_ms",
            "in_game_random_effect",
            true,
        ),
        ("trigger_elemental_storm_on_crit", "complex_mechanic", true),
        (
            "local_unique_jewel_alternate_tree_seed",
            "unmodeled_alternate_tree",
            true,
        ),
        (
            "missing_life_%_gained_as_life_before_hit",
            "missing_scenario_input",
            false,
        ),
    ] {
        let out = stdout(&["calc", "-b", &UNMAPPED.replace("unmapped", stat)]);
        assert!(out.contains(&format!("{reason}: 1\n")), "{out}");
        if excluded {
            assert!(out.contains("unsupported: 0\nexcluded: 1\n"), "{out}");
        } else {
            assert!(out.contains("unsupported: 1\n"), "{out}");
            assert!(!out.contains("excluded:"), "{out}");
        }
    }
    for flags in [&["--csv"][..], &["--format", "csv"]] {
        let out = stdout(&[flags, &["calc", "-b", UNMAPPED, "--metrics", "max_life"]].concat());
        assert_eq!(
            out,
            "metric,value,complete,unsupported,excluded,ambiguous,inactive\nmax_life,1000,false,1,0,0,0\n"
        );
        let excl = stdout(
            &[
                flags,
                &[
                    "calc",
                    "-b",
                    &UNMAPPED.replace("unmapped", "gain_rare_monster_mods_on_kill_ms"),
                    "--metrics",
                    "max_life",
                ],
            ]
            .concat(),
        );
        assert_eq!(
            excl,
            "metric,value,complete,unsupported,excluded,ambiguous,inactive\nmax_life,1000,false,0,1,0,0\n"
        );
    }
}

#[test]
fn rejects_unsupported_formats_and_projections_without_matches() {
    for args in [
        &["doctor", "--csv"][..],
        &["serve", "--stdio", "--csv"],
        &["ablate", "--format", "text"],
        &["calc", "--csv", "--compact"],
        &["calc", "--fields", "metrics", "--csv"],
        &["calc", "--fields", "metrics.missing,typo"],
        &["ablate", "-b", UNMAPPED, "--fields", "typo"],
    ] {
        rejected(args, 2);
    }
    assert_eq!(parse(stdout(&["ablate", "--fields", "id"])), json!([]));
}

#[test]
fn projected_reports_keep_incomplete_verdicts_and_sources() {
    let project = |args: &[&str], fields| {
        let flags = ["-b", UNMAPPED, "--fields", fields, "--compact"];
        parse(stdout(&[args, &flags].concat()))
    };
    let path = "source_stats.probe.0.stat_id";
    let calc = project(&["calc"], path);
    assert_eq!(calc[path], "unmapped");
    let issue = &calc["coverage_gate"]["unsupported"][0];
    assert_eq!(issue["instance_id"], "probe");
    let nested = "coverage_gate.unsupported.0.instance_id";
    assert_eq!(project(&["calc"], nested)[nested], issue["instance_id"]);
    let args = ["verify", "--patch", "[]", "--expect", "same"];
    let verify = project(&args, "delta.delta");
    assert_eq!(verify["passed"], false);
    assert_eq!(verify["complete"], false);
    let rows = project(&["ablate"], "id");
    assert_eq!(rows, json!([{"id":"probe","complete":false}]));
    assert_eq!(project(&["ablate"], "id,typo"), rows);
    let plan = project(&["plan", "passives", "--candidates", "[1]"], "ranked");
    assert_eq!(plan["baseline_complete"], false);
    assert_eq!(plan["baseline_unsupported_count"], 1);
    assert_eq!(plan["ranked"], json!([]));
}

#[test]
fn source_projections_and_stdio_trace_only_the_requested_hits() {
    let pack = std::env::var("POBR_NEXT_PACK").unwrap_or_else(|_| {
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../web/public/data/game-pack.json"
        )
        .into()
    });
    let monster = "Metadata/Monsters/PlagueBringer/PlagueBringer";
    let search = |q: &str| {
        parse(stdout(&[
            "catalog", "monsters", "--pack", &pack, "--q", q, "--top", "1", "--json",
        ]))
    };
    let found = search(monster);
    assert_eq!(found["items"][0]["id"], monster);
    assert_eq!(found["items"][0]["detail"]["kind"], "monster");
    assert_eq!(
        search("plague harvester")["items"][0]["name"],
        "Plague Harvester"
    );
    let damage = "barrage_comparison.with_barrage.damage_per_use";
    let comparison = parse(stdout(&[
        "calc",
        "--pack",
        &pack,
        "-b",
        r#"{"skill_level":["IceShotPlayer",20],"active_buffs":[["BarragePlayer",20]]}"#,
        "--fields",
        damage,
        "--compact",
    ]));
    assert_eq!(comparison[damage], 1032.);
    let budget = parse(stdout(&[
        "calc",
        "--pack",
        &pack,
        "-b",
        r#"{"reservation_groups":[{"id":"a","label":"","enabled":true,"mainActiveSkill":1,"gems":[{"skillId":"GhostDancePlayer","nameSpec":"","level":20,"quality":0,"statSetIndex":0,"enabled":true,"isSupport":false}]}]}"#,
        "--fields",
        "spirit_budget.status,spirit_budget.remaining,spirit_budget.breakdown.0.fixed,spirit_budget.minimum_shortfall",
        "--compact",
    ]));
    assert_eq!(budget["spirit_budget.status"], "over_budget");
    assert_eq!(budget["spirit_budget.remaining"], -30.);
    assert_eq!(budget["spirit_budget.breakdown.0.fixed"], 30.);
    assert_eq!(budget["spirit_budget.minimum_shortfall"], 30.);
    let field = "hit_breakdown.0.first_hit_stages.min.entry.0";
    let hit = parse(stdout(&["calc", "--fields", field, "--compact"]));
    assert_eq!(hit[field], 100.);
    let empty = parse(stdout(&[
        "calc",
        "-b",
        r#"{"weapons":[]}"#,
        "--fields",
        "metrics,hit_breakdown",
        "--compact",
    ]));
    assert!(empty.get("hit_breakdown").is_none());
    assert_eq!(empty["metrics"]["combined_dps"], 0.);

    let replies = session(
        br#"{"op":"open_session","build":{}}
{"op":"eval","session_id":1,"metrics":["main_hand_avg_hit"]}
{"op":"eval","session_id":1,"metrics":["main_hand_avg_hit"],"sources":true}"#,
    );
    let plain = &replies[1]["result"];
    let detailed = &replies[2]["result"];
    assert_eq!(plain["metrics"], detailed["metrics"]);
    assert!(plain.get("hit_breakdown").is_none());
    assert_eq!(
        detailed["hit_breakdown"][0]["first_hit_stages"]["max"]["entry"][0],
        200.
    );
}

#[test]
fn stdio_plans_accept_typed_candidates_in_flat_requests() {
    let replies = session(
        br#"{"op":"open_session","build":{}}
{"op":"plan_supports","session_id":1,"candidates":[{"gem":"missing"}],"metric":"max_life","top_k":1}
{"op":"plan_passives","session_id":1,"candidates":[9],"metric":"max_mana","top_k":1}"#,
    );
    assert_eq!(replies[1]["result"]["incomplete"][0]["id"], "missing");
    assert_eq!(replies[2]["result"]["incomplete"][0]["id"], "9");
}

#[test]
fn stdio_recovers_before_running_the_embedded_session() {
    let mut input = b"\n{\"op\":\"open_session\",\"build\":{\"class_name\":\"\xff\"}}\n".to_vec();
    for n in [1 << 20, (1 << 20) + 1] {
        input.resize(input.len() + n, b'x');
        input.push(b'\n');
    }
    input.extend(stdout(&["--skill", "session"]).bytes());
    let replies = session(&input);
    assert_eq!(replies.len(), 7);
    for r in &replies[..3] {
        assert!(r["ok"] == false && r["error"].is_string());
    }
    assert!(replies[3..].iter().all(|r| r["ok"] == true));
    assert_eq!(replies[3]["result"]["session_id"], 1);
    assert_eq!(replies[5]["result"]["metrics"]["max_mana"], 300.0);
}

#[test]
fn inspect_diagnose_diff_apply_and_document_flag_work_offline() {
    let base = r#"{"base_life":500,"base_mana":300,"class_name":"Witch","level":20}"#;
    let target = r#"{"base_life":650,"base_mana":300,"class_name":"Witch","level":20}"#;

    let inspected = parse(stdout(&["inspect", "-b", base, "--compact"]));
    assert_eq!(inspected["complete"], true);
    assert_eq!(inspected["character"]["class_name"], "Witch");
    assert_eq!(inspected["metrics"]["max_life"], 514.0);

    let diag = parse(stdout(&["diagnose", "-b", base, "--compact"]));
    let codes: Vec<_> = diag["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["code"].as_str().unwrap())
        .collect();
    assert!(codes.contains(&"missing_main_skill"));
    assert!(codes.contains(&"uncapped_fire_res"));

    let diff = parse(stdout(&[
        "diff",
        "-b",
        base,
        "--other",
        target,
        "--metrics",
        "max_life",
        "--fields",
        "deltas",
        "--compact",
    ]));
    assert_eq!(diff["base_complete"], true);
    assert_eq!(diff["target_complete"], true);
    assert_eq!(diff["deltas"][0]["delta"], 150.0);

    // Default and CSV diff output must surface coverage status and unsupported counts on every row.
    let incomplete_target = r#"{"base_life":500,"base_mana":300,"class_name":"Witch","level":20,"packets":[{"instance_id":"u1","domain":{"kind":"passive"},"slots":[{"stat_id":"unmapped_future_stat","value":1}]}]}"#;
    let diff_csv = stdout(&[
        "diff",
        "-b",
        base,
        "--other",
        incomplete_target,
        "--metrics",
        "max_life",
    ]);
    assert!(
        diff_csv.starts_with(
            "metric,base,target,delta,pct,base_complete,target_complete,base_unsupported,target_unsupported\n"
        ),
        "{diff_csv}"
    );
    assert!(diff_csv.contains(",true,false,0,1\n"), "{diff_csv}");

    // Planner .build export -> import-planner --document round-trip preserves BuildMeta.
    let pack_path =
        std::env::temp_dir().join(format!("pobr-cli-planner-rt-{}.json", std::process::id()));
    let minimal_pack = pobr_core::GamePack {
        meta: pobr_core::PackMeta {
            schema_version: pobr_core::PACK_SCHEMA_VERSION,
            game_patch: "test".into(),
            realm: "international".into(),
            facts_sha256: "0".repeat(64),
        },
        stats: Vec::new(),
        mods: Vec::new(),
        csd: Vec::new(),
        skill_sets: Vec::new(),
        skill_levels: Vec::new(),
        passives: vec![pobr_core::PassiveNodeRecord {
            graph_id: 1,
            id: "witch595".into(),
            name: "WITCH".into(),
            is_keystone: false,
            is_notable: false,
            is_jewel_socket: false,
            is_attribute: false,
            is_quest_reward: false,
            ascendancy: None,
            unlock_constraint: None,
            is_blighted: false,
            is_free: false,
            multiple_choice_parent: None,
            granted_passive_points: 0,
            weapon_passive_points: 0,
            connections: vec![],
            stats: vec![],
            pos: Some((0, 0)),
        }],
        classes: Default::default(),
        base_items: Vec::new(),
        item_classes: Default::default(),
        monster_levels: Vec::new(),
        monster_varieties: Vec::new(),
        minion_level_scaling: Vec::new(),
        class_overrides: Default::default(),
        socket_grants: Default::default(),
        buff_templates: Default::default(),
        legacies: Default::default(),
        affinities: Default::default(),
        jewel_slots: Vec::new(),
        jewel_radii: Default::default(),
        constants: Default::default(),
        extra_constants: Default::default(),
        gem_effects: Default::default(),
        base_skill_effects: Default::default(),
        specific_gems: Default::default(),
        passive_skills: Default::default(),
        item_granted_skills: Default::default(),
        jewel_limits: Default::default(),
    };
    std::fs::write(&pack_path, serde_json::to_string(&minimal_pack).unwrap()).unwrap();
    let pack_str = pack_path.to_str().unwrap();

    // Ring 3 has a resolution route even when the passive grant is missing.
    let third_ring = r#"{"packets":[{"instance_id":"ring","domain":{"kind":"clipboard","slot":"jewellery","locale":"en"},"provenance":{"entity_id":"test-ring","ring":3},"slots":[]}]}"#;
    let routes = parse(stdout(&[
        "calc",
        "-b",
        third_ring,
        "--pack",
        pack_str,
        "--fields",
        "source_routes",
        "--compact",
    ]));
    assert_eq!(routes["source_routes"]["ring"][0]["kind"], "requires_grant");

    let input_doc = r#"{"build":{"class_name":"Witch","level":20},"meta":{"name":"Arc Test","notes":"Keep fire res capped"}}"#;
    let exported_raw = stdout(&["export-planner", input_doc, "--pack", pack_str]);
    let roundtrip = parse(stdout(&[
        "import-planner",
        &exported_raw,
        "--document",
        "--pack",
        pack_str,
        "--compact",
    ]));
    let _ = std::fs::remove_file(&pack_path);
    assert_eq!(roundtrip["meta"]["name"], "Arc Test");
    assert_eq!(roundtrip["meta"]["notes"], "Keep fire res capped");

    // TreeRequest with omitted `scope` deserializes via #[serde(default)] in serve --stdio.
    let no_scope_replies = session(
        br#"{"op":"open_session","build":{"base_life":500}}
{"op":"plan_tree","session_id":1,"request":{"mode":"paths"}}"#,
    );
    assert_eq!(no_scope_replies[0]["ok"], true);
    assert_eq!(no_scope_replies[1]["ok"], false);
    assert!(
        no_scope_replies[1]["error"]
            .as_str()
            .unwrap_or("")
            .contains("game pack"),
        "expected pack error instead of missing-field decode error: {no_scope_replies:?}"
    );

    // Reject duplicate stdin payloads, ambiguous mode + --request, and non-tabular CSV.
    run(
        &["plan", "tree", "power", "-b", "-", "--request", "-"],
        b"",
        2,
    );
    run(&["plan", "tree", "paths", "-b", base, "--csv"], b"", 2);
    run(
        &[
            "plan",
            "tree",
            "power",
            "-b",
            base,
            "--request",
            r#"{"scope":{},"mode":"paths"}"#,
            "--csv",
        ],
        b"",
        2,
    );
    run(
        &[
            "plan",
            "tree",
            "-b",
            base,
            "--request",
            r#"{"scope":{},"mode":"paths"}"#,
            "--csv",
        ],
        b"",
        2,
    );

    // Verify CatalogPage JSON round-trip when `colour == 0` is omitted.
    let page = pobr_planner::CatalogPage {
        kind: pobr_planner::CatalogKind::Skills,
        total: 1,
        items: vec![pobr_planner::CatalogItem {
            id: "ArcPlayer".into(),
            name: "Arc".into(),
            kind: pobr_planner::CatalogKind::Skills,
            tags: vec!["Spell".into()],
            detail: pobr_planner::CatalogItemDetail::Skill {
                base_id: None,
                base_skill_effect: None,
                colour: 0,
                allowed: vec![],
                gem_families: vec![],
                is_lineage: false,
                uncraftable_gem: false,
            },
        }],
    };
    let encoded = serde_json::to_string(&page).unwrap();
    assert!(!encoded.contains("\"colour\""));
    let decoded: pobr_planner::CatalogPage = serde_json::from_str(&encoded).unwrap();
    assert_eq!(decoded, page);

    let patch = r#"{"op":"add_packet","packet":{"instance_id":"ex","domain":{"kind":"passive"},"slots":[{"stat_id":"base_maximum_life","value":75}]}}"#;
    let applied = parse(stdout(&[
        "apply",
        "-b",
        base,
        "--patch",
        patch,
        "--metrics",
        "max_life",
        "--compact",
    ]));
    assert_eq!(applied["complete"], true);
    assert_eq!(applied["what_if"]["deltas"][0]["delta"], 75.0);
    assert_eq!(applied["build"]["packets"].as_array().unwrap().len(), 1);

    let code = pobr_core::build_export::encode_pob_xml(
        r#"<PathOfBuilding><Build level="18" className="Witch"/></PathOfBuilding>"#,
    )
    .unwrap();
    let doc = parse(stdout(&["import-code", &code, "--document", "--compact"]));
    assert_eq!(doc["build"]["level"], 18);
    assert!(doc["meta"].is_object());
    let from_doc = parse(stdout(&["inspect", "-b", &doc.to_string(), "--compact"]));
    assert_eq!(from_doc["character"]["meta_present"], true);
    assert_eq!(from_doc["character"]["level"], 18);

    let replies = session(
        br#"{"op":"open_session","build":{"base_life":500}}
{"op":"open_session","build":{"base_life":620}}
{"op":"inspect","session_id":1}
{"op":"diagnose","session_id":1,"deep":false}
{"op":"diff","base_session_id":1,"target_session_id":2,"metrics":["max_life"]}
{"op":"apply_patches","session_id":1,"patches":[{"op":"add_packet","packet":{"instance_id":"p","domain":{"kind":"passive"},"slots":[{"stat_id":"base_maximum_life","value":40}]}}],"metrics":["max_life"]}"#,
    );
    assert!(replies.iter().all(|r| r["ok"] == true), "{replies:?}");
    assert_eq!(replies[2]["result"]["metrics"]["max_life"], 500.0);
    assert_eq!(replies[4]["result"]["deltas"][0]["delta"], 120.0);
    assert_eq!(replies[5]["result"]["what_if"]["deltas"][0]["delta"], 40.0);
}
