import { describe, expect, test } from "bun:test";
import type { UiBaseItem } from "../../engine/types";
import {
  baseAttributeReqs,
  computeSocketCap,
  filterCompatibleBases,
} from "./baseItemHelpers";

const ringBase: UiBaseItem = {
  id: "Metadata/Items/Rings/FourRing1",
  name: "Iron Ring",
  slot_group: "ring",
  drop_level: 1,
};

const explicitZeroRing: UiBaseItem = {
  ...ringBase,
  id: "Metadata/Items/Rings/FourRing2",
  name: "Ruby Ring",
  max_sockets: 0,
};

const helmetBase: UiBaseItem = {
  id: "Metadata/Items/Armours/Helmets/FourHelmetStr1",
  name: "Rusted Greathelm",
  slot_group: "helmet",
  drop_level: 10,
  req_str: 24,
  max_sockets: 1,
};

const bodyBase: UiBaseItem = {
  id: "Metadata/Items/Armours/BodyArmours/FourBodyStrInt1",
  name: "Pilgrim Vestments",
  slot_group: "body",
  drop_level: 45,
  req_str: 52,
  req_int: 52,
  max_sockets: 2,
};

const hiddenBodyBase: UiBaseItem = {
  id: "Metadata/Items/Armours/BodyArmours/FourBodyStr2Verisium",
  name: "Runeforged Fur Plate",
  slot_group: "body",
  drop_level: 80,
  req_str: 10,
  hidden: true,
  max_sockets: 2,
};

const gambleBodyBase: UiBaseItem = {
  id: "Metadata/Items/Armours/BodyArmours/FourBodyStrGamble",
  name: "Random Body Armour",
  slot_group: "body",
  drop_level: 99,
};

describe("baseItemHelpers", () => {
  test("filterCompatibleBases hides hidden and Gamble bases by default, and supports includeHidden", () => {
    const bases = [ringBase, bodyBase, hiddenBodyBase, gambleBodyBase];
    const localize = (id: string) => bases.find((b) => b.id === id)?.name ?? id;

    const defaultBody = filterCompatibleBases(bases, {
      allowedGroups: ["body"],
      localizeBase: localize,
    });
    expect(defaultBody.map((b) => b.id)).toEqual([bodyBase.id]);

    const withHidden = filterCompatibleBases(bases, {
      allowedGroups: ["body"],
      localizeBase: localize,
      includeHidden: true,
    });
    expect(withHidden.map((b) => b.id)).toEqual([hiddenBodyBase.id, bodyBase.id]);

    const searched = filterCompatibleBases(bases, {
      allowedGroups: ["body"],
      query: "runeforged",
      localizeBase: localize,
      includeHidden: true,
    });
    expect(searched.map((b) => b.id)).toEqual([hiddenBodyBase.id]);
  });

  test("computeSocketCap enforces catalog max_sockets, corruption bonus, and preserves imported extra sockets", () => {
    // Non-socketable bases (omitted or explicit 0) stay 0 even when corrupted.
    expect(computeSocketCap(ringBase, false, 0, 0)).toEqual({
      baseMax: 0,
      naturalCap: 0,
      effectiveMax: 0,
      canSocket: false,
    });
    expect(computeSocketCap(explicitZeroRing, true, 0, 0)).toEqual({
      baseMax: 0,
      naturalCap: 0,
      effectiveMax: 0,
      canSocket: false,
    });

    // Imported special unique ring with an extra socket keeps its socket.
    expect(computeSocketCap(ringBase, false, 1, 1)).toEqual({
      baseMax: 0,
      naturalCap: 0,
      effectiveMax: 1,
      canSocket: true,
    });

    // Socketable bases allow baseMax uncorrupted and baseMax + 1 corrupted.
    expect(computeSocketCap(helmetBase, false, 0, 0).effectiveMax).toBe(1);
    expect(computeSocketCap(helmetBase, true, 0, 0).effectiveMax).toBe(2);
    expect(computeSocketCap(bodyBase, false, 0, 0).effectiveMax).toBe(2);
    expect(computeSocketCap(bodyBase, true, 0, 0).effectiveMax).toBe(3);

    // Unchecking corrupted returns the cap to baseMax when no extra imported/rune sockets exist.
    expect(computeSocketCap(bodyBase, true, 0, 2).effectiveMax).toBe(3);
    expect(computeSocketCap(bodyBase, false, 0, 2).effectiveMax).toBe(2);

    // Switching from a socketable base to a non-socketable base resets imported sockets to 0.
    expect(computeSocketCap(ringBase, false, 0, 0)).toEqual({
      baseMax: 0,
      naturalCap: 0,
      effectiveMax: 0,
      canSocket: false,
    });

    // Imported extra-socket unique never loses sockets.
    expect(computeSocketCap(helmetBase, false, 3, 2).effectiveMax).toBe(3);

    // Unknown base falls back cleanly to 3.
    expect(computeSocketCap(undefined, false, 0, 0)).toEqual({
      baseMax: null,
      naturalCap: 3,
      effectiveMax: 3,
      canSocket: true,
    });
  });

  test("baseAttributeReqs extracts positive attribute requirements in STR/DEX/INT order", () => {
    expect(baseAttributeReqs(ringBase)).toEqual([]);
    expect(baseAttributeReqs(bodyBase)).toEqual([
      { code: "str", value: 52 },
      { code: "int", value: 52 },
    ]);
    expect(baseAttributeReqs({ ...helmetBase, req_dex: 18, req_int: 0 })).toEqual([
      { code: "str", value: 24 },
      { code: "dex", value: 18 },
    ]);
  });
});
