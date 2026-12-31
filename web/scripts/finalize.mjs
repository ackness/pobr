// Package the exact Web bundle exercised here. Vite copies the uncompressed CLI input first.
import assert from "node:assert/strict";
import { copyFileSync, readFileSync as read, writeFileSync, readdirSync, statSync, unlinkSync } from "node:fs";
import { gzipSync, gunzipSync } from "node:zlib";
import { fileURLToPath } from "node:url";
import * as wasm from "../dist/wasm/pobr_wasm.js";

process.chdir(fileURLToPath(new URL("../dist/", import.meta.url)));
const json = (path) => JSON.parse(read(path, "utf8"));
const lock = json("../../pipeline/data.lock.json");
assert.doesNotMatch(read("updates/index.html", "utf8"), /\/(?:workbench|messages)-[^/"]+\.js/,
  "Updates must load independently of the workbench and its message catalog");
copyFileSync("../../install.sh", "install-cli.sh");
const raw = read("data/game-pack.json");
const compressed = gzipSync(raw, { level: 9 });
const pack = gunzipSync(compressed);
assert.ok(raw.equals(pack), "game pack round trip failed");
wasm.initSync({ module: read("wasm/pobr_wasm_bg.wasm") });
const coreVersion = wasm.coreVersion();
assert.match(coreVersion, /^\d+\.\d+\.\d+(?:-[\w.-]+)?$/);
const meta = JSON.parse(wasm.loadPack(pack));
assert.equal(meta.facts_sha256, lock.facts_sha256);
assert.equal(meta.game_patch, lock.tag.split("/")[1].split("-")[0]);
assert.equal(meta.realm, "international");
assert.equal(json("data/ui-catalog.json").meta.facts_sha256, meta.facts_sha256);
const atlas = json("data/art/manifest.json");
assert.equal(atlas.game_patch, meta.game_patch);
for (const sheet of Object.values(atlas.sheets)) assert.equal(statSync("data/art/" + sheet.file).size, sheet.bytes);
for (const lang of ["en", "zh-CN", "zh-TW"]) {
  const locale = JSON.parse(wasm.loadLocalePack(read("data/locale-" + lang + ".json")));
  assert.equal(locale.lang, lang);
  assert.equal(locale.facts_sha256, meta.facts_sha256);
}
const id = wasm.openSession('{"level":1,"base_mana":300}');
const { complete, metrics } = JSON.parse(wasm.evalSession(id, '["max_mana"]'));
assert.ok(complete && metrics.max_mana === 300 && wasm.closeSession(id), "WASM session failed");

const revision = process.env.GITHUB_SHA || "local";
assert.match(revision, /^(local|[0-9a-f]{40})$/);
writeFileSync("version.json", JSON.stringify({ ...meta, revision, core_version: coreVersion }) + "\n");
writeFileSync("data/game-pack.gz", compressed);
unlinkSync("data/game-pack.json");
for (const file of readdirSync(".", { recursive: true })) {
  assert.ok(statSync(file).size <= 25 * 1024 ** 2, "Pages file limit exceeded by " + file);
}
console.log("WASM and locales OK. Game pack bytes", raw.length, "gzip", compressed.length);
