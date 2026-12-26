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
    loadPack: () => JSON.stringify({ schema_version: 3 }),
    loadLocalePack: () => JSON.stringify({ schema_version: 1 }),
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
  });

  test("handles /api/eval, /api/what-if, /api/plan and closes sessions", async () => {
    const { bindings, closedSessions } = makeFakeWasm();
    const handle = createWorkerHandler(bindings);

    const evalRes = await handle(
      new Request("https://example.test/api/eval", {
        method: "POST",
        body: JSON.stringify({ build: SAMPLE_BUILD, metrics: ["combined_dps"] }),
      }),
    );
    expect(evalRes.status).toBe(200);
    expect((await evalRes.json()).metrics.combined_dps).toBe(420.5);

    const wiRes = await handle(
      new Request("https://example.test/api/what-if", {
        method: "POST",
        body: JSON.stringify({ build: SAMPLE_BUILD, patches: [], metrics: ["combined_dps"] }),
      }),
    );
    expect(wiRes.status).toBe(200);
    expect((await wiRes.json()).deltas[0].delta).toBe(50);

    const planRes = await handle(
      new Request("https://example.test/api/plan", {
        method: "POST",
        body: JSON.stringify({
          build: SAMPLE_BUILD,
          kind: "passives",
          candidates: [101, 102],
          metric: "combined_dps",
          top_k: 5,
        }),
      }),
    );
    expect(planRes.status).toBe(200);
    expect((await planRes.json()).ranked[0].id).toBe("102");

    expect(closedSessions).toEqual([1, 2, 3]);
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

    const okRes = await handler(
      new Request("https://example.com/api/import-code", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ code: "eJxvalid" }),
      }),
    );
    expect(okRes.status).toBe(200);
    const okJson = (await okRes.json()) as { summary: { class_name: string } };
    expect(okJson.summary.class_name).toBe("Warrior");

    const badRes = await handler(
      new Request("https://example.com/api/import-code", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ code: "" }),
      }),
    );
    expect(badRes.status).toBe(400);
  });

  test("enforces 405, 413, 404, and closes session even on eval error", async () => {
    const { bindings, closedSessions } = makeFakeWasm({ failEval: true });
    const handle = createWorkerHandler(bindings);

    const methodRes = await handle(new Request("https://example.test/api/eval", { method: "GET" }));
    expect(methodRes.status).toBe(405);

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

    const badMetrics = await handle(
      new Request("https://example.test/api/eval", {
        method: "POST",
        body: JSON.stringify({ build: SAMPLE_BUILD, metrics: "max_life" }),
      }),
    );
    expect(badMetrics.status).toBe(400);

    const badTopK = await handle(
      new Request("https://example.test/api/plan", {
        method: "POST",
        body: JSON.stringify({ build: SAMPLE_BUILD, kind: "passives", candidates: [101], top_k: 0.5 }),
      }),
    );
    expect(badTopK.status).toBe(400);

    const errRes = await handle(
      new Request("https://example.test/api/eval", {
        method: "POST",
        body: JSON.stringify({ build: SAMPLE_BUILD, metrics: ["combined_dps"] }),
      }),
    );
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
