//! `pobr catalog` subcommands: `gems`, `uniques`, `runes`, `bases`, `crafting`,
//! `minions`, `display-stats`, `classes`, `enemies`, `gem-descriptions`, `trade`.
//!
//! Every catalog supports `--search <query>` and `--limit <n>` (default 50,
//! `0` for unlimited) and defaults to clean RFC-4180 CSV (`--json` emits the
//! underlying structured API JSON).

use std::fmt::Write as _;
use std::rc::Rc;

use pobr_build::api::{catalog, item_ops, web_data};
use pobr_gamedata::ResolveOptions;
use serde_json::{Value, json};

use crate::error::CliFailure;
use crate::output::{CsvBuilder, OutputFormat};
use crate::runtime::{RuntimeData, apply_limit, matches_search};

#[derive(Debug, Clone)]
pub struct CatalogQuery {
    pub search: Option<String>,
    pub limit: usize,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

// ---------------------------------------------------------------------------
// 1. `pobr catalog gems`
// ---------------------------------------------------------------------------

pub fn catalog_gems(
    q: &CatalogQuery,
    only_support: bool,
    only_active: bool,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    let rt = RuntimeData::load(&q.resolve_opts, q.lang.as_deref())?;
    let raw =
        web_data::localized_gem_catalog_json(&rt.game, &rt.data, &mut rt.web_cache.borrow_mut())?;
    let entries: Vec<Value> = serde_json::from_str(&raw)?;
    let filtered = apply_limit(
        entries
            .into_iter()
            .filter(|e| {
                let is_sup = e
                    .get("is_support")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                if only_support && !is_sup {
                    return false;
                }
                if only_active && is_sup {
                    return false;
                }
                let id = e.get("skill_id").and_then(Value::as_str).unwrap_or("");
                let name = e.get("name").and_then(Value::as_str).unwrap_or("");
                let zh = e.get("name_zh_cn").and_then(Value::as_str).unwrap_or("");
                let tags = join_str_array(e.get("tags"));
                matches_search(q.search.as_deref(), &[id, name, zh, &tags])
            })
            .collect(),
        q.limit,
    );
    if format.is_json() {
        return format.format_json(&filtered);
    }
    render_rows(
        format,
        &[
            "skill_id",
            "name",
            "name_zh_cn",
            "colour",
            "is_support",
            "tags",
        ],
        filtered.iter().map(|e| {
            vec![
                str_field(e, "skill_id"),
                str_field(e, "name"),
                str_field(e, "name_zh_cn"),
                str_field(e, "colour"),
                bool_field(e, "is_support"),
                join_str_array(e.get("tags")),
            ]
        }),
    )
}

// ---------------------------------------------------------------------------
// 2. `pobr catalog uniques`
// ---------------------------------------------------------------------------

pub fn catalog_uniques(q: &CatalogQuery, format: OutputFormat) -> Result<String, CliFailure> {
    let rt = RuntimeData::load(&q.resolve_opts, q.lang.as_deref())?;
    let raw = item_ops::unique_catalog_json(&rt.data, &rt.game)?;
    let entries: Vec<Value> = serde_json::from_str(&raw)?;
    let filtered = apply_limit(
        entries
            .into_iter()
            .filter(|e| {
                let name = e.get("name").and_then(Value::as_str).unwrap_or("");
                let cat = e.get("item_type").and_then(Value::as_str).unwrap_or("");
                let base = unique_base_names(e);
                matches_search(q.search.as_deref(), &[name, &base, cat])
            })
            .collect(),
        q.limit,
    );
    if format.is_json() {
        return format.format_json(&filtered);
    }
    render_rows(
        format,
        &["id", "name", "base", "category"],
        filtered.iter().map(|e| {
            vec![
                u64_field(e, "id"),
                str_field(e, "name"),
                unique_base_names(e),
                str_field(e, "item_type"),
            ]
        }),
    )
}

fn unique_base_names(entry: &Value) -> String {
    entry
        .get("bases")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|b| b.get("name").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join("; ")
        })
        .unwrap_or_default()
}

// ---------------------------------------------------------------------------
// 3. `pobr catalog runes`
// ---------------------------------------------------------------------------

pub fn catalog_runes(q: &CatalogQuery, format: OutputFormat) -> Result<String, CliFailure> {
    let rt = RuntimeData::load(&q.resolve_opts, q.lang.as_deref())?;
    let raw = item_ops::rune_catalog_json("", |t| rt.localize_input(t), &rt.data, &rt.game)?;
    let entries: Vec<Value> = serde_json::from_str(&raw)?;
    let filtered = apply_limit(
        entries
            .into_iter()
            .filter(|e| {
                let name = e.get("name").and_then(Value::as_str).unwrap_or("");
                let zh = e.get("name_zh_cn").and_then(Value::as_str).unwrap_or("");
                let kind = e.get("kind").and_then(Value::as_str).unwrap_or("");
                matches_search(q.search.as_deref(), &[name, zh, kind])
            })
            .collect(),
        q.limit,
    );
    if format.is_json() {
        return format.format_json(&filtered);
    }
    render_rows(
        format,
        &["name", "name_zh_cn", "kind", "required_level", "limit"],
        filtered.iter().map(|e| {
            vec![
                str_field(e, "name"),
                str_field(e, "name_zh_cn"),
                str_field(e, "kind"),
                u64_field(e, "required_level"),
                u64_field(e, "limit"),
            ]
        }),
    )
}

// ---------------------------------------------------------------------------
// 4. `pobr catalog bases` (all base items or `--jewels` via `jewel_bases_json`)
// ---------------------------------------------------------------------------

pub fn catalog_bases(
    q: &CatalogQuery,
    only_jewels: bool,
    item_class_filter: Option<&str>,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    let game = RuntimeData::load_game_only(&q.resolve_opts)?;
    if only_jewels {
        let raw = web_data::jewel_bases_json(&game)?;
        let entries: Vec<Value> = serde_json::from_str(&raw)?;
        let filtered = apply_limit(
            entries
                .into_iter()
                .filter(|e| {
                    let name = e.get("name").and_then(Value::as_str).unwrap_or("");
                    let tags = join_str_array(e.get("tags"));
                    matches_search(q.search.as_deref(), &[name, &tags])
                })
                .collect(),
            q.limit,
        );
        if format.is_json() {
            return format.format_json(&filtered);
        }
        return render_rows(
            format,
            &["name", "item_class", "drop_level", "tags"],
            filtered.iter().map(|e| {
                vec![
                    str_field(e, "name"),
                    "Jewel".to_string(),
                    u64_field(e, "drop_level"),
                    join_str_array(e.get("tags")),
                ]
            }),
        );
    }

    let bases = game.base_items()?;
    let class_needle = item_class_filter.map(|c| c.trim().to_ascii_lowercase());
    let filtered = apply_limit(
        bases
            .into_iter()
            .filter(|b| {
                if let Some(ref cls) = class_needle
                    && !b.item_class.to_ascii_lowercase().contains(cls.as_str())
                {
                    return false;
                }
                let tags = b.tags.join("; ");
                matches_search(q.search.as_deref(), &[&b.id, &b.name, &b.item_class, &tags])
            })
            .collect(),
        q.limit,
    );
    if format.is_json() {
        return format.format_json(&filtered);
    }
    render_rows(
        format,
        &["id", "name", "item_class", "drop_level", "tags"],
        filtered.iter().map(|b| {
            vec![
                b.id.clone(),
                b.name.clone(),
                b.item_class.clone(),
                b.drop_level.to_string(),
                b.tags.join("; "),
            ]
        }),
    )
}

// ---------------------------------------------------------------------------
// 5. `pobr catalog crafting`
// ---------------------------------------------------------------------------

pub fn catalog_crafting(
    q: &CatalogQuery,
    kind: &str,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    let rt = RuntimeData::load(&q.resolve_opts, q.lang.as_deref())?;
    let raw =
        web_data::localized_item_crafting_catalog_json(&rt.game, &mut rt.web_cache.borrow_mut())?;
    let val: Value = serde_json::from_str(&raw)?;
    let section = kind.trim().to_ascii_lowercase();
    if !matches!(section.as_str(), "mods" | "bases") {
        return Err(CliFailure::bad_request(format!(
            "unknown crafting --kind {kind:?}; expected `mods` or `bases`"
        )));
    }

    let items = val
        .get(&section)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let filtered = apply_limit(
        items
            .into_iter()
            .filter(|e| {
                let id = e.get("id").and_then(Value::as_str).unwrap_or("");
                let name = e.get("name").and_then(Value::as_str).unwrap_or("");
                let group = e.get("group").and_then(Value::as_str).unwrap_or("");
                let item_class = e.get("item_class").and_then(Value::as_str).unwrap_or("");
                let lines = join_str_array(e.get("lines"));
                matches_search(q.search.as_deref(), &[id, name, group, item_class, &lines])
            })
            .collect(),
        q.limit,
    );

    if format.is_json() {
        return format.format_json(&json!({
            "kind": section,
            "entries": filtered,
        }));
    }

    if section == "bases" {
        render_rows(
            format,
            &["id", "name", "item_class", "drop_level", "tags"],
            filtered.iter().map(|e| {
                vec![
                    str_field(e, "id"),
                    str_field(e, "name"),
                    str_field(e, "item_class"),
                    u64_field(e, "drop_level"),
                    join_str_array(e.get("tags")),
                ]
            }),
        )
    } else {
        render_rows(
            format,
            &["id", "kind", "group", "domain", "level", "lines"],
            filtered.iter().map(|e| {
                vec![
                    str_field(e, "id"),
                    str_field(e, "kind"),
                    str_field(e, "group"),
                    u64_field(e, "domain"),
                    u64_field(e, "level"),
                    join_str_array(e.get("lines")),
                ]
            }),
        )
    }
}

// ---------------------------------------------------------------------------
// 6. `pobr catalog minions`
// ---------------------------------------------------------------------------

pub fn catalog_minions(q: &CatalogQuery, format: OutputFormat) -> Result<String, CliFailure> {
    let rt = RuntimeData::load(&q.resolve_opts, q.lang.as_deref())?;
    let raw = catalog::minion_catalog_json(|| Ok(Rc::clone(&rt.data)))?;
    let val: Value = serde_json::from_str(&raw)?;
    let monsters = val
        .get("monsters")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let filtered = apply_limit(
        monsters
            .into_iter()
            .filter(|m| {
                let id = m.get("id").and_then(Value::as_str).unwrap_or("");
                let name = m.get("name").and_then(Value::as_str).unwrap_or("");
                matches_search(q.search.as_deref(), &[id, name])
            })
            .collect(),
        q.limit,
    );
    if format.is_json() {
        return format.format_json(&json!({
            "monsters": filtered,
            "summoners": val.get("summoners").cloned().unwrap_or_else(|| json!([])),
        }));
    }
    render_rows(
        format,
        &["id", "name", "beast", "spectre", "skills"],
        filtered.iter().map(|m| {
            let skills = m
                .get("skills")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|s| {
                            s.get("name")
                                .and_then(Value::as_str)
                                .or_else(|| s.get("skill_id").and_then(Value::as_str))
                        })
                        .collect::<Vec<_>>()
                        .join("; ")
                })
                .unwrap_or_default();
            vec![
                str_field(m, "id"),
                str_field(m, "name"),
                bool_field(m, "beast"),
                bool_field(m, "spectre"),
                skills,
            ]
        }),
    )
}

// ---------------------------------------------------------------------------
// 7. `pobr catalog display-stats` (static, zero game data required)
// ---------------------------------------------------------------------------

pub fn catalog_display_stats(
    search: Option<&str>,
    limit: usize,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    let raw = catalog::display_catalog_json()?;
    let entries: Vec<Value> = serde_json::from_str(&raw)?;
    let filtered = apply_limit(
        entries
            .into_iter()
            .filter(|e| {
                let id = e.get("id").and_then(Value::as_str).unwrap_or("");
                let cat = e.get("category").and_then(Value::as_str).unwrap_or("");
                let vt = e.get("value_type").and_then(Value::as_str).unwrap_or("");
                matches_search(search, &[id, cat, vt])
            })
            .collect(),
        limit,
    );
    if format.is_json() {
        return format.format_json(&filtered);
    }
    render_rows(
        format,
        &["id", "category", "value_type", "higher_is_better"],
        filtered.iter().map(|e| {
            let hib = match e.get("higher_is_better").and_then(Value::as_bool) {
                Some(true) => "true",
                Some(false) => "false",
                None => "",
            };
            vec![
                str_field(e, "id"),
                str_field(e, "category"),
                str_field(e, "value_type"),
                hib.to_string(),
            ]
        }),
    )
}

// ---------------------------------------------------------------------------
// 8. `pobr catalog classes`
// ---------------------------------------------------------------------------

pub fn catalog_classes(q: &CatalogQuery, format: OutputFormat) -> Result<String, CliFailure> {
    let rt = RuntimeData::load(&q.resolve_opts, q.lang.as_deref())?;
    let meta_raw = web_data::passive_tree_meta_json(&rt.game)?;
    let names_raw = web_data::class_names_json(&rt.game, &mut rt.web_cache.borrow_mut())?;
    let mut meta: Value = serde_json::from_str(&meta_raw)?;
    let names: Value = serde_json::from_str(&names_raw)?;

    let cls_zh = names.get("classes").and_then(Value::as_object);
    let asc_zh = names.get("ascendancies").and_then(Value::as_object);

    if format.is_json() {
        if (q.search.is_some() || q.limit > 0)
            && let Some(classes) = meta.get_mut("classes").and_then(Value::as_array_mut)
        {
            let mut filtered_classes = Vec::new();
            for mut c in std::mem::take(classes) {
                let cname = c
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let cid = c
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or(&cname)
                    .to_string();
                let zh = cls_zh
                    .and_then(|m| m.get(&cname))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let class_match = matches_search(q.search.as_deref(), &["class", &cid, &cname, zh]);
                let mut matching_ascs = Vec::new();
                if let Some(ascs) = c.get("ascendancies").and_then(Value::as_array) {
                    for a in ascs {
                        let aname = a.get("name").and_then(Value::as_str).unwrap_or("");
                        let aid = a.get("id").and_then(Value::as_str).unwrap_or(aname);
                        let azh = asc_zh
                            .and_then(|m| m.get(aname))
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        if class_match
                            || matches_search(
                                q.search.as_deref(),
                                &["ascendancy", aid, aname, &cname, azh],
                            )
                        {
                            matching_ascs.push(a.clone());
                        }
                    }
                }
                if class_match || !matching_ascs.is_empty() {
                    if q.search.is_some()
                        && let Some(obj) = c.as_object_mut()
                    {
                        obj.insert("ascendancies".to_string(), Value::Array(matching_ascs));
                    }
                    filtered_classes.push(c);
                }
            }
            *classes = apply_limit(filtered_classes, q.limit);
        }
        return format.format_json(&json!({
            "meta": meta,
            "names": names,
        }));
    }
    let mut rows: Vec<Vec<String>> = Vec::new();

    if let Some(classes) = meta.get("classes").and_then(Value::as_array) {
        for c in classes {
            let cname = c.get("name").and_then(Value::as_str).unwrap_or("");
            let cid = c.get("id").and_then(Value::as_str).unwrap_or(cname);
            let zh = cls_zh
                .and_then(|m| m.get(cname))
                .and_then(Value::as_str)
                .unwrap_or("");
            if matches_search(q.search.as_deref(), &["class", cid, cname, zh]) {
                rows.push(vec![
                    "class".to_string(),
                    cid.to_string(),
                    cname.to_string(),
                    String::new(),
                    zh.to_string(),
                ]);
            }
            if let Some(ascs) = c.get("ascendancies").and_then(Value::as_array) {
                for a in ascs {
                    let aname = a.get("name").and_then(Value::as_str).unwrap_or("");
                    let aid = a.get("id").and_then(Value::as_str).unwrap_or(aname);
                    let azh = asc_zh
                        .and_then(|m| m.get(aname))
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    if matches_search(q.search.as_deref(), &["ascendancy", aid, aname, cname, azh])
                    {
                        rows.push(vec![
                            "ascendancy".to_string(),
                            aid.to_string(),
                            aname.to_string(),
                            cname.to_string(),
                            azh.to_string(),
                        ]);
                    }
                }
            }
        }
    }
    rows = apply_limit(rows, q.limit);
    render_rows(
        format,
        &["kind", "id", "name", "parent_class", "name_zh_cn"],
        rows,
    )
}

// ---------------------------------------------------------------------------
// 9. `pobr catalog enemies`
// ---------------------------------------------------------------------------

pub fn catalog_enemies(q: &CatalogQuery, format: OutputFormat) -> Result<String, CliFailure> {
    let game = RuntimeData::load_game_only(&q.resolve_opts)?;
    let raw = web_data::enemy_presets_json(&game)?;
    let mut val: Value = serde_json::from_str(&raw)?;
    let tiers = val
        .get("tiers")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let filtered = apply_limit(
        tiers
            .into_iter()
            .filter(|t| {
                let id = t.get("id").and_then(Value::as_str).unwrap_or("");
                let label = t.get("label").and_then(Value::as_str).unwrap_or("");
                matches_search(q.search.as_deref(), &[id, label])
            })
            .collect(),
        q.limit,
    );
    if format.is_json() {
        if let Some(obj) = val.as_object_mut() {
            obj.insert("tiers".to_string(), Value::Array(filtered));
        }
        return format.format_json(&val);
    }
    render_rows(
        format,
        &[
            "id",
            "label",
            "default",
            "min_level",
            "elem_res",
            "chaos_res",
            "pen",
            "conditions",
        ],
        filtered.iter().map(|t| {
            vec![
                str_field(t, "id"),
                str_field(t, "label"),
                bool_field(t, "is_default"),
                u64_field(t, "min_level"),
                num_field(t, "elemental_resist_bonus"),
                num_field(t, "chaos_resist_bonus"),
                num_field(t, "pen"),
                join_str_array(t.get("conditions")),
            ]
        }),
    )
}

// ---------------------------------------------------------------------------
// 10. `pobr catalog gem-descriptions`
// ---------------------------------------------------------------------------

pub fn catalog_gem_descriptions(
    q: &CatalogQuery,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    let rt = RuntimeData::load(&q.resolve_opts, q.lang.as_deref())?;
    let raw = web_data::gem_descriptions_json(&rt.game, &rt.data, &mut rt.web_cache.borrow_mut())?;
    let mut val: Value = serde_json::from_str(&raw)?;
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut filtered_scopes = serde_json::Map::new();
    let mut emitted = 0usize;
    if let Some(scopes) = val.get("scopes").and_then(Value::as_object) {
        for (scope_name, entries) in scopes {
            let mut scope_out = serde_json::Map::new();
            if let Some(map) = entries.as_object() {
                for (id, desc_val) in map {
                    let desc = desc_val.as_str().unwrap_or("");
                    if matches_search(q.search.as_deref(), &[id, scope_name, desc])
                        && (q.limit == 0 || emitted < q.limit)
                    {
                        rows.push(vec![
                            id.clone(),
                            scope_name.clone(),
                            desc.replace('\n', " "),
                        ]);
                        scope_out.insert(id.clone(), desc_val.clone());
                        emitted += 1;
                    }
                }
            }
            if !scope_out.is_empty() || (q.search.is_none() && q.limit == 0) {
                filtered_scopes.insert(scope_name.clone(), Value::Object(scope_out));
            }
        }
    }
    if format.is_json() {
        if (q.search.is_some() || q.limit > 0)
            && let Some(obj) = val.as_object_mut()
        {
            obj.insert("scopes".to_string(), Value::Object(filtered_scopes));
        }
        return format.format_json(&val);
    }
    render_rows(format, &["skill_id", "scope", "description"], rows)
}

// ---------------------------------------------------------------------------
// 11. `pobr catalog trade`
// ---------------------------------------------------------------------------

pub fn catalog_trade(
    q: &CatalogQuery,
    section: &str,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    let game = RuntimeData::load_game_only(&q.resolve_opts)?;
    let raw = web_data::trade_catalog_json(&game)?;
    let val: Value = serde_json::from_str(&raw)?;
    let key = match section.trim().to_ascii_lowercase().as_str() {
        "mods" => "mods",
        "bases" => "bases",
        "gems" => "gems",
        "search-mods" | "search_mods" => "search_mods",
        other => {
            return Err(CliFailure::bad_request(format!(
                "unknown trade catalog --section {other:?}; expected mods, bases, gems, or search-mods"
            )));
        }
    };
    let entries = val
        .get(key)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let filtered = apply_limit(
        entries
            .into_iter()
            .filter(|e| {
                let id = e
                    .get("id")
                    .or_else(|| e.get("skill_id"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let name = e
                    .get("name")
                    .or_else(|| e.get("group"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let lines = join_str_array(e.get("lines"));
                let desc = e.get("description").and_then(Value::as_str).unwrap_or("");
                matches_search(q.search.as_deref(), &[id, name, &lines, desc])
            })
            .collect(),
        q.limit,
    );
    if format.is_json() {
        return format.format_json(&json!({
            "section": key,
            "entries": filtered,
        }));
    }
    render_rows(
        format,
        &["section", "id", "label", "extra"],
        filtered.iter().map(|e| {
            let id = e
                .get("id")
                .or_else(|| e.get("skill_id"))
                .or_else(|| e.get("name"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let label = match key {
                "mods" | "search_mods" => join_str_array(e.get("lines")),
                _ => str_field(e, "name"),
            };
            let extra = match key {
                "mods" => format!("{} lvl={}", str_field(e, "kind"), u64_field(e, "level")),
                "search_mods" => join_str_array(e.get("categories")),
                "gems" => format!("support={}", bool_field(e, "is_support")),
                "bases" => str_field(e, "domain"),
                _ => String::new(),
            };
            vec![key.to_string(), id, label, extra]
        }),
    )
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn str_field(v: &Value, key: &str) -> String {
    v.get(key).and_then(Value::as_str).unwrap_or("").to_string()
}

fn bool_field(v: &Value, key: &str) -> String {
    v.get(key)
        .and_then(Value::as_bool)
        .map(|b| b.to_string())
        .unwrap_or_default()
}

fn u64_field(v: &Value, key: &str) -> String {
    v.get(key)
        .and_then(Value::as_u64)
        .map(|n| n.to_string())
        .unwrap_or_default()
}

fn num_field(v: &Value, key: &str) -> String {
    v.get(key)
        .and_then(Value::as_f64)
        .map(crate::runtime::fmt_num)
        .unwrap_or_default()
}

fn join_str_array(v: Option<&Value>) -> String {
    v.and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join("; ")
        })
        .unwrap_or_default()
}

fn render_rows<I>(format: OutputFormat, headers: &[&str], rows: I) -> Result<String, CliFailure>
where
    I: IntoIterator<Item = Vec<String>>,
{
    match format {
        OutputFormat::Auto | OutputFormat::Csv => {
            let mut csv = CsvBuilder::new(headers);
            for row in rows {
                csv.row(row.iter().map(String::as_str));
            }
            Ok(csv.finish())
        }
        OutputFormat::Text => {
            let mut s = String::new();
            for row in rows {
                let _ = writeln!(s, "{}", row.join(" | "));
            }
            Ok(s)
        }
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
    }
}
