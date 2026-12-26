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
    for topic in ["verify", "plan", "decode-item", "serve"] {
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
fn calc_csv_reports_coverage_per_metric() {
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
    let mut child = cli(&["serve", "--stdio"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let input = child.stdin.as_mut().unwrap();
    input.write_all(b"\n{\"op\":\"open_session\",\"build\":{\"class_name\":\"\xff\"}}\n")?;
    for n in [1 << 20, (1 << 20) + 1] {
        input.write_all(&vec![b'x'; n])?;
        input.write_all(b"\n")?;
    }
    input.write_all(&run(&["--skill", "session"]).stdout)?;
    let out = child.wait_with_output()?;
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
