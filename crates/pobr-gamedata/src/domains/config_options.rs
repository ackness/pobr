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
        "energy_config_options.json",
        include_str!("config_options/energy_config_options.json"),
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
        "enemy_type_and_consumption_config_options.json",
        include_str!("config_options/enemy_type_and_consumption_config_options.json"),
    ),
];

/// Calculation options available without a compatibility catalog.
pub fn owned_config_options() -> &'static [ConfigOptionDef] {
    static OPTIONS: LazyLock<Vec<ConfigOptionDef>> =
        LazyLock::new(|| calculation_options(Vec::new()));
    OPTIONS.as_slice()
}

fn calculation_options(compatibility: Vec<ConfigOptionDef>) -> Vec<ConfigOptionDef> {
    let mut options: BTreeMap<_, _> = compatibility
        .into_iter()
        .map(|option| (option.var.clone(), option))
        .collect();
    for (name, text) in OWNED_CONFIG_OPTIONS {
        let owned: ConfigOptionsDef = serde_json::from_str(text)
            .unwrap_or_else(|err| panic!("bundled {name} is invalid: {err}"));
        for option in owned.options {
            options.insert(option.var.clone(), option);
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
    /// Loads the compatibility catalog and applies PoBR's calculation options.
    /// Callers that tolerate a missing table can use [`owned_config_options`]
    /// alongside their legacy fallback.
    pub fn config_options(&self) -> Result<ConfigOptionsDef, LoadError> {
        let catalog: ConfigOptionsDef =
            self.load_json_at(self.overlay_path("config_options.json"))?;
        Ok(ConfigOptionsDef {
            options: calculation_options(catalog.options),
        })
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
        let catalog = r#"{"options":[{
            "var":"enemyFireResist","input_type":"count","section":"Custom",
            "label":"a display label","visibility":{"if_cond":["Visible"]},
            "default":{"state_number":80},
            "effects":[{"target":"player","name":"MaximumLife","mod_type":"BASE","value":{"kind":"input"}}]
        }]}"#;
        let data = GameData::from_memory(std::collections::BTreeMap::from([(
            "overlay/config_options.json".to_owned(),
            catalog.as_bytes().to_vec(),
        )]));
        let options = data.config_options().unwrap().options;
        let expected = super::owned_config_options()
            .iter()
            .find(|option| option.var == "enemyFireResist")
            .unwrap();
        let mut fire = options
            .into_iter()
            .find(|option| option.var == "enemyFireResist")
            .unwrap();
        assert_eq!(fire.section, "Custom");
        assert_eq!(fire.label.take().as_deref(), Some("a display label"));
        assert_eq!(fire.visibility.if_cond, ["Visible"]);
        fire.section.clone_from(&expected.section);
        fire.visibility = Default::default();
        assert_eq!(&fire, expected);
    }
}
