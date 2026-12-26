//! Parse the entire invocation before opening a file, reading stdin or running a command.

use std::collections::BTreeSet;
use std::path::PathBuf;

use pobr_core::{LocaleCode, MetricId, SlotKind};
use pobr_planner::ExpectDirection;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::{CliErr, EXIT_BAD_REQUEST, format::OutputFormat};

#[derive(Default)]
pub(super) struct Options<'a> {
    pub command: &'a str,
    pub operand: Option<&'a str>,
    pub format: Option<OutputFormat>,
    pub fields: Vec<String>,
    pub max_output_bytes: Option<usize>,
    pub offline: bool,
    pub build: Option<&'a str>,
    pub pack: Option<PathBuf>,
    pub lang: Option<LocaleCode>,
    pub metrics: Option<Vec<MetricId>>,
    pub metric: Option<MetricId>,
    pub patch: Option<&'a str>,
    pub expect: Option<ExpectDirection>,
    pub fail_on_mismatch: bool,
    pub candidates: Option<&'a str>,
    pub slot: Option<SlotKind>,
    pub top: Option<usize>,
    pub text: Option<&'a str>,
    pub locale_packs: Vec<PathBuf>,
}

pub(super) fn bad_request(message: impl Into<String>) -> CliErr {
    CliErr::new(EXIT_BAD_REQUEST, "bad_request", message)
}

fn parse_id<T: DeserializeOwned>(flag: &str, value: &str) -> Result<T, CliErr> {
    serde_json::from_value(Value::String(value.to_owned()))
        .map_err(|_| bad_request(format!("invalid {flag} value `{value}`")))
}

fn positive_number(flag: &str, value: &str) -> Result<usize, CliErr> {
    value
        .parse()
        .ok()
        .filter(|&n| n > 0)
        .ok_or_else(|| bad_request(format!("{flag} requires a positive integer")))
}

fn is_option(arg: &str) -> bool {
    // A clipboard line may start with a negative modifier, and "-" means stdin.
    arg.strip_prefix('-')
        .is_some_and(|tail| !tail.is_empty() && !tail.starts_with(|c: char| c.is_ascii_digit()))
}

pub(super) fn parse(args: &[String]) -> Result<Options<'_>, CliErr> {
    let mut opts = Options::default();
    let mut seen = BTreeSet::new();
    let mut args = args.iter().map(String::as_str);
    while let Some(arg) = args.next() {
        if arg.is_empty() {
            return Err(bad_request("empty argument"));
        }
        let cmd = opts.command;
        if cmd.is_empty() && (!is_option(arg) || matches!(arg, "--skill" | "--help" | "-h")) {
            opts.command = arg;
            continue;
        }
        if !is_option(arg) {
            if matches!(cmd, "plan" | "--skill" | "decode-code") && opts.operand.is_none() {
                opts.operand = Some(arg);
                continue;
            }
            return Err(bad_request(format!("unexpected argument `{arg}`")));
        }
        let flag = if arg == "-b" { "--build" } else { arg };
        if flag != "--locale-pack" && !seen.insert(flag) {
            return Err(bad_request(format!("duplicate option `{flag}`")));
        }
        let mut value = || {
            args.next()
                .filter(|v| !is_option(v) && !v.is_empty())
                .ok_or_else(|| bad_request(format!("missing value for {flag}")))
        };
        match flag {
            "--offline" => opts.offline = true,
            "--build" => opts.build = Some(value()?),
            "--pack" => opts.pack = Some(value()?.into()),
            "--lang" => opts.lang = Some(parse_id(flag, value()?)?),
            "--text" if cmd == "decode-item" => opts.text = Some(value()?),
            "--json" | "--compact" | "--csv" | "--text" | "--format" => {
                let name = if flag == "--format" {
                    value()?
                } else {
                    &flag[2..]
                };
                opts.format = Some(match name {
                    "auto" => OutputFormat::Auto,
                    "json" => OutputFormat::Json,
                    "compact" => OutputFormat::CompactJson,
                    "csv" => OutputFormat::Csv,
                    "text" => OutputFormat::Text,
                    _ => return Err(bad_request(format!("unknown format `{name}`"))),
                });
            }
            "--fields" => {
                opts.fields = value()?.split(',').map(|s| s.trim().to_owned()).collect();
                if opts.fields.iter().any(String::is_empty) {
                    return Err(bad_request("empty --fields entry"));
                }
            }
            "--max-output-bytes" => opts.max_output_bytes = Some(positive_number(flag, value()?)?),
            "--metrics" if matches!(cmd, "calc" | "what-if") => {
                opts.metrics = Some(
                    value()?
                        .split(',')
                        .map(|s| parse_id(flag, s.trim()))
                        .collect::<Result<_, _>>()?,
                );
            }
            "--metric" if matches!(cmd, "verify" | "ablate" | "plan") => {
                opts.metric = Some(parse_id(flag, value()?.trim())?);
            }
            "--patch" if matches!(cmd, "verify" | "what-if") => opts.patch = Some(value()?),
            "--expect" if cmd == "verify" => opts.expect = Some(parse_id(flag, value()?)?),
            "--fail-on-mismatch" if cmd == "verify" => opts.fail_on_mismatch = true,
            "--candidates" if cmd == "plan" => opts.candidates = Some(value()?),
            "--top" if cmd == "plan" => opts.top = Some(positive_number(flag, value()?)?),
            "--slot"
                if cmd == "decode-item" || (cmd == "plan" && opts.operand == Some("bases")) =>
            {
                opts.slot = Some(parse_id(flag, value()?)?);
            }
            "--locale-pack" if cmd == "decode-item" => opts.locale_packs.push(value()?.into()),
            "--stdio" if cmd == "serve" => {}
            _ => return Err(bad_request(format!("unknown option `{arg}`"))),
        }
    }

    let cmd = opts.command;
    let evaluates = matches!(cmd, "calc" | "what-if" | "verify" | "ablate" | "plan");
    if opts.build.is_some() && !evaluates {
        return Err(bad_request("unexpected --build"));
    }
    if opts.pack.is_some() && !evaluates && !matches!(cmd, "doctor" | "decode-item" | "serve") {
        return Err(bad_request("unexpected --pack"));
    }
    if opts.lang.is_some() && cmd != "decode-item" {
        return Err(bad_request("unexpected --lang"));
    }
    if cmd == "serve" && !seen.contains("--stdio") {
        return Err(bad_request("usage: pobr serve --stdio"));
    }
    Ok(opts)
}
