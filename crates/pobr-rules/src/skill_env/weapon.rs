//! Weapon/unarmed base contribution semantics (engine-semantics layer).
//!
//! Moved from `pobr-build`'s `item/weapon.rs`: an attack skill's weapon base →
//! `WeaponContribution` (physical hit damage + attack rate + crit chance + weapon
//! ModFlags bits), driven entirely by lookup traits + the equipment view so the same
//! logic can be reused without `Build`/`BuildData`.

use pobr_data::catalog::{GrantedEffectDef, ModStat, WeaponBaseStats};
use pobr_data::constants::DamageType;
use pobr_data::item::{EquipmentSlot, Item};
use pobr_data::modifier::ModFlags;

use crate::skill_env::item_text::{
    item_local_defences, parse_weapon_local_crit, weapon_has_no_physical_damage,
    weapon_local_attack_speed, weapon_local_phys_adds, weapon_local_phys_inc, weapon_mod_texts,
};
use crate::skill_env::lookup::{
    ArmourBaseLookup, BaseItemLookup, EffectLookup, EquipmentView, UnarmedDataLookup,
    WeaponBaseLookup, WeaponTypeLookup,
};
use crate::skill_env::resolve::ResolvedSkillLevel;

/// WeaponTypes gives the undivided base. Hidden Mods entries split that
/// range, add flat damage, or do both. They never apply to an item's rolls.
#[derive(Debug, Clone, PartialEq)]
pub struct WeaponDamage {
    pub physical: [f64; 2],
    pub other: Vec<(DamageType, f64, f64)>,
}

impl WeaponDamage {
    pub fn from_implicits<'a>(
        base: &WeaponBaseStats,
        stats: impl Iterator<Item = &'a ModStat>,
    ) -> Option<Self> {
        let mut shares = [0_u32; 4];
        let mut added = [[0_u32; 2]; 4];
        let mut found = false;
        for stat in stats {
            let Some(name) = stat.stat_id.strip_prefix("local_weapon_implicit_hidden_") else {
                continue;
            };
            if stat.min != stat.max {
                return None;
            }
            let value = u32::try_from(stat.min).ok()?;
            let (field, kind) = if let Some(kind) = name.strip_prefix("%_base_damage_is_") {
                (None, kind)
            } else {
                let part = name.strip_prefix("added_")?.strip_suffix("_damage")?;
                let (bound, kind) = part.split_once('_')?;
                (
                    Some(match bound {
                        "minimum" => 0,
                        "maximum" => 1,
                        _ => return None,
                    }),
                    kind,
                )
            };
            let index = match kind {
                "fire" => 0,
                "cold" => 1,
                "lightning" => 2,
                "chaos" => 3,
                _ => return None,
            };
            let target = match field {
                None => &mut shares[index],
                Some(i) => &mut added[index][i],
            };
            *target = target.checked_add(value)?;
            found = true;
        }
        if !found {
            return None;
        }
        let remaining = shares
            .iter()
            .try_fold(100u32, |n, &pct| n.checked_sub(pct))?;
        // Truncate each type independently, including the physical remainder.
        let split = |pct: u32| {
            [base.physical_min, base.physical_max]
                .map(|damage| (u64::from(damage) * u64::from(pct) / 100) as f64)
        };
        let mut other = Vec::new();
        for (i, kind) in [
            DamageType::Fire,
            DamageType::Cold,
            DamageType::Lightning,
            DamageType::Chaos,
        ]
        .into_iter()
        .enumerate()
        {
            let [lo, hi] = split(shares[i]);
            let min = lo + f64::from(added[i][0]);
            let max = hi + f64::from(added[i][1]);
            if min > max {
                return None;
            }
            if max > 0.0 {
                other.push((kind, min, max));
            }
        }
        Some(Self {
            physical: split(remaining),
            other,
        })
    }
}

/// A copy of the weapon carries both its innate nonphysical damage and its
/// local added damage. Ordinary attacks receive the rolls from item ingestion.
pub fn copied_weapon_damage(
    item: &Item,
    data: &dyn WeaponItemLookup,
) -> Vec<(DamageType, f64, f64)> {
    let intrinsic = data.intrinsic_damage(&item.base.to_string());
    [
        DamageType::Fire,
        DamageType::Cold,
        DamageType::Lightning,
        DamageType::Chaos,
    ]
    .into_iter()
    .filter_map(|kind| {
        let (mut min, mut max) = pobr_item::local::weapon_local_added_damage(item, kind);
        if let Some(&(_, lo, hi)) =
            intrinsic.and_then(|base| base.other.iter().find(|r| r.0 == kind))
        {
            min += lo;
            max += hi;
        }
        (min != 0.0 || max != 0.0).then_some((kind, min, max))
    })
    .collect()
}

/// An attack skill's weapon base contribution: physical hit damage (quality already
/// applied) + attack rate + crit chance.
#[derive(Debug, Clone, Copy)]
pub struct WeaponContribution {
    pub phys_min: f64,
    pub phys_max: f64,
    pub attack_rate: f64,
    pub crit_chance: f64,
    /// This weapon source's ModFlags weapon bits (matching vendor's `getWeaponFlags`,
    /// derived from `weapon_types.json` via [`ModFlags::weapon_flags`]). Consumed by T2
    /// hand_pass's per-hand cfg weapon-bit replacement (`WeaponBase::flags` →
    /// `replace_weapon_flags`).
    pub flags: ModFlags,
    /// Base weapon strike range in game distance units (decimetres; /10 gives metres).
    pub range: f64,
}

/// The lookup surface weapon contribution resolution needs.
pub trait WeaponContributionLookup:
    WeaponItemLookup + ArmourBaseLookup + UnarmedDataLookup + EffectLookup
{
    /// Upcast helper for the narrower [`WeaponItemLookup`] view.
    fn as_weapon_item_lookup(&self) -> &dyn WeaponItemLookup;
}
impl<T> WeaponContributionLookup for T
where
    T: WeaponItemLookup + ArmourBaseLookup + UnarmedDataLookup + EffectLookup,
{
    fn as_weapon_item_lookup(&self) -> &dyn WeaponItemLookup {
        self
    }
}

/// Whether the attack draws its base damage from the shield stat set.
pub fn uses_shield_attack_source(effect: &GrantedEffectDef, skill: &ResolvedSkillLevel) -> bool {
    effect.is_non_weapon_attack()
        || skill
            .base_damage
            .iter()
            .any(|stat| match stat.stat.as_str() {
                "replace_off_hand_unarmed_attack_stats_with_shield_type" => true,
                // Mounted Charge has the off-hand unarmed replacement flag but
                // no off-hand damage stats or shield requirement. Its Charge
                // and Explosion apply their attack multipliers to weapon damage.
                "replace_off_hand_unarmed_attack_stats_with_shield_wieldable_type" => {
                    effect.id != "MountedChargePlayer"
                }
                _ => false,
            })
}

/// Resolves the main weapon's (Weapon1) base contribution to an **attack skill**,
/// mirroring PoB2's `CalcSetup.lua` weaponData assembly. Returns `None` for a spell
/// skill / no weapon equipped / unknown base (spells don't use weapon damage).
///
/// - Physical damage = base `DamageMin/Max` × `(1 + quality/100)` (quality only affects
///   physical, matching PoB semantics);
/// - Attack rate = `1000 / speed_ms`; crit chance = `crit_chance / 100` (`.dat` raw value ×100).
///
/// Slice boundary: local mods (the weapon's own "increased % physical / flat added")
/// don't yet apply to the weapon base individually — this currently only establishes the
/// **bare-item base** semantics (roadmap chain A #1 acceptance: bare-item attack build
/// DPS aligned); local vs. global mod separation is a later slice.
pub fn weapon_contribution(
    equipment: &dyn EquipmentView,
    data: &dyn WeaponContributionLookup,
    class_name: &str,
    main_skill_id: &str,
    skill: &ResolvedSkillLevel,
) -> Option<WeaponContribution> {
    let effect = data.effect(main_skill_id)?;
    // Only attack skills use weapon damage (spells use stat-set spell base damage).
    if !effect.is_attack() {
        return None;
    }
    if uses_shield_attack_source(effect, skill) {
        return Some(non_weapon_attack_contribution(skill, equipment, data));
    }
    // No main-hand weapon → unarmed (PoB2's `data.unarmedWeaponData[classId]`): physical
    // 2–N (per class), attack rate 1.65, crit 5%. Gives unarmed attack/channel skills
    // (e.g. Flame Breath, Monk) a nonzero base damage.
    let Some(item) = equipment.item(EquipmentSlot::Weapon1) else {
        return Some(unarmed_contribution(data, class_name));
    };
    weapon_item_contribution(item, WeaponContributionLookup::as_weapon_item_lookup(data))
}

/// A single weapon entry → weapon source contribution (shared semantics for MH/OH,
/// mirroring PoB2's `CalcSetup.lua` weaponData).
///
/// - Physical damage = (base + local adds) × (1 + local increased%) × (1 + quality/100);
/// - Attack rate = `1000 / speed_ms × (1 + local attack-speed%)`;
/// - Crit chance = `(base crit + local flat) × (1 + local increased%)`, rounded to two decimals;
/// - Weapon bits derived from **this item's** own base category (matching vendor's
///   getWeaponFlags; the same `weapon_types.json` table as the cfg side's
///   `weapon_cfg_flags`, so the Weapon1 item's bits match the global cfg bits).
///
/// Local physical/attack-speed mods form an independent multiplier zone (multiplied
/// against global, not folded into the global additive bucket); the hand source slot
/// that consumes this contribution must strip the same-named local mods at add_item time
/// to avoid double-counting. Returns `None` for a non-weapon base (shield/quiver/foci etc.).
/// The lookup surface [`weapon_item_contribution`] needs (item's own base + type bits).
pub trait WeaponItemLookup: WeaponBaseLookup + BaseItemLookup + WeaponTypeLookup {
    /// Upcast helper: trait objects can't be re-sliced, so `WeaponContributionLookup`
    /// callers route through this to get the narrower view.
    fn as_weapon_item_lookup(&self) -> &dyn WeaponItemLookup;
}
impl<T: WeaponBaseLookup + BaseItemLookup + WeaponTypeLookup> WeaponItemLookup for T {
    fn as_weapon_item_lookup(&self) -> &dyn WeaponItemLookup {
        self
    }
}

pub fn weapon_item_contribution(
    item: &Item,
    data: &dyn WeaponItemLookup,
) -> Option<WeaponContribution> {
    let name = item.base.to_string();
    let w = data.weapon_base(&name)?;
    let quality = 1.0 + f64::from(item.quality) / 100.0;
    let (local_add_min, local_add_max) = weapon_local_phys_adds(item);
    let local_inc = 1.0 + weapon_local_phys_inc(item) / 100.0;
    let local_as = 1.0 + weapon_local_attack_speed(item) / 100.0;
    let mut crit_base = f64::from(w.crit_chance) / 100.0;
    let mut crit_inc = 0.0;
    let mut crit_override = None;
    for (kind, value) in weapon_mod_texts(item).filter_map(|t| parse_weapon_local_crit(t)) {
        match kind {
            pobr_data::modifier::ModType::Base => crit_base += value,
            pobr_data::modifier::ModType::Inc => crit_inc += value,
            pobr_data::modifier::ModType::Override => crit_override = Some(value),
            _ => unreachable!("local crit parser only returns BASE, INC, or OVERRIDE"),
        }
    }
    let base_rate = if w.speed_ms > 0 {
        1000.0 / f64::from(w.speed_ms)
    } else {
        0.0
    };
    let flags = data
        .base_item(&name)
        .and_then(|def| data.weapon_type_info(&def.item_class))
        .map(|wt| ModFlags::weapon_flags(&wt.id, &wt.flag, wt.one_hand, wt.melee))
        .unwrap_or(ModFlags::NONE);
    let (phys_min, phys_max) = if weapon_has_no_physical_damage(item) {
        (0.0, 0.0)
    } else {
        let [min, max] = data.intrinsic_damage(&name).map_or(
            [f64::from(w.physical_min), f64::from(w.physical_max)],
            |damage| damage.physical,
        );
        (
            (min + local_add_min) * local_inc * quality,
            (max + local_add_max) * local_inc * quality,
        )
    };
    Some(WeaponContribution {
        phys_min,
        phys_max,
        attack_rate: base_rate * local_as,
        // Item.lua's weaponData.CritChance is rounded to two decimal places
        // before global increases and per-hand hit-chance corrections.
        crit_chance: crit_override.unwrap_or_else(|| {
            ((crit_base * (1.0 + crit_inc / 100.0) * 100.0) + 0.5).floor() / 100.0
        }),
        flags,
        range: f64::from(w.range),
    })
}

/// Whether both equipped weapons can be held in one hand. Giant's Blood
/// changes permitted grip only: each weapon retains its original type flags.
pub fn can_dual_wield(
    equipment: &dyn EquipmentView,
    data: &dyn WeaponItemLookup,
    giants_blood: bool,
) -> bool {
    [EquipmentSlot::Weapon1, EquipmentSlot::Weapon2]
        .into_iter()
        .all(|slot| {
            let Some(item) = equipment.item(slot) else {
                return false;
            };
            data.weapon_base(&item.base.to_string()).is_some()
                && data.base_item(&item.base.to_string()).is_some_and(|base| {
                    data.weapon_type_info(&base.item_class).is_some_and(|kind| {
                        kind.one_hand
                            || (giants_blood
                                && matches!(
                                    base.item_class.as_str(),
                                    "Two Hand Axe" | "Two Hand Mace" | "Two Hand Sword"
                                ))
                    })
                })
        })
}

/// Dual-wielding off-hand source with ordinary one-handed weapon eligibility.
/// Call [`dual_wield_off_hand_contribution_with_giants_blood`] when the
/// caller also resolves Giant's Blood.
pub fn dual_wield_off_hand_contribution(
    equipment: &dyn EquipmentView,
    data: &dyn WeaponContributionLookup,
    main_effect: Option<&pobr_data::catalog::GrantedEffectDef>,
) -> Option<WeaponContribution> {
    dual_wield_off_hand_contribution_with_giants_blood(equipment, data, main_effect, false)
}

/// Dual-wielding off-hand (Weapon2) weapon source (matching vendor
/// `CalcOffence.lua:2369-2449`'s weapon2Attack pass source assembly). Produced when
/// all of the following hold:
///
/// - The main skill is a **weapon attack** (not a spell, not a non-weapon attack like
///   Shield Wall — the latter's off-hand source is assembled separately by
///   [`non_weapon_attack_contribution`]);
/// - Both hands have weapons permitted in one hand by [`can_dual_wield`].
///   Callers preparing sources before modifier resolution may pass `true`
///   for Giant's Blood, then retire that candidate if the final source flag
///   is absent. Shields, quivers and foci never supply a second weapon.
///
/// Slice notes (TODO(parity), a known vendor behavior difference):
/// - vendor also trims this pass by the skill's weapon restrictions (a `weaponTypes`
///   allowlist); PoBR doesn't model weapon restrictions, and approximates it as
///   "dual wielding always produces one";
pub fn dual_wield_off_hand_contribution_with_giants_blood(
    equipment: &dyn EquipmentView,
    data: &dyn WeaponContributionLookup,
    main_effect: Option<&pobr_data::catalog::GrantedEffectDef>,
    giants_blood: bool,
) -> Option<WeaponContribution> {
    let is_weapon_attack = main_effect
        .map(|e| e.is_attack() && !e.is_non_weapon_attack())
        .unwrap_or(false);
    if !is_weapon_attack {
        return None;
    }
    if !can_dual_wield(
        equipment,
        WeaponContributionLookup::as_weapon_item_lookup(data),
        giants_blood,
    ) {
        return None;
    }
    let off = equipment.item(EquipmentSlot::Weapon2)?;
    weapon_item_contribution(off, WeaponContributionLookup::as_weapon_item_lookup(data))
}

/// The weapon source contribution for a non-weapon attack (e.g. Shield Wall): base
/// physical damage comes from the skill's own off-hand stat-set
/// (`off_hand_weapon_minimum/maximum_physical_damage`), attack rate uses the skill's
/// attack time (`1/use_time_s`), crit uses the skill's own `crit_chance`. Matches PoB2
/// CalcOffence L2418-2431 (`source.PhysicalMin = setOffHandPhysicalMin`,
/// `source.AttackRate = 1000/attackTime`).
///
/// `baseMultiplier` (the skill's damage multiplier, e.g. Shield Wall's 0.65) is applied
/// by the caller at `phys × dmg_mult`, the same semantics as a normal weapon attack —
/// so this only returns the bare off-hand base damage **before** the multiplier.
pub fn non_weapon_attack_contribution(
    skill: &ResolvedSkillLevel,
    equipment: &dyn EquipmentView,
    data: &dyn ArmourBaseLookup,
) -> WeaponContribution {
    let mut phys_min = 0.0;
    let mut phys_max = 0.0;
    for ds in &skill.base_damage {
        match ds.stat.as_str() {
            "off_hand_weapon_minimum_physical_damage" => phys_min += ds.value,
            "off_hand_weapon_maximum_physical_damage" => phys_max += ds.value,
            // "Physical Damage per N Armour/Evasion on Shield": each
            // complete group contributes to the shield attack's base damage.
            stat if let Some((is_max, mult)) = per_shield_defence_scale(stat, equipment, data) => {
                if is_max {
                    phys_max += ds.value * mult;
                } else {
                    phys_min += ds.value * mult;
                }
            }
            _ => {}
        }
    }
    let attack_rate = skill
        .use_time_s
        .filter(|&t| t > 0.0)
        .map_or_default(|t| 1.0 / t);
    WeaponContribution {
        phys_min,
        phys_max,
        attack_rate,
        crit_chance: skill.crit_chance.unwrap_or(0.0) / 100.0,
        // Non-weapon attack (shield attack): the damage source is the skill's own
        // off-hand stat-set rather than a weapon item, so there's no weapon type bit
        // (vendor's weaponData 2 goes through the dedicated shieldAttack path).
        flags: ModFlags::NONE,
        range: 0.0,
    }
}

/// Parses a per-X added physical stat shaped like
/// `off_hand_<minimum|maximum>_added_physical_damage_per_<N>_shield_<armour|evasion|...>`,
/// returning `(whether it's maximum, scale factor = floor(shield defence value / N))`. Returns
/// `None` for any other form.
///
/// Matches PoB2 SkillStatMap's `{ type = "PerStat", stat = "ArmourOnWeapon 2", div = N }`
/// — the scaling source is the **off-hand's own** (the shield in Weapon2) armour/evasion/energy
/// shield (including its local boosts), not the global total defence. Generic: covers
/// the whole family of per_5/per_15_shield_armour/evasion/energy_shield mods.
pub fn per_shield_defence_scale(
    stat: &str,
    equipment: &dyn EquipmentView,
    data: &dyn ArmourBaseLookup,
) -> Option<(bool, f64)> {
    typed_shield_defence_scale(stat, "physical", equipment, data)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ShieldDefenceKind {
    Armour,
    Evasion,
    EnergyShield,
    ArmourAndEvasion,
}

/// Parses `off_hand_<minimum|maximum>_added_<damage_type>_damage_per_<N>_shield_<defence>`,
/// returning `(damage_type, is_max, divisor, defence_kind)`.
pub(crate) fn parse_per_shield_defence_stat(
    stat: &str,
) -> Option<(&str, bool, f64, ShieldDefenceKind)> {
    let rest = stat.strip_prefix("off_hand_")?;
    let (is_max, rest) = if let Some(r) = rest.strip_prefix("maximum_added_") {
        (true, r)
    } else {
        (false, rest.strip_prefix("minimum_added_")?)
    };
    let (damage_type, rest) = rest.split_once("_damage_per_")?;
    if !matches!(
        damage_type,
        "physical" | "fire" | "cold" | "lightning" | "chaos"
    ) {
        return None;
    }
    let (n_str, defence) = rest.split_once("_shield_")?;
    let div: f64 = n_str.parse().ok()?;
    if div <= 0.0 {
        return None;
    }
    let kind = match defence {
        "armour" => ShieldDefenceKind::Armour,
        "evasion" | "evasion_rating" => ShieldDefenceKind::Evasion,
        "energy_shield" => ShieldDefenceKind::EnergyShield,
        "armour_and_evasion" | "armour_and_evasion_rating" => ShieldDefenceKind::ArmourAndEvasion,
        _ => return None,
    };
    Some((damage_type, is_max, div, kind))
}

fn typed_shield_defence_scale(
    stat: &str,
    damage_type: &str,
    equipment: &dyn EquipmentView,
    data: &dyn ArmourBaseLookup,
) -> Option<(bool, f64)> {
    let (parsed_type, is_max, div, kind) = parse_per_shield_defence_stat(stat)?;
    if parsed_type != damage_type {
        return None;
    }
    let defence_value = match kind {
        ShieldDefenceKind::Armour => off_hand_defence(equipment, data, 0),
        ShieldDefenceKind::Evasion => off_hand_defence(equipment, data, 1),
        ShieldDefenceKind::EnergyShield => off_hand_defence(equipment, data, 2),
        ShieldDefenceKind::ArmourAndEvasion => {
            off_hand_defence(equipment, data, 0) + off_hand_defence(equipment, data, 1)
        }
    };
    Some((is_max, (defence_value / div).floor()))
}

/// Shield attacks can provide elemental base damage as well as physical
/// damage. Magma Spray supplies fire damage and more fire per complete
/// fifteen Armour/Evasion on the shield. AddedDamage applies the skill's
/// damage multiplier to these flat values, just once.
pub fn shield_elemental_damage_modifiers(
    skill_id: &str,
    skill: &ResolvedSkillLevel,
    equipment: &dyn EquipmentView,
    data: &dyn ArmourBaseLookup,
) -> Vec<crate::Modifier> {
    use pobr_data::modifier::ModType;
    use pobr_data::source::{ModifierSource, SourceId, SourceKind};
    let mut mods = Vec::new();
    for kind in ["Fire", "Cold", "Lightning", "Chaos"] {
        let lower = kind.to_lowercase();
        for stat in &skill.base_damage {
            let part = if stat.stat == format!("off_hand_weapon_minimum_{lower}_damage") {
                Some((false, 1.0))
            } else if stat.stat == format!("off_hand_weapon_maximum_{lower}_damage") {
                Some((true, 1.0))
            } else {
                typed_shield_defence_scale(&stat.stat, &lower, equipment, data)
            };
            if let Some((is_max, scale)) = part {
                let bound = if is_max { "Max" } else { "Min" };
                mods.push(
                    crate::Modifier::number(
                        format!("{kind}Damage{bound}"),
                        ModType::Base,
                        stat.value * scale,
                    )
                    .with_origin(
                        ModifierSource::new(SourceId::new(
                            SourceKind::SkillGem,
                            format!("skill.{skill_id}.{}", stat.stat),
                        ))
                        .with_raw_text(stat.stat.clone()),
                    ),
                );
            }
        }
    }
    mods
}

/// The off-hand's own (the shield in [`EquipmentSlot::Weapon2`]) defence value (`idx`
/// 0=armour/1=evasion/2=energy shield), before global modifiers. Shares the
/// defence panel's base recomputation and displayed-value fallback through
/// [`item_local_defences`].
pub fn off_hand_defence(
    equipment: &dyn EquipmentView,
    data: &dyn ArmourBaseLookup,
    idx: usize,
) -> f64 {
    let Some(item) = equipment.item(EquipmentSlot::Weapon2) else {
        return 0.0;
    };
    item_local_defences(item, data, equipment.player_level()).map_or_default(|values| values[idx])
}

/// Unarmed weapon contribution (PoB2's `data.unarmedWeaponData[classId]`): the attack
/// skill base when there's no main-hand weapon.
///
/// The committed unarmed table stores crit as a legacy fraction (0.05 = 5%);
/// convert to percentage points once at this boundary, matching armed weapon
/// contributions and PoB2 Data.lua's `unarmedWeaponData.CritChance = 500 / 100`.
pub fn unarmed_contribution(data: &dyn UnarmedDataLookup, class_name: &str) -> WeaponContribution {
    if let Some(e) = data.unarmed_for_class(class_name) {
        return WeaponContribution {
            phys_min: e.physical_min,
            phys_max: e.physical_max,
            attack_rate: e.attack_rate,
            crit_chance: e.crit_chance * 100.0,
            // Unarmed: matching vendor's `weaponData.type = "None"` → only the Unarmed bit (always NONE when the feature is off).
            flags: ModFlags::weapon_flags("None", "Unarmed", true, true),
            range: 0.0,
        };
    }
    // Unknown-class fallback: same values as the old match's "other classes" branch
    // (physical 2–5, attack rate 1.65, crit 5 percentage points) — all 9 known classes hit the table,
    // this branch only guards against an unknown class name (behavior matches the old implementation).
    WeaponContribution {
        phys_min: 2.0,
        phys_max: 5.0,
        attack_rate: 1.65,
        crit_chance: 5.0,
        flags: ModFlags::weapon_flags("None", "Unarmed", true, true),
        range: 0.0,
    }
}

/// Appends unique weapon-category and grip conditions for `info` (`UsingMace`,
/// `UsingMartialWeapon`, `UsingMeleeWeapon`, `UsingOneHandedMelee`/`UsingTwoHandedMelee`).
pub fn push_weapon_type_conditions(
    info: &pobr_data::catalog::WeaponTypeDef,
    vars: &mut Vec<String>,
) {
    let mut push = |cond: &str| {
        if !vars.iter().any(|existing| existing == cond) {
            vars.push(cond.to_string());
        }
    };
    for var in info.conditions() {
        push(&var);
    }
    if !matches!(info.flag.as_str(), "Wand" | "Fishing" | "Unarmed") {
        push("UsingMartialWeapon");
    }
    if info.melee {
        push("UsingMeleeWeapon");
        push(if info.one_hand {
            "UsingOneHandedMelee"
        } else {
            "UsingTwoHandedMelee"
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pobr_data::catalog::UnarmedWeaponDef;

    struct UnarmedTable(UnarmedWeaponDef);

    impl UnarmedDataLookup for UnarmedTable {
        fn unarmed_for_class(&self, name: &str) -> Option<&UnarmedWeaponDef> {
            (self.0.class_name == name).then_some(&self.0)
        }
    }

    #[test]
    fn unarmed_legacy_fraction_converts_once_to_crit_percentage_points() {
        let table = UnarmedTable(UnarmedWeaponDef {
            class_id: 10,
            class_name: "Monk".into(),
            weapon_type: "None".into(),
            attack_rate: 1.65,
            crit_chance: 0.075,
            physical_min: 2.0,
            physical_max: 5.0,
        });
        let known = unarmed_contribution(&table, "Monk");
        assert_eq!(known.crit_chance, 7.5);
        assert_eq!(known.phys_max, 5.0);
        assert_eq!(known.flags, ModFlags::UNARMED);
        let unknown = unarmed_contribution(&table, "Unknown");
        assert_eq!(unknown.crit_chance, 5.0);
        assert_eq!(unknown.flags, ModFlags::UNARMED);
    }

    struct StubWeaponLookup {
        weapon: pobr_data::catalog::WeaponBaseStats,
        base: pobr_data::catalog::BaseItemDef,
        wtype: pobr_data::catalog::WeaponTypeDef,
    }

    impl WeaponBaseLookup for StubWeaponLookup {
        fn weapon_base(&self, base_name: &str) -> Option<&pobr_data::catalog::WeaponBaseStats> {
            (base_name == self.base.name).then_some(&self.weapon)
        }
    }

    impl BaseItemLookup for StubWeaponLookup {
        fn base_item(&self, base_name: &str) -> Option<&pobr_data::catalog::BaseItemDef> {
            (base_name == self.base.name).then_some(&self.base)
        }
    }

    impl WeaponTypeLookup for StubWeaponLookup {
        fn weapon_type_info(&self, item_class: &str) -> Option<&pobr_data::catalog::WeaponTypeDef> {
            (item_class == self.base.item_class).then_some(&self.wtype)
        }
    }

    #[test]
    fn no_physical_damage_zeroes_weapon_physical_contribution_while_keeping_speed() {
        let weapon = pobr_data::catalog::WeaponBaseStats {
            physical_min: 20,
            physical_max: 40,
            speed_ms: 625,
            crit_chance: 500,
            range: 20,
            reload_time_ms: None,
        };
        let lookup = StubWeaponLookup {
            weapon: weapon.clone(),
            base: pobr_data::catalog::BaseItemDef {
                id: "TestSpear".into(),
                name: "Winged Spear".into(),
                item_class: "Spear".into(),
                drop_level: 1,
                width: 1,
                height: 4,
                tags: Vec::new(),
                implicits: Vec::new(),
                mod_domain: 1,
                weapon: Some(weapon),
                armour: None,
                spirit: None,
                charm_buff: Vec::new(),
                utility: None,
                req_str: 0,
                req_dex: 0,
                req_int: 0,
            },
            wtype: pobr_data::catalog::WeaponTypeDef {
                id: "Spear".into(),
                one_hand: true,
                melee: true,
                flag: "Spear".into(),
                label: None,
            },
        };
        let item = Item {
            base: "Winged Spear".into(),
            rarity: pobr_data::item::ItemRarity::Unique,
            quality: 20,
            corrupted: false,
            implicit_texts: Vec::new(),
            modifier_texts: vec![
                "No Physical Damage".into(),
                "Adds 10 to 20 Physical Damage".into(),
                "20% increased Attack Speed".into(),
            ],
            enchant_texts: Vec::new(),
            rolled_defence: Default::default(),
            socketed: Vec::new(),
            parsed_stats: Vec::new(),
            mod_line_meta: Vec::new(),
        };
        let contrib = weapon_item_contribution(&item, &lookup).unwrap();
        assert_eq!(contrib.phys_min, 0.0);
        assert_eq!(contrib.phys_max, 0.0);
        assert!((contrib.attack_rate - 1.6 * 1.2).abs() < 1e-9);
        assert_eq!(contrib.crit_chance, 5.0);
    }
}
