//! Package-local mapping from ActiveSkillType names and rows to engine bits.

use std::borrow::Borrow;
use std::sync::Arc;

use crate::{
    catalog::skill_types::ActiveSkillTypeDef,
    skill::{LEGACY_WORDS, SkillTypes},
};

/// The skill type vocabulary of one package. Dynamic bits must be interpreted
/// using the table that produced them; named engine bits are stable across packages.
/// The default is for standalone engine calls without package rows: only the
/// named engine types are available, and no package row indices are valid.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SkillTypeTable(Option<Arc<PackageTypes>>);

#[derive(Debug, PartialEq, Eq)]
struct PackageTypes {
    by_name: Vec<(String, SkillTypes)>,
    by_index: Vec<SkillTypes>,
    diagnostics: Vec<String>,
    missing: [u64; LEGACY_WORDS],
}

fn named_constants() -> &'static [(&'static str, SkillTypes)] {
    use crate::skill::SkillTypes as T;
    static NAMED: [(&str, T); 51] = [
        ("Attack", T::ATTACK),
        ("Spell", T::SPELL),
        ("Projectile", T::PROJECTILE),
        ("Buff", T::BUFF),
        ("Minion", T::MINION),
        ("Area", T::AREA),
        ("Duration", T::DURATION),
        ("HasReservation", T::HAS_RESERVATION),
        ("ReservationBecomesCost", T::RESERVATION_BECOMES_COST),
        ("Chains", T::CHAINS),
        ("Melee", T::MELEE),
        ("Multicastable", T::MULTICASTABLE),
        ("Triggerable", T::TRIGGERABLE),
        ("Triggers", T::TRIGGERS),
        ("Trapped", T::TRAPPED),
        ("ThrowsTrap", T::THROWS_TRAP),
        ("RemoteMined", T::REMOTE_MINED),
        ("Triggered", T::TRIGGERED),
        ("Aura", T::AURA),
        ("Channel", T::CHANNEL),
        ("Warcry", T::WARCRY),
        ("Herald", T::HERALD),
        ("SummonsTotem", T::SUMMONS_TOTEM),
        ("Banner", T::BANNER),
        ("Meta", T::META),
        ("Persistent", T::PERSISTENT),
        ("Barrageable", T::BARRAGEABLE),
        ("Chaos", T::CHAOS),
        ("MeleeSingleTarget", T::MELEE_SINGLE_TARGET),
        ("ProjectileNumber", T::PROJECTILE_NUMBER),
        ("AppliesCurse", T::APPLIES_CURSE),
        ("Slam", T::SLAM),
        ("Mark", T::MARK),
        ("UsedByTotem", T::USED_BY_TOTEM),
        ("TotemsAreBallistae", T::TOTEMS_ARE_BALLISTAE),
        ("UsableWhileMoving", T::USABLE_WHILE_MOVING),
        ("GeneratesRemnants", T::GENERATES_REMNANTS),
        ("CreatesCompanion", T::CREATES_COMPANION),
        ("UsedByProxy", T::USED_BY_PROXY),
        ("ActiveBlock", T::ACTIVE_BLOCK),
        ("Movement", T::MOVEMENT),
        ("Vaal", T::VAAL),
        ("Physical", T::PHYSICAL),
        ("Fire", T::FIRE),
        ("Cold", T::COLD),
        ("Lightning", T::LIGHTNING),
        ("Retaliation", T::RETALIATION),
        ("SpecialAncestralBoost", T::SPECIAL_ANCESTRAL_BOOST),
        ("NonWeaponAttack", T::NON_WEAPON_ATTACK),
        ("Companion", T::COMPANION),
        ("CannotConsumeCharges", T::CANNOT_CONSUME_CHARGES),
    ];
    &NAMED
}

/// Legacy 0.5 `ActiveSkillType.Id` -> 1.0 successor name for engine-named bits.
/// Applied only when the legacy name is absent from the package and the 1.0 name is present.
const ENGINE_TYPE_RENAMES: &[(&str, &str)] = &[
    ("MeleeSingleTarget", "Strike"),
    ("Triggers", "TriggersOtherSkill"),
    ("Trapped", "TriggeredByTrap"),
];

/// Legacy 0.5 non-engine `ActiveSkillType.Id` -> 1.0 successor name used by compatibility rules.
const LEGACY_TYPE_ALIASES: &[(&str, &str)] =
    &[("RequiresShield", "ShieldSkill"), ("Damage", "Hit")];

/// Types that are absent in some supported packages. Their reserved bits still
/// let positive filters fail closed without a missing-type diagnostic.
const VERSIONED_ENGINE_TYPES: &[&str] = &["RemoteMined", "ReservationBecomesCost", "ThrowsTrap"];
impl SkillTypeTable {
    /// Validates and projects a package's 1-based ActiveSkillType rows.
    pub fn new(rows: &[ActiveSkillTypeDef]) -> Result<Self, String> {
        let mut names = std::collections::BTreeSet::new();
        for (position, row) in rows.iter().enumerate() {
            let expected = u32::try_from(position + 1).map_err(|_| "too many skill types")?;
            if row.index != expected {
                return Err(format!(
                    "skill type {:?} has index {}, but is row {position} (index {expected})",
                    row.id, row.index
                ));
            }
            if row.id.is_empty() || row.id.contains(char::is_whitespace) {
                return Err(format!("invalid skill type name {:?}", row.id));
            }
            if !names.insert(row.id.as_str()) {
                return Err(format!("skill type {:?} appears twice", row.id));
            }
        }
        if rows.is_empty() {
            return Err("the skill type table is empty".into());
        }
        let constants = named_constants();
        let reserved: std::collections::BTreeSet<u32> = constants
            .iter()
            .map(|(_, bits)| bits.index().unwrap() - 1)
            .collect();
        // Preserve row bits wherever they do not collide with a named engine bit.
        // Relocated data-only rows go after both the package and reserved bits.
        let mut next = u32::try_from(rows.len())
            .map_err(|_| "too many skill types")?
            .max(reserved.last().copied().unwrap() + 1);
        let mut by_index = Vec::with_capacity(rows.len());
        let mut by_name = Vec::with_capacity(rows.len());
        let mut satisfied = std::collections::BTreeSet::new();
        for row in rows {
            let bits =
                if let Some((name, bits)) = constants.iter().find(|(name, _)| *name == row.id) {
                    satisfied.insert(*name);
                    bits.clone()
                } else if let Some((legacy, bits)) =
                    ENGINE_TYPE_RENAMES.iter().find_map(|(legacy, successor)| {
                        if *successor == row.id && !names.contains(legacy) {
                            constants
                                .iter()
                                .find(|(name, _)| name == legacy)
                                .map(|(name, bits)| (*name, bits))
                        } else {
                            None
                        }
                    })
                {
                    satisfied.insert(legacy);
                    bits.clone()
                } else if reserved.contains(&(row.index - 1)) {
                    let bits = SkillTypes::runtime_bit(next);
                    next = next.checked_add(1).ok_or("too many skill types")?;
                    bits
                } else {
                    SkillTypes::runtime_bit(row.index - 1)
                };
            by_index.push(bits.clone());
            by_name.push((row.id.clone(), bits));
        }
        by_name.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        let mut missing = [0; LEGACY_WORDS];
        for (_, bits) in constants
            .iter()
            .filter(|(name, _)| !satisfied.contains(name))
        {
            for (word, bits) in missing.iter_mut().zip(bits.words()) {
                *word |= bits;
            }
        }
        let mut diagnostics: Vec<_> = constants
            .iter()
            .filter(|(name, _)| !satisfied.contains(name) && !VERSIONED_ENGINE_TYPES.contains(name))
            .map(|(name, _)| {
                format!(
                    "active_skill_types: missing engine type {name:?}; it matches no installed type"
                )
            })
            .collect();
        diagnostics.sort_unstable();
        Ok(Self(Some(Arc::new(PackageTypes {
            by_name,
            by_index,
            diagnostics,
            missing,
        }))))
    }

    /// Resolves a package row index. Zero and out-of-range indices match nothing.
    pub fn from_index(&self, index: u32) -> SkillTypes {
        self.0
            .as_ref()
            .and_then(|table| table.by_index.get(index.wrapping_sub(1) as usize))
            .cloned()
            .unwrap_or(SkillTypes::NONE)
    }

    /// Missing named types retain their reserved bit so a positive rule naming
    /// one does not become an unrestricted empty filter. Other unknown names
    /// return `None`.
    pub fn from_name(&self, name: &str) -> Option<SkillTypes> {
        self.0
            .as_ref()
            .and_then(|table| {
                table
                    .by_name
                    .binary_search_by(|(candidate, _)| candidate.as_str().cmp(name))
                    .ok()
                    .map(|i| table.by_name[i].1.clone())
                    .or_else(|| {
                        LEGACY_TYPE_ALIASES.iter().find_map(|(legacy, successor)| {
                            (*legacy == name).then(|| {
                                table
                                    .by_name
                                    .binary_search_by(|(c, _)| c.as_str().cmp(successor))
                                    .ok()
                                    .map(|i| table.by_name[i].1.clone())
                            })?
                        })
                    })
            })
            .or_else(|| {
                named_constants()
                    .iter()
                    .find(|(candidate, _)| *candidate == name)
                    .map(|(_, bits)| bits.clone())
            })
    }

    /// Available names in this set, sorted by name.
    pub fn names(&self, types: &SkillTypes) -> Vec<&str> {
        if let Some(table) = &self.0 {
            return table
                .by_name
                .iter()
                .filter(|(_, bits)| types.intersects(bits))
                .map(|(name, _)| name.as_str())
                .collect();
        }
        let mut names: Vec<_> = named_constants()
            .iter()
            .filter(|(_, bits)| types.intersects(bits))
            .map(|(name, _)| *name)
            .collect();
        names.sort_unstable();
        names
    }

    /// Named engine types absent from this package, in name order.
    pub fn diagnostics(&self) -> &[String] {
        self.0.as_ref().map_or(&[], |table| &table.diagnostics)
    }

    fn missing_words(&self) -> &[u64; LEGACY_WORDS] {
        const NONE: [u64; LEGACY_WORDS] = [0; LEGACY_WORDS];
        self.0.as_ref().map_or(&NONE, |table| &table.missing)
    }

    /// Tests for shared types, excluding any named type missing from this package.
    pub fn intersects(&self, types: &SkillTypes, other: impl Borrow<SkillTypes>) -> bool {
        types.intersects_masked(other.borrow(), self.missing_words())
    }

    /// Tests that every requested type is present and not missing from this package.
    pub fn contains(&self, types: &SkillTypes, other: impl Borrow<SkillTypes>) -> bool {
        types.contains_masked(other.borrow(), self.missing_words())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(names: &[&str]) -> Vec<ActiveSkillTypeDef> {
        names
            .iter()
            .enumerate()
            .map(|(i, id)| ActiveSkillTypeDef {
                id: (*id).into(),
                index: i as u32 + 1,
            })
            .collect()
    }

    pub(super) fn synthetic_rows() -> Vec<ActiveSkillTypeDef> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/synthetic-pack/base/active_skill_types.json");
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    fn synthetic_table() -> SkillTypeTable {
        SkillTypeTable::new(&synthetic_rows()).unwrap()
    }

    #[test]
    fn lookup_covers_low_and_high_ids() {
        let table = synthetic_table();
        assert_eq!(
            table.from_name("Attack"),
            Some(crate::skill::SkillTypes::ATTACK)
        );
        assert_eq!(
            table.from_name("Persistent"),
            Some(crate::skill::SkillTypes::PERSISTENT)
        );
        assert_eq!(table.from_name("SyntheticEcho"), Some(table.from_index(49)));
        assert_eq!(table.from_name("NotAType"), None);
    }

    #[test]
    fn names_invert_the_lookup() {
        use crate::skill::SkillTypes;
        let table = synthetic_table();
        let types = SkillTypes::ATTACK | table.from_name("Persistent").unwrap();
        assert_eq!(table.names(&types), ["Attack", "Persistent"]);
        assert!(table.names(&SkillTypes::NONE).is_empty());
    }

    #[test]
    fn named_constants_resolve_by_name_and_package_index() {
        let mut rows = synthetic_rows();
        let old_table = SkillTypeTable::new(&rows).unwrap();
        assert_eq!(
            old_table.from_name("ThrowsTrap"),
            Some(SkillTypes::THROWS_TRAP)
        );
        assert!(!old_table.intersects(&SkillTypes::TRAPPED, SkillTypes::THROWS_TRAP));
        assert!(!old_table.intersects(&SkillTypes::THROWS_TRAP, SkillTypes::THROWS_TRAP));
        rows.push(ActiveSkillTypeDef {
            id: "ThrowsTrap".into(),
            index: rows.len() as u32 + 1,
        });
        let table = SkillTypeTable::new(&rows).unwrap();
        for (name, constant) in named_constants() {
            let index = rows.iter().find(|row| row.id == *name).unwrap().index;
            assert_eq!(table.from_index(index), constant.clone(), "{name}");
            assert_eq!(table.from_name(name), Some(constant.clone()), "{name}");
        }
        assert_eq!(crate::skill::SkillTypes::NONE.index(), None);
        let two = crate::skill::SkillTypes::ATTACK | crate::skill::SkillTypes::SPELL;
        assert_eq!(two.index(), None);
    }

    #[test]
    fn malformed_tables_are_refused() {
        assert!(SkillTypeTable::new(&rows(&["Attack", "Attack"])).is_err());
        assert!(SkillTypeTable::new(&rows(&[""])).is_err());
        assert!(SkillTypeTable::new(&rows(&[" "])).is_err());
        let mut gap = synthetic_rows();
        gap[3].index = 99;
        assert!(SkillTypeTable::new(&gap).err().unwrap().contains("row 3"));
        assert!(SkillTypeTable::new(&[]).is_err());
    }

    #[test]
    fn standalone_table_resolves_only_engine_types() {
        let table = SkillTypeTable::default();
        assert_eq!(table.from_name("Attack"), Some(SkillTypes::ATTACK));
        assert_eq!(table.from_name("SyntheticEcho"), None);
        assert_eq!(table.from_index(1), SkillTypes::NONE);
        assert_eq!(table.names(&SkillTypes::ATTACK), ["Attack"]);
    }

    #[test]
    fn poe2_1_0_skill_type_renames_bind_legacy_engine_and_compat_names() {
        let table = SkillTypeTable::new(&rows(&[
            "Attack",
            "Strike",
            "TriggersOtherSkill",
            "TriggeredByTrap",
            "ShieldSkill",
        ]))
        .unwrap();
        assert_eq!(
            table.from_name("Strike"),
            Some(SkillTypes::MELEE_SINGLE_TARGET)
        );
        assert_eq!(
            table.from_name("MeleeSingleTarget"),
            Some(SkillTypes::MELEE_SINGLE_TARGET)
        );
        assert!(table.contains(
            &SkillTypes::MELEE_SINGLE_TARGET,
            SkillTypes::MELEE_SINGLE_TARGET
        ));
        assert_eq!(
            table.from_name("TriggersOtherSkill"),
            Some(SkillTypes::TRIGGERS)
        );
        assert!(table.contains(&SkillTypes::TRIGGERS, SkillTypes::TRIGGERS));
        assert_eq!(
            table.from_name("TriggeredByTrap"),
            Some(SkillTypes::TRAPPED)
        );
        assert!(table.contains(&SkillTypes::TRAPPED, SkillTypes::TRAPPED));
        assert_eq!(
            table.from_name("RequiresShield"),
            table.from_name("ShieldSkill")
        );
        assert!(table.from_name("ShieldSkill").is_some());
        assert!(
            !table
                .diagnostics()
                .iter()
                .any(|d| d.contains("MeleeSingleTarget")
                    || d.contains("Triggers")
                    || d.contains("Trapped"))
        );
    }
}

#[cfg(test)]
mod runtime_table_regressions {
    use std::hash::{Hash, Hasher};

    use super::{SkillTypeTable, tests::synthetic_rows};
    use crate::{catalog::skill_types::ActiveSkillTypeDef, skill::SkillTypes};

    fn reindex(rows: &mut [ActiveSkillTypeDef]) {
        for (i, row) in rows.iter_mut().enumerate() {
            row.index = i as u32 + 1;
        }
    }

    fn assert_rows(table: &SkillTypeTable, rows: &[ActiveSkillTypeDef]) {
        for row in rows {
            let bits = table.from_index(row.index);
            assert!(!bits.is_empty(), "{}", row.id);
            assert_eq!(table.from_name(&row.id), Some(bits.clone()));
            assert_eq!(table.names(&bits), [row.id.as_str()]);
        }
    }

    #[test]
    fn row_inserted_before_attack_keeps_name_meaning() {
        let mut rows = synthetic_rows();
        rows.insert(
            0,
            ActiveSkillTypeDef {
                id: "NewType".into(),
                index: 0,
            },
        );
        reindex(&mut rows);
        let table = SkillTypeTable::new(&rows).unwrap();
        assert_rows(&table, &rows);
        assert_eq!(table.from_index(2), SkillTypes::ATTACK);
        assert!(!table.intersects(&table.from_index(1), SkillTypes::ATTACK));
        assert_eq!(table.names(&SkillTypes::ATTACK), ["Attack"]);
    }

    #[test]
    fn table_with_330_rows_keeps_all_bits() {
        let mut rows = synthetic_rows();
        while rows.len() < 330 {
            rows.push(ActiveSkillTypeDef {
                id: format!("NewType{}", rows.len()),
                index: 0,
            });
        }
        reindex(&mut rows);
        let table = SkillTypeTable::new(&rows).unwrap();
        assert_rows(&table, &rows);
        let combined = table.from_index(1) | table.from_index(330);
        assert!(table.contains(&combined, SkillTypes::ATTACK));
        assert!(table.contains(&combined, table.from_index(330)));
        assert!(!table.contains(&combined, table.from_index(329)));
        assert!(!table.contains(&SkillTypes::ATTACK, table.from_index(330)));
        assert_eq!(table.names(&combined), ["Attack", "NewType329"]);
        assert_eq!(combined.words().len(), 6);
        assert_eq!(table.from_index(331), SkillTypes::NONE);
        let high = table.from_index(330);
        let mut accumulated = SkillTypes::ATTACK;
        accumulated |= high.clone();
        accumulated |= SkillTypes::SPELL;
        let reversed = high | SkillTypes::SPELL | SkillTypes::ATTACK;
        assert_eq!(accumulated, reversed);
        let hash = |bits: &SkillTypes| {
            let mut hasher = std::hash::DefaultHasher::new();
            bits.hash(&mut hasher);
            hasher.finish()
        };
        assert_eq!(hash(&accumulated), hash(&reversed));
        assert_eq!(format!("{accumulated:?}"), format!("{reversed:?}"));
    }

    #[test]
    fn different_tables_coexist_with_independent_names_and_missing_masks() {
        let mut rows = synthetic_rows();
        let complete = SkillTypeTable::new(&rows).unwrap();
        rows.retain(|row| row.id != "Companion" && row.id != "SyntheticEcho");
        reindex(&mut rows);
        let table = SkillTypeTable::new(&rows).unwrap();
        assert_rows(&table, &rows);
        assert!(table.from_name("SyntheticEcho").is_none());
        let echo = complete.from_name("SyntheticEcho").unwrap();
        assert_eq!(complete.names(&echo), ["SyntheticEcho"]);
        for row in &rows {
            assert!(!table.intersects(&table.from_index(row.index), SkillTypes::COMPANION));
        }
        assert!(table.names(&SkillTypes::COMPANION).is_empty());
        assert!(!table.intersects(&SkillTypes::COMPANION, SkillTypes::COMPANION));
        assert!(!table.contains(&SkillTypes::COMPANION, SkillTypes::COMPANION));
        assert!(!SkillTypes::COMPANION.is_empty());
        let mixed = SkillTypes::ATTACK | SkillTypes::COMPANION;
        assert!(table.intersects(&mixed, SkillTypes::ATTACK));
        assert!(!table.intersects(&mixed, SkillTypes::SPELL));
        assert!(!table.intersects(&mixed, SkillTypes::COMPANION));
        assert!(table.contains(&mixed, SkillTypes::ATTACK));
        assert!(!table.contains(&mixed, &mixed));
        assert!(!table.contains(&SkillTypes::ATTACK, &mixed));
        assert!(table.contains(&mixed, SkillTypes::NONE));
        // A missing type is never NONE: an empty positive modifier tag is unrestricted.
        assert_eq!(table.from_name("Companion"), Some(SkillTypes::COMPANION));
        assert!(complete.intersects(&SkillTypes::COMPANION, SkillTypes::COMPANION));
        assert!(complete.contains(&mixed, &mixed));
        assert_eq!(complete.names(&SkillTypes::COMPANION), ["Companion"]);
        assert!(complete.diagnostics().is_empty());
        assert_eq!(
            table.diagnostics(),
            ["active_skill_types: missing engine type \"Companion\"; it matches no installed type"]
        );
    }

    #[test]
    fn legacy_table_preserves_every_mask_and_debug_byte() {
        // Historical engine layout: reserve the named bits and fill the
        // remaining legacy positions with data-only types.
        let rows: Vec<_> = (1..=320)
            .map(|index| ActiveSkillTypeDef {
                id: super::named_constants()
                    .iter()
                    .find(|(_, bits)| bits.index() == Some(index))
                    .map_or_else(|| format!("LegacyType{index}"), |(name, _)| (*name).into()),
                index,
            })
            .collect();
        let table = SkillTypeTable::new(&rows).unwrap();
        for row in rows {
            let mut words = [0u64; 5];
            words[(row.index as usize - 1) / 64] = 1 << ((row.index - 1) % 64);
            let expected = if words[1..].iter().all(|word| *word == 0) {
                format!("SkillTypes({})", words[0])
            } else {
                format!("SkillTypes({words:?})")
            };
            let bits = table.from_name(&row.id).unwrap();
            assert_eq!(bits.words(), words, "{}", row.id);
            let mut old_hash = std::hash::DefaultHasher::new();
            words.hash(&mut old_hash);
            let mut new_hash = std::hash::DefaultHasher::new();
            bits.hash(&mut new_hash);
            assert_eq!(old_hash.finish(), new_hash.finish(), "{} hash", row.id);
            assert_eq!(format!("{bits:?}"), expected, "{}", row.id);
        }
    }
}
