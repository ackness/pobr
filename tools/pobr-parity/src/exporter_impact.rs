//! Isolated effects of rules the reference exporter lacks or handles
//! differently.
//!
//! Other reference-basis models stay fixed, so their differences are not
//! charged to a rule. Absent rules are re-enabled one at a time via offline
//! [`ParityData`] pruning; counts are not additive when several rules affect
//! the same row. `differs` rules remain enabled in both modes and are listed
//! with zero changed rows.

use pobr_build::{Build, DataOrchestratorOptions, ImportReport, calculate_with_data_session};
use pobr_rules::session::CalculationSession;
use serde::Serialize;

use crate::exporter_rules::{ExporterCoverage, ExporterRuleError, ParityData};
use crate::reference_check::compare_build_to_reference;

#[derive(Debug, Clone, Serialize)]
pub struct ExporterRuleImpact {
    pub rule_id: String,
    pub exporter: ExporterCoverage,
    pub game_source: String,
    /// Changed comparable rows, at numerical tolerance, not agreement tolerance.
    pub changed_rows: usize,
}

/// Whether a comparable stat changed at numerical tolerance.
///
/// Equal values (including matching infinities and `-0.0 == 0.0`) are unchanged;
/// any non-finite mismatch (including `NaN` vs anything or `Infinity` vs finite)
/// counts as a change.
fn value_changed(after: f64, base: f64) -> bool {
    if after == base {
        return false;
    }
    if !after.is_finite() || !base.is_finite() {
        return true;
    }
    (after - base).abs() > 1e-8 * base.abs().max(1.0)
}

/// Computes isolated per-rule impacts on the reference model basis.
///
/// - `full_rules_session` must have been calculated with `parity.full_data()`
///   so all non-`same` rules present on the build are observable.
/// - `reference_session` must have been calculated with
///   `parity.reference_data()` and `parity.reference_options(options)`.
pub fn exporter_rule_impacts(
    build: &Build,
    parity: &ParityData,
    options: &DataOrchestratorOptions,
    import: &ImportReport,
    full_rules_session: &CalculationSession,
    reference_session: &CalculationSession,
) -> Result<Vec<ExporterRuleImpact>, ExporterRuleError> {
    let base_rows = compare_build_to_reference(
        build,
        parity.reference_data(),
        reference_session.output(),
        import,
    );
    let ref_opts = parity.reference_options(options.clone());

    parity
        .detected_exporter_rules(full_rules_session)
        .into_iter()
        .map(|rule| {
            let changed_rows = if rule.exporter == ExporterCoverage::Absent {
                let with_rule_data = parity.data_with_only_rule_enabled(&rule.id)?;
                let with_rule = calculate_with_data_session(build, &with_rule_data, &ref_opts)?;
                compare_build_to_reference(build, &with_rule_data, with_rule.output(), import)
                    .iter()
                    .filter(|row| {
                        base_rows
                            .iter()
                            .find(|base| base.id == row.id)
                            .is_some_and(|base| value_changed(row.pobr, base.pobr))
                    })
                    .count()
            } else {
                0
            };
            Ok(ExporterRuleImpact {
                rule_id: rule.id,
                exporter: rule.exporter,
                game_source: rule.game_source,
                changed_rows,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::value_changed;

    #[test]
    fn value_changed_handles_finite_and_non_finite_values() {
        // Equal values (including signed zero and matching infinities) are unchanged.
        assert!(!value_changed(100.0, 100.0));
        assert!(!value_changed(-0.0, 0.0));
        assert!(!value_changed(f64::INFINITY, f64::INFINITY));
        assert!(!value_changed(f64::NEG_INFINITY, f64::NEG_INFINITY));

        // Finite numerical tolerance (relative above 1.0, absolute below 1.0).
        assert!(!value_changed(100.0 + 1e-9, 100.0));
        assert!(value_changed(100.0 + 1e-5, 100.0));
        assert!(!value_changed(1e-9, 0.0));
        assert!(value_changed(1e-7, 0.0));

        // Non-finite transitions must never be dropped as unchanged.
        assert!(value_changed(100.0, f64::INFINITY));
        assert!(value_changed(f64::INFINITY, 100.0));
        assert!(value_changed(0.0, f64::NEG_INFINITY));
        assert!(value_changed(f64::INFINITY, f64::NEG_INFINITY));
        assert!(value_changed(f64::NEG_INFINITY, f64::INFINITY));
        assert!(value_changed(f64::NAN, 100.0));
        assert!(value_changed(100.0, f64::NAN));
        assert!(value_changed(f64::NAN, f64::INFINITY));
        assert!(value_changed(f64::NAN, f64::NAN));
    }
}
