import { describe, expect, test } from "bun:test";
import type { BuildSpec } from "../../engine/types";
import { createBlankStage } from "../../engine/workspaceStore";
import {
  buildStageFromSnapshotSide,
  clearTreeCompareOverlay,
  COMPARE_SNAPSHOT_PREFIX,
  consumeTreeSidebarIntent,
  decodeCompareSnapshot,
  DEFAULT_SPLIT_LAYOUT,
  detectPatchMismatch,
  encodeCompareSnapshot,
  extractStageGamePatch,
  formatDualLanguageTerm,
  loadSplitLayout,
  MAX_COMPARE_SNAPSHOT_CHARS,
  readTreeCompareOverlay,
  saveSplitLayout,
  SPLIT_LAYOUT_STORAGE_KEY,
  updateSplitLayout,
  writeTreeCompareOverlay,
  writeTreeSidebarIntent,
  type CompareSnapshotInput,
  type StageWithPatch,
} from "./compareSnapshot";

function makeMemoryStorage(): Storage {
  const map = new Map<string, string>();
  return {
    get length() {
      return map.size;
    },
    clear() {
      map.clear();
    },
    getItem(key: string) {
      return map.has(key) ? map.get(key)! : null;
    },
    key(index: number) {
      return Array.from(map.keys())[index] ?? null;
    },
    removeItem(key: string) {
      map.delete(key);
    },
    setItem(key: string, value: string) {
      map.set(key, value);
    },
  };
}

function makeThrowingStorage(): Storage {
  const fail = () => {
    throw new Error("QuotaExceededError");
  };
  return {
    length: 0,
    clear: fail,
    getItem: fail,
    key: fail,
    removeItem: fail,
    setItem: fail,
  };
}

function sampleBuild(overrides: Partial<BuildSpec> = {}): BuildSpec {
  return {
    level: 92,
    class_name: "Ranger",
    base_life: 1120,
    base_mana: 420,
    base_es: 0,
    allocated_passives: [101, 202, 303],
    equipped_bases: [["weapon_main", "Metadata/Items/Weapons/TwoHandWeapons/Bows/Bow1"]],
    skill_level: ["LightningArrowPlayer", 20],
    scenario: {
      enemy_level: 82,
      conditions: ["is_boss"],
    },
    ...overrides,
  };
}

function sampleSnapshotInput(): CompareSnapshotInput {
  return {
    createdAt: "2026-12-31T10:00:00.000Z",
    gamePatch: "0.4.0g",
    goalMetric: "combined_dps",
    useCommonEncounter: true,
    current: {
      label: "闪电箭锐眼 / 终局阶段",
      realm: "cn",
      build: sampleBuild({ level: 95, allocated_passives: [101, 202, 404] }),
      metrics: {
        combined_dps: 482500.5,
        ehp: 54200,
        max_life: 3250,
        fire_res: 75,
      },
      complete: true,
      unsupportedCount: 0,
    },
    target: {
      label: "閃電箭銳眼 · 國際服參考",
      realm: "intl",
      build: sampleBuild({ level: 92, allocated_passives: [101, 202, 303] }),
      metrics: {
        combined_dps: 390100,
        ehp: 49800,
        max_life: 3000,
        fire_res: 75,
      },
      complete: false,
      unsupportedCount: 2,
    },
  };
}

describe("compareSnapshot codec", () => {
  test("round-trips Unicode zh-CN and zh-TW snapshots with full metadata", () => {
    const input = sampleSnapshotInput();
    input.current.build.reservation_sets = { saved: 3, effective: 2 };
    input.current.build.reservation_groups = [{
      id: "g1", label: "editor label", enabled: true, mainActiveSkill: 1, includeInFullDps: true,
      sets: [true, false, false],
      gems: [{ skillId: "SummonSkeletalSnipersPlayer", gemId: "gem", pobMinionKey: "display",
        nameSpec: "editor gem", level: 20, quality: 0, enabled: true, statSetIndex: 0, isSupport: false, count: 2 }],
    }];
    input.current.build.skill_added_attack_time_ms = 250;
    input.current.build.skill_minimum_use_time_ms = 2000;
    const encoded = encodeCompareSnapshot(input);
    expect(encoded.startsWith(COMPARE_SNAPSHOT_PREFIX)).toBe(true);
    expect(/^[A-Za-z0-9_-]+$/.test(encoded.slice(COMPARE_SNAPSHOT_PREFIX.length))).toBe(true);

    const decoded = decodeCompareSnapshot(encoded);
    expect(decoded.ok).toBe(true);
    if (!decoded.ok) return;

    expect(decoded.snapshot.version).toBe(1);
    expect(decoded.snapshot.createdAt).toBe("2026-12-31T10:00:00.000Z");
    expect(decoded.snapshot.gamePatch).toBe("0.4.0g");
    expect(decoded.snapshot.goalMetric).toBe("combined_dps");
    expect(decoded.snapshot.useCommonEncounter).toBe(true);
    expect(decoded.snapshot.current.label).toBe("闪电箭锐眼 / 终局阶段");
    expect(decoded.snapshot.current.realm).toBe("cn");
    expect(decoded.snapshot.current.complete).toBe(true);
    expect(decoded.snapshot.current.unsupportedCount).toBe(0);
    expect(decoded.snapshot.current.metrics.combined_dps).toBe(482500.5);
    expect(decoded.snapshot.current.build.allocated_passives).toEqual([101, 202, 404]);
    expect(decoded.snapshot.current.build.reservation_sets).toEqual({ saved: 3, effective: 2 });
    expect(buildStageFromSnapshotSide(decoded.snapshot.current, "", "Current").activeWeaponSet).toBe(2);
    const group = decoded.snapshot.current.build.reservation_groups![0];
    expect(group.sets).toEqual([true, false, false]);
    expect(group.label).toBe("");
    expect(group.includeInFullDps).toBeUndefined();
    expect(group.gems[0].nameSpec).toBe("");
    expect(group.gems[0].count).toBe(2);
    expect(group.gems[0].gemId).toBeUndefined();
    expect(group.gems[0].pobMinionKey).toBeUndefined();
    expect(input.current.build.reservation_groups[0].label).toBe("editor label");
    expect(decoded.snapshot.current.build.skill_added_attack_time_ms).toBe(250);
    expect(decoded.snapshot.current.build.skill_minimum_use_time_ms).toBe(2000);

    expect(decoded.snapshot.target.label).toBe("閃電箭銳眼 · 國際服參考");
    expect(decoded.snapshot.target.realm).toBe("intl");
    expect(decoded.snapshot.target.complete).toBe(false);
    expect(decoded.snapshot.target.unsupportedCount).toBe(2);
    expect(decoded.snapshot.target.build.scenario?.enemy_level).toBe(82);
  });

  test("strictly strips private fields: seller info, notes, WeGame share URLs, and account tokens", () => {
    const base = sampleSnapshotInput();
    const buildWithPrivateFields: BuildSpec = {
      ...base.current.build,
      notes: "Secret private build notes",
      seller: "HiddenSellerName",
      wegameShareUrl: "https://www.wegame.com.cn/poe2/share?id=secret123",
      accountToken: "poesessid=super_secret_token",
      packets: [
        {
          instance_id: "gear:ring1",
          domain: { kind: "item", slot: "jewellery" },
          slots: [{ stat_id: "base_maximum_life", value: 80 }],
          provenance: {
            entity_id: "ring1",
            origin: "wegame https://www.wegame.com.cn/helper/share/999",
            raw_text: [
              "Rarity: RARE",
              "Soul Knot",
              "+80 to maximum Life",
              "Note: ~price 15 divine",
              "@HiddenSeller Hi, I would like to buy your Soul Knot",
              "account_token=abc12345",
            ].join("\n"),
            sellerName: "HiddenSeller",
            whisperToken: "whisper_secret_xyz",
          },
        },
      ],
    };

    const dirtyInput = {
      ...base,
      notes: "Top-level private note",
      accountToken: "secret_token_top",
      current: {
        ...base.current,
        label: "我的构筑 https://www.wegame.com.cn/share/abc poesessid=999",
        notes: "Side note",
        seller: "SellerA",
        wegameUrl: "https://www.wegame.com.cn/u/private",
        build: buildWithPrivateFields,
      },
    } as CompareSnapshotInput;

    const encoded = encodeCompareSnapshot(dirtyInput);
    const decoded = decodeCompareSnapshot(encoded);
    expect(decoded.ok).toBe(true);
    if (!decoded.ok) return;

    const serialized = JSON.stringify(decoded.snapshot);
    expect(serialized).not.toContain("Secret private build notes");
    expect(serialized).not.toContain("HiddenSeller");
    expect(serialized).not.toContain("wegame.com.cn");
    expect(serialized).not.toContain("poesessid");
    expect(serialized).not.toContain("account_token");
    expect(serialized).not.toContain("whisper_secret_xyz");
    expect(serialized).not.toContain("~price 15 divine");
    expect(serialized).not.toContain("Top-level private note");
    expect(decoded.snapshot.current.label).toBe("我的构筑");
    expect(decoded.snapshot.current.build.packets?.[0]?.slots[0]).toEqual({
      stat_id: "base_maximum_life",
      value: 80,
      is_local: false,
    });
    expect(decoded.snapshot.current.build.packets?.[0]?.provenance.raw_text).toContain(
      "+80 to maximum Life",
    );

    // 0-slot unique jewel marker provenance (`unique_name`) survives snapshot sanitization.
    const markerInput: CompareSnapshotInput = {
      ...base,
      current: {
        ...base.current,
        build: {
          ...base.current.build,
          socketed_jewels: [[41263, [{
            instance_id: "import_item_1_jewel_meta",
            domain: { kind: "item", slot: "jewel", is_local_section: false },
            slots: [],
            provenance: {
              entity_id: "Metadata/Items/Jewels/JewelDiamond",
              origin: "import",
              unique: true,
              unique_name: "Megalomaniac",
            },
          }]]],
        },
      },
    };
    const decodedMarker = decodeCompareSnapshot(encodeCompareSnapshot(markerInput));
    expect(decodedMarker.ok).toBe(true);
    if (decodedMarker.ok) {
      expect(
        decodedMarker.snapshot.current.build.socketed_jewels?.[0]?.[1]?.[0]?.provenance?.unique_name,
      ).toBe("Megalomaniac");
    }
  });

  test("rejects empty, malformed, wrong-version, bad-schema, and oversized payloads", () => {
    expect(decodeCompareSnapshot("   ")).toEqual({ ok: false, error: "empty" });
    expect(decodeCompareSnapshot("not-a-snapshot")).toEqual({ ok: false, error: "invalid" });
    expect(decodeCompareSnapshot(`${COMPARE_SNAPSHOT_PREFIX}!!!invalid-base64!!!`)).toEqual({
      ok: false,
      error: "invalid",
    });

    const encodeRaw = (obj: unknown) =>
      COMPARE_SNAPSHOT_PREFIX + Buffer.from(JSON.stringify(obj), "utf8").toString("base64url");

    const wrongVersion = encodeRaw({ version: 2, createdAt: "2026-01-01", goalMetric: "ehp" });
    expect(decodeCompareSnapshot(wrongVersion)).toEqual({ ok: false, error: "invalid" });

    const invalidGoalMetric = encodeRaw({
      ...sampleSnapshotInput(),
      version: 1,
      goalMetric: "not_a_real_metric",
    });
    expect(decodeCompareSnapshot(invalidGoalMetric)).toEqual({ ok: false, error: "invalid" });

    const oversized = COMPARE_SNAPSHOT_PREFIX + "a".repeat(MAX_COMPARE_SNAPSHOT_CHARS + 1);
    expect(decodeCompareSnapshot(oversized)).toEqual({ ok: false, error: "too_large" });
  });

  test("builds an importable workspace stage with realm and game_patch preserved", () => {
    const encoded = encodeCompareSnapshot(sampleSnapshotInput());
    const decoded = decodeCompareSnapshot(encoded);
    expect(decoded.ok).toBe(true);
    if (!decoded.ok) return;

    const stage = buildStageFromSnapshotSide(
      decoded.snapshot.current,
      decoded.snapshot.gamePatch,
      "Stage 1",
    );
    expect(stage.sourceRealm).toBe("cn");
    expect(stage.game_patch).toBe("0.4.0g");
    expect(stage.build.level).toBe(95);
    expect(stage.notes).toBe("");
    expect(extractStageGamePatch(stage)).toBe("0.4.0g");
  });

  test("rejects malformed scenario/build shapes, drops hit_rate_override, and strips private text in import_unsupported", () => {
    const dirtyBuild = {
      ...sampleBuild(),
      hit_rate_override: 2.5,
      import_unsupported: [
        {
          instance_id: "wg_item:0:Ring:unm",
          stat_id: "Note: ~price 10 divine https://www.wegame.com.cn/share/SECRET_TOKEN",
          reason: "unmatched_item_line",
          value: 0,
        },
      ],
    };
    const encoded = encodeCompareSnapshot({
      gamePatch: "0.4.0g",
      goalMetric: "combined_dps",
      useCommonEncounter: false,
      current: {
        label: "A",
        realm: "cn",
        build: dirtyBuild,
        metrics: { combined_dps: 1000 },
        complete: false,
        unsupportedCount: 1,
      },
      target: {
        label: "B",
        realm: "intl",
        build: sampleBuild(),
        metrics: { combined_dps: 1200 },
        complete: true,
        unsupportedCount: 0,
      },
    });
    const decoded = decodeCompareSnapshot(encoded);
    expect(decoded.ok).toBe(true);
    if (!decoded.ok) return;
    expect("hit_rate_override" in decoded.snapshot.current.build).toBe(false);
    const leaked = decoded.snapshot.current.build.import_unsupported?.[0]?.stat_id ?? "";
    expect(leaked).not.toContain("SECRET_TOKEN");
    expect(leaked).not.toContain("~price");

    // Crafted snapshot with malformed scenario (`conditions: 123`) or passthrough (`skill_level: 123`) must be rejected.
    const makeCrafted = (mutateBuild: Record<string, unknown>) => {
      const payload = {
        version: 1,
        createdAt: "2026-12-31T00:00:00.000Z",
        goalMetric: "combined_dps",
        useCommonEncounter: false,
        current: {
          label: "Bad",
          realm: "intl",
          build: { ...sampleBuild(), ...mutateBuild },
          metrics: {},
          complete: true,
          unsupportedCount: 0,
        },
        target: {
          label: "Good",
          realm: "intl",
          build: sampleBuild(),
          metrics: {},
          complete: true,
          unsupportedCount: 0,
        },
      };
      const b64 = btoa(JSON.stringify(payload)).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
      return `${COMPARE_SNAPSHOT_PREFIX}${b64}`;
    };

    expect(
      decodeCompareSnapshot(makeCrafted({ scenario: { conditions: 123, enemy_resists: {} } })),
    ).toEqual({ ok: false, error: "invalid" });
    expect(decodeCompareSnapshot(makeCrafted({ skill_level: 123 }))).toEqual({
      ok: false,
      error: "invalid",
    });
    expect(decodeCompareSnapshot(makeCrafted({ allocated_passives: ["bad"] }))).toEqual({
      ok: false,
      error: "invalid",
    });
  });
});

describe("patch mismatch & dual-language helpers", () => {
  test("detects patch mismatches while ignoring empty/unknown/identical patches", () => {
    expect(detectPatchMismatch("0.4.0g", "0.4.0g")).toBeNull();
    expect(detectPatchMismatch("0.4.0G", " 0.4.0g ")).toBeNull();
    expect(detectPatchMismatch("0.4.0g", "")).toBeNull();
    expect(detectPatchMismatch("0.4.0g", "unknown")).toBeNull();
    expect(detectPatchMismatch(undefined, "0.3.0")).toBeNull();

    expect(detectPatchMismatch("0.4.0g", "0.3.1")).toEqual({
      loadedPatch: "0.4.0g",
      comparedPatch: "0.3.1",
    });

    const stage: StageWithPatch = {
      ...createBlankStage(sampleBuild(), "Stage 1"),
      game_patch: "0.3.1",
    };
    expect(extractStageGamePatch(stage)).toBe("0.3.1");
  });

  test("formats dual-language terms without duplicating identical labels", () => {
    expect(formatDualLanguageTerm("闪电箭矢", "Lightning Arrow")).toBe(
      "闪电箭矢 (Lightning Arrow)",
    );
    expect(formatDualLanguageTerm("Lightning Arrow", "lightning arrow")).toBe("Lightning Arrow");
    expect(formatDualLanguageTerm("Lightning Arrow", "")).toBe("Lightning Arrow");
  });
});

describe("split-layout & session handoff storage persistence", () => {
  test("persists split layout preferences and safely falls back on corrupted or throwing storage", () => {
    const store = makeMemoryStorage();
    expect(loadSplitLayout(store)).toEqual(DEFAULT_SPLIT_LAYOUT);

    expect(saveSplitLayout({ gearTradeSplit: true, treeJewelSplit: false }, store)).toBe(true);
    expect(loadSplitLayout(store)).toEqual({ gearTradeSplit: true, treeJewelSplit: false });

    const updated = updateSplitLayout({ treeJewelSplit: true }, store);
    expect(updated).toEqual({ gearTradeSplit: true, treeJewelSplit: true });
    expect(loadSplitLayout(store)).toEqual({ gearTradeSplit: true, treeJewelSplit: true });

    // Corrupted JSON falls back cleanly to defaults.
    store.setItem(SPLIT_LAYOUT_STORAGE_KEY, "{not-valid-json");
    expect(loadSplitLayout(store)).toEqual(DEFAULT_SPLIT_LAYOUT);

    // Throwing storage never throws.
    const broken = makeThrowingStorage();
    expect(loadSplitLayout(broken)).toEqual(DEFAULT_SPLIT_LAYOUT);
    expect(saveSplitLayout({ gearTradeSplit: true, treeJewelSplit: true }, broken)).toBe(false);
    expect(updateSplitLayout({ gearTradeSplit: true }, broken)).toEqual({
      gearTradeSplit: true,
      treeJewelSplit: false,
    });
  });

  test("round-trips and clears tree compare overlay and sidebar intent handoffs safely", () => {
    const session = makeMemoryStorage();
    expect(readTreeCompareOverlay(session)).toBeNull();

    expect(
      writeTreeCompareOverlay(
        {
          label: "参考构筑 https://www.wegame.com.cn/share/123",
          added: [101, 202, 101, -5],
          removed: [303, 0],
          createdAt: 1700000000000,
        },
        session,
      ),
    ).toBe(true);

    expect(readTreeCompareOverlay(session)).toEqual({
      label: "参考构筑",
      added: [101, 202],
      removed: [303],
      createdAt: 1700000000000,
    });

    clearTreeCompareOverlay(session);
    expect(readTreeCompareOverlay(session)).toBeNull();

    expect(writeTreeSidebarIntent("attr", session)).toBe(true);
    expect(consumeTreeSidebarIntent(session)).toBe("attr");
    expect(consumeTreeSidebarIntent(session)).toBeNull();

    // Throwing storage fails gracefully.
    const broken = makeThrowingStorage();
    expect(writeTreeCompareOverlay({ label: "x", added: [1], removed: [], createdAt: 1 }, broken)).toBe(false);
    expect(readTreeCompareOverlay(broken)).toBeNull();
    expect(writeTreeSidebarIntent("attr", broken)).toBe(false);
    expect(consumeTreeSidebarIntent(broken)).toBeNull();
  });
});
