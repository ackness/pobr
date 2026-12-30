//! Parse the entire invocation before opening a file, reading stdin or running a command.

use std::collections::BTreeSet;
use std::num::NonZeroUsize;
use std::path::PathBuf;

use pobr_core::{LocaleCode, MetricId, SlotKind};
use pobr_planner::ExpectDirection;
use serde::de::{DeserializeOwned, IntoDeserializer, value::Error};

use crate::{CliErr, bad_request, format::OutputFormat};

#[derive(Default)]
pub(super) struct Options<'a> {
    pub command: &'a str,
    pub operand: Option<&'a str>,
    pub operand2: Option<&'a str>,
    pub format: OutputFormat,
    pub fields: Vec<&'a str>,
    pub max_output_bytes: Option<usize>,
    pub offline: bool,
    pub build: Option<&'a str>,
    pub other: Option<&'a str>,
    pub pack: Option<PathBuf>,
    pub lang: Option<LocaleCode>,
    pub metrics: Option<Vec<MetricId>>,
    metric: Option<MetricId>,
    pub patch: Option<&'a str>,
    pub expect: Option<ExpectDirection>,
    pub fail_on_mismatch: bool,
    pub candidates: Option<&'a str>,
    pub request: Option<&'a str>,
    pub slot: Option<SlotKind>,
    pub top: Option<usize>,
    pub budget: Option<usize>,
    pub reallocate: bool,
    pub include_small: bool,
    pub document: bool,
    pub deep: bool,
    pub query: Option<&'a str>,
    pub tags: Vec<&'a str>,
    pub set_index: Option<u8>,
    pub levels: Vec<u16>,
    pub text: Option<&'a str>,
    pub locale_packs: Vec<PathBuf>,
}

impl Options<'_> {
    pub fn metric(&self) -> MetricId {
        self.metric.unwrap_or(MetricId::CombinedDps)
    }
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
    T::deserialize(value.into_deserializer())
        .map_err(|_: Error| bad_request(format!("invalid {flag} value")))
}

fn positive_number(flag: &str, value: &str) -> Result<usize, CliErr> {
    value
        .parse::<NonZeroUsize>()
        .map(NonZeroUsize::get)
        .map_err(|_| bad_request(format!("{flag} requires a positive integer")))
}

fn is_option(arg: &str) -> bool {
    // A clipboard line may start with a negative modifier, and "-" means stdin.
    matches!(arg.as_bytes(), [b'-', next, ..] if !next.is_ascii_digit())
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
                "plan" | "--skill" | "decode-code" | "import-code" | "import-planner"
                | "export-code" | "export-planner" | "catalog"
                    if opts.operand.is_none() =>
                {
                    opts.operand = Some(arg)
                }
                "plan" if opts.operand == Some("tree") && opts.operand2.is_none() => {
                    opts.operand2 = Some(arg)
                }
                "catalog" if opts.operand == Some("skill") && opts.operand2.is_none() => {
                    opts.operand2 = Some(arg)
                }
                _ => return Err(bad_request("unexpected argument")),
            }
            continue;
        }
        let flag = match arg {
            "-b" => "--build",
            "-h" => "--help",
            "-q" => "--q",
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
        match (flag, cmd, opts.operand) {
            ("--help", ..) | ("--stdio", "serve", _) => {}
            ("--offline", ..) => opts.offline = true,
            ("--document", "import-code" | "import-planner", _) => opts.document = true,
            ("--deep", "diagnose", _) => opts.deep = true,
            ("--reallocate", "plan", Some("tree")) => opts.reallocate = true,
            ("--include-small", "plan", Some("tree")) => opts.include_small = true,
            ("--build", ..) => opts.build = Some(value()?),
            ("--other", "diff", _) => opts.other = Some(value()?),
            ("--pack", ..) => opts.pack = Some(value()?.into()),
            ("--lang", ..) => opts.lang = Some(parse_id(flag, value()?)?),
            ("--text", "decode-item", _) => opts.text = Some(value()?),
            ("--format" | "--json" | "--compact" | "--csv" | "--text", ..) => {
                let name = if flag == "--format" {
                    value()?
                } else {
                    &flag[2..]
                };
                opts.format = opts.format.merge(parse_id("--format", name)?)?;
            }
            ("--fields", ..) => {
                opts.format = opts.format.merge(OutputFormat::Json)?;
                opts.fields = value()?.split(',').map(str::trim).collect();
                if opts.fields.iter().any(|p| p.split('.').any(str::is_empty)) {
                    return Err(bad_request("empty --fields path segment"));
                }
            }
            ("--max-output-bytes", ..) => {
                opts.max_output_bytes = Some(positive_number(flag, value()?)?)
            }
            ("--metrics", "calc" | "what-if" | "diff" | "apply", _) => {
                let metrics = value()?.split(',').map(|s| parse_id(flag, s.trim()));
                opts.metrics = Some(metrics.collect::<Result<_, _>>()?);
            }
            ("--metric", "verify" | "ablate" | "plan", _) => {
                opts.metric = Some(parse_id(flag, value()?.trim())?);
            }
            ("--patch", "verify" | "what-if" | "apply", _) => opts.patch = Some(value()?),
            ("--expect", "verify", _) => opts.expect = Some(parse_id(flag, value()?)?),
            ("--fail-on-mismatch", "verify", _) => opts.fail_on_mismatch = true,
            ("--candidates", "plan", _) => opts.candidates = Some(value()?),
            ("--request", "plan", Some("tree")) => opts.request = Some(value()?),
            ("--budget", "plan", Some("tree")) => {
                opts.budget = Some(positive_number(flag, value()?)?)
            }
            ("--top", "plan" | "catalog", _) => opts.top = Some(positive_number(flag, value()?)?),
            ("--q", "catalog", _) => opts.query = Some(value()?),
            ("--tags", "catalog", _) => {
                opts.tags = value()?
                    .split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .collect();
            }
            ("--set-index", "catalog", Some("skill")) => {
                opts.set_index = Some(
                    value()?
                        .parse::<u8>()
                        .map_err(|_| bad_request("invalid --set-index value"))?,
                );
            }
            ("--levels", "catalog", Some("skill")) => {
                opts.levels = value()?
                    .split(',')
                    .map(|s| {
                        s.trim()
                            .parse::<u16>()
                            .map_err(|_| bad_request("invalid --levels value"))
                    })
                    .collect::<Result<_, _>>()?;
            }
            ("--slot", "decode-item", _)
            | ("--slot", "plan", Some("bases"))
            | ("--slot", "catalog", Some("bases")) => {
                opts.slot = Some(parse_id(flag, value()?)?);
            }
            (
                "--locale-pack",
                "decode-item" | "import-code" | "import-planner" | "export-code" | "export-planner"
                | "inspect" | "diagnose" | "catalog",
                _,
            ) => opts.locale_packs.push(value()?.into()),
            _ => {
                return Err(bad_request(format!(
                    "unknown option `{}`",
                    flag.split('=').next().unwrap()
                )));
            }
        }
    }

    let cmd = opts.command;
    let evaluates = matches!(
        cmd,
        "calc"
            | "what-if"
            | "verify"
            | "ablate"
            | "plan"
            | "inspect"
            | "diagnose"
            | "diff"
            | "apply"
    );
    if opts.build.is_some() && !evaluates {
        return Err(bad_request("unexpected --build"));
    }
    if opts.pack.is_some()
        && !evaluates
        && !matches!(
            cmd,
            "doctor"
                | "decode-item"
                | "import-code"
                | "import-planner"
                | "export-code"
                | "export-planner"
                | "catalog"
                | "serve"
        )
    {
        return Err(bad_request("unexpected --pack"));
    }
    if opts.lang.is_some() && !matches!(cmd, "decode-item" | "inspect" | "diagnose" | "catalog") {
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
    if opts.command == "plan"
        && opts.operand == Some("tree")
        && opts.operand2.is_some()
        && opts.request.is_some()
    {
        return Err(bad_request(
            "pass either a tree mode or --request, not both",
        ));
    }
    match opts.format {
        OutputFormat::Csv
            if !matches!(
                opts.command,
                "calc" | "what-if" | "ablate" | "plan" | "diff" | "catalog"
            ) =>
        {
            Err(bad_request(
                "CSV requires calc, what-if, ablate, plan, diff or catalog",
            ))
        }
        OutputFormat::Csv
            if opts.command == "plan"
                && opts.operand == Some("tree")
                && opts.request.is_none()
                && !matches!(opts.operand2, Some("power" | "refund")) =>
        {
            Err(bad_request(
                "CSV for plan tree requires power or refund mode",
            ))
        }
        OutputFormat::Text
            if !matches!(
                opts.command,
                "" | "--skill"
                    | "calc"
                    | "doctor"
                    | "verify"
                    | "decode-code"
                    | "inspect"
                    | "diagnose"
                    | "export-code"
                    | "export-planner"
            ) =>
        {
            Err(bad_request("text output is unavailable for this command"))
        }
        _ => Ok(opts),
    }
}
