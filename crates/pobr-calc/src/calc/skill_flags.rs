//! Pure skill-type flag and identifier helpers backed only by `pobr_data`.

use pobr_data::prelude::*;

/// Maps skill-type names to the modifier flag bits (`Attack`, `Spell`, `Melee`,
/// `Projectile`, `Area`, and `Hit`).
pub fn skill_type_flags(skill_types: &[String]) -> ModFlags {
    let mut flags = ModFlags::NONE;
    for t in skill_types {
        match t.as_str() {
            "Attack" => flags |= ModFlags::ATTACK,
            "Spell" => flags |= ModFlags::SPELL,
            "Melee" => flags |= ModFlags::MELEE,
            "Projectile" | "ProjectilesFromUser" => flags |= ModFlags::PROJECTILE,
            "Area" | "AreaSpell" => flags |= ModFlags::AREA,
            _ => {}
        }
    }
    if skill_types
        .iter()
        .any(|t| matches!(t.as_str(), "Attack" | "Damage" | "Hit" | "Projectile"))
    {
        flags |= ModFlags::HIT;
    }
    flags
}

/// The keywords a skill of these types answers to: what "Damage with
/// Warcries", "with Fire Skills", "of Movement Skills" or "Curse Skills"
/// ask of the skill.
pub fn skill_keyword_flags(
    types: impl std::borrow::Borrow<SkillTypes>,
    table: &SkillTypeTable,
) -> KeywordFlags {
    use pobr_data::skill::SkillTypes as T;
    let types = types.borrow();
    const BY_TYPE: [(T, KeywordFlags); 13] = [
        (T::AURA, KeywordFlags::AURA),
        (T::APPLIES_CURSE, KeywordFlags::CURSE),
        (T::WARCRY, KeywordFlags::WARCRY),
        (T::MOVEMENT, KeywordFlags::MOVEMENT),
        (T::VAAL, KeywordFlags::VAAL),
        (T::PHYSICAL, KeywordFlags::PHYSICAL),
        (T::FIRE, KeywordFlags::FIRE),
        (T::COLD, KeywordFlags::COLD),
        (T::LIGHTNING, KeywordFlags::LIGHTNING),
        (T::CHAOS, KeywordFlags::CHAOS),
        (T::THROWS_TRAP, KeywordFlags::TRAP),
        (T::TRAPPED, KeywordFlags::TRAP),
        (T::REMOTE_MINED, KeywordFlags::MINE),
    ];
    BY_TYPE
        .iter()
        .filter(|(ty, _)| table.intersects(types, ty))
        .fold(KeywordFlags::NONE, |flags, (_, keyword)| flags | *keyword)
}

/// Converts a CamelCase skill id (`RaiseZombiePlayer`) into its lowercase
/// spaced name (`raise zombie`).
pub fn skill_name_from_id(skill_id: &str) -> String {
    let stem = skill_id.trim_suffix("Player");
    let mut out = String::with_capacity(stem.len() + 4);
    for (i, ch) in stem.chars().enumerate() {
        if ch.is_ascii_uppercase() && i > 0 {
            out.push(' ');
        }
        out.push(ch.to_ascii_lowercase());
    }
    out
}
