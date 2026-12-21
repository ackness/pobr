# Build Import Formats

PoBR normalizes character builds from several sources into one unified `Build`. Each format carries a different subset of character state: a successful import means the input parsed cleanly—not that equipment, skills, and combat configuration are complete or that every mechanic is calculated. This page documents what each format carries, what it omits, and how the importer surfaces issues.

Skipped PoB XML items and unmodelled slots enter `ImportReport`, and unapplied modifiers stay in `unsupported_modifier_texts` (`unsupported_modifiers` in Web responses). Non-fatal WeGame warnings (e.g. skipped items lacking a base type or failing item parse, unrecognized gems or jewel sockets, unapplied Bonded lines) emit as a structured list in `DecodedBuild.import_warnings` (omitted when empty; handshake version unchanged) while also appending `[import]` notes in the Build Library for compatibility. The import toast reports skipped counts from structured warnings and links to Notes, while Overview's unsupported-modifier list tracks retained but uncalculated lines separately.

<a id="where-each-format-is-decided"></a>
## Format Detection

| Input | Detection Rule | Entry Point |
| --- | --- | --- |
| PoB2 build code | Decodes as zlib-compressed XML in URL-safe Base64 | `pobr-build` `decode_pob_code`, `xml_build` |
| Share link | Allowlisted hosts and path patterns in `web/public/build-import.mjs` | Pages Worker fetches raw code, then feeds normal PoB2 decoder |
| WeGame share link | `www.wegame.com.cn/helper/poe2/#/share/<key>` | Worker merges five public endpoints; `crates/pobr-build/src/wegame.rs` decodes |
| WeGame share JSON | Object with `format` field, validated for format/version/role | Same as above |
| In-game Build Planner v1 `.build` | No `items`, has `name`, validated for Planner schema | `crates/pobr-build/src/planner_file.rs` |
| PoBR single-stage save, all-stages file, workspace backup | Validated by save loader for version and `state`/`workspace` structure | File import only (never guessed by `.build` decoder) |

### Choosing an Entry in Build Library

- **Paste**: PoB2 build codes, supported share links below, or raw `.build` / WeGame JSON.
- **Import from file**: In-game planner `.build`, PoBR single-stage save, all-stages build file, workspace backup, or a text file containing a PoB2 code.

Supported share hosts: `pobb.in`, `poe.ninja/poe2/pob`, `pastebin.com`, `rentry.co`, `poe2db.tw/pob`, `maxroll.gg/poe2/pob`, and WeGame. poe.ninja **character pages** do not expose a directly readable code—use a `/pob/` share link or copy the build code instead. For download/backup contents see [Web Build Workspace](web-contracts.md#web-build-workspace).

Unrelated JSON or legacy `.build` files with missing/malformed arrays fail cleanly before mutating the current build, stage, or item library (empty arrays are valid). Always use **Import from file** for PoBR saves and backups.

<a id="what-each-one-carries"></a>
## What Each Format Carries

| Field | PoB2 Code (and Share Links) | WeGame Share | Planner v1 `.build` |
| --- | --- | --- | --- |
| Level, class, ascendancy | Yes | Yes (`class_name` is ascendancy name when ascended) | Fixed default level 1; ascendancy supported |
| Passive tree | Node IDs, tree version, weapon-set exclusives, attribute choices, `VariantOverride` | Node hashes, `specialisations` (`set1`–`set3`), `skill_overrides` attribute picks | Game node IDs, weapon sets; parses attribute hints |
| Equipment | Full text including variants, roll ranges, runes, tattoo runes (`<RuneSlot>`), and `<BeastCompanion>` | Slot JSON (incl. `Weapon2`/`Weapon3` and active socketed gear jewels), reconstructed into item text | Hints only; no items generated |
| Skills & supports | Stable IDs, level, quality, enabled flag, effect index, socket groups | zh-CN names only; level/quality parsed from property strings | Game gem IDs; default level 1 / 0 quality, restored from exact `Level N, Q% Quality` hints |
| Main skill selection | Yes | No | No |
| Tree/item-granted skill provenance | `Tree:<node>`, item source, `enableGlobal`, etc. | No source tag (appears as normal group) | Not carried |
| Skill weapon-set binding | Yes | No | Supported (`weapon_set` round-tripped) |
| Combat config & reference stats | Config + `PlayerStat` etc. | Quest rewards only | No |
| Tree jewels | Socket node ID | `PassiveJewel_<n>` or node ID | No |

<a id="per-field-differences-the-importer-normalises"></a>
## Per-Field Normalization

### PoB2 Coin Slots, Tattoo Runes, and Beast Companions

`Prospero's Coin 1` and `Prospero's Coin 2` map to slots `coin1` and `coin2`, preserving raw coin text across import/export. `AssassinCoin` modifiers apply only once Prospero's Blade (`has_ascendancy_assassin_contracts`) is allocated; empty slots, unallocated passives, or wrong item classes report their skip reason in the ledger.

`<RuneSlot slotName="..." runeName="..."/>` in the active `<ItemSet>` imports into `tattoo_runes` (skipping blank or `"None"`), and `<BeastCompanion id="..."/>` inside `<Build>` imports into `beast_companion`; both round-trip across PoB2 XML export and structured WASM requests. When `Runic Meridians` (`enable_chakras`) is active, tattoo runes inject within slot caps and shared `limit`/`limit_id`; when `CanCaptureUniqueBeasts` is active and `SummonBeastPlayer` has no manual monster selected, it falls back to `beast_companion`.

<a id="wegame"></a>
### WeGame

- Level and quality strings may carry annotations; the importer parses leading digits (`20(最高等级)` -> `20`, `+20%` -> `20`).
- Gems resolve by `(zh-CN name, is_support)`. Ordinary gems take precedence over item-granted variants and `Unique`-prefixed effects (so Coming Calamity's version never displaces ordinary Herald of Ice). Remaining ambiguities (e.g. default weapon attacks) report `Unknown or ambiguous gem`.
- `PassiveJewel_<n>` uses the game's `PassiveJewelSlots` row index `n` (not visual slot order or node ID), mapped through active `overlay/passive_jewel_slots.json`. Unresolvable sockets emit a warning and skip the jewel.
- Items/swap weapons/jewels lacking a base type or failing item parse skip individually with `import_warnings` (`kind: "skipped_item"`) and `[import]` notes while preserving all valid items, passives, and skills.
- Third weapon-set passives (`specialisations.set3`) and weapons (`Weapon3`/`Offhand3`) import into `weapon_swap.third_exclusive_nodes` and `weapon_swap.third_items`; other unknown `specialisations` keys report omissions.
- Socketed jewels on active gear/limbs (`sockets[].type == "jewel"`) import into `items.equipment_jewels` (`<PoB Slot> Jewel Socket <n>`, empty sockets silent). Jewels in inactive weapon sets (`Weapon2`/`Weapon3`) report `equipment_jewels_review` because `equipment_jewels` is not weapon-set scoped yet.
- `Bonded` rune/idol lines depend on class/item conditions and emit notes/warnings when unapplied.
- Quest rewards parse from text; `N Broken Boss Faces` is a progress counter marked unmodelled rather than a regular modifier.
- WeGame shares omit main skill, named skill sets, and skill weapon-set bindings. After initial Web calculation, PoBR selects the highest combined-DPS enabled skill (or none if no skill computes); review **Overview → Skill Damage** and **Skills → Weapon Set** after import.

See [WeGame Import](wegame-import.md) for full request boundaries and post-import checks.

<a id="pob2-codes-poeninja-and-the-others"></a>
### PoB2 Codes

In-game-exported granted skills sometimes also appear as ordinary socket groups. The importer matches them by leading effect, granted level, zero quality, and uncorrupted state so the existing group supersedes auto-generated `Tree:` groups without duplication. Unmatched granted skills keep unsupported hints.

`<PlayerStat>` records snapshot values exported by the originating tool (possibly an older version)—never ground truth. Diagnose discrepancies with `mise run diagnose` and `mise run compare`.

Item parsing supports variant tags, roll ranges, and wrapped game lines. `Implicits: N` marks the serialized boundary where enchants and runes also consume count; the importer still places them in `enchant_texts` while separating subsequent explicits cleanly. Partially understood lines stay verbatim in diagnostics rather than half-applying.

<a id="planner-v1-and-older-cn-build"></a>
### Planner v1 `.build`

Planner gear slots hold recommendations only, and gem levels may default to 1. Legacy CN gear `.build` files (with top-level `items`) are retired and rejected explicitly. Planner preserves author, links, notes, level ranges (non-calculating), and hints across save/re-export. PoB codes preserve ascendancy branch picks (`VariantOverride`), whereas in-game `.build` export supports passive nodes only (omitted nodes and effect indices are listed on download—use PoB codes to preserve branch picks). Export skips meta gems, unmapped entries, and unmapped jewels/limbs with warnings; builds specifying older tree versions are rejected. Format tests use synthetic data (**no in-game import verification**).

<a id="rules-for-a-new-or-changed-format"></a>
## Rules for Adding or Changing an Import Format

1. Normalize platform quirks inside the importer (e.g. `20(最高等级)` -> `20`) so downstream calc never branches on source format.
2. Prefer game tables; if an ID cannot resolve, add table data and provenance instead of guessing mappings.
3. Surface anything unrepresentable in `ImportReport` or notes—never drop data silently.
4. Cover shapes with synthetic regression tests (`apps/pobr-wasm/tests/wegame.rs` must never contain accounts, share tokens, or private player exports).
5. Flag missing main skills or granted-skill provenance clearly rather than attributing default picks to the source.
