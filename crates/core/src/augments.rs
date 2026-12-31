//! Native socket grants shared by item import and passive changes.
use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::pack::GamePack;
use crate::resolve::{PktLog, UnsupLog, equipment, global_slot, strip_stat_sum};
use crate::{
    BaseItemRecord, BuildSpec, ConditionKey, LineDecode, Provenance, SlotKind, SourceDomain,
    SourceInstanceId, SourcePacket, StatSlot, UnsupportedEntry,
};

const SCALE: &str = "local_socketed_items_effect_+%";
const RUNE_SCALE: &str = "local_rune_effect_+%";
const SOUL_CORE_SCALE: &str = "local_soul_core_effect_+%";
const AS_IF: &str = "local_item_benefit_socketable_as_if_";
const SOUL_CORE_AS_WELL_PFX: &str = "local_soul_core_gain_benefits_from_";
const SOUL_CORE_AS_WELL_SFX: &str = "_as_well";
const NON_FOX_IDOLS: &str = "local_non_fox_idols_gain_additional_socketable_mods";
const BONDED: &str = "ascendancy_shaman_gain_additional_socketable_mods";

fn is_effect_control(id: &str) -> bool {
    matches!(id, SCALE | RUNE_SCALE | SOUL_CORE_SCALE)
}

fn is_as_if(id: &str) -> Option<&str> {
    id.strip_prefix(AS_IF)
        .filter(|t| matches!(*t, "helmet" | "gloves" | "body_armour" | "boots" | "shield"))
}

fn is_soul_core_as_well(id: &str) -> Option<&str> {
    id.strip_circumfix(SOUL_CORE_AS_WELL_PFX, SOUL_CORE_AS_WELL_SFX)
        .filter(|t| matches!(*t, "helmet" | "gloves" | "boots" | "shield" | "sceptre"))
}

fn matches_base_family(id: &str, prefix: &str) -> bool {
    id == prefix
        || id
            .strip_prefix(prefix)
            .is_some_and(|rest| rest.starts_with("Verisium"))
}

fn base_has_implicit_redirect(pack: &GamePack, base: &BaseItemRecord, stat_id: &str) -> bool {
    base.implicit_mods.iter().any(|mod_id| {
        pack.item_mod(mod_id).is_some_and(|m| {
            m.stats
                .iter()
                .any(|s| s.stat_id == stat_id && s.min == 1 && s.max == 1)
        })
    })
}

fn base_allows_as_if(
    pack: &GamePack,
    base: &BaseItemRecord,
    unique: Option<bool>,
    target: &str,
) -> bool {
    if !matches!(
        target,
        "helmet" | "gloves" | "body_armour" | "boots" | "shield"
    ) {
        return false;
    }
    let stat_id = format!("{AS_IF}{target}");
    if base_has_implicit_redirect(pack, base, &stat_id) {
        return true;
    }
    if unique != Some(true) {
        return false;
    }
    // Darkness Enthroned (Fine Belt) and The Bringer of Rain (Decorated Helm -> body_armour).
    matches_base_family(&base.id, "Metadata/Items/Belts/FourBelt11")
        || (target == "body_armour"
            && matches_base_family(&base.id, "Metadata/Items/Armours/Helmets/FourHelmetStrDex7"))
}

fn base_allows_soul_core_as_well(
    pack: &GamePack,
    base: &BaseItemRecord,
    unique: Option<bool>,
    target: &str,
) -> bool {
    if !matches!(target, "helmet" | "gloves" | "boots" | "shield" | "sceptre") {
        return false;
    }
    let stat_id = format!("{SOUL_CORE_AS_WELL_PFX}{target}{SOUL_CORE_AS_WELL_SFX}");
    if base_has_implicit_redirect(pack, base, &stat_id) {
        return true;
    }
    // Atziri's Splendour (Sacrificial Regalia, including Verisium variants).
    unique == Some(true)
        && matches_base_family(
            &base.id,
            "Metadata/Items/Armours/BodyArmours/FourBodyStrDexInt2",
        )
}

#[derive(Clone, Copy)]
enum SocketCategory {
    AsIf,
    SoulCore,
}

fn classify_socket_category(id: &str) -> Option<Result<SocketCategory, ()>> {
    if id.starts_with(AS_IF) {
        return Some(is_as_if(id).map(|_| SocketCategory::AsIf).ok_or(()));
    }
    if id
        .strip_circumfix(SOUL_CORE_AS_WELL_PFX, SOUL_CORE_AS_WELL_SFX)
        .is_some()
    {
        return Some(
            is_soul_core_as_well(id)
                .map(|_| SocketCategory::SoulCore)
                .ok_or(()),
        );
    }
    None
}

#[derive(Default)]
struct EmptySocketControls {
    as_if: bool,
    soul_core: bool,
    scale: f64,
    rune_scale: f64,
    soul_core_scale: f64,
    invalid: bool,
}

impl EmptySocketControls {
    fn record(&mut self, id: &str, value: f64) -> Result<bool, ()> {
        if let Some(kind) = classify_socket_category(id) {
            let Ok(kind) = kind else {
                self.invalid = true;
                return Err(());
            };
            let seen = match kind {
                SocketCategory::AsIf => &mut self.as_if,
                SocketCategory::SoulCore => &mut self.soul_core,
            };
            if value != 1. || std::mem::replace(seen, true) {
                self.invalid = true;
                return Err(());
            }
            return Ok(true);
        }
        if is_effect_control(id) {
            if !value.is_finite() {
                self.invalid = true;
                return Err(());
            }
            match id {
                SCALE => self.scale += value,
                RUNE_SCALE => self.rune_scale += value,
                SOUL_CORE_SCALE => self.soul_core_scale += value,
                _ => unreachable!(),
            }
            return Ok(true);
        }
        Ok(false)
    }

    fn is_valid(&self) -> bool {
        !self.invalid
            && self.scale.is_finite()
            && self.rune_scale.is_finite()
            && self.soul_core_scale.is_finite()
            && self.scale > -100.
            && (self.scale + self.rune_scale) > -100.
            && (self.scale + self.soul_core_scale) > -100.
    }

    fn collect_packet(&mut self, pi: usize, slots: &[StatSlot], out: &mut Vec<(usize, usize)>) {
        for (si, s) in slots.iter().enumerate() {
            if self.record(&s.stat_id, s.value) == Ok(true) {
                out.push((pi, si));
            }
        }
    }
}

/// One set per equipped item. Ordinary rolls and Bonded grants share the same socket scaling.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Augments {
    pub names: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    as_if: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    soul_core_as_well: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    idol_bonded: bool,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    effects: BTreeMap<String, f64>,
}

impl Augments {
    pub(crate) fn new(names: Vec<String>) -> Self {
        Self {
            names,
            ..Self::default()
        }
    }

    fn matches_grant(&self, g: &crate::pack::SocketGrant, class: u16) -> bool {
        g.category == "all"
            || self.as_if.as_ref().map_or_else(
                || g.classes.contains(&class),
                |s| s == &g.category || g.category == "armour",
            )
            || (g.kind == "SoulCore"
                && self
                    .soul_core_as_well
                    .as_deref()
                    .is_some_and(|s| s == g.category || g.category == "armour"))
    }

    // Collect unscalable item-local scaling controls supplied by socketed augments
    // (e.g. Legacy of Runeseeker's Call `local_rune_effect_+%`) before scaling grants.
    fn collect_augment_effects<'a>(
        &self,
        pack: &'a GamePack,
        class: u16,
    ) -> Option<BTreeMap<&'a str, Vec<f64>>> {
        let mut effects: BTreeMap<&'a str, Vec<f64>> = BTreeMap::new();
        for name in &self.names {
            let grants = pack.socket_grants.get(name)?;
            let mut matched = false;
            for g in grants.iter().filter(|g| self.matches_grant(g, class)) {
                matched = true;
                for (id, value, scalable) in &g.stats {
                    if !is_effect_control(id) {
                        continue;
                    }
                    if *scalable {
                        return None;
                    }
                    effects
                        .entry(id.as_str())
                        .or_default()
                        .push(f64::from(*value));
                }
            }
            if !matched {
                return None;
            }
        }
        Some(effects)
    }

    fn has_augment_effect_control(&self, pack: &GamePack) -> bool {
        self.names
            .iter()
            .filter_map(|name| pack.socket_grants.get(name))
            .flatten()
            .flat_map(|g| &g.stats)
            .any(|(id, _, _)| is_effect_control(id))
    }

    fn effects_well_formed(&self) -> bool {
        self.effects
            .iter()
            .all(|(k, v)| is_effect_control(k) && v.is_finite())
    }

    fn validate_stored_effects(&self, pack: &GamePack, class: u16) -> Result<(), Vec<String>> {
        if (!self.effects.is_empty() || self.has_augment_effect_control(pack))
            && self.grants(pack, class, false, false).is_none()
        {
            return Err(Vec::new());
        }
        Ok(())
    }

    fn grants<'a>(
        &self,
        pack: &'a GamePack,
        class: u16,
        bonded: bool,
        only_non_fox_idols: bool,
    ) -> Option<BTreeMap<&'a str, (f64, f64)>> {
        if !self.effects_well_formed() {
            return None;
        }
        let aug_effects = self.collect_augment_effects(pack, class)?;
        let mut totals = BTreeMap::new();
        let effect = |stat: &str| {
            self.effects.get(stat).copied().unwrap_or_default()
                + aug_effects
                    .get(stat)
                    .map_or(0., |vs| vs.iter().copied().sum::<f64>())
        };
        for name in &self.names {
            if only_non_fox_idols && name == "Fox Idol" {
                continue;
            }
            let grants = pack.socket_grants.get(name)?;
            if only_non_fox_idols && grants.iter().all(|g| g.kind != "Idol") {
                continue;
            }
            let mut matched = false;
            for g in grants.iter().filter(|g| {
                (!only_non_fox_idols || g.kind == "Idol") && self.matches_grant(g, class)
            }) {
                matched = true;
                let pct = effect(SCALE) + g.effect_stat.as_deref().map_or(0., effect);
                if !pct.is_finite() || pct <= -100. {
                    return None;
                }
                for (id, value, scalable) in if bonded { &g.bonded } else { &g.stats } {
                    let v = f64::from(*value);
                    let id = if bonded {
                        id.as_str()
                    } else {
                        crate::clipboard::canonical_stat(id)
                    };
                    let (raw, scaled) = totals.entry(id).or_insert((0., 0.));
                    *raw += v;
                    *scaled += if *scalable {
                        (v * (100. + pct) / 100.).trunc()
                    } else {
                        v
                    };
                }
            }
            if !matched {
                return None;
            }
        }
        Some(totals)
    }

    /// Clears socket-category redirect and effect-scaling control lines on items with no socketed augments.
    pub(crate) fn strip_empty_socket_mods(rows: &mut [(usize, LineDecode)]) {
        let mut seen = EmptySocketControls::default();
        let mut to_clear = Vec::new();
        for (idx, (_, line)) in rows.iter().enumerate() {
            let LineDecode::Resolved(c) = line else {
                continue;
            };
            let [stat] = c.slots.as_slice() else { continue };
            match seen.record(&stat.stat_id, stat.value) {
                Ok(true) => to_clear.push(idx),
                Ok(false) => {}
                Err(()) => return,
            }
        }
        if !seen.is_valid() {
            return;
        }
        for idx in to_clear {
            if let LineDecode::Resolved(c) = &mut rows[idx].1 {
                c.slots.clear();
            }
        }
    }

    fn consume_control(&mut self, id: &str, value: f64) -> Result<bool, ()> {
        if let Some(target) = id.strip_prefix(AS_IF) {
            if is_as_if(id).is_none()
                || value != 1.
                || self.as_if.replace(target.to_owned()).is_some()
            {
                return Err(());
            }
            return Ok(true);
        }
        if let Some(target) = id.strip_circumfix(SOUL_CORE_AS_WELL_PFX, SOUL_CORE_AS_WELL_SFX) {
            if is_soul_core_as_well(id).is_none()
                || value != 1.
                || self.soul_core_as_well.replace(target.to_owned()).is_some()
            {
                return Err(());
            }
            return Ok(true);
        }
        self.consume_effect(id, value)
    }

    fn consume_effect(&mut self, id: &str, value: f64) -> Result<bool, ()> {
        if is_effect_control(id) {
            if !value.is_finite() {
                return Err(());
            }
            *self.effects.entry(id.to_owned()).or_default() += value;
            return Ok(true);
        }
        Ok(false)
    }

    fn has_redirects(&self) -> bool {
        self.as_if.is_some() || self.soul_core_as_well.is_some()
    }

    fn base_allows_redirects(
        &self,
        pack: &GamePack,
        base: &BaseItemRecord,
        unique: Option<bool>,
    ) -> bool {
        if self.as_if.is_some() && self.soul_core_as_well.is_some() {
            return false;
        }
        if let Some(target) = self.as_if.as_deref() {
            return base_allows_as_if(pack, base, unique, target);
        }
        if let Some(target) = self.soul_core_as_well.as_deref() {
            return base_allows_soul_core_as_well(pack, base, unique, target);
        }
        true
    }

    // Pack-level capability check for `class`; actual item rarity is verified via `base_allows_redirects`.
    fn class_allows_redirects(&self, pack: &GamePack, class: u16) -> bool {
        if !self.has_redirects() {
            return true;
        }
        pack.base_items
            .iter()
            .any(|b| b.item_class == class && self.base_allows_redirects(pack, b, Some(true)))
    }

    /// Returns the number of `NON_FOX_IDOLS` grants authorized by socketed Fox Idols for `class`.
    fn expected_fox_idol_grants(&self, pack: &GamePack, class: u16) -> Option<usize> {
        if !self.class_allows_redirects(pack, class) {
            return None;
        }
        if !self.names.iter().any(|n| n == "Fox Idol") {
            return Some(0);
        }
        let grants = self.grants(pack, class, false, false)?;
        let raw = grants.get(NON_FOX_IDOLS).map_or(0., |&(base, _)| base);
        (raw >= 0. && raw.fract() == 0.).then_some(raw as usize)
    }

    fn has_valid_idol_bonded(&self, pack: &GamePack, class: u16) -> bool {
        self.expected_fox_idol_grants(pack, class)
            .is_some_and(|n| n > 0)
    }

    fn authorize_fox_markers(
        &mut self,
        found_markers: usize,
        invalid_marker: bool,
        class: u16,
        pack: &GamePack,
    ) -> Result<(), Vec<String>> {
        if invalid_marker {
            return Err(vec![NON_FOX_IDOLS.to_owned()]);
        }
        if found_markers == 0 && !self.idol_bonded {
            return Ok(());
        }
        let allowed = self
            .expected_fox_idol_grants(pack, class)
            .ok_or_else(|| vec![NON_FOX_IDOLS.to_owned()])?;
        if allowed == 0 || found_markers > allowed {
            return Err(vec![NON_FOX_IDOLS.to_owned()]);
        }
        if found_markers > 0 {
            self.idol_bonded = true;
        }
        Ok(())
    }

    fn consume_expected_fox_marker(
        &mut self,
        expected: &mut BTreeMap<&str, (f64, f64)>,
        stat: &StatSlot,
    ) -> Result<bool, Vec<String>> {
        if stat.stat_id != NON_FOX_IDOLS {
            return Ok(false);
        }
        if stat.value != 1. {
            return Err(vec![NON_FOX_IDOLS.to_owned()]);
        }
        let (base, _) = expected
            .get_mut(NON_FOX_IDOLS)
            .ok_or_else(|| vec![NON_FOX_IDOLS.to_owned()])?;
        if *base < 1. {
            return Err(vec![NON_FOX_IDOLS.to_owned()]);
        }
        *base -= 1.;
        if *base <= 0. {
            expected.remove(NON_FOX_IDOLS);
        }
        self.idol_bonded = true;
        Ok(true)
    }

    fn normalize_unscaled_rows(
        &mut self,
        runes: &mut [(usize, LineDecode)],
        class: u16,
        pack: &GamePack,
    ) -> Result<(), Vec<String>> {
        let mut clear_idx = Vec::new();
        let mut invalid = false;
        for (idx, (_, line)) in runes.iter().enumerate() {
            let LineDecode::Resolved(c) = line else {
                continue;
            };
            for s in &c.slots {
                if s.stat_id != NON_FOX_IDOLS {
                    continue;
                }
                if c.slots.len() == 1 && s.value == 1. {
                    clear_idx.push(idx);
                } else {
                    invalid = true;
                }
            }
        }
        self.authorize_fox_markers(clear_idx.len(), invalid, class, pack)?;
        for idx in clear_idx {
            if let LineDecode::Resolved(c) = &mut runes[idx].1 {
                c.slots.clear();
            }
        }
        Ok(())
    }

    fn normalize_unscaled_packets(
        &mut self,
        pkts: &mut [SourcePacket],
        class: u16,
        pack: &GamePack,
    ) -> Result<(), Vec<String>> {
        let mut clear_locs = Vec::new();
        let mut invalid = false;
        for (pi, pkt) in pkts.iter().enumerate() {
            for (si, s) in pkt.slots.iter().enumerate() {
                if s.stat_id != NON_FOX_IDOLS {
                    continue;
                }
                if s.value == 1. {
                    clear_locs.push((pi, si));
                } else {
                    invalid = true;
                }
            }
        }
        self.authorize_fox_markers(clear_locs.len(), invalid, class, pack)?;
        remove_packet_slots(pkts, &clear_locs);
        Ok(())
    }

    fn finish_expected_grants(
        &self,
        mut expected: BTreeMap<&str, (f64, f64)>,
        consumed_fox: bool,
        matched_any: bool,
        raw_or_scaled: bool,
        class: u16,
        pack: &GamePack,
    ) -> Result<(), Vec<String>> {
        if consumed_fox {
            expected.remove(NON_FOX_IDOLS);
        }
        if self.idol_bonded && !self.has_valid_idol_bonded(pack, class) {
            return Err(vec![NON_FOX_IDOLS.to_owned()]);
        }
        // Only skip explicitly audited display/crafting-only hidden socket stats.
        expected
            .retain(|id, _| !id.starts_with("display_") && *id != "local_maximum_mods_allowed_+");
        if !expected.is_empty() {
            return Err(expected.into_keys().map(str::to_owned).collect());
        }
        if !matched_any || !raw_or_scaled {
            return Err(Vec::new());
        }
        Ok(())
    }

    fn match_rune_row<'a>(
        &mut self,
        c: &'a mut crate::DecodeCandidate,
        expected: &mut BTreeMap<&str, (f64, f64)>,
        raw: &mut bool,
        scaled: &mut bool,
        non_sceptre_weapon: bool,
        updates: &mut Vec<(&'a mut StatSlot, f64, Option<&'static str>)>,
    ) -> Result<(usize, bool), Vec<String>> {
        // A multi-stat description may omit implicit slots. Only scale displayed values.
        if c.slots.len() > 1 && c.template.matches('{').count() != c.slots.len() {
            return Err(Vec::new());
        }
        if let [s] = c.slots.as_slice()
            && self.consume_expected_fox_marker(expected, s)?
        {
            return Ok((0, true));
        }
        let has_placeholder = c.template.contains('{');
        let mut matched = 0usize;
        for s in &mut c.slots {
            let (lookup_id, global_id) = socket_stat_lookup(&s.stat_id, non_sceptre_weapon);
            let (base, result) = expected.remove(lookup_id).ok_or_else(Vec::new)?;
            if has_placeholder {
                *raw &= (s.value - base).abs() < 1e-7;
                *scaled &= (s.value - result).abs() < 1e-7;
                updates.push((s, result, global_id));
            } else if s.value != base || result != base {
                return Err(Vec::new());
            } else if global_id.is_some() {
                updates.push((s, result, global_id));
            }
            matched += 1;
        }
        Ok((matched, false))
    }

    fn strip_skill_gems(&mut self, pack: &GamePack) {
        self.names.retain(|name| !is_skill_gem_name(pack, name));
    }

    fn is_empty_unconfigured(&self) -> bool {
        self.names.is_empty()
            && self.as_if.is_none()
            && self.soul_core_as_well.is_none()
            && !self.idol_bonded
            && self.effects.is_empty()
    }

    fn redirects_allowed(
        &self,
        pack: &GamePack,
        class: u16,
        base_check: Option<(&BaseItemRecord, Option<bool>)>,
    ) -> bool {
        let base_ok = base_check.map_or(!self.has_redirects(), |(base, unique)| {
            self.base_allows_redirects(pack, base, unique)
        });
        base_ok && self.class_allows_redirects(pack, class)
    }

    fn check_empty_unscaled(&self, has_runes: bool) -> Result<(), Vec<String>> {
        if self.names.is_empty() && (has_runes || !self.is_empty_unconfigured()) {
            return Err(Vec::new());
        }
        Ok(())
    }

    // Accept raw OR final values for the whole item. Never scale an unverified subset.
    pub(crate) fn normalize(
        mut self,
        rows: &mut [(usize, LineDecode)],
        rune_lines: usize,
        class: u16,
        base_check: Option<(&BaseItemRecord, Option<bool>)>,
        pack: &GamePack,
    ) -> Result<Box<Self>, Vec<String>> {
        self.strip_skill_gems(pack);
        let end = rows.partition_point(|(line, _)| *line < rune_lines);
        let (runes, mods) = rows.split_at_mut(end);
        let mut consumed = Vec::new();
        for (_, line) in mods {
            let LineDecode::Resolved(c) = line else {
                continue;
            };
            let [stat] = c.slots.as_slice() else { continue };
            if self
                .consume_control(&stat.stat_id, stat.value)
                .map_err(|()| Vec::new())?
            {
                consumed.push(&mut c.slots);
            }
        }
        if !self.redirects_allowed(pack, class, base_check) {
            return Err(Vec::new());
        }
        let runes_have_effect_control = runes.iter().any(|(_, line)| {
            matches!(
                line,
                LineDecode::Resolved(c) if c.slots.iter().any(|s| is_effect_control(&s.stat_id))
            )
        });
        if consumed.is_empty()
            && !runes_have_effect_control
            && !self.has_augment_effect_control(pack)
        {
            self.normalize_unscaled_rows(runes, class, pack)?;
            self.check_empty_unscaled(!runes.is_empty())?;
            self.validate_stored_effects(pack, class)?;
            return Ok(Box::new(self));
        }
        let non_sceptre_weapon = is_non_sceptre_weapon_class(pack, class);
        let mut expected = self
            .grants(pack, class, false, false)
            .ok_or_else(Vec::new)?;
        let (mut raw, mut scaled) = (true, true);
        let mut matched_runes = 0usize;
        let mut updates = Vec::new();
        let mut clear_fox = Vec::new();
        for (idx, (_, line)) in runes.iter_mut().enumerate() {
            let LineDecode::Resolved(c) = line else {
                return Err(Vec::new());
            };
            let (matched, is_fox) = self.match_rune_row(
                c,
                &mut expected,
                &mut raw,
                &mut scaled,
                non_sceptre_weapon,
                &mut updates,
            )?;
            matched_runes += matched;
            if is_fox {
                clear_fox.push(idx);
            }
        }
        let consumed_fox = !clear_fox.is_empty();
        self.finish_expected_grants(
            expected,
            consumed_fox,
            matched_runes > 0 || consumed_fox,
            raw || scaled,
            class,
            pack,
        )?;
        for (s, value, global_id) in updates {
            s.value = value;
            if let Some(id) = global_id {
                s.stat_id = id.to_owned();
                s.is_local = false;
            }
        }
        for idx in clear_fox {
            if let LineDecode::Resolved(c) = &mut runes[idx].1 {
                c.slots.clear();
            }
        }
        for (_, line) in runes {
            if let LineDecode::Resolved(c) = line {
                c.slots.retain(|s| !is_effect_control(&s.stat_id));
            }
        }
        for slots in consumed {
            slots.clear();
        }
        Ok(Box::new(self))
    }

    /// Normalizes augment control stats and Fox Idol's `NON_FOX_IDOLS` across decoded packets
    /// (shared by WeGame import and `augments::apply` for `Clipboard` / `ui_slot:*` items).
    pub(crate) fn normalize_packets(
        mut self,
        mod_packets: &mut [crate::SourcePacket],
        mut rune_packets: Option<&mut [crate::SourcePacket]>,
        class: u16,
        base_check: Option<(&BaseItemRecord, Option<bool>)>,
        pack: &GamePack,
    ) -> Result<(Box<Self>, usize), Vec<String>> {
        self.strip_skill_gems(pack);
        let strict = rune_packets.is_some();
        let mut control_locs = Vec::new();
        let mut mod_effect_slots: BTreeMap<String, Vec<(usize, usize, f64)>> = BTreeMap::new();
        for (pi, pkt) in mod_packets.iter().enumerate() {
            for (si, stat) in pkt.slots.iter().enumerate() {
                // In a combined clipboard packet the same control can come from either source.
                if !strict && is_effect_control(&stat.stat_id) {
                    if !stat.value.is_finite() {
                        return Err(Vec::new());
                    }
                    mod_effect_slots
                        .entry(stat.stat_id.clone())
                        .or_default()
                        .push((pi, si, stat.value));
                } else if self
                    .consume_control(&stat.stat_id, stat.value)
                    .map_err(|()| Vec::new())?
                {
                    control_locs.push((pi, si));
                }
            }
        }
        if !self.redirects_allowed(pack, class, base_check) {
            return Err(Vec::new());
        }
        let has_rune_slots = rune_packets
            .as_ref()
            .is_some_and(|r| r.iter().any(|p| !p.slots.is_empty()));
        let needs_rune_check = rune_packets.as_deref().is_some_and(|r| {
            self.has_augment_effect_control(pack)
                || r.iter()
                    .flat_map(|p| &p.slots)
                    .any(|s| is_effect_control(&s.stat_id))
        });
        if control_locs.is_empty() && mod_effect_slots.is_empty() && !needs_rune_check {
            self.validate_stored_effects(pack, class)?;
            self.normalize_unscaled_packets(
                rune_packets.as_deref_mut().unwrap_or(mod_packets),
                class,
                pack,
            )?;
            self.check_empty_unscaled(has_rune_slots)?;
            return Ok((Box::new(self), 0));
        }
        if !strict {
            let aug_effects = self
                .collect_augment_effects(pack, class)
                .ok_or_else(Vec::new)?;
            for (stat_id, expected_vals) in &aug_effects {
                let matched = mod_effect_slots
                    .get_mut(*stat_id)
                    .is_some_and(|slots| claim_augment_effect_slots(slots, expected_vals));
                if !matched {
                    return Err(vec![(*stat_id).to_owned()]);
                }
            }
            for (stat_id, slots) in mod_effect_slots {
                for (pi, si, val) in slots {
                    self.consume_effect(&stat_id, val)
                        .map_err(|()| Vec::new())?;
                    control_locs.push((pi, si));
                }
            }
        }
        let non_sceptre_weapon = is_non_sceptre_weapon_class(pack, class);
        let mut expected = self
            .grants(pack, class, false, false)
            .ok_or_else(Vec::new)?;
        let target_pkts: &mut [crate::SourcePacket] = match rune_packets {
            Some(r) => r,
            None => mod_packets,
        };
        let mut grouped: BTreeMap<&str, Vec<(usize, usize)>> = BTreeMap::new();
        let mut clear_fox = Vec::new();
        for (pi, pkt) in target_pkts.iter().enumerate() {
            for (si, stat) in pkt.slots.iter().enumerate() {
                if !strict && control_locs.contains(&(pi, si)) {
                    continue;
                }
                if self.consume_expected_fox_marker(&mut expected, stat)? {
                    clear_fox.push((pi, si));
                    continue;
                }
                let (canon, _) = socket_stat_lookup(&stat.stat_id, non_sceptre_weapon);
                if expected.contains_key(canon) {
                    grouped.entry(canon).or_default().push((pi, si));
                } else if strict {
                    return Err(Vec::new());
                }
            }
        }
        let (mut raw, mut scaled) = (true, true);
        let mut matched_runes = 0usize;
        let mut consumed_aug_controls = 0usize;
        let mut updates = Vec::new();
        let mut renames = Vec::new();
        let mut drop_locs = clear_fox;
        let consumed_fox = !drop_locs.is_empty();
        for (canon, locs) in grouped {
            let (base, result) = expected.remove(canon).ok_or_else(Vec::new)?;
            let sum: f64 = locs
                .iter()
                .map(|&(pi, si)| target_pkts[pi].slots[si].value)
                .sum();
            raw &= (sum - base).abs() < 1e-7;
            scaled &= (sum - result).abs() < 1e-7;
            if is_effect_control(canon) {
                consumed_aug_controls += locs.len();
                drop_locs.extend_from_slice(&locs);
            } else if (sum - result).abs() >= 1e-7 {
                updates.push((locs[0], result));
                drop_locs.extend_from_slice(&locs[1..]);
            }
            if non_sceptre_weapon {
                renames.extend(locs.iter().filter_map(|&loc| {
                    equipment::non_sceptre_weapon_spirit_stat(
                        &target_pkts[loc.0].slots[loc.1].stat_id,
                    )
                    .map(|id| (loc, id))
                }));
            }
            matched_runes += locs.len();
        }
        self.finish_expected_grants(
            expected,
            consumed_fox,
            matched_runes > 0 || !drop_locs.is_empty(),
            raw || scaled,
            class,
            pack,
        )?;
        for ((pi, si), value) in updates {
            target_pkts[pi].slots[si].value = value;
        }
        for ((pi, si), id) in renames {
            let slot = &mut target_pkts[pi].slots[si];
            slot.stat_id = id.to_owned();
            slot.is_local = false;
        }
        if strict {
            remove_packet_slots(target_pkts, &drop_locs);
            remove_packet_slots(mod_packets, &control_locs);
        } else {
            drop_locs.extend_from_slice(&control_locs);
            remove_packet_slots(mod_packets, &drop_locs);
        }
        Ok((Box::new(self), control_locs.len() + consumed_aug_controls))
    }
}

fn claim_augment_effect_slots(slots: &mut Vec<(usize, usize, f64)>, expected_vals: &[f64]) -> bool {
    let total: f64 = expected_vals.iter().copied().sum();
    if let Some(pos) = slots.iter().position(|&(_, _, v)| (v - total).abs() < 1e-7) {
        slots.remove(pos);
        return true;
    }
    if expected_vals.len() <= 1 {
        return false;
    }
    // The caller discards the temporary index on failure.
    for &ev in expected_vals {
        let Some(pos) = slots.iter().position(|&(_, _, v)| (v - ev).abs() < 1e-7) else {
            return false;
        };
        slots.swap_remove(pos);
    }
    true
}

fn is_non_sceptre_weapon_class(pack: &GamePack, class: u16) -> bool {
    let mut matched = false;
    for b in &pack.base_items {
        if b.item_class != class {
            continue;
        }
        if !b.id.contains("/Weapons/")
            || equipment::item_category(&b.id) == Some(equipment::ItemCategory::Sceptre)
        {
            return false;
        }
        matched = true;
    }
    matched
}

fn socket_stat_lookup(stat_id: &str, non_sceptre_weapon: bool) -> (&str, Option<&'static str>) {
    if non_sceptre_weapon
        && let Some(global_id) = equipment::non_sceptre_weapon_spirit_stat(stat_id)
    {
        return (global_id, Some(global_id));
    }
    (crate::clipboard::canonical_stat(stat_id), None)
}

fn remove_packet_slots(pkts: &mut [SourcePacket], locs: &[(usize, usize)]) {
    if locs.is_empty() {
        return;
    }
    for (pi, pkt) in pkts.iter_mut().enumerate() {
        let mut si = 0usize;
        pkt.slots.retain(|_| {
            let keep = !locs.contains(&(pi, si));
            si += 1;
            keep
        });
    }
}

fn tattoo(pack: &GamePack, slot: &str, name: &str) -> Option<Vec<StatSlot>> {
    let category = match slot {
        "Helmet Rune #1" => "helmet",
        "Body Armour Rune #1" | "Body Armour Rune #2" => "body_armour",
        "Gloves Rune #1" => "gloves",
        "Boots Rune #1" => "boots",
        _ => return None,
    };
    if pack.socket_grants.get(name)?.first()?.kind != "Rune"
        || pack
            .base_items
            .iter()
            .any(|b| b.name == name && b.id.contains("OlrothsLegacy"))
    {
        return None;
    }
    // The slot supplies an armour category, but there is no item to modify.
    let socket = Augments {
        as_if: Some(category.into()),
        ..Augments::new(vec![name.into()])
    };
    let stats = socket.grants(pack, 0, false, false)?;
    if stats.is_empty()
        || stats
            .keys()
            .any(|id| id.starts_with("local_") || id.starts_with("dummy_"))
    {
        return None;
    }
    Some(
        stats
            .into_iter()
            .map(|(id, (v, _))| global_slot(id, v))
            .collect(),
    )
}

fn apply_chakra_tattoos(
    build: &mut BuildSpec,
    pack: &GamePack,
    issues: &mut Vec<UnsupportedEntry>,
) -> f64 {
    let mut runes = 0.;
    build.rune_slots.sort_unstable();
    for entries in build.rune_slots.chunk_by(|a, b| a.0 == b.0) {
        let (slot, name) = &entries[0];
        let source = format!("passive:rune:{slot}");
        if entries.len() == 1
            && let Some(stats) = tattoo(pack, slot, name)
        {
            build.packets.push_src(source, SourceDomain::Passive, stats);
            runes += 1.;
        } else {
            issues.log0(source, name, "unknown_socket_grants");
        }
    }
    runes
}

// Extract the per-item owner prefix for multi-packet importer and UI sources.
pub(crate) fn packet_item_owner(id: &str) -> Option<&str> {
    if let Some(rest) = id.strip_prefix("import_item_") {
        let (item_id, suffix) = rest.split_once('_')?;
        return (!item_id.is_empty() && !suffix.is_empty())
            .then(|| &id[.."import_item_".len() + item_id.len()]);
    }
    if let Some(rest) = id.strip_prefix("wg_item:") {
        let (idx, after_idx) = rest.split_once(':')?;
        let (inv, suffix) = after_idx.split_once(':')?;
        return (!idx.is_empty() && !inv.is_empty() && !suffix.is_empty())
            .then(|| &id[.."wg_item:".len() + idx.len() + 1 + inv.len()]);
    }
    if id.starts_with("ui_slot:") {
        let owner = id
            .strip_suffix("_rune")
            .or_else(|| id.strip_suffix("_bonded"))
            .unwrap_or(id);
        return (owner.len() > "ui_slot:".len()).then_some(owner);
    }
    None
}

fn item_socket_key(p: &SourcePacket) -> (SlotKind, &str, Option<u8>, Option<&str>) {
    let entity_id = p.provenance.entity_id.as_str();
    let owner = packet_item_owner(&p.instance_id.0).or_else(|| {
        (entity_id.is_empty()
            || (p.provenance.ring.is_none()
                && equipment::item_category(entity_id) == Some(equipment::ItemCategory::Ring)))
        .then_some(p.instance_id.0.as_str())
    });
    (p.domain.slot(), entity_id, p.provenance.ring, owner)
}

fn is_item_or_clipboard(domain: &SourceDomain) -> bool {
    matches!(
        domain,
        SourceDomain::Item { .. } | SourceDomain::Clipboard { .. }
    )
}

fn is_rune_packet_id(id: &str) -> bool {
    id.ends_with("_rune") || id.ends_with(":rune") || id.contains(":rune:")
}

pub(crate) fn is_socketable_slot(slot: SlotKind) -> bool {
    !matches!(
        slot,
        SlotKind::Jewel | SlotKind::Flask | SlotKind::Charm | SlotKind::Unknown
    )
}

// Track items that have socketed or unverified augments so empty-socket items can cleanly
// discard socket-category redirect and scaling control mods while socketed or failed items stay fail-closed.
fn strip_empty_socket_category_packets(build: &mut BuildSpec, pack: &GamePack) {
    let socketed_items: BTreeSet<_> = build
        .packets
        .iter()
        .filter(|p| {
            !p.instance_id.is_squire()
                && (p.provenance.augments.is_some() || is_rune_packet_id(&p.instance_id.0))
        })
        .map(item_socket_key)
        .collect();
    let failed_augment_owners: BTreeSet<&str> = build
        .import_unsupported
        .iter()
        .filter(|u| u.reason == "unverified_socket_grants")
        .filter_map(|u| packet_item_owner(&u.instance_id.0))
        .collect();
    let mut per_item: BTreeMap<_, (EmptySocketControls, Vec<(usize, usize)>)> = BTreeMap::new();
    for (pi, p) in build.packets.iter().enumerate() {
        if p.instance_id.is_squire()
            || !is_item_or_clipboard(&p.domain)
            || !is_socketable_slot(p.domain.slot())
        {
            continue;
        }
        let key = item_socket_key(p);
        if p.slots.iter().any(|s| is_effect_control(&s.stat_id))
            && equipped_base(&build.equipped_bases, pack, key.0, key.1).is_none()
        {
            continue;
        }
        if socketed_items.contains(&key)
            || key
                .3
                .is_some_and(|owner| failed_augment_owners.contains(owner))
        {
            continue;
        }
        let (seen, locs) = per_item.entry(key).or_default();
        seen.collect_packet(pi, &p.slots, locs);
    }
    let mut to_strip: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (_, (seen, locs)) in per_item {
        if !seen.is_valid() || locs.is_empty() {
            continue;
        }
        for (pi, si) in locs {
            to_strip.entry(pi).or_default().push(si);
        }
    }
    if to_strip.is_empty() {
        return;
    }
    let mut drop_packets = Vec::new();
    for (pi, slot_indices) in to_strip {
        let pkt = &mut build.packets[pi];
        build.resolved_slots += slot_indices.len();
        for si in slot_indices.into_iter().rev() {
            pkt.slots.remove(si);
        }
        if pkt.slots.is_empty() {
            drop_packets.push(pi);
        }
    }
    for pi in drop_packets.into_iter().rev() {
        build.packets.remove(pi);
    }
}

fn equipped_base_count(
    equipped_bases: &[(SlotKind, String)],
    pack: &GamePack,
    slot: SlotKind,
    entity_id: &str,
) -> usize {
    let Some(base) = pack.base_item(entity_id) else {
        return 0;
    };
    equipped_bases
        .iter()
        .filter(|(s, id)| id == &base.id && equipment::mod_slot(base, *s) == slot)
        .count()
}

fn equipped_base<'a>(
    equipped_bases: &[(SlotKind, String)],
    pack: &'a GamePack,
    slot: SlotKind,
    entity_id: &str,
) -> Option<&'a BaseItemRecord> {
    (equipped_base_count(equipped_bases, pack, slot, entity_id) > 0)
        .then(|| pack.base_item(entity_id))
        .flatten()
}

fn log_unverified_grants(
    issues: &mut Vec<UnsupportedEntry>,
    instance_id: &str,
    missing: Vec<String>,
) {
    let src = format!("{instance_id}_augments");
    if missing.is_empty() {
        issues.log0(src, "socket_grants", "unverified_socket_grants");
        return;
    }
    for stat_id in missing {
        issues.log0(&src, stat_id, "unverified_socket_grants");
    }
}

/// Physical equipment slot identity for augment deduplication across all source prefixes.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum AugmentSlotKey {
    WeaponMain,
    OffHand,
    BodyArmour,
    Helmet,
    Gloves,
    Boots,
    Amulet,
    Belt,
    Ring(Option<u8>),
    Other(SlotKind, String),
}

fn augment_slot_key(p: &SourcePacket) -> AugmentSlotKey {
    use equipment::ItemCategory as C;
    let slot = p.domain.slot();
    let entity_id = p.provenance.entity_id.as_str();
    match (slot, equipment::item_category(entity_id)) {
        (SlotKind::WeaponMain, _) => AugmentSlotKey::WeaponMain,
        (SlotKind::WeaponOff | SlotKind::Shield | SlotKind::Quiver, _)
        | (SlotKind::Armour, Some(C::Focus))
        | (SlotKind::Jewellery, Some(C::Sceptre)) => AugmentSlotKey::OffHand,
        (SlotKind::Armour, Some(C::BodyArmour)) => AugmentSlotKey::BodyArmour,
        (SlotKind::Armour, Some(C::Helmet)) => AugmentSlotKey::Helmet,
        (SlotKind::Armour, Some(C::Gloves)) => AugmentSlotKey::Gloves,
        (SlotKind::Armour, Some(C::Boots)) => AugmentSlotKey::Boots,
        (SlotKind::Jewellery, Some(C::Amulet)) => AugmentSlotKey::Amulet,
        (SlotKind::Jewellery, Some(C::Ring)) => AugmentSlotKey::Ring(p.provenance.ring),
        (SlotKind::Jewellery, _) if entity_id.contains("/Belts/") => AugmentSlotKey::Belt,
        _ => AugmentSlotKey::Other(slot, entity_id.to_owned()),
    }
}

fn find_duplicate_augment_items(
    packets: &[SourcePacket],
    equipped_bases: &[(SlotKind, String)],
    pack: &GamePack,
) -> BTreeSet<AugmentSlotKey> {
    let mut seen = BTreeSet::new();
    let mut duplicates = BTreeSet::new();
    let mut by_base: BTreeMap<(SlotKind, &str), Vec<AugmentSlotKey>> = BTreeMap::new();
    let mut ring_keys = Vec::new();
    for p in packets {
        if p.instance_id.is_squire() || p.provenance.augments.is_none() {
            continue;
        }
        let key = augment_slot_key(p);
        if !seen.insert(key.clone()) {
            duplicates.insert(key.clone());
        }
        if matches!(key, AugmentSlotKey::Ring(_)) {
            ring_keys.push((p.provenance.ring, key.clone()));
        }
        by_base
            .entry((p.domain.slot(), p.provenance.entity_id.as_str()))
            .or_default()
            .push(key);
    }
    if ring_keys.len() > 1 && ring_keys.iter().any(|(r, _)| !matches!(r, Some(1..=3))) {
        duplicates.extend(ring_keys.into_iter().map(|(_, key)| key));
    }
    for ((slot, entity_id), keys) in by_base {
        let limit = equipped_base_count(equipped_bases, pack, slot, entity_id).max(1);
        if keys.len() > limit {
            duplicates.extend(keys);
        }
    }
    duplicates
}

fn normalize_augment_packet(
    build: &mut BuildSpec,
    idx: usize,
    pack: &GamePack,
    duplicates: &BTreeSet<AugmentSlotKey>,
    issues: &mut Vec<UnsupportedEntry>,
) -> Option<usize> {
    let pkt = &build.packets[idx];
    if pkt.instance_id.is_squire()
        || pkt.provenance.augments.is_none()
        || duplicates.contains(&augment_slot_key(pkt))
    {
        return None;
    }
    let slot = pkt.domain.slot();
    let ring = pkt.provenance.ring;
    let unique = pkt.provenance.unique;
    let entity_id = pkt.provenance.entity_id.as_str();
    let base = equipped_base(&build.equipped_bases, pack, slot, entity_id)?;
    let item_class = base.item_class;
    let rune_id = format!("{}_rune", pkt.instance_id.0);
    let rune_idx = build.packets.iter().position(|p| {
        !p.instance_id.is_squire()
            && p.provenance.augments.is_none()
            && p.instance_id.0 == rune_id
            && p.domain.slot() == slot
            && p.provenance.entity_id == entity_id
            && p.provenance.ring == ring
    });
    let aug = build.packets[idx].provenance.augments.take().unwrap();
    let had_rune_slots = rune_idx.is_some_and(|ri| !build.packets[ri].slots.is_empty());
    let base_check = Some((base, unique));
    let norm = match rune_idx {
        Some(ri) => {
            let [owner, rune] = build.packets.get_disjoint_mut([idx, ri]).unwrap();
            aug.normalize_packets(
                std::slice::from_mut(owner),
                Some(std::slice::from_mut(rune)),
                item_class,
                base_check,
                pack,
            )
        }
        None => aug.normalize_packets(
            std::slice::from_mut(&mut build.packets[idx]),
            None,
            item_class,
            base_check,
            pack,
        ),
    };
    match norm {
        Ok((normalized, consumed)) => {
            build.packets[idx].provenance.augments = Some(normalized);
            build.resolved_slots += consumed;
            rune_idx.filter(|&ri| had_rune_slots && build.packets[ri].slots.is_empty())
        }
        Err(missing) => {
            log_unverified_grants(issues, &build.packets[idx].instance_id.0, missing);
            build.packets[idx].slots.is_empty().then_some(idx)
        }
    }
}

// Normalize any unnormalized augment packets (e.g. Web `ui_slot:*` / `Clipboard` / What-If).
fn normalize_augment_packets(
    build: &mut BuildSpec,
    pack: &GamePack,
    duplicates: &BTreeSet<AugmentSlotKey>,
    issues: &mut Vec<UnsupportedEntry>,
) {
    let mut drop_packets: Vec<usize> = (0..build.packets.len())
        .filter_map(|idx| normalize_augment_packet(build, idx, pack, duplicates, issues))
        .collect();
    drop_packets.sort_unstable();
    drop_packets.dedup();
    for idx in drop_packets.into_iter().rev() {
        build.packets.remove(idx);
    }
}

pub(crate) fn is_skill_gem_name(pack: &GamePack, name: &str) -> bool {
    !pack.socket_grants.contains_key(name)
        && pack
            .base_items
            .iter()
            .any(|b| b.name == name && (b.id.contains("/Gems/") || b.id.contains("/Gem/")))
}

fn has_rune_sibling(packets: &[SourcePacket], idx: usize) -> bool {
    let pkt = &packets[idx];
    let rune_id = format!("{}_rune", pkt.instance_id.0);
    packets.iter().any(|p| {
        !p.instance_id.is_squire()
            && p.provenance.augments.is_none()
            && p.instance_id.0 == rune_id
            && p.domain.slot() == pkt.domain.slot()
            && p.provenance.entity_id == pkt.provenance.entity_id
            && p.provenance.ring == pkt.provenance.ring
            && !p.slots.is_empty()
    })
}

// Strip non-augment skill gem names from `provenance.augments` before empty-socket and
// Bonded/Fox-Idol resolution so direct `BuildSpec`/JSON callers match importer behavior.
fn strip_skill_gem_augments(build: &mut BuildSpec, pack: &GamePack) {
    let mut drop_empty = Vec::new();
    for idx in 0..build.packets.len() {
        if build.packets[idx].instance_id.is_squire()
            || build.packets[idx].provenance.augments.is_none()
        {
            continue;
        }
        let has_rune = has_rune_sibling(&build.packets, idx);
        let pkt = &mut build.packets[idx];
        let Some(aug) = pkt.provenance.augments.as_deref_mut() else {
            continue;
        };
        aug.strip_skill_gems(pack);
        if aug.is_empty_unconfigured() && !has_rune {
            pkt.provenance.augments = None;
            if pkt.slots.is_empty() {
                drop_empty.push(idx);
            }
        }
    }
    for idx in drop_empty.into_iter().rev() {
        build.packets.remove(idx);
    }
}

fn count_socket_augments(
    names: &[String],
    instance_id: &str,
    pack: &GamePack,
    bonded: bool,
    issues: &mut Vec<UnsupportedEntry>,
) -> (f64, f64, f64) {
    let (mut runes, mut idols, mut non_idols) = (0., 0., 0.);
    for name in names {
        let kind = pack
            .socket_grants
            .get(name)
            .and_then(|v| v.first())
            .map(|g| g.kind.as_str());
        match kind {
            Some("Rune") => {
                runes += 1.;
                non_idols += 1.;
            }
            Some("SoulCore" | "AbyssalEye" | "CongealedMist") => non_idols += 1.,
            Some("Idol") => idols += 1.,
            // A code can list a skill gem in a socket. It is not an augment.
            None if !bonded && !is_skill_gem_name(pack, name) => {
                issues.log0(instance_id, name, "unknown_socket_grants");
            }
            _ => {}
        }
    }
    (runes, idols, non_idols)
}

fn emit_bonded_packet(
    p: &mut SourcePacket,
    stats: BTreeMap<&str, (f64, f64)>,
    bonded_out: &mut Vec<SourcePacket>,
) {
    let slots: Vec<_> = stats
        .into_iter()
        .map(|(id, (_, v))| global_slot(id, v))
        .collect();
    if slots.is_empty() {
        return;
    }
    // Keep socketed Bonded grants out of `mod_tags: None` native item packets so
    // Affinity tag inference never mistakes augment stats for item modifiers.
    if p.provenance.mod_tags.is_some() {
        p.slots.extend(slots);
        return;
    }
    bonded_out.push(SourcePacket {
        instance_id: SourceInstanceId(format!("{}_bonded", p.instance_id.0)),
        domain: p.domain.clone(),
        slots,
        provenance: Provenance {
            entity_id: p.provenance.entity_id.clone(),
            unique: p.provenance.unique,
            ring: p.provenance.ring,
            mod_tags: Some("".into()),
            ..Default::default()
        },
    });
}

// The native text says "per Socket filled", including Idols. Resolve the local
// roll against its own item's verified augments before ordinary stat binding.
fn per_filled_socket(id: &str) -> Option<&str> {
    let stat = id
        .strip_prefix("local_")?
        .strip_suffix("_per_rune_or_soul_core")?;
    Some(match stat {
        "all_attributes_+" => "additional_all_attributes",
        "base_life_regeneration_rate_per_minute_+" => "base_life_regeneration_rate_per_minute",
        "base_maximum_life_+" => "base_maximum_life",
        "base_maximum_mana_+" => "base_maximum_mana",
        "item_found_rarity_+%" => "base_item_found_rarity_+%",
        "resist_all_elements_+%" => "base_resist_all_elements_%",
        "spirit_+" => "base_spirit_from_equipment",
        "all_attributes_+%"
        | "base_chaos_damage_resistance_%"
        | "base_self_critical_strike_multiplier_-%"
        | "global_armour_evasion_energy_shield_+%"
        | "maximum_life_+%"
        | "maximum_mana_+%"
        | "stun_threshold_+" => stat,
        _ => return None,
    })
}

pub(crate) fn resolve_filled_sockets(build: &mut BuildSpec, pack: &GamePack) {
    // Imports may store the socket list and the explicit rolls in separate packets.
    let mut owners = BTreeMap::new();
    for (idx, p) in build.packets.iter().enumerate() {
        if is_item_or_clipboard(&p.domain)
            && !p.instance_id.is_squire()
            && p.slots
                .iter()
                .any(|s| s.is_local && per_filled_socket(&s.stat_id).is_some())
        {
            owners
                .entry(item_socket_key(p))
                .or_insert_with(Vec::new)
                .push(idx);
        }
    }
    let mut changes = Vec::new();
    if !owners.is_empty() {
        let duplicates = find_duplicate_augment_items(&build.packets, &build.equipped_bases, pack);
        for p in &build.packets {
            let Some(sockets) = &p.provenance.augments else {
                continue;
            };
            if p.instance_id.is_squire()
                || !is_item_or_clipboard(&p.domain)
                || duplicates.contains(&augment_slot_key(p))
            {
                continue;
            }
            let key = item_socket_key(p);
            let Some(indices) = owners.get(&key) else {
                continue;
            };
            let Some(base) = equipped_base(&build.equipped_bases, pack, key.0, key.1) else {
                continue;
            };
            if !sockets.names.is_empty()
                && sockets
                    .grants(pack, base.item_class, false, false)
                    .is_some()
            {
                changes.extend(indices.iter().map(|&idx| (idx, sockets.names.len())));
            }
        }
    }
    for (idx, count) in changes {
        for slot in &mut build.packets[idx].slots {
            if slot.is_local
                && let Some(stat) = per_filled_socket(&slot.stat_id)
            {
                *slot = global_slot(stat, slot.value * count as f64);
            }
        }
    }
    // Drop empty augment marker packets once grants and counts are applied.
    build
        .packets
        .retain(|p| !(p.slots.is_empty() && p.provenance.augments.is_some()));
}

fn apply_item_augments(
    build: &mut BuildSpec,
    pack: &GamePack,
    bonded: bool,
    issues: &mut Vec<UnsupportedEntry>,
) -> (f64, f64, f64) {
    let duplicates = find_duplicate_augment_items(&build.packets, &build.equipped_bases, pack);
    normalize_augment_packets(build, pack, &duplicates, issues);
    let (mut runes, mut idols, mut non_idols) = (0., 0., 0.);
    let mut bonded_out = Vec::new();
    let mut reported_duplicates = BTreeSet::new();
    for p in &mut build.packets {
        let Some(sockets) = p.provenance.augments.as_ref() else {
            continue;
        };
        if p.instance_id.is_squire() {
            continue;
        }
        let key = augment_slot_key(p);
        if duplicates.contains(&key) {
            if reported_duplicates.insert(key) {
                log_unverified_grants(issues, &p.instance_id.0, Vec::new());
            }
            continue;
        }
        let Some(base) = equipped_base(
            &build.equipped_bases,
            pack,
            p.domain.slot(),
            &p.provenance.entity_id,
        ) else {
            issues.log0(
                &p.instance_id.0,
                &p.provenance.entity_id,
                "orphan_socket_grants",
            );
            continue;
        };
        if !sockets.base_allows_redirects(pack, base, p.provenance.unique) {
            log_unverified_grants(issues, &p.instance_id.0, Vec::new());
            continue;
        }
        let (r, i, n) =
            count_socket_augments(&sockets.names, &p.instance_id.0, pack, bonded, issues);
        runes += r;
        idols += i;
        non_idols += n;
        if sockets.idol_bonded && !sockets.has_valid_idol_bonded(pack, base.item_class) {
            issues.log0(&p.instance_id.0, NON_FOX_IDOLS, "unverified_socket_grants");
            continue;
        }
        let (missing_label, result, resolved) = if bonded {
            (
                BONDED,
                sockets.grants(pack, base.item_class, true, false),
                usize::from(sockets.idol_bonded),
            )
        } else if sockets.idol_bonded {
            (
                NON_FOX_IDOLS,
                sockets.grants(pack, base.item_class, true, true),
                1,
            )
        } else {
            continue;
        };
        match result {
            Some(stats) => {
                emit_bonded_packet(p, stats, &mut bonded_out);
                build.resolved_slots += resolved;
            }
            None => issues.log0(&p.instance_id.0, missing_label, "unknown_socket_grants"),
        }
    }
    build.packets.extend(bonded_out);
    (runes, idols, non_idols)
}

// Socket grants follow the current passive allocation, including temporary planner patches.
// Resolve them before gem levels and equipment multipliers.
pub(crate) fn apply(build: &mut BuildSpec, pack: &GamePack, issues: &mut Vec<UnsupportedEntry>) {
    use crate::ScenarioVar::{SocketedIdols, SocketedRunes};
    let mut unlock = |id| {
        let (sum, n) = strip_stat_sum(&mut build.packets, id);
        build.resolved_slots += n;
        sum > 0.
    };
    let unlocked_bonded = unlock(BONDED);
    if unlocked_bonded {
        build.scenario.conditions.insert(ConditionKey::Bonded);
    }
    let bonded = unlocked_bonded || build.scenario.conditions.contains(&ConditionKey::Bonded);
    let mut runes = if unlock("enable_chakras") {
        apply_chakra_tattoos(build, pack, issues)
    } else {
        0.
    };
    strip_skill_gem_augments(build, pack);
    strip_empty_socket_category_packets(build, pack);
    let (item_runes, idols, non_idols) = apply_item_augments(build, pack, bonded, issues);
    runes += item_runes;
    for (var, n) in [
        (SocketedRunes, runes),
        (SocketedIdols, idols),
        (crate::ScenarioVar::SocketedNonIdolAugments, non_idols),
    ] {
        build.scenario.vars.entry(var).or_insert(n);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slot_item_packet(
        slot: SlotKind,
        id: &str,
        entity_id: &str,
        stats: &[(&str, f64)],
    ) -> SourcePacket {
        SourcePacket {
            instance_id: SourceInstanceId(id.into()),
            domain: SourceDomain::Item {
                slot,
                is_local_section: false,
            },
            slots: stats
                .iter()
                .map(|&(stat_id, value)| StatSlot {
                    stat_id: stat_id.into(),
                    value,
                    is_local: true,
                })
                .collect(),
            provenance: Provenance {
                entity_id: entity_id.into(),
                ..Default::default()
            },
        }
    }

    fn item_packet(id: &str, entity_id: &str, stats: &[(&str, f64)]) -> SourcePacket {
        slot_item_packet(SlotKind::Armour, id, entity_id, stats)
    }

    #[test]
    fn empty_socket_category_strip_is_fail_closed_for_duplicates_and_bad_values() {
        let pack = fox_test_pack();
        const CHEST: &str = "Metadata/Items/Armours/BodyArmours/FourBodyInt1";
        const HELM: &str = "Metadata/Items/Armours/Helmets/FourHelmetInt1";
        const RING: &str = "Metadata/Items/Rings/FourRing1";
        const AS_IF_GLOVES: &str = "local_item_benefit_socketable_as_if_gloves";
        const AS_IF_BOOTS: &str = "local_item_benefit_socketable_as_if_boots";
        const SC_GLOVES: &str = "local_soul_core_gain_benefits_from_gloves_as_well";
        const SC_BOOTS: &str = "local_soul_core_gain_benefits_from_boots_as_well";

        // Single valid as_if + single valid soul_core_as_well on one item strip cleanly.
        let mut ok = BuildSpec {
            packets: vec![
                item_packet("chest", CHEST, &[(AS_IF_GLOVES, 1.), (SC_BOOTS, 1.)]),
                item_packet("helm", HELM, &[(AS_IF_BOOTS, 1.)]),
                item_packet("marker", HELM, &[]),
            ],
            ..Default::default()
        };
        strip_empty_socket_category_packets(&mut ok, &pack);
        assert_eq!(ok.resolved_slots, 3);
        assert_eq!(ok.packets.len(), 1);
        assert_eq!(ok.packets[0].instance_id.0, "marker");

        // Distinct items with empty entity_id, distinct importer/UI owners, and unnumbered
        // same-base or empty-entity_id rings stay isolated and each strip cleanly.
        for packets in [
            vec![
                item_packet("import_item_1_0_1", "", &[(AS_IF_GLOVES, 1.)]),
                item_packet("import_item_2_0_2", "", &[(AS_IF_BOOTS, 1.)]),
            ],
            vec![
                item_packet("helm", "", &[(AS_IF_GLOVES, 1.)]),
                item_packet("chest", "", &[(AS_IF_BOOTS, 1.)]),
            ],
            vec![
                item_packet("wg_item:0:BodyArmour:local", "", &[(AS_IF_GLOVES, 1.)]),
                item_packet("wg_item:1:Helm:local", "", &[(AS_IF_BOOTS, 1.)]),
            ],
            vec![
                item_packet("ui_slot:arm1", CHEST, &[(AS_IF_GLOVES, 1.)]),
                item_packet("ui_slot:arm2", CHEST, &[(AS_IF_BOOTS, 1.)]),
            ],
            vec![
                slot_item_packet(SlotKind::Jewellery, "ring1", RING, &[(AS_IF_GLOVES, 1.)]),
                slot_item_packet(SlotKind::Jewellery, "ring2", RING, &[(AS_IF_BOOTS, 1.)]),
            ],
            vec![
                slot_item_packet(SlotKind::Jewellery, "ring1", "", &[(AS_IF_GLOVES, 1.)]),
                slot_item_packet(SlotKind::Jewellery, "ring2", "", &[(AS_IF_BOOTS, 1.)]),
            ],
        ] {
            let mut isolated = BuildSpec {
                packets,
                ..Default::default()
            };
            strip_empty_socket_category_packets(&mut isolated, &pack);
            assert_eq!(isolated.resolved_slots, 2);
            assert!(isolated.packets.is_empty());
        }

        // Socketed importer owner protects its sibling packets without blocking other items.
        let mut aug_marker = item_packet("import_item_1_augments", "", &[]);
        aug_marker.provenance.augments = Some(Box::new(Augments::new(vec!["Iron Rune".into()])));
        let mut mixed = BuildSpec {
            packets: vec![
                item_packet("import_item_1_0_1", "", &[(AS_IF_GLOVES, 1.)]),
                aug_marker,
                item_packet("import_item_2_0_2", "", &[(AS_IF_BOOTS, 1.)]),
            ],
            ..Default::default()
        };
        strip_empty_socket_category_packets(&mut mixed, &pack);
        assert_eq!(mixed.resolved_slots, 1);
        assert_eq!(mixed.packets.len(), 2);
        assert_eq!(mixed.packets[0].instance_id.0, "import_item_1_0_1");
        assert_eq!(mixed.packets[0].slots.len(), 1);

        // Duplicate as_if across two packets of the same item (synthetic or importer/UI owner),
        // duplicate soul_core_as_well, non-unit value, and unknown suffix all remain fail-closed
        // without stripping valid siblings.
        for (packets, expected_slots) in [
            (
                vec![
                    item_packet("p1", CHEST, &[(AS_IF_GLOVES, 1.)]),
                    item_packet("p2", CHEST, &[(AS_IF_BOOTS, 1.)]),
                ],
                2usize,
            ),
            (
                vec![
                    item_packet("import_item_1_0_1", "", &[(AS_IF_GLOVES, 1.)]),
                    item_packet("import_item_1_1_2", "", &[(AS_IF_BOOTS, 1.)]),
                ],
                2,
            ),
            (
                vec![
                    item_packet("wg_item:0:BodyArmour:local", "", &[(AS_IF_GLOVES, 1.)]),
                    item_packet("wg_item:0:BodyArmour:global", "", &[(AS_IF_BOOTS, 1.)]),
                ],
                2,
            ),
            (
                vec![
                    item_packet("ui_slot:arm1", CHEST, &[(AS_IF_GLOVES, 1.)]),
                    item_packet("ui_slot:arm1_rune", CHEST, &[(AS_IF_BOOTS, 1.)]),
                ],
                2,
            ),
            (
                vec![
                    item_packet("ui_slot:arm1", CHEST, &[(AS_IF_GLOVES, 1.)]),
                    item_packet("ui_slot:arm1_bonded", CHEST, &[(AS_IF_BOOTS, 1.)]),
                ],
                2,
            ),
            (
                vec![item_packet("p1", CHEST, &[(SC_GLOVES, 1.), (SC_BOOTS, 1.)])],
                2,
            ),
            (
                vec![item_packet(
                    "p1",
                    CHEST,
                    &[(AS_IF_GLOVES, 1.), (SC_BOOTS, 2.)],
                )],
                2,
            ),
            (
                vec![item_packet(
                    "p1",
                    CHEST,
                    &[
                        (AS_IF_GLOVES, 1.),
                        ("local_item_benefit_socketable_as_if_ring", 1.),
                    ],
                )],
                2,
            ),
        ] {
            let mut bad = BuildSpec {
                packets,
                ..Default::default()
            };
            strip_empty_socket_category_packets(&mut bad, &pack);
            assert_eq!(bad.resolved_slots, 0);
            let remaining: usize = bad.packets.iter().map(|p| p.slots.len()).sum();
            assert_eq!(remaining, expected_slots);
        }
    }

    fn fox_test_pack() -> GamePack {
        use crate::pack::{BaseItemRecord, ModRecord, ModStatRange, PackMeta, SocketGrant};
        let mut socket_grants = BTreeMap::new();
        socket_grants.insert(
            "Fox Idol".to_owned(),
            vec![
                SocketGrant {
                    kind: "Idol".to_owned(),
                    category: "body_armour".to_owned(),
                    classes: vec![24],
                    effect_stat: None,
                    stats: vec![(NON_FOX_IDOLS.to_owned(), 1, true)],
                    bonded: vec![("all_skill_gem_quality_+".to_owned(), 5, true)],
                },
                SocketGrant {
                    kind: "Idol".to_owned(),
                    category: "sceptre".to_owned(),
                    classes: vec![32],
                    effect_stat: None,
                    stats: vec![("presence_area_+%".to_owned(), 50, true)],
                    bonded: vec![("minion_skill_area_of_effect_+%".to_owned(), 30, true)],
                },
            ],
        );
        socket_grants.insert(
            "Hawk Idol".to_owned(),
            vec![SocketGrant {
                kind: "Idol".to_owned(),
                category: "body_armour".to_owned(),
                classes: vec![24],
                effect_stat: None,
                stats: vec![("deflection_rating_+%".to_owned(), 10, true)],
                bonded: vec![("base_cold_damage_resistance_%".to_owned(), 12, true)],
            }],
        );
        socket_grants.insert(
            "Soul Core of Azcapa".to_owned(),
            vec![SocketGrant {
                kind: "SoulCore".to_owned(),
                category: "gloves".to_owned(),
                classes: vec![22],
                effect_stat: None,
                stats: vec![("gold_dropped_+%".to_owned(), 10, true)],
                bonded: vec![],
            }],
        );
        socket_grants.insert(
            "Adept Rune".to_owned(),
            vec![
                SocketGrant {
                    kind: "Rune".to_owned(),
                    category: "all".to_owned(),
                    classes: vec![],
                    effect_stat: None,
                    stats: vec![("additional_dexterity".to_owned(), 9, true)],
                    bonded: vec![],
                },
                SocketGrant {
                    kind: "Rune".to_owned(),
                    category: "martial_weapon".to_owned(),
                    classes: vec![9],
                    effect_stat: None,
                    stats: vec![],
                    bonded: vec![("attack_minimum_added_physical_damage".to_owned(), 6, true)],
                },
                SocketGrant {
                    kind: "Rune".to_owned(),
                    category: "armour".to_owned(),
                    classes: vec![26, 81],
                    effect_stat: None,
                    stats: vec![],
                    bonded: vec![("base_maximum_life".to_owned(), 20, true)],
                },
            ],
        );
        socket_grants.insert(
            "Desert Rune".to_owned(),
            vec![SocketGrant {
                kind: "Rune".to_owned(),
                category: "helmet".to_owned(),
                classes: vec![25],
                effect_stat: None,
                stats: vec![("base_fire_damage_resistance_%".to_owned(), 12, true)],
                bonded: vec![],
            }],
        );
        GamePack {
            meta: PackMeta {
                schema_version: crate::PACK_SCHEMA_VERSION,
                game_patch: "test".to_owned(),
                realm: "international".to_owned(),
                facts_sha256: "0".repeat(64),
            },
            base_items: vec![
                BaseItemRecord {
                    id: "Metadata/Items/Amulets/FourAmuletB2".to_owned(),
                    name: "Corona Amulet".to_owned(),
                    item_class: 4,
                    drop_level: 40,
                    req_str: 0,
                    weapon: None,
                    armour: None,
                    flask: None,
                    implicit_mods: vec!["AmuletImplicitHelmetSocket1".to_owned()],
                },
                BaseItemRecord {
                    id: "Metadata/Items/Armours/BodyArmours/FourBodyInt3Endgame".to_owned(),
                    name: "Vile Robe".to_owned(),
                    item_class: 24,
                    drop_level: 78,
                    req_str: 0,
                    weapon: None,
                    armour: None,
                    flask: None,
                    implicit_mods: vec![],
                },
                BaseItemRecord {
                    id: "Metadata/Items/Armours/BodyArmours/FourBodyStrDexInt2".to_owned(),
                    name: "Sacrificial Regalia".to_owned(),
                    item_class: 24,
                    drop_level: 78,
                    req_str: 0,
                    weapon: None,
                    armour: None,
                    flask: None,
                    implicit_mods: vec![],
                },
                BaseItemRecord {
                    id: "Metadata/Items/Armours/Focii/FourFocus1".to_owned(),
                    name: "Twig Focus".to_owned(),
                    item_class: 81,
                    drop_level: 1,
                    req_str: 0,
                    weapon: None,
                    armour: None,
                    flask: None,
                    implicit_mods: vec![],
                },
                BaseItemRecord {
                    id: "Metadata/Items/Armours/Helmets/FourHelmetStrDex7".to_owned(),
                    name: "Decorated Helm".to_owned(),
                    item_class: 25,
                    drop_level: 65,
                    req_str: 0,
                    weapon: None,
                    armour: None,
                    flask: None,
                    implicit_mods: vec![],
                },
                BaseItemRecord {
                    id: "Metadata/Items/Armours/Shields/FourShieldStr1".to_owned(),
                    name: "Splintered Tower Shield".to_owned(),
                    item_class: 26,
                    drop_level: 1,
                    req_str: 0,
                    weapon: None,
                    armour: None,
                    flask: None,
                    implicit_mods: vec![],
                },
                BaseItemRecord {
                    id: "Metadata/Items/Weapons/OneHandWeapons/OneHandSwords/FourOneHandSword1"
                        .to_owned(),
                    name: "Shortsword".to_owned(),
                    item_class: 9,
                    drop_level: 1,
                    req_str: 0,
                    weapon: None,
                    armour: None,
                    flask: None,
                    implicit_mods: vec![],
                },
                BaseItemRecord {
                    id: "Metadata/Items/Weapons/OneHandWeapons/Sceptres/FourSceptre1".to_owned(),
                    name: "Omen Sceptre".to_owned(),
                    item_class: 32,
                    drop_level: 78,
                    req_str: 0,
                    weapon: None,
                    armour: None,
                    flask: None,
                    implicit_mods: vec![],
                },
            ],
            socket_grants,
            stats: vec![],
            mods: vec![ModRecord {
                id: "AmuletImplicitHelmetSocket1".to_owned(),
                domain: 1,
                generation_type: 3,
                level: 50,
                stats: vec![ModStatRange {
                    stat_id: "local_item_benefit_socketable_as_if_helmet".to_owned(),
                    min: 1,
                    max: 1,
                    is_local: true,
                }],
            }],
            csd: vec![],
            skill_sets: vec![],
            passives: vec![],
            skill_levels: vec![],
            monster_levels: vec![],
            monster_varieties: vec![],
            minion_level_scaling: vec![],
            class_overrides: Default::default(),
            buff_templates: Default::default(),
            legacies: Default::default(),
            affinities: Default::default(),
            jewel_slots: vec![],
            jewel_radii: Default::default(),
            constants: Default::default(),
            gem_effects: Default::default(),
            specific_gems: Default::default(),
            passive_skills: Default::default(),
        }
    }

    #[test]
    fn fox_idol_authorization_blocks_forged_idol_bonded_and_duplicate_markers() {
        const ROBE: &str = "Metadata/Items/Armours/BodyArmours/FourBodyInt3Endgame";
        const SCEPTRE: &str = "Metadata/Items/Weapons/OneHandWeapons/Sceptres/FourSceptre1";
        let pack = fox_test_pack();

        // 1. Forged `idol_bonded: true` on Hawk Idol only (no Fox Idol) fails closed and never grants ColdRes.
        let mut forged = item_packet("robe", ROBE, &[("deflection_rating_+%", 10.)]);
        forged.provenance.augments = Some(Box::new(Augments {
            names: vec!["Hawk Idol".into()],
            idol_bonded: true,
            ..Default::default()
        }));
        let mut build = BuildSpec {
            equipped_bases: vec![(SlotKind::Armour, ROBE.into())],
            packets: vec![forged],
            ..Default::default()
        };
        let mut issues = Vec::new();
        apply(&mut build, &pack, &mut issues);
        assert!(
            issues
                .iter()
                .any(|u| u.reason == "unverified_socket_grants" && u.stat_id == NON_FOX_IDOLS),
            "{issues:?}"
        );
        assert!(
            !build
                .packets
                .iter()
                .flat_map(|p| &p.slots)
                .any(|s| s.stat_id == "base_cold_damage_resistance_%")
        );

        // 2. Fox Idol on a Sceptre (class 32) does not authorize NON_FOX_IDOLS.
        let mut sceptre_forged = slot_item_packet(SlotKind::WeaponMain, "sceptre", SCEPTRE, &[]);
        sceptre_forged.provenance.augments = Some(Box::new(Augments {
            names: vec!["Fox Idol".into()],
            idol_bonded: true,
            ..Default::default()
        }));
        let mut sceptre_build = BuildSpec {
            equipped_bases: vec![(SlotKind::WeaponMain, SCEPTRE.into())],
            packets: vec![sceptre_forged],
            ..Default::default()
        };
        let mut sceptre_issues = Vec::new();
        apply(&mut sceptre_build, &pack, &mut sceptre_issues);
        assert!(
            sceptre_issues
                .iter()
                .any(|u| u.reason == "unverified_socket_grants"),
            "{sceptre_issues:?}"
        );

        // 3. No-control-stat fast path rejects 2x NON_FOX_IDOLS for 1x Fox Idol in both row and packet paths.
        let marker_row = |idx| {
            (
                idx,
                LineDecode::Resolved(crate::DecodeCandidate {
                    source_locale: Some(crate::LocaleCode::En),
                    template: "Other Idols".into(),
                    stat_ids: vec![NON_FOX_IDOLS.into()],
                    slots: vec![StatSlot {
                        stat_id: NON_FOX_IDOLS.into(),
                        value: 1.,
                        is_local: true,
                    }],
                    any_local: true,
                    source_lines: None,
                }),
            )
        };
        let mut dup_rows = vec![marker_row(0), marker_row(1)];
        assert!(
            Augments::new(vec!["Fox Idol".into()])
                .normalize(&mut dup_rows, 2, 24, None, &pack)
                .is_err()
        );
        let mut dup_pkts = vec![item_packet(
            "robe",
            ROBE,
            &[(NON_FOX_IDOLS, 1.), (NON_FOX_IDOLS, 1.)],
        )];
        assert!(
            Augments::new(vec!["Fox Idol".into()])
                .normalize_packets(&mut dup_pkts, None, 24, None, &pack)
                .is_err()
        );

        // 4. 2x Fox Idol accepts 2x NON_FOX_IDOLS without control stats, and rejects 3x.
        let mut two_rows = vec![marker_row(0), marker_row(1)];
        let norm_rows = Augments::new(vec!["Fox Idol".into(), "Fox Idol".into()])
            .normalize(&mut two_rows, 2, 24, None, &pack)
            .unwrap();
        assert!(norm_rows.idol_bonded);
        let mut three_pkts = vec![item_packet(
            "robe",
            ROBE,
            &[
                (NON_FOX_IDOLS, 1.),
                (NON_FOX_IDOLS, 1.),
                (NON_FOX_IDOLS, 1.),
            ],
        )];
        assert!(
            Augments::new(vec!["Fox Idol".into(), "Fox Idol".into()])
                .normalize_packets(&mut three_pkts, None, 24, None, &pack)
                .is_err()
        );

        // 5. Already-normalized round-trip (idol_bonded: true, 0 NON_FOX_IDOLS slots left)
        //    with a valid Fox Idol + Hawk Idol passes and grants Hawk Idol's +12% ColdRes.
        let mut roundtrip = item_packet("robe", ROBE, &[("deflection_rating_+%", 10.)]);
        roundtrip.provenance.augments = Some(Box::new(Augments {
            names: vec!["Fox Idol".into(), "Hawk Idol".into()],
            idol_bonded: true,
            ..Default::default()
        }));
        let mut rt_build = BuildSpec {
            equipped_bases: vec![(SlotKind::Armour, ROBE.into())],
            packets: vec![roundtrip],
            ..Default::default()
        };
        let mut rt_issues = Vec::new();
        apply(&mut rt_build, &pack, &mut rt_issues);
        assert!(rt_issues.is_empty(), "{rt_issues:?}");
        assert!(
            rt_build
                .packets
                .iter()
                .flat_map(|p| &p.slots)
                .any(|s| s.stat_id == "base_cold_damage_resistance_%" && s.value == 12.)
        );

        // 6. Duplicate normalized `provenance.augments` across `ui_slot:bodyarmour` and
        //    `ui_slot:bodyarmour_rune` of the same item fails closed (never doubles ColdRes or SocketedIdols).
        let fox_hawk = Augments {
            names: vec!["Fox Idol".into(), "Hawk Idol".into()],
            idol_bonded: true,
            ..Default::default()
        };
        let mut ui_owner = item_packet("ui_slot:bodyarmour", ROBE, &[]);
        ui_owner.provenance.augments = Some(Box::new(fox_hawk.clone()));
        let mut ui_rune = item_packet(
            "ui_slot:bodyarmour_rune",
            ROBE,
            &[("deflection_rating_+%", 10.)],
        );
        ui_rune.provenance.augments = Some(Box::new(fox_hawk.clone()));
        let mut dup_aug_build = BuildSpec {
            equipped_bases: vec![(SlotKind::Armour, ROBE.into())],
            packets: vec![ui_owner, ui_rune],
            ..Default::default()
        };
        let mut dup_aug_issues = Vec::new();
        apply(&mut dup_aug_build, &pack, &mut dup_aug_issues);
        assert!(
            dup_aug_issues
                .iter()
                .any(|u| u.reason == "unverified_socket_grants"),
            "{dup_aug_issues:?}"
        );
        assert!(
            !dup_aug_build
                .packets
                .iter()
                .flat_map(|p| &p.slots)
                .any(|s| s.stat_id == "base_cold_damage_resistance_%")
        );
        assert_eq!(
            dup_aug_build.scenario.vars[&crate::ScenarioVar::SocketedIdols],
            0.
        );

        // 7. Forged `as_if: Some("body_armour")` on a Sceptre (and forged `soul_core_as_well` on Vile Robe)
        //    fails closed, while Bringer of Rain (`Decorated Helm`) and Atziri's Splendour (`Sacrificial Regalia`) pass.
        let mut sceptre_as_if = slot_item_packet(SlotKind::WeaponMain, "sceptre", SCEPTRE, &[]);
        sceptre_as_if.provenance.augments = Some(Box::new(Augments {
            as_if: Some("body_armour".into()),
            ..fox_hawk.clone()
        }));
        let mut sceptre_as_if_build = BuildSpec {
            equipped_bases: vec![(SlotKind::WeaponMain, SCEPTRE.into())],
            packets: vec![sceptre_as_if],
            ..Default::default()
        };
        let mut sceptre_as_if_issues = Vec::new();
        apply(&mut sceptre_as_if_build, &pack, &mut sceptre_as_if_issues);
        assert!(
            sceptre_as_if_issues
                .iter()
                .any(|u| u.reason == "unverified_socket_grants"),
            "{sceptre_as_if_issues:?}"
        );
        assert!(
            !sceptre_as_if_build
                .packets
                .iter()
                .flat_map(|p| &p.slots)
                .any(|s| s.stat_id == "base_cold_damage_resistance_%")
        );

        let mut robe_sc = item_packet("robe_sc", ROBE, &[("gold_dropped_+%", 10.)]);
        robe_sc.provenance.augments = Some(Box::new(Augments {
            names: vec!["Soul Core of Azcapa".into()],
            soul_core_as_well: Some("gloves".into()),
            ..Default::default()
        }));
        let mut robe_sc_build = BuildSpec {
            equipped_bases: vec![(SlotKind::Armour, ROBE.into())],
            packets: vec![robe_sc],
            ..Default::default()
        };
        let mut robe_sc_issues = Vec::new();
        apply(&mut robe_sc_build, &pack, &mut robe_sc_issues);
        assert!(
            robe_sc_issues
                .iter()
                .any(|u| u.reason == "unverified_socket_grants"),
            "{robe_sc_issues:?}"
        );

        // Unnormalized Vile Robe carrying `local_soul_core_gain_benefits_from_gloves_as_well` +
        // `local_socketed_items_effect_+%` + `Soul Core of Azcapa` fails closed BEFORE mutating
        // rune values or stripping control slots (both single-packet and split UI packets).
        const SC_GLOVES: &str = "local_soul_core_gain_benefits_from_gloves_as_well";
        let mut robe_raw = item_packet(
            "robe_raw",
            ROBE,
            &[(SC_GLOVES, 1.), (SCALE, 100.), ("gold_dropped_+%", 10.)],
        );
        robe_raw.provenance.augments =
            Some(Box::new(Augments::new(vec!["Soul Core of Azcapa".into()])));
        let mut robe_raw_build = BuildSpec {
            equipped_bases: vec![(SlotKind::Armour, ROBE.into())],
            packets: vec![robe_raw],
            ..Default::default()
        };
        let mut robe_raw_issues = Vec::new();
        apply(&mut robe_raw_build, &pack, &mut robe_raw_issues);
        assert!(
            robe_raw_issues
                .iter()
                .any(|u| u.reason == "unverified_socket_grants"),
            "{robe_raw_issues:?}"
        );
        assert_eq!(robe_raw_build.resolved_slots, 0);
        assert_eq!(robe_raw_build.packets[0].slots.len(), 3);
        assert!(
            robe_raw_build.packets[0]
                .slots
                .iter()
                .any(|s| s.stat_id == "gold_dropped_+%" && s.value == 10.)
        );

        let mut ui_robe = item_packet("ui_slot:robe", ROBE, &[(SC_GLOVES, 1.), (SCALE, 100.)]);
        ui_robe.provenance.augments =
            Some(Box::new(Augments::new(vec!["Soul Core of Azcapa".into()])));
        let ui_robe_rune = item_packet("ui_slot:robe_rune", ROBE, &[("gold_dropped_+%", 10.)]);
        let mut ui_robe_build = BuildSpec {
            equipped_bases: vec![(SlotKind::Armour, ROBE.into())],
            packets: vec![ui_robe, ui_robe_rune],
            ..Default::default()
        };
        let mut ui_robe_issues = Vec::new();
        apply(&mut ui_robe_build, &pack, &mut ui_robe_issues);
        assert!(
            ui_robe_issues
                .iter()
                .any(|u| u.reason == "unverified_socket_grants"),
            "{ui_robe_issues:?}"
        );
        assert_eq!(ui_robe_build.resolved_slots, 0);
        assert_eq!(ui_robe_build.packets.len(), 2);
        assert_eq!(ui_robe_build.packets[0].slots.len(), 2);
        assert!(
            ui_robe_build.packets[1]
                .slots
                .iter()
                .any(|s| s.stat_id == "gold_dropped_+%" && s.value == 10.)
        );

        const REGALIA: &str = "Metadata/Items/Armours/BodyArmours/FourBodyStrDexInt2";
        const DECORATED_HELM: &str = "Metadata/Items/Armours/Helmets/FourHelmetStrDex7";
        const CORONA_AMULET: &str = "Metadata/Items/Amulets/FourAmuletB2";

        let mut bor_pkt = item_packet("bor", DECORATED_HELM, &[("deflection_rating_+%", 10.)]);
        bor_pkt.provenance.unique = Some(true);
        bor_pkt.provenance.augments = Some(Box::new(Augments {
            as_if: Some("body_armour".into()),
            ..fox_hawk.clone()
        }));
        let mut bor_build = BuildSpec {
            equipped_bases: vec![(SlotKind::Armour, DECORATED_HELM.into())],
            packets: vec![bor_pkt.clone()],
            ..Default::default()
        };
        let mut bor_issues = Vec::new();
        apply(&mut bor_build, &pack, &mut bor_issues);
        assert!(bor_issues.is_empty(), "{bor_issues:?}");
        assert!(
            bor_build
                .packets
                .iter()
                .flat_map(|p| &p.slots)
                .any(|s| s.stat_id == "base_cold_damage_resistance_%" && s.value == 12.)
        );

        // Missing rarity (`unique: None`) on unique-only redirects fails closed.
        let mut bor_missing_rarity = bor_pkt;
        bor_missing_rarity.provenance.unique = None;
        let mut bor_none_build = BuildSpec {
            equipped_bases: vec![(SlotKind::Armour, DECORATED_HELM.into())],
            packets: vec![bor_missing_rarity],
            ..Default::default()
        };
        let mut bor_none_issues = Vec::new();
        apply(&mut bor_none_build, &pack, &mut bor_none_issues);
        assert!(
            bor_none_issues
                .iter()
                .any(|u| u.reason == "unverified_socket_grants"),
            "{bor_none_issues:?}"
        );
        assert!(
            !bor_none_build
                .packets
                .iter()
                .flat_map(|p| &p.slots)
                .any(|s| s.stat_id == "base_cold_damage_resistance_%")
        );

        let mut spl_pkt = item_packet("spl", REGALIA, &[("gold_dropped_+%", 10.)]);
        spl_pkt.provenance.unique = Some(true);
        spl_pkt.provenance.augments = Some(Box::new(Augments {
            names: vec!["Soul Core of Azcapa".into()],
            soul_core_as_well: Some("gloves".into()),
            ..Default::default()
        }));
        let mut spl_build = BuildSpec {
            equipped_bases: vec![(SlotKind::Armour, REGALIA.into())],
            packets: vec![spl_pkt.clone()],
            ..Default::default()
        };
        let mut spl_issues = Vec::new();
        apply(&mut spl_build, &pack, &mut spl_issues);
        assert!(spl_issues.is_empty(), "{spl_issues:?}");

        let mut spl_missing_rarity = spl_pkt;
        spl_missing_rarity.provenance.unique = None;
        let mut spl_none_build = BuildSpec {
            equipped_bases: vec![(SlotKind::Armour, REGALIA.into())],
            packets: vec![spl_missing_rarity],
            ..Default::default()
        };
        let mut spl_none_issues = Vec::new();
        apply(&mut spl_none_build, &pack, &mut spl_none_issues);
        assert!(
            spl_none_issues
                .iter()
                .any(|u| u.reason == "unverified_socket_grants"),
            "{spl_none_issues:?}"
        );

        // Cross-source duplicate augments (`import_item_1_0_1` + `ui_slot:bodyarmour`) on one chest fail closed.
        let mut imp_chest =
            item_packet("import_item_1_0_1", ROBE, &[("deflection_rating_+%", 10.)]);
        imp_chest.provenance.augments = Some(Box::new(fox_hawk.clone()));
        let mut ui_chest = item_packet("ui_slot:bodyarmour", ROBE, &[]);
        ui_chest.provenance.augments = Some(Box::new(fox_hawk));
        let mut mixed_src_build = BuildSpec {
            equipped_bases: vec![(SlotKind::Armour, ROBE.into())],
            packets: vec![imp_chest, ui_chest],
            ..Default::default()
        };
        let mut mixed_src_issues = Vec::new();
        apply(&mut mixed_src_build, &pack, &mut mixed_src_issues);
        assert!(
            mixed_src_issues
                .iter()
                .any(|u| u.reason == "unverified_socket_grants"),
            "{mixed_src_issues:?}"
        );
        assert!(
            !mixed_src_build
                .packets
                .iter()
                .flat_map(|p| &p.slots)
                .any(|s| s.stat_id == "base_cold_damage_resistance_%")
        );

        let mut corona_pkt = slot_item_packet(SlotKind::Jewellery, "amu", CORONA_AMULET, &[]);
        corona_pkt.provenance.augments = Some(Box::new(Augments {
            names: vec!["Desert Rune".into()],
            as_if: Some("helmet".into()),
            ..Default::default()
        }));
        let mut corona_build = BuildSpec {
            equipped_bases: vec![(SlotKind::Jewellery, CORONA_AMULET.into())],
            packets: vec![corona_pkt],
            ..Default::default()
        };
        let mut corona_issues = Vec::new();
        apply(&mut corona_build, &pack, &mut corona_issues);
        assert!(corona_issues.is_empty(), "{corona_issues:?}");

        let mut empty_corona_pkt = slot_item_packet(SlotKind::Jewellery, "amu", CORONA_AMULET, &[]);
        empty_corona_pkt.provenance.augments = Some(Box::new(Augments {
            names: vec![],
            as_if: Some("helmet".into()),
            ..Default::default()
        }));
        let mut empty_corona_build = BuildSpec {
            equipped_bases: vec![(SlotKind::Jewellery, CORONA_AMULET.into())],
            packets: vec![empty_corona_pkt],
            ..Default::default()
        };
        let mut empty_corona_issues = Vec::new();
        apply(&mut empty_corona_build, &pack, &mut empty_corona_issues);
        assert!(
            empty_corona_issues
                .iter()
                .any(|u| u.reason == "unverified_socket_grants"),
            "{empty_corona_issues:?}"
        );
    }

    #[test]
    fn off_hand_augment_slot_key_blocks_cross_category_conflicts_and_preserves_dual_wield() {
        use crate::ScenarioVar::{SocketedIdols, SocketedRunes};
        const SHIELD: &str = "Metadata/Items/Armours/Shields/FourShieldStr1";
        const FOCUS: &str = "Metadata/Items/Armours/Focii/FourFocus1";
        const SWORD: &str = "Metadata/Items/Weapons/OneHandWeapons/OneHandSwords/FourOneHandSword1";
        const SCEPTRE: &str = "Metadata/Items/Weapons/OneHandWeapons/Sceptres/FourSceptre1";
        const BONDED_STATS: [&str; 3] = [
            "base_maximum_life",
            "attack_minimum_added_physical_damage",
            "minion_skill_area_of_effect_+%",
        ];

        let pack = fox_test_pack();
        let with_aug = |slot, id, base, grant: &str, stats: &[(&str, f64)]| {
            let mut pkt = slot_item_packet(slot, id, base, stats);
            pkt.provenance.augments = Some(Box::new(Augments::new(vec![grant.into()])));
            pkt
        };
        let adept = &[("additional_dexterity", 9.)];
        let fox = &[("presence_area_+%", 50.)];

        // Cross-category off-hand mixes (Shield + Focus, WeaponOff + Shield, off-hand Sceptre + WeaponOff)
        // collide on `AugmentSlotKey::OffHand`, log `unverified_socket_grants`, and emit zero bonuses.
        let conflicts = [
            (
                vec![
                    (SlotKind::WeaponOff, SHIELD.into()),
                    (SlotKind::WeaponOff, FOCUS.into()),
                ],
                vec![
                    with_aug(
                        SlotKind::Shield,
                        "import_item_2_0_1",
                        SHIELD,
                        "Adept Rune",
                        adept,
                    ),
                    with_aug(
                        SlotKind::Armour,
                        "ui_slot:weapon2",
                        FOCUS,
                        "Adept Rune",
                        adept,
                    ),
                ],
            ),
            (
                vec![
                    (SlotKind::WeaponOff, SWORD.into()),
                    (SlotKind::WeaponOff, SHIELD.into()),
                ],
                vec![
                    with_aug(
                        SlotKind::WeaponOff,
                        "ui_slot:weapon2",
                        SWORD,
                        "Adept Rune",
                        adept,
                    ),
                    with_aug(
                        SlotKind::Shield,
                        "import_item_2_0_1",
                        SHIELD,
                        "Adept Rune",
                        adept,
                    ),
                ],
            ),
            (
                vec![
                    (SlotKind::WeaponOff, SCEPTRE.into()),
                    (SlotKind::WeaponOff, SWORD.into()),
                ],
                vec![
                    with_aug(
                        SlotKind::Jewellery,
                        "import_item_2_0_1",
                        SCEPTRE,
                        "Fox Idol",
                        fox,
                    ),
                    with_aug(
                        SlotKind::WeaponOff,
                        "ui_slot:weapon2",
                        SWORD,
                        "Adept Rune",
                        adept,
                    ),
                ],
            ),
        ];
        for (equipped_bases, packets) in conflicts {
            let mut build = BuildSpec {
                equipped_bases,
                packets,
                ..Default::default()
            };
            build.scenario.conditions.insert(ConditionKey::Bonded);
            let mut issues = Vec::new();
            apply(&mut build, &pack, &mut issues);
            assert!(
                issues
                    .iter()
                    .any(|u| u.reason == "unverified_socket_grants"),
                "{issues:?}"
            );
            assert_eq!(build.scenario.vars[&SocketedRunes], 0.);
            assert_eq!(build.scenario.vars[&SocketedIdols], 0.);
            let has_bonded = build
                .packets
                .iter()
                .flat_map(|p| &p.slots)
                .any(|s| BONDED_STATS.contains(&s.stat_id.as_str()));
            assert!(!has_bonded, "{:?}", build.packets);
        }

        // Dual-wielding same-base 1H swords (`WeaponMain` + `WeaponOff`) remains distinct.
        let mut dual_swords = BuildSpec {
            equipped_bases: vec![
                (SlotKind::WeaponMain, SWORD.into()),
                (SlotKind::WeaponOff, SWORD.into()),
            ],
            packets: vec![
                with_aug(SlotKind::WeaponMain, "mh", SWORD, "Adept Rune", adept),
                with_aug(SlotKind::WeaponOff, "oh", SWORD, "Adept Rune", adept),
            ],
            ..Default::default()
        };
        dual_swords.scenario.conditions.insert(ConditionKey::Bonded);
        let mut sword_issues = Vec::new();
        apply(&mut dual_swords, &pack, &mut sword_issues);
        assert!(sword_issues.is_empty(), "{sword_issues:?}");
        assert_eq!(dual_swords.scenario.vars[&SocketedRunes], 2.);
        let phys_grants = dual_swords
            .packets
            .iter()
            .flat_map(|p| &p.slots)
            .filter(|s| s.stat_id == "attack_minimum_added_physical_damage" && s.value == 6.)
            .count();
        assert_eq!(phys_grants, 2);

        // Main-hand + off-hand Sceptres (`WeaponMain` + `Jewellery`) remain distinct.
        let mut dual_sceptres = BuildSpec {
            equipped_bases: vec![
                (SlotKind::WeaponMain, SCEPTRE.into()),
                (SlotKind::WeaponOff, SCEPTRE.into()),
            ],
            packets: vec![
                with_aug(SlotKind::WeaponMain, "mh_sc", SCEPTRE, "Fox Idol", fox),
                with_aug(SlotKind::Jewellery, "oh_sc", SCEPTRE, "Fox Idol", fox),
            ],
            ..Default::default()
        };
        dual_sceptres
            .scenario
            .conditions
            .insert(ConditionKey::Bonded);
        let mut sceptre_issues = Vec::new();
        apply(&mut dual_sceptres, &pack, &mut sceptre_issues);
        assert!(sceptre_issues.is_empty(), "{sceptre_issues:?}");
        assert_eq!(dual_sceptres.scenario.vars[&SocketedIdols], 2.);
        let aoe_grants = dual_sceptres
            .packets
            .iter()
            .flat_map(|p| &p.slots)
            .filter(|s| s.stat_id == "minion_skill_area_of_effect_+%" && s.value == 30.)
            .count();
        assert_eq!(aoe_grants, 2);
    }

    #[test]
    fn combined_packet_claims_only_socket_supplied_scales() {
        let mut pack = fox_test_pack();
        pack.socket_grants.insert(
            "Scale".into(),
            vec![crate::pack::SocketGrant {
                kind: "Rune".into(),
                category: "wand".into(),
                classes: vec![8],
                effect_stat: Some(RUNE_SCALE.into()),
                stats: vec![(RUNE_SCALE.into(), 65, false)],
                bonded: vec![("base_maximum_mana".into(), 100, true)],
            }],
        );
        let aug = Augments::new(vec!["Scale".into(), "Scale".into()]);
        for values in [&[65., 65., 100.][..], &[130., 100.]] {
            let stats: Vec<_> = values.iter().map(|&v| (RUNE_SCALE, v)).collect();
            let mut pkt = slot_item_packet(SlotKind::WeaponMain, "wand", "", &stats);
            let (out, consumed) = aug
                .clone()
                .normalize_packets(std::slice::from_mut(&mut pkt), None, 8, None, &pack)
                .unwrap();
            assert!(pkt.slots.is_empty());
            assert_eq!(consumed, values.len());
            assert_eq!(out.effects[RUNE_SCALE], 100.);
            assert_eq!(
                out.grants(&pack, 8, true, false).unwrap()["base_maximum_mana"].1,
                660.
            );
        }
        let mut partial = slot_item_packet(SlotKind::WeaponMain, "wand", "", &[(RUNE_SCALE, 65.)]);
        assert!(
            aug.clone()
                .normalize_packets(std::slice::from_mut(&mut partial), None, 8, None, &pack)
                .is_err()
        );
        assert_eq!(partial.slots.len(), 1);
        assert!(aug.grants(&pack, 24, true, false).is_none());
        pack.socket_grants.get_mut("Scale").unwrap()[0].stats[0].2 = true;
        assert!(aug.grants(&pack, 8, true, false).is_none());
    }

    #[test]
    fn empty_effect_controls_require_valid_scales_and_an_equipped_owner() {
        let pack = fox_test_pack();
        let shield = "Metadata/Items/Armours/Shields/FourShieldStr1";
        for (equipped, scale, rune, stripped) in [
            (true, 75., 0., true),
            (false, 75., 0., false),
            (true, -60., -40., false),
            (true, 75., f64::NAN, false),
        ] {
            let mut b = BuildSpec {
                packets: vec![slot_item_packet(
                    SlotKind::Shield,
                    "offhand",
                    shield,
                    &[(SCALE, scale), (RUNE_SCALE, rune)],
                )],
                ..Default::default()
            };
            if equipped {
                b.equipped_bases.push((SlotKind::WeaponOff, shield.into()));
            }
            strip_empty_socket_category_packets(&mut b, &pack);
            assert_eq!(b.packets.is_empty(), stripped);
        }
    }
}
