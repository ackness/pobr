//! Power determines the number of attack uses. An observed empowerment selects this use.
use super::{BTreeMap, BuffInput, K, ModStore, StatSnapshot, TagMask as T, TargetSel, UnsupLog};
use crate::{
    ConditionKey as C, CoverageGate, DamageType as D, ScenarioVar as V, SkillStatSetRecord,
};

const STEP: &str = "warcry_empowers_per_X_monster_power";
const CAP: &str = "warcry_empowers_per_X_monster_power_mp_cap";
const MIN: &str = "warcry_minimum_benefit_if_monster_power_present";
#[rustfmt::skip]
const GRANTS: [(&str, C, D); 2] = [
    ("infernal_cry_exerted_attack_all_damage_%_to_gain_as_fire_%", C::InfernalCryEmpowered, D::Fire),
    ("dark_whispers_cry_gain_all_damage_%_as_chaos", C::WhispersEmpowered, D::Chaos),
];

impl SkillStatSetRecord {
    pub(crate) fn empowering_cry(&self) -> bool {
        self.constant(STEP) > 0.
            && self.skill_types.iter().any(|t| t == "Duration")
            && !self.skill_types.iter().any(|t| t == "Hit")
    }
}

pub(super) struct Warcry {
    step: f64,
    cap: f64,
    source: C,
    gain: f64,
    share: Option<[f64; 3]>,
}

impl Warcry {
    pub(super) fn take(stats: &mut BTreeMap<&str, f64>) -> Option<Self> {
        let (id, source, _) = GRANTS
            .into_iter()
            .find(|&(id, ..)| stats.contains_key(id))?;
        let (step, cap) = (*stats.get(STEP)?, *stats.get(CAP)?);
        if step <= 0. || cap < step || stats.get(MIN) != Some(&1.) {
            return None;
        }
        for key in [STEP, CAP, MIN, "warcry_count_power_from_enemies"] {
            stats.remove(key);
        }
        let keys = [
            "dark_whispers_cry_share_%_damage",
            "dark_whispers_cry_damage_shared_per_affected_target_+%_final",
            "dark_whispers_cry_damage_shared_per_affected_target_+%_final_min",
        ];
        let share = keys
            .iter()
            .all(|k| stats.contains_key(k))
            .then(|| keys.map(|k| stats.remove(k).unwrap()));
        Some(Self {
            share,
            step,
            cap,
            source,
            gain: stats.remove(id)?,
        })
    }
}

pub(in crate::calc) fn empower(
    buffs: &[BuffInput],
    reports: &mut BTreeMap<String, BTreeMap<String, f64>>,
    mods: &ModStore,
    snap: &mut StatSnapshot,
    ctx: T,
    gate: &mut CoverageGate,
) {
    for (id, source, element) in GRANTS {
        let active = snap.has_cond(source);
        let Some((buff, cry)) = buffs.iter().find_map(|b| {
            let cry = b.cry.as_ref()?;
            (cry.source == source).then_some((b, cry))
        }) else {
            if active {
                gate.unsupported
                    .log0("scenario", id, "missing_warcry_source");
            }
            continue;
        };
        let row = reports.get_mut(&buff.id).expect("settled warcry");
        let p = mods
            .view(TargetSel::Player, snap)
            .for_skill(&buff.local.mods);
        let tags = buff.tags;
        let l = &buff.local;
        row.insert("empowered_gain_pct".into(), cry.gain);
        if let Some([share, per, min]) = cry.share {
            let targets = snap.var(V::LinkedTargets).floor();
            let loss = if targets >= 2. {
                share * (1. + (per * targets).max(min) / 100.)
            } else {
                0.
            };
            row.insert("linked_loss_pct".into(), loss);
        }
        let power = snap.vars.get(&V::WarcryPower).map(|&raw| {
            // The client description has a literal floor, independent of the flag's stored value.
            let min = if p.flag(crate::FlagId::WarcryMinimum, tags) {
                10.
            } else {
                0.
            };
            let n = (raw * p.mult(K::WarcryPower, tags)).max(min);
            let base = (n.min(cry.cap) / cry.step).floor().max(f64::from(n > 0.));
            let uses = if n > 0. {
                (base + p.base(K::ExertedAttacks, tags)) / (1. - l.retain)
            } else {
                0.
            };
            row.insert("warcry_power".into(), n);
            row.insert("empowered_attacks".into(), uses);
            if l.rage > 0. {
                row.insert("rage_per_warcry".into(), l.rage * (n / 5.).floor());
            }
            n
        });
        if !active {
            continue;
        }
        let melee = ctx.matches(T::MELEE, T::TRIGGERED);
        if !ctx.matches(T::ATTACK, T::TOTEM) || element == D::Fire && !melee || power == Some(0.) {
            gate.unsupported.log0(&buff.id, id, "invalid_empowerment");
            continue;
        }
        snap.conditions.insert(C::EmpoweredAttack);
        snap.gain_all_as[element.idx()] += cry.gain;
    }
}
