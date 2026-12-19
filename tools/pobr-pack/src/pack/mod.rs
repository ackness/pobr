//! Packaging, lossless JSON, safe ZIP extraction, Web runtime blocks, config relevance, and rules audit.

pub(crate) mod config_relevance;
mod jewel_tables;
pub(crate) mod lossless;
pub(crate) mod pipeline;
mod prune;
pub(crate) mod runtime_pack;
pub(crate) mod verify_rules;
pub(crate) mod zip_util;
