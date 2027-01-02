import { describe, expect, test } from "bun:test";
import type { PobrWasmBindings } from "../../../packages/sdk/src/index.ts";
import workerDefault, { createWorkerHandler } from "./index.ts";

const SAMPLE_BUILD = { level: 90, base_life: 1000, base_mana: 300, base_es: 0 };

function makeFakeWasm(opts?: { failEval?: boolean }): {
  bindings: PobrWasmBindings;
  closedSessions: number[];
} {
  let nextId = 1;
  const closedSessions: number[] = [];
  const bindings: PobrWasmBindings = {
    loadPack: () => JSON.stringify({ schema_version: 4 }),
    loadLocalePack: () => JSON.stringify({ schema_version: 2 }),
    openSession: () => nextId++,
    applyPatch: () => {},
    evalSession: () => {
      if (opts?.failEval) {
        throw new Error("bad metric");
      }
      return JSON.stringify({
        complete: true,
        metrics: { combined_dps: 420.5 },
        coverage_gate: { modeled_slots: 1, no_combat_slots: 0, unsupported: [], ambiguous: [] },
        active_skill_stats: {},
        trigger_rates: {},
      });
    },
    evalBatch: () =>
      JSON.stringify({ metric_ids: ["combined_dps"], values: [420.5], complete: [true], unsupported_counts: [0] }),
    whatIf: () =>
      JSON.stringify({
        complete: true,
        deltas: [{ metric: "combined_dps", before: 100, after: 150, delta: 50, pct_change: 50 }],
        coverage_gate: { modeled_slots: 1, no_combat_slots: 0, unsupported: [], ambiguous: [] },
      }),
    inspectSession: () => JSON.stringify({}),
    diagnoseSession: () => JSON.stringify({}),
    diffSessions: () => JSON.stringify({}),
    applyPatches: () => JSON.stringify({}),
    searchCatalog: () => JSON.stringify({ kind: "skills", total: 0, items: [] }),
    skillDetail: () => JSON.stringify({}),
    planSupports: () =>
      JSON.stringify({ metric: "combined_dps", baseline: 100, baseline_complete: true, ranked: [], incomplete: [] }),
    planTree: (_, raw) => {
      const request = JSON.parse(raw);
      if (request.scope.start_node !== 1) throw Error("invalid tree start");
      return JSON.stringify({ mode: request.mode, rows: [] });
    },
    planPassives: () =>
      JSON.stringify({
        metric: "combined_dps",
        baseline: 100,
        baseline_complete: true,
        ranked: [{ id: "102", before: 100, after: 130, delta: 30, pct_change: 30, complete: true, unsupported_count: 0 }],
        incomplete: [],
      }),
    planBaseItems: () =>
      JSON.stringify({
        metric: "combined_dps",
        baseline: 100,
        baseline_complete: true,
        ranked: [{ id: "sword_t2", before: 100, after: 200, delta: 100, pct_change: 100, complete: true, unsupported_count: 0 }],
        incomplete: [],
      }),
    decodeItemText: () => JSON.stringify({}),
    decodeBuildCode: () => JSON.stringify({}),
    exportBuildCode: (doc) => "code:" + doc,
    exportPlannerFile: (doc) => JSON.stringify({ json: doc, warnings: [] }),
    importPlannerFile: (json) => json,
    importWeGameJson: (json) => json,
    importBuildCode: (code) => {
      if (code === "invalid") {
        throw new Error("invalid build code");
      }
      return JSON.stringify({
        build: SAMPLE_BUILD,
        summary: {
          level: 89,
          class_name: "Warrior",
          ascendancy_name: "Smith of Kitava",
          main_skill: "Infernal Step",
          passive_count: 142,
          equipped_bases_count: 10,
          decoded_item_packets: 10,
          unmatched_item_lines: 12,
        },
      });
    },
    closeSession: (id) => {
      closedSessions.push(id);
      return true;
    },
  };
  return { bindings, closedSessions };
}

function post(route: string, body: unknown) {
  return new Request(`https://example.test/api/${route}`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(body),
  });
}

describe("@pobr/worker", () => {
  test("serves health at /health and CORS preflight on OPTIONS", async () => {
    const { bindings } = makeFakeWasm();
    const handle = createWorkerHandler(bindings);

    const optRes = await handle(new Request("https://example.test/api/eval", { method: "OPTIONS" }));
    expect(optRes.status).toBe(204);
    expect(optRes.headers.get("access-control-allow-origin")).toBe("*");

    const healthRes = await handle(new Request("https://example.test/health"));
    expect(healthRes.status).toBe(200);
    expect(await healthRes.json()).toEqual({ status: "ok", runtime: "pobr-edge-worker" });
    bindings.coreVersion = () => "0.3.0-rc.1";
    const active = await handle(new Request("https://example.test/health"));
    expect((await active.json()).core_version).toBe("0.3.0-rc.1");
  });

  test("handles /api/eval, /api/what-if, /api/plan and closes sessions", async () => {
    const { bindings, closedSessions } = makeFakeWasm();
    const handle = createWorkerHandler(bindings);

    const evalRes = await handle(post("eval", { build: SAMPLE_BUILD, metrics: ["combined_dps"] }));
    expect(evalRes.status).toBe(200);
    expect((await evalRes.json()).metrics.combined_dps).toBe(420.5);

    const wiRes = await handle(post("what-if", { build: SAMPLE_BUILD, patches: [], metrics: ["combined_dps"] }));
    expect(wiRes.status).toBe(200);
    expect((await wiRes.json()).deltas[0].delta).toBe(50);

    const planRes = await handle(post("plan", {
      build: SAMPLE_BUILD,
      kind: "passives",
      candidates: [101, 102],
      metric: "combined_dps",
      top_k: 5,
    }));
    expect(planRes.status).toBe(200);
    expect((await planRes.json()).ranked[0].id).toBe("102");

    expect(closedSessions).toEqual([1, 2, 3]);
  });

  test("catalog requests stay outside build sessions and retain native monster IDs", async () => {
    const { bindings, closedSessions } = makeFakeWasm();
    const calls: string[][] = [];
    const result = { kind: "monsters", total: 1, items: [{ id: "monster", name: "Test" }] };
    bindings.searchCatalog = (...args) => { calls.push(args); return JSON.stringify(result); };
    const handle = createWorkerHandler(bindings);
    const query = { query: "Test", limit: 3 };
    const response = await handle(post("catalog", { kind: "monsters", query, locale: "zh-CN" }));
    expect(await response.json()).toEqual(result);
    for (const body of [{ kind: "foo" }, { kind: "skills", query: [] }, { kind: "monsters", locale: "foo" }]) {
      expect((await handle(post("catalog", body))).status).toBe(400);
    }
    expect(calls).toEqual([[JSON.stringify("monsters"), JSON.stringify(query), "zh-CN"]]);
    expect(closedSessions).toEqual([]);
  });

  test("decodes item text without a session and validates input before calling WASM", async () => {
    const { bindings, closedSessions } = makeFakeWasm();
    const calls: string[][] = [];
    const lines = [{ status: "unmatched", raw_line: "测试" }];
    bindings.decodeItemText = (...args) => {
      calls.push(args);
      if (args[0] === "bad") throw new Error("decoder error");
      return JSON.stringify(lines);
    };
    const handle = createWorkerHandler(bindings);
    const input = { text: "测试", locale: "zh-CN", slot: "shield" };
    const decode = (body: unknown) => handle(post("decode-item", body));
    const response = await decode(input);
    expect(response.status).toBe(200);
    expect(await response.json()).toEqual(lines);
    for (const invalid of [{ text: " " }, { locale: "zh" }, { slot: "boots" }, { slot: null }]) {
      expect((await decode({ ...input, ...invalid })).status).toBe(400);
    }
    expect(calls).toEqual([["测试", '"zh-CN"', '"shield"']]);
    expect((await decode({ ...input, text: "bad" })).status).toBe(400);
    expect(closedSessions).toEqual([]);
  });

  test("forwards batch rows and coverage and closes sessions on invalid input and WASM errors", async () => {
    const { bindings, closedSessions } = makeFakeWasm();
    const patches = [[], [{ op: "allocate_passive", graph_id: 101 }]];
    const metrics = ["max_life", "freeze_duration"];
    const result = {
      metric_ids: metrics, values: [1000, 0, 1050, 0],
      complete: [true, false], unsupported_counts: [0, 1], added_unsupported_counts: [0, 1],
    };
    bindings.evalBatch = (id, rows, ids) => {
      expect(id).toBe(1);
      expect(JSON.parse(rows)).toEqual(patches);
      expect(JSON.parse(ids)).toEqual(metrics);
      return JSON.stringify(result);
    };
    const handle = createWorkerHandler(bindings);
    const batch = (rows: unknown, ids: unknown = metrics) =>
      handle(post("eval-batch", { build: SAMPLE_BUILD, patches: rows, metrics: ids }));
    const response = await batch(patches);
    expect(response.status).toBe(200);
    expect(await response.json()).toEqual(result);
    for (const res of [await batch(undefined), await batch(patches.flat()), await batch(patches, [])]) {
      expect(res.status).toBe(400);
      expect((await res.json()).error.kind).toBe("bad_request");
    }
    bindings.evalBatch = () => {
      throw new Error("cell budget exceeded");
    };
    const rejected = await batch(patches);
    expect(rejected.status).toBe(400);
    expect((await rejected.json()).error.kind).toBe("eval_error");
    expect(closedSessions).toEqual([1, 2, 3, 4, 5]);
  });

  test("routes tree requests without candidate lists and closes failed sessions", async () => {
    const { bindings, closedSessions } = makeFakeWasm();
    const handle = createWorkerHandler(bindings);
    for (const start_node of [1, 2]) {
      const request = { mode: "refund", metric: "max_life", scope: { class_starts: [1], start_node } };
      const res = await handle(new Request("https://example.test/api/plan", {
        method: "POST",
        body: JSON.stringify({ build: SAMPLE_BUILD, kind: "tree", request }),
      }));
      expect(res.status).toBe(start_node === 1 ? 200 : 400);
      if (res.ok) expect(await res.json()).toEqual({ mode: "refund", rows: [] });
    }
    expect(closedSessions).toEqual([1, 2]);
  });

  test("handles /api/import-code with 200 and 400", async () => {
    const { bindings } = makeFakeWasm();
    const handler = createWorkerHandler(bindings);

    const okRes = await handler(post("import-code", { code: "eJxvalid" }));
    expect(okRes.status).toBe(200);
    const okJson = (await okRes.json()) as { summary: { class_name: string } };
    expect(okJson.summary.class_name).toBe("Warrior");

    const badRes = await handler(post("import-code", { code: "" }));
    expect(badRes.status).toBe(400);
  });

  test("enforces 405, 413, 404, and closes session even on eval error", async () => {
    const { bindings, closedSessions } = makeFakeWasm({ failEval: true });
    const handle = createWorkerHandler(bindings);

    for (const route of ["eval", "eval-batch", "decode-item"]) {
      const methodRes = await handle(new Request(`https://example.test/api/${route}`));
      expect(methodRes.status).toBe(405);
    }

    const tooLargeRes = await handle(
      new Request("https://example.test/api/eval", {
        method: "POST",
        headers: { "content-length": String(2 * 1024 * 1024) },
        body: "{}",
      }),
    );
    expect(tooLargeRes.status).toBe(413);

    const notFoundRes = await handle(new Request("https://example.test/unknown"));
    expect(notFoundRes.status).toBe(404);

    const postHealth = await handle(new Request("https://example.test/health", { method: "POST" }));
    expect(postHealth.status).toBe(405);

    const badMetrics = await handle(post("eval", { build: SAMPLE_BUILD, metrics: "max_life" }));
    expect(badMetrics.status).toBe(400);

    const badTopK = await handle(post("plan", {
      build: SAMPLE_BUILD, kind: "passives", candidates: [101], top_k: 0.5,
    }));
    expect(badTopK.status).toBe(400);

    const errRes = await handle(post("eval", { build: SAMPLE_BUILD, metrics: ["combined_dps"] }));
    expect(errRes.status).toBe(400);
    expect(closedSessions).toEqual([1, 2, 3]);

    const defaultHealth = await workerDefault.fetch(new Request("https://example.test/health"));
    expect(defaultHealth.status).toBe(200);
    const defaultEval = await workerDefault.fetch(
      new Request("https://example.test/api/eval", { method: "POST", body: "{}" }),
    );
    expect(defaultEval.status).toBe(503);
  });
});
