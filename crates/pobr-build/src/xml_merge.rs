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
use crate::xml_build::{attr_value, read_raw_item_text};
use crate::xml_scan::{
    attrs, find_start_tag_from, read_attr, remove_attrs_in_open_tag, set_attr_in_element,
    start_tag_end,
};
use quick_xml::{Reader, events::Event};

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

    // Tree / skills: self-contained elements, replaced wholesale, keeping the original title/id attributes.
    if let Some(new_spec) = nth_element(&renumbered, "Spec", 1) {
        let idx = sel.tree.unwrap_or(1);
        if let Some(old) = nth_element(&out, "Spec", idx).or_else(|| nth_element(&out, "Spec", 1)) {
            let merged = merge_attrs(&out[old.clone()], &renumbered[new_spec], "Spec");
            out.replace_range(old, &merged);
        } else if let Some(tree_range) = nth_element(&out, "Tree", 1) {
            let mut tree = out[tree_range.clone()].to_string();
            append_child(&mut tree, "Tree", &renumbered[new_spec]);
            out.replace_range(tree_range, &tree);
        } else {
            replace_global(&mut out, &renumbered, "Tree");
        }
    }

    if let Some(new_set) = nth_element(&renumbered, "SkillSet", 1)
        && let Some(old) = element_by_id(&out, "SkillSet", sel.skill.unwrap_or(1))
            .or_else(|| nth_element(&out, "SkillSet", 1))
    {
        let content = preserve_skill_metadata(&out[old.clone()], &renumbered[new_set]);
        let merged = merge_attrs(&out[old.clone()], &content, "SkillSet");
        out.replace_range(old, &merged);
    }

    // Replace only the selected ItemSet, keeping its identity; materialize the
    // container and item pool when `base` had an empty `<Items/>` or no `<Items>` at all.
    let item_id = sel.item.unwrap_or(1);
    let new_item_set = nth_element(&renumbered, "ItemSet", 1);
    if let Some(old) = element_by_id(&out, "ItemSet", item_id)
        .or_else(|| nth_element(&out, "ItemSet", item_id))
        .or_else(|| nth_element(&out, "ItemSet", 1))
    {
        if let Some(new_set) = new_item_set {
            let merged = merge_attrs(&out[old.clone()], &renumbered[new_set], "ItemSet");
            out.replace_range(old, &merged);
        }
        if !blocks.is_empty()
            && let Some(first_set) = nth_element(&out, "ItemSet", 1)
        {
            let at = first_set.start;
            // Match the indentation of the line at the insertion point.
            let indent = out[..at].rfind('\n').map_or_default(|nl| at - nl - 1);
            let pad = " ".repeat(indent);
            out.insert_str(at, &format!("{blocks}{pad}"));
        }
    } else if new_item_set.is_some() || !blocks.is_empty() {
        let inserted_set = new_item_set.map(|range| {
            let raw = &renumbered[range];
            if sel.item.is_some() {
                set_tag_attr(raw, "<ItemSet", "id", item_id)
            } else {
                raw.to_string()
            }
        });
        let payload = match inserted_set.as_deref() {
            Some(set) => format!("{blocks}{set}"),
            None => blocks.clone(),
        };
        if let Some(items_range) = nth_element(&out, "Items", 1) {
            let mut container = out[items_range.clone()].to_string();
            if inserted_set.is_some() && sel.item.is_none() {
                container = set_tag_attr(&container, "<Items", "activeItemSet", item_id);
            }
            append_child(&mut container, "Items", &payload);
            out.replace_range(items_range, &container);
        } else if let Some(end) = out.rfind("</PathOfBuilding") {
            let items_open = nth_element(&renumbered, "Items", 1)
                .and_then(|r| {
                    let el = &renumbered[r];
                    let tag_end = start_tag_end(el)?;
                    let mut open = el[..tag_end].trim_end().trim_end_matches('/').to_string();
                    open.push('>');
                    Some(open)
                })
                .unwrap_or_else(|| format!("<Items activeItemSet=\"{item_id}\">"));
            out.insert_str(end, &format!("{items_open}{payload}</Items>\n"));
        }
    }

    out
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
        let start = start_tag_end(base).map_or(base.len(), |at| at + 1);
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
    let config_open = &base[..start_tag_end(base).unwrap_or(0)];
    let active_id = read_attr(config_open, "activeConfigSet").unwrap_or_else(|| "1".to_string());
    let mut selected = first_set;
    let mut ordinal = 1;
    while let Some(range) = nth_element(base, "ConfigSet", ordinal) {
        let open =
            &base[range.start..range.start + start_tag_end(&base[range.clone()]).unwrap_or(0)];
        if read_attr(open, "id").as_deref() == Some(active_id.as_str()) {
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
                let start = start_tag_end(config).map_or(config.len(), |at| at + 1);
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

// Keep extension attributes/children for inputs this editor does not model.
// Known scalar inputs omitted by an edit are intentionally removed.
fn preserve_config_metadata(old: &str, edited: &str) -> String {
    let mut out = edited.to_string();
    let mut n = 1;
    while let Some(range) = nth_element(old, "Input", n) {
        let element = &old[range];
        let attributes = attrs(&element[..start_tag_end(element).unwrap_or(element.len())]);
        let name = attributes.iter().find(|(key, _)| key == "name");
        let mut replacement = None;
        let mut index = 1;
        while let Some(range) = nth_element(&out, "Input", index) {
            let candidate = &out[range.clone()];
            let candidate_attrs =
                attrs(&candidate[..start_tag_end(candidate).unwrap_or(candidate.len())]);
            if name.is_some() && candidate_attrs.iter().find(|(key, _)| key == "name") == name {
                replacement = Some(range);
                break;
            }
            index += 1;
        }
        if let Some(range) = replacement {
            let candidate = &out[range.clone()];
            let candidate_attrs =
                attrs(&candidate[..start_tag_end(candidate).unwrap_or(candidate.len())]);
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
            let old = remove_attrs_in_open_tag(element, &["boolean", "number", "string"]);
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
    let close = format!("</{tag}>");
    let mut seen = 0;
    let mut from = 0;
    while let Some(start) = find_start_tag_from(xml, tag, from) {
        seen += 1;
        let tag_end = start + start_tag_end(&xml[start..])?;
        let self_closing = xml[start..tag_end].trim_end().ends_with('/');
        let end = if self_closing {
            tag_end + 1
        } else {
            tag_end + 1 + xml[tag_end + 1..].find(&close)? + close.len()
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
        let value = read_attr(&element[..start_tag_end(element)?], "id")
            .and_then(|value| value.parse::<usize>().ok())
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
        let open = &element[..start_tag_end(element).unwrap_or(element.len())];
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
                let source = remove_attrs_in_open_tag(original, known);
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
            "set3",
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
    let Some(old_end) = start_tag_end(old_el) else {
        return new_el.to_string();
    };
    let Some(new_end) = start_tag_end(new_el) else {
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

fn set_export_attr(xml: &mut String, name: &str, value: &str) {
    *xml = set_attr_in_element(xml, "", name, value, false);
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
                let start = start_tag_end(element).map_or(element.len(), |at| at + 1);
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
            let el = &out[range.clone()];
            read_attr(&el[..start_tag_end(el).unwrap_or(0)], "id")
                .and_then(|value| value.parse().ok())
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
        let replaced = set_attr_in_element(&out[r.clone()], tag, "id", &n.to_string(), true);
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
    let escaped = escape_xml_attr(title);
    set_attr_in_element(element, tag, "title", &escaped, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn elements<'a>(xml: &'a str, tag: &'a str) -> impl Iterator<Item = &'a str> {
        (1..).map_while(move |index| nth_element(xml, tag, index).map(|range| &xml[range]))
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

    #[test]
    fn merges_items_and_tree_when_base_lacks_item_set_or_spec() {
        let edited = r#"<PathOfBuilding2>
<Build level="70" className="Witch"/>
<Tree activeSpec="1"><Spec nodes="10,20"><Sockets><Socket nodeId="10" itemId="2"/></Sockets></Spec></Tree>
<Items activeItemSet="1"><Item id="1">Rarity: RARE
Test Ring
Sapphire Ring
Implicits: 0
+50 to maximum Life</Item><Item id="2">Rarity: MAGIC
Test Jewel
Ruby
Implicits: 0
+10 to maximum Life</Item><ItemSet id="1"><Slot name="Ring 1" itemId="1"/></ItemSet></Items>
</PathOfBuilding2>"#;

        for base in [
            r#"<PathOfBuilding2><Build level="1" className="Witch"/><Tree activeSpec="1"><Spec nodes="1"/></Tree><Items/></PathOfBuilding2>"#,
            r#"<PathOfBuilding2><Build level="1" className="Witch"/><Tree activeSpec="1"><Spec nodes="1"/></Tree></PathOfBuilding2>"#,
            r#"<PathOfBuilding2><Build level="1" className="Witch"/><Tree/></PathOfBuilding2>"#,
            r#"<PathOfBuilding2><Build level="1" className="Witch"/></PathOfBuilding2>"#,
        ] {
            let out = merge_active_sets(base, edited);
            assert!(out.contains(r#"<Slot name="Ring 1" itemId="1"/>"#), "{out}");
            assert!(out.contains(r#"<Socket nodeId="10" itemId="2"/>"#), "{out}");
            assert_eq!(elements(&out, "Item").count(), 2, "{out}");
            let imported = crate::xml_build::import_build(&out).expect("merged XML must import");
            let missing: Vec<_> = imported.report.missing_items().collect();
            assert!(
                missing.is_empty(),
                "no dangling Socket/Slot references allowed: {missing:?}\n{out}"
            );
            assert!(
                imported
                    .build
                    .items
                    .contains_key(&pobr_data::item::EquipmentSlot::Ring1)
            );
            assert_eq!(imported.build.jewels.len(), 1);
            assert_eq!(imported.build.tree.allocated_nodes.len(), 2);
        }
    }

    #[test]
    fn quote_aware_scanning_handles_gt_in_attrs_and_suffix_attr_names() {
        let base = concat!(
            r#"<PathOfBuilding2><Build level="70" className="Witch"/>"#,
            r#"<Tree activeSpec="1"><Spec subtitle="KeepSub" title="Act 1 -> 4" nodes="1,2"/></Tree>"#,
            r#"<Skills activeSkillSet="1"><SkillSet guid="99" id="1" subtitle="KeepSkillSub" title="Stage 1 -> 2"><Skill enabled="true"/></SkillSet></Skills>"#,
            r#"<Config activeConfigSet="1"><ConfigSet guid="7" id="1" title="Cfg -> 1"><Input name="conditionMoving" boolean="true"/></ConfigSet></Config>"#,
            r#"</PathOfBuilding2>"#,
        );
        let edited = concat!(
            r#"<PathOfBuilding2><Build level="80" className="Witch"/>"#,
            r#"<Tree activeSpec="1"><Spec nodes="3,4"/></Tree>"#,
            r#"<Skills activeSkillSet="1"><SkillSet id="1"><Skill enabled="true" slot="Weapon 1"/></SkillSet></Skills>"#,
            r#"<Config activeConfigSet="1"><ConfigSet id="1"><Input name="conditionMoving" boolean="false"/></ConfigSet></Config>"#,
            r#"</PathOfBuilding2>"#,
        );

        let merged = merge_active_sets(base, edited);
        assert!(merged.contains(r#"nodes="3,4""#), "{merged}");
        assert!(merged.contains(r#"subtitle="KeepSub""#), "{merged}");
        assert!(merged.contains(r#"title="Act 1 -> 4""#), "{merged}");
        assert!(merged.contains(r#"guid="99""#), "{merged}");
        assert!(merged.contains(r#"subtitle="KeepSkillSub""#), "{merged}");
        assert!(merged.contains(r#"guid="7""#), "{merged}");
        assert!(merged.contains(r#"boolean="false""#), "{merged}");
        assert_eq!(elements(&merged, "Config").count(), 1, "{merged}");

        // Rename and duplicate must not touch `subtitle` or `guid`.
        let renamed = rename_set(&merged, SetKind::Skill, 1, "Renamed").expect("rename");
        assert!(renamed.contains(r#"subtitle="KeepSkillSub""#), "{renamed}");
        assert!(renamed.contains(r#"title="Renamed""#), "{renamed}");
        assert!(renamed.contains(r#"guid="99""#), "{renamed}");

        let dup = duplicate_set(&renamed, SetKind::Skill, 1, "Copy").expect("dup");
        assert!(dup.contains(r#"<SkillSet id="1" guid="99""#), "{dup}");
        assert!(dup.contains(r#"<SkillSet id="2" guid="99""#), "{dup}");

        // Loadout helpers must also respect quoted `>` and exact attribute names.
        let loadout_xml = r#"<PathOfBuilding2><Tree note="1 -> 2" myactiveSpec="9" activeSpec="2"><Spec nodes="1"/><Spec nodes="2"/></Tree></PathOfBuilding2>"#;
        assert_eq!(active_selection(loadout_xml).tree, Some(2));
        let switched = crate::loadout::select_sets(
            loadout_xml,
            &crate::loadout::SetSelection {
                tree: Some(1),
                ..Default::default()
            },
        );
        assert!(switched.contains(r#"note="1 -> 2""#), "{switched}");
        assert!(switched.contains(r#"myactiveSpec="9""#), "{switched}");
        assert!(switched.contains(r#"activeSpec="1""#), "{switched}");
    }
}
