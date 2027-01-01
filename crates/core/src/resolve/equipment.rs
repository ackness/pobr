//! Resolve each item's local rolls once, before global modifiers and shield-based attacks.
use super::{
    BaseItemRecord, BuildSpec, GamePack, ResolveCtx, SlotKind as S, SourceDomain, SourcePacket,
    UnsupLog,
};
use crate::{
    AggMode as M, ArmourOverride, BindingRegistry, ModKey as K, ScenarioVar, TagMask, TargetSel,
    UnitKind,
};

pub(crate) const COINS: &str = "/AssassinCoins/";
pub(super) const RING_GRANT: &str = "enable_ring_slot_3";
pub(super) const COIN_GRANT: &str = "has_ascendancy_assassin_contracts";

// Maligaro's Perfection has the Arm class but lives outside the Incursion directory.
pub(crate) fn matches_base_path(id: &str, pattern: &str) -> bool {
    id.contains(pattern)
        || (pattern == "/Incursion/Arm" && id == "Metadata/Items/MaligarosPerfectionArm")
}

pub(crate) fn required_grant(p: &SourcePacket) -> Option<&'static str> {
    match p.domain.slot() {
        S::Jewellery if p.provenance.ring == Some(3) => Some(RING_GRANT),
        S::Jewel if item_category(&p.provenance.entity_id) == Some(ItemCategory::AssassinCoin) => {
            Some(COIN_GRANT)
        }
        _ => None,
    }
}

fn counts_as_gear(slot: S) -> bool {
    !matches!(slot, S::Flask | S::Charm | S::Jewel | S::Unknown)
}

fn record_corruption(
    build: &mut BuildSpec,
    start: usize,
    slot: S,
    ring: Option<u8>,
    marker_id: String,
) {
    if !counts_as_gear(slot) {
        return;
    }
    if let Some(first) = build.packets.get_mut(start) {
        first.provenance.counts_corrupted_item = true;
    } else if ring == Some(3) {
        // Keep Ring 3 provenance under the item's source ID so passive gating and Web slot clears apply.
        build.packets.push(SourcePacket {
            instance_id: super::SourceInstanceId(marker_id),
            domain: SourceDomain::Item {
                slot,
                is_local_section: false,
            },
            slots: Vec::new(),
            provenance: super::Provenance {
                counts_corrupted_item: true,
                ring,
                ..Default::default()
            },
        });
    } else {
        // A corrupted base with no decoded rolls still counts.
        let vars = &mut build.scenario.vars;
        *vars.entry(ScenarioVar::CorruptedItems).or_default() += 1.;
    }
}

pub(crate) fn count_corruption(build: &mut BuildSpec) {
    let vars = &mut build.scenario.vars;
    build.packets.retain(|p| {
        if p.provenance.counts_corrupted_item
            && counts_as_gear(p.domain.slot())
            && !p.instance_id.is_squire()
            && p.provenance.reflection.is_none()
        {
            *vars.entry(ScenarioVar::CorruptedItems).or_default() += 1.;
        }
        !(p.slots.is_empty()
            && p.provenance.counts_corrupted_item
            && p.provenance.augments.is_none())
    });
}

const KEYS: [K; 5] = [
    K::Armour,
    K::Evasion,
    K::EnergyShield,
    K::BlockChance,
    K::Ward,
];
const LOCAL: &[(&str, &[usize])] = &[
    ("local_base_physical_damage_reduction_rating", &[0]),
    ("local_base_evasion_rating", &[1]),
    ("local_energy_shield", &[2]),
    ("local_additional_block_chance_%", &[3]),
    ("local_ward", &[4]),
    ("local_physical_damage_reduction_rating_+%", &[0]),
    ("local_evasion_rating_+%", &[1]),
    ("local_energy_shield_+%", &[2]),
    ("local_block_chance_+%", &[3]),
    ("local_ward_+%", &[4]),
    ("local_armour_and_evasion_+%", &[0, 1]),
    ("local_armour_and_energy_shield_+%", &[0, 2]),
    ("local_evasion_and_energy_shield_+%", &[1, 2]),
    ("local_armour_and_evasion_and_energy_shield_+%", &[0, 1, 2]),
];

pub(crate) fn register(reg: &mut BindingRegistry) -> Result<(), String> {
    for &(id, channels) in LOCAL {
        let mode = if id.ends_with("_+%") { M::Inc } else { M::Base };
        let unit = if mode == M::Inc || id.ends_with('%') {
            UnitKind::PercentPoints
        } else {
            UnitKind::Flat
        };
        let ops = channels
            .iter()
            .map(|&i| {
                crate::rules_items::m(TargetSel::SelfItem, KEYS[i], (mode, unit), TagMask::NONE)
            })
            .collect();
        reg.register_single(id, ops)?;
    }
    // Sceptre-local Spirit rolls are consumed by `resolve_sceptres`; bind as `SelfItem`
    // so non-sceptre or ownerless sources fail closed via `is_executed_on`.
    reg.register_single(
        "local_spirit",
        vec![crate::rules_items::m(
            TargetSel::SelfItem,
            K::Spirit,
            (M::Base, UnitKind::Flat),
            TagMask::NONE,
        )],
    )?;
    reg.register_single(
        "local_spirit_+%",
        vec![crate::rules_items::m(
            TargetSel::SelfItem,
            K::Spirit,
            (M::Inc, UnitKind::PercentPoints),
            TagMask::NONE,
        )],
    )?;
    Ok(())
}

pub(crate) fn channels(id: &str) -> Option<(&'static [usize], Option<f64>)> {
    if !id.starts_with("local_") {
        return None;
    }
    let (id, step) = match crate::rules_patterns::step_suffix(id) {
        Some((
            base,
            crate::ModTag::PerStat {
                stat: crate::StatRef::Level,
                div,
                ..
            },
        )) => (base, Some(div)),
        _ => (id, None),
    };
    LOCAL
        .iter()
        .find_map(|&(key, fields)| (key == id).then_some((fields, step)))
}

// Each distinct Legacy grants its stats once. Extra copies scale all grants on this item.
pub(crate) fn legacy_slots(pack: &GamePack, mut keys: Vec<&str>, pct: f64) -> Vec<super::StatSlot> {
    let count = keys.len();
    keys.sort_unstable();
    keys.dedup();
    let multiplier = (1. + (count - keys.len()) as f64 * pct / 100.).max(0.);
    keys.into_iter()
        .flat_map(|key| &pack.legacies[key])
        .map(|(id, value)| {
            let scaled = f64::from(*value) * multiplier;
            super::global_slot(id, (scaled + scaled.signum() * 1e-9).trunc())
        })
        .collect()
}

pub(crate) fn record_base(
    build: &mut BuildSpec,
    slot: S,
    base: Option<&BaseItemRecord>,
    def: [f64; 4],
    ward: f64,
    quality: f64,
) {
    if quality > 0.
        && let Some(i) = slot.weapon_index()
    {
        build.weapon_quality[i] = quality;
    }
    let Some(base) = base else { return };
    build.equipped_bases.push((slot, base.id.clone()));
    if ward > 0. || base.armour.is_some() && (quality > 0. || def.iter().any(|&v| v > 0.)) {
        build
            .item_armour_overrides
            .push(ArmourOverride(slot, base.id.clone(), def, ward, quality));
    }
}

pub(crate) struct EquippedFinalize<'a> {
    pub start: usize,
    pub slot: S,
    pub mod_slot: S,
    pub base: Option<&'a BaseItemRecord>,
    pub quality: f64,
    pub unique: Option<bool>,
    pub corrupted_source: Option<String>,
    pub ring: Option<u8>,
    pub charm: Option<u8>,
    pub augments: Option<(String, Box<crate::Augments>)>,
    pub spirit: Option<(String, Vec<f64>)>,
}

/// Applies the shared post-decode lifecycle for an equipped item across PoB2 XML and WeGame:
/// emit sceptre spirit before attaching augments and recording corruption, then bind item
/// provenance and Ring slot gating across every packet created for this item.
pub(crate) fn finalize_equipped(build: &mut BuildSpec, item: EquippedFinalize<'_>) {
    if let Some((source, values)) = item.spirit {
        build
            .packets
            .push(spirit_packet(source, item.mod_slot, values, item.unique));
    }
    if let Some((source, augments)) = item.augments {
        if let Some(first) = build.packets.get_mut(item.start) {
            first.provenance.augments = Some(augments);
            first.provenance.unique = item.unique;
        } else {
            // Preserve augment provenance when normalization consumed every item line.
            build.packets.push(SourcePacket {
                instance_id: super::SourceInstanceId(source),
                domain: SourceDomain::Item {
                    slot: item.mod_slot,
                    is_local_section: false,
                },
                slots: Vec::new(),
                provenance: super::Provenance {
                    augments: Some(augments),
                    unique: item.unique,
                    mod_tags: Some("".into()),
                    ..Default::default()
                },
            });
        }
    }
    if let Some(marker_id) = item.corrupted_source {
        record_corruption(build, item.start, item.slot, item.ring, marker_id);
    }
    if let Some(base) = item.base {
        attach_item(
            build,
            item.start,
            base,
            item.quality,
            item.charm,
            item.unique,
        );
    }
    if item.ring.is_some() {
        for packet in &mut build.packets[item.start..] {
            packet.provenance.ring = item.ring;
        }
    }
}

fn attach_item(
    build: &mut BuildSpec,
    first: usize,
    base: &BaseItemRecord,
    quality: f64,
    charm: Option<u8>,
    unique: Option<bool>,
) {
    let packets = &mut build.packets[first..];
    let quality = quality as u16;
    if base.flask.is_some() && quality > 0 && (charm.is_none() || packets.is_empty()) {
        build.flask_quality.insert(base.id.clone(), quality);
    }
    if base.flask.is_some_and(|f| f.life > 0 || f.mana > 0)
        && let Some(unique) = unique
    {
        build.flask_unique.insert(base.id.clone(), unique);
    }
    for packet in packets {
        packet.provenance.entity_id.clone_from(&base.id);
        if packet.provenance.unique.is_none() {
            packet.provenance.unique = unique;
        }
        packet.provenance.charm = charm.map(|slot| crate::types::CharmSource {
            slot,
            quality,
            unique,
        });
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ItemCategory {
    Quiver,
    Shield,
    Focus,
    Sceptre,
    Talisman,
    BodyArmour,
    Helmet,
    Gloves,
    Boots,
    Ring,
    Amulet,
    Wand,
    AssassinCoin,
}

pub(crate) fn item_category(base_id: &str) -> Option<ItemCategory> {
    use ItemCategory::*;
    match base_id.rsplit('/').nth(1)? {
        "Quivers" => Some(Quiver),
        "Shields" => Some(Shield),
        "Foci" | "Focii" => Some(Focus),
        "Sceptres" => Some(Sceptre),
        "Talismans" => Some(Talisman),
        "BodyArmours" => Some(BodyArmour),
        "Helmets" => Some(Helmet),
        "Gloves" => Some(Gloves),
        "Boots" => Some(Boots),
        "Rings" => Some(Ring),
        "Amulets" => Some(Amulet),
        "Wands" => Some(Wand),
        "AssassinCoins" => Some(AssassinCoin),
        _ => None,
    }
}

pub(crate) fn is_off_hand_slot(slot: S, base_id: &str) -> bool {
    matches!(slot, S::WeaponOff | S::Shield | S::Quiver)
        || item_category(base_id) == Some(ItemCategory::Focus)
}

pub(crate) fn is_off_hand_packet(p: &SourcePacket) -> bool {
    if p.instance_id.is_squire() {
        return false;
    }
    matches!(
        (p.domain.slot(), item_category(&p.provenance.entity_id)),
        (S::WeaponOff | S::Shield | S::Quiver, _)
            | (S::Armour, Some(ItemCategory::Focus))
            | (S::Jewellery, Some(ItemCategory::Sceptre))
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TwoHandKind {
    Bow,
    Staff,
    Quarterstaff,
    GiantMelee,
    Talisman,
    Other,
}

fn two_hand_kind(base_id: &str) -> Option<TwoHandKind> {
    let (_, path) = base_id.split_once("/Weapons/")?;
    let (hand, rest) = path.split_once('/')?;
    if !matches!(hand, "TwoHandWeapons" | "TwoHandWeapon") {
        return None;
    }
    let (class, name) = rest.split_once('/')?;
    Some(match class {
        "Bows" => TwoHandKind::Bow,
        "Staves" if name.contains("Quarterstaff") || name.contains("Warstaff") => {
            TwoHandKind::Quarterstaff
        }
        "Staves" => TwoHandKind::Staff,
        "TwoHandAxes" | "TwoHandMaces" | "TwoHandSwords" => TwoHandKind::GiantMelee,
        "Talismans" => TwoHandKind::Talisman,
        _ => TwoHandKind::Other,
    })
}

pub(crate) fn mod_slot(base: &BaseItemRecord, slot: S) -> S {
    if slot != S::WeaponOff {
        return slot;
    }
    match item_category(&base.id) {
        Some(ItemCategory::Quiver) => S::Quiver,
        Some(ItemCategory::Shield) => S::Shield,
        Some(ItemCategory::Focus) => S::Armour,
        Some(ItemCategory::Sceptre) => S::Jewellery,
        _ => slot,
    }
}

// Like a displayed defence, the header has no affix tags of its own.
const SPIRIT: &str = "base_spirit";

fn spirit_packet(source: String, slot: S, values: Vec<f64>, unique: Option<bool>) -> SourcePacket {
    SourcePacket {
        instance_id: super::SourceInstanceId(source),
        domain: SourceDomain::Item {
            slot,
            is_local_section: false,
        },
        // Preserve duplicate properties for the same validation as native packets.
        slots: values
            .into_iter()
            .map(|v| super::global_slot(SPIRIT, v))
            .collect(),
        provenance: super::Provenance {
            unique,
            ..Default::default()
        },
    }
}

struct DefenceExtractCtx<'a> {
    base: &'a BaseItemRecord,
    level: f64,
    allow_req_convert: bool,
    shown: [f64; 5],
}

struct ItemDefenceStats {
    flat: [f64; 5],
    inc: [f64; 5],
    ally_armour_share: f64,
    req_str_inc: f64,
}

// A zero header can mean an absent defence. Use the complete local roll to distinguish
// variants before falling back to native defences for omitted values.
pub(crate) fn armour_variant<'a>(
    candidates: &[&'a BaseItemRecord],
    level: u8,
    quality: f64,
    shown: [f64; 4],
    ward: f64,
    packets: &[SourcePacket],
) -> Option<&'a BaseItemRecord> {
    let &first = candidates.first()?;
    if first.armour.is_none() || candidates.iter().all(|b| b.armour == first.armour) {
        return Some(first);
    }
    if ward <= 0. && !shown.iter().any(|&v| v > 0.) {
        return None;
    }
    let mut matches = candidates.iter().copied().filter(|base| {
        if base.item_class != first.item_class || base.armour.is_none() {
            return false;
        }
        let ctx = DefenceExtractCtx {
            base,
            level: f64::from(level),
            allow_req_convert: false,
            shown: [0.; 5],
        };
        let mut stats = ItemDefenceStats::new(base);
        for roll in packets.iter().flat_map(|p| &p.slots) {
            stats.consume_slot(roll, &ctx);
        }
        let native = stats.settle([0.; 5], quality, true);
        native[..3] == shown[..3]
            && (shown[3] == 0. || native[3] == shown[3])
            && (ward == 0. || native[4] == ward)
    });
    let candidate = matches.next()?;
    matches.next().is_none().then_some(candidate)
}

impl ItemDefenceStats {
    fn new(base: &BaseItemRecord) -> Self {
        let a = base.armour.unwrap_or_default();
        Self {
            flat: [a.armour, a.evasion, a.energy_shield, a.block, a.ward].map(f64::from),
            inc: [0.; 5],
            ally_armour_share: 0.,
            req_str_inc: 0.,
        }
    }

    fn consume_slot(&mut self, s: &crate::StatSlot, ctx: &DefenceExtractCtx<'_>) -> bool {
        if !s.value.is_finite() {
            return false;
        }
        match s.stat_id.as_str() {
            "local_strength_requirement_+%" => {
                self.req_str_inc += s.value;
                return true;
            }
            "local_requirements_%_to_convert_to_strength" if ctx.allow_req_convert => return true,
            "local_requirements_%_to_convert_to_dexterity"
            | "local_requirements_%_to_convert_to_intelligence"
                if ctx.allow_req_convert || ctx.base.req_str == 0 =>
            {
                return true;
            }
            "local_%_of_item_armour_granted_to_allies_in_presence" if ctx.base.armour.is_some() => {
                self.ally_armour_share += s.value;
                return true;
            }
            _ => {}
        }
        let Some((fields, step)) = channels(&s.stat_id) else {
            return false;
        };
        if ctx.base.armour.is_none() {
            return false;
        }
        let dst = if s.stat_id.contains("_+%") {
            &mut self.inc
        } else {
            &mut self.flat
        };
        let value = step.map_or(1., |div| (ctx.level / div).floor()) * s.value;
        for &i in fields {
            dst[i] += value;
        }
        true
    }

    fn settle(&self, shown: [f64; 5], quality: f64, has_armour: bool) -> [f64; 5] {
        std::array::from_fn(|i| {
            if shown[i] > 0. {
                return shown[i];
            }
            let more = if i == 3 || !has_armour {
                1.
            } else {
                1. + quality / 100.
            };
            let scaled = (self.flat[i] * (100. + self.inc[i]) * more / 100.).max(0.);
            // Block is an integer percentage. Other defences round to the nearest point.
            if i == 3 {
                scaled.floor()
            } else {
                scaled.round()
            }
        })
    }
}

fn take_valid_armour_override(
    overrides: &mut Vec<ArmourOverride>,
    slot: S,
    base: &BaseItemRecord,
    unsup: &mut Vec<crate::UnsupportedEntry>,
) -> ([f64; 5], f64) {
    let Some(i) = overrides.iter().position(|v| v.0 == slot && v.1 == base.id) else {
        return ([0.; 5], 0.);
    };
    let ArmourOverride(_, _, values, ward, quality) = overrides.swap_remove(i);
    let shown = [values[0], values[1], values[2], values[3], ward];
    if shown
        .iter()
        .chain([&quality])
        .any(|v| !v.is_finite() || *v < 0.)
        || (base.armour.is_none() && values != [0.; 4])
    {
        unsup.log0(&base.id, "defences", "invalid_armour_override");
        return ([0.; 5], 0.);
    }
    (shown, quality)
}

fn extract_item_defence_stats(
    out: &mut BuildSpec,
    slot: S,
    kind: S,
    unique_slot: bool,
    ctx: &DefenceExtractCtx<'_>,
    trace: &mut super::SourceTrace,
) -> ItemDefenceStats {
    let mut stats = ItemDefenceStats::new(ctx.base);
    out.packets.retain_mut(|p| {
        let src = p.domain.slot();
        let id = &p.provenance.entity_id;
        if (src != kind && src != slot)
            || p.slots.is_empty()
            || !(id == &ctx.base.id || unique_slot && id.is_empty())
            || p.instance_id.is_squire()
        {
            return true;
        }
        p.slots.retain(|s| {
            let consumed = stats.consume_slot(s, ctx);
            if consumed {
                trace.record(&p.instance_id.0, || {
                    if channels(&s.stat_id)
                        .is_some_and(|(fields, _)| fields.iter().all(|&i| ctx.shown[i] > 0.))
                    {
                        super::SourceRoute::DisplayedDefence
                    } else {
                        super::SourceRoute::EquipmentDefence
                    }
                });
            }
            out.resolved_slots += usize::from(consumed);
            !consumed
        });
        !p.slots.is_empty()
    });
    stats
}

pub(crate) fn non_sceptre_weapon_spirit_stat(stat_id: &str) -> Option<&'static str> {
    match stat_id {
        "local_spirit" => Some("base_spirit_from_equipment"),
        "local_spirit_+%" => Some("spirit_+%"),
        _ => None,
    }
}

pub(crate) fn is_preapplied_explicit_magnitude_stat(id: &str) -> bool {
    matches!(
        id,
        "local_non_unique_item_explicit_prefix_mod_magnitudes_+%"
            | "local_non_unique_item_explicit_suffix_mod_magnitudes_+%"
    ) || id
        .strip_prefix("heist_enchantment_")
        .or_else(|| id.strip_prefix("local_explicit_"))
        .and_then(|s| s.strip_suffix("_mod_effect_+%"))
        .is_some()
}

fn is_wegame_non_rune_packet(id: &str) -> bool {
    !id.contains(":rune:")
        && !id.ends_with(":rune")
        && (id.starts_with("wg_item:")
            || id.starts_with("wg_gear_jewel:")
            || id.starts_with("wg_tree_jewel:"))
}

pub(super) fn resolve_preapplied_explicit_magnitudes(
    out: &mut BuildSpec,
    trace: &mut super::SourceTrace,
) {
    out.packets.retain_mut(|p| {
        if p.slots.is_empty()
            || p.instance_id.is_squire()
            || p.provenance.unique != Some(false)
            || !is_wegame_non_rune_packet(&p.instance_id.0)
        {
            return true;
        }
        p.slots.retain(|s| {
            let consumed = s.value.is_finite() && is_preapplied_explicit_magnitude_stat(&s.stat_id);
            if consumed {
                trace.record(&p.instance_id.0, || super::SourceRoute::EquipmentEffect);
                out.resolved_slots += 1;
            }
            !consumed
        });
        !p.slots.is_empty() || p.provenance.augments.is_some()
    });
}

/// Clipboard decoding prefers local stats on weapons, which turns non-sceptre weapon
/// Spirit lines (`+X to Spirit`, `X% increased/reduced Spirit`) into `local_spirit*`.
/// Restore global IDs only on clipboard and WeGame (`wg_item:`) packets bound to an
/// equipped non-sceptre weapon.
fn normalize_non_sceptre_weapon_spirit(
    packets: &mut [SourcePacket],
    gear: &[(S, &BaseItemRecord)],
) {
    for pkt in packets {
        let slot = match pkt.domain {
            SourceDomain::Clipboard { slot, .. } => slot,
            SourceDomain::Item { slot, .. } if pkt.instance_id.0.starts_with("wg_item:") => slot,
            _ => continue,
        };
        if pkt.instance_id.is_squire() || !slot.is_weapon() {
            continue;
        }
        let matched = gear.iter().any(|&(gear_slot, base)| {
            gear_slot == slot
                && mod_slot(base, gear_slot) == slot
                && item_category(&base.id) != Some(ItemCategory::Sceptre)
                && pkt.provenance.entity_id == base.id
        });
        if !matched {
            continue;
        }
        for s in &mut pkt.slots {
            if let Some(global_id) = non_sceptre_weapon_spirit_stat(&s.stat_id) {
                s.stat_id = global_id.to_owned();
                s.is_local = false;
            }
        }
    }
}

impl ResolveCtx<'_> {
    /// Validate active main-hand / off-hand weapon combinations against PoE2 two-handed rules
    /// and passive overrides. Runs before `item_bonuses` consumes `keystone_arcane_archery`.
    pub(super) fn resolve_weapon_offhand_legality(&mut self, hands: &[(S, &BaseItemRecord)]) {
        let main = hands
            .iter()
            .find(|(s, _)| *s == S::WeaponMain)
            .map(|(_, b)| *b);
        let main_2h = main.and_then(|b| two_hand_kind(&b.id));
        let has_giants_blood = super::packet_sum(&self.out.packets, "keystone_giants_blood") > 0.
            || super::packet_sum(&self.out.packets, "can_wield_2h_axe_sword_mace_in_one_hand") > 0.;
        let has_staff_focus =
            super::packet_sum(&self.out.packets, "can_equip_staff_with_focus") > 0.;
        let has_arcane_archery =
            super::packet_sum(&self.out.packets, "keystone_arcane_archery") > 0.;

        for &(slot, off) in hands.iter().filter(|(s, _)| *s != S::WeaponMain) {
            let off_cat = item_category(&off.id);
            let violation: Option<(&str, &str)> = match two_hand_kind(&off.id) {
                Some(TwoHandKind::GiantMelee) if !has_giants_blood => {
                    Some(("keystone_giants_blood", "requires_giants_blood"))
                }
                Some(TwoHandKind::GiantMelee) => None,
                Some(_) => Some((off.id.as_str(), "two_handed_weapon_in_off_hand")),
                None => None,
            }
            .or_else(|| {
                if off_cat == Some(ItemCategory::Quiver) && main_2h != Some(TwoHandKind::Bow) {
                    return Some((off.id.as_str(), "quiver_requires_bow"));
                }
                match main_2h? {
                    TwoHandKind::Bow => match off_cat {
                        Some(ItemCategory::Quiver) => None,
                        Some(ItemCategory::Wand) if has_arcane_archery => None,
                        Some(ItemCategory::Wand) => {
                            Some(("keystone_arcane_archery", "requires_arcane_archery"))
                        }
                        _ => Some((off.id.as_str(), "two_handed_weapon_offhand")),
                    },
                    TwoHandKind::Staff => match off_cat {
                        Some(ItemCategory::Focus) if has_staff_focus => None,
                        Some(ItemCategory::Focus) => Some((
                            "can_equip_staff_with_focus",
                            "requires_instruments_of_power",
                        )),
                        _ => Some((off.id.as_str(), "two_handed_weapon_offhand")),
                    },
                    TwoHandKind::GiantMelee => (!has_giants_blood)
                        .then_some(("keystone_giants_blood", "requires_giants_blood")),
                    TwoHandKind::Talisman => {
                        // Talisman + off-hand Sceptre is validated in `resolve_sceptres`.
                        if off_cat == Some(ItemCategory::Sceptre) && slot == S::WeaponOff {
                            None
                        } else {
                            Some((off.id.as_str(), "two_handed_weapon_offhand"))
                        }
                    }
                    TwoHandKind::Quarterstaff | TwoHandKind::Other => {
                        Some((off.id.as_str(), "two_handed_weapon_offhand"))
                    }
                }
            });
            if let Some((stat_id, reason)) = violation {
                self.unsup.log0(&off.id, stat_id, reason);
            }
        }
    }

    pub(super) fn resolve_sceptres(&mut self, gear: &[(S, &BaseItemRecord)]) {
        normalize_non_sceptre_weapon_spirit(&mut self.out.packets, gear);
        let talisman = gear.iter().any(|(s, b)| {
            *s == S::WeaponMain && item_category(&b.id) == Some(ItemCategory::Talisman)
        });
        for &(slot, base) in gear
            .iter()
            .filter(|(_, b)| item_category(&b.id) == Some(ItemCategory::Sceptre))
        {
            let belongs = |p: &SourcePacket| {
                !p.instance_id.is_squire()
                    && p.provenance.entity_id == base.id
                    && (p.domain.slot() == slot || p.domain.slot() == mod_slot(base, slot))
            };
            if talisman && slot == S::WeaponOff {
                let key = super::reservation::LORD_OF_THE_WILDS;
                let mut rarity = self
                    .out
                    .packets
                    .iter()
                    .filter(|p| belongs(p))
                    .filter_map(|p| p.provenance.unique);
                let reason = match rarity.next() {
                    _ if super::packet_sum(&self.out.packets, key) <= 0. => {
                        Some("requires_lord_of_the_wilds")
                    }
                    Some(first) if rarity.any(|v| v != first) => Some("conflicting_sceptre_rarity"),
                    Some(true) => Some("unique_sceptre_with_talisman"),
                    None => Some("missing_sceptre_rarity"),
                    Some(false) => None,
                };
                if let Some(reason) = reason {
                    self.unsup.log0(&base.id, key, reason);
                }
            }
            let rolls = self
                .out
                .packets
                .iter()
                .filter(|p| belongs(p))
                .flat_map(|p| &p.slots);
            let mut shown = rolls.clone().filter(|s| s.stat_id == SPIRIT);
            let valid = match (shown.next(), shown.next()) {
                (Some(s), None) if s.value >= 0. && s.value.fract() == 0. => true,
                // A zero header can be omitted. Require a local reduction that proves zero.
                (None, _) => {
                    let reduction = rolls
                        .filter(|s| {
                            s.stat_id == "local_spirit_+%"
                                || (s.stat_id == "spirit_+%" && s.value > 0.)
                        })
                        .map(|s| s.value)
                        .sum::<f64>();
                    if reduction > -100. {
                        self.unsup.log0(&base.id, SPIRIT, "missing_sceptre_spirit");
                    }
                    reduction <= -100.
                }
                _ => {
                    self.unsup.log0(&base.id, SPIRIT, "invalid_sceptre_spirit");
                    false
                }
            };
            // The displayed value includes local modifiers. The clipboard can
            // resolve the same wording as a global roll for an off-hand sceptre.
            self.out.packets.retain_mut(|p| {
                if !belongs(p) || p.slots.is_empty() {
                    return true;
                }
                p.slots.retain(|s| match s.stat_id.as_str() {
                    SPIRIT => valid,
                    "local_spirit" | "local_spirit_+%" | "spirit_+%" => {
                        self.trace.record(&p.instance_id.0, || {
                            if valid {
                                super::SourceRoute::SceptreSpirit
                            } else {
                                super::SourceRoute::MissingSpirit
                            }
                        });
                        self.out.resolved_slots += usize::from(valid);
                        false
                    }
                    _ => true,
                });
                !p.slots.is_empty()
            });
        }
    }

    fn resolve_slot_rule(&mut self, stat: &str) {
        let (_, n) = super::strip_stat_sums_where(
            &mut self.out.packets,
            [stat],
            |_| true,
            |id| self.trace.record(id, || super::SourceRoute::EquipmentSlot),
        );
        self.out.resolved_slots += n;
    }

    pub(super) fn resolve_hand_wraps(&mut self, gear: &[(S, &BaseItemRecord)]) {
        if super::packet_sum(&self.out.packets, "ascendancy_hand_wraps") != 1. {
            return;
        }
        // Way of the Stonefist transforms equipped gloves to Fists of Stone with transformed
        // explicits. Only resolve when no untransformed gloves are equipped.
        let ok = gear
            .iter()
            .filter(|(_, b)| item_category(&b.id) == Some(ItemCategory::Gloves))
            .all(|(_, b)| b.id.contains("FourGlovesDexIntAscendancy"));
        if ok {
            self.resolve_slot_rule("ascendancy_hand_wraps");
        }
    }

    pub(super) fn resolve_disabled_chest(&mut self, gear: &[(S, &BaseItemRecord)]) {
        if super::packet_sum(&self.out.packets, "disable_chest_slot") != 1. {
            return;
        }
        // The Bringer of Rain disables the Body Armour slot; fail closed if any chest is equipped.
        let is_body = |id: &str| item_category(id) == Some(ItemCategory::BodyArmour);
        let has_body = gear.iter().any(|(_, b)| is_body(&b.id))
            || self.out.equipped_bases.iter().any(|(_, id)| is_body(id))
            || self.out.item_armour_overrides.iter().any(|o| is_body(&o.1))
            || self.out.packets.iter().any(|p| {
                !p.instance_id.is_squire()
                    && (is_body(&p.provenance.entity_id)
                        || p.instance_id.0.contains("Body Armour")
                        || p.instance_id.0.contains("BodyArmour"))
            })
            || self
                .out
                .rune_slots
                .iter()
                .any(|(slot, _)| slot.starts_with("Body Armour"));
        if !has_body {
            self.resolve_slot_rule("disable_chest_slot");
        }
    }

    pub(super) fn resolve_defences(&mut self, gear: &[(S, &BaseItemRecord)], shield_block: f64) {
        let out = &mut self.out;
        let uses_bgh_req_str = super::packet_sum(
            &out.packets,
            "armour_+_from_%_strength_requirements_from_boots_gloves_helmets",
        ) > 0.;
        let mut overrides = std::mem::take(&mut out.item_armour_overrides);
        for &(slot, base) in gear {
            let is_bgh = slot == S::Armour
                && matches!(
                    item_category(&base.id),
                    Some(ItemCategory::Boots | ItemCategory::Gloves | ItemCategory::Helmet)
                );
            let (shown, quality) =
                take_valid_armour_override(&mut overrides, slot, base, self.unsup);
            let kind = mod_slot(base, slot);
            let unique_slot = gear.iter().filter(|(s, b)| mod_slot(b, *s) == kind).count() == 1;
            let ctx = DefenceExtractCtx {
                base,
                level: f64::from(out.level),
                allow_req_convert: !is_bgh || !uses_bgh_req_str,
                shown,
            };
            let stats = extract_item_defence_stats(out, slot, kind, unique_slot, &ctx, self.trace);
            if is_bgh && base.req_str > 0 {
                out.boots_gloves_helmet_req_str +=
                    (f64::from(base.req_str) * (1. + stats.req_str_inc / 100.).max(0.)).floor();
            }
            let [armour, evasion, es, block, ward] =
                stats.settle(shown, quality, base.armour.is_some());
            if base.armour.is_none() && ward == 0. {
                continue;
            }
            let a = base.armour.unwrap_or_default();
            out.armour_movement_bp = out.armour_movement_bp.saturating_add(a.movement_speed_bp);
            out.ally_armour += armour * stats.ally_armour_share / 100.;
            out.base_armour += armour;
            out.base_evasion += evasion;
            out.base_es += es;
            out.base_ward += ward;
            if kind == S::Shield {
                let base_block = if shield_block > 0. {
                    shield_block
                } else {
                    block
                };
                out.base_block_chance = out.base_block_chance.max(base_block);
            }
            out.item_armour_overrides.push(ArmourOverride(
                slot,
                base.id.clone(),
                [armour, evasion, es, block],
                ward,
                quality,
            ));
        }
        for item in overrides {
            self.unsup
                .log0(item.1, "defences", "orphan_armour_override");
        }
    }
}

// Imported values are a preview. Remove those projections before resolving current equipment.
pub(crate) fn restore_rolls(build: &mut BuildSpec, unsup: &mut Vec<crate::UnsupportedEntry>) {
    build.packets.retain_mut(|p| {
        let item = &p.provenance;
        if let Some((owner, source)) = item.reflection.as_deref() {
            if owner == source
                || p.domain.slot() != S::Jewellery
                || p.instance_id.0.strip_suffix("_reflected") != Some(source.0.as_str())
            {
                unsup.log0(&p.instance_id.0, REFLECT, "invalid_ring_source");
            }
            return false;
        }
        if item
            .ring
            .is_some_and(|n| !(1..=3).contains(&n) || p.domain.slot() != S::Jewellery)
        {
            unsup.log0(&p.instance_id.0, "ring", "invalid_ring_source");
            return false;
        }
        let rolls = std::mem::take(&mut p.provenance.rolls);
        if !rolls.is_empty() {
            if p.domain.slot() == S::Unknown
                || rolls.len() != p.slots.len()
                || !rolls.iter().all(|v| v.is_finite())
            {
                unsup.log0(&p.instance_id.0, "rolls", "invalid_item_rolls");
                return false;
            }
            for (s, v) in p.slots.iter_mut().zip(rolls) {
                s.value = v;
            }
        }
        true
    });
}

const REFLECT: &str = "local_ring_duplicate_other_ring";

// Only the two original rings can reflect one another. The third ring has no opposite.
fn reflect_ring(build: &mut BuildSpec, preview: bool, trace: &mut super::SourceTrace) {
    let packets = &mut build.packets;
    let mut markers = packets.iter().enumerate().filter_map(|(i, p)| {
        let n @ (1 | 2) = p.provenance.ring? else {
            return None;
        };
        matches!(&p.slots[..], [s] if s.stat_id == REFLECT && s.value == 1.).then_some((i, n, p))
    });
    let (Some((index, slot, owner)), None) = (markers.next(), markers.next()) else {
        return;
    };
    let rings = build
        .equipped_bases
        .iter()
        .filter(|(s, id)| *s == S::Jewellery && item_category(id) == Some(ItemCategory::Ring));
    let equipped = |p: &SourcePacket| rings.clone().any(|(_, id)| id == &p.provenance.entity_id);
    if !equipped(owner) || rings.clone().count() < 2 {
        return;
    }
    let mut copies = Vec::new();
    for src in packets
        .iter()
        .filter(|p| p.provenance.ring == Some(3 - slot) && equipped(p))
    {
        let mut copy = src.clone();
        copy.provenance.reflection = Some(Box::new((
            owner.instance_id.clone(),
            src.instance_id.clone(),
        )));
        copy.provenance.ring = Some(slot);
        copy.provenance
            .entity_id
            .clone_from(&owner.provenance.entity_id);
        copy.instance_id.0.push_str("_reflected");
        copies.push(copy);
    }
    if !preview && !copies.is_empty() {
        trace.record(&owner.instance_id.0, || super::SourceRoute::ReflectedRing);
        packets.remove(index);
        build.resolved_slots += 1;
    }
    packets.extend(copies);
}

pub(crate) fn scalable(pack: &GamePack, id: &str) -> bool {
    pack.stats
        .binary_search_by(|row| row.id.as_str().cmp(id))
        .is_ok_and(|i| !pack.stats[i].unscalable)
}

pub(crate) fn scale_item(pack: &GamePack, packet: &mut SourcePacket, pct: f64, preview: bool) {
    scale_item_filtered(pack, packet, pct, preview, false);
}

fn scale_item_filtered(
    pack: &GamePack,
    packet: &mut SourcePacket,
    pct: f64,
    preview: bool,
    skip_local_defences: bool,
) {
    if pct == 0. {
        return;
    }
    if preview {
        packet.provenance.rolls = packet.slots.iter().map(|s| s.value).collect();
    }
    for s in &mut packet.slots {
        if skip_local_defences && channels(&s.stat_id).is_some() {
            continue;
        }
        if scalable(pack, &s.stat_id) {
            let v = s.value * (100. + pct).max(0.) / 100.;
            s.value = if s.value.fract() == 0. { v.trunc() } else { v };
        }
    }
}

pub(crate) fn item_bonuses(
    pack: &GamePack,
    build: &mut BuildSpec,
    preview: bool,
    trace: &mut super::SourceTrace,
) {
    reflect_ring(build, preview, trace);
    let (mut rings, mut amulet, mut quiver, mut focus, mut archery) = ([0.; 3], 0., 0., 0., false);
    let mut effect = |stat: &str, v: f64| {
        match stat {
            "equipped_ring1_effect_of_bonuses_+%" => rings[0] += v,
            "equipped_ring2_effect_of_bonuses_+%" => rings[1] += v,
            "equipped_rings_effect_of_bonuses_+%" => rings[2] += v,
            "equipped_amulet_effect_of_bonuses_+%" => amulet += v,
            "equipped_jewellery_effect_of_bonuses_+%" => {
                rings[2] += v;
                amulet += v;
            }
            "keystone_arcane_archery" if v == 1. => archery = true,
            "quiver_mod_effect_+%" => quiver += v,
            "focus_mod_effect_+%" => focus += v,
            _ => return false,
        }
        true
    };
    if preview {
        for id in &build.allocated_passives {
            if let Some(node) = pack.passive(*id) {
                for (stat, v) in &node.stats {
                    effect(stat, f64::from(*v));
                }
            }
        }
    }
    build.packets.retain_mut(|p| {
        if p.slots.is_empty()
            || p.instance_id.is_squire()
            || matches!(p.domain, SourceDomain::Skill { .. })
        {
            return true;
        }
        p.slots.retain(|s| {
            let applied = effect(&s.stat_id, s.value);
            if applied && !preview {
                trace.record(&p.instance_id.0, || super::SourceRoute::EquipmentEffect);
                build.resolved_slots += 1;
            }
            preview || !applied
        });
        !p.slots.is_empty()
    });
    if rings == [0.; 3] && amulet == 0. && quiver == 0. && focus == 0. && !archery {
        return;
    }
    let off_quiver = quiver != 0.
        && build
            .equipped_bases
            .iter()
            .any(|(s, id)| *s == S::WeaponOff && item_category(id) == Some(ItemCategory::Quiver));
    let off_focus = focus != 0.
        && build.equipped_bases.iter().any(|(s, id)| {
            matches!(*s, S::WeaponOff | S::Armour) && item_category(id) == Some(ItemCategory::Focus)
        });
    for p in &mut build.packets {
        if p.instance_id.is_squire() {
            continue;
        }
        let item = &p.provenance;
        let cat = item_category(&item.entity_id);
        let is_focus = cat == Some(ItemCategory::Focus)
            || (off_focus && p.domain.slot() == S::WeaponOff && item.entity_id.is_empty());
        let pct = match p.domain.slot() {
            S::Jewellery if item.ring.is_some() || cat == Some(ItemCategory::Ring) => {
                rings[2]
                    + match item.ring {
                        Some(1) => rings[0],
                        Some(2) => rings[1],
                        _ => 0.,
                    }
            }
            S::Jewellery if cat == Some(ItemCategory::Amulet) => amulet,
            S::Quiver => quiver,
            S::WeaponOff if off_quiver => quiver,
            S::Armour | S::WeaponOff if is_focus => focus,
            S::WeaponMain | S::WeaponOff if archery && cat == Some(ItemCategory::Wand) => -50.,
            _ => continue,
        };
        scale_item_filtered(pack, p, pct, preview, is_focus);
    }
}
