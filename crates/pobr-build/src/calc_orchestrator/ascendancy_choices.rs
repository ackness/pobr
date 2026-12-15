//! Selected 1.0 ascendancy effects. PassiveSkills contains the choices in
//! separate rows which are absent from the graph of allocatable parents.
//! Never look up an effect ID as though it were a second allocated node.

use super::sources::{GEM_PROPERTY_READER, LineFate, SourceWriter};
use crate::{Build, BuildData};
use pobr_calc::{ModTag, Modifier};
use pobr_data::modifier::{ModFlags, ModType};
use pobr_data::passive_tree::NodeId;
use pobr_data::source::ModifierSource;
use pobr_rules::ingest::passive::node_source;

fn selected(
    build: &Build,
    data: &BuildData,
    parent: u32,
    slug: &str,
    ascendancy: &str,
) -> Option<u32> {
    let node = NodeId(parent);
    let effect = build.tree.variant_overrides.get(&node)?;
    (data.constants.poe_1_0_enemy_rules
        && build.character.ascendancy_name == ascendancy
        && build.tree.allocated_nodes.contains(&node)
        && data.passive_nodes.get(&parent)?.id == slug)
        .then_some(*effect)
}

// PassiveSkills 7152–7154: strength/dexterity/intelligence_skill_gem_level_+.
// Feed the existing gem requirement filter before resolving level rows.
pub(super) fn implant(build: &Build, data: &BuildData) -> Option<&'static str> {
    match selected(
        build,
        data,
        60287,
        "AscendancyMercenary3Notable2",
        "Gemling Legionnaire",
    )? {
        32952 => Some("+2 to Level of all Skills with a Strength requirement"),
        63259 => Some("+2 to Level of all Skills with a Dexterity requirement"),
        37397 => Some("+2 to Level of all Skills with an Intelligence requirement"),
        _ => None,
    }
}

fn add(session: &mut SourceWriter, parent: u32, text: &str, modifier: Modifier) {
    let source = node_source(parent, true);
    session.note_line(&source, text, LineFate::Parsed);
    session.add_modifiers([modifier.with_origin(ModifierSource::new(source).with_raw_text(text))]);
}

pub(super) fn inject(session: &mut SourceWriter, build: &Build, data: &BuildData) {
    if build.tree.variant_overrides.is_empty() {
        return;
    }
    if let Some(text) = implant(build, data) {
        session.note_line(
            &node_source(60287, true),
            text,
            LineFate::ReadBy(GEM_PROPERTY_READER),
        );
    }

    // PassiveSkills 7087–7088. Both repeat the parent's Glory line, which
    // has already been processed. The single-enemy restriction is exact.
    if let Some(effect @ (48839 | 996)) =
        selected(build, data, 52121, "AscendancyDuelist2Notable9", "Knight")
    {
        let justice = effect == 48839;
        let damage = Modifier::number("Damage", ModType::More, 15.0);
        let taken = Modifier::number("DamageTaken", ModType::More, -15.0);
        let (single, surrounded, single_text, surrounded_text) = if justice {
            (
                damage,
                taken,
                "15% more Damage while a single Rare or Unique enemy is in your Presence",
                "15% less Damage taken while Surrounded",
            )
        } else {
            (
                taken,
                damage,
                "15% less Damage taken while a single Rare or Unique enemy is in your Presence",
                "15% more Damage while Surrounded",
            )
        };
        let one = |upper| ModTag::MultiplierThreshold {
            var: "NearbyRareOrUniqueEnemies".into(),
            threshold: 1.0,
            upper,
        };
        add(
            session,
            52121,
            single_text,
            single.with_tag(one(false)).with_tag(one(true)),
        );
        add(
            session,
            52121,
            surrounded_text,
            surrounded.with_tag(ModTag::condition("Surrounded", false)),
        );
    }

    // PassiveSkills 7389–7390. The game descriptions give the 3.5 m and
    // 7 m endpoints. The distance configuration uses tenths of a metre.
    if let Some(effect @ (59542 | 41875)) = selected(
        build,
        data,
        42416,
        "AscendancyRanger1Notable2_Choice",
        "Deadeye",
    ) {
        let (text, near, far) = if effect == 59542 {
            (
                "Projectiles deal 0% more Hit damage to targets in the first 3.5 metres of their movement, scaling up with distance travelled to reach 20% after 7 metres",
                0.0,
                1.0,
            )
        } else {
            (
                "Projectiles deal 20% more Hit damage to targets in the first 3.5 metres of their movement, scaling down with distance travelled to reach 0% after 7 metres",
                1.0,
                0.0,
            )
        };
        add(
            session,
            42416,
            text,
            Modifier::number("Damage", ModType::More, 20.0)
                .with_flags(ModFlags::PROJECTILE | ModFlags::HIT)
                .with_tag(ModTag::DistanceRamp {
                    ramp: vec![(35.0, near), (70.0, far)],
                }),
        );
    }

    // PassiveSkills 7274. A guaranteed deflection is independent of rating.
    if selected(build, data, 11312, "AscendancyShadow1Notable7", "Assassin") == Some(7897) {
        add(
            session,
            11312,
            "Deflect all Hits while in Stealth",
            Modifier::flag("DeflectAllHits").with_tag(ModTag::condition("InStealth", false)),
        );
    }

    // PassiveSkills 6982–6983. Overflow and the subsequent four seconds
    // of life loss are separate effects from these instantaneous modifiers.
    match selected(
        build,
        data,
        57008,
        "AscendancyDuelist1Style3Choice2Notable3",
        "Master at Arms",
    ) {
        Some(60964) => add(
            session,
            57008,
            "30% less effects of Rage",
            Modifier::number("RageEffect", ModType::More, -30.0),
        ),
        Some(14514) => add(
            session,
            57008,
            "80% less amount of Life Leeched while on Full Life",
            Modifier::number("LifeLeechAmount", ModType::More, -80.0)
                .with_tag(ModTag::condition("FullLife", false)),
        ),
        _ => {}
    }
}
