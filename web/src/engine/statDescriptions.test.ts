import { describe, expect, test } from "bun:test";
import {
  formatDecodedModLine,
  formatStat,
  formatStatGroup,
  formatStatPairs,
  formatStatTuple,
  indexStatDescriptions,
} from "./statDescriptions";

describe("statDescriptions CSD formatter", () => {
  const index = indexStatDescriptions({
    skill_csd: [
      {
        ids: ["spell_minimum_base_lightning_damage", "spell_maximum_base_lightning_damage"],
        branches: [
          {
            conditions: ["#", "#"],
            template: "Deals {0} to {1} Lightning Damage",
          },
        ],
      },
      {
        ids: ["number_of_chains"],
        branches: [
          { conditions: ["1"], template: "Chains {0:+d} time" },
          { conditions: ["2|#"], template: "Chains {0:+d} times" },
        ],
      },
      {
        ids: ["base_skill_effect_duration"],
        branches: [
          {
            conditions: ["#"],
            template: "Base duration is {0} seconds",
            units: [[1000, 0]],
          },
        ],
      },
    ],
    specific_skill_csd: {
      arc: [
        {
          ids: ["number_of_chains"],
          branches: [{ conditions: ["1|#"], template: "Arc chains {0} additional times" }],
        },
      ],
    },
  })!;

  test("formats multi-stat pairs, unit scaling, and skill-specific overrides", () => {
    const pairs = formatStatPairs(
      [index],
      [
        ["spell_minimum_base_lightning_damage", 31],
        ["spell_maximum_base_lightning_damage", 585],
        ["number_of_chains", 9],
        ["base_skill_effect_duration", 4500],
      ],
    );
    expect(pairs.map((p) => p.text)).toEqual([
      "Deals 31 to 585 Lightning Damage",
      "Chains +9 times",
      "Base duration is 4.5 seconds",
    ]);

    expect(
      formatStatTuple([index], ["number_of_chains"], [9], { activeId: "arc" }),
    ).toBe("Arc chains 9 additional times");
  });

  test("skill_csd overrides csd while keeping complementary branches and latest precedence", () => {
    const layered = indexStatDescriptions({
      skill_csd: [
        {
          ids: ["number_of_chains"],
          branches: [{ conditions: ["1|#"], template: "Supported Skills Chain {0:+d} times" }],
        },
        {
          ids: ["number_of_chains"],
          branches: [{ conditions: ["1|#"], template: "Chains {0:+d} times" }],
        },
      ],
      csd: [
        {
          ids: ["number_of_chains"],
          branches: [
            { conditions: ["1|#"], template: "Skills Chain {0:+d} times" },
            { conditions: ["-1"], template: "Cannot Chain" },
          ],
        },
      ],
      specific_skill_csd: {
        arc: [
          {
            ids: ["number_of_chains"],
            branches: [{ conditions: ["1|#"], template: "Legacy arc wording {0}" }],
          },
          {
            ids: ["number_of_chains"],
            branches: [{ conditions: ["1|#"], template: "Arc chains {0} additional times" }],
          },
        ],
      },
    })!;
    // Latest skill_csd wins over earlier meta/support wording and item csd, and fallbackSpecific stays last.
    expect(formatStatTuple([layered], ["number_of_chains"], [5])).toBe("Chains +5 times");
    // Complementary non-overlapping branch from csd is preserved rather than clobbered.
    expect(formatStatTuple([layered], ["number_of_chains"], [-1])).toBe("Cannot Chain");
    // Skill-scoped lookup still resolves the specific_skill_csd override first.
    expect(formatStatTuple([layered], ["number_of_chains"], [5], { activeId: "arc" })).toBe(
      "Arc chains 5 additional times",
    );
  });

  test("matches non-adjacent 2-stat tuples and returns null for unknown stats", () => {
    const pairs = formatStatPairs(
      [index],
      [
        ["spell_minimum_base_lightning_damage", 1],
        ["unknown_stat", 42],
        ["spell_maximum_base_lightning_damage", 20],
      ],
    );
    expect(pairs).toEqual([
      {
        ids: ["spell_minimum_base_lightning_damage", "spell_maximum_base_lightning_damage"],
        values: [1, 20],
        text: "Deals 1 to 20 Lightning Damage",
      },
      {
        ids: ["unknown_stat"],
        values: [42],
        text: null,
      },
    ]);
  });

  test("formatStat and formatStatGroup preserve raw lines, statset overrides, and bucket boundaries", () => {
    const cn = indexStatDescriptions({
      specific_skill_csd: {
        ball_lightning: [
          {
            ids: ["active_skill_base_area_of_effect_radius"],
            branches: [{ conditions: ["#"], template: "电球半径为 {0} 米", units: [[10, 0]] }],
          },
          {
            ids: ["abyssal_pact_unique_stat"],
            branches: [{ conditions: ["#"], template: "专属词条 {0}%" }],
          },
        ],
        "ball_lightning/statset_1": [
          {
            ids: ["active_skill_base_area_of_effect_radius"],
            branches: [{ conditions: ["#"], template: "二段爆炸半径为 {0} 米", units: [[10, 0]] }],
          },
        ],
        shockwave: [
          {
            ids: ["active_skill_base_area_of_effect_radius"],
            branches: [{ conditions: ["#"], template: "震波半径为 {0} 米", units: [[10, 0]] }],
          },
        ],
      },
      skill_csd: [
        {
          ids: ["knockback_chance"],
          branches: [{ conditions: ["#"], template: "[Knockback|击退]几率@{0}%" }],
        },
      ],
      csd: [
        {
          ids: ["minimum_added_fire_damage", "maximum_added_fire_damage"],
          branches: [{ conditions: ["#", "#"], template: "附加 {:d} - {:d} 点火焰伤害" }],
        },
        {
          ids: ["broken_template"],
          branches: [{ conditions: ["#"], template: "Broken {0} and {1}" }],
        },
      ],
    })!;
    const en = indexStatDescriptions({
      csd: [
        {
          ids: ["english_only_stat"],
          branches: [{ conditions: ["1|10"], template: "+{0} to English Only" }],
        },
      ],
    })!;
    const sources = [cn, en];

    expect(formatStat(sources, "knockback_chance", 25)).toBe("击退几率: 25%");
    expect(formatStat(sources, "active_skill_base_area_of_effect_radius", 24)).toBeNull();
    expect(
      formatStat(sources, "active_skill_base_area_of_effect_radius", 24, undefined, {
        activeId: "ball_lightning",
      }),
    ).toBe("电球半径为 2.4 米");
    expect(
      formatStat(sources, "active_skill_base_area_of_effect_radius", 24, undefined, {
        activeId: "ball_lightning",
        statSetIndex: 1,
      }),
    ).toBe("二段爆炸半径为 2.4 米");
    expect(formatStat(sources, "abyssal_pact_unique_stat", 15)).toBe("专属词条 15%");
    expect(formatStat(sources, "english_only_stat", 5)).toBe("+5 to English Only");
    expect(formatStat(sources, "english_only_stat", 11)).toBeNull();
    expect(formatStat(sources, "broken_template", 3)).toBeNull();
    expect(formatStat(sources, "未匹配原文", 0, "unmatched_item_line")).toBe("未匹配原文");

    const grouped = formatStatGroup(sources, [
      { instance_id: "ring", stat_id: "minimum_added_fire_damage", value: 12 },
      { instance_id: "ring", stat_id: "maximum_added_fire_damage", value: 24 },
      { instance_id: "ring", stat_id: "minimum_added_fire_damage", value: 3, bucket: "excluded" },
      {
        instance_id: "ring",
        stat_id: "maximum_added_fire_damage",
        value: 5,
        reason: "unmapped_stat_id",
        bucket: "unsupported",
      },
      { instance_id: "other", stat_id: "unknown_stat", value: 7 },
      {
        instance_id: "ring:unm:1",
        stat_id: "raw text line",
        value: 0,
        reason: "unmatched_item_line",
        bucket: "unsupported",
      },
    ]);
    expect(grouped.map((g) => [g.text, g.isRawLine, g.slots.length, g.reason, g.bucket])).toEqual([
      ["附加 12 - 24 点火焰伤害", false, 2, undefined, undefined],
      [null, false, 1, undefined, "excluded"],
      [null, false, 1, "unmapped_stat_id", "unsupported"],
      [null, false, 1, undefined, undefined],
      ["raw text line", true, 1, "unmatched_item_line", "unsupported"],
    ]);
  });

  test("formatDecodedModLine renders canonical stat_id slots via active CSD and handles local/global ambiguity", () => {
    const enCsd = indexStatDescriptions({
      csd: [
        {
          ids: ["base_maximum_life"],
          branches: [{ conditions: ["#"], template: "{0:+d} to maximum Life" }],
        },
        {
          ids: ["attack_minimum_added_fire_damage", "attack_maximum_added_fire_damage"],
          branches: [{ conditions: ["#", "#"], template: "Adds {0} to {1} [Fire] damage to [Attack|Attacks]" }],
        },
        {
          ids: ["local_armour_+%"],
          branches: [{ conditions: ["1|#"], template: "{0}% increased Armour" }],
        },
        {
          ids: ["global_armour_+%"],
          branches: [{ conditions: ["1|#"], template: "{0}% increased Armour" }],
        },
        {
          ids: ["local_crit_chance_+%"],
          branches: [{ conditions: ["1|#"], template: "{0}% increased Critical Hit Chance (Local)" }],
        },
        {
          ids: ["global_crit_chance_+%"],
          branches: [{ conditions: ["1|#"], template: "{0}% increased Critical Hit Chance" }],
        },
      ],
    })!;

    // Single-stat resolved line
    expect(
      formatDecodedModLine(
        {
          status: "resolved",
          stat_ids: ["base_maximum_life"],
          slots: [{ stat_id: "base_maximum_life", value: 78, is_local: false }],
          template: "",
          any_local: false,
        },
        [enCsd],
        "jewellery",
      ),
    ).toBe("+78 to maximum Life");

    // Multi-stat resolved line (min + max added damage)
    expect(
      formatDecodedModLine(
        {
          status: "resolved",
          stat_ids: ["attack_minimum_added_fire_damage", "attack_maximum_added_fire_damage"],
          slots: [
            { stat_id: "attack_minimum_added_fire_damage", value: 12, is_local: false },
            { stat_id: "attack_maximum_added_fire_damage", value: 25, is_local: false },
          ],
          template: "",
          any_local: false,
        },
        [enCsd],
        "jewellery",
      ),
    ).toBe("Adds 12 to 25 Fire damage to Attacks");

    // Ambiguous candidates that format identically -> resolved cleanly
    expect(
      formatDecodedModLine(
        {
          status: "ambiguous",
          raw_line: "护甲提高 50%",
          candidates: [
            {
              stat_ids: ["local_armour_+%"],
              slots: [{ stat_id: "local_armour_+%", value: 50, is_local: true }],
              template: "",
              any_local: true,
            },
            {
              stat_ids: ["global_armour_+%"],
              slots: [{ stat_id: "global_armour_+%", value: 50, is_local: false }],
              template: "",
              any_local: false,
            },
          ],
        },
        [enCsd],
        "armour",
      ),
    ).toBe("50% increased Armour");

    // Ambiguous candidates differing by local/global -> disambiguated by equipment slot
    expect(
      formatDecodedModLine(
        {
          status: "ambiguous",
          raw_line: "暴击率提高 20%",
          candidates: [
            {
              stat_ids: ["local_crit_chance_+%"],
              slots: [{ stat_id: "local_crit_chance_+%", value: 20, is_local: true }],
              template: "",
              any_local: true,
            },
            {
              stat_ids: ["global_crit_chance_+%"],
              slots: [{ stat_id: "global_crit_chance_+%", value: 20, is_local: false }],
              template: "",
              any_local: false,
            },
          ],
        },
        [enCsd],
        "jewellery",
      ),
    ).toBe("20% increased Critical Hit Chance");

    // Unmatched -> null (caller falls back to bidirectional template translation)
    expect(formatDecodedModLine({ status: "unmatched", raw_line: "特殊词条" }, [enCsd])).toBeNull();
  });

  test("formatStatPairs resolves zero-default multi-stat tuples and reversed pairs without cross-skill or quality bleed", () => {
    const idx = indexStatDescriptions({
      skill_csd: [
        {
          ids: [
            "active_skill_base_physical_damage_%_to_convert_to_cold",
            "active_skill_display_suppress_physical_to_cold_damage_conversion",
          ],
          branches: [
            { conditions: ["1|#", "0"], template: "Converts {0}% of Physical Damage to Cold Damage" },
          ],
        },
        {
          ids: [
            "display_skill_hits_with_both_weapons_when_dual_wielding",
            "active_skill_damage_+%_final_while_dual_wielding",
            "active_skill_attack_speed_+%_final_while_dual_wielding",
            "attack_speed_modifiers_apply_to_over_time_cost",
          ],
          branches: [
            {
              conditions: ["0", "#|-1", "0", "0"],
              template: "{1}% less damage while Dual Wielding",
              units: [[1, 0], [-1, 0], [1, 0], [1, 0]],
            },
          ],
        },
        {
          ids: [
            "active_skill_base_area_of_effect_radius",
            "quality_display_active_skill_base_area_of_effect_radius_is_gem",
          ],
          branches: [
            {
              conditions: ["1|#", "#"],
              template: "Socketed Skills have {0:+d} metres to base radius",
              units: [[10, 0], [1, 0]],
            },
          ],
        },
      ],
      specific_skill_csd: {
        insulting_cry: [
          {
            ids: ["skill_specific_stat_description_mode", "insulting_cry_max_triggered_shockwaves_per_action"],
            branches: [
              { conditions: ["#", "#"], template: "Triggers up to {1} Shockwaves" },
            ],
          },
        ],
        other_skill: [
          {
            ids: ["base_skill_effect_duration", "other_skill_only_flag"],
            branches: [
              { conditions: ["#", "#"], template: "Other skill duration {0}s", units: [[1000, 0], [1, 0]] },
            ],
          },
        ],
      },
    })!;

    // 1. Zero-default 2-stat and 4-stat tuples resolve cleanly.
    const out = formatStatPairs(
      [idx],
      [
        ["active_skill_base_physical_damage_%_to_convert_to_cold", 80],
        ["active_skill_damage_+%_final_while_dual_wielding", -30],
      ],
    );
    expect(out.map((x) => x.text)).toEqual([
      "Converts 80% of Physical Damage to Cold Damage",
      "30% less damage while Dual Wielding",
    ]);

    // 2. Reversed order [levelStat, modeStat] matches scoped tuple [modeStat, levelStat].
    const reversed = formatStatPairs(
      [idx],
      [
        ["insulting_cry_max_triggered_shockwaves_per_action", 7],
        ["skill_specific_stat_description_mode", 1],
      ],
      { activeId: "insulting_cry", statSetIndex: 0 },
    );
    expect(reversed.map((x) => x.text)).toEqual(["Triggers up to 7 Shockwaves"]);

    // 3. Guards: absent quality_display_* wildcard and unrelated skill_specific_csd never bleed.
    const guarded = formatStatPairs(
      [idx],
      [
        ["active_skill_base_area_of_effect_radius", 32],
        ["base_skill_effect_duration", 8000],
      ],
      { activeId: "ice_nova", statSetIndex: 0 },
    );
    expect(guarded.map((x) => x.text)).toEqual([null, null]);
  });
});
