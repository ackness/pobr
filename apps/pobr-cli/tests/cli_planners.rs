//! End-to-end binary tests for all 17 Rust planners wired into `pobr` CLI:
//! - `pobr optimize supports` (`optimize_supports` + `--compare` -> `compare_supports`)
//! - `pobr optimize passives` (`plan_passives`)
//! - `pobr optimize jewel-passives` (`plan_jewel_passives`)
//! - `pobr optimize equipment` (`plan_equipment`)
//! - `pobr optimize gems` (`plan_gem_upgrades`)
//! - `pobr optimize affixes` (`optimize_trade_affixes`)
//! - `pobr optimize priority` (`trade_priority`)
//! - `pobr trade weights` (`trade_weights`)
//! - `pobr trade score` (`score_trade_items`)
//! - `pobr trade url` (`build_trade_url` + `--gem` -> `build_gem_trade_url`)
//! - `pobr item fit` (`fit_equipment`)
//! - `pobr item craft-base` (`craft_base_text`)
//! - `pobr item edit-lines` (`edit_item_lines`)
//! - `pobr calc compare` (`compare_builds`)
//! - `pobr config list --relevant` (`resolve_config`)

use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::{Value, json};

const POBR_BIN: &str = env!("CARGO_BIN_EXE_pobr");
const ICE_SHOT_CODE: &str = include_str!(
    "../../../examples/reference-builds/current/builds/user-2026-12-14-shadow-assassin-ice-shot-0ddd08bf0789/code.txt"
);

static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

fn temp_dir(tag: &str) -> PathBuf {
    let id = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "pobr-cli-planners-{tag}-{}-{id}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn pobr_cmd() -> Command {
    let mut cmd = Command::new(POBR_BIN);
    cmd.env_remove("POBR_BUILD")
        .env_remove("POBR_ACTIVE_BUILD_FILE")
        .env(
            "XDG_CONFIG_HOME",
            std::env::temp_dir().join(format!("pobr-test-empty-xdg-{}", std::process::id())),
        );
    cmd
}

fn run_pobr(args: &[&str]) -> Output {
    pobr_cmd().args(args).output().expect("run pobr")
}

fn run_pobr_stdin(args: &[&str], stdin_data: &str) -> Output {
    let mut child = pobr_cmd()
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn pobr");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(stdin_data.as_bytes())
        .unwrap();
    child.wait_with_output().expect("wait pobr")
}

fn stdout_str(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn stderr_str(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

fn assert_ok(out: &Output, ctx: &str) -> String {
    assert_eq!(
        out.status.code(),
        Some(0),
        "{ctx} failed (exit={:?})\nstdout:\n{}\nstderr:\n{}",
        out.status.code(),
        stdout_str(out),
        stderr_str(out)
    );
    stdout_str(out)
}

fn parse_json_stdout(out: &Output, ctx: &str) -> Value {
    let s = assert_ok(out, ctx);
    serde_json::from_str(&s).unwrap_or_else(|e| panic!("{ctx}: invalid JSON: {e}\n{s}"))
}

fn import_ice_shot(dir: &std::path::Path, name: &str) -> PathBuf {
    let build_path = dir.join(name);
    let out = run_pobr_stdin(
        &["build", "import", "-", "-o", build_path.to_str().unwrap()],
        ICE_SHOT_CODE.trim(),
    );
    assert_ok(&out, "import ice shot");
    build_path
}

const SAMPLE_RING: &str = "\
Rarity: RARE
Planner Test Loop
Iron Ring
--------
Item Level: 82
--------
+60 to maximum Life
+35% to Cold Resistance
Adds 8 to 15 Cold Damage to Attacks
";

const SAMPLE_RING_2: &str = "\
Rarity: RARE
Second Test Band
Ruby Ring
--------
Item Level: 82
--------
+25% to Fire Resistance (implicit)
--------
+40 to maximum Life
+20% to Lightning Resistance
";

// ---------------------------------------------------------------------------
// 1. `pobr optimize supports` (beam search + `--compare`) & `optimize gems`
// ---------------------------------------------------------------------------

#[test]
fn optimize_supports_and_gems_work_in_csv_and_json() {
    let dir = temp_dir("supports-gems");
    let build = import_ice_shot(&dir, "hero.pobr.json");
    let b = build.to_str().unwrap();

    // Support beam search (CSV default)
    let sup_csv = assert_ok(
        &run_pobr(&[
            "optimize",
            "supports",
            "-b",
            b,
            "--objective",
            "dps",
            "--limit",
            "5",
        ]),
        "optimize supports csv",
    );
    assert_eq!(
        sup_csv.lines().next(),
        Some("rank,gems,dps,dps_pct,ehp,ehp_pct,feasible")
    );
    assert!(sup_csv.lines().count() >= 2 && sup_csv.lines().count() <= 6);
    for line in sup_csv.lines().skip(1) {
        let gems_col = line.split(',').nth(1).unwrap_or("");
        assert!(!gems_col.is_empty(), "empty gems column: {line}");
        assert!(
            !gems_col.contains("Support") && !gems_col.contains("Player"),
            "expected human support gem names instead of raw skill_id: {line}"
        );
    }

    // Support beam search (--json + --exclude)
    let sup_json = parse_json_stdout(
        &run_pobr(&[
            "optimize",
            "supports",
            "-b",
            b,
            "--capacity",
            "2",
            "--no-lineage",
            "--exclude",
            "Brutality",
            "--json",
        ]),
        "optimize supports json",
    );
    assert_eq!(sup_json["kind"], "optimize_supports");
    assert!(sup_json["evaluated"].as_u64().unwrap_or(0) > 0);

    // Support `--compare` -> `compare_supports`
    let cmp_csv = assert_ok(
        &run_pobr(&["optimize", "supports", "-b", b, "--compare", "Brutality"]),
        "optimize supports --compare csv",
    );
    assert_eq!(
        cmp_csv.lines().next(),
        Some("rank,gems,dps,dps_pct,ehp,ehp_pct,feasible")
    );
    assert!(cmp_csv.lines().count() >= 2, "{cmp_csv}");
    assert!(
        cmp_csv.contains("Brutality I"),
        "expected human gem name in --compare CSV:\n{cmp_csv}"
    );
    assert!(
        !cmp_csv.contains("SupportBrutalityPlayer"),
        "raw skill_id leaked into --compare CSV:\n{cmp_csv}"
    );

    // Docs/skill example `--compare "Rapid Attacks,Elemental Armament"` (Text output)
    let cmp_docs_text = assert_ok(
        &run_pobr(&[
            "optimize",
            "supports",
            "-b",
            b,
            "--compare",
            "Rapid Attacks,Elemental Armament",
            "--text",
        ]),
        "optimize supports --compare docs example text",
    );
    assert!(cmp_docs_text.contains("Rapid Attacks I"), "{cmp_docs_text}");
    assert!(
        cmp_docs_text.contains("Elemental Armament I"),
        "{cmp_docs_text}"
    );
    assert!(
        !cmp_docs_text.contains("SupportRapidAttacksPlayer")
            && !cmp_docs_text.contains("SupportElementalArmamentPlayer"),
        "raw skill_id leaked into --compare text:\n{cmp_docs_text}"
    );

    let cmp_json = parse_json_stdout(
        &run_pobr(&[
            "optimize",
            "supports",
            "-b",
            b,
            "--compare",
            "Brutality",
            "--json",
        ]),
        "optimize supports --compare json",
    );
    assert_eq!(cmp_json["kind"], "compare_supports");

    // `pobr optimize gems` -> `plan_gem_upgrades`
    let gems_csv = assert_ok(
        &run_pobr(&["optimize", "gems", "-b", b, "--limit", "10"]),
        "optimize gems csv",
    );
    assert_eq!(
        gems_csv.lines().next(),
        Some("rank,group,gem,from_lvl,to_lvl,dps_pct")
    );
    let gems_json = parse_json_stdout(
        &run_pobr(&["optimize", "gems", "-b", b, "--json"]),
        "optimize gems json",
    );
    assert_eq!(gems_json["kind"], "plan_gem_upgrades");
    assert!(gems_json["plans"].is_array());

    let _ = fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------
// 2. `pobr optimize passives`, `jewel-passives`, and `equipment`
// ---------------------------------------------------------------------------

#[test]
fn optimize_passives_jewels_and_equipment() {
    let dir = temp_dir("passives-equip");
    let build = import_ice_shot(&dir, "hero.pobr.json");
    let b = build.to_str().unwrap();

    // `pobr optimize passives` (allocate + refund)
    let pas_csv = assert_ok(
        &run_pobr(&[
            "optimize",
            "passives",
            "-b",
            b,
            "--points",
            "1",
            "--objective",
            "dps",
            "--limit",
            "5",
        ]),
        "optimize passives csv",
    );
    assert_eq!(
        pas_csv.lines().next(),
        Some("rank,action,add_nodes,remove_nodes,points,dps_pct,life_pct,ehp_pct,feasible")
    );
    let pas_json = parse_json_stdout(
        &run_pobr(&[
            "optimize", "passives", "-b", b, "--points", "1", "--refund", "--json",
        ]),
        "optimize passives --refund json",
    );
    assert_eq!(pas_json["kind"], "plan_passives");
    assert!(pas_json["plans"].is_array());

    // `pobr optimize jewel-passives` (clear weapon-exclusive nodes on a copy first)
    let jewel_build = import_ice_shot(&dir, "jewel_hero.pobr.json");
    let jb = jewel_build.to_str().unwrap();
    assert_ok(
        &run_pobr(&[
            "-b",
            jb,
            "build",
            "patch",
            r#"{"op":"equipment","exclusive_nodes":[[],[]],"third_exclusive_nodes":[]}"#,
        ]),
        "clear weapon-exclusive nodes for jewel planning",
    );
    let jewel_raw = "\
Rarity: RARE
Test Shard
Emerald
--------
10% increased Attack Speed with Bows
+10% to Cold Resistance
";
    let jewel_csv = assert_ok(
        &run_pobr(&[
            "optimize",
            "jewel-passives",
            "-b",
            jb,
            "--inline",
            jewel_raw,
            "--points",
            "1",
            "--limit",
            "5",
        ]),
        "optimize jewel-passives csv",
    );
    assert_eq!(
        jewel_csv.lines().next(),
        Some("rank,socket,jewel,add_nodes,remove_nodes,points,dps_pct,ehp_pct,feasible")
    );
    let jewel_json = parse_json_stdout(
        &run_pobr(&[
            "optimize",
            "jewel-passives",
            "-b",
            jb,
            "--inline",
            jewel_raw,
            "--points",
            "1",
            "--json",
        ]),
        "optimize jewel-passives json",
    );
    assert_eq!(jewel_json["kind"], "plan_jewel_passives");

    // `pobr optimize equipment` (JSON candidates file via stdin)
    let eq_candidates = json!([
        {
            "id": "cand-ring-1",
            "item_id": "cand-ring-1",
            "label": "Planner Test Loop",
            "slot": "ring1",
            "text": SAMPLE_RING
        },
        {
            "id": "cand-ring-2",
            "item_id": "cand-ring-2",
            "label": "Second Test Band",
            "slot": "ring2",
            "text": SAMPLE_RING_2
        }
    ])
    .to_string();
    let eq_csv = assert_ok(
        &run_pobr_stdin(
            &[
                "optimize",
                "equipment",
                "-b",
                b,
                "--file",
                "-",
                "--limit",
                "5",
            ],
            &eq_candidates,
        ),
        "optimize equipment csv",
    );
    assert_eq!(
        eq_csv.lines().next(),
        Some("rank,slots,items,dps_pct,ehp_pct,life_delta,feasible")
    );
    assert!(eq_csv.lines().count() >= 2, "{eq_csv}");

    let eq_json = parse_json_stdout(
        &run_pobr_stdin(
            &["optimize", "equipment", "-b", b, "--file", "-", "--json"],
            &eq_candidates,
        ),
        "optimize equipment json",
    );
    assert_eq!(eq_json["kind"], "plan_equipment");
    assert!(!eq_json["plans"].as_array().unwrap().is_empty());

    let _ = fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------
// 3. `pobr optimize affixes|priority` & offline `pobr trade weights|score|url`
// ---------------------------------------------------------------------------

#[test]
fn optimize_affixes_priority_and_offline_trade_commands() {
    let dir = temp_dir("trade-affixes");
    let build = import_ice_shot(&dir, "hero.pobr.json");
    let b = build.to_str().unwrap();

    // `pobr optimize affixes`
    let aff_csv = assert_ok(
        &run_pobr(&[
            "--offline",
            "optimize",
            "affixes",
            "-b",
            b,
            "--slot",
            "ring1",
            "--max-evaluations",
            "20",
            "--limit",
            "5",
        ]),
        "optimize affixes csv",
    );
    assert_eq!(
        aff_csv.lines().next(),
        Some("rank,affixes,dps_pct,ehp_pct,score")
    );
    assert!(
        aff_csv.lines().count() >= 2,
        "expected non-empty optimize affixes rows:\n{aff_csv}"
    );

    // `pobr optimize affixes --no-combinations` falls back to single-affix weighted rows (CSV + Text)
    let aff_no_combo_csv = assert_ok(
        &run_pobr(&[
            "--offline",
            "optimize",
            "affixes",
            "-b",
            b,
            "--slot",
            "ring1",
            "--no-combinations",
            "--max-evaluations",
            "20",
            "--limit",
            "5",
        ]),
        "optimize affixes --no-combinations csv",
    );
    assert_eq!(
        aff_no_combo_csv.lines().next(),
        Some("rank,affixes,dps_pct,ehp_pct,score")
    );
    assert!(
        aff_no_combo_csv.lines().count() >= 2 && aff_no_combo_csv.lines().count() <= 6,
        "expected single-affix fallback rows for --no-combinations:\n{aff_no_combo_csv}"
    );
    let first_aff_row = aff_no_combo_csv.lines().nth(1).unwrap();
    assert!(
        first_aff_row.starts_with("1,")
            && !first_aff_row.starts_with("1,,")
            && !first_aff_row.ends_with(','),
        "expected rank, affix line, and score in fallback row:\n{aff_no_combo_csv}"
    );

    let aff_no_combo_text = assert_ok(
        &run_pobr(&[
            "--offline",
            "optimize",
            "affixes",
            "-b",
            b,
            "--slot",
            "ring1",
            "--no-combinations",
            "--max-evaluations",
            "20",
            "--limit",
            "5",
            "--text",
        ]),
        "optimize affixes --no-combinations text",
    );
    assert!(
        aff_no_combo_text.contains("baseline:"),
        "{aff_no_combo_text}"
    );
    assert!(
        aff_no_combo_text.contains("#1 "),
        "expected ranked single-affix fallback rows in text output:\n{aff_no_combo_text}"
    );

    let aff_json = parse_json_stdout(
        &run_pobr(&[
            "--offline",
            "optimize",
            "affixes",
            "-b",
            b,
            "--slot",
            "ring1",
            "--max-evaluations",
            "20",
            "--json",
        ]),
        "optimize affixes json",
    );
    assert_eq!(aff_json["kind"], "optimize_trade_affixes");

    // `pobr optimize priority`
    let pri_csv = assert_ok(
        &run_pobr(&[
            "--offline",
            "optimize",
            "priority",
            "-b",
            b,
            "--slots",
            "ring1,gems",
            "--max-evaluations-per-slot",
            "16",
            "--limit",
            "5",
        ]),
        "optimize priority csv",
    );
    assert_eq!(
        pri_csv.lines().next(),
        Some("rank,slot,gain_pct,top_affix,note")
    );
    assert!(
        pri_csv.lines().any(|l| l.contains(",ring1,")),
        "optimize priority must include ring1 position, got:\n{pri_csv}"
    );

    // Regression checks (#11, #24, #25e, #25f, #30, #32):
    // Unknown display stat typo in --objective fails with bad_request (exit 2).
    assert_eq!(
        run_pobr(&[
            "trade",
            "weights",
            "-b",
            b,
            "--slot",
            "ring1",
            "--objective",
            "eph"
        ])
        .status
        .code(),
        Some(2)
    );
    // `"gems"` is accepted only in `optimize priority`, not in `trade weights`.
    assert_eq!(
        run_pobr(&["trade", "weights", "-b", b, "--slot", "gems"])
            .status
            .code(),
        Some(2)
    );
    // Active skill name in `optimize supports --compare` is rejected (support-only).
    assert_eq!(
        run_pobr(&["optimize", "supports", "-b", b, "--compare", "Ice Shot"])
            .status
            .code(),
        Some(2)
    );
    // Out-of-range `--points` fails cleanly with exit 2 instead of silently clamping.
    assert_eq!(
        run_pobr(&["optimize", "passives", "-b", b, "--points", "0"])
            .status
            .code(),
        Some(2)
    );
    assert_eq!(
        run_pobr(&["optimize", "passives", "-b", b, "--points", "99"])
            .status
            .code(),
        Some(2)
    );
    // Invalid `--sort` on `optimize variants` fails with exit 2.
    assert_eq!(
        run_pobr(&[
            "optimize",
            "variants",
            "-b",
            b,
            "--mod",
            "+50 to maximum Life",
            "--sort",
            "bogus"
        ])
        .status
        .code(),
        Some(2)
    );
    // Negative `--max-price` and empty `--gem` fail with exit 2.
    assert_eq!(
        run_pobr(&["trade", "url", "--gem", "Ice Shot", "--max-price", "-5"])
            .status
            .code(),
        Some(2)
    );
    assert_eq!(
        run_pobr(&["trade", "url", "--gem", "   "]).status.code(),
        Some(2)
    );
    // Invalid JSON array entry in `trade score` fails with exit 2 instead of silently skipping.
    assert_eq!(
        run_pobr_stdin(&["trade", "score", "--weights", "[]", "-"], "[123]")
            .status
            .code(),
        Some(2)
    );

    // `pobr trade weights` (100% offline — works with `--offline`)
    let w_csv = assert_ok(
        &run_pobr(&[
            "--offline",
            "trade",
            "weights",
            "-b",
            b,
            "--slot",
            "ring1",
            "--max-evaluations",
            "20",
            "--limit",
            "10",
        ]),
        "trade weights csv",
    );
    assert_eq!(
        w_csv.lines().next(),
        Some("rank,stat_id,affix,weight,dps_pct,ehp_pct")
    );
    assert!(w_csv.lines().count() >= 2, "{w_csv}");

    let w_json_text = assert_ok(
        &run_pobr(&[
            "--offline",
            "trade",
            "weights",
            "-b",
            b,
            "--slot",
            "ring1",
            "--max-evaluations",
            "20",
            "--json",
        ]),
        "trade weights json",
    );
    let w_val: Value = serde_json::from_str(&w_json_text).unwrap();
    assert_eq!(w_val["kind"], "trade_weights");
    let weights_file = dir.join("ring1-weights.json");
    fs::write(&weights_file, &w_json_text).unwrap();

    // `pobr trade score` with stdin items + build evaluation AND with `--weights`
    let two_items = format!("{SAMPLE_RING}\n{SAMPLE_RING_2}");
    let score_csv = assert_ok(
        &run_pobr_stdin(
            &[
                "--offline",
                "trade",
                "score",
                "-b",
                b,
                "--slot",
                "ring1",
                "--weights",
                weights_file.to_str().unwrap(),
                "-",
            ],
            &two_items,
        ),
        "trade score csv",
    );
    assert_eq!(
        score_csv.lines().next(),
        Some("rank,name,base,score,dps_pct,ehp_pct")
    );
    assert_eq!(score_csv.lines().count(), 3, "{score_csv}");

    let score_json = parse_json_stdout(
        &run_pobr_stdin(
            &[
                "--offline",
                "trade",
                "score",
                "--weights",
                weights_file.to_str().unwrap(),
                "-",
                "--json",
            ],
            &two_items,
        ),
        "trade score json",
    );
    assert_eq!(score_json["kind"], "score_trade_items");
    assert_eq!(score_json["scores"].as_array().map(Vec::len), Some(2));

    // `pobr trade url` for slot (`intl` & `cn`) and for `--gem` (100% offline!)
    let url_kv = assert_ok(
        &run_pobr(&[
            "--offline",
            "trade",
            "url",
            "-b",
            b,
            "--slot",
            "ring1",
            "--weights",
            weights_file.to_str().unwrap(),
            "--realm",
            "intl",
        ]),
        "trade url slot kv",
    );
    assert!(
        url_kv.contains("https://www.pathofexile.com/trade2/search/"),
        "{url_kv}"
    );

    let url_json = parse_json_stdout(
        &run_pobr(&[
            "--offline",
            "trade",
            "url",
            "-b",
            b,
            "--slot",
            "ring1",
            "--weights",
            weights_file.to_str().unwrap(),
            "--realm",
            "cn",
            "--json",
        ]),
        "trade url slot cn json",
    );
    assert_eq!(url_json["kind"], "build_trade_url");
    assert!(
        url_json["url"]
            .as_str()
            .unwrap_or("")
            .starts_with("https://poe.game.qq.com/trade2/search/")
    );

    let gem_url_json = parse_json_stdout(
        &run_pobr(&[
            "--offline",
            "trade",
            "url",
            "--gem",
            "Ice Shot",
            "--level",
            "20",
            "--quality",
            "20",
            "--realm",
            "intl",
            "--json",
        ]),
        "trade url --gem json",
    );
    assert_eq!(gem_url_json["kind"], "build_gem_trade_url");
    assert!(
        gem_url_json["url"]
            .as_str()
            .unwrap_or("")
            .starts_with("https://www.pathofexile.com/trade2/search/")
    );

    let _ = fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------
// 4. `pobr item fit|craft-base|edit-lines`, `calc compare`, `config list --relevant`
// ---------------------------------------------------------------------------

#[test]
fn item_fit_craft_edit_lines_calc_compare_and_resolve_config() {
    let dir = temp_dir("item-compare-cfg");
    let build_a = import_ice_shot(&dir, "build_a.pobr.json");
    let build_b = import_ice_shot(&dir, "build_b.pobr.json");
    let a = build_a.to_str().unwrap();
    let b = build_b.to_str().unwrap();

    // `pobr item fit` via stdin
    let fit_csv = assert_ok(
        &run_pobr_stdin(&["item", "fit", "-", "-b", a], SAMPLE_RING),
        "item fit csv",
    );
    assert_eq!(
        fit_csv.lines().next(),
        Some("slot,fits,dps_pct,ehp_pct,reason")
    );
    assert!(fit_csv.contains("ring1,true"), "{fit_csv}");

    let fit_json = parse_json_stdout(
        &run_pobr_stdin(&["item", "fit", "-", "-b", a, "--json"], SAMPLE_RING),
        "item fit json",
    );
    assert_eq!(fit_json["kind"], "fit_equipment");

    // `pobr item craft-base`
    let crafted = assert_ok(
        &run_pobr(&[
            "item",
            "craft-base",
            "Iron Ring",
            "--rarity",
            "RARE",
            "--ilvl",
            "82",
        ]),
        "item craft-base text",
    );
    assert!(crafted.contains("Iron Ring"), "{crafted}");
    assert!(crafted.contains("Item Level: 82"), "{crafted}");

    let crafted_json = parse_json_stdout(
        &run_pobr(&["item", "craft-base", "Iron Ring", "--json"]),
        "item craft-base json",
    );
    assert_eq!(crafted_json["kind"], "craft_base_text");

    // `pobr item edit-lines`: inspect, lossless edit preserving `{tags}`, and atomic slot save
    let tagged_ring = "\
Rarity: RARE
Tagged Band
Iron Ring
--------
{tags:life}+40 to maximum Life
+25% to Fire Resistance
";
    assert_ok(
        &run_pobr_stdin(
            &["item", "equip", "ring1", "-", "-b", b, "--raw"],
            tagged_ring,
        ),
        "equip tagged ring on build_b",
    );

    let inspect_csv = assert_ok(
        &run_pobr(&["item", "edit-lines", "ring1", "-b", b]),
        "item edit-lines inspect",
    );
    assert_eq!(inspect_csv.lines().next(), Some("index,end,kind,text"));
    assert!(inspect_csv.contains("+40 to maximum Life"), "{inspect_csv}");

    // Find the row index containing `+40 to maximum Life`
    let life_idx = inspect_csv
        .lines()
        .skip(1)
        .find(|line| line.contains("+40 to maximum Life"))
        .and_then(|line| line.split(',').next())
        .expect("life row index")
        .to_string();

    // File/stdin `--json` returns full PlanResponse::EditItemLines preserving `{tags:life}`
    let stdin_edited_json = parse_json_stdout(
        &run_pobr_stdin(
            &[
                "item",
                "edit-lines",
                "-",
                "--set",
                &format!("{life_idx}=+95 to maximum Life"),
                "--add",
                "+30% to Cold Resistance",
                "--json",
            ],
            tagged_ring,
        ),
        "item edit-lines stdin json",
    );
    assert_eq!(stdin_edited_json["kind"], "edit_item_lines");
    let edited_text = stdin_edited_json["text"].as_str().unwrap();
    assert!(
        edited_text.contains("{tags:life}+95 to maximum Life"),
        "{edited_text}"
    );
    assert!(
        edited_text.contains("+30% to Cold Resistance"),
        "{edited_text}"
    );

    // Dry-run on build slot does not modify build_b
    let before_edit = fs::read_to_string(&build_b).unwrap();
    assert_ok(
        &run_pobr(&[
            "item",
            "edit-lines",
            "ring1",
            "-b",
            b,
            "--set",
            &format!("{life_idx}=+95 to maximum Life"),
            "--add",
            "+30% to Cold Resistance",
            "--dry-run",
        ]),
        "item edit-lines --dry-run",
    );
    assert_eq!(fs::read_to_string(&build_b).unwrap(), before_edit);

    // Real build-slot edit persists atomically and preserves `{tags:life}`
    assert_ok(
        &run_pobr(&[
            "item",
            "edit-lines",
            "ring1",
            "-b",
            b,
            "--set",
            &format!("{life_idx}=+95 to maximum Life"),
            "--add",
            "+30% to Cold Resistance",
        ]),
        "item edit-lines save build slot",
    );

    // Confirm persisted in build_b via `pobr item get ring1 --json`
    let persisted = parse_json_stdout(
        &run_pobr(&["item", "get", "ring1", "-b", b, "--json"]),
        "item get ring1 json",
    );
    let saved_text = persisted["text"].as_str().unwrap_or("");
    assert!(
        saved_text.contains("{tags:life}+95 to maximum Life"),
        "{saved_text}"
    );
    assert!(
        saved_text.contains("+30% to Cold Resistance"),
        "{saved_text}"
    );

    // `pobr calc compare` (CSV default, `--basis a`, `--text`, `--json`)
    let cmp_csv = assert_ok(&run_pobr(&["calc", "compare", a, b]), "calc compare csv");
    assert_eq!(
        cmp_csv.lines().next(),
        Some("stat_id,label,build_a,build_b,delta,delta_pct")
    );
    assert!(cmp_csv.lines().count() >= 2, "{cmp_csv}");

    let cmp_text = assert_ok(
        &run_pobr(&["calc", "compare", a, b, "--basis", "a", "--text"]),
        "calc compare --text",
    );
    assert!(cmp_text.contains("basis: a"), "{cmp_text}");
    assert!(cmp_text.contains("structural:"), "{cmp_text}");

    let cmp_json = parse_json_stdout(
        &run_pobr(&["calc", "compare", a, b, "--json"]),
        "calc compare --json",
    );
    assert_eq!(cmp_json["kind"], "compare_builds");
    assert!(cmp_json["structural"].is_object());

    // `pobr config list --relevant --json` (`resolve_config`)
    let all_cfg_json = parse_json_stdout(
        &run_pobr(&["config", "list", "-b", a, "--json"]),
        "config list all json",
    );
    let rel_cfg_json = parse_json_stdout(
        &run_pobr(&["config", "list", "-b", a, "--relevant", "--json"]),
        "config list --relevant json",
    );
    let all_arr = all_cfg_json.as_array().expect("all config array");
    let rel_arr = rel_cfg_json.as_array().expect("relevant config array");
    assert!(!rel_arr.is_empty());
    assert!(
        rel_arr.len() < all_arr.len(),
        "expected --relevant to filter options"
    );
    assert!(
        rel_arr
            .iter()
            .all(|row| row["visible"] == true && row["applicable"].is_string())
    );

    let _ = fs::remove_dir_all(&dir);
}
