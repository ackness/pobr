//! Join native buff values to their granted stats, never to the optional input stat list.
use std::collections::BTreeMap;

use pobr_core::pack::BuffTemplate;
use serde::Deserialize;

use super::{TableDoc, parse_member};

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Template {
    id: String,
    buff_definition: usize,
    #[serde(rename = "Buff_StatValues")]
    values: Vec<i32>,
    #[serde(rename = "Unknown0")]
    duration: f64,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Definition {
    granted_stats: Vec<usize>,
    granted_flags: Vec<usize>,
}

pub(crate) fn player_buffs(
    members: &BTreeMap<&str, Vec<u8>>,
    stats: &BTreeMap<usize, (String, bool)>,
) -> Result<BTreeMap<String, BuffTemplate>, String> {
    let defs: TableDoc<Definition> = parse_member(members, "facts/tables/BuffDefinitions.json")?;
    let templates: TableDoc<Template> = parse_member(members, "facts/tables/BuffTemplates.json")?;
    let defs: BTreeMap<_, _> = defs.rows.into_iter().map(|r| (r.row, r.values)).collect();
    let mut buffs = BTreeMap::new();
    for row in templates.rows {
        let Template {
            id,
            buff_definition,
            values,
            duration,
        } = row.values;
        if id != "ArchonElemental" && !id.starts_with("WildwoodEmpowerment") {
            continue;
        }
        let def = defs
            .get(&buff_definition)
            .ok_or_else(|| format!("{id}: missing buff definition {buff_definition}"))?;
        if def.granted_stats.len() != values.len() || duration < 0. {
            return Err(format!("{id}: invalid buff values or duration"));
        }
        let mut grants = BTreeMap::new();
        let flags = def.granted_flags.iter().map(|key| (key, 1));
        for (key, v) in def.granted_stats.iter().zip(values).chain(flags) {
            let (stat, _) = stats
                .get(key)
                .ok_or_else(|| format!("{id}: unknown buff stat {key}"))?;
            if v != 0 && grants.insert(stat.clone(), v).is_some() {
                return Err(format!("{id}: duplicate buff stat {stat}"));
            }
        }
        let buff = BuffTemplate {
            duration,
            stats: grants,
        };
        if buffs.insert(id.clone(), buff).is_some() {
            return Err(format!("duplicate buff template {id}"));
        }
    }
    Ok(buffs)
}
