//! PoBR-owned PoE2 trigger rules and optional `overlay/trigger_configs.json`
//! compatibility/patch loader (schema in [`pobr_data::catalog::triggers`]).
//!
//! Consumer: `pobr-build`'s `BuildData::load` seeds its trigger recognition
//! index from [`owned_trigger_configs`] and layers any optional
//! `overlay/trigger_configs.json` (legacy packs or user patches) on top.

use pobr_data::catalog::triggers::{
    TriggerConfigDef, TriggerConfigsDef, TriggerKeyDef, TriggerSkillCondDef,
};

use crate::{GameData, LoadError};

fn meta_trigger(name: &str, effect_id: &str) -> TriggerConfigDef {
    TriggerConfigDef {
        key: TriggerKeyDef {
            kind: "triggered_by".to_owned(),
            name: name.to_owned(),
        },
        trigger_name: None,
        trigger_on_use: false,
        use_cast_rate: false,
        source_skill_cond: None,
        triggered_skill_cond: None,
        source_skill_name: None,
        requires_main_skill_name: None,
        trigger_chance_stat: None,
        source_rate_stat: None,
        cooldown_override_s: None,
        trigger_rate_cap_override: None,
        global_trigger: false,
        source_is_self: false,
        source_rate_is_final: false,
        ignores_tick_rate: false,
        assuming_every_hit_kills: false,
        ignore_source_rate: false,
        trigger_on_crit: false,
        requires_condition: None,
        match_effect_ids: vec![effect_id.to_owned()],
        handler_id: None,
        note: None,
        vendor_ref: String::new(),
        verified: true,
    }
}

/// PoBR-owned PoE2 meta trigger rules, sorted ascending by `key.name`.
///
/// The seven active Energy meta families use native Energy calculation in
/// `pobr_rules::skill_env::triggers`; these five rules supply non-Energy
/// meta recognition, `Triggered` skill-type backfilling, and reference-basis
/// (`energy_triggers = false`) fallback behavior without reading a frozen
/// compatibility file.
pub fn owned_trigger_configs() -> TriggerConfigsDef {
    let mut cast_on_crit = meta_trigger("cast on critical", "MetaCastOnCritPlayer");
    cast_on_crit.trigger_on_crit = true;
    cast_on_crit.source_skill_cond = Some(TriggerSkillCondDef {
        any_skill_types: vec!["Attack".to_owned()],
        ..Default::default()
    });
    cast_on_crit.note = Some(
        "Reference-basis CoC trigger rule; normal mode uses native Energy calculation.".into(),
    );

    let mut cast_on_melee_kill = meta_trigger("cast on melee kill", "MetaCastOnMeleeKillPlayer");
    cast_on_melee_kill.assuming_every_hit_kills = true;
    cast_on_melee_kill.requires_condition = Some("KilledRecently".to_owned());
    cast_on_melee_kill.source_skill_cond = Some(TriggerSkillCondDef {
        any_skill_types: vec!["Melee".to_owned()],
        ..Default::default()
    });

    let mut cast_when_damage_taken =
        meta_trigger("cast when damage taken", "MetaCastWhenDamageTakenPlayer");
    cast_when_damage_taken.global_trigger = true;
    cast_when_damage_taken.source_is_self = true;

    let mut cast_when_stunned = meta_trigger("cast when stunned", "MetaCastWhenStunnedPlayer");
    cast_when_stunned.global_trigger = true;
    cast_when_stunned.source_is_self = true;
    cast_when_stunned.trigger_chance_stat = Some("chanceToTriggerOnStun".to_owned());

    let mut cast_while_channelling =
        meta_trigger("cast while channelling", "MetaCastWhileChannellingPlayer");
    cast_while_channelling.handler_id = Some("trigger:cwc_handler".to_owned());

    TriggerConfigsDef {
        configs: vec![
            cast_on_crit,
            cast_on_melee_kill,
            cast_when_damage_taken,
            cast_when_stunned,
            cast_while_channelling,
        ],
    }
}

impl GameData {
    /// Loads an optional `overlay/trigger_configs.json` override (legacy data
    /// packs or user patches; `_meta` is ignored by serde). Returns `Ok(None)`
    /// when the file is absent, which is the normal state for current packs
    /// backed by [`owned_trigger_configs`].
    pub fn trigger_configs(&self) -> Result<Option<TriggerConfigsDef>, LoadError> {
        match self.load_json_at::<TriggerConfigsDef>(self.overlay_path("trigger_configs.json")) {
            Ok(def) => Ok(Some(def)),
            Err(LoadError::Io { ref source, .. })
                if source.kind() == std::io::ErrorKind::NotFound =>
            {
                Ok(None)
            }
            Err(e) => Err(e),
        }
    }
}
