#!/usr/bin/env node
/**
 * Prepares local static browser assets for `@pobr/web` (all outputs are gitignored):
 *   - `web/public/wasm/`         (`pobr-wasm` web target via `scripts/build-wasm.sh`)
 *   - `web/public/data/`         (`game-pack.json`, `ui-catalog.json`, `locale-{en,zh-CN,zh-TW}.json`)
 *   - `web/public/data/art/`     (verified `repoe-art-*.zip` unpacked per `web/art.lock.json`)
 */
import { createHash } from "node:crypto";
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";

const SCRIPT_DIR = dirname(fileURLToPath(import.meta.url));
const WEB_DIR = resolve(SCRIPT_DIR, "..");
const REPO_DIR = resolve(WEB_DIR, "..");
const ART_LOCK = join(WEB_DIR, "art.lock.json");
const DATA_DIR = join(WEB_DIR, "public", "data");
const ART_DIR = join(DATA_DIR, "art");
const WASM_DIR = join(WEB_DIR, "public", "wasm");

function sha256File(path) {
  return createHash("sha256").update(readFileSync(path)).digest("hex");
}

function unpackVerifiedArt(artZipPath) {
  const lock = JSON.parse(readFileSync(ART_LOCK, "utf8"));
  const { sha256: wantSha, bytes: wantBytes } = lock.release;
  const raw = readFileSync(artZipPath);
  if (raw.byteLength !== wantBytes) {
    throw new Error(`art archive size mismatch: expected ${wantBytes}, got ${raw.byteLength}`);
  }
  const actualSha = createHash("sha256").update(raw).digest("hex");
  if (actualSha !== wantSha) {
    throw new Error(`art archive sha256 mismatch: expected ${wantSha}, got ${actualSha}`);
  }
  mkdirSync(join(ART_DIR, "sheets"), { recursive: true });
  // Safe extraction via isolated python3 -I validating every member path and sheet sha256.
  const py = `
import hashlib, json, os, sys, zipfile
zip_path, out_dir = sys.argv[1], sys.argv[2]
with zipfile.ZipFile(zip_path) as z:
    manifest = json.loads(z.read("art-manifest.json"))
    sheets = manifest.get("sheets", {})
    for key, meta in sheets.items():
        rel = meta["file"]
        if not rel.startswith("sheets/") or ".." in rel or rel.endswith("/"):
            raise SystemExit(f"unsafe sheet path: {rel}")
        data = z.read(rel)
        if len(data) != meta["bytes"]:
            raise SystemExit(f"sheet size mismatch for {rel}")
        if hashlib.sha256(data).hexdigest() != meta["sha256"]:
            raise SystemExit(f"sheet sha256 mismatch for {rel}")
        dst = os.path.join(out_dir, rel)
        os.makedirs(os.path.dirname(dst), exist_ok=True)
        with open(dst, "wb") as fh:
            fh.write(data)
        meta["url"] = "/data/art/" + rel
    with open(os.path.join(out_dir, "manifest.json"), "w", encoding="utf-8") as fh:
        json.dump(manifest, fh, separators=(",", ":"))
    print(f"art unpacked: patch={manifest.get('game_patch')} sheets={len(sheets)}")
`;
  execFileSync("python3", ["-I", "-c", py, artZipPath, ART_DIR], { stdio: "inherit" });
}

function enrichZhCnLocale(localeZipPath, expectedSha) {
  const raw = readFileSync(localeZipPath);
  const actualSha = createHash("sha256").update(raw).digest("hex");
  if (expectedSha && actualSha !== expectedSha) {
    throw new Error(`locale zip sha256 mismatch: expected ${expectedSha}, got ${actualSha}`);
  }
  const py = `
import json, sys, zipfile
zip_path, data_dir = sys.argv[1], sys.argv[2]
zh_path = f"{data_dir}/locale-zh-CN.json"
cat_path = f"{data_dir}/ui-catalog.json"
lp = json.load(open(zh_path, encoding="utf-8"))
cat = json.load(open(cat_path, encoding="utf-8"))
patch = lp["meta"]["game_patch"]
prefix = f"data/{patch}/i18n/zh-CN/"
with zipfile.ZipFile(zip_path) as z:
    base_items = json.loads(z.read(prefix + "base_items.json"))
    skills = json.loads(z.read(prefix + "skills.json"))
    passive_names = json.loads(z.read(prefix + "passive_names.json"))
    classes_doc = json.loads(z.read(prefix + "classes.json"))

lp["base_items"] = dict(sorted(base_items.items()))
lp["active_skills"] = dict(sorted(skills.items()))
passives_map = {}
for p in cat.get("passives", []):
    cn = passive_names.get(p.get("name", ""))
    if cn and p.get("key"):
        passives_map[p["key"]] = cn
lp["passives"] = dict(sorted(passives_map.items()))
asc_map = {}
cn_asc = classes_doc.get("ascendancies", {})
cn_cls = classes_doc.get("classes", {})
for cl in cat.get("classes", []):
    if cl["name"] in cn_cls:
        asc_map[cl["name"]] = cn_cls[cl["name"]]
    for a in cl.get("ascendancies", []):
        if a["name"] in cn_asc:
            asc_map[a["id"]] = cn_asc[a["name"]]
            asc_map[a["name"]] = cn_asc[a["name"]]
lp["ascendancies"] = dict(sorted(asc_map.items()))
with open(zh_path, "w", encoding="utf-8") as fh:
    json.dump(lp, fh, ensure_ascii=False, separators=(",", ":"))
print(f"zh-CN locale enriched: base_items={len(lp['base_items'])} active_skills={len(lp['active_skills'])} passives={len(lp['passives'])} ascendancies={len(lp['ascendancies'])}")
`;
  execFileSync("python3", ["-I", "-c", py, localeZipPath, DATA_DIR], { stdio: "inherit" });
}

const { values } = parseArgs({
  options: {
    facts: { type: "string" },
    "facts-sha256": { type: "string" },
    art: { type: "string" },
    "locale-zip": { type: "string" },
    "locale-sha256": { type: "string" },
    "skip-wasm": { type: "boolean", default: false },
  },
});

if (values.art) {
  unpackVerifiedArt(resolve(values.art));
} else if (!existsSync(join(ART_DIR, "manifest.json"))) {
  console.warn("note: --art <repoe-art.zip> not passed; skipping art atlas unpack");
}

if (values.facts) {
  const factsPath = resolve(values.facts);
  const sha = values["facts-sha256"] || sha256File(factsPath);
  const packBin = join(REPO_DIR, "target", "release", "pobr-pack");
  if (!existsSync(packBin)) {
    throw new Error(`missing ${packBin}; build with: cargo build --offline --release -p pobr-pack`);
  }
  mkdirSync(DATA_DIR, { recursive: true });
  execFileSync(
    packBin,
    [
      "--facts",
      factsPath,
      "--sha256",
      sha,
      "--out",
      join(DATA_DIR, "game-pack.json"),
      "--ui-catalog",
      join(DATA_DIR, "ui-catalog.json"),
      "--locale",
      `en:${join(DATA_DIR, "locale-en.json")}`,
      "--locale",
      `zh-CN:${join(DATA_DIR, "locale-zh-CN.json")}`,
      "--locale",
      `zh-TW:${join(DATA_DIR, "locale-zh-TW.json")}`,
    ],
    { stdio: "inherit" },
  );
}

if (values["locale-zip"]) {
  enrichZhCnLocale(resolve(values["locale-zip"]), values["locale-sha256"]);
}

if (!values["skip-wasm"]) {
  mkdirSync(WASM_DIR, { recursive: true });
  execFileSync(join(REPO_DIR, "scripts", "build-wasm.sh"), ["web", WASM_DIR], {
    cwd: REPO_DIR,
    stdio: "inherit",
  });
  // Write a tiny version stamp for quick diagnostics.
  writeFileSync(
    join(WASM_DIR, "ready.json"),
    JSON.stringify({ built_at: new Date().toISOString() }) + "\n",
  );
}
