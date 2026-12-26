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
    pub format: OutputFormat,
    pub fields: Vec<&'a str>,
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

// A bad option can precede the output flags, so this must also work before parsing.
pub(super) fn json_errors(args: &[String]) -> bool {
    args.iter()
        .any(|a| matches!(a.as_str(), "--json" | "--compact" | "--fields"))
        || args
            .array_windows()
            .any(|[flag, v]| flag == "--format" && matches!(v.as_str(), "json" | "compact"))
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
        if cmd.is_empty() && matches!(arg, "help" | "--help" | "-h" | "--skill") {
            opts.command = "--skill";
            continue;
        }
        if !is_option(arg) {
            match cmd {
                "" => opts.command = arg,
                "plan" | "--skill" | "decode-code" | "import-code" if opts.operand.is_none() => {
                    opts.operand = Some(arg)
                }
                _ => return Err(bad_request(format!("unexpected argument `{arg}`"))),
            }
            continue;
        }
        let flag = match arg {
            "-b" => "--build",
            "-h" => "--help",
            _ => arg,
        };
        if flag != "--locale-pack" && !seen.insert(flag) {
            return Err(bad_request(format!("duplicate option `{flag}`")));
        }
        let mut value = || {
            args.next()
                .filter(|v| !is_option(v) && !v.is_empty())
                .ok_or_else(|| bad_request(format!("missing value for {flag}")))
        };
        match flag {
            "--help" => {}
            "--offline" => opts.offline = true,
            "--build" => opts.build = Some(value()?),
            "--pack" => opts.pack = Some(value()?.into()),
            "--lang" => opts.lang = Some(parse_id(flag, value()?)?),
            "--text" if cmd == "decode-item" => opts.text = Some(value()?),
            "--format" | "--json" | "--compact" | "--csv" | "--text" => {
                let name = if flag == "--format" {
                    value()?
                } else {
                    &flag[2..]
                };
                opts.format = opts.format.merge(parse_id("--format", name)?)?;
            }
            "--fields" => {
                opts.format = opts.format.merge(OutputFormat::Json)?;
                opts.fields = value()?.split(',').map(str::trim).collect();
                if opts.fields.iter().any(|p| p.split('.').any(str::is_empty)) {
                    return Err(bad_request("empty --fields path segment"));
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
            "--locale-pack" if matches!(cmd, "decode-item" | "import-code") => {
                opts.locale_packs.push(value()?.into())
            }
            "--stdio" if cmd == "serve" => {}
            _ => return Err(bad_request(format!("unknown option `{arg}`"))),
        }
    }

    let cmd = opts.command;
    let evaluates = matches!(cmd, "calc" | "what-if" | "verify" | "ablate" | "plan");
    if opts.build.is_some() && !evaluates {
        return Err(bad_request("unexpected --build"));
    }
    if opts.pack.is_some()
        && !evaluates
        && !matches!(cmd, "doctor" | "decode-item" | "import-code" | "serve")
    {
        return Err(bad_request("unexpected --pack"));
    }
    if opts.lang.is_some() && cmd != "decode-item" {
        return Err(bad_request("unexpected --lang"));
    }
    if seen.contains("--help") && cmd != "--skill" {
        opts.command = "--skill";
        opts.operand = Some(cmd);
    } else if cmd == "serve" {
        if !seen.contains("--stdio") {
            return Err(bad_request("usage: pobr serve --stdio"));
        }
        if !opts.fields.is_empty() || opts.max_output_bytes.is_some() {
            return Err(bad_request(
                "--fields and --max-output-bytes require a one-shot command",
            ));
        }
    }
    match opts.format {
        OutputFormat::Csv if !matches!(opts.command, "calc" | "what-if" | "ablate" | "plan") => {
            Err(bad_request("CSV requires calc, what-if, ablate or plan"))
        }
        OutputFormat::Text
            if !matches!(
                opts.command,
                "" | "--skill" | "calc" | "doctor" | "verify" | "decode-code"
            ) =>
        {
            Err(bad_request("text output is unavailable for this command"))
        }
        _ => Ok(opts),
    }
}
