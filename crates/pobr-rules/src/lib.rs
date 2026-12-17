//! # pobr-rules — text parsing, curated rule interpreters, source ingest, and handler registry
//!
//! Translates PoE2 free-text affixes, curated JSON rule tables, passive nodes,
//! items, gems, flasks, charms, and build config options into structured
//! [`pobr_calc::Modifier`]s and [`pobr_calc::calc::Env`] inputs.
//!
//! Zero I/O in production builds (rule files are loaded by `pobr-gamedata` and
//! injected at startup); `test-rules` enables test-only disk fixture loading.

pub mod handlers;
pub mod ingest;
pub mod parse;
pub mod rules;
pub mod session;
pub mod skill_env;

pub use handlers::{
    BUFF_HANDLER_BUDGET, CONFIG_HANDLER_BUDGET, CTX_GATED_HANDLER_IDS, STUB_HANDLER_IDS,
    TOTAL_HANDLER_CAP, build_registry, campaign_progress_from_config, enemy_tier_from_config,
    shared_registry,
};
pub use ingest::campaign::{CampaignProgress, CampaignReward, CampaignState};
pub use ingest::item::{
    ItemIngest, ItemModSection, apply_weapon_hand_conditions, ingest_item_with_ctx,
    ingest_limb_with_ctx, ingest_squire_item_with_ctx,
};
pub use ingest::item_text::{ItemTextError, parse_item_text, parse_pob_xml_item};
pub use ingest::passive::{
    AllocatedNode, NativePassiveDiagnostic, PassiveIngest, ingest_passive_nodes_with_ctx,
};
pub use ingest::skill_source::{
    ActiveSkillJudgeInput, ActiveSkillSpec, GemIngest, GemModSource, SkillGatingError,
    SupportGemSpec, SupportIngestError, SupportJudgeInput, can_support, ingest_active_gem_with_ctx,
    ingest_gem_leveled, ingest_gem_with_ctx, ingest_support_gem_with_ctx, judge_support,
};
pub use pobr_calc::{
    ActorRef, CalcConfig, CharacterBase, DefenceKeystones, EvalContext, HighPrecisionRules,
    ModContribution, ModDb, ModEvaluation, ModList, ModTag, ModValue, Modifier, ReadSnapshot,
    ReadVariables, StatLookup,
};
pub use rules::{
    DuplicateHandlerError, Handler, HandlerCtx, HandlerOutcome, HandlerRegistry, MainSkillCtx,
};
pub use session::{CalculationSession, CompletedCalculationSession, RulesBuffExpander};
pub use skill_env::{CompatibleSupport, GroupSupportJudgement, RejectedSupport, SupportCandidate};
