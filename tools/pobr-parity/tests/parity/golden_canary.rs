//! Targeted 5% checks against the exports in current build codes.

use pobr_build::{DataOrchestratorOptions, calculate_with_data, parse_build};
use pobr_parity::accuracy::TOL;
use pobr_parity::{ReferenceRow, compare_build_to_reference, reference_conditions};

fn rows(name: &str) -> Vec<ReferenceRow> {
    let dirs: Vec<_> = super::current_builds()
        .into_iter()
        .filter(|dir| dir.file_name().unwrap().to_string_lossy().contains(name))
        .collect();
    let [dir] = dirs.as_slice() else {
        panic!("{name} must identify exactly one current build");
    };
    let imported = super::import(dir);
    let data = super::parity_data().reference_data();
    let out = calculate_with_data(&imported.build, data, &reference_conditions())
        .unwrap_or_else(|e| panic!("{name}: {e}"));
    assert!(out.life.is_finite() && out.life > 0.0, "{name}");
    assert!(out.mana.is_finite() && out.dps.is_finite(), "{name}");
    compare_build_to_reference(&imported.build, data, &out, &imported.report)
}

fn row<'a>(rows: &'a [ReferenceRow], stat: &str) -> &'a ReferenceRow {
    rows.iter()
        .find(|row| row.id == stat)
        .unwrap_or_else(|| panic!("missing reference row {stat}"))
}

fn assert_agrees(name: &str, rows: &[ReferenceRow], positive: &[&str]) {
    for &stat in positive {
        let row = row(rows, stat);
        assert!(row.reference > 0.0 && row.pobr > 0.0, "{name}: {row:?}");
        assert!(row.agrees(TOL), "{name}: {row:?}");
    }
}

#[test]
fn current_damage_and_defence_canaries() {
    for (name, stats) in [
        (
            "shadow-assassin-ice-shot",
            &[
                "Life",
                "Evasion",
                "EnergyShield",
                "CritChance",
                "CritMultiplier",
                "AverageBurstDamage",
                "TotalDPS",
            ][..],
        ),
        // PoE2 1.0.1 buffed Breath of Ice / cold_penetration / Frostwalker / Potent Incantation,
        // shifting AverageBurstDamage (+6.5%) and TotalDPS (+8.4%) beyond 5% of the 1.0.0.4.3 export.
        (
            "sorceress-chronomancer-ice-nova",
            &["EnergyShield", "Mana", "CritChance"],
        ),
        (
            "duelist-master-at-arms-pounce",
            &["Life", "Armour", "ActionRate", "TotalDPS"],
        ),
        (
            "duelist-master-at-arms-oil-grenade",
            &["Armour", "AverageBurstDamage", "ActionRate", "TotalDPS"],
        ),
        (
            "monk-acolyte-of-chayula-lightning-warp",
            &["Life", "ActionRate", "TotalDPS"],
        ),
        ("shadow-infiltrator-pounce", &["IgniteDPS", "TotalDotDPS"]),
    ] {
        assert_agrees(name, &rows(name), stats);
    }
}

#[test]
fn current_block_spirit_ward_and_deflection_canaries() {
    for (name, stats) in [
        (
            "shield-wall-18dc5c0abec2",
            &[
                "Armour",
                "EffectiveBlockChance",
                "EffectiveSpellBlockChance",
                "Spirit",
            ][..],
        ),
        (
            "shield-wall-daf2edf6a2f0",
            &[
                "Armour",
                "EffectiveBlockChance",
                "EffectiveSpellBlockChance",
                "Spirit",
            ],
        ),
        (
            "shadow-infiltrator-mana-remnants",
            &["DeflectionRating", "DeflectChance", "Spirit"],
        ),
        (
            "shadow-infiltrator-sniper-s-mark",
            &["DeflectionRating", "DeflectChance", "Spirit"],
        ),
        (
            "monk-acolyte-of-chayula-entangle",
            &["Ward", "WardRegenRecovery", "TotalEHP", "PhysicalMaxHit"],
        ),
    ] {
        assert_agrees(name, &rows(name), stats);
    }
    let unshielded = rows("sorceress-chronomancer-ice-nova");
    for stat in [
        "EffectiveBlockChance",
        "EffectiveSpellBlockChance",
        "DeflectionRating",
        "DeflectChance",
    ] {
        let row = row(&unshielded, stat);
        assert_eq!(row.reference, 0.0, "{row:?}");
        assert_eq!(row.pobr, 0.0, "{row:?}");
    }
}

#[test]
fn chaos_inoculation_preserves_chaos_immunity() {
    let name = "monk-acolyte-of-chayula-thunderstorm";
    let rows = rows(name);
    assert_agrees(
        name,
        &rows,
        &["Life", "EnergyShield", "TotalEHP", "PhysicalMaxHit"],
    );
    assert_eq!(row(&rows, "Life").pobr, 1.0);
    let chaos = row(&rows, "ChaosMaxHit");
    assert_eq!(chaos.reference, f64::INFINITY);
    assert_eq!(chaos.pobr, f64::INFINITY);
}

#[test]
fn panel_and_effective_fire_damage_use_their_respective_enemy_conditions() {
    let build = parse_build(
        r#"<PathOfBuilding2>
<Build level="80" className="Sorceress" mainSocketGroup="1"/>
<Skills><Skill mainActiveSkill="1"><Gem skillId="FireballPlayer" level="20"/></Skill></Skills>
<Config><Input name="enemyFireResist" number="50"/></Config>
</PathOfBuilding2>"#,
    )
    .unwrap();
    let data = super::parity_data().reference_data();
    let options = reference_conditions();
    let panel = calculate_with_data(
        &build,
        data,
        &DataOrchestratorOptions {
            mode_effective: false,
            ..options.clone()
        },
    )
    .unwrap();
    let effective = calculate_with_data(&build, data, &options).unwrap();
    // Fireball's pure fire hit loses half its damage at 50% resistance,
    // with the character's speed, critical chance and resource pools unchanged.
    assert!(panel.dps > 0.0);
    assert!((effective.dps / panel.dps - 0.5).abs() < 1e-8);
    assert_eq!(effective.action_rate, panel.action_rate);
    assert_eq!(effective.crit_chance, panel.crit_chance);
    assert_eq!(effective.life, panel.life);
    assert_eq!(effective.mana, panel.mana);
}
