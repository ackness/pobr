//! Conservative, reproducible Web config-option relevance classifier.
//!
//! Direct 1:1 port of `pobr/devs/scripts/config_relevance.py`: generates
//! `web/src/lib/configGameRelevance.json` directly from the compiled snapshot
//! and PoBR-owned `*_config_options.json` files.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::Path;

use regex::Regex;
use serde::Serialize;

use crate::facts::trust::read_regular;
use crate::ordinary_facts::pretty_bytes;
use crate::pack::lossless::LosslessValue;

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
    data_version: String,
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

/// Exact port of `config_relevance.py::words::stem`:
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

fn collect_text_values(value: &serde_json::Value, out: &mut BTreeSet<String>) {
    match value {
        serde_json::Value::String(s) => {
            out.insert(s.clone());
        }
        serde_json::Value::Array(items) => {
            for item in items {
                collect_text_values(item, out);
            }
        }
        serde_json::Value::Object(map) => {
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
}

impl GameEvidence {
    fn build(snapshot_files: &BTreeMap<String, Vec<u8>>) -> Result<Self, String> {
        let tokenizer = Tokenizer::new();
        let mut skills: HashMap<String, String> = HashMap::new();
        let mut records: Vec<EvidenceRecord> = Vec::new();
        let mut index: HashMap<String, BTreeSet<usize>> = HashMap::new();

        for relative in EVIDENCE_FILES {
            let Some(raw) = snapshot_files.get(relative) else {
                continue;
            };
            let mut data: serde_json::Value = serde_json::from_slice(raw)
                .map_err(|e| format!("config_relevance parse {relative}: {e}"))?;
            if relative == "base/granted_effects.json"
                && let Some(rows) = data.as_array()
            {
                for row in rows {
                    if let Some(id) = row.get("id").and_then(serde_json::Value::as_str) {
                        skills.insert(id.to_lowercase(), relative.into());
                    }
                    if let Some(dn) = row
                        .get("displayed_name")
                        .and_then(serde_json::Value::as_str)
                        .filter(|s| !s.is_empty())
                    {
                        skills.insert(dn.to_lowercase(), relative.into());
                    }
                }
            }
            if relative == "base/base_items.json"
                && let Some(rows) = data.as_array()
            {
                let filtered: Vec<serde_json::Value> = rows
                    .iter()
                    .filter(|row| {
                        row.get("item_class")
                            .and_then(serde_json::Value::as_str)
                            .is_some_and(|c| c.ends_with("Skill Gem"))
                    })
                    .cloned()
                    .collect();
                for row in &filtered {
                    if let Some(name) = row
                        .get("name")
                        .and_then(serde_json::Value::as_str)
                        .filter(|s| !s.is_empty())
                    {
                        skills.insert(name.to_lowercase(), relative.into());
                    }
                }
                data = serde_json::Value::Array(filtered);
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

    fn classify(&self, option: &LosslessValue) -> Classification {
        let visibility = option.get("visibility").and_then(LosslessValue::as_object);
        let req_skills: Vec<String> = visibility
            .and_then(|vis| vis.iter().find(|(k, _)| k == "if_skill"))
            .and_then(|(_, v)| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(LosslessValue::as_str)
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
                    for name in names.iter().filter_map(LosslessValue::as_str) {
                        if !self.tokenizer.words(name).is_empty() {
                            queries.push(name.to_owned());
                        }
                    }
                }
            }
        }

        if queries.is_empty() {
            let mut effects: Vec<&LosslessValue> = Vec::new();
            if let Some(arr) = option.get("effects").and_then(LosslessValue::as_array) {
                effects.extend(arr.iter());
            }
            if let Some(groups) = option
                .get("option_effects")
                .and_then(LosslessValue::as_object)
            {
                for (_, group) in groups {
                    if let Some(arr) = group.as_array() {
                        effects.extend(arr.iter());
                    }
                }
            }
            for effect in effects {
                if let Some(name) = effect.get("name").and_then(LosslessValue::as_str)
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
) -> Result<Vec<(String, LosslessValue)>, String> {
    let catalog = LosslessValue::parse(config_options_bytes)
        .map_err(|e| format!("overlay/config_options.json: {e}"))?;
    let mut options: BTreeMap<String, LosslessValue> = BTreeMap::new();
    for opt in catalog
        .get("options")
        .and_then(LosslessValue::as_array)
        .ok_or("overlay/config_options.json: missing options array")?
    {
        let var = opt
            .get("var")
            .and_then(LosslessValue::as_str)
            .ok_or("config option missing var")?
            .to_owned();
        options.insert(var, opt.clone());
    }

    if let Some(dir) = owned_dir {
        let mut files: Vec<std::path::PathBuf> = fs::read_dir(dir)
            .map_err(|e| format!("read {}: {e}", dir.display()))?
            .filter_map(Result::ok)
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
            let raw = read_regular(&path)?;
            let doc = LosslessValue::parse(&raw).map_err(|e| format!("{}: {e}", path.display()))?;
            for opt in doc
                .get("options")
                .and_then(LosslessValue::as_array)
                .ok_or_else(|| format!("{}: missing options array", path.display()))?
            {
                let var = opt
                    .get("var")
                    .and_then(LosslessValue::as_str)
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

/// Generate `web/src/lib/configGameRelevance.json` bytes from in-memory snapshot files.
pub(crate) fn generate(
    version: &str,
    snapshot_files: &BTreeMap<String, Vec<u8>>,
    owned_config_options_dir: Option<&Path>,
) -> Result<Vec<u8>, String> {
    let config_bytes = snapshot_files
        .get("overlay/config_options.json")
        .ok_or("missing overlay/config_options.json in snapshot")?;
    let options = catalog_options(config_bytes, owned_config_options_dir)?;
    let evidence = GameEvidence::build(snapshot_files)?;

    let mut excluded = BTreeMap::new();
    for (var, opt) in options {
        let cls = evidence.classify(&opt);
        if cls.class_name == "not_in_game" {
            excluded.insert(var, cls);
        }
    }
    let manifest = WebManifest {
        data_version: version.to_owned(),
        rule: RULE,
        excluded,
    };
    pretty_bytes(&manifest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stem_matches_python_sequential_rules() {
        assert_eq!(stem("curses"), "curs");
        assert_eq!(stem("enemies"), "enemy");
        assert_eq!(stem("burning"), "burn");
        assert_eq!(stem("ignited"), "ignit");
        assert_eq!(stem("boss"), "boss");
        assert_eq!(stem("focus"), "focus");
    }
}
