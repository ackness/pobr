//! Structured CLI error envelope and deterministic exit codes.
//!
//! Error codes match `pobr_build::api::ApiError` (`bad_request`, `decode_error`,
//! `not_initialized`, `unknown_tree_version`, `tree_version_mismatch`, `internal`)
//! plus CLI-specific codes (`data_not_found`, `network_error`).

use std::fmt;
use std::io::ErrorKind;
use std::process::ExitCode;

use pobr_build::api::ApiError;
use pobr_gamedata::LoadError;
use serde::{Deserialize, Serialize};

use crate::CliError;

pub const EXIT_OK: u8 = 0;
pub const EXIT_INTERNAL: u8 = 1;
pub const EXIT_BAD_REQUEST: u8 = 2;
pub const EXIT_DECODE_ERROR: u8 = 3;
pub const EXIT_DATA_ERROR: u8 = 4;
pub const EXIT_NETWORK_ERROR: u8 = 5;

/// Outward JSON error payload written to stderr for new subcommands or `--json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CliErrorJson {
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slot: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

/// Structured CLI failure carrying an API-compatible code and deterministic exit code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CliFailure {
    pub code: &'static str,
    pub message: String,
    pub slot: Option<String>,
    pub hint: Option<String>,
    pub exit_code: u8,
}

impl CliFailure {
    pub fn bad_request(message: impl Into<String>) -> Self {
        Self {
            code: "bad_request",
            message: message.into(),
            slot: None,
            hint: None,
            exit_code: EXIT_BAD_REQUEST,
        }
    }

    pub fn output_budget(message: impl Into<String>, hint: impl Into<String>) -> Self {
        Self {
            code: "output_budget",
            message: message.into(),
            slot: None,
            hint: Some(hint.into()),
            exit_code: EXIT_BAD_REQUEST,
        }
    }

    pub fn input_too_large(message: impl Into<String>, hint: impl Into<String>) -> Self {
        Self {
            code: "input_too_large",
            message: message.into(),
            slot: None,
            hint: Some(hint.into()),
            exit_code: EXIT_BAD_REQUEST,
        }
    }

    pub fn cookie_rejected(message: impl Into<String>) -> Self {
        Self {
            code: "cookie_rejected",
            message: message.into(),
            slot: None,
            hint: Some(
                "PoBR never accepts POESESSID or session cookies; use public zero-cookie queries or offline item text.".to_string(),
            ),
            exit_code: EXIT_BAD_REQUEST,
        }
    }

    pub fn coverage_gate_required(message: impl Into<String>, gate_key: &str) -> Self {
        Self {
            code: "coverage_gate_required",
            message: message.into(),
            slot: None,
            hint: Some(format!(
                "Run `pobr audit` to inspect unmodelled/unparsed lines, confirm core mechanics with the user, then retry with `--ack-coverage {gate_key}` or `--autonomous`."
            )),
            exit_code: EXIT_BAD_REQUEST,
        }
    }

    pub fn expectation_mismatch(message: impl Into<String>) -> Self {
        Self {
            code: "expectation_mismatch",
            message: message.into(),
            slot: None,
            hint: None,
            exit_code: EXIT_BAD_REQUEST,
        }
    }

    pub fn decode_error(message: impl Into<String>) -> Self {
        Self {
            code: "decode_error",
            message: message.into(),
            slot: None,
            hint: None,
            exit_code: EXIT_DECODE_ERROR,
        }
    }

    pub fn data_not_found(message: impl Into<String>) -> Self {
        Self {
            code: "data_not_found",
            message: message.into(),
            slot: None,
            hint: None,
            exit_code: EXIT_DATA_ERROR,
        }
    }

    pub fn not_initialized(message: impl Into<String>) -> Self {
        Self {
            code: "not_initialized",
            message: message.into(),
            slot: None,
            hint: None,
            exit_code: EXIT_DATA_ERROR,
        }
    }

    pub fn unknown_tree_version(message: impl Into<String>) -> Self {
        Self {
            code: "unknown_tree_version",
            message: message.into(),
            slot: None,
            hint: None,
            exit_code: EXIT_DATA_ERROR,
        }
    }

    pub fn network_error(message: impl Into<String>) -> Self {
        Self {
            code: "network_error",
            message: message.into(),
            slot: None,
            hint: None,
            exit_code: EXIT_NETWORK_ERROR,
        }
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self {
            code: "internal",
            message: message.into(),
            slot: None,
            hint: None,
            exit_code: EXIT_INTERNAL,
        }
    }

    pub fn with_slot(mut self, slot: impl Into<String>) -> Self {
        self.slot = Some(slot.into());
        self
    }

    pub fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    pub fn exit_code(&self) -> ExitCode {
        ExitCode::from(self.exit_code)
    }

    pub fn to_json(&self) -> CliErrorJson {
        CliErrorJson {
            code: self.code.to_string(),
            message: self.message.clone(),
            slot: self.slot.clone(),
            hint: self.hint.clone(),
        }
    }

    pub fn to_json_string(&self) -> String {
        serde_json::to_string(&self.to_json()).unwrap_or_else(|_| self.message.clone())
    }
}

/// Maps an [`ApiError`] / CLI error `code` string to its deterministic exit code.
pub fn exit_code_for_code(code: &str) -> u8 {
    match code {
        "bad_request"
        | "usage"
        | "unknown_language"
        | "output_budget"
        | "input_too_large"
        | "cookie_rejected"
        | "coverage_gate_required"
        | "expectation_mismatch" => EXIT_BAD_REQUEST,
        "decode_error" => EXIT_DECODE_ERROR,
        "data_not_found" | "not_initialized" | "unknown_tree_version" | "tree_version_mismatch" => {
            EXIT_DATA_ERROR
        }
        "network_error" | "upstream_error" => EXIT_NETWORK_ERROR,
        _ => EXIT_INTERNAL,
    }
}

impl fmt::Display for CliFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for CliFailure {}

impl From<ApiError> for CliFailure {
    fn from(err: ApiError) -> Self {
        let exit_code = exit_code_for_code(err.code);
        Self {
            code: err.code,
            message: err.message,
            slot: err.slot,
            hint: None,
            exit_code,
        }
    }
}

impl From<LoadError> for CliFailure {
    fn from(err: LoadError) -> Self {
        match &err {
            LoadError::UnknownTreeVersion { .. } => Self {
                code: "unknown_tree_version",
                message: err.to_string(),
                slot: None,
                hint: None,
                exit_code: EXIT_DATA_ERROR,
            },
            LoadError::TreeVersionMismatch { .. } => Self {
                code: "tree_version_mismatch",
                message: err.to_string(),
                slot: None,
                hint: None,
                exit_code: EXIT_DATA_ERROR,
            },
            LoadError::Io { source, .. } if source.kind() == ErrorKind::NotFound => {
                Self::data_not_found(err.to_string())
            }
            LoadError::Io { .. }
            | LoadError::Parse { .. }
            | LoadError::Overlay { .. }
            | LoadError::Integrity { .. } => Self::not_initialized(err.to_string()),
        }
    }
}

impl From<CliError> for CliFailure {
    fn from(err: CliError) -> Self {
        match err {
            CliError::BuildCode(e) => Self::decode_error(format!("build code error: {e}")),
            CliError::ItemText(e) => Self::decode_error(format!("item text parse error: {e}")),
            CliError::GameData(e) => Self::from(e),
            CliError::UnknownLanguage { .. } => Self::bad_request(err.to_string()),
            CliError::Build(e) => match e {
                pobr_build::BuildError::Code(c) => Self::decode_error(c.to_string()),
                pobr_build::BuildError::Xml(pobr_build::XmlError::UnsupportedTree(v)) => {
                    Self::unknown_tree_version(pobr_build::XmlError::UnsupportedTree(v).to_string())
                }
                pobr_build::BuildError::Xml(x) => Self::decode_error(x.to_string()),
                pobr_build::BuildError::UnrecognizedImport => {
                    Self::decode_error(pobr_build::BuildError::UnrecognizedImport.to_string())
                }
                other => Self::internal(other.to_string()),
            },
            CliError::Locale(msg) => Self::not_initialized(msg),
            CliError::ModParse(msg) => Self::internal(msg),
            CliError::Json(e) => Self::internal(e.to_string()),
        }
    }
}

impl From<serde_json::Error> for CliFailure {
    fn from(err: serde_json::Error) -> Self {
        Self::internal(err.to_string())
    }
}

impl From<std::io::Error> for CliFailure {
    fn from(err: std::io::Error) -> Self {
        match err.kind() {
            ErrorKind::NotFound | ErrorKind::InvalidInput => Self::bad_request(err.to_string()),
            _ => Self::internal(err.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exit_codes_match_contract() {
        assert_eq!(exit_code_for_code("bad_request"), 2);
        assert_eq!(exit_code_for_code("usage"), 2);
        assert_eq!(exit_code_for_code("decode_error"), 3);
        assert_eq!(exit_code_for_code("data_not_found"), 4);
        assert_eq!(exit_code_for_code("not_initialized"), 4);
        assert_eq!(exit_code_for_code("unknown_tree_version"), 4);
        assert_eq!(exit_code_for_code("tree_version_mismatch"), 4);
        assert_eq!(exit_code_for_code("network_error"), 5);
        assert_eq!(exit_code_for_code("internal"), 1);
    }

    #[test]
    fn api_error_slot_roundtrips_in_json_envelope() {
        let err: CliFailure = ApiError::bad_request("unknown slot")
            .with_slot("ring9")
            .into();
        assert_eq!(err.exit_code, EXIT_BAD_REQUEST);
        let parsed: CliErrorJson = serde_json::from_str(&err.to_json_string()).unwrap();
        assert_eq!(parsed.code, "bad_request");
        assert_eq!(parsed.message, "unknown slot");
        assert_eq!(parsed.slot.as_deref(), Some("ring9"));

        let no_slot = CliFailure::data_not_found("missing data");
        assert_eq!(no_slot.exit_code, EXIT_DATA_ERROR);
        assert!(!no_slot.to_json_string().contains("\"slot\""));
    }
}
