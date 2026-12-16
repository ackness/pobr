//! Reference-basis calculation options for comparing against PoB2 exports.
//!
//! PoBR's production orchestrator defaults to game-mechanics models. When
//! comparing against a build code's reference values (exported by PoB2), these
//! helpers turn off the models the reference exporter lacks so both sides
//! answer the same question.

use pobr_build::DataOrchestratorOptions;

/// Turns off the engine models that the reference exporter (PoB2) lacks:
/// - Energy trigger rate (`energy_triggers = false`): evaluate triggered spells
///   at their own rate of use.
/// - External trigger events: retain the exporter's skill speed fallback.
/// - Rain landing cadence (`rain_landings = false`): count hits whenever the
///   enemy can be hit again.
/// - Maintained orb/storm periodic uptime (`periodic_uptime = false`): assume
///   continuous exposure.
/// - Explicit Ancestral Boost snapshots (`ancestral_boost_snapshots = false`):
///   retain the exporter's always-boosted support state.
/// - Slam Aftershock chance: the exporter maps the stat without counting hits.
/// - Flammability: compare repeated hits on one target across its full window.
/// - Affinities (`affinities = false`): PoB2 does not resolve Affinity jewel bonuses.
///
/// Exporter-absent parser/stat rules are pruned separately at the `BuildData`
/// layer via [`crate::exporter_rules::ParityData`].
pub fn on_reference_basis(options: DataOrchestratorOptions) -> DataOrchestratorOptions {
    DataOrchestratorOptions {
        energy_triggers: false,
        require_trigger_events: false,
        rain_landings: false,
        periodic_uptime: false,
        ancestral_boost_snapshots: false,
        slam_aftershocks: false,
        sustained_flammability: true,
        affinities: false,
        ..options
    }
}

/// Standard enemy and mode used by build-code references (effective DPS
/// against a Pinnacle boss), with reference-basis models.
pub fn reference_conditions() -> DataOrchestratorOptions {
    on_reference_basis(DataOrchestratorOptions::against_reference_enemy())
}
