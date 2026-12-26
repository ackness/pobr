use std::process::{Command, Output};

use serde_json::Value;

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_pobr"))
        .env_remove("POBR_BUILD")
        .env_remove("POBR_PACK")
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn rejects_bad_arguments_before_loading_inputs_or_running_commands() {
    for args in [
        &["calc", "--buid", "missing.json"][..],
        &["calc", "--build", "--metrics", "max_life"],
        &["calc", "--metric", "max_life"],
        &["calc", "--metrics", "max_life,"],
        &["calc", "--build", "{}", "-b", "{}"],
        &["what-if", "--patch", "@absent", "--typo"],
        &["verify", "--patch", "[]", "--fail-on-mismach"],
        &["ablate", "extra"],
        &["plan", "supports", "--candidates", "[]", "--top", "0"],
        &["plan", "passives", "--slot", "shield", "--candidates", "[]"],
        &["doctor", "--build", "{}"],
        &["decode-item", "--text", "-", "--lang", "invalid"],
        &["decode-code", "-", "extra"],
        &["serve", "--stdio", "--typo"],
        &["--skill", "calc", "--typo"],
    ] {
        let output = run(&[args, &["--compact"]].concat());
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(output.stdout.is_empty(), "{args:?}");
        let err: Value = serde_json::from_slice(&output.stderr).unwrap();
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
        let err: Value = serde_json::from_slice(&out.stderr).unwrap();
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
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(report["metrics"], serde_json::json!({"max_life":1234.0}));
        assert_eq!(report["complete"], true);
    }
}
