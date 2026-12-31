"""Public mechanism expectations. Change pinned values only after reviewing the native patch."""

from typing import NamedTuple

PATCH = "1.0.1.2.2"

# Item text is deliberately minimal. A test exercises the named rule, not the entire unique.
YOKE = """Rarity: UNIQUE
Yoke of Suffering
Bloodstone Amulet
Implicits: 0
Enemies take 20% increased Damage for each Elemental Ailment type among
your Ailments on them"""
TOUCH = "Rarity: UNIQUE\nKalandra's Touch\nRing\nImplicits: 0\nReflects opposite Ring"
INGENUITY = """Rarity: UNIQUE
Ingenuity
Utility Belt
Implicits: 0
25% increased bonuses gained from left Equipped Ring
50% increased bonuses gained from right Equipped Ring"""
MAGEBLOOD = """Rarity: UNIQUE
Mageblood
Utility Belt
Implicits: 0
All Mage's Legacies have 50% increased effect per duplicate Mage's Legacy you have"""
SPECTRUM = """Rarity: UNIQUE
Grand Spectrum
Sapphire
Implicits: 0
+6% to all Elemental Resistances per socketed Grand Spectrum"""
PRISM = "Rarity: UNIQUE\nPrism of Belief\nDiamond\nImplicits: 0\n+1 to Level of all Spark Skills"


class Case(NamedTuple):
    category: str
    name: str
    before: dict
    after: dict
    metric: str
    operation: str
    expected: float
    subject: str
    basis: str
    tolerance: float = 1e-6


def library():
    cases = []

    def pair(category, subject, basis, before, after, *checks, tolerance=1e-6):
        for name, metric, operation, expected in checks:
            cases.append(Case(category, name, before, after, metric, operation, expected,
                              subject, basis, tolerance))

    # Change one modifier at a time on the same base. Secondary resource effects are separate rules.
    for stat, text, metric, amount, control in [
        ("additional_strength", "+10 to Strength", "strength", 10, "dexterity"),
        ("additional_dexterity", "+12 to Dexterity", "dexterity", 12, "intelligence"),
        ("additional_intelligence", "+14 to Intelligence", "intelligence", 14, "strength"),
        ("base_maximum_life", "+80 to maximum Life", "max_life", 80, "max_mana"),
        ("base_maximum_mana", "+60 to maximum Mana", "max_mana", 60, "max_life"),
        ("base_spirit", "+30 to Spirit", "spirit", 30, "max_mana"),
        ("base_fire_damage_resistance_%", "+22% to Fire Resistance", "fire_res", 22, "cold_res"),
        ("base_cold_damage_resistance_%", "+24% to Cold Resistance", "cold_res", 24, "lightning_res"),
        ("base_lightning_damage_resistance_%", "+26% to Lightning Resistance", "lightning_res", 26, "fire_res"),
        ("base_chaos_damage_resistance_%", "+18% to Chaos Resistance", "chaos_res", 18, "cold_res"),
        ("base_movement_velocity_+%", "20% increased Movement Speed", "movement_speed", 20, "strength"),
    ]:
        pair("affix", stat, text, {"ring": ""}, {"ring": text},
             (metric, metric, "delta", amount), (metric + "_isolation", control, "delta", 0))
    pair("affix", "additional_strength", "An extra ten points on the same roll.",
         {"ring": "+10 to Strength"}, {"ring": "+20 to Strength"},
         ("strength_roll", "strength", "delta", 10))
    for pool, amount in [("life", 80), ("mana", 60)]:
        reward = {pool + "_reward": True}
        pair("affix", "base_maximum_" + pool, "The corresponding 5% campaign bonus also scales the flat roll.",
             dict(reward, ring=""), dict(reward, ring=f"+{amount} to maximum {pool.title()}"),
             (pool + "_quest", "max_" + pool, "delta", amount * 1.05))
    pair("affix", "base_resist_all_elements_%", "All three elements, excluding Chaos.",
         {"ring": ""}, {"ring": "+12% to all Elemental Resistances"},
         *((f"all_res_{k}", k + "_res", "delta", 0 if k == "chaos" else 12)
           for k in ("fire", "cold", "lightning", "chaos")))
    for name, stat, text, metric, expected in [
        ("spell", "spell_damage_+%", "20% increased Spell Damage", "main_hand_avg_hit", 1.2),
        ("cast", "base_cast_speed_+%", "15% increased Cast Speed", "combined_aps", 1.15),
    ]:
        other = "combined_aps" if metric == "main_hand_avg_hit" else "main_hand_avg_hit"
        pair("affix", stat, text, {"ring": ""}, {"ring": text},
             (name + "_bonus", metric, "ratio", expected),
             (name + "_isolation", other, "ratio", 1))
    pair("affix", "base_cast_speed_+%", "Two increased speed bonuses add before more modifiers.",
         {"ring": "10% increased Cast Speed"}, {"ring": "10% increased Cast Speed\n20% increased Cast Speed"},
         ("cast_additive", "combined_aps", "ratio", 1.30 / 1.10))
    pair("affix", "base_fire_damage_resistance_%", "Only five points remain before the default 75% cap.",
         {"ring": "+70% to Fire Resistance"}, {"ring": "+90% to Fire Resistance"},
         ("fire_res_cap", "fire_res", "delta", 5))

    # Composite rolls affect several observables. Verify all the recipients and the exclusions.
    attributes = ("strength", "dexterity", "intelligence")
    for group in (attributes, attributes[:2], attributes[::2], attributes[1:]):
        name = "all_attributes" if group == attributes else "_and_".join(group)
        text = "all Attributes" if group == attributes else " and ".join(k.title() for k in group)
        pair("affix", "additional_" + name, "Ten points to each named attribute.",
             {"ring": ""}, {"ring": f"+10 to {text}"},
             *((name + "_" + k, k, "delta", 10 if k in group else 0) for k in attributes))
    for element in ("fire", "cold", "lightning"):
        pair("affix", element + "_and_chaos_damage_resistance_%", "Two resistances share one roll.",
             {"ring": ""}, {"ring": f"+15% to {element.title()} and Chaos Resistances"},
             *((element + "_chaos_" + k, k + "_res", "delta", 15 if k in (element, "chaos") else 0)
               for k in ("fire", "cold", "lightning", "chaos")))
        for amount in (30, 90):
            text = f"+{amount}% to {element.title()} Resistance"
            pair("affix", f"base_maximum_{element}_damage_resistance_%",
                 "Raising the cap by two only affects an overcapped resistance.",
                 {"ring": text}, {"ring": text + f"\n+2% to Maximum {element.title()} Resistance"},
                 (f"{element}_max_{amount}", element + "_res", "delta", 2 if amount > 75 else 0))
    for element, skill, lo, hi in [
        ("cold", "CometPlayer", 1968, 2262), ("fire", "FireballPlayer", 665, 755),
        ("lightning", "ArcPlayer", 616, 700),
    ]:
        other = "ArcPlayer" if element == "cold" else "CometPlayer"
        for label in (element, element + "_spell"):
            text = "+1 to Level of all " + label.replace("_", " ").title() + " Skills"
            for host in (skill, other):
                pair("affix", label + "_skill_gem_level_+", f"Matching level 20/21 base sums {lo}/{hi}.",
                     {"ring": "", "skill": host}, {"ring": text, "skill": host},
                     (label + "_level_" + host, "main_hand_avg_hit", "ratio", hi / lo if host == skill else 1))
        for host in (skill, other):
            pair("affix", element + "_damage_+%", "A single-element spell only scales its own damage type.",
                 {"ring": "", "skill": host}, {"ring": f"20% increased {element.title()} Damage", "skill": host},
                 (element + "_damage_" + host, "main_hand_avg_hit", "ratio", 1.2 if host == skill else 1))
    for name, text, skill, ratio in [
        ("spell", "Spell ", "CometPlayer", 2262 / 1968),
        ("all", "", "ArcPlayer", 700 / 616),
        ("projectile", "Projectile ", "SparkPlayer", 255 / 227),
    ]:
        pair("affix", name + "_skill_gem_level_+", "One extra gem level on a matching spell.",
             {"skill": skill, "ring": ""}, {"skill": skill, "ring": f"+1 to Level of all {text}Skills"},
             (name + "_level", "main_hand_avg_hit", "ratio", ratio),
             (name + "_level_rate", "combined_aps", "ratio", 1))
    for element in ("cold", "lightning", "fire", "chaos", "physical"):
        pair("affix", "non_skill_base_all_damage_%_to_gain_as_" + element,
             "Gain one fifth of the original hit at zero resistance and armour.",
             {"ring": "", "enemy_armour": 0},
             {"ring": f"Gain 20% of Damage as Extra {element.title()} Damage", "enemy_armour": 0},
             (element + "_extra", "main_hand_avg_hit", "ratio", 1.2),
             (element + "_extra_rate", "combined_aps", "ratio", 1))
    for name, stat, text, host, metric in [
        ("elemental", "elemental_damage_+%", "Elemental Damage", "CometPlayer", "main_hand_avg_hit"),
        ("projectile", "projectile_damage_+%", "Projectile Damage", "SparkPlayer", "main_hand_avg_hit"),
        ("skill_speed", "skill_speed_+%", "Skill Speed", "CometPlayer", "combined_aps"),
        ("area", "base_skill_area_of_effect_+%", "Area of Effect", "CometPlayer", "area_of_effect"),
        ("duration", "skill_effect_duration_+%", "Skill Effect Duration", "SparkPlayer", "skill_duration"),
    ]:
        pair("affix", stat, "No other increases in this modifier group.",
             {"skill": host, "ring": ""}, {"skill": host, "ring": "20% increased " + text},
             ("affix_" + name, metric, "ratio", 1.2))
    for name, stat, label in [
        ("critical", "critical_strike_chance_+%", "Critical Hit Chance"),
        ("spell_critical", "spell_critical_strike_chance_+%", "Critical Hit Chance for Spells"),
        ("critical_bonus", "base_critical_strike_multiplier_+", "Critical Damage Bonus"),
    ]:
        # Comet has 13% base crit and the unmodified critical bonus is 100%.
        pair("affix", stat, "Only the critical contribution increases by half.",
             {"ring": ""}, {"ring": "50% increased " + label},
             (name + "_expected_hit", "main_hand_avg_hit", "ratio", (1 + .13 * 1.5) / 1.13))

    for name, base, native, flat, inc, stat, label in [
        ("armour", "Rough Greaves", 22, "local_base_physical_damage_reduction_rating",
         "local_physical_damage_reduction_rating_+%", "Armour", "Armour"),
        ("evasion", "Rawhide Boots", 15, "local_base_evasion_rating",
         "local_evasion_rating_+%", "Evasion Rating", "Evasion Rating"),
        ("max_es", "Straw Sandals", 14, "local_energy_shield",
         "local_energy_shield_+%", "maximum Energy Shield", "Energy Shield"),
    ]:
        boots = f"Rarity: RARE\nSample\n{base}\nImplicits: 0"
        bonus = boots + f"\n+20 to {stat}"
        pair("affix", flat, f"Twenty flat points on {base} before local scaling.",
             {"boots": boots}, {"boots": bonus},
             (name + "_local_flat", name, "delta", 20), (name + "_flat_isolation", "max_life", "delta", 0))
        pair("affix", inc, f"Doubling the local base ({native}) and the flat bonus (20).",
             {"boots": bonus}, {"boots": bonus + f"\n100% increased {label}"},
             (name + "_local_scale", name, "delta", native + 20))
    for pool in ("life", "mana"):
        pair("affix", f"maximum_{pool}_+%", "An unmodified resource pool scales with the percentage increase.",
             {"ring": ""}, {"ring": f"20% increased maximum {pool.title()}"},
             (pool + "_scale", "max_" + pool, "ratio", 1.2))
    pair("affix", "base_maximum_energy_shield", "Flat global energy shield, without a local base.",
         {"ring": ""}, {"ring": "+40 to maximum Energy Shield"}, ("global_es", "max_es", "delta", 40))
    pair("affix", "maximum_energy_shield_+%", "The percentage applies to all forty points from the other ring.",
         {"ring": "", "other_ring": "+40 to maximum Energy Shield"},
         {"ring": "20% increased maximum Energy Shield", "other_ring": "+40 to maximum Energy Shield"},
         ("global_es_scale", "max_es", "delta", 8))

    # 45–75 plus 80–175 gives 125–250. Both ends stay integral at 312% and after a 20% increase.
    bow = "Rarity: RARE\nSample\nHeavy Bow\nImplicits: 0\nAdds 80 to 175 Physical Damage\nYour Hits can't be Evaded"
    attack = dict(skill="MeleeBowPlayer", weapon=bow, enemy_armour=0)
    pair("affix", "local_critical_strike_chance_+%", "A 50% local increase changes 5% base crit to 7.5%.",
         attack, dict(attack, weapon=bow + "\n50% increased Critical Hit Chance"),
         ("weapon_crit_hit", "main_hand_avg_hit", "ratio", 1.075 / 1.05),
         ("weapon_crit_speed", "combined_aps", "ratio", 1))
    pair("affix", "local_attack_speed_+%", "20% reduced local speed changes the rate only.",
         attack, dict(attack, weapon=bow + "\n20% reduced Attack Speed"),
         ("weapon_speed_rate", "combined_aps", "ratio", .8),
         ("weapon_speed_hit", "main_hand_avg_hit", "ratio", 1))
    quiver = "Rarity: RARE\nSample\nVolant Quiver\nImplicits: "
    amulet = "Rarity: RARE\nSample\nAmber Amulet\nImplicits: 0"
    fletching = dict(attack, amulet=amulet + "\nAllocates Feathered Fletching")
    for label, setup, expected in [("plain", attack, 1), ("fletching", fletching, 1.2)]:
        pair("affix", "base_arrow_speed_+%", "Only Feathered Fletching transfers Arrow Speed to bow damage.",
             dict(setup, quiver=quiver + "0"), dict(setup, quiver=quiver + "1\n20% increased Arrow Speed"),
             ("arrow_speed_hit_" + label, "main_hand_avg_hit", "ratio", expected),
             ("arrow_speed_rate_" + label, "combined_aps", "ratio", 1))
    pair("affix", "base_projectile_speed_+%", "A generic projectile speed roll exercises the same bow passive.",
         dict(fletching, ring=""), dict(fletching, ring="20% increased Projectile Speed"),
         ("fletching_projectile_speed", "main_hand_avg_hit", "ratio", 1.2))
    # Level 3 Essence Drain has 8–16 base Chaos damage, so both converted endpoints are integers.
    for element, skill, level, ratio in [("cold", "CometPlayer", 20, .75), ("chaos", "EssenceDrainPlayer", 3, .75),
                                         ("fire", "FireballPlayer", 20, 1)]:
        pair("affix", "keystone_avatar_of_fire", "Convert 75% of each non-Fire hit and suppress the remainder.",
             dict(skill=skill, level=level, amulet=amulet), dict(skill=skill, level=level, amulet=amulet + "\nAvatar of Fire"),
             ("avatar_" + element, "main_hand_avg_hit", "ratio", ratio))

    # Sum of the minimum and maximum of each primary spell at levels 19 and 20.
    # The factor 1/2 cancels. No added damage, infusions, charges or level modifiers.
    for name, skill, lo, hi in [
        ("comet", "CometPlayer", 685 + 1027, 787 + 1181),
        ("arc", "ArcPlayer", 27 + 514, 31 + 585),
        ("spark", "SparkPlayer", 10 + 193, 11 + 216),
        ("fireball", "FireballPlayer", 233 + 350, 266 + 399),
        ("frostbolt", "FrostboltPlayer", 127 + 190, 144 + 216),
        ("ice_nova", "IceNovaPlayer", 116 + 173, 131 + 196),
        ("ball_lightning", "BallLightningPlayer", 6 + 105, 6 + 119),
    ]:
        pair("skill", skill, f"Native level 19/20 base sums {lo}/{hi}, unchanged cast time.",
             {"skill": skill, "level": 19}, {"skill": skill, "level": 20},
             (name + "_base", "main_hand_avg_hit", "ratio", hi / lo),
             (name + "_speed", "combined_aps", "ratio", 1))
    pair("skill", "CometPlayer", "50% Cold resistance halves an unpenetrated pure Cold hit.",
         {}, {"cold_resist": 50}, ("comet_cold_resist", "main_hand_avg_hit", "ratio", .5))
    for chilled in (False, True):
        pair("skill", "IceNovaPlayer", "Quality adds 1% more damage per point only against chilled targets.",
             {"skill": "IceNovaPlayer", "chilled": chilled},
             {"skill": "IceNovaPlayer", "chilled": chilled, "quality": 20},
             ("nova_quality_" + ("chilled" if chilled else "normal"), "main_hand_avg_hit", "ratio",
              1.2 if chilled else 1))
    for choice, name, ratio in [(1, "mean", 1 + .59 / 3), (2, "lightning", 1), (3, "cold", 1.59), (4, "fire", 1)]:
        pair("skill", "ElementalConfluxPlayer", "Level 20 grants 59% more to the selected element. Comet is cold.",
             {}, {"buff": "ElementalConfluxPlayer", "element": choice},
             ("conflux_" + name, "main_hand_avg_hit", "ratio", ratio))
    pair("skill", "ElementalConfluxPlayer", "20 quality adds ten points to the chosen bonus.",
         {}, {"buff": "ElementalConfluxPlayer", "element": 3, "buff_quality": 20},
         ("conflux_quality", "main_hand_avg_hit", "ratio", 1.69))
    breach = dict(buff="IntoTheBreachPlayer", buff_level=1)
    for count in (1, 5, 10):
        pair("skill", "IntoTheBreachPlayer", "Level 1 has no extra remnant effect. Each stack adds 7% as Chaos.",
             dict(breach, flames=0), dict(breach, flames=count),
             (f"purple_{count}", "main_hand_avg_hit", "ratio", 1 + .07 * count))

    for name, support, ratio in [
        ("rapid_casting_i", "SupportRapidCastingPlayer", 1.15),
        ("rapid_casting_ii", "SupportRapidCastingPlayerTwo", 1.20),
    ]:
        pair("support", support, "Increased cast speed on an unmodified spell.", {}, {"support": support},
             (name, "combined_aps", "ratio", ratio),
             ("rapid_casting_hit" if ratio == 1.2 else "rapid_casting_i_hit", "main_hand_avg_hit", "ratio", 1))
    pair("support", "SupportConsideredCastingPlayer", "35% more spell damage and 15% less cast speed.",
         {}, {"support": "SupportConsideredCastingPlayer"},
         ("considered_hit", "main_hand_avg_hit", "ratio", 1.35),
         ("considered_speed", "combined_aps", "ratio", .85),
         ("considered_product", "hit_dps", "ratio", 1.35 * .85))
    pair("support", "SupportElementalFocusPlayer", "25% more elemental damage on a pure Cold hit.",
         {}, {"support": "SupportElementalFocusPlayer"},
         ("elemental_focus", "main_hand_avg_hit", "ratio", 1.25),
         ("elemental_focus_speed", "combined_aps", "ratio", 1))
    pair("support", "SupportEfficiencyPlayerTwo", "Comet level 16 costs 115 mana. 40% less costs exactly 69.",
         {"level": 16}, {"level": 16, "support": "SupportEfficiencyPlayerTwo"},
         ("efficiency_cost", "mana_cost", "delta", -46), ("efficiency_hit", "main_hand_avg_hit", "ratio", 1))
    pair("support", "SupportColdMasteryPlayer", "An incompatible Fire spell gains no Cold gem level.",
         {"skill": "FireballPlayer"}, {"skill": "FireballPlayer", "support": "SupportColdMasteryPlayer"},
         ("cold_mastery_wrong_host", "main_hand_avg_hit", "ratio", 1))
    for low in (False, True):
        pair("support", "SupportExecutePlayerTwo", "50% more damage only against an enemy on Low Life.",
             {"enemy_low": low}, {"enemy_low": low, "support": "SupportExecutePlayerTwo"},
             ("execute_" + ("low" if low else "normal"), "main_hand_avg_hit", "ratio", 1.5 if low else 1))
    for name, support, host, sums in [
        ("cold", "SupportColdMasteryPlayer", "CometPlayer", (1968, 2262)),
        ("fire", "SupportFireMasteryPlayer", "FireballPlayer", (665, 755)),
        ("lightning", "SupportLightningMasteryPlayer", "ArcPlayer", (616, 700)),
    ]:
        pair("support", support, "Matching mastery grants one level. Compare the level 20/21 base sums.",
             {"skill": host}, {"skill": host, "support": support},
             (name + "_mastery", "main_hand_avg_hit", "ratio", sums[1] / sums[0]),
             (name + "_mastery_speed", "combined_aps", "ratio", 1))
    for name, support, host, metric, ratio in [
        ("area", "SupportMagnifiedAreaPlayerTwo", "CometPlayer", "area_of_effect", 1.45),
        ("prolonged", "ProlongedDurationSupportPlayerTwo", "SparkPlayer", "skill_duration", 1.35),
        ("compressed", "CompressedDurationSupportPlayerTwo", "SparkPlayer", "skill_duration", .65),
    ]:
        pair("support", support, f"Native {metric} multiplier {ratio}, unchanged direct hit.",
             {"skill": host}, {"skill": host, "support": support},
             (name, metric, "ratio", ratio), (name + "_hit", "main_hand_avg_hit", "ratio", 1))
    for tier, support, recovery in [("i", "SupportCooldownRecoveryPlayer", 1.3),
                                    ("ii", "SupportCooldownRecoveryPlayerTwo", 1.4)]:
        pair("support", support, "Six-second Frost Bomb cooldown divided by recovery. Allow one server tick.",
             {"skill": "FrostBombPlayer"}, {"skill": "FrostBombPlayer", "support": support},
             ("cooldown_" + tier, "interval_seconds", "delta", 6 / recovery - 6), tolerance=.034)

    ruby = "Rarity: RARE\nSample\nRuby\nImplicits: 0\n+10% to Fire Resistance"
    sapphire = "Rarity: RARE\nSample\nSapphire\nImplicits: 0\n10% increased Cast Speed"
    for socket in (True, False):
        suffix = "in_socket" if socket else "unallocated"
        for subject, item, metric, op, expected, off in [
            ("ruby_resist", ruby, "fire_res", "delta", 10, 0),
            ("sapphire_cast", sapphire, "combined_aps", "ratio", 1.10, 1),
            ("Grand Spectrum", SPECTRUM, "cold_res", "delta", 6, 0),
        ]:
            key = "ruby" if subject == "ruby_resist" else subject.lower().replace(" ", "_")
            pair("jewel", subject, "The jewel grants its text only in an allocated socket.",
                 {"socket": socket}, {"socket": socket, "jewel": item},
                 (key + "_" + suffix, metric, op, expected if socket else off))
    for skill in ("SparkPlayer", "CometPlayer"):
        pair("jewel", "Prism of Belief", "Only Spark gains a level. Native base sums at levels 20 and 21 are 227 and 255.",
             {"skill": skill, "socket": True}, {"skill": skill, "socket": True, "jewel": PRISM},
             ("prism_" + skill, "main_hand_avg_hit", "ratio", 255 / 227 if skill == "SparkPlayer" else 1))

    for name, conditions, expected in [
        ("no_ailment", {}, 1), ("chilled", {"chilled": True}, 1.2),
        ("two_ailments", {"chilled": True, "ignited": True}, 1.4),
    ]:
        pair("unique", "Yoke of Suffering", "20% increased damage taken per elemental ailment type.",
             conditions, dict(conditions, amulet=YOKE), ("yoke_" + name, "hit_dps", "ratio", expected))
    for name, side, expected in [("left", "ring", 5), ("right", "other_ring", 10)]:
        gear = {side: "+20 to Strength"}
        pair("unique", "Ingenuity", "25% increased left ring bonuses and 50% increased right ring bonuses.",
             gear, dict(gear, belt=INGENUITY), ("ingenuity_" + name, "strength", "delta", expected))
    for text, metric, expected in [("+20 to Strength", "strength", 20), ("+15% to Cold Resistance", "cold_res", 15)]:
        pair("unique", "Kalandra's Touch", "Copy the opposite ring's explicit modifier once.",
             {"ring": text}, {"ring": text, "other_ring": TOUCH}, ("mirror_" + metric, metric, "delta", expected))
    pair("unique", "Kalandra's Touch", "An empty opposite ring slot provides no Strength.",
         {}, {"other_ring": TOUCH}, ("mirror_empty", "strength", "delta", 0))
    quicksilver = MAGEBLOOD + "\nLegacy of Quicksilver"
    pair("unique", "Mageblood", "Native Quicksilver legacy grants 30% increased movement speed.",
         {}, {"belt": quicksilver}, ("legacy_speed", "movement_speed", "delta", 30))
    pair("unique", "Mageblood", "Duplicate legacies increase effect by 50% without stacking the base twice.",
         {"belt": quicksilver}, {"belt": quicksilver + "\nLegacy of Quicksilver"},
         ("legacy_duplicate", "movement_speed", "delta", 15))
    pair("unique", "Mageblood", "Different legacies do not count as duplicates. Bismuth adds 45% elemental resistance.",
         {"belt": quicksilver}, {"belt": quicksilver + "\nLegacy of Bismuth"},
         ("legacy_bismuth", "cold_res", "delta", 45), ("legacy_distinct", "movement_speed", "delta", 0))
    return cases


CASES = library()

if __name__ == "__main__":
    print("category\tsubject\tcase\tmetric\toperation\texpected\tbasis")
    for case in CASES:
        print(case.category, case.subject, case.name, case.metric, case.operation, case.expected, case.basis, sep="\t")
