//! Orthogonal semantic rule engine:
//! `SourcePacket` -> `BindingRegistry` -> typed `EffectOp` (`ModKey` + `TagMask([u128; 2])` + `ModTag`)
//! + explicit `Unsupported` / `NoCombatEffect` reporting (zero silent drops).

pub(crate) mod dsl;
mod execution;
mod keys;
mod registry;
mod scenario;
mod tags;

pub use dsl::build_default_registry;
pub use keys::*;
pub use registry::*;
pub use scenario::*;
pub use tags::*;
