//! RuleSet aggregation entry point.
//!
//! `GameData::load_ruleset()` loads every rule/constant domain the calc
//! engine needs in one shot; pobr-build merges them into
//! [`pobr_data::catalog::RuntimeConstants`] and injects it into pobr-core
//! (via `CalculationSession::set_constants` → `CalcConfig.constants`,
//! keeping pobr-core zero-I/O).
//!
//! Fields are `Option`: `None` means that domain hasn't been data-driven
//! yet, or the data directory is missing that file — the consumer
//! (pobr-build's `BuildData::load`) uses compatibility defaults for `None`. Values
//! may differ from those defaults as the game changes.

use std::collections::HashMap;

use pobr_data::catalog::character_constants::CharacterConstantsDef;
use pobr_data::catalog::config_def::ConfigOptionDef;
use pobr_data::catalog::enemy_presets::EnemyPresetsTable;
use pobr_data::catalog::game_constants::GameConstantsDef;
use pobr_data::catalog::high_precision_mods::HighPrecisionModsDef;
use pobr_data::catalog::jewel_radii::JewelRadiiDef;
use pobr_data::catalog::monster_scaling::MonsterScalingTable;
use pobr_data::catalog::parser_rules::SpecialTemplateDef;
use pobr_data::catalog::unarmed_data::UnarmedDataTable;
use pobr_data::catalog::weapon_types::WeaponTypeTable;

use crate::{GameData, LoadError};

/// A placeholder for parser rules (to be filled in from
/// `overlay/mod_parser_rules.json` etc.; the real type lives in
/// `pobr_data::catalog`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParserRules;

/// The config options catalog (`overlay/config_options.json`).
///
/// `options` keeps the file's order (ascending by `var`, byte-stable);
/// `by_var` is a var → index map, for `config_interpreter` consumers to
/// look up an entry directly by the XML `<Input name>`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ConfigCatalog {
    /// All entries (schema in [`pobr_data::catalog::config_def`]).
    pub options: Vec<ConfigOptionDef>,
    /// `var` → index into [`Self::options`].
    pub by_var: HashMap<String, usize>,
}

impl ConfigCatalog {
    /// Builds from an entry list (a duplicate `var` has the later one win
    /// — the overlay's output has unique vars, so this branch shouldn't
    /// actually be reachable; taking the later write is a conservative
    /// choice consistent with the loader's general error tolerance).
    pub fn new(options: Vec<ConfigOptionDef>) -> Self {
        let by_var = options
            .iter()
            .enumerate()
            .map(|(index, option)| (option.var.clone(), index))
            .collect();
        Self { options, by_var }
    }

    /// Looks up an entry by `var`.
    pub fn get(&self, var: &str) -> Option<&ConfigOptionDef> {
        self.by_var.get(var).map(|&index| &self.options[index])
    }

    /// The count of entries that didn't pass oracle reconciliation at
    /// extraction time (`verified:false`, listed separately in the parity
    /// report, for monitoring).
    pub fn unverified_count(&self) -> usize {
        self.options.iter().filter(|o| !o.verified).count()
    }
}

/// The rule/constant aggregate injected into the calc engine.
///
/// A `None` field means the corresponding domain hasn't been data-driven
/// yet (or the data directory is missing that file) — during the
/// transition, consumers fall back to compatibility defaults.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RuleSet {
    pub skill_type_table: pobr_data::skill::SkillTypeTable,
    /// Nonfatal data limitations for the caller to surface.
    pub degraded: Vec<String>,
    /// Modifier-text parsing rules (forms/name_map/flag_phrases/tag_phrases…).
    pub parser_rules: Option<ParserRules>,
    /// Game constants consumed by mechanic formulas.
    pub game_constants: Option<GameConstantsDef>,
    /// Character level/attribute-derived constants.
    pub character_constants: Option<CharacterConstantsDef>,
    /// Radius-jewel ring bands.
    /// Consumed on the pobr-build side (tree geometry; pobr-core doesn't
    /// consume this domain, so it's not part of `RuntimeConstants`).
    pub jewel_radii: Option<JewelRadiiDef>,
    /// Monster per-level scaling table.
    pub monster_scaling: Option<MonsterScalingTable>,
    /// Enemy tier presets.
    pub enemy_presets: Option<EnemyPresetsTable>,
    /// Per-class unarmed base table.
    pub unarmed_data: Option<UnarmedDataTable>,
    /// Weapon type table (grip/melee condition checks and weapon-class
    /// damage keyword lookup).
    pub weapon_types: Option<WeaponTypeTable>,
    /// Config options catalog (declarative effects + imply_conditions).
    pub config_catalog: Option<ConfigCatalog>,
    /// Rounding-precision exception table (ScaleAddMod / MORE aggregation
    /// precision, wired up; consumed by pobr-core's `HighPrecisionRules`).
    pub high_precision_mods: Option<HighPrecisionModsDef>,
    /// Special mod-line templates (the concatenation of
    /// `overlay/special_mods.json` + `generated/special_derived.json` +
    /// `generated/special_vendor.json`, wired into the data plane). Consumer
    /// (the orchestrator): compiles via
    /// `CompiledParserRules::compile_for_tables_with_vendor` using
    /// [`Self::special_mod_slices`] so curated/derived entries outrank native
    /// Rust rules while `special_vendor.json` stays a fallback.
    pub special_mods: Option<Vec<SpecialTemplateDef>>,
    /// Index in [`Self::special_mods`] where `generated/special_vendor.json`
    /// entries begin (entries before this offset come from curated overlays or
    /// `generated/special_derived.json`).
    pub special_vendor_start: usize,
}

impl RuleSet {
    /// Splits [`Self::special_mods`] into `(primary, vendor_fallback)`.
    pub fn special_mod_slices(&self) -> (&[SpecialTemplateDef], &[SpecialTemplateDef]) {
        let Some(entries) = self.special_mods.as_deref() else {
            return (&[], &[]);
        };
        entries.split_at(self.special_vendor_start.min(entries.len()))
    }
}

impl GameData {
    /// Loads the RuleSet aggregate: loads each already-data-driven JSON
    /// domain (`game_constants`) one by one.
    ///
    /// A missing file (`LoadError::Io`, e.g. an old data pack/test
    /// directory) is treated as "this domain isn't data-driven yet" and
    /// returns `None` (the consumer falls back to `Default`); a JSON parse
    /// error (`LoadError::Parse`) propagates upward instead — a file that
    /// exists but is broken isn't allowed to silently fall back.
    /// An invalid snapshot manifest is rejected before aggregation.
    pub fn load_ruleset(&self) -> Result<RuleSet, LoadError> {
        self.snapshot_manifest()?;
        // The rules name skill types; install the pack's names before anyone compiles them.
        let skill_type_table = self.skill_type_table()?.clone();
        let degraded = skill_type_table.diagnostics().to_vec();
        let game_constants = match self.game_constants() {
            Ok(v) => Some(v),
            Err(LoadError::Io { source, .. }) if source.kind() == std::io::ErrorKind::NotFound => {
                None
            }
            Err(e) => return Err(e),
        };
        let character_constants = match self.character_constants() {
            Ok(v) => Some(v),
            Err(LoadError::Io { source, .. }) if source.kind() == std::io::ErrorKind::NotFound => {
                None
            }
            Err(e) => return Err(e),
        };
        let jewel_radii = match self.jewel_radii() {
            Ok(v) => Some(v),
            Err(LoadError::Io { source, .. }) if source.kind() == std::io::ErrorKind::NotFound => {
                None
            }
            Err(e) => return Err(e),
        };
        let monster_scaling = match self.monster_scaling() {
            Ok(v) => Some(v),
            Err(LoadError::Io { source, .. }) if source.kind() == std::io::ErrorKind::NotFound => {
                None
            }
            Err(e) => return Err(e),
        };
        let enemy_presets = match self.enemy_presets() {
            Ok(v) => Some(v),
            Err(LoadError::Io { source, .. }) if source.kind() == std::io::ErrorKind::NotFound => {
                None
            }
            Err(e) => return Err(e),
        };
        // The domain loader returns a Vec (W2's convention); wrapped here
        // into the injection-table newtype.
        let unarmed_data = match self.unarmed_data() {
            Ok(v) => Some(UnarmedDataTable(v)),
            Err(LoadError::Io { source, .. }) if source.kind() == std::io::ErrorKind::NotFound => {
                None
            }
            Err(e) => return Err(e),
        };
        let weapon_types = match self.weapon_types() {
            Ok(v) => Some(WeaponTypeTable(v)),
            Err(LoadError::Io { source, .. }) if source.kind() == std::io::ErrorKind::NotFound => {
                None
            }
            Err(e) => return Err(e),
        };
        // Missing-table tolerance: table absent → None, the consumer falls
        // back to the fields populated on `BuildConfig` at import time.
        let config_catalog = match self.config_options() {
            Ok(v) => Some(ConfigCatalog::new(v.options)),
            Err(LoadError::Io { source, .. }) if source.kind() == std::io::ErrorKind::NotFound => {
                None
            }
            Err(e) => return Err(e),
        };
        let high_precision_mods = match self.high_precision_mods() {
            Ok(v) => Some(v),
            Err(LoadError::Io { source, .. }) if source.kind() == std::io::ErrorKind::NotFound => {
                None
            }
            Err(e) => return Err(e),
        };
        // Special mod-line templates: overlay (hand-curated, takes
        // priority) + generated (keystone-derived) + generated (batch
        // vendor extraction V0), concatenated from three sources. All
        // absent → None (the consumer falls back to pure generic parsing);
        // if any is present, concatenate entries in this order (an id
        // collision is caught fail-fast by the consumer's
        // `SpecialModRules::compile`, not deduplicated at load time — the
        // vendor batch was already deduplicated against the first two
        // sources by vendor_pattern/pattern at extraction time).
        let special_overlay = self.special_mods()?;
        let special_derived = self.special_derived()?;
        let special_vendor = self.special_vendor()?;
        let (special_mods, special_vendor_start) =
            if special_overlay.is_none() && special_derived.is_none() && special_vendor.is_none() {
                (None, 0)
            } else {
                let mut entries = special_overlay.map_or_default(|d| d.entries);
                entries.extend(special_derived.map_or_default(|d| d.entries));
                let mut vendor_entries = Vec::new();
                if let Some(vendor) = special_vendor {
                    let patched_ids = self.patched_special_vendor_ids()?;
                    for entry in vendor.entries {
                        if patched_ids.contains(&entry.id) {
                            entries.push(entry);
                        } else {
                            vendor_entries.push(entry);
                        }
                    }
                }
                let vendor_start = entries.len();
                entries.extend(vendor_entries);
                (Some(entries), vendor_start)
            };
        Ok(RuleSet {
            skill_type_table,
            degraded,
            parser_rules: None,
            game_constants,
            character_constants,
            jewel_radii,
            monster_scaling,
            enemy_presets,
            unarmed_data,
            weapon_types,
            config_catalog,
            high_precision_mods,
            special_mods,
            special_vendor_start,
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::GameData;

    /// A version directory holding only the synthetic skill type table.
    fn table_only(root: &std::path::Path) {
        let _ = std::fs::remove_dir_all(root);
        std::fs::create_dir_all(root.join("base")).unwrap();
        std::fs::write(
            root.join("base/active_skill_types.json"),
            include_bytes!("../../../fixtures/synthetic-pack/base/active_skill_types.json"),
        )
        .unwrap();
    }

    /// A directory without the skill type table is refused: the rules name
    /// skill types and the engine has no copy of the table.
    #[test]
    fn missing_dir_ruleset_is_refused_for_its_skill_type_table() {
        let error = GameData::new("nonexistent-dir").load_ruleset().unwrap_err();
        assert!(
            error.to_string().contains(crate::MISSING_SKILL_TYPES),
            "{error}"
        );
    }

    /// With only the skill type table: load_ruleset succeeds with every
    /// other domain unfilled (None) → the consumer falls back to Default.
    #[test]
    fn a_table_only_ruleset_loads_with_all_domains_unfilled() {
        let root = std::env::temp_dir().join(format!("pobr-ruleset-empty-{}", std::process::id()));
        table_only(&root);
        let ruleset = GameData::new(&root).load_ruleset();
        std::fs::remove_dir_all(&root).unwrap();
        let ruleset = ruleset.unwrap();
        assert!(ruleset.parser_rules.is_none());
        assert!(ruleset.game_constants.is_none());
        assert!(ruleset.character_constants.is_none());
        assert!(ruleset.jewel_radii.is_none());
        assert!(ruleset.monster_scaling.is_none());
        assert!(ruleset.enemy_presets.is_none());
        assert!(ruleset.unarmed_data.is_none());
        assert!(ruleset.weapon_types.is_none());
        assert!(ruleset.config_catalog.is_none());
        assert!(ruleset.high_precision_mods.is_none());
        assert!(ruleset.special_mods.is_none());
    }

    #[test]
    fn existing_unreadable_domain_does_not_use_legacy_fallback() {
        let root = std::env::temp_dir().join(format!("pobr-ruleset-io-{}", std::process::id()));
        table_only(&root);
        std::fs::create_dir_all(root.join("game_constants.json")).unwrap();
        let result = GameData::new(&root).load_ruleset();
        std::fs::remove_dir_all(root).unwrap();
        std::assert_matches!(result, Err(crate::LoadError::Io { .. }));
    }

    #[test]
    fn ruleset_splits_unmodified_vendor_specials_and_promotes_patched_entries() {
        let root =
            std::env::temp_dir().join(format!("pobr-ruleset-special-tiers-{}", std::process::id()));
        table_only(&root);
        let write = |rel: &str, body: &str| {
            let p = root.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, body).unwrap();
        };
        write(
            "overlay/special_mods.json",
            r#"{"entries":[{"id":"ov_a","pattern":"a","batch":"S1"}]}"#,
        );
        write(
            "generated/special_derived.json",
            r#"{"entries":[{"id":"der_b","pattern":"b","batch":"D1"}]}"#,
        );
        write(
            "generated/special_vendor.json",
            r#"{"entries":[{"id":"vnd_keep","pattern":"c","batch":"V0"},{"id":"vnd_patched","pattern":"d","batch":"V0"}]}"#,
        );
        write(
            "patch/generated/special_vendor.json",
            r#"{"entries":[{"id":"vnd_patched","pattern":"d_new","batch":"V0"}]}"#,
        );

        let ruleset = GameData::new(&root).load_ruleset().unwrap();
        std::fs::remove_dir_all(&root).unwrap();
        let (primary, vendor) = ruleset.special_mod_slices();
        let primary_ids: Vec<&str> = primary.iter().map(|e| e.id.as_str()).collect();
        let vendor_ids: Vec<&str> = vendor.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(primary_ids, vec!["ov_a", "der_b", "vnd_patched"]);
        assert_eq!(primary[2].pattern, "d_new");
        assert_eq!(vendor_ids, vec!["vnd_keep"]);
    }
}
