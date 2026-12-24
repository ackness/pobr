//! Public WeGame share responses and GGG/WeGame trade item JSON -> the
//! editable [`DecodedBuild`] contract and canonical PoB item text.
//!
//! Wire fields follow WeGame's Profile endpoints and PoB2 `ImportTab.lua`.
//! No networking or global state lives here: callers supply the JSON payload,
//! lazy game-data accessors, and a `zh-CN` line translator.

use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;

use pobr_data::build_config::CustomModifierBlock;
use pobr_gamedata::GameData;
use pobr_item::ModLineAnnotations;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::build_data::BuildData;
use crate::build_file::{
    BuildFileError, DecodedBuild, DecodedCharacter, DecodedGem, DecodedImportWarning, DecodedItems,
    DecodedLoadout, DecodedNamedSet, DecodedSlotItem, DecodedSocketGroup, DecodedSocketJewel,
    DecodedTree, DecodedUtilitySlot, DecodedWeaponSwap, ImportWarningKind,
};
use crate::xml_build::default_quest_stat_reward_texts;

/// WeGame profiles come from the zh-CN (Tencent) client: their text is in that locale.
pub const WEGAME_LOCALE: &str = "zh-CN";

/// Whether a skill effect id belongs to a unique-item-only variant rather than
/// an ordinary skill gem.
pub fn is_unique_only_skill(skill_id: &str) -> bool {
    skill_id.starts_with("Unique")
}

#[derive(Deserialize)]
struct Share {
    format: String,
    version: u32,
    role: Role,
    equipments: Vec<Value>,
    talent_tree: TalentTree,
    jewel_data: String,
    skills: Vec<Value>,
}

#[derive(Deserialize)]
struct Role {
    level: u32,
    class_name: String,
}

#[derive(Deserialize, Default)]
struct TalentJewelData {
    #[serde(default)]
    radius: Option<u32>,
    #[serde(default, rename = "radiusMin")]
    radius_min: Option<u32>,
}

#[derive(Deserialize)]
struct TalentTree {
    hashes: Vec<u32>,
    #[serde(default)]
    skill_overrides: BTreeMap<u32, Value>,
    #[serde(default)]
    specialisations: BTreeMap<String, Vec<u32>>,
    #[serde(default)]
    jewel_data: BTreeMap<String, TalentJewelData>,
    quest_stats: Vec<String>,
}

/// PoE2 1.0 fixed campaign quest passives (`PassiveSkillGraphId` -> PoB2 config input key).
const FIXED_QUEST_PASSIVES: &[(u32, &str)] = &[
    (34570, "questAct 1ClearfellBeira"),
    (46213, "questAct 1FreythornKing In The Mists"),
    (17386, "questAct 1Ogham ManorCandlemass"),
    (
        49308,
        "questAct 2Spires of DesharSisters of Garukhan Shrine",
    ),
    (14354, "questAct 3Azak BogIgnagduk"),
    (49123, "questAct 3Jiquani's MachinariumBlackjaw"),
    (9654, "questAct 4Eye of HinekoraSilent Hall"),
    (48343, "questInterlude 2Khari CrossingMolten Shrine"),
    (55625, "questInterlude 3Kriar VillageLythara"),
];

/// PoE2 1.0 multi-choice campaign quest passives (`QuestFlagRewardPassive*`).
/// WeGame reports the chosen option in `talent_tree.skill_overrides` on current
/// shares and omits (`null`) it on older shares.
const CHOICE_QUEST_PASSIVES: &[u32] = &[7855, 22820, 30762, 52660, 61559, 61963, 64768];

fn resolve_wegame_choice_quest(
    node_id: u32,
    override_node: &Value,
    ctx: &ItemContext<'_>,
) -> Option<(&'static str, &'static str)> {
    let slug = text(override_node, "id");
    let raw_stats: Vec<String> = array(override_node, "stats")
        .iter()
        .filter_map(Value::as_str)
        .map(clean_wegame_text)
        .collect();
    let canonical_stats: Vec<String> = raw_stats.iter().map(|s| ctx.canonical(s)).collect();
    let has_any = |needles: &[&str]| {
        needles.iter().any(|needle| {
            canonical_stats.iter().chain(&raw_stats).any(|line| {
                line.to_ascii_lowercase()
                    .contains(&needle.to_ascii_lowercase())
            })
        })
    };
    match node_id {
        22820 => {
            let key = "questAct 2Valley of the TitansMedallion";
            if slug == "QuestFlagRewardPassiveMedallionHyenaActive"
                || has_any(&["charm effect duration", "持续时间", "持續時間"])
            {
                Some((key, "30% increased Charm Effect Duration\n\t+1 Charm Slot"))
            } else if has_any(&["charm charges", "充能"]) {
                Some((key, "30% increased Charm Charges Gained\n\t+1 Charm Slot"))
            } else {
                None
            }
        }
        52660 => {
            let key = "questAct 3Venom CryptsVenom Draught";
            if slug == "QuestFlagRewardPassiveSnakeLadyPotionUsed1"
                || has_any(&["stun threshold", "晕眩阈值", "暈眩門檻"])
            {
                Some((key, "25% increased Stun Threshold"))
            } else if has_any(&["ailment threshold", "异常状态阈值", "異常狀態門檻"]) {
                Some((key, "30% increased Elemental Ailment Threshold"))
            } else if has_any(&["mana regeneration", "魔力再生"]) {
                Some((key, "25% increased Mana Regeneration Rate"))
            } else {
                None
            }
        }
        61963 => {
            let key = "questAct 4Eye of HinekoraTribal Medicine";
            if slug == "QuestFlagRewardPassiveAct4KaomTotemUsed"
                || has_any(&[
                    "armour, evasion and energy shield",
                    "能量护盾提高 30%",
                    "能量護盾提高 30%",
                    "岗姆",
                    "岡姆",
                ])
            {
                Some((
                    key,
                    "30% increased Global Armour, Evasion and Energy Shield",
                ))
            } else if has_any(&[
                "armour also applies to elemental damage",
                "deflection",
                "偏转",
                "偏轉",
                "拉奇亚塔",
                "拉奇亞塔",
            ]) {
                Some((
                    key,
                    "+15% of Armour also applies to Elemental Damage\n\tGain Deflection Rating equal to 12% of Evasion Rating\n\t12% faster start of Energy Shield Recharge",
                ))
            } else {
                None
            }
        }
        30762 => {
            let key = "questAct 4Halls Of The DeadTawhoa's Test";
            if slug == "QuestFlagRewardPassiveTattoo1_2Used"
                || has_any(&["lightning resistance", "闪电抗性", "閃電抗性"])
            {
                Some((key, "+5% to Lightning Resistance"))
            } else if has_any(&["dexterity", "敏捷"]) {
                Some((key, "+5 to Dexterity"))
            } else {
                None
            }
        }
        61559 => {
            let key = "questAct 4Halls Of The DeadTasalio's Test";
            if slug == "QuestFlagRewardPassiveTattoo2_2Used"
                || has_any(&["cold resistance", "冰霜抗性"])
            {
                Some((key, "+5% to Cold Resistance"))
            } else if has_any(&["intelligence", "智慧"]) {
                Some((key, "+5 to Intelligence"))
            } else {
                None
            }
        }
        7855 => {
            let key = "questAct 4Halls Of The DeadNgamahu's Test";
            if slug == "QuestFlagRewardPassiveTattoo3_2Used_"
                || has_any(&["fire resistance", "火焰抗性"])
            {
                Some((key, "+5% to Fire Resistance"))
            } else if has_any(&["strength", "力量"]) {
                Some((key, "+5 to Strength"))
            } else {
                None
            }
        }
        64768 => {
            let key = "questAct 4Abandoned PrisonGoddess of Justice";
            if slug == "QuestFlagRewardPassiveJusticeScaleActive1_"
                || has_any(&["life recovery from flasks", "生命回复", "生命回復"])
            {
                Some((key, "30% increased Life Recovery from Flasks"))
            } else if has_any(&["mana recovery from flasks", "魔力回复", "魔力回復"]) {
                Some((key, "30% increased Mana Recovery from Flasks"))
            } else {
                None
            }
        }
        _ => None,
    }
}

/// PoE2 1.0 endgame Expedition Logbook boon passives (`PassiveSkillGraphId` -> canonical modifier lines).
const LOGBOOK_BOON_PASSIVES: &[(u32, &[&str])] = &[
    (44745, &["+5% to all Elemental Resistances"]),
    (7753, &["+10 to Spirit"]),
    (
        57906,
        &["5% increased maximum Life", "5% increased Maximum Mana"],
    ),
];

fn is_quest_or_boon_passive(id: u32) -> bool {
    FIXED_QUEST_PASSIVES.iter().any(|&(node, _)| node == id)
        || CHOICE_QUEST_PASSIVES.contains(&id)
        || LOGBOOK_BOON_PASSIVES.iter().any(|&(node, _)| node == id)
}

/// Per-item outcome returned by [`import_trade_items`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(untagged)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub enum TradeItemImportResult {
    Ok {
        text: String,
        warnings: BTreeSet<String>,
    },
    Err {
        error: String,
    },
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or("")
}

fn array<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value
        .get(key)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

/// GGG keyword markup is display text, not a PoB annotation. Jewel roll
/// ranges are informational: keep the actual rolled number before `(min-max)`.
pub fn clean_wegame_text(input: &str) -> String {
    let mut out = String::new();
    let mut rest = input;
    while let Some(start) = rest.find('[') {
        out.push_str(&rest[..start]);
        let Some(end) = rest[start..].find(']') else {
            out.push_str(&rest[start..]);
            return out;
        };
        let inner = &rest[start + 1..start + end];
        out.push_str(inner.rsplit('|').next().unwrap_or(inner));
        rest = &rest[start + end + 1..];
    }
    out.push_str(rest);
    let mut result = String::new();
    rest = &out;
    while let Some(start) = rest.find(" (") {
        result.push_str(&rest[..start]);
        let Some(end) = rest[start + 2..].find(')') else {
            result.push_str(&rest[start..]);
            return result;
        };
        let range = &rest[start + 2..start + 2 + end];
        if !range.contains('-')
            || !range
                .chars()
                .all(|c| c.is_ascii_digit() || matches!(c, '-' | '+' | '.'))
        {
            result.push_str(&rest[start..start + end + 3]);
        }
        rest = &rest[start + end + 3..];
    }
    result.push_str(rest);
    result
}

fn raw_base_name(item: &Value) -> String {
    let base = text(item, "baseType").trim();
    clean_wegame_text(if base.is_empty() {
        text(item, "typeLine").trim()
    } else {
        base
    })
    .trim()
    .to_owned()
}

struct ItemContext<'a> {
    data: Option<&'a BuildData>,
    game_opt: &'a dyn Fn() -> Option<Rc<GameData>>,
    translate_line: &'a dyn Fn(&str) -> Option<String>,
    quality_labels: OnceCell<BTreeMap<String, Option<String>>>,
    profile_bases: HashMap<String, Vec<String>>,
}

impl<'a> ItemContext<'a> {
    fn new(
        game_opt: &'a dyn Fn() -> Option<Rc<GameData>>,
        translate_line: &'a dyn Fn(&str) -> Option<String>,
    ) -> Self {
        Self {
            data: None,
            game_opt,
            translate_line,
            quality_labels: OnceCell::new(),
            profile_bases: HashMap::new(),
        }
    }

    fn translate_cleaned(&self, line: &str) -> Option<String> {
        if let Some(translated) = (self.translate_line)(line) {
            return Some(translated);
        }
        // WeGame renders Pale Sovereign's Demand Affinity lines with a localized
        // verb prefix and English Affinity name ("获得 Greater Molten Affinity").
        if let Some(rest) = line
            .strip_prefix("获得")
            .or_else(|| line.strip_prefix("獲得"))
            .map(str::trim)
            && !rest.is_empty()
            && (rest.ends_with(" Affinity")
                || self.data.is_some_and(|d| d.affinities.contains_key(rest)))
        {
            return Some(format!("Grants {rest}"));
        }
        // Fallback for Bonded rune/idol lines whose inner modifier is translated
        // independently of the "羁绊：" prefix.
        if let Some(body) = line
            .strip_prefix("羁绊：")
            .or_else(|| line.strip_prefix("羁绊:"))
            .or_else(|| line.strip_prefix("羈絆："))
            .or_else(|| line.strip_prefix("羈絆:"))
            .map(str::trim)
            && !body.is_empty()
            && let Some(translated) = (self.translate_line)(body)
        {
            return Some(format!("Bonded: {translated}"));
        }
        None
    }

    fn canonical_cleaned(&self, line: &str) -> String {
        self.translate_cleaned(line)
            .unwrap_or_else(|| line.to_owned())
    }

    fn canonical(&self, input: &str) -> String {
        let line = clean_wegame_text(input);
        self.canonical_cleaned(&line)
    }

    fn resolve_base(
        &self,
        raw_base: &str,
        item: Option<&Value>,
        warnings: Option<&mut BTreeSet<DecodedImportWarning>>,
    ) -> String {
        match self.profile_bases.get(raw_base) {
            Some(candidates) if candidates.len() == 1 => candidates[0].clone(),
            Some(candidates) if candidates.len() > 1 => {
                if let Some(item) = item
                    && let Some(matched) = disambiguate_base(item, candidates, self.data)
                {
                    return matched.to_owned();
                }
                if let Some(warnings) = warnings {
                    warnings.insert(DecodedImportWarning::with_target(
                        ImportWarningKind::AmbiguousItemBase,
                        raw_base.to_owned(),
                        format!("Ambiguous item base: {raw_base}"),
                    ));
                }
                raw_base.to_owned()
            }
            _ => (self.translate_line)(raw_base).unwrap_or_else(|| raw_base.to_owned()),
        }
    }

    fn catalyst_quality_labels(&self) -> &BTreeMap<String, Option<String>> {
        self.quality_labels
            .get_or_init(|| load_catalyst_quality_labels((self.game_opt)().as_deref()))
    }
}

/// Disambiguate colliding localized base names (e.g. low-tier vs high-tier bases
/// sharing a zh-CN name) using unmodified attribute requirements against `base_items`.
fn disambiguate_base<'a>(
    item: &Value,
    candidates: &'a [String],
    data: Option<&BuildData>,
) -> Option<&'a str> {
    let data = data?;
    let reqs = array(item, "requirements");
    if reqs.is_empty() {
        return None;
    }
    let mut req_str = 0u32;
    let mut req_dex = 0u32;
    let mut req_int = 0u32;
    let mut saw_attr = false;
    for req in reqs {
        let name = clean_wegame_text(text(req, "name"));
        let key = name.trim().trim_end_matches([':', '：']).trim();
        let target = match key {
            "Str" | "Strength" | "力量" => &mut req_str,
            "Dex" | "Dexterity" | "敏捷" => &mut req_dex,
            "Int" | "Intelligence" | "智慧" | "智力" => &mut req_int,
            _ => continue,
        };
        // Only trust unmodified base requirements (`values[0][1] == 0`).
        if req["values"][0][1].as_u64() != Some(0) {
            return None;
        }
        let val = req["values"][0][0].as_str()?.trim().parse::<u32>().ok()?;
        *target = val;
        saw_attr = true;
    }
    if !saw_attr {
        return None;
    }
    let mut matched = None;
    for candidate in candidates {
        let Some(base) = data.base_items.get(candidate) else {
            continue;
        };
        if (base.req_str, base.req_dex, base.req_int) == (req_str, req_dex, req_int) {
            if matched.is_some() {
                return None;
            }
            matched = Some(candidate.as_str());
        }
    }
    matched
}

fn property_number(raw: &str) -> Option<u32> {
    // The value may carry a trailing note ("20(最高等级)", "+20%"): the number leads.
    let raw = raw.trim_start_matches('+');
    let digits = raw.len() - raw.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    raw[..digits].parse().ok()
}

fn property(item: &Value, property_type: u64) -> Option<u32> {
    array(item, "properties").iter().find_map(|p| {
        if p["type"].as_u64() != Some(property_type) {
            return None;
        }
        property_number(p["values"][0][0].as_str()?)
    })
}

fn is_catalyst_quality(name: &str) -> bool {
    name.starts_with("Quality (") && name.ends_with(" Modifiers)")
}

fn load_catalyst_quality_labels(game: Option<&GameData>) -> BTreeMap<String, Option<String>> {
    #[derive(Deserialize)]
    struct DisplayTexts {
        entries: BTreeMap<String, Option<String>>,
    }

    // Reverse only exact, unambiguous catalyst labels from the installed locale.
    let mut labels = BTreeMap::new();
    if let Some(game) = game
        && let Ok(Some(catalog)) =
            game.locale_file::<DisplayTexts>(WEGAME_LOCALE, "display_texts.json")
    {
        for (en, localized) in catalog.entries {
            if let Some(localized) = localized {
                let label = is_catalyst_quality(&en).then_some(en);
                labels
                    .entry(localized)
                    .and_modify(|entry| *entry = None)
                    .or_insert(label);
            }
        }
        labels.retain(|_, en| en.is_some());
    }
    labels
}

fn quality_line(property: &Value, ctx: &ItemContext<'_>) -> Option<String> {
    let name = clean_wegame_text(text(property, "name"));
    let name = name.trim().trim_end_matches([':', '：']).trim_end();
    let raw = property["values"][0][0].as_str()?;
    if matches!(name, "" | "Quality" | "品质" | "品質") {
        let value = property_number(raw)?;
        return Some(format!("Quality: {value}"));
    }
    let catalyst = if is_catalyst_quality(name) {
        Some(name)
    } else if name.starts_with("品质") {
        ctx.catalyst_quality_labels()
            .get(name)
            .and_then(Option::as_deref)
    } else {
        None
    };
    // The listed modifiers already include catalyst quality in their rolls.
    // Retain the displayed value, using metadata for unidentified properties.
    Some(match catalyst {
        Some(name) => format!("{name}: {raw}"),
        None => format!("Note: {name}: {raw}"),
    })
}

fn rarity(value: u64) -> &'static str {
    match value {
        0 => "NORMAL",
        1 => "MAGIC",
        // 3 = Unique, 9 = Foil/Relic Unique, 14 = Runemastered Unique.
        3 | 9 | 14 => "UNIQUE",
        _ => "RARE",
    }
}

const SPECIAL_MOD_FIELDS: [(&str, &str); 4] = [
    ("craftedMods", "crafted"),
    ("fracturedMods", "fractured"),
    ("desecratedMods", "desecrated"),
    ("mutatedMods", "mutated"),
];

struct ItemMod {
    lines: Vec<String>,
    flags: BTreeMap<&'static str, bool>,
}

impl ItemMod {
    fn render_lines(self, field: &str) -> impl Iterator<Item = String> {
        let prefix = ModLineAnnotations {
            enchant: field == "enchantMods",
            rune: field == "runeMods",
            crafted: self.flags.get("crafted") == Some(&true),
            fractured: self.flags.get("fractured") == Some(&true),
            desecrated: self.flags.get("desecrated") == Some(&true),
            mutated: self.flags.get("mutated") == Some(&true),
            ..Default::default()
        }
        .render_prefix();
        self.lines
            .into_iter()
            .map(move |line| format!("{prefix}{line}"))
    }
}

fn item_mods<'a>(
    item: &'a Value,
    field: &str,
    ctx: &'a ItemContext<'a>,
) -> impl Iterator<Item = ItemMod> + use<'a> {
    array(item, field).iter().filter_map(|entry| {
        let raw = entry.as_str().unwrap_or_else(|| text(entry, "description"));
        // Translate whole multiline entries before splitting so multiline templates
        // (From Nothing, Timeless Jewels, Yoke of Suffering, Queen of the Forest, etc.)
        // match `stat_lines.json` directly instead of fragmenting per line.
        let cleaned = clean_wegame_text(raw);
        let normalized = cleaned
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        if normalized.is_empty() {
            return None;
        }
        let lines: Vec<_> = if let Some(translated) = ctx.translate_cleaned(&normalized) {
            translated
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .map(str::to_owned)
                .collect()
        } else {
            normalized
                .lines()
                .map(|line| ctx.canonical_cleaned(line))
                .collect()
        };
        if lines.is_empty() {
            return None;
        }
        let flags = entry
            .get("flags")
            .filter(|f| f.is_object())
            .unwrap_or(entry);
        let flags = SPECIAL_MOD_FIELDS
            .iter()
            .filter_map(|&(_, flag)| Some((flag, flags[flag].as_bool()?)))
            .collect();
        Some(ItemMod { lines, flags })
    })
}

fn explicit_mods(item: &Value, ctx: &ItemContext<'_>) -> Vec<ItemMod> {
    let mut mods: Vec<_> = item_mods(item, "explicitMods", ctx).collect();
    let explicit_count = mods.len();
    for (field, flag) in SPECIAL_MOD_FIELDS {
        let earlier_count = mods.len();
        let mut matched = BTreeSet::new();
        for mut entry in item_mods(item, field, ctx) {
            // Match whole descriptions one-to-one across lists. Different affixes
            // may legitimately share individual lines or recur in the same list.
            entry.flags.insert(flag, true);
            let matches = |(index, existing): &(usize, &ItemMod)| {
                !matched.contains(index)
                    && existing.lines == entry.lines
                    && entry.flags.iter().all(|(key, value)| {
                        existing.flags.get(key).is_none_or(|other| other == value)
                    })
            };
            let duplicate = mods[..earlier_count]
                .iter()
                .enumerate()
                .filter(matches)
                .find(|(_, existing)| {
                    entry
                        .flags
                        .iter()
                        .any(|(key, value)| *value && existing.flags.get(key) == Some(&true))
                })
                .or_else(|| {
                    mods[..explicit_count]
                        .iter()
                        .enumerate()
                        .filter(matches)
                        .find(|(_, existing)| !existing.flags.values().any(|&present| present))
                });
            if let Some((index, _)) = duplicate {
                matched.insert(index);
                mods[index].flags.extend(entry.flags);
            } else {
                mods.push(entry);
            }
        }
    }
    mods
}

/// Utility recovery/charge properties are tooltip metadata, not modifiers.
/// Keep their display values without injecting them into the active-effect model.
fn display_property(property: &Value) -> Option<String> {
    let values: Vec<_> = array(property, "values")
        .iter()
        .filter_map(|value| value[0].as_str())
        .map(clean_wegame_text)
        .collect();
    if values.is_empty() {
        return None;
    }
    let mut name = clean_wegame_text(text(property, "name"))
        .trim_end_matches([':', '：'])
        .to_string();
    if property["displayMode"].as_u64() == Some(3) {
        for (index, value) in values.iter().enumerate() {
            name = name.replace(&format!("{{{index}}}"), value);
        }
        Some(name)
    } else {
        Some(format!("{name}: {}", values.join(", ")))
    }
}

fn requirement_lines(item: &Value) -> Vec<String> {
    array(item, "requirements")
        .iter()
        .filter_map(|requirement| {
            let name = clean_wegame_text(text(requirement, "name"));
            let label = match name.trim().trim_end_matches([':', '：']).trim() {
                "Level" | "等级" | "等級" => "LevelReq",
                "Str" | "Strength" | "力量" => "Str",
                "Dex" | "Dexterity" | "敏捷" => "Dex",
                "Int" | "Intelligence" | "智慧" | "智力" => "Int",
                _ => {
                    return display_property(requirement)
                        .map(|line| format!("Note: Requirement - {line}"));
                }
            };
            let raw = requirement["values"][0][0].as_str()?;
            match raw.trim().parse::<u32>() {
                Ok(value) => Some(format!("{label}: {value}")),
                Err(_) => {
                    display_property(requirement).map(|line| format!("Note: Requirement - {line}"))
                }
            }
        })
        .collect()
}

fn skipped_item_warning(slot: impl Into<String>, reason: &str) -> DecodedImportWarning {
    let slot = slot.into();
    let message = format!("Skipped item in {slot}: {reason}");
    DecodedImportWarning::with_target(ImportWarningKind::SkippedItem, slot, message)
}

fn item_text_structured(
    item: &Value,
    warnings: &mut BTreeSet<DecodedImportWarning>,
    ctx: &ItemContext<'_>,
    report_equipment_jewels: bool,
    radius_label: Option<&str>,
) -> Result<String, String> {
    let raw_base = raw_base_name(item);
    let base = ctx
        .resolve_base(&raw_base, Some(item), Some(warnings))
        .trim()
        .to_owned();
    if base.is_empty() {
        return Err("WeGame item is missing its base type".into());
    }
    let rarity = rarity(item["frameType"].as_u64().unwrap_or(2));
    let mut lines = vec![format!("Rarity: {rarity}")];
    if matches!(rarity, "RARE" | "UNIQUE") {
        let name = ctx.canonical(text(item, "name"));
        lines.push(if name.is_empty() { base.clone() } else { name });
    }
    lines.extend([base.clone(), "--------".into()]);
    // PoB magic items have one name line. A fabricated title makes the UI
    // treat the real base as an affix. Keep the canonical base for exact calc
    // lookup and retain WeGame's prefixed/suffixed display name as metadata.
    if rarity == "MAGIC" {
        let original_name = clean_wegame_text(if text(item, "typeLine").is_empty() {
            text(item, "name")
        } else {
            text(item, "typeLine")
        });
        if !original_name.is_empty() && original_name != base {
            lines.push(format!("Note: {original_name}"));
        }
    }
    if let Some(level) = item["ilvl"].as_u64() {
        lines.push(format!("Item Level: {level}"));
    }
    if let Some(radius) = radius_label {
        lines.push(format!("Radius: {radius}"));
    }
    lines.extend(requirement_lines(item));
    if let Some(line) = array(item, "properties")
        .iter()
        .filter(|p| p["type"].as_u64() == Some(6))
        .find_map(|p| quality_line(p, ctx))
    {
        lines.push(line);
    }
    if text(item, "inventoryId") == "Flask" || base.ends_with(" Flask") || base.ends_with(" Charm")
    {
        for property in array(item, "properties") {
            if property["type"].as_u64() != Some(6)
                && let Some(line) = display_property(property)
            {
                lines.push(format!("Note: {line}"));
            }
        }
    }
    let sockets = array(item, "sockets");
    if !sockets.is_empty() {
        let kinds: Vec<_> = sockets
            .iter()
            .map(|s| if text(s, "type") == "jewel" { "J" } else { "S" })
            .collect();
        lines.push(format!("Sockets: {}", kinds.join(" ")));
        for (index, socket) in sockets.iter().enumerate() {
            let socketed = array(item, "socketedItems")
                .iter()
                .find(|r| r["socket"].as_u64() == Some(index as u64));
            if text(socket, "type") == "jewel" {
                if report_equipment_jewels && socketed.is_some() {
                    warnings.insert(DecodedImportWarning::plain(
                        ImportWarningKind::EquipmentJewelsReview,
                        "Equipment-socketed jewels require manual review.",
                    ));
                }
                continue;
            }
            if let Some(rune) = socketed {
                let raw_rune = clean_wegame_text(text(rune, "baseType"));
                let name = ctx.resolve_base(raw_rune.trim(), None, None);
                if !name.is_empty() && !name.eq_ignore_ascii_case("None") {
                    lines.push(format!("Rune: {name}"));
                }
            }
        }
    }
    // Rolled defences and inherent Spirit are consumed by the existing item
    // parser, preventing local modifiers from applying a second time and
    // preserving values when an untranslated base falls back.
    for p in array(item, "properties") {
        let label = match p["type"].as_u64() {
            Some(16) => "Armour",
            Some(17) => "Evasion Rating",
            Some(18) => "Energy Shield",
            Some(25) => "Spirit",
            Some(54) => "Runic Ward",
            _ => continue,
        };
        if let Some(value) = p["values"][0][0].as_str() {
            lines.push(format!("{label}: {value}"));
        }
    }
    if item["doubleCorrupted"].as_bool() == Some(true) {
        lines.push("Twice Corrupted".into());
    } else if item["corrupted"].as_bool() == Some(true) {
        lines.push("Corrupted".into());
    }
    if item["duplicated"].as_bool() == Some(true) {
        lines.push("Mirrored".into());
    }
    if item["sanctified"].as_bool() == Some(true) {
        lines.push("Sanctified".into());
    }
    lines.push("--------".into());
    let implicit: Vec<_> = item_mods(item, "implicitMods", ctx)
        .flat_map(|entry| entry.render_lines("implicitMods"))
        .collect();
    lines.push(format!("Implicits: {}", implicit.len()));
    lines.extend(implicit);
    lines.push("--------".into());
    for (field, mods) in [
        ("enchantMods", item_mods(item, "enchantMods", ctx).collect()),
        ("runeMods", item_mods(item, "runeMods", ctx).collect()),
        ("explicitMods", explicit_mods(item, ctx)),
    ] {
        for entry in mods {
            lines.extend(entry.render_lines(field));
        }
    }
    let rendered = lines.join("\n");
    if let Err(err) = pobr_item::calculation::parse_pob_xml_item(&rendered) {
        return Err(format!("WeGame item could not be parsed: {err}"));
    }
    Ok(rendered)
}

fn item_text(
    item: &Value,
    warnings: &mut BTreeSet<String>,
    ctx: &ItemContext<'_>,
) -> Result<String, String> {
    let mut structured = BTreeSet::new();
    let text = item_text_structured(item, &mut structured, ctx, true, None)?;
    warnings.extend(structured.into_iter().map(|warning| warning.message));
    Ok(text)
}

fn collect_equipment_jewels(
    item: &Value,
    pob_slot: &str,
    ctx: &ItemContext<'_>,
    equipment_jewels: &mut Vec<DecodedSlotItem>,
    seen_slots: &mut BTreeSet<String>,
    warnings: &mut BTreeSet<DecodedImportWarning>,
) {
    let sockets = array(item, "sockets");
    let socketed = array(item, "socketedItems");
    let mut jewel_index = 0usize;
    for (index, socket) in sockets.iter().enumerate() {
        if text(socket, "type") != "jewel" {
            continue;
        }
        jewel_index += 1;
        let Some(jewel) = socketed
            .iter()
            .find(|entry| entry["socket"].as_u64() == Some(index as u64))
        else {
            continue;
        };
        let jewel_slot = format!("{pob_slot} Jewel Socket {jewel_index}");
        if !seen_slots.insert(jewel_slot.clone()) {
            warnings.insert(skipped_item_warning(
                jewel_slot,
                "duplicate equipment jewel slot",
            ));
            continue;
        }
        let mut jewel_warnings = BTreeSet::new();
        match item_text_structured(jewel, &mut jewel_warnings, ctx, true, None) {
            Ok(text) => {
                warnings.extend(jewel_warnings);
                equipment_jewels.push(DecodedSlotItem {
                    slot: jewel_slot,
                    text,
                });
            }
            Err(reason) => {
                warnings.insert(skipped_item_warning(jewel_slot, &reason));
            }
        }
    }
}

/// Converts a single GGG/WeGame trade/profile item JSON object into canonical
/// PoB item text, collecting non-fatal import warnings.
pub fn item_to_text(
    item: &Value,
    warnings: &mut BTreeSet<String>,
    game: impl Fn() -> Option<Rc<GameData>>,
    translate_line: impl Fn(&str) -> Option<String>,
) -> Result<String, String> {
    let ctx = ItemContext::new(&game, &translate_line);
    item_text(item, warnings, &ctx)
}

/// Converts up to 100 GGG/WeGame trade/profile item JSON objects into
/// canonical PoB item texts while isolating per-item errors.
pub fn import_trade_items(
    items: &[Value],
    game: impl Fn() -> Option<Rc<GameData>>,
    translate_line: impl Fn(&str) -> Option<String>,
) -> Result<Vec<TradeItemImportResult>, String> {
    if items.len() > 100 {
        return Err("At most 100 trade items per import".into());
    }
    let ctx = ItemContext::new(&game, &translate_line);
    Ok(items
        .iter()
        .map(|item| {
            let mut warnings = BTreeSet::new();
            match item_text(item, &mut warnings, &ctx) {
                Ok(text) => TradeItemImportResult::Ok { text, warnings },
                Err(error) => TradeItemImportResult::Err { error },
            }
        })
        .collect())
}

/// JSON-in / JSON-out entry point for [`import_trade_items`].
pub fn import_trade_items_json(
    input: &str,
    game: impl Fn() -> Option<Rc<GameData>>,
    translate_line: impl Fn(&str) -> Option<String>,
) -> Result<String, String> {
    let items: Vec<Value> = serde_json::from_slice(input.as_bytes()).map_err(|e| e.to_string())?;
    let result = import_trade_items(&items, game, translate_line)?;
    serde_json::to_string(&result).map_err(|e| e.to_string())
}

enum EquipmentTarget {
    Equipped {
        slot: &'static str,
        pob_slot: &'static str,
    },
    Alternate {
        slot: &'static str,
        pob_slot: &'static str,
    },
    Third {
        slot: &'static str,
        pob_slot: &'static str,
    },
    Limb {
        slot: &'static str,
        pob_slot: &'static str,
    },
    Flask {
        slot: String,
    },
    Tattoo {
        slot: &'static str,
    },
}

fn classify_equipment_slot(item: &Value) -> Option<EquipmentTarget> {
    Some(match text(item, "inventoryId") {
        "Weapon" => EquipmentTarget::Equipped {
            slot: "weapon1",
            pob_slot: "Weapon 1",
        },
        "Offhand" => EquipmentTarget::Equipped {
            slot: "weapon2",
            pob_slot: "Weapon 2",
        },
        "Weapon2" => EquipmentTarget::Alternate {
            slot: "weapon1",
            pob_slot: "Weapon 1 Swap",
        },
        "Offhand2" => EquipmentTarget::Alternate {
            slot: "weapon2",
            pob_slot: "Weapon 2 Swap",
        },
        "Weapon3" => EquipmentTarget::Third {
            slot: "weapon1",
            pob_slot: "Weapon 1 Set 3",
        },
        "Offhand3" => EquipmentTarget::Third {
            slot: "weapon2",
            pob_slot: "Weapon 2 Set 3",
        },
        "Helm" => EquipmentTarget::Equipped {
            slot: "helmet",
            pob_slot: "Helmet",
        },
        "BodyArmour" => EquipmentTarget::Equipped {
            slot: "bodyarmour",
            pob_slot: "Body Armour",
        },
        "Gloves" => EquipmentTarget::Equipped {
            slot: "gloves",
            pob_slot: "Gloves",
        },
        "Boots" => EquipmentTarget::Equipped {
            slot: "boots",
            pob_slot: "Boots",
        },
        "Amulet" => EquipmentTarget::Equipped {
            slot: "amulet",
            pob_slot: "Amulet",
        },
        "Ring" => EquipmentTarget::Equipped {
            slot: "ring1",
            pob_slot: "Ring 1",
        },
        "Ring2" => EquipmentTarget::Equipped {
            slot: "ring2",
            pob_slot: "Ring 2",
        },
        "Ring3" => EquipmentTarget::Equipped {
            slot: "ring3",
            pob_slot: "Ring 3",
        },
        "Belt" => EquipmentTarget::Equipped {
            slot: "belt",
            pob_slot: "Belt",
        },
        // The character API names the limbs by side; the build's first
        // arm and leg are the right ones.
        "IncursionArmRight" => EquipmentTarget::Limb {
            slot: "arm1",
            pob_slot: "Arm 1",
        },
        "IncursionArmLeft" => EquipmentTarget::Limb {
            slot: "arm2",
            pob_slot: "Arm 2",
        },
        "IncursionLegRight" => EquipmentTarget::Limb {
            slot: "leg1",
            pob_slot: "Leg 1",
        },
        "IncursionLegLeft" => EquipmentTarget::Limb {
            slot: "leg2",
            pob_slot: "Leg 2",
        },
        "Flask" => {
            return item["x"].as_u64().filter(|x| *x <= 7).map(|x| {
                let slot = if x < 2 {
                    format!("Flask {}", x + 1)
                } else {
                    format!("Charm {}", x - 1)
                };
                EquipmentTarget::Flask { slot }
            });
        }
        // Runic Meridians body-tattoo Rune slots (Monk Chakra sockets).
        "Chakra" => {
            let slot = match item["x"].as_u64()? {
                0 => "Helmet Rune 1",
                1 => "Body Armour Rune 1",
                2 => "Body Armour Rune 2",
                3 => "Gloves Rune 1",
                4 => "Boots Rune 1",
                _ => return None,
            };
            EquipmentTarget::Tattoo { slot }
        }
        _ => return None,
    })
}

type GemNames = HashMap<(String, bool), BTreeSet<String>>;

#[derive(Deserialize, Default)]
struct ProfileDisplayTexts {
    #[serde(default)]
    scopes: ProfileScopes,
}

#[derive(Deserialize, Default)]
struct ProfileScopes {
    #[serde(rename = "BaseItemTypes.Name", default)]
    bases: BTreeMap<String, [Option<String>; 2]>,
    #[serde(rename = "MonsterVarieties.Name", default)]
    monsters: BTreeMap<String, [Option<String>; 2]>,
}

#[derive(Default)]
struct ProfileNames {
    gems: GemNames,
    all_gems: GemNames,
    bases: HashMap<String, Vec<String>>,
    monsters: HashMap<String, BTreeSet<String>>,
}

/// Only current Simplified Chinese names are authoritative for a Tencent profile.
/// A base ID can be reused with a different English name between patches.
fn profile_names(data: &BuildData, scopes: ProfileScopes) -> ProfileNames {
    let mut names = ProfileNames::default();
    let mut item_colour_effects: BTreeSet<String> = BTreeSet::new();
    for gem in data.skill_gems.values() {
        if gem.gem_colour == Some(4)
            && let Some(effect) = &gem.granted_effect_id
        {
            item_colour_effects.insert(effect.clone());
        }
    }
    for (id, [source, localized]) in scopes.bases {
        let (Some(english), Some(localized)) = (source, localized) else {
            continue;
        };
        let localized = localized.trim();
        if localized.is_empty() || data.base_item_names.get(&id) != Some(&english) {
            continue;
        }
        if let Some(gem) = data.skill_gems.get(&id) {
            if let Some(effect) = &gem.granted_effect_id {
                names
                    .gems
                    .entry((localized.to_owned(), gem.is_support))
                    .or_default()
                    .insert(effect.clone());
            }
        } else {
            let candidates = names.bases.entry(localized.to_owned()).or_default();
            if !candidates.contains(&english) {
                candidates.push(english);
            }
        }
    }
    // English imports must resolve to a current effect, too.
    for gem in data.skill_gems.values() {
        if let (Some(effect), Some(name)) =
            (&gem.granted_effect_id, data.base_item_names.get(&gem.id))
        {
            names
                .gems
                .entry((name.clone(), gem.is_support))
                .or_default()
                .insert(effect.clone());
        }
    }
    names.all_gems = names.gems.clone();
    let item_only = |effect: &str| {
        is_unique_only_skill(effect)
            || data
                .item_granted_skill_variants
                .iter()
                .any(|variant| variant.granted_effect_id == effect)
    };
    for effects in names.gems.values_mut() {
        if effects.len() > 1 && effects.iter().any(|effect| !item_only(effect)) {
            effects.retain(|effect| !item_only(effect));
        }
        if effects.len() > 1 && effects.iter().any(|e| !e.starts_with("Triggered")) {
            effects.retain(|e| !e.starts_with("Triggered"));
        }
        if effects.len() > 1 && effects.iter().any(|e| !item_colour_effects.contains(e)) {
            effects.retain(|e| !item_colour_effects.contains(e));
        }
    }
    for (id, [source, localized]) in scopes.monsters {
        let Some(minion) = data.minions.get(&id) else {
            continue;
        };
        let (Some(english), Some(localized)) = (source, localized) else {
            continue;
        };
        let localized = localized.trim();
        if localized.is_empty() || minion.name != english {
            continue;
        }
        names
            .monsters
            .entry(localized.to_owned())
            .or_default()
            .insert(id);
    }
    for (id, minion) in &data.minions {
        let english = minion.name.trim();
        if !english.is_empty() {
            names
                .monsters
                .entry(english.to_owned())
                .or_default()
                .insert(id.clone());
        }
    }
    names
}

/// Level bonus already added into WeGame's displayed `type=5` gem level by
/// linked support gems (`由辅助宝石增加 N 等级` / `+N from Support Gems`).
/// Corrupted `+/-1` lines are intentionally NOT subtracted because corrupted
/// gem level belongs on the gem itself.
fn support_granted_level_bonus(item: &Value) -> u32 {
    let mut bonus = 0u32;
    for prop in array(item, "properties") {
        let Some(raw) = prop["values"][0][0].as_str() else {
            continue;
        };
        let line = clean_wegame_text(raw);
        let trimmed = line.trim();
        if let Some(rest) = trimmed
            .strip_prefix("由辅助宝石增加")
            .or_else(|| trimmed.strip_prefix("由輔助寶石增加"))
            .map(str::trim)
            && (rest.ends_with("等级") || rest.ends_with("等級"))
            && let Some(n) = property_number(rest)
        {
            bonus = bonus.saturating_add(n);
        } else if let Some(rest) = trimmed.strip_prefix('+')
            && (rest.ends_with(" from Support Gems")
                || rest.ends_with(" Level from Support Gems")
                || rest.ends_with(" Levels from Support Gems"))
            && let Some(n) = property_number(rest)
        {
            bonus = bonus.saturating_add(n);
        }
    }
    bonus
}

fn captured_monster_skill(
    name: &str,
    data: Option<&BuildData>,
    monsters: &HashMap<String, BTreeSet<String>>,
) -> Option<(&'static str, Option<String>)> {
    const PREFIXES: &[(&[&str], &str)] = &[
        (&["伙伴：", "夥伴：", "Companion: "], "SummonBeastPlayer"),
        (&["灵体：", "靈體：", "Spectre: "], "SummonSpectrePlayer"),
        (
            &["灵魂水晶：", "靈魂水晶：", "Soul Crystal: "],
            "SoulCrystalPlayer",
        ),
    ];
    let (effect, monster_name) = PREFIXES.iter().find_map(|&(prefixes, effect)| {
        prefixes
            .iter()
            .find_map(|p| name.strip_prefix(p))
            .map(|rest| (effect, rest.trim()))
    })?;
    if !data.is_none_or(|d| d.granted_effects.contains_key(effect)) {
        return None;
    }
    let minion = monsters
        .get(monster_name)
        .filter(|ids| ids.len() == 1)
        .and_then(|ids| ids.first().cloned());
    Some((effect, minion))
}

struct ItemSkillGrant {
    raw_name: String,
    level: Option<u32>,
    pob_slot: &'static str,
    weapon_set: Option<u8>,
    source: String,
    item_class: Option<String>,
    is_offhand: bool,
    used: bool,
}

fn disambiguate_item_granted_gem(
    candidates: &BTreeSet<String>,
    grant: &ItemSkillGrant,
    weapon_classes_by_set: &BTreeMap<u8, (Option<String>, Option<String>)>,
) -> Option<String> {
    if grant.pob_slot == "Boots" && candidates.contains("CorpsewadeCorpseCloudPlayer") {
        return Some("CorpsewadeCorpseCloudPlayer".into());
    }
    let item_class = grant.item_class.as_deref()?;
    let dual_wield_same = grant
        .weapon_set
        .and_then(|set| weapon_classes_by_set.get(&set))
        .is_some_and(|(mh, oh)| {
            mh.as_deref() == Some(item_class) && oh.as_deref() == Some(item_class)
        });
    let pick = match item_class {
        "One Hand Sword" if dual_wield_same => Some("MeleeSwordSwordPlayer"),
        "One Hand Sword" => Some("Melee1HSwordPlayer"),
        "Two Hand Sword" => Some("Melee2HSwordPlayer"),
        "One Hand Mace" if dual_wield_same => Some("MeleeMaceMacePlayer"),
        "One Hand Mace" => Some("Melee1HMacePlayer"),
        "Two Hand Mace" => Some("Melee2HMacePlayer"),
        "Spear" if grant.is_offhand => Some("MeleeSpearOffHandPlayer"),
        "Spear" => Some("MeleeSpearPlayer"),
        "Dagger" if dual_wield_same => Some("MeleeDaggerDaggerPlayer"),
        "Dagger" => Some("MeleeDaggerPlayer"),
        _ => None,
    };
    pick.filter(|id| candidates.contains(*id))
        .map(str::to_owned)
}

struct GemResolver<'a> {
    names: &'a GemNames,
    all_gems: &'a GemNames,
    monsters: &'a HashMap<String, BTreeSet<String>>,
    data: Option<&'a BuildData>,
    weapon_classes_by_set: &'a BTreeMap<u8, (Option<String>, Option<String>)>,
}

fn gem(
    item: &Value,
    resolver: &GemResolver<'_>,
    grant: Option<&ItemSkillGrant>,
    warnings: &mut BTreeSet<DecodedImportWarning>,
) -> Option<DecodedGem> {
    let name = raw_base_name(item);
    if name.is_empty() {
        warnings.insert(DecodedImportWarning::plain(
            ImportWarningKind::UnknownGem,
            "Unknown or ambiguous gem: ",
        ));
        return None;
    }
    let support = item["support"].as_bool() == Some(true);
    let key = (name.clone(), support);
    let mut captured_minion: Option<String> = None;
    let resolved_id: Option<String> = grant
        .and_then(|g| {
            resolver.all_gems.get(&key).and_then(|ids| {
                disambiguate_item_granted_gem(ids, g, resolver.weapon_classes_by_set)
            })
        })
        .or_else(|| {
            resolver
                .names
                .get(&key)
                .filter(|ids| ids.len() == 1)
                .and_then(|ids| ids.first().cloned())
        })
        .or_else(|| {
            (!support)
                .then(|| captured_monster_skill(&name, resolver.data, resolver.monsters))
                .flatten()
                .map(|(effect, minion)| {
                    captured_minion = minion;
                    effect.to_owned()
                })
        });
    if resolved_id.is_none() {
        warnings.insert(DecodedImportWarning::with_target(
            ImportWarningKind::UnknownGem,
            name.clone(),
            format!("Unknown or ambiguous gem: {name}"),
        ));
    }
    let raw_level = property(item, 5);
    let level = match raw_level {
        Some(raw) => raw.saturating_sub(support_granted_level_bonus(item)).max(1),
        None => {
            if !support {
                warnings.insert(DecodedImportWarning::with_target(
                    ImportWarningKind::MissingGemLevel,
                    name.clone(),
                    format!("Missing gem level; using level 1: {name}"),
                ));
            }
            1
        }
    };
    let unresolved = resolved_id.is_none();
    Some(DecodedGem {
        count: None,
        enable_global_1: None,
        enable_global_2: None,
        // Keep the original label on an unresolved slot, just as a PoB
        // import does. An empty effect ID cannot contribute to calculation.
        skill_id: resolved_id.unwrap_or_default(),
        level,
        quality: property(item, 6).unwrap_or(0),
        enabled: true,
        stat_set_index: None,
        stat_set_indexes: std::collections::BTreeMap::new(),
        name_spec: unresolved.then_some(name),
        // The same flag a corrupted piece of equipment carries.
        corrupted: item["corrupted"].as_bool() == Some(true)
            || item["doubleCorrupted"].as_bool() == Some(true),
        minion: captured_minion,
        minion_skill: None,
    })
}

fn jewel_radius_label(
    meta: &TalentJewelData,
    radii: &pobr_data::catalog::jewel_radii::JewelRadiiDef,
) -> Option<&'static str> {
    if meta.radius_min.is_some() {
        return Some("Variable");
    }
    let raw = meta.radius?;
    if let Some(entries) = radii.tree_versions.values().next() {
        for entry in entries {
            if entry.inner == 0 {
                let scaled = (f64::from(entry.outer) * radii.distance_multiplier).round() as u32;
                if scaled == raw {
                    return match entry.label.as_str() {
                        "Small" => Some("Small"),
                        "Medium" => Some("Medium"),
                        "Large" => Some("Large"),
                        "Very Large" => Some("Very Large"),
                        _ => None,
                    };
                }
            }
        }
    }
    match raw {
        840 => Some("Small"),
        966 => Some("Medium"),
        1092 => Some("Large"),
        1260 => Some("Very Large"),
        _ => None,
    }
}

/// Decodes a parsed WeGame share bundle JSON object into [`DecodedBuild`].
///
/// Format/version/level validation runs before consulting `data` or `game` so
/// invalid bundles fail with [`BuildFileError::Decode`] even before data is
/// initialized.
pub fn decode_wegame_share<E>(
    value: Value,
    data: impl Fn() -> Result<Rc<BuildData>, E>,
    game: impl Fn() -> Result<Rc<GameData>, E>,
    translate_line: impl Fn(&str) -> Option<String>,
) -> Result<DecodedBuild, BuildFileError<E>> {
    let file: Share = crate::from_json_value(&value)
        .map_err(|e| BuildFileError::Decode(format!("invalid WeGame share: {e}")))?;
    if file.format != "wegame" || file.version != 1 || !(1..=100).contains(&file.role.level) {
        return Err(BuildFileError::Decode(
            "unsupported WeGame format, version, or character level".into(),
        ));
    }
    let data = data().map_err(BuildFileError::Host)?;
    let game = game().map_err(BuildFileError::Host)?;
    let meta = game
        .passive_tree_meta()
        .map_err(|e| BuildFileError::Internal(e.to_string()))?;
    let mut character = None;
    for class in &meta.classes {
        if class.name == file.role.class_name {
            character = Some(DecodedCharacter {
                level: file.role.level,
                class_name: class.name.clone(),
                ascendancy_name: String::new(),
            });
        }
        if let Some(asc) = class
            .ascendancies
            .iter()
            .find(|a| a.name == file.role.class_name)
        {
            character = Some(DecodedCharacter {
                level: file.role.level,
                class_name: class.name.clone(),
                ascendancy_name: asc.name.clone(),
            });
        }
    }
    let character = character.ok_or_else(|| {
        BuildFileError::Decode(format!("unknown WeGame class: {}", file.role.class_name))
    })?;
    let has_set1_weapons = file
        .equipments
        .iter()
        .any(|e| matches!(text(e, "inventoryId"), "Weapon" | "Offhand"));
    let has_set2_weapons = file
        .equipments
        .iter()
        .any(|e| matches!(text(e, "inventoryId"), "Weapon2" | "Offhand2"));
    let has_set3_weapons = file
        .equipments
        .iter()
        .any(|e| matches!(text(e, "inventoryId"), "Weapon3" | "Offhand3"));
    let active_weapon_set: u8 = if !has_set1_weapons && has_set2_weapons {
        2
    } else if !has_set1_weapons && !has_set2_weapons && has_set3_weapons {
        3
    } else {
        1
    };
    let mut warnings: BTreeSet<DecodedImportWarning> = BTreeSet::new();
    let mut nodes: BTreeSet<u32> = file.talent_tree.hashes.into_iter().collect();
    let mut exclusive_nodes = [Vec::new(), Vec::new()];
    let mut third_exclusive_nodes = Vec::new();
    for (set, ids) in file.talent_tree.specialisations {
        match set.as_str() {
            "set1" => {
                if active_weapon_set == 1 {
                    nodes.extend(&ids);
                }
                exclusive_nodes[0] = ids;
            }
            "set2" => {
                if active_weapon_set == 2 {
                    nodes.extend(&ids);
                }
                exclusive_nodes[1] = ids;
            }
            "set3" => {
                if active_weapon_set == 3 {
                    nodes.extend(&ids);
                }
                third_exclusive_nodes = ids;
            }
            _ if !ids.is_empty() => {
                warnings.insert(DecodedImportWarning::with_target(
                    ImportWarningKind::InactiveSpecialisationOmitted,
                    set.clone(),
                    format!("Inactive passive specialisation omitted: {set}"),
                ));
            }
            _ => {}
        }
    }
    let mut quest_passives = BTreeSet::new();
    nodes.retain(|&id| {
        if is_quest_or_boon_passive(id) {
            quest_passives.insert(id);
            false
        } else {
            true
        }
    });
    for id in nodes
        .iter()
        .chain(&exclusive_nodes[0])
        .chain(&exclusive_nodes[1])
        .chain(&third_exclusive_nodes)
    {
        if !data.passive_nodes.contains_key(id) {
            warnings.insert(DecodedImportWarning::with_target(
                ImportWarningKind::UnknownPassiveNode,
                id.to_string(),
                format!("Unknown passive node: {id}"),
            ));
        }
    }
    let mut choices = BTreeMap::new();
    let mut variant_overrides = BTreeMap::new();
    let mut quest_overrides = BTreeMap::new();
    let mut pf_damage_nodes = 0u32;
    let mut pf_defences_nodes = 0u32;
    let mut pf_cost_eff_nodes = 0u32;
    for (id, node) in file.talent_tree.skill_overrides {
        if CHOICE_QUEST_PASSIVES.contains(&id) {
            if node.is_object() {
                quest_overrides.insert(id, node);
            }
            continue;
        }
        let mut is_attr = false;
        for (field, choice) in [
            ("grantedStrength", "str"),
            ("grantedDexterity", "dex"),
            ("grantedIntelligence", "int"),
        ] {
            if node[field].as_u64().is_some_and(|v| v > 0) {
                choices.insert(id, choice);
                is_attr = true;
            }
        }
        if !is_attr && let Some(override_slug) = node["id"].as_str() {
            if let Some(parent) = data.passive_nodes.get(&id)
                && let Some(variant) = parent
                    .variant_effects
                    .iter()
                    .find(|v| v.id.as_deref() == Some(override_slug))
            {
                variant_overrides.insert(id, variant.effect);
            } else if nodes.contains(&id) {
                // Pathfinder Traveller's Wisdom alternate travel nodes.
                match override_slug {
                    "pathfinder_alternate_generic_attribute_damage" => pf_damage_nodes += 1,
                    "pathfinder_alternate_generic_attribute_defences" => pf_defences_nodes += 1,
                    "pathfinder_alternate_generic_attribute_cost_efficiency" => {
                        pf_cost_eff_nodes += 1;
                    }
                    _ => {}
                }
            }
        }
    }
    let mut custom_modifier_blocks = Vec::new();
    if pf_damage_nodes > 0 || pf_defences_nodes > 0 || pf_cost_eff_nodes > 0 {
        let mut pf_lines = Vec::new();
        if pf_damage_nodes > 0 {
            pf_lines.push(format!("{}% increased Damage", pf_damage_nodes * 5));
        }
        if pf_defences_nodes > 0 {
            pf_lines.push(format!(
                "{}% increased Armour, Evasion and Energy Shield",
                pf_defences_nodes * 5
            ));
        }
        if pf_cost_eff_nodes > 0 {
            pf_lines.push(format!(
                "{}% increased Cost Efficiency",
                pf_cost_eff_nodes * 5
            ));
        }
        custom_modifier_blocks.push(CustomModifierBlock {
            title: "Traveller's Wisdom (WeGame)".into(),
            text: pf_lines.join("\n"),
            enabled: true,
        });
    }
    let game_opt = || Some(Rc::clone(&game));
    let display = game
        .locale_file::<ProfileDisplayTexts>(WEGAME_LOCALE, "display_texts.json")?
        .unwrap_or_default();
    let ProfileNames {
        gems: names,
        all_gems,
        bases,
        monsters,
    } = profile_names(&data, display.scopes);
    let ctx = ItemContext {
        data: Some(&data),
        profile_bases: bases,
        ..ItemContext::new(&game_opt, &translate_line)
    };
    let mut equipped = Vec::new();
    let mut equipment_jewels = Vec::new();
    let mut seen_equipment_jewel_slots = BTreeSet::new();
    let mut flasks = Vec::new();
    let mut limbs = Vec::new();
    let mut tattoo_runes = BTreeMap::new();
    let mut alternate_items = Vec::new();
    let mut third_items = Vec::new();
    let mut item_skill_grants: Vec<ItemSkillGrant> = Vec::new();
    let mut weapon_classes_by_set: BTreeMap<u8, (Option<String>, Option<String>)> = BTreeMap::new();
    for item in file.equipments {
        let Some(target) = classify_equipment_slot(&item) else {
            let inventory_id = text(&item, "inventoryId");
            warnings.insert(DecodedImportWarning::with_target(
                ImportWarningKind::EquipmentSlotOmitted,
                inventory_id.to_owned(),
                format!("Equipment slot omitted: {inventory_id}"),
            ));
            continue;
        };
        if let EquipmentTarget::Tattoo { slot } = target {
            let raw_rune = clean_wegame_text(text(&item, "baseType"));
            let rune_name = ctx.resolve_base(raw_rune.trim(), Some(&item), None);
            if !rune_name.is_empty() && !rune_name.eq_ignore_ascii_case("None") {
                tattoo_runes.insert(slot.to_owned(), rune_name);
            }
            continue;
        }
        let is_active_weapon = match &target {
            EquipmentTarget::Equipped { .. } => true,
            EquipmentTarget::Alternate { .. } => active_weapon_set == 2,
            EquipmentTarget::Third { .. } => active_weapon_set == 3,
            EquipmentTarget::Limb { .. } => true,
            EquipmentTarget::Flask { .. } | EquipmentTarget::Tattoo { .. } => false,
        };
        let mut item_warnings = BTreeSet::new();
        let rendered_text =
            match item_text_structured(&item, &mut item_warnings, &ctx, !is_active_weapon, None) {
                Ok(text) => {
                    warnings.extend(item_warnings);
                    text
                }
                Err(reason) => {
                    let slot_label = match &target {
                        EquipmentTarget::Equipped { pob_slot, .. }
                        | EquipmentTarget::Alternate { pob_slot, .. }
                        | EquipmentTarget::Third { pob_slot, .. }
                        | EquipmentTarget::Limb { pob_slot, .. } => (*pob_slot).to_owned(),
                        EquipmentTarget::Flask { slot } => slot.clone(),
                        EquipmentTarget::Tattoo { slot } => (*slot).to_owned(),
                    };
                    warnings.insert(skipped_item_warning(slot_label, &reason));
                    continue;
                }
            };
        let raw_base = clean_wegame_text(text(&item, "baseType").trim());
        let resolved_base = ctx.resolve_base(raw_base.trim(), Some(&item), None);
        let item_class = data
            .base_items
            .get(&resolved_base)
            .map(|b| b.item_class.clone());
        let item_rarity = rarity(item["frameType"].as_u64().unwrap_or(2));
        let item_source = if item_rarity == "UNIQUE" {
            let unique_name = ctx.canonical(text(&item, "name"));
            if !unique_name.is_empty() && unique_name != resolved_base {
                format!("Item:0:{unique_name}, {resolved_base}")
            } else {
                "Item".into()
            }
        } else {
            "Item".into()
        };
        let grant_meta = match &target {
            EquipmentTarget::Equipped { slot, pob_slot } => Some((
                *pob_slot,
                matches!(*slot, "weapon1" | "weapon2").then_some(1),
                *slot,
            )),
            EquipmentTarget::Alternate { slot, pob_slot } => Some((*pob_slot, Some(2), *slot)),
            EquipmentTarget::Third { slot, pob_slot } => Some((*pob_slot, Some(3), *slot)),
            EquipmentTarget::Limb { pob_slot, .. } => Some((*pob_slot, None, "")),
            EquipmentTarget::Flask { .. } | EquipmentTarget::Tattoo { .. } => None,
        };
        if let Some((pob_slot, weapon_set, slot)) = grant_meta {
            if let Some(set) = weapon_set {
                let entry = weapon_classes_by_set.entry(set).or_default();
                if slot == "weapon1" {
                    entry.0 = item_class.clone();
                } else {
                    entry.1 = item_class.clone();
                }
            }
            let is_offhand = slot == "weapon2";
            for socketed in array(&item, "socketedItems") {
                if socketed["frameType"].as_u64() == Some(4) && socketed["socket"].is_null() {
                    let gname = raw_base_name(socketed);
                    if !gname.is_empty() {
                        item_skill_grants.push(ItemSkillGrant {
                            raw_name: gname,
                            level: property(socketed, 5),
                            pob_slot,
                            weapon_set,
                            source: item_source.clone(),
                            item_class: item_class.clone(),
                            is_offhand,
                            used: false,
                        });
                    }
                }
            }
        }
        let mut push_active_equip = |slot: &str, pob_slot: &str, text: String| {
            equipped.push(DecodedSlotItem {
                slot: slot.into(),
                text,
            });
            collect_equipment_jewels(
                &item,
                pob_slot,
                &ctx,
                &mut equipment_jewels,
                &mut seen_equipment_jewel_slots,
                &mut warnings,
            );
        };
        match target {
            EquipmentTarget::Equipped { slot, pob_slot } => {
                push_active_equip(slot, pob_slot, rendered_text);
            }
            EquipmentTarget::Alternate { slot, .. } if active_weapon_set == 2 => {
                push_active_equip(
                    slot,
                    if slot == "weapon1" {
                        "Weapon 1"
                    } else {
                        "Weapon 2"
                    },
                    rendered_text,
                );
            }
            EquipmentTarget::Alternate { slot, .. } => {
                alternate_items.push(DecodedSlotItem {
                    slot: slot.into(),
                    text: rendered_text,
                });
            }
            EquipmentTarget::Third { slot, .. } if active_weapon_set == 3 => {
                push_active_equip(
                    slot,
                    if slot == "weapon1" {
                        "Weapon 1"
                    } else {
                        "Weapon 2"
                    },
                    rendered_text,
                );
            }
            EquipmentTarget::Third { slot, .. } => {
                third_items.push(DecodedSlotItem {
                    slot: slot.into(),
                    text: rendered_text,
                });
            }
            EquipmentTarget::Limb { slot, pob_slot } => {
                limbs.push(DecodedSlotItem {
                    slot: slot.into(),
                    text: rendered_text,
                });
                collect_equipment_jewels(
                    &item,
                    pob_slot,
                    &ctx,
                    &mut equipment_jewels,
                    &mut seen_equipment_jewel_slots,
                    &mut warnings,
                );
            }
            EquipmentTarget::Flask { slot } => {
                // Keep Flasks active by default for legacy/combat continuity,
                // while defaulting reactive Charms to inactive (matching PoB2
                // and hideout snapshots, preventing active Onslaught/Rite of
                // Passage/Amethyst Charm inflation).
                let active = !slot.starts_with("Charm ");
                flasks.push(DecodedUtilitySlot {
                    slot,
                    text: rendered_text,
                    active,
                });
            }
            EquipmentTarget::Tattoo { .. } => unreachable!(),
        }
    }
    // Sort flasks and charms into canonical slot order (`Flask 1..2`, `Charm 1..6`)
    // so charm-limit deduction always keeps lower-numbered slots first.
    flasks.sort_by_key(|f| {
        let is_charm = f.slot.starts_with("Charm ");
        let num = f
            .slot
            .split_whitespace()
            .last()
            .and_then(|n| n.parse::<u32>().ok())
            .unwrap_or(u32::MAX);
        (is_charm, num)
    });
    // WeGame returns an extra quote-escape layer without outer JSON quotes.
    // Try ordinary JSON first so escaped backslashes in valid JSON stay intact.
    let jewels: Vec<Value> = serde_json::from_slice(file.jewel_data.as_bytes())
        .or_else(|_| serde_json::from_slice(file.jewel_data.replace("\\\"", "\"").as_bytes()))
        .map_err(|e| BuildFileError::Decode(format!("invalid WeGame jewel data: {e}")))?;
    let jewel_slots = game.passive_jewel_slots().ok();
    let mut socket_jewels = Vec::new();
    for entry in jewels {
        let jewel = &entry["jewel"];
        if jewel.is_null() {
            continue;
        }
        let socket = text(&entry, "socket_id");
        // A share names a socket by its tree node id, or `PassiveJewel_<n>` for row n of the game's jewel slot table.
        let node_id = jewel_slots
            .as_ref()
            .and_then(|slots| slots.passive_id_for_wegame_socket(socket))
            .unwrap_or(socket);
        let Some(node) = passive_node_by_id(&data.passive_nodes, node_id) else {
            warnings.insert(DecodedImportWarning::with_target(
                ImportWarningKind::UnknownJewelSocket,
                socket.to_owned(),
                format!("Unknown jewel socket: {socket}"),
            ));
            continue;
        };
        let raw_jewel_name = clean_wegame_text(text(jewel, "name"));
        let base = data
            .base_item_names
            .get(text(jewel, "id"))
            .cloned()
            .unwrap_or_else(|| ctx.resolve_base(raw_jewel_name.trim(), None, None));
        let mut mods: Vec<Value> = Vec::new();
        for group in array(jewel, "mod_descriptions") {
            let mod_type = group["type"].as_u64().unwrap_or(0);
            for val in array(group, "values") {
                let Some(desc) = val.as_str() else {
                    continue;
                };
                let entry = match mod_type {
                    1 => serde_json::json!({"description": desc, "flags": {"fractured": true}}),
                    2 => serde_json::json!({"description": desc, "flags": {"desecrated": true}}),
                    3 => serde_json::json!({"description": desc, "flags": {"crafted": true}}),
                    _ => Value::String(desc.to_owned()),
                };
                mods.push(entry);
            }
        }
        let display_name = text(jewel, "display_name");
        if jewel["rarity"].as_u64() == Some(3)
            && mods.is_empty()
            && (base == "Diamond"
                || display_name.contains("妄想症")
                || display_name.eq_ignore_ascii_case("Megalomaniac"))
        {
            warnings.insert(DecodedImportWarning::plain(
                ImportWarningKind::MegalomaniacModsOmitted,
                "WeGame does not export Megalomaniac jewel notables. Add its allocated notables manually on the Passive Tree page.",
            ));
        }
        if base == "Timeless Jewel"
            || raw_jewel_name.contains("永恒珠宝")
            || raw_jewel_name.contains("永恆珠寶")
        {
            warnings.insert(DecodedImportWarning::plain(
                ImportWarningKind::TimelessJewelReview,
                "WeGame does not export Timeless Jewel conquered notables. Select the conquered notables on the Passive Tree page.",
            ));
        }
        let radius_label = socket
            .strip_prefix("PassiveJewel_")
            .and_then(|row| file.talent_tree.jewel_data.get(row))
            .or_else(|| file.talent_tree.jewel_data.get(socket))
            .and_then(|meta| jewel_radius_label(meta, &data.jewel_radii));
        let item = serde_json::json!({
            "baseType": base,
            "name": display_name,
            "frameType": jewel["rarity"],
            "explicitMods": mods,
        });
        let mut jewel_warnings = BTreeSet::new();
        match item_text_structured(&item, &mut jewel_warnings, &ctx, true, radius_label) {
            Ok(text) => {
                warnings.extend(jewel_warnings);
                socket_jewels.push(DecodedSocketJewel {
                    socket_node: node.skill,
                    timeless_choices: BTreeMap::new(),
                    text,
                });
            }
            Err(reason) => {
                warnings.insert(skipped_item_warning(socket, &reason));
            }
        }
    }
    let resolver = GemResolver {
        names: &names,
        all_gems: &all_gems,
        monsters: &monsters,
        data: Some(&data),
        weapon_classes_by_set: &weapon_classes_by_set,
    };
    let mut groups = Vec::new();
    let mut has_squire = false;
    for skill in file.skills {
        let is_item_granted = text(&skill, "inventoryId").is_empty();
        let matched_grant_idx = if is_item_granted {
            let gname = raw_base_name(&skill);
            let glevel = property(&skill, 5).map(|raw| {
                raw.saturating_sub(support_granted_level_bonus(&skill))
                    .max(1)
            });
            item_skill_grants
                .iter()
                .position(|g| !g.used && g.raw_name == gname && g.level == glevel)
                .or_else(|| {
                    item_skill_grants
                        .iter()
                        .position(|g| !g.used && g.raw_name == gname)
                })
        } else {
            None
        };
        if let Some(idx) = matched_grant_idx {
            item_skill_grants[idx].used = true;
        }
        let grant_ref = matched_grant_idx.map(|idx| &item_skill_grants[idx]);
        let Some(active) = gem(&skill, &resolver, grant_ref, &mut warnings) else {
            continue;
        };
        if active.skill_id == "SquireCompanionPlayer" {
            has_squire = true;
        }
        let active_id = (!active.skill_id.is_empty()).then(|| active.skill_id.clone());
        let mut gems = vec![active];
        for support in array(&skill, "socketedItems") {
            if let Some(gem) = gem(support, &resolver, None, &mut warnings) {
                gems.push(gem);
            }
        }
        let default_attack_set = if text(&skill, "inventoryId") == "DefaultAttackSkills" {
            skill["x"]
                .as_u64()
                .filter(|&x| x <= 2)
                .map(|x| (x + 1) as u8)
        } else {
            None
        };
        let group_source = grant_ref
            .map(|g| g.source.clone())
            .or_else(|| default_attack_set.map(|_| "Item".to_owned()));
        groups.push(DecodedSocketGroup {
            include_in_full_dps: false,
            group_count: None,
            main_active_skill: None,
            weapon_set: grant_ref.and_then(|g| g.weapon_set).or(default_attack_set),
            weapon_set_mask: None,
            slot: grant_ref.map(|g| g.pob_slot.to_owned()),
            // A linked skill must not become the main skill when the
            // host cannot be identified. Keep the whole group editable.
            enabled: active_id.is_some(),
            source: group_source,
            active_skill_id: active_id,
            gems,
        });
    }
    // PoE2 1.0 reports campaign quest rewards as passive node hashes instead of
    // lines in `quest_stats` (which now carries only the Broken Boss Faces counter).
    let mut quest_wegame_lines: Vec<String> = file
        .talent_tree
        .quest_stats
        .iter()
        .map(|s| ctx.canonical(s))
        .collect();
    let has_quest_stat_rewards = quest_wegame_lines.iter().any(|line| {
        let trimmed = line.trim();
        !trimmed.is_empty()
            && !trimmed.contains("Broken Boss Faces")
            && !trimmed.contains("毁面首领")
    });
    let mut config_inputs = BTreeMap::new();
    if !has_quest_stat_rewards && !quest_passives.is_empty() {
        default_quest_stat_reward_texts(|key| {
            let present = FIXED_QUEST_PASSIVES
                .iter()
                .find(|&&(_, k)| k == key)
                .is_some_and(|&(id, _)| quest_passives.contains(&id));
            config_inputs.insert(key.to_string(), Value::Bool(present));
            Some(present)
        });
        for &(id, boon_lines) in LOGBOOK_BOON_PASSIVES {
            if quest_passives.contains(&id) {
                quest_wegame_lines.extend(boon_lines.iter().map(|s| (*s).to_owned()));
            }
        }
        let mut unresolved_choice_quests = false;
        for &id in CHOICE_QUEST_PASSIVES {
            if !quest_passives.contains(&id) {
                continue;
            }
            if let Some(override_node) = quest_overrides.get(&id)
                && let Some((key, value)) = resolve_wegame_choice_quest(id, override_node, &ctx)
            {
                config_inputs.insert(key.to_string(), Value::String(value.to_string()));
            } else {
                unresolved_choice_quests = true;
            }
        }
        if unresolved_choice_quests {
            warnings.insert(DecodedImportWarning::plain(
                ImportWarningKind::ChoiceQuestsOmitted,
                "WeGame does not report which multi-choice campaign quest rewards were chosen. Select them on the Config page.",
            ));
        }
    } else {
        // Legacy pre-1.0 shares supply explicit quest reward lines in `quest_stats`.
        default_quest_stat_reward_texts(|key| {
            config_inputs.insert(key.to_string(), Value::Bool(false));
            Some(false)
        });
    }
    config_inputs.insert(
        "questWeGame".into(),
        Value::String(quest_wegame_lines.join("\n")),
    );
    let has_third_set =
        active_weapon_set == 3 || !third_items.is_empty() || !third_exclusive_nodes.is_empty();
    warnings.insert(DecodedImportWarning::plain(
        ImportWarningKind::CheckSetup,
        "Check the main skill, combat configuration and resistance penalty before comparing upgrades.",
    ));
    if active_weapon_set != 1
        || !alternate_items.is_empty()
        || !exclusive_nodes[1].is_empty()
        || has_third_set
    {
        warnings.insert(DecodedImportWarning::plain(
            ImportWarningKind::WeaponSetBindings,
            "WeGame does not provide skill weapon-set bindings. Assign them on the Skills page.",
        ));
    }
    if has_squire {
        warnings.insert(DecodedImportWarning::plain(
            ImportWarningKind::SquireEquipmentOmitted,
            "WeGame does not provide Summon Squire's equipment. Equip Squire gear on the Items page.",
        ));
    }
    let import_warnings: Vec<DecodedImportWarning> = warnings.into_iter().collect();
    let note_lines: BTreeSet<&str> = import_warnings.iter().map(|w| w.message.as_str()).collect();
    let notes = format!(
        "WeGame import\n{}",
        note_lines
            .into_iter()
            .map(|s| format!("[import] {s}"))
            .collect::<Vec<_>>()
            .join("\n")
    );
    Ok(DecodedBuild {
        party: Default::default(),
        config_sets: vec![DecodedNamedSet {
            id: 1,
            title: "Default".into(),
        }],
        active_config_set: 1,
        skill_sets: vec![DecodedNamedSet {
            id: 1,
            title: "Default".into(),
        }],
        active_skill_set: 1,
        weapon_swap: Some(DecodedWeaponSwap {
            active: active_weapon_set,
            alternate_items,
            third_items: has_third_set.then_some(third_items),
            exclusive_nodes,
            third_exclusive_nodes: has_third_set.then_some(third_exclusive_nodes),
        }),
        character,
        tree: DecodedTree {
            allocated_nodes: nodes.into_iter().collect(),
            tree_version: None,
            attribute_choices: choices,
            variant_overrides,
        },
        items: DecodedItems {
            equipped,
            jewels: Vec::new(),
            socket_jewels,
            equipment_jewels,
            flasks,
            limbs,
            squire_items: Vec::new(),
            tattoo_runes,
        },
        socket_groups: groups,
        main_socket_group: None,
        config_inputs,
        custom_modifier_blocks,
        notes: Some(notes),
        loadouts: vec![DecodedLoadout {
            name: "Default".into(),
            tree: 1,
            item: None,
            skill: None,
            config: None,
        }],
        active_loadout: Some(0),
        planner_source: None,
        beast_companion: None,
        import_warnings,
    })
}

fn passive_node_by_id<'a>(
    nodes: &'a std::collections::HashMap<u32, pobr_data::catalog::PassiveNodeDef>,
    node_id: &str,
) -> Option<&'a pobr_data::catalog::PassiveNodeDef> {
    nodes
        .values()
        .filter(|n| n.id == node_id)
        .min_by_key(|n| n.skill)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn profile_joins_only_current_gems_and_keeps_ambiguous_names_unresolved() {
        let mut data = BuildData::empty();
        for (id, name, effect, support) in [
            ("sword", "Slash", "SlashPlayer", false),
            ("unique", "Slash", "UniqueSlashPlayer", false),
            ("support", "Support", "SupportPlayer", true),
            ("renamed", "New", "NewPlayer", false),
            ("other", "Other", "OtherPlayer", false),
        ] {
            data.base_item_names.insert(id.into(), name.into());
            data.skill_gems.insert(
                id.into(),
                serde_json::from_value(json!({
                    "id": id, "granted_effect_id": effect, "is_support": support,
                    "min_level_req": 1, "str_pct": 0, "dex_pct": 0, "int_pct": 0,
                }))
                .unwrap(),
            );
        }
        let scopes: ProfileScopes = serde_json::from_value(json!({"BaseItemTypes.Name": {
            "sword": ["Slash", "挥砍"], "unique": ["Slash", "挥砍"],
            "support": ["Support", "挥砍"], "renamed": ["Old", "过时"],
            "other": ["Other", null]
        }}))
        .unwrap();
        let names = profile_names(&data, scopes);
        for (name, support, effect) in [
            ("挥砍", false, "SlashPlayer"),
            ("挥砍", true, "SupportPlayer"),
            ("New", false, "NewPlayer"),
        ] {
            assert_eq!(
                names.gems[&(name.into(), support)],
                BTreeSet::from([effect.to_owned()])
            );
        }
        assert!(!names.gems.contains_key(&("过时".into(), false)));

        assert!(!names.gems.contains_key(&("旧译".into(), false)));

        let scopes = serde_json::from_value(json!({"BaseItemTypes.Name": {
            "sword": ["Slash", "重名"], "other": ["Other", "重名"]
        }}))
        .unwrap();
        let names = profile_names(&data, scopes);
        let empty_weapons = BTreeMap::new();
        let resolver = GemResolver {
            names: &names.gems,
            all_gems: &names.all_gems,
            monsters: &names.monsters,
            data: None,
            weapon_classes_by_set: &empty_weapons,
        };
        let mut warnings = BTreeSet::new();
        let unresolved = gem(&json!({"baseType":"重名"}), &resolver, None, &mut warnings).unwrap();
        assert!(unresolved.skill_id.is_empty());
        assert_eq!(unresolved.name_spec.as_deref(), Some("重名"));
        assert!(warnings.contains(&DecodedImportWarning::with_target(
            ImportWarningKind::UnknownGem,
            "重名",
            "Unknown or ambiguous gem: 重名",
        )));
    }

    #[test]
    fn profile_weapon_names_resolve_only_unambiguous_current_bases() {
        let mut data = BuildData::empty();
        for (id, name) in [("a", "Longsword"), ("b", "Sword"), ("c", "Scimitar")] {
            data.base_item_names.insert(id.into(), name.into());
        }
        let scopes = serde_json::from_value(json!({"BaseItemTypes.Name": {
            "a": ["Longsword", "长剑"], "b": ["Sword", "剑"], "c": ["Scimitar", "剑"]
        }}))
        .unwrap();
        let ctx = ItemContext {
            profile_bases: profile_names(&data, scopes).bases,
            ..ItemContext::new(&|| None, &|_| Some("Legacy Sword".into()))
        };
        let mut warnings = BTreeSet::new();
        let mut weapon =
            |name| item_text(&json!({"baseType":name,"frameType":0}), &mut warnings, &ctx).unwrap();
        assert!(weapon("长剑").contains("\nLongsword\n"));
        assert!(weapon("旧剑").contains("\nLegacy Sword\n"));
        assert!(weapon("剑").contains("\n剑\n"));
        assert!(warnings.contains("Ambiguous item base: 剑"));
    }

    #[test]
    fn keyword_markup_and_roll_ranges_keep_actual_values() {
        assert_eq!(
            clean_wegame_text("[Attack|攻击]附加 4 - 9 [Physical|物理]伤害"),
            "攻击附加 4 - 9 物理伤害"
        );
        assert_eq!(
            clean_wegame_text("速度提高 4 (4-8)% (local)"),
            "速度提高 4% (local)"
        );
    }

    #[test]
    fn item_text_rejects_blank_or_unparseable_base_without_leaking_warnings() {
        let ctx = ItemContext::new(&|| None, &|_| None);
        for item in [
            json!({"frameType": 2}),
            json!({"baseType": "   ", "typeLine": "\t", "frameType": 0}),
            json!({
                "baseType": "--------",
                "frameType": 0,
                "runeMods": ["[ShamanOnlyMods|羁绊]： +20 生命上限"]
            }),
        ] {
            let mut warnings = BTreeSet::new();
            assert!(
                item_text(&item, &mut warnings, &ctx).is_err(),
                "expected error for {item}"
            );
            assert!(
                warnings.is_empty(),
                "failed item should not leak sub-warnings: {warnings:?}"
            );
        }
    }

    #[test]
    fn equipment_jewel_collector_indexes_only_jewel_sockets_and_isolates_bad_jewels() {
        let ctx = ItemContext::new(&|| None, &|_| None);
        let item = json!({
            "baseType": "Wrapped Gloves",
            "frameType": 2,
            "sockets": [
                {"type": "rune"},
                {"type": "jewel"},
                {"type": "jewel"},
                {"type": "jewel"}
            ],
            "socketedItems": [
                {"socket": 0, "baseType": "Perfect Body Rune"},
                {"socket": 1, "baseType": "Emerald", "name": "Test Jewel", "frameType": 2, "explicitMods": ["+10 to Dexterity"]},
                {"socket": 3, "frameType": 2}
            ]
        });
        let mut jewels = Vec::new();
        let mut seen = BTreeSet::new();
        let mut warnings = BTreeSet::new();
        collect_equipment_jewels(&item, "Gloves", &ctx, &mut jewels, &mut seen, &mut warnings);
        assert_eq!(jewels.len(), 1);
        assert_eq!(jewels[0].slot, "Gloves Jewel Socket 1");
        assert!(jewels[0].text.contains("Emerald"));
        assert!(jewels[0].text.contains("+10 to Dexterity"));
        assert_eq!(warnings.len(), 1);
        let warning = warnings.iter().next().unwrap();
        assert_eq!(warning.kind, ImportWarningKind::SkippedItem);
        assert_eq!(warning.target.as_deref(), Some("Gloves Jewel Socket 3"));

        // Re-collecting the same parent slot must skip the duplicate safely.
        collect_equipment_jewels(&item, "Gloves", &ctx, &mut jewels, &mut seen, &mut warnings);
        assert_eq!(jewels.len(), 1);
        assert!(warnings.iter().any(|w| {
            w.kind == ImportWarningKind::SkippedItem
                && w.target.as_deref() == Some("Gloves Jewel Socket 1")
                && w.message.contains("duplicate")
        }));
    }

    #[test]
    fn passive_node_by_id_picks_lowest_skill_deterministically() {
        let mut nodes = std::collections::HashMap::new();
        for skill in [700u32, 110, 420] {
            let def: pobr_data::catalog::PassiveNodeDef = serde_json::from_value(json!({
                "skill": skill,
                "id": "jewel_socket_shared",
                "kind": "jewel_socket",
            }))
            .unwrap();
            nodes.insert(skill, def);
        }
        let picked = passive_node_by_id(&nodes, "jewel_socket_shared").expect("node");
        assert_eq!(picked.skill, 110);
        assert!(passive_node_by_id(&nodes, "missing").is_none());
    }

    #[test]
    fn resolve_wegame_choice_quest_decodes_all_seven_choice_nodes() {
        let ctx = ItemContext::new(&|| None, &|_| None);
        let cases = [
            (
                7855u32,
                json!({"id": "QuestFlagRewardPassiveTattoo3_2Used_", "stats": ["[Resistances|火焰抗性] +5%"]}),
                "questAct 4Halls Of The DeadNgamahu's Test",
                "+5% to Fire Resistance",
            ),
            (
                7855,
                json!({"id": "other", "stats": ["+5 [Strength|力量]"]}),
                "questAct 4Halls Of The DeadNgamahu's Test",
                "+5 to Strength",
            ),
            (
                61559,
                json!({"id": "QuestFlagRewardPassiveTattoo2_2Used", "stats": ["[Resistances|冰霜抗性] +5%"]}),
                "questAct 4Halls Of The DeadTasalio's Test",
                "+5% to Cold Resistance",
            ),
            (
                30762,
                json!({"id": "QuestFlagRewardPassiveTattoo1_2Used", "stats": ["[Resistances|闪电抗性] +5%"]}),
                "questAct 4Halls Of The DeadTawhoa's Test",
                "+5% to Lightning Resistance",
            ),
            (
                52660,
                json!({"id": "QuestFlagRewardPassiveSnakeLadyPotionUsed1", "stats": ["25% increased Stun Threshold"]}),
                "questAct 3Venom CryptsVenom Draught",
                "25% increased Stun Threshold",
            ),
            (
                61963,
                json!({"id": "QuestFlagRewardPassiveAct4KaomTotemUsed", "stats": ["全局护甲、闪避和[EnergyShield|能量护盾]提高 30%"]}),
                "questAct 4Eye of HinekoraTribal Medicine",
                "30% increased Global Armour, Evasion and Energy Shield",
            ),
            (
                22820,
                json!({"id": "QuestFlagRewardPassiveMedallionHyenaActive", "stats": ["30% increased Charm Effect Duration", "+1 Charm Slot"]}),
                "questAct 2Valley of the TitansMedallion",
                "30% increased Charm Effect Duration\n\t+1 Charm Slot",
            ),
            (
                64768,
                json!({"id": "QuestFlagRewardPassiveJusticeScaleActive1_", "stats": ["30% increased Life Recovery from Flasks"]}),
                "questAct 4Abandoned PrisonGoddess of Justice",
                "30% increased Life Recovery from Flasks",
            ),
        ];
        for (node_id, override_node, expected_key, expected_value) in cases {
            assert_eq!(
                resolve_wegame_choice_quest(node_id, &override_node, &ctx),
                Some((expected_key, expected_value)),
                "node {node_id}"
            );
        }
        assert_eq!(
            resolve_wegame_choice_quest(61963, &json!({"id": "unknown", "stats": []}), &ctx),
            None
        );
    }
}
