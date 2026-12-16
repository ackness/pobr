use serde_json::{Value, json};

#[test]
fn display_ordinals_survive_import_materialization_and_export() {
    let dir = pobr_gamedata::current_data_dir();
    pobr_wasm::init_data_from_dir(dir.to_str().unwrap()).unwrap();
    for (primary, secondary) in [
        ("HighVelocityRoundsAmmoPlayer", "HighVelocityRoundsPlayer"),
        ("WarBannerReservationPlayer", "WarBannerPlayer"),
        ("MetaMirageArcherPlayer", "MirageArcherSpawnPlayer"),
        ("MetaMirageDeadeyePlayer", "MirageDeadeyeSpawnPlayer"),
    ] {
        for (index, expected) in [secondary, primary].iter().enumerate() {
            let ordinal = index + 1;
            let xml = format!(
                r#"<PathOfBuilding2><Build className="Witch" level="90" mainSocketGroup="1"/>
<Skills><Skill mainActiveSkill="{ordinal}"><Gem skillId="{primary}" level="20"/></Skill></Skills>
</PathOfBuilding2>"#
            );
            let code = pobr_build::encode_pob_code(&xml).unwrap();
            let mut decoded: Value =
                serde_json::from_str(&pobr_wasm::decode_build_json(&code).unwrap()).unwrap();
            decoded["socket_groups"][0]
                .as_object_mut()
                .unwrap()
                .remove("active_skill_id");
            let request = json!({
                "character": decoded["character"],
                "socket_groups": decoded["socket_groups"],
                "main_socket_group": decoded["main_socket_group"],
            });
            let exported = pobr_wasm::encode_build_json(&request.to_string()).unwrap();
            let decoded: Value =
                serde_json::from_str(&pobr_wasm::decode_build_json(&exported).unwrap()).unwrap();
            assert_eq!(decoded["socket_groups"][0]["main_active_skill"], ordinal);
            let calculated: Value = serde_json::from_str(
                &pobr_wasm::calculate_build_json(&json!({"pob_code": exported}).to_string())
                    .unwrap(),
            )
            .unwrap();
            assert_eq!(calculated["main_skill"]["skill_id"], *expected);
        }
    }
}

#[test]
fn trap_ordinals_agree_between_localized_catalog_and_calculation() {
    let dir = pobr_gamedata::current_data_dir();
    pobr_wasm::init_data_from_dir(dir.to_str().unwrap()).unwrap();
    let catalog: Vec<Value> =
        serde_json::from_str(&pobr_wasm::localized_gem_catalog_json().unwrap()).unwrap();
    let cases: [(&str, &[&str]); 9] = [
        (
            "ClusterTrapThrowPlayer",
            &["ClusterTrapPlayer", "ClusterTrapThrowPlayer"],
        ),
        (
            "ConcussiveTrapThrowPlayer",
            &["ConcussiveTrapPlayer", "ConcussiveTrapThrowPlayer"],
        ),
        (
            "ElectrocutionTrapThrowPlayer",
            &["ElectrocutionTrapPlayer", "ElectrocutionTrapThrowPlayer"],
        ),
        (
            "FireTrapThrowPlayer",
            &["FireTrapPlayer", "FireTrapThrowPlayer"],
        ),
        (
            "FreezingTrapThrowPlayer",
            &[
                "FreezingTrapPlayer",
                "IceFragmentsFreezingTrapPlayer",
                "FreezingTrapThrowPlayer",
            ],
        ),
        (
            "NullTrapThrowPlayer",
            &[
                "NullTrapPlayer",
                "EngulfedInDarknessPlayer",
                "NullTrapThrowPlayer",
            ],
        ),
        (
            "PoisonTrapThrowPlayer",
            &["PoisonTrapPlayer", "PoisonTrapThrowPlayer"],
        ),
        (
            "ShrapnelTrapThrowPlayer",
            &["ShrapnelTrapPlayer", "ShrapnelTrapThrowPlayer"],
        ),
        ("WeaverTrapThrowPlayer", &["WeaverTrapThrowPlayer"]),
    ];
    let mut groups = String::new();
    for (primary, expected) in cases {
        let entry = catalog
            .iter()
            .find(|row| row["skill_id"] == primary)
            .unwrap();
        assert_eq!(entry["active_effect_ids"], json!(expected), "{primary}");
        let forms: Vec<_> = entry["effect_forms"]
            .as_array()
            .unwrap()
            .iter()
            .map(|form| form["skill_id"].as_str().unwrap())
            .collect();
        assert_eq!(forms, expected, "{primary}");
        groups.push_str(&format!(
            r#"<Skill mainActiveSkill="1"><Gem skillId="{primary}" level="20"/></Skill>"#
        ));
    }

    groups.push_str(
        r#"<Skill mainActiveSkill="1">
<Gem skillId="WeaverTrapThrowPlayer" level="20"/>
<Gem skillId="ClusterTrapThrowPlayer" level="20"/>
<Gem skillId="FreezingTrapThrowPlayer" level="20"/>
<Gem skillId="FireballPlayer" level="20"/>
</Skill>"#,
    );
    let code = pobr_build::encode_pob_code(&format!(
        r#"<PathOfBuilding2><Build className="Huntress" level="90" mainSocketGroup="1"/>
<Skills>{groups}</Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Basket Trap
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items></PathOfBuilding2>"#
    ))
    .unwrap();
    let request = json!({"pob_code": code}).to_string();
    let calculated: Value =
        serde_json::from_str(&pobr_wasm::calculate_build_json(&request).unwrap()).unwrap();
    assert_eq!(calculated["main_skill"]["skill_id"], "ClusterTrapPlayer");
    assert_eq!(calculated["main_skill"]["active_skill_index"], 1);

    let report: Value =
        serde_json::from_str(&pobr_wasm::skill_metrics_json(&request).unwrap()).unwrap();
    let skills = report["skills"].as_array().unwrap();
    let mixed = [
        "WeaverTrapThrowPlayer",
        "ClusterTrapPlayer",
        "ClusterTrapThrowPlayer",
        "FreezingTrapPlayer",
        "IceFragmentsFreezingTrapPlayer",
        "FreezingTrapThrowPlayer",
        "FireballPlayer",
    ];
    for (group_index, expected) in cases
        .into_iter()
        .map(|(_, ids)| ids)
        .chain(std::iter::once(mixed.as_slice()))
        .enumerate()
    {
        let rows: Vec<_> = skills
            .iter()
            .filter(|row| row["group_index"] == group_index)
            .collect();
        assert_eq!(rows.len(), expected.len(), "group {group_index}");
        for (index, (row, skill_id)) in rows.into_iter().zip(expected).enumerate() {
            assert_eq!(row["active_skill_index"], index + 1);
            assert_eq!(row["skill_id"], *skill_id);
            assert_eq!(row["status"], "calculated", "{skill_id}");
        }
    }
}

#[test]
fn per_effect_stat_set_indexes_survive_decode_materialization_and_export() {
    let dir = pobr_gamedata::current_data_dir();
    pobr_wasm::init_data_from_dir(dir.to_str().unwrap()).unwrap();
    let xml = r#"<PathOfBuilding2>
<Build className="Mercenary" ascendClassName="Tactician" level="90" mainSocketGroup="1"/>
<Skills activeSkillSet="1">
  <SkillSet id="1">
    <Skill enabled="true" mainActiveSkill="1">
      <Gem skillId="FragmentationRoundsAmmoPlayer" level="20" quality="20" enabled="true" statSetIndex="nil" variantId="FragmentationRounds">
        <StatSetIndex grantedEffect="FragmentationRoundsPlayer" index="2"/>
      </Gem>
    </Skill>
  </SkillSet>
</Skills>
<Items activeItemSet="1">
  <Item id="1">Rarity: NORMAL
Desolate Crossbow
Implicits: 0</Item>
  <ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet>
</Items>
</PathOfBuilding2>"#;
    let code = pobr_build::encode_pob_code(xml).unwrap();
    let mut decoded: Value =
        serde_json::from_str(&pobr_wasm::decode_build_json(&code).unwrap()).unwrap();
    let gem = &decoded["socket_groups"][0]["gems"][0];
    assert!(gem.get("stat_set_index").is_none(), "{gem}");
    assert_eq!(
        gem["stat_set_indexes"],
        json!({"FragmentationRoundsPlayer": 2})
    );

    decoded["socket_groups"][0]
        .as_object_mut()
        .unwrap()
        .remove("active_skill_id");
    let request = json!({
        "character": decoded["character"],
        "items": decoded["items"]["equipped"],
        "socket_groups": decoded["socket_groups"],
        "main_socket_group": decoded["main_socket_group"],
        "breakdowns": [],
    });
    let direct: Value = serde_json::from_str(
        &pobr_wasm::calculate_build_json(&json!({"pob_code": code, "breakdowns": []}).to_string())
            .unwrap(),
    )
    .unwrap();
    let materialized: Value =
        serde_json::from_str(&pobr_wasm::calculate_build_json(&request.to_string()).unwrap())
            .unwrap();
    assert_eq!(materialized, direct);
    assert_eq!(
        materialized["main_skill"]["skill_id"],
        "FragmentationRoundsPlayer"
    );

    // Both standalone and merged exports preserve the per-effect StatSetIndex and calculation.
    for base_code in [None, Some(code.as_str())] {
        let mut export_req = request.clone();
        if let Some(base) = base_code {
            export_req["base_code"] = json!(base);
        }
        let exported = pobr_wasm::encode_build_json(&export_req.to_string()).unwrap();
        let redecoded: Value =
            serde_json::from_str(&pobr_wasm::decode_build_json(&exported).unwrap()).unwrap();
        assert_eq!(
            redecoded["socket_groups"][0]["gems"][0]["stat_set_indexes"],
            json!({"FragmentationRoundsPlayer": 2})
        );
        let recalculated: Value = serde_json::from_str(
            &pobr_wasm::calculate_build_json(
                &json!({"pob_code": exported, "breakdowns": []}).to_string(),
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(recalculated, direct);
        if base_code.is_some() {
            let merged_xml = pobr_build::decode_pob_code(&exported).unwrap();
            assert!(
                merged_xml.contains(r#"variantId="FragmentationRounds""#),
                "merged export must retain unknown Gem metadata: {merged_xml}"
            );
        }
    }

    // Clearing stat_set_indexes on a merged export replaces the original child element.
    let mut cleared_req = request.clone();
    cleared_req["socket_groups"][0]["gems"][0]
        .as_object_mut()
        .unwrap()
        .remove("stat_set_indexes");
    cleared_req["base_code"] = json!(code);
    let cleared_code = pobr_wasm::encode_build_json(&cleared_req.to_string()).unwrap();
    let cleared_decoded: Value =
        serde_json::from_str(&pobr_wasm::decode_build_json(&cleared_code).unwrap()).unwrap();
    assert!(
        cleared_decoded["socket_groups"][0]["gems"][0]
            .get("stat_set_indexes")
            .is_none()
    );
    let cleared_calc: Value = serde_json::from_str(
        &pobr_wasm::calculate_build_json(
            &json!({"pob_code": cleared_code, "breakdowns": []}).to_string(),
        )
        .unwrap(),
    )
    .unwrap();
    assert_ne!(
        cleared_calc["main_skill"]["combined_dps"],
        direct["main_skill"]["combined_dps"]
    );
}
