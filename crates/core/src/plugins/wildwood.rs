//! Each distinct equipped charm grants one passive bonus, including disabled charms.
use std::collections::BTreeSet;

use crate::{GamePack, SourcePacket, resolve::global_slot};

pub(crate) const GRANT: &str = "gain_wildwood_empowerment_bonus_per_charm";

// International base names and native template suffixes. Values come from BuffTemplates.
#[rustfmt::skip]
const UNIQUE: &[(&str, &str)] = &[
    ("Thawing","NascentHope"), ("Staunching","SanguisHeroum"), ("Antidote","ArakaalisGift"),
    ("Dousing","BeirasAnguish"), ("Grounding","TheBlackCat"), ("Stone","ForUtopia"),
    ("Silver","FallOfTheAxe"), ("Ruby","NgamahusChosen"), ("Sapphire","BreathOfTheMountains"),
    ("Topaz","ValakosRoar"), ("Amethyst","ForsakenBangle"), ("Golden","RiteOfPassage"),
];

pub(crate) fn expand<'a>(
    source: &SourcePacket,
    pack: &GamePack,
    charms: impl Iterator<Item = (&'a str, Option<bool>)>,
) -> Option<SourcePacket> {
    let i = source
        .slots
        .iter()
        .position(|s| s.stat_id == GRANT && s.value == 1.)?;
    let mut keys = BTreeSet::new();
    for (id, unique) in charms {
        let base = pack.base_item(id)?.name.strip_suffix(" Charm")?;
        keys.insert(if unique? {
            UNIQUE.iter().find(|(k, _)| *k == base)?.1
        } else {
            base
        });
    }
    if keys.is_empty() {
        return None;
    }
    let mut packet = source.clone();
    packet.slots.remove(i);
    for key in keys {
        let buff = pack
            .buff_templates
            .get(&format!("WildwoodEmpowerment{key}"))?;
        if buff.duration != 0. || buff.stats.is_empty() {
            return None;
        }
        packet.slots.extend(
            buff.stats
                .iter()
                .map(|(k, &v)| global_slot(k, f64::from(v))),
        );
    }
    Some(packet)
}
