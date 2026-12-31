//! Thin WASM shell isomorphic to `pobr serve --stdio`.
//! Zero business logic, zero display formatting, zero planner mirrors.

use std::cell::RefCell;

use pobr_core::{
    BuildDocument, BuildMeta, BuildPatch, ClipboardDecoder, GamePack, LocalePack, MetricId,
    Session, SessionStore, decode_build_code, export_build_code, export_planner_file,
    import_planner_file, import_wegame_json,
};
use pobr_planner::tree::{TreeRequest, plan_tree};
use pobr_planner::{
    CatalogKind, CatalogQuery, SupportCandidate, apply_patches, diagnose_build, diff_builds,
    inspect_build, rank_base_items, rank_passives, rank_supports, search_catalog, skill_detail,
    what_if,
};
use wasm_bindgen::prelude::*;

thread_local! {
    static STATE: RefCell<SessionStore> = RefCell::new(SessionStore::default());
}

fn to_js_err(msg: impl Into<String>) -> JsError {
    JsError::new(&msg.into())
}

fn parse<T: serde::de::DeserializeOwned>(raw: &str, name: &str) -> Result<T, JsError> {
    serde_json::from_str(raw).map_err(|e| to_js_err(format!("bad {name} json: {e}")))
}

fn encode<T: serde::Serialize>(result: Result<T, String>) -> Result<String, JsError> {
    serde_json::to_string(&result.map_err(to_js_err)?).map_err(|e| to_js_err(e.to_string()))
}

fn query<T: serde::Serialize>(
    id: u32,
    f: impl FnOnce(&Session) -> Result<T, String>,
) -> Result<String, JsError> {
    STATE.with_borrow(|store| encode(store.get(id).and_then(f)))
}

#[wasm_bindgen(js_name = coreVersion)]
pub fn core_version() -> String {
    env!("CARGO_PKG_VERSION").to_owned()
}

#[wasm_bindgen(js_name = loadPack)]
pub fn load_pack(bytes: &[u8]) -> Result<String, JsError> {
    STATE.with_borrow_mut(|store| encode(store.load_pack(bytes)))
}

#[wasm_bindgen(js_name = loadLocalePack)]
pub fn load_locale_pack(bytes: &[u8]) -> Result<String, JsError> {
    STATE.with_borrow_mut(|store| encode(store.load_locale(bytes)))
}

#[wasm_bindgen(js_name = openSession)]
pub fn open_session(build_json: &str) -> Result<u32, JsError> {
    let build = parse(build_json, "build")?;
    STATE.with_borrow_mut(|store| store.open(build).map_err(to_js_err))
}

#[wasm_bindgen(js_name = applyPatch)]
pub fn apply_patch(session_id: u32, patch_json: &str) -> Result<(), JsError> {
    let patch = parse(patch_json, "patch")?;
    STATE.with_borrow_mut(|store| store.apply(session_id, &patch).map_err(to_js_err))
}

#[wasm_bindgen(js_name = evalSession)]
pub fn eval_session(session_id: u32, metrics_json: &str) -> Result<String, JsError> {
    let metrics: Vec<MetricId> = parse(metrics_json, "metrics")?;
    query(session_id, |s| Ok(s.eval_with_sources(&metrics)))
}

#[wasm_bindgen(js_name = evalBatch)]
pub fn eval_batch(
    session_id: u32,
    patches_json: &str,
    metrics_json: &str,
) -> Result<String, JsError> {
    let patches: Vec<Vec<BuildPatch>> = parse(patches_json, "patches")?;
    let metrics: Vec<MetricId> = parse(metrics_json, "metrics")?;
    query(session_id, |s| s.eval_batch(&patches, &metrics))
}

#[wasm_bindgen(js_name = planSupports)]
pub fn plan_supports(
    session_id: u32,
    candidates_json: &str,
    metric_json: &str,
    top_k: usize,
) -> Result<String, JsError> {
    let candidates: Vec<SupportCandidate> = parse(candidates_json, "candidates")?;
    let metric = parse(metric_json, "metric")?;
    query(session_id, |s| {
        Ok(rank_supports(s, &candidates, metric, top_k))
    })
}

#[wasm_bindgen(js_name = planTree)]
pub fn plan_tree_json(session_id: u32, request_json: &str) -> Result<String, JsError> {
    let mut request: TreeRequest = parse(request_json, "tree request")?;
    query(session_id, |s| {
        request.scope.fill_missing_from_session(s, None)?;
        plan_tree(s, request)
    })
}

#[wasm_bindgen(js_name = planPassives)]
pub fn plan_passives(
    session_id: u32,
    candidates_json: &str,
    metric_json: &str,
    top_k: usize,
) -> Result<String, JsError> {
    let candidates: Vec<u32> = parse(candidates_json, "passive candidates")?;
    let metric = parse(metric_json, "metric")?;
    query(session_id, |s| {
        Ok(rank_passives(s, &candidates, metric, top_k))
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
    let candidates: Vec<String> = parse(candidates_json, "base candidates")?;
    let metric = parse(metric_json, "metric")?;
    let slot = parse(slot_json, "slot")?;
    query(session_id, |s| {
        Ok(rank_base_items(s, slot, &candidates, metric, top_k))
    })
}

#[wasm_bindgen(js_name = whatIf)]
pub fn what_if_json(
    session_id: u32,
    patches_json: &str,
    metrics_json: &str,
) -> Result<String, JsError> {
    let patches: Vec<BuildPatch> = parse(patches_json, "patches")?;
    let metrics: Vec<MetricId> = parse(metrics_json, "metrics")?;
    query(session_id, |s| Ok(what_if(s, &patches, &metrics)))
}

fn optional_meta(raw: &str) -> Result<Option<BuildMeta>, JsError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "null" {
        return Ok(None);
    }
    parse(trimmed, "meta").map(Some)
}

#[wasm_bindgen(js_name = inspectSession)]
pub fn inspect_session_json(
    session_id: u32,
    meta_json: &str,
    locale: &str,
) -> Result<String, JsError> {
    let meta = optional_meta(meta_json)?;
    STATE.with_borrow(|store| {
        encode(
            store
                .get(session_id)
                .map(|session| inspect_build(session, meta.as_ref(), store.locale(locale))),
        )
    })
}

#[wasm_bindgen(js_name = diagnoseSession)]
pub fn diagnose_session_json(
    session_id: u32,
    meta_json: &str,
    locale: &str,
    deep: bool,
) -> Result<String, JsError> {
    let meta = optional_meta(meta_json)?;
    STATE.with_borrow(|store| {
        encode(
            store
                .get(session_id)
                .map(|session| diagnose_build(session, meta.as_ref(), store.locale(locale), deep)),
        )
    })
}

#[wasm_bindgen(js_name = diffSessions)]
pub fn diff_sessions_json(
    base_session_id: u32,
    target_session_id: u32,
    metrics_json: &str,
) -> Result<String, JsError> {
    let metrics: Vec<MetricId> = parse(metrics_json, "metrics")?;
    STATE.with_borrow(|store| {
        encode(store.get(base_session_id).and_then(|base| {
            let target = store.get(target_session_id)?;
            Ok(diff_builds(base, None, target, None, &metrics))
        }))
    })
}

#[wasm_bindgen(js_name = applyPatches)]
pub fn apply_patches_json(
    session_id: u32,
    patches_json: &str,
    metrics_json: &str,
) -> Result<String, JsError> {
    let patches: Vec<BuildPatch> = parse(patches_json, "patches")?;
    let metrics: Vec<MetricId> = parse(metrics_json, "metrics")?;
    query(session_id, |s| Ok(apply_patches(s, &patches, &metrics)))
}

#[wasm_bindgen(js_name = searchCatalog)]
pub fn search_catalog_json(
    kind_json: &str,
    query_json: &str,
    locale: &str,
) -> Result<String, JsError> {
    let kind: CatalogKind = parse(kind_json, "catalog kind")?;
    let req: CatalogQuery = parse(query_json, "catalog query")?;
    STATE.with_borrow(|store| {
        encode(
            store
                .pack()
                .map(|pack| search_catalog(pack, store.locale(locale), kind, &req)),
        )
    })
}

#[wasm_bindgen(js_name = skillDetail)]
pub fn skill_detail_json(
    effect_id: &str,
    set_index: u8,
    levels_json: &str,
    locale: &str,
) -> Result<String, JsError> {
    let levels: Vec<u16> = if levels_json.trim().is_empty() {
        Vec::new()
    } else {
        parse(levels_json, "levels")?
    };
    STATE.with_borrow(|store| {
        encode(store.pack().and_then(|pack| {
            skill_detail(pack, store.locale(locale), effect_id, set_index, &levels)
        }))
    })
}

#[wasm_bindgen(js_name = decodeItemText)]
pub fn decode_item_text(text: &str, locale_json: &str, slot_json: &str) -> Result<String, JsError> {
    let slot = parse(slot_json, "slot")?;
    let locale = parse::<pobr_core::LocaleCode>(locale_json, "locale")?;
    STATE.with_borrow(|store| {
        encode(
            store
                .decoder()
                .and_then(|d| d.decode_block(text, locale, slot)),
        )
    })
}

#[wasm_bindgen(js_name = decodeBuildCode)]
pub fn decode_build_code_json(code: &str) -> Result<String, JsError> {
    encode(decode_build_code(code))
}

#[wasm_bindgen(js_name = importBuildCode)]
pub fn import_build_code_json(code: &str) -> Result<String, JsError> {
    STATE.with_borrow(|store| encode(store.import_code(code)))
}

fn with_pack<T>(
    lang: &str,
    f: impl FnOnce(&GamePack, Option<&LocalePack>, &ClipboardDecoder) -> Result<T, String>,
) -> Result<T, String> {
    STATE.with_borrow(|store| f(store.pack()?, store.locale(lang), store.decoder()?))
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
    .map_err(to_js_err)
}

#[wasm_bindgen(js_name = exportPlannerFile)]
pub fn export_planner_file_json(raw: &str) -> Result<String, JsError> {
    encode(with_pack("en", |pack, en, _| {
        export_planner_file(document(raw)?, pack, en)
    }))
}

#[wasm_bindgen(js_name = importPlannerFile)]
pub fn import_planner_file_json(raw: &str) -> Result<String, JsError> {
    encode(with_pack("en", |pack, en, _| {
        import_planner_file(raw, pack, en)
    }))
}

#[wasm_bindgen(js_name = importWeGameJson)]
pub fn import_wegame_json_wasm(raw_json: &str) -> Result<String, JsError> {
    encode(with_pack("zh-CN", |pack, cn, decoder| {
        import_wegame_json(raw_json, pack, cn, decoder)
    }))
}

#[wasm_bindgen(js_name = closeSession)]
pub fn close_session(session_id: u32) -> bool {
    STATE.with_borrow_mut(|store| store.close(session_id))
}
