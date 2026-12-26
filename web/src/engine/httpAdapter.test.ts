import { describe, expect, test } from "bun:test";
import { EngineApiError, HttpEngineAdapter, normalizeApiBase } from "./httpAdapter";
import type { BuildSpec, EvalReport, WhatIfReport } from "./types";

const FIXTURE_BASE_MACE =
  "Metadata/Items/Weapons/OneHandWeapons/OneHandMaces/FourOneHandMace1";

const SAMPLE_BUILD: BuildSpec = {
  level: 80,
  base_life: 1080,
  base_mana: 420,
  base_es: 0,
  equipped_bases: [["weapon_main", FIXTURE_BASE_MACE]],
  allocated_passives: [12450],
  scenario: {
    enemy_level: 80,
    enemy_armour: 12000,
    conditions: [],
    vars: {},
  },
};

describe("HttpEngineAdapter", () => {
  test("normalizes trailing slashes from apiBase", () => {
    expect(normalizeApiBase("http://127.0.0.1:8787///")).toBe(
      "http://127.0.0.1:8787",
    );
    expect(normalizeApiBase("  ")).toBe("");
  });

  test("calls GET /health and parses response", async () => {
    const seen: Array<{ url: string; method?: string }> = [];
    const adapter = new HttpEngineAdapter("http://localhost:8787/", async (input, init) => {
      seen.push({ url: String(input), method: init?.method });
      return new Response(
        JSON.stringify({ status: "ok", runtime: "worker", pack: "poe2-0.1" }),
        { status: 200, headers: { "content-type": "application/json" } },
      );
    });

    const health = await adapter.health();
    expect(health).toEqual({
      status: "ok",
      runtime: "worker",
      pack: "poe2-0.1",
    });
    expect(seen).toEqual([{ url: "http://localhost:8787/health", method: "GET" }]);
    for (const body of [{ status: "unavailable" }, { status: "ok", wasm_bound: false }]) {
      const unready = new HttpEngineAdapter("", async () => Response.json(body));
      await expect(unready.health()).rejects.toThrow();
    }
  });

  test("serializes POST /api/eval payload and parses EvalReport", async () => {
    let capturedBody = "";
    const mockReport: EvalReport = {
      complete: true,
      metrics: { combined_dps: 1420.5, max_life: 1080 },
      coverage_gate: {
        modeled_slots: 1,
        no_combat_slots: 0,
        unsupported: [],
        ambiguous: [],
      },
      active_skill_stats: {},
      trigger_rates: {},
    };
    const adapter = new HttpEngineAdapter("", async (input, init) => {
      expect(String(input)).toBe("/api/eval");
      expect(init?.method).toBe("POST");
      capturedBody = String(init?.body ?? "");
      return new Response(JSON.stringify(mockReport), { status: 200 });
    });

    const report = await adapter.eval(SAMPLE_BUILD, ["combined_dps", "max_life"]);
    expect(report).toEqual(mockReport);
    expect(JSON.parse(capturedBody)).toEqual({
      build: SAMPLE_BUILD,
      metrics: ["combined_dps", "max_life"],
    });
  });

  test("preserves batch rows, metric order, coverage and cancellation", async () => {
    const signal = new AbortController().signal;
    const patches = [[], [{ op: "allocate_passive" as const, graph_id: 22104 }]];
    const result = {
      metric_ids: ["max_life", "freeze_duration"], values: [1080, 0, 1210, 0],
      complete: [true, false], unsupported_counts: [0, 1],
    };
    const adapter = new HttpEngineAdapter("", async (input, init) => {
      expect(String(input)).toBe("/api/eval-batch");
      expect(init?.method).toBe("POST");
      expect(init?.signal).toBe(signal);
      expect(JSON.parse(String(init?.body))).toEqual({
        build: SAMPLE_BUILD, patches, metrics: result.metric_ids,
      });
      return Response.json(result);
    });
    const report = await adapter.evalBatch(SAMPLE_BUILD, patches, ["max_life", "freeze_duration"], signal);
    expect(report).toEqual(result);
  });

  test("sends text, locale and slot to /api/decode-item without a build", async () => {
    const lines = [{ status: "unmatched", raw_line: "測試" }];
    const adapter = new HttpEngineAdapter("", async (input, init) => {
      expect(String(input)).toBe("/api/decode-item");
      expect(init?.method).toBe("POST");
      expect(JSON.parse(String(init?.body))).toEqual({ text: "測試", locale: "zh-TW", slot: "armour" });
      return Response.json(lines);
    });
    expect(await adapter.decodeItemText("測試", "zh-TW", "armour")).toEqual(lines);
  });

  test("serializes POST /api/what-if with BuildPatch op tags", async () => {
    let capturedBody = "";
    const mockReport: WhatIfReport = {
      complete: true,
      deltas: [
        {
          metric: "combined_dps",
          before: 1000,
          after: 1150,
          delta: 150,
          pct_change: 15,
        },
      ],
      coverage_gate: {
        modeled_slots: 1,
        no_combat_slots: 0,
        unsupported: [],
        ambiguous: [],
      },
    };
    const adapter = new HttpEngineAdapter("", async (input, init) => {
      expect(String(input)).toBe("/api/what-if");
      capturedBody = String(init?.body ?? "");
      return new Response(JSON.stringify(mockReport), { status: 200 });
    });

    const patches = [
      { op: "allocate_passive" as const, graph_id: 22104 },
      { op: "set_condition" as const, condition: "enemy_marked", active: true },
    ];
    const report = await adapter.whatIf(SAMPLE_BUILD, patches, ["combined_dps"]);
    expect(report).toEqual(mockReport);
    expect(JSON.parse(capturedBody)).toEqual({
      build: SAMPLE_BUILD,
      patches,
      metrics: ["combined_dps"],
    });
  });

  test("forwards tree scope and cancellation through /api/plan", async () => {
    const request = { mode: "refund" as const, metric: "max_life" as const, scope: {
      class_starts: [1], start_node: 1, protected_ids: [30],
    } };
    const signal = AbortSignal.abort();
    const adapter = new HttpEngineAdapter("", async (input, init) => {
      expect(String(input)).toBe("/api/plan");
      expect(JSON.parse(String(init?.body))).toEqual({ build: SAMPLE_BUILD, kind: "tree", request });
      expect(init?.signal).toBe(signal);
      signal.throwIfAborted();
      throw Error("request was not canceled");
    });
    await expect(adapter.planTree(SAMPLE_BUILD, request, signal)).rejects.toHaveProperty("name", "AbortError");
  });

  test("serializes POST /api/plan request and surfaces EngineApiError on failure", async () => {
    const adapter = new HttpEngineAdapter("http://api.local", async (input) => {
      expect(String(input)).toBe("http://api.local/api/plan");
      return new Response("invalid candidate id", {
        status: 400,
        statusText: "Bad Request",
      });
    });

    let caught: unknown;
    try {
      await adapter.plan({
        build: SAMPLE_BUILD,
        kind: "bases",
        slot: "weapon_main",
        candidates: ["bad/id"],
        metric: "combined_dps",
        top_k: 5,
      });
    } catch (err) {
      caught = err;
    }

    expect(caught).toBeInstanceOf(EngineApiError);
    const apiErr = caught as EngineApiError;
    expect(apiErr.status).toBe(400);
    expect(apiErr.detail).toContain("invalid candidate id");
  });
});
