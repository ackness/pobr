//! Shared error type for item-editing operations (rune re-socketing, unique
//! draft generation, crafting normalization).
//!
//! Every variant's [`ItemEditError::message`] is a stable machine-readable
//! token (e.g. `invalid_item`); callers embedding these operations in an
//! external contract map the token onto their own error taxonomy. Data-load
//! failures reported by caller-supplied loaders are [`ItemEditError::DataLoad`]
//! and keep their original message.

use std::fmt;

/// Errors from the item-editing operations in [`crate::augments`],
/// [`crate::uniques`] and [`crate::crafting`].
#[derive(Debug, Clone, PartialEq)]
pub enum ItemEditError {
    /// The item text could not be parsed into a draft, or required headers are invalid.
    InvalidItem,
    /// The input exceeds the byte bound ([`crate::augments::MAX_ITEM_BYTES`]).
    ItemTooLarge,
    /// A requested variant / version / variant group is invalid or inconsistent.
    InvalidVariant,
    /// A roll value is out of range, non-finite or addresses a nonexistent line.
    InvalidRoll,
    /// The unique's base lines do not resolve against the known base map.
    UniqueBaseUnavailable,
    /// The requested unique index does not exist in the catalogue.
    UnknownUnique,
    /// The requested socket capacity exceeds what the item supports.
    SocketCapacity,
    /// A requested rune is not applicable to this item.
    IncompatibleAugment,
    /// A requested rune exceeds its whole-build limit or is socket-bound.
    AugmentLimit,
    /// The item is not editable; carries its analysis rejection reason.
    NotEditable(&'static str),
    /// The data snapshot carries no rune definitions.
    MissingAugmentData,
    /// The data snapshot carries no unique definitions.
    MissingUniqueData,
    /// A caller-supplied data loader failed; the message is preserved verbatim.
    DataLoad(String),
}

impl ItemEditError {
    /// The stable machine-readable token for this error.
    pub fn message(&self) -> &str {
        match self {
            Self::InvalidItem => "invalid_item",
            Self::ItemTooLarge => "item_too_large",
            Self::InvalidVariant => "invalid_variant",
            Self::InvalidRoll => "invalid_roll",
            Self::UniqueBaseUnavailable => "unique_base_unavailable",
            Self::UnknownUnique => "unknown_unique",
            Self::SocketCapacity => "socket_capacity",
            Self::IncompatibleAugment => "incompatible_augment",
            Self::AugmentLimit => "augment_limit",
            Self::NotEditable(reason) => reason,
            Self::MissingAugmentData => "missing_augment_data",
            Self::MissingUniqueData => "missing_unique_data",
            Self::DataLoad(message) => message,
        }
    }
}

impl fmt::Display for ItemEditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for ItemEditError {}
