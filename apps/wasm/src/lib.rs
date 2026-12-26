//! Thin ~10-primitive WASM shell isomorphic to `pobr serve --stdio`.
//! Zero business logic, zero display formatting, zero planner mirrors.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::Arc;

use pobr_core::{
    BuildDocument, BuildPatch, BuildSpec, ClipboardDecoder, GamePack, LocaleCode, LocalePack,
    MetricId, Session, SlotKind, decode_build_code, export_build_code, export_planner_file,
    import_build_code, import_planner_file, import_wegame_json,
};
use pobr_planner::tree::{TreeRequest, plan_tree};
use pobr_planner::{SupportCandidate, rank_base_items, rank_passives, rank_supports, what_if};
use wasm_bindgen::prelude::*;

thread_local! {
    static STATE: RefCell<WasmState> = RefCell::new(WasmState::default());
}

#[derive(Default)]
struct WasmState {
    next_id: u32,
    pack: Option<Arc<GamePack>>,
    locales: Vec<pobr_core::LocalePack>,
    decoder: Option<ClipboardDecoder>,
    sessions: BTreeMap<u32, Session>,
}

fn to_js_err(msg: impl Into<String>) -> JsError {
    JsError::new(&msg.into())
}

#[wasm_bindgen(js_name = loadPack)]
pub fn load_pack(pack_bytes: &[u8]) -> Result<String, JsError> {
    let pack = GamePack::from_json_slice(pack_bytes).map_err(to_js_err)?;
    let decoder = ClipboardDecoder::from_pack(&pack);
    let summary = serde_json::to_string(&pack.meta).map_err(|e| to_js_err(e.to_string()))?;
    STATE.with(|s| {
        let mut st = s.borrow_mut();
        st.locales.clear();
        st.pack = Some(Arc::new(pack));
        st.decoder = Some(decoder);
    });
    Ok(summary)
}

#[wasm_bindgen(js_name = loadLocalePack)]
pub fn load_locale_pack(locale_bytes: &[u8]) -> Result<String, JsError> {
    let lp = pobr_core::LocalePack::from_json_slice(locale_bytes).map_err(to_js_err)?;
    let summary = serde_json::to_string(&lp.meta).map_err(|e| to_js_err(e.to_string()))?;
    STATE.with(|s| {
        let mut st = s.borrow_mut();
        let pack = st
            .pack
            .as_ref()
            .ok_or_else(|| to_js_err("call loadPack before loadLocalePack"))?;
        let mut refs: Vec<&pobr_core::LocalePack> = st.locales.iter().collect();
        refs.push(&lp);
        let decoder = ClipboardDecoder::from_pack_with_locales(pack, &refs).map_err(to_js_err)?;
        st.locales.push(lp);
        st.decoder = Some(decoder);
        Ok(summary)
    })
}

#[wasm_bindgen(js_name = openSession)]
pub fn open_session(build_json: &str) -> Result<u32, JsError> {
    let build: BuildSpec =
        serde_json::from_str(build_json).map_err(|e| to_js_err(format!("bad build json: {e}")))?;
    STATE.with(|s| {
        let mut st = s.borrow_mut();
        let sess = match &st.pack {
            Some(pack) => Session::open_with_pack(build, Arc::clone(pack)).map_err(to_js_err)?,
            None => Session::open(build).map_err(to_js_err)?,
        };
        st.next_id = st.next_id.wrapping_add(1).max(1);
        let id = st.next_id;
        st.sessions.insert(id, sess);
        Ok(id)
    })
}

#[wasm_bindgen(js_name = applyPatch)]
pub fn apply_patch(session_id: u32, patch_json: &str) -> Result<(), JsError> {
    let patch: BuildPatch =
        serde_json::from_str(patch_json).map_err(|e| to_js_err(format!("bad patch json: {e}")))?;
    STATE.with(|s| {
        let mut st = s.borrow_mut();
        let sess = st
            .sessions
            .get_mut(&session_id)
            .ok_or_else(|| to_js_err(format!("unknown session {session_id}")))?;
        sess.apply_patch(&patch);
        Ok(())
    })
}

#[wasm_bindgen(js_name = evalSession)]
pub fn eval_session(session_id: u32, metrics_json: &str) -> Result<String, JsError> {
    let metrics: Vec<MetricId> = serde_json::from_str(metrics_json)
        .map_err(|e| to_js_err(format!("bad metrics json: {e}")))?;
    STATE.with(|s| {
        let st = s.borrow();
        let sess = st
            .sessions
            .get(&session_id)
            .ok_or_else(|| to_js_err(format!("unknown session {session_id}")))?;
        serde_json::to_string(&sess.eval_with_sources(&metrics))
            .map_err(|e| to_js_err(e.to_string()))
    })
}

#[wasm_bindgen(js_name = evalBatch)]
pub fn eval_batch(
    session_id: u32,
    patches_json: &str,
    metrics_json: &str,
) -> Result<String, JsError> {
    let patches: Vec<Vec<BuildPatch>> = serde_json::from_str(patches_json)
        .map_err(|e| to_js_err(format!("bad patches json: {e}")))?;
    let metrics: Vec<MetricId> = serde_json::from_str(metrics_json)
        .map_err(|e| to_js_err(format!("bad metrics json: {e}")))?;
    STATE.with(|s| {
        let st = s.borrow();
        let sess = st
            .sessions
            .get(&session_id)
            .ok_or_else(|| to_js_err(format!("unknown session {session_id}")))?;
        let batch = sess.eval_batch(&patches, &metrics).map_err(to_js_err)?;
        serde_json::to_string(&batch).map_err(|e| to_js_err(e.to_string()))
    })
}

#[wasm_bindgen(js_name = planSupports)]
pub fn plan_supports(
    session_id: u32,
    candidates_json: &str,
    metric_json: &str,
    top_k: usize,
) -> Result<String, JsError> {
    let candidates: Vec<SupportCandidate> = serde_json::from_str(candidates_json)
        .map_err(|e| to_js_err(format!("bad candidates json: {e}")))?;
    let metric: MetricId = serde_json::from_str(metric_json)
        .map_err(|e| to_js_err(format!("bad metric json: {e}")))?;
    STATE.with(|s| {
        let st = s.borrow();
        let sess = st
            .sessions
            .get(&session_id)
            .ok_or_else(|| to_js_err(format!("unknown session {session_id}")))?;
        let report = rank_supports(sess, &candidates, metric, top_k);
        serde_json::to_string(&report).map_err(|e| to_js_err(e.to_string()))
    })
}

#[wasm_bindgen(js_name = planTree)]
pub fn plan_tree_json(session_id: u32, request_json: &str) -> Result<String, JsError> {
    let request: TreeRequest = serde_json::from_str(request_json)
        .map_err(|e| to_js_err(format!("bad tree request: {e}")))?;
    STATE.with(|s| {
        let st = s.borrow();
        let session = st
            .sessions
            .get(&session_id)
            .ok_or_else(|| to_js_err(format!("unknown session {session_id}")))?;
        let result = plan_tree(session, request).map_err(to_js_err)?;
        serde_json::to_string(&result).map_err(|e| to_js_err(e.to_string()))
    })
}

#[wasm_bindgen(js_name = planPassives)]
pub fn plan_passives(
    session_id: u32,
    candidates_json: &str,
    metric_json: &str,
    top_k: usize,
) -> Result<String, JsError> {
    let candidates: Vec<u32> = serde_json::from_str(candidates_json)
        .map_err(|e| to_js_err(format!("bad passive candidates json: {e}")))?;
    let metric: MetricId = serde_json::from_str(metric_json)
        .map_err(|e| to_js_err(format!("bad metric json: {e}")))?;
    STATE.with(|s| {
        let st = s.borrow();
        let sess = st
            .sessions
            .get(&session_id)
            .ok_or_else(|| to_js_err(format!("unknown session {session_id}")))?;
        let report = rank_passives(sess, &candidates, metric, top_k);
        serde_json::to_string(&report).map_err(|e| to_js_err(e.to_string()))
    })
}

#[wasm_bindgen(js_name = planBaseItems)]
pub fn plan_base_items(
    session_id: u32,
    slot_json: &str,
    candidates_json: &str,
    metric_json: &str,
    top_k: usize,
) -> Result<String, JsError> {
    let slot: SlotKind =
        serde_json::from_str(slot_json).map_err(|e| to_js_err(format!("bad slot json: {e}")))?;
    let candidates: Vec<String> = serde_json::from_str(candidates_json)
        .map_err(|e| to_js_err(format!("bad base candidates json: {e}")))?;
    let metric: MetricId = serde_json::from_str(metric_json)
        .map_err(|e| to_js_err(format!("bad metric json: {e}")))?;
    STATE.with(|s| {
        let st = s.borrow();
        let sess = st
            .sessions
            .get(&session_id)
            .ok_or_else(|| to_js_err(format!("unknown session {session_id}")))?;
        let report = rank_base_items(sess, slot, &candidates, metric, top_k);
        serde_json::to_string(&report).map_err(|e| to_js_err(e.to_string()))
    })
}

#[wasm_bindgen(js_name = whatIf)]
pub fn what_if_json(
    session_id: u32,
    patches_json: &str,
    metrics_json: &str,
) -> Result<String, JsError> {
    let patches: Vec<BuildPatch> = serde_json::from_str(patches_json)
        .map_err(|e| to_js_err(format!("bad patches json: {e}")))?;
    let metrics: Vec<MetricId> = serde_json::from_str(metrics_json)
        .map_err(|e| to_js_err(format!("bad metrics json: {e}")))?;
    STATE.with(|s| {
        let st = s.borrow();
        let sess = st
            .sessions
            .get(&session_id)
            .ok_or_else(|| to_js_err(format!("unknown session {session_id}")))?;
        serde_json::to_string(&what_if(sess, &patches, &metrics))
            .map_err(|e| to_js_err(e.to_string()))
    })
}

#[wasm_bindgen(js_name = decodeItemText)]
pub fn decode_item_text(text: &str, locale_json: &str, slot_json: &str) -> Result<String, JsError> {
    let locale: LocaleCode = serde_json::from_str(locale_json)
        .map_err(|e| to_js_err(format!("bad locale json: {e}")))?;
    let slot: SlotKind =
        serde_json::from_str(slot_json).map_err(|e| to_js_err(format!("bad slot json: {e}")))?;
    STATE.with(|s| {
        let st = s.borrow();
        let dec = st
            .decoder
            .as_ref()
            .ok_or_else(|| to_js_err("pack not loaded"))?;
        let res = dec.decode_block(text, locale, slot).map_err(to_js_err)?;
        serde_json::to_string(&res).map_err(|e| to_js_err(e.to_string()))
    })
}

#[wasm_bindgen(js_name = decodeBuildCode)]
pub fn decode_build_code_json(code: &str) -> Result<String, JsError> {
    let decoded = decode_build_code(code).map_err(to_js_err)?;
    serde_json::to_string(&decoded).map_err(|e| to_js_err(e.to_string()))
}

#[wasm_bindgen(js_name = importBuildCode)]
pub fn import_build_code_json(code: &str) -> Result<String, JsError> {
    STATE.with(|s| {
        let st = s.borrow();
        let res =
            import_build_code(code, st.pack.as_deref(), st.decoder.as_ref()).map_err(to_js_err)?;
        serde_json::to_string(&res).map_err(|e| to_js_err(e.to_string()))
    })
}

fn with_pack<T>(
    lang: &str,
    f: impl FnOnce(&GamePack, Option<&LocalePack>, &ClipboardDecoder) -> Result<T, String>,
) -> Result<T, JsError> {
    STATE.with(|s| {
        let st = s.borrow();
        let pack = st
            .pack
            .as_deref()
            .ok_or_else(|| to_js_err("call loadPack first"))?;
        let dec = st
            .decoder
            .as_ref()
            .ok_or_else(|| to_js_err("pack decoder not ready"))?;
        f(pack, st.locales.iter().find(|l| l.meta.lang == lang), dec).map_err(to_js_err)
    })
}

fn document(raw: &str) -> Result<BuildDocument, String> {
    (raw.len() <= pobr_core::build_code::MAX_DECODED_BYTES).ok_or("build document too large")?;
    serde_json::from_str(raw).map_err(|e| e.to_string())
}

#[wasm_bindgen(js_name = exportBuildCode)]
pub fn export_build_code_json(raw: &str) -> Result<String, JsError> {
    with_pack("en", |pack, en, decoder| {
        export_build_code(document(raw)?, pack, en, decoder)
    })
}

#[wasm_bindgen(js_name = exportPlannerFile)]
pub fn export_planner_file_json(raw: &str) -> Result<String, JsError> {
    with_pack("en", |pack, en, _| {
        export_planner_file(document(raw)?, pack, en)
    })
    .and_then(|v| serde_json::to_string(&v).map_err(|e| to_js_err(e.to_string())))
}

#[wasm_bindgen(js_name = importPlannerFile)]
pub fn import_planner_file_json(raw: &str) -> Result<String, JsError> {
    with_pack("en", |pack, en, _| import_planner_file(raw, pack, en))
        .and_then(|v| serde_json::to_string(&v).map_err(|e| to_js_err(e.to_string())))
}

#[wasm_bindgen(js_name = importWeGameJson)]
pub fn import_wegame_json_wasm(raw_json: &str) -> Result<String, JsError> {
    with_pack("zh-CN", |pack, cn, decoder| {
        import_wegame_json(raw_json, pack, cn, decoder)
    })
    .and_then(|v| serde_json::to_string(&v).map_err(|e| to_js_err(e.to_string())))
}

#[wasm_bindgen(js_name = closeSession)]
pub fn close_session(session_id: u32) -> bool {
    STATE.with(|s| s.borrow_mut().sessions.remove(&session_id).is_some())
}
