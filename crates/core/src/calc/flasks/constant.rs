//! Reverie changes how a life flask takes effect. It never simulates repeated uses.
use super::{
    BTreeMap, BuildSpec, ConditionKey as C, CoverageGate, Equipped, FlagId, ModView, SlotKind,
    StatSnapshot, T, UnsupLog, V,
};

#[derive(PartialEq, Eq)]
pub(super) enum LifeEffect {
    Normal,
    Disabled,
    Constant,
}

pub(in crate::calc) fn apply_reverie(
    build: &BuildSpec,
    items: &mut [Equipped<'_>],
    snap: &mut StatSnapshot,
    gate: &mut CoverageGate,
) {
    let mut active = false;
    for flask in items.iter_mut().filter(|f| f.base.life > 0) {
        flask.life_effect = LifeEffect::Disabled;
        let mut rarity = build.flask_unique.get(flask.id).copied().into_iter().chain(
            build
                .packets
                .iter()
                .filter(|p| {
                    p.domain.slot() == SlotKind::Flask && p.provenance.entity_id == flask.id
                })
                .filter_map(|p| p.provenance.unique),
        );
        let reason = match rarity.next() {
            Some(first) if rarity.any(|other| other != first) => "conflicting_flask_rarity",
            None => "missing_flask_rarity",
            Some(true) => continue,
            Some(false) => {
                flask.life_effect = LifeEffect::Constant;
                active = true;
                continue;
            }
        };
        gate.unsupported.log0(
            format!("base:{}:{}", flask.index, flask.id),
            flask.id,
            reason,
        );
    }

    // PoB's active Life Flask checkbox also sets recent-use flags.
    snap.conditions.remove(&C::UsedLifeFlaskRecently);
    snap.vars.remove(&V::SecondsSinceLifeFlaskUse);
    if !snap.has_cond(C::UsedManaFlaskRecently) && !snap.has_cond(C::DuringManaFlask) {
        snap.conditions.remove(&C::DuringFlask);
    }
    snap.flask_always_active |= active;
}

pub(super) fn recovery(
    p: ModView<'_>,
    snap: &StatSnapshot,
    life: f64,
    transfer: f64,
    ward: f64,
) -> BTreeMap<String, f64> {
    let mut row = BTreeMap::from([("flask_life_per_second".into(), life)]);
    let mana_per_sec = life * transfer / 100.
        + if p.flag(FlagId::CrossFlaskRecovery, T::NONE) {
            life
        } else {
            0.
        };
    if mana_per_sec > 0. {
        row.insert("flask_mana_per_second".into(), mana_per_sec);
    }
    if ward > 0. {
        row.insert(
            "flask_ward_per_second".into(),
            snap.ward_recovery(life * ward / 100.),
        );
    }
    if p.flag(FlagId::LifeFlaskRecoversEs, T::NONE) {
        row.insert("flask_es_per_second".into(), life);
    }
    row
}
