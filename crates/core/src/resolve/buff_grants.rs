//! Scale active buff grants before routing them to the player and nearby allies.
use std::collections::BTreeMap;

use super::{
    BaseRange, BuffInput, CONFLUX_DAMAGE, Cadigan, LocalBonuses, PKT_MINION, PKT_PLAYER,
    PKT_SKILL_SRC, ResolveCtx, UnsupLog, global_slot, has_ci, is_metadata_implicit, reservation,
};
use crate::{ScenarioVar as V, SkillLevelRecord, SkillStatSetRecord as Skill, StatSlot};

pub(super) struct BannerEffects {
    generic: f64,
    defiance: f64,
    war: f64,
    dread: f64,
    resist: f64,
    regen: f64,
}

impl BannerEffects {
    pub fn take(ctx: &mut ResolveCtx<'_>) -> Self {
        // Consume banner effect modifiers even when no banner buff is active.
        let [generic, defiance, war, dread, resist, regen] = ctx.strip_sums([
            "banner_aura_effect_+%",
            "defiance_banner_aura_effect_+%",
            "war_banner_aura_effect_+%",
            "dread_banner_aura_effect_+%",
            "base_banner_resist_all_elements_%_to_apply",
            "base_banner_life_regeneration_rate_per_minute_%_to_apply",
        ]);
        Self {
            generic,
            defiance,
            war,
            dread,
            resist,
            regen,
        }
    }

    pub fn magnitude(&self, level: &SkillLevelRecord, aura: f64, multiplier: f64) -> f64 {
        let specific = [
            (
                "base_skill_buff_armour_evasion_+%_final_to_apply",
                self.defiance,
            ),
            ("base_skill_buff_attack_damage_+%_final_to_apply", self.war),
            (
                "base_skill_buff_additional_maximum_all_elemental_resistances_%_to_apply",
                self.dread,
            ),
        ]
        .into_iter()
        .find_map(|(id, amount)| {
            level
                .level_stats
                .iter()
                .any(|(s, _)| s == id)
                .then_some(amount)
        })
        .unwrap_or_default();
        (100. + aura + self.generic + specific).max(0.) * multiplier
    }
}

pub(super) struct BuffGrants {
    pub pct: f64,
    pub banner: bool,
    pub aura: bool,
    pub shared: bool,
    pub player: Vec<StatSlot>,
    pub nearby: Vec<StatSlot>,
}

impl BuffGrants {
    pub fn bind_local<'b>(
        &self,
        ctx: &mut ResolveCtx<'_>,
        eff: &str,
        owner: &Skill,
        ss: &'b Skill,
        stats: &mut BTreeMap<&'b str, f64>,
        local: &mut LocalBonuses,
    ) {
        let pack = ctx.pack;
        for id in &ss.implicit_stats {
            if !is_metadata_implicit(id) && !ignored(id) {
                stats.entry(id).or_insert(1.);
            }
        }
        if self.aura && stats.remove("skill_chill_magnitude_is_aura_magnitude") == Some(1.) {
            local.set_aura_chill_pct(self.pct);
        }
        if BuffInput::is_offering(&ss.effect_id) {
            local.offering_effect_pct = self.pct;
        }
        if has_ci(&owner.skill_types, "HasReservation") {
            local.reservation = Some(reservation::tags(&owner.skill_types));
        }
        if ctx.forge.is_some_and(|grant| grant.skill == eff)
            && stats.remove(Cadigan::MARKER).is_some()
        {
            local.waive_base_reservation();
        }
        let glory = has_ci(&ss.skill_types, "CanGainGlory");
        let charges = has_ci(&ss.skill_types, "GeneratesCharges");
        let remnants = has_ci(&ss.skill_types, "GeneratesRemnants");
        stats.retain(|id, v| {
            !(glory && id.contains("glory")
                || charges && id.starts_with("chance_to_gain_1_more_")
                || remnants && id.starts_with("remnant_"))
                || !local.bind(&global_slot(*id, *v), ss, ctx.registry, pack, None)
        });
        if ss.pack_member.is_some() {
            let is_active_pack =
                ctx.out.active_minion.is_some() && ctx.out.selected_skill_id() == Some(eff);
            if is_active_pack && ctx.companion_share.0 > 0. && local.share == 0. {
                local.share = ctx.companion_share.0;
                local.recoup = ctx.companion_share.1;
            }
            let key = "active_skill_minion_life_+%_final";
            if let Some(value) = stats.remove(key) {
                let slot = global_slot(key, value);
                if is_active_pack {
                    ctx.emit_skill(
                        format!("summon:{eff}"),
                        ss,
                        vec![slot],
                        Some(PKT_MINION | PKT_SKILL_SRC),
                    );
                } else if !local.bind(&slot, ss, ctx.registry, pack, None) {
                    stats.insert(key, value);
                }
            }
        }
    }

    pub fn scale(&self, value: f64) -> f64 {
        if self.pct == 100. {
            value
        } else {
            (value * self.pct / 100.).trunc()
        }
    }

    fn push(&mut self, slot: StatSlot, shareable: bool) {
        if self.shared && shareable {
            self.nearby.push(slot);
        } else {
            self.player.push(slot);
        }
    }

    /// Each distinct banner grants whole passive values before they stack.
    pub fn add_banner(&mut self, banner: &BannerEffects) {
        for (id, base) in [
            ("base_resist_all_elements_%", banner.resist),
            ("life_regeneration_rate_per_minute_%", banner.regen),
        ] {
            let amount = (base * self.pct / 100.).floor();
            if amount > 0. {
                self.push(global_slot(id, amount), true);
            }
        }
    }

    fn grant(&mut self, registry: &crate::BindingRegistry, body: &str, value: f64) -> bool {
        let Some(id) = buff_grant(registry, body, self.banner) else {
            return false;
        };
        let resist = matches!(
            body,
            "fire_damage_resistance_%"
                | "cold_damage_resistance_%"
                | "lightning_damage_resistance_%"
                | "additional_maximum_all_elemental_resistances_%"
        );
        let defensive = resist || body == "ailment_threshold_+%_final";
        let amount = if (self.banner || self.aura) && defensive && value > 0. {
            (value * self.pct / 100.).round()
        } else {
            self.scale(value)
        };
        self.push(global_slot(id, amount), resist);
        true
    }

    pub fn apply(
        &mut self,
        ctx: &mut ResolveCtx<'_>,
        source: &str,
        skill: &Skill,
        stats: BTreeMap<&str, f64>,
        has_pack: bool,
    ) {
        let target = &ctx.out.scenario;
        let offering = BuffInput::is_offering(&skill.effect_id);
        for (id, value) in stats.into_iter().filter(|(_, v)| *v != 0.) {
            if let Some(body) = buff_stat_body(id) {
                if !self.grant(ctx.registry, body, value) {
                    ctx.unsup.unbound(source, id, value, "unmodeled_buff_stat");
                }
            } else if let Some(slot) = target.buff_slot(id, self.scale(value)) {
                self.player.push(slot);
            } else if offering {
                let stat = match id {
                    "pain_offering_damage_+%" => "minion_damage_+%",
                    "pain_offering_attack_and_cast_speed_+%" => "minion_attack_and_cast_speed_+%",
                    "power_offering_buff_spell_damage_+%" => "spell_damage_+%",
                    "bone_offering_damage_taken_+%_final" => {
                        if ctx.out.minion.is_none() && !has_pack {
                            ctx.out.resolved_slots += 1;
                            continue;
                        }
                        id
                    }
                    _ if ignored(id) => continue,
                    _ => {
                        ctx.unsup.unbound(source, id, value, "unmodeled_buff_stat");
                        continue;
                    }
                };
                self.player.push(global_slot(stat, self.scale(value)));
            } else if matches!(
                ctx.registry.single_ops(id).as_deref(),
                Some([crate::EffectOp::NoCombatEffect])
            ) {
                self.player.push(global_slot(id, value));
            } else if id == CONFLUX_DAMAGE {
                let reason = if target.vars.contains_key(&V::ConfluxElement) {
                    "invalid_event_input".into()
                } else {
                    V::ConfluxElement.missing()
                };
                ctx.unsup.log(source, id, value, reason);
            } else if BaseRange::channel(id).is_some()
                && has_ci(&skill.skill_types, "DamageOverTime")
            {
                ctx.unsup.log(source, id, value, "complex_mechanic");
            } else if !ignored(id) {
                ctx.unsup.unbound(source, id, value, "unmodeled_buff_stat");
            }
        }
    }

    pub fn emit(self, ctx: &mut ResolveCtx<'_>, source: String, skill: &Skill) {
        if !self.nearby.is_empty() {
            ctx.emit_skill(
                format!("{source}:nearby"),
                skill,
                self.nearby,
                Some(PKT_PLAYER | PKT_MINION),
            );
        }
        ctx.emit_skill(source, skill, self.player, Some(PKT_PLAYER));
    }
}

pub(super) fn ignored(id: &str) -> bool {
    IGNORED_BUFF_STATS.split('|').any(|k| k == id)
}

pub(super) fn buff_stat_body(id: &str) -> Option<&str> {
    id.strip_prefix("base_skill_buff_")
        .or_else(|| id.strip_prefix("base_skill_aura_buff_"))?
        .strip_suffix("_to_apply")
}

// The wrapper says who receives the grant. Reuse the stat's ordinary operation and units.
fn buff_grant(reg: &crate::BindingRegistry, body: &str, banner: bool) -> Option<String> {
    let name = match body {
        "movement_speed_+%" if banner => "base_movement_velocity_+%",
        "banner_accuracy_+%" if banner => "accuracy_rating_+%",
        "all_elements_resistance_%" => "base_resist_all_elements_%",
        "cooldown_recovery_speed_+%" => "base_cooldown_speed_+%",
        "flask_charge_per_min" => "generate_x_charges_for_any_flask_per_minute",
        "recoup_speed_%" => "recoup_speed_+%",
        _ if banner => body.trim_prefix("banner_"),
        _ => body,
    };
    [name.to_owned(), format!("base_{name}")]
        .into_iter()
        .find(|id| {
            reg.single_ops(id).is_some_and(|ops| {
                !ops.is_empty() && ops.iter().all(|op| op.modifies(crate::TargetSel::Player))
            })
        })
}

impl crate::ScenarioInput {
    fn buff_slot(&self, id: &str, mut value: f64) -> Option<StatSlot> {
        let stat = match id {
            CONFLUX_DAMAGE => {
                match self.vars.get(&V::ConfluxElement)? {
                    1. => {
                        // Only average the modifier for an explicitly requested uniform cycle.
                        value /= 3.;
                        "elemental_damage_+%_final"
                    }
                    2. => "lightning_damage_+%_final",
                    3. => "cold_damage_+%_final",
                    4. => "fire_damage_+%_final",
                    _ => return None,
                }
            }
            _ if id.starts_with("gem_barrier_")
                || crate::rules_damage::flat_taken(id).is_some()
                || DIRECT_BUFF_STATS.split('|').any(|k| k == id) =>
            {
                id
            }
            _ => return None,
        };
        Some(global_slot(stat, value))
    }
}

const DIRECT_BUFF_STATS: &str = concat!(
    "skill_alchemists_boon_generate_x_charges_for_any_flask_per_minute|",
    "recovery_from_flasks_applies_to_allies_in_presence_%|",
    "archmage_all_damage_%_to_gain_as_lightning_to_grant_to_non_channelling_spells_per_100_max_mana|",
    "pyromantic_pact_all_damage_%_to_gain_as_fire_to_grant_to_non_channelling_spells_per_100_current_mana|",
    "charge_mastery_skill_speed_+%_with_frenzy_charges|",
    "charge_mastery_crit_chance_+%_with_power_charges|",
    "charge_mastery_armour_evasion_energy_shield_+%_final_with_endurance_charges|",
    "wind_dancer_evasion_rating_+%_final_per_stage|circle_of_power_spell_damage_+%_final_per_stage|",
    "sacred_ground_armour_evasion_energy_shield_+%_final_per_stage|sacred_ground_life_regeneration_for_allies_per_minute_per_stage|",
    "scavenged_plating_armour_+%_final_per_stack|",
    "trinity_damage_+%_final_to_grant_per_50_resonance|",
    "trinity_skill_speed_+%_while_all_resonance_is_at_least_250_to_grant|",
    "remnant_effect_+%|remnant_pickup_range_+%|",
    "scavenged_plating_thorns_minimum_physical_damage|scavenged_plating_thorns_maximum_physical_damage|",
    "skill_overwhelming_pressure_aura_enemy_ailment_threshold_+%_final|",
    "skill_overwhelming_pressure_aura_enemy_stun_threshold_+%_final|",
    "enemies_in_presence_freeze_threshold_+%_final|",
    "skill_base_rage_effect_+%_to_apply|ceaseless_rage_base_rage_regeneration_per_minute|",
    "skill_base_life_loss_%_per_minute_per_rage_while_not_losing_rage_to_apply|",
    "skill_base_ghost_dance_grants_%_evasion_as_es_regeneration_per_minute_if_have_lost_ghost_dance_shroud_recently|",
    "skill_leylines_ward_degeneration_per_minute|skill_leylines_damage_+%_final|skill_igneous_shield_grants_block_chance_+%|",
    "herald_of_blood_bleeding_effect_granted_+%|skill_grants_apply_X_decay_on_hit_with_non_herald_attacks|",
    "skill_grants_%_of_physical_hit_damage_you_deal_causes_additional_blood_loss|",
    "skill_grants_leech_%_blood_loss_of_target_on_kill|skill_grants_leech_life_equal_to_%_blood_loss_consumed|",
    "archmage_max_mana_permyriad_to_add_to_non_channelled_spell_mana_cost|",
    "pyromantic_pact_max_mana_permyriad_to_add_to_non_channelled_spell_mana_cost|",
    "skill_mana_degeneration_per_minute|",
    "empower_barrage_base_number_of_barrage_repeats|",
    "empower_barrage_damage_-%_final_with_repeated_projectiles|",
    "demon_form_spell_damage_+%_final_per_stack|",
    "demon_form_grants_cast_speed_+%|",
    "skill_buff_grants_jagged_edge_melee_attack_minimum_added_physical_damage|",
    "skill_buff_grants_jagged_edge_melee_attack_maximum_added_physical_damage|",
    "skill_buff_grants_base_darkness_regeneration_per_minute_if_have_crit_recently|",
    "skill_buff_grants_skills_count_as_consuming_darkness_amount_+%|",
    "harvester_minion_resummon_speed_+%_final"
);
const IGNORED_BUFF_STATS: &str = concat!(
    "active_skill_base_area_of_effect_radius|",
    "base_deal_no_damage_over_time|",
    "skill_leylines_density_per_myriad|skill_leylines_minimum_distance_between_leyline_ground_units|",
    "skill_leylines_respawn_time_ms|skill_leylines_reveal_radius|",
    "skill_tracks_mana_in_chunks_of_100|skill_tracks_high_mana|",
    "spell_cast_time_cannot_be_modified|skill_cannot_be_stunned|",
    "wild_beast_energy_per_hit|wild_beast_maximum_energy|",
    "trinity_resonance_decay_delay_ms|trinity_resonance_loss_per_second|trinity_resonance_to_grant|trinity_loss_per_hit|",
    "base_cultural_banner_initial_spawned_object_count|",
    "active_skill_ignite_proliferation_delay_ms|",
    "active_skill_ignore_setting_aim_stance|",
    "base_osm_duration|",
    "movement_speed_+%_final_while_performing_action|movement_speed_acceleration_+%_per_second_while_performing_action|",
    "movement_speed_while_performing_action_locked_duration_%"
);
