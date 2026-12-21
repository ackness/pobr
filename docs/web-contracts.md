# Web Feature and Storage Contracts

This document defines expected Web UI and browser-storage behavior. Read the relevant section before changing any feature and update it alongside code changes.
Keep three terms distinct: a **Build** is one character project, a **Stage** is a complete local snapshot of that build, and a **Source Loadout** is a linked tree/items/skills/config bundle inside a PoB file.
A `stat` is a game stat identifier, a `stat set` is one parameter block of a skill effect, and `ModDb` is the modifier database. See [Calculation Outputs](calc-outputs.md) for numeric definitions, [Import Formats](import-formats.md) for format matrices, and [Build Model](build-model.md) for orchestration and runtime internals.

Candidate runtimes can use the [three-block JSON release bundle](../pipeline/runtime/runtime-bundle.md#three-block-json-release-bundle): core, rules/shared compat, and the selected locale share one release manifest. After verifying release, block, and file digests, the Web app feeds the exact UTF-8 payloads and relative paths into standard WASM staging (matching CLI `materialize` byte-for-byte), keeping `trade_catalog.gems`, raw text, and null-translation blocking intact. Blocks use immutable content-addressed paths; initialization fails if SHA-256 is unavailable or versions/realms/locales mix. Legacy per-file manifests stay compatible, and explicit candidate sync never constitutes formal adoption.

## Flask and Charm Selection

`flasks` stores raw text and explicit boolean `active` flags for every equipped flask/charm (`Flask 1/2`, `Charm 1..6`). Omitting `flasks` in calc/variant/export requests preserves source slots; explicit `[]` clears all; non-empty lists replace completely and partition by `active`. Duplicate slots and non-boolean `active` values are rejected; legacy requests/saves omitting `active` default to `true`. Equipment, limbs, and jewels never use `flasks`.

Materialization, edits, item-library/trade swaps, undo, reload, and XML export preserve `active` (newly equipped slots default active). The editor offers empty slots only up to active `CharmSlotCap` while preserving and letting users edit imported higher-numbered slots (out-of-cap charms do not calculate; in-cap charms obey selection order and `CharmLimit`). Planner `.build` omits unverified charm slots 4–6 with warnings; PoB codes round-trip all. Being checked never guarantees effect activation (and Reverie can admit unchecked non-unique Life Flasks). Clearing a slot never backfills from the original code; mismatched frontend/WASM handshake versions fail at init.

<a id="upgrade-guidance"></a>
## Upgrade Planners

### Market Scoring and Search

`TradePanel.tsx` analyzes builds locally, shows per-affix contributions, and builds official trade links across all equipped slots and allocated jewel sockets (or a single slot/goal/budget). It detects the current base as reference (with manual class override; search covers the whole class) without requiring listing JSON or scraping listings.

`tradeOptimizer.ts` filters spawnable affixes by PoB2's first-matching spawn weight, averaging probes on a blank reference item and the current equipped item (removing existing explicits first so capped accuracy/resists are not undervalued). Normal probes pick the highest tier available at reference item level without enumerating every tier; rows display that tier and source and expand the full tier table (tiers above reference ilvl still participate in ranking so a lower tier is never mislabeled T1). Natural affixes in special sources rank against the natural pool; non-natural affixes rank against their explicit source pool (unknown when pool/identity is incomplete). Tier labels never change per-point weights or add T1 filters. Current-item minimum score uses the **exact emitted query weights** (after 3-decimal rounding and the 32-filter cap): **Sum is a trade query score, not total item DPS.**

When only part of the current item matches, PoBR still sets the minimum score from recognized lines (`max(0, ceil((score - 1e-9) * 1000) / 1000)`) with a `partial-current-score` notice (empty slots = 0; "Broaden search" clears minimum score). All-slot combination search validates bases, affix groups, prefix/suffix caps, and character-level requirements, ranking complete reference swaps.

Balanced goals default to the geometric mean of DPS and EHP, with an optional EHP floor (on by default) and optional resist-gap-first sorting. Budgets filter live trade URLs only (reference combos have no prices). Utility gains (projectiles, AoE) list separately; recognized unquantified debuffs can be added as required filters without fabricating DPS weights. `trade.ts` excludes uniques by default (opt-in; gems exempt), uses instant-buy (`status: any`) on China realm and online stock internationally, keeps gem class names aligned with market realm independent of UI locale, guards localStorage access with safe fallbacks, and preserves per-realm league selection in memory.

Build, skill, goal, or class edits cancel in-flight analyses and invalidate scores; realm/league/budget edits only refresh URLs. All-slot caching reuses passing results only while inputs match (partial progress survives cancel until navigation or input change; explicit refresh recomputes).

### Catalog and Special Sources

`trade_catalog.json` (currently from pinned `compat_seed`) supplies class/base weights, affix groups, raw ranges, gem families, and per-level requirements. Manual affix simulation uses full tier pools, checking level and prefix/suffix capacity while leaving unsplit merged stats unresolved rather than guessing slots. Special sources pull from `search_mods`, PoB2 overlays, and GGG `trade_crafting_sources.json` (alloy, perfect/corrupted essences). Probes changing unsupported diagnostics are rejected; see [Special Affixes in Weighted Trade Search](trade-special-affixes.md).

### Full Items, Runes, and Trade Userscript

Gear, flasks, charms, limbs, tree jewels, jewel candidates, and full-item comparison share the line-by-line `ItemAffixEditor` (rarity localized; affixes accept mixed zh-CN/zh-TW/English; full paste via raw text; edits rewrite line ranges while preserving comments, blank lines, and line endings; calculation and PoB export emit canonical English while unrecognized lines stay verbatim for diagnostics). Affix selectors, item libraries, and the modifier ledger support space-separated multi-token search (AND matching; ledger filters before pagination).

Two views of the same bow: [line-by-line affix editor](assets/affix-editor-fields.webp) · [mixed-language raw source](assets/affix-editor-source.webp).

```tsx
import { ItemAffixEditor } from '../affixes/ItemAffixEditor';

<ItemAffixEditor value={draft} lang={lang} label={itemLabel} onChange={setDraft} />
```

`onChange` emits full raw text; callers handle save/equip/recalc (optional `onItemPaste` fires once after a full-item paste). Pages requiring pool/tier/exclusion validation use sibling `CraftingAffixEditor` (both write back via `writeItemSource`).

Item parsing accepts PoB XML and clipboard sections: separators and utility base names are never unsupported mods, whereas unmodelled effects like charm Guard stay diagnosed. WeGame magic flasks/charms keep one standard base line while preserving metadata across `ItemDraft` round-trips without consuming `Implicits:` counts. `Rune: None` / `Soul Core: None` are empty sockets; market `pseudoMods` are metadata, not item affixes.

Pasting a complete item detects base and level requirement and compares every compatible equipped slot and allocated jewel socket at once (DPS, EHP, resists), requiring explicit apply. Listing augments stay intact by default; empty candidates can inherit valid slot augments (checked via `itemAugmentInfo` / `reforgeRunes` against character level, base, augment kind, and shared `limit_id` across active gear excluding the replaced slot and inactive sets; corrupted/mirrored items cannot add sockets; unknown augments conservatively reserve their group). Apply receipts appear only after the evaluated text actually equips, persist across recalcs and same-stage tab switches, clear on subsequent edits/stage changes, and preserve a return link to the originating slot.

`web/public/userscripts/pobr-market-copy.user.js` adds an on-demand copy button next to each official trade listing, fetching only that listing via same-origin `/api/trade2/fetch` (no polling, auto-retry, seller contact, account/whisper/price/credentials). Failure never clobbers the clipboard; clipboard permission errors show a manual copy box only if the item still matches. Linked from [userscript guide](../web/public/userscripts/index.html) and tested into real WASM comparison.

### Support Compatibility and Missing Mechanics

Calculation and WASM `supportGroupsCompatibleJson` share Rust `judge_group_supports` (callers pass `from_gem`; item-granted skills reject `supportGemsOnly`; Rust owns type additions/exclusions while TS handles search, budgets, family conflicts, and Lineage limits). Responses preserve request order; decode/edit/calc/export preserve `stat_set_index`, `stat_set_indexes`, and `tree_version`. Equipment socketed jewels persist via `equipment_jewels` separately from tree jewels (backfilled from code on legacy saves; explicit `[]` deletes).

Supported prohibitions vs. unmodelled mechanics stay explicitly distinguished:

| Effect | Behavior and Boundary |
| --- | --- |
| `global_cannot_crit` -> `NeverCrit` | Shared crit resolver zeroes crit chance/bonus and sets avg crit factor to `1` ahead of Lucky/Inevitable Crit while keeping provenance (Controlled Destruction, Elemental Storm stat sets; group-scoped). |
| `cannot_inflict_elemental_ailments` | `CannotIgnite`/`CannotShock`/`CannotChill`/`CannotFreeze`/`CannotElectrocute` (plus `never_*` and `cannot_inflict_status_ailments`) block skill ailments before scaling while keeping external enemy ailment configs intact. |
| Elemental Armament III | `support_elemental_armament_attack_damage_+%_final_per_elemental_ailment_on_target` multiplies configured distinct enemy elemental ailments (Ignited, Chilled, Frozen, Shocked, Electrocuted—each once; stacks/Burning/Immobilised excluded; Frozen does not imply Chilled; 0 outside effective mode; explicit false beats imported true). |
| `lose_%_of_life_es_and_mana_when_skill_is_used` | Reported as unmodelled per-use max Life/Mana/ES loss with full support/stat/skill provenance (not ordinary cost or negative regen; e.g. Atziri's Impatience cooldown recovery is modeled while its 25% loss stays unmodelled). |
| `sacrifice_%_life_on_skill_use` | Reported separately as unmodelled per-use Life sacrifice (matched by raw stat, never by support name). |

When a meta gem's energy source is unmodelled, default calc keeps `AverageHit` with 0 `ActionRate` / `TotalDPS`, emitting optional `unmodelled_meta_trigger: { meta_gem_id, host_skill_id }` on calc and skill-metrics rows (compatible without bumping schema version) so results/overview explain the reason using localized gem names and list it under Needs Attention.

### Gem, Passive, and Jewel Planning

Gem catalog `is_unique_only` (like `is_lineage`) is always serialized, marking `Unique`-prefixed primary effect IDs to hide from standard gem pickers while staying available for import/display.

Gem planning preserves group, effect, and level/quality upgrades (ordinary supports are config edits with no buy links; active and Lineage gems get trade queries; Lineage comes from PoB tags, never ID substrings; conservative default 1 copy per Lineage build-wide; item-granted skills cannot be bought). Support optimization retains capacity, Lineage picks, filters, and results across same-stage navigation, cancels on leave without auto-restarting, invalidates on build/goal edits, and resets on group/set/stage changes.

**Gem descriptions (data contract 1.3)**: Active, Spirit, Meta, and Support gems carry official descriptions—English in optional `overlay/gem_descriptions.json` (checked via manifest `files`), translations in `display_texts.json` (`GemEffects.SupportText` for supports via `variant_id`, `ActiveSkills.Description` for others via `granted_effects[granted_effect_id].active_skill`; see [Release and Import Contracts](data-architecture.md#3-release-and-import-contracts)). Lookup walks `gameTextChain(lang)` (exact byte match on recorded English; zh-TW -> zh-CN converted -> English; zh-CN missing -> zh-TW converted -> English; explicit blank in zh-TW -> English). Render boundary strips `[A|B] -> B` and `[A] -> A`, converts `\r\n` / literal `\n` to line breaks, and rejects lingering `[`/`]` as stale (English with lingering brackets hides description). Descriptions are qualitative—never level/quality-scaled numbers or proof of engine support.

**Localized names, templates, and origins**:
- Item structural lines (`Evasion:`, `Armour:`, etc.) localize at the `useLocalizedLines` display boundary only (never in raw text, edits, or export).
- Names read manifest `i18n/<locale>/display_texts.json` with strict ID + current-English checks (`BaseItemTypes.Name`, `ActiveSkills.DisplayedName`, `Ascendancy.Name`, unambiguous `Characters.Name`, `PassiveSkills.Name`, `MonsterVarieties.Name` via `monster_variety_id`, `translateNames`). Ambiguous or null entries never fall back to legacy dictionaries; missing/stale zh-CN names check zh-TW + script conversion before English (used for display only, never item import). `mise run audit:display` uses the exact same helpers.
- `origins` (`agent` | `human`, absent/`official`/`null` = official, unknown -> `agent`) flows through `translateLinesDetailed` / `translateNamesDetailed` without letting supplements override official templates/names; CLI `--lang` appends `†` and a footnote when supplements appear.
- UI fallback (`language.fallback`) and game-text fallback (`gameTextChain`: selected -> pack `availableLocales()` fallback -> `language.gameTextFallback` -> English) stay separate. `translateLines` / `parseLocalizedLines` keep 1-to-1 line correspondence, match adjacent multiline descriptions atomically (empty string on continuation lines, handled via `web/src/lib/continuedLines.ts`), never emit half-English lines, and format `Bonded: <effect>` uniformly (in zh-CN normalized to `羁绊：` with full-width colon and no trailing space).

**Support candidate inline comparison**: The "Add Support Gem" picker on the active main group searches only by default; opting into **Compare candidates** evaluates visible candidates (capped, lazy on scroll/filter, reusing current baseline) by appending each single support at usable level / 0 quality, displaying signed deltas for `CombinedDPS` / `MainMinionDPS`, pre/post values, EHP/mana cost deltas, and new unmodelled lines without disturbing search order or `skill_id` focus (neutral/unmodelled/no-metric/error states distinguish cleanly from `+0%`; Escape closes cleanly; edits abort and clear; full combo search remains in Auto-Recommend Supports).

**Passive, equipment, and joint jewel/passive planners**:
- Equipment, skill, and passive planners share saved goals; support exclusions save per active skill set.
- Passive planner computes connected routes and path unions respecting `unlock_constraint`, protecting prerequisites and filled sockets, excluding routes adding new unsupported modifiers, and disabling auto-refund on weapon-set exclusives, unknown nodes, or disconnected trees (optional "Plan future points" displays point deficit and requires confirmation; "View on tree" frames additions with solid `+` and refunds with dashed `−`; after initial search, open planners refresh 350 ms after completed edits; stale results cannot apply).
- Equipment combo planner holds up to 16 candidates, swaps 1–10 items (default 2; exhaustive <=512 evals, budgeted search above), returns up to 5 loadouts + current (never duplicating the same item in one loadout), verifies augment/rune limits before atomic apply, and ignores prices/budgets.
- Joint jewel/passive search covers up to 8 sockets and 8 points (512 routes per socket/current jewel), swapping one jewel per solution on the shared tree only.
- Tree jewel sidebar lists conquered timeless notables per socket (allocated/selected visible, others collapsed) with same-family candidates persisted in `BuildState.jewels[].timeless_choices` and `<Socket pobrTimeless="..."/>` (cleared automatically when socket jewel text changes); see [Jewel Search](jewel-search.md).

### HTTP Boundary

`web/public/_worker.js` queries live leagues and serves allowlisted listing endpoints with no credentials, no redirects, bounded fetch counts, and immediate reporting of CAPTCHA/rate-limit errors (never retrying). Verified in real `workerd` and synthetic-HTTP Playwright suites.

<a id="web-build-workspace"></a>
## Builds, Stages, and Local Synchronization

`buildWorkspace.ts` persists independent builds and stages (each holding a complete `SavedSession` plus unapplied drafts). `useBuildSession` writes the active compatibility view and full workspace atomically under `storage.workspace` (`pobr-v2-build-state` in `sessionStorage.ts`).

Each stage's `SavedSession` stores optional `data_version` (envelope `version: 1`): opening, auto-selecting a skill, and metadata backfill preserve the original version while edits/single-stage export write the active data version; mismatches show an informational banner that the build now calculates under newer data. Builds pinned to a retired passive tree stay intact in Build Library with a raw-storage download while opening a blank workspace instead of mutating or miscalculating them.

PoB `VariantOverride` maps persist in `BuildState.variantOverrides` (node ID -> effect ID) across stages, baselines, backups, calc, and PoB export (including unallocated nodes; backfilled on legacy saves from source code when absent, while saved empty maps take precedence).

- **Download this build (all stages)**: `format: "pobr-build"` JSON containing all saved stages, notes, and any recorded comparison baseline (excluding unapplied drafts); assigns fresh IDs on import.
- **Back up local builds**: all builds, stages, notes, baselines, and unapplied drafts on this origin (`storage.library`—items, jewels, skill templates—stays separate and is explicitly called out on restore confirmation).
- **PoB2 build code**: current stage and its source loadouts only.

Corrupt stages/builds/baselines quarantine cleanly on boot or cross-tab sync, pausing auto-writes in that tab while preserving the raw first-seen storage string and offering both raw-backup and recovered-workspace downloads. File/code imports validate atomically before touching state. Auto-collection deduplicates gear/jewels by exact text while tracking main-hand vs. off-hand compatibility separately. Switching stages rebuilds editors and cancels planners; current JSON/WASM handshake is **28** (`pobr_wasm::SCHEMA_VERSION` / `EXPECTED_SCHEMA_VERSION`).

### Deletion and Undo

`removeBuild` / `removeStage` confirm by name (showing stage count and backup hint for builds), keeping at least one build and one stage per build, disabled during calc/import, and moving focus to the section heading afterward. Switching builds/stages clears undo/redo and tree history. Global `undoEdit` / `redoEdit` holds up to 50 steps (`⌘Z`/`Ctrl+Z`, `⇧⌘Z`/`Ctrl+Y`; native undo inside text inputs; auto-selected default main skill never enters history).

### Multi-Tab Synchronization

`workspaceMerge.ts` performs 3-way merges against the last seen snapshot per tab using a monotonic restore sequence (confirmed full backups bump the sequence so stale tabs follow without reviving deleted builds). Within the same sequence, matching IDs resolve as: single-side edit -> edited side; dual edit on same stage -> writer wins with `conflict` banner (no field-level merge); delete vs. untouched -> delete; delete vs. edit -> keep edit; dual adds -> keep both. Re-reads storage on `storage` events; `storage.library` merges identically via `mergeLibraries` (with `libraryRef` preventing race overwrites and persistent failure banners on write errors).

### Import Proxy and Version Display

Share links hit `POST /api/import/build-code` (allowlisted hosts/paths, HTTPS only, no redirects/credentials, 15 s timeout, 1 MiB cap, no cache). Planner v1 `.build` and WeGame share entry points per [Import Formats](import-formats.md): WeGame receipts read skip counts strictly from structured `BuildJson.import_warnings` (falling back to `[import]` notes only when absent). Vite reads app version from root Cargo metadata; data version displays only after backend init succeeds. Static caching and 404 rules live in [Web Runtime and Passive Tree Planning](build-model.md#web-runtime-and-passive-tree-planning).

<a id="web-build-comparison"></a>
## Build Comparison

Overview can save a snapshot baseline for the current build, compared in `ComparePanel.tsx` / `compare.ts` against any saved build/stage under the same data snapshot and `mode_effective` (optional preview toggle lets both use A's enemy/config/custom mods/party while keeping B's skills; omits `config_context`).

Summaries show `B - A` and relative `%` (toggleable unrounded view; missing/non-finite/no-skill stay blank; `Percent` stats and multipliers show percentage-point deltas only; polarity follows `displayCatalogJson` `higher_is_better` with flask duration neutral and charm duration higher-is-better; infinite pierce never subtracts). Details diff raw gear text (preserving order/duplicates), weapon sets, flasks, limbs, skills, config (distinguishing unset/`false`/`0`), and passives. Between two editable stages, users can copy an item, socket group, or config block from B to A (confirmed before overwrite; sets `sourceBackfillComplete`; blocked when snapshots drift, A has drafts, or A == B).

Tree diff shares `treeGeometry.ts` read-only, distinguishing A-only, B-only, and shared nodes via shape, color, and legend (applying each build's jewel transforms; never equating numeric IDs across tree versions or borrowing coordinates).

<a id="web-items-crafting-and-the-unique-catalogue"></a>
## Equipment, Crafting, and Unique Catalog

Items respect global or per-page display mode (**Grouped** default, **Compact**, **Game Card**), switching instantly without mutating state or drafts. Users can paste candidates in slot details or try on library items directly (keeping paper doll and sidebar on real gear until confirmed; undoable apply). Implicits, enchants (including corruption enchants), and socketables always precede explicits; catalyst quality (`Quality (Cold Modifiers): +20%`) and unknown metadata stay visible.

Tier reverse-lookup matches full description groups against native stats and roll ranges (shared across multiline hybrids, scoped to enabled native affixes, checking natural/desecrated/catalyst pools conservatively—reporting unknown whenever lines are missing, duplicated, conflicting, or unverified). `modifier_sources` projects only explicit `crafted`, `fractured`, `desecrated`, `mutated`, and `custom` tags; `mod_tags` shows localized common tags below affix lines without mutating raw text.

`ItemCrafter.tsx` / `itemCrafting.ts` constructs hypothetical items from `itemCraftingCatalogJson` and `base/mods.json` (no currency or odds simulation; keeps `ItemClasses.Id` for filtering and resolves localized class labels strictly via optional `overlay/item_class_names.json` + `ItemClasses.Name`, preserving English item text). `UniqueCatalog.tsx` / `uniqueCatalog.ts` browses `uniqueCatalogJson` with variant/roll pickers (`uniqueItemDraftJson`). Both share `ItemDraftWorkbench` and `normalizeItemDraftJson`.

<a id="web-limbs"></a>
## Transcendent Limbs, Tattoo Runes, and Beast Companions

`arm1`/`arm2`/`leg1`/`leg2` map to PoB `Arm 1/2`, `Leg 1/2` (`IncursionArm`/`IncursionLeg`), decoded in `items.limbs` and overridden atomically via `limbs` (global mods with `limb` attribution; no rune sockets or trade slots; WeGame `IncursionArmRight/Left` & `IncursionLegRight/Left` map to 1/2).

Runic Meridians tattoo runes (`items.tattoo_runes`, `<RuneSlot>`) and captured beast companions (`beast_companion`, `<BeastCompanion id="..."/>`) round-trip across `DecodedBuild`, `CalculateBuildRequest` (omitted preserves imported value; `{}` / `""` clears), and PoB2 XML export.

<a id="web-weapon-sets-and-skill-selection"></a>
## Weapon Sets, Skills, and Export

### Named Skill Sets and Effect Identity

Skills page creates, duplicates, renames, and deletes SkillSets (keeping >=1; independent of cross-build reusable templates), replacing only skills and `SkillSet.mainSocketGroup` (1-based, 0 = unset). `main_active_skill` counts non-support active effects ordered by `GemEffects.GrantedEffectDisplayOrder` (including support-granted active effects); edits and upgrades track effect identity, not just index. Skill forms use `stat_set_index` / `stat_set_indexes` (`effect_forms`, carrying optional `name_zh_cn`/`name_zh_tw` from `ActiveSkills.DisplayedName`, shared by `SkillFormControls`). Stage inputs appear only where engine readers exist (`skillFlameblastStages`, `skillChannelStages`, `skillIncinerateStages`). Disabled gems (`enabled: false`) stay editable and strip before calc indexing; `corrupted: true` round-trips without altering gem level. Unknown/ambiguous WeGame hosts disable their whole group cleanly while unknown supports keep their slot without disabling a known host.

### Weapon Sets

Up to three weapon sets and exclusive passives live in `weapon_swap` (`SocketGroupInput.weapon_set: 1 | 2 | 3 | null`, `weapon_set_mask: [bool; 3]`). Set 3 unlocks via Manifold Master (`50042` / `AdditionalWeaponSet`); locked builds gate set 3 back to set 1. `toRequest` puts active set into `items`/`allocated_nodes` with `weapon_swap.active: 1 | 2 | 3`, packing inactive sets into `alternate_items` / optional `third_items` and `exclusive_nodes` / optional `third_exclusive_nodes` (2-set builds omit optional fields). Groups keep original `enabled` flags and indices (never pre-masked by active set); `WeaponSet1`/`2`/`3` conditions follow `active`; inactive-set groups resolve gem levels on their own weapons.

### Default Skill, Skill Metrics, and Full DPS

When no main group is specified, PoBR selects the highest combined-DPS enabled effect once without dirtying clean imports (never chasing edits afterward). Overview's "Impact if removed" links directly to the worn gear/flask/charm/limb slot and restores scroll/focus on return.

`skillMetricsJson` returns `skills` and `item_errors` with three protocol-27 states:
- `calculated`: hit/DoT/combined DPS, avg hit, action rate, mana/life cost, cooldown (preserving zeros).
- `event`: synthetic thorns or on-kill explosions (`metrics` and `error` null; `event.average_hit` / `event.chance_percent`; excluded from highest-DPS auto-pick; sets `main_event` when selected).
- `unavailable`: unresolvable/failed effect with error preserved (never breaks sibling rows).

`include_in_full_dps` + `group_count` (else gem `count`) drive opt-in `full_dps: true` requests and sidebar `FullDPS` / `FullDotDPS` display. Full DPS assumes simultaneous counted sources without rotations; see [Full DPS](calc-outputs.md#full-dps).

### Minions and PoB Export

`MinionSelection.tsx` consumes `minionCatalogJson` (monster ID, name, `beast`, `spectre`, 1-based skills, optional `monster_variety_id`, skill choices) and round-trips `skillMinion` / `skillMinionSkill`.

PoB export updates character, main skill, config, and notes while preserving sibling loadouts and pool item IDs (reusing IDs by exact item text, never mutating other loadouts; returning `decode_error` if `base_code` fails). Writes `enemyIsBoss` and native `CustomModifierBlock` (`custom_modifier_blocks`, preserving disabled/empty blocks; `mode_effective` stays runtime-only; active-block gem level/quality lines work like gear).

<a id="web-passive-tree-editing"></a>
## Passive Tree Editing

`dataInfo()` returns `{data_version, tree_version, locales}` (`GameData::tree_version()` is the sole source of truth; mismatched/unknown versions report `unknown_tree_version` / `tree_version_mismatch` without touching workspace state). Initial open shows full main tree + active ascendancy without auto-zooming on async load (explicit ascendancy selection focuses once; panning reaches any outer edge comfortably).

`crates/pobr-tree/src/allocation.rs` supports shared (`mode 0`) and weapon sets 1–3 (`mode 1 | 2 | 3`; mode 3 requires `AdditionalWeaponSet`, else `third_weapon_set_locked`). Shared nodes must connect to class start; set exclusives path through shared + own set; keystones, jewel sockets, and ascendancies are always shared; refunds preview before removing disconnected nodes, attribute choices, and refunded socket jewels. Spent regular points = `regular + max(sets[0], sets[1], sets[2])` (starts free; ascendancy max 8; weapon points bounded by set cap, raised by Weapon Master `8272`; engine assumes full 24 quest points = `level - 1 + 24`, over-budget imports may reduce but never worsen deficit).

`previewTreeEditJson({ request, node, mode, action, quest_points })` validates every mouse/keyboard/attribute/detail edit and returns `{ valid, reason, result, current_points }` (including optional `exclusive_third` and `third_weapon_points_used`). `nodePower::evaluateNodePower` evaluates unallocated notables/keystones (optional smalls) in 16-target batches (50 rows/page, one shortest supported path per target, invalidating on build/goal/data changes).

<a id="web-configuration"></a>
## Configuration

Named ConfigSets create, duplicate, rename, and delete cleanly by stable XML ID (wrapping legacy flat Config as `Default`). Controls show typed defaults without writing them as overrides; fixed quest rewards default on and choice quests default `None` (explicit imported `false`/`0` wins); source acts only as Reset baseline.

Default view is "Relevant to this build" (toggleable to "Show all"): `configVisibility.ts` evaluates `config_context` (`if_stat`, `if_skill_type`, `if_skill_flag`, `if_option`, `if_cond`, `if_mult`; OR within kind, AND across kinds; always shows imported/explicitly set values). Effective rows come from `GameData::effective_config_rows()` (base + 15 PoBR JSON files minus retired 1.0 items like Volatility and Qimah Seven Pillars), filtered fail-closed by `web/src/lib/configGameRelevance.json` (`pobr-pack config-relevance`, excluding `not_in_game` while keeping saved values editable in raw view). `config_context: true` runs only on the Config page (omitted from planners, compare, export, and routine edits). Charge overrides (`overridePowerCharges`, etc.) apply only when their use condition is active, separating player vs. minion controls cleanly.

<a id="web-party-effects"></a>
## Party Effects

Config page manages named party members (toggleable, deletable, paste PoB code or raw buff blocks), persisting `Aura`, `Curse`, `Warcry Skills`, `Link Skills`, `EnemyConditions`, and `EnemyMods` across stages, calc, and PoB export (`ImportedBuffs` / `ExportedBuffs` + ignorable `PoBRMember`). Importing a member strips its own party before computing resources, attributes, and outgoing auras/curses (`calc::buff_pass`, provenance `party.<member>...`).

<a id="web-calculation-details"></a>
## Calculation Details

Every display of the same `(actor, stat)` across headers, results rail, overview, Calcs totals, damage-chain endpoints, and links shares `statDisplay.ts` (`statFormat` / `formatStatValue`) across player/minions and all three UI locales (integers grouped; normal numbers rounded at `|v| >= 1000` else <=2 decimals; `%` <=1 decimal; rates fixed 2 decimals; intermediates use `formatNumber`; display rounding never alters calc).

Energy meta skills surface `energy_trigger` and `SkillTriggerRate` / `TriggerRateCap` (zero rate/DPS with `at_own_rate: false`, `source: null`, `missing_source` when event sources or required block/dodge mechanics are missing; 5 external inputs gated by meta `if_skill`).

Routine edits send `breakdowns: []` and request single stats on demand; `breakdownDescriptorsJson()` and `displayCatalogJson()` cache once per engine version via `descriptors.ts` (kinds: `steps`, `sources`, `derived`, `none`; some raw EHP fields are `none`—see [EHP and Defence Fields](calc-outputs.md#ehp-and-defence-fields)). `StatDetailCache` keys by calc revision + actor. Minions expose per-instance stats, resistances, and `MainMinionDPS` (used as headline metric for minion builds across sidebar, overview, skills, Calcs, compare, and heatmaps).

<a id="web-workspace"></a>
## Application Shell and Display Settings

When borrowing ideas from other tools, start from a concrete user friction in PoBR's current workflow and add feedback right beside the active object instead of inventing extra tabs or detours.

App source lives under `web/src/app/` with routes `/` (Overview), `/build`, `/skills`, `/items`, `/tree`, `/config`, `/trade`, `/compare`, and `/calcs` (no `/v2` route). Local storage uses `pobr-v2-*` keys centralized in `sessionStorage.ts` (one-time migration from legacy `pobr-build-state`/`pobr-library`/`pobr-notes` saving `pobr-v2-original-backup` first). Preserve Playwright DOM hooks (`.paper-doll .doll-slot`, `.import-submit`, `#config-heading`).

Display preferences (`displayMode`: `grouped`/`compact`/`game`, `pageDisplayModes`, language, theme, font, font size, density) never produce calc inputs or drop drafts.

### Shell Interactions

- Top bar holds brand mark (`BrandMark` inline SVG in `#d8b66f` / `#141516`; simplified mark in top bar, full mark on boot/error; icons in `web/public/{favicon.svg,favicon.ico,apple-touch-icon.png}`), build/stage picker, navigation, command palette, rail toggle, Build Library, save indicator, and Settings. Results rail sits left, page center, detail drawer right (docked at `>= 94rem`).
- `useSettledCalc` holds the last good same-stage result with `data-stale` during recalc (never across builds/stages; keeps Config groups and Calcs/Full DPS tables from collapsing and resetting scroll).
- Calcs, Compare, Upgrades, and Tree lazy-load inside per-page ErrorBoundaries wrapping Suspense (visited Tree/Skills/Upgrades stay mounted when hidden, cancelling jobs on leave and rebuilding on stage switch).
- Results rail shows main skill, enemy tier (default Pinnacle), findings (uncapped resists, over-cap Spirit, unmet attributes, `<95%` accuracy, negative net regen, unparsed lines, item errors), Combined DPS, damage split, collapsible sections, and up to 12 pinned stats.
- Shortcuts: `⌘K`/`Ctrl+K` (command palette even inside inputs), `1`–`8` (tabs outside inputs), `[` (rail), `?` (help), `Esc` (close drawer). Pasting build codes outside inputs proposes a new build with confirmation.
- Hover previews wait 120 ms and fetch empty breakdowns via `PreviewContext` (skipping recalc when planners already have results). `JobController` / `useCancellableJob` drop stale results; `useJobBeacon` mirrors progress in the top bar.
- Reduced motion disables CSS transitions (`transition: none`, avoiding multi-second passive-tree pan stalls) except the 200 ms delayed 2 px progress bar and minimal animationend triggers. Dialogs and row menus return focus to their trigger only if focus fell back to `body`.
- `VITE_POBR_BACKEND=mock` uses fixtures (varying DPS with `enemy_tier` for UI tests only).
- **WebMCP agent bridge**: `web/src/main.tsx` calls `initAgentBridge()` (`web/src/app/agentBridge.ts`) unconditionally at boot, registering UI tools via `@ui-sdk/react/agent` (`createAgent`/`registerTools`). `allowAgentStep` gates controls carrying `data-agent-confirm` (confirmation buttons in `AppDialogs.tsx` plus item/skill-template delete controls).

### Per-Page Layout Invariants

| Page | Required Behavior |
| --- | --- |
| Build Library | Unedited default stage shows expanded Import first; existing saves show Build list first + collapsed Import on narrow screens (side-by-side on wide). Inline Preview inspects stage character, main skill, and up to 3 items read-only before Open; stage card shows saved node count (not tree points spent). |
| Overview | Headline metrics, `deriveFindings`, settled skill rankings, cancellable impact-if-removed, diagnostics, versions. Missing elemental resists compare against `<Element>ResistMax` (fallback 75) and pass that cap to Upgrades. |
| Equipment | PaperDoll grid + flask/charm row + collapsible limbs (2-col `<21rem`, 1-col `<14rem`, preserving `slotButton` labels). Library try-on, direct equip, rune picker with search/preview/confirm. |
| Skills | Left list, right editor (mobile shows editor first), starred main skill, supports, relative DPS bars, Full DPS badges, advanced section for count/minions/notes. |
| Config | Scenario bar (Mapping/Boss/Pinnacle/Uber) with presets collapsed; one category at a time; confirmed-read options grouped once (`#config-<var>` unique); never reshuffles category mid-edit; search/changed filter spans all categories. |
| Upgrades | First fold exposes paste-item compare and per-slot upgrade search; joint planner and trade settings collapse; trade results separate item sum, relative weights, and per-line estimates. |
| Compare | Fixed A/B picker defaulting to first differing tab (inactive panels unmounted); read-only with baselines; clear sender/receiver on stage copy. |
| Calcs | Side-by-side metrics + detail on desktop (list first on narrow; deep-linked stat opens detail and restores focus on back). Ledger calls `lineUsage` on demand, prioritizing unparsed/unmodelled/inactive/unread lines. |
| Tree | Canvas search by name/mod/ID with keyboard nav; distinct rings for selected, class start, keystone, and jewel sockets; point summary splits regular, weapon sets, and ascendancy (above canvas on narrow screens). |

Heatmaps and planned routes belong to their originating calc (new runs clear prior overlays; `nodePower.window` batches of 64). `configLabels.ts`, `configVisibility.ts`, and `configCopy.ts` keep `with { type: 'json' }` for Playwright. Real-WASM responsive layout checks cover visible pages except Compare across 320–3440 px.

<a id="planner-experiments-and-hidden-panels"></a>
## Planner Benchmarks

On-demand benchmark command:

```bash
POBR_UPGRADE_BENCH=1 mise run web test src/lib/upgradeBench.test.ts src/lib/supportBench.test.ts src/lib/passiveBench.test.ts
```

Compares budgeted search against bounded exhaustive search and post-apply recalculation using real WASM and synthetic data, writing reports to gitignored `.cache/` (bounded search never proves global or budget optimality on unseen builds).
