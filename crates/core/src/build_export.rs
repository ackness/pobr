//! PoB2 XML writer and bounded URL-safe zlib transport.
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::Write as _;

use flate2::{Compression, write::ZlibEncoder};
use serde_json::Value;

use crate::build_code::{
    MAX_DECODED_BYTES, MAX_ENCODED_BYTES,
    config::{
        CHARGES, CONDS, ENEMY_KEYS, ENEMY_PENETRATION, EXPOSURES, GAIN_ELEMENTS, LIFE, MANA,
        NEGATED_RECENT_CONDS, RISING_TEMPEST, VARS,
    },
    import_build_xml,
};
use crate::{
    BuildDocument, BuildMeta, BuildSpec, ClipboardDecoder, ConditionKey as C, GamePack, LocalePack,
    ScenarioVar as V,
};

fn text(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn esc(s: &str) -> String {
    text(s)
        .replace('"', "&quot;")
        .replace('\r', "&#13;")
        .replace('\n', "&#10;")
        .replace('\t', "&#9;")
}

fn csv(ids: impl Iterator<Item = u32>) -> String {
    ids.map(|id| id.to_string()).collect::<Vec<_>>().join(",")
}

fn write_skills(xml: &mut String, m: &BuildMeta, pack: &GamePack, build: &BuildSpec) {
    xml.push_str(r#"<Skills activeSkillSet="1"><SkillSet id="1""#);
    if m.main_socket_group == 0 && !m.skill_groups.is_empty() {
        xml.push_str(r#" pobrNoMain="true""#);
    }
    if let Some(sets) = build.reservation_sets
        && sets.saved != m.active_weapon_set
    {
        write!(xml, r#" pobrSavedWeaponSet="{}""#, sets.saved).unwrap();
    }
    if build.reservation_groups.is_none() && !m.skill_groups.is_empty() {
        xml.push_str(r#" pobrReservationGroups="unknown""#);
    }
    xml.push('>');
    for group in &m.skill_groups {
        let [a, b, c] = group.sets.unwrap_or([true; 3]);
        write!(
            xml,
            r#"<Skill enabled="{}" set1="{a}" set2="{b}" set3="{c}" mainActiveSkill="{}" label="{}" includeInFullDPS="{}""#,
            group.enabled, group.main_active_skill, esc(&group.label), group.include_in_full_dps
        ).unwrap();
        for (key, value) in [("slot", &group.slot), ("source", &group.source)] {
            if let Some(v) = value {
                write!(xml, r#" {key}="{}""#, esc(v)).unwrap();
            }
        }
        xml.push('>');
        for g in &group.gems {
            write!(
                xml,
                r#"<Gem skillId="{}" nameSpec="{}" level="{}" quality="{}" enabled="{}" statSetIndex="{}""#,
                esc(&g.skill_id), esc(&g.name_spec), g.level, g.quality, g.enabled, u16::from(g.stat_set_index)+1
            ).unwrap();
            if let Some(count) = g.count {
                write!(xml, r#" count="{count}""#).unwrap();
            }
            if g.corrupted {
                xml.push_str(r#" corrupted="true""#);
            }
            if let Some(id) = &g.gem_id {
                write!(xml, r#" gemId="{}""#, esc(id)).unwrap();
            }
            if let Some(name) = g.export_minion(pack) {
                write!(
                    xml,
                    r#" skillMinion="{}" skillMinionSkill="{}""#,
                    esc(name),
                    g.skill_minion_skill.unwrap_or(1)
                )
                .unwrap();
            }
            xml.push_str("/>");
        }
        xml.push_str("</Skill>");
    }
    xml.push_str("</SkillSet></Skills>");
}

fn write_config(xml: &mut String, b: &BuildSpec, has_companion: bool) {
    let s = &b.scenario;
    xml.push_str(r#"<Config activeConfigSet="1"><ConfigSet id="1">"#);
    if let Some(value) = s.vars.get(&V::RandomGainElement)
        && let Some((name, _)) = GAIN_ELEMENTS.iter().find(|(_, v)| v == value)
    {
        write!(xml, r#"<Input name="physMode" string="{name}"/>"#).unwrap();
    }
    let boss = if s.conditions.contains(&C::EnemyUnique) {
        "Pinnacle"
    } else {
        "None"
    };
    write!(xml, r#"<Input name="enemyIsBoss" string="{boss}"/>"#).unwrap();
    if has_companion && !s.conditions.contains(&C::CompanionInPresence) {
        xml.push_str(r#"<Input name="companionInPresence" boolean="false"/>"#);
    }
    for &(key, pos, neg) in NEGATED_RECENT_CONDS {
        if s.conditions.contains(&neg) && !s.conditions.contains(&pos) {
            write!(xml, r#"<Input name="{key}" boolean="false"/>"#).unwrap();
        }
    }
    let mut flag = |name: &str, on: bool| {
        if on {
            write!(xml, r#"<Input name="{name}" boolean="true"/>"#).unwrap()
        }
    };
    let cur_pct = |var: V| {
        s.vars
            .get(&var)
            .copied()
            .filter(|v| v.is_finite())
            .map(|v| (100. - v).clamp(0., 100.))
    };
    // PoB's percentage field cannot encode absolute observations or overflow.
    let cur_mana = s
        .vars
        .get(&V::MissingManaPct)
        .filter(|&&pct| (0. ..=100.).contains(&pct) && !s.vars.contains_key(&V::CurrentMana))
        .map(|&pct| 100. - pct);
    let cur_life = cur_pct(V::MissingLifePct);
    flag(
        "conditionEnemyRareOrUnique",
        s.conditions.contains(&C::EnemyRare),
    );
    for &(k, c) in CONDS {
        let allow = match c {
            C::OnFullLife => cur_life.is_none_or(|v| v == 100.),
            C::OnLowLife => cur_life.is_none_or(|v| v <= 35.),
            C::OnLowMana => cur_mana.is_none_or(|v| v <= 35.),
            C::HighMana => {
                cur_mana.is_none_or(|v| v >= 65.) && !s.conditions.contains(&C::OnLowMana)
            }
            _ => true,
        };
        flag(k, allow && s.conditions.contains(&c));
    }
    flag(
        "conditionEnemyCriticalWeakness",
        s.vars.contains_key(&V::CriticalWeaknessStacks),
    );
    for (i, key) in EXPOSURES.into_iter().enumerate() {
        flag(key, s.enemy_exposures[i + 1] < 0.);
    }
    for (i, (key, _)) in CHARGES.into_iter().enumerate() {
        flag(
            key,
            b.use_max_charges[i] || s.vars.contains_key(&V::CHARGES[i]),
        );
    }
    flag("conditionFullMana", cur_mana == Some(100.));
    if let Some(&n) = s.vars.get(&V::ElementalSkillsUsedLastEightSeconds) {
        let count = n.floor().clamp(0., 3.) as usize;
        if count == 0 {
            write!(
                xml,
                r#"<Input name="{}" boolean="false"/>"#,
                RISING_TEMPEST[0]
            )
            .unwrap();
        } else {
            for key in &RISING_TEMPEST[..count] {
                flag(key, true);
            }
        }
    }
    let mut num =
        |name: &str, v: f64| write!(xml, r#"<Input name="{name}" number="{v}"/>"#).unwrap();
    num("resistancePenalty", s.base_resistance_penalty);
    if let Some(v) = cur_mana {
        num(MANA, v);
    }
    if let Some(v) = cur_life {
        num(LIFE, v);
    }
    for (i, (_, key)) in CHARGES.into_iter().enumerate() {
        if !b.use_max_charges[i]
            && let Some(n) = s.vars.get(&V::CHARGES[i])
        {
            num(key, *n);
        }
    }
    for &(k, v) in VARS
        .iter()
        .chain(&ENEMY_PENETRATION)
        .chain(&[("enemyCriticalWeaknessStacks", V::CriticalWeaknessStacks)])
    {
        if let Some(&n) = s.vars.get(&v) {
            num(k, n)
        }
    }
    for (i, key) in ENEMY_KEYS.split('|').enumerate() {
        let value = match i {
            0 => s.enemy_armour,
            1..=4 => Some(s.enemy_resists[i]),
            5..=9 => s.enemy_hit_damage.map(|d| d[i - 5]),
            10 => s.enemy_level.map(f64::from),
            11 => s.enemy_evasion,
            _ => s.enemy_distance,
        };
        if let Some(n) = value {
            num(key, n)
        }
    }
    for &(id, key) in crate::build_code::quests::FIXED {
        if !b.allocated_passives.contains(&id) {
            write!(xml, r#"<Input name="{}" boolean="false"/>"#, esc(key)).unwrap();
        }
    }
    xml.push_str("</ConfigSet></Config>");
}

fn write_tree_items(
    xml: &mut String,
    b: &BuildSpec,
    m: &BuildMeta,
    asc: &str,
    pack: &GamePack,
) -> Result<(), String> {
    let class = crate::build_document::CLASSES
        .iter()
        .position(|&s| s == b.class_name)
        .ok_or("unknown character class")?;
    let version = pack
        .meta
        .game_patch
        .split('.')
        .take(2)
        .collect::<Vec<_>>()
        .join("_");
    let mut seen = std::collections::BTreeSet::new();
    let nodes = csv(b
        .allocated_passives
        .iter()
        .chain(m.weapon_set_nodes.iter().flatten())
        .copied()
        .filter(|id| seen.insert(*id)));
    write!(
        xml,
        r#"<Tree activeSpec="1"><Spec treeVersion="{}" classInternalId="{class}" ascendancyInternalId="{}" nodes="{nodes}">"#,
        esc(&version), esc(asc)
    ).unwrap();
    for (i, nodes) in m
        .weapon_set_nodes
        .iter()
        .enumerate()
        .filter(|(_, n)| !n.is_empty())
    {
        write!(
            xml,
            r#"<WeaponSet{} nodes="{}"/>"#,
            i + 1,
            csv(nodes.iter().copied())
        )
        .unwrap();
    }
    xml.push_str("<Overrides><AttributeOverride");
    for attr in ["str", "dex", "int"] {
        let ids = b
            .passive_attribute_choices
            .iter()
            .filter_map(|(id, v)| (v == attr).then_some(*id));
        write!(xml, r#" {attr}Nodes="{}""#, csv(ids)).unwrap();
    }
    xml.push('>');
    for (id, attr) in &b.passive_attribute_choices {
        let name = match attr.as_str() {
            "str" | "dex" | "int" => continue,
            "defences" => "Defences",
            "damage" => "Damage",
            "cost_efficiency" => "Cost Efficiency",
            _ => return Err(format!("invalid attribute choice {attr}")),
        };
        write!(xml, r#"<other id="{id}" dn="{name}"/>"#).unwrap();
    }
    xml.push_str("</AttributeOverride>");
    for (id, e) in &b.passive_variant_overrides {
        write!(xml, r#"<VariantOverride nodeId="{id}" effectId="{e}"/>"#).unwrap();
    }
    xml.push_str("</Overrides><Sockets>");
    // Reserve original IDs first. Packets and import diagnostics reference these IDs.
    let mut used = std::collections::BTreeSet::new();
    let mut ids: Vec<_> = m
        .items
        .iter()
        .map(|(slot, _)| {
            m.slot_item_ids
                .get(slot)?
                .parse::<u32>()
                .ok()
                .filter(|&n| n > 0 && used.insert(n))
        })
        .collect();
    let mut fresh = (1..).filter(|n| !used.contains(n));
    let mut slots = String::new();
    for ((slot, _), id) in m.items.iter().zip(&mut ids) {
        let id = id.get_or_insert_with(|| fresh.next().unwrap());
        if let Some(node) = slot.strip_prefix("Jewel ") {
            let node = node.parse::<u32>().map_err(|_| "invalid jewel socket")?;
            write!(xml, r#"<Socket nodeId="{node}" itemId="{id}"/>"#).unwrap();
        } else {
            write!(
                slots,
                r#"<Slot name="{}" itemId="{id}" active="true"/>"#,
                esc(slot)
            )
            .unwrap();
        }
    }
    for (slot, rune) in &b.rune_slots {
        write!(
            slots,
            r#"<RuneSlot slotName="{}" runeName="{}"/>"#,
            esc(slot),
            esc(rune)
        )
        .unwrap();
    }
    xml.push_str(r#"</Sockets></Spec></Tree><Items activeItemSet="1">"#);
    for ((_, raw), id) in m.items.iter().zip(ids) {
        writeln!(xml, "<Item id=\"{}\">\n{}\n</Item>", id.unwrap(), text(raw)).unwrap();
    }
    write!(
        xml,
        r#"<ItemSet id="1" weaponSet="{}">{slots}</ItemSet></Items>"#,
        m.active_weapon_set
    )
    .unwrap();
    Ok(())
}

// PoB2 has no fields for native base pools, arbitrary stat packets or some encounter inputs.
// Save only differences from normal XML decoding. Never override character, tree, skill IDs or diagnostics.
const NATIVE_FIELDS: &[&str] = &[
    "base_life",
    "base_mana",
    "base_pool_level",
    "socketed_supports",
    "base_es",
    "base_armour",
    "base_evasion",
    "base_block_chance",
    "skip_base_implicits",
    "weapons",
    "weapon_quality",
    "flask_quality",
    "flask_unique",
    "dual_wield_mode",
    "equipped_bases",
    "item_armour_overrides",
    "packets",
    "socketed_jewels",
    "socketed_jewel_anoints",
    "scenario",
    "linked_support_levels",
    "squire_weapons",
    "has_squire",
    "meta_links",
    "standalone_banners",
    "triggers",
    "active_buffs",
    "active_buff_qualities",
    "corrupted_buffs",
    "active_buff_supports",
    "life_reserved_groups",
    "reservation_groups",
    "reservation_sets",
    "radius_jewel_grants",
    "unique_radius_jewel_sockets",
    "use_max_charges",
];

pub(crate) fn restore_inputs(build: &mut BuildSpec, text: &str) -> Result<(), String> {
    let mut delta: BTreeMap<String, Value> =
        serde_json::from_str(text).map_err(|e| e.to_string())?;
    if let Some(extra) = delta.remove("import_unsupported") {
        let entries: Vec<crate::UnsupportedEntry> =
            serde_json::from_value(extra).map_err(|e| e.to_string())?;
        build.import_unsupported.extend(entries);
    }
    let mut obj = serde_json::to_value(&*build).map_err(|e| e.to_string())?;
    for (k, v) in delta {
        NATIVE_FIELDS
            .contains(&k.as_str())
            .ok_or("invalid PoBR input")?;
        obj[k] = v;
    }
    *build = serde_json::from_value(obj).map_err(|e| e.to_string())?;
    Ok(())
}

pub fn export_build_code(
    mut doc: BuildDocument,
    pack: &GamePack,
    en: Option<&LocalePack>,
    decoder: &ClipboardDecoder,
) -> Result<String, String> {
    // Normalize multi-active group links before diffing so transient hints never leak into <PoBR>.
    doc.build.normalize_group_links(pack);
    for group in doc.build.reservation_groups.iter_mut().flatten() {
        group.normalize_reservation();
    }
    // Old builds stored a provisional count even when PoB2 requested the maximum.
    for (var, automatic) in V::CHARGES.into_iter().zip(doc.build.use_max_charges) {
        if automatic {
            doc.build.scenario.vars.remove(&var);
        }
    }
    let (b, m) = (&doc.build, &mut doc.meta);
    (1..=100)
        .contains(&b.level)
        .ok_or("invalid character level")?;
    m.prepare(b, pack)?;
    // The XML reader assigns IDs by position, including disabled groups.
    // Keep any native overrides aligned with those same IDs.
    if let Some(groups) = &mut doc.build.reservation_groups {
        for group in groups {
            if let Some(i) = m.skill_groups.iter().position(|g| g.id == group.id) {
                group.id = format!("grp_{}", i + 1);
            }
        }
    }
    let b = &doc.build;
    let mut xml = format!(
        r#"<PathOfBuilding2><Build targetVersion="0_1" level="{}" className="{}" ascendClassName="{}""#,
        b.level,
        esc(&b.class_name),
        esc(&m.ascendancy_name)
    );
    if !m.skill_groups.is_empty() && m.main_socket_group != 0 {
        write!(xml, r#" mainSocketGroup="{}""#, m.main_socket_group).unwrap();
    }
    xml.push_str("/>");
    write_tree_items(&mut xml, b, m, m.ascendancy_id(pack, en)?, pack)?;
    write_skills(&mut xml, m, pack, b);
    let has_companion = m.has_active_companion_skill(pack, m.effective_weapon_set());
    write_config(&mut xml, b, has_companion);
    write!(xml, "<Notes>{}</Notes>", text(&m.notes)).unwrap();
    (xml.len() <= MAX_DECODED_BYTES).ok_or("build XML too large")?;
    let normal = import_build_xml(
        &format!("{xml}</PathOfBuilding2>"),
        Some(pack),
        Some(decoder),
    )?;
    let before = serde_json::to_value(b).map_err(|e| e.to_string())?;
    let after = serde_json::to_value(&normal.build).map_err(|e| e.to_string())?;
    let mut delta: BTreeMap<_, Value> = NATIVE_FIELDS
        .iter()
        .copied()
        .filter_map(|k| {
            let (b_val, a_val) = (&before[k], &after[k]);
            if b_val == a_val {
                return None;
            }
            // Synthesized display groups cannot establish missing set provenance.
            if k == "reservation_sets" {
                return b.reservation_groups.is_some().then(|| (k, b_val.clone()));
            }
            if k == "reservation_groups" {
                return (!b_val.is_null()).then(|| (k, b_val.clone()));
            }
            if k == "unique_radius_jewel_sockets" && b_val.is_null() {
                return Some((k, serde_json::json!([])));
            }
            if k == "standalone_banners" && b_val.is_null() {
                return Some((k, serde_json::json!({})));
            }
            if k != "linked_support_levels"
                && (b_val.as_array().is_some_and(Vec::is_empty)
                    || b_val.is_null() && matches!(a_val, Value::Array(_) | Value::Object(_)))
            {
                return None;
            }
            Some((k, b_val.clone()))
        })
        .collect();
    let missing: Vec<_> = b
        .import_unsupported
        .iter()
        .filter(|v| !normal.build.import_unsupported.contains(v))
        .collect();
    if !missing.is_empty() {
        delta.insert("import_unsupported", serde_json::json!(missing));
    }
    if !delta.is_empty() {
        write!(
            xml,
            "<PoBR>{}</PoBR>",
            text(&serde_json::to_string(&delta).map_err(|e| e.to_string())?)
        )
        .unwrap();
    }
    xml.push_str("</PathOfBuilding2>");
    encode_pob_xml(&xml)
}

/// Encodes raw XML bytes without interpreting them. Use export_build_code for a validated build.
pub fn encode_pob_xml(xml: &str) -> Result<String, String> {
    (xml.len() <= MAX_DECODED_BYTES).ok_or("build XML too large")?;
    let mut z = ZlibEncoder::new(Vec::new(), Compression::default());
    z.write_all(xml.as_bytes()).map_err(|e| e.to_string())?;
    let bytes = z.finish().map_err(|e| e.to_string())?;
    let cap = bytes.len().div_ceil(3) * 4;
    (cap <= MAX_ENCODED_BYTES).ok_or("compressed build code too large")?;
    const ALPHA: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(cap);
    for chunk in bytes.chunks(3) {
        let n = u32::from_be_bytes([
            0,
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ]);
        for shift in [18, 12, 6, 0].into_iter().take(chunk.len() + 1) {
            out.push(ALPHA[((n >> shift) & 63) as usize] as char);
        }
    }
    Ok(out)
}
