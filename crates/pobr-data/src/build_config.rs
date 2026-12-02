//! Config enums the build layer needs.
//!
//! `BuildConfig` itself lives in `pobr-build`, because `to_calc_config()` needs
//! `pobr-core` and this crate may not depend on it. Only the stable, logic-free
//! enums belong here.

use serde::{Deserialize, Serialize};

/// A PoB custom modifier group in its editable form. Text is retained even
/// when the group is disabled so exporting a build does not discard it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct CustomModifierBlock {
    pub title: String,
    pub enabled: bool,
    pub text: String,
}

/// Which tab the build is currently showing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum ViewMode {
    Calcs,
    Items,
    #[default]
    Tree,
    Skills,
    Config,
    Import,
}

/// Bandit quest reward. Round-trips through the PoB build XML.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum BanditChoice {
    #[default]
    None,
    Kraityn,
    Alira,
    Oak,
}

// The domain config enum is externally tagged. The JSON adapter accepts only
// these bare primitives (see json_to_config_value).
#[cfg(feature = "ts-rs")]
#[derive(ts_rs::TS)]
#[ts(rename = "ConfigInputValue", untagged)]
#[allow(dead_code)]
pub enum ConfigInputJson {
    Boolean(bool),
    Number(f64),
    Text(String),
}
