import { describe, test, expect } from "bun:test";
import { handleApiRequest } from "../../public/_worker.js";

const payload = {
  realm: "cn",
  league: "测试",
  category: "jewel",
  unique: true,
  stats: [{ id: "explicit.stat_681332047", min: 5 }],
  price: { max: 2, currency: "divine" },
};
function search(input: unknown = payload, origin = "https://app.test") {
  return new Request("https://app.test/api/trade/search", {
    method: "POST",
    headers: { origin, cookie: "test=private" },
    body: JSON.stringify(input),
  });
}
describe("anonymous Trade2 proxy", () => {
  test("allowlists both realms and filters leagues", async () => {
    for (const [realm, host] of [
      ["intl", "www.pathofexile.com"],
      ["cn", "poe.game.qq.com"],
    ]) {
      const res = await handleApiRequest(
        new Request("https://app.test/api/trade/leagues?realm=" + realm),
        async (url: string, opts: RequestInit) => {
          expect(url).toBe("https://" + host + "/api/trade2/data/leagues");
          expect(opts.credentials).toBe("omit");
          expect(opts.redirect).toBe("manual");
          return Response.json({
            result: [{ id: "A", realm: "poe2" }, { id: "A" }, { id: "B", realm: "pc" }],
          });
        },
      );
      expect(await res.json()).toEqual({ leagues: ["A"] });
    }
  });
  test("fetches one page with stat/price filters and omits account and browser data", async () => {
    const urls: string[] = [];
    const res = await handleApiRequest(search(), async (url: string, opts: RequestInit) => {
      urls.push(url);
      expect(new Headers(opts.headers).has("cookie")).toBe(false);
      if (urls.length === 1) {
        const { query } = JSON.parse(opts.body as string);
        expect(query.filters.type_filters.filters.category.option).toBe("jewel");
        expect(query.filters.type_filters.filters.rarity.option).toBe("unique");
        expect(query.filters.trade_filters.filters.price.max).toBe(2);
        expect(query.stats[0].filters[0]).toEqual({
          id: payload.stats[0].id,
          value: { min: 5 },
        });
        return Response.json({
          id: "search",
          result: Array.from({ length: 20 }, (_, i) => String(i)),
        });
      }
      return Response.json({
        result: [
          {
            item: { baseType: "Ruby", id: "private" },
            listing: { account: { name: "private" }, price: { amount: 1, currency: "divine" } },
          },
        ],
      });
    });
    expect(urls).toEqual([
      "https://poe.game.qq.com/api/trade2/search/poe2/" + encodeURIComponent(payload.league),
      "https://poe.game.qq.com/api/trade2/fetch/0,1,2,3,4,5,6,7,8,9?query=search",
    ]);
    expect((await res.json()).result).toEqual([
      { item: { baseType: "Ruby" }, price: { amount: 1, currency: "divine" } },
    ]);
  });
  test("refuses invalid origins, categories, IDs and paths before any fetch", async () => {
    let calls = 0;
    for (const req of [
      search(payload, "https://other.test"),
      ...[
        { realm: "constructor" },
        { category: "abc" },
        { league: ".." },
        { league: "x/y" },
        { league: "x\u0000y" },
        { league: "x\u007fy" },
        { stats: [{ id: "x", min: 2 }] },
        { price: { max: -5 } },
        { league: "a".repeat(20000) },
      ].map((extra) => search({ ...payload, ...extra })),
    ]) {
      const res = await handleApiRequest(req, () => {
        calls++;
        throw Error();
      });
      expect([400, 403, 413]).toContain(res.status);
    }
    expect(calls).toBe(0);
  });
  test("stops immediately on denial, rate limits and challenges at either step", async () => {
    for (const status of [403, 429, 200])
      for (const step of [1, 2]) {
        let calls = 0;
        const res = await handleApiRequest(search(), async () => {
          if (++calls < step) return Response.json({ id: "q", result: ["x"] });
          return new Response("denied", {
            status,
            headers: status === 200 ? { "cf-mitigated": "challenge" } : { "retry-after": "30" },
          });
        });
        expect(calls).toBe(step);
        expect(res.status).toBe(status === 429 ? 429 : 403);
        if (status === 429) expect(res.headers.get("retry-after")).toBe("30");
      }
  });
  test("keeps identical league names isolated per realm and never fails over across realms", async () => {
    const sharedLeague = { ...payload, league: "Standard" };
    for (const [realm, host, expectedStatus] of [
      ["intl", "www.pathofexile.com", "online"],
      ["cn", "poe.game.qq.com", "any"],
    ] as const) {
      const urls: string[] = [];
      const res = await handleApiRequest(
        search({ ...sharedLeague, realm }),
        async (url: string, opts: RequestInit) => {
          urls.push(url);
          if (urls.length === 1) {
            expect(JSON.parse(opts.body as string).query.status.option).toBe(expectedStatus);
            return Response.json({ id: `q_${realm}`, result: [] });
          }
          throw new Error("unexpected extra fetch");
        },
      );
      expect(res.status).toBe(200);
      expect(urls).toEqual([`https://${host}/api/trade2/search/poe2/Standard`]);
      expect(await res.json()).toEqual({
        result: [],
        url: `https://${host}/trade2/search/poe2/Standard/q_${realm}`,
      });
    }

    // A 429 on intl never retries or redirects to cn.
    const failedHosts: string[] = [];
    const failed = await handleApiRequest(
      search({ ...sharedLeague, realm: "intl" }),
      async (url: string) => {
        failedHosts.push(new URL(url).host);
        return new Response("limited", { status: 429 });
      },
    );
    expect(failed.status).toBe(429);
    expect(failedHosts).toEqual(["www.pathofexile.com"]);
  });
});
