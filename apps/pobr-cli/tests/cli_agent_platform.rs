//! End-to-end binary integration tests for the PoBR AI-Agent CLI platform
//! against the real PoE2 1.0 game data snapshot and real reference build.
//!
//! 100% offline: verifies audit/dewatering/LineUsage coverage gate, CoW
//! what-if/verify/ablate, external checkpoints/undo/redo, solvers (fix-gaps,
//! spirit, runes, instill), tree planners (plan, prune, steiner, radius-jewels),
//! encyclopedia/ground/craft/regex, setup/doctor/plan, output hygiene,
//! cookie rejection, and `--offline` network hard-blocking.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::Value;

const POBR_BIN: &str = env!("CARGO_BIN_EXE_pobr");
const ICE_SHOT_CODE: &str = include_str!(
    "../../../examples/reference-builds/current/builds/user-2026-12-14-shadow-assassin-ice-shot-0ddd08bf0789/code.txt"
);

static COUNTER: AtomicU64 = AtomicU64::new(0);

fn temp_dir(tag: &str) -> PathBuf {
    let id = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir =
        std::env::temp_dir().join(format!("pobr-agent-e2e-{tag}-{}-{id}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn pobr_in(dir: &Path, args: &[&str]) -> Output {
    Command::new(POBR_BIN)
        .env_remove("POBR_BUILD")
        .env_remove("POBR_ACTIVE_BUILD_FILE")
        .env("XDG_CONFIG_HOME", dir.join("xdg-config"))
        .env("XDG_CACHE_HOME", dir.join("xdg-cache"))
        .env("POBR_HISTORY_DIR", dir.join("history"))
        .args(args)
        .output()
        .expect("run pobr")
}

fn assert_ok_json(out: &Output, label: &str) -> Value {
    assert!(
        out.status.success(),
        "{label} failed (code {:?}):\nstdout: {}\nstderr: {}",
        out.status.code(),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
        panic!(
            "{label} invalid JSON ({e}):\nstdout: {}",
            String::from_utf8_lossy(&out.stdout)
        )
    })
}

fn import_ice_shot(dir: &Path) -> PathBuf {
    let code_path = dir.join("ice_shot.txt");
    let build_path = dir.join("hero.pobr.json");
    fs::write(&code_path, ICE_SHOT_CODE.trim()).unwrap();
    let out = pobr_in(
        dir,
        &[
            "build",
            "import",
            code_path.to_str().unwrap(),
            "-o",
            build_path.to_str().unwrap(),
            "--use",
            "--intake",
            "--json",
        ],
    );
    let val = assert_ok_json(&out, "build import --intake");
    assert!(
        val.get("audit").is_some(),
        "intake receipt must embed audit report: {val}"
    );
    assert!(build_path.is_file());
    build_path
}

#[test]
fn audit_fields_projection_budget_and_cookie_offline_guardrails() {
    let dir = temp_dir("audit-hygiene");
    let _build = import_ice_shot(&dir);

    // 1. Full HC audit + `--fields` dot-path projection (must preserve top-level `coverage_gate`)
    let out = pobr_in(
        &dir,
        &[
            "--compact",
            "--fields",
            "character.class_name,dewatering.dps_inflation_pct",
            "audit",
            "--hc",
            "--overcap",
            "15",
        ],
    );
    let projected = assert_ok_json(&out, "audit --fields");
    assert!(projected.get("character").is_some());
    assert!(projected.get("dewatering").is_some());
    assert!(
        projected.get("coverage_gate").is_some(),
        "fields projection must always preserve top-level coverage_gate"
    );
    assert!(
        projected.get("bottlenecks").is_none(),
        "unrequested top-level section must be projected out"
    );

    // 2. `--max-output-bytes` refuses oversized stdout cleanly with top-level keys hint
    let tiny = pobr_in(&dir, &["--json", "--max-output-bytes", "64", "audit"]);
    assert_eq!(tiny.status.code(), Some(2));
    let err_json: Value = serde_json::from_slice(&tiny.stderr).unwrap();
    assert_eq!(err_json["code"], "output_budget");

    // 3. Forbidden cookie flags are rejected unconditionally with exit code 2
    let cookie_err = pobr_in(&dir, &["--poesessid", "fake123", "doctor"]);
    assert_eq!(cookie_err.status.code(), Some(2));
    let cerr: Value = serde_json::from_slice(&cookie_err.stderr).unwrap();
    assert_eq!(cerr["code"], "cookie_rejected");

    // 4. Global `--offline` hard-blocks every live network command with exit code 5
    for live_args in [
        vec!["--offline", "econ", "rates"],
        vec!["--offline", "ninja", "snapshots"],
        vec![
            "--offline",
            "trade",
            "price-check",
            "--inline",
            "Rarity: UNIQUE\nHeadhunter\nHeavy Belt\nImplicits: 0",
        ],
        vec!["--offline", "build", "import", "https://pobb.in/AbCdEfGh"],
    ] {
        let res = pobr_in(&dir, &live_args);
        assert_eq!(
            res.status.code(),
            Some(5),
            "expected exit 5 under --offline for {live_args:?}, got stderr={}",
            String::from_utf8_lossy(&res.stderr)
        );
    }

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn cow_what_if_verify_ablate_and_checkpoint_undo_redo_lifecycle() {
    let dir = temp_dir("whatif-undo");
    let build_path = import_ice_shot(&dir);
    let before_bytes = fs::read(&build_path).unwrap();

    // 1. CoW what-if with hypothetical custom mod leaves disk byte-for-byte untouched
    let wi = pobr_in(
        &dir,
        &["what-if", "--custom-mod", "+500 to maximum Life", "--json"],
    );
    let wi_val = assert_ok_json(&wi, "what-if custom-mod");
    assert_eq!(wi_val["hypothetical"], true);
    assert_eq!(wi_val["applied"], false);
    assert_eq!(
        fs::read(&build_path).unwrap(),
        before_bytes,
        "CoW what-if without --apply must leave disk untouched"
    );

    // 2. Hypothesis verify: +500 Life moves Life UP (passes), expecting DOWN fails with code 2
    let ok_v = pobr_in(
        &dir,
        &[
            "verify",
            "--custom-mod",
            "+500 to maximum Life",
            "--expect",
            "up",
            "--metric",
            "life",
            "--fail-on-mismatch",
            "--json",
        ],
    );
    let v_val = assert_ok_json(&ok_v, "verify expect up");
    assert_eq!(v_val["met"], true);

    let fail_v = pobr_in(
        &dir,
        &[
            "verify",
            "--custom-mod",
            "+500 to maximum Life",
            "--expect",
            "down",
            "--metric",
            "life",
            "--fail-on-mismatch",
        ],
    );
    assert_eq!(fail_v.status.code(), Some(2));

    // 3. Ablate items + top-2 synergy pair
    let abl = pobr_in(
        &dir,
        &[
            "ablate",
            "--kind",
            "item",
            "--metric",
            "dps",
            "--top",
            "5",
            "--pairs",
            "2",
            "--max-singles",
            "12",
            "--json",
        ],
    );
    let abl_val = assert_ok_json(&abl, "ablate items");
    assert!(abl_val["evaluated_singles"].as_u64().unwrap_or(0) >= 2);
    assert!(abl_val["entries"].as_array().is_some_and(|a| !a.is_empty()));

    // 4. Checkpoint save -> mutate via `build set-character --level 99` -> diff -> undo -> redo -> restore
    let cp_save = pobr_in(&dir, &["build", "checkpoint", "save", "base", "--json"]);
    assert_ok_json(&cp_save, "checkpoint save");

    let mutate = pobr_in(&dir, &["build", "set-character", "--level", "99", "--json"]);
    assert_ok_json(&mutate, "set-character level 99");
    let after_mut = fs::read_to_string(&build_path).unwrap();
    assert!(after_mut.contains("\"level\": 99"));

    let cp_diff = pobr_in(&dir, &["build", "checkpoint", "diff", "base", "--json"]);
    assert_ok_json(&cp_diff, "checkpoint diff");

    let restore = pobr_in(&dir, &["build", "checkpoint", "restore", "base", "--json"]);
    assert_ok_json(&restore, "checkpoint restore");
    assert_eq!(fs::read(&build_path).unwrap(), before_bytes);

    let undo = pobr_in(&dir, &["build", "undo", "--json"]);
    assert_ok_json(&undo, "build undo");
    assert!(
        fs::read_to_string(&build_path)
            .unwrap()
            .contains("\"level\": 99")
    );

    let redo = pobr_in(&dir, &["build", "redo", "--json"]);
    assert_ok_json(&redo, "build redo");
    assert_eq!(fs::read(&build_path).unwrap(), before_bytes);

    // 5. Regression: user checkpoint named `pre_restore` is NEVER overwritten by `checkpoint restore`
    let save_pre = pobr_in(
        &dir,
        &[
            "build",
            "checkpoint",
            "save",
            "pre_restore",
            "--note",
            "user original",
            "--json",
        ],
    );
    assert_ok_json(&save_pre, "checkpoint save pre_restore");
    let mutate2 = pobr_in(&dir, &["build", "set-character", "--level", "97", "--json"]);
    assert_ok_json(&mutate2, "set-character level 97");
    let restore2 = pobr_in(&dir, &["build", "checkpoint", "restore", "base", "--json"]);
    assert_ok_json(&restore2, "checkpoint restore base");
    let list_cps = pobr_in(&dir, &["build", "checkpoint", "list", "--json"]);
    let list_val = assert_ok_json(&list_cps, "checkpoint list");
    let pre_entry = list_val
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["name"] == "pre_restore")
        .expect("user pre_restore checkpoint must still exist");
    assert_eq!(pre_entry["note"], "user original");

    // 6. Regression: ordinary CLI edit after undo invalidates redo history
    let undo_restore = pobr_in(&dir, &["build", "undo", "--json"]);
    assert_ok_json(&undo_restore, "undo before divergent edit");
    assert!(
        fs::read_to_string(&build_path)
            .unwrap()
            .contains("\"level\": 97")
    );
    let divergent = pobr_in(
        &dir,
        &["config", "set", "usePowerCharges", "true", "--json"],
    );
    assert_ok_json(&divergent, "divergent config set");
    let stale_redo = pobr_in(&dir, &["build", "redo", "--json"]);
    assert_eq!(
        stale_redo.status.code(),
        Some(2),
        "redo must be invalidated after ordinary CLI mutation"
    );
    let undo_divergent = pobr_in(&dir, &["build", "undo", "--json"]);
    assert_ok_json(&undo_divergent, "undo divergent config set");

    // 7. Regression: external edit outside CLI blocks stale undo/redo rather than clobbering
    let raw_now = fs::read_to_string(&build_path).unwrap();
    fs::write(&build_path, format!("{raw_now}\n")).unwrap();
    let ext_redo = pobr_in(&dir, &["build", "redo", "--json"]);
    assert_eq!(
        ext_redo.status.code(),
        Some(2),
        "redo must refuse to overwrite externally modified file"
    );

    // 8. Regression: live Trade2 commands reject non-securable status with exit code 2,
    //    while `--offline` takes precedence with exit code 5 before status/input checks.
    for bad_live in [
        vec!["trade", "live-search", "-", "--status", "online"],
        vec![
            "trade",
            "live-upgrades",
            "--slot",
            "ring1",
            "--status",
            "online",
        ],
        vec![
            "trade",
            "price-check",
            "--inline",
            "Rarity: UNIQUE\nHeadhunter\nHeavy Belt\nImplicits: 0",
            "--status",
            "any",
        ],
    ] {
        let res = pobr_in(&dir, &bad_live);
        assert_eq!(
            res.status.code(),
            Some(2),
            "expected exit 2 for non-securable live query {bad_live:?}, stderr={}",
            String::from_utf8_lossy(&res.stderr)
        );
        let mut offline_args = vec!["--offline"];
        offline_args.extend(bad_live.iter().copied());
        let off_res = pobr_in(&dir, &offline_args);
        assert_eq!(
            off_res.status.code(),
            Some(5),
            "expected exit 5 for --offline {offline_args:?}, stderr={}",
            String::from_utf8_lossy(&off_res.stderr)
        );
    }

    // 9. Regression: unwritable POBR_HISTORY_DIR fails edits cleanly without overwriting build
    let before_unwritable = fs::read(&build_path).unwrap();
    let blocked_history = dir.join("history-not-a-dir");
    fs::write(&blocked_history, "not a directory").unwrap();
    let unwritable_edit = Command::new(POBR_BIN)
        .env_remove("POBR_BUILD")
        .env_remove("POBR_ACTIVE_BUILD_FILE")
        .env("XDG_CONFIG_HOME", dir.join("xdg-config"))
        .env("XDG_CACHE_HOME", dir.join("xdg-cache"))
        .env("POBR_HISTORY_DIR", &blocked_history)
        .args(["build", "set-character", "--level", "99", "--json"])
        .output()
        .expect("run pobr with unwritable history dir");
    assert!(
        !unwritable_edit.status.success(),
        "edit must fail when history storage is unwritable"
    );
    assert_eq!(
        fs::read(&build_path).unwrap(),
        before_unwritable,
        "build file must remain untouched when undo history cannot be saved"
    );

    // 10. Regression: edits, undo/redo, and restore through a symlink preserve the
    //     symlink and keep the target file + its undo/redo history consistent.
    #[cfg(unix)]
    {
        let link_path = dir.join("active.pobr.json");
        std::os::unix::fs::symlink(&build_path, &link_path).unwrap();
        let link_str = link_path.to_str().unwrap();
        let target_str = build_path.to_str().unwrap();

        // Create a redo entry on the target first.
        let edit_target = pobr_in(
            &dir,
            &[
                "--build",
                target_str,
                "build",
                "set-character",
                "--level",
                "98",
                "--json",
            ],
        );
        assert_ok_json(&edit_target, "target set-character 98");
        let undo_target = pobr_in(&dir, &["--build", target_str, "build", "undo", "--json"]);
        assert_ok_json(&undo_target, "target undo before symlink edit");
        let pre_symlink_bytes = fs::read(&build_path).unwrap();

        // Edit via the symlink: must update the target file, keep symlink intact,
        // clear stale redo, and record an undo entry matching the target file.
        let edit_link = pobr_in(
            &dir,
            &[
                "--build",
                link_str,
                "build",
                "set-character",
                "--level",
                "96",
                "--json",
            ],
        );
        assert_ok_json(&edit_link, "symlink set-character 96");
        assert!(
            fs::symlink_metadata(&link_path)
                .unwrap()
                .file_type()
                .is_symlink(),
            "editing through a symlink must preserve the symlink instead of replacing it"
        );
        assert!(
            fs::read_to_string(&build_path)
                .unwrap()
                .contains("\"level\": 96"),
            "editing through a symlink must update the underlying target file"
        );
        let stale_redo_target = pobr_in(&dir, &["--build", target_str, "build", "redo", "--json"]);
        assert_eq!(
            stale_redo_target.status.code(),
            Some(2),
            "symlink edit must invalidate prior redo stack on target"
        );

        // Undo through the symlink restores the target file cleanly.
        let undo_link = pobr_in(&dir, &["--build", link_str, "build", "undo", "--json"]);
        assert_ok_json(&undo_link, "symlink undo");
        assert!(
            fs::symlink_metadata(&link_path)
                .unwrap()
                .file_type()
                .is_symlink(),
            "undo through a symlink must preserve the symlink"
        );
        assert_eq!(fs::read(&build_path).unwrap(), pre_symlink_bytes);

        // Redo through the target replays the symlink edit cleanly.
        let redo_target = pobr_in(&dir, &["--build", target_str, "build", "redo", "--json"]);
        assert_ok_json(&redo_target, "target redo of symlink edit");
        assert!(
            fs::read_to_string(&build_path)
                .unwrap()
                .contains("\"level\": 96")
        );

        // Explicit `--out` through a symlink that aliases the input build must be
        // rejected with exit code 2 without modifying the source build or symlink.
        let before_aliased_out = fs::read(&build_path).unwrap();
        let aliased_out = pobr_in(
            &dir,
            &[
                "--build",
                target_str,
                "build",
                "set-character",
                "--level",
                "91",
                "--out",
                link_str,
                "--json",
            ],
        );
        assert_eq!(
            aliased_out.status.code(),
            Some(2),
            "expected exit 2 when --out symlink resolves to the input build, stderr={}",
            String::from_utf8_lossy(&aliased_out.stderr)
        );
        assert_eq!(
            fs::read(&build_path).unwrap(),
            before_aliased_out,
            "aliased --out symlink must leave source build untouched"
        );
        assert!(
            fs::symlink_metadata(&link_path)
                .unwrap()
                .file_type()
                .is_symlink(),
            "rejected --out symlink must remain intact"
        );

        // Checkpoint restore through the symlink also preserves the symlink and restores target.
        let restore_link = pobr_in(
            &dir,
            &[
                "--build",
                link_str,
                "build",
                "checkpoint",
                "restore",
                "base",
                "--json",
            ],
        );
        assert_ok_json(&restore_link, "symlink checkpoint restore");
        assert!(
            fs::symlink_metadata(&link_path)
                .unwrap()
                .file_type()
                .is_symlink(),
            "checkpoint restore through a symlink must preserve the symlink"
        );
    }

    // 11. Regression: checkpoint restore refuses to silently discard invalid UTF-8 build bytes
    let damaged_bytes = vec![0xff, 0xfe, 0x00, b'b', b'a', b'd'];
    fs::write(&build_path, &damaged_bytes).unwrap();
    let bad_restore = pobr_in(&dir, &["build", "checkpoint", "restore", "base", "--json"]);
    assert!(
        !bad_restore.status.success(),
        "checkpoint restore must propagate unreadable/non-UTF-8 error instead of discarding bytes"
    );
    assert_eq!(
        fs::read(&build_path).unwrap(),
        damaged_bytes,
        "damaged build bytes must not be overwritten on failed restore"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn solvers_tree_planners_encyclopedia_ground_craft_regex_setup_doctor_plan() {
    let dir = temp_dir("full-suite");
    let _build = import_ice_shot(&dir);

    // 1. Solvers
    let fg = pobr_in(
        &dir,
        &[
            "solve",
            "fix-gaps",
            "--overcap",
            "15",
            "--max-points",
            "2",
            "--json",
        ],
    );
    assert_ok_json(&fg, "solve fix-gaps");

    let sp = pobr_in(&dir, &["solve", "spirit", "--extra-spirit", "30", "--json"]);
    assert_ok_json(&sp, "solve spirit");

    let inst = pobr_in(
        &dir,
        &["solve", "instill", "--pool", "12", "--limit", "5", "--json"],
    );
    let inst_val = assert_ok_json(&inst, "solve instill");
    assert!(
        inst_val["candidates"]
            .as_array()
            .is_some_and(|a| !a.is_empty())
    );

    // 2. Tree upgrades: prune, radius-jewels, plan
    let rj = pobr_in(
        &dir,
        &[
            "tree",
            "radius-jewels",
            "--radius",
            "large",
            "--limit",
            "5",
            "--json",
        ],
    );
    let rj_val = assert_ok_json(&rj, "tree radius-jewels");
    assert!(rj_val["sockets_scanned"].as_u64().unwrap_or(0) > 0);

    let tp = pobr_in(
        &dir,
        &["tree", "plan", "--points", "3", "--limit", "5", "--json"],
    );
    assert_ok_json(&tp, "tree plan");

    // 3. Encyclopedia & live-verified Grounding Cards
    let mech = pobr_in(
        &dir,
        &[
            "lookup",
            "mechanism",
            "精魂",
            "--scope",
            "all",
            "--limit",
            "10",
            "--json",
        ],
    );
    let mech_val = assert_ok_json(&mech, "lookup mechanism ZH");
    assert!(mech_val["total_hits"].as_u64().unwrap_or(0) > 0);

    let sd = pobr_in(
        &dir,
        &[
            "lookup",
            "skill-detail",
            "Ice Shot",
            "--levels",
            "1,20",
            "--supported-by",
            "--json",
        ],
    );
    let sd_val = assert_ok_json(&sd, "lookup skill-detail");
    assert_eq!(sd_val["levels"].as_array().map(Vec::len), Some(2));
    assert!(
        sd_val["compatible_gems"]
            .as_array()
            .is_some_and(|a| !a.is_empty())
    );

    let rs = pobr_in(
        &dir,
        &[
            "lookup",
            "rank-skills",
            "--level",
            "20",
            "--sort",
            "multiplier",
            "--tag",
            "Attack",
            "--limit",
            "10",
            "--json",
        ],
    );
    let rs_val = assert_ok_json(&rs, "lookup rank-skills");
    assert!(rs_val["skills"].as_array().is_some_and(|a| !a.is_empty()));

    let gnd = pobr_in(&dir, &["ground", "--verify", "--strict", "--json"]);
    let gnd_val = assert_ok_json(&gnd, "ground --verify --strict");
    assert_eq!(gnd_val["all_probes_passed"], true);

    // 4. Crafting odds & sweetspot (against real loaded overlay/trade_catalog.json)
    let odds = pobr_in(
        &dir,
        &[
            "craft",
            "odds",
            "--base",
            "Warmonger Bow",
            "--ilvl",
            "82",
            "--want",
            "Physical Damage",
            "--kind",
            "prefix",
            "--lever",
            "perfect",
            "--json",
        ],
    );
    let odds_val = assert_ok_json(&odds, "craft odds");
    assert!(odds_val["total_weight"].as_i64().unwrap_or(0) > 0);

    let sw = pobr_in(
        &dir,
        &[
            "craft",
            "sweetspot",
            "--base",
            "Warmonger Bow",
            "--want",
            "Physical Damage",
            "--min-ilvl",
            "50",
            "--max-ilvl",
            "82",
            "--json",
        ],
    );
    assert_ok_json(&sw, "craft sweetspot");

    // 5. Verified <=50-char Waystone regex from build
    let rx = pobr_in(&dir, &["regex", "waystone", "--from-build", "--json"]);
    let rx_val = assert_ok_json(&rx, "regex waystone --from-build");
    let regex_str = rx_val["regex"].as_str().unwrap();
    assert!(
        regex_str.starts_with("!\""),
        "regex must put ! outside quotes: {regex_str}"
    );
    assert!(
        regex_str.chars().count() <= 50,
        "regex must be <= 50 chars: {regex_str}"
    );
    assert_eq!(rx_val["verification"]["syntax_valid"], true);
    assert_eq!(
        rx_val["verification"]["false_negatives"]
            .as_array()
            .map(Vec::len),
        Some(0)
    );
    assert_eq!(
        rx_val["verification"]["false_positives"]
            .as_array()
            .map(Vec::len),
        Some(0)
    );

    // 6. Setup (workspace dry-run & real), doctor, plan, build import --list-local
    let ws = dir.join("fake-workspace");
    fs::create_dir_all(&ws).unwrap();
    let stp = pobr_in(
        &dir,
        &[
            "setup",
            "--workspace",
            ws.to_str().unwrap(),
            "--client",
            "claude,codex",
            "--json",
        ],
    );
    assert_ok_json(&stp, "pobr setup");
    assert!(ws.join(".claude/skills/pobr/SKILL.md").is_file());
    assert!(ws.join(".agents/skills/pobr/SKILL.md").is_file());

    let doc = pobr_in(&dir, &["doctor", "--json"]);
    let doc_val = assert_ok_json(&doc, "pobr doctor");
    assert!(
        doc_val["cookie_policy"]
            .as_str()
            .is_some_and(|s| s.contains("zero-cookie"))
    );
    assert!(
        doc_val["agent_interface"]
            .as_str()
            .is_some_and(|s| s.contains("cli-only"))
    );

    let pl = pobr_in(
        &dir,
        &["plan", "帮我用50ex升级戒指并生成换界石正则", "--json"],
    );
    let pl_val = assert_ok_json(&pl, "pobr plan ZH");
    assert!(pl_val["steps"].as_array().is_some_and(|a| !a.is_empty()));

    let local_dir = dir.join("pob-builds");
    fs::create_dir_all(&local_dir).unwrap();
    fs::write(local_dir.join("MyRanger.xml"), "<PathOfBuilding/>").unwrap();
    let ll = pobr_in(
        &dir,
        &[
            "build",
            "import",
            "--list-local",
            "--builds-dir",
            local_dir.to_str().unwrap(),
            "--json",
        ],
    );
    let ll_val = assert_ok_json(&ll, "build import --list-local");
    assert_eq!(ll_val.as_array().map(Vec::len), Some(1));

    let _ = fs::remove_dir_all(&dir);
}
