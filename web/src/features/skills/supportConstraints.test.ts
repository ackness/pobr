import { describe, expect, test } from "bun:test";
import type { ParsedGemMeta, ParsedSkillGroup } from "../../engine/pobXmlMeta";
import type { UiSkillEntry } from "../../engine/types";
import {
  conflictingSupportFamilies,
  duplicateLineageSupports,
} from "./supportConstraints";

function support(
  id: string,
  extra: Partial<UiSkillEntry> = {},
): UiSkillEntry {
  return {
    id,
    name: id,
    is_support: true,
    color: 1,
    ...extra,
  };
}

function gem(
  skillId: string,
  opts: Partial<ParsedGemMeta> = {},
): ParsedGemMeta {
  return {
    skillId,
    nameSpec: skillId,
    isSupport: true,
    level: 1,
    quality: 0,
    enabled: true,
    statSetIndex: 0,
    ...opts,
  };
}

const SUPPORTS: UiSkillEntry[] = [
  support("RemnantI", { gem_families: ["AdditionalRemnants"] }),
  support("RemnantII", { gem_families: ["AdditionalRemnants"] }),
  support("BurstNova", { gem_families: ["AdditionalProjectiles", "NovaProjectiles"] }),
  support("MultiProj", { gem_families: ["AdditionalProjectiles"] }),
  support("NovaOnly", { gem_families: ["NovaProjectiles"] }),
  support("AhnsCitadel", { gem_families: ["AhnsCitadel"], is_lineage: true }),
  support("ArakaalisLust", { gem_families: ["ArakaalisLust"], is_lineage: true }),
  support("PlainSupport", { gem_families: ["Plain"] }),
];

const mockCatalog = {
  skillById: new Map(SUPPORTS.map((s) => [s.id, s])),
  supportSkills: SUPPORTS,
};

describe("supportConstraints", () => {
  test("conflictingSupportFamilies blocks sibling and multi-family supports while ignoring disabled gems", () => {
    const groupGems = [
      gem("Fireball", { isSupport: false }),
      gem("RemnantI"),
      gem("BurstNova"),
      gem("PlainSupport", { enabled: false }),
    ];
    const res = conflictingSupportFamilies(groupGems, mockCatalog);

    expect(res.blockedBySupport.get("RemnantII")).toEqual(["RemnantI"]);
    expect(res.blockedBySupport.has("RemnantI")).toBe(false);
    expect(res.blockedBySupport.get("MultiProj")).toEqual(["BurstNova"]);
    expect(res.blockedBySupport.get("NovaOnly")).toEqual(["BurstNova"]);
    expect(res.blockedBySupport.has("PlainSupport")).toBe(false);
    expect(res.groupConflicts).toEqual([]);
    expect(res.conflictingGroupSupportIds.size).toBe(0);
  });

  test("conflictingSupportFamilies detects existing same-family conflicts in an imported group", () => {
    const groupGems = [gem("RemnantI"), gem("RemnantII")];
    const res = conflictingSupportFamilies(groupGems, mockCatalog);

    expect(res.groupConflicts).toEqual([
      { family: "AdditionalRemnants", supportIds: ["RemnantI", "RemnantII"] },
    ]);
    expect([...res.conflictingGroupSupportIds]).toEqual(["RemnantI", "RemnantII"]);
  });

  test("duplicateLineageSupports detects lineage supports enabled in multiple active groups", () => {
    const groups: ParsedSkillGroup[] = [
      {
        id: "g1",
        label: "Main",
        enabled: true,
        gems: [gem("SkillA", { isSupport: false }), gem("AhnsCitadel"), gem("PlainSupport")],
      },
      {
        id: "g2",
        label: "Secondary",
        enabled: true,
        gems: [gem("SkillB", { isSupport: false }), gem("AhnsCitadel"), gem("PlainSupport"), gem("ArakaalisLust")],
      },
      {
        id: "g3",
        label: "Disabled group",
        enabled: false,
        gems: [gem("SkillC", { isSupport: false }), gem("ArakaalisLust")],
      },
      {
        id: "g4",
        label: "Disabled lineage gem",
        enabled: true,
        gems: [gem("SkillD", { isSupport: false }), gem("ArakaalisLust", { enabled: false })],
      },
    ];

    const dups = duplicateLineageSupports(groups, mockCatalog);
    expect(dups.get("AhnsCitadel")).toEqual(["g1", "g2"]);
    expect(dups.has("ArakaalisLust")).toBe(false);
    expect(dups.has("PlainSupport")).toBe(false);
  });
});
