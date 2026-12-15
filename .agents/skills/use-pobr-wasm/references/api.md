# PoBR WASM integration

## Initialization and types

`pobr_wasm.js` exports the generated ES module bindings. `pobr_wasm.d.ts` describes
those functions. `api-types.ts` describes their JSON payloads, including
`CalculateBuildRequest`, `CalculateBuildResponse` and `BuildJson`; use `import type`
to consume these shapes without a runtime dependency.

`manifest.json` has `packageVersion`, `schemaVersion`, `dataVersion`, `commit`,
`dataFileCount` and hashed runtime files. `pobr-data.json.gz` expands to
`{ version, files: { "base/...json": "JSON text", "overlay/...json": "JSON text", ... } }`.
Stage each **relative key and string value** unchanged, including `overlay-common/`
and localization files, then call `initStagedData()`. Do not prepend the data version
or parse the values into JS objects before passing them to `stageDataFile`.

`schemaVersion()` is the JSON compatibility handshake. Compare it to the schema
your integration expects, and to the manifest. Package versions and data versions
are separate. Breaking JSON changes bump the schema; formula/data updates need
not. Pin the complete release for reproducible behavior.

## Node.js

Read [../scripts/demo.mjs](../scripts/demo.mjs) for the complete executable example.
The essential binary load is:

```js
import { readFileSync } from 'node:fs';
import { initSync } from './pobr_wasm.js';
initSync({ module: readFileSync(new URL('./pobr_wasm_bg.wasm', import.meta.url)) });
```

Decode data with `node:zlib`'s `gunzipSync`, stage it, and calculate as in the demo.
This is ESM, not a CommonJS `require()` build. Node's `fetch()` does not load local
`file:` URLs; use bytes and `initSync` as shown.

## Browser / Web Worker

Place this code in an ES module beside the extracted runtime files and serve
over HTTP(S). Serve `.wasm` as `application/wasm`. Serve `pobr-data.json.gz` as
`application/gzip` **without `Content-Encoding: gzip`**: this example explicitly
decompresses the file. Ordinary HTTP compression may be enabled for JS/WASM.
Cross-origin hosting needs CORS. Use a Worker to keep synchronous calculations
off the UI thread.

```js
import init, * as engine from './pobr_wasm.js';

async function get(name) {
  const response = await fetch(new URL(name, import.meta.url));
  if (!response.ok) throw new Error(`${name}: HTTP ${response.status}`);
  return response;
}

await init();
const manifest = await (await get('manifest.json')).json();
if (engine.schemaVersion() !== manifest.schemaVersion) throw new Error('Schema mismatch');
// Also compare schemaVersion() with the version supported by your application.
const response = await get('pobr-data.json.gz');
const data = await new Response(
  response.body.pipeThrough(new DecompressionStream('gzip')),
).json();
if (data.version !== manifest.dataVersion) throw new Error('Data version mismatch');
for (const [path, content] of Object.entries(data.files)) engine.stageDataFile(path, content);
engine.initStagedData();

const result = JSON.parse(engine.calculateBuildJson(JSON.stringify({
  character: { class_name: 'Warrior', level: 90 },
})));
console.log(result.stats, result.unsupported_modifiers, result.item_errors);
```

Initialize once per instance. Do not stage concurrently with another initialization;
the data initialization consumes the staging map. Browser decompression temporarily
allocates the decompressed JSON in addition to engine memory. Compressed file size
does not estimate peak memory.

## JSON API examples and boundaries

| Export | Input | Result |
| --- | --- | --- |
| `decodeBuildJson(code)` | PoB2 build code string | JSON string describing imported build/loadouts |
| `decodeBuildFileJson(content)` | File text, including a WeGame share bundle already fetched by the host | Decoded build as a JSON string |
| `calculateBuildJson(json)` | `CalculateBuildRequest` serialized as JSON | `CalculateBuildResponse` JSON string |
| `skillMetricsJson(json)` | Calculation request JSON; no main selection required | `SkillMetricsResponse` JSON string with independent `skills` and `item_errors` |
| `attributionJson(json)` | `AttributionRequest` JSON | Source contribution JSON string |
| `gemCatalogJson()` | No argument; data initialized | Gem catalog JSON string |
| `displayCatalogJson()` | No argument; no game data needed | JSON array of `{id, category, value_type, higher_is_better}` for every display stat: use `value_type: "Percent"` to add `%` (values are already 0–100) and `higher_is_better` (`false` lower is better, `null` neutral) to colour comparisons |
| `encodeBuildJson(json)` | Calculation request with `character.class_name` required | PoB2 code string, not JSON |
| `translateLines(lang, json)` | Locale code and a JSON array of English mod lines | JSON array of display lines in that locale |
| `translateLinesDetailed(lang, json)` | Same input as `translateLines` | JSON array of `{ text, origin }`: `text` equals `translateLines`; `origin` is `null` for official text (and lines kept in English) or `agent` / `human` when the template is the translation repository's own supplement |
| `parseLocalizedLines(lang, json)` | Locale code and a JSON array of lines in that locale | JSON array of English canonical lines |
| `availableLocales()` | No argument; data initialized | JSON `[{ code, fallback, chain, templates }]`: the data pack's locales, the fallbacks each `_meta.json` declares, the resolved chain, and whether its own pack has mod-line templates |
| `dataInfo()` | No argument; data initialized | JSON `{ data_version, tree_version, locales }`: loaded game data version, PoBR passive-tree version label, and declared locales |
| `gameName(lang, kind, id)` | Locale code, a name table (`base_item`, `skill`, `affix`, `passive_node`, `word`, `rare_word`) and its key (stable id for `base_item`/`skill`, English text otherwise) | The first name the locale's declared chain has, as that chain locale writes it (no script conversion), or `undefined` (also for `en-US` and undeclared locales: show the English name); an unknown `kind` throws |

For imported gems, keep `skill_id` as the calculation key and use the initialized
catalog for display. A WeGame gem that cannot be identified keeps its original
`name_spec` and an empty ID. The decoder disables groups with an unresolved host.
For example, after loading a WeGame JSON bundle into `content`, list its names
in Simplified Chinese with a Traditional Chinese or English fallback.

```js
const build = JSON.parse(engine.decodeBuildFileJson(content));
const gems = new Map(JSON.parse(engine.gemCatalogJson()).map(g => [g.skill_id, g]));
const labels = build.socket_groups.map(group => group.gems.map(slot => {
  const gem = gems.get(slot.skill_id);
  return gem?.name_zh_cn || gem?.name_zh_tw || gem?.name || slot.name_spec || slot.skill_id;
}));
```

Secondary skills may have their own `name_zh_cn` and `name_zh_tw` on the matching
`effect_forms` entry. Use its effect ID to find the name when several gems grant
the same effect.

Translation uses the data pack's `i18n/<lang>/` templates and names (and the
fallbacks its `_meta.json` declares). A line nothing recognizes, or every line
for a locale without templates, comes back unchanged; calculation requests always
take English canonical lines, and item text in a pack locale is parsed on input.

For an imported code, use `{ pob_code: code }` as the calculation request.
For a new build, use `{ character: { class_name: 'Warrior', level: 90 } }`.
`decodeBuildJson()` output is an editable/import model, not a calculation request;
do not pass it wholesale to `calculateBuildJson()`.
For export, send the materialized editable request with `character.class_name`.
Optional `base_code` preserves other imported loadouts while replacing the active
sets; omitting it generates a single-set build. Optional `notes` supplies exported
notes. These export-only fields extend the bundled calculation request type.

Optional fields such as `items`, `socket_groups`, `allocated_nodes` and `flasks`
replace those sections of the request; they are not patches. `extra_modifiers`
adds synthetic modifier text for a probe, for example `['+100 to maximum Life']`.
Quest Stat rewards default on, including 5% increased Life from Molten Shrine.
The demo disables `config_inputs['questInterlude 2Khari CrossingMolten Shrine']`
to make its flat-Life delta assertion independent of that reward.
Use the chosen release's types for slots, gem IDs, skill selection and configuration.
The low-level calculation consumes one active weapon context; UI-level weapon
switching/loadout orchestration is not automatically reproduced by this package.

Schema 8 replaces the aggregate Full DPS endpoint with independent skill metrics.
Identify a row by its original 0-based `group_index` and complete 1-based
`active_skill_index`. To inspect it, set `main_socket_group` and that group's
`main_active_skill` together. Catalog `active_effect_ids` supplies the ordinal
order, including support-granted effects; display aliases are not an ordinal list.
Calculated rows include DPS, average hit, action rate, mana/life cost and cooldown.
Zero is a valid utility result; unavailable rows have null metrics and an error.
Preserve row diagnostics and do not add mutually exclusive skill DPS into a total.

Look up stats by stable `stats[].id` (for example `Life` or `TotalDPS`), not array
position or translated display labels. `value` can be `null` for unavailable
outputs. Preserve `unsupported_modifiers`, `item_errors`, and tree diagnostics.
`item_errors` lists every item that could not be read: one supplied in the
request, and for a `{ pob_code }` request an item the code uses that the
request does not replace. A non-empty list means the result is for a character
without that item.

Invalid calls throw JS `Error`s. Build endpoints commonly put a JSON
`{ code, message, slot? }` error envelope in the message (`not_initialized`,
`bad_request`, `decode_error`, `internal`); initialization and other exports can
throw plain text. Parse conditionally and retain the original error on failure.
Do not catch errors and substitute zero DPS or suppress unsupported effects.
