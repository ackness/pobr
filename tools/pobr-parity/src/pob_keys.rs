//! Offline mapping from PoBR display stat IDs to PoB2 output keys.
//!
//! Production code (`pobr-data` / `pobr-core`) knows nothing about PoB2 key
//! names; parity comparisons and coverage scripts resolve them here.

use std::collections::BTreeMap;

use pobr_build::display_catalog::display_catalog_ref;

/// Display stats whose PoB2 output key differs from PoBR's display stat id.
const NON_IDENTITY_KEYS: &[(&str, &str)] = &[
    ("MainHandPhysicalMin", "MainHand.PhysicalMin"),
    ("MainHandPhysicalMax", "MainHand.PhysicalMax"),
    ("MainHandPhysicalEffMult", "MainHand.PhysicalEffMult"),
    ("MainHandFireMin", "MainHand.FireMin"),
    ("MainHandFireMax", "MainHand.FireMax"),
    ("MainHandFireEffMult", "MainHand.FireEffMult"),
    ("MainHandColdMin", "MainHand.ColdMin"),
    ("MainHandColdMax", "MainHand.ColdMax"),
    ("MainHandColdEffMult", "MainHand.ColdEffMult"),
    ("MainHandLightningMin", "MainHand.LightningMin"),
    ("MainHandLightningMax", "MainHand.LightningMax"),
    ("MainHandLightningEffMult", "MainHand.LightningEffMult"),
    ("MainHandChaosMin", "MainHand.ChaosMin"),
    ("MainHandChaosMax", "MainHand.ChaosMax"),
    ("MainHandChaosEffMult", "MainHand.ChaosEffMult"),
    ("MainHandTotalMin", "MainHand.TotalMin"),
    ("MainHandTotalMax", "MainHand.TotalMax"),
    ("MainHandCritEffect", "MainHand.CritEffect"),
    ("MainHandDpsMultiplier", "MainHand.DpsMultiplier"),
    ("OffHandPhysicalMin", "OffHand.PhysicalMin"),
    ("OffHandPhysicalMax", "OffHand.PhysicalMax"),
    ("OffHandPhysicalEffMult", "OffHand.PhysicalEffMult"),
    ("OffHandFireMin", "OffHand.FireMin"),
    ("OffHandFireMax", "OffHand.FireMax"),
    ("OffHandFireEffMult", "OffHand.FireEffMult"),
    ("OffHandColdMin", "OffHand.ColdMin"),
    ("OffHandColdMax", "OffHand.ColdMax"),
    ("OffHandColdEffMult", "OffHand.ColdEffMult"),
    ("OffHandLightningMin", "OffHand.LightningMin"),
    ("OffHandLightningMax", "OffHand.LightningMax"),
    ("OffHandLightningEffMult", "OffHand.LightningEffMult"),
    ("OffHandChaosMin", "OffHand.ChaosMin"),
    ("OffHandChaosMax", "OffHand.ChaosMax"),
    ("OffHandChaosEffMult", "OffHand.ChaosEffMult"),
    ("OffHandTotalMin", "OffHand.TotalMin"),
    ("OffHandTotalMax", "OffHand.TotalMax"),
    ("OffHandCritEffect", "OffHand.CritEffect"),
    ("OffHandDpsMultiplier", "OffHand.DpsMultiplier"),
    ("MainHandAccuracy", "MainHand.Accuracy"),
    ("OffHandAccuracy", "OffHand.Accuracy"),
    ("PierceCount", "PierceCountString"),
    ("ForkCount", "ForkCountString"),
    ("ChainMax", "ChainMaxString"),
    ("SplitCount", "SplitCountString"),
    ("TotalTotemPlacementTime", "TotemPlacementTime"),
    ("TotalHitAvg", "AverageHit"),
    ("ActionRate", "Speed"),
    ("EffectiveActionRate", "Speed"),
    ("ShockEffect", "ShockEffectMod"),
    ("PhysicalMaxHit", "PhysicalMaximumHitTaken"),
    ("FireMaxHit", "FireMaximumHitTaken"),
    ("ColdMaxHit", "ColdMaximumHitTaken"),
    ("LightningMaxHit", "LightningMaximumHitTaken"),
    ("ChaosMaxHit", "ChaosMaximumHitTaken"),
    ("EsRechargeRate", "EnergyShieldRechargeRate"),
    ("EsRechargeDelay", "EnergyShieldRechargeDelay"),
    ("EsRechargePerSecond", "EnergyShieldRechargePerSecond"),
    ("TakenMultiPhysical", "PhysicalDamageTakenMultiplier"),
    ("TakenMultiFire", "FireDamageTakenMultiplier"),
    ("TakenMultiCold", "ColdDamageTakenMultiplier"),
    ("TakenMultiLightning", "LightningDamageTakenMultiplier"),
    ("TakenMultiChaos", "ChaosDamageTakenMultiplier"),
    ("ChargePowerCurrent", "PowerCharges"),
    ("ChargePowerMaximum", "PowerChargesMax"),
    ("ChargeFrenzyCurrent", "FrenzyCharges"),
    ("ChargeFrenzyMaximum", "FrenzyChargesMax"),
    ("ChargeEnduranceCurrent", "EnduranceCharges"),
    ("ChargeEnduranceMaximum", "EnduranceChargesMax"),
    ("EsLeechRate", "EnergyShieldLeechRate"),
    ("EsRecoupRate", "EnergyShieldRecoupRate"),
    ("FreezeBuildupPct", "FreezeBuildupPerHit"),
    ("ElectrocuteBuildupPct", "ElectrocuteBuildupPerHit"),
    ("AoeRadius", "AreaOfEffect"),
    ("AoeAreaMod", "AreaOfEffectMod"),
    ("NumberOfMitigatedHits", "NumberOfMitigatedDamagingHits"),
];

/// Standalone display stats with no PoB2 counterpart.
const UNMAPPED_LITERAL_STATS: &[&str] = &[
    "CadiroArrowReturn",
    "CadiroArrowKillRarity",
    "PinBuildupRequired",
    "PinDuration",
];

/// Flask/Charm per-slot field suffixes that PoB2 does not report.
const UNMAPPED_UTILITY_SUFFIXES: &[&str] = &[
    "GuardAfterEffect",
    "GuardDuration",
    "ConsecratedGroundDuration",
    "ConsecratedGroundRadiusMetres",
    "IgnitedGroundDuration",
    "IgnitedGroundRadiusMetres",
    "IgnitedGroundSourceDamage",
    "IgnitedGroundIgniteDPS",
    "IgnitedGroundIgniteDuration",
];

/// Whether `id` is one of the display stats that has no PoB2 key.
pub fn has_no_pob_key(id: &str) -> bool {
    if UNMAPPED_LITERAL_STATS.contains(&id)
        || pobr_calc::calc::beira_ground::STATS.contains(&id)
        || pobr_calc::calc::combo::STATS.contains(&id)
        || pobr_calc::calc::remnant_pickup::STATS.contains(&id)
        || pobr_calc::calc::volatility_events::STATS.contains(&id)
        || pobr_calc::calc::charge_generation::STATS.contains(&id)
    {
        return true;
    }
    if let Some((_, field)) = pobr_calc::calc::utility::item_stat(id) {
        return UNMAPPED_UTILITY_SUFFIXES.contains(&field);
    }
    false
}

/// Resolves a PoBR display stat id to its PoB2 output key, if one exists in
/// the current display catalog.
pub fn pob_key(id: &str) -> Option<String> {
    if !display_catalog_ref()
        .iter()
        .any(|def| def.id.as_str() == id)
    {
        return None;
    }
    pob_key_for_catalog_id(id)
}

/// Resolves a known catalog display stat id without re-scanning the catalog.
pub fn pob_key_for_catalog_id(id: &str) -> Option<String> {
    if has_no_pob_key(id) {
        return None;
    }
    if let Some((_, mapped)) = NON_IDENTITY_KEYS.iter().find(|(k, _)| *k == id) {
        return Some((*mapped).to_string());
    }
    Some(id.to_string())
}

/// Full ordered map of every display stat that has a PoB2 key (`id -> pob_key`).
pub fn all_pob_keys() -> BTreeMap<String, String> {
    display_catalog_ref()
        .iter()
        .filter_map(|def| {
            let key = pob_key_for_catalog_id(def.id.as_str())?;
            Some((def.id.as_str().to_string(), key))
        })
        .collect()
}

/// The static non-utility catalog entries (`id -> pob_key`) in catalog order,
/// matching the literal `computed(...)` entries that `devtools/output_coverage.py`
/// measures against the PoB2 sidebar.
pub fn sidebar_catalog_pob_keys() -> Vec<(String, String)> {
    display_catalog_ref()
        .iter()
        .filter(|def| {
            let id = def.id.as_str();
            pobr_calc::calc::utility::item_stat(id).is_none()
                && !pobr_calc::calc::utility::GLOBAL_STATS
                    .iter()
                    .any(|(global_id, _)| *global_id == id)
        })
        .filter_map(|def| {
            let key = pob_key_for_catalog_id(def.id.as_str())?;
            Some((def.id.as_str().to_string(), key))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_non_identity_key_exists_in_display_catalog() {
        let catalog: std::collections::BTreeSet<&str> = display_catalog_ref()
            .iter()
            .map(|def| def.id.as_str())
            .collect();
        for &(id, mapped) in NON_IDENTITY_KEYS {
            assert!(catalog.contains(id), "unknown display stat id `{id}`");
            assert_ne!(id, mapped, "redundant identity mapping for `{id}`");
            assert_eq!(pob_key(id).as_deref(), Some(mapped));
        }
    }

    #[test]
    fn unmapped_literal_and_utility_stats_return_none() {
        for &id in UNMAPPED_LITERAL_STATS {
            assert_eq!(pob_key(id), None, "{id} should have no PoB2 key");
        }
        for &id in pobr_calc::calc::combo::STATS {
            assert_eq!(pob_key(id), None, "{id} should have no PoB2 key");
        }
        assert_eq!(pob_key("Flask1GuardAfterEffect"), None);
        assert_eq!(pob_key("Flask1Duration").as_deref(), Some("Flask1Duration"));
        assert_eq!(
            pob_key("Charm1ChargesUsed").as_deref(),
            Some("Charm1ChargesUsed")
        );
        assert_eq!(pob_key("Charm1IgnitedGroundIgniteDPS"), None);
    }

    #[test]
    fn sidebar_catalog_has_expected_breadth() {
        let pairs = sidebar_catalog_pob_keys();
        assert!(
            pairs.len() >= 530,
            "expected >= 530 static pob_key pairs, got {}",
            pairs.len()
        );
        assert!(
            pairs
                .iter()
                .any(|(id, key)| id == "ActionRate" && key == "Speed")
        );
        assert!(
            pairs
                .iter()
                .any(|(id, key)| id == "TotalHitAvg" && key == "AverageHit")
        );
        assert!(pairs.iter().any(|(id, key)| id == "Life" && key == "Life"));
    }
}
