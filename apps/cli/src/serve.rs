//! Persistent NDJSON `pobr serve --stdio` server isomorphic to `pobr-wasm`.

use std::fs;
use std::io::{self, BufRead, Read, Write};
use std::path::{Path, PathBuf};

use pobr_core::{
    BuildDocument, BuildPatch, BuildSpec, LocaleCode, MetricId, SessionStore, SlotKind,
    decode_build_code, export_build_code, export_planner_file, import_planner_file,
    import_wegame_json,
};
use pobr_planner::tree::{TreeRequest, plan_tree};
use pobr_planner::{SupportCandidate, rank_base_items, rank_passives, rank_supports, what_if};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{CliErr, EXIT_DATA, MAX_STDIO_LINE_BYTES};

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

#[derive(Serialize)]
struct StdioResp {
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

fn read_data(path: &Path) -> Result<Vec<u8>, String> {
    fs::read(path).map_err(|e| format!("read {}: {e}", path.display()))
}

fn value(result: impl Serialize) -> Result<Value, String> {
    serde_json::to_value(result).map_err(|e| e.to_string())
}

pub(crate) fn cmd_serve(pack_path: Option<PathBuf>) -> Result<(), CliErr> {
    let mut state = SessionStore::default();
    if let Some(p) = &pack_path {
        read_data(p)
            .and_then(|bytes| state.load_pack(&bytes))
            .map_err(|e| CliErr::new(EXIT_DATA, "data", e))?;
    }

    let stdin = io::stdin();
    let mut reader = stdin.lock();
    let mut stdout = io::stdout().lock();

    loop {
        let mut raw = Vec::new();
        let n = reader
            .by_ref()
            .take(MAX_STDIO_LINE_BYTES as u64 + 1)
            .read_until(b'\n', &mut raw)
            .map_err(|e| CliErr::new(1, "io", e.to_string()))?;
        if n == 0 {
            break;
        }
        let oversized = raw.len() > MAX_STDIO_LINE_BYTES && !raw.ends_with(b"\n");
        if oversized {
            reader
                .skip_until(b'\n')
                .map_err(|e| CliErr::new(1, "io", e.to_string()))?;
        }
        let resp = if oversized || raw.len() > MAX_STDIO_LINE_BYTES {
            StdioResp {
                ok: false,
                result: None,
                error: Some(format!("request exceeds {MAX_STDIO_LINE_BYTES} bytes")),
            }
        } else {
            let line = String::from_utf8_lossy(&raw);
            if line.trim().is_empty() {
                continue;
            }
            handle_stdio_line(line.trim(), &mut state)
        };
        let encoded = serde_json::to_string(&resp).unwrap();
        writeln!(stdout, "{encoded}").map_err(|e| CliErr::new(1, "io", e.to_string()))?;
        stdout
            .flush()
            .map_err(|e| CliErr::new(1, "io", e.to_string()))?;
    }
    Ok(())
}

fn handle_stdio_line(line: &str, state: &mut SessionStore) -> StdioResp {
    let req: StdioReq = match serde_json::from_str(line) {
        Ok(r) => r,
        Err(e) => {
            return StdioResp {
                ok: false,
                result: None,
                error: Some(format!("bad request json: {e}")),
            };
        }
    };
    let res: Result<Value, String> = match req {
        StdioReq::LoadPack { path } => read_data(Path::new(&path))
            .and_then(|b| state.load_pack(&b))
            .and_then(value),
        StdioReq::LoadLocalePack { path } => read_data(Path::new(&path))
            .and_then(|b| state.load_locale(&b))
            .and_then(value),
        StdioReq::OpenSession { build } => state.open(*build).map(|id| json!({"session_id": id})),
        StdioReq::ApplyPatch { session_id, patch } => state
            .apply(session_id, &patch)
            .map(|()| json!({"applied": true})),
        StdioReq::Eval {
            session_id,
            metrics,
        } => state.get(session_id).and_then(|s| value(s.eval(&metrics))),
        StdioReq::EvalBatch {
            session_id,
            patches,
            metrics,
        } => state
            .get(session_id)
            .and_then(|s| s.eval_batch(&patches, &metrics))
            .and_then(value),
        StdioReq::WhatIf {
            session_id,
            patches,
            metrics,
        } => state
            .get(session_id)
            .and_then(|s| value(what_if(s, &patches, &metrics))),
        StdioReq::PlanSupports {
            session_id,
            candidates,
            metric,
            top_k,
        } => state
            .get(session_id)
            .and_then(|s| value(rank_supports(s, &candidates, metric, top_k))),
        StdioReq::PlanTree {
            session_id,
            request,
        } => state
            .get(session_id)
            .and_then(|s| plan_tree(s, *request))
            .and_then(value),
        StdioReq::PlanPassives {
            session_id,
            candidates,
            metric,
            top_k,
        } => state
            .get(session_id)
            .and_then(|s| value(rank_passives(s, &candidates, metric, top_k))),
        StdioReq::PlanBaseItems {
            session_id,
            slot,
            candidates,
            metric,
            top_k,
        } => state
            .get(session_id)
            .and_then(|s| value(rank_base_items(s, slot, &candidates, metric, top_k))),
        StdioReq::DecodeItem { text, locale, slot } => state
            .decoder()
            .and_then(|d| d.decode_block(&text, locale, slot))
            .and_then(value),
        StdioReq::DecodeCode { code } => decode_build_code(&code).and_then(value),
        StdioReq::ImportBuildCode { code } => state.import_code(&code).and_then(value),
        StdioReq::ExportBuildCode(doc) => state
            .pack()
            .and_then(|p| export_build_code(*doc, p, state.locale("en"), state.decoder()?))
            .map(Value::String),
        StdioReq::ImportPlannerFile { json } => state
            .pack()
            .and_then(|p| import_planner_file(&json, p, state.locale("en")))
            .and_then(value),
        StdioReq::ExportPlannerFile(doc) => state
            .pack()
            .and_then(|p| export_planner_file(*doc, p, state.locale("en")))
            .and_then(value),
        StdioReq::ImportWegame { json } => state
            .pack()
            .and_then(|p| import_wegame_json(&json, p, state.locale("zh-CN"), state.decoder()?))
            .and_then(value),
        StdioReq::CloseSession { session_id } => Ok(json!({"closed": state.close(session_id)})),
    };
    match res {
        Ok(v) => StdioResp {
            ok: true,
            result: Some(v),
            error: None,
        },
        Err(e) => StdioResp {
            ok: false,
            result: None,
            error: Some(e),
        },
    }
}
