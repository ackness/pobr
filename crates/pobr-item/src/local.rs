//! Local item modifier text, independent of equipment slots and engine rules.

use pobr_data::constants::DamageType;
use pobr_data::item::Item;
use pobr_data::modifier::ModType;

/// The first character [`clean_item_text`] keeps: the first one outside `{...}` that is
/// not whitespace. A reader that only accepts lines whose cleaned form starts a certain
/// way can rule most lines out from this alone, without building the cleaned copy.
pub fn first_kept_char(text: &str) -> Option<char> {
    untagged_chars(text).find(|c| !c.is_whitespace())
}

fn untagged_chars(text: &str) -> impl Iterator<Item = char> {
    let mut depth = 0u32;
    text.chars().filter(move |&c| match c {
        '{' => {
            depth += 1;
            false
        }
        '}' => {
            depth = depth.saturating_sub(1);
            false
        }
        _ => depth == 0,
    })
}

/// Whether `text` contains `needle` ignoring ASCII case. `needle` must be ASCII
/// lowercase. Allocation-free, for ruling a line out before it is cleaned and lowercased.
pub fn contains_ascii_ci(text: &str, needle: &str) -> bool {
    let needle = needle.as_bytes();
    let Some((&first, rest)) = needle.split_first() else {
        return true;
    };
    let haystack = text.as_bytes();
    // Stop where the rest of the needle can no longer fit.
    let Some(last_start) = haystack.len().checked_sub(needle.len()) else {
        return false;
    };
    // Most positions fail on the first byte, so test that alone before comparing
    // the remainder; scanning every window was the cost of the pre-checks.
    haystack[..=last_start]
        .iter()
        .enumerate()
        .any(|(at, byte)| {
            byte.to_ascii_lowercase() == first
                && haystack[at + 1..at + needle.len()].eq_ignore_ascii_case(rest)
        })
}

/// Strips PoB item mod `{tag}` markers (e.g. `{desecrated}{enchant}`), returning the
/// untagged lowercase text.
pub fn clean_item_text(text: &str) -> String {
    if !text.contains(['{', '}']) {
        return text.trim().to_lowercase();
    }
    let mut out = String::with_capacity(text.len());
    out.extend(untagged_chars(text));
    out.trim().to_lowercase()
}

/// Iterates an item's mod texts (implicit + explicit + enchant).
pub fn weapon_mod_texts(item: &Item) -> impl Iterator<Item = &String> {
    item.implicit_texts
        .iter()
        .chain(item.modifier_texts.iter())
        .chain(item.enchant_texts.iter())
}

/// The value of a line that is exactly "N% increased <stat>", negative for
/// "N% reduced <stat>": the game words a negative value of the same stat that
/// way (the mace prefix `AbyssModAllMacesKurgalPrefixIncreasedPhysicalDamageReducedAttackSpeed`
/// has `local_attack_speed_+%` = -15, "15% reduced Attack Speed"). `clean` is
/// the line as [`clean_item_text`] returns it and `stat` the stat's name in the
/// same lowercase form, e.g. `attack speed`.
pub fn local_percent(clean: &str, stat: &str) -> Option<f64> {
    let head = clean.strip_suffix(stat)?;
    [("% increased ", 1.0), ("% reduced ", -1.0)]
        .into_iter()
        .find_map(|(wording, sign)| {
            let value = crate::parse_finite_f64(head.strip_suffix(wording)?.trim())?;
            Some(value * sign)
        })
}

/// Sum of the weapon's local "N% increased Physical Damage" ("reduced" counts
/// negative).
pub fn weapon_local_phys_inc(item: &Item) -> f64 {
    weapon_mod_texts(item)
        .filter_map(|t| local_percent(&clean_item_text(t), "physical damage"))
        .sum()
}

/// Sum of the weapon's local "N% increased Attack Speed" (no condition suffix;
/// "reduced" counts negative).
pub fn weapon_local_attack_speed(item: &Item) -> f64 {
    weapon_mod_texts(item)
        .filter_map(|t| local_percent(&clean_item_text(t), "attack speed"))
        .sum()
}

/// A weapon's own reload speed, in percent: the game's `local_reload_speed_+%`,
/// which reads "N% increased Reload Speed" or "N% reduced Reload Speed" on a
/// crossbow (The Last Lament's "42% reduced Reload Speed").
pub fn parse_local_reload_speed(clean: &str) -> Option<f64> {
    local_percent(clean, "reload speed")
}

/// A shield's own Block chance line, local to the item like its base Block
/// chance: "+N% to Block chance" (`local_additional_block_chance_%`, BASE) or
/// "N% increased Block chance" (`local_block_chance_+%`, INC, "reduced"
/// negative). `clean` is the line as [`clean_item_text`] returns it.
pub fn parse_local_block_chance(clean: &str) -> Option<(ModType, f64)> {
    if let Some(increased) = local_percent(clean, "block chance") {
        return Some((ModType::Inc, increased));
    }
    let added = clean.strip_suffix("% to block chance")?;
    let value = crate::parse_finite_f64(added.trim().trim_start_matches('+'))?;
    Some((ModType::Base, value))
}

/// Sum of the weapon's own reload speed lines (see [`parse_local_reload_speed`]).
pub fn weapon_local_reload_speed(item: &Item) -> f64 {
    weapon_mod_texts(item)
        .filter_map(|text| parse_local_reload_speed(&clean_item_text(text)))
        .sum()
}

/// Bare weapon critical chance is local (Item.lua `calcLocal("CritChance")`).
/// Exact numeric forms leave global, attack/spell-specific and conditional
/// modifiers in the global pipeline. Shared by weapon base assembly and stripping.
pub fn parse_weapon_local_crit(text: &str) -> Option<(ModType, f64)> {
    let clean = clean_item_text(text);
    if let Some(rest) = clean
        .strip_prefix("this weapon's critical hit chance is ")
        .or_else(|| clean.strip_prefix("this weapon's critical strike chance is "))
        && let Some(number) = rest.strip_suffix('%')
        && let Some(value) = crate::parse_finite_f64(number.trim())
    {
        return Some((ModType::Override, value));
    }
    let prefix = clean
        .strip_suffix("critical hit chance")
        .or_else(|| clean.strip_suffix("critical strike chance"))?;
    for (suffix, kind, sign) in [
        ("% increased ", ModType::Inc, 1.0),
        ("% reduced ", ModType::Inc, -1.0),
        ("% to ", ModType::Base, 1.0),
        ("% ", ModType::Base, 1.0),
    ] {
        if let Some(number) = prefix.strip_suffix(suffix)
            && let Some(value) = crate::parse_finite_f64(number.trim())
        {
            return Some((kind, value * sign));
        }
    }
    None
}

/// Whether the weapon carries "No Physical Damage", which zeroes its local physical hit range.
pub fn weapon_has_no_physical_damage(item: &Item) -> bool {
    weapon_mod_texts(item).any(|t| clean_item_text(t) == "no physical damage")
}

/// Range sum of "Adds N to M Physical Damage" (local mod) on the weapon.
pub fn weapon_local_phys_adds(item: &Item) -> (f64, f64) {
    weapon_local_added_damage(item, DamageType::Physical)
}

/// Parses "adds N to M physical damage" → (N, M). Returns `None` for any other form.
pub fn parse_adds_physical(clean: &str) -> Option<(f64, f64)> {
    parse_added_damage_of_type(clean, DamageType::Physical)
}

/// Parses `adds N to M <suffix>` in cleaned text. `suffix` has no leading
/// space. Pass a bare damage suffix to exclude lines with an attack scope.
pub fn parse_adds_with_suffix(clean: &str, suffix: &str) -> Option<(f64, f64)> {
    let body = clean.strip_circumfix("adds ", suffix)?.strip_suffix(' ')?;
    let (lo, hi) = body.split_once(" to ")?;
    Some((
        crate::parse_finite_f64(lo.trim())?,
        crate::parse_finite_f64(hi.trim())?,
    ))
}

const DAMAGE_SUFFIXES: [(DamageType, &str); 5] = [
    (DamageType::Physical, "physical damage"),
    (DamageType::Fire, "fire damage"),
    (DamageType::Cold, "cold damage"),
    (DamageType::Lightning, "lightning damage"),
    (DamageType::Chaos, "chaos damage"),
];

fn parse_added_damage_of_type(clean: &str, kind: DamageType) -> Option<(f64, f64)> {
    let (_, suffix) = DAMAGE_SUFFIXES.iter().find(|(ty, _)| *ty == kind)?;
    parse_adds_with_suffix(clean, suffix)
}

/// Parses a bare `Adds N to M <type> Damage` line. Only the exact bare form
/// can refer to the weapon itself; the caller checks the source item and slot.
pub fn parse_bare_added_damage(clean: &str) -> Option<(DamageType, f64, f64)> {
    DAMAGE_SUFFIXES.into_iter().find_map(|(kind, suffix)| {
        let (min, max) = parse_adds_with_suffix(clean, suffix)?;
        Some((kind, min, max))
    })
}

/// Sum of a weapon's own bare added damage of one type (before any scaling).
pub fn weapon_local_added_damage(item: &Item, kind: DamageType) -> (f64, f64) {
    weapon_mod_texts(item)
        .filter_map(|text| parse_added_damage_of_type(&clean_item_text(text), kind))
        .fold((0.0, 0.0), |(min, max), (lo, hi)| (min + lo, max + hi))
}

/// Whether a mod text is a weapon-local mod (matches the `local_mods.weapon` rules).
/// A "N% reduced" line is the same local stat as the "N% increased" line its
/// rule names, with a negative value (see [`local_percent`]). A numeric
/// prefix is required: "Allies in your Presence have N% increased Attack
/// Speed" belongs to allies, not the weapon's local attack rate.
pub fn is_weapon_local_mod(
    text: &str,
    rules: &pobr_data::catalog::local_mods::WeaponLocalModsDef,
) -> bool {
    let clean = clean_item_text(text);
    if clean == "no physical damage" {
        return true;
    }
    let as_increased = clean.replacen("% reduced ", "% increased ", 1);
    rules.increased_suffixes.iter().any(|suffix| {
        [&clean, &as_increased].into_iter().any(|text| {
            text.strip_suffix(suffix.as_str())
                .is_some_and(|number| crate::parse_finite_f64(number.trim()).is_some())
        })
    }) || rules
        .adds_damage_suffixes
        .iter()
        .any(|s| parse_adds_with_suffix(&clean, s).is_some())
}

/// Parses an armour item's **local** "N% increased/reduced <combination of
/// Armour/Evasion/Energy Shield>" → `[armour, evasion, es]` (reductions are negative).
/// Returns `None` for global, conditional or non-defence terms.
pub fn parse_local_defence_inc(clean: &str) -> Option<[f64; 3]> {
    let (_, rest) = clean.split_once("% ")?;
    let (_, rest) = rest.split_once(' ')?;
    let pct = local_percent(clean, rest)?;
    let normalized = rest.replace(" rating", "").replace(" and ", ", ");
    let mut out = [0.0; 3];
    for part in normalized.split(", ") {
        match part.trim() {
            "armour" => out[0] = pct,
            "evasion" => out[1] = pct,
            "energy shield" | "maximum energy shield" => out[2] = pct,
            _ => return None, // Contains a non-defence term → not a pure local defence boost
        }
    }
    Some(out)
}

/// Parses an armour item's **local** "+N to <Armour/Evasion Rating/maximum Energy
/// Shield>" → `[armour, evasion, es]`.
pub fn parse_local_defence_flat(clean: &str) -> Option<[f64; 3]> {
    let (num, rest) = clean.strip_prefix('+')?.split_once(" to ")?;
    let n = crate::parse_finite_f64(num.trim())?;
    let mut out = [0.0; 3];
    match rest.replace(" rating", "").trim() {
        "armour" => out[0] = n,
        "evasion" => out[1] = n,
        "energy shield" | "maximum energy shield" => out[2] = n,
        _ => return None,
    }
    Some(out)
}

/// A local Runic Ward increase, in percent: the game's `local_ward_+%`, which
/// reads "N% increased Runic Ward" and scales the Runic Ward of the item it is
/// on. "N% increased maximum Runic Ward" is `maximum_ward_+%`, a modifier to
/// the character's total, and is not matched.
pub fn parse_local_ward_inc(clean: &str) -> Option<f64> {
    local_percent(clean, "runic ward")
}

/// A local Runic Ward base, the game's `local_ward`: "+N to maximum Runic
/// Ward" among an armour piece's own modifiers is part of that item's Runic
/// Ward, scaled by its local increases and quality (The Brass Dome's
/// implicit). The same text elsewhere, a socketed alloy's or a weapon's, is
/// `base_maximum_ward`, a modifier to the character's.
pub fn parse_local_ward_flat(clean: &str) -> Option<f64> {
    let number = clean.strip_suffix(" to maximum runic ward")?;
    crate::parse_finite_f64(number.trim().trim_start_matches('+'))
}

/// Sum of the local Runic Ward bases among the item's own modifiers
/// (implicit and explicit; what is socketed in it is the character's).
pub fn item_local_ward_flat(item: &Item) -> f64 {
    item.implicit_texts
        .iter()
        .chain(item.modifier_texts.iter())
        .filter_map(|text| parse_local_ward_flat(&clean_item_text(text)))
        .sum()
}

/// Sum of the local Runic Ward increases on the item.
pub fn item_local_ward_inc(item: &Item) -> f64 {
    weapon_mod_texts(item)
        .filter_map(|text| parse_local_ward_inc(&clean_item_text(text)))
        .sum()
}

/// A bare local Spirit modifier. Longer stat names (e.g. "spirit reservation
/// efficiency") do not match. This recognizes text; the caller decides which
/// items can have local Spirit modifiers.
pub fn parse_local_spirit(clean: &str) -> Option<(ModType, f64)> {
    if let Some(value) = local_percent(clean, "spirit") {
        return Some((ModType::Inc, value));
    }
    let value = crate::parse_finite_f64(clean.strip_circumfix('+', " to spirit")?.trim())?;
    Some((ModType::Base, value))
}

/// Whether a cleaned mod line is a bare local Spirit modifier.
pub fn is_local_spirit_mod(clean: &str) -> bool {
    parse_local_spirit(clean).is_some()
}

/// Sum of "has +N to <armour/evasion rating/maximum energy shield> per [M] player level(s)" on the item
/// expressed as a per-level rate (used to detect per-level defence items).
pub fn item_per_level_defence(item: &Item) -> [f64; 3] {
    let mut total = [0.0; 3];
    for t in weapon_mod_texts(item) {
        if let Some((per, step)) = parse_has_per_level_defence_step(&clean_item_text(t)) {
            let denom = f64::from(step);
            for i in 0..3 {
                total[i] += per[i] / denom;
            }
        }
    }
    total
}

/// Local flat `[armour, evasion, energy_shield]` contributed by
/// "has +N to <defence> per [M] player level(s)" lines at `level`.
/// Multi-level intervals (e.g. `per 2 player levels` on Fists of Stone) grant
/// integer steps `floor(level / step) * value`.
pub fn item_per_level_defence_at_level(item: &Item, level: u32) -> [f64; 3] {
    let mut total = [0.0; 3];
    for t in weapon_mod_texts(item) {
        if let Some((per, step)) = parse_has_per_level_defence_step(&clean_item_text(t)) {
            let steps = f64::from(level / step);
            for i in 0..3 {
                total[i] += per[i] * steps;
            }
        }
    }
    total
}

/// Parses "has +N to <armour/evasion rating/maximum energy shield> per player level"
/// or "... per M player levels" → `([armour, evasion, es], step)`.
pub fn parse_has_per_level_defence_step(clean: &str) -> Option<([f64; 3], u32)> {
    let (body, step) = if let Some(body) = clean.strip_circumfix("has +", " per player level") {
        (body, 1)
    } else {
        let rest = clean.strip_prefix("has +")?;
        let (body, tail) = rest.rsplit_once(" per ")?;
        let step_str = tail.strip_suffix(" player levels")?;
        let step: u32 = step_str.trim().parse().ok()?;
        if step == 0 {
            return None;
        }
        (body, step)
    };
    let (num, rest) = body.split_once(" to ")?;
    let n = crate::parse_finite_f64(num.trim())?;
    let mut out = [0.0; 3];
    match rest.replace(" rating", "").trim() {
        "armour" => out[0] = n,
        "evasion" => out[1] = n,
        "energy shield" | "maximum energy shield" => out[2] = n,
        _ => return None,
    }
    Some((out, step))
}

/// Parses "has +N to <armour/evasion rating/maximum energy shield> per [M] player level(s)" →
/// `[armour, evasion, es]` per player level. Returns `None` for any other form.
pub fn parse_has_per_level_defence(clean: &str) -> Option<[f64; 3]> {
    let (mut out, step) = parse_has_per_level_defence_step(clean)?;
    let denom = f64::from(step);
    for value in &mut out {
        *value /= denom;
    }
    Some(out)
}

/// The Accuracy Rating on an item: the total of its own "+N to Accuracy
/// Rating" lines. Lines that are conditional or of another form are not the
/// item's rating.
pub fn item_accuracy_rating(item: &Item) -> f64 {
    weapon_mod_texts(item)
        .filter_map(|text| {
            let clean = clean_item_text(text);
            crate::parse_finite_f64(clean.strip_circumfix('+', " to accuracy rating")?.trim())
        })
        .sum()
}

/// Whether a bare duration line describes the utility item rather than skill effects.
pub fn is_local_utility_duration(text: &str) -> bool {
    let lower = text.trim().to_lowercase();
    [
        "% increased duration",
        "% reduced duration",
        "% more duration",
        "% less duration",
    ]
    .iter()
    .any(|suffix| {
        lower
            .strip_suffix(suffix)
            .is_some_and(|n| crate::parse_finite_f64(n).is_some())
    })
}

/// `N% increased effect` / `N% reduced effect` (case-insensitive) → this item's local effect inc.
pub fn parse_local_effect_inc(text: &str) -> Option<f64> {
    let lower = text.trim().to_lowercase();
    let (number, sign) = lower
        .strip_suffix("% increased effect")
        .map(|n| (n, 1.0))
        .or_else(|| lower.strip_suffix("% reduced effect").map(|n| (n, -1.0)))?;
    crate::parse_finite_f64(number).map(|value| value * sign)
}

/// Strips the `... during [flask] effect` suffix (case-insensitive), returning the remaining slice.
pub fn strip_during_effect(text: &str) -> &str {
    let trimmed = text.trim();
    for suffix in [" during flask effect", " during effect"] {
        if let Some(start) = trimmed.len().checked_sub(suffix.len())
            && trimmed.is_char_boundary(start)
            && trimmed[start..].eq_ignore_ascii_case(suffix)
        {
            return trimmed[..start].trim_end();
        }
    }
    trimmed
}

/// Scale a raw local magnitude, preserving the condition and per-unit divisor.
/// Regeneration percentages use per-minute integers in Mods (e.g. 0.5%/s
/// is 30 per minute), then display at two decimal places. Thorns has two rolls.
pub(crate) fn scale_magnitude(line: &str, percent: u32) -> String {
    static NUMBER: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::RegexBuilder::new(r"\d+(?:\.\d+)?")
            .unicode(false)
            .build()
            .unwrap()
    });
    if percent == 0 {
        return line.to_string();
    }
    let per_minute = line.contains("% of maximum Life per second");
    let mut result = String::new();
    let mut start = 0;
    for m in NUMBER.find_iter(line) {
        let prefix = &line[start..m.start()];
        let suffix = &line[m.end()..];
        if suffix.starts_with(" seconds")
            || prefix.ends_with("Level ")
            || prefix.ends_with("every ")
        {
            continue;
        }
        if start > 0 && prefix != " to " {
            break;
        }
        let Some(value) = crate::parse_finite_f64(m.as_str()) else {
            continue;
        };
        let units = if per_minute {
            60.0
        } else if m.as_str().contains('.') {
            100.0
        } else {
            1.0
        };
        let raw = (value * units * (100.0 + f64::from(percent)) / 100.0 + 1e-8).trunc();
        result.push_str(prefix);
        result.push_str(&((raw * 100.0 / units).trunc() / 100.0).to_string());
        start = m.end();
    }
    result.push_str(&line[start..]);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use pobr_data::catalog::local_mods::WeaponLocalModsDef;

    /// The cheap line probes must agree with the cleaned copy they stand in for.
    #[test]
    fn first_kept_char_is_the_first_char_of_the_cleaned_line() {
        for line in [
            "+2 to Level of all Cold Skills",
            "{fractured}{desecrated}  +2 to Level of all Cold Skills",
            "  {tag}+5% to Quality of all Skills",
            "Grants Skill: Level 20 Purity of Fire",
            "[Quality|Quality]: +5%",
            "{unterminated +5",
            "}{stray close}+1 to Level of all Skills",
            "",
            "   ",
            "{only a tag}",
        ] {
            let cleaned = clean_item_text(line);
            assert_eq!(
                first_kept_char(line).map(|c| c.to_lowercase().next().unwrap()),
                cleaned.chars().next(),
                "{line:?}"
            );
        }
    }

    #[test]
    fn contains_ascii_ci_ignores_case_and_needs_the_whole_needle() {
        assert!(contains_ascii_ci(
            "10% Increased Bonuses Gained From Rings",
            "bonuses gained from"
        ));
        assert!(contains_ascii_ci(
            "Allocates Heart of the Warrior",
            "allocates"
        ));
        assert!(!contains_ascii_ci("Allocate", "allocates"));
        assert!(!contains_ascii_ci("", "allocates"));
    }

    #[test]
    fn a_reduced_line_is_the_increased_one_with_a_negative_value() {
        let speed = |line: &str| local_percent(line, "attack speed");
        assert_eq!(speed("19% increased attack speed"), Some(19.0));
        assert_eq!(speed("19% reduced attack speed"), Some(-19.0));
        // Words around the number make it another line.
        assert_eq!(speed("19% reduced attack speed while surrounded"), None);
        assert_eq!(speed("minions have 19% reduced attack speed"), None);
    }

    #[test]
    fn reduced_weapon_lines_are_local_like_increased_ones() {
        let rules = WeaponLocalModsDef::default();
        for line in [
            "19% reduced Attack Speed",
            "{enchant}19% increased Attack Speed",
            "20% reduced Physical Damage",
        ] {
            assert!(is_weapon_local_mod(line, &rules), "{line}");
        }
        for line in [
            "19% reduced Attack Speed while Surrounded",
            "19% reduced Cast Speed",
        ] {
            assert!(!is_weapon_local_mod(line, &rules), "{line}");
        }
    }

    #[test]
    fn local_reload_speed_reads_increased_and_reduced() {
        let parse = |text: &str| parse_local_reload_speed(&clean_item_text(text));
        assert_eq!(parse("42% reduced Reload Speed"), Some(-42.0));
        assert_eq!(parse("15% increased Reload Speed"), Some(15.0));
        assert_eq!(parse("15% increased Attack Speed"), None);
    }

    #[test]
    fn local_block_chance_reads_added_and_increased() {
        let parse = |text: &str| parse_local_block_chance(&clean_item_text(text));
        assert_eq!(
            parse("{enchant}{rune}30% increased Block chance"),
            Some((ModType::Inc, 30.0))
        );
        assert_eq!(
            parse("15% reduced Block chance"),
            Some((ModType::Inc, -15.0))
        );
        assert_eq!(parse("+5% to Block chance"), Some((ModType::Base, 5.0)));
        assert_eq!(parse("+5% to maximum Block chance"), None);
        assert_eq!(parse("30% increased Block chance while Surrounded"), None);
    }

    #[test]
    fn no_physical_damage_is_recognized_as_a_local_weapon_mod() {
        let rules = WeaponLocalModsDef::default();
        assert!(is_weapon_local_mod("No Physical Damage", &rules));
        assert!(is_weapon_local_mod("{variant:2}No Physical Damage", &rules));
        let item = Item {
            base: "Winged Spear".into(),
            rarity: pobr_data::item::ItemRarity::Unique,
            quality: 0,
            corrupted: false,
            implicit_texts: Vec::new(),
            modifier_texts: vec![
                "No Physical Damage".into(),
                "Adds 1 to 100 Lightning Damage".into(),
            ],
            enchant_texts: Vec::new(),
            rolled_defence: Default::default(),
            socketed: Vec::new(),
            parsed_stats: Vec::new(),
            mod_line_meta: Vec::new(),
        };
        assert!(weapon_has_no_physical_damage(&item));
    }

    #[test]
    fn matching_the_bare_suffix_excludes_attack_scoped_damage() {
        let local = "adds 10 to 20 fire damage";
        let attacks = "adds 10 to 20 fire damage to attacks";
        assert_eq!(
            parse_adds_with_suffix(local, "fire damage"),
            Some((10.0, 20.0))
        );
        assert_eq!(parse_adds_with_suffix(attacks, "fire damage"), None);
        assert_eq!(
            parse_bare_added_damage(local),
            Some((DamageType::Fire, 10.0, 20.0))
        );
        assert_eq!(parse_bare_added_damage(attacks), None);
        assert_eq!(
            parse_adds_with_suffix(attacks, "fire damage to attacks"),
            Some((10.0, 20.0))
        );
    }

    #[test]
    fn per_n_player_levels_uses_integer_step_floors() {
        assert_eq!(
            parse_has_per_level_defence_step("has +3 to evasion rating per 2 player levels"),
            Some(([0.0, 3.0, 0.0], 2))
        );
        assert_eq!(
            parse_has_per_level_defence_step("has +1 to maximum energy shield per 2 player levels"),
            Some(([0.0, 0.0, 1.0], 2))
        );
        assert_eq!(
            parse_has_per_level_defence_step("has +2 to armour per player level"),
            Some(([2.0, 0.0, 0.0], 1))
        );
        assert_eq!(
            parse_has_per_level_defence_step("has +3 to evasion rating per 0 player levels"),
            None
        );

        let item = Item {
            base: "Fists of Stone".into(),
            rarity: pobr_data::item::ItemRarity::Unique,
            quality: 0,
            corrupted: false,
            implicit_texts: vec![
                "Has +3 to Evasion Rating per 2 player levels".into(),
                "Has +1 to maximum Energy Shield per 2 player levels".into(),
            ],
            modifier_texts: vec![
                "Has +1 to Evasion Rating per 2 player levels".into(),
                "Has +1 to maximum Energy Shield per 2 player levels".into(),
            ],
            enchant_texts: Vec::new(),
            rolled_defence: Default::default(),
            socketed: Vec::new(),
            parsed_stats: Vec::new(),
            mod_line_meta: Vec::new(),
        };
        assert_eq!(item_per_level_defence_at_level(&item, 1), [0.0, 0.0, 0.0]);
        assert_eq!(item_per_level_defence_at_level(&item, 2), [0.0, 4.0, 2.0]);
        assert_eq!(
            item_per_level_defence_at_level(&item, 97),
            [0.0, 192.0, 96.0]
        );
    }

    #[test]
    fn strip_during_effect_handles_ascii_case_and_unicode_boundaries() {
        assert_eq!(
            strip_during_effect("  50% increased Armour DURING FLASK EFFECT  "),
            "50% increased Armour"
        );
        assert_eq!(
            strip_during_effect("Grants Onslaught During Effect"),
            "Grants Onslaught"
        );
        // Kelvin U+212A (3 bytes -> ASCII 'k' 1 byte) and ligature U+FB00 (3 bytes -> "ff" 2 bytes)
        // shrink when lowercased; UTF-8 boundary-safe ASCII comparison must never panic or corrupt.
        assert_eq!(strip_during_effect("\u{212A} during effect"), "\u{212A}");
        assert_eq!(
            strip_during_effect("\u{FB00} during flask effect"),
            "\u{FB00}"
        );
        assert_eq!(
            strip_during_effect("foo during e\u{FB00}ect"),
            "foo during e\u{FB00}ect"
        );
        assert_eq!(
            strip_during_effect("\u{212A} during flas\u{212A} effect"),
            "\u{212A} during flas\u{212A} effect"
        );
    }

    #[test]
    fn local_parsers_reject_non_finite_floats() {
        for bad in ["nan", "inf", "-inf", "infinity"] {
            assert_eq!(
                local_percent(&format!("{bad}% increased armour"), "armour"),
                None
            );
            assert_eq!(
                parse_local_block_chance(&format!("+{bad}% to block chance")),
                None
            );
            assert_eq!(
                parse_weapon_local_crit(&format!("{bad}% increased Critical Hit Chance")),
                None
            );
            assert_eq!(
                parse_adds_with_suffix(
                    &format!("adds {bad} to 10 physical damage"),
                    "physical damage"
                ),
                None
            );
            assert_eq!(parse_local_defence_flat(&format!("+{bad} to armour")), None);
            assert_eq!(
                parse_local_ward_flat(&format!("+{bad} to maximum runic ward")),
                None
            );
            assert_eq!(parse_local_spirit(&format!("+{bad} to spirit")), None);
            assert_eq!(
                parse_has_per_level_defence_step(&format!("has +{bad} to armour per player level")),
                None
            );
            assert!(!is_local_utility_duration(&format!(
                "{bad}% increased duration"
            )));
            assert_eq!(
                parse_local_effect_inc(&format!("{bad}% increased effect")),
                None
            );
        }
    }
}
