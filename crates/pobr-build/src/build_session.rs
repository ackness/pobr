//! Editable calculation inputs retained across calculations, not a reusable calc environment.

use std::collections::BTreeMap;

use pobr_core::rules::config_interpreter::ConfigInputValue;
use pobr_data::build_config::CustomModifierBlock;
use pobr_data::item::{EquipmentSlot, Item};

use crate::{Build, BuildConfig, default_quest_stat_reward_texts, quest_reward_lines};

#[derive(Clone, Copy, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub enum EquipmentTarget {
    Active,
    Alternate,
}

pub enum BuildPatch {
    /// Replace one explicit config override. Removing it restores the imported input or game default.
    ConfigInput {
        key: String,
        value: Option<ConfigInputValue>,
    },
    /// Replace or clear one already-parsed slot in the selected equipment context.
    EquipmentSlot {
        target: EquipmentTarget,
        slot: EquipmentSlot,
        item: Option<Item>,
    },
}

#[derive(Default)]
pub struct ConfigOverrides {
    pub inputs: BTreeMap<String, ConfigInputValue>,
    pub custom_modifier_blocks: Option<Vec<CustomModifierBlock>>,
}

impl ConfigOverrides {
    pub fn apply(&self, config: &mut BuildConfig, localize: impl FnOnce(&str) -> String) {
        config.raw_inputs.values.extend(self.inputs.clone());
        if let Some(blocks) = &self.custom_modifier_blocks {
            config.raw_inputs.values.remove("customMods");
            let active: Vec<&str> = blocks
                .iter()
                .filter(|block| block.enabled && !block.text.trim().is_empty())
                .map(|block| block.text.as_str())
                .collect();
            if !active.is_empty() {
                config.raw_inputs.values.insert(
                    "customMods".into(),
                    ConfigInputValue::Text(active.join("\n")),
                );
            }
        }
        if let Some(ConfigInputValue::Text(text)) = config.raw_inputs.values.get_mut("customMods") {
            *text = localize(text);
        }

        // The global config lines carry quest rewards only. Rebuild them from the
        // effective raw inputs: an omitted Stat reward defaults to claimed, and
        // an Options reward injects its selected text. The interpreter excludes
        // these lines so they are not counted twice.
        let values = &config.raw_inputs.values;
        let mut quest_texts = default_quest_stat_reward_texts(|key| match values.get(key) {
            Some(ConfigInputValue::Bool(value)) => Some(*value),
            _ => None,
        });
        for (key, value) in values {
            if key.starts_with("quest")
                && let ConfigInputValue::Text(text) = value
            {
                quest_texts.extend(quest_reward_lines(text).map(String::from));
            }
        }
        config.global_modifier_texts = quest_texts;
    }
}

/// One imported/materialized build. Gear and other non-config inputs are already parsed.
pub struct BuildSession {
    build: Build,
    base_config: BuildConfig,
    overrides: ConfigOverrides,
}

impl BuildSession {
    pub fn new(
        mut build: Build,
        overrides: ConfigOverrides,
        localize: impl FnOnce(&str) -> String,
    ) -> Self {
        let base_config = build.config.clone();
        overrides.apply(&mut build.config, localize);
        Self {
            build,
            base_config,
            overrides,
        }
    }

    pub fn build(&self) -> &Build {
        &self.build
    }

    /// Commit the edit only if calculating and rendering the updated build succeeds.
    pub fn apply_patch<T, E>(
        &mut self,
        patch: BuildPatch,
        localize: impl FnOnce(&str) -> String,
        calculate: impl FnOnce(&Build) -> Result<T, E>,
    ) -> Result<T, E> {
        match patch {
            BuildPatch::ConfigInput { key, value } => {
                let previous_value = match value {
                    Some(value) => self.overrides.inputs.insert(key.clone(), value),
                    None => self.overrides.inputs.remove(&key),
                };
                let previous_config =
                    std::mem::replace(&mut self.build.config, self.base_config.clone());
                self.overrides.apply(&mut self.build.config, localize);
                let result = calculate(&self.build);
                if result.is_err() {
                    self.build.config = previous_config;
                    if let Some(value) = previous_value {
                        self.overrides.inputs.insert(key, value);
                    } else {
                        self.overrides.inputs.remove(&key);
                    }
                }
                result
            }
            BuildPatch::EquipmentSlot { target, slot, item } => {
                let replace = |build: &mut Build, item| {
                    let items = match target {
                        EquipmentTarget::Active => &mut build.items,
                        EquipmentTarget::Alternate => &mut build.other_weapons,
                    };
                    match item {
                        Some(item) => items.insert(slot, item),
                        None => items.remove(&slot),
                    }
                };
                let previous = replace(&mut self.build, item);
                let result = calculate(&self.build);
                if result.is_err() {
                    replace(&mut self.build, previous);
                }
                result
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_calculation_restores_the_config_and_override() {
        let key = "conditionMoving";
        let mut session = BuildSession::new(
            Build::new(),
            ConfigOverrides {
                inputs: [(key.to_owned(), ConfigInputValue::Bool(true))].into(),
                custom_modifier_blocks: None,
            },
            str::to_owned,
        );
        let inputs = |build: &Build| build.config.raw_inputs.values.clone();
        let prior = inputs(session.build());
        let deleted = BuildPatch::ConfigInput {
            key: key.to_owned(),
            value: None,
        };
        assert_eq!(
            session.apply_patch(deleted, str::to_owned, |build| {
                assert!(!inputs(build).contains_key(key));
                Err::<(), _>("calculation failed")
            }),
            Err("calculation failed")
        );
        assert_eq!(inputs(session.build()), prior);
        // Force a new projection to verify the override was rolled back as well.
        let next = BuildPatch::ConfigInput {
            key: "anotherKey".to_owned(),
            value: None,
        };
        assert_eq!(
            session.apply_patch(next, str::to_owned, |build| Ok::<_, ()>(inputs(build))),
            Ok(prior)
        );
    }
}
