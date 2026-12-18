import assert from 'node:assert/strict';
import { fileURLToPath } from 'node:url';
import { test } from 'node:test';
import { Miniflare } from 'miniflare';
import { fetchTradeLeagues } from '../public/_worker.js';

const url = 'https://www.wegame.com.cn/helper/poe2/#/share/SyntheticShareKey_123456';
const payloads = {
  GetRoleInfo: { role: { level: 59, class_name: 'Deadeye', openid: 'private' } },
  GetEquipments: { equipments: [{
    baseType: 'Linen Belt', id: 'private',
    desecratedMods: ['+10 to maximum Life'], mutatedMods: ['10% increased Damage'],
  }] },
  GetTalentTree: { talent_tree: { hashes: [], quest_stats: [] } },
  GetJewels: { jewel_data: '[]' },
  GetSkills: { skills: [] },
};

// Execute the deployed module in workerd; only outbound HTTP is mocked.
// No login, live share or network service is needed by this gate.
for (const redirects of [false, true]) {
  test(`Worker import ${redirects ? 'rejects redirects' : 'returns a calculation bundle'}`, async (t) => {
    const seen = [];
    const mf = new Miniflare({
      modules: true,
      scriptPath: fileURLToPath(new URL('../public/_worker.js', import.meta.url)),
      compatibilityDate: '2026-07-30',
      cf: false,
      outboundService: async (request) => {
        const target = new URL(request.url);
        assert.equal(target.origin, 'https://www.wegame.com.cn');
        const method = target.pathname.replace('/api/v1/wegame.pallas.poe2.Profile/', '');
        assert.ok(Object.hasOwn(payloads, method), target.pathname);
        assert.equal(request.method, 'POST');
        assert.deepEqual(await request.json(), {
          share_code: 'SyntheticShareKey_123456', area: 0, from_src: 'poe2_helper',
        });
        seen.push(method);
        return redirects
          ? new Response(null, { status: 302, headers: { location: 'https://example.com/unexpected' } })
          : Response.json({ result: { error_code: 0 }, ...payloads[method] });
      },
    });
    t.after(() => mf.dispose());
    const response = await mf.dispatchFetch('https://pobr.test/api/import/wegame', {
      method: 'POST',
      headers: { 'content-type': 'application/json', origin: 'https://pobr.test' },
      body: JSON.stringify({ url }),
    });
    const body = await response.json();
    assert.equal(response.status, redirects ? 424 : 200, JSON.stringify(body));
    assert.equal(response.headers.get('cache-control'), 'no-store');
    if (redirects) {
      assert.match(body.error, /HTTP 302/);
    } else {
      assert.equal(body.format, 'wegame');
      assert.equal(body.version, 1);
      assert.deepEqual(body.role, { level: 59, class_name: 'Deadeye' });
      assert.deepEqual(body.equipments, [{
        baseType: 'Linen Belt', desecratedMods: ['+10 to maximum Life'], mutatedMods: ['10% increased Damage'],
      }]);
      assert.deepEqual(body.skills, []);
      assert.equal(JSON.stringify(body).includes('private'), false);
      assert.deepEqual(seen.sort(), Object.keys(payloads).sort());
    }
  });
}

test('Worker loads official leagues and rejects arbitrary upstream realms', async (t) => {
  let calls = 0;
  const mf = new Miniflare({
    modules: true, cf: false, compatibilityDate: '2026-07-30',
    scriptPath: fileURLToPath(new URL('../public/_worker.js', import.meta.url)),
    outboundService: async (request) => {
      calls += 1;
      assert.equal(request.url, 'https://www.pathofexile.com/api/trade2/data/leagues');
      assert.equal(request.headers.get('user-agent'), 'PoBR (+https://github.com/ackness/pobr)');
      return Response.json({ result: [
        { id: 'Future League', realm: 'poe2' }, { id: 'Standard', realm: 'poe2' },
        { id: 'Wrong Game', realm: 'pc' },
      ] });
    },
  });
  t.after(() => mf.dispose());
  const response = await mf.dispatchFetch('https://pobr.test/api/trade/leagues?realm=intl');
  assert.equal(response.status, 200);
  assert.deepEqual(await response.json(), { leagues: ['Future League', 'Standard'] });
  assert.equal(response.headers.get('cache-control'), 'public, max-age=600');
  assert.equal(response.headers.get('x-content-type-options'), 'nosniff');
  const invalid = await mf.dispatchFetch('https://pobr.test/api/trade/leagues?realm=https://example.com');
  assert.equal(invalid.status, 400);
  assert.equal(invalid.headers.get('x-content-type-options'), 'nosniff');
  const missing = await mf.dispatchFetch('https://pobr.test/api/trade/unknown');
  assert.equal(missing.status, 404);
  assert.equal(missing.headers.get('x-content-type-options'), 'nosniff');
  assert.equal(missing.headers.get('cache-control'), 'no-store');
  assert.deepEqual(await missing.json(), { error: 'Not found.' });
  assert.equal(calls, 1);
});

for (const realm of ['intl', 'cn']) test(`Worker searches ${realm} stock with category/budget and returns only calculation fields`, async (t) => {
  const ids = Array.from({ length: 25 }, (_, i) => i.toString(16).padStart(64, '0'));
  let searches = 0, fetches = 0;
  const mf = new Miniflare({ modules: true, cf: false, compatibilityDate: '2026-07-30',
    scriptPath: fileURLToPath(new URL('../public/_worker.js', import.meta.url)),
    outboundService: async request => {
      const url = new URL(request.url);
      assert.equal(url.origin, realm === 'cn' ? 'https://poe.game.qq.com' : 'https://www.pathofexile.com');
      if (request.method === 'POST') {
        searches++;
        assert.equal(url.pathname, '/api/trade2/search/poe2/Future%20League');
        const body = await request.json();
        assert.equal(body.query.status.option, realm === 'cn' ? 'any' : 'online');
        assert.equal(body.query.filters.type_filters.filters.category.option, 'armour.quiver');
        assert.deepEqual(body.query.filters.trade_filters.filters.price, { option: 'exalted', max: 100 });
        assert.deepEqual(body.query.filters.req_filters.filters.lvl, { max: 80 });
        assert.equal(body.query.stats[0].filters[0].id, 'explicit.stat_123');
        assert.equal(body.sort['statgroup.0'], 'desc');
        return Response.json({ id: 'test-query', total: 200, result: ids });
      }
      fetches++;
      const batch = url.pathname.split('/').pop().split(',');
      assert.equal(batch.length, 10);
      return Response.json({ result: batch.map(id => ({ id, listing: {
        account: { name: 'SyntheticSeller' }, whisper: 'private-message', price: { amount: 10, currency: 'exalted' },
      }, item: { name: 'Synthetic Quiver', baseType: 'Broadhead Quiver', frameType: 2,
        explicitMods: [{ description: '20% increased Projectile Damage' }], account: 'private' } })) });
    },
  });
  t.after(() => mf.dispose());
  const send = body => mf.dispatchFetch('https://pobr.test/api/trade/search', { method: 'POST',
    headers: { 'content-type': 'application/json', origin: 'https://pobr.test' }, body: JSON.stringify(body) });
  const response = await send({ realm, league: 'Future League', category: 'armour.quiver',
    weighted: [{ id: 'explicit.stat_123', weight: 2 }], price: { max: 100, currency: 'exalted' }, maxLevel: 80 });
  const body = await response.json();
  assert.equal(response.status, 200, JSON.stringify(body));
  assert.equal(JSON.parse(new URL(body.listings[0].url).searchParams.get('q')).query.filters.trade_filters.filters.account.input, 'SyntheticSeller');
  assert.equal(body.sampled, 20); assert.equal(body.listings.length, 20); assert.equal(body.total, 200);
  assert.equal(JSON.stringify(body).includes('private'), false);
  assert.equal(response.headers.get('cache-control'), 'no-store');
  assert.equal(response.headers.get('x-content-type-options'), 'nosniff');
  assert.equal((await send({ realm: 'intl', league: 'Future League', category: '' })).status, 400);
  assert.equal(searches, 1); assert.equal(fetches, 2);
});

test('Worker accepts 1.0 off-hand weapon categories in trade search', async (t) => {
  const seen = [];
  const mf = new Miniflare({ modules: true, cf: false, compatibilityDate: '2026-07-30',
    scriptPath: fileURLToPath(new URL('../public/_worker.js', import.meta.url)),
    outboundService: async request => {
      const payload = JSON.parse(await request.text());
      seen.push(payload.query.filters.type_filters.filters.category.option);
      return Response.json({ id: 'q1', result: [], total: 0 });
    },
  });
  t.after(() => mf.dispose());
  const categories = ['weapon.claw', 'weapon.dagger', 'weapon.onesword', 'weapon.oneaxe'];
  for (const category of categories) {
    const response = await mf.dispatchFetch('https://pobr.test/api/trade/search', { method: 'POST',
      headers: { 'content-type': 'application/json', origin: 'https://pobr.test' },
      body: JSON.stringify({ realm: 'intl', league: 'Standard', category, weighted: [{ id: 'explicit.stat_1', weight: 1 }] }) });
    assert.equal(response.status, 200, category);
  }
  assert.deepEqual(seen, categories);
});

test('Worker preserves rate-limit errors without retrying or fetching listings', async t => {
  let calls = 0;
  const mf = new Miniflare({ modules: true, cf: false, compatibilityDate: '2026-07-30',
    scriptPath: fileURLToPath(new URL('../public/_worker.js', import.meta.url)),
    outboundService: async () => { calls++; return new Response('Limited', { status: 429, headers: { 'retry-after': '60' } }); },
  });
  t.after(() => mf.dispose());
  const response = await mf.dispatchFetch('https://pobr.test/api/trade/search', { method: 'POST',
    headers: { 'content-type': 'application/json', origin: 'https://pobr.test' },
    body: JSON.stringify({ realm: 'intl', league: 'Standard', category: 'gem', gem: { name: 'Fireball', level: 20, quality: 20 } }) });
  assert.equal(response.status, 429); assert.equal((await response.json()).retry_after, '60'); assert.equal(calls, 1);
});

test('anonymous complexity limit uses one explicit budget fallback and filters level requirements', async t => {
  let searches = 0;
  const ids = ['a'.repeat(64), 'b'.repeat(64)];
  const mf = new Miniflare({ modules: true, cf: false, compatibilityDate: '2026-07-30',
    scriptPath: fileURLToPath(new URL('../public/_worker.js', import.meta.url)),
    outboundService: async request => {
      if (request.method === 'POST') {
        searches++;
        if (searches === 1) return Response.json({ error: { code: 2, message: 'Query is too complex' } }, { status: 400 });
        const query = await request.json();
        assert.equal(searches, 2);
        assert.deepEqual(query.query.stats, [{ type: 'and', filters: [] }]);
        assert.equal(query.query.filters.type_filters.filters.category.option, 'accessory.amulet');
        assert.equal(query.query.filters.trade_filters.filters.price.max, 50);
        assert.equal(query.sort.price, 'desc');
        return Response.json({ id: 'simple', result: ids, total: 100 });
      }
      return Response.json({ result: ids.map((id, index) => ({ id,
        listing: { price: { amount: 40, currency: 'exalted' } },
        item: { baseType: 'Amber Amulet', requirements: [{ name: 'Level', values: [[String(50 + index * 40), 0]] }] },
      })) });
    },
  });
  t.after(() => mf.dispose());
  const response = await mf.dispatchFetch('https://pobr.test/api/trade/search', { method: 'POST',
    headers: { 'content-type': 'application/json', origin: 'https://pobr.test' },
    body: JSON.stringify({
      realm: 'intl', league: 'Standard', category: 'accessory.amulet', maxLevel: 60,
      weighted: [{ id: 'explicit.stat_123', weight: 1 }], price: { max: 50 },
    }) });
  const data = await response.json();
  assert.equal(response.status, 200, JSON.stringify(data));
  assert.equal(data.search_mode, 'budget'); assert.equal(data.listings.length, 1); assert.equal(searches, 2);
});

test('Worker guards non-array socketedItems, trade fetch results and malformed requirements', async t => {
  const idA = 'c'.repeat(64), idB = 'd'.repeat(64);
  const mf = new Miniflare({
    modules: true, cf: false, compatibilityDate: '2026-07-30',
    scriptPath: fileURLToPath(new URL('../public/_worker.js', import.meta.url)),
    outboundService: async request => {
      const target = new URL(request.url);
      if (target.origin === 'https://www.wegame.com.cn') {
        const method = target.pathname.replace('/api/v1/wegame.pallas.poe2.Profile/', '');
        if (method === 'GetEquipments') {
          return Response.json({ result: { error_code: 0 }, equipments: [{
            baseType: 'Linen Belt', socketedItems: 'not-an-array',
          }] });
        }
        return Response.json({ result: { error_code: 0 }, ...payloads[method] });
      }
      if (request.method === 'POST') {
        const body = await request.json();
        const emptyResult = body.query.filters.type_filters.filters.category.option === 'accessory.ring';
        return Response.json({ id: emptyResult ? 'bad-result' : 'bad-reqs', result: emptyResult ? [idA] : [idA, idB], total: 2 });
      }
      if (target.searchParams.get('query') === 'bad-result') {
        return Response.json({ result: 'not-an-array' });
      }
      return Response.json({ result: [
        { id: idA, listing: { price: { amount: 10, currency: 'exalted' } },
          item: { baseType: 'Amber Amulet', requirements: 'not-an-array', socketedItems: { bad: true } } },
        { id: idB, listing: { price: { amount: 12, currency: 'exalted' } },
          item: { baseType: 'Amber Amulet', requirements: [null, { name: 'Level', values: [['55', 0]] }] } },
      ] });
    },
  });
  t.after(() => mf.dispose());

  const wegame = await mf.dispatchFetch('https://pobr.test/api/import/wegame', {
    method: 'POST', headers: { 'content-type': 'application/json', origin: 'https://pobr.test' },
    body: JSON.stringify({ url }),
  });
  assert.equal(wegame.status, 200);
  const wegameBody = await wegame.json();
  assert.deepEqual(wegameBody.equipments, [{ baseType: 'Linen Belt' }]);

  const badResult = await mf.dispatchFetch('https://pobr.test/api/trade/search', {
    method: 'POST', headers: { 'content-type': 'application/json', origin: 'https://pobr.test' },
    body: JSON.stringify({ realm: 'intl', league: 'Standard', category: 'accessory.ring' }),
  });
  assert.equal(badResult.status, 200);
  assert.deepEqual((await badResult.json()).listings, []);

  const badReqs = await mf.dispatchFetch('https://pobr.test/api/trade/search', {
    method: 'POST', headers: { 'content-type': 'application/json', origin: 'https://pobr.test' },
    body: JSON.stringify({ realm: 'intl', league: 'Standard', category: 'accessory.amulet', maxLevel: 60 }),
  });
  assert.equal(badReqs.status, 200);
  const badReqsBody = await badReqs.json();
  assert.equal(badReqsBody.listings.length, 2);
  assert.equal('socketedItems' in badReqsBody.listings[0].item, false);
});

test('Worker avoids 502 on upstream errors and separates WeGame backend failures from missing shares', async t => {
  let wegameResponses;
  let tradeStatus = 500;
  const mf = new Miniflare({
    modules: true, cf: false, compatibilityDate: '2026-07-30',
    scriptPath: fileURLToPath(new URL('../public/_worker.js', import.meta.url)),
    outboundService: async request => {
      const target = new URL(request.url);
      if (target.origin === 'https://www.wegame.com.cn') {
        const method = target.pathname.replace('/api/v1/wegame.pallas.poe2.Profile/', '');
        return Response.json(wegameResponses[method]);
      }
      return new Response('upstream error', { status: tradeStatus });
    },
  });
  t.after(() => mf.dispose());

  const postWeGame = () => mf.dispatchFetch('https://pobr.test/api/import/wegame', {
    method: 'POST', headers: { 'content-type': 'application/json', origin: 'https://pobr.test' },
    body: JSON.stringify({ url }),
  });

  // Live failure mode: GetRoleInfo succeeds, equipment/talent/jewels/skills fail with 8000014.
  wegameResponses = {
    GetRoleInfo: { result: { error_code: 0 }, ...payloads.GetRoleInfo },
    GetEquipments: { result: { error_code: 8000014, error_message: 'WG_COMM_ERR_SEND' }, equipments: null },
    GetTalentTree: { result: { error_code: 8000014, error_message: 'WG_COMM_ERR_SEND' }, talent_tree: null },
    GetJewels: { result: { error_code: 8000014, error_message: 'RequestFail' }, jewel_data: '' },
    GetSkills: { result: { error_code: 8000014, error_message: 'WG_COMM_ERR_SEND' }, skills: null },
  };
  const rpcError = await postWeGame();
  assert.equal(rpcError.status, 424);
  assert.equal((await rpcError.json()).error_code, 'upstream');

  // After GetRoleInfo succeeds, a backend status[500] on GetJewels is also an upstream failure.
  wegameResponses = {
    GetRoleInfo: { result: { error_code: 0 }, ...payloads.GetRoleInfo },
    GetEquipments: { result: { error_code: 0 }, ...payloads.GetEquipments },
    GetTalentTree: { result: { error_code: 0 }, ...payloads.GetTalentTree },
    GetJewels: { result: { error_code: 8000114, error_message: 'backend server status failed, status[500]' } },
    GetSkills: { result: { error_code: 0 }, ...payloads.GetSkills },
  };
  const backend500 = await postWeGame();
  assert.equal(backend500.status, 424);
  assert.equal((await backend500.json()).error_code, 'upstream');

  // Invalid/expired share: GetRoleInfo rejects the share even if sibling endpoints also return 8000014.
  wegameResponses = {
    GetRoleInfo: { result: { error_code: 8000002, error_message: 'ResultFail' }, role: null },
    GetEquipments: { result: { error_code: 8000014, error_message: 'WG_COMM_ERR_SEND' }, equipments: null },
    GetTalentTree: { result: { error_code: 8000014, error_message: 'WG_COMM_ERR_SEND' }, talent_tree: null },
    GetJewels: { result: { error_code: 8000114, error_message: 'backend server status failed, status[500]' } },
    GetSkills: { result: { error_code: 8000014, error_message: 'WG_COMM_ERR_SEND' }, skills: null },
  };
  const missing = await postWeGame();
  assert.equal(missing.status, 404);
  assert.equal((await missing.json()).error_code, 'not_found');

  // GetRoleInfo itself failing with 8000014 (even without message) is upstream, whereas
  // GetRoleInfo 8000114 status[500] (e.g. bad cipher block on an invalid share key) is not_found.
  const allOk = Object.fromEntries(Object.entries(payloads).map(([k, v]) => [k, { result: { error_code: 0 }, ...v }]));
  wegameResponses = { ...allOk, GetRoleInfo: { result: { error_code: 8000014 } } };
  const roleRpc = await postWeGame();
  assert.equal(roleRpc.status, 424);
  assert.equal((await roleRpc.json()).error_code, 'upstream');

  wegameResponses = { ...allOk, GetRoleInfo: { result: { error_code: 8000114, error_message: 'backend server status failed, status[500]' } } };
  const roleCipher = await postWeGame();
  assert.equal(roleCipher.status, 404);
  assert.equal((await roleCipher.json()).error_code, 'not_found');

  // Message-only upstream marker (non-8000014 code) and non-5xx 8000114 after role load.
  wegameResponses = { ...allOk, GetSkills: { result: { error_code: 999, error_message: 'WG_COMM_ERR_TIMEOUT' } } };
  const msgOnly = await postWeGame();
  assert.equal(msgOnly.status, 424);
  assert.equal((await msgOnly.json()).error_code, 'upstream');

  wegameResponses = { ...allOk, GetJewels: { result: { error_code: 8000114, error_message: 'backend server status failed, status[404]' } } };
  const jewel404 = await postWeGame();
  assert.equal(jewel404.status, 404);
  assert.equal((await jewel404.json()).error_code, 'not_found');

  // Malformed/non-WeGame HTTP 200 JSON payloads fail as invalid_response (424), never TypeError or 404.
  for (const malformed of [null, {}, { result: {} }]) {
    wegameResponses = { ...allOk, GetRoleInfo: malformed };
    const bad = await postWeGame();
    assert.equal(bad.status, 424);
    const badBody = await bad.json();
    assert.equal(badBody.error_code, 'invalid_response');
    assert.doesNotMatch(badBody.error, /TypeError/);
  }

  // Trade upstream 5xx responses use 424 so custom-domain proxies preserve the JSON error body.
  const leagues = await mf.dispatchFetch('https://pobr.test/api/trade/leagues?realm=intl');
  assert.equal(leagues.status, 424);
  assert.match((await leagues.json()).error, /unavailable/i);

  tradeStatus = 503;
  const search = await mf.dispatchFetch('https://pobr.test/api/trade/search', {
    method: 'POST', headers: { 'content-type': 'application/json', origin: 'https://pobr.test' },
    body: JSON.stringify({ realm: 'intl', league: 'Standard', category: 'accessory.ring' }),
  });
  assert.equal(search.status, 424);
  assert.match((await search.json()).error, /HTTP 503/);
});

test('Worker accepts flexible WeGame URLs, preserves 1.0 item fields, retries 8000014 once, and classifies invalid JSON', async t => {
  let equipAttempts = 0;
  let returnRawText = false;
  const mf = new Miniflare({
    modules: true, cf: false, compatibilityDate: '2026-07-30',
    scriptPath: fileURLToPath(new URL('../public/_worker.js', import.meta.url)),
    outboundService: async request => {
      const target = new URL(request.url);
      const method = target.pathname.replace('/api/v1/wegame.pallas.poe2.Profile/', '');
      if (returnRawText && method === 'GetRoleInfo') {
        return new Response('<html>bad gateway</html>', { status: 200, headers: { 'content-type': 'text/html' } });
      }
      if (method === 'GetEquipments') {
        equipAttempts++;
        if (equipAttempts === 1) {
          return Response.json({ result: { error_code: 8000014, error_message: 'WG_COMM_ERR_SEND' }, equipments: null });
        }
        return Response.json({
          result: { error_code: 0 },
          equipments: [{
            baseType: 'Linen Belt', id: 'private',
            doubleCorrupted: true, duplicated: true, sanctified: true,
            isRelic: true, unmodifiable: true,
            weaponRequirements: ['One Hand Sword'],
            tamedBeastProperties: [{ name: 'Monster Mods', values: [['Haste Aura', 0]] }],
          }],
        });
      }
      return Response.json({ result: { error_code: 0 }, ...payloads[method] });
    },
  });
  t.after(() => mf.dispose());

  // Missing trailing slash before '#' + hash query params + transient 8000014 flake on first attempt.
  const flexUrl = 'https://www.wegame.com.cn/helper/poe2#/share/SyntheticShareKey_123456?from=rank';
  const ok = await mf.dispatchFetch('https://pobr.test/api/import/wegame', {
    method: 'POST', headers: { 'content-type': 'application/json', origin: 'https://pobr.test' },
    body: JSON.stringify({ url: flexUrl }),
  });
  assert.equal(ok.status, 200);
  assert.equal(equipAttempts, 2, 'should retry transient 8000014 exactly once');
  const body = await ok.json();
  assert.equal(body.equipments[0].doubleCorrupted, true);
  assert.equal(body.equipments[0].duplicated, true);
  assert.equal(body.equipments[0].sanctified, true);
  assert.equal(body.equipments[0].isRelic, true);
  assert.equal(body.equipments[0].unmodifiable, true);
  assert.deepEqual(body.equipments[0].weaponRequirements, ['One Hand Sword']);
  assert.equal(body.equipments[0].tamedBeastProperties.length, 1);
  assert.equal(JSON.stringify(body).includes('private'), false);

  returnRawText = true;
  const badJson = await mf.dispatchFetch('https://pobr.test/api/import/wegame', {
    method: 'POST', headers: { 'content-type': 'application/json', origin: 'https://pobr.test' },
    body: JSON.stringify({ url: flexUrl }),
  });
  assert.equal(badJson.status, 424);
  assert.equal((await badJson.json()).error_code, 'invalid_response');
});

test('Worker hardens /api/trade/search origin, league names, request JSON bounds, and non-object listing items', async t => {
  const idValid = 'e'.repeat(64);
  const idStringItem = 'f'.repeat(64);
  const idArrayItem = '0'.repeat(64);
  let upstreamCalls = 0;
  const mf = new Miniflare({
    modules: true, cf: false, compatibilityDate: '2026-07-30',
    scriptPath: fileURLToPath(new URL('../public/_worker.js', import.meta.url)),
    outboundService: async request => {
      upstreamCalls++;
      if (request.method === 'POST') {
        return Response.json({ id: 'hardened', result: [idStringItem, idArrayItem, idValid], total: 3 });
      }
      return Response.json({
        result: [
          { id: idStringItem, listing: { price: { amount: 5, currency: 'exalted' } }, item: 'not-an-object' },
          { id: idArrayItem, listing: { price: { amount: 6, currency: 'exalted' } }, item: ['array-item'] },
          { id: idValid, listing: { price: { amount: 7, currency: 'exalted' } }, item: { baseType: 'Amber Amulet' } },
        ],
      });
    },
  });
  t.after(() => mf.dispose());

  const validBody = JSON.stringify({ realm: 'intl', league: 'Standard', category: 'accessory.amulet' });

  // Missing Origin and cross-origin requests are rejected with 403 before touching upstream.
  const noOrigin = await mf.dispatchFetch('https://pobr.test/api/trade/search', {
    method: 'POST', headers: { 'content-type': 'application/json' }, body: validBody,
  });
  assert.equal(noOrigin.status, 403);
  const wrongOrigin = await mf.dispatchFetch('https://pobr.test/api/trade/search', {
    method: 'POST', headers: { 'content-type': 'application/json', origin: 'https://evil.test' }, body: validBody,
  });
  assert.equal(wrongOrigin.status, 403);

  // Dot-segment league names are rejected with 400.
  for (const league of ['.', '..', ' . ', ' .. ']) {
    const res = await mf.dispatchFetch('https://pobr.test/api/trade/search', {
      method: 'POST', headers: { 'content-type': 'application/json', origin: 'https://pobr.test' },
      body: JSON.stringify({ realm: 'intl', league, category: 'accessory.amulet' }),
    });
    assert.equal(res.status, 400, `league=${JSON.stringify(league)}`);
  }

  // Empty or malformed JSON bodies return 400 (never 424).
  const emptyBody = await mf.dispatchFetch('https://pobr.test/api/trade/search', {
    method: 'POST', headers: { 'content-type': 'application/json', origin: 'https://pobr.test' },
  });
  assert.equal(emptyBody.status, 400);
  const malformedJson = await mf.dispatchFetch('https://pobr.test/api/trade/search', {
    method: 'POST', headers: { 'content-type': 'application/json', origin: 'https://pobr.test' },
    body: '{not json',
  });
  assert.equal(malformedJson.status, 400);

  // Oversized request JSON returns 413 (never 424).
  const huge = await mf.dispatchFetch('https://pobr.test/api/trade/search', {
    method: 'POST', headers: { 'content-type': 'application/json', origin: 'https://pobr.test' },
    body: JSON.stringify({ realm: 'intl', league: 'Standard', category: 'accessory.amulet', pad: 'x'.repeat(33_000) }),
  });
  assert.equal(huge.status, 413);
  assert.equal(upstreamCalls, 0);

  // Non-object entry.item values in upstream fetch results are skipped cleanly instead of failing the request.
  const ok = await mf.dispatchFetch('https://pobr.test/api/trade/search', {
    method: 'POST', headers: { 'content-type': 'application/json', origin: 'https://pobr.test' },
    body: validBody,
  });
  assert.equal(ok.status, 200);
  const data = await ok.json();
  assert.equal(data.listings.length, 1);
  assert.equal(data.listings[0].id, idValid);
  assert.deepEqual(data.listings[0].item, { baseType: 'Amber Amulet' });
});

test('fetchTradeLeagues cancels the upstream response body on non-OK HTTP status', async () => {
  let cancelled = false;
  await assert.rejects(
    () => fetchTradeLeagues('intl', async () => ({
      ok: false,
      status: 503,
      body: {
        cancel: async () => { cancelled = true; },
      },
    })),
    /HTTP 503/,
  );
  assert.equal(cancelled, true);
});

