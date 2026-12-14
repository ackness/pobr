//! skill/minions — summoning-gem recognition and minion wiring.
//!
//! Thin wrapper: the semantics moved to `pobr_rules::skill_env::spawn_minions` (the
//! engine-semantics layer); this assembles the GemProperty level bonuses from
//! `Build`/`BuildData` and delegates. What the character grants its minions
//! is read from its modifiers, which every source has written by then.

use pobr_rules::session::CalculationSession;

use super::super::selection_memo::SelectionScope;

pub(in crate::calc_orchestrator) fn spawn_minions(
    session: &mut CalculationSession,
    scope: SelectionScope<'_>,
) {
    let (build, data) = (scope.build, scope.data);
    let bonuses = scope.gem_property_bonuses();
    let main_skill =
        super::resolve::resolve_main_skill(scope).and_then(|(_, selected_group, _, _)| {
            let group_index = build
                .enabled_socket_groups()
                .position(|group| std::ptr::eq(group, selected_group))?;
            let effect = super::resolve::selected_group_effect(data, selected_group)?;
            Some((group_index, effect))
        });
    pobr_rules::skill_env::spawn_minions(
        session,
        &scope,
        data,
        bonuses,
        build,
        main_skill,
        super::resolve::gemling_quality_flag(build, data),
    );
    // "... equal to ... your main hand Weapon's damage" includes its local
    // elemental and chaos damage, as well as physical damage.
    if let Some(item) =
        pobr_rules::skill_env::EquipmentView::item(build, pobr_data::item::EquipmentSlot::Weapon1)
        && let Some(weapon) = pobr_rules::skill_env::weapon_item_contribution(item, data)
    {
        use pobr_data::constants::DamageType;
        let mut damage = vec![(DamageType::Physical, weapon.phys_min, weapon.phys_max)];
        for kind in [
            DamageType::Fire,
            DamageType::Cold,
            DamageType::Lightning,
            DamageType::Chaos,
        ] {
            let (min, max) = pobr_item::local::weapon_local_added_damage(item, kind);
            if min != 0.0 || max != 0.0 {
                damage.push((kind, min, max));
            }
        }
        session.set_main_hand_weapon_damage_components(damage);
    }
}
