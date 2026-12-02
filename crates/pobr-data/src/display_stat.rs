use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct DisplayStatId(String);

impl DisplayStatId {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for DisplayStatId {
    fn from(value: &str) -> Self {
        Self::new(value)
    }
}

impl From<String> for DisplayStatId {
    fn from(value: String) -> Self {
        Self::new(value)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub enum DisplayStatCategory {
    Offence,
    HitDamage,
    DotDamage,
    Ailment,
    SkillMechanics,
    Defence,
    Resistance,
    Avoidance,
    Mitigation,
    Resource,
    Recovery,
    Degen,
    Cost,
    Requirement,
    Minion,
    Enemy,
    Utility,
    Misc,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub enum StatValueType {
    Number,
    Percent,
    TimeSeconds,
    Text,
    Bool,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum BreakdownPolicy {
    Required,
    Optional,
    None,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DisplayStatDefinition {
    pub id: DisplayStatId,
    pub label: Option<String>,
    pub category: DisplayStatCategory,
    pub value_type: StatValueType,
    pub format: Option<String>,
    pub default_visible: bool,
    pub comparison_visible: bool,
    pub higher_is_better: Option<bool>,
    pub breakdown_policy: BreakdownPolicy,
}

impl DisplayStatDefinition {
    /// A computed display-stat definition, with sensible defaults (visible,
    /// comparable, higher-is-better).
    pub fn computed(
        id: impl Into<DisplayStatId>,
        category: DisplayStatCategory,
        value_type: StatValueType,
    ) -> Self {
        Self {
            id: id.into(),
            label: None,
            category,
            value_type,
            format: None,
            default_visible: true,
            comparison_visible: true,
            higher_is_better: Some(true),
            breakdown_policy: BreakdownPolicy::Optional,
        }
    }

    pub fn with_higher_is_better(mut self, higher_is_better: Option<bool>) -> Self {
        self.higher_is_better = higher_is_better;
        self
    }
}

/// A display stat's concrete value (a calc result → a UI-friendly value).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct DisplayStatValue {
    #[cfg_attr(feature = "ts-rs", ts(as = "String"))]
    pub id: DisplayStatId,
    /// `null` = marked unavailable by the calculation side (e.g. `∞` for ChaosMaxHit).
    #[cfg_attr(feature = "ts-rs", ts(type = "number | null"))]
    pub value: f64,
    pub category: DisplayStatCategory,
}
