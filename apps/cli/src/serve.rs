//! Persistent NDJSON `pobr serve --stdio` server isomorphic to `pobr-wasm`.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, BufRead, Read, Write};
use std::path::Path;
use std::sync::Arc;

use pobr_core::{
    BuildDocument, BuildPatch, BuildSpec, ClipboardDecoder, GamePack, LocaleCode, LocalePack,
    MetricId, Session, SlotKind, SupportSpec, decode_build_code, export_build_code,
    export_planner_file, import_build_code, import_planner_file, import_wegame_json,
};
use pobr_planner::tree::{TreeRequest, plan_tree};
use pobr_planner::{rank_base_items, rank_passives, rank_supports, what_if};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{CliErr, EXIT_BAD_REQUEST, EXIT_DATA, GlobalOpts, MAX_STDIO_LINE_BYTES};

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
        candidates: Vec<SupportSpec>,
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

#[derive(Default)]
struct ServeState {
    pack: Option<Arc<GamePack>>,
    locales: Vec<LocalePack>,
    decoder: Option<ClipboardDecoder>,
    sessions: BTreeMap<u32, Session>,
    next_id: u32,
}

impl ServeState {
    fn load_pack_path(&mut self, path: &Path) -> Result<Value, String> {
        let bytes = fs::read(path).map_err(|e| format!("read pack {}: {e}", path.display()))?;
        let pack = GamePack::from_json_slice(&bytes)?;
        let meta = serde_json::to_value(&pack.meta).map_err(|e| e.to_string())?;
        self.locales.clear();
        self.decoder = Some(ClipboardDecoder::from_pack(&pack));
        self.pack = Some(Arc::new(pack));
        Ok(meta)
    }

    fn load_locale_pack_path(&mut self, path: &Path) -> Result<Value, String> {
        let pack = self
            .pack
            .as_ref()
            .ok_or_else(|| "load_pack must be called before load_locale_pack".to_owned())?;
        let bytes =
            fs::read(path).map_err(|e| format!("read locale pack {}: {e}", path.display()))?;
        let lp = LocalePack::from_json_slice(&bytes)?;
        let meta = serde_json::to_value(&lp.meta).map_err(|e| e.to_string())?;
        let mut refs: Vec<&LocalePack> = self.locales.iter().collect();
        refs.push(&lp);
        let decoder = ClipboardDecoder::from_pack_with_locales(pack, &refs)?;
        self.locales.push(lp);
        self.decoder = Some(decoder);
        Ok(meta)
    }
}

pub(crate) fn cmd_serve(g: &GlobalOpts, args: &[String]) -> Result<(), CliErr> {
    args.contains(&"--stdio".to_owned())
        .ok_or_else(|| CliErr::new(EXIT_BAD_REQUEST, "bad_request", "usage: pobr serve --stdio"))?;

    let mut state = ServeState::default();
    let pack_path = g
        .pack
        .clone()
        .or_else(|| std::env::var("POBR_PACK").ok().map(Into::into));
    if let Some(p) = &pack_path {
        state
            .load_pack_path(p)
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
            let mut discard = Vec::new();
            while reader
                .by_ref()
                .take(8192)
                .read_until(b'\n', &mut discard)
                .map_err(|e| CliErr::new(1, "io", e.to_string()))?
                > 0
            {
                let done = discard.ends_with(b"\n");
                discard.clear();
                if done {
                    break;
                }
            }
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

fn handle_stdio_line(line: &str, state: &mut ServeState) -> StdioResp {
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
    let en = state.locales.iter().find(|l| l.meta.lang == "en");
    let pack = || {
        state
            .pack
            .as_deref()
            .ok_or_else(|| "pack not loaded".to_owned())
    };
    let decoder = || {
        state
            .decoder
            .as_ref()
            .ok_or_else(|| "pack decoder not ready".to_owned())
    };
    let res: Result<Value, String> = match req {
        StdioReq::LoadPack { path } => state.load_pack_path(Path::new(&path)),
        StdioReq::LoadLocalePack { path } => state.load_locale_pack_path(Path::new(&path)),
        StdioReq::OpenSession { build } => {
            let opened = if let Some(pack) = &state.pack {
                Session::open_with_pack(*build, Arc::clone(pack))
            } else {
                Session::open(*build)
            };
            opened.map(|s| {
                state.next_id = state.next_id.wrapping_add(1).max(1);
                state.sessions.insert(state.next_id, s);
                json!({"session_id": state.next_id})
            })
        }
        StdioReq::ApplyPatch { session_id, patch } => state
            .sessions
            .get_mut(&session_id)
            .ok_or_else(|| format!("unknown session {session_id}"))
            .map(|s| {
                s.apply_patch(&patch);
                json!({"applied": true})
            }),
        StdioReq::Eval {
            session_id,
            metrics,
        } => state
            .sessions
            .get(&session_id)
            .ok_or_else(|| format!("unknown session {session_id}"))
            .map(|s| serde_json::to_value(s.eval(&metrics)).unwrap()),
        StdioReq::EvalBatch {
            session_id,
            patches,
            metrics,
        } => state
            .sessions
            .get(&session_id)
            .ok_or_else(|| format!("unknown session {session_id}"))
            .and_then(|s| s.eval_batch(&patches, &metrics))
            .map(|b| serde_json::to_value(b).unwrap()),
        StdioReq::WhatIf {
            session_id,
            patches,
            metrics,
        } => state
            .sessions
            .get(&session_id)
            .ok_or_else(|| format!("unknown session {session_id}"))
            .map(|s| serde_json::to_value(what_if(s, &patches, &metrics)).unwrap()),
        StdioReq::PlanSupports {
            session_id,
            candidates,
            metric,
            top_k,
        } => state
            .sessions
            .get(&session_id)
            .ok_or_else(|| format!("unknown session {session_id}"))
            .map(|s| serde_json::to_value(rank_supports(s, &candidates, metric, top_k)).unwrap()),
        StdioReq::PlanTree {
            session_id,
            request,
        } => state
            .sessions
            .get(&session_id)
            .ok_or_else(|| format!("unknown session {session_id}"))
            .and_then(|s| plan_tree(s, *request))
            .and_then(|tree| serde_json::to_value(tree).map_err(|e| e.to_string())),
        StdioReq::PlanPassives {
            session_id,
            candidates,
            metric,
            top_k,
        } => state
            .sessions
            .get(&session_id)
            .ok_or_else(|| format!("unknown session {session_id}"))
            .map(|s| serde_json::to_value(rank_passives(s, &candidates, metric, top_k)).unwrap()),
        StdioReq::PlanBaseItems {
            session_id,
            slot,
            candidates,
            metric,
            top_k,
        } => state
            .sessions
            .get(&session_id)
            .ok_or_else(|| format!("unknown session {session_id}"))
            .map(|s| {
                serde_json::to_value(rank_base_items(s, slot, &candidates, metric, top_k)).unwrap()
            }),
        StdioReq::DecodeItem { text, locale, slot } => state
            .decoder
            .as_ref()
            .ok_or_else(|| "pack not loaded (--pack or load_pack required)".into())
            .and_then(|d| d.decode_block(&text, locale, slot))
            .map(|v| serde_json::to_value(v).unwrap()),
        StdioReq::DecodeCode { code } => {
            decode_build_code(&code).map(|v| serde_json::to_value(v).unwrap())
        }
        StdioReq::ImportBuildCode { code } => {
            import_build_code(&code, state.pack.as_deref(), state.decoder.as_ref())
                .map(|v| serde_json::to_value(v).unwrap())
        }
        StdioReq::ExportBuildCode(doc) => pack()
            .and_then(|p| export_build_code(*doc, p, en, decoder()?))
            .map(Value::String),
        StdioReq::ImportPlannerFile { json } => pack()
            .and_then(|p| import_planner_file(&json, p, en))
            .map(|v| json!(v)),
        StdioReq::ExportPlannerFile(doc) => pack()
            .and_then(|p| export_planner_file(*doc, p, en))
            .map(|v| json!(v)),
        StdioReq::ImportWegame { json } => {
            let zh_cn = state.locales.iter().find(|l| l.meta.lang == "zh-CN");
            pack()
                .and_then(|p| import_wegame_json(&json, p, zh_cn, decoder()?))
                .map(|v| json!(v))
        }
        StdioReq::CloseSession { session_id } => {
            Ok(json!({"closed": state.sessions.remove(&session_id).is_some()}))
        }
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
