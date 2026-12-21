# Build Model, Import, and Runtime Data

This document extends the [Maintainer Guide](maintainer-guide.md), detailing `Build` input structures, save/export formats, calculation orchestration, caching, and the browser runtime. For per-format field matrices see [Import Formats](import-formats.md); for UI behavior see [Web Contracts](web-contracts.md).
`Build` is the calculation input, `ModDb` is the modifier database, a `stat` is a game stat identifier, and a `stat set` is one parameter block of a skill effect. `INC` denotes additive increased/reduced percentages and `MORE` denotes multiplicative more/less factors.

## Data Snapshot Identity and Sessions

### Active Version and Manifest

`pobr_gamedata::data_version()` resolves the active version in order: `POBR_DATA_VERSION`, then `POBR_DATA_ROOT/CURRENT` (root defaults to `data/`). If both are missing, it returns an error—no version is hardcoded. Full game/locale snapshots are materialized locally from immutable external locks and never committed to PoBR Git; active versions come from `pipeline/data.lock.json`, and historical rollbacks use an explicit older lock (see [locked-update.md](../pipeline/runtime/locked-update.md)). Before deleting scratch directories from finished tasks, confirm no running process needs them and no evidence must be retained.

Schema-3 `manifest.json` lists runtime files and their SHA-256 digests. Both native file loading and WASM in-memory loading accept only listed files, loading only the active passive tree version. `BuildData::load` verifies the complete snapshot before deciding whether optional domains may degrade; legacy schemas 1/2 remain compatible. `patch/` and `overlay-common/` sit outside the snapshot digest list. Production generation and Web sync validate candidate directories before swapping (rolling back on failure without auto-accepting new golden baselines).

`GameData` verifies and caches an immutable snapshot on first access; replacing files on disk requires a new instance. `GameData::identity()` hashes snapshot, shared-overlay, and active-patch bytes identically in native and WASM builds, and `BuildData::load` freezes that identity. Full CLI, marginal, and WASM responses report `provenance` (`engine_version`, `data_version`, `data_sha256`—file-byte accurate, so even JSON whitespace alters the digest; exact reproduction also requires the build, conditions, and dev source revision).

Gem quality comes from `tools/pobr-pack` (`ordinary_facts/quality.rs`) + `rules/policies/gem-quality.json` over target `facts` into `overlay/` (legacy v2 packs came from RePoE `pobr-data-adapter`; see [gem-quality policy](https://github.com/ackness/repoe/blob/master/tools/pobr-data-adapter/policies/gem-quality/README.md)). The loader accepts manifest schemas 1–3 only (experimental schema 4 / `NativeData` had no product callers and was removed).

### Optional Native Passive Stats

`PassiveNodeDef.native_stats` is an optional structured fact packet attached to passive nodes alongside `GameData` (absent packets fall back to text parsing). Packets bind data version, build `treeVersion`, node ID, and full original text, accepting only unmodified, single-stat, unconditional player nodes on the default tree (display text must be one complete line, or omitted cleanly on both node and packet without inventing English prose). Class variants, attribute picks, requirements, ascendancies, and timeless/radius jewel rewrites never reuse base packets, and text drift invalidates bindings.

Built-in semantic mappings live in `pobr_rules::rules::passive_stats` (`crates/pobr-rules/src/rules/passive_stats.rs`): currently 45 exact unconditional player stats (four resistances, three attributes, recovery/recoup, defences/thresholds, damage/impale, attack/cast speed, crit, accuracy, AoE, duration, projectile speed, cooldown, and elemental penetration). Semantics are never guessed from node names, IDs, values, or suffixes. Raw values are `i64` (preserving zero and negatives; integers not exactly representable as `f64` reject the native path). Valid packets win prior to parser filtering so raw text is neither re-parsed nor double-injected; small-passive effect scaling reuses the same ingest and delta/rounding rules.

Null/absent `native_stats` uses text parsing, while malformed non-null packets (non-`i64` values, floats, out-of-range integers, missing required fields) fail `BuildData::load` immediately regardless of node allocation (re-hashing malformed JSON does not make it valid). Packets carrying stats unknown to `passive_stats::map_stat` are silently treated as absent (`ingest::passive::native_packet_known`) so newer packs remain forward-compatible. Known-stat packets rejected during selection (unsupported context/bundle, binding/version mismatch, transformed node, imprecise `i64`) emit `CalculationSession::native_passive_diagnostics()` (also visible on `Diagnosis.session`) and fall back as a whole node to text parsing—never applying partial subsets. Text-free native packets still record rejection diagnostics and retain structured evidence (`raw_text: None`) on success; successful provenance stores game ID, raw value, and evidence in `ModifierSource.native_stat` while keeping engine modifier name in `stat_id`. Zero values stay `inactive` in the ledger. See [native passive fixture](../crates/pobr-data/tests/fixtures/native_passive/README.md). `tools/pobr-pack` enables this channel in current production snapshots without assuming cross-patch equivalence.

### Single-Use Calculation Sessions

`CalculationSession` / `Env` executes once—calling `perform` again returns `AlreadyPerformed`. Build entry points return read-only `CompletedCalculationSession`, manual assembly completes via `finish(self)`, and Full DPS attaches via consuming `with_full_dps`. Recalculations construct fresh sessions so resource conversions never double-apply.

Attribute scaling and resource derivation share final attributes (class base + INC/MORE). Passive-linked gear, quality, and diagnostics all read the active tree. Allocation stores base node IDs, applying full replacement modifier sets when `ClassPassiveSkillOverrides` overrides a node for the character's class (e.g. node `56910` grants Block to Duelist and Armour/Evasion to Mercenary). Shadow passives track separate past-8-second damaging-ailment/impale-extraction and past-4-second break-stealth/immobilize histories—never inferred from current enemy state alone. Trigger sub-calculations reuse the prepared build view without re-adding quality, and enabled socket-group indices map back to original group indices before changing source selection.

## Import and Build Structure

`import_build*` returns `(Build, ImportReport)` side by side: `Build` holds pure calculation inputs, while import drops stay in the report rather than polluting build state.

### Jewels, Limbs, and Raw Item Text

Each entry in `Build.jewels` carries a `JewelSocket` (tree socket, imported `<Socket nodeId>` via `JewelSocket::Node`, granted socket, or equipment socket). Manual timeless-jewel notable selections bind on `RadiusJewel.timeless_choices` (original notable ID -> `AlternatePassiveSkills` ID), round-tripping in PoB codes as `<Socket ... pobrTimeless="..."/>` without altering item text or existing attributes and persisting across `EditSession` tree re-partitioning. Sinister sockets, socketed keystones, and jewel `Allocates <socket>` (e.g. Megalomaniac `Allocates Zarokh's Gift`) can grant sockets. `Pale Sovereign's Demand` reads the 97 pre-parsed `affinities` in `base/jewel_tables.json` via `calc_orchestrator/affinity.rs`. "Effect of Jewel Socket Passive Skills" scales only real tree jewel sockets; non-socket nodes use their own rules (e.g. Lich's [Crystalline Phylactery](https://poe2db.tw/us/Lich) doubles non-unique basic jewels via `calc_orchestrator::collect::jewel_socket_increase` and is unaffected by The Adorned).

Transcendent limbs live in `Build.limbs` keyed by `LimbSlot` (`Arm 1/2`, `Leg 1/2`, game classes `IncursionArm`/`IncursionLeg`), injecting globally after gear with provenance like `item.arm1.implicit` and participating in text-scanned paths (gem levels, `Allocates`).

`Build.tattoo_runes` (active `<ItemSet>` `<RuneSlot slotName="..." runeName="..."/>`, skipping blank/`"None"`) and `Build.beast_companion` (`<Build>` `<BeastCompanion id="..."/>`) round-trip across XML and WASM: `Runic Meridians` (`enable_chakras`) injects `kind == "Rune"` affixes within armour slot caps and shared `limit`/`limit_id` (`tattoo.<slot>`), applying `gains_all_bonded`; `CanCaptureUniqueBeasts` falls back to `beast_companion` when `SummonBeastPlayer` has no manual monster.

PoB's `Implicits: N` is a serialized line boundary where enchants and runes also consume count even though they move into `enchant_texts`—preventing wrapped lines (like The Adorned) from splitting across implicit/explicit sections.

### Weapon Sets and Active Effect Indices

`Build.weapon_set` (`WeaponSet::{First, Second, Third}`) marks which set owns `items`, while inactive sets live in `Build.inactive_weapons` and `Build.inactive_weapon_set_nodes`. PoB import chooses the active set from the main skill (weapon-granted skills use their weapon, bound groups use their binding, others use active `ItemSet` `weaponSet` or legacy `useSecondWeaponSet`). Persistent cross-set groups bind to the active item set when the main skill uses another set; skills enabled on two of three sets (e.g. `set1="true" set2="false" set3="true"`) retain their bitmask in `SocketGroup::weapon_set_mask`.

PoE2 1.0 Manifold Master (node `50042` / `enable_third_weapon_set`, `Gain an additional Weapon Set`) unlocks the third weapon set (`AdditionalWeaponSet` flag) across XML, WASM, editors, tree allocation, and Full DPS:
- Without `AdditionalWeaponSet`, calculation gates set 3 back to set 1 (ignoring set 3 gear/passives and emitting a `line_usage` hint) and the tree editor rejects mode `3` allocations (`third_weapon_set_locked`).
- WASM `weapon_swap.active` accepts `1 | 2 | 3`; `alternate_items` and optional `third_items` carry the two inactive sets in `active.others()` order (`1 -> [2, 3]`, `2 -> [1, 3]`, `3 -> [1, 2]`); `exclusive_nodes` carries sets 1/2 exclusives and optional `third_exclusive_nodes` carries set 3 exclusives (2-set builds omit optional fields for compatibility).
- XML export writes `<WeaponSet3>`, `Weapon 1/2 Set 3`, `weaponSet`, and `set3`, merged back via `merge_active_sets`.
- Groups bound to an inactive weapon set resolve gem level/quality on their own set via `skill::resolve::apply_other_weapon_set_gem_bonuses`, while orchestration exposes `WeaponSet1`/`WeaponSet2`/`WeaponSet3` conditions (e.g. Rigwald's Ferocity).

1-based `mainActiveSkill` counts selectable active effects across the socket group (not just active gems): within each gem, effects sort by `GemEffects.GrantedEffectDisplayOrder` (`GemEffectDef::granted_effect_display_order`) with unlisted effects following, removing support effects and including support-granted active effects (`skill_env::group_active_effects`). Note that gem `skillId` (primary effect) is not always index 1 (crossbow ammo lists shoot before reload; banners list banner before reservation; mirages list spawn before meta). Import, calculation, catalogs, and export share this order.

When weapon set is unbound, PoBR checks the selected effect's weapon requirements first, then its granting gem's (unrelated sibling gems never alter selection). Support candidates filter by skill and usable weapon classes before full slot checks; rejected supports' granted active effects retain index stability without entering DPS. Manual `Boosted` and `AmbushingSkill` flags apply within the main group, strip when Full DPS evaluates other groups, and restore when tracing main-group trigger sources. `<Gem enabled="false">` stays on `GemSkillRef::enabled` until `calc_orchestrator::stage_build_view` strips it before active-effect indexing.

## Weapon Sets and Spirit Reservation

Spirit reserves on the active calculation set. Skills bound to another set (and their support adders) do not reserve unless `display_skill_reserves_in_all_weapon_sets` applies (e.g. Blink, Convalescence, Eternal Rage). Svalinn's Cast on Block has 0 base reservation; Direstrike II / Herbalism II's 40/30 Spirit count only on the shield-bearing set.

If all Spirit-reserving persistent skills bind exclusively to set 2 (with no cross-set reservation flag) while the main skill runs on set 1, set 1 sees 0 Spirit reserved while persistent buffs/auras still remain active (**no in-game test** whether those buffs persist across weapon swaps). Over-cap Spirit output rules live in [Spirit Reservation](calc-outputs.md#spirit-reservation).

## Save Formats, Skill/Config Sets, and Party

### Named Sets and XML Preservation

JSON/WASM handshake pairs `pobr_wasm::SCHEMA_VERSION` (currently `28`, `apps/pobr-wasm/src/lib.rs`) with `EXPECTED_SCHEMA_VERSION` (`web/src/api/types.ts`; v20+ requires `displayCatalogJson`, v21+ requires `dataInfo`). Decoding returns `config_sets` / `skill_sets` and active IDs addressed by stable XML ID (never treating sparse IDs as indices). `xml_merge::manage_named_set` creates, duplicates, renames, and deletes sets (rejecting unknown IDs and deleting the final set), wrapping legacy flat Config/Skills as `Default` and preserving sibling sets, unknown scalars, original spelling, extension attributes, and child nodes on merge.

`SkillSet.mainSocketGroup` remembers each set's main group (1-based, 0 = unset, mirrored to `Build.mainSocketGroup`; PoB2 re-saving may strip this extension). `loadout::derive_loadouts` pairs config, skill, item, and tree sets by identical name or `{tag}` markers (exempting categories with only one set).

### Planner and WeGame

`build_api::decode_build_file_json` handles both Planner v1 `.build` and WeGame; `encode_build_file_json({ code, name, all_loadouts, source })` exports per-loadout files plus deduplicated warnings without mutating session state. See [Import Formats](import-formats.md) and [WeGame Import](wegame-import.md) for field-level rules (`overlay/passive_jewel_slots.json` is projected by `tools/pobr-pack` from `PassiveJewelSlots` + `PassiveSkills`).

### Party

`Build.party` stores party members (`party::parse_party` / `party_xml` preserve `ImportedBuffs`/`ExportedBuffs`, exporting merged blocks for enabled members plus ignorable `PoBRMember` boundaries). `party::import_member` / WASM `import_party_member_json(code)` strips nested party inputs, recomputes resources/attributes and supported outgoing auras/curses, replaces recomputable same-name exported entries, and routes effects through `calc::buff_pass` (recipient scaling, minion delivery, strongest-wins, per-caster curse limits) with provenance `party.<member>.<target>.<source>`. Warcries, links, complex nested LISTs, and unknown `GlobalEffect` entries remain exported/diagnosed rather than stripping restrictions.

## Orchestration, Source Ingestion, and Caching

### Calculation Phase Constraints

`prepare.rs` returns complete skill, config, and weapon outputs in one pass without placeholder backfilling. Attack/spell/melee flags come from support-adjusted skill types; projectile/area hit flags come from the selected stat set's `base_is_projectile` / `is_area_damage` (falling back to skill types on legacy packs; `skill_env::stat_set_hit_flags`, `skill_keyword_flags`). Rules and stat maps share `KeywordFlags::from_name` (failing on unknown names so scoped damage never leaks globally).

`CalculationContext` passes stat-map catalogs, observation mode, and trigger sub-calc state explicitly without thread-locals; diagnostics use `calculate_with_data_report` (`CalculationReport.stat_map_records`). Source ingestion holds only `sources.rs::SourceWriter` (no `ModDb` reads or `Deref`) until `finish_sources` consumes it; Spirit reads full sources including extra modifiers, and minion counts resolve after attribute prep and condition bridging. `prepare_player_stats` computes initial pre-buff snapshots while `perform` refreshes Life/Mana stats and multipliers after defence conversions using the same pool logic. All auras run through `calc/buff_pass.rs` (`mode_buffs`; curses/debuffs also check `mode_effective`).

### Per-Pass Memoization and Output Caches

Per-skill overviews, Full DPS, and trigger sources recalculate across multiple effects. `selection_memo.rs::SelectionMemo` lazily caches skill-selection-independent work within one calc or overview batch: gem level/quality bonuses, radius-jewel passive grants, slot affix-effect multipliers, and active weapon classes (checking Giant's Blood before admitting an off-hand). `SelectionScope` borrows the build, data, and memo explicitly; trigger sub-calcs borrow the parent memo while gear swaps, weapon-set switches, independent attribute passes, and new builds create fresh memos. Debug builds cross-check memo hits; every effect still runs full source insertion to preserve order, provenance, and side effects (`support_limits`).

`DataCalcCache::new(&BuildData, &DataOrchestratorOptions, capacity)` is an opt-in bounded output/trigger cache keyed by exhaustive field-by-field destructuring of `Build` and config placeholders (no `..` wildcards; disabled in Compare/report/session modes). Legacy text `CalcCache` defaults to 64 entries with structural equality checks. `BuildData` keeps flat public fields/constructors with queries split under `build_data/{skills,equipment,passives,rules,quality}.rs`.

## Web Runtime and Passive Tree Planning

### Browser Startup, Incremental Edit Sessions, and Verification

`api/wasmBackend.ts` runs by default in a dedicated module Web Worker (`wasmWorker.ts`, `workerBackend.ts`, `rpc.ts`), falling back to the main thread if Worker init fails (or forced via `?engine=main` / `VITE_POBR_WORKER=0`). `web/src/api/types.ts` mirrors JSON DTOs guarded by `contract_golden.rs`; the Pages Worker serves only bounded HTTP adapters while all Rust calculation stays in browser WASM.

Editors sync incrementally against the last confirmed request: `startBuildSessionJson` returns full output + `revision`, and subsequent edits send `applyBuildPatchJson(revision, patch)` (`BuildPatch` supports 10 operations in `crates/pobr-build/src/api/edit_session.rs` and `web/src/api/generated/session.ts`):

- `{op: "compound", patches}`: atomic batch, single recalc, full rollback on failure.
- `{op: "config_input", key, value}`: update one config override (`null` restores imported/default value).
- `{op: "equipment_slot", target, slot, text, index}`: update one explicit slot (`target`: `"active" | "alternate" | "third"`, preserving `item_errors` order; `text: null` removes the slot).
- `{op: "equipment", items?, alternate_items?, third_items?, active?, exclusive_nodes?, third_exclusive_nodes?, allocated_nodes?, attribute_choices?}`: multi-slot gear edit, 3-weapon-set switch, and associated exclusive passives (omitting `text` on `PatchSlotItem` reuses parsed session text).
- `{op: "tree", allocated_nodes?, attribute_choices?}`: update passive allocation and attribute choices.
- `{op: "skills", socket_groups?, main_socket_group?, full_dps?}`: update socket groups, main group, or Full DPS toggle.
- `{op: "character", level?, class_name?, ascendancy_name?}`: update character level, class, or ascendancy.
- `{op: "custom_modifier_blocks", blocks}`: replace or clear custom modifier blocks.
- `{op: "calc_options", mode_effective?, enemy_tier?}`: toggle effective mode or enemy tier.
- `{op: "flask_active", slots}`: batch toggle flask/charm active flags.

Rust localizes and parses only changed equipment slots, reusing unchanged parsed items; invalid item text skips with `item_errors`, and any structural/calc/render failure leaves `revision` untouched. Reloading game data discards the session. The Worker transmits only deltas to the page (reconstructed into a full `calculateBuild` result), falling back to a full request when no session exists, a patch fails, or edits fall outside patch scope (jewels, limbs, tattoo runes, beast companion, party, or base build-code switch).

Startup loading sequence:
1. Fetch `/data/manifest.json` (`version`, `files`, `digests`), then the snapshot manifest.
2. `api/dataPack.ts` downloads up to 8 files concurrently, verifying SHA-256 on the fly via native Web Crypto (`dataIntegrity.ts`; avoids ~180 ms WASM software hashing).
3. Stage bytes into WASM via `stageDataBytes` (text fallback `stageDataFile`) and drop JS byte copies immediately.
4. Build in-memory `GameData`/`BuildData` via `initStagedDataVerified` (checking schema, manifest, paths, digest format, and completeness without re-hashing; falls back to `initStagedData` when Web Crypto or digests are unavailable).

`init_staged_data*` uses `GameData::from_memory_releasing`: once `BuildData` parses single-consumer domains (`passive_tree`, `skill_gems`, `granted_effects`, `granted_effect_levels`, `granted_effect_stat_sets`, `jewel_tables`), it calls `release_domain` to curb WASM linear-memory peak (keys stay for identity/enumeration; re-reading a released domain panics in debug / errors in release rather than silently degrading). Retained domains (`base_items`, `mods`, `stat_descriptions`, `i18n`, `overlay`, etc.) stay resident. Test any new release candidate with `POBR_DBG_RELEASE_BACKEND=1 mise exec -- cargo test -p pobr-wasm --no-fail-fast`.

### Static Caching and 404 Handling

`sync-data` emits content-addressed copies at `/data/h/<sha16>/<file>` (excluded from `files`). `web/public/_headers` sets `Cache-Control: public, max-age=31536000, immutable` strictly on `/data/h/*` and hashed `/assets/*`, keeping manifests and `/data/<version>/*` revalidated (`_routes.json` sends only API paths to the Worker; `_headers` matches paths, not query strings).

Missing immutable files must return HTTP 404—never a 200 SPA shell cached forever. Cloudflare Pages walks upward for the nearest `404.html`: `web/public/assets/404.html` and generated `data/h/404.html` cover both immutable trees (platform 404s return `no-store`). **Never place a `404.html` at the site root or under page routes**, or deep links like `/build` stop falling back to the app shell (`worker-tests/static-headers.test.mjs`).

### Passive Tree Power and Heatmaps

`node_power_json` accepts up to 16 explicit `nodes` (single-node delta, `distance: 0`, no path guarantee), or searches by adjacency when omitted (`max_depth` default 5, max 12). Optional `window: {offset, limit}` slices candidates sorted by `(node_definition, node_id)` and returns `total` (windowed results return sorted by `node_id`; omitting `window` preserves legacy shape without `total`). The Web UI batches 64 nodes at a time, yielding between batches for progress/cancellation and invalidating on build edits.

Single-node calculations share results only when two nodes have identical definitions (excluding `skill`, `id`, coordinates, connections) **and** identical `radius_jewel_membership`, disabling sharing whenever `passive_jewel_state` contains node rewrites, conquests, or unresolved transforms (pure allocation grants/rings do not block sharing; bit-verified by `node_power_sharing.rs`). Route and UI application rules live in [Web Passive Tree Editing](web-contracts.md#web-passive-tree-editing).
