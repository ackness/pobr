//! # pobr-calc — pure mathematical calculation kernel
//!
//! Pure, deterministic calculation core operating exclusively on structured
//! [`Modifier`] values, [`ModDb`] aggregation, [`CalcConfig`] evaluation
//! contexts, and [`TraceGraph`] attribution.
//!
//! Hard purity invariant: zero regex, zero Aho-Corasick, zero item-text
//! parsing, zero filesystem I/O, and zero UI display catalog logic.

#[macro_use]
mod dbg_env;

pub mod aggregate;
pub mod attribute;
pub mod calc;
pub mod model;

pub use aggregate::mod_db::{
    HighPrecisionRules, ModContribution, ModDb, ModEvaluation, ModList, ReadSnapshot,
};
pub use attribute::attribution::{
    AttributionEntry, AttributionGroup, AttributionMode, AttributionReport, AttributionRequest,
    attribute,
};
pub use attribute::trace::{
    CombineMode, CritTag, HandTag, PassId, TraceEdge, TraceGraph, TraceNode, TraceNodeId,
    TraceOperation, TraceOutput, TracedValue,
};
pub use calc::character::CharacterBase;
pub use calc::keystones::DefenceKeystones;
pub use model::config::{CalcConfig, EvalContext, ReadVariables, StatLookup};
pub use model::modifier::{ActorRef, ModTag, ModValue, Modifier};
