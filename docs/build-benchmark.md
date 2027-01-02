# Compare private builds with PoB2

[Developer guide](developer-guide.md#replay-private-builds) · [Runner](../scripts/benchmark.py) · [Scoring](../scripts/benchmark_metrics.py) · [Tests](../scripts/test-benchmark.py)

Track input fidelity, numerical agreement, controlled mechanism checks, independent game observations and latency separately. Use the same build and saved scenario for both engines. [poe.ninja documents its use of Path of Building Community Fork for DPS](https://poe.ninja/docs/dps-calculation) and [publishes configuration guidance for both games](https://poe.ninja/docs/pob-configuration). Its deployed revision and settings can differ from the pinned comparator. Treat site DPS as agreement with a related calculator. Keep site panels conservative too. WeGame panel provenance and API damage semantics are separate uncertainties. [Bland and Altman](https://www-users.york.ac.uk/~mb55/meas/ba.htm) explain why paired differences matter without a known truth.

Use [feature support](#measure-feature-support) to find engine gaps, [reviewed observations](#review-incorrect-or-dynamic-references) for game evidence, and [paired changes](#compare-changing-lists) for regression decisions. An empty game series means no independent measurements are available. Never average these sources into one score.

## Prepare a dataset

Keep two separate lists. Freeze a regression list for controlled changes. Use a rolling discovery list to surface new mechanics. Keep new, previously unseen builds separately until a release decision. Record the collection date, game and league, selection rule, exclusions, known character duplicates and any manual corrections in a private log. Sample across archetypes, classes and skill families. A ranking of top DPS builds alone will miss weak, defensive and niche combinations. Never select cases based on which engine wins.

Use authorized local captures. The [poe.ninja API policy](https://poe.ninja/docs/api) restricts build and profile endpoints. Use the character page's build export and record visible observations from the same snapshot. Keep account information, request headers and credentials out of staging. The packer does not anonymize the contents of build codes or JSON. All commands below run offline. Set `PRIVATE` to an existing private directory outside the checkout.

Existing fixture ZIPs can go straight to **Freeze the list**. To create a ZIP, put one build in each immediate subdirectory of a source-specific staging directory. Use one game version per archive. Every build needs `stats.json` and either `code.txt` (the exported code) or `wegame.json` (the existing WeGame v1 bundle). The packer processes directories in sorted order, assigns numeric folders, generates hashes and decodes the XML. It ignores unrelated files inside a build directory and refuses symlinks for required inputs.

A poe.ninja observation in `stats.json` can use the following shape. Values here are illustrative.

```json
{
  "stats_source": "dom",
  "main_skill": "Comet",
  "defensiveStats": {"life": 2100, "energyShield": null, "fireResistance": 75},
  "skills": [{"dps": [{"name": "Comet", "value_kind": "dps", "dps": 120000}]}]
}
```

Record `main_skill` as displayed. Preserve `avg` and `dot` units. Omit unobserved values or use null. Never fill them from a calculator. Use `{"stats_source":"none"}` if no label is available. The build remains useful for coverage and latency. For WeGame use `{"stats_source":"wegame_panel_attr","defensiveStats":{"life":2100}}`. Include optional `skillsDps` entries only when the exact active ID and original scaled value are known. Example entry `{"id":"comet","dps":123.45,"raw_dps_x100":12345}`.

```sh
mise exec -- python3 -I scripts/benchmark_data.py pack "$PRIVATE/staging/ninja" \
  --source ninja --game-version 1.0 --out "$PRIVATE/ninja.zip"
mise exec -- python3 -I scripts/benchmark_data.py pack "$PRIVATE/staging/wegame" \
  --source wegame --game-version 1.0 --out "$PRIVATE/wegame.zip"
```

### Freeze the list

```sh
mise exec -- python3 -I scripts/benchmark_data.py freeze \
  "$PRIVATE/ninja.zip" "$PRIVATE/wegame.zip" --out "$PRIVATE/snapshot.json"
```

The path-free manifest records each archive digest, source, game version, ordered input IDs and label-source counts. `members_sha256` hashes the sorted membership, independent of order and ZIP packaging. A changed label leaves membership unchanged but changes the archive digest. Freeze a new file for each revision. Never edit the previous manifest. Repeated raw inputs and duplicate sanitized ninja XML fail validation. WeGame uses the original bundle hash because different native builds can project to the same XML.

## Run offline

Keep archives, review files, PoB2 and reports outside Git. Use a clean checkout of a [stable PoB2 release](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/releases) and record its tag. The initial benchmark used [v0.28.0](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/releases/tag/v0.28.0). Use its [LuaJIT revision and lua-utf8](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/v0.28.0/Dockerfile). Older LuaJIT builds can fail to parse the source. Set `LUAJIT` to the executable and `LUA_CPATH` if needed. The wrapper loads Lua modules from the checkout. Use trusted engines and locally collected fixtures.

From the PoBR checkout, set `POB2` to the checkout root and `PRIVATE` to your private directory. Prepare the locked runtime first. Rebuild the release CLI whenever the code changes.

```sh
mise run data:prepare
mise exec -- scripts/check.sh --stage cli-release
mise exec -- python3 -I scripts/benchmark.py --help
mise exec -- python3 -I scripts/benchmark.py --pob2 "$POB2" \
  --snapshot "$PRIVATE/snapshot.json" --mechanics \
  --out "$PRIVATE/run.json" "$PRIVATE/ninja.zip" "$PRIVATE/wegame.zip"
jq '.datasets[] | {source, summary}' "$PRIVATE/run.json"
```

The runner reads the checkout’s generated SDK metric list. Build the matching CLI before running it. Measurements missing from an older checkout appear in `unavailable_observations` and remain missing for scoring. A change to the scripts or CLI during replay invalidates the run.

Every run checks the entire archive list before starting either engine. Pass the same files in the frozen order with `--snapshot`. A changed list or content fails preflight. The manifest is optional for ad hoc runs. For a smoke test add `--limit 3 --warmup 1 --repeats 2` and choose another output. The runner refuses overwrites. An invalid archive aborts the run. A rejected import, export or calculation leaves a failed row in the report and gives the process a nonzero exit status. Missing labels and partial coverage remain visible even on a successful run. CI uses synthetic observations and needs no private data or PoB2 installation.

## Data and comparability

Each ZIP is a separate dataset. The report records the full inventory fingerprint separately from the rows actually evaluated, including in a limited run. Its root `index.json` declares `format`, `schema_version`, `build_count` and an ordered `builds` array with one game version. Each entry supplies `name`, `game_version`, `stats_source`, the input hash and, for poe.ninja DPS, `main_skill`. Under `builds/<name>/` provide the following files.

| Format | Required input | Reference |
| --- | --- | --- |
| `pobr-ninja-build-fixtures-v2` (2) | `code.txt` matching `code_sha256` after trimming, plus its exact `decoded.xml` | `stats.json` with `stats_source=dom`, `defensiveStats` and optional `skills[].dps[]`, or `stats_source=none` |
| `pobr-wegame-build-fixtures-v1` (1) | `wegame.json` matching `bundle_sha256` over sorted compact UTF-8 JSON | `stats.json` with `stats_source=wegame_panel_attr` or `none`, `defensiveStats` and optional `skillsDps` |

Duplicate inputs in one invocation are rejected. Compare overlapping snapshots in separate runs. Use one snapshot per character for uncertainty estimates. Keep a frozen regression cohort and evaluate newly collected builds separately before changing it. Compare like game versions and retain the original hashes, even when correcting a reference.

- **Shared XML.** Strip cached player and minion stats, import metadata, notes and PoBR-only overrides before either engine runs. PoBR receives a code encoding that XML. PoB2 receives the XML directly. Each engine interprets saved inputs independently. Never search scenarios for the closest match.
- **WeGame.** Score native PoBR import separately. The [projection](../scripts/benchmark-wegame.ts) uses the existing slot bindings, resolved stat packets and English item descriptions to populate a standard export. Both engines reimport this projection. Unparsed lines, unique names, grants, sockets, secondary sets, quest and encounter state can be lost. Inspect `bridge`, `native.bridge_changed_builds` and `native.bridge_changes` before using any comparison. The last two count changes beyond the panel tolerance relative to native PoBR. A projected result describes the conversion pipeline. Do not rank native engines on it.
- **Alignment.** Panel fields require the same level and weapon set. DPS and paired timing also require the same effective skill ID, stat set, supported part, selected minion and attack index. The first mismatch is recorded. Repeated outputs that change beyond floating-point noise are flagged and omitted from that field's paired agreement. This detects engine variability only. It cannot measure in-game randomness.
- **Coverage.** Report input count, successful evaluations, clean imports, complete evaluations and builds affected by each reason. `no_unsupported` allows intentional exclusions. `complete` comes from the core gate. A missing scenario, an unknown modifier and an intentionally excluded live roll call for different fixes. No equivalent PoB2 coverage verdict is inferred.

### Reading a damage result

Since schema 2 the report keeps the original numeric cells and adds an availability mask. In the core and SDK, check `unavailable_metrics` before using a number. For batch results, `unavailable_indices` indexes the flattened row-major `values` array. The benchmark stores the reasons in `pobr.unavailable` and `native.unavailable`. CLI text explains an unavailable value and CSV leaves its value empty. An explicit trigger rate of zero is a valid observation.

For the selected skill, `trigger_status` distinguishes an observed rate, a scheduled rate, a rate calculated from events and energy, missing input, inhibition, insufficient energy capacity and an invalid group. A missing activation rate still permits a per-hit estimate. A running periodic effect can have an `active_hit_rate` without enough information for sustained DPS. Never infer uptime from the pulse interval. The raw per-hit, speed and hit-rate fields are diagnostics. They can differ in accuracy, dual-wield and repeat treatment.

The original XML minion identifier and 1-based attack index drive pairing. `native_minion` records PoBR's selected actor. A short key must match its owning gem and an actor in the installed game pack. A mismatch or a Packleader restriction can make the actor unavailable. Keep per-actor DPS separate from the size of the pack. For PoB2, read the selected minion's `AverageHit` first. If absent, use its `MainHand.AverageHit` only when there is no off hand. Leave ambiguous hits missing.

Check `pob2.combined_unit` before using damage values. In average mode PoB2 reports damage per use in its combined output. The adapter stores it as `average_damage` and omits `metrics.combined_dps`. The label remains visible in `labels` and the field counts include `pob2_average_damage`. This pair is ineligible for the combined DPS comparison. Hit DPS, attack rate and average hit remain independently observable. Compare the same eligible rows across revisions when this changes the denominator.

`scenario_sources` and `condition_sources` describe the relevant PoBR inputs. `explicit` means present in the input build, `derived` means calculated, `assumed` means the mechanic uses its default, and `missing` means a required input is unavailable. The condition set records enabled flags only. An absent flag and an unchecked flag both use the default. A default is a snapshot convention. Examples include zero Purple Flames, an inactive mark bonus, no Mana Tempest window, a ready Vampiric Boost, and no ally in range. High Mana alone supplies no numeric mana percentage. Report sensitivity to those choices separately from the saved-scenario score.

## Measure feature support

There are three different questions. Did the importer identify what appears in a build? Can we trace the feature through the selected calculation? Does it produce the right change in a controlled test? Keep these observations separate. A final total can match when two errors cancel.

### Source evidence on real builds

Schema 3 adds `datasets[].summary.support` and per-row `support`. The [observer](../scripts/benchmark_support.py) requests one PoBR source trace **after** the timed evaluations. It uses shared XML, including the lossy WeGame projection. No equivalent internal trace is assumed for PoB2. Do not rank the two engines using this table. Always show evaluated builds over total inputs, including failed imports.

The WeGame bridge writes validated sceptre Spirit totals as headers and carries Time-Lost jewel grants with the original socket, rarity, radius and passive scope. The native importer uses an explicit tree radius when available and requires a verified implicit for a Small fallback. It applies the same upgrade rules as XML import. A missing Spirit header stays missing.

Check `bridge.sceptre_spirit`, `radius_grants`, `jewel_anoints` and `jewel_selector_slots` for missing and extra records after re-import. The last two count allocated passives and individual skill selector or level slots per socket. A complete round trip verifies transport only. Inspect `bridge.jewelInputs` for empty descriptions, native decode errors and projection losses. Historic notable overrides retain their native identities in PoBR and stay deferred in shared XML. Regenerate the full report after a bridge change. Compare numerical deltas only on identical XML hashes.

| Category | Unit counted | Evidence and limitations |
|---|---|---|
| `affix` | One decoded item modifier packet or one unmatched or ambiguous item-line diagnostic | Multiple stat slots in a single packet count once. The sorted native stat IDs identify a type. Header-only, implicit base, anoint, socket and transformed effects can bypass this path. This measures the packet population, not every line on the original character. |
| `support` | One enabled support occurrence in a skill group | Check the selected group and active buff links. An instance on a different host can be inapplicable. Support effects consumed locally can lack a separate trace. |
| `skill` | One enabled active gem occurrence | Check the selected effect and active buffs. Other attacks may require a separate selection. Gem IDs group repeated occurrences. Granted skills may lack a standalone gem. |
| `jewel` | One allocated tree jewel or active equipment-socket jewel | Equipment and weapon set must be active. A unique jewel belongs here only. Random jewel names do not identify a type. Radius effects and special allocations need dedicated tests. |
| `unique` | One equipped unique item outside the jewel category | Group by a digest of title and base. One unresolved child blocks a clean trace. Test the defining mechanic separately from ordinary modifiers. Squire equipment is outside this audit. |

Read `enabled`, `eligible` and the status counts together. Both denominators include unknown IDs. `identified_pct` is the identified share of enabled affixes or gems. `scope_pct` is eligible over enabled. The states are mutually exclusive. Disabled or unequipped occurrences are `inactive`. Other active skills and links outside the evaluated selection are `not_selected`. Explicit incompatibilities are `inapplicable`. All three sit outside the traced denominator. Test the compatibility decision itself with a negative control.

The following states stay in the eligible denominator. Attributed decode and rule gaps, ambiguity, deferrals and missing inputs take precedence over positive evidence.

| State | Interpretation |
|---|---|
| `traced` | A nonempty packet, skill or buff record survives resolution. |
| `routed` | An explicit resolution record explains a local, derived or transferred effect. A composite with both direct and routed children counts here. |
| `conditional` | The banner is unplanted, a required slot grant is absent, a link falls outside the projected child or all surviving rolls lack an eligible recipient. |
| `missing_input` | A required observation, displayed Spirit or source description is absent. |
| `projection_gap` | The bridge cannot carry a known input into shared XML. |
| `structural` | A tree connectivity notice describes allocation rules. No combat effect is inferred. |
| `no_packet` | A parent has no ordinary modifier packet and no other attributed evidence. |
| `partial` | Only some packet rolls have eligible recipients, or a parent has both located and conditional or untraced children. |
| `untraced` | No available evidence identifies where this input went. Unknown route kinds give no credit. |

The optional core `source_routes` map records actual resolution branches. `route_counts` aggregates distinct routes per original instance. A source can follow several paths and a route can represent auxiliary data outside the five inventories. Never add those counts to occurrence totals. A route can have zero impact, including local rolls covered by displayed totals, or a modifier with no matching recipient. Use controlled perturbations to test the numerical effect and separate checks for magnitude and target.

- `traced_pct` weights eligible occurrences by frequency. `type_mean_pct` first computes a fraction per identified type, then gives each type equal weight. Read `identified_types` and `unidentified` alongside it. Unidentified entries stay in the occurrence denominator. An empty denominator yields null.
- `located_pct` and `located_type_mean_pct` use the same denominators and count both `traced` and `routed`. Keep the direct measures alongside them. Older reports have no route evidence. Replaying a fixed cohort with the same observer separates missing provenance from engine regressions.
- Component categories overlap by design. A jewel can contain multiple affixes. Never sum them or average them into an engine accuracy score. Changes in the selected or identifiable population can move percentages. Compare absolute gap counts and coverage of the original set as well.

### Probe a local support

With archives, `--mechanics` also probes links without an independent packet in PoBR after timing, including routed, conditional and missing-input cases. The observer tests Rapid Casting's speed in a separate shared fixture. For local effects it looks at Prolonged Duration II, Magnified Area II and Cooldown Recovery II through the native IDs in `HOST_METRICS`. The ID must occur once, have a single buff host and be absent from the main skill's linked supports. This limits attribution to an unambiguous link.

Each probe removes that single link from a copy of `active_buff_supports` while keeping the gem socketed. Read `link_checks` on the row for the host's duration, area multiplier or cooldown recovery before and after the edit. A changed value shows a response. An unchanged value can be correct at a cap or outside an activation window. Missing measurements and a changed main skill have their own statuses. Do not extrapolate their results to all links or treat them as independent correctness tests.

`link_responses` extends the same removal test to uniquely attributable local links in the routed, conditional, missing-input and untraced groups. Each value pair lists the linked value first. Compare only common numeric fields on the same target. `output_changed` records a change in those fields. `gem_only` records a change in resolved gem level or quality with no observed change on a shared output. A field appearing or disappearing alone is `availability_only`. Other outcomes distinguish an unchanged measurement, an unavailable measurement, a different target, an unplanted banner and an effect outside the projected child. The three dedicated probes above overlap this population. Keep both sets of results separate from the paired mechanism score.

### Shared mechanism checks

The [library](../scripts/benchmark_library.py) declares paired expectations and their basis. The [fixture runner](../scripts/benchmark_cases.py) generates public XML, reuses identical builds within the suite and checks each calculator independently. The suite can run with no private archive. With archives, add `--mechanics` to the ordinary command to run the controls after timing and include the separate local link probes.

```sh
# Inspect category, subject, stable case ID, observable, operation, expectation and rationale offline.
mise exec -- python3 -I scripts/benchmark_library.py

# Run every case with the prepared runtime, release CLI and pinned PoB2 checkout.
mise exec -- python3 -I scripts/benchmark.py --mechanics --pob2 "$POB2" --out "$PRIVATE/mechanics.json"

# Repeat a category, a subject and an individual check as one deduplicated selection.
mise exec -- python3 -I scripts/benchmark.py --mechanics --pob2 "$POB2" \
  --only jewel --only SupportRapidCastingPlayerTwo --only life_quest --out "$PRIVATE/focused.json"
jq '.mechanics | {library_size, inputs, totals, categories, complete_pairs}' "$PRIVATE/mechanics.json"
jq '.mechanics.cases[] | select(.pobr.status != "pass" or .pob2.status != "pass")' "$PRIVATE/mechanics.json"
```

Selectors match exactly. A misspelled selector fails before either calculator starts. `--only` limits the public controls. It leaves any requested private corpus and link probes intact. A filtered run measures only its selected checks. `library_size` always shows the full count.

Affix checks also require a new or changed roll for the declared native stat. Missing target text yields `subject_missing`, even if an unchanged control has the expected number.

Each pair uses a level 90 Witch with explicit campaign reward flags, a non-boss enemy, zero resistance penalty and zero enemy resistances unless the case changes them. This avoids relying on importer defaults for a missing campaign checkbox or boss setting. Only the public fixtures receive this setup. Both engines get the same XML in each state. The original BD replay keeps its saved scenario.

| Category | Examples of a positive response and its controls |
|---|---|
| Affixes | Attribute and resource rolls, isolated resistances and the cap, additive cast speed, campaign rewards that scale flat Life or Mana. Local boot defences, paired attributes, spell tags, critical scaling and gain-as-extra damage use separate controls. |
| Skills | Level 19 to 20 base hit ratios and unchanged cast speed on seven spells. Ice Nova quality with and without Chill. Elemental Conflux choice and quality. Level 1 Purple Flames at explicit stack counts. |
| Supports | Area, duration, cooldown, cast speed, efficiency, damage and gem levels. Check the wrong host, low-life condition and effects on unrelated metrics. |
| Jewels | Allocated and unallocated sockets, Grand Spectrum, and Prism of Belief on matching and nonmatching spells. |
| Uniques | Opposite ring reflection, left versus right ring scaling, Mageblood legacy duplication and Yoke of Suffering with zero, one or two ailments. |

**Read the result.** A delta is after minus before. A ratio is after divided by before. Base-range tests use the sum of the endpoints because the factor of one half cancels. For example, Comet's native cold ranges are 685–1,027 and 787–1,181 at levels 19 and 20, so the expected ratio is 984/856. Nominal multipliers are checked before any intermediate integer quantization. Preserve the observed numbers when rounding differs. Small residuals warrant a review of the order of operations. The suite cannot decide which rounding convention the game uses.

The scorer checks the expected skill, character level, weapon set, stat set, part and player actor. Missing or nonfinite observations and nonpositive ratio baselines are unavailable. The numerical tolerance is 1e-6 absolute or relative. The two cooldown **differences** allow 0.034 seconds for the difference between a raw timer and a tick-quantized timer. No case picks the nearer engine or changes its expected value based on the output. A PoBR miss or an unavailable or unaligned comparator returns nonzero after writing the report. A PoB2 numerical miss is evidence for review.

- `totals` separates pass, mismatch, unavailable and unaligned. `categories` counts both individual passes and subjects for which every selected check passed. `subjects` records per-subject outcomes. An unavailable check stays in the denominator.
- `complete_pairs` counts cases for which PoBR's coverage gate was complete in both states. `pobr_reasons` explains incomplete states. A numerical pass and an incomplete context can coexist. An incompatible support is a deliberate negative control.
- With a corpus, `summary.inventory_overlap` matches the suite to identified, enabled occurrences and distinct types. Skill and support IDs must match exactly. Affixes use the same single-stat signatures as the source audit. Unique items and unique jewels use the same title and base signatures. Random jewels, localized names and composite stat packets can be unmatchable. A matching identity means at least one test exists. It says nothing about total support, all rolls, or the actual combination used by the BD.

**Add a test.** Extend the nearest table or add a `pair` in the library. Give each check an immutable name, a subject, a rationale from locked native data or a documented observation, a baseline and a changed state, and an explicit metric and response. Check that the two inputs differ only in the intended setting. Keep the main skill fixed. Include a positive control before asserting a no-change result. Add cap, expiry, host and interaction checks where relevant. Only extend the adapters for new observables with matching units and scope. Inspect the XML and both raw responses. Run the synthetic tests, then the focused check and the full suite. Reassess the native inputs before changing `PATCH`. Never derive the expected values from a calculator or a website.

**Check the runtime.** The PR tests and release preflight require `PATCH` in the [mechanism library](../scripts/benchmark_library.py) to match the game patch in the [data lock](../pipeline/data.lock.json). With the verified runtime installed, run `mise exec -- python3 -I scripts/release-benchmark.py check-data` to check every stat ID in the [public affix inventory](../scripts/benchmark-affixes.txt) against the game pack. The Web build runs this check after data preparation.

The comparisons concern narrow behaviors. They do not certify legal item rolls, untested mechanics, whole builds or game behavior. Keep the default library independent of private data. Use the reviewed game series for verified measurements of specific builds.

### Per-occurrence affix tests

The [public inventory](../scripts/benchmark-affixes.txt) freezes the initial set of native stat combinations for regression tracking. Each line contains a sorted, comma-separated tuple of stat IDs. Only IDs verified against the locked pack belong here. Do not include item text, character or input identifiers, rolls or per-build results. An inventory entry identifies a target. Only cases with a declared expectation supply a formula check. Keep old targets when adding reviewed combinations from later cohorts.

Use [the affix runner](../scripts/benchmark_affixes.py) after the full benchmark. It regenerates private cases from the current archives. No character or roll list belongs in Git. The same test procedure applies to new builds and previously unseen combinations of stats. Run the tests separately from timed work.

```sh
mise exec -- python3 -I scripts/benchmark_affixes.py \
  --report "$PRIVATE/run.json" --pob2 "$POB2" --jobs 4 \
  --out "$PRIVATE/affixes.json" "$PRIVATE/ninja.zip" "$PRIVATE/wegame.zip"
jq '{summary, sources}' "$PRIVATE/affixes.json"
mise exec -- python3 -I scripts/benchmark_compare.py \
  "$PRIVATE/previous-affixes.json" "$PRIVATE/affixes.json" --out "$PRIVATE/affix-changes.json"
```

Supply the full schema 3 report and its original ZIPs in the same order. Keep the data installation, release CLI and optional comparator unchanged. The runner checks archive and XML hashes, input IDs, the data lock, binary identity, selected skill, baseline readings and source observations. With `--pob2` it also pins the clean checkout, LuaJIT binary and adapter. Omit that option for a PoBR-only run. Each worker loads its own engines, so start with the default of one worker on memory-constrained hosts. Use `--limit 3` for a smoke run against the full report. Never compare a smoke run with the full cohort as a coverage trend.

The inventory follows the same equipped-item rules as the source audit, including the active weapon set and allocated jewel sockets. Each decoded modifier packet counts once. Its identity is the hash of the sorted native stat IDs including repetitions. The report retains the IDs, item occurrence and source state. Two rolls of one type remain two cases. Unmatched and ambiguous item lines have no identity and stay in the occurrence denominator. This inventory does not include every header, named grant, inactive item, passive or skill. WeGame rows use the shared XML projection. Do not extrapolate to native Chinese text.

| Evidence | What the test establishes |
|---|---|
| `identified` | A packet with a stat identity exists. |
| `tested` | Removing the occurrence produced consistent single and batch results. An unchanged value still counts as exercised. |
| `isolated` | Removing the corresponding text from the original shared XML reproduced the one-deletion build and its result. |
| `changed` | At least one public scalar changed on that isolated pair. An availability transition is recorded separately. |
| `diagnostics_isolated` | Removing one undecoded line removed its diagnostic without changing the measured values. This checks error handling and contributes no identified type. |
| Public formula tests | A separately declared delta or ratio has a reference value. Only this layer grades the specified arithmetic. |

Each count of types deduplicates across the selected cohort. A type only needs one qualifying occurrence at that layer. Always publish occurrence counts alongside type counts. Neither a changed value nor an unchanged value implies correct mechanics. A cap, missing trigger, target selection, unused skill, unobserved utility effect or missing rule can all produce zero measured change.

**Isolation rules.** Fresh sessions receive a copy with one packet removed. Ordinary equipment also uses an independent `remove_packet` patch in a batch between two no-op controls. Tree jewels retain their sockets. A source roll and its generated reflection are removed together. Corruption and augment ownership move to the next packet on the same item. A last carrier with no replacement is labelled `coupled` and excluded from isolated coverage. Special cases compare fresh single and no-op batch evaluations. Every comparison checks the full SDK metric list, availability, completion and counts of unsupported and excluded effects.

The [XML editor](../scripts/benchmark_ablation.py) tries individual lines and wrapped descriptions of up to four lines, including a split around tagged rolls. It adjusts the implicit count and validates the complete re-import. The identity check normalizes generated ordinals and uses original rolls beneath item previews. It preserves ownership, reflection links, order, unrelated stats, activation state and diagnostics. An extra change such as invalidating a socket grant prevents certification. `xml=false` retains the native test and records a gap. Line offsets are zero-based in the item's text. `delta` is the value without the affix minus the original value. Paired missing cells receive no numeric delta. Inspect `availability` for a change of measurement status. Numerical changes use absolute tolerance 1e-8 and relative tolerance 1e-9.

Legacy `ModRange` children refer to modifier positions. Deleting a line can move a roll onto its neighbour. For the edited item only, the editor removes these children when every variable roll has an inline value. An item requiring legacy-only rolls retains its native test. The PoB2 worker also compares parsed modifier text, multiplicity and range values against the original item in memory. A new roll, an extra deletion or a missing item yields `not_isolated` with a `roll_check` reason. The report stores no item text. Review `summary.roll_checks` and `summary.incompatible_units` before interpreting response directions.

The weapon fixtures isolate local critical chance and local attack speed on the same bow. The quiver fixtures exercise Arrow Speed with and without Feathered Fletching, plus a generic Projectile Speed control. Avatar of Fire checks use pure Cold, Chaos and Fire hits with integral conversion endpoints. For builds with random extra damage, compare each explicit `physMode` separately in diagnostic copies. An unobserved roll remains excluded in PoBR. Keep conditional results out of the saved-scenario score.

**Peer evidence.** One verified variant per source and type goes to PoB2, preferring an aligned baseline and then sorting by original input hash and instance ID. This choice ignores the observed effects. Isolated unidentified lines are checked individually and reported separately. Both states must agree on actor, skill, part, weapon set, attack and level across engines and across the edit. Only shared benchmark metrics available in all four evaluations contribute. The response categories are close deltas (absolute tolerance 1e-8 or relative tolerance 1e-6), changes in the same or opposite directions, and a response from just one engine. The counts in `peer_cells` are correlated metric cells. Never grade an engine by these counts. Calculation failures and inconsistent isolation checks return a nonzero status. Unaligned and absent observations remain visible.

**Rolling lists.** Compare two affix reports to find added and removed occurrences, lost XML isolation, changed source states and changed measured deltas. Only common ID pairs with identical original XML, isolated XML, target signature and deletion method qualify for numerical comparison. Check `protocol_changes` and the input list before interpreting exact delta differences. A changed response is a review candidate. Confirm it with a controlled formula or game observation before assigning a correctness label.

## Compare changing lists

```sh
mise exec -- python3 -I scripts/benchmark_compare.py "$PRIVATE/previous.json" \
  "$PRIVATE/run.json" --out "$PRIVATE/change.json"
```

The [comparison](../scripts/benchmark_compare.py) reads schema 2 or 3. It joins by source and exact input SHA-256 across archives and never by ordinal. A new export of the same character can be a new input. The report lists additions, removals, failed pairs, changed game versions, changed projected XML and alignment changes. Interpret unmatched additions as discovery data. Always preserve the full-run summaries as well.

When both reports include the mechanism suite, `mechanics` also compares stable case IDs. Changed patch, subject, category, metric, response, tolerance or either XML digest prevents a direct comparison. Older cases without input digests are marked `unverified`. The two engines have separate pass gains and losses. Changing a filter changes the selected case list, so inspect additions and removals first.

Within each `sources.<source>.fields` entry, only unchanged observations eligible in both runs enter `n`. Changed labels and lost eligibility have separate counts. Gains and losses list input IDs. Missing predictions count as misses here, including on the panel, so a disappearing output cannot improve this comparison. The field-level counts differ from the per-build panel mean. Support summaries use builds with both traces. Review changes in their type and scope denominators. A change to the protocol makes these deltas exploratory. Timing is omitted for smoke runs and changed protocols. Verify the same physical host and runtime environment separately.

## Read the numbers

Each dataset records the evidence class of each series in `evidence`. Each field keeps its label count, available counts per engine and common denominator `n`. Only finite numeric observations qualify. Missing values stay missing. A measured zero counts. Partial evaluations participate, with coverage reported separately. Use the raw rows to inspect any subset. Avoid percentage errors around zero and on signed resistance values, as discussed in [Forecasting: Principles and Practice](https://otexts.com/fpp3/toolbox.html#measures-of-forecast-accuracy).

| Series | Reference and default acceptance band |
| --- | --- |
| `panel` | Attributes and spirit within one point. Resistance, block and movement within one percentage point. Life, mana, ES, ward, armour and evasion within the larger of one point or 1% of the observation. |
| `site_dps` | Exactly one matching main skill with `value_kind=dps`. Compare player Combined DPS or selected minion hit DPS within 10%. Exclude average hits, DoT labels, duplicate names and mismatched actors. Site aggregation and uptime can still differ. |
| `site_hit_dps` | Compare PoBR `hit_dps` and PoB2 `TotalDPS` to the same player label within 10%. Keep this alternate interpretation separate from `site_dps`. |
| `api_proxy` | WeGame only. Require a unique exact catalog active ID and check the recorded ×100 scale. Compare within 10% as an exploratory proxy. The API does not establish a common damage definition. |
| `saved_minion` | Selected actor's saved XML Life and TotalDPS, separate from site observations. Compare life within 1% or one point and hit DPS within 10%. This measures reproduction of a saved calculation. |
| `game` | Independently verified inclusive intervals for this exact input. No extra tolerance. |

The bands are initial review thresholds. Freeze them before a run. Read player and minion DPS fields separately. `delta_pp` is PoBR minus PoB2 in percentage points. For at least 20 paired builds the descriptive 95% interval resamples whole paired builds 2,000 times with seed 42, preserving within-build dependence ([cluster bootstrap](https://journal.r-project.org/articles/RJ-2023-015/)). A convenience sample cannot establish population accuracy.

Per-field median signed difference shows direction. Median and P90 absolute differences use the original units. For positive DPS targets, `median_fold` uses the larger of prediction/target and target/prediction among positive pairs. Nonpositive predictions count against `within_2x_pct` and are counted separately.

For every field, including panel stats, read `all_eligible` first. Its denominator keeps every eligible label, and a missing prediction counts as a miss for that engine. The ordinary `n` and error distributions cover only pairs with two available numbers. Each engine reports `_unavailable` counts for eligible fields and `_zero` counts for damage fields.

Compare `all_eligible_build_mean` with `build_mean`. Both average each build's hit rate with equal weight across builds. The first scores all eligible fields in each build. The second scores only fields both engines reported. For example, suppose a build has two eligible fields. PoBR matches Life and lacks a Fire Resistance prediction. PoB2 matches both. PoBR scores 50% on all eligible fields and 100% on the common field.

Track parity separately for each dataset and damage definition. Read `pobr_hits` and `pob2_hits` against the same `all_eligible.n`. The two `_only` counts identify how often one engine alone matches a label. `hits_to_tie` is the net number of additional matches needed to reach PoB2's count with this cohort fixed. Both `panel.all_eligible_build_mean.pp_to_tie` and `panel.build_mean.pp_to_tie` report the shortfall in percentage points for their respective cohorts. A tie can hide different misses. Check per-field results, sample IDs, and missing counts before drawing conclusions.

For Squires, distinguish a displayed equipment list from a detected actor. Neither proves equipment fidelity or supplies a numeric label. Only score verified Squire measurements on an explicit selected Squire build. Never assign the main player's DPS or another pet's life to a background Squire.

### Review incorrect or dynamic references

Pass `--review "$PRIVATE/review.json"`. Key records by the report row's `id` and bind each to its `xml_sha256`. Keep the reason, game patch, actor, weapon set, scenario, capture and repeated observations in a private evidence log. Exclude a known bad label symmetrically. A disagreement alone is insufficient. Supply a point as two equal bounds or a justified range for repeated measurements under fixed conditions. Keep unknown uptime, random rolls and unobservable values unlabelled.

```json
{
  "<input SHA-256>": {
    "xml_sha256": "<shared XML SHA-256>",
    "exclude": {"panel": ["spirit"]},
    "game": {"max_life": [2100, 2100], "combined_dps": [90000, 110000]}
  }
}
```

## Timing and regression decisions

Use a quiet host, a release binary and persistent processes. Alternate engine order across builds and calls. Record one import-to-first-result wall time per build, including the actual transport, decoding, session creation and first calculation. PoB2's wrapper initializes extra views. WeGame conversion and engine startup are outside the paired timer. Time native WeGame separately.

Warm both paths four times and time 11 stdio round trips per build. PoBR calls `eval` with coverage. PoB2 calls `buildOutput(build, "MAIN")`. See [Google Benchmark](https://github.com/google/benchmark/blob/main/docs/user_guide.md) on warmup and interleaving. Report the median and nearest-rank P95 across build medians. The paired speed ratio is the median of PoB2/PoBR times per build. These are service latencies. They include different work and cannot establish a pure arithmetic speed advantage.

For each timing series, `pobr_leads` requires both a median paired ratio above one and a lower PoBR P95. The field is absent with no matched timings. Compare first results and warm recomputations separately. A fast run never offsets an agreement gap. Keep performance, reference agreement and independently verified game intervals separate.

Before comparing releases, check the dataset and XML hashes, patch, review hash, harness, warmup, sample counts, host and PoB2 revision. Rebaseline when these change. First investigate lost imports, coverage, alignment or verified game hits. Then inspect paired field regressions and P95 timing on the same IDs. Repeat timing runs before treating a change as persistent. Add a minimal independent mechanics test for confirmed defects. Keep the corpus out of production rules.

## Audit the full data universe

Real player cohorts only exercise a fraction of the official game pack (typically 30–60% of skills, supports, and rollable item mod signatures). [The universe runner](../scripts/benchmark_universe.py) complements private build replay by auditing PoBR directly against the entire locked `pobr-data` release (`game-pack.json` and `locale-{en,zh-CN,zh-TW}.json`), with no private builds or PoB2 checkout required.

```sh
# Run the full 4-layer audit and enforce the tracked monotonic baseline gate.
mise run bench:universe

# Or run the full prepare + release CLI build + universe gate stage together.
scripts/check.sh --stage universe

# Save a full JSON report outside the checkout and compute dark-matter overlap vs a schema 3 BD run.
mise exec -- python3 -I scripts/benchmark_universe.py \
  --bd-report "$PRIVATE/run.json" --baseline scripts/benchmark-universe-baseline.json \
  --out "$PRIVATE/universe.json"

# Compare two standalone universe reports (or combined `--universe` runs) across revisions.
mise exec -- python3 -I scripts/benchmark_compare.py \
  "$PRIVATE/previous-universe.json" "$PRIVATE/universe.json" --out "$PRIVATE/universe-diff.json"
```

Keep these four layers strictly separate from paired PoB2 accuracy and latency scores:

1. **Universe inventory & 8-state coverage ledger.** Stratifies character-tree passives (`pos != null`, keeping Atlas/hidden passives out of the player denominator), player item mods (domains `1/2/11/39`), player active skills, player supports (regular, lineage, non-gem), and socket grants. Probes every item across six non-zero, non-saturated archetype rigs (`spell`, `proj_dur`, `cd`, `bow`, `melee`, `minion`) via `eval_batch`, separating `modeled_observable`, `modeled_aux`, `no_combat_effect`, `inactive_recipient`, `conditional_untriggered`, `unobserved_on_rigs`, `excluded`, and `unsupported`. Passing `--bd-report` reports exact BD coverage vs dark matter.
2. **Algebraic, parity, and structural invariants.** Checks additive sign/linearity (`+10` / `+20` / `-10`), `eval_batch == eval` parity across values, availability masks, and gate counts, data-driven `jewel_limits` (`jewel_limit_exceeded`), `gem_families` (`duplicate_support_family`), lineage duplicate diagnosis (`diagnose`), passive metadata integrity, and zero non-finite metric values across the full sweep.
3. **Full 3-locale CSD round-trip fuzzer.** Synthesizes and decodes all active branches across `en`, `zh-CN`, and `zh-TW` (separating `DNT-UNUSED`), reporting both full-locale and player-reachable exact rates, `\n\n` raw/compacted health, unbalanced source brackets, and EN-vs-CN/TW divergence.
4. **PoBR-native CoW batch & planner throughput (`pobr_native_throughput`).** Times persistent `eval_batch` (200 and 500 passive patches), `plan_passives`, `plan_supports`, and `plan_tree` (`power`). Never pool or compare these numbers directly against single-build PoB2 paired latency.

The tracked [baseline ledger](../scripts/benchmark-universe-baseline.json) pins monotonic coverage floors, defect ceilings, and required invariant passes for the locked `pipeline/data.lock.json` revision. Refresh it only after reviewing deliberate engine or data-lock updates via `--write-baseline scripts/benchmark-universe-baseline.json`; `--quick` smoke runs cannot update or pass the gate. Pass `--universe` to `scripts/benchmark.py` to attach the same audit to a combined private or public run.
