//! `overlay/mod_parser_rules.json` loader — the ModParser rule six-table
//! set (special excluded) + the §1.7 small lookup tables, schema in
//! [`pobr_data::catalog::parser_rules`]
//!
//! Data source: vendor PoB2 `Modules/ModParser.lua` (schema id
//! `mod_parser_rules/v1`), PoB2-derived compatibility data imported from
//! the RePoE owner package. Consumer = the data-driven
//! scan engine (`CompiledParserRules::compile` lives in pobr-core; this
//! loader has zero semantics, zero compilation, keeping the I/O boundary —
//! gamedata only loads). Actually populating `RuleSet.parser_rules` is a
//! wiring-up concern; this loader lands with the data first.

use pobr_data::catalog::parser_rules::ModParserRulesDoc;

use crate::{GameData, LoadError};

impl GameData {
    /// Loads the ModParser rule tables (always resolved under `overlay/`).
    /// Returns `Ok(None)` when the file is missing (an old data pack
    /// without this overlay domain) — the consumer behaves as "the data
    /// engine is unavailable" (the dual-run framework can only use
    /// Legacy, backward compatible); other I/O / parse errors still
    /// propagate, not silenced.
    pub fn mod_parser_rules(&self) -> Result<Option<ModParserRulesDoc>, LoadError> {
        match self.load_json_at::<ModParserRulesDoc>(self.overlay_path("mod_parser_rules.json")) {
            Ok(doc) => Ok(Some(doc)),
            Err(LoadError::Io { ref source, .. })
                if source.kind() == std::io::ErrorKind::NotFound =>
            {
                Ok(None)
            }
            Err(e) => Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use pobr_data::catalog::stat_map::StatMapValue;

    use crate::GameData;

    fn data_dir() -> std::path::PathBuf {
        crate::current_data_dir()
    }

    fn real_data() -> GameData {
        GameData::new(data_dir())
    }

    /// Repo real data: every parser section is populated and preserves core
    /// form IDs, unsupported sentinels, and damage-type vocabulary without
    /// pinning exact vendor row counts.
    #[test]
    fn real_data_section_counts() {
        let doc = real_data()
            .mod_parser_rules()
            .expect("loading mod_parser_rules.json should not fail")
            .expect("the repo data pack should have a mod_parser_rules domain");
        let forms: std::collections::BTreeSet<&str> =
            doc.forms.iter().map(|f| f.form.as_str()).collect();
        let counts = crate::test_pins::parser_section_counts(&doc);
        for section in [
            "forms",
            "name_map",
            "flag_phrases",
            "pre_flags",
            "tag_phrases",
            "suffix_types",
            "damage_types",
            "pen_types",
            "regen_types",
            "degen_types",
            "cost_types_map",
            "base_cost_types",
            "flag_types",
            "distinct_forms",
        ] {
            let len = counts[section].as_u64().expect("numeric section count");
            assert!(len > 0, "parser section `{section}` must be non-empty");
        }
        assert!(
            doc.forms.len() > forms.len(),
            "multiple patterns map to core forms"
        );
        assert!(
            doc.damage_types.len() >= 5,
            "all five damage types must be mapped"
        );
        assert!(doc.unsupported.iter().any(|s| s == "mirrored"));
        assert!(doc.unsupported_pobr_extra.iter().any(|s| s == "split"));
        // Structural guard: a missing core form id means the extraction
        // channel is broken — it shouldn't drift with the data.
        for id in [
            "INC", "RED", "MORE", "LESS", "BASE", "PEN", "DMG", "DOUBLED",
        ] {
            assert!(forms.contains(id), "form id set should contain {id}");
        }
    }

    /// Spot-check pins: field-by-field comparison against vendor
    /// ModParser.lua's original text (a migration-invariant sample check).
    #[test]
    fn real_data_sample_pins() {
        let doc = real_data().mod_parser_rules().unwrap().unwrap();

        // formList: `["^(%d+)%% increased"] = "INC"` (ModParser.lua:63)
        let inc = doc
            .forms
            .iter()
            .find(|f| f.pattern == "^(%d+)%% increased")
            .expect("INC form should exist");
        assert_eq!(inc.form, "INC");
        assert_eq!(inc.literal.as_deref(), Some("% increased"));
        assert!(inc.anchored);

        // modNameList: `["attributes"]` is vendor's `{ "Str", "Dex", "Int", "All" }`
        // (:161), already expanded at extraction time via route B into
        // PoBR sub-names (an aggregate-phrase expansion, dropping vendor's `All`).
        let attributes = doc
            .name_map
            .iter()
            .find(|e| e.phrase == "attributes")
            .expect("attributes should exist");
        assert_eq!(
            attributes.names,
            vec!["Strength", "Dexterity", "Intelligence"]
        );

        // modNameList with a tag: `["mana cost of attacks"]` (SkillType.Attack
        // reverse-looked-up name)
        let mana_cost = doc
            .name_map
            .iter()
            .find(|e| e.phrase == "mana cost of attacks")
            .expect("mana cost of attacks should exist");
        assert_eq!(mana_cost.names, vec!["ManaCost"]);
        assert_eq!(mana_cost.effects.tags.len(), 1);
        assert_eq!(mana_cost.effects.tags[0].tag_type, "SkillType");
        assert_eq!(
            mana_cost.effects.tags[0].fields.get("skill_type"),
            Some(&StatMapValue::Text("Attack".into()))
        );

        // modFlagList: `["with maces"] = { flags = bor(ModFlag.Mace, ModFlag.Hit) }`
        // (the mask decomposed into a bit-ascending name array)
        let with_maces = doc
            .flag_phrases
            .iter()
            .find(|e| e.phrase == "with maces")
            .expect("with maces should exist");
        assert_eq!(with_maces.effects.flags, vec!["Hit", "Mace"]);

        // preFlagList: `["^minions [cthd][ae][ukva][sel]e? "] = { addToMinion = true }`
        let minions = doc
            .pre_flags
            .iter()
            .find(|e| e.pattern == "^minions [cthd][ae][ukva][sel]e? ")
            .expect("minions pre-flag should exist");
        assert!(minions.effects.add_to_minion);
        assert_eq!(minions.literal.as_deref(), Some("minions "));
        assert!(minions.anchored);

        // modTagList plain-table entry: `["per power charge"]`
        let per_power = doc
            .tag_phrases
            .iter()
            .find(|e| e.pattern == "per power charge")
            .expect("per power charge should exist");
        assert_eq!(per_power.effects.tags[0].tag_type, "Multiplier");
        assert_eq!(
            per_power.effects.tags[0].fields.get("var"),
            Some(&StatMapValue::Text("PowerCharge".into()))
        );
        assert!(!per_power.inferred);

        // modTagList closure entry (a probe-inferred template):
        // `["per (%d+) rage"] = function(num)
        // return { tag = { type = "Multiplier", var = "Rage", div = num } } end`
        let per_rage = doc
            .tag_phrases
            .iter()
            .find(|e| e.pattern == "per (%d+) rage")
            .expect("per (%d+) rage should exist");
        assert!(per_rage.inferred);
        assert_eq!(
            per_rage.effects.tags[0].fields.get("div"),
            Some(&StatMapValue::Text("$1".into()))
        );
        assert_eq!(
            per_rage.effects.tags[0].fields.get("var"),
            Some(&StatMapValue::Text("Rage".into()))
        );

        // A string-concatenation template: `per (%d+)%% (%a+) effect on enemy`'s
        // var = firstToUpper(effectName) .. "Effect" → "$2:cap+Effect"
        let effect = doc
            .tag_phrases
            .iter()
            .find(|e| e.pattern == "per (%d+)%% (%a+) effect on enemy")
            .expect("effect on enemy should exist");
        assert_eq!(
            effect.effects.tags[0].fields.get("var"),
            Some(&StatMapValue::Text("$2:cap+Effect".into()))
        );

        // A failed-inference fallback: `per (%d+) rampage kills`
        // (limit = 1000/num is beyond the DSL)
        let rampage = doc
            .tag_phrases
            .iter()
            .find(|e| e.pattern == "per (%d+) rampage kills")
            .expect("rampage kills should exist");
        assert!(
            rampage
                .handler_id
                .as_deref()
                .is_some_and(|id| id.starts_with("tag_phrase:"))
        );
        assert!(rampage.effects.tags.is_empty());

        // flagTypes' hexproof special case (the embedded-mod shape)
        let hexproof = doc
            .flag_types
            .iter()
            .find(|e| e.phrase == "hexproof")
            .expect("hexproof should exist");
        let mod_def = hexproof
            .mod_def
            .as_ref()
            .expect("hexproof should be in mod form");
        assert_eq!(mod_def.name, "CurseEffectOnSelf");
        assert_eq!(mod_def.mod_type, "MORE");
        assert_eq!(mod_def.value, -100.0);

        // The regen derived table (expanded at vendor load time via
        // appendMod): a multi-resource-name set
        let life_mana = doc
            .regen_types
            .iter()
            .find(|e| e.phrase == "life and mana")
            .expect("life and mana should exist");
        assert_eq!(life_mana.names, vec!["LifeRegen", "ManaRegen"]);
        // The "maximum" variant is added in by vendor at load time
        assert!(
            doc.regen_types.iter().any(|e| e.phrase == "maximum life"),
            "regen_types should contain the maximum variant"
        );
    }

    /// A missing file (an old data pack) → `Ok(None)`, backward compatible.
    #[test]
    fn missing_file_returns_none() {
        let dir = std::env::temp_dir().join(format!(
            "pobr-gamedata-parser-rules-missing-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let loaded = GameData::new(&dir).mod_parser_rules().unwrap();
        assert!(loaded.is_none());
    }

    /// The number of handler fallbacks from probe-inferred entries stays
    /// within budget (≤15, a structural guard).
    #[test]
    fn handler_fallback_within_budget() {
        let doc = real_data().mod_parser_rules().unwrap().unwrap();
        let handlers = crate::test_pins::parser_handler_fallbacks(&doc);
        assert!(
            handlers <= 15,
            "handler fallbacks {handlers} must stay within the blueprint budget of ≤15"
        );
    }
}
