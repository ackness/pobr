use super::BuildData;
use pobr_data::catalog::{ArmourBaseStats, BaseItemDef, WeaponBaseStats};
use pobr_data::item::Item;
use pobr_gamedata::{GameData, LoadError};
use pobr_rules::skill_env::WeaponDamage;
use pobr_rules::skill_env::{item_local_defences_from_base, item_per_level_defence};
use std::collections::{HashMap, HashSet};

pub(super) fn intrinsic_weapon_damage(
    game: &GameData,
    bases: &[BaseItemDef],
) -> Result<HashMap<String, WeaponDamage>, LoadError> {
    let mut seen = HashSet::new();
    // Imported text can name several runemastered bases with different
    // elements. A name alone cannot identify the chosen variant.
    let ambiguous: HashSet<_> = bases
        .iter()
        .filter(|b| b.weapon.is_some())
        .filter_map(|b| (!seen.insert(&b.name)).then_some(&b.name))
        .collect();
    let mods = match game.mods() {
        Ok(mods) => mods,
        Err(LoadError::Io { source, .. }) if source.kind() == std::io::ErrorKind::NotFound => {
            return Ok(HashMap::new());
        }
        Err(error) => return Err(error),
    };
    let hidden: HashMap<_, _> = mods
        .into_iter()
        .filter(|m| {
            m.stats
                .iter()
                .any(|s| s.stat_id.starts_with("local_weapon_implicit_hidden_"))
        })
        .map(|m| (m.id, m.stats))
        .collect();
    Ok(bases
        .iter()
        .filter(|base| !ambiguous.contains(&base.name))
        .filter_map(|base| {
            let stats = base
                .implicits
                .iter()
                .filter_map(|id| hidden.get(id))
                .flatten();
            let damage = WeaponDamage::from_implicits(base.weapon.as_ref()?, stats)?;
            Some((base.id.clone(), damage))
        })
        .collect())
}

impl BuildData {
    /// Resolve an imported item name without rewriting it. PoB's normal/magic
    /// item blocks can retain a quality prefix or affixes instead of a separate
    /// base line: `Exceptional Ornate Plate`, `Squire's Structured Hammer`.
    /// Exact catalog names win. Otherwise the base must end the name before its
    /// optional ` of ...` suffix, on a word boundary; a base mentioned only in
    /// the suffix must never identify the item. Bases can themselves contain
    /// ` of `, so match the longest complete catalog name before discarding a
    /// suffix. This also distinguishes `Emerald Ring` from `Emerald` or `Ring`.
    pub fn base_item(&self, name: &str) -> Option<&BaseItemDef> {
        if let Some(base) = self.base_items.get(name) {
            return Some(base);
        }
        if name.ends_with(" of ") {
            return None;
        }
        let first_of = name.find(" of ").unwrap_or(name.len());
        std::iter::once(0)
            .chain(name.match_indices(' ').map(|(index, _)| index + 1))
            .take_while(|start| *start < first_of)
            .flat_map(|start| {
                let tail = &name[start..];
                std::iter::once(tail).chain(
                    tail.match_indices(" of ")
                        .filter(|(index, _)| !tail[index + 4..].trim().is_empty())
                        .map(|(index, _)| &tail[..index]),
                )
            })
            .filter_map(|candidate| self.base_items.get(candidate))
            .max_by_key(|base| base.name.len())
    }

    /// Looks up weapon base stats by base name (`Item.base` → `WeaponBaseStats`);
    /// returns `None` for a non-weapon / unknown base.
    pub fn weapon_base(&self, base_name: &str) -> Option<&WeaponBaseStats> {
        self.base_item(base_name).and_then(|b| b.weapon.as_ref())
    }

    /// Looks up armour base stats by base name (`Item.base` → `ArmourBaseStats`);
    /// returns `None` for a non-armour / unknown base.
    pub fn armour_base(&self, base_name: &str) -> Option<&ArmourBaseStats> {
        self.base_item(base_name).and_then(|b| b.armour.as_ref())
    }

    /// Use imported defence values to distinguish same-named armour bases
    /// when precisely one candidate reproduces the item's local defences.
    pub(crate) fn base_item_with_defence_hint(&self, item: &Item) -> Option<&BaseItemDef> {
        let primary = self.base_item(&item.base.to_string())?;
        let Some(alternatives) = self.alternative_armour_bases.get(&primary.name) else {
            return Some(primary);
        };
        let rolled = &item.rolled_defence;
        let shown = [rolled.armour, rolled.evasion, rolled.energy_shield];
        if primary.armour.is_none()
            || shown.iter().all(Option::is_none)
            || item_per_level_defence(item)
                .iter()
                .any(|&value| value != 0.0)
        {
            return Some(primary);
        }
        let expected = shown.map(Option::unwrap_or_default);
        let matches = |base: &BaseItemDef| {
            item_local_defences_from_base(item, base.armour.as_ref(), 0) == Some(expected)
        };
        if matches(primary) {
            return Some(primary);
        }
        let mut matching_alternatives = alternatives.iter().filter(|base| matches(base));
        match (matching_alternatives.next(), matching_alternatives.next()) {
            (Some(base), None) => Some(base),
            _ => Some(primary),
        }
    }
}

impl pobr_rules::skill_env::ArmourBaseLookup for BuildData {
    fn armour_base(&self, base_name: &str) -> Option<&ArmourBaseStats> {
        self.armour_base(base_name)
    }

    fn armour_base_for_item(&self, item: &Item) -> Option<&ArmourBaseStats> {
        self.base_item_with_defence_hint(item)?.armour.as_ref()
    }
}

impl pobr_rules::skill_env::BaseItemLookup for BuildData {
    fn base_item(&self, base_name: &str) -> Option<&BaseItemDef> {
        self.base_item(base_name)
    }
}

impl pobr_rules::skill_env::WeaponTypeLookup for BuildData {
    fn weapon_type_info(&self, item_class: &str) -> Option<&pobr_data::catalog::WeaponTypeDef> {
        self.constants.weapon_types.get_by_item_class(item_class)
    }
}

impl pobr_rules::skill_env::UnarmedDataLookup for BuildData {
    fn unarmed_for_class(&self, class_name: &str) -> Option<&pobr_data::catalog::UnarmedWeaponDef> {
        self.constants.unarmed_data.for_class(class_name)
    }
}

impl pobr_rules::skill_env::WeaponBaseLookup for BuildData {
    fn weapon_base(&self, base_name: &str) -> Option<&WeaponBaseStats> {
        self.weapon_base(base_name)
    }

    fn intrinsic_damage(&self, name: &str) -> Option<&WeaponDamage> {
        self.intrinsic_weapon_damage.get(&self.base_item(name)?.id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pobr_item::calculation::parse_pob_xml_item;
    use pobr_rules::skill_env::item_local_defences;

    #[test]
    fn same_named_armour_uses_a_unique_match_to_imported_defences() {
        // 1.0.0.2.5 BaseItemTypes / ArmourTypes: FourBodyStrDexInt3Verisium5
        // and FourBodyStrDexInt3Verisium8 share this name.
        let name = "Runemastered Grasping Mail";
        let armour = |armour, evasion, energy_shield, ward| ArmourBaseStats {
            armour,
            evasion,
            energy_shield,
            ward,
            block_chance: None,
            movement_penalty: Some(0.04),
        };
        let mut data = crate::synthetic_build_data();
        let mut primary = data.base_item("Stardust Coat").unwrap().clone();
        primary.name = name.into();
        primary.armour = Some(armour(136, 124, 38, 322));
        let mut alternative = primary.clone();
        alternative.armour = Some(armour(421, 0, 0, 150));
        data.base_items.insert(name.into(), primary);
        data.alternative_armour_bases
            .insert(name.into(), vec![alternative]);

        let parse = |display| {
            parse_pob_xml_item(&format!(
                "Rarity: NORMAL\n{name}\nQuality: 20\n{display}\nImplicits: 0\n"
            ))
            .unwrap()
        };
        let variant = parse("Armour: 505");
        assert_eq!(
            item_local_defences(&variant, &data, 90),
            Some([505.0, 0.0, 0.0])
        );
        assert_eq!(
            data.base_item_with_defence_hint(&variant)
                .unwrap()
                .armour
                .as_ref()
                .unwrap()
                .ward,
            150
        );
        for display in ["", "Armour: 504"] {
            assert_eq!(
                item_local_defences(&parse(display), &data, 90),
                Some([163.0, 149.0, 46.0])
            );
        }
    }
}
