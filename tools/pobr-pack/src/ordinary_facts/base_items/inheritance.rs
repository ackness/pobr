//! Explicit community interpretation of pinned item metadata, in the ordinary DTO.

mod source;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use pobr_data::catalog::BaseItemDef;
use serde_json::json;

use crate::facts::reader::{Tables, VerifiedFacts};
use crate::ordinary_facts::convert::{column, text};

pub(in crate::ordinary_facts) const POLICY: &str =
    "pypoe-66d1d744-base-tag-child-first-ordered-union/v1";
const FORMAT: &str = "repoe-item-inheritance/v1";

pub(in crate::ordinary_facts) fn convert(
    input: &VerifiedFacts,
    bases: &mut [BaseItemDef],
    path: &Path,
) -> Result<(), String> {
    let document = source::open(path, &input.manifest)?;
    let tables = Tables::selected(input, &super::TABLES)?;
    column(
        input,
        "BaseItemTypes",
        &["InheritsFrom"],
        &json!({
            "name":"InheritsFrom","type":"string","array":false,"interval":false,"references":null
        }),
    )?;
    let roots = document["roots"].as_object().ok_or("missing item roots")?;
    let mut selected_roots = BTreeSet::new();
    let mut by_id = BTreeMap::new();
    for row in 0..tables.len("BaseItemTypes") {
        let raw = tables.row("BaseItemTypes", row)?;
        let stem = text(&raw["InheritsFrom"])?;
        let root = format!("{stem}.it");
        source::resource(&root)?;
        if !roots.contains_key(&root) {
            return Err(format!(
                "BaseItemTypes/{row}: missing inheritance root {root}"
            ));
        }
        selected_roots.insert(root.clone());
        by_id.insert(text(&raw["Id"])?.to_owned(), root);
    }
    if selected_roots != roots.keys().cloned().collect() {
        return Err("inheritance root inventory differs from selected BaseItemTypes".into());
    }
    for base in bases {
        let root = by_id.get(&base.id).ok_or("base has no source row")?;
        let interpretation = &roots[root]["tag_interpretation"];
        if interpretation["status"] == "supported" {
            let inherited: Vec<String> = serde_json::from_value(interpretation["tags"].clone())
                .map_err(|e| format!("inherited tags: {e}"))?;
            // BaseItemDef tags already represent a set in the ordinary loader.
            base.tags.extend(inherited);
            base.tags.sort();
            base.tags.dedup();
        }
    }
    Ok(())
}
