//! Conservative, reproducible Web config-option relevance classifier.
//!
//! Single authoritative implementation shared by `pobr-pack build`,
//! `pobr-pack config-relevance`, and the thin Python wrapper in
//! `devtools/config_relevance.py`.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use clap::ValueEnum;
use regex::Regex;
use serde::Serialize;
use serde_json::Value;

use crate::facts::trust::{read_regular, strict_json};
use crate::ordinary_facts::pretty_bytes;

const RULE: &str = "Exclude a control if none of its required if_skill names/ids exist in \
base/granted_effects.json or the game's skill-gem item names; otherwise exclude only when its mechanic \
identifiers lack complete word evidence in base stats/skills/mods/passives or \
inherited overlay item/stat-description text (even across separate records). Keep controls \
without a searchable mechanic. Legacy \
stats and exporter-derived overlay text are retained evidence, not proof of a playable PoE2 mechanic.";

const GRAMMAR: &[&str] = &[
    "condition",
    "multiplier",
    "config",
    "enemy",
    "enemies",
    "player",
    "self",
    "have",
    "has",
    "been",
    "is",
    "are",
    "was",
    "were",
    "by",
    "on",
    "in",
    "of",
    "to",
    "with",
    "for",
    "from",
    "if",
    "and",
    "or",
    "the",
    "a",
    "an",
    "you",
    "your",
    "can",
    "use",
    "using",
    "used",
    "recently",
    "count",
    "stack",
    "stacks",
    "active",
    "override",
    "val",
    "min",
    "max",
    "minimum",
    "maximum",
    "total",
    "number",
    "checks",
    "inflict",
    "apply",
    "applying",
    "applied",
    "affecting",
    "affected",
    "last",
    "past",
    "seconds",
    "second",
    "sec",
    "be",
    "always",
    "final",
    "low",
    "high",
    "two",
    "eight",
    "ten",
    "avg",
    "full",
    "s",
    "no",
    "uses",
    "average",
    "overlap",
    "paused",
];

const EVIDENCE_FILES: [&str; 7] = [
    "base/stats.json",
    "base/granted_effects.json",
    "base/mods.json",
    "base/base_items.json",
    "base/passive_tree.json",
    "overlay/uniques.json",
    "overlay/stat_descriptions.json",
];

const VISIBILITY_FAMILIES: [&str; 5] = [
    "if_flag",
    "if_cond",
    "if_enemy_cond",
    "if_mult",
    "if_enemy_mult",
];

/// Quest reward variables retired in 1.0 and excluded from UI and calculation.
/// Must stay aligned with `pobr_gamedata::domains::config_options::RETIRED_1_0_QUEST_VARS`.
const RETIRED_1_0_QUEST_VARS: &[&str] = &["questInterlude 2QimahSeven Pillars"];

/// Owned config-option catalogs retired in 1.0.
/// Must stay aligned with `crates/pobr-gamedata/src/domains/config_options.rs`.
const RETIRED_1_0_OWNED_FILES: &[&str] = &["volatility_config_options.json"];

/// Patch-1.0-only config options file next to `*_config_options.json`.
const POE_1_0_PATCH_FILE: &str = "poe_1_0.json";

/// Lightweight snapshot metadata files checked before falling back to `stat_descriptions.json`.
const VERSION_META_FILES: [&str; 5] = [
    "base/monster_resistances.json",
    "base/monster_scaling.json",
    "overlay/gem_effects.json",
    "overlay/gem_quality_stats.json",
    "overlay/trade_crafting_sources.json",
];

const MAX_STDIN_OPTIONS_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
pub enum ConfigRelevanceMode {
    /// Emit `web/src/lib/configGameRelevance.json` (`{"rule": ..., "excluded": {...}}`).
    Manifest,
    /// Emit `{var: classification}` for every evaluated option.
    All,
    /// Emit the effective sorted catalog option array (`[...]`) without evidence indexing.
    Catalog,
}

pub struct ConfigRelevanceArgs {
    pub data_dir: PathBuf,
    pub owned_config_options: Option<PathBuf>,
    pub mode: ConfigRelevanceMode,
    pub options_stdin: bool,
}

#[derive(Clone, Serialize)]
struct EvidenceRecord {
    file: String,
    text: String,
}

#[derive(Serialize)]
struct Classification {
    #[serde(rename = "class")]
    class_name: &'static str,
    reason: &'static str,
    queries: Vec<String>,
    sources: Vec<EvidenceRecord>,
}

#[derive(Serialize)]
struct WebManifest {
    rule: &'static str,
    excluded: BTreeMap<String, Classification>,
}

struct Tokenizer {
    camel: Regex,
    alpha: Regex,
    grammar: HashSet<&'static str>,
}

impl Tokenizer {
    fn new() -> Self {
        Self {
            camel: Regex::new(r"([a-z])([A-Z])").expect("valid regex"),
            alpha: Regex::new(r"[a-z]+").expect("valid regex"),
            grammar: GRAMMAR.iter().copied().collect(),
        }
    }

    fn words(&self, value: &str) -> BTreeSet<String> {
        let split = self.camel.replace_all(value, "$1 $2");
        let lower = split.to_lowercase();
        let mut out = BTreeSet::new();
        for m in self.alpha.find_iter(&lower) {
            let word = m.as_str();
            if !self.grammar.contains(word) {
                out.insert(stem(word));
            }
        }
        out
    }
}

/// Sequential suffix normalization matching the original classifier:
/// early-returns on `ies`, then sequentially strips `s`, `ed`, `ing`, `e`.
fn stem(word: &str) -> String {
    if let Some(prefix) = word.strip_suffix("ies") {
        return format!("{prefix}y");
    }
    let mut w = word;
    if w.ends_with('s') && !w.ends_with("ss") && !w.ends_with("us") {
        w = &w[..w.len() - 1];
    }
    if let Some(prefix) = w.strip_suffix("ed") {
        w = prefix;
    }
    if let Some(prefix) = w.strip_suffix("ing") {
        w = prefix;
    }
    if let Some(prefix) = w.strip_suffix('e') {
        w = prefix;
    }
    w.to_owned()
}

/// Matches `pobr_gamedata::GameData::uses_1_0_enemy_rules`: true for 1.0+ patch families (`major >= 1`).
fn is_poe_1_0_version(version: &str) -> bool {
    let valid_digits = |part: &str| !part.is_empty() && part.bytes().all(|c| c.is_ascii_digit());
    let no_leading_zero = |part: &str| part.len() == 1 || !part.starts_with('0');
    let mut parts = version.split('.').peekable();
    let (Some(major_str), Some(minor_str)) = (parts.next(), parts.next()) else {
        return false;
    };
    if !valid_digits(major_str)
        || !no_leading_zero(major_str)
        || !valid_digits(minor_str)
        || !no_leading_zero(minor_str)
    {
        return false;
    }
    let Ok(major) = major_str.parse::<u32>() else {
        return false;
    };
    if major < 1 {
        return false;
    }
    while let Some(part) = parts.next() {
        let digits = if parts.peek().is_none() {
            part.strip_suffix(|c: char| c.is_ascii_lowercase())
                .unwrap_or(part)
        } else {
            part
        };
        if !valid_digits(digits) {
            return false;
        }
    }
    true
}

fn extract_meta_version(doc: &Value) -> Option<&str> {
    let meta = doc.get("_meta")?.as_object()?;
    meta.get("poe_version")
        .and_then(Value::as_str)
        .or_else(|| meta.get("game_patch").and_then(Value::as_str))
        .or_else(|| {
            meta.get("source_identity")
                .and_then(|s| s.get("game_patch"))
                .and_then(Value::as_str)
        })
        .or_else(|| {
            meta.get("declared_target")
                .and_then(|t| t.get("game_patch"))
                .and_then(Value::as_str)
        })
}

fn detect_poe_1_0(
    snapshot_files: &BTreeMap<String, Vec<u8>>,
    stat_descriptions_version: Option<&str>,
) -> Result<bool, String> {
    if let Some(raw) = snapshot_files.get("manifest.json") {
        let doc = strict_json(raw).map_err(|e| format!("manifest.json: {e}"))?;
        return Ok(doc
            .get("poe_version")
            .and_then(Value::as_str)
            .is_some_and(is_poe_1_0_version));
    }
    for rel in VERSION_META_FILES {
        let Some(raw) = snapshot_files.get(rel) else {
            continue;
        };
        let doc = strict_json(raw).map_err(|e| format!("{rel}: {e}"))?;
        if let Some(version) = extract_meta_version(&doc) {
            return Ok(is_poe_1_0_version(version));
        }
    }
    Ok(stat_descriptions_version.is_some_and(is_poe_1_0_version))
}

fn read_optional_regular(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match fs::symlink_metadata(path) {
        Ok(_) => read_regular(path).map(Some),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(format!("{}: {err}", path.display())),
    }
}

fn detect_poe_1_0_from_disk(data_dir: &Path) -> Result<bool, String> {
    if let Some(raw) = read_optional_regular(&data_dir.join("manifest.json"))? {
        let doc = strict_json(&raw).map_err(|e| format!("manifest.json: {e}"))?;
        return Ok(doc
            .get("poe_version")
            .and_then(Value::as_str)
            .is_some_and(is_poe_1_0_version));
    }
    for rel in VERSION_META_FILES
        .iter()
        .copied()
        .chain(std::iter::once("overlay/stat_descriptions.json"))
    {
        if let Some(raw) = read_optional_regular(&data_dir.join(rel))? {
            let doc = strict_json(&raw).map_err(|e| format!("{rel}: {e}"))?;
            if let Some(version) = extract_meta_version(&doc) {
                return Ok(is_poe_1_0_version(version));
            }
        }
    }
    Ok(false)
}

fn is_retired_1_0_corrupting_cry(option: &Value) -> bool {
    option.get("var").and_then(Value::as_str) == Some("conditionCorruptingCryStages")
        && option
            .get("effects")
            .and_then(Value::as_array)
            .is_some_and(|effects| {
                effects.len() == 1
                    && effects[0].get("name").and_then(Value::as_str)
                        == Some("Multiplier:CorruptingCryStageAfterFirst")
            })
}

fn collect_text_values(value: &Value, out: &mut BTreeSet<String>) {
    match value {
        Value::String(s) => {
            out.insert(s.clone());
        }
        Value::Array(items) => {
            for item in items {
                collect_text_values(item, out);
            }
        }
        Value::Object(map) => {
            for (k, v) in map {
                if k != "_meta" {
                    collect_text_values(v, out);
                }
            }
        }
        _ => {}
    }
}

struct GameEvidence {
    tokenizer: Tokenizer,
    skills: HashMap<String, String>,
    records: Vec<EvidenceRecord>,
    index: HashMap<String, BTreeSet<usize>>,
    stat_descriptions_version: Option<String>,
}

impl GameEvidence {
    fn build(snapshot_files: &BTreeMap<String, Vec<u8>>) -> Result<Self, String> {
        let tokenizer = Tokenizer::new();
        let mut skills: HashMap<String, String> = HashMap::new();
        let mut records: Vec<EvidenceRecord> = Vec::new();
        let mut index: HashMap<String, BTreeSet<usize>> = HashMap::new();
        let mut stat_descriptions_version: Option<String> = None;

        for relative in EVIDENCE_FILES {
            let raw = snapshot_files.get(relative).ok_or_else(|| {
                format!("config_relevance: missing required evidence file {relative}")
            })?;
            let mut data: Value =
                strict_json(raw).map_err(|e| format!("config_relevance parse {relative}: {e}"))?;
            if relative == "overlay/stat_descriptions.json" {
                stat_descriptions_version = extract_meta_version(&data).map(ToOwned::to_owned);
            }
            if relative == "base/granted_effects.json" {
                let rows = data.as_array().ok_or(
                    "config_relevance: base/granted_effects.json root must be a JSON array",
                )?;
                for row in rows {
                    if let Some(id) = row.get("id").and_then(Value::as_str) {
                        skills.insert(id.to_lowercase(), relative.into());
                    }
                    if let Some(dn) = row
                        .get("displayed_name")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                    {
                        skills.insert(dn.to_lowercase(), relative.into());
                    }
                }
            }
            if relative == "base/base_items.json" {
                let rows = data
                    .as_array()
                    .ok_or("config_relevance: base/base_items.json root must be a JSON array")?;
                let filtered: Vec<Value> = rows
                    .iter()
                    .filter(|row| {
                        row.get("item_class")
                            .and_then(Value::as_str)
                            .is_some_and(|c| c.ends_with("Skill Gem"))
                    })
                    .cloned()
                    .collect();
                for row in &filtered {
                    if let Some(name) = row
                        .get("name")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                    {
                        skills.insert(name.to_lowercase(), relative.into());
                    }
                }
                data = Value::Array(filtered);
            }

            let mut texts = BTreeSet::new();
            collect_text_values(&data, &mut texts);
            for text in texts {
                let number = records.len();
                for word in tokenizer.words(&text) {
                    index.entry(word).or_default().insert(number);
                }
                records.push(EvidenceRecord {
                    file: relative.into(),
                    text,
                });
            }
        }

        Ok(Self {
            tokenizer,
            skills,
            records,
            index,
            stat_descriptions_version,
        })
    }

    fn matches(&self, query: &str) -> Vec<EvidenceRecord> {
        let tokens = self.tokenizer.words(query);
        if tokens.is_empty() {
            return Vec::new();
        }
        let terms: Vec<Option<&BTreeSet<usize>>> =
            tokens.iter().map(|w| self.index.get(w)).collect();
        let matched: BTreeSet<usize> = if terms.iter().all(Option::is_some) {
            let mut iter = terms.iter().map(|t| t.unwrap());
            let mut inter = iter.next().unwrap().clone();
            for set in iter {
                inter.retain(|id| set.contains(id));
            }
            if inter.is_empty() {
                let mut union = BTreeSet::new();
                for set in terms.into_iter().flatten() {
                    union.extend(set.iter().copied());
                }
                union
            } else {
                inter
            }
        } else {
            BTreeSet::new()
        };
        matched
            .into_iter()
            .map(|i| self.records[i].clone())
            .collect()
    }

    fn classify(&self, option: &Value) -> Classification {
        let visibility = option.get("visibility").and_then(Value::as_object);
        let req_skills: Vec<String> = visibility
            .and_then(|vis| vis.get("if_skill"))
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(ToOwned::to_owned)
                    .collect()
            })
            .unwrap_or_default();

        if !req_skills.is_empty() {
            let present: Vec<EvidenceRecord> = req_skills
                .iter()
                .filter_map(|skill| {
                    self.skills
                        .get(&skill.to_lowercase())
                        .map(|file| EvidenceRecord {
                            file: file.clone(),
                            text: skill.clone(),
                        })
                })
                .collect();
            if present.is_empty() {
                return Classification {
                    class_name: "not_in_game",
                    reason: "required_skill_absent",
                    queries: req_skills,
                    sources: Vec::new(),
                };
            }
            return Classification {
                class_name: "relevant",
                reason: "required_skill_present",
                queries: req_skills,
                sources: present,
            };
        }

        let mut queries = Vec::new();
        if let Some(vis) = visibility {
            for (family, names_val) in vis {
                if VISIBILITY_FAMILIES.contains(&family.as_str())
                    && let Some(names) = names_val.as_array()
                {
                    for name in names.iter().filter_map(Value::as_str) {
                        if !self.tokenizer.words(name).is_empty() {
                            queries.push(name.to_owned());
                        }
                    }
                }
            }
        }

        if queries.is_empty() {
            let mut effects: Vec<&Value> = Vec::new();
            if let Some(arr) = option.get("effects").and_then(Value::as_array) {
                effects.extend(arr.iter());
            }
            if let Some(groups) = option.get("option_effects").and_then(Value::as_object) {
                for group in groups.values() {
                    if let Some(arr) = group.as_array() {
                        effects.extend(arr.iter());
                    }
                }
            }
            for effect in effects {
                if let Some(name) = effect.get("name").and_then(Value::as_str)
                    && name != "SkillData"
                    && !self.tokenizer.words(name).is_empty()
                {
                    queries.push(name.to_owned());
                }
            }
        }

        if queries.is_empty() {
            return Classification {
                class_name: "relevant",
                reason: "no_searchable_mechanic",
                queries: Vec::new(),
                sources: Vec::new(),
            };
        }

        let mut evidence = Vec::new();
        for query in &queries {
            evidence.extend(self.matches(query));
        }
        let has_evidence = !evidence.is_empty();
        evidence.truncate(12);
        Classification {
            class_name: if has_evidence {
                "relevant"
            } else {
                "not_in_game"
            },
            reason: if has_evidence {
                "game_text_match"
            } else {
                "mechanic_absent"
            },
            queries,
            sources: evidence,
        }
    }
}

fn catalog_options(
    config_options_bytes: &[u8],
    owned_dir: Option<&Path>,
    poe_1_0: bool,
) -> Result<Vec<(String, Value)>, String> {
    let catalog = strict_json(config_options_bytes)
        .map_err(|e| format!("overlay/config_options.json: {e}"))?;
    let mut options: BTreeMap<String, Value> = BTreeMap::new();
    for opt in catalog
        .get("options")
        .and_then(Value::as_array)
        .ok_or("overlay/config_options.json: missing options array")?
    {
        let var = opt
            .get("var")
            .and_then(Value::as_str)
            .ok_or("config option missing var")?
            .to_owned();
        options.insert(var, opt.clone());
    }

    if poe_1_0 {
        options.retain(|var, opt| {
            !RETIRED_1_0_QUEST_VARS.contains(&var.as_str()) && !is_retired_1_0_corrupting_cry(opt)
        });
    }

    if let Some(dir) = owned_dir {
        if poe_1_0 {
            let patch_path = dir.join(POE_1_0_PATCH_FILE);
            let raw = read_regular(&patch_path)?;
            let doc = strict_json(&raw).map_err(|e| format!("{}: {e}", patch_path.display()))?;
            let mut seen_patch = HashSet::new();
            for opt in doc
                .get("options")
                .and_then(Value::as_array)
                .ok_or_else(|| format!("{}: missing options array", patch_path.display()))?
            {
                let var = opt
                    .get("var")
                    .and_then(Value::as_str)
                    .ok_or_else(|| format!("{}: option missing var", patch_path.display()))?
                    .to_owned();
                if !seen_patch.insert(var.clone()) {
                    return Err(format!("{}: duplicate var {var}", patch_path.display()));
                }
                options.entry(var).or_insert_with(|| opt.clone());
            }
        }

        let entries = fs::read_dir(dir)
            .map_err(|e| format!("read {}: {e}", dir.display()))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("read {}: {e}", dir.display()))?;
        let mut files: Vec<PathBuf> = entries
            .into_iter()
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.ends_with("_config_options.json"))
            })
            .collect();
        files.sort();
        let mut owners: HashMap<String, String> = HashMap::new();
        for path in files {
            let file_name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_owned();
            if poe_1_0 && RETIRED_1_0_OWNED_FILES.contains(&file_name.as_str()) {
                continue;
            }
            let raw = read_regular(&path)?;
            let doc = strict_json(&raw).map_err(|e| format!("{}: {e}", path.display()))?;
            for opt in doc
                .get("options")
                .and_then(Value::as_array)
                .ok_or_else(|| format!("{}: missing options array", path.display()))?
            {
                let var = opt
                    .get("var")
                    .and_then(Value::as_str)
                    .ok_or_else(|| format!("{}: option missing var", path.display()))?
                    .to_owned();
                if let Some(prev) = owners.insert(var.clone(), file_name.clone()) {
                    return Err(format!("{var} is owned by both {prev} and {file_name}"));
                }
                options.insert(var, opt.clone());
            }
        }
    }

    Ok(options.into_iter().collect())
}

fn parse_options_array(bytes: &[u8], source: &str) -> Result<Vec<(String, Value)>, String> {
    let doc = strict_json(bytes).map_err(|e| format!("{source}: {e}"))?;
    let rows = doc
        .as_array()
        .ok_or_else(|| format!("{source}: expected JSON array of config options"))?;
    let mut options: BTreeMap<String, Value> = BTreeMap::new();
    for opt in rows {
        let var = opt
            .get("var")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("{source}: config option missing var"))?
            .to_owned();
        options.insert(var, opt.clone());
    }
    Ok(options.into_iter().collect())
}

fn read_stdin_options() -> Result<Vec<(String, Value)>, String> {
    let mut bytes = Vec::new();
    io::stdin()
        .take(MAX_STDIN_OPTIONS_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("read stdin options: {e}"))?;
    if bytes.len() as u64 > MAX_STDIN_OPTIONS_BYTES {
        return Err("stdin options exceed size cap".into());
    }
    parse_options_array(&bytes, "stdin")
}

fn load_evidence_snapshot(data_dir: &Path) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let mut snapshot_files = BTreeMap::new();
    for relative in EVIDENCE_FILES {
        let raw = read_regular(&data_dir.join(relative))?;
        snapshot_files.insert(relative.to_owned(), raw);
    }
    if let Some(manifest) = read_optional_regular(&data_dir.join("manifest.json"))? {
        snapshot_files.insert("manifest.json".to_owned(), manifest);
    }
    Ok(snapshot_files)
}

/// Generate `web/src/lib/configGameRelevance.json` bytes from in-memory snapshot files.
pub(crate) fn generate(
    snapshot_files: &BTreeMap<String, Vec<u8>>,
    owned_config_options_dir: Option<&Path>,
) -> Result<Vec<u8>, String> {
    let config_bytes = snapshot_files
        .get("overlay/config_options.json")
        .ok_or("missing overlay/config_options.json in snapshot")?;
    let evidence = GameEvidence::build(snapshot_files)?;
    let poe_1_0 = detect_poe_1_0(
        snapshot_files,
        evidence.stat_descriptions_version.as_deref(),
    )?;
    let options = catalog_options(config_bytes, owned_config_options_dir, poe_1_0)?;

    let mut excluded = BTreeMap::new();
    for (var, opt) in options {
        let cls = evidence.classify(&opt);
        if cls.class_name == "not_in_game" {
            excluded.insert(var, cls);
        }
    }
    let manifest = WebManifest {
        rule: RULE,
        excluded,
    };
    pretty_bytes(&manifest)
}

/// Execute standalone `pobr-pack config-relevance` against an on-disk compiled snapshot directory.
pub(crate) fn run(args: &ConfigRelevanceArgs) -> Result<Vec<u8>, String> {
    if args.mode == ConfigRelevanceMode::Catalog {
        if args.options_stdin {
            return Err("--options-stdin is not supported with --mode catalog".into());
        }
        let config_bytes = read_regular(&args.data_dir.join("overlay/config_options.json"))?;
        let poe_1_0 = detect_poe_1_0_from_disk(&args.data_dir)?;
        let options =
            catalog_options(&config_bytes, args.owned_config_options.as_deref(), poe_1_0)?;
        let values: Vec<Value> = options.into_iter().map(|(_, v)| v).collect();
        return pretty_bytes(&values);
    }

    let snapshot_files = load_evidence_snapshot(&args.data_dir)?;
    let evidence = GameEvidence::build(&snapshot_files)?;
    let options = if args.options_stdin {
        read_stdin_options()?
    } else {
        let config_bytes = read_regular(&args.data_dir.join("overlay/config_options.json"))?;
        let poe_1_0 = detect_poe_1_0(
            &snapshot_files,
            evidence.stat_descriptions_version.as_deref(),
        )?;
        catalog_options(&config_bytes, args.owned_config_options.as_deref(), poe_1_0)?
    };

    match args.mode {
        ConfigRelevanceMode::Manifest => {
            let mut excluded = BTreeMap::new();
            for (var, opt) in options {
                let cls = evidence.classify(&opt);
                if cls.class_name == "not_in_game" {
                    excluded.insert(var, cls);
                }
            }
            pretty_bytes(&WebManifest {
                rule: RULE,
                excluded,
            })
        }
        ConfigRelevanceMode::All => {
            let mut all = BTreeMap::new();
            for (var, opt) in options {
                all.insert(var, evidence.classify(&opt));
            }
            pretty_bytes(&all)
        }
        ConfigRelevanceMode::Catalog => unreachable!("handled above"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(label: &str) -> Self {
            let id = COUNTER.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!(
                "pobr-pack-config-rel-{label}-{}-{id}",
                std::process::id()
            ));
            fs::create_dir_all(&dir).expect("create temp dir");
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn minimal_snapshot(version: Option<&str>) -> BTreeMap<String, Vec<u8>> {
        let mut files = BTreeMap::new();
        files.insert(
            "overlay/config_options.json".into(),
            serde_json::to_vec(&json!({
                "options": [
                    {
                        "var": "questInterlude 2QimahSeven Pillars",
                        "visibility": {"if_skill": ["RemovedQuestSkill"]},
                        "effects": []
                    },
                    {
                        "var": "conditionCorruptingCryStages",
                        "visibility": {"if_skill": ["AbsentCrySkill"]},
                        "effects": [{
                            "target": "player",
                            "name": "Multiplier:CorruptingCryStageAfterFirst",
                            "mod_type": "BASE",
                            "value": {"kind": "input"}
                        }]
                    },
                    {
                        "var": "absentSkillOpt",
                        "visibility": {"if_skill": ["Storm Brand"]},
                        "effects": [{"name": "Damage"}]
                    },
                    {
                        "var": "presentSkillOpt",
                        "visibility": {"if_skill": ["Arc"]},
                        "effects": [{"name": "Damage"}]
                    }
                ]
            }))
            .unwrap(),
        );
        files.insert(
            "base/stats.json".into(),
            serde_json::to_vec(&json!([{"id": "shock_effect_+%"}])).unwrap(),
        );
        files.insert(
            "base/granted_effects.json".into(),
            serde_json::to_vec(&json!([{"id": "ArcPlayer", "displayed_name": "Arc"}])).unwrap(),
        );
        files.insert("base/mods.json".into(), b"[]".to_vec());
        files.insert(
            "base/base_items.json".into(),
            serde_json::to_vec(&json!([
                {"name": "Fresh Clip I", "item_class": "Support Skill Gem"}
            ]))
            .unwrap(),
        );
        files.insert("base/passive_tree.json".into(), b"[]".to_vec());
        files.insert("overlay/uniques.json".into(), b"{}".to_vec());
        let stat_desc = match version {
            Some(ver) => json!({"_meta": {"source_identity": {"game_patch": ver}}, "entries": []}),
            None => json!({"entries": []}),
        };
        files.insert(
            "overlay/stat_descriptions.json".into(),
            serde_json::to_vec(&stat_desc).unwrap(),
        );
        files
    }

    #[test]
    fn stem_matches_sequential_rules() {
        assert_eq!(stem("curses"), "curs");
        assert_eq!(stem("enemies"), "enemy");
        assert_eq!(stem("burning"), "burn");
        assert_eq!(stem("ignited"), "ignit");
        assert_eq!(stem("boss"), "boss");
        assert_eq!(stem("focus"), "focus");
    }

    #[test]
    fn retired_quest_vars_constant_matches_gamedata() {
        assert_eq!(
            RETIRED_1_0_QUEST_VARS,
            pobr_gamedata::domains::config_options::RETIRED_1_0_QUEST_VARS
        );
    }

    #[test]
    fn catalog_options_matches_gamedata_effective_rows_for_1_0_and_legacy() {
        let repo_root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap();
        let catalog_bytes =
            fs::read(repo_root.join("rules/engine/overlay/config_options.json")).unwrap();
        let owned_dir = repo_root.join("crates/pobr-gamedata/src/domains/config_options");

        for (patch, poe_1_0) in [("1.0.0.4.3", true), ("0.5.5.10", false)] {
            let game = pobr_gamedata::GameData::from_memory(BTreeMap::from([
                (
                    "manifest.json".to_owned(),
                    serde_json::to_vec(&json!({
                        "schema_version": 2,
                        "poe_version": patch,
                        "languages": [],
                        "domains": {"base": [], "overlay": ["config_options.json"]},
                    }))
                    .unwrap(),
                ),
                (
                    "overlay/config_options.json".to_owned(),
                    catalog_bytes.clone(),
                ),
            ]));
            let gamedata_vars: BTreeSet<String> = game
                .effective_config_rows()
                .unwrap()
                .into_iter()
                .map(|row| row["var"].as_str().unwrap().to_owned())
                .collect();
            let pack_vars: BTreeSet<String> =
                catalog_options(&catalog_bytes, Some(&owned_dir), poe_1_0)
                    .unwrap()
                    .into_iter()
                    .map(|(var, _)| var)
                    .collect();
            assert_eq!(
                pack_vars, gamedata_vars,
                "config_relevance catalog drifted from pobr-gamedata for patch {patch}"
            );
            assert_eq!(pack_vars.contains("multiplierAftershockOverlap"), poe_1_0);
            assert_eq!(pack_vars.contains("volatilityExplosionQuantity"), !poe_1_0);
            assert_eq!(
                pack_vars.contains("questInterlude 2QimahSeven Pillars"),
                !poe_1_0
            );
            assert_eq!(pack_vars.contains("conditionCorruptingCryStages"), !poe_1_0);
        }
    }

    #[test]
    fn generate_includes_poe_1_0_and_excludes_retired_options_on_1_0_snapshot() {
        let tmp = TempDir::new("poe10");
        let owned = tmp.0.join("owned");
        fs::create_dir(&owned).unwrap();
        fs::write(
            owned.join("poe_1_0.json"),
            serde_json::to_vec(&json!({
                "options": [{
                    "var": "poe10AbsentSkill",
                    "visibility": {"if_skill": ["NonexistentOneZeroSkill"]},
                    "effects": []
                }]
            }))
            .unwrap(),
        )
        .unwrap();
        fs::write(
            owned.join("volatility_config_options.json"),
            serde_json::to_vec(&json!({
                "options": [{
                    "var": "volatilityExplosionQuantity",
                    "visibility": {"if_skill": ["RetiredVolatilitySkill"]},
                    "effects": []
                }]
            }))
            .unwrap(),
        )
        .unwrap();

        let one_zero_bytes = generate(&minimal_snapshot(Some("1.0.0.4.3")), Some(&owned)).unwrap();
        let one_zero: Value = serde_json::from_slice(&one_zero_bytes).unwrap();
        let excluded_1_0 = one_zero["excluded"].as_object().unwrap();
        assert!(excluded_1_0.contains_key("poe10AbsentSkill"));
        assert!(excluded_1_0.contains_key("absentSkillOpt"));
        assert!(!excluded_1_0.contains_key("volatilityExplosionQuantity"));
        assert!(!excluded_1_0.contains_key("questInterlude 2QimahSeven Pillars"));
        assert!(!excluded_1_0.contains_key("conditionCorruptingCryStages"));

        let legacy_bytes = generate(&minimal_snapshot(Some("0.5.5.10")), Some(&owned)).unwrap();
        let legacy: Value = serde_json::from_slice(&legacy_bytes).unwrap();
        let excluded_legacy = legacy["excluded"].as_object().unwrap();
        assert!(!excluded_legacy.contains_key("poe10AbsentSkill"));
        assert!(excluded_legacy.contains_key("volatilityExplosionQuantity"));
        assert!(excluded_legacy.contains_key("questInterlude 2QimahSeven Pillars"));
        assert!(excluded_legacy.contains_key("conditionCorruptingCryStages"));
    }

    #[test]
    fn missing_poe_1_0_file_fails_closed_on_1_0_snapshot() {
        let tmp = TempDir::new("missing-poe10");
        let owned = tmp.0.join("owned");
        fs::create_dir(&owned).unwrap();
        let err = generate(&minimal_snapshot(Some("1.0.0.4.3")), Some(&owned)).unwrap_err();
        assert!(err.contains("poe_1_0.json"), "unexpected error: {err}");
    }

    #[test]
    fn missing_evidence_file_fails_closed() {
        for missing in EVIDENCE_FILES {
            let mut snapshot = minimal_snapshot(Some("1.0.0.4.3"));
            snapshot.remove(missing);
            let err = generate(&snapshot, None).unwrap_err();
            assert!(
                err.contains(missing),
                "expected missing {missing} in error, got: {err}"
            );
        }
    }

    #[test]
    fn non_array_granted_effects_and_base_items_fail_closed() {
        for (file, expected) in [
            (
                "base/granted_effects.json",
                "base/granted_effects.json root must be a JSON array",
            ),
            (
                "base/base_items.json",
                "base/base_items.json root must be a JSON array",
            ),
        ] {
            let mut snapshot = minimal_snapshot(Some("1.0.0.4.3"));
            snapshot.insert(file.into(), b"{}".to_vec());
            let err = generate(&snapshot, None).unwrap_err();
            assert!(
                err.contains(expected),
                "expected {expected:?} in error, got: {err}"
            );
        }
    }

    #[test]
    fn duplicate_json_key_in_evidence_or_catalog_fails_closed() {
        let mut snapshot = minimal_snapshot(None);
        snapshot.insert(
            "overlay/uniques.json".into(),
            br#"{"a": "one", "a": "two"}"#.to_vec(),
        );
        let err = generate(&snapshot, None).unwrap_err();
        assert!(
            err.contains("duplicate JSON key"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn owned_dir_errors_and_duplicate_vars_fail_closed() {
        let tmp = TempDir::new("owned-errors");
        let missing_dir = tmp.0.join("does-not-exist");
        let snapshot = minimal_snapshot(None);
        let err = generate(&snapshot, Some(&missing_dir)).unwrap_err();
        assert!(err.contains("read "), "unexpected error: {err}");

        let not_a_dir = tmp.0.join("plain-file");
        fs::write(&not_a_dir, b"{}").unwrap();
        let err = generate(&snapshot, Some(&not_a_dir)).unwrap_err();
        assert!(err.contains("read "), "unexpected error: {err}");

        let dup_owned = tmp.0.join("dup-owned");
        fs::create_dir(&dup_owned).unwrap();
        for name in ["a_config_options.json", "b_config_options.json"] {
            fs::write(
                dup_owned.join(name),
                serde_json::to_vec(&json!({"options": [{"var": "sharedVar", "effects": []}]}))
                    .unwrap(),
            )
            .unwrap();
        }
        let err = generate(&snapshot, Some(&dup_owned)).unwrap_err();
        assert!(
            err.contains(
                "sharedVar is owned by both a_config_options.json and b_config_options.json"
            ),
            "unexpected error: {err}"
        );

        let dup_patch = tmp.0.join("dup-patch");
        fs::create_dir(&dup_patch).unwrap();
        fs::write(
            dup_patch.join("poe_1_0.json"),
            serde_json::to_vec(&json!({
                "options": [
                    {"var": "dupOneZero", "effects": []},
                    {"var": "dupOneZero", "effects": []}
                ]
            }))
            .unwrap(),
        )
        .unwrap();
        let err = generate(&minimal_snapshot(Some("1.0.0.4.3")), Some(&dup_patch)).unwrap_err();
        assert!(
            err.contains("duplicate var dupOneZero"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn poe_1_0_version_detection_matches_gamedata_rules() {
        for version in ["1.0", "1.0.0", "1.0.0.4.3", "1.0.0.1b", "2.1.0"] {
            assert!(is_poe_1_0_version(version), "expected 1.0+ for {version}");
        }
        for version in ["", "0.5.5.10", "0.9.9", "01.0.0", "1.01.0", "1", "unknown"] {
            assert!(
                !is_poe_1_0_version(version),
                "expected legacy for {version}"
            );
        }
    }

    #[test]
    fn run_modes_on_disk_match_generate() {
        let tmp = TempDir::new("disk-modes");
        let data_dir = tmp.0.join("data");
        for (rel, bytes) in minimal_snapshot(Some("1.0.0.4.3")) {
            let path = data_dir.join(&rel);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, bytes).unwrap();
        }
        fs::write(
            data_dir.join("manifest.json"),
            serde_json::to_vec(&json!({"poe_version": "1.0.0.4.3"})).unwrap(),
        )
        .unwrap();
        let owned = tmp.0.join("owned");
        fs::create_dir(&owned).unwrap();
        fs::write(
            owned.join("poe_1_0.json"),
            serde_json::to_vec(&json!({
                "options": [{
                    "var": "poe10FreshClip",
                    "visibility": {"if_skill": ["Fresh Clip I"]},
                    "effects": []
                }]
            }))
            .unwrap(),
        )
        .unwrap();

        let manifest_bytes = run(&ConfigRelevanceArgs {
            data_dir: data_dir.clone(),
            owned_config_options: Some(owned.clone()),
            mode: ConfigRelevanceMode::Manifest,
            options_stdin: false,
        })
        .unwrap();
        let mut in_memory = minimal_snapshot(Some("1.0.0.4.3"));
        in_memory.insert(
            "manifest.json".into(),
            fs::read(data_dir.join("manifest.json")).unwrap(),
        );
        assert_eq!(manifest_bytes, generate(&in_memory, Some(&owned)).unwrap());

        let all_bytes = run(&ConfigRelevanceArgs {
            data_dir: data_dir.clone(),
            owned_config_options: Some(owned.clone()),
            mode: ConfigRelevanceMode::All,
            options_stdin: false,
        })
        .unwrap();
        let all: Value = serde_json::from_slice(&all_bytes).unwrap();
        assert_eq!(all["poe10FreshClip"]["class"], "relevant");
        assert_eq!(all["absentSkillOpt"]["class"], "not_in_game");
        assert!(all.get("questInterlude 2QimahSeven Pillars").is_none());

        let catalog_bytes = run(&ConfigRelevanceArgs {
            data_dir,
            owned_config_options: Some(owned),
            mode: ConfigRelevanceMode::Catalog,
            options_stdin: false,
        })
        .unwrap();
        let catalog: Vec<Value> = serde_json::from_slice(&catalog_bytes).unwrap();
        let vars: Vec<&str> = catalog
            .iter()
            .map(|row| row["var"].as_str().unwrap())
            .collect();
        assert_eq!(
            vars,
            vec!["absentSkillOpt", "poe10FreshClip", "presentSkillOpt"]
        );
    }
}
