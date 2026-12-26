//! Persistent NDJSON `pobr serve --stdio` server isomorphic to `pobr-wasm`.

use std::io::{self, BufRead, Read, Write};
use std::path::Path;

use pobr_core::{
    BuildDocument, BuildPatch, BuildSpec, LocaleCode, MetricId, SessionStore, SlotKind,
    decode_build_code, export_build_code, export_planner_file, import_planner_file,
    import_wegame_json,
};
use pobr_planner::tree::{TreeRequest, plan_tree};
use pobr_planner::{SupportCandidate, rank_base_items, rank_passives, rank_supports, what_if};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{CliErr, MAX_STDIO_LINE_BYTES, data_error, eval, read_data};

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
    PlanSupports {
        session_id: u32,
        candidates: Vec<SupportCandidate>,
        metric: MetricId,
        top_k: usize,
    },
    PlanTree {
        session_id: u32,
        request: Box<TreeRequest>,
    },
    PlanPassives {
        session_id: u32,
        candidates: Vec<u32>,
        metric: MetricId,
        top_k: usize,
    },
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

fn value(result: impl Serialize) -> Result<Value, String> {
    serde_json::to_value(result).map_err(|e| e.to_string())
}

pub(super) fn cmd_serve(pack_path: Option<&Path>) -> Result<(), CliErr> {
    let mut state = SessionStore::default();
    if let Some(path) = pack_path {
        read_data(path)
            .and_then(|bytes| state.load_pack(&bytes))
            .map_err(data_error)?;
    }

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
        LoadPack { path } => value(state.load_pack(&read_data(Path::new(&path))?)?),
        LoadLocalePack { path } => value(state.load_locale(&read_data(Path::new(&path))?)?),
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
        PlanSupports {
            session_id,
            candidates,
            metric,
            top_k,
        } => value(rank_supports(
            state.get(session_id)?,
            &candidates,
            metric,
            top_k,
        )),
        PlanTree {
            session_id,
            request,
        } => value(plan_tree(state.get(session_id)?, *request)?),
        PlanPassives {
            session_id,
            candidates,
            metric,
            top_k,
        } => value(rank_passives(
            state.get(session_id)?,
            &candidates,
            metric,
            top_k,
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
