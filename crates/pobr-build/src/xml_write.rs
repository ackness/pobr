//! Deterministic PoB2 Build XML from an editable, single-set build.
//!
//! The element and attribute names match the read side in [`crate::xml_build`] (the `Build` header / `Tree>Spec`
//! (nodes / AttributeOverride / Sockets) / `Skills>SkillSet>Skill>Gem` /
//! `Items>Item + ItemSet>Slot` / `Config>Input` / `Notes`), guaranteeing
//! exporting and reimporting retains the same calculation inputs. Gem writes
//! both `gemId` (PoB2's import key) and
//! `skillId` (PoBR's key).

use pobr_data::build_config::CustomModifierBlock;
use std::collections::BTreeMap;
use std::fmt::Write as _;

use crate::party::{Party, party_xml};

/// A noise-reducing wrapper around `write!` / `writeln!` into a `String`.
///
/// The sink is always a `String`, and `impl fmt::Write for String`'s `Err`
/// branch is unreachable (`push_str` never fails).
macro_rules! w {
    ($w:expr, $($arg:tt)*) => { let _ = write!($w, $($arg)*); };
}
macro_rules! wln {
    ($w:expr, $($arg:tt)*) => { let _ = writeln!($w, $($arg)*); };
}

/// A gem's current values plus source display metadata for an unresolved slot.
pub struct XmlGem {
    pub enabled: bool,
    pub count: Option<f64>,
    pub enable_global_1: Option<bool>,
    pub enable_global_2: Option<bool>,
    pub gem_id: String,
    pub skill_id: String,
    pub level: u32,
    pub quality: u32,
    pub stat_set_index: Option<u32>,
    pub stat_set_indexes: BTreeMap<String, u32>,
    pub name_spec: Option<String>,
    pub corrupted: bool,
    /// The monster a minion gem summons (`skillMinion`).
    pub minion: Option<String>,
    /// Which of the minion's skills it uses (`skillMinionSkill`, 1-based).
    pub minion_skill: Option<u32>,
}

/// A socket group ready to write out (gem_id already reverse-looked-up).
pub struct XmlSkillGroup {
    pub include_in_full_dps: bool,
    pub group_count: Option<f64>,
    pub weapon_set: Option<u8>,
    pub weapon_set_mask: Option<[bool; 3]>,
    pub slot: Option<String>,
    pub enabled: bool,
    pub main_active_skill: Option<usize>,
    /// The source marker for a group granted by equipment (written back as
    /// `<Skill source>`, so round-tripping can tell it apart).
    pub source: Option<String>,
    /// `gem_id` is empty when the reverse lookup fails; that attribute is omitted.
    pub gems: Vec<XmlGem>,
}

/// A flask or charm slot in the exported ItemSet.
pub struct XmlUtility<'a> {
    pub slot: &'a str,
    pub text: &'a str,
    pub active: bool,
}

/// The three PoB2 `<Input>` attribute kinds.
pub enum XmlConfigValue<'a> {
    Bool(bool),
    /// A preformatted number so large integers and trailing `.0` survive export.
    Number(String),
    Text(&'a str),
}

/// The full contents of one editable set, before merging into any source build.
pub struct XmlInput<'a> {
    pub active_weapon_set: u8,
    pub weapon_set_nodes: &'a [Vec<u32>; 3],
    pub level: u32,
    pub class_name: &'a str,
    pub ascendancy_name: &'a str,
    /// PoB2's passive-tree version tag (e.g. `1_0`).
    pub tree_version: &'a str,
    pub allocated_nodes: &'a [u32],
    /// Attribute-choice small nodes (node skill id -> `"str"|"dex"|"int"`).
    pub attribute_choices: &'a BTreeMap<u32, String>,
    /// Alternate effect IDs keyed by passive node ID.
    pub variant_overrides: &'a BTreeMap<u32, u32>,
    /// `(PoB slot name, raw text)`, e.g. `("Ring 1", "Rarity: ...")`.
    pub items: Vec<(String, String)>,
    /// Equipped flasks/charms, including their selection.
    pub flasks: Vec<XmlUtility<'a>>,
    pub jewels: Vec<crate::build_file::DecodedSocketJewel>,
    /// Tattooed Rune slots (`<RuneSlot slotName="..." runeName="..."/>`).
    pub tattoo_runes: &'a BTreeMap<String, String>,
    /// Captured beast companion id (`<BeastCompanion id="..."/>`).
    pub beast_companion: Option<&'a str>,
    pub socket_groups: Vec<XmlSkillGroup>,
    /// 0-based (written as 1-based in the XML).
    pub main_socket_group: Option<usize>,
    pub config_inputs: BTreeMap<&'a str, XmlConfigValue<'a>>,
    /// Ordered editable custom modifier groups, including disabled and empty ones.
    pub custom_modifier_blocks: &'a [CustomModifierBlock],
    pub notes: Option<&'a str>,
    pub party: &'a Party,
}

pub(crate) fn weapon_slot_suffix(set: u8) -> &'static str {
    match set {
        2 => " Swap",
        3 => " Set 3",
        _ => "",
    }
}

/// Escapes a double-quoted XML attribute value (`&`, `<`, `>`, `"`).
/// `write_build_xml` emits only double-quoted attributes, so `'` stays unescaped
/// to keep PoB2 XML export bytes stable.
fn esc_attr(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Escapes an XML text node.
fn esc_text(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn csv(nodes: impl Iterator<Item = u32>) -> String {
    nodes.map(|n| n.to_string()).collect::<Vec<_>>().join(",")
}

/// Generates the PoB2 Build XML.
pub fn write_build_xml(input: &XmlInput<'_>) -> String {
    write_build_xml_with_spec_identity(input, None)
}

pub(crate) fn write_build_xml_with_spec_identity(
    input: &XmlInput<'_>,
    spec_identity: Option<(u32, &str)>,
) -> String {
    let mut xml = String::new();
    let w = &mut xml;

    wln!(w, r#"<?xml version="1.0" encoding="UTF-8"?>"#);
    wln!(w, "<PathOfBuilding2>");

    // The Build header (mainSocketGroup is 1-based).
    w!(
        w,
        r#"  <Build level="{}" className="{}" targetVersion="0_1""#,
        input.level,
        esc_attr(input.class_name),
    );
    if !input.ascendancy_name.is_empty() {
        w!(
            w,
            r#" ascendClassName="{}""#,
            esc_attr(input.ascendancy_name)
        );
    }
    if let Some(main) = input.main_socket_group {
        w!(w, r#" mainSocketGroup="{}""#, main.saturating_add(1));
    }
    if let Some(beast) = input.beast_companion.filter(|id| !id.trim().is_empty()) {
        wln!(w, ">");
        wln!(w, r#"    <BeastCompanion id="{}"/>"#, esc_attr(beast));
        wln!(w, "  </Build>");
    } else {
        wln!(w, "/>");
    }

    // Items: equipment, flasks/charms, and tree jewels are numbered
    // together as ids (1-based, document order).
    let mut item_blocks: Vec<&str> = Vec::new();
    let mut slot_lines: Vec<String> = Vec::new();
    for (slot, text) in &input.items {
        item_blocks.push(text);
        slot_lines.push(format!(
            r#"      <Slot name="{}" itemId="{}"/>"#,
            esc_attr(slot),
            item_blocks.len()
        ));
    }
    for utility in &input.flasks {
        item_blocks.push(utility.text);
        slot_lines.push(format!(
            r#"      <Slot name="{}" itemId="{}" active="{}"/>"#,
            esc_attr(utility.slot),
            item_blocks.len(),
            utility.active
        ));
    }
    let mut socket_lines: Vec<String> = Vec::new();
    for jewel in &input.jewels {
        item_blocks.push(&jewel.text);
        // Keep PoB's socket and item text intact. PoBR owns only this attribute.
        let mut extension = String::new();
        if !jewel.timeless_choices.is_empty() {
            let choices = serde_json::to_string(&jewel.timeless_choices)
                .expect("integer keys and string values");
            w!(extension, r#" pobrTimeless="{}""#, esc_attr(&choices));
        }
        socket_lines.push(format!(
            r#"        <Socket nodeId="{}" itemId="{}"{extension}/>"#,
            jewel.socket_node,
            item_blocks.len()
        ));
    }

    // Tree (a single Spec; AttributeOverride and Sockets are nested inside it).
    wln!(w, r#"  <Tree activeSpec="1">"#);
    w!(
        w,
        r#"    <Spec treeVersion="{}" nodes="{}""#,
        esc_attr(input.tree_version),
        csv(input.allocated_nodes.iter().copied()),
    );
    if let Some((class, ascendancy)) = spec_identity {
        w!(
            w,
            r#" classInternalId="{}" ascendancyInternalId="{}""#,
            class,
            esc_attr(ascendancy)
        );
    }
    wln!(w, ">");
    let held_weapon_set = input
        .socket_groups
        .iter()
        .find_map(|g| {
            let bound = g.weapon_set?;
            let mask = g.weapon_set_mask?;
            (bound != input.active_weapon_set
                && (1..=3).contains(&bound)
                && (1..=3).contains(&input.active_weapon_set)
                && mask[usize::from(bound - 1)]
                && mask[usize::from(input.active_weapon_set - 1)])
            .then_some(bound)
        })
        .unwrap_or(input.active_weapon_set);
    let has_third_set = input.active_weapon_set == 3
        || held_weapon_set == 3
        || !input.weapon_set_nodes[2].is_empty()
        || input.items.iter().any(|(slot, _)| slot.ends_with(" Set 3"))
        || input.socket_groups.iter().any(|g| {
            g.weapon_set == Some(3) || g.weapon_set_mask.is_some_and(|m| m != [true, true, true])
        });
    let set_count = if has_third_set { 3 } else { 2 };
    for (index, nodes) in input.weapon_set_nodes.iter().take(set_count).enumerate() {
        wln!(
            w,
            r#"      <WeaponSet{} nodes="{}"/>"#,
            index + 1,
            csv(nodes.iter().copied())
        );
    }
    if !input.attribute_choices.is_empty() || !input.variant_overrides.is_empty() {
        wln!(w, "      <Overrides>");
        if !input.attribute_choices.is_empty() {
            let pick = |want: &str| {
                csv(input
                    .attribute_choices
                    .iter()
                    .filter(|(_, c)| c.as_str() == want)
                    .map(|(&n, _)| n))
            };
            wln!(
                w,
                r#"        <AttributeOverride strNodes="{}" dexNodes="{}" intNodes="{}"/>"#,
                pick("str"),
                pick("dex"),
                pick("int"),
            );
        }
        for (node, effect) in input.variant_overrides {
            wln!(
                w,
                r#"        <VariantOverride nodeId="{}" effectId="{}"/>"#,
                node,
                effect
            );
        }
        wln!(w, "      </Overrides>");
    }
    if !socket_lines.is_empty() {
        wln!(w, "      <Sockets>");
        for line in &socket_lines {
            wln!(w, "{line}");
        }
        wln!(w, "      </Sockets>");
    }
    wln!(w, "    </Spec>");
    wln!(w, "  </Tree>");

    // Skills.
    wln!(w, r#"  <Skills activeSkillSet="1">"#);
    wln!(
        w,
        r#"    <SkillSet id="1" mainSocketGroup="{}">"#,
        input
            .main_socket_group
            .map_or_default(|main| main.saturating_add(1))
    );
    for group in &input.socket_groups {
        let allowed = |set: u8| {
            if let Some(mask) = group.weapon_set_mask {
                mask[usize::from(set - 1)]
            } else {
                group.weapon_set.is_none_or(|bound| bound == set)
            }
        };
        w!(
            w,
            r#"      <Skill enabled="{}" set1="{}" set2="{}""#,
            group.enabled,
            allowed(1),
            allowed(2)
        );
        if has_third_set {
            w!(w, r#" set3="{}""#, allowed(3));
        }
        w!(w, r#" includeInFullDPS="{}""#, group.include_in_full_dps);
        if let Some(count) = group.group_count {
            w!(w, r#" groupCount="{count}""#);
        }
        if let Some(slot) = &group.slot {
            w!(w, r#" slot="{}""#, esc_attr(slot));
        }
        if let Some(source) = &group.source {
            w!(w, r#" source="{}""#, esc_attr(source));
        }
        if let Some(main) = group.main_active_skill {
            w!(w, r#" mainActiveSkill="{main}""#);
        }
        wln!(w, ">");
        for gem in &group.gems {
            w!(w, r#"        <Gem skillId="{}""#, esc_attr(&gem.skill_id));
            if !gem.gem_id.is_empty() {
                w!(w, r#" gemId="{}""#, esc_attr(&gem.gem_id));
            }
            if gem.skill_id.is_empty()
                && let Some(name) = &gem.name_spec
            {
                w!(w, r#" nameSpec="{}""#, esc_attr(name));
            }
            if let Some(index) = gem.stat_set_index {
                w!(w, r#" statSetIndex="{index}""#);
            }
            if let Some(count) = gem.count {
                w!(w, r#" count="{count}""#);
            }
            if let Some(enabled) = gem.enable_global_1 {
                w!(w, r#" enableGlobal1="{enabled}""#);
            }
            if let Some(enabled) = gem.enable_global_2 {
                w!(w, r#" enableGlobal2="{enabled}""#);
            }
            if gem.corrupted {
                w!(w, r#" corrupted="true""#);
            }
            if let Some(minion) = &gem.minion {
                w!(w, r#" skillMinion="{}""#, esc_attr(minion));
            }
            if let Some(index) = gem.minion_skill {
                w!(w, r#" skillMinionSkill="{index}""#);
            }
            if gem.stat_set_indexes.is_empty() {
                wln!(
                    w,
                    r#" level="{}" quality="{}" enabled="{}"/>"#,
                    gem.level,
                    gem.quality,
                    gem.enabled
                );
            } else {
                wln!(
                    w,
                    r#" level="{}" quality="{}" enabled="{}">"#,
                    gem.level,
                    gem.quality,
                    gem.enabled
                );
                for (effect, index) in &gem.stat_set_indexes {
                    wln!(
                        w,
                        r#"          <StatSetIndex grantedEffect="{}" index="{index}"/>"#,
                        esc_attr(effect)
                    );
                }
                wln!(w, "        </Gem>");
            }
        }
        wln!(w, "      </Skill>");
    }
    wln!(w, "    </SkillSet>");
    wln!(w, "  </Skills>");

    // Items (text blocks plus the active ItemSet slot mapping).
    wln!(w, r#"  <Items activeItemSet="1">"#);
    for (idx, text) in item_blocks.iter().enumerate() {
        wln!(w, r#"    <Item id="{}">"#, idx + 1);
        wln!(w, "{}", esc_text(text.trim_end()));
        wln!(w, "    </Item>");
    }
    w!(
        w,
        r#"    <ItemSet id="1" useSecondWeaponSet="{}""#,
        held_weapon_set == 2
    );
    if has_third_set {
        w!(w, r#" weaponSet="{}""#, held_weapon_set);
    }
    wln!(w, ">");
    for line in &slot_lines {
        wln!(w, "{line}");
    }
    for (slot_name, rune_name) in input.tattoo_runes {
        wln!(
            w,
            r#"      <RuneSlot runeName="{}" slotName="{}"/>"#,
            esc_attr(rune_name),
            esc_attr(slot_name),
        );
    }
    wln!(w, "    </ItemSet>");
    wln!(w, "  </Items>");

    // Config.
    if !input.config_inputs.is_empty() || !input.custom_modifier_blocks.is_empty() {
        wln!(w, "  <Config activeConfigSet=\"1\">");
        wln!(w, "    <ConfigSet id=\"1\" title=\"Default\">");
        for (name, value) in &input.config_inputs {
            let attr = match value {
                XmlConfigValue::Bool(b) => format!(r#"boolean="{b}""#),
                XmlConfigValue::Number(n) => format!(r#"number="{}""#, esc_attr(n)),
                XmlConfigValue::Text(text) => format!(r#"string="{}""#, esc_attr(text)),
            };
            wln!(w, r#"      <Input name="{}" {attr}/>"#, esc_attr(name));
        }
        for block in input.custom_modifier_blocks {
            wln!(
                w,
                "      <CustomModifierBlock title=\"{}\" enabled=\"{}\">{}</CustomModifierBlock>",
                esc_attr(&block.title),
                block.enabled,
                esc_text(&block.text)
            );
        }
        wln!(w, "    </ConfigSet>");
        wln!(w, "  </Config>");
    }

    // Notes.
    if let Some(notes) = input.notes
        && !notes.is_empty()
    {
        wln!(w, "  <Notes>{}</Notes>", esc_text(notes));
    }

    wln!(w, "{}", party_xml(input.party));
    wln!(w, "</PathOfBuilding2>");
    xml
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn esc_attr_escapes_greater_than_and_roundtrips_through_merge() {
        assert_eq!(
            esc_attr(r#"A > B < C & "D""#),
            "A &gt; B &lt; C &amp; &quot;D&quot;"
        );

        let empty_sets = [Vec::new(), Vec::new(), Vec::new()];
        let empty_attrs = BTreeMap::new();
        let empty_runes = BTreeMap::new();
        let blocks = [CustomModifierBlock {
            title: "DPS > 1M".to_string(),
            enabled: true,
            text: "+50 to maximum Life".to_string(),
        }];
        let xml = write_build_xml(&XmlInput {
            active_weapon_set: 1,
            weapon_set_nodes: &empty_sets,
            level: 80,
            class_name: "Witch",
            ascendancy_name: "",
            tree_version: "1_0",
            allocated_nodes: &[],
            attribute_choices: &empty_attrs,
            variant_overrides: &BTreeMap::new(),
            items: Vec::new(),
            flasks: Vec::new(),
            jewels: Vec::new(),
            tattoo_runes: &empty_runes,
            beast_companion: None,
            socket_groups: Vec::new(),
            main_socket_group: None,
            config_inputs: BTreeMap::new(),
            custom_modifier_blocks: &blocks,
            notes: None,
            party: &Party::default(),
        });
        assert!(xml.contains(r#"title="DPS &gt; 1M""#), "{xml}");

        let base = r#"<PathOfBuilding2><Config activeConfigSet="1"><ConfigSet id="1" title="Default"/></Config></PathOfBuilding2>"#;
        let merged = crate::xml_merge::merge_active_sets(base, &xml);
        assert!(
            merged.contains(
                r#"<CustomModifierBlock title="DPS &gt; 1M" enabled="true">+50 to maximum Life</CustomModifierBlock>"#
            ),
            "{merged}"
        );
    }

    #[test]
    fn write_build_xml_saturates_usize_max_main_socket_group() {
        let empty_sets = [Vec::new(), Vec::new(), Vec::new()];
        let empty_attrs = BTreeMap::new();
        let empty_runes = BTreeMap::new();
        let xml = write_build_xml(&XmlInput {
            active_weapon_set: 1,
            weapon_set_nodes: &empty_sets,
            level: 80,
            class_name: "Witch",
            ascendancy_name: "",
            tree_version: "1_0",
            allocated_nodes: &[],
            attribute_choices: &empty_attrs,
            variant_overrides: &BTreeMap::new(),
            items: Vec::new(),
            flasks: Vec::new(),
            jewels: Vec::new(),
            tattoo_runes: &empty_runes,
            beast_companion: None,
            socket_groups: Vec::new(),
            main_socket_group: Some(usize::MAX),
            config_inputs: BTreeMap::new(),
            custom_modifier_blocks: &[],
            notes: None,
            party: &Party::default(),
        });
        let expected = format!(r#"mainSocketGroup="{}""#, usize::MAX);
        assert!(xml.contains(&expected), "{xml}");
    }
}
