use std::collections::{BTreeMap, BTreeSet};

use pobr_core::pack::SocketGrant;
use serde::Deserialize;

use super::{BaseItemRow, parse_member};
use crate::{StatRow, TableDoc};

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Core {
    base_item_type: usize,
    #[serde(rename = "Type")]
    kind: usize,
}

#[derive(Deserialize)]
struct CoreType {
    #[serde(rename = "Id")]
    kind: String,
    #[serde(rename = "EffectStat")]
    effect: Option<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ItemClass {
    item_class_flags: Vec<u16>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Category {
    id: String,
    target_item_classes: Vec<u16>,
    #[serde(rename = "Unknown0")]
    class_flag: u16,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Grant {
    soul_core: usize,
    stat_category: usize,
    stats: Vec<usize>,
    stats_values: Vec<i32>,
    bonded_stats: Vec<usize>,
    bonded_stats_values: Vec<i32>,
}

#[derive(Default)]
pub(crate) struct BaseInputs {
    pub implicits: BTreeSet<usize>,
    pub augments: BTreeMap<String, Vec<SocketGrant>>,
}

pub(crate) fn base_inputs(
    members: &BTreeMap<&str, Vec<u8>>,
    stats: &TableDoc<StatRow>,
) -> Result<BaseInputs, String> {
    let bases: TableDoc<BaseItemRow> = parse_member(members, "facts/tables/BaseItemTypes.json")?;
    let cores: TableDoc<Core> = parse_member(members, "facts/tables/SoulCores.json")?;
    let categories: TableDoc<Category> =
        parse_member(members, "facts/tables/SoulCoreStatCategories.json")?;
    let grants: TableDoc<Grant> = parse_member(members, "facts/tables/SoulCoreStats.json")?;
    let types: TableDoc<CoreType> = parse_member(members, "facts/tables/SoulCoreTypes.json")?;
    let items: TableDoc<ItemClass> = parse_member(members, "facts/tables/ItemClasses.json")?;
    let types = types.index(|v| v);
    let by_stat: BTreeMap<_, _> = stats.rows.iter().map(|r| (r.row, &r.values)).collect();
    let mut out = BaseInputs::default();
    let mut names = BTreeMap::new();
    for row in bases.rows {
        out.implicits.extend(row.values.implicit_mods);
        names.insert(row.row, row.values.name);
    }
    let mut socketables = BTreeMap::new();
    let mut seen_names = BTreeSet::new();
    for row in cores.rows {
        let name = names
            .get(&row.values.base_item_type)
            .ok_or_else(|| format!("unknown base in SoulCores row {}", row.row))?;
        let ty = types.get(&row.values.kind).ok_or("unknown SoulCoreType")?;
        let effect = ty
            .effect
            .map(|s| {
                by_stat
                    .get(&s)
                    .map(|s| &s.id)
                    .ok_or("unknown augment effect stat")
            })
            .transpose()?;
        if name.is_empty()
            || !seen_names.insert(name)
            || socketables
                .insert(row.row, (name, &ty.kind, effect))
                .is_some()
        {
            return Err(format!("ambiguous socketable in SoulCores row {}", row.row));
        }
    }
    // A category accepts an explicit class OR its shared item-class flag.
    let mut classes = BTreeMap::new();
    for row in categories.rows {
        let c = row.values;
        let mut targets = c.target_item_classes;
        for item in &items.rows {
            if item.values.item_class_flags.contains(&c.class_flag) {
                targets.push(u16::try_from(item.row).map_err(|e| e.to_string())?);
            }
        }
        if targets.is_empty() && c.id != "All" {
            return Err(format!("unknown socketable target for {}", c.id));
        }
        classes.insert(
            row.row,
            (c.id.to_ascii_lowercase().replace(' ', "_"), targets),
        );
    }
    for row in grants.rows {
        let g = row.values;
        let invalid = || {
            format!(
                "invalid reference or mismatched values in SoulCoreStats row {}",
                row.row
            )
        };
        let (name, kind, effect) = socketables.get(&g.soul_core).ok_or_else(invalid)?;
        let (category, classes) = classes.get(&g.stat_category).ok_or_else(invalid)?;
        let join = |ids: Vec<usize>, values: Vec<i32>| {
            (ids.len() == values.len()).ok_or_else(invalid)?;
            ids.into_iter()
                .zip(values)
                .map(|(id, v)| {
                    let stat = by_stat.get(&id).ok_or_else(invalid)?;
                    Ok((stat.id.clone(), v, stat.scalable))
                })
                .collect::<Result<Vec<_>, String>>()
        };
        out.augments
            .entry((*name).clone())
            .or_default()
            .push(SocketGrant {
                kind: (*kind).clone(),
                category: category.clone(),
                classes: classes.clone(),
                effect_stat: effect.cloned(),
                stats: join(g.stats, g.stats_values)?,
                bonded: join(g.bonded_stats, g.bonded_stats_values)?,
            });
    }
    Ok(out)
}
