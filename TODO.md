# PoBR product backlog

Use one workbench across realms. Players can switch characters, follow a
guide from another realm and shop where they play, in their preferred
language. Support the international and China realms equally, including
their distinct character sources, client terminology and trade services.

## Start here

| Priority | Player question | First useful result |
| --- | --- | --- |
| P0 · [Automatic realm switching](#automatic-realm-switching) | Can I switch characters without resetting the market each time? | Follow the active character across import, planning, trade and sharing. |
| P0 · [Trade across realms](#trade-across-realms) | Can I replace this ring for two Divine Orbs and keep my resistances capped? | A compact search on my realm that evaluates each available ring slot. |
| P0 · [Radius jewels](#radius-jewels) | Which socket fits my jewel, and which jewels fit this socket? | Search in either direction and preview the affected nodes before moving anything. |
| P0 · [Timeless Jewels](#timeless-jewels) | What will this seed change on my tree? | Verify one jewel family end to end before ranking seeds. |
| P1 · [Characters and cross-realm guides](#characters-and-cross-realm-guides) | How do I follow a guide from another realm? | Refresh the character, preserve the plan and find equivalent upgrades locally. |
| P1 · [Upgrade decisions](#upgrade-decisions) | What should I change next, and why? | Test individual changes, explain gains and losses and apply one at a time. |
| P2 · [Workbench and sharing](#workbench-and-sharing) | Can I repeat or share the same experiment? | Save a layout, a comparison or a reproducible example. |

These are proposed priorities. Start the Timeless Jewel data check in
parallel. Trade and radius search can ship while seed effects remain unverified.

## Automatic realm switching

Keep the character's source realm, the market used for shopping and the
interface language independent. In Auto mode the market follows the active
character's verified source realm; when a stage has no verified source realm,
it falls back to the global default realm in Settings (`Follow language (default)`:
`zh-CN` → `cn`, `en` / `zh-TW` → `intl`; or an explicit realm). Show the
effective realm, league and reason for the selection wherever a player can
search or open an external link.

| Action | Expected behavior in Auto mode |
| --- | --- |
| Import a WeGame character or open its saved stage | Select China (`cn`) and use the China market. |
| Import a character from a verified international source or reopen its stage | Select International (`intl`) and use the international market. |
| Load a PoB2 code or `.build` without reliable realm metadata | Preserve a known destination stage's realm. For a new character, leave `sourceRealm` unset and fall back to Settings' default realm (`Follow language (default)` maps `zh-CN` → `cn`, `en`/`zh-TW` → `intl`; or explicit China / International). |
| Open a foreign guide as a comparison | Keep the active character's market. Preserve the guide's source for reference. |
| Change display language or paste gear in another language | Update labels or decode the item without altering canonical IDs or metrics. Keep the active realm and league for stages with a verified source realm, manual override or explicit Settings default. |

- [x] Persist source realm, verified league and per-stage market override with each stage across reloads and workspace backups, plus global default realm preference and per-realm last valid leagues in browser storage. Existing saves without a realm still open offline. Never infer `sourceRealm` from item names or IP address.
- [x] Offer Auto, 国际服 and 国服 from one shared selector (`RealmSelector`) and a Language & Realm section in Settings (`Follow language (default)` / China / International). A manual choice overrides detection for that stage until the player returns to Auto. Keep the original character source intact for refresh.
- [x] Resolve the active market once (`resolveActiveMarket`) for gear, radius jewels, Timeless Jewels, upgrade recommendations and official links. *(Wired across `BuildProvider`, `TradeWorkbench`, dedicated `TradePage`, and the market copy userscript dialog.)*
- [x] Restore a valid league for the selected realm. Prefer a verified character league on that realm, then the player's last valid choice on that realm. If neither is available, ask for a league before search. Treat identical league names on different realms as separate markets.
- [x] Cancel pending lookups on a realm, league or active stage change, ignore late responses and clear stale listings, prices and links. Keep the build, selected slot and portable filter criteria. *(Revalidate realm-specific filter catalogs once Trade across realms lands.)*
- [x] Keep local calculations available during outages/403/429. Never redirect a failed request to another realm. Require verified sources, trade destinations and representative import and search tests before enabling another realm.

**Acceptance example.** With the UI in Simplified Chinese, switch from a
WeGame stage to an international character and back while a search is pending.
Each stage recovers its own league and official links. The late response
cannot replace current results. Pin a different market for one stage, reload,
then select Auto to follow that character again.

## Trade across realms

Today [Items → Trade](web/src/features/items/TradeWorkbench.tsx) starts on the
international realm. It offers 11 fixed minimum-stat fields. The
[Trade2 worker](web/public/trade.mjs) supports both realms, league lookup and
one anonymous page of up to ten listings. [Pasted results](web/src/engine/trade.ts)
can contain up to 30 items within 1 MiB.

### A short path from an equipped item to a replacement

- [x] Give Trade a dedicated page that also opens from a gear slot, a tree socket or a comparison row. Carry the selected item or socket across and return to it with the preview intact.
- [x] Show the shared realm selector, league, item or base, maximum price, currency and one searchable modifier field. Add filters as removable rows. Collapse advanced options and JSON paste. Keep ordinary item-text paste one action away (`Check an item` drawer + in-page market copy userscript dialog for CN/Intl trade2 pages).
- [x] Accept Simplified Chinese, Traditional Chinese, English, pinyin initials and common abbreviations in the same search. For example, 火抗 should find the official fire resistance filters. Show the stat group and distinguish local and global modifiers. Let Enter finish Chinese text composition before it submits a search.
- [x] Paste an item copied from either client directly into Trade. Recognize its base, implicit and explicit rolls, rune lines and quality. Highlight ambiguous text for review and keep the original lines available for comparison.
- [x] Let players start from an equipped item's base and select which rolls to keep. Show each proposed filter before searching. Keep item requirements separate from goals for the whole character.
- [x] Show price, damage change, life or ES change, lowest resistance and coverage in each compact result. Expand for original item text, localized terms, roll details, requirements and the replaced item. Offer preview, save, equip and a link to the selected realm's official market.
- [x] Compare every available ring slot independently, including an unlocked third slot. Check the resulting character against attribute and resistance goals. Mark missing requirements as unknown.

**Acceptance example.** Import a WeGame build, select 戒指, set a budget of
2 神圣石 and require 75% fire resistance after the swap. One listing passes in
one slot and fails in another. Show the reason for each. The 75% goal must
never become a request for 75% fire resistance on the ring itself.

### Market filters and saved searches

- [x] Use the official China and international trade catalogs already paired in [pobr-data](https://github.com/ackness/pobr-data#sources-and-boundaries). Expose verified filter IDs, options and labels needed by the search UI. Keep trade IDs separate from calculation stat IDs. *(Compiler merged in `pobr-data#14`; Web loader & catalog search merged in `pobr#640` with curated fallback until the next `data/*` runtime release.)*
- [x] Verify which filters each realm accepts. Add 必须包含, 至少满足 N 条, 排除, min/max rolls and weighted groups where supported. Show which conditions run locally on the returned sample. Never silently drop a condition.
- [x] Offer relevant filters by category, such as weapon damage and speed, armour defences, rune sockets, item state, jewel family and radius. Clear incompatible filters visibly when the category changes.
- [x] Save, rename, duplicate and share searches with realm, league, currency and filters. Let a recipient reuse the criteria on their own market. Rebuild the query from supported filters, flag unmapped ones and fetch fresh prices. Keep seller and character data private.
- [x] Sort by gain, price or gain per unit of the same currency. Show unpriced items separately. Do not mix economies or assume an exchange rate. Label the size of the sample being ranked.
- [x] On HTTP 403, 429 or a challenge, stop requests and keep the query editable for manual use. Preserve anonymous access, fixed hosts, bounded responses and pasted-item comparison.
- [ ] Explore an optional, opt-in **local-browser-only session cookie** setting for authenticated Trade search. Any session credential (`POESESSID` or equivalent) must remain strictly inside the player's local browser (never transmitted to, logged by, or stored on shared PoBR servers), with explicit security and privacy boundaries plus one-click revocation.

## Radius jewels

- [x] **Jewel → sockets.** Start from a pasted jewel, vault item or listing. Filter sockets by allocated, empty, occupied or reachable within a point budget. Include the cost of reaching a new socket and the item displaced by a swap.
- [x] **Socket → jewels.** Select a socket on the tree and filter vault items or pasted listings by base, radius, ring, modifier, roll and price. Carry supported conditions into the active market's search and apply the remaining filters locally.
- [x] **Passive → sockets.** Pick required or excluded passives by localized name or directly on the tree. Support a minimum count of allocated normal nodes, notables or keystones. Show exactly which nodes satisfy each condition.
- [x] Distinguish nodes inside the circle, nodes allocated in the active weapon set and nodes that actually receive a supported effect. Highlight gains and losses on hover, keyboard focus or tap. Keep a sortable table alongside the tree.
- [x] Use the same effective radius for drawing, filtering and evaluation. Cover upgraded radii, both ring boundaries, the named keystone for From Nothing (无根之源) and the unique exception for Baryanic Leylines (硬币地脉).
- [x] Rank legal placements by the player's chosen metric or gain per additional passive point. List zero-cost moves separately. Preview the full move or swap, then apply it as one undoable edit with grants, anoints and diagnostics intact.

**Acceptance example.** Find sockets covering at least three allocated
notables for Against the Darkness (抗衡黑暗). Inspect the matching names,
compare a rare Time-Lost jewel in the same socket, then undo the swap.
The original tree, both jewels and computed values must return unchanged.

## Timeless Jewels

PoBR recognizes the radius of 永恒珠宝. The [coverage rules](crates/core/src/rules_patterns.rs)
classify unresolved tree rewrites as `unmodeled_alternate_tree`. Keep that
diagnostic and `complete: false` for every unsupported case.

### Verify one seed before building the finder

- [ ] Inventory the official inputs needed for Heroic Tragedy (英雄的悲歌) and Undying Hate (不朽之恨) separately. Record seed bounds, variant or conqueror, eligible nodes, replacements, scaling and patch dependencies. Identify anything that cannot yet be verified.
- [ ] Preserve the jewel family, seed, variant and original text through WeGame, PoB2, clipboard, trade and workspace saves where supplied. Surface missing fields. Allow exact matching against pasted listings even when effects are unknown.
- [ ] For the first verifiable family, compare hand-checked in-game examples across two seeds and two sockets. Include unchanged nodes, a changed notable, a keystone and a node outside the radius. Check variant-specific effects and interactions with existing tree overrides.
- [ ] Publish verified data through `pobr-data` and implement the transformations in Rust. Keep original node IDs and expose original and effective text. Removing the jewel must restore the original tree and totals. Validate the second family independently.

### Search and buy once the effects are verified

- [ ] Inspect a single seed and socket first. Show each original → transformed passive, lost bonuses, gained bonuses and the net change under the active weapon set. Explain what happens to unallocated nodes.
- [ ] Search valid seeds for a socket or valid sockets for a seed. Filter by family, variant, required or forbidden effects, minimum hits and protected keystones. Allow players to pin passives they cannot afford to lose.
- [ ] Run cancellable local batches with progress, scanned and total counts and deterministic ordering. Invalidate results when the tree, build, encounter or data revision changes. Label interrupted searches as partial.
- [ ] Pair a sortable list with a DPS versus EHP plot. Select a region to narrow the list, inspect a result on the tree and compare it with the equipped jewel. Provide equivalent numeric filters for keyboard and mobile use.
- [ ] Save promising seeds and search the active market. If that realm cannot express the seed or variant, offer copyable criteria and match pasted results locally. Recheck the actual listing before equipping it.

**Acceptance example.** A Chinese item paste and the same English item
identify the same seed. A verified example reproduces the observed nodes
and matches a full recalculation. A missing variant or an unverified patch
cannot produce a best-seed recommendation.

## Characters and cross-realm guides

- [ ] Support international character import and refresh alongside WeGame. Verify the available public or authorized export formats for each source and offer local file or code import when live access is unavailable. Use one review screen for both.
- [x] After a [WeGame import](crates/core/src/wegame.rs), show the chosen main skill, weapon set, effective gem levels, jewel bindings and encounter assumptions. Mark inferred choices. Let the player correct them before comparing.
- [x] Let players check observed WeGame panel values against the imported character. Compare like units for the same skill and weapon set. Separate missing data, different assumptions and unexplained differences. Never tune the build to match the panel.
- [x] For an unresolved China modifier, link the original line to the affected item and explain whether the problem is translation, parsing or an unsupported mechanic. Offer a local recheck after a data update without requiring a fresh share. *(Local diagnostic recheck re-decodes stored item/jewel lines against the loaded catalog without requiring a fresh share.)*
- [x] Refresh from a newly pasted share into a preview. Show changes to gear, skills, passive sets and jewel sockets. Preserve local notes, planned stages, vault items and combat settings. Offer a new stage or an explicit replacement with undo.
- [ ] Distinguish an unavailable share, an incomplete response and an unsupported mechanic. Only report an exact cause when WeGame supplies it. Keep the current build usable and link to the existing local bundle import on failure.
- [x] Compare guides in either direction using canonical IDs. Show the original and localized names together on demand, including official China terminology for international guides. Jump to the matching passive, skill or item and flag patch differences before suggesting a replacement. *(Dual-language glossary & mismatch labels toggle on demand in Compare; patch tags are stamped on imports and snapshots.)*
- [x] Preview a game `.build` guide at a chosen level. Show which passives and skills are available, what remains a gear suggestion and which values are missing. Export named stages with a report of what the game format omits.
- [x] Share a localized upgrade checklist with current gear, target rolls, passive order and gem changes. Generate trade links for the reader's market. Preview what leaves the device and omit private character links by default.

## Upgrade decisions

- [x] Extend [Compare](web/src/features/compare/ComparePanel.tsx) beyond slot and base differences. Detect same-base roll changes, sockets, runes, jewels, skill links and gem levels. Overlay passive differences on the existing tree and jump to each source.
- [x] Show saved-config differences separately. Offer a common encounter for both builds and flag mismatched skills, skill parts or weapon sets before interpreting a DPS gap.
- [x] Try each legal change from a target stage independently on the current character. Rank by DPS, life or EHP with budget, resistance and attribute constraints. Group dependent changes explicitly. Apply one proposal, then recompute the remaining gains.
- [x] Build a scaling lab on the existing source-removal analysis. Test attainable increments such as one gem level or a better affix tier. Show marginal gains, caps and losses for hit, DoT, Full DPS and defence where supported. *(Single-step increments cover hit/DPS, active ailments/DoT, and defence in `Calcs → Scaling`; multi-skill Full DPS remains in `Calcs → Full DPS`.)*
- [x] Make a result navigable from headline number to calculation, contributing item, gem or passive and relevant input. Show missing trigger rates beside affected metrics and preserve a known hit even when sustained DPS is unavailable.
- [x] Extend the [node power heatmap](web/src/features/tree/TreePanel.tsx) with protected nodes, point budgets and alternative routes. Show the path cost and affected jewel bonuses when a proposed refund changes coverage.
- [x] Add a timeline to existing undo and redo. Label gear, tree, skill and encounter changes with their stat deltas. Merge continuous slider edits, discard no-op toggles and allow a jump back to the imported state.
- [ ] Expose the same supported candidate searches and explanations to CLI and SDK users. An offline run on the same input must agree with the Web preview without querying a market.

## Workbench and sharing

- [ ] Save named combinations of tree, gear, skills and encounter settings. Let players compare levelling and endgame stages without overwriting shared choices.
- [x] **Contextual element-level notes & build progression guides**. Attach author annotations directly to builds, progression stages (e.g., Campaign / Early Maps / Mid-game / Endgame), and individual workbench elements (passive notables/keystones, skill groups, equipped gear slots, jewels), rendering concise hover popovers on the tree/skills/items instead of keeping notes isolated in a standalone tab. Connect stage notes directly into the Build Library progression cards and Compare stage selector.
- [x] Start with two useful split views, Tree + Jewels and Gear + Trade. Remember the layout locally. Keep a single-pane mobile path with the selected socket or slot preserved.
- [x] Add searchable commands and keyboard shortcuts for import, item paste, socket search, comparison and undo. Make the same actions available by touch.
- [x] Share a fixed comparison snapshot with the selected goal, assumptions and coverage. Let recipients inspect both sides before importing either one. Keep local-only use available.
- [ ] Explore an opt-in guide library with revision history, creator updates and filters for patch, realm, league, skill and progression stage. Label the author's combat settings and let readers open a fixed revision.
- [x] Publish concise technical release notes at `/updates` using the dated highlights in the [changelog](CHANGELOG.md).

### Requires `pobr-data` projection before Web enablement

- [ ] **Distilled Emotion anoint recipes on passives** (`TreeHoverTooltip`, `NodePowerPanel`, `TreeOptimizer`). Export verified PoE2 Distilled Emotion anoint recipes per notable from official client tables in `pobr-data` into `ui-catalog.json` (`passive.recipe`); the Web tree tooltip and Node Power rows already render `recipe` pills automatically once populated.

## v0.1.x migration parity (remaining items)

Compared against the final `v0.1.x` release (`v0.1.14`), the core v0.2
workbench already replaces global paste, notes, error boundaries, item
contribution/swaps, favicons and the official market copy userscript
(`/userscripts/pobr-market-copy.user.js`, surfaced in an in-page Trade dialog).
The remaining unmigrated items below are grouped by whether they fit cleanly
in `web/` today or require `crates/core` / `pobr-data` support first.

### Web-ready (no new `crates/core` contract required)

- [x] **Compare: passive tree & saved-config diff** *(v0.1.14 `TreeComparison`, `ConfigComparison`)*. Extend [Compare](web/src/features/compare/ComparePanel.tsx) to list added/removed passive nodes (with jump-to-tree) and side-by-side scenario/encounter differences between two builds or stages.
- [x] **Tree: batch travel-attribute allocator** *(v0.1.14 `TreeAttributePanel`)*. Add a compact sidebar control in [TreeSidebar](web/src/features/tree/TreeSidebar.tsx) to redistribute allocated travel attribute choices (Str / Dex / Int) against item and gem requirements using the existing `passive_attribute_choices` field.
- [x] **Skills: global Spirit reservation summary** *(v0.1.14 `spiritReservations`)*. Aggregate per-group `spirit_reservation` from the active weapon set into a single budget bar and breakdown alongside [SkillsPanel](web/src/features/skills/SkillsPanel.tsx), complementing the per-gem cost already shown in `GemDetailCard`.
- [x] **Keyboard shortcuts cheat sheet** *(v0.1.14 `ShortcutsDialog`)*. Surface a clean shortcut reference modal from `?` and the `Ctrl+K` palette (`ShortcutsDialog`).
- [x] **Data-pack freshness notice** *(v0.1.14 `DataVersionNotice`)*. Show a non-intrusive notice when the cached local game pack lags behind a newer deployment.
- [ ] **Evaluate named Config / Skill sets vs Stages** *(v0.1.14 `NamedSets`)*. Decide whether multi-stage snapshots (`stages`) cover the workflow cleanly or whether lightweight per-stage config/skill presets are still needed without adding overlapping state concepts.

### Requires `crates/core` or verified `pobr-data` support

- [ ] **Single-metric formula breakdown & live Inspector** *(v0.1.14 `BreakdownTables`, `LedgerView`, `Inspector`)*. Expose structured per-metric base / increased / more / conversion contributors from `crates/core` so clicking any headline metric in [ResultsRail](web/src/features/results/ResultsRail.tsx) opens a formula breakdown drawer without leaving the current page.
- [ ] **Party / Aurabot member editor** *(v0.1.14 `PartyEditor`)*. Add party aura, curse, warcry, link and enemy-debuff ingestion in `crates/core` before exposing a compact Party section in [ScenarioPanel](web/src/features/scenario/ScenarioPanel.tsx).
- [ ] **Timeless Jewel node replacement selector** *(v0.1.14 `TreeTimelessChoices`)*. Enable in-tree transformed node inspection and replacement selection only after `pobr-data` publishes independently verified seed mappings for Heroic Tragedy / Undying Hate (tracked under [Timeless Jewels](#timeless-jewels)).

## Checks for every recommendation

- Use the [pinned runtime](docs/cross-repo-guide.md) for game values and official localized text for display and decoding. Switching markets or languages must leave the same build's IDs and calculated values unchanged. Keep mechanics in Rust and reuse the planner, equipment evaluation and coverage diagnostics across entry points.
- Compare against one unchanged baseline. Keep incomplete results separate from verified rankings. Show unavailable metrics as unavailable. Never add independent removal deltas together.
- Extend the existing [trade](web/src/engine/tradeProxy.test.ts), [WeGame](web/src/engine/wegameMeta.test.ts), [radius](web/src/engine/jewelRadius.test.ts) and [placement](web/src/engine/workspaceStore.test.ts) cases with synthetic examples. Test each realm in English, Simplified Chinese and Traditional Chinese, including automatic switching, manual overrides, preview, apply and undo.

## Design references

Solved Exile's [updates](https://app.solvedexile.com/updates) include the
December 18 trade and comparison changes and the December 28 PoE 2 jewel
finder. Its [comparison](https://app.solvedexile.com/manual/compare),
[history](https://app.solvedexile.com/manual/history), [calculation](https://app.solvedexile.com/manual/calcs)
and [sharing](https://app.solvedexile.com/manual/sharing) guides illustrate
the workflows. Verify each realm's market capabilities and game mechanics independently.
