use std::{collections::BTreeMap, fs, sync::Arc};

use pobr_build::breakdown::detail::{DetailKind, stat_detail};
use pobr_build::{
    BuildData, DataOrchestratorOptions, calculate_with_data_session, display_value,
    extract_display_values, load_runtime_constants, parse_build,
};
use pobr_calc::calc::perform::skill_cooldown_use_rate;
use pobr_gamedata::GameData;

const SUPPLY: &str = "GrenadesPerSecondFromCooldown";
const GRENADE: &str = "ExplosiveGrenadePlayer";
const EXTRA: &[&str] = &[
    "Grenade Skills Fire an additional Projectile",
    "Skills fire 2 additional Projectiles",
];

// Keep the real pack's effects, weapons, and parser rows. The synthetic
// manifest selects the 1.0 rule without pretending to have a 1.0 passive tree.
fn modern_pack(legacy: &BuildData) -> BuildData {
    let root = pobr_gamedata::current_data_dir();
    let files = BTreeMap::from([
        (
            "manifest.json".into(),
            br#"{"schema_version":2,"poe_version":"1.0.0","languages":[],"domains":{"base":[],"overlay":[]}}"#.to_vec(),
        ),
        (
            "base/active_skill_types.json".into(),
            fs::read(root.join("base/active_skill_types.json")).unwrap(),
        ),
        (
            "base/monster_scaling.json".into(),
            fs::read(root.join("base/monster_scaling.json")).unwrap(),
        ),
    ]);
    let view = load_runtime_constants(&GameData::from_memory(files)).unwrap();
    let mut modern = legacy.clone();
    Arc::make_mut(&mut modern.constants).poe_1_0_enemy_rules = view.poe_1_0_enemy_rules;
    modern
}

#[test]
fn grenades_spend_cooldown_per_projectile_in_the_1_0_calcs_detail_only() {
    // Select the real effect after another active skill in the same socket group.
    let calculate = |data: &BuildData, selected, weapon, other, lines: &[&str]| {
        let build = parse_build(&format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Mercenary" mainSocketGroup="1"/>
<Skills><Skill enabled="true" mainActiveSkill="{selected}">
  <Gem skillId="{other}" level="1" enabled="true"/>
  <Gem skillId="{GRENADE}" level="1" enabled="true"/>
</Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
{weapon}
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
</PathOfBuilding2>"#
        ))
        .unwrap();
        let options = DataOrchestratorOptions {
            extra_modifier_texts: lines.iter().map(|line| (*line).into()).collect(),
            ..Default::default()
        };
        calculate_with_data_session(&build, data, &options).unwrap()
    };
    let crossbow = "Makeshift Crossbow";
    let spell = "FrostBombPlayer";
    let legacy = crate::test_data();
    let modern = modern_pack(legacy);
    assert!(!legacy.constants.poe_1_0_enemy_rules);
    assert!(modern.constants.poe_1_0_enemy_rules);
    let old = calculate(legacy, 2, crossbow, spell, EXTRA);
    let new = calculate(&modern, 2, crossbow, spell, EXTRA);
    let one = calculate(&modern, 2, crossbow, spell, &[]);

    let rows = |out: &pobr_calc::calc::OutputTable| {
        extract_display_values(out)
            .into_iter()
            .find(|row| row.id.as_str() == SUPPLY)
    };
    let cadence = |session: &pobr_rules::session::CompletedCalculationSession| {
        let out = session.output();
        (
            out.action_rate,
            out.effective_action_rate,
            skill_cooldown_use_rate(session.env()),
        )
    };
    // Pinned real rows: 5s recharge, 3 stored uses, 1 base projectile.
    // Extra projectiles don't enter the existing frequency or DPS path.
    assert_eq!(new.output().cooldown, 5.0);
    assert_eq!(new.output().cooldown_stored_uses, 3);
    assert_eq!(one.output().projectile_count, 1.0);
    assert_eq!(new.output().projectile_count, 4.0);
    assert_eq!(cadence(&new), cadence(&one));
    assert_eq!(cadence(&new), cadence(&old));
    assert_eq!(new.output().dps, old.output().dps);
    assert_eq!(new.output().dps, one.output().dps);
    assert!(new.env().crossbow_reload.is_none());

    let first = rows(one.output()).unwrap().value;
    assert_eq!(rows(new.output()).unwrap().value, first);
    let detail = stat_detail(&new, SUPPLY).unwrap();
    assert_eq!(detail.kind, DetailKind::Derived);
    let detail = detail.derived.unwrap();
    assert_eq!(detail.inputs[0].id, "Cooldown");
    assert_eq!(detail.inputs[0].value, new.output().cooldown);
    assert_eq!(detail.inputs[1].id, "CooldownUsesPerGrenade");
    assert_eq!(detail.inputs[1].value, 1.0);
    assert_eq!(
        first,
        1.0 / (detail.inputs[0].value * detail.inputs[1].value)
    );
    assert_eq!(detail.context[0].id, "CooldownStoredUses");
    assert_eq!(
        detail.context[0].value,
        f64::from(new.output().cooldown_stored_uses)
    );
    assert_eq!(detail.context[1].id, "GrenadesRequestedPerAction");
    assert_eq!(detail.context[1].value, new.output().projectile_count);
    assert_eq!(detail.context[2].id, "GrenadesFundedByFullStock");
    assert_eq!(detail.context[2].value, detail.context[0].value);
    let one_detail = stat_detail(&one, SUPPLY).unwrap().derived.unwrap();
    assert_eq!(one_detail.context[2].value, one.output().projectile_count);

    let twice = calculate(
        &modern,
        2,
        crossbow,
        spell,
        &[
            EXTRA[0],
            EXTRA[1],
            "Grenades have 50% chance to activate a second time",
        ],
    );
    assert_eq!(twice.output().hit_calcs.dps.grenade, 1.5);
    assert_eq!(cadence(&twice), cadence(&new));
    assert_eq!(rows(twice.output()).unwrap().value, first);
    assert_eq!(
        twice.output().grenades_from_full_stock,
        new.output().grenades_from_full_stock
    );

    let recovered = calculate(
        &modern,
        2,
        crossbow,
        spell,
        &["100% increased Cooldown Recovery Rate"],
    );
    assert_eq!(rows(recovered.output()).unwrap().value, first * 2.0);
    let stocked = calculate(
        &modern,
        2,
        crossbow,
        spell,
        &[EXTRA[0], EXTRA[1], "Grenade Skills have +1 Cooldown Use"],
    );
    assert_eq!(stocked.output().cooldown_stored_uses, 4);
    assert_eq!(stocked.output().grenades_from_full_stock, Some(4.0));
    assert_eq!(rows(stocked.output()).unwrap().value, first);

    // Another crossbow-fired Grenade skill with a cooldown (Flash Grenade) gets the row in 1.0.
    let flash_grenade = calculate(&modern, 1, crossbow, "FlashGrenadePlayer", &[]);
    let flash_supply = rows(flash_grenade.output()).unwrap().value;
    assert!(flash_supply > 0.0);
    assert!(stat_detail(&flash_grenade, SUPPLY).is_some());

    // Legacy, a cooldown spell, a grenade without an active crossbow, and a totem-supported grenade do not.
    let no_crossbow = calculate(&modern, 2, "Wooden Club", spell, &[]);
    let non_grenade = calculate(&modern, 1, crossbow, spell, &[]);
    let mortar_build = parse_build(
        r#"<PathOfBuilding2>
<Build level="80" className="Mercenary" mainSocketGroup="1"/>
<Skills><Skill enabled="true" mainActiveSkill="2">
  <Gem skillId="MetaMortarCannonPlayer" level="1" enabled="true"/>
  <Gem skillId="ExplosiveGrenadePlayer" level="1" enabled="true"/>
</Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Makeshift Crossbow
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
</PathOfBuilding2>"#,
    )
    .unwrap();
    let mortar_grenade =
        calculate_with_data_session(&mortar_build, &modern, &Default::default()).unwrap();
    for session in [old, no_crossbow, non_grenade, mortar_grenade] {
        assert!(rows(session.output()).is_none());
        assert!(stat_detail(&session, SUPPLY).is_none());
        assert_eq!(display_value(session.output(), SUPPLY), 0.0);
    }
}
