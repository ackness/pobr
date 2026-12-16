//! Writes a "single-set edit result" back into a multi-set build XML — so exporting
//! doesn't lose the other loadouts.
//!
//! `xml_write::write_build_xml` **fully regenerates** a single-set XML from the edit
//! state. If that were used as the export output directly, importing a multi-set build
//! and exporting once would wipe out every other Spec / SkillSet / ItemSet, along with
//! their `title` (the basis loadout binding relies on).
//!
//! [`merge_active_sets`] therefore works the other way around: it takes the **original
//! XML as the base** and replaces the active sets and editable global fields with
//! the edit result, preserving the other sets. Same idea as
//! [`crate::loadout::select_sets`] — the multi-set data always lives in the XML, and the
//! edit state is just one slice of it.
//!
//! # Item pool
//!
//! `<Item id>` is a **global pool** under `<Items>`, shared by reference (`itemId`)
//! across multiple ItemSets. Reuse matching entries and append only missing
//! copies. Never overwrite or remove originals referenced by other sets.

use std::collections::{BTreeMap, VecDeque};

use crate::loadout::{active_selection, set_tag_attr};
use crate::xml_build::{
    attr_value, projected_weapon_groups, read_raw_item_text, skill_weapon_mask, weapon_slot,
};
use quick_xml::{
    Reader,
    events::{BytesStart, Event},
};

/// Merges `edited` (a single-set XML) back into `base` (possibly multi-set), replacing
/// the sets that `base` has as active plus Build/Config/Notes.
///
/// Missing set categories are left unchanged. Global fields absent from `edited`
/// are removed, so clearing notes or config does not revive old values.
pub fn merge_active_sets(base: &str, edited: &str) -> String {
    let sel = active_selection(base);
    let mut out = base.to_string();

    for tag in ["Build", "Notes", "Party"] {
        replace_global(&mut out, edited, tag);
    }
    merge_active_config(&mut out, edited);

    // Legacy flat Skills must be materialized before replacing its active set.
    if nth_element(&out, "SkillSet", 1).is_none()
        && let Some(range) = nth_element(edited, "Skills", 1)
    {
        let mut skills = edited[range].to_string();
        if let Some(old) = nth_element(&out, "Skills", 1) {
            skills = preserve_skill_metadata(&out[old.clone()], &skills);
            skills = merge_attrs(&out[old], &skills, "Skills");
        }
        replace_global(&mut out, &skills, "Skills");
    }

    // Tree sockets reference the same item pool as equipment slots.
    let (renumbered, blocks) = merge_item_pool(base, edited);

    // Tree / skills: self-contained elements, replaced wholesale, keeping the original title/id attributes
    for (tag, idx) in [
        ("Spec", sel.tree.unwrap_or(1)),
        ("SkillSet", sel.skill.unwrap_or(1)),
    ] {
        let (Some(new_el), Some(old)) = (
            nth_element(&renumbered, tag, 1),
            if tag == "SkillSet" {
                element_by_id(&out, tag, idx)
            } else {
                nth_element(&out, tag, idx)
            },
        ) else {
            continue;
        };
        let content = if tag == "SkillSet" {
            preserve_skill_metadata(&out[old.clone()], &renumbered[new_el])
        } else {
            renumbered[new_el].to_string()
        };
        let merged = merge_attrs(&out[old.clone()], &content, tag);
        out.replace_range(old, &merged);
    }

    // Replace only the selected ItemSet, keeping its identity.
    let item_id = sel.item.unwrap_or(1);
    if let Some(new_set) = nth_element(&renumbered, "ItemSet", 1)
        && let Some(old) = element_by_id(&out, "ItemSet", item_id)
            .or_else(|| nth_element(&out, "ItemSet", item_id))
    {
        let merged = merge_attrs(&out[old.clone()], &renumbered[new_set], "ItemSet");
        out.replace_range(old, &merged);
    }
    if !blocks.is_empty()
        && let Some(at) = out.find("<ItemSet")
    {
        // Match the indentation of the line at the insertion point.
        let indent = out[..at].rfind('\n').map_or_default(|nl| at - nl - 1);
        let pad = " ".repeat(indent);
        out.insert_str(at, &format!("{blocks}{pad}"));
    }

    out
}

/// Carry the weapon group outside the editor's two slots through a source-backed export.
pub(crate) fn merge_preserving_hidden_weapons(
    base: &str,
    edited: &str,
    source_sets: [u8; 2],
) -> Result<String, String> {
    let selection = active_selection(base);
    let item_set = |xml: &str| {
        let id = selection.item.unwrap_or(1);
        element_by_id(xml, "ItemSet", id).or_else(|| nth_element(xml, "ItemSet", id))
    };
    let spec = |xml: &str| nth_element(xml, "Spec", selection.tree.unwrap_or(1));
    let skill_set = |xml: &str| {
        element_by_id(xml, "SkillSet", selection.skill.unwrap_or(1))
            .or_else(|| nth_element(xml, "Skills", 1))
    };
    let hidden = (1..=3).find(|set| !source_sets.contains(set)).unwrap();
    let hidden_tag = format!("WeaponSet{hidden}");
    let old_item_set = item_set(base).map_or("", |range| &base[range]);
    let hidden_slots: Vec<_> = elements(old_item_set, "Slot")
        .filter(|slot| {
            start_tag(slot).is_some_and(|tag| {
                attr_value(&tag, b"itemId").is_some_and(|id| id != "0")
                    && attr_value(&tag, b"name")
                        .and_then(|name| weapon_slot(&name))
                        .is_some_and(|(set, _)| set == hidden)
            })
        })
        .collect();
    let old_spec = spec(base).map_or("", |range| &base[range]);
    let hidden_nodes =
        elements(old_spec, &hidden_tag).find(|element| !node_ids(element).is_empty());
    let old_skills = skill_set(base).map_or("", |range| &base[range]);
    let has_hidden_skills = elements(old_skills, "Skill").any(|skill| {
        start_tag(skill).is_some_and(|tag| {
            let mask = skill_weapon_mask(&tag);
            mask[usize::from(hidden - 1)] && source_sets.iter().all(|n| !mask[usize::from(n - 1)])
        })
    });
    let mut out = merge_active_sets(base, edited);
    if hidden_slots.is_empty() && hidden_nodes.is_none() && !has_hidden_skills {
        return Ok(out);
    }

    let (base_sets, projected) =
        projected_weapon_groups(base).map_err(|error| error.to_string())?;
    if base_sets != source_sets {
        return Err("The weapon slots do not match the source build's weapon group mapping".into());
    }
    if let Some(range) = item_set(&out) {
        let mut content = out[range.clone()].to_owned();
        let [first, second] = source_sets;
        set_export_attr(&mut content, "pobrWeaponSets", &format!("{first},{second}"));
        for slot in hidden_slots {
            // These slots still reference the original item pool.
            append_child(&mut content, "ItemSet", slot);
        }
        out.replace_range(range, &content);
    }
    if let Some(hidden_nodes) = hidden_nodes {
        let range = spec(&out).ok_or("The source weapon group has no target passive spec")?;
        let edited_spec = &out[range.clone()];
        let mut content = edited_spec.to_owned();
        let old_version = start_tag(old_spec).and_then(|tag| attr_value(&tag, b"treeVersion"));
        let new_version = start_tag(&content).and_then(|tag| attr_value(&tag, b"treeVersion"));
        if old_version.is_some() && old_version != new_version {
            return Err(
                "The hidden weapon group's passive nodes belong to a different tree version".into(),
            );
        }
        let hidden_nodes_csv = node_ids(hidden_nodes);
        let mut nodes = node_ids(&content);
        for source in source_sets {
            let tag = format!("WeaponSet{source}");
            if let Some(range) = nth_element(&content, &tag, 1) {
                let mut exclusive = node_ids(&content[range.clone()]);
                let other = source_sets.into_iter().find(|&n| n != source).unwrap();
                let other_nodes = elements(edited_spec, &format!("WeaponSet{other}"))
                    .next()
                    .map_or_else(Vec::new, node_ids);
                for &node in &hidden_nodes_csv {
                    if nodes.contains(&node)
                        && !other_nodes.contains(&node)
                        && !exclusive.contains(&node)
                    {
                        exclusive.push(node);
                    }
                }
                let mut element = content[range.clone()].to_owned();
                set_export_attr(&mut element, "nodes", &node_csv(&exclusive));
                content.replace_range(range, &element);
            }
        }
        for node in node_ids(old_spec) {
            if hidden_nodes_csv.contains(&node) && !nodes.contains(&node) {
                nodes.push(node);
            }
        }
        set_export_attr(&mut content, "nodes", &node_csv(&nodes));
        append_child(&mut content, "Spec", hidden_nodes);
        out.replace_range(range, &content);
    }
    if let Some(range) = skill_set(&out) {
        let content = preserve_hidden_skill_bindings(
            old_skills,
            &out[range.clone()],
            &projected,
            source_sets,
            hidden,
        )?;
        out.replace_range(range, &content);
    } else if has_hidden_skills {
        return Err("The source weapon group has no target skill set".into());
    }
    Ok(out)
}

fn elements<'a>(xml: &'a str, tag: &'a str) -> impl Iterator<Item = &'a str> {
    (1..).map_while(move |index| nth_element(xml, tag, index).map(|range| &xml[range]))
}

fn start_tag(xml: &str) -> Option<BytesStart<'_>> {
    match Reader::from_str(xml).read_event().ok()? {
        Event::Start(tag) | Event::Empty(tag) => Some(tag),
        _ => None,
    }
}

fn node_ids(xml: &str) -> Vec<u32> {
    let nodes = start_tag(xml)
        .and_then(|tag| attr_value(&tag, b"nodes"))
        .unwrap_or_default();
    nodes
        .split(',')
        .filter_map(|n| n.trim().parse().ok())
        .collect()
}

fn node_csv(nodes: &[u32]) -> String {
    nodes
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

fn set_export_attr(xml: &mut String, name: &str, value: &str) {
    let end = xml.find('>').unwrap();
    if let Some((_, old_value)) = attrs(&xml[..end]).into_iter().find(|(key, _)| key == name) {
        *xml = xml.replacen(
            &format!(" {name}=\"{old_value}\""),
            &format!(" {name}=\"{value}\""),
            1,
        );
    } else {
        let at = if xml[..end].ends_with('/') {
            end - 1
        } else {
            end
        };
        xml.insert_str(at, &format!(" {name}=\"{value}\""));
    }
}
/// ConfigSet is a PoB2 loadout dimension of its own. Replace the selected
/// configuration while retaining other sets and the activeConfigSet id.
fn merge_active_config(out: &mut String, edited: &str) {
    let Some(base_range) = nth_element(out, "Config", 1) else {
        replace_global(out, edited, "Config");
        return;
    };
    let base = &out[base_range.clone()];
    let Some(first_set) = nth_element(base, "ConfigSet", 1) else {
        let start = base.find('>').map_or(base.len(), |at| at + 1);
        let end = base.rfind("</Config>").unwrap_or(start);
        let wrapped = format!(
            "<Config activeConfigSet=\"1\"><ConfigSet id=\"1\" title=\"Default\">{}</ConfigSet></Config>",
            &base[start..end]
        );
        let wrapped = merge_attrs(base, &wrapped, "Config");
        out.replace_range(base_range, &wrapped);
        merge_active_config(out, edited);
        return;
    };
    let config_open = &base[..base.find('>').unwrap_or(0)];
    let active_id = attrs(config_open)
        .into_iter()
        .find(|(name, _)| name == "activeConfigSet")
        .map_or_else(|| "1".to_string(), |(_, value)| value);
    let mut selected = first_set;
    let mut ordinal = 1;
    while let Some(range) = nth_element(base, "ConfigSet", ordinal) {
        let open = &base[range.start..range.start + base[range.clone()].find('>').unwrap_or(0)];
        if attrs(open)
            .iter()
            .any(|(name, value)| name == "id" && value == &active_id)
        {
            selected = range;
            break;
        }
        ordinal += 1;
    }
    let edited_set = nth_element(edited, "Config", 1)
        .map(|range| &edited[range])
        .map(|config| {
            if let Some(range) = nth_element(config, "ConfigSet", 1) {
                config[range].to_string()
            } else {
                // Existing callers also pass a flat legacy Config. Its Inputs
                // replace only the selected set, just like a generated set.
                let start = config.find('>').map_or(config.len(), |at| at + 1);
                let end = config.rfind("</Config>").unwrap_or(start);
                format!(
                    "<ConfigSet id=\"1\" title=\"Default\">{}</ConfigSet>",
                    &config[start..end]
                )
            }
        })
        .unwrap_or_else(|| "<ConfigSet id=\"1\" title=\"Default\"/>".to_string());
    let edited_set = preserve_config_metadata(&base[selected.clone()], &edited_set);
    let merged = merge_attrs(&base[selected.clone()], &edited_set, "ConfigSet");
    out.replace_range(
        base_range.start + selected.start..base_range.start + selected.end,
        &merged,
    );
}

fn preserve_hidden_skill_bindings(
    old: &str,
    edited: &str,
    projected: &[crate::build::SocketGroup],
    source_sets: [u8; 2],
    hidden: u8,
) -> Result<String, String> {
    let identity = |skill: &str| {
        let source = start_tag(skill).and_then(|tag| attr_value(&tag, b"source"));
        let gems: Vec<_> = elements(skill, "Gem")
            .filter_map(start_tag)
            .map(|tag| {
                attr_value(&tag, b"skillId")
                    .filter(|id| !id.is_empty())
                    .or_else(|| attr_value(&tag, b"gemId"))
                    .or_else(|| attr_value(&tag, b"nameSpec"))
            })
            .collect();
        (source, gems)
    };
    let originals: Vec<_> = elements(old, "Skill").collect();
    let old_ids: Vec<_> = originals.iter().map(|skill| identity(skill)).collect();
    let edited_ids: Vec<_> = elements(edited, "Skill").map(identity).collect();
    let hidden_index = usize::from(hidden - 1);
    let visible = |mask: [bool; 3]| source_sets.map(|n| mask[usize::from(n - 1)]);
    let mut retained = vec![None; edited_ids.len()];
    let unchanged_order = old_ids == edited_ids && originals.len() == projected.len();
    for (index, original) in originals.iter().enumerate() {
        let tag = start_tag(original).ok_or("Cannot read a source skill group")?;
        let mask = skill_weapon_mask(&tag);
        if !mask[hidden_index] {
            continue;
        }
        // A no-op export can contain several instances of the same gem.
        // When the whole ordered identity list matches, positions are exact.
        if unchanged_order {
            retained[index] = Some((tag, mask, projected[index].weapon_set));
            continue;
        }
        // The writer puts the active gem first. Its identity survives support edits.
        let matches_primary =
            |old: &(Option<String>, Vec<Option<String>>),
             new: &(Option<String>, Vec<Option<String>>)| {
                old.0 == new.0
                    && new
                        .1
                        .first()
                        .is_some_and(|gem| gem.is_some() && old.1.contains(gem))
            };
        let mut matches = edited_ids
            .iter()
            .enumerate()
            .filter(|(_, key)| matches_primary(&old_ids[index], key));
        if mask == [true; 3] {
            // Copies can be removed or reordered without changing a shared
            // binding. Keep the hidden bit when every possible source agrees.
            for (target, key) in matches {
                if old_ids
                    .iter()
                    .enumerate()
                    .filter(|(_, old)| matches_primary(old, key))
                    .all(|(i, _)| {
                        start_tag(originals[i]).is_some_and(|t| skill_weapon_mask(&t) == mask)
                    })
                {
                    retained[target] = Some((tag.clone(), mask, None));
                }
            }
            continue;
        }
        let target = matches.next().map(|(target, _)| target);
        if let Some(target) = target
            && matches.next().is_none()
            && old_ids
                .iter()
                .filter(|key| matches_primary(key, &edited_ids[target]))
                .count()
                == 1
            && originals.len() == projected.len()
        {
            retained[target] = Some((tag, mask, projected[index].weapon_set));
        } else {
            return Err(format!(
                "Cannot safely match a skill bound to hidden weapon group {hidden}"
            ));
        }
    }

    let mut out = edited.to_owned();
    for (index, original) in retained.into_iter().enumerate() {
        let range = nth_element(&out, "Skill", index + 1).unwrap();
        let mut skill = out[range.clone()].to_owned();
        let tag = start_tag(&skill).ok_or("Cannot read an edited skill group")?;
        let mut mask = skill_weapon_mask(&tag);
        mask[hidden_index] = false;
        if let Some((original, original_mask, projected_set)) = original {
            let projected_mask = [1, 2].map(|n| projected_set.is_none_or(|set| set == n));
            if visible(original_mask) == [false, false] {
                if source_sets.map(|n| {
                    attr_value(&tag, format!("set{n}").as_bytes()).as_deref() == Some("true")
                }) != projected_mask
                    || attr_value(&tag, b"enabled").as_deref() != Some("false")
                {
                    return Err(format!(
                        "Cannot rebind a skill belonging to hidden weapon group {hidden}"
                    ));
                }
                let enabled = attr_value(&original, b"enabled").unwrap_or_else(|| "true".into());
                let slot = attr_value(&original, b"slot");
                set_export_attr(&mut skill, "enabled", &enabled);
                if let Some(slot) = slot {
                    set_export_attr(&mut skill, "slot", &escape_xml_attr(&slot));
                }
                mask = original_mask;
            } else {
                // Keep both visible slots as edited. On import a shared
                // skill may have been scoped to the held set when the main
                // skill selected another. Restoring all three bits would
                // broaden that skill after export changes the held set.
                mask[hidden_index] = true;
            }
        }
        for (index, allowed) in mask.into_iter().enumerate() {
            set_export_attr(
                &mut skill,
                &format!("set{}", index + 1),
                if allowed { "true" } else { "false" },
            );
        }
        out.replace_range(range, &skill);
    }
    Ok(out)
}

// Keep extension attributes/children for inputs this editor does not model.
// Known scalar inputs omitted by an edit are intentionally removed.
fn preserve_config_metadata(old: &str, edited: &str) -> String {
    let mut out = edited.to_string();
    let mut n = 1;
    while let Some(range) = nth_element(old, "Input", n) {
        let element = &old[range];
        let attributes = attrs(&element[..element.find('>').unwrap_or(element.len())]);
        let name = attributes.iter().find(|(key, _)| key == "name");
        let mut replacement = None;
        let mut index = 1;
        while let Some(range) = nth_element(&out, "Input", index) {
            let candidate = &out[range.clone()];
            let candidate_attrs =
                attrs(&candidate[..candidate.find('>').unwrap_or(candidate.len())]);
            if name.is_some() && candidate_attrs.iter().find(|(key, _)| key == "name") == name {
                replacement = Some(range);
                break;
            }
            index += 1;
        }
        if let Some(range) = replacement {
            let candidate = &out[range.clone()];
            let candidate_attrs =
                attrs(&candidate[..candidate.find('>').unwrap_or(candidate.len())]);
            let scalar = |values: &[(String, String)]| {
                values
                    .iter()
                    .find(|(key, _)| matches!(key.as_str(), "boolean" | "number" | "string"))
                    .cloned()
            };
            if let (Some((old_type, old_value)), Some((new_type, new_value))) =
                (scalar(&attributes), scalar(&candidate_attrs))
                && old_type == new_type
                && (old_value == new_value
                    || old_type == "number"
                        && old_value
                            .parse::<f64>()
                            .ok()
                            .zip(new_value.parse::<f64>().ok())
                            .is_some_and(|(a, b)| a == b))
            {
                // Keep the original spelling and opaque payload of unchanged inputs.
                out.replace_range(range, element);
                n += 1;
                continue;
            }
            // A changed scalar type must not leave two competing values.
            let mut old = element.to_string();
            for (key, value) in &attributes {
                if matches!(key.as_str(), "boolean" | "number" | "string") {
                    old = old.replace(&format!(" {key}=\"{value}\""), "");
                }
            }
            let merged = merge_attrs(&old, &out[range.clone()], "Input");
            out.replace_range(range, &merged);
        } else if !attributes
            .iter()
            .any(|(key, _)| matches!(key.as_str(), "boolean" | "number" | "string"))
        {
            append_child(&mut out, "ConfigSet", element);
        }
        n += 1;
    }
    // Unknown direct children are not editable inputs or modifier blocks.
    let mut reader = quick_xml::Reader::from_str(old);
    let mut depth = 0;
    let mut start = None;
    loop {
        let before = reader.buffer_position() as usize;
        match reader.read_event() {
            Ok(quick_xml::events::Event::Start(e)) => {
                if depth == 1 && !matches!(e.name().as_ref(), "Input" | "CustomModifierBlock") {
                    start = Some(before);
                }
                depth += 1;
            }
            Ok(quick_xml::events::Event::Empty(e))
                if depth == 1 && !matches!(e.name().as_ref(), "Input" | "CustomModifierBlock") =>
            {
                append_child(
                    &mut out,
                    "ConfigSet",
                    &old[before..reader.buffer_position() as usize],
                );
            }
            Ok(quick_xml::events::Event::End(_)) => {
                depth -= 1;
                if depth == 1
                    && let Some(begin) = start.take()
                {
                    append_child(
                        &mut out,
                        "ConfigSet",
                        &old[begin..reader.buffer_position() as usize],
                    );
                }
            }
            Ok(quick_xml::events::Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    out
}

fn append_child(out: &mut String, tag: &str, child: &str) {
    if let Some(at) = out.rfind(&format!("</{tag}>")) {
        out.insert_str(at, child);
    } else if out.ends_with("/>") {
        out.truncate(out.len() - 2);
        out.push_str(&format!(">{child}</{tag}>"));
    }
}

fn replace_global(out: &mut String, edited: &str, tag: &str) {
    let replacement = nth_element(edited, tag, 1).map(|range| &edited[range]);
    if let Some(old) = nth_element(out, tag, 1) {
        out.replace_range(old, replacement.unwrap_or(""));
    } else if let Some(replacement) = replacement
        && let Some(end) = out.rfind("</PathOfBuilding")
    {
        out.insert_str(end, &format!("{replacement}\n"));
    }
}

/// Locates the byte range of the `n`-th (1-based) `<tag …>…</tag>` or self-closing `<tag …/>`.
///
/// These tags (Spec / SkillSet / ItemSet) never self-nest, so there's no need for
/// balanced-depth counting; but `</SkillSet>` and `</Skill>` share a prefix, so the
/// closing tag must match the full name.
fn nth_element(xml: &str, tag: &str, n: usize) -> Option<std::ops::Range<usize>> {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let mut seen = 0;
    let mut from = 0;
    while let Some(rel) = xml[from..].find(&open) {
        let start = from + rel;
        let after = &xml[start + open.len()..];
        // `<Spec` should not match `<SpecFoo`.
        if !after.starts_with([' ', '\t', '\r', '\n', '>', '/']) {
            from = start + open.len();
            continue;
        }
        seen += 1;
        let tag_end = start + xml[start..].find('>')?;
        let self_closing = xml[start..=tag_end].ends_with("/>");
        let end = if self_closing {
            tag_end + 1
        } else {
            start + xml[start..].find(&close)? + close.len()
        };
        if seen == n {
            return Some(start..end);
        }
        from = end;
    }
    None
}

/// Find an ID-selected set without assuming that IDs equal document order.
pub(crate) fn element_by_id(xml: &str, tag: &str, id: usize) -> Option<std::ops::Range<usize>> {
    let mut n = 1;
    while let Some(range) = nth_element(xml, tag, n) {
        let element = &xml[range.clone()];
        let value = attrs(&element[..element.find('>')?])
            .into_iter()
            .find(|(key, _)| key == "id")
            .and_then(|(_, value)| value.parse::<usize>().ok())
            .unwrap_or(n);
        if value == id {
            return Some(range);
        }
        n += 1;
    }
    None
}

/// The build header is the active main group for external consumers. Remember
/// it on the outgoing set and restore the incoming set's own selection.
pub(crate) fn select_skill_main(xml: &str, id: usize) -> String {
    let mut out = xml.to_string();
    let active = active_selection(xml).skill.unwrap_or(1);
    if let Some(range) = element_by_id(&out, "SkillSet", active) {
        let main =
            crate::loadout::read_tag_attr(&out[range.clone()], "<SkillSet", "mainSocketGroup")
                .or_else(|| crate::loadout::read_tag_attr(xml, "<Build", "mainSocketGroup"))
                .unwrap_or(0);
        let saved =
            crate::loadout::set_tag_attr(&out[range.clone()], "<SkillSet", "mainSocketGroup", main);
        out.replace_range(range, &saved);
    }
    if let Some(range) = element_by_id(&out, "SkillSet", id) {
        let main =
            crate::loadout::read_tag_attr(&out[range], "<SkillSet", "mainSocketGroup").unwrap_or(1);
        out = crate::loadout::set_tag_attr(&out, "<Build", "mainSocketGroup", main);
    }
    out
}

// Preserve extension attributes on retained skill groups and gems. Match by
// stable effect/source identity so deleting a group cannot inherit its label.
fn preserve_skill_metadata(old: &str, edited: &str) -> String {
    fn identity(element: &str, tag: &str) -> Vec<String> {
        let open = &element[..element.find('>').unwrap_or(element.len())];
        let attributes = attrs(open);
        if tag == "Gem" {
            return attributes
                .iter()
                .find(|(key, value)| key == "skillId" && !value.is_empty())
                .or_else(|| attributes.iter().find(|(key, _)| key == "nameSpec"))
                .map(|(key, value)| vec![format!("{key}={value}")])
                .unwrap_or_default();
        }
        let mut key: Vec<_> = attributes
            .into_iter()
            .filter(|(key, _)| matches!(key.as_str(), "source" | "slot"))
            .map(|(key, value)| format!("{key}={value}"))
            .collect();
        let mut n = 1;
        while let Some(range) = nth_element(element, "Gem", n) {
            key.extend(identity(&element[range], "Gem"));
            n += 1;
        }
        key.sort();
        key
    }
    fn merge_children(old: &str, edited: &str, tag: &str, known: &[&str]) -> String {
        let mut originals = Vec::new();
        while let Some(range) = nth_element(old, tag, originals.len() + 1) {
            originals.push(&old[range]);
        }
        let mut edited_count = 0;
        while nth_element(edited, tag, edited_count + 1).is_some() {
            edited_count += 1;
        }
        let mut used = vec![false; originals.len()];
        let mut out = edited.to_string();
        let mut n = 1;
        while let Some(range) = nth_element(&out, tag, n) {
            let current = &out[range.clone()];
            let key = identity(current, tag);
            let matches: Vec<_> = originals
                .iter()
                .enumerate()
                .filter(|(i, element)| !used[*i] && identity(element, tag) == key)
                .map(|(i, _)| i)
                .collect();
            let matched = if originals.len() == edited_count && matches.contains(&(n - 1)) {
                Some(n - 1)
            } else if matches.len() == 1 {
                Some(matches[0])
            } else {
                None
            };
            if let Some(index) = matched {
                used[index] = true;
                let original = originals[index];
                let mut source = original.to_string();
                for (key, value) in attrs(&original[..original.find('>').unwrap_or(original.len())])
                {
                    if known.contains(&key.as_str()) {
                        source = source.replacen(&format!(" {key}=\"{value}\""), "", 1);
                    }
                }
                let current = if tag == "Skill" {
                    merge_children(
                        original,
                        current,
                        "Gem",
                        &[
                            "skillId",
                            "gemId",
                            "nameSpec",
                            "level",
                            // Import folds this into the exported gem level.
                            "corruptLevel",
                            "quality",
                            "enabled",
                            "count",
                            "enableGlobal1",
                            "enableGlobal2",
                            "statSetIndex",
                            "skillMinion",
                            "skillMinionSkill",
                            "corrupted",
                        ],
                    )
                } else {
                    current.to_string()
                };
                out.replace_range(range, &merge_attrs(&source, &current, tag));
            }
            n += 1;
        }
        out
    }
    merge_children(
        old,
        edited,
        "Skill",
        &[
            "enabled",
            "set1",
            "set2",
            "source",
            "slot",
            "mainActiveSkill",
            "includeInFullDPS",
            "groupCount",
        ],
    )
}

/// Keep the target set's identity and metadata while replacing its editable content.
/// Generated sets always have id=1; importing that id would break active selections.
fn merge_attrs(old_el: &str, new_el: &str, tag: &str) -> String {
    let Some(old_end) = old_el.find('>') else {
        return new_el.to_string();
    };
    let Some(new_end) = new_el.find('>') else {
        return new_el.to_string();
    };
    let old_open = &old_el[..old_end];
    let new_open = &new_el[..new_end];

    let old_attrs = attrs(old_open);
    let new_attrs = attrs(new_open);
    let mut merged = format!("<{tag}");
    for (name, value) in &new_attrs {
        let value = if matches!(name.as_str(), "id" | "title") {
            old_attrs
                .iter()
                .find(|(key, _)| key == name)
                .map_or(value, |(_, value)| value)
        } else {
            value
        };
        merged.push_str(&format!(" {name}=\"{value}\""));
    }
    for (name, value) in &old_attrs {
        if (tag == "ItemSet" && matches!(name.as_str(), "weaponSet" | "pobrWeaponSets"))
            || (tag == "Skill" && name == "set3")
            || (tag == "Spec"
                && matches!(
                    name.as_str(),
                    "classId" | "ascendClassId" | "ascendancyInternalId"
                )
                && new_attrs.iter().any(|(key, _)| key == "classInternalId"))
        {
            continue;
        }
        if !new_attrs.iter().any(|(key, _)| key == name) {
            merged.push_str(&format!(" {name}=\"{value}\""));
        }
    }
    if new_open.trim_end().ends_with('/') {
        merged.push('/');
    }
    format!("{merged}{}", &new_el[new_end..])
}

/// Splits a start tag's attribute list (`name="value"`; values contain no `"` — PoB
/// already escapes them on write).
fn attrs(open_tag: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = open_tag;
    while let Some(eq) = rest.find("=\"") {
        let name: String = rest[..eq]
            .chars()
            .rev()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        let vs = eq + 2;
        let Some(ve) = rest[vs..].find('"') else {
            break;
        };
        if !name.is_empty() {
            out.push((name, rest[vs..vs + ve].to_string()));
        }
        rest = &rest[vs + ve + 1..];
    }
    out
}

/// Pool ID, decoded item text, and original block including metadata.
fn pool_items(xml: &str) -> impl Iterator<Item = (usize, String, &str)> {
    let mut reader = Reader::from_str(xml);
    std::iter::from_fn(move || {
        loop {
            let start = reader.buffer_position() as usize;
            let (tag, text) = match reader.read_event().ok()? {
                Event::Start(tag) if tag.name().as_ref() == "Item" => {
                    (tag, read_raw_item_text(&mut reader).ok()??)
                }
                Event::Empty(tag) if tag.name().as_ref() == "Item" => (tag, String::new()),
                Event::Eof => return None,
                _ => continue,
            };
            if let Some(id) = attr_value(&tag, b"id")
                .and_then(|id| id.parse().ok())
                .filter(|&id| id > 0)
            {
                return Some((id, text, &xml[start..reader.buffer_position() as usize]));
            }
        }
    })
}

/// Match each edited item to one pool entry in document order. Two identical
/// jewels still need distinct IDs: readers deduplicate socketed items by ID.
fn merge_item_pool(base: &str, edited: &str) -> (String, String) {
    let mut available = BTreeMap::<String, VecDeque<usize>>::new();
    let mut max_id = 0;
    for (id, text, _) in pool_items(base) {
        max_id = max_id.max(id);
        available
            .entry(text.trim().to_owned())
            .or_default()
            .push_back(id);
    }
    let mut ids = BTreeMap::new();
    let mut blocks = String::new();
    for (id, text, block) in pool_items(edited) {
        let target = available
            .get_mut(text.trim())
            .and_then(VecDeque::pop_front)
            .unwrap_or_else(|| {
                max_id += 1;
                blocks.push_str(&set_tag_attr(block, "<Item", "id", max_id));
                blocks.push('\n');
                max_id
            });
        ids.insert(id.to_string(), target);
    }

    // Only rewrite references on actual slots and sockets. Item text and
    // notes may themselves contain strings such as itemId="1".
    let mut out = String::with_capacity(edited.len());
    let mut from = 0;
    let mut reader = Reader::from_str(edited);
    loop {
        let before = reader.buffer_position() as usize;
        match reader.read_event() {
            Ok(Event::Start(tag) | Event::Empty(tag))
                if matches!(tag.name().as_ref(), "Slot" | "Socket") =>
            {
                if let Some(id) = attr_value(&tag, b"itemId").and_then(|id| ids.get(&id)) {
                    out.push_str(&edited[from..before]);
                    from = reader.buffer_position() as usize;
                    let mut reference = edited[before..from].to_owned();
                    set_export_attr(&mut reference, "itemId", &id.to_string());
                    out.push_str(&reference);
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    out.push_str(&edited[from..]);
    (out, blocks)
}

/// The set categories that can form a loadout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetKind {
    Tree,
    Skill,
    Item,
    Config,
}

impl SetKind {
    fn tag(self) -> &'static str {
        match self {
            SetKind::Tree => "Spec",
            SetKind::Skill => "SkillSet",
            SetKind::Item => "ItemSet",
            SetKind::Config => "ConfigSet",
        }
    }
}

/// Manage one named category without changing the other active sets. IDs are
/// stable even when the imported document has gaps or a different order.
pub fn manage_named_set(
    xml: &str,
    kind: SetKind,
    op: &str,
    id: usize,
    title: &str,
) -> Result<String, String> {
    if !matches!(kind, SetKind::Config | SetKind::Skill) {
        return Err("unsupported named set kind".into());
    }
    let tag = kind.tag();
    let mut out = xml.to_string();
    let (container, active_attr) = match kind {
        SetKind::Config => ("Config", "activeConfigSet"),
        _ => ("Skills", "activeSkillSet"),
    };
    // A flat legacy category becomes the first editable named set.
    if nth_element(&out, tag, 1).is_none() {
        let original = nth_element(&out, container, 1).map(|range| out[range].to_string());
        let inner = original
            .as_deref()
            .map(|element| {
                let start = element.find('>').map_or(element.len(), |at| at + 1);
                let end = element.rfind(&format!("</{container}>")).unwrap_or(start);
                &element[start..end]
            })
            .unwrap_or_default();
        let wrapped = format!(
            "<{container} {active_attr}=\"1\"><{tag} id=\"1\" title=\"Default\">{inner}</{tag}></{container}>"
        );
        let wrapped = original.map_or(wrapped.clone(), |old| {
            merge_attrs(&old, &wrapped, container)
        });
        replace_global(&mut out, &wrapped, container);
    }
    if kind == SetKind::Skill {
        out = select_skill_main(&out, active_selection(&out).skill.unwrap_or(1));
    }
    let mut ranges = Vec::new();
    while let Some(range) = nth_element(&out, tag, ranges.len() + 1) {
        ranges.push(range);
    }
    let ids: Vec<usize> = ranges
        .iter()
        .enumerate()
        .map(|(i, range)| {
            attrs(&out[range.start..range.start + out[range.clone()].find('>').unwrap_or(0)])
                .iter()
                .find(|(name, _)| name == "id")
                .and_then(|(_, value)| value.parse().ok())
                .unwrap_or(i + 1)
        })
        .collect();
    let index = ids
        .iter()
        .position(|value| *value == id)
        .ok_or("set does not exist")?;
    let range = ranges[index].clone();
    let selected = match op {
        "create" | "duplicate" => {
            let next = ids
                .iter()
                .max()
                .unwrap_or(&0)
                .checked_add(1)
                .ok_or("set id overflow")?;
            let content = if op == "create" {
                if kind == SetKind::Skill {
                    format!("<{tag} mainSocketGroup=\"0\"/>")
                } else {
                    format!("<{tag}/>")
                }
            } else {
                out[range].to_string()
            };
            let content = set_title(&content, tag, title);
            let content = crate::loadout::set_tag_attr(&content, &format!("<{tag}"), "id", next);
            out.insert_str(ranges.last().unwrap().end, &content);
            next
        }
        "rename" => {
            out.replace_range(range.clone(), &set_title(&out[range], tag, title));
            id
        }
        "remove" => {
            if ranges.len() <= 1 {
                return Err("cannot remove the last set".into());
            }
            out.replace_range(range, "");
            let selection = active_selection(&out);
            let active = if kind == SetKind::Config {
                selection.config
            } else {
                selection.skill
            }
            .unwrap_or(1);
            if active == id {
                ids[usize::from(index == 0)]
            } else {
                active
            }
        }
        _ => return Err(format!("unknown op: {op}")),
    };
    Ok(crate::loadout::select_sets(
        &out,
        &crate::loadout::SetSelection {
            config: (kind == SetKind::Config).then_some(selected),
            skill: (kind == SetKind::Skill).then_some(selected),
            ..Default::default()
        },
    ))
}

/// Duplicates the `index`-th set and appends it to the end of its category, setting the
/// new set's `title` to `title`.
///
/// Used for "create a new stage based on the current group" — duplicating rather than
/// creating an empty set, because PoB2's `CustomLoadout` is also duplicate-based
/// (`Build.lua:790 CopyTree` / `CopyItemSet`), and an empty tree/item set built from
/// scratch isn't useful to the user. Returns `None` if the source set doesn't exist.
pub fn duplicate_set(xml: &str, kind: SetKind, index: usize, title: &str) -> Option<String> {
    let tag = kind.tag();
    let src = nth_element(xml, tag, index)?;
    let copy = set_title(&xml[src], tag, title);
    // Append after the last element of the same category, keeping document order = selection order.
    let mut last = None;
    let mut n = 1;
    while let Some(r) = nth_element(xml, tag, n) {
        last = Some(r);
        n += 1;
    }
    let at = last?.end;
    let mut out = xml.to_string();
    out.insert_str(at, &format!("\n{copy}"));
    Some(normalize_ids(&out, kind))
}

/// Changes the `index`-th set's `title` (inserts it if the attribute is missing).
/// Returns `None` if that set doesn't exist.
pub fn rename_set(xml: &str, kind: SetKind, index: usize, title: &str) -> Option<String> {
    let tag = kind.tag();
    let r = nth_element(xml, tag, index)?;
    let renamed = set_title(&xml[r.clone()], tag, title);
    let mut out = xml.to_string();
    out.replace_range(r, &renamed);
    Some(out)
}

/// Removes the `index`-th set. Deleting the last remaining set isn't allowed (PoB2 also
/// always keeps at least one), returns `None` in that case.
pub fn remove_set(xml: &str, kind: SetKind, index: usize) -> Option<String> {
    let tag = kind.tag();
    nth_element(xml, tag, 2)?; // Not allowed to remove when only one set is left
    let r = nth_element(xml, tag, index)?;
    let mut out = xml.to_string();
    out.replace_range(r, "");
    Some(normalize_ids(&out, kind))
}

/// Renumbers the `id` attribute of this category's elements to match document order (1..n).
///
/// **Required**: `<SkillSet>` / `<ItemSet>` selection is matched by the `id`
/// **attribute** (`xml_build::parse_socket_groups`), while the loadout list numbers by
/// **document order**. Duplicating without renumbering the id would produce two
/// `id="1"`s, so switching to the second group by `id="2"` would find no such set and
/// skills/items would go blank; deleting would leave a gap, misaligning the two
/// numbering schemes for every set after it. Renumbering keeps the two schemes
/// permanently equal.
///
/// `<Spec>` has no id attribute (it's already selected by document order), so it's returned unchanged.
fn normalize_ids(xml: &str, kind: SetKind) -> String {
    if kind == SetKind::Tree {
        return xml.to_string();
    }
    let tag = kind.tag();
    let mut out = xml.to_string();
    let mut n = 1;
    while let Some(r) = nth_element(&out, tag, n) {
        let el = &out[r.clone()];
        let end = el.find('>').unwrap_or(el.len());
        let open = &el[..end];
        let new_open = match open.find("id=\"") {
            Some(at) => {
                let vs = at + "id=\"".len();
                match open[vs..].find('"') {
                    Some(ve) => format!("{}{n}{}", &open[..vs], &open[vs + ve..]),
                    None => open.to_string(),
                }
            }
            None => format!("<{tag} id=\"{n}\"{}", &open[1 + tag.len()..]),
        };
        let replaced = format!("{new_open}{}", &el[end..]);
        out.replace_range(r, &replaced);
        n += 1;
    }
    out
}

/// Escapes an XML attribute value (`&`, `<`, `>`, `"`).
pub fn escape_xml_attr(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Sets `title` on an element's start tag (replaces it if already present).
fn set_title(element: &str, tag: &str, title: &str) -> String {
    let end = element.find('>').unwrap_or(element.len());
    let open = &element[..end];
    let escaped = escape_xml_attr(title);
    let new_open = match open.find("title=\"") {
        Some(at) => {
            let vs = at + "title=\"".len();
            match open[vs..].find('"') {
                Some(ve) => format!("{}{escaped}{}", &open[..vs], &open[vs + ve..]),
                None => open.to_string(),
            }
        }
        None => format!("<{tag} title=\"{escaped}\"{}", &open[1 + tag.len()..]),
    };
    format!("{new_open}{}", &element[end..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_weapon_set_and_shared_flags_allow_normal_skill_replacement() {
        let base = r#"<PathOfBuilding2><Build className="Moonkeeper" />
<Tree><Spec nodes=""><WeaponSet3 nodes=""/></Spec></Tree>
<Skills activeSkillSet="1"><SkillSet id="1">
<Skill set1="true" set2="true" set3="true"><Gem skillId="SparkPlayer"/></Skill>
<Skill set1="true" set2="false" set3="true"><Gem skillId="IceShotPlayer"/></Skill>
</SkillSet></Skills><Items><ItemSet id="1">
<Slot name="Weapon 1 Set 3" itemId="0"/></ItemSet></Items></PathOfBuilding2>"#;
        let edited = r#"<PathOfBuilding2><Build className="Moonkeeper"/>
<Tree><Spec nodes=""/></Tree><Skills><SkillSet id="1">
<Skill set1="true" set2="true"><Gem skillId="FireballPlayer"/></Skill>
</SkillSet></Skills><Items><ItemSet id="1"/></Items></PathOfBuilding2>"#;
        let exported = merge_preserving_hidden_weapons(base, edited, [1, 2]).unwrap();
        assert!(exported.contains("FireballPlayer"));
        assert!(!exported.contains("SparkPlayer"));
    }

    #[test]
    fn a_hidden_weapon_allows_repeated_shared_skills_and_ordinary_edits() {
        let group = r#"<Skill><Gem skillId="SparkPlayer"/></Skill>"#;
        let base = format!(
            r#"<PathOfBuilding2><Build className="Moonkeeper"/>
<Skills activeSkillSet="1"><SkillSet id="1">{group}{group}</SkillSet></Skills>
<Items><Item id="3">Rarity: NORMAL
Wooden Club</Item><ItemSet id="1" weaponSet="1">
<Slot name="Weapon 1" itemId="1"/><Slot name="Weapon 1 Swap" itemId="2"/>
<Slot name="Weapon 1 Set 3" itemId="3"/></ItemSet></Items></PathOfBuilding2>"#
        );
        for skills in [
            group.repeat(2),
            group.to_owned(),
            group.repeat(3),
            group.replace("SparkPlayer", "FireballPlayer"),
            String::new(),
        ] {
            let edited = format!(
                r#"<PathOfBuilding2><Build className="Moonkeeper"/>
<Skills activeSkillSet="1"><SkillSet id="1">{skills}</SkillSet></Skills>
<Items><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items></PathOfBuilding2>"#
            );
            let exported = merge_preserving_hidden_weapons(&base, &edited, [1, 2]).unwrap();
            assert!(exported.contains(r#"<Slot name="Weapon 1 Set 3" itemId="3"/>"#));
            assert_eq!(
                elements(&exported, "Skill").count(),
                skills.matches("<Skill>").count()
            );
            if skills.contains("SparkPlayer") {
                assert!(
                    elements(&exported, "Skill")
                        .all(|s| skill_weapon_mask(&start_tag(s).unwrap()) == [true; 3])
                );
            } else {
                assert!(!exported.contains("SparkPlayer"));
            }
        }
    }

    #[test]
    fn export_keeps_the_hidden_weapon_group_and_rejects_an_ambiguous_skill_edit() {
        for (visible, hidden, hidden_slot, source_sets) in [
            (2u8, 3u8, "Weapon 1 Set 3", [1, 2]),
            (3, 2, "Weapon 1 Swap", [1, 3]),
        ] {
            let visible_slot = if visible == 2 {
                "Weapon 1 Swap"
            } else {
                "Weapon 1 Set 3"
            };
            let mask = |set| {
                (1..=3)
                    .map(|n| format!(r#"set{n}="{}""#, n == set))
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            let visible_mask = mask(visible);
            let hidden_mask = mask(hidden);
            let base = format!(
                r#"<PathOfBuilding2><Build className="Moonkeeper" mainSocketGroup="1"/>
    <Tree activeSpec="1"><Spec nodes="10,20,30,40">
    <WeaponSet1 nodes="10"/><WeaponSet{visible} nodes="20,40"/><WeaponSet{hidden} nodes="30,40"/>
    </Spec></Tree><Skills activeSkillSet="1"><SkillSet id="1">
    <Skill {visible_mask}><Gem skillId="FireballPlayer"/></Skill>
    <Skill {hidden_mask} slot="{hidden_slot}" source="Item:3:Club"><Gem skillId="IceShotPlayer"/></Skill>
<Skill set1="true" set2="true" set3="true"><Gem skillId="SparkPlayer"/></Skill>
    </SkillSet></Skills><Items activeItemSet="1">
    <Item id="1">Rarity: NORMAL
    Wooden Club</Item><Item id="2">Rarity: NORMAL
    Crude Bow</Item><Item id="3">Rarity: NORMAL
    Changeling Talisman</Item><ItemSet id="1" weaponSet="1">
    <Slot name="Weapon 1" itemId="1"/><Slot name="{visible_slot}" itemId="2"/>
    <Slot name="{hidden_slot}" itemId="3"/>
    </ItemSet></Items></PathOfBuilding2>"#
            );
            let edited = format!(
                r#"<PathOfBuilding2><Build className="Moonkeeper" mainSocketGroup="1"/>
    <Tree activeSpec="1"><Spec nodes="10,20,40"><WeaponSet1 nodes="10"/><WeaponSet{visible} nodes="20,40"/></Spec></Tree>
    <Skills activeSkillSet="1"><SkillSet id="1">
    <Skill {visible_mask}><Gem skillId="FireballPlayer"/></Skill>
    <Skill set1="true" set{visible}="true" enabled="false" slot="{visible_slot}" source="Item:3:Club"><Gem skillId="IceShotPlayer"/></Skill>
<Skill set1="true" set{visible}="true"><Gem skillId="SparkPlayer"/><Gem skillId="SupportFastForwardPlayer"/></Skill>
    </SkillSet></Skills><Items activeItemSet="1"><Item id="1">Rarity: NORMAL
    Crude Bow</Item><ItemSet id="1" weaponSet="{visible}"><Slot name="{visible_slot}" itemId="1"/></ItemSet>
    </Items></PathOfBuilding2>"#
            );
            let exported = merge_preserving_hidden_weapons(&base, &edited, source_sets).unwrap();
            assert!(exported.contains(&format!(r#"<Slot name="{hidden_slot}" itemId="3"/>"#)));
            assert!(exported.contains(&format!(r#"<Slot name="{visible_slot}" itemId="2"/>"#)));
            assert_eq!(elements(&exported, "Item").count(), 3);
            assert!(exported.contains(&format!(r#"<WeaponSet{hidden} nodes="30,40"/>"#)));
            let view = crate::parse_raw_items_view(&exported).unwrap();
            assert_eq!(view.source_weapon_sets, source_sets);
            assert_eq!(view.weapon_set_nodes, [vec![10], vec![20, 40]]);
            let hidden_skill = start_tag(elements(&exported, "Skill").nth(1).unwrap()).unwrap();
            let shared = start_tag(elements(&exported, "Skill").nth(2).unwrap()).unwrap();
            assert_eq!(skill_weapon_mask(&shared), [true; 3]);
            let scoped = edited.replace(
                &format!(r#"set1="true" set{visible}="true"><Gem skillId="SparkPlayer""#),
                &format!(r#"set1="true" set{visible}="false"><Gem skillId="SparkPlayer""#),
            );
            let scoped = merge_preserving_hidden_weapons(&base, &scoped, source_sets).unwrap();
            let (_, restored) = projected_weapon_groups(&scoped).unwrap();
            assert_eq!(restored[2].weapon_set, Some(1));
            let shared = start_tag(elements(&scoped, "Skill").nth(2).unwrap()).unwrap();
            assert!(skill_weapon_mask(&shared)[usize::from(hidden - 1)]);
            assert!(exported.contains("SupportFastForwardPlayer"));
            assert_eq!(
                skill_weapon_mask(&hidden_skill),
                [1, 2, 3].map(|n| n == hidden)
            );
            assert_eq!(
                attr_value(&hidden_skill, b"enabled").as_deref(),
                Some("true")
            );
            assert!(
                merge_preserving_hidden_weapons(
                    &base,
                    &edited.replace("IceShotPlayer", "BoneshatterPlayer"),
                    source_sets,
                )
                .unwrap_err()
                .contains("Cannot safely match a skill")
            );
        }
    }

    #[test]
    fn editing_active_config_keeps_other_config_sets() {
        let base = r#"<PathOfBuilding2><Config activeConfigSet="2"><ConfigSet id="1" title="Other"><Input name="enemyIsBoss" string="Uber"/></ConfigSet><ConfigSet id="2" title="Current"><Input name="enemyIsBoss" string="Pinnacle"/></ConfigSet></Config></PathOfBuilding2>"#;
        let edited = r#"<PathOfBuilding2><Config activeConfigSet="1"><ConfigSet id="1" title="Default"><Input name="enemyIsBoss" string="None"/><CustomModifierBlock enabled="true">+100 to maximum Life</CustomModifierBlock></ConfigSet></Config></PathOfBuilding2>"#;
        let out = merge_active_sets(base, edited);
        assert!(out.contains(r#"<Config activeConfigSet="2">"#));
        assert!(out.contains(r#"<ConfigSet id="1" title="Other"><Input name="enemyIsBoss" string="Uber"/></ConfigSet>"#));
        assert!(out.contains(r#"<ConfigSet id="2" title="Current"><Input name="enemyIsBoss" string="None"/><CustomModifierBlock enabled="true">+100 to maximum Life</CustomModifierBlock></ConfigSet>"#));
    }

    #[test]
    fn legacy_flat_config_edit_replaces_only_selected_set() {
        let base = r#"<PathOfBuilding2><Config activeConfigSet="2"><ConfigSet id="1" title="Other"><Input name="enemyIsBoss" string="Uber"/></ConfigSet><ConfigSet id="2" title="Current"><Input name="enemyIsBoss" string="Pinnacle"/></ConfigSet></Config></PathOfBuilding2>"#;
        let edited = r#"<PathOfBuilding2><Config><Input name="enemyIsBoss" string="None"/></Config></PathOfBuilding2>"#;
        let out = merge_active_sets(base, edited);
        assert!(out.contains(r#"<ConfigSet id="1" title="Other"><Input name="enemyIsBoss" string="Uber"/></ConfigSet>"#));
        assert!(out.contains(r#"<ConfigSet id="2" title="Current"><Input name="enemyIsBoss" string="None"/></ConfigSet>"#));
    }

    #[test]
    fn global_fields_can_be_added_and_cleared() {
        let base = r#"<PathOfBuilding2><Build level="1"/><Tree activeSpec="1"><Spec nodes="1"/></Tree><TreeView zoom="2"/></PathOfBuilding2>"#;
        let edited = r#"<PathOfBuilding2><Build level="90"/><Config><Input name="conditionFullLife" boolean="true"/></Config><Notes>New &amp; escaped</Notes></PathOfBuilding2>"#;
        let out = merge_active_sets(base, edited);
        assert!(out.contains(r#"<Build level="90"/>"#));
        assert!(out.contains(r#"<Input name="conditionFullLife" boolean="true"/>"#));
        assert!(out.contains("<Notes>New &amp; escaped</Notes>"));
        assert!(out.contains(r#"<TreeView zoom="2"/>"#));

        let cleared = merge_active_sets(
            &out,
            r#"<PathOfBuilding2><Build level="91"/></PathOfBuilding2>"#,
        );
        assert!(!cleared.contains("<Notes>"));
        assert!(!cleared.contains("<Config>"));
        assert!(cleared.contains(r#"<Spec nodes="1"/>"#));
    }

    /// Exporting after editing one of two sets: the other set, title included, must be kept unchanged.
    #[test]
    fn keeps_the_other_sets_and_their_titles() {
        // Arrange
        let base = r#"<PathOfBuilding2>
<Tree activeSpec="1"><Spec title="早期 {a}" nodes="1,2"/><Spec title="后期 {b}" nodes="3,4"/></Tree>
<Skills activeSkillSet="1"><SkillSet id="1" title="早期 {a}"><Skill enabled="true"/></SkillSet><SkillSet id="2" title="后期 {b}"><Skill enabled="false"/></SkillSet></Skills>
<Items activeItemSet="1"><Item id="1">OLD</Item><ItemSet id="1" title="早期 {a}"><Slot name="Belt" itemId="1"/></ItemSet><ItemSet id="2" title="后期 {b}"><Slot name="Belt" itemId="1"/></ItemSet></Items>
</PathOfBuilding2>"#;
        let edited = r#"<PathOfBuilding2>
<Tree activeSpec="1"><Spec nodes="9,9,9"/></Tree>
<Skills activeSkillSet="1"><SkillSet id="1"><Skill enabled="true" slot="X"/></SkillSet></Skills>
<Items activeItemSet="1"><Item id="1">NEW</Item><ItemSet id="1"><Slot name="Belt" itemId="1"/></ItemSet></Items>
</PathOfBuilding2>"#;

        // Act
        let out = merge_active_sets(base, edited);

        // Assert: the other set and all titles are kept
        assert!(
            out.contains(r#"title="后期 {b}""#),
            "the other set's title was lost: {out}"
        );
        assert_eq!(
            out.matches("<Spec").count(),
            2,
            "there should still be two Spec sets"
        );
        assert_eq!(out.matches("<SkillSet").count(), 2);
        assert_eq!(out.matches("<ItemSet").count(), 2);
        // The edited set has been updated
        assert!(
            out.contains(r#"nodes="9,9,9""#),
            "the first set's tree wasn't updated"
        );
        assert!(
            out.contains(r#"title="早期 {a}""#),
            "the edited set's title should also be preserved"
        );
        // The new item is appended, the old item is kept
        assert!(out.contains("NEW") && out.contains("OLD"));
    }

    #[test]
    fn renumbers_appended_items_so_ids_do_not_collide() {
        let base = r#"<Items activeItemSet="1"><Item id="1">A</Item><Item id="2">B</Item><ItemSet id="1"><Slot name="Belt" itemId="2"/></ItemSet></Items>"#;
        let edited = r#"<Items activeItemSet="1"><Item id="1">C</Item><ItemSet id="1"><Slot name="Belt" itemId="1"/></ItemSet></Items>"#;

        let out = merge_active_sets(base, edited);

        // Base document's max id=2 → the edited item becomes 3, and the slot reference follows.
        assert!(out.contains(r#"<Item id="3">C</Item>"#), "{out}");
        assert!(out.contains(r#"itemId="3""#), "{out}");
        assert!(
            out.contains(r#"<Item id="1">A</Item>"#),
            "the old pool is preserved"
        );
    }

    #[test]
    fn repeated_merges_reuse_matching_items_without_combining_identical_jewels() {
        let base = r#"<Tree><Spec/></Tree><Items activeItemSet="1">
<Item id="9">Ring &#38; Band<ModRange id="1" range="0.5"/></Item><Item id="4">Emerald</Item>
<ItemSet id="1"/><ItemSet id="8"><Slot name="Ring 2" itemId="9"/></ItemSet></Items>"#;
        let edited = r#"<Tree><Spec><Sockets><Socket nodeId="23" itemId="2"/></Sockets></Spec></Tree>
<Items><Item id="1">
Ring &amp; Band
    </Item><Item id="2">Emerald</Item><Item id="3">Emerald</Item>
<ItemSet id="1"><Slot name="Ring 1" itemId="1"/><Slot name="Socket 1" itemId="3"/></ItemSet></Items>"#;
        let out = merge_active_sets(base, edited);
        assert_eq!(elements(&out, "Item").count(), 3);
        assert!(
            out.contains(r#"<Item id="9">Ring &#38; Band<ModRange id="1" range="0.5"/></Item>"#)
        );
        assert!(out.contains(r#"<Slot name="Ring 1" itemId="9"/>"#));
        assert!(out.contains(r#"<ItemSet id="8"><Slot name="Ring 2" itemId="9"/></ItemSet>"#));
        assert!(out.contains(r#"<Socket nodeId="23" itemId="4"/>"#));
        assert!(out.contains(r#"<Slot name="Socket 1" itemId="10"/>"#));
        assert_eq!(merge_active_sets(&out, edited), out);
    }

    #[test]
    fn switching_active_then_editing_writes_back_to_that_set() {
        // When active points to the second set, the edited result must land on the second set, not the first.
        let base =
            r#"<Tree activeSpec="2"><Spec title="A" nodes="1"/><Spec title="B" nodes="2"/></Tree>"#;
        let edited = r#"<Tree activeSpec="1"><Spec nodes="7,7"/></Tree>"#;

        let out = merge_active_sets(base, edited);

        assert!(
            out.contains(r#"<Spec title="A" nodes="1"/>"#),
            "the first set should not be touched: {out}"
        );
        assert!(
            out.contains(r#"nodes="7,7""#) && out.contains(r#"title="B""#),
            "{out}"
        );
    }

    #[test]
    fn nth_element_does_not_confuse_skillset_with_skill() {
        // `</SkillSet>` and `</Skill>` share the same prefix — the closing tag must match the full name.
        let xml = r#"<SkillSet id="1"><Skill a="1"></Skill><Skill b="2"></Skill></SkillSet>"#;
        let r = nth_element(xml, "SkillSet", 1).expect("found");
        assert_eq!(&xml[r], xml, "should span the whole SkillSet");
    }

    #[test]
    fn self_closing_elements_are_bounded_correctly() {
        let xml = r#"<Tree><Spec title="A" nodes="1"/><Spec title="B" nodes="2"/></Tree>"#;
        let r = nth_element(xml, "Spec", 2).expect("found");
        assert_eq!(&xml[r], r#"<Spec title="B" nodes="2"/>"#);
    }

    const TWO_SPECS: &str =
        r#"<Tree activeSpec="1"><Spec title="A" nodes="1"/><Spec title="B" nodes="2"/></Tree>"#;

    #[test]
    fn duplicating_a_set_appends_a_copy_with_the_new_title() {
        // Act
        let out = duplicate_set(TWO_SPECS, SetKind::Tree, 1, "C {c}").expect("dup");

        // Assert: three sets now, the copy shares the source content, has the new title, and sits at the end (document order = selection order).
        assert_eq!(out.matches("<Spec").count(), 3, "{out}");
        assert!(out.contains(r#"title="C {c}" nodes="1""#), "{out}");
        assert!(
            out.rfind("C {c}") > out.rfind(r#"title="B""#),
            "the copy should be at the end"
        );
    }

    /// Regression pin: SkillSet/ItemSet selection matches by the `id` **attribute**;
    /// duplicating without renumbering the id would make looking up the second group by
    /// `id="2"` find no such set → skills/items go entirely blank (observed in practice
    /// as DPS dropping to zero).
    #[test]
    fn duplicating_renumbers_ids_so_the_copy_is_selectable() {
        let xml =
            r#"<Skills activeSkillSet="1"><SkillSet id="1" title="A"><Skill/></SkillSet></Skills>"#;

        let out = duplicate_set(xml, SetKind::Skill, 1, "B").expect("dup");

        assert!(out.contains(r#"<SkillSet id="1" title="A""#), "{out}");
        assert!(
            out.contains(r#"<SkillSet id="2" title="B""#),
            "the copy must get a new id: {out}"
        );
    }

    #[test]
    fn removing_closes_the_id_gap() {
        // After removing a set in the middle, the id of every following set must shift down, or document order and id would stay permanently misaligned.
        let xml = r#"<Items><ItemSet id="1" title="A"/><ItemSet id="2" title="B"/><ItemSet id="3" title="C"/></Items>"#;

        let out = remove_set(xml, SetKind::Item, 2).expect("remove");

        assert!(out.contains(r#"<ItemSet id="1" title="A"/>"#), "{out}");
        assert!(
            out.contains(r#"<ItemSet id="2" title="C"/>"#),
            "C should shift into id=2: {out}"
        );
        assert!(!out.contains(r#"id="3""#));
    }

    #[test]
    fn tree_specs_keep_no_id_attribute() {
        // `<Spec>` is already selected by document order and shouldn't get an id stuffed in.
        let out = duplicate_set(TWO_SPECS, SetKind::Tree, 1, "C").expect("dup");
        assert!(!out.contains("<Spec id="), "{out}");
    }

    #[test]
    fn renaming_sets_the_title_and_escapes_it() {
        let out = rename_set(TWO_SPECS, SetKind::Tree, 2, r#"Q&A "x""#).expect("rename");
        assert!(out.contains(r#"title="Q&amp;A &quot;x&quot;""#), "{out}");
        assert!(out.contains(r#"title="A""#), "the other set is untouched");
    }

    #[test]
    fn renaming_inserts_title_when_absent() {
        let xml = r#"<Tree><Spec nodes="1"/></Tree>"#;
        let out = rename_set(xml, SetKind::Tree, 1, "New").expect("rename");
        assert!(out.contains(r#"<Spec title="New" nodes="1"/>"#), "{out}");
    }

    #[test]
    fn removing_a_set_keeps_the_others() {
        let out = remove_set(TWO_SPECS, SetKind::Tree, 1).expect("remove");
        assert_eq!(out.matches("<Spec").count(), 1);
        assert!(out.contains(r#"title="B""#));
    }

    #[test]
    fn refuses_to_remove_the_last_set() {
        // PoB2 also always keeps at least one set — removing them all would leave the build with no carrier for tree/skills/items.
        let one = r#"<Tree><Spec title="A" nodes="1"/></Tree>"#;
        assert!(remove_set(one, SetKind::Tree, 1).is_none());
    }

    #[test]
    fn empty_slot_sentinel_is_not_renumbered() {
        // itemId="0" = an empty slot; adding an offset would turn it into a reference to a nonexistent item.
        let (out, _) = merge_item_pool(
            r#"<Item id="5">Belt</Item>"#,
            r#"<Slot name="Belt" itemId="0"/>"#,
        );
        assert_eq!(out, r#"<Slot name="Belt" itemId="0"/>"#);
    }

    #[test]
    fn merges_active_item_set_by_id_when_reordered_or_gapped() {
        let base = r#"<PathOfBuilding2><Items activeItemSet="2"><Item id="1">OLD</Item><ItemSet id="2" title="First In Doc"><Slot name="Belt" itemId="1"/></ItemSet><ItemSet id="5" title="Gapped"><Slot name="Belt" itemId="1"/></ItemSet></Items></PathOfBuilding2>"#;
        let edited = r#"<PathOfBuilding2><Items activeItemSet="1"><Item id="1">NEW</Item><ItemSet id="1"><Slot name="Belt" itemId="1"/></ItemSet></Items></PathOfBuilding2>"#;

        let out = merge_active_sets(base, edited);
        assert!(
            out.contains(
                r#"<ItemSet id="2" title="First In Doc"><Slot name="Belt" itemId="2"/></ItemSet>"#
            ),
            "active ItemSet id=2 at position 1 must be replaced: {out}"
        );
        assert!(
            out.contains(
                r#"<ItemSet id="5" title="Gapped"><Slot name="Belt" itemId="1"/></ItemSet>"#
            ),
            "inactive ItemSet id=5 must be untouched: {out}"
        );

        let base_gapped = base.replace(r#"activeItemSet="2""#, r#"activeItemSet="5""#);
        let out_gapped = merge_active_sets(&base_gapped, edited);
        assert!(
            out_gapped.contains(
                r#"<ItemSet id="2" title="First In Doc"><Slot name="Belt" itemId="1"/></ItemSet>"#
            ),
            "inactive ItemSet id=2 must be untouched: {out_gapped}"
        );
        assert!(
            out_gapped.contains(
                r#"<ItemSet id="5" title="Gapped"><Slot name="Belt" itemId="2"/></ItemSet>"#
            ),
            "active ItemSet id=5 must be replaced: {out_gapped}"
        );
    }

    #[test]
    fn escapes_greater_than_in_title_and_roundtrips_through_merge() {
        let renamed = rename_set(TWO_SPECS, SetKind::Tree, 1, r#"A > B & "C""#).expect("rename");
        assert!(
            renamed.contains(r#"title="A &gt; B &amp; &quot;C&quot;""#),
            "{renamed}"
        );

        let edited = r#"<Tree activeSpec="1"><Spec nodes="9,10"/></Tree>"#;
        let merged = merge_active_sets(&renamed, edited);
        assert!(
            merged.contains(r#"<Spec nodes="9,10" title="A &gt; B &amp; &quot;C&quot;"/>"#),
            "escaped title with > must roundtrip cleanly through merge_active_sets: {merged}"
        );
        assert!(
            merged.contains(r#"<Spec title="B" nodes="2"/>"#),
            "{merged}"
        );
    }
}
