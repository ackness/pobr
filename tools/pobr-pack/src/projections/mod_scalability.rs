//! Mod scalability projection (`overlay/mod_scalability.json`, schema `mod_scalability/v1`).
//!
//! Derives `#`-templated mod scalability and formatter metadata directly from
//! `facts/tables/Stats.json` (`IsScalable`) and the verified item-stat CSD
//! (`Data/StatDescriptions/stat_descriptions.csd`), replacing the frozen
//! `compat_seed` `ModScalability.lua` snapshot.

use std::collections::{BTreeMap, BTreeSet};

use pobr_data::catalog::{ModScalabilityEntryDef, ModScalabilitySlotDef};
use pobr_data::text::strip_display_markup;
use serde::Serialize;
use serde_json::{Value, json};

use crate::facts::reader::{Tables, VerifiedFacts};
use crate::facts::trust::require;
use crate::ordinary_facts::{VerifiedDescriptions, pretty_bytes};
use crate::raw_source::sha256_hex;

const SCHEMA: &str = "mod_scalability/v1";
const GENERATOR: &str = "pobr-pack mod-scalability";
const TABLE: &str = "Stats";
const GLOBAL_CSD: &str = "Data/StatDescriptions/stat_descriptions.csd";

#[derive(Serialize)]
struct ModScalabilityDocument {
    _meta: Value,
    entries: Vec<ModScalabilityEntryDef>,
}

pub(crate) fn project(
    facts: &mut VerifiedFacts,
    descriptions: &VerifiedDescriptions,
) -> Result<Vec<u8>, String> {
    facts.ensure_tables(&[TABLE])?;
    let tables = Tables::selected(facts, &[TABLE])?;
    let stat_scalable = read_stat_scalability(&tables)?;
    let records = descriptions.csd_document()["files"][GLOBAL_CSD]["records"]
        .as_array()
        .ok_or_else(|| format!("mod-scalability: missing CSD records for {GLOBAL_CSD}"))?;

    let entries = project_records(records, &stat_scalable)?;
    let doc = ModScalabilityDocument {
        _meta: json!({
            "schema": SCHEMA,
            "generator": GENERATOR,
            "game": "poe2",
            "game_patch": facts.game_patch()?,
            "realm": facts.realm()?,
            "facts_manifest_sha256": sha256_hex(&facts.manifest_bytes),
            "descriptions_sha256": descriptions.descriptions_sha256(),
            "descriptions_manifest_sha256": descriptions.descriptions_manifest_sha256(),
        }),
        entries,
    };
    pretty_bytes(&doc)
}

fn read_stat_scalability(tables: &Tables<'_>) -> Result<BTreeMap<String, bool>, String> {
    let mut map = BTreeMap::new();
    for row_idx in 0..tables.len(TABLE) {
        let values = tables.row(TABLE, row_idx)?;
        let id = values
            .get("Id")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .ok_or("mod-scalability: Stats row missing non-empty Id")?;
        let is_scalable = values
            .get("IsScalable")
            .and_then(Value::as_bool)
            .ok_or_else(|| format!("mod-scalability: Stats.{id} missing boolean IsScalable"))?;
        require(
            map.insert(id.to_owned(), is_scalable).is_none(),
            &format!("mod-scalability: duplicate Stats Id {id:?}"),
        )?;
    }
    Ok(map)
}

fn project_records(
    records: &[Value],
    stat_scalable: &BTreeMap<String, bool>,
) -> Result<Vec<ModScalabilityEntryDef>, String> {
    let mut by_template: BTreeMap<String, Vec<ModScalabilitySlotDef>> = BTreeMap::new();

    for record in records {
        if record["kind"] != "description" {
            continue;
        }
        let ids: Vec<&str> = record["ids"]
            .as_array()
            .ok_or("mod-scalability: description record missing ids")?
            .iter()
            .map(|v| {
                v.as_str()
                    .filter(|s| !s.is_empty())
                    .ok_or("mod-scalability: invalid descriptor id")
            })
            .collect::<Result<_, _>>()?;
        require(!ids.is_empty(), "mod-scalability: empty descriptor ids")?;

        let stat_flags: Vec<bool> = ids
            .iter()
            .map(|id| {
                stat_scalable
                    .get(*id)
                    .copied()
                    .ok_or_else(|| format!("mod-scalability: unknown CSD stat Id {id:?}"))
            })
            .collect::<Result<_, _>>()?;

        let groups = record["groups"]
            .as_array()
            .ok_or("mod-scalability: description record missing groups")?;
        let default_groups: Vec<&Value> = groups
            .iter()
            .filter(|g| {
                g["language_origin"] == "implicit-default" && g["declared_language"].is_null()
            })
            .collect();
        let [group] = default_groups.as_slice() else {
            return Err(format!(
                "mod-scalability: ambiguous implicit-default CSD language for {ids:?}"
            ));
        };
        let branches = group["branches"]
            .as_array()
            .ok_or("mod-scalability: CSD group missing branches")?;

        // Within one CSD record, keep the first branch for a given `#`-template
        // (e.g. a positive `1|#` branch before a `#|-1` negate branch sharing
        // the same wording). Across distinct CSD records, later definitions win.
        let mut seen_in_record = BTreeSet::new();
        for branch in branches {
            let restrictions = branch["restrictions_raw"]
                .as_array()
                .ok_or("mod-scalability: CSD branch missing restrictions_raw")?;
            if !restrictions.is_empty() {
                if restrictions
                    .iter()
                    .all(|r| r == "gem_quality" || r == "table_only")
                {
                    continue;
                }
                return Err(format!(
                    "mod-scalability: unsupported CSD branch restrictions for {ids:?}: {restrictions:?}"
                ));
            }
            if branch["template_syntax_diagnostics"]
                .as_array()
                .is_none_or(|d| !d.is_empty())
            {
                return Err(format!(
                    "mod-scalability: CSD template syntax diagnostics present for {ids:?}"
                ));
            }

            let formats_by_stat = parse_quantifier_formats(branch, &ids)?;
            let (template, slots) =
                build_template_and_slots(branch, &ids, &stat_flags, &formats_by_stat)?;
            if seen_in_record.insert(template.clone()) {
                by_template.insert(template, slots);
            }
        }
    }

    Ok(by_template
        .into_iter()
        .map(|(template, slots)| ModScalabilityEntryDef { template, slots })
        .collect())
}

fn parse_quantifier_formats(
    branch: &Value,
    ids: &[&str],
) -> Result<BTreeMap<usize, Vec<String>>, String> {
    let quantifiers = branch["quantifiers_lexical"]
        .as_array()
        .ok_or("mod-scalability: CSD branch missing quantifiers_lexical")?;
    let mut flat_tokens = Vec::new();
    let mut formats_by_stat: BTreeMap<usize, Vec<String>> = BTreeMap::new();

    for quant in quantifiers {
        let name = quant["name_raw"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or("mod-scalability: invalid CSD quantifier name")?;
        let args = quant["argument_tokens_raw"]
            .as_array()
            .ok_or("mod-scalability: invalid CSD quantifier arguments")?;
        flat_tokens.push(Value::String(name.to_owned()));
        flat_tokens.extend(args.iter().cloned());

        if name == "canonical_line" {
            continue;
        }
        let [arg] = args.as_slice() else {
            return Err(format!(
                "mod-scalability: quantifier {name:?} for {ids:?} expected 1 argument, got {args:?}"
            ));
        };
        let one_based = arg
            .as_str()
            .and_then(|s| s.parse::<usize>().ok())
            .filter(|&n| n >= 1 && n <= ids.len())
            .ok_or_else(|| {
                format!(
                    "mod-scalability: quantifier {name:?} argument {arg:?} out of bounds for {ids:?}"
                )
            })?;
        formats_by_stat
            .entry(one_based - 1)
            .or_default()
            .push(name.to_owned());
    }

    if branch["quantifier_tokens_raw"] != Value::Array(flat_tokens) {
        return Err(format!(
            "mod-scalability: unaccounted CSD quantifier tokens for {ids:?}"
        ));
    }
    Ok(formats_by_stat)
}

fn build_template_and_slots(
    branch: &Value,
    ids: &[&str],
    stat_flags: &[bool],
    formats_by_stat: &BTreeMap<usize, Vec<String>>,
) -> Result<(String, Vec<ModScalabilitySlotDef>), String> {
    let raw = branch["template_raw"]
        .as_str()
        .ok_or("mod-scalability: CSD branch missing template_raw")?;
    let placeholders = branch["placeholders"]
        .as_array()
        .ok_or("mod-scalability: CSD branch missing placeholders")?;

    let char_offsets: Vec<usize> = raw
        .char_indices()
        .map(|(byte_idx, _)| byte_idx)
        .chain(std::iter::once(raw.len()))
        .collect();
    let char_len = char_offsets.len() - 1;

    let mut replaced = String::with_capacity(raw.len());
    let mut cursor_char = 0usize;
    let mut next_index = 0usize;
    let mut slots = Vec::with_capacity(placeholders.len());

    for ph in placeholders {
        require(
            ph["syntax_status"].as_str() == Some("recognized-lexical"),
            &format!("mod-scalability: unrecognized CSD placeholder syntax for {ids:?}: {ph}"),
        )?;
        let span = ph["template_character_span"]
            .as_array()
            .ok_or("mod-scalability: placeholder missing template_character_span")?;
        let [start_val, end_val] = span.as_slice() else {
            return Err("mod-scalability: invalid placeholder span length".into());
        };
        let start = start_val
            .as_u64()
            .and_then(|v| usize::try_from(v).ok())
            .ok_or("mod-scalability: invalid placeholder span start")?;
        let end = end_val
            .as_u64()
            .and_then(|v| usize::try_from(v).ok())
            .ok_or("mod-scalability: invalid placeholder span end")?;
        require(
            start >= cursor_char && start < end && end <= char_len,
            &format!(
                "mod-scalability: placeholder span [{start}, {end}) invalid for {raw:?} (cursor={cursor_char}, len={char_len})"
            ),
        )?;

        let index_token = ph["index_token_raw"]
            .as_str()
            .ok_or("mod-scalability: placeholder missing index_token_raw")?;
        let stat_idx = if index_token.is_empty() {
            next_index
        } else {
            index_token.parse::<usize>().map_err(|_| {
                format!("mod-scalability: invalid placeholder index {index_token:?}")
            })?
        };
        next_index = stat_idx
            .checked_add(1)
            .ok_or("mod-scalability: placeholder index overflow")?;
        require(
            stat_idx < ids.len(),
            &format!("mod-scalability: placeholder index {stat_idx} out of bounds for {ids:?}"),
        )?;

        replaced.push_str(&raw[char_offsets[cursor_char]..char_offsets[start]]);
        replaced.push('#');
        cursor_char = end;

        slots.push(ModScalabilitySlotDef {
            is_scalable: stat_flags[stat_idx],
            formats: formats_by_stat.get(&stat_idx).cloned().unwrap_or_default(),
        });
    }

    replaced.push_str(&raw[char_offsets[cursor_char]..]);
    let template = strip_display_markup(&replaced.replace("\\n", "\n"));
    require(
        !template.trim().is_empty(),
        &format!("mod-scalability: empty template for {ids:?}"),
    )?;
    Ok((template, slots))
}

#[cfg(test)]
mod tests {
    use super::*;
    use pobr_data::catalog::ModScalabilityDef;

    fn csd_record(ids: &[&str], branches: Vec<Value>) -> Value {
        json!({
            "kind": "description",
            "ids": ids,
            "groups": [
                {
                    "language_origin": "implicit-default",
                    "declared_language": null,
                    "branches": branches,
                },
                {
                    "language_origin": "explicit",
                    "declared_language": "Simplified Chinese",
                    "branches": [],
                }
            ]
        })
    }

    fn branch(
        template_raw: &str,
        placeholders: Vec<Value>,
        quantifiers: Vec<(&str, Vec<&str>)>,
        restrictions: Vec<&str>,
    ) -> Value {
        let mut q_tokens = Vec::new();
        let mut q_lexical = Vec::new();
        for (name, args) in quantifiers {
            q_tokens.push(json!(name));
            for arg in &args {
                q_tokens.push(json!(arg));
            }
            q_lexical.push(json!({
                "name_raw": name,
                "argument_tokens_raw": args,
            }));
        }
        json!({
            "template_raw": template_raw,
            "placeholders": placeholders,
            "quantifiers_lexical": q_lexical,
            "quantifier_tokens_raw": q_tokens,
            "restrictions_raw": restrictions,
            "template_syntax_diagnostics": [],
        })
    }

    fn ph(index_token: &str, start: usize, end: usize) -> Value {
        json!({
            "index_token_raw": index_token,
            "syntax_status": "recognized-lexical",
            "template_character_span": [start, end],
        })
    }

    #[test]
    fn projects_templates_markup_quantifiers_and_precedence() {
        let stats = BTreeMap::from([
            ("armour_per_str".into(), true),
            ("unscalable_armour".into(), false),
            ("fire_spread".into(), true),
            ("first_hash".into(), false),
            ("keystone_hash".into(), true),
            ("multiline_stat".into(), true),
        ]);

        let records = vec![
            json!({"kind": "blank"}),
            json!({"kind": "no_description", "ids": ["ignored"]}),
            csd_record(
                &["armour_per_str"],
                vec![branch(
                    "{0:+d} [Armour] per 2 [Strength|Strength]",
                    vec![ph("0", 0, 6)],
                    vec![("canonical_line", vec![])],
                    vec![],
                )],
            ),
            csd_record(
                &["unscalable_armour"],
                vec![branch(
                    "{:+d} [Armour] while you do not have Avatar of Fire",
                    vec![ph("", 0, 5)],
                    vec![],
                    vec![],
                )],
            ),
            // Same record: first branch (`1|#`) must win over second (`#|-1` negate).
            csd_record(
                &["fire_spread"],
                vec![
                    branch(
                        "{0}% chance of Fire Spreading",
                        vec![ph("0", 0, 3)],
                        vec![],
                        vec![],
                    ),
                    branch(
                        "{0}% chance of Fire Spreading",
                        vec![ph("0", 0, 3)],
                        vec![("negate", vec!["1"])],
                        vec![],
                    ),
                    // Restricted branches are skipped.
                    branch(
                        "Fire Spreading@{0}%",
                        vec![ph("0", 15, 18)],
                        vec![],
                        vec!["table_only"],
                    ),
                    branch(
                        "Gem quality {0}%",
                        vec![ph("0", 12, 15)],
                        vec![],
                        vec!["gem_quality"],
                    ),
                ],
            ),
            // Across records: later record wins for identical `#`-template.
            csd_record(
                &["first_hash"],
                vec![branch(
                    "{0}",
                    vec![ph("0", 0, 3)],
                    vec![("conquerors_reforge_currency_hash_index", vec!["1"])],
                    vec![],
                )],
            ),
            csd_record(
                &["keystone_hash"],
                vec![branch(
                    "{0}",
                    vec![ph("0", 0, 3)],
                    vec![("passive_keystone_index", vec!["1"])],
                    vec![],
                )],
            ),
            // Multi-line escape and non-ASCII prefix before placeholder.
            csd_record(
                &["multiline_stat"],
                vec![branch(
                    "Line\u{2014}one\\nLine {0}",
                    vec![ph("0", 15, 18)],
                    vec![("divide_by_one_hundred", vec!["1"])],
                    vec![],
                )],
            ),
        ];

        let entries = project_records(&records, &stats).unwrap();
        let bytes = pretty_bytes(&ModScalabilityDocument {
            _meta: json!({"schema": SCHEMA}),
            entries: entries.clone(),
        })
        .unwrap();
        let decoded: ModScalabilityDef = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(decoded.entries, entries);
        assert!(
            entries
                .array_windows()
                .all(|[a, b]| a.template < b.template)
        );

        let by_tpl: BTreeMap<&str, &[ModScalabilitySlotDef]> = entries
            .iter()
            .map(|e| (e.template.as_str(), e.slots.as_slice()))
            .collect();

        assert_eq!(
            by_tpl["#"],
            &[ModScalabilitySlotDef {
                is_scalable: true,
                formats: vec!["passive_keystone_index".into()],
            }]
        );
        assert_eq!(
            by_tpl["# Armour per 2 Strength"],
            &[ModScalabilitySlotDef {
                is_scalable: true,
                formats: vec![],
            }]
        );
        assert_eq!(
            by_tpl["# Armour while you do not have Avatar of Fire"],
            &[ModScalabilitySlotDef {
                is_scalable: false,
                formats: vec![],
            }]
        );
        assert_eq!(
            by_tpl["#% chance of Fire Spreading"],
            &[ModScalabilitySlotDef {
                is_scalable: true,
                formats: vec![],
            }]
        );
        assert_eq!(
            by_tpl["Line\u{2014}one\nLine #"],
            &[ModScalabilitySlotDef {
                is_scalable: true,
                formats: vec!["divide_by_one_hundred".into()],
            }]
        );
        assert!(!by_tpl.contains_key("Fire Spreading@#%"));
        assert!(!by_tpl.contains_key("Gem quality #%"));
    }

    #[test]
    fn rejects_unknown_stat_or_out_of_bounds_placeholder() {
        let stats = BTreeMap::from([("known".into(), true)]);

        let missing_stat = vec![csd_record(
            &["missing"],
            vec![branch("{0}", vec![ph("0", 0, 3)], vec![], vec![])],
        )];
        assert!(
            project_records(&missing_stat, &stats)
                .unwrap_err()
                .contains("unknown CSD stat Id")
        );

        let bad_index = vec![csd_record(
            &["known"],
            vec![branch("{1}", vec![ph("1", 0, 3)], vec![], vec![])],
        )];
        assert!(
            project_records(&bad_index, &stats)
                .unwrap_err()
                .contains("out of bounds")
        );

        let bad_quant = vec![csd_record(
            &["known"],
            vec![branch(
                "{0}",
                vec![ph("0", 0, 3)],
                vec![("negate", vec!["2"])],
                vec![],
            )],
        )];
        assert!(
            project_records(&bad_quant, &stats)
                .unwrap_err()
                .contains("out of bounds")
        );
    }

    #[test]
    fn project_enforces_validated_rows_on_stats_table() {
        use std::path::PathBuf;

        let make_facts = |warnings: Value| VerifiedFacts {
            root: PathBuf::new(),
            manifest: json!({
                "source_identity": {
                    "game": "poe2",
                    "game_patch": "1.0.0.4.3",
                    "realm": "international"
                }
            }),
            manifest_bytes: Vec::new(),
            documents: BTreeMap::from([(
                "tables/Stats.json".into(),
                json!({
                    "table": "Stats",
                    "raw_resource": "Data/Balance/Stats.datc64",
                    "row_key": "Physical row",
                    "physical_fields": ["Id", "IsScalable"],
                    "columns": [
                        {"source_column": 0, "physical_fields": ["Id"], "schema": {"type": "string"}},
                        {"source_column": 1, "physical_fields": ["IsScalable"], "schema": {"type": "bool"}},
                    ],
                    "rows": [
                        {"_row": 0, "values": {"Id": "known", "IsScalable": true}}
                    ],
                    "validation": {
                        "rows": 1,
                        "warnings": warnings,
                        "schema_row_bytes": 12,
                        "actual_row_bytes": 12,
                    }
                }),
            )]),
            bytes: BTreeMap::new(),
        };
        let descriptions = VerifiedDescriptions::for_test(json!({
            "files": {
                GLOBAL_CSD: {
                    "records": [csd_record(
                        &["known"],
                        vec![branch("{0}% increased Damage", vec![ph("0", 0, 3)], vec![], vec![])]
                    )]
                }
            }
        }));

        let mut valid = make_facts(json!([]));
        assert!(project(&mut valid, &descriptions).is_ok());

        let mut warned = make_facts(json!(["corrupt"]));
        assert!(project(&mut warned, &descriptions).is_err());
    }
}
