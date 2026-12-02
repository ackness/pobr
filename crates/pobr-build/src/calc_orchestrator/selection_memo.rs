//! Results shared by calculations that differ only in skill selection.
//!
//! The per-skill overview, Full DPS and trigger source calculations each select
//! a different effect in an otherwise unchanged build. Their character inputs
//! are unchanged, so they can reuse a few selection-independent results. Every
//! calculation still injects its own sources in the usual order.

use std::cell::OnceCell;

use crate::build::Build;
use crate::build_data::BuildData;
use pobr_calc::Modifier;
use pobr_data::item::EquipmentSlot;
use pobr_rules::skill_env::GemPropertyBonus;

/// Owned by one calculation or a batch of selections on the same prepared build.
/// A different build or equipment view needs a fresh memo, even with the same data.
pub(super) struct SelectionMemo<'data> {
    data: &'data BuildData,
    gem_bonuses: OnceCell<Vec<GemPropertyBonus>>,
    radius_grants: OnceCell<Vec<Modifier>>,
    slot_scales: OnceCell<Vec<(EquipmentSlot, f64)>>,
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
        Self {
            data,
            gem_bonuses: OnceCell::new(),
            radius_grants: OnceCell::new(),
            slot_scales: OnceCell::new(),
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
    /// A trigger source is a reselection of the prepared build, not a new build.
    pub fn for_trigger_source<'selected>(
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
