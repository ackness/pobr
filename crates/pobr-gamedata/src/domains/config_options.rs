//! PoBR calculation options and the optional `overlay/config_options.json`
//! compatibility catalog, both using [`pobr_data::catalog::config_def`].

use std::collections::BTreeMap;
use std::sync::LazyLock;

use pobr_data::catalog::config_def::{
    ConfigEffect, ConfigInputType, ConfigOptionDef, ConfigOptionsDef,
};
use pobr_data::catalog::value_expr::{EffectTarget, ValueExpr};

use crate::{GameData, LoadError};

/// PoBR-owned config options (`config_options/*_config_options.json` next to
/// this module), compiled in so native and staged-memory loaders see the same
/// set. They are engine code, not data-pack input: they count toward the
/// engine identity, not the data identity. Each file replaces catalog entries
/// with the same `var`. Every such file in that directory must be listed here
/// (checked by a unit test).
const OWNED_CONFIG_OPTIONS: &[(&str, &str)] = &[
    (
        "archon_config_options.json",
        include_str!("config_options/archon_config_options.json"),
    ),
    // Standing on ground is per actor, not inferred for the player's allies.
    (
        "consecrated_ground_config_options.json",
        include_str!("config_options/consecrated_ground_config_options.json"),
    ),
    (
        "beira_config_options.json",
        include_str!("config_options/beira_config_options.json"),
    ),
    (
        "cadiro_config_options.json",
        include_str!("config_options/cadiro_config_options.json"),
    ),
    (
        "combo_config_options.json",
        include_str!("config_options/combo_config_options.json"),
    ),
    (
        "event_trigger_config_options.json",
        include_str!("config_options/event_trigger_config_options.json"),
    ),
    (
        "energy_config_options.json",
        include_str!("config_options/energy_config_options.json"),
    ),
    (
        "resource_config_options.json",
        include_str!("config_options/resource_config_options.json"),
    ),
    (
        "remnant_pickup_config_options.json",
        include_str!("config_options/remnant_pickup_config_options.json"),
    ),
    (
        "volatility_config_options.json",
        include_str!("config_options/volatility_config_options.json"),
    ),
    (
        "enemy_encounter_config_options.json",
        include_str!("config_options/enemy_encounter_config_options.json"),
    ),
    (
        "enemy_type_and_consumption_config_options.json",
        include_str!("config_options/enemy_type_and_consumption_config_options.json"),
    ),
    (
        "defence_config_options.json",
        include_str!("config_options/defence_config_options.json"),
    ),
    (
        "mechanics_config_options.json",
        include_str!("config_options/mechanics_config_options.json"),
    ),
];

/// Quest reward variables retired in 1.0 and excluded from UI and calculation.
pub const RETIRED_1_0_QUEST_VARS: &[&str] = &["questInterlude 2QimahSeven Pillars"];

/// Calculation options available without a compatibility catalog for the active ruleset.
pub fn owned_config_options_for_rules(poe_1_0: bool) -> &'static [ConfigOptionDef] {
    static LEGACY_OPTIONS: LazyLock<Vec<ConfigOptionDef>> =
        LazyLock::new(|| calculation_options(Vec::new(), false));
    static ONE_ZERO_OPTIONS: LazyLock<Vec<ConfigOptionDef>> =
        LazyLock::new(|| calculation_options(Vec::new(), true));
    if poe_1_0 {
        ONE_ZERO_OPTIONS.as_slice()
    } else {
        LEGACY_OPTIONS.as_slice()
    }
}

fn calculation_options(compatibility: Vec<ConfigOptionDef>, poe_1_0: bool) -> Vec<ConfigOptionDef> {
    let mut options: BTreeMap<_, _> = compatibility
        .into_iter()
        .map(|option| (option.var.clone(), option))
        .collect();
    if poe_1_0 {
        let patch: ConfigOptionsDef =
            serde_json::from_slice(include_str!("config_options/poe_1_0.json").as_bytes())
                .expect("bundled 1.0 config options are valid");
        for option in patch.options {
            options.entry(option.var.clone()).or_insert(option);
        }
    }
    for (name, text) in OWNED_CONFIG_OPTIONS {
        let file_name: &str = name;
        if poe_1_0 && file_name == "volatility_config_options.json" {
            continue;
        }
        let owned: ConfigOptionsDef = serde_json::from_slice(text.as_bytes())
            .unwrap_or_else(|err| panic!("bundled {name} is invalid: {err}"));
        for option in owned.options {
            if file_name == "enemy_encounter_config_options.json" {
                options.entry(option.var.clone()).or_insert(option);
            } else {
                options.insert(option.var.clone(), option);
            }
        }
    }
    for mut option in enemy_encounter_options() {
        if let Some(display) = options.remove(&option.var) {
            option.section = display.section;
            option.label = display.label;
            option.tooltip = display.tooltip;
            option.list_options = display.list_options;
            option.visibility = display.visibility;
        }
        options.insert(option.var.clone(), option);
    }
    options.into_values().collect()
}

/// Interpret an explicitly configured opponent using the game stat families
/// `base_{fire,cold,lightning,chaos}_damage_resistance_%`, `monster_base_block_%`
/// and `additional_physical_damage_reduction_%`. Resistances supply the base
/// before debuffs. The tier selector chooses a PoBR encounter preset.
fn enemy_encounter_options() -> impl Iterator<Item = ConfigOptionDef> {
    use ConfigInputType::{CountAllowZero, Integer, List};

    [
        ("enemyFireResist", CountAllowZero, "FireResist", true),
        ("enemyColdResist", CountAllowZero, "ColdResist", true),
        (
            "enemyLightningResist",
            CountAllowZero,
            "LightningResist",
            true,
        ),
        ("enemyChaosResist", CountAllowZero, "ChaosResist", true),
        ("enemyBlockChance", CountAllowZero, "BlockChance", false),
        (
            "enemyPhysicalReduction",
            Integer,
            "PhysicalDamageReduction",
            true,
        ),
    ]
    .map(|(var, input_type, name, enemy_source)| ConfigOptionDef {
        effects: vec![ConfigEffect {
            target: EffectTarget::Enemy,
            name: name.into(),
            mod_type: "BASE".into(),
            value: Some(ValueExpr::input()),
            value_bool: None,
            value_text: None,
            list_value: None,
            emit_if: None,
            tags: Vec::new(),
            flags: Vec::new(),
            keyword_flags: Vec::new(),
            source: enemy_source.then(|| "EnemyConfig".into()),
        }],
        ..encounter_option(var, input_type)
    })
    .into_iter()
    .chain(std::iter::once(ConfigOptionDef {
        handler_id: Some("config:enemyIsBoss".into()),
        ..encounter_option("enemyIsBoss", List)
    }))
}

fn encounter_option(var: &str, input_type: ConfigInputType) -> ConfigOptionDef {
    ConfigOptionDef {
        var: var.into(),
        input_type,
        section: "Enemy Stats".into(),
        label: None,
        tooltip: None,
        default: None,
        list_options: Vec::new(),
        visibility: Default::default(),
        imply_conditions: Vec::new(),
        effects: Vec::new(),
        option_effects: BTreeMap::new(),
        handler_id: None,
        handler_reason: None,
        verified: true,
    }
}

impl GameData {
    /// Pack order and extension fields are preserved for the configuration UI.
    pub fn effective_config_rows(&self) -> Result<Vec<serde_json::Value>, LoadError> {
        use serde_json::json;
        let mut rows = self.raw_config_options()?;
        let poe_1_0 = self.uses_1_0_enemy_rules()?;
        if poe_1_0 {
            // Old build codes keep the saved stack count, not a fictional amount of stored Life.
            // Qimah Seven Pillars rewards were removed in 1.0.0.
            rows.retain(|row| {
                row["var"]
                    .as_str()
                    .is_none_or(|var| !RETIRED_1_0_QUEST_VARS.contains(&var))
                    && (row["var"] != "conditionCorruptingCryStages"
                        || !row["effects"].as_array().is_some_and(|effects| {
                            effects.len() == 1
                                && effects[0]["name"] == "Multiplier:CorruptingCryStageAfterFirst"
                        }))
            });
            #[derive(serde::Deserialize)]
            struct PatchOptions {
                options: Vec<serde_json::Value>,
                tooltips: BTreeMap<String, String>,
            }
            let patch: PatchOptions =
                serde_json::from_slice(include_str!("config_options/poe_1_0.json").as_bytes())
                    .expect("bundled 1.0 config options are valid");
            for option in patch.options {
                if !rows.iter().any(|row| row["var"] == option["var"]) {
                    rows.push(option);
                }
            }
            for row in &mut rows {
                let Some((var, tooltip)) = row["var"]
                    .as_str()
                    .and_then(|var| patch.tooltips.get_key_value(var))
                else {
                    continue;
                };
                if var == "enemyCriticalWeaknessStacks" {
                    // Preserve custom effects and their UI if the original debuff was replaced.
                    let Some(effect) = row
                        .get_mut("effects")
                        .and_then(|v| v.as_array_mut())
                        .and_then(|effects| {
                            effects.iter_mut().find(|e| {
                                e["target"] == "enemy"
                                    && e["name"] == "SelfCritChance"
                                    && e["mod_type"] == "BASE"
                                    && e["source"] == "Critical Weakness"
                            })
                        })
                    else {
                        continue;
                    };
                    effect["name"] = json!("CriticalWeaknessFinalChance");
                    effect["value"] =
                        json!({"kind":"clamp", "min":0, "max":10, "inner":{"kind":"input"}});
                    if let Some(defaults) = row.get_mut("default").and_then(|v| v.as_object_mut()) {
                        defaults.insert("placeholder_number".into(), json!(10));
                    }
                } else if let Some(exposure_name) = exposure_mod_name(var) {
                    let Some(value) = row
                        .get_mut("effects")
                        .and_then(|v| v.as_array_mut())
                        .and_then(|effects| {
                            effects.iter_mut().find(|e| {
                                e["target"] == "enemy"
                                    && e["name"] == exposure_name
                                    && e["mod_type"] == "BASE"
                                    && e["value"]["kind"] == "literal"
                            })
                        })
                        .and_then(|effect| effect.get_mut("value"))
                        .and_then(|value| value.get_mut("value"))
                    else {
                        continue;
                    };
                    match value.as_f64() {
                        Some(v) if (v - 20.0).abs() < 1e-9 => *value = json!(30.0),
                        Some(v) if (v - 30.0).abs() < 1e-9 => {}
                        _ => continue,
                    }
                }
                row["tooltip"] = json!(tooltip);
            }
        }
        // Deduplicate rows sharing the same `var` (keeping the last occurrence,
        // matching `calculation_options()`'s `BTreeMap::from_iter` semantics)
        // so owned overlays cannot leave stale duplicates behind.
        let mut last_index_by_var = BTreeMap::new();
        for (idx, row) in rows.iter().enumerate() {
            if let Some(var) = row["var"].as_str() {
                last_index_by_var.insert(var.to_owned(), idx);
            }
        }
        let mut idx = 0usize;
        rows.retain(|row| {
            let keep = row["var"]
                .as_str()
                .is_none_or(|var| last_index_by_var.get(var) == Some(&idx));
            idx += 1;
            keep
        });

        #[derive(serde::Deserialize)]
        struct BundledOptions {
            options: Vec<serde_json::Value>,
        }
        // Overlay every PoBR-owned catalog to keep the configuration UI aligned
        // with `calculation_options`, skipping Volatility options retired in 1.0.
        for &(name, text) in OWNED_CONFIG_OPTIONS {
            if poe_1_0 && name == "volatility_config_options.json" {
                continue;
            }
            let bundled: BundledOptions = serde_json::from_slice(text.as_bytes())
                .unwrap_or_else(|err| panic!("bundled {name} is invalid: {err}"));
            for option in bundled.options {
                if let Some(existing) = rows.iter_mut().find(|row| row["var"] == option["var"]) {
                    if name == "enemy_encounter_config_options.json" {
                        replace_encounter_calc_fields(existing, option);
                    } else {
                        *existing = option;
                    }
                } else {
                    rows.push(option);
                }
            }
        }
        Ok(rows)
    }

    /// Loads the compatibility catalog and applies PoBR's calculation options.
    /// Callers that tolerate a missing table can use [`owned_config_options_for_rules`]
    /// alongside their legacy fallback.
    pub fn config_options(&self) -> Result<ConfigOptionsDef, LoadError> {
        let poe_1_0 = self.uses_1_0_enemy_rules()?;
        let catalog: ConfigOptionsDef = if poe_1_0 {
            let rows = self.effective_config_rows()?;
            ConfigOptionsDef {
                options: crate::from_json_value(&serde_json::Value::Array(rows)).map_err(
                    |source| LoadError::Parse {
                        path: self.overlay_path("config_options.json"),
                        source,
                    },
                )?,
            }
        } else {
            self.load_json_at(self.overlay_path("config_options.json"))?
        };
        Ok(ConfigOptionsDef {
            options: calculation_options(catalog.options, poe_1_0),
        })
    }
}

/// Replaces only calculation-semantics fields on an existing enemy-encounter row
/// so compatibility/patch display metadata (`section`, `label`, `tooltip`,
/// `list_options`, `visibility`) and UI extension keys survive in `effective_config_rows()`
/// and PoE 1.0+ `config_options()`.
fn replace_encounter_calc_fields(existing: &mut serde_json::Value, option: serde_json::Value) {
    const CALC_FIELDS: &[&str] = &[
        "input_type",
        "default",
        "imply_conditions",
        "effects",
        "option_effects",
        "handler_id",
        "handler_reason",
        "verified",
    ];
    match (existing, option) {
        (serde_json::Value::Object(dst), serde_json::Value::Object(mut src)) => {
            for &field in CALC_FIELDS {
                if let Some(val) = src.remove(field) {
                    dst.insert(field.to_owned(), val);
                } else {
                    dst.remove(field);
                }
            }
        }
        (dst, src) => *dst = src,
    }
}

fn exposure_mod_name(var: &str) -> Option<&'static str> {
    match var {
        "conditionEnemyColdExposure" => Some("ColdExposure"),
        "conditionEnemyFireExposure" => Some("FireExposure"),
        "conditionEnemyLightningExposure" => Some("LightningExposure"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::OWNED_CONFIG_OPTIONS;
    use crate::GameData;

    /// A new `*_config_options.json` in `config_options/` that is not
    /// bundled would silently have no runtime effect.
    #[test]
    fn every_owned_config_options_file_is_bundled() {
        let dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/domains/config_options");
        let mut on_disk: Vec<String> = std::fs::read_dir(&dir)
            .expect("config_options/ is readable")
            .map(|entry| {
                entry
                    .expect("directory entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .filter(|name| name.ends_with("_config_options.json"))
            .collect();
        on_disk.sort();
        let mut bundled: Vec<String> = OWNED_CONFIG_OPTIONS
            .iter()
            .map(|(name, _)| (*name).to_owned())
            .collect();
        bundled.sort();
        assert_eq!(on_disk, bundled);
    }

    /// Owned options replace a catalog entry with the same `var`, and a var
    /// repeated in the catalog keeps a single entry.
    #[test]
    fn owned_options_override_the_catalog() {
        let catalog = r#"{"options":[
            {"var":"energyMinionPower","input_type":"check","section":"Old","label":"stale catalog copy","effects":[]},
            {"var":"conditionAffectedByArchon","input_type":"check","section":"Old","label":"stale catalog copy","effects":[]},
            {"var":"zzCatalogOnly","input_type":"check","section":"Old","label":"catalog only","effects":[]},
            {"var":"zzRepeated","input_type":"check","section":"Old","label":"first","effects":[]},
            {"var":"zzRepeated","input_type":"check","section":"Old","label":"second","effects":[]}
        ]}"#;
        let data = GameData::from_memory(std::collections::BTreeMap::from([(
            "overlay/config_options.json".to_owned(),
            catalog.as_bytes().to_vec(),
        )]));
        let options = data.config_options().expect("config options load").options;
        let label = |var: &str| {
            options
                .iter()
                .find(|o| o.var == var)
                .unwrap_or_else(|| panic!("missing {var}"))
                .label
                .clone()
        };
        let stale = Some("stale catalog copy".to_owned());
        assert_ne!(label("energyMinionPower"), stale);
        assert_ne!(label("conditionAffectedByArchon"), stale);
        assert_eq!(label("zzCatalogOnly").as_deref(), Some("catalog only"));
        // A var repeated in the catalog keeps only its later entry.
        assert_eq!(options.iter().filter(|o| o.var == "zzRepeated").count(), 1);
        assert_eq!(label("zzRepeated").as_deref(), Some("second"));
        assert!(options.array_windows().all(|[a, b]| a.var <= b.var));
    }

    #[test]
    fn encounter_calculation_replaces_compatibility_effects_and_keeps_display_conditions() {
        let catalog = r#"{"options":[
            {
                "var":"enemyFireResist","input_type":"count","section":"Stale",
                "label":"stale duplicate","effects":[]
            },
            {
                "var":"enemyFireResist","input_type":"count","section":"Custom",
                "label":"a display label","tooltip":"custom tooltip",
                "visibility":{"if_cond":["Visible"]},
                "default":{"state_number":80},
                "effects":[{"target":"player","name":"MaximumLife","mod_type":"BASE","value":{"kind":"input"}}]
            },
            {
                "var":"energyIncomingHitRate","input_type":"count","section":"Old",
                "label":"stale first","effects":[]
            },
            {
                "var":"energyIncomingHitRate","input_type":"count","section":"Old",
                "label":"stale second","effects":[]
            }
        ]}"#;
        for poe_1_0 in [false, true] {
            let mut files = std::collections::BTreeMap::from([(
                "overlay/config_options.json".to_owned(),
                catalog.as_bytes().to_vec(),
            )]);
            if poe_1_0 {
                files.insert(
                    "manifest.json".to_owned(),
                    serde_json::to_vec(&serde_json::json!({
                        "schema_version": 2,
                        "poe_version": "1.0.0",
                        "languages": [],
                        "domains": {"base": [], "overlay": ["config_options.json"]},
                    }))
                    .unwrap(),
                );
            }
            let data = GameData::from_memory(files);

            // Duplicate vars are deduplicated in effective_config_rows() too, keeping display
            // metadata from the winning catalog row on enemy-encounter options.
            let rows = data.effective_config_rows().unwrap();
            assert_eq!(
                rows.iter()
                    .filter(|r| r["var"] == "enemyFireResist")
                    .count(),
                1,
                "poe_1_0={poe_1_0}"
            );
            assert_eq!(
                rows.iter()
                    .filter(|r| r["var"] == "energyIncomingHitRate")
                    .count(),
                1,
                "poe_1_0={poe_1_0}"
            );
            let fire_row = rows.iter().find(|r| r["var"] == "enemyFireResist").unwrap();
            assert_eq!(fire_row["section"], "Custom", "poe_1_0={poe_1_0}");
            assert_eq!(fire_row["label"], "a display label", "poe_1_0={poe_1_0}");
            assert_eq!(fire_row["tooltip"], "custom tooltip", "poe_1_0={poe_1_0}");
            assert_eq!(
                fire_row["input_type"], "count_allow_zero",
                "poe_1_0={poe_1_0}"
            );
            assert!(fire_row.get("default").is_none(), "poe_1_0={poe_1_0}");

            let options = data.config_options().unwrap().options;
            let expected = super::owned_config_options_for_rules(poe_1_0)
                .iter()
                .find(|option| option.var == "enemyFireResist")
                .unwrap();
            let mut fire = options
                .into_iter()
                .find(|option| option.var == "enemyFireResist")
                .unwrap();
            assert_eq!(fire.section, "Custom", "poe_1_0={poe_1_0}");
            assert_eq!(
                fire.label.take().as_deref(),
                Some("a display label"),
                "poe_1_0={poe_1_0}"
            );
            assert_eq!(
                fire.tooltip.take().as_deref(),
                Some("custom tooltip"),
                "poe_1_0={poe_1_0}"
            );
            assert_eq!(fire.visibility.if_cond, ["Visible"], "poe_1_0={poe_1_0}");
            fire.section.clone_from(&expected.section);
            fire.label.clone_from(&expected.label);
            fire.tooltip.clone_from(&expected.tooltip);
            fire.visibility = Default::default();
            assert_eq!(&fire, expected, "poe_1_0={poe_1_0}");
        }
    }

    #[test]
    fn effective_config_rows_supply_owned_enemy_encounter_options() {
        let data = GameData::from_memory(std::collections::BTreeMap::from([(
            "overlay/config_options.json".to_owned(),
            br#"{"options":[]}"#.to_vec(),
        )]));
        let rows = data.effective_config_rows().unwrap();
        for var in [
            "enemyFireResist",
            "enemyColdResist",
            "enemyLightningResist",
            "enemyChaosResist",
            "enemyBlockChance",
            "enemyPhysicalReduction",
            "enemyIsBoss",
        ] {
            let row = rows
                .iter()
                .find(|row| row["var"] == var)
                .unwrap_or_else(|| panic!("missing owned encounter option {var}"));
            assert_eq!(row["section"], "Enemy Stats");
        }
    }

    #[test]
    fn effective_config_rows_overlay_energy_options() {
        let catalog = r#"{"options":[
            {"var":"energyIncomingHitRate","input_type":"count_allow_zero","section":"Skill Options","label":"Incoming blockable hits per second:","tooltip":"stale own-rate tooltip","effects":[]},
            {"var":"energyMinionDeathsPerSecond","input_type":"count_allow_zero","section":"Skill Options","label":"Minions killed per second:","tooltip":"stale own-rate tooltip","effects":[]}
        ]}"#;
        let data = GameData::from_memory(std::collections::BTreeMap::from([(
            "overlay/config_options.json".to_owned(),
            catalog.as_bytes().to_vec(),
        )]));
        let rows = data.effective_config_rows().unwrap();
        for var in [
            "energyIncomingHitRate",
            "energyMinionDeathsPerSecond",
            "energyDodgeRollsPerSecond",
        ] {
            let row = rows
                .iter()
                .find(|row| row["var"] == var)
                .unwrap_or_else(|| panic!("missing {var}"));
            let tooltip = row["tooltip"].as_str().unwrap_or("");
            assert!(
                tooltip.contains("trigger rate is 0"),
                "{var} tooltip should reflect zero trigger rate: {tooltip}"
            );
        }
    }

    #[test]
    fn effective_config_rows_include_all_owned_options_respecting_1_0_retirement() {
        let catalog = r#"{"options":[
            {"var":"conditionOnConsecratedGround","input_type":"check","section":"When In Combat","label":"stale","tooltip":"stale catalog tooltip","effects":[]},
            {"var":"SecondsSinceInevitableCrit","input_type":"count","section":"Skill Options","label":"stale","visibility":{"if_skill":["Inexorable Critical I"]},"effects":[]}
        ]}"#;
        let pack = |patch: &str| {
            GameData::from_memory(std::collections::BTreeMap::from([
                (
                    "manifest.json".to_owned(),
                    serde_json::to_vec(&serde_json::json!({
                        "schema_version": 2,
                        "poe_version": patch,
                        "languages": [],
                        "domains": {"base": [], "overlay": ["config_options.json"]},
                    }))
                    .unwrap(),
                ),
                (
                    "overlay/config_options.json".to_owned(),
                    catalog.as_bytes().to_vec(),
                ),
            ]))
        };

        let one_zero_rows = pack("1.0.0").effective_config_rows().unwrap();
        let vars_1_0: std::collections::BTreeSet<&str> = one_zero_rows
            .iter()
            .filter_map(|row| row["var"].as_str())
            .collect();
        // Representative options from every non-volatility owned file plus 1.0 skill controls.
        for expected in [
            "conditionAffectedByArchon",
            "conditionBeiraIgniteActive",
            "cadiroArrow",
            "conditionFinality",
            "conditionOnConsecratedGround",
            "conditionMinionsOnConsecratedGround",
            "conditionEnemyUndead",
            "mountainsWakeRate",
            "remnantPickupsPerSecond",
            "rageIgnitingHitsPerSecond",
            "energyIncomingHitRate",
            "conditionSprinting",
            "multiplierDruidicProwess",
            "SecondsSinceInevitableCrit",
            "multiplierBoltsReloadedPer8Seconds",
            "multiplierBoltsReloadedPer4Seconds",
            "configMistRavenCount",
        ] {
            assert!(
                vars_1_0.contains(expected),
                "expected {expected} in 1.0 effective_config_rows"
            );
        }
        // Volatility options remain retired in 1.0 UI rows, matching calculation_options().
        assert!(!vars_1_0.contains("volatilityExplosionQuantity"));
        assert!(!vars_1_0.contains("volatilityExplosionsPerSecond"));

        // Owned overlay replaces matching catalog entries in place without duplicating vars.
        assert_eq!(
            one_zero_rows
                .iter()
                .filter(|row| row["var"] == "conditionOnConsecratedGround")
                .count(),
            1
        );
        let consecrated = one_zero_rows
            .iter()
            .find(|row| row["var"] == "conditionOnConsecratedGround")
            .unwrap();
        assert_ne!(consecrated["tooltip"], "stale catalog tooltip");
        let crit = one_zero_rows
            .iter()
            .find(|row| row["var"] == "SecondsSinceInevitableCrit")
            .unwrap();
        assert!(
            crit["visibility"]["if_skill"]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v == "Inexorable Critical")
        );

        // Pre-1.0 keeps volatility options in effective_config_rows() too.
        let legacy_rows = pack("0.5.5.10").effective_config_rows().unwrap();
        assert!(
            legacy_rows
                .iter()
                .any(|row| row["var"] == "volatilityExplosionQuantity")
        );
    }
}
