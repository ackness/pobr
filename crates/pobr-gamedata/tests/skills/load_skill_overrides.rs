//! Integration test for loading + merging `overlay/skill_overrides.json`
//! (real repo data).
//!
//! Migration invariant: `base/granted_effect_levels.json` /
//! `base/granted_effect_stat_sets.json` are **pure adapter output**;
//! vendor values the `.dat` can't provide are merged in from the overlay
//! at load time — this test locks "plain base + the value in effect after
//! merge" value-equal to the historical hand-patched base (aggregate row
//! counts + representative skill point values).
//!
//! Channel narrowing: critChance / attackSpeedMultiplier were switched to
//! reading the `.dat` table columns directly into base/
//! (GrantedEffectStatSetsPerLevel's two crit columns /
//! GrantedEffectsPerLevel's `AttackSpeedMultiplier`), switched over after
//! the historical overlay values (3911 + 3578 entries) were verified
//! value-equal; the overlay sidecar now only has base_multiplier
//! (per-level) + skill_attack_speed_more (a statSet constant). Reading the
//! table column directly **adds** values for monster/non-vendor skills
//! beyond vendor's coverage (crit +2180 rows, attspd +678 rows) — for
//! skills vendor already covers, there are zero additions and zero drift
//! (T4.3 verified).

use pobr_gamedata::GameData;

fn repo_game_data() -> GameData {
    GameData::new(pobr_gamedata::repo_data_root().join(pobr_gamedata::data_version()))
}

/// The overlay document loads, and has already been narrowed to two stat
/// kinds (crit/attspd switched to reading the table column directly, and
/// must no longer appear in the sidecar — their appearance would mean the
/// extract script regressed).
#[test]
fn loads_skill_overrides_overlay() {
    let overrides = repo_game_data()
        .skill_overrides()
        .expect("skill_overrides overlay should load")
        .expect("repo data pack should include overlay/skill_overrides.json");
    let has = |stat: &str| overrides.overrides.iter().any(|o| o.stat == stat);
    assert!(has("base_multiplier"));
    assert!(has("skill_attack_speed_more"));
    assert!(
        has("dot_is_area"),
        "the dotIs* extraction section must not regress"
    );
    assert!(
        !has("crit_chance"),
        "crit is already table-column direct-read, must not flow back into overlay"
    );
    assert!(
        !has("attack_speed_multiplier"),
        "attspd is already table-column direct-read, must not flow back into overlay"
    );
}

/// Structural invariants across merged `granted_effect_levels` channels.
///
/// Exact per-row merge counts live on synthetic fixtures (`synthetic_level_channel_counts`),
/// while real game-data integration checks verify that every table-direct and overlay
/// channel is populated, trivial defaults (`0` / `100%`) never leak into `Some(...)`,
/// and `level_requirement` remains absent (`None`).
#[test]
fn merged_levels_match_historical_coverage() {
    let levels = repo_game_data()
        .granted_effect_levels()
        .expect("load + merge granted_effect_levels");

    let count = |f: fn(&pobr_data::catalog::SkillLevelDef) -> bool| {
        levels.values().flatten().filter(|r| f(r)).count()
    };
    assert!(count(|r| r.crit_chance.is_some()) > 0);
    assert!(count(|r| r.attack_speed_multiplier.is_some()) > 0);
    assert!(count(|r| r.base_multiplier.is_some()) > 0);
    assert!(count(|r| r.mana_multiplier.is_some()) > 0);
    assert!(count(|r| r.spirit_reservation_flat.is_some()) > 0);
    assert!(count(|r| r.reservation_multiplier.is_some()) > 0);
    assert!(count(|r| r.stored_uses.is_some()) > 0);
    assert_eq!(count(|r| r.level_requirement.is_some()), 0);

    for (effect_id, rows) in &levels {
        assert!(
            !rows.is_empty(),
            "{effect_id} must have at least one level row"
        );
        for row in rows {
            if let Some(crit) = row.crit_chance {
                assert!(
                    crit.is_finite(),
                    "{effect_id}: non-finite crit_chance {crit}"
                );
            }
            if let Some(attspd) = row.attack_speed_multiplier {
                assert!(
                    attspd.is_finite() && attspd != 0.0,
                    "{effect_id}: trivial/non-finite attack_speed_multiplier {attspd}"
                );
            }
            if let Some(base_mult) = row.base_multiplier {
                assert!(
                    base_mult.is_finite() && (base_mult - 1.0).abs() > 1e-9,
                    "{effect_id}: trivial/non-finite base_multiplier {base_mult}"
                );
            }
            if let Some(mana_mult) = row.mana_multiplier {
                assert!(
                    mana_mult.is_finite() && mana_mult != 0.0,
                    "{effect_id}: trivial/non-finite mana_multiplier {mana_mult}"
                );
            }
            if let Some(spirit) = row.spirit_reservation_flat {
                assert!(
                    spirit.is_finite() && spirit != 0.0,
                    "{effect_id}: trivial/non-finite spirit_reservation_flat {spirit}"
                );
            }
            if let Some(res_mult) = row.reservation_multiplier {
                assert!(
                    res_mult.is_finite() && res_mult != 0.0,
                    "{effect_id}: trivial/non-finite reservation_multiplier {res_mult}"
                );
            }
            if let Some(uses) = row.stored_uses {
                assert!(uses > 0, "{effect_id}: trivial zero stored_uses");
            }
        }
    }
}

#[test]
fn synthetic_level_channel_counts() {
    use pobr_data::catalog::SkillLevelDef;
    use pobr_data::catalog::skill_overrides::{SkillOverrideEntry, SkillOverridesDef};
    use pobr_gamedata::domains::skill_overrides::apply_level_overrides;
    use std::collections::BTreeMap;

    let bare = |level: u32| SkillLevelDef {
        level,
        cooldown_ms: None,
        attack_time_ms: None,
        cost_amounts: Vec::new(),
        attack_speed_multiplier: None,
        base_multiplier: None,
        crit_chance: None,
        level_requirement: None,
        mana_multiplier: None,
        spirit_reservation_flat: None,
        reservation_multiplier: None,
        stored_uses: None,
    };
    let mut r1 = bare(1);
    r1.crit_chance = Some(7.0);
    r1.mana_multiplier = Some(20.0);
    r1.stored_uses = Some(1);
    let mut r2 = bare(2);
    r2.crit_chance = Some(7.0);
    r2.attack_speed_multiplier = Some(-25.0);
    r2.spirit_reservation_flat = Some(30.0);
    r2.reservation_multiplier = Some(-10.0);

    let mut levels = BTreeMap::from([
        ("SkillA".to_string(), vec![r1, r2]),
        ("SkillB".to_string(), vec![bare(1)]),
    ]);
    let overrides = SkillOverridesDef {
        overrides: vec![
            SkillOverrideEntry {
                skill: "SkillA".into(),
                stat: "base_multiplier".into(),
                stat_set: None,
                value: None,
                per_level: Some(vec![(1, 1.2), (2, 1.0)]),
                stat_id: None,
            },
            SkillOverrideEntry {
                skill: "SkillB".into(),
                stat: "base_multiplier".into(),
                stat_set: None,
                value: Some(1.5),
                per_level: None,
                stat_id: None,
            },
        ],
    };
    apply_level_overrides(&mut levels, &overrides).unwrap();

    let count = |f: fn(&SkillLevelDef) -> bool| levels.values().flatten().filter(|r| f(r)).count();
    assert_eq!(count(|r| r.crit_chance.is_some()), 2);
    assert_eq!(count(|r| r.attack_speed_multiplier.is_some()), 1);
    // Level 2 of SkillA has trivial 1.0 base_multiplier -> normalized to None; SkillA L1 + SkillB L1 = 2.
    assert_eq!(count(|r| r.base_multiplier.is_some()), 2);
    assert_eq!(count(|r| r.mana_multiplier.is_some()), 1);
    assert_eq!(count(|r| r.spirit_reservation_flat.is_some()), 1);
    assert_eq!(count(|r| r.reservation_multiplier.is_some()), 1);
    assert_eq!(count(|r| r.stored_uses.is_some()), 1);
    assert_eq!(count(|r| r.level_requirement.is_some()), 0);
}

/// Representative point values (compared line-for-line against vendor PoB2 Lua).
#[test]
fn merged_levels_spot_values() {
    let data = repo_game_data();
    let levels = data.granted_effect_levels().expect("load the level domain");

    // Flicker Strike: attackSpeedMultiplier -50 (same value at every level).
    let flicker = &levels["FlickerStrikePlayer"];
    assert!(
        flicker
            .iter()
            .all(|r| r.attack_speed_multiplier == Some(-50.0))
    );

    // Arc: critChance 9 (same value at every level).
    let arc = &levels["ArcPlayer"];
    assert!(arc.iter().all(|r| r.crit_chance == Some(9.0)));

    // RisenArbalestSnipe: vendor only has baseMultiplier 2.65 at L1 — the
    // per_level breakdown must not wrongly fill in the missing levels
    // (a regression anchor for the compression-condition fix).
    let snipe = &levels["RisenArbalestSnipe"];
    assert_eq!(snipe[0].base_multiplier, Some(2.65));
    assert!(snipe[1..].iter().all(|r| r.base_multiplier.is_none()));

    // Level-field-family point values (compared line-for-line against
    // vendor Data/Skills/*.lua):
    // Acrimony support: manaMultiplier 10 (sup_int.lua's `manaMultiplier = 10`).
    let acrimony = &levels["SupportAcrimonyPlayer"];
    assert_eq!(acrimony[0].mana_multiplier, Some(10.0));
    // Alchemist's Boon (a sustained effect): spiritReservationFlat 30.
    let boon = &levels["AlchemistsBoonPlayer"];
    assert_eq!(boon[0].spirit_reservation_flat, Some(30.0));
    // Impurity: manaMultiplier -100 + reservationMultiplier -100 (both
    // multipliers normalized while preserving sign).
    let impurity = &levels["ImpurityPlayer"];
    assert_eq!(impurity[0].mana_multiplier, Some(-100.0));
    assert_eq!(impurity[0].reservation_multiplier, Some(-100.0));

    // statSet-level: Flicker's inherent attack speed MORE 285 (a PoB2
    // baseMods constant).
    let sets = data.skill_stat_sets().expect("load the stat-set domain");
    let flicker_set = sets
        .iter()
        .find(|s| s.effect_id == "FlickerStrikePlayer")
        .and_then(|def| def.sets.first())
        .expect("FlickerStrikePlayer primary stat-set should exist");
    assert_eq!(flicker_set.skill_attack_speed_more, Some(285.0));

    //  dotIs* boolean — vendor's only full-data entry, TornadoShotPlayer's
    // statSets[2] ("Tornado")'s dotIsArea, matches TornadoShotNovaPlayer's
    // set by vendor index; the primary set keeps the conservative default
    // (unverified, all false).
    let tornado = sets
        .iter()
        .find(|s| s.effect_id == "TornadoShotPlayer")
        .expect("TornadoShotPlayer stat-set should exist");
    let nova = tornado
        .sets
        .iter()
        .find(|s| s.set_id == "TornadoShotNovaPlayer")
        .expect("Tornado-form set should exist");
    assert!(
        nova.dot_flags.area,
        "dotIsArea should match vendor statSets[2]"
    );
    assert!(nova.dot_flags.verified);
    assert!(
        tornado.sets[0].dot_flags.is_default(),
        "the primary set (Impact) is unverified, conservative default"
    );

    //  explodeCorpse boolean (vendor statSet baseMods, act_int.lua:5287;
    // CalcOffence.lua:2213's corpse-explosion base-damage gate) —
    // DetonateDeadPlayer's primary set matches; skills without this
    // baseMod keep the default false.
    let dd = sets
        .iter()
        .find(|s| s.effect_id == "DetonateDeadPlayer")
        .expect("DetonateDeadPlayer stat-set should exist");
    assert!(dd.sets[0].explode_corpse, "DD's primary set explodeCorpse");
    assert!(
        !flicker_set.explode_corpse,
        "a skill with no baseMod defaults to false"
    );
}

/// Plain base doesn't contain overlay-exclusive fields — ensures these
/// values only ever come from the merge, with no more hand-patched drift.
/// The overlay-exclusive fields have since narrowed to base_multiplier (level
/// domain) + skill_attack_speed_more (statSet domain); crit / attspd are
/// already base fields read directly from the table columns, so they're
/// outside this assertion's scope.
#[test]
fn pure_base_has_no_overlay_fields() {
    // Builds a temp data directory without an overlay (base symlinked to
    // the repo's files, avoiding a large-file copy).
    let dir = std::env::temp_dir().join(format!(
        "pobr-gamedata-skill-overrides-pure-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("base")).unwrap();
    let repo_base = pobr_gamedata::repo_data_root()
        .join(pobr_gamedata::data_version())
        .join("base");
    for f in [
        "granted_effect_levels.json",
        "granted_effect_stat_sets.json",
    ] {
        std::os::unix::fs::symlink(repo_base.join(f), dir.join("base").join(f)).unwrap();
    }

    let data = GameData::new(&dir);
    assert!(
        data.skill_overrides().unwrap().is_none(),
        "should return None when there's no overlay file (behavior = plain base)"
    );
    let levels = data
        .granted_effect_levels()
        .expect("plain base should load");
    assert!(
        levels
            .values()
            .flatten()
            .all(|r| r.base_multiplier.is_none()),
        "plain base must not contain base_multiplier (that column doesn't exist in the .dat export, the value only comes from the overlay merge)"
    );
    // The table-column-direct-read fields **should** exist in plain base
    // (unrelated to overlay) — anchors that the channel switchover can't
    // regress.
    assert!(
        levels.values().flatten().any(|r| r.crit_chance.is_some()),
        "crit_chance is a table-column direct-read base field (M1-T4.3), plain base must not be empty"
    );
    assert!(
        levels
            .values()
            .flatten()
            .any(|r| r.attack_speed_multiplier.is_some()),
        "attack_speed_multiplier is a table-column direct-read base field (M1-T4.3), plain base must not be empty"
    );
    let sets = data
        .skill_stat_sets()
        .expect("plain base stat-set should load");
    assert!(
        sets.iter()
            .flat_map(|s| &s.sets)
            .all(|s| s.skill_attack_speed_more.is_none())
    );
}
