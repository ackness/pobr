//! Rule-aware calculation session wrapper over [`pobr_calc::calc::CalculationSession`].
//!
//! Owns the text-parsing (`CompiledParserRules`), source-ingest (`add_item`,
//! `add_passive_nodes`, `add_gem`, `add_flask_charm`, `add_modifier_texts`),
//! native-passive diagnostic tracking, and built-in buff expansion
//! ([`RulesBuffExpander`]) layers, delegating all numerical calculation and
//! structured-modifier state to the pure [`pobr_calc::calc::CalculationSession`]
//! via [`std::ops::Deref`] / [`std::ops::DerefMut`].

use std::ops::{Deref, DerefMut};
use std::sync::Arc;

use pobr_calc::calc::buff_expander::{MiscBuffExpander, MiscBuffExpansion};
use pobr_calc::calc::{CalcError, MinimalInput};
use pobr_data::catalog::buffs::BuffDef;
use pobr_data::prelude::*;

use crate::ingest::item::{
    FLASK_BUFF_LIST_NAME, INACTIVE_FLASK_BUFF_LIST_NAME, UtilityItemKind,
    apply_weapon_hand_conditions, classify_utility_item, ingest_flask_charm_with_ctx,
    ingest_item_with_ctx, ingest_limb_with_ctx,
};
use crate::ingest::passive::{
    AllocatedNode, NativePassiveDiagnostic, ingest_passive_nodes_with_ctx,
};
use crate::ingest::skill_source::{GemModSource, ingest_gem_with_ctx};
use crate::parse::mod_parser::{CompiledParserRules, ParseCtx, ParseError};
use crate::rules::HandlerRegistry;
use crate::rules::buff_expander::{self, BuffExpandState, BuffExpansion};
use crate::{CalcConfig, ModDb};

/// Concrete [`MiscBuffExpander`] backed by `pobr-rules`'s template DSL
/// interpreter and [`HandlerRegistry`].
#[derive(Debug, Clone)]
pub struct RulesBuffExpander {
    registry: Arc<HandlerRegistry>,
}

impl RulesBuffExpander {
    pub fn new(registry: Arc<HandlerRegistry>) -> Self {
        Self { registry }
    }

    pub fn empty() -> Self {
        Self::new(Arc::new(HandlerRegistry::new()))
    }
}

impl MiscBuffExpander for RulesBuffExpander {
    fn expand_misc_buffs(
        &self,
        db: &ModDb,
        enemy_db: Option<&ModDb>,
        cfg: &CalcConfig,
        definitions: &[BuffDef],
    ) -> MiscBuffExpansion {
        let expansion = buff_expander::expand_misc_buffs(
            &BuffExpandState {
                db,
                enemy_db,
                cfg,
                mode_combat: cfg.mode_combat,
                main_skill: None,
            },
            definitions,
            &self.registry,
        );
        MiscBuffExpansion {
            mods: expansion.mods,
            conditions_set: expansion.conditions_set,
            multipliers: expansion.multipliers,
            enemy_mods: expansion.enemy_mods,
        }
    }

    fn expand_single_buff(
        &self,
        db: &ModDb,
        enemy_db: Option<&ModDb>,
        cfg: &CalcConfig,
        definition: &BuffDef,
    ) -> MiscBuffExpansion {
        let mut expansion = BuffExpansion::default();
        buff_expander::expand_one(
            &BuffExpandState {
                db,
                enemy_db,
                cfg,
                mode_combat: cfg.mode_combat,
                main_skill: None,
            },
            definition,
            &self.registry,
            &mut expansion,
        );
        MiscBuffExpansion {
            mods: expansion.mods,
            conditions_set: expansion.conditions_set,
            multipliers: expansion.multipliers,
            enemy_mods: expansion.enemy_mods,
        }
    }
}

/// Mutable inputs for a rule-driven calculation. Delegates structured-modifier
/// state and numerical passes to [`pobr_calc::calc::CalculationSession`].
#[derive(Debug)]
pub struct CalculationSession {
    inner: pobr_calc::calc::CalculationSession,
    native_passive_diagnostics: Vec<NativePassiveDiagnostic>,
    parser_rules: Option<Arc<CompiledParserRules>>,
}

/// A completed rule-driven calculation with read-only access to the underlying
/// [`CalculationSession`] and [`pobr_calc::calc::CalculationSession`].
///
/// ```compile_fail,E0596
/// use pobr_calc::calc::MinimalInput;
/// use pobr_rules::session::CalculationSession;
/// let mut completed = CalculationSession::new(MinimalInput::default()).finish().unwrap();
/// completed.set_condition("LowLife", true);
/// ```
///
/// ```compile_fail,E0596
/// use pobr_calc::calc::MinimalInput;
/// use pobr_rules::session::CalculationSession;
/// let mut completed = CalculationSession::new(MinimalInput::default()).finish().unwrap();
/// let mutable: &mut CalculationSession = &mut completed;
/// ```
#[derive(Debug)]
pub struct CompletedCalculationSession(CalculationSession);

impl Deref for CalculationSession {
    type Target = pobr_calc::calc::CalculationSession;

    fn deref(&self) -> &Self::Target {
        &self.inner
    }
}

impl DerefMut for CalculationSession {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.inner
    }
}

impl Deref for CompletedCalculationSession {
    type Target = CalculationSession;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl CompletedCalculationSession {
    /// Attaches the build orchestrator's completed multi-skill rollup without
    /// reopening calculation inputs or recalculating the main skill.
    pub fn with_full_dps(mut self, output: pobr_calc::calc::output::FullDpsOutput) -> Self {
        self.0.inner.set_full_dps(output);
        self
    }

    /// Read-only view of the pure mathematical [`pobr_calc::calc::CalculationSession`].
    pub fn calc_session(&self) -> &pobr_calc::calc::CalculationSession {
        &self.0.inner
    }
}

impl CalculationSession {
    pub fn new(input: MinimalInput) -> Self {
        let mut inner = pobr_calc::calc::CalculationSession::new(input);
        // Match the default empty HandlerRegistry so template-DSL buffs expand
        // even when a caller does not explicitly inject a handler registry.
        inner.set_buff_expander(Arc::new(RulesBuffExpander::empty()));
        Self {
            inner,
            native_passive_diagnostics: Vec::new(),
            parser_rules: None,
        }
    }

    pub fn with_config(mut self, cfg: CalcConfig) -> Self {
        self.inner = self.inner.with_config(cfg);
        self
    }

    /// Read-only view of the pure mathematical [`pobr_calc::calc::CalculationSession`].
    pub fn calc_session(&self) -> &pobr_calc::calc::CalculationSession {
        &self.inner
    }

    /// Mutable view of the pure mathematical [`pobr_calc::calc::CalculationSession`].
    pub fn calc_session_mut(&mut self) -> &mut pobr_calc::calc::CalculationSession {
        &mut self.inner
    }

    /// Injects data-driven parser engine rules. Must be called before any text
    /// or source ingest calls.
    pub fn set_parser_rules(&mut self, rules: Arc<CompiledParserRules>) {
        self.parser_rules = Some(rules);
    }

    /// Injects the handler registry used when expanding built-in buffs.
    pub fn set_buff_handler_registry(&mut self, registry: Arc<HandlerRegistry>) {
        self.inner
            .set_buff_expander(Arc::new(RulesBuffExpander::new(registry)));
    }

    fn parse_ctx(&self) -> ParseCtx<'_> {
        match &self.parser_rules {
            Some(rules) => ParseCtx::with_engine(rules),
            None => ParseCtx::none(),
        }
    }

    pub fn add_modifier_texts(
        &mut self,
        texts: impl IntoIterator<Item = impl AsRef<str>>,
    ) -> Result<(), ParseError> {
        let mut outcomes = Vec::new();
        {
            let ctx = self.parse_ctx();
            for text in texts {
                let text = text.as_ref();
                outcomes.push((ctx.parse(text)?, text.to_string()));
            }
        }
        for (outcome, original) in outcomes {
            match outcome.into_applicable(&original) {
                Ok(mods) => self.inner.add_modifiers(mods),
                Err(_) => self.inner.record_unsupported_modifier_text(original),
            }
        }
        Ok(())
    }

    /// Wires in an equipped item, parsing its modifier sections into attributed
    /// modifiers and collecting unparseable lines.
    pub fn add_item(&mut self, slot: EquipmentSlot, item: &Item) -> Result<(), ParseError> {
        let ingest = ingest_item_with_ctx(slot, item, self.parse_ctx())?;
        self.inner.add_modifiers(ingest.modifiers);
        self.inner
            .extend_unsupported_modifier_texts(ingest.unsupported);
        Ok(())
    }

    /// Wires in an equipped weapon item, applying per-hand weapon conditions.
    pub fn add_weapon_item(&mut self, slot: EquipmentSlot, item: &Item) -> Result<(), ParseError> {
        let mut ingest = ingest_item_with_ctx(slot, item, self.parse_ctx())?;
        apply_weapon_hand_conditions(&mut ingest.modifiers, slot);
        self.inner.add_modifiers(ingest.modifiers);
        self.inner
            .extend_unsupported_modifier_texts(ingest.unsupported);
        Ok(())
    }

    /// Wires in a Transcendent limb.
    pub fn add_limb(&mut self, slot: LimbSlot, item: &Item) -> Result<(), ParseError> {
        let ingest = ingest_limb_with_ctx(slot, item, self.parse_ctx())?;
        self.inner.add_modifiers(ingest.modifiers);
        self.inner
            .extend_unsupported_modifier_texts(ingest.unsupported);
        Ok(())
    }

    /// Stores local properties and retains unselected flask payloads for constant effects.
    pub fn add_inactive_utility_properties(&mut self, slot_name: &str, item: &Item) {
        let ingest = ingest_flask_charm_with_ctx(slot_name, item, self.parse_ctx());
        let mut kept = Vec::new();
        for mut modifier in ingest.modifiers {
            if modifier.name.as_str() == FLASK_BUFF_LIST_NAME {
                modifier.name = ModName::from(INACTIVE_FLASK_BUFF_LIST_NAME);
            } else if !modifier.name.as_str().starts_with("LocalUtility:") {
                continue;
            }
            kept.push(modifier);
        }
        self.inner.add_modifiers(kept);
        if classify_utility_item(item) == UtilityItemKind::Flask {
            self.inner
                .extend_unsupported_modifier_texts(ingest.unsupported);
        }
    }

    /// Wires in an active-state flask or charm.
    pub fn add_flask_charm(&mut self, slot_name: &str, item: &Item) {
        let ingest = ingest_flask_charm_with_ctx(slot_name, item, self.parse_ctx());
        self.inner.add_modifiers(ingest.modifiers);
        self.inner
            .extend_unsupported_modifier_texts(ingest.unsupported);
    }

    /// Wires in allocated passive nodes.
    pub fn add_passive_nodes(&mut self, nodes: &[AllocatedNode]) -> Result<(), ParseError> {
        let ingest = ingest_passive_nodes_with_ctx(nodes, self.parse_ctx())?;
        self.native_passive_diagnostics
            .extend(ingest.native_diagnostics);
        self.inner.add_modifiers(ingest.modifiers);
        self.inner
            .extend_unsupported_modifier_texts(ingest.unsupported);
        Ok(())
    }

    /// Wires in an active or support gem.
    pub fn add_gem(&mut self, gem: &GemModSource) -> Result<(), ParseError> {
        let ingest = ingest_gem_with_ctx(gem, self.parse_ctx())?;
        self.inner.add_modifiers(ingest.modifiers);
        self.inner
            .extend_unsupported_modifier_texts(ingest.unsupported);
        Ok(())
    }

    pub fn add_skill_gem(&mut self, gem: &GemModSource) -> Result<(), ParseError> {
        self.add_gem(gem)
    }

    pub fn add_support_gem(&mut self, gem: &GemModSource) -> Result<(), ParseError> {
        self.add_gem(gem)
    }

    /// Rejected native passive packets and their whole-node text fallback inputs.
    pub fn native_passive_diagnostics(&self) -> &[NativePassiveDiagnostic] {
        &self.native_passive_diagnostics
    }

    /// Records native passive rejections discovered before text fallback.
    pub fn record_native_passive_diagnostic(&mut self, issue: NativePassiveDiagnostic) {
        self.native_passive_diagnostics.push(issue);
    }

    /// Runs the full calculation and returns a read-only [`CompletedCalculationSession`].
    pub fn finish(mut self) -> Result<CompletedCalculationSession, CalcError> {
        self.inner.perform_minimal()?;
        Ok(CompletedCalculationSession(self))
    }
}
