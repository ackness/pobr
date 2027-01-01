//! Bidirectional PoB config keys. Read flags and their overrides independently of XML order.
use super::{BTreeMap, BTreeSet, BuildSpec, UnsupLog, UnsupportedEntry, XmlNode, quests};
use crate::{ConditionKey as C, ScenarioVar as V};

pub(crate) const GAIN_ELEMENTS: [(&str, f64); 3] = [("FIRE", 1.), ("COLD", 2.), ("LIGHTNING", 3.)];

pub(crate) const CONDS: &[(&str, C)] = &[
    ("conditionLeeching", C::WhileLeeching),
    ("conditionLeechingLife", C::WhileLifeLeeching),
    ("conditionLeechingMana", C::WhileManaLeeching),
    ("conditionLeechingEnergyShield", C::WhileEsLeeching),
    ("conditionHitRecently", C::HitEnemyRecently),
    ("conditionStunnedRecently", C::StunnedRecently),
    ("conditionStunnedEnemyRecently", C::StunnedEnemyRecently),
    ("conditionChilledEnemyRecently", C::ChilledEnemyRecently),
    ("conditionIgnitedEnemyRecently", C::IgnitedEnemyRecently),
    ("conditionShockedEnemyRecently", C::ShockedEnemyRecently),
    ("conditionEnemyStunned", C::EnemyStunned),
    ("conditionEnemyHeavyStunned", C::EnemyHeavyStunned),
    ("conditionCritRecently", C::CritRecently),
    ("conditionTriggeredSkillRecently", C::TriggeredSkillRecently),
    ("conditionBeenHitRecently", C::BeenHitRecently),
    ("conditionHitByFireDamageRecently", C::HitByFireRecently),
    ("conditionHitByColdDamageRecently", C::HitByColdRecently),
    (
        "conditionHitByLightningDamageRecently",
        C::HitByLightningRecently,
    ),
    ("conditionBlockedRecently", C::BlockedRecently),
    ("conditionMoving", C::WhileMoving),
    ("conditionSprinting", C::Sprinting),
    ("conditionInDodgeRoll", C::DodgeRolling),
    ("conditionDodgeRolledRecently", C::DodgeRolledRecently),
    (
        "conditionUsedTravelSkillRecently",
        C::UsedTravelSkillRecently,
    ),
    ("conditionLowLife", C::OnLowLife),
    ("conditionLowMana", C::OnLowMana),
    ("conditionHighMana", C::HighMana),
    ("companionInPresence", C::CompanionInPresence),
    ("conditionLowEnergyShield", C::OnLowEs),
    ("conditionOnConsecratedGround", C::OnConsecratedGround),
    ("conditionBeenSavageHitRecently", C::TakenSavageHitRecently),
    ("conditionEnemyIgnited", C::EnemyIgnited),
    ("conditionEnemyChilled", C::EnemyChilled),
    ("conditionEnemyFrozen", C::EnemyFrozen),
    ("conditionEnemyPinned", C::EnemyPinned),
    ("conditionEnemyHasOpenWeakness", C::EnemyHasOpenWeakness),
    (
        "conditionOpenWeaknessEnemyPresence",
        C::OpenWeaknessInPresence,
    ),
    ("conditionEnemyShocked", C::EnemyShocked),
    ("conditionEnemyElectrocuted", C::EnemyElectrocuted),
    ("conditionFullLife", C::OnFullLife),
    ("onLeyline", C::OnLeyline),
    ("bannerPlanted", C::BannerPlanted),
    ("arcLightningInfused", C::LightningInfused),
    (
        "conditionInfusionConsumedRecently",
        C::ConsumedInfusionRecently,
    ),
    ("buffArcaneSurge", C::ArcaneSurge),
    ("buffOnslaught", C::Onslaught),
    ("buffLifetap", C::BuffLifetap),
    ("conditionUsedWarcryRecently", C::UsedWarcryRecently),
    ("conditionEnemyArmourBroken", C::EnemyArmourBroken),
    ("conditionEnemyDazed", C::EnemyDazed),
    ("conditionEnemyCrushed", C::EnemyCrushed),
    ("conditionEnemyAlwaysDecayed", C::EnemyAlwaysDecayed),
    ("conditionEnemyIntimidated", C::EnemyIntimidated),
    ("conditionEnemyLowLife", C::EnemyLowLife),
    ("conditionEnemyIsolated", C::EnemyIsolated),
    ("conditionHaveMomentum", C::HaveMomentum),
    ("conditionHasIceBite", C::HasIceBite),
    ("conditionEnemyBleeding", C::EnemyBleeding),
    ("conditionIgnited", C::WhileIgnited),
    ("conditionBleeding", C::WhileBleeding),
    ("conditionEnemyMoving", C::EnemyMoving),
    ("conditionBleedAggravated", C::BleedAggravated),
    ("conditionImpaledRecently", C::ImpaledRecently),
    ("conditionEnemyBlinded", C::EnemyBlinded),
    ("conditionEnemyHindered", C::EnemyHindered),
    ("conditionKilledRecently", C::KilledRecently),
    ("conditionUsedManaFlaskRecently", C::UsedManaFlaskRecently),
    (
        "conditionConsumedPowerChargeRecently",
        C::ConsumedPowerChargeRecently,
    ),
    (
        "conditionConsumedEnduranceChargeRecently",
        C::ConsumedEnduranceChargeRecently,
    ),
    (
        "conditionConsumedFrenzyChargeRecently",
        C::ConsumedFrenzyChargeRecently,
    ),
    ("conditionRaisingShield", C::RaisingShield),
    ("conditionHitRecentlyWithMelee", C::MeleeHitEnemyRecently),
    ("conditionShapeshifted", C::Shapeshifted),
    ("enableBondedMods", C::Bonded),
    ("conditionShapeshiftToAnimal", C::ChangedToAnimalRecently),
    ("conditionEnemyDebilitated", C::EnemyDebilitated),
    ("conditionChannelling", C::Channelling),
    ("conditionNoLifeFlaskUsesLeft", C::NoLifeFlaskUses),
    ("conditionCastSpellRecently", C::CastSpellRecently),
    ("conditionCastMarkRecently", C::UsedMarkRecently),
    ("conditionEnemyOnChilledGround", C::EnemyOnChilledGround),
    ("conditionEnemyOnShockedGround", C::EnemyOnShockedGround),
    ("conditionEnemyCoveredInAsh", C::EnemyCoveredInAsh),
    ("conditionCurseHalfExpired", C::CurseHalfExpired),
];
pub(crate) const NEGATED_RECENT_CONDS: &[(&str, C, C)] = &[
    (
        "conditionBeenHitRecently",
        C::BeenHitRecently,
        C::NotHitRecently,
    ),
    ("conditionCritRecently", C::CritRecently, C::NotCritRecently),
    (
        "conditionCastSpellRecently",
        C::CastSpellRecently,
        C::NotCastSpellRecently,
    ),
    (
        "conditionDodgeRolledRecently",
        C::DodgeRolledRecently,
        C::NotDodgeRolledRecently,
    ),
];
pub(crate) const VARS: &[(&str, V)] = &[
    ("multiplierCombo", V::Combo),
    ("multiplierChannelling", V::ChannellingSeconds),
    ("sigilOfPowerStages", V::SigilStages),
    ("stoicismSeconds", V::StoicismSeconds),
    ("nearbySecondaryEnemyCount", V::NearbySecondaryEnemies),
    ("multiplierArmourBreak", V::EnemyArmourRemoved),
    ("multiplierWitheredStackCount", V::WitheredStacks),
    ("multiplierPoisonOnEnemy", V::PoisonStacksOnEnemy),
    ("multiplierPoisonOnSelf", V::PoisonStacksOnSelf),
    ("multiplierPoisonAppliedRecently", V::PoisonsAppliedRecently),
    ("conditionShockEffect", V::EnemyShockEffect),
    ("scavengedPlatingStacks", V::ScavengedPlatingStacks),
    ("jadeStacks", V::JadeStacks),
    ("configResonanceCount", V::TrinityResonance),
    ("elementalConfluxElement", V::ConfluxElement),
    ("multiplierRage", V::Rage),
    ("reservedNightguard", V::ReservedNightguard),
    ("multiplierWarcryPower", V::WarcryPower),
    ("decayInflictedPerSecond", V::ExternalDecayPerSecond),
    ("windDancerStacks", V::WindDancerStacks),
    ("multiplierNearbyEnemies", V::NearbyEnemies),
    (
        "multiplierNearbyRareOrUniqueEnemies",
        V::NearbyRareOrUniqueEnemies,
    ),
    ("purpleFlameStacks", V::PurpleFlames),
    ("multiplierSacrificialFlame", V::SacrificialFlames),
    ("demonFormStacks", V::DemonFlameStacks),
    ("multiplierTailwind", V::TailwindStacks),
    ("corpsesConsumedOnUse", V::CorpsesConsumedOnUse),
];
pub(crate) const ENEMY_PENETRATION: [(&str, V); 3] = [
    ("enemyFirePen", V::EnemyFirePenetration),
    ("enemyColdPen", V::EnemyColdPenetration),
    ("enemyLightningPen", V::EnemyLightningPenetration),
];
pub(crate) const ENEMY_KEYS: &str = "enemyArmour|enemyFireResist|enemyColdResist|enemyLightningResist|enemyChaosResist|enemyPhysicalDamage|enemyFireDamage|enemyColdDamage|enemyLightningDamage|enemyChaosDamage|enemyLevel|enemyEvasion|enemyDistance";

pub(crate) const CHARGES: [(&str, &str); 3] = [
    ("usePowerCharges", "overridePowerCharges"),
    ("useFrenzyCharges", "overrideFrenzyCharges"),
    ("useEnduranceCharges", "overrideEnduranceCharges"),
];
pub(crate) const EXPOSURES: [&str; 3] = [
    "conditionEnemyFireExposure",
    "conditionEnemyColdExposure",
    "conditionEnemyLightningExposure",
];
pub(crate) const RISING_TEMPEST: [&str; 3] = [
    "risingTempestFire",
    "risingTempestCold",
    "risingTempestLightning",
];
pub(crate) const MANA: &str = "multiplierCurrentManaPercentage";
pub(crate) const LIFE: &str = "multiplierCurrentLifePercentage";

struct Inputs<'a> {
    nodes: BTreeMap<&'a str, Option<&'a XmlNode<'a>>>,
    errors: &'a mut Vec<UnsupportedEntry>,
}

impl Inputs<'_> {
    fn read<T: std::str::FromStr>(
        &mut self,
        key: &str,
        attr: &str,
        valid: impl FnOnce(&T) -> bool,
    ) -> Option<T> {
        let Some(node) = self.nodes.get(key)? else {
            self.errors
                .log0(format!("config_dup:{key}"), key, "duplicate_config_input");
            return None;
        };
        node.attr(attr)
            .and_then(|v| v.parse().ok())
            .filter(valid)
            .or_else(|| {
                self.errors
                    .log0(format!("config_{attr}:{key}"), key, "invalid_config_input");
                None
            })
    }

    fn enabled(&mut self, key: &str) -> bool {
        self.read(key, "boolean", |_| true).unwrap_or_default()
    }

    fn number(&mut self, key: &str) -> Option<f64> {
        self.read(key, "number", |&v: &f64| {
            v.is_finite()
                && match key {
                    "enemyLevel" => (1.0..=100.0).contains(&v),
                    "elementalConfluxElement" => matches!(v, 1. | 2. | 3. | 4.),
                    "sigilOfPowerStages" => v >= 0. && v.fract() == 0.,
                    "purpleFlameStacks" => (0.0..=10.0).contains(&v) && v.fract() == 0.,
                    MANA | LIFE => (0.0..=100.0).contains(&v),
                    _ if ENEMY_PENETRATION.iter().any(|&(k, _)| k == key) => v >= 0.,
                    "reservedNightguard" | "multiplierChannelling" | "stoicismSeconds" => v >= 0.,
                    _ if key == "multiplierNearbyRareOrUniqueEnemies"
                        || key == "corpsesConsumedOnUse"
                        || CHARGES.iter().any(|&(_, name)| key == name) =>
                    {
                        v >= 0. && v.fract() == 0.
                    }
                    _ => true,
                }
        })
    }
}

pub(super) struct ConfigDefaults {
    pub(super) in_demon_form: bool,
    pub(super) companion_in_presence: bool,
}

impl Default for ConfigDefaults {
    fn default() -> Self {
        Self {
            in_demon_form: true,
            companion_in_presence: false,
        }
    }
}

pub(super) fn read(
    root: &XmlNode<'_>,
    build: &mut BuildSpec,
    native: bool,
    errors: &mut Vec<UnsupportedEntry>,
) -> Result<(Vec<String>, ConfigDefaults), String> {
    let Some(cfg) = root.active_set(("Config", "activeConfigSet", "ConfigSet"))? else {
        return Ok((Vec::new(), ConfigDefaults::default()));
    };
    let index = |tag: &'static str| {
        let mut nodes = BTreeMap::new();
        for node in cfg.children(tag) {
            if let Some(name) = node.attr("name") {
                nodes
                    .entry(name)
                    .and_modify(|v| *v = None)
                    .or_insert(Some(node));
            }
        }
        nodes
    };
    let mut nodes = index("Input");
    let mut duplicates = BTreeSet::new();
    for (&name, node) in &nodes {
        if node.is_none() && name.starts_with("quest") {
            duplicates.insert(name.into());
            errors.log0(format!("config_dup:{name}"), name, "duplicate_config_input");
        }
    }
    // A malformed explicit input must never fall back to a placeholder.
    for (name, value) in index("Placeholder") {
        if ENEMY_KEYS.split('|').any(|k| k == name)
            || ENEMY_PENETRATION.iter().any(|&(key, _)| key == name)
        {
            if value.is_none() && matches!(nodes.get(name), Some(Some(_))) {
                errors.log0(format!("config_dup:{name}"), name, "duplicate_config_input");
            }
            nodes.entry(name).or_insert(value);
        }
    }
    let versioned = root
        .unique_child("Build")?
        .and_then(|b| b.non_nil("targetVersion"))
        .is_some();
    let lines = quests::import(cfg, build, versioned, native, &duplicates, errors);
    let sc = &mut build.scenario;
    let mut input = Inputs { nodes, errors };
    // The average mode does not describe any one observed hit.
    if let Some(mode) = input.read::<String>("physMode", "string", |m| {
        m == "AVERAGE" || GAIN_ELEMENTS.iter().any(|(name, _)| name == m)
    }) && let Some((_, value)) = GAIN_ELEMENTS.iter().find(|(name, _)| *name == mode)
    {
        sc.vars.insert(V::RandomGainElement, *value);
    }
    for &(key, cond) in CONDS {
        match input.read::<bool>(key, "boolean", |_| true) {
            Some(true) => {
                sc.conditions.insert(cond);
            }
            Some(false) => {
                if let Some(&(_, _, neg)) = NEGATED_RECENT_CONDS
                    .iter()
                    .find(|&&(_, pos, _)| pos == cond)
                {
                    sc.conditions.insert(neg);
                }
            }
            None => {}
        }
    }
    for key in [
        "conditionBlockedAttackRecently",
        "conditionBlockedSpellRecently",
        "conditionActiveBlockedRecently",
    ] {
        if input.enabled(key) {
            sc.conditions.insert(C::BlockedRecently);
        }
    }
    for &(key, var) in VARS.iter().chain(&ENEMY_PENETRATION) {
        if let Some(value) = input.number(key) {
            sc.vars.insert(var, value);
        }
    }
    let mut tempest = None;
    let mut tempest_ok = true;
    for key in RISING_TEMPEST {
        if input.nodes.contains_key(key) {
            match input.read::<bool>(key, "boolean", |_| true) {
                Some(on) => *tempest.get_or_insert(0.) += f64::from(on),
                None => tempest_ok = false,
            }
        }
    }
    if tempest_ok && let Some(count) = tempest {
        sc.vars
            .insert(V::ElementalSkillsUsedLastEightSeconds, count);
    }
    for (i, (enable, count)) in CHARGES.into_iter().enumerate() {
        let active = input.enabled(enable);
        let n = input.number(count);
        if active && (n.is_some() || !input.nodes.contains_key(count)) {
            build.use_max_charges[i] = n.is_none();
            if let Some(count) = n {
                sc.vars.insert(V::CHARGES[i], count);
            }
        }
    }
    let full = input.enabled("conditionFullMana");
    let low = sc.conditions.contains(&C::OnLowMana);
    let high = sc.conditions.contains(&C::HighMana);
    if high && low {
        sc.conditions.remove(&C::HighMana);
        input
            .errors
            .log0("config_mana", "conditionHighMana", "invalid_config_input");
    }
    let mana = input
        .number(MANA)
        .or_else(|| (full && !input.nodes.contains_key(MANA)).then_some(100.));
    if let Some(v) = mana {
        if high && !low && v < 65. {
            sc.conditions.remove(&C::HighMana);
            input
                .errors
                .log0("config_mana", "conditionHighMana", "invalid_config_input");
        }
        if low && v > 35. || full && v != 100. {
            input
                .errors
                .log0("config_mana", MANA, "invalid_config_input");
        } else {
            sc.vars.insert(V::MissingManaPct, 100. - v);
        }
    }
    let full_life = sc.conditions.contains(&C::OnFullLife);
    let low_life = sc.conditions.contains(&C::OnLowLife);
    let has_life = input.nodes.contains_key(LIFE);
    let mut recorded_life = None;
    if let Some(v) = input.number(LIFE) {
        if low_life && v > 35. || full_life && v != 100. {
            input
                .errors
                .log0("config_life", LIFE, "invalid_config_input");
        } else {
            sc.vars.insert(V::MissingLifePct, 100. - v);
            recorded_life = Some(v);
        }
    }
    if has_life && recorded_life != Some(100.) {
        sc.conditions.remove(&C::OnFullLife);
    }
    if has_life && !recorded_life.is_some_and(|v| v <= 35.) {
        sc.conditions.remove(&C::OnLowLife);
    }
    if let Some(v) = input.number("resistancePenalty") {
        sc.base_resistance_penalty = v;
    }
    // Versioned PoB2 builds omit the default Pinnacle target. A nearby rare is independent.
    let key = "enemyIsBoss";
    let boss = input.read::<String>(key, "string", |v| {
        matches!(v.as_str(), "None" | "Boss" | "Pinnacle" | "Uber")
    });
    let rare = input.enabled("conditionEnemyRareOrUnique");
    if boss.as_ref().is_some_and(|v| v != "None")
        || versioned && !native && !input.nodes.contains_key(key)
    {
        sc.conditions.insert(C::EnemyUnique);
    } else if rare {
        sc.conditions.insert(C::EnemyRare);
    }
    let weakness = "enemyCriticalWeaknessStacks";
    let stacks = input.number(weakness);
    if input.enabled("conditionEnemyCriticalWeakness")
        && (stacks.is_some() || !input.nodes.contains_key(weakness))
    {
        sc.vars.insert(
            V::CriticalWeaknessStacks,
            stacks.unwrap_or(crate::calc::CRITICAL_WEAKNESS_LIMIT),
        );
    }
    for (i, k) in EXPOSURES.into_iter().enumerate() {
        if input.enabled(k) {
            sc.enemy_exposures[i + 1] = -crate::calc::EXPOSURE;
        }
    }
    let mut dmg = [0.; 5];
    for (i, key) in ENEMY_KEYS.split('|').enumerate() {
        let Some(v) = input.number(key) else { continue };
        match i {
            0 => sc.enemy_armour = Some(v.max(0.)),
            1..=4 => sc.enemy_resists[i] = v,
            5..=9 => dmg[i - 5] = v.max(0.),
            10 => sc.enemy_level = Some(v.round() as u16),
            11 => sc.enemy_evasion = Some(v.max(0.)),
            _ => sc.enemy_distance = Some(v.max(0.)),
        }
    }
    if dmg.iter().sum::<f64>() > 0. {
        sc.enemy_hit_damage = Some(dmg);
    }
    // Versioned non-native PoB2 XML omits unchecked recent-event boxes (`false` in PoB2).
    // Skip `conditionCastSpellRecently` because PoB2 auto-sets it for spell main skills.
    if versioned && !native {
        let hit_taken = [
            C::BeenHitRecently,
            C::LostGhostShroudRecently,
            C::TakenSavageHitRecently,
            C::DeflectedHitRecently,
            C::HitByFireRecently,
            C::HitByColdRecently,
            C::HitByLightningRecently,
        ]
        .into_iter()
        .any(|c| sc.conditions.contains(&c))
            || sc
                .vars
                .get(&V::SecondsSinceHitTaken)
                .is_some_and(|&t| t.is_finite() && t < 4.)
            || sc
                .vars
                .get(&V::EnemyHitsTakenRecently)
                .is_some_and(|&n| n >= 1.)
            || sc
                .vars
                .get(&V::EsLostToHitsRecently)
                .is_some_and(|&v| v > 0.);
        if !input.nodes.contains_key("conditionBeenHitRecently") && !hit_taken {
            sc.conditions.insert(C::NotHitRecently);
        }
        if !input.nodes.contains_key("conditionCritRecently")
            && !sc.conditions.contains(&C::CritRecently)
            && !sc
                .vars
                .get(&V::SecondsSinceCrit)
                .is_some_and(|&t| t.is_finite() && t < 4.)
        {
            sc.conditions.insert(C::NotCritRecently);
        }
        if !input.nodes.contains_key("conditionDodgeRolledRecently")
            && !sc.conditions.contains(&C::DodgeRolledRecently)
        {
            sc.conditions.insert(C::NotDodgeRolledRecently);
        }
    }
    Ok((
        lines,
        ConfigDefaults {
            in_demon_form: !input.nodes.contains_key("inDemonForm") || input.enabled("inDemonForm"),
            // PoB2 `ConfigOptions.lua` sets `companionInPresence` `defaultState = true` when a
            // `CreatesCompanion` skill is active, so PoB2 XML omits it when enabled.
            companion_in_presence: versioned
                && !native
                && !input.nodes.contains_key("companionInPresence"),
        },
    ))
}
