# WeGame Share Import

Paste `https://www.wegame.com.cn/helper/poe2/#/share/<code>` into the **Build Library** import box in the top bar. After import, you can use the equipment editor, skill groups, passive tree, item library, and planners, or export PoBR saves and PoB2 build codes. See [Import Formats](import-formats.md) for a cross-format feature matrix.

## Request Path and Deployment

The page posts `{ "url": "..." }` to same-origin `POST /api/import/wegame`. The Worker reads only the five public profile endpoints used by the share page (`GetRoleInfo`, `GetEquipments`, `GetTalentTree`, `GetJewels`, `GetSkills`) without login, cookies, credentials, or response caching, and strips account IDs, character names, and share tokens from the returned bundle.

Expired shares, any failed upstream endpoint, or malformed payloads fail cleanly without replacing the current build. The returned `{ "format": "wegame", "version": 1, ... }` JSON can also be saved locally and re-imported via the JSON/file entry.

`web/public/_worker.js` is a Cloudflare Pages advanced-mode Worker copied into `dist/` by Vite and reused locally by `mise run web dev`, `mise run web preview`, and `mise run web:preview` (including public `--tunnel` mode by default; pass `--no-wegame` to disable). Other static hosts must provide an equivalent endpoint; calculation still runs locally in browser WASM.

## Preserved Inputs

The Rust importer shares `decode_build_file_json` with `.build` and reads:

- Character level, class, and ascendancy.
- Item bases, affixes, rolled defences (Armour, Evasion, Energy Shield, Spirit `type: 25`, Runic Ward `type: 54`), quality, rune sockets, and item states (double-corrupted, mirrored, sanctified). Recognized catalyst types preserve quality and imported rolls; multiline affixes translate as whole blocks before line splitting so `From Nothing`, timeless jewels, and multiline uniques stay intact; crafted, fractured, desecrated, and mutated provenance (including jewel `mod_descriptions[].type`) stays attached.
- Equipment slots including third ring (`Ring3`), Runic Meridians tattoo runes (`Chakra` -> `tattoo_runes`), up to 6 charms (`Charm 1`–`6`, ordered by slot and unchecked by default to match standard panels), and auto-activating the alternate weapon set when only it has weapons equipped.
- Socket groups with gem level, quality, and corruption: support-granted bonus levels (e.g. `由辅助宝石增加 N 等级`) are subtracted from panel level to avoid double-counting while corruption `+1` stays intact; item-granted skills and default attacks link to their source slot and weapon set; captured beast (`伙伴：`), spectre (`灵体：`), and soul crystal (`灵魂水晶：`) prefixes map to their summoning skills.
- Passive attribute choices, ascendancy branch choices (`variant_overrides`), Pathfinder "Traveller's Wisdom" alternate attributes, up to three weapon sets (`Weapon`/`Weapon2`/`Weapon3`) and exclusive passives (`set1`–`set3`), tree jewels (including `talent_tree.jewel_data` radius and Affinity mods), and active socketed gear jewels.
- PoE2 1.0 fixed campaign quest passive nodes (9 fixed rewards) and endgame logbook blessings (Vorana, Uhtred, Medved) strip out of normal passives into config/quest rewards, superseding default campaign settings (legacy explicit `quest_stats` remains supported).

Gems and item bases resolve first via zh-CN locale entries keyed by ID whose English name matches current game data, falling back to legacy dictionaries. Matching respects each gem's support flag so active skills socketed inside Summon Squire stay intact, and prefers ordinary gems over item-granted variants on name collisions. Single items missing a base type or failing item parse skip individually; all non-fatal issues write to both structured `import_warnings` and `[import]` notes. `PassiveJewel_<n>` maps by `PassiveJewelSlots` row index, never guessed by visual order.

## What to Review After Import

WeGame omits PoB combat configuration, main skill selection, and skill weapon-set bindings: verify main skill, campaign resistance penalties, combat toggles, and per-group weapon sets on the **Skills** page (weapon sets 2 and 3 plus their passives are preserved and switchable).

Active gear/limb jewels import into `equipment_jewels` and participate in calculations; `Bonded:` rune/idol lines stay intact and activate automatically via engine passive/Fox Idol rules. The following fields are absent from WeGame API responses and must be filled in manually after import:
- **7 choice campaign quests** (Tribal Relics, Venom Draught, Karui Teachings, Act 4's three tattoos, Goddess of Justice—WeGame returns `null` in `skill_overrides`): select on **Config**.
- **Squire companion gear** (6 slots): configure under **Squire Equipment** on **Items**.
- **Megalomaniac jewel mods** (WeGame returns empty `mod_descriptions`) and **timeless jewel conquered notables**: complete on **Tree**.
- **Jewels socketed in inactive weapon-set gear** and **main/off-hand ownership when both weapon sets are equipped**.

New 1.0 gems/bases absent from dictionaries report parse failures; unsupported lines keep normal calculation diagnostics.

## Legacy CN `.build` and PoBR Saves

Legacy CN gear `.build` JSON (top-level `items`) is retired and rejected by `decode_build_file`; unrelated or malformed JSON fails before mutating workspace state. Explicit `format` selects WeGame; objects without `items` and with `name` select Planner v1 `.build`. Use **Import from file** for PoBR single-stage saves, all-stages files, and workspace backups.

## Quiver Upgrade Example

Select a bow skill, save candidate quivers into the item library as off-hand (`weapon2`), and optimize for DPS—the optimizer equips each candidate and runs a full recalculation (main-hand and off-hand libraries stay separate so bows never enter quiver slots). Weighted trade links on **Upgrades** shortlist candidates only and never scrape listings or guarantee a market-wide optimum.

## Reference and Test Scope

Protocol references: public [WeGame PoE2 Helper](https://www.wegame.com.cn/helper/poe2/) and [PoB2 ImportTab.lua](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/ce566eac45ea8a86477f513c7ee65a1ebe60014e/src/Classes/ImportTab.lua) (verified 2026-09-11). Implementation: `crates/pobr-build/src/wegame.rs`, `web/public/_worker.js`. Synthetic tests: `apps/pobr-wasm/tests/wegame.rs`, `web/e2e/wegame-import.spec.ts`. Locally, set `POBR_WEGAME_FILE` to a private sample to run `wegame_live_bundle_calculates` (and `wegame_live_quiver_upgrades` with a quiver Ice Shot build); both skip by default and private captures are never committed.
