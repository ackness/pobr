//! `pobr-core`: immutable game-pack schema, orthogonal rule engine, staged calc
//! kernel, 3-locale clipboard decoder, minimal PoB Build Code codec, and `eval_batch`.

mod augments;
pub use augments::Augments;
pub mod build_code;
pub mod build_document;
pub mod build_export;
mod calc;
pub mod clipboard;
pub use pobr_data_model::{locale, pack, pack_domains};
pub mod planner_file;
mod plugins;
mod resolve;
pub mod rules;
mod rules_damage;
pub mod rules_items;
mod rules_passives;
mod rules_patterns;
mod rules_supports;
pub mod session;
mod session_store;
pub mod types;
pub mod wegame;

pub use build_code::{
    DecodedBuildCode, ImportSummary, ImportedBuild, decode_build_code, import_build_code,
};
pub use build_document::{BuildDocument, BuildMeta, WeaponSetSelection};
pub use build_export::export_build_code;
pub use calc::{
    ArmourOverride, Arrow, AttackSample, BarrageComparison, BuildSpec, CharmEvent, DualWieldMode,
    FlaskReport, HitBreakdown, HitStageBound, HitStageTrace, MinionSpec, ProjectilePath,
    ReservationBreakdown, ReservationIssue, ReservationLink, ReservationProblem,
    ReservationResource, ReservationWaiver, SERVER_TICK_S, ScenarioInput, SkillSetInput, SpellSpec,
    SpiritBudget, SpiritCost, SpiritStatus, StandaloneBanner, SupportSpec, TriggerGroup,
    TriggerSpec, TriggerStatus, WeaponSpec,
};
pub use clipboard::{ClipboardDecoder, DecodeCandidate, LineDecode};
pub use locale::{LOCALE_SCHEMA_VERSION, LocaleMeta, LocalePack};
pub use pack::{
    ArmourProps, BaseItemRecord, CsdBranch, CsdRecord, FlaskProps, GamePack, ModRecord,
    ModStatRange, MonsterLevelRecord, MonsterVarietyRecord, PACK_SCHEMA_VERSION, PackMeta,
    PassiveNodeRecord, SkillLevelRecord, SkillStatSetRecord, StatRecord, WeaponProps,
};
pub use planner_file::{export_planner_file, import_planner_file};
pub use resolve::gems::SkillExecutor;
pub use resolve::{
    SourceRoute, base_fits_slot, is_class_start_passive, is_decorative_mastery_passive,
};
pub use rules::{
    AggMode, BindingRegistry, BoundEffect, BuffWindow, CmpOp, ConditionKey, CoverageGate,
    EXCLUDED_REASONS, EffectOp, FlagId, ModKey, ModTag, PluginId, ProjectileStat, ScenarioVar,
    StageId, StatRef, TagMask, TargetSel, UnitKind, UnsupportedEntry, ValueExpr,
    is_excluded_reason,
};
pub use rules_items::build_default_registry;
pub use session::{BatchEvalResult, BuildPatch, EvalReport, MetricId, ScenarioSource, Session};
pub use session_store::SessionStore;
pub use types::{
    DamageType, LocaleCode, Provenance, SlotKind, SourceDomain, SourceInstanceId, SourcePacket,
    StatOrigin, StatSlot,
};
pub use wegame::import_wegame_json;
