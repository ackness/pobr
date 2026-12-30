//! Extended one-shot commands: `inspect`, `diagnose`, `diff`, `catalog`, `apply`, `plan tree`,
//! and document import/export.

use std::fmt::Write;

use pobr_core::{
    BuildDocument, BuildMeta, BuildSpec, LocaleCode, LocalePack, SessionStore, export_build_code,
    export_planner_file, import_planner_file,
};
use pobr_planner::tree::{TreeAction, TreeRequest, TreeResult, TreeScope, plan_tree};
use pobr_planner::{
    CatalogKind, CatalogQuery, apply_patches, diagnose_build, diff_builds, inspect_build,
    search_catalog, skill_detail,
};
use serde_json::{Value, json};

use crate::args::Options;
use crate::format::{OutputFormat, render_csv};
use crate::{
    CliErr, bad_request, data_error, decode_error, load_patches, load_payload, load_store,
    metric_name,
};

fn parse_build_or_doc(raw: &str) -> Result<(BuildSpec, Option<BuildMeta>), CliErr> {
    let value: Value =
        serde_json::from_str(raw).map_err(|e| decode_error(format!("invalid build json: {e}")))?;
    if value
        .as_object()
        .is_some_and(|obj| obj.contains_key("build"))
    {
        let doc: BuildDocument = serde_json::from_value(value)
            .map_err(|e| decode_error(format!("invalid build document json: {e}")))?;
        return Ok((doc.build, Some(doc.meta)));
    }
    let build: BuildSpec = serde_json::from_value(value)
        .map_err(|e| decode_error(format!("invalid build json: {e}")))?;
    Ok((build, None))
}

fn open_session(
    store: &mut SessionStore,
    spec: Option<&str>,
) -> Result<(u32, Option<BuildMeta>), CliErr> {
    let (build, meta) = match spec {
        Some(raw) => parse_build_or_doc(&load_payload(raw)?)?,
        None => (BuildSpec::default(), None),
    };
    let id = store.open(build).map_err(data_error)?;
    Ok((id, meta))
}

fn pick_locale(store: &SessionStore, lang: Option<LocaleCode>) -> Option<&LocalePack> {
    let code = match lang {
        Some(LocaleCode::En) => "en",
        Some(LocaleCode::ZhCn) => "zh-CN",
        Some(LocaleCode::ZhTw) => "zh-TW",
        None => {
            return store
                .locale("en")
                .or_else(|| store.locale("zh-CN"))
                .or_else(|| store.locale("zh-TW"));
        }
    };
    store.locale(code)
}

pub(super) fn cmd_inspect(g: &Options) -> Result<(), CliErr> {
    let mut store = load_store(g)?;
    let (id, meta) = open_session(&mut store, g.build)?;
    let session = store.get(id).map_err(data_error)?;
    let report = inspect_build(session, meta.as_ref(), pick_locale(&store, g.lang));
    g.emit(&report, || {
        let mut out = format!(
            "complete: {}\nclass: {}\nlevel: {}\npassives: {}\ngear: {}\nunsupported: {}\n",
            report.complete,
            report.character.class_name,
            report.character.level,
            report.passives.total_allocated,
            report.gear.len(),
            report.coverage.unsupported_count
        );
        if let Some(asc) = &report.character.ascendancy {
            writeln!(out, "ascendancy: {asc}").unwrap();
        }
        if let Some(skill) = &report.skills.main_skill_name {
            writeln!(
                out,
                "main_skill: {skill} Lv.{}",
                report.skills.main_skill_level.unwrap_or(1)
            )
            .unwrap();
        }
        for (&metric, value) in &report.metrics {
            writeln!(out, "{}: {value:.2}", metric_name(metric)).unwrap();
        }
        out
    })
}

pub(super) fn cmd_diagnose(g: &Options) -> Result<(), CliErr> {
    let mut store = load_store(g)?;
    let (id, meta) = open_session(&mut store, g.build)?;
    let session = store.get(id).map_err(data_error)?;
    let report = diagnose_build(session, meta.as_ref(), pick_locale(&store, g.lang), g.deep);
    g.emit(&report, || {
        let mut out = format!(
            "complete: {}\nprimary_metric: {}\nfindings: {}\n",
            report.complete,
            metric_name(report.primary_damage_metric),
            report.findings.len()
        );
        for f in &report.findings {
            writeln!(out, "- [{:?}] {}", f.severity, f.code).unwrap();
        }
        out
    })
}

pub(super) fn cmd_diff(g: &Options) -> Result<(), CliErr> {
    let other_spec = g
        .other
        .ok_or_else(|| bad_request("missing --other <@file|json|->"))?;
    if g.build == Some("-") && other_spec == "-" {
        return Err(bad_request("stdin can supply only one payload"));
    }
    let mut store = load_store(g)?;
    let (base_id, base_meta) = open_session(&mut store, g.build)?;
    let (other_id, other_meta) = open_session(&mut store, Some(other_spec))?;
    let base = store.get(base_id).map_err(data_error)?;
    let other = store.get(other_id).map_err(data_error)?;
    let metrics = g.metrics.as_deref().unwrap_or(&[]);
    let report = diff_builds(
        base,
        base_meta.as_ref(),
        other,
        other_meta.as_ref(),
        metrics,
    );
    g.emit(&report, || {
        let rows = report.deltas.iter().map(|d| {
            [
                metric_name(d.metric),
                format!("{:.4}", d.before),
                format!("{:.4}", d.after),
                format!("{:+.4}", d.delta),
                format!("{:+.2}%", d.pct_change),
                report.base_complete.to_string(),
                report.target_complete.to_string(),
                report.base_unsupported_count.to_string(),
                report.target_unsupported_count.to_string(),
            ]
        });
        render_csv(
            [
                "metric",
                "base",
                "target",
                "delta",
                "pct",
                "base_complete",
                "target_complete",
                "base_unsupported",
                "target_unsupported",
            ],
            rows,
        )
    })
}

pub(super) fn cmd_apply(g: &Options) -> Result<(), CliErr> {
    let patches = load_patches(g)?;
    let mut store = load_store(g)?;
    let (id, _) = open_session(&mut store, g.build)?;
    let session = store.get(id).map_err(data_error)?;
    let metrics = g.metrics.as_deref().unwrap_or(&[]);
    let report = apply_patches(session, &patches, metrics);
    g.emit_json(&report)
}

pub(super) fn cmd_catalog(g: &Options) -> Result<(), CliErr> {
    let kind_str = g.operand.unwrap_or_default();
    let store = load_store(g)?;
    let pack = store.pack().map_err(data_error)?;
    let locale = pick_locale(&store, g.lang);
    if kind_str == "skill" {
        let effect = g.operand2.ok_or_else(|| {
            bad_request("usage: pobr catalog skill <effect_id> [--set-index N] [--levels 1,20]")
        })?;
        let report = skill_detail(pack, locale, effect, g.set_index.unwrap_or(0), &g.levels)
            .map_err(bad_request)?;
        if g.format == OutputFormat::Csv {
            let rows = report.levels.iter().map(|lv| {
                [
                    lv.level.to_string(),
                    lv.base_mana_cost.to_string(),
                    lv.cost_multiplier.to_string(),
                    lv.cast_time_ms.to_string(),
                    lv.attack_multiplier
                        .map_or_else(String::new, |v| format!("{v:.4}")),
                    lv.spell_crit_chance_pct
                        .map_or_else(String::new, |v| format!("{v:.2}")),
                ]
            });
            return g.emit(&report, || {
                render_csv(
                    [
                        "level",
                        "mana_cost",
                        "cost_mult",
                        "cast_ms",
                        "atk_mult",
                        "spell_crit",
                    ],
                    rows,
                )
            });
        }
        return g.emit_json(&report);
    }

    let kind = match kind_str {
        "skills" => CatalogKind::Skills,
        "supports" => CatalogKind::Supports,
        "passives" => CatalogKind::Passives,
        "bases" => CatalogKind::Bases,
        _ => {
            return Err(bad_request(
                "usage: pobr catalog <skills|supports|passives|bases|skill> [--q <text>] [--tags a,b] [--top N]",
            ));
        }
    };
    let req = CatalogQuery {
        kind: Some(kind),
        query: g.query.unwrap_or_default().to_owned(),
        tags: g.tags.iter().map(|&s| s.to_owned()).collect(),
        slot: g.slot,
        limit: g.top,
    };
    let page = search_catalog(pack, locale, kind, &req);
    g.emit(&page, || {
        let rows = page
            .items
            .iter()
            .map(|item| [item.id.clone(), item.name.clone(), item.tags.join("|")]);
        render_csv(["id", "name", "tags"], rows)
    })
}

pub(super) fn cmd_plan_tree(g: &Options) -> Result<(), CliErr> {
    let mut parsed_req = if let Some(raw_req) = g.request {
        Some(
            serde_json::from_str::<TreeRequest>(&load_payload(raw_req)?)
                .map_err(|e| decode_error(format!("invalid tree request json: {e}")))?,
        )
    } else {
        None
    };

    let action_from_args = if parsed_req.is_none() {
        let mode = g.operand2.unwrap_or_default();
        Some(match mode {
            "paths" => TreeAction::Paths,
            "power" => TreeAction::Power {
                metric: g.metric(),
                include_small: g.include_small,
            },
            "refund" => TreeAction::Refund { metric: g.metric() },
            "route" => TreeAction::Route {
                metric: g.metric(),
                budget: g.budget.unwrap_or(5),
                reallocate: g.reallocate,
            },
            _ => {
                return Err(bad_request(
                    "usage: pobr plan tree <paths|power|refund|route> -b <@build> [--metric ...] [--budget N] [--request <@req.json>]",
                ));
            }
        })
    } else {
        None
    };

    let active_action = parsed_req
        .as_ref()
        .map(|r| &r.action)
        .or(action_from_args.as_ref());
    if g.format == crate::format::OutputFormat::Csv
        && !matches!(
            active_action,
            Some(TreeAction::Power { .. } | TreeAction::Refund { .. })
        )
    {
        return Err(bad_request(
            "CSV for plan tree requires power or refund mode",
        ));
    }

    let mut store = load_store(g)?;
    let (id, meta) = open_session(&mut store, g.build)?;
    let session = store.get(id).map_err(data_error)?;
    let req = if let Some(mut parsed) = parsed_req.take() {
        parsed
            .scope
            .fill_missing_from_session(session, meta.as_ref().map(|m| &m.weapon_set_nodes))
            .map_err(data_error)?;
        parsed
    } else {
        let mut scope = TreeScope::default();
        scope
            .fill_missing_from_session(session, meta.as_ref().map(|m| &m.weapon_set_nodes))
            .map_err(data_error)?;
        TreeRequest {
            scope,
            action: action_from_args.unwrap(),
        }
    };

    let result = plan_tree(session, req).map_err(bad_request)?;
    let top_k = g.top.unwrap_or(15);
    g.emit(&result, || match &result {
        TreeResult::Paths { paths, bridges } => {
            format!("reachable: {}\nbridges: {}\n", paths.len(), bridges.len())
        }
        TreeResult::Power { rows } | TreeResult::Refund { rows } => {
            let iter = rows.iter().take(top_k).map(|r| {
                [
                    r.ids
                        .iter()
                        .map(u32::to_string)
                        .collect::<Vec<_>>()
                        .join("+"),
                    format!("{:+.4}", r.delta),
                    format!("{:+.4}", r.per_point),
                    format!("{:+.2}%", r.pct_change),
                    r.complete.to_string(),
                ]
            });
            render_csv(["ids", "delta", "per_point", "pct", "complete"], iter)
        }
        TreeResult::Route(route) => format!(
            "complete: {}\nadded: {:?}\nremoved: {:?}\nafter: {:.4}\ndelta: {:+.4} ({:+.2}%)\n",
            route.complete, route.added, route.removed, route.after, route.delta, route.pct_change
        ),
    })
}

pub(super) fn cmd_import_planner(g: &Options) -> Result<(), CliErr> {
    let spec = g
        .operand
        .ok_or_else(|| bad_request("usage: pobr import-planner <@file|-> [--document]"))?;
    let raw = load_payload(spec)?;
    let store = load_store(g)?;
    let imported = import_planner_file(&raw, store.pack().map_err(data_error)?, store.locale("en"))
        .map_err(decode_error)?;
    if g.document {
        let doc = BuildDocument {
            build: imported.imported.build,
            meta: imported.meta,
        };
        g.emit_json(&doc)
    } else {
        g.emit_json(&imported.imported.build)
    }
}

pub(super) fn cmd_export_doc(g: &Options) -> Result<(), CliErr> {
    let spec = g
        .operand
        .ok_or_else(|| bad_request(format!("usage: pobr {} <@doc.json|->", g.command)))?;
    let raw = load_payload(spec)?;
    let (build, meta) = parse_build_or_doc(&raw)?;
    let doc = BuildDocument {
        build,
        meta: meta.unwrap_or_default(),
    };
    let store = load_store(g)?;
    let pack = store.pack().map_err(data_error)?;
    let en = store.locale("en");
    if g.command == "export-code" {
        let code = export_build_code(doc, pack, en, store.decoder().map_err(data_error)?)
            .map_err(decode_error)?;
        return g.emit(&json!({ "code": code }), || format!("{code}\n"));
    }
    let exported = export_planner_file(doc, pack, en).map_err(decode_error)?;
    g.emit(&exported, || {
        for warning in &exported.warnings {
            eprintln!("warning: planner export omitted {warning}");
        }
        format!("{}\n", exported.json)
    })
}
