//! Source-wide parser audit, separate from the historical build coverage ratchet.
//! A parsed sample proves text recognition, not a calculation consumer or uptime.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use pobr_data::text::strip_display_markup;
use pobr_rules::ingest::item::join_known_wrapped_modifiers;
use pobr_rules::ingest::item_text::{parse_pob_xml_item, strip_pob_annotations};
use pobr_rules::parse::apply_range::apply_range;
use pobr_rules::parse::mod_parser::{ParseStatus, parse_mod_engine_diag};
use pobr_rules::skill_env::{CorruptedJewelEffect, parse_gem_property_bonus};
use serde::{Deserialize, Serialize};
use serde_json::Value;

type Corpus = BTreeMap<String, BTreeSet<String>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Parsed,
    /// Matched by a rule registered as changing nothing a calculation
    /// reports (batch S0): complete, like a parsed line.
    NoEffect,
    RecognizedEmpty,
    Partial,
    Unsupported,
}

impl Status {
    /// Whether the line is fully handled: parsed into modifiers, or
    /// registered as changing nothing a calculation reports.
    fn handled(self) -> bool {
        matches!(self, Status::Parsed | Status::NoEffect)
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Entry {
    pub sources: BTreeSet<String>,
    pub status: Status,
    /// Payload parsed by the build radius-grant consumer, not a global modifier.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius_grant: Option<String>,
    /// Recognized syntax routed outside the modifier parser; this does not
    /// certify the granted skill or gem category has calculation support.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_channel: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vendor_status: Option<Status>,
    pub mod_names: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub special_rule_id: Option<String>,
    /// Candidates in priority order; the parser unsupported table can veto all.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub matching_special_rules: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Audit {
    pub schema: String,
    pub vendor_commit: String,
    #[serde(default)]
    pub source_metadata: BTreeMap<String, Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule_validation: Option<super::check::ValidationReport>,
    pub source_counts: BTreeMap<String, usize>,
    pub summary: BTreeMap<String, usize>,
    pub entries: BTreeMap<String, Entry>,
}

#[derive(Debug, Default, Serialize)]
pub struct Delta {
    pub regressions: BTreeMap<String, BTreeSet<String>>,
    pub new_gaps: BTreeSet<String>,
    pub resolved: BTreeSet<String>,
    pub removed: BTreeSet<String>,
}

fn read_json(path: &Path) -> Result<Value, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", path.display()))
}

fn clean_source_text(text: &str) -> String {
    // Item annotations are not glossary links. Resolve game display markup
    // before the item cleaner, which otherwise drops every bracketed word.
    let mut text = text.to_string();
    for annotation in ["[augmented]", "[crafted]", "[fractured]"] {
        text = text.replace(annotation, "");
    }
    strip_pob_annotations(&strip_display_markup(&text))
}

/// Join wrapped modifiers for audit sampling: delegates to the runtime item
/// wrapper joiner and also reassembles The Adorned's two-line jewel effect,
/// which `CorruptedJewelEffect::from_jewels` and `collect.rs` consume as a
/// dedicated wrapped pair rather than flattening inside `Item.modifier_texts`.
fn join_audit_wrapped_lines(lines: &[String]) -> Vec<String> {
    let joined: Vec<String> = join_known_wrapped_modifiers(lines)
        .map(|s| s.into_owned())
        .collect();
    let mut out = Vec::with_capacity(joined.len());
    let mut i = 0;
    while i < joined.len() {
        if i + 1 < joined.len() {
            let pair = format!("{} {}", joined[i], joined[i + 1]);
            if pobr_rules::skill_env::CorruptedJewelEffect::parse_line(&pair).is_some() {
                out.push(pair);
                i += 2;
                continue;
            }
        }
        out.push(joined[i].clone());
        i += 1;
    }
    out
}

fn add(corpus: &mut Corpus, text: &str, source: String) {
    let text = clean_source_text(text);
    // Low/high samples exercise roll boundaries; no template becomes a rule.
    for roll in [0.0, 1.0] {
        let text = apply_range(&text, roll, None, 1.0);
        let lines: Vec<String> = text
            .replace("\\n", "\n")
            .lines()
            .map(|line| line.trim().to_string())
            .filter(|line| !line.is_empty())
            .collect();
        for joined in join_audit_wrapped_lines(&lines) {
            let line = joined.replace('\n', " ");
            corpus.entry(line).or_default().insert(source.clone());
        }
    }
}

fn add_passive_jewels(
    corpus: &mut Corpus,
    jewels: &pobr_data::catalog::passive_jewels::PassiveJewelData,
) {
    for (id, node) in &jewels.nodes {
        for text in &node.stats {
            add(corpus, text, format!("jewel_node:{id}"));
        }
    }
    for (id, family) in &jewels.families {
        for text in &family.attribute_additions {
            add(corpus, text, format!("jewel_family:{id}:attribute"));
        }
    }
}

fn add_unique(corpus: &mut Corpus, name: &str, raw: &str) -> Result<(), String> {
    // Audit every variant and both endpoints before the calculation view resolves rolls.
    let raw = raw
        .lines()
        .map(clean_source_text)
        .collect::<Vec<_>>()
        .join("\n");
    for roll in [0.0, 1.0] {
        let rolled = apply_range(&raw, roll, None, 1.0);
        let item = parse_pob_xml_item(&format!("Rarity: UNIQUE\n{rolled}"))
            .map_err(|e| format!("invalid unique {name}: {e}"))?;
        for section in [
            &item.implicit_texts,
            &item.modifier_texts,
            &item.enchant_texts,
        ] {
            let expanded: Vec<String> = section
                .iter()
                .flat_map(|line| {
                    line.replace("\\n", "\n")
                        .lines()
                        .map(|l| l.trim().to_string())
                        .collect::<Vec<_>>()
                })
                .filter(|line| !line.is_empty())
                .collect();
            for text in join_audit_wrapped_lines(&expanded) {
                add(corpus, &text.replace('\n', " "), format!("unique:{name}"));
            }
        }
    }
    Ok(())
}

/// Render numeric description placeholders, retaining unsupported formats for review.
fn sample(template: &str) -> Option<String> {
    let mut result = String::new();
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        result.push_str(&rest[..start]);
        let end = rest[start..].find('}')? + start;
        let (index, format) = rest[start + 1..end]
            .split_once(':')
            .unwrap_or((&rest[start + 1..end], ""));
        let index: usize = if index.is_empty() {
            0
        } else {
            index.parse().ok()?
        };
        if index > 9 || !matches!(format, "" | "d" | "+d") {
            return None;
        }
        if format == "+d" {
            result.push('+');
        }
        result.push_str(&(17 + index * 12).to_string());
        rest = &rest[end + 1..];
    }
    result.push_str(rest);
    Some(result.replace("%%", "%"))
}

fn collect(data: &Path) -> Result<(Corpus, BTreeMap<String, usize>), String> {
    let mut corpus = Corpus::new();
    let mut counts = BTreeMap::new();
    let descriptions = read_json(&data.join("overlay/stat_descriptions.json"))?;
    let scopes = descriptions["scopes"]
        .as_object()
        .ok_or("missing description scopes")?;
    for (scope_name, scope) in scopes {
        for (stat, lines) in scope["single"]
            .as_object()
            .ok_or("missing single descriptions")?
        {
            for line in lines.as_array().ok_or("invalid stat lines")? {
                add(
                    &mut corpus,
                    line.as_str().ok_or("invalid stat line")?,
                    format!("stat:{scope_name}:{stat}"),
                );
            }
        }
        if let Some(compounds) = scope["compound"].as_object() {
            for (stat, compound) in compounds {
                if let Some(text) = compound["template"].as_str().and_then(sample) {
                    add(&mut corpus, &text, format!("compound:{scope_name}:{stat}"));
                } else {
                    *counts.entry("unsampled_compounds".into()).or_default() += 1;
                }
            }
        }
        *counts.entry("unrendered_stats".into()).or_default() +=
            scope["unrendered"].as_array().map_or_default(Vec::len);
    }
    let catalog = read_json(&data.join("overlay/trade_catalog.json"))?;
    for group in ["mods", "search_mods", "bases"] {
        for row in catalog[group]
            .as_array()
            .ok_or_else(|| format!("missing trade {group}"))?
        {
            let id = row["id"]
                .as_str()
                .or_else(|| row["name"].as_str())
                .ok_or("missing catalog id")?;
            let field = if group == "bases" {
                "implicits"
            } else {
                "lines"
            };
            let mut lines: Vec<String> = Vec::new();
            for line in row[field].as_array().into_iter().flatten() {
                let s = line.as_str().ok_or("invalid catalog line")?;
                for part in clean_source_text(s).replace("\\n", "\n").lines() {
                    let part = part.trim();
                    if !part.is_empty() {
                        lines.push(part.to_string());
                    }
                }
            }
            for text in join_audit_wrapped_lines(&lines) {
                add(
                    &mut corpus,
                    &text.replace('\n', " "),
                    format!("{group}:{id}"),
                );
            }
        }
    }
    let uniques = read_json(&data.join("overlay/uniques.json"))?;
    for row in uniques["uniques"].as_array().ok_or("missing uniques")? {
        let raw = row["raw"].as_str().ok_or("missing unique text")?;
        add_unique(
            &mut corpus,
            row["name"].as_str().ok_or("missing unique name")?,
            raw,
        )?;
    }
    let tree = read_json(&data.join("base/passive_tree.json"))?;
    // The adapter stores node arrays; accept the documented wrapper too.
    let nodes = tree
        .as_array()
        .or_else(|| tree["nodes"].as_array())
        .ok_or("missing passive nodes")?;
    for row in nodes {
        let mut stats: Vec<String> = Vec::new();
        for text in row["stats"].as_array().into_iter().flatten() {
            let s = text.as_str().ok_or("invalid passive text")?;
            for line in clean_source_text(s).replace("\\n", "\n").lines() {
                let line = line.trim();
                if !line.is_empty() {
                    stats.push(line.to_string());
                }
            }
        }
        for text in join_audit_wrapped_lines(&stats) {
            add(
                &mut corpus,
                &text.replace('\n', " "),
                format!("passive:{}", row["skill"]),
            );
        }
    }
    let game = pobr_gamedata::GameData::new(data);
    if let Some(jewels) = game.passive_jewels().map_err(|e| e.to_string())? {
        add_passive_jewels(&mut corpus, &jewels);
    }
    // These English templates are the actual output of CN import translation.
    let translations_path = data.join("i18n/zh-CN/stat_lines.json");
    if translations_path.is_file() {
        let translations = read_json(&translations_path)?;
        for pair in translations
            .as_array()
            .ok_or("invalid translation templates")?
        {
            if let Some(text) = pair["en"].as_str().and_then(sample) {
                add(
                    &mut corpus,
                    &text,
                    format!(
                        "translation:{}",
                        pair["src"].as_str().ok_or("missing source template")?
                    ),
                );
            } else {
                *counts.entry("unsampled_translations".into()).or_default() += 1;
            }
        }
    } else {
        counts.insert("missing_translation_catalog".into(), 1);
    }
    for domain in [
        game.special_mods(),
        game.special_derived(),
        game.special_vendor(),
    ] {
        if let Some(def) = domain.map_err(|e| e.to_string())? {
            for rule in def.entries {
                for example in &rule.examples {
                    add(&mut corpus, example, format!("rule:{}", rule.id));
                }
            }
        }
    }
    for sources in corpus.values() {
        for domain in sources
            .iter()
            .filter_map(|s| s.split(':').next())
            .collect::<BTreeSet<_>>()
        {
            *counts.entry(domain.into()).or_default() += 1;
        }
    }
    Ok((corpus, counts))
}

pub fn write_corpus(data: &Path, path: &Path) -> Result<(), String> {
    let (corpus, _) = collect(data)?;
    std::fs::write(
        path,
        corpus.keys().cloned().collect::<Vec<_>>().join("\n") + "\n",
    )
    .map_err(|e| format!("{}: {e}", path.display()))
}

fn vendor_results(path: &Path) -> Result<BTreeMap<String, Status>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut results = BTreeMap::new();
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let row: Value =
            serde_json::from_str(line).map_err(|e| format!("invalid oracle row: {e}"))?;
        let text = row["line"].as_str().ok_or("oracle row lacks line")?;
        let status = if row["unsupported"]
            .as_bool()
            .ok_or("oracle row lacks status")?
        {
            Status::Unsupported
        } else if row["leftover"]
            .as_str()
            .is_some_and(|s| !s.trim().is_empty())
        {
            Status::Partial
        } else {
            Status::Parsed
        };
        if results.insert(text.into(), status).is_some() {
            return Err("duplicate oracle line".into());
        }
    }
    Ok(results)
}

fn parse_entry(
    text: &str,
    sources: BTreeSet<String>,
    rules: &pobr_rules::parse::mod_parser::CompiledParserRules,
    vendor_status: Option<Status>,
) -> Entry {
    let radius_grant =
        pobr_rules::ingest::passive::parse_grant_line(text).map(|(_, payload)| payload);
    let parsed_text = radius_grant.as_deref().unwrap_or(text);
    let (outcome, diag) = parse_mod_engine_diag(parsed_text, rules);
    let text_channel = if parse_gem_property_bonus(parsed_text).is_some() {
        Some("gem_property".to_string())
    } else if CorruptedJewelEffect::parse_line(parsed_text).is_some() {
        Some("corrupted_jewel_effect".to_string())
    } else if parsed_text
        .to_ascii_lowercase()
        .strip_prefix("grants skill:")
        .is_some_and(|rest| !rest.trim().is_empty())
    {
        Some("granted_skill".to_string())
    } else {
        None
    };
    let status = if text_channel.is_some() {
        Status::Parsed
    } else if diag.dropped_pre_flag_tags > 0
        || outcome
            .unparsed
            .as_ref()
            .is_some_and(|s| !s.trim().is_empty())
            && outcome.status == ParseStatus::Parsed
    {
        Status::Partial
    } else if outcome.status == ParseStatus::Unsupported {
        Status::Unsupported
    } else if outcome.mods.is_empty() {
        if outcome
            .special_meta
            .as_ref()
            .is_some_and(|meta| meta.no_effect)
        {
            Status::NoEffect
        } else {
            Status::RecognizedEmpty
        }
    } else {
        Status::Parsed
    };
    let matching_special_rules =
        pobr_rules::parse::mod_parser::engine::matching_special_entry_ids(parsed_text, rules)
            .into_iter()
            .map(str::to_owned)
            .collect();
    Entry {
        sources,
        status,
        radius_grant,
        text_channel,
        vendor_status,
        mod_names: outcome.mods.iter().map(|m| m.name.to_string()).collect(),
        special_rule_id: outcome.special_meta.map(|m| m.entry_id),
        matching_special_rules,
    }
}

pub fn build(data: &Path, oracle: Option<&Path>) -> Result<Audit, String> {
    let validation = super::check::inspect(data)?;
    let (corpus, source_counts) = collect(data)?;
    let rules = super::compile_parser_rules(data)?;
    let vendor = oracle.map(vendor_results).transpose()?;
    let mut entries = BTreeMap::new();
    let mut summary = BTreeMap::new();
    for (text, sources) in corpus {
        let vendor_status = match &vendor {
            Some(rows) => Some(
                *rows
                    .get(&text)
                    .ok_or_else(|| format!("oracle omitted {text:?}"))?,
            ),
            None => None,
        };
        let entry = parse_entry(&text, sources, &rules, vendor_status);
        let class = match (entry.status, vendor_status) {
            _ if entry.text_channel.is_some() => "text_channel",
            (Status::Parsed, _) => "parsed",
            (Status::NoEffect, _) => "no_effect",
            (Status::RecognizedEmpty, _) => "recognized_empty",
            (_, Some(Status::Parsed)) => "pobr_gap",
            (_, Some(_)) => "upstream_gap",
            _ => "uncompared_gap",
        };
        *summary.entry(class.into()).or_default() += 1;
        entries.insert(text, entry);
    }
    let mut source_metadata = BTreeMap::new();
    for file in [
        "overlay/mod_parser_rules.json",
        "overlay/stat_descriptions.json",
        "overlay/trade_catalog.json",
        "overlay/uniques.json",
        "overlay/passive_jewels.json",
        "generated/special_vendor.json",
        "i18n/zh-CN/_meta.json",
    ] {
        let path = data.join(file);
        if path.is_file() {
            let document = read_json(&path)?;
            let meta = if file.ends_with("/_meta.json") {
                &document
            } else {
                &document["_meta"]
            };
            let selected: serde_json::Map<String, Value> =
                ["vendor_commit", "source_commit", "source_generated_at"]
                    .iter()
                    .filter_map(|key| meta.get(key).map(|value| (key.to_string(), value.clone())))
                    .collect();
            source_metadata.insert(file.into(), Value::Object(selected));
        }
    }
    let rules = read_json(&data.join("overlay/mod_parser_rules.json"))?;
    Ok(Audit {
        schema: "modifier-audit/v1".into(),
        vendor_commit: rules["_meta"]["vendor_commit"]
            .as_str()
            .unwrap_or("unknown")
            .into(),
        source_metadata,
        rule_validation: Some(validation),
        source_counts,
        summary,
        entries,
    })
}

pub fn compare(current: &Audit, previous: &Audit) -> Delta {
    let mut delta = Delta::default();
    let previous_sources: BTreeSet<_> = previous
        .entries
        .iter()
        .filter(|(_, entry)| entry.status.handled())
        .flat_map(|(text, entry)| {
            entry
                .sources
                .iter()
                .filter(|source| {
                    current
                        .entries
                        .get(text)
                        .is_none_or(|now| !now.sources.contains(*source))
                })
                .cloned()
        })
        .collect();
    for (text, entry) in &current.entries {
        let old = previous.entries.get(text);
        if !entry.status.handled() {
            let regressions = if old.is_some_and(|e| e.status.handled()) {
                entry.sources.clone()
            } else if old.is_none() {
                entry
                    .sources
                    .intersection(&previous_sources)
                    .cloned()
                    .collect()
            } else {
                BTreeSet::new()
            };
            if !regressions.is_empty() {
                delta.regressions.insert(text.clone(), regressions);
            }
            if old.is_none() {
                delta.new_gaps.insert(text.clone());
            }
        } else if old.is_some_and(|e| !e.status.handled()) {
            delta.resolved.insert(text.clone());
        }
    }
    delta.removed = previous
        .entries
        .keys()
        .filter(|text| !current.entries.contains_key(*text))
        .cloned()
        .collect();
    delta
}

pub fn run(
    data: &Path,
    out: &Path,
    oracle: Option<&Path>,
    baseline: Option<&Path>,
) -> Result<(), String> {
    let current = build(data, oracle)?;
    let previous = baseline
        .map(|path| -> Result<Audit, String> {
            let value = read_json(path)?;
            let audit: Audit =
                serde_json::from_value(value).map_err(|e| format!("invalid baseline: {e}"))?;
            if audit.schema != current.schema {
                return Err("incompatible audit baseline schema".into());
            }
            Ok(audit)
        })
        .transpose()?;
    std::fs::write(out, super::serialize_pretty_stable(&current)?)
        .map_err(|e| format!("{}: {e}", out.display()))?;
    eprintln!(
        "modifier audit: {} samples; {:?}",
        current.entries.len(),
        current.summary
    );
    if let Some(previous) = previous {
        let delta = compare(&current, &previous);
        let delta_path = out.with_extension("delta.json");
        std::fs::write(&delta_path, super::serialize_pretty_stable(&delta)?)
            .map_err(|e| format!("{}: {e}", delta_path.display()))?;
        eprintln!(
            "modifier audit: {} regressions, {} new gaps, {} resolved, {} removed",
            delta.regressions.len(),
            delta.new_gaps.len(),
            delta.resolved.len(),
            delta.removed.len()
        );
        if !delta.regressions.is_empty() {
            return Err(format!(
                "parser regressions; inspect {}",
                delta_path.display()
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jewel_replacements_and_additions_keep_distinct_sources_and_roll_boundaries() {
        let jewels = serde_json::from_value(serde_json::json!({
            "tree_version": "9_20", "class_starts": {}, "ring_sizes": {}, "conquerors": {},
            "nodes": { "future_small": { "name": "Future", "stats": ["+(11-17) to Tribute"] } },
            "families": { "future": { "attribute_additions": ["+11 to Tribute", "+3 to maximum Life"] } }
        })).unwrap();
        let mut corpus = Corpus::new();
        add_passive_jewels(&mut corpus, &jewels);
        assert_eq!(corpus.len(), 3);
        assert_eq!(
            corpus["+11 to Tribute"],
            BTreeSet::from([
                "jewel_node:future_small".into(),
                "jewel_family:future:attribute".into(),
            ])
        );
        assert_eq!(
            corpus["+17 to Tribute"],
            BTreeSet::from(["jewel_node:future_small".into()])
        );
        assert_eq!(
            corpus["+3 to maximum Life"],
            BTreeSet::from(["jewel_family:future:attribute".into()])
        );
    }

    #[test]
    fn unique_audit_retains_archived_variants_and_low_roll_samples() {
        let mut corpus = Corpus::new();
        add_unique(&mut corpus, "Synthetic", "Synthetic\nRuby\nVariant: Old\nVariant: Current\nSelected Variant: 2\nImplicits: 0\n{variant:1}+(3-7) to maximum Life\n{variant:2}+(11-17) to Tribute").unwrap();
        assert_eq!(
            corpus.keys().map(String::as_str).collect::<Vec<_>>(),
            [
                "+11 to Tribute",
                "+17 to Tribute",
                "+3 to maximum Life",
                "+7 to maximum Life",
            ]
        );
        assert!(
            corpus
                .values()
                .all(|sources| sources == &BTreeSet::from(["unique:Synthetic".into()]))
        );
    }

    #[test]
    fn radius_grant_audit_uses_the_runtime_target_parser_and_rejects_unknown_payloads() {
        let rules = crate::mod_audit::compile_parser_rules(std::path::Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/synthetic-pack"
        )))
        .unwrap();
        for kind in ["Small", "Notable"] {
            let text = format!("{kind} Passive Skills in Radius also grant +10 to maximum Life");
            let entry = parse_entry(&text, BTreeSet::new(), &rules, None);
            assert_eq!(entry.status, Status::Parsed);
            assert_eq!(entry.radius_grant.as_deref(), Some("+10 to maximum Life"));
            assert!(entry.mod_names.contains("MaximumLife"));
        }
        for text in [
            "Small Passive Skills in Radius also grant Unknown Future Mechanic",
            "Keystone Passive Skills in Radius also grant +10 to maximum Life",
            "Small Passive Skills in Radius also grant",
        ] {
            assert_ne!(
                parse_entry(text, BTreeSet::new(), &rules, None).status,
                Status::Parsed,
                "{text}"
            );
        }
    }

    #[test]
    fn glossary_links_keep_the_words_that_determine_the_mechanic() {
        let mut corpus = Corpus::new();
        add(
            &mut corpus,
            "Body Armour grants 100% increased [Thorns|Thorns] damage",
            "passive:20195".into(),
        );
        add(
            &mut corpus,
            "+2 to Level of all Skills with a [Strength] requirement",
            "passive:test".into(),
        );
        add(
            &mut corpus,
            "{crafted}+10 to maximum Life [crafted]",
            "unique:test".into(),
        );
        assert!(corpus.contains_key("Body Armour grants 100% increased Thorns damage"));
        assert!(corpus.contains_key("+2 to Level of all Skills with a Strength requirement"));
        assert!(corpus.contains_key("+10 to maximum Life"));
    }

    #[test]
    fn separate_text_consumers_are_not_modifier_parser_gaps() {
        let rules = crate::mod_audit::compile_parser_rules(std::path::Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/synthetic-pack"
        )))
        .unwrap();
        for (text, channel) in [
            ("+2 to Level of all Cold Skills", "gem_property"),
            ("+4 to Level of Despair Skills", "gem_property"),
            ("+10% to Quality of all Spell Skills", "gem_property"),
            (
                "+2 to Level of all Skills with a Strength requirement",
                "gem_property",
            ),
            ("Grants Skill: Level 20 Firebolt", "granted_skill"),
        ] {
            let entry = parse_entry(text, BTreeSet::new(), &rules, Some(Status::Parsed));
            assert_eq!(entry.status, Status::Parsed, "{text}");
            assert_eq!(entry.text_channel.as_deref(), Some(channel));
        }
        for text in [
            "+2 to Level of Socketed Skill Gems",
            "+2 to Level of Supported Cold Skills",
            "+2 to Level of dropped Reward Items",
            "+2 to Level of Despair Skills if an Enemy is nearby",
            "Grants Skill:",
            "Unknown Future Mechanic",
        ] {
            assert!(
                parse_entry(text, BTreeSet::new(), &rules, None)
                    .text_channel
                    .is_none()
            );
        }
        assert_eq!(
            parse_entry("Allocates Moon Path", BTreeSet::new(), &rules, None).status,
            Status::Parsed
        );
    }

    fn snapshot(rows: &[(&str, &str, Status)]) -> Audit {
        Audit {
            schema: "modifier-audit/v1".into(),
            vendor_commit: "synthetic".into(),
            source_metadata: BTreeMap::new(),
            rule_validation: None,
            source_counts: BTreeMap::new(),
            summary: BTreeMap::new(),
            entries: rows
                .iter()
                .map(|(text, source, status)| {
                    (
                        text.to_string(),
                        Entry {
                            sources: BTreeSet::from([source.to_string()]),
                            status: *status,
                            radius_grant: None,
                            text_channel: None,
                            vendor_status: None,
                            mod_names: BTreeSet::new(),
                            special_rule_id: None,
                            matching_special_rules: Vec::new(),
                        },
                    )
                })
                .collect(),
        }
    }

    #[test]
    fn audit_distinguishes_regressions_new_mechanics_and_removed_sources() {
        let before = snapshot(&[
            ("old wording", "stat:stable_id", Status::Parsed),
            ("known bonus", "unique:existing", Status::Parsed),
            ("resolved wording", "stat:resolved", Status::Unsupported),
            ("removed bonus", "stat:removed", Status::Parsed),
            ("conditional", "stat:condition", Status::Parsed),
            ("crafting property", "stat:crafting", Status::Parsed),
            ("no effect yet", "stat:no_effect", Status::RecognizedEmpty),
        ]);
        let after = snapshot(&[
            ("new wording", "stat:stable_id", Status::Unsupported),
            ("known bonus", "unique:existing", Status::Parsed),
            ("new mechanic", "unique:existing", Status::Unsupported),
            ("resolved wording", "stat:resolved", Status::Parsed),
            ("conditional", "stat:condition", Status::Partial),
            // Registered as changing nothing a calculation reports.
            ("crafting property", "stat:crafting", Status::NoEffect),
            ("no effect yet", "stat:no_effect", Status::NoEffect),
        ]);
        let delta = compare(&after, &before);
        assert_eq!(
            delta
                .regressions
                .keys()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            ["conditional", "new wording"]
        );
        assert!(delta.new_gaps.contains("new mechanic"));
        assert!(delta.resolved.contains("resolved wording"));
        assert!(delta.resolved.contains("no effect yet"));
        assert!(delta.removed.contains("removed bonus"));
        assert!(compare(&before, &before).regressions.is_empty());
    }

    #[test]
    fn templates_preserve_constants_positions_and_unsupported_formats() {
        assert_eq!(
            sample("Adds {1} to {0} Damage per 10 Strength"),
            Some("Adds 29 to 17 Damage per 10 Strength".into())
        );
        assert_eq!(
            sample("{0:+d}%% Resistance\\n{1:d} Life"),
            Some("+17% Resistance\\n29 Life".into())
        );
        assert!(sample("Grants {skill_name}").is_none());
        let mut corpus = Corpus::new();
        add(
            &mut corpus,
            "{variant:2}(3-7)% increased Speed",
            "unique:sample".into(),
        );
        assert_eq!(
            corpus.keys().map(String::as_str).collect::<Vec<_>>(),
            ["3% increased Speed", "7% increased Speed"]
        );
    }

    #[test]
    fn reworded_no_effect_source_becoming_unhandled_counts_as_regression() {
        let before = snapshot(&[
            ("old flavour line", "stat:s0_reworded", Status::NoEffect),
            ("old partial target", "stat:s0_partial", Status::NoEffect),
            ("stable flavour", "unique:s0_keep", Status::NoEffect),
        ]);
        let after = snapshot(&[
            (
                "new flavour wording",
                "stat:s0_reworded",
                Status::Unsupported,
            ),
            (
                "partial flavour wording",
                "stat:s0_partial",
                Status::Partial,
            ),
            ("stable flavour", "unique:s0_keep", Status::NoEffect),
            ("brand new gap", "unique:s0_keep", Status::Unsupported),
        ]);
        let delta = compare(&after, &before);
        assert_eq!(
            delta.regressions,
            BTreeMap::from([
                (
                    "new flavour wording".into(),
                    BTreeSet::from(["stat:s0_reworded".into()])
                ),
                (
                    "partial flavour wording".into(),
                    BTreeSet::from(["stat:s0_partial".into()])
                ),
            ])
        );
        assert!(delta.new_gaps.contains("brand new gap"));
        assert!(!delta.regressions.contains_key("brand new gap"));
    }

    #[test]
    fn collect_counts_rule_domain_examples() {
        let tmp =
            std::env::temp_dir().join(format!("pobr-audit-rule-counts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let data = tmp.join("version");
        let write = |rel: &str, value: serde_json::Value| {
            let path = data.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, serde_json::to_vec(&value).unwrap()).unwrap();
        };
        write(
            "overlay/stat_descriptions.json",
            serde_json::json!({ "scopes": {} }),
        );
        write(
            "overlay/trade_catalog.json",
            serde_json::json!({ "mods": [], "search_mods": [], "bases": [] }),
        );
        write("overlay/uniques.json", serde_json::json!({ "uniques": [] }));
        write("base/passive_tree.json", serde_json::json!([]));
        write(
            "overlay/special_mods.json",
            serde_json::json!({
                "entries": [{
                    "id": "rule_example_test",
                    "pattern": "gain life",
                    "batch": "test",
                    "examples": ["Gain 10 Life"],
                    "mods": []
                }]
            }),
        );

        let (corpus, counts) = collect(&data).expect("collect synthetic corpus");
        assert!(
            corpus
                .get("Gain 10 Life")
                .is_some_and(|sources| sources.contains("rule:rule_example_test"))
        );
        assert_eq!(counts.get("rule"), Some(&1));

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
