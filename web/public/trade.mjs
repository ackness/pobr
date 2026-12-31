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
const STAT_ID_RE =
  /^(?:(?:explicit|implicit|enchant|rune|fractured|desecrated|crafted)\.(?:stat_\d{1,12}(?:\|\d{1,10})?|forgemarked\|\d{1,6})|pseudo\.pseudo_[a-z0-9_]{1,64}|skill\.[a-z0-9_]{1,64})$/;
const GROUP_TYPES = new Set(["and", "count", "not", "weight"]);
const STATUS_OPTIONS = new Set(["online", "any", "securable"]);
const RARITY_OPTIONS = new Set(["unique", "nonunique", "rare", "magic", "normal"]);
const CURRENCY_OPTIONS = new Set(["divine", "exalted", "chaos"]);
const WEAPON_FILTER_KEYS = new Set(["damage", "dps", "pdps", "edps", "aps", "crit", "reload_time", "rune_sockets", "spirit"]);
const ARMOUR_FILTER_KEYS = new Set(["ar", "ev", "es", "block", "rune_sockets", "spirit"]);
const REQ_FILTER_KEYS = new Set(["lvl", "str", "dex", "int"]);
const MISC_RANGE_KEYS = new Set(["ilvl", "quality", "gem_sockets"]);
const MISC_BOOL_KEYS = new Set(["corrupted", "mirrored", "sanctified", "fractured_item", "desecrated"]);
const MAX_GROUPS = 6;
const MAX_TOTAL_FILTERS = 40;

function validLeague(s) {
  return (
    typeof s === "string" &&
    s.length <= 128 &&
    !!s.trim() &&
    !/^\s*\.+\s*$|[/\\?#\p{Cc}]/u.test(s)
  );
}

function validLabel(s) {
  return typeof s === "string" && s.trim().length > 0 && s.length <= 80 && !/[\p{Cc}]/u.test(s);
}

function parseRange(raw, { minBound = -1e9, maxBound = 1e9, integer = false } = {}) {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return null;
  const out = {};
  for (const key of ["min", "max"]) {
    if (raw[key] === undefined) continue;
    const v = raw[key];
    if (
      typeof v !== "number" ||
      !Number.isFinite(v) ||
      v < minBound ||
      v > maxBound ||
      (integer && !Number.isInteger(v))
    ) {
      return null;
    }
    out[key] = v;
  }
  if (out.min === undefined && out.max === undefined) return null;
  if (out.min !== undefined && out.max !== undefined && out.min > out.max) return null;
  return out;
}

function parseStatGroups(stats, statGroups) {
  if (statGroups !== undefined) {
    if (!Array.isArray(statGroups) || statGroups.length === 0 || statGroups.length > MAX_GROUPS) {
      return null;
    }
    let totalFilters = 0;
    const out = [];
    for (const group of statGroups) {
      if (!group || typeof group !== "object" || !GROUP_TYPES.has(group.type)) return null;
      if (group.disabled !== undefined && typeof group.disabled !== "boolean") return null;
      if (!Array.isArray(group.filters) || (group.type !== "and" && group.filters.length === 0)) {
        return null;
      }
      totalFilters += group.filters.length;
      if (totalFilters > MAX_TOTAL_FILTERS) return null;

      let groupValue;
      if (group.value !== undefined) {
        if (group.type === "and" || group.type === "not") return null;
        groupValue = parseRange(
          group.value,
          group.type === "count" ? { minBound: 0, maxBound: MAX_TOTAL_FILTERS, integer: true } : {},
        );
        if (!groupValue) return null;
      }

      const filters = [];
      for (const f of group.filters) {
        if (!f || typeof f !== "object" || typeof f.id !== "string" || !STAT_ID_RE.test(f.id)) {
          return null;
        }
        if (f.disabled !== undefined && typeof f.disabled !== "boolean") return null;
        let value;
        if (f.value !== undefined) {
          if (typeof f.value !== "object" || Array.isArray(f.value)) return null;
          value = {};
          if (f.value.min !== undefined || f.value.max !== undefined) {
            const range = parseRange({ min: f.value.min, max: f.value.max });
            if (!range) return null;
            Object.assign(value, range);
          }
          if (f.value.weight !== undefined) {
            const w = f.value.weight;
            if (
              group.type !== "weight" ||
              typeof w !== "number" ||
              !Number.isFinite(w) ||
              w === 0 ||
              Math.abs(w) > 1e6
            ) {
              return null;
            }
            value.weight = w;
          }
          if (!Object.keys(value).length) value = undefined;
        }
        filters.push({
          id: f.id,
          ...(f.disabled ? { disabled: true } : {}),
          ...(value ? { value } : {}),
        });
      }
      out.push({
        type: group.type,
        ...(group.disabled ? { disabled: true } : {}),
        ...(groupValue ? { value: groupValue } : {}),
        filters,
      });
    }
    return out;
  }

  if (!Array.isArray(stats) || stats.length > MAX_TOTAL_FILTERS) return null;
  const filters = [];
  for (const s of stats) {
    if (!s || typeof s !== "object" || typeof s.id !== "string" || !STAT_ID_RE.test(s.id)) {
      return null;
    }
    if (s.min !== undefined || s.max !== undefined) {
      const range = parseRange({ min: s.min, max: s.max });
      if (!range) return null;
      filters.push({ id: s.id, value: range });
    } else {
      filters.push({ id: s.id });
    }
  }
  return [{ type: "and", filters }];
}

function parseRangeSection(raw, allowedKeys, integer = false) {
  if (raw === undefined) return undefined;
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return null;
  const out = {};
  for (const [k, v] of Object.entries(raw)) {
    if (!allowedKeys.has(k)) return null;
    const range = parseRange(v, { minBound: 0, maxBound: 1e7, integer });
    if (!range) return null;
    out[k] = range;
  }
  return Object.keys(out).length ? out : undefined;
}

function parseMiscSection(raw) {
  if (raw === undefined) return undefined;
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return null;
  const out = {};
  for (const [k, v] of Object.entries(raw)) {
    if (MISC_RANGE_KEYS.has(k)) {
      const range = parseRange(v, { minBound: 0, maxBound: 1000, integer: true });
      if (!range) return null;
      out[k] = range;
    } else if (MISC_BOOL_KEYS.has(k)) {
      if (v !== "true" && v !== "false" && typeof v !== "boolean") return null;
      out[k] = { option: String(v) };
    } else {
      return null;
    }
  }
  return Object.keys(out).length ? out : undefined;
}

function parseSort(sort, statGroups) {
  if (sort === undefined || sort === "price_asc") return { price: "asc" };
  if (sort === "statgroup_desc") {
    const idx = statGroups.findIndex((g) => g.type === "weight" && !g.disabled);
    return idx >= 0 ? { [`statgroup.${idx}`]: "desc" } : null;
  }
  if (typeof sort === "string") {
    const m = /^statgroup\.([0-5])$/.exec(sort);
    if (m) {
      const idx = Number(m[1]);
      if (statGroups[idx]?.type === "weight" && !statGroups[idx].disabled) {
        return { [`statgroup.${idx}`]: "desc" };
      }
    }
  }
  return null;
}

function queryFor({
  category,
  league,
  realm,
  stats = [],
  statGroups,
  price,
  unique = false,
  rarity,
  status,
  sort,
  name,
  type,
  equipment,
  requirements,
  misc,
}) {
  if (typeof unique !== "boolean" || !validLeague(league) || !categories.has(category)) return null;
  if (rarity !== undefined && !RARITY_OPTIONS.has(rarity)) return null;
  if (status !== undefined && !STATUS_OPTIONS.has(status)) return null;
  if (name !== undefined && !validLabel(name)) return null;
  if (type !== undefined && !validLabel(type)) return null;

  const parsedGroups = parseStatGroups(stats, statGroups);
  if (!parsedGroups) return null;

  const parsedSort = parseSort(sort, parsedGroups);
  if (!parsedSort) return null;

  let priceFilter;
  if (price !== undefined) {
    if (!price || typeof price !== "object" || !CURRENCY_OPTIONS.has(price.currency)) return null;
    const range = parseRange({ min: price.min, max: price.max }, { minBound: 0, maxBound: 1e7 });
    if (!range || (range.max !== undefined && range.max <= 0)) return null;
    priceFilter = { ...range, option: price.currency };
  }

  let equipFilters;
  if (equipment !== undefined) {
    const allowed = category.startsWith("weapon.")
      ? WEAPON_FILTER_KEYS
      : category.startsWith("armour.")
        ? ARMOUR_FILTER_KEYS
        : null;
    if (!allowed) return null;
    equipFilters = parseRangeSection(equipment, allowed, false);
    if (equipFilters === null) return null;
  }
  const reqFilters = parseRangeSection(requirements, REQ_FILTER_KEYS, true);
  if (reqFilters === null) return null;
  const miscFilters = parseMiscSection(misc);
  if (miscFilters === null) return null;

  const resolvedRarity = rarity ?? (unique ? "unique" : undefined);
  const filters = {
    type_filters: {
      filters: {
        category: { option: category },
        ...(resolvedRarity ? { rarity: { option: resolvedRarity } } : {}),
      },
    },
    ...(priceFilter ? { trade_filters: { filters: { price: priceFilter } } } : {}),
    ...(equipFilters ? { equipment_filters: { filters: equipFilters } } : {}),
    ...(reqFilters ? { req_filters: { filters: reqFilters } } : {}),
    ...(miscFilters ? { misc_filters: { filters: miscFilters } } : {}),
  };

  return {
    query: {
      status: { option: status ?? (realm === "cn" ? "any" : "online") },
      ...(name ? { name: name.trim() } : {}),
      ...(type ? { type: type.trim() } : {}),
      stats: parsedGroups,
      filters,
    },
    sort: parsedSort,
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
    input = leagues ? { realm: url.searchParams.get("realm") } : await readJson(request, 32768);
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
    const total =
      typeof search.total === "number" && Number.isSafeInteger(search.total) && search.total >= 0
        ? search.total
        : undefined;
    return Response.json(
      {
        result,
        url: `${host}/trade2/search/poe2/${league}/${search.id}`,
        ...(total !== undefined ? { total } : {}),
      },
      { headers },
    );
  } catch (e) {
    return e instanceof Response ? e : fail(e.name === "TimeoutError" ? 504 : 502);
  }
}
