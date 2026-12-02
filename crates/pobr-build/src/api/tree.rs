//! Passive tree edit preview and tree-version conversion JSON endpoints.

use std::collections::BTreeSet;

use pobr_data::catalog::PassiveNodeKind;
use pobr_gamedata::GameData;
use pobr_tree::allocation::{
    Allocation, AllocationPoints, AllocationTree, EditAction, EditResult, Grant,
};
use serde::{Deserialize, Serialize};

use super::ApiError;
use super::request::{
    CalculateBuildRequest, apply_request_overrides_with, parse_build_from_request,
};
use crate::{BuildData, active_selection, decode_pob_code, encode_pob_code, parse_build_sets};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-rs", ts(rename = "TreeEditRequest"))]
pub struct EditRequest {
    pub request: CalculateBuildRequest,
    pub node: u32,
    #[cfg_attr(feature = "ts-rs", ts(type = "0 | 1 | 2"))]
    pub mode: u8,
    pub action: EditAction,
    /// Campaign reward points earned. Planning defaults to the complete campaign.
    #[serde(default = "campaign_points")]
    #[cfg_attr(feature = "ts-rs", ts(as = "Option<u32>", optional))]
    pub quest_points: u32,
}

fn campaign_points() -> u32 {
    24
}

#[derive(Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-rs", ts(rename = "TreeEditResponse"))]
pub struct EditResponse {
    pub valid: bool,
    pub reason: Option<String>,
    pub result: Option<EditResult>,
    #[cfg_attr(feature = "ts-rs", ts(optional = nullable))]
    pub current_points: Option<AllocationPoints>,
}

pub fn preview_tree_edit_json<D, G>(
    input: &str,
    get_data: impl FnOnce() -> Result<D, ApiError>,
    get_game: impl FnOnce() -> Result<G, ApiError>,
    localize: impl Fn(&str) -> String + Copy,
) -> Result<String, ApiError>
where
    D: std::ops::Deref<Target = BuildData>,
    G: std::ops::Deref<Target = GameData>,
{
    let req: EditRequest =
        serde_json::from_str(input).map_err(|e| ApiError::bad_request(e.to_string()))?;
    if req.quest_points > 24 {
        return Err(ApiError::bad_request(
            "quest_points must be between 0 and 24",
        ));
    }
    let data = get_data()?;
    let mut build = parse_build_from_request(&req.request)?;
    let _ = apply_request_overrides_with(&mut build, &req.request, &data, localize)?;
    let effects = crate::calc_orchestrator::passive_jewel_state(&build, &data);
    let nodes = data.passive_nodes_for(build.tree_version.as_deref());
    let active = usize::from(build.weapon_set.number() - 1);
    let allocated: BTreeSet<_> = build.tree.allocated_nodes.iter().map(|id| id.0).collect();
    let allocation = if let Some(swap) = &req.request.weapon_swap {
        let exclusive = swap
            .exclusive_nodes
            .each_ref()
            .map(|s| s.iter().copied().collect::<BTreeSet<_>>());
        if !exclusive[active].is_subset(&allocated)
            || !exclusive[1 - active].is_disjoint(&allocated)
        {
            return Err(ApiError::bad_request(
                "allocated_nodes must materialize the active weapon set",
            ));
        }
        Allocation {
            shared: allocated.difference(&exclusive[active]).copied().collect(),
            exclusive,
        }
    } else if let Some(other) = &build.other_weapon_set_nodes {
        let other: BTreeSet<_> = other.iter().map(|id| id.0).collect();
        let mut exclusive = [BTreeSet::new(), BTreeSet::new()];
        exclusive[active] = allocated.difference(&other).copied().collect();
        exclusive[1 - active] = other.difference(&allocated).copied().collect();
        Allocation {
            shared: allocated.intersection(&other).copied().collect(),
            exclusive,
        }
    } else {
        Allocation {
            shared: allocated,
            ..Default::default()
        }
    };
    let mut tree = AllocationTree::new(nodes.values());
    tree.class_starts = effects.class_starts.values().copied().collect();
    let Some(root) = effects
        .class_starts
        .get(&build.character.class_name.to_lowercase())
    else {
        return Err(ApiError::bad_request("class start unavailable"));
    };
    tree.roots.insert(*root);
    let game = get_game()?;
    let meta = game
        .passive_tree_meta()
        .map_err(|e| ApiError::bad_request(e.to_string()))?;
    tree.ascendancy = meta
        .classes
        .iter()
        .filter(|c| c.name == build.character.class_name)
        .flat_map(|c| &c.ascendancies)
        .find(|a| a.name == build.character.ascendancy_name)
        .map(|a| a.id.clone());
    tree.roots.extend(
        nodes
            .values()
            .filter(|n| {
                n.kind == PassiveNodeKind::AscendancyStart
                    && n.ascendancy_id.is_some()
                    && n.ascendancy_id == tree.ascendancy
            })
            .map(|n| n.skill),
    );
    tree.grants = effects
        .allocation_grants
        .iter()
        .map(|g| Grant {
            source: g.source,
            nodes: g.nodes.clone(),
            roots: g.roots.clone(),
        })
        .collect();
    tree.points_max = build.character.level.saturating_sub(1) + req.quest_points;
    tree.weapon_points_base = req.quest_points;
    let current_points = tree.current_points(&allocation);
    let response = match tree.edit(&allocation, req.node, req.mode, req.action) {
        Ok(result) => EditResponse {
            valid: true,
            reason: None,
            result: Some(result),
            current_points,
        },
        Err(reason) => EditResponse {
            valid: false,
            reason: Some(reason),
            result: None,
            current_points,
        },
    };
    serde_json::to_string(&response).map_err(|e| e.to_string().into())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-rs", ts(rename = "TreeConversionRequest"))]
pub struct ConversionRequest {
    pub code: String,
    #[serde(default)]
    #[cfg_attr(feature = "ts-rs", ts(as = "Option<bool>", optional))]
    pub all_specs: bool,
}

#[derive(Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-rs", ts(rename = "TreeConversionResponse"))]
pub struct ConversionResponse {
    pub code: String,
    pub specs: Vec<crate::tree_convert::SpecConversion>,
}

pub fn preview_tree_conversion_json<D, G>(
    input: &str,
    get_data: impl FnOnce() -> Result<D, ApiError>,
    get_game: impl FnOnce() -> Result<G, ApiError>,
) -> Result<String, ApiError>
where
    D: std::ops::Deref<Target = BuildData>,
    G: std::ops::Deref<Target = GameData>,
{
    let req: ConversionRequest =
        serde_json::from_str(input).map_err(|e| ApiError::bad_request(e.to_string()))?;
    let xml = decode_pob_code(&req.code).map_err(|e| ApiError::bad_request(e.to_string()))?;
    let data = get_data()?;
    let game = get_game()?;
    let meta = game
        .passive_tree_meta()
        .map_err(|e| ApiError::bad_request(e.to_string()))?;
    let indices = if req.all_specs {
        parse_build_sets(&xml)
            .map_err(|e| ApiError::bad_request(e.to_string()))?
            .trees
            .iter()
            .map(|s| s.id)
            .collect()
    } else {
        vec![active_selection(&xml).tree.unwrap_or(1)]
    };
    let conversion = crate::tree_convert::preview_conversion(
        &xml,
        &data,
        &meta,
        game.tree_version().map_err(ApiError::from)?,
        &indices,
    )
    .map_err(ApiError::bad_request)?;
    let response = ConversionResponse {
        code: encode_pob_code(&conversion.xml).map_err(|e| ApiError::bad_request(e.to_string()))?,
        specs: conversion.specs,
    };
    serde_json::to_string(&response).map_err(|e| ApiError::bad_request(e.to_string()))
}
