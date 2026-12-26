//! Immutable pack shared within each integration-test binary.
use pobr_core::{
    BuildSpec, EvalReport, GamePack, MetricId, Session, SourceDomain, SourceInstanceId,
    SourcePacket, StatSlot,
};
use std::sync::{Arc, LazyLock};

pub fn load_pack() -> Option<Arc<GamePack>> {
    static PACK: LazyLock<Option<Arc<GamePack>>> = LazyLock::new(|| {
        let path = std::env::var_os("POBR_NEXT_PACK")?;
        let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("read {path:?}: {e}"));
        Some(Arc::new(
            GamePack::from_json_slice(&bytes).unwrap_or_else(|e| panic!("parse {path:?}: {e}")),
        ))
    });
    PACK.clone()
}

#[track_caller]
pub fn eval_pack(pack: &Arc<GamePack>, build: BuildSpec, metrics: &[MetricId]) -> EvalReport {
    Session::open_with_pack(build, pack.clone())
        .unwrap()
        .eval(metrics)
}

pub fn passive_pkt(id: &str, stats: &[(&str, f64)]) -> SourcePacket {
    nonlocal_pkt(id, SourceDomain::Passive, stats)
}

pub fn nonlocal_pkt(id: &str, domain: SourceDomain, stats: &[(&str, f64)]) -> SourcePacket {
    SourcePacket {
        instance_id: SourceInstanceId(id.into()),
        domain,
        slots: stats
            .iter()
            .map(|&(stat_id, value)| StatSlot {
                stat_id: stat_id.into(),
                value,
                is_local: false,
            })
            .collect(),
        provenance: Default::default(),
    }
}
