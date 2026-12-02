//! Thin WASM adapter for minimal scalar calculation (`calculate_json`).

/// Parses `input_json` into minimal input plus a modifier text list, runs one
/// minimal calculation using the active staged data, and returns JSON.
pub fn calculate_json(input_json: &str) -> Result<String, String> {
    let data = crate::state::build_data();
    pobr_build::api::minimal::calculate_minimal_json(
        input_json,
        data.as_deref().map_err(String::as_str),
    )
}
