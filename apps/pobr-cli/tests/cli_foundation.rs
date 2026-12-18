//! End-to-end binary tests for Wave 1 CLI foundation:
//! - `pobr --skill [topic]` with zero game data
//! - Standalone data resolution + `--data-pack` + `pobr data info|locales|path|verify`
//! - CSV-first / concise KV / `--json` / `--compact` / `--text` output modes
//! - Structured JSON stderr + deterministic exit codes (0, 2, 3, 4)
//! - Web-compatible `.pobr.json` (`SavedSession` v1) & `BuildWorkspace` operations
//! - Full backward compatibility of all 7 legacy subcommands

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
        "pobr-cli-foundation-{tag}-{}-{id}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn pobr_cmd() -> Command {
    let mut cmd = Command::new(POBR_BIN);
    cmd.env_remove("POBR_BUILD");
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

fn parse_stderr_error(out: &Output) -> Value {
    let err = stderr_str(out);
    serde_json::from_str(err.trim())
        .unwrap_or_else(|e| panic!("expected JSON error on stderr, got {err:?}: {e}"))
}

// ---------------------------------------------------------------------------
// 1. Built-in `pobr --skill [topic]` (zero data dependency)
// ---------------------------------------------------------------------------

#[test]
fn skill_runs_without_game_data_stays_concise_and_lists_working_topics() {
    let out = pobr_cmd()
        .env("POBR_DATA_ROOT", "/nonexistent/pobr-data-root")
        .arg("--skill")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "stderr={}", stderr_str(&out));
    let overview = stdout_str(&out);
    let lines = overview.lines().count();
    assert!(lines <= 180, "overview exceeded 180 lines ({lines})");
    assert!(overview.contains("pobr data verify"), "{overview}");
    assert!(overview.contains("unsupported_modifiers"), "{overview}");
    assert!(
        !overview.contains("pobr-cli"),
        "skill must refer to CLI as `pobr`, never `pobr-cli`"
    );
    assert!(
        !overview.to_ascii_lowercase().contains("mcp"),
        "skill must not mention MCP"
    );

    let list_out = pobr_cmd()
        .env("POBR_DATA_ROOT", "/nonexistent/pobr-data-root")
        .args(["--skill", "list"])
        .output()
        .unwrap();
    assert_eq!(list_out.status.code(), Some(0));
    let list_text = stdout_str(&list_out);
    let topics: Vec<&str> = list_text
        .lines()
        .filter_map(|line| {
            let rest = line.strip_prefix("- `")?;
            let name = rest.split('`').next()?;
            (!name.contains(' ')).then_some(name)
        })
        .collect();
    assert!(topics.contains(&"data"));
    assert!(topics.contains(&"build"));
    assert!(topics.contains(&"calc"));
    assert!(topics.contains(&"schemas"));

    for topic in topics {
        let topic_out = pobr_cmd()
            .env("POBR_DATA_ROOT", "/nonexistent/pobr-data-root")
            .args(["--skill", topic])
            .output()
            .unwrap();
        assert_eq!(
            topic_out.status.code(),
            Some(0),
            "topic {topic} failed: {}",
            stderr_str(&topic_out)
        );
        let text = stdout_str(&topic_out);
        assert!(!text.trim().is_empty(), "topic {topic} empty");
        assert!(
            !text.contains("pobr-cli"),
            "topic {topic} must not say pobr-cli"
        );
        assert!(
            !text.to_ascii_lowercase().contains("mcp"),
            "topic {topic} must not mention MCP"
        );
    }

    // Unknown topic -> exit 2 + JSON error
    let bad = pobr_cmd()
        .env("POBR_DATA_ROOT", "/nonexistent/pobr-data-root")
        .args(["--skill", "does-not-exist"])
        .output()
        .unwrap();
    assert_eq!(bad.status.code(), Some(2));
    let err = parse_stderr_error(&bad);
    assert_eq!(err["code"], "bad_request");
}

// ---------------------------------------------------------------------------
// 2. `pobr data` + standalone resolution + `--data-pack`
// ---------------------------------------------------------------------------

#[test]
fn data_commands_csv_kv_json_and_data_pack_verify() {
    let dir = temp_dir("data-pack");

    // `data path`: default bare path, `--json` structured
    let path_default = run_pobr(&["data", "path"]);
    assert_eq!(
        path_default.status.code(),
        Some(0),
        "{}",
        stderr_str(&path_default)
    );
    let version_dir = PathBuf::from(stdout_str(&path_default).trim());
    assert!(
        version_dir.is_dir(),
        "resolved dir: {}",
        version_dir.display()
    );

    let path_json_out = run_pobr(&["data", "path", "--json"]);
    assert_eq!(path_json_out.status.code(), Some(0));
    let path_json: Value = serde_json::from_str(&stdout_str(&path_json_out)).unwrap();
    assert_eq!(path_json["is_pack"], false);
    assert_eq!(path_json["path"], version_dir.display().to_string());

    // `data info`: default concise KV, `--csv` key,value, `--json` full object
    let info_kv = run_pobr(&["data", "info"]);
    assert_eq!(info_kv.status.code(), Some(0));
    let info_text = stdout_str(&info_kv);
    assert!(info_text.contains("version:"), "{info_text}");
    assert!(info_text.contains("data_source:"), "{info_text}");

    let info_csv = run_pobr(&["data", "info", "--csv"]);
    assert_eq!(info_csv.status.code(), Some(0));
    assert!(stdout_str(&info_csv).starts_with("key,value\n"));

    let info_json_out = run_pobr(&["data", "info", "--json"]);
    assert_eq!(info_json_out.status.code(), Some(0));
    let disk_info: Value = serde_json::from_str(&stdout_str(&info_json_out)).unwrap();
    assert!(disk_info["version"].as_str().is_some());
    assert!(disk_info["schema_version"].as_u64().is_some());
    assert!(
        disk_info["locales"]
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l == "en-US")
    );

    // `data locales`: default RFC-4180 CSV!
    let locales_csv_out = run_pobr(&["data", "locales"]);
    assert_eq!(locales_csv_out.status.code(), Some(0));
    let locales_csv = stdout_str(&locales_csv_out);
    assert!(
        locales_csv.starts_with("code,role,templates,fallback,chain\nen-US,source,"),
        "{locales_csv}"
    );

    // `data verify`: directory mode
    let verify_out = run_pobr(&["data", "verify", "--json"]);
    assert_eq!(
        verify_out.status.code(),
        Some(0),
        "{}",
        stderr_str(&verify_out)
    );
    let verify_json: Value = serde_json::from_str(&stdout_str(&verify_out)).unwrap();
    assert_eq!(verify_json["ok"], true);
    assert!(verify_json["counts"]["passive_nodes"].as_u64().unwrap() > 0);
    assert!(verify_json["counts"]["skill_gems"].as_u64().unwrap() > 0);

    // Pack real prepared data into `pobr-data.json.gz` and verify `--data-pack`
    let pack_path = dir.join("pobr-data.json.gz");
    let gz = pobr_gamedata::pack::pack_version_dir_to_gz(&version_dir).unwrap();
    fs::write(&pack_path, gz).unwrap();
    let pack_str = pack_path.to_str().unwrap();

    let pack_verify = pobr_cmd()
        .env("POBR_DATA_ROOT", "/nonexistent/ignored-because-pack-wins")
        .args(["--data-pack", pack_str, "data", "verify", "--json"])
        .output()
        .unwrap();
    assert_eq!(
        pack_verify.status.code(),
        Some(0),
        "{}",
        stderr_str(&pack_verify)
    );
    let pack_verify_json: Value = serde_json::from_str(&stdout_str(&pack_verify)).unwrap();
    assert_eq!(pack_verify_json["ok"], true);
    assert_eq!(pack_verify_json["data_source"], "pack");
    assert_eq!(pack_verify_json["is_pack"], true);
    assert_eq!(pack_verify_json["data_sha256"], disk_info["data_sha256"]);

    // Legacy `parse-mod` also works seamlessly with `--data-pack`!
    let pack_parse = pobr_cmd()
        .env("POBR_DATA_ROOT", "/nonexistent")
        .args(["--data-pack", pack_str, "parse-mod", "+50 to maximum Life"])
        .output()
        .unwrap();
    assert_eq!(
        pack_parse.status.code(),
        Some(0),
        "{}",
        stderr_str(&pack_parse)
    );
    let parsed_mod: Value = serde_json::from_str(&stdout_str(&pack_parse)).unwrap();
    assert_eq!(parsed_mod["status"], "Parsed");
    assert_eq!(parsed_mod["mods"][0]["name"], "MaximumLife");

    // Missing POBR_DATA_ROOT -> exit 4 + `data_not_found`
    let missing_data = pobr_cmd()
        .env("POBR_DATA_ROOT", "/nonexistent/pobr-missing")
        .args(["data", "info"])
        .output()
        .unwrap();
    assert_eq!(missing_data.status.code(), Some(4));
    assert_eq!(parse_stderr_error(&missing_data)["code"], "data_not_found");

    // Corrupt pack -> exit 4 + `not_initialized`
    let corrupt_pack = dir.join("corrupt.json.gz");
    fs::write(&corrupt_pack, b"not valid gzip").unwrap();
    let corrupt_out = run_pobr(&[
        "--data-pack",
        corrupt_pack.to_str().unwrap(),
        "data",
        "verify",
    ]);
    assert_eq!(corrupt_out.status.code(), Some(4));
    assert_eq!(parse_stderr_error(&corrupt_out)["code"], "not_initialized");

    let _ = fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------
// 3. `pobr build` `.pobr.json` round-trip, notes, dry-run, export, import
// ---------------------------------------------------------------------------

#[test]
fn build_new_import_show_notes_export_roundtrip_and_errors() {
    let dir = temp_dir("build-roundtrip");

    // `build new --dry-run` does not write file
    let dry_path = dir.join("dry.pobr.json");
    let dry_out = run_pobr(&[
        "build",
        "new",
        "--class",
        "Ranger",
        "--ascendancy",
        "Deadeye",
        "--level",
        "90",
        "-o",
        dry_path.to_str().unwrap(),
        "--dry-run",
        "--json",
    ]);
    assert_eq!(dry_out.status.code(), Some(0), "{}", stderr_str(&dry_out));
    assert!(!dry_path.exists());
    let dry_receipt: Value = serde_json::from_str(&stdout_str(&dry_out)).unwrap();
    assert_eq!(dry_receipt["dry_run"], true);
    assert_eq!(dry_receipt["summary"]["character"]["class_name"], "Ranger");
    assert_eq!(
        dry_receipt["summary"]["character"]["ascendancy_name"],
        "Deadeye"
    );

    // `build new` actual write + invalid level/class -> exit 2
    let blank_path = dir.join("blank.pobr.json");
    let new_out = run_pobr(&[
        "build",
        "new",
        "--class",
        "Ranger",
        "--level",
        "90",
        "--notes",
        "Initial note",
        "-o",
        blank_path.to_str().unwrap(),
    ]);
    assert_eq!(new_out.status.code(), Some(0), "{}", stderr_str(&new_out));
    assert!(blank_path.is_file());
    let saved: Value = serde_json::from_str(&fs::read_to_string(&blank_path).unwrap()).unwrap();
    assert_eq!(saved["version"], 1);
    assert_eq!(saved["notes"], "Initial note");
    assert!(saved["state"]["pobCode"].is_null());
    assert_eq!(saved["state"]["character"]["level"], 90);

    let bad_level = run_pobr(&["build", "new", "--class", "Ranger", "--level", "0"]);
    assert_eq!(bad_level.status.code(), Some(2));
    assert_eq!(parse_stderr_error(&bad_level)["code"], "bad_request");

    let bad_class = run_pobr(&["build", "new", "--class", "NotARealClass"]);
    assert_eq!(bad_class.status.code(), Some(2));
    assert_eq!(parse_stderr_error(&bad_class)["code"], "bad_request");

    // Import real PoB2 share code from stdin (`-`) -> `.pobr.json`
    let ice_path = dir.join("ice.pobr.json");
    let import_out = run_pobr_stdin(
        &[
            "build",
            "import",
            "-",
            "-o",
            ice_path.to_str().unwrap(),
            "--json",
        ],
        ICE_SHOT_CODE.trim(),
    );
    assert_eq!(
        import_out.status.code(),
        Some(0),
        "{}",
        stderr_str(&import_out)
    );
    let import_receipt: Value = serde_json::from_str(&stdout_str(&import_out)).unwrap();
    assert_eq!(import_receipt["source_format"], "code");
    assert_eq!(
        import_receipt["summary"]["character"]["class_name"],
        "Shadow"
    );
    assert_eq!(
        import_receipt["summary"]["character"]["ascendancy_name"],
        "Assassin"
    );

    // `build show` via POBR_BUILD env var (default concise KV, `--csv`, `--json`, `--full`)
    let show_env = pobr_cmd()
        .env("POBR_BUILD", &ice_path)
        .args(["build", "show"])
        .output()
        .unwrap();
    assert_eq!(show_env.status.code(), Some(0));
    assert!(stdout_str(&show_env).contains("Lv94 Shadow (Assassin)"));

    let show_full = run_pobr(&["build", "show", "-b", ice_path.to_str().unwrap(), "--full"]);
    assert_eq!(show_full.status.code(), Some(0));
    let full_json: Value = serde_json::from_str(&stdout_str(&show_full)).unwrap();
    assert_eq!(full_json["version"], 1);
    assert_eq!(full_json["state"]["character"]["level"], 94);

    // `build notes --set` in-place + `--dry-run`
    let notes_dry = run_pobr(&[
        "build",
        "notes",
        "-b",
        ice_path.to_str().unwrap(),
        "--set",
        "SHOULD NOT WRITE",
        "--dry-run",
    ]);
    assert_eq!(notes_dry.status.code(), Some(0));
    let notes_set = run_pobr(&[
        "build",
        "notes",
        "-b",
        ice_path.to_str().unwrap(),
        "--set",
        "CLI updated overview",
    ]);
    assert_eq!(notes_set.status.code(), Some(0));
    let notes_read = run_pobr(&["build", "notes", "-b", ice_path.to_str().unwrap()]);
    assert_eq!(notes_read.status.code(), Some(0));
    assert_eq!(stdout_str(&notes_read).trim(), "CLI updated overview");

    // `build export --format code` (raw default) -> pipe into `calculate-build` and verify parity
    let exported = run_pobr(&[
        "build",
        "export",
        "-b",
        ice_path.to_str().unwrap(),
        "--format",
        "code",
    ]);
    assert_eq!(exported.status.code(), Some(0), "{}", stderr_str(&exported));
    let exported_code = stdout_str(&exported).trim().to_string();
    assert!(!exported_code.is_empty() && !exported_code.starts_with('{'));

    let orig_calc = run_pobr_stdin(&["calculate-build"], ICE_SHOT_CODE.trim());
    let roundtrip_calc = run_pobr_stdin(&["calculate-build"], &exported_code);
    assert_eq!(orig_calc.status.code(), Some(0));
    assert_eq!(roundtrip_calc.status.code(), Some(0));
    let orig_val: Value = serde_json::from_str(&stdout_str(&orig_calc)).unwrap();
    let rt_val: Value = serde_json::from_str(&stdout_str(&roundtrip_calc)).unwrap();
    let life_diff = (orig_val["output"]["life"].as_f64().unwrap()
        - rt_val["output"]["life"].as_f64().unwrap())
    .abs();
    assert!(
        life_diff < 1e-6,
        "life drifted after .pobr.json roundtrip: {life_diff}"
    );

    // `build export --format build-file` -> `build import` roundtrip
    let build_file_path = dir.join("ice.build");
    let export_bf = run_pobr(&[
        "build",
        "export",
        "-b",
        ice_path.to_str().unwrap(),
        "--format",
        "build-file",
        "--name",
        "Ice Shot CLI",
        "-o",
        build_file_path.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(
        export_bf.status.code(),
        Some(0),
        "{}",
        stderr_str(&export_bf)
    );
    assert!(build_file_path.is_file());
    let reimport_bf = run_pobr(&["build", "import", build_file_path.to_str().unwrap()]);
    assert_eq!(
        reimport_bf.status.code(),
        Some(0),
        "{}",
        stderr_str(&reimport_bf)
    );
    let reimported_bf_val: Value = serde_json::from_str(&stdout_str(&reimport_bf)).unwrap();
    assert_eq!(reimported_bf_val["version"], 1);
    assert_eq!(
        reimported_bf_val["state"]["character"]["class_name"],
        "Shadow"
    );

    // Import WeGame JSON
    let wegame_path = dir.join("wegame.json");
    fs::write(
        &wegame_path,
        serde_json::to_string(&json!({
            "format": "wegame",
            "version": 1,
            "role": { "level": 88, "class_name": "Deadeye" },
            "equipments": [],
            "talent_tree": { "hashes": [], "quest_stats": [] },
            "jewel_data": "[]",
            "skills": []
        }))
        .unwrap(),
    )
    .unwrap();
    let wegame_out = run_pobr(&["build", "import", wegame_path.to_str().unwrap()]);
    assert_eq!(
        wegame_out.status.code(),
        Some(0),
        "{}",
        stderr_str(&wegame_out)
    );
    let wg_val: Value = serde_json::from_str(&stdout_str(&wegame_out)).unwrap();
    assert_eq!(wg_val["state"]["character"]["level"], 88);
    assert_eq!(wg_val["state"]["character"]["ascendancy_name"], "Deadeye");

    // Decode error -> exit 3
    let bad_code = run_pobr(&["build", "import", "!!!not-a-pob-code!!!"]);
    assert_eq!(bad_code.status.code(), Some(3));
    assert_eq!(parse_stderr_error(&bad_code)["code"], "decode_error");

    // Unsupported treeVersion in `.pobr.json` -> exit 4
    let old_tree = dir.join("old-tree.pobr.json");
    let mut bad_session = saved.clone();
    bad_session["state"]["treeVersion"] = json!("0_1");
    fs::write(&old_tree, serde_json::to_string(&bad_session).unwrap()).unwrap();
    let old_out = run_pobr(&["build", "show", "-b", old_tree.to_str().unwrap()]);
    assert_eq!(old_out.status.code(), Some(4));
    assert_eq!(parse_stderr_error(&old_out)["code"], "unknown_tree_version");

    // Annotations round-trip through PoB share code export -> import
    let ann_path = dir.join("annotated.pobr.json");
    let mut ann_session = saved;
    ann_session["state"]["annotations"] = json!({"item:ring1": "Crafted life ring"});
    fs::write(
        &ann_path,
        serde_json::to_string_pretty(&ann_session).unwrap(),
    )
    .unwrap();
    let ann_code_out = run_pobr(&[
        "build",
        "export",
        "-b",
        ann_path.to_str().unwrap(),
        "--format",
        "code",
    ]);
    assert_eq!(
        ann_code_out.status.code(),
        Some(0),
        "{}",
        stderr_str(&ann_code_out)
    );
    let ann_reimport = run_pobr_stdin(&["build", "import", "-"], stdout_str(&ann_code_out).trim());
    assert_eq!(
        ann_reimport.status.code(),
        Some(0),
        "{}",
        stderr_str(&ann_reimport)
    );
    let ann_val: Value = serde_json::from_str(&stdout_str(&ann_reimport)).unwrap();
    assert_eq!(ann_val["notes"], "Initial note");
    assert_eq!(
        ann_val["state"]["annotations"]["item:ring1"],
        "Crafted life ring"
    );

    // Clap usage error on new subcommand emits structured JSON error + exit 2
    let usage_err = run_pobr(&["data", "--nonexistent-flag"]);
    assert_eq!(usage_err.status.code(), Some(2));
    assert_eq!(parse_stderr_error(&usage_err)["code"], "bad_request");

    let _ = fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------
// 4. `pobr build workspace` (CSV list, select, add, dup, rename, rm)
// ---------------------------------------------------------------------------

#[test]
fn workspace_commands_support_csv_mutations_and_web_envelope_sync() {
    let dir = temp_dir("workspace");
    let hero_path = dir.join("hero.pobr.json");
    let new_out = run_pobr(&[
        "build",
        "new",
        "--class",
        "Witch",
        "--level",
        "85",
        "--notes",
        "Witch note",
        "-o",
        hero_path.to_str().unwrap(),
    ]);
    assert_eq!(new_out.status.code(), Some(0));

    // Seed a Web `workspaceEnvelope` file
    let starter = pobr_cli::session::SavedSession::new_blank(
        "Ranger",
        "Deadeye",
        90,
        Some("1_0".into()),
        Some("1.0.0.5.3".into()),
        "Starter note",
    )
    .unwrap();
    let ws = pobr_cli::session::BuildWorkspace::create("Starter", starter);
    let ws_file = pobr_cli::session::WorkspaceFile {
        workspace: ws,
        envelope: true,
    };
    let ws_path = dir.join("workspace.json");
    fs::write(&ws_path, ws_file.to_pretty_json().unwrap()).unwrap();
    let ws_str = ws_path.to_str().unwrap();

    // `workspace list` defaults to RFC-4180 CSV
    let list_csv = run_pobr(&["build", "workspace", "list", "-b", ws_str]);
    assert_eq!(list_csv.status.code(), Some(0), "{}", stderr_str(&list_csv));
    let csv_text = stdout_str(&list_csv);
    assert!(
        csv_text.starts_with(
            "build_id,build_name,active_build,stage_id,stage_name,active_stage,level,class,ascendancy,data_version,drafts\n"
        ),
        "{csv_text}"
    );
    assert!(csv_text.contains(",Starter,true,"), "{csv_text}");

    // Cannot remove the only build -> exit 2
    let rm_last = run_pobr(&["build", "workspace", "rm", "-b", ws_str]);
    assert_eq!(rm_last.status.code(), Some(2));
    assert_eq!(parse_stderr_error(&rm_last)["code"], "bad_request");

    // `add` from `.pobr.json`
    let add_out = run_pobr(&[
        "build",
        "workspace",
        "add",
        "-b",
        ws_str,
        "--name",
        "Witch Build",
        "--from",
        hero_path.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(add_out.status.code(), Some(0), "{}", stderr_str(&add_out));
    let add_json: Value = serde_json::from_str(&stdout_str(&add_out)).unwrap();
    assert_eq!(add_json["build_count"], 2);

    // Web envelope top-level synced to newly active Witch build!
    let raw_ws: Value = serde_json::from_str(&fs::read_to_string(&ws_path).unwrap()).unwrap();
    assert_eq!(raw_ws["notes"], "Witch note");
    assert_eq!(raw_ws["state"]["character"]["class_name"], "Witch");

    // `dup --stage` + `rename --stage` + `dup` build + `rename` build + `select` + `rm`
    assert_eq!(
        run_pobr(&[
            "build",
            "workspace",
            "dup",
            "-b",
            ws_str,
            "--stage",
            "--name",
            "Bossing",
        ])
        .status
        .code(),
        Some(0)
    );
    assert_eq!(
        run_pobr(&[
            "build",
            "workspace",
            "rename",
            "-b",
            ws_str,
            "--stage",
            "--name",
            "Uber Bossing",
        ])
        .status
        .code(),
        Some(0)
    );
    assert_eq!(
        run_pobr(&[
            "build",
            "workspace",
            "dup",
            "-b",
            ws_str,
            "Starter",
            "--name",
            "Starter Copy",
        ])
        .status
        .code(),
        Some(0)
    );
    assert_eq!(
        run_pobr(&[
            "build",
            "workspace",
            "rename",
            "-b",
            ws_str,
            "Starter Copy",
            "--name",
            "Starter V2",
        ])
        .status
        .code(),
        Some(0)
    );
    assert_eq!(
        run_pobr(&["build", "workspace", "select", "-b", ws_str, "Starter"])
            .status
            .code(),
        Some(0)
    );
    let after_select: Value = serde_json::from_str(&fs::read_to_string(&ws_path).unwrap()).unwrap();
    assert_eq!(after_select["notes"], "Starter note");

    // Remove stage on Witch Build, then remove Starter V2
    assert_eq!(
        run_pobr(&[
            "build",
            "workspace",
            "rm",
            "-b",
            ws_str,
            "Witch Build",
            "--stage",
            "Uber Bossing",
        ])
        .status
        .code(),
        Some(0)
    );
    assert_eq!(
        run_pobr(&["build", "workspace", "rm", "-b", ws_str, "Starter V2"])
            .status
            .code(),
        Some(0)
    );

    let final_list = run_pobr(&["build", "workspace", "list", "-b", ws_str, "--json"]);
    assert_eq!(final_list.status.code(), Some(0));
    let list_json: Value = serde_json::from_str(&stdout_str(&final_list)).unwrap();
    assert_eq!(list_json["builds"].as_array().unwrap().len(), 2);

    // Bare (non-envelope) workspace supports --dry-run and -o/--out without mutating original
    let bare_ws = pobr_cli::session::BuildWorkspace::create(
        "Bare",
        pobr_cli::session::SavedSession::new_blank("Witch", "", 50, None, None, "").unwrap(),
    );
    let bare_path = dir.join("bare-ws.json");
    let bare_before = serde_json::to_string_pretty(&bare_ws).unwrap();
    fs::write(&bare_path, &bare_before).unwrap();
    let bare_out_path = dir.join("bare-ws-out.json");
    let dry_add = run_pobr(&[
        "build",
        "workspace",
        "add",
        "-b",
        bare_path.to_str().unwrap(),
        "--name",
        "Dry",
        "--dry-run",
    ]);
    assert_eq!(dry_add.status.code(), Some(0), "{}", stderr_str(&dry_add));
    assert_eq!(fs::read_to_string(&bare_path).unwrap(), bare_before);

    let out_add = run_pobr(&[
        "build",
        "workspace",
        "add",
        "-b",
        bare_path.to_str().unwrap(),
        "--name",
        "Copied",
        "-o",
        bare_out_path.to_str().unwrap(),
    ]);
    assert_eq!(out_add.status.code(), Some(0), "{}", stderr_str(&out_add));
    assert_eq!(fs::read_to_string(&bare_path).unwrap(), bare_before);
    let bare_after: Value =
        serde_json::from_str(&fs::read_to_string(&bare_out_path).unwrap()).unwrap();
    assert!(bare_after.get("workspace").is_none());
    assert_eq!(bare_after["builds"].as_array().unwrap().len(), 2);

    let _ = fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------
// 5. All 7 legacy subcommands preserve exact backward compatibility
// ---------------------------------------------------------------------------

#[test]
fn all_seven_legacy_subcommands_work_end_to_end() {
    // 1. calculate
    let calc = run_pobr(&[
        "calculate",
        "--base-life",
        "1000",
        "--mod",
        "+50 to maximum Life",
    ]);
    assert_eq!(calc.status.code(), Some(0), "{}", stderr_str(&calc));
    let calc_val: Value = serde_json::from_str(&stdout_str(&calc)).unwrap();
    assert_eq!(calc_val["output"]["life"], 1050.0);

    // 2. parse-mod
    let pm = run_pobr(&["parse-mod", "50% increased maximum Life"]);
    assert_eq!(pm.status.code(), Some(0));
    let pm_val: Value = serde_json::from_str(&stdout_str(&pm)).unwrap();
    assert_eq!(pm_val["status"], "Parsed");

    // 3. explain-mod
    let em = run_pobr(&["explain-mod", "+50 to maximum Life", "--json"]);
    assert_eq!(em.status.code(), Some(0));
    let em_val: Value = serde_json::from_str(&stdout_str(&em)).unwrap();
    assert_eq!(em_val["status"], "Parsed");

    // 4. parse-item (--text flag must NOT conflict with global output flags!)
    let pi = run_pobr(&[
        "parse-item",
        "--text",
        "Rarity: Rare\nGloom Coil\nIron Ring\n--------\n+40 to maximum Life",
    ]);
    assert_eq!(pi.status.code(), Some(0), "{}", stderr_str(&pi));
    let pi_val: Value = serde_json::from_str(&stdout_str(&pi)).unwrap();
    assert_eq!(pi_val["base"], "Iron Ring");

    // 5. encode-code (--text flag must NOT conflict!) & 6. decode-code
    let xml = "<PathOfBuilding><Build level=\"90\"/></PathOfBuilding>";
    let enc = run_pobr(&["encode-code", "--text", xml]);
    assert_eq!(enc.status.code(), Some(0), "{}", stderr_str(&enc));
    let code = stdout_str(&enc).trim().to_string();

    let dec = run_pobr(&["decode-code", &code]);
    assert_eq!(dec.status.code(), Some(0));
    assert_eq!(stdout_str(&dec).trim(), xml);

    // 7. calculate-build
    let cb = run_pobr_stdin(&["calculate-build"], ICE_SHOT_CODE.trim());
    assert_eq!(cb.status.code(), Some(0), "{}", stderr_str(&cb));
    let cb_val: Value = serde_json::from_str(&stdout_str(&cb)).unwrap();
    assert_eq!(cb_val["build"]["class_name"], "Shadow");
    assert!(cb_val["output"]["life"].as_f64().unwrap() > 100.0);

    // Verify help output calls the CLI `pobr`, never `pobr-cli`
    let help = run_pobr(&["--help"]);
    assert_eq!(help.status.code(), Some(0));
    let help_text = stdout_str(&help);
    assert!(help_text.contains("Usage: pobr"), "{help_text}");
    assert!(!help_text.contains("pobr-cli"), "{help_text}");
}
