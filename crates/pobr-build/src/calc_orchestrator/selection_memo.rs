//! Results shared by calculations that differ only in skill selection.
//!
//! The per-skill overview, Full DPS and trigger source calculations each select
//! a different effect in an otherwise unchanged build. Their character inputs
//! are unchanged, so they can reuse a few selection-independent results. Every
//! calculation still injects its own sources in the usual order.

use std::cell::OnceCell;

use crate::build::Build;
use crate::build_data::BuildData;
use crate::jewel_tree::{PassiveJewelState, passive_jewel_state};
use pobr_calc::Modifier;
use pobr_data::item::EquipmentSlot;
use pobr_rules::skill_env::{EnabledGroup, GemInput, GemPropertyBonus, SocketGroupView};

/// Owned by one calculation or a batch of selections on the same prepared build.
/// A different build or equipment view needs a fresh memo, even with the same data.
pub(super) struct SelectionMemo<'data> {
    data: &'data BuildData,
    affinities_enabled: bool,
    affinity_stacks: super::affinity::AffinityStacksOverride,
    gem_bonuses: OnceCell<Vec<GemPropertyBonus>>,
    jewel_state: OnceCell<PassiveJewelState>,
    radius_grants: OnceCell<Vec<Modifier>>,
    slot_scales: OnceCell<Vec<(EquipmentSlot, f64)>>,
    weapons: OnceCell<Vec<String>>,
    affinities: OnceCell<super::affinity::AffinityResolution>,
}

/// The selected build and the memo it explicitly borrows for this calculation.
#[derive(Clone, Copy)]
pub(super) struct SelectionScope<'a> {
    pub build: &'a Build,
    pub data: &'a BuildData,
    memo: &'a SelectionMemo<'a>,
}

impl<'data> SelectionMemo<'data> {
    pub fn new(data: &'data BuildData) -> Self {
        Self::with_affinities(data, true)
    }

    pub fn with_affinities(data: &'data BuildData, affinities_enabled: bool) -> Self {
        Self::with_affinity_options(
            data,
            affinities_enabled,
            &super::affinity::AffinityStacksOverride::Equipped,
        )
    }

    pub fn with_affinity_options(
        data: &'data BuildData,
        affinities_enabled: bool,
        affinity_stacks: &super::affinity::AffinityStacksOverride,
    ) -> Self {
        Self {
            data,
            affinities_enabled,
            affinity_stacks: affinity_stacks.clone(),
            gem_bonuses: OnceCell::new(),
            jewel_state: OnceCell::new(),
            radius_grants: OnceCell::new(),
            slot_scales: OnceCell::new(),
            weapons: OnceCell::new(),
            affinities: OnceCell::new(),
        }
    }

    #[cfg(all(feature = "test-real-data", not(test)))]
    pub(super) fn is_populated(&self) -> bool {
        self.gem_bonuses.get().is_some()
            && self.slot_scales.get().is_some()
            && self.radius_grants.get().is_some()
    }

    /// All builds passed to this memo may differ only in skill selection.
    pub fn scoped_to<'a>(&'a self, build: &'a Build) -> SelectionScope<'a> {
        SelectionScope {
            build,
            data: self.data,
            memo: self,
        }
    }
}

impl<'a> SelectionScope<'a> {
    /// Each equipment view has its own memo. Settle a conditional off hand
    /// once, before gem levels, support checks and source injection diverge.
    pub fn resolve_grip(
        self,
        options: &super::DataOrchestratorOptions,
    ) -> Result<(), crate::BuildError> {
        use pobr_rules::skill_env::can_dual_wield;
        if self.memo.weapons.get().is_none()
            && can_dual_wield(self.build, self.data, true)
            && !can_dual_wield(self.build, self.data, false)
        {
            let character = super::character_sources(self.build, self.data, options)?;
            self.memo.weapons.get_or_init(|| {
                crate::support::weapon_classes_with_grip(
                    self.build,
                    self.data,
                    character.has_flag("GiantsBlood"),
                )
            });
        }
        Ok(())
    }

    pub fn weapons(self) -> &'a [String] {
        self.memo
            .weapons
            .get_or_init(|| crate::support::equipped_weapon_classes(self.build, self.data))
    }

    pub fn group(self, group: &'a crate::SocketGroup, gems: &'a [GemInput]) -> EnabledGroup<'a> {
        let mut enabled = group.enabled_group(gems);
        enabled.equipped_weapon_classes = Some(self.weapons());
        enabled
    }

    /// Select another effect of the same prepared build without reapplying gem bonuses.
    pub fn reselect<'selected>(
        &'selected self,
        selected: &'selected Build,
    ) -> SelectionScope<'selected> {
        self.memo.scoped_to(selected)
    }

    /// Reads equipment, limbs, jewels, passive tree, tree version and configuration
    /// lines, not socket groups. Includes the scaling from `slot_bonus_scales`.
    pub fn gem_property_bonuses(self) -> &'a [GemPropertyBonus] {
        memoized(
            &self.memo.gem_bonuses,
            || super::skill::resolve::gem_property_bonuses(self),
            "gem bonuses",
        )
    }

    /// Direct text readers and passive injection must agree on which original
    /// stats the active tree jewels replaced.
    pub fn jewel_state(self) -> &'a PassiveJewelState {
        memoized(
            &self.memo.jewel_state,
            || passive_jewel_state(self.build, self.data),
            "passive jewel state",
        )
    }

    /// Reads the passive tree, tree version, radius jewels, jewels, items and limbs
    /// (the notables they allocate), and the game data, not socket groups.
    pub fn radius_jewel_grants(self) -> &'a [Modifier] {
        memoized(
            &self.memo.radius_grants,
            || super::collect::radius_jewel_grant_modifiers(self.build, self.data),
            "radius jewel grants",
        )
    }

    /// Reads passive tree, item, limb and jewel lines, radius jewel grants and
    /// game data, not socket groups.
    pub fn slot_bonus_scales(self) -> &'a [(EquipmentSlot, f64)] {
        memoized(
            &self.memo.slot_scales,
            || super::item::mirror::slot_bonus_effect_scales(self),
            "slot bonus scales",
        )
    }

    /// Reads equipped items, socketed jewels and game data, not socket groups.
    pub fn affinity_resolution(self) -> &'a super::affinity::AffinityResolution {
        memoized(
            &self.memo.affinities,
            || {
                if self.memo.affinities_enabled {
                    super::affinity::resolve_build_affinities_with_override(
                        self.build,
                        self.data,
                        &self.memo.affinity_stacks,
                    )
                } else {
                    Default::default()
                }
            },
            "affinity resolution",
        )
    }
}

impl SocketGroupView for SelectionScope<'_> {
    fn for_each_enabled_group(&self, f: &mut dyn FnMut(EnabledGroup<'_>)) {
        self.build.for_each_enabled_group(&mut |group| {
            f(EnabledGroup {
                equipped_weapon_classes: group.active_in_weapon_set.then(|| self.weapons()),
                ..group
            });
        });
    }
}

/// Each result has its own cell: computing it may need another cached result.
/// On a debug hit run the computation against the actual selected view, so an
/// accidental share between different equipment or passive sets does not hide.
fn memoized<'a, T: PartialEq + std::fmt::Debug>(
    cell: &'a OnceCell<T>,
    compute: impl FnOnce() -> T,
    what: &str,
) -> &'a T {
    if let Some(hit) = cell.get() {
        debug_assert_eq!(
            *hit,
            compute(),
            "{what} depend on more than the selection scope's contract allows"
        );
        hit
    } else {
        cell.get_or_init(compute)
    }
}
