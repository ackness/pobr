use pobr_build::{Build, DataOrchestratorOptions, SocketGroup, calculate_with_data_session};
use pobr_calc::calc::OutputTable;
use pobr_data::prelude::DamageType::{self, Chaos, Cold, Fire, Lightning};
use pobr_rules::rules::config_interpreter::ConfigInputValue;

const COLD: &str = "SupportColdInhibitionPlayer";
const FIRE: &str = "SupportFireInhibitionPlayer";
const LIGHTNING: &str = "SupportLightningInhibitionPlayer";
const ANY: &str = "SupportInfusionInhibitionPlayer";
const HELD: [&str; 3] = [
    "conditionHasColdInfusion",
    "conditionHasFireInfusion",
    "conditionHasLightningInfusion",
];

fn set(build: &mut Build, var: &str, value: bool) {
    build
        .config
        .raw_inputs
        .values
        .insert(var.into(), ConfigInputValue::Bool(value));
}

fn run(build: &Build, extras: &[&str]) -> OutputTable {
    calculate_with_data_session(
        build,
        crate::test_data(),
        &DataOrchestratorOptions {
            extra_modifier_texts: extras.iter().map(|line| line.to_string()).collect(),
            ..DataOrchestratorOptions::default()
        },
    )
    .unwrap()
    .output()
    .clone()
}

fn build(group: SocketGroup) -> Build {
    Build::new()
        .add_socket_group(group)
        .with_main_socket_group(1)
}

fn component(output: &OutputTable, damage_type: DamageType) -> f64 {
    output
        .damage_components
        .iter()
        .filter(|damage| damage.damage_type == damage_type)
        .map(|damage| damage.avg())
        .sum()
}

fn close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() <= expected.abs().max(1.0) * 1e-10,
        "expected {expected}, got {actual}"
    );
}

#[test]
fn inhibition_multiplies_only_the_matching_damage_components_while_held() {
    let extras = [
        "Adds 70 to 70 Cold Damage to Spells",
        "Adds 90 to 90 Lightning Damage to Spells",
        "Adds 30 to 30 Chaos Damage to Spells",
    ];
    let host = SocketGroup::new().with_gem_skill("FireballPlayer", 20);
    let bare = run(&build(host.clone()), &extras);
    for (support, held, boosted) in [
        (COLD, HELD[0], &[Fire, Lightning][..]),
        (FIRE, HELD[1], &[Cold, Lightning][..]),
        (LIGHTNING, HELD[2], &[Fire, Cold][..]),
        (ANY, HELD[1], &[Fire, Cold, Lightning, Chaos][..]),
    ] {
        let mut linked = build(host.clone().with_gem_skill(support, 1));
        let absent = run(&linked, &extras);
        if support != ANY {
            for other in HELD.into_iter().filter(|&other| other != held) {
                set(&mut linked, other, true);
            }
        }
        set(&mut linked, held, false);
        let off = run(&linked, &extras);
        set(&mut linked, held, true);
        if support == ANY {
            set(&mut linked, HELD[0], true);
        }
        let on = run(&linked, &extras);
        for kind in [Fire, Cold, Lightning, Chaos] {
            let baseline = component(&bare, kind);
            assert!(baseline > 0.0, "missing {kind:?} for {support}");
            close(component(&absent, kind), baseline);
            close(component(&off, kind), baseline);
            close(
                component(&on, kind),
                baseline * if boosted.contains(&kind) { 1.15 } else { 1.0 },
            );
        }
    }

    let host = SocketGroup::new().with_gem_skill("FrostboltPlayer", 20);
    let bare = run(&build(host.clone()), &extras);
    let mut rejected = build(host.with_gem_skill(LIGHTNING, 1));
    set(&mut rejected, HELD[2], true);
    let rejected = run(&rejected, &extras);
    assert!(bare.total_hit_avg > 0.0);
    close(rejected.total_hit_avg, bare.total_hit_avg);
}

#[test]
fn inhibition_blocks_only_forms_that_consume_its_element() {
    for (skill, blocked, other) in [
        ("IceNovaPlayer", COLD, LIGHTNING),
        ("CometPlayer", FIRE, COLD),
        ("FrostWallPlayer", LIGHTNING, FIRE),
    ] {
        let base = run(&build(SocketGroup::new().with_gem_skill(skill, 20)), &[]);
        let infused = SocketGroup::new().with_gem_skill_stat_set(skill, 20, 2);
        let expected = run(&build(infused.clone()), &[]);
        assert!(base.total_hit_avg > 0.0 && expected.total_hit_avg > 0.0);
        assert!(
            [Fire, Cold, Lightning]
                .into_iter()
                .any(|kind| { (component(&base, kind) - component(&expected, kind)).abs() > 0.1 }),
            "{skill} must have a numerically distinct infused form"
        );
        for support in [blocked, ANY, other] {
            let mut linked = build(infused.clone().with_gem_skill(support, 1));
            let applicable = if support == other { &expected } else { &base };
            let output = run(&linked, &[]);
            linked.socket_groups[0].gem_skills[1].enabled = false;
            let disabled = run(&linked, &[]);
            for kind in [Fire, Cold, Lightning] {
                close(component(&output, kind), component(applicable, kind));
                close(component(&disabled, kind), component(&expected, kind));
            }
        }
    }
}

#[test]
fn inhibition_blocks_arcs_consumed_snapshot_without_treating_held_as_consumed() {
    let arc = SocketGroup::new().with_gem_skill("ArcPlayer", 20);
    let bare = run(&build(arc.clone()), &[]);
    let mut consumed = build(arc.clone());
    set(&mut consumed, "arcLightningInfused", true);
    let infused = run(&consumed, &[]);
    assert!(bare.total_hit_avg > 0.0);
    close(infused.total_hit_avg, bare.total_hit_avg * 2.0);
    assert_eq!(infused.chain_max, bare.chain_max + 6.0);

    for support in [LIGHTNING, ANY, COLD] {
        consumed.socket_groups[0] = arc.clone().with_gem_skill(support, 1);
        let output = run(&consumed, &[]);
        let expected = if support == COLD { &infused } else { &bare };
        close(output.total_hit_avg, expected.total_hit_avg);
        assert_eq!(output.chain_max, expected.chain_max);
    }

    let mut held = build(arc);
    set(&mut held, HELD[2], true);
    close(run(&held, &[]).total_hit_avg, bare.total_hit_avg);
}
