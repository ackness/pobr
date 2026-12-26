// Fixed Trade2 origins. Never forward the browser's headers, cookies or redirects.
const hosts = { intl: "https://www.pathofexile.com", cn: "https://poe.game.qq.com" };
const categories = new Set([
  "accessory.amulet",
  "accessory.ring",
  "accessory.belt",
  "armour.chest",
  "armour.helmet",
  "armour.gloves",
  "armour.boots",
  "armour.quiver",
  "armour.shield",
  "armour.focus",
  "weapon.bow",
  "weapon.crossbow",
  "weapon.staff",
  "weapon.warstaff",
  "weapon.talisman",
  "weapon.onemace",
  "weapon.twomace",
  "weapon.wand",
  "weapon.sceptre",
  "weapon.spear",
  "weapon.flail",
  "weapon.claw",
  "weapon.dagger",
  "weapon.onesword",
  "weapon.oneaxe",
  "jewel",
  "flask",
  "flask.charm",
]);

function validLeague(s) {
  return (
    typeof s === "string" &&
    s.length <= 128 &&
    !!s.trim() &&
    !/^[.]+$|[\/\\?#\x00-\x1f]/.test(s.trim())
  );
}

function queryFor({ category, league, realm, stats = [], price, unique = false }) {
  if (
    typeof unique !== "boolean" ||
    !validLeague(league) ||
    !categories.has(category) ||
    !Array.isArray(stats) ||
    stats.length > 12 ||
    stats.some(
      (s) =>
        typeof s?.id !== "string" ||
        !/^explicit\.stat_\d{1,12}$/.test(s.id) ||
        !Number.isFinite(s.min),
    ) ||
    (price !== undefined &&
      (!Number.isFinite(price?.max) ||
        price.max <= 0 ||
        !["divine", "exalted", "chaos"].includes(price.currency)))
  )
    return null;
  return {
    query: {
      status: { option: realm === "cn" ? "any" : "online" },
      stats: [{ type: "and", filters: stats.map(({ id, min }) => ({ id, value: { min } })) }],
      filters: {
        type_filters: {
          filters: {
            category: { option: category },
            ...(unique ? { rarity: { option: "unique" } } : {}),
          },
        },
        ...(price
          ? {
              trade_filters: { filters: { price: { max: price.max, option: price.currency } } },
            }
          : {}),
      },
    },
    sort: { price: "asc" },
  };
}

export async function handleTradeRequest(
  request,
  { readJson, itemFields, headers },
  fetcher = fetch,
) {
  const url = new URL(request.url);
  const leagues = url.pathname === "/api/trade/leagues";
  if (!leagues && url.pathname !== "/api/trade/search") return null;
  const fail = (status, retry) =>
    Response.json(
      { error_code: `trade_${status}` },
      { status, headers: { ...headers, ...(retry ? { "retry-after": retry } : {}) } },
    );
  if (request.method !== (leagues ? "GET" : "POST")) return fail(405);
  const origin = request.headers.get("origin");
  if (
    (origin && origin !== url.origin) ||
    request.headers.get("sec-fetch-site") === "cross-site"
  )
    return fail(403);
  let input;
  try {
    input = leagues ? { realm: url.searchParams.get("realm") } : await readJson(request, 16384);
  } catch (e) {
    return fail(e.tooLarge ? 413 : 400);
  }
  if (typeof input?.realm !== "string" || !Object.hasOwn(hosts, input.realm)) return fail(400);
  const host = hosts[input.realm];
  async function upstream(path, body) {
    const res = await fetcher(host + "/api/trade2/" + path, {
      method: body ? "POST" : "GET",
      credentials: "omit",
      redirect: "manual",
      signal: AbortSignal.timeout(10000),
      headers: {
        accept: "application/json",
        "user-agent": "PoBR (+https://github.com/ackness/pobr)",
        ...(body ? { "content-type": "application/json" } : {}),
      },
      body: body ? JSON.stringify(body) : undefined,
    });
    const blocked =
      res.headers.get("cf-mitigated") === "challenge" ||
      res.headers.get("content-type")?.includes("text/html");
    if (!res.ok || blocked) {
      await res.body?.cancel();
      throw fail(
        res.status === 429 ? 429 : blocked || [401, 403].includes(res.status) ? 403 : 502,
        res.headers.get("retry-after"),
      );
    }
    return readJson(res, leagues ? 262144 : 4194304);
  }
  try {
    if (leagues) {
      const data = await upstream("data/leagues");
      const ids = data.result
        .filter((r) => (!r.realm || r.realm === "poe2") && validLeague(r.id))
        .map((r) => r.id);
      if (!ids.length) return fail(502);
      return Response.json(
        { leagues: [...new Set(ids)] },
        { headers: { ...headers, "cache-control": "public, max-age=600" } },
      );
    }
    const query = queryFor(input);
    if (!query) return fail(400);
    const league = encodeURIComponent(input.league.trim());
    const search = await upstream("search/poe2/" + league, query);
    if (
      typeof search.id !== "string" ||
      !/^[\w-]{1,128}$/.test(search.id) ||
      !Array.isArray(search.result)
    )
      return fail(502);
    // A single fetch page. No pagination or retries on anonymous endpoints.
    const ids = search.result.slice(0, 10);
    if (ids.some((id) => typeof id !== "string" || !/^[\w-]{1,128}$/.test(id)))
      return fail(502);
    const data = ids.length
      ? await upstream(`fetch/${ids.join(",")}?query=${search.id}`)
      : { result: [] };
    const result = data.result
      .slice(0, 10)
      .filter((r) => r?.item)
      .map(({ item, listing }) => {
        const price = listing?.price;
        return {
          item: itemFields(item),
          price: price && { amount: price.amount, currency: price.currency },
        };
      });
    return Response.json(
      { result, url: `${host}/trade2/search/poe2/${league}/${search.id}` },
      { headers },
    );
  } catch (e) {
    return e instanceof Response ? e : fail(e.name === "TimeoutError" ? 504 : 502);
  }
}
