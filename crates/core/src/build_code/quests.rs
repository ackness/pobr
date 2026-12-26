//! PoB2 campaign inputs use English config keys and modifier text in every locale.
use super::{BTreeSet, BuildSpec, UnsupLog, UnsupportedEntry, XmlNode};

pub(crate) const FIXED: &[(u32, &str)] = &[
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

type Choice = (u32, &'static str, &'static [(u32, &'static str)]);
const CHOICES: &[Choice] = &[
    (
        22820,
        "questAct 2Valley of the TitansMedallion",
        &[
            (59392, "30% increased Charm Charges Gained +1 Charm Slot"),
            (53229, "30% increased Charm Effect Duration +1 Charm Slot"),
        ],
    ),
    (
        52660,
        "questAct 3Venom CryptsVenom Draught",
        &[
            (51539, "25% increased Stun Threshold"),
            (1322, "30% increased Elemental Ailment Threshold"),
            (23584, "25% increased Mana Regeneration Rate"),
        ],
    ),
    (
        61963,
        "questAct 4Eye of HinekoraTribal Medicine",
        &[
            (
                53541,
                "30% increased Global Armour, Evasion and Energy Shield",
            ),
            (
                28333,
                "+15% of Armour also applies to Elemental Damage Gain Deflection Rating equal to 12% of Evasion Rating 12% faster start of Energy Shield Recharge",
            ),
        ],
    ),
    (
        30762,
        "questAct 4Halls Of The DeadTawhoa's Test",
        &[
            (27836, "+5 to Dexterity"),
            (24890, "+5% to Lightning Resistance"),
        ],
    ),
    (
        61559,
        "questAct 4Halls Of The DeadTasalio's Test",
        &[
            (29191, "+5 to Intelligence"),
            (37405, "+5% to Cold Resistance"),
        ],
    ),
    (
        7855,
        "questAct 4Halls Of The DeadNgamahu's Test",
        &[(28411, "+5 to Strength"), (47471, "+5% to Fire Resistance")],
    ),
    (
        64768,
        "questAct 4Abandoned PrisonGoddess of Justice",
        &[
            (37114, "30% increased Life Recovery from Flasks"),
            (57480, "30% increased Mana Recovery from Flasks"),
        ],
    ),
];

fn is_reward(id: u32) -> bool {
    matches!(id, 44745 | 7753 | 57906)
        || FIXED.iter().any(|r| r.0 == id)
        || CHOICES.iter().any(|r| r.0 == id)
}

fn choice(name: &str, lines: &[&str]) -> Option<(u32, u32)> {
    let &(id, _, options) = CHOICES.iter().find(|r| r.1 == name)?;
    let value = lines
        .iter()
        .flat_map(|s| s.split_whitespace())
        .collect::<Vec<_>>()
        .join(" ");
    let &(effect, _) = options
        .iter()
        .find(|(_, text)| text.eq_ignore_ascii_case(&value))?;
    Some((id, effect))
}

pub(super) fn import(
    cfg: &XmlNode<'_>,
    build: &mut BuildSpec,
    mut defaults: bool,
    native: bool,
    duplicates: &BTreeSet<String>,
    unsup: &mut Vec<UnsupportedEntry>,
) -> Vec<String> {
    let graph_rewards = build.allocated_passives.iter().copied().any(is_reward);
    let mut explicit = BTreeSet::new();
    let mut remaining = Vec::new();
    for input in cfg.children("Input") {
        let Some(name) = input.attr("name").filter(|n| n.starts_with("quest")) else {
            continue;
        };
        defaults = true;
        if duplicates.contains(name) {
            continue;
        }
        let fixed = FIXED.iter().find(|r| r.1 == name);
        if let Some(&(id, _)) = fixed {
            explicit.insert(id);
        }
        let (id, effect) = if let Some(raw) = input.attr("string") {
            let lines: Vec<_> = raw
                .lines()
                .flat_map(|s| s.split("  "))
                .map(str::trim)
                .filter(|s| {
                    !s.is_empty() && !s.eq_ignore_ascii_case("none") && !s.starts_with("--------")
                })
                .collect();
            let Some((id, effect)) = choice(name, &lines) else {
                // Leave unmatched lines to the normal clipboard decoder and its coverage diagnostics.
                remaining.extend(lines.into_iter().map(str::to_owned));
                continue;
            };
            (id, Some(effect))
        } else if let Some(&(id, _)) = fixed
            && let Some(value @ ("true" | "false")) = input.attr("boolean")
        {
            (id, (value == "true").then_some(id))
        } else {
            unsup.log0(format!("config_quest:{name}"), name, "invalid_config_input");
            continue;
        };
        if native {
            continue;
        }
        build.passive_variant_overrides.retain(|&(n, _)| n != id);
        if let Some(effect) = effect {
            if !build.allocated_passives.contains(&id) {
                build.allocated_passives.push(id);
            }
            if effect != id {
                build.passive_variant_overrides.push((id, effect));
            }
        } else {
            build.allocated_passives.retain(|&n| n != id);
        }
    }
    // PoB2 omits checked boxes. Bare XML fragments and native documents provide no such defaults.
    if defaults && !native && !graph_rewards {
        for &(id, key) in FIXED {
            if !explicit.contains(&id) && !duplicates.contains(key) {
                build.allocated_passives.push(id);
            }
        }
    }
    remaining
}
