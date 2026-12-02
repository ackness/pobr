//! WeGame trade/profile item import: thin adapter over
//! [`pobr_build::wegame::import_trade_items_json`]. WeGame share-bundle
//! decoding (the `format` field dispatch) is handled directly by
//! [`pobr_build::build_file::decode_build_file`] in `decode.rs`; this
//! module only remains for the standalone trade-item import endpoint used
//! by equipment search.

use crate::state;

/// Converts up to 100 GGG/WeGame trade/profile item JSON objects into
/// canonical PoB item texts, isolating per-item errors.
pub fn import_trade_items_json(input: &str) -> Result<String, String> {
    pobr_build::wegame::import_trade_items_json(
        input,
        || state::game_data().ok(),
        super::translate_wegame_line,
    )
}
