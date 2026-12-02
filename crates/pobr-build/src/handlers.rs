//! Thin compatibility re-export of [`pobr_rules::handlers`].
//!
//! All config and buff handler registration now lives in `pobr-rules` so the
//! unified [`pobr_rules::HandlerRegistry`] has a single owner.

pub use pobr_rules::handlers::*;
