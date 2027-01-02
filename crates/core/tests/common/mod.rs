//! Shared fixtures and one-shot evaluation for integration tests.
mod items;
pub use items::*;
use pobr_core::{
    BuildSpec, ClipboardDecoder, ConditionKey, DamageType, EvalReport, GamePack, MetricId,
    Provenance, ScenarioVar, Session, SlotKind, SourceDomain, SourceInstanceId, SourcePacket,
    SpellSpec, StatSlot, WeaponSpec,
};
use std::collections::BTreeMap;
use std::sync::{Arc, LazyLock};

pub const EXTRA_POISON_STACKS: &str = "number_of_additional_poison_stacks";
const EPS: f64 = 1e-6;

pub fn main_hand(phys: f64, aps: f64, crit_pct: f64) -> WeaponSpec {
    WeaponSpec {
        slot: SlotKind::WeaponMain,
        base_phys_min: phys,
        base_phys_max: phys,
        base_aps: aps,
        base_crit_pct: crit_pct,
        ..Default::default()
    }
}

pub fn physical(damage: f64) -> BuildSpec {
    BuildSpec {
        weapons: vec![main_hand(damage, 1., 0.)],
        ..Default::default()
    }
}

pub fn equip_bow(build: &mut BuildSpec) {
    build.equipped_bases.push((
        SlotKind::WeaponMain,
        "Metadata/Items/Weapons/TwoHandWeapons/Bows/FourBow1".into(),
    ));
    build.skip_base_implicits = true;
}

pub fn equip_armour(b: &mut BuildSpec, slot: SlotKind, id: &str, values: [f64; 4]) {
    b.equipped_bases.push((slot, id.into()));
    b.item_armour_overrides
        .push(pobr_core::ArmourOverride(slot, id.into(), values, 0., 0.));
}

pub fn passive_build(id: &str, stats: &[(&str, f64)]) -> BuildSpec {
    BuildSpec {
        packets: vec![passive_pkt(id, stats)],
        ..Default::default()
    }
}

pub fn spell(types: &[DamageType], damage_each: f64) -> SpellSpec {
    let base = |kind| {
        if types.contains(&kind) {
            damage_each
        } else {
            0.
        }
    };
    SpellSpec {
        base_phys: base(DamageType::Physical),
        base_fire: base(DamageType::Fire),
        base_cold: base(DamageType::Cold),
        base_lightning: base(DamageType::Lightning),
        base_chaos: base(DamageType::Chaos),
        base_cast_rate: 1.,
        ..Default::default()
    }
}

pub fn skill(id: &str, level: u16) -> BuildSpec {
    BuildSpec {
        skill_level: Some((id.into(), level)),
        ..Default::default()
    }
}

pub fn add_passives(build: &mut BuildSpec, id: &str, stats: &[(&str, f64)]) {
    build.packets.push(passive_pkt(id, stats));
}

pub fn add_stat(build: &mut BuildSpec, id: &str, stat: &str, value: f64) {
    add_passives(build, id, &[(stat, value)]);
}

pub fn link_buff(build: &mut BuildSpec, buff: &str, support: &str) {
    build
        .active_buff_supports
        .push((buff.into(), support.into()));
}

pub fn link_main_support(build: &mut BuildSpec, support: &str) {
    build.linked_supports.push(support.into());
}

pub fn with_support(mut build: BuildSpec, support: &str) -> BuildSpec {
    link_main_support(&mut build, support);
    build
}

pub fn set_var(build: &mut BuildSpec, var: ScenarioVar, value: f64) {
    build.scenario.vars.insert(var, value);
}

pub fn activate(build: &mut BuildSpec, condition: ConditionKey) {
    build.scenario.conditions.insert(condition);
}

pub fn with_condition(base: &BuildSpec, condition: ConditionKey, active: bool) -> BuildSpec {
    let mut state = base.clone();
    if active {
        activate(&mut state, condition);
    }
    state
}

pub fn level_20(id: &str) -> (String, u16) {
    (id.into(), 20)
}

#[track_caller]
pub fn assert_clean_import(build: &BuildSpec) {
    assert!(
        build.import_unsupported.is_empty(),
        "{:?}",
        build.import_unsupported
    );
}

#[track_caller]
pub fn assert_import_issue(build: &BuildSpec, reason: &str) {
    assert!(
        build.import_unsupported.iter().any(|u| u.reason == reason),
        "missing {reason}: {:?}",
        build.import_unsupported
    );
}

#[track_caller]
pub fn assert_complete(report: &EvalReport) {
    assert!(report.complete, "{:?}", report.coverage_gate);
}

#[track_caller]
pub fn checked(report: EvalReport) -> EvalReport {
    assert_complete(&report);
    report
}

#[track_caller]
pub fn complete_metrics(report: EvalReport) -> BTreeMap<MetricId, f64> {
    checked(report).metrics
}

#[track_caller]
fn assert_issue(report: &EvalReport, reason: &str, stat_id: Option<&str>) {
    let gate = &report.coverage_gate;
    let matches = |u: &pobr_core::UnsupportedEntry| {
        u.reason == reason && stat_id.is_none_or(|id| u.stat_id == id)
    };
    let (expected, other) = if pobr_core::is_excluded_reason(reason) {
        (&gate.excluded, &gate.unsupported)
    } else {
        (&gate.unsupported, &gate.excluded)
    };
    assert!(!report.complete, "expected incomplete coverage");
    assert!(
        expected.iter().any(matches),
        "missing {reason} for {stat_id:?}: {gate:?}"
    );
    assert!(
        !other.iter().any(matches),
        "misclassified {reason} for {stat_id:?}: {gate:?}"
    );
}

#[track_caller]
pub fn assert_rejected_stat(report: &EvalReport, reason: &str, stat_id: &str) {
    assert_issue(report, reason, Some(stat_id));
}

#[track_caller]
pub fn assert_reason(report: &EvalReport, reason: &str) {
    assert_issue(report, reason, None);
}

#[track_caller]
pub fn assert_no_reason(report: &EvalReport, reason: &str) {
    let gate = &report.coverage_gate;
    assert!(
        !gate.all_entries().any(|u| u.reason == reason),
        "unexpected {reason}: {gate:?}"
    );
}

#[track_caller]
pub fn assert_no_unsupported_stat(report: &EvalReport, stat_id: &str) {
    let gate = &report.coverage_gate;
    assert!(
        !gate.all_entries().any(|u| u.stat_id == stat_id),
        "{gate:?}"
    );
}

#[track_caller]
pub fn assert_same_unsupported(after: &EvalReport, before: &EvalReport) {
    assert_eq!(
        after.coverage_gate.unsupported,
        before.coverage_gate.unsupported
    );
    assert_eq!(after.coverage_gate.excluded, before.coverage_gate.excluded);
}

#[track_caller]
pub fn assert_only_reason(report: &EvalReport, reason: &str, count: usize) {
    let gate = &report.coverage_gate;
    assert_reason(report, reason);
    assert_eq!(gate.issue_count(), count, "{gate:?}");
    assert!(gate.all_entries().all(|u| u.reason == reason), "{gate:?}");
}

#[track_caller]
pub fn assert_values<const N: usize>(build: BuildSpec, cases: [(MetricId, f64); N]) -> EvalReport {
    assert_values_eps(build, cases.map(|(metric, value)| (metric, value, EPS)))
}

#[track_caller]
pub fn assert_pack<const N: usize>(build: BuildSpec, cases: [(MetricId, f64); N]) -> EvalReport {
    assert_pack_values(&load_pack(), build, cases)
}

#[track_caller]
pub fn pack_eval(build: BuildSpec, metrics: &[MetricId]) -> EvalReport {
    eval_pack(&load_pack(), build, metrics)
}

#[track_caller]
pub fn assert_pack_values<const N: usize>(
    pack: &Arc<GamePack>,
    build: BuildSpec,
    cases: [(MetricId, f64); N],
) -> EvalReport {
    let report = checked(eval_pack(pack, build, &cases.map(|(id, _)| id)));
    for (id, value) in cases {
        approx(report.metrics[&id], value);
    }
    report
}

#[track_caller]
pub fn assert_values_eps<const N: usize>(
    build: BuildSpec,
    cases: [(MetricId, f64, f64); N],
) -> EvalReport {
    let report = checked(eval_build(build, &cases.map(|(metric, ..)| metric)));
    for (metric, expected, tolerance) in cases {
        approx_eps(report.metrics[&metric], expected, tolerance);
    }
    report
}

pub fn empty_pack() -> GamePack {
    GamePack {
        meta: pobr_core::PackMeta {
            schema_version: pobr_core::PACK_SCHEMA_VERSION,
            game_patch: "test".into(),
            realm: "international".into(),
            facts_sha256: "0".repeat(64),
        },
        stats: vec![],
        mods: vec![],
        csd: vec![],
        skill_sets: vec![],
        passives: vec![],
        classes: Default::default(),
        base_items: vec![],
        item_classes: Default::default(),
        skill_levels: vec![],
        monster_levels: vec![],
        monster_varieties: vec![],
        minion_level_scaling: vec![],
        class_overrides: Default::default(),
        socket_grants: Default::default(),
        buff_templates: Default::default(),
        legacies: Default::default(),
        affinities: Default::default(),
        jewel_slots: vec![],
        jewel_radii: Default::default(),
        constants: Default::default(),
        extra_constants: Default::default(),
        gem_effects: Default::default(),
        base_skill_effects: Default::default(),
        specific_gems: Default::default(),
        passive_skills: Default::default(),
        item_granted_skills: Default::default(),
        jewel_limits: Default::default(),
    }
}

pub fn data_path(env_var: &str, filename: &str) -> std::path::PathBuf {
    if let Some(path) = std::env::var_os(env_var) {
        return std::path::PathBuf::from(path);
    }
    let fallback = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../web/public/data")
        .join(filename);
    assert!(
        fallback.is_file(),
        "missing runtime test data: set {env_var} or run `python3 -I scripts/prepare-data.py` ({})",
        fallback.display()
    );
    fallback
}

pub fn load_pack() -> Arc<GamePack> {
    static PACK: LazyLock<Arc<GamePack>> = LazyLock::new(|| {
        let path = data_path("POBR_NEXT_PACK", "game-pack.json");
        let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("read {path:?}: {e}"));
        Arc::new(
            GamePack::from_json_slice(&bytes).unwrap_or_else(|e| panic!("parse {path:?}: {e}")),
        )
    });
    PACK.clone()
}

#[allow(dead_code)]
pub fn load_decoder() -> &'static ClipboardDecoder {
    static DECODER: LazyLock<ClipboardDecoder> =
        LazyLock::new(|| ClipboardDecoder::from_pack(&load_pack()));
    &DECODER
}

pub fn locale(lang: pobr_core::LocaleCode) -> &'static pobr_core::LocalePack {
    use pobr_core::LocaleCode as L;
    static EN: LazyLock<pobr_core::LocalePack> =
        LazyLock::new(|| load_locale("POBR_NEXT_LOCALE_EN", "locale-en.json"));
    static CN: LazyLock<pobr_core::LocalePack> =
        LazyLock::new(|| load_locale("POBR_NEXT_LOCALE_CN", "locale-zh-CN.json"));
    static TW: LazyLock<pobr_core::LocalePack> =
        LazyLock::new(|| load_locale("POBR_NEXT_LOCALE_TW", "locale-zh-TW.json"));
    match lang {
        L::En => &EN,
        L::ZhCn => &CN,
        L::ZhTw => &TW,
    }
}

pub fn load_locale(env_var: &str, filename: &str) -> pobr_core::LocalePack {
    let path = data_path(env_var, filename);
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("read {path:?}: {e}"));
    pobr_core::LocalePack::from_json_slice(&bytes).unwrap_or_else(|e| panic!("parse {path:?}: {e}"))
}

#[track_caller]
pub fn eval_pack(pack: &Arc<GamePack>, build: BuildSpec, metrics: &[MetricId]) -> EvalReport {
    Session::open_with_pack(build, pack.clone())
        .unwrap()
        .eval(metrics)
}

/// Keep the entire predicate and the completeness check at each failure boundary.
#[track_caller]
pub fn assert_rejected(
    report: &EvalReport,
    matches: impl Fn(&pobr_core::UnsupportedEntry) -> bool,
) {
    let gate = &report.coverage_gate;
    assert!(!report.complete, "expected incomplete coverage");
    assert!(gate.unsupported.iter().any(matches), "{gate:?}");
}

pub fn passive_pkt(id: &str, stats: &[(&str, f64)]) -> SourcePacket {
    nonlocal_pkt(id, SourceDomain::Passive, stats)
}

pub fn skill_pkt(id: &str, effect: &str, stats: &[(&str, f64)]) -> SourcePacket {
    nonlocal_pkt(
        id,
        SourceDomain::Skill {
            effect_id: effect.into(),
            set_id: effect.into(),
        },
        stats,
    )
}

pub fn jewellery(id: &str, stats: &[(&str, f64)]) -> SourcePacket {
    nonlocal_pkt(
        id,
        SourceDomain::Item {
            slot: SlotKind::Jewellery,
            is_local_section: false,
        },
        stats,
    )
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

#[track_caller]
pub fn eval_build(build: BuildSpec, metrics: &[MetricId]) -> EvalReport {
    Session::open(build).unwrap().eval(metrics)
}

#[track_caller]
pub fn approx_eps(actual: f64, expected: f64, eps: f64) {
    assert!(
        (actual - expected).abs() <= eps,
        "expected {expected} ± {eps}, got {actual}"
    );
}

#[track_caller]
pub fn approx(actual: f64, expected: f64) {
    approx_eps(actual, expected, EPS);
}

pub const GREATER_AFFINITY: &str = "unique_jewel_conquerors_demand_greater_affinity_selection";

pub fn affinity_jewel(id: &str, choice: f64) -> SourcePacket {
    item_pkt(id, SlotKind::Jewel, &[(GREATER_AFFINITY, choice, false)])
}

pub fn item_pkt(id: &str, slot: SlotKind, stats: &[(&str, f64, bool)]) -> SourcePacket {
    let slots = stats
        .iter()
        .map(|&(stat_id, value, is_local)| StatSlot {
            stat_id: stat_id.into(),
            value,
            is_local,
        })
        .collect();
    item_with_slots(id, slot, slots)
}

pub fn item_with_slots(id: &str, slot: SlotKind, slots: Vec<StatSlot>) -> SourcePacket {
    SourcePacket {
        instance_id: SourceInstanceId(id.into()),
        domain: SourceDomain::Item {
            slot,
            is_local_section: false,
        },
        slots,
        provenance: Default::default(),
    }
}

pub fn entity_item_pkt(
    id: &str,
    slot: SlotKind,
    entity_id: &str,
    is_local_section: bool,
    stats: &[(&str, f64, bool)],
) -> SourcePacket {
    SourcePacket {
        domain: SourceDomain::Item {
            slot,
            is_local_section,
        },
        provenance: Provenance {
            entity_id: entity_id.into(),
            ..Default::default()
        },
        ..item_pkt(id, slot, stats)
    }
}

pub fn local_roll(id: &str, slot: SlotKind, stat: &str, value: f64) -> SourcePacket {
    SourcePacket {
        domain: SourceDomain::Item {
            slot,
            is_local_section: true,
        },
        ..item_pkt(id, slot, &[(stat, value, true)])
    }
}
