//! Verified RePoE native facts input: structural envelope checking and physical tables.

mod model;
mod physical;
pub(crate) mod reader;
pub(crate) mod trust;

pub(crate) use physical::validated_rows;

fn json_bytes(value: &impl serde::Serialize) -> Result<Vec<u8>, String> {
    let mut bytes = serde_json::to_vec(value).map_err(|e| e.to_string())?;
    bytes.push(b'\n');
    Ok(bytes)
}
