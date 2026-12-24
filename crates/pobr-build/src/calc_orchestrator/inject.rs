//! The injection stages of `calculate_with_data` (a split of the main flow: behavior
//! unchanged, purely grouped).
//!
//! The `inject_*` free functions below are extracted stage by stage from
//! `calculate_with_data`'s main flow; each corresponds to a self-contained injection
//! stage from the original flow (depends only on session + build/data/options, no
//! cross-stage intermediate state), called in the exact same order as the original
//! inline code → zero behavior change (backed by the parity gate's value-for-value check).
//!
//! Division of labor with `mod.rs`: `mod.rs` keeps the orchestration backbone (the
//! `calculate*` entry points + the non-injection `stage_*` functions); this module
//! carries the isomorphic work of "pouring mods into the session", including the
//! `stage_inject_*` functions.

// The orchestration backbone's (`mod.rs`) types and sibling-module helpers are brought
// in via glob import — matching the style of the rest of the `calc_orchestrator::*` submodules.
use pobr_calc::Modifier;
use pobr_calc::calc::utility::charm_slot_in_pack;
use pobr_data::item::{EquipmentSlot, Item};
use pobr_data::modifier::ModType;
use pobr_data::monster::EnemyTier;
use pobr_data::source::{ModifierSource, SourceId, SourceKind};
use pobr_rules::ItemModSection;
use pobr_rules::rules::config_interpreter::ConfigInputValue;
use pobr_rules::rules::skill_stats::{CHAOS_DAMAGE_PER_DECAY_CONSUMED, HERALD_DECAY_CONSUMED};
use pobr_rules::session::CalculationSession;
use pobr_rules::skill_env::EffectLookup;

pub(crate) const MULT_HERALD: &str = "Herald";
pub(crate) const MULT_CORRUPTED_ITEM: &str = "CorruptedItem";
pub(crate) const MULT_NON_CORRUPTED_ITEM: &str = "NonCorruptedItem";
pub(crate) const MULT_EQUIPPED_ITEMS_WITH_FIRE_RESISTANCE: &str = "EquippedItemsWithFireResistance";
pub(crate) const MULT_EQUIPPED_ITEMS_WITH_COLD_RESISTANCE: &str = "EquippedItemsWithColdResistance";
pub(crate) const MULT_EQUIPPED_ITEMS_WITH_LIGHTNING_RESISTANCE: &str =
    "EquippedItemsWithLightningResistance";
pub(crate) const MULT_GRAND_SPECTRUM: &str = "GrandSpectrum";

use super::collect::{
    append_granted_passives, character_base, engine_ctx, filter_item_parseable, gate_parses,
    keystone_mod_map, parse_grant_line, passive_effect_copies, resolve_gems, resolve_passive_nodes,
};
use super::conditions::{ammo_type_count, grenade_type_count};
use super::context::CalculationContext;
use super::item::defence::{
    defence_base_modifiers, is_local_spirit_mod, item_spirit_modifiers, item_ward_modifiers,
    per_slot_defence_multipliers, per_slot_socket_multipliers, shield_base_block,
    shield_block_modifiers,
};
use super::item::mirror::{kalandra_reflected_ring, scale_item_bonuses};
use super::item::weapon::{
    clean_item_text, is_weapon_local_mod, parse_bare_added_damage, parse_weapon_local_crit,
};
use super::skill::buffs::{
    buff_skill_specs, herald_skill_names, spirit_reservation_modifiers, support_buff_specs,
    warcry_skill_specs,
};
use super::skill::mods::{
    corpse_explosion_modifiers, crossbow_reload_modifiers, dot_flag_modifiers,
    main_skill_modifiers, resolved_enemy_level, support_modifiers, unselected_set_global_modifiers,
};
use super::skill::resolve::parse_gem_property_bonus;
use super::skill::triggers::trigger_modifiers;
use super::sources::{GEM_PROPERTY_READER, LineFate, LineHolder, SourceWriter, item_sections_mut};
use super::{DataOrchestratorOptions, SelectionScope, StageCtx};
use crate::build::{Build, SocketGroup};
use crate::build_data::BuildData;
use crate::error::BuildError;
use pobr_rules::CampaignProgress;
use pobr_rules::skill_env::{
    item_per_level_defence, parse_has_per_level_defence, parse_local_defence_flat,
    parse_local_defence_inc,
};

/// Stage 1d: item base defence (armour/evasion/ES) + shield base block + per-item Spirit/Ward → BASE mods.
pub(super) fn inject_defence_base(session: &mut SourceWriter, build: &Build, data: &BuildData) {
    // Local flat/increased modifiers and quality are already folded into each item.
    session.add_modifiers(defence_base_modifiers(build, data));
    // 1d'. Shield base block → `ShieldBlockChance` BASE (13-G8).
    //      PoB2 CalcDefence.lua:975-980 reads Weapon 2/3's `armourData.BlockChance` as
    //      the shield base; the catalog value is injected via overlay/base_item_overrides merge.
    session.add_modifiers(shield_block_modifiers(build, data));
    // 1d''. Per-item Spirit (a weapon's rolled `Spirit:` line / catalog base spirit) →
    //       `Spirit` BASE (13-G11; matching PoB2 CalcSetup.lua:1275-1277's
    //       `item.spiritValue → NewMod("Spirit","BASE")`).
    session.add_modifiers(item_spirit_modifiers(build, data));
    // 1d'''. Per-item Ward (rolled `Ward:` line / catalog base ward) → `Ward` BASE
    //        (13-G14; matching PoB2 CalcDefence.lua:1158-1186's armourData.Ward
    //        per-slot aggregation).
    session.add_modifiers(item_ward_modifiers(build, data));
}

/// Supplies utility bases and payloads; finalization selects active or constant effects.
pub(super) fn inject_flasks_charms(session: &mut SourceWriter, build: &Build, data: &BuildData) {
    // Both selected and unselected slots supply per-item properties. Unselected
    // flask payloads are retained for explicit constant effects such as Reverie;
    // merge_flasks_charms checks their base and rarity after all sources arrive.
    // Charms still require a selected slot and an available CharmLimit.
    for (active, (slot_name, item)) in build.utility_slots.iter().map(|item| (true, item)).chain(
        build
            .inactive_utility_slots
            .iter()
            .map(|item| (false, item)),
    ) {
        if slot_name.starts_with("Charm ")
            && !charm_slot_in_pack(slot_name, data.constants.game().charm_limit_cap)
        {
            continue;
        }
        // A charm base's inherent buff (e.g. Ruby Charm's `+25% to Fire Resistance`) is
        // **not in the item text** — it's a base attribute (vendor's
        // `Item.lua:838-844` folds `base.charm.buff` line by line into
        // `buffModList`). `charm_buff` is fetched from base_items and merged into the
        // item's implicit text stream, so `ingest_flask_charm` packages it into the
        // CharmBuff payload alongside everything else (same charm-slot attribution,
        // effect-scaled together during merge). No buff (non-charm / an immunity-type
        // item not modeled) → the raw item is injected directly.
        //
        // Name matching: a magic charm's `item.base` is the item's full name (a single
        // line of prefix+base+suffix; `parse_base` takes the sole name line), so an
        // exact-name lookup against base_items misses. The 13 charm base names
        // ("Ruby Charm" etc.) aren't substrings of each other, so "full name contains
        // base name" reliably locates it (a normal/rare item whose full name equals
        // the base name matches too).
        let item_name = item.base.to_string();
        let base = match_utility_base(&item_name, data);
        if let Some(utility) = base.and_then(|base| base.utility.as_ref()) {
            session.add_utility_base(slot_name, item, utility);
        }
        if !active {
            session.add_inactive_utility_properties(slot_name, item);
            continue;
        }
        let base_buff = base
            .map(|base| base.charm_buff.as_slice())
            .unwrap_or_default();
        if base_buff.is_empty() {
            session.add_flask_charm(slot_name, item);
        } else {
            let mut augmented = item.clone();
            augmented.implicit_texts.extend(base_buff.iter().cloned());
            session.add_flask_charm(slot_name, &augmented);
        }
    }
}

fn match_utility_base<'d>(
    item_name: &str,
    data: &'d BuildData,
) -> Option<&'d pobr_data::catalog::BaseItemDef> {
    data.base_items
        .values()
        .filter(|def| def.utility.is_some() || !def.charm_buff.is_empty())
        .filter(|def| item_name.contains(def.name.as_str()))
        .max_by(|a, b| {
            a.name
                .len()
                .cmp(&b.name.len())
                .then_with(|| a.name.cmp(&b.name))
                .then_with(|| a.id.cmp(&b.id))
        })
}

/// Stage 4: skill gems classified as active/support, each injected via its own attribution entry point.
pub(super) fn inject_skill_gems(
    session: &mut SourceWriter,
    build: &Build,
    data: &BuildData,
) -> Result<(), BuildError> {
    // 4. Skill gems: classified as active/support, each injected via its own attribution entry point.
    for gem in resolve_gems(build, data) {
        if gem.is_support {
            session
                .add_support_gem(&gem)
                .map_err(|e| BuildError::Parse(e.to_string()))?;
        } else {
            session
                .add_skill_gem(&gem)
                .map_err(|e| BuildError::Parse(e.to_string()))?;
        }
    }
    Ok(())
}

/// Stages 4b/4b'/4b'': aura/curse BuffSpec + support-granted buffs + herald presence count/condition injection.
pub(super) fn inject_buffs_and_heralds(
    context: &mut CalculationContext,
    session: &mut SourceWriter,
    scope: SelectionScope<'_>,
) {
    let (build, data) = (scope.build, scope.data);
    for (index, member) in build
        .party
        .members
        .iter()
        .enumerate()
        .filter(|(_, m)| m.enabled)
    {
        let effects = crate::party::member_effects(member, index, &data.skill_type_table);
        for (source, text, parsed) in effects.lines {
            session.note_line(
                &source,
                &text,
                if parsed && source.id.ends_with(".EnemyConditions") {
                    super::sources::LineFate::ReadBy("party enemy condition")
                } else if parsed {
                    super::sources::LineFate::LeftOut(
                        "a stronger copy or the curse limit excluded this party effect",
                    )
                } else {
                    super::sources::LineFate::Unparsed
                },
            );
            if !parsed {
                context
                    .support_limits
                    .push(format!("Party {}: {text}", member.name));
            }
        }
        for spec in effects.buffs {
            session.add_party_buff_skill(spec);
        }
        session.add_enemy_modifiers(effects.enemy);
        for condition in effects.conditions {
            session.set_condition(condition, true);
        }
    }
    // 4b. Aura/curse skills → BuffSpec injected via `session.add_buff_skill` (per the
    //     §2.4 contract), consumed by pobr-core's buff_pass (env_finalize stage 4;
    //     cfg.mode_buffs is already set above): an aura defensive buff (Discipline→
    //     EnergyShield, Purity of Fire→FireResistance…) has the AuraEffect-family
    //     multiplier zone applied (CalcPerform.lua:2102-2105) before merging into the
    //     player db; a curse goes through priority/limit/slot assignment (:2829-2896).
    //     The static direct injection `aura_buff_modifiers` used before the C5-2 switch
    //     is now off.
    let buff_specs = buff_skill_specs(context, scope);
    // A `Multiplier:<X>` BASE in the buff payload → bridged to cfg.multipliers
    // (matching vendor's GetMultiplier, which sums modDB's `Multiplier:<X>`
    // globally, ModStore.lua:369; PoBR's ModTag::Multiplier reads from a
    // pre-populated cfg.multipliers table, so this must be explicitly backfilled
    // here). Deduplicate same-name buff copies by max so duplicate socket groups
    // do not stack limits, then add each distinct buff's max onto any pre-existing
    // multiplier. The first consumer = Sigil of Power's
    // `Multiplier:SigilOfPowerMaxStages` BASE 4 (the limitVar denominator for the
    // per-stage MORE).
    apply_buff_multiplier_backfill(session, &buff_specs);
    for spec in buff_specs {
        session.add_buff_skill(spec);
    }
    for spec in pobr_rules::skill_env::flame_wall_buff_specs(
        &scope,
        data,
        scope.gem_property_bonuses(),
        session.config(),
    ) {
        session.add_buff_skill(spec);
    }
    // 4b'. Player-side buffs granted by supports (Precision I/II → Accuracy INC,
    //     sup_dex.lua:4181-4250) → BuffSpec(kind=Buff); buff_pass's Buff branch
    //     (CalcPerform.lua:1949-1962) applies the BuffEffect multiplier zone before merging into the player db.
    for spec in support_buff_specs(context, scope) {
        session.add_buff_skill(spec);
    }

    // 4b'''. (Pre-existing #9) Warcry skills → WarcrySpec injected via
    //     `session.add_warcry_skill`, consumed by pobr-core's `calc::warcry` (before
    //     perform's hand pass): uptime is computed as
    //     `min((exert count/main skill speed)/(cooldown+cast time), 1)`, then the
    //     warcry's offensive effect (Infernal Cry's `DamageGainAsFire`) is scaled and
    //     injected accordingly (CalcOffence.lua:3203-3256).
    for spec in warcry_skill_specs(context, scope) {
        session.add_warcry_skill(spec);
    }

    // 4b''. Herald presence count/condition (matching vendor CalcPerform.lua:1792-1805's
    //     mode_buffs section — this orchestration path always sets mode_buffs=true):
    //     active skills with `Herald` in `skill_types` among the enabled groups are
    //     deduplicated by display name → `Multiplier:Herald` = the count +
    //     `Condition:AffectedByHerald`; each herald also sets
    //     `AffectedBy<name with spaces stripped>` (matching vendor's buff-branch
    //     naming `buff.name:gsub(" ","")`; "Herald of Plague" →
    //     AffectedByHeraldofPlague — "of" stays lowercase). Consumed by mod_parser's
    //     herald condition suffix family (ModParser.lua:1826/:6326-6328).
    let heralds = herald_skill_names(build, data);
    if !heralds.is_empty() {
        session.set_multiplier(MULT_HERALD, heralds.len() as f64);
        session.set_condition("AffectedByHerald", true);
        for name in &heralds {
            session.set_condition(format!("AffectedBy{}", name.replace(' ', "")), true);
        }
    }
}

fn apply_buff_multiplier_backfill(session: &mut SourceWriter, specs: &[pobr_calc::calc::BuffSpec]) {
    let mut by_buff: std::collections::BTreeMap<(&str, &str), f64> =
        std::collections::BTreeMap::new();
    for spec in specs {
        for m in &spec.mods {
            if let Some(var) = m.name.as_str().strip_prefix("Multiplier:")
                && m.mod_type == ModType::Base
                && let Some(v) = m.value.as_number()
            {
                by_buff
                    .entry((spec.name.as_str(), var))
                    .and_modify(|existing| *existing = existing.max(v))
                    .or_insert(v);
            }
        }
    }
    let mut totals: std::collections::BTreeMap<&str, f64> = std::collections::BTreeMap::new();
    for ((_, var), v) in by_buff {
        *totals.entry(var).or_insert(0.0) += v;
    }
    for (var, delta) in totals {
        let existing = session
            .config()
            .multipliers
            .get(var)
            .copied()
            .unwrap_or(0.0);
        session.set_multiplier(var, existing + delta);
    }
}

/// Socketed supports in enabled groups, using the game's SkillGems.GemColour:
/// 1 = strength/red, 2 = dexterity/green, 3 = intelligence/blue.
/// Legacy majority lines require more than half of all supports. The current
/// Crystallised Immunities text requires more of one colour than any other.
pub(super) fn inject_support_gem_counts(
    session: &mut CalculationSession,
    build: &Build,
    data: &BuildData,
) {
    let (mut r, mut g, mut b) = (0.0_f64, 0.0_f64, 0.0_f64);
    let mut white = 0.0_f64;
    let mut total = 0.0;
    for group in build.enabled_socket_groups() {
        // Weapon/item-granted skills on an inactive weapon set are unequipped;
        // ordinary socketed skill gems remain socketed regardless of active set.
        if group.source.is_some() && !group.active_in_weapon_set(build.weapon_set) {
            continue;
        }
        for gem_id in &group.gem_ids {
            let Some(def) = data.skill_gems.get(gem_id) else {
                continue;
            };
            if !def.is_support {
                continue;
            }
            total += 1.0;
            match def.gem_colour {
                Some(1) => r += 1.0,
                Some(2) => g += 1.0,
                Some(3) => b += 1.0,
                Some(4) => white += 1.0,
                _ => {}
            }
        }
    }
    session.set_multiplier("RedSupportGems", r);
    session.set_multiplier("GreenSupportGems", g);
    session.set_multiplier("BlueSupportGems", b);
    for (colour, count, other) in [
        ("Red", r, g.max(b)),
        ("Green", g, r.max(b)),
        ("Blue", b, r.max(g)),
    ] {
        session.set_condition(
            format!("Majority{colour}SocketedSupports"),
            count > total / 2.0,
        );
        session.set_condition(
            format!("Plurality{colour}SocketedSupports"),
            count > other.max(white),
        );
    }
    // Gemling "Gem Studded" (CalcSetup.lua:2594-2601): exactly one colour counts as
    // most numerous; the vendor's `>=` chain resolves ties in red, green, blue order.
    let most_numerous = if r >= g && r >= b {
        "MostNumerousRedSocketedSupports"
    } else if g >= b {
        "MostNumerousGreenSocketedSupports"
    } else {
        "MostNumerousBlueSocketedSupports"
    };
    session.set_condition(most_numerous, true);
}

/// The support gems connected to the calculated skill, by colour: what lines
/// such as "Skills have 6% increased Skill Speed per Connected Green Support
/// Gem" count (`overlay-common/special_mods.json`).
pub(super) fn inject_connected_support_counts(
    session: &mut CalculationSession,
    connected_supports: [u32; 3],
) {
    let names = [
        "ConnectedRedSupportGems",
        "ConnectedGreenSupportGems",
        "ConnectedBlueSupportGems",
    ];
    for (name, count) in names.into_iter().zip(connected_supports) {
        session.set_multiplier(name, f64::from(count));
    }
}

/// Whether `jewel` is a Grand Spectrum. The unique jewel has three bases,
/// each with a single line counting the Grand Spectrums socketed: Maximum
/// Life on the Ruby, Spirit on the Emerald, all Elemental Resistances on the
/// Sapphire. Items do not keep their name, so the line identifies it.
fn is_grand_spectrum(jewel: &pobr_data::item::Item) -> bool {
    jewel
        .implicit_texts
        .iter()
        .chain(&jewel.modifier_texts)
        .chain(&jewel.enchant_texts)
        .any(|line| line.ends_with("per socketed Grand Spectrum"))
}

/// Counts Idols, non-Idol augments, and Runes in the current equipment.
/// The game's `SoulCoreTypes.SocketedStat` gives Runes their own
/// `num_socketed_runes` count. Ancient Idols such as Carved Majesty can also
/// have the generic `rune` base tag.
/// Only named sockets with a confirmed Rune category count as Runes.
fn augments_in_equipment(build: &Build, data: &BuildData) -> (usize, usize, usize) {
    let (mut idols, mut others, mut runes) = (0, 0, 0);
    for name in build.items.values().flat_map(|item| &item.socketed) {
        let augment = data.augments.get(name);
        if augment.is_some_and(|augment| augment.slots.values().any(|slot| slot.kind == "Rune")) {
            runes += 1;
        }
        let Some(base) = data.base_items.get(name) else {
            continue;
        };
        if base.item_class != "SoulCore" {
            continue;
        }
        let is_idol = augment.map_or_else(
            || base.tags.iter().any(|tag| tag == "idol"),
            |augment| augment.slots.values().any(|slot| slot.kind == "Idol"),
        );
        if is_idol {
            idols += 1;
        } else {
            others += 1;
        }
    }
    (idols, others, runes)
}

/// Build-derived counts and equipment facts; actor-derived values belong to core.
///
/// Written before the Spirit reservation, whose efficiency can scale on these
/// facts ("… Reservation Efficiency of Skills per Idol in your Equipment"),
/// and before `prepare_player_stats`: the attributes that grant Life, Mana
/// and Accuracy can scale on them too, as "+7 to all Attributes per Socket
/// filled" does on the filled sockets of its item. Nothing here reads what
/// either writes.
pub(super) fn inject_build_multipliers(
    session: &mut CalculationSession,
    build: &Build,
    data: &BuildData,
) {
    // Undying Hate's small passives grant Tribute. Disciple of Darkness
    // increases it before other notables scale attributes and reservation.
    let tribute = session.attribute_total("Tribute", 0.0);
    session.set_stat("Tribute", tribute);
    session.set_multiplier("Tribute", tribute);
    // Per-slot defence scaling (`<Stat>On<Slot>`): makes mods like "+N to Armour per M
    // Item Energy Shield on Equipped Boots" (which scale by a specific item's defence
    // value) take effect (PoB2's PerStat `<Stat>On<Slot>`).
    for (var, value) in per_slot_defence_multipliers(build, data) {
        session.set_stat(var.clone(), value);
        session.set_multiplier(var, value);
    }
    // Per-slot filled socket count (`RunesSocketedIn<slot>`): makes mods like "+N to
    // <stat> per Socket filled" (which scale by this item's number of socketed runes/
    // soul cores) take effect (matching PoB2 ModParser.lua:1477-1478).
    for (var, value) in per_slot_socket_multipliers(build) {
        session.set_multiplier(var, value);
    }
    // "N% of the Accuracy Rating on the Weapon".
    for (var, value) in super::item::weapon::weapon_accuracy_multipliers(build) {
        session.set_stat(var.clone(), value);
        session.set_multiplier(var, value);
    }
    // "Rallies for N% of Weapon Damage": per-slot local weapon damage bounds.
    for (var, value) in super::item::weapon::weapon_damage_multipliers(build, data) {
        session.set_multiplier(var, value);
    }
    // "for each Corrupted Item Equipped": the gear in the equipment slots.
    // Flasks and charms are not counted, nor jewels, which are socketed.
    let corrupted = build.items.values().filter(|item| item.corrupted).count();
    session.set_multiplier(MULT_CORRUPTED_ITEM, corrupted as f64);
    session.set_multiplier(
        MULT_NON_CORRUPTED_ITEM,
        (build.items.len() - corrupted) as f64,
    );
    // "with a <Element> Resistance Modifier" tests modifier presence, not
    // the item's net resistance or whether its condition currently applies.
    // All-element and negative modifiers qualify; two cancelling modifiers
    // still belong to one item. Read the already-parsed current equipment,
    // excluding nested ally/enemy grants and separate jewel/utility sources.
    for (mult_name, resist_name) in [
        (MULT_EQUIPPED_ITEMS_WITH_FIRE_RESISTANCE, "FireResistance"),
        (MULT_EQUIPPED_ITEMS_WITH_COLD_RESISTANCE, "ColdResistance"),
        (
            MULT_EQUIPPED_ITEMS_WITH_LIGHTNING_RESISTANCE,
            "LightningResistance",
        ),
    ] {
        let count = [resist_name, "ElementalResist"]
            .into_iter()
            .flat_map(|name| session.mod_db().named(name))
            .filter(|modifier| modifier.value.as_number().is_some_and(|n| n != 0.0))
            .filter_map(|modifier| modifier.origin.as_ref())
            .filter(|origin| {
                matches!(
                    origin.source_id.kind,
                    SourceKind::Item
                        | SourceKind::ItemImplicit
                        | SourceKind::ItemAffix
                        | SourceKind::ItemEnchant
                        | SourceKind::ItemQuality
                )
            })
            .filter_map(|origin| origin.slot.as_deref())
            .filter(|slot| build.items.keys().any(|equipped| equipped.id() == *slot))
            .collect::<std::collections::BTreeSet<_>>()
            .len();
        session.set_multiplier(mult_name, count as f64);
    }
    // "… per socketed Grand Spectrum": the Grand Spectrums among the jewels
    // in the build's sockets, whatever their base.
    let grand_spectrums = build.jewel_items().filter(|jewel| is_grand_spectrum(jewel));
    session.set_multiplier(MULT_GRAND_SPECTRUM, grand_spectrums.count() as f64);
    // The equipment view holds the weapons of the set used for this calculation.
    let (idols, others, runes) = augments_in_equipment(build, data);
    session.set_multiplier("IdolsInEquipment", idols as f64);
    session.set_multiplier("NonIdolAugmentsInEquipment", others as f64);
    session.set_multiplier("RunesInEquipment", runes as f64);
    // An equipped charm occupies its slot even when its effect is unselected.
    let charms = build
        .utility_slots
        .iter()
        .chain(&build.inactive_utility_slots)
        .filter(|(slot, _)| charm_slot_in_pack(slot, data.constants.game().charm_limit_cap))
        .count();
    session.set_empty_charm_slots(charms);
    // GrenadeTypes (matching vendor CalcPerform.lua:1238-1242: counts the number of
    // distinct granted effects among enabled active skills with `SkillType.Grenade`,
    // deduplicated) — the Demolitionist ascendancy's "… for every different Grenade
    // fired …"'s Multiplier limitVar denominator.
    session.set_multiplier("GrenadeTypes", grenade_type_count(build, data));
    session.set_multiplier("AmmoTypes", ammo_type_count(build, data));
    // The Gemling ascendancy's Virtuous Barrier per-Attribute-Mote count
    // (virtuous_mote_counts). Consumed only by Virtuous Barrier's
    // `<res> INC ×<Attr>MoteSkillCount`; for a build without this ascendancy,
    // these three multipliers are referenced by nothing.
    let (str_mote, dex_mote, int_mote) = virtuous_mote_counts(build, data);
    session.set_multiplier("StrengthMoteSkillCount", str_mote);
    session.set_multiplier("DexterityMoteSkillCount", dex_mote);
    session.set_multiplier("IntelligenceMoteSkillCount", int_mote);
    // The Smith of Kitava ascendancy's body-armour-connected notable count (matching
    // vendor CalcSetup.lua:840-841: the number of allocated notables flagged
    // `applyToArmour=true` in tree.lua → `Multiplier:AllocatedConnectedNotable`).
    // Consumed by Masterwork's "+200 to Armour for each Connected Notable Passive Skill
    // Allocated".
    let connected_notables = build
        .tree
        .allocated_nodes
        .iter()
        .filter(|id| {
            data.passive_nodes
                .get(&id.0)
                .is_some_and(|n| n.apply_to_armour)
        })
        .count();
    if connected_notables > 0 {
        session.set_multiplier("AllocatedConnectedNotable", connected_notables as f64);
    }
    // Equipment attribute requirement snapshot (matching vendor CalcPerform.lua:1848-1857's
    // `output[attr.."RequirementsOn"..slot] = floor(itemReq × reqMult)`) — the fetch
    // source for "Gain Armour equal to N% of total Strength Requirements of Equipped
    // Boots, Gloves and Helmet" (a PercentStat, `StrRequirementsOn<slot>`).
    // The separate requirement snapshot also includes gems and supports.
    let ignore_glove_requirements = session
        .mod_db()
        .flag(session.config(), "IgnoreGloveAttributeRequirements");
    for (var, value) in
        super::requirements::requirement_snapshots(build, data, ignore_glove_requirements)
    {
        session.set_stat(var, value);
    }
    for (var, value) in per_slot_attribute_requirements(build, data, ignore_glove_requirements) {
        session.set_stat(var, value);
    }
}

/// Each equipped item's attribute requirements (`{Str,Dex,Int}RequirementsOn<slot>` → value).
/// The slot name root matches the PercentStat tag's stat name (`StrRequirementsOnboots`
/// etc., lowercase slot name = the engine's parsed output); no requirement/empty slot
/// produces nothing.
pub(super) fn per_slot_attribute_requirements(
    build: &Build,
    data: &BuildData,
    ignore_glove_requirements: bool,
) -> Vec<(String, f64)> {
    let mut out = Vec::new();
    for (slot, item) in build.equipped_items() {
        if ignore_glove_requirements && slot == EquipmentSlot::Gloves {
            continue;
        }
        let Some(def) = data.base_item(&item.base.to_string()) else {
            continue;
        };
        let slot_key = slot.id();
        for (attr, req) in [
            ("Str", def.req_str),
            ("Dex", def.req_dex),
            ("Int", def.req_int),
        ] {
            if req > 0 {
                out.push((format!("{attr}RequirementsOn{slot_key}"), f64::from(req)));
            }
        }
    }
    out
}

/// Attribute-Mote count (the Gemling ascendancy's Virtuous Barrier): base 3/3/3 + each
/// skill the character has from a gem, by the gem's required attributes
/// (single-attribute gets +2, multi-attribute gets +1 each). Returns `(Str, Dex, Int)`.
///
/// A support gem that grants a skill (tag `grants_active_skill`, Eonyr's
/// Thunder) gives the character that skill and counts too. Groups an item or
/// a passive grants are left out: the build already lists the same skill as a
/// group of its own, and counting both would count it twice.
pub(super) fn virtuous_mote_counts(build: &Build, data: &BuildData) -> (f64, f64, f64) {
    let (mut s, mut d, mut i) = (3.0, 3.0, 3.0);
    for group in build.enabled_socket_groups() {
        if group.source.is_some() {
            continue;
        }
        for gem_id in &group.gem_ids {
            let Some(def) = data.skill_gems.get(gem_id) else {
                continue;
            };
            if def.is_support && !def.gem_tags.iter().any(|tag| tag == "grants_active_skill") {
                continue;
            }
            let req = [def.str_pct > 0, def.dex_pct > 0, def.int_pct > 0];
            let n_attr = req.iter().filter(|&&r| r).count();
            if n_attr == 0 {
                continue;
            }
            let mote = if n_attr == 1 { 2.0 } else { 1.0 };
            if req[0] {
                s += mote;
            }
            if req[1] {
                d += mote;
            }
            if req[2] {
                i += mote;
            }
        }
    }
    (s, d, i)
}

/// Stages 5/5a/5b: enemy configuration (setup_enemy) + the config interpreter's enemy bucket + player-applied elemental exposure.
pub(super) fn inject_enemy(
    session: &mut SourceWriter,
    build: &Build,
    data: &BuildData,
    options: &DataOrchestratorOptions,
    enemy_tier: EnemyTier,
    resolved_config: &crate::config_resolve::ResolvedConfig,
    exposure_sources: Vec<pobr_rules::skill_env::SkillExposure>,
) {
    // Use the build's resolved level, also used for corpse Life; the
    // calculation session's actor does not carry the character's level.
    let enemy_level = resolved_enemy_level(build, data, options, enemy_tier);
    // Base-resistance inputs replace the tier's placeholders, including zero.
    // Setup must see these before deciding which defaults are still absent.
    // Other enemy effects retain their own Effective/condition tags.
    session.add_enemy_modifiers(resolved_config.enemy_mods.clone());
    session.setup_enemy(enemy_level, enemy_tier);
    session.add_enemy_modifiers(super::enemy_config::modifiers(build));
    // Config "Disable EHP gain on block/suppress" (vendor CalcDefence.lua:3261).
    if matches!(
        build.config.raw_inputs.values.get("DisableEHPGainOnBlock"),
        Some(pobr_rules::rules::config_interpreter::ConfigInputValue::Bool(true))
    ) {
        session.set_condition("DisableEHPGainOnBlock", true);
    }

    // The 1.0.0 patch notes raised unspecified Exposure from 20% to 30%.
    // Skill debuffs with their own magnitude enter separately.
    if options.mode_effective {
        let exposure = [
            resolved_config
                .config
                .conditions
                .get("EnemyFireExposure")
                .copied(),
            resolved_config
                .config
                .conditions
                .get("EnemyColdExposure")
                .copied(),
            resolved_config
                .config
                .conditions
                .get("EnemyLightningExposure")
                .copied(),
        ]
        .map(|c| c.unwrap_or(false));
        if exposure.iter().any(|&on| on) {
            let magnitude = if data.constants.poe_1_0_enemy_rules {
                30.0
            } else {
                20.0
            };
            let mut remaining = exposure;
            for source in exposure_sources {
                let scoped = std::array::from_fn(|i| exposure[i] && source.inflicts[i]);
                session.apply_enemy_exposure(
                    scoped,
                    source.prior_pulse.unwrap_or(magnitude),
                    Some(&source.source),
                );
                for (remaining, scoped) in remaining.iter_mut().zip(scoped) {
                    *remaining &= !scoped;
                }
            }
            session.apply_enemy_exposure(remaining, magnitude, None);
        }
    }
}

/// Stages 1b/1b-ii: main skill base mod / quality / unselected set / DoT flag /
/// corpse explosion / crossbow reload / support / trigger injection + skill damage
/// multiplier MORE. Weapon base crit is injected with the hand sources.
pub(super) fn inject_main_skill_mods(
    context: &mut CalculationContext,
    session: &mut SourceWriter,
    ctx: &StageCtx<'_>,
    passive_charge_double_chance: f64,
) {
    let (build, data, options) = (ctx.scope.build, ctx.scope.data, ctx.options);
    let main_skill = &ctx.main.main_skill;
    let dmg_mult = ctx.weapons.dmg_mult;
    // 1b. Main skill cost / cooldown / base damage + this group's support gems'
    // multipliers → attributed modifiers. Attack/cast speed all go through the generic
    // chain (charges / support more / skill quality / attackSpeedMultiplier), no more
    // per-skill hardcoding.
    if let Some((skill, group, skill_id)) = main_skill {
        // Use the resolved instance's set: repeated effect ids can select different
        // forms, and additional effects need not have their own gem_skills entry.
        let selected_levels = super::skill::resolve::selected_effect_levels(ctx.scope, group);
        if let Some((gem_level, bonus_levels)) = selected_levels {
            session.set_main_skill_level(gem_level, bonus_levels);
        }
        if ctx.main.used_by_squire {
            let note =
                pobr_rules::skill_env::squire_incompatible_weapon_note(build, data, skill_id)
                    .or_else(|| {
                        group
                            .gem_skills
                            .iter()
                            .find(|g| {
                                g.enabled
                                    && g.skill_id != *skill_id
                                    && data
                                        .additional_effects(&g.skill_id)
                                        .iter()
                                        .any(|id| id == *skill_id)
                            })
                            .and_then(|host| {
                                pobr_rules::skill_env::squire_incompatible_weapon_note(
                                    build,
                                    data,
                                    &host.skill_id,
                                )
                            })
                    });
            if let Some(note) = note {
                context.support_limits.push(note);
            }
            return;
        }
        if *skill_id == pobr_rules::skill_env::SQUIRE_SUMMON_ID {
            let gems = group.gem_inputs();
            let enabled_group = group.enabled_group(&gems);
            let chosen = group
                .gem_skills
                .iter()
                .find(|g| g.skill_id == *skill_id)
                .and_then(|g| g.minion_skill);
            if let Some(socketed_id) =
                pobr_rules::skill_env::squire_selected_socketed_skill(&enabled_group, data, chosen)
                && let Some(note) =
                    pobr_rules::skill_env::squire_incompatible_weapon_note(build, data, socketed_id)
            {
                context.support_limits.push(note);
            }
        }
        if let Some((gem_level, bonus_levels)) = selected_levels {
            // RePoE MonsterVarieties, Metadata/Monsters/OfferingSpike:
            // BoneOfferingSpike: 35%, PainOfferingSpike / PowerOfferingSpike
            // (Soul Offering): 18%. Their base is DefaultMonsterStats.AllyLife
            // at the level given by the Offering's effective gem level.
            let multiplier = match *skill_id {
                "BoneOfferingPlayer" => Some(0.35),
                "PainOfferingPlayer" | "SoulOfferingPlayer" => Some(0.18),
                _ => None,
            };
            if let Some(multiplier) = multiplier {
                let level = pobr_calc::calc::minion_level_from_gem_level(
                    gem_level.saturating_add(bonus_levels),
                );
                let ally_life = data.constants.monster_scaling.ally_life_at(level);
                let base = (f64::from(ally_life) * multiplier).floor();
                session.add_modifiers([Modifier::number("OfferingBaseLife", ModType::Base, base)
                    .with_origin(ModifierSource::new(SourceId::new(
                        SourceKind::SkillGem,
                        format!("skill.{skill_id}.OfferingBaseLife"),
                    )))]);
            }
        }
        if skill
            .base_damage
            .iter()
            .any(|stat| stat.stat == CHAOS_DAMAGE_PER_DECAY_CONSUMED && stat.value > 0.0)
        {
            // This input describes one explosion, including Decay accumulated
            // from any source. A config placeholder cannot supply that event.
            let consumed = match build
                .config
                .raw_inputs
                .values
                .get("heraldOfChayulaDecayConsumed")
            {
                Some(ConfigInputValue::Number(value)) if value.is_finite() && *value >= 0.0 => {
                    value.trunc()
                }
                _ => {
                    context.support_limits.push(format!(
                        "{skill_id}: Explosion damage requires an explicit amount of Decay consumed (heraldOfChayulaDecayConsumed)"
                    ));
                    0.0
                }
            };
            session.set_multiplier(HERALD_DECAY_CONSUMED, consumed);
        }
        session.add_modifiers(main_skill_modifiers(
            context,
            skill,
            group,
            data,
            skill_id,
            ctx.main.main_stat_set_index,
            super::skill::mods::SkillModifierOptions {
                use_alt_quality: super::skill::resolve::gemling_quality_flag(build, data),
                passive_charge_double_chance,
            },
        ));
        session.add_modifiers(super::skill::mods::skill_timing_modifiers(
            data,
            group,
            skill_id,
            &ctx.main.main_skill_types,
        ));
        session.add_modifiers(super::skill::mods::totem_base_modifiers(
            ctx.scope,
            group,
            skill_id,
            &ctx.main.main_skill_types,
        ));
        if data.constants.poe_1_0_enemy_rules
            && ctx.main.main_skill_types.iter().any(|t| t == "UsedByTotem")
            && !ctx
                .main
                .main_skill_types
                .iter()
                .any(|t| t == "SummonsTotem")
            && data
                .granted_effects
                .get(*skill_id)
                .is_some_and(|effect| effect.cost_types.is_empty())
        {
            context.support_limits.push(format!(
                "{skill_id}: no separate resource cost data for the skill the totem uses"
            ));
        }
        // 1b-i-g. Main skill's unselected statSet global-only merge (CalcActiveSkill.lua:124-140).
        session.add_modifiers(unselected_set_global_modifiers(
            context,
            group,
            data,
            skill_id,
            ctx.main.main_stat_set_index,
            super::skill::resolve::gemling_quality_flag(build, data),
        ));
        // 1b-i-d. The selected statSet's dotIs* flags → `DotIs<X>` FLAG (booleans hung
        //         directly on statSet baseMods; calc::skill_dot preserves the dotCfg
        //         bits based on these).
        session.add_modifiers(dot_flag_modifiers(
            data,
            skill_id,
            ctx.main.main_stat_set_index,
        ));
        // Without an explicit corpse-Life assumption, use the same monster
        // level as enemy mitigation, including the selected tier's floor.
        session.add_modifiers(corpse_explosion_modifiers(
            build,
            data,
            resolved_enemy_level(build, data, options, ctx.enemy_tier),
            group,
            skill,
            skill_id,
        ));
        // 1b-i-x. Crossbow reload data channel: CrossbowReloadTimeBase (the weapon's
        //         reload_time_ms) + CrossbowBoltCount (the ammo sibling skill's stat),
        //         consumed by perform's `fill_crossbow_reload`. Returns empty for a
        //         non-crossbow/grenade skill.
        session.add_modifiers(crossbow_reload_modifiers(ctx.scope, group, skill, skill_id));
        if ctx
            .main
            .main_skill_types
            .iter()
            .any(|kind| kind == "NonWeaponAttack")
        {
            session.add_modifiers(pobr_rules::skill_env::shield_elemental_damage_modifiers(
                skill_id, skill, build, data,
            ));
        }
        session.add_modifiers(
            support_modifiers(
                context,
                group,
                data,
                skill_id,
                ctx.main.main_stat_set_index,
                super::skill::resolve::gemling_quality_flag(build, data),
                Some(ctx.scope.weapons()),
            )
            .into_iter()
            .filter(|modifier| {
                !pobr_calc::calc::setup_env::is_exposure_effect(modifier.name.as_str())
            }),
        );

        // 1b-iii. Trigger chain:
        // ① Rule-driven recognition (PoBR-owned trigger_configs → a match
        //    against a gem in the group / the main skill id);
        // ② Built-in triggers (`skill_types` includes `Triggered`/`InbuiltTrigger`,
        //    matching PoB2's `isTriggered`).
        // Injects the trigger cooldown + trigger source's **sub-calculation**
        // statistics (post-calculation attack speed/hit/crit) as BASE, driving perform's
        // `fill_trigger` to write out a non-placeholder trigger_rate_cap /
        // skill_trigger_rate. Returns empty with no trigger relation, keeping the panel
        // at 0 (backward compatible).
        session.add_modifiers(trigger_modifiers(
            context,
            ctx.scope,
            options,
            &ctx.resolved_config.config,
            skill,
            group,
            skill_id,
        ));
    }

    // 1b-ii. Skill damage multiplier → `AddedDamage` MORE, so that **added flat damage**
    //        (weapon+item added) is scaled by baseMultiplier alongside the weapon hit
    //        (the weapon hit is already scaled at base_input × dmg_mult).
    if (dmg_mult - 1.0).abs() > f64::EPSILON {
        let origin = ModifierSource::new(SourceId::new(SourceKind::SkillGem, "skill.damageMult"))
            .with_raw_text(format!("skill damage multiplier {dmg_mult:.2}"));
        session.add_modifiers(vec![
            Modifier::number("AddedDamage", ModType::More, (dmg_mult - 1.0) * 100.0)
                .with_origin(origin),
        ]);
    }
}

/// The game's Ancestral Boost keyword: two additional Strike targets, or
/// 30% more Slam damage and 25% increased Slam area. Preparation resolves
/// the source, timing and snapshot once; each bonus reads the same effect.
/// Additional targets never multiply single-target damage.
fn ancestral_boost_modifiers() -> Vec<Modifier> {
    let origin = ModifierSource::new(SourceId::new(
        SourceKind::CharacterBase,
        "base.AncestralBoost",
    ))
    .with_raw_text("Ancestral Boost: 2 additional Strike targets; 30% more Slam damage and 25% increased Slam area");
    let mut mods = vec![
        Modifier::number("AdditionalStrikeTarget", ModType::Base, 1.0)
            .with_tag(pobr_calc::ModTag::multiplier(
                "AncestralBoostStrikeTargets",
                1.0,
                None,
            ))
            .with_tag(pobr_calc::ModTag::multiplier(
                "AncestralBoostEffect",
                1.0,
                None,
            ))
            .with_tag(pobr_calc::ModTag::SkillTypes(
                pobr_data::skill::SkillTypes::MELEE_SINGLE_TARGET,
            ))
            .with_tag(pobr_calc::ModTag::condition("AncestrallyBoosted", false))
            .with_origin(origin.clone()),
    ];
    for (name, kind, value) in [
        ("Damage", ModType::More, 30.0),
        ("AreaOfEffect", ModType::Inc, 25.0),
    ] {
        mods.push(
            Modifier::number(name, kind, value)
                .with_tag(pobr_calc::ModTag::multiplier(
                    "AncestralBoostEffect",
                    1.0,
                    None,
                ))
                .with_tag(pobr_calc::ModTag::SkillTypes(
                    pobr_data::skill::SkillTypes::SLAM,
                ))
                .with_tag(pobr_calc::ModTag::condition(
                    "AncestralBoostSnapshot",
                    false,
                ))
                .with_origin(origin.clone()),
        );
    }
    mods
}

/// Stage 1: character base (level + class-derived attributes → BASE) + elemental resistance penalty (campaign progress tier).
pub(super) fn inject_character_base(
    session: &mut SourceWriter,
    build: &Build,
    data: &BuildData,
    options: &DataOrchestratorOptions,
    resolved_config: &crate::config_resolve::ResolvedConfig,
) {
    // 1. Character base (level + class-derived attributes) → CharacterBase-attributed BASE modifiers.
    if options.inject_character_base
        && let Some(base) = character_base(build, data)
    {
        // The derivation coefficients are read from the injected character_constants domain (value-for-value equal to Default).
        session.add_modifiers(base.modifiers(&data.constants.character_constants));
        // character_inherent_mana_regeneration_rate_per_minute_% = 240:
        // a character regenerates 4% of maximum Mana per second.
        session.add_modifiers(vec![
            Modifier::number(
                "ManaRegenPercent",
                ModType::Base,
                data.constants
                    .character()
                    .mana_regeneration_rate_per_minute_pct
                    / 60.0,
            )
            .with_tag(pobr_calc::ModTag::condition("NoInherentManaRegen", true))
            .with_origin(
                ModifierSource::new(SourceId::new(
                    SourceKind::CharacterBase,
                    "base.ManaRegenPercent",
                ))
                .with_raw_text("character inherent Mana regeneration"),
            ),
        ]);
        session.add_modifiers(ancestral_boost_modifiers());
        // Elemental resistance penalty (fire/cold/lightning; chaos has no penalty): the
        // XML Config's explicit `resistancePenalty` tier takes priority; when omitted,
        // falls back to PoB2 CalcSetup.lua's `configInput.resistancePenalty or -60`
        // (i.e. Endgame). Tier → penalty modifier goes through [`CampaignProgress`]'s
        // existing table (attributed with `campaign.resistance_penalty`; Act1's penalty
        // is 0 and produces no modifier).
        let progress = resolved_config
            .config
            .campaign_progress
            .unwrap_or(CampaignProgress::Endgame);
        session.add_modifiers(progress.modifiers());
    }
}

/// Stage 2: equipment attribution path injection — per-item filter / Kalandra mirror /
/// local mod (weapon·defence·Spirit) stripping / slot bonus-effect scaling.
/// `off_weapon_active` = whether the off-hand weapon source is consumed;
/// `main_weapon_active` = whether the main skill uses Weapon1 as its damage source (a weapon attack).
pub(super) fn inject_items(
    session: &mut SourceWriter,
    scope: SelectionScope<'_>,
    off_weapon_active: bool,
    main_weapon_active: bool,
) -> Result<(), BuildError> {
    // "Increased bonuses gained from" scales the corresponding item's numeric
    // modifiers, including bonuses it grants to enemies or minions.
    let (build, data) = (scope.build, scope.data);
    let bonus_scales = scope.slot_bonus_scales();
    let granted_skill_texts = super::granted_skills::resolved_granted_skill_texts(build, data);
    for (slot, item) in build.equipped_items() {
        // Kalandra's Touch's "Reflects opposite Ring": mirrors every mod of the ring in
        // the opposite slot (matching vendor CalcSetup.lua:1221-1243), while the source
        // is still attributed to the slot Kalandra's Touch is in.
        let item = kalandra_reflected_ring(build, slot, item).unwrap_or(item);
        let mut filtered = filter_item_parseable(
            item,
            engine_ctx(data),
            session,
            LineHolder::Slot(slot.id()),
            &granted_skill_texts,
            "the skill the item grants (granted_skills)",
        );
        // Main-hand weapon: strips local physical damage boost/added (already counted
        // into weapon_contribution as an independent weapon-source multiplier zone ×
        // baseMultiplier); leaving it in the global set would double-count and
        // incorrectly fold it into the additive bucket (PoB treats it as an independent
        // multiplier zone). A real off-hand weapon is stripped the same way:
        // its local modifiers never become global when its hand cannot attack.
        if slot == EquipmentSlot::Weapon1
            || (slot == EquipmentSlot::Weapon2
                && data.weapon_base(&item.base.to_string()).is_some())
        {
            take_item_lines(
                session,
                slot,
                &mut filtered,
                LineFate::ReadBy("local to the weapon, in its own damage (weapon_contribution)"),
                |t| is_weapon_local_mod(t, &data.local_mods.weapon),
            );
        }
        // Bare "Adds N to M <type> Damage" is stripped for a weapon that isn't the
        // damage source (#10-3, the root cause of titan/smith over-counting): vendor
        // Item.lua:1923-1928 folds every bare add-type on a weapon into weaponData
        // (local, only applies alongside that weapon's attacks). When the main skill
        // doesn't use this weapon as its damage source (a non-weapon attack like Shield
        // Wall / a spell / an unconsumed off-hand), these mods must not enter the
        // global additive bucket (titan Nebuloch's "Adds 30 to 52 Chaos damage" scaled
        // by added effectiveness → TotalDPS 1.05x otherwise). When this weapon **is**
        // the damage source, bare elemental/chaos adds stay modifiers and
        // add_weapon_item scopes them to the hand attacking with this weapon
        // (the same result as vendor's weaponData for that hand, confirmed pinned
        // at deadeye/twister 1.00x).
        let weapon_source_inactive = (slot == EquipmentSlot::Weapon1 && !main_weapon_active)
            || (slot == EquipmentSlot::Weapon2 && !off_weapon_active);
        if weapon_source_inactive && data.weapon_base(&item.base.to_string()).is_some() {
            take_item_lines(
                session,
                slot,
                &mut filtered,
                LineFate::LeftOut(
                    "added damage local to a weapon the main skill does not hit with",
                ),
                |t| parse_bare_added_damage(&clean_item_text(t)).is_some(),
            );
        }
        // Armour item: strips local "increased / +flat Armour/Evasion/ES", already
        // folded into each item's local value by item_local_defences. Leaving them
        // in the global set would double-count and turn them into global bonuses.
        // Determining an armour item: has a base armour entry **or** the text gives a
        // rolled defence line (fallback coverage for a unique without a catalog entry).
        let rd = &item.rolled_defence;
        // A per-level defensive item (e.g. a purely-implicit unique glove) also counts
        // as an armour item — its `Has +N per level` is already folded into the
        // per-item base value (item_local_defences), and must be stripped from the
        // global path to avoid double/incorrect global injection.
        let has_per_level_def = item_per_level_defence(item).iter().any(|&v| v > 0.0);
        let is_armour_piece = data.armour_base(&item.base.to_string()).is_some()
            || rd.armour.is_some()
            || rd.evasion.is_some()
            || rd.energy_shield.is_some()
            || has_per_level_def;
        if is_armour_piece {
            // "N% increased Runic Ward" scales the item's own Runic Ward
            // (item_ward_modifiers); on a piece without any it scales nothing.
            take_item_lines(
                session,
                slot,
                &mut filtered,
                LineFate::ReadBy("local to the item, in its own defences (defence_base_modifiers)"),
                |t| {
                    let c = clean_item_text(t);
                    parse_local_defence_inc(&c).is_some()
                        || parse_local_defence_flat(&c).is_some()
                        || parse_has_per_level_defence(&c).is_some()
                        || pobr_rules::skill_env::parse_local_ward_inc(&c).is_some()
                },
            );
            // "+N to maximum Runic Ward" of the item's own modifiers is part
            // of its Runic Ward (`local_ward`, The Brass Dome); a socketed
            // alloy's is the character's (`base_maximum_ward`).
            for (section, texts) in item_sections_mut(&mut filtered) {
                if section == ItemModSection::Enchant {
                    continue;
                }
                let source = LineHolder::Slot(slot.id()).source(section);
                texts.retain(|text| {
                    let local =
                        pobr_rules::skill_env::parse_local_ward_flat(&clean_item_text(text))
                            .is_some();
                    if local {
                        session.note_line(
                            &source,
                            text,
                            LineFate::ReadBy("the item's own Runic Ward (item_ward_modifiers)"),
                        );
                    }
                    !local
                });
            }
        }
        // A shield's own Block chance lines are part of its block chance
        // (shield_block_modifiers); in the global set they would add to the
        // character's "increased Block chance" instead of being multiplied
        // by it.
        if slot == EquipmentSlot::Weapon2 && shield_base_block(item, data).is_some() {
            take_item_lines(
                session,
                slot,
                &mut filtered,
                LineFate::ReadBy("the shield's own Block chance (shield_block_modifiers)"),
                |t| pobr_rules::skill_env::parse_local_block_chance(&clean_item_text(t)).is_some(),
            );
        }
        // An item with a Spirit base (a weapon): strips local `increased Spirit` /
        // `+N to Spirit` — already folded into the rolled `Spirit:` line
        // (Item.lua:1724-1727's calcLocal conversion), or recomputed by
        // item_spirit_modifiers from the base; leaving it in the global set would
        // double-count (13-G11).
        let has_spirit_base = item.rolled_defence.spirit.is_some()
            || data
                .base_item(&item.base.to_string())
                .and_then(|b| b.spirit)
                .is_some();
        if has_spirit_base {
            take_item_lines(
                session,
                slot,
                &mut filtered,
                LineFate::ReadBy("the item's own Spirit (item_spirit_modifiers)"),
                |t| is_local_spirit_mod(&clean_item_text(t)),
            );
        }
        // Weapon items go through add_weapon_item: a flagless crit-damage mod is
        // converted to a per-hand condition (matching vendor Item.lua:1954-1961; 0.22.0
        // added CritMultiplier to the conversion list; only weapon bases convert — a
        // non-weapon item in Weapon2, like a shield/quiver/foci, doesn't).
        let is_weapon_item = matches!(slot, EquipmentSlot::Weapon1 | EquipmentSlot::Weapon2)
            && data.weapon_base(&item.base.to_string()).is_some();
        if is_weapon_item {
            // Local critical chance is already folded into the weapon base.
            // Strip it even when this weapon is not an active damage source,
            // so spells and attacks using another source cannot inherit it.
            take_item_lines(
                session,
                slot,
                &mut filtered,
                LineFate::ReadBy("local to the weapon, its own Critical Hit chance"),
                |t| parse_weapon_local_crit(t).is_some(),
            );
        }

        // Parse once after local stripping and reflection, then preserve the
        // weapon's hand conditions while scaling numeric bonuses in place.
        // Keep the original source text for the received-line ledger.
        let mut ingest = pobr_rules::ingest_item_with_ctx(slot, &filtered, engine_ctx(data))
            .map_err(|e| BuildError::Parse(e.to_string()))?;
        if is_weapon_item {
            pobr_rules::apply_weapon_hand_conditions(&mut ingest.modifiers, slot);
        }
        if let Some(&(_, scale)) = bonus_scales
            .iter()
            .find(|(s, scale)| *s == slot && *scale != 0.0)
        {
            scale_item_bonuses(
                &mut ingest.modifiers,
                (1.0 + scale).max(0.0),
                &data.high_precision,
            );
        }
        if is_weapon_item
            && !weapon_source_inactive
            && let Some(base) = data.base_item(&item.base.to_string())
            && let Some(damage) = data.intrinsic_weapon_damage.get(&base.id)
        {
            // These are part of the weapon, not scalable equipment bonuses.
            let origin = ModifierSource::new(SourceId::new(
                SourceKind::Item,
                format!("item.{}.base", slot.id()),
            ))
            .with_slot(slot.id())
            .with_raw_text(&base.name);
            let start = ingest.modifiers.len();
            for &(kind, min, max) in &damage.other {
                for (bound, value) in [("Min", min), ("Max", max)] {
                    ingest.modifiers.push(
                        Modifier::number(
                            format!("{}Damage{bound}", kind.as_str()),
                            ModType::Base,
                            value,
                        )
                        .with_origin(origin.clone()),
                    );
                }
            }
            pobr_rules::apply_weapon_hand_conditions(&mut ingest.modifiers[start..], slot);
        }
        session.add_item_ingest(slot, &filtered, ingest);
    }
    Ok(())
}

/// Takes off `item`, in `slot`, every line `take` matches before its
/// modifiers are stored, noting each with `fate`.
fn take_item_lines(
    session: &mut SourceWriter,
    slot: EquipmentSlot,
    item: &mut Item,
    fate: LineFate,
    take: impl Fn(&str) -> bool,
) {
    let holder = LineHolder::Slot(slot.id());
    for (section, texts) in item_sections_mut(item) {
        let source = holder.source(section);
        texts.retain(|text| {
            let taken = take(text);
            if taken {
                session.note_line(&source, text, fate);
            }
            !taken
        });
    }
}

/// Stage 2a: the Transcendent limbs. Every stat a limb carries is global
/// (`attack_speed_+%`, `evasion_rating_+%`, `block_chance_+%`, …, never a
/// `local_` one), so its lines are taken as they read, attributed to the
/// limb's slot. Lines no rule parses are listed as unsupported.
pub(super) fn inject_limbs(
    session: &mut SourceWriter,
    build: &Build,
    data: &BuildData,
) -> Result<(), BuildError> {
    for (slot, limb) in &build.limbs {
        let filtered = filter_item_parseable(
            limb,
            engine_ctx(data),
            session,
            LineHolder::Slot(slot.id()),
            &[],
            "",
        );
        session
            .add_limb(*slot, &filtered)
            .map_err(|e| BuildError::Parse(e.to_string()))?;
    }
    Ok(())
}

/// Stage 2a': Runic Meridians body-tattoo Runes (`<RuneSlot>`).
pub(super) fn inject_tattoo_runes(
    session: &mut SourceWriter,
    build: &Build,
    data: &BuildData,
    extra_texts: &[String],
) -> Result<(), BuildError> {
    let resolved = super::item::bonded::tattoo_rune_lines_for_build(build, data, extra_texts);
    if resolved.is_empty() {
        return Ok(());
    }
    let parse_ctx = engine_ctx(data);
    let mut mods = Vec::new();
    for (slot_name, rune_name, lines) in resolved {
        let slug: String = slot_name
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() {
                    c.to_ascii_lowercase()
                } else {
                    '_'
                }
            })
            .collect();
        let source = SourceId::new(SourceKind::ItemEnchant, format!("tattoo.{slug}"));
        for line in lines {
            let outcome = parse_ctx
                .parse(&line)
                .map_err(|e| BuildError::Parse(e.to_string()))?;
            let Ok(parsed_mods) = outcome.into_applicable(&line) else {
                session
                    .record_unsupported_modifier_text(format!("{slot_name} ({rune_name}): {line}"));
                session.note_line(&source, &line, LineFate::Unparsed);
                continue;
            };
            session.note_line(&source, &line, LineFate::Parsed);
            let provenance = format!("{slot_name} ({rune_name}): {line}");
            for mut m in parsed_mods {
                let origin = ModifierSource::new(source.clone()).with_raw_text(line.clone());
                m = m.with_origin(origin);
                m.source = Some(provenance.clone());
                mods.push(m);
            }
        }
    }
    if !mods.is_empty() {
        session.add_modifiers(mods);
    }
    Ok(())
}

/// Enemy conditions and debuffs inflicted by skills anywhere in the build.
pub(super) fn inject_skill_debuffs(
    context: &mut CalculationContext,
    session: &mut SourceWriter,
    scope: super::SelectionScope<'_>,
    main: Option<(&SocketGroup, &str)>,
) -> Vec<pobr_rules::skill_env::SkillExposure> {
    let (build, data) = (scope.build, scope.data);
    let main = main.and_then(|(group, skill)| {
        build
            .enabled_socket_groups()
            .position(|candidate| std::ptr::eq(candidate, group))
            .map(|index| (index, skill))
    });
    let mut exposure_sources = Vec::new();
    for mut exposure in
        pobr_rules::skill_env::skill_exposures(&mut context.stat_map_ctx(), &scope, data, main)
    {
        session.add_modifiers(std::mem::take(&mut exposure.modifiers));
        for (inflicts, (_, condition)) in exposure
            .inflicts
            .iter()
            .zip(pobr_calc::calc::setup_env::EXPOSURE_ELEMENTS)
        {
            if *inflicts {
                session.set_condition(condition.as_str(), true);
            }
        }
        if exposure.inflicts.contains(&true) {
            exposure_sources.push(exposure);
        }
    }
    // 4c''. Infliction by any enabled skill makes the configured enemy
    //      stacks available to every skill being calculated.
    use pobr_calc::calc::withered::{CAN_WITHER, MINION_SKILLS_CAN_WITHER};
    use pobr_rules::skill_env::skill_inflicting_withered;
    let (wither_skill, wither_flag) = if !data.constants.poe_1_0_enemy_rules {
        (skill_inflicting_withered(build, data, true), CAN_WITHER)
    } else if let Some(skill) = skill_inflicting_withered(build, data, false) {
        (Some(skill), CAN_WITHER)
    } else {
        (
            skill_inflicting_withered(build, data, true),
            MINION_SKILLS_CAN_WITHER,
        )
    };
    for (skill_id, flag, source) in [
        (wither_skill, wither_flag, "inflicts_withered"),
        (
            pobr_rules::skill_env::skill_inflicting_incision(build, data),
            "Condition:CanInflictIncision",
            "inflicts_incision",
        ),
    ] {
        let Some(skill_id) = skill_id else {
            continue;
        };
        let origin = ModifierSource::new(SourceId::new(
            SourceKind::SkillGem,
            format!("skill.{skill_id}.{source}"),
        ));
        session.add_modifiers(vec![Modifier::flag(flag).with_origin(origin)]);
    }
    //      Likewise a skill whose hits Crush leaves the enemy Crushed.
    if let Some(skill_id) = pobr_rules::skill_env::skill_crushing_on_hit(build, data) {
        let origin = ModifierSource::new(SourceId::new(
            SourceKind::SkillGem,
            format!("skill.{skill_id}.crushes_on_hit"),
        ));
        session.add_modifiers(vec![
            Modifier::new(
                "EnemyModifier",
                ModType::List,
                pobr_calc::ModValue::NestedMods(vec![Modifier::flag("Condition:Crushed")]),
            )
            .with_origin(origin),
        ]);
    }
    // 4c'''. The Blind on the enemy is the strongest one the character's
    //       skills inflict: the effect a skill and its supports give its
    //       Blinds (Blind II's "20% increased Blind Effect") is the enemy's,
    //       as the character's own "increased Blind Effect" is.
    if let Some((skill_id, increase)) = pobr_rules::skill_env::strongest_skill_blind(build, data) {
        let origin = ModifierSource::new(SourceId::new(
            SourceKind::SkillGem,
            format!("skill.{skill_id}.blind_effect"),
        ));
        let effect = Modifier::number("BlindEffect", ModType::Inc, increase)
            .with_tag(pobr_calc::ModTag::condition("Effective", false));
        session.add_modifiers(vec![
            Modifier::new(
                "EnemyModifier",
                ModType::List,
                pobr_calc::ModValue::NestedMods(vec![effect]),
            )
            .with_origin(origin),
        ]);
    }
    exposure_sources
}

/// An item-granted curse on the wearer has no socketed gem, supports or
/// enemy slot. Supply its unscaled stat before buffs modify the character.
pub(super) fn inject_self_despair(session: &mut CalculationSession, data: &BuildData) {
    if !session.has_flag("SelfDespair") {
        return;
    }
    let stats = data.effect_stats("DespairPlayer", 1, 0, None);
    if let Some(stat) = stats
        .base
        .iter()
        .find(|stat| stat.stat == "base_skill_buff_chaos_damage_resistance_%_to_apply")
    {
        session.set_stat("SelfDespairChaosResistance", stat.value);
    } else {
        session.record_unsupported_modifier_text(
            "Self Despair: missing level-one Chaos Resistance".to_owned(),
        );
    }
}

/// A single-use payload follows the throw's tick rounding without gaining its extra uses.
pub(super) fn inject_trap_cooldown_rounding(session: &mut CalculationSession, ctx: &StageCtx<'_>) {
    use pobr_rules::skill_env::{StatSetLookup, skill_type_bits, trap_throw_host_effect};

    let Some((skill, group, id)) = &ctx.main.main_skill else {
        return;
    };
    let data = ctx.scope.data;
    if skill.stored_uses != Some(1) || skill.cooldown_s.is_none() {
        return;
    }
    let Some(host) = trap_throw_host_effect(
        group.gem_skills.iter().map(|gem| gem.skill_id.as_str()),
        data,
        id,
    ) else {
        return;
    };
    let Some((level, bonus)) = super::skill::resolve::selected_effect_levels(ctx.scope, group)
    else {
        return;
    };
    if data
        .effect_level_row(id, level.saturating_add(bonus))
        .and_then(|row| row.cooldown_ms)
        .is_some_and(|ms| ms > 0)
    {
        return;
    }
    let types = skill_type_bits(
        &data.granted_effects[host].skill_types,
        &data.skill_type_table,
    );
    let throw = session.config().clone().with_skill_types(types);
    if session
        .mod_db()
        .sum_by_name(ModType::Base, &throw, &["AdditionalCooldownUses"])
        >= 1.0
    {
        session.add_modifiers([Modifier::flag("CooldownOwnerHasMultipleUses")]);
    }
}

/// Reads the complete source database before actor snapshots and condition
/// bridging, under the build's multipliers ([`inject_build_multipliers`]).
pub(super) fn inject_spirit_reservation(
    session: &mut CalculationSession,
    scope: SelectionScope<'_>,
) {
    // 4d. Spirit reservation aggregation for persistent-reservation effects →
    //     `SkillSpiritReservationBase` BASE, summed by perform's fill into
    //     OutputTable::spirit_reserved (overload is only reported, not blocked). db is
    //     passed as a read-only view to fetch tree/item ReservationEfficiency mods (the
    //     tree/items are already ingested by this point); computed first then injected
    //     to avoid a mutable/immutable borrow conflict within the same statement.
    let spirit_mods = spirit_reservation_modifiers(scope, session.mod_db(), session.config());
    session.add_modifiers(spirit_mods);
}

/// 2b. Jewels (passive tree/abyss sockets): mods injected **globally** (most jewels
///     are global mods; radius jewels are currently approximated as global too). Follows
///     add_item's skip-and-collect error tolerance.
pub(super) fn stage_inject_jewels(
    session: &mut SourceWriter,
    ctx: &StageCtx<'_>,
) -> Result<(), BuildError> {
    let jewel_effect =
        pobr_rules::skill_env::CorruptedJewelEffect::from_jewels(ctx.scope.build.jewel_items());
    // Radius directives are consumed by geometry, not the global mod parser.
    // Exempt only validated directives with available socket geometry; unknown
    // nested grants must remain visible to the trade optimizer's safety gate.
    let nodes = &ctx.scope.data.passive_nodes;
    let tree_state = ctx.scope.jewel_state();
    let mut radius_texts = tree_state.handled_modifiers.clone();
    // A transformed node's own lines are reported with every other allocated
    // node's, in `stage_inject_passives`.
    for warning in &tree_state.warnings {
        session.record_unsupported_modifier_text(warning.clone());
    }
    for (socket, node) in &tree_state.invalid_timeless_choices {
        session.record_unsupported_modifier_text(format!(
            "Tree:{node}: invalid timeless jewel choice at socket {socket}"
        ));
    }
    for node in &ctx.scope.build.tree.allocated_nodes {
        if tree_state.replaces(node.0)
            && let Some(original) = nodes.get(&node.0)
            && original.kind == pobr_data::catalog::PassiveNodeKind::Notable
        {
            let source = pobr_rules::ingest::passive::node_source(node.0, false);
            for text in &original.stats {
                session.note_line(
                    &source,
                    text,
                    LineFate::LeftOut(if tree_state.unresolved.contains(&node.0) {
                        "replaced by a timeless jewel with unknown seed results"
                    } else {
                        "replaced by the selected timeless jewel notable"
                    }),
                );
            }
        }
    }
    for radius in &ctx.scope.build.radius_jewels {
        if !nodes
            .get(&radius.socket_node)
            .is_some_and(|n| n.x.is_some() && n.y.is_some())
        {
            continue;
        }
        radius_texts.extend(
            radius
                .grant_lines
                .iter()
                .filter(|line| {
                    parse_grant_line(line)
                        .is_some_and(|(_, grant)| gate_parses(engine_ctx(ctx.scope.data), &grant))
                })
                .cloned(),
        );
        radius_texts.extend(
            radius
                .tree_texts
                .iter()
                .filter(|line| {
                    ["Small", "Notable"]
                        .into_iter()
                        .any(|kind| crate::xml_build::radius_passive_effect(line, kind).is_some())
                })
                .cloned(),
        );
        if let Some(label) = &radius.radius_label {
            radius_texts.push(format!("Upgrades Radius to {label}"));
        }
    }
    let parse_ctx = engine_ctx(ctx.scope.data);
    let affinity_resolution = ctx.scope.affinity_resolution();
    for (index, (socket, jewel)) in ctx.scope.build.jewels.iter().enumerate() {
        // A jewel's lines are attributed to it, `jewel.<n>` by its place among
        // the build's jewels.
        let source = SourceId::new(SourceKind::Jewel, format!("jewel.{}", index + 1));
        let mut affinity_raw_lines: Vec<String> = Vec::new();
        let has_affinity_line = jewel
            .implicit_texts
            .iter()
            .chain(&jewel.modifier_texts)
            .chain(&jewel.enchant_texts)
            .any(|line| super::affinity::parse_affinity_line(line, ctx.scope.data).is_some());
        let jewel_for_filter = if has_affinity_line {
            let mut stripped = jewel.clone();
            for (_, texts) in item_sections_mut(&mut stripped) {
                texts.retain(|line| {
                    if super::affinity::parse_affinity_line(line, ctx.scope.data).is_some() {
                        affinity_raw_lines.push(line.clone());
                        false
                    } else {
                        true
                    }
                });
            }
            std::borrow::Cow::Owned(stripped)
        } else {
            std::borrow::Cow::Borrowed(jewel)
        };
        let filtered = filter_item_parseable(
            &jewel_for_filter,
            parse_ctx,
            session,
            LineHolder::Jewel(&source),
            &radius_texts,
            "the jewel's radius on the passive tree (jewel_tree)",
        );
        let texts = filtered
            .implicit_texts
            .iter()
            .chain(&filtered.modifier_texts)
            .chain(&filtered.enchant_texts);
        // The Adorned: every mod on a corrupted jewel of the rarity it names (magic
        // or rare) in one of the tree's own sockets is scaled by `1 + N/100`, the
        // value truncated after rounding to two places. Granted sockets (Sinister
        // sockets) and equipment sockets are not "Jewel Socket Passive Skills";
        // a passive skill that holds a socket scales its jewel by its own effect.
        let scale = super::collect::jewel_socket_increase(*socket, ctx.scope.data, || {
            jewel_effect.increase_for(jewel)
        })
        .map(|inc| 1.0 + inc / 100.0);
        let mut mods: Vec<pobr_calc::Modifier> = Vec::new();
        for text in texts {
            let outcome = parse_ctx
                .parse(text)
                .map_err(|e| BuildError::Parse(e.to_string()))?;
            let Ok(parsed_mods) = outcome.into_applicable(text) else {
                session.record_unsupported_modifier_text(text.clone());
                session.note_line(&source, text, LineFate::Unparsed);
                continue;
            };
            session.note_line(&source, text, LineFate::Parsed);
            for mut m in parsed_mods {
                let origin = ModifierSource::new(source.clone()).with_raw_text(text.clone());
                m = m.with_origin(origin);
                // Scale scalar and nested jewel bonuses (including minion LIST
                // payloads) with the data pack's precision rules while keeping
                // unscalable modifiers, source, and tags intact.
                if let Some(scale) = scale {
                    scale_item_bonuses(
                        std::slice::from_mut(&mut m),
                        scale,
                        &ctx.scope.data.high_precision,
                    );
                }
                mods.push(m);
            }
        }
        if !affinity_raw_lines.is_empty() {
            if !ctx.options.affinities {
                for raw_line in &affinity_raw_lines {
                    session.note_line(
                        &source,
                        raw_line,
                        LineFate::LeftOut("affinities disabled for reference basis"),
                    );
                }
            } else if affinity_resolution.duplicate_jewels.contains(&index) {
                for raw_line in &affinity_raw_lines {
                    session.record_unsupported_modifier_text(format!(
                        "Pale Sovereign's Demand (Limited to: 1): duplicate Affinity jewel in jewel.{} ignored ({raw_line})",
                        index + 1,
                    ));
                    session.note_line(
                        &source,
                        raw_line,
                        LineFate::LeftOut(
                            "Limited to: 1 (only the first Pale Sovereign's Demand applies)",
                        ),
                    );
                }
            } else {
                for grant in affinity_resolution
                    .grants
                    .iter()
                    .filter(|grant| grant.jewel_index == index)
                {
                    if grant.ambiguous {
                        session.record_unsupported_modifier_text(format!(
                            "{}: ambiguous {} modifier tag on {}; unlocked {} of up to {} bonuses",
                            grant.affinity_id,
                            grant.tag,
                            grant.ambiguous_slots.join(", "),
                            grant.active_bonuses.len(),
                            grant.possible_count.min(grant.total_bonuses),
                        ));
                    }
                    if grant.active_bonuses.is_empty() {
                        session.note_line(
                            &source,
                            &grant.raw_line,
                            LineFate::LeftOut(
                                "no equipped item has a matching modifier tag for this affinity",
                            ),
                        );
                        continue;
                    }
                    session.note_line(
                        &source,
                        &grant.raw_line,
                        LineFate::ReadBy(
                            "affinity jewel bonus resolver (calc_orchestrator::affinity)",
                        ),
                    );
                    for bonus in &grant.active_bonuses {
                        let ordinal = bonus.ordinal;
                        if let Some(bonus_text) = bonus.text.as_deref() {
                            if parse_gem_property_bonus(bonus_text).is_some() {
                                session.note_line(
                                    &source,
                                    bonus_text,
                                    LineFate::ReadBy(GEM_PROPERTY_READER),
                                );
                                continue;
                            }
                            let outcome = parse_ctx
                                .parse(bonus_text)
                                .map_err(|e| BuildError::Parse(e.to_string()))?;
                            let Ok(parsed_mods) = outcome.into_applicable(bonus_text) else {
                                session.record_unsupported_modifier_text(format!(
                                    "{}: {}",
                                    grant.affinity_id, bonus_text
                                ));
                                session.note_line(&source, bonus_text, LineFate::Unparsed);
                                continue;
                            };
                            session.note_line(&source, bonus_text, LineFate::Parsed);
                            let provenance = format!(
                                "{} ({} {} -> #{}/{}): {}",
                                grant.affinity_id,
                                grant.tag,
                                grant.certain_count,
                                ordinal,
                                grant.total_bonuses,
                                bonus_text
                            );
                            for mut m in parsed_mods {
                                let origin = ModifierSource::new(source.clone())
                                    .with_raw_text(bonus_text.to_string());
                                m = m.with_origin(origin);
                                m.source = Some(provenance.clone());
                                mods.push(m);
                            }
                        } else {
                            // Some game stats referenced by `Affinities` (such as
                            // `hits_ignore_enemy_fire_resistance` on Greater Molten
                            // Affinity in 1.0.0.4.3) are absent from item/passive
                            // CSD files; fall back to `skill_stats` first, then
                            // `options.stat_map_catalog` / `data.stat_map_catalog`.
                            let fallback_label = format!("{} = {}", bonus.stat_id, bonus.value);
                            let mapped = pobr_rules::rules::skill_stats::skill_modifiers(
                                &bonus.stat_id,
                                f64::from(bonus.value),
                            )
                            .filter(|mods| !mods.is_empty())
                            .or_else(|| {
                                let catalog = ctx
                                    .options
                                    .stat_map_catalog
                                    .as_deref()
                                    .or(ctx.scope.data.stat_map_catalog.as_deref());
                                catalog.and_then(|cat| {
                                    match pobr_rules::rules::stat_map_engine::map_stat(
                                        cat,
                                        "",
                                        None,
                                        &bonus.stat_id,
                                        f64::from(bonus.value),
                                    ) {
                                        pobr_rules::rules::stat_map_engine::MappedOutcome::Mapped(
                                            items,
                                        ) => {
                                            let mods: Vec<Modifier> = items
                                                .into_iter()
                                                .filter_map(|item| match item {
                                                    pobr_rules::rules::stat_map_engine::MappedItem::Modifier(m) => Some(*m),
                                                    _ => None,
                                                })
                                                .collect();
                                            (!mods.is_empty()).then_some(mods)
                                        }
                                        _ => None,
                                    }
                                })
                            });
                            let Some(mapped_mods) = mapped else {
                                session.record_unsupported_modifier_text(format!(
                                    "{}: {}",
                                    grant.affinity_id, fallback_label
                                ));
                                session.note_line(&source, &fallback_label, LineFate::Unparsed);
                                continue;
                            };
                            session.note_line(&source, &fallback_label, LineFate::Parsed);
                            let provenance = format!(
                                "{} ({} {} -> #{}/{}): {}",
                                grant.affinity_id,
                                grant.tag,
                                grant.certain_count,
                                ordinal,
                                grant.total_bonuses,
                                fallback_label
                            );
                            for mut m in mapped_mods {
                                let origin = ModifierSource::new(source.clone())
                                    .with_raw_text(fallback_label.clone());
                                m = m.with_origin(origin);
                                m.source = Some(provenance.clone());
                                mods.push(m);
                            }
                        }
                    }
                }
            }
        }
        session.add_modifiers(mods);
    }
    Ok(())
}

/// Radius grants are parsed and scaled per affected allocated node. Invalid
/// grant text remains diagnosed by the dedicated item gate above.
pub(super) fn stage_inject_radius_jewels(
    session: &mut SourceWriter,
    ctx: &StageCtx<'_>,
) -> Result<(), BuildError> {
    session.add_modifiers(ctx.scope.radius_jewel_grants().to_vec());
    Ok(())
}

/// 2c/2d/2e. config-derived mod injection: quest reward global text, the config
/// interpreter's player mods, the customMods line channel — all three share the
/// [`ResolvedConfig`](crate::config_resolve::ResolvedConfig) output, injected adjacent
/// to each other per the existing assembly order.
pub(super) fn stage_inject_config_mods(
    session: &mut SourceWriter,
    ctx: &StageCtx<'_>,
) -> Result<(), BuildError> {
    let (data, resolved_config) = (ctx.scope.data, &ctx.resolved_config);
    // 2c. Quest rewards / global config mods (PoB2's `questRewards`): injected as
    //     **global** modifier text (permanent global boosts to attributes / resistances
    //     / defence inc etc.). Follows add_modifier_texts's error tolerance. Quest
    //     still goes through the legacy text channel (not switched to declarative
    //     mods until vendor/parser naming is unified; `config_resolve` already
    //     excludes quest-attributed entries from the injection list to avoid
    //     double-counting).
    add_config_lines(
        session,
        data,
        &resolved_config.config.global_modifier_texts,
        &SourceId::new(SourceKind::CampaignReward, "quest"),
    )?;

    // 2d. Output of the config interpreter: player modifiers attributed to
    //     `SourceKind::Config`. Combat-gated entries (`Condition:Combat` tag) are
    //     naturally inert under mode_combat=false (D5); the list is empty when the
    //     catalog is missing (tolerant fallback — conditions still go through
    //     `resolved_config.config` via the legacy channel).
    if !resolved_config.player_mods.is_empty() {
        session.add_modifiers(resolved_config.player_mods.clone());
    }

    // 2e. The build's custom modifiers, one modifier a line, colour codes
    //     already stripped by the interpreter.
    add_config_lines(
        session,
        data,
        &resolved_config.custom_mod_lines,
        &SourceId::new(SourceKind::Config, "config.custom"),
    )
}

/// Stores the lines of one of the configuration's text channels. A gem level
/// or quality bonus among them was read where gem levels are settled
/// ([`gem_property_bonuses`](super::skill::resolve::gem_property_bonuses)) and
/// leaves nothing to store. A line no rule parses whole is not applied in
/// part: it is recorded as a dropped input, marked `Config:` for where it is.
/// The lines are attributed to `source`: the quest rewards, or the custom lines.
fn add_config_lines(
    session: &mut SourceWriter,
    data: &BuildData,
    lines: &[String],
    source: &SourceId,
) -> Result<(), BuildError> {
    let parse_ctx = engine_ctx(data);
    let mut mods = Vec::new();
    for line in lines {
        if parse_gem_property_bonus(line).is_some() {
            session.note_line(source, line, LineFate::ReadBy(GEM_PROPERTY_READER));
            continue;
        }
        if !gate_parses(parse_ctx, line) {
            session.record_unsupported_modifier_text(format!("Config: {line}"));
            session.note_line(source, line, LineFate::Unparsed);
            continue;
        }
        session.note_line(source, line, LineFate::Parsed);
        let outcome = parse_ctx
            .parse(line)
            .map_err(|e| BuildError::Parse(e.to_string()))?;
        let origin = ModifierSource::new(source.clone()).with_raw_text(line.clone());
        mods.extend(
            outcome
                .mods
                .into_iter()
                .map(|m| m.with_origin(origin.clone())),
        );
    }
    session.add_modifiers(mods);
    Ok(())
}

/// 3/3a'/3b/3b'/3c. Passive tree injection: node mods (node-level attribution) →
/// anointed notables → small-passive effect scaling delta → radius-jewel Notable
/// effect scaling delta → mod-granted keystone mapping. Positioned per the
/// existing assembly order: after equipment and config injection, before skill gems.
pub(super) fn stage_inject_passives(
    session: &mut SourceWriter,
    ctx: &StageCtx<'_>,
) -> Result<f64, BuildError> {
    let (build, data) = (ctx.scope.build, ctx.scope.data);
    // 3. Passive tree: NodeId → node mod text (node-level attribution).
    let mut unsupported = Vec::new();
    let mut native_diagnostics = Vec::new();
    let mut passive_nodes =
        resolve_passive_nodes(ctx.scope, &mut unsupported, &mut native_diagnostics);
    for issue in native_diagnostics {
        session.record_native_passive_diagnostic(issue);
    }
    // 3a'. Anointed notables (vendor `Allocates <name>` enchant → `GrantedPassive`
    //      LIST, ModParser.lua:5809 → CalcSetup.lua:1322-1331 merges notableMap
    //      into allocNodes): matched by name against Notable nodes and appended as
    //      an AllocatedNode (same node-level attribution).
    append_granted_passives(build, data, &mut passive_nodes, &mut unsupported);
    super::ascendancy_choices::append_choice_nodes(
        session,
        build,
        data,
        &mut passive_nodes,
        &mut unsupported,
    );
    // By node, not by the order the build lists its nodes in: the same tree
    // gives the same diagnostics.
    unsupported.sort_by_key(|(node, _)| *node);
    let tree_nodes = &data.passive_nodes;
    let spiral_volley = matches!(ctx.main.main_skill, Some((_, _, "SpiralVolleyPlayer")));
    let mut charge_double_chance = 0.0;
    for (node, line) in unsupported {
        let ascendancy = tree_nodes
            .get(&node)
            .is_some_and(|def| def.ascendancy_id.is_some());
        let source = pobr_rules::ingest::passive::node_source(node, ascendancy);
        // Thrilling Chase uses chance_%_to_double_effect_of_removing_frenzy_charges.
        // Add it to the gem and support chances before mapping Spiral Volley's stats.
        if let Some(chance) = pobr_data::text::strip_display_markup(&line)
            .strip_prefix("Benefits from consuming Frenzy Charges for your Skills have ")
            .and_then(|text| text.strip_suffix("% chance to be doubled"))
            .and_then(|text| text.parse::<u32>().ok())
        {
            if spiral_volley {
                charge_double_chance += f64::from(chance);
                session.note_line(
                    &source,
                    &line,
                    LineFate::ReadBy("Spiral Volley charge benefits"),
                );
            } else {
                session.note_line(
                    &source,
                    &line,
                    LineFate::LeftOut(
                        "applies only to skills that consume Frenzy Charges (Spiral Volley)",
                    ),
                );
            }
        } else if parse_gem_property_bonus(&line).is_some() {
            session.note_line(&source, &line, LineFate::ReadBy(GEM_PROPERTY_READER));
        } else if super::collect::is_socket_line(&line) {
            let reader = super::collect::SOCKETED_JEWEL_READER;
            session.note_line(&source, &line, LineFate::ReadBy(reader));
        } else if let Some((name, _)) = super::granted_skills::parse_grants_skill(
            // The tree words the skill with a style: "Grants Skill: <underline>{Mirage Deadeye}".
            &pobr_data::text::strip_display_markup(&line),
        ) && super::granted_skills::build_lists_granted_skill(build, data, &name)
        {
            session.note_line(
                &source,
                &line,
                LineFate::ReadBy(super::sources::GRANTED_SKILL_READER),
            );
        } else {
            session.record_unsupported_modifier_text(format!("Tree:{node}: {line}"));
            session.note_line(&source, &line, LineFate::Unparsed);
        }
    }
    let passive_nodes = passive_nodes;
    // A gem level or quality bonus a rule also recognises is still read from
    // the node's text, where gem levels are settled.
    for node in &passive_nodes {
        let source = pobr_rules::ingest::passive::node_source(node.node_id.0, node.ascendancy);
        for line in &node.modifier_texts {
            if parse_gem_property_bonus(line).is_some() {
                session.note_line(&source, line, LineFate::ReadBy(GEM_PROPERTY_READER));
            } else if super::collect::is_socket_line(line) {
                let reader = super::collect::SOCKETED_JEWEL_READER;
                session.note_line(&source, line, LineFate::ReadBy(reader));
            }
        }
    }
    if !passive_nodes.is_empty() {
        session
            .add_passive_nodes(&passive_nodes)
            .map_err(|e| BuildError::Parse(e.to_string()))?;

        session.add_modifiers(passive_effect_copies(build, data, &passive_nodes)?);
    }

    // 3c. Mod-granted keystone mapping: stats on tree keystone nodes (**excluding
    //     already-allocated ones**) are parsed into a keystone-name → mods map and
    //     injected via `session.set_keystone_mods`; consumed by merge_keystones in
    //     env_finalize stage 1/5 based on the player db's `Keystone` LIST entries
    //     ("You have <X>" / bare-name lines). Mods for already-allocated keystones
    //     are already injected by add_passive_nodes above, so excluding them from
    //     the map is PoBR's equivalent of PoB2's `env.keystonesAdded` dedup
    //     (CalcPerform.lua:66-76; see the keystone_merge.rs module doc for the
    //     tree-path modelling difference).
    session.set_keystone_mods(keystone_mod_map(data, &passive_nodes));
    Ok(charge_double_chance)
}

/// 6. Inject extra global texts (campaign rewards / debug overrides).
pub(super) fn stage_inject_extra_texts(
    session: &mut SourceWriter,
    ctx: &StageCtx<'_>,
) -> Result<(), BuildError> {
    // A gem level or quality bonus among them is a line of the build view
    // (`with_extra_gem_bonuses`) and leaves nothing to store here.
    let texts = ctx
        .options
        .extra_modifier_texts
        .iter()
        .filter(|line| parse_gem_property_bonus(line).is_none());
    session
        .add_modifier_texts(texts)
        .map_err(|e| BuildError::Parse(e.to_string()))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use pobr_calc::calc::{BuffKind, BuffSpec, MinimalInput};
    use pobr_data::catalog::BaseItemDef;
    use pobr_data::catalog::parser_rules::ModParserRulesDoc;
    use pobr_data::item::{ItemBaseId, ItemRarity, RolledDefence};
    use pobr_rules::parse::mod_parser::CompiledParserRules;

    use super::*;

    fn minimal_fire_rules() -> Arc<CompiledParserRules> {
        let doc: ModParserRulesDoc = serde_json::from_str(
            r#"{"forms":[{"pattern":"^(%d+)%% increased","form":"INC","literal":"% increased","anchored":true}],
                "name_map":[{"phrase":"fire damage","names":["FireDamage"]}],
                "flag_phrases":[],"pre_flags":[],"tag_phrases":[]}"#,
        )
        .unwrap();
        Arc::new(CompiledParserRules::compile(&doc).unwrap())
    }

    fn charm_base(id: &str, name: &str) -> BaseItemDef {
        BaseItemDef {
            id: id.to_string(),
            name: name.to_string(),
            item_class: "UtilityFlask".to_string(),
            drop_level: 1,
            width: 1,
            height: 1,
            tags: vec![],
            implicits: vec![],
            mod_domain: 1,
            weapon: None,
            armour: None,
            spirit: None,
            charm_buff: vec!["+25% to Fire Resistance".into()],
            utility: None,
            req_str: 0,
            req_dex: 0,
            req_int: 0,
        }
    }

    #[test]
    fn match_utility_base_breaks_same_length_ties_deterministically() {
        let mut by_name = BuildData::empty();
        by_name
            .base_items
            .insert("Alpha".into(), charm_base("id_z", "Alpha"));
        by_name
            .base_items
            .insert("Bravo".into(), charm_base("id_a", "Bravo"));
        assert_eq!(
            match_utility_base("Alpha Bravo", &by_name).map(|b| b.name.as_str()),
            Some("Bravo")
        );

        let mut by_id = BuildData::empty();
        by_id
            .base_items
            .insert("k1".into(), charm_base("id_a", "Same"));
        by_id
            .base_items
            .insert("k2".into(), charm_base("id_b", "Same"));
        assert_eq!(
            match_utility_base("Same", &by_id).map(|b| b.id.as_str()),
            Some("id_b")
        );
    }

    #[test]
    fn buff_multiplier_backfill_deduplicates_same_buff_and_adds_to_existing() {
        let mut session = SourceWriter::new(CalculationSession::new(MinimalInput::default()));
        session.set_multiplier("WindDancerLimit", 1.0);
        session.set_multiplier("SharedLimit", 2.0);
        let make_spec = |name: &str, var: &str, value: f64| BuffSpec {
            name: name.into(),
            kind: BuffKind::Buff,
            skill_id: name.into(),
            mods: vec![Modifier::number(
                format!("Multiplier:{var}"),
                ModType::Base,
                value,
            )],
            magnitude: 1.0,
            slot: None,
            socket_index: 0,
            is_mark: false,
            ignore_curse_limit: false,
            always_active_banner: false,
            local_effect_inc: 0.0,
            local_effect_more: 1.0,
            skill_types: pobr_data::skill::SkillTypes::NONE,
        };
        let specs = vec![
            make_spec("Wind Dancer", "WindDancerLimit", 3.0),
            make_spec("Wind Dancer", "WindDancerLimit", 2.0),
            make_spec("BuffA", "SharedLimit", 4.0),
            make_spec("BuffB", "SharedLimit", 5.0),
            make_spec("FreshBuff", "FreshLimit", 3.0),
        ];
        apply_buff_multiplier_backfill(&mut session, &specs);
        assert_eq!(
            session.config().multipliers.get("WindDancerLimit"),
            Some(&4.0)
        );
        assert_eq!(session.config().multipliers.get("SharedLimit"), Some(&11.0));
        assert_eq!(session.config().multipliers.get("FreshLimit"), Some(&3.0));
    }

    #[test]
    fn inject_items_clamps_over_100_percent_reduced_slot_bonuses_to_zero() {
        let mut data = BuildData::empty();
        data.parser_rules = Some(minimal_fire_rules());
        let ring = Item {
            base: ItemBaseId::from("Iron Ring"),
            rarity: ItemRarity::Rare,
            quality: 0,
            corrupted: false,
            implicit_texts: vec![],
            modifier_texts: vec!["50% increased Fire Damage".into()],
            enchant_texts: vec![],
            rolled_defence: RolledDefence::default(),
            socketed: vec![],
            parsed_stats: vec![],
            mod_line_meta: Vec::new(),
        };
        let belt = Item {
            base: ItemBaseId::from("Rawhide Belt"),
            rarity: ItemRarity::Rare,
            quality: 0,
            corrupted: false,
            implicit_texts: vec![],
            modifier_texts: vec!["150% reduced bonuses gained from Equipped Rings".into()],
            enchant_texts: vec![],
            rolled_defence: RolledDefence::default(),
            socketed: vec![],
            parsed_stats: vec![],
            mod_line_meta: Vec::new(),
        };
        let build = Build::new()
            .set_item(EquipmentSlot::Ring1, ring)
            .set_item(EquipmentSlot::Belt, belt);
        let mut session = SourceWriter::new(CalculationSession::new(MinimalInput::default()));
        let memo = super::super::SelectionMemo::new(&data);
        inject_items(&mut session, memo.scoped_to(&build), false, false).unwrap();
        let session = session.finish_sources();
        let fire_mods: Vec<_> = session.mod_db().named("FireDamage").collect();
        assert_eq!(fire_mods.len(), 1);
        assert_eq!(fire_mods[0].value.as_number(), Some(0.0));
    }
}
