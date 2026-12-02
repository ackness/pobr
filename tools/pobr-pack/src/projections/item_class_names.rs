//! English item class names (`overlay/item_class_names.json`, schema `repoe-item-class-names/v1`).
//!
//! Direct port of `RePoE/release/item_class_names.py`.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value, json};

use crate::facts::reader::VerifiedFacts;
use crate::facts::trust::require;
use crate::ordinary_facts::pretty_bytes;

const SCHEMA: &str = "repoe-item-class-names/v1";
const TABLE: &str = "ItemClasses";
const SCOPE: &str = "ItemClasses.Name";

pub(crate) fn project(facts: &mut VerifiedFacts) -> Result<Vec<u8>, String> {
    facts.ensure_tables(&[TABLE])?;
    let table = &facts.documents["tables/ItemClasses.json"];
    require(table["table"] == TABLE, "Expected the ItemClasses table")?;
    let rows = table["rows"]
        .as_array()
        .ok_or("ItemClasses: rows must be an array")?;

    let mut ids = BTreeSet::new();
    let mut names: BTreeMap<String, String> = BTreeMap::new();
    for row in rows {
        let values = row
            .get("values")
            .and_then(Value::as_object)
            .ok_or("ItemClasses: row needs values")?;
        let key = values
            .get("Id")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .ok_or("ItemClasses: Id must be a nonblank string")?;
        require(
            ids.insert(key.to_owned()),
            &format!("ItemClasses: duplicate Id {key:?}"),
        )?;
        let name = values
            .get("Name")
            .and_then(Value::as_str)
            .ok_or("ItemClasses: Name must be a string")?;
        if !name.trim().is_empty() {
            names.insert(key.to_owned(), name.to_owned());
        }
    }

    let mut scope_map = Map::new();
    scope_map.insert(
        SCOPE.into(),
        Value::Object(
            names
                .into_iter()
                .map(|(k, v)| (k, Value::String(v)))
                .collect(),
        ),
    );
    let doc = json!({
        "_meta": {
            "schema": SCHEMA,
            "game": "poe2",
            "game_patch": facts.game_patch()?,
            "realm": facts.realm()?,
        },
        "scopes": Value::Object(scope_map),
    });
    pretty_bytes(&doc)
}
