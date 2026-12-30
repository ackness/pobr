//! Persistent NDJSON `pobr serve --stdio` server isomorphic to `pobr-wasm`.

use std::io::{self, BufRead, Read, Write};

use pobr_core::{
    BuildDocument, BuildMeta, BuildPatch, BuildSpec, LocaleCode, MetricId, SessionStore, SlotKind,
    decode_build_code, export_build_code, export_planner_file, import_planner_file,
    import_wegame_json,
};
use pobr_planner::tree::{TreeRequest, TreeScope, plan_tree};
use pobr_planner::{
    CatalogKind, CatalogQuery, SupportCandidate, apply_patches, diagnose_build, diff_builds,
    inspect_build, rank_base_items, rank_passives, rank_supports, search_catalog, skill_detail,
    what_if,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{CliErr, MAX_STDIO_LINE_BYTES, eval, read_data};

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum StdioReq {
    LoadPack {
        path: String,
    },
    LoadLocalePack {
        path: String,
    },
    OpenSession {
        build: Box<BuildSpec>,
    },
    ApplyPatch {
        session_id: u32,
        patch: BuildPatch,
    },
    Eval {
        session_id: u32,
        metrics: Vec<MetricId>,
        #[serde(default)]
        sources: bool,
    },
    EvalBatch {
        session_id: u32,
        patches: Vec<Vec<BuildPatch>>,
        metrics: Vec<MetricId>,
    },
    WhatIf {
        session_id: u32,
        patches: Vec<BuildPatch>,
        metrics: Vec<MetricId>,
    },
    Inspect {
        session_id: u32,
        #[serde(default)]
        meta: Option<Box<BuildMeta>>,
        #[serde(default)]
        locale: Option<String>,
    },
    Diagnose {
        session_id: u32,
        #[serde(default)]
        meta: Option<Box<BuildMeta>>,
        #[serde(default)]
        locale: Option<String>,
        #[serde(default)]
        deep: bool,
    },
    Diff {
        base_session_id: u32,
        target_session_id: u32,
        #[serde(default)]
        metrics: Vec<MetricId>,
    },
    ApplyPatches {
        session_id: u32,
        patches: Vec<BuildPatch>,
        #[serde(default)]
        metrics: Vec<MetricId>,
    },
    Catalog {
        kind: CatalogKind,
        #[serde(default)]
        query: CatalogQuery,
        #[serde(default)]
        locale: Option<String>,
    },
    SkillDetail {
        effect_id: String,
        #[serde(default)]
        set_index: u8,
        #[serde(default)]
        levels: Vec<u16>,
        #[serde(default)]
        locale: Option<String>,
    },
    PlanSupports(PlanRequest<SupportCandidate>),
    PlanTree {
        session_id: u32,
        request: Box<TreeRequest>,
    },
    PlanPassives(PlanRequest<u32>),
    PlanBaseItems {
        session_id: u32,
        slot: SlotKind,
        candidates: Vec<String>,
        metric: MetricId,
        top_k: usize,
    },
    DecodeItem {
        text: String,
        locale: LocaleCode,
        slot: SlotKind,
    },
    DecodeCode {
        code: String,
    },
    ImportBuildCode {
        code: String,
    },
    ExportBuildCode(Box<BuildDocument>),
    ImportPlannerFile {
        json: String,
    },
    ExportPlannerFile(Box<BuildDocument>),
    ImportWegame {
        json: String,
    },
    CloseSession {
        session_id: u32,
    },
}

#[derive(Deserialize)]
struct PlanRequest<T> {
    session_id: u32,
    candidates: Vec<T>,
    metric: MetricId,
    top_k: usize,
}

fn value(result: impl Serialize) -> Result<Value, String> {
    serde_json::to_value(result).map_err(|e| e.to_string())
}

pub(super) fn cmd_serve(mut state: SessionStore) -> Result<(), CliErr> {
    let mut reader = io::stdin().lock();
    let mut stdout = io::stdout().lock();
    let mut raw = Vec::new();
    loop {
        raw.clear();
        let n = reader
            .by_ref()
            .take(MAX_STDIO_LINE_BYTES as u64 + 1)
            .read_until(b'\n', &mut raw)?;
        if n == 0 {
            return Ok(());
        }
        let result = if n > MAX_STDIO_LINE_BYTES {
            // Drain only the current frame. The extra byte can already be its newline.
            if !raw.ends_with(b"\n") {
                reader.skip_until(b'\n')?;
            }
            Err(format!("request exceeds {MAX_STDIO_LINE_BYTES} bytes"))
        } else if raw.iter().all(u8::is_ascii_whitespace) {
            continue;
        } else {
            handle_stdio_line(&raw, &mut state)
        };
        let mut reply = json!({"ok": result.is_ok()});
        match result {
            Ok(value) => reply["result"] = value,
            Err(error) => reply["error"] = Value::String(error),
        }
        writeln!(stdout, "{reply}")?;
        stdout.flush()?;
    }
}

fn handle_stdio_line(line: &[u8], state: &mut SessionStore) -> Result<Value, String> {
    use StdioReq::*;

    let req = serde_json::from_slice(line).map_err(|e| format!("bad request json: {e}"))?;
    match req {
        LoadPack { path } => value(state.load_pack(&read_data(path)?)?),
        LoadLocalePack { path } => value(state.load_locale(&read_data(path)?)?),
        OpenSession { build } => Ok(json!({"session_id": state.open(*build)?})),
        ApplyPatch { session_id, patch } => {
            state.apply(session_id, &patch)?;
            Ok(json!({"applied": true}))
        }
        Eval {
            session_id,
            metrics,
            sources,
        } => value(eval(state.get(session_id)?, &metrics, sources)),
        EvalBatch {
            session_id,
            patches,
            metrics,
        } => value(state.get(session_id)?.eval_batch(&patches, &metrics)?),
        WhatIf {
            session_id,
            patches,
            metrics,
        } => value(what_if(state.get(session_id)?, &patches, &metrics)),
        Inspect {
            session_id,
            meta,
            locale,
        } => value(inspect_build(
            state.get(session_id)?,
            meta.as_deref(),
            locale.as_deref().and_then(|l| state.locale(l)),
        )),
        Diagnose {
            session_id,
            meta,
            locale,
            deep,
        } => value(diagnose_build(
            state.get(session_id)?,
            meta.as_deref(),
            locale.as_deref().and_then(|l| state.locale(l)),
            deep,
        )),
        Diff {
            base_session_id,
            target_session_id,
            metrics,
        } => value(diff_builds(
            state.get(base_session_id)?,
            None,
            state.get(target_session_id)?,
            None,
            &metrics,
        )),
        ApplyPatches {
            session_id,
            patches,
            metrics,
        } => value(apply_patches(state.get(session_id)?, &patches, &metrics)),
        Catalog {
            kind,
            query,
            locale,
        } => value(search_catalog(
            state.pack()?,
            locale.as_deref().and_then(|l| state.locale(l)),
            kind,
            &query,
        )),
        SkillDetail {
            effect_id,
            set_index,
            levels,
            locale,
        } => value(skill_detail(
            state.pack()?,
            locale.as_deref().and_then(|l| state.locale(l)),
            &effect_id,
            set_index,
            &levels,
        )?),
        PlanSupports(plan) => value(rank_supports(
            state.get(plan.session_id)?,
            &plan.candidates,
            plan.metric,
            plan.top_k,
        )),
        PlanTree {
            session_id,
            mut request,
        } => {
            let session = state.get(session_id)?;
            if request.scope.is_empty() {
                request.scope = TreeScope::infer_from_session(session, None)?;
            }
            value(plan_tree(session, *request)?)
        }
        PlanPassives(plan) => value(rank_passives(
            state.get(plan.session_id)?,
            &plan.candidates,
            plan.metric,
            plan.top_k,
        )),
        PlanBaseItems {
            session_id,
            slot,
            candidates,
            metric,
            top_k,
        } => value(rank_base_items(
            state.get(session_id)?,
            slot,
            &candidates,
            metric,
            top_k,
        )),
        DecodeItem { text, locale, slot } => {
            value(state.decoder()?.decode_block(&text, locale, slot)?)
        }
        DecodeCode { code } => value(decode_build_code(&code)?),
        ImportBuildCode { code } => value(state.import_code(&code)?),
        ExportBuildCode(doc) => {
            export_build_code(*doc, state.pack()?, state.locale("en"), state.decoder()?)
                .map(Value::String)
        }
        ImportPlannerFile { json } => value(import_planner_file(
            &json,
            state.pack()?,
            state.locale("en"),
        )?),
        ExportPlannerFile(doc) => value(export_planner_file(
            *doc,
            state.pack()?,
            state.locale("en"),
        )?),
        ImportWegame { json } => value(import_wegame_json(
            &json,
            state.pack()?,
            state.locale("zh-CN"),
            state.decoder()?,
        )?),
        CloseSession { session_id } => Ok(json!({"closed": state.close(session_id)})),
    }
}
