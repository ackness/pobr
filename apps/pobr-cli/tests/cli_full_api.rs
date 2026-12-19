//! End-to-end binary tests for Wave 2 browser-parity CLI commands:
//! - `pobr build patch|set-character|loadout`
//! - `pobr calc run|breakdown|descriptors|attribution|usage|skills|minimal`
//! - `pobr tree show|search|preview|allocate|deallocate|set-attr|connectivity|jewel|power`
//! - `pobr item list|get|equip|unequip|flask|parse|classify|normalize|augment-info|runes|reforge-runes|unique|import-trade`
//! - `pobr skill list|add-group|remove-group|toggle-group|set-main|gem|compatible`
//! - `pobr config list|get|set|unset|custom-mod|party`
//! - `pobr optimize variants`
//! - `pobr catalog` (all 11 subcommands)
//! - `pobr mod parse|explain` & `pobr i18n translate|parse|name`
//! - `pobr --skill [topic]` budget, topic list, and zero-MCP / `pobr` naming invariants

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
        "pobr-cli-full-api-{tag}-{}-{id}",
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

// ---------------------------------------------------------------------------
// 1. `pobr build patch`, `set-character`, `loadout`
// ---------------------------------------------------------------------------

#[test]
fn build_patch_set_character_and_loadouts() {
    let dir = temp_dir("build-edit");
    let build = import_ice_shot(&dir, "hero.pobr.json");
    let b = build.to_str().unwrap();

    // Dry-run patch leaves file untouched.
    let before = fs::read_to_string(&build).unwrap();
    let dry = run_pobr(&[
        "-b",
        b,
        "build",
        "patch",
        r#"{"op":"character","level":98}"#,
        "--dry-run",
        "--json",
    ]);
    let dry_val = parse_json_stdout(&dry, "build patch --dry-run");
    assert_eq!(dry_val["dry_run"], true);
    assert_eq!(fs::read_to_string(&build).unwrap(), before);

    // Invalid patch returns exit 2 and does not modify file.
    let bad = run_pobr(&["-b", b, "build", "patch", "not-json", "--json"]);
    assert_eq!(bad.status.code(), Some(2));
    assert_eq!(fs::read_to_string(&build).unwrap(), before);

    // Real patch via stdin updates file atomically.
    let patched = run_pobr_stdin(
        &["-b", b, "build", "patch", "--file", "-"],
        r#"{"op":"character","level":96}"#,
    );
    assert_ok(&patched, "build patch stdin");

    // `set-character` updates level and ascendancy, and rejects removed PoE1 `--bandit`/`--pantheon`.
    let sc = run_pobr(&[
        "-b",
        b,
        "build",
        "set-character",
        "--level",
        "97",
        "--ascendancy",
        "none",
    ]);
    assert_ok(&sc, "build set-character");

    let show = parse_json_stdout(
        &run_pobr(&["build", "show", b, "--full", "--json"]),
        "build show --full",
    );
    assert_eq!(show["state"]["character"]["level"], 97);
    assert_eq!(show["state"]["character"]["ascendancy_name"], "");

    let poe1_flag = run_pobr(&["-b", b, "build", "set-character", "--bandit", "oak"]);
    assert_eq!(poe1_flag.status.code(), Some(2));

    // Loadout lifecycle: list -> copy -> rename -> switch -> delete.
    let list_csv = assert_ok(&run_pobr(&["build", "loadout", "list", b]), "loadout list");
    assert_eq!(list_csv.lines().next(), Some("index,name,active"));
    assert!(list_csv.lines().count() >= 2);

    assert_ok(
        &run_pobr(&["-b", b, "build", "loadout", "copy", "Bossing"]),
        "loadout copy",
    );
    assert_ok(
        &run_pobr(&[
            "-b",
            b,
            "build",
            "loadout",
            "rename",
            "Uber Bossing",
            "--target",
            "1",
        ]),
        "loadout rename",
    );
    assert_ok(
        &run_pobr(&["-b", b, "build", "loadout", "switch", "1"]),
        "loadout switch 1",
    );
    let list_after = assert_ok(
        &run_pobr(&["build", "loadout", "list", b]),
        "loadout list after switch",
    );
    assert!(list_after.contains("1,Uber Bossing,true"), "{list_after}");

    assert_ok(
        &run_pobr(&["-b", b, "build", "loadout", "switch", "0"]),
        "loadout switch 0",
    );
    assert_ok(
        &run_pobr(&["-b", b, "build", "loadout", "delete", "1"]),
        "loadout delete 1",
    );
    let list_final = assert_ok(
        &run_pobr(&["build", "loadout", "list", b]),
        "loadout list final",
    );
    assert!(!list_final.contains("Uber Bossing"), "{list_final}");

    let _ = fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------
// 2. `pobr calc` (all 7 subcommands)
// ---------------------------------------------------------------------------

#[test]
fn calc_commands_run_breakdown_descriptors_attribution_usage_skills_and_minimal() {
    let dir = temp_dir("calc");
    let build = import_ice_shot(&dir, "calc.pobr.json");
    let b = build.to_str().unwrap();

    // `calc descriptors` works with zero game data!
    let desc_out = pobr_cmd()
        .env("POBR_DATA_ROOT", "/nonexistent/pobr-data")
        .args(["calc", "descriptors"])
        .output()
        .unwrap();
    let desc_csv = assert_ok(&desc_out, "calc descriptors zero-data");
    assert_eq!(desc_csv.lines().next(), Some("stat_id,label,section"));
    assert!(desc_csv.contains("TotalDPS"), "{desc_csv}");

    // `calc run`: concise summary (default), CSV (`--csv`), and full JSON (`--json`).
    let run_kv = assert_ok(&run_pobr(&["calc", "run", b]), "calc run default");
    assert!(run_kv.contains("character:"), "{run_kv}");
    assert!(run_kv.contains("main_skill:"), "{run_kv}");
    assert!(run_kv.contains("dps:"), "{run_kv}");
    assert!(
        run_kv.contains("pools:") && run_kv.contains("life="),
        "{run_kv}"
    );

    let run_csv = assert_ok(&run_pobr(&["calc", "run", b, "--csv"]), "calc run --csv");
    assert_eq!(run_csv.lines().next(), Some("stat_id,label,value"));
    assert!(run_csv.contains("TotalDPS,"), "{run_csv}");

    let run_json = parse_json_stdout(
        &run_pobr(&[
            "calc",
            "run",
            b,
            "--full-dps",
            "--skill",
            "IceShotPlayer",
            "--part",
            "1",
            "--config",
            "enemyIsBoss=Pinnacle",
            "--json",
        ]),
        "calc run --json",
    );
    let stats_arr = run_json["stats"]
        .as_array()
        .expect("stats array in CalcResponse");
    let total_dps = stats_arr
        .iter()
        .find(|s| s["id"] == "TotalDPS")
        .and_then(|s| s["value"].as_f64())
        .unwrap_or(0.0);
    assert!(
        total_dps > 0.0,
        "expected positive TotalDPS, got {total_dps}"
    );

    // `calc breakdown --stat TotalDPS`
    let bd_csv = assert_ok(
        &run_pobr(&["calc", "breakdown", b, "--stat", "TotalDPS"]),
        "calc breakdown csv",
    );
    assert_eq!(bd_csv.lines().next(), Some("source,category,value,note"));
    let bd_json = parse_json_stdout(
        &run_pobr(&["calc", "breakdown", b, "--stat", "TotalDPS", "--json"]),
        "calc breakdown json",
    );
    assert_eq!(bd_json["stat"], "TotalDPS");
    assert!(bd_json["breakdown"].is_object());

    // `calc attribution`
    let attr_csv = assert_ok(
        &run_pobr(&["calc", "attribution", b]),
        "calc attribution csv",
    );
    assert_eq!(attr_csv.lines().next(), Some("source,kind,delta,pct"));
    let attr_json = parse_json_stdout(
        &run_pobr(&["calc", "attribution", b, "--json"]),
        "calc attribution json",
    );
    assert!(attr_json["entries"].is_array());

    // `calc usage`
    let usage_csv = assert_ok(&run_pobr(&["calc", "usage", b]), "calc usage csv");
    assert_eq!(usage_csv.lines().next(), Some("slot,line,status,detail"));
    assert!(usage_csv.lines().count() > 5);

    // `calc skills`
    let skills_csv = assert_ok(&run_pobr(&["calc", "skills", b]), "calc skills csv");
    assert_eq!(
        skills_csv.lines().next(),
        Some("index,name,slot,enabled,main,dps,hit,crit,speed,mana_cost")
    );
    assert!(skills_csv.lines().count() >= 2);
    // Crit column must be rendered as 0..100% (e.g. >= 5% for Ice Shot), never 0.05%.
    let max_crit: f64 = skills_csv
        .lines()
        .skip(1)
        .filter_map(|line| line.split(',').nth(7))
        .filter_map(|cell| cell.strip_suffix('%')?.parse::<f64>().ok())
        .fold(0.0, f64::max);
    assert!(
        max_crit >= 5.0,
        "expected calc skills crit in percent (>= 5%), got {max_crit}%:\n{skills_csv}"
    );

    // `calc minimal`
    let min_json = parse_json_stdout(
        &run_pobr(&[
            "calc",
            "minimal",
            "--base-life",
            "100",
            "--mod",
            "+50 to maximum Life",
            "--json",
        ]),
        "calc minimal --json",
    );
    assert_eq!(min_json["life"].as_f64(), Some(150.0));

    let _ = fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------
// 3. `pobr tree` (show, search, preview, allocate/deallocate, set-attr, connectivity, jewel, power)
// ---------------------------------------------------------------------------

#[test]
fn tree_commands_inspect_edit_jewels_and_power() {
    let dir = temp_dir("tree");
    let build = import_ice_shot(&dir, "tree.pobr.json");
    let b = build.to_str().unwrap();

    let show_kv = assert_ok(&run_pobr(&["tree", "show", b]), "tree show");
    assert!(show_kv.contains("allocated:"), "{show_kv}");

    let show_csv = assert_ok(&run_pobr(&["tree", "show", b, "--csv"]), "tree show --csv");
    assert_eq!(show_csv.lines().next(), Some("id,name,kind"));
    assert!(show_csv.lines().count() > 10);

    // `tree search`
    let search_csv = assert_ok(
        &run_pobr(&["tree", "search", "Life", "--limit", "10"]),
        "tree search",
    );
    assert_eq!(search_csv.lines().next(), Some("id,name,kind,stats"));
    assert!(search_csv.lines().count() >= 2 && search_csv.lines().count() <= 11);

    // `tree connectivity`
    let conn_json = parse_json_stdout(
        &run_pobr(&["tree", "connectivity", b, "--json"]),
        "tree connectivity",
    );
    assert!(conn_json["disconnected"].is_boolean());
    assert!(conn_json["free_nodes"].is_array());

    // `tree preview` and `allocate --force` + `deallocate --force` + `set-attr`
    let attr_search = parse_json_stdout(
        &run_pobr(&["tree", "search", "Attribute", "--limit", "5", "--json"]),
        "tree search Attribute",
    );
    let attr_id = attr_search
        .as_array()
        .and_then(|arr| {
            arr.iter()
                .find(|n| n["name"].as_str() == Some("Attribute"))
                .or_else(|| arr.first())
        })
        .and_then(|n| n["skill"].as_u64())
        .expect("at least one attribute node in tree");
    let attr_id_str = attr_id.to_string();

    let preview_json = parse_json_stdout(
        &run_pobr(&["-b", b, "tree", "preview", "--add", &attr_id_str, "--json"]),
        "tree preview",
    );
    assert!(preview_json.is_object());

    // Allocate with `--force`, set attribute choice, verify, then deallocate with `--force`.
    assert_ok(
        &run_pobr(&["-b", b, "tree", "allocate", &attr_id_str, "--force"]),
        "tree allocate --force",
    );
    assert_ok(
        &run_pobr(&["-b", b, "tree", "set-attr", &attr_id_str, "str"]),
        "tree set-attr",
    );
    let show_after = parse_json_stdout(
        &run_pobr(&["tree", "show", b, "--json"]),
        "tree show after set-attr",
    );
    assert_eq!(show_after["attribute_choices"][&attr_id_str], "str");
    assert_ok(
        &run_pobr(&["-b", b, "tree", "deallocate", &attr_id_str, "--force"]),
        "tree deallocate --force",
    );

    // `tree jewel` lifecycle: find a jewel socket in tree search and socket/list/reconcile/remove.
    let jewel_list = assert_ok(&run_pobr(&["tree", "jewel", "list", b]), "tree jewel list");
    assert_eq!(
        jewel_list.lines().next(),
        Some("socket_id,name,base,rarity")
    );

    let sock_search = parse_json_stdout(
        &run_pobr(&[
            "tree", "search", "Jewel", "--kind", "jewel", "--limit", "5", "--json",
        ]),
        "search jewel socket",
    );
    let socket_id = sock_search[0]["skill"]
        .as_u64()
        .expect("at least one jewel socket node")
        .to_string();
    let jewel_text = "Rarity: Rare\nTest Eye\nRuby\n--------\n+10 to Strength\n";
    assert_ok(
        &run_pobr_stdin(
            &["-b", b, "tree", "jewel", "set", &socket_id, "-"],
            jewel_text,
        ),
        "tree jewel set",
    );
    let jewel_list2 = assert_ok(
        &run_pobr(&["tree", "jewel", "list", b]),
        "tree jewel list after set",
    );
    assert!(jewel_list2.contains(&socket_id), "{jewel_list2}");
    assert_ok(
        &run_pobr(&["-b", b, "tree", "jewel", "reconcile"]),
        "tree jewel reconcile",
    );
    assert_ok(
        &run_pobr(&["-b", b, "tree", "jewel", "remove", &socket_id]),
        "tree jewel remove",
    );

    // `tree power`
    let power_csv = assert_ok(
        &run_pobr(&["tree", "power", b, "--metric", "dps", "--limit", "5"]),
        "tree power",
    );
    assert_eq!(
        power_csv.lines().next(),
        Some("rank,node_id,name,dps_pct,life_pct,ehp_pct")
    );
    assert!(power_csv.lines().count() >= 2 && power_csv.lines().count() <= 6);

    let _ = fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------
// 4. `pobr item` (all subcommands)
// ---------------------------------------------------------------------------

#[test]
fn item_commands_crud_flask_parse_classify_normalize_runes_uniques_and_trade() {
    let dir = temp_dir("item");
    let build = import_ice_shot(&dir, "items.pobr.json");
    let b = build.to_str().unwrap();

    // `item list`
    let list_csv = assert_ok(&run_pobr(&["item", "list", b]), "item list");
    assert_eq!(
        list_csv.lines().next(),
        Some("slot,rarity,name,base,ilvl,runes")
    );
    assert!(list_csv.lines().count() > 3);

    // `item equip`, `item get`, `item unequip`
    let ring_text = "Rarity: Rare\nCLI Test Loop\nIron Ring\n--------\n+55 to maximum Life\n";
    assert_ok(
        &run_pobr_stdin(&["-b", b, "item", "equip", "Ring 2", "-"], ring_text),
        "item equip Ring 2",
    );
    let get_out = assert_ok(&run_pobr(&["item", "get", "Ring 2", b]), "item get Ring 2");
    assert!(get_out.contains("CLI Test Loop"), "{get_out}");

    assert_ok(
        &run_pobr(&["-b", b, "item", "unequip", "Ring 2"]),
        "item unequip Ring 2",
    );

    // `item flask` lifecycle
    let flask_csv = assert_ok(&run_pobr(&["item", "flask", "list", b]), "flask list");
    assert_eq!(flask_csv.lines().next(), Some("index,active,name,base"));
    let flask_text = "Rarity: Magic\nUltimate Life Flask\n--------\nRecovers 1000 Life\n";
    assert_ok(
        &run_pobr_stdin(
            &["-b", b, "item", "flask", "equip", "Flask 1", "-"],
            flask_text,
        ),
        "flask equip",
    );
    assert_ok(
        &run_pobr(&[
            "-b", b, "item", "flask", "toggle", "Flask 1", "--active", "false",
        ]),
        "flask toggle",
    );
    assert_ok(
        &run_pobr(&["-b", b, "item", "flask", "unequip", "Flask 1"]),
        "flask unequip",
    );

    // `item parse`, `classify`, `normalize`
    let parsed = parse_json_stdout(
        &run_pobr_stdin(&["item", "parse", "-", "--json"], ring_text),
        "item parse",
    );
    assert!(parsed.is_object());

    let classified = assert_ok(
        &run_pobr_stdin(&["item", "classify", "-"], ring_text),
        "item classify",
    );
    assert!(classified.lines().next().unwrap().contains("line"));

    let draft_ring_text = "Rarity: RARE\nCLI Test Loop\nIron Ring\n+55 to maximum Life\n";
    let normalized = assert_ok(
        &run_pobr_stdin(&["item", "normalize", "-"], draft_ring_text),
        "item normalize",
    );
    assert!(normalized.contains("Iron Ring"), "{normalized}");

    // `item runes`, `augment-info`, `reforge-runes`
    let runes_json = parse_json_stdout(
        &run_pobr(&["item", "runes", "--limit", "5", "--json"]),
        "item runes --json",
    );
    assert!(runes_json[0]["name"].as_str().is_some());

    let body_text =
        "Rarity: RARE\nSocketed Vest\nLeather Vest\nSockets: S S\n+70 to maximum Life\n";
    assert_ok(
        &run_pobr_stdin(&["-b", b, "item", "equip", "Body Armour", "-"], body_text),
        "equip socketed body armour",
    );
    let aug_json = parse_json_stdout(
        &run_pobr(&["-b", b, "item", "augment-info", "Body Armour", "--json"]),
        "item augment-info",
    );
    let rune_name = aug_json["options"]
        .as_array()
        .and_then(|arr| arr.first())
        .and_then(|o| o["name"].as_str())
        .expect("at least one applicable rune for Body Armour")
        .to_string();

    assert_ok(
        &run_pobr(&["-b", b, "item", "reforge-runes", "Body Armour", &rune_name]),
        "item reforge-runes",
    );

    // `item unique list` + `unique draft`
    let uniq_csv = assert_ok(
        &run_pobr(&["item", "unique", "list", "--limit", "5"]),
        "item unique list",
    );
    assert_eq!(uniq_csv.lines().next(), Some("name,base,category"));
    let first_unique = uniq_csv
        .lines()
        .nth(1)
        .expect("at least one unique row")
        .split(',')
        .next()
        .unwrap()
        .trim_matches('"');
    let draft_out = assert_ok(
        &run_pobr(&["item", "unique", "draft", first_unique]),
        "item unique draft",
    );
    assert!(draft_out.contains("Rarity: UNIQUE"), "{draft_out}");

    // `item import-trade` (offline)
    let trade_json = json!({
        "baseType": "Iron Ring",
        "typeLine": "Iron Ring",
        "name": "",
        "frameType": 2,
        "ilvl": 80,
        "explicitMods": ["+50 to maximum Life"]
    })
    .to_string();
    let trade_out = parse_json_stdout(
        &run_pobr_stdin(&["item", "import-trade", "-", "--json"], &trade_json),
        "item import-trade",
    );
    assert!(trade_out.is_array());
    assert!(
        trade_out[0]["text"]
            .as_str()
            .unwrap_or("")
            .contains("Iron Ring")
    );

    let _ = fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------
// 5. `pobr skill` (list, add-group, gem add/edit/remove, toggle-group, set-main, compatible)
// ---------------------------------------------------------------------------

#[test]
fn skill_commands_manage_groups_gems_and_compatibility() {
    let dir = temp_dir("skill");
    let build = dir.join("blank.pobr.json");
    let b = build.to_str().unwrap();

    assert_ok(
        &run_pobr(&[
            "build", "new", "--class", "Ranger", "--level", "50", "-o", b,
        ]),
        "build new",
    );

    assert_ok(
        &run_pobr(&[
            "-b",
            b,
            "skill",
            "add-group",
            "--slot",
            "Body Armour",
            "--gem",
            "Lightning Arrow",
            "--level",
            "15",
            "--quality",
            "10",
        ]),
        "skill add-group",
    );
    assert_ok(
        &run_pobr(&[
            "-b",
            b,
            "skill",
            "gem",
            "add",
            "--group",
            "0",
            "--name",
            "Admixture",
            "--level",
            "18",
        ]),
        "skill gem add",
    );
    assert_ok(
        &run_pobr(&[
            "-b",
            b,
            "skill",
            "gem",
            "edit",
            "--group",
            "0",
            "--index",
            "0",
            "--level",
            "20",
            "--quality",
            "20",
        ]),
        "skill gem edit",
    );
    assert_ok(
        &run_pobr(&["-b", b, "skill", "set-main", "0", "--part", "1"]),
        "skill set-main",
    );
    assert_ok(
        &run_pobr(&["-b", b, "skill", "toggle-group", "0", "--enabled", "false"]),
        "skill toggle-group false",
    );
    assert_ok(
        &run_pobr(&["-b", b, "skill", "toggle-group", "0", "--enabled", "true"]),
        "skill toggle-group true",
    );

    let list_csv = assert_ok(&run_pobr(&["skill", "list", b]), "skill list");
    assert_eq!(
        list_csv.lines().next(),
        Some("group,slot,enabled,main,gems")
    );
    assert!(list_csv.contains("Lightning Arrow"), "{list_csv}");

    // Support compatibility check (both build-scoped and standalone `--gems`).
    let compat_build = assert_ok(
        &run_pobr(&["skill", "compatible", b]),
        "skill compatible build",
    );
    assert!(compat_build.lines().count() >= 2, "{compat_build}");

    let compat_inline = parse_json_stdout(
        &run_pobr(&[
            "skill",
            "compatible",
            "--gems",
            "Lightning Arrow,Admixture",
            "--json",
        ]),
        "skill compatible --gems",
    );
    assert!(compat_inline["compatible"].is_array());
    assert!(compat_inline["groups"].is_array());

    assert_ok(
        &run_pobr(&[
            "-b", b, "skill", "gem", "remove", "--group", "0", "--index", "1",
        ]),
        "skill gem remove",
    );
    assert_ok(
        &run_pobr(&["-b", b, "skill", "remove-group", "0"]),
        "skill remove-group",
    );

    let _ = fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------
// 6. `pobr config` & `pobr optimize variants`
// ---------------------------------------------------------------------------

#[test]
fn config_and_optimize_variants_commands() {
    let dir = temp_dir("config-opt");
    let build = import_ice_shot(&dir, "cfg.pobr.json");
    let b = build.to_str().unwrap();

    // `config list`, `--relevant`, `set`, `get`, `unset`
    let list_csv = assert_ok(
        &run_pobr(&["config", "list", b, "--limit", "15"]),
        "config list",
    );
    assert_eq!(
        list_csv.lines().next(),
        Some("key,value,default,label,section,applicable")
    );
    assert!(list_csv.lines().count() >= 2 && list_csv.lines().count() <= 16);

    let rel_csv = assert_ok(
        &run_pobr(&["config", "list", b, "--relevant", "--limit", "15"]),
        "config list --relevant",
    );
    assert_eq!(
        rel_csv.lines().next(),
        Some("key,value,default,label,section,applicable")
    );
    assert!(rel_csv.lines().count() >= 2);

    assert_ok(
        &run_pobr(&["-b", b, "config", "set", "enemyIsBoss", "Pinnacle"]),
        "config set",
    );
    let get_out = assert_ok(
        &run_pobr(&["config", "get", "enemyIsBoss", b]),
        "config get",
    );
    assert!(
        get_out.to_ascii_lowercase().contains("pinnacle"),
        "{get_out}"
    );
    assert_ok(
        &run_pobr(&["-b", b, "config", "unset", "enemyIsBoss"]),
        "config unset",
    );

    // `config custom-mod`
    assert_ok(
        &run_pobr(&[
            "-b",
            b,
            "config",
            "custom-mod",
            "add",
            "+40 to maximum Life",
            "--title",
            "Flask Buff",
        ]),
        "custom-mod add",
    );
    let cm_csv = assert_ok(
        &run_pobr(&["config", "custom-mod", "list", b]),
        "custom-mod list",
    );
    assert!(cm_csv.contains("Flask Buff"), "{cm_csv}");
    assert_ok(
        &run_pobr(&["-b", b, "config", "custom-mod", "remove", "0"]),
        "custom-mod remove",
    );
    assert_ok(
        &run_pobr(&["-b", b, "config", "custom-mod", "clear"]),
        "custom-mod clear",
    );

    // `config party`
    let code_file = dir.join("party.code.txt");
    fs::write(&code_file, ICE_SHOT_CODE.trim()).unwrap();
    assert_ok(
        &run_pobr(&[
            "-b",
            b,
            "config",
            "party",
            "import",
            code_file.to_str().unwrap(),
            "--name",
            "SupportBuddy",
        ]),
        "party import",
    );
    let party_csv = assert_ok(&run_pobr(&["config", "party", "list", b]), "party list");
    assert!(party_csv.contains("SupportBuddy"), "{party_csv}");
    assert_ok(
        &run_pobr(&["-b", b, "config", "party", "remove", "0"]),
        "party remove",
    );

    // `optimize variants` (inline `--mod` flags + JSON spec via stdin)
    let opt_csv = assert_ok(
        &run_pobr(&[
            "optimize",
            "variants",
            b,
            "--mod",
            "+100 to maximum Life",
            "--mod",
            "20% increased Attack Speed",
        ]),
        "optimize variants inline",
    );
    assert_eq!(
        opt_csv.lines().next(),
        Some("rank,label,dps,dps_pct,ehp,ehp_pct,life,es")
    );
    assert_eq!(opt_csv.lines().count(), 3);

    let spec = json!([
        { "label": "Speed", "extra_modifiers": ["20% increased Attack Speed"] },
        { "label": "Life", "extra_modifiers": ["+100 to maximum Life"] }
    ])
    .to_string();
    let opt_json = parse_json_stdout(
        &run_pobr_stdin(&["optimize", "variants", b, "--file", "-", "--json"], &spec),
        "optimize variants stdin json",
    );
    assert_eq!(opt_json["variants"].as_array().map(Vec::len), Some(2));

    let _ = fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------
// 7. All 11 `pobr catalog` subcommands + `pobr mod` + `pobr i18n`
// ---------------------------------------------------------------------------

#[test]
fn all_eleven_catalogs_and_mod_i18n_commands() {
    // `catalog display-stats` works with zero game data!
    let ds_out = pobr_cmd()
        .env("POBR_DATA_ROOT", "/nonexistent/pobr-data")
        .args(["catalog", "display-stats", "--limit", "5"])
        .output()
        .unwrap();
    let ds_csv = assert_ok(&ds_out, "catalog display-stats zero-data");
    assert!(ds_csv.lines().count() >= 2 && ds_csv.lines().count() <= 6);

    for args in [
        &["catalog", "gems", "--limit", "5"][..],
        &["catalog", "uniques", "--limit", "5"][..],
        &["catalog", "runes", "--limit", "5"][..],
        &["catalog", "bases", "--limit", "5"][..],
        &["catalog", "bases", "--jewels", "--limit", "5"][..],
        &["catalog", "crafting", "--limit", "5"][..],
        &["catalog", "crafting", "--kind", "bases", "--limit", "5"][..],
        &["catalog", "minions", "--limit", "5"][..],
        &["catalog", "display-stats", "--limit", "5"][..],
        &["catalog", "classes", "--limit", "5"][..],
        &["catalog", "enemies", "--limit", "5"][..],
        &["catalog", "gem-descriptions", "--limit", "5"][..],
        &["catalog", "trade", "--limit", "5"][..],
    ] {
        let csv = assert_ok(&run_pobr(args), &format!("{args:?}"));
        let line_count = csv.lines().count();
        assert!(
            (2..=6).contains(&line_count),
            "{args:?} expected header + 1..=5 rows, got {line_count}:\n{csv}"
        );
        let mut json_args = args.to_vec();
        json_args.push("--json");
        let parsed = parse_json_stdout(&run_pobr(&json_args), &format!("{json_args:?}"));
        assert!(parsed.is_array() || parsed.is_object(), "{args:?}");
    }

    // Search filter works cleanly on catalogs.
    let gems_search = assert_ok(
        &run_pobr(&[
            "catalog",
            "gems",
            "--search",
            "Lightning Arrow",
            "--limit",
            "5",
        ]),
        "catalog gems --search",
    );
    assert!(gems_search.contains("Lightning Arrow"), "{gems_search}");

    // `pobr mod parse` & `pobr mod explain`
    let mp_csv = assert_ok(
        &run_pobr(&["mod", "parse", "+50 to maximum Life"]),
        "mod parse",
    );
    assert_eq!(
        mp_csv.lines().next(),
        Some("status,name,mod_type,value,source")
    );
    assert!(mp_csv.contains("Life"), "{mp_csv}");

    let me_text = assert_ok(
        &run_pobr(&["mod", "explain", "+50 to maximum Life"]),
        "mod explain",
    );
    assert!(me_text.contains("Life"), "{me_text}");

    // `pobr i18n translate`, `parse`, `name`
    let tr_csv = assert_ok(
        &run_pobr(&["i18n", "translate", "+50 to maximum Life", "--to", "zh-CN"]),
        "i18n translate",
    );
    assert_eq!(tr_csv.lines().next(), Some("input,translated,origin"));
    assert!(tr_csv.lines().count() == 2, "{tr_csv}");

    let translated_zh = tr_csv
        .lines()
        .nth(1)
        .unwrap()
        .split(',')
        .nth(1)
        .unwrap()
        .trim_matches('"');
    let parsed_back = assert_ok(
        &run_pobr(&["i18n", "parse", translated_zh, "--from", "zh-CN"]),
        "i18n parse",
    );
    assert_eq!(parsed_back.lines().next(), Some("input,english"));
    assert!(parsed_back.contains("+50 to maximum Life"), "{parsed_back}");

    let name_out = assert_ok(
        &run_pobr(&[
            "--lang",
            "zh-CN",
            "i18n",
            "name",
            "base_item",
            "Metadata/Items/Amulets/FourAmulet1",
        ]),
        "i18n name",
    );
    assert_eq!(name_out.trim(), "赤红项链");

    // Unknown locale fails with bad_request (exit 2).
    let bad_locale = run_pobr(&["i18n", "translate", "+50 to maximum Life", "--to", "xx-YY"]);
    assert_eq!(bad_locale.status.code(), Some(2));
}

#[test]
fn cli_v019_audit_regressions_breakdown_item_tree_config_catalog_and_pobr_build() {
    let dir = temp_dir("v019-audit-regressions");
    let build_path = import_ice_shot(&dir, "hero.pobr.json");
    let b = build_path.to_str().unwrap();

    // #18: `calc breakdown --stat TotalDPS` emits non-empty formula step rows in CSV.
    let bd_csv = assert_ok(
        &run_pobr(&["calc", "breakdown", "-b", b, "--stat", "TotalDPS"]),
        "calc breakdown TotalDPS",
    );
    assert_eq!(bd_csv.lines().next(), Some("source,category,value,note"));
    assert!(
        bd_csv.lines().count() >= 3,
        "TotalDPS breakdown CSV must include formula steps: {bd_csv}"
    );

    // #19: `item parse --csv` and `item classify` emit populated modifier/tier rows.
    let clipboard_ring = "Rarity: Rare\nDoom Loop\nRuby Ring\n--------\nItem Level: 82\n--------\n+30% to Fire Resistance (implicit)\n--------\n+85 to maximum Life\n+40% to Cold Resistance";
    let pob_ring = "Rarity: RARE\nDoom Loop\nRuby Ring\nItem Level: 82\nImplicits: 1\n+30% to Fire Resistance\n+85 to maximum Life\n+40% to Cold Resistance";
    let parse_csv = assert_ok(
        &run_pobr(&["item", "parse", "--inline", clipboard_ring, "--csv"]),
        "item parse csv",
    );
    assert_eq!(parse_csv.lines().next(), Some("section,line,status"));
    assert!(
        parse_csv.lines().count() >= 4
            && parse_csv.contains("MaximumLife")
            && parse_csv.contains("parsed"),
        "item parse CSV must list parsed modifiers: {parse_csv}"
    );

    let cls_csv = assert_ok(
        &run_pobr(&["item", "classify", "--inline", pob_ring]),
        "item classify",
    );
    assert_eq!(
        cls_csv.lines().next(),
        Some("line,kind,sources,affix,tier,text")
    );
    assert!(
        cls_csv.contains("prefix") || cls_csv.contains("suffix"),
        "item classify must populate affix/tier via TierIndex: {cls_csv}"
    );

    // #20: `tree jewel reconcile` actually prunes a force-added disconnected island node.
    let tree_copy = import_ice_shot(&dir, "reconcile.pobr.json");
    let tb = tree_copy.to_str().unwrap();
    let conn_before = parse_json_stdout(
        &run_pobr(&["tree", "connectivity", "-b", tb, "--json"]),
        "connectivity before",
    );
    assert_eq!(conn_before["disconnected"], false);
    // Find an unallocated main-tree node far from allocated nodes using `tree search`.
    let search_json = parse_json_stdout(
        &run_pobr(&["tree", "search", "Keystone", "--kind", "keystone", "--json"]),
        "tree search keystone",
    );
    let show_before = parse_json_stdout(
        &run_pobr(&["build", "show", tb, "--full", "--json"]),
        "show before",
    );
    let allocated_before: Vec<u64> = show_before["state"]["allocatedNodes"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_u64)
        .collect();
    let far_node = search_json
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|n| n["skill"].as_u64())
        .find(|id| !allocated_before.contains(id))
        .expect("unallocated keystone");
    let far_str = far_node.to_string();
    assert_ok(
        &run_pobr(&["-b", tb, "tree", "allocate", &far_str, "--force"]),
        "force allocate disconnected keystone",
    );
    let conn_mid = parse_json_stdout(
        &run_pobr(&["tree", "connectivity", "-b", tb, "--json"]),
        "connectivity after force",
    );
    assert_eq!(conn_mid["disconnected"], true);
    assert_ok(
        &run_pobr(&["-b", tb, "tree", "jewel", "reconcile"]),
        "tree jewel reconcile",
    );
    let show_after = parse_json_stdout(
        &run_pobr(&["build", "show", tb, "--full", "--json"]),
        "show after reconcile",
    );
    let allocated_after: Vec<u64> = show_after["state"]["allocatedNodes"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_u64)
        .collect();
    assert!(
        !allocated_after.contains(&far_node),
        "tree jewel reconcile must prune disconnected node {far_node}"
    );

    // #22: Editing a `format: "pobr-build"` multi-stage file preserves wrapper & other stages.
    let saved_val: Value = serde_json::from_str(&fs::read_to_string(&build_path).unwrap()).unwrap();
    let pobr_build_doc = json!({
        "format": "pobr-build",
        "version": 1,
        "build": {
            "id": "b1",
            "name": "Hero",
            "activeStage": "s1",
            "stages": [
                { "id": "s1", "name": "League Start", "saved": saved_val, "drafts": {} },
                { "id": "s2", "name": "Endgame", "saved": saved_val, "drafts": {} }
            ]
        }
    });
    let pb_path = dir.join("multi.pobr-build.json");
    fs::write(
        &pb_path,
        serde_json::to_string_pretty(&pobr_build_doc).unwrap(),
    )
    .unwrap();
    let pbp = pb_path.to_str().unwrap();
    assert_ok(
        &run_pobr(&["-b", pbp, "build", "notes", "--set", "Preserved Stage 1"]),
        "build notes on pobr-build",
    );
    let pb_after: Value = serde_json::from_str(&fs::read_to_string(&pb_path).unwrap()).unwrap();
    assert_eq!(pb_after["format"], "pobr-build");
    assert_eq!(
        pb_after["build"]["stages"].as_array().map(Vec::len),
        Some(2)
    );
    assert_eq!(
        pb_after["build"]["stages"][0]["saved"]["notes"],
        "Preserved Stage 1"
    );

    // #24: `skill add-group` rejects level 0 and resolves regular gem before unique-only.
    let bad_lvl = run_pobr(&[
        "-b",
        b,
        "skill",
        "add-group",
        "--gem",
        "Ice Shot",
        "--level",
        "0",
    ]);
    assert_eq!(bad_lvl.status.code(), Some(2));

    let wp_copy = import_ice_shot(&dir, "wp.pobr.json");
    assert_ok(
        &run_pobr(&[
            "-b",
            wp_copy.to_str().unwrap(),
            "skill",
            "add-group",
            "--gem",
            "Withering Presence",
        ]),
        "add Withering Presence",
    );
    let wp_show = parse_json_stdout(
        &run_pobr(&[
            "build",
            "show",
            wp_copy.to_str().unwrap(),
            "--full",
            "--json",
        ]),
        "show wp",
    );
    let last_group = wp_show["state"]["socketGroups"]
        .as_array()
        .unwrap()
        .last()
        .unwrap();
    assert_eq!(
        last_group["gems"][0]["skill_id"], "WitheringPresencePlayer",
        "must pick regular gem over UniqueWitheringPresencePlayer"
    );

    // #25b: `config set` rejects invalid enemyIsBoss, unknown keys, and non-numeric `count_allow_zero`,
    // while storing numeric `list` options (e.g. EHPUnluckyWorstOf) as JSON numbers.
    assert_eq!(
        run_pobr(&["-b", b, "config", "set", "enemyIsBoss", "not_a_tier"])
            .status
            .code(),
        Some(2)
    );
    assert_eq!(
        run_pobr(&["-b", b, "config", "set", "definitelyNotAConfigKey", "true"])
            .status
            .code(),
        Some(2)
    );
    assert_eq!(
        run_pobr(&["-b", b, "config", "set", "enemyPhysicalDamage", "bogus"])
            .status
            .code(),
        Some(2)
    );
    assert_ok(
        &run_pobr(&["-b", b, "config", "set", "EHPUnluckyWorstOf", "Unlucky"]),
        "config set numeric list option by label",
    );
    let ehp_doc: Value = serde_json::from_str(&fs::read_to_string(&build_path).unwrap()).unwrap();
    assert_eq!(
        ehp_doc["state"]["params"]["config_inputs"]["EHPUnluckyWorstOf"],
        json!(2),
        "numeric list option must be stored as JSON number, not string"
    );

    // Pre-push lock regression: `-b` and `-o` referring to the same file via different path spellings
    // must not self-deadlock.
    let sub_dir = dir.join("nested");
    fs::create_dir_all(&sub_dir).unwrap();
    let alt_path = sub_dir.join("../hero.pobr.json");
    let canon_path = fs::canonicalize(&build_path).unwrap();
    assert_ok(
        &run_pobr(&[
            "-b",
            alt_path.to_str().unwrap(),
            "build",
            "notes",
            "--set",
            "Same File Lock OK",
            "-o",
            canon_path.to_str().unwrap(),
        ]),
        "same-file different-path write must not deadlock",
    );
    let after_same: Value =
        serde_json::from_str(&fs::read_to_string(&build_path).unwrap()).unwrap();
    assert_eq!(after_same["notes"], "Same File Lock OK");

    // Pre-push `calc skills --skill` regression: evaluating multi-weapon-set builds with `--skill 4`
    // (Set 1 Ice Shot) or `--skill <set2>` (Set 2 Ice Shot) must evaluate each skill on its own set.
    let ws_path = import_ice_shot(&dir, "ws_skills.pobr.json");
    let mut ws_doc: Value = serde_json::from_str(&fs::read_to_string(&ws_path).unwrap()).unwrap();
    let set1_idx = 4usize; // IceShotPlayer on Set 1
    let mut set2_group = ws_doc["state"]["socketGroups"][set1_idx].clone();
    set2_group["weapon_set"] = json!(2);
    set2_group["weapon_set_mask"] = json!([false, true, false]);
    ws_doc["state"]["socketGroups"]
        .as_array_mut()
        .unwrap()
        .push(set2_group);
    ws_doc["state"]["weaponSwap"] = json!({
        "active": 1,
        "alternate_items": [
            {
                "slot": "weapon1",
                "text": "Rarity: NORMAL\nCrude Bow\n--------\nPhysical Damage: 5-8\nAttacks per Second: 1.20"
            }
        ],
        "exclusive_nodes": [[], []]
    });
    fs::write(&ws_path, serde_json::to_string_pretty(&ws_doc).unwrap()).unwrap();
    let set2_idx = ws_doc["state"]["socketGroups"].as_array().unwrap().len() - 1;
    let ws_b = ws_path.to_str().unwrap();
    let skills_base = parse_json_stdout(
        &run_pobr(&["calc", "skills", ws_b, "--json"]),
        "calc skills baseline",
    );
    let skills_with_set1 = parse_json_stdout(
        &run_pobr(&[
            "calc",
            "skills",
            ws_b,
            "--skill",
            &set1_idx.to_string(),
            "--json",
        ]),
        "calc skills --skill set1",
    );
    let skills_with_set2 = parse_json_stdout(
        &run_pobr(&[
            "calc",
            "skills",
            ws_b,
            "--skill",
            &set2_idx.to_string(),
            "--json",
        ]),
        "calc skills --skill set2",
    );
    let find_dps = |v: &Value, idx: usize| -> f64 {
        v["skills"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["group_index"].as_u64() == Some(idx as u64))
            .unwrap()["metrics"]["combined_dps"]
            .as_f64()
            .unwrap()
    };
    let set1_dps_base = find_dps(&skills_base, set1_idx);
    let set2_dps_base = find_dps(&skills_base, set2_idx);
    assert!(
        (set1_dps_base - set2_dps_base).abs() > 100.0,
        "Set 1 ({set1_dps_base}) and Set 2 ({set2_dps_base}) weapons should yield distinct DPS"
    );
    assert!(
        (find_dps(&skills_with_set1, set2_idx) - set2_dps_base).abs() < 1e-3,
        "`--skill set1` must not switch Set 2 skill back to Set 1"
    );
    assert!(
        (find_dps(&skills_with_set2, set1_idx) - set1_dps_base).abs() < 1e-3,
        "`--skill set2` must still evaluate Set 1 skill on Set 1"
    );

    // #25d: `catalog classes` / `enemies` / `gem-descriptions` honor `--search` and `--limit` in JSON.
    let cls_json = parse_json_stdout(
        &run_pobr(&[
            "catalog", "classes", "--search", "Ranger", "--limit", "1", "--json",
        ]),
        "catalog classes --search --limit --json",
    );
    assert_eq!(
        cls_json["meta"]["classes"].as_array().map(Vec::len),
        Some(1)
    );
    let en_json = parse_json_stdout(
        &run_pobr(&[
            "catalog", "enemies", "--search", "uber", "--limit", "1", "--json",
        ]),
        "catalog enemies --search --limit --json",
    );
    assert_eq!(en_json["tiers"].as_array().map(Vec::len), Some(1));
    let gd_json = parse_json_stdout(
        &run_pobr(&[
            "catalog",
            "gem-descriptions",
            "--search",
            "Ice",
            "--limit",
            "2",
            "--json",
        ]),
        "catalog gem-descriptions --limit --json",
    );
    let gd_count: usize = gd_json["scopes"]
        .as_object()
        .unwrap()
        .values()
        .filter_map(Value::as_object)
        .map(serde_json::Map::len)
        .sum();
    assert!(
        gd_count <= 2,
        "expected <= 2 gem descriptions, got {gd_count}"
    );

    // #33: `calc minimal --data-dir /nonexistent` exits 4; missing subcommand with `--format json` emits JSON.
    let min_bad = pobr_cmd()
        .args(["--data-dir", "/nonexistent/pobr-data", "calc", "minimal"])
        .output()
        .unwrap();
    assert_eq!(min_bad.status.code(), Some(4));

    let missing_sub = pobr_cmd().args(["--format", "json"]).output().unwrap();
    assert_eq!(missing_sub.status.code(), Some(2));
    let err_json: Value = serde_json::from_str(&String::from_utf8_lossy(&missing_sub.stderr))
        .expect("missing subcommand with --format json emits JSON error");
    assert_eq!(err_json["code"], "bad_request");

    // PR #576 review regression 1: named loadout copy/rename syncs active session from returned code.
    let loadout_build = dir.join("loadout_sync.pobr.json");
    let lb = loadout_build.to_str().unwrap();
    assert_ok(
        &run_pobr(&["build", "import", ICE_SHOT_CODE.trim(), "-o", lb]),
        "import loadout regression build",
    );
    assert_ok(
        &run_pobr(&["config", "set", "usePowerCharges", "true", "-b", lb]),
        "set mapping power charges true",
    );
    assert_ok(
        &run_pobr(&[
            "build",
            "loadout",
            "copy",
            "BossConfig",
            "--kind",
            "config",
            "-b",
            lb,
        ]),
        "copy config set to BossConfig",
    );
    assert_ok(
        &run_pobr(&["config", "set", "usePowerCharges", "false", "-b", lb]),
        "set BossConfig power charges false",
    );
    // Switch back to Default config set (power charges = true) while BossConfig is inactive (false).
    assert_ok(
        &run_pobr(&["build", "loadout", "switch", "0", "--config", "1", "-b", lb]),
        "switch back to Default config set",
    );
    let mapping_val = parse_json_stdout(
        &run_pobr(&["config", "get", "usePowerCharges", "-b", lb, "--json"]),
        "verify Default config set still has true",
    );
    assert_eq!(mapping_val["value"], json!(true));
    // Copy the INACTIVE BossConfig set (id 2, power charges = false), then rename the new copy.
    assert_ok(
        &run_pobr(&[
            "build",
            "loadout",
            "copy",
            "BossCopy",
            "--from",
            "BossConfig",
            "--kind",
            "config",
            "-b",
            lb,
        ]),
        "copy inactive BossConfig set",
    );
    assert_ok(
        &run_pobr(&[
            "build",
            "loadout",
            "rename",
            "BossCopyRenamed",
            "--target",
            "BossCopy",
            "--kind",
            "config",
            "-b",
            lb,
        ]),
        "rename BossCopy set",
    );
    // BossCopyRenamed must retain BossConfig's `false`, NOT be overwritten with Default's `true`.
    let copy_val = parse_json_stdout(
        &run_pobr(&["config", "get", "usePowerCharges", "-b", lb, "--json"]),
        "verify BossCopyRenamed kept false",
    );
    assert_eq!(copy_val["value"], json!(false));

    // PR #576 review regression 2: forced cross-weapon-set allocation keeps exclusive sets disjoint.
    let tree_build = dir.join("tree_disjoint.pobr.json");
    let tb = tree_build.to_str().unwrap();
    assert_ok(
        &run_pobr(&["build", "import", ICE_SHOT_CODE.trim(), "-o", tb]),
        "import tree disjoint regression build",
    );
    let tree_json = parse_json_stdout(
        &run_pobr(&["tree", "show", tb, "--json"]),
        "tree show for disjoint check",
    );
    let existing_node = tree_json["nodes"][0]["id"].as_u64().unwrap().to_string();
    assert_ok(
        &run_pobr(&[
            "tree",
            "allocate",
            &existing_node,
            "--force",
            "--mode",
            "1",
            "-b",
            tb,
        ]),
        "force allocate into weapon set 1",
    );
    assert_ok(
        &run_pobr(&[
            "tree",
            "allocate",
            &existing_node,
            "--force",
            "--mode",
            "2",
            "-b",
            tb,
        ]),
        "force reassign into weapon set 2",
    );
    let after_raw: Value = serde_json::from_str(&fs::read_to_string(&tree_build).unwrap()).unwrap();
    let ex0 = after_raw["state"]["weaponSwap"]["exclusive_nodes"][0]
        .as_array()
        .unwrap();
    let ex1 = after_raw["state"]["weaponSwap"]["exclusive_nodes"][1]
        .as_array()
        .unwrap();
    let existing_u64 = existing_node.parse::<u64>().unwrap();
    assert!(
        !ex0.iter().any(|v| v.as_u64() == Some(existing_u64)),
        "node must be removed from set 1 when forced into set 2"
    );
    assert!(
        ex1.iter().any(|v| v.as_u64() == Some(existing_u64)),
        "node must exist in set 2"
    );
    // Subsequent normal tree preview must NOT fail with an overlapping-sets validation error.
    let conn = parse_json_stdout(
        &run_pobr(&["tree", "connectivity", tb, "--json"]),
        "connectivity check after cross-set forced edit",
    );
    assert!(conn.is_object());

    let _ = fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------
// 8. `pobr --skill` topics & line budget (zero data)
// ---------------------------------------------------------------------------

#[test]
fn skill_guide_covers_all_wave2_topics_within_budget() {
    let out = pobr_cmd()
        .env("POBR_DATA_ROOT", "/nonexistent/pobr-data")
        .arg("--skill")
        .output()
        .unwrap();
    let overview = assert_ok(&out, "pobr --skill");
    let lines = overview.lines().count();
    assert!(lines <= 160, "pobr --skill exceeded 160 lines ({lines})");
    assert!(overview.contains("pobr debug wegame"), "{overview}");
    assert!(
        !overview.contains("pobr-cli"),
        "must never mention pobr-cli"
    );
    assert!(
        !overview.to_ascii_lowercase().contains("mcp"),
        "must never mention MCP"
    );

    for topic in [
        "data", "build", "calc", "optimize", "trade", "edit", "items", "tree", "skills", "catalog",
        "debug", "schemas",
    ] {
        let t_out = pobr_cmd()
            .env("POBR_DATA_ROOT", "/nonexistent/pobr-data")
            .args(["--skill", topic])
            .output()
            .unwrap();
        let body = assert_ok(&t_out, &format!("pobr --skill {topic}"));
        assert!(
            !body.contains("pobr-cli"),
            "topic {topic} must never mention pobr-cli"
        );
        assert!(
            !body.to_ascii_lowercase().contains("mcp"),
            "topic {topic} must never mention MCP"
        );
    }
}
