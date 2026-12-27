use std::io::Write;
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};

const UNMAPPED: &str = r#"{"packets":[{"instance_id":"probe","domain":{"kind":"passive"},"slots":[{"stat_id":"unmapped","value":2}]}]}"#;

fn cli(args: &[&str]) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_pobr"));
    cmd.env_remove("POBR_BUILD")
        .env_remove("POBR_PACK")
        .args(args);
    cmd
}

fn run(args: &[&str]) -> Output {
    cli(args).output().unwrap()
}

fn pipe(args: &[&str], input: &[u8]) -> std::io::Result<Output> {
    let mut child = cli(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    child.stdin.take().unwrap().write_all(input)?;
    child.wait_with_output()
}

fn parse(bytes: &[u8]) -> Value {
    serde_json::from_slice(bytes).unwrap()
}

#[test]
fn rejects_bad_arguments_before_loading_inputs_or_running_commands() {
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
        let output = run(&[args, &["--compact"]].concat());
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(output.stdout.is_empty(), "{args:?}");
        let err = parse(&output.stderr);
        assert_eq!(err["error"]["kind"], "bad_request", "{args:?}");
        if args.contains(&"--buid") {
            assert!(err["error"]["message"].as_str().unwrap().contains("--buid"));
        }
    }
}

#[test]
fn rejects_documents_and_typos_instead_of_calculating_default_values() {
    for build in [r#"{"base_lfie":1234}"#, r#"{"name":"plan","passives":[]}"#] {
        let out = run(&["calc", "--compact", "--build", build]);
        assert_eq!(out.status.code(), Some(3));
        assert!(out.stdout.is_empty());
        let err = parse(&out.stderr);
        assert_eq!(err["error"]["kind"], "decode");
    }
}

#[test]
fn evaluates_partial_build_with_global_options_before_or_after_command() {
    for args in [
        ["--compact", "calc", "--build", r#"{"base_life":1234}"#],
        ["-b", r#"{"base_life":1234}"#, "calc", "--json"],
    ] {
        let output = run(&[&args[..], &["--metrics", "max_life"]].concat());
        assert!(output.status.success(), "{output:?}");
        let report = parse(&output.stdout);
        assert_eq!(report["metrics"], json!({"max_life":1234.0}));
        assert_eq!(report["complete"], true);
    }
}

#[test]
fn discovers_help_and_bounds_machine_output() {
    let list = parse(&run(&["--json", "--skill", "list", "--compact"]).stdout);
    for topic in ["verify", "plan", "decode-item", "import-code", "serve"] {
        assert!(list["topics"].as_array().unwrap().contains(&json!(topic)));
        let help = parse(&run(&[topic, "--help", "--json"]).stdout);
        assert_eq!(help["topic"], topic);
        let text = run(&["help", topic]).stdout;
        assert_eq!(text, help["text"].as_str().unwrap().as_bytes());
    }
    let out = run(&["--skill", "--fields", "text", "--max-output-bytes", "1"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
    assert_eq!(parse(&out.stderr)["error"]["kind"], "output_limit");
}

#[test]
fn import_code_pipes_build_and_diagnostics_into_calc() -> std::io::Result<()> {
    let code = pobr_core::build_export::encode_pob_xml(
        r#"<PathOfBuilding><Build level="18" className="Witch"/>
        <Items><Item id="1">Ring
        --------
        +50 to maximum Life</Item><Slot name="Ring 1" itemId="1"/></Items></PathOfBuilding>"#,
    )
    .unwrap();
    let decoded = parse(&run(&["decode-code", &code, "--json"]).stdout);
    assert_eq!(decoded["raw_items"].as_array().unwrap().len(), 1);
    let out = pipe(&["import-code", "-", "--compact"], code.as_bytes())?;
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        parse(&out.stderr),
        json!({"unmatched_item_lines":1, "import_unsupported_count":1})
    );
    let build = parse(&out.stdout);
    assert_eq!(build["level"], 18);
    let projected = parse(&run(&["import-code", &code, "--fields", "level"]).stdout);
    assert_eq!(projected["import_unsupported"], build["import_unsupported"]);
    let calc = pipe(&["calc", "-b", "-", "--json"], &out.stdout)?;
    assert!(calc.status.success(), "{calc:?}");
    let report = parse(&calc.stdout);
    assert_eq!(report["complete"], false);
    assert_eq!(
        report["coverage_gate"]["unsupported"],
        build["import_unsupported"]
    );
    Ok(())
}

#[test]
fn calc_csv_reports_coverage_per_metric() {
    for (stat, reason) in [
        ("randomly_possessed_every_x_ms", "in_game_random_effect"),
        (
            "missing_life_%_gained_as_life_before_hit",
            "missing_scenario_input",
        ),
    ] {
        let out = run(&["calc", "-b", &UNMAPPED.replace("unmapped", stat)]);
        assert!(out.status.success());
        assert!(
            str::from_utf8(&out.stdout)
                .unwrap()
                .contains(&format!("{reason}: 1\n"))
        );
    }
    for flags in [&["--csv"][..], &["--format", "csv"]] {
        let out = run(&[flags, &["calc", "-b", UNMAPPED, "--metrics", "max_life"]].concat());
        assert!(out.status.success());
        assert_eq!(
            str::from_utf8(&out.stdout).unwrap(),
            "metric,value,complete,unsupported,ambiguous\nmax_life,1000,false,1,0\n"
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
        let out = run(args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(out.stdout.is_empty(), "{args:?}");
    }
    assert_eq!(parse(&run(&["ablate", "--fields", "id"]).stdout), json!([]));
}

#[test]
fn projected_reports_keep_incomplete_verdicts_and_sources() {
    let project = |args: &[&str], fields| {
        let out = run(&[args, &["-b", UNMAPPED, "--fields", fields, "--compact"]].concat());
        assert!(out.status.success(), "{out:?}");
        parse(&out.stdout)
    };
    let path = "source_stats.probe.0.stat_id";
    let calc = project(&["calc"], path);
    assert_eq!(calc[path], "unmapped");
    let issue = &calc["coverage_gate"]["unsupported"][0];
    assert_eq!(issue["instance_id"], "probe");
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
fn stdio_recovers_before_running_the_embedded_session() -> std::io::Result<()> {
    let mut input = b"\n{\"op\":\"open_session\",\"build\":{\"class_name\":\"\xff\"}}\n".to_vec();
    for n in [1 << 20, (1 << 20) + 1] {
        input.resize(input.len() + n, b'x');
        input.push(b'\n');
    }
    input.extend(run(&["--skill", "session"]).stdout);
    let out = pipe(&["serve", "--stdio"], &input)?;
    assert!(out.status.success());
    let text = str::from_utf8(&out.stdout).unwrap();
    let replies: Vec<_> = text.lines().map(|line| parse(line.as_bytes())).collect();
    assert_eq!(replies.len(), 7);
    for r in &replies[..3] {
        assert!(r["ok"] == false && r["error"].is_string());
    }
    assert!(replies[3..].iter().all(|r| r["ok"] == true));
    assert_eq!(replies[3]["result"]["session_id"], 1);
    assert_eq!(replies[5]["result"]["metrics"]["max_mana"], 300.0);
    Ok(())
}
