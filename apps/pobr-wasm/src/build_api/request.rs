//! Thin re-export of [`pobr_build::api::request`] DTOs plus the real-data test
//! item-parse counter used by `tests/real_data/edit_session.rs`.

use pobr_data::item::Item;
use pobr_rules::ingest::item_text::{ItemTextError, parse_pob_xml_item};

pub use pobr_build::api::request::{
    CalculateBuildRequest, CharacterOverride, GemInput, JewelInput, SlotItemInput,
    SocketGroupInput, UtilitySlotInput,
};

#[cfg(any(test, feature = "test-real-data"))]
thread_local! {
    pub(super) static ITEM_PARSE_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

pub(super) fn parse_request_item(text: &str) -> Result<Item, ItemTextError> {
    #[cfg(any(test, feature = "test-real-data"))]
    ITEM_PARSE_CALLS.with(|count| count.set(count.get() + 1));
    parse_pob_xml_item(text)
}
