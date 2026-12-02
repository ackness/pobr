#![allow(clippy::all)]

#[path = "support/tables.rs"]
mod support;

#[path = "offence/crit.rs"]
mod crit;
#[path = "offence/crit_formula.rs"]
mod crit_formula;
#[path = "offence/crit_pass.rs"]
mod crit_pass;
#[path = "offence/crossbow_reload.rs"]
mod crossbow_reload;
#[path = "offence/damage_double_dip.rs"]
mod damage_double_dip;
#[path = "offence/lucky_can_deal.rs"]
mod lucky_can_deal;
#[path = "offence/scaled_damage.rs"]
mod scaled_damage;
#[path = "offence/skill_mechanics.rs"]
mod skill_mechanics;
#[path = "offence/skill_use_time.rs"]
mod skill_use_time;
#[path = "offence/trigger.rs"]
mod trigger;
