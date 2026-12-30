import { describe, expect, test } from "bun:test";
import { formatStatPairs, formatStatTuple, indexStatDescriptions } from "./statDescriptions";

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
});
