//! Regression floors for the current builds' embedded exporter stats.

use pobr_build::{ImportedBuild, calculate_with_data, parse_build};
use pobr_data::catalog::buffs::{BuffDef, BuffModTemplate, BuffModValue, BuffModeGate, VendorRef};
use pobr_parity::accuracy::{TOL, corpus_agreement};

#[test]
fn committed_builds_import_without_missing_items() {
    let current_tree = pobr_gamedata::GameData::new(pobr_gamedata::current_data_dir())
        .tree_version()
        .expect("current tree version");
    let dirs = super::current_builds();
    assert_eq!(dirs.len(), 32);
    for dir in dirs {
        let ImportedBuild { build, report } = super::import(&dir);
        assert_eq!(
            build.tree_version.as_deref(),
            Some(current_tree),
            "{}",
            dir.display()
        );
        let missing: Vec<_> = report.missing_items().collect();
        assert!(missing.is_empty(), "{}: {missing:?}", dir.display());
    }
}

#[test]
fn build_codes_carry_their_reference_stats() {
    for dir in super::current_builds() {
        let stats = super::import(&dir).report.reference_stats;
        for key in ["Life", "TotalDPS", "FireResist"] {
            assert!(stats.contains_key(key), "{}: no {key}", dir.display());
        }
    }
}

#[test]
fn reference_agreement_does_not_regress() {
    let total = corpus_agreement(&super::corpus_dir(), super::parity_data(), false, false)
        .expect("compare current corpus");
    eprintln!(
        "L3 ({}%): {} builds, TotalDPS {}/{}, rows {}/{}",
        TOL * 100.0,
        total.builds,
        total.dps_builds,
        total.builds,
        total.agreeing_rows,
        total.rows
    );

    // Measured on the season's committed 1_0 codes (exported on 1.0.0.4.3) with game data 1.0.1.2.2.
    // PoE2 1.0.1 buffed Cold/Spell passives on sorceress-chronomancer-ice-nova beyond 5% of its 1.0.0.4.3 export.
    // These are the exports in the codes, with no dependency on the vendor pin.
    assert_eq!(total.builds, 32, "every build must reach the comparison");
    assert!(total.rows >= 3005, "lost reference rows ({})", total.rows);
    assert!(
        total.dps_builds >= 13,
        "TotalDPS agrees on {} builds",
        total.dps_builds
    );
    assert!(
        total.agreeing_rows >= 2788,
        "only {}/{} rows agree",
        total.agreeing_rows,
        total.rows
    );
    // Keep distinct floors for offence, ailments, minions and defence so gains
    // in one part of the output cannot hide regressions in these rows.
    for (stat, agreeing, compared) in [
        ("ActionRate", 25, 32),
        ("AverageDamage", 8, 18),
        ("CritChance", 25, 26),
        ("CritMultiplier", 31, 32),
        ("CombinedDPS", 12, 28),
        ("TotalDotDPS", 20, 32),
        ("IgniteDPS", 3, 13),
        ("PoisonDPS", 0, 2),
        ("MinionLife", 4, 4),
        ("MinionTotalDPS", 1, 4),
        ("Life", 32, 32),
        ("Armour", 31, 32),
        ("Evasion", 31, 32),
        ("EnergyShield", 31, 32),
        ("EffectiveBlockChance", 32, 32),
        ("EffectiveSpellBlockChance", 32, 32),
        ("DeflectionRating", 30, 32),
        ("DeflectChance", 30, 32),
        ("SpiritUnreserved", 30, 32),
        ("LifeRegenRecovery", 32, 32),
        ("ManaRegenRecovery", 32, 32),
        ("TotalEHP", 30, 32),
        ("PhysicalMaxHit", 32, 32),
        ("ChaosMaxHit", 32, 32),
    ] {
        let &(actual_agreeing, actual_compared) = total
            .per_stat
            .get(stat)
            .unwrap_or_else(|| panic!("missing {stat} rows"));
        assert!(
            actual_agreeing >= agreeing && actual_compared >= compared,
            "{stat}: {actual_agreeing}/{actual_compared} agree, baseline {agreeing}/{compared}"
        );
    }
}

#[test]
fn amulet_granted_skills_do_not_overdraw_spirit() {
    let data = super::parity_data().reference_data();
    for (base, reserved) in [
        ("Lament Amulet", 0.0),
        ("Portent Amulet", 0.0),
        ("Absent Amulet", 0.0),
        ("Gold Amulet", 100.0),
    ] {
        let xml = format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Sorceress"/>
<Skills>
  <Skill enabled="true"><Gem skillId="ArchmagePlayer" level="20" enabled="true"/></Skill>
  <Skill enabled="true" source="Item:1:Test Beads, {base}" slot="Amulet">
    <Gem skillId="ArchmagePlayer" level="20" enabled="true"/>
  </Skill>
</Skills>
<Items activeItemSet="1"><Item id="1">Rarity: RARE
Test Beads
{base}
Implicits: 1
Grants Skill: Level 20 Archmage
</Item><ItemSet id="1"><Slot name="Amulet" itemId="1"/></ItemSet></Items>
</PathOfBuilding2>"#
        );
        let build = parse_build(&xml).unwrap();
        let out = calculate_with_data(&build, data, &pobr_parity::reference_conditions()).unwrap();
        assert_eq!(out.spirit, 100.0, "{base}");
        assert_eq!(out.spirit_reserved, reserved, "{base}");
        assert_eq!(out.spirit_unreserved, 100.0 - reserved, "{base}");
    }
}

#[test]
fn sanguimantic_rituals_redirects_arcane_surge_regeneration() {
    let mut data = super::parity_data().reference_data().clone();
    // Supply the buff effect in memory. The current pack carries the passive
    // and config input; the test supplies Arcane Surge's 20% more Mana Regeneration.
    data.buff_definitions = vec![BuffDef {
        id: "ArcaneSurge".into(),
        trigger_flag: "Condition:ArcaneSurge".into(),
        mode_gate: BuffModeGate::Combat,
        effect: None,
        mods: vec![BuffModTemplate {
            name: "ManaRegen".into(),
            mod_type: "MORE".into(),
            value: BuffModValue::Literal { value: 20.0 },
            flags: Vec::new(),
            tags: Vec::new(),
        }],
        conditions_set: Vec::new(),
        handler_id: None,
        verified: false,
        vendor_ref: VendorRef {
            file: "synthetic".into(),
            line_start: 0,
            line_end: 0,
            segment_hash: String::new(),
        },
        notes: None,
    }];
    let run = |allocated, surge| {
        let nodes = if allocated { "58215" } else { "" };
        let xml = format!(
            r#"<PathOfBuilding2>
<Build level="90" className="Sorceress"/>
<Tree activeSpec="1"><Spec nodes="{nodes}" treeVersion="1_0"/></Tree>
<Skills><Skill mainActiveSkill="1"><Gem skillId="FireballPlayer" level="20"/></Skill></Skills>
<Config><Input name="buffArcaneSurge" boolean="{surge}"/></Config>
</PathOfBuilding2>"#
        );
        let build = parse_build(&xml).unwrap();
        calculate_with_data(&build, &data, &pobr_parity::reference_conditions()).unwrap()
    };

    let base = run(false, false);
    let surged = run(false, true);
    let allocated = run(true, false);
    let redirected = run(true, true);
    // Sanguimantic Rituals grants 1% Life regeneration and redirects the
    // surge's more-regeneration multiplier from Mana to Life.
    let life_regen = 0.01 * allocated.life;
    let round_tenth = |value: f64| (10.0 * value).round() / 10.0;
    assert_eq!(base.life_regen_recovery, 0.0);
    assert_eq!(allocated.life_regen_recovery, round_tenth(life_regen));
    assert!((surged.mana_regen_recovery - 1.2 * base.mana_regen_recovery).abs() <= 0.1);
    assert_eq!(
        redirected.life_regen_recovery,
        round_tenth(1.2 * life_regen)
    );
    assert_eq!(
        redirected.mana_regen_recovery,
        allocated.mana_regen_recovery
    );
}
