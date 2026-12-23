//! item/mirror — Kalandra's Touch ring reflection and slot bonus-effect scaling.

use pobr_data::item::{EquipmentSlot, Item};
use pobr_data::modifier::ModType;

use super::super::collect::granted_passive_defs;
use super::super::item::weapon::clean_item_text;
use super::super::scale_trunc_2dp;
use super::super::selection_memo::SelectionScope;
use super::super::skill::resolve::clean_grant_text;
use crate::build::Build;

/// Scale each scalable numeric item bonus once using PoB2's `HighPrecisionRules`,
/// including bonuses granted to another actor. Keep `unscalable` modifiers, LIST
/// wrappers, flags, text, conditions and attribution intact. A delta copy is not
/// equivalent for MORE or OVERRIDE modifiers.
pub(crate) fn scale_item_bonuses(
    modifiers: &mut [pobr_calc::Modifier],
    scale: f64,
    rules: &pobr_calc::HighPrecisionRules,
) {
    if !scale.is_finite() || scale == 1.0 {
        return;
    }
    for modifier in modifiers {
        if modifier.unscalable {
            continue;
        }
        match &mut modifier.value {
            pobr_calc::ModValue::Number(value) => {
                *value =
                    rules.scale_number(modifier.name.as_str(), modifier.mod_type, *value, scale);
            }
            pobr_calc::ModValue::NestedMods(inner) => scale_item_bonuses(inner, scale, rules),
            pobr_calc::ModValue::Bool(_) | pobr_calc::ModValue::Text(_) => {}
        }
    }
}

pub(crate) fn kalandra_reflected_ring<'a>(
    build: &'a Build,
    slot: EquipmentSlot,
    item: &Item,
) -> Option<&'a Item> {
    let reflects = |it: &Item| {
        it.implicit_texts
            .iter()
            .chain(&it.modifier_texts)
            .chain(&it.enchant_texts)
            .any(|t| clean_item_text(t).eq_ignore_ascii_case("reflects opposite ring"))
    };
    if !reflects(item) {
        return None;
    }
    let other_slot = match slot {
        EquipmentSlot::Ring1 => EquipmentSlot::Ring2,
        EquipmentSlot::Ring2 => EquipmentSlot::Ring1,
        _ => return None,
    };
    let other = build.items.get(&other_slot)?;
    if reflects(other) {
        return None;
    }
    Some(other)
}

/// Collects the bonus effect each slot gains from the character's modifiers.
pub(in crate::calc_orchestrator) fn slot_bonus_effect_scales(
    scope: SelectionScope<'_>,
) -> Vec<(EquipmentSlot, f64)> {
    use EquipmentSlot::{Amulet, Ring1, Ring2, Ring3, Weapon1, Weapon2};
    let (build, data) = (scope.build, scope.data);
    // Per-slot (additive INC delta, multiplicative MORE product). Returned as
    // `(1 + inc).max(0) * more - 1` so callers' `(1 + scale).max(0)` stays exact
    // for both additive increased/reduced and multiplicative more/less lines.
    let mut scales: Vec<(EquipmentSlot, f64, f64)> = Vec::new();
    let mut add = |slots: &[EquipmentSlot], signed_pct: f64, is_more: bool| {
        if !signed_pct.is_finite() {
            return;
        }
        for s in slots {
            if is_more {
                let factor = (1.0 + signed_pct / 100.0).max(0.0);
                if !factor.is_finite() {
                    continue;
                }
                match scales.iter_mut().find(|(slot, _, _)| slot == s) {
                    Some((_, _, m)) => {
                        let next = *m * factor;
                        if next.is_finite() {
                            *m = next;
                        }
                    }
                    None => scales.push((*s, 0.0, factor)),
                }
            } else {
                let inc = signed_pct / 100.0;
                if !inc.is_finite() {
                    continue;
                }
                match scales.iter_mut().find(|(slot, _, _)| slot == s) {
                    Some((_, v, _)) => {
                        let next = *v + inc;
                        if next.is_finite() {
                            *v = next;
                        }
                    }
                    None => scales.push((*s, inc, 1.0)),
                }
            }
        }
    };
    let slot_is_class = |slot: EquipmentSlot, class: &str| {
        build
            .items
            .get(&slot)
            .and_then(|item| data.base_item(&item.base.to_string()))
            .is_some_and(|def| def.item_class == class)
    };
    let weapon2_is_quiver = slot_is_class(Weapon2, "Quiver");
    let weapon2_is_focus = slot_is_class(Weapon2, "Focus");
    let weapon1_is_wand = slot_is_class(Weapon1, "Wand");
    let weapon2_is_wand = slot_is_class(Weapon2, "Wand");
    // Only a line saying "bonuses gained from" can scale a slot, so the others are
    // dropped before they are cleaned and lowercased. Link markup may wrap a noun of
    // the phrase ("[Bonuses|bonuses]"), never the verb, so "gained from" is required.
    let relevant = |text: &str| pobr_rules::skill_env::contains_ascii_ci(text, "gained from");
    let mut texts: Vec<String> = Vec::new();
    let nodes = &data.passive_nodes;
    let changes = scope.jewel_state();
    for id in &build.tree.allocated_nodes {
        if !changes.replaces(id.0)
            && let Some(node) = nodes.get(&id.0)
        {
            texts.extend(
                node.stats
                    .iter()
                    .filter(|s| relevant(s))
                    .map(|s| clean_grant_text(s)),
            );
        }
    }
    // Granted notables (`Allocates <name>` enchant, same semantics as
    // gem_property_bonuses: vendor puts a granted node's modList into the global modDB
    // the same as an allocated node, CalcSetup.lua:1322-1331).
    {
        let allocated: std::collections::HashSet<u32> =
            build.tree.allocated_nodes.iter().map(|id| id.0).collect();
        for def in granted_passive_defs(build, data) {
            if allocated.contains(&def.skill) {
                continue;
            }
            texts.extend(
                def.stats
                    .iter()
                    .filter(|s| relevant(s))
                    .map(|s| clean_grant_text(s)),
            );
        }
    }
    // Radius grants have already been scaled as structured modifiers, including
    // the data-driven precision rules. Read stable stat IDs instead of rebuilding text.
    for modifier in scope.radius_jewel_grants() {
        if !matches!(modifier.mod_type, ModType::Inc | ModType::More) {
            continue;
        }
        let Some(value) = modifier.value.as_number().filter(|v| v.is_finite()) else {
            continue;
        };
        let mut target_slots = Vec::new();
        match modifier.name.as_str() {
            "EffectOfBonusesFromRing 1" => target_slots.push(Ring1),
            "EffectOfBonusesFromRing 2" => target_slots.push(Ring2),
            "EffectOfBonusesFromRing 3" => target_slots.push(Ring3),
            "EffectOfBonusesFromAmulet" => target_slots.push(Amulet),
            "EffectOfBonusesFromQuiver" if weapon2_is_quiver => target_slots.push(Weapon2),
            "EffectOfBonusesFromFocus" if weapon2_is_focus => target_slots.push(Weapon2),
            "EffectOfBonusesFromWand" => {
                if weapon1_is_wand {
                    target_slots.push(Weapon1);
                }
                if weapon2_is_wand {
                    target_slots.push(Weapon2);
                }
            }
            _ => continue,
        }
        add(&target_slots, value, modifier.mod_type == ModType::More);
    }
    for (_, item) in build.equipped_items() {
        for t in item
            .implicit_texts
            .iter()
            .chain(&item.modifier_texts)
            .chain(&item.enchant_texts)
            .filter(|t| relevant(t))
        {
            texts.push(clean_grant_text(t));
        }
    }
    // Ordinary socketed jewels enter the same global ModDb as equipment. Match
    // their injection scaling (including The Adorned) before scaling the quiver.
    let jewel_effect =
        pobr_rules::skill_env::CorruptedJewelEffect::from_jewels(build.jewel_items());
    for (socket, jewel) in &build.jewels {
        let inc = super::super::collect::jewel_socket_increase(*socket, data, || {
            jewel_effect.increase_for(jewel)
        });
        let scale = 1.0 + inc.unwrap_or(0.0) / 100.0;
        if !scale.is_finite() {
            continue;
        }
        for text in jewel
            .implicit_texts
            .iter()
            .chain(&jewel.modifier_texts)
            .chain(&jewel.enchant_texts)
            .filter(|text| relevant(text))
        {
            let text = clean_grant_text(text);
            if scale != 1.0 {
                if let Some((number, rest)) = text.split_once('%')
                    && let Ok(value) = number.trim().parse::<f64>()
                    && value.is_finite()
                {
                    let scaled = scale_trunc_2dp(value, scale);
                    if scaled.is_finite() {
                        texts.push(format!("{scaled}%{rest}"));
                    }
                }
            } else {
                texts.push(text);
            }
        }
    }
    for t in &texts {
        // Additive (increased/reduced) and multiplicative (more/less, e.g.
        // Arcane Archery's "50% less bonuses gained from Equipped Wand").
        const INC_NEEDLE: &str = "% increased bonuses gained from ";
        const RED_NEEDLE: &str = "% reduced bonuses gained from ";
        const MORE_NEEDLE: &str = "% more bonuses gained from ";
        const LESS_NEEDLE: &str = "% less bonuses gained from ";
        let (idx, needle, sign, is_more) = if let Some(i) = t.find(INC_NEEDLE) {
            (i, INC_NEEDLE, 1.0, false)
        } else if let Some(i) = t.find(RED_NEEDLE) {
            (i, RED_NEEDLE, -1.0, false)
        } else if let Some(i) = t.find(MORE_NEEDLE) {
            (i, MORE_NEEDLE, 1.0, true)
        } else if let Some(i) = t.find(LESS_NEEDLE) {
            (i, LESS_NEEDLE, -1.0, true)
        } else {
            continue;
        };
        let Ok(num) = t[..idx].trim().parse::<f64>() else {
            continue;
        };
        if !num.is_finite() {
            continue;
        }
        let signed = num * sign;
        if !signed.is_finite() {
            continue;
        }
        let target = t[idx + needle.len()..].trim();
        let mut apply = |slots: &[EquipmentSlot]| add(slots, signed, is_more);
        // Vendor ModParser.lua:4866-4880's ring/amulet variants + :4866's quiver
        // variant (`EffectOfBonusesFromQuiver`, consumed at CalcSetup.lua:1366-1373's
        // Weapon 2 quiver special case) + :4867's focus variant
        // (`EffectOfBonusesFromFocus` INC -N, consumed at CalcSetup.lua:1209-1220's
        // Focus item special case) + Arcane Archery's wand variant
        // (`EffectOfBonusesFromWand` MORE -50). Numeric values, including nested
        // actor bonuses, are scaled once at item ingestion; flags remain unchanged.
        match target {
            "equipped rings and amulets" => apply(&[Ring1, Ring2, Ring3, Amulet]),
            "equipped rings" => apply(&[Ring1, Ring2, Ring3]),
            "left equipped ring" => apply(&[Ring1]),
            "right equipped ring" => apply(&[Ring2]),
            "equipped quiver" if weapon2_is_quiver => apply(&[Weapon2]),
            "equipped focus" if weapon2_is_focus => apply(&[Weapon2]),
            "equipped wand" => {
                if weapon1_is_wand {
                    apply(&[Weapon1]);
                }
                if weapon2_is_wand {
                    apply(&[Weapon2]);
                }
            }
            _ => {}
        }
    }
    scales
        .into_iter()
        .map(|(slot, inc, more)| {
            let scale = if more == 1.0 {
                inc
            } else {
                (1.0 + inc).max(0.0) * more - 1.0
            };
            (slot, scale)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::super::SelectionMemo;
    use super::scale_item_bonuses;
    use crate::build::Build;
    use crate::build_data::BuildData;
    use pobr_calc::{ModTag, ModValue, Modifier};
    use pobr_data::catalog::BaseItemDef;
    use pobr_data::item::{EquipmentSlot, Item, ItemBaseId, ItemRarity, RolledDefence};
    use pobr_data::modifier::ModType;
    use pobr_data::source::{ModifierSource, SourceId, SourceKind};

    fn test_base(name: &str, item_class: &str) -> BaseItemDef {
        BaseItemDef {
            id: name.to_string(),
            name: name.to_string(),
            item_class: item_class.to_string(),
            drop_level: 1,
            width: 1,
            height: 1,
            tags: vec![],
            implicits: vec![],
            mod_domain: 1,
            weapon: None,
            armour: None,
            spirit: None,
            charm_buff: vec![],
            utility: None,
            req_str: 0,
            req_dex: 0,
            req_int: 0,
        }
    }

    fn test_item(base: &str, mods: &[&str]) -> Item {
        Item {
            base: ItemBaseId::from(base),
            rarity: ItemRarity::Rare,
            quality: 0,
            corrupted: false,
            implicit_texts: vec![],
            modifier_texts: mods.iter().map(|s| (*s).to_string()).collect(),
            enchant_texts: vec![],
            rolled_defence: RolledDefence::default(),
            socketed: vec![],
            parsed_stats: vec![],
            mod_line_meta: Vec::new(),
        }
    }

    #[test]
    fn slot_scaling_preserves_wrappers_flags_sources_and_conditions() {
        let origin =
            ModifierSource::new(SourceId::new(SourceKind::ItemAffix, "item.ring1.explicit"))
                .with_slot("ring1")
                .with_raw_text("Original item text");
        let payload = |base, more, override_value| {
            vec![
                Modifier::number("Damage", ModType::Inc, base),
                Modifier::number("Damage", ModType::More, more),
                Modifier::number("Accuracy", ModType::Override, override_value),
                Modifier::flag("CannotBeEvaded"),
                Modifier::new("Label", ModType::List, ModValue::Text("unchanged".into())),
            ]
        };
        let wrap = |inner| {
            Modifier::new(
                "ExtraAura",
                ModType::List,
                ModValue::NestedMods(vec![Modifier::new(
                    "MinionModifier",
                    ModType::List,
                    ModValue::NestedMods(inner),
                )]),
            )
            .with_tag(ModTag::condition("TestCondition", false))
            .with_origin(origin.clone())
        };
        let rules = pobr_calc::HighPrecisionRules::default();
        for (scale, expected) in [
            (1.0, payload(3.0, -20.0, 100.0)),
            (1.5, payload(4.0, -30.0, 150.0)),
            (0.5, payload(1.0, -10.0, 50.0)),
            (0.0, payload(0.0, 0.0, 0.0)),
        ] {
            let mut mods = vec![wrap(payload(3.0, -20.0, 100.0))];
            scale_item_bonuses(&mut mods, scale, &rules);
            assert_eq!(mods, vec![wrap(expected)]);
        }
    }

    #[test]
    fn slot_scaling_uses_high_precision_rules_and_skips_unscalable_modifiers() {
        use pobr_data::catalog::high_precision_mods::HighPrecisionModsDef;
        use std::collections::BTreeMap;

        let entry = |mod_type: &str, precision: u32| {
            let mut map = BTreeMap::new();
            map.insert(mod_type.to_string(), precision);
            map
        };
        let rules = pobr_calc::HighPrecisionRules::from_def(HighPrecisionModsDef {
            default_high_precision: 1,
            more_default_round_decimals: 2,
            mods: BTreeMap::from([
                ("PhysicalDamageLifeLeech".to_string(), entry("BASE", 2)),
                ("LifeRegen".to_string(), entry("BASE", 1)),
                ("CriticalStrikeChance".to_string(), entry("BASE", 2)),
            ]),
        });

        let mut mods = vec![
            Modifier::number("PhysicalDamageLifeLeech", ModType::Base, 0.4),
            Modifier::number("LifeRegen", ModType::Base, 1.5),
            Modifier::number("CriticalStrikeChance", ModType::Base, 1.5),
            // Arbitrary fractional mod not in exception table -> default_high_precision = 1.
            Modifier::number("Damage", ModType::Inc, 1.5),
            // Top-level unscalable modifier must stay untouched.
            Modifier::number("TakenFromCompanionBeforeYou", ModType::Base, 10.0)
                .with_unscalable(true),
            // NestedMods: scalable leaf uses precision rules; unscalable leaf stays untouched.
            Modifier::new(
                "MinionModifier",
                ModType::List,
                ModValue::NestedMods(vec![
                    Modifier::number("LifeRegen", ModType::Base, 1.5),
                    Modifier::number("Multiplier:Stages", ModType::Base, 4.0).with_unscalable(true),
                ]),
            ),
        ];

        scale_item_bonuses(&mut mods, 1.5, &rules);

        assert_eq!(mods[0].value.as_number(), Some(0.6));
        assert_eq!(mods[1].value.as_number(), Some(2.2));
        assert_eq!(mods[2].value.as_number(), Some(2.25));
        assert_eq!(mods[3].value.as_number(), Some(2.2));
        assert_eq!(mods[4].value.as_number(), Some(10.0));
        let nested = mods[5].value.as_nested_mods().expect("nested");
        assert_eq!(nested[0].value.as_number(), Some(2.2));
        assert_eq!(nested[1].value.as_number(), Some(4.0));
    }

    #[test]
    fn slot_bonus_effect_scales_supports_both_increased_and_reduced_across_slots() {
        let mut data = BuildData::empty();
        data.base_items.insert(
            "Broadhead Quiver".into(),
            test_base("Broadhead Quiver", "Quiver"),
        );
        data.base_items
            .insert("Twig Focus".into(), test_base("Twig Focus", "Focus"));

        let quiver_build = Build::new()
            .set_item(EquipmentSlot::Weapon2, test_item("Broadhead Quiver", &[]))
            .set_item(
                EquipmentSlot::Belt,
                test_item(
                    "Rawhide Belt",
                    &[
                        "25% reduced bonuses gained from Equipped Rings",
                        "20% reduced bonuses gained from Equipped Rings and Amulets",
                        "10% reduced bonuses gained from Left Equipped Ring",
                        "15% reduced bonuses gained from Right Equipped Ring",
                        "30% reduced bonuses gained from Equipped Quiver",
                    ],
                ),
            );
        let memo = SelectionMemo::new(&data);
        let scales = memo.scoped_to(&quiver_build).slot_bonus_scales();
        let scale_of = |slot: EquipmentSlot| {
            scales
                .iter()
                .find(|(s, _)| *s == slot)
                .map(|(_, v)| *v)
                .unwrap_or(0.0)
        };
        assert!((scale_of(EquipmentSlot::Ring1) - -0.55).abs() < 1e-12);
        assert!((scale_of(EquipmentSlot::Ring2) - -0.60).abs() < 1e-12);
        assert!((scale_of(EquipmentSlot::Ring3) - -0.45).abs() < 1e-12);
        assert!((scale_of(EquipmentSlot::Amulet) - -0.20).abs() < 1e-12);
        assert!((scale_of(EquipmentSlot::Weapon2) - -0.30).abs() < 1e-12);

        let focus_build = Build::new()
            .set_item(EquipmentSlot::Weapon2, test_item("Twig Focus", &[]))
            .set_item(
                EquipmentSlot::Belt,
                test_item(
                    "Rawhide Belt",
                    &[
                        "40% increased bonuses gained from Equipped Focus",
                        "15% reduced bonuses gained from Equipped Focus",
                    ],
                ),
            );
        let memo = SelectionMemo::new(&data);
        let focus_scales = memo.scoped_to(&focus_build).slot_bonus_scales();
        let focus_scale = focus_scales
            .iter()
            .find(|(s, _)| *s == EquipmentSlot::Weapon2)
            .map(|(_, v)| *v)
            .unwrap_or(0.0);
        assert!((focus_scale - 0.25).abs() < 1e-12);
    }

    #[test]
    fn slot_bonus_effect_scales_drops_non_finite_parsed_and_scaled_bonuses() {
        let mut data = BuildData::empty();
        data.base_items.insert(
            "Broadhead Quiver".into(),
            test_base("Broadhead Quiver", "Quiver"),
        );
        let mut corrupted_magic_jewel = test_item(
            "Emerald",
            &[
                "NaN% increased bonuses gained from Equipped Quiver",
                "inf% increased bonuses gained from Equipped Quiver",
                "1e308% increased bonuses gained from Equipped Quiver",
                "20% increased bonuses gained from Equipped Quiver",
            ],
        );
        corrupted_magic_jewel.rarity = ItemRarity::Magic;
        corrupted_magic_jewel.corrupted = true;
        let mut adorned = test_item(
            "Diamond",
            &[
                "100% increased Effect of Jewel Socket Passive Skills containing Corrupted Magic Jewels",
            ],
        );
        adorned.rarity = ItemRarity::Unique;
        let mut build = Build::new()
            .set_item(EquipmentSlot::Weapon2, test_item("Broadhead Quiver", &[]))
            .set_item(
                EquipmentSlot::Belt,
                test_item(
                    "Rawhide Belt",
                    &[
                        "NaN% increased bonuses gained from Equipped Rings",
                        "inf% reduced bonuses gained from Equipped Amulet",
                        "25% increased bonuses gained from Equipped Rings",
                    ],
                ),
            );
        build
            .jewels
            .push((crate::build::JewelSocket::Tree, corrupted_magic_jewel));
        build
            .jewels
            .push((crate::build::JewelSocket::Tree, adorned));
        let memo = SelectionMemo::new(&data);
        let scales = memo.scoped_to(&build).slot_bonus_scales();
        assert!(
            scales.iter().all(|(_, v)| v.is_finite()),
            "all scales must be finite: {scales:?}"
        );
        let scale_of = |slot: EquipmentSlot| {
            scales
                .iter()
                .find(|(s, _)| *s == slot)
                .map(|(_, v)| *v)
                .unwrap_or(0.0)
        };
        assert!((scale_of(EquipmentSlot::Ring1) - 0.25).abs() < 1e-12);
        assert_eq!(scale_of(EquipmentSlot::Amulet), 0.0);
        // 20% quiver bonus scaled by 2.0x Adorned -> 40%; NaN/inf/1e308 dropped.
        assert!((scale_of(EquipmentSlot::Weapon2) - 0.40).abs() < 1e-12);
    }
}
