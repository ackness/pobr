//! Execution state owned by one calculation, including trigger sub-calculations.

use super::sources::ReceivedLine;
use super::{
    BuildData, DataOrchestratorOptions, StatMapCatalog, StatMapCompareRecord, StatMapMode,
};
use crate::calc_cache::TriggerMemo;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

#[derive(Debug, Clone)]
pub(super) struct PrimarySkillSnapshot {
    pub group_index: usize,
    pub raw_values: Vec<(
        &'static str,
        pobr_rules::rules::config_interpreter::ConfigInputValue,
    )>,
    pub raw_placeholders: Vec<(
        &'static str,
        pobr_rules::rules::config_interpreter::ConfigInputValue,
    )>,
    pub conditions: Vec<(&'static str, bool)>,
}

pub(super) struct CalculationContext {
    pub mode: StatMapMode,
    poe_1_0_enemy_rules: bool,
    pub catalog: Option<Arc<StatMapCatalog>>,
    pub compare_records: Vec<StatMapCompareRecord>,
    /// Whole calculated support-payload limits, including explicitly scoped trigger sources.
    pub support_limits: Vec<String>,
    pub is_trigger_source: bool,
    /// The manual Ready Stance snapshot belongs to the selected primary effect.
    pub use_ready_stance_snapshot: bool,
    pub trigger_memo: Option<Rc<RefCell<TriggerMemo>>>,
    /// Preserved primary skill snapshot config for Full DPS nested trigger source lookups.
    pub primary_snapshot: Option<PrimarySkillSnapshot>,
    /// Note which stored modifiers the calculation reads, and keep the lines
    /// of the build as they arrive (`diagnosis::diagnose`).
    pub track_reads: bool,
    /// With `track_reads`: the build's lines as the calculation received
    /// them, with what became of each.
    pub received_lines: Vec<ReceivedLine>,
}

impl CalculationContext {
    /// Borrows this context as the engine-semantics [`StatMapCtx`] (catalog + mode +
    /// the Compare-mode record sink), for delegating to `pobr_rules::skill_env`
    /// functions without exposing `CalculationContext` to the engine layer.
    pub fn stat_map_ctx(&mut self) -> pobr_rules::skill_env::StatMapCtx<'_> {
        pobr_rules::skill_env::StatMapCtx {
            catalog: self.catalog.as_deref(),
            mode: self.mode,
            poe_1_0_enemy_rules: self.poe_1_0_enemy_rules,
            consumed_charge_benefit_double_chance: 0.0,
            records: if self.mode == StatMapMode::Compare {
                Some(&mut self.compare_records)
            } else {
                None
            },
        }
    }

    pub fn new(data: &BuildData, options: &DataOrchestratorOptions) -> Self {
        Self {
            mode: options.stat_map_mode,
            poe_1_0_enemy_rules: data.constants.poe_1_0_enemy_rules,
            catalog: options
                .stat_map_catalog
                .clone()
                .or_else(|| data.stat_map_catalog.clone()),
            compare_records: Vec::new(),
            support_limits: Vec::new(),
            is_trigger_source: false,
            use_ready_stance_snapshot: true,
            trigger_memo: None,
            primary_snapshot: None,
            track_reads: false,
            received_lines: Vec::new(),
        }
    }

    pub fn trigger_source(&self) -> Self {
        Self {
            mode: self.mode,
            poe_1_0_enemy_rules: self.poe_1_0_enemy_rules,
            catalog: self.catalog.clone(),
            compare_records: Vec::new(),
            support_limits: Vec::new(),
            is_trigger_source: true,
            use_ready_stance_snapshot: false,
            trigger_memo: None,
            primary_snapshot: self.primary_snapshot.clone(),
            track_reads: false,
            received_lines: Vec::new(),
        }
    }
}
